use fgo::journal::Journal;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, process::Command};

#[test]
fn migrate_old_sqlite_profile_without_resetting_pending_debits() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let local = root.join(".local");
    fs::create_dir(&local)?;
    let yaml = "version: 1\nquest: example\nparty: p\nruns: unlimited\nmirrored: true\nap_cost: 40\napples: [{type: bronze, limit: 9}, {type: silver, limit: 3}]\nsupport: {}\nturns: [{wave: 1, actions: []}]\n";
    let path = root.join("q.yaml");
    fs::write(&path, yaml)?;
    let catalog = r#"{"parties":{"p":"p.png"}}"#;
    fs::write(local.join("catalog.json"), catalog)?;
    let party = b"old fixture";
    fs::write(local.join("p.png"), party)?;
    // Previous release (f5f20d5): hash the path relative to the process cwd.
    let cat = Sha256::new()
        .chain_update(catalog)
        .chain_update(".local/p.png")
        .chain_update(Sha256::digest(party))
        .finalize();
    let digest = format!(
        "{:x}",
        Sha256::new()
            .chain_update(yaml)
            .chain_update(format!("{cat:x}"))
            .finalize()
    );
    let old = json!({"id":"old","digest":digest,"path":path,"wins":2,"departure":3,"active":false,
        "finished":false,"usage":{"counts":{"bronze":7,"silver":1},"selection":null,"pending":"bronze","pending_quantity":2,
        "before_ap":8,"before_stock":33},"reason":"interrupted","other":{"keep":true}});
    let db = Connection::open(local.join("runs.sqlite3"))?;
    db.execute_batch("CREATE TABLE runs(id TEXT PRIMARY KEY,state TEXT NOT NULL,finished INTEGER NOT NULL);
        CREATE TABLE events(id TEXT,departure INTEGER,event TEXT,created TEXT DEFAULT CURRENT_TIMESTAMP);
        INSERT INTO events(id,departure,event) VALUES('old',1,'Victory'),('old',2,'Abort'),('old',3,'Victory');")?;
    db.execute("INSERT INTO runs VALUES('old',?,0),('past',?,1)",params![old.to_string(),json!({"id":"past","path":root.join("past.yaml"),"finished":true,"wins":0,"departure":0,"usage":{"counts":{}}}).to_string()])?;
    let state = || -> Value {
        serde_json::from_str(
            &db.query_row("SELECT state FROM runs WHERE id='old'", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
        )
        .unwrap()
    };
    let call = |apply: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fgo"));
        cmd.current_dir(&root)
            .env("PATH", "/nonexistent")
            .args(["migrate-profile", "old"]);
        if apply {
            cmd.arg("--apply");
        }
        cmd.output().unwrap()
    };
    let view = || -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_farm-status"))
            .current_dir(&root)
            .env("PATH", "/nonexistent")
            .arg("--root")
            .arg(&root)
            .args(["--profile", "q.yaml", "--run", "old"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    };
    assert!(view()["budgets"].is_null());
    let preview = call(false);
    assert!(
        preview.status.success(),
        "{}",
        String::from_utf8_lossy(&preview.stderr)
    );
    assert_eq!(state(), old);
    fs::write(&path, yaml.replace("limit: 9", "limit: 90"))?;
    assert!(!call(true).status.success());
    fs::write(&path, yaml)?;
    fs::write(local.join("p.png"), "changed")?;
    assert!(!call(true).status.success());
    fs::write(local.join("p.png"), party)?;
    let lock = Journal::open(&local)?;
    assert!(!call(true).status.success());
    drop(lock);
    assert_eq!(state(), old);
    for _ in 0..2 {
        let out = call(true);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let mut current = state();
        assert_eq!(
            current.as_object_mut().unwrap().remove("profile").unwrap()["quest"],
            "example"
        );
        assert_eq!(current, old);
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM events WHERE event='AttachProfile'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            1
        );
        let status = view();
        assert_eq!(status["wins"], 2);
        assert_eq!(status["left"], json!([2, 2]));
        assert_eq!(status["modes"], json!([]));
        assert_eq!(status["limits"], json!([9, 3]));
    }
    let mut j = Journal::open(&local)?;
    let run = j.get("old")?;
    assert!(run.just_won());
    assert_eq!(run.usage.pending_quantity, Some(2));
    assert!(j.resume("old", &digest).is_err());
    Ok(())
}
