use std::io::Write;
use std::process::{Command, Stdio};

use super::pixels::Pixels;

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
    language: &str,
    whitelist: Option<&str>,
    parse: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    let mut accepted = None;
    let mut agreement = 0;
    for scale in [3, 5, 7] {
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
    concordant(image, "eng", Some("0123456789"), count)
}

pub(super) fn japanese<T: PartialEq>(
    image: &Pixels,
    parse: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    concordant(image, "jpn", None, |text| parse(&normalize_japanese(text)))
}

pub(super) fn ap(image: &Pixels) -> Option<(u32, u32)> {
    concordant(image, "eng", Some("0123456789:/"), ap_ratio)
}

pub(super) fn ap_ratio(text: &str) -> Option<(u32, u32)> {
    let (current, capacity) = text.trim_start_matches(':').split_once('/')?;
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
