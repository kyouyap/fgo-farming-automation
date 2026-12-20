//! Bind an FGA crop to a single complete row before registering fresh native pixels.
use super::{
    CropKind, MIN_SIMILARITY, MatchStatus, SavedRow, SavedRows, encode_png, match_crop,
    read_library, read_variant, tagged_png,
};
use crate::config::{GameServer, MirrorCanvas};
use crate::native_vision::{Pixels, Rect, Template, rows};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufReader, ErrorKind, Seek, Write},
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
    fn footprints(self) -> &'static [[usize; 2]] {
        match self {
            // The legacy import assumes a script-space crop. FGA crops
            // these same pixel dimensions from a pattern already at 720p.
            Self::Servant => &[[125, 44], [250, 88]],
            Self::Friend => &[[400, 110]],
        }
    }

    fn validate_dimensions(self, [w, h]: [usize; 2]) -> Result<()> {
        let [base_w, base_h] = self.footprints()[0];
        ensure!(
            (base_w / 2..=base_w * 4).contains(&w) && (base_h / 2..=base_h * 4).contains(&h),
            "FGA画像の寸法は基準の0.5〜4倍が必要です"
        );
        // Width and height must admit one uniform scale within half a pixel
        // of integer rounding on either axis.
        ensure!(
            (w * base_h).abs_diff(h * base_w) * 2 <= base_w + base_h,
            "FGA画像の縦横比が対象の寸法と一致しません"
        );
        Ok(())
    }

    fn read_crop(self, path: &Path) -> Result<Pixels> {
        let mut file = BufReader::new(File::open(path)?);
        {
            let mut decoder = png::Decoder::new(&mut file);
            let info = decoder.read_header_info()?;
            self.validate_dimensions([info.width as usize, info.height as usize])?;
        }
        file.rewind()?;
        let crop = Pixels::read(file)?;
        self.validate_dimensions([crop.width, crop.height])?;
        Ok(crop)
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

    fn native(self, row: &SavedRow) -> (CropKind, [usize; 4]) {
        match self {
            Self::Servant => (CropKind::Portrait, row.crops.portrait),
            Self::Friend => (CropKind::Player, row.crops.player),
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
    let group = registration_name(import.group)?;
    let original = import.kind.read_crop(import.fga_crop)?;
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

    let (kind, area) = import.kind.native(&saved.rows[row]);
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

    let library = library_directory(root, import.server)?;
    let lock = File::open(&library)?;
    lock.lock().context("別の画像登録が進行中です")?;

    // Check existing groups using exactly the run-time recognition rule.
    let library_matches = read_library(&library, import.server)?.0;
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
    let group_dir = group_directory(&library, &group)?;
    ensure_directory(&group_dir)?;

    // Name by the untagged encoding, as before the tags, so a re-import of a
    // crop saved by an earlier version still collides with it.
    let digest = Sha256::digest(&bytes);
    let path = group_dir.join(format!("{}fga-{digest:x}.png", kind.prefix()));
    let size = [crop.width as u32, crop.height as u32];
    let tagged = tagged_png(
        size,
        png::ColorType::Grayscale,
        crop.bytes(),
        kind,
        import.server,
    )?;
    let mut tmp = tempfile::NamedTempFile::new_in(group_dir)?;
    tmp.write_all(&tagged)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(&path)
        .context("登録画像を保存できません")?;
    Ok(path)
}

/// Normalize a registration name to NFC and reject names that are not one
/// plain directory entry.
pub(super) fn registration_name(group: &str) -> Result<String> {
    let group: String = group.nfc().collect();
    ensure!(
        !group.trim().is_empty()
            && group.trim() == group
            && !group.starts_with('.')
            && !group.contains(['/', '\\', ':'])
            && !group.chars().any(char::is_control),
        "登録名が不正です"
    );
    Ok(group)
}

/// Create the server's library and each parent under `root` without
/// following links.
pub(super) fn library_directory(root: &Path, server: GameServer) -> Result<PathBuf> {
    let profile = server.registration(root);
    ensure_directory(root)?;
    if server != GameServer::Jp {
        ensure_directory(&root.join("servers"))?;
        ensure_directory(&profile)?;
    }
    let library = profile.join("support-library");
    ensure_directory(&library)?;
    Ok(library)
}

/// The existing directory whose name is `group` in NFC, or the path to create.
pub(super) fn group_directory(library: &Path, group: &str) -> Result<PathBuf> {
    let mut found = None;
    for entry in fs::read_dir(library)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.nfc().eq(group.chars()))
        {
            ensure!(found.is_none(), "同じ登録名のディレクトリが複数あります");
            found = Some(entry.path());
        }
    }
    Ok(found.unwrap_or_else(|| library.join(group)))
}

pub(super) fn ensure_directory(path: &Path) -> Result<()> {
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
    // Below half the script resolution the short servant crop loses too
    // much detail to prove identity against a corresponding row.
    ensure!(
        sx >= 0.5 && sy >= 0.5,
        "照合画像はゲーム領域が1280×720以上必要です"
    );
    let mut matches = Vec::new();
    let margin = (2. * sx.max(sy)).ceil().max(1.) as usize;
    for &[script_w, script_h] in kind.footprints() {
        let w = (script_w as f64 * sx).round() as usize;
        let h = (script_h as f64 * sy).round() as usize;
        // Compare at the common resolution. Upsampling a lower-resolution
        // crop cannot recover detail from the original FGA capture.
        let resolution = [w.min(original.width), h.min(original.height)];
        let sample = original.resize_area(resolution[0], resolution[1]);
        let template = Template::new(&sample).context("FGA画像に十分な特徴がありません")?;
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
            let proof = if resolution == [w, h] {
                template.locate(frame, area, MIN_SIMILARITY).map(|hit| {
                    let [x, y] = hit.point;
                    Rect(x - w / 2, y - h / 2, w, h)
                })
            } else {
                locate_resized(frame, area, [w, h], resolution, &template)
            };
            if let Some(proof) = proof {
                matches.push((index, proof));
            }
        }
    }
    match matches.as_slice() {
        [(index, proof)] if *index == expected => Ok(*proof),
        _ => anyhow::bail!("FGA画像が指定した行にだけ一致することを確認できません"),
    }
}

fn locate_resized(
    frame: &Pixels,
    area: Rect,
    [w, h]: [usize; 2],
    [width, height]: [usize; 2],
    template: &Template,
) -> Option<Rect> {
    let mut best = None;
    for y in area.1..=area.1 + area.3 - h {
        for x in area.0..=area.0 + area.2 - w {
            let rect = Rect(x, y, w, h);
            let source = frame.patch(rect)?.resize_area(width, height);
            if let Some(hit) = template.locate(&source, Rect(0, 0, width, height), MIN_SIMILARITY)
                && best.is_none_or(|(_, score)| hit.score > score)
            {
                best = Some((rect, hit.score));
            }
        }
    }
    best.map(|(rect, _)| rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_fga_import_uses_the_same_native_crop_from_a_saved_jp_screen() -> Result<()> {
        let source = Path::new(
            ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support/jp_score_grand_14_16_62_16.png",
        );
        let anchor = GameServer::Jp.support_anchor();
        let saved = SavedRows::read(source, &anchor, None)?;
        let row_number = 2;
        let row = saved
            .rows
            .get(row_number - 1)
            .context("保存画像に完全な行がありません")?;
        assert!(row.grand);
        let [left, top, width, height] =
            saved.source_rect([0, 0, saved.image.width, saved.image.height]);
        assert_eq!([width, height], [2560, 1440]);
        let frame = Pixels::read(File::open(source)?)?;
        let button_x = left + (row.button[0] * width as f64).round() as usize;
        let button_y = top + (row.button[1] * height as f64).round() as usize;

        for (kind, region, sizes, dimension, key) in [
            (
                FgaKind::Servant,
                Rect(button_x - 2072, button_y + 66, 250, 88),
                [[125, 44], [375, 132]],
                [85, 68],
                "portrait",
            ),
            (
                FgaKind::Friend,
                Rect(button_x - 1410, button_y - 29, 400, 110),
                [[200, 55], [600, 165]],
                [180, 21],
                "player",
            ),
        ] {
            let mut registered = Vec::new();
            let reference = frame.patch(region).context("FGA切り抜き範囲")?;
            for [width, height] in sizes {
                let temp = tempfile::tempdir()?;
                let fga_crop = temp.path().join("fga.png");
                fs::write(
                    &fga_crop,
                    encode_png(&reference.resize_area(width, height))?,
                )?;
                let path = import_fga(
                    FgaImport {
                        source,
                        fga_crop: &fga_crop,
                        kind,
                        row: row_number,
                        group: "fixture",
                        anchor: &anchor,
                        server: GameServer::Jp,
                        canvas: None,
                    },
                    &temp.path().join(".local"),
                )
                .with_context(|| format!("FGA fixture {width}×{height}"))?;
                let saved = Pixels::read(File::open(&path)?)?;
                assert_eq!([saved.width, saved.height], dimension);
                let bytes = fs::read(path)?;
                let reader = png::Decoder::new(std::io::Cursor::new(&bytes)).read_info()?;
                let tags: Vec<_> = reader
                    .info()
                    .uncompressed_latin1_text
                    .iter()
                    .map(|chunk| (chunk.keyword.as_str(), chunk.text.as_str()))
                    .collect();
                assert_eq!(
                    tags,
                    [
                        ("fgo-support-server", "jp"),
                        ("fgo-support-kind", key),
                        ("fgo-support-format", "1"),
                    ]
                );
                registered.push(bytes);
            }
            assert_eq!(registered[0], registered[1]);
        }
        Ok(())
    }
}
