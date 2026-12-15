//! Conservative recognition for a normal 16:9 FGO game viewport.
//!
//! `Scene` is the only data shape crossing this boundary.  It carries a
//! screen state that has one unambiguous server template, then `apply` translates
//! it into the runner's existing observation.  A missing or repeated template
//! therefore remains `unknown` and cannot cause an input.

use super::{Pixels, Rect, Template};
use crate::{catalog::Catalog, vision::Observation};
use std::fs::File;
#[cfg(test)]
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Support,
    Party,
    Battle,
    ExpUp,
    Loot,
    Win,
    Exp,
    BondUp,
    MasterUp,
    Repeat,
    FriendRequest,
    Refill,
}

pub(super) fn observe(game: &Pixels, catalog: &Catalog, out: &mut Observation) -> bool {
    if game.width * 9 != game.height * 16 || game.width < 320 || game.height < 180 {
        return false;
    }
    classify(game, catalog, out, false)
}

pub(super) fn classify(
    game: &Pixels,
    catalog: &Catalog,
    out: &mut Observation,
    results_only: bool,
) -> bool {
    let mut scenes = PROBES
        .iter()
        .filter_map(|probe| matches(game, Some(catalog), probe).then_some(probe.scene))
        .collect::<Vec<_>>();

    scenes.dedup();
    if !results_only
        && (scenes.is_empty() || scenes == [Scene::Battle])
        && command_cards(game, catalog)
    {
        out.screen = "cards".into();
        return true;
    }
    let Some(scene) = (scenes.len() == 1).then(|| scenes[0]) else {
        out.screen_overlap |= scenes.len() > 1;
        return !scenes.is_empty();
    };
    if results_only
        && matches!(
            scene,
            Scene::Party | Scene::Battle | Scene::Refill | Scene::Support
        )
    {
        return true;
    }
    apply(scene, game, catalog, out);
    true
}

struct Probe {
    scene: Scene,
    path: &'static str,
    region: [f64; 4],
    threshold: f64,
    reference_width: usize,
}

const PROBES: &[Probe] = &[
    Probe {
        scene: Scene::Support,
        path: "shared/screen_support_select.png",
        region: [0., 0.107, 0.065, 0.146],
        threshold: 0.75,
        reference_width: 2560,
    },
    Probe {
        scene: Scene::Party,
        path: "screen_team_confirm/button_mission_start.png",
        region: [0.818, 0.851, 0.187, 0.161],
        threshold: 0.80,
        reference_width: 2560,
    },
    Probe {
        scene: Scene::Battle,
        path: "battle/screen_battle.png",
        region: [0.589, 0., 0.103, 0.127],
        threshold: 0.80,
        reference_width: 2560,
    },
    Probe {
        scene: Scene::ExpUp,
        path: "battle-result/text_battle_result_equip_level_up.png",
        region: [0.553, 0.327, 0.216, 0.101],
        threshold: 0.85,
        reference_width: 2560,
    },
    Probe {
        scene: Scene::Loot,
        path: "battle-result/text_battle_result_loot_event.png",
        region: [0.12, 0.681, 0.282, 0.091],
        threshold: 0.85,
        reference_width: 2560,
    },
    Probe {
        scene: Scene::Loot,
        path: "battle-result/text_battle_result_loot.png",
        region: [0.06, 0.683, 0.172, 0.09],
        threshold: 0.85,
        reference_width: 2560,
    },
    Probe {
        scene: Scene::Win,
        path: "battle-result/text_battle_result_bond.png",
        region: [0.072, 0.21, 0.251, 0.1],
        threshold: 0.85,
        reference_width: 2560,
    },
    Probe {
        scene: Scene::Exp,
        path: "battle-result/text_battle_result_exp.png",
        region: [0.519, 0.233, 0.147, 0.096],
        threshold: 0.85,
        reference_width: 2560,
    },
    Probe {
        scene: Scene::BondUp,
        path: "battle-result/text_battle_result_bond_level_up.png",
        region: [0.546, 0.36, 0.376, 0.16],
        threshold: 0.85,
        reference_width: 2560,
    },
    Probe {
        scene: Scene::MasterUp,
        path: "battle-result/text_battle_result_master_level_up.png",
        region: [0.557, 0.359, 0.203, 0.083],
        threshold: 0.85,
        reference_width: 1920,
    },
    Probe {
        scene: Scene::Repeat,
        path: "battle-result/text_battle_result_continue.png",
        region: [0.576, 0.76, 0.16, 0.098],
        threshold: 0.85,
        reference_width: 2560,
    },
    Probe {
        scene: Scene::FriendRequest,
        path: "battle-result/text_battle_result_friend_request.png",
        region: [0.62, 0.806, 0.157, 0.095],
        threshold: 0.85,
        reference_width: 2560,
    },
    Probe {
        scene: Scene::Refill,
        path: "battle-result/dialog_ap_recovery.png",
        region: [0.423, 0.031, 0.155, 0.085],
        threshold: 0.82,
        reference_width: 2560,
    },
];

pub(crate) fn local_assets() -> impl Iterator<Item = &'static str> {
    PROBES
        .iter()
        .map(|p| p.path)
        .filter(|s| !s.starts_with("shared/"))
        .chain([
            "screen_support/button_support_form_confirm.png",
            "screen_support/dialog_refresh_support.png",
            "battle/button_battle_speed_1.png",
            "battle/button_battle_speed_2.png",
        ])
}

fn matches(game: &Pixels, catalog: Option<&Catalog>, probe: &Probe) -> bool {
    let path = match probe.path.strip_prefix("shared/") {
        Some(name) => std::path::Path::new(
            ".local/upstream/mash/src-tauri/resources/servers/shared/templates",
        )
        .join(name),
        None => {
            let Some(cat) = catalog else {
                return false;
            };
            cat.server.localized(&cat.templates, probe.path)
        }
    };
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(template) = Pixels::read(file) else {
        return false;
    };
    // Mash templates are at 2560x1440.  Scaling both axes separately
    // retains the original screen-relative position on valid 16:9 captures.
    let template_width = (template.width * game.width)
        .div_ceil(probe.reference_width)
        .max(1);
    let reference_height = probe.reference_width * 9 / 16;
    let template_height = (template.height * game.height)
        .div_ceil(reference_height)
        .max(1);
    let template = if (template.width, template.height) == (template_width, template_height) {
        template
    } else {
        template.resize_area(template_width, template_height)
    };
    let Some(template) = Template::new(&template) else {
        return false;
    };
    let [x, y, width, height] = probe.region;
    let left = (game.width as f64 * x) as usize;
    let top = (game.height as f64 * y) as usize;
    let area = Rect(
        left,
        top,
        ((game.width as f64 * width) as usize).min(game.width.saturating_sub(left)),
        ((game.height as f64 * height) as usize).min(game.height.saturating_sub(top)),
    );
    template.locate_best(game, area, probe.threshold).is_some()
}

fn apply(scene: Scene, game: &Pixels, catalog: &Catalog, out: &mut Observation) {
    out.screen = match scene {
        Scene::Support => "support",
        Scene::Party => {
            out.party_ok = party_matches(game, catalog);
            "party"
        }
        Scene::Battle => "battle",
        Scene::ExpUp => "exp_up",
        Scene::Loot => "loot",
        Scene::Win => "win",
        Scene::Exp => "exp",
        Scene::BondUp => "bond_up",
        Scene::MasterUp => "master_up",
        Scene::Repeat => "repeat",
        Scene::FriendRequest => "friend_request",
        Scene::Refill => "refill",
    }
    .into();
}

fn party_matches(game: &Pixels, catalog: &Catalog) -> bool {
    let header = Probe {
        scene: Scene::Party,
        path: "shared/screen_team_party.png",
        region: [0.169, 0.15, 0.023, 0.037],
        threshold: 0.75,
        reference_width: 2560,
    };
    if !matches(game, Some(catalog), &header) || catalog.party.as_os_str().is_empty() {
        return false;
    }
    let Ok(file) = File::open(&catalog.party) else {
        return false;
    };
    let Ok(template) = Pixels::read(file) else {
        return false;
    };
    let Some(template) = Template::new(&template) else {
        return false;
    };
    template
        .locate(game, Rect(0, 0, game.width, game.height), 0.94)
        .is_some()
}

pub(super) fn probe(
    game: &Pixels,
    catalog: Option<&Catalog>,
    path: &'static str,
    region: [f64; 4],
    threshold: f64,
) -> bool {
    matches(
        game,
        catalog,
        &Probe {
            scene: Scene::Support,
            path,
            region,
            threshold,
            reference_width: 2560,
        },
    )
}

fn command_cards(game: &Pixels, cat: &Catalog) -> bool {
    let area = Rect(
        game.width * 85 / 100,
        game.height * 4 / 100,
        game.width * 9 / 100,
        game.height * 9 / 100,
    );
    [1, 2].into_iter().any(|key| {
        let file = cat.server.localized(
            &cat.templates,
            &format!("battle/button_battle_speed_{key}.png"),
        );
        let Some(img) = File::open(file)
            .ok()
            .and_then(|file| Pixels::read(file).ok())
        else {
            return false;
        };
        [1.82, 1.86, 2.4, 2.5].into_iter().any(|scale| {
            let px = |w: usize| ((w * game.width) as f64 * scale / 2560.).round().max(1.) as usize;
            let reference = img.resize_cubic(px(img.width), px(img.height));
            Template::new(&reference).is_some_and(|t| t.locate_best(game, area, 0.85).is_some())
        })
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn png(width: u32, height: u32, pixels: &[u8]) -> Pixels {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(pixels)
            .unwrap();
        Pixels::read(Cursor::new(bytes)).unwrap()
    }

    #[test]
    fn one_result_template_selects_its_observable_screen() {
        let template = Pixels::read(
            File::open(
                crate::config::GameServer::Jp
                    .templates()
                    .join("battle-result/text_battle_result_bond.png"),
            )
            .unwrap(),
        )
        .unwrap();
        let mut image = vec![24; 2560 * 1440];
        for y in 0..template.height {
            for x in 0..template.width {
                image[(303 + y) * 2560 + 184 + x] = template.pixel(x, y);
            }
        }
        let image = png(2560, 1440, &image);
        let mut observation = Observation::default();
        assert!(observe(&image, &Catalog::default(), &mut observation));
        assert_eq!(observation.screen, "win");

        // A controlled template substitute proves isolation, not translation.
        let folder = tempfile::tempdir().unwrap();
        let mut custom = Catalog {
            server: crate::config::GameServer::En,
            templates: folder.path().to_owned(),
            ..Default::default()
        };
        assert!(!observe(&image, &custom, &mut Observation::default()));
        let bond = "battle-result/text_battle_result_bond.png";
        std::fs::copy(
            crate::config::GameServer::Jp.templates().join(bond),
            folder.path().join("server-en-text_battle_result_bond.png"),
        )
        .unwrap();
        let mut result = Observation::default();
        assert!(observe(&image, &custom, &mut result));
        assert_eq!(result.screen, "win");
        custom.server = crate::config::GameServer::Kr;
        assert!(!observe(&image, &custom, &mut Observation::default()));
    }

    #[test]
    fn chinese_result_uses_the_selected_server_only() {
        let root = Path::new(
            ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/battle_result",
        );
        for (file, label) in [
            ("cn_loot_event.png", "loot"),
            ("cn_bond_level_up_6.png", "bond_up"),
        ] {
            let image = Pixels::read(File::open(root.join(file)).unwrap()).unwrap();
            let mut out = Observation::default();
            let cn = Catalog {
                server: crate::config::GameServer::Cn,
                ..Default::default()
            };
            classify(&image, &cn, &mut out, true);
            assert_eq!(out.screen, label, "{file} {}x{}", image.width, image.height);
            let mut jp = Observation::default();
            classify(&image, &Catalog::default(), &mut jp, true);
            assert_ne!(jp.screen, label);
        }
    }

    #[test]
    fn pinned_jp_scenes_map_to_runner_screens() {
        let root = Path::new(".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots");
        for (path, expected) in [
            ("support/jp_select.png", "support"),
            ("team/confirm.png", "party"),
            ("battle/scene/wave_1_of_3.png", "battle"),
            ("battle_result/bond.png", "win"),
            ("battle_result/exp.png", "exp"),
            ("battle_result/loot.png", "loot"),
            ("battle_result/continue.png", "repeat"),
        ] {
            let image = Pixels::read(File::open(root.join(path)).unwrap()).unwrap();
            let mut observation = Observation::default();
            assert!(observe(&image, &Catalog::default(), &mut observation));
            assert_eq!(observation.screen, expected, "{path}");
        }
    }
}
