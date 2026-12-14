use std::{path::Path, process::Command};
fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    anyhow::ensure!(args.next().as_deref() == Some("check"), "fgo check <yaml>");
    let q = fgo::config::parse(&std::fs::read_to_string(
        args.next()
            .ok_or_else(|| anyhow::anyhow!("expected YAML path"))?,
    )?)?;
    let cat = fgo::catalog::resolve(&q, Path::new(".local"))?;
    anyhow::ensure!(
        Command::new(".venv/bin/python")
            .args(["scripts/prepare.py", "--offline"])
            .status()?
            .success(),
        "dependencies"
    );
    println!("{}", cat.summary(&q));
    Ok(())
}
