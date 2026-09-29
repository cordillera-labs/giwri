//! Principal identity, invocation cause, and the authority context that
//! composes them with chronology and annotation.
//!
//! Principal, invocation cause, executor, and content authorship are
//! independent dimensions, and GIWRI never infers one from another. The machine
//! that ran an operation does not name the actor who asked for it; the CLI that
//! carried a request is not itself the principal; the principal who records
//! content is not thereby its author. This module supplies the one canonical
//! way to establish those dimensions so that no record family invents a second.

use crate::{
    ActivationId, ExecutionContinuationId, ExecutorInstanceId, GraphInstanceId,
    ObservationTimestamp, PrincipalId, ProjectId, WakingId,
};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The kind of actor whose authority an operation exercises.
///
/// `tool` and `automation` are deliberately absent. A CLI, SDK, scheduler, or
/// webhook is an invocation mechanism used *by* a human, agent, or service; if
/// autonomous software genuinely holds the authority, it is an `Agent` or
/// `Service`, never the transport it arrived through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrincipalKind {
    Human,
    Agent,
    Service,
    Unknown,
}

/// Reference to the actor whose authority is exercised.
///
/// `stable_id` is an opaque scoped identity that never requires a real-world
/// legal identity; `label` is display metadata that may change without changing
/// who the principal is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrincipalRef {
    kind: PrincipalKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stable_id: Option<PrincipalId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
}

impl PrincipalRef {
    #[must_use]
    pub fn new(kind: PrincipalKind, stable_id: Option<PrincipalId>, label: Option<String>) -> Self {
        Self {
            kind,
            stable_id,
            label,
        }
    }

    /// The explicit unknown principal.
    ///
    /// GIWRI prefers this over heuristic attribution whenever no explicit,
    /// session, configured, or authenticated principal context exists.
    #[must_use]
    pub const fn unknown() -> Self {
        Self {
            kind: PrincipalKind::Unknown,
            stable_id: None,
            label: None,
        }
    }

    #[must_use]
    pub const fn kind(&self) -> PrincipalKind {
        self.kind
    }

    #[must_use]
    pub const fn stable_id(&self) -> Option<&PrincipalId> {
        self.stable_id.as_ref()
    }

    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
}

/// How the recorded principal was established.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionSource {
    InvocationOverride,
    SessionContext,
    ConfiguredDefault,
    Unknown,
}

/// The strength of the evidence behind a recorded principal.
///
/// A configured or explicitly selected profile is an assertion. "Recorded as
/// agent A3" means "proven to be agent A3" only where the record says the
/// identity was authenticated.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Assurance {
    #[default]
    Asserted,
    Authenticated,
}

/// A principal offered at one precedence level, with the evidence behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrincipalCandidate {
    principal: PrincipalRef,
    assurance: Assurance,
}

impl PrincipalCandidate {
    /// A principal established by ordinary local assertion — a configured
    /// profile, a session selection, or an explicit invocation flag.
    #[must_use]
    pub const fn asserted(principal: PrincipalRef) -> Self {
        Self {
            principal,
            assurance: Assurance::Asserted,
        }
    }

    /// A principal established by stronger authentication evidence.
    #[must_use]
    pub const fn authenticated(principal: PrincipalRef) -> Self {
        Self {
            principal,
            assurance: Assurance::Authenticated,
        }
    }

    #[must_use]
    pub const fn principal(&self) -> &PrincipalRef {
        &self.principal
    }

    #[must_use]
    pub const fn assurance(&self) -> Assurance {
        self.assurance
    }
}

/// The candidates available to principal selection, one per precedence level.
///
/// This is the whole input. Selection consults nothing ambient: no TTY or PTY
/// state, no parent-process name, no operating-system username, no interactive
/// versus scripted use, no process timing. Humans invoke scripts and agents use
/// terminals, so those facts describe transport, never agency.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrincipalCandidates {
    invocation_override: Option<PrincipalCandidate>,
    session_context: Option<PrincipalCandidate>,
    configured_default: Option<PrincipalCandidate>,
}

impl PrincipalCandidates {
    /// No principal context at any level.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            invocation_override: None,
            session_context: None,
            configured_default: None,
        }
    }

    #[must_use]
    pub fn with_invocation_override(mut self, candidate: Option<PrincipalCandidate>) -> Self {
        self.invocation_override = candidate;
        self
    }

    #[must_use]
    pub fn with_session_context(mut self, candidate: Option<PrincipalCandidate>) -> Self {
        self.session_context = candidate;
        self
    }

    #[must_use]
    pub fn with_configured_default(mut self, candidate: Option<PrincipalCandidate>) -> Self {
        self.configured_default = candidate;
        self
    }

    /// Resolves the principal for an operation.
    ///
    /// The precedence is frozen: explicit invocation principal, then
    /// session/invocation-context principal, then configured default principal,
    /// otherwise unknown. The function is pure and total over its candidates —
    /// every combination of present and absent levels resolves, and an absent
    /// principal resolves to the explicit unknown rather than a guess.
    #[must_use]
    pub fn select(&self) -> PrincipalUse {
        let levels = [
            (
                self.invocation_override.as_ref(),
                SelectionSource::InvocationOverride,
            ),
            (
                self.session_context.as_ref(),
                SelectionSource::SessionContext,
            ),
            (
                self.configured_default.as_ref(),
                SelectionSource::ConfiguredDefault,
            ),
        ];

        for (candidate, source) in levels {
            if let Some(candidate) = candidate {
                return PrincipalUse::new(
                    candidate.principal().clone(),
                    source,
                    candidate.assurance(),
                );
            }
        }

        PrincipalUse::new(
            PrincipalRef::unknown(),
            SelectionSource::Unknown,
            Assurance::Asserted,
        )
    }
}

/// The resolved principal evidence recorded with an operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrincipalUse {
    principal: PrincipalRef,
    selection_source: SelectionSource,
    assurance: Assurance,
}

impl PrincipalUse {
    #[must_use]
    pub const fn new(
        principal: PrincipalRef,
        selection_source: SelectionSource,
        assurance: Assurance,
    ) -> Self {
        Self {
            principal,
            selection_source,
            assurance,
        }
    }

    #[must_use]
    pub const fn principal(&self) -> &PrincipalRef {
        &self.principal
    }

    #[must_use]
    pub const fn selection_source(&self) -> SelectionSource {
        self.selection_source
    }

    #[must_use]
    pub const fn assurance(&self) -> Assurance {
        self.assurance
    }
}

/// The interface a direct request arrived through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interface {
    Cli,
    Api,
    Other,
}

/// The immediate cause of an operation, independent of who authorized it.
///
/// For a workflow-caused action the Waking is the immediate causal fact. The
/// chain is retained rather than flattened into a claim that whoever started
/// the graph personally performed every downstream effect.
///
/// A boundary Activation has no Waking to name: `docs/boundary-summon-semantics.md`
/// §§4–5 make Capture and Publish engine-side transitions that create none. Its
/// cause therefore names the Activation directly, together with the run identity
/// the engine actually mints for it — the [`ExecutionContinuationId`] — rather
/// than a `GraphInstanceId` nothing in the engine ever generates. The variant is
/// additive over the serde keyword tag, so `direct` and `workflow` bodies keep
/// the bytes they already recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cause", rename_all = "snake_case")]
pub enum InvocationCause {
    Direct {
        interface: Interface,
    },
    /// The Capture that establishes project state for a new execution root.
    /// This is an invocation cause, not a reference implying the Capture was
    /// caused by the later-admitted `GraphInstance` record.
    InstanceAdmission {
        interface: Interface,
    },
    Workflow {
        graph_instance: GraphInstanceId,
        activation: ActivationId,
        waking: WakingId,
    },
    /// An engine-side boundary Activation of one workflow run. No Waking
    /// exists, and the run identity is the continuation the engine minted.
    Boundary {
        continuation: ExecutionContinuationId,
        activation: ActivationId,
    },
}

/// Error returned when explanatory text cannot be recorded as a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperationMessageError {
    Empty,
    ControlCharacter,
}

impl fmt::Display for OperationMessageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("operation message must not be empty"),
            Self::ControlCharacter => f.write_str(
                "operation message must not contain control characters other than tab and newline",
            ),
        }
    }
}

impl std::error::Error for OperationMessageError {}

/// Immutable explanatory text attached to an authority-bearing observation.
///
/// A message explains why a principal requested an operation. It is annotation,
/// never an instruction: GIWRI never interprets the text to change effect mode,
/// target, selection, disposition, or policy, and a message on one operation
/// never cascades to its causal descendants. Once recorded with the observation
/// it annotates, it is immutable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct OperationMessage(String);

impl OperationMessage {
    /// Records explanatory text as an operation message.
    ///
    /// # Errors
    ///
    /// Returns [`OperationMessageError`] when `text` is empty or contains a
    /// control character other than tab or newline.
    pub fn new(text: impl Into<String>) -> Result<Self, OperationMessageError> {
        let text = text.into();
        if text.is_empty() {
            return Err(OperationMessageError::Empty);
        }
        if text
            .chars()
            .any(|character| character.is_control() && character != '\n' && character != '\t')
        {
            return Err(OperationMessageError::ControlCharacter);
        }
        Ok(Self(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OperationMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

deserialize_from_string!(OperationMessage, OperationMessage::new);

/// The provenance envelope carried by an independently created authority-bearing
/// observation.
///
/// The dimensions stay independent by construction: `principal` names whose
/// authority was exercised, `project` names the project the authority was
/// exercised *for*, `invocation` names the immediate cause, `executor` names the
/// pseudonymous environment that physically performed the operation,
/// `timestamp` is advisory chronology with no causal force, and `message` is
/// optional annotation that alters nothing.
///
/// `project` is required rather than optional because a member that may be
/// absent cannot carry the guarantee it exists to make — that any observation in
/// a store several projects reach can be told apart from the others. It is
/// attribution and never authorization: it is a claim by whoever holds the
/// project, and nothing in GIWRI consults it to decide anything. Content authorship and source
/// provenance stay outside this envelope, because the principal who records or
/// imports pre-existing content is not thereby its author.
///
/// The envelope serializes inline with each observation rather than through a
/// deduplicated provenance object: the timestamp is intrinsic to each
/// independently created observation, so sharing would add indirection without
/// useful semantic convergence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityContext {
    timestamp: ObservationTimestamp,
    principal: PrincipalUse,
    invocation: InvocationCause,
    project: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    executor: Option<ExecutorInstanceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<OperationMessage>,
}

impl AuthorityContext {
    #[must_use]
    pub const fn new(
        timestamp: ObservationTimestamp,
        principal: PrincipalUse,
        invocation: InvocationCause,
        project: ProjectId,
    ) -> Self {
        Self {
            timestamp,
            principal,
            invocation,
            project,
            executor: None,
            message: None,
        }
    }

    /// Records the execution environment that physically performed the
    /// operation, where one applies.
    #[must_use]
    pub fn with_executor(mut self, executor: Option<ExecutorInstanceId>) -> Self {
        self.executor = executor;
        self
    }

    /// Attaches optional explanatory annotation.
    #[must_use]
    pub fn with_message(mut self, message: Option<OperationMessage>) -> Self {
        self.message = message;
        self
    }

    #[must_use]
    pub const fn timestamp(&self) -> ObservationTimestamp {
        self.timestamp
    }

    #[must_use]
    pub const fn principal(&self) -> &PrincipalUse {
        &self.principal
    }

    #[must_use]
    pub const fn invocation(&self) -> &InvocationCause {
        &self.invocation
    }

    /// The project this authority was exercised for.
    ///
    /// This is attribution, not authorization: it is a claim by whoever holds
    /// the project, and no GIWRI decision may rest on it.
    #[must_use]
    pub const fn project(&self) -> ProjectId {
        self.project
    }

    #[must_use]
    pub const fn executor(&self) -> Option<ExecutorInstanceId> {
        self.executor
    }

    #[must_use]
    pub const fn message(&self) -> Option<&OperationMessage> {
        self.message.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ActivationId, ClockQuality, ExecutionContinuationId, ExecutorInstanceId, GraphInstanceId,
        WakingId,
    };

    fn human(label: &str) -> PrincipalRef {
        PrincipalRef::new(
            PrincipalKind::Human,
            Some(PrincipalId::new(label).unwrap()),
            Some(label.to_owned()),
        )
    }

    fn timestamp() -> ObservationTimestamp {
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized)
    }

    #[test]
    fn principal_kinds_have_stable_keywords_and_exclude_transport() {
        let cases = [
            (PrincipalKind::Human, "\"human\""),
            (PrincipalKind::Agent, "\"agent\""),
            (PrincipalKind::Service, "\"service\""),
            (PrincipalKind::Unknown, "\"unknown\""),
        ];
        for (kind, encoded) in cases {
            assert_eq!(serde_json::to_string(&kind).unwrap(), encoded);
            assert_eq!(
                serde_json::from_str::<PrincipalKind>(encoded).unwrap(),
                kind
            );
        }
        // A CLI, SDK, or scheduler is an invocation mechanism, never a principal
        // kind, so no `tool`/`automation` keyword is accepted.
        assert!(serde_json::from_str::<PrincipalKind>("\"tool\"").is_err());
        assert!(serde_json::from_str::<PrincipalKind>("\"automation\"").is_err());
    }

    #[test]
    fn principal_references_carry_optional_scoped_identity_and_label() {
        let agent = PrincipalRef::new(
            PrincipalKind::Agent,
            Some(PrincipalId::new("A3").unwrap()),
            Some("codex".to_owned()),
        );
        assert_eq!(agent.kind(), PrincipalKind::Agent);
        assert_eq!(agent.stable_id().unwrap().as_str(), "A3");
        assert_eq!(agent.label(), Some("codex"));

        let encoded = serde_json::to_string(&agent).unwrap();
        assert_eq!(
            encoded,
            r#"{"kind":"agent","stable_id":"A3","label":"codex"}"#
        );
        assert_eq!(
            serde_json::from_str::<PrincipalRef>(&encoded).unwrap(),
            agent
        );

        let unknown = PrincipalRef::unknown();
        assert_eq!(unknown.kind(), PrincipalKind::Unknown);
        assert!(unknown.stable_id().is_none());
        assert!(unknown.label().is_none());
        assert_eq!(
            serde_json::to_string(&unknown).unwrap(),
            r#"{"kind":"unknown"}"#
        );
        assert_eq!(
            serde_json::from_str::<PrincipalRef>(r#"{"kind":"unknown"}"#).unwrap(),
            unknown
        );
        assert!(PrincipalId::new(" bad").is_err());
        assert_eq!(PrincipalId::new("A3").unwrap().to_string(), "A3");
    }

    #[test]
    fn selection_sources_and_assurance_have_stable_keywords() {
        let sources = [
            (
                SelectionSource::InvocationOverride,
                "\"invocation_override\"",
            ),
            (SelectionSource::SessionContext, "\"session_context\""),
            (SelectionSource::ConfiguredDefault, "\"configured_default\""),
            (SelectionSource::Unknown, "\"unknown\""),
        ];
        for (source, encoded) in sources {
            assert_eq!(serde_json::to_string(&source).unwrap(), encoded);
            assert_eq!(
                serde_json::from_str::<SelectionSource>(encoded).unwrap(),
                source
            );
        }

        for (assurance, encoded) in [
            (Assurance::Asserted, "\"asserted\""),
            (Assurance::Authenticated, "\"authenticated\""),
        ] {
            assert_eq!(serde_json::to_string(&assurance).unwrap(), encoded);
            assert_eq!(
                serde_json::from_str::<Assurance>(encoded).unwrap(),
                assurance
            );
        }
        assert_eq!(Assurance::default(), Assurance::Asserted);
    }

    #[test]
    fn principal_selection_precedence_is_total_over_its_candidates() {
        let invocation = human("override");
        let session = human("session");
        let configured = human("configured");

        // Exhaustive over presence/absence of all three candidate levels: the
        // function is total and consults nothing outside its argument.
        for override_present in [false, true] {
            for session_present in [false, true] {
                for configured_present in [false, true] {
                    let candidates = PrincipalCandidates::none()
                        .with_invocation_override(
                            override_present
                                .then(|| PrincipalCandidate::asserted(invocation.clone())),
                        )
                        .with_session_context(
                            session_present.then(|| PrincipalCandidate::asserted(session.clone())),
                        )
                        .with_configured_default(
                            configured_present
                                .then(|| PrincipalCandidate::asserted(configured.clone())),
                        );

                    let selected = candidates.select();
                    let (expected_principal, expected_source) = if override_present {
                        (invocation.clone(), SelectionSource::InvocationOverride)
                    } else if session_present {
                        (session.clone(), SelectionSource::SessionContext)
                    } else if configured_present {
                        (configured.clone(), SelectionSource::ConfiguredDefault)
                    } else {
                        (PrincipalRef::unknown(), SelectionSource::Unknown)
                    };

                    assert_eq!(selected.principal(), &expected_principal);
                    assert_eq!(selected.selection_source(), expected_source);
                    // Selecting the same candidates again yields the same
                    // answer: selection is pure.
                    assert_eq!(candidates.select(), selected);
                }
            }
        }
    }

    #[test]
    fn configured_and_selected_profiles_are_asserted_unless_authenticated() {
        let configured = PrincipalCandidates::none()
            .with_configured_default(Some(PrincipalCandidate::asserted(human("alex"))))
            .select();
        assert_eq!(configured.assurance(), Assurance::Asserted);

        let authenticated = PrincipalCandidates::none()
            .with_invocation_override(Some(PrincipalCandidate::authenticated(human("alex"))))
            .select();
        assert_eq!(authenticated.assurance(), Assurance::Authenticated);
        assert_eq!(
            authenticated.selection_source(),
            SelectionSource::InvocationOverride
        );

        // An absent principal is the weakest possible evidence.
        let nothing = PrincipalCandidates::none().select();
        assert_eq!(nothing.assurance(), Assurance::Asserted);
        assert_eq!(nothing.principal().kind(), PrincipalKind::Unknown);

        let candidate = PrincipalCandidate::asserted(human("alex"));
        assert_eq!(candidate.assurance(), Assurance::Asserted);
        assert_eq!(candidate.principal().kind(), PrincipalKind::Human);

        let use_record = PrincipalUse::new(
            human("alex"),
            SelectionSource::SessionContext,
            Assurance::Asserted,
        );
        let encoded = serde_json::to_string(&use_record).unwrap();
        assert!(encoded.contains(r#""selection_source":"session_context""#));
        assert_eq!(
            serde_json::from_str::<PrincipalUse>(&encoded).unwrap(),
            use_record
        );
    }

    #[test]
    fn invocation_causes_keep_direct_and_workflow_context_distinct() {
        for (interface, keyword) in [
            (Interface::Cli, "cli"),
            (Interface::Api, "api"),
            (Interface::Other, "other"),
        ] {
            let direct = InvocationCause::Direct { interface };
            let encoded = serde_json::to_string(&direct).unwrap();
            assert_eq!(
                encoded,
                format!(r#"{{"cause":"direct","interface":"{keyword}"}}"#)
            );
            assert_eq!(
                serde_json::from_str::<InvocationCause>(&encoded).unwrap(),
                direct
            );
        }

        let workflow = InvocationCause::Workflow {
            graph_instance: GraphInstanceId::generate(),
            activation: ActivationId::generate(),
            waking: WakingId::generate(),
        };
        let encoded = serde_json::to_string(&workflow).unwrap();
        assert!(encoded.contains(r#""cause":"workflow""#));
        assert_eq!(
            serde_json::from_str::<InvocationCause>(&encoded).unwrap(),
            workflow
        );
        assert!(serde_json::from_str::<InvocationCause>(r#"{"cause":"cron"}"#).is_err());
    }

    /// The boundary cause names the identities the engine actually mints for a
    /// boundary Activation — the run's continuation and the Activation itself.
    /// No Waking exists, so none is named, and no `GraphInstanceId` is invented.
    #[test]
    fn a_boundary_cause_names_the_continuation_and_activation_and_no_waking() {
        let continuation = ExecutionContinuationId::generate();
        let activation = ActivationId::generate();
        let boundary = InvocationCause::Boundary {
            continuation,
            activation,
        };
        let encoded = serde_json::to_string(&boundary).unwrap();
        assert_eq!(
            encoded,
            format!(
                r#"{{"cause":"boundary","continuation":"{continuation}","activation":"{activation}"}}"#
            )
        );
        assert_eq!(
            serde_json::from_str::<InvocationCause>(&encoded).unwrap(),
            boundary
        );
        assert!(!encoded.contains("waking"));
        assert!(!encoded.contains("graph_instance"));
    }

    /// The two causes that predate boundary execution keep the byte-streams
    /// they already recorded: the variant is additive over a keyword tag.
    #[test]
    fn widening_the_cause_vocabulary_moves_no_existing_bytes() {
        assert_eq!(
            serde_json::to_string(&InvocationCause::Direct {
                interface: Interface::Cli
            })
            .unwrap(),
            r#"{"cause":"direct","interface":"cli"}"#
        );
        let graph_instance = GraphInstanceId::generate();
        let activation = ActivationId::generate();
        let waking = WakingId::generate();
        assert_eq!(
            serde_json::to_string(&InvocationCause::Workflow {
                graph_instance,
                activation,
                waking,
            })
            .unwrap(),
            format!(
                r#"{{"cause":"workflow","graph_instance":"{graph_instance}","activation":"{activation}","waking":"{waking}"}}"#
            )
        );
    }

    #[test]
    fn operation_messages_are_immutable_explanatory_text() {
        let message = OperationMessage::new("publish benchmark winner").unwrap();
        assert_eq!(message.as_str(), "publish benchmark winner");
        assert_eq!(message.to_string(), "publish benchmark winner");
        assert_eq!(
            serde_json::to_string(&message).unwrap(),
            "\"publish benchmark winner\""
        );
        assert_eq!(
            serde_json::from_str::<OperationMessage>("\"publish benchmark winner\"").unwrap(),
            message
        );
        assert!(OperationMessage::new("first line\nsecond line").is_ok());

        assert_eq!(OperationMessage::new(""), Err(OperationMessageError::Empty));
        assert_eq!(
            OperationMessage::new("bad\u{0000}text"),
            Err(OperationMessageError::ControlCharacter)
        );
        assert_eq!(
            OperationMessageError::Empty.to_string(),
            "operation message must not be empty"
        );
        assert_eq!(
            OperationMessageError::ControlCharacter.to_string(),
            "operation message must not contain control characters other than tab and newline"
        );
        let rejected = serde_json::from_str::<OperationMessage>("\"\"").unwrap_err();
        assert!(rejected.to_string().contains("must not be empty"));
        assert!(serde_json::from_str::<OperationMessage>("42").is_err());
    }

    #[test]
    fn authority_context_keeps_every_provenance_dimension_independent() {
        let principal = PrincipalUse::new(
            human("alex"),
            SelectionSource::ConfiguredDefault,
            Assurance::Asserted,
        );
        let invocation = InvocationCause::Direct {
            interface: Interface::Cli,
        };
        let project = ProjectId::generate();
        let minimal =
            AuthorityContext::new(timestamp(), principal.clone(), invocation.clone(), project);

        assert_eq!(minimal.timestamp(), timestamp());
        assert_eq!(minimal.principal(), &principal);
        assert_eq!(minimal.invocation(), &invocation);
        assert_eq!(minimal.project(), project);
        assert!(minimal.executor().is_none());
        assert!(minimal.message().is_none());

        let executor = ExecutorInstanceId::generate();
        let message = OperationMessage::new("before dependency upgrade").unwrap();
        let full = minimal
            .clone()
            .with_executor(Some(executor))
            .with_message(Some(message.clone()));
        assert_eq!(full.executor(), Some(executor));
        assert_eq!(full.message(), Some(&message));

        let encoded = serde_json::to_string(&full).unwrap();
        assert_eq!(
            serde_json::from_str::<AuthorityContext>(&encoded).unwrap(),
            full
        );

        // Optional dimensions are absent rather than null when unknown.
        let minimal_encoded = serde_json::to_string(&minimal).unwrap();
        assert!(!minimal_encoded.contains("executor"));
        assert!(!minimal_encoded.contains("message"));
        assert_eq!(
            serde_json::from_str::<AuthorityContext>(&minimal_encoded).unwrap(),
            minimal
        );

        // The same executor may act for a different principal: executor identity
        // never implies principal identity.
        let other = AuthorityContext::new(
            timestamp(),
            PrincipalUse::new(
                PrincipalRef::new(PrincipalKind::Agent, None, None),
                SelectionSource::InvocationOverride,
                Assurance::Asserted,
            ),
            invocation,
            project,
        )
        .with_executor(Some(executor));
        assert_eq!(other.executor(), full.executor());
        assert_ne!(other.principal(), full.principal());

        // And the same principal may act for a different project: attribution
        // and whose authority was exercised are independent dimensions too.
        let elsewhere = AuthorityContext::new(
            timestamp(),
            principal,
            minimal.invocation().clone(),
            ProjectId::generate(),
        );
        assert_eq!(elsewhere.principal(), minimal.principal());
        assert_ne!(elsewhere.project(), minimal.project());
    }
}
