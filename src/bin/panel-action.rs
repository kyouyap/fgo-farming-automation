//! Single-confirmation bridge, no implicit approval or repetition.
use clap::Parser;
#[derive(Parser)]
#[command(about = "周回外の確認画面を照合。既定は読取のみ。未確定時は結果だけを照合")]
struct Cli {
    yaml: std::path::PathBuf,
    #[arg(long, help = "確認済みの操作を1回だけ送信するための照合値")]
    approve_once: Option<String>,
}
fn main() -> anyhow::Result<()> {
    let args = Cli::parse();
    println!(
        "{}",
        fgo::actions::operation::run(&args.yaml, args.approve_once.as_deref())?
    );
    Ok(())
}
