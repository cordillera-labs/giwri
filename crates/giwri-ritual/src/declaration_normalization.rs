//! Canonical records for a Ritual's invocation-argument and loop-budget
//! declarations.
//!
//! These helpers encode only the declarations' local meaning. They do not
//! resolve source names or fill defaults. Named arguments are a keyed map.

use crate::document_normalization::member;
use giwri_domain::CanonicalJson;
use giwri_grammar::{ArgumentDefinition, MaxVisitsDeclaration, Name};
use std::collections::BTreeMap;

/// Canonical record for one named invocation argument definition.
///
/// Omitted shape/default fields remain omitted, preserving the distinction
/// between an unconstrained/required argument and an explicitly declared
/// constraint/default.
#[must_use]
pub fn normalized_argument_definition_record(definition: &ArgumentDefinition) -> CanonicalJson {
    let mut members = vec![member("kind", CanonicalJson::string("json"))];
    if let Some(shape) = &definition.shape {
        members.push(member("shape", shape.to_canonical_json()));
    }
    if let Some(default) = &definition.default {
        members.push(member("default", default.clone()));
    }
    CanonicalJson::object_of_distinct_members(members)
}

/// Canonical record for the keyed `[ritual.argument]` declarations.
#[must_use]
pub fn normalized_argument_definitions_record(
    definitions: &BTreeMap<Name, ArgumentDefinition>,
) -> CanonicalJson {
    keyed_records(definitions, normalized_argument_definition_record)
}

/// Canonical record for one `max_visits = { from = ... }` declaration.
#[must_use]
pub fn normalized_max_visits_record(declaration: &MaxVisitsDeclaration) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![member(
        "from",
        CanonicalJson::string(format!("invocation.{}", declaration.argument)),
    )])
}

fn keyed_records<T>(
    values: &BTreeMap<Name, T>,
    record: impl Fn(&T) -> CanonicalJson,
) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(
        values
            .iter()
            .map(|(name, value)| member(name.as_str(), record(value)))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::JsonShape;

    fn arg(shape: Option<JsonShape>, default: Option<CanonicalJson>) -> ArgumentDefinition {
        ArgumentDefinition { shape, default }
    }

    #[test]
    fn named_argument_maps_ignore_insertion_order_but_keep_names_and_values() {
        let mut arguments = BTreeMap::new();
        arguments.insert(
            Name::new("tier").unwrap(),
            arg(None, Some(CanonicalJson::string("mid"))),
        );
        arguments.insert(
            Name::new("rounds").unwrap(),
            arg(Some(JsonShape::Integer { min: 1, max: 8 }), None),
        );
        let mut reversed = BTreeMap::new();
        reversed.insert(
            Name::new("rounds").unwrap(),
            arg(Some(JsonShape::Integer { min: 1, max: 8 }), None),
        );
        reversed.insert(
            Name::new("tier").unwrap(),
            arg(None, Some(CanonicalJson::string("mid"))),
        );
        assert_eq!(
            normalized_argument_definitions_record(&arguments),
            normalized_argument_definitions_record(&reversed)
        );
        let mut changed = reversed.clone();
        changed.insert(
            Name::new("tier").unwrap(),
            arg(None, Some(CanonicalJson::string("high"))),
        );
        assert_ne!(
            normalized_argument_definitions_record(&arguments),
            normalized_argument_definitions_record(&changed)
        );
    }

    #[test]
    fn max_visits_is_explicitly_recorded() {
        let budget = MaxVisitsDeclaration {
            argument: Name::new("rounds").unwrap(),
        };
        assert_eq!(
            normalized_max_visits_record(&budget).to_canonical_bytes(),
            br#"{"from":"invocation.rounds"}"#
        );
    }
}
