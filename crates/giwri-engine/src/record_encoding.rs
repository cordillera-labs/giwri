//! The canonical body frame the pre-Waking dataflow records share.
//!
//! Two record families are written here — `ResolvedInputSet` and
//! `TerminalDisposition` — and both are ordinary
//! canonical CAS values under [`giwri_domain::CanonicalJson`], the one JCS
//! encoder in the workspace. This module adds nothing to that encoder: it
//! supplies the two shapes every body in this crate needs — a named member, and
//! a top-level object already carrying the layout schema marker — so the
//! modules above it state their own fields and nothing else.
//!
//! The marker is the *owning family's* layout version, not one number shared by
//! everything: families move independently, so a family that changes its body
//! shape names its own layout constant and every other family's recorded bytes
//! stay exactly as they were. Most families are still on the shared pre-Waking
//! layout [`body`] stamps; the Waking family, whose body carries the identity
//! its payload observed, names its own.
//!
//! It exists rather than being inlined into one of those modules because the
//! frame belongs to none of them in particular. It is deliberately tiny and
//! deliberately closed: a body's *content* is always written where that body's
//! meaning lives.
//!
//! # The read direction, and where it stops
//!
//! Restart reconstructs the execution frontier from recorded facts alone, so
//! record bodies are now read back as well as written. [`BodyReader`] is the
//! frame's read half: it opens a canonical body, refuses one whose layout
//! schema it does not recognize, and hands each owning module its own members
//! by name. It is not a second JSON scanner —
//! [`giwri_domain::CanonicalJson::parse`] remains the one place bytes
//! become a value, and the accessors below only ask that value what it holds.
//!
//! What a body *means* is still written where that meaning lives: every
//! `decode` sits beside the `to_canonical_bytes` it inverts, so a member can
//! never be written in one module and interpreted in another.

pub(crate) mod typed_references;

use giwri_domain::{
    ActivationId, ClockQuality, ContentDigest, DigestDomain, ExecutionContinuationId,
    ObservationTimestamp, RecordId, RecordKind,
};
use giwri_domain::{CANONICAL_RECORD_SCHEMA, CanonicalJson, CanonicalJsonError, EnvelopeReader};
use std::cell::RefCell;
use std::fmt;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// One named member of a canonical record body.
pub(crate) fn member(name: &str, value: CanonicalJson) -> (String, CanonicalJson) {
    (name.to_owned(), value)
}

/// A top-level record body: the caller's members plus the layout schema marker
/// every canonical GIWRI record carries.
///
/// Member names are literal record keys, so they are distinct by construction
/// and the fallible object constructor would have nothing to report.
pub(crate) fn body(members: Vec<(String, CanonicalJson)>) -> Vec<u8> {
    body_with_schema(CANONICAL_RECORD_SCHEMA, members)
}

/// A top-level record body whose owning family explicitly selects its layout.
pub(crate) fn body_with_schema(schema: i32, members: Vec<(String, CanonicalJson)>) -> Vec<u8> {
    let mut members = members;
    members.push(member("schema", CanonicalJson::integer(schema)));
    CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
}

/// Why a canonical record body could not be read back into a value.
///
/// Every variant names the member it could not read, because a recovery that
/// cannot say *which* fact it failed on has told an operator nothing. None of
/// them is repairable here: a body that does not decode is a body recovery must
/// refuse rather than interpret generously.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordDecodeError {
    /// The bytes are not one canonical JSON document.
    Malformed(String),
    /// The document is canonical JSON and is not a record body object.
    NotARecordBody,
    /// The body states a layout schema this build does not implement.
    UnsupportedSchema(i64),
    /// A member the family requires is not there.
    MissingMember(String),
    /// A member is there and is not the shape the family states.
    UnexpectedShape {
        /// The member that disagreed.
        member: String,
        /// The shape the family requires.
        expected: &'static str,
    },
    /// A member is there, is a string, and is not a value the family admits.
    UnreadableValue {
        /// The member that disagreed.
        member: String,
        /// What it said.
        value: String,
    },
    /// A member is there, is a string, is a value this build knows, and is a
    /// value this family never writes *here*.
    ///
    /// Distinct from [`Self::UnreadableValue`], which names a spelling nothing
    /// admits. This one names a spelling that is admitted elsewhere and is a
    /// contradiction in this body: a `Waking` recording a reuse *hit* would be
    /// an attempt that both ran and was substituted for, and reading it as
    /// either would be inventing history.
    ValueNotRecordedHere {
        /// The member that disagreed.
        member: String,
        /// The value it stated.
        value: String,
    },
    /// The body states a member the family that owns it never asked for.
    ///
    /// A decoder that discards what it does not recognize will read a record
    /// written by a later build as though the members it cannot see are not
    /// there, and answer confidently about a state it only partly understands.
    /// Recovery has to refuse instead, naming the member, so the record is
    /// read by a build that knows what it means or not at all.
    UnclaimedMember(String),
}

impl fmt::Display for RecordDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(detail) => {
                write!(f, "the record body is not canonical JSON: {detail}")
            }
            Self::NotARecordBody => f.write_str("the record body is not an object"),
            Self::UnsupportedSchema(schema) => {
                write!(f, "record layout schema {schema} is not implemented")
            }
            Self::MissingMember(member) => write!(f, "the record body states no '{member}'"),
            Self::UnexpectedShape { member, expected } => {
                write!(f, "'{member}' is not {expected}")
            }
            Self::UnreadableValue { member, value } => {
                write!(f, "'{member}' does not name anything: {value}")
            }
            Self::ValueNotRecordedHere { member, value } => write!(
                f,
                "'{member}' states '{value}', which this record family never records"
            ),
            Self::UnclaimedMember(member) => write!(
                f,
                "the record body states '{member}', which this build does not read"
            ),
        }
    }
}

impl std::error::Error for RecordDecodeError {}

impl From<CanonicalJsonError> for RecordDecodeError {
    fn from(value: CanonicalJsonError) -> Self {
        Self::Malformed(value.to_string())
    }
}

/// One canonical object's members, read by name, with a ledger of which of
/// them anything actually asked for.
///
/// Deliberately borrowed rather than owned: a body is decoded once, from bytes
/// that outlive the decode, and copying every nested object out of the parsed
/// value would be copying the record to read it.
///
/// # Why the ledger
///
/// A reader that answers only the questions it is asked cannot tell a record it
/// fully understands from one whose author wrote members this build has never
/// heard of. Both decode; the second decodes into a value that quietly omits
/// part of what the record says, and every answer downstream is then given with
/// a confidence the decode did not earn. So each reader marks the members it
/// hands out and, when the object it reads is finished with, refuses if
/// anything is left over — naming it, because *which* unknown member was found
/// is the whole of what an operator needs to know.
///
/// Nothing has to remember to do this. Every reader is handed to a closure by
/// [`Self::of_record`], [`Self::of_record_schema`], [`Self::object`], or
/// [`Self::item`], each of which checks the ledger as the closure returns, so
/// there is no way to obtain a reader that is not checked. The one exception is
/// [`EnvelopeReader::nested_object`], whose shape the trait fixes; that path
/// checks in [`EnvelopeReader::close`], which its every caller already calls.
pub(crate) struct BodyReader<'body> {
    members: &'body [(String, CanonicalJson)],
    /// One flag per member, in the members' own order.
    claimed: RefCell<Vec<bool>>,
}

impl<'body> BodyReader<'body> {
    /// Reads a top-level record body, refusing an unrecognized layout schema.
    ///
    /// The reader lives only for `read`, and every member it states must have
    /// been asked for by the time `read` returns.
    pub(crate) fn of_record<T>(
        body: &'body CanonicalJson,
        read: impl FnOnce(&mut Self) -> Result<T, RecordDecodeError>,
    ) -> Result<T, RecordDecodeError> {
        Self::of_record_schema(body, CANONICAL_RECORD_SCHEMA, read)
    }

    /// Reads a record body for the layout schema its owning family defines.
    pub(crate) fn of_record_schema<T>(
        body: &'body CanonicalJson,
        expected_schema: i32,
        read: impl FnOnce(&mut Self) -> Result<T, RecordDecodeError>,
    ) -> Result<T, RecordDecodeError> {
        let mut reader = Self::open_checked(body, expected_schema)?;
        let value = read(&mut reader)?;
        reader.close()?;
        Ok(value)
    }

    /// Reads a *projection* of a record body: a deliberate subset of members,
    /// with no unclaimed-member refusal.
    ///
    /// The closed-body law lives on each family's **full** decoder — the one
    /// implementation that states every member the family admits and refuses
    /// one it does not (`close`). A Facts/Evidence projection reads an
    /// already-admitted body for the few members its caller routes on, and the
    /// members it deliberately leaves unread are the full decoder's to police,
    /// not evidence that "this build does not read" them. A projection still
    /// checks the layout schema and still refuses a missing or misshapen
    /// member it *does* ask for.
    pub(crate) fn of_record_projection<T>(
        body: &'body CanonicalJson,
        read: impl FnOnce(&mut Self) -> Result<T, RecordDecodeError>,
    ) -> Result<T, RecordDecodeError> {
        Self::of_record_projection_schema(body, CANONICAL_RECORD_SCHEMA, read)
    }

    /// Reads a projection of a family-versioned body without requiring a
    /// complete-member close.
    pub(crate) fn of_record_projection_schema<T>(
        body: &'body CanonicalJson,
        expected_schema: i32,
        read: impl FnOnce(&mut Self) -> Result<T, RecordDecodeError>,
    ) -> Result<T, RecordDecodeError> {
        read(&mut Self::open_checked(body, expected_schema)?)
    }

    /// A reader over a record body that states `expected_schema`, with its
    /// schema member already claimed.
    fn open_checked(
        body: &'body CanonicalJson,
        expected_schema: i32,
    ) -> Result<Self, RecordDecodeError> {
        let reader = Self::new(body.members().ok_or(RecordDecodeError::NotARecordBody)?);
        let schema = reader.integral("schema")?;
        if schema != i64::from(expected_schema) {
            return Err(RecordDecodeError::UnsupportedSchema(schema));
        }
        Ok(reader)
    }

    fn new(members: &'body [(String, CanonicalJson)]) -> Self {
        Self {
            claimed: RefCell::new(vec![false; members.len()]),
            members,
        }
    }

    /// Opens a nested object member's own members.
    fn of_object(member: &str, value: &'body CanonicalJson) -> Result<Self, RecordDecodeError> {
        Ok(Self::new(value.members().ok_or_else(|| {
            RecordDecodeError::UnexpectedShape {
                member: member.to_owned(),
                expected: "an object",
            }
        })?))
    }

    /// Refuses when this object states a member nothing asked for.
    ///
    /// The first unclaimed member in canonical order is named, so a body with
    /// several is reported the same deterministic way twice running.
    fn close(self) -> Result<(), RecordDecodeError> {
        let claimed = self.claimed.borrow();
        for (index, (name, _)) in self.members.iter().enumerate() {
            if !claimed[index] {
                return Err(RecordDecodeError::UnclaimedMember(name.clone()));
            }
        }
        Ok(())
    }

    /// Finds `member`, marking it asked for.
    fn claim(&self, member: &str) -> Option<&'body CanonicalJson> {
        let index = self.members.iter().position(|(name, _)| name == member)?;
        self.claimed.borrow_mut()[index] = true;
        Some(&self.members[index].1)
    }

    fn required(&self, member: &str) -> Result<&'body CanonicalJson, RecordDecodeError> {
        self.claim(member)
            .ok_or_else(|| RecordDecodeError::MissingMember(member.to_owned()))
    }

    /// The whole value this member is, for a family whose own decoder knows
    /// what shape to read it as.
    pub(crate) fn required_member(
        &self,
        member: &str,
    ) -> Result<&'body CanonicalJson, RecordDecodeError> {
        self.required(member)
    }

    /// The whole value this member is, when the body states it at all.
    ///
    /// Absence is an answer rather than a failure: a witness that holds
    /// nothing at the disputed node writes no `held` member, and reading one
    /// back must not spell that absence as a value.
    pub(crate) fn optional_member(&self, member: &str) -> Option<&'body CanonicalJson> {
        self.claim(member)
    }

    fn shape(member: &str, expected: &'static str) -> RecordDecodeError {
        RecordDecodeError::UnexpectedShape {
            member: member.to_owned(),
            expected,
        }
    }

    /// The same refusal, for a caller that read a member's shape correctly and
    /// then found its *value* outside the domain the encoder writes.
    ///
    /// One spelling of "this member is not what this build can have written",
    /// so a validator narrowing a numeric domain says it the same way the
    /// readers above do rather than inventing a second vocabulary for it.
    pub(crate) fn wrong_shape(member: &str, expected: &'static str) -> RecordDecodeError {
        Self::shape(member, expected)
    }

    /// The string this member is.
    pub(crate) fn text(&self, member: &str) -> Result<&'body str, RecordDecodeError> {
        self.required(member)?
            .text()
            .ok_or_else(|| Self::shape(member, "a string"))
    }

    /// The string this member is, when the body states it at all.
    pub(crate) fn optional_text(
        &self,
        member: &str,
    ) -> Result<Option<&'body str>, RecordDecodeError> {
        match self.claim(member) {
            None => Ok(None),
            Some(value) => value
                .text()
                .ok_or_else(|| Self::shape(member, "a string"))
                .map(Some),
        }
    }

    /// Reads the optional continuation owner shared by execution-segment
    /// records, preserving the member-specific refusal for malformed IDs.
    pub(crate) fn optional_continuation(
        &self,
    ) -> Result<Option<ExecutionContinuationId>, RecordDecodeError> {
        self.optional_text("continuation")?
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| RecordDecodeError::UnreadableValue {
                        member: "continuation".to_owned(),
                        value: value.to_owned(),
                    })
            })
            .transpose()
    }

    /// The whole number this member is.
    pub(crate) fn integral(&self, member: &str) -> Result<i64, RecordDecodeError> {
        self.required(member)?
            .integral()
            .ok_or_else(|| Self::shape(member, "a whole number"))
    }

    /// The non-negative whole number this member is.
    pub(crate) fn count(&self, member: &str) -> Result<u64, RecordDecodeError> {
        u64::try_from(self.integral(member)?)
            .map_err(|_| Self::shape(member, "a non-negative whole number"))
    }

    /// The boolean this member is.
    pub(crate) fn boolean(&self, member: &str) -> Result<bool, RecordDecodeError> {
        self.required(member)?
            .as_bool()
            .ok_or_else(|| Self::shape(member, "a boolean"))
    }

    /// Every member of this object, in canonical order.
    ///
    /// For the one recorded shape whose *names* are data rather than fixed
    /// keys: a `WakingResult` states its per-slot candidates as an object
    /// keyed by declared slot name, so its reader must enumerate rather than
    /// ask for names it cannot know.
    pub(crate) fn entries(&self) -> &'body [(String, CanonicalJson)] {
        // Enumerating an object *is* asking for all of it: a reader whose names
        // are data has no unknown member to be surprised by.
        self.claimed.borrow_mut().fill(true);
        self.members
    }

    /// Reads the object this member is, refusing anything left over in it.
    pub(crate) fn object<T>(
        &self,
        member: &str,
        read: impl FnOnce(&Self) -> Result<T, RecordDecodeError>,
    ) -> Result<T, RecordDecodeError> {
        let nested = Self::of_object(member, self.required(member)?)?;
        let value = read(&nested)?;
        nested.close()?;
        Ok(value)
    }

    /// The items of the array this member is.
    pub(crate) fn array(&self, member: &str) -> Result<&'body [CanonicalJson], RecordDecodeError> {
        self.required(member)?
            .items()
            .ok_or_else(|| Self::shape(member, "an array"))
    }

    /// Reads one item of an array as an object, refusing anything left over.
    pub(crate) fn item<T>(
        member: &str,
        value: &'body CanonicalJson,
        read: impl FnOnce(&Self) -> Result<T, RecordDecodeError>,
    ) -> Result<T, RecordDecodeError> {
        let nested = Self::of_object(member, value)?;
        let item = read(&nested)?;
        nested.close()?;
        Ok(item)
    }

    #[cfg(test)]
    pub(crate) fn test_item(
        member: &str,
        value: &'body CanonicalJson,
    ) -> Result<Self, RecordDecodeError> {
        Self::of_object(member, value)
    }

    /// The value this member's string names, through the family's own table.
    ///
    /// `of` is always the inverse of the spelling that wrote the member —
    /// a keyword table, an identity parser, a path constructor — so no
    /// vocabulary is restated here.
    pub(crate) fn named<T>(
        &self,
        member: &str,
        of: impl FnOnce(&str) -> Option<T>,
    ) -> Result<T, RecordDecodeError> {
        let value = self.text(member)?;
        of(value).ok_or_else(|| RecordDecodeError::UnreadableValue {
            member: member.to_owned(),
            value: value.to_owned(),
        })
    }

    /// The content identity this member is, when it is present at all.
    ///
    /// Beside [`Self::digest`] rather than replacing it: a member that is
    /// *absent* is a fact about the record — no tail was kept because nothing
    /// was dropped — while a member that is present and malformed is a refusal
    /// either way.
    pub(crate) fn optional_digest(
        &self,
        member: &str,
        domain: DigestDomain,
    ) -> Result<Option<ContentDigest>, RecordDecodeError> {
        if self.optional_member(member).is_none() {
            return Ok(None);
        }
        self.digest(member, domain).map(Some)
    }

    /// The content identity this member is, in the one domain the record's
    /// shape admits here.
    ///
    /// # Why the domain is part of the read
    ///
    /// A [`ContentDigest`] parses from any registered [`DigestDomain`], so a
    /// member read with [`Self::named`] and `parse` accepts a file-content
    /// identity where the record means a tree, or a tree where it means a
    /// runtime definition. The value is well-formed and it is the wrong kind of
    /// thing, which is precisely the shape a decoder is supposed to catch: the
    /// record is then re-encoded unchanged and the mistake surfaces much later,
    /// at whichever consumer looks the identity up in the wrong store or
    /// interprets it as something it is not.
    ///
    /// The domain is carried in the identity itself, so checking it costs one
    /// comparison and is the only place it can be done once for every member
    /// that needs it — which is why this lives here rather than being spelled
    /// out again beside each decoder.
    pub(crate) fn digest(
        &self,
        member: &str,
        domain: DigestDomain,
    ) -> Result<ContentDigest, RecordDecodeError> {
        self.named(member, |digest| {
            digest
                .parse::<ContentDigest>()
                .ok()
                .filter(|parsed| parsed.domain() == domain)
        })
    }
}

/// This reader, as the one canonical authority-envelope reader sees it.
///
/// The envelope's members and vocabularies belong to `giwri-domain`, beside
/// the encoder that writes them; what belongs here is only how this crate's
/// parsed-value reader answers for them. The alternative would be a second
/// reading of one envelope inside this crate, which is exactly what the
/// one-canonical-implementation rule forbids for a digested provenance shape.
impl EnvelopeReader for BodyReader<'_> {
    type Error = RecordDecodeError;

    fn nested_object(&mut self, name: &str) -> Result<Self, RecordDecodeError> {
        Self::of_object(name, self.required(name)?)
    }

    fn required_text(&mut self, name: &str) -> Result<String, RecordDecodeError> {
        self.text(name).map(str::to_owned)
    }

    fn optional_text(&mut self, name: &str) -> Result<Option<String>, RecordDecodeError> {
        Ok(Self::optional_text(self, name)?.map(str::to_owned))
    }

    fn whole_number(&mut self, name: &str) -> Result<i64, RecordDecodeError> {
        self.integral(name)
    }

    /// The envelope's own reader is closed by the trait's caller rather than by
    /// a funnel, and closing it means the same thing it means everywhere else:
    /// an envelope member this build does not read is refused, not discarded.
    fn close(self) -> Result<(), RecordDecodeError> {
        Self::close(self)
    }

    fn malformed(&self, name: &str, detail: String) -> RecordDecodeError {
        RecordDecodeError::UnreadableValue {
            member: name.to_owned(),
            value: detail,
        }
    }
}

/// One record body's own identity, refused when it names another family.
///
/// Every record family writes its `id`, and every one of them parses it back —
/// but a [`RecordId`] carries its family in the identity itself, so parsing it
/// without asking which family it belongs to reads a body of one family as
/// though it were another. That is not a hypothetical: the registry is
/// content-opaque by contract and admits whatever identity a caller hands it
/// beside whatever bytes, so the decoder is where a body and the name it was
/// admitted under are held to being the same family at all.
///
/// It is one function rather than the same three lines in a dozen decoders
/// because that is what the repository's own DRY law asks of a fundamental
/// identity check: one canonical implementation every caller composes, so a
/// family cannot quietly acquire a weaker check than its siblings.
/// The layout schema a record body states, which a family with several
/// layouts reads before it knows which members to expect.
pub(crate) fn record_schema(body: &CanonicalJson) -> Result<i64, RecordDecodeError> {
    body.members()
        .ok_or(RecordDecodeError::NotARecordBody)?
        .iter()
        .find(|(name, _)| name == "schema")
        .ok_or_else(|| RecordDecodeError::MissingMember("schema".to_owned()))?
        .1
        .integral()
        .ok_or_else(|| RecordDecodeError::UnexpectedShape {
            member: "schema".to_owned(),
            expected: "an integer",
        })
}

pub(crate) fn record_identity(
    reader: &BodyReader<'_>,
    family: RecordKind,
) -> Result<RecordId, RecordDecodeError> {
    reader.named("id", |id| {
        id.parse().ok().filter(|id: &RecordId| id.kind() == family)
    })
}

/// The one place bytes become a record body value.
pub(crate) fn parsed(bytes: &[u8]) -> Result<CanonicalJson, RecordDecodeError> {
    Ok(CanonicalJson::parse(bytes)?)
}

/// The one character a recorded path spelling gives up to escaping.
///
/// Chosen because it is vanishingly rare in real path names and because the
/// escape it introduces is the one every reader already knows how to read.
const ESCAPE: char = '%';

/// The digits an escaped byte is spelled with, upper-case so that one byte has
/// one spelling rather than two.
const HEX: [u8; 16] = *b"0123456789ABCDEF";

/// A list of filesystem paths, as a canonical array of strings.
///
/// More than one family states paths it touched — what a Publish attempt
/// created, and what a boundary failure established before it stopped — and
/// they must spell them identically: two encodings of one list would be two
/// answers to "which paths", differing on the first non-UTF-8 name either of
/// them met.
///
/// # Why the bytes and not the display form
///
/// A Unix path is a byte string, and the paths these families carry are read
/// out of live destination state rather than authored: a displaced name, a
/// residue name, a collision name. Nothing narrows them to valid UTF-8, so a
/// display form — which replaces every invalid sequence with U+FFFD — is not a
/// representation of the path but a picture of one. Two different names collapse
/// onto one picture, and no reader can get either name back. These records exist
/// to be durable evidence of exactly which external paths a crossing touched, so
/// what they state has to be reversible.
///
/// # One spelling per path
///
/// The canonical-JSON law is that one value has one encoding, so it is not
/// enough for the spelling to be reversible; it must also be the *only* valid
/// spelling of that path. The rule is therefore total and byte-exact: a byte
/// that is part of a valid UTF-8 sequence is written as itself, except
/// [`ESCAPE`], which is always written as its own escape; every other byte is
/// written as [`ESCAPE`] followed by two upper-case hexadecimal digits. An
/// ordinary path is therefore still recorded as itself and stays readable, and a
/// name with raw bytes in it is recorded exactly and gets them back.
///
/// [`path_array`] closes the law from the other side: it re-spells whatever it
/// decoded and refuses a body whose text is not the spelling this function would
/// have produced, so `%41` is not a second way of writing `A`.
pub(crate) fn paths(paths: &[PathBuf]) -> CanonicalJson {
    CanonicalJson::array(paths.iter().map(|path| path_value(path)))
}

/// One filesystem path, as the single canonical string [`paths`] would spell it
/// inside its array.
///
/// A record member naming *one* path — a collision's path, a refusal's path, a
/// destination's root — is the same question as a member naming several, asked
/// once. Spelling it here rather than beside each family is what keeps the
/// answer one answer: a second `to_string_lossy` beside a single-path member
/// would be a second, lossy encoding of the very same durable evidence, and it
/// would disagree with the array form on the first non-UTF-8 name either met.
pub(crate) fn path_value(path: &Path) -> CanonicalJson {
    CanonicalJson::string(spell(path))
}

/// One path's canonical recorded spelling.
fn spell(path: &Path) -> String {
    let mut spelled = String::new();
    for chunk in path.as_os_str().as_bytes().utf8_chunks() {
        for character in chunk.valid().chars() {
            if character == ESCAPE {
                spelled.push_str("%25");
            } else {
                spelled.push(character);
            }
        }
        for byte in chunk.invalid() {
            spelled.push(ESCAPE);
            spelled.push(char::from(HEX[usize::from(byte >> 4)]));
            spelled.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
    spelled
}

/// The path one canonical spelling names, or `None` when the text is not the
/// canonical spelling of any path.
fn spelled(text: &str) -> Option<PathBuf> {
    let bytes = text.as_bytes();
    let mut raw = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(byte) = bytes.get(index).copied() {
        if byte == ESCAPE as u8 {
            let digits = text.get(index + 1..index + 3)?;
            raw.push(u8::from_str_radix(digits, 16).ok()?);
            index += 3;
        } else {
            raw.push(byte);
            index += 1;
        }
    }
    let path = PathBuf::from(std::ffi::OsString::from_vec(raw));
    // The one-spelling law, enforced rather than assumed: a lower-case escape,
    // an escape of a byte that needed none, or a truncated one all decode to
    // *some* path, and admitting them would make a recorded path's encoding a
    // choice rather than a fact. The encoder is the authority on what that
    // fact is, so it is asked.
    (spell(&path) == text).then_some(path)
}

/// The list of filesystem paths one member states, inverting [`paths`].
pub(crate) fn path_array(
    reader: &BodyReader<'_>,
    member: &'static str,
) -> Result<Vec<PathBuf>, RecordDecodeError> {
    reader
        .array(member)?
        .iter()
        .map(|entry| {
            let text = entry.text().ok_or(RecordDecodeError::UnexpectedShape {
                member: member.to_owned(),
                expected: "an array of strings",
            })?;
            read_spelling(member, text)
        })
        .collect()
}

/// The list of plain strings one member states.
///
/// [`path_array`]'s sibling for the members whose entries are text and stay
/// text: a Capture's include and exclude patterns are authored spellings the
/// boundary matches on, not paths this crate resolves, so nothing about them
/// goes through the escaping the path members carry.
///
/// # Errors
///
/// Returns [`RecordDecodeError`] when the member is absent, is not an array, or
/// holds anything that is not a string.
pub(crate) fn string_array(
    reader: &BodyReader<'_>,
    member: &'static str,
) -> Result<Vec<String>, RecordDecodeError> {
    reader
        .array(member)?
        .iter()
        .map(|entry| {
            entry
                .text()
                .map(str::to_owned)
                .ok_or(RecordDecodeError::UnexpectedShape {
                    member: member.to_owned(),
                    expected: "an array of strings",
                })
        })
        .collect()
}

/// The single filesystem path one member states, inverting [`path_value`].
///
/// # Errors
///
/// Returns [`RecordDecodeError`] when the member is absent, is not a string, or
/// is not the canonical spelling of any path.
pub(crate) fn path_member(
    reader: &BodyReader<'_>,
    member: &'static str,
) -> Result<PathBuf, RecordDecodeError> {
    read_spelling(member, reader.text(member)?)
}

/// The one place a recorded spelling becomes a path, however many of them the
/// member carries.
fn read_spelling(member: &'static str, text: &str) -> Result<PathBuf, RecordDecodeError> {
    spelled(text).ok_or_else(|| RecordDecodeError::UnreadableValue {
        member: member.to_owned(),
        value: text.to_owned(),
    })
}

/// A wall-clock observation as the timing model states it.
///
/// This belongs to the frame rather than to any one family for the same reason
/// [`body`] does: every family that observes anything states *when* in exactly
/// this shape, carrying the clock's self-reported quality beside the reading so
/// a later reader is never left to assume a synchronized clock. A second
/// spelling of it in a second family would be a second answer to what a
/// recorded timestamp means.
pub(crate) fn timestamp_value(timestamp: ObservationTimestamp) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        member("clock", CanonicalJson::string(clock_keyword(timestamp))),
        member(
            "utc_ms",
            CanonicalJson::saturating_integer(i128::from(timestamp.utc_ms())),
        ),
    ])
}

/// The canonical optional `observed_at` member shared by timestamped record
/// families. A missing legacy value stays omitted, never materialized as null.
pub(crate) fn optional_timestamp_member(
    timestamp: Option<ObservationTimestamp>,
) -> Option<(String, CanonicalJson)> {
    timestamp.map(|timestamp| member("observed_at", timestamp_value(timestamp)))
}

/// The common identity, Activation, continuation, and time envelope shared by
/// independently recorded Activation-owned facts.
pub(crate) fn activation_observation_members(
    id: RecordId,
    activation: ActivationId,
    continuation: Option<ExecutionContinuationId>,
    observed_at: Option<ObservationTimestamp>,
) -> Vec<(String, CanonicalJson)> {
    let mut members = vec![
        member("activation", CanonicalJson::string(activation.to_string())),
        member("id", CanonicalJson::string(id.to_string())),
    ];
    if let Some(continuation) = continuation {
        members.push(member(
            "continuation",
            CanonicalJson::string(continuation.to_string()),
        ));
    }
    members.extend(optional_timestamp_member(observed_at));
    members
}

/// Captures the current wall-clock chronology when this executor has no
/// clock-quality signal to report. `unknown` is preferable to silently
/// claiming synchronization, and the value never participates in causality.
pub(crate) fn current_timestamp() -> ObservationTimestamp {
    ObservationTimestamp::observe(ClockQuality::Unknown)
}

/// Reads an optional observation time. Absence is retained for legacy record
/// bodies; it must not be reconstructed from `UUIDv7` time or another clock.
pub(crate) fn optional_timestamp(
    reader: &BodyReader<'_>,
    member: &str,
) -> Result<Option<ObservationTimestamp>, RecordDecodeError> {
    match reader.optional_member(member) {
        Some(_) => reader.object(member, decode_timestamp).map(Some),
        None => Ok(None),
    }
}

/// The stable keyword one wall-clock reading's self-reported quality is
/// recorded as.
///
/// Shared with `crate::runtime_cache_reclamation`, which reports the same
/// quality to an operator: two spellings of one vocabulary would be two
/// chances for a report and a record to disagree about the same value.
pub(crate) fn clock_keyword(timestamp: ObservationTimestamp) -> &'static str {
    match timestamp.clock() {
        ClockQuality::Synchronized => "synchronized",
        ClockQuality::Unsynchronized => "unsynchronized",
        ClockQuality::Unknown => "unknown",
    }
}

/// The clock quality one recorded keyword names.
fn clock_of(keyword: &str) -> Option<ClockQuality> {
    match keyword {
        "synchronized" => Some(ClockQuality::Synchronized),
        "unsynchronized" => Some(ClockQuality::Unsynchronized),
        "unknown" => Some(ClockQuality::Unknown),
        _ => None,
    }
}

/// The wall-clock observation one recorded object states.
pub(crate) fn decode_timestamp(
    reader: &BodyReader<'_>,
) -> Result<ObservationTimestamp, RecordDecodeError> {
    Ok(ObservationTimestamp::new(
        reader.integral("utc_ms")?,
        reader.named("clock", clock_of)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_schema_is_the_whole_number_its_body_states() {
        let of = |text: &str| record_schema(&CanonicalJson::parse(text.as_bytes()).unwrap());
        assert_eq!(of(r#"{"schema":4}"#), Ok(4));
        assert_eq!(of("[]"), Err(RecordDecodeError::NotARecordBody));
        assert_eq!(
            of("{}"),
            Err(RecordDecodeError::MissingMember("schema".to_owned()))
        );
        assert_eq!(
            of(r#"{"schema":"4"}"#),
            Err(RecordDecodeError::UnexpectedShape {
                member: "schema".to_owned(),
                expected: "an integer",
            })
        );
    }

    #[test]
    fn a_body_carries_the_schema_marker_and_sorts_its_members() {
        let encoded = body(vec![
            member("zeta", CanonicalJson::string("last")),
            member("alpha", CanonicalJson::string("first")),
        ]);
        assert_eq!(
            String::from_utf8(encoded).expect("canonical bytes are UTF-8"),
            r#"{"alpha":"first","schema":1,"zeta":"last"}"#
        );
        assert_eq!(
            body(Vec::new()),
            br#"{"schema":1}"#.to_vec(),
            "a body with no fields is still a canonical record"
        );
    }

    /// Record families move layout versions independently, so the frame lets an
    /// owning family name its own layout and refuses to read a body as a layout
    /// it does not claim. Sharing one constant would renumber every family
    /// whenever one of them changed shape.
    #[test]
    fn a_family_that_advances_its_layout_leaves_the_others_where_they_were() {
        let members = || vec![member("alpha", CanonicalJson::string("first"))];

        let advanced = body_with_schema(2, members());
        assert_eq!(
            String::from_utf8(advanced.clone()).expect("canonical bytes are UTF-8"),
            r#"{"alpha":"first","schema":2}"#
        );
        assert_eq!(
            body(members()),
            br#"{"alpha":"first","schema":1}"#.to_vec(),
            "the shared pre-Waking layout is untouched by another family's change"
        );

        let advanced = parsed(&advanced).expect("the frame writes canonical JSON");
        let alpha = |reader: &mut BodyReader<'_>| reader.text("alpha").map(str::to_owned);
        assert!(BodyReader::of_record_schema(&advanced, 2, alpha).is_ok());
        assert_eq!(
            BodyReader::of_record(&advanced, alpha).err(),
            Some(RecordDecodeError::UnsupportedSchema(2)),
            "layout 2 is not the shared layout, and is not read as one"
        );

        let shared = parsed(&body(members())).expect("the frame writes canonical JSON");
        assert!(BodyReader::of_record(&shared, alpha).is_ok());
        assert_eq!(
            BodyReader::of_record_schema(&shared, 2, alpha).err(),
            Some(RecordDecodeError::UnsupportedSchema(1)),
            "a superseded layout is refused rather than migrated"
        );
    }

    /// A recorded path is the bytes the filesystem gave, not a picture of
    /// them: the two names a display form would collapse onto one U+FFFD
    /// spelling come back distinct and byte-exact.
    #[test]
    fn a_recorded_path_round_trips_the_raw_bytes_a_display_form_would_collapse() {
        // Two distinct names differing only in an invalid byte. Both render as
        // the same U+FFFD picture, which is exactly what makes a display form
        // unusable as evidence.
        let first = PathBuf::from(std::ffi::OsString::from_vec(b"out/\xffname".to_vec()));
        let second = PathBuf::from(std::ffi::OsString::from_vec(b"out/\xfename".to_vec()));
        assert_eq!(
            first.to_string_lossy(),
            second.to_string_lossy(),
            "the display forms are the same picture of two different names"
        );

        // A plain name, one carrying the escape character itself, and a name
        // that is valid UTF-8 but not ASCII: all three stay readable.
        let ordinary = PathBuf::from("out/report.txt");
        let escaped = PathBuf::from("out/100%/done");
        let wide = PathBuf::from("out/reporté");
        let written = vec![
            first.clone(),
            second.clone(),
            ordinary.clone(),
            escaped.clone(),
            wide.clone(),
        ];

        let encoded = body(vec![member("established", paths(&written))]);
        let rendered = String::from_utf8(encoded.clone()).expect("canonical bytes are UTF-8");
        assert!(
            rendered.contains(r#""out/%FFname","out/%FEname""#),
            "each raw byte is one upper-case escape and the two names stay distinct: {rendered}"
        );
        assert!(
            rendered.contains("out/report.txt") && rendered.contains(r"out/100%25/done"),
            "an ordinary name is recorded as itself and only the escape is escaped: {rendered}"
        );

        let parsed_body = parsed(&encoded).expect("the frame writes canonical JSON");
        let read = BodyReader::of_record(&parsed_body, |reader| path_array(reader, "established"))
            .expect("the paths read back");
        assert_eq!(read, written, "every name comes back exactly as it went in");
    }

    /// One path has exactly one recorded spelling. A body offering a second
    /// spelling of a path is refused rather than accepted as a synonym, because
    /// two encodings of one value are two answers to what the record states.
    #[test]
    fn a_non_canonical_path_spelling_is_refused_rather_than_read_as_a_synonym() {
        for offered in [
            r#""%41""#,    // an escape of a byte that needed none
            r#""%ff""#,    // lower-case hexadecimal
            r#""out/%""#,  // an escape with nothing behind it
            r#""%C3%A9""#, // an escape of bytes that spell a character
        ] {
            let encoded = format!(r#"{{"established":[{offered}],"schema":1}}"#).into_bytes();
            let parsed_body = parsed(&encoded).expect("the fixture is canonical JSON");
            let refused =
                BodyReader::of_record(&parsed_body, |reader| path_array(reader, "established"))
                    .expect_err("a second spelling of a path is not a path");
            assert!(
                matches!(&refused, RecordDecodeError::UnreadableValue { member, .. }
                    if member == "established"),
                "{offered}: {refused:?}"
            );
        }

        // A member that is not an array of strings at all is still the shape
        // refusal it always was.
        let encoded = br#"{"established":[7],"schema":1}"#.to_vec();
        let parsed_body = parsed(&encoded).expect("the fixture is canonical JSON");
        assert!(matches!(
            BodyReader::of_record(&parsed_body, |reader| path_array(reader, "established"))
                .expect_err("a number is not a path"),
            RecordDecodeError::UnexpectedShape { .. }
        ));
    }

    /// A recorded timestamp carries the clock's self-reported quality beside
    /// the reading, in every family, so no reader is left assuming a
    /// synchronized clock — and reads back as exactly what was written.
    #[test]
    fn every_clock_quality_is_recorded_as_the_executor_reported_it() {
        for (quality, keyword) in [
            (ClockQuality::Synchronized, "synchronized"),
            (ClockQuality::Unsynchronized, "unsynchronized"),
            (ClockQuality::Unknown, "unknown"),
        ] {
            let stamp = ObservationTimestamp::new(-1_500, quality);
            assert_eq!(clock_keyword(stamp), keyword);

            let encoded = timestamp_value(stamp);
            assert_eq!(
                String::from_utf8(encoded.to_canonical_bytes()).expect("canonical bytes are UTF-8"),
                format!(r#"{{"clock":"{keyword}","utc_ms":-1500}}"#)
            );
            assert_eq!(
                decode_timestamp(
                    &BodyReader::of_object("observed_at", &encoded).expect("an object")
                )
                .expect("the shape it wrote"),
                stamp
            );
        }
        assert_eq!(clock_of("approximately"), None);
    }

    #[test]
    fn a_member_is_its_name_and_its_value() {
        let (name, value) = member("target", CanonicalJson::string("/app"));
        assert_eq!(name, "target");
        assert_eq!(value, CanonicalJson::string("/app"));
    }

    /// A body written by [`body`] is a body [`BodyReader`] opens, and every
    /// member shape the record families use reads back as what was written.
    #[test]
    fn the_reader_opens_what_the_frame_wrote() {
        let encoded = body(vec![
            member("count", CanonicalJson::integer(7)),
            member("name", CanonicalJson::string("build")),
            member(
                "nested",
                CanonicalJson::object_of_distinct_members(vec![member(
                    "inner",
                    CanonicalJson::string("held"),
                )]),
            ),
            member(
                "list",
                CanonicalJson::array([CanonicalJson::object_of_distinct_members(vec![member(
                    "kind",
                    CanonicalJson::string("create"),
                )])]),
            ),
        ]);
        let parsed = parsed(&encoded).expect("the frame writes canonical JSON");
        BodyReader::of_record(&parsed, |reader| {
            assert_eq!(reader.text("name"), Ok("build"));
            assert_eq!(reader.optional_text("name"), Ok(Some("build".to_owned())));
            assert_eq!(
                reader.optional_text("absent"),
                Ok(None),
                "an absent member is absent rather than an error: that is how a first \
             attempt says it follows nothing"
            );
            assert_eq!(reader.integral("count"), Ok(7));
            assert_eq!(reader.count("count"), Ok(7));
            assert_eq!(
                reader.named("name", |value| (value == "build").then_some(())),
                Ok(())
            );
            assert_eq!(
                reader
                    .object("nested", |nested| nested.text("inner").map(str::to_owned))
                    .as_deref(),
                Ok("held")
            );
            let items = reader.array("list").expect("an array");
            assert_eq!(items.len(), 1);
            assert_eq!(
                BodyReader::item("list", &items[0], |item| item
                    .text("kind")
                    .map(str::to_owned))
                .as_deref(),
                Ok("create")
            );
            Ok::<(), RecordDecodeError>(())
        })
        .expect("every member was asked for");
    }

    /// Every way a body can fail to be readable is reported as the member it
    /// failed on, because a recovery that cannot say which fact it refused has
    /// told an operator nothing.
    #[test]
    fn the_reader_names_the_member_it_could_not_read() {
        let malformed = parsed(b"{").expect_err("not one JSON document");
        assert!(matches!(malformed, RecordDecodeError::Malformed(_)));
        assert!(malformed.to_string().contains("not canonical JSON"));

        let array = parsed(b"[]").expect("an array is canonical JSON");
        let nothing = |_: &mut BodyReader<'_>| Ok(());
        assert_eq!(
            BodyReader::of_record(&array, nothing).err(),
            Some(RecordDecodeError::NotARecordBody)
        );

        let wrong_schema = parsed(br#"{"schema":99}"#).expect("canonical JSON");
        assert_eq!(
            BodyReader::of_record(&wrong_schema, nothing).err(),
            Some(RecordDecodeError::UnsupportedSchema(99)),
            "a layout this build does not implement is refused, never guessed at"
        );
        let sound = parsed(br#"{"schema":1}"#).expect("canonical JSON");
        assert_eq!(
            BodyReader::of_record(&sound, nothing),
            Ok(()),
            "and the reader a sound body hands over is the one that runs"
        );
    }

    #[test]
    fn the_reader_reports_precise_member_errors() {
        let encoded = body(vec![
            member("count", CanonicalJson::integer(-1)),
            member("name", CanonicalJson::string("build")),
            member("shape", CanonicalJson::boolean(true)),
        ]);
        let parsed = parsed(&encoded).expect("canonical JSON");
        let reader = BodyReader::of_object("body", &parsed).expect("a record body");

        assert_eq!(
            reader.text("missing"),
            Err(RecordDecodeError::MissingMember("missing".to_owned()))
        );
        let shape = |expected| RecordDecodeError::UnexpectedShape {
            member: "shape".to_owned(),
            expected,
        };
        assert_eq!(reader.text("shape"), Err(shape("a string")));
        assert_eq!(reader.optional_text("shape"), Err(shape("a string")));
        assert_eq!(reader.integral("shape"), Err(shape("a whole number")));
        assert_eq!(reader.boolean("shape"), Ok(true));
        assert_eq!(
            reader.boolean("name"),
            Err(RecordDecodeError::UnexpectedShape {
                member: "name".to_owned(),
                expected: "a boolean",
            })
        );
        let checked = |_: &BodyReader<'_>| Ok(());
        assert_eq!(
            reader.object("shape", checked).err(),
            Some(shape("an object")),
            "a nested object member that is not an object"
        );
        assert_eq!(reader.array("shape"), Err(shape("an array")));
        let frame = CanonicalJson::object_of_distinct_members(Vec::new());
        assert_eq!(
            BodyReader::item("frame", &frame, checked),
            Ok(()),
            "while the item reader an object hands over is the one that runs"
        );
        assert_eq!(
            BodyReader::item("shape", &CanonicalJson::null(), checked).err(),
            Some(shape("an object")),
            "an array item that is not an object"
        );
        assert_eq!(
            reader.count("count"),
            Err(RecordDecodeError::UnexpectedShape {
                member: "count".to_owned(),
                expected: "a non-negative whole number",
            })
        );
        assert_eq!(
            reader.named("name", |_: &str| None::<()>),
            Err(RecordDecodeError::UnreadableValue {
                member: "name".to_owned(),
                value: "build".to_owned(),
            })
        );

        for error in [
            RecordDecodeError::NotARecordBody,
            RecordDecodeError::UnsupportedSchema(99),
            RecordDecodeError::MissingMember("id".to_owned()),
            RecordDecodeError::UnexpectedShape {
                member: "id".to_owned(),
                expected: "a string",
            },
            RecordDecodeError::UnreadableValue {
                member: "id".to_owned(),
                value: "nope".to_owned(),
            },
            RecordDecodeError::UnclaimedMember("later".to_owned()),
        ] {
            assert_ne!(error.to_string(), "");
            assert_ne!(format!("{error:?}"), "");
            assert_eq!(error.clone(), error);
        }
    }
}
