use anyhow::{Context, Result, bail};
use fgo::session::{
    confirmation::{self, Answer, Prompt},
    monitor_pause::{Reason, State},
    monitor_stop::Request,
};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) struct Running {
    pub command: String,
    identity: Identity,
}

#[derive(PartialEq, Deserialize, Serialize)]
struct Identity {
    pid: i32,
    started: String,
    executable: PathBuf,
    workspace: PathBuf,
}

#[derive(Deserialize, Serialize)]
pub(super) struct StopRequest {
    identity: Identity,
    pub token: String,
    request_file: (u64, u64),
    #[serde(default)]
    supports_after_run: bool,
    #[serde(default)]
    supports_pause: bool,
}

impl Running {
    pub(super) fn inspect(pid: i32, root: &Path) -> Result<Option<Self>> {
        if pid <= 1 {
            return Ok(None);
        }
        let pid_string = pid.to_string();
        let ps = output(
            "/bin/ps",
            &["-ww", "-p", &pid_string, "-o", "lstart=", "-o", "command="],
        )?;
        let Some(ps) = ps else { return Ok(None) };
        let ps = std::str::from_utf8(&ps)?.trim();
        let Some((started, command)) = ps.split_at_checked(24) else {
            return Ok(None);
        };
        let Some(files) = output(
            "/usr/sbin/lsof",
            &[
                "-nP",
                "-w",
                "-a",
                "-p",
                &pid_string,
                "-d",
                "cwd,txt",
                "-F0fn",
            ],
        )?
        else {
            return Ok(None);
        };
        let path = |kind: &[u8]| {
            let mut fields = files.split(|byte| *byte == 0);
            fields.find(|field| field.strip_prefix(b"\n") == Some(kind))?;
            let field = fields.next()?;
            let path = Path::new(std::str::from_utf8(field.strip_prefix(b"n")?).ok()?);
            path.canonicalize().ok()
        };
        let Some(executable) = path(b"ftxt") else {
            return Ok(None);
        };
        let Some(workspace) = path(b"fcwd") else {
            return Ok(None);
        };
        if workspace != root
            || root.join("target/debug/fgo").canonicalize().ok().as_ref() != Some(&executable)
        {
            return Ok(None);
        }
        Ok(Some(Self {
            command: command.trim().to_owned(),
            identity: Identity {
                pid,
                started: started.to_owned(),
                executable,
                workspace,
            },
        }))
    }

    pub(super) fn recorded(self, pid_file: &Path) -> Option<StopRequest> {
        let record = StopRequest::read(pid_file)?;
        let metadata = record.path(pid_file)?.metadata().ok()?;
        (record.identity == self.identity && record.owns(&metadata)).then_some(record)
    }

    #[cfg(unix)]
    pub(super) fn publish(self, pid_file: &Path, request: tempfile::NamedTempFile) -> Result<()> {
        let folder = pid_file.parent().context("実行記録の保存先が不明です")?;
        let token = request
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .context("停止要求の保存先が不明です")?
            .to_owned();
        let old_path = StopRequest::read(pid_file).and_then(|old| old.path(pid_file));
        let metadata = request.as_file().metadata()?;
        let mut record = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer(
            &mut record,
            &StopRequest {
                identity: self.identity,
                token,
                request_file: (metadata.dev(), metadata.ino()),
                supports_after_run: true,
                supports_pause: true,
            },
        )?;
        let (_, path) = request.keep()?;
        if let Err(error) = record.persist(pid_file.with_extension("process.json")) {
            let _ = fs::remove_file(path);
            return Err(error.into());
        }
        if let Some(path) = old_path {
            let _ = fs::remove_file(path);
        }
        Ok(())
    }
}

impl StopRequest {
    fn read(pid_file: &Path) -> Option<Self> {
        let bytes = fs::read(pid_file.with_extension("process.json")).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn path(&self, pid_file: &Path) -> Option<PathBuf> {
        let suffix = self.token.strip_prefix("stop-")?;
        if suffix.len() != 16 || !suffix.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return None;
        }
        Some(pid_file.parent()?.join(&self.token))
    }

    #[cfg(unix)]
    fn owns(&self, metadata: &fs::Metadata) -> bool {
        metadata.is_file() && self.request_file == (metadata.dev(), metadata.ino())
    }

    #[cfg(not(unix))]
    fn owns(&self, _: &fs::Metadata) -> bool {
        false
    }

    fn open(&self, pid_file: &Path, writable: bool) -> Result<File> {
        let path = self.path(pid_file).context("停止要求の保存先が不正です")?;
        let file = File::options().read(true).write(writable).open(path)?;
        anyhow::ensure!(
            self.owns(&file.metadata()?),
            "停止要求の保存先が変わりました"
        );
        Ok(file)
    }

    pub(super) fn pending_confirmation(&self, pid_file: &Path, run_id: &str) -> Option<Prompt> {
        let file = self.open(pid_file, false).ok()?;
        if Request::read(&file).ok()?.is_some()
            || (self.supports_pause && State::read(&file).ok()?.reason != Reason::Running)
        {
            return None;
        }
        confirmation::pending(&self.path(pid_file)?, run_id).ok()?
    }

    pub(super) fn answer_confirmation(
        &self,
        pid_file: &Path,
        run_id: &str,
        challenge: &str,
        answer: Answer,
    ) -> Result<()> {
        let stop = self.open(pid_file, false)?;
        anyhow::ensure!(
            Request::read(&stop)?.is_none()
                && (!self.supports_pause || State::read(&stop)?.reason == Reason::Running),
            "停止中または一時停止中は操作を承認できません"
        );
        confirmation::respond(
            &self.path(pid_file).context("確認先が不明です")?,
            run_id,
            challenge,
            answer,
        )
    }

    pub(super) fn after_run_status(&self, pid_file: &Path) -> Option<&'static str> {
        if !self.supports_after_run {
            return None;
        }
        match Request::read(&self.open(pid_file, false).ok()?).ok()? {
            None => Some("available"),
            Some(Request::AfterRun) => Some("pending"),
            Some(Request::Immediate) => None,
        }
    }

    pub(super) fn pause_status(&self, pid_file: &Path) -> Option<State> {
        if !self.supports_pause {
            return None;
        }
        let file = self.open(pid_file, false).ok()?;
        if !State::ready(&file).ok()? || Request::read(&file).ok()? == Some(Request::Immediate) {
            return None;
        }
        State::read(&file).ok()
    }

    #[cfg(unix)]
    pub(super) fn request_pause(&self, pid_file: &Path, epoch: u64, pause: bool) -> Result<()> {
        anyhow::ensure!(self.supports_pause, "この周回は一時停止に対応していません");
        State::request(&self.open(pid_file, true)?, epoch, pause)
    }

    #[cfg(unix)]
    pub(super) fn send(&self, pid_file: &Path, request: Request) -> Result<()> {
        anyhow::ensure!(
            request == Request::Immediate || self.supports_after_run,
            "この周回は終了後の停止に対応していません"
        );
        request.write(&self.open(pid_file, true)?)?;
        Ok(())
    }
}

fn output(program: &str, args: &[&str]) -> Result<Option<Vec<u8>>> {
    let mut output = tempfile::tempfile()?;
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "en_US.UTF-8")
        .env("TZ", "UTC")
        .stdout(output.try_clone()?)
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(1);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            child.wait()?;
            bail!("周回プロセスの確認がタイムアウトしました");
        }
        thread::sleep(Duration::from_millis(5));
    };
    if !status.success() {
        return Ok(None);
    }
    output.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    output.read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}
