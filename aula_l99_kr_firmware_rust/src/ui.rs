//! 색·글꼴·그리기와 Windows 대화상자 도우미.
use anyhow::{Context, Result};
use image::{Rgba, RgbaImage};
use l99::{text::{dib_header, fill_rounded}, wide};
use std::{cell::Cell, path::{Path, PathBuf}};
use windows::Win32::{
    Foundation::*, Graphics::{Dwm::*, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::{Dialogs::*, *}, HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow}, Input::KeyboardAndMouse::EnableWindow, Shell::*, WindowsAndMessaging::*},
};
use windows::core::{BOOL, PCWSTR, PWSTR, w};

/// 왼쪽 메뉴를 뺀 내용 영역 기준 좌표(x, y, 너비, 높이). 메뉴는 x가 음수다.
pub type Area = (i32, i32, i32, i32);
pub const NAV: i32 = 104;
pub const HEADER: Area = (396, 20, 472, 70);

pub const BG: [u8; 3] = [17, 19, 28];
pub const PANEL: [u8; 3] = [27, 31, 44];
pub const FIELD: [u8; 3] = [15, 17, 25];
pub const EDGE: [u8; 3] = [58, 66, 88];
pub const FG: [u8; 3] = [236, 240, 248];
pub const MUTED: [u8; 3] = [150, 160, 182];
pub const ACCENT: [u8; 3] = [255, 214, 74];
pub const GREEN: [u8; 3] = [94, 222, 150];
const BUTTON: [u8; 3] = [44, 51, 71];

fn color(c: [u8; 3]) -> COLORREF {
    COLORREF(u32::from_le_bytes([c[0], c[1], c[2], 0]))
}

#[derive(Clone, Copy)]
pub enum Font { Title, Bold, Body, Small }

pub struct Theme { dpi: i32, fonts: [HFONT; 4], field: HBRUSH, back: HBRUSH, panel: HBRUSH }

pub struct Look {
    pub text: String,
    pub back: [u8; 3],
    pub primary: bool,
    pub selected: bool,
    pub check: Option<bool>,
    pub pressed: bool,
    pub disabled: bool,
    pub focused: bool,
}

impl Theme {
    pub fn new(dpi: u32) -> Self {
        let dpi = dpi.max(96) as i32;
        let face = wide("맑은 고딕");
        let fonts = [(26, 700), (17, 700), (14, 400), (13, 400)].map(|(size, weight)| unsafe {
            CreateFontW(-size * dpi / 96, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, PCWSTR(face.as_ptr()))
        });
        let brush = |c| unsafe { CreateSolidBrush(color(c)) };
        Self { dpi, fonts, field: brush(FIELD), back: brush(BG), panel: brush(PANEL) }
    }
    pub fn font(&self, font: Font) -> HFONT {
        self.fonts[font as usize]
    }
    pub fn px(&self, v: i32) -> i32 {
        v * self.dpi / 96
    }
    pub fn rect(&self, (x, y, w, h): Area) -> RECT {
        RECT { left: self.px(x + NAV), top: self.px(y), right: self.px(x + NAV + w), bottom: self.px(y + h) }
    }
    pub fn contains(&self, area: Area, x: i32, y: i32) -> bool {
        let r = self.rect(area);
        (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)
    }

    pub fn text(&self, dc: HDC, font: Font, c: [u8; 3], area: Area, text: &str, format: DRAW_TEXT_FORMAT) {
        let line = if format == DT_WORDBREAK { DT_END_ELLIPSIS } else { DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS };
        self.draw(dc, font, c, self.rect(area), text, format | line | DT_NOPREFIX);
    }
    fn draw(&self, dc: HDC, font: Font, c: [u8; 3], mut rect: RECT, text: &str, format: DRAW_TEXT_FORMAT) {
        let mut text: Vec<u16> = text.encode_utf16().collect();
        if text.is_empty() {
            return;
        }
        unsafe {
            let old = SelectObject(dc, self.font(font).into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, color(c));
            DrawTextW(dc, &mut text, &mut rect, format);
            SelectObject(dc, old);
        }
    }

    pub fn edit_colors(&self, dc: HDC) -> LRESULT {
        unsafe {
            SetTextColor(dc, color(FG));
            SetBkColor(dc, color(FIELD));
        }
        LRESULT(self.field.0 as isize)
    }

    /// 버튼을 그리기 직전에 Windows가 칠하는 바탕. 기본값은 흰색이라 깜빡인다.
    pub fn button_back(&self, panel: bool) -> LRESULT {
        LRESULT(if panel { self.panel } else { self.back }.0 as isize)
    }

    pub fn button(&self, dc: HDC, rect: RECT, look: &Look) {
        let (w, h) = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
        if w < 8 || h < 8 {
            return;
        }
        let mix = |a: [u8; 3], b: [u8; 3]| std::array::from_fn(|i| ((a[i] as u16 + b[i] as u16) / 2) as u8);
        let mut im = RgbaImage::from_pixel(w, h, Rgba([look.back[0], look.back[1], look.back[2], 255]));
        let line = self.px(1).max(1) as u32;
        let radius = self.px(9) as f32;
        let mut text_rect = rect;
        let mut fg = if look.primary { [24, 22, 10] } else if look.selected { ACCENT } else { FG };
        let align = if let Some(on) = look.check {
            let size = self.px(18) as u32;
            let at = (h - size) / 2;
            let edge = if on || look.focused { ACCENT } else { MUTED };
            fill_rounded(&mut im, (1, at, size, size), self.px(5) as f32, edge);
            if !on {
                fill_rounded(&mut im, (1 + line, at + line, size - 2 * line, size - 2 * line), self.px(4) as f32, FIELD);
            }
            text_rect.left += self.px(28);
            DT_LEFT
        } else {
            let mut fill = if look.primary { ACCENT } else if look.selected { EDGE } else { BUTTON };
            if look.disabled {
                fill = mix(fill, look.back);
                fg = mix(fg, fill);
            } else if look.pressed {
                fill = mix(fill, EDGE);
            }
            if look.focused {
                fill_rounded(&mut im, (0, 0, w, h), radius, if look.primary { FG } else { ACCENT });
                fill_rounded(&mut im, (line, line, w - 2 * line, h - 2 * line), radius - line as f32, fill);
            } else {
                fill_rounded(&mut im, (0, 0, w, h), radius, fill);
            }
            DT_CENTER
        };
        blit(dc, &im, rect);
        if look.check == Some(true) {
            let mark = RECT { right: rect.left + 1 + self.px(18), ..rect };
            self.draw(dc, Font::Small, [24, 22, 10], mark, "✓", DT_CENTER | DT_SINGLELINE | DT_VCENTER);
        }
        self.draw(dc, Font::Body, fg, text_rect, &look.text, align | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
    }
}
impl Drop for Theme {
    fn drop(&mut self) {
        unsafe {
            self.fonts.iter().for_each(|f| { let _ = DeleteObject((*f).into()); });
            for brush in [self.field, self.back, self.panel] {
                let _ = DeleteObject(brush.into());
            }
        }
    }
}

pub fn blit(dc: HDC, im: &RgbaImage, r: RECT) {
    let (w, h) = (im.width() as i32, im.height() as i32);
    let pixels: Vec<u8> = im.pixels().flat_map(|p| [p[2], p[1], p[0], 0]).collect();
    let info = BITMAPINFO { bmiHeader: dib_header(w, h), ..Default::default() };
    unsafe {
        SetStretchBltMode(dc, HALFTONE);
        StretchDIBits(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, 0, 0, w, h,
            Some(pixels.as_ptr().cast()), &info, DIB_RGB_COLORS, SRCCOPY);
    }
}

pub fn fill(dc: HDC, r: RECT, c: [u8; 3]) {
    unsafe {
        let brush = CreateSolidBrush(color(c));
        FillRect(dc, &r, brush);
        let _ = DeleteObject(brush.into());
    }
}

pub fn outline(dc: HDC, r: RECT, corner: i32, width: i32, c: [u8; 3]) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width, color(c));
        let (old_pen, old_brush) = (SelectObject(dc, pen.into()), SelectObject(dc, GetStockObject(NULL_BRUSH)));
        let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, corner, corner);
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
        let _ = DeleteObject(pen.into());
    }
}

/// 깜빡이지 않도록 메모리에 그린 다음 한 번에 옮긴다.
pub fn paint_buffered(hwnd: HWND, draw: impl FnOnce(HDC, i32, i32)) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let memory = CreateCompatibleDC(Some(dc));
        let bitmap = CreateCompatibleBitmap(dc, r.right.max(1), r.bottom.max(1));
        let old = SelectObject(memory, bitmap.into());
        draw(memory, r.right.max(1), r.bottom.max(1));
        let _ = BitBlt(dc, 0, 0, r.right, r.bottom, Some(memory), 0, 0, SRCCOPY);
        SelectObject(memory, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        let _ = EndPaint(hwnd, &ps);
    }
}

pub fn set_text(hwnd: HWND, text: &str) {
    let text = wide(text);
    unsafe { let _ = SetWindowTextW(hwnd, PCWSTR(text.as_ptr())); }
}
pub fn get_text(hwnd: HWND) -> String {
    unsafe {
        let mut buffer = vec![0; GetWindowTextLengthW(hwnd) as usize + 1];
        let n = GetWindowTextW(hwnd, &mut buffer);
        String::from_utf16_lossy(&buffer[..n as usize])
    }
}
pub fn message(owner: Option<HWND>, title: &str, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let (title, text) = (wide(title), wide(text));
    unsafe { MessageBoxW(owner, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), style) }
}

/// 할 일을 적은 버튼으로 묻는다. 누른 버튼의 순서를 돌려주고, 취소하면 `None`이다.
pub fn ask(owner: HWND, title: &str, text: &str, choices: &[&str]) -> Option<usize> {
    const FIRST: i32 = 1000;
    let (title, text) = (wide(title), wide(text));
    let names: Vec<_> = choices.iter().map(wide).collect();
    let buttons: Vec<_> = names.iter().zip(FIRST..).map(|(name, id)| TASKDIALOG_BUTTON { nButtonID: id, pszButtonText: PCWSTR(name.as_ptr()) }).collect();
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: owner,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: w!("L99 KR Firmware With RUST"),
        pszMainInstruction: PCWSTR(title.as_ptr()),
        pszContent: PCWSTR(text.as_ptr()),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        ..Default::default()
    };
    let mut pressed = 0;
    unsafe { TaskDialogIndirect(&config, Some(&mut pressed), None, None) }.ok()?;
    usize::try_from(pressed - FIRST).ok()
}

/// `filter`는 널로 구분하고 널로 끝난다.
pub fn open_file(owner: HWND, title: &str, filter: &str) -> Option<PathBuf> {
    let (title, filter) = (wide(title), wide(filter));
    let mut buffer = vec![0u16; 32768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        // 바로가기는 대상 대신 .lnk 자체를 골라 실행 인수를 유지한다.
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_NODEREFERENCELINKS | OFN_HIDEREADONLY | OFN_EXPLORER,
        ..Default::default()
    };
    let ok = unsafe { GetOpenFileNameW(&mut dialog) }.as_bool();
    ok.then(|| path_from(&buffer))
}
/// 저장할 파일을 고른다. `extension`을 적지 않으면 붙인다.
pub fn save_file(owner: HWND, title: &str, filter: &str, name: &str, extension: &str) -> Option<PathBuf> {
    let (title, filter, extension) = (wide(title), wide(filter), wide(extension));
    let mut buffer = vec![0u16; 32768];
    name.encode_utf16().zip(&mut buffer).for_each(|(c, t)| *t = c);
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        lpstrDefExt: PCWSTR(extension.as_ptr()),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_EXPLORER,
        ..Default::default()
    };
    let ok = unsafe { GetSaveFileNameW(&mut dialog) }.as_bool();
    ok.then(|| path_from(&buffer))
}
fn path_from(buffer: &[u16]) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    std::ffi::OsString::from_wide(&buffer[..end]).into()
}

pub fn dropped_file(drop: HDROP) -> Option<(PathBuf, POINT)> {
    let mut buffer = vec![0u16; 32768];
    let mut point = POINT::default();
    unsafe {
        let n = DragQueryFileW(drop, 0, Some(&mut buffer));
        let _ = DragQueryPoint(drop, &mut point);
        DragFinish(drop);
        (n > 0).then(|| (path_from(&buffer), point))
    }
}

pub fn run_updater(exe: &Path) -> Result<HANDLE> {
    let (file, folder) = (wide(exe), wide(exe.parent().context("잘못된 경로입니다.")?));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }?;
    anyhow::ensure!(!info.hProcess.is_invalid(), "업데이터 프로세스를 확인할 수 없습니다.");
    Ok(info.hProcess)
}

pub fn tray(hwnd: HWND, message: u32, add: bool) -> bool {
    unsafe {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: message,
            ..Default::default()
        };
        if !add {
            return Shell_NotifyIconW(NIM_DELETE, &data).as_bool();
        }
        let module = GetModuleHandleW(None).ok().map(|m| m.into());
        data.hIcon = LoadIconW(module, PCWSTR(1 as _)).unwrap_or_default();
        "L99 KR Firmware With RUST".encode_utf16().zip(&mut data.szTip).for_each(|(c, t)| *t = c);
        Shell_NotifyIconW(NIM_ADD, &data).as_bool()
    }
}
/// 트레이 아이콘 옆에 잠깐 보이는 알림.
pub fn tray_note(hwnd: HWND, title: &str, text: &str) {
    let mut data = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, uFlags: NIF_INFO, dwInfoFlags: NIIF_INFO, ..Default::default() };
    title.encode_utf16().zip(&mut data.szInfoTitle[..63]).for_each(|(c, t)| *t = c);
    text.encode_utf16().zip(&mut data.szInfo[..255]).for_each(|(c, t)| *t = c);
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}
pub fn tray_menu(hwnd: HWND, items: &[(i32, &str)]) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        for (id, text) in items {
            let text = wide(text);
            let _ = AppendMenuW(menu, MF_STRING, *id as usize, PCWSTR(text.as_ptr()));
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // 메뉴 밖을 누르면 닫히도록 하는 표준 절차.
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
}

pub fn dark_title(hwnd: HWND) {
    let on = BOOL(1);
    unsafe { let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const on).cast(), 4); }
}

fn outer(hwnd: HWND, style: WINDOW_STYLE, client: (i32, i32), dpi: u32) -> (i32, i32) {
    let scale = |v: i32| v * dpi as i32 / 96;
    let mut r = RECT { left: 0, top: 0, right: scale(client.0), bottom: scale(client.1) };
    unsafe { let _ = AdjustWindowRectExForDpi(&mut r, style, false, WS_EX_CONTROLPARENT, GetDpiForWindow(hwnd)); }
    (r.right - r.left, r.bottom - r.top)
}

fn work_area(hwnd: HWND) -> RECT {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info); }
    info.rcWork
}

/// 안쪽 크기를 다시 맞추고, 작업 영역을 벗어나면 안으로 옮긴다. 다 들어가지 않으면 내용을 줄인다.
/// 내용을 그릴 배율을 돌려준다.
pub fn fit_client(hwnd: HWND, style: WINDOW_STYLE, client: (i32, i32)) -> u32 {
    let work = work_area(hwnd);
    let mut dpi = unsafe { GetDpiForWindow(hwnd) };
    let fits = |(w, h): (i32, i32)| w <= work.right - work.left && h <= work.bottom - work.top;
    while dpi > 96 && !fits(outer(hwnd, style, client, dpi)) {
        dpi -= 1;
    }
    let (w, h) = outer(hwnd, style, client, dpi);
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
        let x = r.left.min(work.right - w).max(work.left);
        let y = r.top.min(work.bottom - h).max(work.top);
        // 크기가 그대로면 일부러 화면 밖에 걸쳐 둔 창을 옮기지 않는다.
        if (r.right - r.left, r.bottom - r.top) != (w, h) {
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    dpi
}

/// 창을 처음 만들 때 작업 영역 가운데에 놓는다.
pub fn fit_window(hwnd: HWND, style: WINDOW_STYLE, client: (i32, i32)) -> Result<()> {
    unsafe {
        let (w, h) = outer(hwnd, style, client, GetDpiForWindow(hwnd));
        let work = work_area(hwnd);
        let x = work.left + (work.right - work.left - w).max(0) / 2;
        let y = work.top + (work.bottom - work.top - h).max(0) / 2;
        SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER)?;
    }
    Ok(())
}

/// 편집기 창을 막고, `done`이 참이 될 때까지 작은 창을 띄운다. 창이 보이기 전에 `ready`가 배율에 맞는 테마를 받는다.
///
/// # Safety
/// `data`는 `wndproc`이 `GWLP_USERDATA`에서 읽는 값의 포인터이고, 이 함수가 끝날 때까지 살아 있어야 한다.
#[allow(clippy::too_many_arguments)]
pub unsafe fn modal(owner: HWND, class: PCWSTR, title: PCWSTR, client: (i32, i32), wndproc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
    data: isize, done: &Cell<bool>, ready: impl FnOnce(Theme)) -> Result<()> {
    unsafe {
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: module,
            hIcon: LoadIconW(Some(module), PCWSTR(1 as _))?,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&class); // 두 번째부터는 이미 등록되어 있다.
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let hwnd = CreateWindowExW(WS_EX_CONTROLPARENT, class.lpszClassName, title, style,
            CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, Some(owner), None, Some(module), None)?;
        dark_title(hwnd);
        // 편집기와 같은 모니터의 배율로 맞춘 다음 편집기 가운데에 놓는다.
        if let Err(e) = fit_window(hwnd, style, client) {
            let _ = DestroyWindow(hwnd);
            return Err(e);
        }
        let (mut outer, mut own) = (RECT::default(), RECT::default());
        if GetWindowRect(owner, &mut outer).is_ok() && GetWindowRect(hwnd, &mut own).is_ok() {
            let x = (outer.left + outer.right - own.right + own.left) / 2;
            let y = (outer.top + outer.bottom - own.bottom + own.top) / 2;
            let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        ready(Theme::new(fit_client(hwnd, style, client)));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, data);
        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(hwnd, SW_SHOW);

        let mut msg = MSG::default();
        while !done.get() {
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
    Ok(())
}
