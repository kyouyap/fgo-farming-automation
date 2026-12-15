use fgo::vision::{Frame, Observation, Vision};
use std::{fs, path::Path};

#[test]
#[ignore = "requires private JP frames and FGO_REFERENCE_FRAMES"]
fn saved_observations_match_the_live_reader() {
    let path = std::env::var("FGO_REFERENCE_FRAMES").unwrap();
    let quest = fgo::config::parse(include_str!("../examples/lancer-vi.yaml")).unwrap();
    let base = fgo::catalog::resolve(&quest, Path::new(".local")).unwrap();
    let mut reader = Vision::open().unwrap();
    let mut failures = vec![];
    let mut count = 0;
    for (i, line) in fs::read_to_string(path).unwrap().lines().enumerate() {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        let path = case["frame"].as_str().unwrap();
        let mut cat = base.clone();
        cat.templates =
            Path::new(".local").join(format!("templates-{}", case["variant"].as_str().unwrap()));
        let frame = Frame {
            id: i as u64,
            png: fs::read(path).unwrap(),
            ..Default::default()
        };
        let mut expected: Observation = serde_json::from_value(case["expected"].clone()).unwrap();
        expected.id = frame.id;
        count += 1;
        match reader.observe(&frame, &cat) {
            Ok(mut actual) => {
                // Fingerprint encodings differ. Compare their availability and game-pixel positions.
                for (a, b) in expected.rows.iter().zip(&actual.rows) {
                    assert_eq!(a.fingerprint.is_some(), b.fingerprint.is_some());
                }
                for row in expected.rows.iter_mut().chain(&mut actual.rows) {
                    row.fingerprint = None;
                    row.y = (row.y * 392.).round();
                }
                if actual != expected {
                    eprintln!("{path}\nexpected={expected:?}\nactual={actual:?}");
                    failures.push(path.to_owned());
                }
            }
            Err(e) => {
                eprintln!("{path}: {e}");
                failures.push(path.to_owned());
            }
        }
    }
    assert!(count > 0);
    assert!(
        failures.is_empty(),
        "{}/{} frames differ: {failures:?}",
        failures.len(),
        count
    );
}

#[test]
#[ignore = "requires private JP frames and FGO_REFERENCE_FRAMES"]
fn mirrored_reader_uses_registered_later_wave_and_rejects_conflicting_turns() {
    let manifest = fs::read_to_string(std::env::var("FGO_REFERENCE_FRAMES").unwrap()).unwrap();
    let sample = manifest
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .find(|case| case["expected"]["screen"] == "battle" && case["expected"]["turn"] == 1)
        .unwrap();
    let quest = fgo::config::parse(include_str!("../examples/lancer-vi.yaml")).unwrap();
    let mut cat = fgo::catalog::resolve(&quest, Path::new(".local")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original =
        Path::new(".local").join(format!("templates-{}", sample["variant"].as_str().unwrap()));
    // Relabel identical observed markers in a throwaway calibration. This tests
    // variant lookup and dispatch, not OCR accuracy on new glyphs.
    for file in fs::read_dir(original)
        .unwrap()
        .flatten()
        .filter(|f| f.path().is_file())
    {
        let name = file
            .file_name()
            .to_str()
            .unwrap()
            .replace("preview-wave-1", "preview-wave-2")
            .replace("preview-turn-1", "preview-turn-3");
        fs::copy(file.path(), root.join(name)).unwrap();
    }
    cat.battle_templates = Some(root.to_owned());
    let frame = Frame {
        png: fs::read(sample["frame"].as_str().unwrap()).unwrap(),
        ..Default::default()
    };
    let read = || Vision::open().unwrap().observe(&frame, &cat).unwrap();
    let later = read();
    assert_eq!(
        (later.screen.as_str(), later.wave, later.turn),
        ("battle", Some(2), Some(3))
    );
    for suffix in ["", "-2x"] {
        let path = root.join(format!("preview-turn-3{suffix}.png"));
        if path.exists() {
            fs::copy(path, root.join(format!("preview-turn-4{suffix}.png"))).unwrap();
        }
    }
    assert_eq!(read().screen, "unknown");
}
