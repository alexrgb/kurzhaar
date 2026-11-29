// spec: REQ-INGEST-J5R5, REQ-INGEST-2FH3
//! Where events go. The ClickHouse store comes with the schema change (ADR-HB8W, order of work).

use crate::envelope::Envelope;
use kurzhaar_queue::BoxFuture;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// The sink cannot be reached or is overloaded: keep the message pending and retry.
    Unavailable(String),
    /// The sink rejected the data itself: retrying the same bytes will not help.
    BadData(String),
}

pub trait Store: Send + Sync {
    /// Inserts all events of one envelope in one insert under the envelope's token
    /// (REQ-INGEST-C5GW). Returns when the data is stored.
    fn insert<'a>(&'a self, envelope: &'a Envelope) -> BoxFuture<'a, Result<(), StoreError>>;

    /// Whether the sink answers; feeds `/readyz`.
    fn ping(&self) -> BoxFuture<'_, bool>;
}

/// Accepts everything and keeps nothing. For development and tests only.
pub struct DiscardStore;

impl Store for DiscardStore {
    fn insert<'a>(&'a self, _: &'a Envelope) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async { Ok(()) })
    }

    fn ping(&self) -> BoxFuture<'_, bool> {
        Box::pin(async { true })
    }
}
