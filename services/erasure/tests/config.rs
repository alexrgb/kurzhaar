use kurzhaar_erasure::config::Settings;
use std::collections::HashMap;

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |k| map.get(k).cloned()
}

const KEY: &str = "ab";

#[test]
fn the_defaults_name_the_databases_of_the_schema() {
    let s = Settings::load(
        env(&[
            ("KURZHAAR_ERASE_AUDIT_FILE", "/tmp/a"),
            ("KURZHAAR_ERASE_IDENTITY_KEYS", &KEY.repeat(32)),
        ]),
        true,
    )
    .unwrap();
    let targets: serde_json::Value =
        serde_json::from_str(include_str!("../../../schema/targets.json")).unwrap();
    for c in &s.clusters {
        assert_eq!(c.database, targets[c.name]["database"].as_str().unwrap());
    }
    assert_eq!(s.clusters.len(), 3);
}

#[test]
fn each_cluster_has_its_own_address_and_account() {
    let s = Settings::load(
        env(&[
            ("KURZHAAR_ERASE_AUDIT_FILE", "/tmp/a"),
            ("CLICKHOUSE_URL", "http://shared:8123"),
            ("CLICKHOUSE_USER", "eraser"),
            ("KURZHAAR_ERASE_API_URL", "http://api-ch:8123"),
            ("KURZHAAR_ERASE_API_PASSWORD", "secret-pw"),
        ]),
        false,
    )
    .unwrap();
    let by = |n: &str| s.clusters.iter().find(|c| c.name == n).unwrap();
    assert_eq!(by("raw").url, "http://shared:8123");
    assert_eq!(by("api").url, "http://api-ch:8123");
    assert_eq!(by("api").user.as_deref(), Some("eraser"));
    assert!(!format!("{s:?}").contains("secret-pw"));
    assert!(!format!("{s:?}").contains("api-ch"));
}

#[test]
fn nothing_runs_without_an_audit_file_or_with_a_bad_key() {
    assert!(Settings::load(env(&[]), false)
        .unwrap_err()
        .contains("AUDIT_FILE"));
    let err = Settings::load(
        env(&[
            ("KURZHAAR_ERASE_AUDIT_FILE", "/tmp/a"),
            ("KURZHAAR_ERASE_IDENTITY_KEYS", "not-a-key-but-secret"),
        ]),
        true,
    )
    .unwrap_err();
    assert!(!err.contains("secret"), "{err}");
    assert!(
        Settings::load(env(&[("KURZHAAR_ERASE_AUDIT_FILE", "/tmp/a")]), true)
            .unwrap_err()
            .contains("IDENTITY_KEYS")
    );
    // A hash on the command line needs no key.
    assert!(Settings::load(env(&[("KURZHAAR_ERASE_AUDIT_FILE", "/tmp/a")]), false).is_ok());
}
