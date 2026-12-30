//! Static source and delivery contracts for consumer inputs.

use giwri_grammar::{
    AdmissionValuePath, AdmissionValueSource, ConsumerGather, ConsumerInputSource, ConsumerRitual,
    InputDelivery, IterationField, JsonShape, Name, SlotKind, ValueContract,
};

/// A consumer input cannot be resolved or delivered under its declared contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerInputError {
    pub consumer: Name,
    /// `None` identifies stdin; an index identifies `input[index]`.
    pub input: Option<usize>,
    pub reason: &'static str,
}

/// Validate declared input and stdin source kinds and delivery adapters.
///
/// Scope, reachability, and optional input decisions are checked separately.
/// Expansion item and disposition contents have no declared shape, so only
/// their existence and adapters that require a known scalar/file are checked.
///
/// # Errors
///
/// Returns the first unknown source, invalid projection, or invalid delivery.
pub fn validate_consumer_inputs(ritual: &ConsumerRitual) -> Result<(), ConsumerInputError> {
    for (name, summon) in &ritual.summons {
        validate_environment_deliveries(ritual, name, summon)?;
        for (index, input) in summon.control.inputs.iter().enumerate() {
            validate_input(ritual, name, index, input)?;
        }
        if let Some(stdin) = &summon.control.stdin {
            validate_stdin(ritual, name, &stdin.source)?;
        }
    }
    Ok(())
}

fn validate_environment_deliveries(
    ritual: &ConsumerRitual,
    name: &Name,
    summon: &giwri_grammar::ConsumerSummon,
) -> Result<(), ConsumerInputError> {
    let environment: Vec<_> = summon
        .control
        .inputs
        .iter()
        .enumerate()
        .filter_map(|(index, input)| {
            if let InputDelivery::Environment(target) = &input.delivery {
                Some((index, input, target))
            } else {
                None
            }
        })
        .collect();
    if let Some((index, _, _)) = environment
        .iter()
        .find(|(_, _, target)| target.as_str().starts_with("GIWRI_"))
    {
        return Err(ConsumerInputError {
            consumer: name.clone(),
            input: Some(*index),
            reason: "environment name is reserved for GIWRI",
        });
    }
    let fallback = giwri_grammar::RuntimeDefinition::default();
    let runtime = summon
        .runtime
        .as_ref()
        .or(ritual.default_runtime.as_ref())
        .and_then(|runtime| ritual.runtimes.get(runtime))
        .unwrap_or(&fallback);
    let inputs: Vec<_> = environment
        .iter()
        .map(|(_, input, _)| (*input).clone())
        .collect();
    giwri_grammar::validate_consumer_input_deliveries(&inputs, runtime, &[]).map_err(|error| {
        ConsumerInputError {
            consumer: name.clone(),
            input: environment
                .get(error.input_index())
                .map(|(index, _, _)| *index),
            reason: "environment delivery collides with another input or Runtime value",
        }
    })
}

fn validate_input(
    ritual: &ConsumerRitual,
    name: &Name,
    index: usize,
    input: &giwri_grammar::ConsumerInput,
) -> Result<(), ConsumerInputError> {
    let error = |reason| ConsumerInputError {
        consumer: name.clone(),
        input: Some(index),
        reason,
    };
    let contract = match &input.source {
        ConsumerInputSource::Semantic(path) => input_contract(ritual, path).map_err(error)?,
        ConsumerInputSource::Evidence(reference) => {
            let producer = ritual
                .summons
                .get(&reference.producer)
                .filter(|producer| producer.boundary.is_none())
                .ok_or_else(|| error("evidence requires a command Summon"))?;
            let slot = producer
                .slots
                .get(&reference.slot)
                .ok_or_else(|| error("unknown evidence slot"))?;
            Some(ValueContract {
                kind: slot.kind,
                shape: slot.shape.clone(),
            })
        }
    };
    if matches!(input.delivery, InputDelivery::Environment(_))
        && !contract.as_ref().is_some_and(|contract| {
            contract.kind == SlotKind::Json
                && matches!(
                    contract.shape,
                    Some(
                        JsonShape::Boolean
                            | JsonShape::Integer { .. }
                            | JsonShape::String { .. }
                            | JsonShape::Enum { .. }
                    )
                )
        })
    {
        return Err(error(
            "environment delivery requires a constrained JSON scalar",
        ));
    }
    Ok(())
}

fn validate_stdin(
    ritual: &ConsumerRitual,
    name: &Name,
    source: &AdmissionValuePath,
) -> Result<(), ConsumerInputError> {
    let error = |reason| ConsumerInputError {
        consumer: name.clone(),
        input: None,
        reason,
    };
    let contract = input_contract(ritual, source).map_err(error)?;
    if contract.is_none_or(|contract| contract.kind != SlotKind::File) {
        return Err(error("stdin requires an immutable file"));
    }
    Ok(())
}

pub(crate) fn input_contract(
    ritual: &ConsumerRitual,
    path: &AdmissionValuePath,
) -> Result<Option<ValueContract>, &'static str> {
    let mut contract = match &path.source {
        // An element of a collection has no declared shape, so no field of
        // it is known to exist.
        AdmissionValueSource::ExpansionItem if path.fields.is_empty() => return Ok(None),
        AdmissionValueSource::ExpansionItem => {
            return Err("an expansion item has no declared JSON field");
        }
        // A population is no slot kind: the engine makes the directory, and
        // only a `target` can hold it.
        AdmissionValueSource::Slot(reference)
            if ritual.gathers.contains_key(&reference.producer)
                && reference.slot == ConsumerGather::output() =>
        {
            return if path.fields.is_empty() {
                Ok(None)
            } else {
                Err("a Gather's population has no declared JSON field")
            };
        }
        AdmissionValueSource::Disposition(producer) => {
            let summon = ritual.summons.contains_key(producer);
            let cohort =
                ritual.groups.contains_key(producer) || ritual.gathers.contains_key(producer);
            let expansion = ritual.expansions.contains_key(producer);
            if !(summon || cohort || expansion) {
                return Err("unknown disposition producer");
            }
            if let Some(field) = path.fields.first() {
                let exists = field.as_str() == "schema"
                    || if cohort {
                        matches!(field.as_str(), "outcomes" | "n")
                    } else if expansion {
                        matches!(field.as_str(), "disposition" | "detail" | "n")
                    } else {
                        matches!(field.as_str(), "disposition" | "outcomes" | "detail")
                    };
                // Nothing beneath a field is declared: `detail` and `n` may
                // be null.
                if !exists || path.fields.len() > 1 {
                    return Err("unknown disposition field");
                }
            }
            return Ok(None);
        }
        AdmissionValueSource::State { entry, slot } => {
            let summon = ritual
                .summons
                .get(entry)
                .filter(|summon| summon.control.max_visits.is_some())
                .ok_or("state source requires a loop entry")?;
            let state = summon.control.state.get(slot).ok_or("unknown state slot")?;
            ValueContract {
                kind: state.kind,
                shape: state.shape.clone(),
            }
        }
        AdmissionValueSource::Iteration { entry, field } => {
            let budget = ritual
                .summons
                .get(entry)
                .and_then(|summon| summon.control.max_visits.as_ref())
                .and_then(|budget| ritual.arguments.get(&budget.argument))
                .and_then(|argument| argument.shape.clone())
                .ok_or("iteration source requires a bounded loop entry")?;
            let shape = match (field, budget) {
                (IterationField::Number, JsonShape::Integer { max, .. }) => {
                    JsonShape::Integer { min: 1, max }
                }
                (IterationField::MaxVisits, shape @ JsonShape::Integer { .. }) => shape,
                _ => return Err("iteration source requires a bounded integer budget"),
            };
            ValueContract::json(Some(shape))
        }
        _ => crate::consumer_state::source_contract(ritual, path).ok_or("unknown input source")?,
    };
    if !path.fields.is_empty() {
        contract.shape = contract
            .shape
            .as_ref()
            .and_then(|shape| shape.field(&path.fields))
            .cloned();
        if contract.kind != SlotKind::Json || contract.shape.is_none() {
            return Err("input projects an undeclared JSON field");
        }
    }
    Ok(Some(contract))
}
