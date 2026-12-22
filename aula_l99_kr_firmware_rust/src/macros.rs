//! 매크로: 녹화한 키 입력. 키보드에 저장되어 편집기 없이도 재생된다.
//!
//! 형식은 gavindi/Aula_L99_Linux(GPL-2.0)의 통신 기록과 제조사 프로그램의 동작을 대조해 확인했다.
//! 앞 400바이트는 매크로 100개의 자리표(u32)이고, 매크로마다 항목 수(u16)를 담은 8바이트 뒤에 4바이트 항목이 이어진다.
//! 항목은 키([0, 0, 키, 누름 B0/뗌 30])와 기다림([ms(u16), 0, 50])이 번갈아 온다.
use crate::keymap::{Bind, Map};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub const MOST: usize = 9;
/// 모든 매크로를 더한 단계 수. 제조사 프로그램의 한도(매크로 수를 더해 337)보다 조금 적다.
pub const STEPS: usize = 320;
/// 제조사 프로그램이 보내는 가장 짧은 간격.
const SHORTEST: u16 = 10;
const LONGEST: u16 = 10_000;
/// 간격을 그대로 두지 않을 때 쓰는 값.
const EVEN: u16 = 20;
const TABLE: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// USB HID 키 번호. 조합 키는 E0~E7이다.
    pub key: u8,
    pub down: bool,
    /// 다음 단계까지 기다릴 시간(ms).
    pub wait: u16,
}

/// 순서가 키보드에 보내는 값이다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Play { #[default] Once, Times, Toggle, Hold }
pub const PLAYS: [(Play, &str); 4] = [(Play::Once, "한 번"), (Play::Times, "여러 번"), (Play::Toggle, "다시 누르면 멈춤"), (Play::Hold, "누르는 동안")];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Macro { pub name: String, pub steps: Vec<Step>, pub play: Play, pub times: u8 }
impl Default for Macro {
    fn default() -> Self {
        Self { name: String::new(), steps: vec![], play: Play::Once, times: 2 }
    }
}

impl Macro {
    pub fn title(&self, i: usize) -> String {
        if self.name.trim().is_empty() { format!("매크로 {}", i + 1) } else { self.name.trim().into() }
    }

    /// "Ctrl↓ C↓ C↑ Ctrl↑"
    pub fn text(&self) -> String {
        text(&self.steps)
    }

    pub fn length(&self) -> Duration {
        Duration::from_millis(self.steps.iter().map(|s| s.wait as u64).sum())
    }

    /// 키에 묶을 때 보낼 네 바이트.
    pub(crate) fn entry(&self, i: u8) -> [u8; 4] {
        [6, i, self.play as u8, if self.play == Play::Times { self.times.max(1) } else { 0 }]
    }

    /// 마지막에 누른 키 하나를 되돌린다. 누른 채로 남는 키가 없게 한다.
    pub fn undo(&mut self) {
        let Some(last) = self.steps.iter().rposition(|s| s.down) else { return self.steps.clear() };
        let key = self.steps[last].key;
        let up = self.steps[last..].iter().position(|s| !s.down && s.key == key).map(|n| last + n);
        if let Some(up) = up {
            self.steps.remove(up);
        }
        self.steps.remove(last);
    }
}

pub fn text(steps: &[Step]) -> String {
    steps.iter().map(|s| format!("{}{}", key_name(s.key), if s.down { "↓" } else { "↑" })).collect::<Vec<_>>().join("  ")
}

fn key_name(key: u8) -> String {
    match key {
        0xe0..=0xe7 => Bind::Key { mods: 1 << (key - 0xe0), usage: 0 },
        usage => Bind::Key { mods: 0, usage },
    }.short()
}

/// 매크로 하나를 지우고, 그 뒤 매크로를 묶은 키의 번호를 당긴다.
pub fn remove(macros: &mut Vec<Macro>, map: &mut Map, at: usize) {
    macros.remove(at);
    map.retain(|_, bind| *bind != Bind::Macro(at as u8));
    for bind in map.values_mut() {
        if let Bind::Macro(i) = bind && *i as usize > at {
            *i -= 1;
        }
    }
}

/// 키보드에 보낼 매크로 전체. 전에 있던 매크로는 모두 바뀐다.
pub fn table(macros: &[Macro]) -> Result<Vec<[u8; 64]>> {
    ensure!(macros.len() <= MOST, "매크로는 {MOST}개까지 넣을 수 있습니다.");
    ensure!(macros.iter().map(|m| m.steps.len()).sum::<usize>() <= STEPS, "매크로가 너무 깁니다. 모두 더해 {STEPS}단계까지 넣을 수 있습니다.");
    let mut all = vec![0; TABLE];
    for (i, one) in macros.iter().enumerate() {
        let at = if one.steps.is_empty() { u32::MAX } else { all.len() as u32 };
        all[i * 4..][..4].copy_from_slice(&at.to_le_bytes());
        if one.steps.is_empty() {
            continue;
        }
        all.extend((one.steps.len() as u64 * 2).to_le_bytes());
        for step in &one.steps {
            let [low, high] = step.wait.max(SHORTEST).to_le_bytes();
            all.extend([0, 0, step.key, if step.down { 0xb0 } else { 0x30 }, low, high, 0, 0x50]);
        }
    }
    // 끝 표시는 내용과 겹치지 않는 묶음의 마지막 두 바이트다.
    let blocks = all.len() / 64 + if all.len().is_multiple_of(64) { 1 } else { 2 };
    all.resize(blocks * 64, 0);
    all[blocks * 64 - 2..].copy_from_slice(&[0xaa, 0x55]);
    Ok(all.as_chunks::<64>().0.to_vec())
}

/// 녹화 중인 키 입력.
pub struct Recorder { steps: Vec<Step>, held: Vec<u8>, last: Option<Instant>, exact: bool, room: usize }
impl Recorder {
    /// `room`은 더 넣을 수 있는 단계 수, `exact`는 누른 간격을 그대로 둘지다.
    pub fn new(room: usize, exact: bool) -> Self {
        Self { steps: vec![], held: vec![], last: None, exact, room }
    }

    /// 키 하나가 눌리거나 떼졌다. 자리가 없으면 거짓.
    pub fn push(&mut self, key: u8, down: bool, now: Instant) -> bool {
        let at = self.held.iter().position(|k| *k == key);
        match (down, at) {
            // 누르고 있으면 반복해서 오는 신호와, 녹화 전에 누른 키를 떼는 신호는 버린다.
            (true, Some(_)) | (false, None) => return true,
            // 누른 키를 모두 뗄 자리는 남긴다.
            (true, None) if self.steps.len() + self.held.len() + 2 > self.room => return false,
            (true, None) => self.held.push(key),
            (false, Some(at)) => { self.held.remove(at); }
        }
        if let (Some(step), Some(last)) = (self.steps.last_mut(), self.last) && self.exact {
            step.wait = now.duration_since(last).as_millis().clamp(SHORTEST as u128, LONGEST as u128) as u16;
        }
        self.steps.push(Step { key, down, wait: EVEN });
        self.last = Some(now);
        true
    }

    /// 아직 누르고 있는 키는 뗀 것으로 끝낸다.
    pub fn finish(mut self) -> Vec<Step> {
        while let Some(key) = self.held.pop() {
            self.steps.push(Step { key, down: false, wait: EVEN });
        }
        self.steps
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
}

/// 키보드가 보낸 스캔 코드를 HID 키 번호로 바꾼다. 자판 배열이나 한/영 상태와 상관없다.
pub fn usage(scan: u32, extended: bool) -> Option<u8> {
    const PLAIN: [u8; 0x59] = [
        0, 0x29, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2d, 0x2e, 0x2a, 0x2b,
        0x14, 0x1a, 0x08, 0x15, 0x17, 0x1c, 0x18, 0x0c, 0x12, 0x13, 0x2f, 0x30, 0x28, 0xe0, 0x04, 0x16,
        0x07, 0x09, 0x0a, 0x0b, 0x0d, 0x0e, 0x0f, 0x33, 0x34, 0x35, 0xe1, 0x31, 0x1d, 0x1b, 0x06, 0x19,
        0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xe5, 0x55, 0xe2, 0x2c, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e,
        0x3f, 0x40, 0x41, 0x42, 0x43, 0x48, 0x47, 0x5f, 0x60, 0x61, 0x56, 0x5c, 0x5d, 0x5e, 0x57, 0x59,
        0x5a, 0x5b, 0x62, 0x63, 0, 0, 0x64, 0x44, 0x45,
    ];
    let key = if extended {
        match scan {
            0x1c => 0x58, 0x1d => 0xe4, 0x35 => 0x54, 0x37 => 0x46, 0x38 => 0xe6, 0x45 => 0x53, 0x46 => 0x48,
            0x47 => 0x4a, 0x48 => 0x52, 0x49 => 0x4b, 0x4b => 0x50, 0x4d => 0x4f, 0x4f => 0x4d, 0x50 => 0x51, 0x51 => 0x4e,
            0x52 => 0x49, 0x53 => 0x4c, 0x5b => 0xe3, 0x5c => 0xe7, 0x5d => 0x65,
            _ => 0,
        }
    } else {
        *PLAIN.get(scan as usize)?
    };
    (key != 0).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap;

    fn tap(key: u8) -> [Step; 2] {
        [true, false].map(|down| Step { key, down, wait: 10 })
    }

    /// 분석 자료의 기록: "go"가 든 매크로 뒤에 "xxyyzz"를 녹화해 저장한 묶음.
    #[test]
    fn table_matches_capture() {
        let of = |keys: &[u8]| Macro { steps: keys.iter().flat_map(|k| tap(*k)).collect(), ..Default::default() };
        let blocks = table(&[of(&[0x0a, 0x12]), of(&[0x1b, 0x1b, 0x1c, 0x1c, 0x1d, 0x1d])]).unwrap();
        let all = blocks.concat();
        assert_eq!(blocks.len(), 10);
        assert_eq!(all[..8], [0x90, 1, 0, 0, 0xb8, 1, 0, 0]);
        assert!(all[8..400].iter().all(|b| *b == 0));
        assert_eq!(all[400..416], [8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0a, 0xb0, 10, 0, 0, 0x50]);
        assert_eq!(all[416..424], [0, 0, 0x0a, 0x30, 10, 0, 0, 0x50]);
        assert_eq!(all[440..456], [0x18, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x1b, 0xb0, 10, 0, 0, 0x50]);
        assert!(all[440 + 8 + 12 * 8..638].iter().all(|b| *b == 0));
        assert_eq!(all[638..], [0xaa, 0x55]);
        assert_eq!(table(&[of(&[0x0a])]).unwrap().len(), 8);
    }

    #[test]
    fn long_and_empty_macros() {
        let long = |n| Macro { steps: [tap(4)[0]].repeat(n), ..Default::default() };
        assert!(table(&[long(STEPS)]).unwrap().len() <= 56); // 제조사 프로그램의 버퍼 크기
        assert!(table(&[long(STEPS), long(1)]).is_err());
        assert!(table(&vec![Macro::default(); MOST + 1]).is_err());
        let all = table(&[Macro::default(), long(1)]).unwrap().concat();
        assert_eq!(all[..8], [255, 255, 255, 255, 0x90, 1, 0, 0]);
    }

    #[test]
    fn recording() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut r = Recorder::new(100, true);
        r.push(0x28, false, at(0)); // 녹화 전에 누른 Enter
        for (key, down, ms) in [(0xe0, true, 5), (0x06, true, 105), (0x06, true, 135), (0x06, false, 155), (0x04, true, 20_000)] {
            assert!(r.push(key, down, at(ms)));
        }
        let one = Macro { steps: r.finish(), ..Default::default() };
        assert_eq!(one.text(), "Ctrl↓  C↓  C↑  A↓  A↑  Ctrl↑");
        assert_eq!(one.steps.iter().map(|s| s.wait).collect::<Vec<_>>(), [100, 50, LONGEST, EVEN, EVEN, EVEN]);
        let mut full = Recorder::new(4, false);
        assert!(full.push(4, true, start) && full.push(5, true, start) && !full.push(6, true, start) && full.push(5, false, start));
        let steps = full.finish();
        assert_eq!(steps.len(), 4);
        assert!(steps.iter().all(|s| s.wait == EVEN));
        let mut one = one;
        one.undo();
        assert_eq!(one.text(), "Ctrl↓  C↓  C↑  Ctrl↑");
        one.undo();
        one.undo();
        assert_eq!((one.text(), one.steps.len()), (String::new(), 0));
        one.undo();
    }

    #[test]
    fn keys_follow_their_macro() {
        let named = |name: &str| Macro { name: name.into(), ..Default::default() };
        let mut macros = vec![named("a"), named("b"), named("")];
        let mut map = Map::from([(1, Bind::Macro(0)), (2, Bind::Macro(1)), (3, Bind::Macro(2)), (4, Bind::Off)]);
        remove(&mut macros, &mut map, 1);
        assert_eq!(map, Map::from([(1, Bind::Macro(0)), (3, Bind::Macro(1)), (4, Bind::Off)]));
        assert_eq!((macros[0].title(0), macros[1].title(1)), ("a".into(), "매크로 2".into()));
        assert_eq!(Macro { play: Play::Times, times: 7, ..Default::default() }.entry(3), [6, 3, 1, 7]);
        assert_eq!(Macro { play: Play::Hold, times: 7, ..Default::default() }.entry(0), [6, 0, 3, 0]);
        assert!(PLAYS.iter().enumerate().all(|(i, p)| p.0 as usize == i));
    }

    /// 키보드의 모든 키(Fn 제외)를 녹화할 수 있다.
    #[test]
    fn every_key_has_a_scan_code() {
        let all: Vec<u8> = [false, true].iter().flat_map(|e| (0..0x80).filter_map(|s| usage(s, *e))).collect();
        for key in keymap::KEYS.iter().filter(|k| k.id != keymap::FN) {
            assert!(all.contains(&key.hid), "{}", key.label);
        }
        assert_eq!((usage(0x1e, false), usage(0x38, true), usage(0x48, true), usage(0x200, false)), (Some(4), Some(0xe6), Some(0x52), None));
    }
}
