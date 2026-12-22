//! 키보드 화면에 보여 줄 날씨. 가입이나 키가 필요 없는 Open-Meteo(open-meteo.com, CC BY 4.0)에서 받는다.
//! 보내는 것은 고른 도시의 대략적인 좌표뿐이고, 지역을 고르기 전에는 아무것도 요청하지 않는다.
use crate::wide;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::ffi::c_void;
use windows::Win32::Networking::WinHttp::*;
use windows::core::{PCWSTR, w};

/// 이름, 위도, 경도.
pub const CITIES: [(&str, f32, f32); 20] = [
    ("서울", 37.6, 127.0), ("인천", 37.5, 126.7), ("수원", 37.3, 127.0), ("춘천", 37.9, 127.7), ("강릉", 37.8, 128.9),
    ("청주", 36.6, 127.5), ("천안", 36.8, 127.1), ("세종", 36.5, 127.3), ("대전", 36.4, 127.4), ("전주", 35.8, 127.1),
    ("광주", 35.2, 126.9), ("목포", 34.8, 126.4), ("여수", 34.8, 127.7), ("대구", 35.9, 128.6), ("안동", 36.6, 128.7),
    ("포항", 36.0, 129.4), ("울산", 35.5, 129.3), ("부산", 35.2, 129.1), ("창원", 35.2, 128.7), ("제주", 33.5, 126.5),
];

/// 키보드가 그림으로 보여 줄 수 있는 여섯 가지. 순서가 보내는 번호다.
pub const SKIES: [&str; 6] = ["흐림", "맑음", "약한 눈", "천둥", "비", "많은 눈"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Weather { pub now: i32, pub high: i32, pub low: i32, pub sky: u8, pub humidity: u8 }

#[derive(Deserialize)]
struct Answer { current: Current, daily: Daily }
#[derive(Deserialize)]
struct Current { temperature_2m: f32, relative_humidity_2m: f32, weather_code: u8 }
#[derive(Deserialize)]
struct Daily { temperature_2m_max: Vec<f32>, temperature_2m_min: Vec<f32> }

/// 세계기상기구의 날씨 번호를 키보드의 여섯 가지로 줄인다.
fn sky(code: u8) -> u8 {
    match code {
        0 | 1 => 1,
        71..=73 | 77 | 85 => 2,
        74..=76 | 86 => 5,
        95..=99 => 3,
        51..=67 | 80..=82 => 4,
        _ => 0,
    }
}

fn parse(json: &[u8]) -> Result<Weather> {
    let Answer { current, daily } = serde_json::from_slice(json).context("날씨 정보를 이해할 수 없습니다.")?;
    let first = |v: &[f32]| v.first().map(|t| t.round() as i32).context("날씨 정보에 오늘의 기온이 없습니다.");
    Ok(Weather {
        now: current.temperature_2m.round() as i32,
        high: first(&daily.temperature_2m_max)?,
        low: first(&daily.temperature_2m_min)?,
        sky: sky(current.weather_code),
        humidity: current.relative_humidity_2m.clamp(0.0, 100.0).round() as u8,
    })
}

pub fn fetch(city: &str) -> Result<Weather> {
    let (_, latitude, longitude) = CITIES.iter().find(|c| c.0 == city).context("모르는 지역입니다.")?;
    let path = format!("/v1/forecast?latitude={latitude}&longitude={longitude}&current=temperature_2m,relative_humidity_2m,weather_code\
        &daily=temperature_2m_max,temperature_2m_min&timezone=Asia%2FSeoul&forecast_days=1");
    parse(&get(w!("api.open-meteo.com"), &path).context("날씨를 받지 못했습니다. 인터넷 연결을 확인해 주세요.")?)
}

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        ensure!(!raw.is_null(), windows::core::Error::from_thread());
        Ok(Self(raw))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { let _ = WinHttpCloseHandle(self.0); }
    }
}

fn get(host: PCWSTR, path: &str) -> Result<Vec<u8>> {
    const LIMIT: usize = 64 * 1024;
    let path = wide(path);
    // SAFETY: 문자열과 버퍼는 호출하는 동안 살아 있고, 핸들은 만든 순서의 반대로 닫힌다.
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("L99-KR"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 10_000)?;
        let server = Handle::new(WinHttpConnect(session.0, host, 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(server.0, w!("GET"), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let (mut status, mut size) = (0u32, 4);
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some((&raw mut status).cast()), &mut size, std::ptr::null_mut())?;
        ensure!(status == 200, "서버가 {status}로 답했습니다.");
        let (mut body, mut chunk) = (vec![], [0u8; 4096]);
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read)?;
            if read == 0 {
                return Ok(body);
            }
            body.extend(&chunk[..read as usize]);
            ensure!(body.len() <= LIMIT, "답이 너무 깁니다.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_answer() {
        let json = br#"{"latitude":37.6,"current_units":{"temperature_2m":"C"},"current":{"time":"2026-12-22T17:00","interval":900,"temperature_2m":-3.6,"relative_humidity_2m":41,"weather_code":73},
            "daily":{"time":["2026-12-22"],"temperature_2m_max":[2.4],"temperature_2m_min":[-7.5]}}"#;
        assert_eq!(parse(json).unwrap(), Weather { now: -4, high: 2, low: -8, sky: 2, humidity: 41 });
        for bad in [&b"{}"[..], b"<html>", br#"{"current":{"temperature_2m":1,"relative_humidity_2m":1,"weather_code":1},"daily":{"temperature_2m_max":[],"temperature_2m_min":[]}}"#] {
            assert!(parse(bad).is_err());
        }
    }

    #[test]
    fn every_weather_code_has_a_picture() {
        assert!((0..=255).all(|code| (sky(code) as usize) < SKIES.len()));
        let names = [0, 3, 45, 61, 75, 81, 86, 95].map(|code| SKIES[sky(code) as usize]);
        assert_eq!(names, ["맑음", "흐림", "흐림", "비", "많은 눈", "비", "많은 눈", "천둥"]);
        assert!(fetch("없는 곳").is_err());
    }

    #[test]
    #[ignore = "인터넷이 필요합니다"]
    fn asks_the_real_service() { println!("{:?}", fetch("서울").unwrap()); }
}
