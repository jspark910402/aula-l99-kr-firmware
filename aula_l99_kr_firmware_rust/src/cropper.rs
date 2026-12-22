//! 자르기 창. 그림이나 영상에서 키보드 화면에 쓸 부분과 구간을 고른다.
use crate::ui::*;
use anyhow::Result;
use image::{Rgba, RgbaImage, imageops::{self, FilterType}};
use l99::{cut::{Area as Part, Cut}, media::{self, DEFAULT_RANGE, HEIGHT, LONGEST, SHORTEST, WIDTH}, text::fill_rounded, video::Video};
use std::{cell::{Cell, RefCell}, path::{Path, PathBuf}, sync::mpsc};
use windows::Win32::{
    Foundation::*, Graphics::Gdi::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows::core::w;

const VIEW: Area = (20, 48, 440, 470);
const PREVIEW: Area = (490, 48, 170, 255);
const HINT: Area = (490, 314, 170, 100);
const APPLY: Area = (490, 432, 170, 38);
const CANCEL: Area = (490, 480, 170, 38);
const LABEL: Area = (20, 530, 640, 24);
const TRACK: Area = (30, 562, 620, 28);
const WM_SCENE: u32 = WM_APP + 1;

#[derive(Clone, Copy, PartialEq)]
enum Grab { Move, Corner(bool, bool), Start, End, Span }

struct Cropper {
    theme: RefCell<Theme>,
    /// 원래 크기의 장면과, 창에 맞춰 줄인 장면.
    scene: RefCell<RgbaImage>,
    shown: RefCell<RgbaImage>,
    size: (u32, u32),
    part: Cell<Part>,
    /// 움직이는 파일이면 전체 길이와 고를 수 있는 가장 긴 구간(ms).
    length: Option<(u32, u32)>,
    range: Cell<(u32, u32)>,
    video: bool,
    /// 잡은 것, 잡은 자리, 잡을 때의 값.
    grab: Cell<Option<(Grab, (i32, i32), Part, (u32, u32))>>,
    ask: mpsc::Sender<(isize, u32)>,
    scenes: mpsc::Receiver<RgbaImage>,
    done: Cell<bool>,
    accepted: Cell<bool>,
}

fn at((x, y, w, h): Area) -> Area {
    (x - NAV, y, w, h)
}

impl Cropper {
    /// 장면이 놓이는 자리와 배율(창 화소 / 그림 화소).
    fn frame(&self) -> (RECT, f64) {
        let r = self.theme.borrow().rect(at(VIEW));
        let (w, h) = ((r.right - r.left) as f64, (r.bottom - r.top) as f64);
        let scale = (w / self.size.0 as f64).min(h / self.size.1 as f64);
        let (sw, sh) = ((self.size.0 as f64 * scale).max(1.0) as i32, (self.size.1 as f64 * scale).max(1.0) as i32);
        let (x, y) = (r.left + (r.right - r.left - sw) / 2, r.top + (r.bottom - r.top - sh) / 2);
        (RECT { left: x, top: y, right: x + sw, bottom: y + sh }, scale)
    }

    fn fit_scene(&self) {
        let (r, _) = self.frame();
        let shown = imageops::resize(&*self.scene.borrow(), (r.right - r.left) as u32, (r.bottom - r.top) as u32, FilterType::Triangle);
        *self.shown.borrow_mut() = shown;
    }

    fn part_rect(&self) -> RECT {
        let (r, scale) = self.frame();
        let p = self.part.get();
        let x = |v: f64| r.left + (v * scale).round() as i32;
        let y = |v: f64| r.top + (v * scale).round() as i32;
        RECT { left: x(p.x), top: y(p.y), right: x(p.x + p.w).min(r.right), bottom: y(p.y + p.h()).min(r.bottom) }
    }

    fn time_x(&self, ms: u32) -> i32 {
        let r = self.theme.borrow().rect(at(TRACK));
        let length = self.length.map_or(1, |l| l.0.max(1));
        r.left + (ms as i64 * (r.right - r.left) as i64 / length as i64) as i32
    }

    fn hit(&self, x: i32, y: i32) -> Option<Grab> {
        let near = self.theme.borrow().px(12);
        if self.length.is_some() {
            let r = self.theme.borrow().rect(at(TRACK));
            if (r.top - near / 2..r.bottom + near / 2).contains(&y) {
                let (from, to) = (self.time_x(self.range.get().0), self.time_x(self.range.get().1));
                return if (x - from).abs() <= near && (x - from).abs() <= (x - to).abs() { Some(Grab::Start) }
                    else if (x - to).abs() <= near { Some(Grab::End) }
                    else { (from..to).contains(&x).then_some(Grab::Span) };
            }
        }
        let r = self.part_rect();
        for (right, cx) in [(false, r.left), (true, r.right)] {
            for (bottom, cy) in [(false, r.top), (true, r.bottom)] {
                if (x - cx).abs() <= near && (y - cy).abs() <= near {
                    return Some(Grab::Corner(right, bottom));
                }
            }
        }
        ((r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)).then_some(Grab::Move)
    }

    fn drag(&self, hwnd: HWND, x: i32, y: i32) {
        let Some((grab, (gx, gy), part, (from, to))) = self.grab.get() else { return };
        let (r, scale) = self.frame();
        let track = self.theme.borrow().rect(at(TRACK));
        let (length, longest) = self.length.unwrap_or((1, 1));
        let shift = (x - gx) as i64 * length as i64 / (track.right - track.left).max(1) as i64;
        let moved = |ms: u32| (ms as i64 + shift).clamp(0, length as i64) as u32;
        let shortest = SHORTEST.min(length);
        match grab {
            Grab::Move => self.part.set(part.moved((x - gx) as f64 / scale, (y - gy) as f64 / scale, self.size)),
            Grab::Corner(right, bottom) => {
                self.part.set(part.resized((right, bottom), (x - r.left) as f64 / scale, (y - r.top) as f64 / scale, self.size));
            }
            // 가장 긴 구간을 넘으면 반대쪽 끝이 따라온다.
            Grab::Start => {
                let start = moved(from).min(length - shortest);
                self.range.set((start, to.clamp(start + shortest, (start + longest).min(length))));
                self.show_time(hwnd, start);
            }
            Grab::End => {
                let end = moved(to).max(shortest);
                self.range.set((from.clamp(end.saturating_sub(longest), end - shortest), end));
                self.show_time(hwnd, end.saturating_sub(1));
            }
            Grab::Span => {
                let start = moved(from).min(length - (to - from));
                self.range.set((start, start + to - from));
                self.show_time(hwnd, start);
            }
        }
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    }

    fn show_time(&self, hwnd: HWND, ms: u32) {
        let _ = self.ask.send((hwnd.0 as isize, ms));
    }

    fn change(&self, hwnd: HWND, part: Part) {
        self.part.set(part);
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    }

    fn finish(&self, accepted: bool) {
        self.accepted.set(accepted);
        self.done.set(true);
    }

    fn key(&self, hwnd: HWND, key: VIRTUAL_KEY) {
        let (part, step) = (self.part.get(), self.size.0.max(self.size.1) as f64 / 200.0);
        match key {
            VK_LEFT => self.change(hwnd, part.moved(-step, 0.0, self.size)),
            VK_RIGHT => self.change(hwnd, part.moved(step, 0.0, self.size)),
            VK_UP => self.change(hwnd, part.moved(0.0, -step, self.size)),
            VK_DOWN => self.change(hwnd, part.moved(0.0, step, self.size)),
            VK_ADD | VK_OEM_PLUS => self.change(hwnd, part.scaled(1.05, self.size)),
            VK_SUBTRACT | VK_OEM_MINUS => self.change(hwnd, part.scaled(1.0 / 1.05, self.size)),
            VK_RETURN => self.finish(true),
            VK_ESCAPE => self.finish(false),
            _ => {}
        }
    }

    fn paint(&self, dc: HDC, w: i32, h: i32) {
        let theme = self.theme.borrow();
        let (view, _) = self.frame();
        let part = self.part_rect();
        let mut im = RgbaImage::from_pixel(w as u32, h as u32, Rgba([BG[0], BG[1], BG[2], 255]));
        // 쓰지 않는 부분은 어둡게 보인다.
        for (x, y, p) in self.shown.borrow().enumerate_pixels() {
            let (px, py) = (view.left + x as i32, view.top + y as i32);
            let used = (part.left..part.right).contains(&px) && (part.top..part.bottom).contains(&py);
            let dim = |v: u8| if used { v } else { (v as u32 * 3 / 10) as u8 };
            if px < w && py < h {
                im.put_pixel(px as u32, py as u32, Rgba([dim(p[0]), dim(p[1]), dim(p[2]), 255]));
            }
        }
        let mut block = |r: RECT, radius: i32, color| {
            let (l, t) = (r.left.max(0), r.top.max(0));
            let (r, b) = (r.right.min(w), r.bottom.min(h));
            if r > l && b > t {
                fill_rounded(&mut im, (l as u32, t as u32, (r - l) as u32, (b - t) as u32), radius as f32, color);
            }
        };
        let half = theme.px(6);
        for cx in [part.left, part.right] {
            for cy in [part.top, part.bottom] {
                block(RECT { left: cx - half, top: cy - half, right: cx + half, bottom: cy + half }, half, ACCENT);
            }
        }
        if self.length.is_some() {
            let track = theme.rect(at(TRACK));
            let (from, to) = (self.time_x(self.range.get().0), self.time_x(self.range.get().1));
            let inset = theme.px(9);
            block(RECT { top: track.top + inset, bottom: track.bottom - inset, ..track }, theme.px(5), EDGE);
            block(RECT { left: from, right: to, top: track.top + inset, bottom: track.bottom - inset }, theme.px(2), ACCENT);
            for x in [from, to] {
                block(RECT { left: x - half, right: x + half, ..track }, theme.px(5), FG);
            }
        }
        blit(dc, &im, RECT { left: 0, top: 0, right: w, bottom: h });
        outline(dc, part, 0, theme.px(2), ACCENT);

        let (x, y, pw, ph) = self.part.get().pixels(self.size);
        let sample = imageops::crop_imm(&*self.scene.borrow(), x, y, pw, ph).to_image();
        let r = theme.rect(at(PREVIEW));
        blit(dc, &imageops::resize(&sample, (r.right - r.left) as u32, (r.bottom - r.top) as u32, FilterType::Triangle), r);

        theme.text(dc, Font::Bold, FG, at((20, 12, 640, 26)), "키보드 화면에 쓸 부분을 골라 주세요", DT_LEFT);
        theme.text(dc, Font::Small, MUTED, at(HINT), "틀을 끌어 옮기고, 모서리나 마우스 휠로 크기를 바꿉니다. 위 그림이 키보드에 보일 모습입니다.", DT_WORDBREAK);
        if self.length.is_some() {
            let (from, to) = self.range.get();
            let seconds = |ms: u32| ms as f64 / 1000.0;
            let mut text = format!("구간  {:.1}초 ~ {:.1}초  ·  {:.1}초 길이", seconds(from), seconds(to), seconds(to - from));
            if self.video {
                text += &format!("  ·  1초에 {:.0}장", 1000.0 / media::video_steps(to - from).1 as f64);
            }
            theme.text(dc, Font::Small, FG, at(LABEL), &text, DT_LEFT);
        }
        for (area, text, primary) in [(APPLY, "이대로 쓰기", true), (CANCEL, "취소", false)] {
            let look = Look { text: text.into(), back: BG, primary, selected: false, check: None, pressed: false, disabled: false, focused: false };
            theme.button(dc, theme.rect(at(area)), &look);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: 포인터는 `choose`가 창보다 오래 갖고 있는 Cropper를 가리킨다.
    let Some(this) = (unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Cropper).as_ref() }) else {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
    match msg {
        WM_PAINT => paint_buffered(hwnd, |dc, w, h| this.paint(dc, w, h)),
        WM_ERASEBKGND => return LRESULT(1),
        WM_SCENE => {
            if let Some(scene) = this.scenes.try_iter().last().filter(|s| s.dimensions() == this.size) {
                *this.scene.borrow_mut() = scene;
                this.fit_scene();
                unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
            }
        }
        WM_LBUTTONDOWN => {
            let pressed = |area| this.theme.borrow().contains(at(area), x, y);
            if pressed(APPLY) {
                this.finish(true);
            } else if pressed(CANCEL) {
                this.finish(false);
            } else if let Some(grab) = this.hit(x, y) {
                this.grab.set(Some((grab, (x, y), this.part.get(), this.range.get())));
                unsafe { SetCapture(hwnd); }
            }
        }
        WM_MOUSEMOVE => this.drag(hwnd, x, y),
        WM_LBUTTONUP => {
            if this.grab.get().is_some() {
                unsafe { let _ = ReleaseCapture(); }
            }
        }
        WM_CAPTURECHANGED => this.grab.set(None),
        WM_MOUSEWHEEL => {
            let turns = (wparam.0 >> 16) as i16 as f64 / 120.0;
            this.change(hwnd, this.part.get().scaled(1.06f64.powf(turns), this.size));
        }
        WM_SETCURSOR if lparam.0 as u32 & 0xffff == HTCLIENT => {
            let mut p = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut p);
                let _ = ScreenToClient(hwnd, &mut p);
            }
            let shape = match this.hit(p.x, p.y) {
                Some(Grab::Move) => IDC_SIZEALL,
                Some(Grab::Corner(right, bottom)) => if right == bottom { IDC_SIZENWSE } else { IDC_SIZENESW },
                Some(Grab::Start | Grab::End) => IDC_SIZEWE,
                Some(Grab::Span) => IDC_HAND,
                None => IDC_ARROW,
            };
            unsafe { SetCursor(LoadCursorW(None, shape).ok()) };
            return LRESULT(1);
        }
        WM_KEYDOWN => this.key(hwnd, VIRTUAL_KEY(wparam.0 as u16)),
        WM_CLOSE => this.finish(false),
        WM_DPICHANGED => {
            let r = unsafe { *(lparam.0 as *const RECT) };
            drop(this.theme.replace(Theme::new((wparam.0 & 0xffff) as u32)));
            this.fit_scene();
            unsafe {
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

/// 끄는 동안 장면을 따로 읽는다. 밀린 요청은 마지막 것만 처리한다.
fn read_scenes(path: PathBuf, asks: mpsc::Receiver<(isize, u32)>, scenes: mpsc::Sender<RgbaImage>) {
    let mut video = None;
    while let Ok(first) = asks.recv() {
        let (hwnd, ms) = asks.try_iter().last().unwrap_or(first);
        let scene = if media::is_video(&path) {
            if video.is_none() {
                video = Video::open(&path).ok();
            }
            video.as_mut().and_then(|v| v.at(ms).ok())
        } else {
            media::still(&path, ms).ok()
        };
        if let Some(scene) = scene {
            if scenes.send(scene).is_err() {
                return;
            }
            unsafe { let _ = PostMessageW(Some(HWND(hwnd as _)), WM_SCENE, WPARAM(0), LPARAM(0)); }
        }
    }
}

/// 쓸 부분과 구간. 취소하면 None.
pub fn choose(owner: HWND, path: &Path, now: Cut) -> Result<Option<Cut>> {
    let video = media::is_video(path);
    let length = media::length(path)?.map(|all| (all, if video { LONGEST.min(all) } else { all }));
    let (all, longest) = length.unwrap_or((0, 0));
    let range = now.range.unwrap_or((0, if video { DEFAULT_RANGE.min(longest) } else { longest }));
    let scene = media::still(path, range.0)?;
    let size = scene.dimensions();
    let ((ask, asks), (send, scenes)) = (mpsc::channel(), mpsc::channel());
    if all > 0 {
        let path = path.to_owned();
        std::thread::spawn(move || read_scenes(path, asks, send));
    }
    let cropper = Cropper {
        theme: RefCell::new(Theme::new(96)),
        scene: RefCell::new(scene),
        shown: RefCell::default(),
        size,
        part: Cell::new(now.area.map_or(Part::largest(size), |a| a.inside(size))),
        length,
        range: Cell::new(range),
        video,
        grab: Cell::new(None),
        ask,
        scenes,
        done: Cell::new(false),
        accepted: Cell::new(false),
    };
    debug_assert_eq!(WIDTH * PREVIEW.3 as u32, HEIGHT * PREVIEW.2 as u32);
    let client = (680, if length.is_some() { 604 } else { 538 });
    unsafe {
        modal(owner, w!("L99Cropper"), w!("자르기"), client, wndproc, &raw const cropper as isize, &cropper.done, |theme| {
            drop(cropper.theme.replace(theme));
            cropper.fit_scene();
        })?;
    }
    Ok(cropper.accepted.get().then(|| Cut { area: Some(cropper.part.get()), range: length.map(|_| cropper.range.get()) }))
}
