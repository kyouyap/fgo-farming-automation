pub(super) mod screen;
pub(crate) use screen::ScreenMovie;

use super::replay::SavedFrame;
use crate::{
    config::{Quest, RecordWindow},
    journal::Run,
    vision::{MAX_DIAGNOSTIC_FRAME_BYTES, Observation},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, DirBuilder},
    io::{ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Instant,
};

const MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;

/// The recorders a run asked for. Neither creates a file or directory until
/// it has a confirmed image to keep.
pub(super) fn opted_in(q: &Quest, root: &Path) -> (Option<Recorder>, Option<ScreenMovie>) {
    let diagnostics = (q.diagnostic_frames > 0).then(|| Recorder::new(root, q.diagnostic_frames));
    let screen = q.record_screen.then(|| {
        ScreenMovie::new(
            q.record_window.unwrap_or(RecordWindow::First),
            q.record_scope,
            root,
        )
    });
    (diagnostics, screen)
}

pub(super) struct Recorder {
    root: PathBuf,
    directory: Option<PathBuf>,
    frames: Vec<SavedFrame>,
    limit: usize,
    bytes: usize,
    last: Option<(u64, Instant)>,
}

impl Recorder {
    pub(super) fn new(root: &Path, limit: u8) -> Self {
        Self {
            root: root.into(),
            directory: None,
            frames: Vec::new(),
            limit: usize::from(limit),
            bytes: 0,
            last: None,
        }
    }

    pub(super) fn save(&mut self, o: &Observation, png: &[u8]) -> Result<bool> {
        if self.frames.len() >= self.limit || self.bytes >= MAX_TOTAL_BYTES {
            return Ok(false);
        }
        if !o.diagnostic_eligible()
            || self.last.is_some_and(|(id, _)| id == o.id)
            || png.is_empty()
            || png.len() > MAX_DIAGNOSTIC_FRAME_BYTES
            || png.len() > MAX_TOTAL_BYTES - self.bytes
        {
            return Ok(true);
        }

        let now = Instant::now();
        let name: PathBuf = format!("{:03}-{}.png", self.frames.len() + 1, o.screen).into();
        let dir = self.directory()?;
        write_new(dir, &dir.join(&name), png)?;
        self.frames.push(SavedFrame {
            png: name,
            points: o.geometry.points_size,
            origin: [0, 0],
            delay_ms: self.last.map_or(0, |(_, time)| {
                u32::try_from(now.duration_since(time).as_millis()).unwrap_or(u32::MAX)
            }),
        });
        self.bytes += png.len();
        self.last = Some((o.id, now));
        Ok(self.frames.len() < self.limit && self.bytes < MAX_TOTAL_BYTES)
    }

    fn directory(&mut self) -> Result<&Path> {
        check_directory(&self.root, false)?;
        let parent = self.root.join("diagnostics");
        if self.directory.is_none() {
            create_private_directory(&parent)?;
            let directory = tempfile::Builder::new()
                .prefix("capture-")
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir_in(&parent)?
                .keep();
            self.directory = Some(directory);
        }
        check_directory(&parent, true)?;
        let dir = self.directory.as_deref().context("保存先がありません")?;
        check_directory(dir, true)?;
        Ok(dir)
    }

    pub(super) fn finish(mut self) -> Result<Option<PathBuf>> {
        if self.frames.is_empty() {
            return Ok(None);
        }
        let manifest = serde_json::to_vec_pretty(&self.frames)?;
        let dir = self.directory()?;
        let path = dir.join("frames.json");
        write_new(dir, &path, &manifest)?;
        Ok(Some(path))
    }
}

pub(super) fn save_bond(root: &Path, run: &Run, o: &Observation, png: &[u8]) -> Result<()> {
    let label = o.bond_capture_label().context("絆画面を照合できません")?;
    ensure!(
        run.departure > 0
            && run.id.len() == 24
            && run.id.bytes().all(|c| c.is_ascii_hexdigit())
            && !png.is_empty(),
        "絆画面の保存先または画像が不正です"
    );
    check_directory(root, false)?;
    let parent = root.join("bond");
    create_private_directory(&parent)?;
    let dir = parent.join(&run.id);
    create_private_directory(&dir)?;
    let digest = Sha256::digest(png);
    let path = dir.join(format!("{}-{label}-{digest:x}.png", run.departure));
    match fs::symlink_metadata(&path) {
        Ok(meta) => {
            ensure!(
                meta.is_file() && meta.permissions().mode() & 0o077 == 0 && fs::read(&path)? == png,
                "絆画面の保存先が安全なファイルではありません {}",
                path.display()
            );
            return Ok(());
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    write_new(&dir, &path, png)
}

fn create_private_directory(path: &Path) -> Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    check_directory(path, true)
}

fn check_directory(path: &Path, private: bool) -> Result<()> {
    let meta = fs::symlink_metadata(path).with_context(|| path.display().to_string())?;
    ensure!(
        meta.is_dir() && (!private || meta.permissions().mode() & 0o077 == 0),
        "画像の保存先が安全なディレクトリではありません {}",
        path.display()
    );
    Ok(())
}

fn write_new(dir: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.persist_noclobber(path)
        .with_context(|| format!("画像の保存先 {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Color, mirror::Geometry, vision::Row};
    use std::os::unix::fs::symlink;

    fn location() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(".local");
        fs::create_dir(&root).unwrap();
        (temp, root)
    }

    fn obs(id: u64, screen: &str) -> Observation {
        Observation {
            id,
            screen: screen.into(),
            wave: Some(1),
            turn: Some(1),
            cards: [Some(Color::Arts); 5],
            geometry: Geometry {
                window: 13,
                origin: [587, 72],
                pixels: [320, 180],
                points_size: [320, 180],
                rect: [0, 0, 320, 180],
            },
            ..Default::default()
        }
    }

    fn png() -> Vec<u8> {
        let mut data = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut data, 320, 180);
            encoder.set_color(png::ColorType::Grayscale);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&vec![32; 320 * 180]).unwrap();
        }
        data
    }

    fn quest(settings: &str) -> crate::config::Quest {
        crate::config::parse(&format!(
            "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {{}}\n{settings}turns: [{{wave: 1, actions: []}}]\n"
        ))
        .unwrap()
    }

    #[test]
    fn opted_in_creates_nothing_when_disabled() {
        let (temp, root) = location();
        let (diagnostics, screen) = opted_in(&quest(""), &root);
        assert!(diagnostics.is_none() && screen.is_none());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn enabled_battle_recording_writes_nothing_without_confirmed_frames() {
        let (_temp, root) = location();
        let (diagnostics, screen) = opted_in(&quest("record_screen: true\n"), &root);
        assert!(diagnostics.is_none());
        assert!(screen.unwrap().finish(&root).unwrap().is_empty());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);

        let (diagnostics, screen) = opted_in(&quest("diagnostic_frames: 5\n"), &root);
        assert!(screen.is_none());
        assert!(diagnostics.unwrap().finish().unwrap().is_none());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }

    #[test]
    fn no_output_for_disabled_frames_or_sensitive_and_unverified_screens() {
        let (_temp, root) = location();
        let image = png();
        let mut disabled = Recorder::new(&root, 0);
        assert!(!disabled.save(&obs(1, "battle"), &image).unwrap());
        assert!(disabled.finish().unwrap().is_none());

        let mut recorder = Recorder::new(&root, 5);
        for name in [
            "unknown",
            "loading",
            "flow_uncertain",
            "support",
            "party",
            "friend_request",
            "foreign",
            "loot",
        ] {
            assert!(recorder.save(&obs(1, name), &image).unwrap());
        }
        let mut ambiguous = obs(1, "battle");
        ambiguous.screen_overlap = true;
        assert!(recorder.save(&ambiguous, &image).unwrap());
        ambiguous.screen_overlap = false;
        ambiguous.turn = None;
        assert!(recorder.save(&ambiguous, &image).unwrap());
        let mut overlay = obs(2, "cards");
        overlay.rows.push(Row {
            player_alias: Some("fixture".into()),
            ..Default::default()
        });
        assert!(recorder.save(&overlay, &image).unwrap());
        assert!(recorder.finish().unwrap().is_none());
        assert!(!root.join("diagnostics").exists());
    }

    #[test]
    fn private_recording_is_bounded_and_replayable_without_window_origin() {
        let (_temp, root) = location();
        let image = png();
        let mut recorder = Recorder::new(&root, 2);
        assert!(recorder.save(&obs(7, "battle"), &image).unwrap());
        assert!(recorder.save(&obs(7, "battle"), &image).unwrap());
        assert!(!recorder.save(&obs(9, "cards"), &image).unwrap());
        assert!(!recorder.save(&obs(10, "battle"), &image).unwrap());
        let manifest = recorder.finish().unwrap().unwrap();
        let dir = manifest.parent().unwrap();
        for path in [dir, dir.parent().unwrap(), &manifest] {
            assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
        }
        let frames: serde_json::Value =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        let frames = frames.as_array().unwrap();
        assert_eq!(frames.len(), 2);
        for (i, name) in ["001-battle.png", "002-cards.png"].into_iter().enumerate() {
            assert_eq!(frames[i]["png"], name);
            assert_eq!(frames[i]["origin"], serde_json::json!([0, 0]));
            assert_eq!(frames[i]["points"], serde_json::json!([320, 180]));
            assert_eq!(fs::read(dir.join(name)).unwrap(), image);
        }
        assert_eq!(fs::read_dir(dir).unwrap().count(), 3);
    }

    #[test]
    fn byte_limit_skips_large_frames_and_stops_at_the_total() {
        let (_temp, root) = location();
        let image = png();
        let mut recorder = Recorder::new(&root, 5);
        assert!(
            recorder
                .save(&obs(1, "battle"), &vec![0; MAX_DIAGNOSTIC_FRAME_BYTES + 1])
                .unwrap()
        );
        assert!(!root.join("diagnostics").exists());
        recorder.bytes = MAX_TOTAL_BYTES - image.len();
        assert!(!recorder.save(&obs(2, "battle"), &image).unwrap());
        assert!(!recorder.save(&obs(3, "cards"), &image).unwrap());
        let manifest = recorder.finish().unwrap().unwrap();
        assert_eq!(fs::read_dir(manifest.parent().unwrap()).unwrap().count(), 2);
    }

    #[test]
    fn recording_refuses_linked_directories_and_existing_images_or_manifests() {
        let (temp, root) = location();
        let external = temp.path().join("external");
        fs::create_dir(&external).unwrap();
        symlink(&external, root.join("diagnostics")).unwrap();
        let image = png();
        assert!(
            Recorder::new(&root, 1)
                .save(&obs(1, "battle"), &image)
                .is_err()
        );
        assert_eq!(fs::read_dir(&external).unwrap().count(), 0);
        fs::remove_file(root.join("diagnostics")).unwrap();

        let mut recorder = Recorder::new(&root, 3);
        recorder.save(&obs(1, "battle"), &image).unwrap();
        let dir = recorder.directory().unwrap().to_owned();
        let preserved = external.join("existing.png");
        fs::write(&preserved, b"preserve").unwrap();
        let image_path = dir.join("002-battle.png");
        symlink(&preserved, &image_path).unwrap();
        assert!(recorder.save(&obs(2, "battle"), &image).is_err());
        assert!(fs::symlink_metadata(&image_path).unwrap().is_symlink());
        let manifest = dir.join("frames.json");
        fs::write(&manifest, b"existing manifest").unwrap();
        assert!(recorder.finish().is_err());
        assert_eq!(fs::read(manifest).unwrap(), b"existing manifest");
        assert_eq!(fs::read(preserved).unwrap(), b"preserve");

        let linked_root = temp.path().join("linked-root");
        symlink(&root, &linked_root).unwrap();
        assert!(
            Recorder::new(&linked_root, 1)
                .save(&obs(6, "battle"), &image)
                .is_err()
        );
    }
}

#[cfg(test)]
mod bond_tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn bond_images_are_private_and_do_not_clobber_same_departure_evidence() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let run = Run {
            id: "0123456789abcdef01234567".into(),
            departure: 2,
            ..Default::default()
        };
        let observation = Observation {
            screen: "bond_up".into(),
            ..Default::default()
        };
        save_bond(root, &run, &observation, b"first").unwrap();
        save_bond(root, &run, &observation, b"first").unwrap();
        save_bond(root, &run, &observation, b"second").unwrap();
        let parent = root.join("bond");
        let dir = parent.join(&run.id);
        for path in [parent, dir.clone()] {
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        let images = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        assert_eq!(images.len(), 2);
        for image in images {
            assert_eq!(
                fs::metadata(&image).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let path = dir.join(format!("2-bond-up-{:x}.png", Sha256::digest(b"first")));
        fs::write(&path, b"preserved").unwrap();
        assert!(save_bond(root, &run, &observation, b"first").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"preserved");
    }

    #[test]
    fn bond_capture_refuses_symlinks_at_every_managed_component() {
        let run = Run {
            id: "0123456789abcdef01234567".into(),
            departure: 2,
            ..Default::default()
        };
        let observation = Observation {
            screen: "bond_up".into(),
            ..Default::default()
        };
        for component in 0..=3 {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("data");
            let external = temp.path().join("outside");
            create_private_directory(&external).unwrap();
            let parent = root.join("bond");
            let dir = parent.join(&run.id);
            let preserved = external.join("preserved");
            fs::write(&preserved, b"untouched").unwrap();
            let candidates = [
                root.clone(),
                parent,
                dir.clone(),
                dir.join(format!("2-bond-up-{:x}.png", Sha256::digest(b"capture"))),
            ];
            for path in &candidates[..component] {
                create_private_directory(path).unwrap();
            }
            let target = if component == 3 {
                &preserved
            } else {
                &external
            };
            symlink(target, &candidates[component]).unwrap();
            assert!(save_bond(&root, &run, &observation, b"capture").is_err());
            assert_eq!(fs::read(&preserved).unwrap(), b"untouched");
            assert_eq!(fs::read_dir(&external).unwrap().count(), 1);
        }
    }
}
