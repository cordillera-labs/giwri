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
//! The project-*reserved* paths are defined here, beside those re-exports:
//! the manifest and the tracked Ritual documents a project binds are a fact
//! about a parsed [`ProjectConfig`] rather than about every root, and
//! [`ReservedPaths`] is that fact as a value.
//!
//! # Engine-reserved wins
//!
//! The two families never both govern one node. A tracked document whose
//! first segment is `.giwri` or `.git` could never be captured — the walk
//! refuses those names on the engine's own authority — so such a binding is
//! not a project-reserved path at all. [`ProjectConfig::parse`] refuses the
//! manifest that declares one, which is why [`ReservedPaths::from`] is
//! infallible: a parsed configuration never reaches the skip, and a
//! hand-built one is skipped rather than promoted into a set the walk could
//! not honour. The rule is stated here and read from here; no caller repeats
//! it.

pub use giwri_domain::{ENGINE_RESERVED_CAPTURE_SEGMENTS, ENGINE_STATE_DIRECTORY, GIT_DIRECTORY};

use crate::project::ProjectConfig;
use crate::scope::{CapturePattern, CapturePatternError};
use crate::vocabulary::documents::PROJECT_MANIFEST;
use giwri_domain::LogicalPath;

/// The Capture scope a tracked document's `path` names.
///
/// This is the one conversion from a binding path to a boundary scope, and it
/// is the one place the engine-reserved refusal is met: an engine-reserved
/// first segment is the only thing [`CapturePattern::new`] refuses that
/// [`LogicalPath::new`] admits.
///
/// # Errors
///
/// Returns the [`CapturePatternError`] the scope vocabulary raises, which for
/// a well-formed [`LogicalPath`] is always an engine-reserved first segment.
pub(crate) fn tracked_scope(path: &LogicalPath) -> Result<CapturePattern, CapturePatternError> {
    CapturePattern::new(path.as_str())
}

/// The project-relative paths a project reserves for itself: its manifest, and
/// every tracked Ritual document it binds.
///
/// These always participate in a Capture, and an authored `exclude` may not
/// reach one — `docs/boundary-summon-semantics.md` §0 states why: a Capture
/// that omitted the manifest or a bound document could not be read back
/// against the grant that produced it, so the grant would not be recoverable
/// from the observation it produced.
///
/// The set is a property of the **grant**. One is derived per grant-side
/// boundary construction, handed to the boundary and to the record together,
/// so the `reserved` array an observation carries is the set its walk used by
/// construction rather than a second derivation that could disagree.
///
/// A directory-valued binding reserves its whole subtree: the value is a
/// [`CapturePattern`], which is a node scope, so everything beneath it is
/// reserved exactly as everything beneath an `include` entry is granted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservedPaths {
    paths: Vec<CapturePattern>,
}

impl ReservedPaths {
    /// The empty set, for a selection side.
    ///
    /// A Capture Summon reserves nothing of its own: it captures a reserved
    /// path only when its selection names one, and the grant it refines is
    /// what carries the project's reservations. The value is returned rather
    /// than borrowed from a static so the caller owns it for as long as the
    /// boundary it builds.
    #[must_use]
    pub const fn empty() -> Self {
        Self { paths: Vec::new() }
    }

    /// The set `paths` names, sorted and deduplicated.
    ///
    /// This is how a reader rebuilds the set a recorded observation carries:
    /// the record holds the resolved scopes as authored strings, and a replay
    /// re-derives its boundary from the record alone rather than from a
    /// `giwri.toml` that may since have been edited.
    #[must_use]
    pub fn of(paths: impl IntoIterator<Item = CapturePattern>) -> Self {
        let mut paths: Vec<_> = paths.into_iter().collect();
        paths.sort_by_key(CapturePattern::to_authored);
        paths.dedup();
        Self { paths }
    }

    /// The reserved scopes, sorted by their authored spelling.
    #[must_use]
    pub fn paths(&self) -> &[CapturePattern] {
        &self.paths
    }

    /// The reserved scopes as the strings a record carries.
    #[must_use]
    pub fn to_authored(&self) -> Vec<String> {
        self.paths.iter().map(CapturePattern::to_authored).collect()
    }

    /// The set a project with these tracked-document bindings reserves.
    pub(crate) fn resolve<'a>(bindings: impl IntoIterator<Item = &'a LogicalPath>) -> Self {
        let manifest =
            CapturePattern::new(PROJECT_MANIFEST).expect("the project manifest is a portable node");
        Self::of(
            std::iter::once(manifest).chain(
                bindings
                    .into_iter()
                    .filter_map(|path| tracked_scope(path).ok()),
            ),
        )
    }
}

impl From<&ProjectConfig> for ReservedPaths {
    fn from(config: &ProjectConfig) -> Self {
        Self::resolve(config.rituals.values().map(|binding| &binding.path))
    }
}

#[cfg(test)]
mod tests {
    use super::{ENGINE_RESERVED_CAPTURE_SEGMENTS, ReservedPaths};
    use crate::project::{ProjectConfig, RitualBinding};
    use crate::scope::CapturePattern;
    use crate::vocabulary::documents::PROJECT_MANIFEST;
    use giwri_domain::{LogicalPath, RecordId, RecordKind};
    use std::collections::BTreeMap;

    fn pattern(value: &str) -> CapturePattern {
        CapturePattern::new(value).expect("the fixture pattern is a portable scope")
    }

    fn binding(path: &str) -> RitualBinding {
        RitualBinding {
            path: LogicalPath::new(path).expect("the fixture path is portable"),
            grimoire: RecordId::generate(RecordKind::Grimoire),
            default_bloodline: None,
        }
    }

    fn config(bindings: &[(&str, &str)]) -> ProjectConfig {
        let mut config = ProjectConfig::parse(
            "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"src/\"]\n",
        )
        .expect("the fixture manifest parses");
        config.rituals = bindings
            .iter()
            .map(|(alias, path)| ((*alias).to_owned(), binding(path)))
            .collect::<BTreeMap<_, _>>();
        config
    }

    /// The reserved set is the manifest plus every tracked document the
    /// project binds, and nothing else: it is what a Capture must always
    /// carry so the boundary that produced it can be read back.
    #[test]
    fn the_reserved_set_is_the_manifest_and_every_bound_document() {
        let reserved = ReservedPaths::from(&config(&[("ci", "rituals/ci.toml"), ("b", "r.toml")]));
        assert_eq!(
            reserved.paths(),
            [
                pattern(PROJECT_MANIFEST),
                pattern("r.toml"),
                pattern("rituals/ci.toml")
            ]
        );
    }

    /// Engine-reserved wins over project-reserved. A parsed configuration can
    /// never carry such a binding — the parser refuses it — but the fields are
    /// public, so a hand-built one reaches this arm and the binding is skipped
    /// rather than promoted into a set the walk could never honour.
    #[test]
    fn a_binding_beneath_an_engine_reserved_directory_is_skipped() {
        for segment in ENGINE_RESERVED_CAPTURE_SEGMENTS {
            let reserved =
                ReservedPaths::from(&config(&[("x", &format!("{segment}/ritual.toml"))]));
            assert_eq!(reserved.paths(), [pattern(PROJECT_MANIFEST)]);
        }
    }

    /// A selection side reserves nothing of its own: the grant's set is the
    /// one the walk and the record use, and the caller owns the empty value.
    #[test]
    fn an_empty_reserved_set_is_a_caller_owned_value() {
        let empty = ReservedPaths::empty();
        assert!(empty.paths().is_empty());
    }
}
