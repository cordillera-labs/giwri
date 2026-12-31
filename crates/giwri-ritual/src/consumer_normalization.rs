//! The canonical record of a consumer-declared (0.6) `[ritual]` domain,
//! digested under `normalized-definition`.
//!
//! It follows the settled normalization contract
//! (`docs/workflow-definition-lineage.md`, "Normalization contract") and every
//! layout decision of [`crate::document_normalization`] — record layout
//! version [`giwri_domain::CANONICAL_RECORD_SCHEMA`], RFC 8785 member order,
//! sets ordered by canonical bytes and deduplicated, omitted fields absent,
//! authored spellings kept — and reuses its member builders for everything
//! the two surfaces share: the Ritual head, Runtime definitions, arguments,
//! and a Summon's process contract (command or boundary, `reuse`,
//! `ambiguous_retry`, `runtime`, `timeout`, `scratch`, `shared_memory`, `diagnostic_capture`,
//! `binding`, `slots`). Only the consumer-side declarations are new here.
//!
//! The record carries the Ritual domain's own surface version
//! (`ritual_schema`), so a record of another surface version can never share
//! bytes, and therefore never share an identity, with one of this version.
//!
//! # What is a set
//!
//! - `entries`, `input`, `binding`, `after`, group `members`, the
//!   alternatives of `all` and `any`, a gate's `exit` codes and `slots`, the
//!   values of an `in` comparison, a cohort criterion's atoms, and each
//!   acknowledgement's qualifiers: none can express anything by its order.
//! - `command` keeps its order; a value path (`a.b.c`) is one string.
//!
//! # What is absent
//!
//! An omitted `optional`, `when`, `again`, `stdin`, `max_visits`,
//! `fail-fast`, `tolerate` or gate `slots` is absent, so an explicitly
//! authored default (`optional = false`) has its own identity. An explicitly
//! empty `outcomes` table is recorded as `{}`: the grammar keeps it distinct
//! from no gate, so this record does too.
//!
//! # What is included
//!
//! Everything in the `[ritual]` table, including `[ritual.acknowledge]`:
//! acknowledgements change no admission, but they are authored statements
//! about the definition and change the static topology document, which this
//! digest identifies (plan §7.4). The fault overlay and metadata are other
//! domains with their own identities.

use crate::condition_normalization::{attempt_record, detail_record, exact_comparison_record};
use crate::declaration_normalization::normalized_max_visits_record;
use crate::document_normalization::{
    NormalizationError, NormalizationErrorKind, ProcessContract, RitualHead, canonical_set,
    expansion_site_members, gather_members, member, names, process_contract_members,
    push_keyed_constructs, push_unless_empty, ritual_head_members,
};
use giwri_domain::CanonicalJson;
use giwri_grammar::{
    Acknowledged, AdmissionAtom, AdmissionPredicate, CohortOutcome, CohortThreshold,
    ConsumerExpansion, ConsumerGather, ConsumerGroup, ConsumerInput, ConsumerInputSource,
    ConsumerRitualDocument, ConsumerSummon, Criterion, CriterionAtom, GateOutcome, GateSelector,
    InputDelivery, ReportQualifier, StateDeclaration,
};
use giwri_grammar::{
    Alcove, AlcoveContract, CompositionDeclarations, ConsumerRitual, DomainSchemas,
    ImportedContract, Name, ValueContract,
};

/// The canonical record of one consumer-declared `[ritual]` domain under the
/// surface versions `schemas` names: the record of a plain document, and of a
/// flattened composition, which has no document of its own.
///
/// # Errors
///
/// Returns [`NormalizationError`] locating a cohort count threshold outside
/// the exactly representable integer range, the one authored value of this
/// surface with no canonical JSON form.
pub fn normalized_consumer_ritual_record(
    ritual: &ConsumerRitual,
    schemas: &DomainSchemas,
) -> Result<CanonicalJson, NormalizationError> {
    Ok(CanonicalJson::object_of_distinct_members(ritual_members(
        ritual, schemas,
    )?))
}

/// The canonical record of a document's `[ritual]` domain: its Ritual, plus
/// the Alcoves or the contract it declares. A document declaring neither adds
/// no member, so its record is exactly
/// [`normalized_consumer_ritual_record`]'s.
///
/// # Errors
///
/// As [`normalized_consumer_ritual_record`].
pub(crate) fn normalized_document_record(
    document: &ConsumerRitualDocument,
) -> Result<CanonicalJson, NormalizationError> {
    let mut members = ritual_members(document.ritual(), &document.schemas)?;
    match document.composition() {
        None => {}
        Some(CompositionDeclarations::Alcoves(alcoves)) => {
            push_keyed_constructs(&mut members, "alcove", alcoves, alcove_record);
        }
        Some(CompositionDeclarations::Contract(contract)) => {
            members.push(member("contract", contract_record(contract)));
        }
    }
    Ok(CanonicalJson::object_of_distinct_members(members))
}

fn alcove_record(alcove: &Alcove) -> CanonicalJson {
    let inputs = alcove
        .contract
        .inputs
        .iter()
        .map(|(name, contract)| {
            let mut members = value_contract_members(contract);
            if let Some(source) = alcove.sources.get(name) {
                members.push(member("from", CanonicalJson::string(source.to_string())));
            }
            member(
                name.as_str(),
                CanonicalJson::object_of_distinct_members(members),
            )
        })
        .collect();
    let mut members = contract_members(&alcove.contract, inputs, |_| Vec::new());
    if let Some(when) = &alcove.when {
        members.push(member("when", predicate_record(when)));
    }
    push_unless_empty(&mut members, "after", names(&alcove.after));
    CanonicalJson::object_of_distinct_members(members)
}

fn contract_record(contract: &ImportedContract) -> CanonicalJson {
    let inputs = contract
        .contract
        .inputs
        .iter()
        .map(|(name, value)| {
            let mut members = value_contract_members(value);
            if let Some(source) = contract.standalone.get(name) {
                members.push(member(
                    "standalone",
                    CanonicalJson::string(source.keyword()),
                ));
            }
            member(
                name.as_str(),
                CanonicalJson::object_of_distinct_members(members),
            )
        })
        .collect();
    let mut members = contract_members(&contract.contract, inputs, |name| {
        contract
            .output_from
            .get(name)
            .map(|from| vec![member("from", CanonicalJson::string(from.to_string()))])
            .unwrap_or_default()
    });
    members.push(member(
        "result",
        CanonicalJson::string(contract.result.as_str()),
    ));
    CanonicalJson::object_of_distinct_members(members)
}

/// The members both sides of an Alcove state alike: inputs as given, each
/// output's value contract plus what `output` adds, and the outcome set.
fn contract_members(
    contract: &AlcoveContract,
    inputs: Vec<(String, CanonicalJson)>,
    output: impl Fn(&Name) -> Vec<(String, CanonicalJson)>,
) -> Vec<(String, CanonicalJson)> {
    let mut members = Vec::new();
    push_object_unless_empty(&mut members, "input", inputs);
    push_object_unless_empty(
        &mut members,
        "output",
        contract
            .outputs
            .iter()
            .map(|(name, value)| {
                let mut members = value_contract_members(value);
                members.extend(output(name));
                member(
                    name.as_str(),
                    CanonicalJson::object_of_distinct_members(members),
                )
            })
            .collect(),
    );
    members.push(member(
        "outcomes",
        CanonicalJson::array(canonical_set(
            contract
                .outcomes
                .iter()
                .map(|label| CanonicalJson::string(label.as_str()))
                .collect(),
        )),
    ));
    members
}

fn value_contract_members(contract: &ValueContract) -> Vec<(String, CanonicalJson)> {
    let mut members = vec![member(
        "kind",
        CanonicalJson::string(contract.kind.keyword()),
    )];
    if let Some(shape) = &contract.shape {
        members.push(member("shape", shape.to_canonical_json()));
    }
    members
}

fn ritual_members(
    ritual: &ConsumerRitual,
    schemas: &DomainSchemas,
) -> Result<Vec<(String, CanonicalJson)>, NormalizationError> {
    let mut members = ritual_head_members(&RitualHead {
        schemas,
        name: &ritual.name,
        entries: &ritual.entries,
        diagnostic_capture: ritual.diagnostic_capture,
        default_runtime: ritual.default_runtime.as_ref(),
        arguments: &ritual.arguments,
        runtimes: &ritual.runtimes,
    });
    push_keyed_constructs(
        &mut members,
        crate::record_members::SUMMON,
        &ritual.summons,
        summon_record,
    );
    push_keyed_constructs(
        &mut members,
        "expansion",
        &ritual.expansions,
        expansion_record,
    );
    let mut gathers = Vec::with_capacity(ritual.gathers.len());
    for (name, gather) in &ritual.gathers {
        let location = format!("ritual.gather.{name}");
        gathers.push(member(name.as_str(), gather_record(gather, &location)?));
    }
    push_object_unless_empty(&mut members, "gather", gathers);
    let mut groups = Vec::with_capacity(ritual.groups.len());
    for (name, group) in &ritual.groups {
        let location = format!("ritual.group.{name}");
        groups.push(member(name.as_str(), group_record(group, &location)?));
    }
    push_object_unless_empty(&mut members, "group", groups);
    push_keyed_constructs(
        &mut members,
        "acknowledge",
        &ritual.acknowledge,
        acknowledged_record,
    );
    Ok(members)
}

fn push_object_unless_empty(
    members: &mut Vec<(String, CanonicalJson)>,
    key: &str,
    entries: Vec<(String, CanonicalJson)>,
) {
    if !entries.is_empty() {
        members.push(member(
            key,
            CanonicalJson::object_of_distinct_members(entries),
        ));
    }
}

fn summon_record(summon: &ConsumerSummon) -> CanonicalJson {
    let mut members = process_contract_members(&ProcessContract {
        command: &summon.command,
        boundary: summon.boundary.as_ref(),
        reuse: summon.reuse,
        ambiguous_retry: summon.ambiguous_retry,
        retry: summon.retry.as_ref(),
        runtime: summon.runtime.as_ref(),
        timeout: summon.timeout.as_ref(),
        scratch: summon.scratch,
        shared_memory: summon.shared_memory,
        identity: summon.identity,
        diagnostic_capture: summon.diagnostic_capture,
        bindings: &summon.bindings,
        slots: &summon.slots,
    });
    let control = &summon.control;
    push_unless_empty(
        &mut members,
        "input",
        canonical_set(control.inputs.iter().map(input_record).collect()),
    );
    if let Some(stdin) = &control.stdin {
        members.push(member(
            "stdin",
            CanonicalJson::object_of_distinct_members(vec![member(
                "from",
                CanonicalJson::string(stdin.source.to_string()),
            )]),
        ));
    }
    if let Some(when) = &control.when {
        members.push(member("when", predicate_record(when)));
    }
    push_unless_empty(&mut members, "after", canonical_set(names(&control.after)));
    if let Some(again) = &control.again {
        members.push(member("again", predicate_record(again)));
    }
    if let Some(max_visits) = &control.max_visits {
        members.push(member(
            "max_visits",
            normalized_max_visits_record(max_visits),
        ));
    }
    push_keyed_constructs(&mut members, "state", &control.state, state_record);
    if let Some(outcomes) = &control.outcomes {
        // Present even when empty: an explicit empty table is not "no gate".
        let entries = outcomes
            .iter()
            .map(|(label, outcome)| member(label.as_str(), gate_outcome_record(outcome)))
            .collect();
        members.push(member(
            "outcomes",
            CanonicalJson::object_of_distinct_members(entries),
        ));
    }
    CanonicalJson::object_of_distinct_members(members)
}

fn input_record(input: &ConsumerInput) -> CanonicalJson {
    let mut members = vec![match &input.source {
        ConsumerInputSource::Semantic(path) => {
            member("from", CanonicalJson::string(path.to_string()))
        }
        ConsumerInputSource::Evidence(slot) => {
            member("evidence-from", CanonicalJson::string(slot.to_string()))
        }
    }];
    match &input.delivery {
        InputDelivery::Materialized { target, access } => {
            members.push(member(
                "target",
                CanonicalJson::string(target.to_authored()),
            ));
            members.push(member("access", CanonicalJson::string(access.keyword())));
        }
        InputDelivery::Environment(name) => {
            members.push(member("env", CanonicalJson::string(name.as_str())));
        }
    }
    if let Some(optional) = input.optional_declared {
        members.push(member("optional", CanonicalJson::boolean(optional)));
    }
    if let Some(when) = &input.when {
        members.push(member("when", predicate_record(when)));
    }
    CanonicalJson::object_of_distinct_members(members)
}

/// A predicate as authored: `all` and `any` hold a set of children, and an
/// atom keeps its authored keys. Nothing is distributed or simplified;
/// that is the static analysis' normal form, not authored identity.
fn predicate_record(predicate: &AdmissionPredicate) -> CanonicalJson {
    let (key, children) = match predicate {
        AdmissionPredicate::Atom(atom) => return atom_record(atom),
        AdmissionPredicate::All(children) => ("all", children),
        AdmissionPredicate::Any(children) => ("any", children),
    };
    CanonicalJson::object_of_distinct_members(vec![member(
        key,
        CanonicalJson::array(canonical_set(
            children.iter().map(predicate_record).collect(),
        )),
    )])
}

fn atom_record(atom: &AdmissionAtom) -> CanonicalJson {
    let members = match atom {
        AdmissionAtom::Outcome { producer, outcome } => vec![
            member("producer", CanonicalJson::string(producer.as_str())),
            member("outcome", CanonicalJson::string(outcome.as_str())),
        ],
        AdmissionAtom::Disposition {
            producer,
            disposition,
            detail,
            attempt,
        } => {
            let mut members = vec![
                member("producer", CanonicalJson::string(producer.as_str())),
                member("disposition", CanonicalJson::string(disposition.key())),
            ];
            if let Some(detail) = detail {
                members.push(member("detail", detail_record(detail)));
            }
            if let Some(attempt) = attempt {
                members.push(member("attempt", attempt_record(*attempt)));
            }
            members
        }
        AdmissionAtom::Value { path, comparison } => vec![
            member("value", CanonicalJson::string(path.to_string())),
            member("comparison", exact_comparison_record(comparison)),
        ],
        AdmissionAtom::Exhausted(entry) => {
            vec![member("exhausted", CanonicalJson::string(entry.as_str()))]
        }
    };
    CanonicalJson::object_of_distinct_members(members)
}

fn state_record(state: &StateDeclaration) -> CanonicalJson {
    let mut members = vec![
        member("kind", CanonicalJson::string(state.kind.keyword())),
        member("initial", CanonicalJson::string(state.initial.to_string())),
        member(
            "previous",
            CanonicalJson::string(state.previous.to_string()),
        ),
    ];
    if let Some(shape) = &state.shape {
        members.push(member("shape", shape.to_canonical_json()));
    }
    CanonicalJson::object_of_distinct_members(members)
}

fn gate_outcome_record(outcome: &GateOutcome) -> CanonicalJson {
    let mut members = match &outcome.selector {
        GateSelector::Exit(codes) => vec![member(
            "exit",
            CanonicalJson::array(canonical_set(
                codes.iter().copied().map(CanonicalJson::integer).collect(),
            )),
        )],
        GateSelector::Value { path, comparison } => {
            vec![
                member("value", CanonicalJson::string(path.to_string())),
                member("comparison", exact_comparison_record(comparison)),
            ]
        }
    };
    if let Some(slots) = &outcome.slots {
        let slots: Vec<_> = slots.iter().cloned().collect();
        members.push(member(
            "slots",
            CanonicalJson::array(canonical_set(names(&slots))),
        ));
    }
    CanonicalJson::object_of_distinct_members(members)
}

fn expansion_record(expansion: &ConsumerExpansion) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(expansion_site_members(
        &expansion.template,
        &expansion.collection,
        &expansion.key,
    ))
}

fn gather_record(
    gather: &ConsumerGather,
    location: &str,
) -> Result<CanonicalJson, NormalizationError> {
    let mut members = gather_members(&gather.expansion, &gather.member_slot);
    if let Some(outcomes) = &gather.outcomes {
        members.push(member(
            "outcomes",
            cohort_outcomes_record(outcomes, &format!("{location}.outcomes"))?,
        ));
    }
    Ok(CanonicalJson::object_of_distinct_members(members))
}

fn group_record(
    group: &ConsumerGroup,
    location: &str,
) -> Result<CanonicalJson, NormalizationError> {
    let members_list: Vec<_> = group.members.iter().cloned().collect();
    let mut members = vec![
        member(
            "members",
            CanonicalJson::array(canonical_set(names(&members_list))),
        ),
        member(
            "outcomes",
            cohort_outcomes_record(&group.outcomes, &format!("{location}.outcomes"))?,
        ),
    ];
    if let Some(fail_fast) = &group.fail_fast {
        let location = format!("{location}.fail-fast");
        let mut fail_fast_members = vec![member("stop-on", criterion_record(&fail_fast.stop_on))];
        if let Some(tolerate) = &fail_fast.tolerate {
            fail_fast_members.push(member(
                "tolerate",
                threshold_record(tolerate, &format!("{location}.tolerate"))?,
            ));
        }
        members.push(member(
            "fail-fast",
            CanonicalJson::object_of_distinct_members(fail_fast_members),
        ));
    }
    Ok(CanonicalJson::object_of_distinct_members(members))
}

fn cohort_outcomes_record(
    outcomes: &std::collections::BTreeMap<giwri_grammar::Name, CohortOutcome>,
    location: &str,
) -> Result<CanonicalJson, NormalizationError> {
    let mut entries = Vec::with_capacity(outcomes.len());
    for (label, outcome) in outcomes {
        let location = format!("{location}.{label}");
        entries.push(member(
            label.as_str(),
            cohort_outcome_record(outcome, &location)?,
        ));
    }
    Ok(CanonicalJson::object_of_distinct_members(entries))
}

/// A cohort outcome keeps its authored form: `all` is not rewritten as
/// `at-least = "100%"`, and a percentage keeps its authored spelling.
fn cohort_outcome_record(
    outcome: &CohortOutcome,
    location: &str,
) -> Result<CanonicalJson, NormalizationError> {
    let members = match outcome {
        CohortOutcome::AtLeast { threshold, of } => vec![
            member(
                "at-least",
                threshold_record(threshold, &format!("{location}.at-least"))?,
            ),
            member("of", criterion_record(of)),
        ],
        CohortOutcome::FewerThan { threshold, of } => vec![
            member(
                "fewer-than",
                threshold_record(threshold, &format!("{location}.fewer-than"))?,
            ),
            member("of", criterion_record(of)),
        ],
        CohortOutcome::All(of) => vec![member("all", criterion_record(of))],
        CohortOutcome::Any(of) => vec![member("any", criterion_record(of))],
        CohortOutcome::Vacuous => return Ok(CanonicalJson::string("vacuous")),
        CohortOutcome::Stopped => return Ok(CanonicalJson::string("stopped")),
    };
    Ok(CanonicalJson::object_of_distinct_members(members))
}

fn criterion_record(criterion: &Criterion) -> CanonicalJson {
    CanonicalJson::array(canonical_set(
        criterion
            .iter()
            .map(|atom| match atom {
                CriterionAtom::Label(label) => CanonicalJson::string(label.as_str()),
                CriterionAtom::Disposition(disposition) => {
                    CanonicalJson::object_of_distinct_members(vec![member(
                        "disposition",
                        CanonicalJson::string(disposition.key()),
                    )])
                }
            })
            .collect(),
    ))
}

fn threshold_record(
    threshold: &CohortThreshold,
    location: &str,
) -> Result<CanonicalJson, NormalizationError> {
    match threshold {
        // A parsed count came from a TOML integer, so it fits an `i64`; one
        // beyond the exactly representable range is refused below either way.
        CohortThreshold::Count(count) => CanonicalJson::exact_integer(
            i64::try_from(*count).unwrap_or(i64::MAX),
        )
        .map_err(|error| {
            NormalizationError::new(location, NormalizationErrorKind::Unrepresentable(error))
        }),
        CohortThreshold::Percent { authored, .. } => Ok(CanonicalJson::string(authored)),
    }
}

/// One node's acknowledgements: each report code with `true` for the
/// node's one report of that kind, or the set of qualifiers it names.
fn acknowledged_record(acknowledged: &Acknowledged) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(
        acknowledged
            .iter()
            .map(|(kind, qualifiers)| {
                // The grammar gives a kind either `true` (the node's one
                // report of it) or a non-empty list of names, never both.
                let named: Vec<_> = qualifiers
                    .iter()
                    .filter_map(|qualifier| match qualifier {
                        ReportQualifier::Whole => None,
                        ReportQualifier::Named(name) => Some(CanonicalJson::string(name)),
                    })
                    .collect();
                let value = if named.is_empty() {
                    CanonicalJson::boolean(true)
                } else {
                    CanonicalJson::array(canonical_set(named))
                };
                member(kind.keyword(), value)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests;
