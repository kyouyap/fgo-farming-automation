//! Single-confirmation bridge, no implicit approval or repetition.
use clap::Parser;
#[derive(Parser)]
#[command(about = "周回外の確認画面を照合。既定は読取のみ。未確定時は結果だけを照合")]
struct Cli {
    yaml: std::path::PathBuf,
    #[arg(long, help = "確認済みの操作を1回だけ送信するための照合値")]
    approve_once: Option<String>,
    #[arg(long, conflicts_with="approve_once", value_parser=clap::value_parser!(u8).range(2..=100), help="確認操作の上限。指定だけでは読み取りのみ")]
    batch_limit: Option<u8>,
    #[arg(
        long,
        requires = "batch_limit",
        help = "回数と設定を確認した連続処理専用の照合値"
    )]
    approve_batch: Option<String>,
    #[arg(long, conflicts_with_all=["approve_once","approve_batch","batch_limit"],help="未確定なら結果画面を照合、確定済みなら台帳の累計を表示")]
    check_result: bool,
}
fn main() -> anyhow::Result<()> {
    let args = Cli::parse();
    println!(
        "{}",
        fgo::actions::operation::run(
            &args.yaml,
            args.approve_once.or(args.approve_batch).as_deref(),
            args.batch_limit.unwrap_or(1),
            args.check_result
        )?
    );
    Ok(())
}
