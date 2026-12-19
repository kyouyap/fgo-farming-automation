use crate::{
    battle::Battle,
    config::{FlowScreen, Quest, Runs, SupportMode},
    journal::{Event, Journal, Run},
    mirror::Geometry,
    session::monitor_stop,
    support::{Choice, Search},
    vision::{CaptureView, Observation},
    *,
};
use Decision::*;
use Intent::*;
use anyhow::Result;
use std::time::Duration;
/// Scrollbar pixels that can change between frames of a stationary list.
const SCROLL_JITTER: u32 = 1;
/// Rows visible on both sides of a swipe stay within this many scrollbar pixels.
const SCROLL_OVERLAP: u32 = 12;

#[derive(Debug, PartialEq, Eq)]
enum Phase {
    Search,
    Refresh,
    Picked,
    Playing,
    Results,
    Repeating,
    Stopped,
}
struct PartySwitch {
    view: CaptureView,
    previous_slot: u8,
}

pub use crate::journal::MANUAL_SUPPORT;

pub fn manual_party_profile(q: &Quest) -> bool {
    q.mirrored
        && q.support.routes.is_empty()
        && (q.support.mode == SupportMode::Manual
            || q.support.fallback == Some(config::SupportFallback::Manual))
}

enum SupportListWitness {
    Empty,
    FirstPortrait(Vec<u8>),
}

impl SupportListWitness {
    fn capture(o: &Observation) -> Option<Self> {
        if o.verified_empty_support() {
            Some(Self::Empty)
        } else if o.first_portrait.len() == 144 {
            Some(Self::FirstPortrait(o.first_portrait.clone()))
        } else {
            None
        }
    }
}

/// Resume a verified recorded EXP result with the same bounded bronze-only budget.
pub fn bounded_exp_resume_profile(q: &Quest, wins: u64) -> bool {
    q.mirrored
        && q.apples.iter().all(|a| a.kind == config::Fruit::Bronze)
        && !q.allow_quartz
        && q.command_spell.is_none()
        && matches!(q.runs, Runs::Count(limit) if wins < limit)
}

/// An explicit bounded resume may re-enter AP recovery only after the same
/// run recorded that it was entering repeat, and only for ordinary fruits.
pub fn bounded_refill_resume_profile(q: &Quest, wins: u64, verified_repeat_from_victory: bool) -> bool {
    verified_repeat_from_victory
        && q.mirrored
        && !q.confirm_departure
        && !q.allow_quartz
        && q.command_spell.is_none()
        && q.apples.iter().all(|a| {
            matches!(
                a.kind,
                config::Fruit::Bronze | config::Fruit::Silver | config::Fruit::Gold
            )
        })
        && matches!(q.runs, Runs::Count(limit) if wins < limit)
}

/// Shared by the monitor and the CLI. Check the effective, per-fruit limits,
/// not whether this run had to increase a limit before stopping.
pub fn repeat_refill_available(
    q: &Quest,
    wins: u64,
    verified_repeat_from_victory: bool,
    legacy_budget_extension: bool,
    apples: &[config::Apple],
    usage: &recovery::Usage,
) -> bool {
    q.mirrored
        && !q.confirm_departure
        && (q.natural_ap_wait_secs.is_some()
            || apples.iter().any(|apple| recovery::remaining(apple, usage) > 0))
        && (matches!(q.runs, Runs::Unlimited)
            || (legacy_budget_extension && bounded_exp_resume_profile(q, wins))
            || bounded_refill_resume_profile(q, wins, verified_repeat_from_victory))
}

pub struct Runner {
    manual_party: Option<Box<Observation>>,
    pub q: Quest,
    pub run: Run,
    phase: Phase,
    party_switch: Option<PartySwitch>,
    search: Search,
    battle: Battle,
    awaiting_spell_np: Option<crate::vision::TurnView>,
    last: Option<String>,
    last_id: Option<u64>,
    bond_retry: Option<u64>,
    exp_view: Option<CaptureView>,
    exp_retry: Option<u64>,
    pub(crate) repeat: bool,
    scroll_from: Option<u32>,
    correcting: Option<u32>,
    scroll_retries: u8,
    scroll_stalls: u8,
    prior_list: Option<SupportListWitness>,
    support_refresh_view: Option<CaptureView>,
    entering_quest: bool,
    entry_view: Option<CaptureView>,
    checking_all: bool,
    swipes: u32,
    adjusting_from: Option<u32>,
    debit_view: Option<CaptureView>,
    gold_selection_view: Option<CaptureView>,
    saw_expected_stock: bool,
    upper_page: Option<(Geometry, config::Fruit)>,
    empty_upper: Vec<config::Fruit>,
    natural_wait: recovery::NaturalWait,
    /// Why the latest frame, a battle with unread digits, was not used.
    unread: Option<&'static str>,
    /// Pause epoch and window reacquisitions of the latest planned frame.
    last_marks: (u64, u64),
}
impl Runner {
    // Only restore the support-search phase before any input was admitted.
    pub(crate) fn first_pick_not_sent(&mut self) -> bool {
        if self.phase != Phase::Picked
            || !self.q.mirrored
            || self.q.confirm_departure
            || self.run.active
            || self.run.initial_support_pending
            || self.run.usage.pending.is_some()
            || self.run.usage.selection.is_some()
            || self.manual_party.is_some()
        {
            return false;
        }
        self.phase = Phase::Search;
        true
    }

    // step marks the page before the independent pre-send checks. If the
    // overlay changed before delivery, allow a fresh decision on that page.
    pub(crate) fn bond_not_sent(&mut self) {
        if self.phase == Phase::Results && matches!(self.last.as_deref(), Some("win" | "bond_up")) {
            self.last = None;
        }
    }
    pub(crate) fn exp_not_sent(&mut self) {
        if self.phase == Phase::Results
            && self.last.as_deref() == Some("exp")
            && self.exp_retry != Some(self.run.departure)
        {
            self.last = None;
        }
    }
    pub fn new(mut q: Quest, run: Run, ce: Option<u32>) -> Self {
        if q.routed_parties() {
            q.party_selection = run.verified_party_slot;
        }
        // Older journals only recorded the terminal stop reason.
        let refreshes = if run.reason == "サポート更新上限" {
            q.support.max_refreshes
        } else {
            run.support_refreshes
        };
        Self {
            q,
            run,
            phase: Phase::Search,
            manual_party: None,
            party_switch: None,
            search: Search {
                refreshes,
                ce,
                ..Default::default()
            },
            battle: Battle::default(),
            awaiting_spell_np: None,
            last: None,
            last_id: None,
            bond_retry: None,
            exp_view: None,
            exp_retry: None,
            repeat: false,
            scroll_from: None,
            correcting: None,
            scroll_retries: 0,
            scroll_stalls: 0,
            prior_list: None,
            support_refresh_view: None,
            entering_quest: false,
            entry_view: None,
            checking_all: false,
            swipes: 0,
            adjusting_from: None,
            debit_view: None,
            gold_selection_view: None,
            saw_expected_stock: false,
            upper_page: None,
            empty_upper: vec![],
            natural_wait: Default::default(),
            unread: None,
            last_marks: (0, 0),
        }
    }
    pub(crate) fn finished_batch_witness(q: &Quest, o: &Observation) -> bool {
        q.mirrored
            && matches!(q.runs, Runs::Count(n) if (1..=10).contains(&n))
            && q.apples.iter().all(|a| a.kind == config::Fruit::Bronze)
            && !q.allow_quartz
            && !q.initial_refill
            && q.command_spell.is_none()
            && q.loot.is_none()
            && !q.confirm_departure
            && q.support.routes.is_empty()
            && q.party_selection.is_none()
            && (matches!(o.screen.as_str(), "win" | "loot" | "friend_request")
                || (o.screen == "exp" && o.exp_prompt))
            && CaptureView::capture(o).is_some()
            && o.geometry.calibrated_viewport(o.mirror_canvas)
    }

    pub(crate) fn enter_finished_batch(&mut self) {
        self.phase = Phase::Results;
    }

    pub fn enter_quest_menu(&mut self) -> Result<()> {
        anyhow::ensure!(
            self.phase == Phase::Search
                && self.last_id.is_none()
                && !self.repeat
                && self.run.departure == 0
                && !self.run.active
                && !self.run.initial_support_pending
                && !self.run.finished
                && !self.run.must_resume_repeat()
                && self.run.flow_reserved.is_empty()
                && self.q.flow.contains_key(&FlowScreen::QuestMenu),
            "クエスト一覧から新規開始できません"
        );
        self.entering_quest = true;
        Ok(())
    }
    pub(crate) fn enter_refill(&mut self) -> Result<()> {
        anyhow::ensure!(
            self.q.repeat_slot_allowed(self.run.verified_party_slot),
            "回復前に連続出撃の編成枠が未確認です"
        );
        anyhow::ensure!(
            !self.run.active
                && !self.run.initial_support_pending
                && !self.run.flow_reserved.contains(&FlowScreen::QuestMenu)
                && !self.awaiting_loot()
                && !self.run.party_switch_reserved
                && !self.run.finished
                && self.run.usage.pending.is_none()
                && self.run.usage.selection.is_none()
                && (self.run.departure == 0
                    || self.run.just_won()
                    || self.run.repeat_support_pending),
            "回復前の履歴が未確定です"
        );
        self.phase = Phase::Repeating;
        self.repeat = true;
        Ok(())
    }
    // Only the initial selection can be handed back at the party screen.
    // A repeat selection can launch immediately and needs a different receipt.
    pub fn resume_manual_party(&mut self, j: &mut Journal, o: &Observation) -> Result<()> {
        anyhow::ensure!(
            self.phase == Phase::Search
                && !self.repeat
                && manual_party_profile(&self.q)
                && self.run.awaiting_manual_party()
                && o.screen == "party"
                && o.geometry.window != 0
                && o.capture_origins.is_some()
                && !o.screen_overlap
                && self.party_ready(o),
            "初回の手動選択後に設定どおりの編成と出撃ボタンを確認してください"
        );
        if !self.run.manual_party_pending {
            self.record(j, Event::AwaitManualParty)?;
        }
        self.phase = Phase::Picked;
        self.manual_party = Some(Box::new(o.clone()));
        Ok(())
    }

    pub fn resume_repeat_support(&mut self, o: &Observation) -> Result<()> {
        anyhow::ensure!(
            self.q.repeat_slot_allowed(self.run.verified_party_slot),
            "連続出撃の編成枠が未確認です"
        );
        let r = &self.run;
        anyhow::ensure!(
            self.phase == Phase::Search
                && self.q.mirrored
                && (self.q.confirm_departure || matches!(self.q.runs, Runs::Unlimited)
                    || (r.repeat_support_pending && bounded_exp_resume_profile(&self.q, r.wins)))
                && !r.active
                && !r.initial_support_pending
                && !r.party_switch_reserved
                && !r.finished
                && (r.wins > 0 || (!self.q.confirm_departure && r.must_resume_repeat()))
                && (r.departure == 0 || r.just_won() || r.repeat_support_pending)
                && r.usage.pending.is_none()
                && r.usage.selection.is_none()
                && o.capture_origins.is_some()
                && o.screen == "support",
            "連続出撃のサポート選択を確認できません"
        );
        self.repeat = true;
        self.phase = Phase::Repeating;
        Ok(())
    }
    // Called only after two matching captures and an explicit results resume.
    pub fn recover_results(&mut self, j: &mut Journal, o: &Observation) -> Result<()> {
        if self.run.active {
            anyhow::ensure!(
                self.phase == Phase::Search
                    && !self.run.withdrawing()
                    && self.valid_results_resume(o),
                "勝敗未確定。勝利後の絆・経験値・報酬・連続出撃確認で再開してください"
            );
            if self.run.spell_slot.is_some() {
                anyhow::ensure!(
                    self.run.spell_verified,
                    "令呪の予約が未確定です。勝敗を手動で照合してください"
                );
                self.record(j, Event::Victory)?;
            } else {
                self.run = j.resolve_battle(&self.run.id, self.run.departure, true)?;
            }
        }
        self.resume_results(o)
    }
    pub fn resume_results(&mut self, o: &Observation) -> Result<()> {
        let r = &self.run;
        anyhow::ensure!(
            self.phase == Phase::Search
                && self.valid_results_resume(o)
                && !r.active
                && !r.initial_support_pending
                && !r.finished
                && r.just_won()
                && r.usage.pending.is_none()
                && r.usage.selection.is_none(),
            "勝利記録とリザルト画面を確認できません"
        );
        self.phase = Phase::Results;
        Ok(())
    }
    pub(crate) fn terminal_reward(&self, o: &Observation) -> bool {
        (self.q.stop_on_first_clear_rewards && o.screen == FlowScreen::FirstClearReward.label())
            || (self.q.stop_on_ce_get && o.screen == FlowScreen::CeDetails.label())
    }

    fn valid_results_resume(&self, o: &Observation) -> bool {
        if self.terminal_reward(o) {
            return !o.screen_overlap
                && (o.screen != FlowScreen::CeDetails.label() || o.flow_button.is_some())
                && self.run.just_won()
                && !self.awaiting_loot()
                && (!self.q.mirrored || o.capture_origins.is_some());
        }
        (self.q.loot.is_some()
            || (bounded_exp_resume_profile(&self.q, self.run.wins)
                && self.run.just_won()
                && !o.screen_overlap
                && o.screen == "exp"
                && o.exp_prompt
                && o.geometry.calibrated_viewport(o.mirror_canvas))
            || (self.run.reason == monitor_stop::AFTER_RESULTS && o.screen == "repeat")
            || (self.q.mirrored
                && (self.q.confirm_departure || matches!(self.q.runs, Runs::Unlimited))))
            && (!self.q.mirrored || o.capture_origins.is_some())
            && matches!(
                o.screen.as_str(),
                "win" | "bond_up" | "exp" | "loot" | "repeat"
            )
    }

    fn select_route(&mut self, index: usize) -> Result<()> {
        let route = self
            .q
            .support
            .routes
            .get(index)
            .ok_or_else(|| anyhow::anyhow!("分岐が見つかりません"))?;
        if let (Some(actions), Some(party)) = (&route.actions, &route.party) {
            self.q.turns[0].actions = actions.clone();
            self.q.party = party.clone();
            self.q.party_selection = route.party_selection;
        }
        Ok(())
    }
    pub(crate) fn recover_turn_one(&mut self, j: &mut Journal, o: &Observation) -> Result<()> {
        anyhow::ensure!(o.screen != battle::stage::UNREAD, battle::stage::RESUMED);
        if !self.run.initial_support_pending {
            return self.resume_turn_one(o);
        }
        anyhow::ensure!(
            !self.run.active && self.verified_initial_support_battle(o),
            "サポート選択後の出撃を確認できません"
        );
        self.prepare_turn_one(o)?;
        self.record(j, Event::Depart)?;
        self.phase = Phase::Playing;
        Ok(())
    }

    fn verified_initial_support_battle(&self, o: &Observation) -> bool {
        o.screen == "battle"
            && !o.screen_overlap
            && o.geometry.window != 0
            && (!self.q.mirrored || o.capture_origins.is_some())
            && o.wave == Some(1)
            && o.turn == Some(1)
            && o.master_open == Some(false)
    }

    pub(crate) fn initial_support_battle(&self, o: &Observation) -> bool {
        self.phase == Phase::Picked
            && self.run.initial_support_pending
            && self.verified_initial_support_battle(o)
    }

    pub(crate) fn initial_support_party(&self, o: &Observation) -> bool {
        self.phase == Phase::Picked
            && self.run.initial_support_pending
            && o.screen == "party"
            && !o.screen_overlap
            && o.geometry.window != 0
            && (!self.q.mirrored || o.capture_origins.is_some())
    }

    /// For an explicitly attested already-started battle, never for a fresh
    /// departure. Match the complete opening skill set before allowing input.
    pub fn verified_opening_takeover(q: &Quest, o: &Observation) -> Result<Battle> {
        anyhow::ensure!(
            q.mirrored
                && q.runs == Runs::Count(1)
                && q.apples.is_empty()
                && !q.allow_quartz
                && q.command_spell.is_none()
                && !q.initial_refill
                && q.loot.is_none()
                && q.support.routes.is_empty()
                && !q.auto_choose_target
                && !q.spam_active(1)
                && q.shuffle.is_none_or(|r| r.wave != 1),
            "引継ぎは回復・令呪なしの1戦専用です"
        );
        anyhow::ensure!(o.screen != battle::stage::UNREAD, battle::stage::RESUMED);
        anyhow::ensure!(
            o.screen == "battle"
                && o.wave == Some(1)
                && o.turn == Some(1)
                && o.master_open == Some(false)
                && CaptureView::capture(o).is_some()
                && o.geometry.calibrated_viewport(o.mirror_canvas),
            "同一戦闘のWave 1・ターン1を確認できません"
        );
        let first = q
            .turns
            .first()
            .ok_or_else(|| anyhow::anyhow!("戦闘手順なし"))?;
        anyhow::ensure!(
            first.auto_casts.is_empty(),
            "自動発動の手順は引継ぎ対象外です"
        );
        Battle::verified_completed_buffs(&first.actions, o, true)
    }

    pub(crate) fn adopt_opening(&mut self, battle: Battle) {
        self.battle = battle;
        self.phase = Phase::Playing;
    }

    /// The Wave and turn of a battle frame: read, or attributed by the battle.
    pub(crate) fn turn_stage(&self, o: &Observation) -> Option<(u8, u32)> {
        match o.screen.as_str() {
            "battle" => o.wave.zip(o.turn),
            battle::stage::UNREAD => self.battle.attributed(o.id),
            _ => None,
        }
    }

    // Plan the battle on a frame with unread digits. A repeated departure
    // enters its battle once the opening is attributed.
    fn unread_battle(&mut self, j: &mut Journal, o: &Observation) -> Result<Decision> {
        let decision = battle::next(&self.q, &mut self.battle, o);
        if self.run.active
            && self.run.repeat_support_pending
            && self.battle.attributed(o.id).is_some()
        {
            self.record(j, Event::EnterBattle)?;
        }
        self.unread = if decision == Wait {
            self.battle.unread_reason()
        } else {
            None
        };
        Ok(decision)
    }

    pub fn resume_turn_one(&mut self, o: &Observation) -> Result<()> {
        anyhow::ensure!(self.run.active, "出撃済みの1ターン目を確認できません");
        anyhow::ensure!(o.screen != battle::stage::UNREAD, battle::stage::RESUMED);
        self.prepare_turn_one(o)?;
        self.phase = Phase::Playing;
        Ok(())
    }

    fn prepare_turn_one(&mut self, o: &Observation) -> Result<()> {
        use crate::config::Action;
        let r = &self.run;
        anyhow::ensure!(
            !r.withdrawing()
                && !r.finished
                && r.spell_slot.is_none()
                && r.usage.pending.is_none()
                && r.usage.selection.is_none()
                && self.phase == Phase::Search
                && self.q.mirrored
                && (self.q.confirm_departure || matches!(self.q.runs, Runs::Unlimited))
                && o.capture_origins.is_some()
                && o.screen == "battle"
                && o.wave == Some(1)
                && o.turn == Some(1)
                && o.master_open == Some(false),
            "出撃済みの1ターン目を確認できません"
        );
        if self.q.support.routes.iter().any(|r| r.party.is_some()) {
            self.select_route(
                self.run
                    .battle_route
                    .ok_or_else(|| anyhow::anyhow!("出撃時の分岐記録がありません"))?,
            )?;
        }
        let turn = self
            .q
            .turns
            .first()
            .ok_or_else(|| anyhow::anyhow!("戦闘手順なし"))?;
        anyhow::ensure!(
            turn.auto_casts.is_empty()
                && !self.q.spam_active(1)
                && self.q.shuffle.is_none_or(|r| r.wave != 1),
            "自動発動やシャッフルを指定した1ターン目は途中再開できません"
        );
        let actions = &turn.actions;
        if o.spent.is_empty() && o.master_spent.is_empty() {
            anyhow::ensure!(
                !o.ready.is_empty()
                    && actions.iter().all(|a| match a {
                        Action::Skill { .. }
                        | Action::Transform { .. }
                        | Action::SkillChoice { .. } => a
                            .servant_skill_key()
                            .is_some_and(|key| o.ready.contains(&key)),
                        Action::EnemyTarget { enemy_target } => o.visible_enemy(*enemy_target),
                        _ => true,
                    }),
                "未使用スキルの確認失敗"
            );
        } else {
            anyhow::ensure!(
                !self.q.auto_choose_target || actions.iter().any(Action::targets_enemy),
                "自動選択した敵を使用済みスキルから復元できません"
            );
            self.battle = Battle::after_buffs(actions, o)
                .or_else(|_| Battle::after_partial_skills(actions, o))?;
        }
        Ok(())
    }
    // A repeated quest may enter battle directly on choosing support.
    // Gate it before entering the repeat flow, not on the next party screen.
    fn list_changed(&self, o: &Observation) -> bool {
        // Header and rows can repaint separately. A new badge or a few
        // animated pixels are insufficient evidence of a new list.
        self.prior_list.as_ref().is_none_or(|old| {
            if o.verified_empty_support() {
                return true;
            }
            let new = &o.first_portrait;
            new.len() == 144
                && match old {
                    SupportListWitness::Empty => true,
                    SupportListWitness::FirstPortrait(old) => {
                        old.iter()
                            .zip(new)
                            .map(|(a, b)| u32::from(a.abs_diff(*b)))
                            .sum::<u32>()
                            > 12 * 144
                    }
                }
        })
    }
    fn requested_class(&self) -> Option<config::SupportClass> {
        if self.checking_all {
            Some(config::SupportClass::All)
        } else {
            self.q.support.class_tab
        }
    }
    fn tabs_clear(&self, o: &Observation) -> bool {
        !self.q.support.also_check_all
            || matches!((o.class_tab,o.all_tab,self.q.support.class_tab),
            (Some((seen,on)),Some(all),Some(requested)) if seen==requested && !(on && all))
    }
    pub(crate) fn searching_support(&self) -> bool {
        matches!(self.phase, Phase::Search | Phase::Repeating)
    }

    pub(crate) fn visible_support(&self, o: &Observation) -> Option<Choice> {
        if !self.tabs_clear(o)
            || self
                .requested_class()
                .is_some_and(|tab| o.tab_selected(tab) != Some(true) || !self.list_changed(o))
        {
            return Some(Choice::Wait);
        }
        if let Some(previous) = self.scroll_from
            && !o
                .scroll_position
                .is_some_and(|y| y > previous && y - previous <= SCROLL_OVERLAP)
        {
            return None;
        }
        if self.search.mode(&self.q) == SupportMode::First && !o.verified_empty_support() {
            if !self.q.mirrored && !support::at_top(o.scroll_position, false) {
                return Some(Choice::Manual);
            }
            if !support::at_top(o.scroll_position, self.q.mirrored) {
                return Some(
                    if o.scroll_position
                        .is_some_and(|y| y > support::FIRST_SCROLL_POSITION)
                    {
                        Choice::ScrollTop
                    } else {
                        Choice::Wait
                    },
                );
            }
        }
        support::visible(&o.rows, &self.q, &self.search, self.repeat)
    }
    pub(crate) fn awaiting_skill_choice(&self) -> bool {
        self.battle.skill_choice_pending()
    }
    pub fn ce(&self) -> Option<u32> {
        self.search.ce
    }
    pub fn needs_confirmation(&self, o: &Observation) -> bool {
        if self.entering_quest {
            // A generic start dialog need not lead to a party screen.
            return !o.screen_overlap
                && o.flow_button.is_some()
                && ((o.screen == "quest_open"
                    && self.last.as_deref() == Some("quest_menu")
                    && self.q.flow.contains_key(&FlowScreen::QuestOpen))
                    || (o.screen == "quest_menu"
                        && self.last.is_none()
                        && self.q.confirm_departure));
        }
        (self.manual_party.is_some() || self.q.confirm_departure)
            && !self.run.finished
            && !self.awaiting_loot()
            && !self.target_met()
            && ((self.phase == Phase::Picked && o.screen == "party" && self.party_ready(o))
                || (self.phase == Phase::Results && o.screen == "repeat"))
    }
    pub(crate) fn confirmation_for(
        &self,
        action: &Intent,
    ) -> Option<crate::session::confirmation::Kind> {
        use crate::session::confirmation::Kind;
        if matches!(action, Confirm(config::Fruit::Quartz)) {
            return Some(Kind::Quartz);
        }
        if let CommandSpell(crate::command_spell::Stage::Confirm, slot) = action {
            return Some(match slot {
                1 => Kind::CommandSpell1,
                2 => Kind::CommandSpell2,
                _ => Kind::CommandSpell3,
            });
        }
        if action == &Flow(FlowScreen::QuestOpen) {
            return Some(Kind::QuestOpen);
        }
        if self.manual_party.is_some() && action == &Start {
            return Some(Kind::Start);
        }
        if !self.q.confirm_departure {
            return None;
        }
        match action {
            Flow(FlowScreen::QuestMenu) => Some(Kind::QuestMenu),
            Start => Some(Kind::Start),
            Repeat | RetryRepeat => Some(Kind::Repeat),
            Pick(_) | PickFirst(_) if self.repeat => Some(Kind::RepeatSupport),
            Pick(_) | PickFirst(_) => Some(Kind::Support),
            _ => None,
        }
    }

    fn party_ready(&self, o: &Observation) -> bool {
        o.party_ok
            && self.q.party_selection.is_none_or(|target| {
                o.verified_party_selection(target)
                    .is_some_and(|evidence| evidence.current == target)
                    && self
                        .party_switch
                        .as_ref()
                        .is_none_or(|sent| sent.view.continues(o))
            })
    }

    fn confirm_party(&mut self, o: &Observation) -> Decision {
        if self.party_ready(o) {
            self.party_switch = None;
            self.phase = Phase::Playing;
            return Act(Start);
        }
        let Some(target) = self.q.party_selection else {
            return if self.q.mirrored {
                Wait
            } else {
                Stop("画面・編成・進行が一致しません")
            };
        };
        let Some(evidence) = o.verified_party_selection(target) else {
            return Stop("編成の選択状態を確認できません");
        };
        if evidence.current == target {
            return Wait;
        }
        if self.repeat {
            return Stop("連続出撃の編成を手動で確認してください");
        }
        if let Some(sent) = &self.party_switch {
            return if evidence.current == sent.previous_slot {
                Wait
            } else {
                Stop("別の編成に切り替わりました")
            };
        }
        if self.run.party_switch_reserved {
            return Stop("編成切り替えを手動で確認してください");
        }
        let Some(view) = CaptureView::capture(o) else {
            return Stop("編成の表示領域が不明です");
        };
        self.party_switch = Some(PartySwitch {
            view,
            previous_slot: evidence.current,
        });
        Act(SelectParty(target))
    }

    pub fn record(&mut self, j: &mut Journal, e: Event) -> Result<()> {
        self.run = j.apply(&self.run.id, e)?;
        Ok(())
    }
    fn target_met(&self) -> bool {
        self.q.loot.as_ref().is_some_and(|loot| {
            let count = |item: &str| self.run.loot.get(item).copied().unwrap_or(0);
            loot.stop_at
                .iter()
                .any(|(item, limit)| count(item) >= u64::from(limit.get()))
                || loot.stop_at_materials.as_ref().is_some_and(|goal| {
                    goal.items
                        .iter()
                        .map(|item| count(item))
                        .fold(0, u64::saturating_add)
                        >= u64::from(goal.total.get())
                })
        })
    }

    // Both the image writer and the journal must agree about which page is next.
    pub(crate) fn validate_loot(&self, o: &Observation) -> std::result::Result<(), &'static str> {
        if let Some(page) = &o.loot_page {
            let pages = &self
                .q
                .loot
                .as_ref()
                .ok_or("戦利品設定がありません")?
                .scroll_pages;
            let spec = pages.get(page.index).ok_or("未登録の戦利品ページです")?;
            if o.loot.is_some()
                || page.drag
                    != pages
                        .get(page.index + 1)
                        .map(|next| [spec.center(), next.center()])
                || crate::loot_pages::advance(
                    page,
                    self.run.loot_progress.as_ref(),
                    self.run.departure,
                )
                .is_err()
            {
                return Err("戦利品のページ順または重複行が一致しません");
            }
        } else if o.loot.is_none() || self.run.loot_progress.is_some() {
            return Err("戦利品の照合に失敗しました");
        }
        Ok(())
    }

    pub(crate) fn awaiting_loot(&self) -> bool {
        self.q.loot.is_some()
            && self.run.just_won()
            && self.run.last_loot != Some(self.run.departure)
    }

    pub(crate) fn captures_bond(&self, o: &Observation) -> bool {
        self.q.screenshot_bond
            && o.bond_capture_label().is_some()
            && !self.run.finished
            && !self.run.withdrawing()
            && self.run.usage.pending.is_none()
            && self.run.usage.selection.is_none()
            && match self.phase {
                Phase::Playing => self.run.active && o.screen != "bond_reward",
                Phase::Results => {
                    self.run.just_won()
                        && (o.screen != "win" || self.last.as_deref() != Some("win"))
                        && !(o.screen == "bond_reward"
                            && self.run.flow_reserved.contains(&FlowScreen::BondReward))
                }
                _ => false,
            }
    }

    pub(crate) fn natural_wait_limit(&self) -> Option<Duration> {
        self.q
            .natural_ap_wait_secs
            .filter(|_| self.natural_wait.polling())
            .map(|seconds| Duration::from_secs(seconds.get().into()))
    }

    pub(crate) fn stop_after_run(&self, o: &Observation) -> Option<&'static str> {
        if self.phase == Phase::Picked && o.screen == "party" {
            return Some(monitor_stop::BEFORE_DEPARTURE);
        }
        if self.run.finished
            || self.run.active
            || (self.phase == Phase::Picked
                && (self.repeat || self.run.initial_support_pending)
                && o.screen != "party")
            || self.awaiting_loot()
        {
            return None;
        }
        if o.screen == "repeat" && self.run.just_won() {
            Some(monitor_stop::AFTER_RESULTS)
        } else if self.phase != Phase::Results {
            Some(monitor_stop::BEFORE_DEPARTURE)
        } else {
            None
        }
    }

    pub(crate) fn reserve_action(&mut self, j: &mut Journal, action: &Intent) -> Result<()> {
        let event = match action {
            CommandSpell(stage, slot) => {
                use crate::command_spell::Stage;
                anyhow::ensure!(
                    self.run.active
                        && self.phase == Phase::Playing
                        && self
                            .q
                            .command_spell
                            .as_ref()
                            .is_some_and(|p| p.slot == *slot && p.limit == 1)
                        && self.q.confirm_departure
                        && !self.run.spell_verified,
                    "令呪の設定または出撃が不一致です"
                );
                match stage {
                    Stage::Confirm => Event::ReserveSpell(*slot),
                    Stage::Target if self.run.spell_slot == Some(*slot) => return Ok(()),
                    Stage::Open | Stage::Charge if self.run.spell_slot.is_none() => return Ok(()),
                    _ => anyhow::bail!("令呪の予約または対象不一致です"),
                }
            }
            Start if !self.run.active && self.q.routed_parties() => {
                let slot = self
                    .q
                    .party_selection
                    .ok_or_else(|| anyhow::anyhow!("編成の枠番号が未確認です"))?;
                Event::DepartParty(slot)
            }
            Start if !self.run.active => Event::Depart,
            Pick(_) | PickFirst(_) if self.q.mirrored && self.repeat => {
                Event::ReserveRepeatDeparture
            }
            Pick(_) | PickFirst(_) if self.repeat => Event::Depart,
            Pick(_) | PickFirst(_) => Event::ReserveInitialSupport,
            Repeat | RetryRepeat if self.q.mirrored => Event::PrepareRepeat,
            SelectParty(_) => Event::ReservePartySwitch,
            _ => return Ok(()),
        };
        let departs = matches!(
            event,
            Event::Depart | Event::DepartParty(_) | Event::ReserveRepeatDeparture
        );
        self.record(j, event)?;
        if departs {
            // Only a departure this run recorded and sent may start an
            // unread battle. Its frames are newer than the planning frame.
            self.battle
                .arm_opening(self.last_id.unwrap_or(0), self.last_marks);
        }
        Ok(())
    }

    pub fn step(
        &mut self,
        o: &Observation,
        elapsed: Duration,
        j: &mut Journal,
    ) -> Result<Decision> {
        let decision = self.plan(o, elapsed, j)?;
        if let Act(action) = &decision {
            self.reserve_action(j, action)?;
        }
        Ok(decision)
    }

    pub(crate) fn plan(
        &mut self,
        o: &Observation,
        elapsed: Duration,
        j: &mut Journal,
    ) -> Result<Decision> {
        if self.run.finished {
            return Ok(Done);
        }
        if self.phase == Phase::Stopped {
            return Ok(Stop("停止済み"));
        }
        let d = if !self.terminal_reward(o)
            && (self.target_met()
                || (!self.awaiting_loot()
                    && matches!(self.q.runs,Runs::Count(n) if self.run.wins>=n)))
        {
            Done
        } else if self.natural_wait_limit().is_none() && elapsed >= Duration::from_secs(120) {
            if let Some(why) = self.unread {
                Stop(why)
            } else if self.run.active {
                Stop("勝敗未確定。画面待機タイムアウト")
            } else {
                Stop("画面待機タイムアウト")
            }
        } else if self.last_id.is_some_and(|id| id >= o.id) {
            if self
                .natural_wait_limit()
                .is_some_and(|limit| elapsed >= limit)
            {
                Stop(recovery::NATURAL_AP_TIMEOUT)
            } else {
                Wait
            }
        } else {
            self.last_id = Some(o.id);
            self.last_marks = (o.pause_epoch, o.window_gap);
            self.decide(o, j, elapsed)?
        };
        match &d {
            Done if !self.run.finished => self.record(j, Event::Finish)?,
            Done => {}
            Stop(why) => {
                self.phase = Phase::Stopped;
                let event = if *why == MANUAL_SUPPORT
                    && !self.repeat
                    && manual_party_profile(&self.q)
                    && self.run.can_offer_manual_party()
                {
                    Event::AwaitManualParty
                } else {
                    Event::Stop((*why).into())
                };
                self.record(j, event)?;
            }
            Act(Flow(FlowScreen::QuestMenu)) if self.q.initial_refill => {
                self.entry_view = CaptureView::capture(o);
                self.last = Some(o.screen.clone());
            }
            Act(Apple(config::Fruit::Gold)) => {
                self.gold_selection_view = CaptureView::capture(o);
                self.last = Some(o.screen.clone());
            }
            Act(Confirm(_)) => {
                self.debit_view = CaptureView::capture(o);
                self.last = Some(o.screen.clone());
            }
            Act(RefreshConfirm) => {
                self.support_refresh_view = if self.q.mirrored {
                    CaptureView::capture(o)
                } else {
                    CaptureView::capture_window(o)
                };
                self.last = Some(o.screen.clone());
            }
            Act(IncreaseFruit(_)) => self.adjusting_from = o.quantity,
            Act(_) => self.last = Some(o.screen.clone()),
            Wait => {}
        }
        Ok(d)
    }
    fn decide(&mut self, o: &Observation, j: &mut Journal, elapsed: Duration) -> Result<Decision> {
        // Unread digits never start a battle outside a departure this run
        // recorded. Keep why, in case the wait ends in a timeout.
        self.unread =
            (o.screen == battle::stage::UNREAD).then(|| self.battle.unread_waiting_reason());
        if self.support_refresh_view.as_ref().is_some_and(|view| {
            !matches!(
                o.screen.as_str(),
                "loading" | "unknown" | "refresh_confirm" | "network_retry"
            ) || !view.continues(o)
        }) {
            self.support_refresh_view = None;
        }
        // The reservation fixes the fruit, quantity, page and expected stock.
        // Only consecutive fresh readings of that exact receipt corroborate it.
        let previous_stock_match = std::mem::take(&mut self.saw_expected_stock);
        if self.run.usage.pending.is_some()
            && self.q.mirrored
            && !self
                .debit_view
                .as_ref()
                .is_some_and(|view| view.continues(o))
        {
            return Ok(Stop(
                "回復の確定後に表示領域を照合できません。消費を確認してください",
            ));
        }
        if o.support_empty && !o.verified_empty_support() {
            return Ok(Stop("サポートなしの表示と一覧が矛盾しています"));
        }
        if self
            .entry_view
            .as_ref()
            .is_some_and(|view| !view.continues(o))
        {
            return Ok(Stop("初回のAP回復前後に表示領域が変化しました"));
        }
        if self.initial_support_battle(o) {
            self.record(j, Event::Depart)?;
            return Ok(Stop(
                "サポート選択後に直接出撃しました。クエストと編成を確認してください",
            ));
        }
        if self.phase == Phase::Picked
            && let Some(view) = &self.manual_party
            && crate::mirror::same_target(view, o).is_err()
        {
            return Ok(Stop("手動選択後の編成が変わりました"));
        }
        if self.initial_support_party(o) {
            self.record(j, Event::InitialSupportParty)?;
        }
        if self.run.active
            && self.run.repeat_support_pending
            && o.screen == "battle"
            && o.capture_origins.is_some()
            && o.wave.is_some()
            && o.turn.is_some()
        {
            self.record(j, Event::EnterBattle)?;
        }
        if let Some(sent) = &self.party_switch {
            if o.screen_overlap || !sent.view.continues(o) {
                return Ok(Stop("編成切り替え中に画面が変わりました"));
            }
            match o.screen.as_str() {
                "unknown" | "loading" => return Ok(Wait),
                "party" => return Ok(self.confirm_party(o)),
                _ => return Ok(Stop("切り替え後の編成画面を確認できません")),
            }
        }
        if let Some(spell) = &self.battle.spell {
            let view = spell.view.clone();
            let d = battle::next(&self.q, &mut self.battle, o);
            if self.battle.spell.is_none() {
                if d != Act(Attack) {
                    return Ok(Stop("令呪使用後に宝具選択へ進めません"));
                }
                self.awaiting_spell_np = Some(view);
            }
            return Ok(d);
        }
        if let Some(slot) = self.run.spell_slot
            && !self.run.spell_verified
        {
            if self.phase == Phase::Playing
                && let Some(view) = &self.awaiting_spell_np
            {
                if !view.continues(o) {
                    return Ok(Stop("令呪使用後の宝具確認中に表示が変わりました"));
                }
                if matches!(o.screen.as_str(), "battle" | "loading" | "unknown") {
                    return Ok(Wait);
                }
                // The card controls can precede the charged portrait. Let the
                // battle reader bound retries before verifying the exact NP.
                if o.screen == "cards" && o.picks == 0 {
                    let decision = battle::next(&self.q, &mut self.battle, o);
                    if decision == Act(Np(slot)) {
                        self.record(j, Event::SpellVerified)?;
                        self.awaiting_spell_np = None;
                        return Ok(decision);
                    }
                    if decision == Wait {
                        return Ok(Wait);
                    }
                }
            }
            return Ok(Stop("令呪の消費を確認してください。自動再送はしません"));
        }
        if o.screen == "command_spell" {
            return Ok(Stop("予定外の令呪画面です"));
        }
        if self.run.withdrawing() {
            return self.withdrawal(o, j);
        }
        if o.screen == "defeat" {
            return Ok(
                if self.q.withdraw_on_defeat
                    && self.phase == Phase::Playing
                    && self.run.active
                    && self.run.usage.pending.is_none()
                    && self.run.usage.selection.is_none()
                    && self.adjusting_from.is_none()
                    && o.flow_button.is_some()
                {
                    Act(Flow(FlowScreen::Defeat))
                } else {
                    Stop("敗北。出撃結果を照合してください")
                },
            );
        }
        if self.phase == Phase::Playing
            && self.battle.skill_choice_pending()
            && !matches!(o.screen.as_str(), "win" | "bond_up")
        {
            return Ok(battle::next(&self.q, &mut self.battle, o));
        }
        if matches!(o.screen.as_str(), "skill_choice" | "skill_choice_uncertain") {
            return Ok(Stop("予定外の選択式スキル"));
        }
        if o.screen == "flow_uncertain" {
            return Ok(Stop("中断画面とボタンを照合できません"));
        }
        if self.terminal_reward(o) {
            let ce = o.screen == FlowScreen::CeDetails.label();
            if o.screen_overlap
                || (ce && o.flow_button.is_none())
                || self.phase != Phase::Results
                || !self.run.just_won()
                || self.run.usage.pending.is_some()
                || self.run.usage.selection.is_some()
            {
                return Ok(Stop(if ce {
                    "礼装詳細を検出しました。出撃結果を照合してください"
                } else {
                    "初回クリア報酬を検出しました。出撃結果を照合してください"
                }));
            }
            if self.awaiting_loot() {
                return Ok(Stop(if ce {
                    "礼装詳細を検出しました。戦利品が未確認です"
                } else {
                    "初回クリア報酬を検出しました。戦利品が未確認です"
                }));
            }
            self.record(
                j,
                if ce {
                    Event::FinishCeGet
                } else {
                    Event::FinishFirstClear
                },
            )?;
            return Ok(Done);
        }
        if self.entering_quest {
            use FlowScreen::*;
            let last = self.last.as_deref();
            let opened = last
                == Some(
                    if self.q.flow.contains_key(&QuestOpen) {
                        QuestOpen
                    } else {
                        QuestMenu
                    }
                    .label(),
                );
            match o.screen.as_str() {
                "inventory_full" | "out_of_pods" | "pod_confirm" => {}
                "unknown" | "loading" => return Ok(Wait),
                "quest_menu" if last.is_none() || last == Some("quest_menu") => {}
                "quest_open"
                    if matches!(last, Some("quest_menu" | "quest_open"))
                        && self.q.flow.contains_key(&QuestOpen) => {}
                "story_skip"
                    if (opened || last == Some("story_skip"))
                        && self.q.flow.contains_key(&StorySkip) => {}
                "story_confirm"
                    if matches!(last, Some("story_skip" | "story_confirm"))
                        && self.q.flow.contains_key(&StoryConfirm) => {}
                "refill_top" | "refill"
                    if opened
                        && self.q.initial_refill
                        && self.entry_view.is_some()
                        && self.run.flow_reserved.contains(&QuestMenu)
                        && (!self.q.flow.contains_key(&QuestOpen)
                            || self.run.flow_reserved.contains(&QuestOpen)) =>
                {
                    // Share recovery only. Picking the first support still leads to the party check.
                    self.entering_quest = false;
                    self.phase = Phase::Repeating;
                }
                "refill_top" | "refill" => {
                    return Ok(Stop(
                        "初回のクエスト選択でAPが不足しています。回復操作は行いません",
                    ));
                }
                "support" if (opened || last == Some("story_confirm")) && !o.screen_overlap => {
                    self.entry_view = None;
                    self.entering_quest = false;
                }
                _ => return Ok(Stop("クエスト選択の遷移を確認できません")),
            }
        }
        if self.last.as_deref() == Some(FlowScreen::StorySkip.label()) {
            match o.screen.as_str() {
                "unknown" | "loading" => return Ok(Wait),
                "story_skip" | "story_confirm" => {}
                _ => return Ok(Stop("ストーリースキップの確認画面が見つかりません")),
            }
        }
        if let Some(screen) = self.q.flow.keys().copied().find(|s| s.label() == o.screen) {
            return Ok(self.interruption(screen, o));
        }
        if o.screen == "unknown" && self.run.active && !self.q.mirrored {
            return Ok(Stop("勝敗未確定。画面を照合できません"));
        }
        if self.awaiting_loot()
            && matches!(
                o.screen.as_str(),
                "support" | "repeat" | "friend_request" | "refill_top" | "refill" | "confirm"
            )
        {
            return Ok(Stop("戦利品未確認。報酬画面から再開してください"));
        }
        if self.run.active
            && o.screen == "battle"
            && o.turn.is_some_and(|n| n > 1)
            && self.q.mirrored
            && self.q.turns.len() == 1
            && self.q.turns[0].if_enemies_remain.is_none()
        {
            return Ok(Stop(
                "撃ち漏らし。追撃指定なし。手動勝利後に報酬画面から再開してください",
            ));
        }
        if self.run.active
            && matches!(
                o.screen.as_str(),
                "refill_top" | "refill" | "confirm" | "support"
            )
        {
            if self.phase == Phase::Picked && o.screen == "support" {
                return Ok(Wait);
            }
            return Ok(Stop("勝敗未確定。AP回復・次の出撃を保留しました"));
        }
        if self.entry_view.is_some() && self.phase == Phase::Repeating {
            match o.screen.as_str() {
                "refill_top" | "refill" | "confirm" | "unknown" | "loading" => {}
                "support" if self.run.usage.pending.is_some() => {}
                _ => return Ok(Stop("初回のAP回復結果が未確認です")),
            }
        }
        if self.phase == Phase::Repeating
            && self.repeat
            && !self.run.active
            && !self.awaiting_loot()
            && let Some(decision) = self
                .natural_wait
                .decide(&self.q, &self.run.usage, o, elapsed)
        {
            return Ok(decision);
        }
        if self.phase == Phase::Repeating
            && matches!(o.screen.as_str(), "refill_top" | "refill")
            && self.run.usage.pending.is_none()
            && self.run.usage.selection.is_none()
            && !self
                .q
                .apples
                .iter()
                .any(|apple| recovery::remaining(apple, &self.run.usage) > 0)
            && self.q.natural_ap_wait_secs.is_none()
        {
            return Ok(Stop(
                "[AP_NO_BUDGET] AP不足。回復設定なし、または使用上限に達しました。次: APの自然回復を待つか、回復方針を確認してから再開してください。",
            ));
        }
        if o.screen == "loading"
            || (self.q.mirrored
                && matches!(
                    o.screen.as_str(),
                    "unknown" | "skill_animation" | "enemy_clear"
                ))
        {
            return Ok(Wait);
        }
        // During the opening animation the HUD appears before the target marker.
        if self.q.mirrored
            && ((o.screen == "battle" && o.turn == Some(1))
                || (o.screen == battle::stage::UNREAD && self.battle.awaiting_opening()))
            && o.enemy_target.is_none()
            && (self.q.auto_choose_target
                || self.q.turns.iter().flat_map(|t| &t.actions).any(|a| {
                    matches!(
                        a,
                        config::Action::EnemyTarget { .. } | config::Action::AutoTarget { .. }
                    )
                }))
        {
            return Ok(Wait);
        }
        let u = &self.run.usage;
        if self.phase == Phase::Repeating
            && o.screen == "refill_top"
            && self.q.mirrored
            && u.pending.is_none()
            && self.q.apples.iter().any(|a| recovery::remaining(a, u) > 0)
        {
            if u.selection.is_some() {
                return Ok(Wait);
            }
            if let Some((previous, kind)) = self.upper_page.take() {
                if previous != o.geometry || o.screen_overlap {
                    return Ok(Stop("回復一覧の上段が変化しました"));
                }
                // Preserve the priority chosen on the lower page, including between upper rows.
                if !self
                    .q
                    .apples
                    .iter()
                    .any(|a| a.kind == kind && recovery::remaining(a, u) > 0)
                    || self.empty_upper.contains(&kind)
                {
                    return Ok(Stop("回復一覧の上段は対象外"));
                }
                match o.stock.get(&kind) {
                    Some(0) => self.empty_upper.push(kind),
                    Some(_) if o.items.contains_key(&kind) => return Ok(Act(Apple(kind))),
                    _ => return Ok(Stop("回復一覧の上段の在庫・対象不明")),
                }
            }
            return Ok(if self.last.as_deref() == Some("refill_top") {
                Wait
            } else {
                Act(RefillBottom)
            });
        }
        if let Some(f) = u.pending {
            let page = if self.q.mirrored && f.upper() {
                "refill_top"
            } else {
                "refill"
            };
            let debited = o.screen == page
                && u.before_stock
                    .and_then(|stock| stock.checked_sub(u.pending_quantity.unwrap_or(1)))
                    .zip(o.stock.get(&f).copied())
                    .is_some_and(|(expected, stock)| expected == stock);
            let advanced = self.phase == Phase::Repeating
                && self.last.as_deref() == Some("confirm")
                && o.screen == "support"
                && if self.q.mirrored {
                    o.capture_origins.is_some() && o.scroll_position.is_some()
                } else {
                    matches!((u.before_ap, o.ap), (Some(before), Some(after)) if after > before)
                };
            // Same calibrated window, no overlap, and the completed AP action
            // advancing to an explicitly empty support list. The native empty
            // view intentionally has no scrollbar; never treat a generic blank
            // capture as a receipt. Re-use the two-consecutive-frame witness.
            let empty_advanced = self.phase == Phase::Repeating
                && self.q.mirrored
                && self.last.as_deref() == Some("confirm")
                && o.verified_empty_support();
            if empty_advanced && !previous_stock_match {
                self.saw_expected_stock = true;
                return Ok(Wait);
            }
            if o.screen_overlap || !(debited || advanced || empty_advanced) {
                return Ok(
                    if matches!(
                        o.screen.as_str(),
                        "confirm" | "refill_top" | "refill" | "support"
                    ) {
                        Wait
                    } else {
                        Stop("回復の成否不明")
                    },
                );
            }
            if self.q.mirrored && debited && !previous_stock_match {
                self.saw_expected_stock = true;
                return Ok(Wait);
            }
            self.record(j, Event::Confirmed)?;
            self.entry_view = None;
            self.debit_view = None;
            if debited && self.q.mirrored {
                return Ok(Stop(
                    "回復の消費を確認しました。一覧に戻ったため、次の出撃前にAPを確認してください",
                ));
            }
        }
        if let Some(previous) = self.adjusting_from {
            if o.screen != "confirm" || o.selected != self.run.usage.selection {
                return Ok(Stop("りんごの数量変更中に画面が変わりました"));
            }
            if o.quantity == Some(previous) {
                return Ok(if elapsed >= Duration::from_secs(5) {
                    Stop("りんごの数量変更を確認できません")
                } else {
                    Wait
                });
            }
            if o.quantity.is_none_or(|n| n < previous) {
                return Ok(Stop("りんごの数量が逆行しました"));
            }
            self.adjusting_from = None;
        }
        // A tap during the points tally can reveal the explicit touch prompt
        // without advancing the page. Permit one newly verified action per win.
        if self.phase == Phase::Results
            && self.q.mirrored
            && o.screen == "win"
            && self.last.as_deref() == Some("win")
            && o.bond_prompt
            && self.bond_retry != Some(self.run.departure)
            && elapsed >= Duration::from_secs(4)
        {
            self.bond_retry = Some(self.run.departure);
            return Ok(Act(Bond));
        }
        if self.phase == Phase::Results
            && self.q.mirrored
            && o.screen == "exp"
            && o.geometry.calibrated_viewport(o.mirror_canvas)
        {
            if elapsed >= Duration::from_secs(12) {
                return Ok(Stop(
                    "[RESULT_EXP_STALLED] 経験値リザルトで遷移なし。勝利記録は保持。次: モニターが停止したことを確認し、経験値画面を表示したまま「リザルトから再開」を選んでください。",
                ));
            }
            if !o.exp_prompt {
                return Ok(Wait);
            }
            if self.last.as_deref() != Some("exp") {
                let Some(view) = CaptureView::capture(o) else {
                    return Ok(Wait);
                };
                self.exp_view = Some(view);
                return Ok(Act(Exp));
            }
            if elapsed >= Duration::from_secs(4)
                && self.exp_retry != Some(self.run.departure)
                && self.exp_view.as_ref().is_some_and(|view| view.continues(o))
            {
                self.exp_retry = Some(self.run.departure);
                eprintln!(
                    "[RESULT_EXP_RETRY] 経験値のタッチ案内が同じ画面に残っています。再確認後に1回だけ再試行します。"
                );
                return Ok(Act(Exp));
            }
            return Ok(Wait);
        }
        if self.last.as_deref() == Some(&o.screen)
            && !(o.screen == "loot" && self.awaiting_loot())
            && !matches!(
                o.screen.as_str(),
                "support"
                    | "battle"
                    | "battle_unread"
                    | "cards"
                    | "target"
                    | "order_change"
                    | "detail_info"
                    | "detail_tab"
                    | "refill"
                    | "bond_up"
            )
        {
            return Ok(Wait);
        }
        Ok(match o.screen.as_str() {
            "support" if matches!(self.phase, Phase::Search | Phase::Repeating) => {
                if self.repeat
                    && self.q.routed_parties()
                    && (self.run.verified_party_slot.is_none()
                        || self.q.party_selection != self.run.verified_party_slot)
                {
                    return Ok(Stop("連続出撃の編成枠が未確認です"));
                }
                if self.run.usage.selection.is_some() {
                    return Ok(Stop("未確定の選択"));
                }
                self.phase = Phase::Search;
                if let Some(tab) = self.requested_class() {
                    match o.tab_selected(tab) {
                        Some(true) if self.tabs_clear(o) && self.list_changed(o) => {
                            self.prior_list = None
                        }
                        Some(false)
                            if self.tabs_clear(o)
                                && self.prior_list.is_none()
                                && self.scroll_from.is_none()
                                && let Some(witness) = SupportListWitness::capture(o) =>
                        {
                            self.prior_list = Some(witness);
                            return Ok(Act(SupportTab(tab)));
                        }
                        _ if elapsed >= Duration::from_secs(10) => {
                            return Ok(Stop("クラス選択を確認できません"));
                        }
                        _ => return Ok(Wait),
                    }
                }
                if let Some(previous) = self.scroll_from {
                    let Some(y) = o.scroll_position else {
                        return Ok(Wait);
                    };
                    // The animated scrollbar track moves its first bright pixel by
                    // one without the list moving. That is not a gesture result.
                    if y.abs_diff(self.correcting.unwrap_or(previous)) <= SCROLL_JITTER {
                        // Only reissue a guarded list gesture, never a selection or purchase.
                        if self.q.mirrored
                            && elapsed >= Duration::from_secs(5)
                            && self.scroll_retries < 2
                        {
                            self.scroll_retries += 1;
                            return Ok(Act(if self.correcting.is_some() {
                                ScrollBack(previous)
                            } else {
                                Scroll
                            }));
                        }
                        return Ok(Wait);
                    }
                    self.scroll_retries = 0;
                    // A swipe only moves forward. ScrollBack taps a point inside
                    // the original overlap window; where the thumb settles depends
                    // on its length, so landing on or above the start is the
                    // recovery working, as long as it stays in that window.
                    let floor = if self.correcting.is_some() {
                        previous.saturating_sub(SCROLL_OVERLAP)
                    } else {
                        previous
                    };
                    if y < floor {
                        return Ok(Stop("一覧の位置が逆行しました"));
                    }
                    // The scrollbar jumps by more than two rows. Back up
                    // before applying the level cutoff or refreshing.
                    if y.saturating_sub(previous) > SCROLL_OVERLAP {
                        if self.correcting.is_some() {
                            return Ok(Stop("サポートの行が飛びました"));
                        }
                        self.correcting = Some(y);
                        return Ok(Act(ScrollBack(previous)));
                    }
                    if y <= previous {
                        self.scroll_stalls = self.scroll_stalls.saturating_add(1);
                    } else {
                        self.scroll_stalls = 0;
                    }
                    self.correcting = None;
                    self.scroll_from = None;
                }
                self.search.end = o.verified_empty_support()
                    || o.end
                    || self
                        .q
                        .support
                        .swipes_per_update
                        .is_some_and(|limit| self.swipes >= limit);
                self.search.ready = o.refresh_ready;
                let visible = self.visible_support(o);
                if visible.is_none()
                    && self.search.end
                    && self.q.support.also_check_all
                    && !self.checking_all
                    && self.search.mode(&self.q) == SupportMode::Preferred
                {
                    let (Some(false), Some(witness)) = (o.all_tab, SupportListWitness::capture(o))
                    else {
                        return Ok(Wait);
                    };
                    self.checking_all = true;
                    self.swipes = 0;
                    self.prior_list = Some(witness);
                    return Ok(Act(SupportTab(config::SupportClass::All)));
                }
                match visible.unwrap_or_else(|| support::advance(&self.q, &mut self.search)) {
                    Choice::Pick(index) => {
                        if let Some(rank) = support::eligible_route(
                            &o.rows[index],
                            &self.q,
                            self.search.ce,
                            self.repeat,
                        ) && self.q.support.routes[rank].party.is_some()
                        {
                            self.select_route(rank)?;
                            self.record(j, Event::ChooseRoute(rank))?;
                        }
                        self.phase = Phase::Picked;

                        self.scroll_from = None;
                        self.correcting = None;
                        self.scroll_retries = 0;
                        self.scroll_stalls = 0;
                        Act(Pick(index))
                    }
                    Choice::PickFirst(index) => {
                        self.phase = Phase::Picked;
                        self.scroll_retries = 0;
                        self.scroll_stalls = 0;
                        Act(PickFirst(index))
                    }
                    Choice::ScrollTop => {
                        if self.scroll_retries == 0
                            || (self.scroll_retries < 3 && elapsed >= Duration::from_secs(5))
                        {
                            self.scroll_retries += 1;
                            Act(ScrollTop)
                        } else {
                            Wait
                        }
                    }
                    Choice::Manual => Stop(MANUAL_SUPPORT),
                    Choice::Scroll => {
                        if self.scroll_stalls >= 2 {
                            return Ok(Stop("一覧の位置が進みません"));
                        }
                        self.swipes = self.swipes.saturating_add(1);
                        self.scroll_from = o.scroll_position;
                        Act(Scroll)
                    }
                    Choice::Refresh => {
                        self.phase = Phase::Refresh;
                        self.scroll_retries = 0;
                        self.scroll_stalls = 0;
                        Act(Refresh)
                    }
                    Choice::Wait => Wait,
                    Choice::Stop => Stop("サポート更新上限"),
                }
            }
            "support" if matches!(self.phase, Phase::Picked | Phase::Refresh) => Wait,
            "refresh_confirm" if self.phase == Phase::Refresh => {
                // Reserve before dispatch so a crash cannot reset the budget.
                self.record(j, Event::RefreshSupport)?;
                self.checking_all = false;
                self.swipes = 0;
                self.phase = Phase::Search;
                Act(RefreshConfirm)
            }
            "party" if self.phase == Phase::Picked => self.confirm_party(o),
            "battle" if self.phase == Phase::Picked && self.repeat && self.run.active => {
                self.phase = Phase::Playing;
                battle::next(&self.q, &mut self.battle, o)
            }
            battle::stage::UNREAD
                if self.phase == Phase::Playing
                    || (self.phase == Phase::Picked && self.repeat && self.run.active) =>
            {
                self.phase = Phase::Playing;
                return self.unread_battle(j, o);
            }
            "battle" | "cards" | "target" | "order_change" | "detail_info" | "detail_tab"
                if self.phase == Phase::Playing =>
            {
                battle::next(&self.q, &mut self.battle, o)
            }
            "exp" | "loot" | "repeat" if self.phase == Phase::Playing => {
                Stop("勝利判定を通過。勝利後の画面から再開してください")
            }
            "win" | "bond_up" if self.phase == Phase::Playing => {
                self.record(j, Event::Victory)?;
                self.phase = Phase::Results;
                if !self.awaiting_loot() && matches!(self.q.runs,Runs::Count(n) if self.run.wins>=n)
                {
                    Done
                } else {
                    Act(Bond)
                }
            }
            "win" | "bond_up" if self.phase == Phase::Results => Act(Bond),
            "exp" | "master_up" | "exp_up" if self.phase == Phase::Results => Act(Exp),
            "loot" if self.phase == Phase::Results => {
                if self.awaiting_loot() {
                    if let Err(reason) = self.validate_loot(o) {
                        return Ok(Stop(reason));
                    }
                    if let Some(page) = &o.loot_page {
                        self.record(j, Event::LootPage(Box::new(page.clone())))?;
                        if page.drag.is_some() {
                            return Ok(Act(LootScroll));
                        }
                    } else {
                        let counts = o.loot.as_ref().expect("validated single-page loot");
                        self.record(j, Event::Loot(counts.clone()))?;
                    }
                    if self.target_met() || matches!(self.q.runs,Runs::Count(n) if self.run.wins>=n)
                    {
                        return Ok(Done);
                    }
                }
                Act(Loot)
            }
            "friend_request" if self.phase == Phase::Results => Act(SkipFriend),
            "repeat" if self.phase == Phase::Results => {
                if !self.q.repeat_slot_allowed(self.run.verified_party_slot) {
                    return Ok(Stop("連続出撃の編成枠が未確認です"));
                }
                self.phase = Phase::Repeating;
                self.upper_page = None;
                self.manual_party = None;
                self.empty_upper.clear();
                self.natural_wait = Default::default();
                self.repeat = true;
                self.battle = Battle::default();
                self.search.refreshes = 0;
                self.checking_all = false;
                self.swipes = 0;
                self.search.fallback_first = false;
                self.correcting = None;
                self.scroll_stalls = 0;
                Act(Repeat)
            }
            "refill" | "confirm" if self.phase == Phase::Repeating => {
                if self.upper_page.is_some() && o.screen == "refill" {
                    return Ok(Wait);
                }
                if o.compact_gold && !self.gold_selection_view.as_ref().is_some_and(|view| view.continues(o)) {
                    return Ok(Stop("黄金の確定画面と在庫を確認した画面が一致しません"));
                }
                let action = recovery::choose(&self.q, &self.run.usage, o, &self.empty_upper);
                if self.q.mirrored
                    && matches!(action, Act(Confirm(_)))
                    && CaptureView::capture(o).is_none()
                {
                    return Ok(Stop("回復の確定前に表示領域を照合できません"));
                }
                if action == Act(RefillTop) {
                    let Some(item) = self.q.apples.iter().find(|a| {
                        a.kind.upper()
                            && !self.empty_upper.contains(&a.kind)
                            && recovery::remaining(a, &self.run.usage) > 0
                    }) else {
                        return Ok(Stop("上段の対象がありません"));
                    };
                    self.upper_page = Some((o.geometry.clone(), item.kind));
                }
                action
            }
            // Unread digits outside a battle this run started: never input.
            battle::stage::UNREAD => Wait,
            _ => Stop("画面・編成・進行が一致しません"),
        })
    }

    fn withdrawal(&mut self, o: &Observation, j: &mut Journal) -> Result<Decision> {
        use FlowScreen::*;
        let unresolved = Stop("撤退結果を確認できません。出撃結果を照合してください");
        if self.phase != Phase::Playing {
            return Ok(unresolved);
        }
        let last = self.last.as_deref();
        let next = match last {
            Some("defeat") => WithdrawConfirm,
            Some("withdraw_confirm") => WithdrawResult,
            Some("withdraw_result") => WithdrawEnd,
            _ => return Ok(unresolved),
        };
        if matches!(o.screen.as_str(), "unknown" | "loading") || last == Some(&o.screen) {
            return Ok(Wait);
        }
        if o.screen != next.label() {
            return Ok(unresolved);
        }
        if next == WithdrawEnd {
            self.record(j, Event::Abort)?;
            return Ok(Stop("敗北。撤退を確認しました"));
        }
        Ok(if o.flow_button.is_some() {
            Act(Flow(next))
        } else {
            unresolved
        })
    }

    fn interruption(&self, screen: FlowScreen, o: &Observation) -> Decision {
        use FlowScreen::*;
        let last = self.last.as_deref();
        let results = self.phase == Phase::Results && self.run.just_won();
        let allowed = match screen {
            StorySkip => {
                self.q
                    .flow
                    .get(&StoryConfirm)
                    .is_some_and(|p| p.button.is_some())
                    && (results
                        || self.entering_quest
                        || (self.phase == Phase::Playing
                            && self.run.active
                            && last == Some("party")))
            }
            StoryConfirm => last == Some(StorySkip.label()),
            NetworkRetry => {
                let support_refresh = self.phase == Phase::Search
                    && last == Some("refresh_confirm")
                    && self.support_refresh_view.is_some()
                    && self.run.support_refreshes > 0
                    && !self.run.active
                    && !self.run.initial_support_pending
                    && !self.run.party_switch_reserved
                    && !self.awaiting_loot();
                support_refresh
                    || (results
                        && matches!(
                            last,
                            Some(
                                "win"
                                    | "bond_up"
                                    | "exp"
                                    | "exp_up"
                                    | "master_up"
                                    | "loot"
                                    | "friend_request"
                                    | "quest_reward"
                                    | "bond_reward"
                                    | "ce_details"
                            )
                        ))
            }
            QuestMenu | QuestOpen => {
                self.entering_quest && self.phase == Phase::Search && !o.screen_overlap
            }
            InventoryFull => return Stop("所持枠がいっぱいです"),
            OutOfPods => return Stop("ストーム・ポッドが不足しています"),
            PodConfirm => return Stop("ストーム・ポッドの消費確認です。自動操作しません"),
            InterludeEnd => results && !self.awaiting_loot(),
            QuestReward | BondReward | CeDetails => results,
            Defeat | WithdrawConfirm | WithdrawResult | WithdrawEnd | FirstClearReward => false,
        };
        if self.run.usage.pending.is_some()
            || self.run.usage.selection.is_some()
            || self.adjusting_from.is_some()
        {
            return Stop("中断画面で未確定の操作があります");
        }
        if self.run.flow_reserved.contains(&screen) {
            return if last == Some(screen.label()) {
                Wait
            } else {
                Stop("同じ中断画面を再確認してください")
            };
        }
        if !allowed || o.flow_button.is_none() {
            return if screen == NetworkRetry {
                Stop("通信エラー。直前の操作結果を照合してください")
            } else {
                Stop("中断画面に対応する進行を確認できません")
            };
        }
        Act(Flow(screen))
    }
}

#[cfg(test)]
mod incomplete_loot {
    use super::*;
    use crate::loot_pages::{Page, Row};
    #[test]
    fn interrupted_loot_blocks_refill_and_stale_proof() {
        let q = crate::config::parse("version: 1\nquest: rewards\nmirrored: true\nparty: p\nruns: 3\nsupport: {}\nturns: [{wave: 1, actions: []}]\nloot:\n  five_star_ce: true\n  templates: {dust: [1, 2]}\n  scroll_pages: [{thumb: [131,704], first_y: 131}, {thumb: [155,728], first_y: 319}]").unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let mut j = Journal::open(tmp.path()).unwrap();
        let id = j.start(std::path::Path::new("quest"), "hash").unwrap().id;
        j.apply(&id, Event::Depart).unwrap();
        j.apply(&id, Event::Victory).unwrap();
        let row = |v| Row {
            counts: Default::default(),
            samples: vec![v; 252],
        };
        let run = j
            .apply(
                &id,
                Event::LootPage(Box::new(Page {
                    index: 0,
                    rows: [row(10), row(30)],
                    drag: Some([417, 441]),
                })),
            )
            .unwrap();
        let mut runner = Runner::new(q, run, None);
        assert!(runner.enter_refill().is_err());
        for screen in ["refill_top", "refill", "confirm"] {
            let o = Observation {
                screen: screen.into(),
                ..Default::default()
            };
            assert!(matches!(
                runner.decide(&o, &mut j, Duration::ZERO).unwrap(),
                Stop(_)
            ));
        }
        let observe = |v| Observation {
            screen: "loot".into(),
            loot_page: Some(Page {
                index: 1,
                rows: [row(v), row(60)],
                drag: None,
            }),
            ..Default::default()
        };
        assert!(runner.validate_loot(&observe(150)).is_err());
        assert!(runner.validate_loot(&observe(30)).is_ok());
        assert_eq!(j.get(&id).unwrap().loot_progress.unwrap().next, 1);
    }
}

#[cfg(test)]
mod recovery_pages {
    use super::*;
    use crate::config::Fruit::{Blue, Gold};
    #[test]
    fn quartz_is_distinct_from_gold_and_budget_is_not_approval() {
        use crate::config::Fruit::Quartz;
        let q=config::parse("version: 1\nquest: pages\nmirrored: true\nconfirm_departure: true\nallow_quartz: true\nparty: p\nruns: 1\nsupport: {}\nturns: [{wave: 1, actions: []}]\nap_cost: 40\napples: [{type: gold, limit: 1},{type: quartz, limit: 2}]").unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let mut j = Journal::open(tmp.path()).unwrap();
        let run = j.start(std::path::Path::new("quest"), "hash").unwrap();
        let mut r = Runner::new(q, run, None);
        assert_eq!(
            r.confirmation_for(&Confirm(Quartz)),
            Some(crate::session::confirmation::Kind::Quartz)
        );
        assert_eq!(r.confirmation_for(&Confirm(Gold)), None);
        r.enter_refill().unwrap();
        let top = Observation {
            screen: "refill_top".into(),
            items: [(Quartz, [0.274, 0.247])].into(),
            stock: [(Gold, 0), (Quartz, 15)].into(),
            ..Default::default()
        };
        let bottom = Observation {
            screen: "refill".into(),
            bronze_required: Some(3),
            ..Default::default()
        };
        for (index, (o, action)) in [
            (&top, RefillBottom),
            (&bottom, RefillTop),
            (&top, RefillBottom),
            (&bottom, RefillTop),
            (&top, Apple(Quartz)),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                r.step(
                    &Observation {
                        id: index as u64 + 1,
                        ..o.clone()
                    },
                    Duration::ZERO,
                    &mut j
                )
                .unwrap(),
                Act(action)
            );
        }
    }
    #[test]
    fn compact_gold_requires_its_earlier_registered_stock_and_same_window() -> Result<()> {
        use crate::vision::CaptureOrigins;
        let q = config::parse("version: 1\nquest: q\nparty: p\nruns: unlimited\nmirrored: true\nap_cost: 40\nap_cap: 142\nsupport: {}\nturns: [{wave: 1, actions: []}]\napples: [{type: gold, limit: 1}]")?;
        for (observed_prior_list, same_window) in [(true, true), (false, true), (true, false)] {
            let tmp = tempfile::tempdir()?;
            let mut journal = Journal::open(tmp.path())?;
            let run = journal.start(std::path::Path::new("test"), "digest")?;
            let mut runner = Runner::new(q.clone(), run, None);
            runner.enter_refill()?;
            runner.record(&mut journal, Event::PrepareRepeat)?;
            let make = |id, screen: &str| Observation {
                id,
                screen: screen.into(),
                capture_origins: Some(CaptureOrigins { skills: 43, master: 117, cards: 86 }),
                geometry: Geometry {
                    window: 11, pixels: [868, 440], points_size: [868, 440],
                    rect: [98, 39, 697, 392], ..Default::default()
                },
                ..Default::default()
            };
            if observed_prior_list {
                let lower = Observation { bronze_required: Some(3), ..make(1, "refill") };
                assert_eq!(runner.plan(&lower, Duration::ZERO, &mut journal)?, Act(RefillTop));
                let upper = Observation {
                    stock: [(Gold, 616)].into(),
                    items: [(Gold, [0.274, 0.454])].into(),
                    ..make(2, "refill_top")
                };
                assert_eq!(runner.plan(&upper, Duration::ZERO, &mut journal)?, Act(Apple(Gold)));
            }
            runner.record(&mut journal, Event::Select(Gold, None, 616))?;
            let mut dialog = Observation {
                compact_gold: true, selected: Some(Gold), quantity: Some(1),
                ap: Some(12), ap_cap: Some(142), after_ap: Some(154),
                confirm_at: Some([0.637, 0.783]), ..make(3, "confirm")
            };
            if !same_window { dialog.geometry.window += 1; }
            let decision = runner.plan(&dialog, Duration::ZERO, &mut journal)?;
            if observed_prior_list && same_window {
                assert_eq!(decision, Act(Confirm(Gold)));
            } else {
                assert!(matches!(decision, Stop(_)));
            }
            assert!(runner.run.usage.counts.is_empty());
        }
        Ok(())
    }

    #[test]
    fn gold_needs_a_lower_page_shortage_and_a_fresh_top_row() {
        for (stock, changed) in [
            (Some(1), false),
            (Some(0), false),
            (None, false),
            (Some(1), true),
        ] {
            let q=config::parse("version: 1\nquest: pages\nmirrored: true\nparty: p\nruns: 1\nsupport: {}\nturns: [{wave: 1, actions: []}]\nap_cost: 40\napples: [{type: gold, limit: 1}, {type: blue, limit: 1}]").unwrap();
            let tmp = tempfile::tempdir().unwrap();
            let mut j = Journal::open(tmp.path()).unwrap();
            let run = j.start(std::path::Path::new("quest"), "hash").unwrap();
            let mut r = Runner::new(q, run, None);
            r.enter_refill().unwrap();
            let mut top = Observation {
                screen: "refill_top".into(),
                items: [(Gold, [0.274, 0.454])].into(),
                ..Default::default()
            };
            if let Some(n) = stock {
                top.stock.insert(Gold, n);
            }
            let bottom = Observation {
                screen: "refill".into(),
                bronze_required: Some(3),
                items: [(Blue, [0.274, 0.487])].into(),
                stock: [(Blue, 2)].into(),
                ..Default::default()
            };
            let mut id = 0;
            let mut step = |o: &Observation| {
                id += 1;
                r.step(&Observation { id, ..o.clone() }, Duration::ZERO, &mut j)
                    .unwrap()
            };
            assert_eq!(step(&top), Act(RefillBottom));
            assert_eq!(step(&bottom), Act(RefillTop));
            assert_eq!(step(&bottom), Wait);
            if changed {
                top.geometry.window = 123;
            }
            match (stock, changed) {
                (Some(0), false) => {
                    assert_eq!(step(&top), Act(RefillBottom));
                    assert_eq!(step(&bottom), Act(Apple(Blue)));
                }
                (Some(_), false) => assert_eq!(step(&top), Act(Apple(Gold))),
                _ => assert!(matches!(step(&top), Stop(_))),
            }
        }
    }
}

#[cfg(test)]
mod refill_view {
    use super::*;
    use crate::{config::Fruit::Bronze, recovery::RefillAp, vision::CaptureOrigins};

    #[test]
    fn repeated_refill_keeps_reservation_if_capture_changes() -> Result<()> {
        let q = crate::config::parse(
            "version: 1\nquest: q\nmirrored: true\nparty: p\nruns: 3\nsupport: {}\nturns: [{wave: 1, actions: []}]\nap_cost: 40\napples: [{type: bronze, limit: 1}]\n",
        )?;
        for change in [
            "stable",
            "empty",
            "origin",
            "canvas",
            "pixels",
            "calibration",
            "loading",
            "unknown",
            "missing",
            "window",
        ] {
            let tmp = tempfile::tempdir()?;
            let mut j = Journal::open(tmp.path())?;
            let id = j.start(std::path::Path::new("quest"), "hash")?.id;
            j.apply(&id, Event::Depart)?;
            let mut r = Runner::new(q.clone(), j.apply(&id, Event::Victory)?, None);
            r.enter_refill()?;
            r.record(&mut j, Event::Select(Bronze, None, 20))?;
            let mut o = Observation {
                id: 1,
                screen: "confirm".into(),
                capture_origins: Some(CaptureOrigins {
                    skills: 43,
                    master: 117,
                    cards: 86,
                }),
                geometry: crate::mirror::Geometry {
                    window: 1,
                    pixels: [868, 440],
                    points_size: [868, 440],
                    rect: [98, 39, 697, 392],
                    ..Default::default()
                },
                selected: Some(Bronze),
                confirm_at: Some([0.64, 0.81]),
                ap: Some(30),
                after_ap: Some(40),
                ap_cap: Some(142),
                quantity: Some(1),
                quantity_max: Some(12),
                ..Default::default()
            };
            o.stock.insert(Bronze, 20);
            assert_eq!(r.step(&o, Duration::ZERO, &mut j)?, Act(Confirm(Bronze)));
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
            )?;
            let mut next = Observation {
                id: 2,
                screen: "support".into(),
                geometry: o.geometry,
                capture_origins: o.capture_origins,
                scroll_position: Some(96),
                ..Default::default()
            };
            match change {
                "empty" => {
                    next.support_empty = true;
                    next.scroll_position = None;
                }
                "origin" => next.geometry.origin[0] += 1,
                "canvas" => next.mirror_canvas = Some([0, 0, 868, 440]),
                "pixels" => next.geometry.pixels = [1736, 880],
                "calibration" => next.capture_origins.as_mut().unwrap().cards += 1,
                "missing" => next.capture_origins = None,
                "window" => next.geometry.window += 1,
                "loading" | "unknown" => {
                    next.screen = change.into();
                    next.geometry.origin[0] += 1;
                }
                _ => {}
            }
            let mut result = r.step(&next, Duration::ZERO, &mut j)?;
            if change == "empty" {
                assert_eq!(result, Wait);
                assert_eq!(j.get(&id)?.usage.pending, Some(Bronze));
                next.id += 1;
                result = r.step(&next, Duration::ZERO, &mut j)?;
            }
            let saved = j.get(&id)?;
            assert_eq!(saved.usage.counts[&Bronze], 1);
            assert_eq!(saved.departure, 1);
            assert_eq!(
                saved.usage.pending,
                (!matches!(change, "stable" | "empty")).then_some(Bronze),
                "{change}: {result:?}"
            );
            if !matches!(change, "stable" | "empty") {
                assert!(matches!(result, Stop(_)));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod finished_batch_handoff {
    use super::*;
    #[test]
    fn previous_win_is_not_counted_in_next_batch() -> Result<()> {
        let q = config::parse("version: 1\nquest: q\nparty: p\nmirrored: true\nruns: 10\nsupport: {}\nturns: [{wave: 1, actions: []}]")?;
        let tmp = tempfile::tempdir()?;
        let mut journal = Journal::open(tmp.path())?;
        let run = journal.start(std::path::Path::new("batch"), "hash")?;
        let mut runner = Runner::new(q, run, None);
        let mut o = Observation {
            id: 1,
            screen: "win".into(),
            capture_origins: Some(crate::vision::CaptureOrigins { skills: 43, master: 117, cards: 86 }),
            geometry: crate::mirror::Geometry { window: 1, pixels: [868, 440], points_size: [868, 440], rect: [98, 39, 697, 392], ..Default::default() },
            ..Default::default()
        };
        assert!(Runner::finished_batch_witness(&runner.q, &o));
        o.screen_overlap = true;
        assert!(!Runner::finished_batch_witness(&runner.q, &o));
        o.screen_overlap = false;
        runner.enter_finished_batch();
        assert_eq!(runner.step(&o, Duration::ZERO, &mut journal)?, Act(Bond));
        assert_eq!((runner.run.wins, runner.run.departure), (0, 0));
        o.screen = "repeat".into();
        o.id += 1;
        assert_eq!(runner.step(&o, Duration::ZERO, &mut journal)?, Act(Repeat));
        assert!(runner.run.repeat_support_pending);
        assert_eq!((runner.run.wins, runner.run.departure), (0, 0));
        Ok(())
    }
}
