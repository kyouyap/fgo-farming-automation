use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

#[derive(Deserialize)]
struct Pin {
    sha: String,
}

#[derive(Deserialize)]
struct Pins {
    mash: Pin,
    mirror: Pin,
}

fn verify_git(path: &Path, pin: &Pin) -> Result<()> {
    let git = |args: &[&str]| -> Result<String> {
        let output = Command::new("git").current_dir(path).args(args).output()?;
        ensure!(output.status.success(), "git {args:?}");
        Ok(String::from_utf8(output.stdout)?.trim().to_owned())
    };
    ensure!(
        Path::new(&git(&["rev-parse", "--show-toplevel"])?).canonicalize()?
            == path.canonicalize()?
            && git(&["rev-parse", "HEAD"])? == pin.sha
            && git(&["status", "--porcelain", "--untracked-files=no"])?.is_empty(),
        "固定したコミットと一致しないか、追跡ファイルに変更があります"
    );
    Ok(())
}

pub(crate) fn dependencies(root: &Path, server: crate::config::GameServer) -> Result<()> {
    let pins: Pins =
        serde_json::from_slice(&fs::read("upstream.lock.json").context("upstream.lock.json")?)?;
    let upstream = root.join("upstream");
    for (name, pin) in [("mash", pins.mash), ("mirror", pins.mirror)] {
        let path = upstream.join(name);
        verify_git(&path, &pin).with_context(|| path.display().to_string())?;
    }
    let mash = upstream.join("mash");
    for server in
        std::iter::once("shared").chain((!server.local_language()).then_some(server.code()))
    {
        let folder = mash
            .join("src-tauri/resources/servers")
            .join(server)
            .join("templates");
        ensure!(folder.is_dir(), "画像がありません {}", folder.display());
    }
    for name in ["PP-OCRv6_rec_small.onnx", "PP-OCRv6_small_rec_dict.txt"] {
        let file = mash.join("sidecar/cv-runtime/models").join(name);
        ensure!(file.is_file(), "OCRモデルがありません {}", file.display());
    }
    for binary in [
        upstream.join("mirror/.build/release/mirroir-mcp"),
        root.join("window-id"),
    ] {
        ensure!(
            binary.is_file() && fs::metadata(&binary)?.permissions().mode() & 0o111 != 0,
            "実行ファイルを確認してください {}",
            binary.display()
        );
    }
    Ok(())
}

pub(crate) fn valid_box(value: &serde_json::Value) -> bool {
    let Ok([x, y, w, h]) = serde_json::from_value::<[f64; 4]>(value.clone()) else {
        return false;
    };
    x >= 0. && y >= 0. && w > 0. && h > 0. && x + w <= 1. && y + h <= 1.
}

#[test]
fn reject_empty_shifted_or_untyped_regions() {
    use serde_json::json;
    assert!(valid_box(&json!([0, 0.2, 1, 0.8])));
    for bad in [
        json!([0, 0, 1, 0]),
        json!([0, 0.2, 1, 0.9]),
        json!([true, 0, 1, 1]),
        json!([-1, 0, 1, 1]),
        json!([0, 0, 1]),
    ] {
        assert!(!valid_box(&bad));
    }
}
