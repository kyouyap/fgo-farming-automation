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
    for p in files {
        let bytes = fs::read(&p).with_context(|| p.display().to_string())?;
        ensure!(!bytes.is_empty(), "empty {}", p.display());
        hash.update(p.as_os_str().as_encoded_bytes());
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
