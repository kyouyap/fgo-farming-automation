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
    proof: Option<Mark>,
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
                    proof: panel
                        .proof
                        .map(|area| Mark::read(root, screen, "proof", area))
                        .transpose()?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self(panels))
    }

    pub(super) fn observe(&self, image: &Pixels, out: &mut Observation, ordinary_mark: bool) {
        if self.0.is_empty() {
            return;
        }
        let built_in_defeat = out.screen == "defeat";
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
            if !built_in_defeat
                && self
                    .0
                    .iter()
                    .flat_map(|p| [&p.button, &p.proof].into_iter().flatten())
                    .any(|mark| mark.hit(image).is_some())
            {
                out.screen = "flow_uncertain".into();
            }
            return;
        };
        if panel.screen == FlowScreen::QuestMenu
            && self.0.iter().any(|item| {
                item.screen == FlowScreen::QuestOpen
                    && item
                        .proof
                        .as_ref()
                        .is_some_and(|proof| proof.hit(image).is_some())
            })
        {
            out.screen = "flow_uncertain".into();
            return;
        }
        let defeat = panel.screen == FlowScreen::Defeat;
        if let Some(overlap) = panels.next() {
            out.screen = if built_in_defeat
                || defeat
                || overlap.screen == FlowScreen::Defeat
                || panels.any(|p| p.screen == FlowScreen::Defeat)
            {
                "defeat"
            } else {
                "flow_uncertain"
            }
            .into();
            return;
        }
        if built_in_defeat && !defeat {
            return;
        }
        let clear = !ordinary_mark && (built_in_defeat || out.screen == "unknown");
        if panel.screen == FlowScreen::FirstClearReward {
            out.screen = if clear
                && panel
                    .proof
                    .as_ref()
                    .is_some_and(|proof| proof.hit(image).is_some())
            {
                panel.screen.label()
            } else {
                "flow_uncertain"
            }
            .into();
        } else if clear
            && panel
                .proof
                .as_ref()
                .is_none_or(|proof| proof.hit(image).is_some())
            && let Some(hit) = panel.button.as_ref().and_then(|button| button.hit(image))
        {
            out.screen = panel.screen.label().into();
            out.flow_button = Some([
                hit.point[0] as f64 / width as f64,
                hit.point[1] as f64 / height as f64,
            ]);
        } else if defeat
            || (panel.button.is_none() && (panel.screen != FlowScreen::WithdrawEnd || clear))
        {
            out.screen = panel.screen.label().into();
        } else {
            out.screen = "flow_uncertain".into();
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::{
        catalog::Catalog,
        config::FlowPanel,
        vision::{Frame, Vision},
    };
    use std::{fs, io::Cursor, sync::Arc};

    #[test]
    fn pinned_japanese_reward_and_bond_screens_keep_distinct_evidence() {
        let root = Path::new(".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots");
        let tmp = tempfile::tempdir().unwrap();
        let clear_png = tmp.path().join("first-clear.png");
        let converted = std::process::Command::new("/usr/bin/sips")
            .args(["-s", "format", "png"])
            .arg(root.join("quests/interlude/jp_quest_reward.jpg"))
            .arg("--out")
            .arg(&clear_png)
            .output()
            .unwrap();
        assert!(converted.status.success(), "{converted:?}");
        let clear = fs::read(clear_png).unwrap();
        let game = Pixels::read(Cursor::new(&clear))
            .unwrap()
            .resize_area(697, 392);
        let anchor = [60, 40, 360, 66];
        let proof = [440, 37, 200, 67];
        for (name, [x, y, w, h]) in [("anchor", anchor), ("proof", proof)] {
            let crop = game.patch(Rect(x, y, w, h)).unwrap();
            let path = tmp
                .path()
                .join(format!("flow-first_clear_reward-{name}.png"));
            let mut encoder = png::Encoder::new(File::create(path).unwrap(), w as u32, h as u32);
            encoder.set_color(png::ColorType::Grayscale);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(crop.bytes())
                .unwrap();
        }
        let flow = Reader::open(
            tmp.path(),
            &[(
                FlowScreen::FirstClearReward,
                FlowPanel {
                    anchor,
                    proof: Some(proof),
                    button: None,
                },
            )]
            .into(),
        )
        .unwrap();
        let catalog = Catalog {
            flow: Arc::new(flow),
            templates: tmp.path().into(),
            ..Default::default()
        };
        let mut reader = Vision::open().unwrap();
        reader.capture_bond = true;
        let loot = fs::read(root.join("battle_result/loot.png")).unwrap();
        let bond = fs::read(root.join("battle_result/jp_bond_level_up_2_spartacus.png")).unwrap();
        for (idx, (screen, png)) in [
            ("first_clear_reward", clear),
            ("loot", loot.clone()),
            ("bond_up", bond),
            ("loot", loot),
        ]
        .into_iter()
        .enumerate()
        {
            let frame = Frame {
                id: idx as u64 + 1,
                png,
                ..Default::default()
            };
            let observed = reader.observe(&frame, &catalog).unwrap();
            assert_eq!(observed.screen, screen);
            if screen == "bond_up" {
                assert_eq!(reader.bond_png.as_ref(), Some(&(frame.id, frame.png)));
            } else {
                assert!(reader.bond_png.is_none());
            }
        }
    }
    #[test]
    fn japanese_menu_rejects_shifted_quest_and_recognizes_distinct_confirmation() {
        let tmp = tempfile::tempdir().unwrap();
        let load = |name: &str| {
            let path = tmp.path().join(format!("{name}.png"));
            let converted = std::process::Command::new("/usr/bin/sips")
                .args(["-s","format","png"])
                .arg(Path::new(".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/quests/interlude").join(format!("{name}.jpg")))
                .arg("--out").arg(&path).output().unwrap();
            assert!(converted.status.success(), "{converted:?}");
            fs::read(path).unwrap()
        };
        let mut config = BTreeMap::new();
        for (screen, fixture, anchor, proof, button) in [
            (
                FlowScreen::QuestMenu,
                "jp_list_scrolled",
                [421, 72, 151, 22],
                [421, 110, 46, 24],
                [602, 93, 42, 43],
            ),
            (
                FlowScreen::QuestOpen,
                "jp_start_confirm",
                [150, 122, 389, 55],
                [221, 184, 252, 32],
                [399, 291, 114, 30],
            ),
        ] {
            let game = Pixels::read(Cursor::new(load(fixture)))
                .unwrap()
                .resize_area(697, 392);
            for (name, [x, y, w, h]) in [("anchor", anchor), ("proof", proof), ("button", button)] {
                let patch = game.patch(Rect(x, y, w, h)).unwrap();
                let path = tmp
                    .path()
                    .join(format!("flow-{}-{name}.png", screen.label()));
                let mut encoder =
                    png::Encoder::new(File::create(path).unwrap(), w as u32, h as u32);
                encoder.set_color(png::ColorType::Grayscale);
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(patch.bytes())
                    .unwrap();
            }
            config.insert(
                screen,
                FlowPanel {
                    anchor,
                    proof: Some(proof),
                    button: Some(button),
                },
            );
        }
        let catalog = Catalog {
            flow: Arc::new(Reader::open(tmp.path(), &config).unwrap()),
            templates: tmp.path().into(),
            ..Default::default()
        };
        let mut reader = Vision::open().unwrap();
        for (id, (fixture, expected)) in [
            ("jp_list_scrolled", Some("quest_menu")),
            ("jp_start_confirm", Some("quest_open")),
            ("jp_list", None),
            ("jp_list_after_map", None),
            ("jp_map", None),
            ("cn_list", None),
        ]
        .into_iter()
        .enumerate()
        {
            let observation = reader
                .observe(
                    &Frame {
                        id: id as u64 + 1,
                        png: load(fixture),
                        ..Default::default()
                    },
                    &catalog,
                )
                .unwrap();
            assert_eq!(
                observation.flow_button.map(|_| observation.screen.as_str()),
                expected,
                "{fixture}: {}",
                observation.screen
            );
        }
    }
}
