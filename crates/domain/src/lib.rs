//! Core domain types for Althing.
//!
//! This crate performs no I/O and depends on no web or database framework, so
//! business rules can be unit-tested in isolation and every other crate can
//! depend on it.

pub mod ids;
pub mod message;
pub mod post;
pub mod safety;
pub mod story;
pub mod time;
pub mod user;
pub mod validation;
