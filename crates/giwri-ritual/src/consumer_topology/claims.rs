//! Claimants: for each producer, every way it can settle and what takes up
//! each (§6, §7.3).
//!
//! A claim is what the reachable-state analysis saw: a state in which the
//! claimant is admitted, continues, records an exhaustion, or reads, while
//! the producer has settled with that result. It is a potential claim, as
//! §6's potential claimants are.

use super::nodes::{Ordered, declared_labels};
use super::{
    TopologyCase, TopologyCaseKind, TopologyClaim, TopologyClaimKind as By, TopologyCoverage,
    TopologyLeaf, TopologyProducer, Validation,
};
use crate::NodeResult;
use crate::admission_model::{AtomTest, ModelAtom, NodeKind};
use crate::admission_reachability::ClaimBy;
use giwri_domain::Disposition;
use giwri_grammar::Name;
use std::collections::{BTreeMap, BTreeSet};

/// One claimant's way of taking up a producer, by authored alternative, and
/// the classes it takes up.
type Claims = BTreeMap<(usize, By, Option<usize>), BTreeSet<usize>>;

/// One case before its claims are read.
struct Case {
    kind: TopologyCaseKind,
    name: String,
    label: Option<Name>,
    classes: BTreeSet<usize>,
}

pub(super) fn producers(validation: &Validation<'_>, ordered: &[Ordered]) -> Vec<TopologyProducer> {
    let model = validation.model;
    let mut claims: Vec<Claims> = vec![BTreeMap::new(); model.nodes.len()];
    for claim in &validation.findings.claims {
        let (by, alternative) = match claim.by {
            ClaimBy::First(position) => (By::Admission, Some(position)),
            ClaimBy::Again(position) => (By::Continuation, Some(position)),
            ClaimBy::Exhaustion(position) => (By::Exhaustion, Some(position)),
            ClaimBy::Read => (By::Read, None),
        };
        claims[claim.producer]
            .entry((claim.claimant, by, alternative))
            .or_default()
            .insert(claim.class);
    }
    // A cohort result waits for every member's final record.
    for (cohort, described) in model.nodes.iter().enumerate() {
        let Some(found) = &described.cohort else {
            continue;
        };
        let template = found.site.and_then(|site| model.nodes[site].template);
        for &member in found.members.iter().chain(&template) {
            let every = (0..model.derived.classes[member].len()).collect();
            claims[member].insert((cohort, By::Cohort, None), every);
        }
        // It also takes up its site's membership, and nothing when that fails.
        if let Some(site) = found.site {
            let resolved = model.derived.classes[site]
                .iter()
                .enumerate()
                .filter(|(_, result)| result.disposition == Disposition::Resolved)
                .map(|(class, _)| class)
                .collect();
            claims[site].insert((cohort, By::Cohort, None), resolved);
        }
    }
    let mut producers: Vec<TopologyProducer> = (0..model.nodes.len())
        .map(|node| TopologyProducer {
            producer: validation.id(node),
            cases: cases(validation, node)
                .into_iter()
                .map(|case| describe(validation, ordered, node, &claims[node], case))
                .collect(),
        })
        .collect();
    producers.sort_by(|left, right| left.producer.cmp(&right.producer));
    producers
}

/// The entry of the loop an exhaustion belongs to.
fn exhaustion_entry(validation: &Validation<'_>, exhaustion: usize) -> usize {
    let model = validation.model;
    model.nodes[exhaustion]
        .exhaustion_of
        .map_or(exhaustion, |item| model.loops[item].entry)
}

/// Every case of one producer, with the result classes it covers that some
/// reachable state settles with.
fn cases(validation: &Validation<'_>, node: usize) -> Vec<Case> {
    let model = validation.model;
    let described = &model.nodes[node];
    if described.kind == NodeKind::Exhaustion {
        return vec![Case {
            kind: TopologyCaseKind::Exhaustion,
            name: "exhausted".to_owned(),
            label: None,
            classes: BTreeSet::from([0]),
        }];
    }
    let results = &validation.alphabets.derived[&described.name];
    let classes = |keep: &dyn Fn(&NodeResult) -> bool| -> BTreeSet<usize> {
        results
            .iter()
            .zip(&model.derived.class_of[node])
            .filter(|(result, _)| keep(result))
            .map(|(_, &class)| class)
            .filter(|&class| {
                described.template_of.is_some()
                    || validation.findings.occurred.contains(&(node, class))
            })
            .collect()
    };
    let mut cases: Vec<Case> = declared_labels(validation, node)
        .into_iter()
        .map(|label| Case {
            kind: TopologyCaseKind::Outcome,
            name: label.to_string(),
            classes: classes(&|result| result.labels.contains(&label)),
            label: Some(label),
        })
        .collect();
    // A cohort always resolves; with no label, it is its `resolved` case.
    for disposition in Disposition::ALL {
        let found = classes(&|result| {
            result.disposition == disposition
                && (disposition != Disposition::Resolved || result.labels.is_empty())
        });
        if !found.is_empty() {
            cases.push(Case {
                kind: TopologyCaseKind::Disposition,
                name: disposition.key().to_owned(),
                label: None,
                classes: found,
            });
        }
    }
    cases
}

fn describe(
    validation: &Validation<'_>,
    ordered: &[Ordered],
    node: usize,
    claims: &Claims,
    case: Case,
) -> TopologyCase {
    let classes = &case.classes;
    let covered: BTreeSet<usize> = claims
        .values()
        .flatten()
        .copied()
        .filter(|class| classes.contains(class))
        .collect();
    let mut claimants: Vec<TopologyClaim> = claims
        .iter()
        .filter(|((claimant, by, alternative), _)| {
            case.label
                .as_ref()
                .is_none_or(|label| names(validation, node, *claimant, *by, *alternative, label))
        })
        .filter_map(|((claimant, by, alternative), taken)| {
            let taken = taken.intersection(classes).count();
            (taken > 0).then(|| TopologyClaim {
                claimant: validation.id(*claimant),
                by: *by,
                alternative: alternative
                    .map(|authored| canonical(validation, ordered, *claimant, *by, authored)),
                covers: coverage(taken, classes.len()),
            })
        })
        .collect();
    claimants.sort_by(|left, right| {
        (&left.claimant, left.by, left.alternative).cmp(&(
            &right.claimant,
            right.by,
            right.alternative,
        ))
    });
    let claimed = coverage(covered.len(), classes.len());
    let ends = (claimed != TopologyCoverage::All).then_some(match case.kind {
        TopologyCaseKind::Exhaustion => TopologyLeaf::Exhausted,
        TopologyCaseKind::Disposition if case.name != Disposition::Resolved.key() => {
            TopologyLeaf::Failure
        }
        TopologyCaseKind::Outcome | TopologyCaseKind::Disposition => TopologyLeaf::Success,
    });
    TopologyCase {
        case: case.kind,
        name: case.name,
        claimants,
        claimed,
        ends,
    }
}

fn coverage(taken: usize, of: usize) -> TopologyCoverage {
    if taken == of {
        TopologyCoverage::All
    } else if taken == 0 {
        TopologyCoverage::None
    } else {
        TopologyCoverage::Some
    }
}

/// The canonical position of an authored alternative.
fn canonical(
    validation: &Validation<'_>,
    ordered: &[Ordered],
    claimant: usize,
    by: By,
    authored: usize,
) -> usize {
    match by {
        By::Admission => ordered[claimant].first_position[authored],
        By::Exhaustion => ordered[exhaustion_entry(validation, claimant)].again_position[authored],
        By::Continuation | By::Read | By::Cohort => ordered[claimant].again_position[authored],
    }
}

/// Whether a claimant takes up a label as that label: what it tests of the
/// producer names no label, or names this one.
fn names(
    validation: &Validation<'_>,
    producer: usize,
    claimant: usize,
    by: By,
    alternative: Option<usize>,
    label: &Name,
) -> bool {
    let model = validation.model;
    let (alternatives, position) = match (by, alternative) {
        (By::Admission, Some(position)) => (&model.first[claimant], position),
        (By::Continuation, Some(position)) => (&model.again[claimant], position),
        (By::Exhaustion, Some(position)) => (
            &model.again[exhaustion_entry(validation, claimant)],
            position,
        ),
        _ => return true,
    };
    let tested: Vec<&ModelAtom> = alternatives[position]
        .atoms
        .iter()
        .filter(|atom| atom.producer == producer && matches!(atom.test, AtomTest::Labels(_)))
        .collect();
    tested.is_empty()
        || tested
            .iter()
            .any(|atom| matches!(&atom.test, AtomTest::Labels(labels) if labels.contains(label)))
}
