use anyhow::Result;
use fgo::{
    Intent,
    catalog::{Catalog, resolve},
    config::{FlowScreen, Fruit, Quest, parse},
    journal::{Event, Journal},
    mirror::{CheckedIntent, Geometry, guard},
    runner::Runner,
    session::{Device, drive},
    vision::{Frame, Observation, Row, Vision},
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::VecDeque,
    fs,
    path::Path,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

const BASE: &str =
    "version: 1\nquest: q\nparty: p\nruns: 2\nsupport: {}\nturns: [{wave: 1, actions: []}]\n";
const SCREENS: [FlowScreen; 7] = [
    FlowScreen::StorySkip,
    FlowScreen::StoryConfirm,
    FlowScreen::NetworkRetry,
    FlowScreen::QuestReward,
    FlowScreen::BondReward,
    FlowScreen::CeDetails,
    FlowScreen::Defeat,
];
const W: usize = 16;
const H: usize = 12;

fn png(pixels: &[u8], [w, h]: [usize; 2]) -> Vec<u8> {
    let mut result = vec![];
    {
        let mut encoder = png::Encoder::new(&mut result, w as u32, h as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(pixels)
            .unwrap();
    }
    result
}

fn marker(screen: FlowScreen, button: bool) -> Vec<u8> {
    let mut seed = screen as u32 * 10000 + u32::from(button);
    (0..W * H)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        })
        .collect()
}

fn setup(root: &Path, mirrored: bool) -> (Quest, Catalog) {
    setup_flow(root, mirrored, false)
}

fn setup_flow(root: &Path, mirrored: bool, withdraw: bool) -> (Quest, Catalog) {
    use FlowScreen::*;
    let templates = root.join("templates");
    fs::create_dir(&templates).unwrap();
    fs::write(
        root.join("catalog.json"),
        r#"{"parties":{"p":"party.png"}}"#,
    )
    .unwrap();
    fs::write(
        root.join("party.png"),
        png(&marker(FlowScreen::StorySkip, false), [W, H]),
    )
    .unwrap();
    fs::write(
        templates.join("preview.json"),
        r#"{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":98,"master":98,"cards":86}}"#,
    ).unwrap();
    let mut yaml = format!("{BASE}mirrored: {mirrored}\nwithdraw_on_defeat: {withdraw}\nflow:\n");
    let withdrawal = [WithdrawConfirm, WithdrawResult, WithdrawEnd];
    let screens = SCREENS
        .into_iter()
        .chain(withdrawal.into_iter().filter(|_| withdraw));
    for (i, screen) in screens.enumerate() {
        let label = screen.label();
        yaml += &format!(
            "  {label}:\n    anchor: [{}, 110, {W}, {H}]\n",
            100 + i * 40
        );
        fs::write(
            templates.join(format!("flow-{label}-anchor.png")),
            png(&marker(screen, false), [W, H]),
        )
        .unwrap();
        if screen != WithdrawEnd && (screen != Defeat || withdraw) {
            yaml += &format!("    button: [501, {}, {W}, {H}]\n", 275 + i * 9);
            fs::write(
                templates.join(format!("flow-{label}-button.png")),
                png(&marker(screen, true), [W, H]),
            )
            .unwrap();
        }
    }
    let q = parse(&yaml).unwrap();
    let catalog = resolve(&q, root).unwrap();
    (q, catalog)
}

fn frame(catalog: &Catalog, scale: usize, marks: &[(FlowScreen, bool)]) -> Frame {
    let (size, origin) = if catalog.mirrored {
        ([868, 440], [86, 39])
    } else {
        ([697, 392], [0, 0])
    };
    let mut pixels = vec![24; size[0] * size[1]];
    for &(screen, button) in marks {
        let [x, y] = if button {
            [501, 275 + screen as usize * 9]
        } else {
            [100 + screen as usize * 40, 110]
        };
        for (r, values) in marker(screen, button).chunks_exact(W).enumerate() {
            let offset = (r + origin[1] + y) * size[0] + origin[0] + x;
            pixels[offset..offset + W].copy_from_slice(values);
        }
    }
    let image_size = size.map(|n| n * scale);
    let pixels: Vec<_> = (0..image_size[0] * image_size[1])
        .map(|i| pixels[i / image_size[0] / scale * size[0] + i % image_size[0] / scale])
        .collect();
    Frame {
        id: 1,
        png: png(&pixels, image_size),
        geometry: Geometry {
            window: 1,
            points_size: size.map(|n| n as u32),
            pixels: image_size.map(|n| n as u32),
            ..Default::default()
        },
    }
}

fn flow_frame(reader: &mut Vision, catalog: &Catalog, screen: FlowScreen) -> Observation {
    reader
        .observe(
            &frame(catalog, 1, &[(screen, false), (screen, true)]),
            catalog,
        )
        .unwrap()
}

#[test]
fn flow_requires_both_marks_and_taps_the_verified_button_at_both_scales() {
    use FlowScreen::{Defeat, NetworkRetry, QuestReward};
    for mirrored in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let (_, catalog) = setup_flow(temp.path(), mirrored, true);
        let mut reader = Vision::open().unwrap();
        for scale in [1, 2] {
            let mut read = |marks| {
                reader
                    .observe(&frame(&catalog, scale, marks), &catalog)
                    .unwrap()
            };
            let both = [(NetworkRetry, false), (NetworkRetry, true)];
            let before = read(&both);
            let mut later = read(&both);
            later.id = 2;
            let checked = guard(&before, &later, Intent::Flow(NetworkRetry)).unwrap();
            let x = if mirrored { 595 } else { 509 };
            let y = if mirrored { 338 } else { 299 };
            assert_eq!(checked.arguments(), &json!({"x": x, "y": y}));
            assert!(guard(&before, &later, Intent::Flow(QuestReward)).is_err());

            for marks in [
                &both[..1],
                &both[1..],
                &[(NetworkRetry, false), (QuestReward, true)],
                &[
                    (NetworkRetry, false),
                    (NetworkRetry, true),
                    (QuestReward, false),
                ],
            ] {
                let mut changed = read(marks);
                changed.id = 3;
                assert_eq!(changed.screen, "flow_uncertain");
                assert_eq!(changed.flow_button, None);
                assert!(checked.verify_latest(&changed).is_err());
            }
            let defeat = [(Defeat, false), (Defeat, true)];
            let before = read(&defeat);
            let mut later = read(&defeat);
            later.id = 2;
            let checked = guard(&before, &later, Intent::Flow(Defeat)).unwrap();
            assert_eq!(checked.arguments(), &json!({"x": x, "y": y + 36}));

            let mut overlap = both.to_vec();
            overlap.extend(defeat);
            let ambiguous = read(&overlap);
            assert_eq!(ambiguous.screen, "defeat");
            assert_eq!(ambiguous.flow_button, None);
        }
    }
}

#[test]
fn local_registration_can_detect_and_stop_without_enabling_input() {
    use FlowScreen::NetworkRetry;
    let temp = tempfile::tempdir().unwrap();
    let (mut quest, enabled) = setup(temp.path(), false);
    let png = frame(&enabled, 1, &[(NetworkRetry, false), (NetworkRetry, true)]);
    let mut reader = Vision::open().unwrap();
    quest.flow.get_mut(&NetworkRetry).unwrap().button = None;
    let detection = resolve(&quest, temp.path()).unwrap();
    let o = reader.observe(&png, &detection).unwrap();
    assert_eq!(o.screen, "network_retry");
    assert_eq!(o.flow_button, None);
    let mut fresh = o.clone();
    fresh.id += 1;
    assert!(guard(&o, &fresh, Intent::Flow(NetworkRetry)).is_err());
    quest.flow.clear();
    let disabled = resolve(&quest, temp.path()).unwrap();
    assert_eq!(reader.observe(&png, &disabled).unwrap().screen, "unknown");
}

#[test]
fn unresolved_ap_dialog_blocks_a_matching_retry() {
    use FlowScreen::NetworkRetry;
    let temp = tempfile::tempdir().unwrap();
    let (_, catalog) = setup(temp.path(), false);
    let image = frame(&catalog, 1, &[(NetworkRetry, false), (NetworkRetry, true)]);
    fs::write(
        catalog.templates.join("confirm-bronze-one.png"),
        png(&marker(NetworkRetry, false), [W, H]),
    )
    .unwrap();
    let mut reader = Vision::open().unwrap();
    let o = reader.observe(&image, &catalog).unwrap();
    assert_eq!(o.screen, "flow_uncertain");
    assert_eq!(o.flow_button, None);
    assert_eq!(o.quantity, None);
}

struct Mock {
    frames: VecDeque<Observation>,
    next_id: u64,
    taps: Vec<Value>,
    confirmations: usize,
    approval_kinds: Vec<fgo::session::confirmation::Kind>,
    bond_saves: RefCell<Vec<(u64, String, u64)>>,
    time: Instant,
}

impl Mock {
    fn new() -> Self {
        Self {
            frames: VecDeque::new(),
            next_id: 0,
            taps: vec![],
            confirmations: 0,
            approval_kinds: vec![],
            bond_saves: RefCell::default(),
            time: Instant::now(),
        }
    }
    fn push(&mut self, frame: &Observation, count: usize) {
        self.frames
            .extend(std::iter::repeat_n(frame.clone(), count));
    }
}

impl Device for Mock {
    fn accept_departure(&mut self, _: &Quest, _: u64) -> Result<()> {
        self.confirmations += 1;
        Ok(())
    }
    fn confirm_input(
        &mut self,
        quest: &Quest,
        run: &fgo::journal::Run,
        kind: fgo::session::confirmation::Kind,
        _: &Observation,
    ) -> Result<fgo::session::confirmation::Outcome> {
        self.approval_kinds.push(kind);
        self.accept_departure(quest, run.wins)
            .map(|()| fgo::session::confirmation::Outcome::Approved)
    }

    fn observe(&mut self) -> Result<Observation> {
        let mut frame = self.frames.pop_front().expect("unexpected frame read");
        self.next_id += 1;
        frame.id = self.next_id;
        Ok(frame)
    }

    fn send(&mut self, input: CheckedIntent) -> Result<()> {
        input.verify_latest(&self.observe()?)?;
        input.deliver(|method, params| {
            assert_eq!(method, "tap");
            self.taps.push(params);
            Ok(())
        })
    }

    fn save_bond(&self, run: &fgo::journal::Run, observation: &Observation) -> Result<()> {
        assert_eq!(observation.id, self.next_id);
        self.bond_saves.borrow_mut().push((
            run.departure,
            observation.screen.clone(),
            observation.id,
        ));
        Ok(())
    }

    fn now(&self) -> Instant {
        self.time
    }

    fn pause(&mut self, duration: Duration) {
        self.time += duration;
    }

    fn exhausted(&self) -> bool {
        self.frames.is_empty()
    }
}

fn ordinary(screen: &str) -> Observation {
    Observation {
        screen: screen.into(),
        rows: if screen == "support" {
            vec![Row {
                y: 0.4,
                ..Default::default()
            }]
        } else {
            vec![]
        },
        party_ok: screen == "party",
        wave: (screen == "battle").then_some(1),
        turn: (screen == "battle").then_some(1),
        geometry: Geometry {
            window: 1,
            points_size: [697, 392],
            pixels: [697, 392],
            rect: [0, 0, 697, 392],
            ..Default::default()
        },
        ..Default::default()
    }
}

fn runner(path: &Path, quest: Quest) -> (Journal, Runner) {
    let mut journal = Journal::open(path).unwrap();
    let run = journal.start(Path::new("a"), "q").unwrap();
    let runner = Runner::new(quest, run, None);
    (journal, runner)
}

fn refresh_frames(retry: &Observation) -> (Observation, Observation) {
    let confirm = Observation {
        screen: "refresh_confirm".into(),
        geometry: retry.geometry.clone(),
        capture_origins: retry.capture_origins.clone(),
        mirror_canvas: retry.mirror_canvas,
        ..Default::default()
    };
    let list = Observation {
        screen: "support".into(),
        scroll_position: Some(96),
        end: true,
        refresh_ready: true,
        ..confirm.clone()
    };
    (list, confirm)
}

#[test]
fn retries_only_once_while_a_reserved_support_refresh_is_loading() -> Result<()> {
    use FlowScreen::NetworkRetry;
    for (mirrored, x, y) in [(true, 595, 338), (false, 509, 299)] {
        let tmp = tempfile::tempdir()?;
        let (q, catalog) = setup(tmp.path(), mirrored);
        let retry = flow_frame(&mut Vision::open()?, &catalog, NetworkRetry);
        let (list, confirm) = refresh_frames(&retry);
        let loading = Observation {
            screen: "loading".into(),
            ..confirm.clone()
        };
        let loaded = Observation {
            rows: ordinary("support").rows,
            ..list.clone()
        };
        let (mut j, mut r) = runner(tmp.path(), q);
        let mut mock = Mock::new();
        mock.push(&list, 3);
        mock.push(&confirm, 3);
        mock.push(&loading, 1);
        mock.push(&retry, 4);
        mock.push(&loaded, 3);
        drive(&mut mock, &mut r, &mut j, &AtomicBool::new(false))?;
        assert_eq!(mock.taps.len(), 4);
        assert_eq!(mock.taps[2], json!({"x":x,"y":y}));
        let run = j.get(&r.run.id)?;
        assert_eq!((run.support_refreshes, run.departure, run.wins), (1, 0, 0));
        assert!(run.flow_reserved.contains(&NetworkRetry));
        assert!(run.initial_support_pending && run.usage.counts.is_empty());
    }
    Ok(())
}

#[test]
fn support_refresh_retry_requires_live_context_and_the_same_view() -> Result<()> {
    use FlowScreen::NetworkRetry;
    for changed in [
        "no confirmation",
        "changed view",
        "list returned",
        "restart",
        "reserved spend",
        "reserved pick",
    ] {
        let tmp = tempfile::tempdir()?;
        let (q, catalog) = setup(tmp.path(), true);
        let retry = flow_frame(&mut Vision::open()?, &catalog, NetworkRetry);
        let (list, confirm) = refresh_frames(&retry);
        let (mut j, mut r) = runner(tmp.path(), q.clone());
        let mut mock = Mock::new();
        let cancel = AtomicBool::new(false);
        match changed {
            "no confirmation" => mock.push(&list, 3),
            "restart" | "reserved spend" | "reserved pick" => {
                mock.push(&list, 3);
                mock.push(&confirm, 3);
                drive(&mut mock, &mut r, &mut j, &cancel)?;
                match changed {
                    "restart" => r = Runner::new(q, j.get(&r.run.id)?, None),
                    "reserved spend" => {
                        r.record(&mut j, Event::Select(Fruit::Bronze, Some(2), 5))?;
                        r.record(&mut j, Event::Reserve(Fruit::Bronze))?;
                    }
                    _ => r.record(&mut j, Event::ReserveInitialSupport)?,
                }
            }
            _ => {
                mock.push(&list, 3);
                mock.push(&confirm, 3);
                if changed == "changed view" {
                    let mut loading = confirm.clone();
                    loading.screen = "loading".into();
                    loading.geometry.origin[0] += 20;
                    mock.push(&loading, 1);
                } else {
                    let mut loaded = list.clone();
                    loaded.refresh_ready = false;
                    mock.push(&loaded, 2);
                }
            }
        }
        mock.push(&retry, 3);
        assert!(
            drive(&mut mock, &mut r, &mut j, &cancel).is_err(),
            "{changed}"
        );
        let run = j.get(&r.run.id)?;
        assert_eq!(
            mock.taps.len(),
            if changed == "no confirmation" { 1 } else { 2 },
            "{changed}"
        );
        assert_eq!(
            run.support_refreshes,
            u32::from(changed != "no confirmation")
        );
        assert!(!run.flow_reserved.contains(&NetworkRetry));
        assert_eq!(
            run.usage.pending,
            (changed == "reserved spend").then_some(Fruit::Bronze)
        );
        assert_eq!(run.initial_support_pending, changed == "reserved pick");
        assert_eq!((run.departure, run.wins), (0, 0));
    }
    Ok(())
}

#[test]
fn guarded_story_and_results_flow_uses_one_retry_and_one_victory_per_departure() {
    use FlowScreen::*;
    let tmp = tempfile::tempdir().unwrap();
    let (q, catalog) = setup(tmp.path(), false);
    let (mut journal, mut runner) = runner(tmp.path(), q);
    let mut reader = Vision::open().unwrap();
    let mut mock = Mock::new();
    mock.push(&ordinary("support"), 3);
    mock.push(&ordinary("party"), 3);
    let skip = flow_frame(&mut reader, &catalog, StorySkip);
    mock.push(&skip, 4);
    mock.push(&ordinary("unknown"), 1);
    mock.push(&flow_frame(&mut reader, &catalog, StoryConfirm), 3);
    mock.push(&ordinary("win"), 3);
    let retry = flow_frame(&mut reader, &catalog, NetworkRetry);
    mock.push(&retry, 4);
    mock.push(&ordinary("bond_up"), 3);
    mock.push(&ordinary("bond_up"), 3);
    for screen in [BondReward, QuestReward, CeDetails] {
        mock.push(&flow_frame(&mut reader, &catalog, screen), 3);
    }
    for screen in [
        "exp",
        "loot",
        "friend_request",
        "repeat",
        "support",
        "battle",
    ] {
        mock.push(&ordinary(screen), 3);
    }
    mock.push(&ordinary("win"), 1);
    drive(
        &mut mock,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )
    .unwrap();
    let run = journal.get(&runner.run.id).unwrap();
    assert_eq!((run.departure, run.wins), (2, 2));
    assert!(run.finished);
    assert!(run.usage.counts.is_empty());
    let interrupts: Vec<_> = mock
        .taps
        .iter()
        .enumerate()
        .filter(|(_, tap)| tap["x"] == 509)
        .map(|(i, tap)| (i, tap["y"].as_u64().unwrap()))
        .collect();
    assert_eq!(
        interrupts,
        [(2, 281), (3, 290), (5, 299), (8, 317), (9, 308), (10, 326)]
    );
}

#[test]
fn results_resume_does_not_retry_the_same_departure_twice() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut q, catalog) = setup(tmp.path(), false);
    q.loot = parse(&format!("{BASE}loot: {{save_png: true}}\n"))
        .unwrap()
        .loot;
    let (mut journal, mut runner) = runner(tmp.path(), q.clone());
    let id = runner.run.id.clone();
    let mut reader = Vision::open().unwrap();
    let retry = flow_frame(&mut reader, &catalog, FlowScreen::NetworkRetry);
    let exp = ordinary("exp");
    let cancel = AtomicBool::new(false);

    let mut mock = Mock::new();
    for screen in ["support", "party", "win"] {
        mock.push(&ordinary(screen), 3);
    }
    mock.push(&retry, 3);
    mock.push(&exp, 3);
    mock.push(&ordinary("flow_uncertain"), 1);
    assert!(drive(&mut mock, &mut runner, &mut journal, &cancel).is_err());
    assert_eq!(mock.taps.len(), 5);
    assert_eq!(mock.taps[3]["x"], 509);
    assert_eq!(mock.taps[3]["y"], 299);
    let exp_tap = mock.taps[4].clone();
    drop(journal);

    let mut journal = Journal::open(tmp.path()).unwrap();
    let mut resumed = Runner::new(q, journal.get(&id).unwrap(), None);
    resumed.resume_results(&exp).unwrap();
    let mut mock = Mock::new();
    mock.push(&exp, 3);
    mock.push(&retry, 3);
    let error = drive(&mut mock, &mut resumed, &mut journal, &cancel).unwrap_err();
    assert!(error.to_string().contains("同じ中断画面"), "{error}");
    assert_eq!(mock.taps, [exp_tap]);
    let run = journal.get(&id).unwrap();
    assert_eq!((run.departure, run.wins), (1, 1));
}

#[test]
fn failure_changes_no_win_or_usage_and_dispatches_no_recovery() {
    use FlowScreen::*;
    for (screen, after_departure, reserved, reason) in [
        (NetworkRetry, true, false, "通信エラー"),
        (NetworkRetry, false, true, "未確定"),
        (StoryConfirm, true, false, "進行"),
        (QuestReward, true, false, "進行"),
        (Defeat, true, false, "敗北"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let (q, catalog) = setup(tmp.path(), false);
        let (mut journal, mut runner) = runner(tmp.path(), q);
        let mut mock = Mock::new();
        if after_departure {
            mock.push(&ordinary("support"), 3);
            mock.push(&ordinary("party"), 3);
        }
        if reserved {
            runner
                .record(&mut journal, Event::Select(Fruit::Bronze, Some(2), 5))
                .unwrap();
            runner
                .record(&mut journal, Event::Reserve(Fruit::Bronze))
                .unwrap();
        }
        let mut reader = Vision::open().unwrap();
        mock.push(&flow_frame(&mut reader, &catalog, screen), 1);
        let error = drive(
            &mut mock,
            &mut runner,
            &mut journal,
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
        assert_eq!(mock.taps.len(), usize::from(after_departure) * 2);
        let after = journal.get(&runner.run.id).unwrap();
        assert_eq!(after.wins, 0);
        assert_eq!(after.active, after_departure);
        assert_eq!(after.usage.pending.is_some(), reserved);
        assert_eq!(after.usage.counts.len(), usize::from(reserved));
        if after_departure {
            let mut fresh = Runner::new(runner.q.clone(), after, None);
            let o = ordinary(screen.label());
            assert!(fresh.recover_results(&mut journal, &o).is_err());
            assert_eq!(journal.get(&runner.run.id).unwrap().wins, 0);
        }
    }
}

#[test]
fn withdrawal_requires_opt_in_and_all_four_registered_panels() {
    assert!(parse(&format!("{BASE}withdraw_on_defeat: true\n")).is_err());
    let flow = "flow:
  defeat:
    anchor: [100, 110, 16, 12]
    button: [501, 281, 16, 12]
  withdraw_confirm:
    anchor: [140, 110, 16, 12]
    button: [501, 290, 16, 12]
  withdraw_result:
    anchor: [180, 110, 16, 12]
    button: [501, 299, 16, 12]
  withdraw_end:
    anchor: [220, 110, 16, 12]
";
    assert!(parse(&format!("{BASE}{flow}")).is_err());
    assert!(parse(&format!("{BASE}withdraw_on_defeat: true\n{flow}")).is_ok());
}

#[test]
fn verified_withdrawal_settles_one_loss_and_stops_before_redeparture() {
    use FlowScreen::*;
    let tmp = tempfile::tempdir().unwrap();
    let (q, catalog) = setup_flow(tmp.path(), false, true);
    let (mut journal, mut runner) = runner(tmp.path(), q);
    let mut reader = Vision::open().unwrap();
    let mut mock = Mock::new();
    mock.push(&ordinary("support"), 3);
    mock.push(&ordinary("party"), 3);
    for screen in [Defeat, WithdrawConfirm, WithdrawResult] {
        mock.push(&flow_frame(&mut reader, &catalog, screen), 4);
    }
    let end = reader
        .observe(&frame(&catalog, 1, &[(WithdrawEnd, false)]), &catalog)
        .unwrap();
    mock.push(&end, 2);
    mock.push(&ordinary("support"), 3);
    let error = drive(
        &mut mock,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert!(error.to_string().contains("撤退を確認しました"), "{error}");
    assert_eq!(mock.taps.len(), 5);
    assert_eq!(
        mock.taps[2..],
        [335, 344, 353].map(|y| json!({"x": 509, "y": y}))
    );
    assert_eq!(mock.frames.len(), 3);
    let run = journal.get(&runner.run.id).unwrap();
    assert_eq!((run.departure, run.wins, run.active), (1, 0, false));
    assert!(run.usage.counts.is_empty());
}

#[test]
fn withdrawal_without_positive_stages_stops_with_unresolved_departure() {
    use FlowScreen::*;
    for (commands, captures, tap_count) in [
        (vec![], vec![vec![(Defeat, false)]], 0),
        (
            vec![],
            vec![vec![
                (Defeat, false),
                (Defeat, true),
                (WithdrawConfirm, false),
            ]],
            0,
        ),
        (
            vec![Defeat],
            vec![vec![(WithdrawResult, false), (WithdrawResult, true)]],
            1,
        ),
        (
            vec![Defeat, WithdrawConfirm, WithdrawResult],
            vec![vec![(WithdrawEnd, false)], vec![]],
            3,
        ),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let (q, catalog) = setup_flow(tmp.path(), false, true);
        let (mut journal, mut runner) = runner(tmp.path(), q);
        let mut reader = Vision::open().unwrap();
        let mut mock = Mock::new();
        mock.push(&ordinary("support"), 3);
        mock.push(&ordinary("party"), 3);
        for screen in commands {
            mock.push(&flow_frame(&mut reader, &catalog, screen), 3);
        }
        for markers in captures {
            let observed = reader
                .observe(&frame(&catalog, 1, &markers), &catalog)
                .unwrap();
            mock.push(&observed, 1);
        }
        assert!(
            drive(
                &mut mock,
                &mut runner,
                &mut journal,
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert_eq!(mock.taps.len(), 2 + tap_count);
        let run = journal.get(&runner.run.id).unwrap();
        assert_eq!((run.departure, run.wins, run.active), (1, 0, true));
        assert!(run.usage.counts.is_empty());
    }
}

#[test]
fn stopped_withdrawal_cannot_dispatch_again_or_recover_as_a_win() {
    use FlowScreen::*;
    let tmp = tempfile::tempdir().unwrap();
    let (mut q, catalog) = setup_flow(tmp.path(), false, true);
    q.loot = parse(&format!("{BASE}loot: {{save_png: true}}\n"))
        .unwrap()
        .loot;
    let (mut journal, mut runner) = runner(tmp.path(), q.clone());
    let id = runner.run.id.clone();
    let mut reader = Vision::open().unwrap();
    let defeat = flow_frame(&mut reader, &catalog, Defeat);
    let win = ordinary("win");
    let cancel = AtomicBool::new(false);

    let mut mock = Mock::new();
    mock.push(&ordinary("support"), 3);
    mock.push(&ordinary("party"), 3);
    mock.push(&defeat, 3);
    mock.push(&win, 1);
    assert!(drive(&mut mock, &mut runner, &mut journal, &cancel).is_err());
    assert_eq!(mock.taps.len(), 3);
    drop(journal);

    let mut journal = Journal::open(tmp.path()).unwrap();
    let mut resumed = Runner::new(q, journal.get(&id).unwrap(), None);
    assert!(resumed.recover_results(&mut journal, &win).is_err());
    let mut mock = Mock::new();
    mock.push(&defeat, 3);
    assert!(drive(&mut mock, &mut resumed, &mut journal, &cancel).is_err());
    assert!(mock.taps.is_empty());
    let run = journal.get(&id).unwrap();
    assert_eq!((run.departure, run.wins, run.active), (1, 0, true));
    assert!(run.usage.counts.is_empty());
}

const FIRST_CLEAR: &str = "stop_on_first_clear_rewards: true
flow:
  first_clear_reward:
    anchor: [500, 110, 16, 12]
    proof: [501, 365, 16, 12]
";

fn setup_first_clear(root: &Path) -> (Quest, Catalog) {
    let (mut q, _) = setup(root, false);
    let first_clear = parse(&format!("{BASE}{FIRST_CLEAR}")).unwrap();
    q.stop_on_first_clear_rewards = true;
    q.flow.extend(first_clear.flow);
    let screen = FlowScreen::FirstClearReward;
    for (name, proof) in [("anchor", false), ("proof", true)] {
        fs::write(
            root.join(format!("templates/flow-{}-{name}.png", screen.label())),
            png(&marker(screen, proof), [W, H]),
        )
        .unwrap();
    }
    let catalog = resolve(&q, root).unwrap();
    (q, catalog)
}

#[test]
fn only_complete_first_clear_proof_after_settled_loot_finishes_the_run() {
    use FlowScreen::*;
    let tmp = tempfile::tempdir().unwrap();
    let (mut q, catalog) = setup_first_clear(tmp.path());
    assert!(parse(&format!("{BASE}stop_on_first_clear_rewards: true")).is_err());
    assert!(
        parse(&format!(
            "{BASE}{}",
            FIRST_CLEAR.replace("proof:", "button:")
        ))
        .is_err()
    );
    q.loot = parse(&format!("{BASE}loot: {{save_png: true}}\n"))
        .unwrap()
        .loot;
    let (mut journal, mut runner) = runner(tmp.path(), q);
    let mut reader = Vision::open().unwrap();
    let first = flow_frame(&mut reader, &catalog, FirstClearReward);
    assert_eq!(first.screen, "first_clear_reward");
    assert!(first.flow_button.is_none());
    for marks in [
        vec![(FirstClearReward, false)],
        vec![(FirstClearReward, true)],
        vec![
            (FirstClearReward, false),
            (FirstClearReward, true),
            (QuestReward, false),
        ],
    ] {
        let observed = reader
            .observe(&frame(&catalog, 1, &marks), &catalog)
            .unwrap();
        assert_eq!(observed.screen, "flow_uncertain");
    }

    let mut mock = Mock::new();
    for screen in ["support", "party", "win"] {
        mock.push(&ordinary(screen), 3);
    }
    mock.push(&flow_frame(&mut reader, &catalog, QuestReward), 3);
    let loot = Observation {
        loot: Some([("dust".into(), 1)].into()),
        ..ordinary("loot")
    };
    mock.push(&loot, 3);
    mock.push(&first, 2);
    mock.push(&ordinary("support"), 3);
    drive(
        &mut mock,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(mock.taps.len(), 5);
    assert_eq!(mock.frames.len(), 3);
    let state = journal.get(&runner.run.id).unwrap();
    assert_eq!(
        (state.wins, state.departure, state.last_loot),
        (1, 1, Some(1))
    );
    assert_eq!(state.loot["dust"], 1);
    assert!(state.finished);
    assert!(state.reason.contains("初回クリア"));
}

#[test]
fn first_clear_does_not_fill_in_missing_victory_or_loot_or_finish_on_a_changed_frame() {
    use FlowScreen::FirstClearReward;
    for (won, loot_required, stable) in [
        (false, false, true),
        (true, true, true),
        (true, false, false),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let (mut q, catalog) = setup_first_clear(tmp.path());
        if loot_required {
            q.loot = parse(&format!("{BASE}loot: {{save_png: true}}\n"))
                .unwrap()
                .loot;
        }
        let (mut journal, mut runner) = runner(tmp.path(), q.clone());
        let mut reader = Vision::open().unwrap();
        let first = flow_frame(&mut reader, &catalog, FirstClearReward);
        let mut mock = Mock::new();
        for screen in ["support", "party"] {
            mock.push(&ordinary(screen), 3);
        }
        if won {
            mock.push(&ordinary("win"), 3);
        }
        mock.push(&first, 1);
        let changed = ordinary("loot");
        mock.push(if stable { &first } else { &changed }, 1);
        assert!(
            drive(
                &mut mock,
                &mut runner,
                &mut journal,
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert_eq!(mock.taps.len(), 2 + usize::from(won));
        let state = journal.get(&runner.run.id).unwrap();
        assert_eq!(
            (state.departure, state.wins, state.active),
            (1, u64::from(won), !won)
        );
        assert!(!state.finished);
        assert!(state.last_loot.is_none());
        let mut resumed = Runner::new(q, state, None);
        if won && !loot_required {
            resumed.recover_results(&mut journal, &first).unwrap();
            let mut retry = Mock::new();
            retry.push(&first, 2);
            drive(
                &mut retry,
                &mut resumed,
                &mut journal,
                &AtomicBool::new(false),
            )
            .unwrap();
            assert!(retry.taps.is_empty());
            assert_eq!(journal.get(&resumed.run.id).unwrap().wins, 1);
        } else {
            assert!(resumed.recover_results(&mut journal, &first).is_err());
        }
    }
}

#[test]
fn bond_saves_respect_opt_in_and_skip_the_frame_during_a_bond_transition() {
    for enabled in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let (mut q, catalog) = setup(tmp.path(), false);
        q.screenshot_bond = enabled;
        let (mut journal, mut runner) = runner(tmp.path(), q);
        let mut reader = Vision::open().unwrap();
        let reward = flow_frame(&mut reader, &catalog, FlowScreen::BondReward);
        let mut mock = Mock::new();
        for screen in ["support", "party"] {
            mock.push(&ordinary(screen), 3);
        }
        if enabled {
            mock.push(&ordinary("win"), 1);
            mock.push(&ordinary("bond_up"), 1);
        }
        mock.push(&ordinary("bond_up"), 3);
        mock.push(&reward, 3);
        drive(
            &mut mock,
            &mut runner,
            &mut journal,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(mock.taps.len(), 4);
        let saves = mock.bond_saves.into_inner();
        if enabled {
            assert_eq!(
                saves,
                [
                    (1, "bond_up".to_owned(), 10),
                    (1, "bond_reward".to_owned(), 13)
                ]
            );
        } else {
            assert!(saves.is_empty());
        }
        assert_eq!(journal.get(&runner.run.id).unwrap().wins, 1);
    }
}

#[test]
fn ce_popup_stop_requires_a_settled_victory_and_two_matching_frames() {
    assert!(parse(&format!("{BASE}stop_on_ce_get: true")).is_err());
    assert!(
        parse(&format!(
            "{BASE}stop_on_ce_get: true\nflow:\n  ce_details: {{anchor: [100,100,30,30]}}"
        ))
        .is_err()
    );
    for (won, stable, loot_pending) in [
        (true, true, false),
        (true, false, false),
        (false, true, false),
        (true, true, true),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let (mut q, catalog) = setup(tmp.path(), false);
        q.stop_on_ce_get = true;
        if loot_pending {
            q.loot = parse(&format!("{BASE}loot: {{save_png: true}}"))
                .unwrap()
                .loot;
        }
        let (mut journal, mut runner) = runner(tmp.path(), q);
        let mut reader = Vision::open().unwrap();
        let ce = flow_frame(&mut reader, &catalog, FlowScreen::CeDetails);
        let mut mock = Mock::new();
        for screen in ["support", "party"] {
            mock.push(&ordinary(screen), 3);
        }
        if won {
            mock.push(&ordinary("win"), 3);
        }
        mock.push(&ce, 1);
        if stable {
            mock.push(&ce, 1);
        } else {
            mock.push(&ordinary("support"), 1);
        }
        let outcome = drive(
            &mut mock,
            &mut runner,
            &mut journal,
            &AtomicBool::new(false),
        );
        let state = journal.get(&runner.run.id).unwrap();
        assert_eq!(state.wins, u64::from(won));
        assert_eq!(mock.taps.len(), 2 + usize::from(won));
        assert_eq!(state.finished, won && stable && !loot_pending);
        assert_eq!(state.finished, outcome.is_ok());
        if state.finished {
            assert!(state.reason.contains("概念礼装"));
        }
    }
}

const MENU: &str = "flow:
  quest_menu: {anchor: [100,110,16,12], button: [501,275,16,12], proof: [140,110,16,12]}
  quest_open: {anchor: [180,110,16,12], button: [501,293,16,12], proof: [220,110,16,12]}
  out_of_pods: {anchor: [260,110,16,12]}
  inventory_full: {anchor: [300,110,16,12]}
  pod_confirm: {anchor: [340,110,16,12]}
";

#[test]
fn menu_requires_two_unique_quest_marks_before_open_and_never_spends_pods() {
    use FlowScreen::*;
    let tmp = tempfile::tempdir().unwrap();
    setup(tmp.path(), false);
    for invalid in [
        MENU.replace("140,110", "501,275"),
        MENU.replace("quest_menu", "interlude_end"),
        MENU.replace("260,110,16,12]", "260,110,16,12], button: [501,275,16,12]"),
    ] {
        assert!(parse(&format!("{BASE}{invalid}")).is_err());
    }
    let mut q = parse(&format!("{BASE}{MENU}")).unwrap();
    q.runs = fgo::config::Runs::Count(1);
    for (screen, kind, source) in [
        (QuestMenu, "anchor", StorySkip),
        (QuestMenu, "button", StorySkip),
        (QuestMenu, "proof", StoryConfirm),
        (QuestOpen, "anchor", NetworkRetry),
        (QuestOpen, "button", NetworkRetry),
        (QuestOpen, "proof", QuestReward),
        (OutOfPods, "anchor", BondReward),
        (InventoryFull, "anchor", CeDetails),
        (PodConfirm, "anchor", Defeat),
    ] {
        fs::write(
            tmp.path()
                .join(format!("templates/flow-{}-{kind}.png", screen.label())),
            png(&marker(source, kind == "button"), [W, H]),
        )
        .unwrap();
    }
    let c = resolve(&q, tmp.path()).unwrap();
    let mut v = Vision::open().unwrap();
    let mut observe =
        |scale, marks: &[(FlowScreen, bool)]| v.observe(&frame(&c, scale, marks), &c).unwrap();
    let menu = observe(
        1,
        &[(StorySkip, false), (StorySkip, true), (StoryConfirm, false)],
    );
    let open = observe(
        2,
        &[
            (NetworkRetry, false),
            (NetworkRetry, true),
            (QuestReward, false),
        ],
    );
    assert_eq!(menu.screen, "quest_menu");
    assert_eq!(open.screen, "quest_open");
    assert_eq!(
        observe(1, &[(StorySkip, false), (StorySkip, true)]).screen,
        "flow_uncertain"
    );
    let cancel = AtomicBool::new(false);
    for end in ["refill", "refill_top", "story_confirm"] {
        let dir = tempfile::tempdir().unwrap();
        let (mut j, mut r) = runner(dir.path(), q.clone());
        r.enter_quest_menu().unwrap();
        let mut m = Mock::new();
        m.push(&menu, 3);
        m.push(&open, 4);
        m.push(&ordinary(end), 1);
        drive(&mut m, &mut r, &mut j, &cancel).unwrap_err();
        assert_eq!((m.taps.len(), m.confirmations), (2, 1));
        assert!(fgo::session::safe_resume(&mut j, &r.run.id, "q", &ordinary("support")).is_err());
        assert!(j.get(&r.run.id).unwrap().usage.counts.is_empty());
    }
    for (source, reason) in [
        (BondReward, "不足"),
        (CeDetails, "所持枠"),
        (Defeat, "消費確認"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut j, mut r) = runner(dir.path(), q.clone());
        r.enter_quest_menu().unwrap();
        let mut m = Mock::new();
        m.push(&menu, 4);
        m.push(&observe(1, &[(source, false)]), 1);
        drive(&mut m, &mut r, &mut j, &cancel).unwrap_err();
        assert_eq!(m.taps.len(), 1);
        let stored = j.get(&r.run.id).unwrap();
        assert!(stored.reason.contains(reason), "{}", stored.reason);
        assert_eq!(stored.departure, 0);
        assert!(stored.flow_reserved.contains(&QuestMenu));
        assert!(fgo::session::safe_resume(&mut j, &stored.id, "q", &ordinary("support")).is_err());
        assert!(stored.usage.counts.is_empty());
        assert!(
            Runner::new(q.clone(), stored, None)
                .enter_quest_menu()
                .is_err()
        );
    }
    for (armed, confirm, story, explicit_departure) in [
        (false, false, false, false),
        (true, false, false, false),
        (true, true, false, false),
        (true, true, true, false),
        (true, true, false, true),
    ] {
        let mut q = q.clone();
        q.confirm_departure = explicit_departure;
        if story {
            for screen in [StorySkip, StoryConfirm] {
                q.flow.insert(screen, q.flow[&QuestMenu].clone());
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let (mut j, mut r) = runner(dir.path(), q.clone());
        let mut m = Mock::new();
        if armed {
            r.enter_quest_menu().unwrap();
        }
        m.push(&menu, if explicit_departure { 4 } else { 3 });
        if confirm {
            m.push(&open, 4);
            if story {
                for screen in [StorySkip, StoryConfirm] {
                    let mut modal = ordinary(screen.label());
                    modal.flow_button = Some([0.6, 0.5]);
                    m.push(&modal, 3);
                }
            }
        }
        m.push(&ordinary("support"), if explicit_departure { 4 } else { 3 });
        m.push(&ordinary("party"), if explicit_departure { 4 } else { 3 });
        m.push(&ordinary("win"), 1);
        let result = drive(&mut m, &mut r, &mut j, &cancel);
        assert_eq!(result.is_ok(), confirm, "{result:?}");
        use fgo::session::confirmation::Kind;
        assert_eq!(
            m.approval_kinds,
            if explicit_departure {
                vec![Kind::QuestMenu, Kind::QuestOpen, Kind::Support, Kind::Start]
            } else if confirm {
                vec![Kind::QuestOpen]
            } else {
                vec![]
            }
        );
        assert_eq!(
            m.taps.len(),
            if story {
                6
            } else if confirm {
                4
            } else {
                usize::from(armed)
            }
        );
        assert_eq!(j.get(&r.run.id).unwrap().wins, u64::from(confirm));
    }
}

#[test]
fn initial_refill_only_follows_an_approved_quest_and_never_reserves_repeat() {
    use Fruit::Bronze;
    use fgo::{Decision::*, recovery::RefillAp, vision::CaptureOrigins};
    let text = format!(
        "{BASE}{MENU}mirrored: true\nap_cost: 40\napples: [{{type: bronze, limit: 1}}]\ninitial_refill: true\n"
    );
    let q = parse(&text).unwrap();
    assert!(parse(&text.replace("limit: 1", "limit: 0")).is_err());
    assert!(parse(&text.replace(MENU, "")).is_err());
    let frame = |id, screen| Observation {
        id,
        capture_origins: Some(CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        }),
        geometry: Geometry {
            window: 1,
            pixels: [868, 440],
            points_size: [868, 440],
            rect: [98, 39, 697, 392],
            ..Default::default()
        },
        flow_button: Some([0.72, 0.75]),
        ..ordinary(screen)
    };
    for condition in ["ok", "moved", "overlap", "unapproved", "empty", "unknown"] {
        let tmp = tempfile::tempdir().unwrap();
        let (mut j, mut r) = runner(tmp.path(), q.clone());
        r.enter_quest_menu().unwrap();
        let step = |r: &mut Runner, j: &mut Journal, o: &Observation| {
            r.step(o, Duration::ZERO, j).unwrap()
        };
        for (id, kind) in [(1, FlowScreen::QuestMenu), (2, FlowScreen::QuestOpen)] {
            let o = frame(id, kind.label());
            assert_eq!(step(&mut r, &mut j, &o), Act(Intent::Flow(kind)));
            if condition != "unapproved" || id == 1 {
                r.record(&mut j, Event::ReserveFlow(kind)).unwrap();
            }
        }
        let mut refill = frame(3, "refill");
        refill.bronze_required = Some(1);
        refill.stock.insert(Bronze, 20);
        refill.items.insert(Bronze, [0.4, 0.4]);
        match condition {
            "moved" => refill.geometry.window += 1,
            "overlap" => refill.screen_overlap = true,
            "empty" => {
                refill.stock.insert(Bronze, 0);
            }
            "unknown" => refill.bronze_required = None,
            _ => {}
        }
        let result = step(&mut r, &mut j, &refill);
        if condition != "ok" {
            assert!(matches!(result, Stop(_)), "{condition} {result:?}");
            assert!(r.run.usage.counts.is_empty());
            continue;
        }
        assert_eq!(result, Act(Intent::Apple(Bronze)));
        r.record(&mut j, Event::Select(Bronze, None, 20)).unwrap();
        let mut confirm = frame(4, "confirm");
        confirm.stock.insert(Bronze, 20);
        confirm.selected = Some(Bronze);
        confirm.confirm_at = Some([0.64, 0.81]);
        confirm.ap = Some(30);
        confirm.after_ap = Some(40);
        confirm.ap_cap = Some(142);
        confirm.quantity = Some(1);
        confirm.quantity_max = Some(12);
        assert_eq!(step(&mut r, &mut j, &confirm), Act(Intent::Confirm(Bronze)));
        r.record(
            &mut j,
            Event::ReserveBatch(
                Bronze,
                1,
                RefillAp {
                    current: 30,
                    cap: 142,
                },
                40,
            ),
        )
        .unwrap();
        confirm.id = 5;
        assert_eq!(step(&mut r, &mut j, &confirm), Wait);
        let mut support = frame(6, "support");
        support.scroll_position = Some(96);
        let result = step(&mut r, &mut j, &support);
        assert!(matches!(result, Act(Intent::Pick(_)) | Wait), "{result:?}");
        let run = j.get(&r.run.id).unwrap();
        assert!(!run.must_resume_repeat() && !run.active);
        assert_eq!(run.usage.pending, None);
        assert_eq!(run.usage.counts[&Bronze], 1);
        assert_eq!(run.departure, 0);
        assert!(fgo::session::safe_resume(&mut j, &run.id, "q", &support).is_err());

        let tmp2 = tempfile::tempdir().unwrap();
        let (mut ledger, mut live) = runner(tmp2.path(), q.clone());
        live.enter_quest_menu().unwrap();
        let mut m = Mock::new();
        m.push(&frame(1, "quest_menu"), 3);
        m.push(&frame(2, "quest_open"), 4);
        m.push(&refill, 3);
        m.push(&confirm, 5);
        m.push(&support, 3);
        m.push(&frame(7, "party"), 3);
        live.q.runs = fgo::config::Runs::Count(1);
        m.push(&frame(8, "win"), 1);
        let outcome = drive(&mut m, &mut live, &mut ledger, &AtomicBool::new(false));
        let saved = ledger.get(&live.run.id).unwrap();
        assert_eq!(m.taps.len(), 6, "{outcome:?}");
        assert_eq!(saved.usage.counts[&Bronze], 1);
        assert_eq!(saved.usage.pending, None);
        assert_eq!(saved.departure, 1);
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(saved.finished && !saved.repeat_support_pending);
        assert_eq!(saved.wins, 1);
    }
}

#[test]
fn story_skip_is_once_before_combat_and_once_after_proven_victory() {
    use FlowScreen::*;
    let tmp = tempfile::tempdir().unwrap();
    let (mut q, catalog) = setup(tmp.path(), false);
    q.loot = parse(&format!("{BASE}loot: {{save_png: true}}\n"))
        .unwrap()
        .loot;
    let (mut journal, mut runner) = runner(tmp.path(), q.clone());
    let id = runner.run.id.clone();
    let mut reader = Vision::open().unwrap();
    let skip = flow_frame(&mut reader, &catalog, StorySkip);
    let confirm = flow_frame(&mut reader, &catalog, StoryConfirm);
    let exp = ordinary("exp");
    let cancel = AtomicBool::new(false);
    let mut mock = Mock::new();
    for observation in [
        &ordinary("support"),
        &ordinary("party"),
        &skip,
        &confirm,
        &ordinary("win"),
        &skip,
        &confirm,
        &exp,
    ] {
        mock.push(observation, 3);
    }
    mock.push(&ordinary("flow_uncertain"), 1);
    assert!(drive(&mut mock, &mut runner, &mut journal, &cancel).is_err());
    assert_eq!(mock.taps.len(), 8);
    assert_eq!(mock.taps[2..4], mock.taps[5..7]);
    drop(journal);
    let mut journal = Journal::open(tmp.path()).unwrap();
    let mut resumed = Runner::new(q, journal.get(&id).unwrap(), None);
    resumed.resume_results(&exp).unwrap();
    let mut mock = Mock::new();
    mock.push(&exp, 3);
    mock.push(&skip, 3);
    let err = drive(&mut mock, &mut resumed, &mut journal, &cancel).unwrap_err();
    assert!(err.to_string().contains("同じ中断画面"), "{err}");
    assert_eq!(mock.taps.len(), 1);
    let run = journal.get(&id).unwrap();
    assert_eq!((run.departure, run.wins), (1, 1));
}
