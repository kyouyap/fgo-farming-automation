use anyhow::Result;
use clap::Parser;
use fgo::native_vision::support;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    about = "保存PNGからサポート画像の候補範囲を取得します。クラス登録を明示したときだけ保存します"
)]
struct Args {
    image: PathBuf,
    #[arg(
        long,
        conflicts_with = "tab_yaml",
        help = "周回YAMLの mirror_canvas を使用します"
    )]
    quest: Option<PathBuf>,
    #[arg(long,requires="tab_state",conflicts_with_all=["anchor","library"],help="指定したYAMLのクラスアイコンだけを手本に登録します")]
    tab_yaml: Option<PathBuf>,
    #[arg(long,requires="tab_yaml",value_parser=["on","off"])]
    tab_state: Option<String>,
    #[arg(
        long,
        default_value = ".local/upstream/mash/src-tauri/resources/servers/jp/templates/screen_support/button_support_form_confirm.png"
    )]
    anchor: PathBuf,
    #[arg(long, help = "登録済み画像のディレクトリを指定して各行と照合します")]
    library: Option<PathBuf>,
    #[arg(
        long,
        requires = "library",
        help = "正規化が必要な候補に登録用PNGを含めます"
    )]
    include_crops: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    if let (Some(yaml), Some(state)) = (args.tab_yaml, args.tab_state) {
        let path = support::save_tab(&args.image, &yaml, state == "on")?;
        println!("{}", path.display());
        return Ok(());
    }
    let canvas = if let Some(path) = args.quest {
        fgo::config::parse(&std::fs::read_to_string(path)?)?.mirror_canvas
    } else {
        None
    };
    let json = match args.library {
        Some(path) => serde_json::to_string(&support::match_library(
            &args.image,
            &args.anchor,
            &path,
            args.include_crops,
            canvas,
        )?)?,
        None => serde_json::to_string(&support::candidates_in(&args.image, &args.anchor, canvas)?)?,
    };
    println!("{json}");
    Ok(())
}
