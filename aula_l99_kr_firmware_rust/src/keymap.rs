//! 키 변경. 키보드는 전체 표만 받고 되돌려 주지 않으므로, 바꾼 키를 설정 파일에 기억했다가 늘 전부 보낸다.
//!
//! 값의 형식은 gavindi/Aula_L99_Linux(GPL-2.0)의 분석과 제조사 프로그램의 동작을 대조해 확인했다.
use crate::macros::Macro;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, ffi::{CString, c_char, c_int, c_void}, path::{Path, PathBuf}, ptr::null_mut};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bind {
    /// 눌러도 아무 일도 없다.
    Off,
    /// 조합 키(왼쪽 Ctrl부터 오른쪽 Win까지 한 비트씩)와 일반 키. 조합 키 하나만이면 `usage`는 0이다.
    Key { mods: u8, usage: u8 },
    Media(u16),
    /// 설정의 몇 번째 매크로인가.
    Macro(u8),
}

/// 키 번호별로 바꾼 내용. 없는 키는 원래 기능이다.
pub type Map = BTreeMap<u8, Bind>;

/// 키보드의 키 하나. 자리는 제조사 배치도의 좌표다.
pub struct Key { pub id: u8, pub hid: u8, pub label: &'static str, pub x: i32, pub y: i32, pub w: i32 }
const fn k(id: u8, hid: u8, label: &'static str, x: i32, y: i32, w: i32) -> Key {
    Key { id, hid, label, x, y, w }
}
pub const FN: u8 = 0x60;
/// Fn의 값. 키보드 안에서만 쓰이고 PC에는 전해지지 않는다. 제조사 프로그램도 일반 키와 같은 자리에 넣는다.
const FN_USAGE: u8 = 0xaf;
pub const TO_FN: Bind = Bind::Key { mods: 0, usage: FN_USAGE };
pub const KEYS: [Key; 84] = [
    k(0x01, 0x29, "Esc", 32, 34, 30),
    k(0x02, 0x3a, "F1", 97, 34, 30),
    k(0x03, 0x3b, "F2", 135, 34, 30),
    k(0x04, 0x3c, "F3", 174, 34, 30),
    k(0x05, 0x3d, "F4", 212, 34, 30),
    k(0x06, 0x3e, "F5", 268, 34, 30),
    k(0x07, 0x3f, "F6", 306, 34, 30),
    k(0x08, 0x40, "F7", 345, 34, 30),
    k(0x09, 0x41, "F8", 383, 34, 30),
    k(0x0a, 0x42, "F9", 440, 34, 30),
    k(0x0b, 0x43, "F10", 478, 34, 30),
    k(0x0c, 0x44, "F11", 516, 34, 30),
    k(0x0d, 0x45, "F12", 555, 34, 30),
    k(0x13, 0x35, "`", 32, 83, 30),
    k(0x14, 0x1e, "1", 69, 83, 30),
    k(0x15, 0x1f, "2", 107, 83, 30),
    k(0x16, 0x20, "3", 145, 83, 30),
    k(0x17, 0x21, "4", 184, 83, 30),
    k(0x18, 0x22, "5", 222, 83, 30),
    k(0x19, 0x23, "6", 261, 83, 30),
    k(0x1a, 0x24, "7", 299, 83, 30),
    k(0x1b, 0x25, "8", 337, 83, 30),
    k(0x1c, 0x26, "9", 375, 83, 30),
    k(0x1d, 0x27, "0", 414, 83, 30),
    k(0x1e, 0x2d, "-", 452, 83, 30),
    k(0x1f, 0x2e, "=", 490, 83, 30),
    k(0x25, 0x2b, "Tab", 32, 121, 49),
    k(0x26, 0x14, "Q", 89, 121, 30),
    k(0x27, 0x1a, "W", 127, 121, 30),
    k(0x28, 0x08, "E", 165, 121, 30),
    k(0x29, 0x15, "R", 203, 121, 30),
    k(0x2a, 0x17, "T", 241, 121, 30),
    k(0x2b, 0x1c, "Y", 279, 121, 30),
    k(0x2c, 0x18, "U", 318, 121, 30),
    k(0x2d, 0x0c, "I", 356, 121, 30),
    k(0x2e, 0x12, "O", 394, 121, 30),
    k(0x2f, 0x13, "P", 432, 121, 30),
    k(0x30, 0x2f, "[", 471, 121, 30),
    k(0x31, 0x30, "]", 509, 121, 30),
    k(0x37, 0x39, "Caps", 32, 157, 58),
    k(0x38, 0x04, "A", 98, 157, 30),
    k(0x39, 0x16, "S", 136, 157, 30),
    k(0x3a, 0x07, "D", 175, 157, 30),
    k(0x3b, 0x09, "F", 213, 157, 30),
    k(0x3c, 0x0a, "G", 251, 157, 30),
    k(0x3d, 0x0b, "H", 289, 157, 30),
    k(0x3e, 0x0d, "J", 327, 157, 30),
    k(0x3f, 0x0e, "K", 366, 157, 30),
    k(0x40, 0x0f, "L", 404, 157, 30),
    k(0x41, 0x33, ";", 442, 157, 30),
    k(0x42, 0x34, "'", 480, 157, 30),
    k(0x43, 0x31, "\\", 547, 121, 49),
    k(0x49, 0xe1, "Shift", 32, 196, 77),
    k(0x4a, 0x1d, "Z", 117, 196, 30),
    k(0x4b, 0x1b, "X", 156, 196, 30),
    k(0x4c, 0x06, "C", 194, 196, 30),
    k(0x4d, 0x19, "V", 232, 196, 30),
    k(0x4e, 0x05, "B", 270, 196, 30),
    k(0x4f, 0x11, "N", 308, 196, 30),
    k(0x50, 0x10, "M", 346, 196, 30),
    k(0x51, 0x36, ",", 385, 196, 30),
    k(0x52, 0x37, ".", 423, 196, 30),
    k(0x53, 0x38, "/", 461, 196, 30),
    k(0x54, 0xe5, "Shift", 499, 196, 59),
    k(0x55, 0x28, "Enter", 519, 157, 77),
    k(0x5b, 0xe0, "Ctrl", 32, 235, 39),
    k(0x5c, 0xe3, "Win", 80, 235, 39),
    k(0x5d, 0xe2, "Alt", 127, 235, 39),
    k(0x5e, 0x2c, "Space", 175, 235, 230),
    k(0x60, 0xaf, "Fn", 414, 235, 39),
    k(0x62, 0xe4, "Ctrl", 462, 235, 39),
    k(0x63, 0x50, "←", 528, 235, 30),
    k(0x64, 0x51, "↓", 566, 235, 30),
    k(0x65, 0x52, "↑", 566, 196, 30),
    k(0x66, 0x4f, "→", 604, 235, 30),
    k(0x67, 0x2a, "Back", 529, 83, 67),
    k(0x70, 0x46, "PrtSc", 655, 34, 30),
    k(0x71, 0x47, "ScrLk", 695, 34, 30),
    k(0x73, 0x48, "Pause", 735, 34, 30),
    k(0x75, 0x4a, "Home", 605, 83, 30),
    k(0x76, 0x4b, "PgUp", 605, 121, 30),
    k(0x77, 0x4c, "Del", 605, 34, 30),
    k(0x78, 0x4d, "End", 605, 196, 30),
    k(0x79, 0x4e, "PgDn", 605, 157, 30),
];

const LCTRL: u8 = 1;
const LSHIFT: u8 = 2;
const LALT: u8 = 4;
const LWIN: u8 = 8;

type Target = (&'static str, Bind);
const fn key(name: &'static str, usage: u8) -> Target { (name, Bind::Key { mods: 0, usage }) }
const fn combo(name: &'static str, mods: u8, usage: u8) -> Target { (name, Bind::Key { mods, usage }) }
const fn media(name: &'static str, code: u16) -> Target { (name, Bind::Media(code)) }

/// 고를 수 있는 기능.
pub const TARGETS: &[Target] = &[
    combo("한/영 (오른쪽 Alt)", 0x40, 0), combo("한자 (오른쪽 Ctrl)", 0x10, 0), combo("왼쪽 Ctrl", LCTRL, 0), combo("왼쪽 Shift", LSHIFT, 0),
    combo("왼쪽 Alt", LALT, 0), combo("왼쪽 Win", LWIN, 0), combo("오른쪽 Shift", 0x20, 0), combo("오른쪽 Win", 0x80, 0),
    key("Esc", 0x29), key("Enter", 0x28), key("Back", 0x2a), key("Tab", 0x2b), key("Space", 0x2c), key("Caps", 0x39), key("Ins", 0x49), key("Del", 0x4c),
    key("Home", 0x4a), key("End", 0x4d), key("PgUp", 0x4b), key("PgDn", 0x4e), key("↑", 0x52), key("↓", 0x51), key("←", 0x50), key("→", 0x4f),
    key("PrtSc", 0x46), key("ScrLk", 0x47), key("Pause", 0x48), key("메뉴 키", 0x65), ("Fn", TO_FN),
    media("재생/일시정지", 0xcd), media("정지", 0xb7), media("이전 곡", 0xb6), media("다음 곡", 0xb5),
    media("음량 +", 0xe9), media("음량 -", 0xea), media("음소거", 0xe2), media("계산기", 0x192), media("메일", 0x18a),
    combo("복사", LCTRL, 0x06), combo("붙여넣기", LCTRL, 0x19), combo("잘라내기", LCTRL, 0x1b), combo("실행 취소", LCTRL, 0x1d),
    combo("모두 선택", LCTRL, 0x04), combo("저장", LCTRL, 0x16), combo("찾기", LCTRL, 0x09), combo("화면 캡처", LWIN | LSHIFT, 0x16),
    combo("바탕 화면", LWIN, 0x07), combo("탐색기", LWIN, 0x08), combo("PC 잠금", LWIN, 0x0f), combo("창 닫기", LALT, 0x3d),
    key("A", 0x04), key("B", 0x05), key("C", 0x06), key("D", 0x07), key("E", 0x08), key("F", 0x09), key("G", 0x0a), key("H", 0x0b), key("I", 0x0c),
    key("J", 0x0d), key("K", 0x0e), key("L", 0x0f), key("M", 0x10), key("N", 0x11), key("O", 0x12), key("P", 0x13), key("Q", 0x14), key("R", 0x15),
    key("S", 0x16), key("T", 0x17), key("U", 0x18), key("V", 0x19), key("W", 0x1a), key("X", 0x1b), key("Y", 0x1c), key("Z", 0x1d),
    key("1", 0x1e), key("2", 0x1f), key("3", 0x20), key("4", 0x21), key("5", 0x22), key("6", 0x23), key("7", 0x24), key("8", 0x25), key("9", 0x26), key("0", 0x27),
    key("-", 0x2d), key("=", 0x2e), key("[", 0x2f), key("]", 0x30), key("\\", 0x31), key(";", 0x33), key("'", 0x34), key("`", 0x35), key(",", 0x36), key(".", 0x37), key("/", 0x38),
    key("F1", 0x3a), key("F2", 0x3b), key("F3", 0x3c), key("F4", 0x3d), key("F5", 0x3e), key("F6", 0x3f),
    key("F7", 0x40), key("F8", 0x41), key("F9", 0x42), key("F10", 0x43), key("F11", 0x44), key("F12", 0x45),
    key("Num Lock", 0x53), key("Num /", 0x54), key("Num *", 0x55), key("Num -", 0x56), key("Num +", 0x57), key("Num Enter", 0x58),
    key("Num 1", 0x59), key("Num 2", 0x5a), key("Num 3", 0x5b), key("Num 4", 0x5c), key("Num 5", 0x5d), key("Num 6", 0x5e),
    key("Num 7", 0x5f), key("Num 8", 0x60), key("Num 9", 0x61), key("Num 0", 0x62), key("Num .", 0x63),
];

/// 바꿀 기능을 고르는 전체 키보드의 한 칸.
pub struct Spot { pub name: &'static str, pub bind: Bind, pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

/// 전체 키보드의 가로 칸 수. 보통 키 하나가 8칸이다.
pub const BOARD_WIDTH: i32 = 180;
pub const BOARD_HEIGHT: i32 = 288;
/// 줄마다 위치와 (기능 이름, 너비). 이름이 비면 빈자리다.
const BOARD: [(i32, &[(&str, i32)]); 8] = [
    (0, &[("재생/일시정지", 20), ("정지", 20), ("이전 곡", 20), ("다음 곡", 20), ("음량 -", 20), ("음량 +", 20), ("음소거", 20), ("계산기", 20), ("메일", 20)]),
    (34, &[("복사", 15), ("붙여넣기", 15), ("잘라내기", 15), ("실행 취소", 15), ("모두 선택", 15), ("저장", 15), ("찾기", 15), ("화면 캡처", 15), ("바탕 화면", 15), ("탐색기", 15), ("PC 잠금", 15), ("창 닫기", 15)]),
    (78, &[("Esc", 8), ("", 8), ("F1", 8), ("F2", 8), ("F3", 8), ("F4", 8), ("", 4), ("F5", 8), ("F6", 8), ("F7", 8), ("F8", 8), ("", 4), ("F9", 8), ("F10", 8), ("F11", 8), ("F12", 8),
        ("", 2), ("PrtSc", 8), ("ScrLk", 8), ("Pause", 8)]),
    (118, &[("`", 8), ("1", 8), ("2", 8), ("3", 8), ("4", 8), ("5", 8), ("6", 8), ("7", 8), ("8", 8), ("9", 8), ("0", 8), ("-", 8), ("=", 8), ("Back", 16),
        ("", 2), ("Ins", 8), ("Home", 8), ("PgUp", 8), ("", 2), ("Num Lock", 8), ("Num /", 8), ("Num *", 8), ("Num -", 8)]),
    (152, &[("Tab", 12), ("Q", 8), ("W", 8), ("E", 8), ("R", 8), ("T", 8), ("Y", 8), ("U", 8), ("I", 8), ("O", 8), ("P", 8), ("[", 8), ("]", 8), ("\\", 12),
        ("", 2), ("Del", 8), ("End", 8), ("PgDn", 8), ("", 2), ("Num 7", 8), ("Num 8", 8), ("Num 9", 8), ("Num +", 8)]),
    (186, &[("Caps", 14), ("A", 8), ("S", 8), ("D", 8), ("F", 8), ("G", 8), ("H", 8), ("J", 8), ("K", 8), ("L", 8), (";", 8), ("'", 8), ("Enter", 18),
        ("", 28), ("Num 4", 8), ("Num 5", 8), ("Num 6", 8)]),
    (220, &[("왼쪽 Shift", 18), ("Z", 8), ("X", 8), ("C", 8), ("V", 8), ("B", 8), ("N", 8), ("M", 8), (",", 8), (".", 8), ("/", 8), ("오른쪽 Shift", 22),
        ("", 10), ("↑", 8), ("", 10), ("Num 1", 8), ("Num 2", 8), ("Num 3", 8), ("Num Enter", 8)]),
    (254, &[("왼쪽 Ctrl", 10), ("왼쪽 Win", 10), ("왼쪽 Alt", 10), ("Space", 40), ("한/영 (오른쪽 Alt)", 10), ("오른쪽 Win", 10), ("Fn", 10), ("메뉴 키", 10), ("한자 (오른쪽 Ctrl)", 10),
        ("", 2), ("←", 8), ("↓", 8), ("→", 8), ("", 2), ("Num 0", 16), ("Num .", 8)]),
];

pub fn board() -> Vec<Spot> {
    let mut all = vec![];
    for (y, row) in BOARD {
        let mut x = 0;
        for (name, w) in row {
            if let Some((name, bind)) = TARGETS.iter().find(|t| t.0 == *name) {
                let h = if matches!(*name, "Num +" | "Num Enter") { 68 } else { 34 };
                all.push(Spot { name, bind: *bind, x, y, w: *w, h });
            }
            x += w;
        }
    }
    all
}

impl Spot {
    /// 키 위에 적을 이름. 자리로 알 수 있는 말은 뺀다.
    pub fn label(&self) -> &'static str {
        let name = self.name.split(" (").next().unwrap_or(self.name).trim_end_matches(" 키");
        ["왼쪽 ", "오른쪽 ", "Num "].iter().find_map(|p| name.strip_prefix(p)).map_or(name, |n| if n == "Lock" { "Num" } else { n })
    }
}

/// 바꾸지 않았을 때의 기능.
pub fn original(id: u8) -> Option<Bind> {
    let hid = KEYS.iter().find(|k| k.id == id)?.hid as i32;
    convert([hid, 2, hid, 0, 0]).map(|c| c.1)
}

const MODS: [&str; 8] = ["Ctrl", "Shift", "Alt", "Win", "한자", "R Shift", "한/영", "R Win"];

impl Bind {
    pub fn name(self) -> String {
        if let Some(target) = TARGETS.iter().find(|t| t.1 == self) {
            return target.0.into();
        }
        match self {
            Self::Off => "사용 안 함".into(),
            Self::Media(code) => format!("미디어 {code:#x}"),
            Self::Macro(i) => format!("매크로 {}", i + 1),
            Self::Key { mods, usage } => {
                let mut parts: Vec<_> = MODS.iter().enumerate().filter(|(i, _)| mods >> i & 1 != 0).map(|(_, n)| n.to_string()).collect();
                if usage != 0 {
                    parts.push(Self::Key { mods: 0, usage }.plain().map_or_else(|| format!("키 {usage:#x}"), Into::into));
                }
                parts.join("+")
            }
        }
    }

    fn plain(self) -> Option<&'static str> {
        TARGETS.iter().find(|t| t.1 == self).map(|t| t.0)
    }

    /// 배치도의 키 위에 적을 짧은 이름.
    pub fn short(self) -> String {
        match self {
            Self::Off => "×".into(),
            Self::Key { mods, usage: 0 } if mods.is_power_of_two() => MODS[mods.trailing_zeros() as usize].into(),
            Self::Media(0xcd) => "재생".into(),
            Self::Macro(i) => format!("M{}", i + 1),
            _ => self.name(),
        }
    }

    fn entry(self, macros: &[Macro]) -> Result<[u8; 4]> {
        const BAD: &str = "보낼 수 없는 키 설정이 있습니다.";
        Ok(match self {
            Self::Off => [5, 3, 0, 0],
            Self::Key { mods, usage } => {
                ensure!((mods != 0 && usage == 0) || (0x04..=0x73).contains(&usage) || self == TO_FN, BAD);
                [2, mods, usage, 0]
            }
            Self::Media(code) => {
                ensure!(TARGETS.iter().any(|t| t.1 == self), BAD);
                [3, code as u8, (code >> 8) as u8, 0]
            }
            Self::Macro(i) => macros.get(i as usize).filter(|m| !m.steps.is_empty()).context("키에 묶은 매크로가 비어 있습니다. 먼저 녹화해 주세요.")?.entry(i),
        })
    }
}

pub fn label(id: u8) -> &'static str {
    KEYS.iter().find(|k| k.id == id).map_or("?", |k| k.label)
}

/// Fn으로 쓸 수 있는 키가 하나도 없는가.
pub fn without_fn(map: &Map) -> bool {
    map.contains_key(&FN) && !map.values().any(|b| *b == TO_FN)
}

/// 키보드에 보낼 전체 표. 키 번호 × 4 자리에 네 바이트씩이고, 0은 원래 기능이다.
pub fn table(map: &Map, macros: &[Macro]) -> Result<[[u8; 64]; 9]> {
    let mut all = [0; 64 * 9];
    for (id, bind) in map {
        ensure!(KEYS.iter().any(|k| k.id == *id), "이 키보드에 없는 키가 설정에 있습니다.");
        let at = *id as usize * 4;
        all[at..at + 4].copy_from_slice(&bind.entry(macros)?);
    }
    all[64 * 9 - 2..].copy_from_slice(&[0xaa, 0x55]);
    Ok(std::array::from_fn(|i| all[i * 64..][..64].try_into().unwrap()))
}

// ── AULA 프로그램의 설정 가져오기 ──
// Windows에 들어 있는 SQLite로 읽기만 한다.
#[link(name = "winsqlite3", kind = "raw-dylib")]
unsafe extern "C" {
    fn sqlite3_open_v2(path: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, len: c_int, statement: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(statement: *mut c_void) -> c_int;
    fn sqlite3_column_int(statement: *mut c_void, column: c_int) -> c_int;
    fn sqlite3_finalize(statement: *mut c_void) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
}

fn query(path: &Path, sql: &str) -> Result<Vec<[i32; 5]>> {
    const READ_ONLY: c_int = 1;
    const ROW: c_int = 100;
    const DONE: c_int = 101;
    let (path, sql) = (CString::new(path.to_string_lossy().as_bytes())?, CString::new(sql)?);
    let (mut db, mut statement, mut rows) = (null_mut(), null_mut(), vec![]);
    // SAFETY: 문자열은 호출하는 동안 살아 있고, 열지 못했어도 close와 finalize는 null을 받는다.
    let ok = unsafe {
        let mut ok = sqlite3_open_v2(path.as_ptr(), &mut db, READ_ONLY, std::ptr::null()) == 0
            && sqlite3_prepare_v2(db, sql.as_ptr(), -1, &mut statement, null_mut()) == 0;
        while ok {
            match sqlite3_step(statement) {
                ROW => rows.push(std::array::from_fn(|i| sqlite3_column_int(statement, i as c_int))),
                code => { ok = code == DONE; break }
            }
        }
        sqlite3_finalize(statement);
        sqlite3_close(db);
        ok
    };
    ensure!(ok, "AULA 프로그램의 설정을 읽을 수 없습니다. AULA 프로그램을 닫고 다시 시도해 주세요.");
    Ok(rows)
}

/// 제조사 프로그램이 저장한 한 줄(키, 종류, 값 3개)을 바꾼다. 매크로·마우스 등은 지원하지 않는다.
fn convert([hid, kind, value, mods, _]: [i32; 5]) -> Option<(u8, Bind)> {
    const MEDIA: [u16; 7] = [0xcd, 0xb7, 0xb6, 0xb5, 0xe9, 0xea, 0xe2];
    let id = KEYS.iter().find(|k| k.hid as i32 == hid)?.id;
    let bind = match kind {
        1 => Bind::Off,
        2 => match (value, u8::try_from(mods).ok()?) {
            (0xe0..=0xe7, 0) => Bind::Key { mods: 1 << (value - 0xe0), usage: 0 },
            (_, mods) => Bind::Key { mods, usage: value.try_into().ok()? },
        },
        6 => Bind::Media(*MEDIA.get(usize::try_from(value - 1).ok()?)?),
        _ => return None,
    };
    bind.entry(&[]).ok()?;
    Some((id, bind))
}

pub fn aula_database() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("AULA L99 Driver Files/db/AULA L99_datav1.db")
}

/// 지금 쓰는 프로필의 키 설정과, 옮기지 못한 개수.
pub fn import(path: &Path) -> Result<(Map, usize)> {
    if !path.exists() {
        bail!("이 PC에서 AULA L99 프로그램의 설정을 찾지 못했습니다.");
    }
    let rows = query(path, "SELECT key_code, macro_type, macro_value, macro_value2, macro_value3 FROM t_key_macro_data \
        WHERE fn_layer = 0 AND macro_type <> 0 AND profile = (SELECT profile FROM t_profile_data WHERE status = 1 LIMIT 1) ORDER BY key_id")
        .context("키 설정 가져오기")?;
    let map: Map = rows.iter().filter_map(|r| convert(*r)).collect();
    Ok((map, rows.iter().filter(|r| convert(**r).is_none()).count()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_matches_reference() {
        // 분석 자료의 기록: Pause 끄기는 460번, Caps Lock → Esc와 음량 +는 220번 자리.
        let flat = |map: &Map| table(map, &[]).unwrap().concat();
        let one = |id, bind| flat(&Map::from([(id, bind)]));
        assert_eq!(one(0x73, Bind::Off)[460..464], [5, 3, 0, 0]);
        assert_eq!(one(0x37, Bind::Key { mods: 0, usage: 0x29 })[220..224], [2, 0, 0x29, 0]);
        assert_eq!(one(0x37, Bind::Media(0xe9))[220..224], [3, 0xe9, 0, 0]);
        // 제조사 프로그램은 조합 키를 일반 키 칸이 아니라 조합 키 칸에 넣는다.
        let fn_key = one(FN, Bind::Key { mods: 0x40, usage: 0 });
        assert_eq!(fn_key[384..388], [2, 0x40, 0, 0]);
        assert_eq!(fn_key.iter().filter(|b| **b != 0).count(), 4);
        // 제조사 프로그램은 Fn의 번호를 일반 키 칸에 그대로 넣는다.
        assert_eq!(one(0x73, TO_FN)[460..464], [2, 0, 0xaf, 0]);
        let empty = flat(&Map::new());
        assert_eq!((&empty[574..], empty[..574].iter().all(|b| *b == 0)), (&[0xaa, 0x55][..], true));
    }

    #[test]
    fn every_target_can_be_sent_and_bad_ones_cannot() {
        let all: Vec<_> = TARGETS.iter().collect();
        for (i, (name, bind)) in all.iter().enumerate() {
            assert!(bind.entry(&[]).is_ok(), "{name}");
            assert!(all[i + 1..].iter().all(|t| t.1 != *bind && t.0 != *name), "{name}");
        }
        for bind in [Bind::Key { mods: 0, usage: 0 }, Bind::Key { mods: 0, usage: 0xe6 }, Bind::Key { mods: 1, usage: 0xaf }, Bind::Media(1), Bind::Macro(0)] {
            assert!(table(&Map::from([(FN, bind)]), &[]).is_err());
        }
        assert!(table(&Map::from([(0, Bind::Off)]), &[]).is_err());
        // 전체 키보드에는 모든 기능이 한 번씩 있고 서로 겹치지 않는다.
        let board = board();
        assert_eq!(board.len(), all.len());
        for (i, a) in board.iter().enumerate() {
            assert!(a.x + a.w <= BOARD_WIDTH && a.y + a.h <= BOARD_HEIGHT, "{}", a.name);
            for b in &board[i + 1..] {
                assert!(a.bind != b.bind, "{}", a.name);
                assert!(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y, "{} {}", a.name, b.name);
            }
        }
        assert_eq!((original(0x37), original(FN)), (Some(Bind::Key { mods: 0, usage: 0x39 }), Some(TO_FN)));
        let ralt = (FN, Bind::Key { mods: 0x40, usage: 0 });
        assert_eq!([Map::new(), Map::from([ralt]), Map::from([ralt, (0x73, TO_FN)])].map(|m| without_fn(&m)), [false, true, false]);
        // 원래 키는 모두 다른 키에 줄 수 있어야 한다.
        for key in &KEYS {
            let bind = convert([key.hid as i32, 2, key.hid as i32, 0, 0]).unwrap().1;
            assert!(all.iter().any(|t| t.1 == bind), "{}", key.label);
        }
    }

    #[test]
    fn vendor_rows_convert() {
        assert_eq!(convert([175, 2, 230, 0, 0]), Some((FN, Bind::Key { mods: 0x40, usage: 0 })));
        assert_eq!(convert([72, 2, 175, 0, 0]), Some((0x73, TO_FN)));
        assert_eq!(convert([75, 2, 77, 0, 0]), Some((0x76, Bind::Key { mods: 0, usage: 0x4d })));
        assert_eq!(convert([77, 1, 1, 0, 0]), Some((0x78, Bind::Off)));
        assert_eq!(convert([57, 6, 5, 0, 0]), Some((0x37, Bind::Media(0xe9))));
        assert_eq!(convert([6, 2, 6, 1, 0]), Some((0x4c, Bind::Key { mods: 1, usage: 6 })));
        for unknown in [[57, 3, 1, 0, 0], [57, 6, 0, 0, 0], [57, 6, 8, 0, 0], [1, 1, 1, 0, 0], [57, 2, 300, 0, 0]] {
            assert_eq!(convert(unknown), None);
        }
        assert!(import(Path::new("없는 파일")).is_err());
    }

    /// 이 PC의 AULA 설정을 읽어 본다. 아무것도 쓰지 않는다.
    #[test]
    #[ignore = "AULA 프로그램이 설치된 PC에서만 된다"]
    fn reads_installed_vendor_settings() {
        let (map, skipped) = import(&aula_database()).unwrap();
        for (id, bind) in &map { println!("{} → {}", label(*id), bind.name()); }
        println!("건너뜀 {skipped}");
    }
}
