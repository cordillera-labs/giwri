use crate::record_encoding::{BodyReader, RecordDecodeError, member};
use giwri_domain::{CanonicalJson, ContentDigest, DigestDomain};
use std::fmt;

/// A byte count as a canonical number, saturating so a record that could not
/// state a ceiling is not worse than one stating a bound no real capture
/// reaches.
fn count(bytes: u64) -> CanonicalJson {
    CanonicalJson::saturating_integer(i128::from(bytes))
}
/// What one of a payload's streams was *read for*, and therefore what the
/// engine kept.
///
/// This is the retention disposition, and it lives here rather than on the
/// envelope because it is not something the payload could observe: a stream is
/// drained under the same discipline whichever value is in force, and only
/// what GIWRI writes down differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureRetention {
    /// A declared slot claimed the stream, so the capture is a semantic value.
    Semantic,
    /// Nothing claimed it, and a bounded head and tail were kept as failure
    /// evidence.
    Diagnostic,
    /// Nothing claimed it and nothing was kept.
    Discard,
}

impl CaptureRetention {
    /// Every disposition, in the order the vocabulary is stated.
    pub const ALL: [Self; 3] = [Self::Semantic, Self::Diagnostic, Self::Discard];

    /// The recorded keyword this is written as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Semantic => "semantic",
            Self::Diagnostic => "diagnostic",
            Self::Discard => "discard",
        }
    }

    /// The disposition a recorded keyword names, or `None` when it names none.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.keyword() == value)
    }
}

impl fmt::Display for CaptureRetention {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// What one stream's reader observed, and what became of it.
///
/// `head` and `tail` are separate content identities rather than one joined
/// value, so that a diagnostic fragment's discontinuity is *structural*:
/// nothing a payload can write makes its own output look continuous across the
/// gap. A semantic capture has a `head` and no `tail`; a successful collection
/// or JSON stream names its canonical `CollectionValue` or `JsonValue` there,
/// while file captures and diagnostic fragments name `FileContent`. A diagnostic fragment has a
/// `tail` only when something was dropped between the two; a resolved Waking's
/// diagnostic streams and every discarded stream have neither.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamFact {
    mode: CaptureRetention,
    complete: bool,
    truncated: bool,
    retained_bytes: u64,
    limit_bytes: u64,
    head: Option<ContentDigest>,
    tail: Option<ContentDigest>,
}

impl StreamFact {
    /// The fact one reader observed, holding `head` and `tail`.
    #[must_use]
    pub const fn new(
        mode: CaptureRetention,
        complete: bool,
        truncated: bool,
        retained_bytes: u64,
        limit_bytes: u64,
        head: Option<ContentDigest>,
        tail: Option<ContentDigest>,
    ) -> Self {
        Self {
            mode,
            complete,
            truncated,
            retained_bytes,
            limit_bytes,
            head,
            tail,
        }
    }

    /// A stream nothing drained, which is every stream of a Waking that never
    /// launched.
    #[must_use]
    pub const fn undrained() -> Self {
        Self::new(CaptureRetention::Discard, false, false, 0, 0, None, None)
    }

    /// What the stream was read for.
    #[must_use]
    pub const fn mode(&self) -> CaptureRetention {
        self.mode
    }

    /// Whether the reader saw the stream reach its own end.
    #[must_use]
    pub const fn complete(&self) -> bool {
        self.complete
    }

    /// Whether more was written than is held.
    #[must_use]
    pub const fn truncated(&self) -> bool {
        self.truncated
    }

    /// How many bytes *this record* holds.
    ///
    /// Zero whenever nothing was kept — a resolved Waking's diagnostic
    /// fragment, a discarded stream, an attempt retaining no evidence — even
    /// where the reader itself saw bytes. It is a fact about the record rather
    /// than about the reader, so that a reader of the record can trust it
    /// against the content identities beside it.
    #[must_use]
    pub const fn retained_bytes(&self) -> u64 {
        self.retained_bytes
    }

    /// The effective ceiling this stream was read under: the slot's for a
    /// semantic capture, and the diagnostic window's own sum for a fragment.
    #[must_use]
    pub const fn limit_bytes(&self) -> u64 {
        self.limit_bytes
    }

    /// The capture itself, or a fragment's retained beginning.
    #[must_use]
    pub const fn head(&self) -> Option<ContentDigest> {
        self.head
    }

    /// A fragment's retained end, absent when nothing was dropped.
    #[must_use]
    pub const fn tail(&self) -> Option<ContentDigest> {
        self.tail
    }

    /// Every immutable value this fact references.
    fn referenced_values(&self) -> impl Iterator<Item = ContentDigest> + '_ {
        self.head.into_iter().chain(self.tail)
    }

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![
            member("complete", CanonicalJson::boolean(self.complete)),
            member("limit_bytes", count(self.limit_bytes)),
            member("mode", CanonicalJson::string(self.mode.keyword())),
            member("retained_bytes", count(self.retained_bytes)),
            member("truncated", CanonicalJson::boolean(self.truncated)),
        ];
        if let Some(head) = self.head {
            members.push(member("head", CanonicalJson::string(head.to_string())));
        }
        if let Some(tail) = self.tail {
            members.push(member("tail", CanonicalJson::string(tail.to_string())));
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let mode = reader.named("mode", CaptureRetention::of_keyword)?;
        Ok(Self {
            mode,
            complete: reader.boolean("complete")?,
            truncated: reader.boolean("truncated")?,
            retained_bytes: reader.count("retained_bytes")?,
            limit_bytes: reader.count("limit_bytes")?,
            head: optional_stream_digest(reader, "head", mode == CaptureRetention::Semantic)?,
            tail: reader.optional_digest("tail", DigestDomain::FileContent)?,
        })
    }
}

/// A semantic stream names the value its slot kind preserved: file content,
/// a canonical collection, or a canonical JSON value, each validated by the
/// same slot observation as a path slot of that kind. Every retained
/// diagnostic fragment is ordinary file content.
fn optional_stream_digest(
    reader: &BodyReader<'_>,
    member: &str,
    semantic: bool,
) -> Result<Option<ContentDigest>, RecordDecodeError> {
    if reader.optional_member(member).is_none() {
        return Ok(None);
    }
    reader
        .named(member, |value| {
            let digest = value.parse::<ContentDigest>().ok()?;
            let value_domain = matches!(
                digest.domain(),
                DigestDomain::CollectionValue | DigestDomain::JsonValue
            );
            let allowed =
                digest.domain() == DigestDomain::FileContent || (semantic && value_domain);
            allowed.then_some(digest)
        })
        .map(Some)
}

/// Both of a payload's streams, as one recorded member.
///
/// Total over the two rather than a map with absent entries: every command
/// Waking has exactly two streams, and a reader asking about one of them
/// should never have to decide what an absent entry meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdioFacts {
    stdout: StreamFact,
    stderr: StreamFact,
}

impl StdioFacts {
    /// The facts of a Waking whose streams were read as `stdout` and `stderr`.
    #[must_use]
    pub const fn new(stdout: StreamFact, stderr: StreamFact) -> Self {
        Self { stdout, stderr }
    }

    /// The facts of a Waking whose streams nothing drained.
    #[must_use]
    pub const fn undrained() -> Self {
        Self::new(StreamFact::undrained(), StreamFact::undrained())
    }

    #[must_use]
    pub const fn stdout(&self) -> &StreamFact {
        &self.stdout
    }

    #[must_use]
    pub const fn stderr(&self) -> &StreamFact {
        &self.stderr
    }

    /// Every immutable value these facts reference.
    pub(super) fn referenced_values(&self) -> impl Iterator<Item = ContentDigest> + '_ {
        self.stdout
            .referenced_values()
            .chain(self.stderr.referenced_values())
    }

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("stderr", self.stderr.to_canonical_value()),
            member("stdout", self.stdout.to_canonical_value()),
        ])
    }

    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            stdout: reader.object("stdout", StreamFact::decode)?,
            stderr: reader.object("stderr", StreamFact::decode)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stream fact read back from its own canonical value, as a
    /// `WakingResult` reads its `stdio` member.
    fn round_trip(fact: &StreamFact) -> Result<StreamFact, RecordDecodeError> {
        let body = CanonicalJson::object_of_distinct_members(vec![member(
            "stream",
            fact.to_canonical_value(),
        )]);
        BodyReader::item("body", &body, |reader| {
            reader.object("stream", StreamFact::decode)
        })
    }

    fn headed(mode: CaptureRetention, domain: DigestDomain) -> StreamFact {
        StreamFact::new(
            mode,
            true,
            false,
            2,
            8,
            Some(ContentDigest::compute(domain, b"{}")),
            None,
        )
    }

    /// A semantic stream's head is the value its slot kind preserved: file
    /// content, a collection, or a JSON value. A diagnostic fragment is only
    /// ever file content.
    #[test]
    fn a_semantic_head_names_its_slot_kinds_value() {
        for domain in [
            DigestDomain::FileContent,
            DigestDomain::CollectionValue,
            DigestDomain::JsonValue,
        ] {
            let fact = headed(CaptureRetention::Semantic, domain);
            assert_eq!(round_trip(&fact), Ok(fact));
        }
        for domain in [DigestDomain::CollectionValue, DigestDomain::JsonValue] {
            assert!(round_trip(&headed(CaptureRetention::Diagnostic, domain)).is_err());
        }
    }
}
