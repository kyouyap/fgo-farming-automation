use super::{Pixels, Rect, Template};
use crate::{config::PARTY_SLOTS, vision::PartySelection};
use anyhow::{Context, Result, ensure};
use std::{fmt, fs::File, path::Path};

const VIEW_WIDTH: usize = 697;
const VIEW_HEIGHT: usize = 392;
const DOT_Y: usize = 27;
const CROP_SIZE: usize = 9;
const SEARCH_RADIUS: usize = 6;
const MIN_SCORE: f64 = 0.92;

pub struct Reader {
    target: u8,
    on: Template,
    off: Template,
}

impl fmt::Debug for Reader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PartySelection")
            .field("target", &self.target)
            .finish_non_exhaustive()
    }
}

fn center_x(slot: u8) -> usize {
    // The 15 evenly spaced selectors sit above the party name.
    ((930 + 50 * (usize::from(slot) - 1)) * VIEW_WIDTH + 1280) / 2560
}

pub(crate) fn point(slot: u8) -> Option<[f64; 2]> {
    (1..=PARTY_SLOTS).contains(&slot).then(|| {
        [
            center_x(slot) as f64 / VIEW_WIDTH as f64,
            DOT_Y as f64 / VIEW_HEIGHT as f64,
        ]
    })
}

impl Reader {
    pub(crate) fn open(root: &Path, target: u8) -> Result<Self> {
        let read = |state| -> Result<(Pixels, Template)> {
            let path = root.join(format!("party-selector-{state}.png"));
            let image =
                Pixels::read(File::open(&path).with_context(|| path.display().to_string())?)?;
            ensure!(
                (image.width, image.height) == (CROP_SIZE, CROP_SIZE),
                "編成ドットの手本は9×9pxが必要です {}",
                path.display()
            );
            let template = Template::new(&image).with_context(|| {
                format!("編成ドットの手本に特徴がありません {}", path.display())
            })?;
            Ok((image, template))
        };
        let (on_image, on) = read("on")?;
        let (off_image, off) = read("off")?;
        let area = Rect(0, 0, CROP_SIZE, CROP_SIZE);
        ensure!(
            on.locate(&off_image, area, MIN_SCORE).is_none()
                && off.locate(&on_image, area, MIN_SCORE).is_none(),
            "選択済みと未選択の編成ドットを区別できません"
        );
        Ok(Self { target, on, off })
    }

    pub(super) fn observe(&self, image: &Pixels) -> Option<PartySelection> {
        let mut current = None;
        for slot in 1..=PARTY_SLOTS {
            let side = 2 * SEARCH_RADIUS + 1;
            let area = Rect(
                center_x(slot) - SEARCH_RADIUS,
                DOT_Y - SEARCH_RADIUS,
                side,
                side,
            );
            let on = self.on.locate(image, area, MIN_SCORE).is_some();
            let off = self.off.locate(image, area, MIN_SCORE).is_some();
            match (on, off) {
                (true, false) if current.is_none() => current = Some(slot),
                (false, true) => {}
                _ => return None,
            }
        }
        Some(PartySelection {
            current: current?,
            target: self.target,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn grayscale(width: usize, height: usize, values: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width as u32, height as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(values)
            .unwrap();
        bytes
    }

    #[test]
    fn detects_the_pinned_jp_party_selector_and_rejects_incomplete_or_ambiguous_rows() {
        let fixture =
            ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/team/confirm.png";
        let game = Pixels::read(File::open(fixture).unwrap())
            .unwrap()
            .resize_area(VIEW_WIDTH, VIEW_HEIGHT);
        let temp = tempfile::tempdir().unwrap();
        let copy = |selection: u8, state| {
            let x = center_x(selection) - CROP_SIZE / 2;
            let y = DOT_Y - CROP_SIZE / 2;
            let data: Vec<_> = (y..y + CROP_SIZE)
                .flat_map(|y| (x..x + CROP_SIZE).map(move |x| (x, y)))
                .map(|(x, y)| game.pixel(x, y))
                .collect();
            std::fs::write(
                temp.path().join(format!("party-selector-{state}.png")),
                grayscale(CROP_SIZE, CROP_SIZE, &data),
            )
            .unwrap();
        };
        copy(1, "on");
        copy(5, "off");
        let reader = Reader::open(temp.path(), 3).unwrap();
        assert_eq!(
            reader.observe(&game),
            Some(PartySelection {
                current: 1,
                target: 3
            })
        );

        let altered = |replacements: &[(u8, Option<u8>)]| {
            let mut full: Vec<_> = (0..VIEW_HEIGHT)
                .flat_map(|y| (0..VIEW_WIDTH).map(move |x| (x, y)))
                .map(|(x, y)| game.pixel(x, y))
                .collect();
            for &(slot, source) in replacements {
                let center = center_x(slot);
                let left = center - CROP_SIZE / 2;
                let top = DOT_Y - CROP_SIZE / 2;
                for dy in 0..CROP_SIZE {
                    for dx in 0..CROP_SIZE {
                        full[(top + dy) * VIEW_WIDTH + left + dx] = source.map_or(128, |from| {
                            game.pixel(center_x(from) - CROP_SIZE / 2 + dx, top + dy)
                        });
                    }
                }
            }
            Pixels::read(Cursor::new(grayscale(VIEW_WIDTH, VIEW_HEIGHT, &full))).unwrap()
        };
        assert_eq!(reader.observe(&altered(&[(3, Some(1))])), None);
        assert_eq!(reader.observe(&altered(&[(3, None)])), None);
        assert_eq!(
            reader.observe(&altered(&[(1, Some(5)), (3, Some(1))])),
            Some(PartySelection {
                current: 3,
                target: 3
            })
        );

        copy(1, "off");
        assert!(Reader::open(temp.path(), 3).is_err());
    }
}
