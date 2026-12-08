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
    let Some(objects) = LocalObjectStore::open_existing(root).map_err(|e| storage(root, e))? else {
        return Ok(Vec::new());
    };
    let content = Arc::new(ContentStore::new(objects));
    let Some(registry) =
        DurableRecordRegistry::open_existing(root, content).map_err(|e| storage(root, e))?
    else {
        return Ok(Vec::new());
    };
    let mut records = registry
        .enumerate(Some(RecordKind::GraphInstance))
        .map_err(|e| storage(root, e))?;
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
    let _config = read_anchored_project(&ProjectAnchor::open(root).map_err(|e| {
        GiwriError::from(CliError::new(
            root.display().to_string(),
            CliErrorKind::UnreadableFile(e.to_string()),
        ))
    })?)?;
    let mut found = Vec::new();
    collect_rituals(root, root, &mut found)?;
    found.sort();
    Ok(found)
}

fn collect_rituals(
    root: &Path,
    directory: &Path,
    found: &mut Vec<String>,
) -> Result<(), GiwriError> {
    let entries = std::fs::read_dir(directory).map_err(|e| {
        GiwriError::from(CliError::new(
            directory.display().to_string(),
            CliErrorKind::UnreadableFile(e.to_string()),
        ))
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| {
            GiwriError::from(CliError::new(
                directory.display().to_string(),
                CliErrorKind::UnreadableFile(e.to_string()),
            ))
        })?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if entry
            .file_type()
            .map_err(|e| {
                GiwriError::from(CliError::new(
                    path.display().to_string(),
                    CliErrorKind::UnreadableFile(e.to_string()),
                ))
            })?
            .is_dir()
        {
            if matches!(name.as_ref(), ".git" | ".giwri" | "target" | "node_modules") {
                continue;
            }
            collect_rituals(root, &path, found)?;
        } else if entry
            .file_type()
            .map_err(|e| {
                GiwriError::from(CliError::new(
                    path.display().to_string(),
                    CliErrorKind::UnreadableFile(e.to_string()),
                ))
            })?
            .is_file()
            && (name.ends_with(".ritual.toml") || name == "ritual.toml")
        {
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
}
