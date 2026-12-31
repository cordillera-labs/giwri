//! Located rejections raised while composing `giwri-engine` into `invoke`,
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
    /// The selected branch declares typed control or value semantics this
    /// executor cannot honor, so admission must stop before Capture.
    UnsupportedExecution(String),
    /// The admission Capture and `GraphInstance`/root-continuation boundary
    /// could not be completed, so graph execution never began. This is an
    /// instance-admission failure, not a failed Activation or Waking outcome.
    GraphInstanceAdmission(String),
    /// A run that is already recorded could not be resumed or read. Its
    /// steps may have run, so this never says that none did.
    RecordedRunRefused(String),
    /// The bound history could not associate a valid matching `RitualRevision`
    /// with this execution definition.
    RitualRevisionAssociation(String),
    /// Automatic association could not decide and headless execution supplied
    /// no explicit matching revision or unlinked choice.
    RitualRevisionAssociationChoiceRequired(String),
    /// An interactive operator cancelled the required association choice.
    RitualRevisionAssociationCancelled,
    /// The declared inputs of one Activation could not be resolved, for
    /// example because a caller handed it overlapping targets.
    InputResolution(String),
    /// The engine panicked while it ran a step, so the run ended there. This
    /// is a defect in GIWRI, never the step's own failure.
    EngineCrashed(String),
    /// A boundary Activation's terminal disposition could not be recorded.
    ///
    /// Distinct from the disposition itself: a Capture that could not observe
    /// its source and a Publish that refused a collision both *reached* a
    /// disposition, and this is the record path for that disposition failing.
    BoundaryTerminal(String),
    /// Kernel-enforced isolation is unavailable on this host and
    /// `--unsandboxed` was not given.
    SandboxUnavailable(String),
    /// `giwri cache clear` named a cache the project does not have.
    CacheNotFound(String),
    /// Something stands at a cache's name beneath `.giwri/cache/` that is
    /// not a cache.
    CacheMalformed { name: String, reason: String },
    /// A `giwri cache` argument is not a cache name.
    InvalidCacheName { value: String, reason: String },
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
    /// `why waking`/`why activation`: the given value is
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
    /// `show`: no step of the run has this name.
    UnknownStep {
        /// What was given.
        step: String,
        /// The names the run has.
        steps: Vec<String>,
    },
    /// `show`: a selector or a try needs one step, and the name has several.
    AmbiguousStep {
        /// What was given.
        step: String,
        /// The steps it names.
        steps: Vec<String>,
    },
    /// `show`: the step made fewer tries.
    UnknownTry {
        /// The step's own name.
        step: String,
        /// The try asked for.
        number: u32,
        /// How many it made.
        made: usize,
    },
    /// `show`: the step has no slot or stream of this name.
    UnknownOutput {
        /// The step's own name.
        step: String,
        /// The output asked for.
        output: String,
        /// The outputs it has.
        outputs: Vec<String>,
    },
    /// `show`: the slot holds nothing at this path.
    UnknownOutputPath {
        /// The step's own name.
        step: String,
        /// The slot.
        output: String,
        /// The path asked for.
        path: String,
    },
    /// `show`: the output is a directory, which has no bytes of its own.
    OutputIsDirectory {
        /// The step's own name.
        step: String,
        /// The slot, with the path asked for.
        output: String,
        /// The files beneath it.
        files: Vec<String>,
    },
    /// `show`: the output exists, and its bytes do not.
    OutputNotKept {
        /// The step's own name.
        step: String,
        /// The output.
        output: String,
        /// Why.
        reason: String,
    },
    /// `invoke --secret`: the given value is not `<reference>=<VARIABLE>`, or
    /// names a reference that is not a valid authored name.
    MalformedSecretSelection(String),
    /// `invoke --argument`: the selection is malformed, duplicated, unknown,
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
    /// A typed `kind:uuid` identity of a family the question is not about:
    /// the family it spells, not a family the recorded facts say it is.
    IdKindMismatch {
        /// The identity that was given.
        value: String,
        /// What the question is about.
        asked: &'static str,
        /// The family the identity spells.
        found: String,
    },
    /// The value is not a family-tagged durable record identity.
    MalformedRecordId {
        /// What was given.
        value: String,
        /// The identity parser's diagnosis.
        detail: String,
    },
    /// No admitted record of the family has this identity.
    UnknownRecord {
        /// The family asked about.
        family: &'static str,
        /// The identity that was given.
        value: String,
    },
    /// The name is not a Summon of the definition the question is about.
    UnknownSummon {
        /// The name that was given.
        summon: String,
        /// The definition, by its digest.
        definition: String,
    },
    /// The Summon of the fact asked about declares no such slot.
    UnknownSlot {
        /// The slot that was given.
        slot: String,
        /// The fact's Summon.
        summon: String,
    },
    /// The fact is in no selected branch of the named `GraphInstance`.
    FactOutsideBranches {
        /// The fact that was given.
        fact: String,
        /// The `GraphInstance` it was asked about.
        graph_instance: String,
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

/// The first names of a list that may be long, and how many follow.
fn some_of(names: &[String]) -> String {
    const NAMED: usize = 20;
    match names.len() {
        0 => "none".to_owned(),
        all if all > NAMED => {
            format!("{} and {} more", names[..NAMED].join(", "), all - NAMED)
        }
        _ => names.join(", "),
    }
}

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
            Self::UnsupportedExecution(message)
            | Self::InvocationArgument(message)
            | Self::RecordedRunRefused(message) => {
                f.write_str(message)
            }
            Self::GraphInstanceAdmission(message) => write!(
                f,
                "GraphInstance admission did not complete, so no entry ran: \
                 {message}"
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
            Self::EngineCrashed(message) => write!(
                f,
                "giwri crashed while running this step, which may have started. This is a bug \
                 in giwri: {message}"
            ),
            Self::BoundaryTerminal(message) => write!(
                f,
                "the boundary Activation's terminal disposition could not be recorded: {message}"
            ),
            Self::CacheNotFound(name) => {
                write!(f, "the project has no cache named '{name}'")
            }
            Self::CacheMalformed { name, reason } => write!(
                f,
                "'.giwri/cache/{name}' is not a cache ({reason}); remove it by hand if nothing \
                 needs it"
            ),
            Self::InvalidCacheName { value, reason } => {
                write!(f, "{value:?} is not a cache name: {reason}")
            }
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
            // located `Display` rendering (the sandbox, Capture,
            // and Publish infrastructure failures this module composes),
            // and this module adds nothing beyond `ExecError`'s own
            // location prefix, so one rendering serves all of them.
            Self::CaptureRefinement(message)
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
            | Self::MalformedGraphInstanceId { value, detail }
            | Self::MalformedRecordId { value, detail } => write!(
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
            Self::UnknownStep { step, steps } => write!(
                f,
                "no step of this run is named '{step}'; it has {}",
                some_of(steps)
            ),
            Self::AmbiguousStep { step, steps } => write!(
                f,
                "'{step}' names several steps, and this needs one of {}",
                some_of(steps)
            ),
            Self::UnknownTry { step, number, made } => write!(
                f,
                "'{step}' has no try {number}: it made {made} {}",
                if *made == 1 { "try" } else { "tries" }
            ),
            Self::UnknownOutput {
                step,
                output,
                outputs,
            } => write!(
                f,
                "'{step}' has no output named '{output}'; it has {}",
                some_of(outputs)
            ),
            Self::UnknownOutputPath { step, output, path } => {
                write!(f, "slot '{output}' of '{step}' holds no '{path}'")
            }
            Self::OutputIsDirectory {
                step,
                output,
                files,
            } => write!(
                f,
                "'{output}' of '{step}' is a directory; add the path of one of its files: {}",
                some_of(files)
            ),
            Self::OutputNotKept {
                step,
                output,
                reason,
            } => write!(f, "{output} of '{step}' was not kept: {reason}"),
            Self::UnknownGraphInstance(id) => {
                write!(f, "no recorded GraphInstance is identified by '{id}'")
            }
            Self::MalformedSecretSelection(value) => write!(
                f,
                "'--secret' must be '<reference>=<VARIABLE>': '{value}' is not"
            ),
            Self::RecordKindMismatch {
                value,
                asked,
                found,
            } => write!(
                f,
                "'{value}' identifies a recorded fact of the {found} family, and this question \
                 is about the {asked} family"
            ),
            Self::IdKindMismatch {
                value,
                asked,
                found,
            } => write!(
                f,
                "'{value}' spells the {found} family, and this question is about {asked}"
            ),
            Self::UnknownRecord { family, value } => {
                write!(f, "no recorded {family} is identified by '{value}'")
            }
            Self::UnknownSummon { summon, definition } => write!(
                f,
                "'{summon}' is not a Summon of the definition {definition}"
            ),
            Self::UnknownSlot { slot, summon } => {
                write!(f, "Summon '{summon}' declares no slot '{slot}'")
            }
            Self::FactOutsideBranches {
                fact,
                graph_instance,
            } => write!(
                f,
                "'{fact}' is a fact of no selected branch of {graph_instance}"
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

/// A rejection of an `invoke`/`capture`/`publish` invocation, located at the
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

    /// A run may have any number of steps, and a refusal names only some.
    #[test]
    fn a_long_list_of_names_is_cut_and_counted() {
        let names: Vec<String> = (0..22).map(|number| format!("s{number}")).collect();
        assert_eq!(some_of(&names[..2]), "s0, s1");
        assert!(some_of(&names[..20]).ends_with(", s19"));
        assert!(some_of(&names).ends_with(", s19 and 2 more"));
        assert_eq!(some_of(&[]), "none");
    }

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
                ExecErrorKind::GraphInstanceAdmission("the root is unreadable".to_owned()),
                "GraphInstance admission did not complete, so no entry ran: the \
                 root is unreadable",
            ),
            (
                ExecErrorKind::RecordedRunRefused("the pinned text is missing".to_owned()),
                "the pinned text is missing",
            ),
            (
                ExecErrorKind::UnsupportedExecution("this build cannot run it".to_owned()),
                "this build cannot run it",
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
                ExecErrorKind::EngineCrashed("bad".to_owned()),
                "giwri crashed while running this step, which may have started. This is a bug in \
                 giwri: bad",
            ),
            (
                ExecErrorKind::BoundaryTerminal("bad".to_owned()),
                "the boundary Activation's terminal disposition could not be recorded: bad",
            ),
            (
                ExecErrorKind::CacheNotFound("cargo".to_owned()),
                "the project has no cache named 'cargo'",
            ),
            (
                ExecErrorKind::CacheMalformed {
                    name: "odd".to_owned(),
                    reason: "not a directory".to_owned(),
                },
                "'.giwri/cache/odd' is not a cache (not a directory); remove it by hand if \
                 nothing needs it",
            ),
            (
                ExecErrorKind::InvalidCacheName {
                    value: "a/b".to_owned(),
                    reason: "bad".to_owned(),
                },
                "\"a/b\" is not a cache name: bad",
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

    /// The execution-understanding questions' rejections (plan 2026-11-28
    /// §3.6) each say what was given and what the question is about.
    #[test]
    fn every_execution_understanding_exec_error_kind_has_a_stable_message() {
        let cases: Vec<(ExecErrorKind, &str)> = vec![
            (
                ExecErrorKind::IdKindMismatch {
                    value: "exhaustion:018f".to_owned(),
                    asked: "an Activation",
                    found: "exhaustion".to_owned(),
                },
                "'exhaustion:018f' spells the exhaustion family, and this question is about an \
                 Activation",
            ),
            (
                ExecErrorKind::MalformedRecordId {
                    value: "nope".to_owned(),
                    detail: "bad".to_owned(),
                },
                "'nope' does not name a durable record identity: bad",
            ),
            (
                ExecErrorKind::UnknownRecord {
                    family: "Exhaustion",
                    value: "exhaustion:018f".to_owned(),
                },
                "no recorded Exhaustion is identified by 'exhaustion:018f'",
            ),
            (
                ExecErrorKind::UnknownSummon {
                    summon: "x".to_owned(),
                    definition: "d".to_owned(),
                },
                "'x' is not a Summon of the definition d",
            ),
            (
                ExecErrorKind::UnknownSlot {
                    slot: "s".to_owned(),
                    summon: "x".to_owned(),
                },
                "Summon 'x' declares no slot 's'",
            ),
            (
                ExecErrorKind::FactOutsideBranches {
                    fact: "activation:018f".to_owned(),
                    graph_instance: "graph_instance:018f".to_owned(),
                },
                "'activation:018f' is a fact of no selected branch of graph_instance:018f",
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
            ExecErrorKind::GraphInstanceAdmission("bad".to_owned()),
            ExecErrorKind::RecordedRunRefused("bad".to_owned()),
            ExecErrorKind::RitualRevisionAssociation("bad".to_owned()),
            ExecErrorKind::RitualRevisionAssociationChoiceRequired("bad".to_owned()),
            ExecErrorKind::RitualRevisionAssociationCancelled,
            ExecErrorKind::InputResolution("bad".to_owned()),
            ExecErrorKind::EngineCrashed("bad".to_owned()),
            ExecErrorKind::BoundaryTerminal("bad".to_owned()),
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
            ExecErrorKind::UnknownStep {
                step: "b".to_owned(),
                steps: Vec::new(),
            },
            ExecErrorKind::MalformedSecretSelection("agent-api".to_owned()),
            ExecErrorKind::RecordKindMismatch {
                value: "018f".to_owned(),
                asked: "Activation",
                found: "Waking",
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
