//! 프로그램 폴더의 `data`에 저장하는 설정과 사용자 아이콘.
use crate::{boot::Boot, glyphs, home::{Home, MENU}, keymap::Map, live::Live, macros::Macro, theme::{Color, Theme}};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fs, io::{ErrorKind, Write}, path::{Path, PathBuf}, time::SystemTime};

/// 바로가기 버튼 수.
pub const SLOTS: usize = 12;
pub const KEYS: [&str; SLOTS] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "/", "."];

/// 키보드 본체 설정. 기기에서 읽어 올 수 없어 마지막으로 고른 값을 기억한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    pub effect: u8,
    /// `None`은 여러 색.
    pub color: Option<Color>,
    pub brightness: u8,
    pub speed: u8,
    pub sleep: Option<u8>,
    pub response: Option<u8>,
}
impl Default for Keys {
    fn default() -> Self {
        Self { effect: 1, color: None, brightness: 5, speed: 3, sleep: None, response: None }
    }
}

/// 바로가기 버튼 하나.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub name: String,
    pub target: String,
    /// 고른 아이콘. 그림 번호(`glyphs`)이거나 프로그램 폴더를 기준으로 한 파일 경로다.
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// 이 구조의 버전. 예전 파일에는 없거나 1이다.
    #[serde(default)]
    version: u32,
    #[serde(rename = "buttons")]
    pub rows: Vec<Row>,
    /// 키보드 홈 메뉴의 아이콘. 빈 값은 기본 그림.
    #[serde(default)]
    pub home: Vec<String>,
    /// 홈 버튼의 배열.
    #[serde(default)]
    pub layout: Home,
    /// 키보드를 켤 때 나오는 화면.
    #[serde(default)]
    pub boot: Boot,
    #[serde(default)]
    pub theme: Theme,
    /// 도트 테마로 바꾸기 전의 색. 되돌릴 때 쓴다.
    #[serde(default)]
    pub plain: Option<Theme>,
    #[serde(default)]
    pub keys: Keys,
    /// 바꾼 키. 키보드에서 읽어 올 수 없어 여기에만 있다.
    #[serde(default)]
    pub keymap: Map,
    #[serde(default)]
    pub macros: Vec<Macro>,
    /// 키보드에 계속 보내는 값.
    #[serde(default)]
    pub live: Live,
}
const VERSION: u32 = 2;

impl Default for Settings {
    fn default() -> Self {
        Self { version: VERSION, rows: vec![Row::default(); SLOTS], home: vec![String::new(); MENU.len()], layout: Home::default(), boot: Boot::default(), theme: Theme::default(), plain: None, keys: Keys::default(), keymap: Map::new(), macros: vec![], live: Live::default() }
    }
}

/// `assets`, `vendor`, `data`가 들어 있는 폴더. 개발 중에는 소스 폴더, 배포판은 실행 파일이 있는 폴더다.
pub fn app_root() -> PathBuf {
    let here = || Some(std::env::current_exe().ok()?.parent()?.to_path_buf());
    if cfg!(debug_assertions) { env!("CARGO_MANIFEST_DIR").into() } else { here().unwrap_or_default() }
}

fn file(root: &Path) -> PathBuf {
    root.join("data").join("settings.local.json")
}

impl Settings {
    /// 아직 저장한 적이 없으면 기본값.
    pub fn load(root: &Path) -> Result<Self> {
        let json = match fs::read(file(root)) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            read => read.context("설정 파일을 읽을 수 없습니다.")?,
        };
        let mut settings: Self = serde_json::from_slice(&json).context("설정 파일의 내용이 깨져 있습니다.")?;
        ensure!((1..=SLOTS).contains(&settings.rows.len()), "설정 파일의 버튼 수가 맞지 않습니다.");
        // 버튼이나 메뉴가 늘어난 새 버전에서도 예전 설정을 쓴다.
        settings.rows.resize_with(SLOTS, Row::default);
        settings.home.resize_with(MENU.len(), String::new);
        settings.layout.repair();
        if settings.version < 2 {
            // 전에는 고르기 창의 첫 색이 노란색이었다. 색을 따로 고르지 않은 아이콘이므로 테마를 따라가게 한다.
            for icon in settings.rows.iter_mut().map(|row| &mut row.icon).chain(&mut settings.home) {
                if let Some((code, Some([255, 221, 68]))) = glyphs::parse(icon) {
                    *icon = glyphs::id(code, None);
                }
            }
            settings.version = VERSION;
        }
        Ok(settings)
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        replace(&file(root), &serde_json::to_vec_pretty(self)?)
    }
}

/// 읽을 수 없는 설정 파일의 이름을 바꿔 남겨 둔다.
pub fn set_aside(root: &Path) -> Result<()> {
    let (from, now) = (file(root), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_secs());
    Ok(fs::rename(&from, from.with_extension(format!("{now}.bak")))?)
}

/// 새 내용을 옆에 다 쓴 다음 이름을 바꾼다. 쓰다가 전원이 꺼져도 전의 파일은 온전하다.
pub(crate) fn replace(path: &Path, content: &[u8]) -> Result<()> {
    let fresh = path.with_extension("new");
    let write = || -> std::io::Result<()> {
        fs::create_dir_all(path.parent().unwrap_or(path))?;
        let mut file = fs::File::create(&fresh)?;
        file.write_all(content)?;
        file.sync_all()?;
        fs::rename(&fresh, path)
    };
    write().with_context(|| format!("{}에 저장하지 못했습니다.", path.display()))
}

/// 고른 그림을 `data/icons`에 복사하고 설정에 적을 경로를 돌려준다. 이름에 내용의 CRC가 들어 있어
/// 다른 그림을 고르고 저장하지 않아도 전에 쓰던 파일이 바뀌지 않는다.
pub fn import_icon(root: &Path, place: &str, source: &Path) -> Result<String> {
    let content = fs::read(source).with_context(|| format!("{}을 읽을 수 없습니다.", source.display()))?;
    let kind = source.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let name = format!("data/icons/{place}-{:08x}.{kind}", crc32fast::hash(&content));
    if !root.join(&name).exists() {
        replace(&root.join(&name), &content)?;
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keymap::Bind, macros::{Play, Step}};

    #[test]
    fn round_trip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), Settings::default());
        let mut all = Settings::default();
        all.rows[10].name = "한글 \"이름\"".into();
        all.theme.accent = [1, 2, 3];
        all.keymap = Map::from([(96, Bind::Key { mods: 64, usage: 0 }), (120, Bind::Off), (55, Bind::Media(0xe9)), (1, Bind::Macro(0))]);
        all.macros = vec![Macro { name: "복사".into(), steps: vec![Step { key: 6, down: true, wait: 20 }], play: Play::Toggle, times: 3 }];
        all.keys = Keys { effect: 7, color: Some([4, 5, 6]), sleep: Some(0), ..Keys::default() };
        all.home[2] = glyphs::id(0xE706, Some([1, 2, 3]));
        all.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), all);
        assert_eq!(fs::read_dir(dir.path().join("data")).unwrap().count(), 1);
    }

    #[test]
    fn rejects_wrong_shape() {
        let dir = tempfile::tempdir().unwrap();
        for bad in ["{}", "[", r#"{"version":1,"buttons":[]}"#] {
            replace(&file(dir.path()), bad.as_bytes()).unwrap();
            assert!(Settings::load(dir.path()).is_err());
        }
    }

    #[test]
    fn old_yellow_icons_follow_the_theme_once() {
        let dir = tempfile::tempdir().unwrap();
        let yellow = glyphs::id(0xE786, Some([255, 221, 68]));
        let row = format!(r#"{{"icon":"{yellow}"}}"#);
        replace(&file(dir.path()), format!(r#"{{"buttons":[{row}]}}"#).as_bytes()).unwrap();
        let mut loaded = Settings::load(dir.path()).unwrap();
        assert_eq!(loaded.rows[0].icon, "glyph:E786:theme");
        // 그 뒤에 직접 고른 노란색은 그대로 둔다.
        loaded.rows[0].icon = yellow;
        loaded.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), loaded);
    }

    #[test]
    fn old_settings_gain_a_twelfth_button() {
        let dir = tempfile::tempdir().unwrap();
        let row = r#"{"name":"a","target":"","icon":""}"#;
        let json = format!(r#"{{"version":1,"buttons":[{}]}}"#, [row; 11].join(","));
        replace(&file(dir.path()), json.as_bytes()).unwrap();
        let loaded = Settings::load(dir.path()).unwrap();
        assert_eq!(loaded.rows.len(), 12);
        assert_eq!((loaded.rows[10].name.as_str(), &loaded.rows[11]), ("a", &Row::default()));
        assert_eq!((&loaded.home, loaded.theme), (&Settings::default().home, Theme::default()));
    }
}
