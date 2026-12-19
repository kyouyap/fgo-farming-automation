use fgo::{catalog::resolve, config::parse};
#[test]
fn check_is_local() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let q = parse(include_str!("../examples/quest.yaml")).unwrap();
    assert!(resolve(&q, root).is_err());
    std::fs::write(root.join("catalog.json"),r#"{"servants":{"アルトリア・キャスター":["きみをいだく希望の星"]},"ces":{"カルデア・ティータイム":48},"parties":{"周回編成A":"party.png"}}"#).unwrap();
    assert!(resolve(&q, root).is_err());
    std::fs::write(root.join("party.png"), b"image").unwrap();
    let c = resolve(&q, root).unwrap();
    assert_eq!(c.ce, Some(48));
    assert_eq!(c.nps.len(), 1);
    let summary = c.summary(&q);
    assert!(
        summary.contains("Unlimited")
            && summary.find("Bronze=10").unwrap() < summary.find("Gold=2").unwrap()
    );
}

#[test]
fn preflight_lists_every_missing_template() {
    let tmp = tempfile::tempdir().unwrap();
    let q = parse(include_str!("../examples/quest.yaml")).unwrap();
    let cat = fgo::catalog::Catalog {
        ce: Some(42),
        templates: tmp.path().into(),
        party: tmp.path().join("team.png"),
        ..Default::default()
    };
    let err = cat.preflight(&q).unwrap_err().to_string();
    for file in [
        "ready-4.png",
        "spent-5.png",
        "friend.png",
        "team.png",
        "ce-42.png",
        "target.png",
        "selected-2.png",
        "np-1.png",
        "confirm-gold-one.png",
        "counts.json",
    ] {
        assert!(err.contains(file), "{err}");
    }
    assert!(!err.contains("item-silver"));
}

#[test]
fn pinned_templates_do_not_follow_replacements() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let q = parse(
        "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nturns: [{wave: 1, actions: []}]",
    )
    .unwrap();
    std::fs::write(root.join("catalog.json"), r#"{"parties":{"p":"p.png"}}"#).unwrap();
    std::fs::create_dir(root.join("templates")).unwrap();
    let image = root.join("templates").join("target.png");
    std::fs::write(&image, b"old").unwrap();
    std::fs::write(root.join("p.png"), b"party").unwrap();
    let cat = resolve(&q, root).unwrap();
    let (pinned, _keep) = cat.pin(&q, root).unwrap();
    std::fs::write(&image, b"new").unwrap();
    assert_eq!(
        std::fs::read(pinned.templates.join("target.png")).unwrap(),
        b"old"
    );
    assert!(cat.pin(&q, root).is_err());
}

#[test]
fn friend_scale_is_forwarded_only_with_valid_height() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let q = parse("version: 1\nquest: q\nparty: p\nsupport: {friends_only: true}\nruns: 1\nturns: [{wave: 1, actions: []}]").unwrap();
    std::fs::write(root.join("p.png"), b"image").unwrap();
    let index = root.join("catalog.json");
    std::fs::write(
        &index,
        r#"{"parties":{"p":"p.png"},"friend_template_height":1440}"#,
    )
    .unwrap();
    let catalog = serde_json::to_value(resolve(&q, root).unwrap()).unwrap();
    assert_eq!(catalog["friend_template_height"], 1440);
    std::fs::write(
        index,
        r#"{"parties":{"p":"p.png"},"friend_template_height":0}"#,
    )
    .unwrap();
    assert!(resolve(&q, root).is_err());
}

#[test]
fn preflight_requires_only_used_master_slots_and_ally_picker() {
    let tmp = tempfile::tempdir().unwrap();
    let q = parse("version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nturns: [{wave: 1, actions: [{enemy_target: 2}, {master_skill: {slot: 2, target: 1}}]}]").unwrap();
    let cat = fgo::catalog::Catalog {
        templates: tmp.path().into(),
        ..Default::default()
    };
    let error = cat.preflight(&q).unwrap_err().to_string();
    for name in ["master-ready-2.png", "master-spent-2.png", "target.png"] {
        assert!(error.contains(name), "{error}");
    }
    assert!(!error.contains("master-ready-1.png"));
}

#[test]
fn party_specific_templates_are_pinned_separately() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let q = parse(
        "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nturns: [{wave: 1, actions: []}]",
    )
    .unwrap();
    std::fs::write(root.join("party.png"), b"team").unwrap();
    std::fs::create_dir(root.join("alternate")).unwrap();
    std::fs::write(root.join("alternate/np-3.png"), b"other").unwrap();
    for folder in ["../alternate", "/tmp", "alternate"] {
        std::fs::write(
            root.join("catalog.json"),
            serde_json::json!({"parties":{"p":"party.png"},"party_templates":{"p":folder}})
                .to_string(),
        )
        .unwrap();
        let result = resolve(&q, root);
        if folder != "alternate" {
            assert!(result.is_err());
            continue;
        }
        let (pinned, _dir) = result.unwrap().pin(&q, root).unwrap();
        assert_eq!(
            std::fs::read(pinned.templates.join("np-3.png")).unwrap(),
            b"other"
        );
    }
}

#[test]
fn damaged_and_flat_templates_are_rejected_together() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let q = parse(
        "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nturns: [{wave: 1, actions: []}]",
    )
    .unwrap();
    let catalog = fgo::catalog::Catalog {
        templates: root.into(),
        ..Default::default()
    };
    std::fs::write(root.join("selected-1.png"), b"invalid png").unwrap();
    let mut bytes = vec![];
    {
        let mut encoder = png::Encoder::new(&mut bytes, 8, 8);
        encoder.set_color(png::ColorType::Rgba);
        let flat: Vec<u8> = (0..64).flat_map(|i| [0, 10, 20, i * 3]).collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&flat)
            .unwrap();
    }
    std::fs::write(root.join("selected-2.png"), bytes).unwrap();
    let error = catalog.preflight(&q).unwrap_err().to_string();
    assert!(error.contains("selected-1.png") && error.contains("selected-2.png"));
}

#[test]
fn preflight_checks_templates_for_automatic_casts_in_follow_up() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("preview.json"), "{}").unwrap();
    let q = parse(
        r#"version: 1
quest: q
party: p
runs: 1
mirrored: true
support: {}
skill_choice_dialogs:
  single-target: {title: [100,100,32,12], targets: {1: [140,205,32,12]}}
turns:
  - wave: 1
    actions: []
    if_enemies_remain:
      max_turns: 1
      auto_casts:
        skills: [{skill: {servant: 2, slot: 3, target: 1}}]
        nps: [{np: 2, if_enemy_target: 1}]
"#,
    )
    .unwrap();
    let cat = fgo::catalog::Catalog {
        templates: tmp.path().into(),
        ..Default::default()
    };
    let reason = cat.preflight(&q).unwrap_err().to_string();
    for file in [
        "ready-6.png",
        "spent-6.png",
        "np-2.png",
        "preview-enemy-1.png",
        "preview-target-1.png",
    ] {
        assert!(reason.contains(file), "{file}");
    }
}

#[test]
fn named_spam_preflight_requires_member_icons_and_all_possible_self_targets() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("preview.json"), "{}").unwrap();
    let yaml = r#"
version: 1
quest: q
party: p
runs: 1
mirrored: true
support: {}
turns: [{wave: 1, actions: []}]
spam:
  reserve: {skills: [{slot: 2, mode: danger, target: self}], np: {}}
skill_choice_dialogs:
  single-target: {title: [100,100,32,12], targets: {1: [140,205,32,12], 2: [270,205,32,12], 3: [410,205,32,12]}}
"#;
    let cat = fgo::catalog::Catalog {
        templates: tmp.path().into(),
        ..Default::default()
    };
    let error = cat
        .preflight(&parse(yaml).unwrap())
        .unwrap_err()
        .to_string();
    for name in [
        "cast-actor-reserve.png",
        "spam-reserve-ready-2.png",
        "spam-reserve-spent-2.png",
        "spam-reserve-np.png",
        "preview-danger.png",
        "preview-servant.png",
    ] {
        assert!(error.contains(name), "{error}");
    }
    assert!(!error.contains("ready-5.png"));
    let q = parse(&yaml.replace(", 3: [410,205,32,12]", "")).unwrap();
    assert!(cat.preflight(&q).unwrap_err().to_string().contains("前衛3"));
}

#[test]
fn priority_target_requires_evidence_for_an_initially_selected_non_candidate() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("preview.json"), "{}").unwrap();
    let q=parse("version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\nturns: [{wave: 1, actions: [{auto_target: [2]}]}]").unwrap();
    let c = fgo::catalog::Catalog {
        templates: tmp.path().into(),
        ..Default::default()
    };
    let message = c.preflight(&q).unwrap_err().to_string();
    for name in [
        "preview-target-1.png",
        "preview-target-2.png",
        "preview-right-label.png",
        "preview-danger.png",
        "preview-servant.png",
    ] {
        assert!(message.contains(name), "{message}");
    }
}

#[test]
fn automatic_cast_preflight_requires_actor_and_priority_evidence_only_when_used() {
    let tmp = tempfile::tempdir().unwrap();
    let cat = fgo::catalog::Catalog {
        templates: tmp.path().into(),
        ..Default::default()
    };
    std::fs::write(tmp.path().join("preview.json"), "{}").unwrap();
    let text = "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nmirrored: true\nturns: [{wave: 1, actions: [], auto_casts: {nps: [{np: 2, when: {actor: reserve, priority_enemy: true}}]}}]";
    let needed = [
        "cast-actor-reserve.png",
        "preview-danger.png",
        "preview-servant.png",
        "preview-enemy-1.png",
        "preview-enemy-2.png",
        "preview-enemy-3.png",
        "preview-target-1.png",
        "preview-target-2.png",
        "preview-right-label.png",
    ];
    let q = parse(text).unwrap();
    let error = cat.preflight(&q).unwrap_err().to_string();
    for name in needed {
        assert!(error.contains(name), "{name}: {error}");
    }
    let legacy =
        parse(&text.replace(", when: {actor: reserve, priority_enemy: true}", "")).unwrap();
    let error = cat.preflight(&legacy).unwrap_err().to_string();
    assert!(error.contains("np-2.png"));
    for name in needed {
        assert!(!error.contains(name), "{name}: {error}");
    }
}

#[test]
fn server_catalog_is_explicit_and_never_borrows_japanese_assets() {
    use fgo::config::GameServer;
    let tmp = tempfile::tempdir().unwrap();
    let base =
        "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nturns: [{wave: 1, actions: []}]";
    assert_eq!(parse(base).unwrap().server, GameServer::Jp);
    assert!(parse(&format!("{base}\nserver: ../jp")).is_err());
    for server in [
        GameServer::Jp,
        GameServer::Cn,
        GameServer::Tw,
        GameServer::En,
        GameServer::Kr,
    ] {
        let root = tmp.path();
        let folder = if server == GameServer::Jp {
            root.to_owned()
        } else {
            root.join("servers").join(server.code())
        };
        let quest = parse(&format!("{base}\nserver: {}", server.code())).unwrap();
        assert!(resolve(&quest, root).is_err());
        std::fs::create_dir_all(folder.join("templates")).unwrap();
        std::fs::write(
            folder.join("catalog.json"),
            r#"{"parties":{"p":"party.png"}}"#,
        )
        .unwrap();
        std::fs::write(folder.join("party.png"), server.code()).unwrap();
        let cat = resolve(&quest, root).unwrap();
        assert_eq!(cat.server, server);
        let (pinned, _dir) = cat.pin(&quest, root).unwrap();
        assert_eq!(
            std::fs::read_to_string(pinned.party).unwrap(),
            server.code()
        );
    }
}

#[test]
fn private_server_assets_are_preflighted_hashed_and_frozen() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let folder = root.join("servers/kr");
    let assets = folder.join("templates");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(
        folder.join("catalog.json"),
        r#"{"parties":{"p":"party.png"}}"#,
    )
    .unwrap();
    std::fs::write(folder.join("party.png"), b"test").unwrap();
    let q=parse("version: 1\nquest: q\nparty: p\nsupport: {}\nserver: kr\nruns: 1\nturns: [{wave: 1, actions: []}]").unwrap();
    let cat = resolve(&q, root).unwrap();
    let missing = cat.preflight(&q).unwrap_err().to_string();
    for name in [
        "button_support_form_confirm",
        "button_battle_speed_1",
        "text_battle_result_bond",
        "dialog_refresh_support",
    ] {
        assert!(
            missing.contains(&format!("server-kr-{name}.png")),
            "{missing}"
        );
    }
    let test = "server-kr-text_battle_result_bond.png";
    std::fs::write(assets.join(test), b"first").unwrap();
    assert!(cat.pin(&q, root).is_err());
    let cat = resolve(&q, root).unwrap();
    let (frozen, _dir) = cat.pin(&q, root).unwrap();
    std::fs::write(assets.join(test), b"after").unwrap();
    assert_eq!(
        std::fs::read(frozen.templates.join(test)).unwrap(),
        b"first"
    );
}

#[test]
fn mirrored_gold_needs_lower_page_and_rejects_quartz_row_stock() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("preview.json"), "{}").unwrap();
    let q=parse("version: 1\nquest: pages\nmirrored: true\nparty: p\nruns: 1\nsupport: {}\nturns: [{wave: 1, actions: []}]\nap_cost: 40\napples: [{type: gold, limit: 1}]").unwrap();
    let cat = fgo::catalog::Catalog {
        templates: tmp.path().into(),
        ..Default::default()
    };
    std::fs::write(
        tmp.path().join("counts.json"),
        r#"{"gold":[0.61,0.17,0.07,0.055]}"#,
    )
    .unwrap();
    let err = cat.preflight(&q).unwrap_err().to_string();
    for name in [
        "item-bronze.png",
        "item-silver.png",
        "item-gold.png",
        "preview-kind-gold.png",
        "counts.json (gold)",
    ] {
        assert!(err.contains(name), "{err}");
    }
}

#[test]
fn mirrored_refill_preflight_checks_native_anchor_size_and_contrast() {
    use std::{fs, path::Path};

    fn pattern(path: &Path, width: u32, height: u32, low: u8, high: u8) {
        let mut encoder = png::Encoder::new(fs::File::create(path).unwrap(), width, height);
        encoder.set_color(png::ColorType::Grayscale);
        let pixels: Vec<_> = (0..width * height)
            .map(|offset| if offset % 2 == 0 { low } else { high })
            .collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
    }

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let q = parse(
        "version: 1
quest: pages
mirrored: true
party: p
runs: 1
support: {max_refreshes: 0}
turns: [{wave: 1, actions: []}]
ap_cost: 40
apples: [{type: gold, limit: 1}, {type: blue, limit: 1}]",
    )
    .unwrap();
    let cat = fgo::catalog::Catalog {
        templates: root.into(),
        ..Default::default()
    };
    fs::write(
        root.join("preview.json"),
        r#"{"size":[868,440],"viewport":[98,39,697,392]}"#,
    )
    .unwrap();
    fs::write(
        root.join("counts.json"),
        r#"{"ap":[0.52,0.1,0.07,0.05],"bronze":[0.64,0.60,0.08,0.04],"silver":[0.64,0.20,0.08,0.04],"blue":[0.63,0.41,0.07,0.05],"gold":[0.63,0.37,0.07,0.05]}"#,
    )
    .unwrap();
    for key in [
        "preview-support",
        "preview-party",
        "preview-start",
        "preview-cards",
        "preview-hud",
        "preview-turn-1",
        "preview-wave-1",
        "preview-attack",
        "preview-master",
        "preview-menu",
        "preview-master-cooldown",
        "selected-1",
        "selected-2",
        "preview-refill-top",
        "preview-refill-list",
        "preview-refill-bottom",
        "preview-fruit-dialog",
        "preview-fruit-amount",
        "item-bronze",
        "item-silver",
        "item-gold",
        "item-blue",
        "preview-kind-blue",
        "preview-kind-gold",
        "confirm-gold-one",
        "confirm-blue-one",
        "confirm-ok",
    ] {
        pattern(&root.join(format!("{key}.png")), 16, 16, 0, 255);
    }
    cat.preflight(&q).unwrap();

    let mut quartz = q.clone();
    quartz.allow_quartz = true;
    quartz.confirm_departure = true;
    quartz.apples.push(fgo::config::Apple {
        kind: fgo::config::Fruit::Quartz,
        limit: 1,
        batch_max: None,
    });
    let error = cat.preflight(&quartz).unwrap_err().to_string();
    for name in ["item-quartz", "confirm-quartz-one", "preview-kind-quartz"] {
        assert!(error.contains(name), "{error}");
        pattern(&root.join(format!("{name}.png")), 16, 16, 0, 255);
    }
    let mut counts: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("counts.json")).unwrap()).unwrap();
    counts["quartz"] = counts["gold"].clone();
    fs::write(root.join("counts.json"), counts.to_string()).unwrap();
    assert!(
        cat.preflight(&quartz)
            .unwrap_err()
            .to_string()
            .contains("counts.json (quartz)")
    );
    counts["quartz"] = serde_json::json!([0.61, 0.17, 0.07, 0.055]);
    fs::write(root.join("counts.json"), counts.to_string()).unwrap();
    cat.preflight(&quartz).unwrap();

    for (key, width, height, low, high) in [
        ("item-blue", 185, 69, 0, 255),
        ("preview-kind-gold", 193, 80, 0, 255),
        ("preview-refill-bottom", 31, 174, 0, 255),
        ("confirm-ok", 148, 44, 0, 255),
        ("item-gold", 16, 16, 90, 104),
    ] {
        let path = root.join(format!("{key}.png"));
        pattern(&path, width, height, low, high);
        let error = cat.preflight(&q).unwrap_err().to_string();
        assert!(error.contains(&format!("{key}.png")), "{error}");
        pattern(&path, 16, 16, 0, 255);
    }

    let normal = root.join("preview-kind-gold.png");
    let doubled = root.join("preview-kind-gold-2x.png");
    fs::remove_file(&normal).unwrap();
    pattern(&doubled, 193, 80, 0, 255);
    let error = cat.preflight(&q).unwrap_err().to_string();
    assert!(error.contains("preview-kind-gold-2x.png"), "{error}");

    pattern(&doubled, 192, 80, 0, 255);
    cat.preflight(&q).unwrap();
    pattern(&normal, 193, 80, 0, 255);
    cat.preflight(&q).unwrap();
}

#[test]
fn similarity_yaml_rejects_out_of_range_and_obsolete_keys() {
    let yaml = "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\nturns: [{wave: 1, actions: []}]\n";
    use fgo::config::parse;
    for bad in [
        "{minimum: 0}",
        "{mlb: 101}",
        "{stage_counter: -1}",
        "{np_card_detection: 98.5}",
        "{np_card_type: '99'}",
        "{min_similarity: 95}",
        "{stage_counter_similarity: 99}",
        "{card_type_similarity: 95}",
        "{np_card_detection_similarity: 90}",
    ] {
        assert!(parse(&format!("{yaml}similarity: {bad}")).is_err(), "{bad}");
    }
    assert!(parse(&format!("{yaml}minimumSimilarity: 95")).is_err());
    assert!(parse(&format!("{yaml}mlb_similarity: 90")).is_err());
    assert!(parse(&format!("{yaml}similarity: {{minimum: 1, mlb: 100, stage_counter: 99, np_card_type: 99, np_card_detection: 92}}")).is_ok());
    assert!(
        parse(&format!(
            "{}similarity: {{np_card_type: 99}}",
            yaml.replace("mirrored: true", "mirrored: false")
        ))
        .is_err()
    );
}

#[test]
fn an_explicit_np_color_floor_requires_registered_color_evidence() {
    use fgo::{catalog::Catalog, config::parse};
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("preview.json"), "{}").unwrap();
    let q = parse("version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\nturns: [{wave: 1, actions: []}]\nsimilarity: {np_card_type: 99}").unwrap();
    let catalog = Catalog {
        templates: temp.path().into(),
        ..Default::default()
    };
    assert!(
        catalog
            .preflight(&q)
            .unwrap_err()
            .to_string()
            .contains("similarity.np_card_type")
    );
    std::fs::write(temp.path().join("np-2-arts.png"), "not a PNG").unwrap();
    let reason = catalog.preflight(&q).unwrap_err().to_string();
    assert!(reason.contains("np-2-arts.png"), "{reason}");
}

#[test]
fn route_min_level_sets_the_support_cutoff_when_all_routes_require_it() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    std::fs::write(
        root.join("catalog.json"),
        r#"{"servants":{"インドラ":["神の雷"]},"parties":{"p":"p.png"}}"#,
    )
    .unwrap();
    std::fs::write(root.join("p.png"), b"image").unwrap();

    let with_support = |support: &str| {
        let yaml = format!(
            "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nconfirm_departure: true\n{support}\nturns: [{{wave: 1, actions: []}}]\n"
        );
        let q = parse(&yaml).unwrap();
        resolve(&q, root).unwrap().min_level
    };

    assert_eq!(
        with_support(
            "support:\n  servant: インドラ\n  routes:\n    - {label: a, min_level: 120, min_np_level: 5}\n    - {label: b, min_level: 120, min_np_level: 2}"
        ),
        Some(120)
    );
    assert_eq!(
        with_support(
            "support:\n  servant: インドラ\n  routes:\n    - {label: a, min_level: 120, min_np_level: 5}\n    - {label: b, min_level: 100, min_np_level: 5}"
        ),
        Some(100)
    );
    assert_eq!(
        with_support(
            "support:\n  servant: インドラ\n  min_level: 110\n  routes:\n    - {label: a, min_level: 120, min_np_level: 5}"
        ),
        Some(120)
    );
    assert_eq!(
        with_support(
            "support:\n  servant: インドラ\n  routes:\n    - {label: a, min_level: 1, min_np_level: 1}"
        ),
        None
    );
}
