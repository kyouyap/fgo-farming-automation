use fgo::actions::operation::validate;
use std::{fs, path::Path};

fn write_samples(root: &Path) {
    let mut seed = 1_u32;
    let pixels: Vec<_> = (0..320 * 180)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        })
        .collect();
    let mut encoder =
        png::Encoder::new(fs::File::create(root.join("screen.png")).unwrap(), 320, 180);
    encoder.set_color(png::ColorType::Grayscale);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
}

fn marker([x, y]: [usize; 2], value: &str) -> String {
    format!("!choices [{{image: screen.png, rect: [{x}, {y}, 12, 12], value: {value}}}]")
}

fn selected_row([x, y]: [usize; 2], protected: [usize; 2], item: &str) -> String {
    format!(
        "{{item: {}, quantity: {}, stock: {}, protected: {}, equipped: {}}}",
        marker([x, y], item),
        marker([x + 14, y], "1"),
        marker([x + 28, y], "9"),
        marker(protected, "false"),
        marker([x + 56, y], "false"),
    )
}

fn config(screen: &str, rows: &[String], slots: &str, total: [usize; 2]) -> String {
    format!(
        "job: test
policy: {{mode: enhance, target: {{kind: servant, id: base}}, goal: 9, max_qp: 90, materials: {{a: 1, b: 1}}}}
profile:
  size: [320, 180]
  panels:
    - screen: {screen}
      title: {{image: screen.png, rect: [10, 10, 16, 16]}}
      button: {{image: screen.png, rect: [250, 130, 20, 20]}}
{slots}      fields:
        selected_total: {}
        selected: !rows [{}]
",
        marker(total, "2"),
        rows.join(", "),
    )
}

#[test]
fn rejects_two_unbound_material_rows_that_reuse_the_first_rows_protection_evidence() {
    let tmp = tempfile::tempdir().unwrap();
    write_samples(tmp.path());
    let rows = [
        selected_row([10, 70], [52, 70], "a"),
        selected_row([10, 90], [52, 70], "b"),
    ];
    let yaml = config("enhance", &rows, "", [90, 32]);
    assert!(validate(&tmp.path().join("task.yaml"), yaml.as_bytes()).is_err());
}

#[test]
fn preflight_accepts_a_legacy_single_row_and_distinct_horizontal_and_vertical_slots() {
    let tmp = tempfile::tempdir().unwrap();
    write_samples(tmp.path());
    let yaml = tmp.path().join("task.yaml");
    let first = selected_row([10, 70], [52, 70], "a");
    for (screen, rows, slots) in [
        ("enhance", vec![first.clone()], ""),
        (
            "enhance_ready",
            vec![first.clone(), selected_row([80, 70], [122, 70], "b")],
            "      material_slots: [[10, 70, 70, 16], [80, 70, 70, 16]]\n",
        ),
        (
            "ascend",
            vec![first, selected_row([10, 90], [52, 90], "b")],
            "      material_slots: [[10, 70, 70, 20], [10, 90, 70, 20]]\n",
        ),
    ] {
        validate(&yaml, config(screen, &rows, slots, [90, 32]).as_bytes()).unwrap();
    }
}

#[test]
fn materials_cannot_borrow_evidence_from_other_slots_or_the_selected_total() {
    let tmp = tempfile::tempdir().unwrap();
    write_samples(tmp.path());
    let path = tmp.path().join("task.yaml");
    let first = selected_row([10, 70], [52, 70], "a");
    let second = selected_row([10, 90], [52, 90], "b");
    let slots = "      material_slots: [[10, 70, 70, 20], [10, 90, 70, 20]]\n";
    for (rows, slots, total, expected) in [
        (
            vec![first.clone(), selected_row([10, 90], [52, 70], "b")],
            slots,
            [90, 32],
            "同じ素材枠に収まりません",
        ),
        (
            vec![first.clone(), second.clone()],
            "      material_slots: [[10, 70, 70, 21], [10, 90, 70, 20]]\n",
            [90, 32],
            "別の素材枠と重なっています",
        ),
        (
            vec![first.clone(), second],
            slots,
            [10, 90],
            "選択総数を素材枠",
        ),
        (
            vec![selected_row([10, 70], [11, 70], "a")],
            "",
            [90, 32],
            "他の項目と重なっています",
        ),
        (vec![first], "", [10, 70], "他の項目と重なっています"),
    ] {
        let yaml = config("ascend_ready", &rows, slots, total);
        let error = validate(&path, yaml.as_bytes()).unwrap_err();
        assert!(error.to_string().contains(expected), "{error:#}");
    }
}
