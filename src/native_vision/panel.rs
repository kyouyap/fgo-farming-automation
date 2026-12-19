//! Read a calibrated confirmation panel. A partial reading can be inspected but
//! never authorizes an action. Every scalar comes from a positive visual match.
mod debug_regions;
pub use debug_regions::{debug_regions, live_regions};
mod enhancement;
mod gifts;
mod materials;
mod picker;
mod skills;
use super::{Pixels, Rect, Template, ocr};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    fs::File,
    io::Cursor,
    path::{Path, PathBuf},
};

fn wait_secs<'de, D: serde::Deserializer<'de>>(source: D) -> std::result::Result<u8, D::Error> {
    let secs = u8::deserialize(source)?;
    if secs > 120 {
        return Err(serde::de::Error::custom("result_wait_secs: 0〜120"));
    }
    Ok(secs)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    #[serde(default)]
    gestures: crate::config::GestureWait,
    /// Keep reading for a result this long after the usual attempts (0-120).
    #[serde(default, deserialize_with = "wait_secs")]
    result_wait_secs: u8,
    size: [usize; 2],
    mirror_canvas: Option<crate::config::MirrorCanvas>,
    panels: Vec<Panel>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Panel {
    screen: String,
    title: Mark,
    button: Mark,
    #[serde(default)]
    advance: bool,
    #[serde(default)]
    reject: Vec<Mark>,
    #[serde(default)]
    gift_rows: Vec<gifts::RowSpec>,
    #[serde(default)]
    skill_rows: Vec<skills::SkillRow>,
    #[serde(default)]
    receive_button: Option<Mark>,
    #[serde(default)]
    scroll: Option<gifts::ScrollSpec>,
    #[serde(default)]
    end_mark: Option<Mark>,
    #[serde(default)]
    candidates: Vec<picker::Candidate>,
    material_page: Option<picker::MaterialPage>,
    #[serde(default)]
    selection_done: Option<Mark>,
    #[serde(default)]
    material_slots: Vec<[usize; 4]>,
    fields: BTreeMap<String, Field>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mark {
    image: PathBuf,
    rect: [usize; 4],
}
#[derive(Deserialize)]
struct Choice {
    #[serde(flatten)]
    mark: Mark,
    value: Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Field {
    Digits([usize; 4]),
    Choices(Vec<Choice>),
    Group(BTreeMap<String, Field>),
    Rows(Vec<BTreeMap<String, Field>>),
}

// Positions are stored in half-units of the registered panel until dispatch.
// Keeping integers here also makes approval and recheck comparisons exact.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct PanelTarget {
    reference: [usize; 2],
    viewport: [usize; 4],
    center2: [usize; 2],
    swipe_end2: Option<usize>,
}
impl PanelTarget {
    pub(crate) fn crop(&self) -> [u32; 4] {
        self.viewport.map(|n| n as u32)
    }

    pub(crate) fn pixels(&self) -> ([f64; 2], Option<f64>) {
        let [left, top, width, height] = self.viewport;
        let [w, h] = self.reference;
        let [x, y] = self.center2;
        let vertical = |n: usize| top as f64 + (n * height) as f64 / (2 * h) as f64;
        (
            [
                left as f64 + (x * width) as f64 / (2 * w) as f64,
                vertical(y),
            ],
            self.swipe_end2.map(vertical),
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Reading {
    gift_page: gifts::Page,
    pub(crate) target: PanelTarget,
    pub fields: Value,
    pub(crate) advance: bool,
    pub size: [usize; 2],
}

#[derive(Debug)]
pub(crate) struct NoPanel(&'static str);

impl std::fmt::Display for NoPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for NoPanel {}

enum Purpose {
    Identify,
    PlanAction,
}

pub struct Reader<'a> {
    profile: &'a Profile,
    root: &'a Path,
    gifts: Option<gifts::Limits>,
    material_plan: Option<(crate::actions::Policy, crate::actions::Usage)>,
    ember_selection: bool,
    samples: BTreeMap<PathBuf, Pixels>,
    pub(crate) movie: Option<crate::session::recording::ScreenMovie>,
}

impl Mark {
    fn matches(&self, reader: &mut Reader, image: &Pixels) -> Result<bool> {
        let t = self.template(reader, [image.width, image.height])?;
        let [x, y, w, h] = self.rect;
        Ok(t.locate(image, Rect(x, y, w, h), 0.97).is_some())
    }
    fn template(&self, reader: &mut Reader, size: [usize; 2]) -> Result<Template> {
        let [x, y, w, h] = self.rect;
        let area = Rect(x, y, w, h);
        let (right, bottom) = area.end();
        ensure!(
            w >= 8 && h >= 8 && right <= size[0] && bottom <= size[1],
            "invalid template region"
        );
        let path = reader.root.join(&self.image);
        let sample = match reader.samples.entry(path.clone()) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => entry.insert(Pixels::read(
                File::open(&path).with_context(|| path.display().to_string())?,
            )?),
        };
        let crop = if [sample.width, sample.height] == [w, h] {
            sample.patch(Rect(0, 0, w, h)).context("empty crop")?
        } else {
            ensure!(
                [sample.width, sample.height] == size,
                "reference size mismatch"
            );
            sample.patch(area).context("invalid reference region")?
        };
        Template::new(&crop).context("blank template")
    }
}
impl Field {
    fn accepts(&self, expected: &Value) -> bool {
        match self {
            Self::Digits(_) => expected.is_u64(),
            Self::Choices(items) => items.iter().any(|item| &item.value == expected),
            Self::Group(fields) => expected.as_object().is_some_and(|object| {
                object.len() == fields.len()
                    && object
                        .iter()
                        .all(|(name, v)| fields.get(name).is_some_and(|f| f.accepts(v)))
            }),
            Self::Rows(rows) => expected.as_array().is_some_and(|items| {
                rows.len() == items.len()
                    && rows.iter().zip(items).all(|(row, item)| {
                        item.as_object().is_some_and(|obj| {
                            obj.len() == row.len()
                                && obj
                                    .iter()
                                    .all(|(k, v)| row.get(k).is_some_and(|field| field.accepts(v)))
                        })
                    })
            }),
        }
    }
}

fn expected_result(screen: &crate::actions::Screen) -> Option<Value> {
    use crate::actions::Screen::*;
    use serde_json::json;
    Some(match screen {
        DailyFree {
            pool,
            draws,
            free: true,
            ..
        } => json!({"screen":"daily_free_result","pool":pool,"draws":draws,"claimed":true}),
        FriendPoints {
            pool, points, cost, ..
        } => {
            json!({"screen":"friend_points_result","pool":pool,"points":points.checked_sub(*cost)?})
        }
        Lottery {
            event,
            box_number,
            currency,
            cost,
            ..
        } => {
            json!({"screen":"lottery_result","event":event,"box_number":box_number,"currency":currency.checked_sub(*cost)?})
        }
        Reset {
            event, box_number, ..
        } => json!({"screen":"reset_result","event":event,"box_number":box_number.checked_add(1)?}),
        SelectGift {
            gift,
            previous_gifts,
            ..
        }
        | ReceiveGift {
            gift,
            previous_gifts,
            ..
        } if !previous_gifts.is_empty() => {
            let rows: Vec<_> = previous_gifts.iter().chain(std::iter::once(gift)).collect();
            json!({"screen":"gift_result","row_count":rows.len(),"rows":rows})
        }
        Gift {
            item,
            quantity,
            row,
            ..
        }
        | SelectGift {
            gift:
                crate::actions::GiftRow {
                    item,
                    quantity,
                    row,
                },
            ..
        }
        | ReceiveGift {
            gift:
                crate::actions::GiftRow {
                    item,
                    quantity,
                    row,
                },
            ..
        } => json!({"screen":"gift_result","item":item,"quantity":quantity,"row":row}),
        Redirect {
            target,
            current,
            level_cap,
            stage,
            destination,
        } => {
            json!({"screen":"redirect_result","target":target,"level":current,"level_cap":level_cap,"stage":stage,"destination":destination})
        }
        Ascend {
            target,
            current,
            stage,
            next_cap,
            qp,
            cost,
            ..
        } => {
            json!({"screen":"ascend_result","target":target,"level":current,"level_cap":next_cap,"stage":stage.checked_add(1)?,"qp":qp.checked_sub(*cost)?})
        }
        Enhance {
            current,
            ce_bomb,
            exp,
            target,
            after,
            qp,
            cost,
            ..
        } => {
            let mut proof = json!({"screen":"enhance_result","target":target,"level":after,"qp":qp.checked_sub(*cost)?});
            if let Some(bomb) = ce_bomb {
                if let Some(slot) = &bomb.base_slot {
                    proof["base_slot"] = slot.clone().into();
                }
                proof["base_rarity"] = bomb.base_rarity.into();
            }
            if current == after {
                let progress = exp.as_ref()?;
                proof["remaining_exp"] = progress.remaining.checked_sub(progress.gain)?.into();
            }
            proof
        }
        _ => return None,
    })
}

fn amount(text: &str) -> Option<u32> {
    let mut groups = text.split(',');
    let first = groups.next()?;
    if first.is_empty()
        || (first.len() > 1 && first.starts_with('0'))
        || text.contains(',') && first.len() > 3
    {
        return None;
    }
    if !groups.all(|s| s.len() == 3) || !text.bytes().all(|b| b.is_ascii_digit() || b == b',') {
        return None;
    }
    text.replace(',', "").parse().ok()
}
impl Choice {
    fn matches(&self, reader: &mut Reader, image: &Pixels) -> Result<bool> {
        ensure!(
            self.value.is_boolean() || self.value.is_string() || self.value.is_u64(),
            "invalid choice"
        );
        self.mark.matches(reader, image)
    }
}

fn read_field(reader: &mut Reader, image: &Pixels, field: &Field, key: &str) -> Result<Value> {
    Ok(match field {
        Field::Digits([x, y, w, h]) => {
            let strip = image
                .patch(Rect(*x, *y, *w, *h))
                .context("invalid digit region")?;
            ocr::concordant(&strip, &[1, 2, 3], amount).map_or(Value::Null, Value::from)
        }
        Field::Choices(choices) => {
            let mut result = Value::Null;
            for choice in choices {
                if choice.matches(reader, image)? {
                    ensure!(result.is_null(), "ambiguous {key}");
                    result = choice.value.clone();
                }
            }
            result
        }
        Field::Group(children) => fields(reader, image, children)?,
        Field::Rows(rows) => Value::Array(
            rows.iter()
                .map(|row| fields(reader, image, row))
                .collect::<Result<_>>()?,
        ),
    })
}
fn fields(reader: &mut Reader, image: &Pixels, spec: &BTreeMap<String, Field>) -> Result<Value> {
    let mut result = Map::new();
    for (key, field) in spec {
        let value = read_field(reader, image, field, key)?;
        result.insert(key.clone(), value);
    }
    Ok(Value::Object(result))
}
impl Profile {
    /// Item names registered on gift rows, or on the single-row gift panel.
    pub(crate) fn gift_items(&self) -> std::collections::BTreeSet<String> {
        let rows = self
            .panels
            .iter()
            .flat_map(|panel| panel.gift_rows.iter().map(gifts::RowSpec::fields))
            .chain(
                self.panels
                    .iter()
                    .filter(|panel| panel.screen == "gift")
                    .map(|panel| &panel.fields),
            );
        rows.filter_map(|fields| match fields.get("item") {
            Some(Field::Choices(choices)) => Some(choices),
            _ => None,
        })
        .flatten()
        .filter_map(|choice| choice.value.as_str().map(str::to_owned))
        .collect()
    }

    fn viewport(&self, size: [usize; 2]) -> Result<Rect> {
        let [w, h] = self.size;
        ensure!(
            (320..=4096).contains(&w) && (180..=2304).contains(&h),
            "panel geometry mismatch"
        );
        let [a, b] = size;
        let Some(canvas) = self.mirror_canvas else {
            ensure!(w * b == h * a, NoPanel("panel geometry mismatch"));
            return Ok(Rect(0, 0, a, b));
        };
        ensure!(
            canvas.crop[2..] == [w as u32, h as u32],
            "profile.size と切り出し範囲の寸法が一致しません"
        );
        let [left, top, width, height] = canvas
            .resolve_window([a.try_into()?, b.try_into()?])
            .map_err(|_| NoPanel("panel viewport mismatch"))?
            .map(|n| n as usize);
        ensure!(
            width >= 320 && height >= 180 && (width * h).abs_diff(height * w) <= w,
            NoPanel("panel scale mismatch")
        );
        Ok(Rect(left, top, width, height))
    }

    pub fn reader<'a>(&'a self, root: &'a Path) -> Reader<'a> {
        Reader {
            profile: self,
            root,
            samples: BTreeMap::new(),
            gifts: None,
            material_plan: None,
            ember_selection: false,
            movie: None,
        }
    }
}
impl Panel {
    fn validate_reset_draw(&self) -> Result<()> {
        let Some(draw) = self.fields.get("next_draw") else {
            return Ok(());
        };
        let required = ["draws", "currency", "cost", "gift_slots"];
        let Field::Group(draw) = draw else {
            anyhow::bail!("箱切替後の抽選条件は next_draw: !group で登録してください");
        };
        ensure!(
            matches!(self.screen.as_str(), "reset" | "reset_ready")
                && draw.len() == required.len()
                && required.iter().all(|key| draw.contains_key(*key)),
            "箱切替の next_draw には draws・currency・cost・gift_slots が必要です"
        );
        let mut occupied = vec![
            materials::rect(self.title.rect),
            materials::rect(self.button.rect),
        ];
        for (name, field) in &self.fields {
            if name != "next_draw" {
                occupied.extend(materials::field_rects(field)?);
            }
        }
        for field in draw.values() {
            occupied.extend(materials::independent_count(
                field,
                &occupied,
                "箱切替後の抽選回数・消費・残高・空き枠には別々の画像範囲が必要です",
            )?);
        }
        Ok(())
    }
}

impl Reader<'_> {
    /// How long a result may stay hidden behind an animation.
    pub(crate) fn result_wait(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.profile.result_wait_secs.into())
    }

    pub(crate) fn gesture_delay(&self, swipe: bool) -> std::time::Duration {
        std::time::Duration::from_millis(self.profile.gestures.milliseconds(swipe).into())
    }

    // Pin every mark, including those on yet unseen result panels.
    pub(crate) fn pin(&mut self, yaml: &[u8]) -> Result<String> {
        use sha2::{Digest, Sha256};
        fn collect<'a>(
            fields: &'a BTreeMap<String, Field>,
            out: &mut Vec<&'a Mark>,
            size: [usize; 2],
        ) -> Result<()> {
            for field in fields.values() {
                match field {
                    Field::Choices(items) => {
                        ensure!(
                            !items.is_empty()
                                && items.iter().all(|item| item.value.is_boolean()
                                    || item.value.is_string()
                                    || item.value.is_u64()),
                            "invalid choices"
                        );
                        out.extend(items.iter().map(|choice| &choice.mark));
                    }
                    Field::Group(group) => collect(group, out, size)?,
                    Field::Rows(rows) => {
                        for row in rows {
                            collect(row, out, size)?
                        }
                    }
                    Field::Digits([x, y, w, h]) => {
                        ensure!(
                            *w > 0
                                && *h > 0
                                && x.saturating_add(*w) <= size[0]
                                && y.saturating_add(*h) <= size[1],
                            "invalid digit region"
                        );
                    }
                }
            }
            Ok(())
        }
        let size = self.profile.size;
        if let Some(canvas) = self.profile.mirror_canvas {
            self.profile.viewport(canvas.window.map(|n| n as usize))?;
        }
        self.validate_material_pages()?;
        let mut marks = vec![];
        let multi_pick = matches!(
            self.material_plan.as_ref(),
            Some((
                crate::actions::Policy::Enhance {
                    max_pick_materials: Some(_),
                    ..
                },
                _
            ))
        );
        for panel in &self.profile.panels {
            marks.extend([&panel.title, &panel.button]);
            marks.extend(&panel.reject);
            ensure!(
                panel.title.rect != panel.button.rect
                    && !panel.fields.contains_key("screen")
                    && (!panel.advance || panel.screen.ends_with("_result")),
                "invalid panel"
            );
            panel.validate_skill_menu(&mut marks, size)?;
            panel.validate_rows(
                &mut marks,
                size,
                self.gifts
                    .as_ref()
                    .is_some_and(|limits| limits.plan.select_gifts),
            )?;
            let select_ce_base = self
                .material_plan
                .as_ref()
                .is_some_and(|(policy, _)| policy.selects_ce_base());
            panel.validate_candidates(&mut marks, size, multi_pick, select_ce_base)?;
            panel.validate_material_slots(size)?;
            panel.validate_gift_result(size)?;
            panel.validate_enhancement_result()?;
            panel.validate_reset_draw()?;
            panel.validate_ascension_return()?;
            panel.validate_ember_panel(self.ember_selection)?;
            collect(&panel.fields, &mut marks, size)?;
        }
        let mut hash = Sha256::new().chain_update(Sha256::digest(yaml));
        for mark in marks {
            let path = self.root.join(&mark.image);
            if let std::collections::btree_map::Entry::Vacant(entry) =
                self.samples.entry(path.clone())
            {
                let bytes = std::fs::read(&path)?;
                hash.update(Sha256::digest(&bytes));
                entry.insert(Pixels::read(Cursor::new(bytes))?);
            }
            mark.template(self, size)?;
        }
        Ok(format!("{:x}", hash.finalize()))
    }
    pub(crate) fn validate_skill_profile(&self, policy: &crate::actions::Policy) -> Result<()> {
        use materials::{overlaps, rect, scalar_rects};
        use std::collections::BTreeSet;
        let crate::actions::Policy::SkillUpgrade {
            servant,
            skill_goals,
            skip_material_shortages,
            skip_locked_skills,
            ..
        } = policy
        else {
            return Ok(());
        };
        if *skip_locked_skills {
            ensure!(
                self.has_skill_menu(servant, skill_goals),
                "未解放枠を見送るには対象のスキル一覧を登録してください"
            );
        }
        if *skip_material_shortages {
            ensure!(
                self.has_skill_menu(servant, skill_goals)
                    && self.profile.panels.iter().any(|p| {
                        p.screen == "skip_skill_shortage"
                            && p.fields
                                .get("servant")
                                .is_some_and(|f| f.accepts(&Value::from(servant.as_str())))
                            && skill_goals.keys().any(|&slot| {
                                p.fields
                                    .get("slot")
                                    .is_some_and(|f| f.accepts(&Value::from(slot)))
                            })
                    }),
                "素材不足時に進むには、対象のスキル一覧と素材不足画面を登録してください"
            );
        }
        let mut confirmations = BTreeSet::new();
        let mut results = BTreeSet::new();
        for panel in &self.profile.panels {
            let names: &[_] = match panel.screen.as_str() {
                "enhance" | "enhance_ready" => &[
                    "current",
                    "after",
                    "level_cap",
                    "qp",
                    "cost",
                    "selected_total",
                ],
                "enhance_result" => &["level", "qp"],
                _ => continue,
            };
            let Some(Field::Group(target)) = panel.fields.get("target") else {
                continue;
            };
            if !target
                .get("kind")
                .is_some_and(|kind| kind.accepts(&Value::from("skill")))
            {
                continue;
            }
            let id = target
                .get("id")
                .context("スキル強化のサーヴァント識別子が未登録です")?;
            let slot = target.get("slot").context("スキル枠の番号が未登録です")?;
            let applicable = skill_goals
                .keys()
                .copied()
                .filter(|&number| {
                    id.accepts(&Value::from(servant.as_str())) && slot.accepts(&Value::from(number))
                })
                .collect::<Vec<_>>();
            if applicable.is_empty() {
                continue;
            }
            let mut occupied = vec![rect(panel.title.rect), rect(panel.button.rect)];
            let mut evidence = target.values().collect::<Vec<_>>();
            for name in names {
                evidence.push(
                    panel
                        .fields
                        .get(*name)
                        .with_context(|| format!("スキル強化の {name} が未登録です"))?,
                );
            }
            for field in evidence {
                let regions = scalar_rects(field)?;
                ensure!(
                    !regions
                        .iter()
                        .any(|&area| occupied.iter().any(|&other| overlaps(area, other))),
                    "スキル枠・対象・レベル・QPは別々の領域に登録してください"
                );
                occupied.extend(regions);
            }
            match panel.screen.as_str() {
                "enhance" => confirmations.extend(applicable),
                "enhance_result" => results.extend(applicable),
                _ => {}
            }
        }
        ensure!(
            skill_goals
                .keys()
                .all(
                    |&slot| (confirmations.contains(&slot) && results.contains(&slot))
                        || (*skip_locked_skills
                            && self.registers_locked_only(servant, skill_goals, slot))
                ),
            "目標を指定した全スキル枠の強化確認と結果の手本が必要です"
        );
        Ok(())
    }
    pub(crate) fn require_dialog(&self, before: &crate::actions::Screen) -> Result<()> {
        if let Some(tag) = exact_dialog(before) {
            let mut expected = serde_json::to_value(before)?;
            let fields = expected.as_object_mut().context("invalid screen")?;
            fields.remove("screen");
            ensure!(
                self.profile.panels.iter().any(|p| p.screen == tag
                    && p.fields.len() == fields.len()
                    && fields
                        .iter()
                        .all(|(name, v)| p.fields.get(name).is_some_and(|f| f.accepts(v)))),
                "確認画面で同じ対象と消費条件を照合できません"
            );
            return Ok(());
        }
        let expected = dialog_values(before).context("確認画面への遷移対象が不正です")?;
        ensure!(
            self.profile.panels.iter().any(|p| {
                p.screen == "friend_points"
                    && expected
                        .iter()
                        .all(|(key, value)| p.fields.get(key).is_some_and(|f| f.accepts(value)))
                    && p.fields.keys().all(|k| {
                        expected.contains_key(k) || matches!(k.as_str(), "draws" | "free_slots")
                    })
            }),
            "同じ召喚先とポイント消費を再確認できる手本がありません"
        );
        Ok(())
    }

    pub(crate) fn require_result(&self, screen: &crate::actions::Screen) -> Result<()> {
        if let crate::actions::Screen::ChooseEmbers { choice } = screen {
            if let Some(minimum) = choice.low_qp_destination() {
                ensure!(
                    self.profile
                        .panels
                        .iter()
                        .any(|panel| panel.screen == "choose_embers"
                            && panel
                                .fields
                                .get("choice")
                                .is_some_and(|field| field.accepts(&minimum))),
                    "同じ対象・必要QPを読める最小選択の手本がありません"
                );
            }
            let identity = choice.identity();
            for result_screen in ["ember_ready", "enhance"] {
                ensure!(
                    self.profile
                        .panels
                        .iter()
                        .any(|panel| panel.screen == result_screen
                            && identity.as_object().unwrap().iter().all(|(name, value)| {
                                panel
                                    .fields
                                    .get(name)
                                    .is_some_and(|field| field.accepts(value))
                            })),
                    "同じ対象・Lv・上限・QPを読める種火選択後の手本がありません"
                );
            }
            return Ok(());
        }
        if let crate::actions::Screen::OpenSkill {
            servant,
            slot,
            levels,
            ..
        } = screen
        {
            let current = levels
                .get(usize::from(slot.saturating_sub(1)))
                .and_then(|n| *n)
                .context("スキル枠不明")?;
            let target = serde_json::json!({"kind":"skill","id":servant,"slot":slot});
            ensure!(
                self.profile.panels.iter().any(|p| {
                    p.screen == "enhance"
                        && p.fields.get("target").is_some_and(|f| f.accepts(&target))
                        && p.fields
                            .get("current")
                            .is_some_and(|f| f.accepts(&current.into()))
                }),
                "指定したスキル枠の現在レベルに対応する強化確認の手本がありません"
            );
            return Ok(());
        }
        if let crate::actions::Screen::SkipSkillShortage {
            servant,
            slot,
            current,
            ..
        } = screen
        {
            ensure!(
                self.can_verify_shortage_dismissal(servant, *slot, *current),
                "素材不足を閉じた後のスキル枠と現在レベルの手本がありません"
            );
            return Ok(());
        }
        if let crate::actions::Screen::SelectCeBase { base } = screen
            && self
                .material_plan
                .as_ref()
                .is_some_and(|(policy, _)| policy.discovers_ce_bases())
        {
            use serde_json::json;
            let target = json!({"kind": "craft_essence", "id": base.item});
            for (name, fields) in [
                (
                    "open_ce_materials",
                    json!({
                        "base_slot": base.slot, "target": target, "level": base.level,
                        "rarity": base.rarity, "selected_total": 0,
                    }),
                ),
                (
                    "material_list",
                    json!({
                        "base_slot": base.slot, "target": target, "current": base.level, "selected_total": 0,
                    }),
                ),
                (
                    "enhance_result",
                    json!({
                        "base_slot": base.slot, "target": target, "base_rarity": base.rarity,
                    }),
                ),
            ] {
                ensure!(
                    self.profile.panels.iter().any(|p| p.screen == name
                        && fields.as_object().unwrap().iter().all(|(key, value)| p
                            .fields
                            .get(key)
                            .is_some_and(|field| field.accepts(value)))),
                    "選択したベース礼装の {name} を照合できる手本がありません"
                );
            }
        }
        if matches!(
            screen,
            crate::actions::Screen::SelectCeBase { .. }
                | crate::actions::Screen::OpenCeMaterials { .. }
        ) {
            for name in ["open_ce_materials", "material_list", "enhance_result"] {
                ensure!(
                    self.profile.panels.iter().any(|p| p.screen == name),
                    "礼装の選択・素材一覧・強化結果の手本が必要です"
                );
            }
            return Ok(());
        }
        if matches!(
            screen,
            crate::actions::Screen::PickMaterial { .. }
                | crate::actions::Screen::SelectMaterial { .. }
                | crate::actions::Screen::ReviewMaterials { .. }
                | crate::actions::Screen::AdvanceMaterialPage { .. }
        ) {
            ensure!(
                self.profile
                    .panels
                    .iter()
                    .any(|p| matches!(p.screen.as_str(), "enhance" | "enhance_ready"))
                    && self
                        .profile
                        .panels
                        .iter()
                        .any(|p| p.screen == "enhance_result"),
                "強化確認と結果の登録が必要です"
            );
            return Ok(());
        }
        if matches!(
            screen,
            crate::actions::Screen::LotteryFull { .. } | crate::actions::Screen::ScrollGifts { .. }
        ) {
            ensure!(
                self.profile.panels.iter().any(|p| p.screen == "gift_list")
                    && self
                        .profile
                        .panels
                        .iter()
                        .any(|p| p.screen == "gift_result"),
                "受取一覧と結果画面の登録が必要です"
            );
            return Ok(());
        }
        // A multi-row pick is a zero-cost prefix. choose_gift has checked
        // the result template for the whole planned selection.
        if matches!(screen, crate::actions::Screen::SelectGift { .. })
            && self
                .gifts
                .as_ref()
                .is_some_and(|limits| limits.plan.row_limit() > 1)
        {
            return Ok(());
        }
        let expected = expected_result(screen).context("操作後の残高・状態が不明です")?;
        ensure!(
            self.profile.panels.iter().any(|p| {
                p.can_prove_normal(screen, &expected)
                    || (!p.has_enhancement_evidence()
                        && p.screen == expected["screen"]
                        && expected.as_object().unwrap().iter().all(|(name, value)| {
                            name == "screen"
                                || p.fields.get(name).is_some_and(|field| field.accepts(value))
                        }))
            }),
            "結果に必要な値を確認できる手本がありません"
        );
        Ok(())
    }

    pub fn read(&mut self, png: &[u8]) -> Result<Reading> {
        Ok(self.read_evidence(png)?.0)
    }
    pub(super) fn read_for_mode(&mut self, png: &[u8]) -> Result<Reading> {
        Ok(self.observe_panel(png, Purpose::Identify)?.0)
    }

    pub(crate) fn read_evidence(&mut self, png: &[u8]) -> Result<(Reading, [u8; 32])> {
        self.observe_panel(png, Purpose::PlanAction)
    }

    fn normalized_image(&self, png: &[u8]) -> Result<(Pixels, [usize; 2], Rect)> {
        let raw = Pixels::read(Cursor::new(png))?;
        let size = [raw.width, raw.height];
        let area = self.profile.viewport(size)?;
        let image = if self.profile.mirror_canvas.is_some() {
            raw.patch(area).context("invalid panel crop")?
        } else {
            raw
        };
        let [w, h] = self.profile.size;
        let normalized = if [area.2, area.3] == [w, h] {
            image
        } else {
            image.resize_area(w, h)
        };
        Ok((normalized, size, area))
    }

    fn observe_panel(&mut self, png: &[u8], purpose: Purpose) -> Result<(Reading, [u8; 32])> {
        use sha2::{Digest, Sha256};
        let (normalized, size, Rect(left, top, width, height)) = self.normalized_image(png)?;
        let [w, h] = self.profile.size;
        let mut found = None;
        for panel in &self.profile.panels {
            if panel.title.matches(self, &normalized)? {
                ensure!(found.is_none(), "multiple panels");
                found = Some(panel);
            }
        }
        let panel = found.ok_or(NoPanel("unknown panel"))?;
        for mark in &panel.reject {
            ensure!(!mark.matches(self, &normalized)?, "blocking overlay");
        }
        ensure!(
            panel.button.matches(self, &normalized)? && panel.title.rect != panel.button.rect,
            "missing action button"
        );
        let mut data = fields(self, &normalized, &panel.fields)?;
        ensure!(data.get("screen").is_none(), "unexpected screen field");
        data["screen"] = Value::String(panel.screen.clone());
        let mut gift_page = gifts::Page::default();
        let (data, [x, y, bw, bh]) = if panel.screen == "gift_list" {
            self.choose_gift(&normalized, panel, data, &mut gift_page)?
        } else if panel.screen == "skill_menu" {
            self.choose_skill(&normalized, panel, data)?
        } else if panel.screen == "material_list" && matches!(purpose, Purpose::PlanAction) {
            // Only the action path has a journal with the selected base and
            // previous material pages. Detection retains the non-actionable
            // material_list tag and never invents a selection from empty usage.
            self.choose_material(&normalized, panel, data)?
        } else if panel.screen == "ce_base_list" {
            self.choose_ce_base(&normalized, panel, data)?
        } else {
            (data, panel.button.rect)
        };
        let proof = Sha256::new()
            .chain_update((w as u32).to_be_bytes())
            .chain_update((h as u32).to_be_bytes())
            .chain_update(normalized.bytes())
            .finalize()
            .into();
        Ok((
            Reading {
                target: PanelTarget {
                    reference: [w, h],
                    viewport: [left, top, width, height],
                    center2: [2 * x + bw, 2 * y + bh],
                    swipe_end2: gift_page.to_y2,
                },
                gift_page,
                advance: panel.advance && !panel.has_refund_evidence(),
                fields: data,
                size,
            },
            proof,
        ))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Playback {
    pub policy: crate::actions::Policy,
    pub profile: Profile,
    observations: Vec<Images>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Images {
    receipt: String,
    before: PathBuf,
    recheck: PathBuf,
    dialog: Option<PathBuf>,
    dialog_recheck: Option<PathBuf>,
    result: Option<PathBuf>,
}

// Unlike paid FP, these dialogs must independently prove every field again.
fn exact_dialog(before: &crate::actions::Screen) -> Option<&'static str> {
    use crate::actions::Screen;
    match before {
        Screen::DailyFree { .. } => Some("daily_free"),
        Screen::Enhance { .. } => Some("enhance"),
        Screen::Ascend { .. } => Some("ascend"),
        Screen::Reset { .. } => Some("reset"),
        Screen::Lottery { .. } => Some("lottery"),
        _ => None,
    }
}

// The FP dialog may hide capacity and number of draws. Only these two
// fields may be carried forward from the just-observed home screen.
fn dialog_values(before: &crate::actions::Screen) -> Option<Map<String, Value>> {
    let crate::actions::Screen::FriendPoints {
        pool, points, cost, ..
    } = before
    else {
        return None;
    };
    Some(serde_json::json!({"pool":pool,"points":points,"cost":cost,"balance_after":points.checked_sub(*cost)?}).as_object()?.clone())
}

impl Reading {
    pub fn button_pixels(&self) -> [f64; 2] {
        self.target.pixels().0
    }

    pub(crate) fn opens_dialog(&self) -> bool {
        matches!(
            self.fields["screen"].as_str(),
            Some(
                "friend_points_home"
                    | "daily_free_home"
                    | "enhance_ready"
                    | "ember_ready"
                    | "ascend_ready"
                    | "reset_ready"
                    | "lottery_ready"
            )
        )
    }
    pub(crate) fn confirm_dialog(&self, before: &crate::actions::Screen) -> Result<()> {
        if let Some(tag) = exact_dialog(before) {
            ensure!(
                self.fields["screen"] == tag && self.fields == serde_json::to_value(before)?,
                "確認画面で対象または消費条件が変わりました"
            );
            return Ok(());
        }
        let expected = dialog_values(before).context("想定外の確認画面")?;
        ensure!(
            self.fields["screen"] == "friend_points"
                && expected.iter().all(|(k, v)| self.fields.get(k) == Some(v)),
            "召喚先または消費前後のポイントが変わりました"
        );
        let mut actual = self.fields.clone();
        let initial = serde_json::to_value(before)?;
        for key in ["draws", "free_slots"] {
            if actual.get(key).is_none() {
                actual[key] = initial[key].clone();
            }
        }
        actual
            .as_object_mut()
            .context("確認画面不明")?
            .remove("balance_after");
        ensure!(actual == initial, "召喚回数または枠が変わりました");
        Ok(())
    }

    pub(crate) fn gift_plan(&self) -> &[crate::actions::GiftRow] {
        &self.gift_page.plan
    }

    pub(crate) fn gift_review(&self) -> Option<&crate::actions::GiftReview> {
        self.gift_page.review.as_ref()
    }

    pub fn checked(&self) -> Result<crate::actions::Screen> {
        use crate::actions::Screen;
        let mut fields = self.fields.clone();
        // An unregistered optional badge differs from an unreadable registered one.
        ensure!(
            fields.get("prize_claimed").is_none_or(Value::is_boolean),
            "当たり景品の取得状況が不明です"
        );
        let projected = fields
            .as_object_mut()
            .context("invalid panel")?
            .remove("balance_after");
        if self.opens_dialog() {
            ensure!(
                projected.is_none(),
                "召喚後残高は確認画面に指定してください"
            );
            fields["screen"] = match fields["screen"].as_str() {
                Some("daily_free_home") => "daily_free",
                Some("friend_points_home") => "friend_points",
                Some("enhance_ready" | "ember_ready") => "enhance",
                Some("ascend_ready") => "ascend",
                Some("reset_ready") => "reset",
                Some("lottery_ready") => "lottery",
                _ => anyhow::bail!("未対応の確認画面"),
            }
            .into();
            return Ok(serde_json::from_value(fields)?);
        }
        let screen = serde_json::from_value(fields).context("操作条件をすべて読み取れません")?;
        match &screen {
            Screen::FriendPoints { points, cost, .. } => {
                let after = projected
                    .and_then(|n| n.as_u64())
                    .context("召喚後の残高が不明です")?;
                ensure!(
                    points.checked_sub(*cost).map(u64::from) == Some(after),
                    "召喚後の残高が不一致です"
                );
            }
            Screen::Unknown => anyhow::bail!("画面不明"),
            _ => ensure!(projected.is_none(), "unexpected balance"),
        }
        Ok(screen)
    }

    pub(crate) fn proves(&self, screen: &crate::actions::Screen) -> bool {
        if let crate::actions::Screen::ChooseEmbers { choice } = screen {
            return self.proves_ember_selection(choice);
        }
        if self.has_enhancement_evidence() {
            return self
                .enhancement_result(screen)
                .is_ok_and(|proof| proof.is_some());
        }
        use crate::actions::{Screen, Target};
        if let Screen::OpenSkill {
            servant,
            slot,
            levels,
            ..
        } = screen
        {
            let identity = match self.checked() {
                Ok(Screen::Enhance {
                    target: Target::Skill { id, slot },
                    current,
                    level_cap: 10,
                    ..
                }) => (id, slot, current),
                Ok(Screen::SkipSkillShortage {
                    servant,
                    slot,
                    current,
                    shortage,
                }) if shortage.verified() => (servant, slot, current),
                _ => return false,
            };
            let (id, shown, current) = identity;
            return &id == servant
                && shown == *slot
                && (1..=3).contains(slot)
                && levels[usize::from(shown - 1)] == Some(current);
        }
        if let Screen::SkipSkillShortage {
            servant,
            slot,
            current,
            ..
        } = screen
        {
            return match self.checked() {
                Ok(
                    Screen::OpenSkill {
                        servant: id,
                        levels,
                        ..
                    }
                    | Screen::SkillMenuArrived {
                        servant: id,
                        levels,
                        ..
                    },
                ) => {
                    (1..=3).contains(slot)
                        && &id == servant
                        && levels[usize::from(*slot - 1)] == Some(*current)
                }
                _ => false,
            };
        }
        if let crate::actions::Screen::PickMaterial {
            target,
            current,
            level_cap,
            material,
            ..
        } = screen
        {
            return matches!(self.checked(),Ok(crate::actions::Screen::Enhance{target:t,current:c,level_cap:l,selected_total:1,selected,..}) if target==&t && *current==c && *level_cap==l && selected.as_slice()==std::slice::from_ref(material));
        }
        if let Screen::SelectCeBase { base } = screen {
            return self.checked().is_ok_and(|reading| base.matches(&reading));
        }
        if let Screen::OpenCeMaterials {
            base_slot,
            target,
            level,
            ..
        } = screen
        {
            return matches!(self.checked(),
                Ok(Screen::SelectMaterial { selection, .. }
                    | Screen::AdvanceMaterialPage { selection, .. }
                    | Screen::MaterialPageArrived { selection })
                if selection.base_slot.as_ref() == Some(base_slot) && selection.target == *target
                    && selection.current == *level && selection.selected.is_empty()
                    && selection.page.is_none_or(|page| page == 1) && !selection.returning);
        }
        if let Screen::SelectMaterial {
            selection,
            slot,
            material,
            ..
        } = screen
        {
            return selection.adding(slot, material).is_ok_and(|expected| {
                self.checked()
                    .is_ok_and(|reading| expected.matches(&reading))
            });
        }
        if let Screen::ReviewMaterials { selection, .. } = screen {
            return self.checked().is_ok_and(|reading| {
                matches!(reading, Screen::Enhance { .. }) && selection.matches(&reading)
            });
        }
        if let Screen::AdvanceMaterialPage {
            selection,
            next_page,
            ..
        } = screen
        {
            return selection.advancing(*next_page).is_ok_and(|expected| {
                matches!(
                    self.checked(),
                    Ok(Screen::SelectMaterial { selection, .. }
                        | Screen::ReviewMaterials { selection, .. }
                        | Screen::AdvanceMaterialPage { selection, .. }
                        | Screen::MaterialPageArrived { selection })
                        if selection == expected
                )
            });
        }
        if let Screen::SelectGift {
            gift,
            previous_gifts,
            free_slots,
            ..
        } = screen
        {
            let expected = previous_gifts.iter().chain(std::iter::once(gift));
            return match self.checked() {
                Ok(Screen::ReceiveGift {
                    gift,
                    previous_gifts,
                    free_slots: slots,
                    selected_total,
                }) => {
                    *free_slots == slots
                        && selected_total as usize == previous_gifts.len() + 1
                        && expected.eq(previous_gifts.iter().chain(std::iter::once(&gift)))
                }
                Ok(Screen::SelectGift {
                    previous_gifts,
                    free_slots: slots,
                    selected_total,
                    ..
                }) => {
                    *free_slots == slots
                        && selected_total as usize == previous_gifts.len()
                        && expected.eq(previous_gifts.iter())
                }
                _ => false,
            };
        }
        if let Screen::ScrollGifts { rows, free_slots } = screen {
            let next = &self.gift_page.rows;
            return rows.len() >= 2
                && next.len() >= 2
                && rows.last() == next.first()
                && self.fields["free_slots"] == *free_slots
                && next[1..]
                    .iter()
                    .all(|r| rows.iter().all(|old| r.row != old.row))
                && (self.fields["screen"] == "gift_end"
                    || matches!(
                        self.checked(),
                        Ok(Screen::Gift { .. }
                            | Screen::SelectGift { .. }
                            | Screen::ScrollGifts { .. })
                    ));
        }
        if matches!(screen, Screen::LotteryFull { .. }) {
            if self.fields["screen"] == "gift_end" {
                return !self.gift_page.rows.is_empty() && self.gift_page.plan.is_empty();
            }
            return matches!(
                self.checked(),
                Ok(Screen::Gift { .. } | Screen::SelectGift { .. } | Screen::ScrollGifts { .. })
            );
        }
        expected_result(screen).is_some_and(|expected| {
            expected
                .as_object()
                .unwrap()
                .iter()
                .all(|(key, value)| self.fields[key] == *value)
        })
    }
}

impl Reader<'_> {
    // The staged state is already reserved. Recovery must enforce the exact
    // destination checks used by an uninterrupted operation before settling it.
    pub(crate) fn validate_arrival(
        &self,
        policy: &crate::actions::Policy,
        reserved: &crate::actions::Usage,
        before: &crate::actions::Screen,
        panel: &Reading,
    ) -> Result<()> {
        if let crate::actions::Screen::ChooseEmbers { choice } = before {
            ensure!(
                panel.proves_ember_selection(choice),
                "種火選択後の強化画面を確認できません"
            );
            let next = panel.checked()?;
            if matches!(next, crate::actions::Screen::Enhance { .. }) {
                self.require_dialog(&next)?;
                self.require_result(&next)?;
            }
            return policy.validate_ember_arrival(reserved, before, next);
        }
        if policy.selects_ce_base()
            && let crate::actions::Screen::Enhance {
                ce_bomb, selected, ..
            } = before
        {
            ensure!(
                ce_bomb
                    .as_ref()
                    .is_some_and(|proof| selected.iter().any(|m| proof.matches_duplicate(m))),
                "予約した同名素材の実物を照合できません"
            );
        }
        if matches!(before, crate::actions::Screen::ScrollGifts { .. })
            && (panel.fields["screen"] == "gift_end" || panel.fields["screen"] == "scroll_gifts")
        {
            // Arrival is proven by the overlap even if the next move exceeds the budget.
            return Ok(());
        }
        if matches!(before, crate::actions::Screen::SkipSkillShortage { .. }) {
            use crate::actions::Screen;
            let levels = match panel.checked()? {
                Screen::OpenSkill { levels, .. } | Screen::SkillMenuArrived { levels, .. } => {
                    levels
                }
                _ => anyhow::bail!("素材不足を閉じた後のスキル一覧ではありません"),
            };
            ensure!(
                panel.proves(before)
                    && reserved.skill_levels.iter().all(|(&slot, level)| {
                        (1..=3).contains(&slot)
                            && levels[usize::from(slot - 1)].as_ref() == Some(level)
                    }),
                "素材不足を閉じた後のスキルレベルが一致しません"
            );
            return Ok(());
        }
        if matches!(before, crate::actions::Screen::OpenSkill { .. })
            && panel.fields["screen"] == "skip_skill_shortage"
        {
            ensure!(
                matches!(
                    policy,
                    crate::actions::Policy::SkillUpgrade {
                        skip_material_shortages: true,
                        ..
                    }
                ),
                "素材不足時のスキップが無効です"
            );
            policy.review(&panel.checked()?, &mut reserved.clone())?;
        }
        // These moves settle independently of whether the next action is allowed.
        if matches!(
            before,
            crate::actions::Screen::OpenSkill { .. }
                | crate::actions::Screen::AdvanceMaterialPage { .. }
        ) || (matches!(before, crate::actions::Screen::OpenCeMaterials { .. })
            && matches!(
                panel.checked(),
                Ok(crate::actions::Screen::MaterialPageArrived { .. })
            ))
        {
            ensure!(panel.proves(before), "操作後の移動先が一致しません");
            return Ok(());
        }
        if matches!(before, crate::actions::Screen::SelectMaterial { selection, .. } if selection.page.is_some())
        {
            ensure!(panel.proves(before), "ページの素材選択が一致しません");
            return Ok(());
        }
        if matches!(before, crate::actions::Screen::LotteryFull { .. })
            && panel.fields["screen"] == "gift_end"
        {
            ensure!(panel.proves(before), "受取一覧の移動先が未確認です");
            return Ok(());
        }
        if before.is_transfer() {
            let next = panel.checked()?;
            if panel.opens_dialog() {
                self.require_dialog(&next)?;
            }
            self.require_result(&next)?;
            policy.review(&next, &mut reserved.clone())?;
        }
        Ok(())
    }
}

fn playback_result_proof(
    policy: &crate::actions::Policy,
    journal: Option<&crate::actions::Journal>,
    receipt: &str,
    before: &crate::actions::Screen,
    digest: [u8; 32],
) -> Result<[u8; 32]> {
    use crate::actions::Screen;
    use sha2::{Digest, Sha256};

    if policy.selects_ce_base()
        && let Screen::AdvanceMaterialPage {
            selection,
            next_page,
            ..
        } = before
        && let (Some(source), Some(base_slot)) = (selection.page, selection.base_slot.as_deref())
        && source.checked_sub(1) == Some(*next_page)
    {
        if let Some(journal) = journal
            && journal.has_bound_proof(receipt, &digest)?
        {
            return Ok(digest);
        }
        // The corroborated source and destination distinguish this zero-cost
        // return from a prior visit, even if their arrival pixels are identical.
        return Ok(Sha256::new()
            .chain_update(b"ce-material-page-return-v1")
            .chain_update([source, *next_page])
            .chain_update(base_slot.as_bytes())
            .chain_update(digest)
            .finalize()
            .into());
    }
    Ok(digest)
}

impl Playback {
    pub fn review(self, root: &Path) -> Result<crate::actions::Review> {
        self.review_with_journal(root, None)
    }
    pub fn review_with_journal(
        self,
        root: &Path,
        journal: Option<&crate::actions::Journal>,
    ) -> Result<crate::actions::Review> {
        use crate::actions::{Pair, Review};
        let mut reader = self.profile.reader(root);
        reader.select_policy(&self.policy);
        self.policy.validate_plan()?;
        reader.validate_skill_profile(&self.policy)?;
        reader.pin(&[])?;
        let mut observations = Vec::new();
        let (mut usage, mut snapshots) = if let Some(db) = journal {
            db.playback_usage(
                &self.policy,
                &self
                    .observations
                    .iter()
                    .map(|s| s.receipt.as_str())
                    .collect(),
            )?
        } else {
            Default::default()
        };
        for step in self.observations {
            let prior = snapshots.get(&step.receipt).unwrap_or(&usage).clone();
            reader.remaining_gifts(&self.policy, &prior);
            reader.material_budget(&self.policy, &prior);
            let mut read = |path: PathBuf| reader.read(&std::fs::read(root.join(path))?);
            let first = read(step.before)?;
            let second = read(step.recheck)?;
            ensure!(first == second, "直前の画面が変化しました");
            let before = first.checked()?;
            match (first.opens_dialog(), step.dialog, step.dialog_recheck) {
                (true, Some(path), Some(again)) => {
                    let dialog = read(path)?;
                    ensure!(
                        dialog.size == first.size && dialog == read(again)?,
                        "確認画面が変化しました"
                    );
                    dialog.confirm_dialog(&before)?;
                }
                (false, None, None) => {}
                _ => anyhow::bail!("確認画面の画像指定が不正です"),
            }
            let mut reserved = prior.clone();
            if let Some(db) = journal {
                db.review_playback(&step.receipt, &before, &mut reserved)?;
            } else {
                self.policy.review(&before, &mut reserved)?;
            }
            reader.material_budget(&self.policy, &reserved);
            let outcome = step.result.and_then(|path| {
                let png = std::fs::read(root.join(path)).ok()?;
                let (result, digest) = reader.read_evidence(&png).ok()?;
                if result.size != first.size
                    || !result.proves(&before)
                    || reader
                        .validate_arrival(&self.policy, &reserved, &before, &result)
                        .is_err()
                {
                    return None;
                }
                Some((digest, result.enhancement_result(&before).ok()?))
            });
            let (proof, enhancement) = match outcome {
                Some((digest, result)) => (
                    Some(playback_result_proof(
                        &self.policy,
                        journal,
                        &step.receipt,
                        &before,
                        digest,
                    )?),
                    result,
                ),
                None => (None, None),
            };
            if let Some(result) = &enhancement {
                result.apply(&before, &mut reserved)?;
            }
            if let std::collections::btree_map::Entry::Vacant(entry) =
                snapshots.entry(step.receipt.clone())
            {
                entry.insert(prior);
                usage = reserved;
            }
            observations.push(Pair {
                receipt: step.receipt,
                recheck: before.clone(),
                before,
                confirmed: proof.is_some(),
                proof,
                enhancement,
            });
        }
        Ok(Review {
            policy: self.policy,
            observations,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gesture_delays_are_bounded_for_panel_tasks() {
        let yaml = "size: [100, 50]\npanels: []\ngestures: {tap_ms: 80, swipe_ms: 5000}";
        let profile: Profile = serde_yaml_ng::from_str(yaml).unwrap();
        let reader = profile.reader(Path::new("."));
        assert_eq!(reader.gesture_delay(false).as_millis(), 80);
        assert_eq!(reader.gesture_delay(true).as_millis(), 5000);
        assert!(serde_yaml_ng::from_str::<Profile>(&yaml.replace("5000", "5001")).is_err());
        let waits = |secs| {
            serde_yaml_ng::from_str::<Profile>(&format!(
                "size: [100,50]\npanels: []\nresult_wait_secs: {secs}"
            ))
        };
        assert_eq!(
            waits(120)
                .unwrap()
                .reader(Path::new("."))
                .result_wait()
                .as_secs(),
            120
        );
        assert!(waits(121).is_err());
        let default: Profile = serde_yaml_ng::from_str("size: [100,50]\npanels: []").unwrap();
        assert!(
            default
                .reader(Path::new("."))
                .gesture_delay(false)
                .is_zero()
        );
    }

    #[test]
    fn targets_preserve_half_pixels_and_both_scroll_endpoints() {
        let target = PanelTarget {
            reference: [640, 360],
            viewport: [17, 21, 320, 180],
            center2: [462, 261],
            swipe_end2: Some(131),
        };
        assert_eq!(target.pixels(), ([132.5, 86.25], Some(53.75)));
    }

    #[test]
    fn half_scale_canvas_rounds_the_two_edges_inside_the_window() {
        let profile:Profile=serde_yaml_ng::from_str("size: [867,441]\nmirror_canvas: {window: [912,460], crop: [45,19,867,441]}\npanels: []").unwrap();
        let Rect(x, y, w, h) = profile.viewport([456, 230]).unwrap();
        assert_eq!([x, y, w, h], [23, 10, 433, 220]);
        assert!(profile.viewport([456, 228]).is_err());
    }

    #[test]
    fn grouped_numbers() {
        assert_eq!(amount("1,479,388,408"), Some(1479388408));
        for text in ["00", "1O", "1,00", "1,000,", "1234,500", "4294967296"] {
            assert_eq!(amount(text), None);
        }
    }
}
