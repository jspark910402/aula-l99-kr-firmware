//! AULA L99 화면 편집기의 핵심 로직. UI(`main.rs`)와 분리해 장치 없이 시험할 수 있다.
pub mod backup;
pub mod boot;
pub mod clock;
pub mod cut;
pub mod deck;
pub mod desktop;
pub mod glyphs;
pub mod home;
pub mod icons;
pub mod isp;
pub mod keep;
pub mod keyboard;
pub mod keymap;
pub mod launch;
pub mod layout;
pub mod live;
pub mod macros;
pub mod media;
pub mod modern;
pub mod monitor;
pub mod music;
pub mod panel;
pub mod pixel;
pub mod pixels;
pub mod player;
pub mod press;
pub mod scene;
pub mod serial;
pub mod settings;
pub mod song;
pub mod text;
pub mod theme;
pub mod title;
pub mod updater;
pub mod video;
pub mod weather;

/// 널 종료 UTF-16 문자열.
pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain([0]).collect()
}
