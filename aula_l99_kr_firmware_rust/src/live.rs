//! 편집기가 켜져 있는 동안 키보드에 계속 보내는 값. 하나씩 따로 켜고 끈다.
use crate::{keyboard, monitor::{Load, Monitor}, weather::{self, Weather}};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, thread, time::{Duration, Instant}};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Live {
    /// PC 상태를 보내는가.
    pub status: bool,
    /// 날씨를 받을 지역. 없으면 날씨를 받지 않는다.
    pub city: Option<String>,
    /// 화면의 음악 막대를 움직이는가.
    pub music: bool,
    /// 조명을 음악에 맞춰 움직이는가. 예전 설정에는 없고, 그때는 막대와 함께 움직였다.
    pub light: Option<bool>,
    /// 음악에 맞춰 움직이는 조명 색. `music::COLORS`에 있는 값이다.
    pub bars: u8,
    /// 노래 제목을 보여 주는가.
    pub title: bool,
}
impl Default for Live {
    fn default() -> Self {
        Self { status: false, city: None, music: false, light: None, bars: 4, title: false } // 4는 제조사 프로그램의 처음 색
    }
}

impl Live {
    pub fn lights(&self) -> bool {
        self.light.unwrap_or(self.music)
    }

    /// 막대와 조명 가운데 하나만 바꾼다. 다른 쪽은 그대로다.
    pub fn switch(&mut self, bars: bool) {
        let light = self.lights();
        self.light = Some(light ^ !bars);
        self.music ^= bars;
    }
}

/// 제조사 프로그램은 1초마다 보낸다. 다른 전송을 막지 않도록 조금 느리게 한다.
const PERIOD: Duration = Duration::from_secs(3);
const RETRY: Duration = Duration::from_secs(10);
const WEATHER_PERIOD: Duration = Duration::from_secs(30 * 60);
const WEATHER_RETRY: Duration = Duration::from_secs(5 * 60);

/// 뒤에서 도는 일. 버리면 곧 멈춘다.
pub struct Worker(Arc<AtomicBool>, thread::JoinHandle<()>);
impl Drop for Worker {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}
impl Worker {
    pub(crate) fn start(work: impl FnOnce(&Stop) + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Stop(stop.clone());
        Self(stop, thread::spawn(move || work(&seen)))
    }

    /// 뒷정리까지 끝나기를 잠시 기다린다. 프로그램을 끝낼 때 쓴다.
    pub fn finish(self) {
        self.0.store(true, Relaxed);
        let until = Instant::now() + Duration::from_secs(3);
        while !self.1.is_finished() && Instant::now() < until {
            thread::sleep(Duration::from_millis(20));
        }
    }
}

pub(crate) struct Stop(Arc<AtomicBool>);
impl Stop {
    pub fn asked(&self) -> bool {
        self.0.load(Relaxed)
    }
    /// 멈추라는 말이 없으면 기다린 뒤 참.
    pub fn wait(&self, time: Duration) -> bool {
        let until = Instant::now() + time;
        while !self.asked() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            thread::sleep(left.min(Duration::from_millis(100)));
        }
        false
    }
}

/// 마지막으로 보낸 값과 날씨, 또는 보내지 못한 이유.
pub struct Report { pub load: Load, pub weather: Option<Result<Weather, String>>, pub sent: Result<(), String> }

/// PC 상태와 날씨를 보내기 시작한다. 시계도 함께 맞춰진다.
pub fn status(city: Option<String>, report: impl Fn(Report) + Send + 'static) -> Worker {
    Worker::start(move |stop| {
        let weather = Arc::new(Mutex::new(None));
        // 날씨 서버가 느려도 PC 상태는 계속 보낸다.
        let _weather = city.map(|city| {
            let weather = weather.clone();
            Worker::start(move |stop| loop {
                let fresh = weather::fetch(&city).map_err(|e| format!("{e:#}"));
                let period = if fresh.is_ok() { WEATHER_PERIOD } else { WEATHER_RETRY };
                let mut last = weather.lock().unwrap();
                // 잠깐 받지 못하면 전의 값을 그대로 쓴다.
                if fresh.is_ok() || !matches!(*last, Some(Ok(_))) {
                    *last = Some(fresh);
                }
                drop(last);
                if !stop.wait(period) {
                    return;
                }
            })
        });
        let Ok(monitor) = Monitor::new() else {
            return report(Report { load: Load::default(), weather: None, sent: Err("PC 상태를 읽을 수 없습니다.".into()) });
        };
        let mut pause = Duration::from_secs(1);
        while stop.wait(pause) {
            pause = PERIOD;
            if keyboard::is_paused() {
                continue;
            }
            let (load, weather) = (monitor.read(), weather.lock().unwrap().clone());
            let sent = keyboard::send_status(load, weather.as_ref().and_then(|w| w.as_ref().ok()).copied()).map_err(|e| format!("{e:#}"));
            if sent.is_err() {
                pause = RETRY;
            }
            report(Report { load, weather, sent });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_and_lights_switch_apart() {
        let mut live: Live = serde_json::from_str(r#"{"music":true,"bars":6}"#).unwrap();
        assert!(live.music && live.lights(), "예전 설정은 함께 켜져 있다");
        live.switch(false);
        assert!(live.music && !live.lights());
        live.switch(true);
        assert!(!live.music && !live.lights());
        live.switch(false);
        assert!(!live.music && live.lights());
        assert!(!Live::default().lights());
    }

    #[test]
    fn worker_stops_when_dropped() {
        let (send, receive) = std::sync::mpsc::channel();
        let worker = Worker::start(move |stop| {
            while stop.wait(Duration::from_millis(5)) {
                let _ = send.send(());
            }
        });
        receive.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(worker);
        // 멈추면 보내는 쪽이 사라져 기다림이 끝난다.
        while receive.recv_timeout(Duration::from_secs(5)).is_ok() {}
        assert_eq!(receive.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
    }
}
