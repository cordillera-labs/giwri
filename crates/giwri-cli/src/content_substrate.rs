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
use giwri_store::{
    ContentIndex, ContentStore, DurabilityObservation, DurableContentIndex, LocalObjectStore,
};
use std::path::Path;
use std::sync::Arc;

/// Opens the rebuildable content index and the content store attached to it,
/// both beneath `project_root`'s engine-private subtree.
///
/// The caller keeps `observation` to hand the authoritative registry it opens
/// over the same shared handle.
///
/// # Errors
///
/// Returns [`GiwriError`] locating a storage failure at the project root when
/// the index or the local object store cannot be created or opened.
pub(crate) fn open_content_substrate(
    project_root: &Path,
    observation: &DurabilityObservation,
) -> Result<
    (
        Arc<ContentStore<LocalObjectStore>>,
        Arc<DurableContentIndex>,
    ),
    GiwriError,
> {
    let index = Arc::new(
        DurableContentIndex::create(project_root).map_err(|error| storage(project_root, &error))?,
    );
    let content = Arc::new(
        ContentStore::observed_by(
            LocalObjectStore::observed_by(project_root, observation.clone())
                .map_err(|error| storage(project_root, &error))?,
            observation.clone(),
        )
        .with_index(Arc::clone(&index) as Arc<dyn ContentIndex>),
    );
    Ok((content, index))
}

/// Locates one substrate-opening failure at the project root it refused.
fn storage(project_root: &Path, error: &giwri_store::StoreError) -> GiwriError {
    GiwriError::from(ExecError::new(
        project_root.display().to_string(),
        ExecErrorKind::Storage(error.to_string()),
    ))
}
