use super::pixels::{Pixels, Rect};

use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

// Only grayscale counter OCR may reuse an inference. Geometry, screen,
// confidence agreement, parsers, balance and debit checks still run per frame.
#[derive(Default)]
pub(super) struct Readings(Vec<Reading>);
struct Reading {
    width: usize,
    scale: usize,
    strip: Vec<u8>,
    text: String,
    measured: Instant,
}

#[derive(Default)]
struct Pass {
    previous: Readings,
    current: Readings,
}

impl Pass {
    fn recognize(
        &mut self,
        width: usize,
        strip: &[u8],
        scale: usize,
        now: Instant,
        infer: impl FnOnce() -> Option<String>,
    ) -> Option<String> {
        if strip.len() > 8192 || self.current.0.len() >= 32 {
            return infer();
        }
        let position = self.previous.0.iter().position(|r| {
            r.width == width
                && r.scale == scale
                && r.strip == strip
                && now.saturating_duration_since(r.measured) < Duration::from_secs(2)
        });
        let entry = if let Some(idx) = position {
            self.previous.0.swap_remove(idx)
        } else {
            let text = infer()?;
            if text.len() > 256 {
                return Some(text);
            }
            Reading {
                width,
                scale,
                strip: strip.to_vec(),
                text,
                measured: now,
            }
        };
        let text = entry.text.clone();
        self.current.0.push(entry);
        Some(text)
    }
}

// The model is thread-local. Scope the pass to one synchronous recognition,
// and retain the last generation only on the owning LiveReader.
thread_local! {static PASS:RefCell<Option<Pass>>=const{RefCell::new(None)};}

impl Readings {
    pub(super) fn observe<T>(&mut self, f: impl FnOnce() -> T) -> T {
        struct Restore(Option<Pass>);
        impl Drop for Restore {
            fn drop(&mut self) {
                PASS.set(self.0.take());
            }
        }
        let _guard = Restore(PASS.replace(Some(Pass {
            previous: std::mem::take(self),
            current: Self::default(),
        })));
        let result = f();
        *self = PASS.take().unwrap().current;
        result
    }
}

fn read(image: &Pixels, scale: usize) -> Option<String> {
    PASS.with_borrow_mut(|pass| match pass {
        Some(pass) => pass.recognize(image.width, image.bytes(), scale, Instant::now(), || {
            infer(image, scale)
        }),
        None => infer(image, scale),
    })
}

fn infer(image: &Pixels, scale: usize) -> Option<String> {
    if image.width.checked_mul(image.height)? > 100_000 {
        return None;
    }
    let resized = image.resize_cubic(image.width * scale, image.height * scale);
    let mut rgb = Vec::with_capacity(resized.width * resized.height * 3);
    for y in 0..resized.height {
        for x in 0..resized.width {
            rgb.extend([resized.pixel(x, y); 3]);
        }
    }
    let (text, confidence) = super::text::read(
        &rgb,
        resized.width,
        Rect(0, 0, resized.width, resized.height),
    )
    .ok()?;
    (confidence >= 0.95).then_some(text)
}

pub(super) fn concordant<T: PartialEq>(
    image: &Pixels,
    scales: &[usize],
    parse: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    let mut accepted = None;
    let mut agreement = 0;
    for &scale in scales {
        if let Some(value) = read(image, scale).and_then(|text| parse(&text)) {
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
    concordant(image, &[3, 5, 7], count)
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
    concordant(image, scales, |text| parse(&normalize_japanese(text)))
}

pub(super) fn ap(image: &Pixels) -> Option<(u32, u32)> {
    let digits = after_colon(image)?;
    concordant(&digits, &[3, 5, 7], ap_ratio)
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

pub(super) fn ap_ratio(text: &str) -> Option<(u32, u32)> {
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

#[test]
fn exact_counter_pixels_only_reuse_successful_inference_on_next_frame() {
    let mut pass = Pass::default();
    let now = Instant::now();
    let data = [0, 1, 2, 3];
    let measure = || Some("12".to_owned());
    assert_eq!(
        pass.recognize(2, &data, 3, now, measure).as_deref(),
        Some("12")
    );
    assert!(pass.recognize(2, &data, 4, now, || None).is_none());
    pass.previous = std::mem::take(&mut pass.current);
    for (width, strip, scale) in [(2, [0, 1, 2, 4], 3), (1, data, 3), (2, data, 4)] {
        assert!(pass.recognize(width, &strip, scale, now, || None).is_none());
    }
    assert_eq!(
        pass.recognize(2, &data, 3, now, || panic!("duplicate inference"))
            .as_deref(),
        Some("12")
    );
    assert!(pass.recognize(2, &data, 3, now, || None).is_none());
    pass.previous = std::mem::take(&mut pass.current);
    assert!(
        pass.recognize(2, &data, 3, now + Duration::from_secs(2), || None)
            .is_none()
    );
    let mut reader = pass.previous;
    reader.observe(|| assert!(PASS.with_borrow(|p| p.is_some())));
    assert!(reader.0.is_empty());
    assert!(PASS.with_borrow(|p| p.is_none()));
}
