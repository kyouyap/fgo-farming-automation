use anyhow::{Context, Result};
use clap::{ArgGroup, Parser};
use fgo::native_vision::mode_detect::{detect, detect_live};
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "保存PNGまたはミラーリング画面でモードを提案", group(ArgGroup::new("profiles").required(true).multiple(true).args(["quest", "panel"])))]
struct Args {
    #[arg(required_unless_present = "live", conflicts_with = "live")]
    image: Option<PathBuf>,
    #[arg(long, help = "現在のミラーリング画面を2回読み取る。操作・保存なし")]
    live: bool,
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
    #[arg(
        long,
        conflicts_with = "live",
        default_value = ".local",
        help = "保存画像用の登録情報と手本の場所"
    )]
    root: PathBuf,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let suggestion = match args.image {
        Some(image) => {
            let png = fs::read(&image).with_context(|| format!("画像 {}", image.display()))?;
            detect(
                png,
                &args.quest,
                &args.panel,
                &args.root,
                args.support_images,
            )?
        }
        None => detect_live(&args.quest, &args.panel, args.support_images)?,
    };
    println!("{}", serde_json::to_string(&suggestion)?);
    Ok(())
}
