//! `giwri graph`: the static topology document of one Ritual (plan §7.4).
//!
//! The document is read off `ValidatedConsumerRitual::topology`, which is
//! what validation itself computed; this module only spells it in the
//! protocol's types, encodes it canonically, and renders a text view of it.

use crate::cli_error::GiwriError;
use crate::document_loading::Loaded;
use giwri_domain::CanonicalJson;
use giwri_grammar::SCHEMA_VERSION;
use giwri_protocol::{
    MachineEnvelope, MachineWarning, RuntimeOverlay, STATIC_TOPOLOGY_SCHEMA, StaticTopology,
    TopologyActivations, TopologyAlternative, TopologyAnchor, TopologyBudget, TopologyCase,
    TopologyCeilings, TopologyClaim, TopologyCohort, TopologyCohortOutcome, TopologyCondition,
    TopologyCount, TopologyDiagnostic, TopologyEdge, TopologyExit, TopologyFailFast, TopologyLimit,
    TopologyLoop, TopologyNode, TopologyOutcomes, TopologyPopulation, TopologyProducer,
    TopologyTest, TopologyThreshold,
};
use giwri_ritual as ritual;
use std::fmt::Write as _;

/// Validates the Ritual at `path` and renders its topology: the canonical
/// envelope under `--json`, the text view otherwise.
///
/// # Errors
///
/// Returns the validation refusal.
pub(crate) fn graph(
    loaded: &Loaded,
    json: bool,
    warnings: Vec<MachineWarning>,
    summon: Option<&str>,
) -> Result<String, GiwriError> {
    refuse_composed_json(loaded, json)?;
    let document = topology_of(loaded);
    let Some(summon) = summon else {
        return Ok(if json {
            canonical(&MachineEnvelope::with_warnings(document, warnings))
        } else {
            text_view(&document)
        });
    };
    let part = neighbourhood(&document, summon)?;
    Ok(if json {
        canonical(&MachineEnvelope::with_warnings(part, warnings))
    } else {
        neighbourhood_text(&part, summon)
    })
}

/// One Summon's static neighbourhood (plan 2026-11-28 §3.5): the document
/// filtered to every dependency touching it or its loop's exhaustion, the
/// claimants of each of their cases, the loops it is in or enters, the
/// groups it is a member of, and the reports that name it, with every node
/// those name. The types and node ids are the document's; an edge position
/// is renumbered into the filtered list, and a report's edges with it.
///
/// # Errors
///
/// `summon` is not a Summon of the document.
fn neighbourhood(document: &StaticTopology, summon: &str) -> Result<StaticTopology, GiwriError> {
    if !document
        .nodes
        .iter()
        .any(|node| node.id == summon && node.kind == "summon")
    {
        return Err(GiwriError::from(crate::exec_error::ExecError::new(
            "graph.summon",
            crate::exec_error::ExecErrorKind::UnknownSummon {
                summon: summon.to_owned(),
                definition: document.normalized_definition.clone(),
            },
        )));
    }
    let exhaustion = format!("{summon}.exhaustion");
    let names = |node: &str| node == summon || node == exhaustion;
    let kept: Vec<usize> = document
        .edges
        .iter()
        .enumerate()
        .filter(|(_, edge)| names(&edge.source) || names(&edge.target))
        .map(|(position, _)| position)
        .collect();
    let edges: Vec<TopologyEdge> = kept
        .iter()
        .map(|position| document.edges[*position].clone())
        .collect();
    let claimants: Vec<TopologyProducer> = document
        .claimants
        .iter()
        .filter(|producer| names(&producer.producer))
        .cloned()
        .collect();
    let loops: Vec<TopologyLoop> = document
        .loops
        .iter()
        .filter(|item| item.entry == summon || item.members.iter().any(|member| member == summon))
        .cloned()
        .collect();
    let cohorts: Vec<TopologyCohort> = document
        .cohorts
        .iter()
        .filter(|cohort| cohort.members.iter().any(|member| member == summon))
        .cloned()
        .collect();
    let diagnostics: Vec<TopologyDiagnostic> = document
        .diagnostics
        .iter()
        .filter(|found| found.nodes.iter().any(|node| names(node)))
        .map(|found| TopologyDiagnostic {
            edges: found
                .edges
                .iter()
                .filter_map(|edge| kept.iter().position(|position| position == edge))
                .collect(),
            ..found.clone()
        })
        .collect();
    let referenced = referenced_nodes(summon, &edges, &claimants, &loops, &cohorts, &diagnostics);
    let nodes = document
        .nodes
        .iter()
        .filter(|node| referenced.contains(node.id.as_str()))
        .cloned()
        .collect();
    let mut ceilings = document.ceilings.clone();
    ceilings
        .activations
        .nodes
        .retain(|count| count.id == summon);
    Ok(StaticTopology {
        topology_schema: document.topology_schema,
        normalized_definition: document.normalized_definition.clone(),
        giwri_schema: document.giwri_schema.clone(),
        ritual: document.ritual.clone(),
        nodes,
        edges,
        loops,
        cohorts,
        claimants,
        diagnostics,
        ceilings,
    })
}

/// Every node a neighbourhood's parts name, its Summon included.
fn referenced_nodes<'d>(
    summon: &'d str,
    edges: &'d [TopologyEdge],
    claimants: &'d [TopologyProducer],
    loops: &'d [TopologyLoop],
    cohorts: &'d [TopologyCohort],
    diagnostics: &'d [TopologyDiagnostic],
) -> std::collections::BTreeSet<&'d str> {
    let mut referenced: std::collections::BTreeSet<&str> =
        std::collections::BTreeSet::from([summon]);
    for edge in edges {
        referenced.extend([edge.source.as_str(), edge.target.as_str()]);
    }
    for producer in claimants {
        referenced.insert(&producer.producer);
        for case in &producer.cases {
            referenced.extend(case.claimants.iter().map(|claim| claim.claimant.as_str()));
        }
    }
    for item in loops {
        referenced.insert(&item.entry);
        referenced.extend(item.parent.as_deref());
        referenced.extend(item.members.iter().map(String::as_str));
        referenced.extend(item.exits.iter().map(|exit| exit.claimant.as_str()));
    }
    for cohort in cohorts {
        referenced.insert(&cohort.id);
        referenced.extend(cohort.members.iter().map(String::as_str));
    }
    for found in diagnostics {
        referenced.extend(found.nodes.iter().map(String::as_str));
    }
    referenced
}

/// A neighbourhood's text view: what the Summon needs (inputs and
/// conditions) and what needs it,
/// each case's potential claimants, its loops and groups, and its reports.
fn neighbourhood_text(part: &StaticTopology, summon: &str) -> String {
    let node = part
        .nodes
        .iter()
        .find(|node| node.id == summon)
        .expect("a neighbourhood holds its Summon");
    let mut view = format!(
        "summon {summon} of ritual {} (topology schema {})",
        part.ritual, part.topology_schema
    );
    if let Some(scope) = &node.scope {
        let _ = write!(view, " in {scope}");
    }
    if !node.roles.is_empty() {
        let _ = write!(view, " [{}]", node.roles.join(", "));
    }
    let dependency = |dependency: &TopologyEdge, other: &str| {
        let mut line = format!("  {}", dependency.reads.as_deref().unwrap_or(other));
        let _ = write!(line, " ({}", dependency.kind);
        if let Some(condition) = &dependency.condition {
            let _ = write!(line, " if {}", condition_text(condition));
        }
        line.push(')');
        line
    };
    view.push_str("\n\nneeds:\n");
    for read in part.edges.iter().filter(|edge| edge.target == summon) {
        let _ = writeln!(view, "{}", dependency(read, &read.source));
    }
    view.push_str("\nneeded by:\n");
    for read in part.edges.iter().filter(|edge| edge.target != summon) {
        let _ = writeln!(
            view,
            "{} by {}",
            dependency(read, &read.source),
            read.target
        );
    }
    view.push_str("\ncases:\n");
    for producer in &part.claimants {
        for case in &producer.cases {
            let _ = write!(
                view,
                "  {} {}: claimed by {}",
                producer.producer,
                case.name,
                listed(case.claimants.iter().map(|claim| match claim.alternative {
                    Some(position) => format!("{} ({} {position})", claim.claimant, claim.by),
                    None => format!("{} ({})", claim.claimant, claim.by),
                })),
            );
            if let Some(ends) = &case.ends {
                let _ = write!(view, "; otherwise ends {ends}");
            }
            view.push('\n');
        }
    }
    control_view(&mut view, part);
    if !part.diagnostics.is_empty() {
        view.push_str(
            "
reports:
",
        );
    }
    for found in &part.diagnostics {
        let _ = writeln!(view, "{}", diagnostic_line(found));
    }
    view.trim_end().to_owned()
}

/// `giwri check`: validates the Ritual at `path` and reports the §7.3
/// coverage reports of the accepted Ritual. They never refuse it, so an
/// accepted Ritual succeeds whatever they say, unless `strict` asks that
/// every one be acknowledged; a refused one fails with its refusal. Under
/// `--json` the payload is the static topology document, whose
/// `diagnostics` are the reports. The flag is whether the check passed.
///
/// # Errors
///
/// Returns the validation refusal.
pub(crate) fn check(
    loaded: &Loaded,
    json: bool,
    strict: bool,
    mut warnings: Vec<MachineWarning>,
) -> Result<(String, bool), GiwriError> {
    refuse_composed_json(loaded, json)?;
    let homes = authored_home_warnings(loaded.ritual.ritual());
    let document = static_topology(
        loaded.ritual.topology(),
        loaded.identity.normalized_definition(),
    );
    let unacknowledged = document
        .diagnostics
        .iter()
        .filter(|found| !found.acknowledged)
        .count();
    let failed = strict && unacknowledged > 0;
    let mut rendered = if json {
        warnings.extend(homes);
        canonical(&MachineEnvelope::with_warnings(document, warnings))
    } else {
        let mut text = check_text(&document);
        for warning in &homes {
            let _ = write!(
                text,
                "\n{}",
                crate::capture_warning_report::warning_line(warning)
            );
        }
        text
    };
    if failed && !json {
        let _ = write!(
            rendered,
            "\nstrict: {unacknowledged} report{} not acknowledged",
            if unacknowledged == 1 { " is" } else { "s are" }
        );
    }
    Ok((rendered, !failed))
}

/// One warning per Summon whose Runtime's authored `env.HOME` names no place
/// that Summon's payload can write.
///
/// An authored `HOME` may move the home off the facility — the composition
/// rule lets an author override any default — but a home a payload cannot
/// write is almost always a mistake, and the tools that read `HOME` (cargo,
/// git, an agent's own configuration) fail in ways far from the cause. Writable
/// means `/tmp`, the home facility, or one of the Summon's own `edit`, `create`
/// or `scratch` scopes. It is a warning and not a refusal: the payload may
/// never write its home at all.
fn authored_home_warnings(ritual: &giwri_grammar::ConsumerRitual) -> Vec<MachineWarning> {
    ritual
        .summons
        .iter()
        .filter_map(|(name, summon)| {
            let runtime = ritual::effective_runtime(ritual, name)?;
            let home = runtime.definition().env.get("HOME")?;
            let within = |place: &str| {
                let place = place.trim_end_matches('/');
                home == place || home.starts_with(&format!("{place}/"))
            };
            let writable = within("/tmp")
                || within(giwri_sandbox::HOME_FACILITY)
                || summon.bindings.iter().any(|binding| {
                    giwri_sandbox::Writability::of_binding(binding.kind)
                        == giwri_sandbox::Writability::Writable
                        && within(binding.path.as_node())
                });
            (!writable).then(|| {
                MachineWarning::new(
                    "authored_home_unwritable",
                    format!("ritual.runtime.{}.env.HOME", runtime.name()),
                    format!(
                        "'{name}' cannot write {home}: an authored HOME outside /tmp, {} and the \
                         Summon's writable scopes is a home the payload cannot write to",
                        giwri_sandbox::HOME_FACILITY
                    ),
                )
            })
        })
        .collect()
}

/// The validated Ritual's static topology document.
fn topology_of(loaded: &Loaded) -> StaticTopology {
    static_topology(
        loaded.ritual.topology(),
        loaded.identity.normalized_definition(),
    )
}

/// The static document is keyed by the root's definition alone, so a
/// composed definition has no JSON document yet (review 2 N5); its text
/// view renders.
fn refuse_composed_json(loaded: &Loaded, json: bool) -> Result<(), GiwriError> {
    if json && loaded.composed.is_some() {
        return Err(crate::why_execution_command::composed_document_refusal());
    }
    Ok(())
}

/// `check`'s text: the verdict, then one line per report. Every accepted
/// Ritual has at least one: some Summon's `execution_failed` is always
/// unhandled, since a handler can itself fail.
fn check_text(document: &StaticTopology) -> String {
    let count = document.diagnostics.len();
    let mut view = format!(
        "ritual {}: accepted with {count} report{}",
        document.ritual,
        if count == 1 { "" } else { "s" }
    );
    let acknowledged = document
        .diagnostics
        .iter()
        .filter(|found| found.acknowledged)
        .count();
    if acknowledged > 0 {
        let _ = write!(view, ", {acknowledged} acknowledged");
    }
    for found in &document.diagnostics {
        let _ = write!(view, "\n{}", diagnostic_line(found));
    }
    view
}

/// One report as `check` and the text view list it.
fn diagnostic_line(found: &TopologyDiagnostic) -> String {
    format!(
        "  {} at {}: {}{}",
        found.code,
        found.location,
        found.message,
        if found.acknowledged {
            " (acknowledged)"
        } else {
            ""
        }
    )
}

/// The RFC 8785 bytes of an envelope, through the workspace's one encoder.
pub(crate) fn canonical<T: serde::Serialize>(envelope: &MachineEnvelope<T>) -> String {
    let plain = serde_json::to_vec(envelope).expect("a protocol envelope always serializes");
    let value = CanonicalJson::parse(&plain)
        .expect("a protocol document holds only strings, booleans, and counts below the limits");
    String::from_utf8(value.to_canonical_bytes()).expect("canonical JSON is UTF-8")
}

/// The protocol document of one validated Ritual's topology.
#[must_use]
pub fn static_topology(
    topology: &ritual::ConsumerTopology,
    normalized_definition: giwri_domain::ContentDigest,
) -> StaticTopology {
    StaticTopology {
        topology_schema: STATIC_TOPOLOGY_SCHEMA,
        normalized_definition: normalized_definition.to_string(),
        giwri_schema: SCHEMA_VERSION.to_owned(),
        ritual: topology.ritual.to_string(),
        nodes: topology.nodes.iter().map(node).collect(),
        edges: topology.edges.iter().map(edge).collect(),
        loops: topology.loops.iter().map(item).collect(),
        cohorts: topology.cohorts.iter().map(cohort).collect(),
        claimants: topology.producers.iter().map(producer).collect(),
        diagnostics: topology.diagnostics.iter().map(diagnostic).collect(),
        ceilings: ceilings(&topology.ceilings),
    }
}

fn strings<T: ToString>(items: &[T]) -> Vec<String> {
    items.iter().map(ToString::to_string).collect()
}

fn json(value: &CanonicalJson) -> serde_json::Value {
    serde_json::from_slice(&value.to_canonical_bytes()).expect("canonical JSON is JSON")
}

fn node(node: &ritual::TopologyNode) -> TopologyNode {
    TopologyNode {
        id: node.id.clone(),
        kind: node.kind.keyword().to_owned(),
        owner: node.owner.as_ref().map(ToString::to_string),
        scope: node.scope.as_ref().map(ToString::to_string),
        roles: node
            .roles
            .iter()
            .map(|role| role.keyword().to_owned())
            .collect(),
        outcomes: node.outcomes.as_ref().map(|outcomes| TopologyOutcomes {
            labels: strings(&outcomes.labels),
            label_sets: outcomes.label_sets.iter().map(|set| strings(set)).collect(),
        }),
        alternatives: node
            .alternatives
            .iter()
            .map(|one| alternative(one, false))
            .collect(),
    }
}

fn alternative(alternative: &ritual::TopologyAlternative, decides: bool) -> TopologyAlternative {
    TopologyAlternative {
        conditions: alternative.conditions.iter().map(condition).collect(),
        frontier: alternative.frontier.clone(),
        decision_point: decides.then(|| alternative.decision_point.clone()),
    }
}

fn condition(condition: &ritual::TopologyCondition) -> TopologyCondition {
    TopologyCondition {
        producer: condition.producer.clone(),
        test: match &condition.test {
            ritual::TopologyTest::Outcome { any_of } => TopologyTest::Outcome {
                any_of: strings(any_of),
            },
            ritual::TopologyTest::Disposition {
                disposition,
                detail,
                attempt,
            } => TopologyTest::Disposition {
                disposition: disposition.key().to_owned(),
                detail: detail.as_ref().map(json),
                attempt: attempt.as_ref().map(json),
            },
            ritual::TopologyTest::Value { path, comparison } => TopologyTest::Value {
                path: path.clone(),
                comparison: json(comparison),
            },
            ritual::TopologyTest::Exhausted => TopologyTest::Exhausted,
        },
    }
}

fn edge(edge: &ritual::TopologyEdge) -> TopologyEdge {
    TopologyEdge {
        source: edge.source.clone(),
        target: edge.target.clone(),
        kind: edge.kind.keyword().to_owned(),
        reads: edge.reads.clone(),
        evidence: edge.evidence,
        state: edge.state.as_ref().map(ToString::to_string),
        condition: edge.condition.as_ref().map(condition),
        alternatives: edge.alternatives.clone(),
        back_edge: edge.back_edge,
    }
}

fn item(item: &ritual::TopologyLoop) -> TopologyLoop {
    TopologyLoop {
        entry: item.entry.to_string(),
        parent: item.parent.as_ref().map(ToString::to_string),
        order: item.order,
        members: item.members.clone(),
        back_edges: item.back_edges.clone(),
        budget: TopologyBudget {
            argument: item.budget_argument.to_string(),
            maximum: item.budget_maximum,
        },
        again: item
            .again
            .iter()
            .map(|one| alternative(one, true))
            .collect(),
        exits: item
            .exits
            .iter()
            .map(|exit| TopologyExit {
                claimant: exit.claimant.clone(),
                alternative: exit.alternative,
                anchors: exit
                    .anchors
                    .iter()
                    .map(|anchor| TopologyAnchor {
                        node: anchor.node.clone(),
                        conditions: anchor.conditions.iter().map(condition).collect(),
                    })
                    .collect(),
                reaches_continuation: exit.reaches_continuation,
            })
            .collect(),
        continuation_only: item.continuation_only.clone(),
        side_branches: item.side_branches.clone(),
    }
}

fn threshold(threshold: &ritual::TopologyThreshold) -> TopologyThreshold {
    match threshold {
        ritual::TopologyThreshold::Count(count) => TopologyThreshold::Count(*count),
        ritual::TopologyThreshold::Percent(authored) => {
            TopologyThreshold::Percent(authored.clone())
        }
    }
}

fn cohort(cohort: &ritual::TopologyCohort) -> TopologyCohort {
    TopologyCohort {
        id: cohort.id.to_string(),
        kind: cohort.kind.keyword().to_owned(),
        members: strings(&cohort.members),
        expansion: cohort.expansion.as_ref().map(ToString::to_string),
        template: cohort.template.as_ref().map(ToString::to_string),
        population: TopologyPopulation {
            min: cohort.population_min,
            max: cohort.population_max,
        },
        fail_fast: cohort.fail_fast.as_ref().map(|rule| TopologyFailFast {
            stop_on: strings(&rule.stop_on),
            tolerate: threshold(&rule.tolerate),
        }),
        outcomes: cohort
            .outcomes
            .iter()
            .map(|outcome| TopologyCohortOutcome {
                label: outcome.label.to_string(),
                form: outcome.form.to_owned(),
                threshold: outcome.threshold.as_ref().map(threshold),
                of: strings(&outcome.of),
            })
            .collect(),
    }
}

const fn coverage(coverage: ritual::TopologyCoverage) -> &'static str {
    match coverage {
        ritual::TopologyCoverage::All => "all",
        ritual::TopologyCoverage::Some => "some",
        ritual::TopologyCoverage::None => "none",
    }
}

fn producer(producer: &ritual::TopologyProducer) -> TopologyProducer {
    TopologyProducer {
        producer: producer.producer.clone(),
        cases: producer
            .cases
            .iter()
            .map(|case| TopologyCase {
                case: match case.case {
                    ritual::TopologyCaseKind::Outcome => "outcome",
                    ritual::TopologyCaseKind::Disposition => "disposition",
                    ritual::TopologyCaseKind::Exhaustion => "exhaustion",
                }
                .to_owned(),
                name: case.name.clone(),
                claimants: case.claimants.iter().map(claim).collect(),
                claimed: coverage(case.claimed).to_owned(),
                ends: case.ends.map(|leaf| {
                    match leaf {
                        ritual::TopologyLeaf::Success => "success",
                        ritual::TopologyLeaf::Failure => "failure",
                        ritual::TopologyLeaf::Exhausted => "exhausted",
                    }
                    .to_owned()
                }),
            })
            .collect(),
    }
}

fn claim(claim: &ritual::TopologyClaim) -> TopologyClaim {
    TopologyClaim {
        claimant: claim.claimant.clone(),
        by: match claim.by {
            ritual::TopologyClaimKind::Admission => "admission",
            ritual::TopologyClaimKind::Cohort => "cohort",
            ritual::TopologyClaimKind::Continuation => "continuation",
            ritual::TopologyClaimKind::Exhaustion => "exhaustion",
            ritual::TopologyClaimKind::Read => "read",
        }
        .to_owned(),
        alternative: claim.alternative,
        covers: coverage(claim.covers).to_owned(),
    }
}

fn diagnostic(diagnostic: &ritual::TopologyDiagnostic) -> TopologyDiagnostic {
    TopologyDiagnostic {
        code: crate::error_code::topology_report_code(diagnostic.code).to_owned(),
        location: diagnostic.location.clone(),
        message: diagnostic.message.clone(),
        nodes: diagnostic.nodes.clone(),
        edges: diagnostic.edges.clone(),
        acknowledged: diagnostic.acknowledged,
    }
}

fn ceilings(ceilings: &ritual::TopologyCeilings) -> TopologyCeilings {
    TopologyCeilings {
        activations: TopologyActivations {
            nodes: ceilings
                .activations
                .iter()
                .map(|(id, count)| TopologyCount {
                    id: id.to_string(),
                    count: *count,
                })
                .collect(),
            total: ceilings.total_activations,
            limit: ceilings.activation_limit,
        },
        loop_depth: TopologyLimit {
            deepest: Some(ceilings.deepest_loop as u64),
            limit: ceilings.loop_depth_limit as u64,
        },
        expansion_population: TopologyLimit {
            deepest: None,
            limit: ceilings.expansion_population_limit,
        },
    }
}

/// The text view: one line per fact, in the document's order.
#[must_use]
pub fn text_view(document: &StaticTopology) -> String {
    let mut view = format!(
        "ritual {} (giwri_schema {}, topology schema {})\n\nnodes:\n",
        document.ritual, document.giwri_schema, document.topology_schema
    );
    for node in &document.nodes {
        let _ = write!(view, "  {} {}", node.id, node.kind);
        if let Some(scope) = &node.scope {
            let _ = write!(view, " in {scope}");
        }
        if !node.roles.is_empty() {
            let _ = write!(view, " [{}]", node.roles.join(", "));
        }
        view.push('\n');
    }
    view.push_str("\nedges:\n");
    for (position, edge) in document.edges.iter().enumerate() {
        let _ = write!(
            view,
            "  {position}: {} -> {} {}",
            edge.source, edge.target, edge.kind
        );
        if let Some(reads) = &edge.reads {
            let _ = write!(view, " reads {reads}");
        }
        if let Some(condition) = &edge.condition {
            let _ = write!(view, " if {}", condition_text(condition));
        }
        if edge.back_edge {
            view.push_str(" (back edge)");
        }
        view.push('\n');
    }
    control_view(&mut view, document);
    claimant_view(&mut view, document);
    let ceilings = &document.ceilings;
    let _ = write!(
        view,
        "\nceilings: {} of {} activations; loop depth {} of {}; {} members per expansion",
        ceilings.activations.total,
        ceilings.activations.limit,
        ceilings.loop_depth.deepest.unwrap_or(0),
        ceilings.loop_depth.limit,
        ceilings.expansion_population.limit,
    );
    view
}

/// The overlay's text view: the static view of the definition it names
/// (`topology`), then each branch's quiescence, visits, Activations, group
/// results, stops, claimants and leaves, in the document's order.
#[must_use]
pub fn overlay_text(topology: &StaticTopology, overlay: &RuntimeOverlay) -> String {
    let mut view = text_view(topology);
    let _ = write!(
        view,
        "\n\ngraph instance {} (overlay schema {}) at snapshot {}, definition {}",
        overlay.graph_instance, overlay.overlay_schema, overlay.snapshot, overlay.definition_text
    );
    for branch in &overlay.branches {
        let _ = write!(
            view,
            "\n\nbranch {}: {}",
            branch.leaf_continuation,
            if branch.quiescent {
                "quiescent"
            } else {
                "not quiescent"
            }
        );
        for visit in &branch.visits {
            let _ = write!(view, "\n  visit {}", visit.path);
            if !visit.statuses.is_empty() {
                let _ = write!(view, " {}", visit.statuses.join(", "));
            }
            let _ = write!(view, " (budget {})", visit.budget);
            if let Some(exhaustion) = &visit.exhaustion {
                let _ = write!(view, ", {exhaustion}");
            }
            if !visit.exited_by.is_empty() {
                let _ = write!(view, ", exited by {}", visit.exited_by.join(", "));
            }
        }
        for activation in &branch.activations {
            let _ = write!(
                view,
                "\n  activation {} at {}: {}",
                activation.name(),
                place(&activation.scope),
                activation.state
            );
            if let Some(result) = &activation.result {
                let _ = write!(view, " {}", result.disposition);
                if let Some(outcomes) = &result.outcomes {
                    let _ = write!(view, " [{}]", outcomes.join(", "));
                }
            }
            let _ = write!(
                view,
                " ({}, {})",
                activation.admission.kind, activation.activation
            );
        }
        branch_populations(&mut view, topology, branch);
        for claimant in &branch.claimants {
            let _ = write!(
                view,
                "\n  {} claimant {} ({}) at {}",
                claimant.class,
                claimant.summon,
                claimant.kind,
                place(&claimant.scope)
            );
            for miss in &claimant.misses {
                let _ = write!(view, "\n    {}", miss.statement);
            }
        }
        branch_ends(&mut view, branch);
    }
    view
}

/// A branch's expansions, cohort results and stops.
fn branch_populations(
    view: &mut String,
    topology: &StaticTopology,
    branch: &giwri_protocol::OverlayBranch,
) {
    for expansion in &branch.expansions {
        let _ = write!(
            view,
            "\n  expansion {} at {}: {} members ({})",
            expansion.site,
            place(&expansion.scope),
            expansion.members.len(),
            expansion.expansion
        );
        if let Some(detail) = &expansion.detail {
            let _ = write!(view, ", {} {detail}", expansion.disposition);
        }
    }
    for cohort in &branch.cohorts {
        let _ = write!(
            view,
            "\n  {} {} at {}: [{}] of {} members",
            if topology.is_gather(&cohort.group) {
                "gather"
            } else {
                "group"
            },
            cohort.group,
            place(&cohort.scope),
            cohort.outcomes.join(", "),
            cohort.members.len()
        );
        if let Some(stop) = &cohort.stop {
            let _ = write!(view, ", stopped by {stop}");
        }
    }
    for stop in &branch.stops {
        let _ = write!(
            view,
            "\n  stop of {} at {}: {}",
            stop.group,
            place(&stop.scope),
            stop.stop
        );
    }
}

/// A branch's leaves, then the settled facts it has not claimed yet.
fn branch_ends(view: &mut String, branch: &giwri_protocol::OverlayBranch) {
    for leaf in &branch.leaves {
        let _ = write!(
            view,
            "\n  {} leaf {} at {}: {}",
            leaf.class,
            leaf.node,
            place(&leaf.scope),
            leaf.fact
        );
    }
    for fact in &branch.unclaimed {
        let _ = write!(
            view,
            "\n  unclaimed {} at {}: {}",
            fact.node,
            place(&fact.scope),
            fact.fact
        );
    }
}

/// A visit path, or the root.
fn place(scope: &str) -> &str {
    if scope.is_empty() { "root" } else { scope }
}

/// Loops and cohorts.
fn control_view(view: &mut String, document: &StaticTopology) {
    if !document.loops.is_empty() {
        view.push_str("\nloops:\n");
    }
    for item in &document.loops {
        let _ =
            writeln!(
                view,
                "  {} within {}: members {}; budget {} <= {}; exits to {}",
                item.entry,
                item.parent.as_deref().unwrap_or("the root"),
                item.members.join(", "),
                item.budget.argument,
                item.budget.maximum,
                listed(item.exits.iter().map(|exit| {
                    format!("{} (alternative {})", exit.claimant, exit.alternative)
                })),
            );
    }
    if !document.cohorts.is_empty() {
        view.push_str("\ncohorts:\n");
    }
    for cohort in &document.cohorts {
        let _ = writeln!(
            view,
            "  {} {} of {}..={} members",
            cohort.id, cohort.kind, cohort.population.min, cohort.population.max
        );
    }
}

/// Claimants and diagnostics.
fn claimant_view(view: &mut String, document: &StaticTopology) {
    view.push_str("\nclaimants:\n");
    for producer in &document.claimants {
        for case in &producer.cases {
            let _ = write!(
                view,
                "  {} {}: claimed by {}",
                producer.producer,
                case.name,
                listed(case.claimants.iter().map(|claim| match claim.alternative {
                    Some(position) => {
                        format!("{} ({} {position})", claim.claimant, claim.by)
                    }
                    None => format!("{} ({})", claim.claimant, claim.by),
                })),
            );
            if let Some(ends) = &case.ends {
                let _ = write!(view, "; otherwise ends {ends}");
            }
            view.push('\n');
        }
    }
    if !document.diagnostics.is_empty() {
        view.push_str("\ndiagnostics:\n");
    }
    for found in &document.diagnostics {
        let _ = writeln!(view, "{}", diagnostic_line(found));
    }
}

fn listed<T: AsRef<str>>(items: impl Iterator<Item = T>) -> String {
    let items: Vec<String> = items.map(|item| item.as_ref().to_owned()).collect();
    if items.is_empty() {
        "nothing".to_owned()
    } else {
        items.join(", ")
    }
}

fn condition_text(condition: &TopologyCondition) -> String {
    let test = match &condition.test {
        TopologyTest::Outcome { any_of } => format!("resolved {}", any_of.join(" or ")),
        TopologyTest::Disposition {
            disposition,
            detail,
            attempt,
        } => {
            let qualifiers = [("detail", detail), ("attempt", attempt)]
                .into_iter()
                .filter_map(|(label, value)| {
                    value.as_ref().map(|value| format!(" {label} {value}"))
                });
            std::iter::once(disposition.clone())
                .chain(qualifiers)
                .collect()
        }
        TopologyTest::Value { path, comparison } => format!("{path} {comparison}"),
        TopologyTest::Exhausted => "exhausted".to_owned(),
    };
    format!("{} {test}", condition.producer)
}

#[cfg(test)]
mod tests;
