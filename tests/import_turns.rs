use std::{path::Path, process::Command};

fn cli(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fgo"));
    command.current_dir(directory);
    command
}

#[test]
fn imported_turns_pass_quest_check_with_exact_actions_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let output = cli(dir.path())
        .args(["import-turns", "t2a3e1i2j2kn164,0,#,x23c34,#,,g15"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert!(output.stderr.is_empty());
    let fragment = String::from_utf8(output.stdout).unwrap();
    let expected = r#"
turns:
  - wave: 1
    actions:
      - enemy_target: 2
      - skill: {servant: 1, slot: 1, target: 3}
      - skill: {servant: 2, slot: 2, target: 1}
      - skill: {servant: 3, slot: 3, target: 2}
      - master_skill: {slot: 1, target: 2}
      - master_skill: {slot: 2}
      - np: 3
      - np: 1
    cards_before_np: 1
  - wave: 1
    actions: []
  - wave: 2
    actions:
      - master_skill: {slot: 3, order_change: {front: 2, back: 6}}
      - skill: {servant: 1, slot: 3, target: 3}
      - np: 1
  - wave: 3
    actions: []
  - wave: 3
    actions:
      - skill: {servant: 3, slot: 1, target: 1}
      - np: 2
"#;
    let mapping = |yaml| serde_yaml_ng::from_str::<serde_yaml_ng::Value>(yaml).unwrap();
    assert_eq!(mapping(&fragment), mapping(expected));

    let quest = dir.path().join("quest.yaml");
    std::fs::write(
        &quest,
        format!("version: 1\nquest: fixture\nparty: test\nruns: 1\nsupport: {{}}\n{fragment}"),
    )
    .unwrap();
    let output = cli(dir.path())
        .args(["check", "--yaml-only"])
        .arg(quest)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("設定したターン数 5"));
    assert!(!dir.path().join(".local").exists());
}

#[test]
fn explicit_and_implicit_empty_fga_turns_produce_one_no_np_turn_each() {
    let dir = tempfile::tempdir().unwrap();
    let import = |input| {
        let output = cli(dir.path())
            .args(["import-turns", input])
            .output()
            .unwrap();
        assert!(output.status.success(), "{:?}", output);
        serde_yaml_ng::from_slice::<serde_yaml_ng::Value>(&output.stdout).unwrap()
    };
    assert_eq!(import(""), import("0"));
    let fragment = import("l3,,#,0,");
    let turns = fragment["turns"].as_sequence().unwrap();
    assert_eq!(turns.len(), 4);
    assert_eq!(
        turns[0]["actions"][0]["master_skill"]["slot"].as_u64(),
        Some(3)
    );
    assert_eq!(
        turns[0]["actions"][0]["master_skill"]["target"].as_u64(),
        Some(3)
    );
    for (turn, wave) in turns[1..].iter().zip([1, 2, 2]) {
        assert_eq!(turn["wave"].as_u64(), Some(wave));
        assert!(turn["actions"].as_sequence().unwrap().is_empty());
    }
}

#[test]
fn malformed_and_unsupported_input_never_emits_partial_yaml() {
    let dir = tempfile::tempdir().unwrap();
    let overflow = ",#,".repeat(255);
    for (input, error) in [
        ("a4,#,o4", "command spell target"),
        ("a4,#,b(1q)4", "byte 9: invalid skill target"),
        ("b()", "byte 3: empty skill target sequence"),
        ("b(12", "byte 5: unclosed skill target sequence"),
        ("b[Ch3B", "byte 2: unclosed bracketed skill choice"),
        ("b[Ch2C]", "byte 2: unknown bracketed skill choice"),
        ("b(1[Ch3B])2", "unknown code"),
        (
            "j(12)",
            "byte 2: a target sequence must follow a servant skill",
        ),
        ("jM4", "byte 2: skill choices"),
        ("a4,#,t0", "byte 7: enemy slot"),
        ("x2", "byte 3: reserve slot"),
        ("x42", "byte 2: front slot"),
        ("n", "byte 2: cards before NP"),
        ("n3", "byte 2: cards before NP"),
        ("t", "byte 2: enemy slot"),
        ("a4x11", "byte 3: skills, enemy targets and swaps"),
        ("4o1", "byte 2: skills, enemy targets and swaps"),
        ("o1", "byte 1: command spell requires"),
        ("o1a4", "byte 1: command spell requires"),
        ("o15", "byte 1: command spell requires"),
        ("o14,o25", "byte 5: only one command spell"),
        ("o14,#,o36", "byte 7: only one command spell"),
        ("o1n14", "byte 1: command spell requires"),
        ("a44", "byte 3: repeated NP slot"),
        ("n1n14", "byte 3: repeated cards-before-NP"),
        ("n245", "byte 1: cards before NP require"),
        ("an1", "byte 2: cards before NP require"),
        ("a4,#", "byte 4: unknown code"),
        ("a4\n", "byte 3: unknown code"),
        ("a4,é", "byte 4: unknown code"),
        ("q", "byte 1: unknown code"),
        (&overflow, "more than 255 waves"),
    ] {
        let output = cli(dir.path())
            .args(["import-turns", input])
            .output()
            .unwrap();
        assert!(!output.status.success(), "{input:?}");
        assert!(output.stdout.is_empty(), "{input:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(error), "{input:?}: {stderr}");
    }
    assert!(!dir.path().join(".local").exists());
}

#[test]
fn fga_targets_and_choices_round_trip_once_each_in_original_order() {
    let dir = tempfile::tempdir().unwrap();
    let output = cli(dir.path())
        .args([
            "import-turns",
            "a(1[Ch3B]3)b7c8dKeUf[Ch2A],g([Ch2B]2),#,h(13)i[Ch3C]",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let fragment: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&output.stdout).unwrap();
    let turns = fragment["turns"].as_sequence().unwrap();
    assert_eq!(turns.len(), 3);
    let check = |turn: usize, action: usize, expected: &str| {
        let actual = &turns[turn]["actions"][action]["skill_choice"]["choices"];
        assert_eq!(
            actual,
            &serde_yaml_ng::from_str::<serde_yaml_ng::Value>(expected).unwrap()
        );
    };
    check(
        0,
        0,
        "[{dialog: w1-t1-a1-step1, target: 1}, {dialog: w1-t1-a1-step2, option: 2, option_count: 3}, {dialog: w1-t1-a1-step3, target: 3}]",
    );
    check(0, 1, "[{dialog: single-target-two, side: left}]");
    check(0, 2, "[{dialog: single-target-two, side: right}]");
    check(
        0,
        3,
        "[{dialog: w1-t1-a4-step1, option: 1, option_count: 2}]",
    );
    check(
        0,
        4,
        "[{dialog: w1-t1-a5-step1, option: 2, option_count: 2}]",
    );
    check(
        0,
        5,
        "[{dialog: w1-t1-a6-step1, option: 1, option_count: 2}]",
    );
    check(
        1,
        0,
        "[{dialog: w1-t2-a1-step1, option: 2, option_count: 2}, {dialog: w1-t2-a1-step2, target: 2}]",
    );
    check(
        2,
        0,
        "[{dialog: w2-t1-a1-step1, target: 1}, {dialog: w2-t1-a1-step2, target: 3}]",
    );
    check(
        2,
        1,
        "[{dialog: w2-t1-a2-step1, option: 3, option_count: 3}]",
    );
}

#[test]
fn imported_sequence_requires_matching_registered_dialog_specs() {
    let dir = tempfile::tempdir().unwrap();
    let output = cli(dir.path())
        .args(["import-turns", "a(1[Ch3B]3)4"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let fragment = String::from_utf8(output.stdout).unwrap();
    let quest = dir.path().join("quest.yaml");
    let header = "version: 1\nquest: fixture\nparty: test\nruns: 1\nmirrored: true\nsupport: {}\n";
    let check = |dialogs: &str| {
        std::fs::write(&quest, format!("{header}{dialogs}{fragment}")).unwrap();
        cli(dir.path())
            .args(["check", "--yaml-only"])
            .arg(&quest)
            .output()
            .unwrap()
    };
    let missing = check("");
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("w1-t1-a1-step1"));
    let dialogs = r#"skill_choice_dialogs:
  w1-t1-a1-step1: {title: [10, 10, 30, 10], targets: {1: [110, 205, 32, 12]}}
  w1-t1-a1-step2: {title: [100, 10, 30, 10], options: [[100, 205, 32, 12], [220, 205, 32, 12], [400, 205, 32, 12]]}
  w1-t1-a1-step3: {title: [200, 10, 30, 10], targets: {3: [410, 205, 32, 12]}}
"#;
    let wrong_count = check(&dialogs.replace(", [400, 205, 32, 12]", ""));
    assert!(!wrong_count.status.success());
    assert!(String::from_utf8_lossy(&wrong_count.stderr).contains("w1-t1-a1-step2"));
    let wrong_slot = check(&dialogs.replace("targets: {3:", "targets: {2:"));
    assert!(!wrong_slot.status.success());
    assert!(String::from_utf8_lossy(&wrong_slot.stderr).contains("w1-t1-a1-step3"));
    let correct = check(dialogs);
    assert!(correct.status.success(), "{correct:?}");
    assert!(!dir.path().join(".local").exists());
}

#[test]
fn fga_transform_uses_the_correct_servant_and_requires_form_registration() {
    let dir = tempfile::tempdir().unwrap();
    let output = cli(dir.path())
        .args(["import-turns", "cMfMiM6"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let fragment = String::from_utf8(output.stdout).unwrap();
    let actions: serde_yaml_ng::Value = serde_yaml_ng::from_str(&fragment).unwrap();
    for i in 0..3 {
        let transform = &actions["turns"][0]["actions"][i]["transform"];
        assert_eq!(transform["servant"].as_u64(), Some(i as u64 + 1));
        assert_eq!(transform["slot"].as_u64(), Some(3));
    }
    assert_eq!(actions["turns"][0]["actions"][3]["np"].as_u64(), Some(3));
    assert!(
        fgo::config::parse(&format!(
            "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {{}}\n{fragment}"
        ))
        .is_err()
    );
}

#[test]
fn master_special_target_imports_exactly_one_dialog() {
    let dir = tempfile::tempdir().unwrap();
    let out = cli(dir.path())
        .args(["import-turns", "jUk[Ch3A]l7"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let parsed: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&out.stdout).unwrap();
    for (i, (option, count)) in [(2, 2), (1, 3)].into_iter().enumerate() {
        let action = &parsed["turns"][0]["actions"][i]["master_skill"];
        assert_eq!(action["slot"].as_u64(), Some(1 + i as u64));
        assert_eq!(action["choice"]["option"].as_u64(), Some(option));
        assert_eq!(action["choice"]["option_count"].as_u64(), Some(count));
        assert_eq!(
            action["choice"]["dialog"],
            format!("w1-t1-a{}-step1", i + 1)
        );
    }
    let left = &parsed["turns"][0]["actions"][2]["master_skill"];
    assert_eq!(left["slot"].as_u64(), Some(3));
    assert_eq!(left["choice"]["dialog"], "single-target-two");
    assert_eq!(left["choice"]["side"], "left");
    assert!(left["choice"]["option"].is_null());
}

#[test]
fn imported_left_and_right_share_one_ally_dialog_and_reject_option_layouts() {
    let dir = tempfile::tempdir().unwrap();
    let output = cli(dir.path())
        .args(["import-turns", "a7b8j7k8,c(7[Ch3B])"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let fragment = String::from_utf8(output.stdout).unwrap();
    let base = "version: 1\nquest: fixture\nparty: test\nruns: 1\nmirrored: true\nsupport: {}\n";
    let dialogs = r#"skill_choice_dialogs:
  single-target-two: {title: [200,110,32,12], two_targets: [[240,205,32,12], [430,205,32,12]]}
  w1-t2-a1-step1: {title: [220,110,32,12], two_targets: [[245,207,32,12], [433,207,32,12]]}
  w1-t2-a1-step2: {title: [200,110,32,12], options: [[160,205,32,12], [330,205,32,12], [500,205,32,12]]}
"#;
    assert!(fgo::config::parse(&format!("{base}{dialogs}{fragment}")).is_ok());
    assert!(
        fgo::config::parse(&format!(
            "{base}{}{fragment}",
            dialogs.replace("two_targets:", "options:")
        ))
        .is_err()
    );
    assert!(
        fgo::config::parse(&format!(
            "{base}{}{fragment}",
            dialogs.replace(
                "[[240,205,32,12], [430,205,32,12]]",
                "[[430,205,32,12], [240,205,32,12]]"
            )
        ))
        .is_err()
    );
}

#[test]
fn fga_form_marker_does_not_add_a_dialog_or_shift_choice_indices() {
    let dir = tempfile::tempdir().unwrap();
    for sequence in ["c(M1[Ch2A])", "c(1M[Ch2A])", "c(1[Ch2A]M)"] {
        let out = cli(dir.path())
            .args(["import-turns", sequence])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let doc: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&out.stdout).unwrap();
        let cast = &doc["turns"][0]["actions"][0]["skill_choice"];
        assert_eq!(cast["transform"].as_bool(), Some(true));
        assert_eq!(cast["choices"].as_sequence().unwrap().len(), 2);
        assert_eq!(cast["choices"][1]["dialog"], "w1-t1-a1-step2");
    }
    let out = cli(dir.path())
        .args(["import-turns", "c(MM)"])
        .output()
        .unwrap();
    assert!(!out.status.success() && out.stdout.is_empty());
}
