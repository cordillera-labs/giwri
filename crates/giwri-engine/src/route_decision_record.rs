//! The immutable routing choice for one settled Activation.
//!
//! A decision keeps the facts used to evaluate the route as typed selectors
//! into their authoritative records. The selected edge sets and matching rule
//! identities are copied into the decision so recovery never needs to rerun a
//! predicate to learn what was admitted.

use crate::exec_records::ActivationFate;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, current_timestamp, decode_timestamp, member,
    parsed, record_identity, timestamp_value,
};
use crate::{ActivationRecord, LoopVisitRecord};
use giwri_domain::{
    ActivationId, CanonicalJson, ContentDigest, DetailCode, DigestDomain, Disposition,
    EvidenceShape, ObservationTimestamp, RecordId, RecordKind, SecretUnavailable, SetupStage,
    SetupStep, UnavailableReason,
};
use giwri_grammar::{Name, PreLaunchMatch, RouteAttempt, ValuePath};
use giwri_ritual::RouteRuleIdentity;
use std::cmp::Ordering;
use std::collections::BTreeSet;

/// Which scalar member of a registered terminal detail a route evaluated.
///
/// The matching value remains in the route rule identity. This enum records
/// only which immutable evidence member the evaluator read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RouteDetailEvidenceMember {
    ExitCode,
    Signal,
    Slot,
}

impl RouteDetailEvidenceMember {
    const fn keyword(self) -> &'static str {
        match self {
            Self::ExitCode => "exit_code",
            Self::Signal => "signal",
            Self::Slot => "slot",
        }
    }

    fn from_keyword(value: &str) -> Option<Self> {
        match value {
            "exit_code" => Some(Self::ExitCode),
            "signal" => Some(Self::Signal),
            "slot" => Some(Self::Slot),
            _ => None,
        }
    }
}

/// A named semantic value selector recorded as part of route evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteValueSelector {
    /// One effective named invocation argument.
    Invocation {
        invocation_values: RecordId,
        argument: Name,
        fields: Vec<Name>,
    },
    /// A value visible in one exact cycle visit.
    Visit {
        visit: RecordId,
        value: VisitValueSelector,
        fields: Vec<Name>,
    },
    /// One slot in an immutable successful Activation resolution.
    Resolution {
        resolution: RecordId,
        slot: Name,
        fields: Vec<Name>,
    },
}

/// The engine-owned or carried value selected from a `LoopVisit`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisitValueSelector {
    /// One authored carry value.
    Carry(Name),
    /// The one-based visit ordinal.
    Number,
    /// The visit's fixed maximum.
    MaxVisits,
}

/// One typed source fact that was read while evaluating a route.
///
/// The variants are intentionally narrower than an arbitrary record ID and
/// JSON pointer. Each selector admits only the immutable record family that
/// can supply that kind of fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvaluatedRouteFact {
    /// The settled disposition in the source Activation's terminal fate.
    Disposition { fate: RecordId },
    /// A registered terminal detail, optionally narrowed to one typed member.
    TerminalDetail {
        source: RecordId,
        member: Option<RouteDetailEvidenceMember>,
    },
    /// The outcome of the governing physical attempt.
    Attempt { waking_result: RecordId },
    /// One invocation, visit, or resolved output value and required field path.
    Value(RouteValueSelector),
}

impl PartialOrd for EvaluatedRouteFact {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for EvaluatedRouteFact {
    fn cmp(&self, other: &Self) -> Ordering {
        fact_value(self)
            .to_canonical_bytes()
            .cmp(&fact_value(other).to_canonical_bytes())
    }
}

/// Canonical full-rule bytes used as the stable identity of a matching rule.
///
/// This is the canonical JSON record emitted by
/// [`giwri_ritual::normalized_route_rule_identity`], retained as bytes rather
/// than replaced by a new digest domain.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CanonicalRouteRuleIdentity(Vec<u8>);

impl CanonicalRouteRuleIdentity {
    /// Copies a normalized identity after checking that it is a complete
    /// canonical route-rule record.
    ///
    /// # Errors
    ///
    /// Returns an error when the identity bytes are not a canonical,
    /// normalized full route-rule record.
    pub fn from_rule_identity(identity: &RouteRuleIdentity) -> Result<Self, RecordDecodeError> {
        Self::from_canonical_bytes(identity.as_bytes())
    }

    /// Reads canonical full-rule bytes from an already parsed value.
    ///
    /// # Errors
    ///
    /// Returns an error when the value is not a normalized full route-rule
    /// record.
    pub fn from_value(value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        Self::from_canonical_bytes(&value.to_canonical_bytes())
    }

    /// The exact canonical bytes identifying this route rule.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = CanonicalJson::parse(bytes)?;
        if value.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "matching.rule",
                "canonical bytes for one normalized full route rule",
            ));
        }
        validate_rule_identity(&value)?;
        Ok(Self(bytes.to_vec()))
    }

    fn to_value(&self) -> Result<CanonicalJson, RecordDecodeError> {
        CanonicalJson::parse(&self.0).map_err(Into::into)
    }

    fn is_otherwise(&self) -> bool {
        // Construction validates and privately retains a complete normalized
        // route rule, so these members cannot be absent without memory
        // corruption. Keep this internal projection infallible rather than
        // carrying unreachable decode branches into every decision.
        let value = CanonicalJson::parse(&self.0)
            .expect("a canonical route-rule identity retains valid JSON");
        let when = object_member(&value, "when")
            .expect("a canonical route-rule identity retains its predicate");
        let kind = object_member(when, "kind").and_then(CanonicalJson::text);
        kind == Some("otherwise")
    }
}

/// How route rules matched at the source Activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteDecisionMatch {
    /// One or more ordinary rules matched.
    Rules(Vec<CanonicalRouteRuleIdentity>),
    /// No ordinary rule matched and the explicit fallback did.
    Fallback(CanonicalRouteRuleIdentity),
    /// No ordinary rule or fallback selected an edge.
    NoMatch,
    /// A legacy disposition policy was normalized to one durable scheduler
    /// decision. `targets` are the policy's exact output for `disposition`,
    /// rather than a synthetic authored rule identity.
    PolicyDisposition {
        disposition: Disposition,
        targets: Vec<Name>,
    },
}

/// The causal key used to detect a second claim for the same route site.
///
/// Observation timestamps and record UUIDs are intentionally absent: they do
/// not define which settled Activation a route decision belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RouteDecisionKey {
    continuation: RecordId,
    source_activation: ActivationId,
    route_site: Name,
    visit: Option<RecordId>,
}

impl RouteDecisionKey {
    /// The owning execution continuation.
    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    /// The settled source Activation.
    #[must_use]
    pub const fn source_activation(&self) -> ActivationId {
        self.source_activation
    }

    /// The source Summon whose route was evaluated.
    #[must_use]
    pub const fn route_site(&self) -> &Name {
        &self.route_site
    }

    /// The cycle visit that scoped this path, when it is in a bounded cycle.
    #[must_use]
    pub const fn visit(&self) -> Option<RecordId> {
        self.visit
    }
}

/// The durable, independently timestamped outcome of one route evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDecisionRecord {
    id: RecordId,
    continuation: RecordId,
    source_activation: ActivationId,
    route_site: Name,
    terminal_fate: RecordId,
    visit: Option<RecordId>,
    cohort: Option<RecordId>,
    waking_result: Option<RecordId>,
    evaluated_facts: Vec<EvaluatedRouteFact>,
    matching: RouteDecisionMatch,
    requested_targets: Vec<Name>,
    admitted_targets: Vec<Name>,
    observed_at: ObservationTimestamp,
}

impl RouteDecisionRecord {
    /// The digest domain for canonical `RouteDecision` bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::RouteDecision;
    /// This family's closed canonical body schema.
    pub const SCHEMA: i32 = 2;

    /// Creates a route decision from one settled Activation and its fate.
    ///
    /// # Errors
    ///
    /// Refuses mismatched Activation/fate identities, wrong record families,
    /// unsorted or duplicate evaluated facts and targets, a selected edge not
    /// present in the requested set, or route match identities inconsistent
    /// with the match kind.
    #[allow(clippy::too_many_arguments)]
    // clone-accepted: The compatibility constructor preserves the default continuation and timestamp contract; explicit parameters mirror other constructor variants without weakening validation.
    pub fn new(
        id: RecordId,
        source: &ActivationRecord,
        fate: &ActivationFate,
        visit: Option<&LoopVisitRecord>,
        cohort: Option<RecordId>,
        waking_result: Option<RecordId>,
        evaluated_facts: Vec<EvaluatedRouteFact>,
        matching: RouteDecisionMatch,
        requested_targets: Vec<Name>,
        admitted_targets: Vec<Name>,
    ) -> Result<Self, RecordDecodeError> {
        Self::new_at(
            id,
            source,
            fate,
            visit,
            cohort,
            waking_result,
            evaluated_facts,
            matching,
            requested_targets,
            admitted_targets,
            current_timestamp(),
        )
    }

    /// Creates a route decision with an explicit chronology value.
    ///
    /// A visit is accepted as a decoded `LoopVisitRecord`, so this boundary
    /// checks that the route belongs to the same continuation. Static
    /// back-edge budget verification uses this visit together with the pinned
    /// definition during history verification.
    ///
    /// # Errors
    ///
    /// Returns an error when the source Activation, fate, visit, matching
    /// rules, evaluated facts, or admitted targets are inconsistent.
    #[allow(clippy::too_many_arguments)]
    // clone-accepted: The timestamp-explicit constructor mirrors the compatibility signature to keep recorded observation time an explicit public choice.
    pub fn new_at(
        id: RecordId,
        source: &ActivationRecord,
        fate: &ActivationFate,
        visit: Option<&LoopVisitRecord>,
        cohort: Option<RecordId>,
        waking_result: Option<RecordId>,
        evaluated_facts: Vec<EvaluatedRouteFact>,
        matching: RouteDecisionMatch,
        requested_targets: Vec<Name>,
        admitted_targets: Vec<Name>,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        Self::new_in_continuation_at(
            id,
            source.continuation(),
            source,
            fate,
            visit,
            cohort,
            waking_result,
            evaluated_facts,
            matching,
            requested_targets,
            admitted_targets,
            observed_at,
        )
    }

    /// Creates a decision in the current continuation from an Activation
    /// admitted on this continuation or one of its ancestors.
    ///
    /// The selected branch verifier proves the ancestry relationship from the
    /// immutable continuation records; this constructor verifies the exact
    /// source Activation, fate, and visit reference without inferring ancestry
    /// from record identity or timestamps.
    ///
    /// # Errors
    ///
    /// Refuses invalid record families, a fate or visit unrelated to the
    /// source Activation, malformed route facts, and inconsistent target sets.
    #[allow(clippy::too_many_arguments)]
    // clone-accepted: This constructor exposes the continuation identity while retaining default timestamp behavior for existing call sites.
    pub fn new_in_continuation(
        id: RecordId,
        continuation: RecordId,
        source: &ActivationRecord,
        fate: &ActivationFate,
        visit: Option<&LoopVisitRecord>,
        cohort: Option<RecordId>,
        waking_result: Option<RecordId>,
        evaluated_facts: Vec<EvaluatedRouteFact>,
        matching: RouteDecisionMatch,
        requested_targets: Vec<Name>,
        admitted_targets: Vec<Name>,
    ) -> Result<Self, RecordDecodeError> {
        Self::new_in_continuation_at(
            id,
            continuation,
            source,
            fate,
            visit,
            cohort,
            waking_result,
            evaluated_facts,
            matching,
            requested_targets,
            admitted_targets,
            current_timestamp(),
        )
    }

    /// Creates a decision in an explicit continuation with caller-captured
    /// chronology.
    ///
    /// # Errors
    ///
    /// Refuses invalid record families, a fate or visit unrelated to the
    /// source Activation, malformed route facts, and inconsistent target sets.
    #[allow(clippy::too_many_arguments)]
    // clone-accepted: The full continuation-and-timestamp constructor is the canonical validated admission path; its explicit parameters mirror the other public adapters.
    pub fn new_in_continuation_at(
        id: RecordId,
        continuation: RecordId,
        source: &ActivationRecord,
        fate: &ActivationFate,
        visit: Option<&LoopVisitRecord>,
        cohort: Option<RecordId>,
        waking_result: Option<RecordId>,
        evaluated_facts: Vec<EvaluatedRouteFact>,
        matching: RouteDecisionMatch,
        requested_targets: Vec<Name>,
        admitted_targets: Vec<Name>,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        let record = Self {
            id,
            continuation,
            source_activation: source.activation_id(),
            route_site: source.summon().clone(),
            terminal_fate: fate.id(),
            visit: visit.map(LoopVisitRecord::id),
            cohort,
            waking_result,
            evaluated_facts,
            matching,
            requested_targets,
            admitted_targets,
            observed_at,
        };
        record.validate(Some((source, fate, visit)))?;
        Ok(record)
    }

    /// This decision's durable identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The execution continuation that owns this decision.
    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    /// The Activation whose terminal fate was routed.
    #[must_use]
    pub const fn source_activation(&self) -> ActivationId {
        self.source_activation
    }

    /// The Summon whose route was evaluated.
    #[must_use]
    pub const fn route_site(&self) -> &Name {
        &self.route_site
    }

    /// The authoritative terminal fate record used for this source.
    #[must_use]
    pub const fn terminal_fate(&self) -> RecordId {
        self.terminal_fate
    }

    /// The bounded-cycle visit that scoped this source, when any.
    #[must_use]
    pub const fn visit(&self) -> Option<RecordId> {
        self.visit
    }

    /// The upstream route decision that created this fork cohort, when any.
    #[must_use]
    pub const fn cohort(&self) -> Option<RecordId> {
        self.cohort
    }

    /// The governing physical result, if route evaluation used one.
    #[must_use]
    pub const fn waking_result(&self) -> Option<RecordId> {
        self.waking_result
    }

    /// Exact, sorted immutable fact selectors consulted during evaluation.
    #[must_use]
    pub fn evaluated_facts(&self) -> &[EvaluatedRouteFact] {
        &self.evaluated_facts
    }

    /// The ordinary matching rules, fallback, or no-match outcome.
    #[must_use]
    pub const fn matching(&self) -> &RouteDecisionMatch {
        &self.matching
    }

    /// The full sorted set of route targets requested by matching rules.
    #[must_use]
    pub fn requested_targets(&self) -> &[Name] {
        &self.requested_targets
    }

    /// The sorted requested targets admitted after the visit-budget check.
    #[must_use]
    pub fn admitted_targets(&self) -> &[Name] {
        &self.admitted_targets
    }

    /// When this independent decision observation was made.
    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
        self.observed_at
    }

    /// The route decision's idempotence key, independent of its UUID and time.
    #[must_use]
    pub fn causal_key(&self) -> RouteDecisionKey {
        RouteDecisionKey {
            continuation: self.continuation,
            source_activation: self.source_activation,
            route_site: self.route_site.clone(),
            visit: self.visit,
        }
    }

    /// CAS values directly owned by this body.
    ///
    /// A route decision stores typed record selectors rather than copying the
    /// selected scalar values. The referenced source records own their own CAS
    /// roots, so this iterator is empty by construction.
    pub fn content_references(&self) -> impl Iterator<Item = ContentDigest> + '_ {
        std::iter::empty::<ContentDigest>()
    }

    /// The one closed canonical V2 body for this route decision.
    #[must_use]
    // clone-accepted: RouteDecision and TerminalOccurrence encode common path/visit/cohort metadata into distinct versioned record schemas, so each retains its own field list.
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member("admitted_targets", names_value(&self.admitted_targets)),
            member(
                "continuation",
                CanonicalJson::string(self.continuation.to_string()),
            ),
            member(
                "evaluated_facts",
                CanonicalJson::array(self.evaluated_facts.iter().map(fact_value)),
            ),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("matching", matching_value(&self.matching)),
            member("observed_at", timestamp_value(self.observed_at)),
            member("requested_targets", names_value(&self.requested_targets)),
            member(
                "route_site",
                CanonicalJson::string(self.route_site.as_str()),
            ),
            member(
                "source_activation",
                CanonicalJson::string(self.source_activation.to_string()),
            ),
            member(
                "terminal_fate",
                CanonicalJson::string(self.terminal_fate.to_string()),
            ),
        ];
        if let Some(visit) = self.visit {
            members.push(member("visit", CanonicalJson::string(visit.to_string())));
        }
        if let Some(cohort) = self.cohort {
            members.push(member("cohort", CanonicalJson::string(cohort.to_string())));
        }
        if let Some(waking_result) = self.waking_result {
            members.push(member(
                "waking_result",
                CanonicalJson::string(waking_result.to_string()),
            ));
        }
        body_with_schema(Self::SCHEMA, members)
    }

    /// Decodes one complete, canonical, closed `RouteDecision` V2 body.
    ///
    /// # Errors
    ///
    /// Refuses noncanonical bytes, unknown members or schemas, wrong typed
    /// references, unsorted sets, invalid fact selectors, and non-subset
    /// admitted edges.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&value, Self::SCHEMA, |reader| {
            let id = record_identity(reader, RecordKind::RouteDecision)?;
            let continuation =
                typed_reference(reader, "continuation", RecordKind::ExecutionContinuation)?;
            let source_activation = reader.named("source_activation", |text| {
                text.parse::<ActivationId>().ok()
            })?;
            let route_site = reader.named("route_site", |text| text.parse::<Name>().ok())?;
            let terminal_fate = reader.named("terminal_fate", |text| {
                text.parse::<RecordId>().ok().filter(|id| {
                    matches!(
                        id.kind(),
                        RecordKind::ActivationResolution
                            | RecordKind::TerminalDisposition
                            | RecordKind::Capture
                    )
                })
            })?;
            let visit = optional_typed_reference(reader, "visit", RecordKind::LoopVisit)?;
            let cohort = optional_typed_reference(reader, "cohort", RecordKind::RouteDecision)?;
            let waking_result =
                optional_typed_reference(reader, "waking_result", RecordKind::WakingResult)?;
            let evaluated_facts = reader
                .array("evaluated_facts")?
                .iter()
                .map(|item| BodyReader::item("evaluated_facts", item, decode_fact))
                .collect::<Result<Vec<_>, _>>()?;
            let matching = reader.object("matching", decode_matching)?;
            let requested_targets = decode_names(reader, "requested_targets")?;
            let admitted_targets = decode_names(reader, "admitted_targets")?;
            let observed_at = reader.object("observed_at", decode_timestamp)?;
            Ok(Self {
                id,
                continuation,
                source_activation,
                route_site,
                terminal_fate,
                visit,
                cohort,
                waking_result,
                evaluated_facts,
                matching,
                requested_targets,
                admitted_targets,
                observed_at,
            })
        })?;
        record.validate(None)?;
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "route_decision",
                "canonical V2 bytes",
            ));
        }
        Ok(record)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one closed RouteDecision V2 validator checks interdependent cross-field invariants"
    )]
    fn validate(
        &self,
        source_and_fate: Option<(&ActivationRecord, &ActivationFate, Option<&LoopVisitRecord>)>,
    ) -> Result<(), RecordDecodeError> {
        validate_record_kind(self.id, RecordKind::RouteDecision, "id")?;
        validate_record_kind(
            self.continuation,
            RecordKind::ExecutionContinuation,
            "continuation",
        )?;
        if !matches!(
            self.terminal_fate.kind(),
            RecordKind::ActivationResolution
                | RecordKind::TerminalDisposition
                | RecordKind::Capture
        ) {
            return Err(BodyReader::wrong_shape(
                "terminal_fate",
                "an ActivationResolution, TerminalDisposition, or CaptureRecord",
            ));
        }
        if let Some(visit) = self.visit {
            validate_record_kind(visit, RecordKind::LoopVisit, "visit")?;
        }
        if let Some(cohort) = self.cohort {
            validate_record_kind(cohort, RecordKind::RouteDecision, "cohort")?;
            if cohort == self.id {
                return Err(BodyReader::wrong_shape(
                    "cohort",
                    "a prior RouteDecision that created the incoming fork cohort",
                ));
            }
        }
        if let Some(waking_result) = self.waking_result {
            validate_record_kind(waking_result, RecordKind::WakingResult, "waking_result")?;
        }
        if self
            .evaluated_facts
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
        {
            return Err(BodyReader::wrong_shape(
                "evaluated_facts",
                "strictly sorted unique typed fact selectors",
            ));
        }
        validate_matching(&self.matching)?;
        validate_names(&self.requested_targets, "requested_targets")?;
        validate_names(&self.admitted_targets, "admitted_targets")?;
        let matched_targets = matching_targets(&self.matching);
        if self.requested_targets != matched_targets {
            return Err(BodyReader::wrong_shape(
                "requested_targets",
                "the exact union of targets on the recorded matching rules",
            ));
        }
        if self
            .admitted_targets
            .iter()
            .any(|target| self.requested_targets.binary_search(target).is_err())
        {
            return Err(BodyReader::wrong_shape(
                "admitted_targets",
                "a subset of requested_targets",
            ));
        }

        let mut uses_waking_result = false;
        for fact in &self.evaluated_facts {
            match fact {
                EvaluatedRouteFact::Disposition { fate } => {
                    validate_record_kind(*fate, fate.kind(), "evaluated_facts.disposition.fate")?;
                    if *fate != self.terminal_fate {
                        return Err(BodyReader::wrong_shape(
                            "evaluated_facts.disposition.fate",
                            "this decision's terminal_fate reference",
                        ));
                    }
                }
                EvaluatedRouteFact::TerminalDetail { source, .. } => match source.kind() {
                    RecordKind::WakingResult => {
                        uses_waking_result = true;
                        validate_governing_waking(*source, self.waking_result)?;
                    }
                    RecordKind::InputConflict => {}
                    RecordKind::TerminalDisposition if *source == self.terminal_fate => {}
                    _ => {
                        return Err(BodyReader::wrong_shape(
                            "evaluated_facts.detail.source",
                            "a governing WakingResult, InputConflict, or skipped TerminalDisposition record",
                        ));
                    }
                },
                EvaluatedRouteFact::Attempt { waking_result } => {
                    uses_waking_result = true;
                    validate_governing_waking(*waking_result, self.waking_result)?;
                }
                EvaluatedRouteFact::Value(value) => match value {
                    RouteValueSelector::Invocation {
                        invocation_values, ..
                    } => validate_record_kind(
                        *invocation_values,
                        RecordKind::InvocationValues,
                        "evaluated_facts.value.invocation_values",
                    )?,
                    RouteValueSelector::Visit { visit, .. } => {
                        validate_record_kind(
                            *visit,
                            RecordKind::LoopVisit,
                            "evaluated_facts.value.visit",
                        )?;
                        if Some(*visit) != self.visit {
                            return Err(BodyReader::wrong_shape(
                                "evaluated_facts.value.visit",
                                "this decision's visit scope",
                            ));
                        }
                    }
                    RouteValueSelector::Resolution { resolution, .. } => validate_record_kind(
                        *resolution,
                        RecordKind::ActivationResolution,
                        "evaluated_facts.value.resolution",
                    )?,
                },
            }
        }
        if uses_waking_result != self.waking_result.is_some() {
            return Err(BodyReader::wrong_shape(
                "waking_result",
                "present exactly when evaluated facts inspect the governing physical result",
            ));
        }

        if let Some((source, fate, visit)) = source_and_fate {
            if source.id().kind() != RecordKind::Activation
                || source.activation_id() != self.source_activation
                || source.summon() != &self.route_site
                || fate.activation() != self.source_activation
                || fate.id() != self.terminal_fate
            {
                return Err(BodyReader::wrong_shape(
                    "source_activation/terminal_fate",
                    "the exact settled fate of this Activation in its continuation",
                ));
            }
            if let crate::exec_records::ActivationFate::Capture { record, .. } = fate {
                let belongs_to_source = matches!(
                    record.authority().invocation(),
                    giwri_domain::InvocationCause::Boundary { continuation, activation }
                        if giwri_domain::ExecutionContinuationId::from_uuid(
                            source.continuation().as_uuid(),
                        ) == Ok(*continuation)
                            && *activation == self.source_activation
                );
                if !belongs_to_source {
                    return Err(BodyReader::wrong_shape(
                        "terminal_fate",
                        "the CaptureRecord caused by this boundary Activation",
                    ));
                }
            }
            if visit.map(LoopVisitRecord::id) != self.visit || source.loop_visit() != self.visit {
                return Err(BodyReader::wrong_shape(
                    "visit",
                    "the exact visit scope in this Activation's continuation",
                ));
            }
            if let RouteDecisionMatch::PolicyDisposition { disposition, .. } = &self.matching
                && *disposition != fate.disposition()
            {
                return Err(BodyReader::wrong_shape(
                    "matching.disposition",
                    "the exact disposition of this Activation's terminal fate",
                ));
            }
        }
        Ok(())
    }
}

fn validate_governing_waking(
    referenced: RecordId,
    governing: Option<RecordId>,
) -> Result<(), RecordDecodeError> {
    validate_record_kind(
        referenced,
        RecordKind::WakingResult,
        "evaluated_facts.waking_result",
    )?;
    if Some(referenced) != governing {
        return Err(BodyReader::wrong_shape(
            "evaluated_facts.waking_result",
            "the governing WakingResult named by this decision",
        ));
    }
    Ok(())
}

fn validate_matching(matching: &RouteDecisionMatch) -> Result<(), RecordDecodeError> {
    match matching {
        RouteDecisionMatch::Rules(rules) => {
            if rules.is_empty() || rules.windows(2).any(|pair| pair[0] >= pair[1]) {
                return Err(BodyReader::wrong_shape(
                    "matching.rules",
                    "a non-empty strictly sorted set of ordinary route rule identities",
                ));
            }
            for rule in rules {
                if rule.is_otherwise() {
                    return Err(BodyReader::wrong_shape(
                        "matching.rules",
                        "ordinary matched rules without an otherwise fallback",
                    ));
                }
            }
        }
        RouteDecisionMatch::Fallback(rule) => {
            if !rule.is_otherwise() {
                return Err(BodyReader::wrong_shape(
                    "matching.rule",
                    "the normalized otherwise fallback rule",
                ));
            }
        }
        RouteDecisionMatch::NoMatch => {}
        RouteDecisionMatch::PolicyDisposition { targets, .. } => {
            validate_names(targets, "matching.targets")?;
        }
    }
    Ok(())
}

fn matching_targets(matching: &RouteDecisionMatch) -> Vec<Name> {
    let identities = match matching {
        RouteDecisionMatch::Rules(rules) => rules.iter().collect::<Vec<_>>(),
        RouteDecisionMatch::Fallback(rule) => vec![rule],
        RouteDecisionMatch::NoMatch => return Vec::new(),
        RouteDecisionMatch::PolicyDisposition { targets, .. } => return targets.clone(),
    };
    let mut targets = BTreeSet::new();
    for identity in identities {
        let rule = CanonicalJson::parse(identity.as_bytes())
            .expect("a canonical route-rule identity retains valid JSON");
        let values = object_member(&rule, "to")
            .and_then(CanonicalJson::items)
            .expect("a canonical route-rule identity retains its target array");
        for target in values {
            let name = target
                .text()
                .and_then(|text| text.parse::<Name>().ok())
                .expect("a canonical route-rule identity retains valid target names");
            targets.insert(name);
        }
    }
    targets.into_iter().collect()
}

fn validate_names(names: &[Name], member: &str) -> Result<(), RecordDecodeError> {
    if names.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(BodyReader::wrong_shape(
            member,
            "strictly sorted unique Summon names",
        ));
    }
    Ok(())
}

fn validate_rule_identity(value: &CanonicalJson) -> Result<(), RecordDecodeError> {
    let members = value
        .members()
        .ok_or_else(|| BodyReader::wrong_shape("matching.rule", "a normalized full-rule object"))?;
    if !has_exact_members(members, &["to", "when"]) {
        return Err(BodyReader::wrong_shape(
            "matching.rule",
            "the normalized full-rule object with exactly 'to' and 'when'",
        ));
    }
    let targets = object_member(value, "to")
        .and_then(CanonicalJson::items)
        .ok_or_else(|| BodyReader::wrong_shape("matching.rule.to", "an array of target names"))?;
    let mut previous: Option<Name> = None;
    for target in targets {
        let name = target
            .text()
            .and_then(|name| name.parse::<Name>().ok())
            .ok_or_else(|| BodyReader::wrong_shape("matching.rule.to", "Summon names"))?;
        if previous.as_ref().is_some_and(|previous| previous >= &name) {
            return Err(BodyReader::wrong_shape(
                "matching.rule.to",
                "strictly sorted unique target names",
            ));
        }
        previous = Some(name);
    }
    let when = object_member(value, "when").expect("the exact member set was checked above");
    let kind = object_member(when, "kind")
        .and_then(CanonicalJson::text)
        .ok_or_else(|| {
            BodyReader::wrong_shape("matching.rule.when.kind", "a route predicate tag")
        })?;
    match kind {
        "output" => validate_output_predicate(when),
        "classified" => validate_classified_predicate(when),
        "otherwise" => {
            if has_exact_members(when.members().unwrap_or_default(), &["kind"]) {
                Ok(())
            } else {
                Err(BodyReader::wrong_shape(
                    "matching.rule.when",
                    "the closed otherwise predicate",
                ))
            }
        }
        _ => Err(BodyReader::wrong_shape(
            "matching.rule.when.kind",
            "output, classified, or otherwise",
        )),
    }
}

fn validate_output_predicate(when: &CanonicalJson) -> Result<(), RecordDecodeError> {
    require_exact_object(when, "matching.rule.when", &["kind", "path", "comparison"])?;
    let path = object_member(when, "path").expect("shape checked above");
    require_exact_object(path, "matching.rule.when.path", &["slot", "fields"])?;
    require_name(object_member(path, "slot"), "matching.rule.when.path.slot")?;
    validate_name_path(
        object_member(path, "fields").expect("shape checked above"),
        "matching.rule.when.path.fields",
    )?;
    validate_comparison(
        object_member(when, "comparison").expect("shape checked above"),
        "matching.rule.when.comparison",
    )
}

fn validate_classified_predicate(when: &CanonicalJson) -> Result<(), RecordDecodeError> {
    require_exact_object(when, "matching.rule.when", &["kind", "disposition", "test"])?;
    let disposition = object_member(when, "disposition")
        .and_then(CanonicalJson::text)
        .and_then(Disposition::from_key);
    if disposition.is_none() {
        return Err(BodyReader::wrong_shape(
            "matching.rule.when.disposition",
            "a registered terminal disposition",
        ));
    }
    let test = object_member(when, "test").expect("shape checked above");
    let kind = object_member(test, "kind")
        .and_then(CanonicalJson::text)
        .ok_or_else(|| BodyReader::wrong_shape("matching.rule.when.test.kind", "a test tag"))?;
    match kind {
        "value" => {
            require_exact_object(
                test,
                "matching.rule.when.test",
                &["kind", "source", "comparison"],
            )?;
            let source = object_member(test, "source")
                .and_then(CanonicalJson::text)
                .and_then(|source| ValuePath::parse(source).ok());
            if source.is_none() {
                return Err(BodyReader::wrong_shape(
                    "matching.rule.when.test.source",
                    "a typed value path",
                ));
            }
            validate_comparison(
                object_member(test, "comparison").expect("shape checked above"),
                "matching.rule.when.test.comparison",
            )
        }
        "detail" => {
            require_exact_object(test, "matching.rule.when.test", &["kind", "detail"])?;
            let code = validate_detail_predicate(
                object_member(test, "detail").expect("shape checked above"),
                "matching.rule.when.test.detail",
            )?;
            if code.disposition() != disposition.expect("validated registered disposition") {
                return Err(BodyReader::wrong_shape(
                    "matching.rule.when.test.detail.code",
                    "a detail code belonging to the stated disposition",
                ));
            }
            Ok(())
        }
        "attempt" => {
            require_exact_object(test, "matching.rule.when.test", &["kind", "attempt"])?;
            let attempt = validate_attempt_predicate(
                object_member(test, "attempt").expect("shape checked above"),
                "matching.rule.when.test.attempt",
            )?;
            if !attempt.permits_disposition(disposition.expect("validated registered disposition"))
            {
                return Err(BodyReader::wrong_shape(
                    "matching.rule.when.test.attempt",
                    "an attempt category compatible with the stated disposition",
                ));
            }
            Ok(())
        }
        _ => Err(BodyReader::wrong_shape(
            "matching.rule.when.test.kind",
            "value, detail, or attempt",
        )),
    }
}

fn validate_comparison(value: &CanonicalJson, member: &str) -> Result<(), RecordDecodeError> {
    let operator = object_member(value, "operator")
        .and_then(CanonicalJson::text)
        .ok_or_else(|| BodyReader::wrong_shape(member, "a normalized comparison"))?;
    match operator {
        "eq" => {
            require_exact_object(value, member, &["operator", "value"])?;
            validate_scalar(
                object_member(value, "value").expect("shape checked above"),
                member,
            )
        }
        "in" => {
            require_exact_object(value, member, &["operator", "values"])?;
            let values = object_member(value, "values")
                .and_then(CanonicalJson::items)
                .ok_or_else(|| BodyReader::wrong_shape(member, "a membership comparison"))?;
            if values.is_empty()
                || values
                    .windows(2)
                    .any(|pair| pair[0].to_canonical_bytes() >= pair[1].to_canonical_bytes())
            {
                return Err(BodyReader::wrong_shape(
                    member,
                    "a non-empty canonical set of distinct scalar operands",
                ));
            }
            for value in values {
                validate_scalar(value, member)?;
            }
            Ok(())
        }
        "lt" | "le" | "gt" | "ge" => {
            require_exact_object(value, member, &["operator", "threshold"])?;
            if object_member(value, "threshold")
                .and_then(CanonicalJson::integral)
                .is_some()
            {
                Ok(())
            } else {
                Err(BodyReader::wrong_shape(
                    member,
                    "an integer ordering threshold",
                ))
            }
        }
        _ => Err(BodyReader::wrong_shape(member, "eq, in, lt, le, gt, or ge")),
    }
}

fn validate_detail_predicate(
    value: &CanonicalJson,
    member: &str,
) -> Result<DetailCode, RecordDecodeError> {
    let code = object_member(value, "code")
        .and_then(CanonicalJson::text)
        .and_then(DetailCode::of_keyword)
        .ok_or_else(|| BodyReader::wrong_shape(member, "a registered detail code"))?;
    let scalar_member = match code.evidence_shape() {
        EvidenceShape::ExitCode => Some(("exit_code", true)),
        EvidenceShape::Signal => Some(("signal", true)),
        EvidenceShape::Slot => Some(("slot", false)),
        EvidenceShape::Absent | EvidenceShape::Bindings => None,
    };
    let mut expected = vec!["code"];
    if let Some((scalar_member, is_integer)) = scalar_member
        && object_member(value, scalar_member).is_some()
    {
        expected.push(scalar_member);
        if is_integer {
            if object_member(value, scalar_member)
                .and_then(CanonicalJson::integral)
                .and_then(|number| i32::try_from(number).ok())
                .is_none()
            {
                return Err(BodyReader::wrong_shape(
                    member,
                    "typed scalar detail evidence",
                ));
            }
        } else {
            require_name(object_member(value, scalar_member), member)?;
        }
    }
    require_exact_object(value, member, &expected)?;
    Ok(code)
}

fn validate_attempt_predicate(
    value: &CanonicalJson,
    member: &str,
) -> Result<RouteAttempt, RecordDecodeError> {
    match object_member(value, "kind").and_then(CanonicalJson::text) {
        Some("exited" | "signalled") => {
            let (member_name, expected) =
                if object_member(value, "kind").and_then(CanonicalJson::text) == Some("exited") {
                    ("code", &["kind", "code"][..])
                } else {
                    ("signal", &["kind", "signal"][..])
                };
            require_exact_object(value, member, expected)?;
            let number = object_member(value, member_name)
                .and_then(CanonicalJson::integral)
                .and_then(|number| i32::try_from(number).ok())
                .ok_or_else(|| BodyReader::wrong_shape(member, "an i32 attempt member"))?;
            Ok(if member_name == "code" {
                RouteAttempt::Exited(number)
            } else {
                RouteAttempt::Signalled(number)
            })
        }
        Some("timed_out") => {
            require_exact_object(value, member, &["kind"])?;
            Ok(RouteAttempt::TimedOut)
        }
        Some("never_launched") => validate_prelaunch_predicate(value, member),
        _ => Err(BodyReader::wrong_shape(
            member,
            "a registered typed attempt predicate",
        )),
    }
}

fn validate_prelaunch_predicate(
    value: &CanonicalJson,
    member: &str,
) -> Result<RouteAttempt, RecordDecodeError> {
    let category = object_member(value, "category")
        .and_then(CanonicalJson::text)
        .ok_or_else(|| BodyReader::wrong_shape(member, "a registered pre-launch category"))?;
    let mut expected = vec!["kind", "category"];
    let prelaunch = match category {
        "sandbox_unavailable" => {
            let reason = object_member(value, "reason")
                .map(|reason| {
                    reason
                        .text()
                        .and_then(UnavailableReason::from_keyword)
                        .ok_or_else(|| {
                            BodyReader::wrong_shape(member, "a registered unavailability reason")
                        })
                })
                .transpose()?;
            if reason.is_some() {
                expected.push("reason");
            }
            PreLaunchMatch::SandboxUnavailable(reason)
        }
        "sandbox_refused" => PreLaunchMatch::SandboxRefused,
        "sandbox_spawn_failed" => PreLaunchMatch::SandboxSpawnFailed,
        "capture_unenforceable" => PreLaunchMatch::CaptureUnenforceable,
        "sandbox_setup_failed" => {
            let stage = object_member(value, "stage")
                .map(|stage| {
                    stage
                        .text()
                        .and_then(SetupStage::from_keyword)
                        .ok_or_else(|| BodyReader::wrong_shape(member, "a registered setup stage"))
                })
                .transpose()?;
            let step = object_member(value, "step")
                .map(|step| {
                    step.text()
                        .and_then(SetupStep::from_keyword)
                        .ok_or_else(|| BodyReader::wrong_shape(member, "a registered setup step"))
                })
                .transpose()?;
            if stage.is_some() {
                expected.push("stage");
            }
            if step.is_some() {
                expected.push("step");
            }
            if let (Some(stage), Some(step)) = (stage, step) {
                let dual_stage = matches!(step, SetupStep::ProtocolDecode | SetupStep::DeathSignal);
                if stage != step.stage() && !dual_stage {
                    return Err(BodyReader::wrong_shape(
                        member,
                        "a compatible setup stage and step",
                    ));
                }
            }
            PreLaunchMatch::SandboxSetupFailed { stage, step }
        }
        "secret_unresolved" => {
            let reason = object_member(value, "reason")
                .map(|reason| {
                    reason
                        .text()
                        .and_then(SecretUnavailable::of_keyword)
                        .ok_or_else(|| {
                            BodyReader::wrong_shape(
                                member,
                                "a registered secret-unavailable reason",
                            )
                        })
                })
                .transpose()?;
            if reason.is_some() {
                expected.push("reason");
            }
            PreLaunchMatch::SecretUnavailable(reason)
        }
        _ => {
            return Err(BodyReader::wrong_shape(
                member,
                "a registered pre-launch category",
            ));
        }
    };
    require_exact_object(value, member, &expected)?;
    Ok(RouteAttempt::NeverLaunched(prelaunch))
}

fn validate_scalar(value: &CanonicalJson, member: &str) -> Result<(), RecordDecodeError> {
    if value.members().is_none() && value.items().is_none() {
        Ok(())
    } else {
        Err(BodyReader::wrong_shape(member, "a JSON scalar"))
    }
}

fn validate_name_path(value: &CanonicalJson, member: &str) -> Result<(), RecordDecodeError> {
    let fields = value
        .items()
        .ok_or_else(|| BodyReader::wrong_shape(member, "an array of field names"))?;
    for field in fields {
        require_name(Some(field), member)?;
    }
    Ok(())
}

fn require_name(value: Option<&CanonicalJson>, member: &str) -> Result<(), RecordDecodeError> {
    if value
        .and_then(CanonicalJson::text)
        .and_then(|text| text.parse::<Name>().ok())
        .is_some()
    {
        Ok(())
    } else {
        Err(BodyReader::wrong_shape(member, "a valid typed name"))
    }
}

fn require_exact_object(
    value: &CanonicalJson,
    member: &str,
    expected: &[&str],
) -> Result<(), RecordDecodeError> {
    if value
        .members()
        .is_some_and(|members| has_exact_members(members, expected))
    {
        Ok(())
    } else {
        Err(BodyReader::wrong_shape(
            member,
            "the closed normalized route shape",
        ))
    }
}

fn has_exact_members(members: &[(String, CanonicalJson)], expected: &[&str]) -> bool {
    members.len() == expected.len()
        && expected
            .iter()
            .all(|expected| members.iter().any(|(actual, _)| actual == expected))
}

fn object_member<'a>(value: &'a CanonicalJson, name: &str) -> Option<&'a CanonicalJson> {
    value
        .members()?
        .iter()
        .find(|(member, _)| member == name)
        .map(|(_, value)| value)
}

fn matching_value(matching: &RouteDecisionMatch) -> CanonicalJson {
    match matching {
        RouteDecisionMatch::Rules(rules) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("rules")),
            member(
                "rules",
                CanonicalJson::array(
                    rules
                        .iter()
                        .map(|rule| rule.to_value().expect("validated route rule identity")),
                ),
            ),
        ]),
        RouteDecisionMatch::Fallback(rule) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("fallback")),
            member(
                "rule",
                rule.to_value().expect("validated route rule identity"),
            ),
        ]),
        RouteDecisionMatch::NoMatch => CanonicalJson::object_of_distinct_members(vec![member(
            "kind",
            CanonicalJson::string("no_match"),
        )]),
        RouteDecisionMatch::PolicyDisposition {
            disposition,
            targets,
        } => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("policy_disposition")),
            member("disposition", CanonicalJson::string(disposition.key())),
            member("targets", names_value(targets)),
        ]),
    }
}

fn decode_matching(reader: &BodyReader<'_>) -> Result<RouteDecisionMatch, RecordDecodeError> {
    match reader.text("kind")? {
        "rules" => Ok(RouteDecisionMatch::Rules(
            reader
                .array("rules")?
                .iter()
                .map(CanonicalRouteRuleIdentity::from_value)
                .collect::<Result<Vec<_>, _>>()?,
        )),
        "fallback" => Ok(RouteDecisionMatch::Fallback(
            CanonicalRouteRuleIdentity::from_value(reader.required_member("rule")?)?,
        )),
        "no_match" => Ok(RouteDecisionMatch::NoMatch),
        "policy_disposition" => {
            let value = reader.text("disposition")?;
            let disposition = Disposition::from_key(value).ok_or_else(|| {
                BodyReader::wrong_shape("matching.disposition", "a registered terminal disposition")
            })?;
            let targets = decode_names(reader, "targets")?;
            Ok(RouteDecisionMatch::PolicyDisposition {
                disposition,
                targets,
            })
        }
        value => Err(RecordDecodeError::UnreadableValue {
            member: "matching.kind".to_owned(),
            value: value.to_owned(),
        }),
    }
}

fn names_value(names: &[Name]) -> CanonicalJson {
    CanonicalJson::array(
        names
            .iter()
            .map(|name| CanonicalJson::string(name.as_str())),
    )
}

fn decode_names(reader: &BodyReader<'_>, member: &str) -> Result<Vec<Name>, RecordDecodeError> {
    reader
        .array(member)?
        .iter()
        .map(|value| {
            value
                .text()
                .and_then(|text| text.parse::<Name>().ok())
                .ok_or_else(|| BodyReader::wrong_shape(member, "Summon names"))
        })
        .collect()
}

fn fact_value(fact: &EvaluatedRouteFact) -> CanonicalJson {
    match fact {
        EvaluatedRouteFact::Disposition { fate } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("fate", CanonicalJson::string(fate.to_string())),
                member("kind", CanonicalJson::string("disposition")),
            ])
        }
        EvaluatedRouteFact::TerminalDetail {
            source,
            member: evidence,
        } => {
            let mut members = vec![
                member("kind", CanonicalJson::string("terminal_detail")),
                member("source", CanonicalJson::string(source.to_string())),
            ];
            if let Some(evidence) = evidence {
                members.push(member("member", CanonicalJson::string(evidence.keyword())));
            }
            CanonicalJson::object_of_distinct_members(members)
        }
        EvaluatedRouteFact::Attempt { waking_result } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("kind", CanonicalJson::string("attempt")),
                member(
                    "waking_result",
                    CanonicalJson::string(waking_result.to_string()),
                ),
            ])
        }
        EvaluatedRouteFact::Value(value) => value_selector_value(value),
    }
}

fn value_selector_value(value: &RouteValueSelector) -> CanonicalJson {
    match value {
        RouteValueSelector::Invocation {
            invocation_values,
            argument,
            fields,
        } => CanonicalJson::object_of_distinct_members(vec![
            member("argument", CanonicalJson::string(argument.as_str())),
            member("fields", names_value(fields)),
            member(
                "invocation_values",
                CanonicalJson::string(invocation_values.to_string()),
            ),
            member("kind", CanonicalJson::string("invocation_value")),
        ]),
        RouteValueSelector::Visit {
            visit,
            value,
            fields,
        } => CanonicalJson::object_of_distinct_members(vec![
            member("fields", names_value(fields)),
            member("kind", CanonicalJson::string("visit_value")),
            member("selector", visit_selector_value(value)),
            member("visit", CanonicalJson::string(visit.to_string())),
        ]),
        RouteValueSelector::Resolution {
            resolution,
            slot,
            fields,
        } => CanonicalJson::object_of_distinct_members(vec![
            member("fields", names_value(fields)),
            member("kind", CanonicalJson::string("resolution_value")),
            member("resolution", CanonicalJson::string(resolution.to_string())),
            member("slot", CanonicalJson::string(slot.as_str())),
        ]),
    }
}

fn visit_selector_value(value: &VisitValueSelector) -> CanonicalJson {
    match value {
        VisitValueSelector::Carry(name) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("carry")),
            member("name", CanonicalJson::string(name.as_str())),
        ]),
        VisitValueSelector::Number => CanonicalJson::object_of_distinct_members(vec![member(
            "kind",
            CanonicalJson::string("number"),
        )]),
        VisitValueSelector::MaxVisits => CanonicalJson::object_of_distinct_members(vec![member(
            "kind",
            CanonicalJson::string("max_visits"),
        )]),
    }
}

fn decode_fact(reader: &BodyReader<'_>) -> Result<EvaluatedRouteFact, RecordDecodeError> {
    match reader.text("kind")? {
        "disposition" => Ok(EvaluatedRouteFact::Disposition {
            fate: reader.named("fate", |value| value.parse::<RecordId>().ok())?,
        }),
        "terminal_detail" => Ok(EvaluatedRouteFact::TerminalDetail {
            source: reader.named("source", |value| value.parse::<RecordId>().ok())?,
            member: reader
                .optional_text("member")?
                .map(|member| {
                    RouteDetailEvidenceMember::from_keyword(member).ok_or_else(|| {
                        RecordDecodeError::UnreadableValue {
                            member: "evaluated_facts.member".to_owned(),
                            value: member.to_owned(),
                        }
                    })
                })
                .transpose()?,
        }),
        "attempt" => Ok(EvaluatedRouteFact::Attempt {
            waking_result: typed_reference(reader, "waking_result", RecordKind::WakingResult)?,
        }),
        "invocation_value" => Ok(EvaluatedRouteFact::Value(RouteValueSelector::Invocation {
            invocation_values: typed_reference(
                reader,
                "invocation_values",
                RecordKind::InvocationValues,
            )?,
            argument: reader.named("argument", |value| value.parse::<Name>().ok())?,
            fields: decode_names(reader, "fields")?,
        })),
        "visit_value" => Ok(EvaluatedRouteFact::Value(RouteValueSelector::Visit {
            visit: typed_reference(reader, "visit", RecordKind::LoopVisit)?,
            value: reader.object("selector", decode_visit_selector)?,
            fields: decode_names(reader, "fields")?,
        })),
        "resolution_value" => Ok(EvaluatedRouteFact::Value(RouteValueSelector::Resolution {
            resolution: typed_reference(reader, "resolution", RecordKind::ActivationResolution)?,
            slot: reader.named("slot", |value| value.parse::<Name>().ok())?,
            fields: decode_names(reader, "fields")?,
        })),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "evaluated_facts.kind".to_owned(),
            value: value.to_owned(),
        }),
    }
}

fn decode_visit_selector(reader: &BodyReader<'_>) -> Result<VisitValueSelector, RecordDecodeError> {
    match reader.text("kind")? {
        "carry" => Ok(VisitValueSelector::Carry(
            reader.named("name", |value| value.parse::<Name>().ok())?,
        )),
        "number" => Ok(VisitValueSelector::Number),
        "max_visits" => Ok(VisitValueSelector::MaxVisits),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "evaluated_facts.selector.kind".to_owned(),
            value: value.to_owned(),
        }),
    }
}

// clone-accepted: Required RouteDecision links are validated against the local record schema; sharing a generic parser would erase the member-specific decoder boundary.
fn typed_reference(
    reader: &BodyReader<'_>,
    member: &str,
    expected: RecordKind,
) -> Result<RecordId, RecordDecodeError> {
    reader.named(member, |text| {
        text.parse::<RecordId>()
            .ok()
            .filter(|id| id.kind() == expected)
    })
}

// clone-accepted: Optional RouteDecision links preserve distinct malformed-reference errors from required links, despite identical typed record parsing.
fn optional_typed_reference(
    reader: &BodyReader<'_>,
    member: &str,
    expected: RecordKind,
) -> Result<Option<RecordId>, RecordDecodeError> {
    let Some(text) = reader.optional_text(member)? else {
        return Ok(None);
    };
    match text.parse::<RecordId>() {
        Ok(id) if id.kind() == expected => Ok(Some(id)),
        _ => Err(RecordDecodeError::UnreadableValue {
            member: member.to_owned(),
            value: text.to_owned(),
        }),
    }
}

// clone-accepted: This RouteDecision kind guard independently protects its schema's typed record references, mirroring the LoopVisit record-family invariant.
fn validate_record_kind(
    id: RecordId,
    expected: RecordKind,
    member: &str,
) -> Result<(), RecordDecodeError> {
    if id.kind() == expected {
        Ok(())
    } else {
        Err(BodyReader::wrong_shape(
            member,
            "a typed reference to the required record family",
        ))
    }
}

#[cfg(test)]
#[path = "route_decision_record/tests.rs"]
mod tests;
