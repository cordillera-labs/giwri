//! Typed record-reference parsing shared by durable record families.
use super::{BodyReader, RecordDecodeError};
use giwri_domain::{RecordId, RecordKind};

pub(super) fn parse_typed_record_id(text: &str, expected: RecordKind) -> Option<RecordId> {
    text.parse::<RecordId>().ok().filter(|id| id.kind() == expected)
}

pub(super) fn typed_reference(
    reader: &BodyReader<'_>,
    member: &str,
    expected: RecordKind,
) -> Result<RecordId, RecordDecodeError> {
    reader.named(member, |text| parse_typed_record_id(text, expected))
}

pub(super) fn validate_reference_kind(
    id: RecordId, expected: RecordKind, member: &str, description: &'static str,
) -> Result<(), RecordDecodeError> {
    if id.kind() == expected {
        Ok(())
    } else {
        Err(BodyReader::wrong_shape(member, description))
    }
}

pub(super) fn validate_record_kind(
    id: RecordId, expected: RecordKind, member: &str,
) -> Result<(), RecordDecodeError> {
    validate_reference_kind(id, expected, member, "a typed reference to the required record family")
}
