//! The durable records the definition-revision store keeps, and their exact
//! canonical bytes.
//!
//! Two record kinds carry everything the store knows:
//!
//! - a [`DefinitionRevisionRecord`] is one immutable authoring event. It is
//!   identified by an opaque `UUIDv7` observation identity, never by its
//!   content: two authors independently committing byte-identical text remain
//!   two distinct historical facts, and copied records reconverge idempotently
//!   by identity.
//! - a [`RegisteredRitual`] is the one mutable pointer in the store — a
//!   tracked document's lineage, name, path, and current head revision.
//!
//! Each record names the store format that wrote it, so a record from a format
//! this build does not read is refused rather than reinterpreted.

use crate::lore_error::LoreResult;
use crate::lore_error::{LoreError, LoreErrorKind};
use crate::record_json::{RecordReader, RecordWriter};
use giwri_core::{
    ContentDigest, DefinitionRevisionId, DigestDomain, LogicalPath, WorkflowLineageId,
};
use giwri_definition::Name;
use std::fmt;

/// The store format that writes and reads [`DefinitionRevisionRecord`] bytes.
pub const REVISION_RECORD_SCHEMA: &str = "giwri.lore.definition-revision/v1";

/// The store format that writes and reads [`RegisteredRitual`] bytes.
pub const RITUAL_RECORD_SCHEMA: &str = "giwri.lore.registered-ritual/v1";

const SCHEMA_MEMBER: &str = "record_schema";

/// Whether a revision's parent pointers are trusted lineage claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingStatus {
    /// The parents this revision names are trusted claims about lineage.
    Bound,
    /// The exact revision is preserved, but where it attaches to established
    /// lineage is unresolved. Execution may proceed with unbound lineage; it
    /// may not proceed without preserving the definition.
    Unbound,
}

impl BindingStatus {
    const EXPECTED: &'static str = "'bound' or 'unbound'";

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bound => "bound",
            Self::Unbound => "unbound",
        }
    }

    fn parse(location: String, value: &str) -> LoreResult<Self> {
        match value {
            "bound" => Ok(Self::Bound),
            "unbound" => Ok(Self::Unbound),
            other => Err(unknown_vocabulary(location, other, Self::EXPECTED)),
        }
    }
}

impl fmt::Display for BindingStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How a revision came to exist.
///
/// The three origins a root record can carry — [`Self::Registered`],
/// [`Self::ApocryphalImport`], and [`Self::Recovered`] — are the settled root
/// provenance classes. The remaining two name the non-root authoring events
/// the store creates, so every record states its own provenance rather than
/// leaving it inferred from the shape of its parent list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionOrigin {
    /// The root established by tracking a document through GIWRI.
    Registered,
    /// An ordinary authoring event created against an exact expected parent.
    Authored,
    /// An exact preservation of a working definition whose relationship to the
    /// lineage it was taken against has not been reconciled.
    UnboundSnapshot,
    /// A provenance-incomplete import: valid, possibly executable, and of
    /// uncertain origin. Apocryphal describes the provenance, not the code.
    ApocryphalImport,
    /// An import whose exact content identity recovered a known origin.
    /// Copy/paste transport is provenance-neutral.
    Recovered(DefinitionRevisionId),
}

impl RevisionOrigin {
    const EXPECTED: &'static str =
        "'registered', 'authored', 'unbound_snapshot', 'apocryphal_import', or 'recovered'";
    const RECOVERED_MEMBER: &'static str = "recovered_origin";

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Registered => "registered",
            Self::Authored => "authored",
            Self::UnboundSnapshot => "unbound_snapshot",
            Self::ApocryphalImport => "apocryphal_import",
            Self::Recovered(_) => "recovered",
        }
    }

    /// The revision whose exact content identity this origin recovered, if
    /// any.
    #[must_use]
    pub const fn recovered_origin(self) -> Option<DefinitionRevisionId> {
        match self {
            Self::Recovered(revision) => Some(revision),
            _ => None,
        }
    }

    fn write(self, writer: &mut RecordWriter) {
        writer.text("origin", self.as_str());
        writer.optional_text(
            Self::RECOVERED_MEMBER,
            self.recovered_origin().map(|origin| origin.to_string()),
        );
    }

    fn read(reader: &mut RecordReader) -> LoreResult<Self> {
        let location = reader.member_location("origin");
        let word = reader.text("origin")?;
        let recovered = optional_revision_id(reader, Self::RECOVERED_MEMBER)?;
        match (word.as_str(), recovered) {
            ("recovered", Some(origin)) => Ok(Self::Recovered(origin)),
            ("recovered", None) => Err(LoreError::new(
                reader.member_location(Self::RECOVERED_MEMBER),
                LoreErrorKind::MissingRecordMember,
            )),
            (_, Some(_)) => Err(LoreError::new(
                reader.member_location(Self::RECOVERED_MEMBER),
                LoreErrorKind::MisplacedRecordMember(Self::RECOVERED_MEMBER.to_owned()),
            )),
            ("registered", None) => Ok(Self::Registered),
            ("authored", None) => Ok(Self::Authored),
            ("unbound_snapshot", None) => Ok(Self::UnboundSnapshot),
            ("apocryphal_import", None) => Ok(Self::ApocryphalImport),
            (other, None) => Err(unknown_vocabulary(location, other, Self::EXPECTED)),
        }
    }
}

impl fmt::Display for RevisionOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a free-text provenance note cannot be preserved exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProvenanceNoteError {
    Empty,
    ControlCharacter,
}

impl fmt::Display for ProvenanceNoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("a provenance note must say something"),
            Self::ControlCharacter => {
                f.write_str("a provenance note must not contain control characters")
            }
        }
    }
}

impl std::error::Error for ProvenanceNoteError {}

/// What was known about a revision's origin at the moment it was recorded.
///
/// The note is free text because provenance evidence is; it is nonetheless
/// constrained to text the store can preserve byte for byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvenanceNote(String);

impl ProvenanceNote {
    /// # Errors
    ///
    /// Returns [`ProvenanceNoteError`] when `value` is empty or carries control
    /// characters, which the durable record encoding does not preserve.
    pub fn new(value: impl Into<String>) -> std::result::Result<Self, ProvenanceNoteError> {
        let value = value.into();
        if value.is_empty() {
            return Err(ProvenanceNoteError::Empty);
        }
        if value.chars().any(char::is_control) {
            return Err(ProvenanceNoteError::ControlCharacter);
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProvenanceNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One immutable authoring event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionRevisionRecord {
    /// The opaque observation identity of this authoring event.
    pub revision: DefinitionRevisionId,
    /// The Ritual lineage this revision was observed against.
    pub lineage: WorkflowLineageId,
    /// The exact expected parent identities, zero or more.
    pub parents: Vec<DefinitionRevisionId>,
    /// Whether the parent pointers are trusted lineage claims.
    pub binding: BindingStatus,
    /// How the revision came to exist.
    pub origin: RevisionOrigin,
    /// The exact authored bytes of the whole root document.
    pub definition_text: ContentDigest,
    /// The content identity of the `[ritual]` domain.
    pub normalized_definition: ContentDigest,
    /// The content identity of the `[fault_overlay]` domain, absent for an
    /// unfaulted Ritual.
    pub normalized_fault_overlay: Option<ContentDigest>,
    /// The content identity of the `[metadata]` domain, absent when the
    /// document declares none.
    pub normalized_run_metadata: Option<ContentDigest>,
    /// The authored-surface schema version the normalization contract applied.
    pub definition_schema_version: String,
    /// What was known about the origin when the revision was recorded.
    pub provenance_note: Option<ProvenanceNote>,
}

impl DefinitionRevisionRecord {
    /// The canonical bytes of this record.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = RecordWriter::new();
        writer.text(SCHEMA_MEMBER, REVISION_RECORD_SCHEMA);
        writer.text("revision", self.revision.to_string());
        writer.text("lineage", self.lineage.to_string());
        writer.list(
            "parents",
            self.parents
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
        );
        writer.text("binding", self.binding.as_str());
        self.origin.write(&mut writer);
        writer.text("definition_text", self.definition_text.to_string());
        writer.text(
            "normalized_definition",
            self.normalized_definition.to_string(),
        );
        writer.optional_text(
            "normalized_fault_overlay",
            self.normalized_fault_overlay
                .map(|digest| digest.to_string()),
        );
        writer.optional_text(
            "normalized_run_metadata",
            self.normalized_run_metadata
                .map(|digest| digest.to_string()),
        );
        writer.text(
            "definition_schema_version",
            self.definition_schema_version.clone(),
        );
        writer.optional_text(
            "provenance_note",
            self.provenance_note
                .as_ref()
                .map(|note| note.as_str().to_owned()),
        );
        writer.finish()
    }

    /// Reads the canonical bytes of one revision record.
    ///
    /// # Errors
    ///
    /// Returns a [`LoreError`] located at the record member that failed: bytes
    /// that are not a well-formed record, a schema this build does not read, a
    /// missing, misplaced, unknown, or malformed member.
    pub fn decode(location: &str, bytes: &[u8]) -> LoreResult<Self> {
        let mut reader = RecordReader::parse(location, bytes)?;
        expect_schema(&mut reader, REVISION_RECORD_SCHEMA)?;
        let record = Self {
            revision: required_revision_id(&mut reader, "revision")?,
            lineage: lineage_id(&mut reader, "lineage")?,
            parents: parent_revision_ids(&mut reader)?,
            binding: binding_status(&mut reader)?,
            origin: RevisionOrigin::read(&mut reader)?,
            definition_text: required_digest(
                &mut reader,
                "definition_text",
                DigestDomain::DefinitionText,
            )?,
            normalized_definition: required_digest(
                &mut reader,
                "normalized_definition",
                DigestDomain::NormalizedDefinition,
            )?,
            normalized_fault_overlay: optional_digest(
                &mut reader,
                "normalized_fault_overlay",
                DigestDomain::NormalizedFaultOverlay,
            )?,
            normalized_run_metadata: optional_digest(
                &mut reader,
                "normalized_run_metadata",
                DigestDomain::NormalizedRunMetadata,
            )?,
            definition_schema_version: reader.text("definition_schema_version")?,
            provenance_note: provenance_note(&mut reader)?,
        };
        reader.finish()?;
        Ok(record)
    }
}

/// A tracked Ritual's registration: the one mutable pointer in the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredRitual {
    /// The Ritual lineage identity, and the record's own file key.
    pub lineage: WorkflowLineageId,
    /// The registered name of the tracked Ritual.
    pub name: Name,
    /// The tracked document's project-root-relative path.
    pub tracked_path: LogicalPath,
    /// The revision the tracked document is currently registered at.
    pub head: DefinitionRevisionId,
}

impl RegisteredRitual {
    /// The canonical bytes of this registration.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = RecordWriter::new();
        writer.text(SCHEMA_MEMBER, RITUAL_RECORD_SCHEMA);
        writer.text("lineage", self.lineage.to_string());
        writer.text("name", self.name.as_str());
        writer.text("tracked_path", self.tracked_path.as_str());
        writer.text("head", self.head.to_string());
        writer.finish()
    }

    /// Reads the canonical bytes of one registration record.
    ///
    /// # Errors
    ///
    /// Returns a [`LoreError`] located at the record member that failed.
    pub fn decode(location: &str, bytes: &[u8]) -> LoreResult<Self> {
        let mut reader = RecordReader::parse(location, bytes)?;
        expect_schema(&mut reader, RITUAL_RECORD_SCHEMA)?;
        let record = Self {
            lineage: lineage_id(&mut reader, "lineage")?,
            name: ritual_name(&mut reader)?,
            tracked_path: tracked_path(&mut reader)?,
            head: required_revision_id(&mut reader, "head")?,
        };
        reader.finish()?;
        Ok(record)
    }
}

fn unknown_vocabulary(location: String, value: &str, expected: &'static str) -> LoreError {
    LoreError::new(
        location,
        LoreErrorKind::UnknownVocabulary {
            value: value.to_owned(),
            expected,
        },
    )
}

fn expect_schema(reader: &mut RecordReader, expected: &'static str) -> LoreResult<()> {
    let location = reader.member_location(SCHEMA_MEMBER);
    let declared = reader.text(SCHEMA_MEMBER)?;
    if declared == expected {
        Ok(())
    } else {
        Err(LoreError::new(
            location,
            LoreErrorKind::UnsupportedRecordSchema(declared),
        ))
    }
}

fn revision_id_at(location: String, value: &str) -> LoreResult<DefinitionRevisionId> {
    value.parse().map_err(|error| {
        LoreError::new(location, LoreErrorKind::MalformedObservationIdentity(error))
    })
}

fn required_revision_id(reader: &mut RecordReader, name: &str) -> LoreResult<DefinitionRevisionId> {
    let location = reader.member_location(name);
    let value = reader.text(name)?;
    revision_id_at(location, &value)
}

fn optional_revision_id(
    reader: &mut RecordReader,
    name: &str,
) -> LoreResult<Option<DefinitionRevisionId>> {
    let location = reader.member_location(name);
    match reader.optional_text(name)? {
        None => Ok(None),
        Some(value) => revision_id_at(location, &value).map(Some),
    }
}

fn parent_revision_ids(reader: &mut RecordReader) -> LoreResult<Vec<DefinitionRevisionId>> {
    let location = reader.member_location("parents");
    reader
        .list("parents")?
        .iter()
        .enumerate()
        .map(|(index, value)| revision_id_at(format!("{location}[{index}]"), value))
        .collect()
}

fn lineage_id(reader: &mut RecordReader, name: &str) -> LoreResult<WorkflowLineageId> {
    let location = reader.member_location(name);
    let value = reader.text(name)?;
    value.parse().map_err(|error| {
        LoreError::new(location, LoreErrorKind::MalformedObservationIdentity(error))
    })
}

fn binding_status(reader: &mut RecordReader) -> LoreResult<BindingStatus> {
    let location = reader.member_location("binding");
    let value = reader.text("binding")?;
    BindingStatus::parse(location, &value)
}

fn digest_at(location: String, value: &str, expected: DigestDomain) -> LoreResult<ContentDigest> {
    let digest: ContentDigest = value
        .parse()
        .map_err(|error| LoreError::new(location.clone(), LoreErrorKind::MalformedDigest(error)))?;
    if digest.domain() == expected {
        Ok(digest)
    } else {
        Err(LoreError::new(
            location,
            LoreErrorKind::UnexpectedDigestDomain {
                expected,
                found: digest.domain(),
            },
        ))
    }
}

fn required_digest(
    reader: &mut RecordReader,
    name: &str,
    expected: DigestDomain,
) -> LoreResult<ContentDigest> {
    let location = reader.member_location(name);
    let value = reader.text(name)?;
    digest_at(location, &value, expected)
}

fn optional_digest(
    reader: &mut RecordReader,
    name: &str,
    expected: DigestDomain,
) -> LoreResult<Option<ContentDigest>> {
    let location = reader.member_location(name);
    match reader.optional_text(name)? {
        None => Ok(None),
        Some(value) => digest_at(location, &value, expected).map(Some),
    }
}

fn provenance_note(reader: &mut RecordReader) -> LoreResult<Option<ProvenanceNote>> {
    let location = reader.member_location("provenance_note");
    match reader.optional_text("provenance_note")? {
        None => Ok(None),
        Some(value) => ProvenanceNote::new(value).map(Some).map_err(|error| {
            LoreError::new(location, LoreErrorKind::MalformedProvenanceNote(error))
        }),
    }
}

fn ritual_name(reader: &mut RecordReader) -> LoreResult<Name> {
    let location = reader.member_location("name");
    let value = reader.text("name")?;
    Name::new(value)
        .map_err(|error| LoreError::new(location, LoreErrorKind::MalformedRitualName(error)))
}

fn tracked_path(reader: &mut RecordReader) -> LoreResult<LogicalPath> {
    let location = reader.member_location("tracked_path");
    let value = reader.text("tracked_path")?;
    LogicalPath::new(value)
        .map_err(|error| LoreError::new(location, LoreErrorKind::MalformedTrackedPath(error)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_core::{DigestError, LogicalPathError, ObservationIdError};
    use giwri_definition::NameError;

    const LOCATION: &str = "lore/revisions/record.json";

    /// Compares a rejection's kind without depending on a payload the
    /// operating system chose, so the assertion still names the exact kind it
    /// expects.
    #[track_caller]
    fn assert_kind(error: &LoreError, expected: &LoreErrorKind) {
        assert_eq!(
            std::mem::discriminant(error.kind()),
            std::mem::discriminant(expected)
        );
    }

    fn digest(domain: DigestDomain, content: &[u8]) -> ContentDigest {
        ContentDigest::compute(domain, content)
    }

    fn minimal_revision() -> DefinitionRevisionRecord {
        DefinitionRevisionRecord {
            revision: DefinitionRevisionId::generate(),
            lineage: WorkflowLineageId::generate(),
            parents: Vec::new(),
            binding: BindingStatus::Bound,
            origin: RevisionOrigin::Registered,
            definition_text: digest(DigestDomain::DefinitionText, b"text"),
            normalized_definition: digest(DigestDomain::NormalizedDefinition, b"ritual"),
            normalized_fault_overlay: None,
            normalized_run_metadata: None,
            definition_schema_version: giwri_definition::SCHEMA_VERSION.to_owned(),
            provenance_note: None,
        }
    }

    fn populated_revision() -> DefinitionRevisionRecord {
        DefinitionRevisionRecord {
            parents: vec![
                DefinitionRevisionId::generate(),
                DefinitionRevisionId::generate(),
            ],
            binding: BindingStatus::Unbound,
            origin: RevisionOrigin::Recovered(DefinitionRevisionId::generate()),
            normalized_fault_overlay: Some(digest(DigestDomain::NormalizedFaultOverlay, b"faults")),
            normalized_run_metadata: Some(digest(DigestDomain::NormalizedRunMetadata, b"metadata")),
            provenance_note: Some(
                ProvenanceNote::new(r#"pasted from "the \ other machine""#).expect("valid note"),
            ),
            ..minimal_revision()
        }
    }

    fn registered_ritual() -> RegisteredRitual {
        RegisteredRitual {
            lineage: WorkflowLineageId::generate(),
            name: Name::new("ci-pipeline").expect("valid name"),
            tracked_path: LogicalPath::new("rituals/ci.toml").expect("valid path"),
            head: DefinitionRevisionId::generate(),
        }
    }

    fn corrupt(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
        let text = std::str::from_utf8(bytes).expect("records are UTF-8");
        assert!(text.contains(from), "the fixture must contain {from}");
        text.replace(from, to).into_bytes()
    }

    /// One member of a record under construction, so a test can build a record
    /// that is missing a member or holds one of the wrong shape — neither of
    /// which the encoder can be asked for.
    #[derive(Clone)]
    enum MemberValue {
        Text(String),
        List(Vec<String>),
    }

    fn text(value: &impl ToString) -> MemberValue {
        MemberValue::Text(value.to_string())
    }

    fn encode_members(members: &[(&str, MemberValue)]) -> Vec<u8> {
        let mut writer = RecordWriter::new();
        for (name, value) in members {
            match value {
                MemberValue::Text(value) => writer.text(name, value.clone()),
                MemberValue::List(values) => writer.list(name, values.clone()),
            }
        }
        writer.finish()
    }

    fn without(members: &[(&str, MemberValue)], omitted: &str) -> Vec<u8> {
        let kept: Vec<_> = members
            .iter()
            .filter(|(name, _)| *name != omitted)
            .cloned()
            .collect();
        encode_members(&kept)
    }

    fn with_array_instead_of_string(members: &[(&str, MemberValue)], swapped: &str) -> Vec<u8> {
        let replaced: Vec<_> = members
            .iter()
            .map(|(name, value)| {
                if *name == swapped {
                    (*name, MemberValue::List(vec!["surprise".to_owned()]))
                } else {
                    (*name, value.clone())
                }
            })
            .collect();
        encode_members(&replaced)
    }

    fn revision_members(record: &DefinitionRevisionRecord) -> Vec<(&'static str, MemberValue)> {
        let mut members = vec![
            ("record_schema", text(&REVISION_RECORD_SCHEMA)),
            ("revision", text(&record.revision)),
            ("lineage", text(&record.lineage)),
            (
                "parents",
                MemberValue::List(record.parents.iter().map(ToString::to_string).collect()),
            ),
            ("binding", text(&record.binding)),
            ("origin", text(&record.origin)),
            ("definition_text", text(&record.definition_text)),
            ("normalized_definition", text(&record.normalized_definition)),
            (
                "definition_schema_version",
                text(&record.definition_schema_version),
            ),
        ];
        if let Some(origin) = record.origin.recovered_origin() {
            members.push((RevisionOrigin::RECOVERED_MEMBER, text(&origin)));
        }
        if let Some(digest) = record.normalized_fault_overlay {
            members.push(("normalized_fault_overlay", text(&digest)));
        }
        if let Some(digest) = record.normalized_run_metadata {
            members.push(("normalized_run_metadata", text(&digest)));
        }
        if let Some(note) = &record.provenance_note {
            members.push(("provenance_note", text(note)));
        }
        members
    }

    fn ritual_members(record: &RegisteredRitual) -> Vec<(&'static str, MemberValue)> {
        vec![
            ("record_schema", text(&RITUAL_RECORD_SCHEMA)),
            ("lineage", text(&record.lineage)),
            ("name", text(&record.name.as_str())),
            ("tracked_path", text(&record.tracked_path.as_str())),
            ("head", text(&record.head)),
        ]
    }

    fn revision_kind(bytes: &[u8]) -> LoreErrorKind {
        DefinitionRevisionRecord::decode(LOCATION, bytes)
            .expect_err("the record is rejected")
            .kind()
            .clone()
    }

    #[test]
    fn every_revision_member_the_record_requires_is_required() {
        let record = populated_revision();
        let members = revision_members(&record);
        assert_eq!(
            DefinitionRevisionRecord::decode(LOCATION, &encode_members(&members))
                .expect("the full member set is the record"),
            record
        );

        for name in [
            "record_schema",
            "revision",
            "lineage",
            "parents",
            "binding",
            "origin",
            "definition_text",
            "normalized_definition",
            "definition_schema_version",
        ] {
            let error = DefinitionRevisionRecord::decode(LOCATION, &without(&members, name))
                .expect_err("the member is required");
            assert_eq!(error.location(), format!("{LOCATION}:{name}"));
            assert_eq!(error.kind(), &LoreErrorKind::MissingRecordMember);
        }
    }

    #[test]
    fn every_optional_revision_member_must_still_be_a_string() {
        let members = revision_members(&populated_revision());

        for name in [
            RevisionOrigin::RECOVERED_MEMBER,
            "normalized_fault_overlay",
            "normalized_run_metadata",
            "provenance_note",
        ] {
            let error = DefinitionRevisionRecord::decode(
                LOCATION,
                &with_array_instead_of_string(&members, name),
            )
            .expect_err("an array is not a string");
            assert_eq!(error.location(), format!("{LOCATION}:{name}"));
            assert_eq!(
                error.kind(),
                &LoreErrorKind::UnexpectedMemberShape {
                    expected: "a string",
                    found: "an array of strings",
                }
            );
        }
    }

    #[test]
    fn a_record_with_no_optional_members_is_still_a_whole_record() {
        let record = minimal_revision();
        let members = revision_members(&record);

        assert_eq!(members.len(), 9);
        assert_eq!(
            DefinitionRevisionRecord::decode(LOCATION, &encode_members(&members)).expect("decodes"),
            record
        );
    }

    #[test]
    fn every_registration_member_is_required() {
        let record = registered_ritual();
        let members = ritual_members(&record);
        assert_eq!(
            RegisteredRitual::decode(LOCATION, &encode_members(&members)).expect("decodes"),
            record
        );

        for name in ["record_schema", "lineage", "name", "tracked_path", "head"] {
            let error = RegisteredRitual::decode(LOCATION, &without(&members, name))
                .expect_err("the member is required");
            assert_eq!(error.location(), format!("{LOCATION}:{name}"));
            assert_eq!(error.kind(), &LoreErrorKind::MissingRecordMember);
        }
    }

    #[test]
    fn a_registration_lineage_must_be_an_observation_identity() {
        let record = registered_ritual();
        let bytes = record.encode();
        let corrupted = corrupt(&bytes, &record.lineage.to_string(), "not-a-uuid");

        let error = RegisteredRitual::decode(LOCATION, &corrupted).expect_err("rejected");
        assert_eq!(error.location(), format!("{LOCATION}:lineage"));
        assert_kind(
            &error,
            &LoreErrorKind::MalformedObservationIdentity(ObservationIdError::MalformedUuid),
        );
    }

    #[test]
    fn every_origin_round_trips_through_its_own_word() {
        for origin in [
            RevisionOrigin::Registered,
            RevisionOrigin::Authored,
            RevisionOrigin::UnboundSnapshot,
            RevisionOrigin::ApocryphalImport,
            RevisionOrigin::Recovered(DefinitionRevisionId::generate()),
        ] {
            let record = DefinitionRevisionRecord {
                origin,
                ..minimal_revision()
            };

            assert_eq!(
                DefinitionRevisionRecord::decode(LOCATION, &record.encode()).expect("decodes"),
                record
            );
        }
    }

    #[test]
    fn a_minimal_revision_record_round_trips() {
        let record = minimal_revision();
        let bytes = record.encode();

        assert_eq!(
            DefinitionRevisionRecord::decode(LOCATION, &bytes).expect("decodes"),
            record
        );
    }

    #[test]
    fn a_populated_revision_record_round_trips() {
        let record = populated_revision();
        let bytes = record.encode();

        assert_eq!(
            DefinitionRevisionRecord::decode(LOCATION, &bytes).expect("decodes"),
            record
        );
    }

    #[test]
    fn a_registration_record_round_trips() {
        let record = registered_ritual();
        let bytes = record.encode();

        assert_eq!(
            RegisteredRitual::decode(LOCATION, &bytes).expect("decodes"),
            record
        );
    }

    #[test]
    fn every_record_names_the_store_format_that_wrote_it() {
        let revision = minimal_revision().encode();
        let ritual = registered_ritual().encode();

        assert!(
            std::str::from_utf8(&revision)
                .expect("UTF-8")
                .contains(REVISION_RECORD_SCHEMA)
        );
        assert!(
            std::str::from_utf8(&ritual)
                .expect("UTF-8")
                .contains(RITUAL_RECORD_SCHEMA)
        );
    }

    #[test]
    fn an_absent_domain_has_no_member_at_all() {
        let bytes = minimal_revision().encode();
        let text = std::str::from_utf8(&bytes).expect("UTF-8");

        assert!(!text.contains("normalized_fault_overlay"));
        assert!(!text.contains("normalized_run_metadata"));
        assert!(!text.contains("provenance_note"));
        assert!(!text.contains(RevisionOrigin::RECOVERED_MEMBER));
    }

    #[test]
    fn binding_statuses_and_origins_render_their_stable_words() {
        assert_eq!(BindingStatus::Bound.to_string(), "bound");
        assert_eq!(BindingStatus::Unbound.to_string(), "unbound");

        let recovered = DefinitionRevisionId::generate();
        let cases = [
            (RevisionOrigin::Registered, "registered", None),
            (RevisionOrigin::Authored, "authored", None),
            (RevisionOrigin::UnboundSnapshot, "unbound_snapshot", None),
            (RevisionOrigin::ApocryphalImport, "apocryphal_import", None),
            (
                RevisionOrigin::Recovered(recovered),
                "recovered",
                Some(recovered),
            ),
        ];
        for (origin, word, expected) in cases {
            assert_eq!(origin.to_string(), word);
            assert_eq!(origin.recovered_origin(), expected);
        }
    }

    #[test]
    fn provenance_notes_refuse_text_the_store_cannot_preserve() {
        assert_eq!(ProvenanceNote::new(""), Err(ProvenanceNoteError::Empty));
        assert_eq!(
            ProvenanceNote::new("line\nbreak"),
            Err(ProvenanceNoteError::ControlCharacter)
        );

        let note = ProvenanceNote::new("recovered from a colleague").expect("valid");
        assert_eq!(note.as_str(), "recovered from a colleague");
        assert_eq!(note.to_string(), "recovered from a colleague");
    }

    #[test]
    fn every_provenance_note_error_has_a_stable_message() {
        let cases = [
            (
                ProvenanceNoteError::Empty,
                "a provenance note must say something",
            ),
            (
                ProvenanceNoteError::ControlCharacter,
                "a provenance note must not contain control characters",
            ),
        ];
        for (error, message) in cases {
            assert_eq!(error.to_string(), message);
        }
    }

    #[test]
    fn a_record_from_another_store_format_is_refused() {
        let bytes = minimal_revision().encode();
        let corrupted = corrupt(
            &bytes,
            REVISION_RECORD_SCHEMA,
            "giwri.lore.definition-revision/v9",
        );

        assert_eq!(
            revision_kind(&corrupted),
            LoreErrorKind::UnsupportedRecordSchema("giwri.lore.definition-revision/v9".to_owned())
        );

        let ritual = registered_ritual().encode();
        let corrupted = corrupt(&ritual, RITUAL_RECORD_SCHEMA, "something-else");
        assert_eq!(
            RegisteredRitual::decode(LOCATION, &corrupted)
                .expect_err("refused")
                .kind(),
            &LoreErrorKind::UnsupportedRecordSchema("something-else".to_owned())
        );
    }

    #[test]
    fn malformed_identities_are_located_at_the_member_that_carried_them() {
        let record = populated_revision();
        let bytes = record.encode();

        for (member, from) in [
            ("revision", record.revision.to_string()),
            ("lineage", record.lineage.to_string()),
            ("parents[0]", record.parents[0].to_string()),
            (
                "recovered_origin",
                record
                    .origin
                    .recovered_origin()
                    .expect("recovered")
                    .to_string(),
            ),
        ] {
            let corrupted = corrupt(&bytes, &from, "not-a-uuid");
            let error =
                DefinitionRevisionRecord::decode(LOCATION, &corrupted).expect_err("rejected");
            assert_eq!(error.location(), format!("{LOCATION}:{member}"));
            assert_kind(
                &error,
                &LoreErrorKind::MalformedObservationIdentity(ObservationIdError::MalformedUuid),
            );
        }
    }

    #[test]
    fn a_registration_head_must_be_an_observation_identity() {
        let record = registered_ritual();
        let bytes = record.encode();
        let corrupted = corrupt(&bytes, &record.head.to_string(), "not-a-uuid");

        let error = RegisteredRitual::decode(LOCATION, &corrupted).expect_err("rejected");
        assert_eq!(error.location(), format!("{LOCATION}:head"));
        assert_kind(
            &error,
            &LoreErrorKind::MalformedObservationIdentity(ObservationIdError::MalformedUuid),
        );
    }

    #[test]
    fn closed_vocabularies_reject_words_they_do_not_define() {
        let bytes = minimal_revision().encode();

        assert_eq!(
            revision_kind(&corrupt(
                &bytes,
                r#""binding":"bound""#,
                r#""binding":"loose""#
            )),
            LoreErrorKind::UnknownVocabulary {
                value: "loose".to_owned(),
                expected: BindingStatus::EXPECTED,
            }
        );
        assert_eq!(
            revision_kind(&corrupt(
                &bytes,
                r#""origin":"registered""#,
                r#""origin":"invented""#
            )),
            LoreErrorKind::UnknownVocabulary {
                value: "invented".to_owned(),
                expected: RevisionOrigin::EXPECTED,
            }
        );
    }

    #[test]
    fn a_recovered_origin_must_name_the_revision_it_recovered() {
        let bytes = minimal_revision().encode();
        let corrupted = corrupt(
            &bytes,
            r#""origin":"registered""#,
            r#""origin":"recovered""#,
        );

        let error = DefinitionRevisionRecord::decode(LOCATION, &corrupted).expect_err("rejected");
        assert_eq!(error.location(), format!("{LOCATION}:recovered_origin"));
        assert_eq!(error.kind(), &LoreErrorKind::MissingRecordMember);
    }

    #[test]
    fn a_recovered_origin_is_misplaced_on_any_other_origin() {
        let bytes = populated_revision().encode();
        let corrupted = corrupt(&bytes, r#""origin":"recovered""#, r#""origin":"authored""#);

        let error = DefinitionRevisionRecord::decode(LOCATION, &corrupted).expect_err("rejected");
        assert_eq!(error.location(), format!("{LOCATION}:recovered_origin"));
        assert_eq!(
            error.kind(),
            &LoreErrorKind::MisplacedRecordMember("recovered_origin".to_owned())
        );
    }

    #[test]
    fn digests_must_be_well_formed_and_belong_to_their_member_domain() {
        let record = populated_revision();
        let bytes = record.encode();

        let corrupted = corrupt(&bytes, &record.definition_text.to_string(), "not-a-digest");
        let error = DefinitionRevisionRecord::decode(LOCATION, &corrupted).expect_err("rejected");
        assert_eq!(error.location(), format!("{LOCATION}:definition_text"));
        assert_kind(
            &error,
            &LoreErrorKind::MalformedDigest(DigestError::MalformedStructure),
        );

        for (member, from, expected) in [
            (
                "definition_text",
                record.definition_text,
                DigestDomain::DefinitionText,
            ),
            (
                "normalized_definition",
                record.normalized_definition,
                DigestDomain::NormalizedDefinition,
            ),
            (
                "normalized_fault_overlay",
                record.normalized_fault_overlay.expect("present"),
                DigestDomain::NormalizedFaultOverlay,
            ),
            (
                "normalized_run_metadata",
                record.normalized_run_metadata.expect("present"),
                DigestDomain::NormalizedRunMetadata,
            ),
        ] {
            let foreign = ContentDigest::compute(DigestDomain::ElaboratedGraph, b"elsewhere");
            let corrupted = corrupt(&bytes, &from.to_string(), &foreign.to_string());
            let error =
                DefinitionRevisionRecord::decode(LOCATION, &corrupted).expect_err("rejected");
            assert_eq!(error.location(), format!("{LOCATION}:{member}"));
            assert_eq!(
                error.kind(),
                &LoreErrorKind::UnexpectedDigestDomain {
                    expected,
                    found: DigestDomain::ElaboratedGraph,
                }
            );
        }
    }

    #[test]
    fn a_stored_provenance_note_must_still_be_a_preservable_note() {
        let record = DefinitionRevisionRecord {
            provenance_note: Some(ProvenanceNote::new("handwritten").expect("valid note")),
            ..populated_revision()
        };
        let bytes = record.encode();
        let corrupted = corrupt(&bytes, r#""handwritten""#, r#""""#);

        let error = DefinitionRevisionRecord::decode(LOCATION, &corrupted).expect_err("rejected");
        assert_eq!(error.location(), format!("{LOCATION}:provenance_note"));
        assert_eq!(
            error.kind(),
            &LoreErrorKind::MalformedProvenanceNote(ProvenanceNoteError::Empty)
        );
    }

    #[test]
    fn a_registration_must_carry_an_authored_name_and_a_portable_path() {
        let bytes = registered_ritual().encode();

        let corrupted = corrupt(&bytes, r#""name":"ci-pipeline""#, r#""name":"ci pipeline""#);
        let error = RegisteredRitual::decode(LOCATION, &corrupted).expect_err("rejected");
        assert_eq!(error.location(), format!("{LOCATION}:name"));
        assert_kind(
            &error,
            &LoreErrorKind::MalformedRitualName(NameError::Empty),
        );

        let corrupted = corrupt(&bytes, "rituals/ci.toml", "/absolute/ci.toml");
        let error = RegisteredRitual::decode(LOCATION, &corrupted).expect_err("rejected");
        assert_eq!(error.location(), format!("{LOCATION}:tracked_path"));
        assert_kind(
            &error,
            &LoreErrorKind::MalformedTrackedPath(LogicalPathError::Empty),
        );
    }

    #[test]
    fn an_unclaimed_member_is_refused_by_both_record_kinds() {
        let revision = minimal_revision().encode();
        assert_eq!(
            revision_kind(&corrupt(&revision, r"{", r#"{"mood":"grim","#)),
            LoreErrorKind::UnknownRecordMember("mood".to_owned())
        );

        let ritual = registered_ritual().encode();
        let corrupted = corrupt(&ritual, r"{", r#"{"mood":"grim","#);
        assert_eq!(
            RegisteredRitual::decode(LOCATION, &corrupted)
                .expect_err("rejected")
                .kind(),
            &LoreErrorKind::UnknownRecordMember("mood".to_owned())
        );
    }
}
