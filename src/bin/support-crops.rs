use anyhow::Result;
use clap::Parser;
use fgo::native_vision::support;
use std::path::PathBuf;

#[derive(Parser)]
#[command(about = "保存PNGからサポート画像の候補範囲を取得します。画像は保存しません")]
struct Args {
    image: PathBuf,
    #[arg(
        long,
        default_value = ".local/upstream/mash/src-tauri/resources/servers/jp/templates/screen_support/button_support_form_confirm.png"
    )]
    anchor: PathBuf,
    #[arg(long, help = "登録済み画像のディレクトリを指定して各行と照合します")]
    library: Option<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let json = match args.library {
        Some(path) => {
            serde_json::to_string(&support::match_library(&args.image, &args.anchor, &path)?)?
        }
        None => serde_json::to_string(&support::candidates(&args.image, &args.anchor)?)?,
    };
    println!("{json}");
    Ok(())
}
