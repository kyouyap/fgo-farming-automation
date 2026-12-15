//! A scroll is reserved once. Only verified adjacent pages can commit drops.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub type Counts = BTreeMap<String, u32>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PageSpec {
    pub thumb: [usize; 2],
    pub first_y: usize,
}

impl PageSpec {
    pub fn center(&self) -> usize {
        (self.thumb[0] + self.thumb[1]) / 2
    }
}

pub fn validate(pages: &[PageSpec]) -> Result<()> {
    ensure!((2..=16).contains(&pages.len()), "戦利品のページ数は2〜16");
    for (i, p) in pages.iter().enumerate() {
        let [a, b] = p.thumb;
        ensure!(
            (124..=720).contains(&a)
                && (a + 44..=735).contains(&b)
                && (126..=325).contains(&p.first_y),
            "戦利品の表示範囲が不正です"
        );
        ensure!(
            (b - a).abs_diff(pages[0].thumb[1] - pages[0].thumb[0]) <= 5,
            "ページ間でスクロールバーの長さが変化しています"
        );
        if i > 0 {
            let prev = &pages[i - 1];
            let shift = 213 + prev.first_y - p.first_y;
            ensure!(
                p.thumb[0] >= prev.thumb[0] + 9
                    && p.thumb[1] >= prev.thumb[1] + 9
                    && ((p.center() - prev.center()) * 600).abs_diff(shift * (b - a))
                        <= 12 * (b - a) + 2400,
                "戦利品の重複行と移動量が一致しません"
            );
        }
    }
    ensure!(
        pages[0].thumb[0] <= 140
            && pages[0].first_y.abs_diff(131) <= 4
            && pages
                .last()
                .is_some_and(|p| p.thumb[1] >= 713 && p.first_y >= 304),
        "戦利品の先頭または末尾に届きません"
    );
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub counts: Counts,
    pub samples: Vec<u8>,
}
impl Row {
    fn agrees(&self, other: &Self) -> bool {
        self.counts == other.counts
            && self.samples.len() == 7 * 36
            && other.samples.len() == self.samples.len()
            && self
                .samples
                .chunks_exact(36)
                .zip(other.samples.chunks_exact(36))
                .all(|(a, b)| {
                    a.iter()
                        .zip(b)
                        .map(|(l, r)| usize::from(l.abs_diff(*r)))
                        .sum::<usize>()
                        <= 36 * 7
                })
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub index: usize,
    pub rows: [Row; 2],
    pub drag: Option<[usize; 2]>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Progress {
    pub next: usize,
    pub departure: u64,
    pub last: Row,
    pub counts: Counts,
}
pub(crate) fn advance(
    page: &Page,
    previous: Option<&Progress>,
    departure: u64,
) -> Result<Progress> {
    ensure!(
        page.index <= 15 && page.rows.iter().all(|r| r.samples.len() == 7 * 36),
        "戦利品のページ情報が不正です"
    );
    let mut counts = match previous {
        None => {
            ensure!(page.index == 0, "戦利品の先頭がありません");
            page.rows[0].counts.clone()
        }
        Some(prev) => {
            ensure!(
                prev.departure == departure
                    && prev.next == page.index
                    && prev.last.agrees(&page.rows[0]),
                "戦利品のページ順または重複行が一致しません"
            );
            prev.counts.clone()
        }
    };
    for (key, n) in &page.rows[1].counts {
        let total = counts.entry(key.clone()).or_default();
        *total = total.checked_add(*n).context("戦利品の集計上限")?;
    }
    Ok(Progress {
        next: page.index + 1,
        departure,
        last: page.rows[1].clone(),
        counts,
    })
}
