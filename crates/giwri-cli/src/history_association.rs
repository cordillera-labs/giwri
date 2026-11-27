//! Resolve an invocation's optional association with an existing definition
//! history before Capture or any execution-state preservation begins.

use crate::GiwriError;
use crate::exec_error::{ExecError, ExecErrorKind};
use giwri_domain::{LogicalPath, RecordId};
use giwri_grammar::ProjectConfig;
use giwri_history::{GrimoireId, HistoryIdentity, RitualRevisionId, Selection, scion};
use giwri_lore::LoreStore;
use giwri_ritual::DocumentIdentity;
use std::path::{Path, PathBuf};

/// What the caller explicitly supplied on the `awaken` command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AssociationRequest {
    /// Link automatically if existing history resolves to exactly one `RitualRevision`;
    /// ask if it does not.
    Automatic,
    /// Associate this exact existing `RitualRevision`, after semantic validation.
    Revision(RecordId),
    /// Continue without an association, but only when automatic matching cannot
    /// decide.
    Unlinked,
}

/// Why the automatic resolver needs an operator decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AssociationQuestion {
    /// No project binding supplies a Grimoire authority.
    NoBinding,
    /// The bound Grimoire has no semantically matching revision.
    NoMatchingRevision { alias: String, grimoire: RecordId },
    /// Several revisions match and the configured Scion did not resolve one.
    AmbiguousMatches {
        alias: String,
        grimoire: RecordId,
        candidates: Vec<RecordId>,
    },
}

/// One answer to a clarification prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AssociationAnswer {
    Revision(RecordId),
    Unlinked,
    Cancel,
    ChoiceRequired(String),
}

/// Resolve a revision link without mutating history. A bound store is fully
/// opened and verified before the resolver offers an unlinked continuation.
///
/// Either surface's identity is accepted. Normalized identities are scoped to
/// the schema they were taken under, so a revision matches only a document of
/// its own schema: a 0.6 document never silently links to a 0.5.1 revision of
/// "the same" Ritual, even in one Bloodline (owner decision 2026-11-27).
pub(crate) fn resolve(
    project_root: &Path,
    ritual_path: &Path,
    config: &ProjectConfig,
    identity: &DocumentIdentity,
    request: AssociationRequest,
    choose: &mut dyn FnMut(&AssociationQuestion) -> Result<AssociationAnswer, String>,
) -> Result<Option<RecordId>, GiwriError> {
    let Some((alias, binding)) = binding_for_path(project_root, ritual_path, config) else {
        return resolve_without_binding(ritual_path, request, choose);
    };
    resolve_bound(
        project_root,
        ritual_path,
        alias,
        binding,
        identity,
        request,
        choose,
    )
}

fn resolve_without_binding(
    ritual_path: &Path,
    request: AssociationRequest,
    choose: &mut dyn FnMut(&AssociationQuestion) -> Result<AssociationAnswer, String>,
) -> Result<Option<RecordId>, GiwriError> {
    match request {
        AssociationRequest::Revision(revision) => Err(association_error(
            ritual_path,
            format!("cannot associate {revision}: this source has no project-bound Grimoire"),
        )),
        AssociationRequest::Unlinked => Ok(None),
        AssociationRequest::Automatic => {
            match choose(&AssociationQuestion::NoBinding)
                .map_err(|message| association_error(ritual_path, message))?
            {
                AssociationAnswer::Unlinked => Ok(None),
                AssociationAnswer::Cancel => Err(cancelled(ritual_path)),
                AssociationAnswer::ChoiceRequired(message) => {
                    Err(choice_required(ritual_path, message))
                }
                AssociationAnswer::Revision(revision) => Err(association_error(
                    ritual_path,
                    format!(
                        "cannot associate {revision}: this source has no project-bound Grimoire"
                    ),
                )),
            }
        }
    }
}

fn resolve_bound(
    project_root: &Path,
    ritual_path: &Path,
    alias: &str,
    binding: &giwri_grammar::RitualBinding,
    identity: &DocumentIdentity,
    request: AssociationRequest,
    choose: &mut dyn FnMut(&AssociationQuestion) -> Result<AssociationAnswer, String>,
) -> Result<Option<RecordId>, GiwriError> {
    // Open and exhaustively audit the complete bound history before using any
    // of its revisions. A bad binding or unverifiable history is an integrity
    // failure, never a reason to bypass it with `--unlinked`.
    let store = LoreStore::open(project_root)?;
    let audit = store.verify();
    if !audit.is_clean() {
        let problems = audit
            .problems
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        return Err(association_error(
            ritual_path,
            format!("bound Ritual history failed verification: {problems}"),
        ));
    }
    let grimoire = store.resolve_grimoire(alias, binding)?;
    let candidates = matching_candidates(&store, grimoire, identity);
    let automatic = automatic_candidate(&store, alias, binding, &candidates)?;
    if let Some(revision) = automatic {
        return resolve_automatic_match(ritual_path, request, revision);
    }

    let question = association_question(alias, grimoire.as_record_id(), &candidates);
    let answer = match request {
        AssociationRequest::Automatic => {
            choose(&question).map_err(|message| association_error(ritual_path, message))?
        }
        AssociationRequest::Unlinked => AssociationAnswer::Unlinked,
        AssociationRequest::Revision(revision) => AssociationAnswer::Revision(revision),
    };
    validate_association_answer(ritual_path, &store, grimoire, &candidates, answer)
}

fn matching_candidates(
    store: &LoreStore,
    grimoire: GrimoireId,
    identity: &DocumentIdentity,
) -> Vec<RecordId> {
    store
        .history()
        .revisions_of(grimoire)
        .into_iter()
        .filter(|revision| {
            revision.normalized().ritual() == identity.normalized_definition()
                && revision.normalized().fault_overlay() == identity.normalized_fault_overlay()
                && revision.normalized().run_metadata() == identity.normalized_run_metadata()
        })
        .map(|revision| revision.id().as_record_id())
        .collect()
}

fn automatic_candidate(
    store: &LoreStore,
    alias: &str,
    binding: &giwri_grammar::RitualBinding,
    candidates: &[RecordId],
) -> Result<Option<RecordId>, GiwriError> {
    match candidates {
        [revision] => Ok(Some(*revision)),
        [] => Ok(None),
        _ => {
            let Some(bound) = binding
                .default_bloodline
                .map(|_| store.resolve(alias, binding))
                .transpose()?
            else {
                return Ok(None);
            };
            Ok(match scion(store.history(), bound.bloodline) {
                Selection::Scion(revision) => {
                    let revision = revision.as_record_id();
                    candidates.contains(&revision).then_some(revision)
                }
                Selection::Unselected | Selection::Rival(_) => None,
            })
        }
    }
}

fn resolve_automatic_match(
    ritual_path: &Path,
    request: AssociationRequest,
    revision: RecordId,
) -> Result<Option<RecordId>, GiwriError> {
    match request {
        AssociationRequest::Automatic => Ok(Some(revision)),
        AssociationRequest::Revision(explicit) if explicit == revision => Ok(Some(revision)),
        AssociationRequest::Revision(explicit) => Err(association_error(
            ritual_path,
            format!(
                "requested revision {explicit} does not match the unambiguous history revision {revision}"
            ),
        )),
        AssociationRequest::Unlinked => Err(association_error(
            ritual_path,
            format!(
                "the bound Grimoire has one unambiguous match ({revision}); automatic association cannot be suppressed"
            ),
        )),
    }
}

fn association_question(
    alias: &str,
    grimoire: RecordId,
    candidates: &[RecordId],
) -> AssociationQuestion {
    if candidates.is_empty() {
        AssociationQuestion::NoMatchingRevision {
            alias: alias.to_owned(),
            grimoire,
        }
    } else {
        AssociationQuestion::AmbiguousMatches {
            alias: alias.to_owned(),
            grimoire,
            candidates: candidates.to_vec(),
        }
    }
}

fn validate_association_answer(
    ritual_path: &Path,
    store: &LoreStore,
    grimoire: GrimoireId,
    candidates: &[RecordId],
    answer: AssociationAnswer,
) -> Result<Option<RecordId>, GiwriError> {
    match answer {
        AssociationAnswer::Unlinked => Ok(None),
        AssociationAnswer::Cancel => Err(cancelled(ritual_path)),
        AssociationAnswer::ChoiceRequired(message) => Err(choice_required(ritual_path, message)),
        AssociationAnswer::Revision(revision) => {
            let typed = match RitualRevisionId::adopt(ritual_path.display().to_string(), revision) {
                Ok(typed) => typed,
                Err(error) => return Err(association_error(ritual_path, error.to_string())),
            };
            let Some(recorded) = store.history().revision(typed) else {
                return Err(association_error(
                    ritual_path,
                    format!("requested revision {revision} is not held by Grimoire {grimoire}"),
                ));
            };
            if recorded.grimoire() != grimoire || !candidates.contains(&revision) {
                return Err(association_error(
                    ritual_path,
                    format!(
                        "requested revision {revision} is not a semantically matching member of Grimoire {grimoire}"
                    ),
                ));
            }
            Ok(Some(revision))
        }
    }
}

fn binding_for_path<'a>(
    project_root: &Path,
    ritual_path: &Path,
    config: &'a ProjectConfig,
) -> Option<(&'a str, &'a giwri_grammar::RitualBinding)> {
    let root = canonicalize_for_containment(project_root);
    let source = canonicalize_for_containment(ritual_path);
    let relative = source.strip_prefix(root).ok()?;
    let relative = relative.to_str()?.replace(std::path::MAIN_SEPARATOR, "/");
    let path = LogicalPath::new(relative).ok()?;
    config.binding_for_path(&path)
}

fn canonicalize_for_containment(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            relative_path_fallback(path, std::env::current_dir())
        }
    })
}

fn relative_path_fallback(path: &Path, current_dir: Result<PathBuf, std::io::Error>) -> PathBuf {
    match current_dir {
        Ok(current) => current.join(path),
        Err(_) => path.to_path_buf(),
    }
}

fn association_error(path: &Path, message: impl Into<String>) -> GiwriError {
    GiwriError::from(ExecError::new(
        path.display().to_string(),
        ExecErrorKind::RitualRevisionAssociation(message.into()),
    ))
}

fn cancelled(path: &Path) -> GiwriError {
    GiwriError::from(ExecError::new(
        path.display().to_string(),
        ExecErrorKind::RitualRevisionAssociationCancelled,
    ))
}

fn choice_required(path: &Path, message: String) -> GiwriError {
    GiwriError::from(ExecError::new(
        path.display().to_string(),
        ExecErrorKind::RitualRevisionAssociationChoiceRequired(message),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::{ContentDigest, DigestDomain, ProjectId, RecordKind};
    use giwri_grammar::{Name, ProjectConfig, SchemaVersion};
    use giwri_history::{
        Ancestry, Bloodline, BloodlineId, GrimoireId, HistoryName, HistoryRecord,
        NormalizedDomains, RitualRevision, RitualRevisionId,
    };
    use giwri_lore::LoreStore;
    use giwri_ritual::DocumentIdentity;
    use tempfile::TempDir;

    const SOURCE: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\n",
        "default-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
    );
    const BYTE_DIFFERENT_SOURCE: &str = concat!(
        "# same normalized Ritual\n",
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\n",
        "default-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
    );
    const OTHER_SOURCE: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\n",
        "default-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"false\"]\n",
    );

    struct Fixture {
        directory: TempDir,
        project_id: ProjectId,
        grimoire: RecordId,
        root_revision: RecordId,
        bloodline: RecordId,
    }

    impl Fixture {
        fn new() -> Self {
            let directory = TempDir::new().unwrap();
            let project_id = ProjectId::generate();
            std::fs::write(directory.path().join("r.toml"), SOURCE).unwrap();
            write_manifest(&directory, project_id, None, None);
            let mut store = LoreStore::initialize(directory.path()).unwrap();
            let registration = store
                .track(
                    &crate::provenance::invocation_authority(project_id),
                    &Name::new("ci").unwrap(),
                    "r.toml",
                    SOURCE,
                )
                .unwrap();
            let bloodline = registration.continuation.as_ref().unwrap().bloodline;
            let grimoire = registration.grimoire.as_record_id();
            let root_revision = registration.root_revision.id().as_record_id();
            drop(store);
            write_manifest(
                &directory,
                project_id,
                Some(grimoire),
                Some(bloodline.as_record_id()),
            );
            Self {
                directory,
                project_id,
                grimoire,
                root_revision,
                bloodline: bloodline.as_record_id(),
            }
        }

        fn config(&self, binding: bool) -> ProjectConfig {
            if binding {
                write_manifest(
                    &self.directory,
                    self.project_id,
                    Some(self.grimoire),
                    Some(self.bloodline),
                );
            } else {
                write_manifest(&self.directory, self.project_id, None, None);
            }
            ProjectConfig::parse(
                &std::fs::read_to_string(self.directory.path().join("giwri.toml")).unwrap(),
            )
            .unwrap()
        }

        fn config_without_default_bloodline(&self) -> ProjectConfig {
            write_manifest(&self.directory, self.project_id, Some(self.grimoire), None);
            ProjectConfig::parse(
                &std::fs::read_to_string(self.directory.path().join("giwri.toml")).unwrap(),
            )
            .unwrap()
        }

        fn add_matching_revision(&self, text: &str) -> RecordId {
            let mut store = LoreStore::open(self.directory.path()).unwrap();
            store
                .snapshot_unresolved(
                    &crate::provenance::invocation_authority(self.project_id),
                    giwri_history::GrimoireId::adopt("fixture", self.grimoire).unwrap(),
                    "r.toml",
                    text,
                )
                .unwrap()
                .id()
                .as_record_id()
        }
    }

    fn write_manifest(
        fixture: &TempDir,
        project_id: ProjectId,
        grimoire: Option<RecordId>,
        bloodline: Option<RecordId>,
    ) {
        let mut text = format!(
            "giwri_schema = \"0.5.1\"\n\n[project]\nid = \"{project_id}\"\nname = \"fixture\"\n[capture]\ninclude = [\"r.toml\"]\n"
        );
        if let Some(grimoire) = grimoire {
            use std::fmt::Write as _;
            let _ = write!(
                text,
                "\n[ritual.ci]\npath = \"r.toml\"\ngrimoire = \"{grimoire}\"\n"
            );
            if let Some(bloodline) = bloodline {
                let _ = writeln!(text, "default_bloodline = \"{bloodline}\"");
            }
        }
        std::fs::write(fixture.path().join("giwri.toml"), text).unwrap();
    }

    fn identity(text: &str) -> DocumentIdentity {
        DocumentIdentity::compute(text).unwrap().0
    }

    fn project_path(fixture: &Fixture) -> (&Path, PathBuf) {
        (
            fixture.directory.path(),
            fixture.directory.path().join("r.toml"),
        )
    }

    fn unexpected_question(_question: &AssociationQuestion) -> Result<AssociationAnswer, String> {
        Err("the resolver unexpectedly asked for a choice".to_owned())
    }

    #[test]
    fn no_binding_obeys_explicit_link_choices_and_every_automatic_answer() {
        let fixture = Fixture::new();
        let (project, ritual) = project_path(&fixture);
        let config = fixture.config(false);
        let source_identity = identity(SOURCE);

        let explicit = resolve(
            project,
            &ritual,
            &config,
            &source_identity,
            AssociationRequest::Revision(fixture.root_revision),
            &mut unexpected_question,
        )
        .unwrap_err();
        assert!(explicit.to_string().contains("no project-bound Grimoire"));
        assert_eq!(
            resolve(
                project,
                &ritual,
                &config,
                &source_identity,
                AssociationRequest::Unlinked,
                &mut unexpected_question,
            )
            .unwrap(),
            None
        );

        for (answer, expected_code) in [
            (AssociationAnswer::Unlinked, ""),
            (
                AssociationAnswer::Cancel,
                "ritual_revision_association_cancelled",
            ),
            (
                AssociationAnswer::ChoiceRequired("pass --unlinked".to_owned()),
                "ritual_revision_association_choice_required",
            ),
            (
                AssociationAnswer::Revision(fixture.root_revision),
                "ritual_revision_association_failed",
            ),
        ] {
            let result = resolve(
                project,
                &ritual,
                &config,
                &source_identity,
                AssociationRequest::Automatic,
                &mut |_| Ok(answer.clone()),
            );
            if expected_code.is_empty() {
                assert_eq!(result.unwrap(), None);
            } else {
                assert_eq!(crate::error_code::code(&result.unwrap_err()), expected_code);
            }
        }

        let chooser_error = resolve(
            project,
            &ritual,
            &config,
            &source_identity,
            AssociationRequest::Automatic,
            &mut unexpected_question,
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&chooser_error),
            "ritual_revision_association_failed"
        );
        assert!(unexpected_question(&AssociationQuestion::NoBinding).is_err());
    }

    /// The fixture's Ritual on the consumer-declared (0.6) surface.
    const CONSUMER_SOURCE: &str = concat!(
        "giwri_schema = \"0.6.0\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\n",
        "default-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
    );

    fn consumer_identity(text: &str) -> DocumentIdentity {
        DocumentIdentity::compute_consumer(text).unwrap().0
    }

    /// Normalized identities are schema-scoped: a 0.6 document of the
    /// Ritual the bound Grimoire recorded on 0.5.1 is not a semantic match,
    /// so an explicit revision is refused, `--unlinked` is honoured, and the
    /// automatic request asks the no-match question, each after the bound
    /// store verified.
    #[test]
    fn a_document_of_another_schema_never_matches_a_bound_revision() {
        let fixture = Fixture::new();
        let (project, ritual) = project_path(&fixture);
        let config = fixture.config(true);
        let source_identity = consumer_identity(CONSUMER_SOURCE);
        let refused = resolve(
            project,
            &ritual,
            &config,
            &source_identity,
            AssociationRequest::Revision(fixture.root_revision),
            &mut unexpected_question,
        )
        .unwrap_err();
        assert!(
            refused
                .to_string()
                .contains("is not a semantically matching member"),
            "{refused}"
        );
        assert_eq!(
            resolve(
                project,
                &ritual,
                &config,
                &source_identity,
                AssociationRequest::Unlinked,
                &mut unexpected_question,
            )
            .unwrap(),
            None
        );
        let mut asked = Vec::new();
        assert_eq!(
            resolve(
                project,
                &ritual,
                &config,
                &source_identity,
                AssociationRequest::Automatic,
                &mut |question| {
                    asked.push(question.clone());
                    Ok(AssociationAnswer::Unlinked)
                },
            )
            .unwrap(),
            None
        );
        assert!(
            matches!(
                asked.as_slice(),
                [AssociationQuestion::NoMatchingRevision { grimoire, .. }] if *grimoire == fixture.grimoire
            ),
            "{asked:?}"
        );
    }

    /// A recorded 0.6 revision is matched by a semantically identical 0.6
    /// document, automatically or when named, and its comment-only variant
    /// still matches.
    #[test]
    fn a_consumer_declared_revision_is_matched_by_its_own_schema() {
        let fixture = Fixture::new();
        let (project, ritual) = project_path(&fixture);
        let config = fixture.config(true);
        let consumer_revision = fixture.add_matching_revision(CONSUMER_SOURCE);
        for text in [
            CONSUMER_SOURCE.to_owned(),
            format!("# reworded\n{CONSUMER_SOURCE}"),
        ] {
            let identity = consumer_identity(&text);
            for request in [
                AssociationRequest::Automatic,
                AssociationRequest::Revision(consumer_revision),
            ] {
                assert_eq!(
                    resolve(
                        project,
                        &ritual,
                        &config,
                        &identity,
                        request,
                        &mut unexpected_question
                    )
                    .unwrap(),
                    Some(consumer_revision)
                );
            }
            let refused = resolve(
                project,
                &ritual,
                &config,
                &identity,
                AssociationRequest::Revision(fixture.root_revision),
                &mut unexpected_question,
            )
            .unwrap_err();
            assert!(refused.to_string().contains("does not match"), "{refused}");
        }
        // The 0.5.1 document still matches only the 0.5.1 Root.
        assert_eq!(
            resolve(
                project,
                &ritual,
                &config,
                &identity(SOURCE),
                AssociationRequest::Automatic,
                &mut unexpected_question
            )
            .unwrap(),
            Some(fixture.root_revision)
        );
    }

    #[test]
    fn missing_paths_use_lexical_containment_without_becoming_bindings() {
        let fixture = Fixture::new();
        let absolute = fixture.directory.path().join("missing-ritual.toml");
        assert_eq!(canonicalize_for_containment(&absolute), absolute);
        let relative = Path::new("giwri-missing-provenance-ritual.toml");
        assert_eq!(
            canonicalize_for_containment(relative),
            std::env::current_dir().unwrap().join(relative)
        );
        assert_eq!(
            relative_path_fallback(relative, Err(std::io::Error::other("no current directory"))),
            relative
        );

        let outside = TempDir::new().unwrap();
        let outside_ritual = outside.path().join("external.toml");
        let (project, _) = project_path(&fixture);
        assert!(binding_for_path(project, &outside_ritual, &fixture.config(true)).is_none());

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt as _;
            let non_utf8 = fixture
                .directory
                .path()
                .join(std::ffi::OsString::from_vec(vec![
                    b'r', 0xff, b't', b'o', b'm', b'l',
                ]));
            std::fs::write(&non_utf8, SOURCE).unwrap();
            assert!(binding_for_path(project, &non_utf8, &fixture.config(true)).is_none());
        }

        let backslash = fixture.directory.path().join("not\\portable.toml");
        std::fs::write(&backslash, SOURCE).unwrap();
        assert!(binding_for_path(project, &backslash, &fixture.config(true)).is_none());
    }

    #[test]
    fn one_semantic_match_is_linked_automatically_even_for_different_source_bytes() {
        let fixture = Fixture::new();
        let (project, ritual) = project_path(&fixture);
        let loaded_identity = identity(BYTE_DIFFERENT_SOURCE);
        let stored_identity = identity(SOURCE);
        assert_ne!(
            loaded_identity.definition_text(),
            stored_identity.definition_text()
        );
        assert_eq!(
            loaded_identity.normalized_definition(),
            stored_identity.normalized_definition()
        );

        let associated = resolve(
            project,
            &ritual,
            &fixture.config(true),
            &loaded_identity,
            AssociationRequest::Automatic,
            &mut unexpected_question,
        )
        .unwrap();
        assert_eq!(associated, Some(fixture.root_revision));
    }

    #[test]
    fn bound_associations_link_exact_matches_and_refuse_suppression_or_unclear_choices() {
        let fixture = Fixture::new();
        let (project, ritual) = project_path(&fixture);
        let config = fixture.config(true);
        let source_identity = identity(SOURCE);

        assert_eq!(
            resolve(
                project,
                &ritual,
                &config,
                &source_identity,
                AssociationRequest::Revision(fixture.root_revision),
                &mut unexpected_question,
            )
            .unwrap(),
            Some(fixture.root_revision)
        );
        let mismatch = resolve(
            project,
            &ritual,
            &config,
            &source_identity,
            AssociationRequest::Revision(RecordId::generate(RecordKind::RitualRevision)),
            &mut unexpected_question,
        )
        .unwrap_err();
        assert!(
            mismatch
                .to_string()
                .contains("does not match the unambiguous")
        );

        let suppression = resolve(
            project,
            &ritual,
            &config,
            &source_identity,
            AssociationRequest::Unlinked,
            &mut unexpected_question,
        )
        .unwrap_err();
        assert!(suppression.to_string().contains("cannot be suppressed"));

        fixture.add_matching_revision(BYTE_DIFFERENT_SOURCE);
        let ambiguous = fixture.config_without_default_bloodline();
        assert_eq!(
            resolve(
                project,
                &ritual,
                &ambiguous,
                &source_identity,
                AssociationRequest::Unlinked,
                &mut unexpected_question,
            )
            .unwrap(),
            None
        );
        let chooser_failure = resolve(
            project,
            &ritual,
            &ambiguous,
            &source_identity,
            AssociationRequest::Automatic,
            &mut unexpected_question,
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&chooser_failure),
            "ritual_revision_association_failed"
        );
    }

    #[test]
    fn noninteractive_awaken_pins_the_semantic_link_separately_from_exact_source() {
        use crate::content_substrate::open_content_substrate;
        use giwri_domain::{RecordKind, TreeEntryKind};
        use giwri_engine::{GraphInstanceRecord, recorded_family};
        use giwri_store::{DurabilityObservation, DurableRecordRegistry};

        let fixture = Fixture::new();
        let (project, ritual) = project_path(&fixture);
        std::fs::write(&ritual, BYTE_DIFFERENT_SOURCE).unwrap();
        let anchored = giwri_engine::ProjectAnchor::open(project).unwrap();
        let mut warnings = Vec::new();
        let (_, sound) = crate::awaken_command::run_anchored_with_association(
            &anchored,
            &ritual,
            &[],
            &[],
            true,
            &[],
            AssociationRequest::Automatic,
            &mut unexpected_question,
            None,
            &mut warnings,
        )
        .unwrap();
        assert!(sound);

        let observation = DurabilityObservation::unobserved();
        let (content, index) = open_content_substrate(project, &observation).unwrap();
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            observation,
            index.as_ref(),
        );
        let instances = recorded_family(
            content.as_ref(),
            &registry,
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode,
        )
        .unwrap();
        assert_eq!(instances.len(), 1);
        let instance = &instances[0];
        assert_eq!(instance.ritual_revision(), Some(fixture.root_revision));
        assert_eq!(
            instance.definition_text(),
            identity(BYTE_DIFFERENT_SOURCE).definition_text()
        );
        assert_ne!(
            instance.definition_text(),
            identity(SOURCE).definition_text(),
            "the associated revision's source bytes are not substituted for the loaded document"
        );
        assert!(matches!(
            instance.source(),
            giwri_engine::GraphInstanceSource::ProjectRelative {
                path,
                captured_kind: Some(TreeEntryKind::File),
                matches_loaded_text: Some(true),
                ..
            } if path.as_str() == "r.toml"
        ));
        assert_eq!(
            content.load(&instance.definition_text()).unwrap(),
            BYTE_DIFFERENT_SOURCE.as_bytes()
        );
        let instance_id = instance.id().to_string();
        drop(instances);
        drop(registry);
        drop(content);
        drop(index);

        let explanation = crate::why_execution_command::run(
            true,
            project,
            crate::why_execution_command::RecordedQuestion::GraphInstance,
            &instance_id,
        )
        .unwrap();
        let machine: serde_json::Value = serde_json::from_str(&explanation).unwrap();
        assert_eq!(
            machine["payload"]["ritual_revision"],
            fixture.root_revision.to_string()
        );
        assert_eq!(
            machine["payload"]["definition_text"]["content"],
            BYTE_DIFFERENT_SOURCE
        );
        let human = crate::why_execution_command::run(
            false,
            project,
            crate::why_execution_command::RecordedQuestion::GraphInstance,
            &instance_id,
        )
        .unwrap();
        assert!(human.contains("semantic history association:"), "{human}");
    }

    #[test]
    fn the_configured_unique_scion_disambiguates_equivalent_revision_observations() {
        let fixture = Fixture::new();
        let duplicate = fixture.add_matching_revision(BYTE_DIFFERENT_SOURCE);
        assert_ne!(duplicate, fixture.root_revision);
        let (project, ritual) = project_path(&fixture);

        assert_eq!(
            resolve(
                project,
                &ritual,
                &fixture.config(true),
                &identity(SOURCE),
                AssociationRequest::Automatic,
                &mut unexpected_question,
            )
            .unwrap(),
            Some(fixture.root_revision)
        );
    }

    #[test]
    fn an_unselected_configured_bloodline_does_not_suppress_ambiguity_clarification() {
        let fixture = Fixture::new();
        let duplicate = fixture.add_matching_revision(BYTE_DIFFERENT_SOURCE);
        let empty_bloodline = BloodlineId::generate();
        {
            let mut store = LoreStore::open(fixture.directory.path()).unwrap();
            store
                .admit(&HistoryRecord::Bloodline(Bloodline::new(
                    empty_bloodline,
                    GrimoireId::adopt("fixture", fixture.grimoire).unwrap(),
                    HistoryName::new("fixture", "unselected").unwrap(),
                    crate::provenance::invocation_authority(fixture.project_id),
                )))
                .unwrap();
        }
        write_manifest(
            &fixture.directory,
            fixture.project_id,
            Some(fixture.grimoire),
            Some(empty_bloodline.as_record_id()),
        );
        let config = ProjectConfig::parse(
            &std::fs::read_to_string(fixture.directory.path().join("giwri.toml")).unwrap(),
        )
        .unwrap();
        let (project, ritual) = project_path(&fixture);
        let selected = resolve(
            project,
            &ritual,
            &config,
            &identity(SOURCE),
            AssociationRequest::Automatic,
            &mut |question| {
                assert!(matches!(
                    question,
                    AssociationQuestion::AmbiguousMatches { candidates, .. }
                        if candidates.len() == 2
                            && candidates.contains(&fixture.root_revision)
                            && candidates.contains(&duplicate)
                ));
                Ok(AssociationAnswer::Revision(fixture.root_revision))
            },
        )
        .unwrap();

        assert_eq!(selected, Some(fixture.root_revision));
    }

    #[test]
    fn unresolved_equivalent_matches_prompt_for_a_revision_or_unlinked_choice() {
        let fixture = Fixture::new();
        let duplicate = fixture.add_matching_revision(BYTE_DIFFERENT_SOURCE);
        let (project, ritual) = project_path(&fixture);
        let config = fixture.config_without_default_bloodline();
        let observed = std::cell::RefCell::new(None);
        let chosen = resolve(
            project,
            &ritual,
            &config,
            &identity(SOURCE),
            AssociationRequest::Automatic,
            &mut |question| {
                *observed.borrow_mut() = Some(question.clone());
                Ok(AssociationAnswer::Revision(duplicate))
            },
        )
        .unwrap();
        assert_eq!(chosen, Some(duplicate));
        assert!(matches!(
            observed.into_inner(),
            Some(AssociationQuestion::AmbiguousMatches { candidates, .. })
                if candidates.len() == 2
                    && candidates.contains(&fixture.root_revision)
                    && candidates.contains(&duplicate)
        ));

        assert_eq!(
            resolve(
                project,
                &ritual,
                &config,
                &identity(SOURCE),
                AssociationRequest::Automatic,
                &mut |_| Ok(AssociationAnswer::Unlinked),
            )
            .unwrap(),
            None
        );
    }

    #[test]
    fn no_binding_and_no_match_require_a_choice_and_can_be_cancelled() {
        let fixture = Fixture::new();
        let (project, ritual) = project_path(&fixture);
        let source_identity = identity(SOURCE);
        let no_binding = fixture.config(false);

        let no_binding_result = resolve(
            project,
            &ritual,
            &no_binding,
            &source_identity,
            AssociationRequest::Automatic,
            &mut |question| {
                assert_eq!(question, &AssociationQuestion::NoBinding);
                Ok(AssociationAnswer::ChoiceRequired(
                    "pass --unlinked".to_owned(),
                ))
            },
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&no_binding_result),
            "ritual_revision_association_choice_required"
        );

        let unmatched_config = fixture.config(true);
        let unmatched_identity = identity(OTHER_SOURCE);
        let no_match = resolve(
            project,
            &ritual,
            &unmatched_config,
            &unmatched_identity,
            AssociationRequest::Automatic,
            &mut |question| {
                assert!(matches!(
                    question,
                    AssociationQuestion::NoMatchingRevision { .. }
                ));
                Ok(AssociationAnswer::Cancel)
            },
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&no_match),
            "ritual_revision_association_cancelled"
        );

        let choice_required = resolve(
            project,
            &ritual,
            &unmatched_config,
            &unmatched_identity,
            AssociationRequest::Automatic,
            &mut |_| {
                Ok(AssociationAnswer::ChoiceRequired(
                    "pass --unlinked or select a revision".to_owned(),
                ))
            },
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&choice_required),
            "ritual_revision_association_choice_required"
        );
    }

    #[test]
    fn explicit_associations_must_be_matching_revisions_in_the_bound_grimoire() {
        let fixture = Fixture::new();
        let (project, ritual) = project_path(&fixture);
        let config = fixture.config(true);
        let other_store = {
            let mut store = LoreStore::open(project).unwrap();
            store
                .track(
                    &crate::provenance::invocation_authority(fixture.project_id),
                    &Name::new("other").unwrap(),
                    "other.toml",
                    SOURCE,
                )
                .unwrap()
                .root_revision
                .id()
                .as_record_id()
        };

        for invalid in [
            RecordId::generate(RecordKind::Grimoire),
            RecordId::generate(RecordKind::RitualRevision),
            other_store,
        ] {
            let error = resolve(
                project,
                &ritual,
                &config,
                &identity(OTHER_SOURCE),
                AssociationRequest::Revision(invalid),
                &mut unexpected_question,
            )
            .unwrap_err();
            assert_eq!(
                crate::error_code::code(&error),
                "ritual_revision_association_failed"
            );
        }

        let error = resolve(
            project,
            &ritual,
            &config,
            &identity(OTHER_SOURCE),
            AssociationRequest::Revision(fixture.root_revision),
            &mut unexpected_question,
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "ritual_revision_association_failed"
        );
    }

    #[test]
    fn an_invalid_bound_history_cannot_be_bypassed_with_an_unlinked_answer() {
        let fixture = Fixture::new();
        let (project, ritual) = project_path(&fixture);
        let invalid_grimoire = RecordId::generate(RecordKind::Grimoire);
        let config = {
            write_manifest(
                &fixture.directory,
                fixture.project_id,
                Some(invalid_grimoire),
                None,
            );
            ProjectConfig::parse(
                &std::fs::read_to_string(fixture.directory.path().join("giwri.toml")).unwrap(),
            )
            .unwrap()
        };

        let error = resolve(
            project,
            &ritual,
            &config,
            &identity(SOURCE),
            AssociationRequest::Unlinked,
            &mut unexpected_question,
        )
        .unwrap_err();
        assert_ne!(
            crate::error_code::code(&error),
            "history_association_choice_required"
        );
    }

    #[test]
    fn unverifiable_bound_revision_cannot_be_automatically_associated_or_bypassed() {
        let fixture = Fixture::new();
        let (project, ritual) = project_path(&fixture);
        let source_identity = identity(SOURCE);
        let mut store = LoreStore::open(project).unwrap();
        let forged = RitualRevision::new(
            RitualRevisionId::generate(),
            GrimoireId::adopt("fixture", fixture.grimoire).unwrap(),
            Ancestry::Unresolved,
            source_identity.definition_text(),
            NormalizedDomains::new(
                "forged revision",
                ContentDigest::compute(DigestDomain::NormalizedDefinition, b"not the Ritual"),
                source_identity.normalized_fault_overlay(),
                source_identity.normalized_run_metadata(),
            )
            .unwrap(),
            SchemaVersion::new("0.5.0").unwrap(),
            crate::provenance::invocation_authority(fixture.project_id),
            None,
            None,
        )
        .unwrap();
        store.admit(&HistoryRecord::RitualRevision(forged)).unwrap();
        drop(store);

        let error = resolve(
            project,
            &ritual,
            &fixture.config(true),
            &source_identity,
            AssociationRequest::Automatic,
            &mut unexpected_question,
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "ritual_revision_association_failed"
        );
        assert!(error.to_string().contains("failed verification"));

        let error = resolve(
            project,
            &ritual,
            &fixture.config(true),
            &source_identity,
            AssociationRequest::Unlinked,
            &mut unexpected_question,
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "ritual_revision_association_failed"
        );
        assert!(error.to_string().contains("failed verification"));
    }
}
