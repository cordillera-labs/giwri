//! A consumer-declared branch's outcome, as `invoke`, `resume` and `report`
//! state it: plan §6's derived frontier and leaves, computed by the
//! scheduler from the projection of the branch's immutable facts and
//! rendered with the pinned plan's names and visit paths. Nothing here is
//! stored, so the three commands cannot disagree about one projection.

use super::{Fates, GiwriError, Located, PinnedRun, is_publish, recovered_projection};
use crate::awaken_command::report::{
    ClaimantMiss, ClaimantReport, LeafReport, OutcomeReport, UnclaimedReport,
};
use giwri_domain::{Disposition, RecordId, RecordKind};
use giwri_engine::LoopVisitRecord;
use giwri_engine::consumer_admission::{
    AdmissionFault, AdmissionMiss, AdmissionProjection, ConsumerFact, ConsumerScheduler,
    FactFamily, LeafAnnotation, LeafClass, VisitPath,
};
use giwri_protocol::{
    OverlayActivation, OverlayAdmission, OverlayAttempts, OverlayFailedStep, OverlayResult,
    OverlayReused, OverlaySpentLoop, OverlayVisit, OverlayWentWrong,
};
use giwri_ritual::ConsumerExecutionPlan;
use giwri_store::{ContentStore, LocalObjectStore};
use std::collections::{HashMap, HashSet};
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

/// The report of one projection: its derived leaves, unclaimed facts and
/// claimants, with `held` naming the Activations an ambiguity holds open,
/// and `ends` what each settled Activation's records say beside its fact.
pub(super) fn outcome(
    scheduler: &ConsumerScheduler<'_>,
    plan: &ConsumerExecutionPlan,
    facts: &AdmissionProjection,
    held: &HashSet<RecordId>,
    visits: &HashMap<VisitPath, LoopVisitRecord>,
    ends: Ends<'_>,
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
    let unclaimed = frontier
        .unclaimed
        .iter()
        .map(|id| {
            let fact = facts
                .fact(*id)
                .expect("an unclaimed fact is a fact of the projection it was derived from");
            UnclaimedReport {
                fact: id.to_string(),
                node: name(fact.node),
                scope: scope_text(plan, &fact.scope),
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
    let terminal: HashSet<RecordId> = frontier
        .leaves
        .iter()
        .filter(|leaf| leaf.class != LeafClass::Success)
        .map(|leaf| leaf.fact)
        .collect();
    Ok(OutcomeReport::of_consumer(
        super::super::report::cycle_progress(visits.values()),
        frontier.quiescent(),
        leaves,
        unclaimed,
        claimants,
        went_wrong(plan, facts, &terminal, visits, ends),
    )
    .reusing(reused(ends.fates)))
}

/// The resolution a settled Activation's result was substituted from.
fn source(fates: &Fates, activation: RecordId) -> Option<RecordId> {
    fates.get(&activation)?.1.as_ref()?.source
}

/// How many of the settled Activations reused an earlier result.
fn reused(fates: &Fates) -> Option<OverlayReused> {
    let steps = fates
        .keys()
        .filter(|activation| source(fates, **activation).is_some())
        .count();
    (steps > 0).then_some(OverlayReused {
        steps,
        of: fates.len(),
    })
}

/// What the records say of each settled Activation beside its fact.
#[derive(Clone, Copy)]
pub(super) struct Ends<'a> {
    /// Each settled Activation's fate and, when it resolved, its values.
    pub(super) fates: &'a Fates,
    /// The governing `WakingResult` of each attempted Activation.
    pub(super) attempts: &'a HashMap<RecordId, super::Governing>,
    pub(super) populations: &'a super::mapped::Populations,
}

/// What went wrong in the final state of `facts`: a fact in the last recorded
/// visit of every loop around it, or one of the unsuccessful `leaves`, which
/// nothing followed wherever it is. Sorted, so that it does not depend on the
/// order in which the run's steps completed.
fn went_wrong(
    plan: &ConsumerExecutionPlan,
    facts: &AdmissionProjection,
    leaves: &HashSet<RecordId>,
    visits: &HashMap<VisitPath, LoopVisitRecord>,
    ends: Ends<'_>,
) -> OverlayWentWrong {
    // The highest visit of each loop, in each enclosing visit.
    type Loop<'a> = (&'a [(usize, u32)], usize);
    let mut last: HashMap<Loop<'_>, u32> = HashMap::new();
    for path in visits.keys() {
        let ((loop_index, ordinal), parent) =
            path.split_last().expect("a visit path names its visit");
        let highest = last.entry((parent, *loop_index)).or_default();
        *highest = (*highest).max(*ordinal);
    }
    let stands = |scope: &VisitPath| {
        scope
            .iter()
            .enumerate()
            .all(|(depth, (index, ordinal))| last[&(&scope[..depth], *index)] == *ordinal)
    };
    let place = |fact: &ConsumerFact| {
        (
            plan.nodes()[fact.node].name.to_string(),
            scope_text(plan, &fact.scope),
        )
    };
    let mut admitted: HashMap<(String, String), usize> = HashMap::new();
    let mut steps: Vec<OverlayFailedStep> = Vec::new();
    let mut loops = Vec::new();
    for id in facts.ids() {
        let fact = facts.fact(*id).expect("a projection lists only its facts");
        let terminal = leaves.contains(id);
        let member = (fact.family == FactFamily::Activation)
            .then(|| fact.occurrences.first())
            .flatten();
        if member.is_some() {
            *admitted.entry(place(fact)).or_default() += 1;
        }
        if !terminal && !stands(&fact.scope) {
            continue;
        }
        let disposition = fact.result.as_ref().map(|result| result.disposition);
        match (fact.family, disposition) {
            (FactFamily::Exhaustion, _) => loops.push(OverlaySpentLoop {
                entry: plan.nodes()
                    [plan.loops()[fact.scope.last().expect("a final visit").0].entry]
                    .name
                    .to_string(),
                scope: scope_text(plan, &fact.scope),
                budget: visits[&fact.scope].budget(),
            }),
            (FactFamily::Activation | FactFamily::Expansion, Some(disposition))
                if disposition != Disposition::Resolved
                    && (terminal || disposition != Disposition::Cancelled) =>
            {
                let (node, scope) = place(fact);
                let disposition = disposition.key().to_owned();
                let exit_code = ends
                    .attempts
                    .get(id)
                    .and_then(|attempt| attempt.conditions.exit_code());
                let key = member.map(|member| ends.populations.key(*member).to_owned());
                let alike = steps.iter_mut().find(|step| {
                    (&step.node, &step.scope, &step.disposition, step.exit_code)
                        == (&node, &scope, &disposition, exit_code)
                });
                if let Some(alike) = alike {
                    alike.members.extend(key);
                } else {
                    steps.push(OverlayFailedStep {
                        node,
                        scope,
                        disposition,
                        exit_code,
                        members: key.into_iter().collect(),
                        population: None,
                    });
                }
            }
            _ => {}
        }
    }
    for step in &mut steps {
        step.members.sort();
        step.population = admitted
            .get(&(step.node.clone(), step.scope.clone()))
            .copied();
    }
    steps.sort_by(|left, right| {
        path_key(&left.scope)
            .cmp(&path_key(&right.scope))
            .then_with(|| left.node.cmp(&right.node))
            .then_with(|| left.disposition.cmp(&right.disposition))
            .then_with(|| left.exit_code.cmp(&right.exit_code))
    });
    loops.sort_by(|left, right| path_key(&left.scope).cmp(&path_key(&right.scope)));
    OverlayWentWrong { steps, loops }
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
    /// The run the branch was derived under.
    pub(crate) pinned: PinnedRun,
    /// Each recorded `GroupStop`'s settled members whose result matches
    /// the group's `stop-on`: what fired it.
    pub(crate) stopping: Vec<(RecordId, Vec<RecordId>)>,
}

/// The runtime overlay's derivation of one recorded branch, under the same
/// pinned plan, projection and frontier as [`branch_outcome`]. `admission`
/// renders an admitted Activation's recorded `AdmissionDecision`, and
/// `caches` the caches its attempts did not publish.
pub(crate) fn branch_overlay(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    project_root: &Path,
    admission: &dyn Fn(RecordId) -> OverlayAdmission,
    caches: &dyn Fn(RecordId) -> Vec<String>,
) -> Result<BranchOverlay, GiwriError> {
    derived(content, branch, project_root, |derivation| {
        let Derivation {
            pinned,
            recovered,
            held,
            outcome,
        } = derivation;
        let plan = pinned.validated.execution_plan();
        let summons = &pinned.validated.ritual().summons;
        let visits = overlay_visits(plan, &recovered);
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
                    member: fact
                        .occurrences
                        .first()
                        .map(|occurrence| recovered.populations.overlay_member(*occurrence)),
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
                        exit_code: recovered
                            .attempts
                            .get(&id)
                            .and_then(|attempt| attempt.conditions.exit_code()),
                    }),
                    reused_from: source(&recovered.fates, id).map(|source| source.to_string()),
                    attempts: recovered
                        .wakings
                        .get(&id)
                        .filter(|wakings| wakings.len() > 1)
                        .map(|wakings| OverlayAttempts {
                            made: u32::try_from(wakings.len())
                                .expect("an Activation has no more Wakings than ordinals"),
                            permitted: summons[node]
                                .retry
                                .as_ref()
                                .map(giwri_grammar::RetryPolicy::attempts),
                        }),
                    caches: caches(id),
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
                .then_with(|| key(left).cmp(&key(right)))
        });
        let stopping = stopping_members(plan, &recovered);
        Ok(BranchOverlay {
            topology: crate::graph_command::static_topology(
                pinned.validated.topology(),
                pinned.normalized_definition,
            ),
            outcome,
            visits,
            activations,
            pinned,
            stopping,
        })
    })
}

/// The mapped key of the member an Activation runs.
fn key(activation: &OverlayActivation) -> Option<&str> {
    activation.member.as_ref().map(|member| member.key.as_str())
}

/// Each recorded stop's members whose settled, uncancelled result matches
/// the group's `stop-on` ([`giwri_ritual::matches_stop_on`], the validator's
/// own criterion), in recorded order: the members that fired it.
fn stopping_members(
    plan: &ConsumerExecutionPlan,
    recovered: &super::Recovered,
) -> Vec<(RecordId, Vec<RecordId>)> {
    let facts = &recovered.facts;
    let mut stopping: Vec<(RecordId, Vec<RecordId>)> = recovered
        .stops
        .iter()
        .map(|((node, scope, anchors), stop)| {
            let cohort = plan.nodes()[*node]
                .cohort
                .as_ref()
                .expect("a stop is recorded for a group");
            let rule = cohort
                .fail_fast
                .as_ref()
                .expect("a stopped group declares fail-fast");
            let members = facts
                .ids()
                .iter()
                .filter(|id| {
                    let fact = facts.fact(**id).expect("a projection lists only its facts");
                    fact.family == FactFamily::Activation
                        && plan.nodes()[fact.node].group_of == Some(*node)
                        && fact.scope == *scope
                        && fact.anchors == *anchors
                        && fact.result.as_ref().is_some_and(|result| {
                            result.disposition != giwri_domain::Disposition::Cancelled
                                && giwri_ritual::matches_stop_on(rule, &result.member_result())
                        })
                })
                .copied()
                .collect();
            (*stop, members)
        })
        .collect();
    stopping.sort_by_key(|(stop, _)| stop.to_string());
    stopping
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

/// Every recorded visit with the statuses its facts establish (plan §7.4,
/// "the visit tree"), read off the projection alone: a visit is never
/// called running or ended, which would be a guess about consumers it
/// cannot know of.
fn overlay_visits(plan: &ConsumerExecutionPlan, recovered: &super::Recovered) -> Vec<OverlayVisit> {
    let facts = &recovered.facts;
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
                        exhaustion = Some(id.to_string());
                    }
                    FactFamily::Activation | FactFamily::Expansion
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
            let statuses = [
                ("continued", recovered.visits.contains_key(&next)),
                ("exhausted", exhaustion.is_some()),
                ("exited", !exited_by.is_empty()),
            ]
            .into_iter()
            .filter(|(_, holds)| *holds)
            .map(|(status, _)| status.to_owned())
            .collect();
            OverlayVisit {
                path: scope_text(plan, path),
                visit: record.id().to_string(),
                entry: plan.nodes()[plan.loops()[loop_index].entry]
                    .name
                    .to_string(),
                ordinal,
                parent: (!parent.is_empty()).then(|| scope_text(plan, parent)),
                budget: record.budget(),
                statuses,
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
        recovered_projection(content, branch, plan, ritual).recorded_at(project_root)?;
    let held = held(branch, ritual);
    let outcome = {
        let scheduler = pinned.scheduler().recorded_at(project_root)?;
        outcome(
            &scheduler,
            plan,
            &recovered.facts,
            &held,
            &recovered.visits,
            Ends {
                fates: &recovered.fates,
                attempts: &recovered.attempts,
                populations: &recovered.populations,
            },
        )
        .recorded_at(project_root)?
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
    use super::path_key;

    #[test]
    fn a_visit_path_is_ordered_by_its_steps() {
        assert_eq!(path_key(""), []);
        assert!(path_key("review#9") < path_key("review#10"));
        assert!(path_key("outer#1/inner#2") < path_key("outer#2"));
    }
}
