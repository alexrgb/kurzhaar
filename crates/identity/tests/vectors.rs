// The shared vectors in contracts/identity fix the hash for every implementation (ADR-S32J).
use kurzhaar_identity::IdentityKey;

const VECTORS: &str = include_str!("../../../contracts/identity/vectors.json");

// verifies: REQ-PRIVACY-4P6B.S3 (each site has its own key; values equal the shared vectors)
#[test]
fn the_hash_equals_every_shared_vector() {
    let v: serde_json::Value = serde_json::from_str(VECTORS).unwrap();
    let key = IdentityKey::from_hex(v["master_key_hex"].as_str().unwrap()).unwrap();
    for case in v["vectors"].as_array().unwrap() {
        let got = key.hash(case["site"].as_str().unwrap(), case["id"].as_str().unwrap());
        assert_eq!(got.as_deref(), case["uid_hash"].as_str(), "{case}");
    }
}

#[test]
fn an_empty_id_has_no_hash_and_a_bad_key_is_refused() {
    let key = IdentityKey::from_hex(&"ab".repeat(32)).unwrap();
    assert_eq!(key.hash("s", ""), None);
    for bad in [
        "",
        "zz",
        &"ab".repeat(31),
        &"ab".repeat(33),
        &"zz".repeat(32),
    ] {
        assert!(IdentityKey::from_hex(bad).is_err(), "{bad}");
    }
    assert_eq!(format!("{key:?}"), "<hidden>");
}
