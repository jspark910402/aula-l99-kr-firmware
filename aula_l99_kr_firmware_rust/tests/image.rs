//! 제조사 원본 화면으로 새 디자인이 바꾸는 범위와 결과를 확인한다.
use l99::{boot::{self, Boot}, home::{self, Home}, media::{Frame, Media, Slot}, icons::{self, Source}, layout::{self, BASE, CAPACITY}, modern, pixels, settings::{Row, Settings}, player::{self, GLYPHS}, scene, theme::{self, Theme}, title, updater};
use std::{fs, path::PathBuf, sync::LazyLock};

/// 늘려서 옮긴 그림 표와 언어마다의 그림 수.
const TABLE: usize = 0xA4_0000;
const ICONS: usize = 594;
const PAGES: usize = 0x2_1DD0;

fn root() -> PathBuf {
    env!("CARGO_MANIFEST_DIR").into()
}
static ORIGINAL: LazyLock<Vec<u8>> = LazyLock::new(|| layout::read_stock(&root()).unwrap());

fn u16s(data: &[u8]) -> Vec<u16> {
    data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect()
}
fn u32_at(data: &[u8], at: usize) -> usize {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize
}

/// 그림 표를 옮긴 원본. 메뉴를 바꾸기 전과 비교할 때 쓴다.
fn prepared() -> Vec<u8> {
    let mut image = ORIGINAL.clone();
    modern::prepare(&mut image, &Home::default()).unwrap();
    modern::widen(&mut image).unwrap();
    image
}

#[test]
fn stock_gains_only_a_table_and_two_pages() {
    let image = prepared();
    let rows = [1, 29].map(|page| PAGES + page * 12);
    // 1~3번(홈과 알람)과 29번(바로가기) 화면의 자리만 바뀐다.
    for range in [0..0x30, 0x38..rows[0], rows[0] + 36..rows[1], rows[1] + 12..TABLE, 0xA4_4000..0xA7_F800, 0xA8_0000..image.len()] {
        assert!(image[range.clone()] == ORIGINAL[range.clone()], "{range:x?}");
    }
    // 옮긴 표에서 원래 그림의 번호와 내용은 그대로다.
    let old = u32_at(&ORIGINAL, 0x30);
    assert_eq!((u32_at(&image, 0x30), u32_at(&image, 0x34)), (TABLE, ICONS));
    for bank in 0..2 {
        let (from, to) = (old + bank * 569 * 12, TABLE + bank * ICONS * 12);
        assert!(image[to..to + 569 * 12] == ORIGINAL[from..from + 569 * 12]);
    }
}

/// 배열을 바꿔도 버튼이 하는 일은 원본과 같고, 그림과 누르는 자리가 일치한다.
#[test]
fn home_buttons_keep_their_actions_in_any_layout() {
    let touches = |data: &[u8], page: usize| -> Vec<(u8, Vec<u16>)> {
        list(data, PAGES + page * 12 + 6).chunks_exact(19).map(|t| (t[1], u16s(&t[3..]))).collect()
    };
    let widgets = |data: &[u8], page: usize| -> Vec<Vec<u8>> {
        let (mut rest, mut out) = (list(data, PAGES + page * 12), vec![]);
        while !rest.is_empty() {
            let (one, next) = rest.split_at(5 + (rest[4] & 0x7f) as usize);
            out.push(one.to_vec());
            rest = next;
        }
        out
    };
    let stock = touches(&ORIGINAL, 1);
    let action = |t: &(u8, Vec<u16>)| (t.0, t.1[4..].to_vec());
    // `home::MENU` 순서로, 원본에서 옮겨 가는 화면. 애니메이션은 코드 96만 보낸다.
    let pages = [4, 16, 17, 0xffff, 18, 19, 20, 21, 22, 23, 29];
    for home in [
        Home::default(),
        Home { columns: 4, order: (0..11).rev().collect(), bar: [true, false, true, false] },
        Home { columns: 2, order: vec![0, 10, 5], bar: [false; 4] },
        Home { columns: 3, order: (0..11).collect(), bar: [false, false, false, true] },
    ] {
        let mut image = ORIGINAL.clone();
        modern::patch(&mut image, &Theme::default(), &home).unwrap();
        let places = home.places();
        let found = touches(&image, 1);
        let bar = home.bar_places();
        assert_eq!(found.len(), home.order.len() + bar.len());
        let at = |t: &(u8, Vec<u16>)| (t.1[0] as u32, t.1[1] as u32, (t.1[2] - t.1[0] + 1) as u32, (t.1[3] - t.1[1] + 1) as u32);
        for (menu, place) in home.order.iter().zip(&places) {
            let touch = found.iter().find(|t| at(t) == *place).unwrap();
            assert_eq!(touch.1[7], pages[*menu]);
            match menu {
                3 => assert_eq!(touch.1[4], 96),
                10 => assert_eq!(action(touch), (0xc0, vec![51, 0xffff, 0xffff, 29])),
                _ => assert!(stock.iter().any(|s| action(s) == action(touch))),
            }
        }
        for (i, place) in &bar {
            let touch = found.iter().find(|t| at(t) == *place).unwrap();
            assert_eq!(touch.1[4], [34, 35, 36, 61728][*i]);
            assert!(stock.iter().any(|s| action(s) == action(touch)));
        }
        for page in [1, 2, 3] {
            let (now, before) = (widgets(&image, page), widgets(&ORIGINAL, page));
            let ours = |w: &&Vec<u8>| w[0] == 3 && u16s(&w[5..])[3] >= 583;
            let shown: Vec<_> = now.iter().filter(ours).map(|w| u16s(&w[5..])[1..4].to_vec()).collect();
            let wanted: Vec<_> = places.iter().zip(583..).map(|(p, icon)| vec![p.0 as u16, p.1 as u16, icon]).collect();
            assert_eq!(shown, wanted, "{page}번 화면");
            // 상단 표시줄과 시계는 순서까지 그대로다. 막대를 다 끄면 홈의 막대 그림만 빠진다.
            let rest: Vec<_> = now.iter().filter(|w| !ours(w)).collect();
            let gone = |w: &&Vec<u8>| w[0] == 3 && (u16s(&w[5..])[3] == 0 || page == 1 && bar.is_empty() && u16s(&w[5..])[3] == 560);
            assert_eq!(rest, before.iter().filter(|w| !gone(w)).collect::<Vec<_>>());
        }
        assert_eq!(touches(&image, 2), touches(&ORIGINAL, 2));
        for (i, (_, _, w, h)) in places.iter().enumerate() {
            for bank in 0..2 {
                let (at, len, pw, ph) = picture(&image, TABLE + (bank * ICONS + 583 + i) * 12).unwrap();
                assert_eq!((pw as u32, ph as u32), (*w, *h));
                assert!(at >= BASE && at + len <= BASE + home::BUDGET && at % 4 == 0);
            }
        }
    }
}

fn list(data: &[u8], row: usize) -> &[u8] {
    &data[u32_at(data, row)..][..u16s(&data[row + 4..row + 6])[0] as usize]
}

#[test]
fn modern_image_changes_only_known_ranges() {
    let before = prepared();
    let mut image = ORIGINAL.clone();
    modern::patch(&mut image, &Theme::default(), &Home::default()).unwrap();
    let mut allowed = vec![(0xA4_4000, 0xAE_0000 - 0xA4_4000)]; // 비어 있던 공간
    for bank in 0..2 {
        allowed.push((TABLE + (bank * ICONS + 569) * 12, 25 * 12)); // 더한 그림의 설명
        for icon in [560] {
            let row = TABLE + (bank * ICONS + icon) * 12;
            assert_eq!(before[row..row + 12], image[row..row + 12]);
            allowed.push((u32_at(&image, row), u32_at(&image, row + 8) & 0xff_ffff));
        }
        // 시계판과 요일.
        for icon in (534..541).chain([550]) {
            let (at, len, ..) = picture(&image, TABLE + (bank * ICONS + icon) * 12).unwrap();
            allowed.push((at, len));
        }
    }
    let clock = list(&image, PAGES + 26 * 12);
    allowed.push((u32_at(&image, PAGES + 26 * 12), clock.len()));
    // 바늘의 길이와 색만 다르다. 초침은 강조색이다.
    let was = list(&before, PAGES + 26 * 12);
    assert!((clock.len(), &clock[..11], &clock[29..]) == (was.len(), &was[..11], &was[29..]));
    assert_eq!(clock[26..28], theme::rgb565(theme::ACCENTS[0]).to_le_bytes());
    // 메뉴 자료는 홈 버튼 칸(11개)을 더하기 전의 표에 맞춰져 있어, 표의 뒤쪽은 그만큼 밀린다.
    let moved = |at: usize| if (TABLE..TABLE + ICONS * 24).contains(&at) { 11 * 12 } else { 0 };
    allowed.extend(modern::menus().unwrap().iter().map(|(at, _, body)| (*at, body.len() + moved(*at))));
    allowed.sort();
    let mut at = 0;
    for (start, len) in allowed {
        if start > at {
            assert!(image[at..start] == before[at..start], "{at:#x}..{start:#x}");
        }
        at = at.max(start + len);
    }
    assert!(image[at..] == before[at..]);
}

/// 그림 표의 한 줄이 실제로 쓰는 구간과 크기. 비었거나 쓰레기 값인 줄은 None.
fn picture(data: &[u8], row: usize) -> Option<(usize, usize, u16, u16)> {
    let (at, size, wh) = (u32_at(data, row), u32_at(data, row + 8), u16s(&data[row + 4..row + 8]));
    let (w, h, kind, size) = (wh[0], wh[1], size >> 24, size & 0xff_ffff);
    let len = if kind == 3 { size } else { w as usize * h as usize * 2 };
    (w <= 320 && h <= 480 && kind <= 3 && size > 0).then_some((at, len, w, h))
}

/// (종류, 내용 위치, 길이)
fn records(data: &[u8], at: usize, len: usize, head: usize) -> Vec<(u16, usize, usize)> {
    let (mut p, mut out) = (at, vec![]);
    while p < at + len {
        let size = (data[p + head - 1] & 0x7f) as usize;
        out.push((u16s(&data[p..p + 2])[0], p + head, size));
        p += head + size;
    }
    out
}

#[test]
fn modern_menus_keep_behaviour_and_other_pictures() {
    let original = prepared();
    let mut image = ORIGINAL.clone();
    modern::patch(&mut image, &Theme::default(), &Home::default()).unwrap();
    let (icons, backgrounds) = (TABLE, u32_at(&image, 0x20));
    assert!(image[..PAGES] == original[..PAGES]);

    // 29번(바로가기)을 뺀 모든 화면: 터치와 요소 구성은 그대로, 그림의 위치만 바뀐다.
    let mut renamed = vec![];
    for page in 0..29 {
        let row = PAGES + page * 12;
        assert_eq!(image[row..row + 12], original[row..row + 12]);
        let (touch, len) = (u32_at(&image, row + 6), u16s(&image[row + 10..row + 12])[0] as usize);
        assert!(image[touch..touch + len] == original[touch..touch + len], "{page}번 화면의 터치");
        let (display, len) = (u32_at(&image, row), u16s(&image[row + 4..row + 6])[0] as usize);
        for (kind, at, size) in records(&original, display, len, 5) {
            assert_eq!(image[at - 5..at + 2], original[at - 5..at + 2]);
            if kind == 8 && page == 26 {
                continue; // 시계의 바늘은 `modern_image_changes_only_known_ranges`가 확인한다.
            }
            if kind != 3 {
                assert!(image[at + 6..at + size] == original[at + 6..at + size]);
                assert!(kind == 5 || image[at..at + size] == original[at..at + size]);
                continue;
            }
            let (old, new) = (u16s(&original[at..at + size]), u16s(&image[at..at + size]));
            assert_eq!(old[4..], new[4..]);
            if old[3] != new[3] {
                renamed.push((page, old[3], new[3]));
            }
            for bank in 0..2 {
                let last = if new[4] == 0xffff { new[3] } else { new[4] };
                for icon in new[3]..=last {
                    let Some((_, _, w, h)) = picture(&image, icons + (bank * ICONS + icon as usize) * 12) else { continue };
                    assert!(new[1] + w <= 320 && new[2] + h <= 480, "{page}번 화면의 {icon}번 그림이 밖으로 나감");
                }
            }
        }
    }
    assert_eq!(renamed, [(8, 66, 88)]); // 운영체제 화면이 제 이름을 갖는다.

    // 새 그림끼리, 또 그대로 둔 그림과 겹치지 않는다. 안 바뀐 그림은 내용도 그대로다.
    let rows = (0..ICONS * 2).map(|i| icons + i * 12).chain((0..30).map(|i| backgrounds + i * 12));
    let popup = [6, 7, 27].map(|i| backgrounds + i * 12); // 알림 창 배경은 제자리에서 바꾼다.
    let mut spans = vec![];
    for row in rows {
        let Some((at, len, ..)) = picture(&image, row) else { continue };
        // 534번(영어 일요일)은 새 그림이 우연히 원래 자리에 같은 크기로 들어간다.
        // 요일과 시계판은 제자리에서 색을 바꾼다.
        let in_place = (534..541).chain([550, 560]).any(|i| row == icons + i * 12 || row == icons + (ICONS + i) * 12);
        if image[row..row + 12] == original[row..row + 12] && !in_place && !popup.contains(&row) {
            assert!(image[at..at + len] == original[at..at + len], "{row:#x}");
        }
        if u32_at(&image, row + 8) >> 24 == 3 {
            // LT 압축: 머리말의 크기가 표와 같고, 풀면 정확히 화면 크기가 된다.
            let head = &image[at..at + len];
            assert_eq!((&head[..2], u32_at(head, 8).next_multiple_of(2)), (&b"LT"[..], len)); // 표에는 짝수로 올려 적는다.
            let (mut data_at, mut pixels) = (12 + head[6] as usize * 516, 0);
            for block in 0..head[6] as usize {
                let info = u32_at(head, 12 + block * 516);
                let body = &head[data_at..data_at + (info & 0xff_ffff)];
                pixels += if info >> 24 == 0 { body.len() } else { body.chunks_exact(2).map(|r| r[0] as usize + 1).sum() };
                data_at += body.len();
            }
            assert_eq!((data_at.next_multiple_of(2), pixels), (len, u16s(&head[2..6]).iter().map(|v| *v as usize).product()));
        }
        spans.push((at, at + len));
    }
    spans.sort();
    spans.dedup();
    let overlaps = |spans: &[(usize, usize)]| spans.windows(2).filter(|w| w[0].1 > w[1].0).count();
    assert_eq!(overlaps(&spans), 0);

    // 한 번 적용한 화면이나 다른 화면에는 적용하지 않는다.
    assert!(modern::patch(&mut image, &Theme::default(), &Home::default()).is_err());
}

#[test]
fn modern_page_is_well_formed() {
    let mut image = ORIGINAL.clone();
    modern::patch(&mut image, &Theme::default(), &Home::default()).unwrap();
    let before_tiles = image.clone();
    let tiles: Vec<_> = (0..12).map(|i| {
        let row = Row { name: format!("버튼 {i}"), ..Default::default() };
        modern::tile(&Theme::default(), &row, &Source::Empty).unwrap()
    }).collect();
    let mut pictures = tiles.clone();
    let choice = |i| if i % 3 == 0 { Source::Image(l99::glyphs::draw(0xE774, [85, 221, 136], 44).unwrap()) } else { Source::Empty };
    let home = home::buttons(&Theme::default(), &Home::default(), &(0..11).map(choice).collect::<Vec<_>>()).unwrap();
    pictures.extend(home.clone());
    modern::install(&mut image[BASE..BASE + CAPACITY], &Home::default(), &pictures).unwrap();
    // 홈 화면이 가리키는 그림이 고른 그림이고, 모두 그림 자리 안에 있다.
    for (row, im) in home.iter().enumerate().flat_map(|(i, im)| [(583 + i, im), (ICONS + 583 + i, im)]) {
        let (at, len, w, h) = picture(&image, TABLE + row * 12).unwrap();
        assert_eq!((w as u32, h as u32), im.dimensions());
        assert!(at >= BASE && at + len <= BASE + CAPACITY && at % 4 == 0);
        let shown = pixels::decode(&image[at..], w as u32, h as u32);
        assert!(shown.pixels().zip(im.pixels()).all(|(a, b)| a.0.iter().zip(b.0).all(|(x, y)| x.abs_diff(y) <= 8)));
    }
    // 그림만 바꾸면 그림 자리 밖은 같아야 한다.
    assert!(image[..BASE] == before_tiles[..BASE] && image[BASE + CAPACITY..] == before_tiles[BASE + CAPACITY..]);

    let page = PAGES + 29 * 12;
    let display = list(&image, page);
    let touch = list(&image, page + 6);
    let mut cards = vec![];
    let mut at = 0;
    while at < display.len() {
        let len = (display[at + 4] & 0x7f) as usize;
        if display[at] == 3 {
            let v = u16s(&display[at + 5..at + 5 + len]);
            if v[3] >= 570 {
                let row = TABLE + v[3] as usize * 12;
                let size = u16s(&image[row + 4..row + 8]);
                let (addr, bytes) = (u32_at(&image, row), u32_at(&image, row + 8));
                if v[3] == 570 {
                    assert_eq!((bytes >> 24, u32_at(&image, addr + 8)), (3, bytes & 0xff_ffff)); // 압축한 배경
                } else {
                    assert_eq!(bytes, (size[0] as usize * size[1] as usize * 2) | 2 << 24);
                }
                assert!((addr == 0xA44000 || addr >= BASE && addr + (bytes & 0xff_ffff) <= BASE + CAPACITY) && addr % 4 == 0);
                assert!(v[1] + size[0] <= 320 && v[2] + size[1] <= 480);
                cards.push((v[1], v[2], size[0], size[1], addr));
            }
        }
        at += 5 + len;
    }
    assert_eq!((at, cards.len()), (display.len(), 13));
    assert_eq!(cards[0].4, 0xA44000, "배경을 먼저 그린다");
    let buttons: Vec<_> = touch.chunks_exact(19).map(|b| u16s(&b[3..])).collect();
    assert_eq!((touch.len(), buttons.len()), (247, 13));
    assert_eq!((buttons[0][4], buttons[0][7]), (55, 1));
    for (i, (button, card)) in buttons[1..].iter().zip(&cards[1..]).enumerate() {
        assert_eq!(button[..4], [card.0, card.1, card.0 + card.2 - 1, card.1 + card.3 - 1]);
        // 그림 주소가 가리키는 실제 픽셀이 그 버튼의 타일이어야 한다.
        let shown = pixels::decode(&image[card.4..], card.2 as u32, card.3 as u32);
        assert!(shown.pixels().zip(tiles[i].pixels()).all(|(a, b)| a.0.iter().zip(b.0).all(|(x, y)| x.abs_diff(y) <= 8)));
    }
    assert_eq!(buttons[1..].iter().map(|b| b[4]).collect::<Vec<_>>(), [63, 59, 60, 61, 56, 57, 58, 52, 53, 54, 49, 64]);
}

#[test]
fn renders_real_shell_icons() {
    l99::launch::init_com();
    let row = Row { name: "탐색기".into(), target: r"%SystemRoot%\explorer.exe".into(), icon: String::new() };
    assert!(matches!(icons::source(&root(), &Theme::default(), &row).unwrap(), Source::Image(_)));
    assert_eq!(icons::render(&root(), &Theme::default(), &row).unwrap().dimensions(), (92, 90));
}

#[test]
fn firmware_package_is_complete_and_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let temp = dir.path();
    for file in [layout::STOCK, "vendor/HFD_ISP_TOOL_V1.31.exe", "vendor/Flash.ini", "vendor/platforms/qwindows.dll"] {
        fs::create_dir_all(temp.join(file).parent().unwrap()).unwrap();
        fs::copy(root().join(file), temp.join(file)).unwrap();
    }
    l99::launch::init_com();
    let mut rows = Settings::default().rows;
    let samples = [("탐색기", r"%SystemRoot%\explorer.exe"), ("메모장", r"%SystemRoot%\System32\notepad.exe"), ("유튜브", "https://www.youtube.com"),
        ("내 문서", r"%USERPROFILE%\Documents"), ("Visual Studio Code", r"%SystemRoot%\System32\cmd.exe"), ("아주 긴 버튼 이름 예시", r"%SystemRoot%")];
    for (row, (name, target)) in rows.iter_mut().zip(samples) {
        (row.name, row.target) = (name.into(), target.into());
    }
    let mut settings = Settings::default();
    settings.rows = rows;
    settings.home[1] = l99::glyphs::id(0xE945, Some([68, 221, 221]));
    settings.home[10] = l99::glyphs::id(0xE99A, None);
    settings.theme = Theme { accent: theme::ACCENTS[5], card: theme::CARDS[2], background: theme::BACKGROUNDS[2], pixel: false };
    let tiles = icons::pictures(temp, &settings).unwrap();
    let exe = updater::prepare(temp, &settings, &tiles).unwrap();
    assert!(exe.exists() && temp.join("update-package/platforms/qwindows.dll").exists());
    let image = fs::read(temp.join("update-package/UartTFT-II_Flash.bin")).unwrap();
    assert_eq!(image.len(), ORIGINAL.len());
    if let Ok(path) = std::env::var("L99_DUMP") {
        fs::write(path, &image).unwrap();
    }
    // 실행 펌웨어가 섞인 폴더는 거부한다.
    fs::write(temp.join("update-package/hfd_code_v2.3.bin"), b"x").unwrap();
    assert!(updater::prepare(temp, &settings, &tiles).is_err());
}

/// 제조사 애니메이션을 풀어 다시 만들면 바이트까지 같아야 한다.
#[test]
fn vendor_animation_and_image_round_trip() {
    let data = &ORIGINAL[Slot::Gif.base() as usize..];
    let count = data[13] as usize;
    let delay = u16s(&data[16..18])[0];
    let frames: Vec<Frame> = (0..count).map(|i| {
        let frame = &data[u32_at(data, i * 20)..];
        let size = u32_at(frame, 12) & 0xff_ffff;
        let content = &frame[528..528 + size];
        let pixels = if frame[15] == 0 { content.to_vec() } else {
            content.chunks_exact(2).flat_map(|r| std::iter::repeat_n(r[1], r[0] as usize + 1)).collect()
        };
        Frame { palette: u16s(&frame[16..528]).try_into().unwrap(), pixels }
    }).collect();
    let blob = Media::Gif { frames, delay }.blob();
    assert_eq!((count, delay, blob.len()), (171, 50, 26_005_628));
    assert!(blob == data[..blob.len()]);

    let photo = &ORIGINAL[Slot::Photo.base() as usize..][..11 + 320 * 480 * 2];
    assert!(Media::Image(u16s(&photo[11..])).blob() == photo);
}

/// 테마는 색만 바꾼다. 그림의 자리·크기·투명도와 화면 구성은 기본 테마와 같아야 한다.
#[test]
fn themes_only_change_colors() {
    let mut plain = ORIGINAL.clone();
    modern::patch(&mut plain, &Theme::default(), &Home::default()).unwrap();
    let table = TABLE;
    for (accent, card, background) in [(5, 2, 0), (0, 0, 2), (8, 6, 6)] {
        let chosen = Theme { accent: theme::ACCENTS[accent], card: theme::CARDS[card], background: theme::BACKGROUNDS[background], pixel: false };
        let mut image = ORIGINAL.clone();
        modern::patch(&mut image, &chosen, &Home::default()).unwrap();
        assert!(image[BASE + CAPACITY..] == plain[BASE + CAPACITY..]);
        // 바로가기 배경(570)은 새로 압축하므로 길이가 달라질 수 있다.
        for row in (0..ICONS * 2).filter(|r| r % ICONS != 570) {
            let at = table + row * 12;
            assert!(image[at..at + 12] == plain[at..at + 12], "그림 {row}");
            let Some((at, len, ..)) = picture(&plain, at) else { continue };
            if plain[table + row * 12 + 11] == 2 && at < BASE {
                let alpha = |d: &[u8]| d[at..at + len].iter().skip(1).step_by(2).map(|b| b >> 4).collect::<Vec<_>>();
                assert!(alpha(&image) == alpha(&plain), "그림 {row}의 투명도");
            }
        }
        let backgrounds = u32_at(&plain, 0x20);
        for page in 0..30 {
            let row = backgrounds + page * 12;
            if background != 0 && modern::PLAIN_PAGES.contains(&page) {
                let (at, kind) = (u32_at(&image, row), u32_at(&image, row + 8));
                assert_eq!((&image[at..at + 2], kind >> 24, u32_at(&image, at + 8)), (&b"LT"[..], 3, kind & 0xff_ffff));
                assert_eq!(u16s(&image[at + 2..at + 6]), [320, 480]);
            } else {
                assert!(image[row..row + 12] == plain[row..row + 12], "배경 {page}");
            }
        }
    }
}

/// 도트 테마도 같은 자리에 들어가고, 아래 막대의 그림만 다르다.
#[test]
fn pixel_theme_fits_the_same_places() {
    let [plain, dots] = [false, true].map(|pixel| {
        let mut image = ORIGINAL.clone();
        modern::patch(&mut image, &Theme { pixel, ..Theme::dots() }, &Home::default()).unwrap();
        image
    });
    let (at, len, ..) = picture(&plain, TABLE + 560 * 12).unwrap();
    assert!(plain[at..at + len] != dots[at..at + len]);
    let other = picture(&plain, TABLE + (ICONS + 560) * 12).unwrap().0;
    for (i, (a, b)) in plain.iter().zip(&dots).enumerate().filter(|(_, (a, b))| a != b) {
        assert!((at..at + len).contains(&i) || (other..other + len).contains(&i), "{i:#x} {a} {b}");
    }
}

/// 새 음악 화면에 글자 칸과 막대가 더해지고, 그 밖의 그림과 화면은 그대로다.
#[test]
fn music_screen_is_added() {
    let mut before = ORIGINAL.clone();
    modern::patch(&mut before, &Theme::default(), &Home::default()).unwrap();
    let mut image = before.clone();
    player::install(&mut image, &Theme::default()).unwrap();
    let (pages, backs, table, total) = (u32_at(&image, 8), u32_at(&image, 0x20), u32_at(&image, 0x30), u32_at(&image, 0x34));
    let home = u32_at(&before, PAGES + 12 + 6);
    let touches = list(&before, PAGES + 12 + 6).len();
    for range in [0..8, 0x10..0x20, 0x28..0x30, 0x38..home, home + touches..table, 0xB8_0000..GLYPHS.start, GLYPHS.end..image.len()] {
        assert!(image[range.clone()] == before[range.clone()], "{range:x?}");
    }
    assert!([GLYPHS.start, GLYPHS.end].iter().all(|at| at.is_multiple_of(0x2_0000)));
    for bank in 0..2 {
        let (from, to) = (TABLE + bank * ICONS * 12, table + bank * total * 12);
        assert!(image[to..to + ICONS * 12] == before[from..from + ICONS * 12]);
        for icon in ICONS..total {
            let (at, len, ..) = picture(&image, to + icon * 12).unwrap();
            assert!(GLYPHS.contains(&at) && at + len <= GLYPHS.end || at > table && at + len <= pages, "{icon}");
        }
    }
    // 목록이 한 줄씩 길어지고 앞의 줄은 그대로다. 홈의 음악 버튼만 새 화면을 연다.
    assert_eq!((u32_at(&image, 12), u32_at(&image, 0x24), player::PAGE), (31, 31, 30));
    assert!(image[pages..pages + 360] == before[PAGES..PAGES + 360]);
    let old = u32_at(&before, 0x20);
    assert!(image[backs..backs + 360] == before[old..old + 360] && image[backs + 360..backs + 372] == before[old + 18 * 12..old + 19 * 12]);
    let changed: Vec<_> = list(&before, PAGES + 18).chunks_exact(19).zip(list(&image, pages + 18).chunks_exact(19)).filter(|(a, b)| a != b).collect();
    assert_eq!(changed.len(), 1);
    assert_eq!((&changed[0].0[..17], &changed[0].0[17..], &changed[0].1[17..]), (&changed[0].1[..17], &[18, 0][..], &[30, 0][..]));

    // 원래 요소 뒤에 칸과 막대가 붙고, 재생·소리 버튼을 가리지 않는다. 누르는 자리는 원래 화면과 같다.
    let (stock, new) = (list(&before, PAGES + 18 * 12), list(&image, pages + 360));
    assert!(new.starts_with(stock) && new.len() <= 3072);
    assert!(list(&image, pages + 366) == list(&before, PAGES + 18 * 12 + 6));
    let cells: Vec<_> = new[stock.len()..].chunks_exact(19).map(|e| u16s(&e[5..])).collect();
    assert_eq!(cells.len(), title::CELLS + player::LEVELS);
    for c in &cells {
        let size = |icon: u16| { let (.., w, h) = picture(&image, table + icon as usize * 12).unwrap(); (w, h) };
        let (w, h) = size(c[3]);
        assert!((c[3]..=c[3] + c[6]).all(|icon| size(icon) == (w, h)), "바꿔 그리는 그림은 크기가 같다");
        assert!(c[1] + w <= 320 && c[2] + h <= 480, "{c:?}");
        assert!(c[2] >= 72 && c[2] + h <= 124 || c[2] >= 266 && c[2] + h <= 302 || c[2] >= 308, "{c:?}");
    }
    if let Ok(path) = std::env::var("L99_TITLE") {
        let mut whole = image::RgbaImage::new(960, 480);
        for (n, (accent, background)) in [(0, 0), (3, 4), (5, 2)].into_iter().enumerate() {
            let theme = Theme { accent: theme::ACCENTS[accent], card: theme::CARDS[0], background: theme::BACKGROUNDS[background], pixel: false };
            let mut image = before.clone();
            player::install(&mut image, &theme).unwrap();
            let mut im = theme.image("music").unwrap();
            let mut values = vec![];
            for line in [["밤편지", "아이유", ""], ["아주 길어서 한 줄에는 다", "들어가지 않는 노래 제목", "가수 이름 (Feat. Someone)"], ["Through the Night", "愛してる 뷁 홇 0123", ""]][n] {
                let width: usize = line.chars().map(|c| title::code(c).1).sum();
                let start = values.len();
                values.resize(start + (title::ROW - width) / 2, 0);
                for c in line.chars() {
                    let (code, size) = title::code(c);
                    values.extend((0..size as u16).map(|half| if code > 0 { code + half } else { 0 }));
                }
                values.resize(start + title::ROW, 0);
            }
            values.extend(player::heights(&[5, 12, 40, 62, 90, 100, 82, 60, 30, 24, 44, 20, 12, 8, 25, 10, 0]));
            for (c, value) in cells.iter().zip(values) {
                let row = table + (c[3] + value) as usize * 12;
                let (at, len, w, h) = picture(&image, row).unwrap();
                pixels::over(&mut im, &pixels::decode(&image[at..at + len], w as u32, h as u32), c[1] as u32, c[2] as u32);
            }
            pixels::over(&mut whole, &im, n as u32 * 320, 0);
        }
        whole.save(path).unwrap();
    }
}

/// 압축한 배경을 규격대로 푼다.
fn background(data: &[u8], row: usize) -> Option<image::RgbaImage> {
    let (at, w, h) = (u32_at(data, row), u16s(&data[row + 4..row + 8])[0], u16s(&data[row + 4..row + 8])[1]);
    let rgb = |c: u16| image::Rgba([((c >> 11) as u32 * 255 / 31) as u8, ((c >> 5 & 63) as u32 * 255 / 63) as u8, ((c & 31) as u32 * 255 / 31) as u8, 255]);
    let colors: Vec<u16> = match data[row + 11] {
        0 | 1 => u16s(&data[at..at + w as usize * h as usize * 2]),
        3 => {
            let palette = u16s(&data[at + 16..at + 528]);
            assert!(data[at..].starts_with(b"LT") && u32_at(data, at + 8) == u32_at(data, row + 8) & 0xff_ffff);
            data[at + 528..at + u32_at(data, at + 8)].chunks_exact(2).flat_map(|r| std::iter::repeat_n(palette[r[1] as usize], r[0] as usize + 1)).collect()
        }
        _ => return None,
    };
    assert_eq!(colors.len(), w as usize * h as usize);
    Some(image::RgbaImage::from_fn(w as u32, h as u32, |x, y| rgb(colors[(y * w as u32 + x) as usize])))
}

/// 도트 테마의 안쪽 화면은 새 자리와 정해진 표만 쓰고, 누르는 일은 그대로다.
/// `L99_SCENES`에 파일 이름을 주면 키보드에 들어갈 내용을 화면마다 그려 저장한다. `L99_SCENE_ROOT`는 이미지가 있는 폴더다.
#[test]
fn pixel_scenes_replace_every_inner_screen() {
    let from = std::env::var("L99_SCENE_ROOT").map_or_else(|_| root(), PathBuf::from);
    let theme = Theme::dots();
    let mut before = ORIGINAL.clone();
    modern::patch(&mut before, &theme, &Home::default()).unwrap();
    player::install(&mut before, &theme).unwrap();
    let mut image = before.clone();
    scene::install(&mut image, &from, &theme, &Home::default()).unwrap();
    let (pages, backs, table, total) = (u32_at(&image, 8), u32_at(&image, 0x20), u32_at(&image, 0x30), u32_at(&image, 0x34));
    assert!(image[..0x100] == before[..0x100]);
    assert!(image[layout::OURS..scene::PLACE.start] == before[layout::OURS..scene::PLACE.start] && image[scene::PLACE.end..] == before[scene::PLACE.end..]);
    assert!(scene::install(&mut image.clone(), &from, &theme, &Home::default()).is_err(), "두 번 넣지 않는다");

    let mut sheet = image::RgbaImage::from_pixel(328 * 8, 488 * 3, image::Rgba([90, 90, 90, 255]));
    for (n, page) in [4, 5, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 30, 19, 21, 22, 23, 6, 7, 27, 2, 26].into_iter().enumerate() {
        let row = pages + page * 12;
        let mut screen = background(&image, backs + page * 12).unwrap_or_else(|| image::RgbaImage::from_pixel(320, 480, image::Rgba([60, 120, 160, 255])));
        let mut draw = |icon: usize, x: u32, y: u32, fresh: bool| {
            let (at, len, w, h) = picture(&image, table + (total + icon) * 12).unwrap();
            assert!(x + w as u32 <= screen.width() && y + h as u32 <= screen.height(), "{page} {icon}");
            assert!(!fresh || scene::PLACE.contains(&at), "{page}번 화면의 {icon}번 그림을 바꾸지 않았다");
            let row = table + (total + icon) * 12;
            // 시계판만 투명도가 없는 형식이다.
            assert_eq!(image[row + 11], if icon == 550 { 0 } else { 2 });
            let art = if icon == 550 { background(&image, row).unwrap() } else { pixels::decode(&image[at..at + len], w as u32, h as u32) };
            pixels::over(&mut screen, &art, x, y);
        };
        let mut rest = list(&image, row);
        while !rest.is_empty() {
            let (one, next) = rest.split_at(5 + (rest[4] & 0x7f) as usize);
            let v = u16s(&one[5..one.len() - (one.len() - 5) % 2]);
            // 상태 표시줄의 작은 그림과 노래 제목의 글자 칸은 도트 테마에서도 그대로다.
            if one[0] == 3 && v[3] < 600 && v[3] > 21 {
                draw(v[3] as usize, v[1] as u32, v[2] as u32, ![310, 312, 313].contains(&v[3]) && v[3] < 569);
            } else if one[0] == 3 && v[3] as usize >= total - 3 * 19 {
                draw(v[3] as usize + 12, v[1] as u32, v[2] as u32, false);
            }
            // 날짜: 숫자와 요일의 그림이 이어진 구간. 계산 결과: 판의 안쪽. 시계: 판의 그림과 바늘 세 개.
            if one[0] == 6 && page == 26 {
                assert_eq!(v[2..4], [520, 540]);
                draw(if one[13] == 7 { 536 } else { 522 }, v[0] as u32, v[1] as u32, true);
            } else if one[0] == 1 && page == 22 {
                assert_eq!(v[2..6], [26, 88, 292, 132]);
            } else if one[0] == 8 && page == 26 {
                draw(v[2] as usize, v[0] as u32, v[1] as u32, true);
                for hand in one[11..29].chunks_exact(6) {
                    assert!(hand[0] < 100 && hand[2] <= 8 && hand[3] == hand[4] && hand[5] == 0);
                }
            }
            rest = next;
        }
        let (mut rest, mut old) = (list(&image, row + 6), list(&before, row + 6));
        assert_eq!(rest.len(), old.len());
        while !rest.is_empty() {
            let size = 3 + (rest[2] & 0x7f) as usize;
            let (one, was) = (&rest[..size], &old[..size]);
            if size == 19 {
                let v = u16s(&one[3..]);
                assert!(one[11..] == was[11..] && one[..3] == was[..3]);
                assert!(one[3..11] == was[3..11] || page == 30 && [208, 209].contains(&v[5]));
                if v[5] < 600 {
                    draw(v[5] as usize, v[0] as u32, v[1] as u32, true);
                }
            } else {
                let changed = one.iter().zip(was).filter(|(a, b)| a != b).count();
                assert!(changed == 0 || page == 17 && one[0] == 4 && changed == 1);
                let v = u16s(&one[3..11]);
                if one[0] == 4 {
                    draw(v[2] as usize, v[0] as u32, v[1] as u32, true);
                }
            }
            (rest, old) = (&rest[size..], &old[size..]);
        }
        pixels::over(&mut sheet, &screen, n as u32 % 8 * 328, n as u32 / 8 * 488);
    }
    let last = (scene::PLACE).rev().find(|at| image[*at] != 0).unwrap();
    println!("안쪽 화면 그림 {:.1} MB", (last - scene::PLACE.start) as f64 / (1 << 20) as f64);
    if let Ok(path) = std::env::var("L99_SCENES") {
        sheet.save(path).unwrap();
    }
}

/// 미리보기는 키보드에 들어가는 그림으로 그린다.
#[test]
fn pixel_previews_are_drawn() {
    let from = std::env::var("L99_SCENE_ROOT").map_or_else(|_| root(), PathBuf::from);
    let mut sheet = image::RgbaImage::new(328 * 7, 480);
    for (n, name) in ["settings", "lighting", "calculator", "music", "live", "panel", "clock"].into_iter().enumerate() {
        let im = scene::preview(&from, &Theme::dots(), name).unwrap();
        assert_eq!(im.dimensions(), (320, 480));
        assert!(im.pixels().all(|p| p[3] == 255));
        pixels::over(&mut sheet, &im, n as u32 * 328, 0);
    }
    if let Ok(path) = std::env::var("L99_PREVIEWS") {
        for (n, (a, c, b)) in [(0, 0, 0), (3, 5, 5), (5, 3, 3), (7, 4, 4)].into_iter().enumerate() {
            let theme = Theme { accent: theme::ACCENTS[a], card: theme::CARDS[c], background: theme::BACKGROUNDS[b], pixel: false };
            pixels::over(&mut sheet, &l99::clock::preview(&theme).unwrap(), n as u32 * 328, 0);
        }
        sheet.save(path).unwrap();
    }
}

/// 켤 때 나오는 화면을 바꾸면 그 애니메이션이 가리키는 그림만 바뀐다.
#[test]
fn startup_screen_swaps_only_its_pictures() {
    let mut image = ORIGINAL.clone();
    boot::install(&mut image, &root(), Boot::Stock).unwrap();
    assert!(image == *ORIGINAL);
    boot::install(&mut image, &root(), Boot::Mascot).unwrap();
    let (first, stamp) = (u32_at(&ORIGINAL, u32_at(&ORIGINAL, 0x28)), layout::OURS - 12);
    let rows = first..first + 76 * 16;
    for range in [0..rows.start, rows.end..stamp, stamp + 4..boot::PLACE.start, boot::PLACE.end..image.len()] {
        assert!(image[range.clone()] == ORIGINAL[range.clone()], "{range:x?}");
    }
    // 원본의 그림과 같은 형식이고, 모두 새 자리 안에 있다.
    for row in rows.step_by(16) {
        let head = |data: &[u8]| { let at = u32_at(data, row); (data[at..at + 8].to_vec(), data[row + 4..row + 12].to_vec(), data[row + 15], u32_at(data, at + 8) == u32_at(data, row + 12) & 0xff_ffff) };
        assert_eq!(head(&image), head(&ORIGINAL));
        let (at, len) = (u32_at(&image, row), u32_at(&image, row + 12) & 0xff_ffff);
        assert!(boot::PLACE.contains(&at) && at + len <= boot::PLACE.end);
    }
    // 편집기는 원래 로고도 원본 파일에서 읽어 보여 준다.
    let logo = boot::media(&root(), Boot::Stock).unwrap();
    let bright = |i: usize| logo.preview(i).pixels().filter(|p| p[0] > 100).count();
    assert_eq!((logo.frames(), bright(0)), (76, 0));
    assert!((500..20_000).contains(&bright(75)), "{}", bright(75));
    // 도트 테마와 함께 써도 자리가 겹치지 않는다.
    let mut settings = Settings::default();
    (settings.boot, settings.theme) = (Boot::Mascot, Theme::dots());
    let both = layout::compose(&root(), &settings, &icons::pictures(&root(), &settings).unwrap()).unwrap();
    assert!(both[boot::PLACE] == image[boot::PLACE] && both[first..first + 76 * 16] == image[first..first + 76 * 16]);
}
