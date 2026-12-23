//! 제조사 원본 화면과 저장 공간의 자리.
use crate::{boot, modern, player, scene, settings::Settings};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, ops::Range, path::Path};

/// `tools/stock.py`가 제조사 초기화 패키지에서 꺼낸 파일.
pub const STOCK: &str = "assets/stock-screen.zip";
const STOCK_SHA: &str = "4cb3fa5c77eea973a2b62ca61873f071692694f4c9a1832507fe2c8c9ba582b4";
const STOCK_SIZE: u64 = 127_599_044;
/// 이 프로그램이 제조사 원본에서 바꾸는 부분은 버튼 그림과 글자 그림을 빼고 모두 이 앞에 있다.
pub const OURS: usize = 0xB8_0000;
/// 버튼과 홈 메뉴 그림의 자리. 원본 화면 뒤의 빈 공간이고, 저장 장치의 지우기 단위(128KB) 세 개에 딱 맞는다.
/// 화면 펌웨어는 켜져 있는 동안 0x04000000 뒤에만 쓰게 하므로, 여기 두면 화면을 끄지 않고 바꿀 수 있다.
/// 저장 장치의 맨 끝은 불량 블록을 대신하는 자리라 멀리 떨어뜨렸다.
pub const BASE: usize = 0x7A0_0000;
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

/// 제조사 원본의 앞부분(`OURS`까지). 미리보기에만 쓰므로 전체를 풀거나 확인하지 않는다.
pub fn read_stock_head(root: &Path) -> Result<Vec<u8>> {
    let mut data = vec![];
    zip::ZipArchive::new(File::open(root.join(STOCK))?)?.by_index(0)?.take(OURS as u64).read_to_end(&mut data)?;
    Ok(data)
}

/// 제조사 원본 뒤에 빈 그림 자리를 붙여 돌려준다.
pub fn read_stock(root: &Path) -> Result<Vec<u8>> {
    let path = root.join(STOCK);
    let file = File::open(&path).with_context(|| format!("제조사 원본 화면 파일이 없습니다: {}", path.display()))?;
    let mut data = Vec::with_capacity(STOCK_SIZE as usize);
    zip::ZipArchive::new(file)?.by_index(0)?.take(STOCK_SIZE + 1).read_to_end(&mut data)?;
    ensure!(sha256(&data) == STOCK_SHA, "제조사 원본 화면 파일이 아니거나 손상되었습니다: {}", path.display());
    data.resize(BASE + CAPACITY, 0);
    Ok(data)
}

/// 원본에 새 화면과 사용자 그림을 넣은, 키보드에 들어갈 화면 전체.
pub fn compose(root: &Path, settings: &Settings, pictures: &[RgbaImage]) -> Result<Vec<u8>> {
    let mut data = read_stock(root)?;
    modern::patch(&mut data, &settings.theme, &settings.layout)?;
    player::install(&mut data, &settings.theme)?;
    boot::install(&mut data, root, settings.boot)?;
    if settings.theme.pixel {
        scene::install(&mut data, root, &settings.theme, &settings.layout)?;
    }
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
