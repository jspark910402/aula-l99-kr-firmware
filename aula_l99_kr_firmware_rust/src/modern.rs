//! 새 디자인: 어두운 3×4 카드 화면과 선 아이콘 메뉴.
//!
//! 제조사 화면에 쓰인 요소(ARGB4444·LT 압축 그림, 그림 위젯, 터치 버튼)만 쓰고, 제조사
//! 원본에서 비어 있는 공간에 새 화면을 더한다. 주소와 원래 값이 예상과 다르면 중단한다.
use crate::{clock, home::{self, BAR_AT, Home}, icons::Source, launch::Target, layout::{BASE, CAPACITY, u16_at, u32_at}, pixels::{self, over}, settings::Row, text, theme::{Theme, rgb565}};
use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};
use std::io::{Cursor, Read};

pub const SLOTS: usize = 12;
pub const TILE_W: u32 = 92;
pub const TILE_H: u32 = 90;

/// 원본의 그림 569개 뒤에 빈칸 하나, 바로가기 배경, 버튼 12개, 홈 버튼을 더한다.
const STOCK_ICONS: usize = 569;
/// `tools`가 만든 하위 메뉴 자료는 홈 버튼을 더하기 전의 그림 표에 맞춰져 있다.
const MENU_ICONS: usize = STOCK_ICONS + 14;
pub const ICONS: usize = MENU_ICONS + home::MENU.len();
/// 원본에서 0으로 비어 있는 공간의 쓰임: 늘린 그림 표, 새 페이지 구성, 압축한 바로가기 배경, 하위 메뉴 그림.
const TABLE_AT: usize = 0xA4_0000;
const RECORDS_AT: usize = 0xA4_3800;
const PANEL_AT: usize = 0xA4_4000;
const PANEL_END: usize = 0xA4_A000;
/// 배경색을 골랐을 때 쓰는 단색 배경과 그것을 깔 화면. 홈(1~3번)은 사용자 배경 그림을 그대로 둔다.
const PLAIN_AT: usize = 0xA7_F000;
pub const PLAIN_PAGES: [usize; 10] = [4, 8, 9, 10, 11, 14, 18, 21, 22, clock::PAGE];
/// 알람 화면 두 개의 구성.
const ALARM_AT: usize = PLAIN_AT + 0x800;
const END: usize = 0xA8_0000;
/// 전용 영역: 홈 버튼, 바로가기 버튼 12개. 이름과 아이콘을 바꾸면 여기만 달라진다.
const HOME_AT: usize = BASE;
const TILES_AT: usize = HOME_AT + home::BUDGET;
const TILE_SIZE: usize = (TILE_W * TILE_H * 2) as usize;

pub(crate) const PANEL_ICON: usize = STOCK_ICONS + 1;
/// 버튼 순서(0~9, `/`, `.`)대로 이어진 그림 번호의 처음.
const TILE_ICON: usize = STOCK_ICONS + 2;
/// 화면이 보내는 숫자패드 코드. 원본의 숫자 키패드 화면(21번)에서 확인했다.
const TOUCH_CODES: [u16; SLOTS] = [63, 59, 60, 61, 56, 57, 58, 52, 53, 54, 49, 64];
const MINUS: u16 = 51;
const PLUS: u16 = 55;

/// 원본의 페이지 표와, 여기서 쓰는 화면. 29번은 원본에서 비어 있다.
const PAGES: usize = 0x2_1DD0;
const HOME_PAGE: usize = 1;
/// 홈과 같은 메뉴를 보여 주는 알람 화면.
const ALARM_PAGES: [usize; 2] = [2, 3];
const NUMPAD_PAGE: usize = 21;
const DECK_PAGE: usize = 29;

pub fn slot_position(slot: usize) -> (u32, u32) {
    (12 + 102 * (slot as u32 % 3), 80 + 99 * (slot as u32 / 3))
}

/// 제조사 배경과 같은 LT 압축: 256색 표와 (반복 횟수-1, 색 번호) 쌍.
pub(crate) fn pack(im: &RgbaImage) -> Result<Vec<u8>> {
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

/// `pack`이 만든 그림을 푼다.
pub(crate) fn unpack(data: &[u8], at: usize) -> Option<RgbaImage> {
    let head = data.get(at..at + 528)?;
    if !head.starts_with(b"LT") || head[6] != 1 || head[15] != 1 {
        return None;
    }
    let (w, h, len) = (u16_at(head, 2).ok()?, u16_at(head, 4).ok()?, u32_at(head, 12).ok()? & 0xff_ffff);
    let runs = data.get(at + 528..at + 528 + len)?;
    let mut colors = runs.chunks_exact(2).flat_map(|run| {
        let c = u16_at(head, 16 + run[1] as usize * 2).unwrap_or(0) as u32;
        std::iter::repeat_n([(c >> 11) * 255 / 31, (c >> 5 & 63) * 255 / 63, (c & 31) * 255 / 31, 255].map(|v| v as u8), run[0] as usize + 1)
    });
    Some(RgbaImage::from_fn(w as u32, h as u32, |_, _| Rgba(colors.next().unwrap_or([0, 0, 0, 255]))))
}

/// 부드러운 가장자리를 위해 버림 대신 반올림해 ARGB4444로 바꾼다.
pub(crate) fn encode(im: &RgbaImage) -> Vec<u8> {
    let mut im = im.clone();
    im.pixels_mut().for_each(|p| p.0 = p.0.map(|v| ((v as u32 + 8) / 17 * 17) as u8));
    pixels::encode(&im)
}

/// 버튼 아래에 보일 이름. 정하지 않았으면 실행 대상에서 따온다.
pub(crate) fn label(row: &Row) -> String {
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

/// 홈 버튼 그림의 주소와 크기.
fn home_pictures(home: &Home) -> Vec<(usize, (u32, u32))> {
    home.places().iter().enumerate().map(|(i, (_, _, w, h))| (HOME_AT + i * (w * h * 2).next_multiple_of(4) as usize, (*w, *h))).collect()
}

/// 전용 영역에 그림을 넣는다. 순서는 바로가기 버튼 12개, 홈 버튼.
pub fn install(region: &mut [u8], home: &Home, pictures: &[RgbaImage]) -> Result<()> {
    let places: Vec<_> = (0..SLOTS).map(|i| (TILES_AT + i * TILE_SIZE, (TILE_W, TILE_H))).chain(home_pictures(home)).collect();
    ensure!(pictures.len() == places.len(), "버튼 그림의 수가 배열과 다릅니다.");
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

pub(crate) const MISMATCH: &str = "새 디자인을 적용할 수 없는 화면 파일입니다.";

/// 화면 하나의 표시 요소와 터치 영역.
fn page(data: &[u8], page: usize) -> Result<[Vec<u8>; 2]> {
    let list = |row: usize| -> Result<Vec<u8>> {
        let (at, len) = (u32_at(data, row)?, u16_at(data, row + 4)? as usize);
        Ok(data.get(at..at + len).context(MISMATCH)?.to_vec())
    };
    let row = PAGES + page * 12;
    Ok([list(row)?, list(row + 6)?])
}

/// 화면의 표시 요소가 있는 자리.
pub(crate) fn display(data: &[u8], page: usize) -> Result<std::ops::Range<usize>> {
    let row = PAGES + page * 12;
    let at = u32_at(data, row)?;
    Ok(at..at + u16_at(data, row + 4)? as usize)
}

/// 압축하지 않은 그림의 자리와 크기. `kind`는 0이 RGB565, 2가 ARGB4444다.
pub(crate) fn raw_picture(data: &[u8], bank: usize, icon: usize, kind: u32) -> Result<(usize, (u32, u32))> {
    let row = TABLE_AT + (bank * ICONS + icon) * 12;
    let (at, w, h) = (u32_at(data, row)?, u16_at(data, row + 4)? as u32, u16_at(data, row + 6)? as u32);
    ensure!(u32_at(data, row + 8)? == (w * h * 2 | kind << 24) as usize, MISMATCH);
    Ok((at, (w, h)))
}

/// 표시 요소를 하나씩 나눈다: 5바이트 머리(마지막이 길이)와 내용.
pub(crate) fn elements(mut list: &[u8]) -> Result<Vec<&[u8]>> {
    let mut out = vec![];
    while !list.is_empty() {
        let len = 5 + (*list.get(4).context(MISMATCH)? & 0x7f) as usize;
        let (one, rest) = list.split_at_checked(len).context(MISMATCH)?;
        out.push(one);
        list = rest;
    }
    Ok(out)
}

/// 원본 홈의 터치 영역에서 버튼을 찾는 값: 옮겨 갈 화면, 없으면 보내는 코드. `home::MENU` 순서.
const MENU_TOUCH: [(u16, u16); 10] = [(32, 4), (32, 16), (32, 17), (96, 0xffff), (32, 18), (32, 19), (32, 20), (32, 21), (32, 22), (32, 23)];
/// 작게, 음소거, 크게, 알람.
const BAR_TOUCH: [(u16, u16); 4] = [(34, 0xffff), (35, 0xffff), (36, 0xffff), (61728, 2)];
const BAR_ICON: u16 = 560;

/// 배열대로 버튼을 놓은 홈의 표시 요소와 터치 영역. 누르면 하는 일은 원본 그대로다.
fn arrange(data: &[u8], home: &Home) -> Result<[Vec<u8>; 2]> {
    let [display, touch] = page(data, HOME_PAGE)?;
    let mut shown = with_menu(&display, home)?;
    if !home.bar.contains(&true) {
        let bar = picture_widget(BAR_AT.0 as u16, BAR_AT.1 as u16, BAR_ICON);
        let kept: Vec<u8> = elements(&shown)?.into_iter().filter(|e| *e != bar).flatten().copied().collect();
        ensure!(kept.len() + bar.len() == shown.len(), MISMATCH);
        shown = kept;
    }
    let find = |(code, page): (u16, u16)| touch.chunks_exact(19).find(|t| u16_at(t, 11).ok() == Some(code) && u16_at(t, 17).ok() == Some(page));
    let mut out = vec![];
    let mut put = |wanted, (x, y, w, h): home::Place| -> Result<()> {
        let mut one = find(wanted).context(MISMATCH)?.to_vec();
        one.splice(3..11, words(&[x, y, x + w - 1, y + h - 1].map(|v| v as u16)));
        out.extend(one);
        Ok(())
    };
    for (menu, place) in home.order.iter().zip(home.places()) {
        if let Some(wanted) = MENU_TOUCH.get(*menu) {
            put(*wanted, place)?;
        }
    }
    for (i, place) in home.bar_places() {
        put(BAR_TOUCH[i], place)?;
    }
    // 바로가기: 누르면 숫자패드 -를 보내고 바로가기 화면으로 간다.
    for (menu, (x, y, w, h)) in home.order.iter().zip(home.places()) {
        if *menu == MENU_TOUCH.len() {
            out.extend(touch_button(x as u16, y as u16, w as u16, h as u16, MINUS, DECK_PAGE as u16));
        }
    }
    Ok([shown, out])
}

/// 메뉴 전체가 한 장이던 그림 자리에 버튼을 하나씩 놓는다.
fn with_menu(display: &[u8], home: &Home) -> Result<Vec<u8>> {
    let whole = picture_widget(19, 80, 0);
    let (mut out, mut found) = (vec![], false);
    for element in elements(display)? {
        if element != whole {
            out.extend(element);
            continue;
        }
        found = true;
        for (i, (x, y, ..)) in home.places().iter().enumerate() {
            out.extend(picture_widget(*x as u16, *y as u16, (MENU_ICONS + i) as u16));
        }
    }
    ensure!(found, MISMATCH);
    Ok(out)
}

/// 원본의 홈을 고른 배열로 바꾸고 바로가기 화면을 더한다.
pub fn prepare(data: &mut [u8], home: &Home) -> Result<()> {
    let table = u32_at(data, 0x30)?;
    ensure!(u32_at(data, 0x34)? == STOCK_ICONS, MISMATCH);
    ensure!(data.get(TABLE_AT..END).is_some_and(|free| free.iter().all(|b| *b == 0)), MISMATCH);
    ensure!(page(data, DECK_PAGE)?.iter().all(Vec::is_empty), MISMATCH);

    for bank in 0..2 {
        let old = table + bank * STOCK_ICONS * 12;
        data.copy_within(old..old + STOCK_ICONS * 12, TABLE_AT + bank * MENU_ICONS * 12);
    }
    data[0x30..0x34].copy_from_slice(&(TABLE_AT as u32).to_le_bytes());
    data[0x34..0x38].copy_from_slice(&(MENU_ICONS as u32).to_le_bytes());

    let [display, touch] = arrange(data, home)?;
    let alarms = ALARM_PAGES.map(|alarm| page(data, alarm).and_then(|[display, _]| with_menu(&display, home)));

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

    let mut place = |mut at: usize, end: usize, lists: &[(usize, Vec<u8>)]| -> Result<()> {
        for (row, list) in lists {
            let row = PAGES + row;
            ensure!(at + list.len() <= end, MISMATCH);
            data[at..at + list.len()].copy_from_slice(list);
            data[row..row + 4].copy_from_slice(&(at as u32).to_le_bytes());
            data[row + 4..row + 6].copy_from_slice(&(list.len() as u16).to_le_bytes());
            at = (at + list.len()).next_multiple_of(4);
        }
        Ok(())
    };
    place(RECORDS_AT, PANEL_AT, &[(HOME_PAGE * 12, display), (HOME_PAGE * 12 + 6, touch), (DECK_PAGE * 12, deck), (DECK_PAGE * 12 + 6, deck_touch)])?;
    let [set, run] = alarms;
    place(ALARM_AT, END, &[(ALARM_PAGES[0] * 12, set?), (ALARM_PAGES[1] * 12, run?)])
}

/// 그림 표에 홈 버튼의 칸을 더한다. 언어마다의 표가 이어져 있어 뒤쪽을 민다.
pub fn widen(data: &mut [u8]) -> Result<()> {
    ensure!(u32_at(data, 0x34)? == MENU_ICONS, MISMATCH);
    let second = TABLE_AT + MENU_ICONS * 12;
    data.copy_within(second..second + MENU_ICONS * 12, TABLE_AT + ICONS * 12);
    data[second..TABLE_AT + ICONS * 12].fill(0);
    data[0x34..0x38].copy_from_slice(&(ICONS as u32).to_le_bytes());
    Ok(())
}

/// 제조사 원본을 새 디자인의 화면으로 바꾼다. 사용자 그림은 `install`이 넣는다.
pub fn patch(data: &mut [u8], theme: &Theme, home: &Home) -> Result<()> {
    prepare(data, home)?;
    let table = TABLE_AT;
    for (at, before, body) in menus()? {
        let place = data.get_mut(at..at + body.len()).context(MISMATCH)?;
        ensure!(crc32fast::hash(place) == before, MISMATCH);
        place.copy_from_slice(&body);
    }
    widen(data)?;
    theme.paint(data)?;
    // 배경 그림이 없는 메뉴 화면은 검은색이거나 사용자 배경이 비친다. 배경색을 고르면 단색을 깐다.
    if theme.background != Theme::default().background {
        let [r, g, b] = theme.background;
        let plain = pack(&RgbaImage::from_pixel(320, 480, Rgba([r, g, b, 255])))?;
        let place = data.get_mut(PLAIN_AT..PLAIN_AT + plain.len()).context(MISMATCH)?;
        ensure!(PLAIN_AT + plain.len() <= ALARM_AT && place.iter().all(|b| *b == 0), MISMATCH);
        place.copy_from_slice(&plain);
        let backgrounds = u32_at(data, 0x20)?;
        for page in PLAIN_PAGES {
            let row = backgrounds + page * 12;
            ensure!(u32_at(data, row + 8)? == 16 << 24, MISMATCH);
            data[row..row + 4].copy_from_slice(&(PLAIN_AT as u32).to_le_bytes());
            data[row + 8..row + 12].copy_from_slice(&(plain.len() as u32 | 3 << 24).to_le_bytes());
        }
    }

    clock::install(data, theme)?;

    // 아래 막대: 같은 크기의 그림을 제자리에서 교체한다.
    let art = [(0, BAR_ICON as usize, home::bar(theme, home, None)?), (1, BAR_ICON as usize, home::bar(theme, home, None)?)];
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
    // 바로가기 배경, 그리고 전용 영역에 놓일 그림들의 주소. 두 언어가 같은 그림을 쓴다.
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
    for (i, (at, size)) in home_pictures(home).into_iter().enumerate() {
        describe(0..2, MENU_ICONS + i, at, size, raw(size));
    }
    for i in 0..SLOTS {
        describe(0..2, TILE_ICON + i, TILES_AT + i * TILE_SIZE, (TILE_W, TILE_H), raw((TILE_W, TILE_H)));
    }

    Ok(())
}

const _: () = {
    assert!(TILES_AT + SLOTS * TILE_SIZE <= BASE + CAPACITY);
    assert!(TABLE_AT + 2 * ICONS * 12 <= RECORDS_AT);
};
