fn main() -> anyhow::Result<()> {
    let file = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("expected YAML path"))?;
    println!(
        "{:?}",
        fgo::config::parse(&std::fs::read_to_string(file)?)?.runs
    );
    Ok(())
}
