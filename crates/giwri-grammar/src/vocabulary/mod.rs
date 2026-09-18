//! The authored grammar: every name an author may write, defined once.
//!
//! This module is the single home of the authored surface's vocabulary — the
//! project manifest's file name, the schema key, and every table and key name
//! of `giwri.toml` and of a Ritual root document. Parsers read through these
//! constants rather than spelling literals at the read site, the `giwri init`
//! template is proven against the parser that consumes them, and the stanza
//! emitters and refusal messages that name authored constructs render them
//! from here too. A re-spelling is then a compile error rather than a drift
//! nobody notices until an author's file is refused.
//!
//! `scripts/rules-check.sh` keeps the re-spellings out: in the production
//! region of Rust under `crates/giwri-grammar/src/`, outside this module, a
//! `TableReader::optional`/`required` call whose argument is a string literal
//! is a rule violation, and the manifest's own file name may only be spelled
//! here.
//!
//! # Record member names are not authored keys
//!
//! The canonical record encoders (`giwri_ritual::document_normalization` and
//! `giwri_ritual::elaborated_graph`, named here as text because a crate beneath
//! them cannot link upward) spell member names that coincide with authored keys
//! today. They deliberately do **not** import from this module. A record's
//! layout is versioned by [`giwri_domain::CANONICAL_RECORD_SCHEMA`] and its
//! identity is composed from [`DomainSchemas`](crate::DomainSchemas), never from
//! the authored constant, and an authored-key rename — a `giwri_schema` change
//! — must never silently alter recorded bytes (see
//! `docs/persistence-schema-freeze-requirements.md`). Both encoders therefore
//! read their member names from `giwri_ritual::record_members` — one home for
//! the record vocabulary, independent of this one — where a test asserts they
//! equal their vocabulary counterparts *today*, so that a future divergence is
//! a deliberate, reviewed act rather than a silent one.

pub mod documents;
pub mod fault_overlay;
pub mod project_config;
pub mod reserved;
pub mod ritual_document;

pub use crate::name::{RESERVED_PRODUCER_NAME, RESERVED_PROJECT_SLOT};

#[cfg(test)]
mod tests;
