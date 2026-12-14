use clap::Parser;
use fgo::session::{Command, execute};
use std::process::ExitCode;

#[derive(Parser)]
#[command(about = "FGO周回設定の検査・画面認識・実行", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
fn main() -> anyhow::Result<ExitCode> {
    execute(Cli::parse().command, std::path::Path::new(".local"))
}
