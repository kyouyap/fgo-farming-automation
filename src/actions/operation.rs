//! One positively identified confirmation at a time. Navigation is separate.
//! A pending debit only permits reading a result, including after restart.
use super::{Journal, Policy, Reservation, Usage};
use crate::{
    mirror::{Geometry, Mirror},
    native_vision::panel::{Profile, Reader, Reading},
    vision::Frame,
};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{path::Path, sync::atomic::Ordering, time::Duration};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    job: String,
    policy: Policy,
    profile: Profile,
}

pub(crate) struct PanelTap {
    mapping: Geometry,
    point: [u32; 2],
}
impl PanelTap {
    pub(crate) fn parts(self) -> (Geometry, [u32; 2]) {
        (self.mapping, self.point)
    }
}

struct Sample {
    id: u64,
    mapping: Geometry,
    panel: Reading,
    proof: [u8; 32],
}
impl Sample {
    fn read(frame: Frame, reader: &mut Reader<'_>) -> Result<Self> {
        let (panel, proof) = reader.read_evidence(&frame.png)?;
        ensure!(
            frame.geometry.pixels.map(|p| p as usize) == panel.size,
            "画像とウィンドウの寸法が不一致"
        );
        Ok(Self {
            id: frame.id,
            mapping: frame.geometry,
            panel,
            proof,
        })
    }
    fn recheck(&self, next: &Self) -> Result<()> {
        ensure!(
            self.id < next.id && self.mapping == next.mapping && self.panel == next.panel,
            "確認中に表示が変更されました"
        );
        Ok(())
    }
    fn intent(&self) -> Result<PanelTap> {
        let [x, y] = self.panel.button;
        let [w, h] = self.panel.size;
        Ok(PanelTap {
            mapping: self.mapping.clone(),
            point: self
                .mapping
                .points([x as f64 / w as f64, y as f64 / h as f64])?,
        })
    }
}

trait Input {
    fn next(&mut self) -> Result<Frame>;
    fn send(&mut self, tap: PanelTap) -> Result<()>;
}
impl Input for Mirror {
    fn next(&mut self) -> Result<Frame> {
        ensure!(!self.cancel.load(Ordering::SeqCst), "手動停止");
        self.capture()
    }
    fn send(&mut self, tap: PanelTap) -> Result<()> {
        self.send_panel(tap)
    }
}

fn result(
    input: &mut impl Input,
    reader: &mut Reader<'_>,
    journal: &mut Journal,
    attempts: usize,
) -> Result<Usage> {
    let (receipt, screen) = journal.pending()?.context("未確定の記録なし")?;
    for i in 0..attempts {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(350));
        }
        let frame = input.next()?;
        let Ok(first) = Sample::read(frame, reader) else {
            continue;
        };
        if !first.panel.proves(&screen) {
            continue;
        }
        let second = Sample::read(input.next()?, reader)?;
        first.recheck(&second)?;
        // Distinct live transitions may have pixel-identical acknowledgements.
        // Only this device-generated reservation can be settled by this read.
        let proof = Sha256::new()
            .chain_update(receipt.as_bytes())
            .chain_update(second.proof)
            .finalize()
            .into();
        return journal.confirm_result(&receipt, Some(&proof));
    }
    bail!("結果未確認。再送を保留")
}

fn step(
    input: &mut impl Input,
    reader: &mut Reader<'_>,
    journal: &mut Journal,
    pin: &str,
    token: Option<&str>,
) -> Result<serde_json::Value> {
    if journal.pending()?.is_some() {
        ensure!(
            token.is_none(),
            "結果確認のみ可能です。実行指定を外してください"
        );
        let usage = result(input, reader, journal, 1)?;
        return Ok(serde_json::json!({"confirmed":true,"usage":usage,"sent":false}));
    }
    let first = Sample::read(input.next()?, reader)?;
    let before = first.panel.checked()?;
    reader.require_result(&before)?;
    let mut projected = journal.usage()?;
    journal.policy.review(&before, &mut projected)?;
    let second = Sample::read(input.next()?, reader)?;
    first.recheck(&second)?;
    let receipt = format!(
        "{:x}",
        Sha256::new()
            .chain_update(pin)
            .chain_update(journal.sequence()?.to_be_bytes())
            .chain_update(serde_json::to_vec(&before)?)
            .finalize()
    );
    let Some(token) = token else {
        return Ok(
            serde_json::json!({"confirmation":before,"projected":projected,"approve_once":receipt,"sent":false}),
        );
    };
    ensure!(token == receipt, "承認時の画面・設定・記録と一致しません");
    let final_frame = Sample::read(input.next()?, reader)?;
    second.recheck(&final_frame)?;
    ensure!(
        journal.reserve(&receipt, &before, &final_frame.panel.checked()?)? == Reservation::Reserved,
        "既に処理済みです"
    );
    // Any failure after this line is ambiguous. Never dispatch again.
    let dispatch = Sample::read(input.next()?, reader)?;
    final_frame.recheck(&dispatch)?;
    input.send(dispatch.intent()?)?;
    let usage = result(input, reader, journal, 16)?;
    Ok(serde_json::json!({"confirmed":true,"usage":usage,"sent":true}))
}

pub fn run(yaml: &Path, approve_once: Option<&str>) -> Result<serde_json::Value> {
    let data = std::fs::read(yaml)?;
    let _: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&data)?;
    let task: Task = serde_yaml_ng::from_slice(&data)?;
    ensure!(
        (1..=64).contains(&task.job.len())
            && task
                .job
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')),
        "job名は半角小文字・数字・ハイフン・下線のみ"
    );
    let root = Path::new(".local");
    crate::preflight::dependencies(root)?;
    let _lock = crate::journal::lock_device(root)?;
    let mut reader = task
        .profile
        .reader(yaml.parent().context("設定ディレクトリ不明")?);
    let pin = reader.pin(&data)?;
    let folder = root.join("actions");
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{}.sqlite3", task.job));
    Journal::require_settled_siblings(&path)?;
    let mut journal = if approve_once.is_none() && !path.try_exists()? {
        Journal::memory(&task.policy)?
    } else {
        Journal::live(&path, &task.policy, &pin)?
    };
    let mut mirror = Mirror::open(approve_once.is_some() && journal.pending()?.is_none())?;
    let stop = mirror.cancel.clone();
    ctrlc::set_handler(move || stop.store(true, Ordering::SeqCst))?;
    let mut response = step(&mut mirror, &mut reader, &mut journal, &pin, approve_once)?;
    response["job"] = task.job.into();
    response["policy"] = serde_json::to_value(task.policy)?;
    response["usage"] = serde_json::to_value(journal.usage()?)?;
    Ok(response)
}
