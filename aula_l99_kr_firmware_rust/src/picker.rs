//! 아이콘 고르기 창. 결과를 고를 때까지 편집기 창을 막는다.
use crate::ui::*;
use anyhow::Result;
use image::{Rgba, RgbaImage};
use l99::{glyphs::{self, COLORS, COLUMNS, GLYPHS}, pixels, text::fill_rounded};
use std::cell::{Cell, RefCell};
use windows::Win32::{
    Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows::core::{PCWSTR, w};

const CLIENT: (i32, i32) = (704, 412);
const CELL: i32 = 50;
const GRID: (i32, i32) = (20, 88);
const COLOR_Y: i32 = 46;
const PREVIEW: Area = (548, 88, 136, 133);
const APPLY: Area = (548, 298, 136, 38);
const CANCEL: Area = (548, 346, 136, 38);
const TITLE: Area = (20, 12, 500, 26);
const NAME: Area = (548, 230, 136, 24);

struct Picker {
    /// 고른 아이콘을 실제 버튼에 넣은 모습.
    preview: Box<dyn Fn(&str) -> Result<RgbaImage>>,
    theme: RefCell<Theme>,
    /// 흰색으로 그린 그림. 화면에 낼 때 색을 입힌다. 이 Windows에 없는 것은 None.
    art: RefCell<Vec<Option<RgbaImage>>>,
    /// 키보드 테마의 강조색. 첫 번째 색이다.
    accent: [u8; 3],
    glyph: Cell<usize>,
    color: Cell<usize>,
    done: Cell<bool>,
    accepted: Cell<bool>,
}

/// 편집기 좌표는 왼쪽 메뉴만큼 밀려 있다.
fn at((x, y, w, h): Area) -> Area {
    (x - NAV, y, w, h)
}
fn cell(i: usize) -> Area {
    at((GRID.0 + (i % COLUMNS) as i32 * CELL, GRID.1 + (i / COLUMNS) as i32 * CELL, CELL, CELL))
}
fn swatch(i: usize) -> Area {
    at((GRID.0 + 6 + i as i32 * 40, COLOR_Y, 30, 30))
}

impl Picker {
    fn load_art(&self) {
        let size = self.theme.borrow().px(28) as u32;
        *self.art.borrow_mut() = GLYPHS.iter().map(|(code, _)| glyphs::draw(*code, [255; 3], size).ok()).collect();
    }

    fn icon(&self) -> String {
        glyphs::id(GLYPHS[self.glyph.get()].0, COLORS[self.color.get()])
    }

    fn choose(&self, hwnd: HWND, glyph: usize, color: usize) {
        if glyph < GLYPHS.len() && self.art.borrow()[glyph].is_some() {
            self.glyph.set(glyph);
        }
        self.color.set(color);
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    }

    fn finish(&self, accepted: bool) {
        self.accepted.set(accepted);
        self.done.set(true);
    }

    fn click(&self, hwnd: HWND, x: i32, y: i32) {
        let hit = |area| self.theme.borrow().contains(area, x, y);
        if let Some(i) = (0..GLYPHS.len()).find(|i| hit(cell(*i))) {
            self.choose(hwnd, i, self.color.get());
        } else if let Some(i) = (0..COLORS.len()).find(|i| hit(swatch(*i))) {
            self.choose(hwnd, self.glyph.get(), i);
        } else if hit(at(APPLY)) {
            self.finish(true);
        } else if hit(at(CANCEL)) {
            self.finish(false);
        }
    }

    fn key(&self, hwnd: HWND, key: VIRTUAL_KEY) {
        let (glyph, color) = (self.glyph.get(), self.color.get());
        let step = |by: isize| glyph.checked_add_signed(by).unwrap_or(glyph);
        match key {
            VK_LEFT => self.choose(hwnd, step(-1), color),
            VK_RIGHT => self.choose(hwnd, step(1), color),
            VK_UP => self.choose(hwnd, step(-(COLUMNS as isize)), color),
            VK_DOWN => self.choose(hwnd, step(COLUMNS as isize), color),
            VK_TAB => {
                let by = if unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 { COLORS.len() - 1 } else { 1 };
                self.choose(hwnd, glyph, (color + by) % COLORS.len());
            }
            VK_RETURN => self.finish(true),
            VK_ESCAPE => self.finish(false),
            _ => {}
        }
    }

    fn paint(&self, dc: HDC, w: i32, h: i32) {
        let theme = self.theme.borrow();
        let mut im = RgbaImage::from_pixel(w as u32, h as u32, Rgba([BG[0], BG[1], BG[2], 255]));
        let mut rounded = |area: Area, radius: i32, color| {
            let r = theme.rect(area);
            fill_rounded(&mut im, (r.left as u32, r.top as u32, (r.right - r.left) as u32, (r.bottom - r.top) as u32), theme.px(radius) as f32, color);
        };
        for (i, color) in COLORS.iter().enumerate() {
            let (x, y, w, h) = swatch(i);
            if i == self.color.get() {
                rounded((x, y, w, h), 15, FG);
                rounded((x + 2, y + 2, w - 4, h - 4), 13, BG);
            }
            rounded((x + 5, y + 5, w - 10, h - 10), 10, color.unwrap_or(self.accent));
        }
        let (x, y, w, h) = cell(self.glyph.get());
        rounded((x + 2, y + 2, w - 4, h - 4), 10, ACCENT);
        rounded((x + 4, y + 4, w - 8, h - 8), 8, PANEL);
        let color = COLORS[self.color.get()].unwrap_or(self.accent);
        for (i, art) in self.art.borrow().iter().enumerate() {
            let Some(art) = art else { continue };
            let r = theme.rect(cell(i));
            let mut art = art.clone();
            art.pixels_mut().for_each(|p| p.0[..3].copy_from_slice(&color));
            let inset = (theme.px(CELL) as u32 - art.width()) / 2;
            pixels::over(&mut im, &art, r.left as u32 + inset, r.top as u32 + inset);
        }
        blit(dc, &im, RECT { left: 0, top: 0, right: im.width() as i32, bottom: im.height() as i32 });

        // 실제 버튼과 같은 그림을 보여 준다.
        if let Ok(tile) = (self.preview)(&self.icon()) {
            let mut back = RgbaImage::from_pixel(tile.width(), tile.height(), Rgba([BG[0], BG[1], BG[2], 255]));
            pixels::over(&mut back, &tile, 0, 0);
            let (x, y, w, h) = PREVIEW;
            let width = (h * tile.width() as i32 / tile.height() as i32).min(w);
            blit(dc, &back, theme.rect(at((x + (w - width) / 2, y, width, h))));
        }
        theme.text(dc, Font::Bold, FG, at(TITLE), "색과 그림을 골라 주세요 (첫 번째는 테마 색)", DT_LEFT);
        theme.text(dc, Font::Small, MUTED, at(NAME), GLYPHS[self.glyph.get()].1, DT_CENTER);
        for (area, text, primary) in [(APPLY, "이 아이콘 쓰기", true), (CANCEL, "취소", false)] {
            let look = Look { text: text.into(), back: BG, primary, selected: false, check: None, pressed: false, disabled: false, focused: false };
            theme.button(dc, theme.rect(at(area)), &look);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: 포인터는 `pick`이 창보다 오래 갖고 있는 Picker를 가리킨다.
    let Some(picker) = (unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Picker).as_ref() }) else {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
    match msg {
        WM_PAINT => paint_buffered(hwnd, |dc, w, h| picker.paint(dc, w, h)),
        WM_ERASEBKGND => return LRESULT(1),
        WM_LBUTTONDOWN => picker.click(hwnd, x, y),
        WM_LBUTTONDBLCLK => {
            let on_glyph = (0..GLYPHS.len()).any(|i| picker.theme.borrow().contains(cell(i), x, y));
            picker.click(hwnd, x, y);
            if on_glyph {
                picker.finish(true);
            }
        }
        WM_KEYDOWN => picker.key(hwnd, VIRTUAL_KEY(wparam.0 as u16)),
        WM_CLOSE => picker.finish(false),
        WM_DPICHANGED => {
            let r = unsafe { *(lparam.0 as *const RECT) };
            let theme = Theme::new((wparam.0 & 0xffff) as u32);
            drop(picker.theme.replace(theme));
            picker.load_art();
            unsafe {
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

/// 고른 아이콘의 저장 값. 취소하면 None.
pub fn pick(owner: HWND, current: &str, accent: [u8; 3], preview: Box<dyn Fn(&str) -> Result<RgbaImage>>) -> Result<Option<String>> {
    let (code, color) = glyphs::parse(current).unwrap_or((GLYPHS[0].0, COLORS[0]));
    let picker = Picker {
        preview,
        theme: RefCell::new(Theme::new(unsafe { GetDpiForWindow(owner) })),
        art: RefCell::default(),
        glyph: Cell::new(GLYPHS.iter().position(|g| g.0 == code).unwrap_or(0)),
        accent,
        color: Cell::new(COLORS.iter().position(|c| *c == color).unwrap_or(0)),
        done: Cell::new(false),
        accepted: Cell::new(false),
    };
    unsafe {
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: module,
            hIcon: LoadIconW(Some(module), PCWSTR(1 as _))?,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("L99IconPicker"),
            ..Default::default()
        };
        RegisterClassW(&class); // 두 번째부터는 이미 등록되어 있다.
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let hwnd = CreateWindowExW(WS_EX_CONTROLPARENT, class.lpszClassName, w!("아이콘 고르기"), style,
            CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, Some(owner), None, Some(module), None)?;
        dark_title(hwnd);
        // 편집기와 같은 모니터의 배율로 맞춘 다음 편집기 가운데에 놓는다.
        fit_window(hwnd, style, CLIENT)?;
        let (mut outer, mut own) = (RECT::default(), RECT::default());
        if GetWindowRect(owner, &mut outer).is_ok() && GetWindowRect(hwnd, &mut own).is_ok() {
            let x = (outer.left + outer.right - own.right + own.left) / 2;
            let y = (outer.top + outer.bottom - own.bottom + own.top) / 2;
            let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        drop(picker.theme.replace(Theme::new(fit_client(hwnd, style, CLIENT))));
        picker.load_art();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &raw const picker as isize);
        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(hwnd, SW_SHOW);

        let mut msg = MSG::default();
        while !picker.done.get() {
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                PostQuitMessage(msg.wParam.0 as i32); // 바깥 반복문도 끝나게 한다.
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // 창을 없애기 전에 편집기를 풀어야 다른 프로그램으로 초점이 넘어가지 않는다.
        let _ = EnableWindow(owner, true);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
    }
    Ok(picker.accepted.get().then(|| picker.icon()))
}
