use crate::catalog::Catalog;
use anyhow::{Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
#[derive(Default)]
pub struct Frame {
    pub id: u64,
    pub geometry: crate::mirror::Geometry,
    pub png: Vec<u8>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Row {
    pub player_alias: Option<String>,
    pub y: f64,
    pub fingerprint: Option<String>,
    pub name: Option<String>,
    pub np: Option<String>,
    pub np_level: Option<u32>,
    pub grand: Option<bool>,
    pub class_score: Option<u32>,
    pub grand_score: Option<u32>,
    pub bond_np50: Option<bool>,
    pub reward_ce_matched: Option<bool>,
    pub reward_mlb: Option<bool>,
    pub level: Option<u32>,
    pub skills: [Option<u32>; 3],
    pub panel: Option<String>,
    pub ce: Option<u32>,
    pub mlb: Option<bool>,
    pub friend: Option<bool>,
}
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct CaptureOrigins {
    pub skills: u32,
    pub master: u32,
    pub cards: u32,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Observation {
    pub bond_prompt: bool,
    pub loot: Option<std::collections::BTreeMap<String, u32>>,
    pub capture_origins: Option<CaptureOrigins>,
    pub id: u64,
    pub geometry: crate::mirror::Geometry,
    pub screen: String,
    pub rows: Vec<Row>,
    pub wave: Option<u8>,
    pub turn: Option<u32>,
    pub ready: Vec<u8>,
    pub spent: Vec<u8>,
    pub master_open: Option<bool>,
    pub master_ready: Vec<u8>,
    pub master_spent: Vec<u8>,
    pub enemies: Vec<u8>,
    pub enemy_target: Option<u8>,
    pub nps: Vec<u8>,
    pub picks: u8,
    pub cards: [Option<crate::config::Color>; 5],
    pub party_ok: bool,
    pub caster_tab: Option<bool>,
    pub end: bool,
    pub scroll_position: Option<u32>,
    pub last_level: Option<u32>,
    pub refresh_ready: bool,
    pub ap: Option<u32>,
    pub ap_cap: Option<u32>,
    pub stock: std::collections::HashMap<crate::config::Fruit, u32>,
    pub items: std::collections::HashMap<crate::config::Fruit, [f64; 2]>,
    pub selected: Option<crate::config::Fruit>,
    pub quantity: Option<u32>,
    pub after_ap: Option<u32>,
    pub quantity_max: Option<u32>,
    pub bronze_required: Option<u32>,
    pub confirm_at: Option<[f64; 2]>,
}
impl Observation {
    pub fn can_cast_master(&self, slot: u8) -> bool {
        self.master_open == Some(true)
            && (1..=3).contains(&slot)
            && self.master_ready.contains(&slot)
            && !self.master_spent.contains(&slot)
    }

    pub fn visible_enemy(&self, slot: u8) -> bool {
        (1..=6).contains(&slot)
            && self.enemies.contains(&slot)
            && self
                .enemy_target
                .is_some_and(|n| (1..=6).contains(&n) && self.enemies.contains(&n))
    }
}
pub fn reply(expected: u64, line: &str) -> Result<Observation> {
    let v: serde_json::Value = serde_json::from_str(line)?;
    ensure!(v["id"].as_u64() == Some(expected), "stale frame");
    if let Some(e) = v.get("error") {
        bail!("vision: {e}")
    }
    ensure!(v["screen"].is_string(), "no screen");
    Ok(serde_json::from_value(v)?)
}
pub struct Vision {
    pub(crate) loot_png: Option<(u64, Vec<u8>)>,
    child: Child,
    requests: mpsc::Sender<String>,
    replies: mpsc::Receiver<String>,
    cancel: Arc<AtomicBool>,
}
impl Vision {
    pub fn open() -> Result<Self> {
        Self::with_cancel(Arc::default())
    }
    pub fn with_cancel(cancel: Arc<AtomicBool>) -> Result<Self> {
        let mut child = Command::new(".venv/bin/python")
            .args(["-m", "vision.worker"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut input = child.stdin.take().unwrap();
        let (requests, rx) = mpsc::channel::<String>();
        let (tx, replies) = mpsc::channel();
        // Keep both potentially blocking pipe operations off the control thread.
        std::thread::spawn(move || {
            let mut lines = output.lines();
            for request in rx {
                if writeln!(input, "{request}").is_err() {
                    break;
                }
                let Some(Ok(line)) = lines.next() else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            loot_png: None,
            child,
            requests,
            replies,
            cancel,
        })
    }
    pub fn observe(&mut self, frame: &Frame, catalog: &Catalog) -> Result<Observation> {
        let msg = serde_json::json!({"id":frame.id,"pngBase64":STANDARD.encode(&frame.png),"catalog":catalog,"pixels":frame.geometry.pixels});
        self.requests
            .send(msg.to_string())
            .map_err(|_| anyhow::anyhow!("vision exited"))?;
        let start = Instant::now();
        let line = loop {
            ensure!(!self.cancel.load(Ordering::SeqCst), "手動停止");
            ensure!(
                start.elapsed() < Duration::from_secs(120),
                "画像認識タイムアウト"
            );
            match self.replies.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => break line,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!("vision exited"),
            }
        };
        let mut obs = reply(frame.id, &line)?;
        obs.filter_ready_skills(catalog);
        self.loot_png = (obs.screen == "loot"
            && catalog.loot.as_ref().is_some_and(|loot| loot.save_png))
        .then(|| (frame.id, frame.png.clone()));
        let rect = obs.geometry.rect;
        obs.geometry = frame.geometry.clone();
        obs.geometry.rect = rect;
        Ok(obs)
    }
}
impl Drop for Vision {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Observation {
    fn filter_ready_skills(&mut self, catalog: &Catalog) {
        // Animated borders can hide unused icons. Keep every cooldown and
        // every planned skill in the three-frame pre-tap comparison.
        if catalog.battle_templates.is_some()
            && self.screen == "battle"
            && !catalog.planned_skills.is_empty()
        {
            self.ready
                .retain(|key| catalog.planned_skills.contains(key));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_unplanned_ready_icons_can_flicker() {
        let catalog = Catalog {
            battle_templates: Some("battle".into()),
            planned_skills: [1, 3, 5, 8, 9].into(),
            ..Default::default()
        };
        let mut a = Observation {
            screen: "battle".into(),
            ready: vec![3, 7, 8, 9],
            spent: vec![1, 5],
            ..Default::default()
        };
        let mut b = a.clone();
        b.ready = vec![3, 8, 9];
        a.filter_ready_skills(&catalog);
        assert_eq!(a, b);
        b.ready.pop();
        b.filter_ready_skills(&catalog);
        assert_ne!(a, b);
        b = a.clone();
        b.spent.push(7);
        b.filter_ready_skills(&catalog);
        assert_ne!(a, b);
    }
}
