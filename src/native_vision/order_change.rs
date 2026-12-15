use super::{Pixels, classic};
use crate::{
    mash::{ORDER_CHANGE_SELECTION_POINTS, Point},
    vision::{Observation, OrderChangeSelection},
};

pub(super) fn observe(game: &Pixels, out: &mut Observation) -> bool {
    if let Some(selection) = read(game) {
        out.screen = "order_change".into();
        out.order_change = selection;
        true
    } else {
        false
    }
}

pub(super) fn read(game: &Pixels) -> Option<Option<OrderChangeSelection>> {
    if game.width < 320 || game.height < 180 || !panel_border(game) {
        return None;
    }
    classic::probe(
        game,
        crate::config::GameServer::default(),
        "shared/battle/battle_close_button.png",
        [0.918, 0.138, 0.074, 0.1],
        0.8,
    )
    .then(|| selection(game))
}

fn panel_border(game: &Pixels) -> bool {
    let top = game.height * 140 / 1000;
    let bottom = (game.height * 149).div_ceil(1000);
    let gap = (game.height * 5).div_ceil(1440);
    (top..bottom).any(|y| {
        // The full-width modal starts at y=208 in Mash's JP captures.
        // Sample across its border to distinguish it from smaller dialogs.
        (2..=8).all(|i| {
            let x = game.width * i / 10;
            let border = game.pixel(x, y);
            border >= 70 && border.saturating_sub(game.pixel(x, y + gap)) >= 32
        })
    })
}

fn selection(game: &Pixels) -> Option<OrderChangeSelection> {
    let mut selected = OrderChangeSelection::default();
    for (index, Point(x, y)) in ORDER_CHANGE_SELECTION_POINTS.into_iter().enumerate() {
        let dx = 5.0 / 2560.0;
        let dy = 5.0 / 1440.0;
        let left = ((x - dx) * game.width as f64).round() as usize;
        let right = ((x + dx) * game.width as f64).round() as usize;
        let top = ((y - dy) * game.height as f64).round() as usize;
        let bottom = ((y + dy) * game.height as f64).round() as usize;
        let count = (right - left) * (bottom - top);
        if count == 0 {
            return None;
        }
        let luma: usize = (top..bottom)
            .flat_map(|yy| (left..right).map(move |xx| usize::from(game.pixel(xx, yy))))
            .sum();
        if luma >= 90 * count {
            let slot = if index < 3 {
                &mut selected.front
            } else {
                &mut selected.back
            };
            if slot.replace((index + 1) as u8).is_some() {
                return None;
            }
        } else if luma >= 55 * count {
            return None;
        }
    }
    Some(selected)
}
