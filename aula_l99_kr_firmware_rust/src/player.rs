//! 키보드의 음악 화면: 실시간 노래 제목 칸과 테마 색 막대.
//!
//! 화면 펌웨어는 켜져 있는 동안 16비트 변수를 받고, 값에 따라 그림을 바꿔 그리는 요소가 있다. 그래서
//! 글자와 막대의 그림을 한 번 넣어 두면, 그 뒤로는 그림의 번호만 보내면 된다. 번호는 화면의 메모리에만
//! 들어가 저장 장치가 닳지 않는다.
//!
//! 원본의 음악 화면(18번)에는 펌웨어가 정해진 다섯 색으로 막대를 직접 그린다. 이 동작은 18번에서만
//! 일어나므로, 화면 목록을 늘려 새 번호로 만들고 홈의 음악 버튼이 그것을 열게 한다.
use crate::{keyboard, layout::{OURS, crc, u16_at, u32_at}, music::BARS, panel, pixels::{self, crc16}, serial::{Channel, Port}, theme::Theme, title};
use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};
use std::{ops::Range, sync::{Mutex, MutexGuard}, time::{Duration, Instant}};

/// 원본의 음악 화면과 화면 수.
pub(crate) const STOCK_PAGE: usize = 18;
const STOCK_PAGES: usize = 30;
/// 새 음악 화면의 번호.
pub const PAGE: usize = STOCK_PAGES;
const HOME_PAGE: usize = 1;
/// 화면 펌웨어가 화면 하나의 구성을 읽어 두는 크기.
const LIST_MAX: usize = 3072;

/// 원본에서 비어 있는 자리: 다시 늘린 그림 표, 막대 그림, 늘린 화면 목록과 배경 목록, 음악 화면의 구성, 글자 그림의 CRC.
const TABLE_AT: usize = 0xA8_0000;
const TILES_AT: usize = 0xB5_0000;
const PAGES_AT: usize = 0xB7_0000;
const BACKS_AT: usize = 0xB7_0800;
const LIST_AT: usize = 0xB7_1000;
const STAMP_AT: usize = OURS - 4;
/// 글자 그림의 자리. 거의 바뀌지 않으므로 `isp`가 따로 확인한다.
pub const GLYPHS: Range<usize> = 0x100_0000..0x240_0000;

/// 제목과 막대가 보는 변수의 처음. 원본 화면은 0x340까지만 쓴다.
const TITLE: u16 = 0x1000;
const LEVEL: u16 = 0x1100;

/// 제목 두 줄은 재생 버튼 위, 가수 한 줄은 소리 버튼과 막대 사이에 놓는다.
const TITLE_LEFT: usize = 5;
const TITLE_TOPS: [usize; title::CELLS / title::ROW] = [73, 97, 276];

/// 막대는 세 토막이라 높이가 바뀌어도 바뀐 토막만 다시 그린다. 토막의 그림은 채워진 높이마다 있다.
const PARTS: usize = 3;
const TILE_W: usize = 12;
const TILE_H: usize = 54;
const TILE: usize = TILE_W * TILE_H * 2;
const STEP: usize = 3;
/// 둥근 머리가 아래 토막에 걸치므로 토막보다 반지름만큼 더 올라가야 다 찬 것이다.
const STATES: usize = (TILE_H + TILE_W / 2) / STEP + 1;
const TALL: usize = PARTS * TILE_H;
const BAR_LEFT: usize = 10;
const BAR_PITCH: usize = 18;
const BAR_BOTTOM: usize = 474;
pub const LEVELS: usize = BARS * PARTS;

/// 아래에서 `part`번째 토막에 막대가 그 토막의 바닥부터 `filled`만큼 올라온 그림.
fn tile(theme: &Theme, part: usize, filled: usize) -> RgbaImage {
    if theme.pixel {
        return blocks(theme, part, filled);
    }
    let (radius, base) = (TILE_W as f32 / 2.0, part * TILE_H);
    let full = filled == (STATES - 1) * STEP;
    let top = if full { TALL + TILE_H } else { base + filled } as f32;
    RgbaImage::from_fn(TILE_W as u32, TILE_H as u32, |x, y| {
        let up = (base + TILE_H - y as usize) as f32 - 0.5;
        // 양 끝이 둥근 막대까지의 거리.
        let nearest = up.clamp(radius, (top - radius).max(radius));
        let distance = (x as f32 + 0.5 - radius).hypot(up - nearest) - radius;
        let alpha = if filled == 0 { 0.0 } else { (0.5 - distance).clamp(0.0, 1.0) };
        // 아래는 카드색 쪽으로 어둡고 위로 갈수록 강조색이다.
        let share = 0.35 + 0.65 * (up / TALL as f32).clamp(0.0, 1.0);
        let [r, g, b] = std::array::from_fn(|c| (theme.accent[c] as f32 * share + theme.card[c] as f32 * (1.0 - share)).round() as u8);
        Rgba([r, g, b, (alpha * 255.0).round() as u8])
    })
}

/// 도트 테마의 막대: 칸이 아래부터 초록, 노랑, 빨강으로 켜진다.
fn blocks(theme: &Theme, part: usize, filled: usize) -> RgbaImage {
    const BLOCK: usize = 9;
    const EACH: usize = TILE_H / BLOCK;
    RgbaImage::from_fn(TILE_W as u32, TILE_H as u32, |_, y| {
        let up = TILE_H - 1 - y as usize;
        let (block, inside) = (up / BLOCK, up % BLOCK);
        let [r, g, b] = if inside >= BLOCK - 2 {
            theme.card
        } else if filled < block * BLOCK + BLOCK / 2 {
            theme.card.map(|v| v + 17)
        } else {
            match part * EACH + block { 0..9 => [85, 187, 85], 9..14 => theme.accent, _ => [221, 68, 68] }
        };
        Rgba([r, g, b, 255])
    })
}

/// 미리보기에 막대를 그린다.
pub(crate) fn draw_bars(theme: &Theme, im: &mut RgbaImage, levels: &[u8; BARS]) {
    for (i, state) in heights(levels).into_iter().enumerate() {
        let (bar, part) = (i / PARTS, i % PARTS);
        pixels::over(im, &tile(theme, part, state as usize * STEP), (BAR_LEFT + bar * BAR_PITCH) as u32, (BAR_BOTTOM - (part + 1) * TILE_H) as u32);
    }
}

/// 막대 높이(0~100)를 토막마다의 그림 번호로 바꾼다. 소리가 없어도 동그란 점은 남는다.
pub fn heights(levels: &[u8; BARS]) -> [u16; LEVELS] {
    std::array::from_fn(|i| {
        let level = levels[i / PARTS].min(100) as usize;
        let tall = (TILE_W + level * (TALL - TILE_W) / 100) / STEP * STEP;
        (tall.saturating_sub(i % PARTS * TILE_H) / STEP).min(STATES - 1) as u16
    })
}

/// 새 디자인을 넣은 화면에 새 음악 화면을 더한다.
pub fn install(data: &mut [u8], theme: &Theme) -> Result<()> {
    const MISMATCH: &str = "새 음악 화면을 넣을 수 없는 화면 파일입니다.";
    const CELL: usize = title::CELL_W * title::CELL_H * 2;
    let art = title::art()?;
    let (glyphs, tiles) = (art.len() / CELL, PARTS * STATES);
    let empty = |data: &[u8], range: Range<usize>| data.get(range).is_some_and(|free| free.iter().all(|b| *b == 0));
    ensure!(art.len() <= GLYPHS.len() && empty(data, TABLE_AT..OURS) && empty(data, GLYPHS), MISMATCH);

    // 언어마다의 그림 표를 옮기고, 각각의 뒤에 글자와 막대의 그림을 잇는다.
    let (table, icons) = (u32_at(data, 0x30)?, u32_at(data, 0x34)?);
    let total = icons + glyphs + tiles;
    ensure!(TABLE_AT + 2 * total * 12 <= TILES_AT && total < u16::MAX as usize, MISMATCH);
    let added: Vec<u8> = (0..glyphs).map(|i| (GLYPHS.start + i * CELL, title::CELL_W, title::CELL_H))
        .chain((0..tiles).map(|i| (TILES_AT + i * TILE, TILE_W, TILE_H)))
        .flat_map(|(at, w, h)| [at as u32, (w | h << 16) as u32, (w * h * 2) as u32 | 2 << 24])
        .flat_map(u32::to_le_bytes).collect();
    for bank in 0..2 {
        let to = TABLE_AT + bank * total * 12;
        data.copy_within(table + bank * icons * 12..table + (bank + 1) * icons * 12, to);
        data[to + icons * 12..to + total * 12].copy_from_slice(&added);
    }
    for i in 0..tiles {
        let at = TILES_AT + i * TILE;
        data[at..at + TILE].copy_from_slice(&pixels::encode(&tile(theme, i / STATES, i % STATES * STEP)));
    }

    // 화면 목록과 배경 목록에 음악 화면의 줄을 하나씩 더 붙인다.
    let mut lists = [0; 2];
    for (list, (head, to)) in lists.iter_mut().zip([(0x08, PAGES_AT), (0x20, BACKS_AT)]) {
        let from = u32_at(data, head)?;
        ensure!(u32_at(data, head + 4)? == STOCK_PAGES, MISMATCH);
        data.copy_within(from..from + STOCK_PAGES * 12, to);
        data.copy_within(from + STOCK_PAGE * 12..from + (STOCK_PAGE + 1) * 12, to + PAGE * 12);
        data[head..head + 4].copy_from_slice(&(to as u32).to_le_bytes());
        data[head + 4..head + 8].copy_from_slice(&(PAGE as u32 + 1).to_le_bytes());
        *list = from;
    }
    data[0x30..0x34].copy_from_slice(&(TABLE_AT as u32).to_le_bytes());
    data[0x34..0x38].copy_from_slice(&(total as u32).to_le_bytes());

    // 원래 요소 뒤에 글자 칸과 막대를 놓는다.
    let row = lists[0] + STOCK_PAGE * 12;
    let (at, len) = (u32_at(data, row)?, u16_at(data, row + 4)? as usize);
    let mut shown = data.get(at..at + len).context(MISMATCH)?.to_vec();
    let mut place = |variable: u16, x: usize, y: usize, first: usize, last: usize| {
        shown.extend([3, 0, 0xff, 0xff, 14]);
        // 변수, 위치, 값이 0일 때의 그림, (없음), 값의 범위.
        shown.extend([variable, x as u16, y as u16, first as u16, 0xffff, 0, last as u16].iter().flat_map(|v| v.to_le_bytes()));
    };
    for i in 0..title::CELLS {
        place(TITLE + i as u16, TITLE_LEFT + i % title::ROW * title::CELL_W, TITLE_TOPS[i / title::ROW], icons, glyphs - 1);
    }
    for i in 0..LEVELS {
        let (bar, part) = (i / PARTS, i % PARTS);
        place(LEVEL + i as u16, BAR_LEFT + bar * BAR_PITCH, BAR_BOTTOM - (part + 1) * TILE_H, icons + glyphs + part * STATES, STATES - 1);
    }
    ensure!(shown.len() <= LIST_MAX && LIST_AT + shown.len() <= STAMP_AT, MISMATCH);
    data[LIST_AT..LIST_AT + shown.len()].copy_from_slice(&shown);
    let row = PAGES_AT + PAGE * 12;
    data[row..row + 4].copy_from_slice(&(LIST_AT as u32).to_le_bytes());
    data[row + 4..row + 6].copy_from_slice(&(shown.len() as u16).to_le_bytes());

    // 홈의 음악 버튼이 새 화면을 연다. 배열에서 뺐으면 바꿀 것이 없다.
    let row = PAGES_AT + HOME_PAGE * 12 + 6;
    let (at, len) = (u32_at(data, row)?, u16_at(data, row + 4)? as usize);
    for touch in data.get_mut(at..at + len).context(MISMATCH)?.chunks_exact_mut(19) {
        if touch[17..] == (STOCK_PAGE as u16).to_le_bytes() {
            touch[17..].copy_from_slice(&(PAGE as u16).to_le_bytes());
        }
    }

    data[STAMP_AT..STAMP_AT + 4].copy_from_slice(&crc(art).to_le_bytes());
    data[GLYPHS.start..GLYPHS.start + art.len()].copy_from_slice(art);
    Ok(())
}

/// 화면의 변수를 쓰는 명령. 답이 오지 않으며, 어느 화면이 열려 있든 값은 메모리에 남는다.
///
/// 64바이트 묶음을 꽉 채워 보낸다. 짧은 묶음이 잦으면 화면 칩이 받은 것을 놓칠 수 있다.
fn frame(variable: u16, values: &[u16]) -> Vec<u8> {
    let size = (8 + values.len() * 2).next_multiple_of(64);
    let mut out = vec![0x5a, 0xa5, (size - 3) as u8, WRITE];
    out.extend(variable.to_be_bytes());
    out.extend(values.iter().flat_map(|v| v.to_be_bytes()));
    out.resize(size - 2, 0);
    let check = crc16(&out[3..]);
    out.extend(check.to_le_bytes());
    out
}
const WRITE: u8 = 0x10;

const PATIENCE: Duration = Duration::from_millis(600);
/// 화면이 값을 처리하기 전에 다음 명령이 오면 둘 다 버려진다. 실물에서 이 간격으로 막대가 움직였다.
const GAP: Duration = Duration::from_millis(100);
/// 화면이 살아 있는지 이만큼마다 묻는다.
const CHECK: Duration = Duration::from_secs(5);

/// 막대나 제목을 보내는 동안 열어 두는 화면 통로. 다른 일이 통로를 찾으면 `release`가 먼저 닫는다.
struct Link { port: Option<Port>, sent: Option<Instant>, checked: Option<Instant> }
static LINK: Mutex<Link> = Mutex::new(Link { port: None, sent: None, checked: None });

fn link() -> MutexGuard<'static, Link> {
    LINK.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn release() {
    link().port = None;
}

/// 보냈으면 참. 화면을 쓰는 다른 일을 하는 중이면 보내지 않는다.
fn send(data: &[u8]) -> Result<bool> {
    let mut link = link();
    if keyboard::offline() || keyboard::is_paused() {
        return Ok(false);
    }
    // 실패하면 통로를 닫고, 다음에 새로 연다.
    let mut port = match link.port.take() {
        Some(port) => port,
        None => {
            let port = Port::open(PATIENCE)?;
            link.checked = None;
            port
        }
    };
    if let Some(sent) = link.sent {
        std::thread::sleep(GAP.saturating_sub(sent.elapsed()));
    }
    if link.checked.is_none_or(|at| at.elapsed() > CHECK) {
        panel::ping(&mut port)?;
        link.checked = Some(Instant::now());
    }
    port.send(data)?;
    link.sent = Some(Instant::now());
    link.port = Some(port);
    Ok(true)
}

pub fn show_title(cells: &[u16; title::CELLS]) -> Result<bool> {
    send(&frame(TITLE, cells))
}

pub fn show_bars(heights: &[u16; LEVELS]) -> Result<bool> {
    send(&frame(LEVEL, heights))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_fill_usb_packets() {
        let mut cells = [0; title::CELLS];
        (cells[0], cells[title::CELLS - 1]) = (0x1234, 0x5678);
        for (sent, size) in [(frame(TITLE, &cells), 256), (frame(LEVEL, &[7; LEVELS]), 128)] {
            assert_eq!((sent.len(), sent[2] as usize), (size, size - 3));
            assert_eq!(sent[size - 2..], crc16(&sent[3..size - 2]).to_le_bytes());
        }
        let sent = frame(TITLE, &cells);
        assert_eq!(sent[..8], [0x5a, 0xa5, 253, 0x10, 0x10, 0x00, 0x12, 0x34]);
        assert_eq!(sent[6 + 2 * (title::CELLS - 1)..][..2], [0x56, 0x78]);
        // 쓰는 자리가 서로 겹치지 않는다. 화면은 명령 길이만큼 모두 쓴다.
        assert!(TITLE as usize + (256 - 8) / 2 <= LEVEL as usize);
    }

    /// 세 토막을 이어 붙이면 어느 높이에서나 끊기지 않은 둥근 막대 하나다.
    #[test]
    fn parts_join_into_one_bar() {
        let theme = Theme::default();
        assert_eq!(heights(&[0; BARS])[..3], [4, 0, 0]);
        assert_eq!(heights(&[100; BARS])[..3], [20, 20, 18]);
        let mut before = 0;
        for level in 0..=100 {
            let parts = heights(&[level; BARS]);
            let rows: Vec<u8> = (0..PARTS).flat_map(|part| {
                let im = tile(&theme, part, parts[part] as usize * STEP);
                (0..TILE_H as u32).rev().map(move |y| im.get_pixel(TILE_W as u32 / 2, y)[3]).collect::<Vec<_>>()
            }).collect();
            let tall = rows.iter().take_while(|a| **a > 0).count();
            assert!(rows[tall..].iter().all(|a| *a == 0) && rows[..tall - 1].iter().all(|a| *a > 200), "{level}: {rows:?}");
            assert!(tall >= before && tall <= TALL, "{level}");
            before = tall;
        }
        assert_eq!(before, TALL);
    }
}
