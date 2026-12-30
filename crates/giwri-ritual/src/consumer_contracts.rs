//! Declaration-level rules of a consumer-declared Ritual.
//!
//! These need no graph. They cover the references the dependency graph would
//! otherwise follow blindly, and the constructs the reachable-state analysis
//! does not model, which are refused here rather than analyzed wrongly.

use crate::view_scopes::{
    DeclaredScope, RuntimeRequest, check_scope_composition, check_slots_outside_caches,
    delivery_scopes, resolve_runtimes,
};
use crate::{ConsumerRefusal, ConsumerRefusalCode as Code, GraphErrorKind};
use giwri_grammar::{
    AdmissionAtom, AdmissionPredicate, AdmissionValueSource, AttemptTest, BoundarySummon,
    ConsumerInputSource, ConsumerRitual, ConsumerSummon, GateSelector, Name, PublishDestination,
    SlotKind,
};
use std::collections::BTreeMap;

/// Check every declaration of the Ritual on its own.
///
/// # Errors
///
/// Returns the first located refusal, in declaration order.
pub(crate) fn check_contracts(ritual: &ConsumerRitual) -> Result<(), ConsumerRefusal> {
    check_runtimes(ritual)?;
    check_expansions(ritual)?;
    check_gathers(ritual)?;
    check_groups(ritual)?;
    for (name, summon) in &ritual.summons {
        check_inputs(name, summon)?;
        check_boundary(ritual, name, summon)?;
        check_retry(name, summon)?;
        check_predicates(name, summon)?;
        check_declared_scopes(name, summon)?;
    }
    check_templates(ritual)
}

fn check_runtimes(ritual: &ConsumerRitual) -> Result<(), ConsumerRefusal> {
    resolve_runtimes(
        ritual.default_runtime.as_ref(),
        &ritual.runtimes,
        ritual.summons.iter().filter_map(|(name, summon)| {
            summon.boundary.is_none().then_some(RuntimeRequest {
                summon: name,
                runtime: summon.runtime.as_ref(),
                reuse: summon.reuse,
            })
        }),
    )
    .map(drop)
    .map_err(|error| {
        let code = match error.kind() {
            GraphErrorKind::UnselectedRuntime(_) => Code::UnselectedRuntime,
            GraphErrorKind::EffectfulExactReuse { .. } => Code::EffectfulExactReuse,
            _ => Code::UndeclaredRuntime,
        };
        ConsumerRefusal::new(code, error.location(), error.kind().to_string())
    })
}

fn check_expansions(ritual: &ConsumerRitual) -> Result<(), ConsumerRefusal> {
    let mut sites: BTreeMap<&Name, &Name> = BTreeMap::new();
    for (name, site) in &ritual.expansions {
        let location = format!("ritual.expansion.{name}");
        let refuse = |key: &str, message: String| {
            Err(ConsumerRefusal::new(
                Code::InvalidExpansion,
                format!("{location}.{key}"),
                message,
            ))
        };
        let Some(template) = ritual.summons.get(&site.template) else {
            return refuse(
                "template",
                format!("template '{}' is not a declared Summon", site.template),
            );
        };
        if template.boundary.is_some() {
            return refuse(
                "template",
                format!("boundary Summon '{}' cannot be a template", site.template),
            );
        }
        let collection = ritual
            .summons
            .get(&site.collection.producer)
            .and_then(|summon| summon.slots.get(&site.collection.slot));
        if collection.is_none_or(|slot| slot.kind != SlotKind::Collection) {
            return refuse(
                "collection",
                format!(
                    "'{}.{}' is not a collection slot of a Summon",
                    site.collection.producer, site.collection.slot
                ),
            );
        }
        if let Some((outer, _)) = ritual
            .expansions
            .iter()
            .find(|(_, outer)| outer.template == site.collection.producer)
        {
            return refuse(
                "collection",
                format!(
                    "'{}' runs once per member of expansion '{outer}'; nested expansion is not supported",
                    site.collection.producer
                ),
            );
        }
        if let Some(first) = sites.insert(&site.template, name) {
            return Err(ConsumerRefusal::new(
                Code::UnsupportedTemplate,
                format!("{location}.template"),
                format!(
                    "template '{}' already serves expansion '{first}'; admission analysis supports one site per template",
                    site.template
                ),
            ));
        }
    }
    Ok(())
}

fn check_gathers(ritual: &ConsumerRitual) -> Result<(), ConsumerRefusal> {
    for (name, gather) in &ritual.gathers {
        let member = ritual
            .expansions
            .get(&gather.expansion)
            .and_then(|site| ritual.summons.get(&site.template))
            .and_then(|template| template.slots.get(&gather.member_slot));
        if member.is_none() {
            return Err(ConsumerRefusal::new(
                Code::InvalidGather,
                format!("ritual.gather.{name}"),
                format!(
                    "expansion '{}' has no template slot '{}'",
                    gather.expansion, gather.member_slot
                ),
            ));
        }
    }
    Ok(())
}

fn check_groups(ritual: &ConsumerRitual) -> Result<(), ConsumerRefusal> {
    let mut owners: BTreeMap<&Name, &Name> = BTreeMap::new();
    for (name, group) in &ritual.groups {
        let location = format!("ritual.group.{name}.members");
        for member in &group.members {
            if let Some(first) = owners.insert(member, name) {
                return Err(ConsumerRefusal::new(
                    Code::UnsupportedGroupMember,
                    location,
                    format!("'{member}' is already a member of group '{first}'"),
                ));
            }
            if !ritual.summons.contains_key(member) && !ritual.expansions.contains_key(member) {
                return Err(ConsumerRefusal::new(
                    Code::InvalidGroup,
                    location,
                    format!("'{member}' is neither a Summon nor an expansion"),
                ));
            }
        }
    }
    Ok(())
}

fn check_inputs(name: &Name, summon: &ConsumerSummon) -> Result<(), ConsumerRefusal> {
    for (index, input) in summon.control.inputs.iter().enumerate() {
        let location = format!("ritual.summon.{name}.input[{index}]");
        let source = match &input.source {
            ConsumerInputSource::Semantic(path) => Some(&path.source),
            ConsumerInputSource::Evidence(_) => None,
        };
        let reads_itself = match &input.source {
            ConsumerInputSource::Semantic(path) => match &path.source {
                AdmissionValueSource::Slot(slot) => &slot.producer == name,
                AdmissionValueSource::Disposition(producer) => producer == name,
                _ => false,
            },
            ConsumerInputSource::Evidence(slot) => &slot.producer == name,
        };
        // A guarded input cannot be optional, so it is not told to be.
        if reads_itself && input.when.is_some() {
            return Err(ConsumerRefusal::new(
                Code::GuardedSelfRead,
                location,
                "a guarded input selects a value of its reader's current occurrence, so it cannot read its own Summon's output or an earlier visit of it",
            ));
        }
        if reads_itself && !input.optional() {
            return Err(ConsumerRefusal::new(
                Code::NonOptionalBackEdgeInput,
                location,
                "a Summon can read only its own earlier visits, so this input must be optional = true",
            ));
        }
        if input.optional()
            && !matches!(
                source,
                None | Some(AdmissionValueSource::Slot(_) | AdmissionValueSource::Disposition(_))
            )
        {
            return Err(ConsumerRefusal::new(
                Code::UnsupportedOptionalSource,
                location,
                "only a producer's slot, disposition, or retained evidence can be optional",
            ));
        }
        if repeats_an_earlier_input(summon, index) {
            return Err(ConsumerRefusal::new(
                Code::DuplicateInput,
                location,
                "this input repeats an earlier one",
            ));
        }
    }
    if let Some(stdin) = &summon.control.stdin
        && matches!(&stdin.source.source, AdmissionValueSource::Slot(slot) if &slot.producer == name)
    {
        return Err(ConsumerRefusal::new(
            Code::NonOptionalBackEdgeInput,
            format!("ritual.summon.{name}.stdin"),
            "a Summon's standard input cannot be its own output",
        ));
    }
    Ok(())
}

/// An exit code an outcome claims resolves its attempt, so a retry policy
/// naming it could never apply.
fn check_retry(name: &Name, summon: &ConsumerSummon) -> Result<(), ConsumerRefusal> {
    let (Some(retry), Some(outcomes)) = (&summon.retry, &summon.control.outcomes) else {
        return Ok(());
    };
    for (label, outcome) in outcomes {
        let GateSelector::Exit(codes) = &outcome.selector else {
            continue;
        };
        let claimed = codes
            .iter()
            .find(|code| retry.on().contains(&AttemptTest::Exited(**code)));
        if let Some(code) = claimed {
            return Err(ConsumerRefusal::new(
                Code::InvalidRetry,
                format!("ritual.summon.{name}.retry.on"),
                format!(
                    "outcome '{label}' claims exit code {code}, so an attempt that exits with it resolves and is never retried"
                ),
            ));
        }
    }
    Ok(())
}

fn repeats_an_earlier_input(summon: &ConsumerSummon, index: usize) -> bool {
    let input = &summon.control.inputs[index];
    summon.control.inputs[..index]
        .iter()
        .any(|earlier| earlier.source == input.source && earlier.delivery == input.delivery)
}

fn check_boundary(
    ritual: &ConsumerRitual,
    name: &Name,
    summon: &ConsumerSummon,
) -> Result<(), ConsumerRefusal> {
    let Some(boundary) = &summon.boundary else {
        return Ok(());
    };
    let refuse = |key: &str, message: String| {
        Err(ConsumerRefusal::new(
            Code::InvalidBoundary,
            format!("ritual.summon.{name}.{key}"),
            message,
        ))
    };
    if summon.control.outcomes.is_some() {
        return refuse(
            "outcomes",
            "a boundary Summon declares no outcomes".to_owned(),
        );
    }
    if summon.control.again.is_some() {
        return refuse("again", "a boundary Summon cannot enter a loop".to_owned());
    }
    if let BoundarySummon::Publish(publish) = boundary {
        let reference = &publish.from;
        let kind = ritual
            .summons
            .get(&reference.producer)
            .and_then(|producer| producer.slots.get(&reference.slot))
            .map(|slot| slot.kind);
        if kind.is_none_or(|kind| kind == SlotKind::Collection) || &reference.producer == name {
            return refuse(
                "publish.from",
                format!(
                    "'{}.{}' is not a publishable slot of another Summon",
                    reference.producer, reference.slot
                ),
            );
        }
        if publish.destination == PublishDestination::MergeIntoRoot && kind != Some(SlotKind::Tree)
        {
            return refuse(
                "publish.from",
                format!(
                    "a merge into the project root publishes a tree, and '{}.{}' is a file",
                    reference.producer, reference.slot
                ),
            );
        }
    }
    Ok(())
}

/// The analysis enumerates slot values only. Other values can be compared by
/// declaring an outcome on a Summon that reads them.
fn check_predicates(name: &Name, summon: &ConsumerSummon) -> Result<(), ConsumerRefusal> {
    for (key, predicate) in [
        ("when", &summon.control.when),
        ("again", &summon.control.again),
    ] {
        if predicate.as_ref().is_some_and(tests_unmodeled_value) {
            return Err(ConsumerRefusal::new(
                Code::UnsupportedValueTest,
                format!("ritual.summon.{name}.{key}"),
                "a value test must read a JSON slot; test other values through a Summon's outcomes",
            ));
        }
    }
    Ok(())
}

fn tests_unmodeled_value(predicate: &AdmissionPredicate) -> bool {
    match predicate {
        AdmissionPredicate::Atom(AdmissionAtom::Value { path, .. }) => {
            !matches!(path.source, AdmissionValueSource::Slot(_))
        }
        AdmissionPredicate::Atom(_) => false,
        AdmissionPredicate::All(children) | AdmissionPredicate::Any(children) => {
            children.iter().any(tests_unmodeled_value)
        }
    }
}

fn check_declared_scopes(name: &Name, summon: &ConsumerSummon) -> Result<(), ConsumerRefusal> {
    let scopes: Vec<DeclaredScope> = delivery_scopes(
        name,
        summon.control.inputs.iter().map(|input| &input.delivery),
        &summon.bindings,
    );
    check_scope_composition(&scopes)
        .and_then(|()| {
            check_slots_outside_caches(
                name,
                &scopes,
                summon
                    .slots
                    .iter()
                    .filter_map(|(slot, declared)| declared.path().map(|path| (slot, path))),
            )
        })
        .map_err(|error| {
            let code = match error.kind() {
                GraphErrorKind::OverlappingInputTargets { .. } => Code::OverlappingInputTargets,
                GraphErrorKind::OverlappingCacheScope { .. } => Code::OverlappingCacheScope,
                _ => Code::DeclaredScopeConflict,
            };
            ConsumerRefusal::new(code, error.location(), error.kind().to_string())
        })
}

/// A template is admitted only by its site, so it has no admission of its own.
fn check_templates(ritual: &ConsumerRitual) -> Result<(), ConsumerRefusal> {
    for site in ritual.expansions.values() {
        let control = &ritual.summons[&site.template].control;
        let admits_itself = control.when.is_some()
            || !control.after.is_empty()
            || control.again.is_some()
            || control.max_visits.is_some()
            || !control.state.is_empty();
        if admits_itself || control.inputs.iter().any(|input| input.when.is_some()) {
            return Err(ConsumerRefusal::new(
                Code::UnsupportedTemplate,
                format!("ritual.summon.{}", site.template),
                "a template cannot declare when, after, again, max_visits, state, or a guarded input",
            ));
        }
    }
    Ok(())
}
