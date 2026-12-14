//! All input paths converge here. Read-only inspection never calls send.
use crate::{
    Decision, Intent,
    catalog::{self, Catalog},
    config::{self, Quest},
    journal::{Event, Journal, Run},
    mirror::{CheckedIntent, Mirror, guard},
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
    /// Validate YAML, registered assets and pinned dependencies without opening a device
    Check { yaml: PathBuf },
    /// Read one frame, or classify a saved PNG offline
    Inspect {
        yaml: PathBuf,
        #[arg(long)]
        image: Option<PathBuf>,
    },
    /// Start at the support selection screen
    Run { yaml: PathBuf },
    /// Resume a stopped run with the same settings and remaining limits
    Resume {
        id: String,
        #[arg(long)]
        close: bool,
    },
}

pub trait Device {
    fn observe(&mut self) -> Result<Observation>;
    fn send(&mut self, input: CheckedIntent) -> Result<()>;
}
struct Live {
    path: PathBuf,
    root: PathBuf,
    digest: String,
    mirror: Mirror,
    vision: Vision,
    catalog: Catalog,
    cancel: Arc<AtomicBool>,
}
impl Device for Live {
    fn observe(&mut self) -> Result<Observation> {
        let frame = self.mirror.capture()?;
        self.vision.observe(&frame, &self.catalog)
    }
    fn send(&mut self, input: CheckedIntent) -> Result<()> {
        unchanged(&self.path, &self.root, &self.digest)?;
        self.mirror
            .send(input, &mut self.vision, &self.catalog, &self.cancel)
    }
}
fn report(o: &Observation, q: &Quest, ce: Option<u32>) {
    println!("画面 {} / Wave {:?} / AP {:?}", o.screen, o.wave, o.ap);
    for (i, r) in o.rows.iter().enumerate() {
        println!(
            "候補 {} {:?} Lv.{:?} {:?} 礼装 {:?} 凸 {:?} フレンド {:?} → {}",
            i + 1,
            r.name,
            r.level,
            r.skills,
            r.ce,
            r.mlb,
            r.friend,
            support::reason(r, q, ce).unwrap_or("一致")
        );
    }
}
pub fn inspect(d: &mut impl Device, q: &Quest, ce: Option<u32>) -> Result<()> {
    let o = d.observe()?;
    report(&o, q, ce);
    Ok(())
}
pub fn safe_resume(j: &mut Journal, id: &str, digest: &str, o: &Observation) -> Result<Run> {
    ensure!(o.screen == "support", "サポート選択画面で再開してください");
    j.resume(id, digest)
}
pub fn drive(
    d: &mut impl Device,
    r: &mut Runner,
    j: &mut Journal,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut last = Instant::now();
    loop {
        ensure!(!cancel.load(Ordering::SeqCst), "手動停止");
        let before = d.observe()?;
        let action = match r.step(&before, last.elapsed(), j)? {
            Decision::Stop(why) => bail!("{why}"),
            Decision::Done => {
                println!("完了 {}周 / 使用 {:?}", r.run.wins, r.run.usage.counts);
                return Ok(());
            }
            Decision::Wait => {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            Decision::Act(intent) => intent,
        };
        let now = d.observe()?;
        let checked = guard(&before, &now, action.clone())?;
        ensure!(!cancel.load(Ordering::SeqCst), "手動停止");
        match action {
            Intent::Apple(f) => r.record(
                j,
                Event::Select(f, now.ap, *now.stock.get(&f).context("在庫不明")?),
            )?,
            Intent::Confirm(f) => r.record(j, Event::Reserve(f))?,
            _ => {}
        }
        println!(
            "{} / {}周 / Wave {:?} / {:?} / 使用・予約 {:?}",
            r.run.id, r.run.wins, now.wave, action, r.run.usage.counts
        );
        ensure!(!cancel.load(Ordering::SeqCst), "手動停止");
        d.send(checked)?;
        last = Instant::now();
        std::thread::sleep(Duration::from_millis(450));
    }
}
fn load(path: &Path, root: &Path) -> Result<(Quest, Catalog, String)> {
    let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    let q = config::parse(&text)?;
    let cat = catalog::resolve(&q, root)?;
    let mut hash = Sha256::new();
    hash.update(text);
    hash.update(&cat.digest);
    Ok((q, cat, format!("{:x}", hash.finalize())))
}
fn unchanged(path: &Path, root: &Path, expected: &str) -> Result<()> {
    ensure!(
        load(path, root)?.2 == expected,
        "設定・手本が変更されています"
    );
    Ok(())
}
fn reconcile(j: &mut Journal, run: &Run) -> Result<()> {
    let mut line = String::new();
    if let Some(f) = run.usage.pending {
        println!("{f:?} の現在の在庫数を確認し入力してください。空欄で中止");
        std::io::stdin().read_line(&mut line)?;
        j.apply(&run.id, Event::Reconcile(line.trim().parse()?))?;
    }
    if run.active {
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
pub fn execute(cmd: Command, root: &Path) -> Result<ExitCode> {
    let mut journal = if matches!(cmd, Command::Resume { .. } | Command::Run { .. }) {
        Some(Journal::open(root)?)
    } else {
        None
    };
    let path = match &cmd {
        Command::Check { yaml } | Command::Inspect { yaml, .. } | Command::Run { yaml } => {
            yaml.clone()
        }
        Command::Resume { id, close } => {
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
    let (q, cat, digest) = load(&path, root)?;
    println!("{}", cat.summary(&q));
    let offline = matches!(cmd, Command::Inspect { image: Some(_), .. });
    if !matches!(cmd, Command::Inspect { .. }) {
        cat.preflight(&q)?;
    }
    if !offline {
        ensure!(
            std::process::Command::new(".venv/bin/python")
                .args(["scripts/prepare.py", "--offline"])
                .status()?
                .success(),
            "依存関係を確認してください"
        );
    }
    let ce = cat.ce;
    if matches!(cmd, Command::Check { .. }) {
        return Ok(ExitCode::SUCCESS);
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst))?;
    let mut vision = Vision::with_cancel(cancel.clone())?;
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
    };
    let Some(mut j) = journal else {
        inspect(&mut live, &q, ce)?;
        return Ok(ExitCode::SUCCESS);
    };
    let first = live.observe()?;
    ensure!(
        first.screen == "support",
        "同じクエストのサポート選択画面を開いてください"
    );
    let run = if let Command::Resume { id, .. } = cmd {
        let previous = j.get(&id)?;
        ensure!(previous.digest == digest, "設定・手本が変更されています");
        reconcile(&mut j, &previous)?;
        unchanged(&path, root, &digest)?;
        safe_resume(&mut j, &id, &digest, &live.observe()?)?
    } else {
        j.start(&path.canonicalize()?, &digest)?
    };
    println!(
        "実行ID {} / 完了 {}周 / 使用 {:?}",
        run.id, run.wins, run.usage.counts
    );
    let mut runner = Runner::new(q, run, ce);
    if let Err(e) = drive(&mut live, &mut runner, &mut j, &cancel) {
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
        let (_, _, digest) = load(&yaml, root).unwrap();
        fs::write(&party, "after").unwrap();
        assert!(unchanged(&yaml, root, &digest).is_err());
        fs::write(&party, "before").unwrap();
        fs::write(&yaml, text.replace("runs: 1", "runs: 2")).unwrap();
        assert!(unchanged(&yaml, root, &digest).is_err());
    }
}
