use std::io::Write;
use std::process::{Command, Stdio};

use super::pixels::{Pixels, Rect};

fn read(image: &Pixels, language: &str, whitelist: Option<&str>, scale: usize) -> Option<String> {
    let mut command = Command::new("tesseract");
    command.args(["stdin", "stdout", "-l", language, "--psm", "7"]);
    if let Some(whitelist) = whitelist {
        command.args(["-c", &format!("tessedit_char_whitelist={whitelist}")]);
    }
    let mut child = command
        .arg("tsv")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let written = child.stdin.take()?.write_all(&image.pgm(scale)).is_ok();
    let output = child.wait_with_output().ok()?;
    if !written || !output.status.success() {
        return None;
    }
    let mut words = String::new();
    for line in std::str::from_utf8(&output.stdout).ok()?.lines() {
        let columns: Vec<_> = line.split('\t').collect();
        if columns.len() == 12 && columns[0] == "5" {
            if columns[10].parse::<f64>().ok()? < 85.0 {
                return None;
            }
            words.push_str(columns[11]);
        }
    }
    (!words.is_empty()).then_some(words)
}

fn concordant<T: PartialEq>(
    image: &Pixels,
    scales: &[usize],
    language: &str,
    whitelist: Option<&str>,
    parse: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    let mut accepted = None;
    let mut agreement = 0;
    for &scale in scales {
        if let Some(value) = read(image, language, whitelist, scale).and_then(|text| parse(&text)) {
            if accepted.as_ref().is_some_and(|previous| previous != &value) {
                return None;
            }
            accepted = Some(value);
            agreement += 1;
        }
    }
    if agreement >= 2 { accepted } else { None }
}

pub(super) fn number(image: &Pixels) -> Option<u32> {
    concordant(image, &[3, 5, 7], "eng", Some("0123456789"), count)
}

pub(super) fn japanese<T: PartialEq>(
    image: &Pixels,
    parse: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    japanese_at_scales(image, &[3, 5, 7], parse)
}

pub(super) fn japanese_at_scales<T: PartialEq>(
    image: &Pixels,
    scales: &[usize],
    parse: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    concordant(image, scales, "jpn", None, |text| {
        parse(&normalize_japanese(text))
    })
}

pub(super) fn ap(image: &Pixels) -> Option<(u32, u32)> {
    let digits = after_colon(image)?;
    concordant(&digits, &[3, 5, 7], "eng", Some("0123456789/"), ap_ratio)
}

fn after_colon(image: &Pixels) -> Option<Pixels> {
    const LIGHT: u8 = 155;
    let blank = |x| (0..image.height).all(|y| image.pixel(x, y) < LIGHT);
    let mut separator = None;
    for x in 4..40.min(image.width.checked_sub(8)?) {
        if blank(x) || !(x - 4..x).all(blank) {
            continue;
        }
        let end = (x + 1..=x + 3).find(|&column| blank(column));
        let Some(end) = end.filter(|&end| (end..end + 4).all(blank)) else {
            continue;
        };
        let mut dots = 0;
        let mut inside_dot = false;
        let mut height = 0;
        for y in 0..image.height {
            let lit = (x..end).any(|column| image.pixel(column, y) >= LIGHT);
            if lit && !inside_dot {
                dots += 1;
            }
            height += usize::from(lit);
            inside_dot = lit;
        }
        if dots == 2 && (4..=6).contains(&height) {
            if separator.is_some() {
                return None;
            }
            separator = Some(end);
        }
    }
    let start = separator? + 2;
    image.patch(Rect(start, 0, image.width - start, image.height))
}

fn ap_ratio(text: &str) -> Option<(u32, u32)> {
    let (current, capacity) = text.split_once('/')?;
    if capacity.starts_with('0') || capacity.len() > 3 || current.len() > 4 {
        return None;
    }
    Some((count(current)?, count(capacity)?))
}

pub(super) fn count(text: &str) -> Option<u32> {
    if !(1..=5).contains(&text.len()) || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn normalize_japanese(text: &str) -> String {
    let mut normalized = String::new();
    for character in text.chars() {
        match character {
            '①'..='⑳' => {
                normalized.push_str(&(u32::from(character) - u32::from('①') + 1).to_string())
            }
            '０'..='９' => normalized.push(
                char::from_u32(u32::from(character) - u32::from('０') + u32::from('0')).unwrap(),
            ),
            '：' => normalized.push(':'),
            _ => normalized.push(character),
        }
    }
    normalized
}

#[test]
fn ap_reading_preserves_the_denominator() {
    assert_eq!(ap_ratio("37/160"), Some((37, 160)));
    for bad in ["37/", "37/0", "37/016", "37/16O", "37/160/5"] {
        assert!(ap_ratio(bad).is_none());
    }
}

#[test]
fn ap_crop_requires_one_colon_and_preserves_the_digits() {
    let field = |colons: &[usize]| {
        let mut data = [0; 56 * 20];
        for &x in colons {
            for y in [5, 6, 11, 12] {
                data[y * 56 + x..][..2].fill(255);
            }
        }
        for y in 4..16 {
            data[y * 56 + 37..][..3].fill(255);
        }
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 56, 20);
        encoder.set_color(png::ColorType::Grayscale);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&data)
            .unwrap();
        Pixels::read(std::io::Cursor::new(bytes)).unwrap()
    };

    for colon in [10, 16] {
        let digits = after_colon(&field(&[colon])).unwrap();
        assert_eq!(digits.pixel(0, 5), 0);
        assert_eq!(digits.pixel(37 - (colon + 4), 5), 255);
    }
    assert!(after_colon(&field(&[])).is_none());
    assert!(after_colon(&field(&[10, 16])).is_none());
}
