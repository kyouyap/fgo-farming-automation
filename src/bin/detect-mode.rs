use anyhow::{Context, Result};
use clap::{ArgGroup, Parser};
use fgo::native_vision::mode_detect::{detect, detect_live};
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "保存PNGまたはミラーリング画面でモードを提案", group(ArgGroup::new("profiles").required(true).multiple(true).args(["quest", "panel"])))]
struct Args {
    #[arg(required_unless_present_any = ["live","live_regions"], conflicts_with = "live")]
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
    #[arg(long, requires="panel",conflicts_with_all=["live","quest","support_images","root"],help="保存PNGと周回外YAML1件から領域ごとの照合状態を表示")]
    debug_regions: bool,
    #[arg(long,requires="panel",conflicts_with_all=["live","image","quest","support_images","root","debug_regions"],help="ミラーリングの照合範囲を2回確認。画像の保存・転送や操作なし")]
    live_regions: bool,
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
    if args.live_regions {
        anyhow::ensure!(args.panel.len() == 1, "周回外の設定を1件指定してください");
        let diagram = fgo::native_vision::panel::live_regions(&args.panel[0])?;
        println!("{diagram}");
        return Ok(());
    }
    if args.debug_regions {
        anyhow::ensure!(args.panel.len() == 1, "周回外の設定を1件指定してください");
        let image = args.image.context("保存PNGが必要です")?;
        let result = fgo::native_vision::panel::debug_regions(&fs::read(image)?, &args.panel[0])?;
        println!("{result}");
        return Ok(());
    }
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
