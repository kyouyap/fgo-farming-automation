use super::{Pixels, Rect, Template};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{fs::File, path::Path};

#[derive(Serialize)]
pub struct Candidate {
    pub portrait: [usize; 4],
    pub player: [usize; 4],
    pub grand_ce: [[usize; 4]; 3],
    pub normal_ce: [usize; 4],
}

/// Return candidate rectangles in source pixels. Only the user selects what to keep.
pub fn candidates(source: &Path, anchor: &Path) -> Result<Vec<Candidate>> {
    let frame = Pixels::read(File::open(source)?)?;
    let (frame, scale) = match (frame.width, frame.height) {
        (868, 440) => (frame, 1),
        (1736, 880) => (frame.half_size(), 2),
        _ => anyhow::bail!("未対応の画面サイズ"),
    };
    let icon = Pixels::read(File::open(anchor)?)?;
    ensure!(
        (icon.width, icon.height) == (179, 88),
        "サポート確認ボタンの寸法が異なります"
    );
    let button = Template::new(&icon.resize_area(49, 24)).context("確認ボタンの画像が不正です")?;
    let mut rows = vec![];
    // Overlapping strips include buttons crossing a strip boundary.
    let mut previous = 0;
    for y in (125..=385).step_by(24) {
        let Some(hit) = button.locate(&frame, Rect(680, y, 78, 48), 0.80) else {
            continue;
        };
        let top = hit.point[1] - 12;
        if top < 150 || top + 94 > 431 || top < previous + 70 {
            continue;
        }
        previous = top;
        let rect = |x, y, w, h| [x, y, w, h].map(|n| n * scale);
        rows.push(Candidate {
            portrait: rect(124, top + 8, 85, 68),
            player: rect(306, top - 7, 180, 21),
            grand_ce: [8, 33, 58].map(|dy| rect(218, top + dy, 84, 24)),
            normal_ce: rect(120, top + 63, 101, 31),
        });
    }
    Ok(rows)
}
