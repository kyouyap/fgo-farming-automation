use super::{Field, Panel, Rect};
use anyhow::{Context, Result, bail, ensure};

const MATERIAL_FIELDS: [&str; 5] = ["item", "quantity", "stock", "protected", "equipped"];

impl Panel {
    pub(super) fn validate_material_slots(&self, [width, height]: [usize; 2]) -> Result<()> {
        if !matches!(
            self.screen.as_str(),
            "enhance" | "enhance_ready" | "ascend" | "ascend_ready"
        ) || !self.fields.contains_key("selected")
        {
            ensure!(
                self.material_slots.is_empty(),
                "material_slots は強化・再臨の selected とともに指定してください"
            );
            return Ok(());
        }
        let Some(Field::Rows(rows)) = self.fields.get("selected") else {
            bail!("強化・再臨の selected は !rows で登録してください")
        };
        ensure!(
            (!rows.is_empty() && rows.len() == self.material_slots.len())
                || (rows.len() == 1 && self.material_slots.is_empty()),
            "複数の素材には selected の各行に対応する material_slots が必要です"
        );

        let title = rect(self.title.rect);
        let button = rect(self.button.rect);
        let mut occupied = vec![title, button];
        for (name, field) in &self.fields {
            if !matches!(name.as_str(), "selected" | "selected_total") {
                occupied.extend(field_rects(field)?);
            }
        }
        let totals = independent_count(
            self.fields
                .get("selected_total")
                .context("素材の選択総数が未登録です")?,
            &occupied,
            "素材の選択総数は他の項目と別の範囲に登録してください",
        )?;
        let slots: Vec<_> = self.material_slots.iter().copied().map(rect).collect();
        let frame = Rect(0, 0, width, height);
        for (index, &slot) in slots.iter().enumerate() {
            ensure!(
                slot.2 > 0 && slot.3 > 0 && contains(frame, slot),
                "素材枠 {} が画面外です",
                index + 1
            );
            ensure!(
                !slots[..index].iter().any(|&other| overlaps(other, slot)),
                "素材枠 {} が別の素材枠と重なっています",
                index + 1
            );
            ensure!(
                !totals.iter().any(|&total| overlaps(slot, total)),
                "選択総数を素材枠 {} と別の位置に登録してください",
                index + 1
            );
        }

        for (index, row) in rows.iter().enumerate() {
            let slot = slots.get(index).copied();
            let copy = row.get("copy");
            ensure!(
                row.len() == MATERIAL_FIELDS.len() + usize::from(copy.is_some()),
                "素材の項目数が不正です"
            );
            let mut fields = MATERIAL_FIELDS
                .iter()
                .map(|&name| {
                    Ok((
                        name,
                        row.get(name)
                            .with_context(|| format!("素材の {name} が未登録です"))?,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            if let Some(copy) = copy {
                let Field::Group(copy) = copy else {
                    bail!("素材個体の照合は !group で登録してください");
                };
                ensure!(
                    slot.is_some()
                        && matches!(self.screen.as_str(), "enhance" | "enhance_ready")
                        && copy.len() == 3,
                    "素材個体には強化の素材枠と識別子・レベル・レアリティが必要です"
                );
                for name in ["slot_id", "level", "rarity"] {
                    fields.push((
                        name,
                        copy.get(name)
                            .with_context(|| format!("素材個体の {name} が未登録です"))?,
                    ));
                }
            }
            let mut used = totals.clone();
            used.extend([title, button]);
            for (name, field) in fields {
                let evidence = scalar_rects(field)?;
                for &area in &evidence {
                    ensure!(
                        slot.is_none_or(|slot| contains(slot, area)),
                        "素材枠 {} の {name} が同じ素材枠に収まりません",
                        index + 1
                    );
                    ensure!(
                        !used.iter().any(|&other| overlaps(other, area)),
                        "素材枠 {} の {name} が他の項目と重なっています",
                        index + 1
                    );
                }
                used.extend(evidence);
            }
        }
        Ok(())
    }
}

pub(super) fn field_rects(field: &Field) -> Result<Vec<Rect>> {
    if let Field::Group(children) = field {
        let mut out = Vec::new();
        for child in children.values() {
            out.extend(field_rects(child)?);
        }
        Ok(out)
    } else {
        scalar_rects(field)
    }
}

pub(super) fn independent_count(
    field: &Field,
    occupied: &[Rect],
    error: &str,
) -> Result<Vec<Rect>> {
    let areas = scalar_rects(field)?;
    ensure!(
        !areas.is_empty()
            && areas
                .iter()
                .all(|&area| occupied.iter().all(|&other| !overlaps(area, other))),
        "{error}"
    );
    Ok(areas)
}

pub(super) fn scalar_rects(field: &Field) -> Result<Vec<Rect>> {
    match field {
        Field::Digits(area) => Ok(vec![rect(*area)]),
        Field::Choices(marks) => Ok(marks.iter().map(|mark| rect(mark.mark.rect)).collect()),
        _ => bail!("素材と選択総数の各項目は !digits または !choices で登録してください"),
    }
}

pub(super) fn rect([x, y, width, height]: [usize; 4]) -> Rect {
    Rect(x, y, width, height)
}

pub(super) fn contains(outer: Rect, inner: Rect) -> bool {
    let (outer_right, outer_bottom) = outer.end();
    let (inner_right, inner_bottom) = inner.end();
    outer.0 <= inner.0
        && outer.1 <= inner.1
        && inner_right <= outer_right
        && inner_bottom <= outer_bottom
}

pub(super) fn overlaps(a: Rect, b: Rect) -> bool {
    let (a_right, a_bottom) = a.end();
    let (b_right, b_bottom) = b.end();
    a.0 < b_right && b.0 < a_right && a.1 < b_bottom && b.1 < a_bottom
}
