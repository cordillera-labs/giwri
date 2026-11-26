//! The independently timestamped fact for one entry into a bounded cycle.
//!
//! A visit is an observation with its own `UUIDv7` identity. Its ordinal is
//! explicit data, never reconstructed from that UUID or its timestamp. The
//! body records both the exact immutable value references visible at this
//! entry and the provenance that supplied each value.

use crate::record_encoding::typed_references::{typed_reference, validate_record_kind};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, current_timestamp, decode_timestamp, member,
    parsed, record_identity, timestamp_value,
};
use crate::{ExecutionContinuationRecord, GraphInstanceRecord};
use giwri_domain::{
    CanonicalJson, ContentDigest, DigestDomain, ObservationTimestamp, RecordId, RecordKind,
};
use giwri_grammar::Name;

/// The first-slice hard ceiling on an authored recurrence budget.
pub const MAX_LOOP_VISITS: u32 = 100;

/// Which authored carry source applies to one visit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopCarryStage {
    /// The value bound on ordinal one.
    First,
    /// The value carried from the immediately preceding visit.
    Next,
}

impl LoopCarryStage {
    const fn keyword(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Next => "next",
        }
    }

    fn from_keyword(value: &str) -> Option<Self> {
        match value {
            "first" => Some(Self::First),
            "next" => Some(Self::Next),
            _ => None,
        }
    }
}

/// The authoritative fact and named field that supplied one carried value.
///
/// `ProjectCapture` points through the `GraphInstance` to its pinned admission
/// tree. `ActivationResolution` names a specific resolved output and, on a
/// later visit, also names the visit that produced it. That visit reference is
/// required to be the immediately previous `LoopVisit`, so a same-visit or
/// earlier-visit output cannot be silently treated as the back-edge value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopCarryValueOrigin {
    /// The `GraphInstance`'s pinned `project.capture` tree and its admission
    /// Capture observation.
    ProjectCapture {
        graph_instance: RecordId,
        capture: RecordId,
    },
    /// One effective named invocation argument.
    InvocationArgument {
        invocation_values: RecordId,
        argument: Name,
    },
    /// One slot in a resolved Activation output.
    ActivationResolution {
        resolution: RecordId,
        slot: Name,
        /// The exact prior visit whose path produced this output. This is
        /// required on `next`; a first value cannot come from a visit-scoped
        /// source because the cycle entry has no incoming edge except its
        /// back edge.
        visit: RecordId,
    },
}

/// Exact provenance for one named carry value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopCarryOrigin {
    stage: LoopCarryStage,
    source: LoopCarryValueOrigin,
}

impl LoopCarryOrigin {
    /// Provenance for a visit-one carry source.
    #[must_use]
    pub const fn first(source: LoopCarryValueOrigin) -> Self {
        Self {
            stage: LoopCarryStage::First,
            source,
        }
    }

    /// Provenance for a value carried from a prior visit's resolved output.
    #[must_use]
    pub const fn next(source: LoopCarryValueOrigin) -> Self {
        Self {
            stage: LoopCarryStage::Next,
            source,
        }
    }

    /// Whether this value came from the authored `first` or `next` source.
    #[must_use]
    pub const fn stage(&self) -> LoopCarryStage {
        self.stage
    }

    /// The exact fact and field that supplied the value.
    #[must_use]
    pub const fn source(&self) -> &LoopCarryValueOrigin {
        &self.source
    }
}

/// One exact immutable value bound under a carry name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopCarryValueReference {
    name: Name,
    value: ContentDigest,
    origin: LoopCarryOrigin,
}

impl LoopCarryValueReference {
    /// Names one carry value and the exact provenance that selected it.
    #[must_use]
    pub const fn new(name: Name, value: ContentDigest, origin: LoopCarryOrigin) -> Self {
        Self {
            name,
            value,
            origin,
        }
    }

    /// The authored carry name.
    #[must_use]
    pub const fn name(&self) -> &Name {
        &self.name
    }

    /// The immutable content identity bound to this carry name.
    #[must_use]
    pub const fn value(&self) -> ContentDigest {
        self.value
    }

    /// The first/next source and its exact origin.
    #[must_use]
    pub const fn origin(&self) -> &LoopCarryOrigin {
        &self.origin
    }
}

/// The prior cycle visit and the decision that selected its back edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviousLoopVisit {
    visit: RecordId,
    back_edge_decision: RecordId,
}

/// Causal identity of one cycle visit, independent of its UUID and timestamp.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LoopVisitKey {
    scope_continuation: RecordId,
    cycle_entry: Name,
    parent: LoopVisitParent,
    ordinal: u32,
}

/// Parent identity in a causal loop-visit key.
///
/// `LegacyUnqualified` is reserved for schema-1 records, whose encoding did
/// not persist enough information to distinguish a root visit from a nested
/// visit. It is deliberately distinct from `Root`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoopVisitParent {
    /// A schema-2 root visit.
    Root,
    /// The immediately enclosing `LoopVisit` identity.
    Visit(RecordId),
    /// A schema-1 visit with no persisted parent qualification.
    LegacyUnqualified,
}

impl LoopVisitKey {
    /// Builds a schema-2 causal key from its parent visit (or root).
    #[must_use]
    pub const fn new(
        scope_continuation: RecordId,
        cycle_entry: Name,
        parent_visit: Option<RecordId>,
        ordinal: u32,
    ) -> Self {
        Self {
            scope_continuation,
            cycle_entry,
            parent: match parent_visit {
                Some(visit) => LoopVisitParent::Visit(visit),
                None => LoopVisitParent::Root,
            },
            ordinal,
        }
    }

    /// The first continuation in this cycle lineage, retained across resume.
    #[must_use]
    pub const fn scope_continuation(&self) -> RecordId {
        self.scope_continuation
    }

    /// The statically inferred bounded-cycle entry.
    #[must_use]
    pub const fn cycle_entry(&self) -> &Name {
        &self.cycle_entry
    }

    /// The one-based visit ordinal within that stable cycle scope.
    #[must_use]
    pub const fn ordinal(&self) -> u32 {
        self.ordinal
    }

    /// The persisted enclosing visit, or `None` for root and legacy keys.
    #[must_use]
    pub const fn parent_visit(&self) -> Option<RecordId> {
        match self.parent {
            LoopVisitParent::Visit(visit) => Some(visit),
            LoopVisitParent::Root | LoopVisitParent::LegacyUnqualified => None,
        }
    }

    /// Whether this key came from a schema-1 record without parent data.
    #[must_use]
    pub const fn is_legacy_unqualified(&self) -> bool {
        matches!(self.parent, LoopVisitParent::LegacyUnqualified)
    }
}

impl PreviousLoopVisit {
    /// The immediately preceding `LoopVisit` identity.
    #[must_use]
    pub const fn visit(self) -> RecordId {
        self.visit
    }

    /// The `RouteDecision` that selected the cycle's back edge.
    #[must_use]
    pub const fn back_edge_decision(self) -> RecordId {
        self.back_edge_decision
    }
}

/// One immutable, independently observed visit to a bounded cycle entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopVisitRecord {
    id: RecordId,
    /// Continuation that admitted this particular visit.
    continuation: RecordId,
    /// The first continuation in this cycle lineage; stable across resume.
    scope_continuation: RecordId,
    cycle_entry: Name,
    parent: LoopVisitParent,
    schema: i32,
    ordinal: u32,
    previous: Option<PreviousLoopVisit>,
    budget: u32,
    carries: Vec<LoopCarryValueReference>,
    observed_at: ObservationTimestamp,
}

impl LoopVisitRecord {
    /// The digest domain for canonical `LoopVisit` bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::LoopVisit;
    /// This family's closed canonical body schema.
    pub const SCHEMA: i32 = 2;
    /// The legacy body schema, which did not record a parent visit.
    pub const LEGACY_SCHEMA: i32 = 1;

    /// Creates ordinal one from the continuation that owns the visit.
    ///
    /// # Errors
    ///
    /// Refuses a wrong record family, an invalid budget, unsorted or duplicate
    /// carry names, a value outside the immutable value domains, or a carry
    /// whose first-source origin is visit-scoped.
    pub fn first(
        id: RecordId,
        instance: &GraphInstanceRecord,
        continuation: &ExecutionContinuationRecord,
        cycle_entry: Name,
        budget: u32,
        carries: Vec<LoopCarryValueReference>,
    ) -> Result<Self, RecordDecodeError> {
        Self::first_at(
            id,
            instance,
            continuation,
            cycle_entry,
            budget,
            carries,
            current_timestamp(),
        )
    }

    /// Creates ordinal one with a caller-captured chronology value.
    ///
    /// # Errors
    ///
    /// Has the same validation as [`Self::first`].
    pub fn first_at(
        id: RecordId,
        instance: &GraphInstanceRecord,
        continuation: &ExecutionContinuationRecord,
        cycle_entry: Name,
        budget: u32,
        carries: Vec<LoopCarryValueReference>,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::LoopVisit, "id")?;
        if continuation.graph_instance() != instance.id() {
            return Err(BodyReader::wrong_shape(
                "continuation.graph_instance",
                "the GraphInstance pinned by this visit",
            ));
        }
        validate_budget(budget)?;
        validate_carries(&carries, 1, budget, None)?;
        for carry in &carries {
            if let LoopCarryValueOrigin::ProjectCapture {
                graph_instance,
                capture,
            } = &carry.origin.source
                && (*graph_instance != instance.id()
                    || *capture != instance.admission_capture()
                    || carry.value != instance.admission_tree())
            {
                return Err(BodyReader::wrong_shape(
                    "carries.origin.project_capture",
                    "the exact admission Capture and tree pinned by the GraphInstance",
                ));
            }
        }
        Ok(Self {
            id,
            continuation: continuation.id(),
            scope_continuation: continuation.id(),
            cycle_entry,
            parent: LoopVisitParent::LegacyUnqualified,
            schema: Self::LEGACY_SCHEMA,
            ordinal: 1,
            previous: None,
            budget,
            carries,
            observed_at,
        })
    }

    /// Creates a schema-2 root or parent-qualified ordinal-one visit.
    ///
    /// This is an explicit opt-in alongside [`Self::first_at`], which retains
    /// schema-1 encoding for existing callers.
    ///
    /// # Errors
    ///
    /// Has the validation of [`Self::first_at`] and also refuses a parent
    /// identity that is not a distinct `LoopVisit` record.
    #[allow(clippy::too_many_arguments)] // Mirrors first_at while adding the explicit parent.
    pub fn first_at_with_parent(
        id: RecordId,
        instance: &GraphInstanceRecord,
        continuation: &ExecutionContinuationRecord,
        cycle_entry: Name,
        parent_visit: Option<RecordId>,
        budget: u32,
        carries: Vec<LoopCarryValueReference>,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        let mut record = Self::first_at(
            id,
            instance,
            continuation,
            cycle_entry,
            budget,
            carries,
            observed_at,
        )?;
        if let Some(parent) = parent_visit {
            validate_record_kind(parent, RecordKind::LoopVisit, "parent_visit")?;
            if parent == id {
                return Err(BodyReader::wrong_shape(
                    "parent_visit",
                    "a distinct enclosing LoopVisit",
                ));
            }
            record.parent = LoopVisitParent::Visit(parent);
        } else {
            record.parent = LoopVisitParent::Root;
        }
        record.schema = Self::SCHEMA;
        Ok(record)
    }

    /// Creates the next visit from the exact prior visit and back-edge choice.
    ///
    /// The ordinal, continuation, entry, and budget are inherited from the
    /// prior visit. A carried output must name that same prior visit, which
    /// closes the lineage without deriving it from timestamps or IDs.
    ///
    /// # Errors
    ///
    /// Refuses a wrong record family, a prior visit already at budget, an
    /// incorrectly typed back-edge decision, or a carry not sourced from the
    /// immediately preceding visit.
    pub fn next(
        id: RecordId,
        previous: &Self,
        back_edge_decision: RecordId,
        carries: Vec<LoopCarryValueReference>,
    ) -> Result<Self, RecordDecodeError> {
        Self::next_at(
            id,
            previous,
            back_edge_decision,
            carries,
            current_timestamp(),
        )
    }

    /// Creates the next visit with a caller-captured chronology value.
    ///
    /// # Errors
    ///
    /// Has the same validation as [`Self::next`].
    pub fn next_at(
        id: RecordId,
        previous: &Self,
        back_edge_decision: RecordId,
        carries: Vec<LoopCarryValueReference>,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        Self::next_on_continuation_at(
            id,
            previous,
            previous.continuation,
            back_edge_decision,
            carries,
            observed_at,
        )
    }

    /// Creates the next visit under a resumed child continuation while keeping
    /// the original cycle scope, budget, and carry lineage.
    ///
    /// The caller supplies the new owning continuation. Recovery proves that
    /// it descends from the prior visit's owner in the selected immutable
    /// continuation lineage; a constructor cannot infer ancestry from the two
    /// identities alone.
    ///
    /// # Errors
    ///
    /// Refuses invalid visit budget, wrong record families, or carries not
    /// sourced from the immediately prior visit.
    pub fn next_on_continuation(
        id: RecordId,
        continuation: &ExecutionContinuationRecord,
        previous: &Self,
        back_edge_decision: RecordId,
        carries: Vec<LoopCarryValueReference>,
    ) -> Result<Self, RecordDecodeError> {
        Self::next_on_continuation_at(
            id,
            previous,
            continuation.id(),
            back_edge_decision,
            carries,
            current_timestamp(),
        )
    }

    /// The next visit of a consumer-declared loop, minted by the `again`
    /// `AdmissionDecision` of `continuation` that admitted its entry.
    ///
    /// # Errors
    ///
    /// Refuses a schema-1 previous visit, a decision of another family, or a
    /// previous visit already at its budget.
    pub fn next_admitted(
        id: RecordId,
        continuation: RecordId,
        previous: &Self,
        decision: RecordId,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(
            decision,
            RecordKind::AdmissionDecision,
            "previous.back_edge_decision",
        )?;
        Self::next_on_continuation_at(
            id,
            previous,
            continuation,
            decision,
            Vec::new(),
            observed_at,
        )
    }

    fn next_on_continuation_at(
        id: RecordId,
        previous: &Self,
        continuation: RecordId,
        back_edge_decision: RecordId,
        carries: Vec<LoopCarryValueReference>,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::LoopVisit, "id")?;
        validate_record_kind(
            continuation,
            RecordKind::ExecutionContinuation,
            "continuation",
        )?;
        validate_back_edge(back_edge_decision, previous.schema)?;
        if previous.ordinal >= previous.budget {
            return Err(BodyReader::wrong_shape(
                "ordinal",
                "a visit no greater than the hard bounded recurrence budget",
            ));
        }
        // The preceding check proves this addition cannot overflow: ordinal
        // is strictly below a u32 budget before we advance it.
        let ordinal = previous.ordinal + 1;
        let previous_ref = PreviousLoopVisit {
            visit: previous.id,
            back_edge_decision,
        };
        validate_carries(&carries, ordinal, previous.budget, Some(previous_ref))?;
        Ok(Self {
            id,
            continuation,
            scope_continuation: previous.scope_continuation,
            cycle_entry: previous.cycle_entry.clone(),
            parent: previous.parent,
            schema: previous.schema,
            ordinal,
            previous: Some(previous_ref),
            budget: previous.budget,
            carries,
            observed_at,
        })
    }

    /// This visit's immutable record identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The continuation that owns this cycle visit.
    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    /// The stable first continuation that identifies this cycle's scope.
    #[must_use]
    pub const fn scope_continuation(&self) -> RecordId {
        self.scope_continuation
    }

    /// The statically identified cycle entry Summon.
    #[must_use]
    pub const fn cycle_entry(&self) -> &Name {
        &self.cycle_entry
    }

    /// The persisted parent qualification for this visit.
    #[must_use]
    pub const fn parent(&self) -> LoopVisitParent {
        self.parent
    }

    /// The one-based ordinal of this visit.
    #[must_use]
    pub const fn ordinal(&self) -> u32 {
        self.ordinal
    }

    /// The prior visit and its back-edge decision, absent only on ordinal one.
    #[must_use]
    pub const fn previous(&self) -> Option<PreviousLoopVisit> {
        self.previous
    }

    /// The hard visit budget pinned by this cycle.
    #[must_use]
    pub const fn budget(&self) -> u32 {
        self.budget
    }

    /// The exact sorted carried value references visible at this entry.
    #[must_use]
    pub fn carries(&self) -> &[LoopCarryValueReference] {
        &self.carries
    }

    /// The chronology observation, independent of visit order and causality.
    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
        self.observed_at
    }

    /// The causal lookup key, excluding generated identity and chronology.
    #[must_use]
    pub fn causal_key(&self) -> LoopVisitKey {
        LoopVisitKey {
            scope_continuation: self.scope_continuation,
            cycle_entry: self.cycle_entry.clone(),
            parent: self.parent,
            ordinal: self.ordinal,
        }
    }

    /// The carried CAS identities this body keeps live.
    pub fn content_references(&self) -> impl Iterator<Item = ContentDigest> + '_ {
        self.carries.iter().map(LoopCarryValueReference::value)
    }

    /// The closed canonical body for this visit's persisted schema.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member(
                "budget",
                CanonicalJson::saturating_integer(i128::from(self.budget)),
            ),
            member(
                "carries",
                CanonicalJson::array(self.carries.iter().map(carry_value)),
            ),
            member(
                "continuation",
                CanonicalJson::string(self.continuation.to_string()),
            ),
            member(
                "scope_continuation",
                CanonicalJson::string(self.scope_continuation.to_string()),
            ),
            member(
                "cycle_entry",
                CanonicalJson::string(self.cycle_entry.as_str()),
            ),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("observed_at", timestamp_value(self.observed_at)),
            member(
                "ordinal",
                CanonicalJson::saturating_integer(i128::from(self.ordinal)),
            ),
        ];
        if self.schema == Self::SCHEMA {
            let parent = match self.parent {
                LoopVisitParent::Root | LoopVisitParent::LegacyUnqualified => CanonicalJson::null(),
                LoopVisitParent::Visit(visit) => CanonicalJson::string(visit.to_string()),
            };
            members.push(member("parent", parent));
        }
        if let Some(previous) = self.previous {
            members.push(member("previous", previous_value(previous)));
        }
        body_with_schema(self.schema, members)
    }

    /// Decodes one complete, canonical, closed schema-1 or schema-2 body.
    ///
    /// # Errors
    ///
    /// Schema 1 decodes to the distinct `LegacyUnqualified` parent marker;
    /// schema 2 preserves either a root marker or its parent `LoopVisit` ID.
    /// Recovery must not treat schema-2 parent data as validated lineage until
    /// it performs the parent-chain checks.
    ///
    /// Refuses noncanonical bytes, unknown members or schemas, wrong typed
    /// references, unsupported digest domains, invalid ordinal/budget pairs,
    /// and malformed carry lineage.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let legacy = BodyReader::of_record_schema(&value, Self::LEGACY_SCHEMA, |reader| {
            decode_loop_visit_body(reader, Self::LEGACY_SCHEMA)
        });
        let record = match legacy {
            Ok(record) => record,
            Err(RecordDecodeError::UnsupportedSchema(schema))
                if schema == i64::from(Self::SCHEMA) =>
            {
                BodyReader::of_record_schema(&value, Self::SCHEMA, |reader| {
                    decode_loop_visit_body(reader, Self::SCHEMA)
                })?
            }
            Err(error) => return Err(error),
        };
        validate_budget(record.budget)?;
        validate_ordinal(record.ordinal, record.budget, record.previous)?;
        if record.ordinal == 1 && record.scope_continuation != record.continuation {
            return Err(BodyReader::wrong_shape(
                "scope_continuation",
                "the owning continuation on ordinal one",
            ));
        }
        validate_carries(
            &record.carries,
            record.ordinal,
            record.budget,
            record.previous,
        )?;
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "loop_visit",
                "canonical bytes for its schema",
            ));
        }
        Ok(record)
    }
}

fn decode_loop_visit_body(
    reader: &BodyReader<'_>,
    schema: i32,
) -> Result<LoopVisitRecord, RecordDecodeError> {
    let id = record_identity(reader, RecordKind::LoopVisit)?;
    let continuation = typed_reference(reader, "continuation", RecordKind::ExecutionContinuation)?;
    let scope_continuation = typed_reference(
        reader,
        "scope_continuation",
        RecordKind::ExecutionContinuation,
    )?;
    let cycle_entry = reader.named("cycle_entry", |value| value.parse::<Name>().ok())?;
    let parent = if schema == LoopVisitRecord::LEGACY_SCHEMA {
        LoopVisitParent::LegacyUnqualified
    } else {
        let stated = reader.required_member("parent")?;
        if *stated == CanonicalJson::null() {
            LoopVisitParent::Root
        } else {
            let text = stated.text().ok_or_else(|| {
                BodyReader::wrong_shape("parent", "null or a LoopVisit id string")
            })?;
            let visit =
                text.parse::<RecordId>()
                    .map_err(|_| RecordDecodeError::UnreadableValue {
                        member: "parent".to_owned(),
                        value: text.to_owned(),
                    })?;
            validate_record_kind(visit, RecordKind::LoopVisit, "parent")?;
            LoopVisitParent::Visit(visit)
        }
    };
    if matches!(parent, LoopVisitParent::Visit(parent_id) if parent_id == id) {
        return Err(BodyReader::wrong_shape(
            "parent",
            "a distinct enclosing LoopVisit",
        ));
    }
    let ordinal = read_u32(reader, "ordinal")?;
    let budget = read_u32(reader, "budget")?;
    let previous = match reader.optional_member("previous") {
        None => None,
        Some(_) => Some(reader.object("previous", decode_previous)?),
    };
    let carries = reader
        .array("carries")?
        .iter()
        .map(|item| BodyReader::item("carries", item, decode_carry))
        .collect::<Result<Vec<_>, _>>()?;
    let observed_at = reader.object("observed_at", decode_timestamp)?;
    if let Some(previous) = previous {
        validate_back_edge(previous.back_edge_decision, schema)?;
    }
    Ok(LoopVisitRecord {
        id,
        continuation,
        scope_continuation,
        cycle_entry,
        parent,
        schema,
        ordinal,
        previous,
        budget,
        carries,
        observed_at,
    })
}

fn validate_budget(budget: u32) -> Result<(), RecordDecodeError> {
    if (1..=MAX_LOOP_VISITS).contains(&budget) {
        Ok(())
    } else {
        Err(BodyReader::wrong_shape(
            "budget",
            "an integer from 1 through the hard ceiling of 100 visits",
        ))
    }
}

fn validate_ordinal(
    ordinal: u32,
    budget: u32,
    previous: Option<PreviousLoopVisit>,
) -> Result<(), RecordDecodeError> {
    if ordinal == 1 {
        if previous.is_none() {
            return Ok(());
        }
        return Err(BodyReader::wrong_shape(
            "previous",
            "absent on the first one-based visit",
        ));
    }
    if ordinal <= budget
        && let Some(previous) = previous
    {
        validate_record_kind(previous.visit, RecordKind::LoopVisit, "previous.visit")?;
        if !matches!(
            previous.back_edge_decision.kind(),
            RecordKind::RouteDecision | RecordKind::AdmissionDecision
        ) {
            return Err(BodyReader::wrong_shape(
                "previous.back_edge_decision",
                "a typed reference to the required record family",
            ));
        }
        return Ok(());
    }
    Err(BodyReader::wrong_shape(
        "ordinal/previous",
        "ordinal one without a previous visit, or a later ordinal within budget with both prior references",
    ))
}

fn validate_carries(
    carries: &[LoopCarryValueReference],
    ordinal: u32,
    budget: u32,
    previous: Option<PreviousLoopVisit>,
) -> Result<(), RecordDecodeError> {
    validate_budget(budget)?;
    validate_ordinal(ordinal, budget, previous)?;
    if carries.windows(2).any(|pair| pair[0].name >= pair[1].name) {
        return Err(BodyReader::wrong_shape(
            "carries",
            "strictly sorted unique carry names",
        ));
    }
    for carry in carries {
        if !matches!(
            carry.value.domain(),
            DigestDomain::FileContent
                | DigestDomain::Tree
                | DigestDomain::JsonValue
                | DigestDomain::CollectionValue
        ) {
            return Err(BodyReader::wrong_shape(
                "carries.value",
                "an immutable file, tree, JSON, or collection value digest",
            ));
        }
        let expected_stage = if ordinal == 1 {
            LoopCarryStage::First
        } else {
            LoopCarryStage::Next
        };
        if carry.origin.stage != expected_stage {
            return Err(BodyReader::wrong_shape(
                "carries.origin.stage",
                "first on ordinal one and next on later visits",
            ));
        }
        match &carry.origin.source {
            LoopCarryValueOrigin::ProjectCapture {
                graph_instance,
                capture,
            } => {
                validate_record_kind(
                    *graph_instance,
                    RecordKind::GraphInstance,
                    "carries.origin.graph_instance",
                )?;
                validate_record_kind(*capture, RecordKind::Capture, "carries.origin.capture")?;
                (ordinal == 1)
                    .then_some(())
                    .ok_or_else(wrong_carry_source)?;
            }
            LoopCarryValueOrigin::InvocationArgument {
                invocation_values, ..
            } => {
                validate_record_kind(
                    *invocation_values,
                    RecordKind::InvocationValues,
                    "carries.origin.invocation_values",
                )?;
                (ordinal == 1)
                    .then_some(())
                    .ok_or_else(wrong_carry_source)?;
            }
            LoopCarryValueOrigin::ActivationResolution {
                resolution, visit, ..
            } => {
                validate_record_kind(
                    *resolution,
                    RecordKind::ActivationResolution,
                    "carries.origin.resolution",
                )?;
                if ordinal == 1 {
                    return Err(BodyReader::wrong_shape(
                        "carries.origin.source",
                        "project.capture or an invocation argument for a first visit",
                    ));
                }
                let expected = previous.map(PreviousLoopVisit::visit);
                if Some(*visit) != expected {
                    return Err(BodyReader::wrong_shape(
                        "carries.origin.visit",
                        "the immediately previous LoopVisit identity",
                    ));
                }
            }
        }
    }
    Ok(())
}

const WRONG_CARRY_SOURCE_EXPECTATION: &str =
    "a resolved output from the immediately previous visit";

fn wrong_carry_source() -> RecordDecodeError {
    BodyReader::wrong_shape("carries.origin.source", WRONG_CARRY_SOURCE_EXPECTATION)
}

fn carry_value(carry: &LoopCarryValueReference) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        member("name", CanonicalJson::string(carry.name.as_str())),
        member("origin", origin_value(&carry.origin)),
        member("value", CanonicalJson::string(carry.value.to_string())),
    ])
}

fn origin_value(origin: &LoopCarryOrigin) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        member("source", value_origin(&origin.source)),
        member("stage", CanonicalJson::string(origin.stage.keyword())),
    ])
}

fn value_origin(source: &LoopCarryValueOrigin) -> CanonicalJson {
    let members = match source {
        LoopCarryValueOrigin::ProjectCapture {
            graph_instance,
            capture,
        } => vec![
            member("capture", CanonicalJson::string(capture.to_string())),
            member(
                "graph_instance",
                CanonicalJson::string(graph_instance.to_string()),
            ),
            member("kind", CanonicalJson::string("project_capture")),
        ],
        LoopCarryValueOrigin::InvocationArgument {
            invocation_values,
            argument,
        } => vec![
            member("argument", CanonicalJson::string(argument.as_str())),
            member(
                "invocation_values",
                CanonicalJson::string(invocation_values.to_string()),
            ),
            member("kind", CanonicalJson::string("invocation_argument")),
        ],
        LoopCarryValueOrigin::ActivationResolution {
            resolution,
            slot,
            visit,
        } => vec![
            member("kind", CanonicalJson::string("activation_resolution")),
            member("resolution", CanonicalJson::string(resolution.to_string())),
            member("slot", CanonicalJson::string(slot.as_str())),
            member("visit", CanonicalJson::string(visit.to_string())),
        ],
    };
    CanonicalJson::object_of_distinct_members(members)
}

fn previous_value(previous: PreviousLoopVisit) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        member(
            "back_edge_decision",
            CanonicalJson::string(previous.back_edge_decision.to_string()),
        ),
        member("visit", CanonicalJson::string(previous.visit.to_string())),
    ])
}

fn decode_carry(reader: &BodyReader<'_>) -> Result<LoopCarryValueReference, RecordDecodeError> {
    Ok(LoopCarryValueReference {
        name: reader.named("name", |value| value.parse::<Name>().ok())?,
        value: reader.named("value", |value| value.parse::<ContentDigest>().ok())?,
        origin: reader.object("origin", decode_origin)?,
    })
}

fn decode_origin(reader: &BodyReader<'_>) -> Result<LoopCarryOrigin, RecordDecodeError> {
    Ok(LoopCarryOrigin {
        stage: reader.named("stage", LoopCarryStage::from_keyword)?,
        source: reader.object("source", decode_value_origin)?,
    })
}

fn decode_value_origin(reader: &BodyReader<'_>) -> Result<LoopCarryValueOrigin, RecordDecodeError> {
    let kind = reader.text("kind")?.to_owned();
    match kind.as_str() {
        "project_capture" => Ok(LoopCarryValueOrigin::ProjectCapture {
            graph_instance: typed_reference(reader, "graph_instance", RecordKind::GraphInstance)?,
            capture: typed_reference(reader, "capture", RecordKind::Capture)?,
        }),
        "invocation_argument" => Ok(LoopCarryValueOrigin::InvocationArgument {
            invocation_values: typed_reference(
                reader,
                "invocation_values",
                RecordKind::InvocationValues,
            )?,
            argument: reader.named("argument", |value| value.parse::<Name>().ok())?,
        }),
        "activation_resolution" => Ok(LoopCarryValueOrigin::ActivationResolution {
            resolution: typed_reference(reader, "resolution", RecordKind::ActivationResolution)?,
            slot: reader.named("slot", |value| value.parse::<Name>().ok())?,
            visit: typed_reference(reader, "visit", RecordKind::LoopVisit)?,
        }),
        _ => Err(RecordDecodeError::UnreadableValue {
            member: "carries.origin.source.kind".to_owned(),
            value: kind,
        }),
    }
}

fn decode_previous(reader: &BodyReader<'_>) -> Result<PreviousLoopVisit, RecordDecodeError> {
    let decision = reader.named("back_edge_decision", |text| {
        text.parse::<RecordId>().ok().filter(|id| {
            matches!(
                id.kind(),
                RecordKind::RouteDecision | RecordKind::AdmissionDecision
            )
        })
    })?;
    Ok(PreviousLoopVisit {
        visit: typed_reference(reader, "visit", RecordKind::LoopVisit)?,
        back_edge_decision: decision,
    })
}

/// A consumer-declared visit advances by the `again` `AdmissionDecision`
/// that minted it; only a parent-qualified (schema-2) visit can name one.
fn validate_back_edge(decision: RecordId, schema: i32) -> Result<(), RecordDecodeError> {
    match decision.kind() {
        RecordKind::RouteDecision => Ok(()),
        RecordKind::AdmissionDecision if schema == LoopVisitRecord::SCHEMA => Ok(()),
        _ => Err(BodyReader::wrong_shape(
            "previous.back_edge_decision",
            "a RouteDecision, or an AdmissionDecision on a schema-2 visit",
        )),
    }
}

fn read_u32(reader: &BodyReader<'_>, member: &str) -> Result<u32, RecordDecodeError> {
    u32::try_from(reader.integral(member)?)
        .map_err(|_| BodyReader::wrong_shape(member, "a positive bounded whole number"))
}

#[cfg(test)]
#[path = "loop_visit_record/tests.rs"]
mod tests;

#[cfg(test)]
pub(crate) fn tests_support_visit() -> LoopVisitRecord {
    tests::schema_two_root_visit()
}
