//! The §7.3 reports an accepted Ritual still carries, located in place.

use super::edges::Edges;
use super::{
    TopologyCaseKind, TopologyCoverage, TopologyDiagnostic, TopologyLeaf, TopologyProducer,
    TopologyReport as Report, Validation,
};
use crate::{CohortGap, ConsumerRefusal, ConsumerRefusalCode, MemberResult};
use giwri_grammar::{ConsumerRitual, Name, ReportQualifier as Qualifier};
use std::collections::BTreeSet;

pub(super) fn diagnostics(
    validation: &Validation<'_>,
    producers: &[TopologyProducer],
    edges: &Edges,
) -> Vec<TopologyDiagnostic> {
    let mut found = Vec::new();
    unhandled(validation, producers, &mut found);
    cohort_coverage(validation, &mut found);
    timing(validation, edges, &mut found);
    per_visit(validation, &mut found);
    unstated_replay(validation, &mut found);
    found.sort_by(|left, right| {
        let key = |found: &TopologyDiagnostic| {
            (
                found.code,
                found.location.clone(),
                found.message.clone(),
                found.nodes.clone(),
                found.edges.clone(),
            )
        };
        key(left).cmp(&key(right))
    });
    found
}

/// Marks each report `[ritual.acknowledge]` names, and refuses an
/// acknowledgement that names none: one left behind when a handler, a
/// stop or an edit removed its report must not keep claiming it.
pub(crate) fn acknowledge(
    ritual: &ConsumerRitual,
    producers: &[TopologyProducer],
    diagnostics: &mut [TopologyDiagnostic],
    exempt: &crate::consumer_ritual_validation::Exemption<'_>,
) -> Result<(), ConsumerRefusal> {
    for (node, kinds) in &ritual.acknowledge {
        for (kind, qualifiers) in kinds {
            for qualifier in qualifiers {
                // Two inputs of one Summon may read one reference, delivered
                // twice: that is one dependence, so one name accepts both.
                let mut named = diagnostics
                    .iter_mut()
                    .filter(|found| {
                        found.code == *kind
                            && found.subject == *node
                            && found.qualifier == *qualifier
                    })
                    .peekable();
                if named.peek().is_none() {
                    if exempt(node, *kind, qualifier, producers) {
                        continue;
                    }
                    let within = match qualifier {
                        Qualifier::Whole => String::new(),
                        Qualifier::Named(name) => format!(" for '{name}'"),
                    };
                    return Err(ConsumerRefusal::new(
                        ConsumerRefusalCode::StaleAcknowledgement,
                        format!("ritual.acknowledge.{node}.{}", kind.keyword()),
                        format!(
                            "'{node}' has no {} report{within}, so this acknowledges nothing; remove it",
                            kind.keyword()
                        ),
                    ));
                }
                named.for_each(|found| found.acknowledged = true);
            }
        }
    }
    Ok(())
}

/// One report about `subject`, unacknowledged.
fn report(
    code: Report,
    location: String,
    message: String,
    nodes: Vec<String>,
    (subject, qualifier): (Name, Qualifier),
) -> TopologyDiagnostic {
    TopologyDiagnostic {
        code,
        location,
        message,
        nodes,
        edges: Vec::new(),
        subject,
        qualifier,
        acknowledged: false,
    }
}

/// Every case some of whose results nothing claims, but a plain resolution,
/// which is an ordinary `success` leaf.
fn unhandled(
    validation: &Validation<'_>,
    producers: &[TopologyProducer],
    found: &mut Vec<TopologyDiagnostic>,
) {
    let model = validation.model;
    for node in 0..model.nodes.len() {
        let id = validation.id(node);
        let producer = producers
            .iter()
            .find(|producer| producer.producer == id)
            .expect("every node is a producer");
        let location = model.location(node);
        let described = model.describe(node);
        for case in &producer.cases {
            let (Some(ends), false) = (case.ends, case.name == "resolved") else {
                continue;
            };
            let some = if case.claimed == TopologyCoverage::Some {
                "some results"
            } else {
                "results"
            };
            let named = Qualifier::Named(case.name.clone());
            let (code, location, message, qualifier) = match case.case {
                TopologyCaseKind::Outcome => (
                    Report::UnhandledOutcome,
                    format!("{location}.outcomes.{}", case.name),
                    format!(
                        "{some} of {described} resolving '{}' are claimed by nothing and end as a {} leaf",
                        case.name,
                        leaf(ends)
                    ),
                    named,
                ),
                TopologyCaseKind::Disposition => (
                    Report::UnhandledFailure,
                    location.clone(),
                    format!(
                        "{some} of {described} ending {} are handled by nothing and end as a {} leaf{}",
                        case.name,
                        leaf(ends),
                        required_by(validation, node, &case.claimants)
                    ),
                    named,
                ),
                TopologyCaseKind::Exhaustion => (
                    Report::UnhandledExhaustion,
                    format!("{location}.max_visits"),
                    format!(
                        "{described} is handled by nothing and ends as an {} leaf",
                        leaf(ends)
                    ),
                    Qualifier::Whole,
                ),
            };
            let subject = (model.nodes[node].name.clone(), qualifier);
            found.push(report(code, location, message, vec![id.clone()], subject));
        }
    }
}

const fn leaf(ends: TopologyLeaf) -> &'static str {
    match ends {
        TopologyLeaf::Success => "success",
        TopologyLeaf::Failure => "failure",
        TopologyLeaf::Exhausted => "exhausted",
    }
}

/// The unsatisfied-input annotation: who required the producer, but takes up
/// none of these results.
fn required_by(
    validation: &Validation<'_>,
    producer: usize,
    claimants: &[super::TopologyClaim],
) -> String {
    let model = validation.model;
    let claiming: BTreeSet<&str> = claimants
        .iter()
        .map(|claim| claim.claimant.as_str())
        .collect();
    let waiting: Vec<String> = validation
        .ids((0..model.nodes.len()).filter(|&reader| {
            model.first[reader]
                .iter()
                .any(|alternative| alternative.requirements.contains(&producer))
        }))
        .into_iter()
        .filter(|reader| !claiming.contains(reader.as_str()))
        .collect();
    if waiting.is_empty() {
        String::new()
    } else {
        format!("; {} required it", waiting.join(", "))
    }
}

fn cohort_coverage(validation: &Validation<'_>, found: &mut Vec<TopologyDiagnostic>) {
    let model = validation.model;
    for (node, described) in model.nodes.iter().enumerate() {
        let Some(analysis) = validation.graph.cohort_analyses().get(&described.name) else {
            continue;
        };
        let id = validation.id(node);
        let location = format!("{}.outcomes", model.location(node));
        let named = model.describe(node);
        if let Some(gap) = analysis.gaps.first() {
            found.push(report(
                Report::CohortCoverageGap,
                location.clone(),
                format!(
                    "no declared outcome of {named} holds when {}, so the cohort resolves with no label",
                    gap_text(gap)
                ),
                vec![id.clone()],
                (described.name.clone(), Qualifier::Whole),
            ));
        } else if analysis.gaps_truncated && !analysis.exhaustive {
            found.push(report(
                Report::CohortCoverageUnexamined,
                location.clone(),
                format!(
                    "{named} was not examined at every population, so it may resolve with no label"
                ),
                vec![id.clone()],
                (described.name.clone(), Qualifier::Whole),
            ));
        }
        for result in &analysis.uncounted {
            let result = result_text(result);
            found.push(report(
                Report::CohortUncountedResult,
                location.clone(),
                format!(
                    "a member of {named} ending {result} is named by no outcome or stop-on, so it only ever counts as a non-match"
                ),
                vec![id.clone()],
                (described.name.clone(), Qualifier::Named(result)),
            ));
        }
    }
}

/// A member result as authored: its labels, or its one disposition.
fn result_text(result: &MemberResult) -> String {
    let resolved = giwri_domain::Disposition::Resolved.key();
    let labelled = result.iter().any(|name| name.as_str() != resolved);
    result
        .iter()
        .filter(|name| !labelled || name.as_str() != resolved)
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("+")
}

fn gap_text(gap: &CohortGap) -> String {
    let results: Vec<String> = gap
        .results
        .iter()
        .map(|(result, count)| format!("{count} end {}", result_text(result)))
        .collect();
    let stopped = if gap.stopped {
        ", and its stop fired"
    } else {
        ""
    };
    format!("{} members: {}{stopped}", gap.members, results.join(", "))
}

fn timing(validation: &Validation<'_>, edges: &Edges, found: &mut Vec<TopologyDiagnostic>) {
    let model = validation.model;
    for &(node, input) in &validation.findings.timing_dependent {
        let read = &model.nodes[node].inputs[input];
        let nodes = validation.ids(read.source.producer().into_iter().chain([node]));
        let edge = edges.inputs[&(node, input)];
        let reads = edges.list[edge].reads.as_deref().unwrap_or_default();
        let mut diagnostic = report(
            Report::TimingDependentInput,
            format!("{}.input", model.location(node)),
            format!(
                "whether {} receives '{reads}' depends on when a fail-fast stop cancelled its producer",
                model.describe(node)
            ),
            nodes,
            (
                model.nodes[node].name.clone(),
                Qualifier::Named(reads.to_owned()),
            ),
        );
        diagnostic.edges.push(edge);
        found.push(diagnostic);
    }
}

/// Commands whose interrupted attempt blocks a resume only because their
/// Runtime grants external effect and they do not say what a replay may do.
fn unstated_replay(validation: &Validation<'_>, found: &mut Vec<TopologyDiagnostic>) {
    let ritual = validation.ritual;
    for (name, summon) in &ritual.summons {
        let blocks = summon.boundary.is_none()
            && summon.ambiguous_retry.is_none()
            && crate::effective_runtime(ritual, name)
                .is_some_and(|runtime| runtime.definition().grants_external_effect());
        if blocks {
            let node = validation
                .model
                .index_of(&crate::ConsumerGraphNode::Named(name.clone()));
            found.push(report(
                Report::UnstatedAmbiguousRetry,
                validation.model.location(node),
                format!(
                    "{} may reach the network and does not say whether running it twice is safe, so a run interrupted while it works cannot be resumed; declare ambiguous_retry = \"safe\", or \"unsafe\" to keep it so",
                    validation.model.describe(node)
                ),
                vec![validation.id(node)],
                (name.clone(), Qualifier::Whole),
            ));
        }
    }
}

/// Continuation-only members that still run on a final visit, and side
/// branches, which run on every visit of their loop.
fn per_visit(validation: &Validation<'_>, found: &mut Vec<TopologyDiagnostic>) {
    let model = validation.model;
    for node in 0..model.nodes.len() {
        if model.continuation_only[node] && !model.runs_before_continuation[node] {
            found.push(report(
                Report::ContinuationOnlyOnFinalVisit,
                model.location(node),
                format!(
                    "{} feeds only the next visit, but it is anchored before the decision, so it also runs on a final visit",
                    model.describe(node)
                ),
                vec![validation.id(node)],
                (model.nodes[node].name.clone(), Qualifier::Whole),
            ));
        }
    }
    for (name, entry) in validation.side_branches {
        let node = model.index_of(&crate::ConsumerGraphNode::Named(name.clone()));
        let loop_entry = model.index_of(&crate::ConsumerGraphNode::Named(entry.clone()));
        found.push(report(
            Report::SideBranchPerVisit,
            model.location(node),
            format!(
                "{} runs once on every visit of loop '{entry}' that admits it",
                model.describe(node)
            ),
            validation.ids([node, loop_entry]),
            (name.clone(), Qualifier::Whole),
        ));
    }
}
