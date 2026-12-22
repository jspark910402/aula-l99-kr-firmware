//! 업데이터로 복구 준비: 새 화면 파일을 제조사 업데이터 옆에 둔다. 키보드와는 통신하지 않는다.
//!
//! 업데이터는 자기 폴더의 `UartTFT-II_Flash.bin`을 화면에, `HFD_Code_V2.*.bin`이 있으면
//! 키보드 본체에 기록한다. 그래서 폴더에 다른 `.bin`이 있으면 시작하지 않는다.
use crate::{layout::{self, sha256}, settings::Settings};
use anyhow::{Context, Result, bail, ensure};
use image::RgbaImage;
use std::{fs, path::{Path, PathBuf}};

const PROGRAM: &str = "HFD_ISP_TOOL_V1.31.exe";
const PROGRAM_SHA: &str = "140efddf2fbb76aa172fdc524630917714efb9249f37edeccc6c07ad58901e41";
const SCREEN: &str = "UartTFT-II_Flash.bin";

/// 업데이터가 실행되는 데 필요한 파일만 하위 폴더까지 복사한다.
fn copy_program(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from).with_context(|| format!("제조사 업데이터 폴더가 없습니다: {}", from.display()))? {
        let source = entry?.path();
        let target = to.join(source.file_name().unwrap_or_default());
        let kind = source.extension().unwrap_or_default().to_ascii_lowercase();
        if source.is_dir() {
            copy_program(&source, &target)?;
        } else if ["exe", "dll", "ini", "qm"].iter().any(|k| kind == *k) {
            fs::copy(&source, &target).with_context(|| format!("{}을 만들 수 없습니다. 업데이터가 열려 있으면 닫아 주세요.", target.display()))?;
        }
    }
    Ok(())
}

/// 실행할 업데이터의 경로를 돌려준다.
pub fn prepare(root: &Path, settings: &Settings, pictures: &[RgbaImage]) -> Result<PathBuf> {
    let folder = root.join("update-package");
    copy_program(&root.join("vendor"), &folder)?;
    for entry in fs::read_dir(&folder)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.to_ascii_lowercase().ends_with(".bin") && name != SCREEN {
            bail!("업데이터 폴더에 화면이 아닌 펌웨어 {name}이 있어 멈췄습니다. 함께 기록되지 않게 {}에서 옮겨 주세요.", folder.display());
        }
    }
    let program = folder.join(PROGRAM);
    let found = sha256(&fs::read(&program).context("제조사 업데이터가 없습니다.")?);
    ensure!(found == PROGRAM_SHA, "제조사 업데이터 1.31과 다른 파일입니다. vendor 폴더를 확인해 주세요.");

    let image = layout::compose(root, settings, pictures)?;
    let screen = folder.join(SCREEN);
    fs::write(&screen, &image).with_context(|| format!("화면 파일을 저장할 수 없습니다: {}", screen.display()))?;
    ensure!(fs::read(&screen)? == image, "저장한 화면 파일을 다시 읽으니 내용이 다릅니다. 디스크를 확인해 주세요.");
    Ok(program)
}
