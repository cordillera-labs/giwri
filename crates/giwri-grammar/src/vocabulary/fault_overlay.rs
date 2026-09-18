//! The `[fault_overlay]` grammar. The table's own name is a Ritual root
//! document top-level table and lives in
//! [`crate::vocabulary::ritual_document::document`].

/// The `[fault_overlay]` table body.
pub mod overlay {
    /// `[fault_overlay].root_seed` — seed material for the derivation.
    pub const ROOT_SEED: &str = "root_seed";
    /// `[fault_overlay].derivation` — the named derivation the seed feeds.
    pub const DERIVATION: &str = "derivation";
    /// `[fault_overlay].rule` — the array of rules.
    pub const RULE: &str = "rule";

    /// Every key `[fault_overlay]` admits.
    pub const KEYS: &[&str] = &[ROOT_SEED, DERIVATION, RULE];
}

/// One `[[fault_overlay.rule]]` entry.
pub mod rule {
    /// The declared Summon whose Wakings the rule targets.
    pub const TARGET: &str = "target";
    /// The fault family. The vocabulary is open and not validated.
    pub const FAMILY: &str = "family";
    /// The rule's firing probability.
    pub const PROBABILITY: &str = "probability";

    /// Every key one fault rule admits.
    pub const KEYS: &[&str] = &[TARGET, FAMILY, PROBABILITY];
}
