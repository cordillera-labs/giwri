//! The `giwri.toml` grammar, grouped by the table each key belongs to.

/// The document's own top level.
pub mod document {
    use crate::vocabulary::documents::SCHEMA_KEY;

    /// Every key `giwri.toml` admits at its top level.
    pub const KEYS: &[&str] = &[
        SCHEMA_KEY,
        super::project::TABLE,
        super::capture::TABLE,
        super::ritual_binding::TABLE,
    ];
}

/// The `[project]` table: the durable identity a project carries, and the
/// human label beside it.
pub mod project {
    /// `[project]`.
    pub const TABLE: &str = "project";
    /// `[project].id` — the project's durable identity, minted by `giwri init`
    /// and preserved by every copy of the directory.
    pub const ID: &str = "id";
    /// `[project].name` — a description, not a GIWRI identity.
    pub const NAME: &str = "name";

    /// Every key `[project]` admits.
    pub const KEYS: &[&str] = &[ID, NAME];
}

/// The `[capture]` table: the project Capture grant, and what refines it.
pub mod capture {
    /// `[capture]`.
    pub const TABLE: &str = "capture";
    /// `[capture].include` — the grant; required, and `[]` captures nothing.
    pub const INCLUDE: &str = "include";
    /// `[capture].exclude` — refines whatever `include` selects.
    pub const EXCLUDE: &str = "exclude";
    /// `[capture].unmapped` — what to do about a node the grant maps to
    /// nothing at all.
    pub const UNMAPPED: &str = "unmapped";

    /// Every key `[capture]` admits.
    pub const KEYS: &[&str] = &[INCLUDE, EXCLUDE, UNMAPPED];
}

/// The `[ritual.<alias>]` tables: one project-facing tracked-document alias
/// each. The alias level itself is open — an alias is an authored name, not a
/// key of this grammar.
pub mod ritual_binding {
    /// `[ritual]`, whose sub-tables are the aliases.
    pub const TABLE: &str = "ritual";
    /// `[ritual.<alias>].path` — the tracked document, project-root-relative.
    pub const PATH: &str = "path";
    /// `[ritual.<alias>].grimoire` — the authoritative history consumed.
    pub const GRIMOIRE: &str = "grimoire";
    /// `[ritual.<alias>].default_bloodline` — the continuation maintained.
    pub const DEFAULT_BLOODLINE: &str = "default_bloodline";
    /// `[ritual.<alias>].fill` — which bound alias fills each Alcove of the
    /// bound parent.
    pub const FILL: &str = "fill";

    /// Every key one `[ritual.<alias>]` binding admits.
    pub const KEYS: &[&str] = &[PATH, GRIMOIRE, DEFAULT_BLOODLINE, FILL];
}
