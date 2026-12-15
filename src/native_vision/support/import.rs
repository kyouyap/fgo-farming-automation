//! Bind an FGA crop to a single complete row before registering fresh native pixels.
use super::{
    CropKind, MIN_SIMILARITY, MatchStatus, SavedRow, SavedRows, encode_png, match_crop,
    read_library, read_variant,
};
use crate::config::{GameServer, MirrorCanvas};
use crate::native_vision::{Pixels, Rect, Template, rows};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum FgaKind {
    Servant,
    Friend,
}

impl FgaKind {
    fn dimensions(self) -> [usize; 2] {
        match self {
            Self::Servant => [125, 44],
            Self::Friend => [400, 110],
        }
    }

    fn relative_origin(self, grand: bool) -> [isize; 2] {
        // SupportImageMaker.kt at 972ff4c, relative to the confirm button
        // in the 2560 × 1440 script area on the support selection screen.
        match self {
            Self::Servant => [-2072, 66],
            Self::Friend if grand => [-2072 + 662, 66 - 95],
            Self::Friend => [-2072 + 364, 66 - 95],
        }
    }

    fn native(self, row: &SavedRow) -> (CropKind, [usize; 4], &'static str) {
        match self {
            Self::Servant => (CropKind::Portrait, row.crops.portrait, "portrait"),
            Self::Friend => (CropKind::Player, row.crops.player, "player"),
        }
    }
}

pub struct FgaImport<'a> {
    pub source: &'a Path,
    pub fga_crop: &'a Path,
    pub kind: FgaKind,
    pub row: usize,
    pub group: &'a str,
    pub anchor: &'a Path,
    pub server: GameServer,
    pub canvas: Option<MirrorCanvas>,
}

pub fn import_fga(import: FgaImport<'_>, root: &Path) -> Result<PathBuf> {
    let group: String = import.group.nfc().collect();
    ensure!(
        !group.trim().is_empty()
            && group.trim() == group
            && !group.starts_with('.')
            && !group.contains(['/', '\\', ':'])
            && !group.chars().any(char::is_control),
        "登録名が不正です"
    );
    let original = Pixels::read(File::open(import.fga_crop)?)?;
    ensure!(
        [original.width, original.height] == import.kind.dimensions(),
        "FGA画像の寸法は未対応です"
    );
    let frame = Pixels::read(File::open(import.source)?)?;
    let sample = frame
        .patch(Rect(0, 0, frame.width, frame.height))
        .context("保存画像を確認できません")?;
    let mut saved = SavedRows::from_pixels(sample, import.anchor, import.canvas)?;
    let row = import.row.checked_sub(1).context("行番号は1からです")?;
    ensure!(row < saved.rows.len(), "指定した行全体を確認できません");
    if saved.mirrored && matches!(import.kind, FgaKind::Friend) {
        let game = saved.image.resize_cubic(rows::SIZE[0], rows::SIZE[1]);
        let mark = rows::grand_template()?;
        for row in &mut saved.rows {
            let top = (row.button[1] * rows::SIZE[1] as f64).round() as usize;
            row.grand = rows::grand_row(&game, &mark, top);
        }
    }
    let viewport = saved.source_rect([0, 0, saved.image.width, saved.image.height]);
    let proof = verify_source(&frame, viewport, &saved.rows, row, import.kind, &original)?;

    let (kind, area, prefix) = import.kind.native(&saved.rows[row]);
    let [left, top, w, h] = saved.source_rect(area);
    // Bind the proof to the identity crop used at run time. Some viewports
    // place the standard friend name outside the native registration crop.
    let column_overlap = (left + w)
        .min(proof.0 + proof.2)
        .saturating_sub(left.max(proof.0));
    let line_overlap = (top + h)
        .min(proof.1 + proof.3)
        .saturating_sub(top.max(proof.1));
    ensure!(
        column_overlap * 2 >= proof.2 && line_overlap * 2 >= proof.3,
        "照合位置と登録範囲が十分に重なりません"
    );
    let [x, y, width, height] = area;
    let bounds = Rect(x, y, width, height);
    let crop = saved.image.patch(bounds).context("登録範囲が画面外です")?;
    let bytes = encode_png(&crop)?;
    let variant = read_variant(bytes.clone(), kind)?;
    ensure!(
        Template::new(&variant)
            .and_then(|template| template.locate(&saved.image, bounds, MIN_SIMILARITY))
            .is_some(),
        "登録範囲に十分な画像の特徴がありません"
    );

    let profile = import.server.registration(root);
    let library = profile.join("support-library");
    ensure_directory(root)?;
    if import.server != GameServer::Jp {
        ensure_directory(&root.join("servers"))?;
        ensure_directory(&profile)?;
    }
    ensure_directory(&library)?;
    let lock = File::open(&library)?;
    lock.lock().context("別の画像登録が進行中です")?;

    // Check existing groups using exactly the run-time recognition rule.
    let library_matches = read_library(&library)?.0;
    match match_crop(
        &saved.image,
        bounds,
        library_matches.get(&kind),
        super::MIN_SIMILARITY,
    ) {
        MatchStatus::Unmatched => {}
        MatchStatus::Matched { group: existing } if existing == group => {}
        _ => anyhow::bail!("この行は別の登録名と一致するか、一意に確認できません"),
    }
    let mut group_dir = None;
    for entry in fs::read_dir(&library)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.nfc().eq(group.chars()))
        {
            ensure!(
                group_dir.is_none(),
                "同じ登録名のディレクトリが複数あります"
            );
            group_dir = Some(entry.path());
        }
    }
    let group_dir = group_dir.unwrap_or_else(|| library.join(group));
    ensure_directory(&group_dir)?;

    let digest = Sha256::digest(&bytes);
    let path = group_dir.join(format!("{prefix}-fga-{digest:x}.png"));
    let mut tmp = tempfile::NamedTempFile::new_in(group_dir)?;
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(&path)
        .context("登録画像を保存できません")?;
    Ok(path)
}

fn ensure_directory(path: &Path) -> Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            ensure!(
                fs::symlink_metadata(path)?.is_dir(),
                "登録先は実ディレクトリが必要です"
            );
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}

fn verify_source(
    frame: &Pixels,
    [left, top, width, height]: [usize; 4],
    rows: &[SavedRow],
    expected: usize,
    kind: FgaKind,
    original: &Pixels,
) -> Result<Rect> {
    let sx = width as f64 / 2560.;
    let sy = height as f64 / 1440.;
    let w = (original.width as f64 * sx).round() as usize;
    let h = (original.height as f64 * sy).round() as usize;
    // Below half the script resolution the short servant crop loses too
    // much detail to prove identity against a corresponding row.
    ensure!(
        sx >= 0.5 && sy >= 0.5,
        "照合画像はゲーム領域が1280×720以上必要です"
    );
    let sample = original.resize_area(w, h);
    let template = Template::new(&sample).context("FGA画像に十分な特徴がありません")?;
    let mut matches = Vec::new();
    let margin = (2. * sx.max(sy)).ceil().max(1.) as usize;
    for (index, row) in rows.iter().enumerate() {
        let [dx, dy] = kind.relative_origin(row.grand);
        let x = (row.button[0] * width as f64 + dx as f64 * sx).round() as isize;
        let y = (row.button[1] * height as f64 + dy as f64 * sy).round() as isize;
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            continue;
        };
        if x < margin || y < margin || x + w + margin > width || y + h + margin > height {
            continue;
        }
        let area = Rect(
            left + x - margin,
            top + y - margin,
            w + margin * 2,
            h + margin * 2,
        );
        if let Some(hit) = template.locate(frame, area, MIN_SIMILARITY) {
            let [x, y] = hit.point;
            matches.push((index, Rect(x - w / 2, y - h / 2, w, h)));
        }
    }
    match matches.as_slice() {
        [(index, proof)] if *index == expected => Ok(*proof),
        _ => anyhow::bail!("FGA画像が指定した行にだけ一致することを確認できません"),
    }
}
