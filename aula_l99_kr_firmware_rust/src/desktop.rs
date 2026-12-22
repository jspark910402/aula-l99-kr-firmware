//! Windows 시작 때 자동 실행과, 프로그램을 하나만 띄우기.
use crate::wide;
use anyhow::Result;
use windows::Win32::{Foundation::*, System::{Registry::*, Threading::*}, UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow}};
use windows::core::{HSTRING, PCWSTR, w};

const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const ENTRY: PCWSTR = w!("L99 KR Firmware With RUST");

/// 지금 실행 중인 파일을 창 없이 켜는 명령.
fn command() -> Result<Vec<u16>> {
    Ok(wide(format!(r#""{}" --tray"#, std::env::current_exe()?.display())))
}

/// 지금 이 파일이 자동 실행되는가. 프로그램 폴더를 옮겼으면 아니다.
pub fn starts_with_windows() -> bool {
    let Ok(expected) = command() else { return false };
    let mut found = vec![0u16; expected.len()];
    let mut bytes = size_of_val(&found[..]) as u32;
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, KEY, ENTRY, RRF_RT_REG_SZ, None, Some(found.as_mut_ptr().cast()), Some(&mut bytes)) };
    read.is_ok() && found == expected
}

pub fn start_with_windows(on: bool) -> Result<()> {
    let result = if on {
        let command = command()?;
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY, ENTRY, REG_SZ.0, Some(command.as_ptr().cast()), size_of_val(&command[..]) as u32) }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, ENTRY) }
    };
    if !on && result == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    Ok(result.ok()?)
}

/// 먼저 켜진 프로그램이 갖고 있는 이름 있는 이벤트. 뒤에 켜진 프로그램은 이걸로 창을 띄워 달라고 한다.
pub struct OnlyOne(HANDLE);

impl OnlyOne {
    /// 이미 켜져 있으면 그 창을 부르고 `None`을 돌려준다.
    pub fn claim() -> Result<Option<Self>> {
        // 개발 중인 빌드는 설치해 쓰는 프로그램과 따로 센다.
        let name = HSTRING::from(format!(r"Local\L99KrFirmware.Show{}", if cfg!(debug_assertions) { ".dev" } else { "" }));
        unsafe {
            let event = CreateEventW(None, false, false, &name)?;
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return Ok(Some(Self(event)));
            }
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(event)?;
            CloseHandle(event)?;
        }
        Ok(None)
    }

    /// 부를 때마다 `show`를 실행한다. 이벤트는 프로그램이 끝날 때 Windows가 닫는다.
    pub fn on_call(self, show: impl Fn() + Send + 'static) {
        let event = self.0.0 as usize;
        std::thread::spawn(move || {
            while unsafe { WaitForSingleObject(HANDLE(event as _), INFINITE) } == WAIT_OBJECT_0 {
                show();
            }
        });
    }
}
