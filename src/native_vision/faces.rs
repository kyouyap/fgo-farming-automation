use super::{Pixels, Rect, Template};
use crate::{
    mirror::Geometry,
    vision::{CaptureOrigins, Observation},
};
use std::path::{Path, PathBuf};

const FIELD_CENTERS: [usize; 3] = [94, 267, 438];
const NP_CENTERS: [usize; 3] = [222, 346, 474];

pub(super) struct Faces {
    roster: [Template; 3],
    portraits: [Option<Template>; 3],
    geometry: Geometry,
    origins: CaptureOrigins,
    root: PathBuf,
    id: u64,
    picks: u8,
}

impl Faces {
    pub(super) fn observe(
        previous: Option<Self>,
        frame: &Pixels,
        root: &Path,
        out: &mut Observation,
    ) -> Option<Self> {
        let origins = out.capture_origins.as_ref()?;
        let skills = origins.skills as usize;
        let cards = origins.cards as usize;
        if out.screen == "battle" && out.wave.is_some() && out.turn.is_some() {
            // The cards screen dims the persistent HUD, including these name strips.
            let [a, b, c] = FIELD_CENTERS.map(|x| {
                Template::new(&frame.patch(Rect(skills + x - 17, 407, 82, 12))?.dimmed(70))
            });
            return Some(Self {
                roster: [a?, b?, c?],
                portraits: Default::default(),
                geometry: out.geometry.clone(),
                origins: origins.clone(),
                root: root.into(),
                id: out.id,
                picks: 0,
            });
        }
        let mut hand = previous?;
        if out.screen != "cards"
            || out.geometry != hand.geometry
            || origins != &hand.origins
            || root != hand.root
            || out.id <= hand.id
            || out.picks < hand.picks
        {
            return None;
        }

        let name_search = FIELD_CENTERS.map(|x| Rect(skills + x - 20, 405, 88, 16));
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
        if out.picks == 0 {
            hand.portraits = std::array::from_fn(|i| {
                if !out.nps.contains(&(i as u8 + 1)) {
                    return None;
                }
                let x = cards + NP_CENTERS[i] - 12;
                Template::new(&frame.patch(Rect(x, 100, 23, 25))?)
            });
        }

        out.card_owners = std::array::from_fn(|index| {
            out.cards[index]?;
            let area = Rect(cards + index * 697 / 5 + 24, 240, 90, 70);
            let scores = std::array::from_fn(|i| {
                hand.portraits[i]
                    .as_ref()
                    .and_then(|p| p.locate_best(frame, area, 0.80))
                    .map_or(0.0, |hit| hit.score)
            });
            owner(scores, unique)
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
                        ..Default::default()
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
