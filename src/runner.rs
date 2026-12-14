use crate::{
    battle::Battle,
    config::{Quest, Runs},
    journal::{Event, Journal, Run},
    support::{Choice, Search},
    vision::Observation,
    *,
};
use Decision::*;
use Intent::*;
use anyhow::Result;
use std::time::Duration;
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
pub struct Runner {
    pub q: Quest,
    pub run: Run,
    phase: Phase,
    search: Search,
    battle: Battle,
    last: Option<String>,
    last_id: Option<u64>,
    repeat: bool,
}
impl Runner {
    pub fn new(q: Quest, run: Run, ce: Option<u32>) -> Self {
        Self {
            q,
            run,
            phase: Phase::Search,
            search: Search {
                ce,
                ..Default::default()
            },
            battle: Battle::default(),
            last: None,
            last_id: None,
            repeat: false,
        }
    }
    pub fn record(&mut self, j: &mut Journal, e: Event) -> Result<()> {
        self.run = j.apply(&self.run.id, e)?;
        Ok(())
    }
    pub fn step(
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
        let d = if matches!(self.q.runs,Runs::Count(n) if self.run.wins>=n) {
            Done
        } else if elapsed >= Duration::from_secs(120) {
            Stop("画面待機タイムアウト")
        } else if self.last_id.is_some_and(|id| id >= o.id) {
            Wait
        } else {
            self.last_id = Some(o.id);
            self.decide(o, j)?
        };
        match &d {
            Done => self.record(j, Event::Finish)?,
            Stop(why) => {
                self.phase = Phase::Stopped;
                self.record(j, Event::Stop((*why).into()))?;
            }
            Act(_) => self.last = Some(o.screen.clone()),
            Wait => {}
        }
        Ok(d)
    }
    fn decide(&mut self, o: &Observation, j: &mut Journal) -> Result<Decision> {
        if o.screen == "loading" {
            return Ok(Wait);
        }
        let u = &self.run.usage;
        if let Some(f) = u.pending {
            let changed = matches!((u.before_ap,o.ap),(Some(a),Some(b)) if b>a)
                || matches!((u.before_stock,o.stock.get(&f)),(Some(a),Some(b)) if a.checked_sub(1)==Some(*b));
            if !changed {
                return Ok(
                    if matches!(o.screen.as_str(), "confirm" | "refill" | "support") {
                        Wait
                    } else {
                        Stop("回復の成否不明")
                    },
                );
            }
            self.record(j, Event::Confirmed)?;
        }
        if self.last.as_deref() == Some(&o.screen)
            && !matches!(
                o.screen.as_str(),
                "support" | "battle" | "cards" | "target" | "refill"
            )
        {
            return Ok(Wait);
        }
        Ok(match o.screen.as_str() {
            "support" if matches!(self.phase, Phase::Search | Phase::Repeating) => {
                if self.run.usage.selection.is_some() {
                    return Ok(Stop("未確定の選択"));
                }
                self.phase = Phase::Search;
                self.search.end = o.end;
                self.search.ready = o.refresh_ready;
                match support::choose(&o.rows, &self.q, &mut self.search) {
                    Choice::Pick(index) => {
                        self.phase = Phase::Picked;
                        Act(Pick(index))
                    }
                    Choice::Scroll => Act(Scroll),
                    Choice::Refresh => {
                        self.phase = Phase::Refresh;
                        Act(Refresh)
                    }
                    Choice::Wait => Wait,
                    Choice::Stop => Stop("サポート更新上限"),
                }
            }
            "support" if matches!(self.phase, Phase::Picked | Phase::Refresh) => Wait,
            "refresh_confirm" if self.phase == Phase::Refresh => {
                self.phase = Phase::Search;
                Act(RefreshConfirm)
            }
            "party" if self.phase == Phase::Picked && o.party_ok => {
                self.record(j, Event::Depart)?;
                self.phase = Phase::Playing;
                Act(Start)
            }
            "battle" if self.phase == Phase::Picked && self.repeat => {
                self.record(j, Event::Depart)?;
                self.phase = Phase::Playing;
                battle::next(&self.q, &mut self.battle, o)
            }
            "battle" | "cards" | "target" if self.phase == Phase::Playing => {
                battle::next(&self.q, &mut self.battle, o)
            }
            "win" | "bond_up" if self.phase == Phase::Playing => {
                self.record(j, Event::Victory)?;
                self.phase = Phase::Results;
                if matches!(self.q.runs,Runs::Count(n) if self.run.wins>=n) {
                    Done
                } else {
                    Act(Bond)
                }
            }
            "win" | "bond_up" if self.phase == Phase::Results => Act(Bond),
            "exp" | "master_up" | "exp_up" if self.phase == Phase::Results => Act(Exp),
            "loot" if self.phase == Phase::Results => Act(Loot),
            "friend_request" if self.phase == Phase::Results => Act(SkipFriend),
            "repeat" if self.phase == Phase::Results => {
                self.phase = Phase::Repeating;
                self.repeat = true;
                self.battle = Battle::default();
                self.search.refreshes = 0;
                Act(Repeat)
            }
            "refill" | "confirm" if self.phase == Phase::Repeating => {
                recovery::next(&self.q, &self.run.usage, o)
            }
            _ => Stop("画面・編成・進行が一致しません"),
        })
    }
}
