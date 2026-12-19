//! One positively identified operation at a time, including its optional dialog.
//! A pending debit only permits reading a result, including after restart.
use super::{Journal, Policy, Reservation, Screen, Usage};
use crate::{
    mirror::{Geometry, Mirror},
    native_vision::panel::{NoPanel, Profile, Reader, Reading},
    vision::Frame,
};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{path::Path, sync::atomic::Ordering, time::Duration};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    job: String,
    policy: Policy,
    profile: Profile,
    /// Record the panels of an approved operation. Off by default.
    #[serde(default)]
    record_screen: bool,
}

impl Task {
    fn parse(data: &[u8]) -> Result<Self> {
        let _: serde_yaml_ng::Value = serde_yaml_ng::from_slice(data)?;
        let task: Self = serde_yaml_ng::from_slice(data)?;
        ensure!(
            (1..=64).contains(&task.job.len())
                && task.job.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
                }),
            "job名は半角小文字・数字・ハイフン・下線のみ"
        );
        task.policy.validate_plan()?;
        Ok(task)
    }

    fn reader<'a>(&'a self, yaml: &'a Path) -> Result<Reader<'a>> {
        let mut reader = self
            .profile
            .reader(yaml.parent().context("設定ディレクトリ不明")?);
        reader.select_policy(&self.policy);
        reader.validate_skill_profile(&self.policy)?;
        Ok(reader)
    }
}

pub(crate) fn parse_detection_task(data: &[u8]) -> Result<(Policy, Profile)> {
    let task = Task::parse(data)?;
    Ok((task.policy, task.profile))
}

pub fn validate(yaml: &Path, data: &[u8]) -> Result<()> {
    let task = Task::parse(data)?;
    let mut reader = task.reader(yaml)?;
    reader.validate_result_advances()?;
    reader.pin(data)?;
    Ok(())
}

pub(crate) struct PanelTap {
    mapping: Geometry,
    point: [f64; 2],
    to_y: Option<f64>,
}
impl PanelTap {
    pub(crate) fn parts(self) -> (Geometry, [f64; 2], Option<f64>) {
        (self.mapping, self.point, self.to_y)
    }
}

struct Sample {
    id: u64,
    mapping: Geometry,
    panel: Reading,
    proof: [u8; 32],
}
impl Sample {
    fn read(frame: Frame, reader: &mut Reader<'_>) -> Result<Self> {
        Self::witness(frame, reader, true)
    }

    // The check right before a tap must not spend time converting a clip frame.
    fn witness(frame: Frame, reader: &mut Reader<'_>, collect: bool) -> Result<Self> {
        let evidence = reader.read_evidence(&frame.png);
        if let Some(movie) = &mut reader.movie {
            let now = std::time::Instant::now();
            match &evidence {
                Ok((panel, _)) => movie.observe_panel(
                    &frame,
                    panel.fields["screen"].as_str().unwrap_or_default(),
                    panel.target.crop(),
                    now,
                    collect,
                ),
                Err(_) => movie.gap(now),
            }
        }
        let (panel, proof) = evidence?;
        ensure!(
            frame.geometry.pixels.map(|p| p as usize) == panel.size,
            "画像とウィンドウの寸法が不一致"
        );
        Ok(Self {
            id: frame.id,
            mapping: frame.geometry,
            panel,
            proof,
        })
    }
    fn recheck(&self, next: &Self) -> Result<()> {
        ensure!(
            self.id < next.id && self.mapping == next.mapping && self.panel == next.panel,
            "確認中に表示が変更されました"
        );
        Ok(())
    }
    fn intent(&self) -> Result<PanelTap> {
        let (pixels, end) = self.panel.target.pixels();
        ensure!(
            end.is_some() == (self.panel.fields["screen"] == "scroll_gifts"),
            "受取一覧の移動先が不明です"
        );
        panel_tap(&self.mapping, pixels, end)
    }
}

// Same width-derived backing scale as mirroir's ScreenshotGeometry.windowPoint.
// Reject the extra rows some captures include below the actual window.
fn panel_tap(mapping: &Geometry, pixels: [f64; 2], end: Option<f64>) -> Result<PanelTap> {
    let [w, h] = mapping.pixels;
    ensure!(
        w > 0 && h > 0 && mapping.rect == [0, 0, w, h],
        "パネルのウィンドウ範囲が不明です"
    );
    Ok(PanelTap {
        mapping: mapping.clone(),
        point: mapping.window_point(pixels)?,
        to_y: end
            .map(|y| mapping.window_point([pixels[0], y]).map(|p| p[1]))
            .transpose()?,
    })
}

trait Input {
    fn next(&mut self) -> Result<Frame>;
    fn send(
        &mut self,
        sample: &Sample,
        reader: &mut Reader<'_>,
        arm: impl FnOnce() -> Result<()>,
    ) -> Result<()>;
}
impl Input for Mirror {
    fn next(&mut self) -> Result<Frame> {
        ensure!(!self.cancel.load(Ordering::SeqCst), "手動停止");
        self.capture()
    }
    fn send(
        &mut self,
        sample: &Sample,
        reader: &mut Reader<'_>,
        arm: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let intent = sample.intent()?;
        let mut delay = reader.gesture_delay(intent.to_y.is_some());
        self.send_panel(
            intent,
            |frame| sample.recheck(&Sample::witness(frame, reader, false)?),
            arm,
        )?;
        while !delay.is_zero() {
            ensure!(!self.cancel.load(Ordering::SeqCst), "手動停止");
            let chunk = delay.min(Duration::from_millis(100));
            std::thread::sleep(chunk);
            delay -= chunk;
        }
        Ok(())
    }
}

// The opener can still be visible while the server prepares the dialog.
// Only the exact approved source may persist. Never send the opener twice.
fn wait_for_dialog(
    input: &mut impl Input,
    reader: &mut Reader<'_>,
    dispatch: &Sample,
    before: &Screen,
) -> Result<Sample> {
    let mut last_id = dispatch.id;
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(350));
        let dialog = Sample::read(input.next()?, reader)?;
        ensure!(
            dispatch.mapping == dialog.mapping && last_id < dialog.id,
            "操作確認中に画面位置が変わったか画像が更新されていません"
        );
        last_id = dialog.id;
        if dialog.panel == dispatch.panel {
            continue;
        }
        dialog.panel.confirm_dialog(before)?;
        let checked = Sample::read(input.next()?, reader)?;
        dialog.recheck(&checked)?;
        return Ok(checked);
    }
    bail!("確認画面が開きません。再送せずに停止しました")
}

fn result(
    input: &mut impl Input,
    reader: &mut Reader<'_>,
    journal: &mut Journal,
    attempts: usize,
) -> Result<(Usage, Sample)> {
    let (receipt, screen) = journal.pending()?.context("未確定の記録なし")?;
    let mapping = journal.dispatched_to(&receipt)?;
    let reserved = journal.usage()?;
    reader.material_budget(&journal.policy, &reserved);
    let started = std::time::Instant::now();
    let patience = if attempts > 1 {
        reader.result_wait()
    } else {
        Duration::ZERO
    };
    let mut unread = None;
    for i in 0.. {
        if i >= attempts && started.elapsed() >= patience {
            break;
        }
        if i > 0 {
            std::thread::sleep(Duration::from_millis(350));
        }
        let frame = input.next()?;
        ensure!(frame.geometry == mapping, "結果画面の位置が変わりました");
        let first = match Sample::read(frame, reader) {
            Ok(first) => first,
            Err(error) => {
                unread = Some(error);
                continue;
            }
        };
        unread = None;
        if !first.panel.proves(&screen) {
            continue;
        }
        let second = Sample::read(input.next()?, reader)?;
        first.recheck(&second)?;
        reader.validate_arrival(&journal.policy, &reserved, &screen, &second.panel)?;
        // Distinct live transitions may have pixel-identical acknowledgements.
        // Only this device-generated reservation can be settled by this read.
        let proof = result_proof(&receipt, &second);
        let enhancement = second.panel.enhancement_result(&screen)?;
        return Ok((
            journal.confirm_result(&receipt, Some(&proof), None, enhancement.as_ref())?,
            second,
        ));
    }
    match unread {
        Some(error) => bail!("結果未確認。再送を保留。最後の読み取り {error:#}"),
        None => bail!("結果未確認。再送を保留"),
    }
}

// Reconnection never grants permission to send. A changed window needs
// a new human attestation and another pair of matching result frames.
fn reconcile(
    input: &mut impl Input,
    reader: &mut Reader<'_>,
    journal: &mut Journal,
    job: &str,
    acceptance: Option<&str>,
) -> Result<serde_json::Value> {
    use serde_json::json;
    let (receipt, screen) = journal.pending()?.context("未確定の記録なし")?;
    let saved = journal.dispatched_to(&receipt)?;
    let first = Sample::read(input.next()?, reader)?;
    ensure!(first.panel.proves(&screen), "結果未確認。再送を保留");
    let second = Sample::read(input.next()?, reader)?;
    first.recheck(&second)?;
    let usage = journal.usage()?;
    let blocked_review = matches!(screen, Screen::ReviewMaterials { .. })
        && second.panel.checked().is_ok_and(|arrival| {
            journal
                .policy
                .blocked_material_review(&usage, &screen, &arrival)
        });
    if !blocked_review {
        reader.validate_arrival(&journal.policy, &usage, &screen, &second.panel)?;
    }
    let mut data = json!({"job":job,"policy":journal.policy,"usage":usage,"sent":false});
    let relocated = saved != second.mapping;
    if relocated {
        let token = format!(
            "{:x}",
            Sha256::new()
                .chain_update(b"relocation-v1")
                .chain_update(serde_json::to_vec(&(
                    job,
                    &receipt,
                    &saved,
                    &second.mapping,
                    &second.panel.fields
                ))?)
                .finalize()
        );
        if let Some(value) = acceptance {
            ensure!(value == token, "移動後の照合値が変更されました");
        } else {
            data["relocation"] =
                json!({"token":token,"previous":saved,"current":second.mapping,"action":screen});
            return Ok(data);
        }
    } else {
        ensure!(acceptance.is_none(), "元のウィンドウで再度照合してください");
    }
    let proof = result_proof(&receipt, &second);
    let enhancement = second.panel.enhancement_result(&screen)?;
    data["usage"] = serde_json::to_value(journal.confirm_result(
        &receipt,
        Some(&proof),
        relocated.then_some(&second.mapping),
        enhancement.as_ref(),
    )?)?;
    data["confirmed"] = true.into();
    if blocked_review {
        data["review_blocked"] = true.into();
    }
    Ok(data)
}

fn result_proof(receipt: &str, sample: &Sample) -> [u8; 32] {
    Sha256::new()
        .chain_update(receipt.as_bytes())
        .chain_update(sample.proof)
        .finalize()
        .into()
}

pub(super) fn reached(policy: &Policy, usage: &Usage) -> bool {
    match policy {
        Policy::FriendPoints {
            max_draws,
            max_points,
            max_summons,
            ..
        } => {
            usage.count >= *max_draws
                || usage.spent >= *max_points
                || max_summons.is_some_and(|max| usage.summons >= max)
        }
        Policy::Lottery {
            on_full: Some(plan),
            ..
        } if usage.received.is_some() => usage.received.unwrap_or_default() >= plan.max_total,
        Policy::Lottery {
            max_draws,
            max_currency,
            ..
        } => usage.count >= *max_draws || usage.spent >= *max_currency,
        Policy::Gifts(plan) => usage.count >= plan.max_total,
        Policy::SkillUpgrade { max_qp, .. } => {
            usage.spent >= *max_qp || policy.next_skill(usage).is_none()
        }
        Policy::Enhance {
            goal,
            max_qp,
            ce_bomb,
            ..
        } => {
            usage.redirected.is_some()
                || usage.spent >= *max_qp
                || match ce_bomb {
                    Some(plan) => {
                        usage.count >= plan.max_bases
                            || (policy.discovers_ce_bases()
                                && !policy.ce_base_budget_remains(usage))
                    }
                    None => usage.level.is_some_and(|level| level >= *goal),
                }
        }
    }
}

// Closing a result plays a transition. Only read until a registered panel
// appears. Nothing is sent here.
fn next_panel(
    input: &mut impl Input,
    reader: &mut Reader<'_>,
    mapping: &Option<Geometry>,
    closed: Option<&serde_json::Value>,
) -> Result<Sample> {
    let mut attempt = 0;
    loop {
        let frame = input.next()?;
        ensure!(
            mapping
                .as_ref()
                .is_none_or(|known| *known == frame.geometry),
            "連続処理中に表示位置が変わりました"
        );
        let sample = Sample::read(frame, reader);
        let fading = match &sample {
            Ok(sample) => closed == Some(&sample.panel.fields),
            Err(_) => true,
        };
        if !fading || attempt == 16 {
            return sample;
        }
        attempt += 1;
        std::thread::sleep(Duration::from_millis(350));
    }
}

fn returned_ce_base(
    input: &mut impl Input,
    reader: &mut Reader<'_>,
    geometry: &crate::mirror::Geometry,
) -> Result<Option<Sample>> {
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(350));
        let frame = input.next()?;
        ensure!(
            frame.geometry == *geometry,
            "礼装一覧に戻る途中で画面位置が変わりました"
        );
        let Ok(first) = Sample::read(frame, reader) else {
            continue;
        };
        let Ok(screen @ Screen::SelectCeBase { .. }) = first.panel.checked() else {
            continue;
        };
        reader.require_result(&screen)?;
        let second = Sample::read(input.next()?, reader)?;
        first.recheck(&second)?;
        return Ok(Some(second));
    }
    Ok(None)
}

// A registered intermediate screen may offer a separate return button after
// the receipt is closed. Tap that button once, and require the same servant's
// level panel before the batch may enter another spending round.
fn returned_after_ascension(
    input: &mut impl Input,
    reader: &mut Reader<'_>,
    ascension: &Screen,
    mut source: Sample,
) -> Result<Option<Sample>> {
    let mut last_id = source.id;
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(350));
        let frame = input.next()?;
        ensure!(
            frame.geometry == source.mapping && frame.id > last_id,
            "再臨から戻る途中で画面位置が変わりました"
        );
        last_id = frame.id;
        let next = match Sample::read(frame, reader) {
            Ok(next) => next,
            Err(error) if error.is::<NoPanel>() => continue,
            Err(_) => return Ok(None),
        };
        if next.panel == source.panel {
            continue;
        }
        if next.panel.matches_level_after_ascension(ascension) {
            let recheck = Sample::read(input.next()?, reader)?;
            next.recheck(&recheck)?;
            return Ok(Some(recheck));
        }
        if source.panel.fields["screen"] != "ascend_result"
            || !next.panel.matches_ascension_return(ascension)
        {
            return Ok(None);
        }
        let recheck = Sample::read(input.next()?, reader)?;
        next.recheck(&recheck)?;
        input.send(&recheck, reader, || Ok(()))?;
        last_id = recheck.id;
        source = recheck;
    }
    Ok(None)
}

// The one-shot GUI never grants permission to advance a result. A batch
// requires both a separately scoped token and explicit per-result opt-in.
fn step(
    input: &mut impl Input,
    reader: &mut Reader<'_>,
    journal: &mut Journal,
    pin: &str,
    token: Option<&str>,
    limit: u8,
    create: Option<&Path>,
) -> Result<serde_json::Value> {
    use serde_json::json;
    if journal.pending()?.is_some() {
        ensure!(
            token.is_none(),
            "結果確認のみ可能です。実行指定を外してください"
        );
        let (usage, _) = result(input, reader, journal, 1)?;
        return Ok(json!({"confirmed":true,"usage":usage,"sent":false}));
    }
    let report = token.is_some()
        && std::env::var_os("FGO_PANEL_PROGRESS").as_deref() == Some(std::ffi::OsStr::new("1"));
    let mut mapping = None;
    let mut gift_plan = Vec::new();
    let mut landing: Option<Sample> = None;
    let mut closed = None;
    for round in 1..=limit {
        if round > 1 {
            std::thread::sleep(Duration::from_millis(350));
        }
        let progress = |phase: &str, usage: &Usage| {
            if report {
                use std::io::Write;
                let data = json!({"phase":phase,"round":round,"limit":limit,"usage":usage});
                let _ = writeln!(std::io::stderr().lock(), "FGO_PROGRESS {data}");
            }
        };
        let mut projected = journal.usage()?;
        progress("checking", &projected);
        reader.remaining_gifts(&journal.policy, &projected);
        reader.material_budget(&journal.policy, &projected);
        let first = if round > 1 && landing.is_none() {
            next_panel(input, reader, &mapping, closed.take().as_ref())?
        } else {
            Sample::read(input.next()?, reader)?
        };
        if let Some(last) = landing.take() {
            last.recheck(&first)?;
        }
        // A checkbox approval covers the displayed rows, including a single row.
        // Opening a list or scrolling does not authorize rows revealed afterward.
        if round == 1 {
            gift_plan = first.panel.gift_plan().to_vec();
        } else if first.panel.gift_plan() != gift_plan {
            return Ok(json!({"confirmed":true,"usage":projected,"sent":true,"completed":round-1}));
        }
        let before = first.panel.checked()?;
        ensure!(
            !matches!(
                before,
                Screen::SelectGift { .. } | Screen::ReceiveGift { .. }
            ) || !gift_plan.is_empty(),
            "承認対象の受取行を確認できません"
        );
        // Require new approval at a skill menu or material page boundary.
        if round > 1
            && matches!(
                before,
                Screen::OpenSkill { .. }
                    | Screen::ChooseEmbers { .. }
                    | Screen::SkipSkillShortage { .. }
                    | Screen::SkillMenuArrived { .. }
                    | Screen::AdvanceMaterialPage { .. }
                    | Screen::MaterialPageArrived { .. }
            )
        {
            return Ok(json!({"confirmed":true,"usage":projected,"sent":true,"completed":round-1}));
        }
        ensure!(
            !matches!(before, Screen::SkillMenuArrived { .. }),
            "スキル一覧に選択できる対象がありません"
        );
        ensure!(
            !matches!(before, Screen::MaterialPageArrived { .. }),
            "この素材ページで実行できる操作がありません"
        );
        let opens = first.panel.opens_dialog();
        if opens {
            reader.require_dialog(&before)?;
        }
        reader.require_result(&before)?;
        journal.policy.review(&before, &mut projected)?;
        let second = Sample::read(input.next()?, reader)?;
        first.recheck(&second)?;
        let intended = first.intent()?;
        let receipt = format!(
            "{:x}",
            Sha256::new()
                .chain_update(pin)
                .chain_update(journal.sequence()?.to_be_bytes())
                .chain_update(journal.attempt_count()?.to_be_bytes())
                .chain_update(serde_json::to_vec(&first.mapping)?)
                .chain_update([u8::from(opens)])
                .chain_update(b"panel-target-v2")
                .chain_update(serde_json::to_vec(&first.panel.target)?)
                .chain_update(serde_json::to_vec(&(intended.point, intended.to_y))?)
                .chain_update(serde_json::to_vec(&before)?)
                .chain_update(serde_json::to_vec(&gift_plan)?)
                .finalize()
        );

        ensure!(
            mapping.get_or_insert_with(|| first.mapping.clone()) == &first.mapping,
            "連続処理中に表示位置が変わりました"
        );
        if round == 1 {
            let approval = if limit == 1 {
                receipt.clone()
            } else {
                format!(
                    "{:x}",
                    Sha256::new()
                        .chain_update(b"batch-v1")
                        .chain_update([limit])
                        .chain_update(receipt.as_bytes())
                        .finalize()
                )
            };
            let Some(token) = token else {
                let mut preview = json!({"confirmation":before,"projected":projected,"sent":false,"opens_dialog":opens});
                // Display only. The approval is bound to the same pixels and ledger.
                if let Some(review) = first.panel.gift_review() {
                    preview["gift_review"] = json!(review);
                }
                if limit == 1 {
                    preview["approve_once"] = approval.into();
                } else {
                    if !gift_plan.is_empty() {
                        preview["confirmation"]["gift_plan"] = json!(gift_plan);
                    }
                    preview["approve_batch"] = approval.into();
                    preview["batch_limit"] = limit.into();
                }
                return Ok(preview);
            };
            ensure!(
                token == approval,
                "承認時の画面・設定・記録・回数と一致しません"
            );
        }
        let final_frame = Sample::read(input.next()?, reader)?;
        second.recheck(&final_frame)?;
        if round == 1
            && let Some(path) = create
        {
            ensure!(!path.try_exists()?, "実行記録が変更されました");
            *journal = Journal::live(path, &journal.policy, pin)?;
        }
        // Invalidate the token before the final send checks. A rejected
        // preflight must not leave a debit for an input we never attempted.
        journal.consume_approval(&receipt)?;
        let current = journal.usage()?;
        let transfer = before.is_transfer();
        progress(
            if opens || transfer {
                "opening"
            } else {
                "dispatching"
            },
            &current,
        );
        let dispatch = Sample::read(input.next()?, reader)?;
        final_frame.recheck(&dispatch)?;
        let mut reserve = || -> Result<()> {
            ensure!(
                journal.reserve_checked(
                    &receipt,
                    &before,
                    &dispatch.panel.checked()?,
                    None,
                    Some(&dispatch.mapping)
                )? == Reservation::Reserved,
                "既に処理済みです"
            );
            Ok(())
        };
        if transfer {
            // A lost reply to a navigation or selection can still leave the
            // device changed. Reserve the zero-cost move before dispatch.
            input.send(&dispatch, reader, &mut reserve)?;
            std::thread::sleep(Duration::from_millis(350));
            let moves_page = matches!(before, Screen::AdvanceMaterialPage { .. });
            let dismisses_shortage = matches!(before, Screen::SkipSkillShortage { .. });
            let chooses_embers = matches!(before, Screen::ChooseEmbers { .. });
            let (usage, arrived) = result(
                input,
                reader,
                journal,
                if moves_page || dismisses_shortage || chooses_embers {
                    16
                } else {
                    1
                },
            )?;
            progress("confirmed", &usage);
            if round == limit
                || moves_page
                || dismisses_shortage
                || chooses_embers
                || matches!(
                    arrived.panel.fields["screen"].as_str(),
                    Some("gift_end" | "skip_skill_shortage")
                )
            {
                return Ok(json!({"confirmed":true,"usage":usage,"sent":true,"completed":round}));
            }
            landing = Some(arrived);
            continue;
        }
        // Only *_ready and summon home panels may declare a non-consuming
        // navigation. A fresh approval is mandatory if the dialog is interrupted.
        if opens {
            input.send(&dispatch, reader, || Ok(()))?;
            let checked = wait_for_dialog(input, reader, &dispatch, &before)?;
            progress("dispatching", &current);
            input.send(&checked, reader, &mut reserve)?;
        } else {
            input.send(&dispatch, reader, &mut reserve)?;
        }
        progress("verifying", &projected);
        let (usage, ack) = result(input, reader, journal, 16)?;
        progress("confirmed", &usage);
        let skill_slot_changed = matches!(&before, Screen::Enhance {
            target: super::Target::Skill { slot, .. }, ..
        } if matches!(journal.policy, Policy::SkillUpgrade { .. })
            && journal.policy.next_skill(&usage).is_some_and(|(next, _)| next != *slot));
        if round == limit
            || reached(&journal.policy, &usage)
            || (journal.policy.uses_ember_selection() && matches!(before, Screen::Enhance { .. }))
            || skill_slot_changed
            || !gift_plan.is_empty()
            || !ack.panel.advance
        {
            return Ok(json!({"confirmed":true,"usage":usage,"sent":true,"completed":round}));
        }
        ensure!(
            ack.mapping == dispatch.mapping,
            "結果画面の位置が変わりました"
        );
        progress("advancing", &usage);
        let close = Sample::read(input.next()?, reader)?;
        ack.recheck(&close)?;
        closed = Some(close.panel.fields.clone());
        input.send(&close, reader, || Ok(()))?;
        if matches!(before, Screen::Ascend { .. }) {
            landing = returned_after_ascension(input, reader, &before, close)?;
            if landing.is_none() {
                return Ok(json!({
                    "confirmed": true, "usage": usage, "sent": true, "completed": round,
                    "ascension_return_unverified": true,
                }));
            }
        } else if journal.policy.discovers_ce_bases() && matches!(before, Screen::Enhance { .. }) {
            reader.material_budget(&journal.policy, &usage);
            landing = returned_ce_base(input, reader, &close.mapping)?;
            if landing.is_none() {
                return Ok(json!({
                    "confirmed": true, "usage": usage, "sent": true, "completed": round,
                    "ce_base_list_unverified": true,
                }));
            }
        }
    }
    bail!("実行回数の指定が不正です")
}

/// Show the open record, or close it after the operator checked the game.
/// Neither connects to the device.
pub fn pending(yaml: &Path, close: Option<&str>) -> Result<serde_json::Value> {
    use serde_json::json;
    let task = Task::parse(&std::fs::read(yaml)?)?;
    let root = Path::new(".local");
    let _lock = crate::journal::lock_device(root)?;
    let path = root.join("actions").join(format!("{}.sqlite3", task.job));
    let mut journal = Journal::for_manual_close(&path, &task.policy)?;
    let mut response = match (close, journal.pending()?) {
        (Some(receipt), _) => {
            journal.close_by_hand(receipt)?;
            json!({"confirmed":true,"closed_by_hand":true})
        }
        (None, Some((receipt, action))) => json!({"pending":{"receipt":receipt,"action":action}}),
        (None, None) => json!({"settled_count":journal.sequence()?}),
    };
    response["job"] = task.job.into();
    response["policy"] = serde_json::to_value(task.policy)?;
    response["usage"] = serde_json::to_value(journal.usage()?)?;
    response["sent"] = false.into();
    Ok(response)
}

pub fn run(
    yaml: &Path,
    token: Option<&str>,
    limit: u8,
    check_result: bool,
    relocation: Option<&str>,
) -> Result<serde_json::Value> {
    ensure!(
        relocation.is_none() || check_result,
        "移動後の結果は照合専用です"
    );
    ensure!(
        !check_result || (limit == 1 && token.is_none()),
        "結果照合と実行指定は併用できません"
    );
    ensure!((1..=100).contains(&limit), "実行上限は1〜100回です");
    let data = std::fs::read(yaml)?;
    let task = Task::parse(&data)?;
    let root = Path::new(".local");
    crate::preflight::dependencies(root, Default::default())?;
    let _lock = crate::journal::lock_device(root)?;
    let mut reader = task.reader(yaml)?;
    let pin = reader.pin(&data)?;
    let folder = root.join("actions");
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{}.sqlite3", task.job));
    Journal::require_settled_siblings(&path)?;
    let create = (!path.try_exists()?).then_some(path.as_path());
    let mut journal = if create.is_some() {
        Journal::memory(&task.policy)?
    } else {
        Journal::live(&path, &task.policy, &pin)?
    };
    let prior_pending = journal.pending()?.is_some();
    // Old jobs cannot edit a pinned profile without losing their ledger binding.
    // Reading always disables advance on refund panels, even for these jobs.
    if !check_result && !prior_pending && journal.sequence()? == 0 {
        reader.validate_result_advances()?;
    }
    if check_result && !prior_pending {
        ensure!(relocation.is_none(), "未確定の記録なし");
        return Ok(
            serde_json::json!({"settled_count":journal.sequence()?,"job":task.job,"policy":task.policy,"usage":journal.usage()?,"sent":false}),
        );
    }
    let usage = journal.usage()?;
    reader.remaining_gifts(&journal.policy, &usage);
    reader.material_budget(&journal.policy, &usage);
    let mut mirror = Mirror::open(token.is_some() && !prior_pending)?;
    let stop = mirror.cancel.clone();
    ctrlc::set_handler(move || stop.store(true, Ordering::SeqCst))?;
    if check_result {
        return reconcile(
            &mut mirror,
            &mut reader,
            &mut journal,
            &task.job,
            relocation,
        );
    }
    let start = journal.sequence()?;
    if task.record_screen && token.is_some() {
        reader.movie = Some(crate::session::recording::ScreenMovie::full_run(root));
    }
    let outcome = step(
        &mut mirror,
        &mut reader,
        &mut journal,
        &pin,
        token,
        limit,
        create,
    );
    // Keep the clip of a stopped operation too. It explains the stop.
    if let Some(movie) = reader.movie.take() {
        movie.report(root);
    }
    let mut response = outcome.map_err(|err| {
        if token.is_some()
            && limit > 1
            && let (Ok(total), Ok(pending)) = (journal.sequence(), journal.pending())
        {
            let n = total - start - i64::from(pending.is_some() && !prior_pending);
            err.context(format!(
                "今回の確定 {n}回、未確定 {}回",
                u8::from(pending.is_some())
            ))
        } else {
            err
        }
    })?;
    response["job"] = task.job.into();
    response["policy"] = serde_json::to_value(task.policy)?;
    response["usage"] = serde_json::to_value(journal.usage()?)?;
    Ok(response)
}

#[test]
fn panel_gestures_use_one_scale_and_never_enter_extra_capture_rows() {
    let mapping = Geometry {
        pixels: [1736, 900],
        points_size: [868, 440],
        rect: [0, 0, 1736, 900],
        ..Default::default()
    };
    let tap = panel_tap(&mapping, [231., 800.], Some(531.)).unwrap();
    assert_eq!(tap.point, [115.5, 400.]);
    assert_eq!(tap.to_y, Some(265.5));
    assert!(panel_tap(&mapping, [231., 880.], None).is_err());
    assert!(panel_tap(&mapping, [231., 800.], Some(880.)).is_err());
}

/// Read-only skill editor. Never opens a journal or builds an approval token.
/// Apply FGA's gold ember limits to the gift policy of the YAML on stdin.
/// The tree is edited, not matching lines, and the result is validated.
pub fn gift_limits(yaml: &Path, data: &[u8], update: &str) -> Result<serde_json::Value> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Limits {
        max_stack: u32,
        max_total: u32,
        gold_item: Option<String>,
    }
    let limits: Limits = serde_json::from_str(update).context("受取上限の指定が不正です")?;
    ensure!(
        limits.max_stack > 0 && limits.max_total > 0,
        "受取上限は1以上で指定してください"
    );
    let task = Task::parse(data)?;
    let Policy::Gifts(plan) = &task.policy else {
        bail!("プレゼント受取（mode: gifts）の設定を選んでください")
    };
    let mut doc: serde_yaml_ng::Value = serde_yaml_ng::from_slice(data)?;
    let (stack, total) = (
        serde_yaml_ng::to_value(limits.max_stack)?,
        serde_yaml_ng::to_value(limits.max_total)?,
    );
    let item = if let Some(items) = &plan.items {
        let gold = limits.gold_item.context(
            "複数品目の受取では、本家の金種火の上限を反映する品目を gold_item で指定してください",
        )?;
        let index = items
            .iter()
            .position(|rule| rule.item == gold)
            .with_context(|| {
                format!("本家の金種火の上限を反映する items の {gold} がありません")
            })?;
        let rule = doc["policy"]["items"]
            .get_mut(index)
            .and_then(serde_yaml_ng::Value::as_mapping_mut)
            .context("items の形式が不正です")?;
        rule.insert("max_stack".into(), stack);
        rule.insert("max_total".into(), total);
        gold
    } else {
        let policy = doc["policy"]
            .as_mapping_mut()
            .context("policy の形式が不正です")?;
        policy.insert("max_stack".into(), stack);
        policy.insert("max_total".into(), total);
        plan.item
            .clone()
            .context("受取には item と max_stack が必要です")?
    };
    ensure!(
        task.profile.gift_items().contains(&item),
        "{item} の手本が受取一覧の行に登録されていません。本家の金種火の上限を反映できません"
    );
    let draft = serde_yaml_ng::to_string(&doc)?;
    ensure!(
        serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&draft)? == doc,
        "上限以外の設定が変わるため中止しました"
    );
    validate(yaml, draft.as_bytes())?;
    let changed = Task::parse(draft.as_bytes())?.policy != task.policy;
    Ok(serde_json::json!({"yaml": draft, "changed": changed, "item": item}))
}

pub fn skill_editor(yaml: &Path, data: &[u8], update: Option<&str>) -> Result<serde_json::Value> {
    use serde_json::json;
    let task = Task::parse(data)?;
    let Policy::SkillUpgrade {
        servant,
        skill_goals,
        ..
    } = &task.policy
    else {
        bail!("skill_upgrade の設定を選んでください")
    };
    if let Some(update) = update {
        let raw: serde_yaml_ng::Value = serde_yaml_ng::from_str(update)?;
        let goals: std::collections::BTreeMap<u8, u32> = serde_json::from_str(update)?;
        ensure!(
            raw.as_mapping()
                .is_some_and(|items| items.len() == goals.len()
                    && items
                        .keys()
                        .all(|key| matches!(key.as_str(), Some("1" | "2" | "3")))),
            "スキル枠の指定が不正です"
        );
        ensure!(
            goals.keys().eq(skill_goals.keys()),
            "登録済みのスキル枠だけを指定してください"
        );
        let mut doc: serde_yaml_ng::Value = serde_yaml_ng::from_slice(data)?;
        doc["policy"]["skill_goals"] = serde_yaml_ng::to_value(goals)?;
        let draft = serde_yaml_ng::to_string(&doc)?;
        ensure!(
            serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&draft)? == doc,
            "目標以外の設定が変わるため中止しました"
        );
        validate(yaml, draft.as_bytes())?;
        return Ok(json!({"yaml":draft}));
    }
    let mut reader = task.reader(yaml)?;
    reader.pin(data)?;
    // Show locked and already-capped levels even when the actual job must
    // stop there. The modified policy stays local to this read-only reader.
    let mut inspection = task.policy.clone();
    if let Policy::SkillUpgrade {
        skip_locked_skills,
        skip_material_shortages,
        ..
    } = &mut inspection
    {
        *skip_locked_skills = true;
        *skip_material_shortages = true;
    }
    reader.material_budget(&inspection, &Usage::default());
    let root = Path::new(".local");
    crate::preflight::dependencies(root, Default::default())?;
    let _lock = crate::journal::lock_device(root)?;
    let mut mirror = Mirror::open(false)?;
    let first = Sample::read(mirror.next()?, &mut reader)?;
    let second = Sample::read(mirror.next()?, &mut reader)?;
    first.recheck(&second)?;
    let (Screen::OpenSkill {
        levels,
        locked_skills,
        ..
    }
    | Screen::SkillMenuArrived {
        levels,
        locked_skills,
        ..
    }) = first.panel.checked()?
    else {
        bail!("選択したサーヴァントのスキル一覧を表示してください")
    };
    Ok(json!({"servant":servant,"levels":levels,"locked":locked_skills,"goals":skill_goals}))
}
