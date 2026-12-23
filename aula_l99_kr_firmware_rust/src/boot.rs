//! 키보드를 켤 때 나오는 화면. 제조사의 로고가 밝아지는 애니메이션(76장)의 그림을 바꾼다.
//!
//! 장수와 재생 방식은 원본의 구성이 정하므로 그대로 두고, 장마다 가리키는 그림의 주소만 바꾼다.
//! 같은 그림을 여러 장이 함께 가리킬 수 있어, 멈춰 있는 동안은 자리를 더 쓰지 않는다.
use crate::{layout::{self, OURS, crc, u16_at, u32_at}, media::{self, Frame, HEIGHT, Media, WIDTH}, scene, settings::replace};
use anyhow::{Context, Result, ensure};
use image::{AnimationDecoder, codecs::gif::GifDecoder};
use serde::{Deserialize, Serialize};
use std::{fs, io::Cursor, ops::Range, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Boot {
    /// 제조사의 로고.
    #[default]
    Stock,
    Mascot,
    /// 사용자가 넣은 그림이나 GIF.
    Own,
}
pub const CHOICES: [(Boot, &str); 3] = [(Boot::Stock, "원래 로고"), (Boot::Mascot, "독거미 페리스"), (Boot::Own, "내 그림")];

/// 한 장이 보이는 시간(ms)으로 본 값. 실제로는 키보드가 정한다.
const TICK: u32 = 40;
/// 애니메이션의 장수.
const COUNT: usize = 76;
/// 밝아지는 동안의 장수와 단계 수. 원본도 이쯤에서 다 밝아진다.
const FADE: usize = 16;
const LEVELS: usize = 8;
/// 원본에서 비어 있는 자리. 도트 테마의 그림 바로 뒤다.
pub const PLACE: Range<usize> = scene::PLACE.end..scene::PLACE.end + 0x60_0000;
/// 그림이 바뀌면 앞부분도 바뀌게 하는 표시. 적용할 때 앞부분이 같으면 뒤를 확인하지 않기도 한다.
const STAMP_AT: usize = OURS - 12;
/// 애니메이션 목록의 주소가 적힌 곳.
const LIST: usize = 0x28;
const ENTRY: usize = 16;
/// 그림의 머리말과 색 표.
const HEAD: usize = 528;

/// 장마다 쓸 그림의 번호와, 이어 붙인 그림들.
struct Show { order: [u8; COUNT], frames: Vec<Vec<u8>> }

impl Show {
    fn new(media: &Media) -> Self {
        let size = |frames: &[Vec<u8>]| frames.iter().map(|f| f.len().next_multiple_of(4)).sum::<usize>();
        match media {
            Media::Image(_) => {
                let picture = media::reduce(&media.preview(0));
                let frames = (0..=LEVELS).map(|level| {
                    let mut im = picture.clone();
                    im.pixels_mut().for_each(|p| for v in &mut p.0[..3] { *v = (*v as usize * level / LEVELS) as u8 });
                    media::pack(&im)
                }).collect();
                Self { order: std::array::from_fn(|i| (i * LEVELS / FADE).min(LEVELS) as u8), frames }
            }
            Media::Gif { frames, .. } => {
                // 다 들어가지 않으면 전체 길이를 유지하며 고르게 줄인다.
                let show = |limit: usize| {
                    let mut used = vec![];
                    let order = std::array::from_fn(|i| {
                        let from = i * limit / COUNT * frames.len() / limit;
                        if used.last() != Some(&from) { used.push(from) }
                        used.len() as u8 - 1
                    });
                    Self { order, frames: used.iter().map(|i| frames[*i].encode()).collect() }
                };
                let all = show(COUNT);
                if size(&all.frames) <= PLACE.len() { all } else { show(PLACE.len() / (HEAD + (WIDTH * HEIGHT) as usize)) }
            }
        }
    }

    fn write(&self) -> Vec<u8> {
        [&self.order[..], &self.frames.concat()].concat()
    }

    fn read(body: &[u8]) -> Result<Self> {
        const BROKEN: &str = "켤 때 나올 그림이 손상되었습니다. 그림을 다시 골라 주세요.";
        let (order, mut rest) = body.split_first_chunk::<COUNT>().context(BROKEN)?;
        let mut frames = vec![];
        while !rest.is_empty() {
            let len = u32_at(rest, 8).context(BROKEN)?;
            let size = (u16_at(rest, 2).context(BROKEN)? as u32, u16_at(rest, 4).context(BROKEN)? as u32);
            ensure!(rest.starts_with(b"LT") && size == (WIDTH, HEIGHT) && (HEAD..=rest.len()).contains(&len), BROKEN);
            let (one, next) = rest.split_at(len);
            frames.push(one.to_vec());
            rest = next;
        }
        ensure!(order.iter().all(|i| (*i as usize) < frames.len()), BROKEN);
        Ok(Self { order: *order, frames })
    }
}

fn file(root: &Path) -> PathBuf {
    root.join("data").join("screen").join("boot.bin")
}

/// 사용자가 고른 그림을 이 PC에 보관한다. 키보드에는 적용할 때 들어간다.
pub fn save(root: &Path, media: &Media) -> Result<()> {
    let body = Show::new(media).write();
    replace(&file(root), &[&crc(&body).to_le_bytes(), &body[..]].concat())
}

pub fn has_own(root: &Path) -> bool {
    file(root).is_file()
}

/// 독거미 페리스가 나타나는 연출(`tools/make_mascot.py`). 같은 장은 하나로 합쳐 보이는 시간만 늘려 두었다.
fn mascot() -> Result<Show> {
    let mut order = vec![];
    let mut frames = vec![];
    for frame in GifDecoder::new(Cursor::new(include_bytes!("../res/modern/mascot.gif")))?.into_frames() {
        let frame = frame?;
        let (ms, per) = frame.delay().numer_denom_ms();
        order.extend(std::iter::repeat_n(frames.len() as u8, (ms / per / TICK) as usize));
        frames.push(media::pack(frame.buffer()));
    }
    let order = order.try_into().ok().context("켤 때 나오는 연출의 장수가 맞지 않습니다.")?;
    Ok(Show { order, frames })
}

fn show(root: &Path, boot: Boot) -> Result<Option<Show>> {
    Ok(match boot {
        Boot::Stock => None,
        Boot::Mascot => Some(mascot()?),
        Boot::Own => {
            let content = fs::read(file(root)).context("켤 때 나올 그림이 없습니다. 화면에서 켤 때를 눌러 다시 골라 주세요.")?;
            let good = content.split_first_chunk::<4>().filter(|(check, body)| crc(body).to_le_bytes() == **check);
            Some(Show::read(good.map_or(&[], |g| g.1))?)
        }
    })
}

/// 제조사의 로고. 이 PC의 원본 화면 파일에서 읽는다.
fn stock(root: &Path) -> Result<Show> {
    let data = layout::read_stock_head(root)?;
    let first = u32_at(&data, u32_at(&data, LIST)?)?;
    let mut frames = vec![];
    for i in 0..COUNT {
        let (at, len) = (u32_at(&data, first + i * ENTRY)?, u32_at(&data, first + i * ENTRY + 12)? & 0xff_ffff);
        frames.push(data.get(at..at + len).context("원본의 로고를 읽을 수 없습니다.")?.to_vec());
    }
    Ok(Show { order: std::array::from_fn(|i| i as u8), frames })
}

/// 편집기에서 움직여 볼 모습. 읽을 수 없으면 없다.
pub fn media(root: &Path, boot: Boot) -> Option<Media> {
    let show = match show(root, boot).ok()? {
        Some(show) => show,
        None => stock(root).ok()?,
    };
    let frames: Option<Vec<_>> = show.frames.iter().map(|f| Frame::decode(f)).collect();
    let frames = frames?;
    Some(Media::Gif { frames: show.order.iter().map(|i| frames[*i as usize].clone()).collect(), delay: TICK as u16 })
}

pub fn install(data: &mut [u8], root: &Path, boot: Boot) -> Result<()> {
    const MISMATCH: &str = "켤 때 나오는 화면을 바꿀 수 없는 화면 파일입니다.";
    let Some(show) = show(root, boot)? else { return Ok(()) };
    ensure!(data.get(PLACE).is_some_and(|free| free.iter().all(|b| *b == 0)) && data[STAMP_AT..STAMP_AT + 4] == [0; 4], MISMATCH);
    let list = u32_at(data, LIST)?;
    let (first, count) = (u32_at(data, list)?, u32_at(data, list + 4)?);
    ensure!(count == COUNT, MISMATCH);
    let mut at = PLACE.start;
    let mut places = vec![];
    for frame in &show.frames {
        ensure!(at + frame.len() <= PLACE.end, "켤 때 나올 그림이 너무 큽니다.");
        data[at..at + frame.len()].copy_from_slice(frame);
        places.push((at, frame.len()));
        at = (at + frame.len()).next_multiple_of(4);
    }
    for (i, picture) in show.order.iter().enumerate() {
        let row = first + i * ENTRY;
        // 주소, 0, 크기, 길이와 형식.
        ensure!(u32_at(data, row + 4)? == 0 && u32_at(data, row + 8)? == (WIDTH | HEIGHT << 16) as usize && data[row + 15] == 3, MISMATCH);
        let (at, len) = places[*picture as usize];
        data[row..row + 4].copy_from_slice(&(at as u32).to_le_bytes());
        data[row + 12..row + 16].copy_from_slice(&(len as u32 | 3 << 24).to_le_bytes());
    }
    let stamp = crc(&data[PLACE.start..at]);
    data[STAMP_AT..STAMP_AT + 4].copy_from_slice(&stamp.to_le_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;

    fn noise(seed: u8) -> Frame {
        Frame { palette: std::array::from_fn(|i| i as u16 * 97), pixels: (0..WIDTH * HEIGHT).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect() }
    }

    #[test]
    fn pictures_fade_in_and_stay() {
        let picture = RgbaImage::from_fn(WIDTH, HEIGHT, |x, _| image::Rgba([x as u8, 90, 255, 255]));
        let show = Show::new(&media::from_picture(&picture));
        assert_eq!((show.order[0], show.order[FADE], show.order[COUNT - 1]), (0, LEVELS as u8, LEVELS as u8));
        assert!(show.order.is_sorted());
        let look = |i: usize| Media::Gif { frames: vec![Frame::decode(&show.frames[i]).unwrap()], delay: 1 }.preview(0);
        assert!(look(0).pixels().all(|p| p.0 == [0, 0, 0, 255]));
        assert!(look(LEVELS).pixels().any(|p| p[0] > 200));
    }

    #[test]
    fn mascot_appears_from_the_dark() {
        let show = mascot().unwrap();
        let bright = |i: usize| Media::Gif { frames: vec![Frame::decode(&show.frames[show.order[i] as usize]).unwrap()], delay: 1 }.preview(0).pixels().filter(|p| p[0] > 200).count();
        assert_eq!(bright(0), 0);
        assert!(bright(9) > 0 && bright(9) < 500, "눈빛만 보인다");
        assert!(bright(COUNT - 1) > 10_000);
        assert!(show.frames.concat().len() < PLACE.len() / 4 && show.order.is_sorted());
    }

    #[test]
    fn animations_keep_their_ends_and_fit() {
        for count in [2, 40, 76, 200] {
            let media = Media::Gif { frames: (0..count).map(|i| noise(i as u8)).collect(), delay: 50 };
            let show = Show::new(&media);
            assert!(show.order[0] == 0 && show.order.is_sorted() && show.order[COUNT - 1] as usize == show.frames.len() - 1);
            assert!(show.frames.iter().map(|f| f.len().next_multiple_of(4)).sum::<usize>() <= PLACE.len(), "{count}");
            assert!(show.frames.len() >= count.min(38), "{count}: {}", show.frames.len());
        }
    }

    #[test]
    fn own_picture_is_kept_and_checked() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!has_own(dir.path()) && show(dir.path(), Boot::Own).is_err());
        let media = Media::Gif { frames: vec![noise(1), noise(9)], delay: 50 };
        save(dir.path(), &media).unwrap();
        let kept = super::media(dir.path(), Boot::Own).unwrap();
        assert_eq!((kept.frames(), kept.preview(0), kept.preview(COUNT - 1)), (COUNT, media.preview(0), media.preview(1)));
        let path = file(dir.path());
        let mut content = fs::read(&path).unwrap();
        content[200] ^= 1;
        fs::write(&path, content).unwrap();
        assert!(show(dir.path(), Boot::Own).is_err());
    }
}
