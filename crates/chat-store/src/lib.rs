//! Postgres-backed chat schema and application-level encryption for Sheeshcord.
//!
//! This crate owns the schema migration (`migrations/0001_init.sql`) and will grow the
//! `keyring`, `crypto`, and `repo` layers described in the chat schema + encryption plan.

/// Embedded migrator for this crate's `migrations/` directory. Callers run this against a
/// Postgres pool (production or a per-test schema) to bring the database up to date.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub mod keyring;
