//! 배경·사진 액자 이미지와 GIF를 키보드 화면 형식으로 바꾼다. 장치에는 쓰지 않는다.
//!
//! GIF 컨테이너는 제조사 기준 화면의 애니메이션을 풀어 다시 만들었을 때 바이트까지 같다.
use crate::pixels::crc16;
use anyhow::{Context, Result, bail, ensure};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageReader, Rgba, RgbaImage, codecs::gif::GifDecoder, imageops::FilterType};
use std::{fs::File, io::BufReader, path::Path};

pub const WIDTH: u32 = 320;
pub const HEIGHT: u32 = 480;
const PIXELS: usize = (WIDTH * HEIGHT) as usize;
/// 제조사 프로그램의 최대 프레임 수.
const MAX_FRAMES: usize = 200;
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
fn place(mut im: RgbaImage, fit: Fit) -> Vec<u16> {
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

impl Frame {
    /// 줄여지면 (길이-1, 색 번호) 쌍으로, 아니면 색 번호를 그대로 저장한다.
    fn encode(&self) -> Vec<u8> {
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

fn load_gif(path: &Path, fit: Fit) -> Result<Media> {
    let mut delays = vec![];
    for frame in gif_frames(path)? {
        let (numerator, denominator) = frame.context("GIF가 손상되었습니다.")?.delay().numer_denom_ms();
        let ms = numerator / denominator.max(1);
        delays.push(if ms <= 10 { 100 } else { ms }); // 브라우저와 같은 규칙
        ensure!(delays.len() <= 10_000, "GIF 프레임이 너무 많습니다. 짧은 GIF를 골라 주세요.");
    }
    ensure!(delays.len() >= 2, "움직이지 않는 GIF입니다. 배경이나 사진 액자에 넣어 주세요.");
    // 단순한 그림은 200프레임까지 들어가고, 복잡한 그림은 압축되지 않는 크기로 다시 계산한다.
    for limit in [MAX_FRAMES, Slot::Gif.capacity() / (ENTRY + FRAME_HEADER + PIXELS)] {
        let (picked, delay) = schedule(&delays, limit);
        let mut frames: Vec<Frame> = Vec::with_capacity(picked.len());
        let mut size = 0;
        for (number, source) in gif_frames(path)?.enumerate() {
            let source = source?;
            let copies = picked.iter().filter(|p| **p == number).count();
            if copies > 0 {
                let frame = quantize(&place(source.into_buffer(), fit));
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

/// 파일을 읽어 고른 자리에 맞는 형식으로 바꾼다.
pub fn load(path: &Path, slot: Slot, fit: Fit) -> Result<Media> {
    let reader = || -> Result<_> {
        Ok(ImageReader::open(path).with_context(|| format!("파일을 열 수 없습니다: {}", path.display()))?.with_guessed_format()?)
    };
    if slot == Slot::Gif {
        ensure!(reader()?.format() == Some(image::ImageFormat::Gif), "GIF 자리에는 GIF 파일만 넣을 수 있습니다.");
        return load_gif(path, fit);
    }
    let (w, h) = reader()?.into_dimensions().context("지원하지 않는 이미지입니다.")?;
    ensure!(w as u64 * h as u64 <= 100_000_000, "이미지가 너무 큽니다(1억 화소까지).");
    let mut decoder = reader()?.into_decoder()?;
    let orientation = decoder.orientation()?; // 휴대전화 사진의 회전 정보
    let mut im = DynamicImage::from_decoder(decoder).context("이미지를 읽을 수 없습니다.")?;
    im.apply_orientation(orientation);
    Ok(Media::Image(place(im.into_rgba8(), fit)))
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
        let media = load(&path, Slot::Gif, Fit::Fill).unwrap();
        let Media::Gif { frames, delay } = &media else { panic!() };
        assert_eq!((frames.len(), *delay), (3, 50));
        assert_eq!((media.preview(0)[(5, 5)], media.preview(2)[(5, 5)]), (Rgba([255, 0, 0, 255]), Rgba([0, 0, 255, 255])));
        // 단색 프레임은 256픽셀 묶음 600개로 압축된다.
        assert_eq!(media.blob().len(), 3 * (ENTRY + FRAME_HEADER + 1200));
        // 같은 파일을 사진 자리에 넣으면 첫 장면을 쓴다.
        assert!(matches!(load(&path, Slot::Photo, Fit::Fill).unwrap(), Media::Image(p) if p.iter().all(|c| *c == 0xF800)));
        let still = gif(dir.path(), &[(solid([1, 2, 3]), 50)]);
        assert!(load(&still, Slot::Gif, Fit::Fill).is_err());
    }

    #[test]
    fn fit_modes() {
        let mut im = RgbaImage::from_pixel(200, 100, Rgba([255; 4]));
        (0..100).for_each(|y| im.put_pixel(0, y, Rgba([255, 0, 0, 255])));
        assert!(place(im.clone(), Fit::Fill).iter().all(|c| *c == 0xFFFF)); // 양옆이 잘린다
        let contain = place(im, Fit::Contain);
        let row = |y: usize| &contain[y * WIDTH as usize..][..WIDTH as usize];
        assert!(row(0).iter().chain(row(479)).all(|c| *c == 0));
        assert_eq!(row(240)[160], 0xFFFF);
        assert!(place(RgbaImage::new(9, 9), Fit::Fill).iter().all(|c| *c == 0)); // 투명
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
