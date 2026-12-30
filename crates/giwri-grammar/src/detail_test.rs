//! Closed terminal-detail predicates validated against the shared registry.

use crate::Name;
use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::reader::ValueReader;
use crate::vocabulary::ritual_document::detail_test;
use giwri_domain::{DetailCode, EvidenceShape};

/// A detail code, optionally narrowed by one scalar member its registry owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailTest {
    pub code: DetailCode,
    pub evidence: Option<DetailEvidence>,
}

/// A scalar field of registered terminal evidence. Binding collections may
/// currently be matched by code but not by an authored collection literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailEvidence {
    ExitCode(i32),
    Signal(i32),
    Slot(Name),
}

impl DetailTest {
    /// Parse an authored `detail = { code = ..., ... }` table.
    ///
    /// # Errors
    ///
    /// Refuses unknown codes, evidence members not registered for that code,
    /// wrong scalar types, and evidence outside the encoder's numeric domain.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        let value = ValueReader::new(location, value);
        let mut reader = value.table()?;
        let code_entry = reader.required(detail_test::CODE)?;
        let code = DetailCode::of_keyword(code_entry.string()?).ok_or_else(|| {
            code_entry.error(DefinitionErrorKind::InvalidDetailTest(
                "unknown terminal detail code".to_owned(),
            ))
        })?;
        let evidence = match code.evidence_shape() {
            EvidenceShape::ExitCode => reader
                .optional(detail_test::EXIT_CODE)
                .map(|entry| narrow(&entry, "exit_code").map(DetailEvidence::ExitCode))
                .transpose()?,
            EvidenceShape::Signal => reader
                .optional(detail_test::SIGNAL)
                .map(|entry| narrow(&entry, "signal").map(DetailEvidence::Signal))
                .transpose()?,
            EvidenceShape::Slot => reader
                .optional(detail_test::SLOT)
                .map(|entry| entry.name().map(DetailEvidence::Slot))
                .transpose()?,
            // An element index or a member count depends on the data, so a test
            // names the code alone.
            EvidenceShape::Absent
            | EvidenceShape::GroupStop
            | EvidenceShape::Element
            | EvidenceShape::Members => None,
        };
        reader.finish()?;
        Ok(Self { code, evidence })
    }
}

fn narrow(value: &ValueReader<'_>, member: &str) -> std::result::Result<i32, DefinitionError> {
    i32::try_from(value.integer()?).map_err(|_| {
        value.error(DefinitionErrorKind::InvalidDetailTest(format!(
            "{member} is outside the i32 range"
        )))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> std::result::Result<DetailTest, DefinitionError> {
        let table = toml::Value::Table(toml::from_str(text).unwrap());
        DetailTest::from_authored(&table, "ritual.summon.review.when.detail")
    }

    #[test]
    fn registered_evidence_can_narrow_but_is_not_required() {
        assert_eq!(
            parse("code = 'nonzero_exit'\nexit_code = 2").unwrap(),
            DetailTest {
                code: DetailCode::NonzeroExit,
                evidence: Some(DetailEvidence::ExitCode(2)),
            }
        );
        assert_eq!(parse("code = 'slot_missing'").unwrap().evidence, None);
        assert_eq!(
            parse("code = 'slot_missing'\nslot = 'report'")
                .unwrap()
                .evidence,
            Some(DetailEvidence::Slot(Name::new("report").unwrap()))
        );
        assert_eq!(
            parse("code = 'signalled'\nsignal = 9").unwrap().evidence,
            Some(DetailEvidence::Signal(9))
        );
    }

    #[test]
    fn wrong_evidence_shape_and_unknown_codes_refuse() {
        for text in [
            "code = 'not_registered'",
            "code = 'timeout'\nexit_code = 2",
            "code = 'signalled'\nexit_code = 9",
            "code = 'signalled'\nsignal = 2147483648",
            "code = 'nonzero_exit'\nexit_code = 2147483648",
            "code = 'slot_missing'\nslot = 'bad name'",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }
}
