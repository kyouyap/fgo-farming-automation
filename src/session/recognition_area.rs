use crate::vision::Observation;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PREFIX: &str = "@recognition-area ";
const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
const MAX_SAMPLE_AGE_MS: u64 = 4_000;
// Bound the bytes appended even if the observation loop runs indefinitely
// without writing a decision. The monitor reads a 64 KiB tail.
const SAMPLES_BETWEEN_ACTIONS: u8 = 120;

type Rect = [u32; 4];

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecognitionArea {
    captured_at_ms: u64,
    pixels: [u32; 2],
    canvas: Rect,
    viewport: Rect,
    #[serde(skip_serializing_if = "Option::is_none")]
    skills: Option<Rect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    master: Option<Rect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cards: Option<Rect>,
}

fn epoch_ms(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis()
        .try_into()
        .ok()
}

fn contains(outer: Rect, inner: Rect) -> bool {
    let [x, y, w, h] = inner.map(u64::from);
    let [left, top, width, height] = outer.map(u64::from);
    w > 0 && h > 0 && x >= left && y >= top && x + w <= left + width && y + h <= top + height
}

pub fn is_record(line: &str) -> bool {
    line.starts_with(PREFIX)
}

impl RecognitionArea {
    fn from_observation(observation: &Observation, captured_at: SystemTime) -> Option<Self> {
        let g = &observation.geometry;
        let [w, h] = g.pixels.map(u64::from);
        let [pw, ph] = g.points_size.map(u64::from);
        if observation.id == 0
            || g.window == 0
            || observation.screen_overlap
            || w <= h
            || h == 0
            || pw <= ph
            || ph == 0
            || (w * ph).abs_diff(h * pw) > w
        {
            return None;
        }
        let is_cards = match observation.screen.as_str() {
            "cards" | "order_change" | "detail_tab" | "detail_info" | "command_spell"
            | "skill_choice" | "target" | "loot" | "win" | "bond_up" | "exp" | "exp_up"
            | "master_up" | "repeat" | "friend_request" | "first_clear_reward" | "withdraw_end" => {
                true
            }
            "battle" | "support" | "party" | "refresh_confirm" | "refill_top" | "refill" => false,
            _ if observation.flow_button.is_some() => true,
            _ => return None,
        };
        let is_battle = observation.screen == "battle";
        let [w, h] = g.pixels;
        let mut area = Self {
            captured_at_ms: epoch_ms(captured_at)?,
            pixels: g.pixels,
            canvas: observation.mirror_canvas.unwrap_or([0, 0, w, h]),
            viewport: g.rect,
            skills: None,
            master: None,
            cards: None,
        };
        if let Some(origins) = &observation.capture_origins {
            if !g.calibrated_viewport(observation.mirror_canvas) {
                return None;
            }
            let rect = |x| {
                let [_, y, w, h] = g.rect;
                [x, y, w, h]
            };
            area.skills = is_battle.then(|| rect(origins.skills));
            area.master =
                (is_battle && observation.master_open == Some(true)).then(|| rect(origins.master));
            area.cards = is_cards.then(|| rect(origins.cards));
        } else if observation.mirror_canvas.is_some() {
            return None;
        }
        area.valid().then_some(area)
    }

    fn valid(&self) -> bool {
        let [w, h] = self.pixels;
        w > h
            && contains([0, 0, w, h], self.canvas)
            && contains(self.canvas, self.viewport)
            && [self.skills, self.master, self.cards]
                .into_iter()
                .flatten()
                .all(|rect| rect[1..] == self.viewport[1..] && contains(self.canvas, rect))
    }
}

pub fn latest(log: &str, started: SystemTime, now: SystemTime) -> Option<RecognitionArea> {
    let payload = log
        .lines()
        .rev()
        .take_while(|line| *line != "周回モニター起動")
        .find_map(|line| line.strip_prefix(PREFIX))?;
    let area: RecognitionArea = serde_json::from_str(payload).ok()?;
    let elapsed = epoch_ms(now)?.checked_sub(area.captured_at_ms)?;
    // The child begins observing only after the launcher publishes the PID.
    (area.captured_at_ms >= epoch_ms(started)? && elapsed <= MAX_SAMPLE_AGE_MS && area.valid())
        .then_some(area)
}

pub(crate) struct Publisher {
    last: Option<Instant>,
    samples: u8,
    visible: bool,
}

impl Publisher {
    pub(crate) fn new() -> Self {
        Self {
            last: None,
            samples: SAMPLES_BETWEEN_ACTIONS,
            visible: false,
        }
    }

    pub(crate) fn action_logged(&mut self) {
        self.samples = SAMPLES_BETWEEN_ACTIONS;
    }

    pub(crate) fn observe(
        &mut self,
        observation: &Observation,
        captured_at: SystemTime,
        publish: bool,
    ) {
        let Some(area) = RecognitionArea::from_observation(observation, captured_at) else {
            self.clear();
            return;
        };
        let now = Instant::now();
        if publish
            && self.samples != 0
            && self
                .last
                .is_none_or(|last| now.duration_since(last) >= SAMPLE_INTERVAL)
            && let Ok(payload) = serde_json::to_string(&area)
        {
            eprintln!("{PREFIX}{payload}");
            self.last = Some(now);
            self.samples -= 1;
            self.visible = true;
        }
    }

    pub(crate) fn clear(&mut self) {
        if std::mem::take(&mut self.visible) {
            eprintln!("{PREFIX}null");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn time(millis: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(millis)
    }

    #[test]
    fn projects_calibrated_raw_pixels_without_monitor_position_or_identity() {
        let mut frame: Observation = serde_json::from_value(json!({
            "id": 19,
            "geometry": {
                "window": 42, "origin": [-900, 35], "points_size": [1024, 512],
                "pixels": [2048, 1024], "rect": [348, 142, 1394, 784]
            },
            "capture_origins": { "skills": 238, "master": 386, "cards": 324 },
            "screen": "battle",
            "master_open": true,
            "first_portrait": [17, 19]
        }))
        .unwrap();
        frame.mirror_canvas = Some([152, 64, 1736, 880]);
        let projected = |frame: &Observation| {
            serde_json::to_value(RecognitionArea::from_observation(frame, time(9005))).unwrap()
        };
        let common = json!({
            "captured_at_ms": 9005,
            "pixels": [2048, 1024],
            "canvas": [152, 64, 1736, 880],
            "viewport": [348, 142, 1394, 784]
        });
        let mut expected = common.clone();
        expected["skills"] = json!([238, 142, 1394, 784]);
        expected["master"] = json!([386, 142, 1394, 784]);
        assert_eq!(projected(&frame), expected);
        frame.master_open = Some(false);
        expected.as_object_mut().unwrap().remove("master");
        assert_eq!(projected(&frame), expected);

        frame.screen = "cards".into();
        let mut expected = common;
        expected["cards"] = json!([324, 142, 1394, 784]);
        assert_eq!(projected(&frame), expected);
        frame.capture_origins.as_mut().unwrap().cards = 149;
        assert_eq!(projected(&frame), json!(null));
        frame.capture_origins.as_mut().unwrap().cards = 324;
        frame.screen_overlap = true;
        assert_eq!(projected(&frame), json!(null));
        frame.screen_overlap = false;
        frame.screen = "unknown".into();
        assert_eq!(projected(&frame), json!(null));
        frame.screen = "cards".into();
        frame.geometry.window = 0;
        assert_eq!(projected(&frame), json!(null));
    }

    #[test]
    fn normal_capture_uses_the_recognized_viewport_without_calibrated_roles() {
        let frame: Observation = serde_json::from_value(json!({
            "id": 2, "screen": "support",
            "geometry": {
                "window": 7, "origin": [500, 60], "points_size": [1024, 540],
                "pixels": [2048, 1080], "rect": [64, 0, 1920, 1080]
            }
        }))
        .unwrap();
        assert_eq!(
            serde_json::to_value(RecognitionArea::from_observation(&frame, time(9005))).unwrap(),
            json!({
                "captured_at_ms": 9005, "pixels": [2048, 1080],
                "canvas": [0, 0, 2048, 1080], "viewport": [64, 0, 1920, 1080]
            })
        );
    }

    #[test]
    fn latest_validates_freshness_and_never_reuses_a_cleared_or_bad_sample() {
        let sample = format!(
            r#"{PREFIX}{{"captured_at_ms":6000,"pixels":[650,330],"canvas":[0,0,650,330],"viewport":[73,29,522,294]}}"#
        );
        assert!(latest(&sample, time(5900), time(10_000)).is_some());
        assert!(latest(&sample, time(5900), time(10_001)).is_none());
        assert!(latest(&sample, time(6001), time(6010)).is_none());
        assert!(latest(&sample, time(5900), time(5999)).is_none());
        for update in [
            format!("{PREFIX}null"),
            format!("{PREFIX}corrupt"),
            sample.replace("522", "660"),
            "周回モニター起動".into(),
        ] {
            let log = format!("{sample}\n{update}\n新しいログ");
            assert!(latest(&log, time(5900), time(6010)).is_none(), "{update}");
        }
    }
}
