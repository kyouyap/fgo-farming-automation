use fgo::config::*;
const EX: &str = include_str!("../examples/quest.yaml");
#[test]
fn example_defaults() {
    let q = parse(EX).unwrap();
    assert_eq!(q.turns.len(), 3);
    assert_eq!(q.support.min_skills, [Some(10), Some(10), Some(8)]);
    let q=parse("version: 1\nquest: x\nparty: p\nruns: 2\nsupport: {}\nturns: [{wave: 1, actions: []}, {wave: 1, actions: []}]").unwrap();
    assert_eq!(q.support.max_refreshes, 3);
    assert!(q.apples.is_empty());
    assert_eq!(
        q.card_priority,
        Priority::Colors([Color::Arts, Color::Buster, Color::Quick])
    );
}
#[test]
fn reject_invalid() {
    for (a, b) in [
        ("version: 1", "version: 1\nversion: 1"),
        ("quest:", "z:"),
        ("party: 周回編成A", ""),
        ("unlimited", "0"),
        ("bronze", "gold"),
        ("limit: 10", "limit: -1"),
        ("bronze", "rainbow"),
        ("wave: 2", "wave: 4"),
        ("wave: 2", "wave: 1"),
        ("target: 1", "target: 4"),
        ("np: 1", "np: 1\n      - np: 1"),
        ("np: 1", "np: 1\n      - skill: {servant: 1, slot: 1}"),
        ("Buster", "Arts"),
        ("10, 10, 8", "0, 10, 8"),
        ("max_turns: 1", "max_turns: 0"),
        ("slot: 1", "slot: 1, slot: 2"),
        (
            "np: 1",
            "np: 1\n      - np: 2\n      - np: 3\n      - np: 1",
        ),
    ] {
        assert!(parse(&EX.replace(a, b)).is_err(), "{b}");
    }
}

#[test]
fn grand_support_ranges_and_dependencies() {
    let with = |opts: &str| {
        parse(&EX.replace(
            "support:",
            &format!("support:\n  {}", opts.replace('\n', "\n  ")),
        ))
    };
    assert!(with("grand: true\nmin_class_score: 62\nmin_grand_score: 16\nmin_np_level: 5\nmin_level: 120\nrequire_bond_np50: true").is_ok());
    assert!(with("min_np_level: 1\nmin_class_score: 0").is_ok());
    for bad in [
        "min_np_level: 0",
        "min_np_level: 6",
        "min_level: 0",
        "min_level: 121",
        "min_class_score: 63",
        "grand: true\nmin_grand_score: 17",
        "min_grand_score: 1",
        "require_bond_np50: true",
        "reward_ce: reward",
        "grand: true\nreward_mlb: true",
    ] {
        assert!(with(bad).is_err(), "{bad}");
    }
    for option in ["min_level: 100", "min_np_level: 5"] {
        assert!(parse(&EX.replace("servant: アルトリア・キャスター", option)).is_ok());
    }
}

#[test]
fn battle_actions_validate_slots_and_order() {
    let parse_actions = |a: &str| {
        parse(&format!(
            "version: 1\nquest: q\nparty: p\nruns: 1\nsupport: {{}}\nturns: [{{wave: 1, actions: [{a}]}}]"
        ))
    };
    for valid in [
        "{enemy_target: 2}, {master_skill: {slot: 1}}, {np: 3}, {np: 1}",
        "{master_skill: {slot: 3, target: 1}}, {enemy_target: 6}",
    ] {
        assert!(parse_actions(valid).is_ok(), "{valid}");
    }
    for bad in [
        "{enemy_target: 0}",
        "{enemy_target: 7}",
        "{master_skill: {slot: 0}}",
        "{master_skill: {slot: 4}}",
        "{master_skill: {slot: 2, target: 4}}",
        "{master_skill: {slot: 2, servant: 1}}",
        "{np: 1}, {enemy_target: 2}",
        "{np: 1}, {master_skill: {slot: 2}}",
        "{master_skill: {slot: 1}, enemy_target: 2}",
    ] {
        assert!(parse_actions(bad).is_err(), "{bad}");
    }
}

#[test]
fn route_changes_only_the_opening_actions_and_keeps_later_waves() {
    let yaml = include_str!("../examples/lancer-vi.yaml").replace(
        "\nsupport:",
        "\n  - wave: 2\n    actions: [{np: 2}]\nsupport:",
    );
    let quest = parse(&yaml).unwrap();
    let variant = quest.battle_variant(1).unwrap();
    assert_eq!(variant.turns.len(), 2);
    assert_eq!(variant.turns[1].wave, 2);
    assert!(matches!(
        variant.turns[1].actions[..],
        [fgo::config::Action::Np { np: 2 }]
    ));
}

#[test]
fn rejects_unknown_chain_and_duplicate_preferences() {
    let input = include_str!("../examples/multiwave.yaml");
    for yaml in [
        input.replace("[Arts, Mighty]", "[Arts, Arts]"),
        input.replace("[Arts, Mighty]", "[Arts, Blue]"),
        input.replace("[Buster, Arts, Quick]", "[Arts, Arts, Quick]"),
    ] {
        assert!(parse(&yaml).is_err());
    }
}

#[test]
fn rejects_invalid_wave_card_rules_and_np_position() {
    let config =
        |fields: &str| format!("version: 1\nquest: q\nparty: p\nruns: 1\nsupport: {{}}\n{fields}");
    let np = "turns: [{wave: 1, actions: [{np: 2}]}]";
    for wave_cards in [
        "0: {card_priority: [Arts, Buster, Quick]}",
        "2: {card_priority: [Arts, Buster, Quick]}",
        "1: {card_priority: [Arts, Arts, Quick]}",
        "1: {chain_priority: [Arts, Arts]}",
    ] {
        assert!(parse(&config(&format!("wave_cards: {{{wave_cards}}}\n{np}"))).is_err());
    }
    for turn in [
        "{wave: 1, cards_before_np: 1, actions: []}",
        "{wave: 1, cards_before_np: 2, actions: [{np: 1}, {np: 2}]}",
        "{wave: 1, cards_before_np: 3, actions: [{np: 1}]}",
        "{wave: 1, actions: [], if_enemies_remain: {max_turns: 1, chain_priority: [Mighty, Mighty]}}",
    ] {
        assert!(
            parse(&config(&format!("turns: [{turn}]"))).is_err(),
            "{turn}"
        );
    }
    let valid = "wave_cards: {1: {chain_priority: [Mighty]}}\nturns: [{wave: 1, chain_priority: [Brave, Arts], cards_before_np: 2, actions: [{np: 1}]}]";
    let q = parse(&config(valid)).unwrap();
    assert_eq!(
        q.turns[0].chain_priority,
        Some(vec![Chain::Brave, Chain::Arts])
    );
}

#[test]
fn rejects_np_position_that_cannot_fit_support_route() {
    let yaml = include_str!("../examples/lancer-vi.yaml")
        .replace("  - wave: 1\n", "  - wave: 1\n    cards_before_np: 2\n")
        .replace("      - np: 3\n      - np: 1", "      - np: 1");
    assert!(parse(&yaml).is_err());
}

#[test]
fn first_fallback_requires_mirroring_and_cannot_replace_a_battle_route() {
    let fallback = EX.replace("support:", "support:\n  fallback: first");
    assert!(parse(&fallback.replace("mirrored: true\n", "")).is_err());
    assert!(parse(&fallback.replace("support:", "support:\n  mode: manual")).is_err());
    let with_routes = include_str!("../examples/lancer-vi.yaml")
        .replace("support:", "support:\n  fallback: first");
    assert!(parse(&with_routes).is_err());
    assert!(parse(&with_routes.replace("fallback: first", "fallback: manual")).is_ok());
    let mirrored = fallback.replace("version: 1", "version: 1\nmirrored: true\nap_cost: 40");
    assert!(parse(&mirrored).is_ok());
}

#[test]
fn support_images_require_consistent_slots() {
    let quest = |images: &str| {
        format!(
            "version: 1\nquest: q\nparty: p\nmirrored: true\nruns: 1\nsupport: {{images: {{{images}}}}}\nturns: [{{wave: 1, actions: []}}]"
        )
    };
    let valid =
        quest("portrait: group, grand_ce1: one, grand_ce2: two, grand_ce3: three, player: friend");
    assert!(parse(&valid).is_ok());
    assert!(parse(&valid.replace("mirrored: true", "mirrored: false")).is_ok());
    for bad in [
        "portrait: ''",
        "portrait: a, portrait: b",
        "grand_ce2: a, normal_ce: b",
        "unknown: any",
    ] {
        assert!(parse(&quest(bad)).is_err(), "{bad}");
    }
}

#[test]
fn owner_priority_requires_distinct_mirrored_field_slots() {
    let mirrored = include_str!("../examples/lancer-vi.yaml");
    assert_eq!(
        parse(&format!("{mirrored}\ncard_owner_priority: [3, 1]\n"))
            .unwrap()
            .card_owner_priority,
        vec![3, 1]
    );
    for invalid in ["[3, 3]", "[0, 2]", "[1, 4]"] {
        let yaml = format!("{mirrored}\ncard_owner_priority: {invalid}\n");
        assert!(
            parse(&yaml)
                .unwrap_err()
                .to_string()
                .contains("card_owner_priority")
        );
    }
    let standard = include_str!("../examples/quest.yaml");
    assert!(parse(&format!("{standard}\ncard_owner_priority: [1]\n")).is_err());
}

#[test]
fn recording_window_requires_opt_in_and_rejects_unsupported_values() {
    let yaml =
        "version: 1\nquest: q\nparty: p\nruns: 1\nsupport: {}\nturns: [{wave: 1, actions: []}]\n";
    for window in ["first", "latest"] {
        assert!(
            parse(&format!(
                "{yaml}record_screen: true\nrecord_window: {window}"
            ))
            .is_ok()
        );
        assert!(parse(&format!("{yaml}record_window: {window}")).is_err());
    }
    assert!(
        parse(&format!(
            "{yaml}record_screen: true\nrecord_window: forever"
        ))
        .is_err()
    );
    assert!(parse(&format!("{yaml}record_screen: true\nrecord_scope: run")).is_ok());
    assert!(parse(&format!("{yaml}record_scope: run")).is_err());
    assert!(
        parse(&format!(
            "{yaml}record_screen: true\nrecord_window: latest\nrecord_scope: run"
        ))
        .is_err()
    );
    assert!(
        parse(&format!(
            "{yaml}record_screen: true\nrecord_scope: everywhere"
        ))
        .is_err()
    );
}
