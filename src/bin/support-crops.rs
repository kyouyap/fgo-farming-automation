use anyhow::{Result, bail};
use clap::{CommandFactory, Parser, error::ErrorKind};
use fgo::config::GameServer;
use fgo::native_vision::support;
use std::{io::Read, path::PathBuf};

const MAX_REGISTER_PNG: u64 = 8 * 1024 * 1024;

fn parse_kind(value: &str) -> Result<support::CropKind, String> {
    serde_json::from_value(serde_json::Value::String(value.to_owned())).map_err(|_| {
        "portrait・player・normal_ce・grand_ce1・grand_ce2・grand_ce3 のいずれかを指定してください"
            .to_owned()
    })
}

#[derive(Parser)]
#[command(
    about = "保存PNGまたはミラーリングからサポート画像の候補範囲を取得します。登録を明示したときだけ保存します"
)]
struct Args {
    #[arg(required_unless_present_any = ["live", "register"], conflicts_with_all = ["live", "register"])]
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
    #[arg(
        long,
        help = "ローカル登録名（--import-fga か --register と併用。先頭が - なら --group=<名前> で渡す）"
    )]
    group: Option<String>,
    #[arg(
        long,
        value_parser = parse_kind,
        requires = "group",
        conflicts_with_all = [
            "image", "live", "profile_library", "quest", "tab_yaml", "anchor", "library",
            "include_crops", "import_fga"
        ],
        help = "標準入力のPNG（8 MiBまで）を登録する。種類は portrait・player・normal_ce・grand_ce1〜3"
    )]
    register: Option<support::CropKind>,
    #[arg(
        long,
        value_enum,
        conflicts_with = "quest",
        help = "--library または --register で対象にするサーバー（既定は JP）"
    )]
    server: Option<GameServer>,
}

fn register(kind: support::CropKind, group: &str, server: GameServer) -> Result<()> {
    let mut png = Vec::new();
    std::io::stdin()
        .lock()
        .take(MAX_REGISTER_PNG + 1)
        .read_to_end(&mut png)?;
    if png.len() as u64 > MAX_REGISTER_PNG {
        bail!("登録画像が大きすぎます（8 MiBまで）");
    }
    let registered = support::register_crop(
        support::CropRegistration {
            kind,
            group,
            server,
            png: &png,
        },
        std::path::Path::new(".local"),
    )?;
    println!("{}", serde_json::to_string(&registered)?);
    Ok(())
}

fn main() -> Result<()> {
    let args = Args::parse();
    if args.group.is_some() && args.import_fga.is_none() && args.register.is_none() {
        Args::command()
            .error(
                ErrorKind::MissingRequiredArgument,
                "--group は --import-fga か --register と併用してください",
            )
            .exit();
    }
    if args.server.is_some() && args.library.is_none() && args.register.is_none() {
        Args::command()
            .error(
                ErrorKind::MissingRequiredArgument,
                "--server は --library か --register と併用してください",
            )
            .exit();
    }
    if let Some(kind) = args.register {
        let group = args.group.as_deref().expect("required by clap");
        return register(kind, group, args.server.unwrap_or_default());
    }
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
    let server = args
        .server
        .or(quest.as_ref().map(|q| q.server))
        .unwrap_or_default();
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
