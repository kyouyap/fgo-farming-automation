use crate::{Decision, Decision::*, Intent, config::*, vision::Observation};
#[derive(Default)]
pub struct Battle {
    last_id: Option<u64>,
    wave: u8,
    turn: u32,
    within: usize,
    step: usize,
    pending: Option<(u8, Option<u8>)>,
    attacking: bool,
    picks: Vec<Intent>,
}
pub fn next(q: &Quest, s: &mut Battle, o: &Observation) -> Decision {
    if o.screen == "win" {
        return Done;
    }
    if s.last_id.is_some_and(|id| id >= o.id) {
        return Wait;
    }
    s.last_id = Some(o.id);
    if o.screen == "target" {
        if let Some((_, target)) = &mut s.pending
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
        if turn != s.turn {
            if turn != s.turn + 1
                || wave == 0
                || wave < s.wave
                || wave > s.wave.saturating_add(1)
                || (s.turn > 0 && s.picks.len() != 3)
            {
                return Stop("戦闘進行が一致しません");
            }
            let within = if s.wave == wave { s.within + 1 } else { 0 };
            *s = Battle {
                wave,
                turn,
                within,
                last_id: Some(o.id),
                ..Default::default()
            };
        } else if wave != s.wave || turn == 0 {
            return Stop("Wave不一致");
        }
    } else if o.screen != "cards" || !s.attacking {
        return Stop("予期しない戦闘画面");
    }
    let turns: Vec<_> = q.turns.iter().filter(|t| t.wave == s.wave).collect();
    let (actions, priority) = if let Some(t) = turns.get(s.within) {
        (t.actions.as_slice(), q.card_priority)
    } else {
        let Some(f) = turns.last().and_then(|t| t.if_enemies_remain.as_ref()) else {
            return Stop("追撃指定なし");
        };
        if s.within - turns.len() >= f.max_turns as usize {
            return Stop("追撃上限");
        }
        (&[][..], f.card_priority.unwrap_or(q.card_priority))
    };
    if o.screen == "battle" {
        if s.attacking {
            return Wait;
        }
        if let Some((key, target)) = s.pending {
            if target.is_some() || !o.spent.contains(&key) {
                return Wait;
            }
            s.pending = None;
            s.step += 1;
        }
        if let Some(Action::Skill { skill }) = actions.get(s.step) {
            let key = (skill.servant - 1) * 3 + skill.slot;
            if !o.ready.contains(&key) || o.spent.contains(&key) {
                return Stop("スキル使用不可");
            }
            s.pending = Some((key, skill.target));
            return Act(Intent::Skill(skill.servant, skill.slot));
        }
        s.attacking = true;
        return Act(Intent::Attack);
    }
    if o.picks as usize > s.picks.len() {
        return Stop("カード選択数不一致");
    }
    if (o.picks as usize) < s.picks.len() || s.picks.len() == 3 {
        return Wait;
    }
    let planned = actions
        .iter()
        .filter_map(|a| {
            if let Action::Np { np } = a {
                Some(*np)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    if planned
        .iter()
        .skip(s.picks.len())
        .any(|n| !o.nps.contains(n))
    {
        return Stop("宝具使用不可");
    }
    let pick = if let Some(n) = planned.get(s.picks.len()) {
        Intent::Np(*n)
    } else {
        let slot = priority.iter().find_map(|color| {
            o.cards
                .iter()
                .enumerate()
                .find(|(i, c)| {
                    **c == Some(*color) && !s.picks.contains(&Intent::Card(*i as u8 + 1))
                })
                .map(|(i, _)| i)
        });
        let Some(slot) = slot else {
            return Stop("通常カード不明");
        };
        Intent::Card(slot as u8 + 1)
    };
    s.picks.push(pick.clone());
    Act(pick)
}
