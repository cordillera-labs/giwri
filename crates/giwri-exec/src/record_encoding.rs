//! The canonical body frame the pre-Waking dataflow records share.
//!
//! Three record families are written here — `ResolvedInputSet`,
//! `InputConflict`, and `TerminalDisposition` — and all three are ordinary
//! canonical CAS values under [`giwri_definition::CanonicalJson`], the one JCS
//! encoder in the workspace. This module adds nothing to that encoder: it
//! supplies the two shapes every body in this crate needs — a named member, and
//! a top-level object already carrying the layout schema marker — so the three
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
//! [`giwri_definition::CanonicalJson::parse`] remains the one place bytes
//! become a value, and the accessors below only ask that value what it holds.
//!
//! What a body *means* is still written where that meaning lives: every
//! `decode` sits beside the `to_canonical_bytes` it inverts, so a member can
//! never be written in one module and interpreted in another.

use giwri_core::{ClockQuality, ObservationTimestamp};
use giwri_definition::{
    CANONICAL_RECORD_SCHEMA, CanonicalJson, CanonicalJsonError, EnvelopeReader,
};
use std::cell::RefCell;
use std::fmt;
use std::path::PathBuf;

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
        let mut reader = Self::new(body.members().ok_or(RecordDecodeError::NotARecordBody)?);
        let schema = reader.integral("schema")?;
        if schema != i64::from(expected_schema) {
            return Err(RecordDecodeError::UnsupportedSchema(schema));
        }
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
        let mut reader = Self::new(body.members().ok_or(RecordDecodeError::NotARecordBody)?);
        let schema = reader.integral("schema")?;
        if schema != i64::from(CANONICAL_RECORD_SCHEMA) {
            return Err(RecordDecodeError::UnsupportedSchema(schema));
        }
        read(&mut reader)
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
}

/// This reader, as the one canonical authority-envelope reader sees it.
///
/// The envelope's members and vocabularies belong to `giwri-definition`, beside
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

/// The one place bytes become a record body value.
pub(crate) fn parsed(bytes: &[u8]) -> Result<CanonicalJson, RecordDecodeError> {
    Ok(CanonicalJson::parse(bytes)?)
}

/// A list of filesystem paths, as a canonical array of strings.
///
/// More than one family states paths it touched — what a Publish attempt
/// created, and what a boundary failure established before it stopped — and
/// they must spell them identically: two encodings of one list would be two
/// answers to "which paths", differing on the first non-UTF-8 name either of
/// them met.
pub(crate) fn paths(paths: &[PathBuf]) -> CanonicalJson {
    CanonicalJson::array(
        paths
            .iter()
            .map(|path| CanonicalJson::string(path.to_string_lossy())),
    )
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
            entry
                .text()
                .map(PathBuf::from)
                .ok_or(RecordDecodeError::UnexpectedShape {
                    member: member.to_owned(),
                    expected: "an array of strings",
                })
        })
        .collect()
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
            assert!(!error.to_string().is_empty());
            assert!(!format!("{error:?}").is_empty());
            assert_eq!(error.clone(), error);
        }
    }
}
