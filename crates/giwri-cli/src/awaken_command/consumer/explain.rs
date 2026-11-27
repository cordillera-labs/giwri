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
    AdmissionFault, AdmissionMiss, AdmissionProjection, ConsumerScheduler, FactFamily,
    LeafAnnotation,
};
use giwri_protocol::{
    OverlayActivation, OverlayAdmission, OverlayExhaustion, OverlayResult, OverlayVisit,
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
    derived(content, branch, project_root, |derivation| {
        Ok(derivation.outcome)
    })
}

/// What the runtime overlay (plan §7.4) reads off one recorded branch
/// beside `report`'s outcome, which it carries unchanged: the pinned
/// definition's static topology, every visit and every admitted
/// Activation, each sorted by visit path and node.
pub(crate) struct BranchOverlay {
    pub(crate) topology: giwri_protocol::StaticTopology,
    pub(crate) outcome: OutcomeReport,
    pub(crate) visits: Vec<OverlayVisit>,
    pub(crate) activations: Vec<OverlayActivation>,
}

/// The runtime overlay's derivation of one recorded branch, under the same
/// pinned plan, projection and frontier as [`branch_outcome`]. `admission`
/// renders an admitted Activation's recorded `AdmissionDecision`.
pub(crate) fn branch_overlay(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    project_root: &Path,
    admission: &dyn Fn(RecordId) -> OverlayAdmission,
) -> Result<BranchOverlay, GiwriError> {
    derived(content, branch, project_root, |derivation| {
        let Derivation {
            pinned,
            recovered,
            held,
            outcome,
        } = derivation;
        let plan = pinned.validated.execution_plan();
        let visits = overlay_visits(plan, &recovered, &outcome);
        let timing = pinned.validated.timing_dependent_inputs();
        let mut activations: Vec<OverlayActivation> = recovered
            .facts
            .ids()
            .iter()
            .filter_map(|id| {
                let fact = recovered.facts.fact(*id)?;
                (fact.family == FactFamily::Activation).then_some((*id, fact))
            })
            .map(|(id, fact)| {
                let node = &plan.nodes()[fact.node].name;
                let state = match (&fact.result, held.contains(&id)) {
                    (Some(_), _) => "settled",
                    (None, true) => "held",
                    (None, false) => "active",
                };
                OverlayActivation {
                    activation: id.to_string(),
                    node: node.to_string(),
                    scope: scope_text(plan, &fact.scope),
                    state: state.to_owned(),
                    result: fact.result.as_ref().map(|result| OverlayResult {
                        fate: recovered
                            .fates
                            .get(&id)
                            .expect("a settled Activation's fate is read beside its result")
                            .0
                            .to_string(),
                        disposition: result.disposition.key().to_owned(),
                        outcomes: result
                            .labels
                            .as_ref()
                            .map(|labels| labels.iter().map(ToString::to_string).collect()),
                    }),
                    admission: admission(id),
                    timing_dependent: timing
                        .iter()
                        .filter(|(summon, _)| summon == node)
                        .map(|(_, position)| *position)
                        .collect(),
                }
            })
            .collect();
        activations.sort_by(|left, right| {
            path_key(&left.scope)
                .cmp(&path_key(&right.scope))
                .then_with(|| left.node.cmp(&right.node))
        });
        Ok(BranchOverlay {
            topology: crate::graph_command::static_topology(pinned.validated.topology()),
            outcome,
            visits,
            activations,
        })
    })
}

/// A rendered visit path as a sortable key: each step's entry and ordinal,
/// so `review#10` follows `review#9`.
pub(crate) fn path_key(path: &str) -> Vec<(&str, u32)> {
    path.split('/')
        .filter(|step| !step.is_empty())
        .map(|step| {
            let (entry, ordinal) = step
                .rsplit_once('#')
                .expect("a rendered visit step is `entry#ordinal`");
            (
                entry,
                ordinal
                    .parse()
                    .expect("a rendered visit ordinal is a number"),
            )
        })
        .collect()
}

/// Whether `scope` is `path` or lies within it.
fn within(scope: &str, path: &str) -> bool {
    scope
        .strip_prefix(path)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Every recorded visit with its status (plan §7.4, "the visit tree"),
/// read off the projection and `report`'s own leaves and claimants.
fn overlay_visits(
    plan: &ConsumerExecutionPlan,
    recovered: &super::Recovered,
    outcome: &OutcomeReport,
) -> Vec<OverlayVisit> {
    let facts = &recovered.facts;
    let live: Vec<&str> = outcome
        .claimants
        .iter()
        .filter(|claimant| claimant.class != "closed")
        .map(|claimant| claimant.scope.as_str())
        .collect();
    let mut visits: Vec<OverlayVisit> = recovered
        .visits
        .iter()
        .map(|(path, record)| {
            let (loop_index, ordinal) = *path.last().expect("a visit path names its visit");
            let parent = &path[..path.len() - 1];
            let mut next = parent.to_vec();
            next.push((loop_index, ordinal + 1));
            // A sibling visit of the same loop in the same parent visit.
            let sibling = |scope: &[(usize, u32)]| {
                scope.len() >= path.len()
                    && scope[..parent.len()] == *parent
                    && scope[parent.len()].0 == loop_index
            };
            let inside = |scope: &[(usize, u32)]| scope.starts_with(path);
            let mut exhaustion = None;
            let mut exited_by = std::collections::BTreeSet::new();
            for id in facts.ids() {
                let fact = facts.fact(*id).expect("a projection lists only its facts");
                match fact.family {
                    FactFamily::Exhaustion if fact.scope == *path => {
                        exhaustion = Some(OverlayExhaustion {
                            fact: id.to_string(),
                            handled: !outcome
                                .leaves
                                .iter()
                                .any(|leaf| leaf.fact == id.to_string()),
                        });
                    }
                    FactFamily::Activation
                        if !sibling(&fact.scope)
                            && fact.anchors.iter().any(|anchor| {
                                facts
                                    .fact(*anchor)
                                    .is_some_and(|anchored| inside(&anchored.scope))
                            }) =>
                    {
                        exited_by.insert(plan.nodes()[fact.node].name.to_string());
                    }
                    _ => {}
                }
            }
            let path_text = scope_text(plan, path);
            let next_text = scope_text(plan, &next);
            let status = if exhaustion.is_some() {
                "exhausted"
            } else if recovered.visits.contains_key(&next) {
                "continued"
            } else if !exited_by.is_empty() {
                "exited"
            } else if live
                .iter()
                .any(|scope| within(scope, &path_text) || within(scope, &next_text))
            {
                "running"
            } else {
                "ended"
            };
            OverlayVisit {
                path: path_text,
                visit: record.id().to_string(),
                entry: plan.nodes()[plan.loops()[loop_index].entry]
                    .name
                    .to_string(),
                ordinal,
                parent: (!parent.is_empty()).then(|| scope_text(plan, parent)),
                budget: record.budget(),
                status: status.to_owned(),
                exited_by: exited_by.into_iter().collect(),
                exhaustion,
            }
        })
        .collect();
    visits.sort_by(|left, right| path_key(&left.path).cmp(&path_key(&right.path)));
    visits
}

/// One recorded branch's derivation under its pinned run.
struct Derivation {
    pinned: PinnedRun,
    recovered: super::Recovered,
    held: HashSet<RecordId>,
    outcome: OutcomeReport,
}

/// Derives one recorded branch's projection and §6 outcome under the run's
/// pinned plan, and hands them to `then`.
fn derived<T>(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    project_root: &Path,
    then: impl FnOnce(Derivation) -> Result<T, GiwriError>,
) -> Result<T, GiwriError> {
    let pinned = PinnedRun::load(content, branch, project_root)?;
    let plan = pinned.validated.execution_plan();
    let ritual = pinned.validated.ritual();
    let recovered =
        recovered_projection(content, branch, plan, ritual).admitted_at(project_root)?;
    let held = held(branch, ritual);
    let outcome = {
        let scheduler = pinned.scheduler().admitted_at(project_root)?;
        outcome(
            &scheduler,
            plan,
            &recovered.facts,
            &held,
            branch.loop_visits(),
        )
        .admitted_at(project_root)?
    };
    then(Derivation {
        pinned,
        recovered,
        held,
        outcome,
    })
}

#[cfg(test)]
mod tests {
    use super::{path_key, within};

    #[test]
    fn a_visit_path_is_ordered_and_contained_by_its_steps() {
        assert_eq!(path_key(""), []);
        assert!(path_key("review#9") < path_key("review#10"));
        assert!(path_key("outer#1/inner#2") < path_key("outer#2"));
        assert!(within("outer#1", "outer#1"));
        assert!(within("outer#1/inner#1", "outer#1"));
        assert!(!within("review#10", "review#1"));
        assert!(!within("", "review#1"));
    }
}
