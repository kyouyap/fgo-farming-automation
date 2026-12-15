use anyhow::Result;
use clap::Parser;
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
}

fn main() -> Result<()> {
    let args = Args::parse();
    let rows = fgo::native_vision::support::candidates(&args.image, &args.anchor)?;
    println!("{}", serde_json::to_string(&rows)?);
    Ok(())
}
