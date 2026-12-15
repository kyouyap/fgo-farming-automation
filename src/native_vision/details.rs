//! INFO captures live for one roster/turn and are never written to disk.
use super::{Pixels, Rect, Template};
use crate::{config::ServantDetails, vision::Observation};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

struct Mark(Rect, Template);
impl Mark {
    fn load(root: &Path, name: &str, rect: [usize; 4]) -> Result<Self> {
        let [x, y, w, h] = rect;
        let area = Rect(x, y, w, h);
        let (right, bottom) = area.end();
        ensure!(
            w >= 8 && h >= 8 && right <= 697 && bottom <= 392,
            "詳細の画像範囲が不正です"
        );
        let file = root.join(format!("details-{name}.png"));
        let p = Pixels::read(File::open(&file).with_context(|| file.display().to_string())?)?;
        ensure!(
            p.width == w && p.height == h,
            "詳細の手本のサイズが不一致です {name}"
        );
        Ok(Self(
            area,
            Template::new(&p).context("詳細の手本に特徴がありません")?,
        ))
    }
    fn present(&self, p: &Pixels) -> bool {
        self.1.locate(p, self.0, 0.97).is_some()
    }
    fn center(&self) -> [usize; 2] {
        let Rect(x, y, w, h) = self.0;
        [x + w / 2, y + h / 2]
    }
}
pub(crate) struct Reader {
    root: PathBuf,
    open: Vec<Mark>,
    identity: Vec<Mark>,
    tab: Mark,
    info: Mark,
    close: Mark,
    face: Rect,
    turn: Option<(u8, u32, crate::mirror::Geometry)>,
    captured: [Option<Pixels>; 3],
}
impl Reader {
    pub(crate) fn open(root: &Path, spec: &ServantDetails) -> Result<Self> {
        let [x, y] = spec.face;
        spec.validate()?;
        let load = |name: &str, areas: [[usize; 4]; 3]| {
            areas
                .into_iter()
                .enumerate()
                .map(|(i, a)| Mark::load(root, &format!("{name}-{}", i + 1), a))
                .collect::<Result<Vec<_>>>()
        };
        let open = load("open", spec.open)?;
        Ok(Self {
            root: root.into(),
            open,
            identity: load("identity", [spec.identity; 3])?,
            tab: Mark::load(root, "tab", spec.tab)?,
            info: Mark::load(root, "info", spec.info)?,
            close: Mark::load(root, "close", spec.close)?,
            face: Rect(x, y, 23, 25),
            turn: None,
            captured: Default::default(),
        })
    }

    pub(super) fn read(
        cache: &mut Option<Self>,
        spec: &ServantDetails,
        root: &Path,
        frame: &Pixels,
        out: &mut Observation,
    ) -> Result<Option<[Template; 3]>> {
        if cache.as_ref().is_none_or(|c| c.root != root) {
            *cache = Some(Self::open(root, spec)?);
        }
        let x = out
            .capture_origins
            .as_ref()
            .context("詳細の基準位置なし")?
            .cards as usize;
        let p = frame
            .patch(Rect(x, 39, 697, 392))
            .context("詳細画面の範囲が不正です")?;
        cache.as_mut().unwrap().observe(&p, out)
    }
    fn observe(&mut self, p: &Pixels, out: &mut Observation) -> Result<Option<[Template; 3]>> {
        if self.close.present(p) {
            ensure!(
                out.screen == "unknown" && !out.screen_overlap,
                "詳細と別画面が重なっています"
            );
            let actors: Vec<_> = self
                .identity
                .iter()
                .enumerate()
                .filter(|(_, m)| m.present(p))
                .map(|(i, _)| i)
                .collect();
            let [i] = actors.as_slice() else {
                anyhow::bail!("詳細画面の前衛が不明です")
            };
            ensure!(
                self.turn
                    .as_ref()
                    .is_some_and(|(_, _, g)| g == &out.geometry),
                "詳細の表示元が不明です"
            );
            out.detail_slot = Some((*i + 1) as u8);
            match (self.tab.present(p), self.info.present(p)) {
                (true, false) => {
                    out.screen = "detail_tab".into();
                    out.detail_button = Some(self.tab.center());
                }
                (false, true) => {
                    let face = p.patch(self.face).context("詳細に顔がありません")?;
                    Template::new(&face).context("顔画像が不鮮明です")?;
                    out.detail_pixels = face.bytes().to_vec();
                    out.detail_button = Some(self.close.center());
                    out.screen = "detail_info".into();
                    self.captured[*i] = Some(face);
                }
                _ => anyhow::bail!("INFOタブの状態が不明です"),
            }
        } else if out.screen == "battle" && out.master_open == Some(false) {
            let Some(key) = out
                .wave
                .zip(out.turn)
                .map(|(w, t)| (w, t, out.geometry.clone()))
            else {
                return Ok(None);
            };
            if self.turn.as_ref() != Some(&key) {
                self.turn = Some(key);
                self.captured = Default::default();
            }
            if !self.open.iter().all(|m| m.present(p)) {
                self.captured = Default::default();
                return Ok(None);
            }
            if let Some(i) = self.captured.iter().position(Option::is_none) {
                out.detail_slot = Some((i + 1) as u8);
                out.detail_button = Some(self.open[i].center());
            } else {
                let portraits = self
                    .captured
                    .iter()
                    .flatten()
                    .map(|face| Template::new(face).context("顔を照合できません"))
                    .collect::<Result<Vec<_>>>()?;
                out.details_ready = true;
                return Ok(portraits.try_into().ok());
            }
        } else if !matches!(
            out.screen.as_str(),
            "unknown" | "detail_info" | "detail_tab"
        ) {
            self.turn = None;
            self.captured = Default::default();
        }
        Ok(None)
    }
}
