//! The durable answer to one derived AND-join over an unordered fork-path set.
//!
//! A branch is anchored by the obligation created by the fork decision, so
//! its identity remains present even when the branch closes before selecting
//! its edge into the join. The expected producer names that edge; the later
//! admitted join-edge obligation and terminal evidence are recorded when they
//! exist.

use crate::ExecutionContinuationRecord;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, current_timestamp, decode_timestamp, member,
    parsed, record_identity, timestamp_value,
};
use giwri_domain::{
    ActivationId, CanonicalJson, ContentDigest, DigestDomain, ObservationTimestamp, RecordId,
    RecordKind,
};
use giwri_grammar::Name;

/// The immutable path fact that closed a required branch before the join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinPathClosure {
    /// A route decision did not admit the expected edge for this path.
    RouteDecision { decision: RecordId },
    /// The branch reached a terminal Activation disposition.
    TerminalDisposition { disposition: RecordId },
    /// The branch ended successfully at a resolved terminal Activation.
    ResolvedTerminal { resolution: RecordId },
}

/// Evidence for the state of one required branch at the join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinBranchEvidence {
    /// The expected producer resolved and supplied the edge into the join.
    Satisfied { fate: RecordId },
    /// The path ended without supplying the expected edge.
    Closed { cause: JoinPathClosure },
    /// The path is stranded because a required sibling branch closed.
    Blocked { blocked_by: RecordId },
}

/// One branch of a structured fork that is required by an AND-join.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinRequiredBranch {
    fork_obligation: RecordId,
    expected_source: Name,
    join_obligation: Option<RecordId>,
    evidence: JoinBranchEvidence,
}

impl JoinRequiredBranch {
    /// Records a fork branch whose producer resolved and supplied its join edge.
    #[must_use]
    pub const fn satisfied(
        fork_obligation: RecordId,
        expected_source: Name,
        join_obligation: RecordId,
        fate: RecordId,
    ) -> Self {
        Self {
            fork_obligation,
            expected_source,
            join_obligation: Some(join_obligation),
            evidence: JoinBranchEvidence::Satisfied { fate },
        }
    }

    /// Records a fork branch that closed before it supplied its join edge.
    #[must_use]
    pub const fn closed(
        fork_obligation: RecordId,
        expected_source: Name,
        join_obligation: Option<RecordId>,
        cause: JoinPathClosure,
    ) -> Self {
        Self {
            fork_obligation,
            expected_source,
            join_obligation,
            evidence: JoinBranchEvidence::Closed { cause },
        }
    }

    /// Records a fork branch stranded by a closed sibling.
    #[must_use]
    pub const fn blocked(
        fork_obligation: RecordId,
        expected_source: Name,
        join_obligation: Option<RecordId>,
        blocked_by: RecordId,
    ) -> Self {
        Self {
            fork_obligation,
            expected_source,
            join_obligation,
            evidence: JoinBranchEvidence::Blocked { blocked_by },
        }
    }

    /// The stable fork-created path identity for this branch.
    #[must_use]
    pub const fn fork_obligation(&self) -> RecordId {
        self.fork_obligation
    }

    /// The statically expected producer for the edge into the join.
    #[must_use]
    pub const fn expected_source(&self) -> &Name {
        &self.expected_source
    }

    /// The admitted edge from the expected producer into the join, if selected.
    #[must_use]
    pub const fn join_obligation(&self) -> Option<RecordId> {
        self.join_obligation
    }

    /// Whether this branch supplied the join edge, closed, or was blocked.
    #[must_use]
    pub const fn evidence(&self) -> JoinBranchEvidence {
        self.evidence
    }
}

/// The result of evaluating all required branches together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinDecisionOutcome {
    /// Every required edge was satisfied and one joined Activation was admitted.
    Eligible { activation: ActivationId },
    /// A branch closed and the listed sibling path tokens were blocked.
    Skipped { blocked_paths: Vec<RecordId> },
}

/// The causal key for one join at one continuation, branch-root set, and visit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JoinDecisionKey {
    continuation: RecordId,
    join_summon: Name,
    fork_obligations: Vec<RecordId>,
    visit: Option<RecordId>,
}

impl JoinDecisionKey {
    /// The owning continuation.
    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    /// The consumer Summon whose inputs derive this join.
    #[must_use]
    pub const fn join_summon(&self) -> &Name {
        &self.join_summon
    }

    /// The unordered set of branch roots required by this join.
    #[must_use]
    pub fn fork_obligations(&self) -> &[RecordId] {
        &self.fork_obligations
    }

    /// The exact visit that scopes this join, when in a bounded cycle.
    #[must_use]
    pub const fn visit(&self) -> Option<RecordId> {
        self.visit
    }
}

/// One immutable AND-join decision over a branch-root set and visit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinDecisionRecord {
    id: RecordId,
    continuation: RecordId,
    join_summon: Name,
    cohort: RecordId,
    visit: Option<RecordId>,
    required_branches: Vec<JoinRequiredBranch>,
    outcome: JoinDecisionOutcome,
    observed_at: ObservationTimestamp,
}

impl JoinDecisionRecord {
    /// Digest domain for canonical `JoinDecision` bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::JoinDecision;
    /// Closed family body schema.
    pub const SCHEMA: i32 = 2;

    /// Creates a join decision with the current observation timestamp.
    ///
    /// # Errors
    ///
    /// Canonicalizes branch order and refuses wrong record families, duplicate
    /// branch identities, inconsistent edge evidence, or an outcome that does
    /// not agree with the recorded branch states.
    pub fn new(
        id: RecordId,
        continuation: &ExecutionContinuationRecord,
        join_summon: Name,
        cohort: RecordId,
        visit: Option<RecordId>,
        required_branches: Vec<JoinRequiredBranch>,
        outcome: JoinDecisionOutcome,
    ) -> Result<Self, RecordDecodeError> {
        Self::new_at(
            id,
            continuation,
            join_summon,
            cohort,
            visit,
            required_branches,
            outcome,
            current_timestamp(),
        )
    }

    /// Creates a join decision with an explicit chronology value.
    ///
    /// # Errors
    ///
    /// Canonicalizes the unordered branch-root set and returns an error when
    /// the identity, branch references, or outcome do not satisfy this
    /// family's closed V1 invariants.
    #[allow(clippy::too_many_arguments)]
    pub fn new_at(
        id: RecordId,
        continuation: &ExecutionContinuationRecord,
        join_summon: Name,
        cohort: RecordId,
        visit: Option<RecordId>,
        mut required_branches: Vec<JoinRequiredBranch>,
        mut outcome: JoinDecisionOutcome,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        // Branch roots are an unordered set in the causal identity. Canonicalize
        // the public constructor's input so caller arrival/order cannot alter
        // either the record bytes or the JoinDecisionKey.
        required_branches.sort_by_key(|branch| branch.fork_obligation.to_string());
        if let JoinDecisionOutcome::Skipped { blocked_paths } = &mut outcome {
            blocked_paths.sort_by_key(ToString::to_string);
        }
        let record = Self {
            id,
            continuation: continuation.id(),
            join_summon,
            cohort,
            visit,
            required_branches,
            outcome,
            observed_at,
        };
        record.validate()?;
        Ok(record)
    }

    /// This record's stable identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The owning continuation.
    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    /// The consumer Summon whose inputs derive this join.
    #[must_use]
    pub const fn join_summon(&self) -> &Name {
        &self.join_summon
    }

    /// The `RouteDecision` that opened this branch set.
    #[must_use]
    pub const fn cohort(&self) -> RecordId {
        self.cohort
    }

    /// The exact cycle visit that scopes this join, when applicable.
    #[must_use]
    pub const fn visit(&self) -> Option<RecordId> {
        self.visit
    }

    /// Fork branches whose expected incoming edges form this AND-join.
    #[must_use]
    pub fn required_branches(&self) -> &[JoinRequiredBranch] {
        &self.required_branches
    }

    /// Whether the join was admitted or skipped after a branch closed.
    #[must_use]
    pub const fn outcome(&self) -> &JoinDecisionOutcome {
        &self.outcome
    }

    /// The join's causal idempotence/divergence key.
    #[must_use]
    pub fn causal_key(&self) -> JoinDecisionKey {
        JoinDecisionKey {
            continuation: self.continuation,
            join_summon: self.join_summon.clone(),
            fork_obligations: self
                .required_branches
                .iter()
                .map(JoinRequiredBranch::fork_obligation)
                .collect(),
            visit: self.visit,
        }
    }

    /// When this immutable decision was observed.
    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
        self.observed_at
    }

    /// Canonical closed V1 body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member("cohort", id_value(self.cohort)),
            member("continuation", id_value(self.continuation)),
            member("id", id_value(self.id)),
            member(
                "join_summon",
                CanonicalJson::string(self.join_summon.as_str()),
            ),
            member("observed_at", timestamp_value(self.observed_at)),
            member("outcome", outcome_value(&self.outcome)),
            member(
                "required_branches",
                CanonicalJson::array(self.required_branches.iter().map(branch_value)),
            ),
        ];
        if let Some(visit) = self.visit {
            members.push(member("visit", id_value(visit)));
        }
        body_with_schema(Self::SCHEMA, members)
    }

    /// Decodes a canonical, closed `JoinDecision` V2 body.
    ///
    /// # Errors
    ///
    /// Returns an error for noncanonical bytes, unknown members or schemas,
    /// invalid typed references, inconsistent branch evidence, or a divergent
    /// outcome.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&value, Self::SCHEMA, |reader| {
            let id = record_identity(reader, RecordKind::JoinDecision)?;
            let continuation =
                typed_reference(reader, "continuation", RecordKind::ExecutionContinuation)?;
            let join_summon = reader.named("join_summon", |value| value.parse::<Name>().ok())?;
            let cohort = typed_reference(reader, "cohort", RecordKind::RouteDecision)?;
            let visit = optional_typed_reference(reader, "visit", RecordKind::LoopVisit)?;
            let required_branches = reader
                .array("required_branches")?
                .iter()
                .map(|item| BodyReader::item("required_branches", item, decode_branch))
                .collect::<Result<Vec<_>, _>>()?;
            let outcome = reader.object("outcome", decode_outcome)?;
            let observed_at = reader.object("observed_at", decode_timestamp)?;
            Ok(Self {
                id,
                continuation,
                join_summon,
                cohort,
                visit,
                required_branches,
                outcome,
                observed_at,
            })
        })?;
        record.validate()?;
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "join_decision",
                "canonical V1 bytes",
            ));
        }
        Ok(record)
    }

    /// This record links typed immutable records rather than copying CAS values.
    pub fn content_references(&self) -> impl Iterator<Item = ContentDigest> {
        std::iter::empty()
    }

    fn validate(&self) -> Result<(), RecordDecodeError> {
        validate_identity(self.id)?;
        validate_reference(
            self.continuation,
            RecordKind::ExecutionContinuation,
            "continuation",
        )?;
        validate_reference(self.cohort, RecordKind::RouteDecision, "cohort")?;
        if let Some(visit) = self.visit {
            validate_reference(visit, RecordKind::LoopVisit, "visit")?;
        }
        if self.required_branches.is_empty() {
            return Err(BodyReader::wrong_shape(
                "required_branches",
                "a non-empty, strictly sorted set of fork obligations",
            ));
        }
        if self
            .required_branches
            .windows(2)
            .any(|pair| pair[0].fork_obligation.to_string() >= pair[1].fork_obligation.to_string())
        {
            return Err(BodyReader::wrong_shape(
                "required_branches",
                "strictly sorted unique fork-obligation identities",
            ));
        }

        let mut join_obligations = Vec::new();
        for branch in &self.required_branches {
            validate_branch(branch)?;
            if let Some(obligation) = branch.join_obligation {
                join_obligations.push(obligation);
            }
        }
        join_obligations.sort_by_key(ToString::to_string);
        if join_obligations.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(BodyReader::wrong_shape(
                "required_branches.join_obligation",
                "distinct admitted join-edge obligations",
            ));
        }

        let closed: Vec<RecordId> = self
            .required_branches
            .iter()
            .filter_map(|branch| match branch.evidence {
                JoinBranchEvidence::Closed { .. } => Some(branch.fork_obligation),
                _ => None,
            })
            .collect();
        let blocked: Vec<RecordId> = self
            .required_branches
            .iter()
            .filter_map(|branch| match branch.evidence {
                JoinBranchEvidence::Blocked { .. } => Some(branch.fork_obligation),
                _ => None,
            })
            .collect();
        for branch in &self.required_branches {
            if let JoinBranchEvidence::Blocked { blocked_by } = branch.evidence
                && (blocked_by == branch.fork_obligation || !closed.contains(&blocked_by))
            {
                return Err(BodyReader::wrong_shape(
                    "required_branches.evidence.blocked_by",
                    "a different required fork obligation with closed evidence",
                ));
            }
        }

        match &self.outcome {
            JoinDecisionOutcome::Eligible { .. } => {
                if self.required_branches.iter().any(|branch| {
                    branch.join_obligation.is_none()
                        || !matches!(branch.evidence, JoinBranchEvidence::Satisfied { .. })
                }) {
                    return Err(BodyReader::wrong_shape(
                        "outcome",
                        "eligible only when every required branch has a satisfied admitted join edge",
                    ));
                }
            }
            JoinDecisionOutcome::Skipped { blocked_paths } => {
                validate_record_id_set(blocked_paths, "outcome.blocked_paths")?;
                if closed.is_empty()
                    || *blocked_paths != blocked
                    || self.required_branches.iter().any(|branch| {
                        matches!(branch.evidence, JoinBranchEvidence::Satisfied { .. })
                    })
                {
                    return Err(BodyReader::wrong_shape(
                        "outcome.blocked_paths",
                        "the exact sorted blocked branch set, with every other branch closed, for a skipped join",
                    ));
                }
            }
        }
        Ok(())
    }
}

fn validate_identity(id: RecordId) -> Result<(), RecordDecodeError> {
    validate_reference(id, RecordKind::JoinDecision, "id")
}

fn validate_branch(branch: &JoinRequiredBranch) -> Result<(), RecordDecodeError> {
    validate_fork_obligation(branch.fork_obligation)?;
    if let Some(obligation) = branch.join_obligation {
        validate_reference(
            obligation,
            RecordKind::EdgeObligation,
            "required_branches.join_obligation",
        )?;
    }
    match branch.evidence {
        JoinBranchEvidence::Satisfied { fate } => {
            if !matches!(
                fate.kind(),
                RecordKind::ActivationResolution | RecordKind::Capture
            ) {
                return Err(BodyReader::wrong_shape(
                    "required_branches.evidence.fate",
                    "the producer's ActivationResolution or boundary Capture fate",
                ));
            }
            if branch.join_obligation.is_none() {
                return Err(BodyReader::wrong_shape(
                    "required_branches.join_obligation",
                    "an admitted edge for a satisfied branch",
                ));
            }
        }
        JoinBranchEvidence::Closed { cause } => match cause {
            JoinPathClosure::RouteDecision { decision } => validate_reference(
                decision,
                RecordKind::RouteDecision,
                "required_branches.evidence.cause.decision",
            )?,
            JoinPathClosure::TerminalDisposition { disposition } => validate_reference(
                disposition,
                RecordKind::TerminalDisposition,
                "required_branches.evidence.cause.disposition",
            )?,
            JoinPathClosure::ResolvedTerminal { resolution } => validate_reference(
                resolution,
                RecordKind::ActivationResolution,
                "required_branches.evidence.cause.resolution",
            )?,
        },
        JoinBranchEvidence::Blocked { blocked_by } => validate_reference(
            blocked_by,
            RecordKind::EdgeObligation,
            "required_branches.evidence.blocked_by",
        )?,
    }
    Ok(())
}

fn validate_record_id_set(ids: &[RecordId], member: &str) -> Result<(), RecordDecodeError> {
    if ids.iter().any(|id| id.kind() != RecordKind::EdgeObligation)
        || ids
            .windows(2)
            .any(|pair| pair[0].to_string() >= pair[1].to_string())
    {
        return Err(BodyReader::wrong_shape(
            member,
            "strictly sorted unique EdgeObligation record identities",
        ));
    }
    Ok(())
}

fn validate_reference(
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

fn validate_fork_obligation(id: RecordId) -> Result<(), RecordDecodeError> {
    let expected = RecordKind::EdgeObligation;
    let member = "required_branches.fork_obligation";
    validate_reference(id, expected, member)
}

fn is_satisfied_fate(id: RecordId) -> bool {
    id.kind() == RecordKind::ActivationResolution || id.kind() == RecordKind::Capture
}

fn id_value(id: RecordId) -> CanonicalJson {
    CanonicalJson::string(id.to_string())
}

fn typed_reference(
    reader: &BodyReader<'_>,
    field: &str,
    kind: RecordKind,
) -> Result<RecordId, RecordDecodeError> {
    reader.named(field, |value| {
        value
            .parse::<RecordId>()
            .ok()
            .filter(|id| id.kind() == kind)
    })
}

fn optional_typed_reference(
    reader: &BodyReader<'_>,
    field: &str,
    kind: RecordKind,
) -> Result<Option<RecordId>, RecordDecodeError> {
    let Some(value) = reader.optional_text(field)? else {
        return Ok(None);
    };
    match value.parse::<RecordId>() {
        Ok(id) if id.kind() == kind => Ok(Some(id)),
        _ => Err(RecordDecodeError::UnreadableValue {
            member: field.to_owned(),
            value: value.to_owned(),
        }),
    }
}

fn branch_value(branch: &JoinRequiredBranch) -> CanonicalJson {
    let mut members = vec![
        member(
            "expected_source",
            CanonicalJson::string(branch.expected_source.as_str()),
        ),
        member("fork_obligation", id_value(branch.fork_obligation)),
        member("state", evidence_value(branch.evidence)),
    ];
    if let Some(obligation) = branch.join_obligation {
        members.push(member("join_obligation", id_value(obligation)));
    }
    CanonicalJson::object_of_distinct_members(members)
}

fn decode_branch(reader: &BodyReader<'_>) -> Result<JoinRequiredBranch, RecordDecodeError> {
    Ok(JoinRequiredBranch {
        fork_obligation: typed_reference(reader, "fork_obligation", RecordKind::EdgeObligation)?,
        expected_source: reader.named("expected_source", |value| value.parse::<Name>().ok())?,
        join_obligation: optional_typed_reference(
            reader,
            "join_obligation",
            RecordKind::EdgeObligation,
        )?,
        evidence: reader.object("state", decode_evidence)?,
    })
}

fn evidence_value(evidence: JoinBranchEvidence) -> CanonicalJson {
    let members = match evidence {
        JoinBranchEvidence::Satisfied { fate } => vec![
            member("kind", CanonicalJson::string("satisfied")),
            member("fate", id_value(fate)),
        ],
        JoinBranchEvidence::Closed { cause } => {
            let (kind, record_member, record) = match cause {
                JoinPathClosure::RouteDecision { decision } => {
                    ("route_decision", "decision", decision)
                }
                JoinPathClosure::TerminalDisposition { disposition } => {
                    ("terminal_disposition", "disposition", disposition)
                }
                JoinPathClosure::ResolvedTerminal { resolution } => {
                    ("resolved_terminal", "resolution", resolution)
                }
            };
            vec![
                member("cause", CanonicalJson::string(kind)),
                member("kind", CanonicalJson::string("closed")),
                member(record_member, id_value(record)),
            ]
        }
        JoinBranchEvidence::Blocked { blocked_by } => vec![
            member("blocked_by", id_value(blocked_by)),
            member("kind", CanonicalJson::string("blocked")),
        ],
    };
    CanonicalJson::object_of_distinct_members(members)
}

fn decode_evidence(reader: &BodyReader<'_>) -> Result<JoinBranchEvidence, RecordDecodeError> {
    match reader.text("kind")? {
        "satisfied" => {
            let fate = reader.named("fate", |text| {
                text.parse::<RecordId>()
                    .ok()
                    .filter(|id| is_satisfied_fate(*id))
            })?;
            Ok(JoinBranchEvidence::Satisfied { fate })
        }
        "closed" => {
            let cause_kind = reader.text("cause")?;
            let cause = match cause_kind {
                "route_decision" => JoinPathClosure::RouteDecision {
                    decision: typed_reference(reader, "decision", RecordKind::RouteDecision)?,
                },
                "terminal_disposition" => {
                    let d =
                        typed_reference(reader, "disposition", RecordKind::TerminalDisposition)?;
                    JoinPathClosure::TerminalDisposition { disposition: d }
                }
                "resolved_terminal" => {
                    let r =
                        typed_reference(reader, "resolution", RecordKind::ActivationResolution)?;
                    JoinPathClosure::ResolvedTerminal { resolution: r }
                }
                value => {
                    return Err(RecordDecodeError::UnreadableValue {
                        member: "state.cause".to_owned(),
                        value: value.to_owned(),
                    });
                }
            };
            Ok(JoinBranchEvidence::Closed { cause })
        }
        "blocked" => Ok(JoinBranchEvidence::Blocked {
            blocked_by: typed_reference(reader, "blocked_by", RecordKind::EdgeObligation)?,
        }),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "state.kind".to_owned(),
            value: value.to_owned(),
        }),
    }
}

fn outcome_value(outcome: &JoinDecisionOutcome) -> CanonicalJson {
    match outcome {
        JoinDecisionOutcome::Eligible { activation } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("activation", CanonicalJson::string(activation.to_string())),
                member("kind", CanonicalJson::string("eligible")),
            ])
        }
        JoinDecisionOutcome::Skipped { blocked_paths } => {
            CanonicalJson::object_of_distinct_members(vec![
                member(
                    "blocked_paths",
                    CanonicalJson::array(blocked_paths.iter().copied().map(id_value)),
                ),
                member("kind", CanonicalJson::string("skipped")),
            ])
        }
    }
}

fn decode_outcome(reader: &BodyReader<'_>) -> Result<JoinDecisionOutcome, RecordDecodeError> {
    match reader.text("kind")? {
        "eligible" => Ok(JoinDecisionOutcome::Eligible {
            activation: reader.named("activation", |value| value.parse::<ActivationId>().ok())?,
        }),
        "skipped" => Ok(JoinDecisionOutcome::Skipped {
            blocked_paths: reader
                .array("blocked_paths")?
                .iter()
                .map(|value| {
                    value
                        .text()
                        .and_then(|value| {
                            value
                                .parse::<RecordId>()
                                .ok()
                                .filter(|id| id.kind() == RecordKind::EdgeObligation)
                        })
                        .ok_or_else(|| {
                            BodyReader::wrong_shape(
                                "outcome.blocked_paths",
                                "EdgeObligation record identities",
                            )
                        })
                })
                .collect::<Result<Vec<_>, _>>()?,
        }),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "outcome.kind".to_owned(),
            value: value.to_owned(),
        }),
    }
}

#[cfg(test)]
#[path = "join_decision_record/tests.rs"]
mod tests;
