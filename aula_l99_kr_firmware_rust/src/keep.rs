//! 키보드에 넣은 그림을 이 PC에 보관한다. 키보드에서는 읽어 올 수 없어, 업데이터로 복구한 뒤 다시 넣을 때 쓴다.
use crate::{layout::crc, media::{Media, Slot}, settings::replace};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::{fs, path::{Path, PathBuf}};

/// 작은 것부터 넣는다.
const SLOTS: [(Slot, &str); 3] = [(Slot::Background, "background"), (Slot::Photo, "photo"), (Slot::Gif, "gif")];

fn file(root: &Path, slot: Slot) -> PathBuf {
    let name = SLOTS.iter().find(|s| s.0 == slot).map_or("", |s| s.1);
    root.join("data").join("screen").join(format!("{name}.bin"))
}

/// 내용의 CRC32 뒤에, 키보드에 기록한 내용을 그대로 둔다.
pub fn save(root: &Path, slot: Slot, blob: &[u8]) -> Result<()> {
    replace(&file(root, slot), &[&crc(blob).to_le_bytes(), blob].concat())
}

/// 보관한 그림이 있는 자리.
pub fn slots(root: &Path) -> Vec<Slot> {
    SLOTS.iter().map(|s| s.0).filter(|slot| file(root, *slot).is_file()).collect()
}

/// "배경, GIF"처럼 적은 이름.
pub fn names(slots: &[Slot]) -> String {
    slots.iter().map(|s| s.name()).collect::<Vec<_>>().join(", ")
}

/// 편집기 미리보기에 깔 배경. 넣은 적이 없거나 읽을 수 없으면 없다.
pub fn background(root: &Path) -> Option<RgbaImage> {
    let content = fs::read(file(root, Slot::Background)).ok()?;
    let pixels: Vec<u16> = content.get(15..)?.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
    (pixels.len() == 320 * 480).then(|| Media::Image(pixels).preview(0))
}

/// 하나라도 손상되었으면 아무것도 넣기 전에 알 수 있도록 한 번에 읽는다.
pub fn load(root: &Path) -> Result<Vec<(Slot, Vec<u8>)>> {
    slots(root).into_iter().map(|slot| Ok((slot, read(root, slot)?))).collect()
}

fn read(root: &Path, slot: Slot) -> Result<Vec<u8>> {
    let content = fs::read(file(root, slot)).with_context(|| format!("보관한 {} 그림을 읽을 수 없습니다.", slot.name()))?;
    let good = content.split_first_chunk::<4>().filter(|(check, blob)| !blob.is_empty() && blob.len() <= slot.capacity() && crc(blob).to_le_bytes() == **check);
    ensure!(good.is_some(), "보관한 {} 그림이 손상되었습니다. 키보드는 그대로입니다. 그 자리에 그림을 새로 넣으면 다시 보관됩니다.", slot.name());
    Ok(content[4..].to_vec())
}

/// 이 편집기로 그 자리에 마지막에 넣은 그림.
pub fn media(root: &Path, slot: Slot) -> Result<Media> {
    Media::from_blob(slot, &read(root, slot)?).with_context(|| format!("보관한 {} 그림을 미리 볼 수 없습니다.", slot.name()))
}

/// 보관하지 못했을 때, 이미 키보드에 없는 예전 그림을 지운다.
pub fn forget(root: &Path, slot: Slot) {
    let _ = fs::remove_file(file(root, slot));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_latest_picture_of_each_slot() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(slots(root).is_empty() && load(root).unwrap().is_empty());
        save(root, Slot::Gif, &[1; 9]).unwrap();
        save(root, Slot::Background, &[2; 5]).unwrap();
        save(root, Slot::Gif, &[3; 7]).unwrap();
        assert_eq!(names(&slots(root)), "배경, GIF");
        assert_eq!(load(root).unwrap(), [(Slot::Background, vec![2; 5]), (Slot::Gif, vec![3; 7])]);
    }

    #[test]
    fn damaged_pictures_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), Slot::Background, &[2; 5]).unwrap();
        for bad in [&b""[..], &[1, 2], &[0; 4], &[0, 0, 0, 0, 9, 9]] {
            fs::write(file(dir.path(), Slot::Photo), bad).unwrap();
            assert!(load(dir.path()).is_err());
        }
        save(dir.path(), Slot::Photo, &vec![7; Slot::Photo.capacity() + 1]).unwrap();
        assert!(load(dir.path()).is_err());
    }
}
