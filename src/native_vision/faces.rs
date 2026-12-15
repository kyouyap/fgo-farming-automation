use super::{Pixels, Rect, Template};
use crate::{
    mirror::Geometry,
    vision::{CaptureOrigins, Observation},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

const FIELD_CENTERS: [usize; 3] = [94, 267, 438];
const NP_CENTERS: [usize; 3] = [222, 346, 474];

fn name_areas(origin: usize) -> [Rect; 3] {
    FIELD_CENTERS.map(|x| Rect(origin + x - 20, 405, 88, 16))
}

fn cast_actor_template(root: &Path, actor: &str, dimmed: bool) -> Result<Template> {
    let path = root.join(format!("cast-actor-{actor}.png"));
    let read = || -> Result<Template> {
        let pixels = Pixels::read(File::open(&path)?)?;
        ensure!(
            [pixels.width, pixels.height] == [82, 12],
            "発動元の手本は82×12が必要です"
        );
        let pixels = if dimmed { pixels.dimmed(70) } else { pixels };
        Template::new(&pixels).context("発動元の名前が不鮮明です")
    };
    read().with_context(|| path.display().to_string())
}

pub(crate) fn validate_cast_actor(root: &Path, actor: &str) -> Result<()> {
    cast_actor_template(root, actor, false)?;
    cast_actor_template(root, actor, true)?;
    Ok(())
}

pub(super) fn observe_cast_actors(
    frame: &Pixels,
    root: &Path,
    actors: &std::collections::BTreeSet<String>,
    out: &mut Observation,
) -> Result<()> {
    let Some(origins) = &out.capture_origins else {
        return Ok(());
    };
    if actors.is_empty() || !matches!(out.screen.as_str(), "battle" | "cards") {
        return Ok(());
    }
    let areas = name_areas(origins.skills as usize);
    let mut votes: [Vec<(&str, bool)>; 3] = Default::default();
    for actor in actors {
        let name = cast_actor_template(root, actor, out.screen == "cards")?;
        let scores = areas.map(|area| name.locate_best(frame, area, 0.77).map(|m| m.score));
        let unique = scores.iter().flatten().count() == 1;
        for (slot, score) in scores.into_iter().enumerate() {
            if let Some(score) = score {
                votes[slot].push((actor, unique && score >= 0.94));
            }
        }
    }
    out.front_actors = votes.map(|v| match v.as_slice() {
        [(id, true)] => Some((*id).to_owned()),
        _ => None,
    });
    Ok(())
}

pub struct SupportCardBadges {
    hud: Template,
    card: Template,
}

impl std::fmt::Debug for SupportCardBadges {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SupportCardBadges").finish_non_exhaustive()
    }
}

impl SupportCardBadges {
    pub(crate) fn open(root: &Path) -> Result<Self> {
        let load = |name: &str, width: std::ops::RangeInclusive<usize>| {
            let path = root.join(format!("card-support-{name}.png"));
            let pixels =
                Pixels::read(File::open(&path).with_context(|| path.display().to_string())?)
                    .with_context(|| path.display().to_string())?;
            ensure!(
                width.contains(&pixels.width) && (6..=28).contains(&pixels.height),
                "サポート印の手本の寸法が不正です {}",
                path.display()
            );
            Template::new(&pixels)
                .with_context(|| format!("サポート印の手本が不鮮明です {}", path.display()))
        };
        Ok(Self {
            hud: load("hud", 30..=85)?,
            card: load("face", 16..=65)?,
        })
    }

    fn slot(&self, frame: &Pixels, origin: usize) -> Option<usize> {
        let mut matching = FIELD_CENTERS.into_iter().enumerate().filter(|&(_, x)| {
            self.hud
                .locate(frame, Rect(origin + x - 46, 220, 145, 69), 0.94)
                .is_some()
        });
        let (slot, _) = matching.next()?;
        matching.next().is_none().then_some(slot)
    }

    fn is_tagged(&self, frame: &Pixels, origin: usize, index: usize) -> bool {
        let left = origin + (index * 697 + 2) / 5;
        self.card
            .locate(frame, Rect(left + 60, 222, 77, 82), 0.94)
            .is_some()
    }
}

struct OwnerTemplate {
    name: Template,
    portrait: Template,
}

pub(crate) struct OwnerTemplates(Vec<OwnerTemplate>);

impl OwnerTemplates {
    pub(crate) fn open(root: &Path, allow_reserves: bool) -> Result<Self> {
        let slot = |n| -> Result<OwnerTemplate> {
            let load = |part, size| -> Result<Template> {
                let path = root.join(format!("card-owner-{n}-{part}.png"));
                let pixels =
                    Pixels::read(File::open(&path).with_context(|| path.display().to_string())?)
                        .with_context(|| path.display().to_string())?;
                ensure!(
                    [pixels.width, pixels.height] == size,
                    "前衛手本の寸法が不正です {}",
                    path.display()
                );
                Template::new(&pixels)
                    .with_context(|| format!("前衛手本が不鮮明です {}", path.display()))
            };
            Ok(OwnerTemplate {
                name: load("name", [82, 12])?,
                portrait: load("face", [23, 25])?,
            })
        };
        let mut entries = vec![slot(1)?, slot(2)?, slot(3)?];
        if allow_reserves {
            for n in 4..=6 {
                if ["name", "face"]
                    .iter()
                    .any(|part| root.join(format!("card-owner-{n}-{part}.png")).exists())
                {
                    entries.push(slot(n)?);
                }
            }
        }
        Ok(Self(entries))
    }

    fn match_roster(self, frame: &Pixels, areas: &[Rect; 3]) -> Option<[Template; 3]> {
        for (i, entry) in self.0.iter().enumerate() {
            entry.name.locate(frame, areas[i], 0.94)?;
            if areas.iter().enumerate().any(|(other, &area)| {
                i != other && entry.name.locate_best(frame, area, 0.77).is_some()
            }) {
                return None;
            }
        }
        self.0
            .into_iter()
            .map(|entry| entry.portrait)
            .collect::<Vec<_>>()
            .try_into()
            .ok()
    }

    fn match_flexible_roster(self, frame: &Pixels, areas: &[Rect; 3]) -> Option<[Template; 3]> {
        let mut portraits: [Option<Template>; 3] = Default::default();
        for entry in self.0 {
            let mut matches = areas.iter().enumerate().filter_map(|(i, &area)| {
                Some((i, entry.name.locate_best(frame, area, 0.77)?.score))
            });
            if let Some((i, score)) = matches.next() {
                if matches.next().is_some() || score < 0.94 || portraits[i].is_some() {
                    return None;
                }
                portraits[i] = Some(entry.portrait);
            }
        }
        let [a, b, c] = portraits;
        Some([a?, b?, c?])
    }
}

enum Portraits {
    ReadyNp([Option<Template>; 3]),
    Registered([Template; 3]),
    Details([Template; 3]),
    BadgeOnly,
}

pub(super) struct Faces {
    roster: [Template; 3],
    portraits: Portraits,
    geometry: Geometry,
    origins: CaptureOrigins,
    canvas: Option<[u32; 4]>,
    support_slot: Option<usize>,
    root: PathBuf,
    id: u64,
    picks: u8,
}

impl Faces {
    pub(super) fn set_details(&mut self, portraits: [Template; 3]) {
        self.portraits = Portraits::Details(portraits);
    }
    pub(super) fn observe(
        previous: Option<Self>,
        frame: &Pixels,
        root: &Path,
        registered: bool,
        flexible: bool,
        badges: Option<&SupportCardBadges>,
        out: &mut Observation,
    ) -> Option<Self> {
        let origins = out.capture_origins.as_ref()?;
        let skills = origins.skills as usize;
        let cards = origins.cards as usize;
        let name_search = name_areas(skills);
        if out.screen == "battle" && out.wave.is_some() && out.turn.is_some() {
            // The cards screen dims the persistent HUD, including these name strips.
            let [a, b, c] = FIELD_CENTERS.map(|x| {
                Template::new(&frame.patch(Rect(skills + x - 17, 407, 82, 12))?.dimmed(70))
            });
            let matched = (registered || flexible)
                .then(|| OwnerTemplates::open(root, flexible).ok())
                .flatten()
                .and_then(|templates| {
                    if flexible {
                        templates.match_flexible_roster(frame, &name_search)
                    } else {
                        templates.match_roster(frame, &name_search)
                    }
                });
            let support_slot = badges
                .filter(|_| !out.screen_overlap && out.geometry.window != 0)
                .and_then(|badges| badges.slot(frame, skills));
            let portraits = match matched {
                Some(portraits) => Portraits::Registered(portraits),
                None if !registered => Portraits::ReadyNp(Default::default()),
                None if support_slot.is_some() => Portraits::BadgeOnly,
                None => return None,
            };
            return Some(Self {
                roster: [a?, b?, c?],
                portraits,
                geometry: out.geometry.clone(),
                origins: origins.clone(),
                canvas: out.mirror_canvas,
                support_slot,
                root: root.into(),
                id: out.id,
                picks: 0,
            });
        }
        let mut hand = previous?;
        if out.screen != "cards"
            || out.geometry != hand.geometry
            || origins != &hand.origins
            || out.mirror_canvas != hand.canvas
            || root != hand.root
            || out.id <= hand.id
            || out.picks < hand.picks
            || (!flexible
                && registered
                    != matches!(
                        hand.portraits,
                        Portraits::Registered(_) | Portraits::BadgeOnly
                    ))
        {
            return None;
        }

        let mut unique = [true; 3];
        for (i, name) in hand.roster.iter().enumerate() {
            name.locate_best(frame, name_search[i], 0.94)?;
            for (other, &area) in name_search.iter().enumerate() {
                if i != other && name.locate_best(frame, area, 0.77).is_some() {
                    unique[i] = false;
                    unique[other] = false;
                }
            }
        }

        // After the first pick the NP art can be covered by card-chain effects.
        if out.picks == 0
            && let Portraits::ReadyNp(portraits) = &mut hand.portraits
        {
            *portraits = std::array::from_fn(|i| {
                if !out.nps.contains(&(i as u8 + 1)) {
                    return None;
                }
                let x = cards + NP_CENTERS[i] - 12;
                Template::new(&frame.patch(Rect(x, 100, 23, 25))?)
            });
        }

        out.card_owner_roster_verified =
            matches!(
                hand.portraits,
                Portraits::Registered(_) | Portraits::Details(_)
            ) && unique.into_iter().all(|has_unique_name| has_unique_name);
        out.card_owners = std::array::from_fn(|index| {
            out.cards[index]?;
            let area = Rect(cards + index * 697 / 5 + 24, 240, 90, 70);
            let scores = std::array::from_fn(|i| {
                let portrait = match &hand.portraits {
                    Portraits::ReadyNp(portraits) => portraits[i].as_ref(),
                    Portraits::Registered(portraits) | Portraits::Details(portraits) => {
                        Some(&portraits[i])
                    }
                    Portraits::BadgeOnly => None,
                };
                portrait
                    .and_then(|p| p.locate_best(frame, area, 0.80))
                    .map_or(0.0, |hit| hit.score)
            });
            let portrait_owner = owner(scores, unique);
            if badges.is_some_and(|badges| badges.is_tagged(frame, cards, index)) {
                let support = hand.support_slot?;
                let slot = support as u8 + 1;
                (!out.screen_overlap && portrait_owner.is_none_or(|portrait| portrait == slot))
                    .then_some(slot)
            } else {
                portrait_owner
            }
        });
        hand.id = out.id;
        hand.picks = out.picks;
        Some(hand)
    }
}

fn owner(scores: [f64; 3], unique: [bool; 3]) -> Option<u8> {
    scores
        .iter()
        .enumerate()
        .find(|&(i, &score)| {
            unique[i]
                && score >= 0.90
                && scores
                    .iter()
                    .enumerate()
                    .all(|(j, &other)| i == j || score - other >= 0.08)
        })
        .map(|(i, _)| i as u8 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Decision, Intent, battle,
        catalog::Catalog,
        config::{self, Action},
        native_vision::live::LiveReader,
        vision::Frame,
    };
    use std::{fs, path::Path};

    #[test]
    fn ambiguous_and_unverified_portraits_do_not_assign_a_slot() {
        assert_eq!(owner([0.92, 0.88, 0.0], [true; 3]), None);
        assert_eq!(owner([0.89, 0.47, 0.0], [true; 3]), None);
        assert_eq!(owner([0.98, 0.47, 0.0], [false, true, false]), None);
        assert_eq!(owner([0.98, 0.47, 0.0], [true; 3]), Some(1));
    }

    #[test]
    fn borrowed_cards_require_both_labels_in_the_same_view() {
        use crate::config::Color::Arts;
        use std::io::Cursor;

        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let pattern = |seed: u32, count| {
            let mut state = seed;
            std::iter::repeat_with(|| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 24) as u8
            })
            .take(count)
            .collect::<Vec<_>>()
        };
        let png = |width, height, pixels: &[u8]| {
            let mut result = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut result, width, height);
                encoder.set_color(png::ColorType::Grayscale);
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(pixels)
                    .unwrap();
            }
            result
        };
        let hud_badge = pattern(1, 48 * 15);
        let face_badge = pattern(2, 25 * 10);
        fs::write(root.join("card-support-hud.png"), png(48, 15, &hud_badge)).unwrap();
        assert!(SupportCardBadges::open(root).is_err());
        fs::write(root.join("card-support-face.png"), png(25, 10, &face_badge)).unwrap();
        let badges = SupportCardBadges::open(root).unwrap();

        let name = pattern(3, 82 * 12);
        let dimmed = name
            .iter()
            .map(|&b| ((u16::from(b) * 70 + 50) / 100) as u8)
            .collect::<Vec<_>>();
        let portrait = pattern(4, 23 * 25);
        for slot in 1..=3 {
            fs::write(
                root.join(format!("card-owner-{slot}-name.png")),
                png(82, 12, &name),
            )
            .unwrap();
            fs::write(
                root.join(format!("card-owner-{slot}-face.png")),
                png(23, 25, &portrait),
            )
            .unwrap();
        }
        let frame = |hud_slots: &[usize], tagged_cards: &[usize], cards: bool| {
            let mut pixels = vec![47; 868 * 440];
            let mut stamp = |x, y, width, data: &[u8]| {
                for (row, line) in data.chunks_exact(width).enumerate() {
                    let start = (y + row) * 868 + x;
                    pixels[start..start + width].copy_from_slice(line);
                }
            };
            for x in FIELD_CENTERS {
                stamp(98 + x - 17, 407, 82, if cards { &dimmed } else { &name });
            }
            for &slot in hud_slots {
                stamp(98 + FIELD_CENTERS[slot], 241, 48, &hud_badge);
            }
            if cards {
                for index in 0..5 {
                    let left = 98 + index * 697 / 5;
                    stamp(left + 40, 271, 23, &portrait);
                    if tagged_cards.contains(&index) {
                        stamp(left + 105, 259, 25, &face_badge);
                    }
                }
            }
            Pixels::read(Cursor::new(png(868, 440, &pixels))).unwrap()
        };

        let quest = config::parse(
            "version: 1
quest: q
party: p
runs: 1
mirrored: true
support: {}
treat_support_like_own_servant: false
card_owner_priority: [2]
turns: [{wave: 1, actions: []}]",
        )
        .unwrap();
        let observation = |window| Observation {
            id: 1,
            geometry: Geometry {
                window,
                ..Default::default()
            },
            screen: "battle".into(),
            wave: Some(1),
            turn: Some(1),
            master_open: Some(false),
            capture_origins: Some(CaptureOrigins {
                skills: 98,
                master: 98,
                cards: 98,
            }),
            ..Default::default()
        };
        for (hud_slots, tagged_cards, recognition, window, registered, selectable) in [
            (&[1][..], &[1, 3, 4][..], Some(&badges), 1, false, true),
            (&[1][..], &[1, 3, 4][..], Some(&badges), 1, true, true),
            (&[1][..], &[1, 3, 4][..], None, 1, false, false),
            (&[][..], &[1, 3, 4][..], Some(&badges), 1, false, false),
            (&[0, 1][..], &[1, 3, 4][..], Some(&badges), 1, false, false),
            (&[1][..], &[1, 3, 4][..], Some(&badges), 2, false, false),
            (&[1][..], &[1, 4][..], Some(&badges), 1, false, false),
        ] {
            let mut hud = observation(1);
            let faces = Faces::observe(
                None,
                &frame(hud_slots, &[], false),
                root,
                registered,
                false,
                recognition,
                &mut hud,
            );
            let mut hand = Observation {
                id: 2,
                screen: "cards".into(),
                cards: [Some(Arts); 5],
                turn: None,
                wave: None,
                ..observation(window)
            };
            Faces::observe(
                faces,
                &frame(&[], tagged_cards, true),
                root,
                registered,
                false,
                recognition,
                &mut hand,
            );
            assert!(!hand.card_owner_roster_verified);
            let mut battle = battle::Battle::default();
            assert_eq!(
                battle::next(&quest, &mut battle, &hud),
                Decision::Act(Intent::Attack)
            );
            let next = battle::next(&quest, &mut battle, &hand);
            if selectable {
                assert_eq!(hand.card_owners, [None, Some(2), None, Some(2), Some(2)]);
                assert_eq!(next, Decision::Act(Intent::Card(2)));
            } else {
                assert!(matches!(next, Decision::Stop(_)));
            }
        }
    }

    #[test]
    #[ignore = "requires local JP battle and selection captures"]
    fn registered_faces_allow_shuffling_when_the_only_ready_np_has_no_face_card() {
        use crate::{catalog, mirror::guard, native_vision::pixels::decode};
        use std::io::Cursor;

        let data = std::env::var_os("FGO_FACE_FRAMES").expect("FGO_FACE_FRAMES");
        let source = Path::new(&data).canonicalize().unwrap();
        let local = tempfile::tempdir().unwrap();
        let templates = local.path().join("templates");
        fs::create_dir(&templates).unwrap();
        for entry in fs::read_dir(source.join("templates-karna"))
            .unwrap()
            .flatten()
        {
            if entry.path().is_file() {
                fs::copy(entry.path(), templates.join(entry.file_name())).unwrap();
            }
        }
        for prefix in ["master-ready", "master-spent"] {
            fs::copy(
                templates.join(format!("{prefix}-1.png")),
                templates.join(format!("{prefix}-3.png")),
            )
            .unwrap();
        }
        fs::write(
            local.path().join("catalog.json"),
            r#"{"parties":{"p":"party.png"}}"#,
        )
        .unwrap();
        fs::copy(
            templates.join("preview-party.png"),
            local.path().join("party.png"),
        )
        .unwrap();
        let fixture = |name: &str| {
            let png = fs::read(source.join("verify2").join(format!("{name}.png"))).unwrap();
            let (info, bytes) = decode(Cursor::new(&png)).unwrap();
            let area = Rect(0, 0, info.width as usize, info.height as usize);
            Pixels::rgb(&info, &bytes, area, [868, 440]).unwrap()
        };
        let png = |rgb: &[u8], width: usize, height: usize| {
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, width as u32, height as u32);
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(rgb)
                .unwrap();
            bytes
        };
        let crop = |rgb: &[u8], area: Rect| Pixels::resize_rgb(rgb, 868, area, [area.2, area.3]);
        let save = |name: &str, rgb: &[u8], area: Rect| {
            fs::write(templates.join(name), png(&crop(rgb, area), area.2, area.3)).unwrap();
        };

        let hud = fixture("k-initial");
        let cards = fixture("k-cards");
        save("preview-card-back.png", &cards, Rect(738, 385, 32, 24));
        let q = config::parse(
            "version: 1
quest: q
party: p
runs: 1
mirrored: true
support: {max_refreshes: 0}
shuffle: {wave: 1, when: no_np_matching}
turns: [{wave: 1, actions: [{np: 1}]}]",
        )
        .unwrap();
        let incomplete = catalog::resolve(&q, local.path()).unwrap();
        let error = incomplete.preflight(&q).unwrap_err();
        assert!(format!("{error:#}").contains("card-owner-1-name.png"));
        for (slot, (cx, x)) in FIELD_CENTERS.into_iter().zip([415, 276, 135]).enumerate() {
            let n = slot + 1;
            save(
                &format!("card-owner-{n}-name.png"),
                &hud,
                Rect(43 + cx - 17, 407, 82, 12),
            );
            save(
                &format!("card-owner-{n}-face.png"),
                &cards,
                Rect(x, 265, 23, 25),
            );
        }
        save("cast-actor-first.png", &hud, Rect(120, 407, 82, 12));
        let catalog = catalog::resolve(&q, local.path()).unwrap();
        catalog.preflight(&q).unwrap();
        let (catalog, _frozen) = catalog.pin(&q, local.path()).unwrap();

        let geometry = Geometry {
            window: 1,
            pixels: [868, 440],
            points_size: [868, 440],
            ..Default::default()
        };
        let frame = |id, rgb: &[u8]| Frame {
            id,
            geometry: geometry.clone(),
            png: png(rgb, 868, 440),
        };
        let mut reader = LiveReader::default();
        let before = reader.observe(&frame(1, &hud), &catalog).unwrap();
        let original = reader.observe(&frame(2, &cards), &catalog).unwrap();
        assert_eq!(
            original.card_owners,
            [Some(3), Some(2), Some(1), Some(3), Some(2)]
        );
        let mut kept = battle::Battle::default();
        assert_eq!(
            battle::next(&q, &mut kept, &before),
            Decision::Act(Intent::Attack)
        );
        assert_eq!(
            battle::next(&q, &mut kept, &original),
            Decision::Act(Intent::Np(1))
        );

        // Private JP HUD and cards, with synthetic detail dialogs. No slot
        // portraits are loaded from card-owner files on this path.
        let mut dynamic = catalog.clone();
        dynamic.use_card_owner_templates = false;
        let mut quest = q.clone();
        let spec = config::ServantDetails {
            open: [[34, 368, 82, 12], [207, 368, 82, 12], [378, 368, 82, 12]],
            identity: [300, 40, 82, 12],
            close: [595, 220, 24, 24],
            tab: [112, 50, 25, 20],
            info: [112, 50, 25, 20],
            face: [142, 150],
            np_change_turns: vec![],
            np_color: Some([250, 180, 23, 25]),
        };
        let dir = tempfile::tempdir().unwrap();
        for item in fs::read_dir(&catalog.templates).unwrap().flatten() {
            let name = item.file_name();
            if item.path().is_file() && !name.to_string_lossy().starts_with("card-owner-") {
                fs::copy(item.path(), dir.path().join(name)).unwrap();
            }
        }
        dynamic.templates = dir.path().into();
        dynamic.servant_details = Some(spec.clone());
        quest.servant_details = Some(spec.clone());
        quest.shuffle.as_mut().unwrap().when = config::ShuffleWhen::NoEffective;
        let mut base = vec![0; 868 * 440 * 3];
        let patch =
            |image: &mut [u8], area: [usize; 4], origin: &[u8], source: Rect, label: &str| {
                let [x, y, w, h] = area;
                let piece = crop(origin, source);
                fs::write(
                    dir.path().join(format!("details-{label}.png")),
                    png(&piece, w, h),
                )
                .unwrap();
                for (j, line) in piece.chunks_exact(w * 3).enumerate() {
                    let start = ((y + 39 + j) * 868 + x + 86) * 3;
                    image[start..start + line.len()].copy_from_slice(line);
                }
            };
        patch(
            &mut base,
            spec.close,
            &cards,
            Rect(250, 265, 24, 24),
            "close",
        );
        let mut tab = base.clone();
        patch(&mut tab, spec.tab, &cards, Rect(500, 265, 25, 20), "tab");
        patch(&mut base, spec.info, &cards, Rect(600, 265, 25, 20), "info");
        let dialogs: Vec<_> = [415, 276, 135]
            .into_iter()
            .enumerate()
            .map(|(i, x)| {
                let [left, y, w, h] = spec.open[i];
                let label = Rect(left + 86, y + 39, w, h);
                let mut info = base.clone();
                let mut menu = tab.clone();
                for p in [&mut info, &mut menu] {
                    patch(
                        p,
                        spec.identity,
                        &hud,
                        label,
                        &format!("identity-{}", i + 1),
                    );
                }
                fs::copy(
                    dir.path().join(format!("details-identity-{}.png", i + 1)),
                    dir.path().join(format!("details-open-{}.png", i + 1)),
                )
                .unwrap();
                patch(
                    &mut info,
                    [142, 150, 23, 25],
                    &cards,
                    Rect(x, 265, 23, 25),
                    "fixture",
                );
                patch(
                    &mut info,
                    spec.np_color.unwrap(),
                    &cards,
                    Rect(x, 265, 23, 25),
                    &format!("np-{}", ["arts", "buster", "quick"][i]),
                );
                (menu, info)
            })
            .collect();
        let saved_hand = frame(1, &cards);
        let snapshot = Frame {
            geometry: Geometry::default(),
            ..saved_hand.clone()
        };
        let diagnosed = crate::vision::Vision::for_snapshot(Default::default())
            .unwrap()
            .observe(&snapshot, &dynamic)
            .unwrap();
        assert_eq!(diagnosed.screen, "cards");
        assert!(!diagnosed.nps.is_empty());
        assert_eq!(diagnosed.np_colors, [None; 3]);
        assert!(
            LiveReader::default()
                .observe(&saved_hand, &dynamic)
                .unwrap_err()
                .to_string()
                .contains("詳細の宝具色が未確認")
        );

        let mut state = battle::Battle::default();
        let mut vision = LiveReader::default();
        let scan = |vision: &mut LiveReader,
                    state: &mut battle::Battle,
                    id: &mut u64,
                    dialogs: &[(Vec<u8>, Vec<u8>)]| {
            for (i, (menu, info)) in dialogs.iter().enumerate() {
                let n = (i + 1) as u8;
                for (image, intent) in [
                    (&hud, Intent::DetailOpen(n)),
                    (menu, Intent::DetailInfo(n)),
                    (info, Intent::DetailClose(n)),
                ] {
                    let o = vision.observe(&frame(*id, image), &dynamic).unwrap();
                    assert_eq!(
                        battle::next(&quest, state, &o),
                        Decision::Act(intent.clone()),
                        "screen {} slot {:?}",
                        o.screen,
                        o.detail_slot
                    );
                    let check = vision.observe(&frame(*id + 1, image), &dynamic).unwrap();
                    guard(&o, &check, intent).unwrap();
                    *id += 2;
                }
            }
            let seen = vision.observe(&frame(*id, &hud), &dynamic).unwrap();
            *id += 1;
            assert!(seen.details_ready);
            assert_eq!(
                battle::next(&quest, state, &seen),
                Decision::Act(Intent::Attack)
            );
            seen
        };

        let mut id = 10;
        let seen = scan(&mut vision, &mut state, &mut id, &dialogs);
        use crate::config::Color::{Arts, Buster, Quick};
        assert_eq!(seen.np_colors, [Some(Arts), Some(Buster), Some(Quick)]);
        let mut dealt = vision.observe(&frame(id, &cards), &dynamic).unwrap();
        id += 1;
        assert_eq!(dealt.card_owners, original.card_owners);
        assert!(!dealt.nps.is_empty());
        for n in &dealt.nps {
            let i = usize::from(*n) - 1;
            assert_eq!(dealt.np_colors[i], seen.np_colors[i]);
        }
        // Supply known neutral affinities to force NoEffective independently of
        // the appearance of the saved hand.
        dealt.card_affinities = [Some(config::Affinity::Normal); 5];
        assert_eq!(
            battle::next(&quest, &mut state, &dealt),
            Decision::Act(Intent::CardBack)
        );

        let mut returned = vision.observe(&frame(id, &hud), &dynamic).unwrap();
        id += 1;
        assert!(!returned.details_ready);
        assert_eq!(returned.np_colors, [None; 3]);
        assert_eq!(
            battle::next(&quest, &mut state, &returned),
            Decision::Act(Intent::MasterMenu(true))
        );
        // Keep the verified HUD and simulate the Master skill's feedback.
        returned.id = id;
        id += 1;
        returned.master_open = Some(true);
        returned.master_ready = vec![3];
        assert_eq!(
            battle::next(&quest, &mut state, &returned),
            Decision::Act(Intent::MasterSkill(3))
        );
        returned.id = id;
        id += 1;
        returned.master_ready.clear();
        returned.master_spent = vec![3];
        assert_eq!(
            battle::next(&quest, &mut state, &returned),
            Decision::Act(Intent::MasterMenu(false))
        );

        // Only the fresh INFO scan can provide this changed color.
        let mut refreshed = dialogs.clone();
        let [x, y, w, h] = spec.np_color.unwrap();
        let splash = crop(&dialogs[1].1, Rect(86 + x, 39 + y, w, h));
        for (row, pixels) in splash.chunks_exact(w * 3).enumerate() {
            let start = ((39 + y + row) * 868 + 86 + x) * 3;
            refreshed[0].1[start..start + pixels.len()].copy_from_slice(pixels);
        }
        let seen = scan(&mut vision, &mut state, &mut id, &refreshed);
        assert_eq!(seen.np_colors, [Some(Buster), Some(Buster), Some(Quick)]);
        let mut dealt = vision.observe(&frame(id, &cards), &dynamic).unwrap();
        dealt.card_affinities = [Some(config::Affinity::Normal); 5];
        assert_eq!(dealt.np_colors[0], Some(Buster));
        assert_eq!(dealt.card_owners, original.card_owners);
        assert_eq!(
            battle::next(&quest, &mut state, &dealt),
            Decision::Act(Intent::Np(1))
        );

        // A counter covers the splash. A current hand, never the banner
        // itself or the previous turn, must identify the changed type.
        let mut covered = dynamic.clone();
        covered.track_np_colors = true;
        covered.servant_details.as_mut().unwrap().np_change_turns = vec![2];
        let mut temporary = dialogs.clone();
        patch(
            &mut temporary[0].1,
            spec.np_color.unwrap(),
            &cards,
            Rect(550, 300, 23, 25),
            "np-change-2",
        );
        let replay = || {
            let mut fresh = LiveReader::default();
            let mut id = 100;
            for (i, (menu, info)) in temporary.iter().enumerate() {
                for image in [&hud, menu, info] {
                    let o = fresh.observe(&frame(id, image), &covered).unwrap();
                    if o.screen == "detail_info" {
                        assert_eq!(o.detail_np_turns, (i == 0).then_some(2));
                    }
                    id += 1;
                }
            }
            let ready = fresh.observe(&frame(id, &hud), &covered).unwrap();
            assert!(ready.details_ready);
            assert_eq!(ready.np_colors[0], None);
            fresh.observe(&frame(id + 1, &cards), &covered)
        };
        assert!(replay().unwrap_err().to_string().contains("手札で確認"));
        let marker = Pixels::resize_rgb(&cards, 868, Rect(336, 161, 24, 40), [66, 110]);
        fs::write(dir.path().join("np-1-buster.png"), png(&marker, 66, 110)).unwrap();
        assert_eq!(replay().unwrap().np_colors[0], Some(Buster));
        let mut blank = dialogs[0].1.clone();
        for y in 189..214 {
            blank[(y * 868 + 228) * 3..(y * 868 + 251) * 3].fill(0);
        }
        let mut another = LiveReader::default();
        another.observe(&frame(1, &hud), &dynamic).unwrap();
        assert!(another.observe(&frame(2, &blank), &dynamic).is_err());
        let mut no_match = cards.clone();
        let blond = crop(&cards, Rect(249, 240, 90, 65));
        for (j, row) in blond.chunks_exact(90 * 3).enumerate() {
            let i = ((240 + j) * 868 + 388) * 3;
            no_match[i..i + row.len()].copy_from_slice(row);
        }
        for y in 100..168 {
            no_match[(y * 868 + 519) * 3..(y * 868 + 601) * 3].fill(0);
        }
        let hand = reader.observe(&frame(3, &no_match), &catalog).unwrap();
        assert_eq!(hand.nps, [1]);
        assert_eq!(
            hand.card_owners,
            [Some(3), Some(2), Some(2), Some(3), Some(2)]
        );
        let mut battle = battle::Battle::default();
        assert_eq!(
            battle::next(&q, &mut battle, &before),
            Decision::Act(Intent::Attack)
        );
        assert_eq!(
            battle::next(&q, &mut battle, &hand),
            Decision::Act(Intent::CardBack)
        );
        let latest = reader.observe(&frame(4, &no_match), &catalog).unwrap();
        assert!(guard(&hand, &latest, Intent::CardBack).is_ok());

        let catalog = Catalog {
            cast_actors: ["first".to_owned()].into(),
            ..catalog
        };
        let active = reader.observe(&frame(5, &hud), &catalog).unwrap();
        assert_eq!(active.front_actors, [Some("first".into()), None, None]);
        let active_cards = reader.observe(&frame(6, &cards), &catalog).unwrap();
        assert_eq!(active_cards.front_actors, active.front_actors);

        let mut wrong_hud = hud;
        for y in 407..419 {
            let start = (y * 868 + 120) * 3;
            wrong_hud.copy_within(start..start + 82 * 3, (y * 868 + 293) * 3);
        }
        let duplicate = reader.observe(&frame(7, &wrong_hud), &catalog).unwrap();
        assert_eq!(duplicate.screen, "battle");
        assert_eq!(duplicate.front_actors, [None, None, None]);
        assert!(guard(&active, &duplicate, Intent::Skill(1, 1)).is_err());
        let unverified = reader.observe(&frame(8, &no_match), &catalog).unwrap();
        assert_eq!(unverified.card_owners, [None; 5]);
        assert!(guard(&hand, &unverified, Intent::CardBack).is_err());
    }

    #[test]
    #[ignore = "requires local JP battle and selection captures"]
    fn saved_faces_follow_the_active_roster_and_the_selected_np() {
        let data = std::env::var_os("FGO_FACE_FRAMES").expect("FGO_FACE_FRAMES");
        let local = Path::new(&data);
        let mut reader = LiveReader::default();
        let mut id = 0;
        let mut observe = |variant: &str, name: &str| {
            id += 1;
            reader
                .observe(
                    &Frame {
                        id,
                        png: fs::read(local.join("verify2").join(format!("{name}.png"))).unwrap(),
                        geometry: Geometry {
                            window: 1,
                            ..Default::default()
                        },
                    },
                    &Catalog {
                        mirrored: true,
                        track_card_owners: true,
                        templates: local.join(format!("templates-{variant}")),
                        ..Default::default()
                    },
                )
                .unwrap()
        };

        let karna = [Some(3), None, Some(1), Some(3), None];
        let melu = [Some(3), Some(1), Some(1), None, None];
        assert_eq!(observe("karna", "k-cards").card_owners, [None; 5]);
        let mut quest = config::parse(include_str!("../../examples/lancer-vi.yaml")).unwrap();
        quest.card_owner_priority = vec![1, 3];
        quest.turns[0].actions = vec![Action::Np { np: 3 }, Action::Np { np: 1 }];
        let mut battle = battle::Battle::default();
        let hud = observe("karna", "k-initial");
        assert_eq!(
            battle::next(&quest, &mut battle, &hud),
            Decision::Act(Intent::Attack)
        );
        for (frame, expected) in [
            ("k-cards", Intent::Np(3)),
            ("k-np3", Intent::Np(1)),
            ("k-np1", Intent::Card(3)),
        ] {
            let hand = observe("karna", frame);
            assert_eq!(hand.card_owners, karna);
            assert_eq!(
                battle::next(&quest, &mut battle, &hand),
                Decision::Act(expected)
            );
        }
        assert_eq!(observe("melu", "melu-buffed").screen, "battle");
        assert_eq!(observe("melu", "melu-cards").card_owners, melu);
        assert_eq!(observe("melu", "melu-np3").card_owners, melu);
        assert_eq!(observe("melu", "melu-np1").card_owners, melu);
        assert_eq!(observe("karna", "k-initial").screen, "battle");
        assert_eq!(observe("karna", "melu-cards").card_owners, [None; 5]);
        assert_eq!(observe("karna", "k-cards").card_owners, [None; 5]);
    }
}

#[test]
fn registered_reserve_priority_follows_actor_across_front_positions() {
    use crate::{
        Decision::{Act, Stop},
        Intent::{Attack, Card},
        battle::{Battle, next},
        config::{Color::Buster, parse},
    };
    use std::{
        collections::BTreeSet,
        io::{Cursor, Write},
    };

    fn png(dst: impl Write, [w, h]: [usize; 2], data: &[u8]) {
        let mut encoder = png::Encoder::new(dst, w as u32, h as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(data)
            .unwrap();
    }

    fn pixels(seed: usize, size: usize) -> Vec<u8> {
        let mut seed = seed as u32;
        std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        })
        .take(size)
        .collect()
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let names = [1, 2, 3, 4].map(|n| pixels(n, 82 * 12));
    let portraits = [5, 6, 7, 8].map(|n| pixels(n, 23 * 25));
    for n in 1..=4 {
        let name = File::create(root.join(format!("card-owner-{n}-name.png"))).unwrap();
        let face = File::create(root.join(format!("card-owner-{n}-face.png"))).unwrap();
        png(name, [82, 12], &names[n - 1]);
        png(face, [23, 25], &portraits[n - 1]);
    }
    let actor = File::create(root.join("cast-actor-reserve.png")).unwrap();
    png(actor, [82, 12], &names[3]);

    let origins = CaptureOrigins {
        skills: 98,
        master: 98,
        cards: 98,
    };
    let frame = |roster: [usize; 3], dealt: Option<[usize; 5]>| {
        let mut image = vec![52; 868 * 440];
        let mut paste = |x, y, w, pattern: &[u8]| {
            for (row, line) in pattern.chunks_exact(w).enumerate() {
                let start = (y + row) * 868 + x;
                image[start..start + w].copy_from_slice(line);
            }
        };
        for (slot, actor) in roster.into_iter().enumerate() {
            let mut name = names[actor - 1].clone();
            if dealt.is_some() {
                for byte in &mut name {
                    *byte = ((u16::from(*byte) * 70 + 50) / 100) as u8;
                }
            }
            paste(98 + FIELD_CENTERS[slot] - 17, 407, 82, &name);
        }
        if let Some(dealt) = dealt {
            paste(98 + NP_CENTERS[0] - 12, 100, 23, &portraits[roster[0] - 1]);
            for (i, actor) in dealt.into_iter().enumerate() {
                paste(98 + i * 697 / 5 + 48, 265, 23, &portraits[actor - 1]);
            }
        }
        let mut encoded = Vec::new();
        png(&mut encoded, [868, 440], &image);
        Pixels::read(Cursor::new(encoded)).unwrap()
    };

    let q = parse(
        "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\nwave_cards: {1: {servant_priority: [{actor: reserve}]}}\nturns: [{wave: 1, actions: []}]",
    )
    .unwrap();
    for (roster, dealt, reserve_slot, expected_card) in [
        ([4, 2, 3], [4, 2, 3, 4, 2], 1, 1),
        ([2, 4, 3], [2, 4, 3, 2, 4], 2, 2),
    ] {
        let image = frame(roster, None);
        let mut hud = Observation {
            id: 1,
            screen: "battle".into(),
            wave: Some(1),
            turn: Some(1),
            master_open: Some(false),
            capture_origins: Some(origins.clone()),
            ..Default::default()
        };
        let faces = Faces::observe(None, &image, root, false, true, None, &mut hud);
        let mut hand = Observation {
            id: 2,
            screen: "cards".into(),
            cards: [Some(Buster); 5],
            capture_origins: Some(origins.clone()),
            ..Default::default()
        };
        let image = frame(roster, Some(dealt));
        observe_cast_actors(&image, root, &BTreeSet::from(["reserve".into()]), &mut hand).unwrap();
        Faces::observe(faces, &image, root, false, true, None, &mut hand).unwrap();
        assert_eq!(
            hand.front_actors[reserve_slot - 1].as_deref(),
            Some("reserve")
        );
        assert_eq!(hand.card_owners, [1, 2, 3, 1, 2].map(Some));
        let mut battle = Battle::default();
        assert_eq!(next(&q, &mut battle, &hud), Act(Attack));
        assert_eq!(next(&q, &mut battle, &hand), Act(Card(expected_card)));
    }
    // Two registrations now claim the same visible reserve name. One ready
    // NP still supplies a usable portrait for legacy selection.
    png(
        File::create(root.join("card-owner-5-name.png")).unwrap(),
        [82, 12],
        &names[3],
    );
    png(
        File::create(root.join("card-owner-5-face.png")).unwrap(),
        [23, 25],
        &portraits[0],
    );
    let roster = [4, 2, 3];
    let mut hud = Observation {
        id: 1,
        screen: "battle".into(),
        wave: Some(1),
        turn: Some(1),
        master_open: Some(false),
        capture_origins: Some(origins.clone()),
        ..Default::default()
    };
    let faces = Faces::observe(
        None,
        &frame(roster, None),
        root,
        false,
        true,
        None,
        &mut hud,
    );
    let mut hand = Observation {
        id: 2,
        screen: "cards".into(),
        nps: vec![1],
        cards: [Some(Buster); 5],
        capture_origins: Some(origins),
        ..Default::default()
    };
    let image = frame(roster, Some([4; 5]));
    observe_cast_actors(&image, root, &BTreeSet::from(["reserve".into()]), &mut hand).unwrap();
    Faces::observe(faces, &image, root, false, true, None, &mut hand).unwrap();
    assert_eq!(hand.card_owners, [Some(1); 5]);
    let mut battle = Battle::default();
    assert_eq!(next(&q, &mut battle, &hud), Act(Attack));
    assert!(matches!(next(&q, &mut battle, &hand), Stop(_)));

    let legacy = parse(
        "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\ncard_owner_priority: [1]\nturns: [{wave: 1, actions: []}]",
    ).unwrap();
    let mut battle = Battle::default();
    assert_eq!(next(&legacy, &mut battle, &hud), Act(Attack));
    assert_eq!(next(&legacy, &mut battle, &hand), Act(Card(1)));

    std::fs::remove_file(root.join("card-owner-4-face.png")).unwrap();
    assert!(OwnerTemplates::open(root, true).is_err());
    assert!(OwnerTemplates::open(root, false).is_ok());
}
