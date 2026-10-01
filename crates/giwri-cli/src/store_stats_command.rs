//! `giwri store stats`: inspect the current local CAS without changing it.
//!
//! This is an unlocked, on-demand inventory rather than a transactional
//! snapshot. An unreadable or incomplete scan is an error, never a partial
//! report.

use crate::cli_error::GiwriError;
use crate::exec_error::{ExecError, ExecErrorKind};
use giwri_engine::ProjectAnchor;
use giwri_store::{ContentInventoryStats, LocalObjectStore};
use serde::Serialize;
use std::path::Path;

/// The current locally retained content inventory, measured on demand.
#[derive(Serialize)]
pub(crate) struct StoreStatsPayload {
    pub object_count: usize,
    pub retained_payload_bytes: u64,
}

/// Runs the command against a test project root.
#[cfg(test)]
pub(crate) fn run(json: bool, project_root: &Path) -> Result<String, GiwriError> {
    run_anchored(
        json,
        &crate::project_resolution::anchor_project(project_root)?,
    )
}

/// Measures and renders one complete local inventory against a held project.
pub(crate) fn run_anchored(json: bool, anchored: &ProjectAnchor) -> Result<String, GiwriError> {
    let payload = match LocalObjectStore::open_existing(&anchored.descriptor_path())
        .map_err(|error| storage(anchored.path(), &error))?
    {
        Some(objects) => {
            let stats = ContentInventoryStats::collect(&objects)
                .map_err(|error| storage(anchored.path(), &error))?;
            StoreStatsPayload {
                object_count: stats.object_count(),
                retained_payload_bytes: stats.retained_payload_bytes(),
            }
        }
        None => StoreStatsPayload {
            object_count: 0,
            retained_payload_bytes: 0,
        },
    };

    Ok(crate::execute::render_success(
        json,
        Vec::new(),
        payload,
        render_summary,
    ))
}

fn storage(project_root: &Path, error: &giwri_store::StoreError) -> GiwriError {
    GiwriError::from(ExecError::new(
        project_root.display().to_string(),
        ExecErrorKind::Storage(error.to_string()),
    ))
}

fn render_summary(payload: &StoreStatsPayload) -> String {
    format!(
        "{} objects; {} retained payload bytes",
        payload.object_count, payload.retained_payload_bytes
    )
}

#[cfg(test)]
mod tests {
    use crate::error_code::code;
    use giwri_domain::StorageObjectId;
    use giwri_store::{LocalObjectStore, PhysicalObjectStore, PutOutcome};
    use std::fs;

    fn project() -> tempfile::TempDir {
        let root = tempfile::tempdir().expect("a temporary project");
        fs::write(root.path().join("giwri.toml"), "").expect("an initialized project");
        root
    }

    fn identity(value: &str) -> StorageObjectId {
        StorageObjectId::new(value).expect("a canonical object identity")
    }

    #[test]
    fn an_absent_object_store_reports_zero_without_creating_engine_state() {
        let root = project();

        let report = super::run(false, root.path()).expect("the empty store is ordinary");

        assert!(report.contains("0 objects"), "{report}");
        assert!(report.contains("0 retained payload bytes"), "{report}");
        assert!(!root.path().join(".giwri").exists());
    }

    #[test]
    fn machine_report_names_current_objects_and_retained_payload_bytes() {
        let root = project();
        let store = LocalObjectStore::create(root.path()).expect("creates a local store");
        let first = identity("file/aa/first");
        let second = identity("file/bb/second");
        assert_eq!(
            store.put_if_absent(&first, b"first"),
            Ok(PutOutcome::Stored)
        );
        assert_eq!(
            store.put_if_absent(&first, b"first"),
            Ok(PutOutcome::AlreadyPresent)
        );
        assert_eq!(
            store.put_if_absent(&second, b"second!"),
            Ok(PutOutcome::Stored)
        );

        let report = super::run(true, root.path()).expect("the inventory is complete");
        let envelope: serde_json::Value =
            serde_json::from_str(&report).expect("the machine envelope parses");

        assert_eq!(envelope["payload"]["object_count"], 2);
        assert_eq!(envelope["payload"]["retained_payload_bytes"], 12);
        assert!(envelope["payload"].get("physical_io_bytes").is_none());
    }

    #[test]
    fn malformed_inventory_is_an_error_and_never_a_partial_report() {
        let root = project();
        let objects = root.path().join(".giwri/store/objects");
        fs::create_dir_all(&objects).expect("creates the store fixture");
        fs::write(objects.join("not a valid identity"), b"payload")
            .expect("creates a malformed identity");

        let error = super::run(true, root.path()).expect_err("the inventory is malformed");

        assert_eq!(code(&error), "unwritable_engine_substrate");
        assert!(
            error
                .to_string()
                .contains("cannot name a portable physical location"),
            "{error}"
        );
    }

    #[test]
    fn malformed_store_layout_is_an_error_not_an_empty_report() {
        let root = project();
        let store = root.path().join(".giwri/store");
        fs::create_dir_all(&store).expect("creates the store parent");
        fs::write(store.join("objects"), b"not a directory")
            .expect("occupies the object root with a file");

        let error = super::run(true, root.path()).expect_err("the local layout is malformed");

        assert_eq!(code(&error), "unwritable_engine_substrate");
        assert!(error.to_string().contains("does not define an entry named"));
    }
}
