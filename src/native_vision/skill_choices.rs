use super::{Pixels, Rect, Template};
use crate::{
    config::{Action, SOLO_ALLY_DIALOG, SkillChoiceDialog, TWO_ALLY_DIALOG},
    vision::{Observation, SkillChoiceObservation, SkillTargetObservation},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    path::Path,
};

#[derive(Default)]
pub struct Reader(Vec<Dialog>);

impl std::fmt::Debug for Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|d| &d.id))
            .finish()
    }
}

struct Dialog {
    id: String,
    title: Mark,
    buttons: Vec<(u8, Mark)>,
    target: bool,
}

impl Dialog {
    fn is_sub_layout_of(&self, other: &Self) -> bool {
        self.title.same_marker(&other.title)
            && self.buttons.iter().all(|(_, mark)| {
                other
                    .buttons
                    .iter()
                    .any(|(_, candidate)| mark.same_marker(candidate))
            })
    }
}

struct Mark {
    area: Rect,
    image: Pixels,
    template: Template,
}

impl Mark {
    fn read(root: &Path, id: &str, suffix: &str, [x, y, w, h]: [usize; 4]) -> Result<Self> {
        let path = root.join(format!("skill-choice-{id}-{suffix}.png"));
        let image = Pixels::read(File::open(&path).with_context(|| path.display().to_string())?)?;
        ensure!(
            [image.width, image.height] == [w, h],
            "選択式スキルの手本と設定の寸法が不一致です {}",
            path.display()
        );
        let template = Template::new(&image)
            .with_context(|| format!("選択式スキルの手本に濃淡がありません {}", path.display()))?;
        Ok(Self {
            area: Rect(x, y, w, h),
            image,
            template,
        })
    }

    fn center(&self, image: &Pixels) -> Option<[usize; 2]> {
        self.template
            .locate(image, self.area, 0.97)
            .map(|m| m.point)
    }

    fn matches(&self, other: &Self) -> bool {
        self.template
            .locate(
                &other.image,
                Rect(0, 0, other.image.width, other.image.height),
                0.97,
            )
            .is_some()
    }

    fn same_marker(&self, other: &Self) -> bool {
        let Rect(x, y, w, h) = self.area;
        let Rect(a, b, c, d) = other.area;
        [x, y, w, h] == [a, b, c, d] && self.matches(other)
    }
}

impl Reader {
    pub(crate) fn open<'a>(
        root: &Path,
        config: &BTreeMap<String, SkillChoiceDialog>,
        actions: impl Iterator<Item = &'a Action>,
        automatic_target: bool,
    ) -> Result<Self> {
        let mut ids = BTreeSet::new();
        let mut single = automatic_target;
        for action in actions {
            ids.extend(action.skill_choices().iter().map(|choice| choice.dialog()));
            single |= match action {
                Action::Skill { skill } => skill.target.is_some(),
                Action::MasterSkill { master_skill } => master_skill.target.is_some(),
                _ => false,
            };
        }
        if single {
            ids.extend(
                ["single-target", SOLO_ALLY_DIALOG, TWO_ALLY_DIALOG]
                    .into_iter()
                    .filter(|id| config.contains_key(*id)),
            );
        }
        let dialogs: Vec<_> = ids
            .into_iter()
            .map(|id| {
                let spec = config
                    .get(id)
                    .with_context(|| format!("選択式スキルの画面が未登録です {id}"))?;
                let title = Mark::read(root, id, "title", spec.title())?;
                let target = matches!(
                    spec,
                    SkillChoiceDialog::Targets { .. } | SkillChoiceDialog::TwoTargets { .. }
                );
                let prefix = if target { "target" } else { "option" };
                let buttons = spec
                    .buttons()
                    .into_iter()
                    .map(|(key, area)| {
                        Ok((key, Mark::read(root, id, &format!("{prefix}-{key}"), area)?))
                    })
                    .collect::<Result<Vec<_>>>()?;
                ensure!(
                    buttons.iter().all(|(key, mark)| {
                        buttons
                            .iter()
                            .all(|(other_key, other)| key == other_key || !mark.matches(other))
                    }),
                    "スキルの対象枠または選択肢の画像を区別できません {id}"
                );
                Ok(Dialog {
                    id: id.into(),
                    title,
                    buttons,
                    target,
                })
            })
            .collect::<Result<_>>()?;
        for (i, dialog) in dialogs.iter().enumerate() {
            for other in &dialogs[..i] {
                ensure!(
                    !dialog.is_sub_layout_of(other) && !other.is_sub_layout_of(dialog),
                    "スキルのダイアログ画像を区別できません {} / {}",
                    dialog.id,
                    other.id
                );
            }
        }
        Ok(Self(dialogs))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn observe(&self, image: &Pixels, out: &mut Observation) {
        let generic_target = out.screen == "target";
        let modal_screen = matches!(out.screen.as_str(), "unknown" | "skill_animation");
        let mut seen = false;
        let mut complete = None;
        for dialog in &self.0 {
            let title = dialog.title.center(image).is_some();
            let centers: Vec<_> = dialog
                .buttons
                .iter()
                .map(|(key, button)| button.center(image).map(|point| (*key, point)))
                .collect();
            seen |= title
                || (!dialog.target && centers.iter().any(Option::is_some))
                || (dialog.target && modal_screen && centers.iter().all(Option::is_some));
            if title && let Some(buttons) = centers.into_iter().collect::<Option<Vec<_>>>() {
                if complete.is_some() {
                    out.screen = "skill_choice_uncertain".into();
                    return;
                }
                complete = Some((dialog, buttons));
            }
        }
        let matched = complete.is_some();
        if let Some((dialog, buttons)) = complete
            && !out.screen_overlap
            && (modal_screen || (generic_target && dialog.target))
        {
            if dialog.target {
                out.skill_target = Some(SkillTargetObservation {
                    dialog: dialog.id.clone(),
                    targets: buttons.into_iter().collect(),
                });
            } else {
                out.skill_choice = Some(SkillChoiceObservation {
                    dialog: dialog.id.clone(),
                    options: buttons.into_iter().map(|(_, point)| point).collect(),
                });
            }
            if !generic_target {
                out.screen = "skill_choice".into();
            }
        } else if seen && (!generic_target || matched) {
            out.screen = "skill_choice_uncertain".into();
        }
    }
}
