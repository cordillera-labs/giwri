//! Rules that need the model and its computed scopes, but not a search.

use crate::admission_model::{
    AdmissionModel, AtomTest, ModelAlternative, ModelAtom, ModelCohort, ModelSource, NodeKind,
};
use crate::admission_scopes::ScopeFacts;
use crate::{ConsumerRefusal, ConsumerRefusalCode as Code};
use giwri_domain::Disposition;
use giwri_grammar::{CohortOutcome, CohortThreshold, CriterionAtom, Name};
use std::collections::BTreeSet;

/// Every structural refusal of one model under its computed scopes.
pub(crate) fn check_guardrails(
    model: &AdmissionModel,
    scopes: &ScopeFacts,
) -> Vec<ConsumerRefusal> {
    let mut refusals = Vec::new();
    for node in 0..model.nodes.len() {
        check_member_reads(model, node, &mut refusals);
        check_guarded_inputs(model, node, &mut refusals);
        check_group_members(model, node, &mut refusals);
        check_again_gates(model, scopes, node, &mut refusals);
        check_exit_gates(model, scopes, node, &mut refusals);
        check_republish(model, node, &mut refusals);
    }
    refusals
}

/// A template's slots belong to unordered siblings, and a member's slots exist
/// for certain only when the whole group resolved alike.
fn check_member_reads(model: &AdmissionModel, node: usize, refusals: &mut Vec<ConsumerRefusal>) {
    for input in &model.nodes[node].inputs {
        let (ModelSource::Slot(producer, _) | ModelSource::Evidence(producer, _)) = input.source
        else {
            continue;
        };
        if model.nodes[producer].template_of.is_some() {
            refusals.push(ConsumerRefusal::new(
                Code::TemplateSlotReadOutside,
                input.location.clone(),
                format!(
                    "{} is an expansion template; read its population through a Gather",
                    model.describe(producer)
                ),
            ));
        } else if let Some(group) = model.nodes[producer].group_of
            && !input.optional
            && !under_all(model, node, group)
        {
            refusals.push(ConsumerRefusal::new(
                Code::MemberReadNotUnderAll,
                input.location.clone(),
                format!(
                    "{} is a member of group {}; a required read of it needs `when` to name an `all` outcome of that group",
                    model.describe(producer),
                    model.describe(group)
                ),
            ));
        }
    }
}

fn under_all(model: &AdmissionModel, reader: usize, group: usize) -> bool {
    let unanimous = |label: &Name| {
        model.nodes[group]
            .cohort
            .as_ref()
            .and_then(|cohort| cohort.outcomes.get(label))
            .is_some_and(|outcome| match outcome {
                CohortOutcome::All(_) => true,
                CohortOutcome::AtLeast {
                    threshold: CohortThreshold::Percent { authored, .. },
                    ..
                } => authored == "100%",
                _ => false,
            })
    };
    !model.first[reader].is_empty()
        && model.first[reader].iter().all(|alternative| {
            alternative.atoms.iter().any(|atom| {
                atom.producer == group
                    && matches!(&atom.test, AtomTest::Labels(labels)
                        if labels.len() == 1 && labels.iter().all(unanimous))
            })
        })
}

/// A guarded input is decided by its classifier inside one occurrence, so the
/// reader, the classifier, and the source must occur together. The selected
/// branch delivers the source producer's current-occurrence slot or
/// disposition; a value with no producer, or a loop's own ordinal or budget,
/// has no such occurrence to select.
fn check_guarded_inputs(model: &AdmissionModel, node: usize, refusals: &mut Vec<ConsumerRefusal>) {
    for input in &model.nodes[node].inputs {
        let Some((classifier, _)) = &input.guard else {
            continue;
        };
        let (ModelSource::Slot(producer, _) | ModelSource::Disposition(producer)) = input.source
        else {
            refusals.push(ConsumerRefusal::new(
                Code::UnsupportedGuardedInput,
                input.location.clone(),
                "only a producer's slot or disposition can be guarded by an outcome",
            ));
            continue;
        };
        if model.scope[*classifier] != model.scope[node]
            || model.scope[producer] != model.scope[node]
        {
            refusals.push(ConsumerRefusal::new(
                Code::UnsupportedGuardedInput,
                input.location.clone(),
                format!(
                    "{}, its classifier {}, and its source {} must occur in the same scope",
                    model.describe(node),
                    model.describe(*classifier),
                    model.describe(producer)
                ),
            ));
        }
    }
}

/// Static members are admitted together in one occurrence of one scope.
fn check_group_members(model: &AdmissionModel, node: usize, refusals: &mut Vec<ConsumerRefusal>) {
    let Some(ModelCohort { members, .. }) = &model.nodes[node].cohort else {
        return;
    };
    let scopes: BTreeSet<_> = members.iter().map(|&member| model.scope[member]).collect();
    if scopes.len() > 1
        || members
            .iter()
            .any(|&member| model.nodes[member].entry_of.is_some())
    {
        refusals.push(ConsumerRefusal::new(
            Code::UnsupportedGroupMember,
            format!("{}.members", model.location(node)),
            "static members must live in one scope, and none may be a loop entry",
        ));
    }
}

/// `again` is decided once per visit of its own loop.
fn check_again_gates(
    model: &AdmissionModel,
    scopes: &ScopeFacts,
    node: usize,
    refusals: &mut Vec<ConsumerRefusal>,
) {
    let Some(item) = model.nodes[node].entry_of else {
        return;
    };
    for fact in &scopes.again[node] {
        // With one visit, every fact occurs once, so a local gate lifts out of
        // its loop without ceasing to decide it.
        let single_visit_gate = model.nodes[node].single_visit
            && fact.gate
            && model.member_loop[fact.producer] == Some(item);
        // Reachability reports a fact that never occurs as unsatisfiable.
        if !fact.occurs || (fact.gate && fact.scope == Some(item)) || single_visit_gate {
            continue;
        }
        let nested = fact
            .scope
            .is_some_and(|scope| scope != item && model.encloses(item, scope));
        refusals.push(ConsumerRefusal::new(
            if nested {
                Code::AgainNamesNestedGate
            } else {
                Code::UngatedAgain
            },
            format!("{}.again", model.location(node)),
            format!(
                "{} must be an outcome or exhaustion decided once per visit of {}, but it is decided in {}",
                model.describe(fact.producer),
                model.describe_scope(Some(item)),
                model.describe_scope(fact.scope)
            ),
        ));
    }
}

/// Whether `node` is a member of `item`, or the exhaustion of a loop inside it.
pub(crate) fn belongs_to(model: &AdmissionModel, node: usize, item: usize) -> bool {
    model.loops[item].members.contains(&node)
        || model.nodes[node]
            .exhaustion_of
            .is_some_and(|inner| model.encloses(item, inner))
}

/// Every way a node is admitted on the facts of a loop it is not in, as
/// (alternative, anchor, loop), in the order the exit rule visits them.
pub(crate) fn exit_anchors(model: &AdmissionModel, node: usize) -> Vec<(usize, usize, usize)> {
    let mut found = Vec::new();
    for (position, alternative) in model.first[node].iter().enumerate() {
        for &anchor in &alternative.frontier {
            for item in 0..model.loops.len() {
                if belongs_to(model, anchor, item) && !belongs_to(model, node, item) {
                    found.push((position, anchor, item));
                }
            }
        }
    }
    found
}

/// Leaving a loop towards a continuation needs a fact that occurs once.
fn check_exit_gates(
    model: &AdmissionModel,
    scopes: &ScopeFacts,
    node: usize,
    refusals: &mut Vec<ConsumerRefusal>,
) {
    for (position, anchor, item) in exit_anchors(model, node) {
        let alternative = &model.first[node][position];
        if model.reaches_continuation(node, item)
            && !exit_is_gated(model, scopes, node, alternative, anchor, item)
        {
            refusals.push(ConsumerRefusal::new(
                Code::ExitNotGated,
                model.location(node),
                format!(
                    "{} leaves {} and can reach a continuation, but {} occurs on every visit; anchor it on an outcome or on the loop's exhaustion",
                    model.describe(node),
                    model.describe_scope(Some(item)),
                    model.describe(anchor)
                ),
            ));
        }
    }
}

fn exit_is_gated(
    model: &AdmissionModel,
    scopes: &ScopeFacts,
    node: usize,
    alternative: &ModelAlternative,
    anchor: usize,
    item: usize,
) -> bool {
    let names_outcome = alternative
        .atoms
        .iter()
        .any(|atom| atom.producer == anchor && matches!(atom.test, AtomTest::Labels(_)));
    let is_exhaustion = model.nodes[anchor].exhaustion_of == Some(item);
    let reads_outcome_slot = model.nodes[node].inputs.iter().any(|input| {
        let ModelSource::Slot(producer, slot) = &input.source else {
            return false;
        };
        let mut resolved = model.derived.classes[*producer]
            .iter()
            .filter(|result| result.disposition == Disposition::Resolved);
        *producer == anchor
            && resolved.clone().any(|result| result.slots.contains(slot))
            && resolved.any(|result| !result.slots.contains(slot))
    });
    let lifts_out = scopes.anchors[node].iter().any(|anchors| {
        anchors.facts.iter().any(|fact| {
            fact.producer == anchor && fact.scope.is_none_or(|scope| !model.encloses(item, scope))
        })
    });
    names_outcome || is_exhaustion || reads_outcome_slot || lifts_out
}

/// An ambiguous publication must not trigger another one by itself.
fn check_republish(model: &AdmissionModel, node: usize, refusals: &mut Vec<ConsumerRefusal>) {
    let described = &model.nodes[node];
    let repeated = if described.publish {
        &model.first[node]
    } else {
        &model.again[node]
    };
    let mut atoms = repeated.iter().flat_map(|alternative| &alternative.atoms);
    if let Some(atom) = atoms.find(|atom| may_follow_ambiguity(model, atom)) {
        refusals.push(ConsumerRefusal::new(
            Code::AutomaticRepublish,
            format!(
                "{}.{}",
                model.location(node),
                if described.publish { "when" } else { "again" }
            ),
            format!(
                "{} may be satisfied by an ambiguous publication, which must not publish again automatically",
                model.describe(atom.producer)
            ),
        ));
    }
}

fn may_follow_ambiguity(model: &AdmissionModel, atom: &ModelAtom) -> bool {
    let producer = &model.nodes[atom.producer];
    if let Some(cohort) = &producer.cohort
        && cohort
            .members
            .iter()
            .any(|&member| model.nodes[member].publish)
    {
        // Any form but a unanimous other result can hold beside an ambiguous
        // member.
        let excludes = |label: &Name| {
            matches!(
                cohort.outcomes.get(label),
                Some(CohortOutcome::All(criterion))
                    if !criterion.contains(&CriterionAtom::Disposition(Disposition::PublishAmbiguous))
            )
        };
        return !matches!(&atom.test, AtomTest::Labels(labels) if labels.iter().all(excludes));
    }
    producer.kind == NodeKind::Summon
        && model.derived.classes[atom.producer].iter().any(|result| {
            result.disposition == Disposition::PublishAmbiguous && atom.accepts(result)
        })
}
