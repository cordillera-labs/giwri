//! The canonical bytes of every history-authority record body.
//!
//! A history record body is an ordinary logical-CAS value: canonical RFC 8785
//! JSON, digested in its own family's [`DigestDomain`], preserved into the
//! content store, and named by a `RecordId` the registry admits. That is the
//! whole storage story, and it is the one
//! `history-authority-record-shape-sketch.md` §16.14 settles — the registry
//! establishes `RecordId -> ContentDigest` and is never a second canonical byte
//! store.
//!
//! Both directions are written by hand over
//! [`giwri_definition::CanonicalJson`], the repository's single JCS encoder.
//! Neither goes through a derived serializer, for the same reason the M1 store
//! and the authored-surface reader do not: these bytes carry historical facts,
//! so they are auditable line by line here.
//!
//! # The closed body shape
//!
//! A body is a JSON object whose members are strings, whole numbers, arrays of
//! strings, and nested objects of the same shape. Anything else is a typed
//! rejection rather than a generous interpretation, and reading follows the
//! claiming discipline the M1 reader established: a reader claims each member it
//! understands, and any member left unclaimed when the object closes is an
//! error. That is what makes `Unresolved` structurally incapable of carrying a
//! partial parent set — an `unresolved` ancestry object that spells `parents`
//! fails closed as an unclaimed member.
//!
//! Every body carries [`CANONICAL_RECORD_SCHEMA`] as its `schema` member, so the
//! canonicalization version travels inside the digested bytes exactly as it does
//! for normalized definition records.
//!
//! # Escapes
//!
//! The only escapes these bytes can contain are `\"`, `\\`, `\n`, and `\t`.
//! Rendered identities, content digests, schema versions, names, and labels are
//! all constrained to exclude control characters, and the one member that may
//! carry any at all — an [`OperationMessage`] — admits only tab and newline. Any
//! other escape is corruption rather than content.

use crate::history_error::{HistoryError, HistoryErrorKind, HistoryResult};
use giwri_definition::{
    ASSURANCES, CANONICAL_RECORD_SCHEMA, CanonicalJson, EnvelopeReader, SchemaVersion,
    authority_envelope, principal_ref_value, read_authority_envelope, read_principal_reference,
};
use giwri_domain::{
    Assurance, AuthorityContext, ContentDigest, DigestDomain, PrincipalRef, RecordId, RecordKind,
};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

/// Human-facing text a history record may carry: a Grimoire label, a Bloodline
/// name, an origin description.
///
/// The constraint is what keeps the canonical encoding narrow: no control
/// characters means these members can never need an escape beyond `\"` and
/// `\\`, which is what lets the reader treat other escapes as corruption.
/// Padding whitespace is refused too, because two Bloodline names differing only
/// by invisible padding would be an ambiguity nobody could see.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HistoryName(String);

impl HistoryName {
    /// Records `text` as a history name, label, or origin description.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::MalformedName`] when `text` is empty, is
    /// padded with whitespace, or carries a control character.
    pub fn new(location: impl Into<String>, text: impl Into<String>) -> HistoryResult<Self> {
        let text = text.into();
        let reason = if text.is_empty() {
            Some("it must not be empty")
        } else if text.trim() != text {
            Some("it must not be padded with whitespace")
        } else if text.chars().any(char::is_control) {
            Some("it must not carry a control character")
        } else {
            None
        };
        match reason {
            Some(reason) => Err(HistoryError::new(
                location,
                HistoryErrorKind::MalformedName(reason.to_owned()),
            )),
            None => Ok(Self(text)),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for HistoryName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Evidence about who or what authored a revision's content.
///
/// This is separate from `authority.principal` because the principal who records
/// or imports pre-existing bytes is not thereby their author
/// (`principal-and-invocation-provenance.md`, "Authorship and imported
/// content"). It carries an [`Assurance`] for the same reason a `PrincipalUse`
/// does: a claim GIWRI observed under a mediated authoring operation and a claim
/// it was merely told are different strengths of evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorshipEvidence {
    author: PrincipalRef,
    assurance: Assurance,
}

impl AuthorshipEvidence {
    #[must_use]
    pub const fn new(author: PrincipalRef, assurance: Assurance) -> Self {
        Self { author, assurance }
    }

    #[must_use]
    pub const fn author(&self) -> &PrincipalRef {
        &self.author
    }

    #[must_use]
    pub const fn assurance(&self) -> Assurance {
        self.assurance
    }
}

/// Evidence about where a revision's content came from, independent of both the
/// recording principal and the content's author.
///
/// V1 preserves the origin as opaque descriptive text. It is deliberately not
/// interpreted: an origin GIWRI parsed would be a claim about external history
/// GIWRI did not observe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEvidence {
    origin: HistoryName,
}

impl SourceEvidence {
    #[must_use]
    pub const fn new(origin: HistoryName) -> Self {
        Self { origin }
    }

    #[must_use]
    pub const fn origin(&self) -> &HistoryName {
        &self.origin
    }
}

/// One typed history identity over a [`RecordId`] of a fixed record family.
///
/// The kind check, the canonical rendering, and the ordering are written once
/// here rather than six times, so a field that names a Bloodline cannot be
/// handed a revision and no family invents its own identity scheme.
pub trait HistoryIdentity: Copy + Sized {
    /// The record family every identity of this type belongs to.
    const KIND: RecordKind;

    /// Adopts an existing record identity of this family.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::RecordKindMismatch`] when `id` names a
    /// different record family.
    fn adopt(location: impl Into<String>, id: RecordId) -> HistoryResult<Self>;

    /// The untyped record identity the registry admits.
    fn as_record_id(self) -> RecordId;

    /// Generates a fresh identity for an independently created record.
    fn generate() -> Self;
}

macro_rules! history_identity {
    ($name:ident, $kind:expr, $article:literal) => {
        #[doc = concat!("The durable identity of one ", $article, " record.")]
        ///
        /// Ordering is by the embedded UUID's bytes, which is exactly the order
        /// the canonical rendering sorts in: the family keyword is constant
        /// within one of these types, and a hyphenated lowercase-hex UUID
        /// compares the same way its bytes do. Nothing causal is derived from
        /// that order; it exists so a persisted set has one spelling.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(RecordId);

        impl Ord for $name {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.0.as_uuid().cmp(&other.0.as_uuid())
            }
        }

        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }

        impl HistoryIdentity for $name {
            const KIND: RecordKind = $kind;

            fn adopt(location: impl Into<String>, id: RecordId) -> HistoryResult<Self> {
                if id.kind() == Self::KIND {
                    Ok(Self(id))
                } else {
                    Err(HistoryError::new(
                        location,
                        HistoryErrorKind::RecordKindMismatch {
                            expected: Self::KIND,
                            found: id.kind(),
                        },
                    ))
                }
            }

            fn as_record_id(self) -> RecordId {
                self.0
            }

            fn generate() -> Self {
                Self(RecordId::generate(Self::KIND))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

history_identity!(GrimoireId, RecordKind::Grimoire, "Grimoire");
history_identity!(
    RitualRevisionId,
    RecordKind::RitualRevision,
    "RitualRevision"
);
history_identity!(
    TetherResolutionId,
    RecordKind::TetherResolution,
    "TetherResolution"
);
history_identity!(BloodlineId, RecordKind::Bloodline, "Bloodline");
history_identity!(
    BloodlineAdvanceId,
    RecordKind::BloodlineAdvance,
    "BloodlineAdvance"
);
history_identity!(
    GrimoireDerivationId,
    RecordKind::GrimoireDerivation,
    "GrimoireDerivation"
);

/// One member's value in the closed body shape.
#[derive(Debug, Clone, PartialEq)]
enum BodyMember {
    Text(String),
    Integer(i64),
    List(Vec<String>),
    Nested(Vec<(String, BodyMember)>),
}

impl BodyMember {
    const fn shape(&self) -> &'static str {
        match self {
            Self::Text(_) => "a string",
            Self::Integer(_) => "a whole number",
            Self::List(_) => "an array of strings",
            Self::Nested(_) => "an object",
        }
    }
}

/// Collects the members of one object and encodes them canonically.
///
/// Members are held by name, so the one way an RFC 8785 object can fail to be
/// canonical — two members sharing a name — cannot arise here. The only
/// remaining way to fail is a number JCS cannot represent exactly, which is
/// carried as a deferred fault so call sites stay linear and
/// [`BodyWriter::finish`] reports it once.
#[derive(Debug)]
pub(crate) struct BodyWriter {
    location: String,
    members: BTreeMap<String, CanonicalJson>,
    fault: Option<HistoryError>,
}

impl BodyWriter {
    /// A top-level record body, already carrying the layout schema marker.
    pub(crate) fn body(location: impl Into<String>) -> Self {
        let mut writer = Self::nested(location);
        writer.members.insert(
            "schema".to_owned(),
            CanonicalJson::integer(CANONICAL_RECORD_SCHEMA),
        );
        writer
    }

    /// An inner object, which carries no marker of its own: the layout version
    /// belongs to the record, not to each of its parts.
    pub(crate) fn nested(location: impl Into<String>) -> Self {
        Self {
            location: location.into(),
            members: BTreeMap::new(),
            fault: None,
        }
    }

    pub(crate) fn text(&mut self, name: &str, value: impl Into<String>) {
        self.members
            .insert(name.to_owned(), CanonicalJson::string(value.into()));
    }

    /// Writes `name` only when the value is present. An absent optional
    /// dimension has no member at all, because absence is not an empty value.
    pub(crate) fn optional_text(&mut self, name: &str, value: Option<String>) {
        if let Some(value) = value {
            self.text(name, value);
        }
    }

    pub(crate) fn list(&mut self, name: &str, values: impl IntoIterator<Item = String>) {
        self.members.insert(
            name.to_owned(),
            CanonicalJson::array(values.into_iter().map(CanonicalJson::string)),
        );
    }

    /// Writes the provenance envelope every authority-bearing observation
    /// carries.
    ///
    /// The bytes are settled by [`giwri_definition::authority_envelope`], the
    /// one canonicalization of this envelope in the workspace — the Capture
    /// observation above the execution layer digests exactly the same shape,
    /// and two hand-written encoders of one provenance could disagree. What is
    /// added here is location: the single failure that encoder can report, a
    /// wall-clock reading with no exact JCS number, is placed at the member it
    /// is about in this record's own coordinates.
    pub(crate) fn authority(&mut self, name: &str, authority: &AuthorityContext) {
        match authority_envelope(authority) {
            Ok(envelope) => self.adopt(name, envelope),
            Err(error) => {
                let location = format!("{}:{name}:timestamp:utc_ms", self.location);
                self.record_fault(HistoryError::new(
                    location,
                    HistoryErrorKind::UnencodableTimestamp(error.utc_ms()),
                ));
            }
        }
    }

    pub(crate) fn nest(&mut self, name: &str, inner: Self) {
        match inner.close() {
            Ok(object) => {
                self.members.insert(name.to_owned(), object);
            }
            Err(fault) => self.record_fault(fault),
        }
    }

    pub(crate) fn optional_nest(&mut self, name: &str, inner: Option<Self>) {
        if let Some(inner) = inner {
            self.nest(name, inner);
        }
    }

    fn record_fault(&mut self, fault: HistoryError) {
        if self.fault.is_none() {
            self.fault = Some(fault);
        }
    }

    fn close(self) -> HistoryResult<CanonicalJson> {
        match self.fault {
            Some(fault) => Err(fault),
            None => Ok(CanonicalJson::object_of_distinct_members(
                self.members.into_iter().collect(),
            )),
        }
    }

    /// Writes a value another canonical encoder already produced, for the
    /// shapes whose bytes are settled outside this module.
    pub(crate) fn adopt(&mut self, name: &str, value: CanonicalJson) {
        self.members.insert(name.to_owned(), value);
    }

    /// The canonical RFC 8785 bytes of the collected record.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::UnencodableTimestamp`] when a wall-clock
    /// reading has no exact canonical JSON number.
    pub(crate) fn finish(self) -> HistoryResult<Vec<u8>> {
        self.close().map(|object| object.to_canonical_bytes())
    }
}

/// The members of one object, claimed one at a time.
#[derive(Debug)]
pub(crate) struct BodyReader {
    location: String,
    members: Vec<(String, BodyMember)>,
}

impl BodyReader {
    /// Reads the canonical bytes of one record body and checks its layout
    /// marker.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::MalformedRecordBytes`] when `bytes` are not
    /// the closed canonical shape — RFC 8785 member order included —
    /// [`HistoryErrorKind::DuplicateRecordMember`]
    /// when a member name repeats, and
    /// [`HistoryErrorKind::MalformedMemberValue`] when the layout marker is not
    /// the version this build encodes.
    pub(crate) fn body(location: impl Into<String>, bytes: &[u8]) -> HistoryResult<Self> {
        let location = location.into();
        let text = std::str::from_utf8(bytes).map_err(|_| {
            HistoryError::new(
                location.clone(),
                HistoryErrorKind::MalformedRecordBytes("the bytes are not valid UTF-8".to_owned()),
            )
        })?;
        let mut scanner = Scanner {
            text,
            index: 0,
            location: &location,
        };
        let members = scanner.object()?;
        scanner.end()?;
        let mut reader = Self { location, members };

        let schema = reader.integer("schema")?;
        if schema == i64::from(CANONICAL_RECORD_SCHEMA) {
            Ok(reader)
        } else {
            Err(reader.fault(
                "schema",
                HistoryErrorKind::MalformedMemberValue(format!(
                    "record layout version {schema} is not the version {CANONICAL_RECORD_SCHEMA} this build encodes"
                )),
            ))
        }
    }

    /// The location of `name` within this object.
    pub(crate) fn member_location(&self, name: &str) -> String {
        format!("{}:{name}", self.location)
    }

    pub(crate) fn fault(&self, name: &str, kind: HistoryErrorKind) -> HistoryError {
        HistoryError::new(self.member_location(name), kind)
    }

    fn take(&mut self, name: &str) -> Option<BodyMember> {
        let position = self.members.iter().position(|(member, _)| member == name)?;
        Some(self.members.remove(position).1)
    }

    fn missing(&self, name: &str) -> HistoryError {
        self.fault(name, HistoryErrorKind::MissingRecordMember)
    }

    fn wrong_shape(&self, name: &str, expected: &'static str, found: &'static str) -> HistoryError {
        self.fault(
            name,
            HistoryErrorKind::UnexpectedMemberShape { expected, found },
        )
    }

    pub(crate) fn text(&mut self, name: &str) -> HistoryResult<String> {
        self.optional_text(name)?.ok_or_else(|| self.missing(name))
    }

    pub(crate) fn optional_text(&mut self, name: &str) -> HistoryResult<Option<String>> {
        match self.take(name) {
            None => Ok(None),
            Some(BodyMember::Text(value)) => Ok(Some(value)),
            Some(other) => Err(self.wrong_shape(name, "a string", other.shape())),
        }
    }

    pub(crate) fn integer(&mut self, name: &str) -> HistoryResult<i64> {
        match self.take(name) {
            None => Err(self.missing(name)),
            Some(BodyMember::Integer(value)) => Ok(value),
            Some(other) => Err(self.wrong_shape(name, "a whole number", other.shape())),
        }
    }

    pub(crate) fn list(&mut self, name: &str) -> HistoryResult<Vec<String>> {
        match self.take(name) {
            None => Err(self.missing(name)),
            Some(BodyMember::List(values)) => Ok(values),
            Some(other) => Err(self.wrong_shape(name, "an array of strings", other.shape())),
        }
    }

    pub(crate) fn nested(&mut self, name: &str) -> HistoryResult<Self> {
        self.optional_nested(name)?
            .ok_or_else(|| self.missing(name))
    }

    pub(crate) fn optional_nested(&mut self, name: &str) -> HistoryResult<Option<Self>> {
        let location = self.member_location(name);
        match self.take(name) {
            None => Ok(None),
            Some(BodyMember::Nested(members)) => Ok(Some(Self { location, members })),
            Some(other) => Err(self.wrong_shape(name, "an object", other.shape())),
        }
    }

    /// Closes the object, rejecting every member no reader claimed.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::UnknownRecordMember`] naming the first
    /// unclaimed member.
    pub(crate) fn finish(self) -> HistoryResult<()> {
        match self.members.first() {
            None => Ok(()),
            Some((name, _)) => Err(HistoryError::new(
                self.member_location(name),
                HistoryErrorKind::UnknownRecordMember(name.clone()),
            )),
        }
    }
}

/// A cursor over one record body's canonical text.
struct Scanner<'a> {
    text: &'a str,
    index: usize,
    location: &'a str,
}

impl Scanner<'_> {
    fn malformed(&self, reason: impl Into<String>) -> HistoryError {
        HistoryError::new(
            self.location.to_owned(),
            HistoryErrorKind::MalformedRecordBytes(reason.into()),
        )
    }

    fn peek(&self) -> Option<char> {
        self.text[self.index..].chars().next()
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.index += expected.len_utf8();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: char) -> HistoryResult<()> {
        if self.eat(expected) {
            Ok(())
        } else {
            Err(self.malformed(format!("expected '{expected}'")))
        }
    }

    fn object(&mut self) -> HistoryResult<Vec<(String, BodyMember)>> {
        self.expect('{')?;
        let mut members: Vec<(String, BodyMember)> = Vec::new();
        if self.eat('}') {
            return Ok(members);
        }
        loop {
            let name = self.string()?;
            self.expect(':')?;
            let value = self.value()?;
            // RFC 8785 sorts member names by the UTF-16 code units of the
            // unescaped name — not by UTF-8 bytes, which order the
            // supplementary planes differently — so each name must sort
            // strictly after the one before it. Equality is the duplicate
            // I-JSON forbids; any other descent is a second byte spelling of
            // one canonical body, and must not decode.
            if let Some((previous, _)) = members.last() {
                match previous.encode_utf16().cmp(name.encode_utf16()) {
                    std::cmp::Ordering::Less => {}
                    std::cmp::Ordering::Equal => {
                        return Err(HistoryError::new(
                            format!("{}:{name}", self.location),
                            HistoryErrorKind::DuplicateRecordMember(name),
                        ));
                    }
                    std::cmp::Ordering::Greater => {
                        return Err(self.malformed(format!(
                            "the member '{name}' is not in canonical RFC 8785 member order"
                        )));
                    }
                }
            }
            members.push((name, value));
            if self.eat('}') {
                return Ok(members);
            }
            if !self.eat(',') {
                return Err(self.malformed("expected ',' or '}' after a member"));
            }
        }
    }

    fn value(&mut self) -> HistoryResult<BodyMember> {
        match self.peek() {
            Some('"') => self.string().map(BodyMember::Text),
            Some('[') => {
                self.index += 1;
                self.list_entries().map(BodyMember::List)
            }
            Some('{') => self.object().map(BodyMember::Nested),
            Some(character) if character == '-' || character.is_ascii_digit() => {
                self.whole_number().map(BodyMember::Integer)
            }
            _ => Err(self
                .malformed("expected a string, a whole number, an array of strings, or an object")),
        }
    }

    /// The entries of an array whose opening bracket has been consumed.
    fn list_entries(&mut self) -> HistoryResult<Vec<String>> {
        let mut values = Vec::new();
        if self.eat(']') {
            return Ok(values);
        }
        loop {
            values.push(self.string()?);
            if self.eat(']') {
                return Ok(values);
            }
            if !self.eat(',') {
                return Err(self.malformed("expected ',' or ']' after an array entry"));
            }
        }
    }

    /// Reads the spelling JCS gives an exactly representable whole number: an
    /// optional minus, then digits, with no leading zero, no fraction, and no
    /// exponent. A body carries no fractional quantity, so any of those is
    /// corruption rather than a number this reader should interpret.
    fn whole_number(&mut self) -> HistoryResult<i64> {
        let start = self.index;
        self.eat('-');
        let digits_from = self.index;
        while self
            .peek()
            .is_some_and(|character| character.is_ascii_digit())
        {
            self.index += 1;
        }
        let digits = &self.text[digits_from..self.index];
        if digits.is_empty() {
            return Err(self.malformed("expected the digits of a whole number"));
        }
        if digits.len() > 1 && digits.starts_with('0') {
            return Err(self.malformed("a whole number carries no leading zero"));
        }
        // The canonical encoder writes zero as `0`; `-0` is a second spelling
        // of the same value and must not decode, or one canonical body would
        // have two byte forms.
        if digits == "0" && self.text[start..digits_from].contains('-') {
            return Err(self.malformed("a record body carries no negative zero"));
        }
        if self
            .peek()
            .is_some_and(|character| character == '.' || character == 'e' || character == 'E')
        {
            return Err(self.malformed("a record body carries whole numbers only"));
        }
        self.text[start..self.index]
            .parse()
            .map_err(|_| self.malformed("the number does not fit a 64-bit whole number"))
    }

    fn string(&mut self) -> HistoryResult<String> {
        self.expect('"')?;
        let mut value = String::new();
        loop {
            let Some(character) = self.peek() else {
                return Err(self.malformed("the record ends inside a string"));
            };
            self.index += character.len_utf8();
            match character {
                '"' => return Ok(value),
                '\\' => {
                    let Some(escaped) = self.peek() else {
                        return Err(self.malformed("the record ends inside an escape"));
                    };
                    let decoded = match escaped {
                        '"' => '"',
                        '\\' => '\\',
                        'n' => '\n',
                        't' => '\t',
                        other => {
                            return Err(self.malformed(format!(
                                "unsupported escape '\\{other}'; a record body carries no control character beyond tab and newline"
                            )));
                        }
                    };
                    self.index += escaped.len_utf8();
                    value.push(decoded);
                }
                other if (other as u32) < 0x20 => {
                    return Err(self.malformed(format!(
                        "a record body carries no raw control character (U+{:04X}); the canonical \
                         encoder escapes it",
                        other as u32
                    )));
                }
                other => value.push(other),
            }
        }
    }

    fn end(&mut self) -> HistoryResult<()> {
        if self.index == self.text.len() {
            Ok(())
        } else {
            Err(self.malformed("the record carries bytes after its closing brace"))
        }
    }
}

/// One closed keyword vocabulary, searched by one implementation.
///
/// The keywords are the ones the `giwri-domain` types already serialize as, and
/// the tests pin each table against that spelling so the persisted vocabulary
/// and the in-memory vocabulary cannot drift apart. Each table below lists every
/// variant of its enumeration, so the search always hits; an empty table is the
/// only way to miss, and the tests exercise that too.
fn keyword<T: Copy + PartialEq>(table: &[(T, &'static str)], value: T) -> &'static str {
    let mut found = "";
    for (candidate, name) in table {
        if *candidate == value {
            found = name;
        }
    }
    found
}

fn from_keyword<T: Copy>(
    reader: &BodyReader,
    member: &str,
    table: &[(T, &'static str)],
    text: &str,
) -> HistoryResult<T> {
    table
        .iter()
        .find(|(_, name)| *name == text)
        .map(|(value, _)| *value)
        .ok_or_else(|| {
            reader.fault(
                member,
                HistoryErrorKind::MalformedMemberValue(format!("'{text}' names no known keyword")),
            )
        })
}

/// This reader, as the one canonical authority-envelope reader sees it.
///
/// The envelope's *interpretation* — its members, its vocabularies, and what a
/// cause keyword implies — belongs to `giwri-definition` beside the encoder
/// that writes it. What belongs here is only how this crate's claiming reader
/// answers those questions, so the two readers of one envelope cannot drift
/// apart by a member name or a keyword.
impl EnvelopeReader for BodyReader {
    type Error = HistoryError;

    fn nested_object(&mut self, name: &str) -> HistoryResult<Self> {
        self.nested(name)
    }

    fn required_text(&mut self, name: &str) -> HistoryResult<String> {
        self.text(name)
    }

    fn optional_text(&mut self, name: &str) -> HistoryResult<Option<String>> {
        Self::optional_text(self, name)
    }

    fn whole_number(&mut self, name: &str) -> HistoryResult<i64> {
        self.integer(name)
    }

    /// The claiming discipline: a member no reader claimed is an error, which
    /// is exactly what keeps a widened envelope from being read as a narrower
    /// one that silently ignored the difference.
    fn close(self) -> HistoryResult<()> {
        self.finish()
    }

    fn malformed(&self, name: &str, detail: String) -> HistoryError {
        self.fault(name, HistoryErrorKind::MalformedMemberValue(detail))
    }
}

/// Reads the provenance envelope back, through the one canonical reader.
pub(crate) fn read_authority(
    reader: &mut BodyReader,
    name: &str,
) -> HistoryResult<AuthorityContext> {
    read_authority_envelope(reader, name)
}

/// Writes the optional authorship evidence a revision may carry.
pub(crate) fn write_authorship(location: &str, evidence: &AuthorshipEvidence) -> BodyWriter {
    let mut writer = BodyWriter::nested(location);
    writer.adopt("author", principal_ref_value(evidence.author()));
    writer.text("assurance", keyword(&ASSURANCES, evidence.assurance()));
    writer
}

pub(crate) fn read_authorship(
    reader: &mut BodyReader,
    name: &str,
) -> HistoryResult<Option<AuthorshipEvidence>> {
    let Some(mut authorship) = reader.optional_nested(name)? else {
        return Ok(None);
    };
    let author = read_principal_reference(&mut authorship, "author")?;
    let assurance_text = authorship.text("assurance")?;
    let assurance = from_keyword(&authorship, "assurance", &ASSURANCES, &assurance_text)?;
    authorship.finish()?;
    Ok(Some(AuthorshipEvidence::new(author, assurance)))
}

/// Writes the optional external-origin evidence a revision may carry.
pub(crate) fn write_source(location: &str, evidence: &SourceEvidence) -> BodyWriter {
    let mut writer = BodyWriter::nested(location);
    writer.text("origin", evidence.origin().as_str());
    writer
}

pub(crate) fn read_source(
    reader: &mut BodyReader,
    name: &str,
) -> HistoryResult<Option<SourceEvidence>> {
    let Some(mut source) = reader.optional_nested(name)? else {
        return Ok(None);
    };
    let origin_text = source.text("origin")?;
    let origin = HistoryName::new(source.member_location("origin"), origin_text)?;
    source.finish()?;
    Ok(Some(SourceEvidence::new(origin)))
}

/// Whether `ids` are strictly ascending, which is the canonical spelling of a
/// persisted set: sorted, and duplicate-free because a repeated element carries
/// no additional semantic content.
///
/// This is the one implementation of that check. Authoring sorts first and then
/// asks it; reading asks it of the bytes as they arrived, so a forged
/// non-canonical array fails closed instead of being quietly reordered.
pub(crate) fn strictly_ascending<T: Ord>(ids: &[T]) -> bool {
    ids.windows(2).all(|pair| pair[0] < pair[1])
}

/// The canonical order of an authored set. Duplicates survive this call and are
/// caught by [`strictly_ascending`], so authoring never silently absorbs one.
pub(crate) fn canonical_order<T: Ord>(mut ids: Vec<T>) -> Vec<T> {
    ids.sort_unstable();
    ids
}

/// Parses one member whose textual spelling belongs to another crate's type,
/// reporting that type's own rejection at this member.
pub(crate) fn parse_member<T>(reader: &BodyReader, name: &str, text: &str) -> HistoryResult<T>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    text.parse().map_err(|error: T::Err| {
        reader.fault(
            name,
            HistoryErrorKind::MalformedMemberValue(error.to_string()),
        )
    })
}

/// Reads one typed history identity from its canonical `kind:uuid` rendering.
pub(crate) fn read_identity<T: HistoryIdentity>(
    reader: &BodyReader,
    name: &str,
    text: &str,
) -> HistoryResult<T> {
    let id: RecordId = parse_member(reader, name, text)?;
    T::adopt(reader.member_location(name), id)
}

/// Reads a content digest and checks it was taken in the domain this field
/// names.
pub(crate) fn read_digest(
    reader: &BodyReader,
    name: &str,
    text: &str,
    expected: DigestDomain,
) -> HistoryResult<ContentDigest> {
    let digest: ContentDigest = parse_member(reader, name, text)?;
    if digest.domain() == expected {
        Ok(digest)
    } else {
        Err(reader.fault(
            name,
            HistoryErrorKind::DigestDomainMismatch {
                expected,
                found: digest.domain(),
            },
        ))
    }
}

/// Reads the normalization surface version a revision's normalized digests were
/// taken under.
pub(crate) fn read_schema_version(
    reader: &BodyReader,
    name: &str,
    text: &str,
) -> HistoryResult<SchemaVersion> {
    SchemaVersion::new(text).map_err(|error| {
        reader.fault(
            name,
            HistoryErrorKind::MalformedMemberValue(error.to_string()),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_fixture::{authority, identity_at, rich_authority, uuid_at};
    use giwri_definition::{CLOCK_QUALITIES, INTERFACES, PRINCIPAL_KINDS, SELECTION_SOURCES};
    use giwri_domain::RecordId;
    use giwri_domain::{ClockQuality, ObservationTimestamp, PrincipalKind};

    fn read(bytes: &[u8]) -> HistoryResult<BodyReader> {
        BodyReader::body("grimoire:one", bytes)
    }

    fn reason_of(bytes: &[u8]) -> HistoryErrorKind {
        read(bytes)
            .expect_err("the reader rejects these bytes")
            .kind()
            .clone()
    }

    /// A body whose members are followed by the layout marker, for reader cases.
    fn marked(members: &str) -> Vec<u8> {
        format!("{{{members}\"schema\":1}}").into_bytes()
    }

    #[test]
    fn a_written_body_reads_back_member_for_member() {
        let mut writer = BodyWriter::body("grimoire:one");
        writer.text("name", "ci-pipeline");
        writer.optional_text("note", Some("copied from \"elsewhere\\here\"".to_owned()));
        writer.optional_text("absent", None);
        writer.list("parents", ["one".to_owned(), "two".to_owned()]);
        writer.adopt(
            "utc_ms",
            CanonicalJson::exact_integer(-1_000).expect("an exact JCS number"),
        );
        let mut inner = BodyWriter::nested("grimoire:one:inner");
        inner.text("deep", "value");
        writer.nest("inner", inner);
        writer.optional_nest("missing", None);
        let bytes = writer.finish().expect("the body encodes");

        let mut reader = read(&bytes).expect("the written bytes read back");
        assert_eq!(reader.text("name").expect("name"), "ci-pipeline");
        assert_eq!(
            reader.optional_text("note").expect("note"),
            Some("copied from \"elsewhere\\here\"".to_owned())
        );
        assert_eq!(reader.optional_text("absent").expect("absent"), None);
        assert_eq!(
            reader.list("parents").expect("parents"),
            vec!["one".to_owned(), "two".to_owned()]
        );
        assert_eq!(reader.integer("utc_ms").expect("utc_ms"), -1_000);
        let mut inner = reader.nested("inner").expect("inner");
        assert_eq!(inner.text("deep").expect("deep"), "value");
        inner.finish().expect("every inner member was claimed");
        assert!(reader.optional_nested("missing").expect("absent").is_none());
        reader.finish().expect("every member was claimed");
    }

    #[test]
    fn canonical_bytes_sort_members_and_carry_the_layout_marker() {
        let mut writer = BodyWriter::body("grimoire:one");
        writer.text("zeta", "1");
        writer.text("alpha", "2");

        assert_eq!(
            writer.finish().expect("encodes"),
            br#"{"alpha":"2","schema":1,"zeta":"1"}"#.to_vec()
        );
    }

    #[test]
    fn a_reading_the_layout_cannot_number_is_refused_before_anything_is_written() {
        let unencodable = |utc_ms| {
            AuthorityContext::new(
                ObservationTimestamp::new(utc_ms, ClockQuality::Unknown),
                authority().principal().clone(),
                authority().invocation().clone(),
                authority().project(),
            )
        };

        let mut writer = BodyWriter::body("grimoire:one");
        writer.authority("authority", &unencodable(i64::MAX));
        let refused = writer.finish().expect_err("2^63-1 has no exact JCS number");
        assert_eq!(
            refused.location(),
            "grimoire:one:authority:timestamp:utc_ms"
        );
        assert_eq!(
            refused.kind(),
            &HistoryErrorKind::UnencodableTimestamp(i64::MAX)
        );

        // The first fault is the one reported, and a later good member does not
        // clear it.
        let mut writer = BodyWriter::body("grimoire:one");
        writer.authority("first", &unencodable(i64::MAX));
        writer.authority("second", &unencodable(i64::MIN));
        writer.text("later", "fine");
        let refused = writer.finish().expect_err("still refused");
        assert_eq!(refused.location(), "grimoire:one:first:timestamp:utc_ms");
        assert_eq!(
            refused.kind(),
            &HistoryErrorKind::UnencodableTimestamp(i64::MAX)
        );

        // A fault inside a nested object propagates to the record that nests it.
        let mut outer = BodyWriter::body("grimoire:one");
        let mut inner = BodyWriter::nested("grimoire:one:inner");
        inner.authority("authority", &unencodable(i64::MIN));
        outer.nest("inner", inner);
        assert_eq!(
            outer.finish().expect_err("refused").location(),
            "grimoire:one:inner:authority:timestamp:utc_ms"
        );

        // An encodable envelope writes the member and leaves no fault behind.
        let mut writer = BodyWriter::body("grimoire:one");
        writer.authority("authority", &authority());
        assert!(
            String::from_utf8(writer.finish().expect("encodes"))
                .expect("UTF-8")
                .contains(r#""authority":{"#)
        );
    }

    #[test]
    fn the_layout_marker_is_checked_before_any_member_is_read() {
        assert_eq!(
            reason_of(br#"{"id":"grimoire:x"}"#),
            HistoryErrorKind::MissingRecordMember,
            "a body with no layout marker is not a body"
        );
        let wrong = read(br#"{"schema":2}"#).expect_err("a future layout is not this one");
        assert_eq!(wrong.location(), "grimoire:one:schema");
        assert_eq!(wrong.code(), "malformed_member_value");
        assert!(wrong.to_string().contains("layout version 2"));
    }

    #[test]
    fn an_unclaimed_member_is_rejected_when_the_object_closes() {
        let mut reader = read(&marked(r#""mood":"grim","name":"ci","#)).expect("reads");
        assert_eq!(reader.text("name").expect("name"), "ci");

        let error = reader.finish().expect_err("'mood' was never claimed");
        assert_eq!(error.location(), "grimoire:one:mood");
        assert_eq!(
            error.kind(),
            &HistoryErrorKind::UnknownRecordMember("mood".to_owned())
        );
    }

    #[test]
    fn a_missing_member_names_itself() {
        let mut reader = read(&marked("")).expect("reads");
        for missing in [
            reader.text("name").expect_err("absent"),
            reader.list("parents").expect_err("absent"),
            reader.integer("count").expect_err("absent"),
            reader.nested("authority").expect_err("absent"),
        ] {
            assert_eq!(missing.kind(), &HistoryErrorKind::MissingRecordMember);
        }
        assert_eq!(
            reader.text("name").expect_err("absent").location(),
            "grimoire:one:name"
        );
    }

    #[test]
    fn a_member_of_the_wrong_shape_names_both_shapes() {
        let body = marked(r#""count":{},"name":["ci"],"nest":7,"parents":"one","#);
        let mut reader = read(&body).expect("reads");

        let cases = [
            (
                reader.text("name").expect_err("an array is not a string"),
                "a string",
                "an array of strings",
            ),
            (
                reader
                    .list("parents")
                    .expect_err("a string is not an array"),
                "an array of strings",
                "a string",
            ),
            (
                reader
                    .integer("count")
                    .expect_err("an object is not a number"),
                "a whole number",
                "an object",
            ),
            (
                reader
                    .nested("nest")
                    .expect_err("a number is not an object"),
                "an object",
                "a whole number",
            ),
        ];
        for (error, expected, found) in cases {
            assert_eq!(
                error.kind(),
                &HistoryErrorKind::UnexpectedMemberShape { expected, found }
            );
        }
    }

    #[test]
    fn every_malformed_shape_is_reported_with_its_reason() {
        // A `\u` escape is well-formed JSON and is not a shape a history body
        // can produce, so the reader treats it as corruption.
        let unsupported_escape: &[u8] = b"{\"name\":\"a\\u0041b\"}";
        let cases: [(&[u8], &str); 19] = [
            (br#"{"p":[7]}"#, "expected '\"'"),
            (b"[]", "expected '{'"),
            (b"{\"name\"}", "expected ':'"),
            (
                br#"{"name":"a" "other":"b"}"#,
                "expected ',' or '}' after a member",
            ),
            (
                br#"{"name":true}"#,
                "expected a string, a whole number, an array of strings, or an object",
            ),
            (
                br#"{"p":["a" "b"]}"#,
                "expected ',' or ']' after an array entry",
            ),
            (br#"{"name":"a"#, "the record ends inside a string"),
            (b"{\"name\":\"a\\", "the record ends inside an escape"),
            (
                unsupported_escape,
                "unsupported escape '\\u'; a record body carries no control character beyond tab and newline",
            ),
            (
                br#"{"name":"a"} "#,
                "the record carries bytes after its closing brace",
            ),
            (b"{7:\"a\"}", "expected '\"'"),
            (br#"{"n":-}"#, "expected the digits of a whole number"),
            (br#"{"n":01}"#, "a whole number carries no leading zero"),
            (br#"{"n":1.5}"#, "a record body carries whole numbers only"),
            (
                br#"{"n":99999999999999999999}"#,
                "the number does not fit a 64-bit whole number",
            ),
            // `-0` is a second spelling of zero the canonical encoder never
            // emits, so it is corruption rather than a value to read.
            (br#"{"n":-0}"#, "a record body carries no negative zero"),
            // A raw tab inside a string is a control character the encoder
            // escapes; accepting it would admit a non-canonical body spelling.
            (
                b"{\"name\":\"a\tb\"}",
                "a record body carries no raw control character (U+0009); the canonical \
                 encoder escapes it",
            ),
            // And a raw newline, the other control character the escape path
            // decodes but the scanner must not accept unescaped.
            (
                b"{\"name\":\"a\nb\"}",
                "a record body carries no raw control character (U+000A); the canonical \
                 encoder escapes it",
            ),
            // The low bound of the class, so the whole U+0000..=U+001F range
            // is pinned rather than only the two the escape path names.
            (
                b"{\"name\":\"a\x00b\"}",
                "a record body carries no raw control character (U+0000); the canonical \
                 encoder escapes it",
            ),
        ];

        for (bytes, reason) in cases {
            let rendered = String::from_utf8_lossy(bytes).into_owned();
            assert_eq!(
                reason_of(bytes),
                HistoryErrorKind::MalformedRecordBytes(reason.to_owned()),
                "for {rendered}"
            );
        }
    }

    #[test]
    fn structurally_valid_but_empty_shapes_still_read() {
        let mut reader = read(&marked(r#""inner":{},"parents":[],"#)).expect("reads");
        assert_eq!(
            reader.list("parents").expect("parents"),
            Vec::<String>::new()
        );
        reader
            .nested("inner")
            .expect("inner")
            .finish()
            .expect("nothing to claim");
        reader.finish().expect("claimed");

        let empty = BodyReader::body("grimoire:one", b"{}").expect_err("no layout marker");
        assert_eq!(empty.kind(), &HistoryErrorKind::MissingRecordMember);
    }

    #[test]
    fn a_repeated_member_is_rejected_while_reading() {
        let error = read(br#"{"name":"a","name":"b","schema":1}"#).expect_err("repeats 'name'");
        assert_eq!(error.location(), "grimoire:one:name");
        assert_eq!(
            error.kind(),
            &HistoryErrorKind::DuplicateRecordMember("name".to_owned())
        );
    }

    /// RFC 8785 fixes member order, so a reordering of the same members is a
    /// second byte spelling of one body and must not decode.
    #[test]
    fn members_out_of_canonical_order_are_rejected_while_reading() {
        // Top-level members ascend strictly.
        assert_eq!(
            reason_of(br#"{"name":"a","alpha":"b","schema":1}"#),
            HistoryErrorKind::MalformedRecordBytes(
                "the member 'alpha' is not in canonical RFC 8785 member order".to_owned()
            )
        );
        // A nested object meets the same rule.
        assert_eq!(
            reason_of(br#"{"inner":{"b":"x","a":"y"},"schema":1}"#),
            HistoryErrorKind::MalformedRecordBytes(
                "the member 'a' is not in canonical RFC 8785 member order".to_owned()
            )
        );
        // A canonically ordered body still reads.
        read(&marked(r#""alpha":"b","name":"a","#)).expect("canonical order reads");
    }

    /// JCS sorts member names by UTF-16 code units of the unescaped name,
    /// which differs from byte order for supplementary-plane characters:
    /// U+10000 encodes as UTF-16 0xD800 0xDC00 and sorts before U+FF61
    /// (0xFF61), although its UTF-8 bytes sort after. Record member names are
    /// the fixed ASCII vocabulary, so the divergence is pinned at the scanner.
    #[test]
    fn member_order_is_utf16_code_unit_order_not_byte_order() {
        let canonical = "{\"schema\":1,\"\u{10000}\":\"a\",\"\u{FF61}\":\"b\"}";
        BodyReader::body("grimoire:one", canonical.as_bytes())
            .expect("canonical UTF-16 member order reads");

        let byte_ordered = "{\"schema\":1,\"\u{FF61}\":\"b\",\"\u{10000}\":\"a\"}";
        let refused = BodyReader::body("grimoire:one", byte_ordered.as_bytes())
            .expect_err("UTF-8 byte order is not the canonical member order");
        assert_eq!(
            refused.kind(),
            &HistoryErrorKind::MalformedRecordBytes(
                "the member '\u{10000}' is not in canonical RFC 8785 member order".to_owned()
            )
        );
    }

    #[test]
    fn record_bytes_must_be_utf8() {
        assert_eq!(
            reason_of(&[b'{', 0xff, b'}']),
            HistoryErrorKind::MalformedRecordBytes("the bytes are not valid UTF-8".to_owned())
        );
    }

    #[test]
    fn the_four_escapes_a_body_can_carry_survive_a_round_trip() {
        let text = "quote \" backslash \\ tab \t newline \n and \u{16a6}";
        let mut writer = BodyWriter::body("grimoire:one");
        writer.text("message", text);
        let bytes = writer.finish().expect("encodes");
        let rendered = String::from_utf8(bytes.clone()).expect("UTF-8");
        for escape in ["\\\"", "\\\\", "\\t", "\\n"] {
            assert!(rendered.contains(escape), "{rendered}");
        }

        let mut reader = read(&bytes).expect("reads");
        assert_eq!(reader.text("message").expect("message"), text);
        reader.finish().expect("claimed");
    }

    #[test]
    fn a_history_name_refuses_everything_that_would_need_another_escape() {
        let recordable = HistoryName::new("fixture", "stable").expect("recordable");
        assert_eq!(recordable.as_str(), "stable");
        assert_eq!(recordable.to_string(), "stable");

        for (text, reason) in [
            ("", "it must not be empty"),
            (" stable", "it must not be padded with whitespace"),
            ("stable ", "it must not be padded with whitespace"),
            ("sta\u{7}ble", "it must not carry a control character"),
            ("sta\rble", "it must not carry a control character"),
        ] {
            let refused = HistoryName::new("fixture", text).expect_err("not recordable");
            assert_eq!(refused.location(), "fixture");
            assert_eq!(
                refused.kind(),
                &HistoryErrorKind::MalformedName(reason.to_owned()),
                "for {text:?}"
            );
        }
    }

    #[test]
    fn a_typed_identity_refuses_another_family_and_orders_by_its_uuid() {
        let grimoire = identity_at::<GrimoireId>(1);
        assert_eq!(
            grimoire.to_string(),
            format!("grimoire:{}", uuid_at(1)),
            "an identity renders as its family and UUID"
        );
        assert_eq!(GrimoireId::KIND, RecordKind::Grimoire);
        assert_eq!(grimoire.as_record_id().kind(), RecordKind::Grimoire);
        assert_ne!(GrimoireId::generate(), GrimoireId::generate());

        let mismatched = GrimoireId::adopt(
            "somewhere",
            RecordId::new(RecordKind::Bloodline, uuid_at(1)).expect("a version 7 UUID"),
        )
        .expect_err("a Bloodline identity is not a Grimoire identity");
        assert_eq!(mismatched.location(), "somewhere");
        assert_eq!(
            mismatched.kind(),
            &HistoryErrorKind::RecordKindMismatch {
                expected: RecordKind::Grimoire,
                found: RecordKind::Bloodline,
            }
        );

        // Ordering is exactly the order the canonical rendering sorts in.
        let mut ids = [
            identity_at::<BloodlineAdvanceId>(3),
            identity_at::<BloodlineAdvanceId>(1),
            identity_at::<BloodlineAdvanceId>(2),
        ];
        ids.sort_unstable();
        let rendered: Vec<String> = ids.iter().map(ToString::to_string).collect();
        let mut lexicographic = rendered.clone();
        lexicographic.sort();
        assert_eq!(rendered, lexicographic);
        assert!(ids[0] < ids[1]);
        assert_eq!(ids[0].partial_cmp(&ids[1]), Some(std::cmp::Ordering::Less));
        assert!(format!("{grimoire:?}").contains("GrimoireId"));
    }

    #[test]
    fn a_persisted_set_is_recognized_by_one_check() {
        assert!(strictly_ascending::<u8>(&[]));
        assert!(strictly_ascending(&[1_u8]));
        assert!(strictly_ascending(&[1_u8, 2, 3]));
        assert!(!strictly_ascending(&[1_u8, 1]));
        assert!(!strictly_ascending(&[2_u8, 1]));
        assert_eq!(canonical_order(vec![3_u8, 1, 2]), vec![1, 2, 3]);
        assert_eq!(
            canonical_order(vec![1_u8, 1]),
            vec![1, 1],
            "sorting never absorbs a duplicate; the check refuses it"
        );
    }

    /// The persisted keyword vocabulary must be the vocabulary the `giwri-domain`
    /// types already serialize as, or copied observations would stop converging
    /// across the two spellings.
    #[test]
    fn every_keyword_table_matches_the_core_types_own_spelling() {
        fn pinned<T: Copy + PartialEq + serde::Serialize + std::fmt::Debug>(
            table: &[(T, &'static str)],
        ) {
            for (value, name) in table {
                assert_eq!(
                    serde_json::to_string(value).expect("the core type serializes"),
                    format!("\"{name}\""),
                    "for {value:?}"
                );
                assert_eq!(keyword(table, *value), *name);
            }
        }

        pinned(&CLOCK_QUALITIES);
        pinned(&PRINCIPAL_KINDS);
        pinned(&SELECTION_SOURCES);
        pinned(&ASSURANCES);
        pinned(&INTERFACES);

        assert_eq!(
            CLOCK_QUALITIES.len() + PRINCIPAL_KINDS.len() + SELECTION_SOURCES.len(),
            11,
            "every variant of each enumeration is listed"
        );
        assert_eq!(
            keyword::<ClockQuality>(&[], ClockQuality::Unknown),
            "",
            "only a table missing its variant can miss, which none of them is"
        );
    }

    #[test]
    fn an_unknown_keyword_is_refused_rather_than_guessed() {
        let reader = read(&marked("")).expect("reads");
        let refused = from_keyword(&reader, "clock", &CLOCK_QUALITIES, "sundial")
            .expect_err("no such clock quality");
        assert_eq!(refused.location(), "grimoire:one:clock");
        assert_eq!(refused.code(), "malformed_member_value");
        assert!(
            refused
                .to_string()
                .contains("'sundial' names no known keyword")
        );
    }

    fn enveloped(authority: &AuthorityContext) -> String {
        let mut writer = BodyWriter::body("grimoire:one");
        writer.authority("authority", authority);
        String::from_utf8(writer.finish().expect("encodes")).expect("UTF-8")
    }

    /// A body written before the project attribution existed carries no
    /// `project` member, and the required member's own absence is what refuses
    /// it. No version constant moved to make that happen: the refusal is the
    /// reader's, and it names the member that is missing.
    #[test]
    fn an_envelope_written_before_the_attribution_is_refused_by_the_missing_member() {
        let authority = authority();
        let good = enveloped(&authority);
        let before = good.replace(&format!(r#""project":"{}","#, authority.project()), "");
        assert_ne!(before, good, "the case rewrites something");

        let mut reader = read(before.as_bytes()).expect("still well-formed JSON");
        let refused = read_authority(&mut reader, "authority")
            .expect_err("an unattributed body is not read as an attributed one");
        assert_eq!(refused.code(), "missing_record_member");
        assert!(
            refused.location().ends_with(":project"),
            "the refusal names the missing member: {}",
            refused.location()
        );

        // And a `project` that is not a project identity is refused too, rather
        // than adopted as whatever text the body happened to carry.
        let malformed = good.replace(&authority.project().to_string(), "not-a-uuid");
        let mut reader = read(malformed.as_bytes()).expect("still well-formed JSON");
        assert_eq!(
            read_authority(&mut reader, "authority")
                .expect_err("a project identity is parsed, not adopted")
                .code(),
            "malformed_member_value"
        );
    }

    /// The one canonical reader reads every cause the one canonical encoder
    /// writes — the boundary cause included, which no history record produces
    /// but every reader of an envelope must be able to read.
    #[test]
    fn an_authority_envelope_survives_a_round_trip_in_every_shape() {
        let continuation = giwri_domain::ExecutionContinuationId::generate();
        let activation = giwri_domain::ActivationId::generate();
        let boundary = AuthorityContext::new(
            ObservationTimestamp::new(7, ClockQuality::Unsynchronized),
            authority().principal().clone(),
            giwri_domain::InvocationCause::Boundary {
                continuation,
                activation,
            },
            authority().project(),
        );
        let bytes = enveloped(&boundary).into_bytes();
        let mut reader = read(&bytes).expect("reads");
        assert_eq!(
            read_authority(&mut reader, "authority").expect("decodes"),
            boundary
        );
        reader.finish().expect("claimed");

        // Each identity the boundary cause names is read strictly, and an
        // absent one is a missing member rather than a defaulted identity.
        let text = String::from_utf8(bytes).expect("UTF-8");
        let cases = [
            (continuation.to_string(), "not-a-uuid".to_owned()),
            (activation.to_string(), "not-a-uuid".to_owned()),
            (
                format!(r#","continuation":"{continuation}""#),
                String::new(),
            ),
        ];
        for (from, to) in cases {
            let corrupted = text.replace(&from, &to);
            assert_ne!(corrupted, text, "the case rewrites something: {from}");
            let mut reader = read(corrupted.as_bytes()).expect("still well-formed JSON");
            assert!(
                read_authority(&mut reader, "authority").is_err(),
                "'{to}' is not read generously"
            );
        }
    }

    /// An authorship envelope's principal reference is read by this crate's
    /// own reader, and it refuses a stable identity that is not one.
    #[test]
    fn an_authorship_principal_with_an_unreadable_identity_is_refused() {
        let mut writer = BodyWriter::body("grimoire:one");
        writer.nest(
            "authorship",
            write_authorship(
                "grimoire:one:authorship",
                &AuthorshipEvidence::new(
                    PrincipalRef::new(
                        PrincipalKind::Human,
                        Some(giwri_domain::PrincipalId::new("H7").expect("canonical")),
                        None,
                    ),
                    Assurance::Asserted,
                ),
            ),
        );
        let encoded = String::from_utf8(writer.finish().expect("encodes")).expect("UTF-8");
        let corrupted = encoded.replace(r#""stable_id":"H7""#, r#""stable_id":" H7""#);
        assert_ne!(corrupted, encoded);

        let mut reader = read(corrupted.as_bytes()).expect("still well-formed JSON");
        let refused = read_authorship(&mut reader, "authorship")
            .expect_err("a padded identity is not a canonical one");
        assert_eq!(refused.code(), "malformed_member_value");
    }

    #[test]
    fn an_authority_envelope_survives_a_round_trip_in_both_its_shapes() {
        for envelope in [authority(), rich_authority()] {
            let bytes = enveloped(&envelope).into_bytes();
            let mut reader = read(&bytes).expect("reads");
            let decoded = read_authority(&mut reader, "authority").expect("decodes");
            reader.finish().expect("claimed");
            assert_eq!(decoded, envelope);
        }
    }

    #[test]
    fn the_narrow_authority_envelope_omits_its_absent_dimensions() {
        let rendered = enveloped(&authority());
        assert!(!rendered.contains("executor"), "{rendered}");
        assert!(!rendered.contains("message"), "{rendered}");
        assert!(rendered.contains(r#""cause":"direct""#));
        assert!(rendered.contains(r#""utc_ms":1724700000000"#));

        let rich = enveloped(&rich_authority());
        assert!(rich.contains("executor"), "{rich}");
        assert!(rich.contains(r#""cause":"workflow""#), "{rich}");
        assert!(rich.contains(r#""utc_ms":-1000"#), "{rich}");
    }

    #[test]
    fn every_malformed_authority_envelope_is_refused_at_the_member_that_failed() {
        let rich = enveloped(&rich_authority());
        let narrow = enveloped(&authority());

        let cases: [(&str, &str, &str, &str); 10] = [
            (
                &rich,
                r#""cause":"workflow""#,
                r#""cause":"cron""#,
                "malformed_member_value",
            ),
            (
                &rich,
                r#""clock":"unknown""#,
                r#""clock":"sundial""#,
                "malformed_member_value",
            ),
            (
                &rich,
                r#""kind":"agent""#,
                r#""kind":"tool""#,
                "malformed_member_value",
            ),
            (
                &rich,
                r#""selection_source":"invocation_override""#,
                r#""selection_source":"vibes""#,
                "malformed_member_value",
            ),
            (
                &rich,
                r#""assurance":"authenticated""#,
                r#""assurance":"probably""#,
                "malformed_member_value",
            ),
            (
                &rich,
                r#""utc_ms":-1000"#,
                r#""spurious":"x","utc_ms":-1000"#,
                "unknown_record_member",
            ),
            (
                &rich,
                r#""message":"before"#,
                r#""message":"#,
                "malformed_record_bytes",
            ),
            (
                &narrow,
                r#","interface":"cli""#,
                "",
                "missing_record_member",
            ),
            (
                &narrow,
                r#""stable_id":"H7""#,
                r#""stable_id":" H7""#,
                "malformed_member_value",
            ),
            (
                &narrow,
                r#""cause":"direct""#,
                r#""cause":"workflow""#,
                "missing_record_member",
            ),
        ];
        for (good, from, to, code) in cases {
            let corrupted = good.replace(from, to);
            assert_ne!(corrupted, *good, "the case rewrites something: {from}");
            let refused = match read(corrupted.as_bytes()) {
                Ok(mut reader) => read_authority(&mut reader, "authority")
                    .expect_err("the envelope no longer reads"),
                Err(malformed) => malformed,
            };
            assert_eq!(refused.code(), code, "for {from}");
        }

        // Every identity and the annotation each have their own refusal.
        let mut bad_values: Vec<(String, &str)> = Vec::new();
        for index in [0x9001_u64, 0x9002, 0x9003, 0x9004] {
            bad_values.push((
                rich.replace(&uuid_at(index).to_string(), "not-a-uuid"),
                "malformed_member_value",
            ));
        }
        bad_values.push((
            rich.replace(
                r#""message":"before the\tdependency\nupgrade""#,
                r#""message":"""#,
            ),
            "malformed_member_value",
        ));
        for (bad, code) in bad_values {
            let mut reader = read(bad.as_bytes()).expect("still well-formed JSON");
            assert_eq!(
                read_authority(&mut reader, "authority")
                    .expect_err("an identity no longer reads")
                    .code(),
                code
            );
        }
    }

    #[test]
    fn a_digest_from_another_identity_domain_is_refused() {
        let reader = read(&marked("")).expect("reads");
        let right = ContentDigest::compute(DigestDomain::DefinitionText, b"text");
        assert_eq!(
            read_digest(
                &reader,
                "document_snapshot",
                &right.to_string(),
                DigestDomain::DefinitionText
            )
            .expect("the domain matches"),
            right
        );

        let wrong = ContentDigest::compute(DigestDomain::Tree, b"text");
        let refused = read_digest(
            &reader,
            "document_snapshot",
            &wrong.to_string(),
            DigestDomain::DefinitionText,
        )
        .expect_err("a tree digest is not a definition-text digest");
        assert_eq!(
            refused.kind(),
            &HistoryErrorKind::DigestDomainMismatch {
                expected: DigestDomain::DefinitionText,
                found: DigestDomain::Tree,
            }
        );
        assert_eq!(refused.location(), "grimoire:one:document_snapshot");

        assert_eq!(
            read_digest(&reader, "d", "not-a-digest", DigestDomain::Tree)
                .expect_err("not a digest at all")
                .code(),
            "malformed_member_value"
        );
    }

    #[test]
    fn a_schema_version_is_read_through_the_surfaces_own_spelling() {
        let reader = read(&marked("")).expect("reads");
        assert_eq!(
            read_schema_version(&reader, "normalization_schema", "0.1.0")
                .expect("well-formed")
                .to_string(),
            "0.1.0"
        );
        assert_eq!(
            read_schema_version(&reader, "normalization_schema", "0.1")
                .expect_err("not three components")
                .code(),
            "malformed_member_value"
        );
    }

    #[test]
    fn an_identity_member_is_read_through_one_rule() {
        let reader = read(&marked("")).expect("reads");
        let id = identity_at::<BloodlineId>(4);
        assert_eq!(
            read_identity::<BloodlineId>(&reader, "bloodline", &id.to_string()).expect("reads"),
            id
        );
        assert_eq!(
            read_identity::<BloodlineId>(&reader, "bloodline", "grimoire:not-a-uuid")
                .expect_err("not a record identity")
                .code(),
            "malformed_member_value"
        );
        let mismatched = read_identity::<BloodlineId>(
            &reader,
            "bloodline",
            &identity_at::<GrimoireId>(4).to_string(),
        )
        .expect_err("a Grimoire identity is not a Bloodline identity");
        assert_eq!(mismatched.location(), "grimoire:one:bloodline");
        assert_eq!(mismatched.code(), "record_kind_mismatch");
    }

    #[test]
    fn authorship_and_source_evidence_stay_separate_optional_dimensions() {
        let evidence = crate::history_fixture::authorship();
        let origin = crate::history_fixture::source();
        let mut writer = BodyWriter::body("grimoire:one");
        writer.nest(
            "authorship",
            write_authorship("grimoire:one:authorship", &evidence),
        );
        writer.nest("source", write_source("grimoire:one:source", &origin));
        let bytes = writer.finish().expect("encodes");

        let mut reader = read(&bytes).expect("reads");
        let read_back = read_authorship(&mut reader, "authorship").expect("decodes");
        assert_eq!(read_back.as_ref(), Some(&evidence));
        assert_eq!(
            read_back.expect("present").assurance(),
            Assurance::Authenticated
        );
        assert_eq!(evidence.author().kind(), PrincipalKind::Agent);
        let read_origin = read_source(&mut reader, "source")
            .expect("decodes")
            .expect("present");
        assert_eq!(read_origin, origin);
        assert_eq!(
            read_origin.origin().as_str(),
            "imported from an external archive"
        );
        reader.finish().expect("claimed");

        // Both are optional, and absence is absence rather than an empty value.
        let mut empty = read(&marked("")).expect("reads");
        assert_eq!(
            read_authorship(&mut empty, "authorship").expect("absent"),
            None
        );
        assert_eq!(read_source(&mut empty, "source").expect("absent"), None);

        let mut bad = read(br#"{"schema":1,"source":{"origin":""}}"#).expect("reads");
        assert_eq!(
            read_source(&mut bad, "source")
                .expect_err("an empty origin is not recordable")
                .code(),
            "malformed_name"
        );
        let mut bad = read(&marked(
            r#""authorship":{"assurance":"maybe","author":{"kind":"agent"}},"#,
        ))
        .expect("reads");
        assert_eq!(
            read_authorship(&mut bad, "authorship")
                .expect_err("no such assurance")
                .code(),
            "malformed_member_value"
        );
    }
}
