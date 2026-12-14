use crate::catalog::Catalog;
use anyhow::{Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdout, Command, Stdio};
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
    output: BufReader<ChildStdout>,
}
impl Vision {
    pub fn open() -> Result<Self> {
        let mut child = Command::new(".venv/bin/python")
            .args(["-m", "vision.worker"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let output = BufReader::new(child.stdout.take().unwrap());
        Ok(Self { child, output })
    }
    pub fn observe(&mut self, frame: &Frame, catalog: &Catalog) -> Result<Observation> {
        let msg = serde_json::json!({"id":frame.id,"pngBase64":STANDARD.encode(&frame.png),"catalog":catalog,"pixels":frame.geometry.pixels});
        writeln!(self.child.stdin.as_mut().unwrap(), "{msg}")?;
        let mut line = String::new();
        ensure!(self.output.read_line(&mut line)? > 0, "vision exited");
        let mut obs = reply(frame.id, &line)?;
        let rect = obs.geometry.rect;
        obs.geometry = frame.geometry.clone();
        obs.geometry.rect = rect;
        Ok(obs)
    }
}
impl Drop for Vision {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
