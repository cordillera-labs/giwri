//! Differential evidence against the executable reference model.
//!
//! `reference_model_expectations.toml` holds every Ritual the model's own test
//! suite compiles and a selection of their mutations, the model's verdict on
//! each, and the result alphabet it was checked with. `codes` are refused under
//! `Config::default()`; `refined` adds the one refinement production follows,
//! that exact reuse also feeds a loop through data reads.
//! `scripts/record-admission-expectations.sh` regenerates it.

use crate::consumer_ritual_validation::analyzed;
use giwri_domain::Disposition;
use giwri_grammar::{ConsumerRitual, Name};
use giwri_ritual::{
    AdmissionCondition, NodeResult, ResultAlphabetError, ResultAlphabets, derive_cohort_alphabets,
    derive_result_alphabets,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

fn cases() -> Vec<toml::Value> {
    let document: toml::Value =
        toml::from_str(include_str!("reference_model_expectations.toml")).unwrap();
    document["case"].as_array().unwrap().clone()
}

fn strings(value: &toml::Value) -> BTreeSet<&str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap())
        .collect()
}

fn names(value: &toml::Value) -> BTreeSet<Name> {
    strings(value)
        .into_iter()
        .map(|name| Name::new(name).unwrap())
        .collect()
}

/// The alphabet the model was given, in place of the one derived from the
/// authored surface.
fn model_alphabets(
    case: &toml::Value,
    ritual: &ConsumerRitual,
) -> Result<ResultAlphabets, ResultAlphabetError> {
    let mut alphabets = derive_result_alphabets(ritual)?;
    let mut given: BTreeMap<Name, Vec<NodeResult>> = BTreeMap::new();
    for result in case
        .get("result")
        .into_iter()
        .flat_map(|all| all.as_array().unwrap())
    {
        let summon = Name::new(result["summon"].as_str().unwrap()).unwrap();
        let disposition = Disposition::from_key(result["disposition"].as_str().unwrap()).unwrap();
        let detail = result.get("detail").map(|detail| detail.as_str().unwrap());
        let tests = alphabets
            .tests
            .get(&summon)
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, test)| {
                matches!(test, AdmissionCondition::Disposition { disposition: tested, detail: named, .. }
                    if *tested == disposition
                        && named.as_ref().map(|named| named.code.keyword()) == detail)
            })
            .map(|(index, _)| index)
            .collect();
        let resolved = disposition == Disposition::Resolved;
        let results = given.entry(summon).or_default();
        let result = NodeResult {
            disposition,
            labels: names(&result["labels"]),
            slots: if resolved {
                names(&result["slots"])
            } else {
                BTreeSet::new()
            },
            tests,
        };
        if !results.contains(&result) {
            results.push(result);
        }
    }
    for (summon, results) in given {
        let mut every = results.clone();
        for disposition in [
            Disposition::ExecutionFailed,
            Disposition::ContractFailed,
            Disposition::InputConflicted,
        ] {
            let plain = NodeResult {
                disposition,
                labels: BTreeSet::new(),
                slots: BTreeSet::new(),
                tests: BTreeSet::new(),
            };
            if !every.contains(&plain) {
                every.push(plain);
            }
        }
        alphabets.derived.insert(summon.clone(), results);
        alphabets.all_failures.insert(summon, every);
    }
    // A cohort's outcome sets follow from its members' results.
    derive_cohort_alphabets(ritual, &mut alphabets)?;
    Ok(alphabets)
}

/// Every refusal code one alphabet gives, as the model reports them, and
/// whether the Ritual was refused before it could be analyzed at all.
fn verdict(
    ritual: &ConsumerRitual,
    alphabets: impl FnOnce(&ConsumerRitual) -> Result<ResultAlphabets, ResultAlphabetError>,
) -> (BTreeSet<String>, bool) {
    let (refusals, unanalyzed) = match analyzed(ritual, alphabets) {
        Ok((graph, analysis)) => (analysis.refusals(ritual, &graph), false),
        Err(refusal) => (vec![refusal], true),
    };
    let codes = refusals
        .iter()
        .map(|refusal| format!("{:?}", refusal.code()))
        .collect();
    (codes, unanalyzed)
}

/// Refusals that stop production before it can report what the model does.
/// Each refuses at least what the model refuses.
const STRICTER: [&str; 10] = [
    // The production limits of plan section 7.1, over every possible failure.
    "StateSpaceTooLarge",
    // Contracts of the authored surface, which the model has no types for.
    "InvalidInput",
    "InvalidPredicate",
    "EffectfulExactReuse",
    // The model analyzes these; production does not.
    "UnsupportedGroupMember",
    "UnsupportedOptionalSource",
    "UnsupportedTemplate",
    // Reported here before the model's own code for the same Ritual: the model
    // checks cycles first, and gives an optional self-read no edge.
    "PredicateNamesCohortMember",
    "UnsafeFailFastMember",
    "UndeliverableInput",
];

/// How one case's verdict disagrees with the model's, if it does.
///
/// The codes must match exactly, with three exceptions, all of which refuse:
/// a rule that stops production first, a Ritual too malformed to analyze, and
/// section 7.3 satisfiability, which the model does not check.
fn disagreement(case: &toml::Value) -> Option<String> {
    let name = case["name"].as_str().unwrap();
    let model: BTreeSet<String> = strings(&case["refined"])
        .into_iter()
        .map(str::to_owned)
        .collect();
    let document: toml::Value = toml::from_str(case.get("ritual")?.as_str().unwrap()).unwrap();
    let ritual = match ConsumerRitual::from_authored(&document["ritual"], "ritual") {
        Ok(ritual) => ritual,
        Err(error) => {
            let unexpected = format!("{name}: {error}");
            return model.is_empty().then_some(unexpected);
        }
    };
    let (mut given, unanalyzed) = verdict(&ritual, |ritual| model_alphabets(case, ritual));
    let stricter = unanalyzed && given.iter().any(|code| STRICTER.contains(&code.as_str()));
    given.retain(|code| code != "UnsatisfiableAdmission" && code != "PreviousNotAdmitted");
    let agrees = stricter || given == model || (unanalyzed && given.is_subset(&model));
    // What `giwri validate` itself answers: it refuses whatever the model
    // refuses, and accepts whatever the model accepts but one specimen.
    let derived = verdict(&ritual, derive_result_alphabets).0;
    let accepts = derived.is_empty();
    let over_limit =
        name == "per-visit-cohorts" && derived == BTreeSet::from(["StateSpaceTooLarge".to_owned()]);
    let same_verdict = accepts == model.is_empty() || over_limit;
    let difference =
        format!("{name}: {given:?}, derived {derived:?}, but the model says {model:?}");
    (!agrees || !same_verdict).then_some(difference)
}

#[test]
fn verdicts_match_the_reference_model() {
    let cases = cases();
    // Cases differ by orders of magnitude in cost, so each thread takes the
    // next one.
    let queue = Mutex::new(cases.iter());
    let next = || queue.lock().unwrap().next();
    let disagreements: Vec<String> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    std::iter::from_fn(next)
                        .filter_map(disagreement)
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    assert_eq!(disagreements, [] as [String; 0]);
}

#[test]
fn the_fixture_holds_every_specimen_and_the_default_verdicts() {
    let cases = cases();
    let mutations = cases
        .iter()
        .filter(|case| case["name"].as_str().unwrap().contains('~'))
        .count();
    assert_eq!((cases.len(), mutations), (309, 179));
    let unauthorable: BTreeSet<&str> = cases
        .iter()
        .filter_map(|case| case.get("not_authorable")?.as_str())
        .collect();
    assert_eq!(unauthorable, BTreeSet::from(["projection"]));
    // The refinement production follows only ever adds refusals.
    for case in &cases {
        assert!(strings(&case["codes"]).is_subset(&strings(&case["refined"])));
    }
}
