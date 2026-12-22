//! 버튼에 연결한 웹 주소, 스토어 앱, 파일을 연다. 명령줄로 해석하지 않는다.
use crate::wide;
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
use windows::Win32::{System::Com::*, UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL}};
use windows::core::PCWSTR;

#[derive(Debug, PartialEq)]
pub enum Target {
    Web(String),
    /// 시작 메뉴의 앱. `shell:AppsFolder\앱 이름` 전체를 담는다.
    App(String),
    Path(PathBuf),
}

const APPS: &str = r"shell:appsfolder\";

/// 앞부분이 대소문자와 상관없이 같으면 나머지를 돌려준다.
fn after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let (head, rest) = text.split_at_checked(start.len())?;
    head.eq_ignore_ascii_case(start).then_some(rest)
}

impl Target {
    /// 비어 있으면 `None`.
    pub fn parse(text: &str) -> Result<Option<Self>> {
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

    /// 이름을 정하지 않은 버튼에 보일 짧은 이름.
    pub fn short_name(&self) -> Option<String> {
        let name = match self {
            Self::Web(address) => host(address.split_once("//")?.1)?.trim_start_matches("www."),
            Self::App(_) => return None,
            Self::Path(path) => path.file_stem()?.to_str()?,
        };
        Some(name.into())
    }

    /// 셸이 이해하는 이름.
    pub fn shell_name(&self) -> &std::ffi::OsStr {
        match self {
            Self::Web(s) | Self::App(s) => s.as_ref(),
            Self::Path(path) => path.as_os_str(),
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

/// 더블 클릭한 것처럼 연다. 오래 걸릴 수 있어 화면과 다른 스레드에서 부른다.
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
        assert_eq!(with_variables("100% %없는변수% x"), "100% %없는변수% x");
    }
}
