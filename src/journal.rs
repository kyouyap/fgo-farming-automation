//! Only the lock holder may mutate a run. Debit before sending the confirm gesture.
use crate::{
    config::{Apple, FlowScreen, Fruit, Quest, Runs},
    recovery::{RefillAp, Usage},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
};

pub fn extended_apples(base: &[Apple], extensions: &[(Fruit, u32)]) -> Vec<Apple> {
    base.iter()
        .cloned()
        .map(|mut apple| {
            if let Some((_, amount)) = extensions.iter().find(|(kind, _)| *kind == apple.kind) {
                apple.limit = apple.limit.saturating_add(*amount);
            }
            apple
        })
        .collect()
}

pub const MANUAL_SUPPORT: &str = "サポートを手動で選択してください";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunProfile {
    pub quest: String,
    pub apples: Vec<Apple>,
    pub target_wins: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_target: Option<u8>,
    pub support_routes: Vec<String>,
    pub yaml_sha256: String,
}

impl RunProfile {
    pub fn new(quest: &Quest, yaml: &str) -> Self {
        Self {
            quest: quest.quest.clone(),
            apples: quest.apples.clone(),
            spell_target: quest.command_spell.as_ref().map(|p| p.slot),
            target_wins: match quest.runs {
                Runs::Count(wins) => Some(wins),
                Runs::Unlimited => None,
            },
            support_routes: quest
                .support
                .routes
                .iter()
                .map(|route| route.label.clone())
                .collect(),
            yaml_sha256: format!("{:x}", Sha256::digest(yaml)),
        }
    }

    pub fn matches_yaml(&self, yaml: &str) -> bool {
        self.yaml_sha256 == format!("{:x}", Sha256::digest(yaml))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub path: PathBuf,
    pub digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<RunProfile>,
    pub wins: u64,
    pub departure: u64,
    #[serde(default)]
    pub last_victory: Option<u64>,
    #[serde(default)]
    pub repeat_support_pending: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub initial_support_pending: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual_party_pending: bool,
    #[serde(default)]
    pub last_loot: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loot_progress: Option<crate::loot_pages::Progress>,
    #[serde(default)]
    pub loot: BTreeMap<String, u64>,
    #[serde(default)]
    pub support_refreshes: u32,
    #[serde(default)]
    pub battle_route: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_party_slot: Option<u8>,
    #[serde(default)]
    pub party_switch_reserved: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub flow_reserved: BTreeSet<FlowScreen>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_slot: Option<u8>,
    #[serde(default)]
    pub spell_verified: bool,
    pub active: bool,
    pub finished: bool,
    pub usage: Usage,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apple_extensions: Vec<(Fruit, u32)>,
    pub reason: String,
}
impl Run {
    pub(crate) fn withdrawing(&self) -> bool {
        self.active && self.flow_reserved.contains(&FlowScreen::Defeat)
    }

    pub(crate) fn can_offer_manual_party(&self) -> bool {
        self.departure == 0
            && self.wins == 0
            && !self.finished
            && !self.active
            && !self.must_resume_repeat()
            && !self.initial_support_pending
            && !self.party_switch_reserved
            && self.flow_reserved.is_empty()
            && self.battle_route.is_none()
            && self.spell_slot.is_none()
            && self.usage.selection.is_none()
            && self.usage.pending.is_none()
            && self.loot_progress.is_none()
    }

    pub(crate) fn awaiting_manual_party(&self) -> bool {
        self.can_offer_manual_party()
            && (self.manual_party_pending || self.reason == MANUAL_SUPPORT)
    }

    pub fn just_won(&self) -> bool {
        !self.active && self.wins > 0 && self.last_victory == Some(self.departure)
    }

    pub fn must_resume_repeat(&self) -> bool {
        self.repeat_support_pending
            || (!self.flow_reserved.contains(&FlowScreen::QuestMenu)
                && self.usage.refilled_before_first_departure(self.departure))
    }
}

pub fn recorded_victory(db: &Connection, id: &str) -> Result<Option<u64>> {
    let departure: Option<i64> = db
        .query_row(
            "SELECT departure FROM events WHERE id=? AND event='Victory' ORDER BY departure DESC LIMIT 1",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(departure.map(u64::try_from).transpose()?)
}
#[derive(Debug)]
pub enum Event {
    /// Give up a partly counted loot list. The victory is already recorded.
    DropLoot,
    ReserveSpell(u8),
    SpellVerified,
    ChooseRoute(usize),
    ReservePartySwitch,
    RefreshSupport,
    ReserveFlow(FlowScreen),
    PrepareRepeat,
    ReserveRepeatDeparture,
    ReserveInitialSupport,
    AwaitManualParty,
    LeaveManualParty,
    InitialSupportParty,
    CancelInitialSupport,
    EnterBattle,
    Depart,
    /// Observe an existing battle; no departure input was sent by this run.
    AdoptExistingBattle,
    DepartParty(u8),
    Victory,
    Loot(BTreeMap<String, u32>),
    LootPage(Box<crate::loot_pages::Page>),
    Abort,
    Select(Fruit, Option<u32>, u32),
    Reserve(Fruit),
    ReserveBatch(Fruit, u32, RefillAp, u32),
    Confirmed,
    Reconcile(u32),
    Stop(String),
    ExtendAppleBudget(Fruit, u32),
    Finish,
    CloseUnknownBattle,
    FinishFirstClear,
    FinishCeGet,
}
/// Answers to the open questions of a stopped run. None means not asked.
#[derive(Debug, Default)]
pub struct Settlement {
    /// Stock of the fruit whose use was never confirmed.
    pub stock: Option<u32>,
    /// Whether the first support selection led to a battle.
    pub departed: Option<bool>,
    pub victory: Option<bool>,
    pub close: bool,
}

pub struct Journal {
    db: Connection,
    _lock: File,
}
pub(crate) fn lock_device(root: &Path) -> Result<File> {
    std::fs::create_dir_all(root)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("run.lock"))?;
    lock.try_lock().context("別の実行が進行中です")?;
    Ok(lock)
}
impl Journal {
    pub fn open(root: &Path) -> Result<Self> {
        let lock = lock_device(root)?;
        let db = Connection::open(root.join("runs.sqlite3"))?;
        db.execute_batch("PRAGMA synchronous=FULL;
 CREATE TABLE IF NOT EXISTS runs(id TEXT PRIMARY KEY,state TEXT NOT NULL,finished INTEGER NOT NULL);
 CREATE TABLE IF NOT EXISTS events(id TEXT, departure INTEGER, event TEXT, created TEXT DEFAULT CURRENT_TIMESTAMP);
 CREATE UNIQUE INDEX IF NOT EXISTS active_run ON runs(finished) WHERE finished=0;
 CREATE UNIQUE INDEX IF NOT EXISTS won ON events(id,departure) WHERE event='Victory';")?;
        Ok(Self { db, _lock: lock })
    }
    pub fn get(&self, id: &str) -> Result<Run> {
        let state: String =
            self.db
                .query_row("SELECT state FROM runs WHERE id=?", [id], |row| row.get(0))?;
        let mut run: Run = serde_json::from_str(&state)?;
        if run.wins > 0 && run.last_victory.is_none() {
            run.last_victory = recorded_victory(&self.db, id)?;
        }
        if run.usage.pending.is_some() && run.usage.pending_quantity.is_none() {
            run.usage.pending_quantity = Some(1);
        }
        Ok(run)
    }
    /// A new run gets a fresh budget, so the approval must name the run it
    /// follows. An approval shown before any later run is refused.
    pub(crate) fn require_next_run(&self, path: &Path, previous: Option<&str>) -> Result<()> {
        use unicode_normalization::UnicodeNormalization;
        let path = path.to_str().context("設定パスが不正です")?;
        let mut stmt = self
            .db
            .prepare("SELECT finished, state FROM runs ORDER BY rowid DESC")?;
        let mut rows = stmt.query([])?;
        let mut latest = None;
        while let Some(row) = rows.next()? {
            ensure!(row.get::<_, bool>(0)?, "未完了の実行があります");
            let run: Run = serde_json::from_str(&row.get::<_, String>(1)?)?;
            ensure!(run.finished, "未完了の実行があります");
            let recorded = run.path.to_str().context("記録パスが不正です")?;
            if latest.is_none() && recorded.nfc().eq(path.nfc()) {
                latest = Some(run.id);
            }
        }
        ensure!(
            latest.as_deref() == previous,
            "確認後に実行履歴が変わりました。予算を確認して開始し直してください"
        );
        Ok(())
    }
    pub(crate) fn finished_batch_source(&self, id: &str) -> Result<Run> {
        let latest: String = self.db.query_row(
            "SELECT id FROM runs ORDER BY rowid DESC LIMIT 1",
            [],
            |row| row.get(0),
        )?;
        let run = self.get(id)?;
        ensure!(
            latest == id
                && run.finished
                && run.just_won()
                && run.usage.pending.is_none()
                && run.usage.selection.is_none()
                && !run.repeat_support_pending
                && !run.initial_support_pending,
            "直前の完了した勝利記録だけを引き継げます"
        );
        Ok(run)
    }

    pub fn start(&mut self, path: &Path, digest: &str) -> Result<Run> {
        self.start_inner(path, digest, None)
    }
    pub fn start_configured(
        &mut self,
        path: &Path,
        digest: &str,
        profile: RunProfile,
    ) -> Result<Run> {
        self.start_inner(path, digest, Some(profile))
    }
    fn start_inner(
        &mut self,
        path: &Path,
        digest: &str,
        profile: Option<RunProfile>,
    ) -> Result<Run> {
        let pending: Option<String> = self
            .db
            .query_row("SELECT id FROM runs WHERE finished=0", [], |row| row.get(0))
            .optional()?;
        if let Some(id) = pending {
            anyhow::bail!("未完了の実行があります: fgo resume {id}")
        }
        let r = Run {
            id: self
                .db
                .query_row("SELECT lower(hex(randomblob(12)))", [], |row| row.get(0))?,
            path: path.into(),
            digest: digest.into(),
            profile,
            ..Default::default()
        };
        self.db.execute(
            "INSERT INTO runs VALUES(?,?,0)",
            params![r.id, serde_json::to_string(&r)?],
        )?;
        Ok(r)
    }
    pub fn resume(&mut self, id: &str, digest: &str) -> Result<Run> {
        let r = self.get(id)?;
        ensure!(
            !r.finished && r.digest == digest,
            "終了済み、または設定・手本が変更されています"
        );
        ensure!(
            !r.active && !r.initial_support_pending && r.usage.pending.is_none(),
            "サポート選択・出撃結果か在庫を確認してください"
        );
        Ok(r)
    }
    pub fn verify_revision(&self, id: &str, revision: i64) -> Result<()> {
        ensure!(
            record_revision(&self.db, id)? == revision,
            "表示後に台帳が変わりました。再開位置を選び直してください"
        );
        Ok(())
    }

    pub fn extend_apple_budget(
        &mut self,
        id: &str,
        revision: i64,
        digest: &str,
        kind: Fruit,
        additional: u32,
    ) -> Result<Run> {
        self.resume(id, digest)?;
        let latest: (String, String) = self.db.query_row(
            "SELECT runs.id, COALESCE((SELECT event FROM events WHERE id=runs.id ORDER BY rowid DESC LIMIT 1),'') FROM runs ORDER BY runs.rowid DESC LIMIT 1",
            [], |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        ensure!(
            latest.0 == id
                && latest.1.starts_with("Stop(")
                && record_revision(&self.db, id)? == revision,
            "停止時の状態から台帳が変わりました。再確認してください"
        );
        self.apply(id, Event::ExtendAppleBudget(kind, additional))
    }

    /// Record what the operator saw in the game for every open question of a
    /// stopped run. A missing or unasked answer means the record changed.
    /// The revision ties them to the record that was shown.
    pub fn settle(&mut self, id: &str, revision: i64, answers: &Settlement) -> Result<Run> {
        let run = self.get(id)?;
        ensure!(!run.finished, "終了済みです");
        let battle = run.active || answers.departed == Some(true);
        ensure!(
            record_revision(&self.db, id)? == revision
                && run.usage.pending.is_some() == answers.stock.is_some()
                && run.initial_support_pending == answers.departed.is_some()
                && battle == answers.victory.is_some(),
            "未確定の内容が変わりました。画面を読み直してください"
        );
        ensure!(
            battle || answers.stock.is_some() || answers.departed.is_some() || answers.close,
            "記録する内容がありません"
        );
        ensure!(
            answers.close || run.spell_slot.is_none() || answers.victory.is_none(),
            "令呪を予約した実行は、勝敗を記録すると終了します。終了を選んで記録してください"
        );
        ensure!(
            answers.close || run.loot_progress.is_none(),
            "戦利品の集計が途中です。結果画面から再開するか、終了を選んでください"
        );
        if run.loot_progress.is_some() {
            self.apply(id, Event::DropLoot)?;
        }
        if let Some(stock) = answers.stock {
            self.apply(id, Event::Reconcile(stock))?;
        }
        match answers.departed {
            Some(true) => self.apply(id, Event::Depart)?,
            Some(false) => self.apply(id, Event::CancelInitialSupport)?,
            None => run,
        };
        if let Some(won) = answers.victory {
            let departure = self.get(id)?.departure;
            self.resolve_battle(id, departure, won)?;
        }
        if answers.close && !self.get(id)?.finished {
            self.apply(id, Event::Finish)?;
        }
        self.get(id)
    }

    /// Close a stopped, unresolved battle without claiming a victory or defeat.
    pub fn close_unknown_battle(&mut self, id: &str, revision: i64) -> Result<Run> {
        ensure!(
            record_revision(&self.db, id)? == revision,
            "台帳が変わりました。再確認してください"
        );
        self.apply(id, Event::CloseUnknownBattle)
    }

    pub fn resolve_battle(&mut self, id: &str, departure: u64, won: bool) -> Result<Run> {
        let r = self.get(id)?;
        ensure!(
            r.active
                && departure > 0
                && r.departure == departure
                && r.wins < departure
                && r.usage.pending.is_none()
                && r.usage.selection.is_none(),
            "未確定の出撃番号と一致しません"
        );
        self.apply_inner(id, if won { Event::Victory } else { Event::Abort }, true)
    }
    pub fn record_manual_refill(
        &mut self,
        id: &str,
        digest: &str,
        kind: Fruit,
        amount: std::num::NonZeroU32,
        receipt: &str,
    ) -> Result<Run> {
        ensure!(
            (1..=128).contains(&receipt.len())
                && receipt
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
            "記録IDは半角英数字と . _ - を1〜128文字で指定してください"
        );
        let mut run = self.resume(id, digest)?;
        ensure!(run.usage.selection.is_none(), "未確定の回復選択があります");

        let fruit = serde_json::to_string(&kind)?;
        let quantity = amount.get();
        let tx = self.db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS manual_refills(
                receipt TEXT PRIMARY KEY,
                run_id TEXT NOT NULL,
                fruit TEXT NOT NULL,
                quantity INTEGER NOT NULL
            );",
        )?;
        let existing = tx
            .query_row(
                "SELECT run_id, fruit, quantity FROM manual_refills WHERE receipt=?",
                [receipt],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, u32>(2)?,
                    ))
                },
            )
            .optional()?;
        if let Some((previous_id, previous_fruit, previous_quantity)) = existing {
            ensure!(
                previous_id == id && previous_fruit == fruit && previous_quantity == quantity,
                "記録IDは別の手動消費に使用済みです"
            );
            return Ok(run);
        }
        let total = run.usage.counts.entry(kind).or_default();
        *total = total.checked_add(quantity).context("消費数上限")?;
        tx.execute(
            "INSERT INTO manual_refills(receipt, run_id, fruit, quantity) VALUES(?,?,?,?)",
            params![receipt, id, fruit, quantity],
        )?;
        persist(&tx, &run, "ManualRefill")?;
        tx.commit()?;
        Ok(run)
    }
    pub fn apply(&mut self, id: &str, event: Event) -> Result<Run> {
        self.apply_inner(id, event, false)
    }
    fn apply_inner(&mut self, id: &str, event: Event, manual_battle: bool) -> Result<Run> {
        let mut r = self.get(id)?;
        ensure!(!r.finished, "終了済み");
        let close_spell = manual_battle
            && r.spell_slot.is_some()
            && matches!(event, Event::Abort | Event::Victory);
        let label = match &event {
            Event::LootPage(p) => format!("LootPage({}, last={})", p.index, p.drag.is_none()),
            Event::AwaitManualParty => format!("Stop({MANUAL_SUPPORT:?})"),
            _ => format!("{event:?}"),
        };
        ensure!(
            r.loot_progress.is_none()
                || matches!(event, Event::LootPage(_) | Event::Stop(_) | Event::DropLoot),
            "戦利品一覧が未完了です"
        );
        ensure!(
            r.spell_slot.is_none()
                || r.spell_verified
                || close_spell
                || matches!(event, Event::Stop(_) | Event::SpellVerified),
            "令呪の消費が未確定です"
        );
        let won = r.just_won();
        let u = &mut r.usage;
        match event {
            Event::DropLoot => {
                r.loot_progress = None;
                r.reason = "戦利品の集計を途中で終了しました".into();
            }
            Event::ReserveSpell(slot) => {
                ensure!(
                    r.active
                        && r.departure == 1
                        && r.spell_slot.is_none()
                        && !r.spell_verified
                        && (1..=3).contains(&slot),
                    "令呪の上限または対象不一致です"
                );
                r.spell_slot = Some(slot);
            }
            Event::SpellVerified => {
                ensure!(
                    r.active && r.spell_slot.is_some() && !r.spell_verified,
                    "令呪の予約不一致です"
                );
                r.spell_verified = true;
            }
            Event::ChooseRoute(index) => {
                ensure!(
                    !r.active && u.pending.is_none() && u.selection.is_none(),
                    "戦闘中・回復中の分岐変更"
                );
                r.battle_route = Some(index);
            }
            Event::ReservePartySwitch => {
                ensure!(
                    !r.party_switch_reserved
                        && !r.active
                        && u.pending.is_none()
                        && u.selection.is_none(),
                    "編成切り替えを手動で確認してください"
                );
                r.party_switch_reserved = true;
            }
            Event::RefreshSupport => {
                ensure!(!r.active, "戦闘中は一覧更新できません");
                r.support_refreshes = r.support_refreshes.checked_add(1).context("更新数上限")?;
            }
            Event::ReserveFlow(screen) => {
                ensure!(
                    r.flow_reserved.insert(screen),
                    "同じ中断画面を再確認してください"
                );
            }
            Event::ReserveInitialSupport => {
                ensure!(
                    !r.active
                        && !r.initial_support_pending
                        && !r.repeat_support_pending
                        && u.pending.is_none()
                        && u.selection.is_none(),
                    "サポート選択が未確定です"
                );
                r.initial_support_pending = true;
                r.manual_party_pending = false;
            }
            Event::AwaitManualParty => {
                ensure!(
                    r.can_offer_manual_party(),
                    "初回の手動サポート選択を待機できません"
                );
                r.manual_party_pending = true;
                r.reason = MANUAL_SUPPORT.into();
            }
            Event::LeaveManualParty => {
                ensure!(r.awaiting_manual_party(), "手動サポート選択の待機なし");
                r.manual_party_pending = false;
                if r.reason == MANUAL_SUPPORT {
                    r.reason.clear();
                }
            }
            Event::InitialSupportParty | Event::CancelInitialSupport => {
                ensure!(
                    !r.active && r.initial_support_pending,
                    "未確定のサポート選択がありません"
                );
                r.initial_support_pending = false;
            }
            Event::PrepareRepeat => {
                ensure!(
                    !r.active
                        && !r.initial_support_pending
                        && u.pending.is_none()
                        && u.selection.is_none()
                        && (r.departure == 0 || won || r.repeat_support_pending),
                    "連続出撃の前提が未確定です"
                );
                if r.repeat_support_pending {
                    return Ok(r);
                }
                r.repeat_support_pending = true;
                r.manual_party_pending = false;
            }
            Event::Depart
            | Event::DepartParty(_)
            | Event::ReserveRepeatDeparture
            | Event::AdoptExistingBattle => {
                match event {
                    Event::DepartParty(slot) => {
                        ensure!(
                            (1..=crate::config::PARTY_SLOTS).contains(&slot)
                                && r.battle_route.is_some()
                                && !r.initial_support_pending
                                && !r.repeat_support_pending,
                            "分岐の編成枠が未確認です"
                        );
                        r.verified_party_slot = Some(slot);
                    }
                    Event::AdoptExistingBattle => {
                        ensure!(
                            r.departure == 0 && !r.repeat_support_pending,
                            "引継ぎ済みです"
                        );
                        r.verified_party_slot = None;
                    }
                    Event::Depart => r.verified_party_slot = None,
                    _ => {}
                }
                ensure!(
                    !r.active
                        && (!r.initial_support_pending || matches!(event, Event::Depart))
                        && u.pending.is_none()
                        && u.selection.is_none(),
                    "出撃重複"
                );
                r.repeat_support_pending = matches!(event, Event::ReserveRepeatDeparture);
                r.initial_support_pending = false;
                r.manual_party_pending = false;
                r.departure += 1;
                r.support_refreshes = 0;
                r.flow_reserved.clear();
                r.party_switch_reserved = false;
                r.reason.clear();
                r.active = true;
            }
            Event::EnterBattle => {
                ensure!(r.active && r.repeat_support_pending, "連続出撃の予約なし");
                r.repeat_support_pending = false;
            }
            Event::Victory => {
                if !r.active {
                    return Ok(r);
                }
                // A proven win separates opening and closing story controls.
                // Duplicate victory reports return above and cannot rearm taps.
                r.flow_reserved.remove(&FlowScreen::StorySkip);
                r.flow_reserved.remove(&FlowScreen::StoryConfirm);
                r.wins += 1;
                r.last_victory = Some(r.departure);
                r.repeat_support_pending = false;
                r.reason.clear();
                r.active = false;
            }
            Event::LootPage(page) => {
                ensure!(
                    won && r.last_loot != Some(r.departure),
                    "戦利品の対象外です"
                );
                let progress =
                    crate::loot_pages::advance(&page, r.loot_progress.as_ref(), r.departure)?;
                if page.drag.is_some() {
                    r.loot_progress = Some(progress);
                } else {
                    for (item, n) in progress.counts {
                        let total = r.loot.entry(item).or_default();
                        *total = total.checked_add(n.into()).context("戦利品の集計上限")?;
                    }
                    r.last_loot = Some(r.departure);
                    r.loot_progress = None;
                }
            }
            Event::Loot(counts) => {
                ensure!(won, "未確定の勝利に戦利品を登録できません");
                if r.last_loot == Some(r.departure) {
                    return Ok(r);
                }
                for (item, quantity) in counts {
                    let total = r.loot.entry(item).or_default();
                    *total = total
                        .checked_add(quantity.into())
                        .context("戦利品の集計上限")?;
                }
                r.last_loot = Some(r.departure);
            }
            Event::Abort => {
                ensure!(r.active, "出撃なし");
                r.reason = "敗北・撤退。通常のサポート選択から再開してください".into();
                r.active = false;
            }
            Event::Select(f, ap, n) => {
                ensure!(
                    n > 0
                        && u.selection.is_none()
                        && u.pending.is_none()
                        && !r.active
                        && !r.initial_support_pending,
                    "選択重複"
                );
                u.selection = Some(f);
                u.before_ap = ap;
                u.before_stock = Some(n);
            }
            Event::Reserve(f) | Event::ReserveBatch(f, ..) => {
                let n = if let Event::ReserveBatch(_, n, ap, cost) = event {
                    ensure!(
                        u.before_stock
                            .and_then(|stock| ap.amounts(f, cost, stock))
                            .is_some_and(|(minimum, maximum)| (minimum..=maximum).contains(&n)),
                        "消費数不明"
                    );
                    // Carry the resume context atomically with the debit; do
                    // not infer it from the fruit in a legacy single-item run.
                    if r.departure == 0 && !r.flow_reserved.contains(&FlowScreen::QuestMenu) {
                        r.repeat_support_pending = true;
                    }
                    u.before_ap = Some(ap.current);
                    n
                } else {
                    1
                };
                u.pending_quantity = Some(n);
                ensure!(u.selection == Some(f) && u.pending.is_none(), "予約重複");
                u.pending = Some(f);
                let total = u.counts.entry(f).or_default();
                *total = total.checked_add(n).context("消費数上限")?;
            }
            Event::Confirmed => {
                ensure!(u.pending.is_some(), "予約なし");
                u.pending = None;
                u.selection = None;
            }
            Event::Reconcile(n) => {
                u.pending.context("予約なし")?;
                let old = u.before_stock.context("在庫不明")?;
                ensure!(
                    n == old || n.checked_add(u.pending_quantity.unwrap_or(1)) == Some(old),
                    "在庫不一致"
                );
                // An unchanged inventory can hide a debit followed by a new grant.
                // Once a confirmation may have left the process, retain the debit.
                u.pending = None;
                u.selection = None;
            }
            Event::ExtendAppleBudget(kind, additional) => {
                let short_fruit = crate::recovery::short_budget_fruit(&r.reason);
                ensure!(
                    (r.reason.starts_with("[AP_NO_BUDGET]") || short_fruit == Some(kind))
                        && (1..=999).contains(&additional)
                        && kind != Fruit::Quartz
                        && !r.active
                        && !r.initial_support_pending
                        && !r.party_switch_reserved
                        && r.flow_reserved.is_empty()
                        && !r.manual_party_pending
                        && r.spell_slot.is_none()
                        && r.loot_progress.is_none()
                        && u.pending.is_none()
                        && u.selection.is_none()
                        && (r.departure == 0 || won),
                    "回復上限で停止した、照合済みの実行だけを増枠できます"
                );
                let profile = r.profile.as_ref().context("開始時の予算が不明です")?;
                let base = profile
                    .apples
                    .iter()
                    .find(|a| a.kind == kind && a.limit > 0)
                    .context("元の設定で有効なりんごだけを増枠できます")?;
                ensure!(
                    profile.target_wins.is_none_or(|wins| r.wins < wins)
                        && (short_fruit == Some(kind)
                            || !extended_apples(&profile.apples, &r.apple_extensions)
                                .iter()
                                .any(|apple| crate::recovery::remaining(apple, u) > 0)),
                    "目標に到達したか、まだ回復予算が残っています"
                );
                let total = r
                    .apple_extensions
                    .iter()
                    .find(|(fruit, _)| *fruit == kind)
                    .map_or(0, |(_, n)| *n)
                    .checked_add(additional)
                    .context("追加予算上限")?;
                base.limit.checked_add(total).context("合計の予算上限")?;
                if let Some((_, amount)) = r
                    .apple_extensions
                    .iter_mut()
                    .find(|(fruit, _)| *fruit == kind)
                {
                    *amount = total;
                } else {
                    r.apple_extensions.push((kind, total));
                }
            }
            Event::Stop(reason) => {
                r.reason = reason;
                if u.pending.is_none() {
                    u.selection = None
                }
            }
            Event::CloseUnknownBattle => {
                ensure!(
                    r.active
                        && r.departure > 0
                        && !r.initial_support_pending
                        && !r.repeat_support_pending
                        && !r.party_switch_reserved
                        && r.spell_slot.is_none()
                        && r.loot_progress.is_none()
                        && u.pending.is_none()
                        && u.selection.is_none(),
                    "戦闘以外の未確定項目があるか、出撃を確認できません"
                );
                r.active = false;
                r.finished = true;
                r.reason = "勝敗不明のまま手動終了".into();
            }
            Event::Finish | Event::FinishFirstClear | Event::FinishCeGet => {
                ensure!(
                    !r.active && !r.initial_support_pending && u.pending.is_none(),
                    "未確定"
                );
                if matches!(event, Event::FinishCeGet) {
                    ensure!(
                        won && u.selection.is_none() && r.loot_progress.is_none(),
                        "礼装詳細の出撃が未確定です"
                    );
                    r.reason = "概念礼装の獲得を確認しました".into();
                }
                if matches!(event, Event::FinishFirstClear) {
                    ensure!(
                        won && u.selection.is_none(),
                        "初回クリア報酬の出撃が未確定です"
                    );
                    r.reason = "初回クリア報酬を確認しました".into();
                }
                r.finished = true;
                r.manual_party_pending = false;
            }
        }
        if close_spell {
            r.finished = true;
            r.reason = if r.spell_verified {
                "勝敗を手動照合。令呪1画を確認済み"
            } else {
                "勝敗を手動照合。令呪1画は消費未確定のまま予約を維持"
            }
            .into();
        }
        if r.usage.pending.is_none() {
            r.usage.pending_quantity = None;
        }
        let tx = self.db.transaction()?;
        persist(&tx, &r, &label)?;
        tx.commit()?;
        Ok(r)
    }
}

/// Changes with every recorded event of the run.
pub fn record_revision(db: &Connection, id: &str) -> Result<i64> {
    Ok(db.query_row(
        "SELECT coalesce(max(rowid),0) FROM events WHERE id=?",
        [id],
        |row| row.get(0),
    )?)
}

fn persist(tx: &Transaction<'_>, run: &Run, event: &str) -> Result<()> {
    tx.execute(
        "UPDATE runs SET state=?,finished=? WHERE id=?",
        params![serde_json::to_string(run)?, run.finished, run.id],
    )?;
    tx.execute(
        "INSERT INTO events(id,departure,event) VALUES(?,?,?)",
        params![run.id, i64::try_from(run.departure)?, event],
    )?;
    Ok(())
}

#[cfg(test)]
fn answers(
    stock: Option<u32>,
    departed: Option<bool>,
    victory: Option<bool>,
    close: bool,
) -> Settlement {
    Settlement {
        stock,
        departed,
        victory,
        close,
    }
}

#[cfg(test)]
fn settle_now(j: &mut Journal, id: &str, answers: Settlement) -> Result<Run> {
    let revision = record_revision(&j.db, id)?;
    j.settle(id, revision, &answers)
}

#[test]
fn settlement_answers_exactly_the_open_questions() {
    let tmp = tempfile::tempdir().unwrap();
    let mut j = Journal::open(tmp.path()).unwrap();
    let id = j.start(Path::new("q.yaml"), "digest").unwrap().id;
    // Nothing is open, so only closing is accepted.
    for bad in [
        answers(None, None, None, false),
        answers(Some(3), None, None, true),
        answers(None, Some(false), None, true),
        answers(None, None, Some(true), true),
    ] {
        assert!(settle_now(&mut j, &id, bad).is_err());
    }

    j.apply(&id, Event::Depart).unwrap();
    let shown = record_revision(&j.db, &id).unwrap();
    assert!(settle_now(&mut j, &id, answers(None, None, None, true)).is_err());
    let run = settle_now(&mut j, &id, answers(None, None, Some(true), false)).unwrap();
    assert_eq!((run.wins, run.active, run.finished), (1, false, false));
    // The same answer cannot count the victory twice.
    assert!(settle_now(&mut j, &id, answers(None, None, Some(true), false)).is_err());
    assert!(
        j.settle(&id, shown, &answers(None, None, Some(true), false))
            .is_err()
    );

    j.apply(&id, Event::Select(Fruit::Gold, Some(1), 5))
        .unwrap();
    j.apply(&id, Event::Reserve(Fruit::Gold)).unwrap();
    assert!(settle_now(&mut j, &id, answers(None, None, None, true)).is_err());
    assert!(settle_now(&mut j, &id, answers(Some(2), None, None, true)).is_err());
    let run = settle_now(&mut j, &id, answers(Some(5), None, None, true)).unwrap();
    assert!(run.finished && run.usage.pending.is_none());
    assert_eq!(run.usage.counts[&Fruit::Gold], 1);
}

#[test]
fn a_support_answer_cannot_settle_a_later_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let mut j = Journal::open(tmp.path()).unwrap();
    let id = j.start(Path::new("q.yaml"), "digest").unwrap().id;
    j.apply(&id, Event::ReserveInitialSupport).unwrap();
    let shown = record_revision(&j.db, &id).unwrap();
    assert!(settle_now(&mut j, &id, answers(None, Some(true), None, false)).is_err());
    let run = settle_now(&mut j, &id, answers(None, Some(false), None, false)).unwrap();
    assert_eq!((run.departure, run.initial_support_pending), (0, false));
    j.apply(&id, Event::ReserveInitialSupport).unwrap();
    let stale = j.settle(&id, shown, &answers(None, Some(false), None, false));
    assert!(stale.unwrap_err().to_string().contains("変わりました"));
    let run = settle_now(&mut j, &id, answers(None, Some(true), Some(false), true)).unwrap();
    assert_eq!((run.departure, run.wins, run.finished), (1, 0, true));
}

#[test]
fn settlement_closes_spell_and_loot_runs_only_when_asked() {
    let tmp = tempfile::tempdir().unwrap();
    let mut j = Journal::open(tmp.path()).unwrap();
    let id = j.start(Path::new("spell.yaml"), "digest").unwrap().id;
    j.apply(&id, Event::Depart).unwrap();
    j.apply(&id, Event::ReserveSpell(1)).unwrap();
    let kept = settle_now(&mut j, &id, answers(None, None, Some(true), false));
    assert!(kept.unwrap_err().to_string().contains("令呪"));
    assert_eq!(j.get(&id).unwrap().wins, 0);
    assert!(
        settle_now(&mut j, &id, answers(None, None, Some(true), true))
            .unwrap()
            .finished
    );

    let id = j.start(Path::new("loot.yaml"), "digest").unwrap().id;
    j.apply(&id, Event::Depart).unwrap();
    j.apply(&id, Event::Victory).unwrap();
    let mut run = j.get(&id).unwrap();
    run.loot_progress = Some(crate::loot_pages::Progress {
        next: 1,
        departure: 1,
        last: crate::loot_pages::Row {
            counts: Default::default(),
            samples: Vec::new(),
        },
        counts: Default::default(),
    });
    let tx = j.db.transaction().unwrap();
    persist(&tx, &run, "LootPage(0, last=false)").unwrap();
    tx.commit().unwrap();
    assert!(j.apply(&id, Event::Finish).is_err());
    assert!(settle_now(&mut j, &id, answers(None, None, None, false)).is_err());
    let run = settle_now(&mut j, &id, answers(None, None, None, true)).unwrap();
    assert_eq!((run.wins, run.finished), (1, true));
    assert!(run.loot_progress.is_none());
}

#[test]
fn a_new_run_names_the_finished_run_it_follows() {
    let tmp = tempfile::tempdir().unwrap();
    let mut j = Journal::open(tmp.path()).unwrap();
    let path = Path::new("が.yaml");
    let same = Path::new("か\u{3099}.yaml");
    let other = Path::new("other.yaml");
    j.require_next_run(path, None).unwrap();
    let run = j.start(path, "digest").unwrap();
    for (path, previous) in [(other, None), (same, None), (same, Some(run.id.as_str()))] {
        assert!(j.require_next_run(path, previous).is_err());
    }
    j.apply(&run.id, Event::Finish).unwrap();
    assert!(j.require_next_run(same, None).is_err());
    assert!(j.require_next_run(other, Some(&run.id)).is_err());
    j.require_next_run(other, None).unwrap();
    j.require_next_run(same, Some(&run.id)).unwrap();

    let next = j.start(path, "digest").unwrap();
    assert!(next.usage.counts.is_empty());
    j.apply(&next.id, Event::Finish).unwrap();
    assert!(j.require_next_run(same, Some(&run.id)).is_err());
    j.require_next_run(same, Some(&next.id)).unwrap();
}
