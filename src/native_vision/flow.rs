use super::{Pixels, Rect, Template};
use crate::{
    config::{FLOW_SIZE, FlowPanel, FlowScreen},
    vision::Observation,
};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, fmt, fs::File, path::Path};

#[derive(Default)]
pub struct Reader(Vec<Panel>);

impl fmt::Debug for Reader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|p| p.screen))
            .finish()
    }
}

struct Panel {
    screen: FlowScreen,
    anchor: Mark,
    button: Option<Mark>,
}

struct Mark {
    area: Rect,
    template: Template,
}

impl Mark {
    fn read(root: &Path, screen: FlowScreen, name: &str, [x, y, w, h]: [usize; 4]) -> Result<Self> {
        let path = root.join(format!("flow-{}-{name}.png", screen.label()));
        let image = Pixels::read(File::open(&path).with_context(|| path.display().to_string())?)?;
        ensure!(
            [image.width, image.height] == [w, h],
            "flow の手本と設定の寸法が一致しません {}",
            path.display()
        );
        let template = Template::new(&image)
            .with_context(|| format!("flow の手本に特徴がありません {}", path.display()))?;
        Ok(Self {
            area: Rect(x, y, w, h),
            template,
        })
    }

    fn hit(&self, image: &Pixels) -> Option<super::Match> {
        self.template.locate(image, self.area, 0.97)
    }
}

impl Reader {
    pub(crate) fn open(root: &Path, config: &BTreeMap<FlowScreen, FlowPanel>) -> Result<Self> {
        let panels = config
            .iter()
            .map(|(&screen, panel)| {
                Ok(Panel {
                    screen,
                    anchor: Mark::read(root, screen, "anchor", panel.anchor)?,
                    button: panel
                        .button
                        .map(|area| Mark::read(root, screen, "button", area))
                        .transpose()?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self(panels))
    }

    pub(super) fn observe(&self, image: &Pixels, out: &mut Observation, ordinary_mark: bool) {
        if self.0.is_empty() || out.screen == "defeat" {
            return;
        }
        let [width, height] = FLOW_SIZE;
        let normalized;
        let image = if [image.width, image.height] == FLOW_SIZE {
            image
        } else {
            normalized = image.resize_area(width, height);
            &normalized
        };
        let mut panels = self.0.iter().filter(|p| p.anchor.hit(image).is_some());
        let Some(panel) = panels.next() else {
            if self
                .0
                .iter()
                .filter_map(|p| p.button.as_ref())
                .any(|mark| mark.hit(image).is_some())
            {
                out.screen = "flow_uncertain".into();
            }
            return;
        };
        if panel.screen == FlowScreen::Defeat {
            out.screen = "defeat".into();
        } else if let Some(overlap) = panels.next() {
            // Any registered defeat anchor stops the run, even if another screen overlaps.
            out.screen = if overlap.screen == FlowScreen::Defeat
                || panels.any(|p| p.screen == FlowScreen::Defeat)
            {
                "defeat"
            } else {
                "flow_uncertain"
            }
            .into();
        } else if panel.button.is_none() {
            out.screen = panel.screen.label().into();
        } else if !ordinary_mark
            && out.screen == "unknown"
            && let Some(button) = &panel.button
            && let Some(hit) = button.hit(image)
        {
            out.screen = panel.screen.label().into();
            out.flow_button = Some([
                hit.point[0] as f64 / width as f64,
                hit.point[1] as f64 / height as f64,
            ]);
        } else {
            out.screen = "flow_uncertain".into();
        }
    }
}
