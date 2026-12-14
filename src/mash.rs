//! Compatibility types for the pinned upstream predicates. No Tauri dependencies.
#![allow(dead_code)]
use crate::vision::Row;
#[derive(PartialEq, Eq, Copy, Clone)]
enum Server {
    Jp,
}
impl Server {
    const ALL: [Server; 1] = [Server::Jp];
}
#[derive(Default)]
struct Region {
    y: f64,
}
#[derive(Default)]
struct SupportRowMatch {
    row_region: Region,
    name_text: String,
    np_matched_name: String,
    skill_panel: Option<String>,
    star_map_score: Option<u32>,
    grand_star_map_score: Option<u32>,
    np_level: Option<u32>,
    servant_level: Option<u32>,
    skill_levels: Vec<Option<u32>>,
    append_skill_levels: Vec<Option<u32>>,
    skill_level_diagnostics: Vec<serde_json::Value>,
    name_score: f64,
    np_score: f64,
}
#[derive(Default)]
struct RunConfig {
    support_grand_mode: bool,
    support_star_map_score_min: Option<u32>,
    support_grand_star_map_score_min: Option<u32>,
    support_servant_level_min: Option<u32>,
    support_noble_phantasm_level_min: Option<u32>,
    support_skill_level_mins: [Option<u32>; 3],
    support_append_skill_level_mins: [Option<u32>; 5],
}
#[rustfmt::skip]
#[allow(clippy::collapsible_if, clippy::nonminimal_bool)]
#[path="../.local/upstream/mash/src-tauri/src/runner/support/requirements.rs"]
mod requirements;
pub(crate) use requirements::SupportLevelFilter as Filter;
pub(crate) fn skills(row: &Row, minimum: [Option<u8>; 3]) -> Filter {
    let candidate = SupportRowMatch {
        row_region: Region { y: row.y },
        name_text: row.name.clone().unwrap_or_default(),
        np_matched_name: row.np.clone().unwrap_or_default(),
        skill_panel: row.panel.clone(),
        skill_levels: row.skills.to_vec(),
        servant_level: row.level,
        ..Default::default()
    };
    let config = RunConfig {
        support_skill_level_mins: minimum.map(|n| n.map(u32::from)),
        ..Default::default()
    };
    requirements::support_row_matches_level_requirements_with_progress(
        Server::Jp,
        &config,
        &candidate,
        &mut Default::default(),
    )
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point(pub f64, pub f64);
impl Point {
    const fn new(x: f64, y: f64) -> Self {
        Self(x, y)
    }
}
fn parse_index(value: &str, prefix: &str) -> Option<usize> {
    value
        .strip_prefix(prefix)?
        .parse::<usize>()
        .ok()?
        .checked_sub(1)
}
include!(concat!(env!("OUT_DIR"), "/mash_ops.rs"));
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApRecoveryItem {
    Rainbow,
    Gold,
    Silver,
    Bronze,
    Copper,
}
#[derive(Clone, Copy)]
enum ApRecoveryPage {
    Top,
    Bottom,
}
pub(crate) struct ApRecoveryTemplate {
    item: ApRecoveryItem,
    page: ApRecoveryPage,
    label: &'static str,
    pub template_key: &'static str,
}
