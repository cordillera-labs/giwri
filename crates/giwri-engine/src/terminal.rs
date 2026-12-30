//! What one physical attempt came to, in the closed vocabulary policy switches
//! on.
//!
//! `docs/control-execution-semantics.md` names four things that must not
//! collapse into "non-zero exit":
//!
//! > 1. **Execution failure** — spawn failure, timeout, kill, resource
//! >    exhaustion, infrastructure error, etc.
//! > 2. **Contract failure** — process ran but declared outputs/result contract
//! >    were not satisfied.
//! > 3. **Declared semantic outcome** — process produced a valid result whose
//! >    meaning may be positive or negative.
//!
//! and states the consequence this module exists to enforce:
//!
//! > Process exit status is not sufficient to define workflow success/failure.
//!
//! [`classify`] therefore never returns `resolved` because a process exited
//! zero. A zero exit is the *permission* to ask the contract question; the
//! answer comes from the declared slots, and a Summon that declares none has a
//! contract that is trivially satisfied rather than one that is skipped.
//!
//! # Two layers, and only one of them is open
//!
//! The top layer is [`Disposition`], the closed six-class vocabulary
//! shared from `giwri-domain`. Beneath it,
//! `docs/gather-population-record-encoding.md` freezes a **registry** of detail
//! codes, each with a fixed evidence shape:
//!
//! ```text
//! execution_failed  nonzero_exit            {"exit_code": <integer>}
//! execution_failed  signalled               {"signal": <integer>}
//! execution_failed  timeout                 null
//! execution_failed  spawn_failed            null
//! contract_failed   slot_missing            {"slot": <declared slot name>}
//! contract_failed   slot_kind_mismatch      {"slot": <declared slot name>}
//! contract_failed   slot_adapter_failed     {"slot": <declared slot name>}
//! abandoned         ambiguous_retry_unsafe  null
//! abandoned         retry_limit_exhausted   null
//! execution_failed  secret_unresolved       null      <- added by M2.1
//! ```
//!
//! [`DetailCode`] is that shared registry, whole. It is stated whole rather than
//! partially because it is one frozen table: a build that knew only the codes
//! this slice happens to produce could not read a history another slice wrote,
//! and half a closed vocabulary is not a closed vocabulary. Widening the
//! registry is an additive schema change; changing a listed code's evidence
//! shape is not, which is why [`TerminalEvidence`] is matched against
//! [`DetailCode::evidence_shape`] rather than left to each caller's discretion.
//!
//! # Why the sandbox's own failure taxonomy is not flattened away
//!
//! Four distinguishable [`SandboxError`]s all reach the one registered code
//! `spawn_failed`, because that is what the frozen table offers. Losing the
//! distinction would undo exactly what `giwri-sandbox` was built to preserve,
//! so [`AttemptOutcome`] keeps the sandbox's own rendering beside the
//! classification. The registry governs the disposition detail; the
//! `WakingResult` is free to carry the richer terminal fact it is required to
//! carry anyway.
//!
//! # Known non-launch is broader than the sandbox
//!
//! `docs/runtime-environment-and-secret-semantics.md` §8.2 put payload-secret
//! resolution after durable Waking authorization and before launch, which
//! created a second way for the engine to *know* no payload started. So
//! [`AttemptOutcome::NeverLaunched`] carries a [`PreLaunchFailure`] rather than
//! a [`SandboxError`] directly, and `SandboxError` is one of its two variants
//! rather than the generic execution-level reason type. Both reach a registered
//! code — `spawn_failed` and `secret_unresolved` — and the two codes are
//! distinct precisely because `spawn_failed` asserts a spawn was attempted.
//!
//! Both are **known** outcomes. A Waking with a `WakingResult` never enters
//! `ambiguous_retry` recovery, whichever of these it recorded; ordinary retry
//! policy decides whether another attempt follows.

use crate::activation::AttemptCoordinates;
use crate::record_encoding::{BodyReader, RecordDecodeError, member};
use crate::secret_placement::PlacementError;
use crate::secret_resolution::{DeliveryFailure, SecretUnresolved};
use crate::slot_observation::{SlotFailure, SlotObservation};
use giwri_domain::{AttemptKind, CanonicalJson, PreLaunchReason};
use giwri_grammar::{AttemptTest, Disposition, Name, RetryPolicy};
use giwri_sandbox::{SandboxError, TerminalOutcome};
use std::fmt;

pub use giwri_domain::{DetailCode, EvidenceShape};

/// The typed evidence one detail code carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalEvidence {
    /// The code carries none, and the encoded member is `null`.
    Absent,
    /// The exit status the payload chose.
    ExitCode(i32),
    /// The signal that ended the payload.
    Signal(i32),
    /// The declared slot that was not satisfied.
    Slot(Name),
    /// The zero-based index of the collection element at fault.
    Element(u32),
    /// How many elements the refused collection holds.
    Members(u32),
}

impl TerminalEvidence {
    /// Which shape this evidence is.
    #[must_use]
    pub const fn shape(&self) -> EvidenceShape {
        match self {
            Self::Absent => EvidenceShape::Absent,
            Self::ExitCode(_) => EvidenceShape::ExitCode,
            Self::Signal(_) => EvidenceShape::Signal,
            Self::Slot(_) => EvidenceShape::Slot,
            Self::Element(_) => EvidenceShape::Element,
            Self::Members(_) => EvidenceShape::Members,
        }
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        match self {
            Self::Absent => CanonicalJson::null(),
            Self::ExitCode(code) => CanonicalJson::object_of_distinct_members(vec![member(
                "exit_code",
                CanonicalJson::integer(*code),
            )]),
            Self::Signal(signal) => CanonicalJson::object_of_distinct_members(vec![member(
                "signal",
                CanonicalJson::integer(*signal),
            )]),
            Self::Slot(slot) => CanonicalJson::object_of_distinct_members(vec![member(
                "slot",
                CanonicalJson::string(slot.as_str()),
            )]),
            Self::Element(index) => counted("element", *index),
            Self::Members(count) => counted("members", *count),
        }
    }

    /// The evidence one recorded `terminal_evidence` member states, read
    /// against the shape its code registers.
    ///
    /// The shape is not guessed from the value: it comes from the code, which
    /// is the whole point of a registry that pairs the two. A body whose
    /// evidence does not match its own code's registered shape is refused
    /// rather than read as whatever it happens to look like, because a reader
    /// that accepted it would be reporting evidence GIWRI never wrote.
    fn decode(
        shape: EvidenceShape,
        member_name: &str,
        value: &CanonicalJson,
    ) -> Result<Self, RecordDecodeError> {
        // One match over the registered shapes, so every arm is a shape some
        // code actually carries. Absent is answered here rather than ahead of
        // the others because `null` is not an object and must not be read as
        // one: it is the spelling a code that registers no evidence writes, and
        // anything else under such a code is evidence GIWRI never recorded.
        match shape {
            EvidenceShape::Absent => {
                if *value == CanonicalJson::null() {
                    Ok(Self::Absent)
                } else {
                    Err(RecordDecodeError::Malformed(format!(
                        "{member_name} states evidence for a code that registers none"
                    )))
                }
            }
            EvidenceShape::GroupStop => Err(RecordDecodeError::Malformed(
                "group-stop evidence requires the group record schema".to_owned(),
            )),
            EvidenceShape::ExitCode => BodyReader::item(member_name, value, |evidence| {
                Ok(Self::ExitCode(narrow(evidence, "exit_code")?))
            }),
            EvidenceShape::Signal => BodyReader::item(member_name, value, |evidence| {
                Ok(Self::Signal(narrow(evidence, "signal")?))
            }),
            EvidenceShape::Slot => BodyReader::item(member_name, value, |evidence| {
                Ok(Self::Slot(
                    evidence.named("slot", |slot| Name::new(slot).ok())?,
                ))
            }),
            EvidenceShape::Element => BodyReader::item(member_name, value, |evidence| {
                Ok(Self::Element(narrow_count(evidence, "element")?))
            }),
            EvidenceShape::Members => BodyReader::item(member_name, value, |evidence| {
                Ok(Self::Members(narrow_count(evidence, "members")?))
            }),
        }
    }
}

/// One evidence object holding one count.
fn counted(name: &str, count: u32) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![member(
        name,
        CanonicalJson::saturating_integer(i128::from(count)),
    )])
}

/// One evidence count, refused when it is outside what the encoder can write.
fn narrow_count(reader: &BodyReader<'_>, member_name: &str) -> Result<u32, RecordDecodeError> {
    u32::try_from(reader.integral(member_name)?).map_err(|_| outside_range(member_name))
}

fn outside_range(member_name: &str) -> RecordDecodeError {
    RecordDecodeError::Malformed(format!(
        "{member_name} is outside the range this encoder can write"
    ))
}

/// One evidence number, refused when it is outside what the encoder can write.
///
/// [`CanonicalJson::integer`] takes an [`i32`], so a wider value in a body did
/// not come from this encoder and reading it would mean inventing a number
/// GIWRI never recorded.
fn narrow(reader: &BodyReader<'_>, member_name: &str) -> Result<i32, RecordDecodeError> {
    i32::try_from(reader.integral(member_name)?).map_err(|_| outside_range(member_name))
}

impl DispositionDetail {
    /// The detail one recorded `disposition_detail` object states.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] when the code names nothing this build
    /// registers, when the evidence does not match that code's registered
    /// shape, or when the object states a member this envelope never wrote.
    pub fn decode(member_name: &str, value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        BodyReader::item(member_name, value, |detail| {
            let code = detail.named("code", DetailCode::of_keyword)?;
            let evidence = TerminalEvidence::decode(
                code.evidence_shape(),
                "terminal_evidence",
                detail.required_member("terminal_evidence")?,
            )?;
            Ok(Self { code, evidence })
        })
    }
}

impl TerminalClassification {
    /// The classification one recorded body's `disposition` and
    /// `disposition_detail` members state.
    ///
    /// `null` is how a resolved attempt states that it carries no detail, so
    /// absence is read from that exact spelling and from nothing else.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] when either member is missing or misshapen,
    /// or when the detail's code does not belong to the stated disposition —
    /// the registry assigns each code to exactly one class, so a body pairing
    /// them differently is one this engine never wrote.
    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let disposition = reader.named("disposition", Disposition::from_key)?;
        let stated = reader.required_member("disposition_detail")?;
        if *stated == CanonicalJson::null() {
            return Ok(Self {
                disposition,
                detail: None,
            });
        }
        let detail = DispositionDetail::decode("disposition_detail", stated)?;
        if detail.disposition() != disposition {
            return Err(RecordDecodeError::Malformed(format!(
                "the detail code '{}' belongs to '{}' and the body states '{}'",
                detail.code(),
                detail.disposition().key(),
                disposition.key()
            )));
        }
        Ok(Self {
            disposition,
            detail: Some(detail),
        })
    }
}

/// One registered detail code and the evidence its shape requires.
///
/// The pair is constructed together and validated together, so a detail whose
/// evidence does not match its registered shape cannot be built at all — which
/// is what makes "changing a listed code's evidence shape is a layout change"
/// a property of the code rather than a rule somebody has to remember.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispositionDetail {
    code: DetailCode,
    evidence: TerminalEvidence,
}

impl DispositionDetail {
    /// The payload chose the non-zero exit status `code`.
    #[must_use]
    pub const fn nonzero_exit(code: i32) -> Self {
        Self {
            code: DetailCode::NonzeroExit,
            evidence: TerminalEvidence::ExitCode(code),
        }
    }

    /// An exit-selected gate declared no outcome for this exact exit code.
    #[must_use]
    pub const fn unclaimed_exit(code: i32) -> Self {
        Self {
            code: DetailCode::UnclaimedExit,
            evidence: TerminalEvidence::ExitCode(code),
        }
    }

    /// The payload was terminated by `signal`.
    #[must_use]
    pub const fn signalled(signal: i32) -> Self {
        Self {
            code: DetailCode::Signalled,
            evidence: TerminalEvidence::Signal(signal),
        }
    }

    /// The wall-clock ceiling was reached.
    #[must_use]
    pub const fn timeout() -> Self {
        Self {
            code: DetailCode::Timeout,
            evidence: TerminalEvidence::Absent,
        }
    }

    /// No payload process ran under this authorized attempt.
    #[must_use]
    pub const fn spawn_failed() -> Self {
        Self {
            code: DetailCode::SpawnFailed,
            evidence: TerminalEvidence::Absent,
        }
    }

    /// The declared slot `slot` has no path in the terminal view.
    #[must_use]
    pub const fn slot_missing(slot: Name) -> Self {
        Self {
            code: DetailCode::SlotMissing,
            evidence: TerminalEvidence::Slot(slot),
        }
    }

    /// The declared slot `slot` names something of another kind.
    #[must_use]
    pub const fn slot_kind_mismatch(slot: Name) -> Self {
        Self {
            code: DetailCode::SlotKindMismatch,
            evidence: TerminalEvidence::Slot(slot),
        }
    }

    /// The declared slot `slot`'s semantic adapter refused its content.
    #[must_use]
    pub const fn slot_adapter_failed(slot: Name) -> Self {
        Self {
            code: DetailCode::SlotAdapterFailed,
            evidence: TerminalEvidence::Slot(slot),
        }
    }

    /// Replay of an ambiguous Waking was blocked by the effective policy.
    #[must_use]
    pub const fn ambiguous_retry_unsafe() -> Self {
        Self {
            code: DetailCode::AmbiguousRetryUnsafe,
            evidence: TerminalEvidence::Absent,
        }
    }

    /// No further attempt at this Activation is authorized.
    #[must_use]
    pub const fn retry_limit_exhausted() -> Self {
        Self {
            code: DetailCode::RetryLimitExhausted,
            evidence: TerminalEvidence::Absent,
        }
    }

    /// A required payload secret could not be made available, and no payload
    /// process was ever spawned.
    ///
    /// The evidence is absent by registration rather than by omission: §8.2
    /// requires that "the detail carries no secret-derived terminal evidence",
    /// and the requirement's own non-secret name is carried by
    /// [`PreLaunchFailure`] on the outcome beside this.
    #[must_use]
    pub const fn secret_unresolved() -> Self {
        Self {
            code: DetailCode::SecretUnresolved,
            evidence: TerminalEvidence::Absent,
        }
    }

    /// A stream a declared slot claims exceeded its effective capture ceiling.
    #[must_use]
    pub const fn stdio_capture_limit_exceeded() -> Self {
        Self {
            code: DetailCode::StdioCaptureLimitExceeded,
            evidence: TerminalEvidence::Absent,
        }
    }

    /// The engine's watchdog stopped the payload because its scratch directory
    /// went past the bound.
    ///
    /// The watchdog sends the stop itself, so it is the one mechanism that
    /// knows why the payload ended — the standard every resource code here
    /// meets — and the signal or exit the payload ended with is the engine's
    /// doing rather than the command's.
    #[must_use]
    pub const fn scratch_limit_exceeded() -> Self {
        Self {
            code: DetailCode::ScratchLimitExceeded,
            evidence: TerminalEvidence::Absent,
        }
    }

    /// The engine's watchdog stopped the payload because part of its scratch
    /// directory stayed closed to it, so the bound could not be shown to hold.
    /// What could be read was within the bound.
    #[must_use]
    pub const fn scratch_unmeasurable() -> Self {
        Self {
            code: DetailCode::ScratchUnmeasurable,
            evidence: TerminalEvidence::Absent,
        }
    }

    /// The transport a capture is enforced through could not be established,
    /// so nothing was spawned.
    #[must_use]
    pub const fn capture_unenforceable() -> Self {
        Self {
            code: DetailCode::CaptureUnenforceable,
            evidence: TerminalEvidence::Absent,
        }
    }

    /// A value gate settled without matching any declared outcome.
    #[must_use]
    pub const fn outcome_unmatched() -> Self {
        Self {
            code: DetailCode::OutcomeUnmatched,
            evidence: TerminalEvidence::Absent,
        }
    }

    /// Element `index` of an expansion's collection has no string at the
    /// site's key.
    #[must_use]
    pub const fn mapped_key_invalid(index: u32) -> Self {
        Self {
            code: DetailCode::MappedKeyInvalid,
            evidence: TerminalEvidence::Element(index),
        }
    }

    /// Element `index` of an expansion's collection repeats an earlier key.
    #[must_use]
    pub const fn mapped_key_duplicate(index: u32) -> Self {
        Self {
            code: DetailCode::MappedKeyDuplicate,
            evidence: TerminalEvidence::Element(index),
        }
    }

    /// An expansion's collection holds `count` elements, past the limit.
    #[must_use]
    pub const fn population_limit_exceeded(count: u32) -> Self {
        Self {
            code: DetailCode::PopulationLimitExceeded,
            evidence: TerminalEvidence::Members(count),
        }
    }

    #[must_use]
    pub const fn code(&self) -> DetailCode {
        self.code
    }

    #[must_use]
    pub const fn evidence(&self) -> &TerminalEvidence {
        &self.evidence
    }

    /// The disposition this detail belongs to, read from its code.
    #[must_use]
    pub const fn disposition(&self) -> Disposition {
        self.code.disposition()
    }

    /// The frozen two-member envelope: the code, and its typed evidence.
    #[must_use]
    pub fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("code", CanonicalJson::string(self.code.keyword())),
            member("terminal_evidence", self.evidence.to_canonical_value()),
        ])
    }
}

impl fmt::Display for DispositionDetail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.disposition().key(), self.code)
    }
}

/// What became of the physical attempt, as the sandbox saw it.
///
/// This is kept beside the classification rather than replaced by it. The
/// `WakingResult` is required to carry the process/spawn/timeout/signal
/// outcome, and `giwri-sandbox`'s four-way refusal taxonomy is exactly the
/// distinction the frozen `spawn_failed` code cannot express.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttemptOutcome {
    /// A process ran under this Waking and ended.
    Ended(TerminalOutcome),
    /// No process ran under this Waking, and the engine itself observed that.
    ///
    /// M2 spelled this `NeverRan(SandboxError)`, which was the whole truth
    /// while the sandbox was the only thing that could refuse before a launch.
    /// M2.1 R5 put payload-secret resolution after durable Waking authorization
    /// and before launch, so there is now a second, non-sandbox way to know a
    /// payload never started.
    NeverLaunched(PreLaunchFailure),
}

/// Why an authorized Waking's payload was never launched.
///
/// `docs/runtime-environment-and-secret-semantics.md` §8.2 freezes the
/// layering rather than the spelling: [`SandboxError`] "remains a sandbox
/// vocabulary and is one source of a more general execution-level pre-launch
/// failure; secret resolution does not become a fake sandbox error". The
/// sandbox's own four-way refusal taxonomy is therefore nested here whole
/// rather than flattened into a reason type shared with anything else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreLaunchFailure {
    /// The sandbox refused, and this is what it said.
    Sandbox(SandboxError),
    /// A payload secret the pinned Runtime requires could not be resolved or
    /// delivered.
    ///
    /// It carries the requirement's non-secret name and a rendered non-secret
    /// reason, and nothing derived from a secret value: §8.3 forbids retaining
    /// secret bytes, and a terminal fact is exactly the kind of durable record
    /// it forbids retaining them in.
    SecretUnresolved {
        /// The declared requirement that could not be made available.
        reference: Name,
        /// Why, as one of a closed set of reasons.
        reason: SecretUnavailable,
        /// The originating refusal's own rendering, for a reader watching the
        /// invocation happen — and for nothing that is written down.
        ///
        /// See [`SecretUnavailable`] for why this is separate from `reason`
        /// rather than being it.
        diagnostic: Option<String>,
    },
    /// The transport a capture is enforced through could not be established.
    ///
    /// Its own variant rather than a `Sandbox` refusal, because the two assert
    /// different things: a sandbox refusal says the specification could not be
    /// realized, and this says the *engine's own* side of the stream boundary —
    /// the FIFO it drains, the file a declared value is materialized into —
    /// could not be built. Both mean no payload ran; only this one means the
    /// engine could not have enforced the ceiling it was about to record.
    CaptureUnenforceable {
        /// What could not be established, in the engine's own words.
        detail: String,
    },
}

/// Why a payload secret was not available, as a closed vocabulary.
///
/// The reason a durable record may state has to be a reason this build
/// enumerates. `docs/runtime-environment-and-secret-semantics.md` §8.3 forbids
/// retaining secret bytes, and a terminal fact is exactly the kind of durable,
/// immutable record it forbids retaining them in — but a rule about *bytes*
/// only holds if there is no channel through which arbitrary text reaches the
/// record. An open `String` carried straight into
/// [`AttemptOutcome::to_canonical_value`] was such a channel: the reasons this
/// engine produces today are all non-secret, and nothing in the type said so,
/// so a provider adapter, a filesystem error rendering a path, or any future
/// caller could put whatever it liked into immutable history.
///
/// So the durable half is closed and the diagnostic half is not written down.
/// The originating refusals — [`SecretUnresolved`], [`DeliveryFailure`],
/// [`PlacementError`] — are each already closed at their own layer; what was
/// open was the rendering, and this maps each of them onto a reason instead of
/// onto its prose. The requirement's declared [`Name`] rides along beside it,
/// because a name an author wrote in the Ritual is not a secret and is the
/// first thing an operator needs.
///
/// A reader who wants the underlying prose still gets it: the live value
/// carries it, [`fmt::Display`] renders it, and the awaken surface's diagnostic
/// annotation channel is where free text belongs.
pub use giwri_domain::SecretUnavailable;

/// Adapter-local mapping from observed secret failures to the shared durable
/// reason vocabulary. No message text participates in the classification.
pub(crate) trait SecretUnavailableFromFailure {
    fn of_resolution(unresolved: SecretUnresolved) -> Self;
    fn of_delivery(failure: &DeliveryFailure) -> Self;
    fn of_placement(error: &PlacementError) -> Self;
}

impl SecretUnavailableFromFailure for SecretUnavailable {
    fn of_resolution(unresolved: SecretUnresolved) -> Self {
        match unresolved {
            SecretUnresolved::Undeclared => Self::Undeclared,
            SecretUnresolved::Unconfigured => Self::Unconfigured,
            SecretUnresolved::Absent => Self::Absent,
        }
    }

    fn of_delivery(failure: &DeliveryFailure) -> Self {
        match failure {
            DeliveryFailure::NoPlacement(_) => Self::NoPlacement,
            DeliveryFailure::Unwritable { .. } => Self::Unwritable,
            DeliveryFailure::Unnameable { .. } => Self::Unnameable,
        }
    }

    fn of_placement(error: &PlacementError) -> Self {
        match error {
            PlacementError::Refused(_) => Self::PlacementRefused,
            PlacementError::Unavailable(_) => Self::PlacementUnavailable,
        }
    }
}

impl PreLaunchFailure {
    /// The closed cause and subtype persisted for consumer attempt tests.
    #[must_use]
    pub fn reason(&self) -> PreLaunchReason {
        match self {
            Self::Sandbox(SandboxError::Unavailable(unavailability)) => {
                PreLaunchReason::SandboxUnavailable(unavailability.reason())
            }
            Self::Sandbox(SandboxError::Refused(_)) => PreLaunchReason::SandboxRefused,
            Self::Sandbox(SandboxError::SetupFailed { stage, step, .. }) => {
                PreLaunchReason::SandboxSetupFailed {
                    stage: *stage,
                    step: *step,
                }
            }
            Self::Sandbox(SandboxError::SpawnFailed { .. }) => PreLaunchReason::SandboxSpawnFailed,
            Self::SecretUnresolved { reason, .. } => PreLaunchReason::SecretUnavailable(*reason),
            Self::CaptureUnenforceable { .. } => PreLaunchReason::CaptureUnenforceable,
        }
    }

    /// The registered detail code this pre-launch failure is classified as.
    #[must_use]
    pub const fn detail(&self) -> DispositionDetail {
        match self {
            Self::Sandbox(_) => DispositionDetail::spawn_failed(),
            Self::SecretUnresolved { .. } => DispositionDetail::secret_unresolved(),
            Self::CaptureUnenforceable { .. } => DispositionDetail::capture_unenforceable(),
        }
    }

    /// The sandbox's own rendering, when the sandbox is what refused.
    #[must_use]
    pub const fn sandbox(&self) -> Option<&SandboxError> {
        match self {
            Self::Sandbox(error) => Some(error),
            Self::SecretUnresolved { .. } | Self::CaptureUnenforceable { .. } => None,
        }
    }
}

impl PreLaunchFailure {
    /// The rendering the durable `WakingResult` carries.
    ///
    /// Deliberately not [`fmt::Display`]. The two renderings answer different
    /// questions: an operator watching an invocation wants the originating
    /// refusal's own words, and immutable history may carry only what this
    /// build enumerates. Writing one method and using it for both would settle
    /// that question in whichever direction the last edit happened to leave it,
    /// so the durable one is named and the readable one is `Display`.
    ///
    /// The sandbox and capture arms deliberately discard their arbitrary
    /// diagnostic text. The structured `reason` carries the exact closed
    /// subtype; the live `Display` retains the operator-facing explanation.
    #[must_use]
    pub fn canonical_detail(&self) -> String {
        match self {
            Self::Sandbox(_) => self.reason().category().replace('_', " "),
            Self::SecretUnresolved {
                reference, reason, ..
            } => format!("the required secret '{reference}' could not be delivered: {reason}"),
            Self::CaptureUnenforceable { .. } => {
                "the capture transport could not be established".to_owned()
            }
        }
    }
}

impl fmt::Display for PreLaunchFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sandbox(error) => error.fmt(f),
            Self::SecretUnresolved {
                reference,
                reason,
                diagnostic,
            } => {
                // Composed and written once rather than written and then
                // appended to. Two `write!`s would need the first one's error
                // propagated, and a formatter that refuses halfway through is
                // a branch nothing in this workspace can reach — an
                // unexecutable line is worse than a temporary `String` on a
                // path that only ever renders a refusal for a person to read.
                let annotation = diagnostic
                    .as_ref()
                    .map_or_else(String::new, |diagnostic| format!(" ({diagnostic})"));
                write!(
                    f,
                    "the required secret '{reference}' could not be delivered: {reason}{annotation}"
                )
            }
            Self::CaptureUnenforceable { detail } => {
                write!(
                    f,
                    "the capture transport could not be established: {detail}"
                )
            }
        }
    }
}

impl AttemptOutcome {
    /// Whether a payload process actually ran.
    #[must_use]
    pub const fn ran(&self) -> bool {
        matches!(self, Self::Ended(_))
    }

    /// The closed fact a durable result states of this outcome.
    #[must_use]
    pub fn recorded(&self) -> RecordedAttempt {
        match self {
            Self::Ended(TerminalOutcome::Exited { code }) => RecordedAttempt::Exited(*code),
            Self::Ended(TerminalOutcome::Signalled { signal }) => {
                RecordedAttempt::Signalled(*signal)
            }
            Self::Ended(TerminalOutcome::TimedOut { limit }) => {
                RecordedAttempt::TimedOut(u64::try_from(limit.as_millis()).unwrap_or(u64::MAX))
            }
            Self::NeverLaunched(failure) => RecordedAttempt::NeverLaunched(Some(failure.reason())),
        }
    }

    /// The canonical rendering the `WakingResult` carries.
    #[must_use]
    pub fn to_canonical_value(&self) -> CanonicalJson {
        let (kind, detail) = match self {
            Self::Ended(TerminalOutcome::Exited { code }) => {
                (AttemptKind::Exited, CanonicalJson::integer(*code))
            }
            Self::Ended(TerminalOutcome::Signalled { signal }) => {
                (AttemptKind::Signalled, CanonicalJson::integer(*signal))
            }
            Self::Ended(TerminalOutcome::TimedOut { limit }) => (
                AttemptKind::TimedOut,
                CanonicalJson::saturating_integer(
                    i128::try_from(limit.as_millis()).unwrap_or(i128::MAX),
                ),
            ),
            // The *canonical* rendering, not the readable one: a durable record
            // carries only reasons this build enumerates. See
            // [`PreLaunchFailure::canonical_detail`].
            Self::NeverLaunched(failure) => (
                AttemptKind::NeverLaunched,
                CanonicalJson::string(failure.canonical_detail()),
            ),
        };
        let mut members = vec![
            member("kind", CanonicalJson::string(kind.keyword())),
            member("detail", detail),
        ];
        if let Self::NeverLaunched(failure) = self {
            members.push(member("reason", failure.reason().to_canonical_value()));
        }
        CanonicalJson::object_of_distinct_members(members)
    }
}

/// The closed physical-attempt fact a durable result can state without
/// fabricating a live sandbox error from its diagnostic rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordedAttempt {
    Exited(i32),
    Signalled(i32),
    TimedOut(u64),
    NeverLaunched(Option<PreLaunchReason>),
}

impl RecordedAttempt {
    /// The process's exit code, when it exited.
    #[must_use]
    pub const fn exit_code(self) -> Option<i32> {
        match self {
            Self::Exited(code) => Some(code),
            Self::Signalled(_) | Self::TimedOut(_) | Self::NeverLaunched(_) => None,
        }
    }

    /// Read a validated attempt member, preserving unknown historical
    /// pre-launch subtypes as `None` rather than guessing from prose.
    ///
    /// # Errors
    ///
    /// Refuses every member shape the `AttemptOutcome` encoder cannot write.
    ///
    /// # Panics
    ///
    /// Panics only if the already-validated attempt detail contradicts the
    /// range guaranteed by `AttemptOutcome::validate`.
    pub fn decode(value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        let reason = AttemptOutcome::validate("outcome", value)?;
        BodyReader::item("outcome", value, |outcome| {
            let kind = outcome.named("kind", AttemptKind::of_keyword)?;
            match kind {
                AttemptKind::Exited => Ok(Self::Exited(
                    i32::try_from(outcome.integral("detail")?)
                        .expect("validation above proved this is an encodable i32 exit code"),
                )),
                AttemptKind::Signalled => Ok(Self::Signalled(
                    i32::try_from(outcome.integral("detail")?)
                        .expect("validation above proved this is an encodable i32 signal"),
                )),
                AttemptKind::TimedOut => Ok(Self::TimedOut(
                    u64::try_from(outcome.integral("detail")?)
                        .expect("validation above proved this is non-negative milliseconds"),
                )),
                AttemptKind::NeverLaunched => {
                    outcome.text("detail")?;
                    let _ = outcome.optional_member("reason");
                    Ok(Self::NeverLaunched(reason))
                }
            }
        })
    }

    /// Evaluate one authored physical-attempt predicate. A historical
    /// pre-launch record lacking a typed cause satisfies none of them.
    #[must_use]
    pub fn matches(self, predicate: giwri_grammar::AttemptTest) -> bool {
        match (self, predicate) {
            (Self::Exited(actual), giwri_grammar::AttemptTest::Exited(expected))
            | (Self::Signalled(actual), giwri_grammar::AttemptTest::Signalled(expected)) => {
                actual == expected
            }
            (Self::TimedOut(_), giwri_grammar::AttemptTest::TimedOut) => true,
            (
                Self::NeverLaunched(Some(reason)),
                giwri_grammar::AttemptTest::NeverLaunched(predicate),
            ) => predicate.matches(reason),
            _ => false,
        }
    }
}

impl AttemptOutcome {
    /// States that one recorded `outcome` member is a shape this encoder writes.
    ///
    /// Validation rather than decoding, and the module doc says why:
    /// [`Self::NeverLaunched`] records what the sandbox *said*, as prose the
    /// sandbox wrote, and no reader can turn a rendered message back into the
    /// [`SandboxError`] it came from. Inventing one would put a fabricated
    /// refusal into a value the engine then treats as observed. What can
    /// honestly be checked is checked: the kind is one of the four this encoder
    /// writes, and its detail is the shape that kind carries.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] when the member is not an object, states a
    /// kind this build does not write, carries a detail of the wrong shape or
    /// outside the numeric domain that kind's encoder can produce, or states
    /// anything else at all.
    ///
    /// The domains are checked and not merely the shapes, because a whole
    /// number is not one kind of thing here. An `exited` or `signalled` detail
    /// comes from an `i32`, and a `timed_out` one from a saturating
    /// non-negative millisecond count, so a stored `i64` outside either range
    /// describes an outcome this runtime cannot construct. This is the whole
    /// trust check a `WakingResult` gets before its projections are used, so a
    /// value it waves through is a value the engine goes on to treat as
    /// observed.
    pub fn validate(
        member_name: &str,
        value: &CanonicalJson,
    ) -> Result<Option<PreLaunchReason>, RecordDecodeError> {
        BodyReader::item(member_name, value, |outcome| {
            // The kind decides which of the encoder's three numeric domains
            // the detail has to fall in, so it is carried rather than collapsed
            // to "is it a number".
            let kind = outcome.named("kind", AttemptKind::of_keyword)?;
            let reason = outcome.optional_member("reason");
            match kind {
                // `TerminalOutcome`'s exit code and signal number are both
                // `i32` (`giwri_sandbox::boundary`), and `CanonicalJson::integer`
                // takes exactly that. A stored `i64` outside the range is a
                // shape this runtime cannot construct and therefore cannot have
                // written, so admitting it would be admitting a record from
                // somewhere else as one of ours.
                AttemptKind::Exited | AttemptKind::Signalled => {
                    if reason.is_some() {
                        return Err(BodyReader::wrong_shape(
                            "reason",
                            "absent for a launched attempt",
                        ));
                    }
                    i32::try_from(outcome.integral("detail")?)
                        .map(drop)
                        .map_err(|_| {
                            BodyReader::wrong_shape(
                                "detail",
                                "a whole number an exit status can be",
                            )
                        })?;
                }
                // The timed-out detail is a duration in milliseconds, encoded
                // with `CanonicalJson::saturating_integer` from a `u128` count:
                // never negative, and never past the safe-integer bound the
                // clamp enforces. `integral` already refuses anything outside
                // that bound, so what is left to say is the sign.
                AttemptKind::TimedOut => {
                    if reason.is_some() {
                        return Err(BodyReader::wrong_shape(
                            "reason",
                            "absent for a launched attempt",
                        ));
                    }
                    if outcome.integral("detail")? < 0 {
                        return Err(BodyReader::wrong_shape(
                            "detail",
                            "a non-negative whole number of milliseconds",
                        ));
                    }
                }
                AttemptKind::NeverLaunched => {
                    outcome.text("detail")?;
                }
            }
            reason
                .map(|value| {
                    PreLaunchReason::from_canonical(value).ok_or_else(|| {
                        BodyReader::wrong_shape("reason", "a closed pre-launch cause and subtype")
                    })
                })
                .transpose()
        })
    }
}

impl fmt::Display for AttemptOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ended(outcome) => outcome.fmt(f),
            Self::NeverLaunched(failure) => write!(f, "never launched: {failure}"),
        }
    }
}

/// Whether the Activation authorizes another attempt after this one.
///
/// This is the distinction the lifecycle turns on: whether a terminal
/// `WakingResult` determines the Activation's fate, or records alone and
/// leaves it unresolved. It is stated before the attempt runs, because the
/// transaction that records the result decides it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AttemptAuthority {
    /// No further attempt is authorized, so this attempt settles the Activation.
    #[default]
    Final,
    /// Another attempt is authorized, so a failure here leaves the Activation
    /// unresolved.
    AnotherPermitted,
    /// Another attempt is authorized after one of these failures, and after
    /// nothing else.
    AnotherPermittedAfter(Vec<AttemptTest>),
}

impl AttemptAuthority {
    /// The authority of the attempt at `coordinates` under a Summon's
    /// authored `retry` policy.
    ///
    /// The ordinal counts every Waking of the Activation, a replay after an
    /// ambiguous one included, so the attempt that reaches the policy's total
    /// is final. So is every attempt of a Summon with no policy.
    #[must_use]
    pub fn under(retry: Option<&RetryPolicy>, coordinates: AttemptCoordinates) -> Self {
        retry
            .filter(|retry| coordinates.ordinal() < retry.attempts() - 1)
            .map_or(Self::Final, |retry| {
                Self::AnotherPermittedAfter(retry.on().to_vec())
            })
    }
}

/// The terminal classification of one physical attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalClassification {
    disposition: Disposition,
    detail: Option<DispositionDetail>,
}

impl TerminalClassification {
    /// The one classification that carries no detail: the contract was
    /// satisfied.
    #[must_use]
    pub const fn resolved() -> Self {
        Self {
            disposition: Disposition::Resolved,
            detail: None,
        }
    }

    /// The classification `detail` names.
    #[must_use]
    pub const fn detailed(detail: DispositionDetail) -> Self {
        Self {
            disposition: detail.code.disposition(),
            detail: Some(detail),
        }
    }

    #[must_use]
    pub const fn disposition(&self) -> Disposition {
        self.disposition
    }

    /// The registered detail, absent exactly when the disposition is
    /// `resolved`.
    #[must_use]
    pub const fn detail(&self) -> Option<&DispositionDetail> {
        self.detail.as_ref()
    }

    /// Whether this attempt determines the Activation's semantic fate.
    ///
    /// A `resolved` attempt always does: there is nothing left to attempt. A
    /// failed attempt does unless the Activation authorizes another one after
    /// `outcome`, in which case its `WakingResult` records alone. An attempt
    /// the engine ended for passing a limit is never one of the failures a
    /// policy names, whatever the process exited with: that end is the
    /// engine's doing, and `outcome` is only what it looked like.
    #[must_use]
    pub fn settles_activation(
        &self,
        outcome: &AttemptOutcome,
        authority: &AttemptAuthority,
    ) -> bool {
        self.disposition == Disposition::Resolved
            || match authority {
                AttemptAuthority::Final => true,
                AttemptAuthority::AnotherPermitted => false,
                AttemptAuthority::AnotherPermittedAfter(failures) => {
                    let attempt = outcome.recorded();
                    self.ended_by_a_limit()
                        || !failures.iter().any(|failure| attempt.matches(*failure))
                }
            }
    }

    /// Whether the engine ended the payload to enforce a limit.
    fn ended_by_a_limit(&self) -> bool {
        self.detail().is_some_and(|detail| {
            matches!(
                detail.code(),
                DetailCode::StdioCaptureLimitExceeded
                    | DetailCode::ScratchLimitExceeded
                    | DetailCode::ScratchUnmeasurable
            )
        })
    }

    /// The canonical `disposition_detail` member: `null` exactly when the
    /// disposition is `resolved`.
    #[must_use]
    pub fn to_canonical_value(&self) -> CanonicalJson {
        self.detail
            .as_ref()
            .map_or_else(CanonicalJson::null, DispositionDetail::to_canonical_value)
    }
}

impl fmt::Display for TerminalClassification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.detail {
            Some(detail) => detail.fmt(f),
            None => f.write_str(self.disposition.key()),
        }
    }
}

/// Classifies one physical attempt from what the sandbox reported and what the
/// declared slots were observed to hold.
///
/// The order of the two questions is the whole of the rule. A process that
/// never ran, was killed, timed out, or chose a non-zero status has already
/// failed physically, and asking its contract would be asking a question its
/// outcome makes meaningless — the slots are still *observed*, because
/// per-slot candidates are evidence a consumer of the failure may bind, but they do not
/// classify. Only a process that ran to a zero exit reaches the contract, and
/// there the first unsatisfied slot in canonical order decides.
#[must_use]
pub fn classify(outcome: &AttemptOutcome, slots: &[SlotObservation]) -> TerminalClassification {
    if let Some(detail) = physical_failure(outcome) {
        return TerminalClassification::detailed(detail);
    }
    match slots.iter().find_map(SlotObservation::unsatisfied) {
        Some((slot, failure)) => {
            TerminalClassification::detailed(unsatisfied_detail(slot, failure))
        }
        None => TerminalClassification::resolved(),
    }
}

/// The execution failure this outcome is, or `None` when the payload ran to a
/// zero exit and the contract has yet to be asked.
fn physical_failure(outcome: &AttemptOutcome) -> Option<DispositionDetail> {
    match outcome {
        AttemptOutcome::NeverLaunched(failure) => Some(failure.detail()),
        AttemptOutcome::Ended(TerminalOutcome::TimedOut { .. }) => {
            Some(DispositionDetail::timeout())
        }
        AttemptOutcome::Ended(TerminalOutcome::Signalled { signal }) => {
            Some(DispositionDetail::signalled(*signal))
        }
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }) => None,
        AttemptOutcome::Ended(TerminalOutcome::Exited { code }) => {
            Some(DispositionDetail::nonzero_exit(*code))
        }
    }
}

/// The contract failure one unsatisfied slot is.
fn unsatisfied_detail(slot: &Name, failure: &SlotFailure) -> DispositionDetail {
    match failure {
        SlotFailure::Missing => DispositionDetail::slot_missing(slot.clone()),
        SlotFailure::KindMismatch => DispositionDetail::slot_kind_mismatch(slot.clone()),
        SlotFailure::AdapterRefused(_) => DispositionDetail::slot_adapter_failed(slot.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slot_observation::SlotCandidate;
    use giwri_domain::{ContentDigest, DigestDomain, WakingId};
    use giwri_grammar::SlotKind;
    use giwri_sandbox::{Unavailability, UnavailableReason};
    use std::time::Duration;

    fn name(value: &str) -> Name {
        Name::new(value).expect("a canonical slot name")
    }

    /// One `outcome` member, as a stored history would hold it.
    fn outcome(kind: &str, detail: CanonicalJson) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string(kind)),
            member("detail", detail),
        ])
    }

    #[test]
    fn never_launched_attempts_record_closed_cause_and_typed_subtype() {
        let failures = [
            PreLaunchFailure::Sandbox(SandboxError::Unavailable(Unavailability::new(
                UnavailableReason::UsernsDenied,
                "host said something diagnostic",
            ))),
            PreLaunchFailure::Sandbox(SandboxError::SetupFailed {
                stage: giwri_sandbox::SetupStage::RootConstruction,
                step: giwri_sandbox::SetupStep::PivotRoot,
                detail: "mount diagnostic".to_owned(),
            }),
            PreLaunchFailure::SecretUnresolved {
                reference: name("agent-api"),
                reason: SecretUnavailable::Unconfigured,
                diagnostic: None,
            },
            PreLaunchFailure::CaptureUnenforceable {
                detail: "transport diagnostic".to_owned(),
            },
        ];
        for failure in failures {
            let reason = failure.reason();
            let recorded = AttemptOutcome::NeverLaunched(failure).to_canonical_value();
            assert_eq!(
                AttemptOutcome::validate("outcome", &recorded),
                Ok(Some(reason))
            );
        }
        let diagnostic = "untrusted pre-launch diagnostic";
        for failure in [
            PreLaunchFailure::Sandbox(SandboxError::Refused(diagnostic.to_owned())),
            PreLaunchFailure::Sandbox(SandboxError::SpawnFailed {
                detail: diagnostic.to_owned(),
            }),
            PreLaunchFailure::CaptureUnenforceable {
                detail: diagnostic.to_owned(),
            },
        ] {
            assert!(failure.to_string().contains(diagnostic));
            assert!(
                !encoded(&AttemptOutcome::NeverLaunched(failure).to_canonical_value())
                    .contains(diagnostic)
            );
        }
        assert_eq!(
            AttemptOutcome::validate(
                "outcome",
                &outcome("never_launched", CanonicalJson::string("legacy diagnostic")),
            ),
            Ok(None),
            "a historical outcome without structured reason remains readable"
        );
    }

    #[test]
    fn recorded_attempts_match_typed_predicates_without_reading_diagnostics() {
        let refused = AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(
            SandboxError::Refused("arbitrary host diagnostic".to_owned()),
        ));
        let fact = RecordedAttempt::decode(&refused.to_canonical_value()).unwrap();
        assert_eq!(
            fact,
            RecordedAttempt::NeverLaunched(Some(PreLaunchReason::SandboxRefused))
        );
        assert!(fact.matches(giwri_grammar::AttemptTest::NeverLaunched(
            giwri_grammar::PreLaunchMatch::SandboxRefused
        )));
        assert!(!fact.matches(giwri_grammar::AttemptTest::NeverLaunched(
            giwri_grammar::PreLaunchMatch::SandboxSpawnFailed
        )));
        let legacy = outcome("never_launched", CanonicalJson::string("historical prose"));
        assert_eq!(
            RecordedAttempt::decode(&legacy),
            Ok(RecordedAttempt::NeverLaunched(None))
        );
        assert!(!RecordedAttempt::NeverLaunched(None).matches(
            giwri_grammar::AttemptTest::NeverLaunched(
                giwri_grammar::PreLaunchMatch::SandboxRefused
            )
        ));
        let exited = AttemptOutcome::Ended(TerminalOutcome::Exited { code: 2 });
        assert!(
            RecordedAttempt::decode(&exited.to_canonical_value())
                .unwrap()
                .matches(giwri_grammar::AttemptTest::Exited(2))
        );
        let signalled = AttemptOutcome::Ended(TerminalOutcome::Signalled { signal: 9 });
        assert!(
            RecordedAttempt::decode(&signalled.to_canonical_value())
                .unwrap()
                .matches(giwri_grammar::AttemptTest::Signalled(9))
        );
        let timed_out = AttemptOutcome::Ended(TerminalOutcome::TimedOut {
            limit: Duration::from_millis(37),
        });
        assert!(
            RecordedAttempt::decode(&timed_out.to_canonical_value())
                .unwrap()
                .matches(giwri_grammar::AttemptTest::TimedOut)
        );
    }

    /// The validator admits exactly the numeric domains the encoder writes,
    /// and no wider.
    ///
    /// This is the whole trust check a stored `WakingResult` gets before its
    /// projections are used, so a number it lets through is a number the engine
    /// then treats as an observed exit status, signal, or elapsed interval. An
    /// exit status and a signal are `i32` where they are produced; a timed-out
    /// detail is a saturating non-negative millisecond count. A stored value
    /// outside either describes an outcome this runtime cannot construct and
    /// therefore cannot have written.
    #[test]
    fn the_outcome_validator_admits_only_what_its_encoder_can_write() {
        for kind in ["exited", "signalled"] {
            AttemptOutcome::validate("outcome", &outcome(kind, CanonicalJson::integer(i32::MAX)))
                .expect("the widest status this runtime can produce");
            AttemptOutcome::validate("outcome", &outcome(kind, CanonicalJson::integer(i32::MIN)))
                .expect("and the narrowest");
            for beyond in [i128::from(i32::MAX) + 1, i128::from(i32::MIN) - 1] {
                assert!(
                    AttemptOutcome::validate(
                        "outcome",
                        &outcome(kind, CanonicalJson::saturating_integer(beyond)),
                    )
                    .is_err(),
                    "{beyond} is not a status a {kind} outcome can carry"
                );
            }
        }

        AttemptOutcome::validate(
            "outcome",
            &outcome("timed_out", CanonicalJson::saturating_integer(0)),
        )
        .expect("an interval of no length is still an interval");
        assert!(
            AttemptOutcome::validate("outcome", &outcome("timed_out", CanonicalJson::integer(-1)),)
                .is_err(),
            "a ceiling is never a negative number of milliseconds"
        );

        // The shapes the validator already refused, still refused.
        assert!(
            AttemptOutcome::validate(
                "outcome",
                &outcome("exited", CanonicalJson::string("nought")),
            )
            .is_err(),
            "a numeric kind carries a number"
        );
        assert!(
            AttemptOutcome::validate(
                "outcome",
                &outcome("never_launched", CanonicalJson::integer(1)),
            )
            .is_err(),
            "and a never-launched one carries the sandbox's own prose"
        );
        assert!(
            AttemptOutcome::validate("outcome", &outcome("vanished", CanonicalJson::integer(0)))
                .is_err(),
            "a kind this build does not write is not a kind"
        );
    }

    fn digest(bytes: &[u8]) -> ContentDigest {
        ContentDigest::compute(DigestDomain::FileContent, bytes)
    }

    fn satisfied(slot: &str) -> SlotObservation {
        SlotObservation::satisfied(SlotCandidate::new(
            name(slot),
            SlotKind::File,
            digest(b"value"),
        ))
    }

    fn unsatisfied(slot: &str, failure: SlotFailure) -> SlotObservation {
        SlotObservation::unsatisfied_by(name(slot), failure)
    }

    fn encoded(value: &CanonicalJson) -> String {
        String::from_utf8(value.to_canonical_bytes()).expect("canonical bytes are UTF-8")
    }

    /// The frozen registry, stated as the table it is: every code, its
    /// disposition, its evidence shape, and its spelling.
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the registry is a frozen table and this is that table, written out; \
                  splitting it would put the frozen order in two places"
    )]
    fn the_detail_code_registry_is_the_frozen_table() {
        let expected = [
            (
                DetailCode::NonzeroExit,
                "nonzero_exit",
                Disposition::ExecutionFailed,
                EvidenceShape::ExitCode,
            ),
            (
                DetailCode::Signalled,
                "signalled",
                Disposition::ExecutionFailed,
                EvidenceShape::Signal,
            ),
            (
                DetailCode::Timeout,
                "timeout",
                Disposition::ExecutionFailed,
                EvidenceShape::Absent,
            ),
            (
                DetailCode::SpawnFailed,
                "spawn_failed",
                Disposition::ExecutionFailed,
                EvidenceShape::Absent,
            ),
            (
                DetailCode::SlotMissing,
                "slot_missing",
                Disposition::ContractFailed,
                EvidenceShape::Slot,
            ),
            (
                DetailCode::SlotKindMismatch,
                "slot_kind_mismatch",
                Disposition::ContractFailed,
                EvidenceShape::Slot,
            ),
            (
                DetailCode::SlotAdapterFailed,
                "slot_adapter_failed",
                Disposition::ContractFailed,
                EvidenceShape::Slot,
            ),
            (
                DetailCode::AmbiguousRetryUnsafe,
                "ambiguous_retry_unsafe",
                Disposition::Abandoned,
                EvidenceShape::Absent,
            ),
            (
                DetailCode::RetryLimitExhausted,
                "retry_limit_exhausted",
                Disposition::Abandoned,
                EvidenceShape::Absent,
            ),
            // Registered by M2.1 R6, additively and at the end: widening the
            // registry is an additive schema change, and reordering the codes
            // this build already listed would not be.
            (
                DetailCode::SecretUnresolved,
                "secret_unresolved",
                Disposition::ExecutionFailed,
                EvidenceShape::Absent,
            ),
            // The two the one-way STDIO boundary added, appended for the same
            // reason: a code joins the end of the registry, and reordering the
            // ones this build already listed would not be additive.
            (
                DetailCode::StdioCaptureLimitExceeded,
                "stdio_capture_limit_exceeded",
                Disposition::ExecutionFailed,
                EvidenceShape::Absent,
            ),
            (
                DetailCode::CaptureUnenforceable,
                "capture_unenforceable",
                Disposition::ExecutionFailed,
                EvidenceShape::Absent,
            ),
            (
                DetailCode::GroupStop,
                "group_stop",
                Disposition::Cancelled,
                EvidenceShape::GroupStop,
            ),
            (
                DetailCode::OutcomeUnmatched,
                "outcome_unmatched",
                Disposition::ContractFailed,
                EvidenceShape::Absent,
            ),
            (
                DetailCode::UnclaimedExit,
                "unclaimed_exit",
                Disposition::ExecutionFailed,
                EvidenceShape::ExitCode,
            ),
            // The engine's scratch watchdog, appended: it stops the payload
            // itself, so it is the one mechanism that knows why it ended.
            (
                DetailCode::ScratchLimitExceeded,
                "scratch_limit_exceeded",
                Disposition::ExecutionFailed,
                EvidenceShape::Absent,
            ),
            // The same watchdog's other reason, which claims no breach.
            (
                DetailCode::ScratchUnmeasurable,
                "scratch_unmeasurable",
                Disposition::ExecutionFailed,
                EvidenceShape::Absent,
            ),
            // An expansion site's three, appended: no Activation ends with one.
            (
                DetailCode::MappedKeyInvalid,
                "mapped_key_invalid",
                Disposition::ContractFailed,
                EvidenceShape::Element,
            ),
            (
                DetailCode::MappedKeyDuplicate,
                "mapped_key_duplicate",
                Disposition::ContractFailed,
                EvidenceShape::Element,
            ),
            (
                DetailCode::PopulationLimitExceeded,
                "population_limit_exceeded",
                Disposition::ContractFailed,
                EvidenceShape::Members,
            ),
        ];

        assert_eq!(expected.len(), DetailCode::ALL.len());
        for (index, (code, keyword, disposition, shape)) in expected.into_iter().enumerate() {
            assert_eq!(DetailCode::ALL[index], code);
            assert_eq!(code.keyword(), keyword);
            assert_eq!(code.to_string(), keyword);
            assert_eq!(DetailCode::of_keyword(keyword), Some(code));
            assert_eq!(code.disposition(), disposition);
            assert_eq!(code.evidence_shape(), shape);
        }
        assert_eq!(DetailCode::of_keyword("exploded"), None);
        assert_ne!(DetailCode::Timeout, DetailCode::SpawnFailed);
        assert!(DetailCode::NonzeroExit < DetailCode::Signalled);

        // No code details `resolved`: the one disposition with nothing to
        // detail is the one that carries no detail at all.
        assert!(
            DetailCode::ALL
                .into_iter()
                .all(|code| code.disposition() != Disposition::Resolved)
        );
    }

    /// Only a mechanism whose cause the engine can establish gets a typed
    /// resource-limit code, and today exactly three do.
    ///
    /// Two come from the engine's own bounded reader and the third from its
    /// scratch watchdog; each stops the payload itself, so each knows why it
    /// stopped. Nothing else does. R0 measured that a CPU breach under the
    /// helper's soft-equals-hard spelling is an uncatchable `SIGKILL`
    /// indistinguishable from the supervisor's own timeout kill, and CPU is not
    /// an admitted dimension anyway. The scratch footprint gained its code when
    /// its mechanism moved from a tmpfs `ENOSPC` — which a payload may answer
    /// with any exit it likes, so the engine could attribute nothing — to the
    /// watchdog, which sends the stop and so is the cause on record. This pins
    /// the set: registering a code is a deliberate act with a mechanism behind
    /// it, not a tidying-up.
    #[test]
    fn a_typed_resource_limit_code_exists_only_where_the_backend_can_establish_the_cause() {
        // An expansion site's own limit counts elements the engine read, and
        // stops no process.
        let resource_caused: Vec<DetailCode> = DetailCode::ALL
            .into_iter()
            .filter(|code| !code.is_of_expansion_site())
            .filter(|code| {
                code.keyword().contains("capture") || code.keyword().ends_with("limit_exceeded")
            })
            .collect();
        assert_eq!(
            resource_caused,
            vec![
                DetailCode::StdioCaptureLimitExceeded,
                DetailCode::CaptureUnenforceable,
                DetailCode::ScratchLimitExceeded,
            ],
            "the engine's own reader and its own watchdog are the only mechanisms that know \
             why they stopped — `retry_limit_exhausted` names a retry budget rather than a \
             machine resource, and is not one of these"
        );
        for absent in [
            "scratch_footprint_exceeded",
            "cpu_limit_exceeded",
            "memory_limit_exceeded",
            "core_limit_exceeded",
        ] {
            assert_eq!(
                DetailCode::of_keyword(absent),
                None,
                "{absent} would claim an attribution nothing has measured"
            );
        }

        // And an unprovable end keeps the classification it would have had
        // under no ceiling at all. `physical_failure` reads the outcome and
        // nothing else — not the envelope, not the streams — so a payload the
        // kernel refused an `ENOSPC` to is an ordinary nonzero exit.
        assert_eq!(
            physical_failure(&AttemptOutcome::Ended(TerminalOutcome::Exited { code: 1 })),
            Some(DispositionDetail::nonzero_exit(1))
        );
        assert_eq!(
            physical_failure(&AttemptOutcome::Ended(TerminalOutcome::Signalled {
                signal: 9
            })),
            Some(DispositionDetail::signalled(9)),
            "a kill is a kill: the engine may not read a configured ceiling into a signal it \
             cannot attribute"
        );
        assert_eq!(
            physical_failure(&AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 })),
            None
        );
    }

    /// Every code has exactly one constructor, and each constructor produces
    /// evidence of the shape its code registers. A detail whose evidence
    /// contradicts its code is therefore unrepresentable rather than refused at
    /// run time, which is the strongest form of "changing a listed code's
    /// evidence shape is a layout change".
    #[test]
    fn every_registered_code_is_reachable_only_through_its_own_shape() {
        let details = [
            DispositionDetail::nonzero_exit(3),
            DispositionDetail::signalled(9),
            DispositionDetail::timeout(),
            DispositionDetail::spawn_failed(),
            DispositionDetail::slot_missing(name("report")),
            DispositionDetail::slot_kind_mismatch(name("report")),
            DispositionDetail::slot_adapter_failed(name("report")),
            DispositionDetail::ambiguous_retry_unsafe(),
            DispositionDetail::retry_limit_exhausted(),
            DispositionDetail::secret_unresolved(),
            DispositionDetail::stdio_capture_limit_exceeded(),
            DispositionDetail::capture_unenforceable(),
            DispositionDetail::outcome_unmatched(),
            DispositionDetail::unclaimed_exit(0),
            DispositionDetail::scratch_limit_exceeded(),
            DispositionDetail::scratch_unmeasurable(),
            DispositionDetail::mapped_key_invalid(0),
            DispositionDetail::mapped_key_duplicate(3),
            DispositionDetail::population_limit_exceeded(1_001),
        ];

        let generic_codes: Vec<_> = DetailCode::ALL
            .into_iter()
            .filter(|code| *code != DetailCode::GroupStop)
            .collect();
        assert_eq!(details.len(), generic_codes.len());
        for (index, detail) in details.iter().enumerate() {
            let code = generic_codes[index];
            assert_eq!(detail.code(), code);
            assert_eq!(
                detail.evidence().shape(),
                code.evidence_shape(),
                "for {code}"
            );
            assert_eq!(detail.disposition(), code.disposition(), "for {code}");
            assert_eq!(
                detail.to_string(),
                format!("{}/{}", code.disposition().key(), code.keyword())
            );
        }
        assert!(format!("{:?}", details[0]).contains("DispositionDetail"));
        assert_ne!(details[0], details[1]);
        assert_eq!(DetailCode::GroupStop.disposition(), Disposition::Cancelled);
        assert_eq!(
            DetailCode::GroupStop.evidence_shape(),
            EvidenceShape::GroupStop
        );
        let group_stop = TerminalEvidence::decode(
            EvidenceShape::GroupStop,
            "terminal_evidence",
            &CanonicalJson::null(),
        );
        assert!(
            matches!(group_stop, Err(RecordDecodeError::Malformed(_))),
            "GroupStop evidence belongs to its group-specific record schema"
        );
        assert!(EvidenceShape::Absent < EvidenceShape::GroupStop);
        for detail in &details {
            assert_eq!(
                DispositionDetail::decode("disposition_detail", &detail.to_canonical_value()),
                Ok(detail.clone())
            );
        }
        for (code, evidence) in [
            ("mapped_key_invalid", r#"{"element":-1}"#),
            ("population_limit_exceeded", r#"{"members":4294967296}"#),
            ("nonzero_exit", r#"{"exit_code":2147483648}"#),
        ] {
            let text = format!(r#"{{"code":"{code}","terminal_evidence":{evidence}}}"#);
            let detail = CanonicalJson::parse(text.as_bytes()).unwrap();
            let decoded = DispositionDetail::decode("disposition_detail", &detail);
            let malformed = matches!(decoded, Err(RecordDecodeError::Malformed(_)));
            assert!(malformed, "{text}");
        }
    }

    /// The envelope is exactly two always-present members, and
    /// `terminal_evidence` is `null` for a code that registers none.
    #[test]
    fn the_detail_envelope_is_the_frozen_two_member_shape() {
        let cases = [
            (
                DispositionDetail::nonzero_exit(3),
                r#"{"code":"nonzero_exit","terminal_evidence":{"exit_code":3}}"#,
            ),
            (
                DispositionDetail::signalled(9),
                r#"{"code":"signalled","terminal_evidence":{"signal":9}}"#,
            ),
            (
                DispositionDetail::timeout(),
                r#"{"code":"timeout","terminal_evidence":null}"#,
            ),
            (
                DispositionDetail::slot_missing(name("report")),
                r#"{"code":"slot_missing","terminal_evidence":{"slot":"report"}}"#,
            ),
        ];

        for (detail, expected) in cases {
            assert_eq!(encoded(&detail.to_canonical_value()), expected);
        }
    }

    /// The load-bearing rule: a zero exit is permission to ask the contract,
    /// never an answer to it.
    #[test]
    fn a_zero_exit_is_success_only_when_every_declared_slot_is_satisfied() {
        let zero = AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 });

        let resolved = classify(&zero, &[satisfied("report"), satisfied("workspace")]);
        assert_eq!(resolved, TerminalClassification::resolved());
        assert_eq!(resolved.disposition(), Disposition::Resolved);
        assert_eq!(resolved.detail(), None);
        assert_eq!(resolved.to_string(), "resolved");
        assert_eq!(encoded(&resolved.to_canonical_value()), "null");

        assert_eq!(
            classify(&zero, &[]),
            TerminalClassification::resolved(),
            "a Summon declaring no slots has a contract that is satisfied, not one that is skipped"
        );

        let failed = classify(
            &zero,
            &[
                satisfied("workspace"),
                unsatisfied("report", SlotFailure::Missing),
            ],
        );
        assert_eq!(failed.disposition(), Disposition::ContractFailed);
        assert_eq!(
            failed
                .detail()
                .expect("a contract failure is detailed")
                .code(),
            DetailCode::SlotMissing
        );
        assert_eq!(failed.to_string(), "contract_failed/slot_missing");
    }

    /// One per execution-failure class, including the two that no exit status
    /// could express.
    #[test]
    fn every_physical_failure_class_reaches_its_registered_code() {
        let unavailable = SandboxError::Unavailable(Unavailability::new(
            UnavailableReason::UsernsDenied,
            "no user namespaces here",
        ));
        let cases = [
            (
                AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
                DetailCode::NonzeroExit,
                TerminalEvidence::ExitCode(3),
            ),
            (
                AttemptOutcome::Ended(TerminalOutcome::Signalled { signal: 9 }),
                DetailCode::Signalled,
                TerminalEvidence::Signal(9),
            ),
            (
                AttemptOutcome::Ended(TerminalOutcome::TimedOut {
                    limit: Duration::from_secs(1),
                }),
                DetailCode::Timeout,
                TerminalEvidence::Absent,
            ),
            (
                AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(unavailable.clone())),
                DetailCode::SpawnFailed,
                TerminalEvidence::Absent,
            ),
            (
                AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(SandboxError::Refused(
                    "no payload".to_owned(),
                ))),
                DetailCode::SpawnFailed,
                TerminalEvidence::Absent,
            ),
            (
                AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(
                    SandboxError::SpawnFailed {
                        detail: "no such image".to_owned(),
                    },
                )),
                DetailCode::SpawnFailed,
                TerminalEvidence::Absent,
            ),
            (
                AttemptOutcome::NeverLaunched(PreLaunchFailure::SecretUnresolved {
                    reference: name("agent-api"),
                    reason: SecretUnavailable::Unconfigured,
                    diagnostic: None,
                }),
                DetailCode::SecretUnresolved,
                TerminalEvidence::Absent,
            ),
        ];

        for (outcome, code, evidence) in cases {
            // The slots are satisfied, so nothing but the physical outcome can
            // be what produced the classification.
            let classified = classify(&outcome, &[satisfied("report")]);
            assert_eq!(
                classified.disposition(),
                Disposition::ExecutionFailed,
                "for {outcome}"
            );
            let detail = classified.detail().expect("a failure is detailed");
            assert_eq!(detail.code(), code, "for {outcome}");
            assert_eq!(detail.evidence(), &evidence, "for {outcome}");
        }

        // A physical failure classifies even when a slot also failed: asking
        // the contract of a process that never ran is meaningless.
        let never_ran = AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(unavailable));
        let classified = classify(&never_ran, &[unsatisfied("report", SlotFailure::Missing)]);
        assert_eq!(
            classified.detail().unwrap().code(),
            DetailCode::SpawnFailed,
            "the physical outcome decides before the contract is asked"
        );
        assert!(!never_ran.ran());
        assert!(AttemptOutcome::Ended(TerminalOutcome::Exited { code: 1 }).ran());
    }

    /// A Waking refused because a resource ceiling could not be established is
    /// visibly a different thing from a payload that ran and failed.
    ///
    /// Two refusals, two shapes. The engine's own transport refuses with
    /// `capture_unenforceable`, which asserts that no payload process ran; a
    /// helper that could not stage the scratch surface refuses at the
    /// `scratch-surface` setup step, which reaches `spawn_failed` — the code for
    /// an authorized attempt under which no payload ran at all — carrying the
    /// sandbox's own prose so an operator reads which host facility was at
    /// fault. Neither can be confused with a payload's nonzero exit, which is
    /// the distinction R7 asks for.
    #[test]
    fn a_refusal_to_establish_a_ceiling_is_not_a_payload_failure() {
        let unbounded = SandboxError::SetupFailed {
            stage: giwri_sandbox::SetupStage::RootConstruction,
            step: giwri_sandbox::SetupStep::ScratchSurface,
            detail: "the scratch directory could not be bound".to_owned(),
        };
        let refused = AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(unbounded));
        let classified = classify(&refused, &[satisfied("report")]);
        assert_eq!(
            classified.detail().expect("a refusal is detailed").code(),
            DetailCode::SpawnFailed
        );
        assert!(
            !refused.ran(),
            "a ceiling that could not be established is refused before the payload, so there \
             is no payload disposition to report"
        );
        assert!(
            refused.to_string().contains("scratch-surface"),
            "the step an operator must act on survives into the record: {refused}"
        );

        let unenforceable = AttemptOutcome::NeverLaunched(PreLaunchFailure::CaptureUnenforceable {
            detail: "the endpoint could not be created".to_owned(),
        });
        assert_eq!(
            classify(&unenforceable, &[satisfied("report")])
                .detail()
                .expect("a refusal is detailed")
                .code(),
            DetailCode::CaptureUnenforceable
        );
        assert!(!unenforceable.ran());

        let ran_and_failed = AttemptOutcome::Ended(TerminalOutcome::Exited { code: 1 });
        assert!(ran_and_failed.ran());
        assert_eq!(
            classify(&ran_and_failed, &[satisfied("report")])
                .detail()
                .expect("a failure is detailed")
                .code(),
            DetailCode::NonzeroExit,
            "a payload that ran and chose a status is none of the above"
        );
    }

    /// The first unsatisfied slot in canonical order decides, and each slot
    /// failure reaches its own registered code.
    #[test]
    fn each_slot_failure_reaches_its_own_contract_failure_code() {
        let zero = AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 });
        let cases = [
            (SlotFailure::Missing, DetailCode::SlotMissing),
            (SlotFailure::KindMismatch, DetailCode::SlotKindMismatch),
            (
                SlotFailure::AdapterRefused("not an array".to_owned()),
                DetailCode::SlotAdapterFailed,
            ),
        ];

        for (failure, code) in cases {
            let classified = classify(&zero, &[unsatisfied("report", failure.clone())]);
            let detail = classified.detail().expect("a contract failure is detailed");
            assert_eq!(detail.code(), code, "for {failure}");
            assert_eq!(
                detail.evidence(),
                &TerminalEvidence::Slot(name("report")),
                "the evidence names the slot that was not satisfied"
            );
        }

        let classified = classify(
            &zero,
            &[
                unsatisfied("alpha", SlotFailure::KindMismatch),
                unsatisfied("beta", SlotFailure::Missing),
            ],
        );
        assert_eq!(
            classified.detail().unwrap().evidence(),
            &TerminalEvidence::Slot(name("alpha")),
            "the first unsatisfied slot in the order observed decides"
        );
    }

    /// The distinction the whole lifecycle turns on: whether this attempt
    /// determines the Activation's fate or records alone.
    #[test]
    fn a_failed_attempt_settles_the_activation_only_when_no_other_is_authorized() {
        let resolved = TerminalClassification::resolved();
        let outcome = AttemptOutcome::Ended(TerminalOutcome::Exited { code: 1 });
        let failed = classify(&outcome, &[]);

        assert!(resolved.settles_activation(&outcome, &AttemptAuthority::Final));
        assert!(
            resolved.settles_activation(&outcome, &AttemptAuthority::AnotherPermitted),
            "a resolved attempt leaves nothing to attempt again"
        );
        assert!(failed.settles_activation(&outcome, &AttemptAuthority::Final));
        assert!(
            !failed.settles_activation(&outcome, &AttemptAuthority::AnotherPermitted),
            "a retryable failure leaves the Activation unresolved"
        );
        assert_eq!(AttemptAuthority::default(), AttemptAuthority::Final);
        assert!(format!("{:?}", AttemptAuthority::AnotherPermitted).contains("AnotherPermitted"));
    }

    /// A retry policy permits another attempt only after a failure it names,
    /// and only while one is left; an ambiguous attempt's replay is counted
    /// by its ordinal like any other.
    #[test]
    fn a_retry_policy_permits_another_attempt_only_after_the_failures_it_names() {
        let definition: toml::Value = toml::from_str(
            "command = ['true']\nretry = { on = [{ kind = 'exited', exit_code = 75 }, { kind = 'never_launched', category = 'capture_unenforceable' }], attempts = 3 }",
        )
        .unwrap();
        let retry = giwri_grammar::ConsumerSummon::from_authored(&definition, "summon")
            .unwrap()
            .retry
            .unwrap();
        let after = |ordinal| AttemptCoordinates::after(ordinal, WakingId::generate());
        let named = AttemptAuthority::AnotherPermittedAfter(retry.on().to_vec());
        for (coordinates, authority) in [
            (AttemptCoordinates::first(), &named),
            (after(1), &named),
            (after(2), &AttemptAuthority::Final),
            (after(3), &AttemptAuthority::Final),
        ] {
            assert_eq!(
                AttemptAuthority::under(Some(&retry), coordinates),
                *authority
            );
        }
        assert_eq!(
            AttemptAuthority::under(None, AttemptCoordinates::first()),
            AttemptAuthority::Final
        );

        let exited = |code| AttemptOutcome::Ended(TerminalOutcome::Exited { code });
        let unenforceable = AttemptOutcome::NeverLaunched(PreLaunchFailure::CaptureUnenforceable {
            detail: String::new(),
        });
        let signalled = AttemptOutcome::Ended(TerminalOutcome::Signalled { signal: 75 });
        let timed_out = AttemptOutcome::Ended(TerminalOutcome::TimedOut {
            limit: Duration::from_secs(1),
        });
        for (outcome, settles) in [
            (exited(75), false),
            (unenforceable, false),
            (exited(1), true),
            (exited(0), true),
            (signalled, true),
            (timed_out, true),
        ] {
            assert_eq!(
                classify(&outcome, &[]).settles_activation(&outcome, &named),
                settles,
                "{outcome}"
            );
        }
        for detail in [
            DispositionDetail::stdio_capture_limit_exceeded(),
            DispositionDetail::scratch_limit_exceeded(),
            DispositionDetail::scratch_unmeasurable(),
        ] {
            assert!(
                TerminalClassification::detailed(detail).settles_activation(&exited(75), &named),
                "an end the engine brought about is not the payload's own failure"
            );
        }
    }

    /// Immutable history carries only reasons this build enumerates.
    ///
    /// The live value is allowed the originating refusal's own words — an
    /// operator watching an invocation needs them — and the record is not. A
    /// diagnostic standing in for a provider adapter's arbitrary text is
    /// carried here and must reach the rendering and not the canonical body.
    #[test]
    fn a_pre_launch_secret_refusal_records_only_its_closed_reason() {
        let secretish = "s3cr3t-token-value";
        let failure = PreLaunchFailure::SecretUnresolved {
            reference: name("agent-api"),
            reason: SecretUnavailable::Unwritable,
            diagnostic: Some(format!("the adapter said: {secretish}")),
        };

        let rendered = failure.to_string();
        assert!(
            rendered.contains(secretish),
            "a reader watching the invocation still gets the refusal's own words: {rendered}"
        );

        let recorded =
            encoded(&AttemptOutcome::NeverLaunched(failure.clone()).to_canonical_value());
        assert!(
            !recorded.contains(secretish),
            "free provider text reached immutable history: {recorded}"
        );
        assert!(
            recorded.contains("agent-api"),
            "the declared requirement name is not a secret and is what an operator needs: \
             {recorded}"
        );
        assert!(
            recorded.contains("could not be written"),
            "the closed reason is what the record states: {recorded}"
        );
        assert_eq!(
            failure.canonical_detail(),
            "the required secret 'agent-api' could not be delivered: its ephemeral file could \
             not be written"
        );

        // Every reason renders, keywords are distinct, and each maps back from
        // the closed refusal it stands for — a vocabulary with a member nothing
        // produces is a vocabulary that has drifted from what it describes.
        let mut keywords = std::collections::BTreeSet::new();
        for reason in SecretUnavailable::ALL {
            assert!(
                keywords.insert(reason.keyword()),
                "{reason:?} is spelled twice"
            );
            assert_ne!(reason.to_string(), "");
            assert!(format!("{reason:?}").len() > 2);
        }
        assert_eq!(
            SecretUnavailable::of_resolution(SecretUnresolved::Undeclared),
            SecretUnavailable::Undeclared
        );
        assert_eq!(
            SecretUnavailable::of_resolution(SecretUnresolved::Unconfigured),
            SecretUnavailable::Unconfigured
        );
        assert_eq!(
            SecretUnavailable::of_resolution(SecretUnresolved::Absent),
            SecretUnavailable::Absent
        );
        assert_eq!(
            SecretUnavailable::of_delivery(&DeliveryFailure::NoPlacement(name("agent-api"))),
            SecretUnavailable::NoPlacement
        );
        assert_eq!(
            SecretUnavailable::of_delivery(&DeliveryFailure::Unwritable {
                reference: name("agent-api"),
                source: std::io::Error::other("refused"),
            }),
            SecretUnavailable::Unwritable
        );
        assert_eq!(
            SecretUnavailable::of_delivery(&DeliveryFailure::Unnameable {
                reference: name("agent-api"),
                detail: String::new(),
            }),
            SecretUnavailable::Unnameable
        );
        assert_eq!(
            SecretUnavailable::of_placement(&PlacementError::Unavailable(std::io::Error::other(
                "refused"
            ))),
            SecretUnavailable::PlacementUnavailable
        );
        assert_eq!(
            SecretUnavailable::of_placement(&PlacementError::Refused(
                crate::secret_placement::PlacementRefusal::ProjectRoot(std::path::PathBuf::from(
                    "/project"
                ))
            )),
            SecretUnavailable::PlacementRefused
        );
    }

    /// The sandbox's own taxonomy survives beside the classification, because
    /// the frozen code cannot express it.
    #[test]
    fn the_attempt_outcome_keeps_what_the_sandbox_actually_said() {
        let cases = [
            (
                AttemptOutcome::Ended(TerminalOutcome::Exited { code: 7 }),
                r#"{"detail":7,"kind":"exited"}"#,
                "exited 7",
            ),
            (
                AttemptOutcome::Ended(TerminalOutcome::Signalled { signal: 6 }),
                r#"{"detail":6,"kind":"signalled"}"#,
                "signalled 6",
            ),
            (
                AttemptOutcome::Ended(TerminalOutcome::TimedOut {
                    limit: Duration::from_millis(900),
                }),
                r#"{"detail":900,"kind":"timed_out"}"#,
                "timed out after 900ms",
            ),
        ];
        for (outcome, expected, rendered) in cases {
            assert_eq!(encoded(&outcome.to_canonical_value()), expected);
            assert_eq!(outcome.to_string(), rendered);
        }

        // Two refusals that share one registered code stay distinguishable by
        // their typed reason, without persisting arbitrary diagnostic text.
        let refused = AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(
            SandboxError::Refused("the ceiling is zero".into()),
        ));
        let missing =
            AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(SandboxError::SpawnFailed {
                detail: "payload: not found".to_owned(),
            }));
        assert_ne!(refused, missing);
        assert_eq!(
            classify(&refused, &[]).detail().unwrap().code(),
            classify(&missing, &[]).detail().unwrap().code()
        );
        assert!(encoded(&refused.to_canonical_value()).contains("sandbox_refused"));
        assert!(encoded(&missing.to_canonical_value()).contains("sandbox_spawn_failed"));
        assert!(!encoded(&refused.to_canonical_value()).contains("the ceiling is zero"));
        assert!(!encoded(&missing.to_canonical_value()).contains("payload: not found"));
        assert!(refused.to_string().starts_with("never launched: "));

        // The second source of a known non-launch renders and encodes as one
        // too, naming the requirement without carrying anything of its value.
        let failure = PreLaunchFailure::SecretUnresolved {
            reference: name("agent-api"),
            reason: SecretUnavailable::Absent,
            diagnostic: None,
        };
        assert_eq!(failure.detail(), DispositionDetail::secret_unresolved());
        assert_eq!(failure.sandbox(), None);
        // With no diagnostic to carry, the reading and the record say the same
        // thing — there is nothing extra to say and nothing is invented.
        assert_eq!(failure.to_string(), failure.canonical_detail());
        assert!(failure.to_string().ends_with("held no value"), "{failure}");
        let sandbox_failure =
            PreLaunchFailure::Sandbox(SandboxError::Refused("the ceiling is zero".into()));
        assert!(sandbox_failure.sandbox().is_some());
        assert_eq!(sandbox_failure.detail(), DispositionDetail::spawn_failed());
        assert_eq!(failure.clone(), failure);
        assert!(format!("{failure:?}").contains("SecretUnresolved"));

        let unresolved = AttemptOutcome::NeverLaunched(failure);
        assert!(!unresolved.ran());
        let rendered = encoded(&unresolved.to_canonical_value());
        assert!(rendered.contains("never_launched"), "{rendered}");
        assert!(rendered.contains("agent-api"), "{rendered}");
        assert_ne!(unresolved, refused);

        // A ceiling too large to render as milliseconds saturates rather than
        // refusing to state the outcome at all.
        let enormous = AttemptOutcome::Ended(TerminalOutcome::TimedOut {
            limit: Duration::MAX,
        });
        assert!(encoded(&enormous.to_canonical_value()).contains("timed_out"));
    }

    #[test]
    fn recorded_attempt_validation_rejects_impossible_numeric_and_reason_shapes() {
        let reason = PreLaunchReason::SandboxRefused.to_canonical_value();
        let outcome = |kind: &str, detail: CanonicalJson, reason: Option<CanonicalJson>| {
            let mut members = vec![
                member("kind", CanonicalJson::string(kind)),
                member("detail", detail),
            ];
            if let Some(reason) = reason {
                members.push(member("reason", reason));
            }
            CanonicalJson::object_of_distinct_members(members)
        };

        assert!(
            AttemptOutcome::validate(
                "outcome",
                &outcome("exited", CanonicalJson::integer(0), Some(reason.clone())),
            )
            .is_err()
        );
        assert!(
            AttemptOutcome::validate(
                "outcome",
                &outcome(
                    "exited",
                    CanonicalJson::exact_integer(i64::from(i32::MAX) + 1).unwrap(),
                    None,
                ),
            )
            .is_err()
        );
        assert!(
            AttemptOutcome::validate(
                "outcome",
                &outcome("timed_out", CanonicalJson::integer(1), Some(reason)),
            )
            .is_err()
        );
        assert!(
            AttemptOutcome::validate(
                "outcome",
                &outcome("timed_out", CanonicalJson::integer(-1), None),
            )
            .is_err()
        );
        assert!(
            AttemptOutcome::validate(
                "outcome",
                &outcome(
                    "never_launched",
                    CanonicalJson::string("sandbox refused"),
                    Some(CanonicalJson::string("unknown-reason")),
                ),
            )
            .is_err()
        );
    }

    /// The capture-transport refusal renders both ways — durably, and for an
    /// operator watching — and is never `spawn_failed`, which would assert a
    /// spawn was attempted.
    #[test]
    fn a_capture_transport_refusal_states_what_could_not_be_established() {
        let refusal = PreLaunchFailure::CaptureUnenforceable {
            detail: "the FIFO could not be created".to_owned(),
        };

        assert_eq!(refusal.detail(), DispositionDetail::capture_unenforceable());
        assert_eq!(refusal.detail().code(), DetailCode::CaptureUnenforceable);
        assert_eq!(
            refusal.detail().code().disposition(),
            Disposition::ExecutionFailed
        );
        assert_eq!(refusal.sandbox(), None, "the engine's own side refused");
        assert!(
            refusal
                .canonical_detail()
                .contains("the capture transport could not be established")
        );
        assert!(!refusal.canonical_detail().contains("the FIFO"));
        assert!(
            refusal
                .to_string()
                .contains("the FIFO could not be created")
        );

        assert_eq!(
            DispositionDetail::stdio_capture_limit_exceeded().code(),
            DetailCode::StdioCaptureLimitExceeded,
            "and the overflow code carries no evidence: a ceiling is not a slot"
        );
        assert_eq!(
            DispositionDetail::stdio_capture_limit_exceeded()
                .evidence()
                .shape(),
            EvidenceShape::Absent
        );
    }
}
