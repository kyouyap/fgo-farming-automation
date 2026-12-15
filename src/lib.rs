pub mod actions;
pub mod battle;
pub mod catalog;
pub mod command_spell;
pub mod config;
mod mash;
pub mod native_vision;
mod preflight;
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
    Pick(usize),
    PickFirst(usize),
    Scroll,
    ScrollTop,
    ScrollBack(u32),
    CasterTab,
    SupportTab(config::SupportClass),
    Refresh,
    RefreshConfirm,
    SelectParty(u8),
    Start,
    CommandSpell(command_spell::Stage, u8),
    Bond,
    Exp,
    Loot,
    LootScroll,
    SkipFriend,
    Flow(config::FlowScreen),
    Repeat,
    CloseRefill,
    RetryRepeat,
    RefillBottom,
    RefillTop,
    Apple(config::Fruit),
    IncreaseFruit(u32),
    Confirm(config::Fruit),
    Skill(u8, u8),
    SkillChoiceOpen(u8, u8),
    SkillChoicePick(String, u8),
    SkillChoiceTarget(String, u8),
    MasterMenu(bool),
    MasterSkill(u8),
    OrderChangeSkill,
    OrderChangeSelect(config::OrderChange, config::OrderChangeRow),
    OrderChangeConfirm(config::OrderChange),
    EnemyTarget(u8),
    Target(u8),
    CardBack,
    DetailOpen(u8),
    DetailInfo(u8),
    DetailClose(u8),
    Attack,
    Np(u8),
    Card(u8),
}
pub mod journal;
pub mod loot_pages;
pub mod mirror;
pub mod recovery;
pub mod runner;
pub mod session;
