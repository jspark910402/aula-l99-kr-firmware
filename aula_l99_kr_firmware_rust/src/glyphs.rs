//! 고를 수 있는 선 아이콘. 그림을 싣지 않고 Windows에 들어 있는 아이콘 글꼴로 그린다.
use crate::{text::dib_header, pixels, wide};
use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};
use windows::Win32::{Foundation::{COLORREF, RECT}, Graphics::Gdi::*};
use windows::core::PCWSTR;

const PREFIX: &str = "glyph:";
pub const COLUMNS: usize = 10;

/// 고르기 창의 순서. 한 줄에 10개씩 비슷한 것끼리 모았다.
pub const GLYPHS: [(u16, &str); 60] = [
    (0xE774, "웹"), (0xE715, "메일"), (0xE8BD, "메시지"), (0xE8F2, "대화"), (0xE717, "전화"),
    (0xE77B, "사람"), (0xE716, "모임"), (0xE724, "보내기"), (0xE753, "클라우드"), (0xE720, "마이크"),
    (0xE768, "재생"), (0xE769, "일시 정지"), (0xE892, "이전 곡"), (0xE893, "다음 곡"), (0xE767, "소리"),
    (0xE74F, "음소거"), (0xE8D6, "음악"), (0xE7F6, "헤드폰"), (0xE714, "영상 통화"), (0xE786, "동영상"),
    (0xE8B7, "폴더"), (0xE8A5, "문서"), (0xE787, "달력"), (0xE8EF, "계산기"), (0xE70F, "쓰기"),
    (0xE77F, "붙여넣기"), (0xE74E, "저장"), (0xE749, "인쇄"), (0xE8C6, "자르기"), (0xE8C8, "복사"),
    (0xE756, "터미널"), (0xE943, "코드"), (0xE713, "설정"), (0xE90F, "도구"), (0xE950, "칩"),
    (0xE770, "노트북"), (0xE7F4, "모니터"), (0xE765, "키보드"), (0xE962, "마우스"), (0xE7E8, "전원"),
    (0xE7FC, "게임"), (0xE722, "카메라"), (0xE91B, "사진"), (0xE790, "팔레트"), (0xE771, "그리기"),
    (0xE82F, "전구"), (0xE706, "해"), (0xE708, "달"), (0xE7BF, "쇼핑"), (0xEC32, "커피"),
    (0xE80F, "집"), (0xE734, "별"), (0xEB51, "하트"), (0xE72E, "잠금"), (0xE721, "찾기"),
    (0xEA8F, "알림"), (0xE945, "번개"), (0xEC4A, "속도"), (0xE99A, "로봇"), (0xE794, "반짝임"),
];

/// `None`은 테마의 강조색을 따라간다.
pub type Tint = Option<[u8; 3]>;
pub const COLORS: [Tint; 10] = [
    None, Some([255, 221, 68]), Some([255, 153, 68]), Some([255, 102, 85]), Some([255, 119, 187]), Some([187, 136, 255]),
    Some([102, 170, 255]), Some([68, 221, 221]), Some([85, 221, 136]), Some([255, 255, 255]),
];
const THEMED: &str = "theme";

/// 설정의 아이콘 칸에 이미지 경로 대신 저장하는 값.
pub fn id(code: u16, tint: Tint) -> String {
    let color = tint.map_or(THEMED.into(), |[r, g, b]| format!("{r:02X}{g:02X}{b:02X}"));
    format!("{PREFIX}{code:04X}:{color}")
}

pub fn is_id(icon: &str) -> bool {
    icon.starts_with(PREFIX)
}

pub fn parse(icon: &str) -> Option<(u16, Tint)> {
    let (code, color) = icon.strip_prefix(PREFIX)?.split_once(':')?;
    let code = u16::from_str_radix(code, 16).ok()?;
    if color == THEMED {
        return Some((code, None));
    }
    let color = (color.len() == 6).then(|| u32::from_str_radix(color, 16).ok())??;
    Some((code, Some([(color >> 16) as u8, (color >> 8) as u8, color as u8])))
}

/// 네 배로 그린 뒤 줄여서 가장자리를 부드럽게 한다.
pub fn draw(code: u16, color: [u8; 3], size: u32) -> Result<RgbaImage> {
    let n = size * 4;
    let em = n * 10 / 11; // 글자 칸을 꽉 채우는 아이콘이 가장자리에서 잘리지 않게 한다.
    // SAFETY: 만든 GDI 개체는 모두 아래에서 해제하고, bits는 DIB가 살아 있는 동안만 읽는다.
    let big = unsafe {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO { bmiHeader: dib_header(n as i32, n as i32), ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let mut out = None;
        if let Ok(bitmap) = &bitmap {
            let old = SelectObject(dc, (*bitmap).into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xff_ffff));
            // Windows 11과 10의 아이콘 글꼴. 두 글꼴은 같은 번호를 쓴다.
            for face in ["Segoe Fluent Icons", "Segoe MDL2 Assets"] {
                let face = wide(face);
                let font = CreateFontW(-(em as i32), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_ONLY_PRECIS,
                    CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, PCWSTR(face.as_ptr()));
                let previous = SelectObject(dc, font.into());
                let mut index = 0u16;
                let text = [code, 0];
                GetGlyphIndicesW(dc, PCWSTR(text.as_ptr()), 1, &mut index, GGI_MARK_NONEXISTING_GLYPHS);
                let mut actual = [0u16; 64];
                let len = GetTextFaceW(dc, Some(&mut actual)).max(1) as usize - 1;
                let found = index != 0xffff && actual[..len] == face[..face.len() - 1];
                if found {
                    let mut rect = RECT { left: 0, top: 0, right: n as i32, bottom: n as i32 };
                    DrawTextW(dc, &mut [code], &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP);
                    let _ = GdiFlush();
                    let pixels = std::slice::from_raw_parts(bits as *const u8, (n * n * 4) as usize);
                    out = Some(RgbaImage::from_fn(n, n, |x, y| {
                        Rgba([color[0], color[1], color[2], pixels[((y * n + x) * 4 + 1) as usize]])
                    }));
                }
                SelectObject(dc, previous);
                let _ = DeleteObject(font.into());
                if found {
                    break;
                }
            }
            SelectObject(dc, old);
            let _ = DeleteObject((*bitmap).into());
        }
        let _ = DeleteDC(dc);
        out
    };
    let big = big.context("이 Windows에는 없는 아이콘입니다. 다른 아이콘을 골라 주세요.")?;
    ensure!(big.pixels().any(|p| p[3] > 0), "아이콘을 그릴 수 없습니다.");
    Ok(pixels::resize(&big, size, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        for color in COLORS {
            assert_eq!(parse(&id(0xE768, color)), Some((0xE768, color)));
        }
        for bad in ["", "glyph:", "glyph:E768", "glyph:XYZ:FFFFFF", "glyph:E768:FFF", "glyph:E768:한글", "data/icons/a.png"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn every_choice_is_distinct_and_inside_the_picture() {
        let mut seen: Vec<RgbaImage> = vec![];
        for (code, name) in GLYPHS {
            let im = draw(code, [255; 3], 44).unwrap();
            let edge = |i: u32| [(i, 0), (i, 43), (0, i), (43, i)];
            assert!((0..44).flat_map(edge).all(|(x, y)| im.get_pixel(x, y)[3] < 200), "{name} 잘림");
            assert!(im.pixels().filter(|p| p[3] > 100).count() > 60, "{name} 비어 있음");
            assert!(!seen.contains(&im), "{name} 중복");
            seen.push(im);
        }
    }
}
