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

/// The only authored [`SCHEMA_KEY`] value this build executes.
///
/// The authored surface is versioned semantically: a release increments the
/// major, a breaking change to the surface the minor while the major is 0,
/// and a backward-compatible addition the patch. `1.0.0` is reserved for the
/// complete public release.
pub const SCHEMA_VERSION: &str = "0.5.1";

/// The authored [`SCHEMA_KEY`] value of the consumer-declared Ritual surface.
///
/// This build validates a Ritual root document written against it and refuses
/// to execute one. It is not a version of `giwri.toml`.
pub const CONSUMER_SCHEMA_VERSION: &str = "0.6.0";
