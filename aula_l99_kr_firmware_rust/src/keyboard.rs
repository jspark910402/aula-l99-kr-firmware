//! 시간, 조명, 절전·응답 속도, 키 설정을 키보드에 보낸다. 화면이 아니라 키보드 본체의 USB HID 채널을 쓰며, 유선 연결만 지원한다.
//! 형식은 gavindi/Aula_L99_Linux(GPL-2.0)의 분석을 따른다.
use crate::{keymap::{self, Map}, macros::{self, Macro}, monitor::Load, music::BARS, settings::Keys, weather::Weather, wide};
use anyhow::{Context, Result, bail, ensure};
use std::{sync::{Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, thread::sleep, time::Duration};
use windows::Win32::{
    Devices::{DeviceAndDriverInstallation::*, HumanInterfaceDevice::*},
    Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, SYSTEMTIME},
    Storage::FileSystem::*, System::SystemInformation::GetLocalTime,
};
use windows::core::PCWSTR;

const PACKET: usize = 64;
const BEGIN: u8 = 0x18;
const SET_TIME: u8 = 0x28;
const SET_LIGHT: u8 = 0x13;
const SET_POWER: u8 = 0x17;
const SET_KEYS: u8 = 0x11;
const BEGIN_MACROS: u8 = 0x19;
const SET_MACROS: u8 = 0x15;
const SET_BARS: u8 = 0x78;
const COMMIT: u8 = 0x02;
const END: u8 = 0xf0;

/// 제조사 프로그램의 효과 목록 순서. 번호는 1부터지만, 마지막의 조명 끄기는 0으로 보낸다.
pub const EFFECTS: [&str; 20] = [
    "고정", "누르면 켜짐", "누르면 꺼짐", "반짝임", "흩날림", "색 순환", "천천히 깜빡임", "스펙트럼", "퍼져 나감", "스크롤",
    "구르기", "회전", "폭발", "발사", "잔물결", "흐름", "맥박", "기울임", "왕복", "조명 끄기",
];
/// 절전 시간의 순서가 곧 보내는 값이다.
pub const SLEEP: [&str; 4] = ["안 함", "1분", "5분", "30분"];

/// 화면을 기록하는 동안에는 계속 보내던 값을 멈춘다.
static PAUSED: AtomicBool = AtomicBool::new(false);
pub fn pause(on: bool) {
    PAUSED.store(on, Relaxed);
}
pub fn is_paused() -> bool {
    PAUSED.load(Relaxed)
}
/// 한 묶음을 다 보낼 때까지 다른 묶음이 끼어들지 못하게 한다.
static TURN: Mutex<()> = Mutex::new(());

fn command(code: u8, blocks: u8) -> [u8; PACKET] {
    let mut p = [0; PACKET];
    (p[0], p[1], p[8]) = (4, code, blocks);
    p
}

/// 시계와 PC 상태·날씨(13~21번)는 한 묶음이라 따로 보낼 수 없다.
/// 키보드는 영하의 기온을 보여 주지 못한다(-1이 55로 나온다). 그래서 0으로 보낸다.
fn time_block(t: &SYSTEMTIME, load: Load, weather: Weather) -> [u8; PACKET] {
    let mut p = [0; PACKET];
    let fields = [t.wYear - 2000, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond];
    p[1] = 1;
    p[2] = 0x5a;
    fields.iter().zip(&mut p[3..]).for_each(|(v, b)| *b = *v as u8);
    p[10] = t.wDayOfWeek as u8;
    let degrees = |t: i32| t.clamp(0, 99) as u8;
    p[13..22].copy_from_slice(&[load.cpu, load.cpu_heat, load.gpu, load.gpu_heat,
        degrees(weather.now), degrees(weather.high), degrees(weather.low), weather.sky, weather.humidity]);
    p[62..].copy_from_slice(&[0xaa, 0x55]);
    p
}

/// 끝 표시가 14번에 있는 짧은 묶음이다.
fn light_block(keys: &Keys) -> Result<[u8; PACKET]> {
    let level = 1..=5;
    ensure!((1..=EFFECTS.len() as u8).contains(&keys.effect) && level.contains(&keys.brightness) && level.contains(&keys.speed), "조명 설정값이 올바르지 않습니다.");
    let mut p = [0; PACKET];
    p[0] = if keys.effect as usize == EFFECTS.len() { 0 } else { keys.effect };
    p[1..4].copy_from_slice(&keys.color.unwrap_or([255, 0, 0]));
    // 여러 색으로 바뀌는 효과인가. 0이면 고른 색만 나오는 것을 실제 키보드에서 확인했다(7번 효과).
    p[8] = keys.color.is_none() as u8;
    (p[9], p[10]) = (keys.brightness, keys.speed);
    p[14..16].copy_from_slice(&[0xaa, 0x55]);
    Ok(p)
}

/// 두 값은 늘 함께 기록된다.
fn power_block(keys: &Keys) -> Result<[u8; PACKET]> {
    let (Some(sleep @ 0..=3), Some(response @ 1..=5)) = (keys.sleep, keys.response) else {
        bail!("절전 시간과 응답 속도를 모두 골라 주세요.");
    };
    let mut p = [0; PACKET];
    (p[1], p[6], p[8]) = (1, sleep, response);
    p[62..].copy_from_slice(&[0xaa, 0x55]);
    Ok(p)
}

struct Keyboard(HANDLE);
impl Drop for Keyboard {
    fn drop(&mut self) {
        unsafe { let _ = CloseHandle(self.0); }
    }
}

impl Keyboard {
    fn open() -> Result<Self> {
        // SAFETY: 버퍼 길이는 API가 알려 준 값이고, 핸들은 Drop에서 닫는다.
        unsafe {
            let guid = HidD_GetHidGuid();
            let (mut size, flags) = (0, CM_GET_DEVICE_INTERFACE_LIST_PRESENT);
            ensure!(CM_Get_Device_Interface_List_SizeW(&mut size, &guid, None, flags) == CR_SUCCESS, "USB 장치 목록을 읽을 수 없습니다.");
            let mut list = vec![0; size as usize];
            ensure!(CM_Get_Device_Interface_ListW(&guid, None, &mut list, flags) == CR_SUCCESS, "USB 장치 목록을 읽을 수 없습니다.");
            let path = list.split(|c| *c == 0).map(String::from_utf16_lossy)
                .find(|p| p.to_lowercase().contains("vid_0c45&pid_800a&mi_03"))
                .context("USB로 연결된 L99 키보드를 찾을 수 없습니다. 유선(USB) 모드인지 확인해 주세요.")?;
            let path = wide(path);
            let handle = CreateFileW(PCWSTR(path.as_ptr()), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_READ | FILE_SHARE_WRITE,
                None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).context("키보드 연결을 열 수 없습니다.")?;
            let keyboard = Self(handle);
            let mut data = PHIDP_PREPARSED_DATA::default();
            ensure!(HidD_GetPreparsedData(handle, &mut data), "키보드 정보를 읽을 수 없습니다.");
            let mut caps = HIDP_CAPS::default();
            let status = HidP_GetCaps(data, &mut caps);
            HidD_FreePreparsedData(data);
            ensure!(status == HIDP_STATUS_SUCCESS && caps.FeatureReportByteLength as usize == PACKET + 1, "검증된 L99 키보드와 일치하지 않습니다.");
            Ok(keyboard)
        }
    }

    fn write(&self, data: &[u8; PACKET]) -> bool {
        let mut report = [0; PACKET + 1];
        report[1..].copy_from_slice(data);
        let sent = unsafe { HidD_SetFeature(self.0, report.as_ptr().cast(), report.len() as u32) };
        sleep(Duration::from_millis(35));
        sent
    }

    fn exchange(&self, data: &[u8; PACKET]) -> Option<[u8; PACKET]> {
        self.exchange_after(data, Duration::from_millis(10))
    }

    fn exchange_after(&self, data: &[u8; PACKET], pause: Duration) -> Option<[u8; PACKET]> {
        let mut report = [0; PACKET + 1];
        report[1..].copy_from_slice(data);
        let size = report.len() as u32;
        let sent = unsafe { HidD_SetFeature(self.0, report.as_ptr().cast(), size) };
        sleep(pause);
        report.fill(0);
        let received = sent && unsafe { HidD_GetFeature(self.0, report.as_mut_ptr().cast(), size) };
        sleep(pause);
        received.then(|| report[1..].try_into().unwrap())
    }

    /// 조명 효과 처리로 바쁘면 받지 않을 수 있어 잠시 기다렸다 다시 묻는다.
    fn command(&self, request: [u8; PACKET]) -> Result<()> {
        for _ in 0..20 {
            if self.exchange(&request).is_some_and(|r| r[..2] == request[..2] && r[3] & 1 != 0) {
                return Ok(());
            }
            sleep(Duration::from_millis(50));
        }
        bail!("키보드가 응답하지 않습니다. AULA 프로그램을 닫고 다시 시도해 주세요.")
    }
}

/// 개발 중에 키보드를 건드리지 않고 화면만 볼 때 쓴다.
pub fn offline() -> bool {
    cfg!(debug_assertions) && std::env::var_os("L99_OFFLINE").is_some()
}

/// 묶음을 순서대로 보내고 확정한다. 중간에 실패하면 확정하지 않고 멈추며, 다시 보내지 않는다.
fn send(request: [u8; PACKET], blocks: &[[u8; PACKET]]) -> Result<()> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if offline() {
        return Ok(());
    }
    let keyboard = Keyboard::open()?;
    keyboard.put(&[command(BEGIN, 0), request], blocks)?;
    keyboard.command(command(END, 0))
}

impl Keyboard {
    fn put(&self, requests: &[[u8; PACKET]], blocks: &[[u8; PACKET]]) -> Result<()> {
        for request in requests {
            self.command(*request)?;
        }
        const FAILED: &str = "키보드에 값을 보내지 못했습니다.";
        // 제조사 프로그램은 묶음이 하나일 때만 답을 읽는다. 키 표처럼 여럿이면 끝까지 쓰기만 하고 확정한다.
        match blocks {
            [only] => { self.exchange(only).context(FAILED)?; }
            _ => ensure!(blocks.iter().all(|block| self.write(block)), FAILED),
        }
        self.command(command(COMMIT, 0))
    }
}

/// 음악 화면의 막대. 1초에 스무 번쯤 보내므로 연결을 열어 둔다.
pub struct Bars(Option<Keyboard>);
/// 한 번 보내는 데 걸리는 시간.
pub const BARS_TIME: Duration = Duration::from_millis(30);
const BARS_PAUSE: Duration = Duration::from_millis(5);

/// 막대 색, 막대 뒤 배경(0은 없음), 배경 밝기 다음에 높이가 온다. 이 묶음에만 끝 표시가 없다.
fn bars_block(color: u8, levels: &[u8; BARS]) -> [u8; PACKET] {
    let mut p = [0; PACKET];
    (p[0], p[2]) = (color, 100);
    levels.iter().zip(&mut p[3..]).for_each(|(level, b)| *b = (*level).min(100));
    p
}

impl Bars {
    pub fn open() -> Result<Self> {
        Ok(Self(if offline() { None } else { Some(Keyboard::open()?) }))
    }

    pub fn send(&self, color: u8, levels: &[u8; BARS]) -> Result<()> {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let Some(keyboard) = &self.0 else { return Ok(()) };
        // 다른 명령과 달리 확정이 먼저 온다.
        for packet in [command(COMMIT, 0), command(SET_BARS, 1), bars_block(color, levels)] {
            keyboard.exchange_after(&packet, BARS_PAUSE).context("음악 막대를 보내지 못했습니다. 유선(USB) 연결을 확인해 주세요.")?;
        }
        Ok(())
    }

    /// 막대는 마지막 높이로 멈춰 있고 조명도 음악 모드로 남는다. 그래서 막대를 내리고 조명을 다시 보낸다.
    pub fn finish(self, color: u8, keys: &Keys) {
        if self.send(color, &[0; BARS]).is_ok() {
            drop(self);
            let _ = set_light(keys);
        }
    }
}

pub fn sync_time() -> Result<()> {
    send_status(Load::default(), None)
}

/// 지금 시각과 함께 PC 상태와 날씨를 보낸다. 없는 값은 0으로 보인다.
pub fn send_status(load: Load, weather: Option<Weather>) -> Result<()> {
    send(command(SET_TIME, 1), &[time_block(&unsafe { GetLocalTime() }, load, weather.unwrap_or_default())])
}

pub fn set_light(keys: &Keys) -> Result<()> {
    send(command(SET_LIGHT, 1), &[light_block(keys)?])
}

fn power_command() -> [u8; PACKET] {
    let mut request = command(SET_POWER, 1);
    request[2] = 1; // 이 명령에만 있는 값
    request
}

pub fn set_power(keys: &Keys) -> Result<()> {
    send(power_command(), &[power_block(keys)?])
}

/// 표 전체를 덮어쓴다. 목록에 없는 키는 원래 기능으로 돌아간다. 매크로가 있으면 먼저 넣는다.
pub fn set_keys(map: &Map, macros: &[Macro]) -> Result<()> {
    let keys = keymap::table(map, macros)?;
    if macros.iter().all(|m| m.steps.is_empty()) {
        return send(command(SET_KEYS, keys.len() as u8), &keys);
    }
    let recorded = macros::table(macros)?;
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if offline() {
        return Ok(());
    }
    // 제조사 프로그램과 같은 순서다. 끝맺음은 키 표까지 보낸 뒤 한 번만 한다.
    let keyboard = Keyboard::open()?;
    keyboard.put(&[command(BEGIN, 0), command(BEGIN_MACROS, 0), command(SET_MACROS, recorded.len() as u8)], &recorded)?;
    keyboard.put(&[command(BEGIN, 0), command(SET_KEYS, keys.len() as u8)], &keys)?;
    keyboard.command(command(END, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_matches_vendor_capture() {
        // save_to_gif_16.pcapng: 2026-08-01(토) 05:14:50, CPU 6% 44℃, GPU 6% 40℃, 26℃(34/25), 구름, 습도 95%.
        let t = SYSTEMTIME { wYear: 2026, wMonth: 8, wDayOfWeek: 6, wDay: 1, wHour: 5, wMinute: 14, wSecond: 50, wMilliseconds: 0 };
        let (load, weather) = (Load { cpu: 6, cpu_heat: 44, gpu: 6, gpu_heat: 40 }, Weather { now: 26, high: 34, low: 25, sky: 0, humidity: 95 });
        let block = time_block(&t, load, weather);
        assert_eq!(block[..22], [0, 1, 0x5a, 0x1a, 8, 1, 5, 0x0e, 0x32, 0, 6, 0, 0, 6, 0x2c, 6, 0x28, 0x1a, 0x22, 0x19, 0, 0x5f]);
        assert_eq!(block[22..62], [0; 40]);
        assert_eq!(time_block(&t, load, Weather { now: -4, high: 2, low: -8, ..weather })[17..20], [0, 2, 0]);
        assert_eq!(block[62..], [0xaa, 0x55]);
        assert_eq!(command(SET_TIME, 1)[..9], [4, 0x28, 0, 0, 0, 0, 0, 0, 1]);
    }

    /// save_to_gif_17.pcapng의 첫 묶음. 배경만 끈 값(8 → 0)으로 바꿨다.
    #[test]
    fn bars_match_vendor_capture() {
        let mut levels = [0; BARS];
        levels[..5].copy_from_slice(&[25, 30, 12, 4, 1]);
        let block = bars_block(4, &levels);
        assert_eq!(block[..8], [4, 0, 100, 25, 30, 12, 4, 1]);
        assert_eq!(block[8..], [0; 56]);
        assert_eq!(bars_block(4, &[255; BARS])[3..21], [[100; 17].as_slice(), &[0]].concat());
        assert_eq!(command(SET_BARS, 1)[..9], [4, 0x78, 0, 0, 0, 0, 0, 0, 1]);
    }

    /// 기대값은 gavindi/Aula_L99_Linux의 build_effect_blocks·build_settings_transfer가 만든 것이다.
    #[test]
    fn light_and_power_match_reference() {
        let keys = Keys { effect: 5, color: None, brightness: 5, speed: 5, sleep: Some(2), response: Some(4) };
        let block = light_block(&keys).unwrap();
        assert_eq!(block[..16], [5, 255, 0, 0, 0, 0, 0, 0, 1, 5, 5, 0, 0, 0, 0xaa, 0x55]);
        assert_eq!(block[16..], [0; 48]);
        let block = light_block(&Keys { effect: 7, color: Some([1, 2, 3]), brightness: 3, speed: 1, ..keys }).unwrap();
        assert_eq!(block[..16], [7, 1, 2, 3, 0, 0, 0, 0, 0, 3, 1, 0, 0, 0, 0xaa, 0x55]);
        assert_eq!(light_block(&Keys { effect: 20, ..keys }).unwrap()[0], 0); // 조명 끄기
        let block = power_block(&keys).unwrap();
        assert_eq!(block[..10], [0, 1, 0, 0, 0, 0, 2, 0, 4, 0]);
        assert_eq!((&block[10..62], &block[62..]), (&[0; 52][..], &[0xaa, 0x55][..]));
        assert_eq!(power_command()[..9], [4, 0x17, 1, 0, 0, 0, 0, 0, 1]);
    }

    /// 손으로 고친 설정 파일의 엉뚱한 값은 키보드로 보내지 않는다.
    #[test]
    fn bad_values_are_refused() {
        let good = Keys::default();
        assert!(light_block(&good).is_ok());
        for bad in [Keys { effect: 0, ..good }, Keys { effect: 21, ..good }, Keys { brightness: 6, ..good }, Keys { speed: 0, ..good }] {
            assert!(light_block(&bad).is_err());
        }
        for (sleep, response) in [(None, Some(1)), (Some(1), None), (Some(4), Some(1)), (Some(0), Some(0)), (Some(0), Some(6))] {
            assert!(power_block(&Keys { sleep, response, ..good }).is_err());
        }
    }

    /// 연결된 키보드를 열어 식별만 한다. 아무것도 보내지 않는다.
    #[test]
    #[ignore = "실제 키보드가 필요합니다"]
    fn opens_connected_keyboard() { Keyboard::open().unwrap(); }
}
