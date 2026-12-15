use std::{
    fs,
    io::BufReader,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::{Command, Output},
};

const WIDTH: usize = 2560;
const HEIGHT: usize = 1440;
const ANCHOR: [usize; 2] = [179, 88];
const ROWS: [usize; 2] = [426, 826];
const SERVANT: [usize; 2] = [125, 44];
const FRIEND: [usize; 2] = [400, 110];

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

fn png(path: &Path, [w, h]: [usize; 2], data: &[u8]) {
    let mut encoder = png::Encoder::new(fs::File::create(path).unwrap(), w as u32, h as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(data)
        .unwrap();
}

fn insert(frame: &mut [u8], stride: usize, [x, y]: [usize; 2], w: usize, stamp: &[u8]) {
    for (row, line) in stamp.chunks_exact(w).enumerate() {
        let start = (y + row) * stride + x;
        frame[start..start + w].copy_from_slice(line);
    }
}

fn setup(root: &Path, repeat_servant: bool) {
    let pinned = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/upstream");
    fs::create_dir(root.join(".local")).unwrap();
    symlink(pinned, root.join(".local/upstream")).unwrap();
    let anchor = texture(ANCHOR, 1);
    let servant = texture(SERVANT, 2);
    let friend = texture(FRIEND, 3);
    let mut frame = vec![24; WIDTH * HEIGHT];
    for (index, y) in ROWS.into_iter().enumerate() {
        insert(&mut frame, WIDTH, [2178, y], ANCHOR[0], &anchor);
        let actor = if index == 0 || repeat_servant {
            servant.clone()
        } else {
            texture(SERVANT, 4)
        };
        insert(&mut frame, WIDTH, [106, y + 66], SERVANT[0], &actor);
        let player = if index == 0 {
            friend.clone()
        } else {
            texture(FRIEND, 5)
        };
        insert(&mut frame, WIDTH, [470, y - 29], FRIEND[0], &player);
    }
    png(&root.join("frame.png"), [WIDTH, HEIGHT], &frame);
    png(&root.join("anchor.png"), ANCHOR, &anchor);
    png(&root.join("servant.png"), SERVANT, &servant);
    png(&root.join("friend.png"), FRIEND, &friend);
    png(&root.join("wrong.png"), SERVANT, &texture(SERVANT, 7));
    png(
        &root.join("flat.png"),
        SERVANT,
        &vec![24; SERVANT[0] * SERVANT[1]],
    );
}

fn cli(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_support-crops"));
    command
        .current_dir(root)
        .args(["frame.png", "--anchor", "anchor.png"]);
    command
}

fn run_import(root: &Path, image: &str, kind: &str, row: &str, group: &str) -> Output {
    cli(root)
        .args([
            "--import-fga",
            image,
            "--kind",
            kind,
            "--row",
            row,
            "--group",
            group,
        ])
        .output()
        .unwrap()
}

fn success(result: Output) -> String {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

fn failure(result: Output, message: &str) {
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains(message),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn fga_import_proves_a_complete_row_and_registers_native_servant_and_friend_crops() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    setup(root, false);
    let library = root.join(".local/support-library");
    assert!(cli(root).output().unwrap().status.success());
    assert!(!library.exists());

    for (source, kind, name, prefix, dims) in [
        ("servant.png", "servant", "actor", "portrait", (85, 68)),
        ("friend.png", "friend", "player", "player", (180, 21)),
    ] {
        let path = success(run_import(root, source, kind, "1", name));
        let path = root.join(path);
        assert_eq!(path.parent().unwrap(), library.join(name));
        assert!(
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(prefix)
        );
        let reader = png::Decoder::new(BufReader::new(fs::File::open(&path).unwrap()))
            .read_info()
            .unwrap();
        assert_eq!((reader.info().width, reader.info().height), dims);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        failure(run_import(root, source, kind, "1", name), "保存できません");
        failure(
            run_import(root, source, kind, "1", "different"),
            "別の登録名",
        );
        assert!(!library.join("different").exists());
    }

    let result = success(
        cli(root)
            .args(["--library", ".local/support-library"])
            .output()
            .unwrap(),
    );
    let rows: Vec<Vec<serde_json::Value>> = serde_json::from_str(&result).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][0]["group"], "actor");
    assert_eq!(rows[0][1]["group"], "player");
    assert_eq!(rows[1][0]["status"], "unmatched");
    assert_eq!(rows[1][1]["status"], "unmatched");
}

#[test]
fn invalid_fga_proof_leaves_the_library_untouched() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    setup(root, false);
    for (source, kind, row, group, error) in [
        ("servant.png", "servant", "2", "actor", "指定した行にだけ"),
        ("wrong.png", "servant", "1", "actor", "指定した行にだけ"),
        ("flat.png", "servant", "1", "actor", "十分な特徴"),
        ("friend.png", "friend", "2", "actor", "指定した行にだけ"),
        ("friend.png", "servant", "1", "actor", "寸法"),
        ("servant.png", "servant", "1", "../escape", "登録名が不正"),
    ] {
        failure(run_import(root, source, kind, row, group), error);
    }
    let library = root.join(".local/support-library");
    assert!(!library.exists());

    let ambiguous = tempfile::tempdir().unwrap();
    let root = ambiguous.path();
    setup(root, true);
    failure(
        run_import(root, "servant.png", "servant", "1", "actor"),
        "指定した行にだけ",
    );
    assert!(!root.join(".local/support-library").exists());
}

#[test]
fn proportional_fga_footprints_match_at_two_input_resolutions() {
    for (servant, friend) in [([125, 44], [200, 55]), ([188, 66], [600, 165])] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        setup(root, false);
        let mut frame = vec![24; WIDTH * HEIGHT];
        for (row, y) in ROWS.into_iter().enumerate() {
            insert(&mut frame, WIDTH, [2178, y], ANCHOR[0], &texture(ANCHOR, 1));
            for (dims, x, dy, seed) in [([250, 88], 106, 66, 2), (FRIEND, 470, -29, 3)] {
                insert(
                    &mut frame,
                    WIDTH,
                    [x, y.checked_add_signed(dy).unwrap()],
                    dims[0],
                    &smooth_pattern(dims, seed + row as u32),
                );
            }
        }
        png(&root.join("frame.png"), [WIDTH, HEIGHT], &frame);
        for (name, dims, kind, group, prefix) in [
            ("servant.png", servant, "servant", "actor", "portrait"),
            ("friend.png", friend, "friend", "player", "player"),
        ] {
            let seed = if kind == "servant" { 2 } else { 3 };
            png(&root.join(name), dims, &smooth_pattern(dims, seed));
            failure(run_import(root, name, kind, "2", group), "指定した行にだけ");
            let path = success(run_import(root, name, kind, "1", group));
            assert!(path.contains(&format!("/{group}/{prefix}-fga-")));
        }
    }
}

#[test]
fn scaled_import_rejects_bad_dimensions_and_duplicate_rows_before_writes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    setup(root, true);
    for (dims, error) in [
        ([61, 22], "寸法"),
        ([501, 176], "寸法"),
        ([188, 65], "縦横比"),
        ([188, 66], "指定した行にだけ"),
    ] {
        let [w, h] = dims;
        let original = texture(SERVANT, 2);
        let scaled: Vec<_> = (0..w * h)
            .map(|i| original[(i / w * 44 / h) * 125 + (i % w * 125 / w)])
            .collect();
        png(&root.join("scaled.png"), dims, &scaled);
        failure(
            run_import(root, "scaled.png", "servant", "1", "actor"),
            error,
        );
        assert!(!root.join(".local/support-library").exists());
    }
}

#[test]
fn import_rejects_two_matching_footprints_even_in_one_row() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    setup(root, false);
    // A diagonal is self-similar across the two servant footprints.
    let [w, h] = [250, 88];
    let servant: Vec<_> = (0..w * h)
        .map(|i| if (i % w) * h > (i / w) * w { 224 } else { 32 })
        .collect();
    let mut frame = vec![24; WIDTH * HEIGHT];
    insert(
        &mut frame,
        WIDTH,
        [2178, ROWS[0]],
        ANCHOR[0],
        &texture(ANCHOR, 1),
    );
    insert(&mut frame, WIDTH, [106, ROWS[0] + 66], w, &servant);
    png(&root.join("frame.png"), [WIDTH, HEIGHT], &frame);
    png(&root.join("servant.png"), [w, h], &servant);
    failure(
        run_import(root, "servant.png", "servant", "1", "actor"),
        "指定した行にだけ",
    );
    assert!(!root.join(".local/support-library").exists());
}

#[test]
fn import_rejects_a_symlink_group() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    setup(root, false);
    let outside = tempfile::tempdir().unwrap();
    let library = root.join(".local/support-library");
    fs::create_dir(&library).unwrap();
    symlink(outside.path(), library.join("actor")).unwrap();
    failure(
        run_import(root, "servant.png", "servant", "1", "actor"),
        "実ディレクトリ",
    );
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn imported_crops_are_scoped_to_the_selected_server_profile() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    setup(root, false);
    fs::write(
        root.join("quest.yaml"),
        "version: 1\nserver: cn\nquest: q\nparty: p\nruns: 1\nsupport: {}\nturns: [{wave: 1, actions: []}]\n",
    )
    .unwrap();
    let path = success(
        cli(root)
            .args([
                "--quest",
                "quest.yaml",
                "--import-fga",
                "friend.png",
                "--kind",
                "friend",
                "--row",
                "1",
                "--group",
                "player",
            ])
            .output()
            .unwrap(),
    );
    assert!(path.starts_with(".local/servers/cn/support-library/player/player-fga-"));
    assert!(!root.join(".local/support-library").exists());
}

#[test]
fn simultaneous_imports_cannot_assign_two_names_to_the_same_image() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    setup(root, false);
    let (one, two) = std::thread::scope(|scope| {
        let one = scope.spawn(|| run_import(root, "servant.png", "servant", "1", "one"));
        let two = run_import(root, "servant.png", "servant", "1", "two");
        (one.join().unwrap(), two)
    });
    let rejected = if one.status.success() {
        two
    } else {
        assert!(two.status.success(), "{two:?}");
        one
    };
    failure(rejected, "別の登録名");
}

/// Define edges as exact blocks so the fixtures survive either capture scale.
fn block_pattern([w, h]: [usize; 2], seed: u32) -> Vec<u8> {
    let cells: Vec<u8> = texture([36, 20], seed)
        .into_iter()
        .enumerate()
        .filter_map(|(i, pixel)| (i % 36 % 4 == 0 && i / 36 % 4 == 0).then_some(pixel))
        .collect();
    (0..w * h)
        .map(|i| cells[(i / w * 5 / h) * 9 + i % w * 9 / w])
        .collect()
}

fn smooth_pattern([w, h]: [usize; 2], seed: u32) -> Vec<u8> {
    (0..w * h)
        .map(|i| {
            let x = ((i % w) as f64 + 0.5) / w as f64;
            let y = ((i / w) as f64 + 0.5) / h as f64;
            (128.
                + 65. * (35. * x + 23. * y + f64::from(seed)).sin()
                + 50. * (x * 14. - y * 21.).cos()) as u8
        })
        .collect()
}

#[test]
fn mirror_canvas_maps_the_local_proof_and_rejects_off_crop_friend_name() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    setup(root, false);
    let canvas = [1900, 1000];
    let mut frame = vec![24; canvas[0] * canvas[1]];
    let button = [82 + 2 * 690, 60 + 2 * 156];
    let button_pixels = block_pattern([49, 24], 8);
    let dense_button: Vec<_> = (0..98 * 48)
        .map(|i| button_pixels[i / 98 / 2 * 49 + i % 98 / 2])
        .collect();
    insert(&mut frame, canvas[0], button, 98, &dense_button);
    png(&root.join("anchor.png"), ANCHOR, &block_pattern(ANCHOR, 8));

    // These are the FGA support-list crops at the viewport's game scale.
    for (name, dims, xy, frame_dims, seed) in [
        (
            "servant.png",
            SERVANT,
            [button[0] - 1128, button[1] + 36],
            [68, 24],
            9,
        ),
        (
            "friend.png",
            FRIEND,
            [button[0] - 930, button[1] - 16],
            [218, 60],
            10,
        ),
    ] {
        insert(
            &mut frame,
            canvas[0],
            xy,
            frame_dims[0],
            &smooth_pattern(frame_dims, seed),
        );
        png(&root.join(name), dims, &smooth_pattern(dims, seed));
    }

    png(&root.join("frame.png"), canvas, &frame);
    fs::write(
        root.join("quest.yaml"),
        "version: 1\nquest: q\nparty: p\nruns: 1\nsupport: {}\nmirrored: true\nmirror_canvas: {window: [1900, 1000], crop: [82, 60, 1736, 880]}\nturns: [{wave: 1, actions: []}]\n",
    )
    .unwrap();
    let import = |source, kind, group| {
        cli(root)
            .args([
                "--quest",
                "quest.yaml",
                "--import-fga",
                source,
                "--kind",
                kind,
                "--row",
                "1",
                "--group",
                group,
            ])
            .output()
            .unwrap()
    };
    assert!(success(import("servant.png", "servant", "actor")).contains("portrait-fga-"));
    failure(
        import("friend.png", "friend", "player"),
        "十分に重なりません",
    );
}
