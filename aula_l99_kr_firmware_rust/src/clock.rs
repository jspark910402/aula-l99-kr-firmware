//! 키보드의 시계 화면(26번). 날짜와 바늘은 펌웨어가 그리고, 여기서는 시계판과 바늘의 모양과 색을 정한다.
use crate::{layout::u16_at, modern::{self, MISMATCH}, pixels::over, text, theme::{Color, Theme, rgb565}};
use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};

pub const PAGE: usize = 26;
/// 시계판의 그림 번호와 자리. 바늘은 판의 가운데에서 돈다.
pub(crate) const ICON: usize = 550;
pub(crate) const AT: (u32, u32) = (49, 133);
pub(crate) const SIZE: (u32, u32) = (220, 230);
/// 날짜와 요일의 자리, 요일 그림의 번호(일요일부터).
pub(crate) const DATE: (u32, u32) = (96, 44);
pub(crate) const DAY: (u32, u32) = (106, 90);
pub(crate) const WEEK: usize = 534;

/// 바늘 하나: 길이, 뒤로 나온 길이, 굵기, 색(RGB565).
#[derive(Clone, Copy)]
pub(crate) struct Hand(pub u8, pub u8, pub u8, pub u16);

fn hands(theme: &Theme) -> [Hand; 3] {
    [Hand(50, 5, 6, 0xffff), Hand(70, 5, 3, 0xffff), Hand(88, 12, 2, rgb565(theme.accent))]
}

/// 시계 요소의 바늘을 바꾼다: 5바이트 머리, 자리, 판의 그림 번호, 바늘마다 6바이트.
pub(crate) fn aim(element: &mut [u8], hands: [Hand; 3]) -> Result<()> {
    let expected = [AT.0, AT.1, ICON as u32];
    ensure!(element.len() >= 29 && expected.iter().enumerate().all(|(i, v)| u16_at(element, 5 + 2 * i).is_ok_and(|w| w as u32 == *v)), MISMATCH);
    for (Hand(length, tail, width, color), place) in hands.into_iter().zip(element[11..29].chunks_exact_mut(6)) {
        let [low, high] = color.to_le_bytes();
        place[..5].copy_from_slice(&[length, tail, width, low, high]);
    }
    Ok(())
}

/// 시계판의 형식(RGB565). 투명도가 없어 둘레에는 화면의 배경을 함께 그린다.
pub(crate) fn encode(im: &RgbaImage) -> Vec<u8> {
    im.pixels().flat_map(|p| rgb565([p[0], p[1], p[2]]).to_le_bytes()).collect()
}

/// 배경색 위의 카드색 판에 강조색 눈금과 흰 숫자.
fn dial(theme: &Theme) -> Result<RgbaImage> {
    const SOFT: i32 = 4;
    let (cx, cy) = (SIZE.0 as f32 / 2.0, SIZE.1 as f32 / 2.0);
    let edge = theme.card.map(|v| v.saturating_add(68));
    let color = |x: f32, y: f32| -> Color {
        let (dx, dy) = (x - cx, y - cy);
        let far = dx.hypot(dy);
        if far > 108.0 { return theme.background }
        if far > 106.0 { return edge }
        let hour = dx.atan2(-dy) / std::f32::consts::TAU * 12.0;
        let aside = far * ((hour - hour.round()) / 12.0 * std::f32::consts::TAU).sin().abs();
        let tick = hour.round().rem_euclid(3.0) != 0.0 && (84.0..96.0).contains(&far) && aside < 1.5;
        if tick { theme.accent } else { theme.card }
    };
    let mut im = RgbaImage::from_fn(SIZE.0, SIZE.1, |x, y| {
        let mut sum = [0u32; 3];
        for i in 0..SOFT * SOFT {
            let at = |v: u32, step: i32| v as f32 + (step as f32 + 0.5) / SOFT as f32;
            let c = color(at(x, i % SOFT), at(y, i / SOFT));
            (0..3).for_each(|k| sum[k] += c[k] as u32);
        }
        let [r, g, b] = sum.map(|v| (v / (SOFT * SOFT) as u32) as u8);
        Rgba([r, g, b, 255])
    });
    for (name, x, y) in [("12", 110, 27), ("3", 197, 115), ("6", 110, 203), ("9", 23, 115)] {
        text::draw_line(&mut im, name, (x - 18, y - 14, 36, 28), [255; 3], &[20])?;
    }
    Ok(im)
}

/// 시계 화면을 테마의 색으로 바꾼다. `modern::patch`가 그림 표를 정리한 뒤에 부른다.
pub(crate) fn install(data: &mut [u8], theme: &Theme) -> Result<()> {
    let [r, g, b] = theme.accent.map(|v| (v as u16 + 8) / 17);
    for bank in 0..2 {
        let (at, size) = modern::raw_picture(data, bank, ICON, 0)?;
        ensure!(size == SIZE, MISMATCH);
        let body = encode(&dial(theme)?);
        data.get_mut(at..at + body.len()).context(MISMATCH)?.copy_from_slice(&body);
        // 요일은 강조색으로 쓴다.
        for icon in WEEK..WEEK + 7 {
            let (at, (w, h)) = modern::raw_picture(data, bank, icon, 2)?;
            for word in data.get_mut(at..at + (w * h * 2) as usize).context(MISMATCH)?.chunks_exact_mut(2) {
                let alpha = (word[1] >> 4) as u16;
                let value = if alpha == 0 { 0 } else { alpha << 12 | r << 8 | g << 4 | b };
                word.copy_from_slice(&value.to_le_bytes());
            }
        }
    }
    let list = modern::display(data, PAGE)?;
    let place = data.get_mut(list).context(MISMATCH)?;
    let mut at = 0;
    while at < place.len() {
        let len = 5 + (place[at + 4] & 0x7f) as usize;
        if place[at] == 8 {
            return aim(place.get_mut(at..at + len).context(MISMATCH)?, hands(theme));
        }
        at += len;
    }
    anyhow::bail!(MISMATCH)
}

/// 미리보기의 바늘. 10시 8분 36초를 가리킨다.
pub(crate) fn draw_hands(im: &mut RgbaImage, hands: [Hand; 3]) {
    let (cx, cy) = (AT.0 as f32 + SIZE.0 as f32 / 2.0, AT.1 as f32 + SIZE.1 as f32 / 2.0);
    for (Hand(length, tail, width, color), turn) in hands.into_iter().zip([(10.0 + 8.6 / 60.0) / 12.0, 8.6 / 60.0, 36.0 / 60.0f32]) {
        let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
        let mut layer = RgbaImage::new(im.width(), im.height());
        let part = |v: u16, max: u16| (v as u32 * 255 / max as u32) as u8;
        for (x, y, p) in layer.enumerate_pixels_mut() {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let (along, aside) = (dx * sin - dy * cos, (dx * cos + dy * sin).abs());
            let alpha = (width as f32 / 2.0 + 0.5 - aside).clamp(0.0, 1.0);
            if (-(tail as f32)..=length as f32).contains(&along) {
                *p = Rgba([part(color >> 11, 31), part(color >> 5 & 63, 63), part(color & 31, 31), (alpha * 255.0) as u8]);
            }
        }
        over(im, &layer, 0, 0);
    }
}

/// 편집기 미리보기. 날짜와 시각은 예시다.
pub fn preview(theme: &Theme) -> Result<RgbaImage> {
    let [r, g, b] = theme.background;
    let mut im = RgbaImage::from_pixel(320, 480, Rgba([r, g, b, 255]));
    text::draw_line(&mut im, "2026 / 12 / 23", (60, 40, 200, 28), [255; 3], &[20])?;
    text::draw_line(&mut im, "수요일", (60, 88, 200, 26), theme.accent, &[17])?;
    over(&mut im, &dial(theme)?, AT.0, AT.1);
    draw_hands(&mut im, hands(theme));
    Ok(im)
}
