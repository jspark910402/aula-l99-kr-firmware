//! 새 디자인의 테마 색.
//!
//! 그림에는 완성된 색 대신 "강조색 70% + 카드색 30%" 같은 비율이 들어 있고(`tools/make_theme.py`),
//! 고른 색을 곱해 더하면 가장자리까지 자연스러운 그림이 된다.
use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, io::{Cursor, Read}, sync::LazyLock};

pub type Color = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    pub accent: Color,
    pub card: Color,
    pub background: Color,
    /// 도트 테마(`pixel`).
    #[serde(default)]
    pub pixel: bool,
}
impl Default for Theme {
    fn default() -> Self {
        Self { accent: ACCENTS[0], card: CARDS[0], background: BACKGROUNDS[0], pixel: false }
    }
}

// 화면은 색마다 16단계라 17의 배수로 둔다. 글자가 흰색이므로 카드와 배경은 어둡고, 강조색은 밝다.
pub const ACCENTS: [Color; 9] = [
    [255, 204, 68], [255, 153, 68], [255, 119, 102], [255, 136, 187], [187, 153, 255],
    [119, 170, 255], [68, 221, 221], [102, 221, 136], [238, 238, 238],
];
pub const CARDS: [Color; 8] = [
    [34, 34, 34], [51, 51, 51], [34, 34, 51], [34, 51, 68], [34, 51, 51], [51, 34, 51], [68, 34, 51], [51, 34, 34],
];
pub const BACKGROUNDS: [Color; 7] = [
    [0, 0, 0], [17, 17, 17], [17, 17, 34], [0, 17, 34], [17, 34, 34], [34, 17, 34], [34, 17, 17],
];

impl Theme {
    /// 도트 테마의 처음 색: 노랑과 남색.
    pub fn dots() -> Self {
        Self { accent: ACCENTS[0], card: CARDS[2], background: BACKGROUNDS[2], pixel: true }
    }

    /// 강조, 카드, 테두리, 구분선, 안쪽, 배경. 나머지 색은 카드색에서 정한다.
    fn roles(&self) -> [Color; 6] {
        let card = self.card;
        [self.accent, card, card.map(|v| v.saturating_add(68)), card.map(|v| v.saturating_add(17)), card.map(|v| v / 2), self.background]
    }

    fn table(&self) -> Vec<Color> {
        let roles = self.roles();
        DATA.recipes.iter().map(|r| std::array::from_fn(|c| {
            let mixed: u32 = roles.iter().zip(r).map(|(role, share)| role[c] as u32 * *share as u32).sum();
            ((mixed + 127) / 255 + r[6 + c] as u32).min(255) as u8
        })).collect()
    }

    pub fn image(&self, name: &str) -> Result<RgbaImage> {
        let art = DATA.images.get(name).with_context(|| format!("테마 그림이 없습니다: {name}"))?;
        let table = self.table();
        Ok(RgbaImage::from_fn(art.width, art.height, |x, y| {
            let i = (y * art.width + x) as usize;
            let [r, g, b] = table[art.recipe[i] as usize];
            Rgba([r, g, b, art.alpha[i]])
        }))
    }

    /// `modern::menus`를 적용한 화면 파일의 메뉴 그림에 색을 입힌다. 모양과 투명도는 그대로다.
    pub fn paint(&self, data: &mut [u8]) -> Result<()> {
        let table = self.table();
        for span in &DATA.spans {
            let place = data.get_mut(span.at..span.at + span.recipe.len() * 2).context("테마 색을 넣을 수 없는 화면 파일입니다.")?;
            for (word, recipe) in place.chunks_exact_mut(2).zip(&span.recipe) {
                let color = table[*recipe as usize];
                let value = if span.packed {
                    rgb565(color)
                } else {
                    let [r, g, b] = color.map(|v| (v as u16 + 8) / 17);
                    match word[1] >> 4 {
                        0 => 0,
                        a => (a as u16) << 12 | r << 8 | g << 4 | b,
                    }
                };
                word.copy_from_slice(&value.to_le_bytes());
            }
        }
        Ok(())
    }
}

pub fn rgb565(color: Color) -> u16 {
    let part = |v: u8, max: u32| ((v as u32 * max + 127) / 255) as u16;
    part(color[0], 31) << 11 | part(color[1], 63) << 5 | part(color[2], 31)
}

struct Art { width: u32, height: u32, alpha: Vec<u8>, recipe: Vec<u16> }
/// 화면 파일에서 색을 바꿀 구간. `packed`면 RGB565(압축 그림의 색 표, 알림 창), 아니면 ARGB4444.
struct Span { packed: bool, at: usize, recipe: Vec<u16> }
struct Data { recipes: Vec<[u8; 9]>, spans: Vec<Span>, images: HashMap<String, Art> }

static DATA: LazyLock<Data> = LazyLock::new(|| read().expect("프로그램에 든 테마 자료가 손상되었습니다."));

fn read() -> Result<Data> {
    let words = |bytes: &[u8]| -> Vec<u16> { bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect() };
    let mut archive = zip::ZipArchive::new(Cursor::new(include_bytes!("../res/modern/theme.zip")))?;
    let mut data = Data { recipes: vec![], spans: vec![], images: HashMap::new() };
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let name = file.name()?.to_string();
        let mut body = vec![];
        file.read_to_end(&mut body)?;
        if name == "recipes" {
            data.recipes = body.chunks_exact(9).map(|r| r.try_into().unwrap()).collect();
        } else if name == "spans" {
            let mut rest = &body[..];
            while let Some((head, tail)) = rest.split_first_chunk::<12>() {
                let [kind, at, count] = std::array::from_fn(|i| u32::from_le_bytes(head[i * 4..i * 4 + 4].try_into().unwrap()) as usize);
                let (recipe, next) = tail.split_at_checked(count * 2).context("구간")?;
                data.spans.push(Span { packed: kind == 1, at, recipe: words(recipe) });
                rest = next;
            }
        } else if let Some(name) = name.strip_prefix("image/") {
            let size = words(&body[..4]);
            let count = size[0] as usize * size[1] as usize;
            ensure!(body.len() == 4 + count * 3, "그림 크기");
            data.images.insert(name.into(), Art {
                width: size[0] as u32, height: size[1] as u32, alpha: body[4..4 + count].to_vec(), recipe: words(&body[4 + count..]),
            });
        }
    }
    let known = |list: &[u16]| list.iter().all(|r| (*r as usize) < data.recipes.len());
    ensure!(data.spans.iter().all(|s| known(&s.recipe)) && data.images.values().all(|a| known(&a.recipe)), "비율 번호");
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_go_where_they_should() {
        let theme = Theme { accent: [1, 2, 3], card: [34, 51, 68], background: [9, 8, 7], pixel: false };
        let panel = theme.image("panel").unwrap();
        assert_eq!(panel.dimensions(), (320, 480));
        assert_eq!(panel.get_pixel(0, 479).0, [9, 8, 7, 255]);
        assert_eq!(theme.image("card").unwrap().get_pixel(46, 45).0, [34, 51, 68, 255]);
        assert!(theme.image("home_ko").unwrap().pixels().any(|p| p.0 == [1, 2, 3, 255]));
        assert!(theme.image("없음").is_err());
    }

    /// 흰 글자와 어두운 글자가 어떤 조합에서도 읽혀야 한다.
    #[test]
    fn every_choice_is_readable() {
        let light = |c: Color| c.map(|v| (v as f64 / 255.0).powf(2.2)).iter().zip([0.2126, 0.7152, 0.0722]).map(|(v, k)| v * k).sum::<f64>();
        let contrast = |a: Color, b: Color| { let (a, b) = (light(a), light(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05) };
        for card in CARDS {
            assert!(contrast(card, [255; 3]) > 9.0 && contrast(card.map(|v| v + 17), [255; 3]) > 7.0);
            for accent in ACCENTS {
                assert!(contrast(card, accent) > 4.5 && contrast(accent, [17; 3]) > 7.0, "{card:?} {accent:?}");
            }
        }
        assert!(BACKGROUNDS.iter().all(|c| contrast(*c, [153; 3]) > 4.5));
    }
}
