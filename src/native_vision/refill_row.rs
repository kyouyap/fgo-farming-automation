//! Mash 8a8ea31, mash_cv/detection/elements.py: dark overlays leave the
//! icon visible. Measure the text band independently of the matched icon.
use super::{Pixels, Rect};

pub(super) fn enabled(image: &Pixels, width: usize, height: usize, center: f64) -> bool {
    if width > image.width || height > image.height || !(0.055..=0.945).contains(&center) {
        return false;
    }
    let x = |p: f64| (width as f64 * p).round() as usize;
    let y = |p: f64| (height as f64 * p).round() as usize;
    let band = Rect(
        x(0.35),
        y(center - 0.055),
        x(0.75) - x(0.35),
        y(center + 0.055) - y(center - 0.055),
    );
    let Some(patch) = image.patch(band) else {
        return false;
    };
    let samples = patch.bytes();
    !samples.is_empty() && samples.iter().filter(|&&v| v < 95).count() * 100 < samples.len() * 55
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, path::Path};
    #[test]
    fn pinned_depleted_blue_row_has_an_icon_but_is_not_selectable() {
        let root = Path::new(
            ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/ap_recovery",
        );
        for (name, blue) in [("jp_disabled_row.png", false), ("cn_enabled_row.png", true)] {
            let frame = Pixels::read(File::open(root.join(name)).unwrap()).unwrap();
            for f in [frame.resize_area(697, 392), frame] {
                let active = |y: f64| enabled(&f, f.width, f.height, y / 392.);
                assert!(active(110.));
                assert_eq!(active(191.), blue);
                assert!(active(271.));
                assert!(!active(0.));
            }
        }
    }
}
