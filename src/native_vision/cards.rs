//! Card observations on the calibrated JP cards viewport.
//! Mash command card slots and saturation-weighted suit signatures (see THIRD_PARTY_NOTICES).
use super::pixels::{Pixels, Rect, Template, decode};
use crate::{
    config::{Affinity, Color},
    vision::CardWidget,
};
use anyhow::{Context, Result, ensure};
use std::{fs::File, path::Path};

const NP_CENTERS: [usize; 3] = [222, 346, 474];
const FACE_CENTERS: [usize; 5] = [68, 211, 351, 491, 632];

pub(super) struct Selection {
    pub nps: Vec<u8>,
    pub count: u8,
    pub widgets: [Option<CardWidget>; 2],
}

fn selected_widget([x, y]: [usize; 2]) -> Option<CardWidget> {
    let slot = |centers: &[usize], radius| {
        centers
            .iter()
            .position(|center| x.abs_diff(*center) <= radius)
            .map(|i| i as u8 + 1)
    };
    if (61..=139).contains(&y) {
        slot(&NP_CENTERS, 28).map(CardWidget::Np)
    } else if (194..=317).contains(&y) {
        slot(&FACE_CENTERS, 51).map(CardWidget::Face)
    } else {
        None
    }
}
const ASSETS: &str = ".local/upstream/mash/src-tauri/resources/servers/shared/templates/battle";
type Signature = [f64; 3];

fn unit(rgb: Signature) -> Option<Signature> {
    let len = rgb.iter().map(|v| v * v).sum::<f64>().sqrt();
    (len > 0.).then(|| rgb.map(|v| v / len))
}

fn icon(key: &str) -> Result<Signature> {
    let (info, bytes) = decode(File::open(
        Path::new(ASSETS).join(format!("command_icon_{key}.png")),
    )?)?;
    let n = info.color_type.samples();
    ensure!(n >= 3, "invalid card icon");
    let mut rgb = [0.; 3];
    for pixel in bytes[..info.buffer_size()]
        .chunks_exact(n)
        .filter(|p| n == 3 || p[3] > 128)
    {
        for i in 0..3 {
            rgb[i] += f64::from(pixel[i]);
        }
    }
    unit(rgb).ok_or_else(|| anyhow::anyhow!("empty card icon"))
}

fn classify(rgb: Signature, icons: &[(Color, Signature); 3]) -> Option<Color> {
    let rgb = unit(rgb)?;
    let mut scores = icons.map(|(color, reference)| {
        let score = (0..3).map(|i| rgb[i] * reference[i]).sum::<f64>();
        (color, score)
    });
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    (scores[0].1 > 0.9 && scores[0].1 - scores[1].1 > 0.005).then_some(scores[0].0)
}

pub(super) fn suits(
    info: &png::OutputInfo,
    bytes: &[u8],
    left: usize,
) -> Result<[Option<Color>; 5]> {
    read_suits(
        info.width as usize,
        info.height as usize,
        info.color_type.samples(),
        bytes,
        left,
    )
}

pub(super) fn read_suits(
    width: usize,
    height: usize,
    n: usize,
    bytes: &[u8],
    left: usize,
) -> Result<[Option<Color>; 5]> {
    let icons = [
        (Color::Arts, icon("a")?),
        (Color::Buster, icon("b")?),
        (Color::Quick, icon("q")?),
    ];

    ensure!(
        n >= 3
            && bytes.len() >= width * height * n
            && ((width == 697 && height == 392 && left == 0)
                || (left <= 171 && matches!((width, height), (868, 440) | (1736, 880)))),
        "invalid card viewport"
    );
    let scale = (width / 868).max(1);
    let top = if width == 697 { 268 } else { 307 };
    Ok(std::array::from_fn(|slot| {
        let x = left + (slot * 697 + 2) / 5 + [0, 0, 0, 1, 3][slot] + 29;
        let mut rgb = [0.; 3];
        let mut saturation = 0.;
        for y in top * scale..(top + 58) * scale {
            for col in x * scale..(x + 81) * scale {
                let offset = (y * width + col) * n;
                let pixel = &bytes[offset..offset + n];
                if n == 4 && pixel[3] < 255 {
                    return None;
                }
                let hi = *pixel[..3].iter().max()?;
                let lo = *pixel[..3].iter().min()?;
                let weight = f64::from(hi - lo) / f64::from(hi.max(1));
                saturation += weight;
                for i in 0..3 {
                    rgb[i] += f64::from(pixel[i]) * weight;
                }
            }
        }
        if saturation < (81 * 58 * scale * scale) as f64 * 0.10 {
            return None;
        }
        classify(rgb, &icons)
    }))
}

fn template_size(width: usize, height: usize) -> [usize; 2] {
    [(width * 697 + 960) / 1920, (height * 392 + 540) / 1080]
}

fn small_template(path: &Path) -> Result<Template> {
    let original = Pixels::read(File::open(path)?)?;
    let [w, h] = template_size(original.width, original.height);
    ensure!(w > 0 && h > 0, "empty card template");
    Template::new(&original.resize_area(w, h)).ok_or_else(|| anyhow::anyhow!("blank card template"))
}

const WEAK_CHANNELS: [usize; 2] = [0, 1];
const RESIST_CHANNELS: [usize; 2] = [2, 0];

pub(crate) struct AffinityMarkers {
    weak: Template,
    resist: Template,
}

impl AffinityMarkers {
    pub(crate) fn open(root: &Path) -> Result<Self> {
        let marker = |name: &str, channels: [usize; 2]| -> Result<Template> {
            let path = root.join(format!("card-affinity-{name}.png"));
            let (info, bytes) =
                decode(File::open(&path).with_context(|| path.display().to_string())?)
                    .with_context(|| path.display().to_string())?;
            let original = Rect(0, 0, info.width as usize, info.height as usize);
            let [w, h] = template_size(original.2, original.3);
            ensure!(
                (10..=45).contains(&w) && (4..=23).contains(&h),
                "相性手本の寸法が不正です {}",
                path.display()
            );
            let rgb = Pixels::rgb(&info, &bytes, original, [w, h])?;
            Template::new(&Pixels::color_difference(&rgb, w, channels[0], channels[1]))
                .with_context(|| format!("相性手本の色が不鮮明です {}", path.display()))
        };
        Ok(Self {
            weak: marker("weak", WEAK_CHANNELS)?,
            resist: marker("resist", RESIST_CHANNELS)?,
        })
    }

    pub(super) fn read(&self, rgb: &[u8], suits: &[Option<Color>; 5]) -> [Option<Affinity>; 5] {
        let [red, blue] = [WEAK_CHANNELS, RESIST_CHANNELS]
            .map(|[high, low]| Pixels::color_difference(rgb, 697, high, low));
        std::array::from_fn(|slot| {
            suits[slot]?;
            // AttackScreenLocations.affinityRegion in the pinned FGA source.
            let x = [80, 221, 360, 499, 639][slot];
            let area = Rect(x, 160, 68.min(red.width - x), 72);
            if !header_has_detail(rgb, Rect(x + 13, 178, 40, 48)) {
                return None;
            }
            match (
                self.weak.locate_best(&red, area, 0.76),
                self.resist.locate_best(&blue, area, 0.76),
            ) {
                (None, None) => Some(Affinity::Normal),
                (Some(hit), None) if hit.score >= 0.88 => Some(Affinity::Weak),
                (None, Some(hit)) if hit.score >= 0.88 => Some(Affinity::Resist),
                _ => None,
            }
        })
    }
}

fn header_has_detail(rgb: &[u8], Rect(x, y, width, height): Rect) -> bool {
    // Keep the edges out of the sample so a flat cover stays flat after resizing.
    let mut sums = [0u64; 3];
    let mut squares = [0u64; 3];
    for row in y..y + height {
        let start = (row * 697 + x) * 3;
        for pixel in rgb[start..start + width * 3].chunks_exact(3) {
            for (channel, &value) in pixel.iter().enumerate() {
                let value = u64::from(value);
                sums[channel] += value;
                squares[channel] += value * value;
            }
        }
    }
    let n = (width * height) as u64;
    (0..3).any(|i| squares[i] * n - sums[i] * sums[i] >= 8 * 8 * n * n)
}

pub(super) fn selection(
    frame: &Pixels,
    root: &Path,
    similarity: crate::config::Similarity,
) -> Result<Selection> {
    let mut nps = vec![];
    for (i, center) in NP_CENTERS.into_iter().enumerate() {
        for suffix in ["", "-alt", "-1x"] {
            let path = root.join(format!("np-{}{suffix}.png", i + 1));
            if path.is_file()
                && small_template(&path)?
                    .locate(frame, Rect(center - 41, 61, 82, 68), 0.86)
                    .filter(|hit| hit.score >= similarity.np_card_detection(0.86))
                    .is_some()
            {
                nps.push(i as u8 + 1);
                break;
            }
        }
    }
    let mut count = 0;
    let mut widgets = [None; 2];
    for number in 1..=2 {
        let template = small_template(&root.join(format!("selected-{number}.png")))?;
        if let Some((hit, unique)) =
            template.locate_with_uniqueness(frame, Rect(0, 0, 697, 392), 0.94)
        {
            count = number;
            if unique {
                widgets[usize::from(number - 1)] = selected_widget(hit.point);
            }
        }
    }
    Ok(Selection {
        nps,
        count,
        widgets,
    })
}

pub(super) fn named_nps(
    frame: &Pixels,
    root: &Path,
    catalog: &crate::catalog::Catalog,
    actors: &[Option<String>; 3],
) -> Result<Vec<u8>> {
    let mut nps = Vec::new();
    for (i, (actor, center)) in actors.iter().zip(NP_CENTERS).enumerate() {
        let Some(actor) = actor else {
            continue;
        };
        if catalog
            .spam
            .get(actor)
            .is_some_and(|member| member.np.is_some())
            && small_template(&root.join(format!("spam-{actor}-np.png")))?
                .locate(frame, Rect(center - 41, 61, 82, 68), 0.86)
                .filter(|hit| hit.score >= catalog.similarity.np_card_detection(0.86))
                .is_some()
        {
            nps.push(i as u8 + 1);
        }
    }
    Ok(nps)
}

pub(super) fn np_colors(
    frame: &Pixels,
    rgb: &[u8],
    left: usize,
    root: &Path,
    ready: &[u8],
    similarity: crate::config::Similarity,
) -> [Option<Color>; 3] {
    std::array::from_fn(|i| {
        let slot = i as u8 + 1;
        if !ready.contains(&slot) {
            return None;
        }
        let area = Rect(NP_CENTERS[i] - 56, 57, 112, 124);
        let mut matches = [
            (Color::Arts, "arts"),
            (Color::Buster, "buster"),
            (Color::Quick, "quick"),
        ]
        .into_iter()
        .filter_map(|(color, name)| {
            let path = root.join(format!("np-{slot}-{name}.png"));
            let (info, bytes) = decode(File::open(path).ok()?).ok()?;
            let original = Pixels::from_decoded(&info, &bytes).ok()?;
            let [w, h] = template_size(original.width, original.height);
            let hit = Template::new(&original.resize_area(w, h))?.locate(frame, area, 0.95)?;
            let reference = Pixels::rgb(
                &info,
                &bytes,
                Rect(0, 0, original.width, original.height),
                [w, h],
            )
            .ok()?;
            let x = left + hit.point[0] - w / 2;
            let y = 39 + hit.point[1] - h / 2;
            let mut total = 0;
            let mut same = 0;
            for (j, pixel) in reference.chunks_exact(3).enumerate() {
                if has_hue(pixel, color) {
                    total += 1;
                    let k = ((y + j / w) * 868 + x + j % w) * 3;
                    same += usize::from(has_hue(&rgb[k..k + 3], color));
                }
            }
            (total >= 12 && same * 10 >= total * 9).then_some((color, hit.score))
        });
        let (color, score) = matches.next()?;
        (matches.next().is_none() && score >= similarity.np_card_type(0.95)).then_some(color)
    })
}

fn has_hue(pixel: &[u8], color: Color) -> bool {
    let channel = match color {
        Color::Buster => 0,
        Color::Quick => 1,
        Color::Arts => 2,
    };
    let dominant = pixel[channel];
    dominant >= 100
        && pixel
            .iter()
            .enumerate()
            .all(|(i, &other)| i == channel || dominant.saturating_sub(other) >= 36)
}

pub(super) fn exclude_disabled(game: &Pixels, cards: &mut [Option<Color>; 5]) -> Result<[bool; 5]> {
    let game = game.resize_area(697, 392);
    let mut disabled = [false; 5];
    // Pinned Mash scales these status icons separately from its 2560px assets.
    for (kind, numerator, denominator) in [
        ("seal_a", 7, 4),
        ("seal_b", 7, 4),
        ("seal_q", 7, 4),
        ("sleep", 3, 4),
        ("stun", 15, 8),
    ] {
        let path = Path::new(ASSETS).join(format!("command_{kind}.png"));
        let (info, bytes) = decode(File::open(&path)?)?;
        let reference = 1920 * denominator;
        let size = [info.width, info.height]
            .map(|pixels| (pixels as usize * game.width * numerator + reference / 2) / reference);
        let mark = Template::decoded_icon(&info, &bytes, size)?;
        for (slot, card) in cards.iter_mut().enumerate() {
            if !disabled[slot]
                && mark
                    .locate(&game, Rect(slot * 697 / 5, 241, 72, 78), 0.70)
                    .is_some()
            {
                disabled[slot] = true;
                *card = None;
            }
        }
    }
    Ok(disabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncertain_or_gray_card_does_not_choose_a_suit() {
        let icons = [
            (Color::Arts, [0., 0., 1.]),
            (Color::Buster, [1., 0., 0.]),
            (Color::Quick, [0., 1., 0.]),
        ];
        assert_eq!(classify([0.; 3], &icons), None);
        assert_eq!(classify([45.; 3], &icons), None);
        assert_eq!(classify([0., 80., 80.], &icons), None);
        assert_eq!(classify([100., 0., 10.], &icons), Some(Color::Buster));
    }

    #[test]
    fn restriction_markers_prove_disabled_even_without_suits() {
        const WIDTH: usize = 697;
        const HEIGHT: usize = 392;
        let mut rgb = vec![70; WIDTH * HEIGHT * 3];
        for (slot, name, [w, h]) in [(1, "seal_a", [24, 21]), (3, "sleep", [13, 13])] {
            let path = Path::new(ASSETS).join(format!("command_{name}.png"));
            let image = Pixels::read(File::open(path).unwrap()).unwrap();
            let marker = image.resize_area(w, h);
            let gray_rgb: Vec<_> = marker
                .bytes()
                .iter()
                .flat_map(|&pixel| [pixel; 3])
                .collect();
            paint(
                &mut rgb,
                WIDTH,
                [slot * WIDTH / 5 + 15, 260],
                marker.width,
                &gray_rgb,
            );
        }
        let game = Pixels::read(std::io::Cursor::new(rgb_png(&rgb, WIDTH, HEIGHT))).unwrap();
        let mut cards = [None, None, Some(Color::Buster), Some(Color::Arts), None];
        assert_eq!(
            exclude_disabled(&game, &mut cards).unwrap(),
            [false, true, false, true, false]
        );
        assert_eq!(cards, [None, None, Some(Color::Buster), None, None]);
    }

    #[test]
    fn archived_restrictions_only_disable_marked_slots() {
        let fixtures = Path::new(
            ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/battle/cards",
        );
        for (file, expected) in [
            ("cn_command_seal.png", [false, true, false, true, false]),
            ("cn_command_sleep.png", [true, true, false, true, false]),
            ("cn_command_mixed_crit.png", [false; 5]),
            ("cn_command_merlin_buff.png", [false; 5]),
            ("jp_command.png", [false; 5]),
            ("jp_command_morgan.png", [false; 5]),
        ] {
            let game = Pixels::read(File::open(fixtures.join(file)).unwrap()).unwrap();
            let mut cards = [Some(Color::Arts); 5];
            let disabled = exclude_disabled(&game, &mut cards).unwrap();
            assert_eq!(disabled, expected, "{file}");
            assert_eq!(
                cards,
                expected.map(|blocked| (!blocked).then_some(Color::Arts)),
                "{file}"
            );
        }
    }

    fn rgb_png(rgb: &[u8], w: usize, h: usize) -> Vec<u8> {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(rgb)
            .unwrap();
        png
    }

    fn paint(rgb: &mut [u8], width: usize, at: [usize; 2], crop_width: usize, crop: &[u8]) {
        let [x, y] = at;
        for (row, values) in crop.chunks_exact(crop_width * 3).enumerate() {
            let start = ((y + row) * width + x) * 3;
            rgb[start..start + values.len()].copy_from_slice(values);
        }
    }

    #[test]
    fn saved_cards_distinguish_affinity_and_keep_disabled_slots_unclassified() {
        use crate::{
            catalog::{self, Catalog},
            config::parse_for_inspect,
            native_vision::LiveReader,
            vision::Frame,
        };
        use std::{fs, io::Cursor};

        let root = Path::new(
            ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/battle/cards",
        );
        let png = fs::read(root.join("jp_command_morgan.png")).unwrap();
        let (info, bytes) = decode(Cursor::new(&png)).unwrap();
        let game = Pixels::from_decoded(&info, &bytes).unwrap();
        let viewport = Rect(0, 0, game.width, game.height);
        let rgb = Pixels::rgb(&info, &bytes, viewport, [697, 392]).unwrap();
        let weak = Pixels::resize_rgb(&rgb, 697, Rect(239, 199, 24, 12), [66, 33]);
        let local = tempfile::tempdir().unwrap();
        let templates = local.path().join("templates");
        fs::create_dir(&templates).unwrap();
        fs::write(local.path().join("catalog.json"), r#"{"parties":{}}"#).unwrap();
        let yaml = "version: 1\nquest: q\nparty: p\nruns: 1\nsupport: {}\nturns: []";
        let default = catalog::resolve(&parse_for_inspect(yaml).unwrap(), local.path()).unwrap();
        assert!(!default.track_card_affinities);
        let quest = parse_for_inspect(&format!(
            "{yaml}\ncard_priority: [WB, WA, WQ, B, A, Q, RB, RA, RQ]"
        ))
        .unwrap();
        let weak_path = templates.join("card-affinity-weak.png");
        fs::write(&weak_path, rgb_png(&weak, 66, 33)).unwrap();
        let resist: Vec<_> = weak
            .chunks_exact(3)
            .rev()
            .flat_map(|p| [p[1], p[2], p[0]])
            .collect();
        let resist_path = templates.join("card-affinity-resist.png");
        assert!(catalog::resolve(&quest, local.path()).is_err());
        fs::write(&resist_path, rgb_png(&resist, 66, 33)).unwrap();
        let catalog = catalog::resolve(&quest, local.path()).unwrap();
        let mut reader = LiveReader::default();
        let out = reader
            .observe(
                &Frame {
                    id: 1,
                    png,
                    ..Default::default()
                },
                &catalog,
            )
            .unwrap();
        assert_eq!(out.screen, "cards");
        assert_eq!(
            out.card_affinities,
            [
                Some(Affinity::Normal),
                Some(Affinity::Weak),
                Some(Affinity::Weak),
                Some(Affinity::Weak),
                Some(Affinity::Weak),
            ]
        );
        let mut occluded = Pixels::resize_rgb(&rgb, 697, Rect(0, 0, 697, 392), [1920, 1080]);
        let cover = [70, 160, 204].repeat(194 * 204);
        paint(&mut occluded, 1920, [605, 438], 194, &cover);
        let occluded = reader
            .observe(
                &Frame {
                    id: 2,
                    png: rgb_png(&occluded, 1920, 1080),
                    ..Default::default()
                },
                &catalog,
            )
            .unwrap();
        assert_eq!(occluded.screen, "cards");
        assert_eq!(occluded.cards, out.cards);
        assert_eq!(occluded.card_affinities[1], None);

        let png = fs::read(root.join("jp_command.png")).unwrap();
        let mut frame = Frame {
            id: 3,
            png,
            ..Default::default()
        };
        let neutral = reader.observe(&frame, &catalog).unwrap();
        assert_eq!(neutral.screen, "cards");
        assert_eq!(neutral.card_affinities, [Some(Affinity::Normal); 5]);

        let (info, bytes) = decode(Cursor::new(&frame.png)).unwrap();
        let viewport = Rect(0, 0, info.width as usize, info.height as usize);
        let mut rgb = Pixels::rgb(&info, &bytes, viewport, [1920, 1080]).unwrap();
        paint(&mut rgb, 1920, [658, 549], 66, &resist);
        frame.id = 4;
        frame.png = rgb_png(&rgb, 1920, 1080);
        let marked = reader.observe(&frame, &catalog).unwrap();
        assert_eq!(marked.screen, "cards");
        assert_eq!(marked.cards, neutral.cards);
        assert_eq!(
            marked.card_affinities,
            [
                Some(Affinity::Normal),
                Some(Affinity::Resist),
                Some(Affinity::Normal),
                Some(Affinity::Normal),
                Some(Affinity::Normal),
            ]
        );

        let markers = AffinityMarkers::open(&templates).unwrap();
        let (info, bytes) = decode(Cursor::new(&frame.png)).unwrap();
        let rgb = Pixels::rgb(&info, &bytes, Rect(0, 0, 1920, 1080), [697, 392]).unwrap();
        let mut suits = marked.cards;
        suits[1] = None;
        assert_eq!(markers.read(&rgb, &suits)[1], None);

        let mut conflicting = Pixels::resize_rgb(&rgb, 697, Rect(0, 0, 697, 392), [1920, 1080]);
        paint(&mut conflicting, 1920, [658, 477], 66, &weak);
        frame.id = 5;
        frame.png = rgb_png(&conflicting, 1920, 1080);
        let ambiguous = reader.observe(&frame, &catalog).unwrap();
        assert_eq!(ambiguous.card_affinities[1], None);

        fs::write(
            templates.join("preview.json"),
            r#"{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":98,"master":98,"cards":86}}"#,
        ).unwrap();
        let button = Pixels::resize_rgb(&rgb, 697, Rect(631, 345, 45, 30), [45, 30]);
        fs::write(
            templates.join("preview-cards.png"),
            rgb_png(&button, 45, 30),
        )
        .unwrap();
        for n in 1..=2 {
            let selects: Vec<_> = (0..66 * 33)
                .flat_map(|i| {
                    let v = if i % (19 + n) < 7 { 255 } else { 0 };
                    [v; 3]
                })
                .collect();
            fs::write(
                templates.join(format!("selected-{n}.png")),
                rgb_png(&selects, 66, 33),
            )
            .unwrap();
        }
        let mut padded = vec![0; 868 * 440 * 3];
        paint(&mut padded, 868, [86, 39], 697, &rgb);
        frame.id = 6;
        frame.png = rgb_png(&padded, 868, 440);
        let mirrored = Catalog {
            mirrored: true,
            ..catalog
        };
        let observed = reader.observe(&frame, &mirrored).unwrap();
        assert_eq!(observed.screen, "cards");
        assert_eq!(observed.card_affinities, marked.card_affinities);
    }

    #[test]
    #[ignore = "requires local JP battle captures"]
    fn saved_np_marker_confirms_buster_only_in_its_ready_slot() {
        use crate::{catalog::Catalog, native_vision::live::LiveReader, vision::Frame};
        use std::{fs, io::Cursor};

        let local = Path::new(&std::env::var_os("FGO_FACE_FRAMES").unwrap())
            .canonicalize()
            .unwrap();
        let templates = tempfile::tempdir().unwrap();
        for entry in fs::read_dir(local.join("templates-karna")).unwrap() {
            let entry = entry.unwrap();
            std::os::unix::fs::symlink(entry.path(), templates.path().join(entry.file_name()))
                .unwrap();
        }
        let png = fs::read(local.join("verify2/k-cards.png")).unwrap();
        let (info, bytes) = decode(Cursor::new(&png)).unwrap();
        let scale = info.width as usize / 868;
        let marker = Pixels::rgb(
            &info,
            &bytes,
            Rect(336 * scale, 161 * scale, 24 * scale, 40 * scale),
            [66, 110],
        )
        .unwrap();
        for name in ["np-1-buster.png", "np-1-arts.png", "np-2-buster.png"] {
            let file = File::create(templates.path().join(name)).unwrap();
            let mut encoder = png::Encoder::new(file, 66, 110);
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&marker)
                .unwrap();
        }
        let catalog = Catalog {
            mirrored: true,
            track_np_colors: true,
            templates: templates.path().to_owned(),
            ..Default::default()
        };
        let mut reader = LiveReader::default();
        let out = reader
            .observe(
                &Frame {
                    id: 1,
                    png,
                    ..Default::default()
                },
                &catalog,
            )
            .unwrap();
        assert_eq!(out.nps, vec![1, 3]);
        assert_eq!(out.np_colors, [Some(Color::Buster), None, None]);
        let png = fs::read(local.join("verify2/k-np3.png")).unwrap();
        let out = reader
            .observe(
                &Frame {
                    id: 2,
                    png,
                    ..Default::default()
                },
                &catalog,
            )
            .unwrap();
        assert_eq!(out.picks, 1);
        assert_eq!(out.selected_widgets, Some([Some(CardWidget::Np(3)), None]));
        assert_eq!(out.np_colors, [Some(Color::Buster), None, None]);
    }

    #[test]
    fn np_color_floor_preserves_conflicting_color_candidates() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path();
        let (left, width, height) = (86, 868, 440);
        let encode_color = |channel: usize, salt| {
            let mut state: u32 = salt;
            let shades: Vec<_> = (0..12 * 11)
                .map(|_| {
                    state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                    15 + (state >> 25) as u8
                })
                .collect();
            (0..90 * 66)
                .flat_map(|i| {
                    let shade = shades[(i / 90 / 6) * 12 + (i % 90 / 8)];
                    let mut pixel = [shade; 3];
                    pixel[channel] = shade + 100;
                    pixel
                })
                .collect::<Vec<_>>()
        };
        let mut rgb = vec![20; width * height * 3];
        let mut render = |color, channel, x, modifier: bool| {
            let marker = encode_color(channel, (channel + 1) as u32);
            let file = File::create(path.join(format!("np-2-{color}.png"))).unwrap();
            let mut encoder = png::Encoder::new(file, 90, 66);
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&marker)
                .unwrap();
            let [w, h] = template_size(90, 66);
            let texture: Vec<_> = marker
                .chunks_exact(3)
                .map(|pixel| pixel[(channel + 1) % 3])
                .collect();
            let intensity = Pixels::from_decoded(
                &png::OutputInfo {
                    width: 90,
                    height: 66,
                    color_type: png::ColorType::Grayscale,
                    bit_depth: png::BitDepth::Eight,
                    line_size: 90,
                },
                &texture,
            )
            .unwrap()
            .resize_area(w, h);
            let mut rendered: Vec<_> = intensity
                .bytes()
                .iter()
                .flat_map(|&value| {
                    let mut pixel = [value; 3];
                    pixel[channel] = value + 100;
                    pixel
                })
                .collect();
            if modifier {
                for i in [31, 47, 99, 181, 260, 303, 460, 530, 615, 700] {
                    let pixel = &mut rendered[i * 3..][..3];
                    let base = pixel[(channel + 1) % 3];
                    for tone in pixel {
                        *tone = if base > 75 { *tone - 70 } else { *tone + 70 };
                    }
                }
            }
            for (row, pixels) in rendered.chunks_exact(w * 3).enumerate() {
                let start = ((39 + 77 + row) * width + left + x) * 3;
                rgb[start..start + pixels.len()].copy_from_slice(pixels);
            }
        };
        render("buster", 0, 303, true);
        render("arts", 2, 353, false);
        let info = png::OutputInfo {
            width: width as u32,
            height: height as u32,
            color_type: png::ColorType::Rgb,
            bit_depth: png::BitDepth::Eight,
            line_size: width * 3,
        };
        let frame = Pixels::from_decoded(&info, &rgb)
            .unwrap()
            .patch(Rect(left, 39, 697, 392))
            .unwrap();
        let strict = crate::config::parse("version: 1\nquest: q\nparty: p\nruns: 1\nsupport: {}\nmirrored: true\nturns: [{wave: 1, actions: []}]\nsimilarity: {np_card_type: 99}").unwrap().similarity;
        let reads = |similarity| np_colors(&frame, &rgb, left, path, &[2], similarity)[1];
        assert_eq!(reads(Default::default()), None);
        assert_eq!(reads(strict), None);
        let buster = path.join("np-2-buster.png");
        let marker = std::fs::read(&buster).unwrap();
        std::fs::remove_file(&buster).unwrap();
        assert_eq!(reads(strict), Some(Color::Arts));
        std::fs::write(buster, marker).unwrap();
        std::fs::remove_file(path.join("np-2-arts.png")).unwrap();
        assert_eq!(reads(Default::default()), Some(Color::Buster));
        assert_eq!(reads(strict), None);
    }

    #[test]
    fn selection_badges_must_be_unique_and_centered_on_a_widget() {
        let dir = tempfile::tempdir().unwrap();
        let markers: Vec<_> = [17u64, 47]
            .into_iter()
            .enumerate()
            .map(|(index, seed)| {
                let rgb: Vec<_> = (0..22 * 22)
                    .scan(seed, |state, _| {
                        *state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                        Some((*state >> 56) as u8)
                    })
                    .flat_map(|pixel| [pixel; 3])
                    .collect();
                let marker = Pixels::resize_rgb(&rgb, 22, Rect(0, 0, 22, 22), [61, 61]);
                let png = rgb_png(&marker, 61, 61);
                std::fs::write(dir.path().join(format!("selected-{}.png", index + 1)), &png)
                    .unwrap();
                let marker = Pixels::read(std::io::Cursor::new(png))
                    .unwrap()
                    .resize_area(22, 22);
                marker
                    .bytes()
                    .iter()
                    .flat_map(|&pixel| [pixel; 3])
                    .collect::<Vec<_>>()
            })
            .collect();
        let observe = |positions: &[(usize, [usize; 2])]| {
            let mut rgb = vec![40; 697 * 392 * 3];
            for &(index, [x, y]) in positions {
                paint(&mut rgb, 697, [x - 11, y - 11], 22, &markers[index]);
            }
            let png = rgb_png(&rgb, 697, 392);
            let pixels = Pixels::read(std::io::Cursor::new(png)).unwrap();
            selection(&pixels, dir.path(), Default::default()).unwrap()
        };
        let selected = observe(&[(0, [632, 260]), (1, [222, 96])]);
        assert_eq!(selected.count, 2);
        assert_eq!(
            selected.widgets,
            [Some(CardWidget::Face(5)), Some(CardWidget::Np(1))]
        );

        let between_rows = observe(&[(0, [222, 165])]);
        assert_eq!(between_rows.count, 1);
        assert_eq!(between_rows.widgets, [None, None]);

        let duplicate = observe(&[(0, [211, 260]), (0, [632, 260])]);
        assert_eq!(duplicate.count, 1);
        assert_eq!(duplicate.widgets, [None, None]);

        let only_second = observe(&[(1, [351, 260])]);
        assert_eq!(only_second.count, 2);
        assert_eq!(only_second.widgets, [None, Some(CardWidget::Face(3))]);
    }

    #[test]
    fn absent_selection_templates_do_not_imply_zero_picks() {
        let dir = tempfile::tempdir().unwrap();
        let path = Path::new(ASSETS).join("command_icon_q.png");
        let frame = Pixels::read(File::open(path).unwrap()).unwrap();
        assert!(selection(&frame, dir.path(), Default::default()).is_err());
    }
}
