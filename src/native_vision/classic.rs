//! Conservative recognition for a normal 16:9 FGO game viewport.
//!
//! `Scene` is the only data shape crossing this boundary.  It carries a
//! screen state that has one unambiguous JP template, then `apply` translates
//! it into the runner's existing observation.  A missing or repeated template
//! therefore remains `unknown` and cannot cause an input.

use super::{Pixels, Rect, Template};
use crate::{catalog::Catalog, vision::Observation};
use anyhow::Result;
use std::{fs::File, path::Path};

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

const UPSTREAM: &str = ".local/upstream/mash/src-tauri/resources/servers/jp/templates";

/// Adds a normal-viewport scene only when exactly one independent template
/// agrees.  `rgb` is intentionally part of the boundary because combat
/// readers use it for colour checks.  The scene reader itself is grayscale.
pub(super) fn observe(
    game: &Pixels,
    _rgb: &[u8],
    catalog: &Catalog,
    out: &mut Observation,
) -> Result<()> {
    if game.width * 9 != game.height * 16 || game.width < 320 || game.height < 180 {
        return Ok(());
    }
    classify(game, catalog, out, false);
    Ok(())
}

pub(super) fn classify(
    game: &Pixels,
    catalog: &Catalog,
    out: &mut Observation,
    results_only: bool,
) {
    let mut scenes = PROBES
        .iter()
        .filter_map(|probe| matches(game, probe).then_some(probe.scene))
        .collect::<Vec<_>>();

    scenes.dedup();
    if !results_only && (scenes.is_empty() || scenes == [Scene::Battle]) && command_cards(game) {
        out.screen = "cards".into();
        return;
    }
    let Some(scene) = (scenes.len() == 1).then(|| scenes[0]) else {
        return;
    };
    if results_only
        && matches!(
            scene,
            Scene::Party | Scene::Battle | Scene::Refill | Scene::Support
        )
    {
        return;
    }
    apply(scene, game, catalog, out);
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

fn matches(game: &Pixels, probe: &Probe) -> bool {
    let path = match probe.path.strip_prefix("shared/") {
        Some(name) => Path::new(UPSTREAM)
            .join("../../shared/templates")
            .join(name),
        None => Path::new(UPSTREAM).join(probe.path),
    };
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(template) = Pixels::read(file) else {
        return false;
    };
    // JP upstream templates are at 2560x1440.  Scaling both axes separately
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
    if !matches(game, &header) || catalog.party.as_os_str().is_empty() {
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

pub(super) fn probe(game: &Pixels, path: &'static str, region: [f64; 4], threshold: f64) -> bool {
    matches(
        game,
        &Probe {
            scene: Scene::Support,
            path,
            region,
            threshold,
            reference_width: 2560,
        },
    )
}

fn command_cards(game: &Pixels) -> bool {
    let area = Rect(
        game.width * 85 / 100,
        game.height * 4 / 100,
        game.width * 9 / 100,
        game.height * 9 / 100,
    );
    [1, 2].into_iter().any(|key| {
        let file = Path::new(UPSTREAM).join(format!("battle/button_battle_speed_{key}.png"));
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
            File::open(Path::new(UPSTREAM).join("battle-result/text_battle_result_bond.png"))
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
        observe(&image, &[], &Catalog::default(), &mut observation).unwrap();
        assert_eq!(observation.screen, "win");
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
            observe(&image, &[], &Catalog::default(), &mut observation).unwrap();
            assert_eq!(observation.screen, expected, "{path}");
        }
    }
}
