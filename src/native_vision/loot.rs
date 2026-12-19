pub(super) mod material;
mod pins;
use super::{Pixels, Rect, Template};
use crate::{catalog::Catalog, config::FIVE_STAR_CE};
use anyhow::{Context, Result};
use std::{collections::BTreeMap, fs::File};

pub(crate) fn material_key(name: &str) -> Option<&'static str> {
    let name = match name {
        "Lantern" => "GhostLantern",
        "Crystal" => "OctupletCrystal",
        "Jewel" => "SerpentJewel",
        "Baby" => "HomunculusBaby",
        "Shell" => "ShellOfReminiscence",
        "Ice" => "EternalIce",
        "Ring" => "GiantRing",
        "Steel" => "AuroraSteel",
        "Scale" => "DragonScale",
        "Root" => "SpiritRoot",
        "Horn" => "YoungHorn",
        "Tear" => "TearStone",
        "Lamp" => "LampOfEvilSealing",
        "Wine" => "MysteriousWine",
        "Mirror" => "TsukumoMirror",
        "Egg" => "EggOfTruth",
        "Fruit" => "FruitOfEternity",
        _ => name,
    };
    pins::PINS.lines().find_map(|line| {
        let mut parts = line.split_ascii_whitespace();
        let official = parts.next()?;
        let key = parts.next()?;
        official.eq_ignore_ascii_case(name).then_some(key)
    })
}

const COLUMNS: [usize; 7] = [232, 438, 644, 851, 1057, 1263, 1469];
const ROWS: [usize; 2] = [131, 344];
const MATCH: f64 = 0.98;

struct CeMarks {
    label: Template,
    stars: Template,
}

impl CeMarks {
    fn cell(&self, game: &Pixels, x: usize, y: usize) -> Option<bool> {
        let label = self
            .label
            .locate(game, Rect(x + 26, y + 170, 123, 24), MATCH)
            .is_some();
        let stars = self
            .stars
            .locate(game, Rect(x + 73, y + 140, 104, 32), 0.82)
            .is_some();
        (label == stars).then_some(label)
    }
}

pub(super) fn observe(
    game: &Pixels,
    catalog: &Catalog,
    out: &mut crate::vision::Observation,
) -> Result<()> {
    let Some(policy) = &catalog.loot else {
        return Ok(());
    };
    if !policy.scroll_pages.is_empty() {
        let frame = game.resize_area(1920, 1080);
        if !dark(&frame, Rect(1699, 130, 63, 600)) {
            out.loot_page = page(&frame, catalog, &policy.scroll_pages)?;
            return Ok(());
        }
    }
    out.loot = read(game, catalog)?;
    Ok(())
}

fn page(
    game: &Pixels,
    catalog: &Catalog,
    pages: &[crate::loot_pages::PageSpec],
) -> Result<Option<crate::loot_pages::Page>> {
    use crate::loot_pages::*;
    validate(pages)?;
    // Accept a single bright thumb on the dark track. Split, truncated,
    // transitional or unknown positions never request a gesture.
    let bright = |y| (1720..1740).filter(|x| game.pixel(*x, y) > 180).count() >= 13;
    let Some(top) = (124..735).find(|y| bright(*y)) else {
        return Ok(None);
    };
    let end = (top..735).find(|y| !bright(*y)).unwrap_or(735);
    if (end..735).any(bright) {
        return Ok(None);
    }
    let Some(index) = pages
        .iter()
        .position(|p| p.thumb[0].abs_diff(top) <= 4 && p.thumb[1].abs_diff(end) <= 4)
    else {
        return Ok(None);
    };
    let first = pages[index].first_y;
    let next = pages.get(index + 1);
    let row = |y, partial| -> Result<Option<Row>> {
        let Some(counts) = scan(game, catalog, Some((y, partial)))? else {
            return Ok(None);
        };
        let mut samples = Vec::with_capacity(COLUMNS.len() * 36);
        for x in COLUMNS {
            let patch = game
                .patch(Rect(x + 16, y + 16, 144, 144))
                .context("戦利品の範囲外")?;
            samples.extend_from_slice(patch.resize_area(6, 6).bytes());
        }
        Ok(Some(Row { counts, samples }))
    };
    let Some(a) = row(first, false)? else {
        return Ok(None);
    };
    let Some(b) = row(first + 213, next.is_none())? else {
        return Ok(None);
    };
    if index == 0 {
        let qp = Pixels::read(File::open(catalog.templates.join("loot-qp.png"))?)?;
        if Template::new(&qp)
            .and_then(|t| t.locate(game, Rect(232, first, 177, 194), MATCH))
            .is_none()
        {
            return Ok(None);
        }
    }
    Ok(Some(Page {
        index,
        rows: [a, b],
        drag: next.map(|p| [pages[index].center(), p.center()]),
    }))
}

fn read(game: &Pixels, catalog: &Catalog) -> Result<Option<BTreeMap<String, u32>>> {
    scan(game, catalog, None)
}
fn scan(
    game: &Pixels,
    catalog: &Catalog,
    row: Option<(usize, bool)>,
) -> Result<Option<BTreeMap<String, u32>>> {
    let Some(policy) = &catalog.loot else {
        return Ok(None);
    };
    let mut found = BTreeMap::<String, u32>::new();
    if policy.templates.is_empty() && !policy.complete_grid() {
        return Ok(Some(found));
    }
    let load = |name: &str| {
        let path = catalog.templates.join(format!("{name}.png"));
        Template::new(&Pixels::read(
            File::open(&path).with_context(|| path.display().to_string())?,
        )?)
        .with_context(|| format!("invalid loot template {}", path.display()))
    };
    let resized;
    let game = if row.is_some() {
        game
    } else {
        resized = game.resize_area(1920, 1080);
        &resized
    };
    if load("loot-layout")?
        .locate(game, Rect(0, 0, 1000, 131), MATCH)
        .is_none()
    {
        return Ok(None);
    }
    let complete_grid = policy.complete_grid();
    // Legacy per-item thresholds still use combined icon/count templates.
    // A truncated first page cannot prove that the goal has not been met.
    if !complete_grid
        && !policy.stop_at.is_empty()
        && (!dark(game, Rect(1699, 130, 63, 600)) || !dark(game, Rect(232, 559, 1414, 174)))
    {
        return Ok(None);
    }
    if complete_grid
        && (load("loot-footer")?
            .locate(game, Rect(130, 749, 480, 73), MATCH)
            .is_none()
            || (row.is_none()
                && (load("loot-qp")?
                    .locate(game, Rect(232, 131, 177, 194), MATCH)
                    .is_none()
                    || !dark(game, Rect(1699, 130, 63, 600))
                    || !dark(game, Rect(232, 559, 1414, 174)))))
    {
        return Ok(None);
    }
    let ce = if policy.five_star_ce {
        let stars = catalog.templates.join("loot-ce-stars.png");
        let sample =
            Pixels::read(File::open(&stars).with_context(|| stars.display().to_string())?)?;
        Some(CeMarks {
            label: load("loot-ce-label")?,
            stars: Template::icon(&stars, sample.width, sample.height)?,
        })
    } else {
        None
    };
    let mut templates = vec![];
    let mut icons = vec![];
    for (key, counts) in &policy.templates {
        if complete_grid {
            icons.push((key, load(&format!("loot-{key}-icon"))?));
        }
        for count in counts {
            let kind = if complete_grid { "quantity-" } else { "" };
            templates.push((
                key,
                count.get(),
                load(&format!("loot-{key}-{kind}{count}"))?,
            ));
        }
    }
    let mut saw_empty = false;
    let single = [row.unwrap_or_default().0];
    for &y in if row.is_some() {
        &single[..]
    } else {
        &ROWS[..]
    } {
        for x in COLUMNS {
            let cell = Rect(x, y, 177, 194);
            if complete_grid {
                if dark(game, cell) {
                    if row.is_some_and(|(_, partial)| !partial || x == COLUMNS[0]) {
                        return Ok(None);
                    }
                    saw_empty = true;
                    continue;
                }
                if saw_empty {
                    return Ok(None);
                }
            }
            let five_star_ce = match &ce {
                Some(ce) => match ce.cell(game, x, y) {
                    Some(count) => count,
                    None => return Ok(None),
                },
                None => false,
            };
            let item = if complete_grid {
                let mut item = None;
                for (key, template) in &icons {
                    // A degraded registration (e.g. a Retina crop from a
                    // different downsampling path) cannot prove zero drops.
                    if let Some((hit, unique)) =
                        template.locate_with_uniqueness(game, Rect(x, y, 177, 130), 0.94)
                    {
                        if !unique || hit.score < MATCH || item.is_some() || five_star_ce {
                            return Ok(None);
                        }
                        item = Some(*key);
                    }
                }
                item
            } else {
                None
            };
            let amount_area = if complete_grid {
                Rect(x + 44, y + 132, 133, 55)
            } else {
                cell
            };
            let mut hits = templates.iter().filter(|(key, _, template)| {
                (!complete_grid || item == Some(key))
                    && template.locate(game, amount_area, MATCH).is_some()
            });
            let quantity = hits.next();
            if hits.next().is_some() || (item.is_some() && quantity.is_none()) {
                return Ok(None);
            }
            if let Some((key, count, _)) = quantity {
                let slot = found.entry((*key).clone()).or_default();
                *slot = slot.checked_add(*count).context("loot count overflow")?;
            }
            if five_star_ce {
                *found.entry(FIVE_STAR_CE.into()).or_default() += 1;
            }
        }
    }
    Ok(Some(found))
}

fn dark(game: &Pixels, area: Rect) -> bool {
    let (right, bottom) = area.end();
    (area.1..bottom).all(|y| (area.0..right).all(|x| game.pixel(x, y) <= 64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parse;
    use std::{
        io::Cursor,
        path::{Path, PathBuf},
    };

    const FIXTURES: &str =
        ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/battle_result";
    const BASIC: &str =
        "version: 1\nquest: q\nparty: p\nruns: 2\nsupport: {}\nturns: [{wave: 1, actions: []}]\n";

    fn encode(width: usize, height: usize, data: &[u8]) -> Vec<u8> {
        let mut bytes = vec![];
        {
            let mut writer = png::Encoder::new(&mut bytes, width as u32, height as u32);
            writer.set_color(png::ColorType::Grayscale);
            writer
                .write_header()
                .unwrap()
                .write_image_data(data)
                .unwrap();
        }
        bytes
    }

    fn template(root: &Path, name: &str, image: &Pixels, area: Rect) {
        let crop = image.patch(area).unwrap();
        std::fs::write(
            root.join(format!("{name}.png")),
            encode(crop.width, crop.height, crop.bytes()),
        )
        .unwrap();
    }

    fn jp_loot() -> Pixels {
        Pixels::read(File::open(Path::new(FIXTURES).join("loot.png")).unwrap())
            .unwrap()
            .resize_area(1920, 1080)
    }

    fn catalog(templates: PathBuf, loot: &str) -> Catalog {
        Catalog {
            templates,
            loot: parse(&format!("{BASIC}loot:\n{loot}")).unwrap().loot,
            ..Default::default()
        }
    }

    fn anchors(root: &Path, image: &Pixels) {
        template(root, "loot-layout", image, Rect(173, 50, 280, 49));
        template(root, "loot-footer", image, Rect(157, 768, 258, 54));
        template(root, "loot-qp", image, Rect(255, 159, 112, 99));
    }

    fn with_pixels(image: &Pixels, areas: &[(Rect, u8)]) -> Vec<u8> {
        let mut data = image.bytes().to_vec();
        for &(area, value) in areas {
            let (right, bottom) = area.end();
            for y in area.1..bottom {
                data[y * image.width + area.0..y * image.width + right].fill(value);
            }
        }
        encode(image.width, image.height, &data)
    }

    #[test]
    fn color_screenshot_contains_only_the_calibrated_loot_area() {
        use crate::{
            config::MirrorCanvas,
            mirror::{Geometry, same_target},
            vision::{Frame, Vision},
        };
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let game = jp_loot().resize_area(697, 392);
        std::fs::write(
            root.join("preview.json"),
            r#"{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":98,"master":98,"cards":86}}"#,
        )
        .unwrap();
        template(root, "preview-loot", &game, Rect(59, 19, 91, 19));
        template(root, "preview-result-next", &game, Rect(569, 338, 82, 22));
        let mut catalog = catalog(root.into(), "  save_png: true\n  png_format: game_area");
        catalog.mirrored = true;
        catalog.mirror_canvas = Some(MirrorCanvas {
            window: [1024, 512],
            crop: [76, 32, 868, 440],
        });
        let mut reader = Vision::open().unwrap();
        let game_color: Vec<_> = game
            .bytes()
            .iter()
            .flat_map(|&value| [value.saturating_add(1), value, value.saturating_sub(1), 254])
            .collect();
        let encode = |[w, h]: [u32; 2], data: &[u8]| {
            let mut png = Vec::new();
            let mut encoder = png::Encoder::new(&mut png, w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(data)
                .unwrap();
            png
        };
        for scale in [1, 2] {
            let [w, h, x, y] = [1024, 512, 76 + 86, 32 + 39].map(|n| n * scale);
            let mut outer = [249, 1, 237, 255].repeat((w * h) as usize);
            let expected: Vec<_> = (0..392 * scale as usize)
                .flat_map(|row| {
                    let game_color = &game_color;
                    (0..697 * scale as usize).flat_map(move |col| {
                        let start = (row / scale as usize * 697 + col / scale as usize) * 4;
                        game_color[start..start + 4].iter().copied()
                    })
                })
                .collect();
            for (row, pixels) in expected
                .chunks_exact((697 * scale * 4) as usize)
                .enumerate()
            {
                let start = ((row + y as usize) * w as usize + x as usize) * 4;
                outer[start..start + pixels.len()].copy_from_slice(pixels);
            }
            let mut frame = Frame {
                id: 10,
                geometry: Geometry {
                    window: 41,
                    points_size: [1024, 512],
                    pixels: [w, h],
                    ..Default::default()
                },
                png: encode([w, h], &outer),
            };
            let before = reader.observe(&frame, &catalog).unwrap();
            frame.id += 1;
            outer[0] = 120;
            frame.png = encode([w, h], &outer);
            let verified = reader.observe(&frame, &catalog).unwrap();
            same_target(&before, &verified).unwrap();
            assert_eq!(verified.screen, "loot");
            assert!(verified.loot.is_some());
            assert!(reader.loot_screenshot(before.id).is_err());
            let cropped = reader.loot_screenshot(verified.id).unwrap();
            let (info, pixels) =
                super::super::pixels::decode(Cursor::new(cropped.as_ref())).unwrap();
            assert_eq!([info.width, info.height], [697 * scale, 392 * scale]);
            assert_eq!(info.color_type, png::ColorType::Rgba);
            assert_eq!(pixels, expected);

            // Same outer window and dimensions with unrelated content.
            outer.fill(90);
            frame.id += 1;
            frame.png = encode([w, h], &outer);
            let unknown = reader.observe(&frame, &catalog).unwrap();
            assert_eq!(unknown.screen, "unknown");
            assert!(reader.loot_screenshot(unknown.id).is_err());
            assert!(reader.loot_screenshot(verified.id).is_err());
        }
    }

    #[test]
    fn original_loot_png_remains_opt_in_and_only_valid_geometry_can_be_archived() {
        use crate::{
            mirror::Geometry,
            vision::{Frame, Vision},
        };
        let tmp = tempfile::tempdir().unwrap();
        let image = jp_loot();
        let mut catalog = catalog(tmp.path().into(), "  save_png: true");
        let mut reader = Vision::open().unwrap();
        let mut frame = Frame {
            id: 1,
            geometry: Geometry {
                window: 44,
                pixels: [1920, 1080],
                ..Default::default()
            },
            png: encode(image.width, image.height, image.bytes()),
        };
        let observed = reader.observe(&frame, &catalog).unwrap();
        assert_eq!(observed.screen, "loot");
        assert_eq!(
            reader.loot_screenshot(frame.id).unwrap().as_ref(),
            frame.png
        );

        frame.id += 1;
        let result = Pixels::read(File::open(Path::new(FIXTURES).join("exp.png")).unwrap())
            .unwrap()
            .resize_area(1920, 1080);
        let prior = std::mem::replace(
            &mut frame.png,
            encode(result.width, result.height, result.bytes()),
        );
        assert_eq!(reader.observe(&frame, &catalog).unwrap().screen, "exp");
        assert!(reader.loot_screenshot(frame.id).is_err());
        frame.png = prior;
        frame.id += 1;
        catalog.loot.as_mut().unwrap().save_png = false;
        assert_eq!(reader.observe(&frame, &catalog).unwrap().screen, "loot");
        assert!(reader.loot_screenshot(frame.id).is_err());

        frame.id += 1;
        catalog.loot.as_mut().unwrap().save_png = true;
        frame.geometry.pixels = [1920, 1081];
        assert!(reader.observe(&frame, &catalog).is_err());
        assert!(reader.loot_screenshot(frame.id).is_err());

        catalog.loot.as_mut().unwrap().png_format = crate::config::LootPngFormat::GameArea;
        let width = image.width + 128;
        let mut letterboxed = vec![0; width * image.height];
        for (index, row) in image.bytes().chunks_exact(image.width).enumerate() {
            let start = index * width + 64;
            letterboxed[start..start + row.len()].copy_from_slice(row);
        }
        frame.id += 1;
        frame.geometry.pixels = [width as u32, image.height as u32];
        frame.png = encode(width, image.height, &letterboxed);
        let observed = reader.observe(&frame, &catalog).unwrap();
        assert_eq!(observed.screen, "loot");
        let cropped = reader.loot_screenshot(observed.id).unwrap();
        let (info, pixels) = super::super::pixels::decode(Cursor::new(cropped.as_ref())).unwrap();
        assert_eq!([info.width, info.height], [1920, 1080]);
        assert_eq!(pixels, image.bytes());
        assert!(
            parse(&format!(
                "{BASIC}loot: {{png_format: game_area, templates: {{ember: [1]}}}}"
            ))
            .is_err()
        );
    }

    #[test]
    fn page_archive_and_single_item_stop_read_the_last_row_without_ce_tracking() {
        use crate::loot_pages::advance;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let jp = jp_loot();
        anchors(root, &jp);
        template(root, "loot-ember-icon", &jp, Rect(469, 176, 103, 84));
        template(root, "loot-ember-quantity-1", &jp, Rect(513, 281, 86, 35));
        // Two constructed viewports use a real JP header, footer, QP and
        // ember. Only the third logical row contains the tracked item.
        let make = |last: bool| {
            let mut data = jp.bytes().to_vec();
            let mut fill = |Rect(x, y, w, h): Rect, value: u8| {
                for k in y..y + h {
                    data[k * 1920 + x..k * 1920 + x + w].fill(value);
                }
            };
            fill(Rect(1699, 124, 63, 611), 8);
            fill(Rect(1720, if last { 155 } else { 131 }, 20, 573), 241);
            fill(Rect(232, 131, 1414, 598), 5);
            fill(Rect(232, if last { 319 } else { 344 }, 1414, 194), 148);
            let (sx, y) = if last { (438, 532) } else { (232, 131) };
            for x in COLUMNS {
                if last && x != 232 {
                    break;
                }
                for offset in 0..194 {
                    let from = (131 + offset) * 1920 + sx;
                    let to = (y + offset) * 1920 + x;
                    data[to..to + 177].copy_from_slice(&jp.bytes()[from..from + 177]);
                }
            }
            Pixels::read(Cursor::new(encode(1920, 1080, &data))).unwrap()
        };
        let first = make(false);
        let last = make(true);
        let single = catalog(
            root.into(),
            "  templates: {ember: [1]}\n  stop_at: {ember: 1}",
        );
        template(root, "loot-ember-1", &jp, Rect(469, 176, 108, 130));
        assert!(read(&first, &single).unwrap().is_none());
        assert_eq!(read(&jp, &single).unwrap().unwrap().get("ember"), Some(&1));
        for archive in [true, false] {
            let settings = if archive {
                "  save_png: true"
            } else {
                "  templates: {ember: [1]}\n  stop_at: {ember: 1}"
            };
            let q=parse(&format!("{BASIC}mirrored: true\nloot:\n{settings}\n  scroll_pages: [{{thumb: [131,704], first_y: 131}}, {{thumb: [155,728], first_y: 319}}]")).unwrap();
            let c = Catalog {
                templates: root.into(),
                loot: q.loot,
                ..Default::default()
            };
            let read_page = |f: &Pixels| {
                let mut out = crate::vision::Observation::default();
                observe(f, &c, &mut out).unwrap();
                assert!(out.loot.is_none());
                out.loot_page.unwrap()
            };
            let first_page = read_page(&first);
            assert!(first_page.drag.is_some());
            let partial = advance(&first_page, None, 1).unwrap();
            assert!(partial.counts.is_empty());
            let last_page = read_page(&last);
            assert!(last_page.drag.is_none());
            let total = advance(&last_page, Some(&partial), 1).unwrap();
            assert_eq!(total.counts.get("ember").copied(), (!archive).then_some(1));
            let split = Pixels::read(Cursor::new(with_pixels(
                &first,
                &[(Rect(1720, 315, 20, 6), 8)],
            )))
            .unwrap();
            let mut out = crate::vision::Observation::default();
            observe(&split, &c, &mut out).unwrap();
            assert!(out.loot_page.is_none() && out.loot.is_none());
        }
    }

    #[test]
    #[ignore = "requires FGA_DRAWABLE with pinned material assets"]
    fn registered_candidates_return_through_the_same_loot_reader() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let folder = PathBuf::from(std::env::var_os("FGA_DRAWABLE").unwrap());
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let original =
            Pixels::read(File::open(Path::new(FIXTURES).join("jp_loot_event.png")).unwrap())
                .unwrap();
        let config = catalog(
            root.into(),
            "  templates: {ghost_lantern: [1]}\n  stop_at_materials: {items: [ghost_lantern], total: 1}",
        );
        for [w, h] in [
            [2560, 1440],
            [1394, 784],
            [697, 392],
            [643, 363],
            [522, 294],
        ] {
            let frame = original.resize_area(w, h);
            let path = root.join("saved.png");
            std::fs::write(&path, encode(w, h, frame.bytes())).unwrap();
            let report = material::candidates(&path, &folder).unwrap();
            let hits = report["candidates"].as_array().unwrap();
            let hit = hits
                .iter()
                .find(|c| c["key"] == "ghost_lantern")
                .unwrap_or_else(|| panic!("no lantern at {w}"));
            let data = STANDARD.decode(hit["icon_png"].as_str().unwrap()).unwrap();
            std::fs::write(root.join("loot-ghost_lantern-icon.png"), data).unwrap();
            let scaled = if w == 2560 {
                frame.resize_area(1920, 1080)
            } else {
                let (mw, mh) = match w {
                    1394 => (1736, 880),
                    697 => (868, 440),
                    643 => (801, 407),
                    522 => (650, 330),
                    _ => unreachable!(),
                };
                let mut raw = vec![0; mw * mh];
                let x = (86. * mw as f64 / 868.).round_ties_even() as usize;
                let y = (39. * mh as f64 / 440.).round_ties_even() as usize;
                for row in 0..h {
                    let at = (y + row) * mw + x;
                    raw[at..at + w].copy_from_slice(&frame.bytes()[row * w..row * w + w]);
                }
                let raw = Pixels::read(Cursor::new(encode(mw, mh, &raw))).unwrap();
                let calibrated = super::super::live::mirror_size(raw)
                    .patch(Rect(86, 39, 697, 392))
                    .unwrap();
                std::fs::write(&path, encode(697, 392, calibrated.bytes())).unwrap();
                calibrated.resize_area(1920, 1080)
            };
            // The JP fixture is an event reward page, not a regular loot
            // receipt. Only use its icon in a synthetic regular second slot.
            let normal = jp_loot();
            anchors(root, &normal);
            template(
                root,
                "loot-ghost_lantern-quantity-1",
                &normal,
                Rect(513, 281, 86, 35),
            );
            assert!(read(&scaled, &config).unwrap().is_none());
            let mut data = normal.bytes().to_vec();
            for y in 131..261 {
                let range = (y * 1920 + 438)..(y * 1920 + 615);
                data[range.clone()].copy_from_slice(&scaled.bytes()[range]);
            }
            let composite = Pixels::read(Cursor::new(encode(1920, 1080, &data))).unwrap();
            let observation = read(&composite, &config).unwrap();
            if w == 522 {
                // At minimum size the game-area crop lost fractional edge
                // information. Refuse an ambiguous count rather than record 0.
                assert!(observation.is_none());
                // Re-register from the exact pixels used by live recognition.
                let report = material::candidates(&path, &folder).unwrap();
                let hit = report["candidates"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|c| c["key"] == "ghost_lantern")
                    .expect("calibrated lantern");
                let data = STANDARD.decode(hit["icon_png"].as_str().unwrap()).unwrap();
                std::fs::write(root.join("loot-ghost_lantern-icon.png"), data).unwrap();
                let row = read(&composite, &config).unwrap().unwrap();
                assert_eq!(row.get("ghost_lantern"), Some(&1));
                continue;
            }
            let row = observation.unwrap();
            assert_eq!(row.get("ghost_lantern"), Some(&1), "{w}");
            if w == 1394 {
                // A pre-fix Retina crop resembles the target, but falls short
                // of acceptance. It cannot safely prove a zero count either.
                template(
                    root,
                    "loot-ghost_lantern-icon",
                    &frame.resize_area(1920, 1080),
                    Rect(470, 151, 112, 96),
                );
                assert!(
                    read(&composite, &config).unwrap().is_none(),
                    "near match mistaken for zero"
                );
            }
        }
    }

    #[test]
    fn real_japanese_results_refuse_truncated_grid_or_unknown_material_quantity() {
        let tmp = tempfile::tempdir().unwrap();
        let image = jp_loot();
        anchors(tmp.path(), &image);
        template(
            tmp.path(),
            "loot-ember-icon",
            &image,
            Rect(469, 176, 103, 84),
        );
        template(
            tmp.path(),
            "loot-ember-quantity-1",
            &image,
            Rect(513, 281, 86, 35),
        );
        let catalog = catalog(
            tmp.path().into(),
            "  templates: {ember: [1]}\n  stop_at_materials: {items: [ember], total: 1}",
        );

        let mut vision = crate::vision::Vision::open().unwrap();
        let observed = vision
            .observe(
                &crate::vision::Frame {
                    id: 1,
                    png: encode(image.width, image.height, image.bytes()),
                    ..Default::default()
                },
                &catalog,
            )
            .unwrap();
        assert_eq!(observed.screen, "loot");
        assert_eq!(observed.loot.as_ref().unwrap().get("ember"), Some(&1));

        use crate::journal::{Event, Journal};
        let mut journal = Journal::open(tmp.path()).unwrap();
        let run = journal.start(Path::new("quest"), "digest").unwrap();
        journal.apply(&run.id, Event::Depart).unwrap();
        let run = journal.apply(&run.id, Event::Victory).unwrap();
        let mut quest = parse(BASIC).unwrap();
        quest.loot = catalog.loot.clone();
        let mut runner = crate::runner::Runner::new(quest, run, None);
        runner.resume_results(&observed).unwrap();
        assert_eq!(
            runner
                .step(&observed, std::time::Duration::ZERO, &mut journal)
                .unwrap(),
            crate::Decision::Done,
        );
        let state = journal.get(&runner.run.id).unwrap();
        assert_eq!(
            (state.wins, state.departure, state.last_loot),
            (1, 1, Some(1))
        );
        for area in [
            Rect(1719, 140, 25, 95),
            Rect(240, 562, 140, 150),
            Rect(470, 273, 125, 47),
            Rect(157, 768, 258, 54),
            Rect(232, 131, 177, 194),
        ] {
            let changed = with_pixels(&image, &[(area, 100)]);
            let changed = Pixels::read(Cursor::new(changed)).unwrap();
            assert!(read(&changed, &catalog).unwrap().is_none(), "{area:?}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn actual_five_star_drop_matches_both_markers_but_scroll_hides_the_remainder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let converted = root.join("actual-ce.png");
        let status = std::process::Command::new("/usr/bin/sips")
            .args(["-s", "format", "png"])
            .arg(Path::new(FIXTURES).join("five_star_ce_drop_one_cell.jpg"))
            .arg("--out")
            .arg(&converted)
            .output()
            .unwrap();
        assert!(status.status.success(), "{status:?}");
        let image = Pixels::read(File::open(converted).unwrap()).unwrap();
        anchors(root, &image);
        template(root, "loot-ce-label", &image, Rect(515, 304, 28, 18));
        template(root, "loot-ce-stars", &image, Rect(519, 277, 90, 24));
        let marks = CeMarks {
            label: Template::new(&image.patch(Rect(515, 304, 28, 18)).unwrap()).unwrap(),
            stars: Template::new(&image.patch(Rect(519, 277, 90, 24)).unwrap()).unwrap(),
        };
        for y in ROWS {
            for x in COLUMNS {
                assert_eq!(marks.cell(&image, x, y), Some((x, y) == (438, 131)));
            }
        }
        let ce_only = catalog(
            root.into(),
            "  five_star_ce: true\n  stop_at: {five_star_ce: 1}",
        );
        let pages = (0..6)
            .map(|i| crate::loot_pages::PageSpec {
                thumb: [135 + 72 * i, 366 + 72 * i],
                first_y: 131 + 38 * i,
            })
            .collect::<Vec<_>>();
        let start = page(&image, &ce_only, &pages).unwrap().unwrap();
        assert_eq!(start.index, 0);
        assert_eq!(start.rows[0].counts[FIVE_STAR_CE], 1);
        assert!(start.rows[1].counts.is_empty());
        assert_eq!(start.drag, Some([250, 322]));
        let interrupted = with_pixels(&image, &[(Rect(1710, 240, 40, 35), 5)]);
        assert!(
            page(
                &Pixels::read(Cursor::new(interrupted)).unwrap(),
                &ce_only,
                &pages
            )
            .unwrap()
            .is_none()
        );
        assert!(read(&image, &ce_only).unwrap().is_none());

        // Remove the extra rows from the fixture. The original screenshot above
        // remains a negative settlement case because the scrollbar is visible.
        let complete = with_pixels(
            &image,
            &[
                (Rect(644, 130, 1002, 195), 10),
                (Rect(232, 344, 1414, 389), 10),
                (Rect(1699, 130, 63, 600), 10),
                (Rect(443, 148, 167, 111), 79),
            ],
        );
        let complete = Pixels::read(Cursor::new(complete)).unwrap();
        assert_eq!(
            read(&complete, &ce_only)
                .unwrap()
                .unwrap()
                .get(FIVE_STAR_CE),
            Some(&1)
        );
        for area in [Rect(515, 304, 28, 18), Rect(519, 277, 90, 24)] {
            let changed = with_pixels(&complete, &[(area, 85)]);
            let changed = Pixels::read(Cursor::new(changed)).unwrap();
            assert!(read(&changed, &ce_only).unwrap().is_none());
        }

        let jp = jp_loot();
        anchors(root, &jp);
        assert!(read(&jp, &ce_only).unwrap().unwrap().is_empty());
    }
}
