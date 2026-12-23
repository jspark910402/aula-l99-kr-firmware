//! 버튼에 연결한 일을 한다. 웹 주소, 스토어 앱, 파일은 명령줄로 해석하지 않고 연다.
use crate::{press::{self, Shortcut}, wide};
use anyhow::{Context, Result, bail, ensure};
use std::path::{Path, PathBuf};
use windows::Win32::{Media::Audio::{Endpoints::IAudioEndpointVolume, *}, System::{Com::*, Shutdown::LockWorkStation}, UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL}};
use windows::core::PCWSTR;

#[derive(Debug, PartialEq)]
pub enum Target {
    Web(String),
    /// 시작 메뉴의 앱. `shell:AppsFolder\앱 이름` 전체를 담는다.
    App(String),
    Path(PathBuf),
    /// 차례로 여는 것들. 위의 세 가지만 들어 있다.
    Many(Vec<Target>),
    Keys(Shortcut),
    Text(String),
    Lock,
    /// 마이크를 끄거나 다시 켠다.
    Mic,
}

pub const KEYS: &str = "단축키:";
pub const TEXT: &str = "문구:";
pub const LOCK: &str = "화면 잠금";
pub const MIC: &str = "마이크 음소거";
/// 여러 개를 적을 때 사이에 넣는 표시. 파일 이름에는 `|`를 쓸 수 없어 경로와 헷갈리지 않는다.
pub const AND: &str = " | ";

const APPS: &str = r"shell:appsfolder\";

/// 앞부분이 대소문자와 상관없이 같으면 나머지를 돌려준다.
fn after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let (head, rest) = text.split_at_checked(start.len())?;
    head.eq_ignore_ascii_case(start).then_some(rest)
}

impl Target {
    /// 비어 있으면 `None`.
    pub fn parse(text: &str) -> Result<Option<Self>> {
        match text.trim() {
            LOCK => return Ok(Some(Self::Lock)),
            MIC => return Ok(Some(Self::Mic)),
            _ => {}
        }
        if let Some(keys) = text.trim_start().strip_prefix(KEYS) {
            let keys = Shortcut::parse(keys)?;
            // Windows는 프로그램이 누른 Win+L을 받지 않는다.
            return Ok(Some(if keys == Shortcut::LOCK { Self::Lock } else { Self::Keys(keys) }));
        }
        if let Some(words) = text.trim_start().strip_prefix(TEXT) {
            let words = words.strip_prefix(' ').unwrap_or(words);
            ensure!(!words.trim().is_empty(), "'{TEXT}' 뒤에 입력할 글을 적어 주세요.");
            return Ok(Some(Self::Text(words.into())));
        }
        if text.contains(AND) {
            let mut all = vec![];
            for part in text.split(AND) {
                match Self::parse(part)? {
                    None => {}
                    Some(one) if one.opens() => all.push(one),
                    Some(_) => bail!("여러 개를 한 번에 열 때는 파일과 웹 주소만 쓸 수 있습니다."),
                }
            }
            return Ok(if all.len() > 1 { Some(Self::Many(all)) } else { all.pop() });
        }
        // 탐색기의 "경로로 복사"는 따옴표를 붙인다.
        let text = text.trim().trim_matches('"').trim();
        if text.is_empty() {
            return Ok(None);
        }
        if let Some(rest) = after(text, "https:").or_else(|| after(text, "http:")) {
            let host = rest.strip_prefix("//").and_then(host).filter(|h| !h.is_empty());
            ensure!(host.is_some() && !text.contains(char::is_control), "웹 주소는 https://example.com처럼 적어 주세요.");
            return Ok(Some(Self::Web(text.into())));
        }
        if let Some(app) = after(text, APPS) {
            ensure!(!app.is_empty(), "앱 이름이 빠져 있습니다.");
            return Ok(Some(Self::App(text.into())));
        }
        let path = PathBuf::from(with_variables(text));
        ensure!(path.is_absolute() && path.exists(), "실행 대상을 찾을 수 없습니다. 파일 선택으로 고르거나 C:부터 시작하는 경로를 적어 주세요: {text}");
        Ok(Some(Self::Path(path)))
    }

    /// 파일이나 주소를 여는 것인가. 아니면 지금 쓰는 창이나 PC에 하는 일이다.
    pub fn opens(&self) -> bool {
        matches!(self, Self::Web(_) | Self::App(_) | Self::Path(_) | Self::Many(_))
    }

    /// 지금 쓰는 창에 입력하는 것인가.
    pub fn types(&self) -> bool {
        matches!(self, Self::Keys(_) | Self::Text(_))
    }

    /// 이름을 정하지 않은 버튼에 보일 짧은 이름.
    pub fn short_name(&self) -> Option<String> {
        let name = match self {
            Self::Web(address) => host(address.split_once("//")?.1)?.trim_start_matches("www."),
            Self::App(_) => return None,
            Self::Path(path) => path.file_stem()?.to_str()?,
            Self::Many(all) => return all.first()?.short_name(),
            Self::Keys(keys) => return Some(keys.name()),
            // 내용은 남이 볼 수 있는 키보드 화면에 적지 않는다.
            Self::Text(_) => "문구",
            Self::Lock => LOCK,
            Self::Mic => "마이크",
        };
        Some(name.into())
    }

    /// 셸이 이해하는 이름. 여는 것이 아니면 비어 있다.
    pub fn shell_name(&self) -> &std::ffi::OsStr {
        match self {
            Self::Web(s) | Self::App(s) => s.as_ref(),
            Self::Path(path) => path.as_os_str(),
            _ => "".as_ref(),
        }
    }
}

/// `//` 뒤의 주소에서 사용자 정보와 포트를 뺀 서버 이름.
fn host(rest: &str) -> Option<&str> {
    rest.split(['/', '?', '#']).next()?.rsplit('@').next()?.split(':').next()
}

/// `%SystemRoot%` 같은 환경 변수를 푼다. 모르는 이름은 그대로 둔다.
fn with_variables(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((before, tail)) = rest.split_once('%') {
        out += before;
        match tail.split_once('%').and_then(|(name, next)| Some((std::env::var(name).ok()?, next))) {
            Some((value, next)) => (out, rest) = (out + &value, next),
            None => (out, rest) = (out + "%", tail),
        }
    }
    out + rest
}

/// 셸 기능을 쓰는 스레드마다 한 번 부른다.
pub fn init_com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
}

/// 버튼에 연결한 일을 하고 무엇을 했는지 돌려준다. 오래 걸릴 수 있어 화면과 다른 스레드에서 부른다.
pub fn run(target: &Target) -> Result<&'static str> {
    match target {
        Target::Many(all) => {
            // 하나가 열리지 않아도 나머지는 연다.
            let failed = all.iter().filter(|one| open(one).is_err()).count();
            ensure!(failed == 0, "{}개 가운데 {failed}개를 열지 못했습니다.", all.len());
        }
        Target::Keys(keys) => {
            keys.press()?;
            return Ok("단축키를 눌렀습니다");
        }
        Target::Text(words) => {
            press::write(words)?;
            return Ok("문구를 입력했습니다");
        }
        Target::Lock => {
            unsafe { LockWorkStation() }.context("화면을 잠그지 못했습니다.")?;
            return Ok("화면을 잠갔습니다");
        }
        Target::Mic => return Ok(if toggle_microphone()? { "마이크를 껐습니다" } else { "마이크를 켰습니다" }),
        one => open(one)?,
    }
    Ok("실행했습니다")
}

/// 기본 마이크와 통화용 마이크를 함께 바꾸고, 꺼졌으면 참을 돌려준다.
fn toggle_microphone() -> Result<bool> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let volumes: Vec<IAudioEndpointVolume> = [eCommunications, eConsole].into_iter()
            .filter_map(|role| all.GetDefaultAudioEndpoint(eCapture, role).ok()?.Activate(CLSCTX_ALL, None).ok()).collect();
        let muted = !volumes.first().context("연결된 마이크가 없습니다.")?.GetMute()?.as_bool();
        for volume in &volumes {
            volume.SetMute(muted, std::ptr::null()).context("마이크를 바꾸지 못했습니다.")?;
        }
        Ok(muted)
    }
}

/// 더블 클릭한 것처럼 연다.
pub fn open(target: &Target) -> Result<()> {
    let name = wide(target.shell_name());
    let folder = if let Target::Path(path) = target { path.parent().map(Path::as_os_str).map(wide) } else { None };
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpFile: PCWSTR(name.as_ptr()),
        lpDirectory: PCWSTR(folder.as_ref().map_or(std::ptr::null(), |f| f.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut request) }.context("Windows가 이 대상을 열지 못했습니다.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        for empty in ["", "  ", "\"\""] {
            assert_eq!(Target::parse(empty).unwrap(), None);
        }
        assert_eq!(Target::parse("HTTPS://example.com/a?b").unwrap(), Some(Target::Web("HTTPS://example.com/a?b".into())));
        for bad in ["http://", "https:foo", "https://user@/x", "http://:80", "http://a\nb", "notepad.exe", r"C:\없는 파일.exe", r"shell:AppsFolder\", "javascript:alert(1)", "한"] {
            assert!(Target::parse(bad).is_err(), "{bad}");
        }
        assert!(matches!(Target::parse(r"shell:AppsFolder\a!App").unwrap(), Some(Target::App(_))));
        let explorer = Target::parse("\"%SystemRoot%\\explorer.exe\"").unwrap().unwrap();
        assert!(matches!(&explorer, Target::Path(p) if p.is_absolute()));
        assert_eq!(explorer.short_name().as_deref(), Some("explorer"));
        assert_eq!(Target::Web("https://me@www.youtube.com:443/watch".into()).short_name().as_deref(), Some("youtube.com"));
        for (text, name) in [("단축키: Ctrl+C", "Ctrl+C"), ("문구: 비밀 | https://a.b", "문구"), (LOCK, "화면 잠금"), ("단축키:win+l", "화면 잠금"), (MIC, "마이크")] {
            let one = Target::parse(text).unwrap().unwrap();
            assert_eq!((one.short_name().as_deref(), one.opens()), (Some(name), false), "{text}");
        }
        assert_eq!(Target::parse("문구:  앞 칸 유지 ").unwrap(), Some(Target::Text(" 앞 칸 유지 ".into())));
        let two = Target::parse("https://www.a.com | \"%SystemRoot%\\explorer.exe\"").unwrap().unwrap();
        assert!(matches!(&two, Target::Many(all) if all.len() == 2) && two.short_name().as_deref() == Some("a.com"));
        assert_eq!(Target::parse("https://a.com | ").unwrap(), Some(Target::Web("https://a.com".into())));
        for bad in ["문구: ", "단축키:", "https://a.com | 화면 잠금", r"https://a.com | C:\없는 파일.exe"] {
            assert!(Target::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(with_variables("100% %없는변수% x"), "100% %없는변수% x");
    }
}
