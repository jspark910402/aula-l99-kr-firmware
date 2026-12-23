#![windows_subsystem = "windows"]
//! 편집기 창. 오래 걸리는 일은 작업 스레드에서 하고 결과를 창 메시지로 받는다.
//!
//! 메시지 상자나 컨트롤 호출 중에도 창 프로시저가 다시 불릴 수 있으므로,
//! `RefCell` 대여를 유지한 채 Win32 함수를 부르지 않는다.
mod cropper;
mod picker;
mod recorder;
mod ui;

use anyhow::Result;
use image::{Rgba, RgbaImage};
use l99::{
    backup, boot::{self, Boot}, clock, cut::Cut,
    live, monitor::Load, music, title, weather::{self, SKIES},
    deck::{Deck, Signal}, desktop, glyphs, home::{self, BAR, COLUMNS, Home, MENU}, icons, isp, keep, keyboard, keymap::{self, Bind}, launch::{self, Target}, macros::{self, Macro, PLAYS, Play, Recorder}, media::{self, Fit, Media, Slot}, modern, panel, pixel, press::Catch, scene,
    settings::{self, KEYS, Keys, Row, SLOTS, Settings, app_root},
    text::fill_rounded, theme::{self as palette, Color}, updater, wide,
};
use std::{cell::{Cell, OnceCell, RefCell}, path::{Path, PathBuf}, sync::Arc, time::Instant};
use ui::*;
use windows::Win32::{
    Foundation::*, Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Power::*, Shutdown::*, Threading::{INFINITE, WaitForSingleObject}},
    UI::{Controls::*, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
use windows::core::{BOOL, PCWSTR, w};

const WM_EVENT: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
/// 매크로 녹화 중에 온 키.
const WM_RECORD: u32 = WM_APP + 3;
const TIMER_TILE: usize = 1;
const TIMER_PREVIEW: usize = 100;
const TIMER_SAVE: usize = 101;

const NAME: i32 = 100;
const TARGET: i32 = 101;
const BROWSE: i32 = 102;
const IMAGE: i32 = 103;
const RESET: i32 = 104;
const TEST: i32 = 105;
const AUTOSTART: i32 = 107;
const CONNECT: i32 = 108;
const APPLY: i32 = 110;
const APPLY_ALL: i32 = 111;
const PAGE_DECK: i32 = 120;
const PAGE_SCREEN: i32 = 121;
const PICK: i32 = 122;
const TO_BACKGROUND: i32 = 123;
const TO_PHOTO: i32 = 124;
const TO_GIF: i32 = 125;
const TO_BOOT: i32 = 117;
const FILL: i32 = 126;
const CONTAIN: i32 = 127;
const CROP: i32 = 119;
const RESTORE: i32 = 118;
const TIME: i32 = 128;
const SEND: i32 = 129;
const GLYPH: i32 = 130;
const PAGE_HOME: i32 = 131;
const PAGE_THEME: i32 = 132;
const THEME_RESET: i32 = 133;
const PAGE_LIGHT: i32 = 134;
const PIXEL: i32 = 138;
const PIXEL_FOLDER: i32 = 139;
const PAGE_KEYS: i32 = 135;
const PAGE_LIVE: i32 = 136;
const PAGE_MACRO: i32 = 137;
const VIEW: i32 = 140;
/// 홈 배열: 한 줄의 버튼 수, 아래 막대의 버튼.
const COLUMN: i32 = 150;
const BAR_BUTTON: i32 = 155;
const HIDE: i32 = 160;
const LAYOUT_RESET: i32 = 161;
const STATUS_ON: i32 = 170;
const CITY: i32 = 171;
const MUSIC_ON: i32 = 172;
const MUSIC_COLOR: i32 = 173;
const TITLE_ON: i32 = 174;
const LAMP_ON: i32 = 175;
const MACRO_NAME: i32 = 180;
const RECORD: i32 = 181;
const UNDO: i32 = 182;
const ERASE: i32 = 183;
const EXACT: i32 = 184;
const PLAY: i32 = 185;
const LESS: i32 = 189;
const MORE: i32 = 190;
const MACRO_DELETE: i32 = 191;
const KEY_MACRO: i32 = 192;
const SEND_MACRO: i32 = 193;
const EFFECT: i32 = 300;
const BRIGHTNESS: i32 = 320;
const SPEED: i32 = 330;
const SLEEP: i32 = 340;
const RESPONSE: i32 = 350;
const SEND_LIGHT: i32 = 360;
const SEND_POWER: i32 = 361;
const KEY_OFF: i32 = 371;
const KEY_DEFAULT: i32 = 372;
const KEY_IMPORT: i32 = 373;
const KEY_CLEAR: i32 = 374;
const SEND_MAP: i32 = 375;
/// 지역 목록. 첫 칸은 날씨를 받지 않는 것이다.
const CITIES: i32 = 400;
const BAR_COLORS: i32 = 450;
/// 바로가기 버튼이 할 일의 목록.
const KINDS: i32 = 470;
const KIND_NAMES: [&str; 6] = ["파일이나 프로그램 고르기…", "함께 열 파일 더하기…", "단축키 누르기…", "문구 입력", launch::LOCK, launch::MIC];
/// 켤 때 나오는 화면에서 고를 것. 켤 때를 고르면 그 아래에 펼쳐진다.
const BOOTS: i32 = 490;
const BOOT_DROP: i32 = 66;
const BACKUP: i32 = 480;
const EXPORT: i32 = 481;
const IMPORT: i32 = 482;
/// 키에 묶을 매크로 목록. 마지막 칸은 매크로 화면으로 간다.
const MACROS: i32 = 430;
const TRAY_OPEN: i32 = 200;
const TRAY_EXIT: i32 = 201;

const WINDOW: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_CLIPCHILDREN.0);
/// 96 DPI 기준 배치.
const CLIENT: (i32, i32) = (NAV + 892, 602);
/// 키 설정은 키보드 두 개를 보여 주느라 더 길다.
const CLIENT_KEYS: (i32, i32) = (CLIENT.0, 792);
const KEYS_DROP: i32 = 208;
const SCREEN: Area = (32, 32, 320, 480);
const CARD: Area = (396, 104, 472, 296);
const STATUS: Area = (396, 456, 472, 44);
const PROGRESS: Area = (396, 508, 472, 6);
const IMAGE_HINT: Area = (416, 368, 432, 20);
const IMAGE_HINT_TEXT: &str = "내 이미지는 배경이 투명한 정사각형 PNG(128×128 정도)를 추천합니다.";
const READY: &str = "키보드 홈에서 바로가기를 누르세요.";
const DROP_HINT: Area = (52, 230, 280, 84);
const DECK: &[Page] = &[Page::Deck];
const MEDIA: &[Page] = &[Page::Screen];
const EDIT: &[Page] = &[Page::Deck, Page::Home];
const HOME: &[Page] = &[Page::Home];
const THEME: &[Page] = &[Page::Theme];
const LIGHT: &[Page] = &[Page::Light];
const LIVE: &[Page] = &[Page::Live];
const MACRO: &[Page] = &[Page::Macro];
const REMAP: &[Page] = &[Page::Keys];
const DESIGN: &[Page] = &[Page::Deck, Page::Home, Page::Theme];
const ALL: &[Page] = &[Page::Deck, Page::Home, Page::Theme, Page::Screen, Page::Light, Page::Keys, Page::Macro, Page::Live];
/// 테마 화면에서 미리 볼 키보드 화면. `VIEW + 순서`가 버튼 번호다.
const VIEWS: [&str; 8] = ["home", "panel", "settings", "lighting", "calculator", "music", "live", "clock"];
/// 테마 색 세 줄의 제목과 고를 수 있는 색.
const SWATCHES: [(&str, &[Color]); 3] = [("강조색", &palette::ACCENTS), ("카드색", &palette::CARDS), ("배경색", &palette::BACKGROUNDS)];
const CONTROLS: [(i32, &[Page], &str, Area); 81] = [
    (PAGE_HOME, ALL, "홈 메뉴", (-94, 20, 84, 42)),
    (PAGE_DECK, ALL, "바로가기", (-94, 70, 84, 42)),
    (PAGE_THEME, ALL, "테마", (-94, 120, 84, 42)),
    (PAGE_SCREEN, ALL, "화면", (-94, 170, 84, 42)),
    (PAGE_LIGHT, ALL, "조명", (-94, 220, 84, 42)),
    (PAGE_KEYS, ALL, "키 설정", (-94, 270, 84, 42)),
    (PAGE_MACRO, ALL, "매크로", (-94, 320, 84, 42)),
    (PAGE_LIVE, ALL, "실시간", (-94, 370, 84, 42)),
    (AUTOSTART, ALL, "부팅 시 자동 실행", (20, 544, 150, 30)),
    (MACRO_NAME, MACRO, "", (426, 147, 412, 22)),
    (RECORD, MACRO, "녹화 시작", (416, 186, 104, 34)),
    (UNDO, MACRO, "마지막 키 지우기", (528, 186, 122, 34)),
    (ERASE, MACRO, "비우기", (658, 186, 72, 34)),
    (EXACT, MACRO, "간격 그대로", (738, 186, 110, 34)),
    (PLAY, MACRO, PLAYS[0].1, (416, 330, 68, 32)),
    (PLAY + 1, MACRO, PLAYS[1].1, (491, 330, 82, 32)),
    (PLAY + 2, MACRO, PLAYS[2].1, (580, 330, 150, 32)),
    (PLAY + 3, MACRO, PLAYS[3].1, (737, 330, 111, 32)),
    (LESS, MACRO, "−", (756, 366, 42, 28)),
    (MORE, MACRO, "+", (806, 366, 42, 28)),
    (MACRO_DELETE, MACRO, "매크로 삭제", (396, 540, 110, 38)),
    (SEND_MACRO, MACRO, "키 설정 적용", (728, 540, 140, 38)),
    (KEY_MACRO, REMAP, "매크로", (540, 312, 104, 32)),
    (STATUS_ON, LIVE, "보내기", (758, 114, 90, 34)),
    (CITY, LIVE, "지역", (758, 188, 90, 34)),
    (MUSIC_ON, LIVE, "막대", (648, 262, 55, 34)),
    (LAMP_ON, LIVE, "조명", (711, 262, 55, 34)),
    (MUSIC_COLOR, LIVE, "조명 색", (774, 262, 74, 34)),
    (TITLE_ON, LIVE, "보여 주기", (758, 336, 90, 34)),
    (KEY_OFF, REMAP, "사용 안 함", (652, 312, 104, 32)),
    (KEY_DEFAULT, REMAP, "원래대로", (764, 312, 104, 32)),
    (KEY_IMPORT, REMAP, "AULA 설정 가져오기", (408, 734, 170, 38)),
    (KEY_CLEAR, REMAP, "모두 원래대로", (588, 734, 130, 38)),
    (SEND_MAP, REMAP, "키 설정 적용", (728, 734, 140, 38)),
    (SEND_POWER, LIGHT, "절전·응답 속도 적용", (396, 540, 170, 38)),
    (SEND_LIGHT, LIGHT, "조명 적용", (728, 540, 140, 38)),
    (VIEW, THEME, "홈", (416, 346, 46, 36)),
    (VIEW + 1, THEME, "바로가기", (468, 346, 68, 36)),
    (VIEW + 2, THEME, "설정", (542, 346, 46, 36)),
    (VIEW + 3, THEME, "조명", (594, 346, 46, 36)),
    (VIEW + 4, THEME, "계산기", (646, 346, 46, 36)),
    (VIEW + 5, THEME, "음악", (698, 346, 46, 36)),
    (VIEW + 6, THEME, "실시간", (750, 346, 46, 36)),
    (VIEW + 7, THEME, "시계", (802, 346, 46, 36)),
    (PIXEL, THEME, "도트 테마", (640, 58, 104, 34)),
    (PIXEL_FOLDER, THEME, "이미지 폴더", (752, 58, 116, 34)),
    (THEME_RESET, THEME, "기본 색으로", (396, 540, 110, 38)),
    (NAME, DECK, "", (426, 185, 412, 22)),
    (TARGET, DECK, "", (426, 257, 310, 22)),
    (BROWSE, DECK, "대상 선택", (758, 250, 90, 36)),
    (GLYPH, EDIT, "아이콘 고르기", (416, 324, 106, 36)),
    (IMAGE, EDIT, "내 이미지", (530, 324, 86, 36)),
    (RESET, EDIT, "자동", (624, 324, 64, 36)),
    (COLUMN, HOME, "2개", (416, 170, 52, 32)),
    (COLUMN + 1, HOME, "3개", (474, 170, 52, 32)),
    (COLUMN + 2, HOME, "4개", (532, 170, 52, 32)),
    (BAR_BUTTON, HOME, BAR[0], (608, 170, 56, 32)),
    (BAR_BUTTON + 1, HOME, BAR[1], (669, 170, 57, 32)),
    (BAR_BUTTON + 2, HOME, BAR[2], (731, 170, 56, 32)),
    (BAR_BUTTON + 3, HOME, BAR[3], (792, 170, 56, 32)),
    (HIDE, HOME, "홈에서 빼기", (748, 324, 100, 36)),
    (LAYOUT_RESET, HOME, "기본 배열로", (396, 540, 110, 38)),
    (TEST, DECK, "실행해 보기", (748, 324, 100, 36)),
    (CONNECT, DECK, "연결 켜기", (396, 540, 104, 38)),
    (BACKUP, DESIGN, "설정 백업", (514, 540, 84, 38)),
    (APPLY_ALL, DESIGN, "업데이터로 복구", (606, 540, 130, 38)),
    (APPLY, DESIGN, "키보드에 적용", (746, 540, 122, 38)),
    (TO_BACKGROUND, MEDIA, "배경", (416, 148, 102, 36)),
    (TO_PHOTO, MEDIA, "사진 액자", (526, 148, 102, 36)),
    (TO_GIF, MEDIA, "GIF", (636, 148, 102, 36)),
    (TO_BOOT, MEDIA, "켤 때", (746, 148, 102, 36)),
    (BOOTS, MEDIA, boot::CHOICES[0].1, (416, 214, 139, 36)),
    (BOOTS + 1, MEDIA, boot::CHOICES[1].1, (562, 214, 140, 36)),
    (BOOTS + 2, MEDIA, boot::CHOICES[2].1, (709, 214, 139, 36)),
    (PICK, MEDIA, "파일 선택", (738, 204, 110, 36)),
    (FILL, MEDIA, "화면 채우기", (416, 286, 110, 36)),
    (CONTAIN, MEDIA, "전체 보이기", (536, 286, 110, 36)),
    (CROP, MEDIA, "자르기 · 구간", (656, 286, 110, 36)),
    (TIME, MEDIA, "키보드 시간 맞추기", (396, 540, 160, 38)),
    (RESTORE, MEDIA, "넣었던 그림 복원", (566, 540, 152, 38)),
    (SEND, MEDIA, "키보드에 넣기", (728, 540, 140, 38)),
];

const LEVELS: [&str; 5] = ["1", "2", "3", "4", "5"];
/// 조명 색. 첫 칸은 여러 색이다. 키보드 화면의 조명 메뉴와 같은 아홉 가지.
const LIGHTS: [Option<Color>; 9] = [
    None, Some([255, 0, 0]), Some([255, 128, 0]), Some([255, 255, 0]), Some([0, 255, 0]),
    Some([0, 255, 255]), Some([0, 0, 255]), Some([160, 0, 255]), Some([255, 255, 255]),
];

fn controls() -> Vec<(i32, &'static [Page], &'static str, Area)> {
    let mut all = CONTROLS.to_vec();
    let mut row = |id: i32, names: &[&'static str], place: &dyn Fn(i32) -> Area| {
        all.extend(names.iter().zip(0..).map(|(name, i)| (id + i, LIGHT, *name, place(i))));
    };
    row(EFFECT, &keyboard::EFFECTS, &|i| (36 + 160 * (i % 2), 64 + 45 * (i / 2), 152, 37));
    row(BRIGHTNESS, &LEVELS, &|i| (416 + 41 * i, 208, 36, 32));
    row(SPEED, &LEVELS, &|i| (648 + 41 * i, 208, 36, 32));
    row(SLEEP, &keyboard::SLEEP, &|i| (416 + 110 * i, 274, 102, 32));
    row(RESPONSE, &LEVELS, &|i| (416 + 88 * i, 340, 80, 32));
    all
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page { Deck, Home, Theme, Screen, Light, Keys, Macro, Live }

enum Event {
    Show,
    Deck(u32, Signal),
    Launched(String, Result<&'static str>),
    Tile(usize, u32, Result<RgbaImage>),
    Progress(String, f64),
    Quick(Result<panel::Quick>),
    Applied(Result<isp::Outcome>),
    /// 업데이터를 열어도 된다.
    Prepared(Result<PathBuf>),
    UpdaterClosed,
    Media(u32, Result<Media>),
    /// 넣기나 복원이 끝났다. 보여 줄 안내.
    Sent(Result<String>),
    TimeSet(Result<()>),
    KeysSet(&'static str, Result<()>),
    Status(live::Report),
    Music(music::State),
    Title(title::State),
}

/// 작업 스레드에서 창으로 이벤트를 보낸다.
#[derive(Clone, Copy)]
struct Poster(isize);
impl Poster {
    fn send(self, event: Event) {
        let raw = Box::into_raw(Box::new(event));
        unsafe {
            if PostMessageW(Some(HWND(self.0 as _)), WM_EVENT, WPARAM(0), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
            }
        }
    }
}

/// 패킷이 1만 개를 넘을 수 있어 1%마다만 알린다.
fn every_percent(poster: Poster) -> impl FnMut(&str, f64) {
    let mut shown = -1;
    move |stage, percent| {
        if percent as i32 != shown {
            shown = percent as i32;
            poster.send(Event::Progress(stage.into(), percent));
        }
    }
}

/// 전송·생성 중에는 PC가 절전으로 들어가지 않게 한다.
struct KeepAwake;
impl KeepAwake {
    fn new() -> Self {
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Self
    }
}
impl Drop for KeepAwake {
    fn drop(&mut self) {
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

/// 밝은 카드나 메뉴 위에 있는 버튼인가.
fn on_panel(id: i32) -> bool {
    (VIEW..VIEW + VIEWS.len() as i32).contains(&id) || (BOOTS..BOOTS + 3).contains(&id) || (EFFECT..SEND_LIGHT).contains(&id) || (COLUMN..=HIDE).contains(&id) || (MACRO_NAME..=MORE).contains(&id) || matches!(id, STATUS_ON | CITY | MUSIC_ON | LAMP_ON | MUSIC_COLOR | TITLE_ON | PAGE_LIVE | PAGE_MACRO | BROWSE | GLYPH | IMAGE | RESET | TEST | PAGE_DECK | PAGE_HOME | PAGE_THEME | PAGE_SCREEN | PAGE_LIGHT | PAGE_KEYS | PICK | TO_BACKGROUND | TO_PHOTO | TO_GIF | TO_BOOT | FILL | CONTAIN | CROP)
}

/// 패닉이 나도 화면이 "작업 중"에 머물지 않도록 오류로 바꾼다.
fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    let _awake = KeepAwake::new();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("예상하지 못한 내부 오류입니다.")))
}

fn icon_kind(icon: &str, default: &str) -> String {
    match glyphs::parse(icon) {
        Some((code, _)) => format!("아이콘 · {}", glyphs::GLYPHS.iter().find(|g| g.0 == code).map_or("직접 고름", |g| g.1)),
        None if icon.is_empty() => default.into(),
        None => "아이콘 · 내 이미지".into(),
    }
}

fn render_all(root: &Path, settings: &Settings) -> Result<Vec<RgbaImage>> {
    launch::init_com();
    icons::pictures(root, settings)
}

struct App {
    hwnd: HWND,
    root: PathBuf,
    controls: Vec<(i32, HWND)>,
    theme: RefCell<Theme>,
    chrome: RefCell<Option<RgbaImage>>,
    screen: RefCell<Option<RgbaImage>>,
    model: RefCell<Settings>,
    /// 설정 파일에 들어 있는 내용.
    stored: RefCell<Settings>,
    selected: Cell<usize>,
    menu: Cell<usize>,
    /// 홈 버튼을 끌고 있다.
    dragging: Cell<bool>,
    home: RefCell<Option<RgbaImage>>,
    page: Cell<Page>,
    view: Cell<usize>,
    /// 키 설정 화면에서 고른 키 번호.
    key: Cell<u8>,
    media_path: RefCell<Option<PathBuf>>,
    media: RefCell<Option<Arc<Media>>>,
    media_generation: Cell<u32>,
    media_slot: Cell<Slot>,
    /// 고른 파일을 넣는 중이다. 복원할 때는 아니다.
    sending: Cell<bool>,
    /// 넣을 자리가 켤 때 나오는 화면이면 그중 고른 것.
    for_boot: Cell<Option<Boot>>,
    cut: Cell<Cut>,
    fit: Cell<Fit>,
    frame: Cell<usize>,
    loading: Cell<bool>,
    tiles: RefCell<Vec<Option<RgbaImage>>>,
    generations: [Cell<u32>; SLOTS],
    deck: RefCell<Option<Deck>>,
    deck_generation: Cell<u32>,
    deck_open: Cell<bool>,
    status: RefCell<String>,
    progress: Cell<f64>,
    busy: Cell<bool>,
    updater: Cell<bool>,
    autostart: Cell<bool>,
    /// 창을 닫아도 켜져 있다고 알렸는가.
    told: Cell<bool>,
    tray: Cell<bool>,
    /// 매크로 화면에서 고른 매크로와 녹화 상태.
    macro_at: Cell<usize>,
    exact: Cell<bool>,
    recording: RefCell<Option<(Recorder, recorder::Listener)>>,
    /// 버튼에 넣을 단축키를 기다리고 있다.
    catching: RefCell<Option<(Catch, recorder::Listener)>>,
    /// 움직이고 있는 음악 막대와 그 상태.
    music: RefCell<Option<live::Worker>>,
    tune: music::Tune,
    music_state: RefCell<Option<music::State>>,
    title: RefCell<Option<live::Worker>>,
    title_state: RefCell<Option<title::State>>,
    /// 보내고 있는 PC 상태와 마지막 결과.
    feed: RefCell<Option<live::Worker>>,
    report: RefCell<Option<live::Report>>,
    taskbar_created: u32,
}

thread_local! { static APP: OnceCell<App> = const { OnceCell::new() }; }

impl App {
    fn poster(&self) -> Poster {
        Poster(self.hwnd.0 as isize)
    }
    fn control(&self, id: i32) -> HWND {
        self.controls.iter().find(|c| c.0 == id).map(|c| c.1).unwrap_or_default()
    }
    fn message(&self, title: &str, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
        message(Some(self.hwnd), title, text, style)
    }
    fn error(&self, title: &str, error: &anyhow::Error) {
        self.message(title, &format!("{error:#}"), MB_ICONERROR);
    }
    fn redraw(&self, area: Area) {
        let r = self.theme.borrow().rect(area);
        unsafe { let _ = InvalidateRect(Some(self.hwnd), Some(&r), false); }
    }
    fn client(&self) -> (i32, i32) {
        if self.page.get() == Page::Keys { CLIENT_KEYS } else { CLIENT }
    }
    /// 안내 문구와 진행 막대는 창 아래쪽에 붙는다.
    fn below(&self, (x, y, w, h): Area) -> Area {
        (x, if self.page.get() == Page::Keys { y + KEYS_DROP } else { y }, w, h)
    }
    fn set_status(&self, text: impl Into<String>) {
        *self.status.borrow_mut() = text.into();
        self.redraw(self.below(STATUS));
    }
    fn set_progress(&self, value: f64) {
        self.progress.set(value);
        self.redraw(self.below(PROGRESS));
    }

    // ── 편집 ──
    fn select(&self, slot: usize) {
        self.stop_catching();
        let slot = slot.min(SLOTS - 1);
        self.selected.set(slot);
        let row = self.model.borrow().rows[slot].clone();
        self.loading.set(true);
        set_text(self.control(NAME), &row.name);
        set_text(self.control(TARGET), &row.target);
        self.loading.set(false);
        self.redraw(SCREEN);
        self.redraw(CARD);
    }

    fn edit(&self, slot: usize, change: impl FnOnce(&mut Row)) {
        change(&mut self.model.borrow_mut().rows[slot]);
        self.refresh(slot);
        if slot == self.selected.get() {
            self.redraw(CARD);
        }
    }

    fn refresh(&self, slot: usize) {
        let generation = self.generations[slot].get() + 1;
        self.generations[slot].set(generation);
        let (theme, row) = { let m = self.model.borrow(); (m.theme, m.rows[slot].clone()) };
        let (root, poster) = (self.root.clone(), self.poster());
        std::thread::spawn(move || {
            launch::init_com();
            poster.send(Event::Tile(slot, generation, icons::render(&root, &theme, &row)));
        });
    }

    fn refresh_all(&self) {
        *self.screen.borrow_mut() = None;
        (0..SLOTS).for_each(|slot| self.refresh(slot));
    }

    fn set_target(&self, slot: usize, path: &Path) {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        self.edit(slot, |row| {
            row.target = path.to_string_lossy().into_owned();
            if row.name.trim().is_empty() {
                row.name = stem;
            }
        });
        self.select(slot);
    }

    /// 고른 버튼이 할 일을 정한다.
    fn write_target(&self, target: String) {
        let slot = self.selected.get();
        self.edit(slot, |row| row.target = target);
        self.select(slot);
    }

    fn choose_kind(&self, kind: usize) {
        let slot = self.selected.get();
        let now = self.model.borrow().rows[slot].target.trim().to_owned();
        match kind {
            0 | 1 => {
                let filter = "프로그램과 바로가기\0*.exe;*.lnk;*.url\0모든 파일\0*.*\0";
                let Some(path) = open_file(self.hwnd, if kind == 0 { "실행할 파일 선택" } else { "함께 열 파일 선택" }, filter) else { return };
                // 여는 것이 아니면 함께 쓸 수 없어 새로 고른 파일로 바꾼다.
                if kind == 1 && matches!(Target::parse(&now), Ok(Some(target)) if target.opens()) {
                    self.write_target(format!("{now}{}{}", launch::AND, path.display()));
                    self.set_status("버튼을 누르면 모두 차례로 엽니다. 더 넣으려면 다시 고르고, 웹 주소는 | 뒤에 적으세요.");
                } else {
                    self.set_target(slot, &path);
                }
            }
            2 => match recorder::listen(self.hwnd, WM_RECORD) {
                Ok(listener) => {
                    *self.catching.borrow_mut() = Some((Catch::default(), listener));
                    self.set_status("버튼에 넣을 단축키를 지금 누르세요. 예: Win+Shift+S. 그만두려면 왼쪽 화면의 버튼을 누르세요.");
                }
                Err(e) => self.error("단축키를 받을 수 없습니다", &e),
            },
            3 => {
                self.write_target(format!("{} ", launch::TEXT));
                let field = self.control(TARGET);
                unsafe {
                    let _ = SetFocus(Some(field));
                    SendMessageW(field, EM_SETSEL, Some(WPARAM(i32::MAX as usize)), Some(LPARAM(-1)));
                }
                self.set_status("'문구:' 뒤에 입력할 글을 적으세요. 이 PC에 그대로 저장되므로 비밀번호는 적지 마세요.");
            }
            _ => {
                self.write_target(KIND_NAMES[kind].into());
                self.set_status(format!("버튼을 누르면 바로 동작합니다: {}", KIND_NAMES[kind]));
            }
        }
    }

    fn on_caught(&self, key: u8, down: bool) {
        let caught = self.catching.borrow_mut().as_mut().and_then(|c| c.0.push(key, down));
        let Some(keys) = caught else { return };
        self.stop_catching();
        match keys.check() {
            Ok(()) => {
                self.write_target(format!("{} {}", launch::KEYS, keys.name()));
                self.set_status(format!("{}을(를) 넣었습니다. 버튼을 누르면 그때 쓰고 있는 창에 입력됩니다.", keys.name()));
            }
            Err(e) => self.set_status(format!("{e:#}")),
        }
    }

    fn stop_catching(&self) {
        let ended = self.catching.borrow_mut().take();
        if ended.is_some() {
            drop(ended);
            self.set_status("단축키 받기를 끝냈습니다.");
        }
    }

    // ── 설정 백업 ──
    fn export(&self) {
        let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let name = format!("L99-설정-{}{:02}{:02}.zip", now.wYear, now.wMonth, now.wDay);
        let Some(path) = save_file(self.hwnd, "설정 내보내기", "설정 백업\0*.zip\0", &name, "zip") else { return };
        let settings = self.model.borrow().clone();
        match backup::save(&self.root, &settings, &path) {
            Ok(count) => self.set_status(format!("설정과 그림 {count}개를 내보냈습니다. 문구와 매크로도 그대로 들어 있으니 남에게 줄 때는 주의하세요.")),
            Err(e) => self.error("내보내지 못했습니다", &e),
        }
    }

    fn import(&self) {
        if self.busy.get() || self.updater_open() {
            return;
        }
        let Some(path) = open_file(self.hwnd, "설정 가져오기", "설정 백업\0*.zip\0") else { return };
        let text = "버튼, 테마, 홈 배열, 조명, 키 설정, 매크로와 보관한 그림이 모두 백업의 내용으로 바뀝니다. 지금 설정은 프로그램 폴더에 이름을 바꿔 남겨 둡니다.\n\n버튼은 누르면 바로 실행되므로 직접 만든 백업만 가져오세요.";
        if ask(self.hwnd, "지금 설정을 백업으로 바꿀까요?", text, &["가져오기"]).is_none() {
            return;
        }
        self.store();
        let (settings, before) = match backup::load(&self.root, &path) {
            Ok(loaded) => loaded,
            Err(e) => return self.error("가져오지 못했습니다", &e),
        };
        *self.model.borrow_mut() = settings.clone();
        *self.stored.borrow_mut() = settings;
        self.menu.set(self.model.borrow().layout.order[0]);
        self.macro_at.set(0);
        self.refresh_all();
        self.home_changed();
        self.select(self.selected.get());
        self.feed();
        self.play_bars();
        self.show_title();
        self.show_page(self.page.get());
        let kept = before.map_or(String::new(), |name| format!(" 전의 설정은 {name} 폴더에 있습니다."));
        self.set_status(format!("설정을 가져왔습니다.{kept}"));
        self.message("설정을 가져왔습니다", "키보드에도 넣으려면 필요한 것만 차례로 누르세요.\n\n· 버튼, 테마, 홈 배열: 키보드에 적용\n· 조명과 절전: 조명의 적용 버튼 두 개\n· 키 설정과 매크로: 키 설정 적용\n· 배경, 사진, GIF: 화면의 넣었던 그림 복원", MB_ICONINFORMATION);
    }

    /// 지금 화면에서 고른 버튼이나 홈 메뉴의 아이콘.
    fn icon(&self) -> String {
        let model = self.model.borrow();
        if self.page.get() == Page::Home { model.home[self.menu.get()].clone() } else { model.rows[self.selected.get()].icon.clone() }
    }

    fn set_icon(&self, icon: String) {
        if self.page.get() == Page::Home {
            self.model.borrow_mut().home[self.menu.get()] = icon;
            self.home_changed();
        } else {
            self.edit(self.selected.get(), |row| row.icon = icon);
        }
    }

    fn home_changed(&self) {
        *self.home.borrow_mut() = None;
        self.redraw(SCREEN);
        self.redraw(CARD);
    }

    fn select_menu(&self, i: usize) {
        self.menu.set(i);
        self.update_send();
        self.home_changed();
    }

    /// 배열을 바꾼다. 버튼이 다 들어가지 않으면 그대로 두고 알려 준다.
    fn arrange(&self, change: impl FnOnce(&mut Home)) {
        let mut layout = self.model.borrow().layout.clone();
        change(&mut layout);
        let most = Home::capacity(layout.columns, layout.bar);
        if layout.order.len() > most {
            let bar = if layout.bar.contains(&true) { " 버튼을 먼저 빼거나 아래 막대를 모두 끄세요." } else { " 버튼을 먼저 빼 주세요." };
            return self.set_status(format!("한 줄에 {}개씩이면 {most}개까지 놓을 수 있습니다.{bar}", layout.columns));
        }
        if !layout.order.contains(&self.menu.get()) {
            self.menu.set(layout.order[0]);
        }
        self.model.borrow_mut().layout = layout;
        self.home_changed();
        for id in COLUMN..=HIDE {
            let control = self.control(id);
            if !control.is_invalid() {
                unsafe { let _ = InvalidateRect(Some(control), None, false); }
            }
        }
        self.update_send();
        self.set_status("배열을 다 고른 뒤 키보드에 적용을 누르세요.");
    }

    /// 빼 둔 버튼의 목록에서 `n`번째 자리.
    fn hidden_area(n: usize) -> Area {
        (416 + 87 * (n as i32 % 5), 236 + 30 * (n as i32 / 5), 84, 27)
    }

    fn hidden_at(&self, x: i32, y: i32) -> Option<usize> {
        if self.page.get() != Page::Home {
            return None;
        }
        let hidden = self.model.borrow().layout.hidden();
        hidden.iter().enumerate().find(|(n, _)| self.theme.borrow().contains(Self::hidden_area(*n), x, y)).map(|(_, menu)| *menu)
    }

    /// 미리보기 아래 막대에서 누른 버튼.
    fn bar_at(&self, x: i32, y: i32) -> Option<usize> {
        if self.page.get() != Page::Home {
            return None;
        }
        let places = self.model.borrow().layout.bar_places();
        let area = |(x, y, w, h): home::Place| (SCREEN.0 + x as i32, SCREEN.1 + y as i32, w as i32, h as i32);
        places.into_iter().find(|(_, place)| self.theme.borrow().contains(area(*place), x, y)).map(|(i, _)| i)
    }

    fn set_theme(&self, theme: palette::Theme) {
        self.model.borrow_mut().theme = theme;
        *self.chrome.borrow_mut() = None;
        self.refresh_all();
        self.home_changed();
        self.set_status("색을 다 고른 뒤 키보드에 적용을 누르세요.");
    }

    /// 도트 테마를 켜고 끈다. 끄면 전에 쓰던 색으로 돌아간다.
    fn toggle_pixel(&self) {
        let theme = {
            let mut model = self.model.borrow_mut();
            if model.theme.pixel {
                model.plain.take().unwrap_or_default()
            } else {
                model.plain = Some(model.theme);
                // 도감 순서로 보이도록 화면과 조명이 나란하면 자리를 바꾼다.
                if let Some(at) = model.layout.order.windows(2).position(|two| two == [1, 2]) {
                    model.layout.order.swap(at, at + 1);
                }
                palette::Theme::dots()
            }
        };
        self.set_theme(theme);
        self.update_send();
    }

    fn open_pixel_folder(&self) {
        let folder = pixel::folder(&self.root);
        let opened = std::fs::create_dir_all(&folder).map_err(Into::into)
            .and_then(|()| Target::parse(&folder.to_string_lossy()))
            .and_then(|target| target.map_or(Ok(()), |target| launch::open(&target)));
        match opened {
            Ok(()) => self.set_status(format!("설정.png, 음악.png처럼 메뉴 이름으로 넣으세요. 바로가기 장식은 {}.png, 안쪽 화면은 {}.png입니다. 넣은 뒤 이 창을 누르면 보입니다.", pixel::BALL, pixel::BACKDROP)),
            Err(e) => self.error("폴더를 열지 못했습니다", &e),
        }
    }

    fn swatch_area(line: usize, i: usize) -> Area {
        (416 + 46 * i as i32, 140 + 68 * line as i32, 34, 34)
    }

    fn swatch_at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        if self.page.get() != Page::Theme {
            return None;
        }
        let theme = self.theme.borrow();
        SWATCHES.iter().enumerate().flat_map(|(line, s)| (0..s.1.len()).map(move |i| (line, i)))
            .find(|(line, i)| theme.contains(Self::swatch_area(*line, *i), x, y))
    }

    fn update_edit(&self) {
        set_text(self.control(RESET), if self.page.get() == Page::Home { "기본" } else { "자동" });
        set_text(self.control(PIXEL), &pixel::name(&self.root));
    }

    fn compose_home(&self) -> Result<RgbaImage> {
        let (theme, layout, icons) = { let m = self.model.borrow(); (m.theme, m.layout.clone(), m.home.clone()) };
        home::screen(&theme, &layout, &icons::home_sources(&self.root, &theme, &icons)?, keep::background(&self.root), pixel::own(&self.root, pixel::ALARM)?.as_ref())
    }

    fn choose_image(&self) {
        let place = if self.page.get() == Page::Home { format!("home-{}", self.menu.get()) } else { format!("slot-{}", self.selected.get()) };
        let filter = "이미지\0*.png;*.jpg;*.jpeg;*.ico;*.bmp;*.webp\0모든 파일\0*.*\0";
        let Some(path) = open_file(self.hwnd, "아이콘 이미지 선택", filter) else { return };
        // 읽을 수 있는지 확인한 다음에만 복사한다.
        let probe = Row { icon: path.to_string_lossy().into_owned(), ..Default::default() };
        let result = icons::source(&self.root, &self.model.borrow().theme, &probe).and_then(|_| settings::import_icon(&self.root, &place, &path));
        match result {
            Ok(icon) => self.set_icon(icon),
            Err(e) => self.error("이 그림은 쓸 수 없습니다", &e),
        }
    }

    fn choose_glyph(&self) {
        let root = self.root.clone();
        let preview: Box<dyn Fn(&str) -> Result<RgbaImage>> = if self.page.get() == Page::Home {
            let (menu, theme) = (self.menu.get(), self.model.borrow().theme);
            Box::new(move |icon| {
                let icon = icons::source(&root, &theme, &Row { icon: icon.into(), ..Default::default() })?;
                home::button(&theme, menu, &icon, (modern::TILE_W, modern::TILE_H))
            })
        } else {
            let (theme, row) = { let m = self.model.borrow(); (m.theme, m.rows[self.selected.get()].clone()) };
            Box::new(move |icon| icons::render(&root, &theme, &Row { icon: icon.into(), ..row.clone() }))
        };
        let accent = self.model.borrow().theme.accent;
        match picker::pick(self.hwnd, &self.icon(), accent, preview) {
            Ok(Some(icon)) => self.set_icon(icon),
            Ok(None) => {}
            Err(e) => self.error("아이콘 고르기 실패", &e),
        }
    }

    /// 바뀐 설정을 파일에 남긴다. 고칠 때마다 잠시 뒤에 저절로 불린다.
    fn store(&self) -> bool {
        let settings = self.model.borrow().clone();
        if settings != *self.stored.borrow() {
            if let Err(e) = settings.save(&self.root) {
                self.set_status(format!("{e:#}"));
                return false;
            }
            *self.stored.borrow_mut() = settings;
        }
        true
    }

    // ── 연결 ──
    fn connected(&self) -> bool {
        self.deck.borrow().is_some()
    }

    fn connect(&self) {
        if self.busy.get() || self.updater.get() || self.connected() {
            return;
        }
        let generation = self.deck_generation.get() + 1;
        self.deck_generation.set(generation);
        let poster = self.poster();
        let deck = Deck::listen(move |signal| poster.send(Event::Deck(generation, signal)));
        *self.deck.borrow_mut() = Some(deck);
        self.connection_changed(false);
    }

    fn disconnect(&self) {
        self.deck_generation.set(self.deck_generation.get() + 1);
        let deck = self.deck.borrow_mut().take();
        drop(deck);
        self.connection_changed(false);
    }

    fn connection_changed(&self, active: bool) {
        self.deck_open.set(active);
        set_text(self.control(CONNECT), if self.connected() { "연결 끄기" } else { "연결 켜기" });
        self.redraw(HEADER);
    }

    fn on_signal(&self, signal: Signal) {
        match signal {
            Signal::Away | Signal::Open => {
                let (open, before) = (signal == Signal::Open, self.deck_open.get());
                self.connection_changed(open);
                if open {
                    self.set_status("바로가기가 열렸습니다. 키보드에서 홈으로 나가면 숫자패드를 다시 쓸 수 있습니다.");
                } else if before {
                    self.set_status(READY);
                }
            }
            Signal::Press(slot) => {
                let row = self.model.borrow().rows[slot].clone();
                self.run(slot, row, false);
            }
            Signal::Failed(problem) => {
                self.set_status(problem.clone());
                self.message("키보드 버튼 연결", &problem, MB_ICONERROR);
            }
            Signal::Ended => self.disconnect(),
        }
    }

    /// `trying`이면 편집기에서 시험하는 것이다. 입력할 창으로 옮겨 갈 시간을 준다.
    fn run(&self, slot: usize, row: Row, trying: bool) {
        let label = if row.name.trim().is_empty() { format!("{}번 버튼", KEYS[slot]) } else { row.name };
        match Target::parse(&row.target) {
            Ok(None) => self.set_status(format!("{label}에는 아직 실행 대상이 없습니다.")),
            Err(e) => self.set_status(format!("{label}: {e:#}")),
            Ok(Some(target)) => {
                let poster = self.poster();
                let wait = trying && target.types();
                if wait {
                    self.set_status("3초 뒤에 입력합니다. 입력할 창을 눌러 두세요.");
                }
                std::thread::spawn(move || {
                    launch::init_com();
                    if wait {
                        std::thread::sleep(std::time::Duration::from_secs(3));
                    }
                    poster.send(Event::Launched(label, launch::run(&target)));
                });
            }
        }
    }

    // ── 키보드에 적용 ──
    fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        keyboard::pause(busy || self.updater.get());
        for id in [CONNECT, APPLY, APPLY_ALL, TIME, PICK, TO_BACKGROUND, TO_PHOTO, TO_GIF, TO_BOOT, BOOTS, BOOTS + 1, BOOTS + 2, FILL, CONTAIN] {
            unsafe { let _ = EnableWindow(self.control(id), !busy); }
        }
        self.update_send();
        self.set_progress(0.0);
        if !busy {
            unsafe { let _ = ShutdownBlockReasonDestroy(self.hwnd); }
        }
    }

    /// 다른 스레드에서 일하고 결과를 이벤트로 받는다.
    fn begin(&self, status: &str, job: impl FnOnce(Poster) -> Event + Send + 'static) {
        self.set_busy(true);
        self.set_status(status);
        let poster = self.poster();
        std::thread::spawn(move || poster.send(job(poster)));
    }

    /// 키보드의 화면을 지금 설정과 같게 만든다. 편집기가 다른 부분만 넣거나, 업데이터로 전체를 넣는다(`recover`).
    fn apply(&self, recover: bool) {
        if self.busy.get() || self.updater_open() {
            return;
        }
        if !recover {
            self.store();
            self.disconnect();
            let (root, settings) = (self.root.clone(), self.model.borrow().clone());
            return self.begin("화면을 만들고 키보드를 확인하는 중입니다…", move |poster| Event::Quick(guarded(|| {
                panel::quick(&root, &settings, &render_all(&root, &settings)?, &mut |stage, percent| {
                    poster.send(Event::Progress(stage.into(), percent));
                })
            })));
        }
        let kept = match keep::slots(&self.root) {
            slots if slots.is_empty() => String::new(),
            slots => format!(" 이 편집기로 넣은 그림({})은 끝난 뒤 다시 넣을 수 있습니다.", keep::names(&slots)),
        };
        let warning = match self.wrong_target() { none if none.is_empty() => none, wrong => format!("\n\n{wrong}") };
        let text = format!("키보드에 적용으로 고쳐지지 않을 때 씁니다. 10분쯤 걸리고 키보드에 넣어 둔 사진, GIF, 배경은 지워질 수 있습니다.{kept}\n\n먼저 키보드를 USB 모드로 두고 Fn+스페이스를 5초쯤 눌러 화면을 끄세요. 그다음 업데이터를 열어 Start를 누르고, OK가 보일 때까지 케이블을 빼지 마세요. 실패해도 OK가 나올 수 있으니 끝나면 키보드 화면을 꼭 확인하세요.{warning}");
        if ask(self.hwnd, "제조사 업데이터로 화면 전체를 다시 넣을까요?", &text, &["업데이터 열기"]).is_none() {
            return;
        }
        self.store();
        self.disconnect();
        let (root, settings) = (self.root.clone(), self.model.borrow().clone());
        self.begin("업데이터에 넣을 화면 파일을 만드는 중입니다…", move |_| {
            Event::Prepared(guarded(|| updater::prepare(&root, &settings, &render_all(&root, &settings)?)))
        });
    }

    /// 눌러도 열리지 않을 버튼을 알리는 말. 없으면 비어 있다.
    fn wrong_target(&self) -> String {
        let wrong: Vec<_> = self.model.borrow().rows.iter().zip(KEYS).filter(|(row, _)| Target::parse(&row.target).is_err()).map(|(_, key)| key).collect();
        if wrong.is_empty() { String::new() } else { format!("숫자패드 {} 버튼은 실행 대상이 잘못되어 눌러도 동작하지 않습니다.", wrong.join(", ")) }
    }

    fn write_changes(&self, force: bool) {
        let (root, settings) = (self.root.clone(), self.model.borrow().clone());
        self.begin("화면을 만들고 키보드를 찾는 중입니다…", move |poster| Event::Applied(guarded(|| {
            isp::apply(&root, &settings, &render_all(&root, &settings)?, force, &mut |stage, percent| {
                poster.send(Event::Progress(stage.into(), percent));
            })
        })));
    }

    /// 업데이터와 같은 USB 연결을 쓰므로 동시에 할 수 없다.
    fn updater_open(&self) -> bool {
        if self.updater.get() {
            self.set_status("제조사 업데이터가 열려 있습니다. 작업이 끝나면 업데이터를 닫고 다시 눌러 주세요.");
        }
        self.updater.get()
    }

    fn open_updater(&self, exe: &Path) -> Result<()> {
        // 음악 막대와 노래 제목이 연결을 잡고 있으면 업데이터의 Start를 누를 수 없다. 먼저 놓는다.
        self.updater.set(true);
        keyboard::pause(true);
        l99::player::release();
        let process = match run_updater(exe) {
            Ok(process) => process.0 as isize,
            Err(e) => {
                self.updater.set(false);
                keyboard::pause(false);
                return Err(e);
            }
        };
        self.set_status("업데이터의 Start를 누르세요. Start가 회색이면 화면이 꺼졌는지 보고 업데이터를 닫았다 다시 여세요.");
        let poster = self.poster();
        std::thread::spawn(move || {
            let _awake = KeepAwake::new();
            unsafe {
                WaitForSingleObject(HANDLE(process as _), INFINITE);
                let _ = CloseHandle(HANDLE(process as _));
            }
            poster.send(Event::UpdaterClosed);
        });
        Ok(())
    }

    // ── 키보드 화면 이미지 ──
    fn show_page(&self, page: Page) {
        self.stop_catching();
        self.stop_recording();
        let before = self.client();
        self.page.set(page);
        if self.client() != before {
            self.relayout();
        }
        for (id, only, ..) in controls() {
            let visible = only.contains(&page);
            unsafe { let _ = ShowWindow(self.control(id), if visible { SW_SHOWNA } else { SW_HIDE }); }
        }
        if page == Page::Screen {
            if self.file().is_none() && self.for_boot.get().is_none() { self.show_kept() } else { self.arrange_screen() }
        }
        self.animate();
        self.update_send();
        self.update_edit();
        if page == Page::Macro {
            self.select_macro(self.macro_at.get());
        }
        *self.chrome.borrow_mut() = None;
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
        for id in [PAGE_DECK, PAGE_HOME, PAGE_THEME, PAGE_SCREEN, PAGE_LIGHT, PAGE_KEYS, PAGE_MACRO, PAGE_LIVE] {
            unsafe { let _ = InvalidateRect(Some(self.control(id)), None, false); }
        }
    }

    fn update_send(&self) {
        let keys = self.model.borrow().keys;
        let (at, recording) = (self.macro_at.get(), self.recording.borrow().is_some());
        let (exists, steps, times) = self.model.borrow().macros.get(at).map_or((false, 0, false), |m| (true, m.steps.len(), m.play == Play::Times));
        let ready = [
            (MACRO_NAME, exists),
            (RECORD, true),
            (UNDO, steps > 0 && !recording),
            (ERASE, steps > 0 && !recording),
            (EXACT, !recording),
            (PLAY, exists), (PLAY + 1, exists), (PLAY + 2, exists), (PLAY + 3, exists),
            (LESS, times),
            (MORE, times),
            (MACRO_DELETE, exists && !recording),
            (SEND_MACRO, !recording),
            (SEND, match self.for_boot.get() {
                None => self.file().is_some() && self.media.borrow().is_some(),
                Some(boot) => boot != Boot::Own || self.media.borrow().is_some(),
            }),
            (RESTORE, !keep::slots(&self.root).is_empty()),
            (CROP, self.media_path.borrow().is_some()),
            (HIDE, self.menu.get() != home::SETTINGS),
            (PIXEL_FOLDER, self.model.borrow().theme.pixel),
            (SEND_LIGHT, true),
            (SEND_MAP, true),
            (SEND_POWER, keys.sleep.is_some() && keys.response.is_some()),
        ];
        for (id, ready) in ready {
            unsafe { let _ = EnableWindow(self.control(id), ready && !self.busy.get()); }
        }
    }

    /// 움직이는 GIF는 키보드에 넣을 간격 그대로 미리 보여 준다.
    fn animate(&self) {
        let delay = match self.media.borrow().as_deref() {
            Some(Media::Gif { delay, .. }) if self.page.get() == Page::Screen => Some(*delay),
            _ => None,
        };
        unsafe {
            match delay {
                Some(delay) => { SetTimer(Some(self.hwnd), TIMER_PREVIEW, delay as u32, None); }
                None => { let _ = KillTimer(Some(self.hwnd), TIMER_PREVIEW); }
            }
        }
    }

    fn choose_media(&self) {
        let filter = format!("이미지, GIF, 영상\0*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.{}\0모든 파일\0*.*\0", media::VIDEOS.join(";*."));
        if let Some(path) = open_file(self.hwnd, "키보드에 넣을 파일 선택", &filter) {
            self.open_media(path);
        }
    }

    fn open_media(&self, path: PathBuf) {
        // 자르기 창이 떠 있는 동안에는 받지 않는다.
        if self.busy.get() || !unsafe { IsWindowEnabled(self.hwnd) }.as_bool() {
            return;
        }
        let gif = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
        let video = media::is_video(&path);
        if gif || video {
            self.media_slot.set(Slot::Gif);
        } else if self.media_slot.get() == Slot::Gif {
            self.media_slot.set(Slot::Photo);
        }
        *self.media_path.borrow_mut() = Some(path);
        self.cut.set(Cut::default());
        if self.for_boot.get().is_some() {
            self.for_boot.set(Some(Boot::Own));
        }
        self.arrange_screen();
        // 영상은 길고 비율도 제각각이라 쓸 부분부터 고른다.
        if !(video && self.crop_media()) {
            self.convert_media();
        }
    }

    /// 쓸 부분과 구간을 고른다. 고르면 다시 바꾸고 참을 돌려준다.
    fn crop_media(&self) -> bool {
        let Some(path) = self.media_path.borrow().clone() else { return false };
        match cropper::choose(self.hwnd, &path, self.cut.get()) {
            Ok(Some(cut)) => {
                self.cut.set(cut);
                self.fit.set(Fit::Fill);
                self.convert_media();
                true
            }
            Ok(None) => false,
            Err(e) => {
                self.set_status(format!("{e:#}"));
                false
            }
        }
    }

    fn convert_media(&self) {
        for id in [TO_BACKGROUND, TO_PHOTO, TO_GIF, TO_BOOT, FILL, CONTAIN] {
            unsafe { let _ = InvalidateRect(Some(self.control(id)), None, false); }
        }
        let Some(path) = self.media_path.borrow().clone() else { return };
        let generation = self.media_generation.get() + 1;
        self.media_generation.set(generation);
        *self.media.borrow_mut() = None;
        self.frame.set(0);
        self.animate();
        self.update_send();
        self.set_progress(0.0);
        self.redraw(SCREEN);
        self.redraw(CARD);
        self.set_status("키보드 화면에 맞게 바꾸는 중입니다…");
        // 켤 때 화면은 자리와 상관없이 움직이는 파일이면 움직이게 한다.
        let moves = media::is_video(&path) || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
        let slot = if self.for_boot.get().is_none() { self.media_slot.get() } else if moves { Slot::Gif } else { Slot::Photo };
        let (fit, cut, poster) = (self.fit.get(), self.cut.get(), self.poster());
        std::thread::spawn(move || {
            poster.send(Event::Media(generation, guarded(|| media::load(&path, slot, fit, &cut))));
        });
    }

    fn send_media(&self) {
        let Some(media) = self.media.borrow().clone() else { return };
        if self.busy.get() || self.updater_open() {
            return;
        }
        let slot = self.media_slot.get();
        let time = if media.frames() > 1 { "프레임이 많으면 몇 분 걸립니다." } else { "몇 초 걸립니다." };
        let text = format!("지금 키보드의 '{}' 자리에 있는 그림을 새 그림으로 바꿉니다. 이전 그림은 되돌릴 수 없습니다.\n\n1. AULA 프로그램과 제조사 업데이터를 닫습니다.\n2. USB 모드에서 키보드 화면을 켜 둡니다.\n3. 확인을 누르고, 끝날 때까지 케이블을 빼지 마세요. {time}", slot.name());
        if self.message("키보드에 넣기", &text, MB_OKCANCEL | MB_ICONINFORMATION) != IDOK {
            return;
        }
        let root = self.root.clone();
        self.sending.set(true);
        self.begin("USB 연결을 확인하는 중입니다…", move |poster| Event::Sent(guarded(|| {
            let (blob, time) = panel::upload(slot, &media, &mut every_percent(poster))?;
            let kept = keep::save(&root, slot, &blob).inspect_err(|_| keep::forget(&root, slot)).err().map_or(String::new(), |e| format!(" 복원용으로 보관하지는 못했습니다: {e:#}"));
            Ok(format!("키보드에 넣고 내용까지 확인했습니다({}초).{kept}", time.as_secs()))
        })));
    }

    /// 고른 파일이 없을 때, 그 자리에 마지막으로 넣은 그림을 보여 준다.
    fn show_kept(&self) {
        let slot = self.media_slot.get();
        let generation = self.media_generation.get() + 1;
        self.media_generation.set(generation);
        *self.media.borrow_mut() = None;
        self.frame.set(0);
        self.animate();
        self.arrange_screen();
        if keep::slots(&self.root).contains(&slot) {
            let (root, poster) = (self.root.clone(), self.poster());
            std::thread::spawn(move || {
                poster.send(Event::Media(generation, guarded(|| keep::media(&root, slot))));
            });
        }
    }

    // ── 켤 때 나오는 화면 ──
    /// 화면 메뉴에서 쓰고 있는 파일. 켤 때 화면은 내 그림일 때만 파일을 쓴다.
    fn file(&self) -> Option<PathBuf> {
        if self.for_boot.get().is_some_and(|b| b != Boot::Own) { None } else { self.media_path.borrow().clone() }
    }

    /// 켤 때 나올 화면을 고르고 모습을 바로 보여 준다. 새로 고른 파일은 적용할 때 보관한다.
    fn choose_boot(&self, boot: Boot) {
        self.for_boot.set(Some(boot));
        if self.file().is_some() {
            self.convert_media();
        } else {
            if boot != Boot::Own || boot::has_own(&self.root) {
                self.model.borrow_mut().boot = boot;
            }
            self.media_generation.set(self.media_generation.get() + 1);
            *self.media.borrow_mut() = boot::media(&self.root, boot).map(Arc::new);
            self.frame.set(0);
            self.animate();
            self.set_status(if boot == Boot::Own && self.media.borrow().is_none() {
                "켤 때 나올 그림이나 GIF를 골라 주세요."
            } else {
                "키보드에 적용을 누르면 다음에 켤 때부터 나옵니다."
            });
        }
        self.arrange_screen();
    }

    /// 새로 고른 파일이 있으면 보관하고, 켤 때 화면을 포함한 지금 설정을 키보드에 넣는다.
    fn apply_boot(&self) {
        if self.file().is_some() {
            let Some(media) = self.media.borrow().clone() else { return };
            if let Err(e) = boot::save(&self.root, &media) {
                return self.error("고른 그림을 보관하지 못했습니다", &e);
            }
            *self.media_path.borrow_mut() = None;
            self.choose_boot(Boot::Own);
        }
        self.apply(false);
    }

    /// 메뉴에 따라 옮겨지는 버튼의 자리. 켤 때를 고르면 고를 것이 한 줄 펼쳐지고 그 아래가 밀린다.
    fn place(&self, id: i32, (x, y, w, h): Area) -> Area {
        if id == AUTOSTART {
            // 모든 메뉴의 왼쪽 아래. 아래쪽 버튼들과 높이를 맞춘다.
            return (x, if self.page.get() == Page::Keys { 738 } else { y }, w, h);
        }
        let down = if self.for_boot.get().is_some() && matches!(id, PICK | FILL | CONTAIN | CROP) { BOOT_DROP } else { 0 };
        (x, y + down, w, h)
    }

    /// 넣을 자리에 맞게 화면 메뉴의 버튼을 놓고, 쓰지 않는 것은 감춘다.
    fn arrange_screen(&self) {
        let boot = self.for_boot.get();
        set_text(self.control(SEND), if boot.is_some() { "키보드에 적용" } else { "키보드에 넣기" });
        for (id, only, _, area) in controls() {
            if only != MEDIA {
                continue;
            }
            let control = self.control(id);
            unsafe { let _ = InvalidateRect(Some(control), None, false); }
            let visible = match id {
                PICK => boot.is_none_or(|b| b == Boot::Own),
                FILL | CONTAIN | CROP => self.file().is_some(),
                _ if (BOOTS..BOOTS + 3).contains(&id) => boot.is_some(),
                _ => continue,
            };
            let r = self.theme.borrow().rect(self.place(id, area));
            unsafe {
                let _ = SetWindowPos(control, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = ShowWindow(control, if visible && self.page.get() == Page::Screen { SW_SHOWNA } else { SW_HIDE });
            }
        }
        self.update_send();
        self.redraw(CARD);
        self.redraw(SCREEN);
    }

    /// 보관한 그림을 키보드에 다시 넣는다. 업데이터로 복구한 뒤에는 저절로 묻는다.
    fn restore(&self, recovered: bool) {
        let slots = keep::slots(&self.root);
        if slots.is_empty() || self.busy.get() || self.updater_open() {
            return;
        }
        let names = keep::names(&slots);
        let first = if recovered { "업데이터에서 OK를 봤다면 키보드를 껐다 켜고, 새 화면이 나온 다음 다시 넣기를 누르세요." } else { "USB 모드에서 키보드 화면을 켜 두고 다시 넣기를 누르세요." };
        let text = format!("{first}\n\n이 편집기로 마지막에 넣은 그림({names})을 다시 넣습니다. 지금 그 자리에 있는 그림은 바뀝니다. GIF가 있으면 몇 분 걸립니다. AULA 프로그램은 닫고, 끝날 때까지 케이블을 빼지 마세요.");
        if ask(self.hwnd, "넣었던 그림을 다시 넣을까요?", &text, &["다시 넣기"]).is_none() {
            if recovered {
                self.set_status("나중에 다시 넣으려면 화면에서 '넣었던 그림 복원'을 누르세요.");
            }
            return;
        }
        let root = self.root.clone();
        self.begin("USB 연결을 확인하는 중입니다…", move |poster| Event::Sent(guarded(|| {
            let time = panel::restore(&root, &mut every_percent(poster))?;
            Ok(format!("{names} 그림을 다시 넣고 내용까지 확인했습니다({}초).", time.as_secs()))
        })));
    }

    /// 조명·절전 버튼 하나를 눌렀을 때.
    fn choose_key(&self, id: i32) {
        {
            let keys = &mut self.model.borrow_mut().keys;
            let at = |base: i32| (id - base) as u8;
            match id {
                EFFECT..BRIGHTNESS => keys.effect = at(EFFECT) + 1,
                BRIGHTNESS..SPEED => keys.brightness = at(BRIGHTNESS) + 1,
                SPEED..SLEEP => keys.speed = at(SPEED) + 1,
                SLEEP..RESPONSE => keys.sleep = Some(at(SLEEP)),
                _ => keys.response = Some(at(RESPONSE) + 1),
            }
        }
        self.update_send();
        for (id, only, ..) in controls() {
            if only == LIGHT {
                unsafe { let _ = InvalidateRect(Some(self.control(id)), None, false); }
            }
        }
    }

    fn key_selected(&self, id: i32) -> bool {
        let keys = self.model.borrow().keys;
        [Some(EFFECT + keys.effect as i32 - 1), Some(BRIGHTNESS + keys.brightness as i32 - 1), Some(SPEED + keys.speed as i32 - 1),
            keys.sleep.map(|v| SLEEP + v as i32), keys.response.map(|v| RESPONSE + v as i32 - 1)].contains(&Some(id))
    }

    fn send_keys(&self, what: &'static str, work: fn(&Keys) -> Result<()>) {
        let keys = self.model.borrow().keys;
        self.begin(&format!("{what} 설정을 키보드에 보내는 중입니다…"), move |_| Event::KeysSet(what, guarded(|| work(&keys))));
    }

    fn key_area(key: &keymap::Key) -> Area {
        (33 + (key.x - 32) * 112 / 100, 82 + (key.y - 34) * 9 / 10, key.w * 112 / 100, 30)
    }

    fn spot_area(spot: &keymap::Spot) -> Area {
        let at = |x: i32| 32 + x * 828 / keymap::BOARD_WIDTH;
        (at(spot.x), 364 + spot.y, at(spot.x + spot.w) - at(spot.x) - 4, spot.h - 4)
    }

    /// 고른 키가 지금 하는 일.
    fn key_bind(&self) -> Option<Bind> {
        let id = self.key.get();
        self.model.borrow().keymap.get(&id).copied().or_else(|| keymap::original(id))
    }

    fn keys_changed(&self) {
        *self.chrome.borrow_mut() = None;
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
    }

    fn bind_key(&self, bind: Option<Bind>) {
        let id = self.key.get();
        let bind = bind.filter(|b| keymap::original(id) != Some(*b));
        {
            let map = &mut self.model.borrow_mut().keymap;
            match bind {
                Some(bind) => map.insert(id, bind),
                None => map.remove(&id),
            };
        }
        self.keys_changed();
        self.set_status("아직 키보드에는 반영되지 않았습니다. 다 고른 뒤 키 설정 적용을 눌러 주세요.");
    }

    /// 고른 키에 묶을 매크로를 묻는다.
    fn choose_macro(&self) {
        let names: Vec<_> = self.model.borrow().macros.iter().enumerate().map(|(i, m)| m.title(i)).collect();
        let mut items: Vec<_> = names.iter().zip(MACROS..).map(|(name, id)| (id, name.as_str())).collect();
        items.push((MACROS + macros::MOST as i32, "매크로 만들기…"));
        tray_menu(self.hwnd, &items);
    }

    // ── 매크로 ──
    fn macro_area(i: usize) -> Area {
        (36, 36 + 50 * i as i32, 312, 44)
    }

    /// 목록에서 누른 칸. 마지막 칸은 새 매크로다.
    fn macro_hit(&self, x: i32, y: i32) -> Option<usize> {
        if self.page.get() != Page::Macro {
            return None;
        }
        let count = self.model.borrow().macros.len();
        (0..(count + 1).min(macros::MOST)).find(|i| self.theme.borrow().contains(Self::macro_area(*i), x, y))
    }

    fn select_macro(&self, i: usize) {
        self.macro_at.set(i);
        let name = self.model.borrow().macros.get(i).map(|m| m.name.clone()).unwrap_or_default();
        self.loading.set(true);
        set_text(self.control(MACRO_NAME), &name);
        self.loading.set(false);
        self.macro_changed();
    }

    fn macro_changed(&self) {
        self.update_send();
        self.redraw(SCREEN);
        self.redraw(CARD);
        for id in RECORD..=MORE {
            unsafe { let _ = InvalidateRect(Some(self.control(id)), None, false); }
        }
    }

    fn add_macro(&self) {
        let count = self.model.borrow().macros.len();
        if count < macros::MOST {
            self.model.borrow_mut().macros.push(Macro::default());
            self.select_macro(count);
        }
    }

    fn change_macro(&self, change: impl FnOnce(&mut Macro)) {
        if let Some(one) = self.model.borrow_mut().macros.get_mut(self.macro_at.get()) {
            change(one);
        }
        self.macro_changed();
    }

    fn record(&self) {
        if self.stop_recording() {
            return;
        }
        if self.model.borrow().macros.get(self.macro_at.get()).is_none() {
            self.add_macro();
        }
        let at = self.macro_at.get();
        let others: usize = self.model.borrow().macros.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, m)| m.steps.len()).sum();
        match recorder::listen(self.hwnd, WM_RECORD) {
            Ok(listener) => {
                *self.recording.borrow_mut() = Some((Recorder::new(macros::STEPS.saturating_sub(others), self.exact.get()), listener));
                set_text(self.control(RECORD), "녹화 끝");
                self.set_status("녹화 중입니다. 매크로로 만들 키를 차례로 누르고, 끝나면 마우스로 녹화 끝을 누르세요. 그동안 다른 프로그램에는 입력되지 않습니다.");
                self.macro_changed();
            }
            Err(e) => self.error("녹화를 시작하지 못했습니다", &e),
        }
    }

    fn on_recorded(&self, key: u8, down: bool) {
        let more = self.recording.borrow_mut().as_mut().is_none_or(|r| r.0.push(key, down, Instant::now()));
        if more {
            self.redraw(CARD);
        } else {
            self.stop_recording();
            self.set_status(format!("매크로를 넣을 자리가 다 찼습니다. 모두 더해 {}단계까지 녹화할 수 있습니다.", macros::STEPS));
        }
    }

    /// 녹화하던 중이면 끝내고 참을 돌려준다. 아무 키도 누르지 않았으면 전의 내용을 둔다.
    fn stop_recording(&self) -> bool {
        let Some((recorder, listener)) = self.recording.borrow_mut().take() else { return false };
        drop(listener);
        let steps = recorder.finish();
        set_text(self.control(RECORD), "녹화 시작");
        if steps.is_empty() {
            self.set_status("누른 키가 없어 매크로를 바꾸지 않았습니다.");
            self.macro_changed();
        } else {
            self.change_macro(|m| m.steps = steps);
            self.set_status("녹화했습니다. 키 설정에서 키를 고르고 매크로를 눌러 묶은 다음, 키 설정 적용을 누르세요.");
        }
        true
    }

    fn delete_macro(&self) {
        let at = self.macro_at.get();
        {
            let model = &mut *self.model.borrow_mut();
            if at >= model.macros.len() {
                return;
            }
            macros::remove(&mut model.macros, &mut model.keymap, at);
        }
        self.select_macro(at.saturating_sub(1));
        self.set_status("매크로를 지우고, 묶었던 키는 원래대로 돌렸습니다. 키 설정 적용을 눌러야 키보드에 반영됩니다.");
    }

    fn import_keys(&self) {
        match keymap::import(&keymap::aula_database()) {
            Ok((map, skipped)) => {
                let count = map.len();
                if !self.model.borrow().keymap.is_empty()
                    && self.message("AULA 설정 가져오기", "지금 화면의 키 설정을 AULA 프로그램의 설정으로 바꿀까요?", MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
                    return;
                }
                self.model.borrow_mut().keymap = map;
                self.keys_changed();
                let rest = if skipped > 0 { format!(" 매크로·마우스 등 {skipped}개는 지원하지 않아 뺐습니다.") } else { String::new() };
                self.set_status(format!("AULA 프로그램에서 바꾼 키 {count}개를 가져왔습니다.{rest}"));
            }
            Err(e) => self.error("가져오기 실패", &e),
        }
    }

    fn send_map(&self) {
        let (map, recorded) = { let m = self.model.borrow(); (m.keymap.clone(), m.macros.clone()) };
        if self.busy.get() {
            return;
        }
        self.begin("키 설정을 키보드에 보내는 중입니다…", move |_| Event::KeysSet("키", guarded(|| keyboard::set_keys(&map, &recorded))));
    }

    /// 설정대로 보내기를 시작하거나 멈춘다.
    fn feed(&self) {
        let live = self.model.borrow().live.clone();
        *self.feed.borrow_mut() = None;
        *self.report.borrow_mut() = None;
        if live.status {
            let poster = self.poster();
            *self.feed.borrow_mut() = Some(live::status(live.city, move |report| poster.send(Event::Status(report))));
        }
        self.live_changed();
        const PAGE: usize = 5;
        if self.busy.get() || self.page.get() != Page::Live {
            return;
        }
        let shown = self.model.borrow().layout.order.contains(&PAGE);
        self.set_status(match (self.model.borrow().live.status, shown) {
            (false, _) => "보내기를 껐습니다.",
            (true, true) => "키보드 홈에서 실시간을 누르면 보입니다.",
            (true, false) => "키보드 홈에 실시간 버튼이 빠져 있습니다. 홈 메뉴에서 실시간을 넣고 키보드에 적용하세요.",
        });
    }

    fn live_changed(&self) {
        if self.page.get() == Page::Live {
            self.redraw(CARD);
            for id in [STATUS_ON, MUSIC_ON, LAMP_ON, TITLE_ON] {
                unsafe { let _ = InvalidateRect(Some(self.control(id)), None, false); }
            }
        }
    }

    /// 설정대로 노래 제목을 보내기 시작하거나 멈춘다.
    fn show_title(&self) {
        *self.title.borrow_mut() = None;
        *self.title_state.borrow_mut() = None;
        if self.model.borrow().live.title {
            let poster = self.poster();
            *self.title.borrow_mut() = Some(title::start(move |state| poster.send(Event::Title(state))));
        }
        self.live_changed();
    }

    /// 움직일 것과 조명 색, 되돌릴 조명을 알려 준다.
    fn tune(&self) {
        let model = self.model.borrow();
        *self.tune.lock().unwrap() = music::Tuned { bars: model.live.music, light: model.live.lights(), color: music::color(model.live.bars).1, keys: model.keys };
    }

    fn play_bars(&self) {
        self.tune();
        let on = { let live = &self.model.borrow().live; live.music || live.lights() };
        if !on {
            *self.music.borrow_mut() = None;
            *self.music_state.borrow_mut() = None;
        } else if self.music.borrow().is_none() {
            let poster = self.poster();
            *self.music.borrow_mut() = Some(music::start(self.tune.clone(), move |state| poster.send(Event::Music(state))));
        }
        self.live_changed();
    }

    fn set_time(&self) {
        self.begin("키보드 시간을 맞추는 중입니다…", |_| Event::TimeSet(guarded(keyboard::sync_time)));
    }

    fn on_event(&self, event: Event) {
        match event {
            Event::Show => self.show(),
            Event::Deck(generation, event) => {
                if generation == self.deck_generation.get() {
                    self.on_signal(event);
                }
            }
            Event::Launched(name, Ok(done)) => {
                self.set_status(format!("{done}: {name}"));
                // 켜졌는지 꺼졌는지는 창을 닫아 둔 채로도 알아야 한다.
                if done.starts_with("마이크") {
                    tray_note(self.hwnd, done, &name);
                }
            }
            Event::Launched(name, Err(e)) => self.set_status(format!("{name} 실행 실패: {e:#}")),
            Event::Tile(slot, generation, result) => {
                if generation != self.generations[slot].get() {
                    return;
                }
                match result {
                    Ok(tile) => {
                        self.tiles.borrow_mut()[slot] = Some(tile);
                        *self.screen.borrow_mut() = None;
                        self.redraw(SCREEN);
                    }
                    Err(e) => self.set_status(format!("숫자패드 {} 버튼의 그림을 만들 수 없습니다: {e:#}", KEYS[slot])),
                }
            }
            Event::Progress(stage, percent) => {
                self.set_progress(percent);
                // 0은 아직 시작하지 않고 기다리는 중이다.
                self.set_status(if percent > 0.0 { format!("{stage} {percent:.0}%. 케이블을 빼지 마세요.") } else { format!("{stage}.") });
            }
            Event::Quick(result) => {
                self.set_busy(false);
                match result {
                    Ok(panel::Quick::ScreenOff) => return self.write_changes(false),
                    Ok(panel::Quick::NeedsScreenOff) => {
                        self.show();
                        let warning = match self.wrong_target() { none if none.is_empty() => none, wrong => format!("\n\n{wrong}") };
                        let text = format!("배열이나 테마처럼 화면이 켜진 동안에는 바꿀 수 없는 부분이 있습니다.\n\n적용 시작을 누른 다음, USB 모드에서 Fn+스페이스를 5초쯤 눌러 화면을 끄세요. 꺼지면 저절로 시작합니다. AULA 프로그램은 닫아 주세요.\n\n키보드와 다른 부분만 넣습니다. 넣어 둔 사진, GIF, 배경은 그대로입니다. 끝날 때까지 케이블을 빼지 마세요.{warning}");
                        if ask(self.hwnd, "이번에는 화면을 꺼야 합니다", &text, &["적용 시작"]).is_some() {
                            return self.write_changes(false);
                        }
                        self.set_status("키보드에 적용하지 않았습니다. 키보드는 그대로입니다.");
                    }
                    Ok(done) => {
                        self.set_progress(100.0);
                        let text = if done == panel::Quick::AlreadySame { "키보드에 이미 같은 화면이 들어 있습니다." } else { "버튼을 바꿨습니다. 바로 보이지 않으면 키보드에서 다른 화면에 갔다 오세요." };
                        // 화면을 켠 채로 넣으면 묻는 창이 없으므로 여기서 알린다.
                        let wrong = self.wrong_target();
                        self.set_status(if wrong.is_empty() { text.into() } else { format!("{text} {wrong}") });
                        self.show();
                    }
                    Err(e) => {
                        self.set_status("키보드에 적용하지 못했습니다.");
                        self.show();
                        self.error("키보드에 적용하지 못했습니다", &e);
                    }
                }
                self.connect();
            }
            Event::Applied(result) => {
                self.set_busy(false);
                if let Ok(isp::Outcome::VeryDifferent(bytes)) = result {
                    self.show();
                    // 제조사 업데이터는 127.6MB에 10분쯤 걸린다.
                    let text = format!("키보드에 든 화면이 L99의 화면과 많이 다릅니다. 아직 아무것도 바꾸지 않았습니다.\n\nAULA L99가 맞을 때만 계속하세요. {}MB를 넣고 {}분쯤 걸립니다. 넣어 둔 사진, GIF, 배경은 그대로입니다. 끝날 때까지 케이블을 빼지 마세요.", bytes / 1_000_000, (bytes / 12_760_000).max(1) + 1);
                    if ask(self.hwnd, "연결한 키보드가 AULA L99인가요?", &text, &["L99에 모두 넣기"]).is_some() {
                        return self.write_changes(true);
                    }
                    self.set_status("키보드에 적용하지 않았습니다. 키보드는 그대로입니다.");
                    return self.connect();
                }
                self.connect();
                match result {
                    Ok(outcome) => {
                        self.set_progress(100.0);
                        self.set_status(match outcome {
                            isp::Outcome::Written(bytes) => format!("바뀐 {:.1}MB를 넣고 내용까지 확인했습니다. 케이블을 뺐다 끼우면 새 화면이 나옵니다.", bytes as f64 / 1e6),
                            _ => "키보드에 이미 같은 화면이 들어 있습니다. 케이블을 뺐다 끼우면 화면이 켜집니다.".into(),
                        });
                        self.show();
                    }
                    Err(e) => {
                        self.set_status("키보드에 적용하지 못했습니다.");
                        self.show();
                        self.error("키보드에 적용하지 못했습니다", &e);
                    }
                }
            }
            Event::Prepared(result) => {
                self.set_busy(false);
                if let Err(e) = result.and_then(|exe| self.open_updater(&exe)) {
                    self.connect();
                    self.set_status("업데이터를 열지 못했습니다. 키보드는 그대로입니다.");
                    self.error("업데이터를 열지 못했습니다", &e);
                }
            }
            Event::Media(generation, result) => {
                if generation != self.media_generation.get() {
                    return;
                }
                match result {
                    Ok(media) => {
                        *self.media.borrow_mut() = Some(Arc::new(media));
                        if self.file().is_some() {
                            self.set_status("미리보기가 키보드에 들어갈 모습입니다.");
                        }
                    }
                    Err(e) => self.set_status(format!("{e:#}")),
                }
                self.animate();
                self.update_send();
                self.redraw(SCREEN);
                self.redraw(CARD);
            }
            Event::Sent(result) => {
                self.set_busy(false);
                let sent = self.sending.take();
                match result {
                    Ok(note) => {
                        if sent {
                            // 넣은 파일은 이제 그 자리의 그림이다.
                            *self.media_path.borrow_mut() = None;
                        }
                        if self.file().is_none() && self.for_boot.get().is_none() {
                            self.show_kept();
                        }
                        self.set_progress(100.0);
                        self.set_status(note);
                        self.redraw(CARD);
                    }
                    Err(e) => {
                        self.set_status("키보드에 넣기를 중단했습니다.");
                        self.message("키보드에 넣기 중단", &format!("{e:#}\n\n자동으로 다시 시도하지 않았습니다. 화면이 멈췄다면 키보드를 껐다 켠 뒤 다시 넣어 주세요."), MB_ICONERROR);
                    }
                }
            }
            Event::TimeSet(result) => {
                self.set_busy(false);
                match result {
                    Ok(()) => self.set_status("키보드 시간을 PC 시간으로 맞췄습니다."),
                    Err(e) => {
                        self.set_status("시간을 맞추지 못했습니다.");
                        self.error("시간 맞추기 실패", &e);
                    }
                }
            }
            Event::KeysSet(what, result) => {
                self.set_busy(false);
                if what == "키" {
                    // 창에는 결과만 띄우고 이유는 아래쪽에 적는다.
                    let (status, text, style) = match result {
                        Ok(()) => ("키 설정을 키보드에 보냈습니다.".into(), "변경됐습니다.", MB_ICONINFORMATION),
                        Err(e) => (format!("{e:#}"), "실패했습니다.", MB_ICONERROR),
                    };
                    self.set_status(status);
                    self.message("키 설정", text, style);
                    return;
                }
                match result {
                    Ok(()) => self.set_status(format!("{what} 설정을 키보드에 적용했습니다.")),
                    Err(e) => {
                        self.set_status(format!("{what} 설정을 적용하지 못했습니다."));
                        self.error("적용 실패", &e);
                    }
                }
            }
            Event::Status(report) => {
                // 끈 뒤에 늦게 온 것은 버린다.
                if self.feed.borrow().is_some() {
                    *self.report.borrow_mut() = Some(report);
                    self.live_changed();
                }
            }
            Event::Music(state) => {
                if self.music.borrow().is_some() {
                    *self.music_state.borrow_mut() = Some(state);
                    self.live_changed();
                }
            }
            Event::Title(state) => {
                if self.title.borrow().is_some() {
                    *self.title_state.borrow_mut() = Some(state);
                    self.live_changed();
                }
            }
            Event::UpdaterClosed => {
                self.updater.set(false);
                keyboard::pause(self.busy.get());
                self.connect();
                self.set_status("업데이터를 닫았습니다. 키보드를 껐다 켜서 새 화면이 나오는지 확인하세요. 실패해도 OK가 나올 수 있습니다.");
                if !keep::slots(&self.root).is_empty() {
                    self.show();
                    self.restore(true);
                }
            }
        }
    }

    // ── 창과 트레이 ──
    fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    fn add_tray(&self) {
        self.tray.set(tray(self.hwnd, WM_TRAY, true));
    }

    /// 창을 닫아도 키보드의 버튼이 계속 작동하도록 트레이에 남는다.
    fn close(&self) {
        if !self.tray.get() {
            return self.quit(); // 트레이 아이콘이 없으면 창을 다시 열 방법이 없다.
        }
        self.store();
        unsafe { let _ = ShowWindow(self.hwnd, SW_HIDE); }
        if !self.told.replace(true) {
            tray_note(self.hwnd, "바로가기 버튼은 계속 작동합니다", "창을 다시 열려면 이 아이콘을 누르고, 끝내려면 오른쪽 클릭 후 끝내기를 고르세요.");
        }
    }

    fn quit(&self) {
        if self.busy.get() {
            self.show();
            return self.set_status("키보드와 통신하는 중이라 끝낼 수 없습니다. 끝난 뒤 다시 해 주세요.");
        }
        if self.updater_open() {
            return self.show();
        }
        if !self.store() && ask(self.hwnd, "마지막에 바꾼 설정을 저장하지 못했습니다", "프로그램 폴더에 쓸 수 있는지 확인해 주세요. 지금 끝내면 그 내용은 사라집니다.", &["그래도 끝내기"]).is_none() {
            return;
        }
        self.disconnect();
        // 멈춘 막대와 음악 조명, 지난 노래의 제목이 키보드에 남지 않게 한다.
        for worker in [self.music.borrow_mut().take(), self.title.borrow_mut().take()].into_iter().flatten() {
            worker.finish();
        }
        tray(self.hwnd, WM_TRAY, false);
        unsafe { let _ = DestroyWindow(self.hwnd); }
    }

    fn command(&self, id: i32, code: u32) {
        let slot = self.selected.get();
        match id {
            MACRO_NAME => {
                if code == EN_CHANGE && !self.loading.get() {
                    let text = get_text(self.control(id));
                    if let Some(one) = self.model.borrow_mut().macros.get_mut(self.macro_at.get()) {
                        one.name = text;
                    }
                    self.redraw(SCREEN);
                } else if code == EN_SETFOCUS || code == EN_KILLFOCUS {
                    *self.chrome.borrow_mut() = None;
                    self.redraw(CARD);
                }
            }
            NAME | TARGET => {
                if code == EN_CHANGE && !self.loading.get() {
                    let text = get_text(self.control(id));
                    let mut model = self.model.borrow_mut();
                    let row = &mut model.rows[slot];
                    *(if id == NAME { &mut row.name } else { &mut row.target }) = text;
                    drop(model);
                    unsafe { SetTimer(Some(self.hwnd), TIMER_TILE + slot, 250, None) };
                } else if code == EN_SETFOCUS || code == EN_KILLFOCUS {
                    *self.chrome.borrow_mut() = None;
                    self.redraw(CARD);
                }
            }
            BROWSE => tray_menu(self.hwnd, &(KINDS..).zip(KIND_NAMES).collect::<Vec<_>>()),
            _ if (KINDS..KINDS + KIND_NAMES.len() as i32).contains(&id) => self.choose_kind((id - KINDS) as usize),
            BACKUP => tray_menu(self.hwnd, &[(EXPORT, "설정 내보내기…"), (IMPORT, "설정 가져오기…")]),
            EXPORT => self.export(),
            IMPORT => self.import(),
            GLYPH => self.choose_glyph(),
            IMAGE => self.choose_image(),
            RESET => self.set_icon(String::new()),
            TEST => {
                let row = self.model.borrow().rows[slot].clone();
                self.run(slot, row, true);
            }
            AUTOSTART => {
                let enable = !self.autostart.get();
                match desktop::start_with_windows(enable) {
                    Ok(()) => self.autostart.set(enable),
                    Err(e) => self.error("자동 시작을 바꾸지 못했습니다", &e),
                }
                unsafe { let _ = InvalidateRect(Some(self.control(AUTOSTART)), None, false); }
            }
            CONNECT if self.connected() => {
                self.disconnect();
                self.set_status("연결을 껐습니다. 숫자 키패드 예약이 해제되었습니다.");
            }
            CONNECT => {
                self.set_status(READY);
                self.connect();
            }
            APPLY | APPLY_ALL => self.apply(id == APPLY_ALL),
            PAGE_DECK => self.show_page(Page::Deck),
            PAGE_HOME => self.show_page(Page::Home),
            PAGE_THEME => self.show_page(Page::Theme),
            PAGE_SCREEN => self.show_page(Page::Screen),
            PAGE_LIGHT => self.show_page(Page::Light),
            EFFECT..SEND_LIGHT => self.choose_key(id),
            SEND_LIGHT => {
                self.tune();
                self.send_keys("조명", keyboard::set_light)
            }
            SEND_POWER => self.send_keys("절전·응답 속도", keyboard::set_power),
            PAGE_KEYS => self.show_page(Page::Keys),
            PAGE_LIVE => self.show_page(Page::Live),
            PAGE_MACRO => self.show_page(Page::Macro),
            RECORD => self.record(),
            UNDO => self.change_macro(Macro::undo),
            ERASE => self.change_macro(|m| m.steps.clear()),
            EXACT => {
                self.exact.set(!self.exact.get());
                self.macro_changed();
            }
            _ if (PLAY..PLAY + PLAYS.len() as i32).contains(&id) => self.change_macro(|m| m.play = PLAYS[(id - PLAY) as usize].0),
            LESS => self.change_macro(|m| m.times = m.times.saturating_sub(1).max(1)),
            MORE => self.change_macro(|m| m.times = m.times.saturating_add(1)),
            MACRO_DELETE => self.delete_macro(),
            KEY_MACRO => self.choose_macro(),
            _ if id == MACROS + macros::MOST as i32 => self.show_page(Page::Macro),
            _ if (MACROS..MACROS + macros::MOST as i32).contains(&id) => {
                let i = (id - MACROS) as u8;
                if self.model.borrow().macros.get(i as usize).is_some_and(|m| m.steps.is_empty()) {
                    self.set_status("이 매크로는 비어 있습니다. 매크로에서 먼저 녹화해 주세요.");
                } else {
                    self.bind_key(Some(Bind::Macro(i)));
                }
            }
            STATUS_ON => {
                self.model.borrow_mut().live.status ^= true;
                self.feed();
            }
            MUSIC_ON | LAMP_ON => {
                self.model.borrow_mut().live.switch(id == MUSIC_ON);
                self.play_bars();
                let (bars, light) = { let live = &self.model.borrow().live; (live.music, live.lights()) };
                self.set_status(match (id, bars, light) {
                    (MUSIC_ON, true, _) => "키보드 홈에서 음악을 누르면 막대가 보입니다.",
                    (MUSIC_ON, ..) => "막대를 멈춥니다.",
                    (_, _, true) => "소리가 나는 동안 키보드 조명이 음악에 맞춰 바뀝니다.",
                    _ => "조명을 조명 메뉴에서 고른 값으로 되돌립니다.",
                });
            }
            TITLE_ON => {
                let on = !self.model.borrow().live.title;
                self.model.borrow_mut().live.title = on;
                self.show_title();
                self.set_status(if on { "키보드 홈에서 음악을 누르면 제목이 보입니다. 보이지 않으면 바로가기의 키보드에 적용을 한 번 해 주세요." } else { "제목 보여 주기를 껐습니다." });
            }
            MUSIC_COLOR => tray_menu(self.hwnd, &(BAR_COLORS..).zip(music::COLORS.map(|c| c.0)).collect::<Vec<_>>()),
            _ if (BAR_COLORS..BAR_COLORS + music::COLORS.len() as i32).contains(&id) => {
                self.model.borrow_mut().live.bars = music::COLORS[(id - BAR_COLORS) as usize].1;
                self.tune();
                self.live_changed();
            }
            CITY => {
                let items: Vec<_> = std::iter::once("날씨 받지 않기").chain(weather::CITIES.iter().map(|c| c.0)).zip(CITIES..).map(|(name, id)| (id, name)).collect();
                tray_menu(self.hwnd, &items);
            }
            _ if (CITIES..=CITIES + weather::CITIES.len() as i32).contains(&id) => {
                let city = (id - CITIES).checked_sub(1).and_then(|i| weather::CITIES.get(i as usize)).map(|c| c.0.to_owned());
                {
                    let live = &mut self.model.borrow_mut().live;
                    live.status |= city.is_some();
                    live.city = city;
                }
                self.feed();
            }
            KEY_OFF => self.bind_key(Some(Bind::Off)),
            KEY_DEFAULT => self.bind_key(None),
            KEY_IMPORT => self.import_keys(),
            KEY_CLEAR => {
                self.model.borrow_mut().keymap.clear();
                self.keys_changed();
                self.set_status("모두 원래대로 돌렸습니다. 키 설정 적용을 눌러야 키보드에 반영됩니다.");
            }
            SEND_MAP | SEND_MACRO => self.send_map(),
            _ if (COLUMN..COLUMN + 3).contains(&id) => self.arrange(|layout| layout.columns = COLUMNS[(id - COLUMN) as usize]),
            _ if (BAR_BUTTON..BAR_BUTTON + 4).contains(&id) => self.arrange(|layout| layout.bar[(id - BAR_BUTTON) as usize] ^= true),
            HIDE => {
                let menu = self.menu.get();
                self.arrange(|layout| layout.order.retain(|i| *i != menu || menu == home::SETTINGS));
            }
            LAYOUT_RESET => self.arrange(|layout| *layout = Home::default()),
            THEME_RESET => {
                let pixel = self.model.borrow().theme.pixel;
                self.set_theme(if pixel { palette::Theme::dots() } else { Default::default() });
            }
            PIXEL => self.toggle_pixel(),
            PIXEL_FOLDER => self.open_pixel_folder(),
            _ if (VIEW..VIEW + VIEWS.len() as i32).contains(&id) => {
                self.view.set((id - VIEW) as usize);
                self.redraw(SCREEN);
                for i in 0..VIEWS.len() as i32 {
                    unsafe { let _ = InvalidateRect(Some(self.control(VIEW + i)), None, false); }
                }
            }
            PICK => self.choose_media(),
            TO_BOOT => {
                let now = self.model.borrow().boot;
                if self.for_boot.get().is_none() {
                    self.choose_boot(now);
                }
            }
            _ if (BOOTS..BOOTS + 3).contains(&id) => self.choose_boot(boot::CHOICES[(id - BOOTS) as usize].0),
            TO_BACKGROUND | TO_PHOTO | TO_GIF => {
                self.for_boot.set(None);
                self.media_slot.set(match id { TO_BACKGROUND => Slot::Background, TO_PHOTO => Slot::Photo, _ => Slot::Gif });
                if self.file().is_some() {
                    self.arrange_screen();
                    self.convert_media();
                } else {
                    self.show_kept();
                    self.set_status("");
                }
            }
            FILL | CONTAIN => {
                self.fit.set(if id == FILL { Fit::Fill } else { Fit::Contain });
                self.convert_media();
            }
            RESTORE => self.restore(false),
            CROP => { self.crop_media(); }
            TIME => self.set_time(),
            SEND if self.for_boot.get().is_some() => self.apply_boot(),
            SEND => self.send_media(),
            TRAY_OPEN => self.show(),
            TRAY_EXIT => self.quit(),
            _ => {}
        }
    }

    // ── 그리기 ──
    fn slot_area(&self, slot: usize) -> Area {
        let (x, y) = modern::slot_position(slot);
        (SCREEN.0 + x as i32, SCREEN.1 + y as i32, modern::TILE_W as i32, modern::TILE_H as i32)
    }

    fn slot_at(&self, x: i32, y: i32) -> Option<usize> {
        if self.page.get() != Page::Deck {
            return None;
        }
        (0..SLOTS).find(|s| self.theme.borrow().contains(self.slot_area(*s), x, y))
    }

    fn menu_area(&self, i: usize) -> Area {
        let model = self.model.borrow();
        let place = model.layout.order.iter().position(|menu| *menu == i).map(|at| model.layout.places()[at]);
        let (x, y, w, h) = place.unwrap_or_default();
        (SCREEN.0 + x as i32, SCREEN.1 + y as i32, w as i32, h as i32)
    }

    fn menu_at(&self, x: i32, y: i32) -> Option<usize> {
        if self.page.get() != Page::Home {
            return None;
        }
        self.model.borrow().layout.order.iter().copied().find(|i| self.theme.borrow().contains(self.menu_area(*i), x, y))
    }

    /// 안쪽 화면의 미리보기.
    fn theme_image(&self, name: &str) -> Result<RgbaImage> {
        let theme = self.model.borrow().theme;
        match name {
            _ if theme.pixel => scene::preview(&self.root, &theme, name),
            "clock" => clock::preview(&theme),
            _ => theme.image(name),
        }
    }

    fn compose_screen(&self) -> Result<RgbaImage> {
        let mut screen = self.theme_image("panel")?;
        for (slot, tile) in self.tiles.borrow().iter().enumerate() {
            if let Some(tile) = tile {
                let (x, y) = modern::slot_position(slot);
                l99::pixels::over(&mut screen, tile, x, y);
            }
        }
        Ok(screen)
    }

    /// 바뀌지 않는 배경(키보드 화면 틀, 편집 카드, 입력칸)을 부드러운 모서리로 그린다.
    fn compose_chrome(&self, w: i32, h: i32) -> RgbaImage {
        let theme = self.theme.borrow();
        let mut im = RgbaImage::from_pixel(w as u32, h as u32, Rgba([BG[0], BG[1], BG[2], 255]));
        let focus = unsafe { GetFocus() };
        let mut fill = |area: Area, radius: i32, color| {
            let r = theme.rect(area);
            let r = (r.left.max(0), r.top.max(0), r.right.min(w), r.bottom.min(h));
            if r.2 > r.0 && r.3 > r.1 {
                fill_rounded(&mut im, (r.0 as u32, r.1 as u32, (r.2 - r.0) as u32, (r.3 - r.1) as u32), theme.px(radius) as f32, color);
            }
        };
        fill((-NAV, 0, NAV, self.client().1), 0, PANEL);
        if self.page.get() == Page::Keys {
            fill((20, 72, 848, 230), 14, PANEL);
            fill((20, 354, 848, keymap::BOARD_HEIGHT + 16), 14, PANEL);
            let model = self.model.borrow();
            for key in &keymap::KEYS {
                let (x, y, w, h) = Self::key_area(key);
                if key.id == self.key.get() {
                    fill((x - 3, y - 3, w + 6, h + 6), 9, FG);
                    fill((x - 1, y - 1, w + 2, h + 2), 7, PANEL);
                }
                fill((x, y, w, h), 6, match model.keymap.get(&key.id) {
                    None => [45, 51, 71],
                    Some(Bind::Off) => [96, 44, 54],
                    Some(_) => ACCENT,
                });
            }
            let now = self.key_bind();
            for spot in keymap::board() {
                fill(Self::spot_area(&spot), 6, if now == Some(spot.bind) { ACCENT } else { [45, 51, 71] });
            }
            return im;
        }
        if matches!(self.page.get(), Page::Light | Page::Macro) {
            fill((20, 20, 344, 504), 14, PANEL);
        } else {
            fill((20, 20, 344, 504), 18, EDGE);
            fill((21, 21, 342, 502), 17, [0, 0, 0]);
        }
        fill(CARD, 14, PANEL);
        if self.page.get() == Page::Light {
            let chosen = self.model.borrow().keys.color;
            for (i, color) in LIGHTS.iter().enumerate() {
                let (x, y, w, h) = Self::swatch_area(0, i);
                if *color == chosen {
                    fill((x - 4, y - 4, w + 8, h + 8), 21, FG);
                    fill((x - 2, y - 2, w + 4, h + 4), 19, PANEL);
                }
                match color {
                    Some(color) => fill((x, y, w, h), 17, *color),
                    // 여러 색: 무지개 띠
                    None => [[255, 85, 85], [255, 204, 68], [68, 221, 119], [85, 136, 255]].iter().zip(0..)
                        .for_each(|(c, n)| fill((x + 4 * n, y + 4 * n, w - 8 * n, h - 8 * n), 17 - 4 * n, *c)),
                }
            }
        }
        if self.page.get() == Page::Theme {
            let chosen = self.model.borrow().theme;
            for (line, (_, colors)) in SWATCHES.iter().enumerate() {
                for (i, color) in colors.iter().enumerate() {
                    let (x, y, w, h) = Self::swatch_area(line, i);
                    let selected = *color == [chosen.accent, chosen.card, chosen.background][line];
                    if selected {
                        fill((x - 4, y - 4, w + 8, h + 8), 21, FG);
                        fill((x - 2, y - 2, w + 4, h + 4), 19, PANEL);
                    }
                    fill((x, y, w, h), 17, EDGE);
                    fill((x + 1, y + 1, w - 2, h - 2), 16, *color);
                }
            }
        }
        let fields: &[(i32, Area)] = match self.page.get() {
            Page::Deck => &[(NAME, (416, 178, 432, 36)), (TARGET, (416, 250, 330, 36))],
            Page::Macro => &[(MACRO_NAME, (416, 140, 432, 36))],
            _ => &[],
        };
        for &(id, area) in fields {
            fill(area, 8, if focus == self.control(id) { ACCENT } else { EDGE });
            fill((area.0 + 1, area.1 + 1, area.2 - 2, area.3 - 2), 7, FIELD);
        }
        im
    }

    fn paint(&self, dc: HDC, w: i32, h: i32) {
        let chrome = self.chrome.borrow_mut().take().filter(|c| c.dimensions() == (w as u32, h as u32));
        let chrome = chrome.unwrap_or_else(|| self.compose_chrome(w, h));
        blit(dc, &chrome, RECT { left: 0, top: 0, right: w, bottom: h });
        *self.chrome.borrow_mut() = Some(chrome);
        match self.page.get() {
            Page::Deck => self.paint_deck(dc),
            Page::Home => self.paint_home(dc),
            Page::Theme => self.paint_theme(dc),
            Page::Screen => self.paint_screen(dc),
            Page::Light => self.paint_light(dc),
            Page::Keys => self.paint_keys(dc),
            Page::Live => self.paint_live(dc),
            Page::Macro => self.paint_macro(dc),
        }
        let theme = self.theme.borrow();
        theme.text(dc, Font::Body, FG, self.below(STATUS), &self.status.borrow(), DT_WORDBREAK);
        let bar = theme.rect(self.below(PROGRESS));
        fill(dc, bar, PANEL);
        let width = ((bar.right - bar.left) as f64 * self.progress.get() / 100.0) as i32;
        fill(dc, RECT { right: bar.left + width, ..bar }, ACCENT);
    }

    fn paint_home(&self, dc: HDC) {
        let icon = self.icon();
        let home = self.home.borrow_mut().take().map(Ok).unwrap_or_else(|| self.compose_home());
        let theme = self.theme.borrow();
        theme.text(dc, Font::Title, FG, (396, 22, 472, 36), "홈 메뉴", DT_LEFT);
        theme.text(dc, Font::Body, MUTED, (396, 62, 472, 24), "키보드 첫 화면의 버튼을 고르고 배열합니다.", DT_LEFT);
        theme.text(dc, Font::Bold, FG, (416, 118, 432, 26), MENU[self.menu.get()], DT_LEFT);
        theme.text(dc, Font::Small, MUTED, (540, 118, 308, 26), "왼쪽 화면에서 끌어서 순서를 바꿉니다", DT_RIGHT);
        theme.text(dc, Font::Small, MUTED, (416, 148, 170, 20), "한 줄에", DT_LEFT);
        theme.text(dc, Font::Small, MUTED, (608, 148, 240, 20), "아래 막대", DT_LEFT);
        let hidden = self.model.borrow().layout.hidden();
        let note = if hidden.is_empty() { "빼 둔 버튼이 없습니다" } else { "빼 둔 버튼 · 누르면 홈에 넣습니다" };
        theme.text(dc, Font::Small, MUTED, (416, 212, 432, 20), note, DT_LEFT);
        for (n, menu) in hidden.iter().enumerate() {
            let look = Look { text: MENU[*menu].into(), back: PANEL, primary: false, selected: false, check: None, pressed: false, disabled: false, focused: false };
            theme.button(dc, theme.rect(Self::hidden_area(n)), &look);
        }
        theme.text(dc, Font::Small, MUTED, (416, 298, 432, 20), &icon_kind(&icon, "아이콘 · 기본"), DT_LEFT);
        theme.text(dc, Font::Small, MUTED, IMAGE_HINT, IMAGE_HINT_TEXT, DT_LEFT);
        match home {
            Ok(home) => {
                blit(dc, &home, theme.rect(SCREEN));
                let (x, y, w, h) = self.menu_area(self.menu.get());
                outline(dc, theme.rect((x - 2, y - 2, w + 4, h + 4)), theme.px(24), theme.px(2), ACCENT);
                *self.home.borrow_mut() = Some(home);
            }
            Err(e) => theme.text(dc, Font::Body, MUTED, DROP_HINT, &format!("{e:#}"), DT_WORDBREAK),
        }
    }

    fn compose_view(&self) -> Result<RgbaImage> {
        match VIEWS[self.view.get()] {
            "home" => self.compose_home(),
            "panel" => self.compose_screen(),
            name => self.theme_image(name),
        }
    }

    fn paint_theme(&self, dc: HDC) {
        let view = self.compose_view();
        let theme = self.theme.borrow();
        theme.text(dc, Font::Title, FG, (396, 22, 472, 36), "테마", DT_LEFT);
        theme.text(dc, Font::Body, MUTED, (396, 62, 472, 24), "키보드 화면 전체를 바꿉니다.", DT_LEFT);
        for (line, (name, _)) in SWATCHES.iter().enumerate() {
            theme.text(dc, Font::Small, MUTED, (416, 114 + 68 * line as i32, 432, 20), name, DT_LEFT);
        }
        theme.text(dc, Font::Small, MUTED, (416, 320, 432, 20), "미리 보기", DT_LEFT);
        theme.text(dc, Font::Small, MUTED, (396, 412, 472, 36), "홈 화면의 배경은 '화면'에서 넣은 그림이 그대로 보입니다. 숫자와 상태는 키보드가 채웁니다.", DT_WORDBREAK);
        match view {
            Ok(view) => blit(dc, &view, theme.rect(SCREEN)),
            Err(e) => theme.text(dc, Font::Body, MUTED, DROP_HINT, &format!("{e:#}"), DT_WORDBREAK),
        }
    }

    fn paint_keys(&self, dc: HDC) {
        let map = self.model.borrow().keymap.clone();
        let theme = self.theme.borrow();
        theme.text(dc, Font::Title, FG, (20, 14, 200, 34), "키 설정", DT_LEFT);
        theme.text(dc, Font::Body, MUTED, (20, 48, 848, 20), "① 내 키보드에서 바꿀 키를 누르세요. 노란 키는 바꾼 키, 붉은 키는 사용하지 않는 키입니다.", DT_LEFT);
        for key in &keymap::KEYS {
            let (text, color) = match map.get(&key.id) {
                None => (key.label.to_owned(), FG),
                Some(Bind::Off) => (key.label.to_owned(), MUTED),
                Some(bind) => (bind.short(), [30, 26, 10]),
            };
            let (x, y, w, h) = Self::key_area(key);
            theme.text(dc, Font::Small, color, (x - 4, y, w + 8, h), &text, DT_CENTER);
        }
        let id = self.key.get();
        let now = map.get(&id).map_or("원래 기능".into(), |b| match b {
            Bind::Macro(i) => self.model.borrow().macros.get(*i as usize).map_or(b.name(), |m| format!("매크로 · {}", m.title(*i as usize))),
            _ => b.name(),
        });
        theme.text(dc, Font::Bold, FG, (20, 306, 510, 24), &format!("{}  →  {now}", keymap::label(id)), DT_LEFT);
        theme.text(dc, Font::Body, MUTED, (20, 330, 510, 20), "② 아래 전체 키보드에서 새 기능을 누르세요.", DT_LEFT);
        for spot in keymap::board() {
            let (x, y, w, h) = Self::spot_area(&spot);
            let color = if self.key_bind() == Some(spot.bind) { [30, 26, 10] } else { FG };
            theme.text(dc, Font::Small, color, (x - 2, y, w + 4, h), spot.label(), DT_CENTER);
        }
        let note = if keymap::without_fn(&self.model.borrow().keymap) {
            "Fn으로 쓰는 키가 없어 Fn+스페이스 같은 Fn 조합이 안 될 수 있습니다. 아래 키보드의 Fn을 다른 키에 넣어 두세요."
        } else {
            "적용하면 키보드의 키 설정과 매크로가 모두 이 화면의 내용으로 바뀝니다. AULA 프로그램을 켜면 그쪽 설정으로 다시 바뀔 수 있습니다."
        };
        theme.text(dc, Font::Small, MUTED, (20, 666, 350, 62), note, DT_WORDBREAK);
    }

    fn paint_macro(&self, dc: HDC) {
        let model = self.model.borrow().clone();
        let theme = self.theme.borrow();
        let at = self.macro_at.get();
        theme.text(dc, Font::Title, FG, (396, 22, 472, 36), "매크로", DT_LEFT);
        theme.text(dc, Font::Body, MUTED, (396, 62, 472, 24), "차례로 누른 키를 녹화해 키 하나로 다시 입력합니다.", DT_LEFT);
        let small = |macros: &Macro, i: usize| {
            let keys: Vec<_> = model.keymap.iter().filter(|(_, b)| **b == Bind::Macro(i as u8)).map(|(id, _)| keymap::label(*id)).collect();
            if macros.steps.is_empty() { "비어 있음".into() } else if keys.is_empty() { "묶은 키 없음".into() } else { keys.join(", ") }
        };
        for i in 0..(model.macros.len() + 1).min(macros::MOST) {
            let (x, y, w, h) = Self::macro_area(i);
            let one = model.macros.get(i);
            let look = Look { text: if one.is_none() { "+  새 매크로".into() } else { String::new() }, back: PANEL, primary: false, selected: one.is_some() && i == at, check: None, pressed: false, disabled: false, focused: false };
            theme.button(dc, theme.rect((x, y, w, h)), &look);
            if let Some(one) = one {
                theme.text(dc, Font::Body, if i == at { ACCENT } else { FG }, (x + 14, y, 168, h), &one.title(i), DT_LEFT);
                theme.text(dc, Font::Small, MUTED, (x + 182, y, w - 196, h), &small(one, i), DT_RIGHT);
            }
        }
        theme.text(dc, Font::Small, MUTED, (416, 116, 432, 20), "이름", DT_LEFT);
        let recording = self.recording.borrow();
        let empty = Macro::default();
        let one = model.macros.get(at).unwrap_or(&empty);
        let steps = recording.as_ref().map_or(&one.steps[..], |r| r.0.steps());
        let length: u64 = steps.iter().map(|s| s.wait as u64).sum();
        let head = match (recording.is_some(), steps.len()) {
            (true, n) => format!("● 녹화 중 · {n}단계"),
            (false, 0) => "녹화한 키가 없습니다".into(),
            (false, n) => format!("{n}단계 · {:.1}초", length as f64 / 1000.0),
        };
        theme.text(dc, Font::Small, if recording.is_some() { ACCENT } else { MUTED }, (416, 226, 432, 20), &head, DT_LEFT);
        // 길면 마지막에 누른 쪽을 보여 준다.
        let text = macros::text(steps);
        let cut = text.chars().count().saturating_sub(150);
        let text = if cut > 0 { format!("… {}", text.chars().skip(cut).collect::<String>()) } else { text };
        theme.text(dc, Font::Small, FG, (416, 248, 432, 56), &text, DT_WORDBREAK);
        theme.text(dc, Font::Small, MUTED, (416, 308, 432, 20), "키를 눌렀을 때", DT_LEFT);
        if one.play == Play::Times {
            theme.text(dc, Font::Small, FG, (600, 370, 148, 20), &format!("{}번 반복", one.times), DT_RIGHT);
        }
        theme.text(dc, Font::Small, MUTED, (396, 408, 472, 40), "녹화한 뒤 키 설정에서 바꿀 키를 고르고 매크로를 누르면 묶입니다. 키보드에 저장되므로 편집기를 꺼도 됩니다. 비밀번호는 녹화하지 마세요.", DT_WORDBREAK);
    }

    fn paint_live(&self, dc: HDC) {
        let view = self.theme_image("live");
        let live = self.model.borrow().live.clone();
        let report = self.report.borrow();
        let theme = self.theme.borrow();
        theme.text(dc, Font::Title, FG, (396, 22, 472, 36), "실시간", DT_LEFT);
        theme.text(dc, Font::Body, MUTED, (396, 62, 472, 24), "PC의 상태와 날씨, 음악에 맞춘 막대를 키보드 화면에 보냅니다.", DT_LEFT);
        theme.text(dc, Font::Bold, FG, (416, 116, 330, 24), "PC 상태", DT_LEFT);
        let (text, color) = match report.as_ref() {
            _ if !live.status => ("꺼져 있습니다".into(), MUTED),
            None => ("PC 상태를 읽는 중입니다…".into(), MUTED),
            Some(live::Report { sent: Err(e), .. }) => (e.clone(), ACCENT),
            Some(live::Report { load: Load { cpu, cpu_heat, gpu, gpu_heat }, .. }) => (format!("CPU {cpu}% · {cpu_heat}℃     GPU {gpu}% · {gpu_heat}℃"), GREEN),
        };
        theme.text(dc, Font::Small, color, (416, 142, 330, 36), &text, DT_WORDBREAK);
        theme.text(dc, Font::Bold, FG, (416, 190, 330, 24), &live.city.as_ref().map_or("날씨".into(), |c| format!("날씨 · {c}")), DT_LEFT);
        let (text, color) = match report.as_ref().and_then(|r| r.weather.as_ref()) {
            _ if live.city.is_none() => ("지역을 고르면 30분마다 받아 옵니다".into(), MUTED),
            _ if !live.status => ("PC 상태 보내기를 켜면 함께 보냅니다".into(), MUTED),
            None => ("날씨를 받는 중입니다…".into(), MUTED),
            Some(Err(e)) => (e.clone(), ACCENT),
            Some(Ok(w)) => (format!("{} {}℃ (최고 {} · 최저 {}) · 습도 {}%", SKIES[w.sky as usize], w.now, w.high, w.low, w.humidity), GREEN),
        };
        theme.text(dc, Font::Small, color, (416, 216, 330, 36), &text, DT_WORDBREAK);
        theme.text(dc, Font::Bold, FG, (416, 264, 236, 24), &if live.lights() { format!("음악 막대 · 조명 {}", music::color(live.bars).0) } else { "음악 막대와 조명".into() }, DT_LEFT);
        let (text, color) = match self.music_state.borrow().as_ref() {
            _ if !live.music && !live.lights() => ("꺼져 있습니다".into(), MUTED),
            None | Some(music::State::Waiting) => ("PC에서 소리가 나기를 기다립니다".into(), MUTED),
            Some(music::State::Playing) => (match (live.music, live.lights()) {
                (true, true) => "막대와 조명이 소리에 맞춰 움직입니다",
                (true, false) => "막대만 소리에 맞춰 움직입니다",
                _ => "조명만 소리에 맞춰 움직입니다",
            }.into(), GREEN),
            Some(music::State::Stuck(e) | music::State::Failed(e)) => (e.clone(), ACCENT),
        };
        theme.text(dc, Font::Small, color, (416, 290, 236, 36), &text, DT_WORDBREAK);
        theme.text(dc, Font::Bold, FG, (416, 338, 310, 24), "노래 제목", DT_LEFT);
        let (text, color) = match self.title_state.borrow().as_ref() {
            _ if !live.title => ("음악 화면에 지금 노래의 제목과 가수를 보여 줍니다".into(), MUTED),
            None | Some(title::State::Waiting) => ("노래가 나오기를 기다립니다".into(), MUTED),
            Some(title::State::Showing(name)) => (name.clone(), GREEN),
            Some(title::State::Failed(e)) => (e.clone(), ACCENT),
        };
        theme.text(dc, Font::Small, color, (416, 364, 330, 36), &text, DT_WORDBREAK);
        theme.text(dc, Font::Small, MUTED, (396, 404, 472, 54), "유선(USB) 연결이고 편집기가 켜져 있는 동안에만 보냅니다. 키보드는 영하의 기온을 표시하지 못해 0으로 나옵니다. AULA 프로그램과 함께 쓰면 값이 서로 바뀝니다. 날씨 제공: Open-Meteo.com", DT_WORDBREAK);
        match view {
            Ok(view) => blit(dc, &view, theme.rect(SCREEN)),
            Err(e) => theme.text(dc, Font::Body, MUTED, DROP_HINT, &format!("{e:#}"), DT_WORDBREAK),
        }
    }

    fn paint_light(&self, dc: HDC) {
        let theme = self.theme.borrow();
        theme.text(dc, Font::Title, FG, (396, 22, 472, 36), "조명과 절전", DT_LEFT);
        theme.text(dc, Font::Body, MUTED, (396, 62, 472, 24), "키보드 불빛과 절전 시간, 키 응답 속도를 바꿉니다.", DT_LEFT);
        for (x, y, name) in [(36, 34, "조명 효과"), (416, 114, "조명 색"), (416, 184, "밝기"), (648, 184, "속도"), (416, 250, "절전 시간"), (416, 316, "응답 속도")] {
            theme.text(dc, Font::Small, MUTED, (x, y, 200, 20), name, DT_LEFT);
        }
        theme.text(dc, Font::Small, MUTED, (416, 376, 432, 20), "1이 가장 빠릅니다. 글자가 두 번씩 입력되면 숫자를 올리세요.", DT_LEFT);
        theme.text(dc, Font::Small, MUTED, (396, 412, 472, 36), "유선(USB) 연결에서만 적용됩니다. 키보드의 현재 값은 읽어 올 수 없어, 여기서 마지막으로 고른 값을 보여 줍니다.", DT_WORDBREAK);
    }

    fn paint_screen(&self, dc: HDC) {
        let theme = self.theme.borrow();
        let media = self.media.borrow().clone();
        theme.text(dc, Font::Title, FG, (396, 22, 472, 36), "키보드 화면", DT_LEFT);
        theme.text(dc, Font::Body, MUTED, (396, 62, 472, 24), "배경, 사진 액자, GIF, 켤 때 나오는 화면을 바꿉니다.", DT_LEFT);
        let path = self.file();
        let name = path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let detail = match media.as_deref() {
            Some(Media::Gif { frames, delay }) => format!("{}프레임 · {:.1}초", frames.len(), frames.len() as f64 * *delay as f64 / 1000.0),
            Some(Media::Image(_)) => "이미지".into(),
            None => "PNG, JPG, BMP, WebP, GIF, MP4".into(),
        };
        let now = self.model.borrow().boot;
        let boot_name = boot::CHOICES.iter().find(|c| c.0 == now).map_or("", |c| c.1);
        // 켤 때 화면은 장수와 길이를 키보드가 정한다.
        let boot = self.for_boot.get();
        let (empty, detail) = match boot {
            Some(Boot::Own) if path.is_none() && media.is_some() => ("보관한 내 그림", "키보드를 켤 때 한 번 나옵니다.".into()),
            None if path.is_none() && media.is_some() => ("마지막으로 넣은 그림", detail),
            Some(Boot::Own) | None => ("파일을 골라 주세요", detail),
            Some(_) => (boot_name, "키보드를 켤 때 한 번 나옵니다.".into()),
        };
        let down = if boot.is_some() { BOOT_DROP } else { 0 };
        theme.text(dc, Font::Small, MUTED, (416, 122, 432, 20), "넣을 자리", DT_LEFT);
        if boot.is_some() {
            theme.text(dc, Font::Small, MUTED, (416, 190, 432, 20), "켤 때 나올 화면", DT_LEFT);
        }
        theme.text(dc, Font::Bold, FG, (416, 198 + down, 306, 26), name.as_deref().unwrap_or(empty), DT_LEFT);
        theme.text(dc, Font::Small, MUTED, (416, 226 + down, 306, 20), &detail, DT_LEFT);
        if path.is_some() {
            theme.text(dc, Font::Small, MUTED, (416, 260 + down, 432, 20), "크기 맞춤", DT_LEFT);
        }
        let kept = keep::slots(&self.root);
        if !kept.is_empty() && boot.is_none() {
            theme.text(dc, Font::Small, MUTED, (416, 368, 432, 20), &format!("복원할 수 있는 그림: {}", keep::names(&kept)), DT_LEFT);
        }
        if boot.is_none() {
            theme.text(dc, Font::Small, MUTED, (416, 346, 432, 20), &format!("켤 때 나오는 화면: {boot_name}"), DT_LEFT);
        }
        match media {
            Some(media) => blit(dc, &media.preview(self.frame.get()), theme.rect(SCREEN)),
            None if boot == Some(Boot::Stock) => theme.text(dc, Font::Body, MUTED, DROP_HINT, "제조사의 로고가 나옵니다.", DT_CENTER),
            None if path.is_none() => theme.text(dc, Font::Body, MUTED, DROP_HINT, "이미지, GIF, 영상을 여기에 끌어 놓으세요.", DT_CENTER),
            None => {}
        }
    }

    fn paint_deck(&self, dc: HDC) {
        let screen = self.screen.borrow_mut().take().or_else(|| self.compose_screen().ok());
        let theme = self.theme.borrow();
        if let Some(screen) = &screen {
            blit(dc, screen, theme.rect(SCREEN));
        }
        *self.screen.borrow_mut() = screen;

        let slot = self.selected.get();
        let (x, y, sw, sh) = self.slot_area(slot);
        outline(dc, theme.rect((x - 2, y - 2, sw + 4, sh + 4)), theme.px(24), theme.px(2), ACCENT);

        let (state, color) = match (self.connected(), self.deck_open.get()) {
            (true, true) => ("●  바로가기 모드", GREEN),
            (true, false) => ("●  연결됨 · 대기 중", ACCENT),
            _ => ("●  연결 꺼짐", MUTED),
        };
        theme.text(dc, Font::Title, FG, (396, 22, 472, 36), "L99 KR Firmware With RUST", DT_LEFT);
        theme.text(dc, Font::Body, color, (396, 62, 472, 24), state, DT_LEFT);

        let (name, icon) = { let m = self.model.borrow(); (m.rows[slot].name.trim().to_owned(), m.rows[slot].icon.clone()) };
        let heading = if name.is_empty() { format!("{}번째 버튼", slot + 1) } else { name };
        theme.text(dc, Font::Bold, FG, (416, 118, 320, 26), &heading, DT_LEFT);
        theme.text(dc, Font::Small, MUTED, (728, 118, 120, 26), &format!("숫자패드 {}", KEYS[slot]), DT_RIGHT);
        theme.text(dc, Font::Small, MUTED, (416, 154, 432, 20), "이름", DT_LEFT);
        theme.text(dc, Font::Small, MUTED, (416, 226, 432, 20), "실행 대상 (파일, 웹 주소, 단축키, 문구)", DT_LEFT);
        let kind = icon_kind(&icon, "아이콘 · 자동 (실행 대상의 아이콘)");
        theme.text(dc, Font::Small, MUTED, (416, 298, 432, 20), &kind, DT_LEFT);
        theme.text(dc, Font::Small, MUTED, IMAGE_HINT, IMAGE_HINT_TEXT, DT_LEFT);
    }

    fn draw_button(&self, item: &DRAWITEMSTRUCT) {
        let id = item.CtlID as i32;
        let state = |flag: ODS_FLAGS| item.itemState.0 & flag.0 != 0;
        let look = Look {
            text: get_text(item.hwndItem),
            back: if on_panel(id) { PANEL } else { BG },
            primary: matches!(id, APPLY | SEND | SEND_LIGHT | SEND_MAP | SEND_MACRO),
            selected: match id {
                PAGE_DECK => self.page.get() == Page::Deck,
                PAGE_HOME => self.page.get() == Page::Home,
                PAGE_THEME => self.page.get() == Page::Theme,
                PAGE_SCREEN => self.page.get() == Page::Screen,
                PAGE_LIGHT => self.page.get() == Page::Light,
                PAGE_KEYS => self.page.get() == Page::Keys,
                PAGE_LIVE => self.page.get() == Page::Live,
                PAGE_MACRO => self.page.get() == Page::Macro,
                RECORD => self.recording.borrow().is_some(),
                EXACT => self.exact.get(),
                _ if (PLAY..PLAY + PLAYS.len() as i32).contains(&id) => self.model.borrow().macros.get(self.macro_at.get()).is_some_and(|m| m.play == PLAYS[(id - PLAY) as usize].0),
                STATUS_ON => self.model.borrow().live.status,
                MUSIC_ON => self.model.borrow().live.music,
                LAMP_ON => self.model.borrow().live.lights(),
                TITLE_ON => self.model.borrow().live.title,
                EFFECT..SEND_LIGHT => self.key_selected(id),
                _ if (COLUMN..COLUMN + 3).contains(&id) => self.model.borrow().layout.columns == COLUMNS[(id - COLUMN) as usize],
                _ if (BAR_BUTTON..BAR_BUTTON + 4).contains(&id) => self.model.borrow().layout.bar[(id - BAR_BUTTON) as usize],
                _ if (VIEW..VIEW + VIEWS.len() as i32).contains(&id) => self.view.get() == (id - VIEW) as usize,
                TO_BOOT => self.for_boot.get().is_some(),
                _ if (BOOTS..BOOTS + 3).contains(&id) => self.for_boot.get() == Some(boot::CHOICES[(id - BOOTS) as usize].0),
                _ if self.for_boot.get().is_some() && matches!(id, TO_BACKGROUND | TO_PHOTO | TO_GIF) => false,
                TO_BACKGROUND => self.media_slot.get() == Slot::Background,
                TO_PHOTO => self.media_slot.get() == Slot::Photo,
                TO_GIF => self.media_slot.get() == Slot::Gif,
                FILL => self.fit.get() == Fit::Fill,
                CONTAIN => self.fit.get() == Fit::Contain,
                PIXEL => self.model.borrow().theme.pixel,
                _ => false,
            },
            check: (id == AUTOSTART).then(|| self.autostart.get()),
            pressed: state(ODS_SELECTED),
            disabled: state(ODS_DISABLED),
            focused: state(ODS_FOCUS) && !state(ODS_NOFOCUSRECT),
        };
        self.theme.borrow().button(item.hDC, item.rcItem, &look);
    }

    fn relayout(&self) {
        let theme = Theme::new(fit_client(self.hwnd, WINDOW, self.client()));
        for (id, _, _, area) in controls() {
            let r = theme.rect(self.place(id, area));
            let control = self.control(id);
            unsafe {
                let _ = SetWindowPos(control, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                SendMessageW(control, WM_SETFONT, Some(WPARAM(theme.font(Font::Body).0 as usize)), Some(LPARAM(1)));
            }
        }
        // 이전 글꼴은 컨트롤이 새 글꼴을 받은 뒤에 해제된다.
        let old = self.theme.replace(theme);
        drop(old);
        *self.chrome.borrow_mut() = None;
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
    }

    fn on_message(&self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match msg {
            WM_EVENT => self.on_event(*unsafe { Box::from_raw(lparam.0 as *mut Event) }),
            WM_TRAY => match lparam.0 as u32 {
                WM_LBUTTONUP => self.show(),
                WM_RBUTTONUP => tray_menu(self.hwnd, &[(TRAY_OPEN, "열기"), (TRAY_EXIT, "끝내기")]),
                _ => {}
            },
            WM_RECORD if self.catching.borrow().is_some() => self.on_caught(wparam.0 as u8, lparam.0 != 0),
            WM_RECORD => self.on_recorded(wparam.0 as u8, lparam.0 != 0),
            // 다른 창으로 넘어가면 그 창에 입력할 수 있게 녹화를 끝낸다.
            WM_ACTIVATE if wparam.0 & 0xffff == 0 => {
                self.stop_catching();
                self.stop_recording();
                return None;
            }
            // 이미지 폴더에 넣고 돌아왔을 수 있다.
            WM_ACTIVATE if self.model.try_borrow().is_ok_and(|m| m.theme.pixel) => {
                self.refresh_all();
                self.home_changed();
                self.update_edit();
                return None;
            }
            WM_COMMAND => self.command((wparam.0 & 0xffff) as i32, (wparam.0 >> 16) as u32),
            WM_TIMER if wparam.0 == TIMER_PREVIEW => {
                if unsafe { IsWindowVisible(self.hwnd) }.as_bool() {
                    self.frame.set(self.frame.get().wrapping_add(1));
                    self.redraw(SCREEN);
                }
            }
            WM_TIMER if wparam.0 == TIMER_SAVE => {
                unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_SAVE); }
                self.store();
            }
            WM_TIMER => {
                unsafe { let _ = KillTimer(Some(self.hwnd), wparam.0); }
                self.refresh(wparam.0 - TIMER_TILE);
                self.redraw(CARD);
            }
            WM_LBUTTONDOWN => {
                if self.page.get() == Page::Keys {
                    let hit = keymap::KEYS.iter().find(|k| self.theme.borrow().contains(Self::key_area(k), x, y));
                    if let Some(key) = hit {
                        self.key.set(key.id);
                        self.keys_changed();
                    }
                    let spot = keymap::board().into_iter().find(|s| self.theme.borrow().contains(Self::spot_area(s), x, y));
                    if let Some(spot) = spot {
                        self.bind_key(Some(spot.bind));
                    }
                    return Some(LRESULT(0));
                }
                if self.page.get() == Page::Light {
                    let hit = (0..LIGHTS.len()).find(|i| self.theme.borrow().contains(Self::swatch_area(0, *i), x, y));
                    if let Some(i) = hit {
                        self.model.borrow_mut().keys.color = LIGHTS[i];
                        *self.chrome.borrow_mut() = None;
                        self.redraw(CARD);
                    }
                    return Some(LRESULT(0));
                }
                if let Some((line, i)) = self.swatch_at(x, y) {
                    let mut theme = self.model.borrow().theme;
                    *[&mut theme.accent, &mut theme.card, &mut theme.background][line] = SWATCHES[line].1[i];
                    self.set_theme(theme);
                    return Some(LRESULT(0));
                }
                if let Some(i) = self.macro_hit(x, y) {
                    self.stop_recording();
                    if i < self.model.borrow().macros.len() { self.select_macro(i) } else { self.add_macro() }
                    return Some(LRESULT(0));
                }
                if let Some(i) = self.bar_at(x, y) {
                    self.arrange(|layout| layout.bar[i] = false);
                    self.set_status(format!("아래 막대에서 {} 버튼을 뺐습니다. 다시 넣으려면 오른쪽에서 켜세요. 다 고른 뒤 키보드에 적용을 누르세요.", BAR[i]));
                    return Some(LRESULT(0));
                }
                if let Some(i) = self.hidden_at(x, y) {
                    self.arrange(|layout| layout.order.push(i));
                    if self.model.borrow().layout.order.contains(&i) {
                        self.select_menu(i);
                    }
                    return Some(LRESULT(0));
                }
                if let Some(i) = self.menu_at(x, y) {
                    self.select_menu(i);
                    self.dragging.set(true);
                    unsafe { SetCapture(self.hwnd); }
                    return Some(LRESULT(0));
                }
                let slot = self.slot_at(x, y)?;
                self.select(slot);
                unsafe { let _ = SetFocus(Some(self.control(NAME))); }
            }
            WM_MOUSEMOVE if self.dragging.get() => {
                let menu = self.menu.get();
                if let Some(over) = self.menu_at(x, y).filter(|over| *over != menu) {
                    let to = self.model.borrow().layout.order.iter().position(|i| *i == over);
                    self.arrange(|layout| layout.shift(menu, to.unwrap_or(0)));
                }
            }
            WM_LBUTTONUP if self.dragging.get() => unsafe { let _ = ReleaseCapture(); },
            WM_CAPTURECHANGED => self.dragging.set(false),
            WM_SETCURSOR => {
                let mut p = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut p);
                    let _ = ScreenToClient(self.hwnd, &mut p);
                }
                if HWND(wparam.0 as _) != self.hwnd || self.slot_at(p.x, p.y).or_else(|| self.menu_at(p.x, p.y)).or_else(|| self.bar_at(p.x, p.y)).or_else(|| self.hidden_at(p.x, p.y)).or_else(|| self.macro_hit(p.x, p.y)).is_none() {
                    return None;
                }
                unsafe { SetCursor(LoadCursorW(None, IDC_HAND).ok()) };
                return Some(LRESULT(1));
            }
            WM_DROPFILES => {
                if let Some((path, p)) = dropped_file(HDROP(wparam.0 as _)) {
                    if self.page.get() == Page::Screen {
                        self.open_media(path);
                        return Some(LRESULT(0));
                    }
                    if matches!(self.page.get(), Page::Home | Page::Theme | Page::Light | Page::Keys | Page::Macro | Page::Live) {
                        return Some(LRESULT(0));
                    }
                    self.set_target(self.slot_at(p.x, p.y).unwrap_or(self.selected.get()), &path);
                }
            }
            WM_PAINT => paint_buffered(self.hwnd, |dc, w, h| self.paint(dc, w, h)),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_DRAWITEM => self.draw_button(unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) }),
            // 쓸 수 없는 입력 칸은 STATIC으로 묻는다.
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => return Some(self.theme.borrow().edit_colors(HDC(wparam.0 as _))),
            WM_CTLCOLORBTN => {
                let id = unsafe { GetDlgCtrlID(HWND(lparam.0 as _)) };
                return Some(self.theme.borrow().button_back(on_panel(id)));
            }
            WM_DPICHANGED => {
                let r = unsafe { *(lparam.0 as *const RECT) };
                unsafe { let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); }
                self.relayout();
            }
            WM_CLOSE => self.close(),
            WM_QUERYENDSESSION if self.busy.get() || self.updater.get() => {
                unsafe { let _ = ShutdownBlockReasonCreate(self.hwnd, w!("키보드 화면을 기록하는 중입니다. 지금 끄면 화면이 손상될 수 있습니다.")); }
                return Some(LRESULT(0));
            }
            WM_QUERYENDSESSION => {
                self.store();
                return None;
            }
            WM_DESTROY => unsafe { PostQuitMessage(0) },
            // 탐색기가 다시 시작되면 트레이 아이콘을 다시 등록한다.
            _ if msg == self.taskbar_created => self.add_tray(),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let handled = APP.try_with(|app| app.get().and_then(|app| app.on_message(msg, wparam, lparam))).ok().flatten();
    if matches!(msg, WM_COMMAND | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_DROPFILES) {
        // 설정은 이 메시지들로만 바뀐다. 잠시 더 고치지 않으면 저장한다.
        unsafe { SetTimer(Some(hwnd), TIMER_SAVE, 500, None) };
    }
    handled.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

fn load_settings(root: &Path) -> Result<Option<Settings>> {
    let error = match Settings::load(root) {
        Ok(settings) => return Ok(Some(settings)),
        Err(e) => e,
    };
    let text = format!("{error:#}\n\n그 파일은 이름을 바꿔 남겨 두고, 빈 설정으로 시작할까요?");
    if message(None, "설정을 읽을 수 없습니다", &text, MB_YESNO | MB_ICONWARNING) != IDYES {
        return Ok(None);
    }
    settings::set_aside(root)?;
    Ok(Some(Settings::default()))
}

fn run() -> Result<()> {
    let root = app_root();
    let Some(instance) = desktop::OnlyOne::claim()? else { return Ok(()) };
    let Some(settings) = load_settings(&root)? else { return Ok(()) };
    launch::init_com();
    unsafe {
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: module,
            hIcon: LoadIconW(Some(module), PCWSTR(1 as _))?,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("L99StreamDeck"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let style = WINDOW;
        let hwnd = CreateWindowExW(WS_EX_CONTROLPARENT, class.lpszClassName, w!("L99 KR Firmware With RUST"), style,
            CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, None, None, Some(module), None)?;
        dark_title(hwnd);
        fit_window(hwnd, style, CLIENT)?;

        let mut controls = vec![];
        for (id, _, text, _) in self::controls() {
            let edit = matches!(id, NAME | TARGET | MACRO_NAME);
            let kind = if edit { ES_AUTOHSCROLL } else { BS_OWNERDRAW };
            let text = wide(text);
            let control = CreateWindowExW(WINDOW_EX_STYLE(0), if edit { w!("EDIT") } else { w!("BUTTON") }, PCWSTR(text.as_ptr()),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(kind as u32),
                0, 0, 10, 10, Some(hwnd), Some(HMENU(id as isize as _)), Some(module), None)?;
            controls.push((id, control));
        }
        let app = App {
            hwnd, root, controls,
            theme: RefCell::new(Theme::new(GetDpiForWindow(hwnd))),
            chrome: RefCell::new(None),
            screen: RefCell::new(None),
            model: RefCell::new(settings.clone()),
            stored: RefCell::new(settings),
            selected: Cell::new(0),
            menu: Cell::new(0),
            dragging: Cell::new(false),
            home: RefCell::new(None),
            page: Cell::new(Page::Home),
            view: Cell::new(0),
            key: Cell::new(keymap::FN),
            media_path: RefCell::new(None),
            media: RefCell::new(None),
            media_generation: Cell::new(0),
            media_slot: Cell::new(Slot::Photo),
            sending: Cell::new(false),
            for_boot: Cell::new(None),
            cut: Cell::default(),
            fit: Cell::new(Fit::Fill),
            frame: Cell::new(0),
            loading: Cell::new(false),
            tiles: RefCell::new(vec![None; SLOTS]),
            generations: Default::default(),
            deck: RefCell::new(None),
            deck_generation: Cell::new(0),
            deck_open: Cell::new(false),
            status: RefCell::new(String::new()),
            progress: Cell::new(0.0),
            busy: Cell::new(false),
            updater: Cell::new(false),
            autostart: Cell::new(desktop::starts_with_windows()),
            told: Cell::new(false),
            tray: Cell::new(false),
            macro_at: Cell::new(0),
            exact: Cell::new(true),
            recording: RefCell::new(None),
            catching: RefCell::new(None),
            feed: RefCell::new(None),
            report: RefCell::new(None),
            music: RefCell::new(None),
            tune: music::Tune::default(),
            music_state: RefCell::new(None),
            title: RefCell::new(None),
            title_state: RefCell::new(None),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        APP.with(|cell| { let _ = cell.set(app); });
        APP.with(|cell| {
            let app = cell.get().unwrap();
            for (id, cue) in [(NAME, w!("키보드에 표시할 이름")), (TARGET, w!("파일 경로 또는 https:// 주소")), (MACRO_NAME, w!("매크로 이름"))] {
                SendMessageW(app.control(id), EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(cue.0 as isize)));
            }
            app.relayout();
            app.refresh_all();
            app.select(0);
            app.show_page(Page::Home);
            app.add_tray();
            app.set_status(READY);
            app.connect();
            app.feed();
            app.play_bars();
            app.show_title();
            DragAcceptFiles(hwnd, true);
            let poster = app.poster();
            instance.on_call(move || poster.send(Event::Show));
            if !(std::env::args().any(|a| a == "--tray") && app.tray.get()) {
                app.show();
            }
        });

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0) != BOOL(0) {
            if msg.message == WM_KEYDOWN && (msg.hwnd == hwnd || IsChild(hwnd, msg.hwnd).as_bool()) {
                let handled = APP.with(|cell| {
                    let app = cell.get().unwrap();
                    let (page, key) = (app.page.get(), VIRTUAL_KEY(msg.wParam.0 as u16));
                    let slots = SLOTS;
                    let turn = |by: usize| {
                        let order = app.model.borrow().layout.order.clone();
                        let at = order.iter().position(|i| *i == app.menu.get()).unwrap_or(0);
                        app.select_menu(order[(at + by) % order.len()]);
                    };
                    match key {
                        _ if matches!(page, Page::Screen | Page::Light | Page::Keys | Page::Macro | Page::Live) => return false,
                        _ if page == Page::Theme => return false,
                        VK_NEXT if page == Page::Home => turn(1),
                        VK_PRIOR if page == Page::Home => turn(app.model.borrow().layout.order.len() - 1),
                        VK_NEXT => app.select((app.selected.get() + 1) % slots),
                        VK_PRIOR => app.select((app.selected.get() + slots - 1) % slots),
                        _ => return false,
                    }
                    true
                });
                if handled {
                    continue;
                }
            }
            if !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        message(None, "L99 KR Firmware With RUST", &format!("{e:#}"), MB_ICONERROR);
    }
}
