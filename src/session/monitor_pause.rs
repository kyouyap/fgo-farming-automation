use super::monitor_stop::Request;
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

// Byte zero remains the independent stop request.
const OFFSET: u64 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reason {
    #[default]
    Running,
    Manual,
    DisplaySleep,
}

impl Reason {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "available",
            Self::Manual => "paused",
            Self::DisplaySleep => "display_sleep",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub epoch: u64,
    pub reason: Reason,
}

impl State {
    pub fn ready(file: &File) -> Result<bool> {
        Ok(file.metadata()?.len() == OFFSET + 9)
    }

    #[cfg(unix)]
    fn read_record(file: &File) -> Result<Self> {
        use std::os::unix::fs::FileExt;
        let mut buffer = [0; 9];
        match file.read_at(&mut buffer, OFFSET)? {
            0 => return Ok(Self::default()),
            9 => {}
            _ => anyhow::bail!("一時停止の記録が不完全です"),
        }
        let reason = match buffer[8] {
            0 => Reason::Running,
            1 => Reason::Manual,
            2 => Reason::DisplaySleep,
            _ => anyhow::bail!("一時停止の状態が不明です"),
        };
        Ok(Self {
            epoch: u64::from_be_bytes(buffer[..8].try_into()?),
            reason,
        })
    }

    #[cfg(not(unix))]
    fn read_record(_: &File) -> Result<Self> {
        anyhow::bail!("この環境では一時停止に対応していません")
    }

    pub fn read(file: &File) -> Result<Self> {
        file.lock_shared()?;
        let result = Self::read_record(file);
        file.unlock()?;
        result
    }

    #[cfg(unix)]
    fn update(file: &File, next: impl FnOnce(Self) -> Result<Reason>) -> Result<Self> {
        use std::os::unix::fs::FileExt;
        file.lock()?;
        let result = (|| {
            let mut state = Self::read_record(file)?;
            let reason = next(state)?;
            if reason != state.reason {
                state.epoch = state
                    .epoch
                    .checked_add(1)
                    .context("一時停止の回数が上限です")?;
                state.reason = reason;
                let mut buffer = [0; 9];
                buffer[..8].copy_from_slice(&state.epoch.to_be_bytes());
                buffer[8] = match reason {
                    Reason::Running => 0,
                    Reason::Manual => 1,
                    Reason::DisplaySleep => 2,
                };
                file.write_all_at(&buffer, OFFSET)?;
            }
            Ok(state)
        })();
        file.unlock()?;
        result
    }

    #[cfg(not(unix))]
    fn update(_: &File, _: impl FnOnce(Self) -> Result<Reason>) -> Result<Self> {
        anyhow::bail!("この環境では一時停止に対応していません")
    }

    pub fn request(file: &File, expected_epoch: u64, pause: bool) -> Result<()> {
        Self::request_with_display(file, expected_epoch, pause, display_asleep)
    }

    fn request_with_display(
        file: &File,
        expected_epoch: u64,
        pause: bool,
        is_asleep: impl FnOnce() -> bool,
    ) -> Result<()> {
        Self::update(file, |state| {
            ensure!(
                Self::ready(file)?,
                "実行プロセスが一時停止に対応していません"
            );
            ensure!(
                Request::read(file)? != Some(Request::Immediate),
                "停止要求があります"
            );
            ensure!(
                state.epoch == expected_epoch,
                "一時停止の状態が変わりました。再確認してください"
            );
            if pause {
                ensure!(state.reason == Reason::Running, "既に一時停止しています");
                Ok(Reason::Manual)
            } else {
                ensure!(state.reason != Reason::Running, "一時停止していません");
                ensure!(!is_asleep(), "Macの画面を起こしてから再開してください");
                Ok(Reason::Running)
            }
        })?;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn display_asleep() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayIsAsleep(display: u32) -> i32;
    }
    // CoreGraphics queries the current display without retaining a pointer.
    unsafe { CGDisplayIsAsleep(CGMainDisplayID()) != 0 }
}

#[cfg(not(target_os = "macos"))]
fn display_asleep() -> bool {
    false
}

pub(crate) struct Gate {
    file: File,
    paused_at: Option<Instant>,
    elapsed: Duration,
}

impl Gate {
    #[cfg(unix)]
    pub(crate) fn new(file: File) -> Result<Self> {
        use std::os::unix::fs::FileExt;
        file.lock()?;
        let initialized = (|| -> Result<()> {
            if !State::ready(&file)? {
                ensure!(
                    file.metadata()?.len() <= OFFSET,
                    "一時停止の記録が不完全です"
                );
                file.write_all_at(&[0; 9], OFFSET)?;
            }
            Ok(())
        })();
        file.unlock()?;
        initialized?;
        Ok(Self {
            file,
            paused_at: None,
            elapsed: Duration::ZERO,
        })
    }

    #[cfg(not(unix))]
    pub(crate) fn new(_: File) -> Result<Self> {
        anyhow::bail!("この環境では一時停止に対応していません")
    }

    pub(crate) fn now(&self) -> Instant {
        let now = Instant::now();
        now - self.elapsed - self.paused_at.map_or(Duration::ZERO, |start| now - start)
    }

    // Hold the pause record's shared lock through the transport write, then
    // release it before waiting for the mirroring service's receipt.
    pub(crate) fn dispatch(
        &self,
        epoch: u64,
        stop_at_boundary: bool,
        write: impl FnOnce() -> Result<()>,
    ) -> Result<bool> {
        self.dispatch_with_display(epoch, stop_at_boundary, display_asleep, write)
    }

    fn dispatch_with_display(
        &self,
        epoch: u64,
        stop_at_boundary: bool,
        is_asleep: impl FnOnce() -> bool,
        write: impl FnOnce() -> Result<()>,
    ) -> Result<bool> {
        self.file.lock_shared()?;
        let result = (|| {
            let state = State::read_record(&self.file)?;
            if state
                != (State {
                    epoch,
                    reason: Reason::Running,
                })
                || is_asleep()
            {
                return Ok(false);
            }
            super::verify_stop_after_reservation(Request::read(&self.file)?, stop_at_boundary)?;
            write()?;
            Ok(true)
        })();
        self.file.unlock()?;
        result
    }

    pub(crate) fn sample(&mut self, cancel: &AtomicBool) -> Result<State> {
        self.sample_with_display(cancel, display_asleep())
    }

    fn sample_with_display(&mut self, cancel: &AtomicBool, asleep: bool) -> Result<State> {
        ensure!(
            !cancel.load(Ordering::SeqCst)
                && Request::read(&self.file)? != Some(Request::Immediate),
            "手動停止"
        );
        let state = if asleep {
            State::update(&self.file, |_| Ok(Reason::DisplaySleep))
        } else {
            State::read(&self.file)
        }?;
        if state.reason != Reason::Running {
            self.paused_at.get_or_insert_with(Instant::now);
        } else if let Some(start) = self.paused_at.take() {
            self.elapsed += start.elapsed();
        }
        Ok(state)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn resumed_dispatch_requires_a_fresh_revision_and_stop_has_priority() -> Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        let mut gate = Gate::new(file.reopen()?)?;
        let cancel = AtomicBool::new(false);
        let original = gate.sample_with_display(&cancel, false)?;
        State::request_with_display(file.as_file(), original.epoch, true, || false)?;
        let paused = gate.sample_with_display(&cancel, false)?;
        let paused_time = gate.now();
        assert_eq!(paused.reason, Reason::Manual);
        assert_eq!(gate.now(), paused_time);
        assert!(Request::read(file.as_file())?.is_none());
        assert!(
            State::request_with_display(file.as_file(), original.epoch, false, || false).is_err()
        );
        let count = Cell::new(0);
        let tap = || {
            count.set(count.get() + 1);
            Ok(())
        };
        assert!(!gate.dispatch_with_display(paused.epoch, false, || false, tap)?);
        State::request_with_display(file.as_file(), paused.epoch, false, || false)?;
        let resumed = gate.sample_with_display(&cancel, false)?;
        assert_eq!(resumed.reason, Reason::Running);
        assert!(!gate.dispatch_with_display(original.epoch, false, || false, tap)?);
        assert!(gate.dispatch_with_display(resumed.epoch, false, || false, tap)?);
        Request::AfterRun.write(file.as_file())?;
        assert!(
            gate.dispatch_with_display(resumed.epoch, true, || false, tap)
                .is_err()
        );
        Request::Immediate.write(file.as_file())?;
        assert!(
            gate.dispatch_with_display(resumed.epoch, false, || false, tap)
                .is_err()
        );
        assert!(gate.sample_with_display(&cancel, false).is_err());
        assert_eq!(count.get(), 1);
        Ok(())
    }

    #[test]
    fn quartz_approval_before_pause_cannot_dispatch_after_resume() -> Result<()> {
        // This is the live pre-dispatch sequence in miniature: the Quartz
        // dialog was approved at `approved_epoch`, then the monitor paused and
        // resumed before the final mirrored-frame send.
        let file = tempfile::NamedTempFile::new()?;
        let mut gate = Gate::new(file.reopen()?)?;
        let cancel = AtomicBool::new(false);
        let approved_epoch = gate.sample_with_display(&cancel, false)?.epoch;

        State::request_with_display(file.as_file(), approved_epoch, true, || false)?;
        let paused = gate.sample_with_display(&cancel, false)?;
        State::request_with_display(file.as_file(), paused.epoch, false, || false)?;
        let resumed = gate.sample_with_display(&cancel, false)?;

        assert_ne!(approved_epoch, resumed.epoch);
        assert!(
            crate::mirror::require_approval_epoch(Some(approved_epoch), resumed.epoch).is_err()
        );

        // Even if the caller accidentally reached the actual dispatch gate
        // with the stale revision, it refuses the write before a tap occurs.
        let sent = Cell::new(false);
        assert!(!gate.dispatch_with_display(
            approved_epoch,
            true,
            || false,
            || {
                sent.set(true);
                Ok(())
            }
        )?);
        assert!(!sent.get());
        Ok(())
    }

    #[test]
    fn sleep_invalidates_the_capture_and_stays_paused_on_wake() -> Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        let mut gate = Gate::new(file.reopen()?)?;
        let cancel = AtomicBool::new(false);
        let original = gate.sample_with_display(&cancel, false)?;
        assert!(!gate.dispatch_with_display(
            original.epoch,
            false,
            || true,
            || panic!("screen asleep")
        )?);
        let slept = gate.sample_with_display(&cancel, true)?;
        assert_eq!(slept.reason, Reason::DisplaySleep);
        assert_eq!(gate.sample_with_display(&cancel, false)?, slept);
        assert!(State::request_with_display(file.as_file(), slept.epoch, false, || true).is_err());
        State::request_with_display(file.as_file(), slept.epoch, false, || false)?;
        assert_eq!(
            gate.sample_with_display(&cancel, false)?.reason,
            Reason::Running
        );
        Ok(())
    }
}
