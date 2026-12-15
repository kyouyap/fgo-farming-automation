//! Card observations on the calibrated JP cards viewport.
//! Mash command card slots and saturation-weighted suit signatures (see THIRD_PARTY_NOTICES).
use super::pixels::{Pixels, Rect, Template, decode};
use crate::config::Color;
use anyhow::{Result, ensure};
use std::{fs::File, path::Path};

const NP_CENTERS: [usize; 3] = [222, 346, 474];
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

pub(super) fn selection(frame: &Pixels, root: &Path) -> Result<(Vec<u8>, u8)> {
    let mut nps = vec![];
    for (i, center) in NP_CENTERS.into_iter().enumerate() {
        for suffix in ["", "-alt", "-1x"] {
            let path = root.join(format!("np-{}{suffix}.png", i + 1));
            if path.is_file()
                && small_template(&path)?
                    .locate(frame, Rect(center - 41, 61, 82, 68), 0.86)
                    .is_some()
            {
                nps.push(i as u8 + 1);
                break;
            }
        }
    }
    let mut picks = 0;
    for number in 1..=2 {
        let template = small_template(&root.join(format!("selected-{number}.png")))?;
        if template.locate(frame, Rect(0, 0, 697, 392), 0.94).is_some() {
            picks = number;
        }
    }
    Ok((nps, picks))
}

pub(super) fn np_colors(
    frame: &Pixels,
    rgb: &[u8],
    left: usize,
    root: &Path,
    ready: &[u8],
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
            (total >= 12 && same * 10 >= total * 9).then_some(color)
        });
        let color = matches.next()?;
        matches.next().is_none().then_some(color)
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

pub(super) fn exclude_disabled(game: &Pixels, cards: &mut [Option<Color>; 5]) -> Result<()> {
    let game = game.resize_area(697, 392);
    for kind in ["seal_a", "seal_b", "seal_q", "sleep", "stun"] {
        let original = Pixels::read(File::open(
            Path::new(ASSETS).join(format!("command_{kind}.png")),
        )?)?;
        let Some(mark) = Template::new(&original.resize_area(
            (original.width * 697 + 1280) / 2560,
            (original.height * 697 + 1280) / 2560,
        )) else {
            anyhow::bail!("invalid card restriction template")
        };
        for (slot, card) in cards.iter_mut().enumerate() {
            if card.is_some()
                && mark
                    .locate(&game, Rect(slot * 697 / 5, 241, 72, 78), 0.70)
                    .is_some()
            {
                *card = None;
            }
        }
    }
    Ok(())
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
        assert_eq!(out.np_colors, [Some(Color::Buster), None, None]);
    }

    #[test]
    fn absent_selection_templates_do_not_imply_zero_picks() {
        let dir = tempfile::tempdir().unwrap();
        let path = Path::new(ASSETS).join("command_icon_q.png");
        let frame = Pixels::read(File::open(path).unwrap()).unwrap();
        assert!(selection(&frame, dir.path()).is_err());
    }
}
