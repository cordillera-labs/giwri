//! Writing and reading the canonical bytes of a durable store record.
//!
//! Records are written with the repository's RFC 8785 encoder
//! ([`giwri_definition::CanonicalJson`]) and read back by hand. Neither
//! direction goes through a derived serializer: the bytes on disk carry
//! historical facts, so they are auditable line by line here, exactly as the
//! authored-surface reader is in `giwri-definition`.
//!
//! The reader implements one closed shape rather than JSON at large — a flat
//! object whose members are strings or arrays of strings, which is everything
//! the store's records spell. Anything else is a typed rejection instead of a
//! generous interpretation. Reading follows the same claiming discipline as
//! the authored surface: a reader must claim each member it understands, and
//! any member left unclaimed when the record closes is an error.
//!
//! Only `\"` and `\\` escapes can occur, because every string a record carries
//! is constrained at construction to exclude control characters: names,
//! project-relative paths, rendered identities, and provenance notes all
//! refuse them. Any other escape is therefore corruption, not content.

use crate::lore_error::{LoreError, LoreErrorKind, LoreResult};
use giwri_definition::CanonicalJson;
use std::collections::BTreeMap;

pub(crate) type Result<T> = LoreResult<T>;

/// One member's value in the closed record shape.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RecordMember {
    Text(String),
    List(Vec<String>),
}

impl RecordMember {
    const fn shape(&self) -> &'static str {
        match self {
            Self::Text(_) => "a string",
            Self::List(_) => "an array of strings",
        }
    }
}

/// Collects the members of one record and encodes them canonically.
///
/// Members are held by name, so the one way an RFC 8785 object can fail to be
/// canonical — two members sharing a name, which I-JSON forbids — cannot arise
/// here. Encoding a record is therefore total: a writer that exists already
/// describes an encodable object.
#[derive(Debug, Default)]
pub(crate) struct RecordWriter {
    members: BTreeMap<String, CanonicalJson>,
}

impl RecordWriter {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn text(&mut self, name: &str, value: impl Into<String>) {
        self.members
            .insert(name.to_owned(), CanonicalJson::string(value.into()));
    }

    /// Writes `name` only when the value is present. An absent optional domain
    /// has no member at all, because absence is not an empty value.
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

    /// The RFC 8785 bytes of the collected record.
    pub(crate) fn finish(self) -> Vec<u8> {
        CanonicalJson::object(self.members)
            .map(|object| object.to_canonical_bytes())
            .unwrap_or_default()
    }
}

/// The members of one record, claimed one at a time.
#[derive(Debug)]
pub(crate) struct RecordReader {
    location: String,
    members: Vec<(String, RecordMember)>,
}

impl RecordReader {
    /// Reads the canonical bytes of one record.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::MalformedRecordBytes`] when `bytes` are not a
    /// flat canonical-JSON object of strings and string arrays, and
    /// [`LoreErrorKind::DuplicateRecordMember`] when a member name repeats.
    pub(crate) fn parse(location: impl Into<String>, bytes: &[u8]) -> Result<Self> {
        let location = location.into();
        let text = std::str::from_utf8(bytes).map_err(|_| {
            LoreError::new(
                location.clone(),
                LoreErrorKind::MalformedRecordBytes("the bytes are not valid UTF-8".to_owned()),
            )
        })?;
        let mut scanner = Scanner {
            text,
            index: 0,
            location: &location,
        };
        let members = scanner.object()?;
        scanner.end()?;
        Ok(Self { location, members })
    }

    /// The location of `name` within this record, for a rejection the record's
    /// own reader raises after the member has been read.
    pub(crate) fn member_location(&self, name: &str) -> String {
        format!("{}:{name}", self.location)
    }

    fn take(&mut self, name: &str) -> Option<RecordMember> {
        let position = self.members.iter().position(|(member, _)| member == name)?;
        Some(self.members.remove(position).1)
    }

    fn missing(&self, name: &str) -> LoreError {
        LoreError::new(
            self.member_location(name),
            LoreErrorKind::MissingRecordMember,
        )
    }

    fn wrong_shape(&self, name: &str, expected: &'static str, found: &'static str) -> LoreError {
        LoreError::new(
            self.member_location(name),
            LoreErrorKind::UnexpectedMemberShape { expected, found },
        )
    }

    /// # Errors
    ///
    /// Returns [`LoreErrorKind::MissingRecordMember`] when `name` is absent and
    /// [`LoreErrorKind::UnexpectedMemberShape`] when it is not a string.
    pub(crate) fn text(&mut self, name: &str) -> Result<String> {
        self.optional_text(name)?.ok_or_else(|| self.missing(name))
    }

    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnexpectedMemberShape`] when `name` is present
    /// but is not a string.
    pub(crate) fn optional_text(&mut self, name: &str) -> Result<Option<String>> {
        match self.take(name) {
            None => Ok(None),
            Some(RecordMember::Text(value)) => Ok(Some(value)),
            Some(other) => Err(self.wrong_shape(name, "a string", other.shape())),
        }
    }

    /// # Errors
    ///
    /// Returns [`LoreErrorKind::MissingRecordMember`] when `name` is absent and
    /// [`LoreErrorKind::UnexpectedMemberShape`] when it is not an array of
    /// strings.
    pub(crate) fn list(&mut self, name: &str) -> Result<Vec<String>> {
        match self.take(name) {
            None => Err(self.missing(name)),
            Some(RecordMember::List(values)) => Ok(values),
            Some(other) => Err(self.wrong_shape(name, "an array of strings", other.shape())),
        }
    }

    /// Closes the record, rejecting every member no reader claimed.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnknownRecordMember`] naming the first
    /// unclaimed member.
    pub(crate) fn finish(self) -> Result<()> {
        match self.members.first() {
            None => Ok(()),
            Some((name, _)) => Err(LoreError::new(
                self.member_location(name),
                LoreErrorKind::UnknownRecordMember(name.clone()),
            )),
        }
    }
}

/// A cursor over one record's canonical text.
struct Scanner<'a> {
    text: &'a str,
    index: usize,
    location: &'a str,
}

impl Scanner<'_> {
    fn malformed(&self, reason: impl Into<String>) -> LoreError {
        LoreError::new(
            self.location.to_owned(),
            LoreErrorKind::MalformedRecordBytes(reason.into()),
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

    fn expect(&mut self, expected: char) -> Result<()> {
        if self.eat(expected) {
            Ok(())
        } else {
            Err(self.malformed(format!("expected '{expected}'")))
        }
    }

    fn object(&mut self) -> Result<Vec<(String, RecordMember)>> {
        self.expect('{')?;
        let mut members: Vec<(String, RecordMember)> = Vec::new();
        if self.eat('}') {
            return Ok(members);
        }
        loop {
            let name = self.string()?;
            self.expect(':')?;
            let value = self.value()?;
            if members.iter().any(|(member, _)| *member == name) {
                return Err(LoreError::new(
                    format!("{}:{name}", self.location),
                    LoreErrorKind::DuplicateRecordMember(name),
                ));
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

    fn value(&mut self) -> Result<RecordMember> {
        if self.peek() == Some('"') {
            return self.string().map(RecordMember::Text);
        }
        if self.eat('[') {
            return self.list_entries().map(RecordMember::List);
        }
        Err(self.malformed("expected a string or an array of strings"))
    }

    /// The entries of an array whose opening bracket has been consumed.
    fn list_entries(&mut self) -> Result<Vec<String>> {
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

    fn string(&mut self) -> Result<String> {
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
                    if escaped != '"' && escaped != '\\' {
                        return Err(self.malformed(format!(
                            "unsupported escape '\\{escaped}'; record strings never carry control characters"
                        )));
                    }
                    self.index += escaped.len_utf8();
                    value.push(escaped);
                }
                other => value.push(other),
            }
        }
    }

    fn end(&mut self) -> Result<()> {
        if self.index == self.text.len() {
            Ok(())
        } else {
            Err(self.malformed("the record carries bytes after its closing brace"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bytes: &[u8]) -> Result<RecordReader> {
        RecordReader::parse("lore/records/one.json", bytes)
    }

    fn kind_of(bytes: &[u8]) -> LoreErrorKind {
        read(bytes)
            .expect_err("the reader rejects these bytes")
            .kind()
            .clone()
    }

    #[test]
    fn a_written_record_reads_back_member_for_member() {
        let mut writer = RecordWriter::new();
        writer.text("name", "ci-pipeline");
        writer.optional_text("note", Some("copied from \"elsewhere\\here\"".to_owned()));
        writer.optional_text("absent", None);
        writer.list("parents", ["one".to_owned(), "two".to_owned()]);
        writer.list("empty", []);
        let bytes = writer.finish();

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
        assert_eq!(reader.list("empty").expect("empty"), Vec::<String>::new());
        reader.finish().expect("every member was claimed");
    }

    #[test]
    fn canonical_bytes_sort_members_and_omit_whitespace() {
        let mut writer = RecordWriter::new();
        writer.text("zeta", "1");
        writer.text("alpha", "2");

        assert_eq!(writer.finish(), br#"{"alpha":"2","zeta":"1"}"#.to_vec());
    }

    #[test]
    fn an_empty_record_is_a_well_formed_record() {
        let reader = read(b"{}").expect("an empty object is legal");
        reader.finish().expect("nothing was left unclaimed");
    }

    #[test]
    fn a_record_holds_one_value_per_member_name() {
        let mut writer = RecordWriter::new();
        writer.text("name", "first");
        writer.text("name", "second");

        assert_eq!(writer.finish(), br#"{"name":"second"}"#.to_vec());
    }

    #[test]
    fn an_unclaimed_member_is_rejected_when_the_record_closes() {
        let mut reader = read(br#"{"name":"ci","mood":"grim"}"#).expect("reads");
        assert_eq!(reader.text("name").expect("name"), "ci");

        let error = reader.finish().expect_err("'mood' was never claimed");
        assert_eq!(error.location(), "lore/records/one.json:mood");
        assert_eq!(
            error.kind(),
            &LoreErrorKind::UnknownRecordMember("mood".to_owned())
        );
    }

    #[test]
    fn a_missing_member_names_itself() {
        let mut reader = read(b"{}").expect("reads");
        let text = reader.text("name").expect_err("absent");
        assert_eq!(text.location(), "lore/records/one.json:name");
        assert_eq!(text.kind(), &LoreErrorKind::MissingRecordMember);

        let list = reader.list("parents").expect_err("absent");
        assert_eq!(list.location(), "lore/records/one.json:parents");
        assert_eq!(list.kind(), &LoreErrorKind::MissingRecordMember);
    }

    #[test]
    fn a_member_of_the_wrong_shape_names_both_shapes() {
        let mut reader = read(br#"{"name":["ci"],"parents":"one"}"#).expect("reads");

        let text = reader.text("name").expect_err("an array is not a string");
        assert_eq!(
            text.kind(),
            &LoreErrorKind::UnexpectedMemberShape {
                expected: "a string",
                found: "an array of strings",
            }
        );

        let list = reader
            .list("parents")
            .expect_err("a string is not an array");
        assert_eq!(
            list.kind(),
            &LoreErrorKind::UnexpectedMemberShape {
                expected: "an array of strings",
                found: "a string",
            }
        );
    }

    #[test]
    fn a_repeated_member_is_rejected_while_reading() {
        let error = read(br#"{"name":"a","name":"b"}"#).expect_err("repeats 'name'");
        assert_eq!(error.location(), "lore/records/one.json:name");
        assert_eq!(
            error.kind(),
            &LoreErrorKind::DuplicateRecordMember("name".to_owned())
        );
    }

    #[test]
    fn every_malformed_shape_is_reported_with_its_reason() {
        let cases: [(&[u8], &str); 11] = [
            (br#"{"p":[7]}"#, "expected '\"'"),
            (b"[]", "expected '{'"),
            (b"{\"name\"}", "expected ':'"),
            (
                br#"{"name":"a" "other":"b"}"#,
                "expected ',' or '}' after a member",
            ),
            (br#"{"name":7}"#, "expected a string or an array of strings"),
            (
                br#"{"p":["a" "b"]}"#,
                "expected ',' or ']' after an array entry",
            ),
            (br#"{"name":"a"#, "the record ends inside a string"),
            (b"{\"name\":\"a\\", "the record ends inside an escape"),
            (
                br#"{"name":"a\nb"}"#,
                "unsupported escape '\\n'; record strings never carry control characters",
            ),
            (
                br#"{"name":"a"} "#,
                "the record carries bytes after its closing brace",
            ),
            (b"{7:\"a\"}", "expected '\"'"),
        ];

        for (bytes, reason) in cases {
            assert_eq!(
                kind_of(bytes),
                LoreErrorKind::MalformedRecordBytes(reason.to_owned())
            );
        }
    }

    #[test]
    fn record_bytes_must_be_utf8() {
        assert_eq!(
            kind_of(&[b'{', 0xff, b'}']),
            LoreErrorKind::MalformedRecordBytes("the bytes are not valid UTF-8".to_owned())
        );
    }

    #[test]
    fn multibyte_content_survives_the_reader() {
        let mut writer = RecordWriter::new();
        writer.text("name", "ritual-ᚦ");
        let bytes = writer.finish();

        let mut reader = read(&bytes).expect("reads");
        assert_eq!(reader.text("name").expect("name"), "ritual-ᚦ");
        reader.finish().expect("claimed");
    }

    #[test]
    fn an_empty_array_member_is_distinguishable_from_an_absent_one() {
        let mut reader = read(br#"{"parents":[]}"#).expect("reads");
        assert_eq!(
            reader.list("parents").expect("parents"),
            Vec::<String>::new()
        );
        reader.finish().expect("claimed");
    }
}
