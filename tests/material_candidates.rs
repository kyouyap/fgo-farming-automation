use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{
    path::Path,
    process::{Command, Output},
};

fn run(frame: &str, folder: &Path) -> Output {
    let input = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/battle_result")
        .join(frame);
    let tmp = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fgo"))
        .current_dir(tmp.path())
        .arg("material-candidates")
        .arg(input)
        .arg(folder)
        .output()
        .unwrap();
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    out
}

#[test]
fn reject_missing_and_substituted_materials_without_emitting_a_crop() {
    let folder = tempfile::tempdir().unwrap();
    for _ in 0..2 {
        let output = run("jp_loot_event.png", folder.path());
        assert!(!output.status.success() && output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("972ff4c"));
        std::fs::write(folder.path().join("mat_proof.png"), b"substituted").unwrap();
    }
}

#[test]
#[ignore = "requires FGA_DRAWABLE with pinned reference icons"]
fn pinned_materials_locate_jp_and_cn_cells_without_a_ledger() {
    let folder = std::fs::canonicalize(std::env::var("FGA_DRAWABLE").unwrap()).unwrap();
    for (frame, expected, col) in [
        ("jp_loot_event.png", "GhostLantern", 2),
        ("cn_loot_event.png", "Horseshoe", 1),
        ("loot.png", "", 0),
    ] {
        let out = run(frame, &folder);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        let hits = v["candidates"].as_array().unwrap();
        if expected.is_empty() {
            assert!(hits.is_empty());
            continue;
        }
        let hit = hits
            .iter()
            .find(|h| h["material"] == expected)
            .expect(expected);
        assert_eq!(hit["row"], 1);
        assert_eq!(hit["column"], col);
        let bytes = STANDARD.decode(hit["icon_png"].as_str().unwrap()).unwrap();
        let reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        assert_eq!((reader.info().width, reader.info().height), (112, 96));
    }
}
