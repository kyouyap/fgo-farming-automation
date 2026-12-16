use super::{Policy, Review, Screen, Usage, enhancement::EnhancementResult};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior::Immediate, params};
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum Reservation {
    /// A new debit is durable. The caller may send the confirmation once.
    Reserved,
    /// The confirmation may have been sent already. Check its result before continuing.
    Pending,
    AlreadyConfirmed,
}

pub struct Journal {
    db: Connection,
    pub(super) policy: Policy,
}

impl Journal {
    pub fn open(path: &Path, policy: &Policy) -> Result<Self> {
        Self::initialize(Connection::open(path)?, policy, None)
    }

    pub(super) fn memory(policy: &Policy) -> Result<Self> {
        Self::initialize(Connection::open_in_memory()?, policy, None)
    }

    /// Called under the workspace device lock. Another job must not
    /// sidestep an interrupted transaction by changing the YAML job name.
    pub(super) fn require_settled_siblings(path: &Path) -> Result<()> {
        for item in std::fs::read_dir(
            path.parent()
                .ok_or_else(|| anyhow::anyhow!("台帳の保存先不明"))?,
        )? {
            let sibling = item?.path();
            if sibling == path || sibling.extension().is_none_or(|v| v != "sqlite3") {
                continue;
            }
            let db =
                Connection::open_with_flags(&sibling, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let pending: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM action_receipts WHERE confirmed=0)",
                [],
                |r| r.get(0),
            )?;
            ensure!(
                !pending,
                "別の操作の結果が未確認です。先に {} を照合してください",
                sibling.file_stem().unwrap_or_default().to_string_lossy()
            );
        }
        Ok(())
    }
    pub(super) fn live(path: &Path, policy: &Policy, profile: &str) -> Result<Self> {
        Self::initialize(Connection::open(path)?, policy, Some(profile))
    }
    /// Open an existing live ledger only to close a record by hand. Reference
    /// images may have changed since, because no screen is read here.
    pub(super) fn for_manual_close(path: &Path, policy: &Policy) -> Result<Self> {
        let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|error| anyhow::anyhow!("このジョブの台帳を開けません {error}"))?;
        db.pragma_update(None, "synchronous", "FULL")?;
        let definition: String =
            db.query_row("SELECT definition FROM action_policy", [], |row| row.get(0))?;
        ensure!(
            serde_json::from_str::<Policy>(&definition)? == *policy,
            "操作の設定が記録と一致しません"
        );
        Ok(Self {
            db,
            policy: policy.clone(),
        })
    }

    /// The operator checked the game and no result screen is left to read.
    /// The reserved debit stays spent, whether or not the action took effect.
    pub(super) fn close_by_hand(&mut self, receipt: &str) -> Result<Usage> {
        let tx = self.db.transaction_with_behavior(Immediate)?;
        let rows = tx.execute(
            "UPDATE action_receipts SET confirmed = 1 WHERE receipt = ? AND confirmed = 0",
            [receipt],
        )?;
        ensure!(rows == 1, "未確定の記録が変わりました。再確認してください");
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS action_manual_closes (
                receipt TEXT PRIMARY KEY NOT NULL REFERENCES action_receipts(receipt),
                created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );",
        )?;
        tx.execute(
            "INSERT INTO action_manual_closes(receipt) VALUES(?)",
            [receipt],
        )?;
        let usage = read_usage(&tx)?;
        tx.commit()?;
        Ok(usage)
    }

    pub(super) fn sequence(&self) -> Result<i64> {
        Ok(self
            .db
            .query_row("SELECT count(*) FROM action_receipts", [], |row| row.get(0))?)
    }
    pub(super) fn attempt_count(&self) -> Result<i64> {
        Ok(self
            .db
            .query_row("SELECT count(*) FROM action_attempts", [], |row| row.get(0))?)
    }
    pub(super) fn consume_approval(&self, receipt: &str) -> Result<()> {
        self.db
            .execute("INSERT INTO action_attempts(receipt) VALUES(?)", [receipt])?;
        Ok(())
    }

    fn initialize(mut db: Connection, policy: &Policy, profile: Option<&str>) -> Result<Self> {
        db.pragma_update(None, "synchronous", "FULL")?;
        let tx = db.transaction_with_behavior(Immediate)?;
        // A structured offline observation must never settle a live reservation.
        let bound: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='live_profile')",
            [],
            |r| r.get(0),
        )?;
        match (bound, profile) {
            (true, Some(id)) => ensure!(
                tx.query_row("SELECT digest FROM live_profile", [], |r| r
                    .get::<_, String>(0))?
                    == id,
                "登録画像または設定が変更されています"
            ),
            (false, Some(id)) => {
                ensure!(
                    tx.query_row("SELECT count(*) FROM sqlite_master", [], |r| r
                        .get::<_, u32>(0))?
                        == 0,
                    "別の台帳を流用できません"
                );
                tx.execute("CREATE TABLE live_profile(digest TEXT NOT NULL)", [])?;
                tx.execute("INSERT INTO live_profile VALUES(?)", [id])?;
            }
            (true, None) => anyhow::bail!("実機の台帳は照合用に使用できません"),
            (false, None) => {}
        }
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS action_policy (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                definition TEXT NOT NULL,
                usage TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS action_receipts (
                receipt TEXT PRIMARY KEY,
                screen TEXT NOT NULL,
                confirmed INTEGER NOT NULL DEFAULT 0 CHECK (confirmed IN (0, 1))
            );
            CREATE TABLE IF NOT EXISTS action_attempts (
                receipt TEXT PRIMARY KEY NOT NULL
            );
            CREATE TABLE IF NOT EXISTS action_relocations (
                receipt TEXT PRIMARY KEY NOT NULL REFERENCES action_receipts(receipt),
                geometry TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS action_dispatch (
                receipt TEXT PRIMARY KEY NOT NULL REFERENCES action_receipts(receipt),
                geometry TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS action_proofs (
                digest BLOB PRIMARY KEY NOT NULL,
                receipt TEXT UNIQUE NOT NULL REFERENCES action_receipts(receipt)
            );
            CREATE TABLE IF NOT EXISTS action_enhancement_results (
                receipt TEXT PRIMARY KEY NOT NULL REFERENCES action_receipts(receipt),
                result TEXT NOT NULL
            );
            CREATE UNIQUE INDEX IF NOT EXISTS action_pending
                ON action_receipts(confirmed) WHERE confirmed = 0;",
        )?;
        tx.execute(
            "INSERT INTO action_policy(id, definition, usage) VALUES(1, ?, ?)
             ON CONFLICT(id) DO NOTHING",
            params![
                serde_json::to_string(policy)?,
                serde_json::to_string(&Usage::default())?
            ],
        )?;
        let definition: String =
            tx.query_row("SELECT definition FROM action_policy", [], |row| row.get(0))?;
        ensure!(
            serde_json::from_str::<Policy>(&definition)? == *policy,
            "操作の設定が記録と一致しません"
        );
        tx.commit()?;
        Ok(Self {
            db,
            policy: policy.clone(),
        })
    }

    /// Reserve under a stable receipt before dispatching input.
    pub fn reserve(
        &mut self,
        receipt: &str,
        before: &Screen,
        recheck: &Screen,
    ) -> Result<Reservation> {
        self.reserve_checked(receipt, before, recheck, None, None)
    }

    pub(super) fn reserve_checked(
        &mut self,
        receipt: &str,
        before: &Screen,
        recheck: &Screen,
        proof: Option<&[u8; 32]>,
        direct: Option<&crate::mirror::Geometry>,
    ) -> Result<Reservation> {
        ensure!(
            !receipt.trim().is_empty() && before == recheck,
            "記録ID欠落または再確認不一致"
        );
        let tx = self.db.transaction_with_behavior(Immediate)?;
        let previous: Option<(String, bool)> = tx
            .query_row(
                "SELECT screen, confirmed FROM action_receipts WHERE receipt = ?",
                [receipt],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((previous_screen, confirmed)) = previous {
            ensure!(
                serde_json::from_str::<Screen>(&previous_screen)? == *before,
                "記録IDの競合"
            );
            bind_proof(&tx, receipt, proof)?;
            tx.commit()?;
            return Ok(if confirmed {
                Reservation::AlreadyConfirmed
            } else {
                Reservation::Pending
            });
        }

        let pending: Option<String> = tx
            .query_row(
                "SELECT receipt FROM action_receipts WHERE confirmed = 0",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = pending {
            anyhow::bail!("結果未確認の記録があります: {id}");
        }

        let mut usage = read_usage(&tx)?;
        self.policy.review(before, &mut usage)?;
        tx.execute(
            "INSERT INTO action_receipts(receipt, screen) VALUES(?, ?)",
            params![receipt, serde_json::to_string(before)?],
        )?;
        if let Some(mapping) = direct {
            tx.execute(
                "INSERT INTO action_dispatch(receipt,geometry) VALUES(?,?)",
                params![receipt, serde_json::to_string(mapping)?],
            )?;
        }
        bind_proof(&tx, receipt, proof)?;
        tx.execute(
            "UPDATE action_policy SET usage = ? WHERE id = 1",
            [serde_json::to_string(&usage)?],
        )?;
        tx.commit()?;
        Ok(Reservation::Reserved)
    }

    pub(super) fn dispatched_to(&self, receipt: &str) -> Result<crate::mirror::Geometry> {
        let saved: Option<String> = self
            .db
            .query_row(
                "SELECT geometry FROM action_dispatch WHERE receipt=?",
                [receipt],
                |row| row.get(0),
            )
            .optional()?;
        let raw =
            saved.ok_or_else(|| anyhow::anyhow!("決定操作の送信記録なし。自動確定できません"))?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// Record independent evidence that the action succeeded.
    pub fn confirm(&mut self, receipt: &str) -> Result<Usage> {
        self.confirm_result(receipt, None, None, None)
    }
    pub(super) fn confirm_result(
        &mut self,
        receipt: &str,
        proof: Option<&[u8; 32]>,
        relocated: Option<&crate::mirror::Geometry>,
        enhancement: Option<&EnhancementResult>,
    ) -> Result<Usage> {
        let tx = self.db.transaction_with_behavior(Immediate)?;
        bind_proof(&tx, receipt, proof)?;
        let mut usage = read_usage(&tx)?;
        if let Some(result) = enhancement {
            ensure!(proof.is_some(), "強化結果の画像がありません");
            let (before, confirmed): (String, bool) = tx.query_row(
                "SELECT screen, confirmed FROM action_receipts WHERE receipt = ?",
                [receipt],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            if confirmed {
                ensure!(
                    enhancement_result(&tx, receipt)?.as_ref() == Some(result),
                    "確定済みの強化結果と一致しません"
                );
            } else {
                result.apply(&serde_json::from_str(&before)?, &mut usage)?;
                tx.execute(
                    "INSERT INTO action_enhancement_results VALUES (?, ?)",
                    params![receipt, serde_json::to_string(result)?],
                )?;
                tx.execute(
                    "UPDATE action_policy SET usage = ? WHERE id = 1",
                    [serde_json::to_string(&usage)?],
                )?;
            }
        }
        if let Some(geometry) = relocated {
            tx.execute(
                "INSERT INTO action_relocations(receipt, geometry) VALUES(?,?)",
                params![receipt, serde_json::to_string(geometry)?],
            )?;
        }
        let rows = tx.execute(
            "UPDATE action_receipts SET confirmed = 1 WHERE receipt = ?",
            [receipt],
        )?;
        ensure!(rows == 1, "予約の記録がありません");
        tx.commit()?;
        Ok(usage)
    }

    pub fn pending(&self) -> Result<Option<(String, Screen)>> {
        let pending: Option<(String, String)> = self
            .db
            .query_row(
                "SELECT receipt, screen FROM action_receipts WHERE confirmed = 0",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        pending
            .map(|(receipt, screen)| Ok((receipt, serde_json::from_str(&screen)?)))
            .transpose()
    }

    /// Usage includes the debit for a pending receipt.
    pub fn usage(&self) -> Result<Usage> {
        read_usage(&self.db)
    }

    // Recognition of a repeated receipt must use the budget from just before
    // that receipt, even when the journal already contains its reservation.
    pub(crate) fn playback_usage(
        &self,
        policy: &Policy,
        wanted: &std::collections::BTreeSet<&str>,
    ) -> Result<(Usage, std::collections::BTreeMap<String, Usage>)> {
        ensure!(&self.policy == policy, "操作の設定が記録と一致しません");
        let mut prior = std::collections::BTreeMap::new();
        let mut usage = Usage::default();
        let mut stmt = self.db.prepare(
            "SELECT receipt, screen, result FROM action_receipts
                 LEFT JOIN action_enhancement_results USING(receipt)
                 ORDER BY action_receipts.rowid",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let receipt: String = row.get(0)?;
            if wanted.contains(receipt.as_str()) {
                prior.insert(receipt, usage.clone());
            }
            let screen: String = row.get(1)?;
            let screen = serde_json::from_str(&screen)?;
            policy.review_recorded(&screen, &mut usage)?;
            if let Some(outcome) = row.get::<_, Option<String>>(2)? {
                serde_json::from_str::<EnhancementResult>(&outcome)?.apply(&screen, &mut usage)?;
            }
        }
        ensure!(usage == self.usage()?, "照合用台帳の消費合計が一致しません");
        Ok((usage, prior))
    }

    pub(crate) fn review_playback(
        &self,
        receipt: &str,
        screen: &Screen,
        usage: &mut Usage,
    ) -> Result<()> {
        if matches!(
            screen,
            Screen::Reset {
                next_draw: None,
                ..
            }
        ) {
            let reserved: Option<String> = self
                .db
                .query_row(
                    "SELECT screen FROM action_receipts WHERE receipt = ?",
                    [receipt],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(reserved) = reserved {
                ensure!(
                    serde_json::from_str::<Screen>(&reserved)? == *screen,
                    "記録IDの競合"
                );
                return self.policy.review_recorded(screen, usage);
            }
        }
        self.policy.review(screen, usage)
    }

    pub(crate) fn has_bound_proof(&self, receipt: &str, digest: &[u8; 32]) -> Result<bool> {
        proof_is_bound(&self.db, receipt, digest)
    }

    pub fn replay(&mut self, review: &Review) -> Result<Usage> {
        ensure!(
            self.policy == review.policy,
            "操作の設定が記録と一致しません"
        );
        ensure!(!review.observations.is_empty(), "観測なし");
        for pair in &review.observations {
            match self.reserve_checked(
                &pair.receipt,
                &pair.before,
                &pair.recheck,
                pair.proof.as_ref(),
                None,
            )? {
                Reservation::AlreadyConfirmed => ensure!(
                    pair.confirmed
                        && enhancement_result(&self.db, &pair.receipt)? == pair.enhancement,
                    "記録IDの競合"
                ),
                Reservation::Reserved | Reservation::Pending => {
                    ensure!(pair.confirmed, "結果未確認。再送を保留");
                    self.confirm_result(
                        &pair.receipt,
                        pair.proof.as_ref(),
                        None,
                        pair.enhancement.as_ref(),
                    )?;
                }
            }
        }
        ensure!(self.pending()?.is_none(), "結果未確認。再送を保留");
        self.usage()
    }
}

// The receipt and digest must map one-to-one. Repeat playback is fine,
// but changing the receipt cannot debit the same result frame twice.
fn bind_proof(
    tx: &rusqlite::Transaction<'_>,
    receipt: &str,
    proof: Option<&[u8; 32]>,
) -> Result<()> {
    if let Some(digest) = proof {
        tx.execute(
            "INSERT INTO action_proofs(digest,receipt) VALUES (?,?) ON CONFLICT DO NOTHING",
            params![digest.as_slice(), receipt],
        )?;
        ensure!(
            proof_is_bound(tx, receipt, digest)?,
            "結果画像と記録IDが競合しています"
        );
    }
    Ok(())
}

fn proof_is_bound(db: &Connection, receipt: &str, digest: &[u8; 32]) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM action_proofs WHERE digest=? AND receipt=?)",
        params![digest.as_slice(), receipt],
        |row| row.get(0),
    )?)
}

fn enhancement_result(db: &Connection, receipt: &str) -> Result<Option<EnhancementResult>> {
    let saved: Option<String> = db
        .query_row(
            "SELECT result FROM action_enhancement_results WHERE receipt=?",
            [receipt],
            |row| row.get(0),
        )
        .optional()?;
    saved.map(|raw| Ok(serde_json::from_str(&raw)?)).transpose()
}

fn read_usage(db: &Connection) -> Result<Usage> {
    let usage: String = db.query_row("SELECT usage FROM action_policy", [], |row| row.get(0))?;
    Ok(serde_json::from_str(&usage)?)
}
