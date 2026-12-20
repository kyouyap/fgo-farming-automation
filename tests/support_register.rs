use std::{
    fs,
    io::{BufReader, Write},
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::{Command, Output, Stdio},
};

const PORTRAIT: [usize; 2] = [85, 68];
const ANCHOR: [usize; 2] = [179, 88];
const FRAME: [usize; 2] = [2560, 1440];

fn texture([w, h]: [usize; 2], mut seed: u32) -> Vec<u8> {
    let mut pixels = vec![0; w * h];
    for y in (0..h).step_by(4) {
        for x in (0..w).step_by(4) {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            for dy in y..(y + 4).min(h) {
                pixels[dy * w + x..dy * w + (x + 4).min(w)].fill((seed >> 24) as u8);
            }
        }
    }
    pixels
}

fn encode(
    [w, h]: [usize; 2],
    color: png::ColorType,
    data: &[u8],
    tags: &[(&str, &str)],
) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, w as u32, h as u32);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    for (key, value) in tags {
        encoder
            .add_text_chunk((*key).to_owned(), (*value).to_owned())
            .unwrap();
    }
    encoder
        .write_header()
        .unwrap()
        .write_image_data(data)
        .unwrap();
    bytes
}

fn gray(size: [usize; 2], seed: u32) -> Vec<u8> {
    encode(size, png::ColorType::Grayscale, &texture(size, seed), &[])
}

fn rgba(size: [usize; 2], seed: u32) -> (Vec<u8>, Vec<u8>) {
    let data: Vec<u8> = texture(size, seed)
        .into_iter()
        .flat_map(|v| [v, v.wrapping_mul(3), v.wrapping_add(40), 255])
        .collect();
    (encode(size, png::ColorType::Rgba, &data, &[]), data)
}

fn run(root: &Path, args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_support-crops"))
        .current_dir(root)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The CLI may exit before reading everything (argument errors).
    let _ = child.stdin.take().unwrap().write_all(stdin);
    child.wait_with_output().unwrap()
}

fn success(output: Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn failure(output: Output, message: &str) {
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(message), "{stderr}");
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn text_tags(path: &Path) -> Vec<(String, String)> {
    let reader = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()))
        .read_info()
        .unwrap();
    reader
        .info()
        .uncompressed_latin1_text
        .iter()
        .map(|c| (c.keyword.clone(), c.text.clone()))
        .collect()
}

#[test]
fn register_cli_saves_tagged_crops_per_server_without_following_links() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let first = gray(PORTRAIT, 11);

    let saved = success(run(
        root,
        &[
            "--register",
            "portrait",
            "--group=-先頭ハイフン",
            "--server",
            "jp",
        ],
        &first,
    ));
    assert_eq!(saved["status"], "saved");
    assert_eq!(saved["group"], "-先頭ハイフン");
    assert_eq!(saved["server"], "jp");
    assert_eq!(saved["format"], 1);
    let file = saved["file"].as_str().unwrap();
    assert!(
        file.starts_with(".local/support-library/-先頭ハイフン/portrait-"),
        "{file}"
    );
    assert_eq!(saved["directory"], ".local/support-library/-先頭ハイフン");
    assert_eq!(mode(&root.join(file)), 0o600);
    assert_eq!(
        mode(&root.join(saved["directory"].as_str().unwrap())),
        0o700
    );

    let again = success(run(
        root,
        &["--register", "portrait", "--group=-先頭ハイフン"],
        &first,
    ));
    assert_eq!(again["status"], "already_registered");
    assert!(again.get("file").is_none());

    let en = success(run(
        root,
        &[
            "--register",
            "portrait",
            "--group",
            "en-group",
            "--server",
            "en",
        ],
        &first,
    ));
    assert_eq!(en["status"], "saved");
    assert_eq!(en["server"], "en");
    assert!(
        en["file"]
            .as_str()
            .unwrap()
            .starts_with(".local/servers/en/support-library/en-group/portrait-")
    );

    // The GUI sends RGBA PNGs: they are saved with tags and stay 8-bit RGBA.
    let (rgba_png, rgba_pixels) = rgba(PORTRAIT, 12);
    let color = success(run(
        root,
        &["--register", "portrait", "--group", "color"],
        &rgba_png,
    ));
    assert_eq!(color["status"], "saved");
    let path = root.join(color["file"].as_str().unwrap());
    let tags = text_tags(&path);
    for (key, value) in [
        ("fgo-support-server", "jp"),
        ("fgo-support-kind", "portrait"),
        ("fgo-support-format", "1"),
    ] {
        assert!(
            tags.contains(&(key.to_owned(), value.to_owned())),
            "{tags:?}"
        );
    }
    let mut reader = png::Decoder::new(BufReader::new(fs::File::open(&path).unwrap()))
        .read_info()
        .unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    assert_eq!(&buffer[..info.buffer_size()], &rgba_pixels[..]);

    // A group directory that links outside is never followed.
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), root.join(".local/support-library/linked")).unwrap();
    failure(
        run(
            root,
            &["--register", "portrait", "--group", "linked"],
            &gray(PORTRAIT, 13),
        ),
        "実ディレクトリ",
    );
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);

    failure(
        run(
            root,
            &["--register", "portrait", "--group", "x", "bad.png"],
            &first,
        ),
        "cannot be used with",
    );
    failure(run(root, &["--group", "x"], &[]), "required");
    failure(run(root, &["bad.png", "--group", "x"], &[]), "--register");
    failure(
        run(root, &["--register", "bogus", "--group", "x"], &first),
        "portrait",
    );
}

#[test]
fn registered_images_stay_in_ignored_local_storage() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for (server, args) in [("jp", vec![]), ("cn", vec!["--server", "cn"])] {
        let mut cli = vec!["--register", "portrait", "--group", "keep"];
        cli.extend(args);
        let saved = success(run(root, &cli, &gray(PORTRAIT, 21)));
        assert_eq!(saved["server"], server);
        for key in ["directory", "file"] {
            assert!(saved[key].as_str().unwrap().starts_with(".local/"));
        }
    }
    let ignore =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(".gitignore")).unwrap();
    assert!(ignore.lines().any(|line| line.trim() == ".local/"));
}

#[test]
fn library_check_follows_the_server_option() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    success(run(
        root,
        &[
            "--register",
            "portrait",
            "--group",
            "actor",
            "--server",
            "en",
        ],
        &gray(PORTRAIT, 31),
    ));
    symlink(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/upstream"),
        root.join(".local/upstream"),
    )
    .unwrap();
    let anchor = texture(ANCHOR, 1);
    fs::write(
        root.join("anchor.png"),
        encode(ANCHOR, png::ColorType::Grayscale, &anchor, &[]),
    )
    .unwrap();
    let mut frame = vec![24; FRAME[0] * FRAME[1]];
    for y in [426, 826] {
        for (row, line) in anchor.chunks_exact(ANCHOR[0]).enumerate() {
            let start = (y + row) * FRAME[0] + 2178;
            frame[start..start + ANCHOR[0]].copy_from_slice(line);
        }
    }
    fs::write(
        root.join("frame.png"),
        encode(FRAME, png::ColorType::Grayscale, &frame, &[]),
    )
    .unwrap();
    let library = ".local/servers/en/support-library";
    let check = |extra: &[&str]| {
        let mut args = vec!["frame.png", "--anchor", "anchor.png", "--library", library];
        args.extend(extra);
        run(root, &args, &[])
    };
    let rows = success(check(&["--server", "en"]));
    assert_eq!(rows.as_array().unwrap().len(), 2);
    failure(check(&[]), "サーバー");
    failure(
        check(&["--server", "en", "--quest", "quest.yaml"]),
        "cannot be used with",
    );
}
