//! 화면 그림의 픽셀 형식(ARGB4444)과 합성, 크기 조절.
use image::{Rgba, RgbaImage, imageops::{self, FilterType}};

pub fn encode(im: &RgbaImage) -> Vec<u8> {
    // 바이트마다 색 두 개: 앞은 초록·파랑, 뒤는 투명도·빨강.
    im.pixels().flat_map(|Rgba([r, g, b, a])| [g & 0xf0 | b >> 4, a & 0xf0 | r >> 4]).collect()
}

pub fn decode(data: &[u8], w: u32, h: u32) -> RgbaImage {
    let spread = |v: u8| v & 15 | v << 4;
    let mut pixels = data.chunks_exact(2).map(|p| Rgba([spread(p[1]), spread(p[0] >> 4), spread(p[0]), spread(p[1] >> 4)]));
    RgbaImage::from_fn(w, h, |_, _| pixels.next().unwrap_or(Rgba([0; 4])))
}

/// `top`을 (x, y)에 겹친다. 바탕이 투명해도 색이 맞다.
pub fn over(base: &mut RgbaImage, top: &RgbaImage, x: u32, y: u32) {
    for (px, py, s) in top.enumerate_pixels() {
        let d = base.get_pixel_mut(x + px, y + py);
        let (sa, da) = (s[3] as u32 * 255, d[3] as u32 * (255 - s[3] as u32));
        let total = sa + da;
        if total > 0 {
            for c in 0..3 {
                d[c] = ((s[c] as u32 * sa + d[c] as u32 * da + total / 2) / total) as u8;
            }
            d[3] = ((total + 127) / 255) as u8;
        }
    }
}

/// 투명한 곳의 숨은 색이 가장자리에 번지지 않도록 투명도를 곱한 채로 줄인다.
pub fn resize(im: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    if im.dimensions() == (w, h) {
        return im.clone();
    }
    let mut im = im.clone();
    for p in im.pixels_mut() {
        let a = p[3] as u32;
        (0..3).for_each(|c| p[c] = ((p[c] as u32 * a + 127) / 255) as u8);
    }
    let mut im = imageops::resize(&im, w, h, FilterType::Lanczos3);
    for p in im.pixels_mut().filter(|p| p[3] > 0) {
        let a = p[3] as u32;
        (0..3).for_each(|c| p[c] = ((p[c] as u32 * 255 + a / 2) / a).min(255) as u8);
    }
    im
}

/// CRC-16/MODBUS. 사진·GIF 묶음과 전송 패킷에 쓰인다.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc = u16::MAX;
    for byte in data {
        crc ^= u16::from(*byte);
        for _ in 0..8 {
            let carry = crc & 1;
            crc = crc >> 1 ^ carry * 0xa001;
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_and_blending() {
        assert_eq!(encode(&RgbaImage::from_pixel(1, 1, Rgba([0x12, 0x34, 0x56, 0x78]))), 0x7135u16.to_le_bytes());
        assert_eq!(decode(&0x7135u16.to_le_bytes(), 1, 1).get_pixel(0, 0).0, [0x11, 0x33, 0x55, 0x77]);
        assert_eq!(crc16(b"123456789"), 0x4B37);
        let half = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 128]));
        for (under, expected) in [([0, 0, 255, 255], [128, 0, 127, 255]), ([0, 0, 255, 0], [255, 0, 0, 128])] {
            let mut im = RgbaImage::from_pixel(1, 1, Rgba(under));
            over(&mut im, &half, 0, 0);
            assert_eq!(im.get_pixel(0, 0).0, expected);
        }
    }

    #[test]
    fn hidden_colours_do_not_bleed() {
        // 투명한 쪽에 숨은 파랑이 있어도 줄인 그림은 빨강만 보인다.
        let im = RgbaImage::from_fn(64, 64, |x, _| if x < 32 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 0]) });
        assert!(resize(&im, 15, 15).pixels().all(|p| p[3] < 8 || (p[0] > 230 && p[2] < 10)));
    }
}
