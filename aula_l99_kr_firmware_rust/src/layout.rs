//! 제조사 원본 화면과 저장 공간의 자리.
use crate::{modern, settings::Settings};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, ops::Range, path::Path};

/// `tools/stock.py`가 제조사 초기화 패키지에서 꺼낸 파일.
pub const STOCK: &str = "assets/stock-screen.zip";
const STOCK_SHA: &str = "4cb3fa5c77eea973a2b62ca61873f071692694f4c9a1832507fe2c8c9ba582b4";
const STOCK_SIZE: u64 = 127_599_044;
/// 버튼과 홈 메뉴 그림의 자리. 원본에서 비어 있고, 저장 장치의 지우기 단위(128KB) 세 개에 딱 맞는다.
pub const BASE: usize = 0xA8_0000;
pub const CAPACITY: usize = 3 * 0x2_0000;
/// 사용자가 바꾸는 배경·사진 액자·GIF.
pub const MEDIA: Range<usize> = 0x0400_0000..0x05B1_0000;

/// 화면 장치가 쓰는 CRC32. 다항식은 흔한 것과 같지만 0에서 시작하고 결과를 뒤집지 않는다.
pub fn crc(data: &[u8]) -> u32 {
    let mut hasher = crc32fast::Hasher::new_with_initial(u32::MAX);
    hasher.update(data);
    !hasher.finalize()
}

pub fn sha256(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn bytes<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N]> {
    let slice = at.checked_add(N).and_then(|end| data.get(at..end));
    Ok(slice.context("화면 파일 범위를 벗어난 주소입니다.")?.try_into()?)
}
pub(crate) fn u16_at(data: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(bytes(data, at)?))
}
pub(crate) fn u32_at(data: &[u8], at: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(bytes(data, at)?) as usize)
}

pub fn read_stock(root: &Path) -> Result<Vec<u8>> {
    let path = root.join(STOCK);
    let file = File::open(&path).with_context(|| format!("제조사 원본 화면 파일이 없습니다: {}", path.display()))?;
    let mut data = Vec::with_capacity(STOCK_SIZE as usize);
    zip::ZipArchive::new(file)?.by_index(0)?.take(STOCK_SIZE + 1).read_to_end(&mut data)?;
    ensure!(sha256(&data) == STOCK_SHA, "제조사 원본 화면 파일이 아니거나 손상되었습니다: {}", path.display());
    Ok(data)
}

/// 원본에 새 화면과 사용자 그림을 넣은, 키보드에 들어갈 화면 전체.
pub fn compose(root: &Path, settings: &Settings, pictures: &[RgbaImage]) -> Result<Vec<u8>> {
    let mut data = read_stock(root)?;
    modern::patch(&mut data, &settings.theme, &settings.layout)?;
    modern::install(&mut data[BASE..BASE + CAPACITY], &settings.layout, pictures)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_vectors() {
        // 흔한 CRC32("123456789" → CBF43926)와 시작값·끝값만 다르다.
        assert_eq!(crc(b"123456789"), 0x2DFD2D88);
    }
}
