//! Never open the mirror until both the ignored test and the prompt are opted into.
use anyhow::{Result, ensure};
use fgo::{
    Intent,
    catalog::Catalog,
    mirror::{Mirror, guard},
    vision::{Observation, Vision},
};
use std::{io::IsTerminal, time::Duration};

fn permission(tty: bool, line: &str) -> bool {
    tty && line.trim() == "術に切替とスクロールを許可"
}

#[test]
fn refuses_unattended_input() {
    assert!(!permission(false, "術に切替とスクロールを許可"));
    assert!(!permission(true, ""));
    assert!(!permission(true, "yes"));
    let mut o = Observation {
        id: 1,
        screen: "support".into(),
        ..Default::default()
    };
    o.geometry.window = 1;
    let mut now = o.clone();
    now.id = 2;
    assert!(guard(&o, &now, Intent::CasterTab).is_err());
}

#[test]
#[ignore = "Requires a human, two calibrated Caster tab crops, and explicit consent"]
fn safe_gestures() -> Result<()> {
    let stdin = std::io::stdin();
    ensure!(stdin.is_terminal(), "対話端末が必要です");
    println!(
        "日本版のサポート選択で術以外を表示してください。術タブを1回タップし、一覧を1回スクロールします。許可する場合のみ「術に切替とスクロールを許可」と入力"
    );
    let mut line = String::new();
    stdin.read_line(&mut line)?;
    ensure!(permission(true, &line), "許可なし");
    let mut m = Mirror::open(true)?;
    let mut v = Vision::open()?;
    let cat = Catalog {
        templates: ".local/templates".into(),
        ..Default::default()
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let read = |m: &mut Mirror, v: &mut Vision| -> Result<Observation> {
        let o = v.observe(&m.capture()?, &cat)?;
        ensure!(o.screen == "support" && !o.rows.is_empty(), "対象外");
        Ok(o)
    };
    let before = read(&mut m, &mut v)?;
    let check = read(&mut m, &mut v)?;
    m.send(
        guard(&before, &check, Intent::CasterTab)?,
        &mut v,
        &cat,
        &cancel,
    )?;
    std::thread::sleep(Duration::from_secs(2));
    let after = read(&mut m, &mut v)?;
    let filter_changed = after.caster_tab == Some(true) && after.geometry == before.geometry;
    ensure!(filter_changed && !after.end, "術への切替未確認または末尾");
    let check = read(&mut m, &mut v)?;
    m.send(
        guard(&after, &check, Intent::Scroll)?,
        &mut v,
        &cat,
        &cancel,
    )?;
    std::thread::sleep(Duration::from_secs(2));
    let end = read(&mut m, &mut v)?;
    let stable = read(&mut m, &mut v)?;
    let list_moved = end.rows != after.rows
        && end.rows == stable.rows
        && end.geometry == after.geometry
        && end.caster_tab == Some(true);
    assert!(filter_changed && list_moved);
    Ok(())
}
