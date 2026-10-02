//! Boundary Activation execution for the `awaken` command.
//!
//! The generic traversal decider delegates the engine-side Capture and
//! Publish crossings here, keeping their filesystem effects and durable
//! boundary outcomes together without changing when either is recorded.

use super::{Decided, Engine, ExecError, ExecErrorKind, Name, Sandbox};
use giwri_domain::{ActivationId, ContentDigest, RecordId, RecordKind};
use giwri_engine::{
    BoundaryCrossing, BoundaryFailure, PublishFailure, TerminalDisposition,
    record_boundary_terminal, safe_publish_disposition,
};
use giwri_grammar::{BoundarySummon, CaptureSummon, Disposition, PublishSummon, SlotKind};

/// One boundary Capture Activation's completed observation, as the decider
/// supplies it to a consumer.
///
/// This is a second producer map beside `Engine::resolutions` rather than a
/// second kind of resolution: a boundary Activation mints no
/// `ActivationResolution`, because that record's `basis` names the Waking
/// that produced the values and a boundary Activation has none. The recorded
/// Capture observation *is* the fact that resolved the slot, and it is what
/// dataflow routes by.
#[derive(Debug, Clone, Copy)]
pub(super) struct BoundaryCapture {
    pub(super) observation: RecordId,
    pub(super) tree: ContentDigest,
}

/// What one boundary Activation actually did at the mutable filesystem, for
/// the operator-facing report and the `--events` stream.
///
/// `created` is a count rather than the paths themselves because the paths are
/// already exact in the recorded `PublishAttempt`; what a stream consumer needs
/// is the anchor and the magnitude. `ambiguous` is carried beside the
/// disposition rather than derived from it, so a consumer never has to know
/// which disposition keyword means "the destination may have moved".
#[derive(Debug, Clone, Copy)]
pub(super) struct BoundaryProgress {
    pub(super) created: usize,
    pub(super) ambiguous: bool,
}

impl BoundaryProgress {
    /// The progress of a crossing that established nothing: refused before
    /// touching the filesystem, or one that produced no immutable value to
    /// route on.
    const NONE: Self = Self {
        created: 0,
        ambiguous: false,
    };
}

/// What one engine-side crossing reached, and — when it did not resolve — the
/// detail that has to outlive the process for anyone to say what happened.
struct Crossed {
    disposition: Disposition,
    progress: BoundaryProgress,
    failure: Option<CrossingFailure>,
}

impl Crossed {
    /// The ordinary pre-flight refusal: nothing was attempted or established.
    fn execution_failed(location: String, refusal: String) -> Self {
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
}

/// One crossing's durable failure detail before it receives identity/provenance.
struct CrossingFailure {
    location: String,
    refusal: String,
    established: Vec<std::path::PathBuf>,
}

impl<S: Sandbox> Engine<'_, '_, S> {
    /// The authority context this engine performs one boundary Activation's
    /// filesystem crossing under.
    ///
    /// Every engine-side crossing runs under this run's own continuation and
    /// executor identity, only the Activation differing between them, so the
    /// three call sites that used to state `self.continuation` and
    /// `self.executor_instance` themselves are the same fact repeated three
    /// times rather than three different facts.
    fn boundary_authority(&self, activation: ActivationId) -> giwri_domain::AuthorityContext {
        crate::provenance::boundary_authority(
            self.continuation,
            activation,
            self.executor_instance,
            self.config.project.id,
        )
    }
    /// Executes one engine-side boundary Activation: a mutable/immutable
    /// filesystem crossing performed here, in this process, under the invoking
    /// host credentials, with no Runtime, no sandbox, no Waking, no reuse
    /// substitution, no timeout, and no retry.
    ///
    /// None of that machinery is reachable from here, and deliberately so:
    /// `docs/boundary-summon-semantics.md` §§4–5 say a boundary Summon
    /// executes with none of it, and the way to keep that true is for this
    /// path not to exist beside a "just in case" branch into the Waking
    /// executor.
    pub(super) fn decide_boundary(
        &mut self,
        name: &Name,
        activation: ActivationId,
        boundary: &BoundarySummon,
    ) -> Result<Decided, ExecError> {
        let (crossing, crossed) = match boundary {
            BoundarySummon::Capture(capture) => (
                BoundaryCrossing::Capture,
                self.cross_capture(name, activation, capture),
            ),
            BoundarySummon::Publish(publish) => (
                BoundaryCrossing::Publish,
                self.cross_publish(name, activation, publish),
            ),
        };
        let Crossed {
            disposition,
            progress,
            failure,
        } = crossed;

        // Every boundary disposition but a resolved Capture is recorded as an
        // ordinary `TerminalDisposition`. A resolved Capture is not: its
        // observation *is* the operation, so the recorded `CaptureRecord`
        // caused by this Activation already says it completed, and a second
        // fact saying the same thing would be a second thing to keep in
        // agreement with it.
        if !matches!(
            (boundary, disposition),
            (BoundarySummon::Capture(_), Disposition::Resolved)
        ) {
            let terminal = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                activation,
                disposition,
            )
            .in_continuation(self.continuation);
            // A crossing that did not resolve records its detail beside the
            // disposition, in the one transaction: the disposition still
            // governs the frontier, and the detail is what lets `why boundary`
            // say which crossing, aimed where, refused how, having established
            // what — after the process that knew it is gone.
            let detail = failure.map(|detail| {
                BoundaryFailure::new(
                    RecordId::generate(RecordKind::BoundaryFailure),
                    activation,
                    crossing,
                    detail.location,
                    detail.refusal,
                    detail.established,
                    self.boundary_authority(activation),
                )
            });
            record_boundary_terminal(self.content, self.registry, detail.as_ref(), &terminal)
                .map_err(|error| {
                    ExecError::new(
                        format!("ritual.summon.{name}"),
                        ExecErrorKind::BoundaryTerminal(error.to_string()),
                    )
                })?;
        }

        self.boundaries.insert(name.clone(), progress);
        Ok(Decided {
            disposition,
            waking: None,
            boundary: Some(progress),
        })
    }

    /// Performs one explicit Capture Summon's observation.
    ///
    /// A fresh observation every Activation, because observing current mutable
    /// state is the operation's whole purpose; the instance-initial state is
    /// what `project.capture` is for. The selection refines the project grant
    /// and is refused at the located seam before the filesystem is touched if
    /// it would widen it.
    fn cross_capture(
        &mut self,
        name: &Name,
        activation: ActivationId,
        capture: &CaptureSummon,
    ) -> Crossed {
        let none = BoundaryProgress::NONE;
        // A Capture that did not observe established nothing: it either refused
        // before touching the filesystem or produced no immutable value, and in
        // neither case is there a path at a destination for anyone to route on.
        let failed = |engine: &mut Self, reason: String| {
            engine.diagnostics.insert(name.clone(), reason.clone());
            Crossed::execution_failed(capture.source.to_authored(), reason)
        };

        // §4: the Summon produces exactly one immutable slot "matching the
        // captured source kind". An engine-side Capture observes a subtree and
        // therefore always produces a tree, so a `file` slot names a value this
        // crossing cannot truthfully produce.
        let declared = self
            .graph
            .ritual()
            .summons
            .get(name)
            .expect("traverse only ever decides a declared Summon of the same graph")
            .slots
            .values()
            .next()
            .map(|slot| slot.kind)
            .expect("a Capture Summon declares exactly one slot");
        if declared != SlotKind::Tree {
            return failed(
                self,
                format!(
                    "the Capture of '{}' observes a subtree and produces a tree, which does not \
                     match the declared '{declared}' slot",
                    capture.source.to_authored()
                ),
            );
        }

        let authority = self.boundary_authority(activation);
        match giwri_engine::capture_within_at(
            self.anchor,
            self.config,
            capture,
            authority,
            self.content,
            self.registry,
        ) {
            Ok(outcome) => {
                self.captures.insert(
                    name.clone(),
                    BoundaryCapture {
                        observation: outcome.record().id(),
                        tree: outcome.tree(),
                    },
                );
                Crossed {
                    disposition: Disposition::Resolved,
                    progress: none,
                    failure: None,
                }
            }
            Err(failure) => failed(self, failure.to_string()),
        }
    }

    /// The crossing a Publish becomes when the project root has stopped naming
    /// the directory this invocation is holding, or `None` when it still does.
    ///
    /// Stated as its own step because it is its own decision: nothing has been
    /// attempted, nothing was established, and the honest disposition is the
    /// ordinary one a graph routes on rather than any kind of ambiguity.
    fn displaced_before_crossing(&mut self, name: &Name, aimed: &str) -> Option<Crossed> {
        let displaced = self.anchor.confirm().err()?;
        let reason = displaced.to_string();
        self.diagnostics.insert(name.clone(), reason.clone());
        Some(Crossed::execution_failed(aimed.to_owned(), reason))
    }

    /// Performs one Publish Summon's safe, create-only application of an
    /// immutable value to the mutable project destination.
    fn cross_publish(
        &mut self,
        name: &Name,
        activation: ActivationId,
        publish: &PublishSummon,
    ) -> Crossed {
        let aimed = publish.destination.to_authored();
        // A Publish whose source value never came into existence is a *runtime*
        // outcome of this crossing, not a contradiction in the definition and
        // not a reason to abort the process. Static validation proves
        // `publish.from` names a declared file-or-tree slot of a declared
        // Summon; it says nothing about whether that Summon resolved, and a
        // routing policy is free to activate this Publish for a producer that
        // failed, was abandoned, or was skipped. So the missing value becomes
        // the ordinary recorded boundary failure every other refusal here
        // becomes, with nothing established, because nothing was.
        let source = match self.produced_value(name, &publish.from) {
            Ok(supplied) => supplied.value,
            Err(error) => {
                let reason = error.to_string();
                self.diagnostics.insert(name.clone(), reason.clone());
                return Crossed::execution_failed(aimed, reason);
            }
        };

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
        // with, and that is the moment this states. A second confirmation
        // afterwards would be asking about an interval nothing resolves a name
        // in.
        if let Some(refused) = self.displaced_before_crossing(name, &aimed) {
            return refused;
        }
        let destination = self.project_root.join(publish.destination.path().as_str());
        let authority = self.boundary_authority(activation);
        let applied = if matches!(source.kind(), giwri_domain::TreeEntryKind::Directory) {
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
        };

        // The authored destination, not the host path composed above: the
        // spelling an operator can look up in the definition is the same on
        // every machine that runs the graph.
        match applied {
            Ok(outcome) => {
                let disposition = safe_publish_disposition(outcome.outcome());
                let failure = (disposition != Disposition::Resolved).then(|| {
                    self.diagnostics
                        .insert(name.clone(), outcome.outcome().to_string());
                    CrossingFailure {
                        location: aimed,
                        refusal: outcome.outcome().to_string(),
                        // §6's progress facts: exactly what an ambiguous
                        // Publish did establish before it lost certainty.
                        established: outcome.outcome().created().to_vec(),
                    }
                });
                Crossed {
                    disposition,
                    progress: BoundaryProgress {
                        created: outcome.outcome().created().len(),
                        ambiguous: disposition == Disposition::PublishAmbiguous,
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
                self.diagnostics.insert(name.clone(), refusal.clone());
                let established = failure
                    .unrecorded()
                    .map_or_else(Vec::new, |(outcome, _)| outcome.created().to_vec());
                let ambiguous = !established.is_empty();
                Crossed {
                    disposition: if ambiguous {
                        Disposition::PublishAmbiguous
                    } else {
                        Disposition::ExecutionFailed
                    },
                    progress: BoundaryProgress {
                        created: established.len(),
                        ambiguous,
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
}

/// The operator-facing reason one Publish never reached an outcome.
fn publish_failure_reason(failure: &PublishFailure) -> String {
    format!("the Publish did not reach the destination: {failure}")
}
