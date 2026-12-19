//! The Wave counter of one battle, compared without reading its digits.
//!
//! FGA's StageTracker compares a fixed counter region at each turn start with
//! the copy taken when the previous stage began. Here the region is where the
//! registered Wave template best fits, and only bright lettering counts, so
//! the scenery behind the translucent band is not a change.
use super::{Pixels, Rect};
use std::sync::Arc;

/// The search area of the Wave digits on the normalized 868x440 mirror.
pub(super) const AREA: Rect = Rect(599, 39, 85, 30);
/// Lettering at or below `LOW` is background. At or above `HIGH` it is full ink.
const LOW: u8 = 120;
const HIGH: u8 = 240;
/// Below this much ink (in full pixels) the counter is not visible.
const MIN_INK: f64 = 6.0;
/// Margin around the fitted template, for digits of another width.
const MARGIN: usize = 2;
/// Default correlation for an unchanged counter. Configuration can only raise it.
pub const SAME: f64 = 0.85;
/// At or below this correlation the counter shows another stage.
pub const CHANGED: f64 = 0.72;

/// Soft copy of the bright lettering inside [`AREA`], with the region of the
/// stage digits when the registered Wave template could be placed.
#[derive(Clone, Debug)]
pub struct StageCounter {
    width: usize,
    height: usize,
    ink: Arc<[u8]>,
    focus: Option<[usize; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageChange {
    Same,
    Changed,
    /// Not visible, a transition, or too close to call.
    Unclear,
}

impl StageCounter {
    /// Build from grayscale pixels of the counter area. `focus` is the digit
    /// region inside it, `[x, y, width, height]`.
    pub fn new(
        width: usize,
        height: usize,
        gray: &[u8],
        focus: Option<[usize; 4]>,
    ) -> Option<Self> {
        if width < 3 || height < 3 || gray.len() != width * height {
            return None;
        }
        let focus =
            focus.filter(|[x, y, w, h]| *w >= 3 && *h >= 3 && x + w <= width && y + h <= height);
        let ink = gray
            .iter()
            .map(|&value| {
                let value = u32::from(value.clamp(LOW, HIGH) - LOW);
                (value * 255 / u32::from(HIGH - LOW)) as u8
            })
            .collect();
        Some(Self {
            width,
            height,
            ink,
            focus,
        })
    }

    /// Read the counter. `fitted` is where the Wave template best fits, in
    /// frame coordinates.
    pub(super) fn read(frame: &Pixels, fitted: Option<Rect>) -> Option<Self> {
        let patch = frame.patch(AREA)?;
        let focus = fitted.and_then(|Rect(x, y, w, h)| {
            let left = x.checked_sub(AREA.0)?.saturating_sub(MARGIN);
            let top = y.checked_sub(AREA.1)?.saturating_sub(MARGIN);
            let right = (x + w - AREA.0 + MARGIN).min(AREA.2);
            let bottom = (y + h - AREA.1 + MARGIN).min(AREA.3);
            (left < right && top < bottom).then_some([left, top, right - left, bottom - top])
        });
        Self::new(patch.width, patch.height, patch.bytes(), focus)
    }

    /// Keep the digit region of the stage this counter is compared with, so
    /// that one fixed region is followed through the battle.
    pub fn with_focus_of(&self, stage: &Self) -> Self {
        Self {
            focus: stage.focus.or(self.focus),
            ..self.clone()
        }
    }

    fn region(&self, focus: Option<[usize; 4]>) -> [usize; 4] {
        focus.unwrap_or([0, 0, self.width, self.height])
    }

    fn ink_in(&self, [x, y, w, h]: [usize; 4]) -> f64 {
        (y..y + h)
            .flat_map(|row| self.ink[row * self.width + x..][..w].iter())
            .map(|&v| f64::from(v))
            .sum::<f64>()
            / 255.0
    }

    pub fn visible(&self) -> bool {
        self.ink_in(self.region(self.focus)) >= MIN_INK
    }

    /// Compare with the copy of the current stage, inside its digit region.
    /// `same` is the configured correlation for an unchanged counter, never
    /// below [`SAME`].
    pub fn compare(&self, stage: &Self, same: f64) -> StageChange {
        let region = stage.region(stage.focus.or(self.focus));
        if (self.width, self.height) != (stage.width, stage.height)
            || self.ink_in(region) < MIN_INK
            || stage.ink_in(region) < MIN_INK
        {
            return StageChange::Unclear;
        }
        let score = self.correlation(stage, region);
        if score >= same.max(SAME) {
            StageChange::Same
        } else if score <= CHANGED {
            StageChange::Changed
        } else {
            StageChange::Unclear
        }
    }

    /// The best normalized correlation within one pixel of displacement.
    fn correlation(&self, other: &Self, [left, top, w, h]: [usize; 4]) -> f64 {
        let (w, h) = (w as isize, h as isize);
        let at = |counter: &Self, x: isize, y: isize| {
            f64::from(counter.ink[(top as isize + y) as usize * counter.width + left + x as usize])
        };
        let mut best = f64::NEG_INFINITY;
        for dy in -1..=1isize {
            for dx in -1..=1isize {
                let (mut n, mut a, mut b, mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
                for y in dy.max(0)..h + dy.min(0) {
                    for x in dx.max(0)..w + dx.min(0) {
                        let u = at(self, x, y);
                        let v = at(other, x - dx, y - dy);
                        n += 1.0;
                        a += u;
                        b += v;
                        aa += u * u;
                        bb += v * v;
                        ab += u * v;
                    }
                }
                let (va, vb) = (aa - a * a / n, bb - b * b / n);
                if va > 0.0 && vb > 0.0 {
                    best = best.max((ab - a * b / n) / (va * vb).sqrt());
                }
            }
        }
        best
    }
}

/// Equal when both show no counter, or when the counters are the same stage.
/// The pre-send comparison therefore refuses a frame whose counter changed.
impl PartialEq for StageCounter {
    fn eq(&self, other: &Self) -> bool {
        match (self.visible(), other.visible()) {
            (false, false) => true,
            (true, true) => self.compare(other, SAME) == StageChange::Same,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A seven-pixel "1" or "3" at column `x`, a slash and a static block.
    fn counter(digit: u8, x: usize, background: u8, focus: Option<[usize; 4]>) -> StageCounter {
        let mut gray = vec![background; 85 * 30];
        let mut ink = |column: usize, row: usize| gray[row * 85 + column] = 250;
        for row in 8..22 {
            match digit {
                1 => ink(x + 3, row),
                _ => ink(x + 6, row),
            }
            ink(x + 12 + (22 - row) / 4, row);
        }
        if digit == 3 {
            for column in x..x + 7 {
                for row in [8, 14, 21] {
                    ink(column, row);
                }
            }
        }
        for column in 40..70 {
            for row in 10..20 {
                ink(column, row);
            }
        }
        StageCounter::new(85, 30, &gray, focus).unwrap()
    }

    #[test]
    fn a_dark_band_is_never_a_stage() {
        let dark = StageCounter::new(85, 30, &[90; 85 * 30], None).unwrap();
        assert!(!dark.visible());
        assert_eq!(dark.compare(&dark, SAME), StageChange::Unclear);
        assert_eq!(dark, dark.clone());
        assert_ne!(dark, counter(1, 4, 40, None));
    }

    #[test]
    fn one_pixel_displacement_and_background_are_the_same_stage() {
        let focus = Some([2, 6, 22, 18]);
        let one = counter(1, 4, 40, focus);
        assert_eq!(
            one.compare(&counter(1, 5, 40, None), SAME),
            StageChange::Same
        );
        assert_eq!(
            one.compare(&counter(1, 4, 110, None), SAME),
            StageChange::Same
        );
        assert_eq!(one, counter(1, 5, 40, None));
        let three = counter(3, 4, 40, None);
        assert_eq!(three.compare(&one, SAME), StageChange::Changed);
        assert_ne!(one, three);
        // A stricter configured similarity can only turn a match into a doubt.
        assert_eq!(
            one.compare(&counter(1, 5, 40, None), 1.01),
            StageChange::Unclear
        );
        assert_eq!(
            one.compare(&counter(1, 5, 40, None), 0.10),
            StageChange::Same
        );
    }

    #[test]
    fn the_stage_region_ignores_static_marks_beside_the_digits() {
        // A wide static block (a chest count) dilutes a change of the digit.
        let (one, three) = (counter(1, 4, 40, None), counter(3, 4, 40, None));
        assert_ne!(three.compare(&one, SAME), StageChange::Changed);
        let focus = Some([2, 6, 22, 18]);
        let one = counter(1, 4, 40, focus);
        assert_eq!(three.compare(&one, SAME), StageChange::Changed);
        // The region of the compared stage is kept for the next copy.
        assert_eq!(three.with_focus_of(&one).focus, focus);
        let outside = StageCounter::new(85, 30, &[40; 85 * 30], Some([80, 0, 10, 10])).unwrap();
        assert_eq!(outside.focus, None);
    }
}
