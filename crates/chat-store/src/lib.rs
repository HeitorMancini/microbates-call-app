//! Postgres-backed chat schema and application-level encryption for Sheeshcord.
//!
//! This crate owns the schema migration (`migrations/0001_init.sql`) and the `keyring`
//! and `crypto` layers, and will grow the `repo` layer described in the chat schema +
//! encryption plan.

/// Embedded migrator for this crate's `migrations/` directory. Callers run this against a
/// Postgres pool (production or a per-test schema) to bring the database up to date.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub mod auth;
pub mod crypto;
pub mod email_verification;
pub mod keyring;
pub mod repo;
pub mod rotate;
pub mod sessions;
