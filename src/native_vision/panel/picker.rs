//! Choose only a positively identified, independently bound inventory cell.
use super::{
    materials::{contains, overlaps, rect, scalar_rects},
    *,
};
use crate::actions::{Material, Policy, Screen, Usage};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Candidate {
    slot: [usize; 4],
    button: Mark,
    fields: BTreeMap<String, Field>,
}

fn regions(field: &Field) -> Result<Vec<Rect>> {
    if let Field::Group(children) = field {
        let mut out = vec![];
        for child in children.values() {
            out.extend(regions(child)?);
        }
        Ok(out)
    } else {
        scalar_rects(field)
    }
}

impl Panel {
    pub(super) fn validate_candidates<'a>(
        &'a self,
        marks: &mut Vec<&'a Mark>,
        [w, h]: [usize; 2],
    ) -> Result<()> {
        ensure!(
            self.screen != "pick_material",
            "素材選択は material_list と candidates で登録してください"
        );
        if self.screen != "material_list" {
            ensure!(
                self.candidates.is_empty(),
                "candidates は material_list 専用です"
            );
            return Ok(());
        }
        ensure!(
            !self.candidates.is_empty()
                && self.fields.len() == 4
                && ["target", "current", "level_cap", "selected_total"]
                    .iter()
                    .all(|k| self.fields.contains_key(*k)),
            "素材一覧に必要な対象・Lv・上限・総数または候補がありません"
        );
        let mut forbidden = vec![rect(self.title.rect), rect(self.button.rect)];
        for f in self.fields.values() {
            forbidden.extend(regions(f)?);
        }
        for row in &self.candidates {
            let slot = rect(row.slot);
            ensure!(
                contains(Rect(0, 0, w, h), slot)
                    && !forbidden.iter().any(|&r| overlaps(r, slot))
                    && contains(slot, rect(row.button.rect)),
                "素材候補の枠が不正または重複しています"
            );
            forbidden.push(slot);
            marks.push(&row.button);
            ensure!(row.fields.len() == 5, "素材候補の項目数が不正です");
            let mut used = vec![rect(row.button.rect)];
            for k in ["item", "stock", "quantity", "protected", "equipped"] {
                let f = row.fields.get(k).context("素材候補の項目不足")?;
                let areas = scalar_rects(f)?;
                ensure!(
                    !areas.is_empty()
                        && areas.iter().all(|&a| a.2 >= 8
                            && a.3 >= 8
                            && contains(slot, a)
                            && !used.iter().any(|&r| overlaps(r, a))),
                    "素材候補の画像範囲が不正です"
                );
                used.extend(areas);
                if let Field::Choices(items) = f {
                    marks.extend(items.iter().map(|i| &i.mark));
                }
            }
        }
        Ok(())
    }
}

impl Reader<'_> {
    pub(crate) fn material_budget(&mut self, policy: &Policy, usage: &Usage) {
        self.material_plan = matches!(
            policy,
            Policy::Enhance {
                pick_materials: true,
                ..
            }
        )
        .then(|| (policy.clone(), usage.clone()));
    }

    pub(super) fn choose_material(
        &mut self,
        image: &Pixels,
        panel: &Panel,
        mut data: Value,
    ) -> Result<(Value, [usize; 4])> {
        let (policy, usage) = self
            .material_plan
            .clone()
            .context("素材選択が許可されていません")?;
        data["screen"] = "pick_material".into();
        let mut chosen = None;
        for row in &panel.candidates {
            ensure!(
                row.button.matches(self, image)?,
                "素材候補の位置が変わりました"
            );
            let material: Material = serde_json::from_value(fields(self, image, &row.fields)?)
                .context("素材の種類、在庫、保護、装備の判定が不明です")?;
            data["material"] = serde_json::to_value(material)?;
            let candidate: Screen = serde_json::from_value(data.clone())?;
            if chosen.is_none() && policy.review(&candidate, &mut usage.clone()).is_ok() {
                chosen = Some((data.clone(), row.button.rect));
            }
        }
        chosen.context("使用を許可された素材候補がありません")
    }
}
