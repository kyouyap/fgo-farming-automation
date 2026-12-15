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
        ("a4,#,o2", "byte 6: command spells"),
        ("a4,#,b(12)4", "byte 7: multiple skill targets"),
        ("b[Ch2B]", "byte 2: skill choices"),
        ("cM4", "byte 2: skill choices"),
        ("a7", "byte 2: skill choices"),
        ("cK", "byte 2: skill choices"),
        ("jU", "byte 2: skill choices"),
        ("a4,#,t0", "byte 7: enemy slot"),
        ("x2", "byte 3: reserve slot"),
        ("x42", "byte 2: front slot"),
        ("n", "byte 2: cards before NP"),
        ("n3", "byte 2: cards before NP"),
        ("t", "byte 2: enemy slot"),
        ("a4x11", "byte 3: skills, enemy targets and swaps"),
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
