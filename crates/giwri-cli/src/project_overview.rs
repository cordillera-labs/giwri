//! Read-only project discovery for `status` and `list`.

use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use crate::project_resolution::read_anchored_project;
use giwri_domain::RecordKind;
use giwri_engine::ProjectAnchor;
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
pub(crate) struct RunSummary {
    pub id: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Overview {
    pub project_root: String,
    pub capture: String,
    pub recent_runs: Vec<RunSummary>,
    pub run_history_note: Option<String>,
    pub rituals: Vec<String>,
}

pub(crate) fn runs(root: &Path) -> Result<Vec<RunSummary>, GiwriError> {
    let located = |error: giwri_store::StoreError| storage(root, error);
    let Some(objects) = LocalObjectStore::open_existing(root).map_err(located)? else {
        return Ok(Vec::new());
    };
    let content = Arc::new(ContentStore::new(objects));
    let Some(registry) = DurableRecordRegistry::open_existing(root, content).map_err(located)?
    else {
        return Ok(Vec::new());
    };
    let mut records = registry
        .enumerate(Some(RecordKind::GraphInstance))
        .map_err(located)?;
    records.reverse();
    Ok(records
        .into_iter()
        .take(10)
        .map(|record| RunSummary {
            id: record.id().to_string(),
        })
        .collect())
}

pub(crate) fn rituals(root: &Path) -> Result<Vec<String>, GiwriError> {
    let _config = read_anchored_project(&ProjectAnchor::open(root).map_err(unreadable(root))?)?;
    let mut found = Vec::new();
    collect_rituals(root, root, &mut found)?;
    found.sort();
    Ok(found)
}

/// The refusal for a filesystem read that failed at `location`.
fn unreadable(location: &Path) -> impl Fn(std::io::Error) -> GiwriError + '_ {
    move |error| storage(location, error)
}

fn collect_rituals(
    root: &Path,
    directory: &Path,
    found: &mut Vec<String>,
) -> Result<(), GiwriError> {
    for entry in std::fs::read_dir(directory).map_err(unreadable(directory))? {
        let entry = entry.map_err(unreadable(directory))?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let file_type = entry.file_type().map_err(unreadable(&path))?;
        if file_type.is_dir() {
            if matches!(name.as_ref(), ".git" | ".giwri" | "target" | "node_modules") {
                continue;
            }
            collect_rituals(root, &path, found)?;
        } else if file_type.is_file() && (name.ends_with(".ritual.toml") || name == "ritual.toml") {
            found.push(
                path.strip_prefix(root)
                    .unwrap_or(&path)
                    .display()
                    .to_string(),
            );
        }
    }
    Ok(())
}

pub(crate) fn overview(root: &Path, capture: String) -> Result<Overview, GiwriError> {
    let (recent_runs, run_history_note) = match runs(root) {
        Ok(runs) => (runs, None),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };
    Ok(Overview {
        project_root: root
            .canonicalize()
            .unwrap_or_else(|_| PathBuf::from(root))
            .display()
            .to_string(),
        capture,
        recent_runs,
        run_history_note,
        rituals: rituals(root)?,
    })
}

fn storage(root: &Path, error: impl std::fmt::Display) -> GiwriError {
    GiwriError::from(CliError::new(
        root.display().to_string(),
        CliErrorKind::UnreadableFile(error.to_string()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(root: &Path) {
        std::fs::write(
            root.join("giwri.toml"),
            format!(
                "{}\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"test\"\n[capture]\ninclude = []\n",
                giwri_grammar::schema_line!()
            ),
        )
        .unwrap();
    }

    #[test]
    fn absent_history_is_empty_without_creating_engine_state() {
        let root = tempfile::tempdir().unwrap();
        assert!(runs(root.path()).unwrap().is_empty());
        assert!(!root.path().join(".giwri").exists());
    }

    #[test]
    fn ritual_discovery_finds_documents_and_skips_engine_and_git_state() {
        let root = tempfile::tempdir().unwrap();
        project(root.path());
        for path in [
            "ritual.toml",
            "nested/build.ritual.toml",
            ".git/ignored.ritual.toml",
            ".giwri/ignored.ritual.toml",
        ] {
            let file = root.path().join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        assert_eq!(
            rituals(root.path()).unwrap(),
            vec!["nested/build.ritual.toml", "ritual.toml"]
        );
    }

    /// A run history that exists but cannot be read does not hide the rest of
    /// the overview: the project and its Ritual documents are still reported,
    /// and the history's refusal travels with them as a note.
    #[test]
    fn an_unreadable_run_history_is_a_note_rather_than_a_failure() {
        let root = tempfile::tempdir().unwrap();
        project(root.path());
        std::fs::write(root.path().join("ritual.toml"), "").unwrap();
        let store = root.path().join(".giwri").join("store");
        std::fs::create_dir_all(store.join("objects")).unwrap();
        std::fs::write(store.join("registry.giwri"), b"not a registry").unwrap();

        let refused = runs(root.path()).unwrap_err();
        assert_eq!(crate::error_code::code(&refused), "unreadable_file");
        assert_eq!(refused.location(), root.path().display().to_string());

        let overview = overview(root.path(), "captured".to_owned()).unwrap();
        assert_eq!(overview.recent_runs.len(), 0);
        assert_eq!(
            overview.run_history_note.as_deref(),
            Some(refused.to_string().as_str())
        );
        assert_eq!(overview.rituals, vec!["ritual.toml"]);
        assert_eq!(overview.capture, "captured");
    }

    /// A store whose objects exist but whose registry was never written has
    /// recorded no runs, and asking does not write one.
    #[test]
    fn a_store_without_a_registry_has_no_runs_and_gains_none() {
        let root = tempfile::tempdir().unwrap();
        let store = root.path().join(".giwri").join("store");
        std::fs::create_dir_all(store.join("objects")).unwrap();

        assert_eq!(runs(root.path()).unwrap().len(), 0);
        assert!(!store.join("registry.giwri").exists());
    }

    /// An overview of a root that is not there is refused, located at the
    /// root it was asked about, rather than reported as an empty project.
    #[test]
    fn an_overview_of_a_missing_root_is_refused_where_it_was_asked() {
        let parent = tempfile::tempdir().unwrap();
        let missing = parent.path().join("missing");

        let error = overview(&missing, String::new()).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "unreadable_file");
        assert_eq!(error.location(), missing.display().to_string());
    }

    /// A directory the discovery walk cannot read is refused at that
    /// directory, not passed over as if it held no Ritual documents.
    #[test]
    fn an_unreadable_directory_is_refused_at_that_directory() {
        let root = tempfile::tempdir().unwrap();
        let absent = root.path().join("absent");
        let mut found = Vec::new();

        let error = collect_rituals(root.path(), &absent, &mut found).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "unreadable_file");
        assert_eq!(error.location(), absent.display().to_string());
        assert_eq!(found, [] as [String; 0]);
    }
}
