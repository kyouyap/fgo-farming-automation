use anyhow::Result;
use clap::Parser;
use fgo::native_vision::Recognizer;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Parser)]
#[command(about = "Recognize saved calibrated PNG frames without issuing input")]
struct Args {
    #[arg(long, value_enum, default_value = "jp")]
    server: fgo::config::GameServer,
    #[arg(long)]
    templates: PathBuf,
    #[arg(required = true)]
    frames: Vec<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let recognizer = Recognizer::for_server(&args.templates, args.server)?;
    for frame in args.frames {
        let start = Instant::now();
        let result = recognizer.recognize(&frame);
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        let data = match result {
            Ok(recognition) => serde_json::to_value(recognition)?,
            Err(error) => serde_json::json!({"screen": "unknown", "error": error.to_string()}),
        };
        println!(
            "{}",
            serde_json::json!({"frame": frame, "elapsed_ms": elapsed_ms, "recognition": data})
        );
    }
    Ok(())
}
