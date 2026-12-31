//! The canonical record member names the record encoders
//! ([`crate::document_normalization`] and [`crate::consumer_normalization`]) write
//! that coincide, today, with an authored key of `giwri_grammar::vocabulary`.
//!
//! They are deliberately **not** imported from there. A record's layout is
//! versioned by [`CANONICAL_RECORD_SCHEMA`](giwri_domain::CANONICAL_RECORD_SCHEMA)
//! and its identity composed from `DomainSchemas`, never from the authored
//! constant, so an authored-key rename — a `giwri_schema` change — must never
//! silently alter recorded bytes
//! (`docs/persistence-schema-freeze-requirements.md`). The test below pins
//! each pair as equal today; a future inequality is deliberate, reviewed
//! divergence rather than a bug.
//!
//! Every encoder reads these names from here so that the record vocabulary has
//! one home: independence from the authored grammar is the invariant, and it
//! is not served by the encoders also being independent of each other.

pub(crate) const RUNTIME: &str = "runtime";
pub(crate) const SUMMON: &str = "summon";
pub(crate) const INCLUDE: &str = "include";
pub(crate) const COMMAND: &str = "command";
pub(crate) const TIMEOUT: &str = "timeout";
pub(crate) const SCRATCH: &str = "scratch";
pub(crate) const SHARED_MEMORY: &str = "shared_memory";
pub(crate) const IDENTITY: &str = "identity";

#[cfg(test)]
mod tests {
    /// Record member names and authored keys are versioned separately: the
    /// record layout moves with `CANONICAL_RECORD_SCHEMA`, the authored keys
    /// with `giwri_schema`. They coincide today by design, and this pins that
    /// coincidence so a future divergence is a deliberate, reviewed act rather
    /// than a silent one. A failure here is not automatically a bug — it is a
    /// decision to record.
    #[test]
    fn every_record_member_name_equals_its_authored_key_today() {
        use giwri_grammar::vocabulary::ritual_document::{capture_summon, ritual, summon};

        assert_eq!(super::RUNTIME, ritual::RUNTIME);
        assert_eq!(super::RUNTIME, summon::RUNTIME);
        assert_eq!(super::SUMMON, ritual::SUMMON);
        assert_eq!(super::INCLUDE, capture_summon::INCLUDE);
        assert_eq!(super::COMMAND, summon::COMMAND);
        assert_eq!(super::TIMEOUT, summon::TIMEOUT);
        assert_eq!(super::SCRATCH, summon::SCRATCH);
        assert_eq!(super::SHARED_MEMORY, summon::SHARED_MEMORY);
        assert_eq!(super::IDENTITY, summon::IDENTITY);
    }
}
