//! Cohort gates: groups and Gathers (§4.7).

use super::{
    TopologyCohort, TopologyCohortOutcome, TopologyFailFast, TopologyThreshold, Validation,
};
use crate::consumer_cohort::{EXPANSION_POPULATIONS, static_population};
use giwri_grammar::{CohortOutcome, CohortThreshold, Criterion, Name};

pub(super) fn cohorts(validation: &Validation<'_>) -> Vec<TopologyCohort> {
    let model = validation.model;
    let mut cohorts: Vec<TopologyCohort> = model
        .nodes
        .iter()
        .filter_map(|described| {
            let cohort = described.cohort.as_ref()?;
            let site = cohort.site;
            let population = site.map_or_else(
                || static_population(cohort.members.len()),
                |_| EXPANSION_POPULATIONS,
            );
            let mut members: Vec<_> = cohort
                .members
                .iter()
                .map(|&member| model.nodes[member].name.clone())
                .collect();
            members.sort();
            Some(TopologyCohort {
                id: described.name.clone(),
                kind: described.kind,
                members,
                expansion: site.map(|site| model.nodes[site].name.clone()),
                template: site
                    .and_then(|site| model.nodes[site].template)
                    .map(|template| model.nodes[template].name.clone()),
                population_min: *population.start(),
                population_max: *population.end(),
                fail_fast: cohort.fail_fast.as_ref().map(|rule| TopologyFailFast {
                    stop_on: spellings(&rule.stop_on),
                    tolerate: rule
                        .tolerate
                        .as_ref()
                        .map_or(TopologyThreshold::Count(0), threshold),
                }),
                outcomes: cohort
                    .outcomes
                    .iter()
                    .map(|(label, rule)| {
                        let (form, threshold, of) = match rule {
                            CohortOutcome::AtLeast { threshold: at, of } => {
                                ("at_least", Some(threshold(at)), spellings(of))
                            }
                            CohortOutcome::FewerThan { threshold: at, of } => {
                                ("fewer_than", Some(threshold(at)), spellings(of))
                            }
                            CohortOutcome::All(of) => ("all", None, spellings(of)),
                            CohortOutcome::Any(of) => ("any", None, spellings(of)),
                            CohortOutcome::Vacuous => ("vacuous", None, Vec::new()),
                            CohortOutcome::Stopped => ("stopped", None, Vec::new()),
                        };
                        TopologyCohortOutcome {
                            label: label.clone(),
                            form,
                            threshold,
                            of,
                        }
                    })
                    .collect(),
            })
        })
        .collect();
    cohorts.sort_by(|left, right| left.id.cmp(&right.id));
    cohorts
}

fn threshold(authored: &CohortThreshold) -> TopologyThreshold {
    match authored {
        CohortThreshold::Count(count) => TopologyThreshold::Count(*count),
        CohortThreshold::Percent { authored, .. } => TopologyThreshold::Percent(authored.clone()),
    }
}

/// A criterion's atoms by the member-result names they match; a disposition
/// atom by its reserved spelling.
fn spellings(criterion: &Criterion) -> Vec<Name> {
    crate::cohort_validation::criterion_names(criterion)
        .into_iter()
        .collect()
}
