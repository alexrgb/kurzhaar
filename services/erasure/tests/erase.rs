#[path = "../../../crates/clickhouse/tests/support.rs"]
mod ch;

use ch::{now_ms, row, Env};
use kurzhaar_erasure::config::{ClusterConfig, Settings};
use kurzhaar_erasure::{render, run, succeeded, Request};
use kurzhaar_identity::IdentityKey;
use std::time::Duration;

const ID: &str = "anna@example.com";
const KEY_NEW: &str = "11111111111111111111111111111111111111111111111111111111111111aa";
const KEY_OLD: &str = "22222222222222222222222222222222222222222222222222222222222222bb";

struct Rig {
    envs: Vec<(&'static str, Env)>,
    audit: std::path::PathBuf,
    hashes: Vec<String>,
    neighbour: String,
}

fn key(hex: &str) -> IdentityKey {
    IdentityKey::from_hex(hex).unwrap()
}

/// Three databases with the same events: a person with the id under the current and an earlier
/// key, a neighbour who shares nothing, the same session hash on another site, and a stranger.
async fn rig() -> Option<Rig> {
    let mut envs = Vec::new();
    for target in ["raw", "api", "dashboard"] {
        envs.push((target, ch::env(target).await?));
    }
    let new = key(KEY_NEW).hash("acme", ID).unwrap();
    let old = key(KEY_OLD).hash("acme", ID).unwrap();
    let neighbour = key(KEY_NEW).hash("acme", "bob@example.com").unwrap();
    let t = now_ms();
    for (_, env) in &envs {
        let with = |site: &str, session: &str, uid: &str, n: i64| {
            let mut r = row(site, session, t - n);
            r.uid_hash = uid.into();
            r
        };
        let rows = vec![
            // Before the identify call: no hash, same session hash as the next two.
            with("acme", "sA", "", 5000),
            with("acme", "sA", &new, 4000),
            with("acme", "sA", &new, 3000),
            // Another day, hashed with the earlier key.
            with("acme", "sB", &old, 2000),
            // A neighbour, and a stranger.
            with("acme", "sC", &neighbour, 1500),
            with("acme", "sC", "", 1400),
            with("acme", "sD", "", 1300),
            // The same session hash and hash on another site.
            with("other", "sA", &new, 1200),
        ];
        env.client().insert_events(&rows, "seed").await.unwrap();
    }
    let audit = std::env::temp_dir().join(format!("kz-erase-{}-{}.jsonl", std::process::id(), t));
    let _ = std::fs::remove_file(&audit);
    Some(Rig {
        envs,
        audit,
        hashes: vec![new, old],
        neighbour,
    })
}

impl Rig {
    fn settings(&self) -> Settings {
        Settings {
            clusters: self
                .envs
                .iter()
                .map(|(name, env)| ClusterConfig {
                    name,
                    url: env.url.clone(),
                    user: None,
                    password: None,
                    database: env.database.clone(),
                })
                .collect(),
            audit_file: self.audit.clone(),
            keys: vec![key(KEY_NEW), key(KEY_OLD)],
            timeout: Duration::from_secs(60),
        }
    }

    fn request(&self, dry_run: bool) -> Request {
        Request {
            site: "acme".into(),
            hashes: self.hashes.clone(),
            actor: "tester".into(),
            dry_run,
            keys_tried: 2,
        }
    }

    async fn counts(&self, env: &Env) -> (u64, u64) {
        (
            env.count("SELECT count() FROM {db}.events WHERE site_id = 'acme'")
                .await,
            env.count("SELECT count() FROM {db}.events WHERE site_id = 'other'")
                .await,
        )
    }
}

// verifies: REQ-PRIVACY-0RVD.S1 (events with the matching hash are removed from all three clusters)
// verifies: REQ-PRIVACY-0RVD.S2 (the events of the same session hash before the identify call go too)
// verifies: REQ-PRIVACY-0RVD.S3 (other ids, sessions and sites are unchanged)
// verifies: REQ-PRIVACY-0RVD.S4 (an event hashed with an earlier key is removed too)
// verifies: REQ-PRIVACY-0RVD.S5 (the mutation has finished and no matching rows are left)
#[tokio::test]
async fn the_person_goes_from_every_cluster_and_nothing_else() {
    let Some(rig) = rig().await else { return };
    for (_, env) in &rig.envs {
        assert_eq!(rig.counts(env).await, (7, 1));
    }
    let entry = run(&rig.settings(), &rig.request(false)).await.unwrap();
    assert!(succeeded(&entry), "{}", render(&entry));
    assert_eq!(entry.clusters.len(), 3);
    for c in &entry.clusters {
        assert_eq!(c.status, "done", "{c:?}");
        assert_eq!(
            (c.rows_before, c.rows_after, c.sessions),
            (4, 0, 2),
            "{c:?}"
        );
    }
    for (name, env) in &rig.envs {
        // Seven events of the site became three: the neighbour's two and the stranger's one.
        assert_eq!(rig.counts(env).await, (3, 1), "{name}");
        let mutations = env
            .count("SELECT count() FROM system.mutations WHERE database = '{db}' AND NOT is_done");
        assert_eq!(mutations.await, 0, "{name}");
        assert_eq!(
            env.count(&format!(
                "SELECT count() FROM {{db}}.events WHERE uid_hash = '{}'",
                rig.neighbour
            ))
            .await,
            1
        );
    }
    // A second run finds nothing and still succeeds: that is the retry.
    let again = run(&rig.settings(), &rig.request(false)).await.unwrap();
    assert!(succeeded(&again));
    assert!(again.clusters.iter().all(|c| c.status == "nothing"));
}

// verifies: REQ-PRIVACY-0RVD.S8 (a dry run reports the counts and deletes nothing)
#[tokio::test]
async fn a_dry_run_counts_and_deletes_nothing() {
    let Some(rig) = rig().await else { return };
    let entry = run(&rig.settings(), &rig.request(true)).await.unwrap();
    assert!(entry.dry_run);
    for c in &entry.clusters {
        assert_eq!(
            (c.status.as_str(), c.rows_before, c.rows_after),
            ("dry-run", 4, 4)
        );
    }
    for (_, env) in &rig.envs {
        assert_eq!(rig.counts(env).await, (7, 1));
    }
}

// verifies: REQ-PRIVACY-0RVD.S6 (one cluster down: the others are deleted, the error names it, a rerun finishes)
#[tokio::test]
async fn a_cluster_that_is_down_does_not_stop_the_others() {
    let Some(rig) = rig().await else { return };
    let mut settings = rig.settings();
    settings.clusters[2].url = "http://127.0.0.1:1".into();
    let entry = run(&settings, &rig.request(false)).await.unwrap();
    assert!(!succeeded(&entry));
    let status: Vec<_> = entry.clusters.iter().map(|c| c.status.as_str()).collect();
    assert_eq!(status, ["done", "done", "failed"]);
    let text = render(&entry);
    assert!(text.contains("dashboard: failed"), "{text}");
    assert_eq!(rig.counts(&rig.envs[0].1).await, (3, 1));
    assert_eq!(rig.counts(&rig.envs[2].1).await, (7, 1));
    // The cluster is back: the same request finishes the job.
    let entry = run(&rig.settings(), &rig.request(false)).await.unwrap();
    assert!(succeeded(&entry));
    let status: Vec<_> = entry.clusters.iter().map(|c| c.status.as_str()).collect();
    assert_eq!(status, ["nothing", "nothing", "done"]);
    assert_eq!(rig.counts(&rig.envs[2].1).await, (3, 1));
}

// verifies: REQ-PRIVACY-0RVD.S7 (one audit line per request; neither it nor the output holds the id or the full hash)
#[tokio::test]
async fn the_record_and_the_output_hold_no_id() {
    let Some(rig) = rig().await else { return };
    let entry = run(&rig.settings(), &rig.request(false)).await.unwrap();
    run(&rig.settings(), &rig.request(true)).await.unwrap();
    let file = std::fs::read_to_string(&rig.audit).unwrap();
    let lines: Vec<&str> = file.lines().collect();
    assert_eq!(lines.len(), 2, "{file}");
    let first: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(first["actor"], "tester");
    assert_eq!(first["site"], "acme");
    assert_eq!(first["keys_tried"], 2);
    assert_eq!(first["clusters"].as_array().unwrap().len(), 3);
    assert_eq!(first["clusters"][0]["status"], "done");
    assert_eq!(first["hash_prefix"], rig.hashes[0][..8]);
    for text in [file.clone(), render(&entry)] {
        assert!(!text.contains(ID), "{text}");
        assert!(!text.contains("anna"), "{text}");
        for h in &rig.hashes {
            assert!(!text.contains(h.as_str()), "{text}");
        }
    }
    // The file is only appended to.
    run(&rig.settings(), &rig.request(true)).await.unwrap();
    let after = std::fs::read_to_string(&rig.audit).unwrap();
    assert!(after.starts_with(&file) && after.lines().count() == 3);
}

#[tokio::test]
async fn nothing_is_deleted_when_the_audit_file_cannot_be_written() {
    let Some(rig) = rig().await else { return };
    let mut settings = rig.settings();
    settings.audit_file = "/nonexistent-directory/audit.jsonl".into();
    assert!(run(&settings, &rig.request(false)).await.is_err());
    assert_eq!(rig.counts(&rig.envs[0].1).await, (7, 1));
}

// verifies: REQ-PRIVACY-0RVD.S9 (the id is read from standard input; no option takes it)
#[tokio::test]
async fn the_command_reads_the_id_from_standard_input_only() {
    let Some(rig) = rig().await else { return };
    let exe = env!("CARGO_BIN_EXE_kurzhaar-erase");
    let command = |args: &[&str]| {
        let mut c = std::process::Command::new(exe);
        c.args(args)
            .env("KURZHAAR_ERASE_AUDIT_FILE", &rig.audit)
            .env(
                "KURZHAAR_ERASE_IDENTITY_KEYS",
                format!("{KEY_NEW},{KEY_OLD}"),
            );
        for (name, env) in &rig.envs {
            let up = name.to_uppercase();
            c.env(format!("KURZHAAR_ERASE_{up}_URL"), &env.url)
                .env(format!("KURZHAAR_ERASE_{up}_DATABASE"), &env.database);
        }
        c.stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        c
    };
    let run_with = |mut c: std::process::Command, input: &str| {
        use std::io::Write;
        let mut child = c.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    // An option that carries the id does not exist.
    let out = run_with(command(&["--site", "acme", "--actor", "t", "--id", ID]), "");
    assert_eq!(out.status.code(), Some(2));
    let text =
        String::from_utf8_lossy(&out.stderr).to_string() + &String::from_utf8_lossy(&out.stdout);
    assert!(!text.contains("anna"), "{text}");
    assert_eq!(rig.counts(&rig.envs[0].1).await, (7, 1));
    // Through standard input, with a line break at the end, a dry run finds the person.
    let out = run_with(
        command(&["--site", "acme", "--actor", "t", "--dry-run"]),
        &format!("{ID}\n"),
    );
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        text.contains("raw: dry-run; 4 events in 2 sessions"),
        "{text}"
    );
    assert!(!text.contains("anna"), "{text}");
    // The real run deletes.
    let out = run_with(
        command(&["--site", "acme", "--actor", "t"]),
        &format!("{ID}\n"),
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(rig.counts(&rig.envs[1].1).await, (3, 1));
}
