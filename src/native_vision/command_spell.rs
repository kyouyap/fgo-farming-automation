use super::{Pixels, Rect, Template};
use crate::{
    command_spell::{Evidence, Profile, Stage},
    vision::Observation,
};
use anyhow::{Context, Result, ensure};
use std::{fs::File, path::Path};

struct Mark(Rect, Template);
impl Mark {
    fn read(root: &Path, name: &str, [x, y, w, h]: [usize; 4]) -> Result<Self> {
        let path = root.join(format!("spell-{name}.png"));
        let image = Pixels::read(File::open(&path).with_context(|| path.display().to_string())?)?;
        ensure!(
            [w, h] == [image.width, image.height],
            "令呪の手本の寸法が不一致です {}",
            path.display()
        );
        Ok(Self(
            Rect(x, y, w, h),
            Template::new(&image).context("令呪の手本に特徴がありません")?,
        ))
    }
    fn matches(&self, game: &Pixels) -> bool {
        self.1.locate(game, self.0, 0.98).is_some()
    }
}
struct Panel {
    stage: Stage,
    anchor: Mark,
    proof: Mark,
    button: Option<Mark>,
}
pub struct Reader {
    slot: u8,
    panels: Vec<Panel>,
}
impl std::fmt::Debug for Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Spell").field(&self.slot).finish()
    }
}
impl Reader {
    pub(crate) fn open(root: &Path, profile: &Profile) -> Result<Self> {
        let mut panels = vec![];
        for (stage, name, spec) in profile.panels() {
            let mark = |suffix: &str, area| {
                Mark::read(root, &format!("{}-{name}-{suffix}", profile.slot), area)
            };
            panels.push(Panel {
                stage,
                anchor: mark("anchor", spec.anchor)?,
                proof: mark("proof", spec.proof.context("令呪の証跡がありません")?)?,
                button: spec.button.map(|b| mark("button", b)).transpose()?,
            });
        }
        Ok(Self {
            slot: profile.slot,
            panels,
        })
    }
    pub(super) fn observe(&self, game: &Pixels, out: &mut Observation) {
        let mut hits = self.panels.iter().filter(|p| {
            p.anchor.matches(game)
                && p.proof.matches(game)
                && p.button.as_ref().is_none_or(|b| b.matches(game))
        });
        let Some(p) = hits.next() else { return };
        let hud = matches!(p.stage, Stage::Open | Stage::Spent);
        if hits.next().is_some()
            || out.screen_overlap
            || out.flow_button.is_some()
            || (hud && (out.screen != "battle" || out.master_open != Some(false)))
            || (!hud && out.screen != "unknown")
        {
            out.screen_overlap = true;
            out.screen = "unknown".into();
            return;
        }
        if !hud {
            out.screen = "command_spell".into();
        }
        out.spell = Some(Evidence {
            slot: self.slot,
            stage: p.stage,
            button: p.button.as_ref().map(|b| {
                let Rect(x, y, w, h) = b.0;
                [x + w / 2, y + h / 2]
            }),
        });
    }
}
