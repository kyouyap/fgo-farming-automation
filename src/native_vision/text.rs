//! JP support strips. PP-OCRv6 recognition only, with CTC blank and repeat removal.
use super::{Pixels, Rect};
use crate::{catalog::Catalog, vision::Row};
use anyhow::{Result, ensure};
use ort::{session::Session, value::Tensor};
use std::{cell::RefCell, fs, path::Path};
use unicode_normalization::UnicodeNormalization;

struct Model {
    session: Session,
    alphabet: Vec<String>,
}

impl Model {
    fn open() -> Result<Self> {
        let root = Path::new(".local/upstream/mash/sidecar/cv-runtime/models");
        let session = Session::builder()?
            .with_intra_threads(1)
            .map_err(|e| anyhow::anyhow!(e.to_string()))?
            .commit_from_file(root.join("PP-OCRv6_rec_small.onnx"))?;
        let mut alphabet = vec![String::new()];
        alphabet.extend(
            fs::read_to_string(root.join("PP-OCRv6_small_rec_dict.txt"))?
                .lines()
                .map(str::to_owned),
        );
        alphabet.push(" ".into());
        Ok(Self { session, alphabet })
    }

    fn read(&mut self, rgb: &[u8], width: usize, area: Rect) -> Result<(String, f32)> {
        let Rect(x, y, w, h) = area;
        let (right, bottom) = area.end();
        ensure!(
            w > 0 && h > 0 && right <= width && bottom <= rgb.len() / (width * 3),
            "invalid text strip"
        );
        let scaled = (w * 48).div_ceil(h).min(1280);
        let cols = scaled.max(320);
        let mut data = vec![0f32; 3 * 48 * cols];
        let coord = |i: usize, src: usize, dest: usize| {
            let at =
                ((i as f32 + 0.5) * src as f32 / dest as f32 - 0.5).clamp(0., (src - 1) as f32);
            (at as usize, (at as usize + 1).min(src - 1), at.fract())
        };
        for j in 0..48 {
            let (a, b, fy) = coord(j, h, 48);
            for i in 0..scaled {
                let (l, r, fx) = coord(i, w, scaled);
                for c in 0..3 {
                    let sample = |dx: usize, dy: usize| {
                        f32::from(rgb[((y + dy) * width + x + dx) * 3 + 2 - c])
                    };
                    let row = |dy| sample(l, dy) * (1. - fx) + sample(r, dy) * fx;
                    data[(c * 48 + j) * cols + i] =
                        (row(a) * (1. - fy) + row(b) * fy).round() / 127.5 - 1.;
                }
            }
        }
        let tensor = Tensor::from_array(([1, 3, 48, cols], data))?;
        let outputs = self.session.run(ort::inputs![tensor])?;
        let (shape, values) = outputs[0].try_extract_tensor::<f32>()?;
        ensure!(
            shape.len() == 3 && shape[0] == 1 && shape[2] as usize == self.alphabet.len(),
            "unexpected OCR dictionary"
        );
        let mut text = String::new();
        let (mut previous, mut count, mut score) = (0, 0, 0.);
        for timestep in values.chunks_exact(self.alphabet.len()) {
            let (id, &confidence) = timestep
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap();
            if id != 0 && id != previous {
                text.push_str(&self.alphabet[id]);
                score += confidence;
                count += 1;
            }
            previous = id;
        }
        Ok((
            text.nfkc().filter(|c| !c.is_whitespace()).collect(),
            score / count.max(1) as f32,
        ))
    }
}

thread_local! {static MODEL:RefCell<Option<Model>>=const{RefCell::new(None)};}
pub(super) fn read(rgb: &[u8], width: usize, area: Rect) -> Result<(String, f32)> {
    MODEL.with_borrow_mut(|model| {
        if model.is_none() {
            *model = Some(Model::open()?);
        }
        model.as_mut().unwrap().read(rgb, width, area)
    })
}

pub(super) fn digits(rgb: &[u8], width: usize, area: Rect) -> Option<u32> {
    let (text, score) = read(rgb, width, area).ok()?;
    if score < 0.85 {
        return None;
    }
    text.parse().ok()
}

fn panel(rgb: &[u8], top: usize) -> Option<usize> {
    let mut count = 0;
    for y in top + 78..(top + 154).min(1080) {
        let mut blue = 0;
        for x in 1114..1210 {
            let offset = (y * 1920 + x) * 3;
            if rgb[offset + 2].saturating_sub(rgb[offset]) >= 30 {
                blue += 1;
            }
        }
        if blue >= 77 {
            count += 1;
        } else {
            count = 0;
        }
        if count == 13 {
            return Some(y - 12);
        }
    }
    None
}

fn strip(game: &Pixels, x: usize, y: usize, w: usize, h: usize) -> Rect {
    let last = (x..x + w)
        .rev()
        .find(|&col| (y..y + h).filter(|&row| game.pixel(col, row) < 90).count() >= 3);
    Rect(x, y, last.map_or(w, |col| (col - x + 40).min(w)), h)
}

fn saturation([r, g, b]: [u8; 3]) -> u32 {
    let high = r.max(g).max(b);
    255 * u32::from(high - r.min(g).min(b)) / u32::from(high.max(1))
}

fn pixel(rgb: &[u8], x: usize, y: usize) -> [u8; 3] {
    let offset = (y * 1920 + x) * 3;
    [rgb[offset], rgb[offset + 1], rgb[offset + 2]]
}

fn player(rgb: &[u8], catalog: &Catalog, top: usize) -> Result<Option<String>> {
    if catalog.player_aliases.is_empty() || !catalog.mirrored {
        return Ok(None);
    }
    let badge = |gold: bool| {
        (568..1084).find(|&x| {
            (top - 17..top + 59)
                .filter(|&y| {
                    let color @ [r, g, b] = pixel(rgb, x, y);
                    let hue = (i32::from(g) - i32::from(b)) * 30;
                    let range = i32::from(r) - i32::from(b);
                    saturation(color) > 110
                        && (!gold || (r > 130 && hue > 9 * range && hue < 25 * range))
                })
                .count()
                > 5
        })
    };
    let Some(mut x) = badge(false) else {
        return Ok(None);
    };
    if x < 592 {
        x = badge(true).unwrap_or(0);
    }
    if x < 592 {
        return Ok(None);
    }
    let (name, score) = read(rgb, 1920, Rect(566, top - 20, x - 572, 85))?;
    Ok(catalog
        .player_aliases
        .get(&name)
        .filter(|_| score >= 0.96)
        .cloned())
}

fn np_value(text: &str) -> Option<(&str, u32)> {
    let (np, suffix) = text.rsplit_once("Lv.")?;
    let mut chars = suffix.chars();
    let level = chars.next()?.to_digit(10)?;
    ((1..=5).contains(&level) && !chars.any(|c| c.is_numeric())).then_some((np, level))
}

fn label(text: &str) -> String {
    text.nfkc()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '·' { '・' } else { c })
        .collect()
}

fn identify(catalog: &Catalog, name: &str, np: &str, row: &mut Row) {
    let names = catalog
        .candidates
        .iter()
        .chain(catalog.name.iter().map(|key| (key, &catalog.nps)));
    let mut matches = names
        .filter(|(key, _)| label(key) == label(name))
        .flat_map(|(key, nps)| {
            nps.iter()
                .filter(|value| label(value) == label(np))
                .map(move |value| (key, value))
        });
    if let Some((key, value)) = matches.next()
        && matches.next().is_none()
    {
        row.name = Some(key.clone());
        row.np = Some(value.clone());
    }
}

fn level(text: &str) -> Option<u32> {
    let (a, b) = text
        .trim_start_matches("Lv.")
        .trim_start_matches('.')
        .split_once('/')?;
    let current = a.parse::<u32>().ok()?;
    let max = b.parse::<u32>().ok()?;
    (current > 0 && current <= max && max <= 120).then_some(current)
}

pub(super) fn details(
    game: &Pixels,
    rgb: &[u8],
    catalog: &Catalog,
    top: f64,
    row: &mut Row,
) -> Result<()> {
    let y = (top * 1080.).round() as usize;
    if y < 26 || y + 255 > 1080 {
        return Ok(());
    }
    let read = |area| read(rgb, 1920, area);
    let saturation_sum: u32 = (y + 178..y + 225)
        .flat_map(|line| (1476..1523).map(move |x| saturation(pixel(rgb, x, line))))
        .sum();
    match saturation_sum / (47 * 47) {
        0..=70 => {
            row.panel = Some("owned".into());
            row.skills = [1241, 1308, 1376].map(|x| {
                digits(rgb, 1920, Rect(x, y + 196, 42, 36)).filter(|n| (1..=10).contains(n))
            });
        }
        90.. => row.panel = Some("append".into()),
        _ => {}
    }
    if catalog.read_details || !catalog.candidates.is_empty() || catalog.name.is_some() {
        let (text, score) = read(Rect(157, y - 14, 153, 45))?;
        if score >= 0.90 {
            row.level = level(&text);
        }
        if let Some(p) = panel(rgb, y)
            && p + 116 <= 1080
        {
            let x = if row.grand == Some(true) { 709 } else { 541 };
            let name = read(strip(game, x, p + 10, 1180 - x, 52))?;
            let np = read(strip(game, x, p + 62, 1228 - x, 54))?;
            if np.1 >= 0.90
                && let Some((title, n)) = np_value(&np.0)
            {
                row.np_level = Some(n);
                if name.1 >= 0.90 {
                    identify(catalog, &name.0, title, row);
                }
            }
        }
        row.player_alias = player(rgb, catalog, y)?;
    }
    if catalog.read_details || row.grand == Some(true) {
        let (score, confidence) = read(Rect(1534, y + 193, 73, 30))?;
        if confidence >= 0.90 {
            if let Some((class, grand)) = score.split_once('/')
                && row.grand == Some(true)
            {
                row.class_score = class
                    .trim_start_matches('+')
                    .parse()
                    .ok()
                    .filter(|&n| n <= 62);
                row.grand_score = grand
                    .trim_start_matches('+')
                    .parse()
                    .ok()
                    .filter(|&n| n <= 16);
            } else if row.grand == Some(false) {
                row.class_score = score
                    .trim_start_matches('+')
                    .parse()
                    .ok()
                    .filter(|&n| n <= 62);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_unbounded_levels_and_conflicting_identities() {
        assert_eq!(level("120/100"), None);
        assert_eq!(level("121/121"), None);
        assert_eq!(np_value("宝具Lv.2A"), Some(("宝具", 2)));
        assert_eq!(np_value("宝具Lv.21"), None);
        let mut row = Row::default();
        let catalog = Catalog {
            candidates: [
                ("Ａ".to_owned(), vec!["術".to_owned()]),
                ("A".to_owned(), vec!["術".to_owned()]),
            ]
            .into(),
            ..Default::default()
        };
        identify(&catalog, "A", "術", &mut row);
        assert_eq!(row.name, None);
    }
}
