//! Local-only MCP transport. A screenshot and an action must share the same mapping.
use crate::{
    Intent,
    mash::*,
    vision::{Frame, Observation},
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
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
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
impl Geometry {
    pub fn parse(status: &str, summary: &str, window: u32) -> Result<Self> {
        ensure!(
            window > 0 && !status.contains("Paused by the owner"),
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
        let (px, rest) = summary
            .strip_prefix("Screenshot: ")
            .and_then(|s| s.split_once(" px showing the whole "))
            .context("unexpected screenshot")?;
        ensure!(rest.starts_with(&format!("{size} pt window ")), "寸法変更");
        let pixels = pair(px)?;
        Ok(Self {
            window,
            origin: [a.parse()?, b.parse()?],
            points_size: pair(size)?,
            pixels,
            rect: [0, 0, pixels[0], pixels[1]],
        })
    }
    pub fn points(&self, xy: [f64; 2]) -> Result<[u32; 2]> {
        let mut out = [0; 2];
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
            out[i] = ((offset as f64 + xy[i] * length as f64) * self.points_size[i] as f64
                / self.pixels[i] as f64)
                .round() as u32;
            ensure!(out[i] < self.points_size[i], "outside window");
        }
        Ok(out)
    }
}
pub struct CheckedIntent {
    method: &'static str,
    args: Value,
    geometry: Geometry,
}
impl CheckedIntent {
    pub fn deliver(self, once: impl FnOnce(&str, Value) -> Result<()>) -> Result<()> {
        once(self.method, self.args)
    }

    pub fn method(&self) -> &str {
        self.method
    }
    pub fn arguments(&self) -> &Value {
        &self.args
    }
}
pub fn guard(before: &Observation, now: &Observation, intent: Intent) -> Result<CheckedIntent> {
    ensure!(now.id > before.id, "stale frame");
    let mut prev = before.clone();
    prev.id = now.id;
    ensure!(
        prev == *now && now.geometry.window != 0,
        "直前の画面・候補・寸法が変わりました"
    );
    use Intent::*;
    let g = now.geometry.clone();
    let pt = match (now.screen.as_str(), intent) {
        ("support", Pick(i)) => Point(0.4, now.rows.get(i).context("support")?.y),
        ("support", CasterTab) if now.caster_tab == Some(false) => SUPPORT_TAB_CASTER,
        ("support", Scroll) => {
            let [x, y] = g.points([0.48, 0.81])?;
            let [tx, ty] = g.points([0.48, 0.39])?;
            return Ok(CheckedIntent {
                method: "swipe",
                geometry: g,
                args: json!({"from_x":x,"from_y":y,"to_x":tx,"to_y":ty,"duration_ms":470,"expect_change":true}),
            });
        }
        ("support", Refresh) if now.refresh_ready => SUPPORT_REFRESH_BUTTON,
        ("refresh_confirm", RefreshConfirm) => SUPPORT_REFRESH_CONFIRM_BUTTON,
        ("party", Start) if now.party_ok => Point(0.91, 0.93),
        ("battle", Skill(s, k)) => {
            skill_position(Some(&format!("servant_{s}")), Some(&format!("skill_{k}")))
                .context("skill")?
        }
        ("target", Target(s)) => {
            skill_target_position(Some(&format!("servant_{s}"))).context("target")?
        }
        ("battle", Attack) => ATTACK_BUTTON,
        ("cards", Card(n @ 1..=5)) => COMMAND_CARDS[n as usize - 1],
        ("cards", Np(n @ 1..=3)) if now.nps.contains(&n) => NOBLE_PHANTASMS[n as usize - 1],
        ("win", Bond) => BATTLE_RESULT_BOND_NEXT,
        ("exp", Exp) => BATTLE_RESULT_EXP_NEXT,
        ("loot", Loot) => BATTLE_RESULT_LOOT_NEXT,
        ("friend_request", SkipFriend) => BATTLE_RESULT_FRIEND_SKIP,
        ("repeat", Repeat) => BATTLE_RESULT_CONTINUE_REPEAT,
        ("refill", Apple(kind)) => {
            let [x, y] = now.items[&kind];
            Point(x, y)
        }
        ("confirm", Confirm(kind)) if now.quantity == Some(1) && now.selected == Some(kind) => {
            let [x, y] = now.confirm_at.context("確認ボタン不明")?;
            Point(x, y)
        }
        _ => bail!("操作と画面が一致しません"),
    };
    let [x, y] = g.points([pt.0, pt.1])?;
    Ok(CheckedIntent {
        method: "tap",
        geometry: g,
        args: json!({"x":x,"y":y}),
    })
}

pub struct Mirror {
    child: Child,
    rx: Receiver<String>,
    seq: u64,
    allow_input: bool,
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
        let mut child = Command::new(".local/upstream/mirror/.build/release/mirroir-mcp")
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
            child,
            rx,
            seq: 0,
            allow_input,
        };
        m.request("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"fgo","version":"0.1.0"}}))?;
        writeln!(
            m.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )?;
        Ok(m)
    }
    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.seq += 1;
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","id":self.seq,"method":method,"params":params})
        )?;
        loop {
            let v: Value = serde_json::from_str(&self.rx.recv_timeout(Duration::from_secs(15))?)?;
            if v.get("method").is_some() && v.get("id").is_none() {
                continue;
            }
            ensure!(
                v["id"] == self.seq && v["result"].is_object() && v["result"]["isError"] != true,
                "MCP {method} 失敗。接続または権限を確認してください"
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
    fn status(&mut self) -> Result<(String, u32)> {
        let status = self.tool("status", json!({}))?;
        let id = Command::new(".local/window-id").output()?;
        ensure!(
            id.status.success(),
            "ミラーリングウインドウを特定できません"
        );
        Ok((
            status[0]["text"].as_str().context("status")?.into(),
            std::str::from_utf8(&id.stdout)?.trim().parse()?,
        ))
    }
    pub fn capture(&mut self) -> Result<Frame> {
        let (status, window) = self.status()?;
        let content = self.tool("screenshot", json!({}))?;
        let geometry = Geometry::parse(
            &status,
            content[0]["text"].as_str().context("geometry")?,
            window,
        )?;
        ensure!(content[1]["mimeType"] == "image/png", "PNG missing");
        Ok(Frame {
            id: self.seq,
            png: STANDARD.decode(content[1]["data"].as_str().context("no image")?)?,
            geometry,
        })
    }
    pub fn send(&mut self, approved: CheckedIntent) -> Result<()> {
        self.send_unless_cancelled(approved, &std::sync::atomic::AtomicBool::new(false))
    }
    pub fn send_unless_cancelled(
        &mut self,
        approved: CheckedIntent,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<()> {
        let (status, id) = self.status()?;
        let g = &approved.geometry;
        let summary = format!(
            "Screenshot: {}x{} px showing the whole {}x{} pt window ",
            g.pixels[0], g.pixels[1], g.points_size[0], g.points_size[1]
        );
        let live = Geometry::parse(&status, &summary, id)?;
        ensure!(
            live.window == g.window && live.origin == g.origin,
            "window changed"
        );
        ensure!(
            !cancel.load(std::sync::atomic::Ordering::SeqCst),
            "手動停止"
        );
        approved.deliver(|method, args| self.tool(method, args).map(|_| ()))
    }
}
impl Drop for Mirror {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
