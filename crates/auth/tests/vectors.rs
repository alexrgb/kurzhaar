// The shared vectors in contracts/api-keys fix the key format for every implementation.
use kurzhaar_auth::{hash, hashes_equal, is_well_formed, prefix};

const VECTORS: &str = include_str!("../../../contracts/api-keys/vectors.json");

// verifies: REQ-ADMIN-NP2N.S1 (prefix and hash equal every shared vector)
#[test]
fn prefix_and_hash_equal_every_shared_vector() {
    let v: serde_json::Value = serde_json::from_str(VECTORS).unwrap();
    for case in v["vectors"].as_array().unwrap() {
        let key = case["key"].as_str().unwrap();
        assert!(is_well_formed(key), "{case}");
        assert_eq!(prefix(key), case["prefix"].as_str(), "{case}");
        assert_eq!(hash(key).as_deref(), case["hash"].as_str(), "{case}");
    }
}

#[test]
fn malformed_keys_have_no_prefix_or_hash() {
    let v: serde_json::Value = serde_json::from_str(VECTORS).unwrap();
    for case in v["malformed"].as_array().unwrap() {
        let key = case["key"].as_str().unwrap();
        assert!(!is_well_formed(key), "{case}");
        assert_eq!(prefix(key), None, "{case}");
        assert_eq!(hash(key), None, "{case}");
    }
}

#[test]
fn hashes_compare_by_value() {
    let a = "ab".repeat(32);
    assert!(hashes_equal(&a, &a.clone()));
    assert!(!hashes_equal(&a, &"ac".repeat(32)));
    assert!(!hashes_equal(&a, &a[..62]));
}
