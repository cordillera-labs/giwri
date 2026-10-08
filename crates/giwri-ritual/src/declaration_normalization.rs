//! Canonical records for the standalone 0.5.1 typed declaration grammar.
//!
//! These helpers encode only the declarations' local meaning. They do not
//! resolve source names or fill defaults. Named arguments and carries are
//! keyed maps; typed inputs are an unordered set. A typed input's materialized
//! target is encoded by its canonical view node, so an inert trailing slash
//! does not alter identity.

use crate::document_normalization::{canonical_set, member};
use giwri_domain::CanonicalJson;
use giwri_grammar::{
    ArgumentDefinition, CarryDeclaration, InputDelivery, InputValueSource, MaxVisitsDeclaration,
    Name, TypedInput, TypedStdin,
};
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

/// Canonical record for one named immutable carry declaration.
#[must_use]
pub fn normalized_carry_declaration_record(declaration: &CarryDeclaration) -> CanonicalJson {
    let mut members = vec![
        member("kind", CanonicalJson::string(declaration.kind.keyword())),
        member(
            "first",
            CanonicalJson::string(declaration.first.to_string()),
        ),
        member("next", CanonicalJson::string(declaration.next.to_string())),
    ];
    if let Some(shape) = &declaration.shape {
        members.push(member("shape", shape.to_canonical_json()));
    }
    CanonicalJson::object_of_distinct_members(members)
}

/// Canonical record for keyed `carry.<name>` declarations.
#[must_use]
pub fn normalized_carry_declarations_record(
    declarations: &BTreeMap<Name, CarryDeclaration>,
) -> CanonicalJson {
    keyed_records(declarations, normalized_carry_declaration_record)
}

/// Canonical record for one typed input and its chosen delivery destination.
#[must_use]
pub fn normalized_typed_input_record(input: &TypedInput) -> CanonicalJson {
    let (source_key, source) = match &input.source {
        InputValueSource::Semantic(source) => ("from", source.to_string()),
        InputValueSource::Evidence(source) => ("evidence-from", source.to_string()),
    };
    let mut members = vec![member(source_key, CanonicalJson::string(source))];
    match &input.delivery {
        InputDelivery::Materialized { target, access } => {
            members.push(member("target", CanonicalJson::string(target.as_node())));
            members.push(member("access", CanonicalJson::string(access.keyword())));
        }
        InputDelivery::Environment(name) => {
            members.push(member("env", CanonicalJson::string(name.as_str())));
        }
    }
    CanonicalJson::object_of_distinct_members(members)
}

/// Canonical record for typed inputs, whose authored order and exact repeats
/// carry no additional meaning.
#[must_use]
pub fn normalized_typed_inputs_record(inputs: &[TypedInput]) -> CanonicalJson {
    CanonicalJson::array(canonical_set(
        inputs.iter().map(normalized_typed_input_record).collect(),
    ))
}

/// Canonical record for one immutable-file standard-input declaration.
#[must_use]
pub fn normalized_typed_stdin_record(stdin: &TypedStdin) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![member(
        "from",
        CanonicalJson::string(stdin.source.to_string()),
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
    use giwri_grammar::{
        AccessMode, EnvironmentVariableName, JsonShape, SlotKind, SlotRef, ValueSource, ViewPath,
    };

    fn arg(shape: Option<JsonShape>, default: Option<CanonicalJson>) -> ArgumentDefinition {
        ArgumentDefinition { shape, default }
    }

    fn typed_input(source: &str, target: &str) -> TypedInput {
        TypedInput {
            source: InputValueSource::Semantic(ValueSource::parse(source).unwrap()),
            delivery: InputDelivery::Materialized {
                target: ViewPath::new(target).unwrap(),
                access: AccessMode::Read,
            },
        }
    }

    #[test]
    fn named_argument_and_carry_maps_ignore_insertion_order_but_keep_names_and_values() {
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

        let carry = CarryDeclaration {
            kind: SlotKind::Json,
            shape: Some(JsonShape::Boolean),
            first: ValueSource::parse("invocation.start").unwrap(),
            next: SlotRef::parse("fold.choice").unwrap(),
        };
        let mut carries = BTreeMap::new();
        carries.insert(Name::new("choice").unwrap(), carry.clone());
        let mut reordered = BTreeMap::new();
        reordered.insert(Name::new("choice").unwrap(), carry.clone());
        assert_eq!(
            normalized_carry_declarations_record(&carries),
            normalized_carry_declarations_record(&reordered)
        );
        let changed = CarryDeclaration {
            next: SlotRef::parse("fold.other").unwrap(),
            ..carry
        };
        reordered.insert(Name::new("choice").unwrap(), changed);
        assert_ne!(
            normalized_carry_declarations_record(&carries),
            normalized_carry_declarations_record(&reordered)
        );
    }

    #[test]
    fn typed_inputs_are_a_set_and_destination_slash_is_inert() {
        let a = typed_input("visit.plan", "/in/plan");
        let same_node = typed_input("visit.plan", "/in/plan/");
        let b = typed_input("invocation.tier", "/in/tier");
        assert_eq!(
            normalized_typed_inputs_record(&[a.clone(), b.clone()]),
            normalized_typed_inputs_record(&[b.clone(), same_node.clone(), a.clone()])
        );
        assert_eq!(
            normalized_typed_input_record(&a),
            normalized_typed_input_record(&same_node)
        );
        let changed_source = typed_input("visit.other", "/in/plan");
        assert_ne!(
            normalized_typed_input_record(&a),
            normalized_typed_input_record(&changed_source)
        );
        let env = TypedInput {
            source: a.source.clone(),
            delivery: InputDelivery::Environment(EnvironmentVariableName::new("PLAN").unwrap()),
        };
        assert_ne!(
            normalized_typed_input_record(&a),
            normalized_typed_input_record(&env)
        );

        let evidence = TypedInput {
            source: InputValueSource::Evidence(SlotRef::parse("build.stdout").unwrap()),
            delivery: InputDelivery::Materialized {
                target: ViewPath::new("/in/build.log").unwrap(),
                access: AccessMode::Read,
            },
        };
        let evidence_record = normalized_typed_input_record(&evidence);
        let evidence_source = evidence_record
            .members()
            .unwrap()
            .iter()
            .find(|(key, _)| key == "evidence-from")
            .and_then(|(_, value)| value.text());
        assert_eq!(evidence_source, Some("build.stdout"));
    }

    #[test]
    fn max_visits_and_stdin_source_are_explicitly_recorded() {
        let budget = MaxVisitsDeclaration {
            argument: Name::new("rounds").unwrap(),
        };
        assert_eq!(
            normalized_max_visits_record(&budget).to_canonical_bytes(),
            br#"{"from":"invocation.rounds"}"#
        );
        let stdin = TypedStdin {
            source: ValueSource::parse("invocation.payload").unwrap(),
        };
        assert_eq!(
            normalized_typed_stdin_record(&stdin).to_canonical_bytes(),
            br#"{"from":"invocation.payload"}"#
        );
        let different = TypedStdin {
            source: ValueSource::parse("visit.plan").unwrap(),
        };
        assert_ne!(
            normalized_typed_stdin_record(&stdin),
            normalized_typed_stdin_record(&different)
        );
    }
}
