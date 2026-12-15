use super::FacePick;
use crate::config::{BraveChain, CardPolicy, Chain, Color, ServantTarget};

pub(super) fn servant_slots(
    targets: &[ServantTarget],
    roster: &[Option<String>; 3],
) -> Option<Vec<u8>> {
    let distinct_roster = roster
        .iter()
        .enumerate()
        .all(|(i, actor)| actor.is_some() && !roster[..i].contains(actor));
    let mut slots = Vec::new();
    for target in targets {
        let slot = match target {
            ServantTarget::Front(slot) => *slot,
            ServantTarget::Named { actor } => {
                let mut matches = roster
                    .iter()
                    .enumerate()
                    .filter_map(|(i, name)| (name.as_ref() == Some(actor)).then_some(i as u8 + 1));
                match (matches.next(), matches.next()) {
                    (Some(slot), None) => slot,
                    (None, None) if distinct_roster => continue,
                    _ => return None,
                }
            }
        };
        if slots.contains(&slot) || !(1..=3).contains(&slot) {
            return None;
        }
        slots.push(slot);
    }
    Some(slots)
}

pub(super) struct Selection {
    pub faces: Vec<FacePick>,
    pub chain: Option<Chain>,
    pub verify_owner: bool,
}

pub(super) fn choose(
    known: &[FacePick],
    policy: &CardPolicy<'_>,
    nps: &[u8],
    np_colors: &[Option<Color>; 3],
) -> Option<Selection> {
    let needed = 3 - nps.len();
    let prefer_brave = matches!(policy.brave, BraveChain::Always | BraveChain::WithNp);
    let avoid_brave = policy.brave == BraveChain::Avoid;
    if policy.chains.is_empty() && !prefer_brave && !avoid_brave {
        return Some(Selection {
            faces: known[..needed].to_vec(),
            chain: None,
            verify_owner: false,
        });
    }

    let mut best = None;
    let avoid_order_by_owner =
        needed > 1 && policy.avoid_order_by_owner && known.iter().all(|card| card.owner.is_some());
    let limit = 1_u8 << known.len();
    for mask in (1..limit)
        .rev()
        .filter(|mask| mask.count_ones() as usize == needed)
    {
        let mut faces: Vec<_> = known
            .iter()
            .copied()
            .enumerate()
            .filter(|(rank, _)| mask & (1 << (known.len() - 1 - rank)) != 0)
            .collect();
        let owner = faces[0].1.owner;
        let owners_known = faces.iter().all(|(_, face)| face.owner.is_some());
        let brave = owner.is_some()
            && faces.iter().all(|(_, face)| face.owner == owner)
            && nps.iter().all(|&np| Some(np) == owner);
        let avoided = avoid_brave && owners_known && !brave;
        let owner_penalty = (prefer_brave && !brave) || (avoid_brave && !avoided);

        let [a, b, c] = std::array::from_fn(|i| match faces.get(i) {
            Some((_, card)) => Some(card.color),
            None => np_colors[usize::from(nps[i - needed] - 1)],
        });
        let color_chain = match (a, b, c) {
            (Some(Color::Arts), Some(Color::Arts), Some(Color::Arts)) => Some(Chain::Arts),
            (Some(Color::Buster), Some(Color::Buster), Some(Color::Buster)) => Some(Chain::Buster),
            (Some(Color::Quick), Some(Color::Quick), Some(Color::Quick)) => Some(Chain::Quick),
            (Some(a), Some(b), Some(c)) if a != b && b != c && a != c => Some(Chain::Mighty),
            (Some(_), Some(_), Some(_)) => Some(Chain::Avoid),
            _ => None,
        };
        let chain_rank = policy
            .chains
            .iter()
            .position(|&kind| (kind == Chain::Brave && brave) || Some(kind) == color_chain);
        let chain = chain_rank.map(|i| policy.chains[i]);
        let alternate_avoid =
            avoid_order_by_owner && chain == Some(Chain::Avoid) && !(prefer_brave && brave);
        // FGA's Avoid search gives a different previous owner priority before face rank.
        // Within a fixed combination, this only changes order, not its valid colors.
        if alternate_avoid {
            for i in 1..faces.len() {
                let previous = faces[i - 1].1.owner;
                if let Some(next) = faces[i..]
                    .iter()
                    .position(|(_, face)| face.owner != previous)
                {
                    faces[i..=i + next].rotate_right(1);
                }
            }
        } else if avoided
            && faces.len() == 3
            && faces[0].1.owner == faces[1].1.owner
            && faces[0].1.owner != faces[2].1.owner
        {
            faces.swap(1, 2);
        }
        let face_rank: [(bool, usize); 3] = std::array::from_fn(|i| {
            faces.get(i).map_or((false, 0), |&(rank, card)| {
                (
                    (avoided || alternate_avoid) && i > 0 && faces[i - 1].1.owner == card.owner,
                    rank,
                )
            })
        });
        let score = (
            owner_penalty,
            chain_rank.unwrap_or(policy.chains.len()),
            face_rank,
        );
        if best.as_ref().is_none_or(|(prior, _)| score < *prior) {
            best = Some((
                score,
                Selection {
                    faces: faces.into_iter().map(|(_, face)| face).collect(),
                    chain,
                    verify_owner: avoid_brave
                        || alternate_avoid
                        || (prefer_brave && brave)
                        || chain == Some(Chain::Brave),
                },
            ));
        }
    }
    let (score, selected) = best?;
    if avoid_brave && score.0 && known.iter().any(|card| card.owner.is_none()) {
        return None;
    }
    Some(selected)
}

/// FGA's non-chain picker orders the top three by owner before taking the
/// prefix left by NPs. It does not apply the general damage swap afterwards.
pub(super) fn fga_avoid(known: &[FacePick], needed: usize, rearrange: bool) -> Option<Selection> {
    if known.iter().any(|card| card.owner.is_none()) {
        return None;
    }
    let mut pool = known.to_vec();
    if rearrange && let [a, b, c, ..] = known {
        if a.owner == b.owner && b.owner == c.owner {
            if let Some(i) = known.iter().position(|card| card.owner != a.owner) {
                pool.swap(2, i);
                pool.swap(1, 2);
            }
        } else if b.owner == c.owner {
            pool.swap(0, 1);
        } else if a.owner != c.owner {
            pool.swap(1, 2);
        }
    } else {
        for i in 1..needed {
            if let Some(index) = pool[i..]
                .iter()
                .position(|card| card.owner != pool[i - 1].owner)
            {
                pool[i..=i + index].rotate_right(1);
            }
        }
    }
    pool.truncate(needed);
    Some(Selection {
        faces: pool,
        chain: None,
        verify_owner: true,
    })
}
