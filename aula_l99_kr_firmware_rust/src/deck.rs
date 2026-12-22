//! 키보드의 바로가기 화면이 보내는 숫자패드 신호를 받는다.
//!
//! 화면(`modern`)은 들어올 때 `-`, 나갈 때 `+`, 버튼마다 숫자패드 키 하나를 보낸다. 평소에는
//! `-`와 `+`만 예약하고 버튼 키는 바로가기 화면에 있는 동안에만 예약해, 숫자패드를 그대로 쓸 수 있다.
use crate::settings::{KEYS, SLOTS};
use std::{cell::Cell, sync::mpsc, thread::JoinHandle, time::{Duration, Instant}};
use windows::Win32::{Foundation::*, System::Threading::GetCurrentThreadId, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

#[derive(Clone, Debug, PartialEq)]
pub enum Signal {
    /// 키보드가 다른 화면에 있다.
    Away,
    /// 바로가기 화면이 열렸다.
    Open,
    Press(usize),
    Failed(String),
    /// 더는 신호를 받지 않는다.
    Ended,
}

const ENTER: VIRTUAL_KEY = VK_SUBTRACT;
const LEAVE: VIRTUAL_KEY = VK_ADD;
/// 버튼 순서(`settings::KEYS`)의 키.
const BUTTONS: [VIRTUAL_KEY; SLOTS] = [
    VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4, VK_NUMPAD5,
    VK_NUMPAD6, VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9, VK_DIVIDE, VK_DECIMAL,
];

/// 신호의 뜻을 정한다. Windows와 떼어 놓아 시험할 수 있다.
#[derive(Default)]
struct State { open: bool, pressed: [Option<Instant>; SLOTS] }

impl State {
    /// 터치 한 번이 두 번으로 읽히지 않게 한다.
    const REPEAT: Duration = Duration::from_millis(400);

    fn take(&mut self, key: VIRTUAL_KEY, now: Instant) -> Option<Signal> {
        match key {
            ENTER => { self.open = true; Some(Signal::Open) }
            LEAVE => { *self = Self::default(); Some(Signal::Away) }
            _ => {
                let slot = BUTTONS.iter().position(|b| *b == key).filter(|_| self.open)?;
                let before = self.pressed[slot].replace(now);
                before.is_none_or(|t| now - t >= Self::REPEAT).then_some(Signal::Press(slot))
            }
        }
    }
}

/// 이 스레드가 예약한 키. 버려지면 풀린다. 예약 번호로 키 코드를 그대로 쓴다.
struct Reserved(Vec<VIRTUAL_KEY>);

impl Reserved {
    fn new(keys: &[VIRTUAL_KEY]) -> Result<Self, String> {
        let mut reserved = Self(vec![]);
        for key in keys {
            if unsafe { RegisterHotKey(None, key.0 as i32, MOD_NOREPEAT, key.0 as u32) }.is_err() {
                let name = match *key { ENTER => "-", LEAVE => "+", k => BUTTONS.iter().position(|b| *b == k).map_or("?", |slot| KEYS[slot]) };
                return Err(format!("숫자패드 {name} 키를 이미 다른 프로그램이 쓰고 있습니다. 그 프로그램이나 먼저 켠 L99 프로그램을 닫아 주세요."));
            }
            reserved.0.push(*key);
        }
        Ok(reserved)
    }
}
impl Drop for Reserved {
    fn drop(&mut self) {
        for key in &self.0 {
            let _ = unsafe { UnregisterHotKey(None, key.0 as i32) };
        }
    }
}

/// NumLock이 꺼지면 숫자패드가 화살표 같은 키로 들어온다. 스캔 코드로 원래 버튼을 알아낸다.
/// 따로 있는 화살표 키는 확장 키로 표시되어 구분된다.
fn without_numlock(key: &KBDLLHOOKSTRUCT) -> Option<VIRTUAL_KEY> {
    const SCANS: [(u32, VIRTUAL_KEY, VIRTUAL_KEY); 11] = [
        (0x52, VK_INSERT, VK_NUMPAD0), (0x4f, VK_END, VK_NUMPAD1), (0x50, VK_DOWN, VK_NUMPAD2), (0x51, VK_NEXT, VK_NUMPAD3),
        (0x4b, VK_LEFT, VK_NUMPAD4), (0x4c, VK_CLEAR, VK_NUMPAD5), (0x4d, VK_RIGHT, VK_NUMPAD6), (0x47, VK_HOME, VK_NUMPAD7),
        (0x48, VK_UP, VK_NUMPAD8), (0x49, VK_PRIOR, VK_NUMPAD9), (0x53, VK_DELETE, VK_DECIMAL),
    ];
    if key.flags.contains(LLKHF_EXTENDED) || key.flags.contains(LLKHF_INJECTED) {
        return None;
    }
    SCANS.iter().find(|(scan, seen, _)| *scan == key.scanCode && seen.0 as u32 == key.vkCode).map(|k| k.2)
}

thread_local! {
    /// 가로챈 채 눌려 있는 키(버튼마다 한 비트). 뗄 때도 함께 가로채야 한다.
    static HELD: Cell<u16> = const { Cell::new(0) };
}

unsafe extern "system" fn intercept(code: i32, kind: WPARAM, data: LPARAM) -> LRESULT {
    let handled = code == HC_ACTION as i32 && {
        // SAFETY: HC_ACTION이면 Windows가 유효한 구조체를 넘긴다.
        let key = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        without_numlock(key).is_some_and(|button| {
            let bit = 1 << BUTTONS.iter().position(|b| *b == button).unwrap_or(0);
            let held = HELD.get() & bit != 0;
            if matches!(kind.0 as u32, WM_KEYUP | WM_SYSKEYUP) {
                HELD.set(HELD.get() & !bit);
                return held;
            }
            let combined = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0);
            if !held && !combined {
                HELD.set(HELD.get() | bit);
                let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_HOTKEY, WPARAM(button.0 as usize), LPARAM(0)) };
            }
            held || !combined
        })
    };
    if handled { LRESULT(1) } else { unsafe { CallNextHookEx(None, code, kind, data) } }
}

struct Hook(HHOOK);
impl Hook {
    fn new() -> Option<Self> {
        HELD.set(0);
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(intercept), None, 0) }.ok().map(Self)
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

fn listen(notify: &dyn Fn(Signal)) -> Result<(), String> {
    let _gate = Reserved::new(&[ENTER, LEAVE])?;
    let mut buttons: Option<(Reserved, Option<Hook>)> = None;
    let mut state = State::default();
    notify(Signal::Away);
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message != WM_HOTKEY {
            continue;
        }
        let Some(signal) = state.take(VIRTUAL_KEY(message.wParam.0 as u16), Instant::now()) else { continue };
        match signal {
            Signal::Open if buttons.is_none() => match Reserved::new(&BUTTONS) {
                Ok(reserved) => buttons = Some((reserved, Hook::new())),
                Err(problem) => {
                    // 키를 쓰던 프로그램을 닫고 바로가기에 다시 들어오면 된다.
                    state = State::default();
                    notify(Signal::Failed(problem));
                    continue;
                }
            },
            Signal::Away => buttons = None,
            _ => {}
        }
        notify(signal);
    }
    Ok(())
}

/// 신호를 받는 스레드. 버려지면 멈추고 모든 키를 돌려준다.
pub struct Deck { thread: u32, worker: Option<JoinHandle<()>> }

impl Deck {
    pub fn listen(notify: impl Fn(Signal) + Send + 'static) -> Self {
        let (started, thread) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            // 이 호출이 메시지 줄을 만든다. 그 전에 온 종료 요청은 사라진다.
            let _ = unsafe { PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE) };
            let _ = started.send(unsafe { GetCurrentThreadId() });
            if let Err(problem) = listen(&notify) {
                notify(Signal::Failed(problem));
            }
            notify(Signal::Ended);
        });
        Self { thread: thread.recv().unwrap_or_default(), worker: Some(worker) }
    }
}
impl Drop for Deck {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_work_only_on_the_deck_page() {
        let (mut state, start) = (State::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(state.take(VK_NUMPAD3, at(0)), None);
        assert_eq!(state.take(ENTER, at(0)), Some(Signal::Open));
        assert_eq!(state.take(VK_NUMPAD3, at(10)), Some(Signal::Press(3)));
        assert_eq!(state.take(VK_NUMPAD3, at(60)), None, "한 번의 터치");
        assert_eq!(state.take(VK_DECIMAL, at(70)), Some(Signal::Press(11)), "다른 버튼은 바로 된다");
        assert_eq!(state.take(VK_NUMPAD3, at(900)), Some(Signal::Press(3)));
        assert_eq!(state.take(LEAVE, at(910)), Some(Signal::Away));
        assert_eq!(state.take(VK_NUMPAD3, at(2000)), None);
    }

    #[test]
    fn numpad_is_recognised_without_numlock() {
        let key = |scan, vk: VIRTUAL_KEY, flags| without_numlock(&KBDLLHOOKSTRUCT { scanCode: scan, vkCode: vk.0 as u32, flags, ..Default::default() });
        let none = KBDLLHOOKSTRUCT_FLAGS(0);
        for (scan, vk, name) in [(0x52, VK_INSERT, "0"), (0x4f, VK_END, "1"), (0x4c, VK_CLEAR, "5"), (0x49, VK_PRIOR, "9"), (0x53, VK_DELETE, ".")] {
            let slot = key(scan, vk, none).and_then(|k| BUTTONS.iter().position(|b| *b == k));
            assert_eq!(slot.map(|s| KEYS[s]), Some(name));
            assert_eq!(key(scan, vk, LLKHF_EXTENDED), None, "따로 있는 키는 그대로 통과한다");
        }
        assert_eq!(key(0x4f, VK_NUMPAD1, none), None, "NumLock이 켜져 있으면 예약한 키로 들어온다");
    }
}
