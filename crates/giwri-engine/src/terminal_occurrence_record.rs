//! One closed, realized leaf in a continuation's path projection.
//!
//! An ambiguous Waking deliberately has no representation here.  This family
//! is written only once a path is closed by authoritative final facts, so a
//! frontier containing ambiguity remains open rather than acquiring a made-up
//! failure leaf.

use crate::ExecutionContinuationRecord;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, current_timestamp, decode_timestamp, member,
    parsed, record_identity, timestamp_value,
};
use giwri_domain::{
    CanonicalJson, ContentDigest, DigestDomain, ObservationTimestamp, RecordId, RecordKind,
};
use giwri_grammar::Name;

/// The final class of one realized path leaf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalOccurrenceCategory {
    /// A resolved terminal Summon closed the path.
    Success,
    /// An unhandled failed disposition closed the path.
    Failure,
    /// A requested back edge could not be admitted under the hard visit limit.
    Exhausted,
    /// A selected path was stranded by a skipped join.
    Blocked,
}

impl TerminalOccurrenceCategory {
    const fn keyword(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Exhausted => "exhausted",
            Self::Blocked => "blocked",
        }
    }

    fn from_keyword(value: &str) -> Option<Self> {
        match value {
            "success" => Some(Self::Success),
            "failure" => Some(Self::Failure),
            "exhausted" => Some(Self::Exhausted),
            "blocked" => Some(Self::Blocked),
            _ => None,
        }
    }
}

/// The path token closed by an occurrence.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TerminalOccurrencePath {
    /// One admitted edge path, including a path later stranded at a join.
    Obligation { obligation: RecordId },
    /// The one path produced after a structured join admitted its Activation.
    Joined { decision: RecordId },
    /// A requested edge deliberately not admitted, such as a back edge at the
    /// recurrence visit ceiling.
    RequestedEdge { decision: RecordId, target: Name },
    /// An empty selected edge set closed the route path.
    ClosedRoute { decision: RecordId },
}

impl TerminalOccurrencePath {
    /// Stable idempotence key for the closed leaf.
    #[must_use]
    pub const fn token(&self) -> RecordId {
        match self {
            Self::Obligation { obligation } => *obligation,
            Self::Joined { decision }
            | Self::RequestedEdge { decision, .. }
            | Self::ClosedRoute { decision } => *decision,
        }
    }
}

/// The authoritative final fact that closed the path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalOccurrenceCause {
    /// A resolved terminal Activation supplied the successful leaf.
    ResolvedActivation {
        activation: RecordId,
        resolution: RecordId,
    },
    /// A terminal Activation disposition supplied the failed leaf.
    FailedActivation {
        activation: RecordId,
        disposition: RecordId,
    },
    /// A route decision requested a back edge beyond the visit ceiling.
    ExhaustedRoute { decision: RecordId },
    /// A route decision selected no successor and closed this path.
    ClosedRoute { decision: RecordId },
    /// A skipped join closed this selected path.
    BlockedJoin {
        decision: RecordId,
        blocked_path: RecordId,
    },
}

/// Causal key for one unique closed leaf in one continuation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TerminalOccurrenceKey {
    continuation: RecordId,
    path: TerminalOccurrencePath,
}

impl TerminalOccurrenceKey {
    /// The continuation that owns this leaf.
    #[must_use]
    pub fn continuation(&self) -> RecordId {
        self.continuation
    }

    /// The closed admitted or joined path.
    #[must_use]
    pub fn path(&self) -> &TerminalOccurrencePath {
        &self.path
    }
}

/// One immutable terminal occurrence in the outcome projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalOccurrenceRecord {
    id: RecordId,
    continuation: RecordId,
    path: TerminalOccurrencePath,
    cause: TerminalOccurrenceCause,
    visit: Option<RecordId>,
    cohort: Option<RecordId>,
    category: TerminalOccurrenceCategory,
    observed_at: ObservationTimestamp,
}

impl TerminalOccurrenceRecord {
    /// Digest domain for canonical `TerminalOccurrence` bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::TerminalOccurrence;
    /// Closed family body schema.
    pub const SCHEMA: i32 = 2;

    /// Creates an occurrence at the current observation timestamp.
    ///
    /// # Errors
    ///
    /// Refuses non-terminal categories, wrong causal record kinds, or scopes
    /// that do not name the closed recurrence and cohort families.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: RecordId,
        continuation: &ExecutionContinuationRecord,
        path: TerminalOccurrencePath,
        cause: TerminalOccurrenceCause,
        visit: Option<RecordId>,
        cohort: Option<RecordId>,
        category: TerminalOccurrenceCategory,
    ) -> Result<Self, RecordDecodeError> {
        Self::new_at(
            id,
            continuation,
            path,
            cause,
            visit,
            cohort,
            category,
            current_timestamp(),
        )
    }

    /// Creates an occurrence with an explicit chronology observation.
    ///
    /// # Errors
    ///
    /// Has the same validation as [`Self::new`].
    #[allow(clippy::too_many_arguments)]
    pub fn new_at(
        id: RecordId,
        continuation: &ExecutionContinuationRecord,
        path: TerminalOccurrencePath,
        cause: TerminalOccurrenceCause,
        visit: Option<RecordId>,
        cohort: Option<RecordId>,
        category: TerminalOccurrenceCategory,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        let record = Self {
            id,
            continuation: continuation.id(),
            path,
            cause,
            visit,
            cohort,
            category,
            observed_at,
        };
        record.validate()?;
        Ok(record)
    }

    /// The durable observation identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The continuation that owns this path leaf.
    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    /// The exactly one path this occurrence closes.
    #[must_use]
    pub const fn path(&self) -> &TerminalOccurrencePath {
        &self.path
    }

    /// The authoritative final fact responsible for closure.
    #[must_use]
    pub const fn cause(&self) -> TerminalOccurrenceCause {
        self.cause
    }

    /// The recurrence visit that scoped this path, if any.
    #[must_use]
    pub const fn visit(&self) -> Option<RecordId> {
        self.visit
    }

    /// The originating fork cohort, if this path belongs to one.
    #[must_use]
    pub const fn cohort(&self) -> Option<RecordId> {
        self.cohort
    }

    /// The closed terminal category. Ambiguity has no category here.
    #[must_use]
    pub const fn category(&self) -> TerminalOccurrenceCategory {
        self.category
    }

    /// The independent chronology observation.
    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
        self.observed_at
    }

    /// Causal identity independent of this observation UUID and timestamp.
    #[must_use]
    pub fn causal_key(&self) -> TerminalOccurrenceKey {
        TerminalOccurrenceKey {
            continuation: self.continuation,
            path: self.path.clone(),
        }
    }

    /// This body retains no copied CAS payloads; all its references are typed
    /// durable facts whose bodies own their payload roots.
    pub fn content_references(&self) -> impl Iterator<Item = ContentDigest> {
        std::iter::empty()
    }

    /// The one closed canonical V2 body for this terminal leaf.
    #[must_use]
    // clone-accepted: TerminalOccurrence and RouteDecision deliberately repeat path/visit/cohort serialization because their canonical records have separate versioned identity contracts.
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member("category", CanonicalJson::string(self.category.keyword())),
            member("cause", cause_value(self.cause)),
            member(
                "continuation",
                CanonicalJson::string(self.continuation.to_string()),
            ),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("observed_at", timestamp_value(self.observed_at)),
            member("path", path_value(&self.path)),
        ];
        if let Some(visit) = self.visit {
            members.push(member("visit", CanonicalJson::string(visit.to_string())));
        }
        if let Some(cohort) = self.cohort {
            members.push(member("cohort", CanonicalJson::string(cohort.to_string())));
        }
        body_with_schema(Self::SCHEMA, members)
    }

    /// Decodes one complete, canonical, closed `TerminalOccurrence` V2 body.
    ///
    /// # Errors
    ///
    /// Refuses noncanonical bytes, unknown fields, ambiguity spellings, and
    /// all category/cause/path/reference-kind contradictions.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&value, Self::SCHEMA, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::TerminalOccurrence)?,
                continuation: typed_reference(
                    reader,
                    "continuation",
                    RecordKind::ExecutionContinuation,
                )?,
                path: reader.object("path", decode_path)?,
                cause: reader.object("cause", decode_cause)?,
                visit: optional_typed_reference(reader, "visit", RecordKind::LoopVisit)?,
                cohort: optional_typed_reference(reader, "cohort", RecordKind::RouteDecision)?,
                category: reader.named("category", TerminalOccurrenceCategory::from_keyword)?,
                observed_at: reader.object("observed_at", decode_timestamp)?,
            })
        })?;
        record.validate()?;
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "terminal_occurrence",
                "canonical V2 bytes",
            ));
        }
        Ok(record)
    }

    fn validate(&self) -> Result<(), RecordDecodeError> {
        validate_reference(self.id, RecordKind::TerminalOccurrence, "id")?;
        // This private field comes either from an ExecutionContinuationRecord
        // in the constructor or typed_reference during decode, so an invalid
        // family cannot enter the value and there is no second check to run.
        validate_path(&self.path)?;
        validate_cause(self.cause)?;
        if let Some(visit) = self.visit {
            validate_reference(visit, RecordKind::LoopVisit, "visit")?;
        }
        if let Some(cohort) = self.cohort {
            validate_reference(cohort, RecordKind::RouteDecision, "cohort")?;
        }
        let category_matches = matches!(
            (self.category, self.cause),
            (
                TerminalOccurrenceCategory::Success,
                TerminalOccurrenceCause::ResolvedActivation { .. }
            ) | (
                TerminalOccurrenceCategory::Failure,
                TerminalOccurrenceCause::FailedActivation { .. }
            ) | (
                TerminalOccurrenceCategory::Exhausted,
                TerminalOccurrenceCause::ExhaustedRoute { .. }
            ) | (
                TerminalOccurrenceCategory::Success | TerminalOccurrenceCategory::Failure,
                TerminalOccurrenceCause::ClosedRoute { .. }
            ) | (
                TerminalOccurrenceCategory::Blocked,
                TerminalOccurrenceCause::BlockedJoin { .. }
            )
        );
        if !category_matches {
            return Err(BodyReader::wrong_shape(
                "category/cause",
                "a category matching its closed terminal cause",
            ));
        }
        if matches!(&self.path, TerminalOccurrencePath::Joined { .. })
            && matches!(self.cause, TerminalOccurrenceCause::BlockedJoin { .. })
        {
            return Err(BodyReader::wrong_shape(
                "path/cause",
                "an admitted joined path, not a path blocked before joined activation admission",
            ));
        }
        if let (
            TerminalOccurrencePath::RequestedEdge {
                decision: path_decision,
                ..
            },
            TerminalOccurrenceCause::ExhaustedRoute {
                decision: cause_decision,
            },
        ) = (&self.path, self.cause)
            && *path_decision != cause_decision
        {
            return Err(BodyReader::wrong_shape(
                "path.decision",
                "the RouteDecision that caused this exhausted requested edge",
            ));
        }
        if let (
            TerminalOccurrencePath::ClosedRoute {
                decision: path_decision,
            },
            TerminalOccurrenceCause::ClosedRoute {
                decision: cause_decision,
            },
        ) = (&self.path, self.cause)
            && *path_decision != cause_decision
        {
            return Err(BodyReader::wrong_shape(
                "path.decision",
                "the RouteDecision that closed this empty route path",
            ));
        }
        if let TerminalOccurrenceCause::BlockedJoin { blocked_path, .. } = self.cause
            && self.path.token() != blocked_path
        {
            return Err(BodyReader::wrong_shape(
                "cause.blocked_path",
                "the EdgeObligation path closed by this skipped join",
            ));
        }
        Ok(())
    }
}

// clone-accepted: TerminalOccurrence validates a required record-family link locally to preserve errors in this record's member namespace.
fn validate_reference(
    id: RecordId,
    expected: RecordKind,
    member: &str,
) -> Result<(), RecordDecodeError> {
    if id.kind() == expected {
        Ok(())
    } else {
        Err(BodyReader::wrong_shape(member, "a typed record identity"))
    }
}

// clone-accepted: The required TerminalOccurrence reference path mirrors other record decoders but requires a concrete member and exact family.
fn typed_reference(
    reader: &BodyReader<'_>,
    member: &str,
    expected: RecordKind,
) -> Result<RecordId, RecordDecodeError> {
    reader.named(member, |value| {
        value
            .parse::<RecordId>()
            .ok()
            .filter(|id| id.kind() == expected)
    })
}

// clone-accepted: Optional TerminalOccurrence references share family checking with required references but must distinguish missing members from malformed ones.
fn optional_typed_reference(
    reader: &BodyReader<'_>,
    member: &str,
    expected: RecordKind,
) -> Result<Option<RecordId>, RecordDecodeError> {
    let Some(value) = reader.optional_text(member)? else {
        return Ok(None);
    };
    match value.parse::<RecordId>() {
        Ok(id) if id.kind() == expected => Ok(Some(id)),
        _ => Err(BodyReader::wrong_shape(member, "a typed record identity")),
    }
}

fn validate_path(path: &TerminalOccurrencePath) -> Result<(), RecordDecodeError> {
    match path {
        TerminalOccurrencePath::Obligation { obligation } => {
            validate_reference(*obligation, RecordKind::EdgeObligation, "path.obligation")
        }
        TerminalOccurrencePath::Joined { decision } => {
            validate_reference(*decision, RecordKind::JoinDecision, "path.decision")
        }
        TerminalOccurrencePath::RequestedEdge { decision, .. }
        | TerminalOccurrencePath::ClosedRoute { decision } => {
            validate_reference(*decision, RecordKind::RouteDecision, "path.decision")
        }
    }
}

fn validate_cause(cause: TerminalOccurrenceCause) -> Result<(), RecordDecodeError> {
    match cause {
        TerminalOccurrenceCause::ResolvedActivation {
            activation,
            resolution,
        } => {
            validate_reference(activation, RecordKind::Activation, "cause.activation")?;
            validate_reference(
                resolution,
                RecordKind::ActivationResolution,
                "cause.resolution",
            )
        }
        TerminalOccurrenceCause::FailedActivation {
            activation,
            disposition,
        } => {
            validate_reference(activation, RecordKind::Activation, "cause.activation")?;
            validate_reference(
                disposition,
                RecordKind::TerminalDisposition,
                "cause.disposition",
            )
        }
        TerminalOccurrenceCause::ExhaustedRoute { decision }
        | TerminalOccurrenceCause::ClosedRoute { decision } => {
            validate_reference(decision, RecordKind::RouteDecision, "cause.decision")
        }
        TerminalOccurrenceCause::BlockedJoin {
            decision,
            blocked_path,
        } => {
            validate_reference(decision, RecordKind::JoinDecision, "cause.decision")?;
            validate_reference(
                blocked_path,
                RecordKind::EdgeObligation,
                "cause.blocked_path",
            )
        }
    }
}

fn path_value(path: &TerminalOccurrencePath) -> CanonicalJson {
    match path {
        TerminalOccurrencePath::Obligation { obligation } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("kind", CanonicalJson::string("obligation")),
                member("obligation", CanonicalJson::string(obligation.to_string())),
            ])
        }
        TerminalOccurrencePath::Joined { decision } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("decision", CanonicalJson::string(decision.to_string())),
                member("kind", CanonicalJson::string("joined")),
            ])
        }
        TerminalOccurrencePath::RequestedEdge { decision, target } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("decision", CanonicalJson::string(decision.to_string())),
                member("kind", CanonicalJson::string("requested_edge")),
                member("target", CanonicalJson::string(target.to_string())),
            ])
        }
        TerminalOccurrencePath::ClosedRoute { decision } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("decision", CanonicalJson::string(decision.to_string())),
                member("kind", CanonicalJson::string("closed_route")),
            ])
        }
    }
}

fn decode_path(reader: &BodyReader<'_>) -> Result<TerminalOccurrencePath, RecordDecodeError> {
    match reader.text("kind")? {
        "obligation" => Ok(TerminalOccurrencePath::Obligation {
            obligation: typed_reference(reader, "obligation", RecordKind::EdgeObligation)?,
        }),
        "joined" => Ok(TerminalOccurrencePath::Joined {
            decision: typed_reference(reader, "decision", RecordKind::JoinDecision)?,
        }),
        "requested_edge" => Ok(TerminalOccurrencePath::RequestedEdge {
            decision: typed_reference(reader, "decision", RecordKind::RouteDecision)?,
            target: reader
                .text("target")?
                .parse()
                .map_err(|_| BodyReader::wrong_shape("path.target", "a valid Summon name"))?,
        }),
        "closed_route" => Ok(TerminalOccurrencePath::ClosedRoute {
            decision: typed_reference(reader, "decision", RecordKind::RouteDecision)?,
        }),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "path.kind".to_owned(),
            value: value.to_owned(),
        }),
    }
}

fn cause_value(cause: TerminalOccurrenceCause) -> CanonicalJson {
    match cause {
        TerminalOccurrenceCause::ResolvedActivation {
            activation,
            resolution,
        } => CanonicalJson::object_of_distinct_members(vec![
            member("activation", CanonicalJson::string(activation.to_string())),
            member("kind", CanonicalJson::string("resolved_activation")),
            member("resolution", CanonicalJson::string(resolution.to_string())),
        ]),
        TerminalOccurrenceCause::FailedActivation {
            activation,
            disposition,
        } => CanonicalJson::object_of_distinct_members(vec![
            member("activation", CanonicalJson::string(activation.to_string())),
            member(
                "disposition",
                CanonicalJson::string(disposition.to_string()),
            ),
            member("kind", CanonicalJson::string("failed_activation")),
        ]),
        TerminalOccurrenceCause::ExhaustedRoute { decision } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("decision", CanonicalJson::string(decision.to_string())),
                member("kind", CanonicalJson::string("exhausted_route")),
            ])
        }
        TerminalOccurrenceCause::ClosedRoute { decision } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("decision", CanonicalJson::string(decision.to_string())),
                member("kind", CanonicalJson::string("closed_route")),
            ])
        }
        TerminalOccurrenceCause::BlockedJoin {
            decision,
            blocked_path,
        } => CanonicalJson::object_of_distinct_members(vec![
            member(
                "blocked_path",
                CanonicalJson::string(blocked_path.to_string()),
            ),
            member("decision", CanonicalJson::string(decision.to_string())),
            member("kind", CanonicalJson::string("blocked_join")),
        ]),
    }
}

fn decode_cause(reader: &BodyReader<'_>) -> Result<TerminalOccurrenceCause, RecordDecodeError> {
    match reader.text("kind")? {
        "resolved_activation" => Ok(TerminalOccurrenceCause::ResolvedActivation {
            activation: typed_reference(reader, "activation", RecordKind::Activation)?,
            resolution: typed_reference(reader, "resolution", RecordKind::ActivationResolution)?,
        }),
        "failed_activation" => Ok(TerminalOccurrenceCause::FailedActivation {
            activation: typed_reference(reader, "activation", RecordKind::Activation)?,
            disposition: typed_reference(reader, "disposition", RecordKind::TerminalDisposition)?,
        }),
        "exhausted_route" => Ok(TerminalOccurrenceCause::ExhaustedRoute {
            decision: typed_reference(reader, "decision", RecordKind::RouteDecision)?,
        }),
        "closed_route" => Ok(TerminalOccurrenceCause::ClosedRoute {
            decision: typed_reference(reader, "decision", RecordKind::RouteDecision)?,
        }),
        "blocked_join" => Ok(TerminalOccurrenceCause::BlockedJoin {
            decision: typed_reference(reader, "decision", RecordKind::JoinDecision)?,
            blocked_path: typed_reference(reader, "blocked_path", RecordKind::EdgeObligation)?,
        }),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "cause.kind".to_owned(),
            value: value.to_owned(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provenance::{GraphInstanceRecord, GraphInstanceSource};
    use giwri_domain::ClockQuality;
    use std::path::PathBuf;

    fn record_id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    fn replace_root_member(bytes: &[u8], name: &str, value: CanonicalJson) -> Vec<u8> {
        let root = CanonicalJson::parse(bytes).unwrap();
        let mut members = root.members().unwrap().to_vec();
        members
            .iter_mut()
            .find(|(member, _)| member == name)
            .unwrap()
            .1 = value;
        CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
    }

    fn replace_nested_member(
        bytes: &[u8],
        parent: &str,
        name: &str,
        value: CanonicalJson,
    ) -> Vec<u8> {
        let root = CanonicalJson::parse(bytes).unwrap();
        let mut members = root.members().unwrap().to_vec();
        let nested = &mut members
            .iter_mut()
            .find(|(member, _)| member == parent)
            .unwrap()
            .1;
        let mut nested_members = nested.members().unwrap().to_vec();
        nested_members
            .iter_mut()
            .find(|(member, _)| member == name)
            .unwrap()
            .1 = value;
        *nested = CanonicalJson::object_of_distinct_members(nested_members);
        CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
    }

    fn continuation() -> ExecutionContinuationRecord {
        let graph = GraphInstanceRecord::new(
            record_id(RecordKind::GraphInstance),
            ContentDigest::compute(DigestDomain::DefinitionText, b"definition"),
            ContentDigest::compute(DigestDomain::NormalizedDefinition, b"normalized"),
            None,
            None,
            ContentDigest::compute(DigestDomain::ElaboratedGraph, b"graph"),
            ContentDigest::compute(DigestDomain::EffectiveConfiguration, b"configuration"),
            record_id(RecordKind::Capture),
            ContentDigest::compute(DigestDomain::Tree, b"admission tree"),
            GraphInstanceSource::ExternalLocalPath(PathBuf::from("/outside/ritual")),
            ObservationTimestamp::new(1_759_500_000_001, ClockQuality::Unknown),
            "test",
            "0.1",
            None,
        )
        .unwrap();
        ExecutionContinuationRecord::root(record_id(RecordKind::ExecutionContinuation), graph.id())
            .unwrap()
    }

    fn success_fixture() -> TerminalOccurrenceRecord {
        TerminalOccurrenceRecord::new_at(
            record_id(RecordKind::TerminalOccurrence),
            &continuation(),
            TerminalOccurrencePath::Obligation {
                obligation: record_id(RecordKind::EdgeObligation),
            },
            TerminalOccurrenceCause::ResolvedActivation {
                activation: record_id(RecordKind::Activation),
                resolution: record_id(RecordKind::ActivationResolution),
            },
            Some(record_id(RecordKind::LoopVisit)),
            Some(record_id(RecordKind::RouteDecision)),
            TerminalOccurrenceCategory::Success,
            ObservationTimestamp::new(1_759_500_000_123, ClockQuality::Unknown),
        )
        .unwrap()
    }

    #[test]
    fn closed_v2_body_round_trips_and_exposes_its_path_key() {
        let record = success_fixture();
        assert_eq!(
            TerminalOccurrenceRecord::decode(&record.to_canonical_bytes()).unwrap(),
            record
        );
        assert_eq!(record.causal_key().continuation(), record.continuation());
        assert_eq!(record.causal_key().path(), record.path());
        assert_eq!(record.id().kind(), RecordKind::TerminalOccurrence);
        assert_eq!(record.path().token().kind(), RecordKind::EdgeObligation);
        assert_eq!(record.visit().unwrap().kind(), RecordKind::LoopVisit);
        assert_eq!(record.cohort().unwrap().kind(), RecordKind::RouteDecision);
        assert!(matches!(
            record.cause(),
            TerminalOccurrenceCause::ResolvedActivation { .. }
        ));
        assert_eq!(record.category(), TerminalOccurrenceCategory::Success);
        assert_eq!(record.observed_at().utc_ms(), 1_759_500_000_123);
        assert_eq!(record.content_references().count(), 0);
        assert_eq!(
            TerminalOccurrencePath::Joined {
                decision: record_id(RecordKind::JoinDecision),
            }
            .token()
            .kind(),
            RecordKind::JoinDecision
        );

        for (category, keyword) in [
            (TerminalOccurrenceCategory::Success, "success"),
            (TerminalOccurrenceCategory::Failure, "failure"),
            (TerminalOccurrenceCategory::Exhausted, "exhausted"),
            (TerminalOccurrenceCategory::Blocked, "blocked"),
        ] {
            assert_eq!(category.keyword(), keyword);
            assert_eq!(
                TerminalOccurrenceCategory::from_keyword(keyword),
                Some(category)
            );
        }
        assert_eq!(TerminalOccurrenceCategory::from_keyword("ambiguous"), None);
    }

    #[test]
    fn exhausted_requested_edge_round_trips_as_a_route_decision_path() {
        let decision = record_id(RecordKind::RouteDecision);
        let record = TerminalOccurrenceRecord::new(
            record_id(RecordKind::TerminalOccurrence),
            &continuation(),
            TerminalOccurrencePath::RequestedEdge {
                decision,
                target: Name::new("retry").unwrap(),
            },
            TerminalOccurrenceCause::ExhaustedRoute { decision },
            Some(record_id(RecordKind::LoopVisit)),
            None,
            TerminalOccurrenceCategory::Exhausted,
        )
        .unwrap();
        assert_eq!(
            TerminalOccurrenceRecord::decode(&record.to_canonical_bytes()).unwrap(),
            record
        );
        assert_eq!(record.path().token(), decision);
        assert_eq!(record.category(), TerminalOccurrenceCategory::Exhausted);
    }

    #[test]
    fn requested_edge_decoder_rejects_invalid_names_and_wrong_family_cohorts() {
        let decision = record_id(RecordKind::RouteDecision);
        let record = TerminalOccurrenceRecord::new(
            record_id(RecordKind::TerminalOccurrence),
            &continuation(),
            TerminalOccurrencePath::RequestedEdge {
                decision,
                target: Name::new("retry").unwrap(),
            },
            TerminalOccurrenceCause::ExhaustedRoute { decision },
            Some(record_id(RecordKind::LoopVisit)),
            None,
            TerminalOccurrenceCategory::Exhausted,
        )
        .unwrap();
        let encoded = record.to_canonical_bytes();

        let root = CanonicalJson::parse(&encoded).unwrap();
        let mut members = root.members().unwrap().to_vec();
        let path = members.iter_mut().find(|(name, _)| name == "path").unwrap();
        let mut path_members = path.1.members().unwrap().to_vec();
        path_members
            .iter_mut()
            .find(|(name, _)| name == "target")
            .unwrap()
            .1 = CanonicalJson::string("");
        path.1 = CanonicalJson::object_of_distinct_members(path_members);
        let invalid_target = CanonicalJson::object_of_distinct_members(members.clone());
        assert!(TerminalOccurrenceRecord::decode(&invalid_target.to_canonical_bytes()).is_err());

        members.push(member(
            "cohort",
            CanonicalJson::string(record_id(RecordKind::Capture).to_string()),
        ));
        let wrong_cohort = CanonicalJson::object_of_distinct_members(members);
        assert!(TerminalOccurrenceRecord::decode(&wrong_cohort.to_canonical_bytes()).is_err());
    }

    #[test]
    fn empty_route_closure_round_trips_as_a_terminal_path() {
        let decision = record_id(RecordKind::RouteDecision);
        let record = TerminalOccurrenceRecord::new(
            record_id(RecordKind::TerminalOccurrence),
            &continuation(),
            TerminalOccurrencePath::ClosedRoute { decision },
            TerminalOccurrenceCause::ClosedRoute { decision },
            None,
            None,
            TerminalOccurrenceCategory::Success,
        )
        .unwrap();
        assert_eq!(
            TerminalOccurrenceRecord::decode(&record.to_canonical_bytes()).unwrap(),
            record
        );
        assert_eq!(record.path().token(), decision);
    }

    #[test]
    fn all_closed_leaf_categories_have_only_their_own_causes() {
        let continuation = continuation();
        let blocked_path = record_id(RecordKind::EdgeObligation);
        let leaves = [
            (
                TerminalOccurrencePath::Joined {
                    decision: record_id(RecordKind::JoinDecision),
                },
                TerminalOccurrenceCause::ResolvedActivation {
                    activation: record_id(RecordKind::Activation),
                    resolution: record_id(RecordKind::ActivationResolution),
                },
                TerminalOccurrenceCategory::Success,
            ),
            (
                TerminalOccurrencePath::Obligation {
                    obligation: record_id(RecordKind::EdgeObligation),
                },
                TerminalOccurrenceCause::FailedActivation {
                    activation: record_id(RecordKind::Activation),
                    disposition: record_id(RecordKind::TerminalDisposition),
                },
                TerminalOccurrenceCategory::Failure,
            ),
            (
                TerminalOccurrencePath::Obligation {
                    obligation: record_id(RecordKind::EdgeObligation),
                },
                TerminalOccurrenceCause::ExhaustedRoute {
                    decision: record_id(RecordKind::RouteDecision),
                },
                TerminalOccurrenceCategory::Exhausted,
            ),
            (
                TerminalOccurrencePath::Obligation {
                    obligation: blocked_path,
                },
                TerminalOccurrenceCause::BlockedJoin {
                    decision: record_id(RecordKind::JoinDecision),
                    blocked_path,
                },
                TerminalOccurrenceCategory::Blocked,
            ),
        ];
        for (path, cause, category) in leaves {
            let leaf = TerminalOccurrenceRecord::new(
                record_id(RecordKind::TerminalOccurrence),
                &continuation,
                path,
                cause,
                None,
                None,
                category,
            )
            .unwrap();
            assert_eq!(
                TerminalOccurrenceRecord::decode(&leaf.to_canonical_bytes()).unwrap(),
                leaf
            );
        }

        assert!(
            TerminalOccurrenceRecord::new(
                record_id(RecordKind::TerminalOccurrence),
                &continuation,
                TerminalOccurrencePath::Obligation {
                    obligation: record_id(RecordKind::EdgeObligation),
                },
                TerminalOccurrenceCause::ResolvedActivation {
                    activation: record_id(RecordKind::Activation),
                    resolution: record_id(RecordKind::ActivationResolution),
                },
                None,
                None,
                TerminalOccurrenceCategory::Failure,
            )
            .is_err()
        );
    }

    #[test]
    fn ambiguous_and_cross_path_shapes_are_not_terminal_occurrences() {
        let record = success_fixture();
        let ambiguous = String::from_utf8(record.to_canonical_bytes())
            .unwrap()
            .replace("success", "ambiguous");
        assert!(TerminalOccurrenceRecord::decode(ambiguous.as_bytes()).is_err());

        let continuation = continuation();
        let blocked_path = record_id(RecordKind::EdgeObligation);
        assert!(
            TerminalOccurrenceRecord::new(
                record_id(RecordKind::TerminalOccurrence),
                &continuation,
                TerminalOccurrencePath::Joined {
                    decision: record_id(RecordKind::JoinDecision),
                },
                TerminalOccurrenceCause::BlockedJoin {
                    decision: record_id(RecordKind::JoinDecision),
                    blocked_path,
                },
                None,
                None,
                TerminalOccurrenceCategory::Blocked,
            )
            .is_err()
        );

        assert!(
            TerminalOccurrenceRecord::new(
                record_id(RecordKind::TerminalOccurrence),
                &continuation,
                TerminalOccurrencePath::Obligation {
                    obligation: record_id(RecordKind::EdgeObligation),
                },
                TerminalOccurrenceCause::BlockedJoin {
                    decision: record_id(RecordKind::JoinDecision),
                    blocked_path,
                },
                None,
                None,
                TerminalOccurrenceCategory::Blocked,
            )
            .is_err()
        );

        let requested = record_id(RecordKind::RouteDecision);
        assert!(
            TerminalOccurrenceRecord::new(
                record_id(RecordKind::TerminalOccurrence),
                &continuation,
                TerminalOccurrencePath::RequestedEdge {
                    decision: requested,
                    target: Name::new("retry").unwrap(),
                },
                TerminalOccurrenceCause::ExhaustedRoute {
                    decision: record_id(RecordKind::RouteDecision),
                },
                None,
                None,
                TerminalOccurrenceCategory::Exhausted,
            )
            .is_err()
        );
        assert!(
            TerminalOccurrenceRecord::new(
                record_id(RecordKind::TerminalOccurrence),
                &continuation,
                TerminalOccurrencePath::ClosedRoute {
                    decision: requested,
                },
                TerminalOccurrenceCause::ClosedRoute {
                    decision: record_id(RecordKind::RouteDecision),
                },
                None,
                None,
                TerminalOccurrenceCategory::Success,
            )
            .is_err()
        );
    }

    #[test]
    fn decoder_and_constructor_refuse_unregistered_occurrence_shapes() {
        let record = success_fixture();
        let encoded = record.to_canonical_bytes();

        let unknown_path = replace_nested_member(
            &encoded,
            "path",
            "kind",
            CanonicalJson::string("future_path"),
        );
        assert!(TerminalOccurrenceRecord::decode(&unknown_path).is_err());

        let unknown_cause = replace_nested_member(
            &encoded,
            "cause",
            "kind",
            CanonicalJson::string("ambiguous"),
        );
        assert!(TerminalOccurrenceRecord::decode(&unknown_cause).is_err());

        let wrong_continuation_family = replace_root_member(
            &encoded,
            "continuation",
            CanonicalJson::string(record_id(RecordKind::Capture).to_string()),
        );
        assert!(TerminalOccurrenceRecord::decode(&wrong_continuation_family).is_err());

        let noncanonical = [encoded.as_slice(), b" "].concat();
        assert!(TerminalOccurrenceRecord::decode(&noncanonical).is_err());

        let error = TerminalOccurrenceRecord::new_at(
            record_id(RecordKind::Capture),
            &continuation(),
            record.path().clone(),
            record.cause(),
            record.visit(),
            record.cohort(),
            record.category(),
            record.observed_at(),
        )
        .expect_err("the body identity must name a TerminalOccurrence");
        assert!(error.to_string().contains("typed record identity"));

        let wrong_cohort = CanonicalJson::object_of_distinct_members(vec![
            member(
                "schema",
                CanonicalJson::integer(TerminalOccurrenceRecord::SCHEMA),
            ),
            member(
                "cohort",
                CanonicalJson::string(record_id(RecordKind::Capture).to_string()),
            ),
        ]);
        let error = BodyReader::of_record_schema(
            &wrong_cohort,
            TerminalOccurrenceRecord::SCHEMA,
            |reader| optional_typed_reference(reader, "cohort", RecordKind::RouteDecision),
        )
        .expect_err("optional typed references reject a different record family");
        assert!(error.to_string().contains("typed record identity"));
    }
}
