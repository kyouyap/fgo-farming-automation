use fgo::native_vision::Recognizer;
use std::fs::{File, write};
use std::path::Path;

fn png(path: &Path, width: u32, height: u32, data: &[u8]) {
    let mut encoder = png::Encoder::new(File::create(path).unwrap(), width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(data)
        .unwrap();
}

fn marker(seed: u32) -> Vec<u8> {
    let mut state = seed;
    (0..240)
        .map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 24) as u8
        })
        .collect()
}

fn place(frame: &mut [u8], mark: &[u8], x: usize, y: usize) {
    for (row, values) in mark.chunks(20).enumerate() {
        let offset = (row + y) * 868 + x;
        frame[offset..offset + 20].copy_from_slice(values);
    }
}

#[test]
fn classifies_one_registered_screen_and_rejects_conflicting_evidence() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        root.join("preview.json"),
        r#"{"size":[868,440],"viewport":[98,39,697,392]}"#,
    )
    .unwrap();
    let support = marker(10);
    let party = marker(75);
    let dialog = marker(21);
    let yes = marker(33);
    png(&root.join("preview-support.png"), 20, 12, &support);
    png(&root.join("preview-party.png"), 20, 12, &party);
    png(&root.join("preview-refresh-dialog.png"), 20, 12, &dialog);
    png(&root.join("preview-refresh-yes.png"), 20, 12, &yes);
    let recognizer = Recognizer::open(root).unwrap();
    let image = root.join("frame.png");
    let mut frame = vec![24; 868 * 440];
    let recognize = |data: &[u8]| {
        png(&image, 868, 440, data);
        recognizer.recognize(&image).unwrap()
    };
    assert_eq!(recognize(&frame).screen, "unknown");
    place(&mut frame, &support, 613, 49);
    assert_eq!(recognize(&frame).screen, "support");
    let retina: Vec<_> = (0..880)
        .flat_map(|y| {
            let frame = &frame;
            (0..1736).map(move |x| frame[(y / 2) * 868 + x / 2])
        })
        .collect();
    png(&image, 1736, 880, &retina);
    assert_eq!(recognizer.recognize(&image).unwrap().screen, "support");
    place(&mut frame, &dialog, 295, 194);
    let conflict = recognize(&frame);
    assert_eq!(conflict.screen, "unknown");
    assert!(conflict.items.is_empty());
    assert!(conflict.stock.is_empty());
    // In FGO, the refresh confirmation modal sits over the support header.
    // Once its "Yes" button is also present, classify it as refresh_confirm.
    let mut refresh = frame.clone();
    place(&mut refresh, &yes, 480, 330);
    assert_eq!(recognize(&refresh).screen, "refresh_confirm");
    place(&mut frame, &party, 663, 49);
    assert_eq!(recognize(&frame).screen, "unknown");
    place(&mut refresh, &party, 663, 49);
    assert_eq!(recognize(&refresh).screen, "unknown");
}

#[test]
fn incomplete_refill_has_no_position_or_stock() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        root.join("preview.json"),
        r#"{"size":[868,440],"viewport":[98,39,697,392]}"#,
    )
    .unwrap();
    let bottom = marker(20);
    let silver = marker(70);
    let bronze = marker(38);
    png(&root.join("preview-refill-bottom.png"), 20, 12, &bottom);
    png(&root.join("item-silver.png"), 20, 12, &silver);
    png(&root.join("item-bronze.png"), 20, 12, &bronze);
    write(
        root.join("counts.json"),
        r#"{"silver":[0.60,0.20,0.07,0.055],"bronze":[0.60,0.62,0.07,0.055]}"#,
    )
    .unwrap();
    let recognizer = Recognizer::open(root).unwrap();
    let image = root.join("frame.png");
    let mut frame = vec![24; 868 * 440];
    place(&mut frame, &bottom, 626, 190);
    place(&mut frame, &silver, 255, 120);
    place(&mut frame, &bronze, 255, 285);
    png(&image, 868, 440, &frame);
    let outcome = recognizer.recognize(&image).unwrap();
    assert_eq!(outcome.screen, "unknown");
    assert!(outcome.stock.is_empty());
    assert!(outcome.items.is_empty());
}

#[test]
fn registered_wave_must_be_unique_and_cannot_exceed_turn() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        root.join("preview.json"),
        r#"{"size":[868,440],"viewport":[98,39,697,392]}"#,
    )
    .unwrap();
    let mut frame = vec![24; 868 * 440];
    for (name, seed, x, y) in [
        ("hud", 1, 550, 45),
        ("attack", 2, 660, 360),
        ("wave-2", 3, 620, 45),
        ("turn-3", 4, 620, 81),
    ] {
        let pixels = marker(seed);
        png(&root.join(format!("preview-{name}.png")), 20, 12, &pixels);
        place(&mut frame, &pixels, x, y);
    }
    let path = root.join("source.png");
    png(&path, 868, 440, &frame);
    let read = || Recognizer::open(root).unwrap().recognize(&path).unwrap();
    let recognized = read();
    assert_eq!(
        (recognized.screen, recognized.wave, recognized.turn),
        ("battle", Some(2), Some(3))
    );
    png(&root.join("preview-wave-4.png"), 20, 12, &marker(3));
    assert_eq!(read().screen, "unknown");
    std::fs::remove_file(root.join("preview-wave-2.png")).unwrap();
    assert_eq!(read().screen, "unknown");
}

#[test]
fn support_library_matches_variants_and_rejects_conflicting_groups() {
    use std::fs::{copy, create_dir_all};
    use std::process::Command;

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let anchor = root.join("anchor.png");
    let source = root.join("source.png");
    let library = root.join("library");
    let group = library.join("same-group");
    create_dir_all(&group).unwrap();

    let button = |width: usize, height: usize| {
        let cells = marker(31);
        (0..width * height)
            .map(|index| cells[(index / width * 5 / height) * 9 + index % width * 9 / width])
            .collect::<Vec<_>>()
    };
    png(&anchor, 179, 88, &button(179, 88));
    let mut frame = vec![24; 868 * 440];
    for (row, values) in button(49, 24).chunks(49).enumerate() {
        let offset = (156 + row) * 868 + 690;
        frame[offset..offset + 49].copy_from_slice(values);
    }
    let portrait: Vec<_> = (0..68)
        .flat_map(|row| marker(90 + row)[..85].to_vec())
        .collect();
    for (row, values) in portrait.chunks(85).enumerate() {
        let offset = (164 + row) * 868 + 124;
        frame[offset..offset + 85].copy_from_slice(values);
    }
    png(&source, 868, 440, &frame);
    let variant = group.join("portrait-first.png");
    png(&variant, 85, 68, &portrait);
    copy(&variant, group.join("portrait-second.png")).unwrap();

    let inspect = |source: &std::path::Path, flags: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_support-crops"))
            .arg(source)
            .arg("--anchor")
            .arg(&anchor)
            .arg("--library")
            .arg(&library)
            .args(flags)
            .output()
            .unwrap();
        assert!(output.status.success(), "{:?}", output);
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let matched = inspect(&source, &["--include-crops"]);
    assert_eq!(matched[0][0]["status"], "matched");
    assert_eq!(matched[0][0]["group"], "same-group");
    assert_eq!(matched[0][1]["status"], "unmatched");
    assert!(matched[0][0].get("png").is_none());

    let scaled = root.join("scaled.png");
    let scaled_pixels = (0..1302 * 660)
        .map(|index| frame[(index / 1302 * 2 / 3) * 868 + index % 1302 * 2 / 3])
        .collect::<Vec<_>>();
    png(&scaled, 1302, 660, &scaled_pixels);
    let before = inspect(&scaled, &[]);
    let previews = inspect(&scaled, &["--include-crops"]);
    assert_eq!(previews[0][0]["rect"][0], 186);
    assert_eq!(previews[0][0]["rect"][2], 128);
    assert_eq!(previews[0][0]["rect"], before[0][0]["rect"]);
    assert!(before[0][0].get("png").is_none());
    let encoded = previews[0][0]["png"].as_str().unwrap();
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .unwrap();
    let decoder = png::Decoder::new(std::io::Cursor::new(&bytes))
        .read_info()
        .unwrap();
    assert_eq!((decoder.info().width, decoder.info().height), (85, 68));
    std::fs::write(group.join("portrait-scaled.png"), bytes).unwrap();
    assert_eq!(inspect(&scaled, &[])[0][0]["group"], "same-group");

    let conflict = library.join("other-group");
    create_dir_all(&conflict).unwrap();
    copy(&variant, conflict.join("portrait-conflict.png")).unwrap();
    let ambiguous = inspect(&source, &[]);
    assert_eq!(ambiguous[0][0]["status"], "ambiguous");
    assert!(ambiguous[0][0].get("group").is_none());
}

#[test]
#[ignore = "locally registered four-fruit templates and private refill list frames"]
fn registered_fruit_rows_are_page_specific() {
    use fgo::config::Fruit::*;
    let dir = std::path::PathBuf::from(std::env::var_os("FGO_FRUIT_FRAMES").unwrap());
    let templates = std::path::PathBuf::from(std::env::var_os("FGO_FRUIT_TEMPLATES").unwrap());
    let r = Recognizer::open(&templates).unwrap();
    for name in ["ap-top", "ap-low", "ap-bottom", "ap-lowbottom"] {
        let result = r.recognize(&dir.join(format!("{name}.png"))).unwrap();
        let (screen, kinds) = if name.ends_with("bottom") {
            ("refill", vec![Bronze, Silver, Blue])
        } else {
            ("refill_top", vec![Gold])
        };
        assert_eq!(result.screen, screen);
        assert_eq!(result.stock.len(), kinds.len());
        assert_eq!(result.items.len(), kinds.len());
        for kind in kinds {
            assert!(result.stock.contains_key(&kind));
            assert!(result.items.contains_key(&kind));
        }
    }
}

#[test]
#[ignore = "private JP Gold confirmation and altered capture fixtures"]
fn saved_compact_gold_rejects_missing_or_inconsistent_evidence() {
    use fgo::config::Fruit::Gold;
    let env_path = |name| std::path::PathBuf::from(std::env::var_os(name).unwrap());
    let r = Recognizer::open(&env_path("FGO_FRUIT_TEMPLATES")).unwrap();
    let gold = r.recognize(&env_path("FGO_GOLD_COMPACT_FRAME")).unwrap();
    assert_eq!(gold.screen, "confirm");
    assert_eq!(gold.selected, Some(Gold));
    assert_eq!((gold.ap, gold.ap_cap, gold.after_ap), (Some(12), Some(142), Some(154)));
    assert!(gold.compact_gold);
    assert_eq!(gold.quantity, Some(1));
    assert!(gold.quantity_max.is_none() && gold.stock.is_empty());
    let [x, y] = gold.confirm_at.unwrap();
    assert!((0.63..=0.65).contains(&x) && (0.77..=0.80).contains(&y));
    let negatives = env_path("FGO_GOLD_COMPACT_NEGATIVES");
    for name in ["missing-kind", "missing-button", "missing-current-ap", "unreadable-cost", "wrong-projection"] {
        let shown = r.recognize(&negatives.join(format!("{name}.png"))).unwrap();
        assert_eq!(shown.screen, "unknown", "{name}");
        assert!(shown.selected.is_none() && shown.confirm_at.is_none(), "{name}");
    }
}
