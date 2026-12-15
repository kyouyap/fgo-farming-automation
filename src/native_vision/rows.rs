//! Support-list layout probes on a 1920 by 1080 normalised game image.
//!
//! This module owns only stable visual facts. Text is delegated to `text` so
//! that a portrait never inherits an identity from a neighbouring row.

use super::{Pixels, Rect, Template, support, text};
use crate::{
    catalog::Catalog,
    vision::{Observation, Row},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{fs::File, path::Path};

pub(super) const SIZE: [usize; 2] = [1920, 1080];
const CONFIRM: &str = ".local/upstream/mash/src-tauri/resources/servers/jp/templates/screen_support/button_support_form_confirm.png";
const GRAND: &str = ".local/upstream/mash/src-tauri/resources/servers/shared/templates/icon_grand_craft_essence.png";
const BOND: &str =
    ".local/upstream/mash/src-tauri/resources/servers/shared/templates/icon_grand_bond_ce.png";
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
    let ce = catalog
        .ce
        .map(|id| ce_template(&catalog.templates, id))
        .transpose()?;
    let alternatives = catalog
        .route_ces
        .iter()
        .map(|(name, &id)| Ok((name, id, ce_template(&catalog.templates, id)?)))
        .collect::<Result<Vec<_>>>()?;
    let reward = catalog
        .reward_ce
        .map(|id| ce_template(&catalog.templates, id))
        .transpose()?;
    let mlb = Template::icon(Path::new(MLB), 32, 32)?;
    let bond = template(BOND, [35, 35])?;
    let bond_np = Template::new(
        &Pixels::read(File::open(BOND_NP)?)?
            .resize_area(16, 18)
            .resize_cubic(32, 35),
    )
    .context("invalid bond icon")?;

    let tops = button_tops(source, Path::new(CONFIRM))?;
    if tops.is_empty() {
        out.screen = "unknown".into();
        return Ok(());
    }
    let position = if catalog.mirrored {
        let Some(pos) = scroll(native, frame.width, rect[0] + 687, rect[1]) else {
            out.screen = "unknown".into();
            return Ok(());
        };
        Some(pos)
    } else if catalog.keep_unmatched_supports {
        // The normal viewport has a different scrollbar track. Never
        // synthesize the list origin from the first fully visible row.
        let strip = Pixels::resize_rgb(
            native,
            frame.width,
            Rect(rect[0], rect[1], rect[2], rect[3]),
            [697, 392],
        );
        out.scroll_position = scroll(&strip, 697, 683, 0).map(|(y, _)| y);
        None
    } else {
        None
    };
    let badge = |key: &str, area: Rect, threshold| {
        ["", "-2x"].iter().any(|suffix| {
            let path = catalog.templates.join(format!("preview-{key}{suffix}.png"));
            File::open(path)
                .ok()
                .and_then(|f| Pixels::read(f).ok())
                .and_then(|img| Template::new(&img))
                .is_some_and(|t| t.locate(frame, area, threshold).is_some())
        })
    };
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
        let mut row = Row {
            y,
            grand: Some(grand),
            max_ascended: if catalog.require_max_ascended {
                ascension_star(&game, &mlb, button_top, grand)
            } else {
                None
            },
            images_match: registration.as_ref().map(|(groups, frame)| {
                groups.accepts(
                    frame,
                    source_y * frame.height / source.height,
                    catalog.mirrored,
                    grand,
                )
            }),
            fingerprint: Some(fingerprint(
                game.patch(Rect(576, button_top + 2, 508, 44))
                    .context("header crop")?,
            )),
            friend: friendship(
                matches_badge(&friend) || mirrored_friend,
                matches_badge(&guest),
                matches_badge(&follow),
            ),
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
        (row.ce, row.mlb) = check_ce(&game, main, ce.as_ref(), &mlb, catalog.ce);
        for (name, id, reference) in &alternatives {
            let (matched, broken) = check_ce(&game, main, Some(reference), &mlb, Some(*id));
            if matched.is_some() {
                ensure!(row.ce.is_none(), "同じ装備欄に複数の分岐礼装が一致しました");
                row.ce = matched;
                row.mlb = broken;
                row.route_ce = Some((*name).clone());
            }
        }
        if grand {
            let mark = Rect(310, button_top + 65, 105, 81);
            row.bond_np50 = match (
                bond_np.locate(&game, mark, 0.70),
                bond.locate(&game, mark, 0.70),
            ) {
                (Some(_), None) => Some(true),
                (None, Some(_)) => Some(false),
                _ => None,
            };
            let (id, unlocked) = check_ce(
                &game,
                grand_slot(button_top, 2),
                reward.as_ref(),
                &mlb,
                catalog.reward_ce,
            );
            row.reward_ce_matched = id.map(|_| true);
            row.reward_mlb = unlocked;
        }
        if catalog.mirrored
            && grand
            && row.bond_np50.is_none()
            && badge(
                "np50",
                Rect(209, 39 + ((y - 0.06) * 392.) as usize, 36, 32),
                0.96,
            )
        {
            row.bond_np50 = Some(true);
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
            (out.end || catalog.early_refresh) && badge("refresh", Rect(530, 82, 84, 51), 0.96);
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
    let icon = support::confirm_button(anchor)?;
    let width = (game.width * 179 + 1280) / 2560;
    let height = (game.height * 88 + 720) / 1440;
    if width == 0 || height == 0 {
        return Ok(vec![]);
    }
    let button =
        Template::new(&icon.resize_area(width, height)).context("blank support template")?;
    let mut tops: Vec<(usize, f64)> = Vec::new();
    // Overlap by more than a full button so a row can straddle any search boundary.
    let left = game.width * 84 / 100;
    for y in (game.height / 6..game.height * 4 / 5).step_by((game.height / 9).max(1)) {
        let area = Rect(left, y, game.width / 10, game.height * 19 / 100);
        let Some(hit) = button.locate(game, area, 0.80) else {
            continue;
        };
        let top = hit.point[1].saturating_sub(height / 2);
        if let Some(last) = tops.last_mut()
            && top.abs_diff(last.0) < game.height / 8
        {
            if hit.score > last.1 {
                *last = (top, hit.score);
            }
        } else {
            tops.push((top, hit.score));
        }
    }
    Ok(tops.into_iter().map(|(top, _)| top).collect())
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

fn grand_slot(top: usize, slot: usize) -> Rect {
    Rect(320, top + 15 + 69 * slot, 258, 84)
}

fn check_ce(
    game: &Pixels,
    area: Rect,
    reference: Option<&Template>,
    mlb: &Template,
    id: Option<u32>,
) -> (Option<u32>, Option<bool>) {
    let Some(hit) = reference.and_then(|t| t.locate(game, area, 0.85)) else {
        return (None, None);
    };
    let mark = Rect(hit.point[0] + 62, hit.point[1] - 8, 69, 52);
    (id, mlb.locate(game, mark, 0.70).map(|_| true))
}

fn scroll(rgb: &[u8], width: usize, x: usize, y: usize) -> Option<(u32, bool)> {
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
                return None;
            }
            thumb = Some((first as u32, line >= 382));
        }
    }
    thumb
}

fn fingerprint(header: Pixels) -> String {
    format!("{:x}", Sha256::digest(header.bytes()))
}

fn template(path: impl AsRef<Path>, size: [usize; 2]) -> Result<Template> {
    let image = Pixels::read(File::open(path.as_ref())?)?.resize_area(size[0], size[1]);
    Template::new(&image).context("blank support template")
}

fn ce_template(root: &Path, id: u32) -> Result<Template> {
    let image = Pixels::read(File::open(root.join(format!("ce-{id}.png")))?)?;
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
