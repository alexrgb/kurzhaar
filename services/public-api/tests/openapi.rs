//! The committed OpenAPI document matches the code.

use serde_json::Value;

fn committed() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/openapi/public-api.json");
    std::fs::read_to_string(path).unwrap_or_default()
}

// verifies: REQ-API-A46S.S1 (a stale document fails the build)
#[test]
fn the_committed_document_is_current() {
    assert!(
        committed() == kurzhaar_public_api::openapi::json(),
        "contracts/openapi/public-api.json is stale; run: \
         cargo run -p kurzhaar-public-api -- openapi > contracts/openapi/public-api.json"
    );
}

// verifies: REQ-API-A46S.S2 (every error answer of every endpoint has the one error shape)
#[test]
fn every_error_has_the_same_shape() {
    let document: Value = serde_json::from_str(&kurzhaar_public_api::openapi::json()).unwrap();
    let paths = document["paths"].as_object().unwrap();
    assert_eq!(paths.len(), 9);
    for (path, operations) in paths {
        let responses = operations["get"]["responses"].as_object().unwrap();
        for (status, response) in responses {
            if status != "200" {
                assert_eq!(
                    response["content"]["application/json"]["schema"]["$ref"],
                    "#/components/schemas/Error",
                    "{path} {status}"
                );
            }
        }
    }
    let error = &document["components"]["schemas"]["Error"]["required"];
    assert_eq!(error, &serde_json::json!(["code", "message"]));
}
