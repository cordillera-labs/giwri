//! What one publication attempt did to the destination.
//!
//! The transition is not the publish command's own view of itself. It is
//! written by the command that performs a crossing and read back by the
//! recorded-history surface that explains one afterwards, and those two are
//! independent: `giwri why boundary` answers about attempts this process never
//! made, in runs that finished long ago. Leaving the model inside the command
//! module made the historical diagnostics surface depend on the command surface
//! for a durable-history view type, so a future reorganization of publishing
//! would be moving a type the diagnostics API is built on. It lives here
//! instead, between the two, belonging to neither.

use serde::{Deserialize, Serialize};

/// Every destination path as text, in the order the outcome states them.
fn rendered(paths: &[std::path::PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect()
}

/// What one recorded attempt did to the destination, as every surface that
/// reports a publication states it.
///
/// One conversion and one vocabulary, because there is more than one surface:
/// `giwri publish` reports the transition it has just made, and
/// `giwri why boundary` reports the same transition from the record long
/// afterwards, which is the surface an operator reaches for precisely when
/// something has to be understood or recovered. Stating these facts twice would
/// let the two drift, and the way that drift showed up was the explanation
/// omitting everything except what was created — no replacement, no removal, no
/// residue, no conflict, no displaced node still standing under a staging name,
/// and no recoverable pre-state — for exactly the destructive transitions where
/// those are the whole story.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PublishTransition {
    /// Every destination path the attempt brought into existence.
    #[serde(default)]
    pub created: Vec<String>,
    /// Every path whose prior content was replaced. Its prior content is in
    /// `preserved_pre_state`.
    #[serde(default)]
    pub replaced: Vec<String>,
    /// Every managed path removed. Only ever non-empty with an explicit base.
    #[serde(default)]
    pub removed: Vec<String>,
    /// Every staging-shaped occupant at the destination, reported for the
    /// operator and left in place rather than removed on the strength of a
    /// name.
    #[serde(default)]
    pub residue: Vec<String>,
    /// Every path the three-way resolution could not settle.
    #[serde(default)]
    pub conflicts: Vec<String>,
    /// Every path whose displaced node is still intact beside it under a
    /// staging name, because the rollback would have had to write over
    /// something to put it back.
    #[serde(default)]
    pub displaced: Vec<String>,
    /// Everything an ambiguous attempt could not establish beyond the first
    /// disagreement.
    ///
    /// The first one is the outcome's `refusal` and is rendered on its own; the
    /// rest were being dropped here, which left the operator reading one path
    /// out of a set the durable record already held whole. An ambiguous
    /// destination is diagnosed by the *set* of paths that disagree, so a
    /// projection that shows one of them is showing the wrong thing.
    #[serde(default)]
    pub unresolved: Vec<String>,
    /// The immutable tree holding exactly what the destination held before the
    /// attempt. Publishing it back is how a forced choice is undone.
    #[serde(default)]
    pub preserved_pre_state: Option<String>,
    /// The immutable tree a successful three-way resolution produced.
    #[serde(default)]
    pub merged_result: Option<String>,
}

impl PublishTransition {
    /// Every transition fact one recorded attempt carries.
    #[must_use]
    pub fn of(attempt: &giwri_engine::PublishAttempt) -> Self {
        let outcome = attempt.outcome();
        Self {
            created: rendered(outcome.created()),
            replaced: rendered(outcome.replaced()),
            removed: rendered(outcome.removed()),
            residue: rendered(outcome.residue()),
            conflicts: outcome
                .conflicts()
                .iter()
                .map(ToString::to_string)
                .collect(),
            displaced: rendered(outcome.displaced()),
            unresolved: outcome
                .unresolved()
                .iter()
                .map(ToString::to_string)
                .collect(),
            preserved_pre_state: attempt.preserved_pre_state().map(|tree| tree.to_string()),
            merged_result: attempt.merged_result().map(|tree| tree.to_string()),
        }
    }

    /// Whether the attempt stated nothing about the destination beyond its
    /// outcome keyword — an observation, or a refusal that touched nothing.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.created.is_empty()
            && self.replaced.is_empty()
            && self.removed.is_empty()
            && self.residue.is_empty()
            && self.conflicts.is_empty()
            && self.displaced.is_empty()
            && self.unresolved.is_empty()
            && self.preserved_pre_state.is_none()
            && self.merged_result.is_none()
    }
}
