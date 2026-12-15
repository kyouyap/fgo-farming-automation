// Keep the upstream operators and coordinates without compiling Tauri's device runner.
use std::{env, fs, path::PathBuf};
fn main() {
    let root = PathBuf::from(".local/upstream/mash/src-tauri/src/runner");
    let mut out = String::new();
    for (path, names) in [
        (
            "coords.rs",
            &[
                "SERVANT_SKILLS",
                "EQUIPMENT_BUTTON",
                "EQUIPMENT_SKILLS",
                "ENEMY_TARGETS",
                "ATTACK_BUTTON",
                "SKILL_TARGETS",
                "ORDER_CHANGE_SLOTS",
                "ORDER_CHANGE_SELECTION_POINTS",
                "ORDER_CHANGE_CONFIRM",
                "COMMAND_CARDS",
                "NOBLE_PHANTASMS",
            ][..],
        ),
        (
            "support.rs",
            &["SUPPORT_REFRESH_BUTTON", "SUPPORT_REFRESH_CONFIRM_BUTTON"],
        ),
        (
            "results.rs",
            &[
                "BATTLE_RESULT_BOND_NEXT",
                "BATTLE_RESULT_EXP_NEXT",
                "BATTLE_RESULT_LOOT_NEXT",
                "BATTLE_RESULT_FRIEND_SKIP",
                "BATTLE_RESULT_CONTINUE_REPEAT",
            ],
        ),
        (
            "actions/helpers.rs",
            &[
                "skill_position",
                "skill_target_position",
                "equipment_skill_position",
                "enemy_target_position",
            ],
        ),
        (
            "support/class_filter.rs",
            &["SUPPORT_CLASS_TAB_Y", "SUPPORT_TAB_CASTER"],
        ),
        ("attack.rs", &["suit_code"]),
        ("ap_recovery.rs", &["ap_recovery_template"]),
    ] {
        let p = root.join(path);
        println!("cargo:rerun-if-changed={}", p.display());
        let src = fs::read_to_string(p).expect("Run scripts/prepare.sh");
        for name in names {
            let code = if name.starts_with(char::is_uppercase) {
                let start = src.find(&format!("pub(crate) const {name}:")).unwrap();
                let end = src[start..].find(";\n").unwrap() + 2;
                &src[start..start + end]
            } else {
                let start = src.find(&format!("pub(crate) fn {name}(")).unwrap();
                let end = src[start..].find("\n}\n").unwrap() + 3;
                &src[start..start + end]
            };
            out.push_str(code);
        }
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("mash_ops.rs"),
        out,
    )
    .unwrap();
}
