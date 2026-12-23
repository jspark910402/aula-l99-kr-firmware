//! 키보드 홈 화면의 버튼 배열. 어떤 버튼을 어디에 둘지와 버튼 그림을 정하고, 화면 파일에 넣는 일은 `modern`이 한다.
use crate::{icons::{self, Source}, pixel, pixels::over, text, theme::Theme};
use anyhow::{Result, ensure};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// 홈에 둘 수 있는 버튼. 순서가 설정에 적는 번호이므로 바꾸지 않는다.
pub const MENU: [&str; 11] = ["설정", "화면", "조명", "애니메이션", "음악", "실시간", "사진", "숫자패드", "계산기", "터치패드", "바로가기"];
/// 빼면 키보드에서 설정을 바꿀 방법이 없어진다.
pub const SETTINGS: usize = 0;
/// 아래 막대의 버튼.
pub const BAR: [&str; 4] = ["작게", "음소거", "크게", "알람"];
pub const COLUMNS: [usize; 3] = [2, 3, 4];

/// 버튼 그림을 둘 수 있는 크기(바이트).
pub const BUDGET: usize = 0x2_F000;
const TOP: u32 = 80;
const GAP: u32 = 9;
const SHORTEST: u32 = 56;
/// 아래 막대 그림의 자리와 크기, 막대 버튼 하나의 크기.
pub const BAR_AT: (u32, u32) = (16, 383);
pub const BAR_SIZE: (u32, u32) = (287, 67);
const BAR_BUTTON: (u32, u32) = (52, 50);
const BAR_WIDEST: u32 = 86;

/// (x, y, 너비, 높이)
pub type Place = (u32, u32, u32, u32);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub columns: usize,
    /// 왼쪽 위부터 놓을 버튼(`MENU`의 번호).
    pub order: Vec<usize>,
    pub bar: [bool; 4],
}
impl Default for Home {
    fn default() -> Self {
        Self { columns: 3, order: vec![0, 1, 2, 3, 6, 4, 7, 8, 10], bar: [true; 4] }
    }
}

impl Home {
    /// 버튼을 놓을 수 있는 아래쪽 끝.
    fn bottom(bar: [bool; 4]) -> u32 {
        if bar.contains(&true) { 375 } else { 470 }
    }
    /// 이 배열에 들어가는 버튼 수.
    pub fn capacity(columns: usize, bar: [bool; 4]) -> usize {
        let rows = (Self::bottom(bar) - TOP + GAP) / (SHORTEST + GAP);
        (columns * rows as usize).min(MENU.len())
    }

    /// 손으로 고친 설정에서도 그릴 수 있는 배열만 남긴다.
    pub fn repair(&mut self) {
        let mut seen = [false; MENU.len()];
        self.order.retain(|i| *i < MENU.len() && !std::mem::replace(&mut seen[*i], true));
        if !seen[SETTINGS] {
            self.order.insert(0, SETTINGS);
        }
        if !COLUMNS.contains(&self.columns) {
            self.columns = Self::default().columns;
        }
        if self.order.len() > Self::capacity(self.columns, self.bar) {
            *self = Self { bar: self.bar, ..Self::default() };
        }
    }

    /// 버튼마다의 자리. `order`와 같은 순서다.
    pub fn places(&self) -> Vec<Place> {
        let (columns, count) = (self.columns as u32, self.order.len() as u32);
        let (w, gap, tallest) = match columns { 2 => (143, 10, 90), 3 => (92, 10, 90), _ => (68, 8, 78) };
        let rows = count.div_ceil(columns).max(1);
        let room = (Self::bottom(self.bar) - TOP - GAP * (rows - 1)) / rows;
        let fits = BUDGET as u32 / (count.max(1) * w * 2);
        let h = tallest.min(room).min(fits);
        (0..count).map(|i| (12 + (w + gap) * (i % columns), TOP + (h + GAP) * (i / columns), w, h)).collect()
    }

    /// 켜 둔 막대 버튼의 번호와 자리. 남은 것끼리 고르게 놓는다.
    pub fn bar_places(&self) -> Vec<(usize, Place)> {
        let shown: Vec<usize> = (0..BAR.len()).filter(|i| self.bar[*i]).collect();
        let step = BAR_SIZE.0 / shown.len().max(1) as u32;
        let w = (step - 9).min(BAR_WIDEST);
        shown.iter().zip(0..).map(|(i, n)| {
            let x = BAR_AT.0 + step * n + (step - w) / 2;
            (*i, (x, BAR_AT.1 + 8, w, BAR_BUTTON.1))
        }).collect()
    }

    /// 버튼을 `to`번째 자리로 옮긴다.
    pub fn shift(&mut self, menu: usize, to: usize) {
        if let Some(from) = self.order.iter().position(|i| *i == menu) {
            let item = self.order.remove(from);
            self.order.insert(to.min(self.order.len()), item);
        }
    }

    pub fn hidden(&self) -> Vec<usize> {
        (0..MENU.len()).filter(|i| !self.order.contains(i)).collect()
    }
}

const GLYPH: u32 = 44;
static GLYPHS: LazyLock<image::GrayImage> = LazyLock::new(|| {
    image::load_from_memory(include_bytes!("../res/modern/home.png")).expect("프로그램에 든 홈 아이콘이 손상되었습니다.").into_luma8()
});

fn glyph(menu: usize, [r, g, b]: [u8; 3], size: u32) -> RgbaImage {
    let im = RgbaImage::from_fn(GLYPH, GLYPH, |x, y| Rgba([r, g, b, GLYPHS[(menu as u32 * GLYPH + x, y)][0]]));
    crate::pixels::resize(&im, size, size)
}

/// 반투명한 카드 위에 또렷하게 쓴 글자.
fn label(im: &mut RgbaImage, name: &str, (x, y, w, h): Place) -> Result<()> {
    let mut ink = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 255]));
    text::draw_centered(&mut ink, name, (0, 0, w, h), [255; 3])?;
    ink.pixels_mut().for_each(|p| p.0 = [255, 255, 255, p[0]]);
    over(im, &ink, x, y);
    Ok(())
}

/// 버튼 하나의 그림. 카드 뒤로 배경 그림이 조금 비친다.
pub fn button(theme: &Theme, menu: usize, icon: &Source, (w, h): (u32, u32)) -> Result<RgbaImage> {
    if theme.pixel {
        return pixel::button(menu, icon, (w, h));
    }
    let [r, g, b] = theme.card;
    let mut mask = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 255]));
    text::fill_rounded(&mut mask, (0, 0, w, h), 16.0, [221; 3]);
    let mut im = RgbaImage::from_fn(w, h, |x, y| Rgba([r, g, b, mask[(x, y)][0]]));
    // 넓고 낮은 버튼은 그림을 왼쪽에, 나머지는 위쪽에 둔다.
    let wide = w > 100 && h < 80;
    let size = if wide { 34.min(h - 18) } else { 40.min(h - 34) };
    let (cx, cy) = if wide { (32, h / 2) } else { (w / 2, (h - 22) / 2 + 1) };
    let picture = match icon {
        Source::Image(picture) => {
            let dark = icons::is_dark(picture);
            if dark {
                let side = size + 4;
                let mut plate = RgbaImage::from_pixel(side, side, Rgba([r, g, b, 255]));
                text::fill_rounded(&mut plate, (0, 0, side, side), 8.0, [221, 221, 238]);
                over(&mut im, &plate, cx - side / 2, cy - side / 2);
            }
            icons::fit(picture, if dark { size - 2 } else { size })
        }
        _ => glyph(menu, theme.accent, size),
    };
    over(&mut im, &picture, cx - picture.width() / 2, cy - picture.height() / 2);
    label(&mut im, MENU[menu], if wide { (54, 0, w - 62, h) } else { (2, h - 28, w - 4, 22) })?;
    Ok(im)
}

/// 홈에 놓은 순서대로의 버튼 그림. `icons`는 `MENU` 순서다.
pub fn buttons(theme: &Theme, home: &Home, icons: &[Source]) -> Result<Vec<RgbaImage>> {
    ensure!(icons.len() == MENU.len(), "홈 메뉴 아이콘 11개가 필요합니다.");
    home.order.iter().zip(home.places()).map(|(menu, (_, _, w, h))| button(theme, *menu, &icons[*menu], (w, h))).collect()
}

/// 아래 막대 그림. 뺀 버튼의 자리는 투명하다. `alarm`은 도트 테마의 알람 버튼에 놓는다.
pub fn bar(theme: &Theme, home: &Home, alarm: Option<&RgbaImage>) -> Result<RgbaImage> {
    if theme.pixel {
        return Ok(pixel::bar(theme, home, alarm));
    }
    let all = theme.image("volume")?;
    let mut im = RgbaImage::new(BAR_SIZE.0, BAR_SIZE.1);
    for (i, (x, y, w, h)) in home.bar_places() {
        let one = image::imageops::crop_imm(&all, 12 + 70 * i as u32, 8, BAR_BUTTON.0, h).to_image();
        over(&mut im, &one, x + (w - BAR_BUTTON.0) / 2 - BAR_AT.0, y - BAR_AT.1);
    }
    Ok(im)
}

/// 편집기 미리보기용 키보드 홈 화면. `behind`는 키보드에 넣은 배경이다.
pub fn screen(theme: &Theme, home: &Home, icons: &[Source], behind: Option<RgbaImage>, alarm: Option<&RgbaImage>) -> Result<RgbaImage> {
    let mut im = behind.unwrap_or_else(|| RgbaImage::from_pixel(320, 480, Rgba([0, 0, 0, 255])));
    for (button, (x, y, ..)) in buttons(theme, home, icons)?.iter().zip(home.places()) {
        over(&mut im, button, x, y);
    }
    over(&mut im, &bar(theme, home, alarm)?, BAR_AT.0, BAR_AT.1);
    Ok(im)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layout_fits_the_screen_and_storage() {
        for bits in 0..16 {
            let bar = std::array::from_fn(|i| bits >> i & 1 == 1);
            for columns in COLUMNS {
                let most = Home::capacity(columns, bar);
                assert!(most >= 8, "{columns} {bar:?}");
                for count in 1..=most {
                    let home = Home { columns, order: (0..count).collect(), bar };
                    let places = home.places();
                    let all: Vec<_> = places.iter().copied().chain(home.bar_places().into_iter().map(|p| p.1)).collect();
                    for (i, a) in all.iter().enumerate() {
                        assert!(a.0 + a.2 <= 320 && a.1 + a.3 <= 480 && a.3 >= 48, "{columns}열 {count}개 {a:?}");
                        assert!(all[..i].iter().all(|b| a.0 >= b.0 + b.2 || b.0 >= a.0 + a.2 || a.1 >= b.1 + b.3 || b.1 >= a.1 + a.3));
                    }
                    assert!(places.iter().map(|p| (p.2 * p.3 * 2) as usize).sum::<usize>() <= BUDGET);
                }
            }
        }
        assert_eq!(Home::capacity(3, [true; 4]), 11);
        assert_eq!(Home::capacity(2, [true; 4]), 8);
    }

    #[test]
    fn default_is_three_by_three() {
        let home = Home::default();
        let names: Vec<_> = home.order.iter().map(|i| MENU[*i]).collect();
        assert_eq!(names, ["설정", "화면", "조명", "애니메이션", "사진", "음악", "숫자패드", "계산기", "바로가기"]);
        assert_eq!(home.hidden().iter().map(|i| MENU[*i]).collect::<Vec<_>>(), ["실시간", "터치패드"]);
        assert_eq!((home.places()[0], home.places()[8]), ((12, 80, 92, 90), (216, 278, 92, 90)));
        let xs: Vec<_> = home.bar_places().iter().map(|p| p.1.0).collect();
        assert_eq!(xs.len(), 4);
    }

    #[test]
    fn repairs_bad_settings_and_moves_buttons() {
        let mut home = Home { columns: 7, order: vec![4, 4, 99, 1], bar: [false; 4] };
        home.repair();
        assert_eq!(home, Home { columns: 3, order: vec![0, 4, 1], bar: [false; 4] });
        home.shift(0, 2);
        assert_eq!(home.order, [4, 1, 0]);
        home.shift(0, 0);
        assert_eq!(home.order, [0, 4, 1]);
        let mut full = Home { columns: 2, order: (0..11).collect(), bar: [true; 4] };
        full.repair();
        assert!(full.order.len() <= Home::capacity(full.columns, full.bar));
    }

    #[test]
    fn small_buttons_can_still_be_drawn() {
        for size in [(143, 57), (143, 90), (92, 67), (68, 56), (68, 78)] {
            for icon in [Source::Empty, Source::Image(RgbaImage::from_pixel(9, 9, Rgba([0, 0, 0, 255])))] {
                for theme in [Theme::default(), Theme::dots()] {
                    assert_eq!(button(&theme, 3, &icon, size).unwrap().dimensions(), size);
                }
            }
        }
    }
}
