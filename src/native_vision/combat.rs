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
            let area = skill_area(game, *x, y);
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

fn skill_area(game: &Pixels, x: f64, y: f64) -> Rect {
    Rect(
        ((x - 0.058) * game.width as f64) as usize,
        ((y - 0.085) * game.height as f64) as usize,
        (0.116 * game.width as f64) as usize,
        (0.17 * game.height as f64) as usize,
    )
}

pub(super) const SKILLS: [f64; 9] = [
    0.058, 0.127, 0.196, 0.305, 0.374, 0.443, 0.553, 0.622, 0.691,
];

pub(super) fn observe(
    frame: &Pixels,
    rgb: &[u8],
    reader: &super::Recognizer,
    viewport: &Pixels,
    catalog: &crate::catalog::Catalog,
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
    if !attack && animation::cleared(frame, root) {
        out.screen = "enemy_clear".into();
        return Ok(());
    }
    // Live animations can retain a fading Attack button and change the
    // HUD background. Require the level banner plus both independently
    // matched counters; never classify a fully available HUD as animation.
    if (!attack || !battle)
        && let Some((wave, turn)) = animation::skill(frame, root, catalog.similarity)
    {
        out.screen = "skill_animation".into();
        out.wave = Some(wave);
        out.turn = Some(turn);
        return Ok(());
    }
    if !attack {
        return Ok(());
    }
    let wave_read = reader.number(viewport, &super::WAVE, catalog.similarity);
    let turn_read = reader.number(viewport, &super::TURN, catalog.similarity);
    // Two matching digits, or a match below the configured floor, is a
    // conflict. It stays unknown: no secondary reading, no unread battle.
    if wave_read.is_err() || turn_read.is_err() {
        return Ok(());
    }
    let opening_verified = battle
        && matches!(wave_read, Ok(None) | Ok(Some(1)))
        && matches!(turn_read, Ok(None) | Ok(Some(1)))
        && (matches!(wave_read, Ok(None)) || matches!(turn_read, Ok(None)))
        && reader.verified_hud_digit(
            viewport,
            &super::WAVE,
            1,
            [0.965, 0.975],
            catalog.similarity,
        )
        && reader.verified_hud_digit(
            viewport,
            &super::TURN,
            1,
            [0.965, 0.975],
            catalog.similarity,
        );
    // The translucent battle counter can pick up moving terrain. If the raw
    // read missed (never when it was conflicting), retry a Wave 2/3 glyph with
    // a brightness-normalized corroboration and a separate raw turn read.
    let later_wave = || {
        let Ok(Some(turn @ 2..)) = turn_read else {
            return None;
        };
        if !battle {
            return None;
        }
        (2..=3).filter(|wave| *wave <= turn).find(|&wave| {
            reader.verified_hud_digit(
                viewport,
                &super::WAVE,
                wave,
                [0.972, super::WAVE.threshold],
                catalog.similarity,
            )
        })
    };
    let (wave, wave_secondary) = match wave_read {
        Ok(Some(n)) => (Some(n), false),
        Ok(None) if opening_verified => (Some(1), true),
        Ok(None) => {
            let wave = later_wave();
            (wave, wave.is_some())
        }
        Err(_) => return Ok(()),
    };
    let turn = match turn_read {
        Ok(Some(n)) if battle => Some(u32::from(n)),
        Ok(None) if opening_verified => Some(1),
        Ok(Some(1)) | Err(_) => None,
        Ok(Some(n)) => animation::later_turn(frame, rgb, root, catalog.similarity)
            .filter(|v| *v == u32::from(n)),
        Ok(None) => animation::later_turn(frame, rgb, root, catalog.similarity),
    };
    // The calibrated readings come first. An operable battle (HUD and
    // Attack) whose digits they still cannot settle keeps what was read;
    // only the battle may attribute the rest (#46).
    let unread = match (wave, turn) {
        (Some(wave), Some(turn)) if turn >= u32::from(wave) => false,
        (Some(_), Some(_)) => return Ok(()),
        _ if battle => true,
        _ => return Ok(()),
    };
    let origins = out
        .capture_origins
        .clone()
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
    if (ready.is_empty() && spent.is_empty() && (catalog.spam.is_empty() || !battle))
        || ready.iter().any(|n| spent.contains(n))
    {
        return Ok(());
    }
    out.screen = if unread { "battle_unread" } else { "battle" }.into();
    out.stage = super::stage::StageCounter::read(frame, stage_digits(reader, viewport));
    out.stage_secondary = !unread && (wave_secondary || opening_verified);
    if !catalog.spam.is_empty() {
        super::faces::observe_cast_actors(frame, root, &catalog.cast_actors, out)?;
        for (front, actor) in out.front_actors.iter().enumerate() {
            let Some(actor) = actor else {
                continue;
            };
            let Some(member) = catalog.spam.get(actor) else {
                continue;
            };
            for rule in &member.skills {
                let i = front * 3 + usize::from(rule.slot - 1);
                let area = skill_area(&skills, SKILLS[i], 0.807);
                let [ready, spent] = ["ready", "spent"].map(|kind| {
                    let path = root.join(format!("spam-{actor}-{kind}-{}.png", rule.slot));
                    icon_at(&skills, &pixels, &path, area) == Some(true)
                });
                match (ready, spent) {
                    (true, false) => out.spam_ready.push(i as u8 + 1),
                    (false, true) => out.spam_spent.push(i as u8 + 1),
                    _ => {}
                }
            }
        }
    }
    out.wave = wave;
    out.turn = turn;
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

/// Where the lowest registered Wave template best fits, in frame coordinates.
/// This only places the counter region. It never reads a digit.
fn stage_digits(reader: &super::Recognizer, viewport: &Pixels) -> Option<Rect> {
    let template = (1..=9u8).find_map(|wave| {
        ["", "-2x"].iter().find_map(|suffix| {
            reader
                .templates
                .get(&format!("{}{wave}{suffix}", super::WAVE.label))
        })
    })?;
    let hit = template.locate_best(viewport, super::WAVE.area, 0.80)?;
    let [w, h] = template.size();
    let [x, y] = hit.point;
    Some(Rect(98 + x - w / 2, 39 + y - h / 2, w, h))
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
fn named_spam_uses_the_registered_icons_in_the_recognized_member_slot() {
    use crate::{
        Decision, Intent,
        battle::{Battle, next},
        catalog::Catalog,
        mirror::{Geometry, guard},
        native_vision::LiveReader,
        vision::Frame,
    };
    use std::io::Cursor;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::write(
        root.join("preview.json"),
        r#"{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":98,"master":98,"cards":86}}"#,
    ).unwrap();
    let q = crate::config::parse("version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\nturns: [{wave: 1, actions: []}]\nspam: {member: {skills: [{slot: 2}], np: {}}}").unwrap();
    let catalog = Catalog {
        templates: root.into(),
        mirrored: true,
        cast_actors: q.cast_actors(),
        spam: q.spam.clone(),
        ..Default::default()
    };
    let encode = |width, height, pixels: &[u8]| {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, width as u32, height as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(pixels)
            .unwrap();
        png
    };
    let noise = |mut seed: u32, len| {
        (0..len)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8
            })
            .collect::<Vec<_>>()
    };
    let paste = |screen: &mut [u8], x, y, w, pixels: &[u8]| {
        for (row, data) in pixels.chunks_exact(w).enumerate() {
            let start = (y + row) * 868 + x;
            screen[start..start + w].copy_from_slice(data);
        }
    };
    let mut hud = vec![39; 868 * 440];
    for (i, (name, x, y)) in [
        ("hud", 556, 44),
        ("wave-1", 608, 46),
        ("turn-1", 609, 83),
        ("attack", 743, 351),
        ("master", 751, 196),
    ]
    .into_iter()
    .enumerate()
    {
        let mark = noise(i as u32 + 23, 24 * 16);
        std::fs::write(
            root.join(format!("preview-{name}.png")),
            encode(24, 16, &mark),
        )
        .unwrap();
        paste(&mut hud, x, y, 24, &mark);
    }
    let name = noise(9, 82 * 12);
    let icon = noise(11, 20 * 20);
    let spent = noise(12, 20 * 20);
    std::fs::write(root.join("cast-actor-member.png"), encode(82, 12, &name)).unwrap();
    let icons = |icon: &[u8], front: usize| {
        let mut screen = hud.clone();
        paste(&mut screen, [175, 348, 519][front], 407, 82, &name);
        let x = [176, 348, 521][front];
        paste(&mut screen, x, 346, 20, icon);
        let image = Pixels::read(Cursor::new(encode(868, 440, &screen))).unwrap();
        let game = image
            .patch(Rect(98, 39, 697, 392))
            .unwrap()
            .resize_cubic(1920, 1080);
        let crop = game
            .patch(Rect(
                (x - 98) * 1920 / 697 + 6,
                (346 - 39) * 1080 / 392 + 6,
                40,
                40,
            ))
            .unwrap();
        (screen, encode(crop.width, crop.height, crop.bytes()))
    };
    let (ready, mark) = icons(&icon, 1);
    let (used, spent_mark) = icons(&spent, 1);
    std::fs::write(root.join("spam-member-ready-2.png"), mark).unwrap();
    std::fs::write(root.join("spam-member-spent-2.png"), spent_mark).unwrap();
    let frame = |id, content: &[u8]| Frame {
        id,
        png: encode(868, 440, content),
        geometry: Geometry {
            window: 1,
            pixels: [868, 440],
            points_size: [868, 440],
            ..Default::default()
        },
    };
    let mut vision = LiveReader::default();
    let start = vision.observe(&frame(1, &ready), &catalog).unwrap();
    assert_eq!(start.spam_ready, [5]);
    assert!(start.ready.is_empty());
    let checked = vision.observe(&frame(2, &ready), &catalog).unwrap();
    let mut battle = Battle::default();
    let decision = next(&q, &mut battle, &start);
    assert_eq!(decision, Decision::Act(Intent::Skill(2, 2)));
    assert!(guard(&start, &checked, Intent::Skill(2, 2)).is_ok());
    let mut ambiguous = ready.clone();
    paste(&mut ambiguous, 175, 407, 82, &name);
    let duplicate = vision.observe(&frame(3, &ambiguous), &catalog).unwrap();
    assert!(duplicate.spam_ready.is_empty());
    assert!(guard(&start, &duplicate, Intent::Skill(2, 2)).is_err());
    let ack = vision.observe(&frame(4, &used), &catalog).unwrap();
    assert_eq!(ack.spam_spent, [5]);
    assert_eq!(next(&q, &mut battle, &ack), Decision::Act(Intent::Attack));

    let mut hand = vec![39; 868 * 440];
    let cards = noise(90, 24 * 16);
    let np = noise(91, 90 * 66);
    for (file, w, h, mark) in [
        ("preview-cards.png", 24, 16, cards.as_slice()),
        ("spam-member-np.png", 90, 66, np.as_slice()),
        ("selected-1.png", 24, 16, &noise(92, 24 * 16)),
        ("selected-2.png", 24, 16, &noise(93, 24 * 16)),
    ] {
        std::fs::write(root.join(file), encode(w, h, mark)).unwrap();
    }
    let dimmed: Vec<_> = name
        .iter()
        .map(|value| ((u16::from(*value) * 70 + 50) / 100) as u8)
        .collect();
    paste(&mut hand, 724, 380, 24, &cards);
    paste(&mut hand, 348, 407, 82, &dimmed);
    let displayed_np = Pixels::read(Cursor::new(encode(90, 66, &np)))
        .unwrap()
        .resize_area(33, 24);
    paste(&mut hand, 420, 120, 33, displayed_np.bytes());
    let mut vision = LiveReader::default();
    let dealt = vision.observe(&frame(5, &hand), &catalog).unwrap();
    let verified = vision.observe(&frame(6, &hand), &catalog).unwrap();
    assert_eq!(dealt.spam_nps, [2]);
    assert!(dealt.nps.is_empty());
    assert!(guard(&dealt, &verified, Intent::Np(2)).is_ok());
    let strict = crate::config::parse(
        "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\nturns: [{wave: 1, actions: []}]\nsimilarity: {stage_counter: 100, np_card_detection: 100}",
    ).unwrap();
    let strict_catalog = Catalog {
        similarity: strict.similarity,
        ..catalog.clone()
    };
    let mut uncertain_wave = ready.clone();
    uncertain_wave[48 * 868 + 610] ^= 72;
    assert_eq!(
        vision
            .observe(&frame(7, &uncertain_wave), &catalog)
            .unwrap()
            .wave,
        Some(1)
    );
    let rejected = vision
        .observe(&frame(8, &uncertain_wave), &strict_catalog)
        .unwrap();
    assert!(rejected.wave.is_none());
    assert!(rejected.spam_ready.is_empty());
    std::fs::copy(root.join("spam-member-np.png"), root.join("np-2.png")).unwrap();
    hand[124 * 868 + 425] ^= 72;
    let lenient = vision.observe(&frame(9, &hand), &catalog).unwrap();
    assert_eq!(lenient.nps, [2]);
    assert_eq!(lenient.spam_nps, [2]);
    let rejected = vision.observe(&frame(10, &hand), &strict_catalog).unwrap();
    assert!(rejected.nps.is_empty());
    assert!(rejected.spam_nps.is_empty());
    assert_eq!(rejected.picks, lenient.picks);

    paste(&mut hand, 175, 407, 82, &dimmed);
    let changed = vision.observe(&frame(11, &hand), &catalog).unwrap();
    assert!(changed.spam_nps.is_empty());
    assert!(guard(&dealt, &changed, Intent::Np(2)).is_err());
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

#[test]
fn digits_below_the_floor_leave_an_operable_unread_battle() {
    use super::{
        LiveReader, Recognizer, StageChange,
        opening_fixture::{Rgb, scene},
        stage::SAME,
    };
    use crate::{catalog::Catalog, mirror::Geometry, vision::Frame};
    use std::io::Cursor;
    let scene = scene();
    let root = scene.templates.path();
    let catalog = Catalog {
        templates: root.into(),
        mirrored: true,
        ..Default::default()
    };
    // The device failure: the same template reads the registered rendering
    // but neither digit of the live one reaches 0.985.
    let reader = Recognizer::open(root).unwrap();
    let digits = |image: &Rgb| {
        let frame = Pixels::read(Cursor::new(image.png())).unwrap();
        let viewport = frame.patch(Rect(98, 39, 770, 392)).unwrap();
        [super::WAVE, super::TURN].map(|anchor| {
            reader
                .number(&viewport, &anchor, Default::default())
                .unwrap()
        })
    };
    assert_eq!(digits(&scene.registered), [Some(1), Some(1)]);
    assert_eq!(digits(&scene.live), [None, None]);
    assert_eq!(digits(&scene.recovered), [None, None]);
    let frame = |id, image: &Rgb| Frame {
        id,
        png: image.png(),
        geometry: Geometry {
            window: 1,
            points_size: [868, 440],
            pixels: [image.width as u32, image.height as u32],
            ..Default::default()
        },
    };
    let mut vision = LiveReader::default();
    let read = vision
        .observe(&frame(1, &scene.registered), &catalog)
        .unwrap();
    assert_eq!(
        (read.screen.as_str(), read.wave, read.turn),
        ("battle", Some(1), Some(1))
    );
    assert!(!read.stage_secondary);
    // The calibrated opening reading of main settles terrain behind the
    // digits first: an ordinary battle, never handed to the tracking.
    let recovered = vision
        .observe(&frame(10, &scene.recovered), &catalog)
        .unwrap();
    assert_eq!(
        (recovered.screen.as_str(), recovered.wave, recovered.turn),
        ("battle", Some(1), Some(1))
    );
    assert!(recovered.stage_secondary);
    // Only what it cannot settle becomes an unread battle.
    let one = vision.observe(&frame(11, &scene.live), &catalog).unwrap();
    assert_eq!(
        (one.screen.as_str(), one.wave, one.turn),
        ("battle_unread", None, None)
    );
    assert_eq!(one.master_open, Some(false));
    assert!(one.ready.contains(&1) && one.spent.is_empty());
    let stage = one.stage.clone().unwrap();
    assert!(stage.visible() && stage.placed());
    assert_eq!(
        read.stage.as_ref().unwrap().compare(&stage, SAME),
        StageChange::Same
    );
    // A Retina capture of the same window is the same observation.
    let mut retina = vision
        .observe(&frame(12, &scene.live.retina()), &catalog)
        .unwrap();
    assert_eq!(retina.geometry.pixels, [1736, 880]);
    retina.id = one.id;
    retina.geometry = one.geometry.clone();
    retina.capture_origins = one.capture_origins.clone();
    assert_eq!(retina, one);
    let third = vision
        .observe(&frame(13, &scene.third_stage), &catalog)
        .unwrap();
    assert_eq!(third.screen, "battle_unread");
    // Compared in the digit region of the opening, which the battle keeps.
    assert_eq!(
        third.stage.as_ref().unwrap().compare(&stage, SAME),
        StageChange::Changed
    );
    assert_ne!(third.stage, one.stage);
    // Two digits above the floor are a conflict, never an unread battle.
    std::fs::copy(
        root.join("preview-wave-1.png"),
        root.join("preview-wave-7.png"),
    )
    .unwrap();
    let conflict = LiveReader::default()
        .observe(&frame(14, &scene.registered), &catalog)
        .unwrap();
    assert_eq!(conflict.screen, "unknown");
    assert!(conflict.stage.is_none());
}
