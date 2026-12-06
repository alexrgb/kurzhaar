// The envelope in docs/messages.md must have exactly the fields the collector writes.
use kurzhaar_collector::envelope::{build, Arrival};
use kurzhaar_core::detect::{Detection, DeviceClass};
use std::collections::BTreeSet;

const DOC: &str = include_str!("../../../docs/messages.md");

/// The field names of `interface <name> {` in the section that starts with `section`.
fn documented(section: &str, name: &str) -> BTreeSet<String> {
    let from = &DOC[DOC.find(section).expect("section")..];
    let body = &from[from
        .find(&format!("interface {name} {{"))
        .expect("interface")..];
    body[..body.find("\n}").expect("end")]
        .lines()
        .skip(1)
        .filter_map(|l| l.trim().split_once(':'))
        .map(|(field, _)| field.trim_end_matches('?').to_string())
        .collect()
}

fn keys(value: &serde_json::Value) -> BTreeSet<String> {
    value.as_object().unwrap().keys().cloned().collect()
}

#[test]
fn the_documented_envelope_and_event_match_the_collector() {
    let body = "v::1|k::abc|s::1x1|l::de|i::u1|tv::1|tz::60\n\
                ts::1000|y::1|n::a|u::/|t::T|r::x/|g::a|p.k::v|et::1|sc::2|lcp::3|inp::4|cls::0.5|fcp::5|ttfb::6";
    let batch = kurzhaar_protocol::decode(body).unwrap();
    let envelope = build(
        batch,
        "site",
        "token".into(),
        Arrival {
            received_at: 2000,
            age_ms: 0,
        },
        Detection {
            browser: "b".into(),
            browser_major: Some(1),
            os: "o".into(),
            os_major: Some(1),
            device: DeviceClass::Desktop,
            bot: false,
        },
        Some("DE".into()),
        "session".into(),
        Some("0".repeat(32)),
    );
    let json = serde_json::to_value(&envelope).unwrap();
    assert_eq!(keys(&json), documented("## 3. Queue envelope", "Envelope"));
    assert_eq!(
        keys(&json["events"][0]),
        documented("## 2. Wire format", "Event")
    );
}
