use crate::{Decision, Decision::*, Intent, config::*, vision::Observation};

enum Pending {
    Servant {
        key: u8,
        target: Option<u8>,
    },
    Master {
        slot: u8,
        target: Option<u8>,
        reopened: bool,
    },
    Enemy(u8),
}

struct NpCheck {
    geometry: crate::mirror::Geometry,
    origins: crate::vision::CaptureOrigins,
    attempts: u8,
}

#[derive(Default)]
pub struct Battle {
    last_id: Option<u64>,
    wave: u8,
    turn: u32,
    within: usize,
    step: usize,
    pending: Option<Pending>,
    menu_request: Option<bool>,
    locked_enemy: Option<u8>,
    attacking: bool,
    picks: usize,
    faces: Vec<(u8, Color)>,
    np_check: Option<NpCheck>,
}
impl Battle {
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
                Action::Skill { skill } if skill.target.is_none() => {
                    keys.push((skill.servant - 1) * 3 + skill.slot)
                }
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
            ..Default::default()
        })
    }

    // Recover a complete, unambiguous set of buffs. Never replay a skill.
    pub(crate) fn after_buffs(actions: &[Action], o: &Observation) -> anyhow::Result<Self> {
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
                Action::Skill { skill } if skill.target.is_none() => {
                    skills.push((skill.servant - 1) * 3 + skill.slot)
                }
                Action::MasterSkill { master_skill: m } if m.target.is_none() => {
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
            ..Default::default()
        })
    }
}
pub fn next(q: &Quest, s: &mut Battle, o: &Observation) -> Decision {
    if o.screen == "win" {
        return Done;
    }
    if s.last_id.is_some_and(|id| id >= o.id) {
        return Wait;
    }
    s.last_id = Some(o.id);
    if let Some(check) = &s.np_check
        && (o.screen != "cards"
            || o.geometry != check.geometry
            || o.capture_origins.as_ref() != Some(&check.origins)
            || o.picks as usize != s.picks)
    {
        return Stop("宝具再確認中に画面・選択数が変化");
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
        if turn != s.turn {
            if turn != s.turn + 1
                || wave == 0
                || wave < s.wave
                || wave > s.wave.saturating_add(1)
                || (s.turn > 0 && s.picks != 3)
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
    let start = q.turns.partition_point(|t| t.wave < s.wave);
    let turns = &q.turns[start..];
    let turns = &turns[..turns.partition_point(|t| t.wave == s.wave)];
    let (actions, cards_before_np, priority, chains) = if let Some(t) = turns.get(s.within) {
        (
            t.actions.as_slice(),
            usize::from(t.cards_before_np),
            t.card_priority,
            t.chain_priority.as_deref(),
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
        (&[][..], 0, f.card_priority, f.chain_priority.as_deref())
    };
    if o.screen == "battle" {
        if s.attacking {
            return Wait;
        }
        return prepare(actions, s, o);
    }
    if o.picks as usize > s.picks {
        return Stop("カード選択数不一致");
    }
    if (o.picks as usize) < s.picks || s.picks == 3 {
        return Wait;
    }
    let (priority, chains) = q.card_policy(s.wave, priority, chains);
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
    // Portraits can still be animating after the card controls appear.
    // Never combine partial detections or retry an input.
    let nps_picked = s.picks.saturating_sub(cards_before_np).min(planned.len());
    let remaining = &planned[nps_picked..];
    if remaining.iter().any(|n| !o.nps.contains(n)) {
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
                check.attempts, remaining, o.nps, o.picks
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
    let faces_picked = s.picks - nps_picked;
    if s.faces[faces_picked..]
        .iter()
        .any(|&(slot, color)| o.cards[slot as usize - 1] != Some(color))
    {
        return Stop("カード選択中に手札が変化");
    }
    let pick = if s.picks >= cards_before_np
        && let Some(n) = remaining.first()
    {
        Intent::Np(*n)
    } else {
        if s.faces.is_empty() {
            let mut known: Vec<_> = o
                .cards
                .into_iter()
                .enumerate()
                .filter_map(|(i, c)| c.map(|color| (i as u8 + 1, color)))
                .collect();
            known.sort_by_key(|(_, c)| priority.iter().position(|color| color == c));
            let needed = 3 - planned.len();
            if known.len() < needed {
                return Stop("必要な通常カードを識別できません");
            }
            s.faces = if chains.is_empty() {
                known.truncate(needed);
                known
            } else {
                choose_chain(&known, chains).to_vec()
            };
        }
        Intent::Card(s.faces[faces_picked].0)
    };
    s.picks += 1;
    Act(pick)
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
            Pending::Servant { key, target } => {
                if target.is_some() || !o.spent.contains(key) || o.ready.contains(key) {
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

fn prepare(actions: &[Action], s: &mut Battle, o: &Observation) -> Decision {
    if let Some(decision) = acknowledge(s, o) {
        return decision;
    }
    let controls = actions
        .iter()
        .any(|a| matches!(a, Action::MasterSkill { .. } | Action::EnemyTarget { .. }));
    if controls && o.master_open.is_none() {
        return Stop("マスタースキルの開閉不明");
    }
    if !controls && o.master_open == Some(true) {
        return Stop("予定外のマスタースキル表示");
    }
    loop {
        let action = actions.get(s.step);
        if let Some(Action::EnemyTarget { enemy_target: n }) = action {
            if !o.visible_enemy(*n) {
                return Stop("敵の位置または選択状態が不明");
            }
            if o.enemy_target == Some(*n) {
                s.locked_enemy = Some(*n);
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
            Some(Action::MasterSkill { master_skill: m }) => {
                if o.master_open == Some(false) {
                    return menu(s, true);
                }
                if !o.can_cast_master(m.slot) {
                    return Stop("マスタースキル使用不可");
                }
                s.pending = Some(Pending::Master {
                    slot: m.slot,
                    target: m.target,
                    reopened: false,
                });
                Act(Intent::MasterSkill(m.slot))
            }
            _ if o.master_open == Some(true) => menu(s, false),
            Some(Action::EnemyTarget { enemy_target: n }) => {
                s.pending = Some(Pending::Enemy(*n));
                Act(Intent::EnemyTarget(*n))
            }
            Some(Action::Skill { skill }) => {
                let key = (skill.servant - 1) * 3 + skill.slot;
                if !o.ready.contains(&key) || o.spent.contains(&key) {
                    return Stop("スキル使用不可");
                }
                s.pending = Some(Pending::Servant {
                    key,
                    target: skill.target,
                });
                Act(Intent::Skill(skill.servant, skill.slot))
            }
            Some(Action::Np { .. }) | None => {
                s.attacking = true;
                Act(Intent::Attack)
            }
        };
    }
}

fn choose_chain(known: &[(u8, Color)], chains: &[Chain]) -> [(u8, Color); 3] {
    // At most ten triples. Equal ranks preserve color priority and left-to-right order.
    let mut best = [known[0], known[1], known[2]];
    let mut rank = usize::MAX;
    for (i, &a) in known.iter().enumerate() {
        for (j, &b) in known.iter().enumerate().skip(i + 1) {
            for &c in &known[j + 1..] {
                let kind = match (a.1, b.1, c.1) {
                    (Color::Arts, Color::Arts, Color::Arts) => Chain::Arts,
                    (Color::Buster, Color::Buster, Color::Buster) => Chain::Buster,
                    (Color::Quick, Color::Quick, Color::Quick) => Chain::Quick,
                    (x, y, z) if x != y && y != z && x != z => Chain::Mighty,
                    _ => Chain::Avoid,
                };
                let score = chains
                    .iter()
                    .position(|v| *v == kind)
                    .unwrap_or(chains.len());
                if score < rank {
                    rank = score;
                    best = [a, b, c];
                }
            }
        }
    }
    best
}
