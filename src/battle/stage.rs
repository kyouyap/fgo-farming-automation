//! Attribute a battle whose Wave or turn digits stay below the template floor
//! (#46). Only a departure that this run recorded can start a battle. After
//! that, a turn advances once three cards were sent, and the stage advances
//! when the Wave counter changed. Two identical frames are required before
//! either advance, and any digit that was read must agree.
use super::Battle;
use crate::{
    Decision::{self, *},
    config::Quest,
    native_vision::{StageChange, StageCounter},
    vision::Observation,
};

pub(crate) const UNREAD: &str = "battle_unread";

macro_rules! unread {
    ($why:literal) => {
        concat!(
            "[BATTLE_STAGE_UNREAD] 戦闘画面は見えるがWave・ターンの数字を確定できません（",
            $why,
            "）。入力は送っていません。次: 戦闘画面のまま現在の倍率で preview-wave-1.png・preview-turn-1.png を登録し直し、fgo inspect で Wave・ターンが読めることを確認してから、戦闘の結果を照合してください。"
        )
    };
}

macro_rules! conflict {
    ($tag:literal, $why:literal) => {
        concat!(
            "[",
            $tag,
            "] ",
            $why,
            "。入力は送っていません。次: 戦闘画面を確認し、出撃結果を照合してください。"
        )
    };
}

const NOT_DEPARTED: &str =
    unread!("この実行が記録した出撃の直後ではないため、最初のWave・ターンとして扱いません");
pub(crate) const RESUMED: &str = unread!("再開では出撃直後の推定を使いません");
const OPENING: &str = unread!("出撃直後の戦闘画面が操作できる状態にそろいません");
const TRACKING: &str = unread!("戦闘の途中でWave・ターンを確定できません");
const STALE: &str = unread!("出撃を送信する前の画面です");
const NO_COUNTER: &str = unread!("Wave表示が見えません");
const NO_BASE: &str = unread!("追跡の基準となるWave表示がありません");
const NOT_PLACED: &str = unread!("登録したWave手本の位置を画面で確認できません");
const MENU: &str = unread!("マスタースキルが閉じていることを確認できません");
const TRANSITION: &str = unread!("Wave表示の変化を確定できません");
const SETTLING: &str = unread!("同じ画面を2回確認できません");
const UNSUPPORTED: &str = unread!("令呪やサーヴァント詳細の確認を使う設定には対応していません");
const OPENING_SPENT: &str = conflict!(
    "BATTLE_OPENING_CONFLICT",
    "出撃直後の戦闘画面に使用済みのスキルがあります"
);
const OPENING_DIGITS: &str = conflict!(
    "BATTLE_OPENING_CONFLICT",
    "出撃直後の戦闘画面で読めた数字が Wave 1・ターン1 と一致しません"
);
const PAUSED: &str = "[BATTLE_STAGE_UNREAD] 一時停止またはミラーリング画面の再取得の後は、数字が読めない戦闘のWave・ターンを推定しません。入力は送っていません。次: 戦闘画面を確認し、手動で進めた場合は出撃結果を照合してください。Wave・ターンの数字が読めれば、その画面から続けられます。";
const SECONDARY_DIGITS: &str = conflict!(
    "BATTLE_STAGE_CONFLICT",
    "補助判定で読めたWaveと、追跡しているWave表示の比較が一致しません"
);
const STAGE_DIGITS: &str = conflict!(
    "BATTLE_STAGE_CONFLICT",
    "読めたWave・ターンの数字と追跡したWave・ターンが一致しません"
);

/// The correlation at which the Wave counter is the same stage. A higher
/// `stage_counter` or `minimum` only makes it stricter.
fn same_stage(q: &Quest) -> f64 {
    q.similarity.stage_counter(crate::native_vision::STAGE_SAME)
}

/// The pause epoch and window reacquisitions of a frame. An unread battle is
/// followed only while both stay the same; read digits establish them again.
pub(super) fn marks(o: &Observation) -> (u64, u64) {
    (o.pause_epoch, o.window_gap)
}

/// Why an unread frame that never reached the battle could not be used.
pub(super) fn waiting_reason(s: &Battle) -> &'static str {
    match (s.turn, s.opening_after) {
        (0, None) => NOT_DEPARTED,
        (0, Some(_)) => OPENING,
        _ => TRACKING,
    }
}

/// The frame as an ordinary battle at the attributed stage, or the decision
/// when it cannot be attributed. Waiting keeps the reason for a timeout.
pub(super) fn attribute(
    q: &Quest,
    s: &mut Battle,
    o: &Observation,
) -> Result<Observation, Decision> {
    let wait = |s: &mut Battle, why: &'static str| {
        s.unread = Some(why);
        Err(Wait)
    };
    // Their own checks compare read digits frame by frame.
    if q.detail_scan().is_some() || q.command_spell.is_some() {
        return Err(Stop(UNSUPPORTED));
    }
    let Some(counter) = o.stage.as_ref().filter(|counter| counter.visible()) else {
        return wait(s, NO_COUNTER);
    };
    if o.screen_overlap || o.capture_origins.is_none() || o.geometry.window == 0 {
        return wait(s, NO_COUNTER);
    }
    let (wave, turn, advance) = if s.turn == 0 {
        let Some((after, armed)) = s.opening_after else {
            return wait(s, NOT_DEPARTED);
        };
        if o.id <= after {
            return wait(s, STALE);
        }
        // The battle may have been advanced by hand during a pause.
        if marks(o) != armed {
            return Err(Stop(PAUSED));
        }
        if !counter.placed() {
            return wait(s, NOT_PLACED);
        }
        if o.master_open != Some(false) {
            return wait(s, MENU);
        }
        if !o.spent.is_empty() || !o.master_spent.is_empty() {
            return Err(Stop(OPENING_SPENT));
        }
        (1, 1, true)
    } else {
        if s.marks != Some(marks(o)) {
            return Err(Stop(PAUSED));
        }
        let Some(base) = &s.stage else {
            return wait(s, NO_BASE);
        };
        if !base.placed() {
            return wait(s, NOT_PLACED);
        }
        let change = counter.compare(base, same_stage(q));
        match (s.picked.len() == 3, change) {
            (true, StageChange::Same) => (s.wave, s.turn + 1, true),
            (true, StageChange::Changed) => (s.wave.saturating_add(1), s.turn + 1, true),
            (false, StageChange::Same) => (s.wave, s.turn, false),
            _ => return wait(s, TRANSITION),
        }
    };
    if o.wave.is_some_and(|read| read != wave) || o.turn.is_some_and(|read| read != turn) {
        return Err(Stop(if s.turn == 0 {
            OPENING_DIGITS
        } else {
            STAGE_DIGITS
        }));
    }
    // The first frame of an advance waits for an identical second one.
    let agreed = advance
        && s.candidate
            .take()
            .is_some_and(|first| crate::mirror::same_target(&first, o).is_ok());
    if advance && !agreed {
        s.candidate = Some(o.clone());
        return wait(s, SETTLING);
    }
    s.unread = None;
    s.attributed = Some((o.id, wave, turn));
    let mut attributed = o.clone();
    attributed.screen = "battle".into();
    attributed.wave = Some(wave);
    attributed.turn = Some(turn);
    Ok(attributed)
}

/// A secondary digit reading (calibrated opening or Wave 2/3 fallback) that
/// contradicts a definite comparison of the tracked Wave counter. Both are
/// evidence for the same frame, so a disagreement means no input. Unclear
/// comparisons and the regular 0.985 reading are not second-guessed.
pub(super) fn contradicts(q: &Quest, s: &Battle, o: &Observation, wave: u8) -> Option<Decision> {
    if !o.stage_secondary || s.turn == 0 {
        return None;
    }
    let (Some(base), Some(counter)) = (s.stage.as_ref(), o.stage.as_ref()) else {
        return None;
    };
    let tracked = match counter.compare(base, same_stage(q)) {
        StageChange::Same => s.wave,
        StageChange::Changed => s.wave.saturating_add(1),
        StageChange::Unclear => return None,
    };
    (tracked != wave).then_some(Stop(SECONDARY_DIGITS))
}

/// The counter to follow from this frame on, keeping the region of the
/// previous stage so that one place on the screen is compared all battle.
pub(super) fn baseline(o: &Observation, previous: Option<&StageCounter>) -> Option<StageCounter> {
    let counter = o.stage.as_ref()?;
    Some(previous.map_or_else(|| counter.clone(), |old| counter.with_focus_of(old)))
}
