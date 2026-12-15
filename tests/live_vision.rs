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
