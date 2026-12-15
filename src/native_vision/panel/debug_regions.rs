//! Read-only diagnostics. Never return a policy, values, or an action.
use super::*;
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Matched,
    Missing,
    Conflict,
    Unchecked,
}
use Status::*;

#[derive(Serialize)]
struct Region {
    label: String,
    rect: [usize; 4],
    status: Status,
}

struct Overlay<'a, 'b> {
    reader: &'a mut Reader<'b>,
    image: &'a Pixels,
    area: Rect,
    regions: Vec<Region>,
}

impl Overlay<'_, '_> {
    fn add(&mut self, label: String, [x, y, w, h]: [usize; 4], status: Status) -> Result<()> {
        let [width, height] = self.reader.profile.size;
        ensure!(
            w > 0
                && h > 0
                && x.checked_add(w).is_some_and(|v| v <= width)
                && y.checked_add(h).is_some_and(|v| v <= height),
            "診断領域が画像の範囲外です"
        );
        let Rect(dx, dy, sw, sh) = self.area;
        let left = x * sw / width;
        let top = y * sh / height;
        let rect = [
            dx + left,
            dy + top,
            ((x + w) * sw).div_ceil(width) - left,
            ((y + h) * sh).div_ceil(height) - top,
        ];
        self.regions.push(Region {
            label,
            rect,
            status,
        });
        Ok(())
    }
    fn mark(&mut self, label: String, mark: &Mark) -> Result<()> {
        let found = mark.matches(self.reader, self.image)?;
        self.add(label, mark.rect, if found { Matched } else { Missing })
    }
    fn toggle(&mut self, prefix: &str, button: &Mark, checked: Option<&Mark>) -> Result<()> {
        let Some(checked) = checked else {
            return self.mark(format!("{prefix} ボタン"), button);
        };
        let normal = button.matches(self.reader, self.image)?;
        let selected = checked.matches(self.reader, self.image)?;
        let (a, b) = match (normal, selected) {
            (true, true) => (Conflict, Conflict),
            (false, false) => (Missing, Missing),
            (true, false) => (Matched, Unchecked),
            (false, true) => (Unchecked, Matched),
        };
        self.add(format!("{prefix} ボタン"), button.rect, a)?;
        self.add(format!("{prefix} 選択済み"), checked.rect, b)
    }
    fn fields(&mut self, prefix: &str, fields: &BTreeMap<String, Field>) -> Result<()> {
        for (name, field) in fields {
            self.field(&format!("{prefix}.{name}"), field)?;
        }
        Ok(())
    }
    fn field(&mut self, key: &str, field: &Field) -> Result<()> {
        match field {
            Field::Digits(rect) => {
                let found = read_field(self.reader, self.image, field, key)?.is_u64();
                self.add(key.into(), *rect, if found { Matched } else { Missing })?;
            }
            Field::Choices(choices) => {
                let hits = choices
                    .iter()
                    .map(|choice| choice.matches(self.reader, self.image))
                    .collect::<Result<Vec<_>>>()?;
                let count = hits.iter().filter(|&&v| v).count();
                for (i, (choice, hit)) in choices.iter().zip(hits).enumerate() {
                    let state = match (count, hit) {
                        (0, _) => Missing,
                        (_, false) => Unchecked,
                        (1, true) => Matched,
                        _ => Conflict,
                    };
                    self.add(format!("{key} 候補{}", i + 1), choice.mark.rect, state)?;
                }
            }
            Field::Group(fields) => self.fields(key, fields)?,
            Field::Rows(rows) => {
                for (i, fields) in rows.iter().enumerate() {
                    self.fields(&format!("{key}[{}]", i + 1), fields)?;
                }
            }
        }
        Ok(())
    }
    fn panel(&mut self, p: &Panel, title: Status) -> Result<()> {
        if p.title.rect == p.button.rect {
            self.add("見出し".into(), p.title.rect, Conflict)?;
            self.add("ボタン".into(), p.button.rect, Conflict)?;
        } else {
            self.add("見出し".into(), p.title.rect, title)?;
            self.mark("ボタン".into(), &p.button)?;
        }
        for (i, mark) in p.reject.iter().enumerate() {
            let hit = mark.matches(self.reader, self.image)?;
            self.add(
                format!("遮断表示{}", i + 1),
                mark.rect,
                if hit { Conflict } else { Unchecked },
            )?;
        }
        self.fields("fields", &p.fields)?;
        for (label, mark) in [
            ("受取", p.receive_button.as_ref()),
            ("末尾", p.end_mark.as_ref()),
            ("選択完了", p.selection_done.as_ref()),
            ("スクロール", p.scroll.as_ref().map(|s| &s.thumb)),
            (
                "次の素材ページ",
                p.material_page
                    .as_ref()
                    .and_then(|page| page.next_button.as_ref()),
            ),
        ] {
            if let Some(mark) = mark {
                self.mark(label.into(), mark)?;
            }
        }
        for (i, row) in p.gift_rows.iter().enumerate() {
            let prefix = format!("受取行{}", i + 1);
            self.toggle(&prefix, &row.button, row.checked_button.as_ref())?;
            self.fields(&prefix, &row.fields)?;
        }
        for (i, row) in p.skill_rows.iter().enumerate() {
            self.mark(format!("スキル行{} ボタン", i + 1), &row.button)?;
            self.field(&format!("スキル行{} レベル", i + 1), &row.level)?;
        }
        for (i, c) in p.candidates.iter().enumerate() {
            let prefix = format!("候補枠{}", i + 1);
            self.toggle(&prefix, &c.button, c.selected_button.as_ref())?;
            self.fields(&prefix, &c.fields)?;
        }
        for (i, &slot) in p.material_slots.iter().enumerate() {
            self.add(format!("素材枠{}", i + 1), slot, Unchecked)?;
        }
        Ok(())
    }
}

pub fn debug_regions(png: &[u8], task: &Path) -> Result<Value> {
    report(png, task, None)
}

/// A live diagram never carries a frame, its digest or any recognized values.
/// Only the unique panel with a confirmed title and button is relevant.
pub fn live_regions(task: &Path) -> Result<Value> {
    crate::native_vision::mode_detect::stable_live(Default::default(), |frame, _| {
        report(&frame.png, task, Some(frame.geometry.pixels))
    })
}

fn report(png: &[u8], task: &Path, live: Option<[u32; 2]>) -> Result<Value> {
    #[derive(Deserialize)]
    struct Registration {
        profile: Profile,
    }
    let bytes = std::fs::read(task)?;
    let Registration { profile } = serde_yaml_ng::from_slice(&bytes)?;
    ensure!(!profile.panels.is_empty(), "画面の登録がありません");
    let mut reader = profile.reader(task.parent().context("設定の保存場所が不明です")?);
    let (image, size, area) = reader.normalized_image(png)?;
    let titles = profile
        .panels
        .iter()
        .map(|p| p.title.matches(&mut reader, &image))
        .collect::<Result<Vec<_>>>()?;
    let overlap = titles.iter().filter(|&&hit| hit).count() > 1;
    if let Some(expected) = live {
        ensure!(
            expected.map(|n| n as usize) == size
                && (320..=4096).contains(&size[0])
                && (180..=2304).contains(&size[1]),
            "ミラーリングのサイズが不正です"
        );
        ensure!(
            !overlap && titles.contains(&true),
            "見出しが一意に一致しません"
        );
    }
    let mut panels = Vec::new();
    for (panel, hit) in profile.panels.iter().zip(titles) {
        if live.is_some() {
            if !hit {
                continue;
            }
            ensure!(
                panel.title.rect != panel.button.rect
                    && panel.button.matches(&mut reader, &image)?,
                "ボタンが一致しません"
            );
        }
        let mut overlay = Overlay {
            reader: &mut reader,
            image: &image,
            area,
            regions: vec![],
        };
        overlay.panel(
            panel,
            if !hit {
                Missing
            } else if overlap {
                Conflict
            } else {
                Matched
            },
        )?;
        panels.push(serde_json::json!({"screen":panel.screen,"regions":overlay.regions}));
    }
    let mut result = serde_json::json!({
        "size":size,
        "task_sha256":format!("{:x}",Sha256::digest(&bytes)),
        "panels":panels
    });
    if live.is_some() {
        result["live"] = Value::Bool(true);
    } else {
        result["sha256"] = Value::String(format!("{:x}", Sha256::digest(png)));
    }
    Ok(result)
}
