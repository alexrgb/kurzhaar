use kurzhaar_consumer::envelope::parse;

// verifies: REQ-INGEST-XS9C.S1 (a payload that is not JSON is rejected with the reason)
#[test]
fn not_json_is_rejected() {
    let reject = parse(b"\xff\xfenot json").unwrap_err();
    assert!(reject.0.starts_with("not json"), "{}", reject.0);
}

// verifies: REQ-INGEST-XS9C.S2 (an unknown major version is rejected, even without other fields)
#[test]
fn unknown_major_version_is_rejected() {
    let reject = parse(br#"{"v":2,"something":"new"}"#).unwrap_err();
    assert_eq!(reject.0, "unknown envelope version 2");
    assert!(parse(br#"{"token":"t"}"#).is_err());
}

// verifies: REQ-INGEST-XS9C.S3 (extra fields of a newer minor version are ignored)
#[test]
fn extra_fields_are_ignored() {
    let json = r#"{"v":1,"token":"t","site":"s","received_at":5,"session":"x","future":{"a":1},
        "browser":"Firefox","browser_major":130,"bot":false,
        "events":[{"ts":4,"type":1,"props":{"k":"v"},"tags":["a"],"newer":true}]}"#;
    let env = parse(json.as_bytes()).unwrap();
    assert_eq!(env.token, "t");
    assert_eq!(env.browser.as_deref(), Some("Firefox"));
    assert_eq!(env.events.len(), 1);
    assert_eq!(env.events[0].tags, ["a"]);
}

#[test]
fn a_known_version_with_missing_fields_is_rejected() {
    let reject = parse(br#"{"v":1,"token":"t"}"#).unwrap_err();
    assert!(reject.0.starts_with("invalid envelope"), "{}", reject.0);
}
