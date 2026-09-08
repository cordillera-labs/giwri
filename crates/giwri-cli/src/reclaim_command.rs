//! `giwri reclaim runtime-cache plan|apply`: the operator's explicit release
//! of provider-held realization content.
//!
//! The verb is scoped rather than bare. `giwri reclaim` on its own belongs to
//! the wider reclamation M3 will bring — durable payload copies, governed by
//! preservation roots — and this is a deliberately narrow slice of it: engine
//! -private provider residency, which no preservation root governs and no
//! record depends on.
//!
//! Two forms, and the split is not cosmetic. `plan` computes and prints;
//! `apply` recomputes from scratch and acts, treating whatever a plan printed
//! earlier as advisory. Both take the project's one exclusive record-registry
//! handle, because the embedded registry offers no read-only open and a scan
//! that could not see the newest Waking would be a scan that might release
//! content a payload is running against.
//!
//! # Nothing comes into being to answer this question
//!
//! An initialized project that has never executed anything has no engine
//! -private subtree at all, and asking what it holds must not create one.
//! Presence is therefore checked before anything is opened, and the answer is
//! an empty report rather than a refusal: a project holding nothing is not an
//! error, it is the ordinary state of a project that has not run yet.

use crate::cli_error::GiwriError;
use crate::content_substrate::open_content_substrate_anchored;
use crate::exec_error::{ExecError, ExecErrorKind};
use giwri_domain::{ClockQuality, EnginePrivateRoot, ObservationTimestamp};
use giwri_engine::{
    EnginePrivateLocation, IdleThreshold, ProjectAnchor, ReclamationDisposition, ReclamationEntry,
    ReclamationError, ReclamationReport, plan_reclamation, provider_cache_root_anchored,
    stage_reclamation,
};
use giwri_store::{DurabilityObservation, DurableRecordRegistry, REGISTRY_HELD_ELSEWHERE};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Which form of the verb an invocation asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Report what could be released, and change nothing.
    Plan,
    /// Recompute and release.
    Apply,
}

/// One reported unit of provider residency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReclaimEntryPayload {
    pub provider: String,
    pub key: String,
    pub holds: Vec<String>,
    pub disposition: String,
    pub reasons: Vec<ReclaimReasonPayload>,
    pub reconstruction: String,
    pub clock: String,
    pub idle_ms: Option<i64>,
}

/// One stated reason an entry is not being released.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReclaimReasonPayload {
    pub code: String,
    pub detail: String,
}

/// The `--json` payload of a `reclaim runtime-cache` invocation, in either
/// form.
///
/// One shape for both, so a caller parses one thing. No field ever claims
/// bytes were freed: releasing a Nix garbage-collection root asks the host to
/// stop keeping an output, and when the host acts on that is the host's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReclaimPayload {
    pub form: String,
    pub idle_days: u32,
    pub entries: Vec<ReclaimEntryPayload>,
    pub releasable: usize,
    pub held: usize,
    pub released: usize,
    pub retained: usize,
}

/// Runs one form of the verb against the project rooted at `project_root`.
///
/// # Errors
///
/// Returns [`GiwriError`] for a refused threshold, a registry another
/// invocation holds, or recorded history this build could not read.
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
    form: Form,
    idle_days: u32,
) -> Result<String, GiwriError> {
    run_anchored(
        json,
        &crate::project_resolution::anchor_project(project_root)?,
        form,
        idle_days,
    )
}

/// The same reclamation, against a project the caller already holds.
///
/// This is the one verb in the family that *deletes*, which is why the anchor
/// matters most here. The marker check, the substrate open, the cache
/// discovery, the staging renames and the removals were five resolutions of one
/// pathname, and a rename in any interval between them pointed the last of
/// them — the destructive one — at whatever directory had come to stand at the
/// name. Every one of those now resolves through the held descriptor instead.
///
/// # Errors
///
/// As [`run`].
pub(crate) fn run_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    form: Form,
    idle_days: u32,
) -> Result<String, GiwriError> {
    let threshold = IdleThreshold::of_days(idle_days).map_err(|refused| {
        GiwriError::from(ExecError::new(
            "--idle-days",
            ExecErrorKind::IdleThresholdRefused(refused.to_string()),
        ))
    })?;

    // Asked of the held root: whether *this* project has engine state, not
    // whether something at that name does.
    let report = if engine_state(&anchored.descriptor_path()).is_dir() {
        release(anchored, form, threshold)?
    } else {
        empty(form, threshold)
    };

    let payload = payload_of(&report);
    Ok(crate::execute::render_success(
        json,
        Vec::new(),
        payload.clone(),
        render,
    ))
}

/// Where this project's engine-private state lives, whether or not it does.
fn engine_state(project_root: &Path) -> std::path::PathBuf {
    project_root.join(EnginePrivateRoot::giwri_state().location().as_str())
}

/// The report a project holding nothing produces, without opening or creating
/// anything.
fn empty(form: Form, threshold: IdleThreshold) -> ReclamationReport {
    // Composed from the library's own empty answer over a cache root that
    // does not exist, rather than from a second hand-built value: there is one
    // definition of what an empty report is, and this is not a copy of it.
    let content = giwri_store::ContentStore::new(giwri_store::AssumedDurable::new(
        giwri_store::MemoryObjectStore::new(),
    ));
    let registry = giwri_store::MemoryRecordRegistry::new();
    let nowhere = EnginePrivateLocation::named("");
    let now = ObservationTimestamp::observe(ClockQuality::Unknown);
    match form {
        Form::Plan => plan_reclamation(&content, &registry, &nowhere, threshold, now),
        Form::Apply => stage_reclamation(&content, &registry, &nowhere, threshold, now)
            .map(giwri_engine::StagedReclamation::remove),
    }
    .expect("an empty in-memory history always reads")
}

/// Opens the project's exclusive registry handle, computes, and — for `apply`
/// — releases with the handle already dropped.
fn release(
    anchored: &ProjectAnchor,
    form: Form,
    threshold: IdleThreshold,
) -> Result<ReclamationReport, GiwriError> {
    let project_root = anchored.path();
    let observation = DurabilityObservation::unobserved();
    let (content, index) =
        open_content_substrate_anchored(anchored, &observation).map_err(busy_or)?;
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let cache = provider_cache_root_anchored(anchored);
    let now = ObservationTimestamp::observe(ClockQuality::Unknown);

    match form {
        Form::Plan => plan_reclamation(content.as_ref(), &registry, &cache, threshold, now)
            .map_err(|error| unreadable(project_root, &error)),
        Form::Apply => {
            let staged = stage_reclamation(content.as_ref(), &registry, &cache, threshold, now)
                .map_err(|error| unreadable(project_root, &error))?;
            // Everything decided and renamed above happened under the handle.
            // It is dropped here, and only then is anything deleted, so a
            // multi-gigabyte removal never sits under a project-wide lock.
            drop(registry);
            drop(index);
            drop(content);
            Ok(staged.remove())
        }
    }
}

/// The substrate-opening failure, told apart from an ordinary one when the
/// project's one exclusive handle is simply held elsewhere.
///
/// The embedded registry reports a contended handle as an ordinary write
/// failure, so what is read here is the sentence
/// [`giwri_store::REGISTRY_HELD_ELSEWHERE`] — GIWRI's own words for
/// contention, recognised from the backend's typed variant where the store
/// opens the file, and named as a constant both crates share. The coupling is
/// therefore compiler-visible from this end: no prose of a dependency's is
/// matched here, and a reword of the sentence moves this reading with it.
/// Getting the reading wrong would cost an operator a less specific message
/// and nothing else — both spellings are the same refusal, and neither has a
/// retry loop behind it.
fn busy_or(error: GiwriError) -> GiwriError {
    if error.to_string().contains(REGISTRY_HELD_ELSEWHERE) {
        GiwriError::from(ExecError::new(
            "the project record registry",
            ExecErrorKind::RegistryBusy(error.to_string()),
        ))
    } else {
        error
    }
}

/// The library's reclamation refusal, as this surface reports it.
///
/// The two refusals keep their own codes. One says the project's recorded
/// history could not be read; the other says the exclusive hold over the cache
/// could not be taken. Both leave the cache untouched, and an operator acting
/// on either looks somewhere different, so collapsing them into one code would
/// cost the only thing the code is for.
fn unreadable(project_root: &Path, error: &ReclamationError) -> GiwriError {
    let kind = match error {
        ReclamationError::Unreadable(_) => ExecErrorKind::ReclaimHistoryUnreadable,
        ReclamationError::Unsynchronized(_) => ExecErrorKind::ReclaimUnsynchronized,
    };
    GiwriError::from(ExecError::new(
        project_root.display().to_string(),
        kind(error.to_string()),
    ))
}

fn payload_of(report: &ReclamationReport) -> ReclaimPayload {
    ReclaimPayload {
        form: report.form().keyword().to_owned(),
        idle_days: report.idle_days(),
        entries: report.entries().iter().map(entry_payload).collect(),
        releasable: report.counted(ReclamationDisposition::Releasable),
        held: report.counted(ReclamationDisposition::Held),
        released: report.counted(ReclamationDisposition::Released),
        retained: report.counted(ReclamationDisposition::Retained),
    }
}

fn entry_payload(entry: &ReclamationEntry) -> ReclaimEntryPayload {
    ReclaimEntryPayload {
        provider: entry.provider().to_owned(),
        key: entry.key().to_owned(),
        holds: entry.holds().to_vec(),
        disposition: entry.disposition().keyword().to_owned(),
        reasons: entry
            .reasons()
            .iter()
            .map(|reason| ReclaimReasonPayload {
                code: reason.code().to_owned(),
                detail: reason.detail().to_owned(),
            })
            .collect(),
        reconstruction: entry.reconstruction().keyword().to_owned(),
        clock: entry.clock_keyword().to_owned(),
        idle_ms: entry.idle_ms(),
    }
}

/// The Reliquarians' line, which is the semantics rather than a decoration
/// over it: a held entry is content nothing is using and nothing has released.
const RELIQUARIAN: &str = "Nothing disappears merely because you stopped using it.";

fn render(payload: &ReclaimPayload) -> String {
    let mut lines = vec![format!(
        "{} against an idle threshold of {} day(s)",
        if payload.form == "plan" {
            "considered"
        } else {
            "reclaimed"
        },
        payload.idle_days
    )];

    if payload.entries.is_empty() {
        lines.push("this project's runtime cache holds nothing".to_owned());
        return lines.join("\n");
    }

    let going = if payload.form == "plan" {
        "releasable"
    } else {
        "released"
    };
    let staying = if payload.form == "plan" {
        "held"
    } else {
        "retained"
    };

    for disposition in [going, staying] {
        let matching: Vec<&ReclaimEntryPayload> = payload
            .entries
            .iter()
            .filter(|entry| entry.disposition == disposition)
            .collect();
        if matching.is_empty() {
            continue;
        }
        lines.push(format!("\n{}: {}", disposition, matching.len()));
        if disposition == staying {
            lines.push(format!("  {RELIQUARIAN}"));
        }
        for entry in matching {
            lines.push(format!(
                "  {} {} ({} entry/entries, {}, clock {})",
                entry.provider,
                entry.key,
                entry.holds.len(),
                entry.reconstruction,
                entry.clock
            ));
            for reason in &entry.reasons {
                lines.push(format!("    {}: {}", reason.code, reason.detail));
            }
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content_substrate::open_content_substrate;
    use crate::error_code::code;
    use giwri_engine::provider_cache_root;
    use std::fs;

    /// A project root that is initialized and nothing more.
    fn project() -> tempfile::TempDir {
        let root = tempfile::tempdir().expect("a temporary project");
        fs::write(root.path().join("giwri.toml"), "").expect("a writable project");
        root
    }

    /// A project that has never executed anything holds nothing, and asking
    /// must not bring its engine-private subtree into being.
    #[test]
    fn a_project_that_has_never_run_holds_nothing_and_gains_no_engine_state() {
        let root = project();

        for form in [Form::Plan, Form::Apply] {
            let rendered = run(false, root.path(), form, 7).expect("a project holding nothing");
            assert!(rendered.contains("holds nothing"), "{rendered}");
            assert!(
                !engine_state(root.path()).exists(),
                "answering created no engine-private state"
            );
        }
    }

    /// Zero days is refused before anything is opened.
    #[test]
    fn an_idle_threshold_of_zero_days_is_a_stable_refusal() {
        let root = project();
        let error = run(false, root.path(), Form::Plan, 0).expect_err("zero days is refused");
        assert_eq!(code(&error), "reclaim_idle_threshold_refused");
        assert!(!engine_state(root.path()).exists());
    }

    /// A cache entry no record explains is reported, held, and left alone —
    /// through the real substrate, with the exclusive handle actually taken.
    #[test]
    fn an_unexplained_entry_is_reported_and_left_where_it_was() {
        let root = project();
        let held = provider_cache_root(root.path())
            .join("nix-held-roots")
            .path();
        fs::create_dir_all(&held).expect("a writable cache");
        fs::write(held.join("stray"), b"not a root").expect("a writable cache");

        let rendered = run(false, root.path(), Form::Apply, 7).expect("the history reads");

        assert!(rendered.contains("retained: 1"), "{rendered}");
        assert!(rendered.contains(RELIQUARIAN), "{rendered}");
        assert!(rendered.contains("unexpected_entry"), "{rendered}");
        assert!(held.join("stray").exists());

        let machine = run(true, root.path(), Form::Plan, 30).expect("the history reads");
        let envelope: serde_json::Value =
            serde_json::from_str(&machine).expect("the envelope parses");
        let payload = &envelope["payload"];
        assert_eq!(payload["form"], "plan");
        assert_eq!(payload["idle_days"], 30);
        assert_eq!(payload["held"], 1);
        assert_eq!(payload["entries"][0]["provider"], "nix");
        assert_eq!(payload["entries"][0]["key"], "stray");
        assert_eq!(payload["entries"][0]["disposition"], "held");
        assert_eq!(payload["entries"][0]["clock"], "unknown");
        assert!(payload["entries"][0]["idle_ms"].is_null());
    }

    /// Recorded history the substrate cannot read stops both forms, through
    /// the real open path rather than through a constructed error.
    #[test]
    fn a_history_the_substrate_cannot_read_refuses_in_both_forms() {
        use giwri_store::{RecordRegistry as _, RecordTransaction as _};

        let root = project();
        {
            let observation = DurabilityObservation::unobserved();
            let (content, index) =
                open_content_substrate(root.path(), &observation).expect("the substrate opens");
            let registry = DurableRecordRegistry::observed_by_with_content_index(
                content.clone(),
                observation,
                index.as_ref(),
            );
            let preserved = content
                .preserve(giwri_domain::DigestDomain::Waking, b"{\"schema\":1}")
                .expect("an available store");
            let mut transaction = registry.begin().expect("an open registry");
            transaction
                .admit(
                    giwri_domain::RecordId::generate(giwri_domain::RecordKind::Waking),
                    preserved,
                )
                .expect("a fresh identity");
            transaction.finalize().expect("the admission is durable");
        }
        // The body is gone from under the registry that still names it, which
        // is a history no scan may read past.
        fs::remove_dir_all(engine_state(root.path()).join("store").join("objects"))
            .expect("the engine state is ours");

        for form in [Form::Plan, Form::Apply] {
            let error = run(false, root.path(), form, 7).expect_err("the history is unreadable");
            assert_eq!(code(&error), "reclaim_history_unreadable");
        }
    }

    /// The project's one exclusive registry handle, held elsewhere, is its own
    /// refusal rather than a generic unwritable substrate.
    #[test]
    fn a_registry_another_invocation_holds_is_named_as_such() {
        let root = project();
        let observation = DurabilityObservation::unobserved();
        let held = open_content_substrate(root.path(), &observation).expect("the first open");

        let error = run(false, root.path(), Form::Plan, 7).expect_err("the handle is held");

        assert_eq!(code(&error), "reclaim_registry_busy");
        assert!(error.to_string().contains("another giwri invocation"));
        drop(held);
        assert!(
            run(false, root.path(), Form::Plan, 7).is_ok(),
            "and it recovers"
        );
    }

    /// An ordinary unwritable substrate keeps its own code rather than being
    /// reported as contention.
    #[test]
    fn an_unwritable_substrate_is_not_reported_as_contention() {
        let ordinary = GiwriError::from(ExecError::new(
            "/somewhere",
            ExecErrorKind::Storage("permission denied".to_owned()),
        ));
        assert_eq!(code(&busy_or(ordinary)), "unwritable_engine_substrate");
    }

    /// Unreadable recorded history is a refusal, not an empty cache.
    #[test]
    fn unreadable_history_is_its_own_refusal() {
        let error = unreadable(
            Path::new("/project"),
            &ReclamationError::from(giwri_engine::RecoveryFailure::Integrity(
                giwri_store::IntegrityFailureKind::PartiallyVisibleGroup,
            )),
        );
        assert_eq!(code(&error), "reclaim_history_unreadable");
        assert!(error.to_string().contains("nothing may be released"));
    }

    /// A hold that could not be taken is its own refusal, and not the
    /// unreadable-history one.
    #[test]
    fn a_refused_hold_is_its_own_refusal() {
        let error = unreadable(
            Path::new("/project"),
            &ReclamationError::Unsynchronized(std::io::Error::other(
                "the lock name is a directory",
            )),
        );
        assert_eq!(code(&error), "reclaim_unsynchronized");
        assert!(error.to_string().contains("nothing was staged"));
    }

    /// The human report names what went, what stayed, and why — and carries
    /// the Reliquarians' line only over what stayed.
    #[test]
    fn the_human_report_separates_what_went_from_what_stayed() {
        let payload = ReclaimPayload {
            form: "apply".to_owned(),
            idle_days: 7,
            entries: vec![
                ReclaimEntryPayload {
                    provider: "nix".to_owned(),
                    key: "/nix/store/aaa-env".to_owned(),
                    holds: vec!["one".to_owned(), "two".to_owned()],
                    disposition: "released".to_owned(),
                    reasons: Vec::new(),
                    reconstruction: "reference".to_owned(),
                    clock: "unknown".to_owned(),
                    idle_ms: Some(950_400_000),
                },
                ReclaimEntryPayload {
                    provider: "oci".to_owned(),
                    key: "sha256-0f".to_owned(),
                    holds: vec!["sha256-0f".to_owned()],
                    disposition: "retained".to_owned(),
                    reasons: vec![ReclaimReasonPayload {
                        code: "waking_unreported".to_owned(),
                        detail: "a payload may still be running".to_owned(),
                    }],
                    reconstruction: "digest-pinned".to_owned(),
                    clock: "unknown".to_owned(),
                    idle_ms: None,
                },
            ],
            releasable: 0,
            held: 0,
            released: 1,
            retained: 1,
        };

        let rendered = render(&payload);

        assert!(rendered.starts_with("reclaimed against an idle threshold of 7 day(s)"));
        assert!(rendered.contains("released: 1"));
        assert!(rendered.contains("retained: 1"));
        assert!(rendered.contains("nix /nix/store/aaa-env (2 entry/entries, reference"));
        assert!(rendered.contains("oci sha256-0f (1 entry/entries, digest-pinned"));
        assert!(rendered.contains("waking_unreported: a payload may still be running"));
        let after_released = rendered
            .split("released: 1")
            .nth(1)
            .expect("a released section");
        assert!(
            after_released.contains(RELIQUARIAN),
            "the line stands over what stayed"
        );
        assert!(
            !rendered
                .split("retained: 1")
                .next()
                .unwrap_or_default()
                .contains(RELIQUARIAN),
            "and not over what went"
        );

        assert_eq!(payload.clone(), payload);
        assert!(format!("{payload:?}").contains("ReclaimPayload"));
        assert_eq!(Form::Plan, Form::Plan);
        assert!(format!("{:?}", Form::Apply).contains("Apply"));
    }

    /// A plan over entries that could go names them as releasable rather than
    /// as released.
    #[test]
    fn a_plan_names_what_could_go_without_claiming_it_went() {
        let rendered = render(&ReclaimPayload {
            form: "plan".to_owned(),
            idle_days: 7,
            entries: vec![ReclaimEntryPayload {
                provider: "nix".to_owned(),
                key: "/nix/store/aaa-env".to_owned(),
                holds: vec!["one".to_owned()],
                disposition: "releasable".to_owned(),
                reasons: Vec::new(),
                reconstruction: "reference".to_owned(),
                clock: "unknown".to_owned(),
                idle_ms: Some(1),
            }],
            releasable: 1,
            held: 0,
            released: 0,
            retained: 0,
        });

        assert!(rendered.starts_with("considered against"));
        assert!(rendered.contains("releasable: 1"));
        assert!(!rendered.contains(RELIQUARIAN));
    }
}
