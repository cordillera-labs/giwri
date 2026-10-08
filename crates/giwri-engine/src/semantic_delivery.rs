//! Pure encodings for semantic JSON values delivered across runtime boundaries.
//!
//! These helpers choose bytes or text for an already validated
//! [`CanonicalJson`]. They do not inspect process state, access the filesystem,
//! or launch a process.

use giwri_domain::CanonicalJson;
use std::fmt;

/// Why a semantic JSON value cannot be delivered as a process environment
/// value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticDeliveryEncodingError {
    /// JSON null has no process-environment scalar representation.
    Null,
    /// Only numbers that are exact integers can be delivered to an
    /// environment variable.
    NumberNotExactInteger,
    /// JSON arrays are not process-environment scalars.
    Array,
    /// JSON objects are not process-environment scalars.
    Object,
    /// Process environment values cannot contain an embedded NUL byte.
    EmbeddedNul,
}

impl fmt::Display for SemanticDeliveryEncodingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => {
                f.write_str("JSON null cannot be delivered as a process environment value")
            }
            Self::NumberNotExactInteger => f.write_str(
                "a process environment value must be an exact integer when it is a JSON number",
            ),
            Self::Array => {
                f.write_str("a JSON array cannot be delivered as a process environment value")
            }
            Self::Object => {
                f.write_str("a JSON object cannot be delivered as a process environment value")
            }
            Self::EmbeddedNul => {
                f.write_str("a process environment value cannot contain an embedded NUL")
            }
        }
    }
}

impl std::error::Error for SemanticDeliveryEncodingError {}

/// Encode one scalar as the UTF-8 text of a process environment value.
///
/// Strings are preserved byte-for-byte as UTF-8, exact integers use their
/// canonical base-10 spelling, and booleans use `true` or `false`. JSON numbers
/// whose canonical semantic value is not an exact integer are rejected. A NUL
/// in a string is rejected because process environments cannot represent one.
///
/// The canonical JSON model represents integer-valued JSON numbers as exact
/// IEEE-754 numbers too, so an integer-valued number such as `4.0` has the same
/// semantic integer value as `4` and is delivered as `4`.
///
/// # Errors
///
/// Returns [`SemanticDeliveryEncodingError`] for null, non-integer numbers,
/// arrays, objects, or strings containing an embedded NUL.
pub fn encode_process_environment_value(
    value: &CanonicalJson,
) -> Result<String, SemanticDeliveryEncodingError> {
    if let Some(text) = value.text() {
        if text.contains('\0') {
            return Err(SemanticDeliveryEncodingError::EmbeddedNul);
        }
        return Ok(text.to_owned());
    }

    if let Some(integer) = value.integral() {
        return Ok(integer.to_string());
    }

    if let Some(boolean) = value.as_bool() {
        return Ok(boolean.to_string());
    }

    if value.items().is_some() {
        return Err(SemanticDeliveryEncodingError::Array);
    }

    if value.members().is_some() {
        return Err(SemanticDeliveryEncodingError::Object);
    }

    // The only remaining value kind is a number that `integral()` could not
    // represent exactly, or null. Distinguish them using canonical bytes:
    // each has an unambiguous single-token encoding.
    match value.to_canonical_bytes().as_slice() {
        b"null" => Err(SemanticDeliveryEncodingError::Null),
        _ => Err(SemanticDeliveryEncodingError::NumberNotExactInteger),
    }
}

/// Return the canonical RFC 8785 bytes for a JSON file payload.
///
/// This is a pure encoding helper: it does not create or write a file.
#[must_use]
pub fn canonical_json_file_bytes(value: &CanonicalJson) -> Vec<u8> {
    value.to_canonical_bytes()
}

#[cfg(test)]
mod tests {
    use super::{
        SemanticDeliveryEncodingError, canonical_json_file_bytes, encode_process_environment_value,
    };
    use giwri_domain::CanonicalJson;

    #[test]
    fn encodes_string_integer_and_boolean_scalars() {
        assert_eq!(
            encode_process_environment_value(&CanonicalJson::string("déjà 🧪")).unwrap(),
            "déjà 🧪"
        );
        assert_eq!(
            encode_process_environment_value(
                &CanonicalJson::exact_integer(9_007_199_254_740_991).unwrap()
            )
            .unwrap(),
            "9007199254740991"
        );
        assert_eq!(
            encode_process_environment_value(&CanonicalJson::exact_integer(-7).unwrap()).unwrap(),
            "-7"
        );
        assert_eq!(
            encode_process_environment_value(&CanonicalJson::boolean(true)).unwrap(),
            "true"
        );
        assert_eq!(
            encode_process_environment_value(&CanonicalJson::boolean(false)).unwrap(),
            "false"
        );
    }

    #[test]
    fn rejects_non_scalar_and_non_integer_values() {
        assert_eq!(
            encode_process_environment_value(&CanonicalJson::null()),
            Err(SemanticDeliveryEncodingError::Null)
        );
        assert_eq!(
            encode_process_environment_value(&CanonicalJson::number(1.5).unwrap()),
            Err(SemanticDeliveryEncodingError::NumberNotExactInteger)
        );
        assert_eq!(
            encode_process_environment_value(
                &CanonicalJson::number(9_007_199_254_740_992.0).unwrap()
            ),
            Err(SemanticDeliveryEncodingError::NumberNotExactInteger)
        );
        assert_eq!(
            encode_process_environment_value(&CanonicalJson::array([])),
            Err(SemanticDeliveryEncodingError::Array)
        );
        assert_eq!(
            encode_process_environment_value(&CanonicalJson::object_of_distinct_members(vec![])),
            Err(SemanticDeliveryEncodingError::Object)
        );
    }

    #[test]
    fn rejects_embedded_nul_in_string_values() {
        assert_eq!(
            encode_process_environment_value(&CanonicalJson::string("left\0right")),
            Err(SemanticDeliveryEncodingError::EmbeddedNul)
        );
    }

    #[test]
    fn every_environment_encoding_error_has_operator_readable_context() {
        let cases = [
            (
                SemanticDeliveryEncodingError::Null,
                "JSON null cannot be delivered as a process environment value",
            ),
            (
                SemanticDeliveryEncodingError::NumberNotExactInteger,
                "a process environment value must be an exact integer when it is a JSON number",
            ),
            (
                SemanticDeliveryEncodingError::Array,
                "a JSON array cannot be delivered as a process environment value",
            ),
            (
                SemanticDeliveryEncodingError::Object,
                "a JSON object cannot be delivered as a process environment value",
            ),
            (
                SemanticDeliveryEncodingError::EmbeddedNul,
                "a process environment value cannot contain an embedded NUL",
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(error.to_string(), expected);
            assert!(std::error::Error::source(&error).is_none());
        }
    }

    #[test]
    fn canonical_json_file_bytes_are_canonical_and_pure() {
        let value = CanonicalJson::parse(r#"{"b":2,"a":"é"}"#.as_bytes()).unwrap();
        assert_eq!(
            canonical_json_file_bytes(&value),
            r#"{"a":"é","b":2}"#.as_bytes()
        );
    }
}
