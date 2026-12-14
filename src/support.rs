use crate::{
    config::Quest,
    mash::{Filter, skills},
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
    if s.ce.is_some() && (ce.is_none() || row.ce != ce) {
        return Some("礼装不一致または不明");
    }
    if s.mlb.is_some() && row.mlb != s.mlb {
        return Some("最大解放不一致または不明");
    }
    if s.friends_only && row.friend != Some(true) {
        return Some("フレンド未確認");
    }
    match skills(row, s.min_skills) {
        Filter::Fail(_) => Some("スキル不足または不明"),
        Filter::WaitingForPanel => Some("表示待ち"),
        Filter::Pass => None,
    }
}
pub fn choose(rows: &[Row], q: &Quest, search: &mut Search) -> Choice {
    let mut waiting = false;
    for (i, r) in rows.iter().enumerate() {
        match reason(r, q, search.ce) {
            None => return Choice::Pick(i),
            Some("表示待ち") => waiting = true,
            _ => {}
        }
    }
    if waiting {
        return Choice::Wait;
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
