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
    pub y: f64,
    pub fingerprint: Option<String>,
    pub name: Option<String>,
    pub np: Option<String>,
    pub level: Option<u32>,
    pub skills: [Option<u32>; 3],
    pub panel: Option<String>,
    pub ce: Option<u32>,
    pub mlb: Option<bool>,
    pub friend: Option<bool>,
}
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Observation {
    pub id: u64,
    pub geometry: crate::mirror::Geometry,
    pub screen: String,
    pub rows: Vec<Row>,
    pub wave: Option<u8>,
    pub turn: Option<u32>,
    pub ready: Vec<u8>,
    pub spent: Vec<u8>,
    pub nps: Vec<u8>,
    pub picks: u8,
    pub cards: [Option<crate::config::Color>; 5],
    pub party_ok: bool,
    pub caster_tab: Option<bool>,
    pub end: bool,
    pub refresh_ready: bool,
    pub ap: Option<u32>,
    pub stock: std::collections::HashMap<crate::config::Fruit, u32>,
    pub items: std::collections::HashMap<crate::config::Fruit, [f64; 2]>,
    pub selected: Option<crate::config::Fruit>,
    pub quantity: Option<u32>,
    pub confirm_at: Option<[f64; 2]>,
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
