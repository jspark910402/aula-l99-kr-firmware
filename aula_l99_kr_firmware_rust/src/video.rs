//! 영상 파일에서 장면을 꺼낸다. Windows에 들어 있는 Media Foundation을 쓰므로 따로 설치할 것이 없다.
use crate::wide;
use anyhow::{Context, Result, bail, ensure};
use image::{Rgba, RgbaImage, imageops};
use std::path::Path;
use windows::Win32::{Media::MediaFoundation::*, System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize, StructuredStorage::PROPVARIANT}};
use windows::core::{GUID, PCWSTR};

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const CANNOT_OPEN: &str = "이 영상은 이 PC에서 열 수 없습니다. MP4(H.264)로 바꾸거나, HEVC 영상이면 Microsoft Store에서 'HEVC 비디오 확장'을 설치해 주세요.";

/// Media Foundation을 쓰는 동안 살아 있어야 한다. 만든 스레드에서만 쓴다.
struct Session { com: bool }
impl Session {
    fn start() -> Result<Self> {
        unsafe {
            let session = Self { com: CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_LITE) {
                if session.com {
                    CoUninitialize();
                }
                std::mem::forget(session);
                return Err(e).context("Windows의 영상 기능을 쓸 수 없습니다. Windows N이면 '미디어 기능 팩'을 설치해 주세요.");
            }
            Ok(session)
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            if self.com {
                CoUninitialize();
            }
        }
    }
}

/// 풀린 장면이 메모리에 놓인 모양.
#[derive(Clone, Copy, Default)]
struct Shape { width: u32, height: u32, stride: i32, crop: (u32, u32, u32, u32), rotation: u32 }

pub struct Scene { pub ms: u32, sample: IMFSample, shape: Shape }

// 필드는 적힌 순서대로 해제된다. 세션은 마지막이어야 한다.
pub struct Video {
    reader: IMFSourceReader,
    shape: Shape,
    pub duration: u32,
    _session: Session,
}

fn pair(kind: &IMFMediaType, key: &GUID) -> Option<(u32, u32)> {
    let v = unsafe { kind.GetUINT64(key) }.ok()?;
    Some(((v >> 32) as u32, v as u32))
}

impl Video {
    pub fn open(path: &Path) -> Result<Self> {
        let session = Session::start()?;
        let path = wide(path);
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 1)?;
            let attributes = attributes.context(CANNOT_OPEN)?;
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let reader = MFCreateSourceReaderFromURL(PCWSTR(path.as_ptr()), &attributes).context(CANNOT_OPEN)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(STREAM, true).context("영상이 들어 있지 않은 파일입니다.")?;
            let native = reader.GetNativeMediaType(STREAM, 0).context(CANNOT_OPEN)?;
            let rotation = native.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0);
            let wanted = MFCreateMediaType()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(STREAM, None, &wanted).context(CANNOT_OPEN)?;
            let length = reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION).ok();
            let length = length.and_then(|v| u64::try_from(&v).ok()).context("영상의 길이를 알 수 없습니다.")?;
            let mut video = Self { reader, shape: Shape { rotation, ..Default::default() }, duration: (length / 10_000).min(u32::MAX as u64) as u32, _session: session };
            video.read_shape()?;
            Ok(video)
        }
    }

    fn read_shape(&mut self) -> Result<()> {
        unsafe {
            let kind = self.reader.GetCurrentMediaType(STREAM)?;
            let (width, height) = pair(&kind, &MF_MT_FRAME_SIZE).context(CANNOT_OPEN)?;
            ensure!(width > 0 && height > 0 && width as u64 * height as u64 <= 40_000_000, "영상의 가로세로가 너무 큽니다.");
            let stride = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(width as i32 * 4, |v| v as i32);
            // 1080 영상이 1088줄로 풀리는 것처럼 가장자리에 여분이 붙을 수 있다.
            let mut area = MFVideoArea::default();
            let bytes = std::slice::from_raw_parts_mut((&raw mut area).cast(), size_of::<MFVideoArea>());
            let known = kind.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None).is_ok();
            let (x, y) = (area.OffsetX.value.max(0) as u32, area.OffsetY.value.max(0) as u32);
            let (w, h) = (area.Area.cx.max(0) as u32, area.Area.cy.max(0) as u32);
            let inside = known && w > 0 && h > 0 && x + w <= width && y + h <= height;
            self.shape = Shape { width, height, stride, crop: if inside { (x, y, w, h) } else { (0, 0, width, height) }, ..self.shape };
        }
        Ok(())
    }

    /// 다음 장면. 끝나면 `None`.
    pub fn next(&mut self) -> Result<Option<Scene>> {
        loop {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            unsafe { self.reader.ReadSample(STREAM, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample)) }
                .context("영상을 읽는 중에 문제가 생겼습니다.")?;
            let has = |flag: MF_SOURCE_READER_FLAG| flags & flag.0 as u32 != 0;
            if has(MF_SOURCE_READERF_ERROR) {
                bail!("영상을 읽는 중에 문제가 생겼습니다.");
            }
            if has(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) {
                self.read_shape()?;
            }
            if let Some(sample) = sample {
                return Ok(Some(Scene { ms: (time.max(0) / 10_000) as u32, sample, shape: self.shape }));
            }
            if has(MF_SOURCE_READERF_ENDOFSTREAM) {
                return Ok(None);
            }
        }
    }

    /// `ms`보다 앞선 가까운 기준 장면으로 옮긴다. 정확한 위치까지는 `next`로 넘긴다.
    pub fn seek(&mut self, ms: u32) -> Result<()> {
        let at = PROPVARIANT::from(ms.min(self.duration.saturating_sub(1)) as i64 * 10_000);
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &at) }.context("이 영상은 원하는 위치로 옮길 수 없습니다.")
    }

    /// `ms`에 보이는 장면.
    pub fn at(&mut self, ms: u32) -> Result<RgbaImage> {
        self.seek(ms)?;
        let mut shown = self.next()?.context("영상에 장면이 없습니다.")?;
        while shown.ms < ms {
            match self.next()? {
                Some(next) if next.ms <= ms => shown = next,
                _ => break,
            }
        }
        shown.picture()
    }
}

impl Scene {
    pub fn picture(&self) -> Result<RgbaImage> {
        let Shape { width, height, stride, crop: (left, top, w, h), rotation } = self.shape;
        let row = stride.unsigned_abs() as usize;
        let im = unsafe {
            let buffer = self.sample.ConvertToContiguousBuffer()?;
            let (mut data, mut len) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut len))?;
            // SAFETY: Unlock 전까지 `len`바이트를 읽을 수 있다.
            let data = std::slice::from_raw_parts(data, len as usize);
            let fits = row >= width as usize * 4 && data.len() >= row * (height as usize - 1) + width as usize * 4;
            let im = fits.then(|| RgbaImage::from_fn(w, h, |x, y| {
                let line = if stride < 0 { height - 1 - top - y } else { top + y } as usize;
                let at = line * row + (left + x) as usize * 4;
                Rgba([data[at + 2], data[at + 1], data[at], 255])
            }));
            buffer.Unlock()?;
            im.context("영상 장면의 형식이 예상과 다릅니다.")?
        };
        Ok(match rotation {
            90 => imageops::rotate90(&im),
            180 => imageops::rotate180(&im),
            270 => imageops::rotate270(&im),
            _ => im,
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 시험용 MP4. 장면마다 `paint`가 정한 색을 칠한다.
    pub fn write(path: &Path, (w, h): (u32, u32), fps: u32, count: u32, rotation: u32, paint: impl Fn(u32, u32, u32) -> [u8; 3]) {
        let _session = Session::start().unwrap();
        let name = wide(path);
        unsafe {
            let writer = MFCreateSinkWriterFromURL(PCWSTR(name.as_ptr()), None, None).unwrap();
            let kind = |format: &GUID| {
                let kind = MFCreateMediaType().unwrap();
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
                kind.SetGUID(&MF_MT_SUBTYPE, format).unwrap();
                kind.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64).unwrap();
                kind.SetUINT64(&MF_MT_FRAME_RATE, (fps as u64) << 32 | 1).unwrap();
                kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1).unwrap();
                kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).unwrap();
                kind
            };
            let output = kind(&MFVideoFormat_H264);
            output.SetUINT32(&MF_MT_AVG_BITRATE, 4_000_000).unwrap();
            if rotation > 0 {
                output.SetUINT32(&MF_MT_VIDEO_ROTATION, rotation).unwrap();
            }
            let stream = writer.AddStream(&output).unwrap();
            let input = kind(&MFVideoFormat_RGB32);
            input.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4).unwrap();
            writer.SetInputMediaType(stream, &input, None).unwrap();
            writer.BeginWriting().unwrap();
            for i in 0..count {
                let size = w * h * 4;
                let buffer = MFCreateMemoryBuffer(size).unwrap();
                let mut data = std::ptr::null_mut();
                buffer.Lock(&mut data, None, None).unwrap();
                let pixels = std::slice::from_raw_parts_mut(data, size as usize);
                for (n, p) in pixels.chunks_exact_mut(4).enumerate() {
                    let [r, g, b] = paint(i, n as u32 % w, n as u32 / w);
                    p.copy_from_slice(&[b, g, r, 255]);
                }
                buffer.Unlock().unwrap();
                buffer.SetCurrentLength(size).unwrap();
                let sample = MFCreateSample().unwrap();
                sample.AddBuffer(&buffer).unwrap();
                sample.SetSampleTime(i as i64 * 10_000_000 / fps as i64).unwrap();
                sample.SetSampleDuration(10_000_000 / fps as i64).unwrap();
                writer.WriteSample(stream, &sample).unwrap();
            }
            writer.Finalize().unwrap();
        }
    }

    pub fn near(p: &Rgba<u8>, c: [u8; 3]) -> bool {
        (0..3).all(|i| p[i].abs_diff(c[i]) < 40)
    }

    #[test]
    fn reads_size_colors_and_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("시험 영상.mp4");
        // 위쪽 절반은 늘 파랗고, 아래쪽은 1초마다 빨강에서 초록으로 바뀐다. 높이 270은 16의 배수가 아니다.
        write(&path, (480, 270), 10, 20, 0, |i, _, y| if y < 135 { [0, 0, 255] } else if i < 10 { [255, 0, 0] } else { [0, 255, 0] });
        let mut video = Video::open(&path).unwrap();
        assert!(video.duration.abs_diff(2000) <= 100, "{}", video.duration);
        for (ms, below) in [(1500, [0, 255, 0]), (300, [255, 0, 0]), (0, [255, 0, 0]), (5000, [0, 255, 0])] {
            let im = video.at(ms).unwrap();
            assert_eq!(im.dimensions(), (480, 270));
            assert!(near(&im[(240, 5)], [0, 0, 255]) && near(&im[(240, 264)], below), "{ms} {:?} {:?}", im[(240, 5)], im[(240, 264)]);
        }
        drop(video);
        std::fs::write(&path, b"not a video").unwrap();
        assert!(Video::open(&path).is_err());
    }

    #[test]
    fn turns_phone_videos_upright() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r.mp4");
        write(&path, (320, 240), 10, 5, 90, |_, x, _| if x < 160 { [255, 0, 0] } else { [0, 0, 255] });
        let im = Video::open(&path).unwrap().at(0).unwrap();
        assert_eq!(im.dimensions(), (240, 320));
        // 회전 정보의 방향은 시계 방향이다. 왼쪽이 위로 온다.
        assert!(near(&im[(120, 10)], [255, 0, 0]) && near(&im[(120, 310)], [0, 0, 255]));
    }
}
