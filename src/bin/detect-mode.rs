use anyhow::{Context, Result};
use clap::{ArgGroup, Parser};
use fgo::native_vision::mode_detect::detect;
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "保存PNGと登録済み設定を照合してモードを提案", group(ArgGroup::new("profiles").required(true).multiple(true).args(["quest", "panel"])))]
struct Args {
    image: PathBuf,
    #[arg(long, help = "周回設定のYAML。複数指定可")]
    quest: Vec<PathBuf>,
    #[arg(long, help = "周回外の設定のYAML。複数指定可")]
    panel: Vec<PathBuf>,
    #[arg(
        long,
        requires = "quest",
        help = "照合済みのサポート一覧では画像切り出しを提案"
    )]
    support_images: bool,
    #[arg(long, default_value = ".local", help = "周回の登録情報と手本の場所")]
    root: PathBuf,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let png = fs::read(&args.image).with_context(|| format!("画像 {}", args.image.display()))?;
    let suggestion = detect(
        png,
        &args.quest,
        &args.panel,
        &args.root,
        args.support_images,
    )?;
    println!("{}", serde_json::to_string(&suggestion)?);
    Ok(())
}
