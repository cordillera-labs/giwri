//! Computed scopes: where a node that is in no loop occurs.
//!
//! A member lives in its innermost loop. Any other node lives in the deepest
//! scope its anchors are confined to. An anchoring fact leaves a loop when no
//! visit that has it also continues, so it occurs at most once per visit of
//! the loop around.

use crate::admission_model::{AdmissionModel, ModelAlternative, ModelAtom, ModelSource, NodeKind};
use crate::admission_reachability::{ExplorationLimits, FactResults, Reachability};
use crate::{ConsumerRefusal, ConsumerRefusalCode as Code, compute_non_member_scope};
use std::collections::BTreeSet;

/// What an admission, or a record, is anchored on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AnchorKind {
    /// A `when` or first-visit alternative, or a site's collection.
    First,
    /// A continuation of an entry's loop.
    Again,
    /// What a cohort, template, or exhaustion summarizes.
    Record,
}

/// One anchor of one alternative, with how far out its fact lifts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LiftedFact {
    pub(crate) producer: usize,
    pub(crate) scope: Option<usize>,
    /// The loops it left, directly or through its producer's own anchors.
    pub(crate) left: BTreeSet<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LiftedAnchors {
    pub(crate) kind: AnchorKind,
    pub(crate) facts: Vec<LiftedFact>,
}

/// One atom of an entry's `again`, for the gate-anchoring rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgainFact {
    pub(crate) producer: usize,
    pub(crate) scope: Option<usize>,
    /// It names a declared outcome, a cohort outcome, or an exhaustion.
    pub(crate) gate: bool,
    /// Some reachable state has it.
    pub(crate) occurs: bool,
}

/// The anchors of every node under the computed scopes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct ScopeFacts {
    pub(crate) anchors: Vec<Vec<LiftedAnchors>>,
    pub(crate) again: Vec<Vec<AgainFact>>,
}

/// Place every non-member, iterating because lifting is judged by an analysis
/// that itself depends on the placement.
///
/// # Errors
///
/// Refuses a loop whose state space is too large, and placements that do not
/// settle.
pub(crate) fn place_non_members(model: &mut AdmissionModel) -> Result<ScopeFacts, ConsumerRefusal> {
    // Each round settles at least one more layer of the skeleton.
    let rounds = model.nodes.len().saturating_add(1);
    place_within(model, rounds)
}

pub(crate) fn place_within(
    model: &mut AdmissionModel,
    rounds: usize,
) -> Result<ScopeFacts, ConsumerRefusal> {
    for node in 0..model.nodes.len() {
        if let Some(site) = model.nodes[node].template_of {
            model.scope[node] = model.member_loop[site];
        }
    }
    for _ in 0..rounds {
        // Lifting must not depend on how complete a result alphabet is.
        let lifting =
            Reachability::of_loops(model, &model.all_failures, ExplorationLimits::default())?;
        let (scope, anchors) = one_round(model, &lifting);
        if scope == model.scope {
            let again = again_facts(model, &lifting)?;
            return Ok(ScopeFacts { anchors, again });
        }
        model.scope = scope;
    }
    Err(ConsumerRefusal::new(
        Code::ScopeNotConverged,
        "ritual",
        "the scopes of Summons outside every loop do not settle",
    ))
}

type Lifted = (usize, Option<usize>);

fn one_round(
    model: &AdmissionModel,
    lifting: &Reachability<'_>,
) -> (Vec<Option<usize>>, Vec<Vec<LiftedAnchors>>) {
    let lifted: Vec<Vec<(AnchorKind, Vec<Lifted>)>> = (0..model.nodes.len())
        .map(|node| {
            anchors(model, node)
                .into_iter()
                .map(|(kind, producers, alternative)| {
                    let facts = producers
                        .into_iter()
                        .map(|producer| {
                            let fact =
                                anchoring_fact(model, lifting, node, kind, alternative, producer);
                            (producer, lifting.lift(producer, &fact))
                        })
                        .collect();
                    (kind, facts)
                })
                .collect()
        })
        .collect();
    let mut scope = model.scope.clone();
    for (node, described) in model.nodes.iter().enumerate() {
        if model.member_loop[node].is_none() && described.template_of.is_none() {
            let anchored: Vec<Vec<Option<usize>>> = lifted[node]
                .iter()
                .map(|(_, facts)| facts.iter().map(|fact| fact.1).collect())
                .collect();
            // Scopes off one chain are refused once placements settle; until
            // then the deepest is the closest candidate.
            scope[node] = compute_non_member_scope(&model.loop_parents(), &anchored)
                .unwrap_or_else(|_| deepest(model, &anchored));
        }
    }
    for (node, described) in model.nodes.iter().enumerate() {
        if let (Some(site), None) = (described.template_of, model.member_loop[node]) {
            scope[node] = scope[site];
        }
    }
    let left = loops_left(model, &scope, &lifted);
    let anchors = lifted
        .iter()
        .enumerate()
        .map(|(node, alternatives)| {
            alternatives
                .iter()
                .map(|(kind, facts)| LiftedAnchors {
                    kind: *kind,
                    facts: facts
                        .iter()
                        .map(|&(producer, lifted_to)| LiftedFact {
                            producer,
                            scope: lifted_to,
                            left: left_through(
                                model, &scope, &left, node, *kind, producer, lifted_to,
                            ),
                        })
                        .collect(),
                })
                .collect()
        })
        .collect();
    (scope, anchors)
}

/// What each `again` atom names, under settled scopes.
fn again_facts(
    model: &AdmissionModel,
    lifting: &Reachability<'_>,
) -> Result<Vec<Vec<AgainFact>>, ConsumerRefusal> {
    let derived = Reachability::of_loops(model, &model.derived, ExplorationLimits::default())?;
    let fact = |atom: &ModelAtom| AgainFact {
        producer: atom.producer,
        scope: lifting.lift(atom.producer, &lifting.accepted(atom)),
        gate: atom.is_gate_test()
            && (model.nodes[atom.producer].gate
                || model.nodes[atom.producer].kind == NodeKind::Exhaustion),
        occurs: derived.occurs(atom.producer, &derived.accepted(atom)),
    };
    Ok(model
        .again
        .iter()
        .map(|alternatives| {
            alternatives
                .iter()
                .flat_map(|alternative| &alternative.atoms)
                .map(fact)
                .collect()
        })
        .collect())
}

type Anchors<'m> = (AnchorKind, Vec<usize>, Option<&'m ModelAlternative>);

/// What each admission of a node, or the record it is, is anchored on.
fn anchors(model: &AdmissionModel, node: usize) -> Vec<Anchors<'_>> {
    let described = &model.nodes[node];
    if let Some(item) = described.exhaustion_of {
        let decisions: BTreeSet<usize> = model.again[model.loops[item].entry]
            .iter()
            .flat_map(|alternative| alternative.decision_point.iter().copied())
            .collect();
        return vec![(AnchorKind::Record, decisions.into_iter().collect(), None)];
    }
    if let Some(cohort) = &described.cohort {
        let members = cohort
            .site
            .and_then(|site| model.nodes[site].template)
            .map_or_else(|| cohort.members.clone(), |template| vec![template]);
        return vec![(AnchorKind::Record, members, None)];
    }
    if let Some(site) = described.template_of {
        return vec![(AnchorKind::Record, vec![site], None)];
    }
    let of = |kind, alternatives: &'_ [ModelAlternative]| {
        alternatives
            .iter()
            .map(|alternative| (kind, alternative.frontier.iter().copied().collect()))
            .collect::<Vec<(AnchorKind, Vec<usize>)>>()
    };
    of(AnchorKind::First, &model.first[node])
        .into_iter()
        .zip(&model.first[node])
        .chain(
            of(AnchorKind::Again, &model.again[node])
                .into_iter()
                .zip(&model.again[node]),
        )
        .map(|((kind, frontier), alternative)| (kind, frontier, Some(alternative)))
        .collect()
}

/// The results of `producer` under which `node` can be anchored on it.
fn anchoring_fact(
    model: &AdmissionModel,
    analysis: &Reachability<'_>,
    node: usize,
    kind: AnchorKind,
    alternative: Option<&ModelAlternative>,
    producer: usize,
) -> FactResults {
    let mut slots = BTreeSet::new();
    if kind != AnchorKind::Record {
        let described = &model.nodes[node];
        // A guarded slot is required only when its label holds, so it does
        // not narrow the results this admission can be anchored on.
        let required = described
            .inputs
            .iter()
            .filter(|input| !input.optional && input.guard.is_none())
            .map(|input| &input.source);
        let states = described.states.iter().map(|state| match kind {
            AnchorKind::Again => &state.previous,
            AnchorKind::First | AnchorKind::Record => &state.initial,
        });
        for source in required.chain(states) {
            if let ModelSource::Slot(owner, slot) = source
                && *owner == producer
            {
                slots.insert(slot);
            }
        }
    }
    let mut fact = analysis.anchoring(
        producer,
        alternative.map_or(&[], |alternative| alternative.atoms.as_slice()),
        &slots,
    );
    if kind == AnchorKind::Record {
        fact.insert(analysis.cancelled_class(producer));
    }
    fact
}

/// The deepest of several scopes; the root is the shallowest.
fn deepest(model: &AdmissionModel, scopes: &[Vec<Option<usize>>]) -> Option<usize> {
    scopes
        .iter()
        .flatten()
        .flatten()
        .copied()
        .max_by_key(|&item| model.loops[item].depth)
}

/// Per node, the loops its anchors have left, transitively.
fn loops_left(
    model: &AdmissionModel,
    scope: &[Option<usize>],
    lifted: &[Vec<(AnchorKind, Vec<Lifted>)>],
) -> Vec<BTreeSet<usize>> {
    let mut left = vec![BTreeSet::new(); lifted.len()];
    loop {
        let mut changed = false;
        for (node, alternatives) in lifted.iter().enumerate() {
            let mut found = BTreeSet::new();
            for (kind, facts) in alternatives {
                for &(producer, lifted_to) in facts {
                    found.extend(left_through(
                        model, scope, &left, node, *kind, producer, lifted_to,
                    ));
                }
            }
            for inside in model.chain(scope[node]) {
                found.remove(&inside);
            }
            if found != left[node] {
                left[node] = found;
                changed = true;
            }
        }
        if !changed {
            return left;
        }
    }
}

/// The loops one anchor has left: those between its producer's scope and its
/// own, and those the producer's own anchors had left. An entry's
/// continuation is anchored in its own loop's previous visit, so loops inside
/// it are other instances there.
fn left_through(
    model: &AdmissionModel,
    scope: &[Option<usize>],
    left: &[BTreeSet<usize>],
    node: usize,
    kind: AnchorKind,
    producer: usize,
    lifted_to: Option<usize>,
) -> BTreeSet<usize> {
    let outer = model.chain(lifted_to);
    let mut found: BTreeSet<usize> = model
        .chain(scope[producer])
        .difference(&outer)
        .copied()
        .chain(left[producer].iter().copied())
        .collect();
    if let (AnchorKind::Again, Some(own)) = (kind, model.nodes[node].entry_of) {
        found.retain(|&item| !model.encloses(own, item));
    }
    found
}

fn scope_encloses(model: &AdmissionModel, outer: Option<usize>, inner: Option<usize>) -> bool {
    outer.is_none_or(|outer| inner.is_some_and(|inner| model.encloses(outer, inner)))
}

/// Every computed scope must be well defined, and every join must lift its
/// anchors uniformly.
pub(crate) fn check_scopes(model: &AdmissionModel, facts: &ScopeFacts) -> Vec<ConsumerRefusal> {
    let mut refusals = Vec::new();
    for (node, described) in model.nodes.iter().enumerate() {
        if described.kind == NodeKind::Exhaustion {
            continue;
        }
        let anchors = &facts.anchors[node];
        if model.member_loop[node].is_none() && described.template_of.is_none() {
            check_non_member(model, node, anchors, &mut refusals);
        } else {
            check_member(model, node, anchors, &mut refusals);
        }
        check_uniform_lifting(model, node, anchors, &mut refusals);
    }
    refusals
}

fn check_non_member(
    model: &AdmissionModel,
    node: usize,
    anchors: &[LiftedAnchors],
    refusals: &mut Vec<ConsumerRefusal>,
) {
    let anchored: Vec<Vec<Option<usize>>> = anchors
        .iter()
        .map(|alternative| alternative.facts.iter().map(|fact| fact.scope).collect())
        .collect();
    if compute_non_member_scope(&model.loop_parents(), &anchored).is_err() {
        let named: BTreeSet<String> = anchored
            .iter()
            .flatten()
            .map(|scope| model.describe_scope(*scope))
            .collect();
        refusals.push(ConsumerRefusal::new(
            Code::ScopesNotOnOneChain,
            model.location(node),
            format!(
                "{} is anchored in {}, which are not nested in one another",
                model.describe(node),
                named.into_iter().collect::<Vec<_>>().join(" and ")
            ),
        ));
    }
    let (Some(scope), NodeKind::Summon) = (model.scope[node], model.nodes[node].kind) else {
        return;
    };
    for inside in model.chain(Some(scope)) {
        for (index, other) in model.loops.iter().enumerate() {
            if index != inside
                && other.parent == model.loops[inside].parent
                && model.precedes[node][other.entry]
            {
                refusals.push(ConsumerRefusal::new(
                    Code::ExitNotGated,
                    model.location(node),
                    format!(
                        "{} runs once per visit of {} and reaches {}, the entry of a later loop; anchor it on an outcome that excludes another visit",
                        model.describe(node),
                        model.describe_scope(Some(scope)),
                        model.describe(other.entry)
                    ),
                ));
            }
        }
    }
}

fn check_member(
    model: &AdmissionModel,
    node: usize,
    anchors: &[LiftedAnchors],
    refusals: &mut Vec<ConsumerRefusal>,
) {
    for alternative in anchors {
        if alternative.kind == AnchorKind::Record {
            continue;
        }
        for fact in &alternative.facts {
            if !scope_encloses(model, fact.scope, model.scope[node]) {
                refusals.push(ConsumerRefusal::new(
                    Code::ScopeInconsistent,
                    model.location(node),
                    format!(
                        "{} is anchored on {}, which is local to {}; anchor it on an outcome of that loop that excludes another visit",
                        model.describe(node),
                        model.describe(fact.producer),
                        model.describe_scope(fact.scope)
                    ),
                ));
            }
        }
    }
}

fn check_uniform_lifting(
    model: &AdmissionModel,
    node: usize,
    anchors: &[LiftedAnchors],
    refusals: &mut Vec<ConsumerRefusal>,
) {
    for alternative in anchors {
        if alternative.kind == AnchorKind::Record {
            continue;
        }
        for item in 0..model.loops.len() {
            let local = alternative
                .facts
                .iter()
                .find(|fact| fact.scope.is_some_and(|scope| model.encloses(item, scope)));
            let outside = alternative
                .facts
                .iter()
                .find(|fact| fact.left.contains(&item));
            if let (Some(local), Some(outside)) = (local, outside) {
                refusals.push(ConsumerRefusal::new(
                    Code::UniformLiftingViolated,
                    model.location(node),
                    format!(
                        "{} joins {}, which each visit of {} has, with {}, which left that loop",
                        model.describe(node),
                        model.describe(local.producer),
                        model.describe_scope(Some(item)),
                        model.describe(outside.producer)
                    ),
                ));
            }
        }
    }
}
