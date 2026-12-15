//! Choose only a positively identified, independently bound inventory cell.
use super::{
    materials::{contains, field_rects, independent_count, overlaps, rect, scalar_rects},
    *,
};
use crate::actions::{
    CeBaseSelection, InventorySelection, Material, MaterialProjection, Policy, Screen, Target,
    Usage,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Candidate {
    slot: [usize; 4],
    id: Option<String>,
    pub(super) button: Mark,
    pub(super) selected_button: Option<Mark>,
    pub(super) fields: BTreeMap<String, Field>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MaterialPage {
    number: u8,
    pub(super) next_button: Option<Mark>,
    previous_button: Option<Mark>,
}

impl Panel {
    pub(super) fn validate_candidates<'a>(
        &'a self,
        marks: &mut Vec<&'a Mark>,
        [w, h]: [usize; 2],
        multi_pick: bool,
        select_ce_base: bool,
    ) -> Result<()> {
        ensure!(
            !matches!(
                self.screen.as_str(),
                "pick_material"
                    | "select_material"
                    | "review_materials"
                    | "select_ce_base"
                    | "advance_material_page"
                    | "material_page_arrived"
            ),
            "素材選択は material_list と candidates で登録してください"
        );
        let base_list = self.screen == "ce_base_list";
        ensure!(
            self.material_page.is_none() || self.screen == "material_list",
            "material_page は material_list 専用です"
        );
        if self.screen != "material_list" && !base_list {
            ensure!(
                self.candidates.is_empty() && self.selection_done.is_none(),
                "candidates は material_list 専用です"
            );
            return Ok(());
        }
        let common: &[&str] = if base_list {
            &["empty"]
        } else if select_ce_base {
            &[
                "target",
                "current",
                "level_cap",
                "selected_total",
                "base_slot",
            ]
        } else {
            &["target", "current", "level_cap", "selected_total"]
        };
        let projection_keys = ["projected_level", "projected_qp"];
        let has_projection = projection_keys
            .iter()
            .any(|key| self.fields.contains_key(*key));
        ensure!(
            !self.candidates.is_empty()
                && self.selection_done.is_some() == (multi_pick && !base_list)
                && self.fields.len() == common.len() + 2 * usize::from(has_projection)
                && common.iter().all(|key| self.fields.contains_key(*key))
                && (!base_list || select_ce_base && self.candidates.len() >= 2)
                && (!has_projection
                    || (multi_pick
                        && !base_list
                        && projection_keys
                            .iter()
                            .all(|key| self.fields.contains_key(*key)))),
            "一覧の対象・項目または候補が不正です"
        );
        let mut forbidden = vec![rect(self.title.rect), rect(self.button.rect)];
        for &key in common.iter().filter(|&&key| key != "selected_total") {
            forbidden.extend(field_rects(&self.fields[key])?);
        }
        if let Some(total) = self.fields.get("selected_total") {
            let evidence = independent_count(
                total,
                &forbidden,
                "素材一覧全体の選択数は他の項目と別の範囲に登録してください",
            )?;
            forbidden.extend(evidence);
        }
        if has_projection {
            for key in projection_keys {
                let areas = scalar_rects(&self.fields[key])?;
                ensure!(
                    !areas
                        .iter()
                        .any(|&area| forbidden.iter().any(|&r| overlaps(r, area))),
                    "強化見込みと他の項目は別々に登録してください"
                );
                forbidden.extend(areas);
            }
        }
        if let Some(done) = &self.selection_done {
            let area = rect(done.rect);
            ensure!(
                !forbidden.iter().any(|&r| overlaps(r, area)),
                "素材選択完了ボタンが他の項目と重なっています"
            );
            forbidden.push(area);
            marks.push(done);
        }
        if let Some(page) = &self.material_page {
            for button in page.next_button.iter().chain(&page.previous_button) {
                let area = rect(button.rect);
                ensure!(
                    !forbidden.iter().any(|&region| overlaps(region, area)),
                    "素材ページの移動ボタンが他の項目と重なっています"
                );
                forbidden.push(area);
                marks.push(button);
            }
        }
        let mut ids = std::collections::BTreeSet::new();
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
            ensure!(
                row.id.is_some() == (multi_pick || base_list)
                    && row.selected_button.is_some() == (multi_pick && !base_list),
                "候補の枠IDまたは選択済みの手本が不正です"
            );
            if let Some(id) = &row.id {
                ensure!(
                    !id.trim().is_empty() && ids.insert(id),
                    "候補の枠IDが重複しています"
                );
            }
            if let Some(selected) = &row.selected_button {
                ensure!(
                    selected.rect == row.button.rect,
                    "素材枠の選択前後の位置が不一致です"
                );
                marks.push(selected);
            }
            let keys: &[&str] = if base_list {
                &[
                    "item",
                    "slot_id",
                    "level",
                    "rarity",
                    "protected",
                    "equipped",
                ]
            } else if select_ce_base {
                &[
                    "item",
                    "slot_id",
                    "level",
                    "rarity",
                    "stock",
                    "quantity",
                    "protected",
                    "equipped",
                ]
            } else {
                &["item", "stock", "quantity", "protected", "equipped"]
            };
            ensure!(row.fields.len() == keys.len(), "候補の項目数が不正です");
            let mut used = vec![rect(row.button.rect)];
            for &k in keys {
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
    pub(super) fn validate_material_pages(&self) -> Result<()> {
        use std::collections::BTreeSet;
        let lists: Vec<_> = self
            .profile
            .panels
            .iter()
            .filter(|p| p.screen == "material_list")
            .collect();
        if lists.iter().all(|panel| panel.material_page.is_none()) {
            return Ok(());
        }
        let bound_base = self
            .material_plan
            .as_ref()
            .is_some_and(|(policy, _)| policy.selects_ce_base());
        let allows_inventory = self.material_plan.as_ref().is_some_and(|(policy, _)| {
            matches!(policy, Policy::Enhance { max_pick_materials: Some(_), ce_bomb, .. }
                if ce_bomb.is_none() || bound_base)
        });
        let can_return = lists.iter().any(|panel| {
            panel
                .material_page
                .as_ref()
                .is_some_and(|page| page.previous_button.is_some())
        });
        ensure!(
            allows_inventory && (2..=20).contains(&lists.len()) && (!can_return || bound_base),
            "素材ページ移動には複数素材選択と2〜20ページが必要です。戻るボタンはベース礼装を照合する場合だけ使えます"
        );
        let mut pages = BTreeSet::new();
        let mut slots = BTreeSet::new();
        for panel in &lists {
            let page = panel
                .material_page
                .as_ref()
                .context("素材一覧のページ番号が未登録です")?;
            ensure!(
                (1..=lists.len() as u8).contains(&page.number)
                    && pages.insert(page.number)
                    && page.next_button.is_some() == (usize::from(page.number) < lists.len())
                    && page.previous_button.is_some() == (can_return && page.number > 1),
                "素材一覧のページ番号または移動ボタンが不正です"
            );
            ensure!(
                panel
                    .candidates
                    .iter()
                    .all(|candidate| candidate.id.as_ref().is_some_and(|id| slots.insert(id))),
                "素材枠IDがページ間で重複しています"
            );
        }
        Ok(())
    }

    pub(crate) fn material_budget(&mut self, policy: &Policy, usage: &Usage) {
        self.material_plan = matches!(
            policy,
            Policy::SkillUpgrade { .. }
                | Policy::Enhance {
                    pick_materials: true,
                    ..
                }
        )
        .then(|| (policy.clone(), usage.clone()));
    }

    pub(super) fn choose_ce_base(
        &mut self,
        image: &Pixels,
        panel: &Panel,
        data: Value,
    ) -> Result<(Value, [usize; 4])> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct CopyEvidence {
            item: String,
            slot_id: String,
            level: u32,
            rarity: u8,
            protected: bool,
            equipped: bool,
        }
        let (policy, usage) = self
            .material_plan
            .clone()
            .context("ベース礼装の設定がありません")?;
        let Policy::Enhance {
            target: Target::CraftEssence { ref id },
            ce_bomb: Some(ref plan),
            ..
        } = policy
        else {
            anyhow::bail!("ベース礼装の設定がありません");
        };
        ensure!(
            plan.select_base && data["empty"] == true,
            "ベース礼装が未選択の一覧を確認できません"
        );
        let mut eligible = BTreeMap::<String, Vec<_>>::new();
        let mut seen = std::collections::BTreeSet::new();
        for row in &panel.candidates {
            ensure!(
                row.button.matches(self, image)?,
                "礼装の枠の位置が変わりました"
            );
            let copy: CopyEvidence = serde_json::from_value(fields(self, image, &row.fields)?)?;
            ensure!(
                row.id.as_ref() == Some(&copy.slot_id) && seen.insert(copy.slot_id.clone()),
                "礼装の枠の識別子が一致しません"
            );
            if plan.ids(id).contains(&copy.item)
                && copy.level == 1
                && copy.rarity == plan.rarity
                && !copy.protected
                && !copy.equipped
                && !usage.used_ce_slots.contains(&copy.slot_id)
            {
                eligible
                    .entry(copy.item.clone())
                    .or_default()
                    .push((copy, row.button.rect));
            }
        }
        for id in plan.ids(id) {
            let Some([(base, button), (duplicate, _), ..]) = eligible.get(id).map(Vec::as_slice)
            else {
                continue;
            };
            let screen = Screen::SelectCeBase {
                base: CeBaseSelection {
                    item: base.item.clone(),
                    slot: base.slot_id.clone(),
                    duplicate_slot: duplicate.slot_id.clone(),
                    level: base.level,
                    rarity: base.rarity,
                },
            };
            if policy.review(&screen, &mut usage.clone()).is_ok() {
                return Ok((serde_json::to_value(screen)?, *button));
            }
        }
        anyhow::bail!("予算内で保護・装備されていない同名レベル1礼装を別枠で2枚確認できません")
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
        if matches!(
            policy,
            Policy::Enhance {
                max_pick_materials: Some(_),
                ..
            }
        ) {
            return self.choose_inventory_material(image, panel, data, &policy, &usage);
        }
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

    fn choose_inventory_material(
        &mut self,
        image: &Pixels,
        panel: &Panel,
        data: Value,
        policy: &Policy,
        usage: &Usage,
    ) -> Result<(Value, [usize; 4])> {
        let projection = data
            .get("projected_level")
            .map(|level| -> Result<_> {
                Ok(MaterialProjection {
                    level: serde_json::from_value(level.clone())
                        .context("強化見込みレベルを照合できません")?,
                    qp: serde_json::from_value(data["projected_qp"].clone())
                        .context("消費見込みQPを照合できません")?,
                })
            })
            .transpose()?;
        let mut selection = InventorySelection {
            base_slot: serde_json::from_value(data["base_slot"].clone())?,
            page: panel.material_page.as_ref().map(|page| page.number),
            returning: usage
                .material_inventory
                .as_ref()
                .is_some_and(|saved| saved.returning),
            target: serde_json::from_value(data["target"].clone())?,
            current: serde_json::from_value(data["current"].clone())?,
            level_cap: serde_json::from_value(data["level_cap"].clone())?,
            selected: BTreeMap::new(),
        };
        let duplicate = if policy.selects_ce_base() {
            Some(
                &usage
                    .ce_base
                    .as_ref()
                    .context("選択したベース礼装の記録がありません")?
                    .base,
            )
        } else {
            None
        };
        let mut candidates = Vec::new();
        for row in &panel.candidates {
            let slot = row.id.as_ref().context("素材枠IDが不明です")?;
            let selected = row
                .selected_button
                .as_ref()
                .context("選択済みの手本がありません")?
                .matches(self, image)?;
            ensure!(
                selected != row.button.matches(self, image)?,
                "素材枠の選択状態が不明または重複しています"
            );
            let mut evidence = fields(self, image, &row.fields)?;
            if let Some(base) = duplicate {
                let evidence = evidence.as_object_mut().context("素材枠の情報が不明です")?;
                ensure!(
                    evidence.remove("slot_id").as_ref().and_then(Value::as_str) == Some(slot),
                    "素材一覧の枠の識別子が一致しません"
                );
                let level = evidence
                    .remove("level")
                    .and_then(|value| value.as_u64())
                    .context("素材のレベルが不明です")?;
                let rarity = evidence
                    .remove("rarity")
                    .and_then(|value| value.as_u64())
                    .context("素材のレアリティが不明です")?;
                evidence.insert(
                    "copy".into(),
                    serde_json::to_value(crate::actions::MaterialCopy {
                        slot_id: slot.clone(),
                        level: u32::try_from(level)?,
                        rarity: u8::try_from(rarity)?,
                    })?,
                );
                if *slot == base.duplicate_slot
                    && (level != u64::from(base.level) || rarity != u64::from(base.rarity))
                {
                    ensure!(
                        !selected,
                        "選択した同名素材のレベルまたはレアリティが一致しません"
                    );
                    continue;
                }
            }
            let material: Material = serde_json::from_value(evidence)?;
            if selected {
                ensure!(
                    selection.selected.insert(slot.clone(), material).is_none(),
                    "素材枠IDが重複しています"
                );
            } else {
                candidates.push((slot, material, row.button.rect));
            }
        }
        if let Some(page) = selection.page {
            if let Some(saved) = &usage.material_inventory {
                for (slot, material) in &saved.selected {
                    if panel
                        .candidates
                        .iter()
                        .all(|row| row.id.as_ref() != Some(slot))
                    {
                        selection.selected.insert(slot.clone(), material.clone());
                    }
                }
                ensure!(
                    selection == *saved,
                    "素材一覧のページまたは選択記録が変わりました"
                );
            } else {
                ensure!(
                    page == 1 && selection.selected.is_empty(),
                    "素材一覧は1ページ目の未選択状態から開始してください"
                );
            }
        }
        ensure!(
            data["selected_total"].as_u64() == Some(selection.selected.len() as u64),
            "一覧全体の選択総数と選択済みの素材枠が一致しません"
        );
        for (slot, material, button) in candidates {
            let screen = Screen::SelectMaterial {
                selection: selection.clone(),
                slot: slot.clone(),
                material,
                projection,
            };
            if policy.review(&screen, &mut usage.clone()).is_ok() {
                return Ok((serde_json::to_value(screen)?, button));
            }
        }
        if let Some(page) = &panel.material_page {
            let navigation = match (&page.next_button, &page.previous_button) {
                (Some(button), _) if !selection.returning => Some((page.number + 1, button)),
                (_, Some(button)) => Some((page.number - 1, button)),
                _ => None,
            };
            if let Some((next_page, button)) = navigation {
                let screen = Screen::AdvanceMaterialPage {
                    selection: selection.clone(),
                    next_page,
                    projection,
                };
                if policy.review(&screen, &mut usage.clone()).is_ok()
                    && button.matches(self, image)?
                {
                    return Ok((serde_json::to_value(screen)?, button.rect));
                }
            }
        }
        let screen = Screen::ReviewMaterials {
            selection: selection.clone(),
            projection,
        };
        let done = panel
            .selection_done
            .as_ref()
            .context("素材選択完了ボタンが未登録です")?;
        let review = policy.review(&screen, &mut usage.clone()).and_then(|()| {
            ensure!(
                done.matches(self, image)?,
                "有効な素材選択完了ボタンが不明です"
            );
            Ok(())
        });
        if review.is_err() && selection.page.is_some() {
            let arrived = Screen::MaterialPageArrived { selection };
            return Ok((serde_json::to_value(arrived)?, panel.button.rect));
        }
        review?;
        Ok((serde_json::to_value(screen)?, done.rect))
    }
}
