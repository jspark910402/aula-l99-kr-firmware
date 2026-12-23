//! 배경·사진 액자 이미지와 GIF, 영상을 키보드 화면 형식으로 바꾼다. 장치에는 쓰지 않는다.
//!
//! GIF 컨테이너는 제조사 기준 화면의 애니메이션을 풀어 다시 만들었을 때 바이트까지 같다.
use crate::{cut::{Area, Cut}, pixels::crc16, video::Video};
use anyhow::{Context, Result, bail, ensure};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageReader, Rgba, RgbaImage, codecs::gif::GifDecoder, imageops::{FilterType, crop_imm}};
use std::{fs::File, io::BufReader, path::Path};

pub const WIDTH: u32 = 320;
pub const HEIGHT: u32 = 480;
const PIXELS: usize = (WIDTH * HEIGHT) as usize;
/// 제조사 프로그램의 최대 프레임 수.
const MAX_FRAMES: usize = 200;
/// 영상으로 다루는 확장자.
pub const VIDEOS: [&str; 8] = ["mp4", "mov", "m4v", "avi", "wmv", "mkv", "webm", "3gp"];
/// 영상에서 쓸 수 있는 구간의 길이와, 처음 골랐을 때의 길이(ms).
pub const SHORTEST: u32 = 500;
pub const LONGEST: u32 = 60_000;
pub const DEFAULT_RANGE: u32 = 11_000;
/// 영상 프레임 사이의 가장 짧은 간격(ms). 1초에 15장쯤이다.
const SMOOTHEST: u32 = 66;
const ENTRY: usize = 20;
const FRAME_HEADER: usize = 12 + 4 + 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot { Background, Photo, Gif }

impl Slot {
    pub fn base(self) -> u32 {
        match self { Self::Background => 0x0418_0000, Self::Photo => 0x041E_0000, Self::Gif => 0x0424_0000 }
    }
    /// 넘치면 다음 영역을 덮어쓰므로 이보다 크게 기록하지 않는다.
    /// GIF는 뒤쪽 화면 데이터(0x05B10000)와 같은 128KB 블록에 닿지 않는 곳까지만 쓴다.
    pub fn capacity(self) -> usize {
        match self { Self::Gif => 0x05B0_0000 - 0x0424_0000, _ => 0x6_0000 }
    }
    pub fn name(self) -> &'static str {
        match self { Self::Background => "배경", Self::Photo => "사진 액자", Self::Gif => "GIF" }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// 화면을 채우고 넘치는 부분은 자른다.
    Fill,
    /// 전체를 보이고 남는 부분은 검게 둔다.
    Contain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub palette: [u16; 256],
    pub pixels: Vec<u8>,
}

pub enum Media {
    Image(Vec<u16>),
    /// 패널은 모든 프레임의 간격이 같아야 재생한다.
    Gif { frames: Vec<Frame>, delay: u16 },
}

fn to565(p: &Rgba<u8>) -> u16 {
    let scale = |v: u8, max: u32| ((v as u32 * max + 127) / 255) as u16;
    scale(p[0], 31) << 11 | scale(p[1], 63) << 5 | scale(p[2], 31)
}
fn to888(c: u16) -> [u8; 3] {
    let scale = |v: u16, max: u16| (v as u32 * 255 / max as u32) as u8;
    [scale(c >> 11, 31), scale(c >> 5 & 63, 63), scale(c & 31, 31)]
}

/// 투명한 곳은 검게 하고 화면 크기에 맞춘다.
fn place(im: RgbaImage, fit: Fit, area: Option<Area>) -> Vec<u16> {
    let mut im = match area {
        Some(area) if fit == Fit::Fill => {
            let (x, y, w, h) = area.pixels(im.dimensions());
            crop_imm(&im, x, y, w, h).to_image()
        }
        _ => im,
    };
    for p in im.pixels_mut() {
        let a = p[3] as u16;
        *p = Rgba([(p[0] as u16 * a / 255) as u8, (p[1] as u16 * a / 255) as u8, (p[2] as u16 * a / 255) as u8, 255]);
    }
    let im = DynamicImage::ImageRgba8(im);
    let im = match fit {
        Fit::Fill => im.resize_to_fill(WIDTH, HEIGHT, FilterType::Triangle),
        Fit::Contain => im.resize(WIDTH, HEIGHT, FilterType::Triangle),
    }.into_rgba8();
    let mut screen = vec![0; PIXELS];
    let (left, top) = ((WIDTH - im.width()) / 2, (HEIGHT - im.height()) / 2);
    for (x, y, p) in im.enumerate_pixels() {
        screen[((top + y) * WIDTH + left + x) as usize] = to565(p);
    }
    screen
}

/// 256색 이하면 그대로, 넘으면 중앙값 분할로 고른 256색으로 줄인다.
fn quantize(pixels: &[u16]) -> Frame {
    let mut counts = vec![0u32; 65536];
    pixels.iter().for_each(|p| counts[*p as usize] += 1);
    let colors: Vec<(u16, u32)> = (0..=u16::MAX).zip(counts).filter(|c| c.1 > 0).collect();
    let mut chosen: Vec<u16> = if colors.len() <= 256 {
        colors.iter().map(|c| c.0).collect()
    } else {
        // (점수, 가장 넓은 축, 색). 많이 쓰이고 넓게 퍼진 묶음부터 나눈다.
        let measure = |colors: Vec<(u16, u32)>| {
            let range = |axis: usize| {
                let values = colors.iter().map(|c| to888(c.0)[axis]);
                values.clone().max().unwrap_or(0) - values.min().unwrap_or(0)
            };
            let axis = (0..3).max_by_key(|a| range(*a)).unwrap();
            let count: u64 = colors.iter().map(|c| c.1 as u64).sum();
            (count * range(axis) as u64, axis, colors)
        };
        let mut boxes = vec![measure(colors.clone())];
        while boxes.len() < 256 {
            let widest = (0..boxes.len()).max_by_key(|i| boxes[*i].0).unwrap();
            let (score, axis, mut group) = boxes.swap_remove(widest);
            if score == 0 {
                boxes.push((score, axis, group));
                break;
            }
            group.sort_unstable_by_key(|c| to888(c.0)[axis]);
            let half = group.iter().map(|c| c.1 as u64).sum::<u64>() / 2;
            let mut sum = 0;
            let cut = group.iter().position(|c| { sum += c.1 as u64; sum > half }).unwrap_or(0);
            let rest = group.split_off(cut.clamp(1, group.len() - 1));
            boxes.extend([measure(group), measure(rest)]);
        }
        boxes.iter().map(|(_, _, group)| {
            let total: u64 = group.iter().map(|c| c.1 as u64).sum();
            let mean = |axis: usize| (group.iter().map(|c| to888(c.0)[axis] as u64 * c.1 as u64).sum::<u64>() / total) as u8;
            to565(&Rgba([mean(0), mean(1), mean(2), 255]))
        }).collect()
    };
    chosen.sort_unstable();
    chosen.dedup();
    let palette_rgb: Vec<[i32; 3]> = chosen.iter().map(|c| to888(*c).map(i32::from)).collect();
    let mut index = vec![0u8; 65536];
    for (color, _) in &colors {
        let c = to888(*color).map(i32::from);
        let distance = |p: &[i32; 3]| 3 * (p[0] - c[0]).pow(2) + 6 * (p[1] - c[1]).pow(2) + (p[2] - c[2]).pow(2);
        index[*color as usize] = (0..palette_rgb.len()).min_by_key(|i| distance(&palette_rgb[*i])).unwrap() as u8;
    }
    let mut palette = [0; 256];
    palette[..chosen.len()].copy_from_slice(&chosen);
    Frame { palette, pixels: pixels.iter().map(|p| index[*p as usize]).collect() }
}

/// 화면이 보여 줄 수 있는 색으로 맞추고, 배경 압축에 맞게 256색까지 줄인다.
pub(crate) fn reduce(im: &RgbaImage) -> RgbaImage {
    let frame = quantize(&im.pixels().map(to565).collect::<Vec<_>>());
    let mut colors = frame.pixels.iter().map(|i| to888(frame.palette[*i as usize]));
    RgbaImage::from_fn(im.width(), im.height(), |_, _| {
        let [r, g, b] = colors.next().unwrap_or_default();
        Rgba([r, g, b, 255])
    })
}

/// 이미 256색 이하인 화면 크기 그림을 압축한다.
pub(crate) fn pack(im: &RgbaImage) -> Vec<u8> {
    quantize(&im.pixels().map(to565).collect::<Vec<_>>()).encode()
}

#[cfg(test)]
pub(crate) fn from_picture(im: &RgbaImage) -> Media {
    Media::Image(im.pixels().map(to565).collect())
}

impl Frame {
    /// `encode`가 만든 그림을 푼다.
    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        let (head, body) = data.split_at_checked(FRAME_HEADER)?;
        let palette = std::array::from_fn(|i| u16::from_le_bytes([head[16 + i * 2], head[17 + i * 2]]));
        let pixels: Vec<u8> = if head[15] == 1 {
            body.chunks_exact(2).flat_map(|run| std::iter::repeat_n(run[1], run[0] as usize + 1)).collect()
        } else {
            body.to_vec()
        };
        (pixels.len() == PIXELS).then_some(Self { palette, pixels })
    }

    /// 줄여지면 (길이-1, 색 번호) 쌍으로, 아니면 색 번호를 그대로 저장한다.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut runs = vec![];
        for group in self.pixels.chunk_by(|a, b| a == b) {
            group.chunks(256).for_each(|run| runs.extend([(run.len() - 1) as u8, run[0]]));
        }
        let packed = runs.len() < self.pixels.len();
        let content = if packed { &runs } else { &self.pixels };
        let mut out = Vec::with_capacity(FRAME_HEADER + content.len());
        out.extend(b"LT");
        out.extend((WIDTH as u16).to_le_bytes());
        out.extend((HEIGHT as u16).to_le_bytes());
        out.extend([1, 3]);
        out.extend(((FRAME_HEADER + content.len()) as u32).to_le_bytes());
        out.extend(&(content.len() as u32).to_le_bytes()[..3]);
        out.push(packed as u8);
        self.palette.iter().for_each(|c| out.extend(c.to_le_bytes()));
        out.extend(content);
        out
    }
}

impl Media {
    pub fn frames(&self) -> usize {
        match self { Self::Image(_) => 1, Self::Gif { frames, .. } => frames.len() }
    }

    /// 키보드에 표시될 그림.
    pub fn preview(&self, frame: usize) -> RgbaImage {
        let color = |i: usize| match self {
            Self::Image(pixels) => pixels[i],
            Self::Gif { frames, .. } => { let f = &frames[frame % frames.len()]; f.palette[f.pixels[i] as usize] }
        };
        RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
            let [r, g, b] = to888(color((y * WIDTH + x) as usize));
            Rgba([r, g, b, 255])
        })
    }

    /// `blob`이 만든 내용을 푼다.
    pub fn from_blob(slot: Slot, blob: &[u8]) -> Option<Self> {
        if slot != Slot::Gif {
            let pixels: Vec<u16> = blob.get(11..)?.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
            return (pixels.len() == PIXELS).then_some(Self::Image(pixels));
        }
        let count = *blob.get(13)? as usize;
        let delay = u16::from_le_bytes([*blob.get(16)?, *blob.get(17)?]);
        let number = |at: usize| Some(u32::from_le_bytes(blob.get(at..at + 4)?.try_into().ok()?) as usize);
        let frames: Option<Vec<_>> = (0..count).map(|i| {
            let frame = blob.get(number(i * ENTRY)?..)?;
            let len = u32::from_le_bytes(frame.get(8..12)?.try_into().ok()?) as usize;
            Frame::decode(frame.get(..len)?)
        }).collect();
        frames.filter(|f| !f.is_empty()).map(|frames| Self::Gif { frames, delay })
    }

    /// 플래시에 기록할 내용.
    pub fn blob(&self) -> Vec<u8> {
        let mut out = vec![];
        match self {
            Self::Image(pixels) => {
                let data: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
                out.extend((data.len() as u32).to_le_bytes());
                out.extend((WIDTH as u16).to_le_bytes());
                out.extend((HEIGHT as u16).to_le_bytes());
                out.push(0);
                out.extend(crc16(&data).to_le_bytes());
                out.extend(data);
            }
            Self::Gif { frames, delay } => {
                let encoded: Vec<_> = frames.iter().map(Frame::encode).collect();
                let data = encoded.concat();
                let check = crc16(&data);
                let mut offset = frames.len() * ENTRY;
                for frame in &encoded {
                    out.extend((offset as u32).to_le_bytes());
                    out.extend((data.len() as u32).to_le_bytes());
                    out.extend((WIDTH as u16).to_le_bytes());
                    out.extend((HEIGHT as u16).to_le_bytes());
                    out.extend([3, frames.len() as u8, 0, 0]);
                    out.extend(delay.to_le_bytes());
                    out.extend(check.to_le_bytes());
                    offset += frame.len();
                }
                out.extend(data);
            }
        }
        out
    }
}

/// 프레임마다 다른 간격을, 전체 길이를 유지하는 같은 간격으로 바꾼다. (쓸 프레임 번호, 간격 ms)
fn schedule(delays: &[u32], limit: usize) -> (Vec<usize>, u16) {
    let total: u64 = delays.iter().map(|d| *d as u64).sum();
    let shortest = delays.iter().copied().min().unwrap_or(100) as u64;
    let step = shortest.max(total.div_ceil(limit as u64)).min(u16::MAX as u64);
    let count = ((total + step / 2) / step).clamp(2, limit as u64);
    let mut end = delays[0] as u64;
    let mut frame = 0;
    let picked = (0..count).map(|i| {
        while i * step + step / 2 >= end && frame + 1 < delays.len() {
            frame += 1;
            end += delays[frame] as u64;
        }
        frame
    }).collect();
    (picked, step as u16)
}

fn gif_frames(path: &Path) -> Result<image::Frames<'static>> {
    let decoder = GifDecoder::new(BufReader::new(File::open(path)?)).context("GIF 파일을 읽을 수 없습니다.")?;
    let (w, h) = decoder.dimensions();
    ensure!(w as u64 * h as u64 <= 25_000_000, "GIF의 가로세로가 너무 큽니다.");
    Ok(decoder.into_frames())
}

/// 프레임마다 보이는 시간(ms).
fn gif_delays(path: &Path) -> Result<Vec<u32>> {
    let mut delays = vec![];
    for frame in gif_frames(path)? {
        let (numerator, denominator) = frame.context("GIF가 손상되었습니다.")?.delay().numer_denom_ms();
        let ms = numerator / denominator.max(1);
        delays.push(if ms <= 10 { 100 } else { ms }); // 브라우저와 같은 규칙
        ensure!(delays.len() <= 10_000, "GIF 프레임이 너무 많습니다. 짧은 GIF를 골라 주세요.");
    }
    Ok(delays)
}

/// 구간에 절반 넘게 걸치는 프레임의 범위.
fn within(delays: &[u32], range: Option<(u32, u32)>) -> std::ops::Range<usize> {
    let Some((from, to)) = range else { return 0..delays.len() };
    let mut end = 0;
    let middles: Vec<u32> = delays.iter().map(|d| { end += d; end - d / 2 }).collect();
    let first = middles.partition_point(|m| *m < from);
    first..middles.partition_point(|m| *m < to).max(first)
}

fn load_gif(path: &Path, fit: Fit, cut: &Cut) -> Result<Media> {
    let delays = gif_delays(path)?;
    let used = within(&delays, cut.range);
    let (skip, delays) = (used.start, &delays[used]);
    ensure!(delays.len() >= 2, "움직이지 않는 GIF입니다. 배경이나 사진 액자에 넣어 주세요.");
    // 단순한 그림은 200프레임까지 들어가고, 복잡한 그림은 압축되지 않는 크기로 다시 계산한다.
    for limit in [MAX_FRAMES, Slot::Gif.capacity() / (ENTRY + FRAME_HEADER + PIXELS)] {
        let (picked, delay) = schedule(delays, limit);
        let mut frames: Vec<Frame> = Vec::with_capacity(picked.len());
        let mut size = 0;
        for (number, source) in gif_frames(path)?.skip(skip).enumerate() {
            let source = source?;
            let copies = picked.iter().filter(|p| **p == number).count();
            if copies > 0 {
                let frame = quantize(&place(source.into_buffer(), fit, cut.area));
                size += copies * (ENTRY + frame.encode().len());
                frames.extend(std::iter::repeat_n(frame, copies));
            }
            if size > Slot::Gif.capacity() || frames.len() == picked.len() {
                break;
            }
        }
        if size <= Slot::Gif.capacity() {
            return Ok(Media::Gif { frames, delay });
        }
    }
    bail!("GIF가 키보드 저장 공간보다 큽니다.")
}

pub fn is_video(path: &Path) -> bool {
    let kind = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    VIDEOS.contains(&kind.as_str())
}

/// 영상에서 쓸 구간. 정하지 않았으면 앞부분.
fn video_range(duration: u32, range: Option<(u32, u32)>) -> (u32, u32) {
    let (from, to) = range.unwrap_or((0, DEFAULT_RANGE));
    let from = from.min(duration.saturating_sub(SHORTEST));
    (from, to.clamp(from + SHORTEST, from + LONGEST).min(duration.max(from + SHORTEST)))
}

/// 구간 길이에 맞는 프레임 수와 간격(ms). 길면 간격을 늘려 전체 길이를 유지한다.
pub fn video_steps(length: u32) -> (u32, u32) {
    let limit = (Slot::Gif.capacity() / (ENTRY + FRAME_HEADER + PIXELS)) as u32;
    let step = length.div_ceil(limit).max(SMOOTHEST);
    ((length / step).max(2), step)
}

fn load_video(path: &Path, fit: Fit, cut: &Cut) -> Result<Media> {
    let mut video = Video::open(path)?;
    let (from, to) = video_range(video.duration, cut.range);
    let (count, step) = video_steps(to - from);
    video.seek(from)?;
    let mut shown = video.next()?.context("영상에 장면이 없습니다.")?;
    let mut ahead = video.next()?;
    // 읽기는 차례로, 오래 걸리는 변환은 나누어 한다.
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8);
    let mut frames: Vec<Frame> = Vec::with_capacity(count as usize);
    let mut waiting: Vec<RgbaImage> = vec![];
    for i in 0..count {
        let at = from + i * step;
        while let Some(next) = ahead.take_if(|next| next.ms <= at) {
            shown = next;
            ahead = video.next()?;
        }
        waiting.push(shown.picture()?);
        if waiting.len() == workers || i + 1 == count {
            std::thread::scope(|scope| {
                let jobs: Vec<_> = waiting.drain(..).map(|im| scope.spawn(move || quantize(&place(im, fit, cut.area)))).collect();
                frames.extend(jobs.into_iter().map(|job| job.join().unwrap()));
            });
        }
    }
    Ok(Media::Gif { frames, delay: step as u16 })
}

/// 움직이는 파일이면 전체 길이(ms).
pub fn length(path: &Path) -> Result<Option<u32>> {
    if is_video(path) {
        return Ok(Some(Video::open(path)?.duration));
    }
    if ImageReader::open(path)?.with_guessed_format()?.format() == Some(image::ImageFormat::Gif) {
        let delays = gif_delays(path)?;
        return Ok((delays.len() > 1).then(|| delays.iter().sum()));
    }
    Ok(None)
}

/// 자르기 전의 장면 하나. 움직이지 않는 그림이면 `ms`는 쓰지 않는다.
pub fn still(path: &Path, ms: u32) -> Result<RgbaImage> {
    if is_video(path) {
        return Video::open(path)?.at(ms);
    }
    let reader = || -> Result<_> {
        Ok(ImageReader::open(path).with_context(|| format!("파일을 열 수 없습니다: {}", path.display()))?.with_guessed_format()?)
    };
    if ms > 0 && reader()?.format() == Some(image::ImageFormat::Gif) {
        let mut end = 0;
        let delays = gif_delays(path)?;
        let index = delays.iter().position(|d| { end += d; ms < end }).unwrap_or(delays.len() - 1);
        return Ok(gif_frames(path)?.nth(index).context("GIF가 손상되었습니다.")??.into_buffer());
    }
    let (w, h) = reader()?.into_dimensions().context("지원하지 않는 이미지입니다.")?;
    ensure!(w as u64 * h as u64 <= 100_000_000, "이미지가 너무 큽니다(1억 화소까지).");
    let mut decoder = reader()?.into_decoder()?;
    let orientation = decoder.orientation()?; // 휴대전화 사진의 회전 정보
    let mut im = DynamicImage::from_decoder(decoder).context("이미지를 읽을 수 없습니다.")?;
    im.apply_orientation(orientation);
    Ok(im.into_rgba8())
}

/// 파일을 읽어 고른 자리에 맞는 형식으로 바꾼다.
pub fn load(path: &Path, slot: Slot, fit: Fit, cut: &Cut) -> Result<Media> {
    if slot == Slot::Gif {
        if is_video(path) {
            return load_video(path, fit, cut);
        }
        let format = ImageReader::open(path).with_context(|| format!("파일을 열 수 없습니다: {}", path.display()))?.with_guessed_format()?.format();
        ensure!(format == Some(image::ImageFormat::Gif), "GIF 자리에는 GIF나 영상만 넣을 수 있습니다.");
        return load_gif(path, fit, cut);
    }
    Ok(Media::Image(place(still(path, cut.range.map_or(0, |r| r.0))?, fit, cut.area)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, codecs::gif::GifEncoder};

    fn gif(dir: &Path, frames: &[(RgbaImage, u32)]) -> std::path::PathBuf {
        let path = dir.join("t.gif");
        let mut encoder = GifEncoder::new(File::create(&path).unwrap());
        for (im, ms) in frames {
            encoder.encode_frame(image::Frame::from_parts(im.clone(), 0, 0, Delay::from_numer_denom_ms(*ms, 1))).unwrap();
        }
        drop(encoder);
        path
    }
    fn solid(c: [u8; 3]) -> RgbaImage {
        RgbaImage::from_pixel(32, 48, Rgba([c[0], c[1], c[2], 255]))
    }

    #[test]
    fn blobs_can_be_shown_again() {
        let image = Media::Image((0..PIXELS as u32).map(|i| i as u16).collect());
        let flat = |c| Frame { palette: [c; 256], pixels: vec![3; PIXELS] };
        let noisy = Frame { palette: std::array::from_fn(|i| i as u16 * 77), pixels: (0..PIXELS).map(|i| (i * 31) as u8).collect() };
        let gif = Media::Gif { frames: vec![flat(9), noisy, flat(500)], delay: 70 };
        for (slot, media) in [(Slot::Background, &image), (Slot::Photo, &image), (Slot::Gif, &gif)] {
            let blob = media.blob();
            let again = Media::from_blob(slot, &blob).unwrap();
            assert!(again.blob() == blob);
            assert!(Media::from_blob(slot, &blob[..blob.len() - 2]).is_none() && Media::from_blob(slot, &[]).is_none());
        }
    }

    #[test]
    fn schedule_keeps_length_and_order() {
        assert_eq!(schedule(&[50; 6], 200), ((0..6).collect(), 50));
        assert_eq!(schedule(&[30, 90], 200), (vec![0, 1, 1, 1], 30));
        let (picked, step) = schedule(&[40; 1000], 168);
        assert!(picked.len() <= 168 && picked.windows(2).all(|w| w[0] < w[1]));
        assert!((picked.len() as i64 * step as i64 - 40_000).abs() <= step as i64);
        assert!(picked[0] < 6 && *picked.last().unwrap() > 990);
    }

    #[test]
    fn gif_becomes_uniform_frames() {
        let dir = tempfile::tempdir().unwrap();
        let path = gif(dir.path(), &[(solid([255, 0, 0]), 50), (solid([0, 0, 255]), 100)]);
        let media = load(&path, Slot::Gif, Fit::Fill, &Cut::default()).unwrap();
        let Media::Gif { frames, delay } = &media else { panic!() };
        assert_eq!((frames.len(), *delay), (3, 50));
        assert_eq!((media.preview(0)[(5, 5)], media.preview(2)[(5, 5)]), (Rgba([255, 0, 0, 255]), Rgba([0, 0, 255, 255])));
        // 단색 프레임은 256픽셀 묶음 600개로 압축된다.
        assert_eq!(media.blob().len(), 3 * (ENTRY + FRAME_HEADER + 1200));
        // 같은 파일을 사진 자리에 넣으면 첫 장면을 쓴다.
        assert!(matches!(load(&path, Slot::Photo, Fit::Fill, &Cut::default()).unwrap(), Media::Image(p) if p.iter().all(|c| *c == 0xF800)));
        let still = gif(dir.path(), &[(solid([1, 2, 3]), 50)]);
        assert!(load(&still, Slot::Gif, Fit::Fill, &Cut::default()).is_err());
    }

    #[test]
    fn cut_uses_only_the_chosen_part_and_time() {
        let dir = tempfile::tempdir().unwrap();
        // 세로로 긴 그림의 아래쪽만 쓴다.
        let tall = RgbaImage::from_fn(32, 96, |_, y| if y < 48 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) });
        let green = RgbaImage::from_pixel(32, 96, Rgba([0, 255, 0, 255]));
        let path = gif(dir.path(), &[(green.clone(), 100), (tall.clone(), 100), (tall, 100), (green, 100)]);
        let cut = Cut { area: Some(Area { x: 0.0, y: 48.0, w: 32.0 }), range: Some((100, 300)) };
        let media = load(&path, Slot::Gif, Fit::Fill, &cut).unwrap();
        assert_eq!(media.frames(), 2);
        assert!((0..2).all(|i| media.preview(i).pixels().all(|p| *p == Rgba([0, 0, 255, 255]))));
        // 사진 자리에는 구간의 첫 장면이 들어간다.
        assert!(load(&path, Slot::Photo, Fit::Fill, &cut).unwrap().preview(0).pixels().all(|p| *p == Rgba([0, 0, 255, 255])));
        assert_eq!(length(&path).unwrap(), Some(400));
        assert_eq!(still(&path, 350).unwrap()[(0, 0)], Rgba([0, 255, 0, 255]));
    }

    #[test]
    fn video_becomes_gif() {
        use crate::video::tests::{near, write};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.mp4");
        // 왼쪽 위는 늘 빨강. 나머지는 1초마다 초록, 파랑, 흰색.
        let colors = [[0, 255, 0], [0, 0, 255], [255, 255, 255]];
        write(&path, (320, 640), 30, 90, 0, |i, _, y| if y < 160 { [255, 0, 0] } else { colors[i as usize / 30] });
        let cut = Cut { area: Some(Area { x: 0.0, y: 160.0, w: 320.0 }), range: Some((500, 2500)) };
        let media = load(&path, Slot::Gif, Fit::Fill, &cut).unwrap();
        let Media::Gif { frames, delay } = &media else { panic!() };
        assert_eq!((frames.len(), *delay), (30, 66));
        for (i, color) in [(0, 0), (6, 0), (9, 1), (21, 1), (24, 2), (29, 2)] {
            let im = media.preview(i);
            assert!(near(&im[(160, 12)], colors[color]) && near(&im[(160, 470)], colors[color]), "{i} {:?}", im[(160, 240)]);
        }
        assert!(media.blob().len() <= Slot::Gif.capacity());
        assert!(near(&load(&path, Slot::Photo, Fit::Fill, &cut).unwrap().preview(0)[(160, 240)], colors[0]));
    }

    #[test]
    fn long_videos_keep_their_length_and_fit() {
        for length in [SHORTEST, 5000, DEFAULT_RANGE, 11_100, 30_000, LONGEST] {
            let (count, step) = video_steps(length);
            assert!((count * step).abs_diff(length) <= step, "{length}");
            assert!(count as usize * (ENTRY + FRAME_HEADER + PIXELS) <= Slot::Gif.capacity());
        }
        assert_eq!(video_range(3000, None), (0, 3000));
        assert_eq!(video_range(90_000, Some((80_000, 200_000))), (80_000, 90_000));
        assert_eq!(video_range(200_000, Some((10_000, 200_000))), (10_000, 10_000 + LONGEST));
        assert_eq!(video_range(100, Some((900, 100))), (0, SHORTEST));
    }

    #[test]
    fn fit_modes() {
        let mut im = RgbaImage::from_pixel(200, 100, Rgba([255; 4]));
        (0..100).for_each(|y| im.put_pixel(0, y, Rgba([255, 0, 0, 255])));
        assert!(place(im.clone(), Fit::Fill, None).iter().all(|c| *c == 0xFFFF)); // 양옆이 잘린다
        let contain = place(im, Fit::Contain, None);
        let row = |y: usize| &contain[y * WIDTH as usize..][..WIDTH as usize];
        assert!(row(0).iter().chain(row(479)).all(|c| *c == 0));
        assert_eq!(row(240)[160], 0xFFFF);
        assert!(place(RgbaImage::new(9, 9), Fit::Fill, None).iter().all(|c| *c == 0)); // 투명
    }

    #[test]
    fn many_colors_stay_close() {
        let pixels: Vec<u16> = (0..PIXELS as u32).map(|i| {
            let (x, y) = (i % WIDTH, i / WIDTH);
            to565(&Rgba([(x * 255 / 319) as u8, (y * 255 / 479) as u8, ((x + y) * 255 / 798) as u8, 255]))
        }).collect();
        let frame = quantize(&pixels);
        let error: u64 = pixels.iter().zip(&frame.pixels).map(|(p, i)| {
            to888(*p).iter().zip(to888(frame.palette[*i as usize])).map(|(a, b)| a.abs_diff(b) as u64).sum::<u64>()
        }).sum();
        assert!(error / (PIXELS as u64 * 3) < 8, "평균 오차 {}", error / (PIXELS as u64 * 3));
        assert_eq!(frame.encode().len(), FRAME_HEADER + PIXELS.min(frame.encode().len() - FRAME_HEADER));
    }

    #[test]
    fn slots_do_not_overlap() {
        let end = |s: Slot| s.base() as usize + s.capacity();
        assert_eq!(end(Slot::Background), Slot::Photo.base() as usize);
        assert_eq!(end(Slot::Photo), Slot::Gif.base() as usize);
        assert!(end(Slot::Gif) <= crate::layout::MEDIA.end);
        assert!(Media::Image(vec![0; PIXELS]).blob().len() <= Slot::Photo.capacity());
    }
}
