//! `giwri why`: a static explanation of one fact about a validated graph.
//!
//! Three questions are supported: why a derived edge exists
//! ([`explain_edge`]), why a Summon is in the plan ([`explain_summon`]), and
//! what would leave a Summon skipped ([`explain_skipped_if`]) — the upstream
//! dispositions of each disposition-routed predecessor, or, for an expansion
//! template, the expansion site its activation structurally depends on. Every
//! answer is derived from facts
//! [`giwri_ritual::ValidatedRitual::validate`] and
//! [`giwri_ritual::StaticPlan::compute`] already settled; nothing here
//! re-derives graph semantics.

use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use giwri_grammar::{Disposition, Name};
use giwri_ritual::{ProducerKind, RelationKind, StaticPlan, ValidatedRitual};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// One value binding cited as a reason a value edge exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyBinding {
    pub slot: String,
    pub source: String,
    pub target: String,
}

/// The answer to `why edge <producer> <consumer>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyEdge {
    pub producer: String,
    pub consumer: String,
    pub order_only: bool,
    pub bindings: Vec<WhyBinding>,
    /// Located citations: input entries for a value edge, `after` and/or
    /// policy successors for an order-only edge.
    pub reasons: Vec<String>,
}

/// The answer to `why summon <name>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhySummon {
    pub name: String,
    pub is_entry: bool,
    pub is_template: bool,
    /// One witness path from a declared entry to `name`, inclusive of both
    /// ends. Exactly `[name]` when `name` is itself a declared entry.
    pub witness_path: Vec<String>,
    pub rank: usize,
}

/// One predecessor of a `skipped-if` Summon and how its effective policy
/// routes to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredecessorRouting {
    pub producer: String,
    /// Whether `producer` is a Summon with terminal dispositions at all;
    /// `false` for a gather, the only non-Summon producer a derived edge has
    /// — see [`ProducerKind`], which is the fact this flag renders. A gather
    /// closes when its projection is recorded and routes on no disposition.
    pub has_dispositions: bool,
    pub activates_on: Vec<String>,
    pub does_not_activate_on: Vec<String>,
}

/// One expansion site through which a template is activated, and the Summon
/// whose collection slot that site consumes.
///
/// A template has no derived incoming edge at all — validation rejects one —
/// so no disposition routing can explain why it would stay skipped. Its
/// activation dependency is structural instead: the site produces no mapped
/// activation when its collection producer fails to resolve, or when the
/// collection it records is empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpansionActivation {
    pub expansion_site: String,
    pub collection_producer: String,
}

/// The answer to `why skipped-if <name>`.
///
/// `expansion_activations` is present only for an expansion template, and is
/// omitted entirely otherwise, so every non-template answer keeps exactly the
/// shape it had before structural activation was reported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhySkippedIf {
    pub name: String,
    pub predecessors: Vec<PredecessorRouting>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expansion_activations: Vec<ExpansionActivation>,
}

fn parse_declared_producer(graph: &ValidatedRitual, raw: &str) -> Result<Name, GiwriError> {
    let name = Name::new(raw).ok();
    match name {
        Some(name) if graph.ritual().declares_producer(&name) => Ok(name),
        _ => Err(CliError::new(
            "why.edge.producer",
            CliErrorKind::UnknownProducer(raw.to_owned()),
        )
        .into()),
    }
}

fn parse_declared_consumer(graph: &ValidatedRitual, raw: &str) -> Result<Name, GiwriError> {
    let name = Name::new(raw).ok();
    match name {
        Some(name) if graph.ritual().summons.contains_key(&name) => Ok(name),
        _ => Err(CliError::new(
            "why.edge.consumer",
            CliErrorKind::UnknownConsumer(raw.to_owned()),
        )
        .into()),
    }
}

fn parse_declared_summon(
    graph: &ValidatedRitual,
    raw: &str,
    location: &'static str,
) -> Result<Name, GiwriError> {
    let name = Name::new(raw).ok();
    match name {
        Some(name) if graph.ritual().summons.contains_key(&name) => Ok(name),
        _ => Err(CliError::new(location, CliErrorKind::UnknownSummon(raw.to_owned())).into()),
    }
}

/// The `ritual.summon.<consumer>.after` and policy citations that derive an
/// order-only edge.
///
/// Called only for an order-only edge, whose producer is always a Summon: an
/// order-only edge is derived from a consumer's `after` or a producer's
/// `policy`, and both are Summon-only constructs, so `producer` always has an
/// effective policy here.
fn ordering_reasons(graph: &ValidatedRitual, producer: &Name, consumer: &Name) -> Vec<String> {
    let mut reasons = Vec::new();
    if graph.ritual().summons[consumer].after.contains(producer) {
        reasons.push(format!("ritual.summon.{consumer}.after names '{producer}'"));
    }
    let policy = graph
        .policy(producer)
        .expect("an order-only edge's producer is always a declared Summon");
    for disposition in Disposition::ALL {
        if policy.successors(disposition).contains(consumer) {
            let source = if policy.is_explicit() {
                format!("ritual.summon.{producer}.policy.{}", disposition.key())
            } else {
                format!("the settled default policy of '{producer}' (no policy declared)")
            };
            reasons.push(format!(
                "{source} activates '{consumer}' on {}",
                disposition.key()
            ));
        }
    }
    reasons
}

/// Answers `why edge <producer> <consumer>`.
///
/// # Errors
///
/// Returns [`GiwriError`] locating an unknown producer or consumer name, or
/// naming that no derived edge connects two names that are both declared.
pub fn explain_edge(
    graph: &ValidatedRitual,
    producer: &str,
    consumer: &str,
) -> Result<WhyEdge, GiwriError> {
    let producer_name = parse_declared_producer(graph, producer)?;
    let consumer_name = parse_declared_consumer(graph, consumer)?;

    let edge = graph
        .edges()
        .iter()
        .find(|edge| edge.producer == producer_name && edge.consumer == consumer_name)
        .ok_or_else(|| {
            CliError::new(
                "why.edge",
                CliErrorKind::NoSuchEdge {
                    producer: producer.to_owned(),
                    consumer: consumer.to_owned(),
                },
            )
        })?;

    let bindings: Vec<WhyBinding> = edge
        .bindings
        .iter()
        .map(|binding| WhyBinding {
            slot: binding.slot.to_string(),
            source: binding.source.keyword().to_owned(),
            target: binding.target.as_node().to_owned(),
        })
        .collect();

    let reasons = if bindings.is_empty() {
        ordering_reasons(graph, &producer_name, &consumer_name)
    } else {
        bindings
            .iter()
            .map(|binding| {
                format!(
                    "ritual.summon.{consumer_name}.input names {} '{producer_name}.{}' bound at '{}'",
                    binding.source, binding.slot, binding.target
                )
            })
            .collect()
    };

    Ok(WhyEdge {
        producer: producer_name.to_string(),
        consumer: consumer_name.to_string(),
        order_only: edge.is_order_only(),
        bindings,
        reasons,
    })
}

/// One deterministic witness path from a declared entry to `target`, found by
/// a multi-source breadth-first walk seeded by every entry in lexicographic
/// order.
fn witness_path(graph: &ValidatedRitual, target: &Name) -> Vec<Name> {
    let forward = graph.successors();
    let mut parent: BTreeMap<Name, Option<Name>> = BTreeMap::new();
    let mut queue: VecDeque<Name> = VecDeque::new();
    for entry in graph.entries() {
        parent.insert(entry.clone(), None);
        queue.push_back(entry.clone());
    }

    while let Some(node) = queue.pop_front() {
        if &node == target {
            break;
        }
        for next in forward.get(&node).into_iter().flatten() {
            if !parent.contains_key(next) {
                parent.insert(next.clone(), Some(node.clone()));
                queue.push_back(next.clone());
            }
        }
    }

    let mut path = vec![target.clone()];
    let mut cursor = target.clone();
    while let Some(Some(previous)) = parent.get(&cursor) {
        path.push(previous.clone());
        cursor = previous.clone();
    }
    path.reverse();
    path
}

fn rank_of(plan: &StaticPlan, name: &Name) -> usize {
    plan.ranks()
        .iter()
        .position(|wave| wave.contains(name))
        .expect("every planned Summon is placed in exactly one rank")
}

/// Answers `why summon <name>`.
///
/// # Errors
///
/// Returns [`GiwriError`] locating an unknown Summon name.
pub fn explain_summon(
    graph: &ValidatedRitual,
    plan: &StaticPlan,
    name: &str,
) -> Result<WhySummon, GiwriError> {
    let summon_name = parse_declared_summon(graph, name, "why.summon")?;
    let is_entry = graph.entries().contains(&summon_name);
    let path = witness_path(graph, &summon_name);

    Ok(WhySummon {
        name: summon_name.to_string(),
        is_entry,
        is_template: graph.templates().contains(&summon_name),
        witness_path: path.iter().map(ToString::to_string).collect(),
        rank: rank_of(plan, &summon_name),
    })
}

/// Every expansion site that activates `template`, paired with the collection
/// producer that site depends on, read from the validated structural
/// relations rather than re-derived from the definition.
///
/// A Summon that is not a template has none; nothing forbids two expansion
/// sites naming one template, so this is a list.
fn expansion_activations(graph: &ValidatedRitual, template: &Name) -> Vec<ExpansionActivation> {
    graph
        .relations()
        .iter()
        .filter(|relation| {
            relation.kind == RelationKind::Template && &relation.consumer == template
        })
        .map(|relation| ExpansionActivation {
            expansion_site: relation.producer.to_string(),
            collection_producer: graph
                .relations()
                .iter()
                .find(|candidate| {
                    candidate.kind == RelationKind::Collection
                        && candidate.consumer == relation.producer
                })
                .expect("every expansion site consumes exactly one declared collection slot")
                .producer
                .to_string(),
        })
        .collect()
}

/// How one direct predecessor of `consumer` routes to it.
///
/// Called only for a producer taken from the derived edge set, which is why
/// both lookups resolve: an edge's producer is a declared Summon or a declared
/// gather — never an expansion site, which declares no slots and carries its
/// connectivity as a structural relation — and every declared Summon has an
/// effective policy.
fn predecessor_routing(
    graph: &ValidatedRitual,
    producer: &Name,
    consumer: &Name,
) -> PredecessorRouting {
    let kind = graph
        .producer_kind(producer)
        .expect("a derived edge's producer is a declared Summon or gather");
    match kind {
        ProducerKind::Summon => {
            let policy = graph
                .policy(producer)
                .expect("every declared Summon has an effective policy");
            let mut activates_on = Vec::new();
            let mut does_not_activate_on = Vec::new();
            for disposition in Disposition::ALL {
                if policy.successors(disposition).contains(consumer) {
                    activates_on.push(disposition.key().to_owned());
                } else {
                    does_not_activate_on.push(disposition.key().to_owned());
                }
            }
            PredecessorRouting {
                producer: producer.to_string(),
                has_dispositions: true,
                activates_on,
                does_not_activate_on,
            }
        }
        ProducerKind::Gather => PredecessorRouting {
            producer: producer.to_string(),
            has_dispositions: false,
            activates_on: Vec::new(),
            does_not_activate_on: Vec::new(),
        },
    }
}

/// Answers `why skipped-if <name>`: which upstream dispositions of each
/// direct predecessor would leave `name` unresolved, or — for an expansion
/// template, which has no predecessor to route on — the expansion site its
/// activation structurally depends on.
///
/// # Errors
///
/// Returns [`GiwriError`] locating an unknown Summon name.
pub fn explain_skipped_if(graph: &ValidatedRitual, name: &str) -> Result<WhySkippedIf, GiwriError> {
    let summon_name = parse_declared_summon(graph, name, "why.skipped-if")?;

    let mut predecessors: Vec<Name> = graph
        .edges()
        .iter()
        .filter(|edge| edge.consumer == summon_name)
        .map(|edge| edge.producer.clone())
        .collect();
    predecessors.sort();
    predecessors.dedup();

    let predecessors = predecessors
        .into_iter()
        .map(|producer| predecessor_routing(graph, &producer, &summon_name))
        .collect();

    Ok(WhySkippedIf {
        expansion_activations: expansion_activations(graph, &summon_name),
        name: summon_name.to_string(),
        predecessors,
    })
}

/// Renders the human-readable answer to `why edge`.
#[must_use]
pub fn render_edge(answer: &WhyEdge) -> String {
    let mut lines = vec![format!(
        "{} -> {}{}",
        answer.producer,
        answer.consumer,
        if answer.order_only {
            " (order only)"
        } else {
            ""
        }
    )];
    for reason in &answer.reasons {
        lines.push(format!("  because {reason}"));
    }
    lines.join("\n")
}

/// Renders the human-readable answer to `why summon`.
#[must_use]
pub fn render_summon(answer: &WhySummon) -> String {
    let mut lines = vec![format!(
        "'{}' is placed at rank {}",
        answer.name, answer.rank
    )];
    if answer.is_entry {
        lines.push("  it is a declared entry".to_owned());
    } else {
        lines.push(format!(
            "  witness path: {}",
            answer.witness_path.join(" -> ")
        ));
    }
    if answer.is_template {
        lines.push(
            "  it is an expansion template, activated through its declared expansion site"
                .to_owned(),
        );
    }
    lines.join("\n")
}

/// Renders the human-readable answer to `why skipped-if`.
#[must_use]
pub fn render_skipped_if(answer: &WhySkippedIf) -> String {
    if !answer.expansion_activations.is_empty() {
        return answer
            .expansion_activations
            .iter()
            .map(|activation| {
                format!(
                    "'{}' is an expansion template: it is activated through expansion site '{}', which depends on collection producer '{}'",
                    answer.name, activation.expansion_site, activation.collection_producer
                )
            })
            .collect::<Vec<String>>()
            .join("\n");
    }
    if answer.predecessors.is_empty() {
        return format!("'{}' has no predecessors to leave it skipped", answer.name);
    }
    let mut lines = vec![format!(
        "'{}' is skipped unless every predecessor satisfies its dependency:",
        answer.name
    )];
    for predecessor in &answer.predecessors {
        if predecessor.has_dispositions {
            lines.push(format!(
                "  '{}' activates it on: {} (leaves it skipped on: {})",
                predecessor.producer,
                predecessor.activates_on.join(", "),
                predecessor.does_not_activate_on.join(", ")
            ));
        } else {
            lines.push(format!(
                "  '{}' is a gather: its value becomes available when its projection is recorded, with no terminal disposition to route on",
                predecessor.producer
            ));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document_loading::load;
    use giwri_grammar::WORKED_EXAMPLE;
    use std::io::Write as _;

    fn graph_and_plan(text: &str) -> (ValidatedRitual, StaticPlan) {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(text.as_bytes()).unwrap();
        let loaded = load(file.path()).unwrap();
        (loaded.graph, loaded.plan)
    }

    #[test]
    fn a_value_edge_cites_its_input_entry() {
        let (graph, _plan) = graph_and_plan(WORKED_EXAMPLE);
        let answer = explain_edge(&graph, "build", "unit-tests").unwrap();
        assert!(!answer.order_only);
        assert_eq!(answer.bindings.len(), 1);
        assert_eq!(answer.bindings[0].slot, "artifacts");
        assert_eq!(answer.bindings[0].source, "resolution");
        assert_eq!(answer.reasons.len(), 1);
        assert!(answer.reasons[0].contains("ritual.summon.unit-tests.input"));

        let json = serde_json::to_string(&answer).unwrap();
        assert_eq!(serde_json::from_str::<WhyEdge>(&json).unwrap(), answer);
    }

    #[test]
    fn an_evidence_edge_names_its_evidence_source() {
        let (graph, _plan) = graph_and_plan(WORKED_EXAMPLE);
        let answer = explain_edge(&graph, "unit-tests", "diagnose").unwrap();
        assert_eq!(answer.bindings[0].source, "evidence");
    }

    #[test]
    fn an_order_only_edge_cites_its_policy_successor() {
        let (graph, _plan) = graph_and_plan(WORKED_EXAMPLE);
        let answer = explain_edge(&graph, "unit-tests", "audit-log").unwrap();
        assert!(answer.order_only);
        assert_eq!(answer.bindings, [] as [crate::why_command::WhyBinding; 0]);
        assert!(
            answer
                .reasons
                .iter()
                .any(|reason| reason.contains("policy.resolved"))
        );
        assert!(
            answer
                .reasons
                .iter()
                .any(|reason| reason.contains("policy.contract_failed"))
        );
    }

    #[test]
    fn an_after_only_edge_with_an_explicit_empty_policy_cites_only_the_after_declaration() {
        let text = concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"a\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\npolicy.resolved = []\n",
            "[ritual.summon.b]\ncommand = [\"true\"]\nafter = [\"a\"]\n"
        );
        let (graph, _plan) = graph_and_plan(text);
        let answer = explain_edge(&graph, "a", "b").unwrap();
        assert!(answer.order_only);
        assert_eq!(answer.reasons, vec!["ritual.summon.b.after names 'a'"]);
    }

    #[test]
    fn an_after_only_edge_with_no_declared_policy_also_cites_the_settled_default() {
        let text = concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"a\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\n",
            "[ritual.summon.b]\ncommand = [\"true\"]\nafter = [\"a\"]\n"
        );
        let (graph, _plan) = graph_and_plan(text);
        let answer = explain_edge(&graph, "a", "b").unwrap();
        assert!(answer.order_only);
        assert_eq!(
            answer.reasons,
            vec![
                "ritual.summon.b.after names 'a'".to_owned(),
                "the settled default policy of 'a' (no policy declared) activates 'b' on resolved"
                    .to_owned(),
            ]
        );
    }

    #[test]
    fn unknown_edge_endpoints_are_located_errors() {
        let (graph, _plan) = graph_and_plan(WORKED_EXAMPLE);

        let unknown_producer = explain_edge(&graph, "absent", "build").unwrap_err();
        assert_eq!(unknown_producer.location(), "why.edge.producer");

        let unknown_consumer = explain_edge(&graph, "build", "absent").unwrap_err();
        assert_eq!(unknown_consumer.location(), "why.edge.consumer");

        let expansion_as_consumer =
            explain_edge(&graph, "list-scenarios", "scenario-runs").unwrap_err();
        assert_eq!(expansion_as_consumer.location(), "why.edge.consumer");

        let no_edge = explain_edge(&graph, "build", "report").unwrap_err();
        assert_eq!(no_edge.location(), "why.edge");
        assert!(no_edge.to_string().contains("no derived edge connects"));
    }

    #[test]
    fn a_declared_entry_witnesses_itself() {
        let (graph, plan) = graph_and_plan(WORKED_EXAMPLE);
        let answer = explain_summon(&graph, &plan, "fetch-sources").unwrap();
        assert!(answer.is_entry);
        assert!(!answer.is_template);
        assert_eq!(answer.witness_path, vec!["fetch-sources"]);
        assert_eq!(answer.rank, 0);
    }

    #[test]
    fn a_downstream_summon_witnesses_a_chain_from_an_entry() {
        let (graph, plan) = graph_and_plan(WORKED_EXAMPLE);
        let answer = explain_summon(&graph, &plan, "report").unwrap();
        assert!(!answer.is_entry);
        assert_eq!(
            answer.witness_path.first(),
            Some(&"fetch-sources".to_owned())
        );
        assert_eq!(answer.witness_path.last(), Some(&"report".to_owned()));
        assert!(answer.rank > 0);
    }

    #[test]
    fn a_template_witnesses_a_chain_through_expansion_wiring() {
        let (graph, plan) = graph_and_plan(WORKED_EXAMPLE);
        let answer = explain_summon(&graph, &plan, "run-scenario").unwrap();
        assert!(answer.is_template);
        assert!(!answer.is_entry);
        assert_eq!(
            answer.witness_path,
            vec![
                "fetch-sources",
                "list-scenarios",
                "scenario-runs",
                "run-scenario"
            ]
        );
    }

    #[test]
    fn unknown_summon_names_are_located_errors() {
        let (graph, plan) = graph_and_plan(WORKED_EXAMPLE);
        let error = explain_summon(&graph, &plan, "absent").unwrap_err();
        assert_eq!(error.location(), "why.summon");

        let skipped_error = explain_skipped_if(&graph, "absent").unwrap_err();
        assert_eq!(skipped_error.location(), "why.skipped-if");
    }

    #[test]
    fn skipped_if_reports_every_predecessors_disposition_routing() {
        let (graph, _plan) = graph_and_plan(WORKED_EXAMPLE);
        let answer = explain_skipped_if(&graph, "report").unwrap();
        assert_eq!(answer.name, "report");
        assert_eq!(answer.predecessors.len(), 3);

        let unit_tests = answer
            .predecessors
            .iter()
            .find(|predecessor| predecessor.producer == "unit-tests")
            .unwrap();
        assert!(unit_tests.has_dispositions);
        assert_eq!(unit_tests.activates_on, vec!["resolved".to_owned()]);
        assert!(
            unit_tests
                .does_not_activate_on
                .contains(&"contract_failed".to_owned())
        );

        let scenario_results = answer
            .predecessors
            .iter()
            .find(|predecessor| predecessor.producer == "scenario-results")
            .unwrap();
        assert!(
            !scenario_results.has_dispositions,
            "a gather has no terminal disposition"
        );

        let json = serde_json::to_string(&answer).unwrap();
        assert_eq!(serde_json::from_str::<WhySkippedIf>(&json).unwrap(), answer);
    }

    #[test]
    fn an_entry_with_no_predecessors_has_an_empty_skipped_if_answer() {
        let (graph, _plan) = graph_and_plan(WORKED_EXAMPLE);
        let answer = explain_skipped_if(&graph, "fetch-sources").unwrap();
        assert_eq!(
            answer.predecessors,
            [] as [crate::why_command::PredecessorRouting; 0]
        );
        assert_eq!(
            answer.expansion_activations,
            [] as [crate::why_command::ExpansionActivation; 0]
        );

        let value = serde_json::to_value(&answer).unwrap();
        assert!(
            value.get("expansion_activations").is_none(),
            "a non-template answer keeps the shape it had before"
        );
    }

    #[test]
    fn a_template_is_answered_by_the_expansion_site_that_activates_it() {
        let (graph, _plan) = graph_and_plan(WORKED_EXAMPLE);
        let answer = explain_skipped_if(&graph, "run-scenario").unwrap();
        assert!(
            answer.predecessors.is_empty(),
            "a template has no derived incoming edge to route on"
        );
        assert_eq!(
            answer.expansion_activations,
            vec![ExpansionActivation {
                expansion_site: "scenario-runs".to_owned(),
                collection_producer: "list-scenarios".to_owned(),
            }]
        );

        let json = serde_json::to_string(&answer).unwrap();
        assert_eq!(serde_json::from_str::<WhySkippedIf>(&json).unwrap(), answer);
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            value["expansion_activations"][0]["collection_producer"],
            "list-scenarios"
        );
    }

    #[test]
    fn edge_answers_render_their_order_only_marker_and_reasons() {
        let (graph, _plan) = graph_and_plan(WORKED_EXAMPLE);
        let value = explain_edge(&graph, "build", "unit-tests").unwrap();
        let rendered = render_edge(&value);
        assert!(rendered.starts_with("build -> unit-tests\n"));
        assert!(rendered.contains("because"));

        let order = explain_edge(&graph, "unit-tests", "audit-log").unwrap();
        assert!(render_edge(&order).starts_with("unit-tests -> audit-log (order only)"));
    }

    #[test]
    fn summon_answers_render_entry_witness_and_template_status() {
        let (graph, plan) = graph_and_plan(WORKED_EXAMPLE);

        let entry = explain_summon(&graph, &plan, "fetch-sources").unwrap();
        let rendered = render_summon(&entry);
        assert!(rendered.contains("declared entry"));

        let template = explain_summon(&graph, &plan, "run-scenario").unwrap();
        let rendered = render_summon(&template);
        assert!(rendered.contains("witness path"));
        assert!(rendered.contains("expansion template"));
    }

    #[test]
    fn skipped_if_answers_render_every_predecessor_and_the_no_predecessor_case() {
        let (graph, _plan) = graph_and_plan(WORKED_EXAMPLE);

        let answer = explain_skipped_if(&graph, "report").unwrap();
        let rendered = render_skipped_if(&answer);
        assert!(rendered.contains("'unit-tests' activates it on:"));
        assert!(rendered.contains(concat!(
            "'scenario-results' is a gather: its value becomes available when its ",
            "projection is recorded, with no terminal disposition to route on"
        )));

        let entry_answer = explain_skipped_if(&graph, "fetch-sources").unwrap();
        assert_eq!(
            render_skipped_if(&entry_answer),
            "'fetch-sources' has no predecessors to leave it skipped"
        );
    }

    #[test]
    fn a_template_answer_renders_its_structural_activation_rather_than_a_predecessor_row() {
        let (graph, _plan) = graph_and_plan(WORKED_EXAMPLE);
        let answer = explain_skipped_if(&graph, "run-scenario").unwrap();
        assert_eq!(
            render_skipped_if(&answer),
            concat!(
                "'run-scenario' is an expansion template: it is activated through expansion ",
                "site 'scenario-runs', which depends on collection producer 'list-scenarios'"
            )
        );
    }
}
