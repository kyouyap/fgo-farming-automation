//! Support-list layout probes on a 1920 by 1080 normalised game image.
//!
//! This module owns only stable visual facts. Text is delegated to `text` so
//! that a portrait never inherits an identity from a neighbouring row.

use super::{Pixels, Rect, Template, support, text};
use crate::{
    catalog::Catalog,
    config::BondCeEffect,
    vision::{Observation, Row},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    path::Path,
};

pub(super) const SIZE: [usize; 2] = [1920, 1080];
#[cfg(test)]
const CONFIRM: &str = ".local/upstream/mash/src-tauri/resources/servers/jp/templates/screen_support/button_support_form_confirm.png";
const GRAND: &str = ".local/upstream/mash/src-tauri/resources/servers/shared/templates/icon_grand_craft_essence.png";
const BOND: &str =
    ".local/upstream/mash/src-tauri/resources/servers/shared/templates/icon_grand_bond_ce.png";
const BOND_EFFECT_NORMAL: &str = "bond-effect-normal.png";
const BOND_NP: &str =
    ".local/upstream/mash/src-tauri/resources/servers/shared/templates/icon_grand_bond_ce_np.png";
const MLB: &str =
    ".local/upstream/mash/src-tauri/resources/servers/shared/templates/icon_mlb_mark.png";

/// Read whole support forms from either a mirrored viewport or a normal game
/// viewport. `frame` and `rgb` describe the original capture. Geometry is the
/// only authority for the game crop.
pub(crate) fn observe(
    frame: &Pixels,
    rgb: &[u8],
    catalog: &Catalog,
    out: &mut Observation,
) -> Result<()> {
    let rect = out.geometry.rect.map(|part| part as usize);
    ensure!(
        frame.contains(Rect(rect[0], rect[1], rect[2], rect[3])),
        "invalid game viewport"
    );
    let viewport = frame
        .patch(Rect(rect[0], rect[1], rect[2], rect[3]))
        .context("empty game viewport")?;
    let game = viewport.resize_cubic(SIZE[0], SIZE[1]);
    for tab in catalog.class_tab.into_iter().chain(
        catalog
            .also_check_all
            .then_some(crate::config::SupportClass::All),
    ) {
        let [x, y] = tab.center();
        let area = Rect(x - 55, y - 55, 110, 110);
        let read = |on: bool| -> Result<bool> {
            let sample = Pixels::read(File::open(
                catalog.templates.join(format!("{}.png", tab.mark(on))),
            )?)?;
            ensure!(
                sample.width == 96 && sample.height == 96,
                "クラス画像は96×96で登録してください"
            );
            Ok(Template::new(&sample)
                .context("空のクラス画像")?
                .locate(&game, area, 0.96)
                .is_some())
        };
        let (on, off) = (read(true)?, read(false)?);
        if catalog.also_check_all && tab == crate::config::SupportClass::All {
            out.all_tab = (on != off).then_some(on);
        } else {
            out.class_tab = (on != off).then_some((tab, on));
        }
    }
    let native = rgb;
    let rgb = Pixels::resize_rgb(
        rgb,
        frame.width,
        Rect(rect[0], rect[1], rect[2], rect[3]),
        SIZE,
    );
    let source = if catalog.mirrored { &game } else { frame };
    let grand = grand_template()?;
    let mark = |name| {
        variant_template(
            &catalog.templates,
            name,
            catalog.friend_template_height,
            1080,
        )
    };
    let friend = mark("friend.png")?;
    let guest = mark("guest.png")?;
    let follow = mark("follow.png")?;
    let normal_ids: BTreeSet<_> = catalog
        .ce
        .into_iter()
        .chain(catalog.route_ces.values().copied())
        .chain(catalog.preferred_ces.values().copied())
        .chain(catalog.equipped_ces.iter().copied())
        .collect();
    let reward_ids: BTreeSet<_> = catalog
        .reward_ce
        .into_iter()
        .chain(catalog.preferred_ces.values().copied())
        .collect();
    let ce_templates = normal_ids
        .union(&reward_ids)
        .map(|&id| Ok((id, ce_template(&catalog.templates, id)?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let name_for = |names: &BTreeMap<String, u32>, id| {
        names
            .iter()
            .find(|&(_, &n)| n == id)
            .map(|(name, _)| name.clone())
    };
    let mlb = Template::icon(Path::new(MLB), 32, 32)?;
    let bond = template(BOND, [35, 35])?;
    let bond_np = Template::new(
        &Pixels::read(File::open(BOND_NP)?)?
            .resize_area(16, 18)
            .resize_cubic(32, 35),
    )
    .context("invalid bond icon")?;
    let normal_effect = catalog
        .track_bond_ce_effect
        .then(|| bond_effect_template(&catalog.templates))
        .transpose()?;

    let tops = button_tops(
        source,
        &catalog.server.localized(
            &catalog.templates,
            "screen_support/button_support_form_confirm.png",
        ),
    )?;
    let position = if catalog.mirrored {
        scroll(native, frame.width, rect[0] + 687, rect[1])
    } else {
        ScrollThumb::Missing
    };
    let preview = |key, area, threshold| {
        ["", "-2x"].iter().find_map(|suffix| {
            let path = catalog.templates.join(format!("preview-{key}{suffix}.png"));
            let image = Pixels::read(File::open(path).ok()?).ok()?;
            let hit = Template::new(&image)?.locate(frame, area, threshold)?;
            Some((image, hit))
        })
    };
    let refresh_area = Rect(530, 82, 84, 51);
    if catalog.mirrored && preview("support-empty", Rect(390, 250, 115, 67), 0.97).is_some() {
        if !tops.is_empty() || !matches!(position, ScrollThumb::Missing) {
            out.screen_overlap = true;
            out.screen = "unknown".into();
            return Ok(());
        }
        out.screen = "support".into();
        out.support_empty = true;
        out.refresh_ready = preview("refresh", refresh_area, 0.96).is_some_and(|(image, hit)| {
            let [x, y] = hit.point;
            let area = Rect(
                x - image.width / 2,
                y - image.height / 2,
                image.width,
                image.height,
            );
            frame.patch(area).is_some_and(|observed| {
                observed
                    .bytes()
                    .iter()
                    .zip(image.bytes())
                    .map(|(a, b)| usize::from(a.abs_diff(*b)))
                    .sum::<usize>()
                    <= 12 * image.width * image.height
            })
        });
        return Ok(());
    }
    if tops.is_empty() {
        out.screen = "unknown".into();
        return Ok(());
    }
    let position = if catalog.mirrored {
        match position {
            ScrollThumb::Found(pos, end) => Some((pos, end)),
            ScrollThumb::Missing
                if tops.len() <= 2
                    && tops
                        .first()
                        .and_then(|&y| complete_row(y, source.height))
                        .is_some_and(|(_, _, y)| (0.38..=0.45).contains(&y))
                    && no_scrollbar_track(native, frame.width, rect[0] + 687, rect[1]) =>
            {
                // A 1-2 row list fits on one page and FGO omits the scrollbar
                // track entirely. Treat it as stationary at both top and end.
                Some((crate::support::FIRST_SCROLL_POSITION, true))
            }
            ScrollThumb::Missing | ScrollThumb::Ambiguous => {
                out.screen = "unknown".into();
                return Ok(());
            }
        }
    } else if catalog.keep_unmatched_supports {
        // The normal viewport has a different scrollbar track. Never
        // synthesize the list origin from the first fully visible row.
        let strip = Pixels::resize_rgb(
            native,
            frame.width,
            Rect(rect[0], rect[1], rect[2], rect[3]),
            [697, 392],
        );
        if let ScrollThumb::Found(y, _) = scroll(&strip, 697, 683, 0) {
            out.scroll_position = Some(y);
        }
        None
    } else {
        None
    };
    let badge = |key, area, threshold| preview(key, area, threshold).is_some();
    let registration = catalog
        .registration
        .as_ref()
        .map(|groups| (groups, support::registration_frame(viewport)));
    let mut last = None;
    for source_y in tops {
        let Some((top, button_top, y)) = complete_row(source_y, source.height) else {
            continue;
        };
        if catalog.class_tab.is_some() && out.first_portrait.is_empty() {
            out.first_portrait = game
                .patch(Rect(78, button_top + 24, 192, 168))
                .context("クラス切替前後の一覧画像が不明")?
                .resize_area(12, 12)
                .bytes()
                .to_vec();
        }
        let grand = grand_row(&game, &grand, button_top);
        let matches_badge = |reference: &Option<Template>| {
            reference.as_ref().is_some_and(|mark| {
                mark.locate(&game, Rect(1600, button_top + 90, 220, 165), 0.94)
                    .is_some()
            })
        };
        let mirrored_friend = catalog.mirrored
            && badge(
                "friend",
                Rect(690, 39 + ((y + 0.005) * 392.) as usize, 64, 45),
                0.96,
            );
        let relationship = friendship(
            matches_badge(&friend) || mirrored_friend,
            matches_badge(&guest),
            matches_badge(&follow),
        );
        let registered = registration
            .as_ref()
            .map_or_else(Default::default, |(groups, frame)| {
                groups.read(
                    frame,
                    source_y * frame.height / source.height,
                    catalog.mirrored,
                    grand,
                    catalog.similarity,
                )
            });
        let header = game
            .patch(Rect(576, button_top + 2, 508, 44))
            .context("header crop")?;
        let mut row = Row {
            y,
            grand: Some(grand),
            max_ascended: if catalog.require_max_ascended {
                ascension_star(&game, &mlb, button_top, grand)
            } else {
                None
            },
            images_match: registered.images,
            preferred_servant_match: registered.servant,
            preferred_friend_match: registered.friend_name,
            fingerprint: Some(fingerprint(&header)),
            header_pixels: header.bytes().into(),
            friend: relationship,
            fga_friend: (catalog.fga_friends && relationship.is_some()).then_some(true),
            ..Default::default()
        };
        text::details(&game, &rgb, catalog, top, &mut row)?;
        last = row.level;
        if !catalog.keep_unmatched_supports
            && (!catalog.candidates.is_empty() || catalog.name.is_some())
            && row.name.is_none()
        {
            continue;
        }
        let main = if grand {
            grand_slot(button_top, 0)
        } else {
            Rect(50, button_top + 165, 294, 102)
        };
        if let Some((id, unlocked)) = check_ce(
            &game,
            main,
            &mlb,
            normal_ids.iter().map(|&id| (id, &ce_templates[&id])),
            catalog.similarity,
        )? {
            row.ce = Some(id);
            row.mlb = unlocked;
            row.route_ce = name_for(&catalog.route_ces, id);
            row.preferred_normal_ce = name_for(&catalog.preferred_ces, id);
            row.equipped_ce_match =
                (!catalog.equipped_ces.is_empty()).then_some(catalog.equipped_ces.contains(&id));
        }
        if grand {
            let mark = bond_mark_area(button_top);
            let standard = bond.locate(&game, mark, 0.70);
            row.bond_np50 = match (bond_np.locate(&game, mark, 0.70), &standard) {
                (Some(_), None) => Some(true),
                (None, Some(_)) => Some(false),
                _ => None,
            };
            if row.bond_np50 == Some(false)
                && let Some(standard) = standard
                && let Some(local) = normal_effect
                    .as_ref()
                    .and_then(|reference| reference.locate(&game, mark, 0.90))
                && local.point[0].abs_diff(standard.point[0]) <= 6
                && local.point[1].abs_diff(standard.point[1]) <= 6
            {
                row.bond_ce_effect = Some(BondCeEffect::Normal);
            }
            if let Some((id, unlocked)) = check_ce(
                &game,
                grand_slot(button_top, 2),
                &mlb,
                reward_ids.iter().map(|&id| (id, &ce_templates[&id])),
                catalog.similarity,
            )? {
                row.reward_ce_matched = (catalog.reward_ce == Some(id)).then_some(true);
                row.reward_mlb = unlocked;
                row.preferred_reward_ce = name_for(&catalog.preferred_ces, id);
            }
        }
        if catalog.mirrored
            && grand
            && (row.bond_np50.is_none() || row.bond_ce_effect.is_some())
            && badge(
                "np50",
                Rect(209, 39 + ((y - 0.06) * 392.) as usize, 36, 32),
                0.96,
            )
        {
            row.bond_ce_effect = None;
            if row.bond_np50.is_none() {
                row.bond_np50 = Some(true);
            }
        }
        out.rows.push(row);
    }
    if let Some((pos, end)) = position {
        out.scroll_position = Some(pos);
        out.end = end;
        if let Some(min) = catalog.min_level
            && badge("level-desc", Rect(690, 82, 126, 51), 0.985)
        {
            out.last_level = last;
            out.end |= last.is_some_and(|n| n < min);
        }
        out.refresh_ready =
            (out.end || catalog.early_refresh) && badge("refresh", refresh_area, 0.96);
    }
    out.screen = "support".into();
    Ok(())
}

pub(super) fn complete_row(source_y: usize, height: usize) -> Option<(f64, usize, f64)> {
    let top = source_y as f64 / height as f64;
    let button_top = (top * 1080.).round() as usize;
    let y = top + 0.116;
    ((0.25..=0.86).contains(&y) && button_top + 260 <= 1080).then_some((top, button_top, y))
}

pub(super) fn button_tops(game: &Pixels, anchor: &Path) -> Result<Vec<usize>> {
    Ok(button_anchors(game, anchor)?
        .into_iter()
        .map(|[_, top]| top)
        .collect())
}

pub(super) fn button_anchors(game: &Pixels, anchor: &Path) -> Result<Vec<[usize; 2]>> {
    let icon = support::confirm_button(anchor)?;
    let width = (game.width * icon.width + 1280) / 2560;
    let height = (game.height * icon.height + 720) / 1440;
    if width == 0 || height == 0 {
        return Ok(vec![]);
    }
    let button =
        Template::new(&icon.resize_area(width, height)).context("blank support template")?;
    let mut anchors: Vec<([usize; 2], f64)> = Vec::new();
    // Overlap by more than a full button so a row can straddle any search boundary.
    let left = game.width * 84 / 100;
    for y in (game.height / 6..game.height * 4 / 5).step_by((game.height / 9).max(1)) {
        let area = Rect(left, y, game.width / 10, game.height * 19 / 100);
        let Some(hit) = button.locate(game, area, 0.80) else {
            continue;
        };
        let top = hit.point[1].saturating_sub(height / 2);
        let origin = [hit.point[0] - width / 2, top];
        if let Some(last) = anchors.last_mut()
            && top.abs_diff(last.0[1]) < game.height / 8
        {
            if hit.score > last.1 {
                *last = (origin, hit.score);
            }
        } else {
            anchors.push((origin, hit.score));
        }
    }
    Ok(anchors.into_iter().map(|(origin, _)| origin).collect())
}

pub(super) fn grand_template() -> Result<Template> {
    template(GRAND, [32, 38])
}

pub(super) fn grand_row(game: &Pixels, mark: &Template, button_top: usize) -> bool {
    mark.locate(game, Rect(300, button_top - 25, 100, 90), 0.80)
        .is_some()
}

// The ordinary CE star sits below the portrait. A grand portrait is taller.
fn ascension_star(game: &Pixels, mark: &Template, top: usize, grand: bool) -> Option<bool> {
    let center_y = if grand { 158 } else { 113 };
    mark.locate(game, Rect(265, top + center_y - 24, 46, 48), 0.70)
        .map(|_| true)
}

fn bond_mark_area(top: usize) -> Rect {
    Rect(310, top + 65, 105, 81)
}

fn grand_slot(top: usize, slot: usize) -> Rect {
    Rect(320, top + 15 + 69 * slot, 258, 84)
}

fn check_ce<'a>(
    game: &Pixels,
    area: Rect,
    mlb: &Template,
    candidates: impl Iterator<Item = (u32, &'a Template)>,
    similarity: crate::config::Similarity,
) -> Result<Option<(u32, Option<bool>)>> {
    let mut hits =
        candidates.filter_map(|(id, reference)| Some((id, reference.locate(game, area, 0.85)?)));
    let Some((id, hit)) = hits.next() else {
        return Ok(None);
    };
    ensure!(
        hits.next().is_none(),
        "同じ装備欄に複数の礼装が一致しました"
    );
    if hit.score < similarity.minimum(0.85) {
        return Ok(None);
    }
    let mark = Rect(hit.point[0] + 62, hit.point[1] - 8, 69, 52);
    Ok(Some((
        id,
        mlb.locate(game, mark, 0.70)
            .filter(|hit| hit.score >= similarity.mlb(0.70))
            .map(|_| true),
    )))
}

enum ScrollThumb {
    Missing,
    Found(u32, bool),
    Ambiguous,
}

fn no_scrollbar_track(rgb: &[u8], width: usize, x: usize, y: usize) -> bool {
    // Scrollable support lists draw a dark track behind the thumb; a short
    // single-page list leaves the bright blue background across this column.
    (93..387).all(|line| {
        (0..4).all(|col| {
            let i = ((line + y) * width + x + col) * 3;
            let [r, g, b] = [rgb[i], rgb[i + 1], rgb[i + 2]];
            b >= 110 && !(r < 45 && g < 80 && b < 130)
        })
    })
}

fn scroll(rgb: &[u8], width: usize, x: usize, y: usize) -> ScrollThumb {
    let mut start = None;
    let mut thumb = None;
    for line in 93..=387 {
        let light = line < 387
            && (0..4)
                .filter(|col| {
                    let i = ((line + y) * width + x + col) * 3;
                    rgb[i..i + 3].iter().all(|v| *v > 190)
                })
                .count()
                >= 3;
        if light {
            start.get_or_insert(line);
        } else if let Some(first) = start.take()
            && line - first >= 15
        {
            if thumb.is_some() {
                return ScrollThumb::Ambiguous;
            }
            thumb = Some((first as u32, line >= 382));
        }
    }
    thumb.map_or(ScrollThumb::Missing, |(y, end)| ScrollThumb::Found(y, end))
}

fn fingerprint(header: &Pixels) -> String {
    format!("{:x}", Sha256::digest(header.bytes()))
}

fn template(path: impl AsRef<Path>, size: [usize; 2]) -> Result<Template> {
    let image = Pixels::read(File::open(path.as_ref())?)?.resize_area(size[0], size[1]);
    Template::new(&image).context("blank support template")
}

pub(crate) fn validate_bond_effect_template(root: &Path) -> Result<()> {
    bond_effect_template(root).map(drop)
}

fn bond_effect_template(root: &Path) -> Result<Template> {
    let path = root.join(BOND_EFFECT_NORMAL);
    let image = Pixels::read(File::open(&path).with_context(|| path.display().to_string())?)
        .with_context(|| path.display().to_string())?;
    ensure!(
        image.width == 35 && image.height == 35,
        "{} は35×35にしてください",
        path.display()
    );
    Template::new(&image)
        .with_context(|| format!("絆礼装の通常効果手本に濃淡がありません {}", path.display()))
}

pub(crate) fn validate_ce_template(root: &Path, id: u32) -> Result<()> {
    ce_template(root, id).map(drop)
}

fn ce_template(root: &Path, id: u32) -> Result<Template> {
    let path = root.join(format!("ce-{id}.png"));
    let image = Pixels::read(File::open(&path).with_context(|| path.display().to_string())?)
        .with_context(|| path.display().to_string())?;
    let image = image
        .patch(Rect(0, 13, image.width, image.height.saturating_sub(26)))
        .context("short CE template")?;
    Template::new(&image.resize_area(234, 66)).context("blank CE template")
}

fn variant_template(
    root: &Path,
    name: &str,
    reference_height: Option<std::num::NonZeroU32>,
    height: usize,
) -> Result<Option<Template>> {
    let path = root.join(name);
    if !path.is_file() {
        return Ok(None);
    }
    let image = Pixels::read(File::open(path)?)?;
    let reference = reference_height.map_or(height, |value| value.get() as usize);
    let size = [
        image.width * height / reference,
        image.height * height / reference,
    ];
    Ok(Template::new(
        &image.resize_area(size[0].max(1), size[1].max(1)),
    ))
}

fn friendship(friend: bool, guest: bool, follow: bool) -> Option<bool> {
    match (friend, guest, follow) {
        (true, false, false) => Some(true),
        (false, true, false) | (false, false, true) => Some(false),
        _ => None,
    }
}

#[test]
fn ambiguous_badges_do_not_authorize_friend_selection() {
    assert_eq!(friendship(true, false, false), Some(true));
    assert_eq!(friendship(false, true, false), Some(false));
    assert_eq!(friendship(false, false, true), Some(false));
    assert_eq!(friendship(true, true, false), None);
    assert_eq!(friendship(true, false, true), None);
    assert_eq!(friendship(false, false, false), None);
}

#[test]
fn max_ascension_reads_only_portrait_stars_on_both_jp_layouts() {
    let star = Template::icon(Path::new(MLB), 32, 32).unwrap();
    for (file, grand) in [("jp_select", false), ("jp_score_grand_14_16_62_16", true)] {
        let root =
            Path::new(".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support");
        let source = Pixels::read(File::open(root.join(format!("{file}.png"))).unwrap()).unwrap();
        let game = source.resize_cubic(SIZE[0], SIZE[1]);
        let anchor = Path::new(CONFIRM);
        let mut verified = 0;
        for y in button_tops(&source, anchor).unwrap() {
            let Some((_, top, _)) = complete_row(y, source.height) else {
                continue;
            };
            assert_eq!(
                ascension_star(&game, &star, top, grand),
                Some(true),
                "{file} y={top}"
            );
            assert_eq!(ascension_star(&game, &star, top, !grand), None);
            verified += 1;
        }
        assert!(verified >= 2);
    }
}

#[test]
fn mlb_floor_vetoes_only_the_star_and_keeps_ce_conflicts() {
    let noise = |mut seed: u32, count| {
        (0..count)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8
            })
            .collect::<Vec<_>>()
    };
    let ce_pixels = noise(3, 20 * 18);
    let star_pixels = noise(4, 16 * 16);
    let as_image = |width: u32, height: u32, data: &[u8]| {
        Pixels::from_decoded(
            &png::OutputInfo {
                width,
                height,
                color_type: png::ColorType::Grayscale,
                bit_depth: png::BitDepth::Eight,
                line_size: width as usize,
            },
            data,
        )
        .unwrap()
    };
    let ce = Template::new(&as_image(20, 18, &ce_pixels)).unwrap();
    let star = Template::new(&as_image(16, 16, &star_pixels)).unwrap();
    let mut rendered = vec![20; 250 * 130];
    for (x, y, w, pixels) in [(60, 54, 20, &ce_pixels), (140, 60, 16, &star_pixels)] {
        for (row, data) in pixels.chunks_exact(w).enumerate() {
            let start = (y + row) * 250 + x;
            rendered[start..start + w].copy_from_slice(data);
        }
    }
    rendered[61 * 250 + 141] ^= 127;
    let frame = as_image(250, 130, &rendered);
    let config = |settings| {
        crate::config::parse(&format!(
        "version: 1\nquest: q\nparty: p\nruns: 1\nsupport: {{}}\nturns: [{{wave: 1, actions: []}}]\nsimilarity: {settings}",
    )).unwrap().similarity
    };
    let area = Rect(52, 48, 38, 33);
    let read =
        |similarity| check_ce(&frame, area, &star, [(1, &ce)].into_iter(), similarity).unwrap();
    assert_eq!(read(Default::default()), Some((1, Some(true))));
    assert_eq!(read(config("{mlb: 1}")), Some((1, Some(true))));
    assert_eq!(read(config("{mlb: 100}")), Some((1, None)));

    let mut weaker = ce_pixels;
    weaker[15] ^= 127;
    let weaker = Template::new(&as_image(20, 18, &weaker)).unwrap();
    let strict = config("{minimum: 100}");
    assert!(
        check_ce(
            &frame,
            area,
            &star,
            [(1, &weaker), (2, &ce)].into_iter(),
            strict
        )
        .is_err()
    );
    assert_eq!(
        check_ce(&frame, area, &star, [(1, &weaker)].into_iter(), strict).unwrap(),
        None
    );
}

#[test]
fn pinned_grand_support_keeps_normal_and_reward_ce_evidence_in_their_slots() {
    let path = ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support/jp_score_grand_14_16_62_16.png";
    let source = Pixels::read(File::open(path).unwrap()).unwrap();
    let game = source.resize_cubic(SIZE[0], SIZE[1]);
    let top = button_tops(&source, Path::new(CONFIRM))
        .unwrap()
        .into_iter()
        .find_map(|y| complete_row(y, source.height).map(|(_, top, _)| top))
        .unwrap();
    assert!(grand_row(&game, &grand_template().unwrap(), top));

    let directory = tempfile::tempdir().unwrap();
    for (id, slot) in [(1, 0), (2, 2)] {
        let Rect(x, y, _, _) = grand_slot(top, slot);
        let sample = game.patch(Rect(x + 12, y - 4, 234, 92)).unwrap();
        let png = File::create(directory.path().join(format!("ce-{id}.png"))).unwrap();
        let mut encoder = png::Encoder::new(png, 234, 92);
        encoder.set_color(png::ColorType::Grayscale);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(sample.bytes())
            .unwrap();
    }
    let normal = ce_template(directory.path(), 1).unwrap();
    let reward = ce_template(directory.path(), 2).unwrap();
    let mlb = Template::icon(Path::new(MLB), 32, 32).unwrap();
    let read = |slot| {
        check_ce(
            &game,
            grand_slot(top, slot),
            &mlb,
            [(1, &normal), (2, &reward)].into_iter(),
            Default::default(),
        )
    };
    assert_eq!(read(0).unwrap().map(|(id, _)| id), Some(1));
    assert_eq!(read(2).unwrap().map(|(id, _)| id), Some(2));
    assert_eq!(read(1).unwrap(), None);
    assert!(
        check_ce(
            &game,
            grand_slot(top, 0),
            &mlb,
            [(1, &normal), (2, &normal)].into_iter(),
            Default::default(),
        )
        .is_err()
    );

    let quest = crate::config::parse(
        "version: 1\nquest: q\nparty: p\nruns: 1\nturns: [{wave: 1, actions: []}]\nsupport: {grand: true, preferred_ces: [{ce: Normal}, {ce: Reward}], require_both_normal_and_reward_match: true}",
    )
    .unwrap();
    let catalog = Catalog {
        templates: directory.path().into(),
        preferred_ces: [("Normal".into(), 1), ("Reward".into(), 2)].into(),
        ..Default::default()
    };
    let frame = crate::vision::Frame {
        png: std::fs::read(path).unwrap(),
        ..Default::default()
    };
    let out = crate::vision::Vision::open()
        .unwrap()
        .observe(&frame, &catalog)
        .unwrap();
    let row = &out.rows[0];
    assert_eq!(row.preferred_normal_ce.as_deref(), Some("Normal"));
    assert_eq!(row.preferred_reward_ce.as_deref(), Some("Reward"));
    assert_eq!(crate::support::reason(row, &quest, None), None);

    let mut equipped_only = catalog;
    equipped_only.preferred_ces.clear();
    let mut reader = crate::vision::Vision::open().unwrap();
    for (id, evidence) in [(1, Some(true)), (2, None)] {
        equipped_only.equipped_ces = [id].into();
        let observed = reader.observe(&frame, &equipped_only).unwrap();
        assert_eq!(observed.rows[0].equipped_ce_match, evidence);
    }
}

#[test]
fn saved_grand_bond_effect_requires_its_registered_icon() {
    use crate::vision::{Frame, Vision};
    use std::io::Write;

    fn gray_png(dst: impl Write, size: [u32; 2], pixels: &[u8]) {
        let mut encoder = png::Encoder::new(dst, size[0], size[1]);
        encoder.set_color(png::ColorType::Grayscale);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(pixels)
            .unwrap();
    }

    let path = ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support/jp_score_grand_9_15_5_8.png";
    let frame = Frame {
        png: std::fs::read(path).unwrap(),
        ..Default::default()
    };
    let source = Pixels::read(std::io::Cursor::new(&frame.png)).unwrap();
    let game = source.resize_cubic(SIZE[0], SIZE[1]);
    let directory = tempfile::tempdir().unwrap();
    let mut catalog = Catalog {
        templates: directory.path().into(),
        ..Default::default()
    };
    let mut reader = Vision::open().unwrap();
    let legacy = reader.observe(&frame, &catalog).unwrap();
    assert_eq!(legacy.rows[0].bond_np50, Some(false));
    assert_eq!(legacy.rows[0].bond_ce_effect, None);
    assert_eq!(legacy.rows[1].bond_np50, None);

    catalog.track_bond_ce_effect = true;
    assert!(reader.observe(&frame, &catalog).is_err());
    let marker = directory.path().join(BOND_EFFECT_NORMAL);
    let crop = game.patch(Rect(333, 560, 35, 35)).unwrap();
    gray_png(File::create(&marker).unwrap(), [35, 35], crop.bytes());
    let observed = reader.observe(&frame, &catalog).unwrap();
    assert_eq!(observed.rows[0].bond_ce_effect, Some(BondCeEffect::Normal));
    assert_eq!(observed.rows[1].bond_ce_effect, None);
    assert_eq!(observed.rows[0].bond_np50, legacy.rows[0].bond_np50);

    // The same visible row with an NP icon instead must still satisfy the legacy reader.
    let np = Pixels::read(File::open(BOND_NP).unwrap())
        .unwrap()
        .resize_area(16, 18)
        .resize_cubic(32, 35);
    let mut pixels = game.bytes().to_vec();
    let Rect(x, y, width, height) = bond_mark_area(466);
    for line in y..y + height {
        pixels[line * SIZE[0] + x..line * SIZE[0] + x + width].fill(85);
    }
    for (row, line) in np.bytes().chunks_exact(32).enumerate() {
        let start = (560 + row) * SIZE[0] + 334;
        pixels[start..start + line.len()].copy_from_slice(line);
    }
    let mut png = Vec::new();
    gray_png(&mut png, SIZE.map(|n| n as u32), &pixels);
    let np_frame = Frame {
        png,
        ..Default::default()
    };
    let observed = reader.observe(&np_frame, &catalog).unwrap();
    assert_eq!(observed.rows[0].bond_np50, Some(true));
    assert_eq!(observed.rows[0].bond_ce_effect, None);

    gray_png(File::create(&marker).unwrap(), [35, 35], &[64; 35 * 35]);
    assert!(validate_bond_effect_template(directory.path()).is_err());
}

#[test]
fn no_scrollbar_track_distinguishes_short_lists_from_dark_tracks() {
    let (w, h) = (868, 440);
    let mut blue_bg = vec![0u8; w * h * 3];
    for px in blue_bg.chunks_exact_mut(3) {
        px.copy_from_slice(&[24, 92, 185]);
    }
    assert!(no_scrollbar_track(&blue_bg, w, 98 + 687, 39));
    // A dark scrollbar track segment on the right edge must fail the check.
    let mut with_track = blue_bg.clone();
    for line in 200..240 {
        for col in 0..4 {
            let i = ((line + 39) * w + 98 + 687 + col) * 3;
            with_track[i..i + 3].copy_from_slice(&[20, 40, 80]);
        }
    }
    assert!(!no_scrollbar_track(&with_track, w, 98 + 687, 39));
}
