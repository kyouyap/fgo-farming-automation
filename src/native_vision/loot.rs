use super::{Pixels, Rect, Template};
use crate::{catalog::Catalog, config::FIVE_STAR_CE};
use anyhow::{Context, Result};
use std::{collections::BTreeMap, fs::File};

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
    if policy.templates.is_empty() && !policy.five_star_ce {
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
                let mut identities = icons.iter().filter(|(_, template)| {
                    template.locate(game, Rect(x, y, 177, 130), MATCH).is_some()
                });
                let item = identities.next().map(|(key, _)| key);
                if identities.next().is_some() || (five_star_ce && item.is_some()) {
                    return Ok(None);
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
