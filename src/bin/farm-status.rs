//! Read monitor snapshots and launch or stop an explicitly selected run.
use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use fgo::{
    config::{self, Apple, Fruit, Runs},
    journal::{RunProfile, Settlement},
    recovery::Usage,
    session::{
        confirmation::{Answer, Prompt},
        monitor_pause::Reason as PauseReason,
        monitor_stop::{self, Request},
        recognition_area::{self, RecognitionArea},
    },
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use unicode_normalization::UnicodeNormalization;

#[path = "farm-status/process.rs"]
mod process;
use process::{Running, StopRequest};

#[derive(Parser)]
#[command(about = "周回状態を取得します。control 指定時のみ開始・再開・一時停止・停止します")]
struct Args {
    #[arg(long)]
    root: PathBuf,
    #[arg(long)]
    profile: Option<PathBuf>,
    #[arg(long, requires = "profile")]
    run: Option<String>,
    #[command(subcommand)]
    action: Option<Action>,
}

#[derive(clap::Subcommand)]
enum Action {
    Control {
        run_id: String,
        pid: i32,
        mode: String,
        #[arg(long)]
        digest: Option<String>,
        #[arg(long)]
        process_token: Option<String>,
        #[arg(long)]
        pause_epoch: Option<u64>,
        #[arg(long)]
        revision: Option<i64>,
    },
    Departure {
        run_id: String,
        pid: i32,
        #[arg(long)]
        process_token: String,
        #[arg(long)]
        challenge: String,
        #[arg(value_parser = ["approve", "reject"])]
        answer: String,
    },
    Quartz {
        run_id: String,
        pid: i32,
        #[arg(long)]
        process_token: String,
        #[arg(long)]
        challenge: String,
        #[arg(value_parser = ["approve", "reject"])]
        answer: String,
    },
    CommandSpell {
        run_id: String,
        pid: i32,
        #[arg(long)]
        process_token: String,
        #[arg(long)]
        challenge: String,
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=3))]
        slot: u8,
        #[arg(value_parser = ["approve", "reject"])]
        answer: String,
    },
    /// Extend a stopped run's existing ordinary apple budget; does not connect or start.
    ExtendAppleBudget {
        run_id: String,
        #[arg(long)]
        revision: i64,
        #[arg(long, value_enum)]
        fruit: Fruit,
        #[arg(long)]
        additional: u32,
    },
    Preflight,
    ResumeOptions,
    /// Close a stopped run without recording a victory or defeat.
    CloseUnknownBattle {
        run_id: String,
        #[arg(long)]
        revision: i64,
        #[arg(long, required = true)]
        confirmed_outside_battle: bool,
    },
    /// Record checked answers for a stopped run without connecting to the device.
    Settle {
        run_id: String,
        #[arg(long)]
        revision: i64,
        #[arg(long)]
        stock: Option<u32>,
        #[arg(long)]
        departed: Option<bool>,
        #[arg(long)]
        victory: Option<bool>,
        #[arg(long)]
        close: bool,
    },
}

#[derive(Default, Deserialize)]
struct Run {
    id: String,
    #[serde(default)]
    digest: String,
    #[serde(default)]
    profile: Option<RunProfile>,
    wins: u64,
    departure: u64,
    #[serde(default)]
    last_victory: Option<u64>,
    #[serde(default)]
    repeat_support_pending: bool,
    #[serde(default)]
    initial_support_pending: bool,
    #[serde(default)]
    manual_party_pending: bool,
    #[serde(default)]
    party_switch_reserved: bool,
    #[serde(default)]
    loot_progress: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    flow_reserved: Vec<String>,
    #[serde(default)]
    support_refreshes: u32,
    #[serde(default)]
    battle_route: serde_json::Value,
    #[serde(default)]
    verified_party_slot: Option<u8>,
    #[serde(default)]
    active: bool,
    #[serde(default)]
    spell_slot: Option<u8>,
    #[serde(default)]
    spell_verified: bool,
    finished: bool,
    usage: Usage,
    #[serde(default)]
    apple_extensions: Vec<(Fruit, u32)>,
    #[serde(default)]
    reason: String,
}

impl Run {
    fn verified_repeat_from_victory(&self) -> bool {
        self.repeat_support_pending
            && self.wins > 0
            && self.last_victory == Some(self.departure)
    }

    fn origin_can_extend(&self, config: Option<&config::Quest>) -> bool {
        config.is_some_and(|q| {
            q.mirrored
                && !q.confirm_departure
                && (matches!(q.runs, Runs::Unlimited)
                    || fgo::runner::bounded_exp_resume_profile(q, self.wins)
                    || fgo::runner::bounded_refill_resume_profile(
                        q,
                        self.wins,
                        self.verified_repeat_from_victory(),
                    ))
                && q.repeat_slot_allowed(self.verified_party_slot)
        }) && self.loot_progress.is_none()
            && self.spell_slot.is_none()
            && self.flow_reserved.is_empty()
            && !self.party_switch_reserved
            && !self.manual_party_pending
            && (self.departure == 0 || self.last_victory == Some(self.departure))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    #[serde(skip)]
    live: bool,
    #[serde(skip)]
    finished: bool,
    run_id: String,
    pid: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    process_token: Option<String>,
    #[serde(skip)]
    stop_request: Option<StopRequest>,
    #[serde(skip_serializing_if = "Option::is_none")]
    confirmation: Option<Prompt>,
    #[serde(rename = "recognition_area", skip_serializing_if = "Option::is_none")]
    recognition_area: Option<RecognitionArea>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stop_after_run: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pause_state: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pause_epoch: Option<u64>,
    modes: Vec<&'static str>,
    state: &'static str,
    detail: String,
    wins: u64,
    departures: u64,
    refresh: u32,
    victory: String,
    left: Option<[u32; 2]>,
    limits: Option<[u32; 2]>,
    events: Vec<String>,
    updated: String,
    quest: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    profile: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runs: Option<Vec<RunChoice>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    budgets: Option<Vec<Budget>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    can_start: Option<bool>,
    can_check_resume: bool,
    stop_kind: &'static str,
    stopped_screen: Option<&'static str>,
    resume_candidates: Vec<&'static str>,
    extendable_fruits: Vec<Fruit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unresolved: Option<Unresolved>,
}

/// What the operator has to answer before a stopped run can be closed.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Unresolved {
    #[serde(skip_serializing_if = "Option::is_none")]
    fruit: Option<Fruit>,
    support: bool,
    battle: bool,
    /// Closing drops a loot list that was only partly counted.
    loot: bool,
    /// Recording the outcome also closes a run that reserved a command spell.
    spell: bool,
    revision: i64,
}

#[derive(Serialize)]
struct RunChoice {
    id: String,
    wins: u64,
    finished: bool,
}

#[derive(Serialize)]
struct Budget {
    kind: Fruit,
    left: u32,
    limit: u32,
    confirmed: u32,
    reserved: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum StartRoute {
    Support,
    QuestMenuOrSupport,
    InitialRefill,
}

#[derive(Serialize)]
struct Preflight {
    /// Finished runs of these settings. None of their budget carries over.
    previous_runs: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    spell_target: Option<u8>,
    digest: String,
    quest: String,
    target_wins: Option<u64>,
    budgets: Vec<Budget>,
    start_route: StartRoute,
}

struct Selection {
    root: PathBuf,
    profile: PathBuf,
    identity: String,
    run_id: Option<String>,
    explicit: bool,
    pid_file: PathBuf,
    log_file: PathBuf,
}

impl Selection {
    fn new(root: &Path, profile: Option<&Path>, run_id: Option<String>) -> Result<Self> {
        let explicit = profile.is_some();
        let root = root.canonicalize()?;
        let default = root.join("examples/lancer-vi.yaml");
        let requested = profile
            .map(|path| root.join(path))
            .unwrap_or_else(|| default.clone());
        let profile = match requested.canonicalize() {
            Ok(path) => path,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                match (requested.parent(), requested.file_name()) {
                    (Some(parent), Some(name)) => parent
                        .canonicalize()
                        .map_or_else(|_| requested.clone(), |parent| parent.join(name)),
                    _ => requested,
                }
            }
            Err(error) => return Err(error.into()),
        };
        let identity: String = profile
            .to_str()
            .context("設定パスが不正です")?
            .nfc()
            .collect();
        let (folder, stem) = if profile == default.canonicalize().unwrap_or(default) {
            (root.join(".local/verify2"), "vi")
        } else {
            let key = format!("{:x}", Sha256::digest(&identity));
            (root.join(".local/monitor").join(key), "run")
        };
        Ok(Self {
            root,
            profile,
            identity,
            run_id,
            explicit,
            pid_file: folder.join(format!("{stem}.pid")),
            log_file: folder.join(format!("{stem}.log")),
        })
    }
}

fn budgets(apples: &[Apple], usage: &Usage) -> Vec<Budget> {
    apples
        .iter()
        .map(|apple| {
            let debited = usage.counts.get(&apple.kind).copied().unwrap_or_default();
            let reserved = if usage.pending == Some(apple.kind) {
                usage.pending_quantity.unwrap_or(1)
            } else {
                0
            };
            Budget {
                kind: apple.kind,
                limit: apple.limit,
                left: apple.limit.saturating_sub(debited),
                confirmed: debited.saturating_sub(reserved),
                reserved,
            }
        })
        .collect()
}

struct Event {
    stamp: String,
    epoch: i64,
    name: String,
}

fn read_runs(db: &Connection, selection: &Selection) -> Result<(Vec<Run>, bool)> {
    let mut statement = db.prepare("SELECT state FROM runs ORDER BY rowid DESC")?;
    let mut rows = statement.query([])?;
    let mut runs = Vec::new();
    let mut pending = false;
    while let Some(row) = rows.next()? {
        let state: String = row.get(0)?;
        let value: serde_json::Value = serde_json::from_str(&state)?;
        let path = value["path"].as_str().context("台帳の設定パスが不正です")?;
        if path.nfc().eq(selection.identity.chars()) {
            runs.push(serde_json::from_value(value)?);
        } else {
            pending |= !value["finished"]
                .as_bool()
                .context("台帳の終了状態が不正です")?;
        }
    }
    Ok((runs, pending))
}

fn command_matches(command: &str, id: Option<&str>, selection: &Selection) -> bool {
    let resume = id.is_some_and(|id| {
        let resume = format!("fgo resume {id}");
        command == resume
            || matches!(
                command.strip_prefix(&resume),
                Some(
                    " --manual-party"
                        | " --repeat-support"
                        | " --turn-one"
                        | " --results"
                        | " --repeat-refill"
                )
            )
    });
    let command: String = command.nfc().collect();
    let start = format!("fgo run {}", selection.identity);
    let start = command.strip_prefix(&start).is_some_and(|suffix| {
        matches!(suffix, "" | " --repeat-refill")
            || suffix
                .strip_prefix(" --expected-digest ")
                .is_some_and(|rest| {
                    let (digest, previous) = rest
                        .split_once(PREVIOUS_RUN)
                        .map_or((rest, None), |(digest, id)| (digest, Some(id)));
                    valid_digest(digest)
                        && previous.is_none_or(|id| id.bytes().all(|b| b.is_ascii_hexdigit()))
                })
    });
    resume || start
}

const PREVIOUS_RUN: &str = " --previous-run ";

/// The runner follows a finished run but has not recorded its own yet.
fn starting_after(selection: &Selection, finished: &Run) -> Result<bool> {
    let Some(pid) = read_pid(&selection.pid_file)? else {
        return Ok(false);
    };
    Ok(
        Running::inspect(pid.0, &selection.root)?.is_some_and(|running| {
            command_matches(&running.command, None, selection)
                && running
                    .command
                    .ends_with(&format!("{PREVIOUS_RUN}{}", finished.id))
        }),
    )
}

/// A launch after the last recorded event that ended before creating its run.
fn failed_start(selection: &Selection, recorded: i64) -> Result<Option<String>> {
    let Some((_, launched)) = read_pid(&selection.pid_file)? else {
        return Ok(None);
    };
    let Some(mut log) = open_if_present(&selection.log_file)? else {
        return Ok(None);
    };
    let newer = launched
        .duration_since(UNIX_EPOCH)
        .is_ok_and(|age| age.as_secs_f64() > recorded as f64 + 1.0);
    Ok(if newer && log.metadata()?.modified()? >= launched {
        log_error(&tail(&mut log, 4096)?)
    } else {
        None
    })
}

fn read_pid(path: &Path) -> Result<Option<(i32, SystemTime)>> {
    let Some(mut file) = open_if_present(path)? else {
        return Ok(None);
    };
    let mut content = String::new();
    file.read_to_string(&mut content)?;
    let pid = match content.trim() {
        "" => 0,
        pid => pid.parse()?,
    };
    Ok(Some((pid, file.metadata()?.modified()?)))
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())
}

fn open_if_present(path: &Path) -> Result<Option<File>> {
    match File::open(path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn tail(file: &mut File, bytes: u64) -> Result<String> {
    file.seek(SeekFrom::Start(
        file.metadata()?.len().saturating_sub(bytes),
    ))?;
    let mut data = Vec::new();
    file.take(bytes).read_to_end(&mut data)?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}

fn last_action(log: &str, run_id: &str, quest: &str) -> &'static str {
    let prefix = format!("{run_id} / ");
    let summary = format!("{quest} /");
    let mut animation = None;
    for line in log.lines().rev() {
        match line {
            "敵消滅タップ送信済み" => return "敵消滅タップ送信済み",
            "絆レベルアップ確認済み" => return "絆レベルアップ",
            line if line.starts_with("絆画面の切り替わりを再確認") => {
                return "絆画面の切り替わりを確認中";
            }
            line if line.starts_with("Mission Control待機中") => {
                return "Mission Controlを閉じるまで入力待機";
            }
            line if line.starts_with("Mission Control終了") => {
                return "ミラーリング画面を再確認中";
            }
            "演出タップ送信済み" | "スキル演出を高速化" => {
                animation = Some("演出タップ送信済み")
            }
            line if line.starts_with("演出タップ見送り") => {
                animation = Some("演出タップ見送り")
            }
            _ => {}
        }
        if ["座標タップ ", "Error:", "周回モニター起動", &summary]
            .iter()
            .any(|prefix| line.starts_with(prefix))
        {
            break;
        }
        if line.starts_with(&prefix) && line.contains(" / Wave ") {
            let name = line.split(" / ").nth(3).unwrap_or_default();
            return match name.split('(').next().unwrap_or_default() {
                "CommandSpell" => "令呪の画面を照合",
                "Scroll" => "一覧を下へ",
                "ScrollBack" => "一覧を戻す",
                "Refresh" => "一覧を更新",
                "RefreshConfirm" => "一覧更新を確定",
                "Pick" => "サポートを選択",
                "Start" => "出撃",
                "Bond" => "絆の確認",
                "Exp" => "経験値の確認",
                "Loot" => "報酬の確認",
                "LootScroll" => "戦利品の次の行を確認",
                "DetailOpen" => "前衛の詳細を開く",
                "DetailInfo" => "INFOタブを選択",
                "DetailClose" => "顔を取得して詳細を閉じる",
                "SkipFriend" => "申請をスキップ",
                "Repeat" => "連続出撃",
                "RefillBottom" | "RefillTop" => "回復一覧",
                "IncreaseFruit" => "りんごの個数を調整",
                "Apple" => "りんごを選択",
                "Confirm" => "回復を確定",
                "Skill" => animation.unwrap_or("スキル"),
                "MasterMenu" => "マスター画面",
                "MasterSkill" => animation.unwrap_or("マスタースキル"),
                "EnemyTarget" => "敵を選択",
                "Target" => "対象を選択",
                "Attack" => "攻撃開始",
                "Np" => "宝具",
                "Card" => "カード",
                _ => "",
            };
        }
    }
    ""
}

fn log_error(log: &str) -> Option<String> {
    // anyhow's final line may be an indented generic cause. Keep the
    // actionable top-level hint, but only in the current terminal error block.
    let terminal = log.trim_end_matches(|c: char| c.is_whitespace());
    if let Some(index) = terminal
        .lines()
        .enumerate()
        .filter(|(_, line)| line.starts_with("Error: "))
        .map(|(index, _)| index)
        .last()
    {
        let mut lines = terminal.lines().skip(index);
        let header = lines.next()?.strip_prefix("Error: ")?;
        if header.starts_with("[MIRROR_")
            && lines.all(|line| {
                line.is_empty()
                    || line == "Caused by:"
                    || line.starts_with(' ')
                    || recognition_area::is_record(line)
            })
        {
            return Some(header.chars().take(320).collect());
        }
    }
    let detail: String = log
        .trim()
        .lines()
        .rfind(|line| !recognition_area::is_record(line))?
        .strip_prefix("Error: ")?
        .chars()
        .take(173)
        .collect();
    Some(if detail.contains("Screen Recording is not granted") {
        "画面収録の許可が必要です。システム設定で周回モニターを許可し、開き直してください".into()
    } else if detail.contains("Accessibility") {
        "周回モニターのアクセシビリティ権限を確認してください".into()
    } else if detail.contains("timed out waiting on channel") {
        "ミラーリングの接続がタイムアウトしました".into()
    } else {
        detail
    })
}

fn events_for_display(rows: &[Event], mut started: Option<&str>) -> Vec<String> {
    let mut events = Vec::new();
    for row in rows {
        if let Some(stamp) = started
            && row.stamp.as_str() <= stamp
        {
            events.push(format!("{}  自動周回を起動", &stamp[11..]));
            started = None;
        }
        let label = match row.name.split('(').next().unwrap_or_default() {
            "EnableSupportRoutes" => "編成分岐を設定",
            "ChooseRoute" => "戦闘手順を選択",
            "Depart" => "出撃",
            "Victory" => "勝利",
            "Loot" => "戦利品を記録",
            "LootPage" if row.name.contains("last=true") => "戦利品の全ページを集計",
            "LootPage" => "戦利品の途中経過を保存",
            "RefreshSupport" => "サポート更新",
            "EnableBatchRefill" => "まとめ回復を設定",
            "EnableFollowUp" => "追撃設定を反映",
            "Confirmed" => "AP回復",
            "Stop" => "停止",
            "Finish" => "終了",
            "Abort" => "中断",
            "Select" => "回復を選択",
            "Reserve" | "ReserveBatch" => "回復を予約",
            "Reconcile" => "回復を照合",
            "ManualRefill" => "手動回復を記録",
            _ => "記録",
        };
        let entry = format!("{}  {label}", &row.stamp[11..]);
        if events.last() != Some(&entry) {
            events.push(entry);
        }
    }
    if let Some(stamp) = started {
        events.push(format!("{}  自動周回を起動", &stamp[11..]));
    }
    events.truncate(3);
    events
}

fn runner_busy(root: &Path) -> Result<bool> {
    let Some(lock) = open_if_present(&root.join(".local/run.lock"))? else {
        return Ok(false);
    };
    match lock.try_lock() {
        Ok(()) => Ok(false),
        Err(std::fs::TryLockError::WouldBlock) => Ok(true),
        Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

fn spell_status(
    run: &Run,
    requested: Option<u8>,
    live: bool,
    modes: &mut Vec<&str>,
) -> Option<String> {
    let slot = run.spell_slot.or(requested)?;
    let summary = if run.spell_slot.is_none() {
        "上限1画・未予約"
    } else if run.spell_verified {
        modes.retain(|mode| *mode == "results");
        "1画消費確認済み・残り0画"
    } else {
        modes.clear();
        if live || run.finished {
            "1画予約・消費未確定・残り0画"
        } else {
            "1画予約・消費未確定・残り0画。勝敗を手動照合してください"
        }
    };
    Some(format!("前衛{slot}の令呪　{summary}"))
}

fn read_snapshot(
    selection: &Selection,
    check_runner: bool,
    verify_resume: bool,
) -> Result<Snapshot> {
    let current = (|| {
        let yaml = fs::read_to_string(&selection.profile)?;
        let config = config::parse(&yaml)?;
        Ok::<_, anyhow::Error>((yaml, config))
    })();
    let config = current.as_ref().map(|(_, config)| config);
    let ledger = selection.root.join(".local/runs.sqlite3");
    let no_ledger = selection.explicit && !ledger.try_exists()?;
    let mut db = if no_ledger {
        Connection::open_in_memory()?
    } else {
        Connection::open_with_flags(ledger, OpenFlags::SQLITE_OPEN_READ_ONLY)?
    };
    db.busy_timeout(Duration::from_millis(500))?;
    let transaction = db.transaction()?;
    let (runs, other_pending) = if no_ledger {
        (Vec::new(), false)
    } else {
        read_runs(&transaction, selection)?
    };
    if !selection.explicit {
        ensure!(runs.len() == 1, "対象の台帳を特定できません");
    }
    let latest = runs.first().map(|run| run.id.clone());
    let follows = selection.run_id.is_none() || selection.run_id == latest;
    let starting = match runs.first() {
        Some(run) if selection.explicit && follows && run.finished => {
            starting_after(selection, run)?
        }
        _ => false,
    };
    let selected = match &selection.run_id {
        _ if starting => None,
        Some(id) => Some(
            runs.iter()
                .find(|run| &run.id == id)
                .context("指定の実行IDはこの設定の台帳にありません")?,
        ),
        None => runs
            .iter()
            .find(|run| !run.finished)
            .or_else(|| runs.first()),
    };
    let no_run = Run::default();
    let run = selected.unwrap_or(&no_run);
    let last_victory = if run.wins > 0 && run.last_victory.is_none() {
        fgo::journal::recorded_victory(&transaction, &run.id)?
    } else {
        run.last_victory
    };
    let quest = if let Some(run) = selected {
        run.profile
            .as_ref()
            .map_or("クエスト名不明", |profile| &profile.quest)
    } else {
        config
            .as_ref()
            .map_or("クエスト名不明", |config| &config.quest)
    };
    let (events, victory) = if let Some(run) = selected {
        let events = transaction
            .prepare(
                "SELECT datetime(created,'localtime'), unixepoch(created), event
             FROM events WHERE id=? ORDER BY rowid DESC LIMIT 12",
            )?
            .query_map([&run.id], |row| {
                Ok(Event {
                    stamp: row.get(0)?,
                    epoch: row.get(1)?,
                    name: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let victory = transaction
            .query_row(
                "SELECT strftime('%m-%d %H:%M',created,'localtime')
             FROM events WHERE id=? AND event='Victory' ORDER BY rowid DESC LIMIT 1",
                [&run.id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        (events, victory)
    } else {
        (Vec::new(), None)
    };
    let revision = match selected {
        Some(run) => fgo::journal::record_revision(&transaction, &run.id)?,
        None => 0,
    };
    transaction.commit()?;

    let mut pid = 0;
    let mut start = None;
    if !(selection.explicit && run.finished)
        && let Some((recorded, modified)) = read_pid(&selection.pid_file)?
    {
        pid = recorded;
        start = Some(modified);
    }
    let running = Running::inspect(pid, &selection.root)?;
    let live = running.as_ref().is_some_and(|running| {
        command_matches(
            &running.command,
            selected.map(|run| run.id.as_str()),
            selection,
        )
    });
    let stop_request = running
        .filter(|_| live)
        .and_then(|running| running.recorded(&selection.pid_file));
    let process_token = stop_request.as_ref().map(|request| request.token.clone());
    let mut confirmation = stop_request
        .as_ref()
        .filter(|_| selection.explicit && selected.is_some() && !run.finished)
        .and_then(|request| request.pending_confirmation(&selection.pid_file, &run.id));
    let stop_after_run = stop_request
        .as_ref()
        .and_then(|request| request.after_run_status(&selection.pid_file));
    let pause = stop_request
        .as_ref()
        .filter(|_| selection.explicit && selected.is_some() && !run.finished)
        .and_then(|request| request.pause_status(&selection.pid_file));
    let started = match start.filter(|_| live) {
        Some(start) => {
            let epoch = i64::try_from(start.duration_since(UNIX_EPOCH)?.as_secs())?;
            Some(db.query_row(
                "SELECT datetime(?,'unixepoch','localtime')",
                [epoch],
                |row| row.get::<_, String>(0),
            )?)
        }
        None => None,
    };
    let mut recognition_area = None;
    let (mut state, mut detail) = if run.finished {
        let failed = match events.first() {
            Some(last) if selection.explicit && follows => failed_start(selection, last.epoch)?,
            _ => None,
        };
        (
            "終了",
            failed.map_or_else(
                || {
                    if events.first().is_some_and(|e| {
                        e.name.starts_with("Finish") || e.name == "CloseUnknownBattle"
                    }) && !run.reason.is_empty()
                    {
                        run.reason.clone()
                    } else {
                        "この周回は終了しました".into()
                    }
                },
                |error| format!("新しい周回を開始できませんでした。{error}"),
            ),
        )
    } else if let Some(start) = start.filter(|_| live) {
        let mut action = "";
        let mut updated = start;
        if let Some(mut file) = open_if_present(&selection.log_file)? {
            let modified = file.metadata()?.modified()?;
            if modified >= start {
                let log = tail(&mut file, 65_536)?;
                action = last_action(&log, &run.id, quest);
                let now = SystemTime::now();
                if selection.explicit && selected.is_some() && stop_request.is_some() {
                    recognition_area = recognition_area::latest(&log, start, now);
                }
                if !action.is_empty() {
                    updated = recognition_area::action_time(&log, start, modified, now);
                }
            }
        }
        let age = SystemTime::now()
            .duration_since(updated)
            .unwrap_or_default()
            .as_secs();
        let state = if age >= 60 {
            "応答確認"
        } else {
            "実行中"
        };
        let detail = match action {
            "" => "操作記録を待っています".into(),
            _ => {
                let step = match action {
                    "一覧を下へ"
                    | "一覧を戻す"
                    | "一覧を更新"
                    | "一覧更新を確定"
                    | "サポートを選択" => "サポート検索",
                    "経験値の確認" | "報酬の確認" | "申請をスキップ" | "連続出撃" => {
                        "リザルト"
                    }
                    "回復一覧" | "りんごの個数を調整" | "りんごを選択" | "回復を確定" => {
                        "AP回復"
                    }
                    action if action.starts_with('絆') => "リザルト",
                    _ if run.active => "戦闘中",
                    _ => "周回準備",
                };
                let route = run
                    .battle_route
                    .as_u64()
                    .and_then(|index| usize::try_from(index).ok())
                    .filter(|_| step == "戦闘中")
                    .and_then(|index| run.profile.as_ref()?.support_routes.get(index));
                match route {
                    Some(route) => format!("{step} · {route}  /  {action}"),
                    None => format!("{step}  /  {action}"),
                }
            }
        };
        (state, format!("{detail}  ·  ログ更新{age}秒前"))
    } else {
        let stopped = events.first().filter(|event| {
            event.name.starts_with("Stop(") || event.name.starts_with("ExtendAppleBudget(")
        });
        let newer = stopped.zip(start).is_some_and(|(event, start)| {
            start
                .duration_since(UNIX_EPOCH)
                .is_ok_and(|elapsed| elapsed.as_secs_f64() > event.epoch as f64 + 1.0)
        });
        let mut detail = match run.reason.as_str() {
            _ if stopped.is_none() || newer || run.reason.is_empty() => "周回プロセスが見つかりません",
            "ミラーリング未接続・非表示・縦向き" => "ミラーリング接続または横向き表示を確認できません。iPhoneのロック後に接続を確認してください",
            reason if reason.contains("mirroring calibration") => "ミラーリングの表示サイズが登録画像と一致しません",
            reason => reason,
        }.to_owned();
        if (newer || stopped.is_none())
            && let Some(start) = start
            && let Some(mut file) = open_if_present(&selection.log_file)?
            && file.metadata()?.modified()? >= start
            && let Some(error) = log_error(&tail(&mut file, 4096)?)
        {
            detail = error;
        }
        ("停止", detail)
    };

    if let Some(pause) = pause.filter(|pause| pause.reason != PauseReason::Running) {
        state = "一時停止";
        confirmation = None;
        recognition_area = None;
        detail = if pause.reason == PauseReason::DisplaySleep {
            "Macの画面がスリープしたため一時停止しました。画面を起こしてから再開してください。"
        } else {
            "一時停止中。再開時に画面を再確認します。"
        }
        .into();
    }
    if stop_after_run == Some("pending") && !run.finished {
        detail = format!("この周回で停止予定。{detail}");
    }

    let mut modes = if selected.is_none()
        || live
        || run.finished
        || run.usage.pending.is_some()
        || run.usage.selection.is_some()
    {
        Vec::new()
    } else if run.flow_reserved.iter().any(|key| key == "quest_menu") {
        detail = "クエスト選択が未確定です。画面と消費状況を確認し、実行を閉じてください".into();
        Vec::new()
    } else if run.initial_support_pending {
        detail = "サポート選択後の出撃が未確定です。クエストと編成を確認してください".into();
        vec!["battle"]
    } else if run.active {
        if !live {
            detail = format!("第{}戦の勝敗未確定。{detail}。", run.departure);
        }
        vec!["battle", "results"]
    } else if run.repeat_support_pending || run.usage.refilled_before_first_departure(run.departure)
    {
        if last_victory == Some(run.departure) {
            vec!["repeat", "results", "refill"]
        } else {
            vec!["repeat", "refill"]
        }
    } else if run.departure != 0 && last_victory != Some(run.departure) {
        if !live {
            detail = "敗北・撤退後は通常のサポート選択から再開してください".into();
        }
        vec!["support"]
    } else if run.reason == monitor_stop::AFTER_RESULTS {
        vec!["results"]
    } else if run.wins != 0 {
        vec!["support", "repeat", "results", "refill"]
    } else {
        vec!["support", "refill"]
    };

    let busy = selection.explicit
        && !live
        && (other_pending || (check_runner && runner_busy(&selection.root)?));
    if !live && !run.finished {
        if let Err(error) = &current {
            state = "設定を確認";
            detail = format!("周回YAMLを確認してください。{error:#}");
            modes.clear();
        } else if busy {
            state = "実行を確認";
            detail = if other_pending {
                "別の設定の未完了実行があります"
            } else {
                "CLIなどから起動された実行があります"
            }
            .into();
            modes.clear();
        } else if selected.is_none() {
            state = "開始可能";
            if start.is_none() {
                detail = "対象の実行履歴はありません".into();
            }
        } else if let Ok((yaml, config)) = &current {
            let mirrored_resume =
                config.mirrored && (config.confirm_departure || config.runs == Runs::Unlimited);
            if modes.contains(&"support")
                && run.departure == 0
                && run.wins == 0
                && (run.manual_party_pending || run.reason == fgo::runner::MANUAL_SUPPORT)
                && !run.party_switch_reserved
                && run.flow_reserved.is_empty()
                && run.battle_route.is_null()
                && run.spell_slot.is_none()
                && run.loot_progress.is_none()
                && fgo::runner::manual_party_profile(config)
            {
                modes.push("party");
            }
            modes.retain(|mode| match *mode {
                "support" | "party" => true,
                "repeat" => {
                    (mirrored_resume
                        || (run.repeat_support_pending
                            && fgo::runner::bounded_exp_resume_profile(config, run.wins)))
                        && config.repeat_slot_allowed(run.verified_party_slot)
                }
                "refill" => {
                    config.repeat_slot_allowed(run.verified_party_slot)
                        && fgo::runner::repeat_refill_available(
                            config,
                            run.wins,
                            run.verified_repeat_from_victory(),
                            !run.apple_extensions.is_empty(),
                            &fgo::journal::extended_apples(&config.apples, &run.apple_extensions),
                            &run.usage,
                        )
                }
                "battle" => {
                    mirrored_resume
                        && !config.spam_active(1)
                        && config.shuffle.is_none_or(|r| r.wave != 1)
                        && config
                            .turns
                            .first()
                            .is_some_and(|t| t.auto_casts.is_empty())
                        && (!config
                            .support
                            .routes
                            .iter()
                            .any(|route| route.party.is_some())
                            || run
                                .battle_route
                                .as_u64()
                                .and_then(|index| usize::try_from(index).ok())
                                .and_then(|index| config.support.routes.get(index))
                                .is_some_and(|route| route.party.is_some()))
                }
                "results" => {
                    config.loot.is_some()
                        || (last_victory == Some(run.departure)
                            && run.wins > 0
                            && fgo::runner::bounded_exp_resume_profile(config, run.wins))
                        || mirrored_resume
                        || run.reason == monitor_stop::AFTER_RESULTS
                }
                _ => false,
            });

            let problem = if run
                .profile
                .as_ref()
                .is_some_and(|profile| !profile.matches_yaml(yaml))
            {
                Some("実行開始時のYAMLと一致しません".into())
            } else if !valid_digest(&run.digest) {
                Some("実行開始時の設定・手本の識別値が不明です".into())
            } else if verify_resume && !modes.is_empty() {
                match check_yaml(selection, yaml) {
                    Ok(digest) if digest == run.digest => None,
                    Ok(_) => Some("実行開始時の設定・手本と一致しません".into()),
                    Err(error) => Some(format!("設定・手本を確認できません。{error:#}")),
                }
            } else {
                None
            };
            if let Some(problem) = problem {
                state = "設定を確認";
                detail = problem;
                modes.clear();
            } else if modes.is_empty() {
                if run.usage.pending.is_some() || run.usage.selection.is_some() {
                    detail = format!("{detail}。回復履歴を照合してください");
                } else if run.active {
                    detail.push_str("この設定ではモニターから戦闘・リザルトを再開できません");
                }
            }
        }
    }

    let requested = if let Some(run) = selected {
        run.profile.as_ref().and_then(|p| p.spell_target)
    } else {
        config
            .as_ref()
            .ok()
            .and_then(|q| q.command_spell.as_ref())
            .map(|p| p.slot)
    };
    if let Some(message) = spell_status(run, requested, live, &mut modes) {
        detail = format!("{message}。{detail}");
    }
    let can_check_resume = !modes.is_empty();
    let resume_candidates = modes.clone();
    if !verify_resume {
        modes.clear();
    }

    let apples = match selected {
        Some(run) => run
            .profile
            .as_ref()
            .map(|profile| profile.apples.as_slice()),
        None if !live => config.as_ref().ok().map(|config| config.apples.as_slice()),
        None => None,
    };
    let budget = apples.map(|apples| {
        budgets(
            &fgo::journal::extended_apples(apples, &run.apple_extensions),
            &run.usage,
        )
    });
    let short_fruit = fgo::recovery::short_budget_fruit(&detail);
    let just_extended = events
        .first()
        .is_some_and(|event| event.name.starts_with("ExtendAppleBudget("));
    let stop_kind = if live {
        "running"
    } else if run.finished {
        "finished"
    } else if run.usage.pending.is_some() || run.usage.selection.is_some() {
        "refill_unconfirmed"
    } else if run.initial_support_pending {
        "support_unconfirmed"
    } else if run.active {
        "battle_unconfirmed"
    } else if detail.starts_with("[AP_NO_BUDGET]") || short_fruit.is_some() {
        if just_extended {
            "budget_extended"
        } else if apples.is_none_or(|items| items.iter().all(|a| a.limit == 0)) {
            "refill_disabled"
        } else {
            "budget_exhausted"
        }
    } else if detail.starts_with("[AP_STOCK_INSUFFICIENT]") {
        "stock_insufficient"
    } else if detail.starts_with("[AP_BATCH_TOO_SMALL]") {
        "batch_too_small"
    } else if detail.starts_with("AP不足・りんご上限") {
        "refill_cause_unknown"
    } else if detail.contains("ミラーリング接続") || detail.contains("ミラーリング未接続")
    {
        "mirror_disconnected"
    } else if detail.contains("権限") || detail.contains("permission") {
        "permission_missing"
    } else if state == "設定を確認" {
        "settings_mismatch"
    } else if detail.contains("画面") || detail.contains("表示サイズ") {
        "screen_mismatch"
    } else if !run.id.is_empty() {
        "stopped"
    } else {
        "ready"
    };
    let stopped_screen = match stop_kind {
        "budget_exhausted"
        | "budget_extended"
        | "refill_disabled"
        | "stock_insufficient"
        | "batch_too_small"
        | "refill_cause_unknown" => Some("refill"),
        _ if detail.starts_with("[RESULT_EXP_STALLED]") => Some("exp"),
        _ => None,
    };
    let extendable_fruits = if !busy
        && stop_kind == "budget_exhausted"
        && events
            .first()
            .is_some_and(|event| event.name.starts_with("Stop("))
        && run.origin_can_extend(config.ok())
        && (short_fruit.is_some()
            || budget
                .as_ref()
                .is_some_and(|items| items.iter().all(|a| a.left == 0)))
    {
        apples
            .unwrap_or_default()
            .iter()
            .filter_map(|a| {
                (a.kind != Fruit::Quartz
                    && a.limit > 0
                    && short_fruit.is_none_or(|kind| kind == a.kind))
                .then_some(a.kind)
            })
            .collect()
    } else {
        Vec::new()
    };
    let legacy = |field: fn(&Budget) -> u32| {
        budget.as_ref().map(|budget| {
            [Fruit::Bronze, Fruit::Silver].map(|kind| {
                budget
                    .iter()
                    .find(|entry| entry.kind == kind)
                    .map_or(0, field)
            })
        })
    };
    let limits = legacy(|entry| entry.limit);
    let left = legacy(|entry| entry.left);
    let can_start = selection.explicit
        && follows
        && runs.iter().all(|run| run.finished)
        && !busy
        && !live
        && config.is_ok();

    let unresolved = (selection.explicit
        && selected.is_some()
        && !run.finished
        && !live
        && !(check_runner && runner_busy(&selection.root)?))
    .then_some(Unresolved {
        fruit: run.usage.pending,
        support: run.initial_support_pending,
        battle: run.active,
        loot: run.loot_progress.is_some(),
        spell: run.spell_slot.is_some(),
        revision,
    });

    let updated = db.query_row("SELECT time('now','localtime')", [], |row| row.get(0))?;
    Ok(Snapshot {
        live,
        finished: run.finished,
        run_id: run.id.clone(),
        pid,
        process_token,
        stop_request,
        confirmation,
        recognition_area,
        stop_after_run,
        pause_state: pause.map(|pause| pause.reason.label()),
        pause_epoch: pause.map(|pause| pause.epoch),
        modes,
        state,
        detail,
        wins: run.wins,
        departures: run.departure,
        refresh: run.support_refreshes,
        victory: victory.unwrap_or_else(|| "未記録".into()),
        left,
        limits,
        events: events_for_display(&events, started.as_deref()),
        updated,
        quest: quest.into(),
        profile: selection.explicit.then(|| selection.profile.clone()),
        runs: selection.explicit.then(|| {
            runs.into_iter()
                .map(|run| RunChoice {
                    id: run.id,
                    wins: run.wins,
                    finished: run.finished,
                })
                .collect()
        }),
        budgets: budget,
        can_start: selection.explicit.then_some(can_start),
        can_check_resume,
        stop_kind,
        stopped_screen,
        resume_candidates,
        extendable_fruits,
        unresolved,
    })
}

fn settle(selection: &Selection, id: &str, revision: i64, answers: &Settlement) -> Result<()> {
    let snapshot = read_snapshot(selection, true, false)?;
    ensure!(
        snapshot.run_id == id && snapshot.unresolved.is_some(),
        "実行プロセスまたは台帳が変わりました。再確認してください"
    );
    // Opening the ledger takes the device lock, so a runner cannot start here.
    fgo::journal::Journal::open(&selection.root.join(".local"))?.settle(id, revision, answers)?;
    Ok(())
}

fn check_profile(selection: &Selection, path: &Path) -> Result<String> {
    let check = Command::new(selection.root.join("target/debug/fgo"))
        .current_dir(&selection.root)
        .arg("check")
        .arg(path)
        .arg("--print-digest")
        .output()
        .context("周回設定の検査を実行できません")?;
    ensure!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr).trim()
    );
    let digest = std::str::from_utf8(&check.stdout)?.trim();
    ensure!(valid_digest(digest), "設定・手本の識別値を読み取れません");
    Ok(digest.into())
}

fn check_yaml(selection: &Selection, yaml: &str) -> Result<String> {
    let mut pinned = tempfile::NamedTempFile::new()?;
    pinned.write_all(yaml.as_bytes())?;
    check_profile(selection, pinned.path())
}

fn preflight(selection: &Selection) -> Result<Preflight> {
    ensure!(selection.explicit, "周回YAMLを指定してください");
    let snapshot = read_snapshot(selection, true, false)?;
    ensure!(
        snapshot.can_start == Some(true),
        "実行履歴・実行中の処理・周回YAMLを確認してください"
    );
    let yaml = fs::read_to_string(&selection.profile)?;
    let config = config::parse(&yaml)?;
    let digest = check_yaml(selection, &yaml)?;
    Ok(Preflight {
        previous_runs: snapshot.runs.map_or(0, |runs| runs.len()),
        spell_target: config.command_spell.as_ref().map(|p| p.slot),
        digest,
        budgets: budgets(&config.apples, &Usage::default()),
        start_route: if config.initial_refill {
            StartRoute::InitialRefill
        } else if config.flow.contains_key(&config::FlowScreen::QuestMenu) {
            StartRoute::QuestMenuOrSupport
        } else {
            StartRoute::Support
        },
        quest: config.quest,
        target_wins: match config.runs {
            Runs::Count(wins) => Some(wins),
            Runs::Unlimited => None,
        },
    })
}

struct ControlProof<'a> {
    digest: Option<&'a str>,
    process_token: Option<&'a str>,
    pause_epoch: Option<u64>,
    revision: Option<i64>,
}

#[cfg(unix)]
fn control(
    selection: &Selection,
    id: &str,
    expected_pid: i32,
    mode: &str,
    proof: ControlProof<'_>,
) -> Result<()> {
    use std::os::unix::process::CommandExt;
    let ControlProof {
        digest,
        process_token,
        pause_epoch,
        revision,
    } = proof;

    fn lock(path: &Path) -> Result<File> {
        let file = File::options().create(true).append(true).open(path)?;
        file.try_lock().context("別の実行が進行中です")?;
        Ok(file)
    }

    let local = selection.root.join(".local");
    let legacy = local.join("verify2");
    if mode != "start" && !selection.explicit {
        ensure!(
            local.join("runs.sqlite3").is_file(),
            "周回台帳が見つかりません"
        );
    }
    fs::create_dir_all(&legacy)?;
    let _launcher = lock(&legacy.join("vi.launch"))?;
    let stop = match mode {
        "stop" => Some(Request::Immediate),
        "stop-after-run" => Some(Request::AfterRun),
        _ => None,
    };
    let pause = match mode {
        "pause" => Some(true),
        "continue" => Some(false),
        _ => None,
    };
    ensure!(
        pause.is_none() || (selection.explicit && !id.is_empty()),
        "一時停止する周回を選択してください"
    );
    let live_control = stop.is_some() || pause.is_some();
    let runner = (!live_control)
        .then(|| lock(&local.join("run.lock")))
        .transpose()?;
    let snapshot = read_snapshot(selection, false, mode != "start" && !live_control)?;
    ensure!(
        snapshot.pid == expected_pid
            && (snapshot.run_id == id || (stop.is_some() && id.is_empty())),
        "実行プロセスまたは台帳が変わりました。再確認してください"
    );
    if live_control {
        ensure!(
            snapshot.live && !snapshot.finished,
            "対象プロセスを確認できません"
        );
        let request = snapshot
            .stop_request
            .filter(|request| Some(request.token.as_str()) == process_token)
            .context("対象プロセスを確認できません。画面を再確認してください")?;
        if let Some(stop) = stop {
            request
                .send(&selection.pid_file, stop)
                .context("停止要求を送信できません")?;
        } else if let Some(pause) = pause {
            request.request_pause(
                &selection.pid_file,
                pause_epoch.context("一時停止の状態を読み直してください")?,
                pause,
            )?;
        }
        return Ok(());
    }

    let mut command = Command::new(selection.root.join("target/debug/fgo"));
    if mode == "start" {
        ensure!(
            snapshot.can_start == Some(true),
            "この設定で新規開始できません"
        );
        let digest = digest
            .filter(|value| valid_digest(value))
            .context("検査済みの開始確認が必要です")?;
        ensure!(
            check_profile(selection, &selection.profile)? == digest,
            "確認後に設定・手本が変わりました"
        );
        command
            .arg("run")
            .arg(&selection.profile)
            .args(["--expected-digest", digest]);
        if !snapshot.run_id.is_empty() {
            command.args(["--previous-run", &snapshot.run_id]);
        }
    } else {
        ensure!(
            !snapshot.live && !snapshot.finished && snapshot.modes.contains(&mode),
            "台帳と再開位置が一致しません。{}",
            snapshot.detail
        );
        let flag = match mode {
            "support" => None,
            "party" => Some("--manual-party"),
            "repeat" => Some("--repeat-support"),
            "battle" => Some("--turn-one"),
            "results" => Some("--results"),
            "refill" => Some("--repeat-refill"),
            _ => bail!("再開位置を選択してください"),
        };
        command.args(["resume", id]).args(flag);
        if let Some(revision) = revision {
            ensure!(
                snapshot
                    .unresolved
                    .is_some_and(|item| item.revision == revision),
                "表示後に台帳が変わりました。再開位置を選び直してください"
            );
            command.args(["--expected-revision", &revision.to_string()]);
        }
    }

    let folder = selection
        .pid_file
        .parent()
        .context("実行記録の保存先が不明です")?;
    fs::create_dir_all(folder)?;
    let mut log = File::options()
        .create(true)
        .append(true)
        .open(&selection.log_file)?;
    if selection.explicit {
        writeln!(log, "周回モニター起動")?;
    }
    let mut pid = tempfile::NamedTempFile::new_in(folder)?;
    let request = tempfile::Builder::new()
        .prefix("stop-")
        .rand_bytes(16)
        .tempfile_in(folder)?;
    command
        .env("FGO_MONITOR_STOP_FILE", request.path())
        .env(
            "FGO_MONITOR_PAUSE",
            if selection.explicit { "1" } else { "0" },
        )
        .current_dir(&selection.root)
        .arg0("fgo")
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(log.try_clone()?)
        .stderr(log);
    // fgo acquires run.lock itself. Serialize monitor requests until the PID is visible.
    drop(runner);
    let mut child = command.spawn().context("周回プログラムを開始できません")?;
    let publish = || -> Result<()> {
        let Some(running) = Running::inspect(i32::try_from(child.id())?, &selection.root)? else {
            bail!("周回の停止先を確認できません。起動を中止します")
        };
        running.publish(&selection.pid_file, request)?;
        write!(pid, "{}", child.id())?;
        pid.persist(&selection.pid_file)?;
        // Release the child only after both files are visible. EOF on a
        // publisher crash makes the child exit before it opens the journal.
        child
            .stdin
            .take()
            .context("起動通知なし")?
            .write_all(b"1")?;
        Ok(())
    };
    if let Err(error) = publish() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok(())
}

#[cfg(not(unix))]
fn control(_: &Selection, _: &str, _: i32, _: &str, _: ControlProof<'_>) -> Result<()> {
    bail!("この環境ではモニターから操作できません")
}

#[derive(Clone, Copy)]
enum Approval {
    Departure,
    Spell(u8),
    Quartz,
}

fn answer_confirmation(
    selection: &Selection,
    run_id: &str,
    expected_pid: i32,
    process_token: &str,
    challenge: &str,
    approval: Approval,
    approve: bool,
) -> Result<()> {
    ensure!(
        selection.explicit && !run_id.is_empty(),
        "周回設定と実行IDを指定してください"
    );
    let snapshot = read_snapshot(selection, false, false)?;
    ensure!(
        snapshot.live
            && !snapshot.finished
            && snapshot.pid == expected_pid
            && snapshot.run_id == run_id,
        "実行プロセスまたは台帳が変わりました。再確認してください"
    );
    let answer = checked_answer(snapshot.confirmation.as_ref(), challenge, approval, approve)?;
    let request = snapshot
        .stop_request
        .filter(|request| request.token == process_token)
        .context("対象プロセスを確認できません。画面を再確認してください")?;
    request.answer_confirmation(&selection.pid_file, run_id, challenge, answer)
}

fn checked_answer(
    prompt: Option<&Prompt>,
    challenge: &str,
    approval: Approval,
    approve: bool,
) -> Result<Answer> {
    use fgo::session::confirmation::Kind;
    ensure!(
        prompt.is_some_and(|prompt| prompt.challenge == challenge
            && match approval {
                Approval::Departure =>
                    prompt.kind.command_spell_slot().is_none() && prompt.kind != Kind::Quartz,
                Approval::Spell(slot) => prompt.kind.command_spell_slot() == Some(slot),
                Approval::Quartz => prompt.kind == Kind::Quartz,
            }),
        "操作確認または対象枠が変わりました。画面を再確認してください"
    );
    Ok(match (approve, approval) {
        (true, Approval::Spell(slot)) => Answer::CommandSpell(slot),
        (true, Approval::Quartz) => Answer::Quartz,
        (true, Approval::Departure) => Answer::Approve,
        (false, _) => Answer::Reject,
    })
}

fn main() -> Result<()> {
    let args = Args::parse();
    let selection = Selection::new(&args.root, args.profile.as_deref(), args.run)?;
    match args.action {
        Some(Action::Control {
            run_id,
            pid,
            mode,
            digest,
            process_token,
            pause_epoch,
            revision,
        }) => control(
            &selection,
            &run_id,
            pid,
            &mode,
            ControlProof {
                digest: digest.as_deref(),
                process_token: process_token.as_deref(),
                pause_epoch,
                revision,
            },
        ),
        Some(Action::Quartz {
            run_id,
            pid,
            process_token,
            challenge,
            answer,
        }) => answer_confirmation(
            &selection,
            &run_id,
            pid,
            &process_token,
            &challenge,
            Approval::Quartz,
            answer == "approve",
        ),
        Some(Action::Departure {
            run_id,
            pid,
            process_token,
            challenge,
            answer,
        }) => answer_confirmation(
            &selection,
            &run_id,
            pid,
            &process_token,
            &challenge,
            Approval::Departure,
            answer == "approve",
        ),
        Some(Action::CommandSpell {
            run_id,
            pid,
            process_token,
            challenge,
            slot,
            answer,
        }) => answer_confirmation(
            &selection,
            &run_id,
            pid,
            &process_token,
            &challenge,
            Approval::Spell(slot),
            answer == "approve",
        ),
        Some(Action::CloseUnknownBattle {
            run_id,
            revision,
            confirmed_outside_battle,
        }) => {
            ensure!(
                confirmed_outside_battle && selection.explicit,
                "戦闘を抜けたことを確認してください"
            );
            let snapshot = read_snapshot(&selection, true, false)?;
            ensure!(
                !snapshot.live
                    && snapshot.run_id == run_id
                    && snapshot.unresolved.is_some_and(|u| {
                        u.battle
                            && !u.support
                            && !u.loot
                            && !u.spell
                            && u.fruit.is_none()
                            && u.revision == revision
                    }),
                "実行中、対象不一致、または勝敗以外の未確定項目があります"
            );
            fgo::journal::Journal::open(&selection.root.join(".local"))?
                .close_unknown_battle(&run_id, revision)?;
            Ok(())
        }
        Some(Action::Settle {
            run_id,
            revision,
            stock,
            departed,
            victory,
            close,
        }) => settle(
            &selection,
            &run_id,
            revision,
            &Settlement {
                stock,
                departed,
                victory,
                close,
            },
        ),
        Some(Action::ExtendAppleBudget {
            run_id,
            revision,
            fruit,
            additional,
        }) => {
            ensure!(
                selection.explicit && selection.run_id.as_deref() == Some(run_id.as_str()),
                "対象の設定と実行IDを選んでください"
            );
            let snapshot = read_snapshot(&selection, true, false)?;
            ensure!(
                snapshot.run_id == run_id
                    && snapshot.extendable_fruits.contains(&fruit)
                    && snapshot
                        .unresolved
                        .is_some_and(|item| item.revision == revision),
                "停止時の台帳または回復上限を確認してください"
            );
            let digest = check_profile(&selection, &selection.profile)?;
            fgo::journal::Journal::open(&selection.root.join(".local"))?
                .extend_apple_budget(&run_id, revision, &digest, fruit, additional)?;
            Ok(())
        }
        Some(Action::Preflight) => {
            println!("{}", serde_json::to_string(&preflight(&selection)?)?);
            Ok(())
        }
        action => {
            let snapshot = read_snapshot(
                &selection,
                true,
                matches!(action, Some(Action::ResumeOptions)),
            )?;
            println!("{}", serde_json::to_string(&snapshot)?);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fgo::session::confirmation::Kind;

    #[test]
    fn terminal_mirror_hint_reaches_status_but_a_stale_hint_does_not() {
        let hint = "[MIRROR_WINDOW] 画面確認で停止。次: 再接続してください。";
        let terminal = format!("startup\nError: {hint}\n\nCaused by:\n    bad geometry\n");
        assert_eq!(log_error(&terminal).as_deref(), Some(hint));
        assert_eq!(log_error(&format!("{terminal}new run has started")), None);
        assert_eq!(
            log_error(&format!("{terminal}new run\nError: some failure\n")).as_deref(),
            Some("some failure")
        );
    }

    #[test]
    fn quartz_requires_a_separate_command() {
        let prompt = Prompt {
            run_id: "run".into(),
            challenge: "one".into(),
            kind: Kind::Quartz,
        };
        let check = |a| checked_answer(Some(&prompt), "one", a, true);
        assert!(check(Approval::Departure).is_err());
        assert!(check(Approval::Spell(1)).is_err());
        assert_eq!(check(Approval::Quartz).unwrap(), Answer::Quartz);
        assert!(checked_answer(Some(&prompt), "old", Approval::Quartz, true).is_err());
        assert_eq!(
            checked_answer(Some(&prompt), "one", Approval::Quartz, false).unwrap(),
            Answer::Reject
        );
    }
    #[test]
    fn reservations_disable_replay_and_distinguish_spent_from_pending() {
        let mut r = Run::default();
        let mut modes = vec!["battle", "results"];
        assert!(spell_status(&r, None, false, &mut modes).is_none());
        assert!(
            spell_status(&r, Some(1), false, &mut modes)
                .unwrap()
                .contains("未予約")
        );
        r.spell_slot = Some(2);
        let pending = spell_status(&r, Some(1), false, &mut modes).unwrap();
        assert!(pending.contains("前衛2") && pending.contains("未確定") && modes.is_empty());
        modes = vec!["battle", "results"];
        r.spell_verified = true;
        assert!(
            spell_status(&r, None, false, &mut modes)
                .unwrap()
                .contains("確認済み")
        );
        assert_eq!(modes, vec!["results"]);
    }

    #[test]
    fn the_command_spell_endpoint_requires_the_displayed_slot() -> Result<()> {
        let prompt = Prompt {
            run_id: "fixture".into(),
            challenge: "ask-current".into(),
            kind: Kind::CommandSpell2,
        };
        let arguments = |slot| {
            [
                "farm-status",
                "--root",
                ".",
                "--profile",
                "fixture.yaml",
                "--run",
                "fixture",
                "command-spell",
                "fixture",
                "42",
                "--process-token",
                "stop-fixture",
                "--challenge",
                "ask-current",
                "--slot",
                slot,
                "approve",
            ]
        };
        assert!(Args::try_parse_from(arguments("0")).is_err());
        assert!(Args::try_parse_from(arguments("4")).is_err());
        for requested in ["1", "2", "3"] {
            let Some(Action::CommandSpell {
                challenge,
                slot,
                answer,
                ..
            }) = Args::try_parse_from(arguments(requested))?.action
            else {
                panic!("令呪確認引数を読み取れません");
            };
            let result = checked_answer(
                Some(&prompt),
                &challenge,
                Approval::Spell(slot),
                answer == "approve",
            );
            if requested == "2" {
                assert_eq!(result?, Answer::CommandSpell(2));
            } else {
                assert!(result.is_err());
            }
        }
        assert!(
            checked_answer(Some(&prompt), &prompt.challenge, Approval::Departure, true).is_err()
        );
        assert!(checked_answer(Some(&prompt), "ask-expired", Approval::Spell(2), true).is_err());
        assert_eq!(
            checked_answer(Some(&prompt), &prompt.challenge, Approval::Spell(2), false)?,
            Answer::Reject
        );
        Ok(())
    }
}
