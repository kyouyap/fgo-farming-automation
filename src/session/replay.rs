use super::{Device, drive, load};
use crate::{
    catalog::Catalog,
    config::Quest,
    journal::Journal,
    mirror::{CheckedIntent, Geometry},
    runner::Runner,
    vision::{Frame, Observation, Vision},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedFrame {
    pub(super) png: PathBuf,
    pub(super) points: [u32; 2],
    #[serde(default)]
    pub(super) origin: [i32; 2],
    #[serde(default)]
    pub(super) delay_ms: u32,
}

impl SavedFrame {
    fn read(self, base: &Path, id: u64) -> Result<Frame> {
        let path = base.join(self.png);
        let png = fs::read(&path).with_context(|| format!("画像 {}", path.display()))?;
        ensure!(
            png.len() >= 24 && &png[..16] == b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR",
            "PNGの形式が不正です {}",
            path.display()
        );
        let pixels = [
            u32::from_be_bytes(png[16..20].try_into()?),
            u32::from_be_bytes(png[20..24].try_into()?),
        ];
        let [w, h] = pixels.map(u64::from);
        let [pw, ph] = self.points.map(u64::from);
        ensure!(
            w > h && h > 0 && pw > ph && ph > 0 && (w * ph).abs_diff(h * pw) <= w,
            "画像とウインドウの寸法が一致しません {}",
            path.display()
        );
        Ok(Frame {
            id,
            png,
            geometry: Geometry {
                window: 1,
                origin: self.origin,
                points_size: self.points,
                pixels,
                rect: [0, 0, pixels[0], pixels[1]],
            },
        })
    }
}

struct Replay {
    frames: std::vec::IntoIter<SavedFrame>,
    base: PathBuf,
    vision: Vision,
    catalog: Catalog,
    time: Instant,
    frame_id: u64,
    planned: u64,
}

impl Device for Replay {
    fn select_battle(&mut self, party: &str) -> Result<()> {
        self.catalog.select_battle(party)
    }

    fn observe(&mut self) -> Result<Observation> {
        let saved = self
            .frames
            .next()
            .context("操作の確認画像が不足しています")?;
        self.frame_id += 1;
        self.time += Duration::from_millis(saved.delay_ms.into());
        let frame = saved.read(&self.base, self.frame_id)?;
        self.vision.observe(&frame, &self.catalog)
    }

    fn send(&mut self, input: CheckedIntent) -> Result<()> {
        self.send_guarded(input, false, |_| Ok(()))
    }

    fn send_guarded(
        &mut self,
        input: CheckedIntent,
        _stop_at_boundary: bool,
        admit: impl FnOnce(Option<super::Request>) -> Result<()>,
    ) -> Result<()> {
        if let Some(verified) = input.verify_for_send(|| self.observe())? {
            admit(None)?;
            self.planned += 1;
            println!(
                "{}",
                json!({
                    "planned": self.planned,
                    "frame": verified.id,
                    "intent": input.description(),
                    "method": input.method(),
                    "arguments": input.arguments(),
                })
            );
        }
        Ok(())
    }

    fn accept_departure(&mut self, _: &Quest, _: u64) -> Result<()> {
        Ok(())
    }

    fn now(&self) -> Instant {
        self.time
    }

    fn pause(&mut self, duration: Duration) {
        self.time += duration;
    }

    fn exhausted(&self) -> bool {
        self.frames.len() == 0
    }
}

pub(super) fn execute(
    yaml: &Path,
    manifest: &Path,
    root: &Path,
    observe_only: bool,
    repeat_support: bool,
) -> Result<()> {
    let (quest, catalog, digest) = load(yaml, root, observe_only)?;
    if !observe_only {
        catalog.preflight(&quest)?;
    }
    let frames: Vec<SavedFrame> = serde_json::from_slice(&fs::read(manifest)?)
        .with_context(|| format!("保存画像の一覧 {}", manifest.display()))?;
    ensure!(!frames.is_empty(), "保存画像の一覧が空です");
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    ctrlc::set_handler(move || flag.store(true, std::sync::atomic::Ordering::SeqCst))?;
    let mut device = Replay {
        frames: frames.into_iter(),
        base: manifest
            .parent()
            .context("保存画像の一覧の場所が不明です")?
            .into(),
        vision: Vision::with_cancel(cancel.clone())?,
        catalog,
        time: Instant::now(),
        frame_id: 0,
        planned: 0,
    };
    if observe_only {
        while !device.exhausted() {
            let obs = device.observe()?;
            let mut report = json!({"frame":obs.id,"screen":obs.screen,"wave":obs.wave,"turn":obs.turn,"picks":obs.picks,"loot":obs.loot});
            if obs.screen == "cards"
                && let Some(selected) = obs.selected_widgets
            {
                report["selected_widgets"] = json!(selected);
            }
            if obs.verified_empty_support() {
                report["support_empty"] = json!(true);
                report["refresh_ready"] = json!(obs.refresh_ready);
            }
            println!("{report}");
        }
        return Ok(());
    }
    let temp = tempfile::tempdir()?;
    let mut journal = Journal::open(temp.path())?;
    let run = journal.start(yaml, &digest)?;
    let mut runner = Runner::new(quest, run, device.catalog.ce);
    if repeat_support {
        ensure!(
            device.frames.len() > 1,
            "連続出撃の再生には開始画像と後続画像が必要です"
        );
        let first = device.observe()?;
        runner.record(&mut journal, crate::journal::Event::Depart)?;
        runner.record(&mut journal, crate::journal::Event::Victory)?;
        runner.resume_repeat_support(&first)?;
    }
    if !repeat_support
        && runner
            .q
            .flow
            .contains_key(&crate::config::FlowScreen::QuestMenu)
    {
        let first = device
            .frames
            .as_slice()
            .first()
            .context("再生画像がありません")?
            .clone()
            .read(&device.base, 0)?;
        if device.vision.observe(&first, &device.catalog)?.screen == "quest_menu" {
            let menu = device.observe()?;
            crate::mirror::same_target(&menu, &device.observe()?)?;
            runner.enter_quest_menu()?;
        }
    }
    drive(&mut device, &mut runner, &mut journal, &cancel)?;
    let mut summary = json!({"planned_count": device.planned, "wins": runner.run.wins, "finished": runner.run.finished});
    if repeat_support {
        summary["initial_wins"] = json!(1);
        summary["wins"] = json!(runner.run.wins.checked_sub(1).context("再生勝利数不正")?);
    }
    if runner.q.loot.is_some() {
        summary["loot"] = json!(runner.run.loot);
    }
    println!("{summary}");
    Ok(())
}
