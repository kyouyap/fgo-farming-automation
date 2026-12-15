//! One NP charge, bound to one front slot and one departure.
//! Navigation, debit and postcondition are separate observations.
use crate::{
    Decision::{self, *},
    Intent,
    config::{Action, FLOW_SIZE, FlowPanel, Quest, Runs},
    mirror::Geometry,
    vision::{CaptureOrigins, Observation},
};
use anyhow::{Result, ensure};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub limit: u8,
    pub slot: u8,
    pub open: FlowPanel,
    pub charge: FlowPanel,
    pub confirm: FlowPanel,
    pub target: FlowPanel,
    pub spent: FlowPanel,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Open,
    Charge,
    Confirm,
    Target,
    Spent,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Evidence {
    pub stage: Stage,
    pub slot: u8,
    pub button: Option<[usize; 2]>,
}

impl Profile {
    pub(crate) fn panels(&self) -> [(Stage, &'static str, &FlowPanel); 5] {
        [
            (Stage::Open, "open", &self.open),
            (Stage::Charge, "charge", &self.charge),
            (Stage::Confirm, "confirm", &self.confirm),
            (Stage::Target, "target", &self.target),
            (Stage::Spent, "spent", &self.spent),
        ]
    }
}

pub(crate) fn validate(q: &Quest) -> Result<()> {
    let charge = |a: &Action| matches!(a, Action::CommandSpell { .. });
    let count = q
        .turns
        .iter()
        .flat_map(|t| &t.actions)
        .filter(|a| charge(a))
        .count();
    ensure!(
        !q.support
            .routes
            .iter()
            .filter_map(|r| r.actions.as_ref())
            .flatten()
            .any(charge),
        "令呪は固定手順のみ"
    );
    let Some(p) = &q.command_spell else {
        ensure!(count == 0, "令呪の上限、対象、手本を別に設定してください");
        return Ok(());
    };
    ensure!(
        p.limit == 1
            && (1..=3).contains(&p.slot)
            && count == 1
            && q.mirrored
            && q.confirm_departure
            && matches!(q.runs, Runs::Count(1))
            && q.support
                .routes
                .iter()
                .all(|r| r.actions.is_none() && r.party.is_none()),
        "令呪には1回限定の固定編成、固定手順、出撃確認と対象が必要です"
    );
    for (stage, _, panel) in p.panels() {
        ensure!(
            panel.proof.is_some() && panel.button.is_none() == (stage == Stage::Spent),
            "令呪の画面証跡が不足しています"
        );
        let mut marks: Vec<[usize; 4]> = Vec::new();
        for area @ [x, y, w, h] in std::iter::once(panel.anchor)
            .chain(panel.proof)
            .chain(panel.button)
        {
            ensure!(
                (8..=FLOW_SIZE[0]).contains(&w)
                    && (8..=FLOW_SIZE[1]).contains(&h)
                    && x <= FLOW_SIZE[0] - w
                    && y <= FLOW_SIZE[1] - h
                    && marks
                        .iter()
                        .all(|&[a, b, c, d]| x + w <= a || a + c <= x || y + h <= b || b + d <= y),
                "令呪の証跡が重複または範囲外です"
            );
            marks.push(area);
        }
    }
    Ok(())
}

pub(crate) struct Cast {
    sent: Stage,
    slot: u8,
    geometry: Geometry,
    origins: CaptureOrigins,
    wave: u8,
    turn: u32,
    spent_seen: bool,
}

impl Cast {
    pub(crate) fn open(o: &Observation, slot: u8) -> Option<Self> {
        let ev = o.spell.as_ref()?;
        if o.screen != "battle"
            || o.master_open != Some(false)
            || o.screen_overlap
            || o.geometry.window == 0
            || ev.stage != Stage::Open
            || ev.slot != slot
            || ev.button.is_none()
        {
            return None;
        }
        Some(Self {
            sent: Stage::Open,
            slot,
            geometry: o.geometry.clone(),
            origins: o.capture_origins.clone()?,
            wave: o.wave?,
            turn: o.turn?,
            spent_seen: false,
        })
    }
    pub(crate) fn advance(&mut self, o: &Observation) -> Option<Decision> {
        if self.geometry != o.geometry
            || o.capture_origins.as_ref() != Some(&self.origins)
            || o.screen_overlap
        {
            return Some(Stop("令呪の確認中に表示が変わりました"));
        }
        let Some(ev) = &o.spell else {
            self.spent_seen = false;
            return Some(
                if matches!(o.screen.as_str(), "unknown" | "loading" | "skill_animation") {
                    Wait
                } else {
                    Stop("令呪の画面が未確認です")
                },
            );
        };
        if ev.slot != self.slot {
            return Some(Stop("令呪の対象不一致"));
        }
        if ev.stage == self.sent {
            self.spent_seen = false;
            return Some(Wait);
        }
        match (self.sent, ev.stage) {
            (Stage::Open, Stage::Charge)
            | (Stage::Charge, Stage::Confirm)
            | (Stage::Confirm, Stage::Target)
                if o.screen == "command_spell" && ev.button.is_some() =>
            {
                self.sent = ev.stage;
                Some(Act(Intent::CommandSpell(ev.stage, self.slot)))
            }
            (Stage::Target, Stage::Spent)
                if o.screen == "battle"
                    && o.master_open == Some(false)
                    && o.wave == Some(self.wave)
                    && o.turn == Some(self.turn)
                    && ev.button.is_none() =>
            {
                if std::mem::replace(&mut self.spent_seen, true) {
                    None
                } else {
                    Some(Wait)
                }
            }
            _ => Some(Stop("令呪の表示順または消費結果が不一致です")),
        }
    }
}
