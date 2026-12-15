use super::{Pixels, Rect, Template};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::Path,
};

#[derive(Serialize)]
pub struct Candidate {
    pub portrait: [usize; 4],
    pub player: [usize; 4],
    pub grand_ce: [[usize; 4]; 3],
    pub normal_ce: [usize; 4],
}

/// Return candidate rectangles in source pixels. Only the user selects what to keep.
pub fn candidates(source: &Path, anchor: &Path) -> Result<Vec<Candidate>> {
    let (frame, scale) = read_frame(source)?;
    find_rows(&frame, scale, anchor)
}

fn read_frame(source: &Path) -> Result<(Pixels, usize)> {
    let frame = Pixels::read(File::open(source)?)?;
    match (frame.width, frame.height) {
        (868, 440) => Ok((frame, 1)),
        (1736, 880) => Ok((frame.half_size(), 2)),
        _ => anyhow::bail!("未対応の画面サイズ"),
    }
}

fn find_rows(frame: &Pixels, scale: usize, anchor: &Path) -> Result<Vec<Candidate>> {
    let icon = Pixels::read(File::open(anchor)?)?;
    ensure!(
        (icon.width, icon.height) == (179, 88),
        "サポート確認ボタンの寸法が異なります"
    );
    let button = Template::new(&icon.resize_area(49, 24)).context("確認ボタンの画像が不正です")?;
    let mut rows = vec![];
    // Overlapping strips include buttons crossing a strip boundary.
    let mut previous = 0;
    for y in (125..=385).step_by(24) {
        let Some(hit) = button.locate(frame, Rect(680, y, 78, 48), 0.80) else {
            continue;
        };
        let top = hit.point[1] - 12;
        if top < 150 || top + 94 > 431 || top < previous + 70 {
            continue;
        }
        previous = top;
        let rect = |kind: CropKind, x, y| {
            let (width, height) = kind.size();
            [x, y, width, height].map(|coord| coord * scale)
        };
        rows.push(Candidate {
            portrait: rect(CropKind::Portrait, 124, top + 8),
            player: rect(CropKind::Player, 306, top - 7),
            grand_ce: [
                (CropKind::GrandCe1, 8),
                (CropKind::GrandCe2, 33),
                (CropKind::GrandCe3, 58),
            ]
            .map(|(kind, dy)| rect(kind, 218, top + dy)),
            normal_ce: rect(CropKind::NormalCe, 120, top + 63),
        });
    }
    Ok(rows)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CropKind {
    Portrait,
    Player,
    NormalCe,
    GrandCe1,
    GrandCe2,
    GrandCe3,
}

impl CropKind {
    fn from_filename(filename: &str) -> Option<Self> {
        [
            ("portrait-", Self::Portrait),
            ("player-", Self::Player),
            ("ce-", Self::NormalCe),
            ("grand-1-", Self::GrandCe1),
            ("grand-2-", Self::GrandCe2),
            ("grand-3-", Self::GrandCe3),
        ]
        .into_iter()
        .find_map(|(prefix, kind)| {
            let variant = filename.strip_prefix(prefix)?.strip_suffix(".png")?;
            (!variant.is_empty()).then_some(kind)
        })
    }

    fn size(self) -> (usize, usize) {
        match self {
            Self::Portrait => (85, 68),
            Self::Player => (180, 21),
            Self::NormalCe => (101, 31),
            Self::GrandCe1 | Self::GrandCe2 | Self::GrandCe3 => (84, 24),
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum MatchStatus {
    Unmatched,
    Matched { group: String },
    Ambiguous,
}

#[derive(Serialize)]
pub struct CropMatch {
    pub kind: CropKind,
    pub rect: [usize; 4],
    #[serde(flatten)]
    pub result: MatchStatus,
}

type Library = BTreeMap<CropKind, BTreeMap<String, Vec<Template>>>;

const ALIGNMENT_MARGIN: usize = 2;
const MIN_SIMILARITY: f64 = 0.98;

pub fn match_library(
    source: &Path,
    anchor: &Path,
    library_root: &Path,
) -> Result<Vec<[CropMatch; 6]>> {
    let (frame, scale) = read_frame(source)?;
    let rows = find_rows(&frame, scale, anchor)?;
    let library = read_library(library_root)?;
    Ok(rows
        .into_iter()
        .map(|row| {
            [
                (CropKind::Portrait, row.portrait),
                (CropKind::Player, row.player),
                (CropKind::NormalCe, row.normal_ce),
                (CropKind::GrandCe1, row.grand_ce[0]),
                (CropKind::GrandCe2, row.grand_ce[1]),
                (CropKind::GrandCe3, row.grand_ce[2]),
            ]
            .map(|(kind, rect)| {
                let [x, y, width, height] = rect.map(|coord| coord / scale);
                let area = Rect(x, y, width, height);
                CropMatch {
                    kind,
                    rect,
                    result: match_crop(&frame, area, library.get(&kind)),
                }
            })
        })
        .collect())
}

fn read_library(root: &Path) -> Result<Library> {
    let mut library = Library::new();
    for entry in
        fs::read_dir(root).with_context(|| format!("登録画像の読み込み: {}", root.display()))?
    {
        let entry = entry?;
        let Some(group) = entry
            .file_name()
            .into_string()
            .ok()
            .filter(|name| !name.starts_with('.'))
        else {
            continue;
        };
        if !entry.file_type()?.is_dir() {
            continue;
        }
        for file in fs::read_dir(entry.path())? {
            let file = file?;
            let Some(kind) = file.file_name().to_str().and_then(CropKind::from_filename) else {
                continue;
            };
            if !file.file_type()?.is_file() {
                continue;
            }
            let path = file.path();
            let image = read_variant(&path, kind)
                .with_context(|| format!("登録画像の読み込み: {}", path.display()))?;
            if let Some(template) = Template::new(&image) {
                library
                    .entry(kind)
                    .or_default()
                    .entry(group.clone())
                    .or_default()
                    .push(template);
            }
        }
    }
    Ok(library)
}

fn read_variant(path: &Path, kind: CropKind) -> Result<Pixels> {
    let image = Pixels::read(File::open(path)?)?;
    let (width, height) = kind.size();
    let image = match (image.width, image.height) {
        size if size == (width, height) => image,
        size if size == (width * 2, height * 2) => image.half_size(),
        _ => anyhow::bail!("登録画像の寸法が異なります"),
    };
    let margin = ALIGNMENT_MARGIN;
    image
        .patch(Rect(
            margin,
            margin,
            width - 2 * margin,
            height - 2 * margin,
        ))
        .context("登録画像の範囲が不正です")
}

fn match_crop(
    frame: &Pixels,
    area: Rect,
    variants: Option<&BTreeMap<String, Vec<Template>>>,
) -> MatchStatus {
    let mut groups = variants
        .into_iter()
        .flatten()
        .filter_map(|(group, images)| {
            images
                .iter()
                .any(|image| image.locate(frame, area, MIN_SIMILARITY).is_some())
                .then_some(group)
        });
    match (groups.next(), groups.next()) {
        (Some(_), Some(_)) => MatchStatus::Ambiguous,
        (Some(group), None) => MatchStatus::Matched {
            group: group.clone(),
        },
        (None, _) => MatchStatus::Unmatched,
    }
}
