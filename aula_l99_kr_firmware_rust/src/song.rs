//! 지금 PC에서 재생 중인 노래.
use anyhow::{Context, Result, ensure};
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Sessions;

#[derive(Clone, Debug, Default)]
pub struct Song { pub title: String, pub artist: String }

/// 재생 정보를 Windows에 알리는 프로그램(브라우저, 음악 프로그램 등)의 노래.
pub fn playing() -> Result<Song> {
    const NONE: &str = "재생 중인 노래를 찾지 못했습니다.";
    let session = Sessions::RequestAsync()?.join()?.GetCurrentSession().ok().context(NONE)?;
    let info = session.TryGetMediaPropertiesAsync()?.join().ok().context(NONE)?;
    let title = info.Title()?.to_string();
    ensure!(!title.trim().is_empty(), NONE);
    Ok(Song { title, artist: info.Artist()?.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "노래를 틀어 두어야 합니다"]
    fn reads_the_song_playing_now() {
        match playing() {
            Ok(song) => eprintln!("제목 {}자, 가수 {}자", song.title.chars().count(), song.artist.chars().count()),
            Err(e) => eprintln!("{e:#}"),
        }
    }
}
