//! Located rejections raised while composing `giwri-engine` into `awaken`,
//! `capture`, and `publish`: entry selection, the dataflow this CLI resolves
//! itself while walking the graph, sandbox availability, and the execution,
//! Capture, and Publish infrastructure failures those crates report.
//!
//! Every variant follows the same house style as [`crate::cli_error::CliError`]:
//! a located message naming the construct that failed. Foreign error types this
//! crate does not own (`giwri-engine`, `giwri-sandbox`, `giwri-store`) are carried
//! as their rendered `Display` text rather than the value itself, matching
//! [`crate::cli_error::CliErrorKind::UnreadableFile`]'s existing precedent for a
//! wrapped error that is not `Clone`/`Eq`.

use std::fmt;

/// What this CLI's own execution composition rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecErrorKind {
    /// `--entry` named something this Ritual does not declare as an entry.
    UndeclaredEntry(String),
    /// This Ritual declares several entries and none was selected.
    NoEntrySelected(Vec<String>),
    /// `--entry` was given a value that is not a valid authored name.
    InvalidEntryName(String),
    /// The graph declares a producer this traversal cannot route through: V1
    /// has no runtime expansion, so a Gather ends an `awaken` invocation here
    /// rather than mid-execution.
    UndecidableProducer(String),
    /// The selected branch declares typed control or value semantics this
    /// executor cannot honor, so admission must stop before Capture.
    UnsupportedExecution(String),
    /// The derived edges admit no order to walk. Validation rejects cycles,
    /// so reaching this from a validated graph would itself be a bug.
    GraphUnorderable(String),
    /// An `evidence-from` input binding was routed. Recovery dataflow from
    /// retained failure evidence is not implemented by this slice; only
    /// ordinary `from` (`resolved`) inputs are.
    UnsupportedEvidenceInput { producer: String, consumer: String },
    /// A `collection` slot was routed into a downstream input. This slice
    /// resolves `file`/`tree` dataflow only.
    UnsupportedCollectionInput { producer: String, slot: String },
    /// A consumer was activated for a value its producer never produced.
    ///
    /// Static validation proves a `from` names a declared Summon and a declared
    /// slot; it does not — and cannot — prove that the producer *resolved*. A
    /// routing policy may activate a successor for any disposition its producer
    /// reaches, `execution_failed` included, so a graph is free to route a
    /// failed producer into a consumer that wants its value. The value is not
    /// there, and that is a truthful runtime outcome of this Activation rather
    /// than a contradiction in the definition.
    UnavailableSourceValue {
        /// The producer whose value was wanted.
        producer: String,
        /// The slot of it that was wanted.
        slot: String,
        /// What the producer did instead of producing it.
        instead: String,
    },
    /// The admission Capture and `GraphInstance`/root-continuation boundary
    /// could not be completed, so graph execution never began. This is an
    /// instance-admission failure, not a failed Activation or Waking outcome.
    GraphInstanceAdmission(String),
    /// A `GraphInstance`, continuation, or Activation provenance fact could not
    /// be made durable, so execution cannot safely continue.
    ExecutionProvenance(String),
    /// The bound history could not associate a valid matching `RitualRevision`
    /// with this execution definition.
    RitualRevisionAssociation(String),
    /// Automatic association could not decide and headless execution supplied
    /// no explicit matching revision or unlinked choice.
    RitualRevisionAssociationChoiceRequired(String),
    /// An interactive operator cancelled the required association choice.
    RitualRevisionAssociationCancelled,
    /// The declared inputs of one Activation could not be composed into one
    /// coherent execution view.
    InputResolution(String),
    /// The declared inputs of one Activation contradict each other.
    InputConflicted(String),
    /// A boundary Activation's terminal disposition could not be recorded.
    ///
    /// Distinct from the disposition itself: a Capture that could not observe
    /// its source and a Publish that refused a collision both *reached* a
    /// disposition, and this is the record path for that disposition failing.
    BoundaryTerminal(String),
    /// The private execution view could not be staged.
    ExecutionStaging(String),
    /// The bootstrap Runtime an unsandboxed attempt would run under (R3)
    /// could not be durably resolved.
    ExecutionRuntimeUnavailable(String),
    /// The recorded histories could not be read, so exact-reuse planning
    /// reached no answer. Deliberately not a miss: no Waking was authorized
    /// and nothing was recorded about a search that did not happen.
    ExecutionReuseLookup(String),
    /// A Waking could not be made authoritative.
    ExecutionAuthorization(String),
    /// A substitution group could not be made authoritative. Nothing ran and
    /// the Activation is exactly as unresolved as it was.
    ExecutionSubstitution(String),
    /// An authorized Waking's outcome could not be observed.
    ExecutionUnobserved(String),
    /// The `--events` stream could not be written. The stream is a machine
    /// contract: a consumer must be able to distinguish a complete stream
    /// from one truncated by a broken pipe, so a failed write fails the
    /// command rather than silently producing success over a partial stream.
    EventStream(String),
    /// Kernel-enforced isolation is unavailable on this host and
    /// `--unsandboxed` was not given.
    SandboxUnavailable(String),
    /// The packaged sandbox helper is not one the host will confine — it is a
    /// symlink, not root-owned, or writable by an unprivileged user — so it is
    /// refused as a tamper indicator rather than trusted to isolate a payload.
    SandboxHelperUnauthenticated(String),
    /// The selected sandbox helper is not one the host will confine, and its
    /// origin — an override, or a development build — makes that an ordinary
    /// fact about where it came from rather than a tamper indicator: no
    /// `AppArmor` profile attaches to either path, so neither can carry the
    /// kernel boundary. Refused rather than warned about, because running a
    /// payload through it would record `SandboxKind::LinuxNamespaces` for an
    /// attempt that had no such boundary; the operator's remedy is to install
    /// the packaged helper, or to select the unsandboxed realization on
    /// purpose so the evidence says what actually happened.
    SandboxHelperUnconfined {
        origin: String,
        path: String,
        diagnosis: String,
    },
    /// An explicit Capture selection would observe content the project's own
    /// Capture grant does not authorize.
    CaptureRefinement(String),
    /// The mutable project root could not be observed truthfully.
    CaptureObservation(String),
    /// A Capture observation could not be canonicalized.
    CaptureEncoding(String),
    /// A Capture observation could not become durable or authoritative.
    CaptureStorage(String),
    /// The project root pathname stopped naming the directory the Capture
    /// anchored itself to, so its stages did not describe one project.
    CaptureDisplacedRoot(String),
    /// The effective unmapped policy is `refuse` and the project's Capture
    /// grant left a node beneath the root unspoken for, so the admission
    /// Capture recorded nothing and no entry ran.
    ///
    /// Deliberately not folded into [`Self::GraphInstanceAdmission`]: an
    /// admission that could not complete and one that was refused by a policy
    /// the operator set are different things to be told, and the second names a
    /// file to edit.
    CaptureUnmappedRefused(String),
    /// The immutable tree named for Publish could not be fully produced.
    PublishSource(String),
    /// The Publish destination could not be inspected.
    PublishDestination(String),
    /// A Publish attempt could not be canonicalized.
    PublishEncoding(String),
    /// A Publish attempt could not become durable or authoritative.
    PublishStorage(String),
    /// A Publish changed the destination and then could not record the attempt
    /// that describes the change.
    ///
    /// Distinct from [`Self::PublishStorage`] on purpose. Safe Publish never
    /// rolls back, so this is not "the operation failed" — it is "the operation
    /// happened and history does not know". An operator reading the two the same
    /// way would go looking for an untouched destination and find files there.
    PublishUnrecorded(String),
    /// `publish` was given a flag combination no publication mode admits — a
    /// `--base` where the mode has nothing to reconcile against, or a merge
    /// with no base to reconcile from.
    PublishModeUsage(String),
    /// `publish` was asked to apply preserved content of a kind it does not
    /// publish. Safe Publish consumes one immutable file or tree; the refusal
    /// lands before any destination mutation and names the kind that was
    /// actually resolved.
    UnpublishableContentKind(String),
    /// A `publish` operand — the positional `<content-ref>` or the `--base`
    /// flag — is neither a bare 64-hex content id nor a canonical digest.
    ///
    /// Both operands are parsed by the same closure, and a message that always
    /// named `<content-ref>` was the closure's own shape leaking into the
    /// answer: a reader who typed a bad `--base` would be told the wrong
    /// argument was at fault. `operand` is the flag name as the operator wrote
    /// it, so the message names what they actually got wrong.
    MalformedContentRef {
        /// `"<content-ref>"` or `"--base"`.
        operand: &'static str,
        /// What the parser said.
        message: String,
    },
    /// `why waking`/`why activation`/`why input-conflict`: the given value is
    /// not a durable observation identity at all.
    MalformedObservationId {
        /// What kind of identity the question wanted.
        expected: &'static str,
        /// What was given.
        value: String,
    },
    /// `why runtime-resolution`: the given value is not a `kind:uuid` record
    /// identity at all.
    MalformedRuntimeResolutionId {
        /// What was given.
        value: String,
        /// What the parser said.
        detail: String,
    },
    /// `why graph-instance`: the value is not a family-tagged durable record
    /// identity.
    MalformedGraphInstanceId {
        /// What was given.
        value: String,
        /// The identity parser's diagnosis.
        detail: String,
    },
    /// `why waking`: no admitted Waking record names this attempt.
    UnknownWaking(String),
    /// `why activation`: no admitted record mentions this Activation.
    UnknownActivation(String),
    /// `why runtime-resolution`: no admitted `RuntimeResolution` or
    /// `RuntimeResolutionResult` record names this identity.
    UnknownRuntimeResolution(String),
    /// `why graph-instance`: no admitted `GraphInstance` has this identity.
    UnknownGraphInstance(String),
    /// `awaken --secret`: the given value is not `<reference>=<VARIABLE>`, or
    /// names a reference that is not a valid authored name.
    MalformedSecretSelection(String),
    /// `awaken --argument`: the selection is malformed, duplicated, unknown,
    /// missing, or does not satisfy its declared JSON shape.
    InvocationArgument(String),
    /// The given identity names a recorded fact of a family the question is
    /// not about — a Waking handed to `why activation`, or the reverse.
    RecordKindMismatch {
        /// The identity that was given.
        value: String,
        /// The kind the question is about.
        asked: &'static str,
        /// The kind the recorded facts say it actually is.
        found: &'static str,
    },
    /// `why input-conflict`: the Activation exists and no contradiction
    /// terminalized it.
    ActivationNotConflicted {
        /// The Activation that was asked about.
        activation: String,
        /// The frontier row its recorded facts put it on instead.
        state: &'static str,
    },
    /// The Activation asked about crossed no filesystem boundary — no Capture
    /// observation and no Publish attempt names it.
    ActivationNotBoundary {
        /// The Activation that was asked about.
        activation: String,
        /// The frontier row its recorded facts put it on instead.
        state: &'static str,
    },
    /// Recorded history could not be read back, so no question about it can be
    /// answered truthfully.
    UnreadableRecordedHistory(String),
    /// The shared engine substrate beneath `--project` could not be opened.
    Storage(String),
    /// `reclaim runtime-cache`: the operator asked for an idle threshold this
    /// surface will not act on.
    IdleThresholdRefused(String),
    /// `reclaim runtime-cache`: the project's one exclusive registry handle is
    /// held by something else.
    RegistryBusy(String),
    /// `reclaim runtime-cache`: the recorded history explaining the cache
    /// could not be read, so nothing may be released.
    ReclaimHistoryUnreadable(String),
    /// `reclaim runtime-cache`: the exclusive hold that keeps a reclamation
    /// from overlapping a provider write could not be taken, so nothing was
    /// assessed and nothing was staged.
    ///
    /// Its own code rather than the unreadable-history one, because the two
    /// send an operator to different places: a history that will not read is a
    /// question about the project's records, and a hold that will not be taken
    /// is a question about the lock entry in the cache directory.
    ReclaimUnsynchronized(String),
    /// `reclaim objects`: a complete local-CAS inventory or history walk was
    /// refused, so no unproven subset was removed.
    ReclaimObjectsRefused(String),
}

// clone-accepted: owner-decision: the entry-selection messages (UndeclaredEntry, NoEntrySelected) are worded identically to giwri-engine's TraversalError; should the CLI's ExecErrorKind wrap or delegate to TraversalError's Display instead of restating it, or is the CLI wording meant to drift independently of the engine's?
impl fmt::Display for ExecErrorKind {
    #[allow(clippy::too_many_lines)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UndeclaredEntry(name) => {
                write!(f, "'{name}' is not a declared entry of this Ritual")
            }
            Self::NoEntrySelected(declared) => write!(
                f,
                "this Ritual declares {} entries and an invocation must select at least one of: {}",
                declared.len(),
                declared.join(", ")
            ),
            Self::InvalidEntryName(message) => {
                write!(f, "'--entry' is not a valid name: {message}")
            }
            Self::UndecidableProducer(name) => write!(
                f,
                "'{name}' is not a Summon, and only a Summon reaches a terminal disposition \
                 awaken can route on"
            ),
            Self::UnsupportedExecution(message) => f.write_str(message),
            Self::GraphUnorderable(remaining) => {
                write!(f, "the derived edges admit no order over {remaining}")
            }
            Self::UnsupportedEvidenceInput { producer, consumer } => write!(
                f,
                "'{consumer}' routes an evidence-from input from '{producer}', which this slice \
                 does not resolve"
            ),
            Self::UnsupportedCollectionInput { producer, slot } => write!(
                f,
                "'{producer}.{slot}' is a collection slot, which this slice does not route into \
                 a downstream input"
            ),
            Self::UnavailableSourceValue {
                producer,
                slot,
                instead,
            } => write!(
                f,
                "'{producer}.{slot}' has no value to route: '{producer}' {instead} rather than \
                 producing one"
            ),
            Self::GraphInstanceAdmission(message) => write!(
                f,
                "GraphInstance admission did not complete, so no entry ran: \
                 {message}"
            ),
            Self::ExecutionProvenance(message) => write!(
                f,
                "execution provenance could not be made durable, so no later work may proceed: {message}"
            ),
            Self::RitualRevisionAssociation(message) => write!(
                f,
                "RitualRevision association was refused before Capture: {message}"
            ),
            Self::RitualRevisionAssociationChoiceRequired(message) => write!(
                f,
                "RitualRevision association needs an explicit choice before Capture: {message}"
            ),
            Self::RitualRevisionAssociationCancelled => write!(
                f,
                "RitualRevision association was cancelled; no Capture or execution history was written"
            ),
            Self::InputResolution(message) => write!(f, "input resolution failed: {message}"),
            Self::InputConflicted(message) => {
                write!(f, "the declared inputs contradict: {message}")
            }
            Self::BoundaryTerminal(message) => write!(
                f,
                "the boundary Activation's terminal disposition could not be recorded: {message}"
            ),
            Self::EventStream(message) => write!(
                f,
                "the --events stream could not be written: {message}; the emitted lines are \
                 not the complete event stream"
            ),
            Self::SandboxUnavailable(message) => write!(
                f,
                "kernel-enforced isolation is unavailable on this host: {message}; run under the \
                 weak, unsandboxed bootstrap Runtime realization instead, or provide a host that \
                 supports user, mount, and PID namespaces plus Landlock"
            ),
            Self::SandboxHelperUnauthenticated(message) => write!(
                f,
                "the packaged sandbox helper is not one this host will confine: {message}; a \
                 packaged helper must be a root-owned, non-symlink file no unprivileged user can \
                 replace, or a payload could run outside the kernel boundary"
            ),
            Self::SandboxHelperUnconfined {
                origin,
                path,
                diagnosis,
            } => write!(
                f,
                "the {origin} sandbox helper at {path} is not one this host will confine: \
                 {diagnosis}; a helper the host will not confine cannot establish the kernel \
                 boundary a sandboxed Waking claims, so install the packaged helper under its \
                 profile, or select the weak, unsandboxed bootstrap Runtime realization \
                 deliberately and let the Waking record that it ran without one"
            ),
            // Every one of these wraps a foreign crate's own, already
            // located `Display` rendering (the executor, sandbox, Capture,
            // and Publish infrastructure failures this module composes),
            // and this module adds nothing beyond `ExecError`'s own
            // location prefix, so one rendering serves all of them.
            Self::ExecutionStaging(message)
            | Self::ExecutionRuntimeUnavailable(message)
            | Self::ExecutionReuseLookup(message)
            | Self::ExecutionAuthorization(message)
            | Self::ExecutionSubstitution(message)
            | Self::ExecutionUnobserved(message)
            | Self::CaptureRefinement(message)
            | Self::CaptureObservation(message)
            | Self::CaptureEncoding(message)
            | Self::CaptureStorage(message)
            | Self::CaptureDisplacedRoot(message)
            | Self::CaptureUnmappedRefused(message)
            | Self::PublishSource(message)
            | Self::PublishDestination(message)
            | Self::PublishEncoding(message)
            | Self::PublishStorage(message)
            | Self::PublishUnrecorded(message)
            | Self::PublishModeUsage(message)
            // Both reclamation refusals below are the library's own already
            // -explanatory prose, so they render the same way for the same
            // reason: this module adds nothing beyond `ExecError`'s location.
            | Self::IdleThresholdRefused(message)
            | Self::ReclaimHistoryUnreadable(message)
            | Self::ReclaimUnsynchronized(message)
            | Self::ReclaimObjectsRefused(message) => write!(f, "{message}"),
            Self::UnpublishableContentKind(message) => {
                write!(
                    f,
                    "safe Publish applies one immutable file or tree: {message}"
                )
            }
            Self::MalformedContentRef { operand, message } => {
                write!(f, "'{operand}' does not name a value: {message}")
            }
            Self::MalformedObservationId { expected, value } => write!(
                f,
                "'{value}' does not name a durable observation: {expected} identities are \
                 version 7 UUIDs"
            ),
            Self::MalformedRuntimeResolutionId { value, detail }
            | Self::MalformedGraphInstanceId { value, detail } => write!(
                f,
                "'{value}' does not name a durable record identity: {detail}"
            ),
            Self::UnknownWaking(id) => {
                write!(f, "no recorded Waking is identified by '{id}'")
            }
            Self::UnknownActivation(id) => {
                write!(
                    f,
                    "no recorded fact mentions an Activation identified by '{id}'"
                )
            }
            Self::UnknownRuntimeResolution(id) => write!(
                f,
                "no recorded RuntimeResolution or RuntimeResolutionResult is identified by '{id}'"
            ),
            Self::UnknownGraphInstance(id) => {
                write!(f, "no recorded GraphInstance is identified by '{id}'")
            }
            Self::MalformedSecretSelection(value) => write!(
                f,
                "'--secret' must be '<reference>=<VARIABLE>': '{value}' is not"
            ),
            Self::InvocationArgument(message) => f.write_str(message),
            Self::RecordKindMismatch {
                value,
                asked,
                found,
            } => write!(
                f,
                "'{value}' identifies a recorded fact of the {found} family, and this question \
                 is about the {asked} family"
            ),
            Self::ActivationNotConflicted { activation, state } => write!(
                f,
                "no input-conflict fact terminalized Activation '{activation}'; its recorded \
                 facts leave it '{state}'"
            ),
            Self::ActivationNotBoundary { activation, state } => write!(
                f,
                "no boundary crossing was recorded for Activation '{activation}'; its recorded \
                 facts leave it '{state}'"
            ),
            Self::UnreadableRecordedHistory(message) => {
                write!(f, "recorded history could not be read: {message}")
            }
            Self::Storage(message) => write!(f, "could not open the engine substrate: {message}"),
            Self::RegistryBusy(message) => write!(
                f,
                "another giwri invocation holds this project's record registry, and reclamation \
                 needs it exclusively; wait for that invocation to finish and ask again \
                 ({message})"
            ),
        }
    }
}

/// A rejection of an `awaken`/`capture`/`publish` invocation, located at the
/// construct that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecError {
    location: String,
    kind: ExecErrorKind,
}

impl ExecError {
    #[must_use]
    pub fn new(location: impl Into<String>, kind: ExecErrorKind) -> Self {
        Self {
            location: location.into(),
            kind,
        }
    }

    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &ExecErrorKind {
        &self.kind
    }
}

impl fmt::Display for ExecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for ExecError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_errors_render_their_location_and_kind() {
        let error = ExecError::new("--entry", ExecErrorKind::UndeclaredEntry("x".to_owned()));
        assert_eq!(error.location(), "--entry");
        assert_eq!(
            error.kind(),
            &ExecErrorKind::UndeclaredEntry("x".to_owned())
        );
        assert_eq!(
            error.to_string(),
            "--entry: 'x' is not a declared entry of this Ritual"
        );
    }

    #[test]
    // One entry per variant, and the table is the point: a rendering that
    // changed silently is what this catches, so it grows with the vocabulary
    // rather than being split into halves nobody reads together.
    #[allow(clippy::too_many_lines)]
    fn every_exec_error_kind_has_a_stable_message() {
        let cases: Vec<(ExecErrorKind, &str)> = vec![
            (
                ExecErrorKind::NoEntrySelected(vec!["a".to_owned(), "b".to_owned()]),
                "this Ritual declares 2 entries and an invocation must select at least one of: a, b",
            ),
            (
                ExecErrorKind::InvalidEntryName("empty".to_owned()),
                "'--entry' is not a valid name: empty",
            ),
            (
                ExecErrorKind::UndecidableProducer("gather".to_owned()),
                "'gather' is not a Summon, and only a Summon reaches a terminal disposition \
                 awaken can route on",
            ),
            (
                ExecErrorKind::GraphUnorderable("a, b".to_owned()),
                "the derived edges admit no order over a, b",
            ),
            (
                ExecErrorKind::UnsupportedEvidenceInput {
                    producer: "build".to_owned(),
                    consumer: "diagnose".to_owned(),
                },
                "'diagnose' routes an evidence-from input from 'build', which this slice does \
                 not resolve",
            ),
            (
                ExecErrorKind::UnsupportedCollectionInput {
                    producer: "list".to_owned(),
                    slot: "items".to_owned(),
                },
                "'list.items' is a collection slot, which this slice does not route into a \
                 downstream input",
            ),
            (
                ExecErrorKind::GraphInstanceAdmission("the root is unreadable".to_owned()),
                "GraphInstance admission did not complete, so no entry ran: the \
                 root is unreadable",
            ),
            (
                ExecErrorKind::ExecutionProvenance("the Activation record failed".to_owned()),
                "execution provenance could not be made durable, so no later work may proceed: \
                 the Activation record failed",
            ),
            (
                ExecErrorKind::RitualRevisionAssociation("wrong Grimoire".to_owned()),
                "RitualRevision association was refused before Capture: wrong Grimoire",
            ),
            (
                ExecErrorKind::RitualRevisionAssociationChoiceRequired("use --unlinked".to_owned()),
                "RitualRevision association needs an explicit choice before Capture: use \
                 --unlinked",
            ),
            (
                ExecErrorKind::RitualRevisionAssociationCancelled,
                "RitualRevision association was cancelled; no Capture or execution history was \
                 written",
            ),
            (
                ExecErrorKind::InputResolution("bad".to_owned()),
                "input resolution failed: bad",
            ),
            (
                ExecErrorKind::InputConflicted("bad".to_owned()),
                "the declared inputs contradict: bad",
            ),
            (
                ExecErrorKind::BoundaryTerminal("bad".to_owned()),
                "the boundary Activation's terminal disposition could not be recorded: bad",
            ),
            (ExecErrorKind::ExecutionStaging("bad".to_owned()), "bad"),
            (
                ExecErrorKind::ExecutionRuntimeUnavailable("bad".to_owned()),
                "bad",
            ),
            (ExecErrorKind::ExecutionReuseLookup("bad".to_owned()), "bad"),
            (
                ExecErrorKind::ExecutionAuthorization("bad".to_owned()),
                "bad",
            ),
            (
                ExecErrorKind::ExecutionSubstitution("bad".to_owned()),
                "bad",
            ),
            (ExecErrorKind::ExecutionUnobserved("bad".to_owned()), "bad"),
            (
                ExecErrorKind::EventStream("broken pipe".to_owned()),
                "the --events stream could not be written: broken pipe; the emitted lines \
                 are not the complete event stream",
            ),
            (
                ExecErrorKind::SandboxUnavailable("no landlock".to_owned()),
                "kernel-enforced isolation is unavailable on this host: no landlock; run under \
                 the weak, unsandboxed bootstrap Runtime realization instead, or provide a host \
                 that supports user, mount, and PID namespaces plus Landlock",
            ),
            (
                ExecErrorKind::SandboxHelperUnauthenticated("world-writable".to_owned()),
                "the packaged sandbox helper is not one this host will confine: world-writable; a \
                 packaged helper must be a root-owned, non-symlink file no unprivileged user can \
                 replace, or a payload could run outside the kernel boundary",
            ),
            (
                ExecErrorKind::SandboxHelperUnconfined {
                    origin: "development".to_owned(),
                    path: "/build/giwri-sandbox-helper".to_owned(),
                    diagnosis: "owned by uid 1000, not root".to_owned(),
                },
                "the development sandbox helper at /build/giwri-sandbox-helper is not one this \
                 host will confine: owned by uid 1000, not root; a helper the host will not \
                 confine cannot establish the kernel boundary a sandboxed Waking claims, so \
                 install the packaged helper under its profile, or select the weak, unsandboxed \
                 bootstrap Runtime realization deliberately and let the Waking record that it \
                 ran without one",
            ),
            (
                ExecErrorKind::Storage("bad".to_owned()),
                "could not open the engine substrate: bad",
            ),
            (
                ExecErrorKind::RegistryBusy("held by pid 41".to_owned()),
                "another giwri invocation holds this project's record registry, and reclamation \
                 needs it exclusively; wait for that invocation to finish and ask again \
                 (held by pid 41)",
            ),
        ];
        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    /// The two boundary crossings' rejections: Capture and Publish wrap their
    /// infrastructure's own located renderings, and the one refusal among
    /// them states its own law.
    #[test]
    fn every_boundary_crossing_exec_error_kind_has_a_stable_message() {
        let cases: Vec<(ExecErrorKind, &str)> = vec![
            (ExecErrorKind::CaptureRefinement("bad".to_owned()), "bad"),
            (ExecErrorKind::CaptureObservation("bad".to_owned()), "bad"),
            (ExecErrorKind::CaptureEncoding("bad".to_owned()), "bad"),
            (ExecErrorKind::CaptureStorage("bad".to_owned()), "bad"),
            (ExecErrorKind::CaptureDisplacedRoot("bad".to_owned()), "bad"),
            (
                ExecErrorKind::CaptureUnmappedRefused("bad".to_owned()),
                "bad",
            ),
            (ExecErrorKind::PublishSource("bad".to_owned()), "bad"),
            (ExecErrorKind::PublishDestination("bad".to_owned()), "bad"),
            (ExecErrorKind::PublishEncoding("bad".to_owned()), "bad"),
            (ExecErrorKind::PublishStorage("bad".to_owned()), "bad"),
            (ExecErrorKind::PublishUnrecorded("bad".to_owned()), "bad"),
            (ExecErrorKind::PublishModeUsage("bad".to_owned()), "bad"),
            (
                ExecErrorKind::UnavailableSourceValue {
                    producer: "build".to_owned(),
                    slot: "artifacts".to_owned(),
                    instead: "did not resolve".to_owned(),
                },
                "'build.artifacts' has no value to route: 'build' did not resolve rather than \
                 producing one",
            ),
            (
                ExecErrorKind::UnpublishableContentKind(
                    "'aa' resolved to record content".to_owned(),
                ),
                "safe Publish applies one immutable file or tree: 'aa' resolved to record content",
            ),
            (
                ExecErrorKind::MalformedContentRef {
                    operand: "<content-ref>",
                    message: "bad".to_owned(),
                },
                "'<content-ref>' does not name a value: bad",
            ),
            (
                ExecErrorKind::MalformedContentRef {
                    operand: "--base",
                    message: "bad".to_owned(),
                },
                "'--base' does not name a value: bad",
            ),
        ];
        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    /// The `why` family's recorded-history rejections state which identity
    /// failed and, for a family mismatch, both kinds involved.
    #[test]
    fn every_recorded_history_exec_error_kind_has_a_stable_message() {
        let cases: Vec<(ExecErrorKind, &str)> = vec![
            (
                ExecErrorKind::MalformedObservationId {
                    expected: "Waking",
                    value: "nope".to_owned(),
                },
                "'nope' does not name a durable observation: Waking identities are version 7 \
                 UUIDs",
            ),
            (
                ExecErrorKind::UnknownWaking("018f".to_owned()),
                "no recorded Waking is identified by '018f'",
            ),
            (
                ExecErrorKind::UnknownActivation("018f".to_owned()),
                "no recorded fact mentions an Activation identified by '018f'",
            ),
            (
                ExecErrorKind::MalformedRuntimeResolutionId {
                    value: "nope".to_owned(),
                    detail: "record identity must be written as `kind:uuid`".to_owned(),
                },
                "'nope' does not name a durable record identity: record identity must be \
                 written as `kind:uuid`",
            ),
            (
                ExecErrorKind::MalformedGraphInstanceId {
                    value: "nope".to_owned(),
                    detail: "record identity must be written as `kind:uuid`".to_owned(),
                },
                "'nope' does not name a durable record identity: record identity must be \
                 written as `kind:uuid`",
            ),
            (
                ExecErrorKind::UnknownRuntimeResolution("018f".to_owned()),
                "no recorded RuntimeResolution or RuntimeResolutionResult is identified by \
                 '018f'",
            ),
            (
                ExecErrorKind::UnknownGraphInstance("graph_instance:018f".to_owned()),
                "no recorded GraphInstance is identified by 'graph_instance:018f'",
            ),
            (
                ExecErrorKind::MalformedSecretSelection("agent-api".to_owned()),
                "'--secret' must be '<reference>=<VARIABLE>': 'agent-api' is not",
            ),
            (
                ExecErrorKind::InvocationArgument("invalid selection".to_owned()),
                "invalid selection",
            ),
            (
                ExecErrorKind::RecordKindMismatch {
                    value: "018f".to_owned(),
                    asked: "Activation",
                    found: "Waking",
                },
                "'018f' identifies a recorded fact of the Waking family, and this question is \
                 about the Activation family",
            ),
            (
                ExecErrorKind::ActivationNotConflicted {
                    activation: "018f".to_owned(),
                    state: "resolved",
                },
                "no input-conflict fact terminalized Activation '018f'; its recorded facts \
                 leave it 'resolved'",
            ),
            (
                ExecErrorKind::ActivationNotBoundary {
                    activation: "018f".to_owned(),
                    state: "resolved",
                },
                "no boundary crossing was recorded for Activation '018f'; its recorded facts \
                 leave it 'resolved'",
            ),
            (
                ExecErrorKind::UnreadableRecordedHistory("bad".to_owned()),
                "recorded history could not be read: bad",
            ),
        ];
        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    /// `docs/runtime-environment-and-secret-semantics.md` migrates
    /// `--unsandboxed` into Runtime-selection vocabulary: an operator reading
    /// the sandbox-refusal advice this crate renders is told about the weak,
    /// unsandboxed bootstrap Runtime realization, never told to type the
    /// deprecated flag. The flag itself stays functional (`cli.rs` still
    /// parses it); this is the wording half of the migration.
    #[test]
    fn the_sandbox_refusal_advice_no_longer_recommends_the_deprecated_flag() {
        let advice = ExecErrorKind::SandboxUnavailable("no landlock".to_owned()).to_string();
        assert!(
            !advice.contains("--unsandboxed"),
            "advice should point at Runtime selection, not the deprecated flag: {advice}"
        );
        assert!(advice.contains("unsandboxed bootstrap Runtime realization"));
    }

    /// A scan over every stable rendering this crate emits, plus the sandbox
    /// helper's own shadowed-development warning: after the migration, no
    /// operator-facing string recommends the deprecated `--unsandboxed` flag.
    /// A future variant that quietly reintroduces the recommendation fails
    /// this test rather than being noticed only in a changelog.
    #[test]
    fn no_operator_facing_string_recommends_the_deprecated_flag() {
        let kinds: Vec<ExecErrorKind> = vec![
            ExecErrorKind::UndeclaredEntry("x".to_owned()),
            ExecErrorKind::NoEntrySelected(vec!["a".to_owned()]),
            ExecErrorKind::InvalidEntryName("bad".to_owned()),
            ExecErrorKind::UndecidableProducer("gather".to_owned()),
            ExecErrorKind::GraphUnorderable("a, b".to_owned()),
            ExecErrorKind::UnsupportedEvidenceInput {
                producer: "build".to_owned(),
                consumer: "diagnose".to_owned(),
            },
            ExecErrorKind::UnsupportedCollectionInput {
                producer: "list".to_owned(),
                slot: "items".to_owned(),
            },
            ExecErrorKind::GraphInstanceAdmission("bad".to_owned()),
            ExecErrorKind::ExecutionProvenance("bad".to_owned()),
            ExecErrorKind::RitualRevisionAssociation("bad".to_owned()),
            ExecErrorKind::RitualRevisionAssociationChoiceRequired("bad".to_owned()),
            ExecErrorKind::RitualRevisionAssociationCancelled,
            ExecErrorKind::InputResolution("bad".to_owned()),
            ExecErrorKind::InputConflicted("bad".to_owned()),
            ExecErrorKind::BoundaryTerminal("bad".to_owned()),
            ExecErrorKind::ExecutionStaging("bad".to_owned()),
            ExecErrorKind::ExecutionRuntimeUnavailable("bad".to_owned()),
            ExecErrorKind::ExecutionReuseLookup("bad".to_owned()),
            ExecErrorKind::ExecutionAuthorization("bad".to_owned()),
            ExecErrorKind::ExecutionSubstitution("bad".to_owned()),
            ExecErrorKind::ExecutionUnobserved("bad".to_owned()),
            ExecErrorKind::EventStream("bad".to_owned()),
            ExecErrorKind::SandboxUnavailable("no landlock".to_owned()),
            ExecErrorKind::SandboxHelperUnauthenticated("world-writable".to_owned()),
            ExecErrorKind::SandboxHelperUnconfined {
                origin: "override".to_owned(),
                path: "/tmp/helper".to_owned(),
                diagnosis: "not root-owned".to_owned(),
            },
            ExecErrorKind::CaptureRefinement("bad".to_owned()),
            ExecErrorKind::CaptureObservation("bad".to_owned()),
            ExecErrorKind::CaptureEncoding("bad".to_owned()),
            ExecErrorKind::CaptureStorage("bad".to_owned()),
            ExecErrorKind::CaptureUnmappedRefused("bad".to_owned()),
            ExecErrorKind::PublishSource("bad".to_owned()),
            ExecErrorKind::PublishDestination("bad".to_owned()),
            ExecErrorKind::PublishEncoding("bad".to_owned()),
            ExecErrorKind::PublishStorage("bad".to_owned()),
            ExecErrorKind::PublishUnrecorded("bad".to_owned()),
            ExecErrorKind::PublishModeUsage("bad".to_owned()),
            ExecErrorKind::UnpublishableContentKind("bad".to_owned()),
            ExecErrorKind::MalformedContentRef {
                operand: "<content-ref>",
                message: "bad".to_owned(),
            },
            ExecErrorKind::MalformedObservationId {
                expected: "Waking",
                value: "nope".to_owned(),
            },
            ExecErrorKind::MalformedRuntimeResolutionId {
                value: "nope".to_owned(),
                detail: "bad".to_owned(),
            },
            ExecErrorKind::MalformedGraphInstanceId {
                value: "bad".to_owned(),
                detail: "bad".to_owned(),
            },
            ExecErrorKind::UnknownWaking("018f".to_owned()),
            ExecErrorKind::UnknownActivation("018f".to_owned()),
            ExecErrorKind::UnknownRuntimeResolution("018f".to_owned()),
            ExecErrorKind::UnknownGraphInstance("018f".to_owned()),
            ExecErrorKind::MalformedSecretSelection("agent-api".to_owned()),
            ExecErrorKind::RecordKindMismatch {
                value: "018f".to_owned(),
                asked: "Activation",
                found: "Waking",
            },
            ExecErrorKind::ActivationNotConflicted {
                activation: "018f".to_owned(),
                state: "resolved",
            },
            ExecErrorKind::ActivationNotBoundary {
                activation: "018f".to_owned(),
                state: "resolved",
            },
            ExecErrorKind::UnreadableRecordedHistory("bad".to_owned()),
            ExecErrorKind::Storage("bad".to_owned()),
        ];
        for kind in &kinds {
            let rendered = kind.to_string();
            assert!(
                !rendered.contains("--unsandboxed"),
                "{kind:?} recommends the deprecated flag: {rendered}"
            );
        }

        let shadow = crate::sandbox_warning_report::shadowed_helper_warning(
            &giwri_sandbox::ShadowedHelper::new(
                "/usr/lib/giwri/giwri-sandbox-helper",
                "/build/target/debug/giwri-sandbox-helper",
            ),
        );
        assert!(!shadow.message.contains("--unsandboxed"));
    }
}
