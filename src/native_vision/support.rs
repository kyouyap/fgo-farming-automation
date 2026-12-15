mod import;
pub use import::{FgaImport, FgaKind, import_fga};

use super::{Pixels, Rect, Template, live, rows};
use crate::config::MirrorCanvas;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    path::Path,
};
use unicode_normalization::UnicodeNormalization;

#[derive(Serialize)]
pub struct Candidate {
    pub portrait: [usize; 4],
    pub player: [usize; 4],
    pub grand_ce: [[usize; 4]; 3],
    pub normal_ce: [usize; 4],
}

/// Return candidate rectangles in source pixels. Only the user selects what to keep.
pub fn candidates(source: &Path, anchor: &Path) -> Result<Vec<Candidate>> {
    candidates_in(source, anchor, None)
}
pub fn candidates_in(
    source: &Path,
    anchor: &Path,
    canvas: Option<MirrorCanvas>,
) -> Result<Vec<Candidate>> {
    let saved = SavedRows::read(source, anchor, canvas)?;
    Ok(saved
        .rows
        .iter()
        .map(|row| &row.crops)
        .map(|row| Candidate {
            portrait: saved.source_rect(row.portrait),
            player: saved.source_rect(row.player),
            grand_ce: row.grand_ce.map(|rect| saved.source_rect(rect)),
            normal_ce: saved.source_rect(row.normal_ce),
        })
        .collect())
}

struct SavedRow {
    crops: Candidate,
    // Relative to the game viewport at any capture resolution.
    button: [f64; 2],
    grand: bool,
}

struct SavedRows {
    image: Pixels,
    rows: Vec<SavedRow>,
    source: Rect,
    mirrored: bool,
}

fn canvas_frame(raw: Pixels, canvas: Option<MirrorCanvas>) -> Result<(Rect, Pixels)> {
    if let Some(canvas) = canvas {
        let [x, y, w, h] = canvas
            .resolve([raw.width as u32, raw.height as u32])?
            .map(|n| n as usize);
        let area = Rect(x, y, w, h);
        Ok((area, raw.patch(area).context("ゲーム領域不明")?))
    } else {
        Ok((Rect(0, 0, raw.width, raw.height), raw))
    }
}

impl SavedRows {
    fn read(source: &Path, anchor: &Path, canvas: Option<MirrorCanvas>) -> Result<Self> {
        Self::from_pixels(Pixels::read(File::open(source)?)?, anchor, canvas)
    }

    fn from_pixels(raw: Pixels, anchor: &Path, canvas: Option<MirrorCanvas>) -> Result<Self> {
        let (source_area, frame) = canvas_frame(raw, canvas)?;
        let mirrored = live::mirrored_dimensions(frame.width, frame.height);
        let (viewport, rows, source) = if mirrored {
            let source = source_area;
            let frame = live::mirror_size(frame);
            let viewport = frame.patch(live::SUPPORT_VIEW).context("ゲーム領域不明")?;
            let rows = mirror_rows(&frame, anchor)?;
            (viewport, rows, source)
        } else {
            let source = live::normal_view(&frame).context("未対応の画面サイズ")?;
            let viewport = frame.patch(source).context("ゲーム領域不明")?;
            let game = viewport.resize_cubic(rows::SIZE[0], rows::SIZE[1]);
            let mark = rows::grand_template()?;
            let rows = rows::button_anchors(&viewport, anchor)?
                .into_iter()
                .filter_map(|[x, y]| {
                    let (button_y, top, _) = rows::complete_row(y, viewport.height)?;
                    let grand = rows::grand_row(&game, &mark, top);
                    Some(SavedRow {
                        crops: candidate(y * live::SUPPORT_VIEW.3 / viewport.height, false, grand),
                        button: [x as f64 / viewport.width as f64, button_y],
                        grand,
                    })
                })
                .collect();
            let Rect(x, y, width, height) = source;
            (
                viewport,
                rows,
                Rect(source_area.0 + x, source_area.1 + y, width, height),
            )
        };
        Ok(Self {
            image: registration_frame(viewport),
            rows,
            source,
            mirrored,
        })
    }

    fn source_rect(&self, [x, y, width, height]: [usize; 4]) -> [usize; 4] {
        let (x, y, w, h) = if self.mirrored {
            (x + live::SUPPORT_VIEW.0, y + live::SUPPORT_VIEW.1, 868, 440)
        } else {
            (x, y, self.image.width, self.image.height)
        };
        let Rect(left, top, source_width, source_height) = self.source;
        let sx = |value| (value * source_width + w / 2) / w;
        let sy = |value| (value * source_height + h / 2) / h;
        [
            left + sx(x),
            top + sy(y),
            sx(x + width) - sx(x),
            sy(y + height) - sy(y),
        ]
    }

    fn needs_normalized_crop(&self) -> bool {
        !self.mirrored || !matches!((self.source.2, self.source.3), (868, 440) | (1736, 880))
    }
}

pub(super) fn registration_frame(viewport: Pixels) -> Pixels {
    let Rect(_, _, width, height) = live::SUPPORT_VIEW;
    match (viewport.width, viewport.height) {
        size if size == (width, height) => viewport,
        size if size == (2 * width, 2 * height) => viewport.half_size(),
        _ => viewport.resize_area(width, height),
    }
}

pub(super) fn confirm_button(anchor: &Path) -> Result<Pixels> {
    let icon = Pixels::read(File::open(anchor)?)?;
    ensure!(
        matches!((icon.width, icon.height), (179, 88) | (173, 85)),
        "サポート確認ボタンの寸法が異なります"
    );
    Ok(icon)
}

const MIRROR_VISIBLE_TOPS: std::ops::RangeInclusive<usize> = 111..=298;

fn mirror_rows(frame: &Pixels, anchor: &Path) -> Result<Vec<SavedRow>> {
    let icon = confirm_button(anchor)?;
    let width = (icon.width * 697 + 1280) / 2560;
    let height = (icon.height * 392 + 720) / 1440;
    let button =
        Template::new(&icon.resize_area(width, height)).context("確認ボタンの画像が不正です")?;
    let mut rows = vec![];
    // Overlapping strips include buttons crossing a strip boundary.
    let mut previous = 0;
    for y in (125..=385).step_by(24) {
        let Some(hit) = button.locate(frame, Rect(680, y, 78, 48), 0.80) else {
            continue;
        };
        let top = hit.point[1] - height / 2 - live::SUPPORT_VIEW.1;
        if !MIRROR_VISIBLE_TOPS.contains(&top) || top < previous + 70 {
            continue;
        }
        previous = top;
        let x = hit.point[0] - width / 2 - live::SUPPORT_VIEW.0;
        rows.push(SavedRow {
            crops: candidate(top, true, false),
            button: [
                x as f64 / live::SUPPORT_VIEW.2 as f64,
                top as f64 / live::SUPPORT_VIEW.3 as f64,
            ],
            grand: false,
        });
    }
    Ok(rows)
}
fn candidate(top: usize, mirrored: bool, grand: bool) -> Candidate {
    let rect = |kind: CropKind, x, y| {
        let (width, height) = kind.size();
        [x, y, width, height]
    };
    let (portrait_y, player_x, player_y, ce_x, ce_y) = if mirrored {
        (top + 8, 208, top - 7, 22, top + 63)
    } else if grand {
        (top + 8, 208, top, 22, top + 63)
    } else {
        (top - 6, 130, top, 24, top + 58)
    };
    Candidate {
        portrait: rect(CropKind::Portrait, 26, portrait_y),
        player: rect(CropKind::Player, player_x, player_y),
        grand_ce: [
            (CropKind::GrandCe1, 8),
            (CropKind::GrandCe2, 33),
            (CropKind::GrandCe3, 58),
        ]
        .map(|(kind, dy)| rect(kind, 120, top + dy)),
        normal_ce: rect(CropKind::NormalCe, ce_x, ce_y),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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

#[derive(Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum MatchStatus {
    Unmatched,
    Matched { group: String },
    Ambiguous,
}

#[derive(Serialize, PartialEq, Eq)]
pub struct CropMatch {
    pub kind: CropKind,
    pub rect: [usize; 4],
    #[serde(flatten)]
    pub result: MatchStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub png: Option<String>,
}

type Library = BTreeMap<CropKind, BTreeMap<String, Vec<Template>>>;

const ALIGNMENT_MARGIN: usize = 2;
const MIN_SIMILARITY: f64 = 0.98;

pub fn match_library(
    source: &Path,
    anchor: &Path,
    library_root: &Path,
    include_crops: bool,
    canvas: Option<MirrorCanvas>,
    similarity: crate::config::Similarity,
) -> Result<Vec<Vec<CropMatch>>> {
    let (library, _) = read_library(library_root)?;
    matched_rows(source, anchor, &library, include_crops, canvas, similarity)
}

/// Preview a workspace even before its first registration. Reading candidates
/// must not create a library or fall back to another server's images.
pub fn preview_library(
    png: &[u8],
    root: &Path,
    quest: Option<&crate::config::Quest>,
) -> Result<Vec<Vec<CropMatch>>> {
    let server = quest.map(|q| q.server).unwrap_or_default();
    let anchor = if let Some(q) = quest.filter(|_| server.local_language()) {
        server.localized(
            &crate::catalog::registration_templates(q, root)?,
            "screen_support/button_support_form_confirm.png",
        )
    } else {
        server.support_anchor()
    };
    let library = preview_templates(root, server)?;
    let saved = SavedRows::from_pixels(
        Pixels::read(std::io::Cursor::new(png))?,
        &anchor,
        quest.and_then(|q| q.mirror_canvas),
    )?;
    match_rows(
        &saved,
        &library,
        saved.needs_normalized_crop(),
        quest.map(|q| q.similarity).unwrap_or_default(),
    )
}

fn preview_templates(root: &Path, server: crate::config::GameServer) -> Result<Library> {
    let folder = server.registration(root).join("support-library");
    if folder.try_exists()? {
        Ok(read_library(&folder)?.0)
    } else {
        Ok(Library::new())
    }
}

pub(super) fn preview_frame(
    png: &[u8],
    root: &Path,
    catalog: &crate::catalog::Catalog,
) -> Result<Vec<Vec<CropMatch>>> {
    let library = preview_templates(root, catalog.server)?;
    let saved = SavedRows::from_pixels(
        Pixels::read(std::io::Cursor::new(png))?,
        &catalog.server.localized(
            &catalog.templates,
            "screen_support/button_support_form_confirm.png",
        ),
        catalog.mirror_canvas,
    )?;
    ensure!(!saved.rows.is_empty(), "全体が写ったサポート行がありません");
    match_rows(&saved, &library, true, catalog.similarity)
}

fn matched_rows(
    source: &Path,
    anchor: &Path,
    library: &Library,
    include_crops: bool,
    canvas: Option<MirrorCanvas>,
    similarity: crate::config::Similarity,
) -> Result<Vec<Vec<CropMatch>>> {
    let saved = SavedRows::read(source, anchor, canvas)?;
    match_rows(
        &saved,
        library,
        include_crops && saved.needs_normalized_crop(),
        similarity,
    )
}

fn match_rows(
    saved: &SavedRows,
    library: &Library,
    include_crops: bool,
    similarity: crate::config::Similarity,
) -> Result<Vec<Vec<CropMatch>>> {
    saved
        .rows
        .iter()
        .map(|row| {
            row.crops
                .regions()
                .into_iter()
                .map(|(kind, rect)| {
                    let [x, y, width, height] = rect;
                    let area = Rect(x, y, width, height);
                    Ok(CropMatch {
                        kind,
                        rect: saved.source_rect(rect),
                        result: match_crop(
                            &saved.image,
                            area,
                            library.get(&kind),
                            similarity.minimum(MIN_SIMILARITY),
                        ),
                        png: include_crops
                            .then(|| encode_crop(&saved.image, area))
                            .transpose()?,
                    })
                })
                .collect()
        })
        .collect()
}

fn encode_crop(frame: &Pixels, area: Rect) -> Result<String> {
    let crop = frame.patch(area).context("登録画像の範囲が不正です")?;
    Ok(STANDARD.encode(encode_png(&crop)?))
}

fn encode_png(crop: &Pixels) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, crop.width as u32, crop.height as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.write_header()?.write_image_data(crop.bytes())?;
    Ok(bytes)
}

impl Candidate {
    fn regions(&self) -> [(CropKind, [usize; 4]); 6] {
        [
            (CropKind::Portrait, self.portrait),
            (CropKind::Player, self.player),
            (CropKind::NormalCe, self.normal_ce),
            (CropKind::GrandCe1, self.grand_ce[0]),
            (CropKind::GrandCe2, self.grand_ce[1]),
            (CropKind::GrandCe3, self.grand_ce[2]),
        ]
    }
}

pub struct Registration {
    library: Library,
    required: BTreeMap<CropKind, String>,
    servants: BTreeSet<String>,
    friend_names: BTreeSet<String>,
}

#[derive(Default)]
pub(super) struct RegisteredMatches {
    pub images: Option<bool>,
    pub servant: Option<bool>,
    pub friend_name: Option<bool>,
}

impl std::fmt::Debug for Registration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registration")
            .field("kinds", &self.required.len())
            .field("servant_count", &self.servants.len())
            .field("friend_name_count", &self.friend_names.len())
            .finish()
    }
}
impl Registration {
    pub(crate) fn load(
        root: &Path,
        groups: &BTreeMap<CropKind, String>,
        servants: &[String],
        friend_names: &[String],
        hash: &mut Sha256,
    ) -> Result<Self> {
        let (library, digest) = read_library(&root.join("support-library"))?;
        let registered = |kind, group: &str| -> Result<String> {
            let name: String = group.nfc().collect();
            ensure!(
                library.get(&kind).is_some_and(|g| g.contains_key(&name)),
                "未登録のサポート画像 {kind:?}"
            );
            Ok(name)
        };
        let required = groups
            .iter()
            .map(|(&kind, group)| Ok((kind, registered(kind, group)?)))
            .collect::<Result<_>>()?;
        let read_alternatives = |kind, groups: &[String]| -> Result<BTreeSet<String>> {
            let names = groups
                .iter()
                .map(|group| registered(kind, group))
                .collect::<Result<BTreeSet<_>>>()?;
            ensure!(
                names.len() == groups.len(),
                "サポートの画像候補が重複しています"
            );
            Ok(names)
        };
        let servants = read_alternatives(CropKind::Portrait, servants)?;
        let friend_names = read_alternatives(CropKind::Player, friend_names)?;
        hash.update(digest);
        Ok(Self {
            library,
            required,
            servants,
            friend_names,
        })
    }

    pub(super) fn read(
        &self,
        frame: &Pixels,
        top: usize,
        mirrored: bool,
        grand: bool,
        similarity: crate::config::Similarity,
    ) -> RegisteredMatches {
        let bounds = (!mirrored || MIRROR_VISIBLE_TOPS.contains(&top))
            .then(|| candidate(top, mirrored, grand).regions());
        let matching_group = |kind| -> Option<String> {
            match kind {
                CropKind::NormalCe if grand => return None,
                CropKind::GrandCe1 | CropKind::GrandCe2 | CropKind::GrandCe3 if !grand => {
                    return None;
                }
                _ => {}
            }
            let (_, [x, y, w, h]) = bounds?.into_iter().find(|(crop, _)| *crop == kind)?;
            match match_crop(
                frame,
                Rect(x, y, w, h),
                self.library.get(&kind),
                similarity.minimum(MIN_SIMILARITY),
            ) {
                MatchStatus::Matched { group } => Some(group),
                MatchStatus::Unmatched | MatchStatus::Ambiguous => None,
            }
        };
        RegisteredMatches {
            images: (!self.required.is_empty()).then(|| {
                self.required
                    .iter()
                    .all(|(&kind, name)| matching_group(kind).as_ref() == Some(name))
            }),
            servant: (!self.servants.is_empty()).then(|| {
                matching_group(CropKind::Portrait).is_some_and(|name| self.servants.contains(&name))
            }),
            friend_name: (!self.friend_names.is_empty()).then(|| {
                matching_group(CropKind::Player)
                    .is_some_and(|name| self.friend_names.contains(&name))
            }),
        }
    }
}

fn read_library(root: &Path) -> Result<(Library, [u8; 32])> {
    let mut hashes = BTreeMap::new();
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
        let group: String = group.nfc().collect();
        for file in fs::read_dir(entry.path())? {
            let file = file?;
            let Some(kind) = file.file_name().to_str().and_then(CropKind::from_filename) else {
                continue;
            };
            if !file.file_type()?.is_file() {
                continue;
            }
            let path = file.path();
            let bytes = fs::read(&path)?;
            hashes.insert(path.clone(), Sha256::digest(&bytes));
            let image = read_variant(bytes, kind)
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
    let mut hash = Sha256::new();
    for (path, digest) in hashes {
        hash.update(Sha256::digest(
            path.strip_prefix(root)?.as_os_str().as_encoded_bytes(),
        ));
        hash.update(digest);
    }
    Ok((library, hash.finalize().into()))
}

fn read_variant(bytes: Vec<u8>, kind: CropKind) -> Result<Pixels> {
    let image = Pixels::read(std::io::Cursor::new(bytes))?;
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
    minimum: f64,
) -> MatchStatus {
    let mut groups = variants
        .into_iter()
        .flatten()
        .filter_map(|(group, images)| {
            let mut scores = images
                .iter()
                .filter_map(|image| image.locate(frame, area, MIN_SIMILARITY))
                .map(|hit| hit.score);
            let first = scores.next()?;
            Some((
                group,
                first >= minimum || scores.any(|score| score >= minimum),
            ))
        });
    match (groups.next(), groups.next()) {
        (Some(_), Some(_)) => MatchStatus::Ambiguous,
        (Some((group, true)), None) => MatchStatus::Matched {
            group: group.clone(),
        },
        _ => MatchStatus::Unmatched,
    }
}

/// Register only the requested diamond from a confirmed support page.
/// The source is decoded from the same bytes as the recognizer inspected.
pub fn save_tab(source: &Path, yaml: &Path, selected: bool) -> Result<std::path::PathBuf> {
    use crate::vision::{Frame, Vision};
    let quest = crate::config::parse(&fs::read_to_string(yaml)?)?;
    let mut catalog = crate::catalog::resolve(&quest, Path::new(".local"))?;
    let tab = catalog
        .class_tab
        .take()
        .context("support.class_tab を指定してください")?;
    let frame = Frame {
        id: 1,
        png: fs::read(source)?,
        ..Default::default()
    };
    let observed = Vision::open()?.observe(&frame, &catalog)?;
    ensure!(observed.screen == "support", "サポート画面を確認できません");
    let raw = Pixels::read(std::io::Cursor::new(frame.png))?;
    let (frame, area) = if catalog.mirrored {
        let (_, raw) = canvas_frame(raw, catalog.mirror_canvas)?;
        (super::live::mirror_size(raw), super::live::SUPPORT_VIEW)
    } else {
        let [x, y, w, h] = observed.geometry.rect.map(|p| p as usize);
        (raw, Rect(x, y, w, h))
    };
    let [x, y] = tab.center();
    let icon = frame
        .patch(area)
        .context("ゲーム領域不明")?
        .resize_cubic(1920, 1080)
        .patch(Rect(x - 48, y - 48, 96, 96))
        .context("タブ位置不明")?;
    ensure!(Template::new(&icon).is_some(), "クラス画像が空です");
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 96, 96);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.write_header()?.write_image_data(icon.bytes())?;
    let path = catalog
        .templates
        .join(format!("{}.png", tab.mark(selected)));
    let folder = catalog.templates.join("class-tabs");
    fs::create_dir_all(&folder)?;
    let mut file = tempfile::NamedTempFile::new_in(&folder)?;
    std::io::Write::write_all(&mut file, &bytes)?;
    file.persist_noclobber(&path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn image(w: usize, h: usize, data: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, w as u32, h as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(data)
            .unwrap();
        bytes
    }

    #[test]
    fn preferred_crops_read_each_row_and_reject_shared_image_groups() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let library = root.join("support-library");
        let (width, height) = (697, 392);
        let mut screen = vec![90; width * height];
        for (group, filename, rect, salt) in [
            ("portrait_a", "portrait-a.png", [26, 121, 85, 68], 1u32),
            ("portrait_b", "portrait-a.png", [26, 235, 85, 68], 2),
            ("player_a", "player-a.png", [208, 106, 180, 21], 3),
            ("player_b", "player-a.png", [208, 220, 180, 21], 4),
        ] {
            let [x, y, w, h] = rect;
            let data: Vec<_> = (0..w * h)
                .scan(salt, |state, _| {
                    *state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                    Some((*state >> 24) as u8)
                })
                .collect();
            for (r, line) in data.chunks_exact(w).enumerate() {
                let start = (y + r) * width + x;
                screen[start..start + w].copy_from_slice(line);
            }
            let dir = library.join(group);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(filename), image(w, h, &data)).unwrap();
        }
        let frame = Pixels::read(Cursor::new(image(width, height, &screen))).unwrap();
        let load = || {
            Registration::load(
                root,
                &BTreeMap::new(),
                &["portrait_a".into(), "portrait_b".into()],
                &["player_a".into()],
                &mut Sha256::new(),
            )
            .unwrap()
        };
        let proof = load();
        let first = proof.read(&frame, 113, true, false, Default::default());
        assert_eq!((first.servant, first.friend_name), (Some(true), Some(true)));
        let second = proof.read(&frame, 227, true, false, Default::default());
        assert_eq!(
            (second.servant, second.friend_name),
            (Some(true), Some(false))
        );
        let clipped = proof.read(&frame, 299, true, false, Default::default());
        assert_eq!(
            (clipped.servant, clipped.friend_name),
            (Some(false), Some(false))
        );

        fs::copy(
            library.join("player_a/player-a.png"),
            library.join("player_b/player-b.png"),
        )
        .unwrap();
        let conflict = load().read(&frame, 113, true, false, Default::default());
        assert_eq!(
            (conflict.servant, conflict.friend_name),
            (Some(true), Some(false))
        );
        assert_eq!(
            proof
                .read(&frame, 113, true, false, Default::default())
                .friend_name,
            Some(true)
        );
    }

    #[test]
    fn tighter_registered_crop_floor_never_resolves_a_baseline_ambiguity() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let library = root.join("support-library");
        let (width, height) = (697, 392);
        let mut screen = vec![90; width * height];
        let mut state = 7u32;
        let exact: Vec<_> = (0..180 * 21)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 24) as u8
            })
            .collect();
        for (row, pixels) in exact.chunks_exact(180).enumerate() {
            let start = (106 + row) * width + 208;
            screen[start..start + 180].copy_from_slice(pixels);
        }
        let mut weaker = exact.clone();
        weaker[15] ^= 127;
        fs::create_dir_all(library.join("weaker")).unwrap();
        fs::write(library.join("weaker/player-a.png"), image(180, 21, &weaker)).unwrap();
        let frame = Pixels::read(Cursor::new(image(width, height, &screen))).unwrap();
        let load = |name| {
            Registration::load(root, &BTreeMap::new(), &[], &[name], &mut Sha256::new()).unwrap()
        };
        let strict = crate::config::parse(
            "version: 1\nquest: q\nparty: p\nruns: 1\nsupport: {}\nturns: [{wave: 1, actions: []}]\nsimilarity: {minimum: 100}",
        ).unwrap().similarity;
        let proof = load("weaker".into());
        assert_eq!(
            proof
                .read(&frame, 113, true, false, Default::default())
                .friend_name,
            Some(true)
        );
        assert_eq!(
            proof.read(&frame, 113, true, false, strict).friend_name,
            Some(false)
        );
        fs::create_dir_all(library.join("exact")).unwrap();
        fs::write(library.join("exact/player-a.png"), image(180, 21, &exact)).unwrap();
        let proof = load("exact".into());
        assert_eq!(
            proof
                .read(&frame, 113, true, false, Default::default())
                .friend_name,
            Some(false)
        );
        assert_eq!(
            proof.read(&frame, 113, true, false, strict).friend_name,
            Some(false)
        );
    }
}
