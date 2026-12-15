//! Local templates for the standard 16:9 viewport.
use super::{Match, Pixels, Rect, Template, cards, classic, ocr, order_change, rows};
use crate::{catalog::Catalog, config::Fruit, vision::Observation};
use anyhow::Result;
use std::{
    collections::HashMap,
    fs::{self, File},
    path::Path,
};

const FRUITS: [(&str, Fruit); 4] = [
    ("bronze", Fruit::Bronze),
    ("silver", Fruit::Silver),
    ("blue", Fruit::Blue),
    ("gold", Fruit::Gold),
];

fn find_local(game: &Pixels, root: &Path, key: &str, area: Rect, threshold: f64) -> Option<Match> {
    if root.as_os_str().is_empty() {
        return None;
    }
    let path = root.join(format!("{key}.png"));
    let reference = Pixels::read(File::open(path).ok()?).ok()?;
    Template::new(&reference)?.locate(game, area, threshold)
}

fn locate(game: &Pixels, root: &Path, key: &str, area: Rect, threshold: f64) -> Option<[f64; 2]> {
    let hit = find_local(game, root, key, area, threshold)?;
    Some([
        hit.point[0] as f64 / game.width as f64,
        hit.point[1] as f64 / game.height as f64,
    ])
}

fn region(game: &Pixels, [x, y, w, h]: [f64; 4]) -> Rect {
    let (width, height) = (game.width as f64, game.height as f64);
    Rect(
        (x * width) as usize,
        (y * height) as usize,
        (w * width) as usize,
        (h * height) as usize,
    )
}

pub(super) fn observe(
    game: &Pixels,
    rgb: &[u8],
    catalog: &Catalog,
    out: &mut Observation,
) -> Result<()> {
    let root = &catalog.templates;
    let whole = Rect(0, 0, game.width, game.height);
    let local = |key: &str| locate(game, root, key, whole, 0.94).is_some();
    let around = |key: &str, x: f64, y: f64, minimum: f64| {
        find_local(
            game,
            root,
            key,
            region(game, [x - 0.058, y - 0.085, 0.116, 0.17]),
            0.94,
        )
        .filter(|hit| hit.score >= minimum)
        .is_some()
    };
    if around("defeat", 0.5, 0.5, 0.94) {
        let ordinary_mark = local("loading")
            || local("animation")
            || local("target")
            || FRUITS
                .iter()
                .any(|(key, _)| local(&format!("confirm-{key}-one")))
            || order_change::observe(game, out)
            || classic::classify(game, catalog, out, false);
        out.screen = "defeat".into();
        catalog.flow.observe(game, out, ordinary_mark);
        return Ok(());
    }
    if local("loading") || local("animation") {
        out.screen = "loading".into();
        catalog.flow.observe(game, out, true);
        return Ok(());
    }
    let mut kinds = FRUITS.into_iter().filter(|(key, _)| {
        locate(game, root, &format!("confirm-{key}-one"), whole, 0.965).is_some()
    });
    if let Some((_, kind)) = kinds.next() {
        out.screen_overlap = kinds.next().is_some();
        if !out.screen_overlap
            && let Some([x, y]) = locate(game, root, "confirm-ok", whole, 0.965)
            && x > 0.5
            && x < 0.92
            && y > 0.45
            && y < 0.95
        {
            out.screen = "confirm".into();
            out.selected = Some(kind);
            out.quantity = Some(1);
            out.confirm_at = Some([x, y]);
        }
        catalog.flow.observe(game, out, true);
        return Ok(());
    }
    if order_change::observe(game, out) {
        catalog.flow.observe(game, out, true);
        return Ok(());
    }
    if local("target") {
        out.screen = "target".into();
        catalog.flow.observe(game, out, true);
        return Ok(());
    }
    let ordinary_mark = classic::observe(game, catalog, out);
    match out.screen.as_str() {
        "battle" => super::controls::observe(game, rgb, catalog, out)?,
        "support" => {
            if classic::probe(
                game,
                Some(catalog),
                "screen_support/dialog_refresh_support.png",
                [0.411, 0.142, 0.182, 0.089],
                0.85,
            ) {
                out.screen = "refresh_confirm".into();
                catalog.flow.observe(game, out, true);
                return Ok(());
            }
            rows::observe(game, rgb, catalog, out)?;
            let on = around("caster-on", 0.3355, 0.178, 0.94);
            let off = around("caster-off", 0.3355, 0.178, 0.94);
            out.caster_tab = (on != off).then_some(on);
            out.end = classic::probe(
                game,
                Some(catalog),
                "shared/ui_scroll_bar_end.png",
                [0.937, 0.904, 0.063, 0.096],
                0.85,
            );
            out.refresh_ready = classic::probe(
                game,
                Some(catalog),
                "shared/screen_support_refresh_button.png",
                [0.711, 0.176, 0.03, 0.045],
                0.75,
            );
        }
        "cards" => {
            let reduced = Pixels::resize_rgb(rgb, game.width, whole, [697, 392]);
            out.cards = cards::read_suits(697, 392, 3, &reduced, 0)?;
            cards::exclude_disabled(game, &mut out.cards)?;
            if catalog.track_card_affinities {
                out.card_affinities =
                    cards::AffinityMarkers::open(root)?.read(&reduced, &out.cards);
            }
            out.nps = [0.319, 0.497, 0.68]
                .into_iter()
                .enumerate()
                .filter_map(|(i, x)| {
                    around(
                        &format!("np-{}", i + 1),
                        x,
                        0.242,
                        catalog.similarity.np_card_detection(0.94),
                    )
                    .then_some(i as u8 + 1)
                })
                .collect();
            out.picks = if local("selected-2") {
                2
            } else {
                u8::from(local("selected-1"))
            };
        }
        _ => {}
    }
    if matches!(out.screen.as_str(), "party" | "support" | "refill")
        && !root.as_os_str().is_empty()
        && root.join("counts.json").is_file()
    {
        let boxes: HashMap<String, [f64; 4]> =
            serde_json::from_slice(&fs::read(root.join("counts.json"))?)?;
        let count = |rect| ocr::number(&game.patch(region(game, rect))?);
        out.ap = boxes.get("ap").and_then(|r| count(*r));
        if out.screen == "refill" {
            for (key, kind) in FRUITS {
                if let Some(rect) = boxes.get(key)
                    && let Some(pos) = locate(game, root, &format!("item-{key}"), whole, 0.965)
                    && (pos[1] - rect[1] - rect[3] / 2.).abs() <= 0.045
                    && let Some(n) = count(*rect)
                {
                    out.stock.insert(kind, n);
                    if n > 0 && super::refill_row::enabled(game, game.width, game.height, pos[1]) {
                        out.items.insert(kind, pos);
                    }
                }
            }
        }
    }
    catalog.flow.observe(game, out, ordinary_mark);
    Ok(())
}
