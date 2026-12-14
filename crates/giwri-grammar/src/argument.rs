//! The closed authored declaration of one named invocation value.
//!
//! This parser is attached to the latest-only Ritual document surface.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::json_shape::JsonShape;
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::argument;
use giwri_domain::CanonicalJson;

/// A non-secret JSON value accepted from an invocation, optionally supplied
/// by an authored default when the caller omits it.
#[derive(Debug, Clone, PartialEq)]
pub struct ArgumentDefinition {
    pub shape: Option<JsonShape>,
    pub default: Option<CanonicalJson>,
}

impl ArgumentDefinition {
    /// Parse one `[ritual.argument.<name>]` table independently of the document
    /// version cutover.
    ///
    /// # Errors
    ///
    /// Refuses unknown keys/kinds, invalid JSON defaults, and defaults that
    /// violate their declared shape.
    // clone-accepted: Each independent authored declaration keeps a located public TOML entrypoint; sharing this tiny adapter would obscure the specific parser's error location.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let kind = reader.required(argument::KIND)?;
        if kind.string()? != "json" {
            return Err(kind.error(DefinitionErrorKind::UnknownValue {
                value: kind.string()?.to_owned(),
                expected: "\"json\"",
            }));
        }
        let shape = reader
            .optional(argument::SHAPE)
            .map(|entry| JsonShape::parse(&entry))
            .transpose()?;
        let default = reader
            .optional(argument::DEFAULT)
            .map(|entry| {
                let candidate = entry.canonical_json()?;
                if let Some(shape) = &shape {
                    shape.validate(&candidate).map_err(|violation| {
                        entry.error(DefinitionErrorKind::InvalidArgumentDefault(format!(
                            "does not satisfy its JSON shape: {violation:?}"
                        )))
                    })?;
                }
                Ok(candidate)
            })
            .transpose()?;
        reader.finish()?;
        Ok(Self { shape, default })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> std::result::Result<ArgumentDefinition, DefinitionError> {
        let table = toml::Value::Table(toml::from_str(text).unwrap());
        ArgumentDefinition::from_authored(&table, "ritual.argument.tier")
    }

    #[test]
    fn parses_valid_defaults_and_required_arguments() {
        let defaulted = parse(
            "kind = 'json'\nshape = { type = 'enum', values = ['mid', 'high'] }\ndefault = 'mid'",
        )
        .unwrap();
        assert_eq!(defaulted.default, Some(CanonicalJson::string("mid")));
        let required =
            parse("kind = 'json'\nshape = { type = 'integer', min = 1, max = 100 }").unwrap();
        assert!(required.default.is_none());
    }

    #[test]
    fn rejects_non_json_and_out_of_shape_defaults_at_the_authored_key() {
        for text in [
            "kind = 'file'",
            "kind = 'json'\nshape = { type = 'unknown' }",
            "kind = 'json'\nshape = { type = 'boolean' }\ndefault = 'true'",
            "kind = 'json'\ndefault = 9007199254740992",
            "kind = 'json'\ndefault = 2026-10-03",
            "kind = 'json'\ndefault = inf",
            "kind = 'json'\nextra = 1",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn nested_defaults_are_canonical_and_located() {
        let parsed = parse("kind = 'json'\ndefault = { z = [3, true], a = 'x' }").unwrap();
        assert_eq!(
            parsed.default.unwrap().to_canonical_bytes(),
            br#"{"a":"x","z":[3,true]}"#
        );
        let error = parse("kind = 'json'\ndefault = { nested = [1, 2026-10-03] }").unwrap_err();
        assert_eq!(error.location(), "ritual.argument.tier.default.nested[1]");
    }
}
