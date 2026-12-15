//! The hand is inspected only before the first pick. The battle script remains
//! parked at Attack until the third Master skill has a verified cooldown.
use super::*;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    #[default]
    Idle,
    Back,
    Opening,
    Casting,
    Closing,
    Used,
}

pub(super) fn consider(
    rule: Option<Shuffle>,
    wave: u8,
    stage: &mut Stage,
    nps: &[u8],
    o: &Observation,
) -> Option<Decision> {
    let rule = rule?;
    if rule.wave != wave || *stage != Stage::Idle || o.picks != 0 {
        return None;
    }
    let needed = match rule.when {
        ShuffleWhen::NoNpMatching => {
            if nps.is_empty() {
                return None;
            }
            if o.card_owners.iter().any(|v| !matches!(v, Some(1..=3))) {
                return Some(Stop("シャッフル判定のカード所持者不明"));
            }
            !o.card_owners
                .iter()
                .flatten()
                .any(|owner| nps.contains(owner))
        }
        ShuffleWhen::NoEffective => {
            if o.card_affinities.contains(&None) {
                return Some(Stop("シャッフル判定の相性不明"));
            }
            !o.card_affinities.contains(&Some(Affinity::Weak))
        }
    };
    if !needed {
        return None;
    }
    if o.card_back.is_none() || o.capture_origins.is_none() || o.cards.contains(&None) {
        return Some(Stop("未選択の手札と戻るボタンを確認できません"));
    }
    *stage = Stage::Back;
    Some(Act(Intent::CardBack))
}

pub(super) fn advance(s: &mut Battle, o: &Observation) -> Option<Decision> {
    use Stage::*;
    if matches!(s.shuffle, Idle | Used) {
        return None;
    }
    if o.screen == "cards" && s.shuffle == Back && o.picks == 0 {
        return Some(Wait);
    }
    if o.screen != "battle"
        || o.wave != Some(s.wave)
        || o.turn != Some(s.turn)
        || o.capture_origins.is_none()
        || o.master_open.is_none()
        || s.locked_enemy
            .is_some_and(|n| !o.visible_enemy(n) || o.enemy_target != Some(n))
    {
        return Some(Stop("シャッフル中に戦闘状態が変わりました"));
    }
    if let Some(next) = acknowledge(s, o) {
        return Some(next);
    }
    Some(match s.shuffle {
        Back if o.master_open == Some(false) => {
            s.shuffle = Opening;
            menu(s, true)
        }
        Opening if o.can_cast_master(3) => {
            s.shuffle = Casting;
            s.pending = Some(Pending::Master {
                slot: 3,
                target: None,
                reopened: false,
            });
            Act(Intent::MasterSkill(3))
        }
        Casting if o.master_open == Some(true) => {
            s.shuffle = Closing;
            menu(s, false)
        }
        Casting | Closing if o.master_open == Some(false) => {
            s.shuffle = Used;
            Act(Intent::Attack)
        }
        _ => Stop("シャッフル用の魔術礼装を確認できません"),
    })
}
