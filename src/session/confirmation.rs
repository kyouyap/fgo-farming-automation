//! A single monitor process can answer a displayed, live confirmation request.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tempfile::{Builder, NamedTempFile, TempDir};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    QuestMenu,
    QuestOpen,
    Support,
    Start,
    Repeat,
    RepeatSupport,
    CommandSpell1,
    CommandSpell2,
    CommandSpell3,
    Quartz,
}

impl Kind {
    pub fn command_spell_slot(self) -> Option<u8> {
        match self {
            Self::CommandSpell1 => Some(1),
            Self::CommandSpell2 => Some(2),
            Self::CommandSpell3 => Some(3),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Prompt {
    pub run_id: String,
    pub challenge: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Approve,
    Reject,
    CommandSpell(u8),
    Quartz,
}

impl Answer {
    fn matches(self, kind: Kind) -> bool {
        match self {
            Self::Approve => kind.command_spell_slot().is_none() && kind != Kind::Quartz,
            Self::Quartz => kind == Kind::Quartz,
            Self::Reject => true,
            Self::CommandSpell(slot) => kind.command_spell_slot() == Some(slot),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Approved,
    StoppedAfterRun,
}

pub(super) struct Channel(TempDir);

pub(super) struct Pending {
    directory: TempDir,
    prompt_path: PathBuf,
    kind: Kind,
}

impl Channel {
    pub(super) fn create(stop: &Path) -> Result<Self> {
        let directory = directory_path(stop);
        let name = directory
            .file_name()
            .and_then(|s| s.to_str())
            .context("確認先が不明です")?;
        Ok(Self(Builder::new().prefix(name).rand_bytes(0).tempdir_in(
            directory.parent().context("確認先が不明です")?,
        )?))
    }

    pub(super) fn publish(&self, run_id: &str, kind: Kind) -> Result<Pending> {
        let directory = Builder::new()
            .prefix("ask-")
            .rand_bytes(24)
            .tempdir_in(self.0.path())?;
        let challenge = directory
            .path()
            .file_name()
            .and_then(|s| s.to_str())
            .context("操作確認を作成できません")?;
        let prompt_path = self.0.path().join("pending.json");
        publish(
            &prompt_path,
            &Prompt {
                run_id: run_id.into(),
                challenge: challenge.into(),
                kind,
            },
        )?;
        Ok(Pending {
            directory,
            prompt_path,
            kind,
        })
    }
}

impl Pending {
    pub(super) fn answer(&self) -> Result<Option<Answer>> {
        let reply: Option<Answer> = read(&self.directory.path().join("answer.json"))?;
        ensure!(
            reply.is_none_or(|answer| answer.matches(self.kind)),
            "承認された操作の種類または対象枠が一致しません"
        );
        Ok(reply)
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.prompt_path);
    }
}

pub fn pending(stop: &Path, run_id: &str) -> Result<Option<Prompt>> {
    let directory = directory_path(stop);
    let Some(prompt) = read::<Prompt>(&directory.join("pending.json"))? else {
        return Ok(None);
    };
    if prompt.run_id != run_id || !valid_challenge(&prompt.challenge) {
        return Ok(None);
    }
    let answer = directory.join(&prompt.challenge).join("answer.json");
    Ok(read::<Answer>(&answer)?.is_none().then_some(prompt))
}

pub fn respond(stop: &Path, run_id: &str, challenge: &str, answer: Answer) -> Result<()> {
    let prompt = pending(stop, run_id)?.context("承認待ちの操作がありません")?;
    ensure!(
        prompt.challenge == challenge,
        "操作確認が変わりました。画面を再確認してください"
    );
    ensure!(
        answer.matches(prompt.kind),
        "承認する操作の種類または対象枠が一致しません"
    );
    publish(
        &directory_path(stop)
            .join(prompt.challenge)
            .join("answer.json"),
        &answer,
    )
    .context("操作確認を送信できません")
}

fn directory_path(stop: &Path) -> PathBuf {
    stop.with_extension("approvals")
}

fn valid_challenge(challenge: &str) -> bool {
    challenge.strip_prefix("ask-").is_some_and(|token| {
        token.len() == 24 && token.bytes().all(|byte| byte.is_ascii_alphanumeric())
    })
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn publish(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut file = NamedTempFile::new_in(path.parent().context("確認先が不明です")?)?;
    serde_json::to_writer(&mut file, value)?;
    file.persist_noclobber(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quartz_rejects_other_prompt_answers_and_replay() -> Result<()> {
        let workspace = tempfile::tempdir()?;
        let stop = workspace.path().join("stop-fixture");
        let channel = Channel::create(&stop)?;
        let first = channel.publish("run", Kind::Quartz)?;
        let prompt = pending(&stop, "run")?.unwrap();
        for answer in [Answer::Approve, Answer::CommandSpell(1)] {
            assert!(respond(&stop, "run", &prompt.challenge, answer).is_err());
        }
        respond(&stop, "run", &prompt.challenge, Answer::Quartz)?;
        assert_eq!(first.answer()?, Some(Answer::Quartz));
        drop(first);
        let _second = channel.publish("run", Kind::Quartz)?;
        assert!(respond(&stop, "run", &prompt.challenge, Answer::Quartz).is_err());
        assert!(!Answer::Quartz.matches(Kind::Start));
        assert!(!Answer::Quartz.matches(Kind::CommandSpell1));
        Ok(())
    }
    #[test]
    fn a_reply_cannot_approve_the_next_action() -> Result<()> {
        let workspace = tempfile::tempdir()?;
        let stop = workspace.path().join("stop-fixture");
        let channel = Channel::create(&stop)?;
        let first = channel.publish("run", Kind::QuestMenu)?;
        let request = pending(&stop, "run")?.unwrap();
        assert_eq!(request.kind, Kind::QuestMenu);
        assert!(pending(&stop, "other-run")?.is_none());
        respond(&stop, "run", &request.challenge, Answer::Approve)?;
        assert_eq!(first.answer()?, Some(Answer::Approve));
        assert!(respond(&stop, "run", &request.challenge, Answer::Reject).is_err());
        drop(first);

        let second = channel.publish("run", Kind::QuestOpen)?;
        let next = pending(&stop, "run")?.unwrap();
        assert_eq!(next.kind, Kind::QuestOpen);
        assert_ne!(request.challenge, next.challenge);
        assert!(respond(&stop, "run", &request.challenge, Answer::Approve).is_err());
        assert_eq!(second.answer()?, None);
        respond(&stop, "run", &next.challenge, Answer::Reject)?;
        assert_eq!(second.answer()?, Some(Answer::Reject));
        drop(second);
        drop(channel);
        assert!(fs::read_dir(workspace.path())?.next().is_none());
        Ok(())
    }

    #[test]
    fn each_spell_requires_its_own_prompt_kind_slot_and_challenge() -> Result<()> {
        let workspace = tempfile::tempdir()?;
        let stop = workspace.path().join("stop-fixture");
        let channel = Channel::create(&stop)?;
        let mut previous = None;
        for (slot, kind, wire) in [
            (1, Kind::CommandSpell1, "command_spell1"),
            (2, Kind::CommandSpell2, "command_spell2"),
            (3, Kind::CommandSpell3, "command_spell3"),
        ] {
            let order = channel.publish("run", kind)?;
            let prompt = pending(&stop, "run")?.unwrap();
            assert_eq!(serde_json::to_value(&prompt)?["kind"], wire);
            if let Some(old) = previous.as_deref() {
                assert!(respond(&stop, "run", old, Answer::CommandSpell(slot)).is_err());
            }
            assert!(respond(&stop, "run", &prompt.challenge, Answer::Approve).is_err());
            assert!(
                respond(
                    &stop,
                    "run",
                    &prompt.challenge,
                    Answer::CommandSpell(slot % 3 + 1)
                )
                .is_err()
            );
            assert_eq!(order.answer()?, None);
            respond(&stop, "run", &prompt.challenge, Answer::CommandSpell(slot))?;
            assert_eq!(order.answer()?, Some(Answer::CommandSpell(slot)));
            assert!(respond(&stop, "run", &prompt.challenge, Answer::CommandSpell(slot)).is_err());
            previous = Some(prompt.challenge);
        }

        let order = channel.publish("run", Kind::CommandSpell2)?;
        publish(
            &order.directory.path().join("answer.json"),
            &Answer::Approve,
        )?;
        assert!(order.answer().is_err());
        Ok(())
    }
}
