//! Replay independently observed confirmations without connecting to the device.
use anyhow::Result;
use clap::Parser;
use fgo::actions::{Journal, Review, replay};
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "周回外の操作条件と上限を保存した観測値で検証します。実機入力は行いません")]
struct Args {
    yaml: PathBuf,
    #[arg(long, help = "確認前・直前・結果の保存PNGを認識して照合")]
    frames: bool,
    #[arg(long, help = "オフライン照合の記録を SQLite ファイルに保存")]
    journal: Option<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let data = fs::read(&args.yaml)?;
    let _: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&data)?;
    let review: Review = if args.frames {
        let playback: fgo::native_vision::panel::Playback = serde_yaml_ng::from_slice(&data)?;
        let existing = args
            .journal
            .as_ref()
            .filter(|p| p.is_file())
            .map(|p| Journal::open(p, &playback.policy))
            .transpose()?;
        playback.review_with_journal(
            args.yaml.parent().unwrap_or(std::path::Path::new(".")),
            existing.as_ref(),
        )?
    } else {
        serde_yaml_ng::from_slice(&data)?
    };
    let result = match args.journal {
        Some(path) => Journal::open(&path, &review.policy)?.replay(&review)?,
        None => replay(&review)?,
    };
    println!(
        "オフライン照合済み  抽選・受取数 {}  消費 {}  箱切替 {}  到達レベル {:?}  素材 {:?}",
        result.count, result.spent, result.resets, result.level, result.materials
    );
    Ok(())
}
