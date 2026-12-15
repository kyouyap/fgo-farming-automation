#[path = "common/dialog_frames.rs"]
mod dialog_frames;
use dialog_frames::*;
use fgo::{
    Decision::*,
    Intent::{Attack, CommandSpell},
    catalog::resolve,
    command_spell::{Evidence, Stage::*},
    config::parse,
    journal::{Event, Journal},
    mirror::guard,
    runner::Runner,
    vision::{Observation, Vision},
};
use std::{path::Path, time::Duration};
const YAML: &str = r#"
version: 1
quest: q
party: p
runs: 1
mirrored: true
confirm_departure: true
support: {}
turns: [{wave: 1, actions: [{command_spell_np: 2}, {np: 2}]}]
command_spell:
  limit: 1
  before_count: 3
  slot: 2
  open: {anchor: [4,20,32,12], proof: [4,50,32,12], button: [4,80,32,12]}
  charge: {anchor: [4,100,32,12], proof: [4,130,32,12], button: [4,160,32,12]}
  confirm: {anchor: [4,190,32,12], proof: [4,220,32,12], button: [4,250,32,12]}
  target: {anchor: [4,280,32,12], proof: [330,173,32,12], button: [330,240,32,12]}
  spent: {anchor: [4,50,32,12], proof: [280,300,32,12]}
"#;
fn frame(id: u64, stage: fgo::command_spell::Stage) -> Observation {
    let mut o:Observation=serde_json::from_str(r#"{"screen":"battle","wave":1,"turn":1,"master_open":false,"ready":[2],"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"window":1,"pixels":[868,440],"points_size":[868,440],"rect":[98,39,697,392]}}"#).unwrap();
    o.id = id;
    if !matches!(stage, Open | Spent) {
        o.screen = "command_spell".into();
    }
    o.spell = Some(Evidence {
        slot: 2,
        stage,
        button: (stage != Spent).then_some(if stage == Target {
            [346, 246]
        } else {
            [20, 80]
        }),
    });
    o
}
#[test]
fn spell_is_never_implicit_in_an_import() {
    let data = std::process::Command::new(env!("CARGO_BIN_EXE_fgo"))
        .args(["import-turns", "o25"])
        .output()
        .unwrap();
    assert!(data.status.success());
    assert!(
        String::from_utf8(data.stdout)
            .unwrap()
            .contains("command_spell_np: 2")
    );
    assert!(parse(YAML.split("\ncommand_spell:").next().unwrap()).is_err());
    for (a, b) in [
        ("runs: 1", "runs: 2"),
        ("limit: 1", "limit: 0"),
        ("limit: 1", "limit: 2"),
        ("slot: 2", "slot: 1"),
        ("confirm_departure: true", "confirm_departure: false"),
        ("mirrored: true", "mirrored: false"),
        ("proof: [4,50", "proof: [4,20"),
        ("button: [330,240", "button: [700,240"),
        ("button: [330,240", "button: [177,240"),
        ("proof: [330,173", "proof: [500,173"),
        ("before_count: 3", "before_count: 0"),
        ("{np: 2}", "{np: 3}"),
        ("{np: 2}", "{command_spell_np: 2}"),
    ] {
        assert!(parse(&YAML.replace(a, b)).is_err(), "{a}");
    }
}
#[test]
fn spell_rejects_the_detail_scan_before_it_can_interrupt_np_selection() {
    let details = r#"
servant_details:
  open: [[34,368,82,12],[207,368,82,12],[378,368,82,12]]
  identity: [300,40,82,12]
  close: [595,220,24,24]
  tab: [112,50,25,20]
  info: [112,50,25,20]
  face: [142,150]
"#;
    let spell = YAML.find("\ncommand_spell:").unwrap();
    let ordinary = YAML[..spell].replace("{command_spell_np: 2}, ", "") + details;
    assert!(parse(&ordinary).is_ok());
    let error = parse(&format!("{YAML}{details}")).unwrap_err();
    assert!(error.to_string().contains("servant_details"), "{error:#}");
}

fn setup(root: &Path) -> (Runner, Journal) {
    let mut j = Journal::open(root).unwrap();
    let run = j.start(Path::new("q"), "h").unwrap();
    let mut r = Runner::new(parse(YAML).unwrap(), run, None);
    r.record(&mut j, Event::Depart).unwrap();
    r.resume_turn_one(&frame(1, Open)).unwrap();
    (r, j)
}
#[test]
fn a_single_reservation_survives_delayed_dialogs_until_two_postconditions() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(tmp.path());
    for (i, (stage, expected)) in [
        (Open, Act(CommandSpell(Open, 2))),
        (Open, Wait),
        (Charge, Act(CommandSpell(Charge, 2))),
        (Charge, Wait),
        (Confirm, Act(CommandSpell(Confirm, 2))),
        (Confirm, Wait),
        (Target, Act(CommandSpell(Target, 2))),
        (Target, Wait),
        (Spent, Wait),
        (Spent, Act(Attack)),
    ]
    .into_iter()
    .enumerate()
    {
        let o = frame(i as u64 + 2, stage);
        assert_eq!(
            r.step(&o, Duration::ZERO, &mut j).unwrap(),
            expected,
            "{stage:?}"
        );
        assert_eq!(r.run.spell_slot, (i >= 4).then_some(2));
        assert!(!r.run.spell_verified);
        if let Act(intent) = expected {
            let mut newer = o.clone();
            newer.id += 1;
            let checked = guard(&o, &newer, intent).unwrap();
            newer.id += 1;
            newer.spell.as_mut().unwrap().slot = 3;
            assert!(checked.verify_latest(&newer).is_err());
        }
    }
    let mut cards = frame(12, Spent);
    cards.screen = "cards".into();
    cards.spell = None;
    cards.nps = vec![2];
    cards.cards = [Some(fgo::config::Color::Arts); 5];
    assert_eq!(
        r.step(&cards, Duration::ZERO, &mut j).unwrap(),
        Act(fgo::Intent::Np(2))
    );
    assert!(r.run.spell_verified);
    assert!(j.apply(&r.run.id, Event::ReserveSpell(2)).is_err());
}
#[test]
fn unconfirmed_spend_blocks_restart_replay_and_victory() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(tmp.path());
    for (i, stage) in [Open, Charge, Confirm].into_iter().enumerate() {
        r.step(&frame(i as u64 + 2, stage), Duration::ZERO, &mut j)
            .unwrap();
    }
    drop(j);
    let mut j = Journal::open(tmp.path()).unwrap();
    let run = j.get(&r.run.id).unwrap();
    assert_eq!(run.spell_slot, Some(2));
    assert!(j.apply(&run.id, Event::ReserveSpell(2)).is_err());
    assert!(j.apply(&run.id, Event::Victory).is_err());
    assert!(
        Runner::new(parse(YAML).unwrap(), run, None)
            .resume_turn_one(&frame(9, Open))
            .is_err()
    );
    let mut wrong = frame(6, Target);
    wrong.spell.as_mut().unwrap().slot = 3;
    assert!(matches!(
        r.step(&wrong, Duration::ZERO, &mut j).unwrap(),
        Stop(_)
    ));
    let mut win = frame(8, Spent);
    win.screen = "win".into();
    win.spell = None;
    let mut recovered = Runner::new(parse(YAML).unwrap(), j.get(&r.run.id).unwrap(), None);
    assert!(recovered.recover_results(&mut j, &win).is_err());
    assert!(j.get(&r.run.id).unwrap().active);
    assert!(j.resolve_battle(&r.run.id, 2, true).is_err());
    let closed = j.resolve_battle(&r.run.id, 1, true).unwrap();
    assert!(closed.finished && !closed.active && !closed.spell_verified);
    assert_eq!((closed.spell_slot, closed.wins), (Some(2), 1));
    assert!(j.resolve_battle(&r.run.id, 1, true).is_err());
    assert!(j.start(Path::new("other"), "other").is_ok());
}
fn with_choice() -> String {
    YAML.replace("turns:", "skill_choice_dialogs:\n  first: {title: [200,70,32,12], options: [[110,205,32,12],[410,205,32,12]]}\nturns:")
        .replace("[{command_spell_np: 2}", "[{skill_choice: {servant: 1, slot: 2, choices: [{dialog: first, option: 2}]}}, {command_spell_np: 2}")
}
#[test]
fn skill_choice_must_finish_before_opening_command_spell() {
    use fgo::{
        Intent::{SkillChoiceOpen, SkillChoicePick},
        vision::SkillChoiceObservation,
    };
    let tmp = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(tmp.path());
    r.q = parse(&with_choice()).unwrap();
    assert_eq!(
        r.step(&frame(2, Open), Duration::ZERO, &mut j).unwrap(),
        Act(SkillChoiceOpen(1, 2))
    );
    let mut modal = frame(3, Open);
    modal.screen = "skill_choice".into();
    modal.spell = None;
    modal.skill_choice = Some(SkillChoiceObservation {
        dialog: "first".into(),
        options: vec![[126, 211], [426, 211]],
    });
    assert_eq!(
        r.step(&modal, Duration::ZERO, &mut j).unwrap(),
        Act(SkillChoicePick("first".into(), 2))
    );
    assert_eq!(
        r.step(&frame(4, Open), Duration::ZERO, &mut j).unwrap(),
        Wait
    );
    let mut done = frame(5, Open);
    done.ready.clear();
    done.spent = vec![2];
    assert_eq!(
        r.step(&done, Duration::ZERO, &mut j).unwrap(),
        Act(CommandSpell(Open, 2))
    );
    modal.id = 6;
    assert!(matches!(
        r.step(&modal, Duration::ZERO, &mut j).unwrap(),
        Stop(_)
    ));
    assert_eq!(r.run.spell_slot, None);
}

#[test]
fn registered_confirmation_requires_separate_marks_pinned_to_the_same_slot() {
    let tmp = fixture();
    let q = parse(YAML).unwrap();
    let root = tmp.path();
    let mut confirm = vec![];
    let mut target = vec![];
    let mut n = 0;
    let p = q.command_spell.as_ref().unwrap();
    assert!(resolve(&q, root).is_err());
    for (key, panel) in [
        ("open", &p.open),
        ("charge", &p.charge),
        ("confirm", &p.confirm),
        ("target", &p.target),
        ("spent", &p.spent),
    ] {
        for (suffix, rect) in [
            ("anchor", Some(panel.anchor)),
            ("proof", panel.proof),
            ("button", panel.button),
        ] {
            let Some([x, y, _, _]) = rect else { continue };
            n += 1;
            let bytes = noise(n);
            std::fs::write(
                root.join(match (key, suffix) {
                    ("open", "proof") => "templates/spell-count-3.png".into(),
                    ("spent", "anchor") => "templates/spell-count-2.png".into(),
                    _ => format!("templates/spell-2-{key}-{suffix}.png"),
                }),
                png([32, 12], &bytes),
            )
            .unwrap();
            match key {
                "confirm" => confirm.push(([x, y], bytes)),
                "target" => target.push(([x, y], bytes)),
                _ => {}
            }
        }
    }
    let choices = [
        ([200, 70], noise(51)),
        ([110, 205], noise(52)),
        ([410, 205], noise(53)),
    ];
    for ((_, bytes), suffix) in choices.iter().zip(["title", "option-1", "option-2"]) {
        std::fs::write(
            root.join(format!("templates/skill-choice-first-{suffix}.png")),
            png([32, 12], bytes),
        )
        .unwrap();
    }
    let q = parse(&with_choice()).unwrap();
    let (cat, _dir) = resolve(&q, root).unwrap().pin(&q, root).unwrap();
    let mut vision = Vision::open().unwrap();
    let mix = vision
        .observe(
            &marked_frame(1, confirm.clone().into_iter().chain(choices.clone())),
            &cat,
        )
        .unwrap();
    assert!(mix.screen_overlap && mix.spell.is_none());
    let choice = vision
        .observe(&marked_frame(2, choices.into_iter()), &cat)
        .unwrap();
    assert_eq!(choice.screen, "skill_choice");
    assert!(choice.spell.is_none());
    let full = vision
        .observe(&marked_frame(1, confirm.clone().into_iter()), &cat)
        .unwrap();
    assert_eq!(
        full.spell.unwrap(),
        Evidence {
            stage: Confirm,
            slot: 2,
            button: Some([20, 256])
        }
    );
    let partial = vision
        .observe(&marked_frame(2, confirm.clone().into_iter().take(2)), &cat)
        .unwrap();
    assert!(partial.spell.is_none());
    let both = vision
        .observe(&marked_frame(3, confirm.into_iter().chain(target)), &cat)
        .unwrap();
    assert!(both.screen_overlap && both.spell.is_none());
}

#[test]
fn drive_rechecks_approval_and_capture_through_np_selection() {
    use fgo::{
        config::Quest,
        journal::Run,
        mirror::CheckedIntent,
        session::{
            Device,
            confirmation::{Kind, Outcome},
            drive,
            monitor_stop::Request,
        },
    };
    use std::sync::atomic::AtomicBool;
    struct Sim {
        mode: &'static str,
        id: u64,
        sent: usize,
        prompts: usize,
        after_attack: usize,
    }
    impl Device for Sim {
        fn observe(&mut self) -> anyhow::Result<Observation> {
            self.id += 1;
            anyhow::ensure!(self.id < 40);
            let mut o = frame(
                self.id,
                [Open, Charge, Confirm, Target, Spent, Spent][self.sent],
            );
            if self.sent == 2 && self.prompts == 1 && self.mode == "moved" {
                o.geometry.window = 88;
            }
            if self.sent == 5 {
                self.after_attack += 1;
                o.screen = "cards".into();
                o.spell = None;
                o.wave = None;
                o.turn = None;
                match self.mode {
                    "np_new_window" => o.geometry.window = 88,
                    "np_moved_window" => o.geometry.origin = [40, 20],
                    "np_new_calibration" => o.capture_origins.as_mut().unwrap().cards += 1,
                    "np_new_canvas" => o.mirror_canvas = Some([0, 0, 868, 440]),
                    "np_new_turn" if self.after_attack == 1 => {
                        o.screen = "battle".into();
                        o.wave = Some(1);
                        o.turn = Some(2);
                    }
                    _ => {}
                }
                o.nps = if self.mode == "late_np" && self.after_attack < 5 {
                    vec![]
                } else if self.mode == "too_late" && self.after_attack <= 5 {
                    vec![3]
                } else if self.mode == "wrong_np" {
                    vec![1]
                } else {
                    vec![2]
                };
                o.cards = [Some(fgo::config::Color::Arts); 5];
            }
            Ok(o)
        }
        fn confirm_input(
            &mut self,
            _: &Quest,
            run: &Run,
            kind: Kind,
            before: &Observation,
        ) -> anyhow::Result<Outcome> {
            assert_eq!(self.sent, 2);
            assert_eq!(run.spell_slot, None);
            assert_eq!(kind.command_spell_slot(), Some(2));
            assert_eq!(before.spell.as_ref().unwrap().stage, Confirm);
            self.prompts += 1;
            anyhow::ensure!(self.mode != "deny", "denied");
            Ok(Outcome::Approved)
        }
        fn send(&mut self, input: CheckedIntent) -> anyhow::Result<()> {
            assert_eq!(input.method(), "tap");
            self.sent += 1;
            anyhow::ensure!(!(self.sent == 3 && self.mode == "lost"), "lost");
            Ok(())
        }
        fn stop_request(&self) -> anyhow::Result<Option<Request>> {
            Ok(((self.prompts == 1 && self.mode == "stop")
                || (self.sent == 3 && self.mode == "stop_target"))
                .then_some(Request::AfterRun))
        }
        fn exhausted(&self) -> bool {
            self.sent == 6
        }
        fn pause(&mut self, _: Duration) {}
    }
    for (mode, sent) in [
        ("deny", 2),
        ("moved", 2),
        ("stop", 2),
        ("stop_target", 3),
        ("lost", 3),
        ("late_np", 6),
        ("too_late", 5),
        ("wrong_np", 5),
        ("np_new_window", 5),
        ("np_moved_window", 5),
        ("np_new_calibration", 5),
        ("np_new_canvas", 5),
        ("np_new_turn", 5),
        ("ok", 6),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut runner, mut journal) = setup(dir.path());
        let mut sim = Sim {
            mode,
            id: 1,
            sent: 0,
            prompts: 0,
            after_attack: 0,
        };
        let result = drive(&mut sim, &mut runner, &mut journal, &AtomicBool::new(false));
        assert_eq!(sim.sent, sent, "{mode} {result:?}");
        assert_eq!(sim.prompts, 1);
        assert_eq!(
            result.is_ok(),
            matches!(mode, "ok" | "late_np"),
            "{mode} {result:?}"
        );
        let state = journal.get(&runner.run.id).unwrap();
        assert_eq!(state.spell_slot, (sent >= 3).then_some(2), "{mode}");
        assert_eq!(
            state.spell_verified,
            matches!(mode, "ok" | "late_np"),
            "{mode}"
        );
    }
}
