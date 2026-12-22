//! 지금 PC에서 재생 중인 노래를 사진 액자에 넣을 그림으로 만든다.
//!
//! 키보드에는 글자를 실시간으로 받는 명령이 없다. 그래서 제목을 그림에 써서, 사용자가 누를 때만 넣는다.
use crate::{icons, media::{HEIGHT, WIDTH}, pixels, text::{draw_line, fill_rounded}, theme::Theme};
use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};
use windows::{Media::Control::GlobalSystemMediaTransportControlsSessionManager as Sessions, Storage::Streams::{DataReader, IRandomAccessStreamReference}};

#[derive(Clone, Debug, Default)]
pub struct Song { pub title: String, pub artist: String, pub cover: Option<RgbaImage> }

/// 글자가 매끄럽도록 두 배로 그린 뒤 줄인다.
const W: u32 = WIDTH * 2;
const H: u32 = HEIGHT * 2;
const COVER: u32 = 464;
/// 앨범 그림이 이보다 크면 잘못된 것으로 본다.
const COVER_BYTES: u64 = 16 << 20;

/// 재생 정보를 Windows에 알리는 프로그램(브라우저, 음악 프로그램 등)의 노래.
pub fn playing() -> Result<Song> {
    const NONE: &str = "재생 중인 노래를 찾지 못했습니다. 노래를 튼 뒤 다시 눌러 주세요.";
    let session = Sessions::RequestAsync()?.join()?.GetCurrentSession().ok().context(NONE)?;
    let info = session.TryGetMediaPropertiesAsync()?.join().ok().context(NONE)?;
    let title = info.Title()?.to_string();
    ensure!(!title.trim().is_empty(), NONE);
    // 그림이 없거나 읽을 수 없어도 제목은 넣는다.
    let cover = info.Thumbnail().ok().and_then(|t| cover(&t).ok());
    Ok(Song { title, artist: info.Artist()?.to_string(), cover })
}

fn cover(source: &IRandomAccessStreamReference) -> Result<RgbaImage> {
    let stream = source.OpenReadAsync()?.join()?;
    let size = stream.Size()?;
    ensure!((1..=COVER_BYTES).contains(&size), "앨범 그림의 크기가 올바르지 않습니다.");
    let reader = DataReader::CreateDataReader(&stream)?;
    let size = reader.LoadAsync(size as u32)?.join()?;
    let mut data = vec![0; size as usize];
    reader.ReadBytes(&mut data)?;
    Ok(image::load_from_memory(&data)?.to_rgba8())
}

/// 길면 가운데에 가까운 띄어쓰기에서 두 줄로 나눈다.
fn lines(title: &str) -> Vec<&str> {
    let width = |s: &str| s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum::<usize>();
    if width(title) <= 24 {
        return vec![title];
    }
    match title.match_indices(' ').min_by_key(|(i, _)| width(&title[..*i]).abs_diff(width(&title[i + 1..]))) {
        Some((i, _)) => vec![title[..i].trim(), title[i + 1..].trim()],
        None => vec![title],
    }
}

pub fn card(song: &Song, theme: &Theme) -> Result<RgbaImage> {
    let [r, g, b] = theme.background;
    let mut im = RgbaImage::from_pixel(W, H, Rgba([r, g, b, 255]));
    let place = ((W - COVER) / 2, 112, COVER, COVER);
    match &song.cover {
        Some(cover) => {
            // 정사각형이 아닌 그림(영상 등)은 가운데만 쓴다.
            let side = cover.width().min(cover.height());
            let square = image::imageops::crop_imm(cover, (cover.width() - side) / 2, (cover.height() - side) / 2, side, side).to_image();
            let square = pixels::resize(&square, COVER, COVER);
            let mut mask = RgbaImage::from_pixel(COVER, COVER, Rgba([0, 0, 0, 255]));
            fill_rounded(&mut mask, (0, 0, COVER, COVER), 40.0, [255; 3]);
            let mut round = square;
            round.pixels_mut().zip(mask.pixels()).for_each(|(p, m)| p[3] = (p[3] as u16 * m[0] as u16 / 255) as u8);
            pixels::over(&mut im, &round, place.0, place.1);
        }
        None => {
            fill_rounded(&mut im, place, 40.0, theme.card);
            let note = crate::glyphs::draw(0xe8d6, theme.accent, 192)?;
            pixels::over(&mut im, &icons::fit(&note, 192), (W - 192) / 2, place.1 + (COVER - 192) / 2);
        }
    }
    let dark = [r, g, b].iter().map(|c| *c as u32).sum::<u32>() < 384;
    let (strong, weak) = if dark { ([255; 3], [170; 3]) } else { ([20; 3], [90; 3]) };
    let title = lines(song.title.trim());
    let mut y = 624;
    for line in &title {
        draw_line(&mut im, line, (32, y, W - 64, 68), strong, if title.len() == 1 { &[52, 46, 40, 36] } else { &[42, 38, 34, 30] })?;
        y += 64;
    }
    draw_line(&mut im, song.artist.trim(), (32, y + 12, W - 64, 56), weak, &[36, 32, 28])?;
    fill_rounded(&mut im, ((W - 80) / 2, 872, 80, 8), 4.0, theme.accent);
    Ok(pixels::resize(&im, WIDTH, HEIGHT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_titles_split_in_the_middle() {
        assert_eq!(lines("밤편지"), ["밤편지"]);
        assert_eq!(lines("아주 길어서 한 줄에는 다 들어가지 않는 노래 제목"), ["아주 길어서 한 줄에는 다", "들어가지 않는 노래 제목"]);
        assert_eq!(lines(&"가".repeat(30)).len(), 1);
    }

    #[test]
    fn card_fills_the_screen() {
        let theme = Theme::default();
        let song = Song { title: "밤편지".into(), artist: "아이유".into(), cover: Some(RgbaImage::from_pixel(640, 360, Rgba([200, 30, 30, 255]))) };
        let im = card(&song, &theme).unwrap();
        assert_eq!(im.dimensions(), (WIDTH, HEIGHT));
        assert_eq!(im.get_pixel(160, 170).0, [200, 30, 30, 255]);
        assert_eq!(im.get_pixel(44, 56).0[..3], theme.background); // 둥근 모서리
        assert!((312..346).any(|y| (0..WIDTH).any(|x| im.get_pixel(x, y).0[..3] == [255; 3])));
        // 그림도 가수도 없을 때
        assert!(card(&Song { title: "제목".into(), ..Default::default() }, &theme).is_ok());
        if let Some(path) = std::env::var_os("L99_CARD") {
            let long = Song { title: "아주 길어서 한 줄에는 다 들어가지 않는 노래 제목".into(), artist: "가수 이름".into(), cover: None };
            let mut both = RgbaImage::new(WIDTH * 2, HEIGHT);
            pixels::over(&mut both, &im, 0, 0);
            pixels::over(&mut both, &card(&long, &theme).unwrap(), WIDTH, 0);
            both.save(path).unwrap();
        }
    }

    #[test]
    #[ignore = "노래를 틀어 두어야 합니다"]
    fn reads_the_song_playing_now() {
        match playing() {
            Ok(song) => {
                eprintln!("제목 {}자, 가수 {}자, 그림 {:?}", song.title.chars().count(), song.artist.chars().count(), song.cover.as_ref().map(|c| c.dimensions()));
                assert!(card(&song, &Theme::default()).is_ok());
            }
            Err(e) => eprintln!("{e:#}"),
        }
    }
}
