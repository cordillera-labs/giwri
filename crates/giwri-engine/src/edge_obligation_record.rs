//! One durable admission of a successor path selected by an initial entry set
//! or a settled route decision.

use crate::ExecutionContinuationRecord;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, current_timestamp, decode_timestamp, member,
    parsed, record_identity, timestamp_value,
};
use giwri_domain::{
    CanonicalJson, ContentDigest, DigestDomain, ObservationTimestamp, RecordId, RecordKind,
};
use giwri_grammar::{AccessMode, EnvironmentVariableName, Name, ViewPath};

/// The immutable fact that admitted one edge obligation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeObligationOrigin {
    /// An initially selected entry; it has no predecessor source Summon.
    InitialEntry { invocation_values: RecordId },
    /// A route decision admitted the selected source-to-target edge.
    RouteDecision { decision: RecordId },
}

/// A closed selector for one exact immutable value source used by an edge
/// binding. The selector names the authoritative record and declared field;
/// it does not copy a redundant scalar digest into this record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdgeBindingSourceReference {
    /// One effective invocation argument.
    InvocationArgument {
        invocation_values: RecordId,
        argument: Name,
    },
    /// One carry or engine-owned visit value in an exact cycle visit.
    VisitValue {
        visit: RecordId,
        value: VisitValueReference,
    },
    /// One resolved output slot.
    ActivationResolution { resolution: RecordId, slot: Name },
    /// The immutable tree supplied by project admission or explicit Capture.
    Capture { capture: RecordId },
    /// One retained candidate slot from the governing failed attempt.
    Evidence { waking_result: RecordId, slot: Name },
}

/// The exact member selected from a cycle visit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisitValueReference {
    Carry(Name),
    Number,
    MaxVisits,
}

/// The closed consumer-side destination vocabulary for an input binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdgeBindingDestination {
    View {
        target: ViewPath,
        access: AccessMode,
    },
    Environment(EnvironmentVariableName),
    Stdin,
}

/// One authored binding destination and its exact typed immutable source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeBindingReference {
    destination: EdgeBindingDestination,
    source: EdgeBindingSourceReference,
}

impl EdgeBindingReference {
    /// Associates an exact typed source selector with its binding destination.
    ///
    /// # Errors
    ///
    /// Returns an error when the source selector names the wrong record family.
    pub fn new(
        destination: EdgeBindingDestination,
        source: EdgeBindingSourceReference,
    ) -> Result<Self, RecordDecodeError> {
        // `ViewPath` has private representation and every constructor
        // enforces canonical absolute syntax. Re-validating its own spelling
        // here added a failure branch that cannot be reached through this API.
        validate_source(&source)?;
        Ok(Self {
            destination,
            source,
        })
    }

    #[must_use]
    pub const fn destination(&self) -> &EdgeBindingDestination {
        &self.destination
    }

    #[must_use]
    pub const fn source(&self) -> &EdgeBindingSourceReference {
        &self.source
    }
}

/// One immutable edge admission and the path token used to claim its target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeObligationRecord {
    id: RecordId,
    continuation: RecordId,
    origin: EdgeObligationOrigin,
    source: Option<Name>,
    target: Name,
    visit: Option<RecordId>,
    cohort: Option<RecordId>,
    bindings: Vec<EdgeBindingReference>,
    observed_at: ObservationTimestamp,
}

impl EdgeObligationRecord {
    /// Digest domain for canonical `EdgeObligation` bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::EdgeObligation;
    /// Closed family body schema.
    pub const SCHEMA: i32 = 1;

    /// Creates an obligation for a route-selected edge or initial selected
    /// entry. A route-created obligation retains its creating decision and may
    /// carry an inherited cohort or the new cohort opened by that decision.
    /// Initial selected entries have no source Summon and no fork cohort.
    ///
    /// # Errors
    ///
    /// Returns an error when the record identity, origin scope, or bindings
    /// do not match the immutable continuation and edge.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: RecordId,
        continuation: &ExecutionContinuationRecord,
        origin: EdgeObligationOrigin,
        source: Option<Name>,
        target: Name,
        visit: Option<RecordId>,
        cohort: Option<RecordId>,
        bindings: Vec<EdgeBindingReference>,
    ) -> Result<Self, RecordDecodeError> {
        Self::new_at(
            id,
            continuation,
            origin,
            source,
            target,
            visit,
            cohort,
            bindings,
            current_timestamp(),
        )
    }

    /// Creates an obligation at a supplied chronology observation.
    ///
    /// # Errors
    ///
    /// Returns an error when the record identity, origin scope, or bindings
    /// do not match the immutable continuation and edge.
    #[allow(clippy::too_many_arguments)]
    pub fn new_at(
        id: RecordId,
        continuation: &ExecutionContinuationRecord,
        origin: EdgeObligationOrigin,
        source: Option<Name>,
        target: Name,
        visit: Option<RecordId>,
        cohort: Option<RecordId>,
        bindings: Vec<EdgeBindingReference>,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        validate_identity(id)?;
        // `ExecutionContinuationRecord` has private, validated identity; its
        // accessor cannot produce a different record family.
        validate_scope(origin, source.as_ref(), visit, cohort)?;
        validate_bindings(&bindings)?;
        validate_binding_scope(&bindings, origin, visit)?;
        Ok(Self {
            id,
            continuation: continuation.id(),
            origin,
            source,
            target,
            visit,
            cohort,
            bindings,
            observed_at,
        })
    }

    /// This record's stable identity and path token.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The path token is the obligation identity itself, avoiding a second
    /// independently minted identifier for the same admitted edge.
    #[must_use]
    pub const fn path_token(&self) -> RecordId {
        self.id
    }

    /// The owning continuation.
    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    #[must_use]
    pub const fn origin(&self) -> EdgeObligationOrigin {
        self.origin
    }

    /// The source Summon for a routed edge; absent for initial admission.
    #[must_use]
    pub fn source(&self) -> Option<&Name> {
        self.source.as_ref()
    }

    #[must_use]
    pub const fn target(&self) -> &Name {
        &self.target
    }

    #[must_use]
    pub const fn visit(&self) -> Option<RecordId> {
        self.visit
    }

    /// The fork decision carried by this path, when it is inside a cohort.
    #[must_use]
    pub const fn cohort(&self) -> Option<RecordId> {
        self.cohort
    }

    #[must_use]
    pub fn bindings(&self) -> &[EdgeBindingReference] {
        &self.bindings
    }

    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
        self.observed_at
    }

    /// Canonical closed V1 body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member(
                "bindings",
                CanonicalJson::array(self.bindings.iter().map(binding_value)),
            ),
            member(
                "continuation",
                CanonicalJson::string(self.continuation.to_string()),
            ),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("observed_at", timestamp_value(self.observed_at)),
            member("target", CanonicalJson::string(self.target.as_str())),
        ];
        match self.origin {
            EdgeObligationOrigin::InitialEntry { invocation_values } => {
                members.push(member("initial_entry", id_value(invocation_values)));
            }
            EdgeObligationOrigin::RouteDecision { decision } => {
                members.push(member("route_decision", id_value(decision)));
            }
        }
        if let Some(source) = &self.source {
            members.push(member("source", CanonicalJson::string(source.as_str())));
        }
        if let Some(visit) = self.visit {
            members.push(member("visit", id_value(visit)));
        }
        if let Some(cohort) = self.cohort {
            members.push(member("cohort", id_value(cohort)));
        }
        body_with_schema(Self::SCHEMA, members)
    }

    /// Decodes one canonical, closed `EdgeObligation` V1 body.
    ///
    /// # Errors
    ///
    /// Returns an error for noncanonical bytes, unknown members or schemas,
    /// invalid references, or inconsistent binding scope.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&value, Self::SCHEMA, |reader| {
            let id = record_identity(reader, RecordKind::EdgeObligation)?;
            let continuation =
                typed_reference(reader, "continuation", RecordKind::ExecutionContinuation)?;
            let origin = match (
                reader.optional_member("initial_entry"),
                reader.optional_member("route_decision"),
            ) {
                (Some(_), None) => EdgeObligationOrigin::InitialEntry {
                    invocation_values: read_typed_id(
                        reader,
                        "initial_entry",
                        RecordKind::InvocationValues,
                    )?,
                },
                (None, Some(_)) => EdgeObligationOrigin::RouteDecision {
                    decision: read_typed_id(reader, "route_decision", RecordKind::RouteDecision)?,
                },
                _ => {
                    return Err(BodyReader::wrong_shape(
                        "origin",
                        "exactly one typed initial_entry or route_decision reference",
                    ));
                }
            };
            let source = reader
                .optional_text("source")?
                .map(|value| {
                    value.parse::<Name>().map_err(|_| {
                        BodyReader::wrong_shape("source", "a valid source Summon name")
                    })
                })
                .transpose()?;
            let target = reader.named("target", |value| value.parse::<Name>().ok())?;
            let visit = optional_typed_reference(reader, "visit", RecordKind::LoopVisit)?;
            let cohort = optional_typed_reference(reader, "cohort", RecordKind::RouteDecision)?;
            let bindings = reader
                .array("bindings")?
                .iter()
                .map(|item| BodyReader::item("bindings", item, decode_binding))
                .collect::<Result<Vec<_>, _>>()?;
            let observed_at = reader.object("observed_at", decode_timestamp)?;
            Ok(Self {
                id,
                continuation,
                origin,
                source,
                target,
                visit,
                cohort,
                bindings,
                observed_at,
            })
        })?;
        validate_identity(record.id)?;
        validate_scope(
            record.origin,
            record.source.as_ref(),
            record.visit,
            record.cohort,
        )?;
        validate_bindings(&record.bindings)?;
        validate_binding_scope(&record.bindings, record.origin, record.visit)?;
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "edge_obligation",
                "canonical V1 bytes",
            ));
        }
        Ok(record)
    }

    /// This record references immutable source observations, not copied CAS
    /// payload digests. Payload reachability follows those typed records.
    pub fn content_references(&self) -> impl Iterator<Item = ContentDigest> {
        std::iter::empty()
    }
}

fn validate_identity(id: RecordId) -> Result<(), RecordDecodeError> {
    if id.kind() == RecordKind::EdgeObligation {
        Ok(())
    } else {
        Err(BodyReader::wrong_shape(
            "id",
            "an EdgeObligation record identity",
        ))
    }
}

fn validate_scope(
    origin: EdgeObligationOrigin,
    source: Option<&Name>,
    visit: Option<RecordId>,
    cohort: Option<RecordId>,
) -> Result<(), RecordDecodeError> {
    match origin {
        EdgeObligationOrigin::InitialEntry { invocation_values } => {
            if invocation_values.kind() != RecordKind::InvocationValues
                || source.is_some()
                || cohort.is_some()
            {
                return Err(BodyReader::wrong_shape(
                    "origin",
                    "an initial entry with typed InvocationValues, no source Summon, and no cohort",
                ));
            }
        }
        EdgeObligationOrigin::RouteDecision { decision } => {
            if decision.kind() != RecordKind::RouteDecision || source.is_none() {
                return Err(BodyReader::wrong_shape(
                    "origin/cohort",
                    "a routed edge whose source is present and whose optional cohort is a RouteDecision",
                ));
            }
        }
    }
    if visit.is_some_and(|id| id.kind() != RecordKind::LoopVisit) {
        return Err(BodyReader::wrong_shape(
            "visit",
            "a LoopVisit record identity",
        ));
    }
    if cohort.is_some_and(|id| id.kind() != RecordKind::RouteDecision) {
        return Err(BodyReader::wrong_shape(
            "cohort",
            "a RouteDecision record identity",
        ));
    }
    Ok(())
}

fn validate_bindings(bindings: &[EdgeBindingReference]) -> Result<(), RecordDecodeError> {
    if bindings
        .windows(2)
        .any(|pair| destination_key(&pair[0].destination) >= destination_key(&pair[1].destination))
    {
        return Err(BodyReader::wrong_shape(
            "bindings",
            "strictly sorted unique binding destinations",
        ));
    }
    for binding in bindings {
        validate_source(&binding.source)?;
    }
    Ok(())
}

fn validate_binding_scope(
    bindings: &[EdgeBindingReference],
    origin: EdgeObligationOrigin,
    visit: Option<RecordId>,
) -> Result<(), RecordDecodeError> {
    for binding in bindings {
        match &binding.source {
            EdgeBindingSourceReference::InvocationArgument {
                invocation_values, ..
            } => validate_invocation_binding_scope(*invocation_values, origin)?,
            EdgeBindingSourceReference::VisitValue {
                visit: source_visit,
                ..
            } if Some(*source_visit) != visit => {
                return Err(BodyReader::wrong_shape(
                    "bindings.source.visit",
                    "the exact LoopVisit that scopes this obligation",
                ));
            }
            EdgeBindingSourceReference::VisitValue { .. }
            | EdgeBindingSourceReference::ActivationResolution { .. }
            | EdgeBindingSourceReference::Capture { .. }
            | EdgeBindingSourceReference::Evidence { .. } => {}
        }
    }
    Ok(())
}

fn validate_invocation_binding_scope(
    source: RecordId,
    origin: EdgeObligationOrigin,
) -> Result<(), RecordDecodeError> {
    match origin {
        EdgeObligationOrigin::InitialEntry { invocation_values } => (source == invocation_values)
            .then_some(())
            .ok_or_else(wrong_invocation_binding_scope),
        EdgeObligationOrigin::RouteDecision { .. } => Ok(()),
    }
}

const INVOCATION_BINDING_SCOPE_EXPECTATION: &str =
    "the InvocationValues record pinned by initial entry admission";

fn wrong_invocation_binding_scope() -> RecordDecodeError {
    BodyReader::wrong_shape(
        "bindings.source.invocation_values",
        INVOCATION_BINDING_SCOPE_EXPECTATION,
    )
}

fn validate_source(source: &EdgeBindingSourceReference) -> Result<(), RecordDecodeError> {
    let valid = match source {
        EdgeBindingSourceReference::InvocationArgument {
            invocation_values, ..
        } => invocation_values.kind() == RecordKind::InvocationValues,
        EdgeBindingSourceReference::VisitValue { visit, .. } => {
            visit.kind() == RecordKind::LoopVisit
        }
        EdgeBindingSourceReference::ActivationResolution { resolution, .. } => {
            resolution.kind() == RecordKind::ActivationResolution
        }
        EdgeBindingSourceReference::Capture { capture } => capture.kind() == RecordKind::Capture,
        EdgeBindingSourceReference::Evidence { waking_result, .. } => {
            waking_result.kind() == RecordKind::WakingResult
        }
    };
    if valid {
        Ok(())
    } else {
        Err(BodyReader::wrong_shape(
            "bindings.source",
            "a source selector with the exact authoritative record family",
        ))
    }
}

fn id_value(id: RecordId) -> CanonicalJson {
    CanonicalJson::string(id.to_string())
}

fn destination_key(destination: &EdgeBindingDestination) -> String {
    match destination {
        EdgeBindingDestination::View { target, .. } => format!("view:{}", target.as_node()),
        EdgeBindingDestination::Environment(name) => format!("env:{name}"),
        EdgeBindingDestination::Stdin => "stdin".to_owned(),
    }
}

fn destination_value(destination: &EdgeBindingDestination) -> CanonicalJson {
    let members = match destination {
        EdgeBindingDestination::View { target, access } => vec![
            member("access", CanonicalJson::string(access.keyword())),
            member("kind", CanonicalJson::string("view")),
            member("target", CanonicalJson::string(target.as_node())),
        ],
        EdgeBindingDestination::Environment(name) => vec![
            member("kind", CanonicalJson::string("environment")),
            member("name", CanonicalJson::string(name.as_str())),
        ],
        EdgeBindingDestination::Stdin => {
            vec![member("kind", CanonicalJson::string("stdin"))]
        }
    };
    CanonicalJson::object_of_distinct_members(members)
}

fn decode_destination(
    reader: &BodyReader<'_>,
) -> Result<EdgeBindingDestination, RecordDecodeError> {
    match reader.text("kind")? {
        "view" => Ok(EdgeBindingDestination::View {
            target: reader.named("target", |value| ViewPath::new(value).ok())?,
            access: reader.named("access", AccessMode::of_keyword)?,
        }),
        "environment" => Ok(EdgeBindingDestination::Environment(
            reader.named("name", |value| {
                EnvironmentVariableName::new(value.to_owned()).ok()
            })?,
        )),
        "stdin" => Ok(EdgeBindingDestination::Stdin),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "destination.kind".to_owned(),
            value: value.to_owned(),
        }),
    }
}

fn binding_value(binding: &EdgeBindingReference) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        (
            "destination".to_owned(),
            destination_value(&binding.destination),
        ),
        ("source".to_owned(), source_value(&binding.source)),
    ])
}

fn source_value(source: &EdgeBindingSourceReference) -> CanonicalJson {
    let members = match source {
        EdgeBindingSourceReference::InvocationArgument {
            invocation_values,
            argument,
        } => vec![
            member("argument", CanonicalJson::string(argument.as_str())),
            member("invocation_values", id_value(*invocation_values)),
            member("kind", CanonicalJson::string("invocation")),
        ],
        EdgeBindingSourceReference::VisitValue { visit, value } => {
            let (kind, name) = match value {
                VisitValueReference::Carry(name) => ("carry", Some(name)),
                VisitValueReference::Number => ("number", None),
                VisitValueReference::MaxVisits => ("max_visits", None),
            };
            let mut members = vec![
                member("kind", CanonicalJson::string("visit")),
                member("visit", id_value(*visit)),
                member("value", CanonicalJson::string(kind)),
            ];
            if let Some(name) = name {
                members.push(member("name", CanonicalJson::string(name.as_str())));
            }
            members
        }
        EdgeBindingSourceReference::ActivationResolution { resolution, slot } => vec![
            member("kind", CanonicalJson::string("resolution")),
            member("resolution", id_value(*resolution)),
            member("slot", CanonicalJson::string(slot.as_str())),
        ],
        EdgeBindingSourceReference::Capture { capture } => vec![
            member("capture", id_value(*capture)),
            member("kind", CanonicalJson::string("capture")),
        ],
        EdgeBindingSourceReference::Evidence {
            waking_result,
            slot,
        } => vec![
            member("kind", CanonicalJson::string("evidence")),
            member("slot", CanonicalJson::string(slot.as_str())),
            member("waking_result", id_value(*waking_result)),
        ],
    };
    CanonicalJson::object_of_distinct_members(members)
}

fn decode_binding(reader: &BodyReader<'_>) -> Result<EdgeBindingReference, RecordDecodeError> {
    let destination = reader.object("destination", decode_destination)?;
    let source = reader.object("source", decode_source)?;
    EdgeBindingReference::new(destination, source)
}

fn decode_source(reader: &BodyReader<'_>) -> Result<EdgeBindingSourceReference, RecordDecodeError> {
    match reader.text("kind")? {
        "invocation" => Ok(EdgeBindingSourceReference::InvocationArgument {
            invocation_values: typed_reference(
                reader,
                "invocation_values",
                RecordKind::InvocationValues,
            )?,
            argument: reader.named("argument", |value| value.parse::<Name>().ok())?,
        }),
        "visit" => {
            let visit = typed_reference(reader, "visit", RecordKind::LoopVisit)?;
            let value = match reader.text("value")? {
                "carry" => VisitValueReference::Carry(
                    reader.named("name", |value| value.parse::<Name>().ok())?,
                ),
                "number" => VisitValueReference::Number,
                "max_visits" => VisitValueReference::MaxVisits,
                value => {
                    return Err(RecordDecodeError::UnreadableValue {
                        member: "value".to_owned(),
                        value: value.to_owned(),
                    });
                }
            };
            Ok(EdgeBindingSourceReference::VisitValue { visit, value })
        }
        "resolution" => Ok(EdgeBindingSourceReference::ActivationResolution {
            resolution: typed_reference(reader, "resolution", RecordKind::ActivationResolution)?,
            slot: reader.named("slot", |value| value.parse::<Name>().ok())?,
        }),
        "capture" => Ok(EdgeBindingSourceReference::Capture {
            capture: typed_reference(reader, "capture", RecordKind::Capture)?,
        }),
        "evidence" => Ok(EdgeBindingSourceReference::Evidence {
            waking_result: typed_reference(reader, "waking_result", RecordKind::WakingResult)?,
            slot: reader.named("slot", |value| value.parse::<Name>().ok())?,
        }),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "source.kind".to_owned(),
            value: value.to_owned(),
        }),
    }
}

fn typed_reference(
    reader: &BodyReader<'_>,
    field: &str,
    kind: RecordKind,
) -> Result<RecordId, RecordDecodeError> {
    read_typed_id(reader, field, kind)
}

fn read_typed_id(
    reader: &BodyReader<'_>,
    field: &str,
    kind: RecordKind,
) -> Result<RecordId, RecordDecodeError> {
    let id = reader.named(field, |value| value.parse::<RecordId>().ok())?;
    if id.kind() == kind {
        Ok(id)
    } else {
        Err(BodyReader::wrong_shape(
            field,
            "a typed reference to the required record family",
        ))
    }
}

fn optional_typed_reference(
    reader: &BodyReader<'_>,
    field: &str,
    kind: RecordKind,
) -> Result<Option<RecordId>, RecordDecodeError> {
    match reader.optional_member(field) {
        None => Ok(None),
        Some(_) => read_typed_id(reader, field, kind).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ExecutionContinuationRecord, GraphInstanceRecord, GraphInstanceSource};
    use giwri_domain::{ClockQuality, ObservationTimestamp};
    use std::path::PathBuf;

    fn name(value: &str) -> Name {
        value.parse().unwrap()
    }

    fn continuation() -> ExecutionContinuationRecord {
        let instance = GraphInstanceRecord::new(
            RecordId::generate(RecordKind::GraphInstance),
            ContentDigest::compute(DigestDomain::DefinitionText, b"definition"),
            ContentDigest::compute(DigestDomain::NormalizedDefinition, b"normalized"),
            None,
            None,
            ContentDigest::compute(DigestDomain::ElaboratedGraph, b"graph"),
            ContentDigest::compute(DigestDomain::EffectiveConfiguration, b"configuration"),
            RecordId::generate(RecordKind::Capture),
            ContentDigest::compute(DigestDomain::Tree, b"tree"),
            GraphInstanceSource::ExternalLocalPath(PathBuf::from("/outside/ritual")),
            ObservationTimestamp::new(1_759_500_000_001, ClockQuality::Unknown),
            "test",
            "0.1",
            None,
        )
        .unwrap();
        ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .unwrap()
    }

    fn replace_body_member(bytes: &[u8], name: &str, replacement: CanonicalJson) -> Vec<u8> {
        let body = CanonicalJson::parse(bytes).unwrap();
        let mut members = body.members().unwrap().to_vec();
        if let Some((_, value)) = members.iter_mut().find(|(member, _)| member == name) {
            *value = replacement;
        } else {
            members.push((name.to_owned(), replacement));
        }
        CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
    }

    #[test]
    fn initial_entry_round_trips_with_no_fabricated_source_edge() {
        let continuation = continuation();
        let obligation = EdgeObligationRecord::new(
            RecordId::generate(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::InitialEntry {
                invocation_values: RecordId::generate(RecordKind::InvocationValues),
            },
            None,
            name("start"),
            None,
            None,
            vec![],
        )
        .unwrap();
        assert_eq!(obligation.id().kind(), RecordKind::EdgeObligation);
        assert_eq!(obligation.source(), None);
        assert_eq!(obligation.path_token(), obligation.id());
        assert_eq!(obligation.continuation(), continuation.id());
        assert!(matches!(
            obligation.origin(),
            EdgeObligationOrigin::InitialEntry { invocation_values }
                if invocation_values.kind() == RecordKind::InvocationValues
        ));
        assert_eq!(obligation.target().as_str(), "start");
        assert_eq!(obligation.visit(), None);
        assert_eq!(obligation.cohort(), None);
        assert_eq!(obligation.bindings(), []);
        assert!(obligation.observed_at().utc_ms() > 0);
        assert_eq!(
            EdgeObligationRecord::decode(&obligation.to_canonical_bytes()).unwrap(),
            obligation
        );
        assert_eq!(obligation.content_references().count(), 0);

        let canonical = CanonicalJson::parse(&obligation.to_canonical_bytes()).unwrap();
        let mut members = canonical.members().unwrap().to_vec();
        members.push(("unexpected".to_owned(), CanonicalJson::boolean(true)));
        let open_body = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        assert!(EdgeObligationRecord::decode(&open_body).is_err());
    }

    #[test]
    fn route_edge_round_trips_sorted_typed_source_selectors_and_cohort() {
        let continuation = continuation();
        let decision = RecordId::generate(RecordKind::RouteDecision);
        let inherited_cohort = RecordId::generate(RecordKind::RouteDecision);
        let scoped_visit = RecordId::generate(RecordKind::LoopVisit);
        let bindings = vec![
            EdgeBindingReference::new(
                EdgeBindingDestination::Environment(
                    EnvironmentVariableName::new("ROUND".to_owned()).unwrap(),
                ),
                EdgeBindingSourceReference::VisitValue {
                    visit: scoped_visit,
                    value: VisitValueReference::Number,
                },
            )
            .unwrap(),
            EdgeBindingReference::new(
                EdgeBindingDestination::View {
                    target: ViewPath::new("/in/plan").unwrap(),
                    access: AccessMode::Read,
                },
                EdgeBindingSourceReference::ActivationResolution {
                    resolution: RecordId::generate(RecordKind::ActivationResolution),
                    slot: name("plan"),
                },
            )
            .unwrap(),
        ];
        let obligation = EdgeObligationRecord::new(
            RecordId::generate(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::RouteDecision { decision },
            Some(name("review")),
            name("fold"),
            Some(scoped_visit),
            Some(inherited_cohort),
            bindings,
        )
        .unwrap();
        let decoded = EdgeObligationRecord::decode(&obligation.to_canonical_bytes()).unwrap();
        assert_eq!(decoded, obligation);
        assert_eq!(decoded.cohort(), Some(inherited_cohort));
        assert_eq!(decoded.id().kind(), RecordKind::EdgeObligation);
        assert_eq!(decoded.path_token(), decoded.id());
        assert_eq!(decoded.continuation(), continuation.id());
        assert_eq!(decoded.source(), Some(&name("review")));
        assert_eq!(decoded.target(), &name("fold"));
        assert_eq!(decoded.visit(), Some(scoped_visit));
        assert_eq!(
            decoded.origin(),
            EdgeObligationOrigin::RouteDecision { decision }
        );
        assert_eq!(decoded.bindings().len(), 2);
        assert!(decoded.observed_at().utc_ms() > 0);
        assert!(matches!(
            decoded.bindings()[0].destination(),
            EdgeBindingDestination::Environment(name) if name.as_str() == "ROUND"
        ));
        assert!(matches!(
            decoded.bindings()[0].source(),
            EdgeBindingSourceReference::VisitValue {
                value: VisitValueReference::Number,
                ..
            }
        ));
        assert!(matches!(
            decoded.bindings()[1].destination(),
            EdgeBindingDestination::View { target, access: AccessMode::Read }
                if target.as_node() == "/in/plan"
        ));
        assert!(matches!(
            decoded.bindings()[1].source(),
            EdgeBindingSourceReference::ActivationResolution { slot, .. }
                if slot.as_str() == "plan"
        ));
        assert_eq!(EdgeObligationRecord::DOMAIN, DigestDomain::EdgeObligation);
    }

    #[test]
    fn rejects_inconsistent_origin_scope_and_wrong_reference_families() {
        let continuation = continuation();
        let decision = RecordId::generate(RecordKind::RouteDecision);
        assert!(
            EdgeObligationRecord::new(
                RecordId::generate(RecordKind::EdgeObligation),
                &continuation,
                EdgeObligationOrigin::RouteDecision { decision },
                Some(name("review")),
                name("next"),
                None,
                Some(RecordId::generate(RecordKind::InvocationValues)),
                vec![],
            )
            .is_err()
        );
        assert!(
            EdgeObligationRecord::new(
                RecordId::generate(RecordKind::EdgeObligation),
                &continuation,
                EdgeObligationOrigin::InitialEntry {
                    invocation_values: decision
                },
                None,
                name("start"),
                None,
                None,
                vec![],
            )
            .is_err()
        );
        assert!(
            EdgeBindingReference::new(
                EdgeBindingDestination::View {
                    target: ViewPath::new("/in/x").unwrap(),
                    access: AccessMode::Read,
                },
                EdgeBindingSourceReference::InvocationArgument {
                    invocation_values: decision,
                    argument: name("arg"),
                }
            )
            .is_err()
        );
    }

    #[test]
    fn binding_codec_covers_all_closed_destinations_and_source_selectors() {
        let visit = RecordId::generate(RecordKind::LoopVisit);
        let bindings = [
            EdgeBindingReference::new(
                EdgeBindingDestination::Environment(
                    EnvironmentVariableName::new("TIER".to_owned()).unwrap(),
                ),
                EdgeBindingSourceReference::InvocationArgument {
                    invocation_values: RecordId::generate(RecordKind::InvocationValues),
                    argument: name("tier"),
                },
            )
            .unwrap(),
            EdgeBindingReference::new(
                EdgeBindingDestination::View {
                    target: ViewPath::new("/in/plan").unwrap(),
                    access: AccessMode::Read,
                },
                EdgeBindingSourceReference::VisitValue {
                    visit,
                    value: VisitValueReference::Carry(name("plan")),
                },
            )
            .unwrap(),
            EdgeBindingReference::new(
                EdgeBindingDestination::Stdin,
                EdgeBindingSourceReference::VisitValue {
                    visit,
                    value: VisitValueReference::Number,
                },
            )
            .unwrap(),
            EdgeBindingReference::new(
                EdgeBindingDestination::Environment(
                    EnvironmentVariableName::new("MAX".to_owned()).unwrap(),
                ),
                EdgeBindingSourceReference::VisitValue {
                    visit,
                    value: VisitValueReference::MaxVisits,
                },
            )
            .unwrap(),
            EdgeBindingReference::new(
                EdgeBindingDestination::View {
                    target: ViewPath::new("/in/resolved").unwrap(),
                    access: AccessMode::Read,
                },
                EdgeBindingSourceReference::ActivationResolution {
                    resolution: RecordId::generate(RecordKind::ActivationResolution),
                    slot: name("plan"),
                },
            )
            .unwrap(),
            EdgeBindingReference::new(
                EdgeBindingDestination::Stdin,
                EdgeBindingSourceReference::Capture {
                    capture: RecordId::generate(RecordKind::Capture),
                },
            )
            .unwrap(),
            EdgeBindingReference::new(
                EdgeBindingDestination::Environment(
                    EnvironmentVariableName::new("EVIDENCE".to_owned()).unwrap(),
                ),
                EdgeBindingSourceReference::Evidence {
                    waking_result: RecordId::generate(RecordKind::WakingResult),
                    slot: name("stderr"),
                },
            )
            .unwrap(),
        ];
        for binding in bindings {
            let value = binding_value(&binding);
            let reader = BodyReader::test_item("binding", &value).unwrap();
            assert_eq!(decode_binding(&reader).unwrap(), binding);
        }

        let valid_environment = binding_value(
            &EdgeBindingReference::new(
                EdgeBindingDestination::Environment(
                    EnvironmentVariableName::new("TIER".to_owned()).unwrap(),
                ),
                EdgeBindingSourceReference::InvocationArgument {
                    invocation_values: RecordId::generate(RecordKind::InvocationValues),
                    argument: name("tier"),
                },
            )
            .unwrap(),
        )
        .to_canonical_bytes();
        let invalid_environment = String::from_utf8(valid_environment)
            .unwrap()
            .replace("TIER", "invalid-name")
            .into_bytes();
        let value = CanonicalJson::parse(&invalid_environment).unwrap();
        let reader = BodyReader::test_item("binding", &value).unwrap();
        assert!(decode_binding(&reader).is_err());
    }

    #[test]
    fn edge_scope_and_binding_validators_refuse_each_inconsistent_reference() {
        let invocation = RecordId::generate(RecordKind::InvocationValues);
        let decision = RecordId::generate(RecordKind::RouteDecision);
        let visit = RecordId::generate(RecordKind::LoopVisit);
        let initial = EdgeObligationOrigin::InitialEntry {
            invocation_values: invocation,
        };
        let routed = EdgeObligationOrigin::RouteDecision { decision };

        assert!(validate_invocation_binding_scope(invocation, initial).is_ok());
        assert!(validate_invocation_binding_scope(invocation, routed).is_ok());

        assert!(validate_identity(RecordId::generate(RecordKind::Capture)).is_err());
        for (origin, source, visit, cohort) in [
            (
                EdgeObligationOrigin::InitialEntry {
                    invocation_values: decision,
                },
                None,
                None,
                None,
            ),
            (initial, Some(&name("source")), None, None),
            (initial, None, None, Some(decision)),
            (routed, None, None, None),
            (routed, Some(&name("source")), Some(invocation), None),
            (routed, Some(&name("source")), None, Some(invocation)),
        ] {
            assert!(validate_scope(origin, source, visit, cohort).is_err());
        }
        assert!(validate_scope(routed, Some(&name("source")), Some(visit), Some(decision)).is_ok());

        let source = EdgeBindingSourceReference::InvocationArgument {
            invocation_values: RecordId::generate(RecordKind::InvocationValues),
            argument: name("tier"),
        };
        let duplicate = EdgeBindingReference::new(
            EdgeBindingDestination::Environment(
                EnvironmentVariableName::new("TIER".to_owned()).unwrap(),
            ),
            source.clone(),
        )
        .unwrap();
        assert!(validate_bindings(&[duplicate.clone(), duplicate]).is_err());

        let mismatched_invocation = EdgeBindingReference::new(
            EdgeBindingDestination::Stdin,
            EdgeBindingSourceReference::InvocationArgument {
                invocation_values: RecordId::generate(RecordKind::InvocationValues),
                argument: name("tier"),
            },
        )
        .unwrap();
        assert!(validate_binding_scope(&[mismatched_invocation], initial, None).is_err());

        let mismatched_visit = EdgeBindingReference::new(
            EdgeBindingDestination::Stdin,
            EdgeBindingSourceReference::VisitValue {
                visit,
                value: VisitValueReference::Number,
            },
        )
        .unwrap();
        assert!(validate_binding_scope(&[mismatched_visit], routed, None).is_err());

        for source in [
            EdgeBindingSourceReference::InvocationArgument {
                invocation_values: decision,
                argument: name("tier"),
            },
            EdgeBindingSourceReference::VisitValue {
                visit: decision,
                value: VisitValueReference::Number,
            },
            EdgeBindingSourceReference::ActivationResolution {
                resolution: decision,
                slot: name("plan"),
            },
            EdgeBindingSourceReference::Capture { capture: decision },
            EdgeBindingSourceReference::Evidence {
                waking_result: decision,
                slot: name("stderr"),
            },
        ] {
            assert!(EdgeBindingReference::new(EdgeBindingDestination::Stdin, source,).is_err());
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one canonical edge fixture is mutated across the decoder's distinct origin and reference refusal paths"
    )]
    fn edge_decoder_refuses_unknown_shapes_and_noncanonical_origin_bytes() {
        let continuation = continuation();
        let record = EdgeObligationRecord::new(
            RecordId::generate(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::InitialEntry {
                invocation_values: RecordId::generate(RecordKind::InvocationValues),
            },
            None,
            name("start"),
            None,
            None,
            Vec::new(),
        )
        .unwrap();

        let mut noncanonical = record.to_canonical_bytes();
        noncanonical.push(b' ');
        assert!(matches!(
            EdgeObligationRecord::decode(&noncanonical),
            Err(RecordDecodeError::UnexpectedShape { member, .. })
                if member == "edge_obligation"
        ));

        let mut members = CanonicalJson::parse(&record.to_canonical_bytes())
            .unwrap()
            .members()
            .unwrap()
            .to_vec();
        members.retain(|(member, _)| member != "initial_entry");
        let missing_origin =
            CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        assert!(matches!(
            EdgeObligationRecord::decode(&missing_origin),
            Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "origin"
        ));

        let unknown_destination = CanonicalJson::object_of_distinct_members(vec![member(
            "kind",
            CanonicalJson::string("future_destination"),
        )]);
        let reader = BodyReader::test_item("destination", &unknown_destination).unwrap();
        assert!(matches!(
            decode_destination(&reader),
            Err(RecordDecodeError::UnreadableValue { member, value })
                if member == "destination.kind" && value == "future_destination"
        ));

        let unknown_source = CanonicalJson::object_of_distinct_members(vec![member(
            "kind",
            CanonicalJson::string("future_source"),
        )]);
        let reader = BodyReader::test_item("source", &unknown_source).unwrap();
        assert!(matches!(
            decode_source(&reader),
            Err(RecordDecodeError::UnreadableValue { member, value })
                if member == "source.kind" && value == "future_source"
        ));

        let unknown_visit_value = CanonicalJson::object_of_distinct_members(vec![
            member(
                "visit",
                CanonicalJson::string(RecordId::generate(RecordKind::LoopVisit).to_string()),
            ),
            member("kind", CanonicalJson::string("visit")),
            member("value", CanonicalJson::string("future_value")),
        ]);
        let reader = BodyReader::test_item("source", &unknown_visit_value).unwrap();
        assert!(matches!(
            decode_source(&reader),
            Err(RecordDecodeError::UnreadableValue { member, value })
                if member == "value" && value == "future_value"
        ));

        let bad_initial_reference = replace_body_member(
            &record.to_canonical_bytes(),
            "initial_entry",
            CanonicalJson::string(RecordId::generate(RecordKind::Capture).to_string()),
        );
        assert!(matches!(
            EdgeObligationRecord::decode(&bad_initial_reference),
            Err(RecordDecodeError::UnexpectedShape { member, .. })
                if member == "initial_entry"
        ));

        let invalid_source_name = replace_body_member(
            &record.to_canonical_bytes(),
            "source",
            CanonicalJson::string("not a valid name"),
        );
        assert!(matches!(
            EdgeObligationRecord::decode(&invalid_source_name),
            Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "source"
        ));

        let admitted_source = replace_body_member(
            &record.to_canonical_bytes(),
            "source",
            CanonicalJson::string("producer"),
        );
        assert!(matches!(
            EdgeObligationRecord::decode(&admitted_source),
            Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "origin"
        ));

        let ambiguous_origin = {
            let mut body = CanonicalJson::parse(&record.to_canonical_bytes())
                .unwrap()
                .members()
                .unwrap()
                .to_vec();
            body.push((
                "route_decision".to_owned(),
                CanonicalJson::string(RecordId::generate(RecordKind::RouteDecision).to_string()),
            ));
            CanonicalJson::object_of_distinct_members(body).to_canonical_bytes()
        };
        assert!(matches!(
            EdgeObligationRecord::decode(&ambiguous_origin),
            Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "origin"
        ));

        let invalid_invocation_source = CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("invocation")),
            member(
                "invocation_values",
                CanonicalJson::string(RecordId::generate(RecordKind::Capture).to_string()),
            ),
            member("argument", CanonicalJson::string("tier")),
        ]);
        let reader = BodyReader::test_item("source", &invalid_invocation_source).unwrap();
        assert!(matches!(
            decode_source(&reader),
            Err(RecordDecodeError::UnexpectedShape { member, .. })
                if member == "invocation_values"
        ));
    }

    #[test]
    fn stdin_destination_has_a_stable_sorting_key() {
        let first = EdgeBindingReference::new(
            EdgeBindingDestination::Environment(
                EnvironmentVariableName::new("FIRST".to_owned()).unwrap(),
            ),
            EdgeBindingSourceReference::Capture {
                capture: RecordId::generate(RecordKind::Capture),
            },
        )
        .unwrap();
        let stdin = EdgeBindingReference::new(
            EdgeBindingDestination::Stdin,
            EdgeBindingSourceReference::Capture {
                capture: RecordId::generate(RecordKind::Capture),
            },
        )
        .unwrap();
        assert!(validate_bindings(&[first, stdin]).is_ok());
    }
}
