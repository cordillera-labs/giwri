//! Shared CLI engine fixtures used by test modules, not an execution adapter.
use super::*;

/// The project root, opened and held, for the tests that call the anchored
/// entry points directly.
///
/// Production opens this once at project resolution and threads it; a test
/// that starts from a fixture directory has to do the same thing, and does
/// it here rather than fifteen times.
pub(super) fn held(root: &Path) -> ProjectAnchor {
    ProjectAnchor::open(root).expect("a fixture project root opens")
}
