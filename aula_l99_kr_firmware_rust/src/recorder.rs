//! 매크로 녹화 중에 키 입력을 가로챈다. Win 키나 Alt+Tab도 창을 바꾸지 않고 녹화된다.
use anyhow::{Context, Result};
use l99::macros;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use windows::Win32::{Foundation::*, UI::{Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_HANGUL, VK_HANJA}, WindowsAndMessaging::*}};

/// 입력을 받을 창과 메시지 번호.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static MESSAGE: AtomicIsize = AtomicIsize::new(0);

/// 버리면 키 입력이 원래대로 돌아간다.
pub struct Listener(Option<HHOOK>);
impl Drop for Listener {
    fn drop(&mut self) {
        if let Some(hook) = self.0 {
            unsafe { let _ = UnhookWindowsHookEx(hook); }
        }
    }
}

/// 키마다 `message`를 보낸다. WPARAM은 HID 키 번호, LPARAM은 눌렀으면 1이다.
pub fn listen(window: HWND, message: u32) -> Result<Listener> {
    // 화면만 확인할 때는 다른 프로그램의 입력을 건드리지 않는다.
    if cfg!(debug_assertions) && std::env::var_os("L99_OFFLINE").is_some() {
        return Ok(Listener(None));
    }
    WINDOW.store(window.0 as isize, Relaxed);
    MESSAGE.store(message as isize, Relaxed);
    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0) }.context("키 입력을 녹화할 수 없습니다.")?;
    Ok(Listener(Some(hook)))
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: 이 후크의 LPARAM은 호출하는 동안 살아 있는 KBDLLHOOKSTRUCT다.
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        // 다른 프로그램이 만든 입력은 녹화하지 않는다.
        if key.flags.0 & LLKHF_INJECTED.0 == 0 {
            let usage = match VIRTUAL_KEY(key.vkCode as u16) {
                VK_HANGUL => Some(0xe6),
                VK_HANJA => Some(0xe4),
                _ => macros::usage(key.scanCode, key.flags.0 & LLKHF_EXTENDED.0 != 0),
            };
            if let Some(usage) = usage {
                unsafe { let _ = PostMessageW(Some(HWND(WINDOW.load(Relaxed) as _)), MESSAGE.load(Relaxed) as u32, WPARAM(usage as usize), LPARAM((key.flags.0 & LLKHF_UP.0 == 0) as isize)); }
            }
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
