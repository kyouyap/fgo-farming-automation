use crate::{
    config::{BondCeEffect, PreferredCe, Quest, SupportFallback, SupportMode},
    mash::{Filter, requirements_for},
    vision::Row,
};
#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    Pick(usize),
    PickFirst(usize),
    ScrollTop,
    Manual,
    Scroll,
    Refresh,
    Wait,
    Stop,
}
#[derive(Default)]
pub struct Search {
    pub refreshes: u32,
    pub end: bool,
    pub ready: bool,
    pub ce: Option<u32>,
    pub fallback_first: bool,
}
impl Search {
    pub(crate) fn mode(&self, q: &Quest) -> SupportMode {
        if self.fallback_first {
            SupportMode::First
        } else {
            q.support.mode
        }
    }
}
pub(crate) const FIRST_SCROLL_POSITION: u32 = 96;

fn matches_bond_effect(row: &Row, effect: Option<BondCeEffect>) -> bool {
    effect.is_none_or(|required| row.grand == Some(true) && row.bond_ce_effect == Some(required))
}

fn matches_preferred_ces(row: &Row, candidates: &[PreferredCe], both: bool) -> bool {
    if candidates.is_empty() {
        return true;
    }
    let matches = |name: Option<&str>, mlb| {
        candidates.iter().any(|candidate| {
            name == Some(candidate.ce.as_str()) && (!candidate.mlb || mlb == Some(true))
        })
    };
    let normal = matches(row.preferred_normal_ce.as_deref(), row.mlb);
    let reward =
        row.grand == Some(true) && matches(row.preferred_reward_ce.as_deref(), row.reward_mlb);
    if both {
        normal && reward
    } else {
        normal || reward
    }
}

/// An ordered alternative only adds requirements to the common filters.
pub fn route(row: &Row, q: &Quest, ce: Option<u32>) -> Option<usize> {
    eligible_route(
        row,
        q,
        ce,
        !q.routed_parties() || q.party_selection.is_some(),
    )
}
pub(crate) fn eligible_route(row: &Row, q: &Quest, ce: Option<u32>, repeat: bool) -> Option<usize> {
    q.support.routes.iter().position(|r| {
        (repeat || !r.repeat_only)
            && (!repeat || r.party_selection.is_none() || r.party_selection == q.party_selection)
            && r.servant.as_ref().is_none_or(|name| {
                row.name.as_ref() == Some(name) && row.np.as_ref().is_some_and(|np| !np.is_empty())
            })
            && r.min_class_score
                .is_none_or(|n| row.class_score.is_some_and(|v| (n..=62).contains(&v)))
            && r.min_grand_score
                .is_none_or(|n| row.grand_score.is_some_and(|v| (n..=16).contains(&v)))
            && (!r.require_bond_np50 || row.bond_np50 == Some(true))
            && matches_bond_effect(row, r.bond_ce_effect)
            && row.level.is_some_and(|v| (r.min_level..=120).contains(&v))
            && row
                .np_level
                .is_some_and(|v| (r.min_np_level..=5).contains(&v))
            && r.player_alias
                .as_ref()
                .is_none_or(|a| row.player_alias.as_ref() == Some(a))
            && matches_preferred_ces(
                row,
                &r.preferred_ces,
                r.require_both_normal_and_reward_match,
            )
            && r.mlb_ce.as_ref().is_none_or(|wanted| {
                row.mlb == Some(true)
                    && row.ce.is_some()
                    && if q
                        .support
                        .routes
                        .iter()
                        .filter_map(|r| r.mlb_ce.as_ref())
                        .any(|n| n != wanted)
                    {
                        row.route_ce.as_ref() == Some(wanted)
                    } else {
                        row.ce == ce
                    }
            })
    })
}
pub fn reason(row: &Row, q: &Quest, ce: Option<u32>) -> Option<&'static str> {
    reason_for(
        row,
        q,
        ce,
        !q.routed_parties() || q.party_selection.is_some(),
        false,
    )
}
fn reason_for(
    row: &Row,
    q: &Quest,
    ce: Option<u32>,
    repeat: bool,
    fallback_first: bool,
) -> Option<&'static str> {
    let s = &q.support;
    if !(0.25..=0.86).contains(&row.y) {
        return Some("行が見切れています");
    }
    if !s.images.is_empty() && row.images_match != Some(true) {
        return Some("登録画像不一致または不明");
    }
    if !fallback_first
        && let Some(name) = &s.servant
        && (row.name.as_ref() != Some(name) || row.np.as_ref().is_none_or(String::is_empty))
    {
        return Some("サーヴァント・宝具不一致または不明");
    }
    if let Some(fga) = &s.fga_preferred {
        if !fallback_first && !fga.servants.is_empty() && row.preferred_servant_match != Some(true)
        {
            return Some("優先サーヴァントの登録画像が不一致または不明");
        }
        if !fga.equipped_ces.is_empty() && row.equipped_ce_match != Some(true) {
            return Some("装備した通常礼装の登録画像が不一致または不明");
        }
        if s.friends_only
            && !fga.friend_names.is_empty()
            && row.preferred_friend_match != Some(true)
        {
            return Some("フレンド名の登録画像が不一致または不明");
        }
    }
    if s.max_ascended && row.max_ascended != Some(true) {
        return Some("最終再臨未確認");
    }
    if s.grand && row.grand != Some(true) {
        return Some("冠位未確認");
    }
    if s.require_bond_np50 && row.bond_np50 != Some(true) {
        return Some("絆礼装のNP50%未確認");
    }
    if !matches_bond_effect(row, s.bond_ce_effect) {
        return Some("絆礼装の通常効果未確認");
    }
    if !matches_preferred_ces(
        row,
        &s.preferred_ces,
        s.require_both_normal_and_reward_match,
    ) {
        return Some("優先礼装の種類・最大解放が不一致または不明");
    }
    if s.reward_ce.is_some() && row.reward_ce_matched != Some(true) {
        return Some("報酬礼装不一致または不明");
    }
    if s.reward_mlb.is_some() && row.reward_mlb != s.reward_mlb {
        return Some("報酬礼装の最大解放不一致または不明");
    }
    if !fallback_first && s.ce.is_some() && (ce.is_none() || row.ce != ce) {
        return Some("礼装不一致または不明");
    }
    if !fallback_first && s.mlb.is_some() && row.mlb != s.mlb {
        return Some("最大解放不一致または不明");
    }
    let friend = if q.fga_friend_badges() {
        row.fga_friend
    } else {
        row.friend
    };
    if s.friends_only && friend != Some(true) {
        return Some("フレンド未確認");
    }
    if !s.routes.is_empty() && eligible_route(row, q, ce, repeat).is_none() {
        return Some("フレンド別条件・宝具・礼装の組み合わせ不一致");
    }
    match requirements_for(row, s) {
        Filter::Fail(_) => Some("レベル・スコア・スキル不足または不明"),
        Filter::WaitingForPanel => Some("表示待ち"),
        Filter::Pass => None,
    }
}
pub(crate) fn at_top(position: Option<u32>, mirrored: bool) -> bool {
    let top = if mirrored { FIRST_SCROLL_POSITION } else { 97 };
    position.is_some_and(|y| (top.saturating_sub(1)..=top).contains(&y))
}
pub(crate) fn first_row(rows: &[Row]) -> Option<(usize, &Row)> {
    rows.iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a.y.total_cmp(&b.y))
        .filter(|(_, row)| (0.38..=0.45).contains(&row.y))
}

pub(crate) fn visible(rows: &[Row], q: &Quest, search: &Search, repeat: bool) -> Option<Choice> {
    match search.mode(q) {
        SupportMode::Manual => return Some(Choice::Manual),
        SupportMode::First => {
            let (i, row) = first_row(rows)?;
            return Some(
                match reason_for(row, q, search.ce, repeat, search.fallback_first) {
                    None => Choice::PickFirst(i),
                    Some("表示待ち") => Choice::Wait,
                    Some(_) => Choice::Manual,
                },
            );
        }
        SupportMode::Preferred => {}
    }
    let mut best = None;
    let mut waiting = false;
    for (i, row) in rows.iter().enumerate() {
        match reason_for(row, q, search.ce, repeat, false) {
            None => {
                let rank = eligible_route(row, q, search.ce, repeat).unwrap_or(0);
                if best.is_none_or(|(previous_rank, previous_y, _)| {
                    if q.support.fga_preferred.is_some() {
                        row.y < previous_y
                    } else {
                        rank < previous_rank
                    }
                }) {
                    best = Some((rank, row.y, i));
                }
            }
            Some("表示待ち") => waiting = true,
            _ => {}
        }
    }
    if let Some((_, _, i)) = best {
        return Some(Choice::Pick(i));
    }
    waiting.then_some(Choice::Wait)
}
pub(crate) fn advance(q: &Quest, search: &mut Search) -> Choice {
    if !search.end {
        return match search.mode(q) {
            SupportMode::Preferred => Choice::Scroll,
            SupportMode::First => Choice::Wait,
            SupportMode::Manual => Choice::Manual,
        };
    }
    if search.refreshes >= q.support.max_refreshes {
        return match (search.mode(q), q.support.fallback) {
            (SupportMode::Preferred, Some(SupportFallback::First)) => {
                search.fallback_first = true;
                Choice::Wait
            }
            (SupportMode::Preferred, None) => Choice::Stop,
            _ => Choice::Manual,
        };
    }
    if !search.ready {
        return Choice::Wait;
    }
    search.refreshes += 1;
    Choice::Refresh
}
pub fn choose(rows: &[Row], q: &Quest, search: &mut Search) -> Choice {
    visible(rows, q, search, false).unwrap_or_else(|| advance(q, search))
}
