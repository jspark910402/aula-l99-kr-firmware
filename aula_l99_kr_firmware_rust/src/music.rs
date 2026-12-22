//! PC에서 나는 소리를 듣고 키보드 음악 화면의 막대를 움직인다.
//!
//! 키보드는 막대 높이만 받으므로 소리를 나누는 일은 여기서 한다. 소리는 어디에도 저장하지 않는다.
use crate::{keyboard::{self, Bars}, live::{Stop, Worker}, settings::Keys};
use anyhow::{Context, Result};
use std::{f32::consts::PI, sync::{Arc, Mutex}, time::{Duration, Instant}};
use windows::Win32::{Media::Audio::*, System::Com::*};

/// 화면에 보이는 막대 수.
pub const BARS: usize = 17;
/// 막대 색. 순서가 곧 보내는 값이다.
pub const COLORS: [&str; 11] = ["초록·노랑·빨강", "무지개", "거꾸로 무지개", "그러데이션", "색 순환", "흰색", "빨강", "주황", "노랑", "초록", "파랑"];

const RATE: usize = 48_000;
const WINDOW: usize = 2048;
const LOW: f32 = 40.0;
const HIGH: f32 = 16_000.0;
/// 이보다 작은 소리는 막대가 0이다.
const FLOOR: f32 = -60.0;
/// 제조사 프로그램의 간격.
const FRAME: Duration = Duration::from_millis(47);
/// 한 번에 내려가는 가장 큰 폭. 올라갈 때는 바로 올라간다.
const FALL: u8 = 9;
/// 소리가 이만큼 없으면 조명을 돌려주고 쉰다.
const QUIET: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_secs(5);

/// 막대 색과, 끝난 뒤 되돌릴 조명. 움직이는 중에 바꿀 수 있다.
pub type Tune = Arc<Mutex<(u8, Keys)>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State { Playing, Waiting, Failed(String) }

/// 길이가 2의 거듭제곱인 자료의 주파수 크기(앞 절반).
fn spectrum(samples: &[f32]) -> Vec<f32> {
    let n = samples.len();
    let mut re: Vec<f32> = (0..n).map(|i| {
        let from = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());
        samples[from] * (0.5 - 0.5 * (2.0 * PI * from as f32 / n as f32).cos())
    }).collect();
    let mut im = vec![0.0; n];
    let mut half = 1;
    while half < n {
        for k in 0..half {
            let (sin, cos) = (-PI * k as f32 / half as f32).sin_cos();
            for a in (k..n).step_by(half * 2) {
                let b = a + half;
                let (x, y) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        half *= 2;
    }
    // 창 함수 때문에 절반으로 준 크기를 되돌려, 가장 큰 순음이 1이 되게 한다.
    re.iter().zip(&im).take(n / 2).map(|(x, y)| x.hypot(*y) * 4.0 / n as f32).collect()
}

/// 낮은 소리부터 막대 높이 0~100.
fn levels(samples: &[f32]) -> [u8; BARS] {
    let bins = spectrum(samples);
    let edge = |i: usize| (LOW * (HIGH / LOW).powf(i as f32 / BARS as f32) * samples.len() as f32 / RATE as f32).round() as usize;
    std::array::from_fn(|i| {
        let (from, to) = (edge(i).max(1), edge(i + 1).max(edge(i).max(1) + 1));
        let peak = bins[from..to.min(bins.len())].iter().fold(0f32, |a, b| a.max(*b));
        ((20.0 * peak.max(1e-9).log10() / -FLOOR + 1.0) * 100.0).round().clamp(0.0, 100.0) as u8
    })
}

fn settle(before: [u8; BARS], now: [u8; BARS]) -> [u8; BARS] {
    std::array::from_fn(|i| now[i].max(before[i].saturating_sub(FALL)))
}

/// 기본 재생 장치로 나가는 소리.
struct Ear { capture: IAudioCaptureClient, client: IAudioClient, device: String }
impl Drop for Ear {
    fn drop(&mut self) {
        unsafe { let _ = self.client.Stop(); }
    }
}

fn speaker() -> Result<(IMMDevice, String)> {
    // SAFETY: GetId가 할당한 문자열은 읽은 뒤 바로 돌려준다.
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = all.GetDefaultAudioEndpoint(eRender, eConsole).context("소리를 내는 장치가 없습니다.")?;
        let id = device.GetId()?;
        let name = id.to_string();
        CoTaskMemFree(Some(id.0.cast()));
        Ok((device, name?))
    }
}

impl Ear {
    fn open() -> Result<Self> {
        const FLOAT: u16 = 3;
        let format = WAVEFORMATEX { wFormatTag: FLOAT, nChannels: 2, nSamplesPerSec: RATE as u32, nAvgBytesPerSec: RATE as u32 * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
        let (speaker, device) = speaker()?;
        unsafe {
            let client: IAudioClient = speaker.Activate(CLSCTX_ALL, None).context("PC 소리를 들을 수 없습니다.")?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                2_000_000, 0, &format, None).context("PC 소리를 들을 수 없습니다.")?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self { capture, client, device })
        }
    }

    /// 그동안 난 소리를 한 줄로 합쳐 붙인다.
    fn read(&self, into: &mut Vec<f32>) -> Result<()> {
        // SAFETY: GetBuffer가 준 포인터는 ReleaseBuffer 전까지 frames개의 두 채널 f32를 가리킨다.
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    into.extend(std::iter::repeat_n(0.0, frames as usize));
                } else {
                    into.extend(std::slice::from_raw_parts(data.cast::<[f32; 2]>(), frames as usize).iter().map(|[l, r]| (l + r) / 2.0));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }

    /// 사용자가 스피커를 이어폰 등으로 바꾸었는가.
    fn moved(&self) -> bool {
        speaker().is_ok_and(|(_, id)| id != self.device)
    }
}

/// 막대를 움직이기 시작한다. 멈추면 막대를 내리고 조명을 되돌린다.
pub fn start(tune: Tune, report: impl Fn(State) + Send + 'static) -> Worker {
    Worker::start(move |stop| {
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut last = None;
        let mut tell = |state: State| {
            if last.as_ref() != Some(&state) {
                last = Some(state.clone());
                report(state);
            }
        };
        loop {
            // 장치가 바뀌거나 케이블이 빠지면 처음부터 다시 잇는다.
            match play(stop, &tune, &mut tell) {
                Ok(()) if stop.asked() => break,
                Ok(()) => {}
                Err(e) => {
                    tell(State::Failed(format!("{e:#}")));
                    if !stop.wait(RETRY) {
                        break;
                    }
                }
            }
        }
        if com.is_ok() {
            unsafe { CoUninitialize() };
        }
    })
}

fn play(stop: &Stop, tune: &Tune, tell: &mut impl FnMut(State)) -> Result<()> {
    let ear = Ear::open()?;
    let tuned = || *tune.lock().unwrap_or_else(|e| e.into_inner());
    let finish = |bars: Bars| { let (color, keys) = tuned(); bars.finish(color, &keys) };
    let mut bars: Option<Bars> = None;
    let (mut sound, mut shown) = (vec![0.0; WINDOW], [0; BARS]);
    let (mut heard, mut checked) = (Instant::now(), Instant::now());
    tell(State::Waiting);
    let result = loop {
        if !stop.wait(if bars.is_some() { FRAME.saturating_sub(keyboard::BARS_TIME) } else { FRAME }) {
            break Ok(());
        }
        let before = sound.len();
        if let Err(e) = ear.read(&mut sound) {
            break Err(e.context("PC 소리를 더 들을 수 없습니다."));
        }
        // 재생이 멈추면 소리가 아예 오지 않는다.
        if sound.len() == before {
            sound.extend([0.0; RATE / 20]);
        }
        sound.drain(..sound.len() - WINDOW);
        if checked.elapsed() > Duration::from_secs(2) {
            checked = Instant::now();
            if ear.moved() {
                break Ok(());
            }
        }
        shown = settle(shown, levels(&sound));
        if shown.iter().any(|l| *l > 0) {
            heard = Instant::now();
        } else if bars.is_none() {
            continue;
        }
        if keyboard::is_paused() {
            continue;
        }
        if heard.elapsed() > QUIET {
            if let Some(bars) = bars.take() {
                finish(bars);
            }
            tell(State::Waiting);
            continue;
        }
        if bars.is_none() {
            bars = Some(Bars::open()?);
        }
        if let Some(bars) = &bars {
            bars.send(tuned().0, &shown)?;
        }
        tell(State::Playing);
    };
    if let Some(bars) = bars {
        finish(bars);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, size: f32) -> Vec<f32> {
        (0..WINDOW).map(|i| size * (2.0 * PI * hz * i as f32 / RATE as f32).sin()).collect()
    }

    #[test]
    fn a_tone_moves_its_own_bar() {
        assert_eq!(levels(&vec![0.0; WINDOW]), [0; BARS]);
        for i in 3..BARS {
            let hz = LOW * (HIGH / LOW).powf((i as f32 + 0.5) / BARS as f32);
            let all = levels(&tone(hz, 1.0));
            assert_eq!((0..BARS).max_by_key(|i| all[*i]), Some(i), "{hz}: {all:?}");
            assert!(all[i] >= 97, "{all:?}");
            // 10분의 1 크기는 20dB, 곧 60dB의 3분의 1만큼 낮다.
            assert!((all[i] as i32 - levels(&tone(hz, 0.1))[i] as i32 - 33).abs() <= 1);
        }
        assert!(levels(&tone(60.0, 1.0))[..3].iter().any(|l| *l > 90));
        assert_eq!(levels(&tone(1000.0, 0.0005)), [0; BARS]);
    }

    #[test]
    fn bars_fall_slowly() {
        assert_eq!(settle([50; BARS], [0; BARS]), [50 - FALL; BARS]);
        assert_eq!(settle([5; BARS], [80; BARS]), [80; BARS]);
        assert_eq!(settle([5; BARS], [0; BARS]), [0; BARS]);
    }

    /// 이 PC에서 실제로 듣는다. 소리가 나는 장치가 있어야 한다.
    #[test]
    #[ignore = "소리 장치가 필요합니다"]
    fn hears_this_pc() {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().unwrap();
        let ear = Ear::open().unwrap();
        assert!(!ear.moved());
        let mut sound = vec![];
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(50));
            ear.read(&mut sound).unwrap();
        }
        eprintln!("{}개, 가장 큰 값 {}", sound.len(), sound.iter().fold(0f32, |a, b| a.max(b.abs())));
        if sound.len() >= WINDOW {
            eprintln!("{:?}", levels(&sound[sound.len() - WINDOW..]));
        }
    }
}
