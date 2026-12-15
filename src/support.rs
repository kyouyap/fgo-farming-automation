use crate::{
    config::Quest,
    mash::{Filter, requirements_for},
    vision::Row,
};
#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    Pick(usize),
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
}
/// An ordered alternative only adds requirements to the common filters.
pub fn route(row: &Row, q: &Quest, ce: Option<u32>) -> Option<usize> {
    q.support.routes.iter().position(|r| {
        r.servant.as_ref().is_none_or(|name| {
            row.name.as_ref() == Some(name) && row.np.as_ref().is_some_and(|np| !np.is_empty())
        }) && r
            .min_class_score
            .is_none_or(|n| row.class_score.is_some_and(|v| (n..=62).contains(&v)))
            && r.min_grand_score
                .is_none_or(|n| row.grand_score.is_some_and(|v| (n..=16).contains(&v)))
            && (!r.require_bond_np50 || row.bond_np50 == Some(true))
            && row.level.is_some_and(|v| (r.min_level..=120).contains(&v))
            && row
                .np_level
                .is_some_and(|v| (r.min_np_level..=5).contains(&v))
            && r.player_alias
                .as_ref()
                .is_none_or(|a| row.player_alias.as_ref() == Some(a))
            && (r.mlb_ce.is_none() || (ce.is_some() && row.ce == ce && row.mlb == Some(true)))
    })
}
pub fn reason(row: &Row, q: &Quest, ce: Option<u32>) -> Option<&'static str> {
    let s = &q.support;
    if !(0.25..=0.86).contains(&row.y) {
        return Some("行が見切れています");
    }
    if let Some(name) = &s.servant
        && (row.name.as_ref() != Some(name) || row.np.as_ref().is_none_or(String::is_empty))
    {
        return Some("サーヴァント・宝具不一致または不明");
    }
    if s.grand && row.grand != Some(true) {
        return Some("冠位未確認");
    }
    if s.require_bond_np50 && row.bond_np50 != Some(true) {
        return Some("絆礼装のNP50%未確認");
    }
    if s.reward_ce.is_some() && row.reward_ce_matched != Some(true) {
        return Some("報酬礼装不一致または不明");
    }
    if s.reward_mlb.is_some() && row.reward_mlb != s.reward_mlb {
        return Some("報酬礼装の最大解放不一致または不明");
    }
    if s.ce.is_some() && (ce.is_none() || row.ce != ce) {
        return Some("礼装不一致または不明");
    }
    if s.mlb.is_some() && row.mlb != s.mlb {
        return Some("最大解放不一致または不明");
    }
    if s.friends_only && row.friend != Some(true) {
        return Some("フレンド未確認");
    }
    if !s.routes.is_empty() && route(row, q, ce).is_none() {
        return Some("フレンド別条件・宝具・礼装の組み合わせ不一致");
    }
    match requirements_for(row, s) {
        Filter::Fail(_) => Some("レベル・スコア・スキル不足または不明"),
        Filter::WaitingForPanel => Some("表示待ち"),
        Filter::Pass => None,
    }
}
pub(crate) fn visible(rows: &[Row], q: &Quest, ce: Option<u32>, repeat: bool) -> Option<Choice> {
    let mut best = None;
    let mut waiting = false;
    for (i, r) in rows.iter().enumerate() {
        if !repeat && route(r, q, ce).is_some_and(|i| q.support.routes[i].repeat_only) {
            continue;
        }
        match reason(r, q, ce) {
            None => {
                let rank = route(r, q, ce).unwrap_or(0);
                if best.is_none_or(|(prev, _)| rank < prev) {
                    best = Some((rank, i));
                }
            }
            Some("表示待ち") => waiting = true,
            _ => {}
        }
    }
    if let Some((_, i)) = best {
        return Some(Choice::Pick(i));
    }
    waiting.then_some(Choice::Wait)
}
pub fn choose(rows: &[Row], q: &Quest, search: &mut Search) -> Choice {
    if let Some(choice) = visible(rows, q, search.ce, false) {
        return choice;
    }
    if !search.end {
        return Choice::Scroll;
    }
    if search.refreshes >= q.support.max_refreshes {
        return Choice::Stop;
    }
    if !search.ready {
        return Choice::Wait;
    }
    search.refreshes += 1;
    Choice::Refresh
}
