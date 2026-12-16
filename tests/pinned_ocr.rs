use fgo::native_vision::panel::Profile;
use std::{fs, path::Path};

const ROOT: &str = ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots";

fn profile() -> Profile {
    serde_yaml_ng::from_str(r#"
size: [1920, 1080]
panels:
  - screen: friend_points
    title: {image: friend_point_summon/confirmation_regular.png, rect: [762, 653, 380, 83]}
    button: {image: friend_point_summon/confirmation_regular.png, rect: [1110, 805, 302, 69]}
    fields:
      pool:
        !choices
          - {value: regular, image: friend_point_summon/confirmation_regular.png, rect: [643, 313, 602, 130]}
          - {value: limited, image: friend_point_summon/confirmation_limited.png, rect: [623, 330, 670, 90]}
      cost: !digits [850, 182, 175, 54]
      points: !digits [932, 525, 266, 51]
      balance_after: !digits [996, 574, 265, 51]
"#).unwrap()
}

#[test]
fn real_confirmations_distinguish_pool_and_reject_missing_capacity() {
    let root = Path::new(ROOT);
    let profile = profile();
    let mut p = profile.reader(root);
    for pool in ["regular", "limited"] {
        let image =
            fs::read(root.join(format!("friend_point_summon/confirmation_{pool}.png"))).unwrap();
        let panel = p.read(&image).unwrap();
        assert_eq!(panel.fields["pool"], pool);
        if pool == "regular" {
            assert_eq!(panel.fields["cost"], 20000);
            assert_eq!(panel.fields["points"], 56432355);
            assert_eq!(panel.fields["balance_after"], 56412355);
        }
        assert!(panel.checked().is_err());
    }
    for other in [
        "friend_point_summon/home_limited.png",
        "enhancement/craft_essence/confirm.png",
    ] {
        assert!(p.read(&fs::read(root.join(other)).unwrap()).is_err());
    }
}

/// The published Japanese top screen, read by the same path as a live capture.
/// The image is not redistributed. Its source is listed in docs/epic2/friend-points-jp.md.
#[test]
#[ignore = "needs FGO_JP_SUMMON_HOME, the official screenshot"]
fn jp_home_is_identified_but_never_proves_free_slots() {
    // Drop the caption around the 740 x 416 game screen.
    let source = fs::File::open(std::env::var_os("FGO_JP_SUMMON_HOME").unwrap()).unwrap();
    let mut source = png::Decoder::new(std::io::BufReader::new(source))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; source.output_buffer_size().unwrap()];
    let info = source.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (800, 589));
    let bytes = info.color_type.samples();
    let home: Vec<u8> = pixels
        .chunks_exact(info.line_size)
        .skip(137)
        .take(416)
        .flat_map(|row| &row[30 * bytes..770 * bytes])
        .copied()
        .collect();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("home.png");
    let mut encoder = png::Encoder::new(fs::File::create(&path).unwrap(), 740, 416);
    encoder.set_color(info.color_type);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&home).unwrap();
    writer.finish().unwrap();
    let profile: Profile = serde_yaml_ng::from_str(
        r#"
size: [740, 416]
panels:
  - screen: friend_points_home
    title: {image: home.png, rect: [210, 211, 325, 37]}
    button: {image: home.png, rect: [446, 277, 125, 42]}
    fields:
      pool: !choices
        - {value: regular, image: home.png, rect: [210, 211, 325, 37]}
      draws: !choices
        - {value: 100, image: home.png, rect: [456, 285, 105, 24]}
      points: !digits [502, 13, 56, 22]
      cost: !digits [535, 325, 37, 18]
"#,
    )
    .unwrap();
    let mut reader = profile.reader(root.path());
    let panel = reader.read(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(panel.fields["screen"], "friend_points_home");
    assert_eq!(panel.fields["points"], 28_000);
    assert_eq!(panel.fields["cost"], 20_000);
    assert_eq!(panel.fields["draws"], 100);
    assert!(panel.fields.get("free_slots").is_none());
    let error = panel.checked().unwrap_err();
    assert!(format!("{error:#}").contains("free_slots"), "{error:#}");
}
