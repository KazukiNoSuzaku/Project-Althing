//! SQLite storage for Althing.
//!
//! Reads go through a pool of read-only connections. Writes go through the
//! [`Writer`] actor, which owns the single write connection (SQLite allows only
//! one writer at a time) and runs submitted transactions one after another.

pub mod bulk;
mod db;
pub mod discovery;
pub mod engagement;
mod error;
pub mod foryou;
pub mod graph;
pub mod links;
pub mod media;
pub mod messages;
pub mod notifications;
pub mod outbox;
pub mod posts;
pub mod safety;
pub mod sessions;
pub mod stories;
pub mod users;
mod writer;

pub use db::{Db, DbConfig};
pub use error::StorageError;
pub use sqlx::{SqliteConnection, SqlitePool};
pub use writer::{BoxFuture, Writer, WriterTask};
