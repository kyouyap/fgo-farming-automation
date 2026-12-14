pub mod battle;
pub mod catalog;
pub mod config;
mod mash;
pub mod support;
pub mod vision;
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Act(Intent),
    Wait,
    Stop(&'static str),
    Done,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    Skill(u8, u8),
    Target(u8),
    Attack,
    Np(u8),
    Card(u8),
}
