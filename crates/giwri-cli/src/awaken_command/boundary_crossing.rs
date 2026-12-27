//! The engine-side boundary crossings of one run: an explicit Capture's
//! observation and a safe Publish's application, and the terminal facts a
//! crossing that did not resolve records.
//!
//! The traversal decides *that* a boundary Activation runs and where its
//! Publish source comes from; this module is what the crossing itself does
//! (`docs/boundary-summon-semantics.md` §§4–6).

use crate::exec_error::{ExecError, ExecErrorKind};
use giwri_domain::{
    ActivationId, ExecutionContinuationId, ExecutorInstanceId, RecordId, RecordKind,
};
use giwri_engine::{
    BoundaryCrossing, BoundaryFailure, ImmutableValue, MaterializationCache, ProjectAnchor,
    PublishFailure, TerminalDisposition, publish_disposition, record_boundary_terminal,
};
use giwri_grammar::{
    CaptureSummon, Disposition, ProjectConfig, PublishDestination, PublishSummon, SlotKind,
};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore};
use std::path::Path;

/// What one boundary Activation actually did at the mutable filesystem, for
/// the operator-facing report.
///
/// `created` is a count rather than the paths themselves because the paths are
/// already exact in the recorded `PublishAttempt`; what a report needs is the
/// magnitude.
#[derive(Debug, Clone, Copy)]
pub(super) struct BoundaryProgress {
    pub(super) created: usize,
}

impl BoundaryProgress {
    /// The progress of a crossing that established nothing: refused before
    /// touching the filesystem, or one that produced no immutable value for
    /// a consumer to read. Named rather than written out at each of its call sites,
    /// which used to state `created: 0` as though they were independent
    /// facts rather than one recurring one.
    pub(super) const NONE: Self = Self { created: 0 };
}

/// What one engine-side crossing reached, and — when it did not resolve — the
/// detail that has to outlive the process for anyone to say what happened.
///
/// The disposition is what governs the frontier; `failure` is annotation
/// recorded beside it, so a crossing that resolved carries none and a history
/// written before this record family existed still resumes identically.
pub(super) struct Crossed {
    pub(super) disposition: Disposition,
    pub(super) progress: BoundaryProgress,
    pub(super) failure: Option<CrossingFailure>,
}

impl Crossed {
    /// The crossing every ordinary pre-flight refusal becomes: nothing was
    /// attempted, so nothing was established, and the disposition is
    /// `execution_failed` because there is no uncertain external mutation for
    /// it to be ambiguous about.
    ///
    /// Shared by the Capture pre-flight refusals, the displaced-root refusal,
    /// and a Publish whose source value never came into existence — three
    /// call sites that used to write out the same `Crossed` shape by hand,
    /// which is exactly the kind of duplication that drifts.
    pub(super) fn execution_failed(location: String, refusal: String) -> Self {
        Self {
            disposition: Disposition::ExecutionFailed,
            progress: BoundaryProgress::NONE,
            failure: Some(CrossingFailure {
                location,
                refusal,
                established: Vec::new(),
            }),
        }
    }

    /// The live reason this crossing gives the operator, when it did not
    /// resolve: exactly the refusal its durable detail records.
    pub(super) fn diagnostic(&self) -> Option<&str> {
        self.failure
            .as_ref()
            .map(|failure| failure.refusal.as_str())
    }
}

/// One crossing's durable failure detail, before it is given an identity and a
/// provenance envelope.
///
/// The crossing itself is not stated here: the dispatcher knows which of the
/// two it dispatched, and a crosser that restated it would be a second place
/// for the two to disagree.
pub(super) struct CrossingFailure {
    /// The authored source pattern or destination path it was aimed at.
    location: String,
    /// The refusal, as it was reported to the operator.
    refusal: String,
    /// Every destination path established before the crossing stopped —
    /// `docs/boundary-summon-semantics.md` §6's progress facts, and empty for
    /// every crossing that established nothing.
    established: Vec<std::path::PathBuf>,
}

/// Everything one run's boundary crossings are performed against: the held
/// project root, its Capture grant, the stores, and the identity of the run
/// and executor performing them.
pub(super) struct Crossings<'a> {
    /// The one held resolution of the project root, opened before the
    /// configuration was read and kept for the whole run; every crossing is
    /// anchored to it rather than to a pathname it resolves for itself.
    pub(super) anchor: &'a ProjectAnchor,
    /// The project's `[capture]` grant, which a Capture Summon refines and can
    /// never widen.
    pub(super) config: &'a ProjectConfig,
    pub(super) content: &'a ContentStore<LocalObjectStore>,
    pub(super) registry: &'a DurableRecordRegistry,
    /// The expansion tier a Publish reads its source bytes through.
    pub(super) cache: &'a MaterializationCache,
    /// The mutable project root every destination is relative to.
    pub(super) project_root: &'a Path,
    /// The project state this run was admitted on: the base of every merge.
    pub(super) admitted: giwri_domain::ContentDigest,
    pub(super) continuation: ExecutionContinuationId,
    /// The execution environment that physically performs every crossing.
    pub(super) executor_instance: ExecutorInstanceId,
}

impl Crossings<'_> {
    /// The authority context one boundary Activation's crossing runs under:
    /// this run's continuation and executor, only the Activation differing.
    fn authority(&self, activation: ActivationId) -> giwri_domain::AuthorityContext {
        crate::provenance::boundary_authority(
            self.continuation,
            activation,
            self.executor_instance,
            self.config.project.id,
        )
    }

    /// Performs one explicit Capture Summon's observation into its one
    /// declared slot of kind `declared`, returning the recorded observation
    /// when it resolved.
    ///
    /// A fresh observation every Activation, because observing current mutable
    /// state is the operation's whole purpose; the instance-initial state is
    /// what `project.capture` is for. The selection refines the project grant
    /// and is refused at the located seam before the filesystem is touched if
    /// it would widen it.
    pub(super) fn capture(
        &self,
        activation: ActivationId,
        capture: &CaptureSummon,
        declared: SlotKind,
    ) -> (Crossed, Option<giwri_engine::CaptureRecord>) {
        // §4: the Summon produces exactly one immutable slot "matching the
        // captured source kind". An engine-side Capture observes a subtree and
        // therefore always produces a tree, so a `file` slot names a value this
        // crossing cannot truthfully produce.
        if declared != SlotKind::Tree {
            return (
                Crossed::execution_failed(
                    capture.source.to_authored(),
                    format!(
                        "the Capture of '{}' observes a subtree and produces a tree, which does \
                         not match the declared '{declared}' slot",
                        capture.source.to_authored()
                    ),
                ),
                None,
            );
        }
        match giwri_engine::capture_within_at(
            self.anchor,
            self.config,
            capture,
            self.authority(activation),
            self.content,
            self.registry,
        ) {
            Ok(outcome) => (
                Crossed {
                    disposition: Disposition::Resolved,
                    progress: BoundaryProgress::NONE,
                    failure: None,
                },
                Some(outcome.record().clone()),
            ),
            // A Capture that did not observe established nothing: it either
            // refused before touching the filesystem or produced no immutable
            // value, and in neither case is there a path at a destination for
            // anyone to diagnose.
            Err(failure) => (
                Crossed::execution_failed(capture.source.to_authored(), failure.to_string()),
                None,
            ),
        }
    }

    /// Performs one Publish Summon's application of the immutable `source` to
    /// the mutable project: create-only at a path, or a merge into the root.
    pub(super) fn publish(
        &self,
        activation: ActivationId,
        publish: &PublishSummon,
        source: &ImmutableValue,
    ) -> Crossed {
        let aimed = publish.destination.to_authored();
        // The destination is *project-relative*: the authored path names a place
        // inside the project this invocation is holding. Composing it from the
        // pathname reopens the seam the anchor closes everywhere else — a
        // component renamed here publishes an immutable value into a directory
        // that stopped being this project — so the crossing is bracketed by the
        // anchor on both sides of it.
        //
        // Confirmed rather than resolved through the held descriptor, and the
        // reason is what the destination *becomes*. A Publish records the
        // destination it acted on as durable evidence, and a `/proc/self/fd/<n>`
        // name is evidence of nothing: the descriptor it refers to belongs to a
        // process that has since exited, so an operator reading the record back
        // learns where nothing is. The recorded destination therefore stays the
        // pathname a person can look up.
        //
        // One confirmation rather than two, and the crossing itself is why. A
        // Publish resolves its destination pathname exactly once, at the start,
        // and everything after — the pre-flight, the preservation, the
        // creations, the verification and the rollback — goes through the
        // descriptor that resolution produced or one descended from it. So the
        // only unproven moment in the whole crossing is the pathname it begins
        // with, and that is the moment this states.
        //
        // A displaced root is its own decision: nothing has been attempted,
        // nothing was established, and the honest disposition is the ordinary
        // one a consumer may declare rather than any kind of ambiguity.
        if let Err(displaced) = self.anchor.confirm() {
            return Crossed::execution_failed(aimed, displaced.to_string());
        }
        let authority = self.authority(activation);
        let applied = match &publish.destination {
            PublishDestination::MergeIntoRoot => giwri_engine::publish_merge(
                giwri_engine::Displacement {
                    source_tree: &source.content(),
                    base: Some(&self.admitted),
                    destination: self.project_root,
                    project_root: self.project_root,
                },
                authority,
                self.content,
                self.cache,
                self.registry,
            ),
            PublishDestination::Create(at) => {
                let destination = self.project_root.join(at.path().as_str());
                if matches!(source.kind(), giwri_domain::TreeEntryKind::Directory) {
                    giwri_engine::publish_safe(
                        &source.content(),
                        &destination,
                        authority,
                        self.content,
                        self.cache,
                        self.registry,
                    )
                } else {
                    giwri_engine::publish_safe_file(
                        source.content(),
                        &destination,
                        authority,
                        self.content,
                        self.registry,
                    )
                }
            }
        };

        // The authored destination, not the host path composed above: the
        // spelling an operator can look up in the definition is the same on
        // every machine that runs the graph.
        match applied {
            Ok(outcome) => {
                let disposition = publish_disposition(outcome.outcome());
                let failure = (disposition != Disposition::Resolved).then(|| CrossingFailure {
                    location: aimed,
                    refusal: outcome.outcome().to_string(),
                    // §6's progress facts: exactly what an ambiguous
                    // Publish did establish before it lost certainty.
                    established: outcome.outcome().created().to_vec(),
                });
                Crossed {
                    disposition,
                    progress: BoundaryProgress {
                        created: outcome.outcome().created().len(),
                    },
                    failure,
                }
            }
            // Almost every `PublishFailure` is decided before the destination
            // is touched — an unproducible source, a source of the wrong kind,
            // an uninspectable destination, a merge with no stated base. §6:
            // `execution_failed` is exactly the disposition for a failure with
            // no uncertain external mutation, and for those it is the truth.
            //
            // `Unrecorded` is the one that is not like the others, and reading
            // it as though it were would be the worst reading available. It
            // means the destination really was mutated and the observation of
            // that could not be made durable: the effect exists, and no record
            // of it does. Reporting it as an ordinary failure with no progress
            // would tell a recovery that nothing happened and invite a later
            // invocation to publish the same value over a destination whose
            // state nobody can state — which is precisely the replay
            // `docs/effect-ambiguity-and-retry-semantics.md` exists to
            // prevent. So it terminalizes `publish_ambiguous` and carries out
            // the facts a record would have carried: the paths the outcome
            // says were established, and, in the diagnostic, why the recording
            // failed.
            //
            // With one exception: an `Unrecorded` outcome that established
            // nothing is still an ordinary failure. There is no uncertain
            // external effect to be uncertain about, only a record that did
            // not happen, and calling that ambiguous would spend the operator's
            // attention on a destination nobody touched.
            Err(failure) => {
                let refusal = publish_failure_reason(&failure);
                let unrecorded = failure.unrecorded().map(|(outcome, _)| outcome);
                let ambiguous =
                    unrecorded.is_some_and(giwri_engine::PublishAttemptOutcome::mutated);
                let established = unrecorded.map_or_else(Vec::new, |outcome| {
                    [outcome.created(), outcome.replaced(), outcome.removed()].concat()
                });
                Crossed {
                    disposition: if ambiguous {
                        Disposition::PublishAmbiguous
                    } else {
                        Disposition::ExecutionFailed
                    },
                    progress: BoundaryProgress {
                        created: established.len(),
                    },
                    failure: Some(CrossingFailure {
                        location: aimed,
                        refusal,
                        established,
                    }),
                }
            }
        }
    }

    /// Records the terminal facts of one crossing, located at `location`.
    ///
    /// Every boundary disposition but a resolved Capture is recorded as an
    /// ordinary `TerminalDisposition`. A resolved Capture is not: its
    /// observation *is* the operation, so the recorded `CaptureRecord`
    /// caused by this Activation already says it completed, and a second
    /// fact saying the same thing would be a second thing to keep in
    /// agreement with it. A crossing that did not resolve records its detail
    /// beside the disposition, in the one transaction: the disposition still
    /// governs the frontier, and the detail is what lets `why boundary` say
    /// which crossing, aimed where, refused how, having established what —
    /// after the process that knew it is gone.
    pub(super) fn record(
        &self,
        location: &str,
        activation: ActivationId,
        crossing: BoundaryCrossing,
        crossed: Crossed,
    ) -> Result<Option<TerminalDisposition>, ExecError> {
        if crossing == BoundaryCrossing::Capture && crossed.disposition == Disposition::Resolved {
            return Ok(None);
        }
        let terminal = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            activation,
            crossed.disposition,
        )
        .in_continuation(self.continuation);
        let detail = crossed.failure.map(|detail| {
            BoundaryFailure::new(
                RecordId::generate(RecordKind::BoundaryFailure),
                activation,
                crossing,
                detail.location,
                detail.refusal,
                detail.established,
                self.authority(activation),
            )
        });
        record_boundary_terminal(self.content, self.registry, detail.as_ref(), &terminal).map_err(
            |error| ExecError::new(location, ExecErrorKind::BoundaryTerminal(error.to_string())),
        )?;
        Ok(Some(terminal))
    }
}

/// The operator-facing reason one Publish never reached an outcome.
fn publish_failure_reason(failure: &PublishFailure) -> String {
    format!("the Publish did not reach the destination: {failure}")
}
