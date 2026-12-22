//! 새 디자인의 버튼 이름. Windows 글꼴로 부드럽게 그린다.
use crate::wide;
use anyhow::{Result, ensure};
use image::RgbaImage;
use windows::Win32::{Foundation::{COLORREF, RECT, SIZE}, Graphics::Gdi::*};
use windows::core::PCWSTR;

type Area = (u32, u32, u32, u32);

fn blend(p: &mut image::Rgba<u8>, color: [u8; 3], a: u32) {
    for c in 0..3 {
        p[c] = ((color[c] as u32 * a + p[c] as u32 * (255 - a) + 127) / 255) as u8;
    }
}

/// 안티앨리어싱한 둥근 사각형.
pub fn fill_rounded(im: &mut RgbaImage, (x, y, w, h): Area, radius: f32, color: [u8; 3]) {
    for py in 0..h {
        for px in 0..w {
            let edge = |p: u32, size: u32| {
                let half = size as f32 / 2.0;
                ((p as f32 + 0.5 - half).abs() - (half - radius)).max(0.0)
            };
            let distance = edge(px, w).hypot(edge(py, h)) - radius;
            let a = ((0.5 - distance).clamp(0.0, 1.0) * 255.0) as u32;
            blend(im.get_pixel_mut(x + px, y + py), color, a);
        }
    }
}

/// 한 줄을 가운데에 쓴다. 넘치면 작은 글자, 그래도 넘치면 말줄임.
pub fn draw_centered(im: &mut RgbaImage, text: &str, area: Area, color: [u8; 3]) -> Result<()> {
    draw_line(im, text, area, color, &[14, 13, 12, 11])
}

/// `sizes`에서 들어가는 가장 큰 크기로 쓴다. 큰 것부터 적는다.
pub fn draw_line(im: &mut RgbaImage, text: &str, (x, y, w, h): Area, color: [u8; 3], sizes: &[i32]) -> Result<()> {
    let mut chars: Vec<u16> = text.chars().filter(|c| !c.is_control()).collect::<String>().encode_utf16().collect();
    if chars.is_empty() {
        return Ok(());
    }
    // SAFETY: 만든 GDI 개체는 모두 아래에서 해제하고, bits는 DIB가 살아 있는 동안만 읽는다.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO { bmiHeader: dib_header(w as i32, h as i32), ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let mut ok = false;
        if let Ok(bitmap) = &bitmap {
            let old = SelectObject(dc, (*bitmap).into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xff_ffff));
            let face = wide("맑은 고딕");
            for &size in sizes {
                let font = CreateFontW(-size, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS,
                    CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, PCWSTR(face.as_ptr()));
                let previous = SelectObject(dc, font.into());
                let mut extent = SIZE::default();
                let _ = GetTextExtentPoint32W(dc, &chars, &mut extent);
                let fits = extent.cx <= w as i32;
                if fits || Some(&size) == sizes.last() {
                    let mut rect = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
                    let align = if fits { DT_CENTER } else { DT_LEFT };
                    ok = DrawTextW(dc, &mut chars, &mut rect,
                        align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS) != 0;
                }
                SelectObject(dc, previous);
                let _ = DeleteObject(font.into());
                if fits {
                    break;
                }
            }
            let _ = GdiFlush();
            let pixels = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
            for (i, p) in pixels.chunks_exact(4).enumerate() {
                let i = i as u32;
                blend(im.get_pixel_mut(x + i % w, y + i / w), color, p[1] as u32);
            }
            SelectObject(dc, old);
            let _ = DeleteObject((*bitmap).into());
        }
        let _ = DeleteDC(dc);
        ensure!(ok, "버튼 이름을 그릴 수 없습니다.");
    }
    Ok(())
}

/// 위에서 아래로 저장되는 32비트 DIB.
pub fn dib_header(w: i32, h: i32) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    }
}
