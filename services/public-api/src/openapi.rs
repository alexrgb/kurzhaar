// spec: REQ-API-A46S
//! The OpenAPI document, generated from the handlers. `public-api openapi` prints it; the copy in
//! `contracts/openapi/public-api.json` must be the same (ADR-KHRB).

use utoipa::openapi::security::{Http, HttpAuthScheme, SecurityScheme};
use utoipa::{Modify, OpenApi};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Kurzhaar public API",
        version = "1",
        description = "Read-only statistics of your sites. Send an API key as `Authorization: Bearer <key>`. Keys are for servers and scripts: never put one into browser code. Dates are UTC.",
        license(name = "MIT")
    ),
    paths(
        crate::key_status,
        crate::sites,
        crate::stats::summary,
        crate::stats::timeseries,
        crate::stats::pages,
        crate::stats::entry_pages,
        crate::stats::exit_pages,
        crate::stats::referrers,
        crate::stats::countries,
    ),
    security(("apiKey" = [])),
    modifiers(&ApiKey)
)]
struct Document;

struct ApiKey;

impl Modify for ApiKey {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        openapi
            .components
            .get_or_insert_with(Default::default)
            .add_security_scheme(
                "apiKey",
                SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
            );
    }
}

/// The document as it is committed.
pub fn json() -> String {
    let mut text = Document::openapi()
        .to_pretty_json()
        .expect("the document serializes");
    text.push('\n');
    text
}
