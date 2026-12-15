//! Read monitor snapshots and control an existing run on explicit request.
use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use fgo::{
    config::{Apple, Fruit},
    recovery::Usage,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use unicode_normalization::UnicodeNormalization;

#[derive(Parser)]
#[command(about = "周回状態を取得します。control 指定時のみ既存の周回を再開・停止します")]
struct Args {
    #[arg(long)]
    root: PathBuf,
    #[command(subcommand)]
    action: Option<Action>,
}

#[derive(clap::Subcommand)]
enum Action {
    Control {
        run_id: String,
        pid: i32,
        mode: String,
    },
}

#[derive(Deserialize)]
struct Profile {
    quest: String,
    apples: Vec<Apple>,
    #[serde(default)]
    support: Support,
}

#[derive(Default, Deserialize)]
struct Support {
    #[serde(default)]
    routes: Vec<Route>,
}

#[derive(Deserialize)]
struct Route {
    label: String,
}

#[derive(Deserialize)]
struct Run {
    id: String,
    path: String,
    wins: u64,
    departure: u64,
    // Only ledgers without this field fall back to the accumulated win count.
    #[serde(default, deserialize_with = "present_victory")]
    last_victory: Option<Option<u64>>,
    #[serde(default)]
    support_refreshes: u32,
    #[serde(default)]
    battle_route: serde_json::Value,
    #[serde(default)]
    active: bool,
    finished: bool,
    usage: Usage,
    #[serde(default)]
    reason: String,
}

fn present_victory<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<Option<u64>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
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
    modes: &'static [&'static str],
    state: &'static str,
    detail: String,
    wins: u64,
    departures: u64,
    refresh: u32,
    victory: String,
    left: [u32; 2],
    limits: [u32; 2],
    events: Vec<String>,
    updated: String,
    quest: String,
}

struct Event {
    stamp: String,
    epoch: i64,
    name: String,
}

fn read_run(db: &Connection, profile: &str) -> Result<Run> {
    let mut statement = db.prepare("SELECT state FROM runs")?;
    let mut rows = statement.query([])?;
    let mut run = None;
    while let Some(row) = rows.next()? {
        let state: String = row.get(0)?;
        let value: serde_json::Value = serde_json::from_str(&state)?;
        let path = value["path"].as_str().context("台帳の設定パスが不正です")?;
        if path.nfc().eq(profile.chars()) {
            ensure!(run.is_none(), "対象の台帳を特定できません");
            run = Some(serde_json::from_value(value)?);
        }
    }
    run.context("対象の台帳を特定できません")
}

fn process_matches(pid: i32, run: &Run) -> Result<bool> {
    if pid <= 1 {
        return Ok(false);
    }
    let mut process = Command::new("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "command="])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(1);
    while process.try_wait()?.is_none() {
        if Instant::now() >= deadline {
            let _ = process.kill();
            process.wait()?;
            bail!("周回プロセスの確認がタイムアウトしました");
        }
        thread::sleep(Duration::from_millis(5));
    }
    let output = process.wait_with_output()?;
    let command = std::str::from_utf8(&output.stdout)?.trim();
    let resume = format!("fgo resume {}", run.id);
    let start = format!("fgo run {}", run.path);
    Ok(command == resume
        || command
            .strip_prefix(&resume)
            .is_some_and(|suffix| suffix.starts_with(' '))
        || command == start
        || command.strip_prefix(&start) == Some(" --repeat-refill"))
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

fn last_action(log: &str, run_id: &str) -> &'static str {
    let prefix = format!("{run_id} / ");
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
        if ["座標タップ ", "Error:", "ランサー冠位研鑽戦Ⅵ /"]
            .iter()
            .any(|prefix| line.starts_with(prefix))
        {
            break;
        }
        if line.starts_with(&prefix) && line.contains(" / Wave ") {
            let name = line.split(" / ").nth(3).unwrap_or_default();
            return match name.split('(').next().unwrap_or_default() {
                "Scroll" => "一覧を下へ",
                "ScrollBack" => "一覧を戻す",
                "Refresh" => "一覧を更新",
                "RefreshConfirm" => "一覧更新を確定",
                "Pick" => "サポートを選択",
                "Start" => "出撃",
                "Bond" => "絆の確認",
                "Exp" => "経験値の確認",
                "Loot" => "報酬の確認",
                "SkipFriend" => "申請をスキップ",
                "Repeat" => "連続出撃",
                "RefillBottom" => "回復一覧",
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
    let detail: String = log
        .trim()
        .lines()
        .next_back()?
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

fn read_snapshot(root: &Path) -> Result<Snapshot> {
    let profile = fs::canonicalize(root)?.join("examples/lancer-vi.yaml");
    let config: Profile = serde_yaml_ng::from_reader(File::open(&profile)?)?;
    let kinds = [Fruit::Bronze, Fruit::Silver];
    let limit = |kind| {
        config
            .apples
            .iter()
            .rfind(|apple| apple.kind == kind)
            .map(|apple| apple.limit)
            .context("りんごの上限を確認できません")
    };
    let limits = [limit(kinds[0])?, limit(kinds[1])?];
    let profile: String = profile
        .to_str()
        .context("設定パスが不正です")?
        .nfc()
        .collect();

    let local = root.join(".local");
    let folder = local.join("verify2");
    let mut db =
        Connection::open_with_flags(local.join("runs.sqlite3"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_millis(500))?;
    let transaction = db.transaction()?;
    let run = read_run(&transaction, &profile)?;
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
    let victory: Option<String> = transaction
        .query_row(
            "SELECT strftime('%m-%d %H:%M',created,'localtime')
         FROM events WHERE id=? AND event='Victory' ORDER BY rowid DESC LIMIT 1",
            [&run.id],
            |row| row.get(0),
        )
        .optional()?;
    transaction.commit()?;

    let mut pid = 0;
    let mut start = None;
    if let Some(mut file) = open_if_present(&folder.join("vi.pid"))? {
        let mut content = String::new();
        file.read_to_string(&mut content)?;
        if !content.trim().is_empty() {
            pid = content.trim().parse()?;
        }
        start = Some(file.metadata()?.modified()?);
    }
    let live = process_matches(pid, &run)?;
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
    let (state, mut detail) = if run.finished {
        ("終了", "この周回は終了しました".into())
    } else if let Some(start) = start.filter(|_| live) {
        let mut action = "";
        let mut updated = start;
        if let Some(mut file) = open_if_present(&folder.join("vi.log"))? {
            let modified = file.metadata()?.modified()?;
            if modified >= start {
                action = last_action(&tail(&mut file, 65_536)?, &run.id);
                if !action.is_empty() {
                    updated = modified;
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
                    .and_then(|index| config.support.routes.get(index));
                match route {
                    Some(route) => format!("{step} · {}  /  {action}", route.label),
                    None => format!("{step}  /  {action}"),
                }
            }
        };
        (state, format!("{detail}  ·  ログ更新{age}秒前"))
    } else {
        let stopped = events
            .first()
            .filter(|event| event.name.starts_with("Stop("));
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
            && let Some(mut file) = open_if_present(&folder.join("vi.log"))?
            && file.metadata()?.modified()? >= start
            && let Some(error) = log_error(&tail(&mut file, 4096)?)
        {
            detail = error;
        }
        ("停止", detail)
    };

    let modes: &[_] = if run.finished
        || run.usage.pending.is_some()
        || run.usage.selection.is_some()
    {
        &[]
    } else if run.active {
        if !live {
            detail = format!(
                "第{}戦の勝敗未確定。{detail}。手動勝利後は報酬画面で「勝利後」を選択。AP回復中は要照合。",
                run.departure
            );
        }
        &["battle", "results"]
    } else if run.departure != 0
        && run.last_victory.unwrap_or(Some(run.wins)) != Some(run.departure)
    {
        if !live {
            detail = "敗北・撤退後は通常のサポート選択から再開してください".into();
        }
        &["support"]
    } else if run.wins != 0 {
        &["support", "repeat", "results", "refill"]
    } else {
        &["support"]
    };

    let updated = db.query_row("SELECT time('now','localtime')", [], |row| row.get(0))?;
    Ok(Snapshot {
        live,
        finished: run.finished,
        run_id: run.id,
        pid,
        modes,
        state,
        detail,
        wins: run.wins,
        departures: run.departure,
        refresh: run.support_refreshes,
        victory: victory.unwrap_or_else(|| "未記録".into()),
        left: std::array::from_fn(|i| {
            limits[i].saturating_sub(run.usage.counts.get(&kinds[i]).copied().unwrap_or_default())
        }),
        limits,
        events: events_for_display(&events, started.as_deref()),
        updated,
        quest: config.quest,
    })
}

#[cfg(unix)]
fn control(root: &Path, id: &str, expected_pid: i32, mode: &str) -> Result<()> {
    use std::{io::Write, os::unix::process::CommandExt};

    fn lock(path: &Path) -> Result<File> {
        let file = File::options().create(true).append(true).open(path)?;
        file.try_lock().context("別の実行が進行中です")?;
        Ok(file)
    }

    let root = root.canonicalize()?;
    let local = root.join(".local");
    let folder = local.join("verify2");
    ensure!(
        local.join("runs.sqlite3").is_file(),
        "周回台帳が見つかりません"
    );
    fs::create_dir_all(&folder)?;
    let _launcher = lock(&folder.join("vi.launch"))?;
    let runner = (mode != "stop")
        .then(|| lock(&local.join("run.lock")))
        .transpose()?;
    let snapshot = read_snapshot(&root)?;
    ensure!(
        snapshot.run_id == id && snapshot.pid == expected_pid,
        "実行プロセスまたは台帳が変わりました。再確認してください"
    );
    if mode == "stop" {
        ensure!(
            expected_pid > 1 && snapshot.live && !snapshot.finished,
            "対象プロセスを確認できません"
        );
        ensure!(
            Command::new("/bin/kill")
                .args(["-INT", &expected_pid.to_string()])
                .status()?
                .success(),
            "停止要求を送信できません"
        );
        return Ok(());
    }
    ensure!(
        !snapshot.live && !snapshot.finished && snapshot.modes.contains(&mode),
        "台帳と再開位置が一致しません。回復・出撃履歴を確認してください"
    );
    let flag = match mode {
        "support" => None,
        "repeat" => Some("--repeat-support"),
        "battle" => Some("--turn-one"),
        "results" => Some("--results"),
        "refill" => Some("--repeat-refill"),
        _ => bail!("再開位置を選択してください"),
    };
    let log = File::options()
        .create(true)
        .append(true)
        .open(folder.join("vi.log"))?;
    let mut pid = tempfile::NamedTempFile::new_in(&folder)?;
    let mut command = Command::new(root.join("target/debug/fgo"));
    command
        .current_dir(&root)
        .arg0("fgo")
        .args(["resume", id])
        .args(flag)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // fgo acquires run.lock itself. Serialize monitor requests until the PID is visible.
    drop(runner);
    let mut child = command.spawn().context("周回プログラムを開始できません")?;
    let publish = || -> Result<()> {
        write!(pid, "{}", child.id())?;
        pid.persist(folder.join("vi.pid"))?;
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
fn control(_: &Path, _: &str, _: i32, _: &str) -> Result<()> {
    bail!("この環境ではモニターから操作できません")
}

fn main() -> Result<()> {
    let args = Args::parse();
    if let Some(Action::Control { run_id, pid, mode }) = args.action {
        return control(&args.root, &run_id, pid, &mode);
    }
    println!("{}", serde_json::to_string(&read_snapshot(&args.root)?)?);
    Ok(())
}
