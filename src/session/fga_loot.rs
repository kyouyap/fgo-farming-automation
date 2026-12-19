//! Offline adapter from the monitor's reward controls to the engine's typed loot policy.
use crate::{
    config::{FIVE_STAR_CE, LootPngFormat, LootPolicy, MaterialGoal},
    native_vision::material_key,
};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    num::NonZeroU32,
};

#[derive(Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Source {
    #[default]
    Automatic,
    Legacy,
    Gui,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GuiLoot {
    #[serde(default)]
    source: Source,
    base_yaml: Option<String>,
    materials: Vec<String>,
    material_limit: Option<NonZeroU32>,
    ce_limit: Option<NonZeroU32>,
    save_png: bool,
    unmodified: bool,
}

#[derive(Deserialize)]
struct Base {
    loot: Option<LootPolicy>,
}

fn compile(gui: GuiLoot) -> Result<Option<LootPolicy>> {
    let gui_active = !gui.materials.is_empty()
        || gui.material_limit.is_some()
        || gui.ce_limit.is_some()
        || gui.save_png;
    let source = if let Some(yaml) = gui.base_yaml {
        serde_yaml_ng::from_str::<Base>(&yaml)
            .context("ベースYAMLの loot を読み取れません")?
            .loot
    } else {
        None
    };
    match gui.source {
        Source::Legacy => {
            ensure!(
                source.is_some(),
                "継承するベースYAMLに戦利品設定がありません。「戦利品の設定元」を選び直してください。"
            );
            return Ok(source);
        }
        Source::Automatic if source.is_some() => {
            ensure!(
                !gui_active,
                "ベースYAMLとGUIの両方に戦利品設定があります。周回設定の「戦利品の設定元」で、元のYAMLを使うかGUIの設定で置き換えるか選んでください。"
            );
            return Ok(source);
        }
        _ => {}
    }
    ensure!(
        gui.material_limit.is_none() || !gui.materials.is_empty(),
        "素材ドロップ上限を使用するには、周回設定で追跡素材を選んでください。"
    );
    if !gui_active {
        return Ok(None);
    }
    let (mut templates, scroll_pages) = source
        .map(|l| (l.templates, l.scroll_pages))
        .unwrap_or_default();
    let mut selected = BTreeMap::new();
    for label in &gui.materials {
        let name = label.trim();
        // A registered literal key is authoritative; FGA's Android enums and
        // older monitor picker names use the pinned identity only otherwise.
        let lower = name.to_ascii_lowercase();
        let pinned = material_key(name);
        let key = [Some(name), pinned, Some(lower.as_str())]
            .into_iter()
            .flatten()
            .find(|key| {
                *key != FIVE_STAR_CE
                    && (templates.contains_key(*key) || selected.contains_key(*key))
            });
        let Some(key) = key else {
            bail!(
                "追跡素材「{name}」の手本がありません。ベースYAMLの loot.templates.{} に数量を登録し、画像の手本を追加するか選択を外してください。",
                pinned.unwrap_or(&lower)
            );
        };
        if let Some(quantities) = templates.remove(key) {
            selected.insert(key.to_owned(), quantities);
        }
    }
    let items = selected.keys().cloned().collect::<BTreeSet<_>>();
    let stop_at_materials = gui
        .material_limit
        .map(|total| MaterialGoal { items, total });
    Ok(Some(LootPolicy {
        scroll_pages,
        require_complete_grid: !selected.is_empty(),
        templates: selected,
        stop_at: gui
            .ce_limit
            .map(|limit| (FIVE_STAR_CE.into(), limit))
            .into_iter()
            .collect(),
        five_star_ce: gui.ce_limit.is_some(),
        stop_at_materials,
        save_png: gui.save_png,
        png_format: if gui.save_png && !gui.unmodified {
            LootPngFormat::GameArea
        } else {
            LootPngFormat::Original
        },
    }))
}

pub(super) fn yaml(input: impl Read) -> Result<String> {
    let mut bytes = Vec::new();
    input.take(2 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 2 * 1024 * 1024, "戦利品設定が大きすぎます");
    let gui: GuiLoot = serde_json::from_slice(&bytes).context("戦利品設定を読み取れません")?;
    let Some(loot) = compile(gui)? else {
        return Ok(String::new());
    };
    let mut value = serde_yaml_ng::to_value(loot)?;
    if let Some(map) = value.as_mapping_mut() {
        map.retain(|_, value| !value.is_null());
    }
    Ok(serde_yaml_ng::to_string(&BTreeMap::from([(
        "loot", value,
    )]))?)
}
