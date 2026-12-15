use fgo::{
    Decision::{self, *},
    Intent::*,
    battle::{Battle, next},
    config::{Affinity, Color, Quest, parse},
    mirror,
    vision::Observation,
};
fn yaml(mode: &str) -> String {
    format!(
        "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {{}}\nshuffle: {{wave: 1, when: {mode}}}\nturns: [{{wave: 1, actions: [{{np: 1}}]}}]"
    )
}
fn prepared(mode: &str) -> (Quest, Battle, Observation) {
    let q = parse(&yaml(mode)).unwrap();
    let mut s = Battle::default();
    let mut o:Observation=serde_json::from_str(r#"{"id":1,"screen":"battle","wave":1,"turn":1,"master_open":false,"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
    assert_eq!(next(&q, &mut s, &o), Act(Attack));
    o.screen = "cards".into();
    o.nps = vec![1];
    o.cards = [Some(Color::Arts); 5];
    o.card_owners = [Some(2); 5];
    o.card_affinities = [Some(Affinity::Normal); 5];
    o.card_back = Some([746, 395]);
    (q, s, o)
}
fn step(q: &Quest, s: &mut Battle, o: &mut Observation) -> Decision {
    o.id += 1;
    next(q, s, o)
}
#[test]
fn one_verified_shuffle_never_replays_the_attack_script() {
    for mode in ["no_np_matching", "no_effective"] {
        let (q, mut s, mut o) = prepared(mode);
        assert_eq!(step(&q, &mut s, &mut o), Act(CardBack));
        assert_eq!(step(&q, &mut s, &mut o), Wait);
        o.screen = "battle".into();
        assert_eq!(step(&q, &mut s, &mut o), Act(MasterMenu(true)));
        assert_eq!(step(&q, &mut s, &mut o), Wait);
        o.master_open = Some(true);
        o.master_ready = vec![3];
        assert_eq!(step(&q, &mut s, &mut o), Act(MasterSkill(3)));
        assert_eq!(step(&q, &mut s, &mut o), Wait);
        o.master_ready.clear();
        o.master_spent = vec![3];
        assert_eq!(step(&q, &mut s, &mut o), Act(MasterMenu(false)));
        o.master_open = Some(false);
        assert_eq!(step(&q, &mut s, &mut o), Act(Attack));
        o.screen = "cards".into();
        assert_eq!(step(&q, &mut s, &mut o), Act(Np(1)));
    }
}
#[test]
fn rechecks_details_on_the_new_hand_without_repeating_master_skill() {
    let (mut q, mut s, mut o) = prepared("no_effective");
    q.servant_details = Some(fgo::config::ServantDetails {
        open: [[0, 0, 8, 8], [10, 0, 8, 8], [20, 0, 8, 8]],
        identity: [10, 10, 10, 10],
        tab: [60, 10, 10, 10],
        info: [60, 10, 10, 10],
        close: [90, 20, 10, 10],
        face: [120, 60],
        np_change_turns: vec![],
        np_color: None,
    });
    assert_eq!(step(&q, &mut s, &mut o), Act(CardBack));
    o.screen = "battle".into();
    assert_eq!(step(&q, &mut s, &mut o), Act(MasterMenu(true)));
    o.master_open = Some(true);
    o.master_ready = vec![3];
    assert_eq!(step(&q, &mut s, &mut o), Act(MasterSkill(3)));
    o.master_ready.clear();
    o.master_spent = vec![3];
    assert_eq!(step(&q, &mut s, &mut o), Act(MasterMenu(false)));
    o.master_open = Some(false);
    for n in 1..=3 {
        o.detail_slot = Some(n);
        o.screen = "battle".into();
        assert_eq!(step(&q, &mut s, &mut o), Act(DetailOpen(n)));
        o.screen = "detail_info".into();
        o.detail_pixels = vec![1; 23 * 25];
        assert_eq!(step(&q, &mut s, &mut o), Act(DetailClose(n)));
    }
    o.screen = "battle".into();
    o.details_ready = true;
    o.detail_slot = None;
    assert_eq!(step(&q, &mut s, &mut o), Act(Attack));
    o.screen = "cards".into();
    assert_eq!(step(&q, &mut s, &mut o), Act(Np(1)));
}
#[test]
fn shuffle_requires_the_right_wave_and_cannot_share_master_slot_three() {
    let text = yaml("no_effective");
    assert!(parse(&text.replace("wave: 1, when", "wave: 2, when")).is_err());
    assert!(parse(&text.replace("{np: 1}", "{master_skill: {slot: 3}}")).is_err());
    assert!(parse(&text.replace("mirrored: true", "mirrored: false")).is_err());
    let (mut q, mut s, mut o) = prepared("no_np_matching");
    q.shuffle.as_mut().unwrap().wave = 2;
    assert_eq!(step(&q, &mut s, &mut o), Act(Np(1)));
}
#[test]
fn known_useful_hands_are_kept_and_partial_hands_stop() {
    for mode in ["no_np_matching", "no_effective"] {
        let (q, mut s, mut o) = prepared(mode);
        o.card_affinities[3] = Some(Affinity::Weak);
        o.card_owners[1] = Some(1);
        assert_eq!(step(&q, &mut s, &mut o), Act(Np(1)));
        let (q, mut s, mut o) = prepared(mode);
        o.card_affinities[3] = None;
        o.card_owners[1] = None;
        assert!(matches!(step(&q, &mut s, &mut o), Stop(_)));
    }
}
#[test]
fn card_back_requires_fresh_feedback_and_unchanged_geometry() {
    let (q, mut s, mut o) = prepared("no_effective");
    let mut check = o.clone();
    check.id += 1;
    assert!(mirror::guard(&o, &check, CardBack).is_ok());
    check.card_back = None;
    assert!(mirror::guard(&o, &check, CardBack).is_err());
    check.card_back = o.card_back;
    check.picks = 1;
    assert!(mirror::guard(&o, &check, CardBack).is_err());
    o.card_back = None;
    assert!(matches!(step(&q, &mut s, &mut o), Stop(_)));
}
