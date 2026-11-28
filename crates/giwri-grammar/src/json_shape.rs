//! A small pinned contract for semantic JSON values.
//!
//! The same shape checks invocation arguments and resolved Summon outputs.
//! Control predicates may inspect only fields proven to exist by this shape,
//! never arbitrary bytes or a loosely interpreted `JSONPath`.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::name::Name;
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::json_shape;
use giwri_domain::CanonicalJson;
use std::collections::{BTreeMap, BTreeSet};

/// Maximum authored nesting of required object fields in the first slice.
pub const MAX_JSON_SHAPE_DEPTH: usize = 8;
const MAX_EXACT_INTEGER: i64 = 9_007_199_254_740_991;

/// A pinned, statically checkable constraint on one semantic JSON value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonShape {
    /// Any canonical JSON document; predicates cannot project an undeclared
    /// field from it.
    Any,
    Boolean,
    Integer {
        min: i64,
        max: i64,
    },
    String {
        max_bytes: usize,
    },
    Enum {
        values: BTreeSet<String>,
    },
    /// Every named field is required, and additional fields are refused.
    Object {
        fields: BTreeMap<Name, JsonShape>,
    },
}

/// Why a canonical JSON value failed an authored shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonShapeViolationKind {
    WrongType,
    OutOfRange,
    TooLong,
    OutsideEnum,
    MissingField(Name),
    UnexpectedField(String),
}

/// A failed constraint with its path through required object fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonShapeViolation {
    pub path: Vec<Name>,
    pub kind: JsonShapeViolationKind,
}

impl JsonShape {
    /// Read a proposed `shape` table with located, closed-key validation.
    ///
    /// # Errors
    ///
    /// Refuses unknown shape types/keys, missing bounds, inexact integer
    /// bounds, empty/duplicate enums, and excessive nesting.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse_at(&ValueReader::new(location, value), 0)
    }

    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        Self::parse_at(value, 0)
    }

    fn parse_at(value: &ValueReader<'_>, depth: usize) -> Result<Self> {
        if depth > MAX_JSON_SHAPE_DEPTH {
            return Err(value.error(DefinitionErrorKind::InvalidJsonShape(
                "object shape nesting exceeds the first-slice limit".to_owned(),
            )));
        }
        let mut reader = value.table()?;
        let kind = reader.required(json_shape::TYPE)?.string()?;
        let shape = match kind {
            "any" => Self::Any,
            "boolean" => Self::Boolean,
            "integer" => {
                let min_entry = reader.required(json_shape::MIN)?;
                let max_entry = reader.required(json_shape::MAX)?;
                let min = min_entry.integer()?;
                let max = max_entry.integer()?;
                if min < -MAX_EXACT_INTEGER || max > MAX_EXACT_INTEGER || min > max {
                    return Err(value.error(DefinitionErrorKind::InvalidJsonShape(
                        "integer bounds must be ordered and within the JCS exact-integer range"
                            .to_owned(),
                    )));
                }
                Self::Integer { min, max }
            }
            "string" => {
                let entry = reader.required(json_shape::MAX_BYTES)?;
                let raw = entry.integer()?;
                let Ok(max_bytes) = usize::try_from(raw) else {
                    return Err(entry.error(DefinitionErrorKind::InvalidJsonShape(
                        "max_bytes must be a positive integer".to_owned(),
                    )));
                };
                if max_bytes == 0 {
                    return Err(entry.error(DefinitionErrorKind::InvalidJsonShape(
                        "max_bytes must be a positive integer".to_owned(),
                    )));
                }
                if raw > MAX_EXACT_INTEGER {
                    return Err(entry.error(DefinitionErrorKind::InvalidJsonShape(
                        "max_bytes exceeds the JCS exact-integer range".to_owned(),
                    )));
                }
                Self::String { max_bytes }
            }
            "enum" => {
                let entry = reader.required(json_shape::VALUES)?;
                let mut values = BTreeSet::new();
                for candidate in entry.non_empty_array()? {
                    let text = candidate.string()?.to_owned();
                    if !values.insert(text) {
                        return Err(candidate.error(DefinitionErrorKind::InvalidJsonShape(
                            "enum values must be distinct".to_owned(),
                        )));
                    }
                }
                Self::Enum { values }
            }
            "object" => {
                let entry = reader.required(json_shape::FIELDS)?;
                let mut fields = BTreeMap::new();
                for (key, field) in entry.table()?.entries() {
                    let name = Name::new(key)
                        .map_err(|error| field.error(DefinitionErrorKind::InvalidName(error)))?;
                    fields.insert(name, Self::parse_at(&field, depth + 1)?);
                }
                Self::Object { fields }
            }
            other => {
                return Err(value.error(DefinitionErrorKind::InvalidJsonShape(format!(
                    "unknown shape type '{other}'"
                ))));
            }
        };
        reader.finish()?;
        Ok(shape)
    }

    /// Check a semantic value before it becomes an authoritative slot or
    /// invocation argument.
    ///
    /// # Errors
    ///
    /// Returns the first deterministic mismatch, with a required-field path.
    pub fn validate(&self, value: &CanonicalJson) -> std::result::Result<(), JsonShapeViolation> {
        let mut path = Vec::new();
        self.validate_at(value, &mut path)
    }

    fn validate_at(
        &self,
        value: &CanonicalJson,
        path: &mut Vec<Name>,
    ) -> std::result::Result<(), JsonShapeViolation> {
        let mismatch = |kind, path: &[Name]| JsonShapeViolation {
            path: path.to_vec(),
            kind,
        };
        match self {
            Self::Any => Ok(()),
            Self::Boolean if value.as_bool().is_some() => Ok(()),
            Self::Integer { min, max } => match value.integral() {
                Some(number) if (*min..=*max).contains(&number) => Ok(()),
                Some(_) => Err(mismatch(JsonShapeViolationKind::OutOfRange, path)),
                None => Err(mismatch(JsonShapeViolationKind::WrongType, path)),
            },
            Self::String { max_bytes } => match value.text() {
                Some(text) if text.len() <= *max_bytes => Ok(()),
                Some(_) => Err(mismatch(JsonShapeViolationKind::TooLong, path)),
                None => Err(mismatch(JsonShapeViolationKind::WrongType, path)),
            },
            Self::Enum { values } => match value.text() {
                Some(text) if values.contains(text) => Ok(()),
                Some(_) => Err(mismatch(JsonShapeViolationKind::OutsideEnum, path)),
                None => Err(mismatch(JsonShapeViolationKind::WrongType, path)),
            },
            Self::Object { fields } => {
                let Some(members) = value.members() else {
                    return Err(mismatch(JsonShapeViolationKind::WrongType, path));
                };
                for (name, shape) in fields {
                    let Some((_, field_value)) =
                        members.iter().find(|(key, _)| key == name.as_str())
                    else {
                        return Err(mismatch(
                            JsonShapeViolationKind::MissingField(name.clone()),
                            path,
                        ));
                    };
                    path.push(name.clone());
                    let outcome = shape.validate_at(field_value, path);
                    path.pop();
                    outcome?;
                }
                for (key, _) in members {
                    if !fields.keys().any(|name| name.as_str() == key) {
                        return Err(mismatch(
                            JsonShapeViolationKind::UnexpectedField(key.clone()),
                            path,
                        ));
                    }
                }
                Ok(())
            }
            Self::Boolean => Err(mismatch(JsonShapeViolationKind::WrongType, path)),
        }
    }

    /// The constraint on a statically declared required field path.
    #[must_use]
    pub fn field(&self, path: &[Name]) -> Option<&Self> {
        let Some((head, tail)) = path.split_first() else {
            return Some(self);
        };
        match self {
            Self::Object { fields } => fields.get(head)?.field(tail),
            _ => None,
        }
    }

    /// Whether every value accepted by `self` is accepted by `target`.
    ///
    /// This is deliberately conservative: it must never claim a refinement
    /// when runtime values could violate the target's required contract.
    #[must_use]
    pub fn refines(&self, target: &Self) -> bool {
        match (self, target) {
            (_, Self::Any) | (Self::Boolean, Self::Boolean) => true,
            (
                Self::Integer { min, max },
                Self::Integer {
                    min: to_min,
                    max: to_max,
                },
            ) => min >= to_min && max <= to_max,
            (Self::String { max_bytes }, Self::String { max_bytes: to_max }) => max_bytes <= to_max,
            (Self::Enum { values }, Self::Enum { values: to_values }) => {
                values.is_subset(to_values)
            }
            (Self::Enum { values }, Self::String { max_bytes }) => {
                values.iter().all(|value| value.len() <= *max_bytes)
            }
            (Self::Object { fields }, Self::Object { fields: to_fields }) => {
                fields.len() == to_fields.len()
                    && fields.iter().all(|(name, shape)| {
                        to_fields
                            .get(name)
                            .is_some_and(|target_shape| shape.refines(target_shape))
                    })
            }
            _ => false,
        }
    }

    /// The canonical constraint value included in definition and reuse
    /// identity. Object fields and enum members are sets, not authored order.
    ///
    /// # Panics
    ///
    /// Panics if a caller constructs an integer or byte bound outside the
    /// exact-JCS range instead of using the checked authored parser.
    #[must_use]
    pub fn to_canonical_json(&self) -> CanonicalJson {
        use giwri_domain::CanonicalJson as J;
        let member = |key: &str, value| (key.to_owned(), value);
        let fields = match self {
            Self::Any => vec![member("type", J::string("any"))],
            Self::Boolean => vec![member("type", J::string("boolean"))],
            Self::Integer { min, max } => vec![
                member("type", J::string("integer")),
                member(
                    "min",
                    J::exact_integer(*min).expect("validated shape bound"),
                ),
                member(
                    "max",
                    J::exact_integer(*max).expect("validated shape bound"),
                ),
            ],
            Self::String { max_bytes } => vec![
                member("type", J::string("string")),
                member(
                    "max_bytes",
                    J::exact_integer(i64::try_from(*max_bytes).expect("validated shape bound"))
                        .expect("validated shape bound"),
                ),
            ],
            Self::Enum { values } => vec![
                member("type", J::string("enum")),
                member("values", J::array(values.iter().map(J::string))),
            ],
            Self::Object { fields } => vec![
                member("type", J::string("object")),
                member(
                    "fields",
                    J::object_of_distinct_members(
                        fields
                            .iter()
                            .map(|(name, shape)| member(name.as_str(), shape.to_canonical_json()))
                            .collect(),
                    ),
                ),
            ],
        };
        J::object_of_distinct_members(fields)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::parse_document;

    fn shape(text: &str) -> Result<JsonShape> {
        let table = parse_document("fixture", text)?;
        JsonShape::from_authored(table.get("shape").unwrap(), "shape")
    }

    #[test]
    fn required_fields_are_checked_before_a_value_can_resolve() {
        let shape = shape("shape = { type = 'object', fields = { verdict = { type = 'enum', values = ['revise', 'done'] }, score = { type = 'integer', min = 0, max = 100 } } }").unwrap();
        assert!(
            shape
                .validate(&CanonicalJson::parse(br#"{"verdict":"done","score":80}"#).unwrap())
                .is_ok()
        );
        let missing = shape
            .validate(&CanonicalJson::parse(br#"{"verdict":"done"}"#).unwrap())
            .unwrap_err();
        assert_eq!(
            missing.kind,
            JsonShapeViolationKind::MissingField(Name::new("score").unwrap())
        );
        let wrong = shape
            .validate(&CanonicalJson::parse(br#"{"verdict":"done","score":"80"}"#).unwrap())
            .unwrap_err();
        assert_eq!(wrong.path, vec![Name::new("score").unwrap()]);
        assert_eq!(wrong.kind, JsonShapeViolationKind::WrongType);
        let extra = shape
            .validate(
                &CanonicalJson::parse(br#"{"verdict":"done","score":80,"other":true}"#).unwrap(),
            )
            .unwrap_err();
        assert_eq!(
            extra.kind,
            JsonShapeViolationKind::UnexpectedField("other".to_owned())
        );
    }

    #[test]
    fn shape_fields_and_refinement_are_static() {
        let narrow = shape("shape = { type = 'object', fields = { score = { type = 'integer', min = 0, max = 10 } } }").unwrap();
        let wide = shape("shape = { type = 'object', fields = { score = { type = 'integer', min = -1, max = 20 } } }").unwrap();
        assert!(narrow.refines(&wide));
        assert!(!wide.refines(&narrow));
        assert_eq!(
            narrow.field(&[Name::new("score").unwrap()]),
            Some(&JsonShape::Integer { min: 0, max: 10 })
        );
        assert!(narrow.field(&[Name::new("missing").unwrap()]).is_none());
    }

    #[test]
    fn invalid_constraints_are_located() {
        assert_eq!(
            shape("shape = { type = 'integer', min = 5, max = 4 }")
                .unwrap_err()
                .location(),
            "shape"
        );
        assert_eq!(
            shape("shape = { type = 'enum', values = ['same', 'same'] }")
                .unwrap_err()
                .location(),
            "shape.values[1]"
        );
        assert_eq!(
            shape("shape = { type = 'string', max_bytes = 0 }")
                .unwrap_err()
                .location(),
            "shape.max_bytes"
        );
        assert_eq!(
            shape("shape = { type = 'boolean', extra = true }")
                .unwrap_err()
                .location(),
            "shape.extra"
        );
    }

    #[test]
    fn primitive_shapes_validate_and_encode_their_boundary_cases() {
        let boolean = shape("shape = { type = 'boolean' }").unwrap();
        assert!(boolean.validate(&CanonicalJson::boolean(true)).is_ok());
        assert_eq!(
            boolean
                .validate(&CanonicalJson::integer(1))
                .unwrap_err()
                .kind,
            JsonShapeViolationKind::WrongType
        );

        let integer = shape("shape = { type = 'integer', min = 1, max = 2 }").unwrap();
        assert!(integer.validate(&CanonicalJson::integer(1)).is_ok());
        assert_eq!(
            integer
                .validate(&CanonicalJson::integer(3))
                .unwrap_err()
                .kind,
            JsonShapeViolationKind::OutOfRange
        );
        let string = shape("shape = { type = 'string', max_bytes = 2 }").unwrap();
        assert!(string.validate(&CanonicalJson::string("é")).is_ok());
        assert_eq!(
            string
                .validate(&CanonicalJson::string("abc"))
                .unwrap_err()
                .kind,
            JsonShapeViolationKind::TooLong
        );
        let enumeration = shape("shape = { type = 'enum', values = ['yes'] }").unwrap();
        assert_eq!(
            enumeration
                .validate(&CanonicalJson::string("no"))
                .unwrap_err()
                .kind,
            JsonShapeViolationKind::OutsideEnum
        );
        assert_eq!(
            enumeration
                .validate(&CanonicalJson::integer(1))
                .unwrap_err()
                .kind,
            JsonShapeViolationKind::WrongType
        );
        for shape in [boolean, integer, string, enumeration, JsonShape::Any] {
            assert!(CanonicalJson::parse(&shape.to_canonical_json().to_canonical_bytes()).is_ok());
        }
    }

    #[test]
    fn parser_rejects_unknown_depth_and_unrepresentable_bounds() {
        assert!(shape("shape = { type = 'mystery' }").is_err());
        assert!(shape("shape = { type = 'string', max_bytes = -1 }").is_err());
        assert!(shape("shape = { type = 'string', max_bytes = 9007199254740992 }").is_err());
        assert!(shape("shape = { type = 'integer', min = -9007199254740992, max = 0 }").is_err());

        let mut nested = "type = 'boolean'".to_owned();
        for _ in 0..=MAX_JSON_SHAPE_DEPTH {
            nested = format!("type = 'object', fields = {{ value = {{ {nested} }} }}");
        }
        assert!(shape(&format!("shape = {{ {nested} }}")).is_err());
    }

    #[test]
    fn refinements_cover_scalar_and_object_subtyping_without_coercion() {
        let narrow_string = JsonShape::String { max_bytes: 2 };
        let wide_string = JsonShape::String { max_bytes: 4 };
        assert!(narrow_string.refines(&wide_string));
        assert!(!wide_string.refines(&narrow_string));

        let small_enum = JsonShape::Enum {
            values: ["a".to_owned()].into(),
        };
        let wide_enum = JsonShape::Enum {
            values: ["a".to_owned(), "b".to_owned()].into(),
        };
        assert!(small_enum.refines(&wide_enum));
        assert!(!wide_enum.refines(&small_enum));
        assert!(small_enum.refines(&JsonShape::String { max_bytes: 1 }));
        assert!(!wide_enum.refines(&JsonShape::String { max_bytes: 0 }));

        let name = Name::new("value").unwrap();
        let narrow_object = JsonShape::Object {
            fields: [(name.clone(), JsonShape::Boolean)].into(),
        };
        let same_object = JsonShape::Object {
            fields: [(name, JsonShape::Boolean)].into(),
        };
        assert!(narrow_object.refines(&same_object));
        assert!(!narrow_object.refines(&JsonShape::Object {
            fields: BTreeMap::new(),
        }));
        assert!(!JsonShape::Integer { min: 0, max: 1 }.refines(&JsonShape::Boolean));
    }

    #[test]
    fn object_and_primitive_validation_report_wrong_types_and_field_paths() {
        let text = JsonShape::String { max_bytes: 4 };
        assert_eq!(
            text.validate(&CanonicalJson::boolean(false))
                .unwrap_err()
                .kind,
            JsonShapeViolationKind::WrongType
        );
        let object = JsonShape::Object {
            fields: [(Name::new("value").unwrap(), text)].into(),
        };
        assert_eq!(
            object
                .validate(&CanonicalJson::boolean(false))
                .unwrap_err()
                .kind,
            JsonShapeViolationKind::WrongType
        );
        assert!(object.field(&[]).is_some());
        assert!(
            JsonShape::Boolean
                .field(&[Name::new("value").unwrap()])
                .is_none()
        );
    }
}
