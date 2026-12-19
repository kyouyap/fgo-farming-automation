//! Read the HUD while FGO removes the opaque background for an animation.
use super::{Pixels, Rect, Template, text};
use std::{
    fs::{self, File},
    path::Path,
};

fn reference(path: &Path) -> Option<Pixels> {
    Pixels::read(File::open(path).ok()?).ok()
}

fn matches(game: &Pixels, area: Rect, image: &Pixels, threshold: f64) -> bool {
    Template::new(image).is_some_and(|needle| needle.locate(game, area, threshold).is_some())
}

pub(super) fn cleared(frame: &Pixels, root: &Path) -> bool {
    let path = root.join("preview-enemy-zero.png");
    let Some(image) = reference(&path) else {
        return false;
    };
    if (image.width, image.height) != (104, 18) {
        return false;
    }
    let Some(strip) = frame.patch(Rect(568, 62, 104, 18)) else {
        return false;
    };
    let difference = |x: usize, w: usize| {
        (0..18)
            .map(|y| {
                (x..x + w)
                    .map(|i| usize::from(image.pixel(i, y).abs_diff(strip.pixel(i, y))))
                    .sum::<usize>()
            })
            .sum::<usize>()
    };
    let zero = Rect(76, 0, 15, 18);
    difference(0, 104) < 10 * 104 * 18
        && difference(76, 15) < 7 * 15 * 18
        && matches(&strip, zero, &image.patch(zero).unwrap(), 0.96)
}

fn glyph(
    frame: &Pixels,
    root: &Path,
    key: &str,
    y: usize,
    cutoffs: [u8; 2],
    threshold: f64,
    similarity: crate::config::Similarity,
) -> Option<u32> {
    let strip = frame.patch(Rect(600, y, 86, 30))?;
    let prefix = format!("preview-{key}-");
    let mut found = None;
    let mut strongest = 0.0f64;
    for entry in fs::read_dir(root).ok()? {
        let path = entry.ok()?.path();
        let Some(digits) = path
            .file_name()?
            .to_str()?
            .strip_prefix(&prefix)
            .and_then(|s| s.strip_suffix(".png"))
        else {
            continue;
        };
        let digits = digits.strip_suffix("-2x").unwrap_or(digits);
        let Ok(value) = digits.parse::<u8>() else {
            continue;
        };
        if value == 0 || digits != value.to_string() {
            continue;
        }
        let image = reference(&path)?;
        let best = cutoffs
            .into_iter()
            .filter_map(|cut| {
                let binary = |p| if p > cut { 255 } else { 0 };
                Template::new(&image.map(binary))?
                    .locate(&strip.map(binary), Rect(0, 0, 86, 30), threshold)
                    .map(|hit| hit.score)
            })
            .max_by(f64::total_cmp);
        if let Some(score) = best {
            if found.is_some_and(|old| old != value) {
                return None;
            }
            found = Some(value);
            strongest = strongest.max(score);
        }
    }
    found
        .filter(|_| strongest >= similarity.stage_counter(threshold))
        .map(u32::from)
}

// A locally registered label is part of the party digest. Older source
// checkouts can still use the pinned reference without bundling it.
fn skill_label(root: &Path, legacy: &Path) -> Option<Pixels> {
    use sha2::{Digest, Sha256};
    let path = root.join("preview-skill-level.png");
    let label = if path.try_exists().ok()? {
        reference(&path)?
    } else {
        let bytes = fs::read(legacy).ok()?;
        if format!("{:x}", Sha256::digest(&bytes))
            != "3ef2ce8d34a0c10d79a613c1d754d9522a138c5a0b57465d2b49ebf57804b776"
        {
            return None;
        }
        Pixels::read(std::io::Cursor::new(bytes)).ok()?
    };
    ((label.width, label.height) == (30, 19)).then_some(label)
}

pub(super) fn skill(
    frame: &Pixels,
    root: &Path,
    similarity: crate::config::Similarity,
) -> Option<(u8, u32)> {
    let label = skill_label(root, Path::new("vision/skill-level.png"))?;
    // Normalize the white level lettering independently from the rapidly
    // changing scene behind the translucent skill banner.
    let area = Rect(390, 318, 290, 43);
    let banner = frame.patch(area)?;
    let label = Template::new(&label.map(|p| if p > 128 { 255 } else { 0 }))?;
    let have_banner = [145, 175].into_iter().any(|cut| {
        let mask = banner.map(|p| if p > cut { 255 } else { 0 });
        label.locate(&mask, Rect(0, 0, area.2, area.3), 0.88).is_some()
    });
    if !have_banner { return None; }
    let wave = glyph(frame, root, "wave", 39, [145, 155], 0.93, similarity)?;
    let turn = glyph(frame, root, "turn", 76, [145, 135], 0.85, similarity)?;
    (wave <= turn).then_some((wave as u8, turn))
}

pub(super) fn later_turn(
    frame: &Pixels,
    rgb: &[u8],
    root: &Path,
    similarity: crate::config::Similarity,
) -> Option<u32> {
    let hud = ["", "-2x"].iter().any(|suffix| {
        reference(&root.join(format!("preview-hud{suffix}.png")))
            .and_then(|p| p.patch(Rect(0, 0, 37, 44)))
            .and_then(|image| Template::new(&image))
            .and_then(|template| template.locate(frame, Rect(566, 44, 46, 52), 0.94))
            .is_some_and(|hit| hit.score >= similarity.stage_counter(0.94))
    });
    if !hud {
        return None;
    }
    let read = |rect| {
        let (text, confidence) = text::read(rgb, 868, rect).ok()?;
        let digits = text.strip_suffix("ターン")?;
        if confidence < similarity.stage_counter(0.98) as f32
            || digits.starts_with('0')
            || digits.len() > 3
        {
            return None;
        }
        digits.parse::<u32>().ok().filter(|n| *n > 1)
    };
    let a = read(Rect(618, 80, 57, 19))?;
    (Some(a) == read(Rect(618, 82, 57, 16))).then_some(a)
}

pub(super) fn cooldown(frame: &Pixels, root: &Path) -> bool {
    let Some(area) = frame.patch(Rect(730, 230, 72, 29)) else {
        return false;
    };
    let edge = |p: &Pixels, x: usize, y: usize| {
        i32::from(p.pixel(x - 1, y))
            + i32::from(p.pixel(x + 1, y))
            + i32::from(p.pixel(x, y - 1))
            + i32::from(p.pixel(x, y + 1))
            - 4 * i32::from(p.pixel(x, y))
    };
    ["", "-2x", "-1x"].iter().any(|suffix| {
        let Some(image) = reference(&root.join(format!("preview-master-slot1-spent{suffix}.png")))
        else {
            return false;
        };
        if (image.width, image.height) != (54, 19) {
            return false;
        }
        let score = |dx: usize, dy: usize, start: usize, end: usize| {
            let (mut a, mut b, mut aa, mut bb, mut ab, mut n) = (0., 0., 0., 0., 0., 0.);
            for y in 0usize..13 {
                for x in start..end {
                    let u = f64::from(edge(&image, 5 + x, 3 + y));
                    let v = f64::from(edge(&area, dx + x, dy + y));
                    a += u;
                    b += v;
                    aa += u * u;
                    bb += v * v;
                    ab += u * v;
                    n += 1.;
                }
            }
            (ab - a * b / n) / ((aa - a * a / n) * (bb - b * b / n)).sqrt()
        };
        (1..16).any(|dy| {
            (1..28).any(|dx| {
                let whole = score(dx, dy, 0, 44);
                whole >= 0.84 || (whole >= 0.78 && score(dx, dy, 17, 31) >= 0.90)
            })
        })
    })
}

#[test]
fn skill_label_is_optional_and_never_falls_back_over_a_broken_registration() {
    let tmp = tempfile::tempdir().unwrap();
    let legacy = Path::new("vision/skill-level.png");
    let registration = tmp.path().join("preview-skill-level.png");
    let absent = tmp.path().join("absent");
    assert!(skill_label(tmp.path(), &absent).is_none());
    assert!(skill_label(tmp.path(), legacy).is_some());
    let mut bytes = fs::read(legacy).unwrap();
    bytes.push(0);
    fs::write(&absent, bytes).unwrap();
    assert!(skill_label(tmp.path(), &absent).is_none());
    fs::write(&registration, b"broken").unwrap();
    assert!(skill_label(tmp.path(), legacy).is_none());
    fs::copy(legacy, &registration).unwrap();
    assert!(skill_label(tmp.path(), &absent).is_some());
}
