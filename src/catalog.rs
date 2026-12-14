use crate::config::Quest;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};
#[derive(Deserialize)]
struct Index {
    #[serde(default)]
    servants: HashMap<String, Vec<String>>,
    #[serde(default)]
    ces: HashMap<String, u32>,
    parties: HashMap<String, String>,
}
#[derive(Serialize, Debug, Default)]
pub struct Catalog {
    pub name: Option<String>,
    pub nps: Vec<String>,
    pub ce: Option<u32>,
    pub party: PathBuf,
    pub templates: PathBuf,
    pub digest: String,
}
pub fn resolve(q: &Quest, root: &Path) -> Result<Catalog> {
    resolve_in(q, root, None)
}
fn resolve_in(q: &Quest, root: &Path, copy_to: Option<&Path>) -> Result<Catalog> {
    let index = root.join("catalog.json");
    let raw =
        fs::read(&index).with_context(|| format!("登録情報が必要です {}", index.display()))?;
    let idx: Index = serde_json::from_slice(&raw)?;
    let party = root.join(idx.parties.get(&q.party).context("未登録の編成 parties")?);
    let nps = match &q.support.servant {
        None => vec![],
        Some(n) => idx
            .servants
            .get(n)
            .filter(|a| !a.is_empty() && a.iter().all(|s| !s.trim().is_empty()))
            .context("未登録のサーヴァント・宝具 servants")?
            .clone(),
    };
    let ce = q
        .support
        .ce
        .as_ref()
        .map(|n| idx.ces.get(n).copied().context("未登録の礼装 ces"))
        .transpose()?;
    let templates = root.join("templates");
    let mut hash = Sha256::new();
    hash.update(raw);
    let mut files = vec![party.clone()];
    if templates.is_dir() {
        for item in fs::read_dir(&templates)? {
            let p = item?.path();
            if p.is_file() {
                files.push(p)
            }
        }
    }
    files.sort();
    files.dedup();
    for p in files {
        let bytes = fs::read(&p).with_context(|| p.display().to_string())?;
        ensure!(!bytes.is_empty(), "empty {}", p.display());
        hash.update(p.as_os_str().as_encoded_bytes());
        if let Some(dir) = copy_to {
            if p == party {
                fs::write(dir.join("party.png"), &bytes)?;
            }
            if p.parent() == Some(templates.as_path()) {
                fs::write(
                    dir.join("templates")
                        .join(p.file_name().context("template name")?),
                    &bytes,
                )?;
            }
        }
        hash.update(Sha256::digest(bytes));
    }
    Ok(Catalog {
        name: q.support.servant.clone(),
        nps,
        ce,
        party,
        templates,
        digest: format!("{:x}", hash.finalize()),
    })
}
impl Catalog {
    pub fn pin(&self, q: &Quest, root: &Path) -> Result<(Self, tempfile::TempDir)> {
        let dir = tempfile::Builder::new()
            .prefix("session-")
            .tempdir_in(root)?;
        fs::create_dir(dir.path().join("templates"))?;
        let mut frozen = resolve_in(q, root, Some(dir.path()))?;
        ensure!(frozen.digest == self.digest, "手本が変更されています");
        frozen.templates = dir.path().join("templates");
        frozen.party = dir.path().join("party.png");
        Ok((frozen, dir))
    }
    pub fn summary(&self, q: &Quest) -> String {
        format!(
            "{} / {:?} / apples [{}]",
            q.quest,
            q.runs,
            q.apples
                .iter()
                .map(|a| format!("{:?}={}", a.kind, a.limit))
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

impl Catalog {
    /// Check only the assets required for this particular quest.
    pub fn preflight(&self, q: &Quest) -> Result<()> {
        use crate::config::Action;
        let mut files = std::collections::BTreeSet::from([self.party.clone()]);
        let mut add = |name: &str| {
            files.insert(self.templates.join(format!("{name}.png")));
        };
        if q.support.friends_only {
            add("friend");
        }
        if let Some(id) = self.ce {
            ensure!(id > 0, "礼装IDは正の整数です");
            add(&format!("ce-{id}"));
        }
        add("selected-1");
        add("selected-2");
        for action in q.turns.iter().flat_map(|t| &t.actions) {
            match action {
                Action::Skill { skill } => {
                    let key = (skill.servant - 1) * 3 + skill.slot;
                    add(&format!("ready-{key}"));
                    add(&format!("spent-{key}"));
                    if skill.target.is_some() {
                        add("target");
                    }
                }
                Action::Np { np } => add(&format!("np-{np}")),
            }
        }
        let mut keys = vec![];
        for apple in q.apples.iter().filter(|a| a.limit > 0) {
            let key = format!("{:?}", apple.kind).to_lowercase();
            add(&format!("item-{key}"));
            add(&format!("confirm-{key}-one"));
            add("confirm-ok");
            keys.push(key);
        }
        let payload = serde_json::json!({"images": files, "keys":keys,"counts":self.templates.join("counts.json")});
        let result = std::process::Command::new(".venv/bin/python")
            .args(["-m", "vision.validate", &payload.to_string()])
            .output()?;
        ensure!(
            result.status.success(),
            "手本の不足または不正\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        Ok(())
    }
}
