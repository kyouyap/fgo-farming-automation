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

pub struct Forms([Mark; 2]);
impl std::fmt::Debug for Forms {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Forms").field(&self.0[0].0).finish()
    }
}
impl Forms {
    pub(crate) fn open(
        root: &Path,
        slot: u8,
        spec: &crate::config::TransformationForms,
    ) -> Result<Self> {
        let load = |index| Mark::load(root, &format!("form-{slot}-{index}"), spec.area);
        Ok(Self([load(1)?, load(2)?]))
    }
    pub(super) fn read(&self, game: &Pixels) -> Option<u8> {
        match (self.0[0].present(game), self.0[1].present(game)) {
            (true, false) => Some(0),
            (false, true) => Some(1),
            _ => None,
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use crate::{
        Decision::Act,
        Intent,
        battle::{Battle, next},
        catalog::Catalog,
        config::{Color, parse},
        native_vision::{Pixels, Rect, live::LiveReader, pixels::decode},
        vision::Frame,
    };
    use std::{fs, io::Cursor, path::PathBuf};
    #[test]
    #[ignore = "local JP battle captures"]
    fn saved_form_change_rechecks_skill_portrait_and_np_color() {
        let root = PathBuf::from(std::env::var_os("FGO_FACE_FRAMES").unwrap())
            .canonicalize()
            .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        for file in fs::read_dir(root.join("templates-melu")).unwrap() {
            let file = file.unwrap();
            if file.path().is_file() {
                fs::copy(file.path(), tmp.path().join(file.file_name())).unwrap();
            }
        }
        let read =
            |name: &str| fs::read(root.join("verify2").join(format!("melu-{name}.png"))).unwrap();
        let save =
            |image: &str, name: &str, Rect(x, y, w, h): Rect, [width, height]: [usize; 2]| {
                let (info, bytes) = decode(Cursor::new(read(image))).unwrap();
                let scale = info.width as usize / 868;
                let rgb = Pixels::rgb(
                    &info,
                    &bytes,
                    Rect(x * scale, y * scale, w * scale, h * scale),
                    [width, height],
                )
                .unwrap();
                let file = fs::File::create(tmp.path().join(format!("{name}.png"))).unwrap();
                let mut enc = png::Encoder::new(file, width as u32, height as u32);
                enc.set_color(png::ColorType::Rgb);
                enc.write_header().unwrap().write_image_data(&rgb).unwrap();
            };
        save(
            "initial",
            "details-form-3-1",
            Rect(448, 260, 50, 42),
            [50, 42],
        );
        save("s3", "details-form-3-2", Rect(448, 260, 50, 42), [50, 42]);
        save("cards", "np-3-buster", Rect(589, 161, 24, 40), [66, 110]);
        let q=parse("version: 1\nquest: saved\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\ntransformation_forms: {3: {area: [362,221,50,42], np_colors: [Arts,Buster]}}\nturns: [{wave: 1, actions: [{transform: {servant: 3,slot: 3}}, {np: 3}]}]").unwrap();
        let catalog = Catalog {
            mirrored: true,
            templates: tmp.path().to_owned(),
            transformation_forms: [(
                3,
                std::sync::Arc::new(
                    super::Forms::open(tmp.path(), 3, &q.transformation_forms[&3]).unwrap(),
                ),
            )]
            .into(),
            track_np_colors: true,
            ..Default::default()
        };
        let mut reader = LiveReader::default();
        let mut observe = |id, name| {
            reader
                .observe(
                    &Frame {
                        id,
                        png: read(name),
                        ..Default::default()
                    },
                    &catalog,
                )
                .unwrap()
        };
        let mut s = Battle::default();
        let first = observe(1, "initial");
        assert_eq!(first.forms[2], Some(0));
        assert_eq!(next(&q, &mut s, &first), Act(Intent::Skill(3, 3)));
        let changed = observe(2, "s3");
        assert_eq!(changed.forms[2], Some(1));
        assert_eq!(next(&q, &mut s, &changed), crate::Decision::Wait);
        let buffed = observe(3, "buffed");
        assert_eq!(buffed.forms[2], Some(1));
        assert_eq!(next(&q, &mut s, &buffed), Act(Intent::Attack));
        let cards = observe(4, "cards");
        assert_eq!(cards.np_colors[2], Some(Color::Buster));
        assert_eq!(next(&q, &mut s, &cards), Act(Intent::Np(3)));
        fs::copy(
            tmp.path().join("details-form-3-2.png"),
            tmp.path().join("details-form-3-1.png"),
        )
        .unwrap();
        // The running catalog still uses the pinned pair. A new pair with
        // duplicate reference images no longer identifies either form.
        assert_eq!(observe(5, "s3").forms[2], Some(1));
        let mut duplicate = catalog.clone();
        duplicate.transformation_forms.insert(
            3,
            std::sync::Arc::new(
                super::Forms::open(tmp.path(), 3, &q.transformation_forms[&3]).unwrap(),
            ),
        );
        let ambiguous = reader
            .observe(
                &Frame {
                    id: 6,
                    png: read("s3"),
                    ..Default::default()
                },
                &duplicate,
            )
            .unwrap();
        assert_eq!(ambiguous.forms[2], None);
    }
}
