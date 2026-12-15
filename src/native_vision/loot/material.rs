//! Offline suggestions only. No approval, counts, template installation or input.
use super::{COLUMNS, MATCH, Pixels, ROWS, Rect, Template, pins::PINS};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

fn file(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let input = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = input.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= limit,
        "画像が通常ファイルでないか大きすぎます"
    );
    let mut bytes = Vec::new();
    input.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == meta.len(),
        "画像の読み込み中に長さが変わりました"
    );
    Ok(bytes)
}

fn library(dir: &Path, source: &Pixels) -> Result<Vec<(&'static str, &'static str, Template)>> {
    let mut lib = Vec::new();
    for line in PINS.lines() {
        let mut parts = line.split_ascii_whitespace();
        let name = parts.next().context("material")?;
        let key = parts.next().context("key")?;
        let digest = parts.next().context("digest")?;
        let bytes = file(&dir.join(format!("mat_{key}.png")), 1024 * 1024)?;
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == digest,
            "手本の版が異なります"
        );
        let pixels = Pixels::read(Cursor::new(bytes))?;
        // Give the reference the same pixel density as the game-area PNG
        // before interpolating to the common search grid.
        let pixels = if source.width < 1280 {
            pixels
                .resize_area(
                    ((pixels.width * source.width + 640) / 1280).max(1),
                    ((pixels.height * source.height + 360) / 720).max(1),
                )
                .resize_area(pixels.width, pixels.height)
        } else {
            pixels
        };
        lib.push((name, key, Template::new(&pixels).context("invalid icon")?));
    }
    ensure!(lib.len() == 97, "素材辞書が不完全です");
    Ok(lib)
}

fn icon(patch: &Pixels) -> Result<String> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, patch.width as u32, patch.height as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(patch.bytes())?;
    }
    Ok(STANDARD.encode(bytes))
}

pub(crate) fn candidates(frame: &Path, drawable: &Path) -> Result<Value> {
    let png = file(frame, 64 * 1024 * 1024)?;
    let image = Pixels::read(Cursor::new(&png))?;
    ensure!(
        (image.width * 9).abs_diff(image.height * 16) <= 28
            && image.width >= 522
            && image.height >= 294,
        "戦利品の16:9のゲーム領域を522×294以上で指定してください"
    );
    let lib = library(drawable, &image)
        .context("FGA 972ff4c の drawable 内の素材画像を確認してください")?;
    let search = image.resize_area(1280, 720);
    // An exact 16:9 export uses the ordinary reader. A game-area crop
    // follows the calibrated mirror's 697 x 392 intermediate representation.
    let game = if image.width * 9 == image.height * 16 {
        image.resize_area(1920, 1080)
    } else {
        image.resize_area(697, 392).resize_area(1920, 1080)
    };
    let mut candidates = vec![];
    for (r, &y) in ROWS.iter().enumerate() {
        for (c, &x) in COLUMNS.iter().enumerate() {
            // FGA's material resources are calibrated at half of 2560x1440.
            let cell = Rect(x * 2 / 3, y * 2 / 3, 118, 116);
            let mut hits = lib.iter().filter_map(|(name, key, t)| {
                t.locate_best(&search, cell, 0.90)
                    .map(|m| (name, key, m.score))
            });
            let Some((material, key, score)) = hits.next() else {
                continue;
            };
            if score < 0.94 || hits.next().is_some() {
                continue;
            }
            // Extract from the supplied screenshot. Check the patch with the
            // same dimensions, strict threshold and uniqueness as live loot.
            let patch = game
                .patch(Rect(x + 32, y + 20, 112, 96))
                .context("素材の範囲外")?;
            let Some(t) = Template::new(&patch) else {
                continue;
            };
            if t.locate(&game, Rect(x, y, 177, 130), MATCH).is_none() {
                continue;
            }
            candidates.push(json!({"material":material,"key":key,"score":score,
                "row":r+1,"column":c+1,"icon_png":icon(&patch)?}));
        }
    }
    Ok(json!({"sha256":format!("{:x}",Sha256::digest(&png)),"candidates":candidates}))
}
