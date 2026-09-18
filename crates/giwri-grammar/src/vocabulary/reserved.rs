//! The project-root names the engine reserves, as authored-surface vocabulary.
//!
//! The reserved grammar has one home, and it is not here: [`giwri_domain`]
//! states these names on the engine's own authority, because they are true of
//! every project root whether or not a `giwri.toml` was ever written. This
//! module re-exports them so that a reader of the authored surface finds them
//! in the authored-grammar family beside [`documents`](super::documents), and
//! so that every production spelling in the workspace is an import rather than
//! a literal.
//!
//! Nothing is defined here. When the project-*reserved* paths — the manifest
//! and the tracked Ritual documents a project binds, which are a fact about a
//! parsed `ProjectConfig` rather than about every root — acquire a
//! `ReservedPaths` value, that value is defined here, beside these re-exports.

pub use giwri_domain::{ENGINE_RESERVED_CAPTURE_SEGMENTS, ENGINE_STATE_DIRECTORY, GIT_DIRECTORY};
