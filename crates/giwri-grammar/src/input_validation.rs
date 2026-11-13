//! Static validation of the delivery destinations declared by typed inputs.
//!
//! Parsing one [`TypedInput`] establishes that it has one valid source and one
//! valid destination. This module checks how those destinations compose for a
//! Waking, without resolving values or touching a filesystem. Runtime-owned
//! destinations are read from the selected [`RuntimeDefinition`]; other names
//! GIWRI generates for the Waking (such as scope-path variables) are supplied
//! explicitly by the caller.

use crate::path_overlap::{Containment, containment};
use crate::{
    ConsumerInput, EnvironmentVariableName, InputDelivery, RuntimeDefinition, SecretDelivery,
    TypedInput,
};
use std::fmt;

/// A static contradiction among one Summon's typed input destinations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypedInputDeliveryError {
    /// Two inputs name the same process-environment variable.
    DuplicateEnvironmentTarget {
        input_index: usize,
        earlier_input_index: usize,
        target: String,
    },
    /// An input would replace a Runtime-authored non-secret environment value.
    RuntimeEnvironmentCollision { input_index: usize, target: String },
    /// An input would replace a Runtime secret value or a secret-file path
    /// variable delivered by GIWRI.
    RuntimeSecretDeliveryCollision { input_index: usize, target: String },
    /// An input would replace an environment variable GIWRI generates for the
    /// Waking, such as a variable that tells the payload where a scope lives.
    EngineOwnedEnvironmentCollision { input_index: usize, target: String },
    /// Two materialized input targets name the same execution-view node.
    DuplicateMaterializedTarget {
        input_index: usize,
        earlier_input_index: usize,
        target: String,
        earlier_target: String,
    },
}

impl TypedInputDeliveryError {
    /// The index of the input whose destination completes the contradiction.
    #[must_use]
    pub const fn input_index(&self) -> usize {
        match self {
            Self::DuplicateEnvironmentTarget { input_index, .. }
            | Self::RuntimeEnvironmentCollision { input_index, .. }
            | Self::RuntimeSecretDeliveryCollision { input_index, .. }
            | Self::EngineOwnedEnvironmentCollision { input_index, .. }
            | Self::DuplicateMaterializedTarget { input_index, .. } => *input_index,
        }
    }
}

impl fmt::Display for TypedInputDeliveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateEnvironmentTarget {
                input_index,
                earlier_input_index,
                target,
            } => write!(
                f,
                "input[{input_index}] environment target '{target}' duplicates input[{earlier_input_index}]"
            ),
            Self::RuntimeEnvironmentCollision {
                input_index,
                target,
            } => write!(
                f,
                "input[{input_index}] environment target '{target}' collides with Runtime-authored env"
            ),
            Self::RuntimeSecretDeliveryCollision {
                input_index,
                target,
            } => write!(
                f,
                "input[{input_index}] environment target '{target}' collides with a Runtime secret delivery"
            ),
            Self::EngineOwnedEnvironmentCollision {
                input_index,
                target,
            } => write!(
                f,
                "input[{input_index}] environment target '{target}' collides with an engine-owned environment name"
            ),
            Self::DuplicateMaterializedTarget {
                input_index,
                earlier_input_index,
                target,
                earlier_target,
            } => write!(
                f,
                "input[{input_index}] materialized target '{target}' duplicates input[{earlier_input_index}] target '{earlier_target}'"
            ),
        }
    }
}

impl std::error::Error for TypedInputDeliveryError {}

/// Checks typed input destinations against one another and the selected
/// Runtime's payload environment.
///
/// `engine_owned_environment` carries the other environment names GIWRI will
/// generate for this Waking, for example `GIWRI_SCOPE_*` path variables. The
/// Runtime's secret environment deliveries and the companion variables for
/// file-delivered secrets are checked here directly from `runtime`.
///
/// Materialized targets may not name the same canonical view node. Equality is
/// determined through the shared path-overlap algebra, so `/in` and `/in/` are
/// equal. Ancestor/descendant overlap remains a runtime value-coherence
/// question, as it is for existing immutable input bindings.
///
/// # Errors
///
/// Returns the first contradiction in input order, located by its input
/// index. This function is deterministic and performs no value resolution or
/// filesystem access.
// clone-accepted: the historical typed-input entrypoint retains its source type while delegating all shared delivery checks to the private validator.
pub fn validate_typed_input_deliveries(
    inputs: &[TypedInput],
    runtime: &RuntimeDefinition,
    engine_owned_environment: &[EnvironmentVariableName],
) -> Result<(), TypedInputDeliveryError> {
    let deliveries: Vec<_> = inputs.iter().map(|input| &input.delivery).collect();
    validate_deliveries(&deliveries, runtime, engine_owned_environment)
}

/// Apply the same destination checks to consumer-declared inputs.
///
/// # Errors
///
/// Returns the first conflicting input destination.
// clone-accepted: consumer inputs have a distinct guard/source type; only their common delivery projections are shared with the historical validation path.
pub fn validate_consumer_input_deliveries(
    inputs: &[ConsumerInput],
    runtime: &RuntimeDefinition,
    engine_owned_environment: &[EnvironmentVariableName],
) -> Result<(), TypedInputDeliveryError> {
    let deliveries: Vec<_> = inputs.iter().map(|input| &input.delivery).collect();
    validate_deliveries(&deliveries, runtime, engine_owned_environment)
}

fn validate_deliveries(
    inputs: &[&InputDelivery],
    runtime: &RuntimeDefinition,
    engine_owned_environment: &[EnvironmentVariableName],
) -> Result<(), TypedInputDeliveryError> {
    let reserved_secret_names = runtime_secret_environment_names(runtime);
    for (input_index, input) in inputs.iter().enumerate() {
        match input {
            InputDelivery::Materialized { target, .. } => {
                for (earlier_input_index, earlier) in inputs[..input_index].iter().enumerate() {
                    let InputDelivery::Materialized {
                        target: earlier_target,
                        ..
                    } = earlier
                    else {
                        continue;
                    };
                    if containment(earlier_target, target) == Some(Containment::Equal) {
                        return Err(TypedInputDeliveryError::DuplicateMaterializedTarget {
                            input_index,
                            earlier_input_index,
                            target: target.to_authored(),
                            earlier_target: earlier_target.to_authored(),
                        });
                    }
                }
            }
            InputDelivery::Environment(target) => {
                if let Some((earlier_input_index, _)) = inputs[..input_index]
                    .iter()
                    .enumerate()
                    .find(|(_, earlier)| {
                        matches!(
                            earlier,
                            InputDelivery::Environment(earlier_target)
                                if earlier_target == target
                        )
                    })
                {
                    return Err(TypedInputDeliveryError::DuplicateEnvironmentTarget {
                        input_index,
                        earlier_input_index,
                        target: target.as_str().to_owned(),
                    });
                }
                if runtime.env.contains_key(target.as_str()) {
                    return Err(TypedInputDeliveryError::RuntimeEnvironmentCollision {
                        input_index,
                        target: target.as_str().to_owned(),
                    });
                }
                if reserved_secret_names
                    .iter()
                    .any(|name| name == target.as_str())
                {
                    return Err(TypedInputDeliveryError::RuntimeSecretDeliveryCollision {
                        input_index,
                        target: target.as_str().to_owned(),
                    });
                }
                if engine_owned_environment.iter().any(|name| name == target) {
                    return Err(TypedInputDeliveryError::EngineOwnedEnvironmentCollision {
                        input_index,
                        target: target.as_str().to_owned(),
                    });
                }
            }
        }
    }
    Ok(())
}

/// The process variables claimed by secret delivery, including the companion
/// path variable GIWRI names for each file-delivered secret.
fn runtime_secret_environment_names(runtime: &RuntimeDefinition) -> Vec<String> {
    runtime
        .secrets
        .iter()
        .flat_map(|requirement| match &requirement.delivery {
            SecretDelivery::Environment(name) => vec![name.as_str().to_owned()],
            SecretDelivery::File(_) => {
                vec![crate::secret_path_variable(requirement.reference.as_str())]
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InputValueSource, Name, SecretFileName, SecretRequirement, ValueSource, ViewPath};
    use std::collections::BTreeMap;

    fn input(delivery: InputDelivery) -> TypedInput {
        TypedInput {
            source: InputValueSource::Semantic(ValueSource::parse("visit.plan").unwrap()),
            delivery,
        }
    }

    fn environment(name: &str) -> InputDelivery {
        InputDelivery::Environment(EnvironmentVariableName::new(name).unwrap())
    }

    fn materialized(path: &str) -> InputDelivery {
        InputDelivery::Materialized {
            target: ViewPath::new(path).unwrap(),
            access: crate::AccessMode::Read,
        }
    }

    fn runtime_with_secret(delivery: SecretDelivery) -> RuntimeDefinition {
        RuntimeDefinition {
            secrets: vec![SecretRequirement {
                reference: Name::new("token").unwrap(),
                delivery,
            }],
            ..RuntimeDefinition::default()
        }
    }

    #[test]
    fn environment_input_names_are_unique_and_do_not_shadow_runtime_values() {
        let inputs = [input(environment("TOKEN")), input(environment("TOKEN"))];
        assert_eq!(
            validate_typed_input_deliveries(&inputs, &RuntimeDefinition::default(), &[]),
            Err(TypedInputDeliveryError::DuplicateEnvironmentTarget {
                input_index: 1,
                earlier_input_index: 0,
                target: "TOKEN".to_owned(),
            })
        );

        let runtime = RuntimeDefinition {
            env: BTreeMap::from([("TOKEN".to_owned(), "runtime".to_owned())]),
            ..RuntimeDefinition::default()
        };
        assert_eq!(
            validate_typed_input_deliveries(&[input(environment("TOKEN"))], &runtime, &[]),
            Err(TypedInputDeliveryError::RuntimeEnvironmentCollision {
                input_index: 0,
                target: "TOKEN".to_owned(),
            })
        );
    }

    #[test]
    fn environment_inputs_do_not_shadow_secret_or_engine_owned_names() {
        let secret_runtime = runtime_with_secret(SecretDelivery::Environment(
            EnvironmentVariableName::new("TOKEN").unwrap(),
        ));
        let secret_collision =
            validate_typed_input_deliveries(&[input(environment("TOKEN"))], &secret_runtime, &[])
                .unwrap_err();
        assert!(matches!(
            &secret_collision,
            TypedInputDeliveryError::RuntimeSecretDeliveryCollision { input_index: 0, .. }
        ));
        assert_eq!(secret_collision.input_index(), 0);
        assert_eq!(
            secret_collision.to_string(),
            "input[0] environment target 'TOKEN' collides with a Runtime secret delivery"
        );

        let file_runtime =
            runtime_with_secret(SecretDelivery::File(SecretFileName::new("token").unwrap()));
        assert!(matches!(
            validate_typed_input_deliveries(
                &[input(environment("GIWRI_SECRET_FILE_TOKEN"))],
                &file_runtime,
                &[]
            ),
            Err(TypedInputDeliveryError::RuntimeSecretDeliveryCollision { input_index: 0, .. })
        ));

        let engine_collision = validate_typed_input_deliveries(
            &[input(environment("GIWRI_SCOPE_WORK"))],
            &RuntimeDefinition::default(),
            &[EnvironmentVariableName::new("GIWRI_SCOPE_WORK").unwrap()],
        )
        .unwrap_err();
        assert!(matches!(
            &engine_collision,
            TypedInputDeliveryError::EngineOwnedEnvironmentCollision { input_index: 0, .. }
        ));
        assert_eq!(engine_collision.input_index(), 0);
        assert_eq!(
            engine_collision.to_string(),
            "input[0] environment target 'GIWRI_SCOPE_WORK' collides with an engine-owned environment name"
        );
    }

    #[test]
    fn materialized_targets_reject_equal_nodes_and_defer_nested_value_coherence() {
        let equal = [input(materialized("/in/")), input(materialized("/in"))];
        assert!(matches!(
            validate_typed_input_deliveries(&equal, &RuntimeDefinition::default(), &[]),
            Err(TypedInputDeliveryError::DuplicateMaterializedTarget {
                input_index: 1,
                earlier_input_index: 0,
                ..
            })
        ));
        let mixed = [
            input(environment("SOURCE")),
            input(materialized("/in")),
            input(materialized("/in/")),
        ];
        let duplicate = validate_typed_input_deliveries(&mixed, &RuntimeDefinition::default(), &[])
            .unwrap_err();
        assert_eq!(duplicate.input_index(), 2);
        assert_eq!(
            duplicate.to_string(),
            "input[2] materialized target '/in/' duplicates input[1] target '/in'"
        );

        let nested = [input(materialized("/in")), input(materialized("/in/file"))];
        assert_eq!(
            validate_typed_input_deliveries(&nested, &RuntimeDefinition::default(), &[]),
            Ok(()),
            "overlapping immutable values are resolved by runtime value coherence"
        );

        let neighbors = [input(materialized("/in")), input(materialized("/inside"))];
        assert_eq!(
            validate_typed_input_deliveries(&neighbors, &RuntimeDefinition::default(), &[]),
            Ok(())
        );
    }

    #[test]
    fn delivery_errors_keep_the_later_input_index_and_a_stable_explanation() {
        let error = validate_typed_input_deliveries(
            &[input(environment("TOKEN")), input(environment("TOKEN"))],
            &RuntimeDefinition::default(),
            &[],
        )
        .unwrap_err();
        assert_eq!(error.input_index(), 1);
        assert!(error.to_string().contains("duplicates input[0]"));
    }
}
