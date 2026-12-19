use fgo::{
    Intent, catalog, config,
    mirror::{self, Geometry},
    vision::{Frame, Observation, Vision},
};
use std::{fs, path::Path};

fn observe_frames(indexes: &[usize]) -> Option<Vec<Observation>> {
    let paths: Vec<_> = indexes
        .iter()
        .map(|i| format!(".local/live-debug/frame-{i:02}.png"))
        .collect();
    if paths.iter().any(|p| !Path::new(p).exists()) {
        eprintln!("skipped: saved live frames are not present");
        return None;
    }
    let quest = config::parse(&fs::read_to_string(".local/indra-vi.yaml").unwrap()).unwrap();
    let catalog = catalog::resolve(&quest, Path::new(".local")).unwrap();
    let mut vision = Vision::open().unwrap();
    Some(
        paths
            .iter()
            .enumerate()
            .map(|(n, path)| {
                let frame = Frame {
                    id: n as u64 + 1,
                    geometry: Geometry {
                        window: 1,
                        origin: [0, 0],
                        points_size: [868, 440],
                        pixels: [1736, 880],
                        rect: [0, 0, 1736, 880],
                    },
                    png: fs::read(path).unwrap(),
                };
                vision.observe(&frame, &catalog).unwrap()
            })
            .collect(),
    )
}

// frame-06 and frame-07 are consecutive captures of the same support list. The
// second candidate's class and grand scores read 0/1 in one and ?/? in the other.
#[test]
fn a_candidate_that_loses_its_scores_for_one_frame_is_still_the_same_row() {
    let Some(obs) = observe_frames(&[6, 6, 7, 6]) else {
        return;
    };
    let [first, again, lost, back] = &obs[..] else {
        unreachable!()
    };
    assert_eq!(again.last_level, Some(100));
    assert!(again.end);
    assert_eq!(again.rows.len(), 2);
    assert_eq!(lost.rows.len(), 2);
    assert_eq!(again.rows[1].class_score, Some(0));
    assert_eq!(again.rows[1].grand_score, Some(1));
    assert_eq!(
        (lost.rows[1].class_score, lost.rows[1].grand_score),
        (None, None)
    );

    // List gestures keep going over either read of the row.
    let mut mid_first = first.clone();
    let mut mid_again = again.clone();
    let mut mid_lost = lost.clone();
    let mut mid_back = back.clone();
    for frame in [&mut mid_first, &mut mid_again, &mut mid_lost, &mut mid_back] {
        frame.end = false;
    }
    for (intent, (f, a, l, b)) in [
        (Intent::ScrollBack(96), (first, again, lost, back)),
        (
            Intent::Scroll,
            (&mid_first, &mid_again, &mid_lost, &mid_back),
        ),
    ] {
        let checked = mirror::guard(f, a, intent.clone()).unwrap();
        checked.verify_latest(l).unwrap();
        let blind = mirror::guard(a, l, intent).unwrap();
        blind.verify_latest(b).unwrap();
    }

    // A pick only goes out on a complete read of the chosen candidate.
    let pick = mirror::guard(first, again, Intent::Pick(1)).unwrap();
    pick.verify_latest(back).unwrap();
    assert!(pick.verify_latest(lost).is_err());
    // The other candidate is not part of this selection.
    let pick = mirror::guard(first, again, Intent::Pick(0)).unwrap();
    pick.verify_latest(lost).unwrap();
}

#[test]
fn refresh_dialog_over_support_header_is_recognized_as_refresh_confirm() {
    let path = Path::new(".local/calibration/mirror-XYj5Wb.png");
    if !path.exists() {
        eprintln!("skipped: saved refresh dialog frame is not present");
        return;
    }
    let quest = config::parse(&fs::read_to_string(".local/indra-vi.yaml").unwrap()).unwrap();
    let catalog = catalog::resolve(&quest, Path::new(".local")).unwrap();
    let mut vision = Vision::open().unwrap();
    let frame = Frame {
        id: 1,
        geometry: Geometry {
            window: 1,
            origin: [0, 0],
            points_size: [868, 440],
            pixels: [1736, 880],
            rect: [0, 0, 1736, 880],
        },
        png: fs::read(path).unwrap(),
    };
    let obs = vision.observe(&frame, &catalog).unwrap();
    assert_eq!(obs.screen, "refresh_confirm");
    assert!(!obs.screen_overlap);
}

#[test]
fn bond_touch_prompt_is_detected_even_without_a_registered_prompt_template() {
    let path = Path::new(".local/calibration/mirror-0qCH1K.png");
    if !path.exists() {
        eprintln!("skipped: saved bond prompt frame is not present");
        return;
    }
    let quest = config::parse(&fs::read_to_string(".local/indra-vi-loop.yaml").unwrap()).unwrap();
    let catalog = catalog::resolve(&quest, Path::new(".local")).unwrap();
    let mut vision = Vision::open().unwrap();
    let frame = Frame {
        id: 1,
        geometry: Geometry {
            window: 1,
            origin: [0, 0],
            points_size: [868, 440],
            pixels: [1736, 880],
            rect: [0, 0, 1736, 880],
        },
        png: fs::read(path).unwrap(),
    };
    let obs = vision.observe(&frame, &catalog).unwrap();
    assert_eq!(obs.screen, "win");
    assert!(obs.bond_prompt);
}
