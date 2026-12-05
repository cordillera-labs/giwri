//! Complete static validation of a consumer-declared Ritual.

use crate::admission_guardrails::check_guardrails;
use crate::admission_model::{AdmissionModel, NodeKind};
use crate::admission_reachability::{ExplorationLimits, Findings, Reachability};
use crate::admission_scopes::{ScopeFacts, check_scopes, place_non_members};
use crate::consumer_contracts::check_contracts;
use crate::consumer_execution_plan::ConsumerExecutionPlan;
use crate::consumer_graph::graph_declarations;
use crate::consumer_topology::{ConsumerTopology, Validation, acknowledge, describe};
use crate::{
    ConsumerGraph, ConsumerGraphNode, ConsumerLoopAnalysis, ConsumerRefusal,
    ConsumerRefusalCode as Code, ConsumerWorkCeiling, MAX_EXPANSION_POPULATION,
    ResultAlphabetError, ResultAlphabets, analyze_work_ceiling, derive_result_alphabets,
    find_undeliverable_inputs, validate_consumer_loops, validate_exact_reuse,
};
use giwri_grammar::{ConsumerRitual, Name};
use std::collections::{BTreeMap, BTreeSet};

/// Whether an acknowledgement entry that matches no report is exempt from
/// the staleness refusal, given the producers' cases.
pub(crate) type Exemption<'e> = dyn Fn(
        &Name,
        giwri_grammar::ReportKind,
        &giwri_grammar::ReportQualifier,
        &[crate::TopologyProducer],
    ) -> bool
    + 'e;

/// A consumer-declared Ritual that passed every static check.
///
/// It can only be constructed by [`ValidatedConsumerRitual::validate`]. It
/// carries what validation proved, including the admission plan an executor
/// runs ([`Self::execution_plan`]), so that execution never re-derives it.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedConsumerRitual {
    ritual: ConsumerRitual,
    edges: BTreeSet<(ConsumerGraphNode, ConsumerGraphNode)>,
    loops: ConsumerLoopAnalysis,
    scopes: BTreeMap<Name, Name>,
    work: ConsumerWorkCeiling,
    timing_dependent: BTreeSet<(Name, usize)>,
    topology: ConsumerTopology,
    plan: ConsumerExecutionPlan,
}

impl ValidatedConsumerRitual {
    /// Run every static check the consumer-declared model has.
    ///
    /// # Errors
    ///
    /// Returns the first located refusal. A construct the analysis cannot
    /// model, or a space it cannot explore within its limits, is a refusal.
    pub fn validate(ritual: ConsumerRitual) -> Result<Self, ConsumerRefusal> {
        Self::validate_with(ritual, derive_result_alphabets, &|_, _, _, _| false)
    }

    /// Validate a flattened composition. It differs from [`Self::validate`]
    /// only in which stale acknowledgements it refuses: an entry that matches
    /// no report is refused unless `exempt` says composition explains it.
    pub(crate) fn validate_composed(
        ritual: ConsumerRitual,
        exempt: &Exemption<'_>,
    ) -> Result<Self, ConsumerRefusal> {
        Self::validate_with(ritual, derive_result_alphabets, exempt)
    }

    /// Validate against the result alphabets `alphabets` gives, which must
    /// cover every result the Ritual can have.
    pub(crate) fn validate_with(
        ritual: ConsumerRitual,
        alphabets: impl FnOnce(&ConsumerRitual) -> Result<ResultAlphabets, ResultAlphabetError>,
        exempt: &Exemption<'_>,
    ) -> Result<Self, ConsumerRefusal> {
        let (graph, analysis) = analyzed(&ritual, alphabets)?;
        if let Some(refusal) = analysis.refusals(&ritual, &graph).into_iter().next() {
            return Err(refusal);
        }
        let scopes = analysis.side_branch_scopes();
        let loops = graph.analyze_loops(&scopes, &analysis.bypassed)?;
        let work = check_work(&ritual, &loops, &analysis.model)?;
        let mut topology = describe(&Validation {
            ritual: &ritual,
            graph: &graph,
            model: &analysis.model,
            findings: &analysis.findings,
            alphabets: &analysis.alphabets,
            side_branches: &scopes,
            work: &work,
        });
        acknowledge(
            &ritual,
            &topology.producers,
            &mut topology.diagnostics,
            exempt,
        )?;
        Ok(Self {
            plan: ConsumerExecutionPlan::of_model(&analysis.model, &analysis.alphabets),
            topology,
            edges: graph
                .edges()
                .map(|(source, target, _)| (source.clone(), target.clone()))
                .collect(),
            loops,
            scopes,
            work,
            timing_dependent: analysis.located(&analysis.findings.timing_dependent),
            ritual,
        })
    }

    /// The definition these results were proved about.
    #[must_use]
    pub const fn ritual(&self) -> &ConsumerRitual {
        &self.ritual
    }

    /// The Runtime definition `summon` executes under: its own selection or
    /// the Ritual's default. `None` for a name this Ritual does not declare.
    #[must_use]
    pub fn runtime(&self, summon: &Name) -> Option<&giwri_grammar::RuntimeDefinition> {
        crate::effective_runtime(&self.ritual, summon).map(|runtime| runtime.definition())
    }

    /// The distinct dependencies between declared producers and consumers,
    /// back edges and loop exhaustions included.
    #[must_use]
    pub const fn edges(&self) -> &BTreeSet<(ConsumerGraphNode, ConsumerGraphNode)> {
        &self.edges
    }

    /// The loop forest and the inputs read from earlier visits.
    #[must_use]
    pub const fn loops(&self) -> &ConsumerLoopAnalysis {
        &self.loops
    }

    /// The loop each Summon outside every loop runs once per visit of. A
    /// Summon that runs at most once per Ritual is absent.
    #[must_use]
    pub const fn side_branch_scopes(&self) -> &BTreeMap<Name, Name> {
        &self.scopes
    }

    /// The worst-case number of Summon Activations.
    #[must_use]
    pub const fn work(&self) -> &ConsumerWorkCeiling {
        &self.work
    }

    /// The static topology of the Ritual (plan §7.4), read off this
    /// validation's own results.
    #[must_use]
    pub const fn topology(&self) -> &ConsumerTopology {
        &self.topology
    }

    /// The admission plan an executor runs: the alternatives, frontiers,
    /// scopes and loop forest this validation explored.
    #[must_use]
    pub const fn execution_plan(&self) -> &ConsumerExecutionPlan {
        &self.plan
    }

    /// Optional inputs whose presence depends on when a stop cancelled their
    /// producer, as (consumer, input index).
    #[must_use]
    pub const fn timing_dependent_inputs(&self) -> &BTreeSet<(Name, usize)> {
        &self.timing_dependent
    }
}

/// What the reachable-state analysis of one Ritual found.
pub(crate) struct Analysis {
    pub(crate) model: AdmissionModel,
    scopes: ScopeFacts,
    pub(crate) findings: Findings,
    bypassed: BTreeSet<(Name, usize)>,
    /// The result alphabets the analysis was run under.
    pub(crate) alphabets: ResultAlphabets,
}

impl Analysis {
    /// Every refusal, most fundamental first.
    pub(crate) fn refusals(
        &self,
        ritual: &ConsumerRitual,
        graph: &ConsumerGraph,
    ) -> Vec<ConsumerRefusal> {
        let mut refusals = Vec::new();
        let loops = validate_consumer_loops(
            ritual,
            graph,
            &self.side_branch_scopes(),
            &self.bypassed,
            crate::MAX_ADMISSION_ALTERNATIVES,
        );
        if let Err(error) = &loops {
            refusals.push(error.clone().into());
        }
        refusals.extend(self.undeliverable_refusals());
        refusals.extend(check_entries(ritual, &self.model));
        // What is wrong with one predicate alone is reported before what it
        // makes of the scopes around it.
        let (predicates, others): (Vec<_>, Vec<_>) =
            self.findings.refusals.iter().cloned().partition(|refusal| {
                matches!(
                    refusal.code(),
                    Code::UnsatisfiableAdmission | Code::NonExclusiveAlternatives
                )
            });
        refusals.extend(predicates);
        refusals.extend(check_scopes(&self.model, &self.scopes));
        refusals.extend(check_guardrails(&self.model, &self.scopes));
        refusals.extend(others);
        if let Ok(loops) = &loops {
            let conditional = self.located(&self.findings.conditional_previous);
            if let Err(error) = validate_exact_reuse(ritual, graph, loops, &conditional) {
                refusals.push(error.into());
            }
        }
        refusals
    }

    fn located(&self, inputs: &BTreeSet<(usize, usize)>) -> BTreeSet<(Name, usize)> {
        inputs
            .iter()
            .map(|&(node, input)| (self.model.nodes[node].name.clone(), input))
            .collect()
    }

    /// The computed loop of each Summon that is in no loop.
    fn side_branch_scopes(&self) -> BTreeMap<Name, Name> {
        let model = &self.model;
        model
            .nodes
            .iter()
            .enumerate()
            .filter(|(node, described)| {
                described.kind == NodeKind::Summon
                    && described.template_of.is_none()
                    && model.member_loop[*node].is_none()
            })
            .filter_map(|(node, described)| {
                let entry = model.loops[model.scope[node]?].entry;
                Some((described.name.clone(), model.nodes[entry].name.clone()))
            })
            .collect()
    }

    fn undeliverable_refusals(&self) -> Vec<ConsumerRefusal> {
        self.model
            .undeliverable
            .iter()
            .map(|&(node, input)| {
                let read = &self.model.nodes[node].inputs[input];
                let producer = read
                    .source
                    .producer()
                    .map_or_else(String::new, |producer| self.model.describe(producer));
                ConsumerRefusal::new(
                    Code::UndeliverableInput,
                    read.location.clone(),
                    format!(
                        "{producer} is never in the causal history of {}, so this input could never be delivered",
                        self.model.describe(node)
                    ),
                )
            })
            .collect()
    }
}

/// Check the declarations, and analyze what they make reachable.
///
/// # Errors
///
/// Refuses a Ritual too malformed to analyze.
pub(crate) fn analyzed(
    ritual: &ConsumerRitual,
    alphabets: impl FnOnce(&ConsumerRitual) -> Result<ResultAlphabets, ResultAlphabetError>,
) -> Result<(ConsumerGraph, Analysis), ConsumerRefusal> {
    check_contracts(ritual)?;
    let graph = ConsumerGraph::from_ritual(ritual)?;
    let analysis = analyze(ritual, &graph, &alphabets(ritual)?)?;
    Ok((graph, analysis))
}

/// Classify previous-visit inputs, place non-members, and explore.
///
/// Some reads are previous-visit only because a reachable state bypasses their
/// producer, or because a side branch's scope is inside a loop. Both are known
/// only after analysis, so the model is built once without them and, if there
/// are any, once with them. A classification that then changes again has no
/// stable meaning and is refused.
fn analyze(
    ritual: &ConsumerRitual,
    graph: &ConsumerGraph,
    alphabets: &ResultAlphabets,
) -> Result<Analysis, ConsumerRefusal> {
    let first = analyze_once(ritual, graph, alphabets, &BTreeMap::new(), &BTreeSet::new())?;
    let classified = |analysis: &Analysis| {
        let scopes = analysis.side_branch_scopes();
        let bypassed = analysis.located(&analysis.findings.bypassed);
        graph
            .classify_previous_inputs(&scopes, &bypassed)
            .map(|previous| (scopes, bypassed, previous))
    };
    let unclassified = graph.classify_previous_inputs(&BTreeMap::new(), &BTreeSet::new())?;
    let (scopes, bypassed, previous) = classified(&first)?;
    if previous == unclassified {
        return Ok(first);
    }
    let second = analyze_once(ritual, graph, alphabets, &scopes, &bypassed)?;
    require_stable(&previous, &classified(&second)?.2)?;
    Ok(second)
}

fn require_stable<T: PartialEq>(assumed: &T, found: &T) -> Result<(), ConsumerRefusal> {
    if assumed == found {
        return Ok(());
    }
    Err(ConsumerRefusal::new(
        Code::PreviousVisitUnstable,
        "ritual",
        "which inputs read an earlier visit depends on that classification itself; make one of the optional reads a state with an initial",
    ))
}

fn analyze_once(
    ritual: &ConsumerRitual,
    graph: &ConsumerGraph,
    alphabets: &ResultAlphabets,
    scopes: &BTreeMap<Name, Name>,
    bypassed: &BTreeSet<(Name, usize)>,
) -> Result<Analysis, ConsumerRefusal> {
    let loops = graph.analyze_loops(scopes, bypassed)?;
    let mut model = AdmissionModel::assemble(ritual, graph, &loops, bypassed, alphabets)?;
    let facts = place_non_members(&mut model)?;
    model.settle_previous_loops();
    let analysis = Analysis {
        model,
        scopes: facts,
        findings: Findings::default(),
        bypassed: bypassed.clone(),
        alphabets: alphabets.clone(),
    };
    let undeliverable = undeliverable_inputs(ritual, graph, &loops, &analysis)?;
    let mut model = analysis.model;
    model.undeliverable = model
        .nodes
        .iter()
        .enumerate()
        .flat_map(|(node, described)| {
            undeliverable
                .iter()
                .filter(|(name, _)| described.kind == NodeKind::Summon && name == &described.name)
                .map(move |(_, input)| (node, *input))
        })
        .collect();
    let findings =
        Reachability::of_ritual(&model, &model.derived, ExplorationLimits::default())?.check();
    Ok(Analysis {
        model,
        scopes: analysis.scopes,
        findings,
        bypassed: analysis.bypassed,
        alphabets: analysis.alphabets,
    })
}

fn undeliverable_inputs(
    ritual: &ConsumerRitual,
    graph: &ConsumerGraph,
    loops: &ConsumerLoopAnalysis,
    analysis: &Analysis,
) -> Result<BTreeSet<(Name, usize)>, ConsumerRefusal> {
    let (controls, sites) = graph_declarations(ritual);
    let inputs = graph.derive_undeliverable_analysis_inputs(
        &controls,
        &sites,
        loops,
        &analysis.side_branch_scopes(),
        &analysis.bypassed,
    );
    let inputs = inputs?;
    Ok(find_undeliverable_inputs(&inputs.edges, &inputs.candidates)
        .iter()
        .map(|candidate| inputs.candidate_locations[candidate].clone())
        .collect())
}

/// The Ritual's roots are declared: an entry waits for nothing, and nothing
/// else may start by itself.
fn check_entries(ritual: &ConsumerRitual, model: &AdmissionModel) -> Vec<ConsumerRefusal> {
    let mut refusals = Vec::new();
    let mut refuse = |location: &str, message: String| {
        refusals.push(ConsumerRefusal::new(Code::InvalidEntry, location, message));
    };
    for entry in &ritual.entries {
        if !ritual.summons.contains_key(entry) {
            refuse(
                "ritual.entries",
                format!("'{entry}' is not a declared Summon"),
            );
        }
    }
    for (node, described) in model.nodes.iter().enumerate() {
        if described.kind != NodeKind::Summon {
            continue;
        }
        let declared = ritual.entries.contains(&described.name);
        let waits = described.template_of.is_some()
            || model.first[node]
                .iter()
                .any(|alternative| !alternative.requirements.is_empty());
        if declared && waits {
            refuse(
                "ritual.entries",
                format!(
                    "{} waits for other facts, so it is not an entry",
                    model.describe(node)
                ),
            );
        }
        if !declared && !waits {
            refuse(
                &model.location(node),
                format!(
                    "{} waits for nothing, so it must be listed in entries",
                    model.describe(node)
                ),
            );
        }
    }
    refusals
}

fn check_work(
    ritual: &ConsumerRitual,
    loops: &ConsumerLoopAnalysis,
    model: &AdmissionModel,
) -> Result<ConsumerWorkCeiling, ConsumerRefusal> {
    let scopes = model
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, described)| matches!(described.kind, NodeKind::Summon | NodeKind::Site))
        .map(|(node, described)| {
            let scope =
                model.scope[node].map(|item| model.nodes[model.loops[item].entry].name.clone());
            (described.name.clone(), scope)
        })
        .collect();
    let ceilings = ritual
        .expansions
        .keys()
        .map(|site| (site.clone(), MAX_EXPANSION_POPULATION))
        .collect();
    Ok(analyze_work_ceiling(
        ritual,
        &loops.loops,
        &scopes,
        &ceilings,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_classification_that_changes_its_own_premise_is_refused() {
        assert_eq!(require_stable(&1, &1), Ok(()));
        let refusal = require_stable(&1, &2).unwrap_err();
        assert_eq!(refusal.code(), Code::PreviousVisitUnstable);
    }
}
