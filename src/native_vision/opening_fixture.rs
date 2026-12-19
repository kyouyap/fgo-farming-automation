//! Test-only JP battle frames for #46, composed from the pinned Mash screenshot.
//!
//! The game area of `wave_1_of_3.png` is placed on a calibrated 868x440 mirror
//! so that its HUD, counter, Attack button and skills fall inside the mirrored
//! search areas. Templates come from that rendering. The live frame differs
//! only by a slight blur over the Wave and turn digits, which keeps the HUD
//! and Attack above their floors but the digits below 0.985, as measured on
//! the device. No personal capture is involved and nothing is written to the
//! repository.
use super::pixels::decode;
use std::{fs, path::Path};

pub(crate) const SOURCE: &str =
    ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/battle/scene/wave_1_of_3.png";
/// Left edge of the game area. Every battle origin uses the same column.
pub(crate) const GAME_X: usize = 119;
const WAVE_DIGITS: [usize; 4] = [599, 45, 29, 15];
const TURN_DIGITS: [usize; 4] = [600, 83, 44, 15];

#[derive(Clone)]
pub(crate) struct Rgb {
    pub(crate) width: usize,
    pub(crate) height: usize,
    data: Vec<u8>,
}

impl Rgb {
    fn read(path: &Path) -> Self {
        let (info, bytes) = decode(fs::File::open(path).unwrap()).unwrap();
        let samples = info.color_type.samples();
        let data = bytes[..info.buffer_size()]
            .chunks_exact(samples)
            .flat_map(|p| {
                if samples < 3 {
                    [p[0]; 3]
                } else {
                    [p[0], p[1], p[2]]
                }
            })
            .collect();
        Self {
            width: info.width as usize,
            height: info.height as usize,
            data,
        }
    }

    fn filled(width: usize, height: usize, value: u8) -> Self {
        Self {
            width,
            height,
            data: vec![value; width * height * 3],
        }
    }

    // Area averaging with fractional coverage, like Pixels::resize_area.
    fn resize_area(&self, width: usize, height: usize) -> Self {
        let mut data = Vec::with_capacity(width * height * 3);
        let area = (self.width * self.height) as u64;
        for y in 0..height {
            let (top, bottom) = (
                y * self.height / height,
                ((y + 1) * self.height).div_ceil(height),
            );
            for x in 0..width {
                let (left, right) = (
                    x * self.width / width,
                    ((x + 1) * self.width).div_ceil(width),
                );
                let mut sum = [0u64; 3];
                for sy in top..bottom {
                    let dy = ((sy + 1) * height).min((y + 1) * self.height)
                        - (sy * height).max(y * self.height);
                    for sx in left..right {
                        let dx = ((sx + 1) * width).min((x + 1) * self.width)
                            - (sx * width).max(x * self.width);
                        let i = (sy * self.width + sx) * 3;
                        for (c, total) in sum.iter_mut().enumerate() {
                            *total += u64::from(self.data[i + c]) * (dx * dy) as u64;
                        }
                    }
                }
                data.extend(sum.map(|total| ((total + area / 2) / area) as u8));
            }
        }
        Self {
            width,
            height,
            data,
        }
    }

    fn paste(&mut self, other: &Self, x: usize, y: usize) {
        for row in 0..other.height {
            let from = row * other.width * 3;
            let to = ((y + row) * self.width + x) * 3;
            self.data[to..to + other.width * 3]
                .copy_from_slice(&other.data[from..from + other.width * 3]);
        }
    }

    pub(crate) fn crop(&self, [x, y, w, h]: [usize; 4]) -> Self {
        let mut out = Self::filled(w, h, 0);
        for row in 0..h {
            let from = ((y + row) * self.width + x) * 3;
            out.data[row * w * 3..(row + 1) * w * 3]
                .copy_from_slice(&self.data[from..from + w * 3]);
        }
        out
    }

    /// One binomial 3x3 pass inside the rectangle, as a rendering difference.
    fn blur(&mut self, [x, y, w, h]: [usize; 4]) {
        let source = self.clone();
        let at = |px: usize, py: usize, c: usize| {
            u32::from(source.data[(py * source.width + px) * 3 + c])
        };
        for py in y..y + h {
            for px in x..x + w {
                for c in 0..3 {
                    let mut sum = 0;
                    for (dy, wy) in [(0, 1), (1, 2), (2, 1)] {
                        for (dx, wx) in [(0, 1), (1, 2), (2, 1)] {
                            sum += at(px + dx - 1, py + dy - 1, c) * wy * wx;
                        }
                    }
                    self.data[(py * self.width + px) * 3 + c] = ((sum + 8) / 16) as u8;
                }
            }
        }
    }

    /// Moving terrain behind the translucent counter band: a texture in the
    /// pixels darker than 100, which the background-suppressed reading ignores.
    fn terrain(&mut self, [x, y, w, h]: [usize; 4], strength: u32) {
        for dy in 0..h {
            for dx in 0..w {
                let lift = ((dx * 7 + dy * 13) % 11) as u32 * strength / 10;
                let i = ((y + dy) * self.width + x + dx) * 3;
                for value in &mut self.data[i..i + 3] {
                    if *value < 100 {
                        *value = (u32::from(*value) + lift).min(100) as u8;
                    }
                }
            }
        }
    }

    /// A Retina capture of the same window: every point becomes 2x2 pixels.
    pub(crate) fn retina(&self) -> Self {
        let mut out = Self::filled(self.width * 2, self.height * 2, 0);
        for y in 0..out.height {
            for x in 0..out.width {
                let from = ((y / 2) * self.width + x / 2) * 3;
                let to = (y * out.width + x) * 3;
                out.data[to..to + 3].copy_from_slice(&self.data[from..from + 3]);
            }
        }
        out
    }

    pub(crate) fn png(&self) -> Vec<u8> {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&self.data)
            .unwrap();
        png
    }

    fn save(&self, path: &Path) {
        fs::write(path, self.png()).unwrap();
    }
}

pub(crate) struct Scene {
    pub(crate) templates: tempfile::TempDir,
    /// The rendering the templates were cut from. Its digits read normally.
    pub(crate) registered: Rgb,
    /// The opening as captured live: digits slightly blurred. Neither the
    /// template floor nor the calibrated opening reading settles them.
    pub(crate) live: Rgb,
    /// The opening with terrain behind the digits: below the template floor,
    /// but settled by the calibrated Wave 1 opening reading.
    pub(crate) recovered: Rgb,
    /// The same frame after the counter changed from 1/3 to 3/3.
    pub(crate) third_stage: Rgb,
}

/// Compose the scene and register templates. Needs the pinned Mash checkout
/// from `scripts/prepare.sh`.
pub(crate) fn scene() -> Scene {
    let source = Rgb::read(Path::new(SOURCE));
    let game = source.resize_area(697, 392);
    let mut registered = Rgb::filled(868, 440, 18);
    registered.paste(&game, GAME_X, 39);
    let templates = tempfile::tempdir().unwrap();
    let root = templates.path();
    fs::write(
        root.join("preview.json"),
        format!(
            r#"{{"size":[868,440],"viewport":[98,39,697,392],"battle":{{"skills":{GAME_X},"master":{GAME_X},"cards":{GAME_X}}}}}"#
        ),
    )
    .unwrap();
    for (name, rect) in [
        // Labels only, so the HUD stays the same for every stage and turn.
        ("preview-hud", [546, 44, 42, 54]),
        ("preview-attack", [691, 355, 90, 27]),
        ("preview-wave-1", WAVE_DIGITS),
        ("preview-turn-1", TURN_DIGITS),
        ("preview-master", [740, 188, 60, 42]),
    ] {
        registered
            .crop(rect)
            .save(&root.join(format!("{name}.png")));
    }
    // Skill icons, as the recognizer sees them on the 1920x1080 battle view.
    let view = Rgb {
        width: 1920,
        height: 1080,
        data: super::pixels::Pixels::resize_rgb(
            &registered.data,
            868,
            super::pixels::Rect(GAME_X, 39, 697, 392),
            [1920, 1080],
        ),
    };
    for (i, x) in super::combat::SKILLS.iter().enumerate() {
        let (cx, cy) = ((x * 1920.0) as usize, (0.807 * 1080.0) as usize);
        view.crop([cx - 30, cy - 30, 60, 60])
            .save(&root.join(format!("ready-{}.png", i + 1)));
    }
    let mut live = registered.clone();
    let mut recovered = registered.clone();
    for rect in [WAVE_DIGITS, TURN_DIGITS] {
        live.blur(rect);
        recovered.terrain(rect, 40);
    }
    // Replace the numerator with the denominator glyph: 1/3 becomes 3/3.
    let mut third_stage = live.clone();
    let band = live.crop([588, 45, 10, 15]);
    third_stage.paste(&band, 598, 45);
    third_stage.paste(&live.crop([616, 45, 10, 15]), 599, 45);
    Scene {
        templates,
        registered,
        live,
        recovered,
        third_stage,
    }
}
