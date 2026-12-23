//! 도트 테마의 그림: 풀밭 위의 캐릭터와 이름표, 이중 테두리 버튼.
//!
//! 캐릭터는 사용자가 `data/pixel`에 넣은 이미지이고, 없는 자리에는 직접 만든 몬스터가 나온다.
use crate::{home::{self, BAR_AT, BAR_SIZE, Home, MENU}, icons::{self, Source, picture_file}, keep, modern::{TILE_H, TILE_W, label}, pixels::{self, over}, settings::Row, text, theme::{Color, Theme}};
use anyhow::{Context, Result};
use image::{Rgba, RgbaImage, imageops::{self, FilterType}};
use std::{path::{Path, PathBuf}, sync::LazyLock};

/// 바로가기 카드의 모서리와 빈 카드에 놓는 이미지의 이름.
pub const BALL: &str = "볼";
/// 아래 막대의 알람 버튼과 타이머 화면에 놓는 이미지의 이름.
pub const ALARM: &str = "알람";
/// 안쪽 화면에 까는 이미지의 이름.
pub const BACKDROP: &str = "배경";
const KINDS: [&str; 6] = ["png", "webp", "gif", "bmp", "jpg", "jpeg"];

pub(crate) const CREAM: Color = [255, 255, 238];
pub(crate) const INK: Color = [17, 34, 51];
pub(crate) const FAINT: Color = [119, 119, 153];
/// 발밑 풀 그림자.
const GRASS: [Color; 2] = [[68, 136, 51], [85, 170, 68]];

/// 자리 그림 한 칸. `tools/make_pixel_art.py`가 `MENU` 순서로 그린다.
const CELL: (u32, u32) = (44, 33);
static STAND_INS: LazyLock<RgbaImage> = LazyLock::new(|| {
    image::load_from_memory(include_bytes!("../res/modern/pixel.png")).expect("프로그램에 든 도트 그림이 손상되었습니다.").into_rgba8()
});

/// 사용자 이미지를 넣는 폴더. 파일 이름은 메뉴 이름이다.
pub fn folder(root: &Path) -> PathBuf {
    root.join("data").join("pixel")
}

/// 테마의 이름. 이미지 폴더의 `이름.txt` 첫 줄로 바꿀 수 있다.
pub fn name(root: &Path) -> String {
    let text = std::fs::read_to_string(folder(root).join("이름.txt")).unwrap_or_default();
    let line: String = text.trim_start_matches('\u{feff}').lines().next().unwrap_or_default().trim().chars().take(10).collect();
    if line.is_empty() { "도트 테마".into() } else { line }
}

fn find(root: &Path, name: &str) -> Option<PathBuf> {
    KINDS.iter().map(|kind| folder(root).join(format!("{name}.{kind}"))).find(|p| p.is_file())
}

/// 안쪽 화면에 깔 그림. 화면을 채우고 넘치는 부분은 자른다. 폴더에 없으면 키보드에 넣은 배경이다.
pub fn backdrop(root: &Path) -> Result<Option<RgbaImage>> {
    let Some(path) = find(root, BACKDROP) else { return Ok(keep::background(root)) };
    let picture = picture_file(&path)?;
    Ok(Some(if picture.dimensions() == (320, 480) { picture } else { image::DynamicImage::from(picture).resize_to_fill(320, 480, FilterType::Triangle).into_rgba8() }))
}

/// 메뉴의 캐릭터. 사용자 이미지가 없으면 직접 만든 몬스터다.
pub(crate) fn figure(root: &Path, name: &str) -> Result<RgbaImage> {
    Ok(own(root, name)?.unwrap_or_else(|| stand_in(MENU.iter().position(|menu| *menu == name).unwrap_or(0))))
}

fn stand_in(menu: usize) -> RgbaImage {
    imageops::crop_imm(&*STAND_INS, menu as u32 * CELL.0, 0, CELL.0, CELL.1).to_image()
}

/// 사용자가 넣은 이미지. 배경과 여백을 뺀 것이다. 없으면 `None`.
pub fn own(root: &Path, name: &str) -> Result<Option<RgbaImage>> {
    let Some(path) = find(root, name) else { return Ok(None) };
    let picture = picture_file(&path)?;
    trim(&clear(picture)).with_context(|| format!("그림이 모두 투명합니다: {}", path.display())).map(Some)
}

/// 투명한 곳이 없고 네 모서리가 같은 색이면, 가장자리에서 이어진 그 색을 배경으로 보고 지운다.
fn clear(mut im: RgbaImage) -> RgbaImage {
    const NEAR: u8 = 12;
    let (w, h) = im.dimensions();
    let back = *im.get_pixel(0, 0);
    let same = |p: &Rgba<u8>| (0..3).all(|c| p[c].abs_diff(back[c]) <= NEAR);
    let corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
    if im.pixels().any(|p| p[3] < 255) || !corners.iter().all(|(x, y)| same(im.get_pixel(*x, *y))) {
        return im;
    }
    let mut next: Vec<(u32, u32)> = (0..w).flat_map(|x| [(x, 0), (x, h - 1)]).chain((0..h).flat_map(|y| [(0, y), (w - 1, y)])).collect();
    while let Some((x, y)) = next.pop() {
        let p = im.get_pixel_mut(x, y);
        if p[3] == 0 || !same(p) {
            continue;
        }
        p[3] = 0;
        next.extend([(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)].into_iter().filter(|(x, y)| *x < w && *y < h));
    }
    im
}

/// 둘레의 투명한 여백을 잘라 낸다.
fn trim(im: &RgbaImage) -> Option<RgbaImage> {
    let seen = || im.enumerate_pixels().filter(|(.., p)| p[3] >= 128);
    let (left, right) = (seen().map(|p| p.0).min()?, seen().map(|p| p.0).max()?);
    let (top, bottom) = (seen().map(|p| p.1).min()?, seen().map(|p| p.1).max()?);
    Some(imageops::crop_imm(im, left, top, right - left + 1, bottom - top + 1).to_image())
}

/// 자리에 맞춘다. 도트가 뭉개지지 않게 정수배로만 키우고, 작은 그림만 도트가 커 보이지 않게 `most`배에서 멈춘다.
pub(crate) fn fit(im: &RgbaImage, (w, h): (u32, u32), most: u32) -> RgbaImage {
    let times = (w / im.width()).min(h / im.height()).min(most);
    if times >= 1 {
        return imageops::resize(im, im.width() * times, im.height() * times, FilterType::Nearest);
    }
    let scale = (w as f64 / im.width() as f64).min(h as f64 / im.height() as f64);
    let dim = |v: u32| ((v as f64 * scale) as u32).max(1);
    pixels::resize(im, dim(im.width()), dim(im.height()))
}

pub(crate) fn fill(im: &mut RgbaImage, (x, y, w, h): home::Place, [r, g, b]: Color) {
    for py in y..y + h {
        for px in x..x + w {
            im.put_pixel(px, py, Rgba([r, g, b, 255]));
        }
    }
}

/// 모서리를 도트로 깎은 사각형.
pub(crate) fn notched(im: &mut RgbaImage, (x, y, w, h): home::Place, cut: u32, color: Color) {
    for step in (0..=cut).step_by(2) {
        let across = cut - step;
        fill(im, (x + across, y + step, w - 2 * across, h - 2 * step), color);
    }
}

/// 이중 테두리: 바깥 선, 바탕, 안쪽 선, 바탕.
pub(crate) fn frame(im: &mut RgbaImage, (x, y, w, h): home::Place, face: Color, outer: Color, inner: Color) {
    for (inset, color) in [(0, outer), (2, face), (4, inner), (6, face)] {
        notched(im, (x + inset, y + inset, w - 2 * inset, h - 2 * inset), 4, color);
    }
}

/// 가운데가 (cx, cy)인 납작한 풀 그림자.
pub(crate) fn grass(im: &mut RgbaImage, (cx, cy): (u32, u32), (rx, ry): (u32, u32)) {
    let (cx, cy, rx, ry) = (cx as i32, cy as i32, rx as i32, ry as i32);
    for (shrink, color) in [(0, GRASS[0]), (2, GRASS[1])] {
        let (a, b) = (rx - 2 * shrink, ry - shrink / 2);
        for y in -b..=b {
            // 두 점씩 묶어 가장자리도 도트로 보이게 한다.
            let half = (a as f32 * (1.0 - (y as f32 / (b as f32 + 0.5)).powi(2)).sqrt()) as i32 / 2 * 2;
            fill(im, ((cx - half) as u32, (cy + y) as u32, 2 * half as u32, 1), color);
        }
    }
}

/// 홈 버튼: 풀 그림자 위의 캐릭터와 이름표.
pub fn button(menu: usize, icon: &Source, (w, h): (u32, u32)) -> Result<RgbaImage> {
    let mut im = RgbaImage::new(w, h);
    let plate = if h > 80 { 22 } else { 20 };
    let room = h - plate - 2;
    let ry = (room / 9).max(3);

    grass(&mut im, (w / 2, room - ry), (w.min(92) / 2 - 6, ry));
    // 조금 큰 그림은 줄이지 않고 발끝을 이름표 뒤에 둔다.
    const BEHIND: u32 = 6;
    let (space, most) = ((w - 4, room + BEHIND), if h > 80 { 3 } else { 2 });
    let picture = match icon {
        Source::Image(picture) => fit(picture, space, most),
        _ => fit(&stand_in(menu), space, most),
    };
    over(&mut im, &picture, (w - picture.width()) / 2, room.saturating_sub(picture.height()));
    let place = (0, h - plate, w, plate);
    notched(&mut im, place, 2, INK);
    notched(&mut im, (2, place.1 + 2, w - 4, plate - 4), 2, CREAM);
    text::draw_dots(&mut im, MENU[menu], (2, place.1 + 2, w - 4, plate - 4), INK)?;
    Ok(im)
}

const SPEAKER: [&str; 7] = ["...#", "..##", "####", "####", "####", "..##", "...#"];
/// 작게, 음소거, 크게.
const SIGNS: [[&str; 7]; 3] = [
    ["", "", "", ".###", "", "", ""],
    ["", ".#...#", "..#.#", "...#", "..#.#", ".#...#", ""],
    ["", "...#", "...#", ".#####", "...#", "...#", ""],
];
const BELL: [&str; 8] = ["....#", "..#####", ".#######", ".#######", ".#######", ".#######", "#########", "....#"];
const PLUS: [&str; 5] = ["..#", "..#", "#####", "..#", "..#"];

/// `#`마다 `size` 크기의 점을 찍는다.
pub(crate) fn stamp(im: &mut RgbaImage, rows: &[&str], (x, y): (u32, u32), size: u32, color: Color) {
    for (line, row) in rows.iter().zip(0..) {
        for (column, _) in line.bytes().enumerate().filter(|(_, b)| *b == b'#') {
            fill(im, (x + column as u32 * size, y + row * size, size, size), color);
        }
    }
}

/// 음량 버튼의 그림: 작게, 음소거, 크게.
pub(crate) fn speaker(im: &mut RgbaImage, sign: usize, (cx, cy): (u32, u32)) {
    stamp(im, &SPEAKER, (cx - 15, cy - 10), 3, CREAM);
    stamp(im, &SIGNS[sign], (cx - 2, cy - 10), 3, CREAM);
}

/// 아래 막대. 뺀 버튼의 자리는 투명하다. `alarm`은 알람 버튼의 캐릭터다.
pub fn bar(theme: &Theme, home: &Home, alarm: Option<&RgbaImage>) -> RgbaImage {
    let mut im = RgbaImage::new(BAR_SIZE.0, BAR_SIZE.1);
    for (i, (x, y, w, h)) in home.bar_places() {
        let (x, y) = (x - BAR_AT.0, y - BAR_AT.1);
        frame(&mut im, (x, y, w, h), theme.card, INK, theme.accent);
        let (cx, cy) = (x + w / 2, y + h / 2);
        match alarm {
            _ if i < SIGNS.len() => speaker(&mut im, i, (cx, cy)),
            Some(picture) => {
                let picture = fit(picture, (w - 14, h - 14), 1);
                over(&mut im, &picture, cx - picture.width() / 2, cy - picture.height() / 2);
            }
            None => stamp(&mut im, &BELL, (cx - 13, cy - 12), 3, CREAM),
        }
    }
    im
}

/// 바로가기 카드. 볼 이미지가 있으면 오른쪽 위에 작게, 빈 카드에는 가운데에 크게 놓는다.
pub fn tile(theme: &Theme, row: &Row, icon: &Source, ball: Option<RgbaImage>) -> Result<RgbaImage> {
    const ICON: u32 = 44;
    let mut im = RgbaImage::new(TILE_W, TILE_H);
    frame(&mut im, (0, 0, TILE_W, TILE_H), CREAM, INK, INK);
    let mut put = |picture: &RgbaImage| over(&mut im, picture, (TILE_W - picture.width()) / 2, 11 + (ICON - picture.height()) / 2);
    match (icon, &ball) {
        (Source::Empty, Some(ball)) => put(&fit(ball, (36, 36), 3)),
        (Source::Empty, None) => stamp(&mut im, &PLUS, (TILE_W / 2 - 13, 20), 5, FAINT),
        (Source::Image(picture), _) => put(&icons::fit(picture, ICON)),
        (other, _) => {
            // 웹과 파일 그림은 어두운 카드용 색이라 남색 판을 깐다.
            let picture = theme.image(if matches!(other, Source::Web) { "web" } else { "file" })?;
            notched(&mut im, (TILE_W / 2 - 23, 10, 46, 46), 4, theme.card);
            over(&mut im, &icons::fit(&picture, 38), TILE_W / 2 - 19, 14);
        }
    }
    if let (Some(ball), false) = (&ball, matches!(icon, Source::Empty)) {
        let small = fit(ball, (18, 18), 1);
        over(&mut im, &small, TILE_W - 5 - small.width(), 5);
    }
    let empty = row.name.trim().is_empty() && row.target.trim().is_empty();
    text::draw_dots(&mut im, &label(row), (8, 60, TILE_W - 16, 20), if empty { FAINT } else { INK })?;
    Ok(im)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_pictures_lose_background_and_margin_and_stay_sharp() {
        let dir = tempfile::tempdir().unwrap();
        assert!(own(dir.path(), "설정").unwrap().is_none());
        std::fs::create_dir_all(folder(dir.path())).unwrap();
        // 흰 배경 위의 빨간 고리. 안쪽의 흰색은 배경이 아니므로 남는다.
        let ring = RgbaImage::from_fn(30, 30, |x, y| {
            let inside = |from: u32, to: u32| (from..to).contains(&x) && (from..to).contains(&y);
            if inside(10, 20) && !inside(13, 17) { Rgba([255, 0, 0, 255]) } else { Rgba([255; 4]) }
        });
        ring.save(folder(dir.path()).join("설정.png")).unwrap();
        let mine = own(dir.path(), "설정").unwrap().unwrap();
        assert_eq!((mine.dimensions(), mine[(5, 5)].0), ((10, 10), [255; 4]));
        let big = fit(&mine, (88, 66), 3);
        assert_eq!(big.dimensions(), (30, 30));
        assert!(big.pixels().all(|p| [[255, 0, 0, 255], [255; 4]].contains(&p.0)));
        assert_eq!(fit(&RgbaImage::new(100, 50), (40, 40), 3).dimensions(), (40, 20));
        RgbaImage::new(4, 4).save(folder(dir.path()).join("음악.png")).unwrap();
        assert!(own(dir.path(), "음악").is_err());
        assert_eq!(name(dir.path()), "도트 테마");
        std::fs::write(folder(dir.path()).join("이름.txt"), "\u{feff} 내 테마 \r\n둘째 줄").unwrap();
        assert_eq!(name(dir.path()), "내 테마");
    }

    #[test]
    fn stand_ins_cover_every_menu() {
        assert_eq!(STAND_INS.dimensions(), (CELL.0 * MENU.len() as u32, CELL.1));
        for i in 0..MENU.len() as u32 {
            assert!(imageops::crop_imm(&*STAND_INS, i * CELL.0, 0, CELL.0, CELL.1).to_image().pixels().filter(|p| p[3] == 255).count() > 300);
        }
    }
}
