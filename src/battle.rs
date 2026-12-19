use crate::{
    Decision,
    Decision::*,
    Intent,
    config::*,
    vision::{CaptureView, CardWidget, Observation},
};

mod cards;
mod shuffle;
mod skill_choices;
pub(crate) mod stage;

struct SwapWitness {
    view: crate::vision::TurnView,
    actor: String,
    slot: u8,
    missing: u8,
}

impl SwapWitness {
    fn check(&mut self, o: &Observation) -> Option<Decision> {
        if !self.view.continues(o) {
            return Some(Stop("交代後の画面が変わりました"));
        }
        if actor_slot(o, &self.actor) == Some(self.slot) {
            self.missing = 0;
            return None;
        }
        if o.front_actors[usize::from(self.slot - 1)].is_some()
            || o.front_actors.iter().flatten().any(|id| id == &self.actor)
        {
            return Some(Stop("交代先の前衛が一致しません"));
        }
        self.missing += 1;
        Some(if self.missing >= 5 {
            Stop("交代後の前衛を再確認できません")
        } else {
            Wait
        })
    }
}

enum Pending {
    Transform {
        key: u8,
        slot: usize,
        before: u8,
        seen: bool,
        geometry: crate::mirror::Geometry,
        origins: crate::vision::CaptureOrigins,
    },
    Servant {
        key: u8,
        target: Option<u8>,
        actor: Option<String>,
    },
    Master {
        slot: u8,
        target: Option<u8>,
        reopened: bool,
    },
    Enemy(u8),
    OrderChange {
        change: OrderChange,
        after_actor: Option<SwapWitness>,
        stage: SwapStage,
        geometry: crate::mirror::Geometry,
        origins: Option<crate::vision::CaptureOrigins>,
    },
}

enum SwapStage {
    Dialog,
    Front,
    Back,
    Return,
}

struct Attack {
    forms: [Option<u8>; 3],
    nps: Vec<u8>,
    auto_nps: Vec<NpCandidate>,
    actors: [Option<String>; 3],
    named_nps: [bool; 3],
}

struct NpCandidate {
    slot: u8,
    actor: Option<String>,
    named: bool,
}

struct NpCheck {
    geometry: crate::mirror::Geometry,
    origins: crate::vision::CaptureOrigins,
    attempts: u8,
}

#[derive(Clone, Copy)]
struct FacePick {
    slot: u8,
    color: Color,
    owner: Option<u8>,
    affinity: Option<Affinity>,
}

struct CardPlan {
    faces: Vec<FacePick>,
    np_colors: [Option<Color>; 3],
    roster: Option<[Option<String>; 3]>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum SkillUse {
    Named(String, u8),
    Unidentified(u8),
}

#[derive(Default)]
pub struct Battle {
    swapped: Option<SwapWitness>,
    last_id: Option<u64>,
    wave: u8,
    turn: u32,
    within: usize,
    step: usize,
    pending: Option<Pending>,
    menu_request: Option<bool>,
    locked_enemy: Option<u8>,
    choose_at_start: bool,
    pub(crate) spell: Option<crate::command_spell::Cast>,
    attack: Option<Attack>,
    hand_view: Option<CaptureView>,
    observing_widgets: bool,
    widget_waits: u8,
    picked: Vec<CardWidget>,
    card_plan: Option<CardPlan>,
    np_check: Option<NpCheck>,
    shuffle: shuffle::Stage,
    details: Option<DetailScan>,
    skill_choice: Option<skill_choices::Cast>,
    skill_uses: std::collections::HashSet<SkillUse>,
    /// The Wave counter of the current stage, to follow unread digits.
    stage: Option<crate::native_vision::StageCounter>,
    /// Set by the runner once it recorded and sent a departure: the frame it
    /// planned on, with its pause epoch and window reacquisitions.
    opening_after: Option<(u64, (u64, u64))>,
    /// The pause epoch and window reacquisitions when this turn was
    /// established or last read. An unread frame needs the same.
    marks: Option<(u64, u64)>,
    /// The first of two identical frames before an unread advance.
    candidate: Option<Observation>,
    /// The frame id and stage attributed to the last unread frame.
    attributed: Option<(u64, u8, u32)>,
    unread: Option<&'static str>,
}
impl Battle {
    /// Allow the first operable battle after frame `after` to start at Wave 1,
    /// turn 1 even when its digits stay below the template floor. Only the
    /// runner calls this, right after it recorded and sent a departure.
    /// `after` is the frame the departure was planned on, and `marks` its
    /// pause epoch and window reacquisitions.
    pub fn arm_opening(&mut self, after: u64, marks: (u64, u64)) {
        self.opening_after = Some((after, marks));
    }

    /// No turn of this battle has started yet.
    pub fn awaiting_opening(&self) -> bool {
        self.turn == 0
    }

    /// The Wave and turn attributed to frame `id`, if it had unread digits.
    pub fn attributed(&self, id: u64) -> Option<(u8, u32)> {
        self.attributed
            .filter(|(frame, _, _)| *frame == id)
            .map(|(_, wave, turn)| (wave, turn))
    }

    /// Why the last frame with unread digits was not attributed.
    pub fn unread_reason(&self) -> Option<&'static str> {
        self.unread
    }

    /// The stop reason for an unread frame that the battle has not seen.
    pub fn unread_waiting_reason(&self) -> &'static str {
        stage::waiting_reason(self)
    }

    pub(crate) fn skill_choice_pending(&self) -> bool {
        self.skill_choice.is_some()
    }

    // Resume a verified prefix of untargeted servant skills. Require a
    // locked enemy and positive evidence for every remaining servant skill.
    pub(crate) fn after_partial_skills(
        actions: &[Action],
        o: &Observation,
    ) -> anyhow::Result<Self> {
        let Some(Action::EnemyTarget { enemy_target }) = actions.first() else {
            anyhow::bail!("敵指定なし")
        };
        let n = *enemy_target;
        anyhow::ensure!(
            o.visible_enemy(n)
                && o.enemy_target == Some(n)
                && !o.spent.is_empty()
                && o.master_spent.is_empty()
                && o.master_open == Some(false),
            "途中再開時の敵・マスター状態不一致"
        );
        let mut keys = Vec::new();
        for a in &actions[1..] {
            match a {
                Action::Skill { skill } if skill.target.is_none() => keys.push(skill.key()),
                _ => break,
            }
        }
        let used = o.spent.len();
        anyhow::ensure!(
            used < keys.len()
                && keys[used..].iter().all(|k| o.ready.contains(k))
                && o.spent.iter().all(|k| !o.ready.contains(k))
                && actions[1 + keys.len()..]
                    .iter()
                    .all(|a| matches!(a, Action::MasterSkill { .. } | Action::Np { .. })),
            "残りスキルを確認できません"
        );
        keys[..used].sort_unstable();
        anyhow::ensure!(keys[..used] == o.spent, "使用済みスキルの順序不一致");
        Ok(Self {
            step: used + 1,
            locked_enemy: Some(n),
            wave: 1,
            turn: 1,
            stage: o.stage.clone(),
            marks: Some(stage::marks(o)),
            ..Default::default()
        })
    }

    // Recover a complete, unambiguous set of buffs. Never replay a skill.
    pub(crate) fn after_buffs(actions: &[Action], o: &Observation) -> anyhow::Result<Self> {
        Self::verified_completed_buffs(actions, o, false)
    }

    /// Only the explicit takeover command may attest the target of an
    /// already applied skill; ordinary automatic resume still rejects it.
    pub(crate) fn verified_completed_buffs(
        actions: &[Action],
        o: &Observation,
        confirmed_targets: bool,
    ) -> anyhow::Result<Self> {
        let step = actions
            .iter()
            .position(|a| matches!(a, Action::Np { .. }))
            .ok_or_else(|| anyhow::anyhow!("宝具手順なし"))?;
        let mut locked_enemy = None;
        let mut skills = Vec::new();
        let mut master = Vec::new();
        for action in &actions[..step] {
            match action {
                Action::EnemyTarget { enemy_target: n }
                    if locked_enemy.is_none()
                        && o.visible_enemy(*n)
                        && o.enemy_target == Some(*n) =>
                {
                    locked_enemy = Some(*n)
                }
                Action::Skill { skill } if skill.target.is_none() || confirmed_targets => {
                    skills.push(skill.key())
                }
                Action::MasterSkill { master_skill: m }
                    if m.target.is_none() && m.order_change.is_none() && m.choice.is_none() =>
                {
                    master.push(m.slot)
                }
                _ => anyhow::bail!("ターゲットまたは手順が不明"),
            }
        }
        skills.sort_unstable();
        master.sort_unstable();
        anyhow::ensure!(
            !skills.is_empty()
                && skills == o.spent
                && master == o.master_spent
                && skills.iter().all(|i| !o.ready.contains(i))
                && master.iter().all(|i| !o.master_ready.contains(i))
                && actions[step..]
                    .iter()
                    .all(|a| matches!(a, Action::Np { .. })),
            "スキル使用状態が手順と不一致"
        );
        Ok(Self {
            step,
            locked_enemy,
            wave: 1,
            turn: 1,
            stage: o.stage.clone(),
            marks: Some(stage::marks(o)),
            ..Default::default()
        })
    }
}
pub fn next(q: &Quest, s: &mut Battle, o: &Observation) -> Decision {
    if o.screen == "win" && s.spell.is_none() {
        return Done;
    }
    if s.last_id.is_some_and(|id| id >= o.id) {
        return Wait;
    }
    s.last_id = Some(o.id);
    // Unread digits become an ordinary battle at the attributed stage. Every
    // check below then compares that stage. Pre-send checks use raw frames.
    let read_digits = o.screen == "battle";
    let attributed;
    let o = if o.screen == stage::UNREAD {
        match stage::attribute(q, s, o) {
            Ok(frame) => {
                attributed = frame;
                &attributed
            }
            Err(decision) => return decision,
        }
    } else {
        s.unread = None;
        o
    };
    // A verified cooldown proves a cast, not who now occupies the slot.
    // Bind all remaining actions in this turn to the replacement's nameplate.
    if let Some(witness) = &mut s.swapped {
        if o.screen == "cards" || (o.screen == "battle" && o.turn == Some(s.turn)) {
            if let Some(decision) = witness.check(o) {
                return decision;
            }
        } else if matches!(o.screen.as_str(), "unknown" | "skill_animation" | "loading")
            && !witness.view.continues(o)
        {
            return Stop("交代後の画面が変わりました");
        }
    }
    if let Some(spell) = &mut s.spell {
        if let Some(decision) = spell.advance(o) {
            return decision;
        }
        s.spell = None;
        s.step += 1;
    }
    if let Some(cast) = &mut s.skill_choice {
        if let Some(decision) = cast.advance(q, o) {
            return decision;
        }
        s.skill_choice = None;
        match &mut s.pending {
            Some(Pending::Servant { target, .. } | Pending::Master { target, .. })
                if target.is_some() =>
            {
                // Leave the pending cast in place for ordinary cooldown verification.
                *target = None;
            }
            // The master picker has closed. The pending cast still has
            // to prove its cooldown before advancing the action cursor.
            Some(
                Pending::Servant { target: None, .. }
                | Pending::Master { target: None, .. }
                | Pending::Transform { .. },
            ) => {}
            None => s.step += 1,
            _ => return Stop("対象選択後のスキルが不明です"),
        }
    } else if matches!(o.screen.as_str(), "skill_choice" | "skill_choice_uncertain") {
        return Stop("予定外の選択式スキル");
    }
    if let Some(scan) = &mut s.details {
        if o.geometry != scan.geometry || o.capture_origins != scan.origins {
            return Stop("詳細確認中に表示位置が変更されました");
        }
        if o.screen == "battle" {
            if !scan.closing {
                return Wait;
            }
            if o.turn != Some(s.turn)
                || o.wave != Some(s.wave)
                || (scan.slot < 3 && o.detail_slot != Some(scan.slot + 1))
                || (scan.slot == 3 && !o.details_ready)
            {
                return Stop("詳細確認後に前衛が一致しません");
            }
            s.details = None;
            if o.master_open != Some(false)
                || s.locked_enemy
                    .is_some_and(|n| o.enemy_target != Some(n) || !o.visible_enemy(n))
            {
                return Stop("詳細確認後に魔術礼装または敵の状態が変わりました");
            }
            return open_hand(s, o, true);
        } else if o.detail_slot != Some(scan.slot) {
            return Stop("詳細の前衛が一致しません");
        } else if scan.closing {
            return Wait;
        } else if o.screen == "detail_tab" {
            if scan.tab_requested {
                return Wait;
            }
            scan.tab_requested = true;
            return Act(Intent::DetailInfo(scan.slot));
        } else if o.screen == "detail_info" && o.detail_pixels.len() == 23 * 25 {
            scan.closing = true;
            return Act(Intent::DetailClose(scan.slot));
        } else {
            return Stop("詳細の状態が不明です");
        }
    }
    if let Some(check) = &s.np_check
        && (o.screen != "cards"
            || o.geometry != check.geometry
            || o.capture_origins.as_ref() != Some(&check.origins)
            || (o.selected_widgets.is_none() && usize::from(o.picks) != s.picked.len()))
    {
        return Stop("宝具再確認中に画面・選択数が変化");
    }
    if let Some(decision) = shuffle::advance(s, o) {
        if decision == Act(Intent::Attack) {
            return open_hand(s, o, q.detail_scan().is_some());
        }
        return decision;
    }
    if (o.screen == "order_change" || matches!(s.pending, Some(Pending::OrderChange { .. })))
        && let Some(decision) = advance_order_change(s, o)
    {
        return decision;
    }
    if o.screen == "target" {
        if let Some(Pending::Servant { target, .. } | Pending::Master { target, .. }) =
            &mut s.pending
            && let Some(n) = target.take()
        {
            return Act(Intent::Target(n));
        }
        return Wait;
    }
    if o.screen == "battle" {
        let (Some(wave), Some(turn)) = (o.wave, o.turn) else {
            return Stop("Waveまたはターン不明");
        };
        if let Some(stop) = stage::contradicts(q, s, o, wave) {
            return stop;
        }
        if turn != s.turn {
            if turn != s.turn + 1
                || wave == 0
                || wave < s.wave
                || wave > s.wave.saturating_add(1)
                || (s.turn > 0 && s.picked.len() != 3)
                || (s.observing_widgets
                    && !s.hand_view.as_ref().is_some_and(|view| view.continues(o)))
            {
                return Stop("戦闘進行が一致しません");
            }
            let within = if s.wave == wave { s.within + 1 } else { 0 };
            *s = Battle {
                shuffle: s.shuffle,
                choose_at_start: q.auto_choose_target,
                wave,
                turn,
                within,
                last_id: Some(o.id),
                stage: stage::baseline(o, s.stage.as_ref()),
                attributed: s.attributed,
                marks: Some(stage::marks(o)),
                ..Default::default()
            };
        } else if wave != s.wave || turn == 0 {
            return Stop("Wave不一致");
        } else if read_digits {
            // Read digits confirm the turn again, also after a pause.
            s.marks = Some(stage::marks(o));
        }
    } else if o.screen != "cards" || s.attack.is_none() {
        return Stop("予期しない戦闘画面");
    }
    let start = q.turns.partition_point(|t| t.wave < s.wave);
    let turns = &q.turns[start..];
    let turns = &turns[..turns.partition_point(|t| t.wave == s.wave)];
    let (actions, auto_casts, cards_before_np, mut policy) = if let Some(t) = turns.get(s.within) {
        (
            t.actions.as_slice(),
            &t.auto_casts,
            usize::from(t.cards_before_np),
            q.card_policy(
                s.wave,
                t.card_priority,
                t.chain_priority.as_deref(),
                t.rearrange_cards,
                t.brave_chain,
                t.servant_priority.as_deref(),
            ),
        )
    } else {
        let Some(last) = turns.last() else {
            return Stop("Waveの戦闘手順なし");
        };
        let Some(f) = &last.if_enemies_remain else {
            return Stop("追撃指定なし");
        };
        if s.within - turns.len() >= f.max_turns as usize {
            return Stop("追撃上限");
        }
        if q.mirrored && o.screen == "battle" && o.master_open != Some(false) {
            return Stop("追撃時の戦闘画面を確認できません");
        }
        (
            &[][..],
            &f.auto_casts,
            0,
            q.card_policy(
                s.wave,
                f.card_priority,
                f.chain_priority.as_deref(),
                f.rearrange_cards,
                f.brave_chain,
                f.servant_priority.as_deref(),
            ),
        )
    };
    if o.screen == "battle" {
        if s.attack.is_some() {
            return Wait;
        }
        // An explicit target in the active route takes precedence, even when
        // it is chosen after a skill. Follow-up turns have no explicit actions.
        if s.choose_at_start && !actions.iter().any(Action::targets_enemy) {
            if let Some(decision) = choose_at_start(s, o) {
                return decision;
            }
            s.choose_at_start = false;
        }
        let decision = prepare(actions, auto_casts, s, o, q);
        if q.mirrored
            && matches!(decision, Act(Intent::Skill(..) | Intent::MasterSkill(_)))
            && let Some(
                Pending::Servant {
                    target: Some(slot), ..
                }
                | Pending::Master {
                    target: Some(slot), ..
                },
            ) = &s.pending
        {
            let Some(cast) = skill_choices::Cast::single(*slot, q, o, s.wave, s.turn) else {
                return Stop("味方対象のダイアログが未登録です");
            };
            s.skill_choice = Some(cast);
        }
        return decision;
    }
    let picks = s.picked.len();
    if usize::from(o.picks) > picks {
        return Stop("カード選択数不一致");
    }
    if let Some(selected) = o.selected_widgets {
        s.observing_widgets = true;
        if !s.hand_view.as_ref().is_some_and(|view| view.continues(o)) {
            return Stop("カード選択中に画面位置が変わりました");
        }
        if selected.iter().enumerate().any(|(index, observed)| {
            observed
                .as_ref()
                .is_some_and(|widget| s.picked.get(index) != Some(widget))
        }) {
            return Stop("選択済みカードの位置または順番が不一致");
        }
        if picks < 3 && (usize::from(o.picks) < picks || !o.card_selection_complete()) {
            s.widget_waits = s.widget_waits.saturating_add(1);
            return if s.widget_waits >= 5 {
                Stop("選択済みカードの位置を5回の画面取得で確認できません")
            } else {
                Wait
            };
        }
        s.widget_waits = 0;
    } else if s.observing_widgets {
        return Stop("選択済みカードの位置を確認できません");
    }
    if usize::from(o.picks) < picks || picks == 3 {
        return Wait;
    }
    let attack = s.attack.as_mut().unwrap();
    // Portraits can still be animating after the card controls appear.
    // Never combine partial detections or retry an input.
    let nps_picked = picks.saturating_sub(cards_before_np).min(attack.nps.len());
    let required = &attack.nps[nps_picked..];
    if required
        .iter()
        .any(|&slot| !actor_matches(o, slot, attack.actors[usize::from(slot - 1)].as_deref()))
    {
        return Stop("カード選択中に自動宝具の発動元が変わりました");
    }
    if required.iter().any(|n| {
        let ready = if attack.named_nps[usize::from(*n - 1)] {
            &o.spam_nps
        } else {
            &o.nps
        };
        !ready.contains(n)
    }) {
        if q.mirrored
            && let Some(origins) = &o.capture_origins
        {
            let check = s.np_check.get_or_insert_with(|| NpCheck {
                geometry: o.geometry.clone(),
                origins: origins.clone(),
                attempts: 0,
            });
            check.attempts += 1;
            eprintln!(
                "宝具照合 {}/5 必要枠 {:?} 検出枠 {:?} 選択済み {}",
                check.attempts, required, o.nps, o.picks
            );
            if check.attempts < 5 {
                return Wait;
            }
            return Stop("予定の宝具を5回の画面取得で確認できません");
        }
        return Stop("宝具使用不可");
    }
    if let Some(check) = s.np_check.take() {
        eprintln!("宝具照合成功 再確認{}回 検出枠 {:?}", check.attempts, o.nps);
    }
    for rule in attack.auto_nps.drain(..) {
        if attack.nps.len() + cards_before_np == 3 {
            break;
        }
        let ready = if rule.named { &o.spam_nps } else { &o.nps };
        if !attack.nps.contains(&rule.slot)
            && ready.contains(&rule.slot)
            && actor_matches(o, rule.slot, rule.actor.as_deref())
        {
            attack.nps.push(rule.slot);
            attack.actors[usize::from(rule.slot - 1)] = rule.actor;
            attack.named_nps[usize::from(rule.slot - 1)] = rule.named;
        }
    }
    let planned = &attack.nps;
    for &slot in &planned[nps_picked..] {
        if let Some(spec) = q
            .transformation_forms
            .get(&slot)
            .filter(|_| q.uses_form(slot))
        {
            let i = usize::from(slot - 1);
            let Some(form @ 0..=1) = attack.forms[i] else {
                return Stop("宝具の発動元の形態が不明です");
            };
            if o.np_colors[i] != Some(spec.np_colors[usize::from(form)]) {
                return Stop("前衛の形態と宝具色が一致しません");
            }
        }
    }
    if let Some(decision) = shuffle::consider(q.shuffle, s.wave, &mut s.shuffle, planned, o) {
        return decision;
    }
    let remaining = &planned[nps_picked..];
    let faces_picked = picks - nps_picked;
    let servant_priority = policy.servants.unwrap_or_default();
    let ranked = !servant_priority.is_empty();
    let needed = 3 - planned.len();
    if ranked && needed > 0 && !o.card_owner_roster_verified {
        return Stop("通常カードの前衛3人を一意に照合できません");
    }
    if let Some(plan) = &s.card_plan {
        if plan
            .roster
            .as_ref()
            .is_some_and(|roster| roster != &o.front_actors)
        {
            return Stop("カード選択中に優先する前衛の本人照合が変化");
        }
        if plan.faces[faces_picked..].iter().any(|card| {
            let i = usize::from(card.slot - 1);
            o.cards[i] != Some(card.color)
                || card
                    .affinity
                    .is_some_and(|a| o.card_affinities[i] != Some(a))
                || card
                    .owner
                    .is_some_and(|owner| o.card_owners[i] != Some(owner))
        }) {
            return Stop("カード選択中に手札が変化");
        }
        if remaining.iter().any(|&slot| {
            let i = usize::from(slot - 1);
            plan.np_colors[i].is_some_and(|color| o.np_colors[i] != Some(color))
        }) {
            return Stop("カード選択中に宝具の色が変化");
        }
    }
    let next_np = remaining.first().filter(|_| picks >= cards_before_np);
    let only_listed_owners = policy.servants.is_none() && !q.card_owner_priority.is_empty();
    let fga_without_chains = policy.fga_without_chains;
    let preferred_np_owner = if fga_without_chains && policy.brave == BraveChain::WithNp {
        planned.first().copied()
    } else {
        None
    };
    let need_owner = ranked || only_listed_owners || preferred_np_owner.is_some();
    let need_affinity = policy.priority.uses_affinity();
    let rearrange = policy.rearrange
        && planned.len() <= 1
        && cards_before_np <= 1
        && (!fga_without_chains || cards_before_np == 0 || preferred_np_owner.is_some());
    policy.brave = policy.brave.for_np_count(planned.len());
    if s.card_plan.is_none()
        && needed > 0
        && (need_owner
            || need_affinity
            || !policy.chains.is_empty()
            || policy.brave != BraveChain::None
            || rearrange
            || next_np.is_none())
    {
        if ranked
            && o.cards
                .iter()
                .zip(o.disabled_cards)
                .any(|(color, disabled)| color.is_none() && !disabled)
        {
            return Stop("使用可能な通常カードの色を確認できません");
        }
        let Some(resolved_slots) = cards::servant_slots(servant_priority, &o.front_actors) else {
            return Stop("優先する前衛の本人または枠を一意に確認できません");
        };
        let owner_order = if only_listed_owners {
            q.card_owner_priority.as_slice()
        } else {
            &resolved_slots
        };
        let owner_rank = |owner| owner_order.iter().position(|&slot| Some(slot) == owner);
        let mut known: Vec<_> = o
            .cards
            .into_iter()
            .enumerate()
            .filter_map(|(i, color)| {
                let color = color?;
                let owner = o.card_owners[i].filter(|n| (1..=3).contains(n));
                (!only_listed_owners || owner_rank(owner).is_some()).then_some(FacePick {
                    slot: i as u8 + 1,
                    color,
                    owner,
                    affinity: o.card_affinities[i].filter(|_| need_affinity),
                })
            })
            .collect();
        if known.len() < needed {
            return Stop(if ranked || only_listed_owners {
                "指定した前衛の通常カードを必要枚数確認できません"
            } else {
                "必要な通常カードを識別できません"
            });
        }
        if ranked && known.iter().any(|card| card.owner.is_none()) {
            return Stop("優先順に必要な通常カードの前衛枠を確認できません");
        }
        if need_affinity && known.iter().any(|card| card.affinity.is_none()) {
            return Stop("通常カードの相性を確認できません");
        }
        known.sort_by_key(|card| {
            let owner_rank = owner_rank(card.owner);
            (
                preferred_np_owner.is_some_and(|slot| card.owner != Some(slot)),
                owner_rank.unwrap_or(owner_order.len()),
                if ranked && owner_rank.is_none() {
                    None
                } else {
                    policy.priority.rank(card.color, card.affinity)
                },
            )
        });
        let avoid_by_owner = fga_without_chains && policy.brave == BraveChain::Avoid;
        let selection = if avoid_by_owner {
            cards::fga_avoid(&known, needed, policy.rearrange)
        } else {
            cards::choose(&known, &policy, planned, &o.np_colors)
        };
        let Some(cards::Selection {
            mut faces,
            chain,
            verify_owner,
        }) = selection
        else {
            return Stop("Brave チェイン回避に必要な前衛を確認できません");
        };
        if rearrange && !avoid_by_owner {
            let end = faces.len();
            faces.swap(end - 2, end - 1);
        }
        if !need_owner && !verify_owner {
            for face in &mut faces {
                face.owner = None;
            }
        }
        let mut np_colors = [None; 3];
        if chain.is_some_and(|kind| kind != Chain::Brave) {
            for &slot in planned {
                let i = usize::from(slot - 1);
                np_colors[i] = o.np_colors[i];
            }
        }
        let roster = servant_priority
            .iter()
            .any(|target| matches!(target, ServantTarget::Named { .. }))
            .then(|| o.front_actors.clone());
        s.card_plan = Some(CardPlan {
            faces,
            np_colors,
            roster,
        });
    }
    let (widget, intent) = match next_np {
        Some(&slot) => (CardWidget::Np(slot), Intent::Np(slot)),
        None => {
            let slot = s.card_plan.as_ref().unwrap().faces[faces_picked].slot;
            (CardWidget::Face(slot), Intent::Card(slot))
        }
    };
    s.picked.push(widget);
    Act(intent)
}

fn advance_order_change(s: &mut Battle, o: &Observation) -> Option<Decision> {
    use OrderChangeRow as Row;
    use SwapStage::*;

    let Some(Pending::OrderChange {
        change,
        after_actor,
        stage,
        geometry,
        origins,
    }) = &mut s.pending
    else {
        return Some(Stop("予定外のオーダーチェンジ"));
    };
    if after_actor.as_ref().is_some_and(|w| !w.view.continues(o)) {
        return Some(Stop("交代中の画面が変わりました"));
    }
    if &o.geometry != geometry || &o.capture_origins != origins {
        return Some(Stop("オーダーチェンジ中に画面位置が変わりました"));
    }
    if matches!(o.screen.as_str(), "unknown" | "loading" | "skill_animation") {
        return Some(Wait);
    }
    if o.screen == "battle"
        && o.wave == Some(s.wave)
        && o.turn == Some(s.turn)
        && s.locked_enemy
            .is_none_or(|n| o.visible_enemy(n) && o.enemy_target == Some(n))
    {
        return match stage {
            Dialog if !o.master_spent.contains(&3) => Some(Wait),
            Return => {
                if let Some(witness) = after_actor
                    && let Some(decision) = witness.check(o)
                {
                    return Some(decision);
                }
                s.swapped = after_actor.take();
                s.pending = Some(Pending::Master {
                    slot: 3,
                    target: None,
                    reopened: false,
                });
                None
            }
            _ => Some(Stop("オーダーチェンジの成立を確認できません")),
        };
    }
    if o.screen != "order_change" {
        return Some(Stop("オーダーチェンジと画面が一致しません"));
    }
    let Some(selection) = o.order_change else {
        return Some(Stop("オーダーチェンジの選択枠が不明"));
    };
    let change = *change;
    Some(match stage {
        Dialog if selection.before_select(change, Row::Front) => {
            *stage = Front;
            Act(Intent::OrderChangeSelect(change, Row::Front))
        }
        Front if selection.before_select(change, Row::Back) => {
            *stage = Back;
            Act(Intent::OrderChangeSelect(change, Row::Back))
        }
        Front if selection.before_select(change, Row::Front) => Wait,
        Back if selection.matches(change) => {
            *stage = Return;
            Act(Intent::OrderChangeConfirm(change))
        }
        Back if selection.before_select(change, Row::Back) => Wait,
        Return if selection.matches(change) => Wait,
        _ => Stop("オーダーチェンジの選択枠が手順と不一致"),
    })
}

fn menu(s: &mut Battle, open: bool) -> Decision {
    s.menu_request = Some(open);
    Act(Intent::MasterMenu(open))
}

fn acknowledge(s: &mut Battle, o: &Observation) -> Option<Decision> {
    if let Some(expected) = s.menu_request {
        if o.master_open != Some(expected) {
            return Some(Wait);
        }
        s.menu_request = None;
    }
    if let Some(pending) = &mut s.pending {
        match pending {
            Pending::Transform {
                key,
                slot,
                before,
                seen,
                geometry,
                origins,
            } => {
                if o.geometry != *geometry
                    || o.capture_origins.as_ref() != Some(origins)
                    || o.screen_overlap
                {
                    return Some(Stop("変身の確認中に表示が変わりました"));
                }
                if o.master_open != Some(false)
                    || !o.spent.contains(key)
                    || o.ready.contains(key)
                    || o.forms[*slot] != Some(1 - *before)
                {
                    if *seen {
                        return Some(Stop("変身後の形態が安定しません"));
                    }
                    return Some(Wait);
                }
                if !*seen {
                    *seen = true;
                    return Some(Wait);
                }
            }
            Pending::Servant { key, target, actor } => {
                if let Some(actor) = actor {
                    let slot = (*key - 1) / 3 + 1;
                    if actor_slot(o, actor).is_some_and(|found| found != slot)
                        || o.front_actors[usize::from(slot - 1)]
                            .as_ref()
                            .is_some_and(|found| found != actor)
                    {
                        return Some(Stop("自動スキルの発動元が変わりました"));
                    }
                    if actor_slot(o, actor) != Some(slot) {
                        return Some(Wait);
                    }
                }
                let (ready, spent) = if actor.is_some() {
                    (&o.spam_ready, &o.spam_spent)
                } else {
                    (&o.ready, &o.spent)
                };
                if target.is_some() || !spent.contains(key) || ready.contains(key) {
                    return Some(Wait);
                }
            }
            Pending::Master {
                slot,
                target,
                reopened,
            } => {
                if target.is_some() {
                    return Some(Wait);
                }
                // The menu may collapse on activation. Reopen once to check
                // cooldown, never replay the cast on a delayed frame.
                let visible_cooldown = o.master_open == Some(false)
                    && o.capture_origins.is_some()
                    && o.master_spent.contains(slot)
                    && !o.master_ready.contains(slot);
                if o.master_open == Some(false) && !*reopened && !visible_cooldown {
                    *reopened = true;
                    return Some(menu(s, true));
                }
                if (o.master_open != Some(true) && !visible_cooldown)
                    || !o.master_spent.contains(slot)
                    || o.master_ready.contains(slot)
                {
                    return Some(Wait);
                }
            }
            Pending::OrderChange { .. } => return Some(Wait),
            Pending::Enemy(n) => {
                if !o.visible_enemy(*n) || o.enemy_target != Some(*n) {
                    return Some(Wait);
                }
                s.locked_enemy = Some(*n);
            }
        }
        s.pending = None;
        s.step += 1;
    }
    None
}

fn prepare_transform(
    s: &mut Battle,
    o: &Observation,
    servant: u8,
    key: u8,
) -> Result<(), Decision> {
    let slot = usize::from(servant - 1);
    let (Some(before @ 0..=1), Some(origins)) = (o.forms[slot], o.capture_origins.clone()) else {
        return Err(Stop("変身前の形態を確認できません"));
    };
    if !ready_skill(o, key) || o.master_open != Some(false) || o.screen_overlap {
        return Err(Stop("変身スキルを使用できません"));
    }
    s.pending = Some(Pending::Transform {
        key,
        slot,
        before,
        seen: false,
        geometry: o.geometry.clone(),
        origins,
    });
    Ok(())
}

fn ready_skill(o: &Observation, key: u8) -> bool {
    o.ready.contains(&key) && !o.spent.contains(&key)
}

fn note_skill(s: &mut Battle, o: &Observation, front: u8, slot: u8) -> SkillUse {
    let key = (front - 1) * 3 + slot;
    let actor = o.front_actors[usize::from(front - 1)]
        .as_ref()
        .filter(|actor| actor_slot(o, actor) == Some(front));
    let used = actor.map_or(SkillUse::Unidentified(key), |id| {
        SkillUse::Named(id.clone(), slot)
    });
    // Keep legacy casts indexed by their confirmed actor for later named rules.
    s.skill_uses.insert(used.clone());
    used
}

fn cast_skill(s: &mut Battle, o: &Observation, skill: &Skill, named: bool) -> Decision {
    let used = note_skill(s, o, skill.servant, skill.slot);
    s.pending = Some(Pending::Servant {
        key: skill.key(),
        target: skill.target,
        actor: match used {
            SkillUse::Named(id, _) if named => Some(id),
            _ => None,
        },
    });
    Act(Intent::Skill(skill.servant, skill.slot))
}

fn actor_slot(o: &Observation, actor: &str) -> Option<u8> {
    let mut found = o
        .front_actors
        .iter()
        .enumerate()
        .filter(|(_, id)| id.as_deref() == Some(actor));
    let front = found.next()?.0;
    found.next().is_none().then_some(front as u8 + 1)
}

fn actor_matches(o: &Observation, slot: u8, actor: Option<&str>) -> bool {
    actor.is_none_or(|id| actor_slot(o, id) == Some(slot))
}

fn priority_selected(o: &Observation) -> bool {
    o.enemy_target
        .is_some_and(|n| o.visible_enemy(n) && o.priority_enemies.contains(&n))
}

fn spam_matches(o: &Observation, wave: u8, waves: Option<&[u8]>, mode: SpamMode) -> bool {
    spam_wave(waves, wave) && (matches!(mode, SpamMode::Always) || priority_selected(o))
}

fn auto_matches(
    o: &Observation,
    slot: Option<u8>,
    actor_slot: u8,
    condition: &AutoCondition,
) -> bool {
    slot.is_none_or(|n| o.visible_enemy(n) && o.enemy_target == Some(n))
        && (!condition.priority_enemy || priority_selected(o))
        && actor_matches(o, actor_slot, condition.actor.as_deref())
}

struct DetailScan {
    slot: u8,
    geometry: crate::mirror::Geometry,
    origins: Option<crate::vision::CaptureOrigins>,
    tab_requested: bool,
    closing: bool,
}
// Keep the opening selection separate from the scripted action index.
// While waiting for its acknowledgement, never switch to a new candidate.
fn choose_at_start(s: &mut Battle, o: &Observation) -> Option<Decision> {
    if o.master_open != Some(false) {
        return Some(Stop("敵の自動選択時に戦闘画面を確認できません"));
    }
    if let Some(slot) = s.locked_enemy {
        return (!(o.visible_enemy(slot) && o.enemy_target == Some(slot))).then_some(Wait);
    }
    if !o.enemy_target.is_some_and(|n| o.visible_enemy(n))
        || o.priority_enemies
            .iter()
            .any(|&n| !(1..=3).contains(&n) || !o.visible_enemy(n))
    {
        return Some(Stop("敵の位置または選択状態が不明"));
    }
    let slot = *o.priority_enemies.iter().max()?;
    s.locked_enemy = Some(slot);
    (o.enemy_target != Some(slot)).then_some(Act(Intent::EnemyTarget(slot)))
}

fn prepare(
    actions: &[Action],
    auto_casts: &AutoCasts,
    s: &mut Battle,
    o: &Observation,
    q: &Quest,
) -> Decision {
    if let Some(decision) = acknowledge(s, o) {
        return decision;
    }
    let controls = actions.iter().any(|a| {
        matches!(
            a,
            Action::MasterSkill { .. } | Action::EnemyTarget { .. } | Action::AutoTarget { .. }
        )
    });
    if controls && o.master_open.is_none() {
        return Stop("マスタースキルの開閉不明");
    }
    if !controls && o.master_open == Some(true) {
        return Stop("予定外のマスタースキル表示");
    }
    loop {
        let action = actions.get(s.step);
        let chosen = match action {
            Some(Action::EnemyTarget { enemy_target }) => Some(*enemy_target),
            Some(Action::AutoTarget { auto_target }) => {
                let Some(slot) = auto_target.iter().find(|n| o.priority_enemies.contains(n)) else {
                    return Stop("優先敵の表示を確認できません");
                };
                Some(*slot)
            }
            _ => None,
        };
        if let Some(n) = chosen {
            if !o.visible_enemy(n) {
                return Stop("敵の位置または選択状態が不明");
            }
            if o.enemy_target == Some(n) {
                s.locked_enemy = Some(n);
                s.step += 1;
                continue;
            }
        } else if s
            .locked_enemy
            .is_some_and(|n| !o.visible_enemy(n) || o.enemy_target != Some(n))
        {
            return Stop("指定した敵からターゲットが変わりました");
        }
        return match action {
            Some(Action::CommandSpell {
                command_spell_np: slot,
            }) => {
                if o.master_open == Some(true) {
                    return menu(s, false);
                }
                let Some(cast) = crate::command_spell::Cast::open(o, *slot) else {
                    return Stop("令呪の残数または対象が不明です");
                };
                s.spell = Some(cast);
                Act(Intent::CommandSpell(
                    crate::command_spell::Stage::Open,
                    *slot,
                ))
            }
            Some(Action::MasterSkill { master_skill: m }) => {
                if o.master_open == Some(false) {
                    return menu(s, true);
                }
                if !o.can_cast_master(m.slot) {
                    return Stop("マスタースキル使用不可");
                }
                if let Some(change) = m.order_change {
                    let after_actor = if let Some(actor) = &m.after_actor {
                        let Some(view) = crate::vision::TurnView::capture(o) else {
                            return Stop("交代前の画面が不明です");
                        };
                        if o.front_actors.iter().flatten().any(|id| id == actor) {
                            return Stop("交代前に控えと前衛を区別できません");
                        }
                        Some(SwapWitness {
                            view,
                            actor: actor.clone(),
                            slot: change.front(),
                            missing: 0,
                        })
                    } else {
                        None
                    };
                    s.pending = Some(Pending::OrderChange {
                        change,
                        after_actor,
                        stage: SwapStage::Dialog,
                        geometry: o.geometry.clone(),
                        origins: o.capture_origins.clone(),
                    });
                    return Act(Intent::OrderChangeSkill);
                }
                if let Some(choice) = &m.choice {
                    let Some(cast) = skill_choices::Cast::picker(choice.clone(), o, s.wave, s.turn)
                    else {
                        return Stop("魔術礼装の選択画面の基準が不明です");
                    };
                    s.skill_choice = Some(cast);
                }
                s.pending = Some(Pending::Master {
                    slot: m.slot,
                    target: m.target,
                    reopened: false,
                });
                Act(Intent::MasterSkill(m.slot))
            }
            _ if o.master_open == Some(true) => menu(s, false),
            Some(Action::EnemyTarget { .. } | Action::AutoTarget { .. }) => {
                let Some(n) = chosen else {
                    return Stop("敵の位置が不明");
                };
                s.pending = Some(Pending::Enemy(n));
                Act(Intent::EnemyTarget(n))
            }
            Some(Action::Transform { transform: skill }) => {
                if let Err(stop) = prepare_transform(s, o, skill.servant, skill.key()) {
                    return stop;
                }
                note_skill(s, o, skill.servant, skill.slot);
                Act(Intent::Skill(skill.servant, skill.slot))
            }
            Some(Action::Skill { skill }) => {
                if !ready_skill(o, skill.key()) {
                    return Stop("スキル使用不可");
                }
                cast_skill(s, o, skill, false)
            }
            Some(Action::SkillChoice { skill_choice }) => {
                if !ready_skill(o, skill_choice.key()) {
                    return Stop("選択式スキル使用不可");
                }
                let Some(cast) = skill_choices::Cast::begin(skill_choice, o, s.wave, s.turn) else {
                    return Stop("選択式スキルを開始する画面が不明です");
                };
                if skill_choice.transform
                    && let Err(stop) =
                        prepare_transform(s, o, skill_choice.servant, skill_choice.key())
                {
                    return stop;
                }
                s.skill_choice = Some(cast);
                note_skill(s, o, skill_choice.servant, skill_choice.slot);
                Act(Intent::SkillChoiceOpen(
                    skill_choice.servant,
                    skill_choice.slot,
                ))
            }
            Some(Action::Np { .. }) | None => {
                s.step = s.step.max(actions.len());
                if o.master_open == Some(false) {
                    while let Some(rule) = auto_casts.skills.get(s.step - actions.len()) {
                        let key = rule.skill.key();
                        if ready_skill(o, key)
                            && auto_matches(o, rule.if_enemy_target, rule.skill.servant, &rule.when)
                            && !actions.iter().any(|a| a.servant_skill_key() == Some(key))
                        {
                            return cast_skill(s, o, &rule.skill, false);
                        }
                        s.step += 1;
                    }
                    for (i, actor) in o.front_actors.iter().enumerate() {
                        let front = i as u8 + 1;
                        let Some(id) = actor.as_ref().filter(|id| actor_slot(o, id) == Some(front))
                        else {
                            continue;
                        };
                        let Some(member) = q.spam.get(id) else {
                            continue;
                        };
                        for slot in 1..=3 {
                            let Some(rule) = member.skills.iter().find(|rule| rule.slot == slot)
                            else {
                                continue;
                            };
                            let skill = Skill {
                                servant: front,
                                slot,
                                target: rule.target.and_then(|target| target.fixed_slot(front)),
                            };
                            let key = skill.key();
                            if o.spam_ready.contains(&key)
                                && !o.spam_spent.contains(&key)
                                && spam_matches(o, s.wave, rule.waves.as_deref(), rule.mode)
                                && !s.skill_uses.contains(&SkillUse::Named(id.clone(), slot))
                                && !s.skill_uses.contains(&SkillUse::Unidentified(key))
                            {
                                if let Some(SpamTarget::Side(side)) = rule.target {
                                    if !matches!(
                                        q.skill_choice_dialogs.get(TWO_ALLY_DIALOG),
                                        Some(SkillChoiceDialog::TwoTargets { .. })
                                    ) {
                                        return Stop("左右対象のダイアログが未登録です");
                                    }
                                    let Some(cast) = skill_choices::Cast::picker(
                                        SkillChoice::Side {
                                            dialog: TWO_ALLY_DIALOG.into(),
                                            side,
                                        },
                                        o,
                                        s.wave,
                                        s.turn,
                                    ) else {
                                        return Stop("左右対象の画面を照合できません");
                                    };
                                    s.skill_choice = Some(cast);
                                }
                                return cast_skill(s, o, &skill, true);
                            }
                        }
                    }
                }
                let nps = actions
                    .iter()
                    .filter_map(|a| match a {
                        Action::Np { np } => Some(*np),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let auto_nps = auto_casts
                    .nps
                    .iter()
                    .filter(|rule| {
                        !nps.contains(&rule.np)
                            && auto_matches(o, rule.if_enemy_target, rule.np, &rule.when)
                    })
                    .map(|rule| NpCandidate {
                        slot: rule.np,
                        actor: rule.when.actor.clone(),
                        named: false,
                    })
                    .chain(o.front_actors.iter().enumerate().filter_map(|(i, id)| {
                        let actor = id.as_ref()?;
                        let np = i as u8 + 1;
                        let rule = q.spam.get(actor)?.np.as_ref()?;
                        (actor_slot(o, actor) == Some(np)
                            && spam_matches(o, s.wave, rule.waves.as_deref(), rule.mode))
                        .then(|| NpCandidate {
                            slot: np,
                            actor: Some(actor.clone()),
                            named: true,
                        })
                    }))
                    .collect();
                s.attack = Some(Attack {
                    forms: o.forms,
                    nps,
                    auto_nps,
                    actors: Default::default(),
                    named_nps: Default::default(),
                });
                open_hand(s, o, q.detail_scan().is_some())
            }
        };
    }
}

fn open_hand(s: &mut Battle, o: &Observation, details: bool) -> Decision {
    if s.attack.as_ref().is_some_and(|a| a.forms != o.forms) {
        return Stop("カード選択前に前衛の形態が変わりました");
    }
    if details && !o.details_ready {
        let Some(slot @ 1..=3) = o.detail_slot else {
            return Stop("詳細を開く前衛を照合できません");
        };
        s.details = Some(DetailScan {
            slot,
            geometry: o.geometry.clone(),
            origins: o.capture_origins.clone(),
            tab_requested: false,
            closing: false,
        });
        return Act(Intent::DetailOpen(slot));
    }
    s.hand_view = CaptureView::capture(o);
    Act(Intent::Attack)
}
