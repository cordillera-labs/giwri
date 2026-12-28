//! Read-only project discovery for `status` and `list`.

use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use crate::project_resolution::read_anchored_project;
use giwri_domain::RecordKind;
use giwri_engine::ProjectAnchor;
use giwri_store::RegistrySnapshot;
use serde::Serialize;
use std::path::{Path, PathBuf};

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

/// The ten most recently identified recorded runs, newest first.
///
/// Read from a [`RegistrySnapshot`], never the registry's exclusive handle, so
/// `status` and `list runs` answer while a run is active and create nothing.
/// Only identities are listed, so no record body — and no object store — is
/// read.
pub(crate) fn runs(root: &Path) -> Result<Vec<RunSummary>, GiwriError> {
    let registry = RegistrySnapshot::read(root).map_err(|error| storage(root, error))?;
    Ok(registry
        .admissions()
        .iter()
        .rev()
        .filter(|record| record.kind() == RecordKind::GraphInstance)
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

    /// A run whose recorded body cannot be decoded keeps its line in the list,
    /// with a note in place of its standing, and asking for it fails nothing.
    #[test]
    fn a_run_whose_history_cannot_be_read_is_listed_with_a_note() {
        use giwri_domain::DigestDomain;
        use giwri_store::{
            ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry as _,
            RecordTransaction as _,
        };
        use std::sync::Arc;

        let root = tempfile::tempdir().unwrap();
        project(root.path());
        let content = Arc::new(ContentStore::new(
            LocalObjectStore::create(root.path()).unwrap(),
        ));
        let holder = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let body = content
            .preserve(DigestDomain::FileContent, b"not a graph instance")
            .unwrap();
        let instance = giwri_domain::RecordId::generate(RecordKind::GraphInstance);
        let mut transaction = holder.begin().unwrap();
        transaction.admit(instance, body).unwrap();
        transaction.finalize().unwrap();
        drop(holder);

        let id = instance.to_string();
        let listed = runs(root.path()).unwrap();
        let ids: Vec<&str> = listed.iter().map(|run| run.id.as_str()).collect();
        assert_eq!(ids, [id.as_str()]);

        let anchored = crate::project_resolution::anchor_project(root.path()).unwrap();
        let policy = crate::execute::PresentationPolicy::PLAIN;
        assert_eq!(
            crate::why_execution_command::listed_runs(&anchored, &ids, policy),
            vec![format!("{id}  (recorded history could not be read)")]
        );
        assert!(
            crate::why_execution_command::listed_runs(&anchored, &[], policy).is_empty(),
            "an empty list reads nothing"
        );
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

    /// `status` and `list runs` read the run history while another
    /// invocation holds the registry — as a run does for its whole life —
    /// and list exactly what they list once it is released: the ten newest
    /// identities, newest first.
    #[test]
    fn runs_are_listed_while_another_handle_holds_the_registry() {
        use giwri_domain::{DigestDomain, RecordId};
        use giwri_store::{
            ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry as _,
            RecordTransaction as _,
        };
        use std::sync::Arc;

        let root = tempfile::tempdir().unwrap();
        project(root.path());
        let content = Arc::new(ContentStore::new(
            LocalObjectStore::create(root.path()).unwrap(),
        ));
        let holder = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let mut expected = Vec::new();
        for run in 0..12 {
            let body = content
                .preserve(DigestDomain::FileContent, format!("run {run}").as_bytes())
                .unwrap();
            let instance = RecordId::generate(RecordKind::GraphInstance);
            let mut transaction = holder.begin().unwrap();
            transaction.admit(instance, body).unwrap();
            transaction
                .admit(RecordId::generate(RecordKind::Waking), body)
                .unwrap();
            transaction.finalize().unwrap();
            expected.push(instance.to_string());
        }
        expected.sort_unstable_by(|left, right| right.cmp(left));
        expected.truncate(10);
        let listed = |runs: Vec<RunSummary>| runs.into_iter().map(|run| run.id).collect::<Vec<_>>();

        assert_eq!(listed(runs(root.path()).unwrap()), expected);
        let overview = overview(root.path(), String::new()).unwrap();
        assert_eq!(overview.run_history_note, None, "the history was readable");
        assert_eq!(listed(overview.recent_runs), expected);

        drop(holder);
        assert_eq!(listed(runs(root.path()).unwrap()), expected);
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
