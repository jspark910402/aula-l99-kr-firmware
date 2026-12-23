//! 설정과 이 PC에 보관한 그림을 파일 하나로 내보내고 가져온다. 형식은 ZIP이다.
use crate::{glyphs, keep, settings::{self, Settings}};
use anyhow::{Context, Result, bail, ensure};
use std::{fs, io::{Cursor, Read, Write}, path::Path, time::SystemTime};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const SETTINGS: &str = "settings.local.json";
const FOLDERS: [&str; 3] = ["icons", "pixel", "screen"];
/// 압축을 푼 크기의 한도. 그림 자리 셋을 다 채워도 30MB쯤이다.
const MOST: u64 = 256 << 20;
const FILES: usize = 1000;
const INCOMING: &str = "data-incoming";

/// `data` 안의 자리로 쓸 수 있는 이름인가. 다른 폴더로 빠져나가는 이름은 받지 않는다.
fn allowed(name: &str) -> bool {
    let plain = |file: &str| !file.is_empty() && !file.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) && !file.contains(char::is_control) && !file.ends_with(['.', ' ']);
    name == SETTINGS || name.split_once('/').is_some_and(|(folder, file)| FOLDERS.contains(&folder) && plain(file))
}

/// 내보낸 그림의 수를 돌려준다.
pub fn save(root: &Path, settings: &Settings, to: &Path) -> Result<usize> {
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    let options = SimpleFileOptions::default();
    zip.start_file(SETTINGS, options)?;
    zip.write_all(&serde_json::to_vec_pretty(settings)?)?;
    let mut count = 0;
    for folder in FOLDERS {
        let path = root.join("data").join(folder);
        if !path.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            let Ok(file) = entry.file_name().into_string() else { continue };
            let name = format!("{folder}/{file}");
            // 저장하다 만 파일은 뺀다.
            if !entry.file_type()?.is_file() || !allowed(&name) || file.ends_with(".new") {
                continue;
            }
            let content = fs::read(entry.path()).with_context(|| format!("{name}을 읽을 수 없습니다."))?;
            zip.start_file(&name, options)?;
            zip.write_all(&content)?;
            count += 1;
        }
    }
    settings::replace(to, &zip.finish()?.into_inner())?;
    Ok(count)
}

/// 검사를 모두 통과한 다음에만 `data` 폴더를 바꾼다. 전의 폴더가 있었으면 그 새 이름을 함께 돌려준다.
pub fn load(root: &Path, from: &Path) -> Result<(Settings, Option<String>)> {
    let staging = root.join(INCOMING);
    if staging.exists() {
        fs::remove_dir_all(&staging).context("전에 가져오다 만 폴더를 지우지 못했습니다.")?;
    }
    let result = unpack(&staging, from).and_then(|settings| Ok((settings, swap(root, &staging)?)));
    let _ = fs::remove_dir_all(&staging);
    result
}

fn unpack(staging: &Path, from: &Path) -> Result<Settings> {
    const OTHER: &str = "이 편집기에서 내보낸 파일이 아닙니다.";
    let mut zip = ZipArchive::new(fs::File::open(from).context("파일을 열 수 없습니다.")?).context(OTHER)?;
    ensure!(zip.len() <= FILES && zip.index_for_name(SETTINGS).is_some(), OTHER);
    let data = staging.join("data");
    let mut room = MOST;
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        let name = entry.name().context(OTHER)?.into_owned();
        ensure!(allowed(&name), "{OTHER} 모르는 파일이 들어 있습니다: {name}");
        let mut content = vec![];
        entry.take(room + 1).read_to_end(&mut content).with_context(|| format!("{name}이 손상되었습니다."))?;
        room = room.checked_sub(content.len() as u64).context("파일이 너무 큽니다.")?;
        let path = data.join(&name);
        fs::create_dir_all(path.parent().unwrap_or(&data))?;
        fs::write(path, content)?;
    }
    let mut settings = Settings::load(staging)?;
    // 그림은 함께 들어 있는 것만 쓴다.
    for icon in settings.rows.iter_mut().map(|row| &mut row.icon).chain(&mut settings.home) {
        let inside = icon.strip_prefix("data/").is_some_and(|name| name.starts_with("icons/") && allowed(name) && data.join(name).is_file());
        if !inside && !glyphs::is_id(icon) {
            icon.clear();
        }
    }
    keep::load(staging)?;
    settings.save(staging)?;
    Ok(settings)
}

fn swap(root: &Path, staging: &Path) -> Result<Option<String>> {
    let (data, now) = (root.join("data"), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_secs());
    let before = data.exists().then(|| format!("data-before-{now}"));
    if let Some(name) = &before {
        fs::rename(&data, root.join(name)).context("data 폴더를 바꾸지 못했습니다. 탐색기나 다른 프로그램에서 그 폴더를 닫고 다시 해 주세요. 설정은 그대로입니다.")?;
    }
    if let Err(e) = fs::rename(staging.join("data"), &data) {
        if let Some(name) = &before && fs::rename(root.join(name), &data).is_err() {
            bail!("가져오지 못했습니다. 전의 설정은 {name} 폴더에 있습니다. 이름을 data로 바꾸면 돌아옵니다: {e}");
        }
        return Err(e).context("가져오지 못했습니다. 설정은 그대로입니다.");
    }
    Ok(before)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Slot;

    fn archive(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
        for (name, content) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn everything_moves_to_another_folder() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut settings = Settings::default();
        settings.rows[0].target = "문구: 안녕하세요".into();
        settings.rows[1].icon = "data/icons/a.png".into();
        settings.rows[2].icon = r"C:\other.png".into();
        for (name, content) in [("icons/a.png", "그림"), ("pixel/설정.png", "도트"), ("pixel/a.new", "쓰다 만 것")] {
            settings::replace(&old.path().join("data").join(name).with_extension("tmp"), b"").unwrap();
            fs::write(old.path().join("data").join(name), content).unwrap();
        }
        for tmp in ["icons/a.tmp", "pixel/설정.tmp", "pixel/a.tmp"] {
            fs::remove_file(old.path().join("data").join(tmp)).unwrap();
        }
        keep::save(old.path(), Slot::Photo, &[7; 9]).unwrap();
        let file = old.path().join("backup.zip");
        assert_eq!(save(old.path(), &settings, &file).unwrap(), 3);

        Settings::default().save(new.path()).unwrap();
        let (loaded, before) = load(new.path(), &file).unwrap();
        settings.rows[2].icon.clear();
        assert_eq!(loaded, settings);
        assert_eq!(Settings::load(new.path()).unwrap(), settings);
        assert_eq!(keep::load(new.path()).unwrap(), [(Slot::Photo, vec![7; 9])]);
        assert_eq!(fs::read_to_string(new.path().join("data/pixel/설정.png")).unwrap(), "도트");
        assert!(new.path().join(before.unwrap()).join(SETTINGS).is_file());
        assert!(!new.path().join(INCOMING).exists());
    }

    #[test]
    fn bad_files_change_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut mine = Settings::default();
        mine.rows[0].name = "내 것".into();
        mine.save(root).unwrap();
        let good = serde_json::to_vec(&Settings::default()).unwrap();
        let file = root.join("bad.zip");
        let cases: [&[(&str, &[u8])]; 6] = [
            &[("icons/a.png", b"")],
            &[(SETTINGS, b"{}")],
            &[(SETTINGS, &good), ("../evil.exe", b"x")],
            &[(SETTINGS, &good), ("icons/../../evil", b"x")],
            &[(SETTINGS, &good), ("icons/a:b", b"x")],
            &[(SETTINGS, &good), ("screen/gif.bin", b"broken")],
        ];
        for files in cases {
            archive(&file, files);
            assert!(load(root, &file).is_err());
        }
        fs::write(&file, "zip이 아님").unwrap();
        assert!(load(root, &file).is_err());
        assert_eq!(Settings::load(root).unwrap(), mine);
        assert_eq!(fs::read_dir(root).unwrap().count(), 2, "data와 bad.zip만 남는다");
    }
}
