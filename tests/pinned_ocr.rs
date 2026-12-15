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
