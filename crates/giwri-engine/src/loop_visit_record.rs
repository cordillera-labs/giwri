//! The independently timestamped fact for one visit of a declared loop.
//!
//! A visit is an observation with its own `UUIDv7` identity. Its ordinal is
//! explicit data, never reconstructed from that UUID or its timestamp. A visit
//! is minted by the `AdmissionDecision` that admits its loop entry: the first
//! visit by a first-visit decision, each later one by the `again` decision
//! that names the visit before it.
//!
//! A visit records no values. What a later visit reads from an earlier one —
//! a `previous` source, a state value, an outcome inside a nested loop — is
//! resolved from the recorded facts by the visit-path walk, descending into a
//! nested loop through its exiting visit, so there is no second copy of that
//! lineage here to disagree with the facts it was taken from.

use crate::record_encoding::typed_references::{typed_reference, validate_record_kind};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, decode_timestamp, member, parsed,
    record_identity, timestamp_value,
};
use crate::{ExecutionContinuationRecord, GraphInstanceRecord};
use giwri_domain::{CanonicalJson, DigestDomain, ObservationTimestamp, RecordId, RecordKind};
use giwri_grammar::Name;

/// The hard ceiling on an authored loop budget.
pub const MAX_LOOP_VISITS: u32 = 100;

/// The prior visit of the same loop and the `again` decision that admitted
/// this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviousLoopVisit {
    visit: RecordId,
    decision: RecordId,
}

impl PreviousLoopVisit {
    /// The immediately preceding `LoopVisit` identity.
    #[must_use]
    pub const fn visit(self) -> RecordId {
        self.visit
    }

    /// The `again` `AdmissionDecision` that admitted the following visit.
    #[must_use]
    pub const fn decision(self) -> RecordId {
        self.decision
    }
}

/// The enclosing visit of a nested loop's visit, or the root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoopVisitParent {
    /// A visit of a loop no other loop encloses.
    Root,
    /// The immediately enclosing `LoopVisit` identity.
    Visit(RecordId),
}

impl LoopVisitParent {
    const fn of(visit: Option<RecordId>) -> Self {
        match visit {
            Some(visit) => Self::Visit(visit),
            None => Self::Root,
        }
    }

    /// The enclosing visit, absent at the root.
    #[must_use]
    pub const fn visit(self) -> Option<RecordId> {
        match self {
            Self::Visit(visit) => Some(visit),
            Self::Root => None,
        }
    }
}

/// Causal identity of one loop visit, independent of its UUID, its owner and
/// its timestamp: `(scope continuation, loop entry, parent visit or root,
/// ordinal)`.
///
/// The scope continuation is the lineage's first continuation, retained
/// across resume, so a visit admitted after a crash is recognised under the
/// key it was first admitted with, and two resumes of one frontier claim the
/// same key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LoopVisitKey {
    scope_continuation: RecordId,
    cycle_entry: Name,
    parent: LoopVisitParent,
    ordinal: u32,
}

impl LoopVisitKey {
    /// Builds a causal key from its parent visit (or root).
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
            parent: LoopVisitParent::of(parent_visit),
            ordinal,
        }
    }

    /// The first continuation of the lineage, retained across resume.
    #[must_use]
    pub const fn scope_continuation(&self) -> RecordId {
        self.scope_continuation
    }

    /// The loop's entry Summon.
    #[must_use]
    pub const fn cycle_entry(&self) -> &Name {
        &self.cycle_entry
    }

    /// The one-based visit ordinal within that scope.
    #[must_use]
    pub const fn ordinal(&self) -> u32 {
        self.ordinal
    }

    /// The enclosing visit, or `None` at the root.
    #[must_use]
    pub const fn parent_visit(&self) -> Option<RecordId> {
        self.parent.visit()
    }
}

/// One immutable, independently observed visit of a declared loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopVisitRecord {
    id: RecordId,
    /// Continuation that admitted this particular visit.
    continuation: RecordId,
    /// The lineage's first continuation; stable across resume.
    scope_continuation: RecordId,
    cycle_entry: Name,
    parent: LoopVisitParent,
    ordinal: u32,
    previous: Option<PreviousLoopVisit>,
    budget: u32,
    observed_at: ObservationTimestamp,
}

impl LoopVisitRecord {
    /// The digest domain for canonical `LoopVisit` bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::LoopVisit;
    /// This family's closed canonical body schema.
    pub const SCHEMA: i32 = 2;

    /// Creates ordinal one of a loop, owned by `continuation` and keyed under
    /// the lineage's first continuation `scope_continuation`, which is
    /// `continuation` itself unless the visit is minted after a resume.
    ///
    /// # Errors
    ///
    /// Refuses a wrong record family, a continuation of another
    /// `GraphInstance`, an invalid budget, or a parent identity that is not a
    /// distinct `LoopVisit` record.
    #[expect(
        clippy::too_many_arguments,
        reason = "a first visit is exactly these facts: its identity, owner, key and budget"
    )]
    pub fn first(
        id: RecordId,
        instance: &GraphInstanceRecord,
        continuation: &ExecutionContinuationRecord,
        scope_continuation: RecordId,
        cycle_entry: Name,
        parent_visit: Option<RecordId>,
        budget: u32,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::LoopVisit, "id")?;
        if continuation.graph_instance() != instance.id() {
            return Err(BodyReader::wrong_shape(
                "continuation.graph_instance",
                "the GraphInstance pinned by this visit",
            ));
        }
        validate_record_kind(
            scope_continuation,
            RecordKind::ExecutionContinuation,
            "scope_continuation",
        )?;
        validate_budget(budget)?;
        if let Some(parent) = parent_visit {
            validate_record_kind(parent, RecordKind::LoopVisit, "parent_visit")?;
            if parent == id {
                return Err(BodyReader::wrong_shape(
                    "parent_visit",
                    "a distinct enclosing LoopVisit",
                ));
            }
        }
        Ok(Self {
            id,
            continuation: continuation.id(),
            scope_continuation,
            cycle_entry,
            parent: LoopVisitParent::of(parent_visit),
            ordinal: 1,
            previous: None,
            budget,
            observed_at,
        })
    }

    /// The next visit of the loop `previous` visited, minted by the `again`
    /// `AdmissionDecision` `decision` of `continuation`. The scope, entry,
    /// parent and budget are inherited from the previous visit.
    ///
    /// # Errors
    ///
    /// Refuses wrong record families or a previous visit already at its
    /// budget.
    pub fn next(
        id: RecordId,
        continuation: RecordId,
        previous: &Self,
        decision: RecordId,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::LoopVisit, "id")?;
        validate_record_kind(
            continuation,
            RecordKind::ExecutionContinuation,
            "continuation",
        )?;
        validate_record_kind(decision, RecordKind::AdmissionDecision, "previous.decision")?;
        if previous.ordinal >= previous.budget {
            return Err(BodyReader::wrong_shape(
                "ordinal",
                "a visit no greater than the loop's budget",
            ));
        }
        Ok(Self {
            id,
            continuation,
            scope_continuation: previous.scope_continuation,
            cycle_entry: previous.cycle_entry.clone(),
            parent: previous.parent,
            // The preceding check proves this cannot overflow: the ordinal is
            // strictly below a u32 budget before it advances.
            ordinal: previous.ordinal + 1,
            previous: Some(PreviousLoopVisit {
                visit: previous.id,
                decision,
            }),
            budget: previous.budget,
            observed_at,
        })
    }

    /// This visit's immutable record identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The continuation that owns this visit.
    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    /// The lineage's first continuation, which keys this visit.
    #[must_use]
    pub const fn scope_continuation(&self) -> RecordId {
        self.scope_continuation
    }

    /// The loop's entry Summon.
    #[must_use]
    pub const fn cycle_entry(&self) -> &Name {
        &self.cycle_entry
    }

    /// The enclosing visit, or the root.
    #[must_use]
    pub const fn parent(&self) -> LoopVisitParent {
        self.parent
    }

    /// The one-based ordinal of this visit.
    #[must_use]
    pub const fn ordinal(&self) -> u32 {
        self.ordinal
    }

    /// The prior visit and its `again` decision, absent only on ordinal one.
    #[must_use]
    pub const fn previous(&self) -> Option<PreviousLoopVisit> {
        self.previous
    }

    /// The loop's budget, pinned by its first visit.
    #[must_use]
    pub const fn budget(&self) -> u32 {
        self.budget
    }

    /// The chronology observation, independent of visit order and causality.
    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
        self.observed_at
    }

    /// The causal lookup key, excluding generated identity, owner and
    /// chronology.
    #[must_use]
    pub fn causal_key(&self) -> LoopVisitKey {
        LoopVisitKey {
            scope_continuation: self.scope_continuation,
            cycle_entry: self.cycle_entry.clone(),
            parent: self.parent,
            ordinal: self.ordinal,
        }
    }

    /// The closed canonical body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let parent = match self.parent {
            LoopVisitParent::Root => CanonicalJson::null(),
            LoopVisitParent::Visit(visit) => CanonicalJson::string(visit.to_string()),
        };
        let mut members = vec![
            member(
                "budget",
                CanonicalJson::saturating_integer(i128::from(self.budget)),
            ),
            member(
                "continuation",
                CanonicalJson::string(self.continuation.to_string()),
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
            member("parent", parent),
            member(
                "scope_continuation",
                CanonicalJson::string(self.scope_continuation.to_string()),
            ),
        ];
        if let Some(previous) = self.previous {
            members.push(member(
                "previous",
                CanonicalJson::object_of_distinct_members(vec![
                    member(
                        "decision",
                        CanonicalJson::string(previous.decision.to_string()),
                    ),
                    member("visit", CanonicalJson::string(previous.visit.to_string())),
                ]),
            ));
        }
        body_with_schema(Self::SCHEMA, members)
    }

    /// Decodes one complete, canonical, closed body.
    ///
    /// The parent is decoded, not validated as lineage: recovery performs the
    /// parent-chain and scope checks against the selected branch.
    ///
    /// # Errors
    ///
    /// Refuses noncanonical bytes, unknown members or schemas, wrong typed
    /// references, a visit naming itself as its parent, and invalid
    /// ordinal/budget/previous combinations.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&value, Self::SCHEMA, decode_loop_visit_body)?;
        validate_budget(record.budget)?;
        validate_ordinal(record.ordinal, record.budget, record.previous)?;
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
    reader: &mut BodyReader<'_>,
) -> Result<LoopVisitRecord, RecordDecodeError> {
    let id = record_identity(reader, RecordKind::LoopVisit)?;
    let continuation = typed_reference(reader, "continuation", RecordKind::ExecutionContinuation)?;
    let scope_continuation = typed_reference(
        reader,
        "scope_continuation",
        RecordKind::ExecutionContinuation,
    )?;
    let cycle_entry = reader.named("cycle_entry", |value| value.parse::<Name>().ok())?;
    let stated = reader.required_member("parent")?;
    let parent = if *stated == CanonicalJson::null() {
        LoopVisitParent::Root
    } else {
        let text = stated
            .text()
            .ok_or_else(|| BodyReader::wrong_shape("parent", "null or a LoopVisit id string"))?;
        let visit = text
            .parse::<RecordId>()
            .map_err(|_| RecordDecodeError::UnreadableValue {
                member: "parent".to_owned(),
                value: text.to_owned(),
            })?;
        validate_record_kind(visit, RecordKind::LoopVisit, "parent")?;
        if visit == id {
            return Err(BodyReader::wrong_shape(
                "parent",
                "a distinct enclosing LoopVisit",
            ));
        }
        LoopVisitParent::Visit(visit)
    };
    let ordinal = read_u32(reader, "ordinal")?;
    let budget = read_u32(reader, "budget")?;
    let previous = match reader.optional_member("previous") {
        None => None,
        Some(_) => Some(reader.object("previous", |previous| {
            Ok(PreviousLoopVisit {
                visit: typed_reference(previous, "visit", RecordKind::LoopVisit)?,
                decision: typed_reference(previous, "decision", RecordKind::AdmissionDecision)?,
            })
        })?),
    };
    let observed_at = reader.object("observed_at", decode_timestamp)?;
    Ok(LoopVisitRecord {
        id,
        continuation,
        scope_continuation,
        cycle_entry,
        parent,
        ordinal,
        previous,
        budget,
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
    match (ordinal, previous) {
        (1, None) => Ok(()),
        (1, Some(_)) => Err(BodyReader::wrong_shape(
            "previous",
            "absent on the first one-based visit",
        )),
        (ordinal, Some(_)) if ordinal <= budget => Ok(()),
        _ => Err(BodyReader::wrong_shape(
            "ordinal/previous",
            "ordinal one without a previous visit, or a later ordinal within budget with its previous visit",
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
    tests::root_visit()
}
