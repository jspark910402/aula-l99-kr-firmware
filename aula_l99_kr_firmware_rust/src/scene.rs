//! 도트 테마의 안쪽 화면: 어두운 풀밭 위의 제목, 캐릭터, 게임 메뉴 같은 판.
//!
//! 움직이지 않는 글자는 배경에 함께 그리고, 값에 따라 바뀌는 그림만 따로 넣는다. 누르는 자리와 하는 일은
//! 그대로다. 펌웨어가 흰색으로 쓰는 숫자와 글자가 놓이는 곳은 남색 판으로 받친다.
use crate::{clock::{self, Hand}, home::{self, Home, Place}, layout::{OURS, crc, u16_at, u32_at}, media, modern, pixel::{self, CREAM, FAINT, INK, fill, fit, frame, notched, stamp}, pixels::over, player, text, theme::{Color, Theme, rgb565}};
use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage, imageops::{self, FilterType}};
use std::{ops::Range, path::Path};

/// 원본에서 비어 있는 자리. 글자 그림의 바로 뒤이고, `isp`가 따로 확인한다.
pub const PLACE: Range<usize> = player::GLYPHS.end..player::GLYPHS.end + 0x80_0000;
/// 넣은 그림의 CRC. 화면 구성과 함께 확인되므로 그림이 바뀐 것도 드러난다.
const STAMP_AT: usize = OURS - 8;

const GREEN: Color = [85, 187, 85];
const EMPTY: Color = [204, 204, 187];
const RULE: Color = [221, 221, 204];

/// 설정 목록의 이름. 같은 이름의 이미지가 줄의 그림이 된다.
pub const SETTINGS: [&str; 9] = ["연결 방식", "운영체제", "폴링레이트", "디바운스 시간", "날짜 및 시간", "집중 타이머", "소리 및 터치", "언어 선택", "기기 정보"];
const EFFECTS: [&str; 20] = [
    "물결", "되돌림", "퍼지기", "흐름", "반응", "이중 반응", "겹파동", "잔물결", "왕복", "상시 켜짐", "별빛", "날아가기",
    "눌러 켜짐", "눌러 꺼짐", "흰색 질주", "깜빡임", "색 순환", "색 파동", "다색 흐름", "조명 끄기",
];
/// 조명 색의 그림 번호, 가운데 자리, 색. 색이 없으면 무지개다.
const LIGHTS: [(usize, (u32, u32), Option<Color>); 9] = [
    (179, (79, 286), None), (181, (135, 286), Some([238, 51, 51])), (183, (192, 286), Some([255, 136, 17])), (185, (250, 286), Some([255, 221, 51])),
    (187, (50, 336), Some([68, 204, 85])), (195, (107, 336), Some([51, 204, 238])), (189, (162, 336), Some([51, 85, 238])),
    (191, (220, 336), Some([170, 68, 238])), (193, (279, 336), Some([255; 3])),
];
const KEYS: [&str; 17] = ["Num", "/", "*", "-", "7", "8", "9", "+", "4", "5", "6", "1", "2", "3", "0", ".", "Enter"];
const CALC: [&str; 18] = ["C", "÷", "×", "←", "7", "8", "9", "+", "4", "5", "6", "-", "1", "2", "3", "0", ".", "="];

const ARROW: [&str; 9] = ["#", "##", "###", "####", "#####", "####", "###", "##", "#"];
const BACK: [&str; 7] = ["...#", "..#", ".#", "#", ".#", "..#", "...#"];
const PREVIOUS: [&str; 7] = ["...#...#", "..##..##", ".###.###", "########", ".###.###", "..##..##", "...#...#"];
const PLAY: [&str; 9] = ["#.....##.##", "##....##.##", "###...##.##", "####..##.##", "#####.##.##", "####..##.##", "###...##.##", "##....##.##", "#.....##.##"];
const ERASE: [&str; 7] = ["..########", ".##.####.#", "####.##.##", "#####..###", "####.##.##", ".##.####.#", "..########"];
const SUN: [&str; 9] = ["....#", ".#..#..#", "...###", "..#####", "#########", "..#####", "...###", ".#..#..#", "....#"];
const CABLE: [&str; 7] = ["...#", "..###", "...#.#", ".#.#.#", ".#.###", ".###", "...#"];

/// 시계 화면의 날짜에 쓰는 숫자와 빗금.
const DIGITS: [[&str; 7]; 11] = [
    [".###", "#...#", "#...#", "#...#", "#...#", "#...#", ".###"], ["..#", ".##", "..#", "..#", "..#", "..#", ".###"],
    [".###", "#...#", "....#", "...#", "..#", ".#", "#####"], [".###", "#...#", "....#", "..##", "....#", "#...#", ".###"],
    ["...#", "..##", ".#.#", "#..#", "#####", "...#", "...#"], ["#####", "#", "####", "....#", "....#", "#...#", ".###"],
    [".###", "#", "#", "####", "#...#", "#...#", ".###"], ["#####", "....#", "...#", "...#", "..#", "..#", "..#"],
    [".###", "#...#", "#...#", ".###", "#...#", "#...#", ".###"], [".###", "#...#", "#...#", ".####", "....#", "....#", ".###"],
    ["....#", "...#", "...#", "..#", ".#", ".#", "#"],
];
const WEEK: [&str; 7] = ["일요일", "월요일", "화요일", "수요일", "목요일", "금요일", "토요일"];
/// 시계의 남색 시침과 분침, 빨간 초침. 색의 두 바이트가 같다.
const HANDS: [Hand; 3] = [Hand(50, 8, 8, 0x0808), Hand(72, 8, 4, 0x0808), Hand(84, 12, 2, 0xe0e0)];
/// 계산 결과의 자리(왼쪽, 위, 오른쪽, 아래). 판의 테두리 안에 20자가 들어간다.
const RESULT: [u16; 4] = [26, 88, 292, 132];

/// 화면 하나에 넣을 것.
pub struct Scene {
    page: usize,
    pub back: RgbaImage,
    /// 그림 번호와 새 그림.
    icons: Vec<(usize, RgbaImage)>,
    /// 원래 자리에서 옮길 그림과 새 자리(화면 구성에 적힌 순서).
    moves: Vec<(usize, Vec<(u32, u32)>)>,
    /// 누르는 자리까지 함께 옮길 그림.
    touches: Vec<(usize, Place)>,
    /// 배경에 그리지 않아 남겨 둘 고정 그림.
    keep: &'static [usize],
    /// 미리보기에 놓을 그림.
    shown: Vec<(usize, u32, u32)>,
}

struct Art<'a> { root: &'a Path, theme: &'a Theme, meadow: RgbaImage }

fn say(im: &mut RgbaImage, words: &str, (x, middle): (u32, u32), size: i32, align: u32, color: Color) -> Result<()> {
    const H: u32 = 22;
    let mut ink = RgbaImage::from_pixel(320, H, Rgba([0, 0, 0, 255]));
    text::draw_dots_in(&mut ink, words, (0, 0, 320, H), [255; 3], &[size])?;
    let inked = |x: &u32| (0..H).any(|y| ink[(*x, y)][0] > 0);
    let (Some(from), Some(to)) = ((0..320).find(inked), (0..320).rfind(inked)) else { return Ok(()) };
    let left = x.saturating_sub((to + 1 - from) * align / 2);
    for (px, py, _) in ink.enumerate_pixels().filter(|(.., p)| p[0] > 0) {
        let (tx, ty) = (left + px - from, (middle + py).wrapping_sub(H / 2));
        if tx < im.width() && ty < im.height() {
            im.put_pixel(tx, ty, Rgba([color[0], color[1], color[2], 255]));
        }
    }
    Ok(())
}
/// `say`의 정렬: 왼쪽, 가운데.
const LEFT: u32 = 0;
const MIDDLE: u32 = 1;

/// 도트 글자를 두 배로 키워 가운데에 쓴다.
fn say_big(im: &mut RgbaImage, words: &str, (x, y): (u32, u32), color: Color) -> Result<()> {
    let mut small = RgbaImage::new(40, 22);
    say(&mut small, words, (20, 11), 16, MIDDLE, color)?;
    let seen: Vec<u32> = small.enumerate_pixels().filter(|(.., p)| p[3] > 0).map(|p| p.1).collect();
    let (top, bottom) = (seen.iter().min().copied().unwrap_or(0), seen.iter().max().copied().unwrap_or(21));
    let cut = imageops::crop_imm(&small, 0, top, 40, bottom + 1 - top).to_image();
    let big = imageops::resize(&cut, 80, cut.height() * 2, FilterType::Nearest);
    for (px, py, p) in big.enumerate_pixels().filter(|(.., p)| p[3] > 0) {
        let (tx, ty) = ((x + px).wrapping_sub(40), (y + py).wrapping_sub(big.height() / 2));
        if tx < im.width() && ty < im.height() {
            im.put_pixel(tx, ty, *p);
        }
    }
    Ok(())
}

/// 얇은 테두리의 판.
fn plate(im: &mut RgbaImage, (x, y, w, h): Place, face: Color, edge: Color) {
    notched(im, (x, y, w, h), 2, edge);
    notched(im, (x + 2, y + 2, w - 4, h - 4), 2, face);
}

fn center(im: &mut RgbaImage, rows: &[&str], (x, y): (u32, u32), size: u32, color: Color) {
    let wide = rows.iter().map(|r| r.len()).max().unwrap_or(0) as u32;
    stamp(im, rows, (x - wide * size / 2, y - rows.len() as u32 * size / 2), size, color);
}

fn reversed(rows: &[&str]) -> Vec<String> {
    let wide = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    rows.iter().map(|r| format!("{r:.<wide$}").chars().rev().collect()).collect()
}

impl Art<'_> {
    fn accent(&self) -> Color { self.theme.accent }
    fn navy(&self) -> Color { self.theme.card }
    fn cream(&self, im: &mut RgbaImage, place: Place) { frame(im, place, CREAM, INK, INK) }
    /// 펌웨어가 쓰는 흰 글자를 받치는 판. 전에 깔던 배경색과 같다.
    fn dark(&self, im: &mut RgbaImage, place: Place) { frame(im, place, self.theme.background, INK, FAINT) }

    /// 어두운 풀밭, 위 표시줄, 돌아가기, 제목, 캐릭터. `foot`은 캐릭터가 서는 높이이고, 머리는 배터리 표시 아래까지 올라간다.
    fn canvas(&self, back: &str, title: &str, who: &str, foot: u32) -> Result<RgbaImage> {
        let mut im = self.meadow.clone();
        fill(&mut im, (0, 0, 320, 36), self.theme.background);
        fill(&mut im, (0, 36, 320, 2), self.accent());
        stamp(&mut im, &BACK, (14, 53), 2, CREAM);
        say(&mut im, back, (28, 60), 16, LEFT, CREAM)?;
        say(&mut im, title, (160, 60), 16, MIDDLE, self.accent())?;
        let figure = fit(&pixel::figure(self.root, who)?, (60, foot - 30), 2);
        over(&mut im, &figure, 310 - figure.width(), foot - figure.height());
        Ok(im)
    }

    /// 고르는 표시. 바탕이 어두우면 테두리를 밝게 한다.
    fn mark(&self, im: &mut RgbaImage, (x, y): (u32, u32), size: u32, on: bool, dark: bool) {
        plate(im, (x, y, size, size), if on { self.accent() } else if dark { self.navy() } else { CREAM }, if dark { FAINT } else { INK });
        if on {
            let hole = size / 3 / 2 * 2 + size % 2;
            fill(im, (x + (size - hole) / 2, y + (size - hole) / 2, hole, hole), INK);
        }
    }
    fn marked(&self, size: u32, dark: bool) -> RgbaImage {
        let mut im = RgbaImage::new(size, size);
        self.mark(&mut im, (0, 0), size, true, dark);
        im
    }

    fn tag(&self, (w, h): (u32, u32), words: &str, on: bool) -> Result<RgbaImage> {
        let mut im = RgbaImage::new(w, h);
        plate(&mut im, (0, 0, w, h), if on { self.accent() } else { CREAM }, INK);
        text::draw_dots_in(&mut im, words, (3, 2, w - 6, h - 4), INK, &[if h > 24 && w > 80 { 16 } else { 12 }])?;
        Ok(im)
    }

    fn key(&self, (w, h): (u32, u32), words: &str, pressed: bool) -> Result<RgbaImage> {
        let mut im = RgbaImage::new(w, h);
        let number = words == "." || words.bytes().all(|b| b.is_ascii_digit());
        let main = matches!(words, "Enter" | "=");
        let (face, line, ink) = match (main != pressed, number) {
            (true, _) => (self.accent(), INK, INK),
            (_, true) => (CREAM, INK, INK),
            _ if main => (CREAM, INK, INK),
            _ => (self.navy(), CREAM, CREAM),
        };
        frame(&mut im, (0, 0, w, h), face, INK, line);
        let (x, y) = (w / 2, h / 2);
        let dot = |im: &mut RgbaImage, dx: i32, dy: i32, w: u32, h: u32| fill(im, ((x as i32 + dx) as u32, (y as i32 + dy) as u32, w, h), ink);
        match words {
            "-" => dot(&mut im, -9, -1, 18, 3),
            "+" => { dot(&mut im, -9, -1, 19, 3); dot(&mut im, -1, -9, 3, 19); }
            "÷" => { dot(&mut im, -9, -1, 19, 3); dot(&mut im, -2, -9, 4, 4); dot(&mut im, -2, 6, 4, 4); }
            "=" => { dot(&mut im, -9, -5, 19, 3); dot(&mut im, -9, 3, 19, 3); }
            "×" => (-4..=4).for_each(|k| { dot(&mut im, 2 * k - 1, 2 * k - 1, 3, 3); dot(&mut im, 2 * k - 1, -2 * k - 1, 3, 3); }),
            "*" => {
                for k in -4..=4 { dot(&mut im, 2 * k - 1, -1, 2, 2); dot(&mut im, -1, 2 * k - 1, 2, 2); }
                for k in -3..=3 { dot(&mut im, 2 * k - 1, 2 * k - 1, 2, 2); dot(&mut im, 2 * k - 1, -2 * k - 1, 2, 2); }
            }
            "." => dot(&mut im, -2, 4, 5, 5),
            "←" => center(&mut im, &ERASE, (x, y), 3, ink),
            _ if words.len() == 1 => say_big(&mut im, words, (x, y), ink)?,
            _ => say(&mut im, words, (x, y), 16, MIDDLE, ink)?,
        }
        Ok(im)
    }

    /// 체력 막대처럼 칸으로 나눈 막대. 펌웨어가 값만큼만 잘라 보여 준다.
    fn meter(&self, w: u32, h: u32, color: Color) -> RgbaImage {
        let mut im = RgbaImage::from_pixel(w, h, Rgba([CREAM[0], CREAM[1], CREAM[2], 255]));
        (0..w / 14).for_each(|i| fill(&mut im, (i * 14, 0, 12, h), color));
        im
    }

    fn scene(&self, page: usize, back: RgbaImage) -> Scene {
        Scene { page, back, icons: vec![], moves: vec![], touches: vec![], keep: &[], shown: vec![] }
    }

    fn settings(&self) -> Result<Scene> {
        let mut im = self.canvas("홈", "설정", "설정", 80)?;
        self.cream(&mut im, (12, 80, 296, 388));
        for (i, name) in SETTINGS.iter().enumerate() {
            let y = 82 + (i as u32 * 422) / 10 + 20;
            if i > 0 {
                fill(&mut im, (24, y - 22, 272, 2), RULE);
            }
            match pixel::own(self.root, name)? {
                Some(ball) => {
                    let ball = fit(&ball, (34, 34), 2);
                    over(&mut im, &ball, 40 - ball.width() / 2, y - ball.height() / 2);
                }
                None => plate(&mut im, (30, y - 10, 20, 20), [self.accent(), [102, 187, 238], GREEN][i % 3], INK),
            }
            say(&mut im, name, (66, y), 16, LEFT, INK)?;
            stamp(&mut im, &ARROW, (282, y - 4), 1, INK);
        }
        Ok(self.scene(4, im))
    }

    fn connection(&self) -> Result<Scene> {
        const ROWS: [u32; 5] = [110, 175, 240, 306, 371];
        let badge = |name: &str, on: bool| -> Result<RgbaImage> {
            let mut im = RgbaImage::new(34, 26);
            plate(&mut im, (0, 0, 34, 26), if on { self.accent() } else { EMPTY }, INK);
            if name.is_empty() { center(&mut im, &CABLE, (17, 13), 2, INK) } else { say(&mut im, name, (17, 13), 12, MIDDLE, INK)? }
            Ok(im)
        };
        let mut im = self.canvas("설정", "연결 방식", "설정", 80)?;
        let mut icons = vec![(70, self.marked(22, true))];
        let (mut moves, mut shown) = (vec![(70, ROWS.iter().rev().map(|y| (264, y - 11)).collect())], vec![(70, 264, ROWS[0] - 11)]);
        for ((y, icon), name) in ROWS.into_iter().zip([68, 72, 74, 76, 78]).zip(["", "2.4G", "BT1", "BT2", "BT3"]) {
            frame(&mut im, (14, y - 26, 292, 52), self.navy(), INK, CREAM);
            self.mark(&mut im, (264, y - 11), 22, false, true);
            over(&mut im, &badge(name, false)?, 26, y - 13);
            icons.push((icon, badge(name, true)?));
            moves.push((icon, vec![(26, y - 13)]));
            if name.is_empty() { shown.push((icon, 26, y - 13)) } else { shown.push((86, 72, y - 11)) }
        }
        say(&mut im, "USB", (72, ROWS[0]), 16, LEFT, CREAM)?;
        for on in [false, true] {
            icons.push((86 + on as usize, self.tag((52, 22), "페어링", on)?));
        }
        for (icon, name, color) in [(80, "연결 안 됨", [170, 170, 204]), (81, "페어링 중", self.accent()), (82, "연결 중", [119, 221, 255]), (83, "연결됨", [119, 238, 136])] {
            let mut state = RgbaImage::new(62, 15);
            say(&mut state, name, (31, 7), 12, MIDDLE, color)?;
            icons.push((icon, state));
        }
        Ok(Scene { icons, moves, shown, ..self.scene(5, im) })
    }

    /// 하나를 고르는 목록.
    fn choice(&self, page: usize, title: &str, first: usize, names: &[&str]) -> Result<Scene> {
        let icons = (0..names.len()).map(|chosen| {
            let mut im = RgbaImage::new(292, 52 * names.len() as u32);
            let (w, h) = im.dimensions();
            self.cream(&mut im, (0, 0, w, h));
            for (i, name) in names.iter().enumerate() {
                let y = 26 + 52 * i as u32;
                if i > 0 {
                    fill(&mut im, (12, y - 27, 268, 2), RULE);
                }
                if i == chosen {
                    stamp(&mut im, &ARROW, (18, y - 9), 2, INK);
                }
                say(&mut im, name, (38, y), 16, LEFT, INK)?;
                self.mark(&mut im, (250, y - 11), 22, i == chosen, false);
            }
            Ok((first + chosen, im))
        }).collect::<Result<_>>()?;
        Ok(Scene { icons, shown: vec![(first, 14, 94)], ..self.scene(page, self.canvas("설정", title, "설정", 88)?) })
    }

    fn date(&self) -> Result<Scene> {
        // 날짜와 시간을 고르는 바퀴는 펌웨어가 그린다.
        let mut im = self.canvas("설정", "날짜 및 시간", "설정", 72)?;
        self.dark(&mut im, (3, 72, 314, 120));
        self.dark(&mut im, (3, 266, 314, 124));
        say(&mut im, "시간", (12, 252), 16, LEFT, CREAM)?;
        Ok(self.scene(11, im))
    }

    fn timer(&self) -> Result<Scene> {
        let mut im = self.canvas("설정", "집중 타이머", "알람", 84)?;
        let mut shown = vec![];
        for ((top, tall, title, first), times) in [(84, 187, "집중 시간", 139), (301, 119, "휴식 시간", 356)].into_iter()
            .zip([&[25, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120][..], &[5, 10, 15, 20, 25, 30]]) {
            self.cream(&mut im, (14, top, 292, tall));
            say(&mut im, title, (30, top + 23), 16, LEFT, INK)?;
            fill(&mut im, (24, top + 40, 272, 2), RULE);
            for (i, minutes) in times.iter().enumerate() {
                let (x, y) = (31 + 94 * (i as u32 % 3), first + [0, 33, 65, 97][i / 3]);
                self.mark(&mut im, (x, y), 17, false, false);
                say(&mut im, &format!("{minutes}:00"), (x + 22, y + 8), 16, LEFT, INK)?;
            }
            shown.push((100, 31, first));
        }
        Ok(Scene { icons: vec![(100, self.marked(17, false))], shown, ..self.scene(12, im) })
    }

    fn sound(&self) -> Result<Scene> {
        let mut im = self.canvas("설정", "소리 및 터치", "설정", 84)?;
        for (y, h) in [(84, 53), (145, 53), (282, 106)] {
            self.cream(&mut im, (14, y, 292, h));
        }
        say(&mut im, "타이머 소리", (30, 110), 16, LEFT, INK)?;
        say(&mut im, "터치음", (30, 171), 16, LEFT, INK)?;
        say(&mut im, "타건음", (18, 266), 16, LEFT, CREAM)?;
        for ((x, y), name) in [(37, 304), (140, 304), (243, 304), (37, 348)].into_iter().zip(["A", "B", "C", "사용 안 함"]) {
            self.mark(&mut im, (x, y), 17, false, false);
            say(&mut im, name, (x + 24, y + 8), 16, LEFT, INK)?;
        }
        let switch = |on: bool| {
            let mut im = RgbaImage::new(39, 23);
            plate(&mut im, (0, 0, 39, 23), if on { GREEN } else { EMPTY }, INK);
            plate(&mut im, (if on { 18 } else { 2 }, 2, 19, 19), [255; 3], INK);
            im
        };
        Ok(Scene { icons: vec![(198, switch(false)), (199, switch(true))], shown: vec![(199, 250, 99), (198, 250, 160), (100, 37, 304)], ..self.scene(13, im) })
    }

    fn about(&self) -> Result<Scene> {
        let mut im = self.canvas("설정", "기기 정보", "설정", 84)?;
        self.dark(&mut im, (14, 84, 292, 104));
        fill(&mut im, (24, 135, 272, 2), self.navy());
        say(&mut im, "모델", (30, 108), 16, LEFT, CREAM)?;
        say(&mut im, "버전", (30, 158), 16, LEFT, CREAM)?;
        Ok(self.scene(15, im))
    }

    fn display(&self, old: Option<&RgbaImage>) -> Result<Scene> {
        let mut im = self.canvas("홈", "화면 꾸미기", "화면", 80)?;
        for (y, h, title) in [(103, 46, "애니메이션"), (179, 91, "배경"), (301, 74, "화면 보호기"), (405, 48, "밝기")] {
            self.cream(&mut im, (14, y, 292, h));
            say(&mut im, title, (18, y - 11), 16, LEFT, CREAM)?;
        }
        for (x, y, name) in [
            (38, 116, "GIF"), (212, 116, "시계"), (38, 193, ""), (125, 193, ""), (212, 193, ""), (38, 235, "기본"), (125, 235, "내 사진"),
            (38, 312, "GIF"), (212, 312, "시계"), (38, 345, "화면 끄기"), (212, 345, "안 함"),
        ] {
            self.mark(&mut im, (x, y), 20, false, false);
            say(&mut im, name, (x + 27, y + 10), 16, LEFT, INK)?;
        }
        for x in [67, 154, 241] {
            plate(&mut im, (x - 2, 186, 34, 34), self.navy(), INK);
            if let Some(old) = old {
                over(&mut im, &imageops::crop_imm(old, x + 2, 190, 26, 26).to_image(), x + 2, 190);
            }
        }
        center(&mut im, &SUN, (44, 429), 1, INK);
        center(&mut im, &SUN, (273, 429), 2, INK);
        over(&mut im, &self.meter(183, 13, EMPTY), 65, 423);
        // 바탕의 칸과 겹치게 막대의 높이를 맞춘다. 막대의 자리는 원래대로다.
        let mut bar = RgbaImage::new(183, 17);
        over(&mut bar, &self.meter(183, 13, GREEN), 0, 3);
        Ok(Scene { icons: vec![(112, self.marked(20, false)), (113, bar)], shown: vec![(112, 38, 116), (112, 38, 193), (112, 38, 312), (113, 65, 420)], ..self.scene(16, im) })
    }

    fn lights(&self) -> Result<Scene> {
        let mut im = self.canvas("홈", "조명", "조명", 82)?;
        say(&mut im, "조명 효과", (12, 90), 12, LEFT, CREAM)?;
        say(&mut im, "조명 색상", (12, 258), 12, LEFT, CREAM)?;
        let (mut icons, mut moves, mut shown) = (vec![], vec![], vec![]);
        let mut pair = |icon: usize, at: (u32, u32), on: bool, two: [RgbaImage; 2]| {
            shown.push((icon + on as usize, at.0, at.1));
            moves.push((icon, vec![at]));
            icons.extend(two.into_iter().enumerate().map(|(i, im)| (icon + i, im)));
        };
        for (i, name) in EFFECTS.iter().enumerate() {
            let at = (8 + 77 * (i as u32 % 4), 101 + 30 * (i as u32 / 4));
            pair(139 + 2 * i, at, i == 0, [self.tag((73, 26), name, false)?, self.tag((73, 26), name, true)?]);
        }
        for (icon, (x, y), color) in LIGHTS {
            pair(icon, (x - 17, y - 17), icon == 179, [false, true].map(|on| {
                let mut im = RgbaImage::new(34, 38);
                notched(&mut im, (0, 0, 34, 34), 4, INK);
                let edge = if on { self.accent() } else { INK };
                notched(&mut im, (2, 2, 30, 30), 4, edge);
                let mut face = RgbaImage::new(24, 24);
                notched(&mut face, (0, 0, 24, 24), 2, color.unwrap_or(INK));
                if color.is_none() {
                    for (x, y, p) in face.enumerate_pixels_mut().filter(|(.., p)| p[3] > 0) {
                        let angle = ((y / 2) as f32 - 5.5).atan2((x / 2) as f32 - 5.5) / std::f32::consts::TAU + 0.5;
                        let part = |shift: f32| (255.0 * (((angle + shift).fract() * 6.0 - 3.0).abs() - 1.0).clamp(0.15, 1.0)) as u8;
                        *p = Rgba([part(0.0), part(2.0 / 3.0), part(1.0 / 3.0), 255]);
                    }
                }
                fill(&mut face, (4, 4, 4, 4), [255; 3]);
                over(&mut im, &face, 5, 5);
                if on {
                    fill(&mut im, (7, 35, 20, 3), self.accent());
                }
                im
            }));
        }
        for (icon, y, name) in [(123, 390, "밝기"), (125, 419, "속도")] {
            pair(icon, (12, y - 12), false, [self.tag((66, 24), name, false)?, self.tag((66, 24), name, true)?]);
            plate(&mut im, (90, y - 12, 218, 24), CREAM, INK);
            fill(&mut im, (102, y - 1, 10, 2), INK);
            fill(&mut im, (282, y - 1, 10, 2), INK);
            fill(&mut im, (286, y - 5, 2, 10), INK);
            over(&mut im, &self.meter(141, 11, EMPTY), 126, y - 5);
        }
        for (icon, x, w, on, name) in [(127, 12, 66, false, "방향"), (135, 90, 104, true, "왼쪽"), (137, 204, 104, false, "오른쪽")] {
            pair(icon, (x, 437), on, [self.tag((w, 27), name, false)?, self.tag((w, 27), name, true)?]);
        }
        icons.push((197, self.meter(141, 11, GREEN)));
        shown.extend([(197, 126, 385), (197, 126, 414)]);
        Ok(Scene { icons, moves, shown, ..self.scene(17, im) })
    }

    fn music(&self) -> Result<Scene> {
        // 제목의 글자는 흰색이라 남색 판에 놓는다.
        let mut im = self.canvas("홈", "음악", "음악", 71)?;
        for (y, h) in [(71, 52), (274, 29), (306, 173)] {
            plate(&mut im, (1, y, 318, h), self.navy(), self.accent());
        }
        for (i, x) in [39, 126, 213].into_iter().enumerate() {
            frame(&mut im, (x, 207, 69, 58), self.navy(), INK, self.accent());
            pixel::speaker(&mut im, i, (x + 34, 236));
        }
        let button = |(w, h): (u32, u32), face: Color, rows: &[&str], size: u32| {
            let mut im = RgbaImage::new(w, h);
            plate(&mut im, (0, 0, w, h), face, INK);
            center(&mut im, rows, (w / 2, h / 2), size, INK);
            im
        };
        let next = reversed(&PREVIOUS);
        let next: Vec<&str> = next.iter().map(String::as_str).collect();
        let icons = vec![
            (208, button((50, 44), CREAM, &PREVIOUS, 3)), (209, button((50, 44), CREAM, &next, 3)),
            (210, button((66, 56), self.accent(), &PLAY, 3)), (211, button((66, 56), self.accent(), &PLAY, 3)),
        ];
        Ok(Scene {
            icons, moves: vec![(210, vec![(127, 134)])], touches: vec![(208, (36, 140, 50, 44)), (209, (234, 140, 50, 44))],
            shown: vec![(208, 36, 140), (210, 127, 134), (209, 234, 140)], ..self.scene(player::PAGE, im)
        })
    }

    fn live(&self) -> Result<Scene> {
        // 숫자와 눈금은 펌웨어가 그리므로 판과 배경만 바꾼다.
        let mut im = self.canvas("홈", "실시간 정보", "실시간", 82)?;
        let old = self.theme.image("live")?;
        for (x, y, w, h) in [(26, 82, 267, 128), (93, 217, 130, 72), (26, 296, 131, 108), (163, 296, 130, 108)] {
            frame(&mut im, (x - 4, y, w + 8, h), self.navy(), INK, FAINT);
            for py in y + 8..y + h - 8 {
                for px in x + 5..x + w - 5 {
                    im.put_pixel(px, py, old[(px, py)]);
                }
            }
        }
        Ok(Scene { keep: &[310, 312, 313], ..self.scene(19, im) })
    }

    fn numpad(&self) -> Result<Scene> {
        let mut scene = self.scene(21, self.canvas("홈", "숫자패드", "숫자패드", 100)?);
        let places = [(13, 115), (89, 115), (165, 115), (243, 115), (13, 190), (89, 190), (165, 190), (243, 190), (13, 263), (89, 263), (165, 263), (13, 337), (89, 337), (165, 337), (13, 407), (165, 407), (243, 337)];
        for (i, (name, (x, y))) in KEYS.iter().zip(places).enumerate() {
            let size = match *name { "+" | "Enter" => (67, 138), "0" => (138, 67), _ => (67, 67) };
            for pressed in [false, true] {
                scene.icons.push((319 + 2 * i + pressed as usize, self.key(size, name, pressed)?));
            }
            scene.shown.push((319 + 2 * i, x, y));
        }
        Ok(scene)
    }

    fn calculator(&self) -> Result<Scene> {
        let mut im = self.canvas("홈", "계산기", "계산기", 80)?;
        self.dark(&mut im, (12, 80, 296, 58));
        let mut scene = self.scene(CALCULATOR, im);
        for (i, name) in CALC.iter().enumerate() {
            let (column, line) = match i { 0..15 => (i % 4 - (i >= 15) as usize, i / 4), 15 => (0, 4), 16 => (2, 4), _ => (3, 3) };
            let size = match *name { "0" => (129, 62), "=" => (62, 129), _ => ([62, 62, 63, 62][column], 62) };
            for pressed in [false, true] {
                scene.icons.push((400 + 2 * i + pressed as usize, self.key(size, name, pressed)?));
            }
            scene.shown.push((400 + 2 * i, [19, 94, 169, 245][column], [141, 210, 279, 348, 418][line]));
        }
        Ok(scene)
    }

    /// 시계 화면. 날짜와 바늘은 펌웨어가 그린다.
    fn clock(&self) -> Result<Scene> {
        let mut im = self.meadow.clone();
        self.cream(&mut im, (66, 32, 188, 88));
        let figure = fit(&pixel::figure(self.root, pixel::ALARM)?, (120, 84), 3);
        pixel::grass(&mut im, (160, 456), (figure.width() / 2 + 8, 10));
        over(&mut im, &figure, 160 - figure.width() / 2, 462 - figure.height());

        // 판의 둘레와 화면의 배경이 이어지게 색을 먼저 줄인다.
        let im = media::reduce(&im);
        let (w, h) = clock::SIZE;
        let (cx, cy) = (w as i32 / 2, h as i32 / 2);
        let mut dial = imageops::crop_imm(&im, clock::AT.0, clock::AT.1, w, h).to_image();
        // 점 하나가 2픽셀이다.
        for y in (0..h).step_by(2) {
            for x in (0..w).step_by(2) {
                let color = match ((x as i32 + 1 - cx) as f32).hypot((y as i32 + 1 - cy) as f32) {
                    far if far > 108.0 => continue,
                    far if far > 104.0 || (99.0..101.5).contains(&far) => INK,
                    _ => CREAM,
                };
                fill(&mut dial, (x, y, 2, 2), color);
            }
        }
        let spot = |hour: u32, far: f32| {
            let (sin, cos) = (hour as f32 * std::f32::consts::TAU / 12.0).sin_cos();
            ((cx as f32 + far * sin).round() as u32, (cy as f32 - far * cos).round() as u32)
        };
        for hour in (1..12).filter(|hour| hour % 3 > 0) {
            for far in [84.0, 88.0, 92.0] {
                let (x, y) = spot(hour, far);
                fill(&mut dial, (x / 2 * 2 - 2, y / 2 * 2 - 2, 4, 4), INK);
            }
        }
        for (hour, name) in [(3, "3"), (6, "6"), (9, "9")] {
            say_big(&mut dial, name, spot(hour, 82.0), INK)?;
        }
        let (x, y) = spot(12, 82.0);
        match pixel::own(self.root, pixel::BALL)? {
            Some(ball) => {
                let ball = fit(&ball, (30, 30), 2);
                over(&mut dial, &ball, x - ball.width() / 2, y - ball.height() / 2);
            }
            None => say_big(&mut dial, "12", (x, y), INK)?,
        }
        let mut icons = vec![(clock::ICON, dial)];
        for i in 0..14 {
            let mut one = RgbaImage::new(13, 19);
            stamp(&mut one, &DIGITS[i.min(10)], (1, 2), 2, INK);
            icons.push((520 + i, one));
        }
        for (i, name) in WEEK.iter().enumerate() {
            let mut one = RgbaImage::new(100, 20);
            say(&mut one, name, (54, 10), 16, MIDDLE, INK)?;
            icons.push((clock::WEEK + i, one));
        }
        // 미리보기에는 2026/12/23 수요일을 적는다.
        let mut shown = vec![(clock::ICON, clock::AT.0, clock::AT.1), (clock::WEEK + 3, clock::DAY.0, clock::DAY.1)];
        shown.extend([2, 0, 2, 6, 10, 1, 2, 10, 2, 3].into_iter().zip(0..).map(|(digit, i)| (520 + digit, clock::DATE.0 + 13 * i, clock::DATE.1)));
        Ok(Scene { icons, shown, ..self.scene(clock::PAGE, im) })
    }

    fn touchpad(&self) -> Result<Scene> {
        let mut im = self.canvas("홈", "터치패드", "터치패드", 92)?;
        // 둥근 판: 점 하나가 4픽셀이다.
        for y in 0..51 {
            for x in 0..51 {
                let far = (x as f32 - 25.0).hypot(y as f32 - 25.0);
                let color = match far {
                    f if f > 25.3 => continue,
                    f if f > 24.0 || (16.5..17.5).contains(&f) => INK,
                    f if f > 17.0 => CREAM,
                    _ => self.navy(),
                };
                fill(&mut im, (58 + 4 * x, 104 + 4 * y, 4, 4), color);
            }
        }
        let big = fit(&pixel::figure(self.root, "터치패드")?, (92, 84), 3);
        over(&mut im, &big, 160 - big.width() / 2, 206 - big.height() / 2);
        for (x, name) in [(8, "L"), (164, "R")] {
            self.cream(&mut im, (x, 336, 148, 136));
            say_big(&mut im, name, (x + 74, 404), INK)?;
        }
        Ok(self.scene(23, im))
    }

    fn deck(&self) -> Result<Scene> {
        Ok(self.scene(DECK, self.canvas("홈", "바로가기", "바로가기", 80)?))
    }

    /// 알림 창. 배경이 창 크기다.
    fn notice(&self, page: usize, size: (u32, u32), icon: usize, area: (u32, u32), lines: &[(u32, &str, i32)], line: Option<u32>) -> Result<Scene> {
        let [r, g, b] = self.theme.background;
        let mut back = RgbaImage::from_pixel(size.0, size.1, Rgba([r, g, b, 255]));
        self.cream(&mut back, (0, 0, size.0, size.1));
        if let Some(y) = line {
            fill(&mut back, (10, y, size.0 - 20, 2), RULE);
        }
        let mut im = RgbaImage::new(area.0, area.1);
        for (y, words, size) in lines {
            say(&mut im, words, (area.0 / 2, *y), *size, MIDDLE, INK)?;
        }
        Ok(Scene { icons: vec![(icon, im)], keep: &[84, 85, 554], ..self.scene(page, back) })
    }

    /// 홈의 타이머 막대와 알람 버튼.
    fn bars(&self, home: &Home) -> Result<Vec<(usize, RgbaImage)>> {
        let mut timer = RgbaImage::new(287, 67);
        frame(&mut timer, (0, 0, 287, 67), self.navy(), INK, self.accent());
        let figure = fit(&pixel::figure(self.root, "알람")?, (60, 48), 2);
        over(&mut timer, &figure, 100 - figure.width() / 2, 33 - figure.height() / 2);
        let alarm = pixel::own(self.root, pixel::ALARM)?;
        Ok(vec![(560, home::bar(self.theme, home, alarm.as_ref())?), (561, timer.clone()), (562, timer)])
    }
}

const DECK: usize = 29;
const CALCULATOR: usize = 22;

/// 배경으로 쓰는 풀밭. 이미지가 없으면 키보드에 넣은 배경, 그것도 없으면 하늘과 풀밭을 그린다.
fn meadow(root: &Path) -> Result<RgbaImage> {
    let mut im = match pixel::backdrop(root)? {
        Some(im) => im,
        None => RgbaImage::from_fn(320, 480, |x, y| {
            let (x, y) = (x / 2, y / 2);
            let step = (y + (x + y) % 2 * 3) / 24;
            let [r, g, b] = if y < 100 { [102 + step * 17, 187 + step * 9, 238] } else { [85u32.saturating_sub(step * 3), 187 - step * 7, 68] }.map(|v| v.min(255) as u8);
            Rgba([r, g, b, 255])
        }),
    };
    const NIGHT: [u32; 3] = [20, 30, 70];
    im.pixels_mut().for_each(|p| (0..3).for_each(|c| p[c] = ((p[c] as u32 * 42 + NIGHT[c] * 58) / 100) as u8));
    Ok(im)
}

fn scenes(art: &Art, old: Option<&RgbaImage>) -> Result<Vec<Scene>> {
    Ok(vec![
        art.settings()?, art.connection()?, art.choice(8, "운영체제", 89, &["Windows", "Mac"])?,
        art.choice(9, "폴링레이트", 92, &["높음", "보통", "낮음"])?, art.choice(10, "디바운스 시간", 92, &["높음", "보통", "낮음"])?,
        art.date()?, art.timer()?, art.sound()?, art.choice(14, "언어 선택", 102, &["영어", "한국어"])?, art.about()?,
        art.display(old)?, art.lights()?, art.music()?, art.live()?, art.numpad()?, art.calculator()?, art.touchpad()?, art.clock()?, art.deck()?,
        art.notice(6, (280, 133), 85, (253, 124), &[(22, "연결 실패", 16), (50, "기기 전원과 연결 거리를 확인하세요", 12), (98, "확인", 16)], Some(78))?,
        art.notice(7, (280, 163), 84, (166, 85), &[(12, "연결 성공", 16), (72, "확인", 16)], Some(112))?,
        art.notice(27, (276, 60), 554, (170, 20), &[(10, "색상 변경 불가", 16)], None)?,
    ])
}

/// 편집기 미리보기. 숫자와 상태처럼 키보드가 채우는 것은 비어 있다.
pub fn preview(root: &Path, theme: &Theme, name: &str) -> Result<RgbaImage> {
    let art = Art { root, theme, meadow: meadow(root)? };
    let scene = match name {
        "settings" => art.settings(),
        "lighting" => art.lights(),
        "calculator" => art.calculator(),
        "music" => art.music(),
        "live" => art.live(),
        "clock" => art.clock(),
        _ => art.deck(),
    }?;
    let mut im = scene.compose();
    if name == "music" {
        player::draw_bars(theme, &mut im, &[22, 35, 58, 70, 52, 34, 45, 66, 82, 60, 40, 30, 48, 60, 36, 20, 10]);
    }
    if name == "clock" {
        clock::draw_hands(&mut im, HANDS);
    }
    Ok(im)
}

impl Scene {
    fn compose(&self) -> RgbaImage {
        let mut im = self.back.clone();
        for (icon, x, y) in &self.shown {
            if let Some((_, picture)) = self.icons.iter().find(|i| i.0 == *icon) {
                over(&mut im, picture, *x, *y);
            }
        }
        im
    }
}

const MISMATCH: &str = "도트 테마를 넣을 수 없는 화면 파일입니다.";

fn put(data: &mut [u8], at: usize, body: &[u8]) -> Result<()> {
    data.get_mut(at..at + body.len()).context(MISMATCH)?.copy_from_slice(body);
    Ok(())
}

/// 그림 하나의 줄: 주소, 너비와 높이, 길이와 형식.
fn describe(data: &mut [u8], row: usize, at: usize, (w, h): (u32, u32), len: usize, kind: u32) -> Result<()> {
    let row_words = [at as u32, w | h << 16, len as u32 | kind << 24];
    put(data, row, &row_words.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>())
}

/// 음악 화면까지 넣은 화면 파일의 안쪽 화면을 도트 그림으로 바꾼다.
pub fn install(data: &mut [u8], root: &Path, theme: &Theme, home: &Home) -> Result<()> {
    ensure!(data.get(PLACE).is_some_and(|free| free.iter().all(|b| *b == 0)) && data[STAMP_AT..STAMP_AT + 4] == [0; 4], MISMATCH);
    let (table, icons, backs, pages) = (u32_at(data, 0x30)?, u32_at(data, 0x34)?, u32_at(data, 0x20)?, u32_at(data, 0x08)?);
    let art = Art { root, theme, meadow: meadow(root)? };
    let old = modern::unpack(data, u32_at(data, backs + 16 * 12)?).context(MISMATCH)?;
    let mut end = PLACE.start;
    let mut add = |data: &mut [u8], body: &[u8]| -> Result<usize> {
        let at = end;
        ensure!(at + body.len() <= PLACE.end, "도트 테마의 그림이 너무 큽니다.");
        put(data, at, body)?;
        end = (at + body.len()).next_multiple_of(4);
        Ok(at)
    };
    let mut pictures = art.bars(home)?;
    for scene in scenes(&art, Some(&old))? {
        let size = scene.back.dimensions();
        let row = backs + scene.page * 12;
        if size == (320, 480) {
            let body = modern::pack(&media::reduce(&scene.back))?;
            let at = add(data, &body)?;
            let rows = match scene.page {
                DECK => (0..2).map(|bank| table + (bank * icons + modern::PANEL_ICON) * 12).collect(),
                player::PAGE => vec![row, backs + player::STOCK_PAGE * 12],
                _ => vec![row],
            };
            for row in rows {
                describe(data, row, at, size, body.len(), 3)?;
            }
        } else {
            // 알림 창은 압축하지 않은 그림이라 제자리에서 바꾼다.
            let at = u32_at(data, row)?;
            ensure!(u16_at(data, row + 4)? as u32 == size.0 && u16_at(data, row + 6)? as u32 == size.1 && data[row + 11] == 1, MISMATCH);
            let body: Vec<u8> = scene.back.pixels().flat_map(|p| rgb565([p[0], p[1], p[2]]).to_le_bytes()).collect();
            put(data, at, &body)?;
        }
        if scene.page != DECK {
            rearrange(data, pages + scene.page * 12, &scene)?;
        }
        pictures.extend(scene.icons);
    }
    let mut seen = std::collections::HashSet::new();
    for (icon, im) in pictures {
        if !seen.insert(icon) {
            continue;
        }
        let (body, kind) = if icon == clock::ICON { (clock::encode(&im), 0) } else { (modern::encode(&im), 2) };
        let at = add(data, &body)?;
        for bank in 0..2 {
            describe(data, table + (bank * icons + icon) * 12, at, im.dimensions(), body.len(), kind)?;
        }
    }
    let stamp = crc(&data[PLACE.start..end]);
    put(data, STAMP_AT, &stamp.to_le_bytes())
}

/// 배경에 그린 고정 그림을 구성에서 빼고, 나머지의 자리를 옮긴다. 구성은 짧아지기만 한다.
fn rearrange(data: &mut [u8], row: usize, scene: &Scene) -> Result<()> {
    let (at, len) = (u32_at(data, row)?, u16_at(data, row + 4)? as usize);
    let list = data.get(at..at + len).context(MISMATCH)?.to_vec();
    let mut moved = vec![0; scene.moves.len()];
    let mut out = vec![];
    for element in modern::elements(&list)? {
        let mut element = element.to_vec();
        if element[0] == 3 {
            let (variable, icon, last) = (u16_at(&element, 5)?, u16_at(&element, 11)? as usize, u16_at(&element, 17)?);
            // 값이 바뀌지 않는 변수에 묶인 그림이 고정 그림이다.
            let fixed = last == 0 && (variable == 0x0f || (0x320..=0x340).contains(&variable));
            if fixed && !scene.keep.contains(&icon) {
                continue;
            }
            if let Some(i) = scene.moves.iter().position(|m| m.0 == icon) {
                let (x, y) = *scene.moves[i].1.get(moved[i]).context(MISMATCH)?;
                put(&mut element, 7, &[x as u16, y as u16].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>())?;
                moved[i] += 1;
            }
        }
        if element[0] == 1 && scene.page == CALCULATOR {
            put(&mut element, 9, &RESULT.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>())?;
        }
        if element[0] == 8 && scene.page == clock::PAGE {
            clock::aim(&mut element, HANDS)?;
        }
        out.extend(element);
    }
    ensure!(scene.moves.iter().zip(&moved).all(|(m, n)| m.1.len() == *n), MISMATCH);
    put(data, at, &out)?;
    data[at + out.len()..at + len].fill(0);
    put(data, row + 4, &(out.len() as u16).to_le_bytes())?;

    // 누르는 요소: 종류 2바이트, 길이, 내용.
    let (at, len) = (u32_at(data, row + 6)?, u16_at(data, row + 10)? as usize);
    let (mut next, end) = (at, at + len);
    while next < end {
        let size = (*data.get(next + 2).context(MISMATCH)? & 0x7f) as usize;
        let kind = u16_at(data, next)? & 0x3fff;
        if kind == 4 && matches!(u16_at(data, next + 7)?, 197) {
            // 조명의 막대는 3픽셀 높이였다. 칸이 가운데에 오게 올린다.
            let y = u16_at(data, next + 5)?;
            put(data, next + 5, &(y - 4).to_le_bytes())?;
        }
        if size == 16 && let Some((_, (x, y, w, h))) = scene.touches.iter().find(|t| u16_at(data, next + 13).is_ok_and(|icon| icon as usize == t.0)) {
            let area = [*x, *y, x + w - 1, y + h - 1];
            put(data, next + 3, &area.iter().flat_map(|v| (*v as u16).to_le_bytes()).collect::<Vec<_>>())?;
        }
        next += 3 + size;
    }
    Ok(())
}
