//! Closed scalar comparison operators for unordered route predicates.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::json_shape::JsonShape;
use crate::reader::{Result, TableReader, ValueReader};
use crate::vocabulary::ritual_document::route_comparison;
use giwri_domain::CanonicalJson;
use std::collections::BTreeMap;

/// One statically checked operation over a required scalar JSON value.
#[derive(Debug, Clone, PartialEq)]
pub enum RouteComparison {
    Eq(CanonicalJson),
    In(Vec<CanonicalJson>),
    Lt(i64),
    Le(i64),
    Gt(i64),
    Ge(i64),
}

// CanonicalJson contains only finite numbers, so its PartialEq is reflexive
// even though its internal representation cannot derive Eq over f64.
impl Eq for RouteComparison {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScalarType {
    Null,
    Boolean,
    Number,
    String,
}

#[derive(Debug, Clone, Copy)]
enum ComparisonOperator {
    Eq,
    In,
    Lt,
    Le,
    Gt,
    Ge,
}

fn scalar_type(value: &CanonicalJson) -> Option<ScalarType> {
    if value.items().is_some() || value.members().is_some() {
        None
    } else if value.text().is_some() {
        Some(ScalarType::String)
    } else if value.as_bool().is_some() {
        Some(ScalarType::Boolean)
    } else if *value == CanonicalJson::null() {
        Some(ScalarType::Null)
    } else {
        Some(ScalarType::Number)
    }
}

impl RouteComparison {
    /// Whether the declared scalar shape can satisfy this comparison without
    /// coercion. Opaque JSON and objects cannot be predicate operands.
    #[must_use]
    pub fn is_compatible_with(&self, shape: &JsonShape) -> bool {
        match self {
            Self::Eq(value) => shape.validate(value).is_ok() && scalar_shape(shape),
            Self::In(values) => {
                scalar_shape(shape) && values.iter().all(|value| shape.validate(value).is_ok())
            }
            Self::Lt(_) | Self::Le(_) | Self::Gt(_) | Self::Ge(_) => {
                matches!(shape, JsonShape::Integer { .. })
            }
        }
    }

    /// Whether one scalar value satisfies this comparison.
    ///
    /// The caller establishes compatibility through
    /// [`Self::is_compatible_with`] first; a value of another scalar type
    /// satisfies nothing.
    #[must_use]
    pub fn accepts(&self, value: &CanonicalJson) -> bool {
        match self {
            Self::Eq(expected) => value == expected,
            Self::In(expected) => expected.contains(value),
            Self::Lt(threshold) => value.integral().is_some_and(|value| value < *threshold),
            Self::Le(threshold) => value.integral().is_some_and(|value| value <= *threshold),
            Self::Gt(threshold) => value.integral().is_some_and(|value| value > *threshold),
            Self::Ge(threshold) => value.integral().is_some_and(|value| value >= *threshold),
        }
    }

    /// Parse a standalone table with exactly one comparison operator.
    ///
    /// # Errors
    ///
    /// Refuses missing or multiple operators, nonscalar equality values,
    /// mixed or empty membership sets, and non-exact ordering thresholds.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        let value = ValueReader::new(location, value);
        let mut reader = value.table()?;
        let result = Self::parse_from(&mut reader, &value)?;
        reader.finish()?;
        Ok(result)
    }

    pub(crate) fn parse_from(
        reader: &mut TableReader<'_>,
        value: &ValueReader<'_>,
    ) -> Result<Self> {
        let candidates = [
            (route_comparison::EQ, ComparisonOperator::Eq),
            (route_comparison::IN, ComparisonOperator::In),
            (route_comparison::LT, ComparisonOperator::Lt),
            (route_comparison::LE, ComparisonOperator::Le),
            (route_comparison::GT, ComparisonOperator::Gt),
            (route_comparison::GE, ComparisonOperator::Ge),
        ]
        .into_iter()
        .filter_map(|(key, operator)| reader.optional(key).map(|entry| (operator, entry)))
        .collect::<Vec<_>>();
        let [(operator, entry)] = candidates.as_slice() else {
            return Err(value.error(DefinitionErrorKind::InvalidRouteComparison(
                "exactly one of eq, in, lt, le, gt, or ge is required".to_owned(),
            )));
        };
        match operator {
            ComparisonOperator::Eq => {
                let literal = entry.canonical_json()?;
                if scalar_type(&literal).is_none() {
                    return Err(entry.error(DefinitionErrorKind::InvalidRouteComparison(
                        "eq requires a JSON scalar".to_owned(),
                    )));
                }
                Ok(Self::Eq(literal))
            }
            ComparisonOperator::In => {
                let mut values = BTreeMap::new();
                let mut expected = None;
                for candidate in entry.non_empty_array()? {
                    let literal = candidate.canonical_json()?;
                    let kind = scalar_type(&literal).ok_or_else(|| {
                        candidate.error(DefinitionErrorKind::InvalidRouteComparison(
                            "in requires JSON scalars".to_owned(),
                        ))
                    })?;
                    if expected.is_some_and(|expected| expected != kind) {
                        return Err(candidate.error(DefinitionErrorKind::InvalidRouteComparison(
                            "in literals must all have the same JSON scalar type".to_owned(),
                        )));
                    }
                    expected = Some(kind);
                    values.insert(literal.to_canonical_bytes(), literal);
                }
                Ok(Self::In(values.into_values().collect()))
            }
            ComparisonOperator::Lt => parse_ordering(entry).map(Self::Lt),
            ComparisonOperator::Le => parse_ordering(entry).map(Self::Le),
            ComparisonOperator::Gt => parse_ordering(entry).map(Self::Gt),
            ComparisonOperator::Ge => parse_ordering(entry).map(Self::Ge),
        }
    }
}

fn parse_ordering(entry: &ValueReader<'_>) -> Result<i64> {
    let threshold = entry.integer()?;
    CanonicalJson::exact_integer(threshold).map_err(|error| {
        entry.error(DefinitionErrorKind::InvalidRouteComparison(
            error.to_string(),
        ))
    })?;
    Ok(threshold)
}

fn scalar_shape(shape: &JsonShape) -> bool {
    matches!(
        shape,
        JsonShape::Boolean
            | JsonShape::Integer { .. }
            | JsonShape::String { .. }
            | JsonShape::Enum { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> std::result::Result<RouteComparison, DefinitionError> {
        let table = toml::Value::Table(toml::from_str(text).unwrap());
        RouteComparison::from_authored(&table, "ritual.summon.decide.route[0].when")
    }

    #[test]
    fn membership_is_a_same_type_set_independent_of_authored_order() {
        assert_eq!(
            parse("in = ['done', 'revise', 'done']").unwrap(),
            parse("in = ['revise', 'done']").unwrap()
        );
        assert!(parse("in = ['done', 1]").is_err());
        assert!(parse("in = [[1]]").is_err());
        assert!(parse("in = []").is_err());
        assert_eq!(scalar_type(&CanonicalJson::null()), Some(ScalarType::Null));
    }

    #[test]
    fn a_comparison_accepts_exactly_the_values_it_describes() {
        let integer = |value| CanonicalJson::exact_integer(value).unwrap();
        for (text, accepted, refused) in [
            ("eq = 2", 2, 3),
            ("in = [1, 2]", 2, 3),
            ("lt = 3", 2, 3),
            ("le = 3", 3, 4),
            ("gt = 3", 4, 3),
            ("ge = 3", 3, 2),
        ] {
            let comparison = parse(text).unwrap();
            assert!(comparison.accepts(&integer(accepted)), "{text}");
            assert!(!comparison.accepts(&integer(refused)), "{text}");
            assert!(!comparison.accepts(&CanonicalJson::string("2")), "{text}");
        }
    }

    #[test]
    fn equality_is_scalar_and_ordering_is_exact_integer_only() {
        assert_eq!(
            parse("eq = true").unwrap(),
            RouteComparison::Eq(CanonicalJson::boolean(true))
        );
        assert_eq!(parse("ge = 80").unwrap(), RouteComparison::Ge(80));
        for text in [
            "eq = [1]",
            "lt = 1.5",
            "gt = 9007199254740992",
            "eq = 1\nlt = 2",
            "other = 3",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn comparisons_are_checked_against_declared_scalar_shapes() {
        let count = JsonShape::Integer { min: 1, max: 100 };
        let tier = JsonShape::Enum {
            values: ["mid".to_owned(), "high".to_owned()].into(),
        };
        assert!(parse("ge = 80").unwrap().is_compatible_with(&count));
        assert!(!parse("ge = 80").unwrap().is_compatible_with(&tier));
        assert!(parse("eq = 'mid'").unwrap().is_compatible_with(&tier));
        assert!(!parse("eq = 'low'").unwrap().is_compatible_with(&tier));
        assert!(!parse("eq = 101").unwrap().is_compatible_with(&count));
        assert!(!parse("eq = 1").unwrap().is_compatible_with(&JsonShape::Any));
    }

    #[test]
    fn every_scalar_literal_and_ordering_operator_has_a_closed_parse_path() {
        assert!(matches!(parse("eq = 7").unwrap(), RouteComparison::Eq(_)));
        assert!(matches!(
            parse("eq = 'done'").unwrap(),
            RouteComparison::Eq(_)
        ));
        assert!(matches!(parse("lt = 2").unwrap(), RouteComparison::Lt(2)));
        assert!(matches!(parse("le = 2").unwrap(), RouteComparison::Le(2)));
        assert!(matches!(parse("gt = 2").unwrap(), RouteComparison::Gt(2)));
        assert!(matches!(parse("ge = 2").unwrap(), RouteComparison::Ge(2)));
        assert!(
            parse("in = [true, false]")
                .unwrap()
                .is_compatible_with(&JsonShape::Boolean)
        );
    }
}
