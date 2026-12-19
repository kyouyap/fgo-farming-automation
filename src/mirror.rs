//! Local-only MCP transport. A screenshot and an action must share the same mapping.
use crate::{
    Intent,
    mash::*,
    session::monitor_pause::{Gate, Reason, State},
    vision::{Frame, Observation, Row},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Geometry {
    pub window: u32,
    pub origin: [i32; 2],
    pub points_size: [u32; 2],
    pub pixels: [u32; 2],
    pub rect: [u32; 4],
}
fn pair(s: &str) -> Result<[u32; 2]> {
    let (w, h) = s.split_once('x').context("dimensions")?;
    let (w, h) = (w.parse()?, h.parse()?);
    ensure!(w > h && h > 0, "横向きで接続してください");
    Ok([w, h])
}

fn mirror_geometry_diagnostic(status: &str, window: u32, cause: &str) -> String {
    let health = status
        .lines()
        .next()
        .filter(|line| !line.is_empty())
        .unwrap_or("(no status)");
    let (code, summary, next) = if health.starts_with("No window") {
        (
            "MIRROR_WINDOW",
            "ミラーリング補助がウィンドウを認識できません",
            "ミラーリングを前面に表示。映っている場合は現在の周回モニターのアクセシビリティ許可を確認し、モニターだけを開き直してください。",
        )
    } else if health.starts_with("Window minimized") || health.contains("app is hidden") {
        (
            "MIRROR_HIDDEN",
            "ミラーリングが隠れています",
            "Dockからミラーリングを表示して、横向きのFGO画面が見える状態で再試行してください。",
        )
    } else if health.starts_with("Connected") && health.contains(", portrait)") {
        (
            "MIRROR_ORIENTATION",
            "縦向きの画面を検出しました",
            "ミラーリングに横向きのFGO画面を表示して再試行してください。",
        )
    } else if health.starts_with("Disconnected") || health.starts_with("Not running") {
        (
            "MIRROR_CONNECTION",
            "ミラーリングの接続を確認できません",
            "iPhoneをロックし、MacのiPhoneミラーリングで再接続してください。",
        )
    } else if health.starts_with("Paused") {
        (
            "MIRROR_PAUSED",
            "ミラーリングが一時停止しています",
            "Macのミラーリング画面に出ている案内を確認し、再接続してください。",
        )
    } else {
        (
            "MIRROR_GEOMETRY",
            "ミラーリングの表示位置または大きさを確認できません",
            "横向きのFGO画面を前面に表示。続く場合はログの状態と表示サイズを添えてください。",
        )
    };
    format!(
        "[{code}] 画面確認で停止: {summary}。次: {next} (window={window}; helper={health}; cause={cause})"
    )
}

fn transient_calibration_error(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        let message = cause.to_string();
        matches!(
            message.as_str(),
            "寸法変更" | "ミラーリング未接続・非表示・縦向き" | "ミラーリング未接続（接続断）"
        ) || message.contains("mirroring calibration")
    })
}

// A cost approval is valid only for the pause revision on which it was shown.
// Keeping this check separate makes the pre-dispatch boundary testable without
// a live mirroring transport.
pub(crate) fn require_approval_epoch(approved: Option<u64>, epoch: u64) -> Result<()> {
    ensure!(
        approved.is_none_or(|approved| approved == epoch),
        "一時停止後に承認を取り直してください"
    );
    Ok(())
}

const CALIBRATION_RETRIES: [u64; 7] = [200, 400, 800, 1_600, 2_600, 3_600, 4_800];

impl Geometry {
    fn window(status: &str, window: u32) -> Result<([u32; 2], [i32; 2])> {
        ensure!(
            window > 0 && !status.contains("Paused by the owner"),
            "ミラーリングが一時停止中です"
        );
        if status.starts_with("Disconnected") {
            bail!("ミラーリング未接続（接続断）");
        }
        if status.starts_with("Paused") && status.contains("iPhoneが使用され") {
            bail!("iPhone本体の使用によりミラーリングが終了しました");
        }
        ensure!(
            !status.starts_with("Paused"),
            "ミラーリングが一時停止中です"
        );
        let line = status
            .lines()
            .next()
            .unwrap_or_default()
            .strip_prefix("Connected — mirroring active (window: ")
            .and_then(|x| x.strip_suffix("), landscape)"))
            .context("ミラーリング未接続・非表示・縦向き")?;
        let (size, pos) = line.split_once(" pt, pos=(").context("position missing")?;
        let (a, b) = pos.split_once(',').context("position")?;
        Ok((pair(size)?, [a.parse()?, b.parse()?]))
    }
    pub fn parse(status: &str, summary: &str, window: u32) -> Result<Self> {
        let (points_size, origin) = Self::window(status, window)?;
        let size = format!("{}x{}", points_size[0], points_size[1]);
        let (px, rest) = summary
            .strip_prefix("Screenshot: ")
            .and_then(|s| s.split_once(" px showing the whole "))
            .context("unexpected screenshot")?;
        ensure!(rest.starts_with(&format!("{size} pt window ")), "寸法変更");
        let pixels = pair(px)?;
        Ok(Self {
            window,
            origin,
            points_size,
            pixels,
            rect: [0, 0, pixels[0], pixels[1]],
        })
    }
    pub(crate) fn mirror_scale_matches(&self, w: u64, h: u64) -> bool {
        if !crate::config::mirror_aspect(w, h) {
            return false;
        }
        if (w * 440).abs_diff(h * 868) <= 868 {
            return true;
        }
        // Only the exact backing scale proves that the extra tolerance
        // reflects a rounded point dimension in an actionable live frame.
        self.points_size
            .into_iter()
            .zip(self.pixels)
            .all(|(points, pixels)| points > 0 && points.checked_mul(2) == Some(pixels))
    }

    pub(crate) fn calibrated_viewport(&self, canvas: Option<[u32; 4]>) -> bool {
        let [pw, ph] = self.pixels;
        let [left, top, w, h] = canvas.unwrap_or([0, 0, pw, ph]).map(u64::from);
        let [x, y, rw, rh] = self.rect.map(u64::from);
        if left + w > pw.into() || top + h > ph.into() || x < left || y < top {
            return false;
        }
        let (x, y) = (x - left, y - top);
        (330..=1320).contains(&h)
            && self.mirror_scale_matches(w, h)
            && (x * 868).abs_diff(w * 98) <= 434
            && (y * 440).abs_diff(h * 39) <= 220
            && (rw * 868).abs_diff(w * 697) <= 434
            && (rh * 440).abs_diff(h * 392) <= 220
    }
    // Mirroir uses one backing scale even when the screenshot includes
    // extra rows below the actual window.
    pub(crate) fn window_point(&self, pixels: [f64; 2]) -> Result<[f64; 2]> {
        ensure!(self.pixels[0] > 0, "invalid game area");
        let scale = f64::from(self.points_size[0]) / f64::from(self.pixels[0]);
        let result = pixels.map(|pixel| pixel * scale);
        for i in 0..2 {
            ensure!(
                (0.0..f64::from(self.pixels[i])).contains(&pixels[i])
                    && (0.0..f64::from(self.points_size[i])).contains(&result[i]),
                "outside window"
            );
        }
        Ok(result)
    }

    pub fn points(&self, xy: [f64; 2]) -> Result<[u32; 2]> {
        let mut pixels = [0.; 2];
        for i in 0..2 {
            let offset = self.rect[i];
            let length = self.rect[i + 2];
            ensure!(
                (0.0..1.0).contains(&xy[i])
                    && length > 0
                    && offset
                        .checked_add(length)
                        .is_some_and(|n| n <= self.pixels[i]),
                "invalid game area"
            );
            pixels[i] = f64::from(offset) + xy[i] * f64::from(length);
        }
        let out = self.window_point(pixels)?.map(|v| v.round() as u32);
        ensure!(
            out[0] < self.points_size[0] && out[1] < self.points_size[1],
            "outside window"
        );
        Ok(out)
    }
}
// Only raised before delivery. A transport error is never safe to replay.
#[derive(Debug)]
pub(crate) struct BondTransition;
impl std::fmt::Display for BondTransition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("絆画面の切り替わりを再確認")
    }
}
pub(crate) fn bond_transition(old: &Observation, new: &Observation) -> bool {
    matches!(old.screen.as_str(), "win" | "bond_up")
        && matches!(
            new.screen.as_str(),
            "unknown" | "loading" | "win" | "bond_up" | "exp"
        )
        && (old.screen != new.screen || old.bond_prompt != new.bond_prompt)
        && old.geometry.window != 0
        && old.geometry == new.geometry
        && old.capture_origins == new.capture_origins
        && new.id > old.id
}
#[derive(Debug)]
pub(crate) struct ExpTransition;
impl std::fmt::Display for ExpTransition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("経験値画面のタッチ案内を再確認")
    }
}
pub(crate) fn exp_transition(old: &Observation, new: &Observation) -> bool {
    old.screen == "exp"
        && old.exp_prompt
        && new.screen == "exp"
        && !new.exp_prompt
        && new.id > old.id
        && crate::vision::CaptureView::capture(old).is_some_and(|view| view.continues(new))
}
// The final guard discovered another first-row header before reserving or
// sending anything. This carries the old view for a *new* support decision,
// not permission to use the old tap or the new unverified frame.
#[derive(Debug)]
pub(crate) struct SupportHeadChanged {
    source: Box<Observation>,
    rejected_id: u64,
}
impl std::fmt::Display for SupportHeadChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("サポート先頭見出しが不一致（未送信）")
    }
}
impl std::error::Error for SupportHeadChanged {}
impl SupportHeadChanged {
    pub(crate) fn permits_fresh_read(&self, live: &Observation) -> bool {
        live.id > self.rejected_id && same_first_support_view(&self.source, live)
    }
}

fn same_first_support_view(old: &Observation, live: &Observation) -> bool {
    if old.screen != "support"
        || live.screen != "support"
        || live.id <= old.id
        || old.support_empty
        || live.support_empty
        || !old.geometry.calibrated_viewport(old.mirror_canvas)
        || !crate::support::at_top(old.scroll_position, true)
        || !crate::vision::CaptureView::capture(old).is_some_and(|view| view.continues(live))
    {
        return false;
    }
    let mut projected = old.clone();
    projected.id = live.id;
    projected.rows.clone_from(&live.rows);
    projected.end = live.end;
    projected.last_level = live.last_level;
    projected.refresh_ready = live.refresh_ready;
    projected == *live
}

const MAX_REREADS: usize = 4;
pub struct CheckedIntent {
    method: &'static str,
    args: Value,
    snapshot: Box<Observation>,
    optional_report: bool,
    intent: Option<Intent>,
}
impl CheckedIntent {
    fn matching_pick_for(&self, live: &Observation) -> Option<usize> {
        match self.intent {
            Some(Intent::Pick(index)) => matching_pick(&self.snapshot, live, index),
            Some(Intent::PickFirst(index)) => matching_pick_first(&self.snapshot, live, index),
            _ => None,
        }
    }
    fn pick_thumb_flicker(&self, live: &Observation) -> bool {
        if !matches!(self.intent, Some(Intent::Pick(_) | Intent::PickFirst(_))) {
            return false;
        }
        if !matches!((self.snapshot.scroll_position, live.scroll_position),
            (Some(a), Some(b)) if a.abs_diff(b) == 1)
        {
            return false;
        }
        let mut probe = live.clone();
        probe.scroll_position = self.snapshot.scroll_position;
        self.matching_pick_for(&probe).is_some()
    }
    // The approved row is still there, but this frame could not read some of its
    // values. Only another read can tell; never send on the partial one.
    fn pick_unread(&self, live: &Observation) -> bool {
        let Some(Intent::Pick(index) | Intent::PickFirst(index)) = self.intent else {
            return false;
        };
        let Some(row) = self.snapshot.rows.get(index) else {
            return false;
        };
        let mut probe = live.clone();
        let mut lost = false;
        for r in &mut probe.rows {
            if (r.y - row.y).abs() < 0.06 && row_lost_reads(row, r) {
                r.clone_from(row);
                lost = true;
            }
        }
        lost && self.matching_pick_for(&probe).is_some()
    }
    // The top-of-list frame can briefly contain inconsistent OCR values
    // while support rows settle. This never accepts that frame for tapping:
    // the original visual identity and all approved values still have to return.
    fn first_pick_unsettled(&self, live: &Observation) -> bool {
        let Some(Intent::PickFirst(index)) = self.intent else {
            return false;
        };
        let old = &self.snapshot;
        if old.screen != "support"
            || old.capture_origins.is_none()
            || old.geometry.window == 0
            || live.id <= old.id
            || !crate::support::at_top(old.scroll_position, true)
        {
            return false;
        }
        let Some((i, row)) = crate::support::first_row(&old.rows) else {
            return false;
        };
        if i != index || row.fingerprint.as_ref().is_none_or(String::is_empty) {
            return false;
        }
        let mut projected = (**old).clone();
        projected.id = live.id;
        projected.rows.clone_from(&live.rows);
        projected.end = live.end;
        projected.last_level = live.last_level;
        projected.refresh_ready = live.refresh_ready;
        if projected != *live {
            return false;
        }
        let mut nearby = live.rows.iter().filter(|r| (r.y - row.y).abs() < 0.06);
        match nearby.next() {
            None => crate::support::first_row(&live.rows).is_none(),
            Some(found) => {
                nearby.next().is_none()
                    && crate::support::first_row(&live.rows)
                        .is_some_and(|(_, first)| std::ptr::eq(first, found))
                    && same_header(row, found)
                    && !same_row(row, found)
            }
        }
    }

    fn first_pick_mismatch(&self, live: &Observation) -> Option<String> {
        let Some(Intent::PickFirst(index)) = self.intent else {
            return None;
        };
        let old = self.snapshot.rows.get(index)?;
        let Some((_, new)) = crate::support::first_row(&live.rows) else {
            return Some("先頭行なし".into());
        };
        if old.y != new.y {
            return Some("先頭行の位置が変化".into());
        }
        if !same_header(old, new) {
            return Some("先頭見出しが不一致".into());
        }
        let a = serde_json::to_value(old).ok()?;
        let b = serde_json::to_value(new).ok()?;
        let (a, b) = (a.as_object()?, b.as_object()?);
        let fields = a.keys().chain(b.keys())
            .filter(|key| !matches!(key.as_str(), "y" | "fingerprint") && a.get(*key) != b.get(*key))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter().map(String::as_str).collect::<Vec<_>>();
        // Include field labels only, never fingerprints, read values, or names.
        (!fields.is_empty()).then(|| format!("先頭行の項目 [{}]", fields.join(",")))
    }
    fn missing_cutoff_only(&self, live: &Observation) -> bool {
        let old = &self.snapshot;
        if self.intent != Some(Intent::Refresh)
            || old.screen != "support"
            || old.capture_origins.is_none()
            || old.scroll_position.is_none()
            || old.last_level.is_none()
            || !old.end
            || !old.refresh_ready
            || live.last_level.is_some()
            || live.end
            || live.refresh_ready
            || live.id <= old.id
        {
            return false;
        }
        let mut expected = (**old).clone();
        expected.last_level = None;
        expected.end = false;
        expected.refresh_ready = false;
        same_target(&expected, live).is_ok()
    }
    pub fn verify_latest(&self, live: &Observation) -> Result<()> {
        if self.matching_pick_for(live).is_some() {
            return Ok(());
        }
        check_target(&self.snapshot, live, self.intent.as_ref())
    }
    // A glowing mirrored NP portrait may fail recognition for one capture.
    // This probe only permits another read; the actual send still requires
    // the original NP, card picks, layout and window to match a fresh frame.
    fn missing_np_only(&self, live: &Observation) -> bool {
        let Some(Intent::Np(slot)) = self.intent else {
            return false;
        };
        let old = &self.snapshot;
        if old.screen != "cards"
            || old.capture_origins.is_none()
            || !old.nps.contains(&slot)
            || live.nps.contains(&slot)
            || live.nps.iter().any(|n| !old.nps.contains(n))
        {
            return false;
        }
        let mut probe = live.clone();
        probe.nps.push(slot);
        self.verify_latest(&probe).is_ok()
    }

    fn animation(&self) -> bool {
        matches!(
            self.snapshot.screen.as_str(),
            "enemy_clear" | "skill_animation"
        )
    }

    pub(crate) fn verify_for_send(
        &self,
        mut observe: impl FnMut() -> Result<Observation>,
    ) -> Result<Option<Observation>> {
        let mut latest = observe()?;
        for _ in 0..MAX_REREADS {
            if !self.missing_cutoff_only(&latest)
                && !self.pick_thumb_flicker(&latest)
                && !self.pick_unread(&latest)
                && !self.first_pick_unsettled(&latest)
                && !self.missing_np_only(&latest)
            {
                break;
            }
            latest = observe()?;
        }
        if let Err(error) = self.verify_latest(&latest) {
            if let Some(Intent::PickFirst(index)) = self.intent
                && same_first_support_view(&self.snapshot, &latest)
                && let Some(old) = self.snapshot.rows.get(index)
                && let Some((_, new)) = crate::support::first_row(&latest.rows)
                && old.y == new.y
                && old.fingerprint.as_ref().is_some_and(|p| !p.is_empty())
                && new.fingerprint.as_ref().is_some_and(|p| !p.is_empty())
                && !same_header(old, new)
            {
                eprintln!("[SUPPORT_PICK_UNSENT] 先頭見出しが不一致");
                return Err(SupportHeadChanged {
                    source: self.snapshot.clone(),
                    rejected_id: latest.id,
                }.into());
            }
            if let Some(note) = self.first_pick_mismatch(&latest) {
                eprintln!("[SUPPORT_PICK_UNSENT] {note}");
            }
            if bond_transition(&self.snapshot, &latest) {
                return Err(anyhow::Error::msg(BondTransition));
            }
            if self.intent == Some(Intent::Exp) && exp_transition(&self.snapshot, &latest) {
                return Err(anyhow::Error::msg(ExpTransition));
            }
            if self.animation() {
                eprintln!("演出タップ見送り 送信直前に変化 {error}");
                return Ok(None);
            }
            return Err(error);
        }
        Ok(Some(latest))
    }

    pub fn deliver(self, once: impl FnOnce(&str, Value) -> Result<()>) -> Result<()> {
        once(self.method, self.args)
    }

    fn report_mode(mut self, fast: bool) -> Self {
        if fast && self.optional_report {
            self.args["fgo_skip_report"] = json!(true);
        }
        self
    }

    pub(crate) fn description(&self) -> String {
        match &self.intent {
            Some(intent) => format!("{intent:?}"),
            None => self.snapshot.screen.clone(),
        }
    }

    pub fn method(&self) -> &str {
        self.method
    }
    pub fn arguments(&self) -> &Value {
        &self.args
    }
}
pub(crate) fn same_target(before: &Observation, now: &Observation) -> Result<()> {
    check_target(before, now, None)
}

fn check_target(before: &Observation, now: &Observation, action: Option<&Intent>) -> Result<()> {
    ensure!(now.id > before.id, "stale frame");
    let mut prev = before.clone();
    prev.id = now.id;
    prev.pause_epoch = now.pause_epoch;
    prev.window_gap = now.window_gap;
    prev.stage_secondary = now.stage_secondary;
    // A cooldown expiring does not move the scrollbar. Never allow the
    // reverse transition (a refresh starting), or apply this to selection.
    if matches!(action, Some(Intent::Scroll | Intent::ScrollBack(_)))
        && prev.screen == "support"
        && prev.capture_origins.is_some()
        && now.refresh_ready
    {
        prev.refresh_ready = true;
    }
    // The animated track can change the first bright pixel by one.
    // Refresh and ScrollBack use fixed targets independent of this pixel.
    if prev.screen == "support"
        && prev.capture_origins.is_some()
        && (prev.rows.is_empty() || matches!(action, Some(Intent::Refresh | Intent::ScrollBack(_))))
        && matches!((prev.scroll_position, now.scroll_position), (Some(a),Some(b)) if a.abs_diff(b) == 1)
    {
        prev.scroll_position = now.scroll_position;
    }
    // Header noise never makes another row. A value that one frame could not
    // read is tolerated only for list gestures, whose targets do not depend on
    // the row. Picking, and the passive recheck, re-read instead.
    if prev.screen == "support"
        && !matches!(action, Some(Intent::Pick(_) | Intent::PickFirst(_)))
        && prev.rows.len() == now.rows.len()
        && prev
            .rows
            .iter()
            .zip(&now.rows)
            .all(|(a, b)| same_row(a, b) || (action.is_some() && row_reads(a, b).is_some()))
    {
        prev.rows.clone_from(&now.rows);
    }
    // The 1st-card bonus aura pulses across the NP row while choosing command
    // cards. Card taps never target an NP slot, and an NP tap only depends on
    // its own slot staying verified; picks, selected widgets and cards remain exact.
    if prev.screen == "cards" && prev.capture_origins.is_some() {
        match action {
            Some(Intent::Card(_)) => {
                prev.nps.clone_from(&now.nps);
                prev.spam_nps.clone_from(&now.spam_nps);
                prev.np_colors = now.np_colors;
            }
            Some(Intent::Np(slot))
                if (1..=3).contains(slot)
                    && (!prev.nps.contains(slot) || now.nps.contains(slot))
                    && (!prev.spam_nps.contains(slot) || now.spam_nps.contains(slot))
                    && prev.np_colors[usize::from(*slot - 1)]
                        == now.np_colors[usize::from(*slot - 1)] =>
            {
                prev.nps.clone_from(&now.nps);
                prev.spam_nps.clone_from(&now.spam_nps);
                prev.np_colors = now.np_colors;
            }
            _ => {}
        }
    }
    ensure!(
        prev == *now && now.geometry.window != 0,
        "直前の画面・候補・寸法が変わりました [{}] ({}/{:?}/{:?}/{} → {}/{:?}/{:?}/{})",
        changed_fields(&prev, now).join(","),
        prev.screen,
        prev.scroll_position,
        prev.last_level,
        prev.end,
        now.screen,
        now.scroll_position,
        now.last_level,
        now.end
    );
    Ok(())
}

fn changed_fields(before: &Observation, now: &Observation) -> Vec<&'static str> {
    let mut changed = Vec::new();
    macro_rules! changed_if {
        ($($field:ident),*) => {$(if before.$field != now.$field {
            changed.push(stringify!($field));
        })*};
    }
    changed_if!(
        bond_prompt,
        exp_prompt,
        flow_button,
        capture_origins,
        mirror_canvas,
        geometry,
        screen,
        screen_overlap,
        rows,
        wave,
        turn,
        stage,
        ready,
        spent,
        spell,
        spam_ready,
        spam_spent,
        master_open,
        master_ready,
        master_spent,
        order_change,
        skill_choice,
        skill_target,
        detail_slot,
        detail_button,
        detail_pixels,
        detail_np_turns,
        details_ready,
        forms,
        enemies,
        priority_enemies,
        enemy_target,
        front_actors,
        nps,
        spam_nps,
        np_colors,
        picks,
        selected_widgets,
        card_back,
        cards,
        disabled_cards,
        card_affinities,
        card_owners,
        card_owner_roster_verified,
        party_ok,
        party_selection,
        caster_tab,
        class_tab,
        all_tab,
        first_portrait,
        support_empty,
        end,
        scroll_position,
        last_level,
        refresh_ready,
        ap,
        ap_cap,
        repeat_ap,
        refill_close_at,
        stock,
        items,
        selected,
        quantity,
        quantity_max,
        compact_gold,
        after_ap,
        bronze_required,
        loot,
        loot_page,
        confirm_at
    );
    changed
}
/// How two reads of the same physical row differ in the values they could read.
#[derive(Default)]
struct Reads {
    /// `now` could not read a value that `before` read.
    lost: bool,
    /// `now` read a value that `before` could not.
    gained: bool,
}

fn compare_reads(before: &Value, now: &Value, reads: &mut Reads) -> bool {
    match (before, now) {
        _ if before == now => true,
        (Value::Null, _) => {
            reads.gained = true;
            true
        }
        (_, Value::Null) => {
            reads.lost = true;
            true
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            a.iter().zip(b).all(|(a, b)| compare_reads(a, b, reads))
        }
        _ => false,
    }
}

// The same mirrored header can vary by a few luminance values per pixel.
// A row is the same physical row only when its position and header crop agree.
fn same_header(before: &Row, now: &Row) -> bool {
    let (Some(a), Some(b)) = (&before.fingerprint, &now.fingerprint) else {
        return false;
    };
    before.y == now.y
        && (a == b
            || (!before.header_pixels.is_empty()
                && before.header_pixels.len() == now.header_pixels.len()
                && before
                    .header_pixels
                    .iter()
                    .zip(now.header_pixels.iter())
                    .all(|(a, b)| a.abs_diff(*b) <= 3)))
}

/// Compare two reads of one row. `None` means another row or a read value that
/// changed; otherwise only values that were unread in one of the frames differ.
fn row_reads(before: &Row, now: &Row) -> Option<Reads> {
    if before == now {
        return Some(Reads::default());
    }
    if !same_header(before, now) {
        return None;
    }
    let (Value::Object(a), Value::Object(b)) = (
        serde_json::to_value(before).ok()?,
        serde_json::to_value(now).ok()?,
    ) else {
        return None;
    };
    let mut reads = Reads::default();
    for key in a.keys().chain(b.keys()) {
        if matches!(key.as_str(), "y" | "fingerprint") {
            continue;
        }
        let missing = Value::Null;
        if !compare_reads(
            a.get(key).unwrap_or(&missing),
            b.get(key).unwrap_or(&missing),
            &mut reads,
        ) {
            return None;
        }
    }
    Some(reads)
}

fn same_row(before: &Row, now: &Row) -> bool {
    row_reads(before, now).is_some_and(|reads| !reads.lost && !reads.gained)
}

// `now` is the approved row with some values unreadable in this frame only.
fn row_lost_reads(before: &Row, now: &Row) -> bool {
    row_reads(before, now).is_some_and(|reads| reads.lost && !reads.gained)
}

// Row indices can shift when OCR loses an unrelated row. Require one
// matching, fingerprinted row at exactly the same physical location.
pub(crate) fn matching_pick(
    before: &Observation,
    now: &Observation,
    index: usize,
) -> Option<usize> {
    let row = before.rows.get(index)?;
    if before.screen != "support"
        || before.capture_origins.is_none()
        || before.scroll_position.is_none()
        || before.geometry.window == 0
        || now.id <= before.id
        || row.fingerprint.as_ref()?.is_empty()
    {
        return None;
    }
    let mut matched = None;
    for (i, r) in now.rows.iter().enumerate() {
        if (r.y - row.y).abs() < 0.06 {
            if !same_row(row, r) || matched.is_some() {
                return None;
            }
            matched = Some(i);
        }
    }
    let mut prev = before.clone();
    prev.id = now.id;
    prev.rows = now.rows.clone();
    prev.end = now.end;
    prev.last_level = now.last_level;
    prev.refresh_ready = now.refresh_ready;
    if prev == *now { matched } else { None }
}

pub(crate) fn matching_pick_first(
    before: &Observation,
    now: &Observation,
    index: usize,
) -> Option<usize> {
    let calibrated = before.capture_origins.is_some();
    if !crate::support::at_top(before.scroll_position, calibrated)
        || !crate::support::at_top(now.scroll_position, calibrated)
        || crate::support::first_row(&before.rows).is_none_or(|(first, _)| first != index)
    {
        return None;
    }
    let matched = matching_pick(before, now, index)?;
    crate::support::first_row(&now.rows)
        .is_some_and(|(first, _)| first == matched)
        .then_some(matched)
}

pub fn guard(before: &Observation, now: &Observation, intent: Intent) -> Result<CheckedIntent> {
    match intent {
        Intent::Pick(index) => {
            if let Some(i) = matching_pick(before, now, index) {
                return prepare(now, Intent::Pick(i));
            }
        }
        Intent::PickFirst(index) => {
            if let Some(i) = matching_pick_first(before, now, index) {
                return prepare(now, Intent::PickFirst(i));
            }
        }
        _ => {}
    }
    check_target(before, now, Some(&intent))?;
    prepare(now, intent)
}

// Card selection has no journal mutation. Mirror::send performs the second
// observation immediately before tapping, including the number already picked.
pub(crate) fn prepare_card(now: &Observation, intent: Intent) -> Result<CheckedIntent> {
    ensure!(
        matches!(intent, Intent::Card(_) | Intent::Np(_))
            && now.capture_origins.is_some()
            && now.screen == "cards"
            && now.picks < 3
            && now.geometry.window != 0,
        "カード選択画面が不明"
    );
    prepare(now, intent)
}

fn prepare(now: &Observation, intent: Intent) -> Result<CheckedIntent> {
    use Intent::*;
    ensure!(
        !now.support_empty
            || (now.verified_empty_support()
                && now.geometry.calibrated_viewport(now.mirror_canvas)
                && matches!(intent, Refresh | SupportTab(_))),
        "サポートなしの表示・操作が一致しません"
    );
    let mut g = now.geometry.clone();
    if let Some(layout) = &now.capture_origins {
        g.rect[0] = match intent {
            Skill(..) | SkillChoiceOpen(..) => layout.skills,
            MasterMenu(_) | MasterSkill(_) | OrderChangeSkill | Attack => layout.master,
            OrderChangeSelect(..)
            | OrderChangeConfirm(_)
            | SkillChoicePick(..)
            | SkillChoiceTarget(..) => layout.cards,
            Card(_) | Np(_) | Bond | Exp | Loot | LootScroll | Repeat | RetryRepeat
            | SkipFriend => layout.cards,
            DetailOpen(_) | DetailInfo(_) | DetailClose(_) | Flow(_) | CommandSpell(..) => {
                layout.cards
            }
            _ => g.rect[0],
        };
    }
    let calibrated = now.capture_origins.is_some();
    // Only actions with independent feedback in the next game frame.
    // Selecting support may depart immediately, so never include Pick.
    let optional_report = calibrated
        && matches!(
            intent,
            Skill(..)
                | MasterMenu(_)
                | MasterSkill(_)
                | OrderChangeSkill
                | OrderChangeSelect(..)
                | OrderChangeConfirm(_)
                | EnemyTarget(_)
                | Target(_)
                | Attack
                | Np(_)
                | Card(_)
                | Scroll
                | ScrollBack(_)
                | Bond
                | Loot
        );
    // A battle with unread digits has the same controls. The battle has
    // attributed its stage, and the pre-send check compares raw frames.
    let screen = match now.screen.as_str() {
        crate::battle::stage::UNREAD => "battle",
        screen => screen,
    };
    let pt = match (screen, intent.clone()) {
        (screen, CommandSpell(stage, slot @ 1..=3)) if calibrated && !now.screen_overlap => {
            use crate::command_spell::Stage;
            ensure!(
                match stage {
                    Stage::Open => screen == "battle" && now.master_open == Some(false),
                    Stage::Charge | Stage::Confirm | Stage::Target => screen == "command_spell",
                    Stage::Spent => false,
                },
                "令呪の画面不一致"
            );
            let [x, y] = now
                .spell
                .as_ref()
                .filter(|ev| ev.slot == slot && ev.stage == stage)
                .and_then(|ev| ev.button)
                .context("令呪の対象不明")?;
            let [w, h] = crate::config::FLOW_SIZE;
            ensure!(
                x < w
                    && y < h
                    && (stage != Stage::Target || crate::command_spell::target_point(slot, [x, y])),
                "令呪の位置が不正です"
            );
            Point(x as f64 / w as f64, y as f64 / h as f64)
        }
        ("support", Pick(i)) => Point(0.4, now.rows.get(i).context("support")?.y),
        ("support", PickFirst(i)) => {
            let (first, row) = crate::support::first_row(&now.rows).context("サポートなし")?;
            ensure!(
                i == first && crate::support::at_top(now.scroll_position, calibrated),
                "一覧の先頭を確認できません"
            );
            Point(0.4, row.y)
        }
        ("support", ScrollTop) if calibrated => {
            let y = now.scroll_position.context("一覧位置不明")?;
            ensure!(
                g.calibrated_viewport(now.mirror_canvas)
                    && (crate::support::FIRST_SCROLL_POSITION + 1..=360).contains(&y),
                "一覧の寸法不一致"
            );
            Point(
                0.989,
                f64::from(crate::support::FIRST_SCROLL_POSITION) / 392.,
            )
        }
        ("support", SupportTab(tab))
            if now.tab_selected(tab) == Some(false)
                && (now.support_empty || now.first_portrait.len() == 144) =>
        {
            let [x, y] = tab.center();
            Point(x as f64 / 1920., y as f64 / 1080.)
        }
        ("support", CasterTab) if now.caster_tab == Some(false) => SUPPORT_TAB_CASTER,
        ("support", intent @ (Scroll | ScrollBack(_))) if calibrated => {
            let y = now.scroll_position.context("一覧位置不明")?;
            ensure!(
                g.calibrated_viewport(now.mirror_canvas) && (91..=360).contains(&y),
                "一覧の寸法不一致"
            );
            let target = if let ScrollBack(previous) = intent {
                // The thumb length varies with the list. Aim inside the
                // original overlap window, independent of the overshoot.
                ensure!(
                    (91..=360).contains(&previous) && y > previous + 12,
                    "一覧の補正範囲外"
                );
                // The tap-to-thumb-top offset grows linearly down the track as the
                // thumb shifts from the top cap. Keep previous=96 exact (106) and
                // compensate further down so ScrollBack still makes forward progress.
                (previous + 10 + previous.saturating_sub(96) / 10).min(384)
            } else {
                ensure!(!now.end, "一覧末尾");
                (y + 40).min(384)
            };
            Point(0.989, target as f64 / 392.)
        }
        ("support", Scroll) => {
            let [x, y] = g.points([0.48, 0.81])?;
            let [tx, ty] = g.points([0.48, 0.39])?;
            return Ok(CheckedIntent {
                method: "swipe",
                optional_report: false,
                intent: Some(intent),
                snapshot: Box::new(now.clone()),
                args: json!({"from_x":x,"from_y":y,"to_x":tx,"to_y":ty,"duration_ms":470,"expect_change":true}),
            });
        }
        ("support", Refresh) if now.refresh_ready && calibrated => Point(0.683, 0.177),
        ("support", Refresh) if now.refresh_ready => SUPPORT_REFRESH_BUTTON,
        ("refresh_confirm", RefreshConfirm) => SUPPORT_REFRESH_CONFIRM_BUTTON,
        ("party", SelectParty(slot))
            if g.calibrated_viewport(now.mirror_canvas)
                && now
                    .verified_party_selection(slot)
                    .is_some_and(|selection| selection.current != slot) =>
        {
            let [x, y] = crate::native_vision::party_selection::point(slot)
                .context("編成枠番号が不正です")?;
            Point(x, y)
        }
        ("party", Start)
            if now.party_selection.is_some_and(|selection| {
                now.verified_party_selection(selection.target)
                    .is_none_or(|verified| verified.current != verified.target)
            }) =>
        {
            bail!("指定した編成枠を確認できません")
        }
        ("party", Start) if now.party_ok && calibrated => Point(0.95, 0.894),
        ("party", Start) if now.party_ok => Point(0.91, 0.93),
        ("battle", MasterMenu(open)) if now.master_open == Some(!open) => EQUIPMENT_BUTTON,
        ("battle", MasterSkill(k)) if now.can_cast_master(k) => {
            equipment_skill_position(Some(&format!("skill_{k}"))).context("master skill")?
        }
        ("battle", OrderChangeSkill) if now.can_cast_master(3) => EQUIPMENT_SKILLS[2],
        ("order_change", OrderChangeSelect(change, row))
            if now
                .order_change
                .is_some_and(|s| s.before_select(change, row)) =>
        {
            ORDER_CHANGE_SLOTS[usize::from(row.slot(change) - 1)]
        }
        ("order_change", OrderChangeConfirm(change))
            if now.order_change.is_some_and(|s| s.matches(change)) =>
        {
            ORDER_CHANGE_CONFIRM
        }
        ("battle", EnemyTarget(n))
            if now.master_open == Some(false)
                && now.visible_enemy(n)
                && now.enemy_target != Some(n) =>
        {
            enemy_target_position(Some(&format!("enemy_{n}"))).context("enemy target")?
        }
        ("battle", SkillChoiceOpen(s @ 1..=3, k @ 1..=3))
            if !now.screen_overlap
                && calibrated
                && now.geometry.calibrated_viewport(now.mirror_canvas)
                && now.master_open == Some(false)
                && now.ready.contains(&((s - 1) * 3 + k))
                && !now.spent.contains(&((s - 1) * 3 + k)) =>
        {
            let point = skill_position(Some(&format!("servant_{s}")), Some(&format!("skill_{k}")))
                .context("skill choice")?;
            Point(point.0, 0.776)
        }
        ("skill_choice", SkillChoicePick(id, index))
            if !now.screen_overlap
                && now.skill_target.is_none()
                && calibrated
                && now.geometry.calibrated_viewport(now.mirror_canvas) =>
        {
            let [x, y] = now
                .skill_choice
                .as_ref()
                .and_then(|proof| proof.button(&id, index))
                .context("選択式スキルのボタン不明")?;
            let [width, height] = crate::config::FLOW_SIZE;
            Point(x as f64 / width as f64, y as f64 / height as f64)
        }
        ("skill_choice" | "target", SkillChoiceTarget(id, slot))
            if !now.screen_overlap
                && now.skill_choice.is_none()
                && calibrated
                && now.geometry.calibrated_viewport(now.mirror_canvas) =>
        {
            let [x, y] = now
                .skill_target
                .as_ref()
                .and_then(|proof| proof.button(&id, slot))
                .context("選択式スキルの対象枠が不明です")?;
            let [width, height] = crate::config::FLOW_SIZE;
            Point(x as f64 / width as f64, y as f64 / height as f64)
        }
        ("battle", Skill(s, k)) if now.master_open != Some(true) => {
            let point = skill_position(Some(&format!("servant_{s}")), Some(&format!("skill_{k}")))
                .context("skill")?;
            if calibrated {
                Point(point.0, 0.776)
            } else {
                point
            }
        }
        ("target", Target(s)) => {
            skill_target_position(Some(&format!("servant_{s}"))).context("target")?
        }
        ("cards", CardBack)
            if calibrated
                && now.picks == 0
                && now.geometry.calibrated_viewport(now.mirror_canvas) =>
        {
            let [x, y] = now.card_back.context("戻るボタン不明")?;
            ensure!(
                (704..816).contains(&x) && (372..420).contains(&y),
                "戻るボタンの範囲外"
            );
            Point((x - 98) as f64 / 697., (y - 39) as f64 / 392.)
        }
        ("battle", DetailOpen(n))
        | ("detail_tab", DetailInfo(n))
        | ("detail_info", DetailClose(n))
            if calibrated
                && (1..=3).contains(&n)
                && now.detail_slot == Some(n)
                && (now.screen != "battle" || now.master_open == Some(false))
                && (now.screen != "detail_info" || now.detail_pixels.len() == 23 * 25) =>
        {
            let [x, y] = now.detail_button.context("詳細ボタン不明")?;
            ensure!(x < 697 && y < 392, "詳細ボタンの範囲外");
            Point(x as f64 / 697., y as f64 / 392.)
        }
        ("battle", Attack) if now.master_open != Some(true) => ATTACK_BUTTON,
        ("cards", Card(n @ 1..=5))
            if now.card_selection_complete()
                && !now.disabled_cards[usize::from(n - 1)]
                && now.selected_widgets.is_none_or(|selected| {
                    !selected.contains(&Some(crate::vision::CardWidget::Face(n)))
                }) =>
        {
            COMMAND_CARDS[usize::from(n - 1)]
        }
        ("cards", Np(n @ 1..=3))
            if now.card_selection_complete()
                && (now.nps.contains(&n) || now.spam_nps.contains(&n))
                && now.selected_widgets.is_none_or(|selected| {
                    !selected.contains(&Some(crate::vision::CardWidget::Np(n)))
                }) =>
        {
            NOBLE_PHANTASMS[n as usize - 1]
        }
        ("win" | "bond_up", Bond) => BATTLE_RESULT_BOND_NEXT,
        // JP mirrored EXP results show a touch prompt in the lower center.
        // The upstream lower-left arrow lies over the HUD on this layout.
        ("exp", Exp) if calibrated && now.geometry.calibrated_viewport(now.mirror_canvas) => {
            ensure!(now.exp_prompt, "経験値のタッチ案内が未確認です");
            Point(0.50, 0.90)
        }
        ("exp" | "master_up" | "exp_up", Exp) => BATTLE_RESULT_EXP_NEXT,
        ("loot", LootScroll)
            if calibrated && now.geometry.calibrated_viewport(now.mirror_canvas) =>
        {
            let [from, to] = now
                .loot_page
                .as_ref()
                .and_then(|p| p.drag)
                .context("戦利品の移動先なし")?;
            ensure!(from >= 130 && from < to && to < 730, "戦利品の移動範囲外");
            let point = |y: usize| g.points([1730. / 1920., y as f64 / 1080.]);
            let [x, y] = point(from)?;
            let [tx, ty] = point(to)?;
            ensure!(ty > y, "戦利品の移動量が不足しています");
            return Ok(CheckedIntent {
                method: "swipe",
                optional_report: false,
                intent: Some(intent),
                snapshot: Box::new(now.clone()),
                args: json!({"from_x":x,"from_y":y,"to_x":tx,"to_y":ty,"duration_ms":470,"expect_change":true}),
            });
        }
        ("loot", Loot) => BATTLE_RESULT_LOOT_NEXT,
        ("friend_request", SkipFriend) => BATTLE_RESULT_FRIEND_SKIP,
        (screen, Flow(flow))
            if !matches!(
                flow,
                crate::config::FlowScreen::WithdrawEnd
                    | crate::config::FlowScreen::FirstClearReward
                    | crate::config::FlowScreen::InventoryFull
                    | crate::config::FlowScreen::OutOfPods
                    | crate::config::FlowScreen::PodConfirm
            ) && screen == flow.label()
                && (!calibrated || now.geometry.calibrated_viewport(now.mirror_canvas)) =>
        {
            let [x, y] = now.flow_button.context("中断画面のボタン不明")?;
            Point(x, y)
        }
        ("repeat", Repeat) => BATTLE_RESULT_CONTINUE_REPEAT,
        ("repeat", RetryRepeat)
            if calibrated
                && now.geometry.calibrated_viewport(now.mirror_canvas)
                && now.repeat_ap.is_some_and(|ap| ap.valid()) =>
        {
            BATTLE_RESULT_CONTINUE_REPEAT
        }
        ("refill_top" | "refill", CloseRefill)
            if calibrated && g.calibrated_viewport(now.mirror_canvas) =>
        {
            let [x, y] = now.refill_close_at.context("AP回復の閉じるボタン不明")?;
            ensure!(
                (0.43..=0.53).contains(&x) && (0.83..=0.89).contains(&y),
                "AP回復の閉じるボタン位置が不一致"
            );
            Point(x, y)
        }
        ("refill_top", RefillBottom) if calibrated && g.calibrated_viewport(now.mirror_canvas) => {
            Point(541. / 697., 278. / 392.)
        }
        ("refill", RefillTop) if calibrated && g.calibrated_viewport(now.mirror_canvas) => {
            Point(541. / 697., 70. / 392.)
        }
        ("refill_top", Apple(kind))
            if calibrated && kind.upper() && g.calibrated_viewport(now.mirror_canvas) =>
        {
            let [x, y] = *now.items.get(&kind).context("回復上段の対象不明")?;
            let band = if kind == crate::config::Fruit::Quartz {
                0.23..=0.26
            } else {
                0.43..=0.47
            };
            ensure!(
                (0.26..=0.29).contains(&x) && band.contains(&y),
                "上段の回復対象の位置不一致"
            );
            Point(x, y)
        }
        ("refill", Apple(kind))
            if kind != crate::config::Fruit::Quartz && (!calibrated || !kind.upper()) =>
        {
            let [x, y] = *now.items.get(&kind).context("回復対象不明")?;
            Point(x, y)
        }
        ("confirm", IncreaseFruit(target))
            if calibrated && g.calibrated_viewport(now.mirror_canvas) =>
        {
            let above_current = now.ap.and_then(|ap| ap.checked_add(1)).context("AP不明")?;
            let (n, _, max) =
                crate::recovery::confirm_amounts(now, above_current).context("りんごの数量不明")?;
            ensure!(n < target && target <= max, "りんごの調整範囲外");
            // Slider end for a full refill, +1 for a limited remaining budget.
            let x = if target == max && n + 1 < target {
                448.
            } else {
                482.
            };
            Point(x / 697., 164. / 392.)
        }
        ("confirm", Confirm(kind))
            if now.selected == Some(kind)
                && (kind != crate::config::Fruit::Quartz
                    || (calibrated && now.quantity == Some(1)))
                && if calibrated {
                    now.ap
                        .and_then(|ap| ap.checked_add(1))
                        .and_then(|cost| crate::recovery::confirm_amounts(now, cost))
                        .is_some()
                } else {
                    now.quantity == Some(1)
                } =>
        {
            let [x, y] = now.confirm_at.context("確認ボタン不明")?;
            Point(x, y)
        }
        _ => bail!("操作と画面が一致しません"),
    };
    let [x, y] = g.points([pt.0, pt.1])?;
    Ok(CheckedIntent {
        method: "tap",
        optional_report,
        intent: Some(intent),
        snapshot: Box::new(now.clone()),
        args: json!({"x":x,"y":y}),
    })
}

/// Approve one acceleration touch after a previously verified tactical skill.
/// This is deliberately separate from `guard`: the animation must replace the
/// battle HUD between the two frames, while every gameplay action requires an
/// identical latest frame.
pub fn guard_animation_skip(before: &Observation, now: &Observation) -> Result<CheckedIntent> {
    let expected = match before.screen.as_str() {
        "battle"
            if before.wave.is_some()
                && before.turn.is_some()
                && before.wave == now.wave
                && before.turn == now.turn =>
        {
            "skill_animation"
        }
        "cards" if before.picks == 2 => "enemy_clear",
        _ => bail!("演出前の操作を確認できません"),
    };
    ensure!(now.id > before.id, "stale frame");
    ensure!(
        now.screen == expected
            && crate::vision::CaptureView::capture(before).is_some_and(|view| view.continues(now)),
        "戦闘演出を確認できません"
    );
    let [x, y] = now.geometry.points([0.20, 0.56])?;
    Ok(CheckedIntent {
        method: "tap",
        args: json!({"x":x,"y":y}),
        snapshot: Box::new(now.clone()),
        optional_report: true,
        intent: None,
    })
}

// Exit 75 is reserved for the Dock overlay detected by scripts/window.swift.
// Never retry a transport failure or a dispatched input.
fn wait_for_window<T>(
    mut sample: impl FnMut() -> Result<Option<T>>,
    mut pause: impl FnMut() -> Result<()>,
) -> Result<(T, bool)> {
    let mut settling = false;
    for n in 0..=120 {
        let reading = sample()?;
        // MCP status is sampled before the Dock probe. The first clear
        // probe can still carry thumbnail coordinates from the exit animation.
        if reading.is_some() && n > 0 && !settling {
            settling = true;
        } else if let Some(value) = reading {
            if n > 0 {
                eprintln!("Mission Control終了 画面を再確認");
            }
            return Ok((value, n > 0));
        } else {
            settling = false;
        }
        ensure!(n < 120, "Mission Controlの終了待ちがタイムアウトしました");
        if n % 10 == 0 {
            eprintln!("Mission Control待機中 入力を保留");
        }
        pause()?;
    }
    unreachable!()
}

// The final stop names what the window probe saw, as far as it can tell.
// Every reason keeps the phrase the monitor classifies.
pub(crate) const WINDOW_HIDDEN: &str = "[MIRROR_WINDOW_HIDDEN] ミラーリングウインドウを特定できません（ミラーリングが起動していないか非表示です）。入力していません。次: iPhoneミラーリングを1つだけ前面に表示し、FGOの画面を確認してから再開してください。";
pub(crate) const WINDOW_MISSING: &str = "[MIRROR_WINDOW_HIDDEN] ミラーリングウインドウを特定できません（電話の画面の窓が見つかりません）。入力していません。次: iPhoneミラーリングを1つだけ前面に表示し、FGOの画面を確認してから再開してください。";
pub(crate) const WINDOW_AMBIGUOUS: &str = "[MIRROR_WINDOW_AMBIGUOUS] ミラーリングウインドウを特定できません（候補の窓が複数あります）。入力していません。次: 余分なミラーリングの窓を閉じて1つだけ表示し、FGOの画面を確認してから再開してください。";
pub(crate) const WINDOW_UNIDENTIFIED: &str = "[MIRROR_WINDOW_UNIDENTIFIED] ミラーリングウインドウを特定できません（理由を区別できません）。入力していません。次: scripts/prepare.sh で window-id を作り直し、ミラーリングを1つだけ前面に表示してから再開してください。";

// A watchdog can re-read the CG identity probe, not reuse its previous
// answer. The independent MCP geometry only limits when re-reading is safe;
// it does not itself identify the CG window or approve any input.
#[derive(Clone, Copy)]
struct WindowWitness {
    id: u32,
    points: [u32; 2],
    origin: [i32; 2],
}
impl WindowWitness {
    fn matches_status(self, status: &str) -> bool {
        Geometry::window(status, self.id).is_ok_and(|geometry| geometry == (self.points, self.origin))
    }
}
enum WindowProbe {
    Found(u32),
    /// Not found. The reason is the stop message if it stays missing.
    Missing(&'static str),
    Dock,
}
const WINDOW_ID_RECHECKS: usize = 3;

fn recheck_window_identity(
    previous: Option<WindowWitness>,
    mut read: impl FnMut() -> Result<(String, WindowProbe)>,
    mut pause: impl FnMut() -> Result<()>,
) -> Result<(Option<(String, u32)>, bool)> {
    for attempt in 0..=WINDOW_ID_RECHECKS {
        let (status, probe) = read()?;
        if attempt > 0 {
            let known = previous.expect("first attempt required a window witness");
            ensure!(
                known.matches_status(&status)
                    && match probe {
                        WindowProbe::Found(id) => id == known.id,
                        WindowProbe::Missing(_) => true,
                        WindowProbe::Dock => false,
                    },
                "再確認中にミラーリングウインドウが変更されました"
            );
        }
        match probe {
            WindowProbe::Dock => return Ok((None, false)),
            WindowProbe::Found(id) => return Ok((Some((status, id)), attempt > 0)),
            WindowProbe::Missing(why) => {
                ensure!(
                    attempt < WINDOW_ID_RECHECKS && previous.is_some_and(|w| w.matches_status(&status)),
                    "{why}"
                );
                pause()?;
            }
        }
    }
    unreachable!()
}

pub struct Mirror {
    pub(crate) cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) pause: Option<Gate>,
    permitted: Vec<String>,
    child: Child,
    rx: Receiver<String>,
    seq: u64,
    last_window: Option<WindowWitness>,
    allow_input: bool,
    fast: bool,
    /// Times the window was acquired again. Copied to every observation.
    window_gaps: u64,
}

#[derive(serde::Deserialize)]
struct Named {
    name: String,
}

impl Mirror {
    pub fn open(allow_input: bool) -> Result<Self> {
        for root in [
            std::env::current_dir()?,
            std::path::PathBuf::from(std::env::var_os("HOME").context("HOME")?),
        ] {
            ensure!(
                !root.join(".mirroir-mcp/targets.json").exists(),
                "カスタム接続先は対象外です"
            );
        }
        let optimized = ".local/mirroir-mcp-fast";
        let fast = allow_input
            && std::env::var_os("FGO_STOCK_MIRROR").is_none()
            && std::path::Path::new(optimized).is_file();
        let binary = if fast {
            optimized
        } else {
            ".local/upstream/mirror/.build/release/mirroir-mcp"
        };
        if allow_input {
            eprintln!("座標タップ {}", if fast { "高速版" } else { "標準版" });
        }
        let mut child = Command::new(binary)
            .env("MIRROIR_UPDATE_CHECK", "false")
            .env("MIRROIR_BUNDLE_ID", "com.apple.ScreenContinuity")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let out = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut m = Self {
            cancel: Default::default(),
            pause: None,
            permitted: Vec::new(),
            child,
            rx,
            seq: 0,
            last_window: None,
            allow_input,
            fast,
            window_gaps: 0,
        };
        m.request("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"fgo","version":"0.1.0"}}))?;
        writeln!(
            m.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )?;
        if allow_input {
            m.permitted = serde_json::from_value::<Vec<Named>>(
                m.request("tools/list", json!({}))?["tools"].take(),
            )?
            .into_iter()
            .map(|tool| tool.name)
            .collect();
            m.require_permission("tap")?;
        }
        Ok(m)
    }

    /// The server lists only the inputs its permission file allows. Ask before
    /// reserving anything, because a refused input would leave an open record.
    pub(crate) fn require_permission(&self, name: &str) -> Result<()> {
        ensure!(
            self.permitted.iter().any(|tool| tool == name),
            "入力 {name} が許可されていません。作業フォルダの .mirroir-mcp/permissions.json の allow に \"{name}\" を追加してください"
        );
        Ok(())
    }
    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.write_request(method, &params)?;
        self.read_response(method, &params)
    }

    fn write_request(&mut self, method: &str, params: &Value) -> Result<()> {
        self.seq += 1;
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","id":self.seq,"method":method,"params":params})
        )?;
        Ok(())
    }

    fn read_response(&self, method: &str, params: &Value) -> Result<Value> {
        loop {
            let v: Value = serde_json::from_str(&self.rx.recv_timeout(Duration::from_secs(15))?)?;
            if v.get("method").is_some() && v.get("id").is_none() {
                continue;
            }
            ensure!(
                v["id"] == self.seq && v["result"].is_object() && v["result"]["isError"] != true,
                "MCP {} 失敗。{}",
                params["name"].as_str().unwrap_or(method),
                v["error"]["message"]
                    .as_str()
                    .or_else(|| v["result"]["content"][0]["text"].as_str())
                    .unwrap_or("接続または権限を確認してください")
            );
            return Ok(v["result"].clone());
        }
    }
    fn tool(&mut self, name: &str, args: Value) -> Result<Value> {
        ensure!(
            matches!(name, "screenshot" | "status")
                || (self.allow_input && matches!(name, "tap" | "swipe")),
            "読取専用です"
        );
        let r = self.request("tools/call", json!({"name":name,"arguments":args}))?;
        Ok(r["content"].clone())
    }
    fn status(&mut self) -> Result<((String, u32), bool)> {
        let cancel = self.cancel.clone();
        let last_window = self.last_window;
        let mut id_recovered = false;
        let wait = |millis| {
            ensure!(
                !cancel.load(std::sync::atomic::Ordering::SeqCst),
                "手動停止"
            );
            std::thread::sleep(Duration::from_millis(millis));
            ensure!(
                !cancel.load(std::sync::atomic::Ordering::SeqCst),
                "手動停止"
            );
            Ok(())
        };
        let (sample, dock_waited) = wait_for_window(
            || {
                let (sample, recovered) =
                    recheck_window_identity(last_window, || self.sample_window(), || wait(120))?;
                if recovered {
                    eprintln!("同じミラーリングウインドウを再確認（読み取りのみ）");
                    id_recovered = true;
                }
                Ok(sample)
            },
            || wait(400),
        )?;
        Ok((sample, dock_waited || id_recovered))
    }
    fn sample_window(&mut self) -> Result<(String, WindowProbe)> {
        let status = self.tool("status", json!({}))?;
        let id = Command::new(".local/window-id").output()?;
        // 76-78 only name the reason. They are re-read like any missing window.
        let probe = match id.status.code() {
            Some(75) => WindowProbe::Dock,
            Some(0) => WindowProbe::Found(std::str::from_utf8(&id.stdout)?.trim().parse()?),
            Some(1) => WindowProbe::Missing(WINDOW_UNIDENTIFIED),
            Some(76) => WindowProbe::Missing(WINDOW_HIDDEN),
            Some(77) => WindowProbe::Missing(WINDOW_MISSING),
            Some(78) => WindowProbe::Missing(WINDOW_AMBIGUOUS),
            _ => bail!(WINDOW_UNIDENTIFIED),
        };
        Ok((status[0]["text"].as_str().context("status")?.into(), probe))
    }
    pub fn capture(&mut self) -> Result<Frame> {
        self.capture_for(false)
    }
    pub(crate) fn capture_for(&mut self, mirrored: bool) -> Result<Frame> {
        let ((status, window), _) = self.status()?;
        self.capture_at(status, window, mirrored)
    }
    fn capture_at(&mut self, status: String, window: u32, mirrored: bool) -> Result<Frame> {
        if let Err(error) = Geometry::window(&status, window) {
            // Add the observed state and remedy without weakening the geometry
            // gate or changing the original cause used by bounded retries.
            let hint = mirror_geometry_diagnostic(&status, window, &error.to_string());
            return Err(error.context(hint));
        }
        // Animated scenes rarely settle. Keep the independent frame and
        // window checks, but avoid waiting for static pixels on every read.
        let args = if mirrored {
            json!({"settle_ms": 0})
        } else {
            json!({})
        };
        let content = self.tool("screenshot", args)?;
        let geometry = Geometry::parse(
            &status,
            content[0]["text"].as_str().context("geometry")?,
            window,
        )?;
        ensure!(content[1]["mimeType"] == "image/png", "PNG missing");
        let png = STANDARD.decode(content[1]["data"].as_str().context("no image")?)?;
        self.last_window = Some(WindowWitness {
            id: geometry.window,
            points: geometry.points_size,
            origin: geometry.origin,
        });
        Ok(Frame { id: self.seq, png, geometry })
    }
    pub fn observe_live(
        &mut self,
        vision: &mut crate::vision::Vision,
        catalog: &crate::catalog::Catalog,
    ) -> Result<Observation> {
        self.observe_checked(vision, catalog, true, |_, _, _| Ok(()))
    }

    fn pause_state(&mut self) -> Result<State> {
        self.pause
            .as_mut()
            .map(|gate| gate.sample(&self.cancel))
            .transpose()
            .map(|state| state.unwrap_or_default())
    }

    pub(crate) fn await_active(&mut self, vision: &mut crate::vision::Vision) -> Result<u64> {
        loop {
            let state = self.pause_state()?;
            if state.reason == Reason::Running {
                return Ok(state.epoch);
            }
            vision.observation_gap();
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn observe_checked(
        &mut self,
        vision: &mut crate::vision::Vision,
        catalog: &crate::catalog::Catalog,
        collect_clip: bool,
        mut check: impl FnMut(&str, u32, bool) -> Result<()>,
    ) -> Result<Observation> {
        // The mirroring service can publish a reduced temporary surface while
        // it returns from an AP dialog. Capture again before any input is
        // prepared. A retry never replays a sent action.
        let mut calibration_retry = 0;
        let mut target_retry = 0;
        loop {
            let epoch = self.await_active(vision)?;
            let expected = State {
                epoch,
                reason: Reason::Running,
            };
            let status = self.status();
            if self.pause_state()? != expected {
                vision.observation_gap();
                continue;
            }
            let ((status, id), waited) = status.inspect_err(|_| vision.observation_gap())?;
            if waited {
                self.window_gaps += 1;
                vision.observation_gap();
            }
            check(&status, id, waited).inspect_err(|_| vision.observation_gap())?;
            let result = match self.capture_at(status, id, catalog.mirrored) {
                Ok(frame) => vision.observe_live(&frame, catalog, collect_clip, epoch),
                Err(error) => {
                    vision.observation_gap();
                    Err(error)
                }
            };
            if self.pause_state()? != expected {
                vision.observation_gap();
                continue;
            }
            let mut o = match result {
                Err(err)
                    if catalog.mirrored
                        && calibration_retry < CALIBRATION_RETRIES.len()
                        && transient_calibration_error(&err) =>
                {
                    let delay = CALIBRATION_RETRIES[calibration_retry];
                    calibration_retry += 1;
                    eprintln!(
                        "ミラーリングを再確認 {calibration_retry}/{} {err}",
                        CALIBRATION_RETRIES.len()
                    );
                    std::thread::sleep(Duration::from_millis(delay));
                    continue;
                }
                other => other?,
            };
            calibration_retry = 0;
            o.window_gap = self.window_gaps;
            // TARGET pulses. Read another entire frame, never merge detections.
            if target_retry == 5
                || !catalog.mirrored
                || !matches!(o.screen.as_str(), "battle" | "battle_unread")
                || o.enemies.is_empty()
                || o.enemy_target.is_some()
            {
                return Ok(o);
            }
            target_retry += 1;
        }
    }
    pub(crate) fn send_panel(
        &mut self,
        tap: crate::actions::operation::PanelTap,
        verify: impl FnOnce(Frame) -> Result<()>,
        arm: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let (geometry, [x, y], to_y) = tap.parts();
        ensure!(to_y.is_none_or(|ty| ty < y), "一覧の移動量が不足しています");
        self.require_permission(if to_y.is_some() { "swipe" } else { "tap" })?;
        let ((status, id), waited) = self.status()?;
        ensure!(
            !waited
                && id == geometry.window
                && Geometry::window(&status, id)? == (geometry.points_size, geometry.origin),
            "送信前にウィンドウが変更されました"
        );
        // Do not place status or settle calls between the last image and tap.
        verify(self.capture_at(status, id, true)?)?;
        arm_unless_stopped(&self.cancel, arm)?;
        if let Some(ty) = to_y {
            self.tool("swipe",json!({"from_x":x,"from_y":y,"to_x":x,"to_y":ty,"duration_ms":470,"expect_change":true}))?;
        } else {
            self.tool("tap", json!({"x":x,"y":y}))?;
        }
        Ok(())
    }
    pub fn send(
        &mut self,
        approved: CheckedIntent,
        vision: &mut crate::vision::Vision,
        catalog: &crate::catalog::Catalog,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<()> {
        self.send_guarded(approved, vision, catalog, cancel, (false, None), || Ok(()))
            .map(|_| ())
    }

    pub(crate) fn send_guarded(
        &mut self,
        approved: CheckedIntent,
        vision: &mut crate::vision::Vision,
        catalog: &crate::catalog::Catalog,
        cancel: &std::sync::atomic::AtomicBool,
        (stop_at_boundary, approved_epoch): (bool, Option<u64>),
        admit: impl FnOnce() -> Result<()>,
    ) -> Result<Option<Observation>> {
        ensure!(self.allow_input, "読取専用です");
        self.require_permission(approved.method())?;
        // Re-read before admitting the input. Status alone cannot describe
        // a changed viewport, pixel scale, or app inside the same window.
        let approved = approved.report_mode(self.fast);
        let clear = approved.snapshot.screen == "enemy_clear";
        let animation = approved.animation();
        let mut rechecked = false;
        let mut admit = Some(admit);
        let observation = loop {
            let epoch = self.await_active(vision)?;
            if animation && epoch != approved.snapshot.pause_epoch {
                return Ok(None);
            }
            require_approval_epoch(approved_epoch, epoch)?;
            let mut interrupted = false;
            let Some(live) = approved.verify_for_send(|| {
                ensure!(
                    !cancel.load(std::sync::atomic::Ordering::SeqCst),
                    "手動停止"
                );
                // No MCP status call after the final verified screenshot. The
                // viewport can stay fixed while the foreground dialog changes.
                // Update the recording witness without converting pixels before a tap.
                self.observe_checked(vision, catalog, false, |status, id, waited| {
                    let g = &approved.snapshot.geometry;
                    ensure!(
                        id == g.window
                            && Geometry::window(status, id)? == (g.points_size, g.origin),
                        "window changed"
                    );
                    interrupted |= waited;
                    Ok(())
                })
            })?
            else {
                return Ok(None);
            };
            if interrupted {
                if animation {
                    eprintln!("演出タップ見送り ウインドウ再確認後");
                    return Ok(None);
                }
                // Re-validate after a Dock overlay or identity-probe interruption.
                ensure!(!rechecked, "ウインドウの再確認が続いています");
                rechecked = true;
                continue;
            }
            let expected = State {
                epoch,
                reason: Reason::Running,
            };
            if live.pause_epoch != epoch || self.pause_state()? != expected {
                continue;
            }
            if let Some(admit) = admit.take() {
                arm_unless_stopped(cancel, admit)?;
            }
            if self.pause_state()? != expected {
                continue;
            }
            ensure!(
                !cancel.load(std::sync::atomic::Ordering::SeqCst),
                "手動停止"
            );
            let params = json!({"name": approved.method(), "arguments": approved.arguments()});
            if let Some(gate) = self.pause.take() {
                let sent = gate.dispatch(epoch, stop_at_boundary, || {
                    self.write_request("tools/call", &params)
                });
                self.pause = Some(gate);
                if !sent? {
                    continue;
                }
                self.read_response("tools/call", &params)?;
            } else {
                self.tool(approved.method(), approved.arguments().clone())?;
            }
            break live;
        };
        if clear {
            eprintln!("敵消滅タップ送信済み");
        } else if animation {
            eprintln!("演出タップ送信済み");
        }
        Ok(Some(observation))
    }
}
impl Drop for Mirror {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn arm_unless_stopped(
    cancel: &std::sync::atomic::AtomicBool,
    arm: impl FnOnce() -> Result<()>,
) -> Result<()> {
    use std::sync::atomic::Ordering;
    ensure!(!cancel.load(Ordering::SeqCst), "手動停止");
    arm()?;
    // SQLite FULL can block. Do not emit a tap if Stop arrived during fsync.
    ensure!(
        !cancel.load(Ordering::SeqCst),
        "記録中に手動停止。送信を中止し、予約を保留します"
    );
    Ok(())
}

#[cfg(test)]
mod report_tests {
    use super::*;
    use crate::config::Fruit;
    use crate::vision::Row;

    #[test]
    fn mirror_diagnostic_preserves_observed_state_and_next_step() {
        let inspect = |status| mirror_geometry_diagnostic(status, 17, "shape");
        let missing = inspect("No window — app is running but no mirroring window found");
        assert!(missing.contains("[MIRROR_WINDOW]") && missing.contains("window=17"));
        assert!(missing.contains("アクセシビリティ") && missing.contains("次:"));
        assert!(!missing.contains("権限が未許可です"));
        let minimized = inspect("Window minimized —");
        assert!(minimized.contains("[MIRROR_HIDDEN]") && minimized.contains("Dock"));
        let portrait =
            inspect("Connected — mirroring active (window: 440x868 pt, pos=(0, 0), portrait)");
        assert!(portrait.contains("[MIRROR_ORIENTATION]") && portrait.contains("横向き"));
        assert!(inspect("unrecognized state").contains("[MIRROR_GEOMETRY]"));
    }

    #[test]
    fn stop_while_arming_prevents_dispatch() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let cancel = AtomicBool::new(false);
        assert!(
            arm_unless_stopped(&cancel, || {
                cancel.store(true, Ordering::SeqCst);
                Ok(())
            })
            .is_err()
        );
        assert!(arm_unless_stopped(&cancel, || panic!("stopped before arming")).is_err());
    }
    #[test]
    fn calibrated_crop_maps_back_to_window_points_and_rejects_drift() {
        let canvas = crate::config::MirrorCanvas {
            window: [1024, 512],
            crop: [76, 32, 868, 440],
        };
        assert!(canvas.resolve([1100, 512]).is_err());
        assert!(
            crate::config::MirrorCanvas {
                crop: [u32::MAX, 0, 868, 440],
                ..canvas
            }
            .resolve([1024, 512])
            .is_err()
        );
        let mut obs:Observation=serde_json::from_str(r#"{"id":1,"screen":"support","scroll_position":200,"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
        let base = prepare(&obs, Intent::ScrollTop).unwrap().args;
        for scale in [1, 2] {
            obs.geometry.pixels = [1024 * scale, 512 * scale];
            obs.geometry.points_size = [1024, 512];
            obs.geometry.rect = [174 * scale, 71 * scale, 697 * scale, 392 * scale];
            obs.mirror_canvas = Some(canvas.resolve(obs.geometry.pixels).unwrap());
            let tap = prepare(&obs, Intent::ScrollTop).unwrap();
            assert_eq!(tap.args["x"], base["x"].as_u64().unwrap() + 76);
            assert_eq!(tap.args["y"], base["y"].as_u64().unwrap() + 32);
            obs.geometry.rect[0] += 2;
            assert!(prepare(&obs, Intent::ScrollTop).is_err());
        }
    }

    #[test]
    fn calibrated_retina_preserves_small_point_size_and_rejects_drift() {
        let mut obs: Observation = serde_json::from_str(r#"{"id":1,"screen":"support","scroll_position":200,"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[73,29,522,294],"window":1,"points_size":[650,330],"pixels":[650,330]}}"#).unwrap();
        let base = prepare(&obs, Intent::ScrollTop).unwrap();
        obs.geometry.pixels = [1300, 660];
        obs.geometry.rect = [147, 58, 1044, 588];
        // Integer crops start at 73pt on 1x and 73.5pt on 2x. Both must
        // land within one point of the ideal unrounded scrollbar center.
        let retina = prepare(&obs, Intent::ScrollTop).unwrap();
        let ideal = (98.0 + 697.0 * 0.989) * 650.0 / 868.0;
        for tap in [base, retina] {
            assert!((tap.args["x"].as_f64().unwrap() - ideal).abs() < 1.0);
            assert_eq!(tap.args["y"], 101);
        }
        for invalid in [[1300, 660], [650, 331], [0, 0], [u32::MAX, 330]] {
            obs.geometry.points_size = invalid;
            assert!(prepare(&obs, Intent::ScrollTop).is_err());
        }
        obs.geometry.points_size = [650, 330];
        obs.geometry.pixels = [1299, 660];
        assert!(prepare(&obs, Intent::ScrollTop).is_err());
        obs.geometry.pixels = [1300, 662];
        assert!(prepare(&obs, Intent::ScrollTop).is_err());
    }

    #[test]
    fn dock_overlay_waits_only_before_input() {
        let mut reads = [None, Some(269), None, Some(717), Some(42)].into_iter();
        let mut pauses = 0;
        let result = wait_for_window(
            || Ok(reads.next().unwrap()),
            || {
                pauses += 1;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(result, (42, true));
        assert_eq!(pauses, 4);
        assert_eq!(
            wait_for_window(|| Ok(Some(1)), || panic!()).unwrap(),
            (1, false)
        );
        assert!(wait_for_window::<()>(|| bail!("modal"), || panic!()).is_err());
        assert!(wait_for_window::<()>(|| Ok(None), || bail!("cancel")).is_err());
        assert!(wait_for_window::<()>(|| Ok(None), || Ok(())).is_err());
    }

    #[test]
    fn a_missing_window_names_what_the_probe_saw() {
        // A missing window is re-read like before; only the final stop names
        // the reason of the probe. Every reason keeps the classified phrase.
        let previous = Some(WindowWitness {
            id: 9,
            points: [868, 440],
            origin: [20, 40],
        });
        let status = "Connected — mirroring active (window: 868x440 pt, pos=(20,40), landscape)";
        for why in [
            WINDOW_HIDDEN,
            WINDOW_MISSING,
            WINDOW_AMBIGUOUS,
            WINDOW_UNIDENTIFIED,
        ] {
            assert!(
                why.contains("ミラーリングウインドウを特定できません"),
                "{why}"
            );
            let mut reads = 0;
            let error = recheck_window_identity(
                previous,
                || {
                    reads += 1;
                    Ok((status.to_owned(), WindowProbe::Missing(why)))
                },
                || Ok(()),
            )
            .unwrap_err()
            .to_string();
            assert_eq!((error.as_str(), reads), (why, WINDOW_ID_RECHECKS + 1));
        }
    }

    #[test]
    fn calibration_recovery_is_bounded_and_specific() {
        assert!(transient_calibration_error(
            &Geometry::window("Disconnected", 1).unwrap_err()
        ));
        assert!(!transient_calibration_error(
            &Geometry::window("Paused by the owner", 1).unwrap_err()
        ));
        assert!(transient_calibration_error(&anyhow::anyhow!("寸法変更")));
        assert!(transient_calibration_error(&anyhow::anyhow!(
            "vision: \"missing or mismatched mirroring calibration (536x272px)\""
        )));
        assert!(!transient_calibration_error(&anyhow::anyhow!(
            "MCP tap failed"
        )));
        assert!(!transient_calibration_error(&anyhow::anyhow!(
            "screen unknown"
        )));
        assert_eq!(CALIBRATION_RETRIES.iter().sum::<u64>(), 14_000);
    }

    #[test]
    fn card_tap_requires_the_same_picks_and_visible_nps_at_dispatch() {
        let mut frame: Observation = serde_json::from_str(r#"{"id":1,"screen":"cards","picks":1,"nps":[1],"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
        assert!(prepare_card(&frame, Intent::Np(3)).is_err());
        assert!(prepare_card(&frame, Intent::Repeat).is_err());
        let tap = prepare_card(&frame, Intent::Np(1)).unwrap();
        assert!(tap.verify_latest(&frame).is_err());
        frame.id += 1;
        assert!(tap.verify_latest(&frame).is_ok());
        frame.picks += 1;
        assert!(tap.verify_latest(&frame).is_err());
        let last = prepare_card(&frame, Intent::Card(1)).unwrap();
        frame.id += 1;
        frame.card_affinities[0] = Some(crate::config::Affinity::Weak);
        assert!(last.verify_latest(&frame).is_err());
        frame.card_affinities[0] = None;
        // Pulsing 1st-bonus glow over an unselected NP does not invalidate a normal card tap.
        frame.nps.clear();
        assert!(last.verify_latest(&frame).is_ok());
        frame.nps = vec![1, 2];
        let np_tap = prepare_card(&frame, Intent::Np(1)).unwrap();
        frame.id += 1;
        // Another servant's NP flickering does not invalidate Np(1), but losing Np(1) does.
        frame.nps = vec![1];
        assert!(np_tap.verify_latest(&frame).is_ok());
        frame.nps.clear();
        assert!(np_tap.verify_latest(&frame).is_err());
        frame.picks = 3;
        assert!(last.verify_latest(&frame).is_err());
        assert!(prepare_card(&frame, Intent::Card(1)).is_err());
    }

    #[test]
    fn unread_np_rereads_but_never_sends_without_fresh_matching_evidence() {
        let original: Observation = serde_json::from_str(r#"{"id":1,"screen":"cards","nps":[1],"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
        let tap = prepare_card(&original, Intent::Np(1)).unwrap();
        let mut unread = original.clone();
        unread.id = 2;
        unread.nps.clear();
        let mut recovered = original.clone();
        recovered.id = 3;
        let mut frames = vec![unread.clone(), recovered].into_iter();
        let confirmed = tap.verify_for_send(|| Ok(frames.next().unwrap())).unwrap().unwrap();
        assert_eq!(confirmed.id, 3);
        assert_eq!(confirmed.nps, vec![1]);

        let mut calls = 0;
        assert!(tap.verify_for_send(|| {
            calls += 1;
            unread.id += 1;
            Ok(unread.clone())
        }).is_err());
        assert_eq!(calls, 1 + MAX_REREADS);

        unread.picks = 1;
        let mut calls = 0;
        assert!(tap.verify_for_send(|| {
            calls += 1;
            Ok(unread.clone())
        }).is_err());
        assert_eq!(calls, 1);
    }

    #[test]
    fn card_guard_requires_the_same_widget_evidence() {
        use crate::vision::CardWidget::{Face, Np};
        let mut o: Observation = serde_json::from_str(
            r#"{"id":1,"screen":"cards","picks":1,"nps":[1,3],"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
        ).unwrap();
        o.selected_widgets = Some([None, None]);
        assert!(prepare_card(&o, Intent::Np(1)).is_err());
        o.selected_widgets = Some([Some(Np(3)), None]);
        assert!(prepare_card(&o, Intent::Np(3)).is_err());
        let checked = prepare_card(&o, Intent::Np(1)).unwrap();
        o.id += 1;
        assert!(checked.verify_latest(&o).is_ok());
        o.selected_widgets = Some([Some(Face(3)), None]);
        assert!(checked.verify_latest(&o).is_err());
        o.selected_widgets = None;
        assert!(checked.verify_latest(&o).is_err());
    }

    #[test]
    fn support_guard_tolerates_capture_noise_in_the_same_row() {
        let mut before: Observation = serde_json::from_str(
            r#"{"id":1,"screen":"support","scroll_position":128,"rows":[{"y":0.47,"np_level":3}],"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
        )
        .unwrap();
        let mut pixels = vec![180; 508 * 44];
        pixels[20..30].fill(60);
        before.rows[0].fingerprint = Some("before".into());
        before.rows[0].header_pixels = pixels.clone().into();
        let mut after = before.clone();
        after.id += 1;
        pixels[22] += 3;
        after.rows[0].fingerprint = Some("changed".into());
        after.rows[0].header_pixels = pixels.clone().into();

        same_target(&before, &after).unwrap();
        for intent in [Intent::ScrollBack(96), Intent::Pick(0)] {
            let checked = guard(&before, &after, intent).unwrap();
            let mut latest = before.clone();
            latest.id = after.id + 1;
            assert!(checked.verify_latest(&latest).is_ok());
            latest.rows[0].np_level = Some(4);
            assert!(checked.verify_latest(&latest).is_err());
            latest.rows[0].np_level = Some(3);
            pixels[23..27].fill(180);
            latest.rows[0].header_pixels = pixels.clone().into();
            assert!(checked.verify_latest(&latest).is_err());
            pixels[23..27].fill(60);
            latest.rows[0].header_pixels = before.rows[0].header_pixels.clone();
            latest.rows[0].y += 0.01;
            assert!(checked.verify_latest(&latest).is_err());
        }
    }

    fn two_row_list() -> Observation {
        let mut list: Observation = serde_json::from_str(
            r#"{"id":1,"screen":"support","scroll_position":128,"rows":[{"y":0.47,"np_level":3,"class_score":0,"grand_score":16,"level":100,"skills":[10,10,10]},{"y":0.75,"np_level":1,"class_score":0,"grand_score":1,"level":100,"skills":[10,10,10],"player_alias":"D"}],"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
        )
        .unwrap();
        for (i, row) in list.rows.iter_mut().enumerate() {
            row.fingerprint = Some(format!("row{i}"));
            row.header_pixels = vec![100 + 10 * i as u8; 64].into();
        }
        list
    }

    fn lose_scores(mut list: Observation, index: usize) -> Observation {
        list.id += 1;
        list.rows[index].class_score = None;
        list.rows[index].grand_score = None;
        list
    }

    #[test]
    fn unread_ocr_values_do_not_make_a_different_row_for_list_gestures() {
        let before = two_row_list();
        let mut shown = before.clone();
        shown.id += 1;
        let unread = lose_scores(shown.clone(), 1);
        // Passive verification of a list stays exact so the loop re-reads it.
        assert!(same_target(&before, &unread).is_err());
        for intent in [Intent::ScrollBack(96), Intent::Scroll] {
            let checked = guard(&before, &unread, intent.clone()).unwrap();
            let mut live = lose_scores(unread.clone(), 1);
            assert!(checked.verify_latest(&live).is_ok());
            // The other direction: the snapshot lacked a value the live read has.
            let gained = guard(&unread, &live, intent).unwrap();
            live = before.clone();
            live.id = 9;
            assert!(gained.verify_latest(&live).is_ok());
            // A value that is read and different is a different row.
            live.rows[1].np_level = Some(2);
            assert!(gained.verify_latest(&live).is_err());
            live.rows[1].np_level = Some(1);
            live.rows[1].skills[2] = Some(9);
            assert!(gained.verify_latest(&live).is_err());
            live.rows[1].skills[2] = Some(10);
            live.rows[1].fingerprint = Some("other".into());
            live.rows[1].header_pixels = vec![40; 64].into();
            assert!(gained.verify_latest(&live).is_err());
        }
    }

    #[test]
    fn picked_row_that_lost_ocr_values_is_reread_and_never_accepted_unread() {
        let before = two_row_list();
        let mut shown = before.clone();
        shown.id += 1;
        let pick = guard(&before, &shown, Intent::Pick(1)).unwrap();
        let reads = |frames: Vec<Observation>| {
            let mut frames = frames.into_iter();
            let mut count = 0;
            let result = pick.verify_for_send(|| {
                count += 1;
                Ok(frames.next().unwrap())
            });
            (result, count)
        };
        let mut next = shown.clone();
        // Another candidate losing its values never blocks this pick.
        next.id += 1;
        let other = lose_scores(next.clone(), 0);
        let (result, count) = reads(vec![other]);
        assert!(result.unwrap().is_some());
        assert_eq!(count, 1);
        // The picked row lost its values once, then reads fully again.
        let lost = lose_scores(next.clone(), 1);
        let mut full = next.clone();
        full.id += 2;
        let (result, count) = reads(vec![lost.clone(), full]);
        assert!(result.unwrap().is_some());
        assert_eq!(count, 2);
        // Persistent loss is refused after a bounded number of reads.
        let frames = (0..8)
            .map(|n| {
                let mut f = lost.clone();
                f.id += n;
                f
            })
            .collect();
        let (result, count) = reads(frames);
        assert!(result.is_err());
        assert!(count <= 5);
        // A different value is refused at once, without re-reading.
        let mut changed = next.clone();
        changed.rows[1].grand_score = Some(16);
        let (result, count) = reads(vec![changed]);
        assert!(result.is_err());
        assert_eq!(count, 1);
        // A value the approved snapshot never saw cannot be added silently.
        let unseen = lose_scores(before.clone(), 1);
        let mut unseen_next = unseen.clone();
        unseen_next.id += 1;
        let blind = guard(&unseen, &unseen_next, Intent::Pick(1)).unwrap();
        let mut late = before.clone();
        late.id = 9;
        let mut frames = vec![late].into_iter();
        let mut count = 0;
        assert!(
            blind
                .verify_for_send(|| {
                    count += 1;
                    Ok(frames.next().unwrap())
                })
                .is_err()
        );
        assert_eq!(count, 1);
    }

    #[test]
    fn pick_first_tolerates_header_noise_and_other_rows_and_rereads_transient_loss() {
        let mut before = two_row_list();
        before.scroll_position = Some(96);
        before.rows[0].y = 0.41;
        before.rows[1].y = 0.71;
        let mut shown = before.clone();
        shown.id += 1;
        // Header compression noise <= 3 on row 0 and missing OCR on row 1.
        let mut noisy_header = before.rows[0].header_pixels.to_vec();
        noisy_header[0] += 3;
        shown.rows[0].fingerprint = Some("row0-noisy".into());
        shown.rows[0].header_pixels = noisy_header.into();
        shown.rows[1].skills[1] = None;
        let pick = guard(&before, &shown, Intent::PickFirst(0)).unwrap();

        // Another candidate losing OCR values does not block PickFirst.
        let mut other_lost = shown.clone();
        other_lost.id += 1;
        other_lost.rows[1].class_score = None;
        assert!(pick.verify_latest(&other_lost).is_ok());

        // Transient OCR loss on the top row triggers a re-read and succeeds when restored.
        let mut top_lost = shown.clone();
        top_lost.id += 1;
        top_lost.rows[0].skills[1] = None;
        let mut restored = shown.clone();
        restored.id += 2;
        let mut frames = vec![top_lost.clone(), restored].into_iter();
        let mut count = 0;
        assert!(
            pick.verify_for_send(|| {
                count += 1;
                Ok(frames.next().unwrap())
            })
            .unwrap()
            .is_some()
        );
        assert_eq!(count, 2);

        // Scrollbar thumb 1px flicker triggers a re-read, never a direct send.
        let mut flickered = shown.clone();
        flickered.id += 1;
        flickered.scroll_position = Some(97);
        assert!(pick.pick_thumb_flicker(&flickered));
        assert!(pick.verify_latest(&flickered).is_err());

        // Removing the top row or shifting it out of top-row position is rejected.
        let mut shifted = shown.clone();
        shifted.id += 1;
        shifted.rows.remove(0);
        assert!(pick.verify_latest(&shifted).is_err());
    }

    #[test]
    fn first_pick_revalidates_a_transient_inconsistent_read_without_sending_it() {
        let mut approved = two_row_list();
        approved.scroll_position = Some(96);
        approved.rows[0].y = 0.41;
        approved.rows[1].y = 0.71;
        let mut settled = approved.clone();
        settled.id += 1;
        let pick = guard(&approved, &settled, Intent::PickFirst(0)).unwrap();
        let mut changed = settled.clone();
        changed.id += 1;
        // Some OCR flicker has a different value, not a missing one.
        changed.rows[0].skills[0] = Some(1);
        let mut restored = settled.clone();
        restored.id += 2;
        let mut missing = changed.clone();
        missing.rows.remove(0);
        restored.id += 1;
        let mut captures = [missing, changed.clone(), restored].into_iter();
        let verified = pick
            .verify_for_send(|| Ok(captures.next().unwrap()))
            .unwrap()
            .unwrap();
        assert_eq!(verified.id, settled.id + 3);

        let mut calls = 0;
        assert!(
            pick.verify_for_send(|| {
                calls += 1;
                Ok(changed.clone())
            })
            .is_err()
        );
        assert_eq!(calls, MAX_REREADS + 1);

        // A different visible header isn't OCR jitter. Refuse immediately.
        let mut replacement = changed;
        replacement.rows[0].fingerprint = Some("different".into());
        replacement.rows[0].header_pixels = vec![200; 32].into();
        let mut calls = 0;
        assert!(
            pick.verify_for_send(|| {
                calls += 1;
                Ok(replacement.clone())
            })
            .is_err()
        );
        assert_eq!(calls, 1);

        // A moved viewport or scrollbar is not an inconsistent read of the
        // approved first row, even if that row also becomes unreadable.
        for (move_window, scroll) in [(true, 96), (false, 127)] {
            let mut wrong = settled.clone();
            wrong.id += 1;
            wrong.rows.clear();
            wrong.geometry.window += u32::from(move_window);
            wrong.scroll_position = Some(scroll);
            let mut calls = 0;
            assert!(
                pick.verify_for_send(|| {
                    calls += 1;
                    Ok(wrong.clone())
                })
                .is_err()
            );
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn scroll_back_compensates_for_track_offset_past_top() {
        let mut obs = two_row_list();
        obs.scroll_position = Some(128);
        let tap = |previous, current| {
            let mut a = obs.clone();
            a.scroll_position = Some(current);
            let mut b = a.clone();
            b.id += 1;
            guard(&a, &b, Intent::ScrollBack(previous)).unwrap().args["y"]
                .as_u64()
                .unwrap()
        };
        // Top of track matches the existing calibrated point (39 + 96 + 10).
        assert_eq!(tap(96, 128), 145);
        // Further down the track, compensate so the thumb top still advances.
        assert_eq!(tap(133, 161), 185);
        assert_eq!(tap(200, 228), 259);
    }

    #[test]
    fn pick_flicker_only_allows_another_read() {
        let a: Observation = serde_json::from_str(r#"{"id":1,"screen":"support","scroll_position":101,"rows":[{"y":0.4,"fingerprint":"stable"}],"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
        let mut b = a.clone();
        b.id = 2;
        let pick = guard(&a, &b, Intent::Pick(0)).unwrap();
        b.id += 1;
        b.scroll_position = Some(102);
        assert!(pick.pick_thumb_flicker(&b));
        assert!(pick.verify_latest(&b).is_err());
        b.rows[0].y += 0.01;
        assert!(!pick.pick_thumb_flicker(&b));
    }

    #[test]
    fn refresh_rechecks_only_a_missing_level_on_a_stationary_list() {
        let a:Observation=serde_json::from_str(r#"{"id":1,"screen":"support","scroll_position":96,"last_level":100,"end":true,"refresh_ready":true,"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
        let mut b = a.clone();
        b.id = 2;
        let refresh = guard(&a, &b, Intent::Refresh).unwrap();
        b.id += 1;
        b.last_level = None;
        b.end = false;
        b.refresh_ready = false;
        assert!(refresh.missing_cutoff_only(&b));
        assert!(refresh.verify_latest(&b).is_err());
        b.rows.push(Row::default());
        assert!(!refresh.missing_cutoff_only(&b));
        b.rows.clear();
        b.scroll_position = Some(98);
        assert!(!refresh.missing_cutoff_only(&b));
    }

    #[test]
    fn mirrored_exp_taps_the_visible_touch_prompt() {
        let frame: Observation = serde_json::from_str(
            r#"{"id":1,"screen":"exp","exp_prompt":true,"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
        ).unwrap();
        let mut next = frame.clone();
        next.id += 1;
        let tap = guard(&frame, &next, Intent::Exp).unwrap();
        assert_eq!(tap.args, json!({"x":435, "y":392}));
        next.screen = "loot".into();
        assert!(guard(&frame, &next, Intent::Exp).is_err());
        next.screen = "unknown".into();
        assert!(guard(&frame, &next, Intent::Exp).is_err());
    }

    #[test]
    fn fast_mode_only_changes_verified_routine_taps() {
        let mut frame: Observation = serde_json::from_str(r#"{"id":1,"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
        frame.rows.push(Row {
            y: 0.4,
            ..Default::default()
        });
        frame.scroll_position = Some(96);
        frame.nps = vec![3];
        frame.party_ok = true;
        frame.quantity = Some(1);
        frame.quantity_max = Some(2);
        frame.ap = Some(11);
        frame.ap_cap = Some(142);
        frame.after_ap = Some(21);
        frame.stock.insert(Fruit::Bronze, 2);
        frame.selected = Some(Fruit::Bronze);
        frame.confirm_at = Some([0.6, 0.8]);
        frame.items.insert(Fruit::Bronze, [0.3, 0.7]);
        for (screen, action, skip) in [
            ("battle", Intent::Attack, true),
            ("cards", Intent::Np(3), true),
            ("support", Intent::Scroll, true),
            ("support", Intent::Pick(0), false),
            ("win", Intent::Bond, true),
            ("exp", Intent::Exp, false),
            ("loot", Intent::Loot, true),
            ("party", Intent::Start, false),
            ("repeat", Intent::Repeat, false),
            ("refill", Intent::Apple(Fruit::Bronze), false),
            ("confirm", Intent::Confirm(Fruit::Bronze), false),
        ] {
            frame.screen = screen.into();
            frame.exp_prompt = screen == "exp";
            let mut next = frame.clone();
            next.id += 1;
            let normal = guard(&frame, &next, action.clone())
                .unwrap()
                .report_mode(false);
            let fast = guard(&frame, &next, action).unwrap().report_mode(true);
            let mut expected = normal.args;
            assert!(expected.get("fgo_skip_report").is_none());
            if skip {
                expected["fgo_skip_report"] = json!(true);
            }
            assert_eq!(fast.args, expected);
            next.id += 1;
            next.geometry.window += 1;
            assert!(fast.verify_latest(&next).is_err());
        }
    }
}


#[cfg(test)]
mod exp_prompt_transition_regression {
    use super::*;
    #[test]
    fn flickering_exp_prompt_defers_only_on_same_calibrated_view() {
        let seen: Observation = serde_json::from_str(
            r#"{"id":1,"screen":"exp","exp_prompt":true,"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
        ).unwrap();
        let check = guard(&seen, &Observation { id: 2, ..seen.clone() }, Intent::Exp).unwrap();
        let mut flicker = Observation { id: 3, exp_prompt: false, ..seen };
        assert!(check.verify_for_send(|| Ok(flicker.clone())).unwrap_err().is::<ExpTransition>());
        flicker.pause_epoch += 1;
        assert!(!check.verify_for_send(|| Ok(flicker.clone())).unwrap_err().is::<ExpTransition>());
        flicker.pause_epoch -= 1;
        flicker.geometry.window += 1;
        assert!(!check.verify_for_send(|| Ok(flicker.clone())).unwrap_err().is::<ExpTransition>());
    }
}
