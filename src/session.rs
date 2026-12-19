//! All input paths converge here. Read-only inspection never calls send.
pub mod confirmation;
mod fga_loot;
mod fine_tune;
mod import_turns;
mod migrate;
pub mod monitor_pause;
pub mod monitor_stop;
#[cfg(test)]
mod opening_tests;
pub mod recognition_area;
pub(crate) mod recording;
mod replay;

use monitor_stop::Request;

use crate::{
    Decision, Intent,
    catalog::{self, Catalog},
    config::{self, Quest},
    journal::{Event, Journal, Run, RunProfile},
    mirror::{CheckedIntent, Mirror, guard, guard_animation_skip},
    runner::Runner,
    support,
    vision::{Frame, Observation, Vision},
};
use anyhow::{Context, Result, bail, ensure};
use clap::Subcommand;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Subcommand)]
pub enum Command {
    /// Save one read-only window capture under .local/calibration (no taps)
    Capture,
    /// Validate YAML, registered assets and pinned dependencies without opening a device
    Check {
        yaml: PathBuf,
        /// Check quest settings without requiring a local catalog or device
        #[arg(long)]
        yaml_only: bool,
        /// Print just the SHA-256 after all local checks pass.
        #[arg(long, conflicts_with = "yaml_only")]
        print_digest: bool,
    },
    /// Preview material icon crops from a saved loot PNG and pinned FGA drawable directory
    MaterialCandidates { image: PathBuf, drawable: PathBuf },
    /// Convert an FGA skillCommand string to a quest turns YAML fragment offline
    ImportTurns { skill_command: String },
    /// Compile monitor reward settings from stdin JSON without touching a device
    FgaLootPolicy,
    /// Compile monitor Fine-Tune settings from stdin JSON and report the engine's effective values
    FgaFineTune,
    /// Print the quest notes exactly as parsed from the YAML
    Notes { yaml: PathBuf },
    /// Read one frame, or classify a saved PNG offline
    Inspect {
        yaml: PathBuf,
        #[arg(long)]
        image: Option<PathBuf>,
    },
    /// Replay saved PNGs through the live decision loop without connecting to a device
    Replay {
        yaml: PathBuf,
        manifest: PathBuf,
        /// Recognize a sparse set of saved frames without running decisions
        #[arg(long)]
        observe_only: bool,
        /// Replay from the repeat support list after one synthetic win in a disposable journal
        #[arg(long, conflicts_with = "observe_only")]
        repeat_support: bool,
    },
    /// Start at the support selection screen
    Run {
        yaml: PathBuf,
        /// Require the approved settings and assets, and no run after the approval.
        #[arg(long, conflicts_with = "repeat_refill")]
        expected_digest: Option<String>,
        /// The finished run of these settings that the approval followed.
        #[arg(long, requires = "expected_digest")]
        previous_run: Option<String>,
        /// Begin on a verified AP shortage after choosing repeat.
        #[arg(long)]
        repeat_refill: bool,
        /// Confirm one precisely configured fruit, then stop before selecting support.
        #[arg(long, requires = "repeat_refill")]
        stop_after_refill: bool,
        /// Attest the same existing battle, party and targets for all known opening buffs. Do not send a new departure.
        #[arg(long, requires = "expected_digest", conflicts_with = "repeat_refill")]
        adopt_verified_opening: bool,
        /// Continue from the last verified completed win, with a new bounded batch.
        #[arg(long, requires = "expected_digest", conflicts_with_all = ["repeat_refill", "adopt_verified_opening"])]
        after_finished_win: Option<String>,
    },
    /// Verify legacy YAML and template digest offline; --apply attaches the budget to this run
    MigrateProfile {
        id: String,
        #[arg(long)]
        apply: bool,
    },
    /// Record a manually verified result, without connecting to the device
    Resolve {
        id: String,
        #[arg(long)]
        departure: u64,
        #[arg(long, value_parser = ["victory", "abort"])]
        outcome: String,
    },
    /// Record independently verified manual fruit use without connecting to the device
    ReconcileAp {
        id: String,
        #[arg(long)]
        fruit: config::Fruit,
        #[arg(long)]
        used: std::num::NonZeroU32,
        #[arg(long)]
        receipt: String,
    },
    /// Resume a stopped run with the same settings and remaining limits
    Resume {
        id: String,
        #[arg(long, conflicts_with = "close")]
        expected_revision: Option<i64>,
        #[arg(long)]
        close: bool,
        /// Confirm the same account, quest and party on turn one. A pending support pick will count as one departure after verification.
        #[arg(long, conflicts_with = "close")]
        turn_one: bool,
        /// Verify results twice and reconcile an outstanding victory before continuing
        #[arg(long, conflicts_with_all = ["close","turn_one"])]
        results: bool,
        /// Resume on support selection after accepting the repeat dialog
        #[arg(long, conflicts_with_all = ["close","turn_one","results"])]
        repeat_support: bool,
        /// Verify the party after a manual initial support selection and ask before starting.
        #[arg(long, conflicts_with_all=["close","turn_one","results","repeat_support","repeat_refill"])]
        manual_party: bool,
        #[arg(long, conflicts_with_all = ["close","turn_one","results","repeat_support"])]
        repeat_refill: bool,
        /// Explicitly finish a verified friend prompt before this batch's first departure.
        #[arg(long, conflicts_with_all = ["close","turn_one","results","repeat_support","repeat_refill","manual_party"])]
        predeparture_friend_result: bool,
    },
}

#[derive(Debug)]
struct DeferredStop(&'static str);

impl std::fmt::Display for DeferredStop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for DeferredStop {}

pub trait Device {
    fn select_battle(&mut self, _party: &str) -> Result<()> {
        Ok(())
    }
    fn observe(&mut self) -> Result<Observation>;
    fn send(&mut self, input: CheckedIntent) -> Result<()>;
    fn stop_request(&self) -> Result<Option<Request>> {
        Ok(None)
    }
    fn send_guarded(
        &mut self,
        input: CheckedIntent,
        stop_at_boundary: bool,
        admit: impl FnOnce(Option<Request>) -> Result<()>,
    ) -> Result<()>
    where
        Self: Sized,
    {
        admit(self.stop_request()?)?;
        verify_stop_after_reservation(self.stop_request()?, stop_at_boundary)?;
        self.send(input)
    }
    fn save_loot(&self, _run: &Run, _frame_id: u64, _page: Option<usize>) -> Result<()> {
        Ok(())
    }
    fn save_bond(&self, _run: &Run, _observation: &Observation) -> Result<()> {
        Ok(())
    }
    fn save_diagnostic(&mut self, _observation: &Observation) {}
    fn accept_departure(&mut self, quest: &Quest, wins: u64) -> Result<()> {
        println!(
            "出撃確認待ち　{} / {} / {}周目。実機の条件を確認し「出撃」と入力。空欄で中止",
            quest.quest,
            quest.party,
            wins + 1
        );
        approve_confirmation(std::io::stdin().lock(), confirmation::Kind::Start)
    }
    fn confirm_input(
        &mut self,
        quest: &Quest,
        run: &Run,
        kind: confirmation::Kind,
        _before: &Observation,
    ) -> Result<confirmation::Outcome> {
        ensure!(
            kind.command_spell_slot().is_none() && kind != confirmation::Kind::Quartz,
            "令呪には専用の手動承認が必要です"
        );
        self.accept_departure(quest, run.wins)
            .map(|()| confirmation::Outcome::Approved)
    }
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn pause(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
    fn await_active(&mut self) -> Result<()> {
        Ok(())
    }
    fn exhausted(&self) -> bool {
        false
    }
}
struct Live {
    path: PathBuf,
    root: PathBuf,
    digest: String,
    mirror: Mirror,
    vision: Vision,
    catalog: Catalog,
    cancel: Arc<AtomicBool>,
    monitor_stop: Option<fs::File>,
    confirmations: Option<confirmation::Channel>,
    approved_epoch: Option<u64>,
    diagnostics: Option<recording::Recorder>,
}
fn persist_loot(path: &Path, png: &[u8]) -> Result<()> {
    let dir = path.parent().context("戦利品の保存先がありません")?;
    fs::create_dir_all(dir)?;
    let mut image = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut image, png)?;
    match image.persist_noclobber(path) {
        Ok(_) => Ok(()),
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
            ensure!(
                fs::read(path)? == png,
                "同じ戦利品ページに異なる保存画像があります"
            );
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

impl Device for Live {
    fn await_active(&mut self) -> Result<()> {
        self.mirror.await_active(&mut self.vision).map(|_| ())
    }

    fn now(&self) -> Instant {
        self.mirror
            .pause
            .as_ref()
            .map_or_else(Instant::now, monitor_pause::Gate::now)
    }

    fn select_battle(&mut self, party: &str) -> Result<()> {
        self.catalog.select_battle(party)
    }
    fn observe(&mut self) -> Result<Observation> {
        self.mirror.observe_live(&mut self.vision, &self.catalog)
    }
    fn save_loot(&self, run: &Run, frame_id: u64, page: Option<usize>) -> Result<()> {
        let png = self.vision.loot_screenshot(frame_id)?;
        let dir = self.root.join("loot").join(&run.id);
        let suffix = page.map_or_else(String::new, |i| format!("-page-{}", i + 1));
        persist_loot(&dir.join(format!("{}{suffix}.png", run.departure)), &png)
    }
    fn save_bond(&self, run: &Run, observation: &Observation) -> Result<()> {
        let (_, png) = self
            .vision
            .bond_png
            .as_ref()
            .filter(|(id, _)| *id == observation.id)
            .context("照合した絆画面の画像がありません")?;
        recording::save_bond(self.root.as_path(), run, observation, png)
    }
    fn save_diagnostic(&mut self, observation: &Observation) {
        let Some(recording) = &mut self.diagnostics else {
            return;
        };
        let Some((id, png)) = self.vision.diagnostic_png.take() else {
            return;
        };
        if id != observation.id {
            return;
        }
        match recording.save(observation, &png) {
            Ok(continue_recording) => self.vision.capture_diagnostics = continue_recording,
            Err(error) => {
                eprintln!("診断画像の保存を停止 {error:#}");
                self.vision.capture_diagnostics = false;
            }
        }
    }
    fn send(&mut self, input: CheckedIntent) -> Result<()> {
        self.send_guarded(input, false, |request| {
            ensure!(request != Some(Request::Immediate), "手動停止");
            Ok(())
        })
    }

    fn stop_request(&self) -> Result<Option<Request>> {
        read_stop(self.monitor_stop.as_ref())
    }

    fn confirm_input(
        &mut self,
        quest: &Quest,
        run: &Run,
        kind: confirmation::Kind,
        before: &Observation,
    ) -> Result<confirmation::Outcome> {
        let spell = kind.command_spell_slot();
        let quartz = kind == confirmation::Kind::Quartz;
        if quartz {
            ensure!(
                quest.allow_quartz
                    && quest.confirm_departure
                    && quest.mirrored
                    && before.selected == Some(config::Fruit::Quartz)
                    && before.quantity == Some(1),
                "聖晶石の使用条件を満たしていません"
            );
        }
        if spell.is_some() {
            ensure!(
                quest.mirrored && quest.confirm_departure,
                "令呪にはミラーリングと個別承認が必要です"
            );
        }
        let Some(channel) = &self.confirmations else {
            if spell.is_some() || quartz {
                if let Some(slot) = spell {
                    println!(
                        "令呪の使用確認　{} / {} / 前衛 {}。令呪を1画使いNPをチャージします。「令呪{}」で承認。空欄で中止",
                        quest.quest, quest.party, slot, slot
                    );
                } else {
                    println!(
                        "{} / {}　AP回復に聖晶石を1個使います。「聖晶石1」で今回だけ承認。空欄で中止",
                        quest.quest, quest.party
                    );
                }
                let (sender, receiver) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = sender.send(approve_confirmation(std::io::stdin().lock(), kind));
                });
                let mut check = Instant::now();
                loop {
                    ensure!(!self.cancel.load(Ordering::SeqCst), "手動停止");
                    match receiver.recv_timeout(Duration::from_millis(50)) {
                        Ok(reply) => return reply.map(|()| confirmation::Outcome::Approved),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                            bail!("個別承認を受け取れません")
                        }
                    }
                    if check.elapsed() >= Duration::from_millis(500) {
                        crate::mirror::same_target(before, &self.observe()?)
                            .context("個別承認中に画面が変わりました")?;
                        check = Instant::now();
                    }
                }
            }
            return self
                .accept_departure(quest, run.wins)
                .map(|()| confirmation::Outcome::Approved);
        };
        let mut pending = channel.publish(&run.id, kind)?;
        let mut witness = before.clone();
        let mut check = Instant::now();
        loop {
            ensure!(!self.cancel.load(Ordering::SeqCst), "手動停止");
            match self.stop_request()? {
                Some(Request::Immediate) => bail!("手動停止"),
                Some(Request::AfterRun) if quartz => bail!("聖晶石の使用前に停止しました"),
                Some(Request::AfterRun) if spell.is_some() => bail!("令呪の使用前に停止しました"),
                Some(Request::AfterRun) => return Ok(confirmation::Outcome::StoppedAfterRun),
                None => {}
            }
            let epoch = self.mirror.await_active(&mut self.vision)?;
            if epoch != witness.pause_epoch {
                drop(pending);
                let resumed = self.observe()?;
                crate::mirror::same_target(&witness, &resumed)
                    .context("一時停止後に承認画面が変わりました")?;
                witness = resumed;
                pending = self
                    .confirmations
                    .as_ref()
                    .context("承認先がありません")?
                    .publish(&run.id, kind)?;
                check = Instant::now();
                continue;
            }
            match pending.answer()? {
                Some(
                    confirmation::Answer::Approve
                    | confirmation::Answer::CommandSpell(_)
                    | confirmation::Answer::Quartz,
                ) => {
                    self.approved_epoch = Some(epoch);
                    return Ok(confirmation::Outcome::Approved);
                }
                Some(confirmation::Answer::Reject) if quartz => {
                    bail!("聖晶石の使用を取り消しました")
                }
                Some(confirmation::Answer::Reject) if spell.is_some() => {
                    bail!("令呪の承認を取り消しました")
                }
                Some(confirmation::Answer::Reject) => bail!("出撃確認を取り消しました"),
                None => {}
            }
            if check.elapsed() >= Duration::from_millis(500) {
                crate::mirror::same_target(&witness, &self.observe()?).context(if quartz {
                    "聖晶石の承認中に画面が変わりました"
                } else if spell.is_some() {
                    "令呪の承認中に画面が変わりました"
                } else {
                    "出撃確認中に画面が変わりました"
                })?;
                check = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn send_guarded(
        &mut self,
        input: CheckedIntent,
        stop_at_boundary: bool,
        admit: impl FnOnce(Option<Request>) -> Result<()>,
    ) -> Result<()> {
        unchanged(&self.path, &self.root, &self.digest)?;
        let monitor_stop = self.monitor_stop.as_ref();
        let observation = self.mirror.send_guarded(
            input,
            &mut self.vision,
            &self.catalog,
            &self.cancel,
            (stop_at_boundary, self.approved_epoch.take()),
            || admit_with_stop_check(monitor_stop, stop_at_boundary, admit),
        )?;
        if let Some(observation) = observation {
            if observation.screen == "skill_animation" {
                eprintln!("[SKILL_SKIP_SENT] 確認したスキル演出にタップを送信");
            }
            if let Some(area) = self.vision.recognition_area.as_mut() {
                area.action_completed();
            }
            if observation.screen != "loot" {
                self.save_diagnostic(&observation);
            }
        }
        Ok(())
    }
}

fn report(o: &Observation, q: &Quest, ce: Option<u32>) {
    println!("画面 {} / Wave {:?} / AP {:?}", o.screen, o.wave, o.ap);
    if q.natural_ap_wait_secs.is_some() {
        if let Some(ap) = o.repeat_ap {
            println!(
                "連続出撃　現在AP {}/{} / 消費AP {}",
                ap.current, ap.cap, ap.cost
            );
        }
        if matches!(o.screen.as_str(), "refill_top" | "refill") {
            println!(
                "AP回復の閉じるボタン {}",
                if o.refill_close_at.is_some() {
                    "一致"
                } else {
                    "未確認"
                }
            );
        }
    }
    if let Some(loot) = &o.loot {
        println!("照合した戦利品 {loot:?}");
    }
    if o.screen == "party" {
        println!(
            "編成と開始ボタンの照合 {}",
            if o.party_ok { "一致" } else { "未確認" }
        );
        if let Some(target) = q.party_selection {
            match o.verified_party_selection(target) {
                Some(evidence) => println!("編成枠 {} / 指定 {target}", evidence.current),
                None => println!("編成枠 未確認 / 指定 {target}"),
            }
        }
    }
    if let Some(position) = o.scroll_position {
        println!(
            "一覧の位置 {position} / 下端Lv {:?} / 探索範囲の末尾 {}",
            o.last_level, o.end
        );
    }
    if o.screen == "support" && o.support_empty {
        println!("サポートなしの表示を確認しました");
    } else if o.screen == "support" && o.rows.is_empty() {
        println!("この画面で条件に合うサーヴァント・宝具を読み取れませんでした");
    }
    let number = |n: Option<u32>| n.map_or_else(|| "?".to_string(), |v| v.to_string());
    if o.screen == "cards" {
        println!(
            "宝具 {:?} / 選択済み {}枚 / 通常カード {:?}",
            o.nps, o.picks, o.cards
        );
        if let Some(selected) = o.selected_widgets {
            println!("選択位置（選択順） {selected:?}");
        }
        if q.uses_card_affinity() {
            println!("通常カードの相性 {:?}", o.card_affinities);
        }
    }
    if o.screen == crate::battle::stage::UNREAD {
        println!(
            "戦闘画面（戦闘情報・Attack・スキル）を確認。Wave {} / ターン {} は数字の手本の下限に届きません。この実行が記録した出撃の直後に限り Wave 1・ターン1 として扱い、再開では扱いません",
            number(o.wave.map(u32::from)),
            number(o.turn)
        );
    }
    if matches!(o.screen.as_str(), "battle" | "battle_unread") {
        println!(
            "サーヴァントスキル　使用可 {:?} / 使用済み {:?}",
            o.ready, o.spent
        );
        let panel = match o.master_open {
            Some(true) => "開",
            Some(false) => "閉",
            None => "不明",
        };
        println!(
            "ターン {} / 敵の枠 {:?} / 選択中 {} / マスタースキル {}",
            number(o.turn),
            o.enemies,
            number(o.enemy_target.map(u32::from)),
            panel
        );
        if o.master_open == Some(true) {
            println!(
                "マスタースキルの手本一致　使用可 {:?} / 使用済み {:?}",
                o.master_ready, o.master_spent
            );
        }
    }
    let mark = |v| match v {
        Some(true) => "○",
        Some(false) => "×",
        None => "?",
    };
    let tracks_bond_effect = q.support.bond_ce_effect.is_some()
        || q.support
            .routes
            .iter()
            .any(|route| route.bond_ce_effect.is_some());
    for (i, r) in o.rows.iter().enumerate() {
        if !q.support.routes.is_empty() {
            println!(
                "フレンド別名 {}",
                r.player_alias.as_deref().unwrap_or("未照合")
            );
        }
        println!(
            "候補 {} {} Lv.{} 宝具Lv.{} スキル {} → {}",
            i + 1,
            r.name.as_deref().unwrap_or("指定なし"),
            number(r.level),
            number(r.np_level),
            r.skills.map(number).join("/"),
            support::reason(r, q, ce).unwrap_or_else(|| support::route(r, q, ce)
                .map_or("一致", |i| q.support.routes[i].label.as_str()))
        );
        println!(
            "  冠位 {} / クラススコア {} / グランドスコア {} / フレンド {}",
            mark(r.grand),
            number(r.class_score),
            number(r.grand_score),
            mark(r.friend)
        );
        println!(
            "  礼装ID {} 凸 {} / 絆NP50% {} / 報酬礼装一致 {} 凸 {}",
            number(r.ce),
            mark(r.mlb),
            mark(r.bond_np50),
            mark(r.reward_ce_matched),
            mark(r.reward_mlb)
        );
        if tracks_bond_effect {
            println!(
                "  絆礼装の通常効果 {}",
                mark(r.bond_ce_effect.map(|_| true))
            );
        }
        if !q.support.preferred_ces.is_empty()
            || q.support
                .routes
                .iter()
                .any(|route| !route.preferred_ces.is_empty())
        {
            println!(
                "  優先礼装 通常 {} / 報酬 {}",
                r.preferred_normal_ce.as_deref().unwrap_or("未照合"),
                r.preferred_reward_ce.as_deref().unwrap_or("未照合"),
            );
        }
    }
}
pub fn inspect(d: &mut impl Device, q: &Quest, ce: Option<u32>) -> Result<()> {
    let o = d.observe()?;
    report(&o, q, ce);
    Ok(())
}
pub fn safe_resume(j: &mut Journal, id: &str, digest: &str, o: &Observation) -> Result<Run> {
    ensure!(o.screen == "support", "サポート選択画面で再開してください");
    let run = j.resume(id, digest)?;
    ensure!(
        !run.flow_reserved.contains(&config::FlowScreen::QuestMenu),
        "クエスト選択が未確定です"
    );
    ensure!(
        !run.must_resume_repeat(),
        "連続出撃のサポート選択では --repeat-support で再開してください"
    );
    if run.awaiting_manual_party()
        && o.geometry.window != 0
        && o.capture_origins.is_some()
        && !o.screen_overlap
    {
        return j.apply(id, Event::LeaveManualParty);
    }
    Ok(run)
}
fn approve_confirmation(mut input: impl std::io::BufRead, kind: confirmation::Kind) -> Result<()> {
    if kind == confirmation::Kind::Quartz {
        let mut reply = String::new();
        input.read_line(&mut reply)?;
        ensure!(
            matches!(reply.as_str(), "聖晶石1\n" | "聖晶石1\r\n"),
            "聖晶石の使用を中止しました"
        );
    } else if let Some(slot) = kind.command_spell_slot() {
        let mut reply = String::new();
        input.read_line(&mut reply)?;
        let line = reply
            .strip_suffix('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line));
        ensure!(
            line == Some(format!("令呪{slot}").as_str()),
            "令呪の使用を中止しました"
        );
    } else {
        let reply = input.lines().next().transpose()?;
        ensure!(reply.as_deref() == Some("出撃"), "出撃を中止しました");
    }
    Ok(())
}
// Sleeps are interruptible. Do not scale observation deadlines, AP timers,
// the skill animation window or the number of retries.
fn wait_for_feedback(
    device: &mut impl Device,
    mut delay: Duration,
    cancel: &AtomicBool,
) -> Result<()> {
    while !delay.is_zero() {
        ensure!(
            !cancel.load(Ordering::SeqCst) && device.stop_request()? != Some(Request::Immediate),
            "手動停止"
        );
        device.await_active()?;
        let chunk = delay.min(Duration::from_millis(100));
        device.pause(chunk);
        delay -= chunk;
    }
    Ok(())
}
#[derive(Clone, Copy)]
enum SpentSkill {
    Servant(u8),
    Master(u8),
}

struct SkillAftermath {
    before: Observation,
    slot: SpentSkill,
}
impl SkillAftermath {
    fn after_sent(before: &Observation, action: &Intent) -> Option<Self> {
        let slot = match *action {
            Intent::Skill(servant @ 1..=3, skill @ 1..=3)
            | Intent::SkillChoiceOpen(servant @ 1..=3, skill @ 1..=3) =>
                SpentSkill::Servant((servant - 1) * 3 + skill),
            Intent::MasterSkill(skill @ 1..=3) => SpentSkill::Master(skill),
            _ => return None,
        };
        let ready = match slot {
            SpentSkill::Servant(k) => before.ready.contains(&k) && !before.spent.contains(&k),
            SpentSkill::Master(k) => before.master_ready.contains(&k) && !before.master_spent.contains(&k),
        };
        (ready && before.screen == "battle" && before.wave.is_some() && before.turn.is_some()
            && crate::vision::CaptureView::capture(before).is_some())
            .then(|| Self { before: before.clone(), slot })
    }

    fn same_view(&self, now: &Observation) -> bool {
        now.id > self.before.id
            && crate::vision::CaptureView::capture(&self.before).is_some_and(|view| view.continues(now))
    }

    /// A skill's own spent badge, not simply a dimmed icon, is the early
    /// release signal. The next action still runs its usual guarded check.
    fn has_settled(&self, now: &Observation) -> bool {
        self.same_view(now) && now.screen == "battle"
            && now.wave == self.before.wave && now.turn == self.before.turn
            && match self.slot {
                SpentSkill::Servant(k) => now.spent.contains(&k) && !now.ready.contains(&k),
                SpentSkill::Master(k) => now.master_spent.contains(&k) && !now.master_ready.contains(&k),
            }
    }
}
const SKILL_ANIMATION_OBSERVE_LIMIT: Duration = Duration::from_millis(3200);

fn settle_first_support_replan(
    d: &mut impl Device,
    runner: &Runner,
    change: &crate::mirror::SupportHeadChanged,
    cancel: &AtomicBool,
) -> Result<Observation> {
    let mut anchor: Option<(Observation, usize)> = None;
    let mut count = 0;
    let mut last_id = None;
    for _ in 0..4 {
        wait_for_feedback(d, Duration::from_millis(120), cancel)?;
        let live = d.observe()?;
        ensure!(
            change.permits_fresh_read(&live) && last_id.is_none_or(|prev| live.id > prev),
            "サポートの再判定中に画面・寸法が変わりました（未送信）"
        );
        last_id = Some(live.id);
        let Some(support::Choice::PickFirst(index)) = runner.visible_support(&live) else {
            count = 0;
            anchor = None;
            continue;
        };
        // Compare to the same anchor throughout, not a drifting chain.
        if anchor.as_ref().is_some_and(|(first, i)| {
            crate::mirror::matching_pick_first(first, &live, *i) == Some(index)
        }) {
            count += 1;
            if count == 3 {
                return Ok(live);
            }
        } else {
            anchor = Some((live, index));
            count = 1;
        }
    }
    bail!("サポートの先頭候補が3回一致しません（未送信）")
}

pub fn drive(
    d: &mut impl Device,
    r: &mut Runner,
    j: &mut Journal,
    cancel: &AtomicBool,
) -> Result<()> {
    drive_inner(d, r, j, cancel, None)
}

fn drive_inner(
    d: &mut impl Device,
    r: &mut Runner,
    j: &mut Journal,
    cancel: &AtomicBool,
    refill_only: Option<config::Fruit>,
) -> Result<()> {
    let mut last = d.now();
    let mut entering = false;
    let timing = r.q.timing;
    let gesture_wait = |input: &CheckedIntent| {
        timing.scaled(timing.gestures.milliseconds(input.method() == "swipe"))
    };
    let mut timing_departure = None;
    let mut delayed_turns = std::collections::BTreeSet::new();
    let accelerate =
        r.q.mirrored && timing.skip_skill && std::env::var_os("FGO_NO_SKILL_SKIP").is_none();
    let mut pending_skill: Option<SkillAftermath> = None;
    let mut targeted_skill: Option<SkillAftermath> = None;
    let mut final_card: Option<Observation> = None;
    let clear_skip =
        r.q.mirrored && timing.skip_clear && std::env::var_os("FGO_NO_CLEAR_SKIP").is_none();
    let mut fresh_first_support = None;
    while !d.exhausted() || fresh_first_support.is_some() {
        ensure!(!cancel.load(Ordering::SeqCst), "手動停止");
        let replanning_support = fresh_first_support.is_some();
        let before = match fresh_first_support.take() {
            Some(snapshot) => snapshot,
            None => d.observe()?,
        };
        let request = d.stop_request()?;
        ensure!(request != Some(Request::Immediate), "手動停止");
        if let Some(card) = final_card.take()
            && d.now().duration_since(last) < Duration::from_secs(90)
            && crate::vision::CaptureView::capture(&card)
                .is_some_and(|view| view.continues(&before))
            && r.run.active
        {
            match before.screen.as_str() {
                "unknown" | "loading" | "cards" => final_card = Some(card),
                "enemy_clear" => {
                    let skip = guard_animation_skip(&card, &before)?;
                    ensure!(!cancel.load(Ordering::SeqCst), "手動停止");
                    let pause = gesture_wait(&skip);
                    d.send(skip)?;
                    wait_for_feedback(d, pause, cancel)?;
                    continue;
                }
                _ => {}
            }
        }
        if let Some(skill) = pending_skill.take() {
            let elapsed = d.now().duration_since(last);
            if skill.has_settled(&before) {
                eprintln!("[SKILL_HUD_READY] 使用済みを確認、待機を切り上げ +{}ms", elapsed.as_millis());
            } else if !skill.same_view(&before) || elapsed >= SKILL_ANIMATION_OBSERVE_LIMIT {
                // Never tap an unidentified screen, even if it followed a skill.
                eprintln!("演出タップ見送り 証拠なしまたは検出期限 +{}ms", elapsed.as_millis());
            } else {
                match before.screen.as_str() {
                    "battle" if before.wave == skill.before.wave && before.turn == skill.before.turn => {
                        pending_skill = Some(skill);
                        continue;
                    }
                    "unknown" | "loading" => {
                        pending_skill = Some(skill);
                        continue;
                    }
                    "skill_animation" => {
                        match guard_animation_skip(&skill.before, &before) {
                            Ok(skip) => {
                                ensure!(!cancel.load(Ordering::SeqCst)
                                    && d.stop_request()? != Some(Request::Immediate), "手動停止");
                                let pause = gesture_wait(&skip);
                                d.send(skip)?;
                                wait_for_feedback(d, pause, cancel)?;
                                eprintln!("[SKILL_SKIP_CHECKED] 実行後 +{}ms で確認済み演出を処理",
                                    d.now().duration_since(last).as_millis());
                            }
                            Err(e) => eprintln!("演出タップ見送り {e}"),
                        }
                        continue;
                    }
                    _ => {} // A target, a decision dialog, or a new turn is handled normally.
                }
            }
        }
        let opening = entering && matches!(before.screen.as_str(), "battle" | "party");
        let empty_support = before.verified_empty_support();
        let support_list = before.screen == "support"
            && r.searching_support()
            && (before.scroll_position.is_some() || empty_support);
        let verify_list_or_opening = (opening || support_list)
            && r.q.mirrored
            && (replanning_support || d.now().duration_since(last) < Duration::from_secs(120));
        ensure!(
            !replanning_support || verify_list_or_opening,
            "サポート再判定後に再照合できません（未送信）"
        );
        // Refreshing the list can change a row even when the scrollbar is still.
        // Verify before step() commits a pick, scroll or refresh to the runner.
        let verified_list_or_opening = if verify_list_or_opening {
            let check = d.observe()?;
            ensure!(
                before.geometry == check.geometry && check.id > before.id,
                "表示待機中の画面変更"
            );
            let stable_pick = support_list
                && match r.visible_support(&before) {
                    Some(support::Choice::Pick(i)) => {
                        crate::mirror::matching_pick(&before, &check, i).is_some()
                    }
                    Some(support::Choice::PickFirst(i)) => {
                        crate::mirror::matching_pick_first(&before, &check, i).is_some()
                    }
                    _ => false,
                };
            if replanning_support {
                ensure!(
                    stable_pick
                        && matches!(r.visible_support(&check), Some(support::Choice::PickFirst(_))),
                    "サポート再判定後の新しい先頭候補が変わりました（未送信）"
                );
            }
            if !stable_pick && let Err(e) = crate::mirror::same_target(&before, &check) {
                if support_list {
                    ensure!(
                        (check.screen == "support"
                            || (empty_support
                                && matches!(check.screen.as_str(), "unknown" | "loading")))
                            && check.capture_origins == before.capture_origins,
                        "一覧から画面が変わりました"
                    );
                    eprintln!("一覧を再判定 {e}");
                }
                continue;
            }
            entering = false;
            Some(check)
        } else {
            None
        };
        let verified_list = if support_list {
            verified_list_or_opening.clone()
        } else {
            None
        };
        if before.screen == config::FlowScreen::WithdrawEnd.label() && r.run.withdrawing() {
            crate::mirror::same_target(&before, &d.observe()?)?;
        }
        let capture_bond = r.captures_bond(&before);
        let terminal_reward = r.terminal_reward(&before);
        let verified_reward = if capture_bond || terminal_reward {
            let check = d.observe()?;
            if capture_bond && crate::mirror::bond_transition(&before, &check) {
                continue;
            }
            crate::mirror::same_target(&before, &check)?;
            ensure!(
                !cancel.load(Ordering::SeqCst) && d.stop_request()? != Some(Request::Immediate),
                "手動停止"
            );
            if capture_bond {
                d.save_bond(&r.run, &check)?;
            }
            Some(check)
        } else {
            None
        };
        let verified_loot = if before.screen == "loot" && r.awaiting_loot() {
            let check = d.observe()?;
            crate::mirror::same_target(&before, &check)?;
            if r.validate_loot(&check).is_ok() {
                if r.q.loot.as_ref().is_some_and(|loot| loot.save_png) {
                    d.save_loot(&r.run, check.id, check.loot_page.as_ref().map(|p| p.index))?;
                }
                d.save_diagnostic(&check);
            }
            Some(check)
        } else {
            None
        };
        let initial_support_party = r.initial_support_party(&before);
        let started = d.now();
        let stop_reason = r.stop_after_run(&before);
        if let Some(reason) = stop_reason
            && (request == Some(Request::AfterRun) || d.stop_request()? == Some(Request::AfterRun))
        {
            if reason == monitor_stop::AFTER_RESULTS
                || (initial_support_party && verified_list_or_opening.is_none())
            {
                crate::mirror::same_target(&before, &d.observe()?)?;
            }
            ensure!(
                !cancel.load(Ordering::SeqCst) && d.stop_request()? != Some(Request::Immediate),
                "手動停止"
            );
            if initial_support_party {
                r.record(j, Event::InitialSupportParty)?;
            }
            r.record(j, Event::Stop(reason.into()))?;
            return Ok(());
        }
        let verified_party = if initial_support_party {
            let check = match &verified_list_or_opening {
                Some(check) if before.screen == "party" => check.clone(),
                _ => {
                    let check = d.observe()?;
                    crate::mirror::same_target(&before, &check)?;
                    check
                }
            };
            r.record(j, Event::InitialSupportParty)?;
            Some(check)
        } else {
            None
        };
        if r.initial_support_battle(&before) {
            if !verify_list_or_opening {
                crate::mirror::same_target(&before, &d.observe()?)?;
            }
            ensure!(
                !cancel.load(Ordering::SeqCst) && d.stop_request()? != Some(Request::Immediate),
                "手動停止"
            );
        }
        let decision = r.plan(&before, d.now().duration_since(last), j)?;
        if let Some(fruit) = refill_only {
            if r.run.usage.counts.get(&fruit) == Some(&1)
                && r.run.usage.pending.is_none()
                && r.run.usage.selection.is_none()
            {
                r.record(j, Event::Finish)?;
                println!("[AP_REFILL_ONLY_COMPLETE] {:?}を1個使用しました。サポート選択・出撃は行っていません。", fruit);
                return Ok(());
            }
            match &decision {
                Decision::Act(Intent::RefillTop | Intent::RefillBottom) | Decision::Wait | Decision::Stop(_) => {}
                Decision::Act(Intent::Apple(kind) | Intent::Confirm(kind)) if *kind == fruit => {}
                _ => bail!("[AP_REFILL_ONLY_STOP] 回復以外の操作は送信しません。消費状況を確認してください。"),
            }
        }
        ensure!(
            !replanning_support || matches!(decision, Decision::Act(Intent::PickFirst(_))),
            "サポート再判定後に候補を選べません（未送信）"
        );
        let action = match decision {
            Decision::Stop(why) => bail!("{why}"),
            Decision::Done => {
                if terminal_reward {
                    println!("{}", r.run.reason);
                }
                println!("完了 {}周 / 使用 {:?}", r.run.wins, r.run.usage.counts);
                if r.q.loot.is_some() {
                    println!("戦利品累計 {:?}", r.run.loot);
                }
                return Ok(());
            }
            Decision::Wait => {
                let delay = r
                    .natural_wait_limit()
                    .map_or(Duration::from_millis(250), |limit| {
                        limit
                            .saturating_sub(d.now().duration_since(last))
                            .min(Duration::from_secs(1))
                    });
                d.pause(delay);
                continue;
            }
            Decision::Act(intent) => intent,
        };
        let mut delayed_turn = false;
        if (timing.raid_turn_delay_secs > 0 || (r.q.mirrored && timing.before_turn_ms > 0))
            && r.run.active
            && let Some((wave, turn)) = r.turn_stage(&before)
        {
            if timing_departure != Some(r.run.departure) {
                timing_departure = Some(r.run.departure);
                delayed_turns.clear();
            }
            if delayed_turns.insert((wave, turn)) {
                // Same boundary as Battle.performBattle: once per turn,
                // before any skill, and always before the input recheck.
                let mut delay = Duration::from_secs(timing.raid_turn_delay_secs.into());
                if r.q.mirrored {
                    delay += timing.scaled(timing.before_turn_ms);
                }
                eprintln!(
                    "ターン開始待機 Wave {wave} / ターン {turn} / {}ms",
                    delay.as_millis()
                );
                wait_for_feedback(d, delay, cancel)?;
                ensure!(
                    !cancel.load(Ordering::SeqCst) && d.stop_request()? != Some(Request::Immediate),
                    "手動停止"
                );
                delayed_turn = true;
            }
        }
        if let Intent::Pick(index) = action
            && let Some(rank) = support::eligible_route(&before.rows[index], &r.q, r.ce(), r.repeat)
        {
            d.select_battle(&r.q.party)?;
            println!(
                "選択候補 {} / {}",
                index + 1,
                r.q.support.routes[rank].label
            );
        }
        match action {
            Intent::PickFirst(index) => println!("選択候補 {} / 先頭行", index + 1),
            Intent::Pick(_) | Intent::Scroll | Intent::Refresh => report(&before, &r.q, r.ce()),
            _ => {}
        }
        let card = r.q.mirrored
            && before.capture_origins.is_some()
            && matches!(action, Intent::Card(_) | Intent::Np(_));
        let verified_opening = if opening && !delayed_turn {
            verified_list_or_opening
        } else {
            None
        };
        let now = match verified_list
            .or(verified_loot)
            .or(verified_reward)
            .or(verified_party)
            .or(verified_opening)
        {
            None if card => before.clone(),
            Some(check) => check,
            None => d.observe()?,
        };
        // A level-up overlay may arrive between the victory and verification frames.
        // Re-observe instead of tapping through the transition.
        if action == Intent::Bond && crate::mirror::bond_transition(&before, &now) {
            r.bond_not_sent();
            eprintln!("絆画面の切り替わりを再確認（未送信）");
            continue;
        }
        if action == Intent::Exp && crate::mirror::exp_transition(&before, &now) {
            r.exp_not_sent();
            eprintln!("経験値画面のタッチ案内を再確認（未送信）");
            continue;
        }
        let checked = if card {
            crate::mirror::prepare_card(&now, action.clone())?
        } else {
            guard(&before, &now, action.clone())?
        };
        let confirm = r.confirmation_for(&action);
        let guarded_cost = matches!(
            action,
            Intent::CommandSpell(..) | Intent::Confirm(config::Fruit::Quartz)
        );
        if let Some(kind) = confirm {
            let answer = d.confirm_input(&r.q, &r.run, kind, &now)?;
            ensure!(!cancel.load(Ordering::SeqCst), "手動停止");
            if answer == confirmation::Outcome::StoppedAfterRun {
                ensure!(!guarded_cost, "消費前に停止しました");
                let reason = stop_reason.unwrap_or(monitor_stop::BEFORE_DEPARTURE);
                if reason == monitor_stop::AFTER_RESULTS {
                    checked.verify_latest(&d.observe()?)?;
                }
                ensure!(
                    !cancel.load(Ordering::SeqCst) && d.stop_request()? != Some(Request::Immediate),
                    "手動停止"
                );
                r.record(j, Event::Stop(reason.into()))?;
                return Ok(());
            }
            ensure!(
                checked.verify_for_send(|| d.observe())?.is_some(),
                "確認後に画面が変わりました"
            );
            last = d.now();
        }
        ensure!(!cancel.load(Ordering::SeqCst), "手動停止");
        if !matches!(action, Intent::Flow(_)) {
            entering = matches!(
                action,
                Intent::Start
                    | Intent::Pick(_)
                    | Intent::PickFirst(_)
                    | Intent::MasterSkill(_)
                    | Intent::Skill(..)
                    | Intent::Target(_)
                    | Intent::SkillChoicePick(..)
                    | Intent::SkillChoiceTarget(..)
            );
        }
        let pause = gesture_wait(&checked);
        let mut admission_started = false;
        let sent = d.send_guarded(checked, stop_reason.is_some() || guarded_cost, |request| {
            admission_started = true;
            ensure!(
                !cancel.load(Ordering::SeqCst) && request != Some(Request::Immediate),
                "手動停止"
            );
            ensure!(
                !guarded_cost || request != Some(Request::AfterRun),
                "消費前に停止しました"
            );
            if let Some(reason) = stop_reason
                && request == Some(Request::AfterRun)
            {
                return Err(DeferredStop(reason).into());
            }
            r.reserve_action(j, &action)?;
            match action {
                Intent::Apple(f) => r.record(
                    j,
                    Event::Select(f, now.ap, *now.stock.get(&f).context("在庫不明")?),
                )?,
                Intent::Confirm(f) if r.q.mirrored => r.record(
                    j,
                    Event::ReserveBatch(
                        f,
                        now.quantity.context("回復数不明")?,
                        crate::recovery::RefillAp {
                            current: now.ap.context("AP不明")?,
                            cap: now.ap_cap.context("AP上限不明")?,
                        },
                        r.q.ap_cost.context("クエストの消費AP不明")?,
                    ),
                )?,
                Intent::Confirm(f) => r.record(j, Event::Reserve(f))?,
                Intent::Flow(screen) => r.record(j, Event::ReserveFlow(screen))?,
                _ => {}
            }
            println!(
                "{} / {}周 / Wave {:?} / {:?} / 使用・予約 {:?}",
                r.run.id, r.run.wins, now.wave, action, r.run.usage.counts
            );
            Ok(())
        });
        if let Err(err) = sent {
            if let Some(change) = err.downcast_ref::<crate::mirror::SupportHeadChanged>()
                && matches!(action, Intent::PickFirst(_))
                && !replanning_support
                && !admission_started
                && r.first_pick_not_sent()
            {
                fresh_first_support = Some(settle_first_support_replan(d, r, change, cancel)?);
                entering = false;
                eprintln!("[SUPPORT_PICK_REPLAN] 新しい先頭候補を3回確認。未送信の操作は破棄");
                continue;
            }
            if let Some(stop) = err.downcast_ref::<DeferredStop>() {
                r.record(j, Event::Stop(stop.0.into()))?;
                return Ok(());
            }
            if action == Intent::Bond && err.is::<crate::mirror::BondTransition>() {
                r.bond_not_sent();
                eprintln!("{err}（未送信）");
                continue;
            }
            if action == Intent::Exp && err.is::<crate::mirror::ExpTransition>() {
                r.exp_not_sent();
                eprintln!("{err}（未送信）");
                continue;
            }
            return Err(err);
        }
        if action == Intent::CloseRefill
            && let Some(seconds) = r.q.natural_ap_wait_secs
        {
            println!("AP自然回復待ち（最大{seconds}秒）");
        }
        if action == Intent::Bond && now.screen == "bond_up" {
            eprintln!("絆レベルアップ確認済み");
        }
        eprintln!(
            "確認と送信 {}ms / 前回送信完了から {}ms",
            d.now().duration_since(started).as_millis(),
            d.now().duration_since(last).as_millis()
        );
        last = d.now();
        if clear_skip && card && now.picks == 2 && r.run.active {
            final_card = Some(now.clone());
        }
        if accelerate {
            match action {
                Intent::Skill(..) | Intent::SkillChoiceOpen(..) | Intent::MasterSkill(_) => {
                    let evidence = SkillAftermath::after_sent(&now, &action);
                    if r.awaiting_skill_choice() || matches!(action, Intent::SkillChoiceOpen(..)) {
                        targeted_skill = evidence;
                    } else {
                        targeted_skill = None;
                        pending_skill = evidence;
                    }
                }
                Intent::Target(_) | Intent::SkillChoiceTarget(..) if !r.awaiting_skill_choice() => {
                    pending_skill = targeted_skill.take().filter(|skill| skill.same_view(&now));
                }
                Intent::SkillChoicePick(..) => {}
                _ => targeted_skill = None,
            }
        }
        let settle = match action {
            Intent::RefreshConfirm => 2300,
            Intent::Skill(..) | Intent::MasterSkill(_) | Intent::Target(_) | Intent::SkillChoiceTarget(..)
                if pending_skill.is_some() => 0,
            Intent::MasterSkill(_) => timing.skill_ms.unwrap_or(2300),
            Intent::Skill(..) | Intent::SkillChoiceOpen(..) => timing
                .skill_ms
                .unwrap_or(if r.q.mirrored { 100 } else { 450 }),
            Intent::LootScroll | Intent::Scroll | Intent::ScrollTop | Intent::ScrollBack(_) => {
                timing.scroll_ms
            }
            Intent::Attack if r.q.mirrored => timing.before_cards_ms,
            Intent::DetailOpen(_) | Intent::DetailInfo(_) => timing.servant_details_wait_ms,
            Intent::DetailClose(_) => 250,
            Intent::OrderChangeConfirm(_) => timing.after_swap_ms,
            Intent::EnemyTarget(_) | Intent::MasterMenu(_) if r.q.mirrored => 100,
            Intent::Np(_) | Intent::Card(_) if r.q.mirrored => timing.card_ms,
            _ => 450,
        };
        wait_for_feedback(d, pause + timing.scaled(settle), cancel)?;
    }
    Ok(())
}
fn load(path: &Path, root: &Path, inspect_only: bool) -> Result<(Quest, Catalog, String)> {
    let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    load_yaml(&text, root, inspect_only)
}
fn load_yaml(text: &str, root: &Path, inspect_only: bool) -> Result<(Quest, Catalog, String)> {
    let q = if inspect_only {
        config::parse_for_inspect(text)?
    } else {
        config::parse(text)?
    };
    let cat = catalog::resolve(&q, root)?;
    let mut hash = Sha256::new();
    hash.update(text);
    hash.update(&cat.digest);
    Ok((q, cat, format!("{:x}", hash.finalize())))
}
fn unchanged(path: &Path, root: &Path, expected: &str) -> Result<()> {
    ensure!(
        load(path, root, false)?.2 == expected,
        "設定・手本が変更されています"
    );
    Ok(())
}

fn select_turn_one_battle(
    catalog: &mut Catalog,
    quest: &Quest,
    run: &Run,
    digest: &str,
) -> Result<()> {
    ensure!(
        run.digest == digest && (run.active || run.initial_support_pending),
        "出撃と設定が一致しません"
    );
    let route = run
        .battle_route
        .and_then(|i| quest.support.routes.get(i))
        .context("出撃時の分岐が不明")?;
    catalog.select_battle(route.party.as_deref().context("分岐の手本が不明")?)
}

fn reconcile(j: &mut Journal, run: &Run) -> Result<()> {
    let mut line = String::new();
    if let Some(f) = run.usage.pending {
        println!("{f:?} の現在の在庫数を確認し入力してください。空欄で中止");
        std::io::stdin().read_line(&mut line)?;
        j.apply(&run.id, Event::Reconcile(line.trim().parse()?))?;
    }
    let mut active = run.active;
    if run.initial_support_pending {
        println!("サポート選択で出撃したか確認してください（出撃 / 未出撃）。空欄で中止");
        line.clear();
        std::io::stdin().read_line(&mut line)?;
        match line.trim() {
            "出撃" => {
                j.apply(&run.id, Event::Depart)?;
                active = true;
            }
            "未出撃" => {
                j.apply(&run.id, Event::CancelInitialSupport)?;
            }
            _ => bail!("サポート選択が未確定です"),
        }
    }
    if active {
        println!("直前の出撃結果を入力してください（完了 / 中断）。空欄で中止");
        line.clear();
        std::io::stdin().read_line(&mut line)?;
        let e = match line.trim() {
            "完了" => Event::Victory,
            "中断" => Event::Abort,
            _ => bail!("未解決"),
        };
        j.apply(&run.id, e)?;
    } else if run.usage.pending.is_none() && run.usage.selection.is_some() {
        j.apply(&run.id, Event::Stop("未確定の選択を破棄".into()))?;
    }
    Ok(())
}
fn print_ap_budget(q: &Quest, run: &Run) {
    if !q.apples.is_empty() {
        let remaining: Vec<_> = q
            .apples
            .iter()
            .map(|apple| {
                let used = run
                    .usage
                    .counts
                    .get(&apple.kind)
                    .copied()
                    .unwrap_or_default();
                (apple.kind, apple.limit.saturating_sub(used))
            })
            .collect();
        println!("りんごの残り予算 {remaining:?}");
    }
}

fn admit_with_stop_check(
    file: Option<&fs::File>,
    stop_at_boundary: bool,
    admit: impl FnOnce(Option<Request>) -> Result<()>,
) -> Result<()> {
    admit(read_stop(file)?)?;
    verify_stop_after_reservation(read_stop(file)?, stop_at_boundary)
}

pub(crate) fn verify_stop_after_reservation(
    request: Option<Request>,
    stop_at_boundary: bool,
) -> Result<()> {
    match request {
        Some(Request::Immediate) => bail!("記録中に手動停止。送信を中止し、予約を保留します"),
        Some(Request::AfterRun) if stop_at_boundary => {
            bail!("記録中に周回終了後の停止。送信を中止し、予約を保留します")
        }
        _ => Ok(()),
    }
}

fn read_stop(file: Option<&fs::File>) -> Result<Option<Request>> {
    file.map(Request::read)
        .transpose()
        .map(Option::flatten)
        .context("停止要求を確認できません")
}

fn watch_monitor_stop(file: fs::File, cancel: Arc<AtomicBool>) {
    if matches!(Request::read(&file), Ok(Some(Request::Immediate)) | Err(_)) {
        cancel.store(true, Ordering::SeqCst);
        return;
    }
    std::thread::spawn(move || {
        while !cancel.load(Ordering::SeqCst) {
            if matches!(Request::read(&file), Ok(Some(Request::Immediate)) | Err(_)) {
                cancel.store(true, Ordering::SeqCst);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
}

fn await_monitor_start(
    path: &Path,
    mut ready: impl std::io::Read,
    pause: bool,
) -> Result<fs::File> {
    let file = fs::File::options()
        .read(true)
        .write(pause)
        .open(path)
        .context("停止要求ファイルを開けません")?;
    let mut token = [0];
    ready
        .read_exact(&mut token)
        .context("モニターが起動を中止しました")?;
    ensure!(
        &token == b"1"
            && file.metadata()?.is_file()
            && Request::read(&file)? != Some(Request::Immediate),
        "起動前に停止しました"
    );
    Ok(file)
}

pub fn execute(cmd: Command, root: &Path) -> Result<ExitCode> {
    if let Command::Replay {
        yaml,
        manifest,
        observe_only,
        repeat_support,
    } = &cmd
    {
        replay::execute(yaml, manifest, root, *observe_only, *repeat_support)?;
        return Ok(ExitCode::SUCCESS);
    }
    let launching = matches!(cmd, Command::Resume { .. } | Command::Run { .. });
    let monitor_can_pause =
        std::env::var_os("FGO_MONITOR_PAUSE").as_deref() == Some(std::ffi::OsStr::new("1"));
    let (stop_file, confirmations) =
        if launching && let Some(path) = std::env::var_os("FGO_MONITOR_STOP_FILE") {
            let path = Path::new(&path);
            let stop = await_monitor_start(path, std::io::stdin().lock(), monitor_can_pause)?;
            (Some(stop), Some(confirmation::Channel::create(path)?))
        } else {
            (None, None)
        };
    let mut journal = if launching {
        Some(Journal::open(root)?)
    } else {
        None
    };
    let path = match &cmd {
        Command::Replay { .. } => unreachable!(),
        Command::MigrateProfile { id, apply } => {
            migrate::profile(root, id, *apply)?;
            return Ok(ExitCode::SUCCESS);
        }
        Command::Resolve {
            id,
            departure,
            outcome,
        } => {
            ensure!(matches!(outcome.as_str(), "victory" | "abort"), "勝敗不明");
            let mut j = Journal::open(root)?;
            let run = j.resolve_battle(id, *departure, outcome == "victory")?;
            println!(
                "手動照合 {} 出撃 {} 勝利 {} 使用 {:?}",
                run.id, run.departure, run.wins, run.usage.counts
            );
            return Ok(ExitCode::SUCCESS);
        }
        Command::ReconcileAp {
            id,
            fruit,
            used,
            receipt,
        } => {
            ensure!(root.join("runs.sqlite3").is_file(), "台帳が見つかりません");
            let mut journal = Journal::open(root)?;
            let previous = journal.get(id)?;
            let (quest, _, digest) = load(&previous.path, root, false)?;
            ensure!(
                quest
                    .apples
                    .iter()
                    .any(|apple| apple.kind == *fruit && apple.limit > 0),
                "この実行で許可された回復対象を指定してください"
            );
            let run = journal.record_manual_refill(id, &digest, *fruit, *used, receipt)?;
            println!("手動消費記録 {} / 使用 {:?}", run.id, run.usage.counts);
            print_ap_budget(&quest, &run);
            return Ok(ExitCode::SUCCESS);
        }
        Command::Capture => {
            let frame = Mirror::open(false)?.capture()?;
            let dir = root.join("calibration");
            fs::create_dir_all(&dir)?;
            let mut image = tempfile::Builder::new()
                .prefix("mirror-")
                .suffix(".png")
                .tempfile_in(dir)?;
            std::io::Write::write_all(&mut image, &frame.png)?;
            let (_, saved) = image.keep()?;
            println!(
                "{} {:?} px / {:?} pt",
                saved.display(),
                frame.geometry.pixels,
                frame.geometry.points_size
            );
            return Ok(ExitCode::SUCCESS);
        }
        Command::MaterialCandidates { image, drawable } => {
            let result = crate::native_vision::material_candidates(image, drawable)?;
            println!("{result}");
            return Ok(ExitCode::SUCCESS);
        }
        Command::FgaLootPolicy => {
            let yaml = fga_loot::yaml(std::io::stdin().lock())?;
            std::io::Write::write_all(&mut std::io::stdout().lock(), yaml.as_bytes())?;
            return Ok(ExitCode::SUCCESS);
        }
        Command::FgaFineTune => {
            let mut report = fine_tune::run(std::io::stdin().lock())?;
            report.push('\n');
            std::io::Write::write_all(&mut std::io::stdout().lock(), report.as_bytes())?;
            return Ok(ExitCode::SUCCESS);
        }
        Command::ImportTurns { skill_command } => {
            let yaml = import_turns::yaml(skill_command)?;
            std::io::Write::write_all(&mut std::io::stdout().lock(), yaml.as_bytes())?;
            return Ok(ExitCode::SUCCESS);
        }
        Command::Notes { yaml } => {
            let quest = config::parse_for_inspect(&fs::read_to_string(yaml)?)?;
            std::io::Write::write_all(&mut std::io::stdout().lock(), quest.notes.as_bytes())?;
            return Ok(ExitCode::SUCCESS);
        }
        Command::Check {
            yaml,
            yaml_only: true,
            ..
        } => {
            let quest = config::parse(&fs::read_to_string(yaml)?)?;
            println!(
                "{} / {} / 設定したターン数 {} / AP上限 {}",
                quest.quest,
                quest.party,
                quest.turns.len(),
                quest
                    .ap_cap
                    .map_or_else(|| "回復画面で照合".to_owned(), |cap| cap.to_string())
            );
            return Ok(ExitCode::SUCCESS);
        }
        Command::Check { yaml, .. } | Command::Inspect { yaml, .. } | Command::Run { yaml, .. } => {
            yaml.clone()
        }
        Command::Resume { id, close, .. } => {
            let j = journal.as_mut().unwrap();
            let previous = j.get(id)?;
            ensure!(!previous.finished, "終了済みです");
            if *close {
                reconcile(j, &previous)?;
                j.apply(id, Event::Finish)?;
                println!("終了 {id}");
                return Ok(ExitCode::SUCCESS);
            }
            previous.path
        }
    };
    let yaml = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    let (mut q, cat, digest) = load_yaml(&yaml, root, matches!(cmd, Command::Inspect { .. }))?;
    if let Command::Resume {
        id,
        expected_revision,
        ..
    } = &cmd
    {
        let ledger = journal.as_ref().context("台帳がありません")?;
        if let Some(revision) = expected_revision {
            ledger.verify_revision(id, *revision)?;
        }
        let previous = ledger.get(id)?;
        ensure!(previous.digest == digest, "設定・手本が変更されています");
        if !previous.apple_extensions.is_empty() {
            q.apples = crate::journal::extended_apples(&q.apples, &previous.apple_extensions);
        }
    }
    let refill_only = if matches!(cmd, Command::Run { stop_after_refill: true, .. }) {
        let [apple] = q.apples.as_slice() else {
            bail!("--stop-after-refill は1種類・1個だけ指定してください");
        };
        ensure!(
            q.mirrored
                && !q.allow_quartz
                && !q.batch_refill
                && !q.initial_refill
                && q.natural_ap_wait_secs.is_none()
                && q.command_spell.is_none()
                && apple.kind != config::Fruit::Quartz
                && apple.limit == 1
                && apple.batch_max.is_none(),
            "--stop-after-refill は聖晶石・まとめ使用・自然回復・令呪なしの1種類1個のみ対応します"
        );
        Some(apple.kind)
    } else {
        None
    };
    if let Command::Run {
        expected_digest: Some(expected),
        previous_run,
        ..
    } = &cmd
    {
        ensure!(expected == &digest, "確認後に設定・手本が変更されました");
        journal
            .as_ref()
            .context("台帳がありません")?
            .require_next_run(&path.canonicalize()?, previous_run.as_deref())?;
    }
    if !matches!(
        cmd,
        Command::Check {
            print_digest: true,
            ..
        }
    ) {
        println!("{}", cat.summary(&q));
    }
    let offline = matches!(cmd, Command::Inspect { image: Some(_), .. });
    if !matches!(cmd, Command::Inspect { .. }) {
        cat.preflight(&q)?;
    }
    if !offline {
        crate::preflight::dependencies(root, q.server)?;
    }
    let ce = cat.ce;
    if let Command::Check { print_digest, .. } = cmd {
        if print_digest {
            println!("{digest}");
        } else {
            println!("設定・手本 SHA256 {digest}");
        }
        return Ok(ExitCode::SUCCESS);
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst))?;
    if let Some(file) = &stop_file {
        watch_monitor_stop(file.try_clone()?, cancel.clone());
    }
    ensure!(!cancel.load(Ordering::SeqCst), "手動停止");
    let mut vision = if offline {
        Vision::for_snapshot(cancel.clone())?
    } else {
        Vision::with_cancel(cancel.clone())?
    };
    if let Command::Inspect {
        image: Some(ref image),
        ..
    } = cmd
    {
        let frame = Frame {
            id: 1,
            png: fs::read(image)?,
            ..Default::default()
        };
        report(&vision.observe(&frame, &cat)?, &q, ce);
        return Ok(ExitCode::SUCCESS);
    }
    let (cat, _snapshot) = if journal.is_some() {
        let (pinned, dir) = cat.pin(&q, root)?;
        (pinned, Some(dir))
    } else {
        (cat, None)
    };
    let mut live = Live {
        path: path.clone(),
        root: root.into(),
        digest: digest.clone(),
        mirror: Mirror::open(journal.is_some())?,
        vision,
        catalog: cat,
        cancel: cancel.clone(),
        monitor_stop: stop_file,
        confirmations,
        approved_epoch: None,
        diagnostics: None,
    };
    live.mirror.cancel = cancel.clone();
    // A loot page is recorded before the list moves on.
    if journal.is_some()
        && q.loot
            .as_ref()
            .is_some_and(|loot| !loot.scroll_pages.is_empty())
    {
        live.mirror.require_permission("swipe")?;
    }
    if monitor_can_pause && let Some(file) = &live.monitor_stop {
        live.mirror.pause = Some(monitor_pause::Gate::new(file.try_clone()?)?);
    }
    let Some(mut j) = journal else {
        inspect(&mut live, &q, ce)?;
        return Ok(ExitCode::SUCCESS);
    };
    if let Command::Resume {
        ref id,
        turn_one: true,
        ..
    } = cmd
        && !live.catalog.variants.is_empty()
    {
        select_turn_one_battle(&mut live.catalog, &q, &j.get(id)?, &digest)?;
    }
    let first = live.observe()?;
    let repeat_support = matches!(
        &cmd,
        Command::Resume {
            repeat_support: true,
            ..
        }
    );
    let refill = matches!(
        &cmd,
        Command::Run {
            repeat_refill: true,
            ..
        } | Command::Resume {
            repeat_refill: true,
            ..
        }
    );
    if refill {
        let previous = match &cmd {
            Command::Resume { id, .. } => Some(j.get(id)?),
            _ => None,
        };
        let unused = crate::recovery::Usage::default();
        ensure!(
            crate::runner::repeat_refill_available(
                &q,
                previous.as_ref().map_or(0, |r| r.wins),
                previous.as_ref().is_some_and(|r| {
                    r.repeat_support_pending && r.wins > 0 && r.just_won()
                }),
                previous.as_ref().is_some_and(|r| !r.apple_extensions.is_empty()),
                &q.apples,
                previous.as_ref().map_or(&unused, |r| &r.usage),
            ) && first.capture_origins.is_some()
                && matches!(first.screen.as_str(), "refill_top" | "refill"),
            "連続出撃のAP不足画面が必要です"
        );
        crate::mirror::same_target(&first, &live.observe()?)?;
    }
    let in_battle = matches!(&cmd, Command::Resume { turn_one: true, .. });
    let adopting = matches!(
        &cmd,
        Command::Run {
            adopt_verified_opening: true,
            ..
        }
    );
    let opening = if adopting {
        unchanged(&path, root, &digest)?;
        crate::mirror::same_target(&first, &live.observe()?)?;
        Some(Runner::verified_opening_takeover(&q, &first)?)
    } else {
        None
    };
    let handoff = if let Command::Run { after_finished_win: Some(id), .. } = &cmd {
        let source = j.finished_batch_source(id)?;
        let source_yaml = fs::read_to_string(&source.path)?;
        ensure!(
            source.profile.as_ref().is_some_and(|profile| profile.matches_yaml(&source_yaml)),
            "直前の戦闘設定が変わりました"
        );
        let (_, _, source_digest) = load_yaml(&source_yaml, root, false)?;
        ensure!(source.digest == source_digest, "直前の手本が変わりました");
        let unchanged_battle = |text: &str| -> Result<serde_yaml_ng::Value> {
            let mut value: serde_yaml_ng::Value = serde_yaml_ng::from_str(text)?;
            let map = value.as_mapping_mut().context("設定形式が不正です")?;
            for name in ["runs", "apples", "batch_refill"] {
                map.remove(serde_yaml_ng::Value::String(name.into()));
            }
            Ok(value)
        };
        ensure!(
            unchanged_battle(&source_yaml)? == unchanged_battle(&yaml)?,
            "周回数と銅リンゴ以外の設定が直前の戦闘と異なります"
        );
        ensure!(Runner::finished_batch_witness(&q, &first), "直前の勝利画面を確認できません");
        unchanged(&path, root, &digest)?;
        crate::mirror::same_target(&first, &live.observe()?)?;
        Some(source.id)
    } else {
        None
    };
    let predeparture_friend = if let Command::Resume { id, predeparture_friend_result: true, .. } = &cmd {
        let batch = j.get(id)?;
        ensure!(
            batch.departure == 0 && batch.wins == 0 && !batch.active
                && !batch.finished && !batch.repeat_support_pending
                && !batch.initial_support_pending && batch.flow_reserved.is_empty()
                && batch.usage.counts.is_empty()
                && batch.usage.pending.is_none() && batch.usage.selection.is_none()
                && first.screen == "friend_request"
                && Runner::finished_batch_witness(&q, &first),
            "出撃前の実行とフレンド申請画面を確認してください"
        );
        true
    } else {
        false
    };
    let results = matches!(&cmd, Command::Resume { results: true, .. });
    let manual_party = matches!(
        &cmd,
        Command::Resume {
            manual_party: true,
            ..
        }
    );
    let menu = matches!(cmd, Command::Run { .. })
        && !refill
        && first.screen == "quest_menu"
        && first.flow_button.is_some()
        && !first.screen_overlap
        && q.flow.contains_key(&config::FlowScreen::QuestMenu);
    if menu {
        crate::mirror::same_target(&first, &live.observe()?)?;
    }
    ensure!(
        menu || refill
            || in_battle
            || results
            || manual_party
            || adopting
            || handoff.is_some()
            || predeparture_friend
            || first.screen == "support",
        "同じクエストのサポート選択画面を開いてください"
    );
    let run = if let Command::Resume { id, .. } = cmd {
        let previous = j.get(&id)?;
        ensure!(previous.digest == digest, "設定・手本が変更されています");
        ensure!(
            !previous
                .flow_reserved
                .contains(&config::FlowScreen::QuestMenu),
            "クエスト選択が未確定です。画面と消費状況を確認し、実行を閉じてください"
        );
        if refill || in_battle || results || repeat_support || manual_party || predeparture_friend {
            unchanged(&path, root, &digest)?;
            crate::mirror::same_target(&first, &live.observe()?)?;
            previous
        } else {
            reconcile(&mut j, &previous)?;
            unchanged(&path, root, &digest)?;
            safe_resume(&mut j, &id, &digest, &live.observe()?)?
        }
    } else {
        j.start_configured(&path.canonicalize()?, &digest, RunProfile::new(&q, &yaml))?
    };
    println!(
        "実行ID {} / 完了 {}周 / 使用 {:?}",
        run.id, run.wins, run.usage.counts
    );
    print_ap_budget(&q, &run);
    let mut runner = Runner::new(q, run, ce);
    if let Some(opening) = opening {
        runner.record(&mut j, Event::AdoptExistingBattle)?;
        runner.adopt_opening(opening);
        println!("[BATTLE_ADOPTED] 出撃済みの戦闘を引き継ぎました。出撃ボタンは送信していません。");
    }
    if predeparture_friend {
        runner.enter_finished_batch();
        println!("[RESULT_FRIEND_RESUME] フレンド申請は送らず、連続出撃に戻ります。");
    }
    if let Some(previous) = handoff {
        runner.enter_finished_batch();
        println!("[BATCH_HANDOFF] 前回 {previous} の勝利画面から次の周回を開始。前回の勝利は今回に加算しません。");
    }
    if menu {
        runner.enter_quest_menu()?;
    }
    if refill {
        runner.enter_refill()?;
        runner.record(&mut j, Event::PrepareRepeat)?;
    }
    if in_battle {
        runner.recover_turn_one(&mut j, &first)?;
    }
    if manual_party {
        runner.resume_manual_party(&mut j, &first)?;
    }
    if repeat_support {
        runner.resume_repeat_support(&first)?;
    }
    if results {
        runner.recover_results(&mut j, &first)?;
    }
    live.vision.capture_bond = runner.q.screenshot_bond;
    if live.monitor_stop.is_some() {
        live.vision.recognition_area = Some(recognition_area::Publisher::new());
    }
    let (diagnostics, screen_movie) = recording::opted_in(&runner.q, root);
    live.vision.capture_diagnostics |= diagnostics.is_some();
    live.diagnostics = diagnostics;
    live.vision.screen_movie = screen_movie;
    let outcome = drive_inner(&mut live, &mut runner, &mut j, &cancel, refill_only);
    if let Some(area) = live.vision.recognition_area.as_mut() {
        area.clear();
    }
    if let Some(movie) = live.vision.screen_movie.take() {
        movie.report(root);
    }
    if let Some(recording) = live.diagnostics.take() {
        match recording.finish() {
            Ok(Some(path)) => eprintln!("診断画像の一覧 {}", path.display()),
            Ok(None) => {}
            Err(error) => eprintln!("診断画像の一覧を保存できません {error:#}"),
        }
    }
    if let Err(e) = outcome {
        if !runner.run.finished {
            runner.record(&mut j, Event::Stop(e.to_string()))?;
        }
        return Err(e.context(format!("停止 {}", runner.run.id)));
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refill_only_finishes_on_first_debit_without_sending_support_action() -> Result<()> {
        struct Frames {
            pending: std::collections::VecDeque<Observation>,
            sent: Vec<String>,
        }
        impl Device for Frames {
            fn observe(&mut self) -> Result<Observation> {
                self.pending.pop_front().context("no more saved observations")
            }
            fn send(&mut self, input: CheckedIntent) -> Result<()> {
                self.sent.push(input.description());
                Ok(())
            }
            fn pause(&mut self, _: Duration) {}
            fn exhausted(&self) -> bool { self.pending.is_empty() }
        }
        let make = |id, screen: &str| Observation {
            id,
            screen: screen.into(),
            capture_origins: Some(crate::vision::CaptureOrigins { skills: 43, master: 117, cards: 86 }),
            geometry: crate::mirror::Geometry {
                window: 1, pixels: [868, 440], points_size: [868, 440],
                rect: [98, 39, 697, 392], ..Default::default()
            },
            ..Default::default()
        };
        for (fruit, yaml_kind, after_ap) in [
            (config::Fruit::Silver, "silver", 101),
            (config::Fruit::Gold, "gold", 172),
        ] {
            for with_receipt in [true, false] {
                let q = config::parse(&format!(
                    "version: 1\nquest: q\nparty: p\nruns: unlimited\nmirrored: true\nap_cost: 40\nsupport: {{mode: first}}\nturns: [{{wave: 1, actions: []}}]\napples: [{{type: {yaml_kind}, limit: 1}}]"
                ))?;
                let tmp = tempfile::tempdir()?;
                let mut journal = Journal::open(tmp.path())?;
                let run = journal.start(Path::new("q.yaml"), "digest")?;
                let mut runner = Runner::new(q, run, None);
                runner.enter_refill()?;
                runner.record(&mut journal, Event::PrepareRepeat)?;
                let mut frames = Vec::new();
                if with_receipt {
                    runner.record(&mut journal, Event::Select(fruit, None, 20))?;
                    frames.push(Observation {
                        selected: Some(fruit),
                        ap: Some(30), ap_cap: Some(142), after_ap: Some(after_ap),
                        quantity: Some(1), quantity_max: Some(1), confirm_at: Some([0.64, 0.81]),
                        stock: [(fruit, 20)].into(),
                        ..make(1, "confirm")
                    });
                    frames.push(Observation { id: 2, ..frames[0].clone() });
                }
                let support = Observation {
                    scroll_position: Some(96),
                    rows: vec![crate::vision::Row {
                        y: 0.41, fingerprint: Some("unambiguous-row".into()),
                        header_pixels: vec![123; 64].into(), ..Default::default()
                    }],
                    ..make(3, "support")
                };
                frames.push(support.clone());
                frames.push(Observation { id: 4, ..support.clone() });
                frames.push(Observation { id: 5, ..support });
                let mut device = Frames { pending: frames.into(), sent: Vec::new() };
                let outcome = drive_inner(&mut device, &mut runner, &mut journal, &AtomicBool::new(false), Some(fruit));
                if with_receipt {
                    outcome?;
                    assert_eq!(device.sent.len(), 1);
                    assert!(device.sent[0].starts_with("Confirm("));
                    assert_eq!(runner.run.usage.counts.get(&fruit), Some(&1));
                    assert!(runner.run.finished);
                } else {
                    assert!(outcome.unwrap_err().to_string().contains("[AP_REFILL_ONLY_STOP]"));
                    assert!(device.sent.is_empty());
                    assert!(runner.run.usage.counts.is_empty());
                }
                assert_eq!(runner.run.departure, 0);
            }
        }
        Ok(())
    }

    #[test]
    fn pending_routed_support_checks_battle_before_recording_departure() -> Result<()> {
        let quest = config::parse(
            "version: 1
quest: q
party: p
mirrored: true
confirm_departure: true
runs: 1
support:
  routes:
    - label: route
      servant: Actor
      party: routed
      min_level: 1
      min_np_level: 1
      actions: [{skill: {servant: 1, slot: 1}}]
turns: [{wave: 1, actions: []}]
",
        )?;
        let mut catalog = Catalog::default();
        let party = PathBuf::from("routed.png");
        catalog.variants.insert(
            "routed".into(),
            Catalog {
                party: party.clone(),
                ..Default::default()
            },
        );
        let tmp = tempfile::tempdir()?;
        let mut j = Journal::open(tmp.path())?;
        let run = j.start(Path::new("q.yaml"), "digest")?;
        j.apply(&run.id, Event::ChooseRoute(0))?;
        assert!(select_turn_one_battle(&mut catalog, &quest, &j.get(&run.id)?, "digest").is_err());

        let pending = j.apply(&run.id, Event::ReserveInitialSupport)?;
        assert!(select_turn_one_battle(&mut catalog, &quest, &pending, "changed").is_err());
        select_turn_one_battle(&mut catalog, &quest, &pending, "digest")?;
        assert_eq!(catalog.battle_party, Some(party));

        let mut battle = Observation {
            screen: "battle".into(),
            geometry: crate::mirror::Geometry {
                window: 1,
                ..Default::default()
            },
            capture_origins: Some(crate::vision::CaptureOrigins {
                skills: 43,
                master: 117,
                cards: 86,
            }),
            wave: Some(1),
            turn: Some(1),
            master_open: Some(false),
            ready: vec![2],
            ..Default::default()
        };
        let mut runner = Runner::new(quest, pending, None);
        let error = runner.recover_turn_one(&mut j, &battle).unwrap_err();
        assert!(error.to_string().contains("未使用スキル"), "{error:#}");
        let after_failure = j.get(&run.id)?;
        assert!(after_failure.initial_support_pending && !after_failure.active);
        assert_eq!(after_failure.departure, 0);

        battle.ready = vec![1];
        runner.recover_turn_one(&mut j, &battle)?;
        let active = j.get(&run.id)?;
        assert!(!active.initial_support_pending && active.active);
        assert_eq!(active.departure, 1);
        assert_eq!(active.battle_route, Some(0));

        let mut runner = Runner::new(runner.q, active, None);
        runner.recover_turn_one(&mut j, &battle)?;
        assert_eq!(j.get(&run.id)?.departure, 1);
        Ok(())
    }

    #[test]
    fn immediate_file_stop_during_reservation_needs_no_watcher() {
        let file = tempfile::tempfile().unwrap();
        let mut armed = false;
        let result = super::admit_with_stop_check(Some(&file), true, |request| {
            assert!(request.is_none());
            armed = true;
            super::Request::Immediate.write(&file)?;
            Ok(())
        });
        assert!(armed && result.unwrap_err().to_string().contains("手動停止"));
        let deferred = tempfile::tempfile().unwrap();
        super::admit_with_stop_check(Some(&deferred), false, |_| {
            super::Request::AfterRun.write(&deferred)?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn deferred_file_stop_during_departure_reservation_blocks_dispatch() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tempfile::tempfile()?;
        let mut journal = Journal::open(tmp.path())?;
        let run = journal.start(Path::new("q.yaml"), "digest")?;
        let mut sent = false;
        let result = admit_with_stop_check(Some(&file), true, |request| {
            assert!(request.is_none());
            journal.apply(&run.id, Event::Depart)?;
            Request::AfterRun.write(&file)?;
            Ok(())
        })
        .map(|()| sent = true);
        assert!(result.unwrap_err().to_string().contains("送信を中止"));
        assert!(!sent);
        let reserved = journal.get(&run.id)?;
        assert!(reserved.active);
        assert_eq!((reserved.departure, reserved.wins), (1, 0));
        Ok(())
    }

    #[test]
    fn loot_proof_never_silently_disagrees() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("1-page-2.png");
        super::persist_loot(&path, b"first").unwrap();
        super::persist_loot(&path, b"first").unwrap();
        assert!(super::persist_loot(&path, b"second").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn monitor_must_publish_a_stop_target_before_launch() {
        let f = tempfile::NamedTempFile::new().unwrap();
        assert!(await_monitor_start(f.path(), &b""[..], false).is_err());
        assert!(await_monitor_start(f.path(), &b"0"[..], false).is_err());
        assert!(await_monitor_start(f.path(), &b"1"[..], true).is_ok());
        std::fs::write(f.path(), b"stop").unwrap();
        assert!(await_monitor_start(f.path(), &b"1"[..], false).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn monitor_immediate_stop_overrides_a_deferred_request() {
        let request = tempfile::NamedTempFile::new().unwrap();
        Request::AfterRun.write(request.as_file()).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        watch_monitor_stop(request.reopen().unwrap(), cancel.clone());
        assert!(!cancel.load(Ordering::SeqCst));
        Request::Immediate.write(request.as_file()).unwrap();
        Request::AfterRun.write(request.as_file()).unwrap();
        assert!(Request::read(request.as_file()).unwrap() == Some(Request::Immediate));
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline && !cancel.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(cancel.load(Ordering::SeqCst));
    }

    #[test]
    fn quartz_requires_one_exact_reply() {
        let kind = confirmation::Kind::Quartz;
        for reply in ["", "出撃\n", "令呪1\n", "聖晶石1", "聖晶石2\n", "はい\n"] {
            assert!(approve_confirmation(reply.as_bytes(), kind).is_err());
        }
        assert!(approve_confirmation("聖晶石1\n".as_bytes(), kind).is_ok());
    }
    #[test]
    fn departure_is_opt_in_and_fails_closed() {
        for reply in ["", "\n", "yes\n", "出撃する\n"] {
            assert!(approve_confirmation(reply.as_bytes(), confirmation::Kind::Start).is_err());
        }
        assert!(approve_confirmation("出撃\n".as_bytes(), confirmation::Kind::Start).is_ok());
    }

    #[test]
    fn a_command_spell_requires_a_complete_reply_for_the_displayed_slot() {
        use confirmation::Kind;
        for (expected, kind) in [
            (1, Kind::CommandSpell1),
            (2, Kind::CommandSpell2),
            (3, Kind::CommandSpell3),
        ] {
            for reply in ["", "\n", "出撃\n", "approve\n", "令呪0\n", "令呪4\n"] {
                assert!(approve_confirmation(reply.as_bytes(), kind).is_err());
            }
            assert!(approve_confirmation(format!("令呪{expected}").as_bytes(), kind).is_err());
            for slot in 1..=3 {
                let reply = format!("令呪{slot}\n");
                assert_eq!(
                    approve_confirmation(reply.as_bytes(), kind).is_ok(),
                    slot == expected
                );
            }
        }
        assert!(approve_confirmation("令呪2\n".as_bytes(), Kind::Start).is_err());
    }

    #[test]
    fn the_default_device_cannot_use_legacy_departure_approval_for_spells() -> Result<()> {
        struct DefaultConfirmation;
        impl Device for DefaultConfirmation {
            fn observe(&mut self) -> Result<Observation> {
                unreachable!()
            }
            fn send(&mut self, _: CheckedIntent) -> Result<()> {
                unreachable!()
            }
            fn accept_departure(&mut self, _: &Quest, _: u64) -> Result<()> {
                Ok(())
            }
        }
        let quest = config::parse(
            "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nconfirm_departure: true\nsupport: {}\nturns: [{wave: 1, actions: []}]",
        )?;
        let mut device = DefaultConfirmation;
        assert_eq!(
            device.confirm_input(
                &quest,
                &Run::default(),
                confirmation::Kind::Start,
                &Observation::default()
            )?,
            confirmation::Outcome::Approved
        );
        assert!(
            device
                .confirm_input(
                    &quest,
                    &Run::default(),
                    confirmation::Kind::CommandSpell2,
                    &Observation::default()
                )
                .is_err()
        );
        Ok(())
    }
    #[test]
    fn revalidate_after_prompt() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let yaml = root.join("q.yaml");
        let party = root.join("party.png");
        fs::write(
            root.join("catalog.json"),
            r#"{"parties":{"p":"party.png"}}"#,
        )
        .unwrap();
        fs::write(&party, "before").unwrap();
        let text =
            "version: 1\nparty: p\nquest: q\nsupport: {}\nruns: 1\nturns: [{wave: 1, actions: []}]";
        fs::write(&yaml, text).unwrap();
        let (_, _, digest) = load(&yaml, root, false).unwrap();
        fs::write(&party, "after").unwrap();
        assert!(unchanged(&yaml, root, &digest).is_err());
        fs::write(&party, "before").unwrap();
        fs::write(&yaml, text.replace("runs: 1", "runs: 2")).unwrap();
        assert!(unchanged(&yaml, root, &digest).is_err());
    }

    #[test]
    fn party_transition_waits_for_party_ok_to_settle_before_recording_initial_party() -> Result<()>
    {
        struct Scripted {
            frames: std::collections::VecDeque<Observation>,
            sent: Vec<String>,
            now: Instant,
        }
        impl Device for Scripted {
            fn observe(&mut self) -> Result<Observation> {
                self.frames.pop_front().context("out of frames")
            }
            fn send(&mut self, input: CheckedIntent) -> Result<()> {
                self.sent.push(input.description());
                Ok(())
            }
            fn accept_departure(&mut self, _: &Quest, _: u64) -> Result<()> {
                Ok(())
            }
            fn now(&self) -> Instant {
                self.now
            }
            fn pause(&mut self, duration: Duration) {
                self.now += duration;
            }
            fn exhausted(&self) -> bool {
                self.frames.is_empty()
            }
        }
        let quest = config::parse(
            "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nconfirm_departure: true\nsupport: {}\nturns: [{wave: 1, actions: []}]",
        )?;
        let geometry = crate::mirror::Geometry {
            window: 1,
            origin: [0, 0],
            points_size: [868, 440],
            pixels: [868, 440],
            rect: [98, 39, 697, 392],
        };
        let origins = Some(crate::vision::CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        });
        let mut id = 0;
        let mut next = |screen: &str, party_ok: bool| {
            id += 1;
            let mut obs = Observation {
                id,
                screen: screen.into(),
                geometry: geometry.clone(),
                capture_origins: origins.clone(),
                party_ok,
                ..Default::default()
            };
            if screen == "support" {
                obs.scroll_position = Some(96);
                obs.rows.push(crate::vision::Row {
                    y: 0.41,
                    fingerprint: Some("same".into()),
                    ..Default::default()
                });
            }
            obs
        };
        let frames = [
            next("support", false),
            next("support", false),
            next("support", false),
            // First party frame while portraits are still fading in.
            next("party", false),
            // Next frames settle with party_ok = true.
            next("party", true),
            next("party", true),
            next("party", true),
            next("party", true),
        ]
        .into_iter()
        .collect();
        let tmp = tempfile::tempdir()?;
        let mut journal = Journal::open(tmp.path())?;
        let run = journal.start(Path::new("q.yaml"), "digest")?;
        let mut runner = Runner::new(quest, run, None);
        let mut device = Scripted {
            frames,
            sent: Vec::new(),
            now: Instant::now(),
        };
        let cancel = AtomicBool::new(false);
        drive(&mut device, &mut runner, &mut journal, &cancel)?;
        assert_eq!(device.sent, vec!["Pick(0)", "Start"]);
        assert!(!runner.run.initial_support_pending);
        assert!(runner.run.active);
        Ok(())
    }

    #[test]
    fn post_confirmation_pick_rereads_transient_unread_ocr_before_sending() -> Result<()> {
        struct Scripted {
            frames: std::collections::VecDeque<Observation>,
            sent: Vec<String>,
            now: Instant,
        }
        impl Device for Scripted {
            fn observe(&mut self) -> Result<Observation> {
                self.frames.pop_front().context("out of frames")
            }
            fn send(&mut self, input: CheckedIntent) -> Result<()> {
                self.sent.push(input.description());
                Ok(())
            }
            fn accept_departure(&mut self, _: &Quest, _: u64) -> Result<()> {
                Ok(())
            }
            fn now(&self) -> Instant {
                self.now
            }
            fn pause(&mut self, duration: Duration) {
                self.now += duration;
            }
            fn exhausted(&self) -> bool {
                self.frames.is_empty()
            }
        }
        let quest = config::parse(
            "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nconfirm_departure: true\nsupport: {}\nturns: [{wave: 1, actions: []}]",
        )?;
        let geometry = crate::mirror::Geometry {
            window: 1,
            origin: [0, 0],
            points_size: [868, 440],
            pixels: [868, 440],
            rect: [98, 39, 697, 392],
        };
        let origins = Some(crate::vision::CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        });
        let mut id = 0;
        let mut support = |scores: Option<(u32, u32)>| {
            id += 1;
            Observation {
                id,
                screen: "support".into(),
                geometry: geometry.clone(),
                capture_origins: origins.clone(),
                scroll_position: Some(96),
                rows: vec![crate::vision::Row {
                    y: 0.41,
                    fingerprint: Some("same".into()),
                    class_score: scores.map(|s| s.0),
                    grand_score: scores.map(|s| s.1),
                    ..Default::default()
                }],
                ..Default::default()
            }
        };
        let frames = [
            support(Some((62, 16))),
            support(Some((62, 16))),
            // First post-confirmation read drops OCR scores transiently; next read recovers.
            support(None),
            support(Some((62, 16))),
        ]
        .into_iter()
        .collect();
        let tmp = tempfile::tempdir()?;
        let mut journal = Journal::open(tmp.path())?;
        let run = journal.start(Path::new("q.yaml"), "digest")?;
        let mut runner = Runner::new(quest, run, None);
        let mut device = Scripted {
            frames,
            sent: Vec::new(),
            now: Instant::now(),
        };
        let cancel = AtomicBool::new(false);
        drive(&mut device, &mut runner, &mut journal, &cancel)?;
        assert_eq!(device.sent, vec!["Pick(0)"]);
        Ok(())
    }

    #[test]
    fn pick_first_transition_away_from_support_list_does_not_fail_as_list_change() -> Result<()> {
        struct Scripted {
            frames: std::collections::VecDeque<Observation>,
            sent: Vec<String>,
            now: Instant,
        }
        impl Device for Scripted {
            fn observe(&mut self) -> Result<Observation> {
                self.frames.pop_front().context("out of frames")
            }
            fn send(&mut self, input: CheckedIntent) -> Result<()> {
                self.sent.push(input.description());
                Ok(())
            }
            fn now(&self) -> Instant {
                self.now
            }
            fn pause(&mut self, duration: Duration) {
                self.now += duration;
            }
            fn exhausted(&self) -> bool {
                self.frames.is_empty()
            }
        }
        let quest = config::parse(
            "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nconfirm_departure: false\nsupport: {mode: first, max_refreshes: 0}\nturns: [{wave: 1, actions: []}]",
        )?;
        let geometry = crate::mirror::Geometry {
            window: 1,
            origin: [0, 0],
            points_size: [868, 440],
            pixels: [868, 440],
            rect: [98, 39, 697, 392],
        };
        let origins = Some(crate::vision::CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        });
        let support = |id: u64, delta: u8, row1_skill: Option<u32>| {
            let mut pixels = vec![120u8; 64];
            pixels[0] += delta;
            Observation {
                id,
                screen: "support".into(),
                geometry: geometry.clone(),
                capture_origins: origins.clone(),
                scroll_position: Some(96),
                rows: vec![
                    crate::vision::Row {
                        y: 0.41,
                        fingerprint: Some(format!("top-{delta}")),
                        header_pixels: pixels.into(),
                        skills: [Some(10), Some(10), Some(10)],
                        ..Default::default()
                    },
                    crate::vision::Row {
                        y: 0.71,
                        fingerprint: Some("second".into()),
                        header_pixels: vec![90u8; 64].into(),
                        skills: [Some(10), row1_skill, Some(10)],
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }
        };
        let screen = |id: u64, name: &str, party_ok: bool| Observation {
            id,
            screen: name.into(),
            geometry: geometry.clone(),
            capture_origins: origins.clone(),
            party_ok,
            ..Default::default()
        };
        let frames = [
            // Row 0 header has <=3 pixel jitter and row 1 loses OCR on the check frame.
            support(1, 0, Some(10)),
            support(2, 2, None),
            // After PickFirst(0), support still lingers for one frame then fades to loading.
            support(3, 2, None),
            screen(4, "loading", false),
            screen(5, "party", true),
            screen(6, "party", true),
        ]
        .into_iter()
        .collect();
        let tmp = tempfile::tempdir()?;
        let mut journal = Journal::open(tmp.path())?;
        let run = journal.start(Path::new("q.yaml"), "digest")?;
        let mut runner = Runner::new(quest, run, None);
        let mut device = Scripted {
            frames,
            sent: Vec::new(),
            now: Instant::now(),
        };
        let cancel = AtomicBool::new(false);
        drive(&mut device, &mut runner, &mut journal, &cancel)?;
        assert_eq!(device.sent, vec!["PickFirst(0)", "Start"]);
        assert!(runner.run.active);
        Ok(())
    }

    #[test]
    fn replan_first_support_from_three_fresh_eligible_frames_without_replaying_tap() -> Result<()> {
        struct Scripted {
            frames: std::collections::VecDeque<Observation>,
            sends: Vec<String>,
            admissions: usize,
            now: Instant,
        }
        impl Device for Scripted {
            fn observe(&mut self) -> Result<Observation> {
                self.frames.pop_front().context("out of frames")
            }
            fn send(&mut self, input: CheckedIntent) -> Result<()> {
                self.sends.push(input.description());
                Ok(())
            }
            fn send_guarded(
                &mut self,
                input: CheckedIntent,
                _: bool,
                admit: impl FnOnce(Option<Request>) -> Result<()>,
            ) -> Result<()> {
                ensure!(input.verify_for_send(|| self.observe())?.is_some(), "no frame");
                admit(None)?;
                self.admissions += 1;
                self.send(input)
            }
            fn now(&self) -> Instant { self.now }
            fn pause(&mut self, duration: Duration) { self.now += duration; }
            fn exhausted(&self) -> bool { self.frames.is_empty() }
        }
        let frame = |id, mark, same_window, friend, scroll_position| Observation {
            id,
            screen: "support".into(),
            scroll_position,
            capture_origins: Some(crate::vision::CaptureOrigins { skills: 43, master: 117, cards: 86 }),
            geometry: crate::mirror::Geometry {
                window: if same_window { 1 } else { 2 },
                points_size: [868, 440],
                pixels: [868, 440],
                rect: [98, 39, 697, 392],
                ..Default::default()
            },
            rows: vec![crate::vision::Row {
                y: 0.41,
                fingerprint: Some(format!("row-{mark}")),
                header_pixels: vec![mark; 64].into(),
                friend: Some(friend),
                ..Default::default()
            }],
            ..Default::default()
        };
        for case in ["stable", "alternating", "moved", "scrolled", "ineligible", "changed-again"] {
            let first = |id, mark| frame(id, mark, true, true, Some(96));
            let mut frames = vec![first(1, 100), first(2, 100), first(3, 120)];
            let tail = match case {
                "stable" => vec![first(4, 120), first(5, 120), first(6, 120), first(7, 120), first(8, 120)],
                "alternating" => vec![first(4, 120), first(5, 140), first(6, 120), first(7, 140)],
                "moved" => vec![frame(4, 120, false, true, Some(96))],
                "scrolled" => vec![frame(4, 120, true, true, Some(128))],
                "ineligible" => vec![frame(4, 120, true, false, Some(96)); 4]
                    .into_iter().enumerate().map(|(i, mut f)| { f.id += i as u64; f }).collect(),
                "changed-again" => vec![first(4, 120), first(5, 120), first(6, 120), first(7, 120), first(8, 140)],
                _ => unreachable!(),
            };
            frames.extend(tail);
            let quest = config::parse(
                "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nconfirm_departure: false\nsupport: {mode: first, friends_only: true, max_refreshes: 0}\nturns: [{wave: 1, actions: []}]",
            )?;
            let tmp = tempfile::tempdir()?;
            let mut journal = Journal::open(tmp.path())?;
            let run = journal.start(Path::new("q.yaml"), "digest")?;
            let mut runner = Runner::new(quest, run, None);
            let mut device = Scripted {
                frames: frames.into(),
                sends: Vec::new(),
                admissions: 0,
                now: Instant::now(),
            };
            let outcome = drive(&mut device, &mut runner, &mut journal, &AtomicBool::new(false));
            if case == "stable" {
                assert!(outcome.is_ok(), "{case}: {outcome:?}");
                assert_eq!(device.sends, ["PickFirst(0)"]);
                assert_eq!(device.admissions, 1);
                assert!(runner.run.initial_support_pending);
            } else {
                assert!(outcome.is_err(), "{case}");
                assert_eq!(device.admissions, 0, "{case}");
                assert!(device.sends.is_empty(), "{case}");
                assert!(!runner.run.initial_support_pending, "{case}");
            }
        }
        Ok(())
    }

    #[test]
    fn skill_transition_waits_for_battle_hud_to_settle_before_planning_next_action() -> Result<()> {
        struct Scripted {
            frames: std::collections::VecDeque<Observation>,
            sent: Vec<String>,
            now: Instant,
        }
        impl Device for Scripted {
            fn observe(&mut self) -> Result<Observation> {
                self.frames.pop_front().context("out of frames")
            }
            fn send(&mut self, input: CheckedIntent) -> Result<()> {
                self.sent.push(input.description());
                Ok(())
            }
            fn now(&self) -> Instant {
                self.now
            }
            fn pause(&mut self, duration: Duration) {
                self.now += duration;
            }
            fn exhausted(&self) -> bool {
                self.frames.is_empty()
            }
        }
        let quest = config::parse(
            "version: 1\nquest: q\nparty: p\nruns: unlimited\nmirrored: true\nconfirm_departure: false\ntiming: {skip_skill: false}\nsupport: {mode: first, max_refreshes: 0}\nturns:\n  - wave: 1\n    actions:\n      - skill: {servant: 1, slot: 1}\n      - skill: {servant: 1, slot: 3}\n",
        )?;
        let geometry = crate::mirror::Geometry {
            window: 1,
            origin: [0, 0],
            points_size: [868, 440],
            pixels: [868, 440],
            rect: [98, 39, 697, 392],
        };
        let origins = Some(crate::vision::CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        });
        let battle = |id: u64, ready: Vec<u8>, spent: Vec<u8>| Observation {
            id,
            screen: "battle".into(),
            geometry: geometry.clone(),
            capture_origins: origins.clone(),
            wave: Some(1),
            turn: Some(1),
            ready,
            spent,
            master_open: Some(false),
            ..Default::default()
        };
        let unknown = |id: u64| Observation {
            id,
            screen: "unknown".into(),
            geometry: geometry.clone(),
            capture_origins: origins.clone(),
            ..Default::default()
        };
        let opening = battle(1, vec![1, 3], vec![]);
        let frames = [
            // Initial turn 1 battle frames for Skill(1, 1).
            battle(2, vec![1, 3], vec![]),
            battle(3, vec![1, 3], vec![]),
            // After Skill(1, 1), animation finishes with a transient battle frame whose spent
            // slot changes on the next capture, then settles cleanly.
            unknown(4),
            battle(5, vec![3], vec![]),
            battle(6, vec![3], vec![1]),
            battle(7, vec![3], vec![1]),
            battle(8, vec![3], vec![1]),
        ]
        .into_iter()
        .collect();
        let tmp = tempfile::tempdir()?;
        let mut journal = Journal::open(tmp.path())?;
        let run = journal.start(Path::new("q.yaml"), "digest")?;
        journal.apply(&run.id, Event::ReserveInitialSupport)?;
        journal.apply(&run.id, Event::InitialSupportParty)?;
        let run = journal.apply(&run.id, Event::Depart)?;
        let mut runner = Runner::new(quest, run, None);
        runner.resume_turn_one(&opening)?;
        let mut device = Scripted {
            frames,
            sent: Vec::new(),
            now: Instant::now(),
        };
        let cancel = AtomicBool::new(false);
        drive(&mut device, &mut runner, &mut journal, &cancel)?;
        assert_eq!(device.sent, vec!["Skill(1, 1)", "Skill(1, 3)"]);
        Ok(())
    }
}
