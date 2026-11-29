//! The consumer: reads the ingestion queue through one consumer group and inserts into one
//! sink (ADR-HB8W).

pub mod clickhouse_store;
pub mod config;
pub mod envelope;
pub mod http;
pub mod metrics;
pub mod runner;
pub mod store;
pub mod visits;
