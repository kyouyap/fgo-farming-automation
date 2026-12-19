use anyhow::Result;
use clap::Parser;
use fgo::native_vision::support;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    about = "保存PNGまたはミラーリングからサポート画像の候補範囲を取得します。登録を明示したときだけ保存します"
)]
struct Args {
    #[arg(required_unless_present = "live", conflicts_with = "live")]
    image: Option<PathBuf>,
    #[arg(long, requires_all=["profile_library","quest"],help="ミラーリングで一致した2回の切り抜きだけを返す。操作・保存なし")]
    live: bool,
    #[arg(long,conflicts_with_all=["tab_yaml","anchor","library","include_crops"],help="選択サーバーの登録画像でGUI用の候補を返します")]
    profile_library: bool,
    #[arg(
        long,
        conflicts_with = "tab_yaml",
        help = "周回YAMLの mirror_canvas とサポート画像の類似度を使用します"
    )]
    quest: Option<PathBuf>,
    #[arg(long,requires="tab_state",conflicts_with_all=["anchor","library"],help="指定したYAMLのクラスアイコンだけを手本に登録します")]
    tab_yaml: Option<PathBuf>,
    #[arg(long,requires="tab_yaml",value_parser=["on","off"])]
    tab_state: Option<String>,
    #[arg(long)]
    anchor: Option<PathBuf>,
    #[arg(long, help = "登録済み画像のディレクトリを指定して各行と照合します")]
    library: Option<PathBuf>,
    #[arg(
        long,
        requires = "library",
        help = "正規化が必要な候補に登録用PNGを含めます"
    )]
    include_crops: bool,
    #[arg(
        long,
        requires_all = ["kind", "row", "group"],
        conflicts_with_all = ["profile_library", "library", "tab_yaml"],
        help = "FGAの元画像を保存スクリーンショットと照合して登録します"
    )]
    import_fga: Option<PathBuf>,
    #[arg(long, value_enum, requires = "import_fga")]
    kind: Option<support::FgaKind>,
    #[arg(
        long,
        requires = "import_fga",
        help = "画面上から数えた完全な行の番号（1始まり）"
    )]
    row: Option<usize>,
    #[arg(long, requires = "import_fga", help = "ローカル登録名")]
    group: Option<String>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    if args.live {
        let quest = args.quest.as_deref().expect("required by clap");
        let (server, rows) = fgo::native_vision::mode_detect::live_support_preview(quest)?;
        println!("{}", serde_json::json!({"server":server,"rows":rows}));
        return Ok(());
    }
    let image = args.image.expect("required by clap");
    if let (Some(yaml), Some(state)) = (args.tab_yaml, args.tab_state) {
        let path = support::save_tab(&image, &yaml, state == "on")?;
        println!("{}", path.display());
        return Ok(());
    }
    let quest = args
        .quest
        .map(|p| fgo::config::parse(&std::fs::read_to_string(p)?))
        .transpose()?;
    let canvas = quest.as_ref().and_then(|q| q.mirror_canvas);
    let server = quest.as_ref().map(|q| q.server).unwrap_or_default();
    let similarity = quest.as_ref().map(|q| q.similarity).unwrap_or_default();
    if args.profile_library {
        use sha2::{Digest, Sha256};
        let png = std::fs::read(&image)?;
        let rows = support::preview_library(&png, std::path::Path::new(".local"), quest.as_ref())?;
        let sha256 = format!("{:x}", Sha256::digest(&png));
        println!(
            "{}",
            serde_json::json!({"server":server,"rows":rows,"sha256":sha256})
        );
        return Ok(());
    }
    let anchor = args.anchor.unwrap_or_else(|| server.support_anchor());
    if let (Some(fga_crop), Some(kind), Some(row), Some(group)) =
        (args.import_fga, args.kind, args.row, args.group)
    {
        let path = support::import_fga(
            support::FgaImport {
                source: &image,
                fga_crop: &fga_crop,
                kind,
                row,
                group: &group,
                anchor: &anchor,
                server,
                canvas,
            },
            std::path::Path::new(".local"),
        )?;
        println!("{}", path.display());
        return Ok(());
    }
    let json = match args.library {
        Some(path) => serde_json::to_string(&support::match_library(
            &image,
            &anchor,
            &path,
            server,
            args.include_crops,
            canvas,
            similarity,
        )?)?,
        None => serde_json::to_string(&support::candidates_in(&image, &anchor, canvas)?)?,
    };
    println!("{json}");
    Ok(())
}
