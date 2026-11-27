//! A consumer-declared branch's outcome, as `awaken`, `resume` and `report`
//! state it: plan §6's derived frontier and leaves, computed by the
//! scheduler from the projection of the branch's immutable facts and
//! rendered with the pinned plan's names and visit paths. Nothing here is
//! stored, so the three commands cannot disagree about one projection.

use super::{GiwriError, Located, PinnedRun, is_publish, recovered_projection};
use crate::awaken_command::report::{ClaimantMiss, ClaimantReport, LeafReport, OutcomeReport};
use giwri_domain::{RecordId, RecordKind};
use giwri_engine::LoopVisitRecord;
use giwri_engine::consumer_admission::{
    AdmissionFault, AdmissionMiss, AdmissionProjection, ConsumerScheduler, LeafAnnotation,
};
use giwri_ritual::ConsumerExecutionPlan;
use giwri_store::{ContentStore, LocalObjectStore};
use std::collections::HashSet;
use std::path::Path;

/// A visit path as `giwri graph`, `why` and `report` name it: each
/// enclosing loop's entry and ordinal, outermost first (`prep#2/plan#1`),
/// empty at the root.
pub(in crate::awaken_command) fn scope_text(
    plan: &ConsumerExecutionPlan,
    scope: &[(usize, u32)],
) -> String {
    scope
        .iter()
        .map(|(loop_index, ordinal)| {
            format!(
                "{}#{ordinal}",
                plan.nodes()[plan.loops()[*loop_index].entry].name
            )
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The report of one projection: its derived leaves and claimants, with
/// `held` naming the Activations an ambiguity holds open.
pub(super) fn outcome<'v>(
    scheduler: &ConsumerScheduler<'_>,
    plan: &ConsumerExecutionPlan,
    facts: &AdmissionProjection,
    held: &HashSet<RecordId>,
    visits: impl IntoIterator<Item = &'v LoopVisitRecord>,
) -> Result<OutcomeReport, AdmissionFault> {
    let frontier = scheduler.frontier(facts, held)?;
    let name = |node: usize| plan.nodes()[node].name.to_string();
    let leaves = frontier
        .leaves
        .iter()
        .map(|leaf| {
            let fact = facts
                .fact(leaf.fact)
                .expect("a leaf is a fact of the projection it was derived from");
            let (stranded_by, unsatisfied) = match &leaf.annotation {
                Some(LeafAnnotation::Stranded { claimant }) => (Some(name(*claimant)), Vec::new()),
                Some(LeafAnnotation::Unsatisfied { gaps }) => (
                    None,
                    gaps.iter()
                        .map(|(consumer, slot)| {
                            format!("{}:{}.{slot}", name(*consumer), name(fact.node))
                        })
                        .collect(),
                ),
                None => (None, Vec::new()),
            };
            LeafReport {
                fact: leaf.fact.to_string(),
                node: name(fact.node),
                scope: scope_text(plan, &fact.scope),
                class: leaf.class.keyword().to_owned(),
                stranded_by,
                unsatisfied,
            }
        })
        .collect();
    let claimants = frontier
        .claimants
        .iter()
        .map(|claimant| ClaimantReport {
            summon: name(claimant.node),
            kind: claimant.kind.keyword().to_owned(),
            scope: scope_text(plan, &claimant.scope),
            class: claimant.class.keyword().to_owned(),
            activation: claimant.activation.map(|id| id.to_string()),
            misses: claimant
                .misses
                .iter()
                .map(|(alternative, miss)| {
                    explain_miss(plan, facts, claimant.node, *alternative, miss)
                })
                .collect(),
        })
        .collect();
    Ok(OutcomeReport::of_consumer(
        super::super::report::cycle_progress(visits),
        leaves,
        claimants,
    ))
}

/// One miss, as the report states it.
fn explain_miss(
    plan: &ConsumerExecutionPlan,
    facts: &AdmissionProjection,
    consumer: usize,
    alternative: usize,
    miss: &AdmissionMiss,
) -> ClaimantMiss {
    let name = |node: usize| plan.nodes()[node].name.as_str();
    let node = &plan.nodes()[consumer];
    let (kind, fact, statement) = match miss {
        AdmissionMiss::Unselected => (
            "unselected",
            None,
            format!("entry '{}' was not selected for this invocation", node.name),
        ),
        AdmissionMiss::NoOccurrence { producer } => (
            "no_occurrence",
            None,
            format!(
                "no settled '{}' this claimant can anchor on or reach",
                name(*producer)
            ),
        ),
        AdmissionMiss::ConditionFalse { fact, .. } => {
            let settled = facts
                .fact(*fact)
                .expect("a miss names a fact of the projection it was evaluated on");
            let result = settled
                .result
                .as_ref()
                .expect("a false condition was evaluated on a settled fact");
            let labels: Vec<&str> = result
                .labels
                .iter()
                .flatten()
                .map(giwri_grammar::Name::as_str)
                .collect();
            (
                "condition_false",
                Some(fact.to_string()),
                format!(
                    "the condition on '{}' is false: it settled '{}' with outcomes [{}]",
                    name(settled.node),
                    result.disposition.key(),
                    labels.join(", ")
                ),
            )
        }
        AdmissionMiss::NotContinuing => (
            "not_continuing",
            None,
            "continuation-only, and its visit does not continue".to_owned(),
        ),
        AdmissionMiss::VisitBudget { budget } => (
            "visit_budget",
            None,
            format!("the next visit would pass the loop's budget of {budget}"),
        ),
        AdmissionMiss::StateUnavailable { state } => (
            "state_unavailable",
            None,
            format!(
                "state '{}' has no resolved selected source",
                node.states[*state].name
            ),
        ),
        AdmissionMiss::InputUnavailable { input } => (
            "input_unavailable",
            None,
            format!(
                "required input {input} from '{}' cannot be pinned",
                name(
                    node.inputs[*input]
                        .source
                        .producer()
                        .expect("only an input read from a producer can be unpinnable")
                )
            ),
        ),
    };
    ClaimantMiss {
        alternative,
        kind: kind.to_owned(),
        fact,
        statement,
    }
}

/// The unsettled Activations an ambiguity holds open: an `unsafe`
/// ambiguous Waking, or a Publish with no recorded outcome (plan §6).
fn held(
    branch: &giwri_engine::BranchRecovery,
    ritual: &giwri_grammar::ConsumerRitual,
) -> HashSet<RecordId> {
    branch
        .frontier()
        .blocked()
        .chain(super::super::resume::unresolved_publish_activations(
            branch,
            |summon| is_publish(ritual, summon),
        ))
        .map(|frontier| {
            RecordId::new(RecordKind::Activation, frontier.activation().as_uuid())
                .expect("an ActivationId is a UUIDv7")
        })
        .collect()
}

/// `report`'s outcome of one recorded consumer-declared branch, derived
/// under the run's pinned plan from the selected lineage's facts alone.
/// `project_root` locates a refusal.
pub(crate) fn branch_outcome(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    project_root: &Path,
) -> Result<OutcomeReport, GiwriError> {
    let pinned = PinnedRun::load(content, branch, project_root)?;
    let plan = pinned.validated.execution_plan();
    let ritual = pinned.validated.ritual();
    let scheduler = pinned.scheduler().admitted_at(project_root)?;
    let recovered =
        recovered_projection(content, branch, plan, ritual).admitted_at(project_root)?;
    outcome(
        &scheduler,
        plan,
        &recovered.facts,
        &held(branch, ritual),
        branch.loop_visits(),
    )
    .admitted_at(project_root)
}
