//! 바로가기 버튼으로 단축키를 누르고 문구를 입력한다. 지금 쓰는 창이 직접 친 것처럼 받는다.
use crate::{keymap::{Bind, TARGETS, TO_FN}, macros};
use anyhow::{Context, Result, ensure};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// 조합 키(Ctrl, Shift, Alt, Win 순서로 한 비트씩)와 HID 키 번호 하나.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut { pub mods: u8, pub usage: u8 }

const MODS: [(&str, u8, VIRTUAL_KEY); 4] = [("Ctrl", 0xe0, VK_LCONTROL), ("Shift", 0xe1, VK_LSHIFT), ("Alt", 0xe2, VK_LMENU), ("Win", 0xe3, VK_LWIN)];
const ALIASES: [(&str, &str); 8] = [
    ("Escape", "Esc"), ("Backspace", "Back"), ("Insert", "Ins"), ("Delete", "Del"), ("PageUp", "PgUp"), ("PageDown", "PgDn"), ("PrintScreen", "PrtSc"), ("Return", "Enter"),
];

impl Shortcut {
    pub const LOCK: Self = Self { mods: 8, usage: 0x0f };

    /// "Win+Shift+S"처럼 적은 단축키.
    pub fn parse(text: &str) -> Result<Self> {
        let mut parts: Vec<_> = text.split('+').map(str::trim).collect();
        let name = parts.pop().unwrap_or_default();
        let mut mods = 0;
        for part in parts {
            let at = MODS.iter().position(|m| m.0.eq_ignore_ascii_case(part)).with_context(|| format!("단축키의 '{part}'을 알 수 없습니다. Ctrl, Shift, Alt, Win을 쓸 수 있습니다."))?;
            mods |= 1 << at;
        }
        let name = ALIASES.iter().find(|a| a.0.eq_ignore_ascii_case(name)).map_or(name, |a| a.1);
        let usage = TARGETS.iter().filter(|t| t.1 != TO_FN).find_map(|(known, bind)| match bind {
            Bind::Key { mods: 0, usage } if known.eq_ignore_ascii_case(name) => Some(*usage),
            _ => None,
        });
        let shortcut = Self { mods, usage: usage.context("단축키는 Ctrl+C처럼 적어 주세요.")? };
        shortcut.check()?;
        Ok(shortcut)
    }

    /// Windows가 막거나, 바로가기 버튼의 신호와 섞이는 키는 쓸 수 없다.
    pub fn check(self) -> Result<()> {
        ensure!(!(self.mods == 5 && self.usage == 0x4c), "Ctrl+Alt+Del은 Windows가 막아 프로그램이 누를 수 없습니다.");
        ensure!(key(self.usage).is_some(), "이 키는 단축키로 쓸 수 없습니다. 숫자패드와 Pause 키는 뺐습니다.");
        Ok(())
    }

    pub fn name(self) -> String {
        let mods = [3, 0, 2, 1].into_iter().filter(|i| self.mods >> i & 1 != 0).map(|i| MODS[i].0);
        let last = TARGETS.iter().find(|t| t.1 == Bind::Key { mods: 0, usage: self.usage }).map_or("?", |t| t.0);
        mods.chain([last]).collect::<Vec<_>>().join("+")
    }

    fn inputs(self) -> Option<Vec<INPUT>> {
        let mut keys: Vec<_> = MODS.iter().enumerate().filter(|(i, _)| self.mods >> i & 1 != 0).map(|(_, m)| (m.1, m.2)).collect();
        keys.push((self.usage, key(self.usage)?));
        let down = keys.iter().map(|k| stroke(*k, false));
        Some(down.chain(keys.iter().rev().map(|k| stroke(*k, true))).collect())
    }

    pub fn press(self) -> Result<()> {
        send(&self.inputs().context("이 키는 단축키로 쓸 수 없습니다.")?)
    }
}

/// 단축키를 고르려고 누르는 키를 모은다. 조합 키가 아닌 키를 누르면 끝난다.
#[derive(Default)]
pub struct Catch { mods: u8 }
impl Catch {
    pub fn push(&mut self, usage: u8, down: bool) -> Option<Shortcut> {
        if (0xe0..=0xe7).contains(&usage) {
            let bit = 1 << ((usage - 0xe0) % 4);
            if down { self.mods |= bit } else { self.mods &= !bit }
            return None;
        }
        down.then_some(Shortcut { mods: self.mods, usage })
    }
}

/// HID 키 번호의 Windows 키.
fn key(usage: u8) -> Option<VIRTUAL_KEY> {
    Some(match usage {
        0x04..=0x1d => VIRTUAL_KEY(b'A' as u16 + usage as u16 - 0x04),
        0x1e..=0x26 => VIRTUAL_KEY(b'1' as u16 + usage as u16 - 0x1e),
        0x27 => VK_0,
        0x28 => VK_RETURN, 0x29 => VK_ESCAPE, 0x2a => VK_BACK, 0x2b => VK_TAB, 0x2c => VK_SPACE,
        0x2d => VK_OEM_MINUS, 0x2e => VK_OEM_PLUS, 0x2f => VK_OEM_4, 0x30 => VK_OEM_6, 0x31 => VK_OEM_5,
        0x33 => VK_OEM_1, 0x34 => VK_OEM_7, 0x35 => VK_OEM_3, 0x36 => VK_OEM_COMMA, 0x37 => VK_OEM_PERIOD, 0x38 => VK_OEM_2,
        0x39 => VK_CAPITAL,
        0x3a..=0x45 => VIRTUAL_KEY(VK_F1.0 + usage as u16 - 0x3a),
        0x46 => VK_SNAPSHOT, 0x47 => VK_SCROLL,
        0x49 => VK_INSERT, 0x4a => VK_HOME, 0x4b => VK_PRIOR, 0x4c => VK_DELETE, 0x4d => VK_END, 0x4e => VK_NEXT,
        0x4f => VK_RIGHT, 0x50 => VK_LEFT, 0x51 => VK_DOWN, 0x52 => VK_UP,
        0x65 => VK_APPS,
        _ => return None,
    })
}

fn input(ki: KEYBDINPUT) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn stroke((usage, vk): (u8, VIRTUAL_KEY), up: bool) -> INPUT {
    // 스캔 코드만 보는 게임과 원격 데스크톱도 알아듣게 함께 적는다.
    let scan = [false, true].into_iter().flat_map(|e| (1..0x60).map(move |s| (s, e))).find(|(s, e)| macros::usage(*s, *e) == Some(usage));
    let (scan, extended) = scan.unwrap_or_default();
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if extended { flags |= KEYEVENTF_EXTENDEDKEY }
    if up { flags |= KEYEVENTF_KEYUP }
    input(KEYBDINPUT { wVk: vk, wScan: scan as u16, dwFlags: flags, ..Default::default() })
}

fn send(inputs: &[INPUT]) -> Result<()> {
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    ensure!(sent as usize == inputs.len(), "Windows가 입력을 막았습니다. 다른 창을 누르고 다시 해 주세요.");
    Ok(())
}

/// 한/영 상태와 상관없이 글자를 그대로 입력한다.
pub fn write(text: &str) -> Result<()> {
    let inputs: Vec<_> = text.encode_utf16().flat_map(|unit| [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP]
        .map(|flags| input(KEYBDINPUT { wScan: unit, dwFlags: flags, ..Default::default() }))).collect();
    send(&inputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_read_and_named() {
        for (text, name) in [("win + shift+s", "Win"), ("Ctrl+C", ""), ("F5", ""), ("ctrl+alt+Delete", "bad"), ("Alt+Tab", "")] {
            match (Shortcut::parse(text), name) {
                (Err(_), "bad") => {}
                (Ok(s), "Win") => assert_eq!(s.name(), "Win+Shift+S"),
                (Ok(s), _) => assert_eq!(s.name(), text),
                (Err(e), _) => panic!("{text}: {e}"),
            }
        }
        for bad in ["", "Ctrl", "Ctrl+", "Foo+C", "Num 1", "Ctrl+Num +", "Pause", "복사"] {
            assert!(Shortcut::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn every_usable_key_survives_naming_and_has_a_scan_code() {
        for usage in 4..=0x73 {
            let one = Shortcut { mods: 3, usage };
            if one.check().is_ok() {
                assert_eq!(Shortcut::parse(&one.name()).unwrap(), one);
                let all = one.inputs().unwrap();
                assert_eq!(all.len(), 6);
                assert!(all.iter().all(|i| unsafe { i.Anonymous.ki.wScan } != 0), "{usage:#x}");
            }
        }
    }

    #[test]
    fn keys_are_released_in_reverse() {
        let all = Shortcut { mods: 8, usage: 0x50 }.inputs().unwrap();
        let seen: Vec<_> = all.iter().map(|i| unsafe { (i.Anonymous.ki.wVk, i.Anonymous.ki.dwFlags.contains(KEYEVENTF_KEYUP), i.Anonymous.ki.dwFlags.contains(KEYEVENTF_EXTENDEDKEY)) }).collect();
        assert_eq!(seen, [(VK_LWIN, false, true), (VK_LEFT, false, true), (VK_LEFT, true, true), (VK_LWIN, true, true)]);
    }

    #[test]
    fn catching_ends_with_the_first_ordinary_key() {
        let mut catch = Catch::default();
        for (usage, down) in [(0x06, false), (0xe0, true), (0xe0, false), (0xe7, true), (0xe1, true)] {
            assert_eq!(catch.push(usage, down), None);
        }
        assert_eq!(catch.push(0x16, true), Some(Shortcut { mods: 10, usage: 0x16 }));
    }
}
