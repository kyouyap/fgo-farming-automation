use fgo::{
    Decision, Intent,
    config::parse,
    journal::{Event, Journal},
    runner::Runner,
    vision::{Observation, Row},
};
use std::{path::Path, time::Duration};

fn frame(id: u64, screen: &str) -> Observation {
    Observation {
        id,
        screen: screen.into(),
        party_ok: true,
        rows: vec![Row {
            y: 0.4,
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn gui_generated_reward_limits_stop_only_for_the_enabled_threshold() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let dir = tempfile::tempdir().unwrap();
    let settings = "version: 1\nquest: rewards\nparty: p\nruns: 3\nsupport: {}\nturns: [{wave: 1, actions: []}]\n";
    for (material_cap, ce_cap, dust, proof, ce, should_stop) in [
        (Some(5), None, 2, 3, 0, true),
        (Some(5), None, 2, 2, 0, false),
        (None, Some(1), 2, 3, 1, true),
        (None, Some(1), 2, 3, 0, false),
        (None, None, 2, 3, 1, false),
    ] {
        let request = serde_json::json!({
            "source": "gui",
            "base_yaml": "loot: { templates: { dust: [1, 2], proof: [1, 2, 3] }, stop_at: { proof: 1 }, save_png: true }",
            "materials": ["Dust", "Proof"],
            "material_limit": material_cap,
            "ce_limit": ce_cap,
            "save_png": false,
            "unmodified": false
        });
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fgo"))
            .current_dir(dir.path())
            .arg("fga-loot-policy")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        cmd.stdin
            .take()
            .unwrap()
            .write_all(request.to_string().as_bytes())
            .unwrap();
        let output = cmd.wait_with_output().unwrap();
        assert!(output.status.success(), "{:?}", output);
        let policy = String::from_utf8(output.stdout).unwrap();
        let q = parse(&format!("{settings}{policy}")).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let mut journal = Journal::open(tmp.path()).unwrap();
        let run = journal.start(Path::new("quest"), "digest").unwrap();
        let id = run.id.clone();
        journal.apply(&id, Event::Depart).unwrap();
        let run = journal.apply(&id, Event::Victory).unwrap();
        let mut runner = Runner::new(q, run, None);
        let mut loot = frame(1, "loot");
        loot.loot = Some([("dust".into(), dust), ("proof".into(), proof)].into());
        if ce_cap.is_some() && ce > 0 {
            loot.loot
                .as_mut()
                .unwrap()
                .insert("five_star_ce".into(), ce);
        }
        runner.resume_results(&loot).unwrap();
        assert_eq!(
            runner.step(&loot, Duration::ZERO, &mut journal).unwrap(),
            if should_stop {
                Decision::Done
            } else {
                Decision::Act(Intent::Loot)
            }
        );
        if !should_stop {
            assert_eq!(
                runner
                    .step(&frame(2, "repeat"), Duration::ZERO, &mut journal)
                    .unwrap(),
                Decision::Act(Intent::Repeat)
            );
        }
        let saved = journal.get(&id).unwrap();
        assert_eq!(saved.wins, 1);
        assert_eq!(saved.loot["proof"], u64::from(proof));
        assert_eq!(saved.finished, should_stop);
    }
}
