//! Typed record-reference parsing shared by durable record families.

use super::{BodyReader, RecordDecodeError};
use giwri_domain::{RecordId, RecordKind};

pub(crate) fn parse_typed_record_id(text: &str, expected: RecordKind) -> Option<RecordId> {
    text.parse::<RecordId>()
        .ok()
        .filter(|id| id.kind() == expected)
}

pub(crate) fn typed_reference(
    reader: &BodyReader<'_>,
    member: &str,
    expected: RecordKind,
) -> Result<RecordId, RecordDecodeError> {
    reader.named(member, |text| parse_typed_record_id(text, expected))
}

pub(crate) fn validate_reference_kind(
    id: RecordId,
    expected: RecordKind,
    member: &str,
    description: &'static str,
) -> Result<(), RecordDecodeError> {
    if id.kind() == expected {
        Ok(())
    } else {
        Err(BodyReader::wrong_shape(member, description))
    }
}

pub(crate) fn validate_record_kind(
    id: RecordId,
    expected: RecordKind,
    member: &str,
) -> Result<(), RecordDecodeError> {
    validate_reference_kind(
        id,
        expected,
        member,
        "a typed reference to the required record family",
    )
}

/// Decode an optional reference; each owning family chooses its historical
/// malformed-member error without duplicating the structural kind check.
pub(crate) fn optional_typed_reference(
    reader: &BodyReader<'_>,
    member: &str,
    expected: RecordKind,
    malformed: impl FnOnce(&str) -> RecordDecodeError,
) -> Result<Option<RecordId>, RecordDecodeError> {
    let Some(text) = reader.optional_text(member)? else {
        return Ok(None);
    };
    parse_typed_record_id(text, expected)
        .map(Some)
        .ok_or_else(|| malformed(text))
}
