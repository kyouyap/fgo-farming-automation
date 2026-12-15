pub mod support;
mod pixels;

use anyhow::{Result, ensure};
use pixels::{Match, Pixels, Rect, Template};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Default, Serialize)]
pub struct Recognition {
    pub screen: &'static str,
    pub wave: Option<u32>,
    pub turn: Option<u32>,
    pub stock: BTreeMap<&'static str, u32>,
    pub items: BTreeMap<&'static str, [f64; 2]>,
}

#[derive(Deserialize)]
struct Calibration {
    size: [usize; 2],
    viewport: [usize; 4],
}

struct Anchor {
    label: &'static str,
    area: Rect,
    threshold: f64,
}

const fn anchor(label: &'static str, x: usize, y: usize, w: usize, h: usize) -> Anchor {
    Anchor {
        label,
        area: Rect(x, y, w, h),
        threshold: 0.96,
    }
}

const SUPPORT: Anchor = anchor("preview-support", 487, 0, 210, 48);
const PARTY: Anchor = anchor("preview-party", 487, 0, 210, 48);
const HUD: Anchor = anchor("preview-hud", 446, 0, 148, 67);
const ATTACK: Anchor = Anchor {
    threshold: 0.82,
    ..anchor("preview-attack", 543, 286, 160, 86)
};
const CARDS: Anchor = anchor("preview-cards", 606, 333, 112, 48);
const WAVE: Anchor = Anchor {
    threshold: 0.985,
    ..anchor("preview-wave-", 501, 0, 85, 30)
};
const TURN: Anchor = Anchor {
    threshold: 0.985,
    ..anchor("preview-turn-", 501, 35, 85, 32)
};
const REFRESH: Anchor = anchor("preview-refresh-dialog", 146, 145, 399, 79);
const REFRESH_YES: Anchor = anchor("preview-refresh-yes", 348, 274, 196, 64);
const REPEAT: Anchor = anchor("preview-repeat", 167, 39, 343, 44);
const REPEAT_BUTTON: Anchor = anchor("preview-repeat-button", 348, 290, 182, 64);
const LOOT: Anchor = anchor("preview-loot", 27, 0, 183, 51);
const NEXT: Anchor = anchor("preview-result-next", 515, 317, 170, 60);
const RESULT: Anchor = anchor("preview-result-title", 209, 0, 245, 55);
const EXP: Anchor = anchor("preview-result-exp", 306, 74, 205, 72);
const BOND_UP: Anchor = anchor("preview-bond-up", 313, 39, 378, 83);
const FRUIT_DIALOG: Anchor = anchor("preview-fruit-dialog", 233, 15, 212, 40);
const REFILL_TOP: Anchor = anchor("preview-refill-top", 525, 53, 30, 177);
const REFILL_LIST: Anchor = anchor("preview-refill-list", 140, 222, 202, 72);
const REFILL_BOTTOM: Anchor = anchor("preview-refill-bottom", 525, 143, 30, 174);
const SILVER: Anchor = anchor("item-silver", 148, 76, 184, 69);
const BRONZE: Anchor = anchor("item-bronze", 148, 237, 184, 69);

#[derive(Deserialize)]
struct CountRegions {
    silver: [f64; 4],
    bronze: [f64; 4],
}

pub struct Recognizer {
    templates: BTreeMap<String, Template>,
    count_regions: Option<CountRegions>,
}

impl Recognizer {
    pub fn open(root: &Path) -> Result<Self> {
        let calibration: Calibration =
            serde_json::from_slice(&fs::read(root.join("preview.json"))?)?;
        ensure!(
            calibration.size == [868, 440] && calibration.viewport == [98, 39, 697, 392],
            "unsupported preview calibration"
        );
        let mut templates = BTreeMap::new();
        for entry in fs::read_dir(root)? {
            let path = entry?.path();
            let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if path.extension().and_then(|extension| extension.to_str()) != Some("png")
                || !(name.starts_with("preview-") || name.starts_with("item-"))
            {
                continue;
            }
            let pixels = Pixels::read(File::open(&path)?)?;
            if let Some(template) = Template::new(&pixels) {
                templates.insert(name.to_owned(), template);
            }
        }
        let count_regions = match fs::read(root.join("counts.json")) {
            Ok(bytes) => Some(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        Ok(Self {
            templates,
            count_regions,
        })
    }

    fn locate(&self, frame: &Pixels, anchor: &Anchor) -> Option<Match> {
        let locate = |label: &str| {
            self.templates
                .get(label)
                .and_then(|t| t.locate(frame, anchor.area, anchor.threshold))
        };
        locate(anchor.label).or_else(|| locate(format!("{}-2x", anchor.label).as_str()))
    }

    fn number(&self, frame: &Pixels, anchor: &Anchor) -> Option<u32> {
        let mut found = None;
        for (name, template) in &self.templates {
            let Some(key) = name.strip_prefix(anchor.label) else {
                continue;
            };
            let digits = key.strip_suffix("-2x").unwrap_or(key);
            let Ok(value) = digits.parse::<u8>() else {
                continue;
            };
            if value == 0
                || value.to_string() != digits
                || template
                    .locate(frame, anchor.area, anchor.threshold)
                    .is_none()
            {
                continue;
            }
            let number = u32::from(value);
            if found.is_some_and(|previous| previous != number) {
                return None;
            }
            found = Some(number);
        }
        found
    }

    pub fn recognize(&self, file: &Path) -> Result<Recognition> {
        let frame = Pixels::read(File::open(file)?)?;
        let unknown = || Recognition {
            screen: "unknown",
            ..Default::default()
        };
        let frame = match (frame.width, frame.height) {
            (868, 440) => frame,
            (1736, 880) => frame.half_size(),
            _ => return Ok(unknown()),
        };
        // The search areas of attack and cards extend into the right gutter.
        let frame = frame.patch(Rect(98, 39, 770, 392)).unwrap();
        Ok(self.classify(&frame).unwrap_or_else(unknown))
    }

    fn classify(&self, frame: &Pixels) -> Option<Recognition> {
        let has = |rule| self.locate(frame, rule).is_some();
        let support = has(&SUPPORT);
        let party = has(&PARTY);
        let battle = has(&HUD) && has(&ATTACK);
        let cards = has(&CARDS);
        let refresh = has(&REFRESH);
        let repeat = has(&REPEAT);
        let loot = has(&LOOT);
        let result = has(&RESULT);
        let fruit = has(&FRUIT_DIALOG);
        let top = has(&REFILL_TOP) && has(&REFILL_LIST);
        let bottom = has(&REFILL_BOTTOM);
        if [
            support, party, battle, cards, refresh, repeat, loot, result, fruit, top, bottom,
        ]
        .into_iter()
        .filter(|found| *found)
        .count()
            != 1
        {
            return None;
        }
        let mut observation = Recognition::default();
        observation.screen = match () {
            _ if support => "support",
            _ if party => "party",
            _ if battle => {
                let wave = self.number(frame, &WAVE)?;
                let turn = self.number(frame, &TURN)?;
                if wave > turn {
                    return None;
                }
                observation.wave = Some(wave);
                observation.turn = Some(turn);
                "battle"
            }
            _ if cards => "cards",
            _ if refresh && has(&REFRESH_YES) => "refresh_confirm",
            _ if repeat && has(&REPEAT_BUTTON) => "repeat",
            _ if loot && has(&NEXT) => "loot",
            _ if result => match (has(&EXP), has(&BOND_UP)) {
                (true, false) => "exp",
                (false, true) => "bond_up",
                _ => return None,
            },
            _ if top => "refill_top",
            _ if bottom => return self.read_refill(frame),
            _ => return None,
        };
        Some(observation)
    }

    fn read_refill(&self, frame: &Pixels) -> Option<Recognition> {
        let regions = self.count_regions.as_ref()?;
        let mut result = Recognition {
            screen: "refill",
            ..Default::default()
        };
        for (kind, anchor, region) in [
            ("silver", SILVER, regions.silver),
            ("bronze", BRONZE, regions.bronze),
        ] {
            self.locate(frame, &anchor)?;
            let [x, y, w, h] = region;
            let values = [x, y, x + w, y + h];
            if !values.iter().all(|v| (0.0..=1.0).contains(v)) || w <= 0.0 || h <= 0.0 {
                return None;
            }
            let [left, top, right, bottom] = [
                (x * 697.0).round() as usize,
                (y * 392.0).round() as usize,
                ((x + w) * 697.0).round() as usize,
                ((y + h) * 392.0).round() as usize,
            ];
            let patch = frame.patch(Rect(left, top, right - left, bottom - top))?;
            result.stock.insert(kind, read_number(&patch)?);
            let y = if kind == "silver" { 110.0 } else { 271.0 };
            result.items.insert(kind, [191.0 / 697.0, y / 392.0]);
        }
        Some(result)
    }
}

fn read_number(image: &Pixels) -> Option<u32> {
    let read = |scale, invert| {
        let mut child = Command::new("tesseract")
            .args([
                "stdin",
                "stdout",
                "-l",
                "eng",
                "--psm",
                "7",
                "-c",
                "tessedit_char_whitelist=0123456789",
                "tsv",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let written = child
            .stdin
            .take()?
            .write_all(&image.pgm(scale, invert))
            .is_ok();
        let output = child.wait_with_output().ok()?;
        if !written || !output.status.success() {
            return None;
        }
        let text = std::str::from_utf8(&output.stdout).ok()?;
        let mut words = text.lines().filter_map(|line| {
            let columns: Vec<_> = line.split('\t').collect();
            (columns.len() == 12 && columns[0] == "5").then(|| (columns[10], columns[11]))
        });
        let (confidence, digits) = words.next()?;
        if words.next().is_some()
            || confidence.parse::<f64>().ok()? < 85.0
            || !(1..=5).contains(&digits.len())
            || !digits.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        Some(digits.to_owned())
    };
    let digits = read(4, false)?;
    (digits == read(5, true)?)
        .then(|| digits.parse().ok())
        .flatten()
}
