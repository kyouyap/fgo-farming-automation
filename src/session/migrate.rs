//! Attach the original budget to an existing run without replaying journal events.
use super::{load_yaml, print_ap_budget, unchanged};
use crate::journal::{Run, RunProfile, lock_device};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use std::{fs, path::Path};

pub(super) fn profile(root: &Path, id: &str, apply: bool) -> Result<()> {
    let path = root.join("runs.sqlite3");
    ensure!(path.is_file(), "台帳が見つかりません");
    let _lock = lock_device(root)?;
    let mut db = Connection::open_with_flags(
        path,
        if apply {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        },
    )?;
    if apply {
        db.execute_batch("PRAGMA synchronous=FULL;")?;
    }
    let tx = db.transaction_with_behavior(if apply {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    })?;
    let (text, finished): (String, bool) =
        tx.query_row("SELECT state,finished FROM runs WHERE id=?", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let run: Run = serde_json::from_str(&text)?;
    ensure!(
        run.id == id && run.finished == finished && run.wins <= run.departure,
        "実行記録が不整合です"
    );
    let yaml = fs::read_to_string(&run.path)?;
    let (quest, _, digest) = load_yaml(&yaml, root, false)?;
    ensure!(digest == run.digest, "実行時の設定・手本と一致しません");
    let mut raw: serde_json::Value = serde_json::from_str(&text)?;
    let profile = serde_json::to_value(RunProfile::new(&quest, &yaml))?;
    let status = if run.profile.is_some() {
        ensure!(raw["profile"] == profile, "登録済みの実行設定が異なります");
        "登録済み"
    } else if !apply {
        "照合済み。変更なし"
    } else {
        raw["profile"] = profile;
        unchanged(&run.path, root, &digest)?;
        let state = serde_json::to_string(&raw)?;
        ensure!(
            tx.execute(
                "UPDATE runs SET state=? WHERE id=? AND state=?",
                params![state, id, text]
            )? == 1,
            "移行中に実行記録が変更されました"
        );
        tx.execute(
            "INSERT INTO events(id,departure,event) VALUES(?,?,'AttachProfile')",
            params![id, i64::try_from(run.departure)?],
        )?;
        let saved: String =
            tx.query_row("SELECT state FROM runs WHERE id=?", [id], |row| row.get(0))?;
        ensure!(saved == state, "移行後の実行記録が一致しません");
        "実行時の設定を登録しました"
    };
    tx.commit()?;
    println!(
        "{status} / 出撃 {} / 勝利 {} / 未確定の回復 {:?}",
        run.departure, run.wins, run.usage.pending
    );
    print_ap_budget(&quest, &run);
    Ok(())
}
