//! 지금 듣는 노래의 제목과 가수를 키보드의 음악 화면에 실시간으로 보여 준다.
//!
//! 음악 화면(`player`)에는 글자 칸이 늘어서 있다. 칸은 영문 한 글자 너비이고, 한글처럼 넓은 글자는
//! 왼쪽과 오른쪽 그림이 두 칸을 쓴다.
use crate::{keyboard, live::Worker, player, song::{self, Song}, text};
use anyhow::{Result, anyhow};
use std::{collections::HashMap, ops::Range, sync::LazyLock, time::{Duration, Instant}};
use windows::Win32::Globalization::*;

pub const CELL_W: usize = 10;
pub const CELL_H: usize = 24;
const CELL: usize = CELL_W * CELL_H * 2;
/// 한 줄의 칸 수.
pub const ROW: usize = 31;
pub const CELLS: usize = 3 * ROW;

/// 화면에 있는 글자: 한글, 한자, 가나, 기호 등 CP949에 있는 것 모두. 영문은 따로 센다.
static WIDE: LazyLock<Vec<char>> = LazyLock::new(|| {
    let mut all = vec![];
    for lead in 0x81..=0xfe {
        for trail in 0x41..=0xfe {
            let mut out = [0u16; 2];
            // SAFETY: 넘긴 배열의 길이만큼만 읽고 쓴다.
            let n = unsafe { MultiByteToWideChar(949, MB_ERR_INVALID_CHARS, &[lead, trail], Some(&mut out)) };
            if n == 1 && let Some(c) = char::from_u32(out[0] as u32) && !('\u{e000}'..='\u{f8ff}').contains(&c) {
                all.push(c);
            }
        }
    }
    all.sort_unstable();
    all.dedup();
    all
});
const NARROW: Range<char> = '!'..'\u{7f}';
const NARROWS: usize = 94;
/// 글자마다의 왼쪽 그림 번호. 0은 빈칸이다.
static CODES: LazyLock<HashMap<char, u16>> = LazyLock::new(|| {
    let narrow = NARROW.zip(1..);
    let wide = WIDE.iter().copied().zip((1 + NARROWS as u16..).step_by(2));
    narrow.chain(wide).collect()
});

/// 모든 칸 그림. 만드는 데 몇 초 걸려 한 번만 만든다.
static ART: LazyLock<Result<Vec<u8>, String>> = LazyLock::new(|| draw().map_err(|e| format!("{e:#}")));

fn draw() -> Result<Vec<u8>> {
    let mut out = vec![0; CELL * (1 + NARROWS + 2 * WIDE.len())];
    let narrow: Vec<char> = NARROW.collect();
    // 한글은 맑은 고딕의 원래 자간과 거의 같고, 영문은 칸 너비에 맞는 좁은 글꼴이다.
    let sheets = [("Bahnschrift SemiCondensed", 20, CELL_W, &narrow, 1), ("맑은 고딕", 21, CELL_W * 2, &*WIDE, 1 + NARROWS)];
    for (face, size, width, chars, first) in sheets {
        let shades = text::draw_each(face, size, chars, (width, CELL_H), 19, width == CELL_W)?;
        for (i, one) in shades.chunks_exact(width * CELL_H).enumerate() {
            for (p, shade) in one.iter().enumerate() {
                let (x, y) = (p % width, p / width);
                let cell = first + i * (width / CELL_W) + x / CELL_W;
                let at = cell * CELL + (y * CELL_W + x % CELL_W) * 2;
                // ARGB4444. 흰색 글자이고 투명도만 다르다. 다 투명한 점은 0으로 둔다.
                let alpha = ((*shade as u32 + 8) / 17) as u8;
                if alpha > 0 {
                    out[at..at + 2].copy_from_slice(&[0xff, alpha << 4 | 0x0f]);
                }
            }
        }
    }
    Ok(out)
}

/// 칸 그림을 번호 순서로 이은 것.
pub fn art() -> Result<&'static [u8]> {
    ART.as_deref().map_err(|e| anyhow!("노래 제목의 글자를 만들지 못했습니다: {e}"))
}

fn normal(text: &str, form: NORM_FORM) -> String {
    let source: Vec<u16> = text.encode_utf16().collect();
    if source.is_empty() {
        return String::new();
    }
    // SAFETY: 넘긴 배열의 길이만큼만 읽고 쓴다.
    unsafe {
        let mut out = vec![0; NormalizeString(form, &source, None).max(0) as usize];
        let n = NormalizeString(form, &source, Some(&mut out));
        if n > 0 { String::from_utf16_lossy(&out[..n as usize]) } else { text.into() }
    }
}

/// 글자를 화면에 있는 것으로 바꾼다. 악센트는 떼고, 이모지는 빼고, 그래도 없으면 □.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in normal(text.trim(), NormalizationC).chars() {
        if c.is_whitespace() {
            out.push(' ');
        } else if matches!(c, '‐'..='—' | '−') {
            out.push('-');
        } else if CODES.contains_key(&c) {
            out.push(c);
        } else {
            let parts: String = normal(&c.to_string(), NormalizationKD).chars().filter(|c| CODES.contains_key(c)).collect();
            let hidden = c.is_control() || c > '\u{ffff}' || matches!(c, '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}');
            match (parts.is_empty(), hidden) {
                (true, true) => {}
                (true, false) => out.push('□'),
                _ => out.push_str(&parts),
            }
        }
    }
    out
}

/// 글자의 첫 칸 번호와 차지하는 칸 수. 화면에 없는 글자와 띄어쓰기는 번호가 0이다.
pub fn code(c: char) -> (u16, usize) {
    (CODES.get(&c).copied().unwrap_or(0), width(c))
}
fn width(c: char) -> usize {
    if c.is_ascii() { 1 } else { 2 }
}
fn cells(text: &str) -> usize {
    text.chars().map(width).sum()
}

/// 한 줄에 들어가는 만큼과 나머지. 되도록 띄어쓰기에서 나눈다.
fn split(text: &str) -> (&str, &str) {
    if cells(text) <= ROW {
        return (text, "");
    }
    let mut used = 0;
    let end = text.char_indices().find(|(_, c)| { used += width(*c); used > ROW }).map_or(text.len(), |(i, _)| i);
    // 바로 뒤가 띄어쓰기면 거기까지, 아니면 앞쪽 띄어쓰기. 한 줄이 절반도 차지 않으면 글자 사이에서 나눈다.
    let space = if text[end..].starts_with(' ') { Some(end) } else { text[..end].rfind(' ') }.filter(|i| cells(&text[..*i]) * 2 >= ROW);
    let at = space.unwrap_or(end);
    (text[..at].trim_end(), text[at..].trim_start())
}

fn shorten(text: &str) -> String {
    if cells(text) <= ROW {
        return text.into();
    }
    let mut used = 0;
    let kept: String = text.chars().take_while(|c| { used += width(*c); used <= ROW - 2 }).collect();
    format!("{}…", kept.trim_end())
}

/// 제목이 한 줄이면 가수를 바로 밑에, 두 줄이면 소리 버튼 아래에 놓는다. 줄마다 가운데로 맞춘다.
fn arrange(song: &Song) -> [u16; CELLS] {
    let (title, artist) = (plain(&song.title), shorten(&plain(&song.artist)));
    let (first, rest) = split(&title);
    let lines = if rest.is_empty() { [first.into(), artist, String::new()] } else { [first.into(), shorten(rest), artist] };
    let mut out = [0; CELLS];
    for (row, line) in out.chunks_exact_mut(ROW).zip(lines) {
        let mut at = (ROW - cells(&line)) / 2;
        for c in line.chars() {
            if let Some(code) = CODES.get(&c) {
                (0..width(c)).for_each(|half| row[at + half] = code + half as u16);
            }
            at += width(c);
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State { Showing(String), Waiting, Failed(String) }

const LOOK: Duration = Duration::from_secs(1);
const RETRY: Duration = Duration::from_secs(10);
const AGAIN: Duration = Duration::from_secs(10);

/// 음악 화면에 지금 노래의 제목을 보여 주기 시작한다. 멈추면 글자를 지운다.
pub fn start(report: impl Fn(State) + Send + 'static) -> Worker {
    Worker::start(move |stop| {
        let (mut told, mut shown) = (None, None);
        let mut pause = Duration::ZERO;
        while stop.wait(pause) {
            pause = LOOK;
            if keyboard::is_paused() {
                continue;
            }
            let song = song::playing();
            let values = song.as_ref().map_or([0; CELLS], arrange);
            let mut state = song.map_or(State::Waiting, |song| State::Showing(song.title));
            // 케이블을 다시 꽂으면 화면이 글자를 잊으므로, 같은 제목도 가끔 다시 보낸다.
            if shown.is_none_or(|(before, at): ([u16; CELLS], Instant)| before != values || at.elapsed() > AGAIN) {
                match player::show_title(&values) {
                    Ok(sent) => shown = sent.then(|| (values, Instant::now())),
                    Err(e) => (shown, state, pause) = (None, State::Failed(format!("{e:#}")), RETRY),
                }
            }
            if told.as_ref() != Some(&state) {
                report(state.clone());
                told = Some(state);
            }
        }
        if !matches!(told, None | Some(State::Failed(_))) {
            let _ = player::show_title(&[0; CELLS]);
        }
        player::release();
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, artist: &str) -> Song {
        Song { title: title.into(), artist: artist.into() }
    }
    fn read(values: &[u16; CELLS]) -> [String; 3] {
        let back: HashMap<u16, char> = CODES.iter().map(|(c, code)| (*code, *c)).collect();
        std::array::from_fn(|i| {
            let row = &values[i * ROW..(i + 1) * ROW];
            let mut line = String::new();
            let mut at = 0;
            while at < ROW {
                let c = if row[at] == 0 { ' ' } else { back[&row[at]] };
                if width(c) == 2 {
                    assert_eq!(row[at + 1], row[at] + 1);
                }
                line.push(c);
                at += width(c);
            }
            line.trim().into()
        })
    }

    #[test]
    fn every_hangul_syllable_has_a_picture() {
        assert_eq!(NARROW.count(), NARROWS);
        assert!(('가'..='힣').all(|c| CODES.contains_key(&c)));
        assert!("ㅋ愛あア…♥□★".chars().all(|c| CODES.contains_key(&c)));
        assert_eq!(CODES.len(), NARROWS + WIDE.len());
        assert_eq!((CODES[&'!'], CODES[&'~'], CODES[&WIDE[0]]), (1, 94, 95));
        assert!((1 + NARROWS + 2 * WIDE.len()) * CELL <= player::GLYPHS.len());
    }

    #[test]
    fn titles_fit_the_cells() {
        for (title, artist, expected) in [
            ("밤편지", "아이유", ["밤편지", "아이유", ""]),
            ("Beyoncé – Déjà Vu 🎵", "", ["Beyonce - Deja Vu", "", ""]),
            ("아주 길어서 한 줄에는 다 들어가지 않는 노래 제목", "가수", ["아주 길어서 한 줄에는 다", "들어가지 않는 노래 제목", "가수"]),
            // 맥에서 온 풀어 쓴 한글과, 화면에 없는 글자
            ("\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af} ก", "", ["한글 □", "", ""]),
        ] {
            assert_eq!(read(&arrange(&song(title, artist))), expected);
        }
        let long = read(&arrange(&song(&"가".repeat(40), &"a".repeat(40))));
        assert_eq!(long, ["가".repeat(15), "가".repeat(14) + "…", "a".repeat(29) + "…"]);
        // 가운데로 맞춘다.
        assert_eq!(arrange(&song("ab", ""))[13..17], [0, CODES[&'a'], CODES[&'b'], 0]);
        assert!(arrange(&Song::default()).iter().all(|v| *v == 0));
    }
}
