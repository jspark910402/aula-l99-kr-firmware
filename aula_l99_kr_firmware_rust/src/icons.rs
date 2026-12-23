//! 버튼과 홈 메뉴에 들어갈 그림을 고른다.
use crate::{glyphs, home, launch::Target, modern, pixel, pixels, settings::{KEYS, Row, Settings}, text::dib_header, theme::Theme, wide};
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, Rgba, RgbaImage};
use std::path::Path;
use windows::Win32::{Foundation::SIZE, Graphics::Gdi::*, UI::Shell::*};
use windows::core::PCWSTR;

/// 무엇을 그릴지. 그림이 없는 것은 테마 색으로 그린다(`modern::tile`).
pub enum Source {
    /// 아직 정하지 않은 버튼.
    Empty,
    Web,
    File,
    Image(RgbaImage),
}

/// 비율을 유지하며 `size` 안에 맞게 줄인다. 키우지는 않는다.
pub fn fit(im: &RgbaImage, size: u32) -> RgbaImage {
    let scale = size as f64 / im.width().max(im.height()) as f64;
    if scale >= 1.0 {
        return im.clone();
    }
    let dim = |v: u32| ((v as f64 * scale).round() as u32).max(1);
    pixels::resize(im, dim(im.width()), dim(im.height()))
}

/// 어두운 카드 위에서 보이지 않을 만큼 검은 아이콘인가.
pub fn is_dark(im: &RgbaImage) -> bool {
    brightness(im).is_some_and(|v| v < 60)
}

/// 보이는 픽셀의 평균 밝기.
fn brightness(im: &RgbaImage) -> Option<u64> {
    let (mut light, mut total) = (0u64, 0u64);
    for p in im.pixels() {
        let a = p[3] as u64;
        light += a * (p[0] as u64 * 3 + p[1] as u64 * 6 + p[2] as u64) / 10;
        total += a;
    }
    light.checked_div(total)
}

/// 사용자가 고른 그림. 사진처럼 큰 파일은 미리 줄이고, 회전 정보는 적용한다.
pub(crate) fn picture_file(path: &Path) -> Result<RgbaImage> {
    const LARGEST: u32 = 8192;
    let name = path.display();
    let mut reader = ImageReader::open(path).with_context(|| format!("아이콘 파일이 없습니다: {name}"))?.with_guessed_format()?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(LARGEST), Some(LARGEST));
    reader.limits(limits);
    let mut decoder = reader.into_decoder().with_context(|| format!("읽을 수 없는 그림입니다(한 변은 {LARGEST}픽셀까지): {name}"))?;
    let turned = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder).with_context(|| format!("그림이 깨져 있습니다: {name}"))?;
    picture.apply_orientation(turned);
    let small = picture.width().max(picture.height()) <= 512;
    Ok(if small { picture } else { picture.thumbnail(512, 512) }.into_rgba8())
}

/// 파일·폴더·앱의 고해상도 셸 아이콘. 호출한 스레드에서 COM이 초기화되어 있어야 한다.
fn shell_icon(target: &Target) -> Result<RgbaImage> {
    const N: i32 = 64;
    let path = wide(target.shell_name());
    // SAFETY: 받은 비트맵은 여기서 해제하고, 버퍼는 헤더가 말하는 크기와 같다.
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)?;
        // 셸이 아이콘을 처음 읽을 때는 일시적으로 실패할 수 있다.
        let get = || factory.GetImage(SIZE { cx: N, cy: N }, SIIGBF_ICONONLY);
        let retry = |_| {
            std::thread::sleep(std::time::Duration::from_millis(150));
            get()
        };
        let bitmap = get().or_else(retry).or_else(retry).or_else(retry)?;
        let mut info = BITMAPINFO { bmiHeader: dib_header(N, N), ..Default::default() };
        let mut data = vec![0u8; (N * N * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, bitmap, 0, N as u32, Some(data.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(bitmap.into());
        ensure!(lines == N, "아이콘을 읽을 수 없습니다.");
        let opaque = data.chunks_exact(4).all(|p| p[3] == 0); // 알파가 없는 옛 형식
        Ok(RgbaImage::from_fn(N as u32, N as u32, |x, y| {
            let at = ((y * N as u32 + x) * 4) as usize;
            let [b, g, r, a] = data[at..at + 4].try_into().unwrap();
            if opaque || a == 0 {
                return Rgba([r, g, b, if opaque { 255 } else { 0 }]);
            }
            let straight = |v: u8| (v as u32 * 255 / a as u32).min(255) as u8;
            Rgba([straight(r), straight(g), straight(b), a])
        }))
    }
}

pub fn source(root: &Path, theme: &Theme, row: &Row) -> Result<Source> {
    let chosen = row.icon.as_str();
    let line = |code| glyphs::draw(code, if theme.pixel { pixel::INK } else { theme.accent }, 44).map(Source::Image);
    if glyphs::is_id(chosen) {
        let (code, tint) = glyphs::parse(chosen).context("고른 아이콘을 알 수 없습니다. 다시 골라 주세요.")?;
        return Ok(Source::Image(glyphs::draw(code, tint.unwrap_or(if theme.pixel { pixel::INK } else { theme.accent }), 44)?));
    }
    if !chosen.is_empty() {
        return picture_file(&root.join(chosen)).map(Source::Image);
    }
    // 고르지 않았으면 실행 대상에서 정한다. 경로를 입력하는 중이면 아직 틀린 값일 수 있다.
    let Ok(target) = Target::parse(&row.target) else { return Ok(Source::File) };
    Ok(match target {
        None => Source::Empty,
        Some(Target::Web(_)) => Source::Web,
        Some(Target::Many(all)) if matches!(all[0], Target::Web(_)) => Source::Web,
        Some(Target::Many(all)) => shell_icon(&all[0]).map_or(Source::File, Source::Image),
        Some(Target::Keys(_)) => line(0xE765)?,
        Some(Target::Text(_)) => line(0xE70F)?,
        Some(Target::Lock) => line(0xE72E)?,
        Some(Target::Mic) => line(0xE720)?,
        Some(target) => shell_icon(&target).map_or(Source::File, Source::Image),
    })
}

/// 버튼 그림. 키보드에 기록되는 것과 같다.
pub fn render(root: &Path, theme: &Theme, row: &Row) -> Result<RgbaImage> {
    let icon = source(root, theme, row)?;
    if theme.pixel { pixel::tile(theme, row, &icon, pixel::own(root, pixel::BALL)?) } else { modern::tile(theme, row, &icon) }
}

/// 고른 홈 메뉴 아이콘. 고르지 않은 자리는 `Empty`.
pub fn home_sources(root: &Path, theme: &Theme, icons: &[String]) -> Result<Vec<Source>> {
    icons.iter().zip(home::MENU)
        .map(|(icon, name)| match pixel::own(root, name) {
            Ok(Some(picture)) if theme.pixel => Ok(Source::Image(picture)),
            Err(e) if theme.pixel => Err(e),
            _ => source(root, theme, &Row { icon: icon.clone(), ..Default::default() }).with_context(|| format!("홈 메뉴 {name}")),
        })
        .collect()
}

/// 키보드에 넣을 그림 전부: 바로가기 버튼 12개, 홈 버튼.
pub fn pictures(root: &Path, settings: &Settings) -> Result<Vec<RgbaImage>> {
    let mut pictures = vec![];
    for (row, key) in settings.rows.iter().zip(KEYS) {
        pictures.push(render(root, &settings.theme, row).with_context(|| format!("숫자패드 {key} 버튼"))?);
    }
    pictures.extend(home::buttons(&settings.theme, &settings.layout, &home_sources(root, &settings.theme, &settings.home)?)?);
    Ok(pictures)
}
