//! The shared engine content substrate every command opens the same way.
//!
//! The rebuildable content index opens first and shares the metadata file's
//! one exclusive handle with the authoritative registry; attached to the
//! content store, it learns every value the invocation preserves. This is the
//! one spelling of that sequence, so a change to how the pair opens — a new
//! error variant, a different observation lifecycle, another index role —
//! reaches every command together instead of drifting per call site.

use crate::cli_error::GiwriError;
use crate::exec_error::{ExecError, ExecErrorKind};
use giwri_engine::ProjectAnchor;
use giwri_store::{
    ContentIndex, ContentStore, DurabilityObservation, DurableContentIndex, LocalObjectStore,
};
use std::path::Path;
use std::sync::Arc;

/// The pair every command opens together: the content store and the rebuildable
/// index attached to it.
pub(crate) type Substrate = (
    Arc<ContentStore<LocalObjectStore>>,
    Arc<DurableContentIndex>,
);

/// Opens the rebuildable content index and the content store attached to it,
/// both beneath `project_root`'s engine-private subtree, resolving that
/// pathname itself.
///
/// This is the *reading* form, for a caller that holds no project and is not
/// establishing one — a test opening what an invocation left behind, and
/// nothing on the command surface. It deliberately does not open an anchor of
/// its own and delegate: the handles it returns outlive this call, and a
/// descriptor pathname is only meaningful while the descriptor behind it is
/// held, so an anchor opened here and dropped on return would hand back a store
/// whose root has stopped resolving. A caller establishing project state uses
/// [`open_content_substrate_anchored`] and keeps its anchor.
///
/// The caller keeps `observation` to hand the authoritative registry it opens
/// over the same shared handle.
///
/// # Errors
///
/// Returns [`GiwriError`] locating a storage failure at the project root when
/// the index or the local object store cannot be created or opened.
#[cfg(test)]
pub(crate) fn open_content_substrate(
    project_root: &Path,
    observation: &DurabilityObservation,
) -> Result<Substrate, GiwriError> {
    beneath(project_root, project_root, observation)
}

/// The same substrate, opened beneath the project the caller is *holding*.
///
/// This is the production spelling, and the difference from the one above is
/// the whole reason both exist. `DurableContentIndex::create` and
/// `LocalObjectStore::observed_by` compose their layout beneath a root and then
/// create it, and given the pathname an operator spelled they resolve that
/// pathname themselves — after the caller has already read the project's
/// configuration, and before it walks the project's bytes. A component renamed
/// in that interval puts this project's records and content into another
/// project's store, and a confirmation on either side of the call cannot
/// prevent it: the confirmation is not atomic with the open, and a replacement
/// restored before the second check passes both.
///
/// So the root handed over is the anchor's own descriptor pathname, which
/// resolves to the held directory and to nothing else. The handles returned
/// therefore hold that pathname, and the caller must keep `anchored` alive for
/// as long as it keeps them — the command surface does, because the anchor is
/// the invocation's own and is opened before anything it hands to this. What that does *not*
/// cover is stated plainly: the engine-private components beneath it —
/// `.giwri` and the layout below — are still composed and created as ordinary
/// pathnames by the store, so the guarantee is that they are created beneath
/// this project rather than that no component of them may be a link.
/// [`giwri_engine::EnginePrivateLocation`] is where that stronger question is
/// asked, and the storage layout does not yet ask it.
///
/// # Errors
///
/// Returns [`GiwriError`] locating a storage failure at the project root — the
/// name the operator spelled, never the descriptor name, which explains nothing
/// once the process has exited.
pub(crate) fn open_content_substrate_anchored(
    anchored: &ProjectAnchor,
    observation: &DurabilityObservation,
) -> Result<Substrate, GiwriError> {
    beneath(&anchored.descriptor_path(), anchored.path(), observation)
}

/// The one opening sequence, given the root to resolve beneath and the name to
/// locate its refusals at.
///
/// Two callers, one body. They differ only in *which* pathname the stores
/// resolve — a descriptor name that cannot be substituted, or the operator's
/// own spelling — and stating the sequence twice would let a change to how the
/// index and the store are attached to each other reach one of them and not the
/// other.
fn beneath(
    root: &Path,
    located: &Path,
    observation: &DurabilityObservation,
) -> Result<Substrate, GiwriError> {
    let index =
        Arc::new(DurableContentIndex::create(root).map_err(|error| storage(located, &error))?);
    let content = Arc::new(
        ContentStore::observed_by(
            LocalObjectStore::observed_by(root, observation.clone())
                .map_err(|error| storage(located, &error))?,
            observation.clone(),
        )
        .with_index(Arc::clone(&index) as Arc<dyn ContentIndex>),
    );
    Ok((content, index))
}

/// Locates one substrate-opening failure at the project root it refused.
fn storage(project_root: &Path, error: &giwri_store::StoreError) -> GiwriError {
    storage_error(project_root, error)
}

/// Locates one engine-substrate failure (the store, or the per-invocation
/// workspace beneath its root) at the directory that refused it.
pub(crate) fn storage_error(root: &Path, error: &impl std::fmt::Display) -> GiwriError {
    GiwriError::from(ExecError::new(
        root.display().to_string(),
        ExecErrorKind::Storage(error.to_string()),
    ))
}
