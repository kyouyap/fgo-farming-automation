//! Read a calibrated confirmation panel. A partial reading can be inspected but
//! never authorizes an action. Every scalar comes from a positive visual match.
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    size: [usize; 2],
    panels: Vec<Panel>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Panel {
    screen: String,
    title: Mark,
    button: Mark,
    #[serde(default)]
    reject: Vec<Mark>,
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

#[derive(Debug, PartialEq, Eq)]
pub struct Reading {
    pub fields: Value,
    pub button: [usize; 2],
    pub size: [usize; 2],
}

pub struct Reader<'a> {
    profile: &'a Profile,
    root: &'a Path,
    samples: BTreeMap<PathBuf, Pixels>,
}

impl Mark {
    fn matches(&self, reader: &mut Reader, image: &Pixels) -> Result<bool> {
        let [x, y, w, h] = self.rect;
        let area = Rect(x, y, w, h);
        ensure!(
            w >= 8 && h >= 8 && image.contains(area),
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
                [sample.width, sample.height] == [image.width, image.height],
                "reference size mismatch"
            );
            sample.patch(area).context("invalid reference region")?
        };
        let t = Template::new(&crop).context("blank template")?;
        Ok(t.locate(image, area, 0.97).is_some())
    }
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
fn fields(reader: &mut Reader, image: &Pixels, spec: &BTreeMap<String, Field>) -> Result<Value> {
    let mut result = Map::new();
    for (key, field) in spec {
        let value = match field {
            Field::Digits([x, y, w, h]) => {
                let strip = image
                    .patch(Rect(*x, *y, *w, *h))
                    .context("invalid digit region")?;
                ocr::concordant(&strip, &[1, 2, 3], amount).map_or(Value::Null, Value::from)
            }
            Field::Choices(choices) => {
                let mut result = Value::Null;
                for choice in choices {
                    ensure!(
                        choice.value.is_boolean()
                            || choice.value.is_string()
                            || choice.value.is_u64(),
                        "invalid choice"
                    );
                    if choice.mark.matches(reader, image)? {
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
        };
        result.insert(key.clone(), value);
    }
    Ok(Value::Object(result))
}
impl Profile {
    pub fn reader<'a>(&'a self, root: &'a Path) -> Reader<'a> {
        Reader {
            profile: self,
            root,
            samples: BTreeMap::new(),
        }
    }
}
impl Reader<'_> {
    // Pin every mark, including those on yet unseen result panels.
    pub(crate) fn pin(&mut self, yaml: &[u8]) -> Result<String> {
        use sha2::{Digest, Sha256};
        fn collect<'a>(fields: &'a BTreeMap<String, Field>, out: &mut Vec<&'a Mark>) {
            for field in fields.values() {
                match field {
                    Field::Choices(items) => out.extend(items.iter().map(|choice| &choice.mark)),
                    Field::Group(group) => collect(group, out),
                    Field::Rows(rows) => {
                        for row in rows {
                            collect(row, out)
                        }
                    }
                    Field::Digits(_) => {}
                }
            }
        }
        let mut marks = vec![];
        for panel in &self.profile.panels {
            marks.extend([&panel.title, &panel.button]);
            marks.extend(&panel.reject);
            collect(&panel.fields, &mut marks);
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
        }
        Ok(format!("{:x}", hash.finalize()))
    }
    pub(crate) fn require_result(&self, current: &Reading) -> Result<()> {
        let (tag, fields): (&str, &[&str]) = match current.fields["screen"].as_str() {
            Some("daily_free") => ("daily_free_result", &["pool", "draws", "claimed"]),
            Some("friend_points") => ("friend_points_result", &["pool", "points"]),
            Some("lottery") => ("lottery_result", &["event", "box_number", "currency"]),
            Some("reset") => ("reset_result", &["event", "box_number"]),
            Some("gift") => ("gift_result", &["item", "row", "quantity"]),
            Some("enhance") => ("enhance_result", &["target", "level", "qp"]),
            _ => anyhow::bail!("不明な確認画面"),
        };
        ensure!(
            self.profile.panels.iter().any(|panel| panel.screen == tag
                && fields.iter().all(|name| panel.fields.contains_key(*name))),
            "結果の確認に必要な画像が未登録です"
        );
        Ok(())
    }

    pub fn read(&mut self, png: &[u8]) -> Result<Reading> {
        Ok(self.read_evidence(png)?.0)
    }
    pub(crate) fn read_evidence(&mut self, png: &[u8]) -> Result<(Reading, [u8; 32])> {
        use sha2::{Digest, Sha256};
        let image = Pixels::read(Cursor::new(png))?;
        let [w, h] = self.profile.size;
        ensure!(
            (320..=4096).contains(&w)
                && (180..=2304).contains(&h)
                && w * image.height == h * image.width,
            "panel geometry mismatch"
        );
        let size = [image.width, image.height];
        let normalized = if size == self.profile.size {
            image
        } else {
            image.resize_area(w, h)
        };
        let mut found = None;
        for panel in &self.profile.panels {
            if panel.title.matches(self, &normalized)? {
                ensure!(found.is_none(), "multiple panels");
                found = Some(panel);
            }
        }
        let panel = found.context("unknown panel")?;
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
        let [x, y, bw, bh] = panel.button.rect;
        let proof = Sha256::new()
            .chain_update((w as u32).to_be_bytes())
            .chain_update((h as u32).to_be_bytes())
            .chain_update(normalized.bytes())
            .finalize()
            .into();
        Ok((
            Reading {
                fields: data,
                button: [(x + bw / 2) * size[0] / w, (y + bh / 2) * size[1] / h],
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
    result: Option<PathBuf>,
}

impl Reading {
    pub fn checked(&self) -> Result<crate::actions::Screen> {
        use crate::actions::Screen;
        let mut fields = self.fields.clone();
        let projected = fields
            .as_object_mut()
            .context("invalid panel")?
            .remove("balance_after");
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
        use crate::actions::Screen::*;
        use serde_json::json;
        let data = &self.fields;
        match screen {
            DailyFree {
                pool,
                draws,
                free: true,
                ..
            } => {
                data["screen"] == "daily_free_result"
                    && data["pool"] == *pool
                    && data["draws"] == *draws
                    && data["claimed"] == true
            }
            DailyFree { .. } => false,
            FriendPoints {
                pool, points, cost, ..
            } => {
                data["screen"] == "friend_points_result"
                    && data["pool"] == *pool
                    && points
                        .checked_sub(*cost)
                        .is_some_and(|n| data["points"] == n)
            }
            Lottery {
                event,
                box_number,
                currency,
                cost,
                ..
            } => {
                data["screen"] == "lottery_result"
                    && data["event"] == *event
                    && data["box_number"] == *box_number
                    && currency
                        .checked_sub(*cost)
                        .is_some_and(|n| data["currency"] == n)
            }
            Reset {
                event, box_number, ..
            } => {
                data["screen"] == "reset_result"
                    && data["event"] == *event
                    && box_number
                        .checked_add(1)
                        .is_some_and(|n| data["box_number"] == n)
            }
            Gift {
                item,
                quantity,
                row,
                ..
            } => {
                data["screen"] == "gift_result"
                    && data["item"] == *item
                    && data["quantity"] == *quantity
                    && data["row"] == *row
            }
            Enhance {
                target,
                after,
                qp,
                cost,
                ..
            } => {
                data["screen"] == "enhance_result"
                    && data["target"] == json!(target)
                    && data["level"] == *after
                    && qp.checked_sub(*cost).is_some_and(|n| data["qp"] == n)
            }
            Unknown => false,
        }
    }
}

impl Playback {
    pub fn review(self, root: &Path) -> Result<crate::actions::Review> {
        use crate::actions::{Pair, Review};
        let mut reader = self.profile.reader(root);
        let mut observations = Vec::new();
        for step in self.observations {
            let mut read = |path: PathBuf| reader.read(&std::fs::read(root.join(path))?);
            let first = read(step.before)?;
            let second = read(step.recheck)?;
            ensure!(first == second, "直前の画面が変化しました");
            let before = first.checked()?;
            let proof = step.result.and_then(|path| {
                let png = std::fs::read(root.join(path)).ok()?;
                let (result, digest) = reader.read_evidence(&png).ok()?;
                (result.size == first.size && result.proves(&before)).then_some(digest)
            });
            observations.push(Pair {
                receipt: step.receipt,
                recheck: before.clone(),
                before,
                confirmed: proof.is_some(),
                proof,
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
    fn grouped_numbers() {
        assert_eq!(amount("1,479,388,408"), Some(1479388408));
        for text in ["00", "1O", "1,00", "1,000,", "1234,500", "4294967296"] {
            assert_eq!(amount(text), None);
        }
    }
}
