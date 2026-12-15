use fgo::{mirror::Geometry, vision::Frame};
use std::fs;
pub fn noise(seed: u32) -> Vec<u8> {
    let mut rng = seed;
    (0..32 * 12)
        .map(|_| {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (rng >> 24) as u8
        })
        .collect()
}

pub fn png(size: [usize; 2], pixels: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, size[0] as u32, size[1] as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(pixels)
        .unwrap();
    data
}

pub fn fixture() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let templates = root.join("templates");
    fs::create_dir(&templates).unwrap();
    fs::write(
        root.join("catalog.json"),
        r#"{"parties":{"p":"party.png"}}"#,
    )
    .unwrap();
    fs::write(root.join("party.png"), b"fixture").unwrap();
    fs::write(
        templates.join("preview.json"),
        r#"{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":43,"master":117,"cards":86}}"#,
    )
    .unwrap();
    temp
}

pub fn marked_frame(id: u64, marks: impl Iterator<Item = ([usize; 2], Vec<u8>)>) -> Frame {
    let mut pixels = vec![41; 868 * 440];
    for ([x, y], mark) in marks {
        for (row, line) in mark.chunks_exact(32).enumerate() {
            let i = (39 + y + row) * 868 + 86 + x;
            pixels[i..i + 32].copy_from_slice(line);
        }
    }
    Frame {
        id,
        png: png([868, 440], &pixels),
        geometry: Geometry {
            window: 1,
            pixels: [868, 440],
            points_size: [868, 440],
            ..Default::default()
        },
    }
}
