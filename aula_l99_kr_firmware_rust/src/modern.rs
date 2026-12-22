//! 새 디자인: 어두운 3×4 카드 화면과 선 아이콘 메뉴.
//!
//! 제조사 화면에 쓰인 요소(ARGB4444·LT 압축 그림, 그림 위젯, 터치 버튼)만 쓰고, 제조사
//! 원본에서 비어 있는 공간에 새 화면을 더한다. 주소와 원래 값이 예상과 다르면 중단한다.
use crate::{icons::Source, launch::Target, layout::{BASE, CAPACITY, u16_at, u32_at}, pixels::{self, over}, settings::Row, text, theme::{Theme, rgb565}};
use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};
use std::io::{Cursor, Read};

pub const SLOTS: usize = 12;
pub const TILE_W: u32 = 92;
pub const TILE_H: u32 = 90;

/// 원본의 그림 569개 뒤에 홈의 바로가기, 바로가기 배경, 버튼 12개를 더한다.
const STOCK_ICONS: usize = 569;
const ICONS: usize = STOCK_ICONS + 14;
/// 원본에서 0으로 비어 있는 공간의 쓰임: 늘린 그림 표, 새 페이지 구성, 압축한 바로가기 배경, 하위 메뉴 그림.
const TABLE_AT: usize = 0xA4_0000;
const RECORDS_AT: usize = 0xA4_3800;
const PANEL_AT: usize = 0xA4_4000;
const PANEL_END: usize = 0xA4_A000;
/// 배경색을 골랐을 때 쓰는 단색 배경과 그것을 깔 화면. 홈(1~3번)은 사용자 배경 그림을 그대로 둔다.
const PLAIN_AT: usize = 0xA7_F000;
pub const PLAIN_PAGES: [usize; 9] = [4, 8, 9, 10, 11, 14, 18, 21, 22];
/// 전용 영역: 홈 메뉴 그림, 버튼 12개, 홈의 바로가기 그림. 이름과 아이콘을 바꾸면 여기만 달라진다.
const HOME_AT: usize = BASE;
const HOME_SIZE: (u32, u32) = (283, 271);
const TILES_AT: usize = 0xAA_6000;
const TILE_SIZE: usize = (TILE_W * TILE_H * 2) as usize;
const ENTRY_AT: usize = TILES_AT + SLOTS * TILE_SIZE;
const ENTRY_SIZE: (u32, u32) = (60, 69);
const ENTRY_ICON: usize = STOCK_ICONS;
const FREE_END: usize = 0xAE_0000;

/// 홈 화면에서 그림을 바꿀 수 있는 메뉴. 앞의 10개는 그림 한 장, 마지막은 따로 있는 바로가기이다.
pub const MENU: [&str; 11] = ["설정", "화면", "조명", "애니메이션", "음악", "실시간", "사진", "숫자패드", "계산기", "터치패드", "바로가기"];
const HOME_POSITION: (u32, u32) = (19, 80);
const ENTRY_POSITION: (u32, u32) = (167, 280);

const PANEL_ICON: usize = STOCK_ICONS + 1;
/// 버튼 순서(0~9, `/`, `.`)대로 이어진 그림 번호의 처음.
const TILE_ICON: usize = STOCK_ICONS + 2;
/// 화면이 보내는 숫자패드 코드. 원본의 숫자 키패드 화면(21번)에서 확인했다.
const TOUCH_CODES: [u16; SLOTS] = [63, 59, 60, 61, 56, 57, 58, 52, 53, 54, 49, 64];
const MINUS: u16 = 51;
const PLUS: u16 = 55;

/// 원본의 페이지 표와, 여기서 쓰는 화면. 29번은 원본에서 비어 있다.
const PAGES: usize = 0x2_1DD0;
const HOME_PAGE: usize = 1;
const NUMPAD_PAGE: usize = 21;
const DECK_PAGE: usize = 29;

pub fn slot_position(slot: usize) -> (u32, u32) {
    (12 + 102 * (slot as u32 % 3), 80 + 99 * (slot as u32 / 3))
}

/// 홈 화면에서 메뉴 하나의 자리(x, y, 너비, 높이).
pub fn menu_rect(i: usize) -> (u32, u32, u32, u32) {
    let i = i as u32;
    (HOME_POSITION.0 + 74 * (i % 4), HOME_POSITION.1 + 100 * (i / 4), ENTRY_SIZE.0, ENTRY_SIZE.1)
}

/// 고른 아이콘을 넣은 홈 메뉴 그림과 바로가기 그림. `Empty`는 기본 그림을 그대로 둔다.
pub fn home(theme: &Theme, icons: &[Source]) -> Result<[RgbaImage; 2]> {
    ensure!(icons.len() == MENU.len(), "홈 메뉴 아이콘 11개가 필요합니다.");
    let (mut menu, mut entry) = (theme.image("home_ko")?, theme.image("entry")?);
    let [r, g, b] = theme.card;
    for (i, icon) in icons.iter().enumerate() {
        let Source::Image(picture) = icon else { continue };
        let (im, x, y) = if i + 1 == MENU.len() { (&mut entry, 0, 0) } else { (&mut menu, 74 * (i as u32 % 4), 100 * (i as u32 / 4)) };
        // 카드 안쪽에서 글자 위의 그림 자리만 비운다.
        let dark = crate::icons::is_dark(picture);
        for (px, py) in (8..52).flat_map(|px| (6..46).map(move |py| (px, py))) {
            im.put_pixel(x + px, y + py, Rgba([r, g, b, 221]));
        }
        if dark {
            let mut plate = RgbaImage::from_pixel(38, 38, Rgba([r, g, b, 255]));
            text::fill_rounded(&mut plate, (0, 0, 38, 38), 8.0, [221, 221, 238]);
            over(im, &plate, x + 11, y + 7);
        }
        let picture = crate::icons::fit(picture, if dark { 32 } else { 36 });
        over(im, &picture, x + 30 - picture.width() / 2, y + 26 - picture.height() / 2);
    }
    Ok([menu, entry])
}

/// 편집기 미리보기용 키보드 홈 화면.
pub fn home_screen(theme: &Theme, icons: &[Source]) -> Result<RgbaImage> {
    let mut im = RgbaImage::from_pixel(320, 480, Rgba([0, 0, 0, 255]));
    let [menu, entry] = home(theme, icons)?;
    over(&mut im, &menu, HOME_POSITION.0, HOME_POSITION.1);
    over(&mut im, &entry, ENTRY_POSITION.0, ENTRY_POSITION.1);
    over(&mut im, &theme.image("volume")?, 16, 383);
    Ok(im)
}

/// 제조사 배경과 같은 LT 압축: 256색 표와 (반복 횟수-1, 색 번호) 쌍.
fn pack(im: &RgbaImage) -> Result<Vec<u8>> {
    let values: Vec<u16> = im.pixels().map(|p| rgb565([p[0], p[1], p[2]])).collect();
    let mut colors = values.clone();
    colors.sort_unstable();
    colors.dedup();
    ensure!(colors.len() <= 256, "배경 그림의 색이 너무 많습니다.");
    let mut runs = vec![];
    for run in values.chunk_by(|a, b| a == b).flat_map(|same| same.chunks(256)) {
        runs.extend([(run.len() - 1) as u8, colors.binary_search(&run[0]).unwrap() as u8]);
    }
    colors.resize(256, 0);
    let mut out = b"LT".to_vec();
    out.extend(words(&[im.width() as u16, im.height() as u16]));
    out.extend([1, 3]);
    out.extend((528 + runs.len() as u32).to_le_bytes());
    out.extend(&(runs.len() as u32).to_le_bytes()[..3]);
    out.push(1);
    out.extend(words(&colors));
    out.extend(runs);
    Ok(out)
}

/// 부드러운 가장자리를 위해 버림 대신 반올림해 ARGB4444로 바꾼다.
fn encode(im: &RgbaImage) -> Vec<u8> {
    let mut im = im.clone();
    im.pixels_mut().for_each(|p| p.0 = p.0.map(|v| ((v as u32 + 8) / 17 * 17) as u8));
    pixels::encode(&im)
}

/// 버튼 아래에 보일 이름. 정하지 않았으면 실행 대상에서 따온다.
fn label(row: &Row) -> String {
    let name = row.name.trim();
    if !name.is_empty() {
        return name.into();
    }
    match Target::parse(&row.target) {
        Ok(None) => "비어 있음".into(),
        Ok(Some(target)) => target.short_name().unwrap_or("앱".into()),
        Err(_) => "확인 필요".into(),
    }
}

pub fn tile(theme: &Theme, row: &Row, icon: &Source) -> Result<RgbaImage> {
    let mut im = theme.image("card")?;
    let picture = match icon {
        Source::Empty => {
            let mut plus = theme.image("plus")?;
            let [r, g, b] = theme.accent;
            plus.pixels_mut().for_each(|p| p.0 = [r, g, b, (p[3] as u32 * 7 / 10) as u8]);
            plus
        }
        Source::Web => theme.image("web")?,
        Source::File => theme.image("file")?,
        Source::Image(picture) => {
            let picture = crate::icons::fit(picture, 44);
            if crate::icons::is_dark(&picture) {
                text::fill_rounded(&mut im, (21, 9, 50, 50), 10.0, [221, 221, 238]);
                crate::icons::fit(&picture, 38)
            } else {
                picture
            }
        }
    };
    over(&mut im, &picture, (TILE_W - picture.width()) / 2, 12 + (44 - picture.height()) / 2);
    let color = if row.name.trim().is_empty() && row.target.trim().is_empty() { [153, 153, 153] } else { [255; 3] };
    text::draw_centered(&mut im, &label(row), (4, 60, 84, 24), color)?;
    Ok(im)
}

/// `tools/make_menu_patch.py`가 만든 하위 메뉴의 바뀐 구간: (주소, 원래 내용의 CRC32, 새 내용).
pub fn menus() -> Result<Vec<(usize, u32, Vec<u8>)>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(include_bytes!("../res/modern/menu.zip")))?;
    let mut all = vec![];
    archive.by_name("menu.bin")?.read_to_end(&mut all)?;
    let (mut out, mut at) = (vec![], 0);
    while at < all.len() {
        let (start, len) = (u32_at(&all, at)?, u32_at(&all, at + 4)?);
        let body = all.get(at + 12..at + 12 + len).context("메뉴 그림 자료가 손상되었습니다.")?;
        out.push((start, u32_at(&all, at + 8)? as u32, body.to_vec()));
        at += 12 + len;
    }
    Ok(out)
}

/// 전용 영역에 그림을 넣는다. 순서는 버튼 12개, 홈 메뉴, 홈의 바로가기.
pub fn install(region: &mut [u8], pictures: &[RgbaImage]) -> Result<()> {
    let places: Vec<_> = (0..SLOTS).map(|i| (TILES_AT + i * TILE_SIZE, (TILE_W, TILE_H)))
        .chain([(HOME_AT, HOME_SIZE), (ENTRY_AT, ENTRY_SIZE)]).collect();
    ensure!(pictures.len() == places.len(), "버튼 12개와 홈 메뉴 그림 2개가 필요합니다.");
    for (im, (at, size)) in pictures.iter().zip(places) {
        ensure!(im.dimensions() == size, "그림 크기가 자리와 다릅니다.");
        let (at, data) = (at - BASE, encode(im));
        region.get_mut(at..at + data.len()).context("그림 자리를 벗어났습니다.")?.copy_from_slice(&data);
    }
    Ok(())
}

fn words(values: &[u16]) -> impl Iterator<Item = u8> {
    values.iter().flat_map(|v| v.to_le_bytes())
}
fn picture_widget(x: u16, y: u16, icon: u16) -> Vec<u8> {
    let mut out = vec![3, 0, 0xff, 0xff, 14];
    out.extend(words(&[7, x, y, icon, 0xffff, 0, 0]));
    out
}
fn touch_button(x: u16, y: u16, w: u16, h: u16, code: u16, page: u16) -> Vec<u8> {
    let mut out = vec![0x01, 0xc0, 16];
    out.extend(words(&[x, y, x + w - 1, y + h - 1, code, 0xffff, 0xffff, page]));
    out
}

const MISMATCH: &str = "새 디자인을 적용할 수 없는 화면 파일입니다.";

/// 화면 하나의 표시 요소와 터치 영역.
fn page(data: &[u8], page: usize) -> Result<[Vec<u8>; 2]> {
    let list = |row: usize| -> Result<Vec<u8>> {
        let (at, len) = (u32_at(data, row)?, u16_at(data, row + 4)? as usize);
        Ok(data.get(at..at + len).context(MISMATCH)?.to_vec())
    };
    let row = PAGES + page * 12;
    Ok([list(row)?, list(row + 6)?])
}

/// 표시 요소를 하나씩 나눈다: 5바이트 머리(마지막이 길이)와 내용.
fn elements(mut list: &[u8]) -> Result<Vec<&[u8]>> {
    let mut out = vec![];
    while !list.is_empty() {
        let len = 5 + (*list.get(4).context(MISMATCH)? & 0x7f) as usize;
        let (one, rest) = list.split_at_checked(len).context(MISMATCH)?;
        out.push(one);
        list = rest;
    }
    Ok(out)
}

/// 원본에 홈의 바로가기 버튼과 바로가기 화면을 더한다. 원래 있던 요소와 터치는 그대로다.
pub fn prepare(data: &mut [u8]) -> Result<()> {
    let table = u32_at(data, 0x30)?;
    ensure!(u32_at(data, 0x34)? == STOCK_ICONS, MISMATCH);
    ensure!(data.get(TABLE_AT..FREE_END).is_some_and(|free| free.iter().all(|b| *b == 0)), MISMATCH);
    ensure!(page(data, DECK_PAGE)?.iter().all(Vec::is_empty), MISMATCH);

    for bank in 0..2 {
        let old = table + bank * STOCK_ICONS * 12;
        data.copy_within(old..old + STOCK_ICONS * 12, TABLE_AT + bank * ICONS * 12);
    }
    data[0x30..0x34].copy_from_slice(&(TABLE_AT as u32).to_le_bytes());
    data[0x34..0x38].copy_from_slice(&(ICONS as u32).to_le_bytes());

    // 홈: 누르면 숫자패드 -를 보내고 바로가기 화면으로 간다.
    let [mut home, mut home_touch] = page(data, HOME_PAGE)?;
    let ((x, y), (w, h)) = (ENTRY_POSITION, ENTRY_SIZE);
    home.extend(picture_widget(x as u16, y as u16, ENTRY_ICON as u16));
    home_touch.extend(touch_button(x as u16, y as u16, w as u16, h as u16, MINUS, DECK_PAGE as u16));

    // 바로가기: 배경, 숫자 키패드 화면과 같은 상단 표시줄, 카드 12개. 뒤로 가면 숫자패드 +를 보낸다.
    let [numpad, _] = page(data, NUMPAD_PAGE)?;
    let title_or_back = |e: &[u8]| e[0] == 3 && matches!(u16_at(e, 11), Ok(119 | 318));
    let mut deck = picture_widget(0, 0, PANEL_ICON as u16);
    elements(&numpad)?.into_iter().filter(|e| !title_or_back(e)).for_each(|e| deck.extend(e));
    let mut deck_touch = touch_button(0, 38, 120, 38, PLUS, HOME_PAGE as u16);
    for (slot, code) in TOUCH_CODES.iter().enumerate() {
        let (x, y) = slot_position(slot);
        deck.extend(picture_widget(x as u16, y as u16, (TILE_ICON + slot) as u16));
        deck_touch.extend(touch_button(x as u16, y as u16, TILE_W as u16, TILE_H as u16, *code, 0xffff));
    }

    let mut at = RECORDS_AT;
    for (row, list) in [(HOME_PAGE * 12, home), (HOME_PAGE * 12 + 6, home_touch), (DECK_PAGE * 12, deck), (DECK_PAGE * 12 + 6, deck_touch)] {
        let row = PAGES + row;
        ensure!(at + list.len() <= PANEL_AT, MISMATCH);
        data[at..at + list.len()].copy_from_slice(&list);
        data[row..row + 4].copy_from_slice(&(at as u32).to_le_bytes());
        data[row + 4..row + 6].copy_from_slice(&(list.len() as u16).to_le_bytes());
        at = (at + list.len()).next_multiple_of(4);
    }
    Ok(())
}

/// 제조사 원본을 새 디자인의 화면으로 바꾼다. 사용자 그림은 `install`이 넣는다.
pub fn patch(data: &mut [u8], theme: &Theme) -> Result<()> {
    prepare(data)?;
    let table = TABLE_AT;
    for (at, before, body) in menus()? {
        let place = data.get_mut(at..at + body.len()).context(MISMATCH)?;
        ensure!(crc32fast::hash(place) == before, MISMATCH);
        place.copy_from_slice(&body);
    }
    theme.paint(data)?;
    // 배경 그림이 없는 메뉴 화면은 검은색이거나 사용자 배경이 비친다. 배경색을 고르면 단색을 깐다.
    if theme.background != Theme::default().background {
        let [r, g, b] = theme.background;
        let plain = pack(&RgbaImage::from_pixel(320, 480, Rgba([r, g, b, 255])))?;
        let place = data.get_mut(PLAIN_AT..PLAIN_AT + plain.len()).context(MISMATCH)?;
        ensure!(PLAIN_AT + plain.len() <= BASE && place.iter().all(|b| *b == 0), MISMATCH);
        place.copy_from_slice(&plain);
        let backgrounds = u32_at(data, 0x20)?;
        for page in PLAIN_PAGES {
            let row = backgrounds + page * 12;
            ensure!(u32_at(data, row + 8)? == 16 << 24, MISMATCH);
            data[row..row + 4].copy_from_slice(&(PLAIN_AT as u32).to_le_bytes());
            data[row + 8..row + 12].copy_from_slice(&(plain.len() as u32 | 3 << 24).to_le_bytes());
        }
    }

    // 영어 홈 메뉴와 볼륨: 같은 크기의 그림을 제자리에서 교체한다.
    let art = [
        (0, 0, theme.image("home_en")?),
        (0, 560, theme.image("volume")?), (1, 560, theme.image("volume")?),
    ];
    for (bank, index, im) in &art {
        let row = table + (bank * ICONS + index) * 12;
        let at = u32_at(data, row)?;
        let size = (im.width() * im.height() * 2) as usize;
        ensure!(
            u16_at(data, row + 4)? as u32 == im.width()
                && u16_at(data, row + 6)? as u32 == im.height()
                && u32_at(data, row + 8)? == size | 2 << 24,
            MISMATCH
        );
        data.get_mut(at..at + size).context(MISMATCH)?.copy_from_slice(&encode(im));
    }
    // 바로가기 배경, 그리고 전용 영역에 놓일 그림들의 주소. 영어 화면의 홈 메뉴는 고정이다.
    let background = pack(&theme.image("panel")?)?;
    ensure!(PANEL_AT + background.len() <= PANEL_END, MISMATCH);
    data[PANEL_AT..PANEL_AT + background.len()].copy_from_slice(&background);
    let mut describe = |banks: std::ops::Range<usize>, icon: usize, at: usize, (w, h): (u32, u32), kind: u32| {
        for bank in banks {
            let row = table + (bank * ICONS + icon) * 12;
            data[row..row + 4].copy_from_slice(&(at as u32).to_le_bytes());
            data[row + 4..row + 8].copy_from_slice(&words(&[w as u16, h as u16]).collect::<Vec<_>>());
            data[row + 8..row + 12].copy_from_slice(&kind.to_le_bytes());
        }
    };
    let raw = |(w, h): (u32, u32)| (w * h * 2) | 2 << 24;
    describe(0..2, PANEL_ICON, PANEL_AT, (320, 480), background.len() as u32 | 3 << 24);
    describe(1..2, 0, HOME_AT, HOME_SIZE, raw(HOME_SIZE));
    describe(0..2, ENTRY_ICON, ENTRY_AT, ENTRY_SIZE, raw(ENTRY_SIZE));
    for i in 0..SLOTS {
        describe(0..2, TILE_ICON + i, TILES_AT + i * TILE_SIZE, (TILE_W, TILE_H), raw((TILE_W, TILE_H)));
    }

    Ok(())
}

const _: () = {
    assert!(HOME_AT + (HOME_SIZE.0 * HOME_SIZE.1 * 2) as usize <= TILES_AT);
    assert!(ENTRY_AT + (ENTRY_SIZE.0 * ENTRY_SIZE.1 * 2) as usize <= FREE_END);
    assert!(FREE_END == BASE + CAPACITY);
};
