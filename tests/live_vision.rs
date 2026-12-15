use fgo::vision::{Frame, Observation, Vision};
use std::{fs, path::Path};

fn matches_reference(
    actual: &mut Observation,
    expected: &mut Observation,
    includes_widgets: bool,
) -> bool {
    if expected.screen == "cards" && !includes_widgets {
        if actual.selected_widgets.is_none() || !actual.card_selection_complete() {
            return false;
        }
        actual.selected_widgets = None;
    }
    // Fingerprint encodings differ. Compare their availability and game-pixel positions.
    if expected
        .rows
        .iter()
        .zip(&actual.rows)
        .any(|(a, b)| a.fingerprint.is_some() != b.fingerprint.is_some())
    {
        return false;
    }
    for row in expected.rows.iter_mut().chain(&mut actual.rows) {
        row.fingerprint = None;
        row.y = (row.y * 392.).round();
    }
    actual == expected
}

#[test]
#[ignore = "requires private JP frames and FGO_REFERENCE_FRAMES"]
fn saved_observations_match_the_live_reader() {
    replay_observations(false);
}

#[test]
#[ignore = "requires private JP frames and FGO_REFERENCE_FRAMES"]
fn consecutive_refill_captures_preserve_exact_balances_and_quantities() {
    replay_observations(true);
}

fn replay_observations(paired_counts: bool) {
    use std::time::Instant;

    let root = std::env::var("FGO_REFERENCE_ROOT").unwrap_or_else(|_| ".".to_owned());
    let root = Path::new(&root);
    let manifest = fs::read_to_string(std::env::var("FGO_REFERENCE_FRAMES").unwrap()).unwrap();
    let warmups = std::env::var("FGO_REFERENCE_WARMUPS")
        .ok()
        .map(|value| value.parse::<usize>().unwrap());
    let warmup_passes = warmups.unwrap_or(0);
    let quest = fgo::config::parse(include_str!("../examples/lancer-vi.yaml")).unwrap();
    let base = fgo::catalog::resolve(&quest, &root.join(".local")).unwrap();
    let cases = manifest
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|case| {
            !paired_counts
                || matches!(
                    case["expected"]["screen"].as_str(),
                    Some("refill" | "confirm" | "refill_top")
                )
        })
        .flat_map(|case| std::iter::repeat_n(case, if paired_counts { 2 } else { 1 }))
        .enumerate()
        .map(|(index, case)| {
            let variant = case["variant"].as_str().unwrap();
            assert!(matches!(variant, "karna" | "melu"), "unknown variant");
            let mut catalog = base.clone();
            catalog.templates = root.join(".local").join(format!("templates-{variant}"));
            let frame = Frame {
                id: index as u64,
                png: fs::read(root.join(case["frame"].as_str().unwrap())).unwrap(),
                ..Default::default()
            };
            let mut expected: Observation =
                serde_json::from_value(case["expected"].clone()).unwrap();
            expected.id = frame.id;
            (
                frame,
                catalog,
                expected,
                case["expected"].get("selected_widgets").is_some(),
            )
        })
        .collect::<Vec<_>>();
    assert!(!cases.is_empty());
    if paired_counts {
        for required in ["refill", "confirm"] {
            assert!(cases.iter().any(|(_, _, obs, _)| obs.screen == required));
        }
    }
    let mut reader = Vision::open().unwrap();
    let mut timings = Vec::with_capacity(cases.len());
    for pass in 0..=warmup_passes {
        for (frame, catalog, expected, includes_widgets) in &cases {
            let start = Instant::now();
            let result = reader.observe(frame, catalog);
            let elapsed = start.elapsed();
            let mut actual =
                result.unwrap_or_else(|_| panic!("recognition failed for frame {}", frame.id + 1));
            assert!(
                matches_reference(&mut actual, &mut expected.clone(), *includes_widgets),
                "observation differs for frame {}",
                frame.id + 1
            );
            if pass == warmup_passes {
                timings.push(elapsed.as_nanos());
            }
        }
    }
    if warmups.is_some() {
        println!(
            "recognition_timings {}",
            serde_json::to_string(&timings).unwrap()
        );
    }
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

#[test]
#[ignore = "requires private JP frames and FGO_REFERENCE_FRAMES"]
fn saved_group_is_pinned_and_reusable_without_matching_the_next_row() {
    use fgo::native_vision::support::candidates;
    let manifest = fs::read_to_string(std::env::var("FGO_REFERENCE_FRAMES").unwrap()).unwrap();
    let sample = manifest
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .find(|case| {
            case["expected"]["rows"]
                .as_array()
                .is_some_and(|rows| rows.len() == 2)
        })
        .unwrap();
    let source = Path::new(sample["frame"].as_str().unwrap());
    let anchor = Path::new(
        ".local/upstream/mash/src-tauri/resources/servers/jp/templates/screen_support/button_support_form_confirm.png",
    );
    let first = &candidates(source, anchor).unwrap()[0];
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let library = root.join("support-library");
    let group = library.join("example");
    fs::create_dir_all(&group).unwrap();
    let path = group.join("portrait-a.png");
    let frame = Frame {
        png: fs::read(source).unwrap(),
        ..Default::default()
    };
    let mut decoder = png::Decoder::new(std::io::Cursor::new(&frame.png))
        .read_info()
        .unwrap();
    let mut buf = vec![0; decoder.output_buffer_size().unwrap()];
    let info = decoder.next_frame(&mut buf).unwrap();
    let [x, y, w, h] = first.portrait;
    let channels = info.color_type.samples();
    let mut crop = Vec::new();
    for line in y..y + h {
        let start = (line * info.width as usize + x) * channels;
        crop.extend_from_slice(&buf[start..start + w * channels]);
    }
    let mut enc = png::Encoder::new(fs::File::create(&path).unwrap(), w as u32, h as u32);
    enc.set_color(info.color_type);
    enc.write_header().unwrap().write_image_data(&crop).unwrap();
    fs::write(
        root.join("catalog.json"),
        r#"{"parties":{"p":"party.png"}}"#,
    )
    .unwrap();
    fs::copy(".local/party-melu.png", root.join("party.png")).unwrap();
    std::os::unix::fs::symlink(
        fs::canonicalize(".local/templates-karna").unwrap(),
        root.join("templates"),
    )
    .unwrap();
    let yaml = "version: 1\nquest: first\nparty: p\nmirrored: true\nsupport: {images: {portrait: example}}\nruns: 1\nturns: [{wave: 1, actions: []}]";
    let quest = fgo::config::parse(yaml).unwrap();
    let cat = fgo::catalog::resolve(&quest, root).unwrap();
    let (pinned, _dir) = cat.pin(&quest, root).unwrap();
    let second = fgo::config::parse(&yaml.replace("first", "second")).unwrap();
    let other = fgo::catalog::resolve(&second, root).unwrap();
    let mut reader = Vision::open().unwrap();
    let matches = |reader: &mut Vision, cat: &fgo::catalog::Catalog| {
        let rows = reader.observe(&frame, cat).unwrap().rows;
        assert_eq!(rows.len(), 2);
        rows.iter()
            .map(|r| fgo::support::reason(r, &quest, None).is_none())
            .collect::<Vec<_>>()
    };
    assert_eq!(matches(&mut reader, &other), [true, false]);
    fs::create_dir(library.join("conflict")).unwrap();
    fs::copy(&path, library.join("conflict/portrait-b.png")).unwrap();
    let changed = fgo::catalog::resolve(&quest, root).unwrap();
    assert_ne!(cat.digest, changed.digest);
    assert!(cat.pin(&quest, root).is_err());
    assert_eq!(matches(&mut reader, &changed), [false, false]);
    assert_eq!(matches(&mut reader, &pinned), [true, false]);
}

#[test]
#[ignore = "requires private JP frames and FGO_REFERENCE_FRAMES"]
fn padded_window_preserves_decisions_and_offsets_all_origins() {
    use std::io::Cursor;
    let manifest = fs::read_to_string(std::env::var("FGO_REFERENCE_FRAMES").unwrap()).unwrap();
    let quest = fgo::config::parse(&format!(
        "mirror_canvas: {{window: [1024,512], crop: [76,32,868,440]}}\n{}",
        include_str!("../examples/lancer-vi.yaml")
    ))
    .unwrap();
    let mut cat = fgo::catalog::resolve(&quest, Path::new(".local")).unwrap();
    let mut reader = Vision::open().unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for line in manifest.lines() {
        let sample: serde_json::Value = serde_json::from_str(line).unwrap();
        let original = fs::read(sample["frame"].as_str().unwrap()).unwrap();
        let mut png = png::Decoder::new(Cursor::new(&original))
            .read_info()
            .unwrap();
        let mut data = vec![0; png.output_buffer_size().unwrap()];
        let info = png.next_frame(&mut data).unwrap();
        let scale = info.width / 868;
        let mut expected: Observation = serde_json::from_value(sample["expected"].clone()).unwrap();
        if !seen.insert((scale, expected.screen.clone())) {
            continue;
        }
        let [w, h, x, y] = [1024, 512, 76, 32].map(|v| v * scale);
        let n = info.color_type.samples();
        let mut pixels = vec![88; w as usize * h as usize * n];
        for (i, row) in data.chunks_exact(info.line_size).enumerate() {
            let start = ((y as usize + i) * w as usize + x as usize) * n;
            pixels[start..start + row.len()].copy_from_slice(row);
        }
        let mut padded = vec![];
        let mut encoder = png::Encoder::new(&mut padded, w, h);
        encoder.set_color(info.color_type);
        encoder.set_compression(png::Compression::Fast);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
        cat.templates =
            Path::new(".local").join(format!("templates-{}", sample["variant"].as_str().unwrap()));
        if expected.screen == "support" {
            let tmp = tempfile::tempdir().unwrap();
            let source = tmp.path().join("window.png");
            fs::write(&source, &padded).unwrap();
            let yaml = tmp.path().join("test.yaml");
            fs::write(
                &yaml,
                format!(
                    "mirror_canvas: {{window: [1024,512], crop: [76,32,868,440]}}\n{}",
                    include_str!("../examples/lancer-vi.yaml")
                ),
            )
            .unwrap();
            let read = |path: &Path, canvas: bool| {
                let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_support-crops"));
                command.arg(path);
                if canvas {
                    command.arg("--quest").arg(&yaml);
                }
                let rows = command.output().unwrap();
                assert!(rows.status.success());
                serde_json::from_slice::<Vec<serde_json::Value>>(&rows.stdout).unwrap()
            };
            let rows = read(Path::new(sample["frame"].as_str().unwrap()), false);
            let padded_rows = read(&source, true);
            assert!(!rows.is_empty());
            assert_eq!(rows.len(), padded_rows.len());
            for (src, dst) in rows.iter().zip(&padded_rows) {
                for key in ["portrait", "player", "normal_ce"] {
                    let [a, b, c, d]: [u32; 4] = serde_json::from_value(src[key].clone()).unwrap();
                    assert_eq!(dst[key], serde_json::json!([a + x, b + y, c, d]));
                }
            }
        }
        let frame = Frame {
            id: expected.id,
            png: padded,
            ..Default::default()
        };
        let mut actual = reader.observe(&frame, &cat).unwrap();
        expected.geometry.rect[0] += x;
        expected.geometry.rect[1] += y;
        expected.mirror_canvas = Some([x, y, info.width, info.height]);
        let origins = expected.capture_origins.as_mut().unwrap();
        origins.skills += x;
        origins.master += x;
        origins.cards += x;
        assert!(
            matches_reference(
                &mut actual,
                &mut expected,
                sample["expected"].get("selected_widgets").is_some(),
            ),
            "{} at {scale}x",
            expected.screen
        );
    }
    assert!(seen.len() >= 4);
}
