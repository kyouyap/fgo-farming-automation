//! INFO captures live for one roster/turn and are never written to disk.
use super::{Pixels, Rect, Template};
use crate::{
    config::{Color, ServantDetails, Similarity},
    vision::{Observation, TurnView},
};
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
const SUITS: [(Color, &str); 3] = [
    (Color::Arts, "arts"),
    (Color::Buster, "buster"),
    (Color::Quick, "quick"),
];
#[derive(Clone, Copy, Debug, PartialEq)]
enum NpReading {
    Visible(Color),
    Covered(u8),
}
impl NpReading {
    fn color(self) -> Option<Color> {
        match self {
            Self::Visible(c) => Some(c),
            Self::Covered(_) => None,
        }
    }
}
struct Splash {
    marks: Vec<(NpReading, Mark)>,
    observed: [Option<NpReading>; 3],
    hand: Option<TurnView>,
    direct: [bool; 3],
}
impl Splash {
    fn open(root: &Path, rect: [usize; 4], turns: &[u8]) -> Result<Self> {
        let mut marks: Vec<_> = SUITS
            .into_iter()
            .map(|(color, key)| {
                Ok((
                    NpReading::Visible(color),
                    Mark::load(root, &format!("np-{key}"), rect)?,
                ))
            })
            .collect::<Result<_>>()?;
        for &n in turns {
            marks.push((
                NpReading::Covered(n),
                Mark::load(root, &format!("np-change-{n}"), rect)?,
            ));
        }
        let direct = std::array::from_fn(|i| {
            SUITS
                .iter()
                .any(|(_, name)| root.join(format!("np-{}-{name}.png", i + 1)).is_file())
        });
        Ok(Self {
            marks,
            observed: [None; 3],
            hand: None,
            direct,
        })
    }
    fn identify(&self, frame: &Pixels, similarity: Similarity) -> Result<NpReading> {
        let mut hits = self.marks.iter().filter_map(|(color, mark)| {
            mark.1
                .locate(frame, mark.0, 0.97)
                .map(|m| (*color, m.score))
        });
        let (color, score) = hits.next().context("詳細の宝具色を確認できません")?;
        ensure!(
            hits.next().is_none() && score >= similarity.np_card_type(0.97),
            "詳細の宝具色が不明です"
        );
        Ok(color)
    }
    fn apply(&self, out: &mut Observation) -> Result<()> {
        let view = self.hand.as_ref().context("詳細の宝具色が未確認です")?;
        ensure!(view.continues(out), "宝具色の取得後に表示が変わりました");
        for i in 0..3 {
            let slot = (i + 1) as u8;
            if !out.nps.contains(&slot) && !out.spam_nps.contains(&slot) {
                continue;
            }
            let reading = self.observed[i].context("詳細の宝具色が不足しています")?;
            let NpReading::Visible(color) = reading else {
                // A positive counter only proves the splash is covered. Require
                // fresh, unique color evidence for this ready slot on every hand.
                ensure!(
                    self.direct[i] && out.np_colors[i].is_some(),
                    "変更中の宝具色を手札で確認できません"
                );
                continue;
            };
            if self.direct[i] || out.np_colors[i].is_some() {
                ensure!(
                    out.np_colors[i] == Some(color),
                    "詳細と手札の宝具色が一致しません"
                );
            } else {
                out.np_colors[i] = Some(color);
            }
        }
        Ok(())
    }
}

pub(crate) struct Reader {
    splash: Option<Splash>,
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
            splash: spec
                .np_color
                .map(|rect| Splash::open(root, rect, &spec.np_change_turns))
                .transpose()?,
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
        similarity: Similarity,
        root: &Path,
        frame: &Pixels,
        snapshot: bool,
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
        cache
            .as_mut()
            .unwrap()
            .observe(&p, out, similarity, snapshot)
    }
    fn observe(
        &mut self,
        p: &Pixels,
        out: &mut Observation,
        similarity: Similarity,
        snapshot: bool,
    ) -> Result<Option<[Template; 3]>> {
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
                    if let Some(splash) = &mut self.splash {
                        let color = splash.identify(p, similarity)?;
                        ensure!(
                            splash.observed[*i].is_none_or(|old| old == color),
                            "詳細確認中に宝具色が変化しました"
                        );
                        splash.observed[*i] = Some(color);
                        out.np_colors[*i] = color.color();
                        if let NpReading::Covered(n) = color {
                            out.detail_np_turns = Some(n);
                        }
                    }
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
                if let Some(splash) = &mut self.splash {
                    splash.observed = [None; 3];
                    splash.hand = None;
                }
                self.turn = Some(key);
                self.captured = Default::default();
            }
            if !self.open.iter().all(|m| m.present(p)) {
                if let Some(splash) = &mut self.splash {
                    splash.observed = [None; 3];
                    splash.hand = None;
                }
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
                if let Some(splash) = &mut self.splash {
                    splash.hand =
                        Some(TurnView::capture(out).context("宝具色を取得した戦闘が不明です")?);
                    out.np_colors = splash
                        .observed
                        .map(|reading| reading.and_then(NpReading::color));
                }
                out.details_ready = true;
                return Ok(portraits.try_into().ok());
            }
        } else if !matches!(
            out.screen.as_str(),
            "unknown" | "detail_info" | "detail_tab"
        ) {
            if let Some(splash) = &mut self.splash {
                if out.screen == "cards" {
                    if snapshot {
                        out.np_colors = [None; 3];
                    } else {
                        splash.apply(out)?;
                    }
                } else if out.screen != "loading" {
                    splash.hand = None;
                }
            }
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
                        geometry: crate::mirror::Geometry {
                            window: 1,
                            ..Default::default()
                        },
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

#[cfg(test)]
mod splash_tests {
    use super::*;
    use crate::vision::CaptureOrigins;

    #[test]
    fn splash_requires_one_matching_reference() {
        let tmp = tempfile::tempdir().unwrap();
        let path = |name: &str| tmp.path().join(format!("details-np-{name}.png"));
        for (i, (_, name)) in SUITS.iter().enumerate() {
            let mut encoder = png::Encoder::new(File::create(path(name)).unwrap(), 18, 18);
            encoder.set_color(png::ColorType::Grayscale);
            let data: Vec<_> = (0..324)
                .map(|j| (j * (37 + i * 49) + j / 19 * 17) as u8)
                .collect();
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&data)
                .unwrap();
        }
        let read = || Splash::open(tmp.path(), [0, 0, 18, 18], &[]).unwrap();
        let splash = read();
        let mark = |name: &str| Pixels::read(File::open(path(name)).unwrap()).unwrap();
        for (color, name) in SUITS {
            assert_eq!(
                splash.identify(&mark(name), Similarity::default()).unwrap(),
                NpReading::Visible(color)
            );
        }
        std::fs::copy(path("arts"), path("change-2")).unwrap();
        let changed = Splash::open(tmp.path(), [0, 0, 18, 18], &[2]).unwrap();
        assert!(
            changed
                .identify(&mark("arts"), Similarity::default())
                .is_err()
        );
        std::fs::copy(path("arts"), path("quick")).unwrap();
        assert!(
            read()
                .identify(&mark("arts"), Similarity::default())
                .is_err()
        );
    }

    #[test]
    fn splash_binds_ready_slots_to_verified_turn_and_checks_direct_colors() {
        let mut o = Observation {
            wave: Some(1),
            turn: Some(2),
            nps: vec![1],
            spam_nps: vec![3],
            capture_origins: Some(CaptureOrigins {
                skills: 2,
                master: 1,
                cards: 3,
            }),
            ..Default::default()
        };
        o.geometry.window = 1;
        let mut splash = Splash {
            marks: vec![],
            hand: TurnView::capture(&o),
            observed: [Color::Arts, Color::Buster, Color::Quick]
                .map(|c| Some(NpReading::Visible(c))),
            direct: [true, false, false],
        };
        assert!(splash.apply(&mut o).is_err());
        o.np_colors[0] = Some(Color::Quick);
        assert!(splash.apply(&mut o).is_err());
        o.np_colors[0] = Some(Color::Arts);
        splash.apply(&mut o).unwrap();
        assert_eq!(o.np_colors, [Some(Color::Arts), None, Some(Color::Quick)]);
        splash.observed[0] = Some(NpReading::Covered(2));
        o.np_colors[0] = None;
        assert!(splash.apply(&mut o).is_err());
        o.np_colors[0] = Some(Color::Buster);
        splash.apply(&mut o).unwrap();
        assert_eq!(o.np_colors[0], Some(Color::Buster));
        splash.direct[0] = false;
        assert!(splash.apply(&mut o).is_err());
        splash.direct[0] = true;
        o.geometry.window = 2;
        assert!(splash.apply(&mut o).is_err());
        o.geometry.window = 1;
        o.turn = Some(3);
        assert!(splash.apply(&mut o).is_err());
        o.turn = None;
        splash.hand = None;
        assert!(splash.apply(&mut o).is_err());
    }
}
