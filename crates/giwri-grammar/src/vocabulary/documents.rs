//! The authored documents themselves, and the one constant they share.

/// The file whose presence marks an initialized project root, and whose
/// content is the tracked project configuration.
///
/// This is the manifest's name as a *document* fact: project resolution finds
/// a root by it, `giwri init` writes it, and refusal messages name it. That it
/// is also never excludable from a Capture is a consequence of that fact, so
/// the reserved-name grammar re-exports this constant rather than restating it.
pub const PROJECT_MANIFEST: &str = "giwri.toml";

/// The authored surface-version key. `giwri.toml` and the Ritual root
/// documents are one authored surface across several files, so they declare
/// one constant under one key.
pub const SCHEMA_KEY: &str = "giwri_schema";

/// The only authored [`SCHEMA_KEY`] value this build executes, as a literal
/// token, so test fixtures can splice it into `concat!` and format strings.
///
/// This is the one place the version is written. [`SCHEMA_VERSION`] is this
/// macro's value, and [`schema_line!`](crate::schema_line) is the line an
/// author writes. `scripts/schema-literals.py check`, run by
/// `scripts/rules-check.sh`, refuses a Rust fixture that spells the version
/// again instead of using them.
#[macro_export]
macro_rules! schema_version {
    () => {
        "0.6.0"
    };
}

/// The authored version line, `giwri_schema = "<version>"` and a newline, as
/// a literal token for test fixtures.
#[macro_export]
macro_rules! schema_line {
    () => {
        concat!("giwri_schema = \"", $crate::schema_version!(), "\"\n")
    };
}

/// The only authored [`SCHEMA_KEY`] value this build executes.
///
/// The authored surface is versioned semantically. `1.0.0` is reserved for
/// the complete public release. Before it, only a breaking surface change
/// moves the version, and it moves the minor; an optional additive field
/// leaves the version alone, and a document that does not use the field
/// keeps its identity. From `1.0.0` a breaking change moves the major and a
/// backward-compatible addition the patch.
pub const SCHEMA_VERSION: &str = schema_version!();
