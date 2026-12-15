//! Normal 16:9 battle HUD. Detect HP bar tips before reading the target halo.
use super::{Pixels, Rect, Template, classic, combat, text};
use crate::{catalog::Catalog, vision::Observation};
use anyhow::{Context, Result};
use std::{fs::File, path::Path};

fn lit(rgb: &[u8], x: usize, y: usize) -> bool {
    let i = (y * 2560 + x) * 3;
    let (r, g, b) = (
        i32::from(rgb[i]),
        i32::from(rgb[i + 1]),
        i32::from(rgb[i + 2]),
    );
    let range = b - r;
    b >= 155
        && range * 255 >= 100 * b
        && g <= b
        && (5 * range..=26 * range).contains(&(30 * (g - r)))
}

fn highlight(rgb: &[u8], x: usize, y: usize, r: usize) -> Option<bool> {
    let range = (r as f64 * 0.16).round() as usize..(r as f64 * 0.55).round() as usize;
    let mut states = [false; 2];
    for (side, state) in states.iter_mut().enumerate() {
        let ratio = |offset: usize| {
            range
                .clone()
                .filter(|&d| {
                    let start = x - r + d + offset - 7;
                    let row = if side == 0 { y - d } else { y + d };
                    (start..start + 15).any(|col| lit(rgb, col, row))
                })
                .count() as f64
                / range.len() as f64
        };
        if ratio(23) > 0.65 {
            return None;
        }
        let outer = ratio(0);
        if outer > 0.15 && outer < 0.8 {
            return None;
        }
        *state = outer >= 0.8;
    }
    (states[0] == states[1]).then_some(states[0])
}

fn reference(file: &str, area: Rect) -> Result<Template> {
    let path = Path::new(".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/battle")
        .join(file);
    Pixels::read(File::open(path)?)?
        .patch(area)
        .and_then(|p| Template::new(&p))
        .context("missing HUD reference")
}

pub(super) fn observe(
    game: &Pixels,
    rgb: &[u8],
    cat: &Catalog,
    out: &mut Observation,
) -> Result<()> {
    if classic::probe(
        game,
        Some(cat),
        "shared/battle/battle_close_button.png",
        [0.918, 0.138, 0.074, 0.1],
        0.8,
    ) || classic::probe(
        game,
        Some(cat),
        "shared/battle/battle_close_button.png",
        [0.822, 0.161, 0.074, 0.1],
        0.8,
    ) || !classic::probe(
        game,
        Some(cat),
        "shared/battle/button_attack.png",
        [0.875, 0.875, 0.091, 0.093],
        0.75,
    ) {
        out.screen = "unknown".into();
        return Ok(());
    }
    let hud = game.resize_area(2560, 1440);
    let colors = Pixels::resize_rgb(
        rgb,
        game.width,
        Rect(0, 0, game.width, game.height),
        [2560, 1440],
    );
    let (wave, confidence) = text::read(&colors, 2560, Rect(1752, 18, 134, 62))?;
    if let Some((a, b)) = wave.split_once('/')
        && let (Ok(n), Ok(total)) = (a.parse::<u8>(), b.parse::<u8>())
        && n > 0
        && n <= total
        && confidence >= cat.similarity.stage_counter(0.95) as f32
    {
        out.wave = Some(n);
    }
    let mut detected = None;
    for area in [
        Rect(1745, 155, 201, 65),
        Rect(1752, 160, 195, 60),
        Rect(1670, 128, 259, 77),
        Rect(1700, 135, 200, 65),
    ] {
        let (value, confidence) = text::read(&colors, 2560, area)?;
        if confidence >= 0.90
            && let Some(digits) = value.strip_suffix("ターン")
            && let Ok(n) = digits.parse::<u32>()
            && (1..=999).contains(&n)
        {
            if let Some((first, first_confidence)) = detected {
                let minimum = cat.similarity.stage_counter(0.90) as f32;
                if first == n && first_confidence >= minimum && confidence >= minimum {
                    out.turn = Some(n);
                }
                break;
            }
            detected = Some((n, confidence));
        }
    }
    let normal = reference("scene/wave_1_of_3.png", Rect(445, 72, 23, 32))?;
    let small = reference(
        "actions/cn_attack_button_six_enemies.png",
        Rect(565, 54, 18, 26),
    )?;
    let mut layouts = vec![];
    for (radius, tip, n) in [(82, normal, 3), (66, small, 6)] {
        let mut enemies = vec![];
        let mut selected = vec![];
        for slot in 0..n {
            let (x, y, end) = if n == 3 {
                (90 + slot * 500, 87, 463 + slot * 500)
            } else if slot < 3 {
                (282 + slot * 400, 66, 580 + slot * 400)
            } else {
                (85 + (slot - 3) * 400, 264, 383 + (slot - 3) * 400)
            };
            if tip
                .locate_best(&hud, Rect(end - 25, y - 30, 53, 60), 0.78)
                .is_some()
            {
                enemies.push(slot as u8 + 1);
                if highlight(&colors, x, y, radius) == Some(true) {
                    selected.push(slot as u8 + 1);
                }
            }
        }
        if !enemies.is_empty() {
            layouts.push((enemies, selected));
        }
    }
    if let [(enemies, targets)] = layouts.as_slice() {
        out.enemies = enemies.clone();
        if let [target] = targets.as_slice() {
            out.enemy_target = Some(*target);
        }
    }
    let label = reference("scene/wave_1_of_3.png", Rect(2320, 577, 140, 105))?;
    if label
        .locate_best(&hud, Rect(2280, 557, 220, 144), 0.90)
        .is_some()
    {
        out.master_open = highlight(&colors, 2390, 624, 132);
    }
    let root = &cat.templates;
    if !root.as_os_str().is_empty() {
        out.ready = combat::icons(game, rgb, root, "ready", &combat::SKILLS, 0.807);
        out.spent = combat::icons(game, rgb, root, "spent", &combat::SKILLS, 0.807);
        if out.master_open == Some(true) {
            let centers = [0.708, 0.777, 0.848];
            out.master_ready = combat::icons(game, rgb, root, "master-ready", &centers, 0.434);
            out.master_spent = combat::icons(game, rgb, root, "master-spent", &centers, 0.434);
        }
    }
    Ok(())
}
