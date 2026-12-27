//! `giwri publish <content-ref> --to <path> [--mode {safe|merge|force}]
//! [--base <content-ref>]`: Publish of an already-preserved immutable file or
//! tree to an external mutable filesystem.
//!
//! Operator references may be the concise 64-hex form or a canonical digest.
//! Resolution verifies immutable storage and repairs the rebuildable content
//! index before the authoritative `PublishAttempt` registry is opened.
//!
//! The default is unchanged and always will be: `safe` creates what is absent
//! and refuses every collision. The two displacing modes are opt-in by name,
//! and `--base` means one thing in each of them — in `merge` it is the common
//! ancestor the three-way resolution runs against and is required, and in
//! `force` it is the *deletion authority* and is optional, because force
//! without a base deletes nothing at all.

use crate::cli_error::GiwriError;
use crate::content_substrate::open_content_substrate_anchored;
use crate::exec_error::{ExecError, ExecErrorKind};
use crate::provenance::invocation_authority;
use crate::publish_transition::PublishTransition;
use giwri_domain::ContentRef;
use giwri_engine::{
    Displacement, MaterializationCache, ProjectAnchor, PublicationMode, PublishAttemptOutcome,
    PublishFailure, publish_force, publish_merge, publish_safe, publish_safe_file,
};
use giwri_store::{ContentKind, DurabilityObservation, DurableRecordRegistry, resolve_content_ref};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The `--json` payload of a `publish` invocation, whichever outcome it reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishPayload {
    pub outcome: String,
    pub collisions: Vec<String>,
    pub refusal: Option<String>,
    /// What the attempt did to the destination, spelled as every surface
    /// spells it. Flattened, so the payload's own members are unchanged.
    #[serde(flatten)]
    pub transition: PublishTransition,
}

fn attempt_payload(attempt: &giwri_engine::PublishAttempt) -> PublishPayload {
    let outcome = attempt.outcome();
    PublishPayload {
        outcome: outcome.keyword().to_owned(),
        collisions: outcome
            .collisions()
            .iter()
            .map(ToString::to_string)
            .collect(),
        refusal: outcome.refusal().map(ToString::to_string),
        transition: PublishTransition::of(attempt),
    }
}

/// The one-line human rendering of one attempt's outcome.
///
/// Matched on the typed outcome rather than on the keyword it records as. The
/// keyword still travels in the payload, because that is the machine surface;
/// what it may not do is decide the rendering, because a keyword match needs a
/// fallback arm and a fallback arm is where a newly added outcome silently
/// becomes whatever the fallback says. Here a new variant stops the build.
fn summary_line(outcome: &PublishAttemptOutcome, payload: &PublishPayload) -> String {
    let refusal = || payload.refusal.clone().unwrap_or_default();
    match outcome {
        PublishAttemptOutcome::Created { .. } => format!(
            "published: created {} path(s)",
            payload.transition.created.len()
        ),
        PublishAttemptOutcome::RefusedCollision { .. } => format!(
            "refused: {} collision(s):\n{}",
            payload.collisions.len(),
            indented(&payload.collisions)
        ),
        PublishAttemptOutcome::Applied { .. } => format!(
            "published: created {}, replaced {}, removed {} path(s){}",
            payload.transition.created.len(),
            payload.transition.replaced.len(),
            payload.transition.removed.len(),
            preserved_note(payload)
        ),
        PublishAttemptOutcome::MergeConflicted { .. } => format!(
            "conflicted: {} path(s) neither side can settle, and the destination was not \
             touched:\n{}",
            payload.transition.conflicts.len(),
            indented(&payload.transition.conflicts)
        ),
        PublishAttemptOutcome::Reverted { .. } => format!(
            "reverted: the destination holds exactly what it held before, and nothing was \
             published: {}",
            refusal()
        ),
        PublishAttemptOutcome::Ambiguous { .. } => format!(
            "ambiguous: {}{}{}\nNothing is retried automatically. The destination's prior state \
             is recoverable by publishing the preserved pre-state back{}.",
            refusal(),
            listed("Also unestablished", &payload.transition.unresolved),
            listed(
                "Still intact beside their paths under a staging name",
                &payload.transition.displaced
            ),
            preserved_note(payload)
        ),
        PublishAttemptOutcome::Partial { .. } => format!(
            "partial after {} path(s): {}",
            payload.transition.created.len(),
            refusal()
        ),
    }
}

/// One optional titled block of paths, or nothing at all when there are none.
fn listed(title: &str, entries: &[String]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    format!("\n{title}:\n{}", indented(entries))
}

/// The recoverable pre-state, named where a reader needs it and nowhere else.
fn preserved_note(payload: &PublishPayload) -> String {
    payload
        .transition
        .preserved_pre_state
        .as_ref()
        .map(|tree| format!("; the prior destination state is preserved as {tree}"))
        .unwrap_or_default()
}

fn indented(lines: &[String]) -> String {
    lines
        .iter()
        .map(|line| format!("  {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn publish_failure(location: &str, error: PublishFailure) -> GiwriError {
    let kind = match error {
        PublishFailure::Source(error) => ExecErrorKind::PublishSource(error.to_string()),
        PublishFailure::SourceKind { .. } => {
            ExecErrorKind::UnpublishableContentKind(error.to_string())
        }
        PublishFailure::Destination(error) => ExecErrorKind::PublishDestination(error.to_string()),
        PublishFailure::Encoding(error) => ExecErrorKind::PublishEncoding(error.to_string()),
        PublishFailure::Storage(error) => ExecErrorKind::PublishStorage(error.to_string()),
        // Reported under its own code, because it is the one refusal whose
        // destination is not the way the operator left it: the attempt applied
        // and only the record of it did not, and a Publish never undoes what it
        // created.
        PublishFailure::Unrecorded { .. } => ExecErrorKind::PublishUnrecorded(error.to_string()),
        // Unreachable through this command — `Requested::read` refuses a merge
        // with no base before anything is resolved — and stated anyway, because
        // a library refusal this command cannot produce is still a library
        // refusal an operator must be able to read.
        PublishFailure::MissingBase => ExecErrorKind::PublishModeUsage(error.to_string()),
    };
    GiwriError::from(ExecError::new(location.to_owned(), kind))
}

/// The two shapes safe Publish applies, decided once at dispatch so no later
/// arm has to claim impossibility.
enum Publishable {
    Tree,
    File,
}

/// Whether an attempt completed its publication.
///
/// Two outcomes do: `Created`, which is safe publication having brought the
/// whole source into existence, and `Applied`, which is a displacing mode
/// having established its whole transition. Every other outcome — a refused
/// collision, an unsettled merge, a reverted or ambiguous apply, a partial
/// creation — left the destination somewhere other than where the caller asked
/// for it, and this is the CLI's exit status.
///
/// Matched on the enum while it is still in scope, so a variant rename or
/// restructure breaks this check at compile time instead of letting a stringly
/// comparison drift from the keyword rendering.
fn is_sound(outcome: &PublishAttemptOutcome) -> bool {
    matches!(
        outcome,
        PublishAttemptOutcome::Created { .. } | PublishAttemptOutcome::Applied { .. }
    )
}

/// The publication mode and the operand that goes with it, once the flag
/// combination has been read as one of the three things it can mean.
///
/// Reading it once, here, is what keeps every later step unable to be asked a
/// question the flags never answered — a merge with no base, or a base handed
/// to a mode that has nothing to reconcile against.
enum Requested {
    Safe,
    Merge(String),
    Force(Option<String>),
}

impl Requested {
    /// The mode `mode` and `base` together name.
    ///
    /// # Errors
    ///
    /// Returns [`ExecErrorKind::PublishModeUsage`] for a `--base` given to
    /// `safe`, which has nothing to reconcile against and nothing to delete,
    /// and for a `merge` with no base: the common ancestor is never inferred,
    /// because a merge run against a guessed base is a merge nobody authorized.
    fn read(mode: PublicationMode, base: Option<&str>) -> Result<Self, GiwriError> {
        let usage = |message: &str| {
            GiwriError::from(ExecError::new(
                "--mode",
                ExecErrorKind::PublishModeUsage(message.to_owned()),
            ))
        };
        match (mode, base) {
            (PublicationMode::Safe, None) => Ok(Self::Safe),
            (PublicationMode::Safe, Some(_)) => Err(usage(
                "safe Publish creates what is absent and refuses every collision, so it has \
                 nothing to reconcile against and nothing to delete: '--base' means nothing here",
            )),
            (PublicationMode::Merge, None) => Err(usage(
                "merge Publish reconciles three states and the common one is never inferred: \
                 pass '--base <content-ref>'",
            )),
            (PublicationMode::Merge, Some(base)) => Ok(Self::Merge(base.to_owned())),
            (PublicationMode::Force, base) => Ok(Self::Force(base.map(ToOwned::to_owned))),
        }
    }
}

/// Performs the one publication `requested` and `publishable` together name.
///
/// The dispatch is a total match over the two decisions already made, so no arm
/// here has to claim a combination is impossible.
///
/// # Errors
///
/// Whatever the publication itself refuses with.
fn apply<P, R>(
    requested: &Requested,
    publishable: Publishable,
    displacement: Displacement<'_>,
    anchored: &ProjectAnchor,
    project: giwri_domain::ProjectId,
    content: &giwri_store::ContentStore<P>,
    registry: &R,
) -> Result<giwri_engine::PublishOutcome, PublishFailure>
where
    P: giwri_store::PhysicalObjectStore,
    R: giwri_store::RecordRegistry,
{
    // The cache is engine-private state beneath the project, so it is taken
    // from the held root rather than from the displacement's pathname.
    let cache = MaterializationCache::under_anchored(anchored);
    match (requested, publishable) {
        (Requested::Safe, Publishable::Tree) => publish_safe(
            displacement.source_tree,
            displacement.destination,
            invocation_authority(project),
            content,
            &cache,
            registry,
        ),
        (Requested::Safe, Publishable::File) => publish_safe_file(
            *displacement.source_tree,
            displacement.destination,
            invocation_authority(project),
            content,
            registry,
        ),
        (Requested::Merge(_), _) => publish_merge(
            displacement,
            invocation_authority(project),
            content,
            &cache,
            registry,
        ),
        (Requested::Force(_), _) => publish_force(
            displacement,
            invocation_authority(project),
            content,
            &cache,
            registry,
        ),
    }
}

/// Runs `giwri publish <content-ref> --to <destination>` and returns the rendered
/// report plus whether it reflects a successful completion.
///
/// # Errors
///
/// Returns [`GiwriError`] when `content_ref` or `base` is malformed, cannot be
/// resolved to verified immutable content, names a kind the requested mode does
/// not publish, when the flag combination names no mode, or when the Publish
/// attempt fails before reaching any outcome.
///
/// # The pathname form, and why it is a test seam
///
/// The command surface no longer calls this. A project is resolved *and held*
/// once, at dispatch, and the anchor is what every stage receives — so a second
/// entry point taking a pathname would be a second resolution of the name the
/// anchor exists to settle. What it is still good for is a test that starts
/// from a fixture directory rather than from a parsed command line: it opens
/// the anchor the same way dispatch does and delegates, so the behaviour under
/// test is the behaviour that ships.
#[cfg(test)]
pub fn run(
    json: bool,
    project_root: &Path,
    content_ref: &str,
    destination: &Path,
    mode: PublicationMode,
    base: Option<&str>,
) -> Result<(String, bool), GiwriError> {
    run_anchored(
        json,
        &crate::project_resolution::anchor_project(project_root)?,
        content_ref,
        destination,
        mode,
        base,
    )
}

/// The same publication, against a project the caller already holds.
///
/// Only the project side moves. `destination` is an external mutable location
/// the operator named and may sit anywhere — that is what publishing *is* — so
/// it stays the pathname it was given. What is anchored is everything on the
/// project's side of the crossing: the substrate the immutable source is read
/// from and the record is written to, and the materialization cache the
/// transition stages through.
///
/// The `project_root` the displacement carries stays the operator's own
/// pathname deliberately. Its job there is to name the engine-private root a
/// destination may not overlap, and that comparison is against a destination
/// spelled the ordinary way; answering it with a descriptor pathname would
/// compare two names that cannot be compared and would quietly stop refusing.
///
/// # Errors
///
/// As [`run`].
pub(crate) fn run_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    content_ref: &str,
    destination: &Path,
    mode: PublicationMode,
    base: Option<&str>,
) -> Result<(String, bool), GiwriError> {
    let project_root = anchored.path();
    let requested = Requested::read(mode, base)?;
    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate_anchored(anchored, &observation)?;

    let resolve = |operand: &'static str, reference: &str| -> Result<_, GiwriError> {
        let parsed: ContentRef =
            reference
                .parse()
                .map_err(|error: giwri_domain::DigestError| {
                    GiwriError::from(ExecError::new(
                        operand,
                        ExecErrorKind::MalformedContentRef {
                            operand,
                            message: error.to_string(),
                        },
                    ))
                })?;
        resolve_content_ref(content.as_ref(), index.as_ref(), parsed).map_err(|error| {
            GiwriError::from(ExecError::new(
                reference,
                ExecErrorKind::PublishSource(error.to_string()),
            ))
        })
    };

    let descriptor = resolve("<content-ref>", content_ref)?;

    // Dispatch is decided before the authoritative registry opens: the two
    // publishable shapes are the only values that survive the decision, and a
    // kind that is neither is refused here, truthfully named, with the
    // destination untouched.
    let publishable = match descriptor.kind() {
        ContentKind::Tree => Publishable::Tree,
        ContentKind::File => Publishable::File,
        kind @ (ContentKind::Record | ContentKind::Other) => {
            return Err(GiwriError::from(ExecError::new(
                content_ref,
                ExecErrorKind::UnpublishableContentKind(format!(
                    "'{content_ref}' resolved to {kind} content"
                )),
            )));
        }
    };

    // A displacing mode reaches a *tree* at the destination: it plans over a
    // path-keyed projection, and a bare file value carries no paths to plan
    // over. Refused here, before the registry opens and before the destination
    // is inspected, naming what would have to be published instead.
    if !matches!(requested, Requested::Safe) && matches!(publishable, Publishable::File) {
        return Err(GiwriError::from(ExecError::new(
            content_ref,
            ExecErrorKind::UnpublishableContentKind(format!(
                "'{content_ref}' resolved to file content and {mode} Publish applies one \
                 immutable tree over a destination directory"
            )),
        )));
    }

    let based = match &requested {
        Requested::Safe => None,
        Requested::Merge(base) => Some(resolve("--base", base)?.digest()),
        Requested::Force(base) => base
            .as_deref()
            .map(|base| resolve("--base", base))
            .transpose()?
            .map(|descriptor| descriptor.digest()),
    };

    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let source = descriptor.digest();
    // Read once, through the anchor that is already held, exactly as every
    // other project-anchored stage reads it. Reading `giwri.toml` again at
    // each construction site would be a second resolution of one name.
    let config = crate::project_resolution::read_anchored_project(anchored)?;
    let outcome = apply(
        &requested,
        publishable,
        Displacement {
            source_tree: &source,
            base: based.as_ref(),
            destination,
            project_root,
        },
        anchored,
        config.project.id,
        content.as_ref(),
        &registry,
    )
    .map_err(|error| publish_failure(&destination.display().to_string(), error))?;

    let rendered_payload = attempt_payload(outcome.record());
    let reached = outcome.outcome().clone();
    let sound = is_sound(outcome.outcome());
    Ok((
        crate::execute::render_success(json, Vec::new(), rendered_payload.clone(), |_| {
            summary_line(&reached, &rendered_payload)
        }),
        sound,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::{ContentDigest, DigestDomain};
    use giwri_engine::capture;
    use giwri_grammar::ProjectConfig;
    use giwri_store::{ContentStore, LocalObjectStore, render_content_id};
    use std::fs;
    use std::sync::Arc;
    use tempfile::TempDir;

    fn captured_tree(project_root: &Path) -> ContentDigest {
        let observation = DurabilityObservation::unobserved();
        let content = Arc::new(ContentStore::observed_by(
            LocalObjectStore::observed_by(project_root, observation.clone()).unwrap(),
            observation.clone(),
        ));
        let registry =
            DurableRecordRegistry::observed_by(project_root, content.clone(), observation).unwrap();
        let config =
            ProjectConfig::parse(concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"blocker\", \"canonical.txt\", \"file.txt\", \"mine.txt\", \"must-not-exist\", \"nested\", \"other.txt\", \"out\", \"round.json\"]\n")).unwrap();
        let outcome = capture(
            project_root,
            &config,
            giwri_grammar::UnmappedPolicy::Warn,
            invocation_authority(config.project.id),
            content.as_ref(),
            &registry,
        )
        .unwrap();
        outcome.tree()
    }

    /// Unwraps the `MachineEnvelope` a `--json` invocation rendered down to
    /// its own `PublishPayload`, the way every `--json` assertion below wants
    /// it.
    fn payload_of(rendered: &str) -> PublishPayload {
        let envelope: serde_json::Value = serde_json::from_str(rendered).unwrap();
        serde_json::from_value(envelope["payload"].clone()).unwrap()
    }

    fn preserved_file(project_root: &Path, bytes: &[u8]) -> ContentDigest {
        let content = ContentStore::new(LocalObjectStore::create(project_root).unwrap());
        content
            .preserve(DigestDomain::FileContent, bytes)
            .unwrap()
            .digest()
    }

    #[test]
    fn every_tree_publish_failure_kind_maps_to_a_stable_exec_error_kind() {
        let source = PublishFailure::Source(giwri_store::StoreError::new(
            "somewhere",
            giwri_store::StoreErrorKind::MissingContent,
        ));
        let error = publish_failure("dest", source);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner) if matches!(inner.kind(), ExecErrorKind::PublishSource(_))
        ));

        let encoding = PublishFailure::Encoding(
            giwri_domain::AuthorityEnvelopeError::UnencodableTimestamp(i64::MAX),
        );
        let error = publish_failure("dest", encoding);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner) if matches!(inner.kind(), ExecErrorKind::PublishEncoding(_))
        ));

        let storage = PublishFailure::Storage(giwri_store::StoreError::new(
            "somewhere",
            giwri_store::StoreErrorKind::MissingContent,
        ));
        let error = publish_failure("dest", storage);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner) if matches!(inner.kind(), ExecErrorKind::PublishStorage(_))
        ));

        let wrong_kind = PublishFailure::SourceKind {
            source: ContentDigest::compute(DigestDomain::Tree, b"a tree"),
            needed: DigestDomain::FileContent,
        };
        let error = publish_failure("dest", wrong_kind);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner)
                if matches!(inner.kind(), ExecErrorKind::UnpublishableContentKind(_))
        ));

        // The one refusal whose destination is not the way the operator left
        // it: the attempt applied and only the record of it did not, and safe
        // Publish never undoes what it created. It gets its own code so an
        // operator does not read it as "nothing happened" and go looking for an
        // untouched destination.
        let unrecorded = PublishFailure::Unrecorded {
            outcome: Box::new(giwri_engine::PublishAttemptOutcome::Created {
                created: vec![std::path::PathBuf::from("dest/README.md")],
            }),
            reason: Box::new(PublishFailure::Storage(giwri_store::StoreError::new(
                "somewhere",
                giwri_store::StoreErrorKind::MissingContent,
            ))),
        };
        let error = publish_failure("dest", unrecorded);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner)
                if matches!(inner.kind(), ExecErrorKind::PublishUnrecorded(_))
        ));
        assert!(
            error.to_string().contains("could not be recorded"),
            "{error}"
        );
    }

    /// A manifest the current schema accepts.
    ///
    /// A fixture project root is an initialized project because a real one
    /// always is: project resolution finds a root *by* its `giwri.toml`, and
    /// Publish reads the project's own configuration through the anchor it
    /// already holds, exactly as every other project-anchored stage does.
    const MANIFEST: &str = concat!(
        giwri_grammar::schema_line!(),
        "[project]\n",
        "id = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
        // Every top-level name this module's fixture roots build. An include
        // entry naming nothing on a given root is inert, so one grant serves
        // every root here; none of these tests is about the boundary.
        "[capture]\ninclude = [\"blocker\", \"canonical.txt\", \"file.txt\", \"mine.txt\", ",
        "\"must-not-exist\", \"nested\", \"other.txt\", \"out\", \"round.json\"]\n"
    );

    /// An initialized project root with nothing else in it.
    fn project_root() -> TempDir {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("giwri.toml"), MANIFEST).unwrap();
        directory
    }

    /// A project whose engine root exists, holding one file, and the tree it
    /// captures — the operands every displacing-mode test here is about.
    fn published(bytes: &str) -> (TempDir, ContentDigest) {
        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), MANIFEST).unwrap();
        fs::write(source.path().join("file.txt"), bytes).unwrap();
        let tree = captured_tree(source.path());
        (source, tree)
    }

    /// The flag combinations no publication mode admits, refused before
    /// anything is resolved and before the destination is inspected.
    #[test]
    fn a_flag_combination_no_mode_admits_is_refused_before_anything_is_resolved() {
        let (source, tree) = published("hello\n");
        let destination = TempDir::new().unwrap();
        let target = destination.path().join("out");

        for (mode, base, expected) in [
            (
                PublicationMode::Safe,
                Some("ab"),
                "nothing to reconcile against",
            ),
            (PublicationMode::Merge, None, "pass '--base <content-ref>'"),
        ] {
            let error = run(false, source.path(), &tree.to_string(), &target, mode, base)
                .expect_err("the combination names no mode");
            assert_eq!(crate::error_code::code(&error), "publish_mode_usage");
            assert!(error.to_string().contains(expected), "{error}");
        }
        assert!(!target.exists(), "the destination was never reached");
    }

    /// A displacing mode plans over a path-keyed projection, and a bare file
    /// value carries no paths to plan over. Refused by name, before the
    /// registry opens and before the destination is inspected.
    #[test]
    fn a_bare_file_value_is_refused_by_a_displacing_mode_naming_what_it_needs() {
        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), MANIFEST).unwrap();
        let file = preserved_file(source.path(), b"just bytes\n");
        let destination = TempDir::new().unwrap();

        let error = run(
            false,
            source.path(),
            &file.to_string(),
            destination.path(),
            PublicationMode::Force,
            None,
        )
        .expect_err("force applies one immutable tree");
        assert_eq!(
            crate::error_code::code(&error),
            "unpublishable_content_kind"
        );
        assert!(
            error
                .to_string()
                .contains("force Publish applies one immutable tree"),
            "{error}"
        );
    }

    /// A base that does not resolve is refused the same way the source is, and
    /// with the same code: it is the same question asked of a second operand.
    #[test]
    fn a_base_that_does_not_resolve_is_refused_before_the_destination() {
        let (source, tree) = published("hello\n");
        let destination = TempDir::new().unwrap();

        let error = run(
            false,
            source.path(),
            &tree.to_string(),
            destination.path(),
            PublicationMode::Merge,
            Some("not-a-content-ref!"),
        )
        .expect_err("the base names nothing");
        assert_eq!(crate::error_code::code(&error), "malformed_content_ref");
        assert!(
            error.to_string().contains("--base"),
            "the message should name the operand that failed to parse, not the \
             positional content-ref: {error}"
        );

        let error = run(
            false,
            source.path(),
            &tree.to_string(),
            destination.path(),
            PublicationMode::Force,
            Some("not-a-content-ref!"),
        )
        .expect_err("a force base is resolved before touching the destination");
        assert_eq!(crate::error_code::code(&error), "malformed_content_ref");
        assert!(error.to_string().contains("--base"), "{error}");
    }

    /// Force reports what it created, replaced and removed, names the preserved
    /// pre-state a reader would need to undo it, and exits successful.
    #[test]
    fn force_reports_what_it_did_and_names_the_state_that_undoes_it() {
        let (source, tree) = published("published\n");
        let destination = TempDir::new().unwrap();
        fs::write(destination.path().join("file.txt"), "local\n").unwrap();
        fs::write(destination.path().join("mine.txt"), "disjoint\n").unwrap();

        let (rendered, sound) = run(
            false,
            source.path(),
            &tree.to_string(),
            destination.path(),
            PublicationMode::Force,
            None,
        )
        .unwrap();
        assert!(sound, "{rendered}");
        assert!(
            rendered.starts_with("published: created 1, replaced 1, removed 0 path(s)"),
            "{rendered}"
        );
        assert!(
            rendered.contains("the prior destination state is preserved as tree:"),
            "the report names what undoes it: {rendered}"
        );
        assert_eq!(
            fs::read(destination.path().join("file.txt")).unwrap(),
            b"published\n"
        );
        assert_eq!(
            fs::read(destination.path().join("mine.txt")).unwrap(),
            b"disjoint\n",
            "and a destination-only file is not in the transition"
        );
    }

    /// Force with an explicit base is the only way to reach the operator's
    /// deletion authority, and the report says what it removed.
    #[test]
    fn force_with_a_base_reports_the_managed_path_it_removed() {
        let (source, base) = published("base\n");
        fs::remove_file(source.path().join("file.txt")).unwrap();
        fs::write(source.path().join("other.txt"), "target\n").unwrap();
        let target = captured_tree(source.path());

        let destination = TempDir::new().unwrap();
        fs::write(destination.path().join("file.txt"), "base\n").unwrap();
        fs::write(destination.path().join("mine.txt"), "disjoint\n").unwrap();

        let (rendered, sound) = run(
            true,
            source.path(),
            &target.to_string(),
            destination.path(),
            PublicationMode::Force,
            Some(&base.to_string()),
        )
        .unwrap();
        assert!(sound, "{rendered}");
        let payload = payload_of(&rendered);
        assert_eq!(payload.outcome, "applied");
        assert_eq!(payload.transition.removed.len(), 1, "{payload:?}");
        assert!(
            payload.transition.removed[0].ends_with("file.txt"),
            "{payload:?}"
        );
        assert!(
            !payload.transition.is_silent(),
            "a force that applied states its transition: {payload:?}"
        );
        assert!(!destination.path().join("file.txt").exists());
        assert!(
            destination.path().join("mine.txt").exists(),
            "a destination-only file is outside the managed transition"
        );
    }

    /// A merge conflict is an unsound outcome: the destination is untouched,
    /// the conflicting paths are listed, and the exit is a failure.
    #[test]
    fn a_merge_conflict_reports_every_path_and_exits_unsound() {
        let (source, base) = published("base\n");
        fs::write(source.path().join("file.txt"), "target\n").unwrap();
        let target = captured_tree(source.path());

        let destination = TempDir::new().unwrap();
        fs::write(destination.path().join("file.txt"), "local\n").unwrap();

        let (rendered, sound) = run(
            true,
            source.path(),
            &target.to_string(),
            destination.path(),
            PublicationMode::Merge,
            Some(&base.to_string()),
        )
        .unwrap();
        assert!(!sound, "{rendered}");
        let payload = payload_of(&rendered);
        assert_eq!(payload.outcome, "merge_conflicted");
        assert_eq!(payload.transition.conflicts.len(), 1);
        assert!(
            payload.transition.conflicts[0].starts_with("file.txt:"),
            "{payload:?}"
        );
        assert!(payload.transition.preserved_pre_state.is_some());
        assert!(payload.transition.merged_result.is_none());
        assert_eq!(
            fs::read(destination.path().join("file.txt")).unwrap(),
            b"local\n",
            "a conflict mutates nothing"
        );

        // And the human rendering says the same thing.
        let (human, _) = run(
            false,
            source.path(),
            &target.to_string(),
            destination.path(),
            PublicationMode::Merge,
            Some(&base.to_string()),
        )
        .unwrap();
        assert!(human.starts_with("conflicted: 1 path(s)"), "{human}");
        assert!(human.contains("the destination was not touched"), "{human}");
    }

    /// A merge that resolves records `R18` and reports it, and a destination
    /// that only the target moved takes the target's state.
    #[test]
    fn a_resolved_merge_records_and_reports_the_merged_tree() {
        let (source, base) = published("base\n");
        fs::write(source.path().join("file.txt"), "target\n").unwrap();
        let target = captured_tree(source.path());

        let destination = TempDir::new().unwrap();
        fs::write(destination.path().join("file.txt"), "base\n").unwrap();

        let (rendered, sound) = run(
            true,
            source.path(),
            &target.to_string(),
            destination.path(),
            PublicationMode::Merge,
            Some(&base.to_string()),
        )
        .unwrap();
        assert!(sound, "{rendered}");
        let payload = payload_of(&rendered);
        assert_eq!(payload.outcome, "applied");
        assert_eq!(payload.transition.replaced.len(), 1);
        assert!(payload.transition.merged_result.is_some(), "{payload:?}");
        assert!(
            !payload.transition.is_silent(),
            "a merge that applied states its transition: {payload:?}"
        );
        assert_eq!(
            fs::read(destination.path().join("file.txt")).unwrap(),
            b"target\n"
        );
    }

    /// The project publishes back into its own root: the target's change lands
    /// beside a file no operand names, and force is still refused there.
    #[test]
    fn a_merge_puts_a_result_back_into_the_project_root() {
        let (source, base) = published("base\n");
        fs::write(source.path().join("file.txt"), "target\n").unwrap();
        let target = captured_tree(source.path());
        fs::write(source.path().join("file.txt"), "base\n").unwrap();
        fs::write(source.path().join(".env"), "SECRET=1\n").unwrap();
        let into_root = |mode| {
            run(
                true,
                source.path(),
                &target.to_string(),
                source.path(),
                mode,
                Some(&base.to_string()),
            )
        };

        let refused = into_root(PublicationMode::Force).unwrap_err();
        assert!(
            refused.to_string().contains("engine-private root"),
            "{refused}"
        );
        let (rendered, sound) = into_root(PublicationMode::Merge).unwrap();
        assert!(sound, "{rendered}");
        let transition = payload_of(&rendered).transition;
        assert_eq!(transition.replaced.len(), 1, "{transition:?}");
        assert!(transition.removed.is_empty(), "{transition:?}");
        let read = |name| fs::read_to_string(source.path().join(name)).unwrap();
        assert_eq!(read("file.txt"), "target\n");
        assert_eq!(read(".env"), "SECRET=1\n");
    }

    /// Every `PublishFailure` the library can hand this command has a stable
    /// operator code, the two the command's own guards make unreachable
    /// included. A refusal a build cannot produce today is still a refusal an
    /// operator must be able to read if a later one does.
    #[test]
    fn every_publish_failure_maps_to_a_stable_operator_code() {
        use giwri_engine::PublishAttemptOutcome;
        use giwri_store::{StoreError, StoreErrorKind};

        let rows = [
            (
                PublishFailure::Unrecorded {
                    outcome: Box::new(PublishAttemptOutcome::Created {
                        created: vec![std::path::PathBuf::from("out")],
                    }),
                    reason: Box::new(PublishFailure::Storage(StoreError::new(
                        "out",
                        StoreErrorKind::MissingContent,
                    ))),
                },
                "publish_unrecorded_effect",
            ),
            (PublishFailure::MissingBase, "publish_mode_usage"),
        ];
        for (failure, expected) in rows {
            let rendered = failure.to_string();
            let error = publish_failure("out", failure);
            assert_eq!(crate::error_code::code(&error), expected, "{rendered}");
            assert!(error.to_string().contains(&rendered), "{rendered}");
        }
    }

    /// The operator's `--mode` spelling and the engine's publication mode are
    /// kept in agreement by one total conversion rather than by a derive.
    #[test]
    fn every_operator_mode_spelling_names_the_publication_mode_it_reads_as() {
        for (argument, mode) in [
            (
                crate::cli::PublicationModeArgument::Safe,
                PublicationMode::Safe,
            ),
            (
                crate::cli::PublicationModeArgument::Merge,
                PublicationMode::Merge,
            ),
            (
                crate::cli::PublicationModeArgument::Force,
                PublicationMode::Force,
            ),
        ] {
            let read: PublicationMode = argument.into();
            assert_eq!(read, mode, "{argument:?} reads as {mode}");
        }
    }

    /// The destination-is-engine-state refusal reaches the operator with the
    /// code every other Publish destination refusal wears, in every mode that
    /// can reach a destination.
    ///
    /// The reserved-segment gate is stated once, in the approach every mode
    /// shares, so the displacing modes refuse an engine-reserved spelling for
    /// exactly the reason safe Publish does — before a destination is opened,
    /// let alone displaced. Asserting it for merge and force as well as safe is
    /// what keeps that sharing from quietly regressing into a safe-only check.
    #[test]
    fn publishing_over_the_projects_own_engine_root_is_refused() {
        let (source, tree) = published("hello\n");
        let reference = tree.to_string();
        for (mode, base) in [
            (PublicationMode::Safe, None),
            (PublicationMode::Merge, Some(reference.as_str())),
            (PublicationMode::Force, None),
        ] {
            let error = run(
                false,
                source.path(),
                &reference,
                &source.path().join(".giwri"),
                mode,
                base,
            )
            .expect_err("engine state is not a destination");
            assert_eq!(
                crate::error_code::code(&error),
                "publish_destination_failed",
                "{mode}"
            );
            assert!(
                error
                    .to_string()
                    .contains("destination spells an engine-reserved segment"),
                "{mode}: {error}"
            );
        }
    }

    /// Every summary the renderer can produce says something, including the
    /// two the ordinary filesystem cannot be made to produce here.
    ///
    /// Driven from the typed outcomes rather than from their keywords, so the
    /// day a variant is added this list stops compiling instead of quietly
    /// gaining a seventh entry that renders as the sixth.
    #[test]
    fn every_outcome_renders_a_summary_that_says_what_happened() {
        let base = PublishPayload {
            outcome: String::new(),
            collisions: vec!["out/a: occupied".to_owned()],
            refusal: Some("out/a: refused".to_owned()),
            transition: PublishTransition {
                created: vec!["out/a".to_owned()],
                replaced: vec!["out/b".to_owned()],
                removed: vec!["out/c".to_owned()],
                residue: vec!["out/staging".to_owned()],
                conflicts: vec!["out/d: both moved".to_owned()],
                ..PublishTransition::default()
            },
        };
        let refusal =
            giwri_engine::Refusal::at(std::path::PathBuf::from("out/a"), "refused".to_owned());
        for (outcome, expected) in [
            (
                PublishAttemptOutcome::Created {
                    created: vec![std::path::PathBuf::from("out/a")],
                },
                "published: created 1 path(s)",
            ),
            (
                PublishAttemptOutcome::RefusedCollision {
                    collisions: Vec::new(),
                },
                "refused: 1 collision(s)",
            ),
            (
                PublishAttemptOutcome::Applied {
                    created: Vec::new(),
                    replaced: Vec::new(),
                    removed: Vec::new(),
                    residue: Vec::new(),
                },
                "published: created 1, replaced 1, removed 1",
            ),
            (
                PublishAttemptOutcome::MergeConflicted {
                    conflicts: Vec::new(),
                },
                "conflicted: 1 path(s)",
            ),
            (
                PublishAttemptOutcome::Reverted {
                    refusal: refusal.clone(),
                },
                "reverted: the destination holds exactly",
            ),
            (
                PublishAttemptOutcome::Ambiguous {
                    refusal: refusal.clone(),
                    unresolved: Vec::new(),
                    displaced: Vec::new(),
                },
                "ambiguous: out/a: refused",
            ),
            (
                PublishAttemptOutcome::Partial {
                    created: Vec::new(),
                    refusal: refusal.clone(),
                },
                "partial after 1 path(s)",
            ),
        ] {
            let keyword = outcome.keyword();
            let payload = PublishPayload {
                outcome: keyword.to_owned(),
                ..base.clone()
            };
            let line = summary_line(&outcome, &payload);
            assert!(line.starts_with(expected), "for {keyword}: {line}");
        }

        // An ambiguous outcome that stranded a displaced node names it, names
        // every path it could not establish beyond the first, and says how the
        // prior state is recovered.
        let stranded = PublishPayload {
            outcome: "ambiguous".to_owned(),
            transition: PublishTransition {
                displaced: vec!["out/e".to_owned()],
                unresolved: vec![
                    "out/f: a file is there and a directory was intended".to_owned(),
                    "out/g: it was to be removed and a file is there".to_owned(),
                ],
                preserved_pre_state: Some("tree:blake3:ab".to_owned()),
                ..base.transition.clone()
            },
            ..base
        };
        let line = summary_line(
            &PublishAttemptOutcome::Ambiguous {
                refusal,
                unresolved: Vec::new(),
                displaced: Vec::new(),
            },
            &stranded,
        );
        assert!(line.contains("Still intact beside their paths"), "{line}");
        assert!(line.contains("Also unestablished"), "{line}");
        assert!(line.contains("out/f: a file is there"), "{line}");
        assert!(line.contains("out/g: it was to be removed"), "{line}");
        assert!(line.contains("Nothing is retried automatically"), "{line}");
        assert!(line.contains("preserved as tree:blake3:ab"), "{line}");
    }

    #[test]
    fn tree_publish_accepts_bare_content_id_and_keeps_existing_behavior() {
        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), MANIFEST).unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(source.path());
        let bare = render_content_id(tree.bytes());

        let destination = TempDir::new().unwrap();
        let target = destination.path().join("out");
        let (rendered, sound) = run(
            false,
            source.path(),
            &bare,
            &target,
            PublicationMode::Safe,
            None,
        )
        .unwrap();
        assert!(rendered.starts_with("published: created"), "{rendered}");
        assert!(sound);
        assert_eq!(fs::read(target.join("file.txt")).unwrap(), b"hello\n");
    }

    #[test]
    fn publishing_over_an_occupied_tree_destination_reports_a_human_refusal_summary() {
        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), MANIFEST).unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(source.path());

        let destination = TempDir::new().unwrap();
        fs::write(destination.path().join("file.txt"), "occupied\n").unwrap();
        let (rendered, sound) = run(
            false,
            source.path(),
            &tree.to_string(),
            destination.path(),
            PublicationMode::Safe,
            None,
        )
        .unwrap();
        assert!(
            rendered.starts_with("refused: 1 collision(s):"),
            "{rendered}"
        );
        assert!(!sound);
    }

    #[test]
    fn a_tree_destination_the_engine_cannot_write_beneath_is_partial() {
        use std::os::unix::fs::PermissionsExt as _;

        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), MANIFEST).unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(source.path());

        let destination = TempDir::new().unwrap();
        let mut permissions = fs::metadata(destination.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(destination.path(), permissions.clone()).unwrap();
        let (rendered, sound) = run(
            false,
            source.path(),
            &tree.to_string(),
            destination.path(),
            PublicationMode::Safe,
            None,
        )
        .unwrap();
        permissions.set_mode(0o755);
        fs::set_permissions(destination.path(), permissions).unwrap();
        assert!(
            rendered.starts_with("partial after 0 path(s):"),
            "{rendered}"
        );
        assert!(!sound);
    }

    #[test]
    fn a_tree_destination_whose_parent_cannot_be_inspected_reports_failure() {
        use std::os::unix::fs::PermissionsExt as _;

        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), MANIFEST).unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(source.path());
        let blocked = TempDir::new().unwrap();
        let mut permissions = fs::metadata(blocked.path()).unwrap().permissions();
        permissions.set_mode(0o000);
        fs::set_permissions(blocked.path(), permissions.clone()).unwrap();
        let unreachable = blocked.path().join("nested").join("out");
        let error = run(
            true,
            source.path(),
            &tree.to_string(),
            &unreachable,
            PublicationMode::Safe,
            None,
        )
        .unwrap_err();
        permissions.set_mode(0o755);
        fs::set_permissions(blocked.path(), permissions).unwrap();
        assert_eq!(
            crate::error_code::code(&error),
            "publish_destination_failed"
        );
    }

    #[test]
    fn an_unwritable_project_root_reports_storage_error() {
        use std::os::unix::fs::PermissionsExt as _;

        let elsewhere = TempDir::new().unwrap();
        fs::write(elsewhere.path().join("giwri.toml"), MANIFEST).unwrap();
        fs::write(elsewhere.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(elsewhere.path());
        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), MANIFEST).unwrap();
        let mut permissions = fs::metadata(source.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(source.path(), permissions.clone()).unwrap();
        let destination = TempDir::new().unwrap();
        let target = destination.path().join("out");
        let error = run(
            true,
            source.path(),
            &tree.to_string(),
            &target,
            PublicationMode::Safe,
            None,
        )
        .unwrap_err();
        permissions.set_mode(0o755);
        fs::set_permissions(source.path(), permissions).unwrap();
        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    #[test]
    fn an_unwritable_registry_reports_its_own_storage_error() {
        use std::os::unix::fs::PermissionsExt as _;

        let elsewhere = TempDir::new().unwrap();
        fs::write(elsewhere.path().join("giwri.toml"), MANIFEST).unwrap();
        fs::write(elsewhere.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(elsewhere.path());
        let source = TempDir::new().unwrap();
        let observation = DurabilityObservation::unobserved();
        LocalObjectStore::observed_by(source.path(), observation).unwrap();
        let store_directory = source
            .path()
            .join(
                giwri_domain::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store");
        let mut permissions = fs::metadata(&store_directory).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(&store_directory, permissions.clone()).unwrap();
        let destination = TempDir::new().unwrap();
        let target = destination.path().join("out");
        let error = run(
            true,
            source.path(),
            &tree.to_string(),
            &target,
            PublicationMode::Safe,
            None,
        )
        .unwrap_err();
        permissions.set_mode(0o755);
        fs::set_permissions(&store_directory, permissions).unwrap();
        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    #[test]
    fn file_publish_accepts_bare_content_id_and_creates_exactly_one_file() {
        let project = project_root();
        let digest = preserved_file(project.path(), b"round evidence\n");
        let bare = render_content_id(digest.bytes());
        let destination = project.path().join("round.json");
        let (rendered, sound) = run(
            true,
            project.path(),
            &bare,
            &destination,
            PublicationMode::Safe,
            None,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["payload"]["outcome"], "created");
        assert_eq!(value["payload"]["created"].as_array().unwrap().len(), 1);
        assert_eq!(fs::read(&destination).unwrap(), b"round evidence\n");
        assert!(sound);
    }

    /// The concise spelling round-trips across surfaces: the bare id the
    /// `capture` summary prints is exactly what `publish` accepts back.
    #[test]
    fn the_bare_id_capture_prints_is_accepted_back_by_publish() {
        let source = TempDir::new().unwrap();
        fs::write(
            source.path().join("giwri.toml"),
            concat!(giwri_grammar::schema_line!(), "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"blocker\", \"canonical.txt\", \"file.txt\", \"mine.txt\", \"must-not-exist\", \"nested\", \"other.txt\", \"out\", \"round.json\"]\n"),
        )
        .unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let rendered = crate::capture_command::run(false, source.path(), &mut Vec::new()).unwrap();
        let bare = rendered
            .strip_prefix("captured: ")
            .expect("the capture summary leads with the bare id")
            .split(' ')
            .next()
            .unwrap()
            .to_owned();
        assert_eq!(bare.len(), 64, "{rendered}");

        let destination = TempDir::new().unwrap();
        let target = destination.path().join("out");
        let (report, sound) = run(
            false,
            source.path(),
            &bare,
            &target,
            PublicationMode::Safe,
            None,
        )
        .unwrap();
        assert!(sound, "{report}");
        assert_eq!(fs::read(target.join("file.txt")).unwrap(), b"hello\n");
    }

    #[test]
    fn file_publish_accepts_canonical_digest() {
        let project = project_root();
        let digest = preserved_file(project.path(), b"canonical\n");
        let destination = project.path().join("canonical.txt");
        let (_, sound) = run(
            true,
            project.path(),
            &digest.to_string(),
            &destination,
            PublicationMode::Safe,
            None,
        )
        .unwrap();
        assert!(sound);
        assert_eq!(fs::read(&destination).unwrap(), b"canonical\n");
    }

    #[test]
    fn file_publish_refuses_an_occupied_destination_without_overwrite() {
        let project = project_root();
        let digest = preserved_file(project.path(), b"new\n");
        let destination = project.path().join("round.json");
        fs::write(&destination, b"old\n").unwrap();
        let (rendered, sound) = run(
            true,
            project.path(),
            &digest.to_string(),
            &destination,
            PublicationMode::Safe,
            None,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["payload"]["outcome"], "refused_collision");
        assert_eq!(fs::read(&destination).unwrap(), b"old\n");
        assert!(!sound);
    }

    #[test]
    fn non_publishable_kind_refuses_before_destination_mutation() {
        let project = project_root();
        let content = ContentStore::new(LocalObjectStore::create(project.path()).unwrap());
        let digest = content
            .preserve(DigestDomain::CollectionValue, b"collection")
            .unwrap()
            .digest();
        let destination = project.path().join("must-not-exist");
        let error = run(
            true,
            project.path(),
            &digest.to_string(),
            &destination,
            PublicationMode::Safe,
            None,
        )
        .unwrap_err();
        assert!(!destination.exists());
        assert_eq!(
            crate::error_code::code(&error),
            "unpublishable_content_kind"
        );
    }

    /// The object store is the second substrate component to open: the
    /// shared metadata file's content-index role creates fine beneath a
    /// writable `store`, and then the object store's own layout is refused
    /// because a file squats where its directories belong.
    #[test]
    fn an_object_store_the_engine_cannot_create_reports_its_own_storage_error() {
        let project = project_root();
        let store_directory = project
            .path()
            .join(
                giwri_domain::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store");
        fs::create_dir_all(&store_directory).unwrap();
        fs::write(store_directory.join("objects"), b"a file, not a directory").unwrap();

        let destination = project.path().join("must-not-exist");
        let error = run(
            true,
            project.path(),
            &"0".repeat(64),
            &destination,
            PublicationMode::Safe,
            None,
        )
        .unwrap_err();

        assert!(!destination.exists());
        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    /// A destination beneath a file parent fails the file Publish before any
    /// mutation, and the CLI locates that failure at the destination.
    #[test]
    fn a_file_destination_beneath_a_file_parent_is_a_located_destination_error() {
        let project = project_root();
        let digest = preserved_file(project.path(), b"blocked\n");
        let blocker = project.path().join("blocker");
        fs::write(&blocker, b"a file where the parent must be\n").unwrap();

        let beneath = blocker.join("out");
        let error = run(
            true,
            project.path(),
            &digest.to_string(),
            &beneath,
            PublicationMode::Safe,
            None,
        )
        .unwrap_err();

        assert_eq!(
            fs::read(&blocker).unwrap(),
            b"a file where the parent must be\n"
        );
        assert_eq!(
            crate::error_code::code(&error),
            "publish_destination_failed"
        );
    }

    /// A well-formed reference that resolves to nothing is a source failure
    /// located at the reference, and the destination stays untouched.
    #[test]
    fn an_unresolvable_content_ref_is_a_located_source_error() {
        let project = project_root();
        let destination = project.path().join("must-not-exist");
        let error = run(
            true,
            project.path(),
            &"0".repeat(64),
            &destination,
            PublicationMode::Safe,
            None,
        )
        .unwrap_err();
        assert!(!destination.exists());
        assert_eq!(crate::error_code::code(&error), "publish_source_failed");
    }

    #[test]
    fn malformed_content_ref_is_located() {
        let project = project_root();
        let error = run(
            true,
            project.path(),
            "not-a-digest",
            project.path(),
            PublicationMode::Safe,
            None,
        )
        .unwrap_err();
        assert_eq!(crate::error_code::code(&error), "malformed_content_ref");
    }
}
