//! Static compatibility between semantic values crossing a typed boundary.
//!
//! A source can feed a target only when its slot kind is accepted by the
//! target and, for JSON, every value allowed by the source shape also satisfies
//! the target shape. This relation is deliberately pure: it neither resolves
//! values nor inspects files or runtime state.

use crate::{JsonShape, SlotKind};
use std::fmt;

/// The value kind and optional constraint declared at one side of a boundary.
///
/// For JSON contracts, an absent `shape` means [`JsonShape::Any`]. Non-JSON
/// contracts must leave `shape` absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueContract {
    pub kind: SlotKind,
    pub shape: Option<JsonShape>,
}

impl ValueContract {
    /// Construct an unconstrained contract for `kind`.
    #[must_use]
    pub const fn opaque(kind: SlotKind) -> Self {
        Self { kind, shape: None }
    }

    /// Construct a JSON contract with an explicit shape.
    #[must_use]
    pub const fn json(shape: Option<JsonShape>) -> Self {
        Self {
            kind: SlotKind::Json,
            shape,
        }
    }
}

/// Which side of a value boundary contains a malformed non-JSON shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContractSide {
    Source,
    Target,
}

/// Why a source value contract cannot feed a target value contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueContractCompatibilityError {
    /// A shape was attached to a file, tree, or collection contract.
    ShapeOnNonJson { side: ContractSide, kind: SlotKind },
    /// The source and target use different value kinds.
    KindMismatch { source: SlotKind, target: SlotKind },
    /// The source JSON shape does not prove the target JSON constraint.
    JsonShapeDoesNotRefine {
        source: JsonShape,
        target: JsonShape,
    },
}

impl fmt::Display for ValueContractCompatibilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ShapeOnNonJson { side, kind } => {
                let side = match side {
                    ContractSide::Source => "source",
                    ContractSide::Target => "target",
                };
                write!(f, "{side} {kind} contract cannot carry a JSON shape")
            }
            Self::KindMismatch { source, target } => {
                write!(
                    f,
                    "source kind {source} does not match target kind {target}"
                )
            }
            Self::JsonShapeDoesNotRefine { .. } => {
                f.write_str("source JSON shape does not refine the target JSON shape")
            }
        }
    }
}

impl std::error::Error for ValueContractCompatibilityError {}

/// Check whether every value accepted by `source` can satisfy `target`.
///
/// File, tree, and collection contracts require an exact kind match. JSON
/// contracts use [`JsonShape::refines`], treating a missing shape on either
/// side as opaque [`JsonShape::Any`]. Consequently an opaque source cannot
/// feed a constrained JSON target, while any JSON source can feed an opaque
/// target.
///
/// # Errors
///
/// Returns a typed reason if either non-JSON contract has a shape, the kinds
/// differ, or the source JSON shape does not refine the target shape. Invalid
/// side data is checked before kind compatibility, source before target.
pub fn validate_value_contract_compatibility(
    source: &ValueContract,
    target: &ValueContract,
) -> Result<(), ValueContractCompatibilityError> {
    for (side, contract) in [
        (ContractSide::Source, source),
        (ContractSide::Target, target),
    ] {
        if contract.kind != SlotKind::Json && contract.shape.is_some() {
            return Err(ValueContractCompatibilityError::ShapeOnNonJson {
                side,
                kind: contract.kind,
            });
        }
    }

    if source.kind != target.kind {
        return Err(ValueContractCompatibilityError::KindMismatch {
            source: source.kind,
            target: target.kind,
        });
    }

    if source.kind == SlotKind::Json {
        let source_shape = source.shape.clone().unwrap_or(JsonShape::Any);
        let target_shape = target.shape.clone().unwrap_or(JsonShape::Any);
        if !source_shape.refines(&target_shape) {
            return Err(ValueContractCompatibilityError::JsonShapeDoesNotRefine {
                source: source_shape,
                target: target_shape,
            });
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Name;
    use std::collections::BTreeMap;

    fn enum_shape(values: &[&str]) -> JsonShape {
        JsonShape::Enum {
            values: values.iter().map(|value| (*value).to_owned()).collect(),
        }
    }

    fn object_shape(fields: &[(&str, JsonShape)]) -> JsonShape {
        JsonShape::Object {
            fields: fields
                .iter()
                .map(|(name, shape)| (Name::new(*name).unwrap(), shape.clone()))
                .collect::<BTreeMap<_, _>>(),
        }
    }

    #[test]
    fn non_json_contracts_require_an_exact_kind_and_no_shape() {
        let file = ValueContract::opaque(SlotKind::File);
        assert_eq!(validate_value_contract_compatibility(&file, &file), Ok(()));

        let tree = ValueContract::opaque(SlotKind::Tree);
        assert_eq!(
            validate_value_contract_compatibility(&file, &tree),
            Err(ValueContractCompatibilityError::KindMismatch {
                source: SlotKind::File,
                target: SlotKind::Tree,
            })
        );

        let malformed = ValueContract {
            kind: SlotKind::Collection,
            shape: Some(JsonShape::Any),
        };
        assert_eq!(
            validate_value_contract_compatibility(&malformed, &malformed),
            Err(ValueContractCompatibilityError::ShapeOnNonJson {
                side: ContractSide::Source,
                kind: SlotKind::Collection,
            })
        );

        let valid_source = ValueContract::opaque(SlotKind::File);
        let malformed_target = ValueContract {
            kind: SlotKind::Tree,
            shape: Some(JsonShape::Any),
        };
        assert_eq!(
            validate_value_contract_compatibility(&valid_source, &malformed_target),
            Err(ValueContractCompatibilityError::ShapeOnNonJson {
                side: ContractSide::Target,
                kind: SlotKind::Tree,
            })
        );
        assert_eq!(
            ValueContractCompatibilityError::ShapeOnNonJson {
                side: ContractSide::Source,
                kind: SlotKind::Collection,
            }
            .to_string(),
            "source collection contract cannot carry a JSON shape"
        );
        assert_eq!(
            ValueContractCompatibilityError::ShapeOnNonJson {
                side: ContractSide::Target,
                kind: SlotKind::Tree,
            }
            .to_string(),
            "target tree contract cannot carry a JSON shape"
        );
        assert_eq!(
            ValueContractCompatibilityError::KindMismatch {
                source: SlotKind::File,
                target: SlotKind::Tree,
            }
            .to_string(),
            "source kind file does not match target kind tree"
        );
    }

    #[test]
    fn opaque_json_is_compatible_only_with_an_unconstrained_target() {
        let opaque = ValueContract::json(None);
        assert_eq!(
            validate_value_contract_compatibility(&opaque, &ValueContract::json(None)),
            Ok(())
        );

        let constrained = ValueContract::json(Some(JsonShape::Boolean));
        assert_eq!(
            validate_value_contract_compatibility(&opaque, &constrained),
            Err(ValueContractCompatibilityError::JsonShapeDoesNotRefine {
                source: JsonShape::Any,
                target: JsonShape::Boolean,
            })
        );
        assert_eq!(
            ValueContractCompatibilityError::JsonShapeDoesNotRefine {
                source: JsonShape::Any,
                target: JsonShape::Boolean,
            }
            .to_string(),
            "source JSON shape does not refine the target JSON shape"
        );
        assert_eq!(
            validate_value_contract_compatibility(&constrained, &opaque),
            Ok(())
        );
    }

    #[test]
    fn json_enum_contracts_use_subset_refinement() {
        let source = ValueContract::json(Some(enum_shape(&["done", "revise"])));
        let target = ValueContract::json(Some(enum_shape(&["done", "revise", "hold"])));
        assert_eq!(
            validate_value_contract_compatibility(&source, &target),
            Ok(())
        );

        let narrower_target = ValueContract::json(Some(enum_shape(&["done"])));
        assert!(matches!(
            validate_value_contract_compatibility(&source, &narrower_target),
            Err(ValueContractCompatibilityError::JsonShapeDoesNotRefine { .. })
        ));
    }

    #[test]
    fn json_integer_bounds_must_fit_inside_the_target_bounds() {
        let source = ValueContract::json(Some(JsonShape::Integer { min: 2, max: 8 }));
        let target = ValueContract::json(Some(JsonShape::Integer { min: 0, max: 10 }));
        assert_eq!(
            validate_value_contract_compatibility(&source, &target),
            Ok(())
        );

        let too_narrow_target = ValueContract::json(Some(JsonShape::Integer { min: 3, max: 8 }));
        assert!(matches!(
            validate_value_contract_compatibility(&source, &too_narrow_target),
            Err(ValueContractCompatibilityError::JsonShapeDoesNotRefine { .. })
        ));
    }

    #[test]
    fn json_objects_need_the_same_required_fields_and_refining_members() {
        let source = ValueContract::json(Some(object_shape(&[
            ("score", JsonShape::Integer { min: 5, max: 10 }),
            ("verdict", enum_shape(&["done"])),
        ])));
        let target = ValueContract::json(Some(object_shape(&[
            ("score", JsonShape::Integer { min: 0, max: 20 }),
            ("verdict", enum_shape(&["done", "revise"])),
        ])));
        assert_eq!(
            validate_value_contract_compatibility(&source, &target),
            Ok(())
        );

        let source_missing_required = ValueContract::json(Some(object_shape(&[(
            "score",
            JsonShape::Integer { min: 5, max: 10 },
        )])));
        let target_with_required_field = ValueContract::json(Some(object_shape(&[
            ("score", JsonShape::Integer { min: 0, max: 20 }),
            ("verdict", enum_shape(&["done", "revise"])),
        ])));
        assert!(matches!(
            validate_value_contract_compatibility(
                &source_missing_required,
                &target_with_required_field
            ),
            Err(ValueContractCompatibilityError::JsonShapeDoesNotRefine { .. })
        ));
    }
}
