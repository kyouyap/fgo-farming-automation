use super::{Pixels, Rect, Template};
use crate::{
    config::{Action, SkillChoiceDialog},
    vision::{Observation, SkillChoiceObservation},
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
    buttons: Vec<Mark>,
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
}

impl Reader {
    pub(crate) fn open<'a>(
        root: &Path,
        config: &BTreeMap<String, SkillChoiceDialog>,
        actions: impl Iterator<Item = &'a Action>,
    ) -> Result<Self> {
        let ids: BTreeSet<_> = actions
            .flat_map(Action::skill_choices)
            .map(|choice| &choice.dialog)
            .collect();
        let dialogs = ids
            .into_iter()
            .map(|id| {
                let spec = config
                    .get(id)
                    .with_context(|| format!("選択式スキルの画面が未登録です {id}"))?;
                let title = Mark::read(root, id, "title", spec.title)?;
                let buttons = spec
                    .options
                    .iter()
                    .enumerate()
                    .map(|(i, &area)| Mark::read(root, id, &format!("option-{}", i + 1), area))
                    .collect::<Result<Vec<_>>>()?;
                ensure!(
                    buttons.iter().enumerate().all(|(i, mark)| {
                        buttons.iter().enumerate().all(|(j, other)| {
                            i == j
                                || mark
                                    .template
                                    .locate(
                                        &other.image,
                                        Rect(0, 0, other.image.width, other.image.height),
                                        0.97,
                                    )
                                    .is_none()
                        })
                    }),
                    "選択肢の画像を区別できません {id}"
                );
                Ok(Dialog {
                    id: id.clone(),
                    title,
                    buttons,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self(dialogs))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn observe(&self, image: &Pixels, out: &mut Observation) {
        let mut seen = false;
        let mut complete = None;
        for dialog in &self.0 {
            let title = dialog.title.center(image).is_some();
            let centers: Vec<_> = dialog
                .buttons
                .iter()
                .map(|button| button.center(image))
                .collect();
            seen |= title || centers.iter().any(Option::is_some);
            if title && let Some(options) = centers.into_iter().collect::<Option<Vec<_>>>() {
                if complete.is_some() {
                    out.screen = "skill_choice_uncertain".into();
                    return;
                }
                complete = Some(SkillChoiceObservation {
                    dialog: dialog.id.clone(),
                    options,
                });
            }
        }
        if seen {
            out.screen = if let Some(choice) = complete
                && !out.screen_overlap
                && matches!(out.screen.as_str(), "unknown" | "skill_animation")
            {
                out.skill_choice = Some(choice);
                "skill_choice"
            } else {
                "skill_choice_uncertain"
            }
            .into();
        }
    }
}
