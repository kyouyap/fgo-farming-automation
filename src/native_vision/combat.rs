//! JP battle controls have separate left, right and centered viewport origins.
use super::{Pixels, Rect, Template, animation};
use crate::vision::Observation;
use anyhow::{Context, Result};
use std::{fs::File, path::Path};

fn hit(image: &Pixels, root: &Path, key: &str, rect: Rect, threshold: f64) -> bool {
    ["", "-2x"].into_iter().any(|suffix| {
        let path = root.join(format!("{key}{suffix}.png"));
        let Some(mut reference) = File::open(path)
            .ok()
            .and_then(|file| Pixels::read(file).ok())
        else {
            return false;
        };
        if matches!(key, "preview-enemy-1" | "preview-enemy-3")
            && reference.width.min(reference.height) >= 27
        {
            reference = reference
                .patch(Rect(4, 4, reference.width - 8, reference.height - 8))
                .unwrap();
        }
        Template::new(&reference).is_some_and(|t| t.locate(image, rect, threshold).is_some())
    })
}

fn color_score(rgb: &[u8], width: usize, area: Rect, reference: &[u8]) -> f64 {
    let mut sums = [[0.; 5]; 3];
    for y in 0..area.3 {
        let start = ((area.1 + y) * width + area.0) * 3;
        for x in 0..area.2 {
            for c in 0..3 {
                let a = f64::from(rgb[start + x * 3 + c]);
                let b = f64::from(reference[(y * area.2 + x) * 3 + c]);
                let s = &mut sums[c];
                s[0] += a;
                s[1] += b;
                s[2] += a * a;
                s[3] += b * b;
                s[4] += a * b;
            }
        }
    }
    let n = (area.2 * area.3) as f64;
    let (mut aa, mut bb, mut ab) = (0., 0., 0.);
    for [a, b, x, y, z] in sums {
        aa += x - a * a / n;
        bb += y - b * b / n;
        ab += z - a * b / n;
    }
    ab / (aa * bb).sqrt()
}

// Gray correlation narrows the search. Color confirms every tap candidate.
fn icon_at(game: &Pixels, rgb: &[u8], path: &Path, area: Rect) -> Option<bool> {
    let (info, data) = super::pixels::decode(File::open(path).ok()?).ok()?;
    let image = Pixels::from_decoded(&info, &data).ok()?;
    let hit = Template::new(&image)?.locate_best(game, area, 0.80)?;
    let (w, h) = (image.width, image.height);
    let reference = Pixels::rgb(&info, &data, Rect(0, 0, w, h), [w, h]).ok()?;
    let rect = Rect(hit.point[0] - w / 2, hit.point[1] - h / 2, w, h);
    Some(color_score(rgb, game.width, rect, &reference) >= 0.94)
}

pub(super) fn icons(
    game: &Pixels,
    rgb: &[u8],
    root: &Path,
    kind: &str,
    centers: &[f64],
    y: f64,
) -> Vec<u8> {
    centers
        .iter()
        .enumerate()
        .filter_map(|(i, x)| {
            let area = Rect(
                ((x - 0.058) * game.width as f64) as usize,
                ((y - 0.085) * game.height as f64) as usize,
                (0.116 * game.width as f64) as usize,
                (0.17 * game.height as f64) as usize,
            );
            ["", "-2x"]
                .into_iter()
                .any(|suffix| {
                    let path = root.join(format!("{kind}-{}{suffix}.png", i + 1));
                    icon_at(game, rgb, &path, area) == Some(true)
                })
                .then_some(i as u8 + 1)
        })
        .collect()
}

pub(super) const SKILLS: [f64; 9] = [
    0.058, 0.127, 0.196, 0.305, 0.374, 0.443, 0.553, 0.622, 0.691,
];

pub(super) fn observe(
    frame: &Pixels,
    rgb: &[u8],
    reader: &super::Recognizer,
    viewport: &Pixels,
    out: &mut Observation,
) -> Result<()> {
    let root = &reader.root;
    let badge =
        |key: &str, area, threshold| hit(frame, root, &format!("preview-{key}"), area, threshold);
    let hud = Rect(544, 39, 148, 67);
    let battle = badge("hud", hud, 0.96);
    let cards = badge("cards", Rect(704, 372, 112, 48), 0.96);
    let attack = badge("attack", Rect(641, 325, 160, 86), 0.65);
    if cards {
        out.screen_overlap = battle;
        if !battle {
            out.screen = "cards".into();
            out.card_back = reader
                .templates
                .get("preview-card-back")
                .and_then(|button| button.locate(frame, Rect(704, 372, 112, 48), 0.97))
                .map(|hit| hit.point);
        }
        return Ok(());
    }
    if !attack {
        if animation::cleared(frame, root) {
            out.screen = "enemy_clear".into();
        } else if badge("hud", hud, 0.60)
            && let Some((wave, turn)) = animation::skill(frame, root)
        {
            out.screen = "skill_animation".into();
            out.wave = Some(wave);
            out.turn = Some(turn);
        }
        return Ok(());
    }
    let Ok(Some(wave)) = reader.number(viewport, &super::WAVE) else {
        return Ok(());
    };
    let turn = match reader.number(viewport, &super::TURN) {
        Ok(Some(n)) if battle => Some(u32::from(n)),
        Ok(Some(1)) | Err(_) => None,
        Ok(Some(n)) => animation::later_turn(frame, rgb, root).filter(|v| *v == u32::from(n)),
        Ok(None) => animation::later_turn(frame, rgb, root),
    };
    let Some(turn) = turn.filter(|n| *n >= u32::from(wave)) else {
        return Ok(());
    };
    let origins = out
        .capture_origins
        .as_ref()
        .context("missing battle origins")?;
    let view = |x: u32| {
        frame
            .patch(Rect(x as usize, 39, 697, 392))
            .map(|img| img.resize_cubic(1920, 1080))
            .context("invalid battle viewport")
    };
    let colors = |x: u32| {
        Pixels::resize_rgb(
            rgb,
            frame.width,
            Rect(x as usize, 39, 697, 392),
            [1920, 1080],
        )
    };
    let skills = view(origins.skills)?;
    let pixels = colors(origins.skills);
    let ready = icons(&skills, &pixels, root, "ready", &SKILLS, 0.807);
    let spent = icons(&skills, &pixels, root, "spent", &SKILLS, 0.807);
    if ready.is_empty() && spent.is_empty() || ready.iter().any(|n| spent.contains(n)) {
        return Ok(());
    }
    out.screen = "battle".into();
    out.wave = Some(wave);
    out.turn = Some(turn);
    out.ready = ready;
    out.spent = spent;
    let menu = badge("menu", Rect(620, 184, 71, 51), 0.96);
    let cooldown = Rect(725, 219, 91, 40);
    let closed =
        badge("master", Rect(725, 184, 91, 51), 0.96) || badge("master-cooldown", cooldown, 0.96);
    if menu {
        out.master_open = Some(true);
        let master = view(origins.master)?;
        let pixels = colors(origins.master);
        let centers = [0.708, 0.777, 0.848];
        out.master_ready = icons(&master, &pixels, root, "master-ready", &centers, 0.434);
        out.master_spent = icons(&master, &pixels, root, "master-spent", &centers, 0.434);
    } else if closed {
        out.master_open = Some(false);
        if badge("master-slot1-spent", cooldown, 0.95) || animation::cooldown(frame, root) {
            out.master_spent = vec![1];
        }
    }
    let markers = |kind: &str| {
        [52, 188, 324]
            .into_iter()
            .enumerate()
            .filter_map(|(i, x)| {
                badge(&format!("{kind}-{}", i + 1), Rect(x, 39, 70, 62), 0.96)
                    .then_some(i as u8 + 1)
            })
            .collect::<Vec<u8>>()
    };
    out.enemies = markers("enemy");
    // On the normalized mirror the three HUD centres are 136 px apart.
    // Never inherit a marker from a neighbouring slot or an absent enemy.
    out.priority_enemies = priority_slots(frame, &reader.templates, &out.enemies);
    let selected = markers("target");
    out.enemy_target = match selected.as_slice() {
        [only] if out.enemies.contains(only) => Some(*only),
        [] if out.enemies.contains(&3) && badge("right-label", Rect(293, 105, 77, 79), 0.88) => {
            Some(3)
        }
        _ => None,
    };
    Ok(())
}

fn priority_slots(
    frame: &Pixels,
    templates: &std::collections::BTreeMap<String, Template>,
    enemies: &[u8],
) -> Vec<u8> {
    let marks = ["preview-danger", "preview-servant"].map(|key| templates.get(key));
    let [Some(danger), Some(servant)] = marks else {
        return Vec::new();
    };
    (1..=3u8)
        .filter(|slot| {
            let area = Rect(23 + 136 * usize::from(*slot - 1), 39, 128, 62);
            enemies.contains(slot)
                && [danger, servant]
                    .iter()
                    .any(|mark| mark.locate(frame, area, 0.96).is_some())
        })
        .collect()
}

#[test]
fn danger_and_servant_labels_stay_with_the_visible_enemy() {
    let info = png::OutputInfo {
        width: 868,
        height: 440,
        color_type: png::ColorType::Grayscale,
        bit_depth: png::BitDepth::Eight,
        line_size: 868,
    };
    let mut state = 3u32;
    let bytes: Vec<_> = (0..868 * 440)
        .map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 24) as u8
        })
        .collect();
    let game = Pixels::from_decoded(&info, &bytes).unwrap();
    let mut marks = std::collections::BTreeMap::new();
    for (name, x) in [("preview-danger", 38), ("preview-servant", 315)] {
        let mark = game.patch(Rect(x, 45, 29, 13)).unwrap();
        marks.insert(name.to_string(), Template::new(&mark).unwrap());
    }
    assert_eq!(priority_slots(&game, &marks, &[1, 2, 3]), [1, 3]);
    assert_eq!(priority_slots(&game, &marks, &[2, 3]), [3]);
    marks.remove("preview-servant");
    assert!(priority_slots(&game, &marks, &[1, 2, 3]).is_empty());
}
