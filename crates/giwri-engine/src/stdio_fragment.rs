//! Whatever a Waking's own streams had said when the engine lost the ability
//! to observe its outcome.
//!
//! A Waking whose payload ended and whose result the engine could not observe —
//! a view it could not walk, a value it could not preserve — is *ambiguous*.
//! No terminal fact is recorded, and nothing here changes that. What was being
//! thrown away, until this family existed, is the only thing an operator had to
//! look at: the bytes the stream readers had already drained.
//!
//! [`StdioFragment`] is those bytes, as their own record family.
//!
//! # Why a family of its own, and why not the Waking's identity
//!
//! The precedent is [`crate::BoundaryFailure`], and the shape is deliberately
//! the same: a durable detail beside a fact the engine could not otherwise
//! carry, added as new bytes rather than by widening an existing family's body.
//!
//! Its identity is a [`RecordId`] of this family that *references* the
//! [`WakingId`]. It never reuses it. Two bodies under one identity is the
//! same-identity/different-body integrity failure
//! `docs/persistence-schema-freeze-requirements.md` forbids, and a diagnostic
//! record is not an exception to it — a `Waking` body and a fragment body under
//! one name would be exactly the rival-fact shape the causal model refuses.
//!
//! # Outside the terminal-fate atomicity group, deliberately
//!
//! The freeze document groups a `WakingResult` with the Activation fate it
//! settles, so an interruption leaves either both or neither. A fragment
//! belongs to neither: there *is* no terminal fate here, and requiring
//! atomicity with a group that does not exist would mean either inventing a
//! terminal fact to be atomic with or dropping the diagnosis. So it is written
//! on its own, and its own failure is swallowed rather than escalated — a
//! Waking that could not be diagnosed is not thereby a Waking that reached a
//! different outcome.
//!
//! # Annotation, never control
//!
//! Recovery does not read this family. No state transition consults it, no
//! replay decision changes because of it, and a history missing it resumes
//! identically to one that has it (AR-INV-09). Its size, its final line, and
//! its apparent completeness are all equally unable to promote an ambiguous
//! Waking to a known one.
//!
//! A Waking lost to the *engine's own* death records nothing at all, which is
//! the ordinary case: the readers died with the engine, and there is nothing
//! left to write with. That absence is likewise not evidence of anything.

use giwri_domain::CanonicalJson;
use giwri_domain::{DigestDomain, ObservationTimestamp, RecordId, RecordKind, WakingId};
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction as _,
    StoreError,
};

use crate::exec_records::{StdioFacts, StreamFact};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, current_timestamp, member, optional_timestamp,
    optional_timestamp_member, parsed, record_identity,
};

/// What one ambiguous Waking's streams had said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdioFragment {
    id: RecordId,
    waking: WakingId,
    stdio: StdioFacts,
    observed_at: Option<ObservationTimestamp>,
}

impl StdioFragment {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::StdioFragment;

    /// The fragment `waking`'s streams left behind.
    ///
    /// Every stream fact of a fragment is incomplete by construction: the
    /// engine stopped watching, so it cannot have seen either stream reach its
    /// own end. [`Self::new`] enforces that rather than trusting a caller,
    /// because a fragment claiming completeness would be claiming the engine
    /// observed something it did not.
    #[must_use]
    pub fn new(id: RecordId, waking: WakingId, stdio: &StdioFacts) -> Self {
        Self::new_at(id, waking, stdio, current_timestamp())
    }

    /// Creates a fragment with an explicit chronology value.
    #[must_use]
    pub fn new_at(
        id: RecordId,
        waking: WakingId,
        stdio: &StdioFacts,
        observed_at: ObservationTimestamp,
    ) -> Self {
        Self {
            id,
            waking,
            stdio: StdioFacts::new(incomplete(stdio.stdout()), incomplete(stdio.stderr())),
            observed_at: Some(observed_at),
        }
    }

    /// This record's own identity, which is never the Waking's.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The Waking whose streams these are.
    #[must_use]
    pub const fn waking(&self) -> WakingId {
        self.waking
    }

    /// What each stream had said.
    #[must_use]
    pub const fn stdio(&self) -> &StdioFacts {
        &self.stdio
    }

    /// When this fragment was observed; absent only on legacy bodies.
    #[must_use]
    pub const fn observed_at(&self) -> Option<ObservationTimestamp> {
        self.observed_at
    }

    /// The canonical RFC 8785 bytes of this record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member("id", CanonicalJson::string(self.id.to_string())),
            member("stdio", self.stdio.to_canonical_value()),
            member("waking", CanonicalJson::string(self.waking.to_string())),
        ];
        members.extend(optional_timestamp_member(self.observed_at));
        body(members)
    }

    /// The fragment one recorded body states.
    ///
    /// Beside [`Self::to_canonical_bytes`], which it inverts exactly. Every
    /// member the family admits is claimed here, so a body stating anything
    /// else is refused rather than read past.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, names nothing this build admits — an `id` of another
    /// record family included — or is a member this family never wrote.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let parsed_body = parsed(bytes)?;
        let decoded = BodyReader::of_record(&parsed_body, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::StdioFragment)?,
                waking: reader.named("waking", |id| id.parse().ok())?,
                stdio: reader.object("stdio", StdioFacts::decode)?,
                observed_at: optional_timestamp(reader, "observed_at")?,
            })
        })?;
        // The same refusal the recorder applies, applied to history. A body
        // written before that refusal existed is exactly as untruthful as one
        // written now, and reading it as authority would let the recorder's own
        // invariant be defeated by nothing more than age.
        if decoded.stdio.stdout().complete() || decoded.stdio.stderr().complete() {
            return Err(RecordDecodeError::Malformed(
                "a fragment is what survived an attempt the engine stopped watching, so neither \
                 stream can have been observed reaching its own end"
                    .to_owned(),
            ));
        }
        Ok(decoded)
    }
}

/// The same fact, stated as the incomplete observation a fragment always is.
fn incomplete(fact: &StreamFact) -> StreamFact {
    StreamFact::new(
        fact.mode(),
        false,
        fact.truncated(),
        fact.retained_bytes(),
        fact.limit_bytes(),
        fact.head(),
        fact.tail(),
    )
}

/// Makes one fragment authoritative.
///
/// Its own transaction, because there is nothing to group it with: the terminal
/// fact it would have accompanied is precisely what does not exist. The bytes
/// it references were preserved by the reader that observed them, before this
/// is reached, under the same preserve-before-record law every other family
/// answers to.
///
/// # Errors
///
/// Returns [`StoreError`] when the body could not be preserved or the admission
/// could not finalize. Every caller *logs* that rather than escalating it: a
/// Waking that could not be diagnosed is not thereby a Waking that reached a
/// different outcome.
pub fn record_stdio_fragment<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    fragment: &StdioFragment,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let preserved = content.preserve(StdioFragment::DOMAIN, &fragment.to_canonical_bytes())?;
    let mut transaction = registry.begin()?;
    transaction.admit(fragment.id(), preserved)?;
    transaction.finalize()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec_records::CaptureRetention;
    use giwri_domain::ContentDigest;
    use giwri_store::{AssumedDurable, MemoryObjectStore, MemoryRecordRegistry};

    fn digest(bytes: &[u8]) -> ContentDigest {
        ContentDigest::compute(DigestDomain::FileContent, bytes)
    }

    fn facts() -> StdioFacts {
        StdioFacts::new(
            StreamFact::new(
                CaptureRetention::Diagnostic,
                true,
                true,
                12,
                131_072,
                Some(digest(b"what it said")),
                Some(digest(b"and lastly")),
            ),
            StreamFact::new(CaptureRetention::Discard, true, false, 0, 0, None, None),
        )
    }

    fn without_record_member(bytes: &[u8], name: &str) -> Vec<u8> {
        let parsed = giwri_domain::CanonicalJson::parse(bytes).expect("record body parses");
        let mut members = parsed.members().expect("record body is an object").to_vec();
        members.retain(|(member, _)| member != name);
        giwri_domain::CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
    }

    /// A fragment carries an identity of its own family that *references* the
    /// Waking. One identity naming two bodies is the integrity failure the
    /// persistence freeze forbids, and a diagnostic record is no exception.
    #[test]
    fn a_fragment_has_its_own_identity_and_references_the_waking() {
        let waking = WakingId::generate();
        let id = RecordId::generate(RecordKind::StdioFragment);
        let fragment = StdioFragment::new(id, waking, &facts());

        assert_eq!(fragment.id(), id);
        assert_eq!(fragment.id().kind(), RecordKind::StdioFragment);
        assert_eq!(fragment.waking(), waking);
        assert_ne!(
            fragment.id().to_string(),
            waking.to_string(),
            "the record identity is never the Waking's own"
        );
        assert_eq!(fragment.clone(), fragment);
        assert!(format!("{fragment:?}").contains("StdioFragment"));
    }

    /// Every stream fact of a fragment is incomplete by construction: the
    /// engine stopped watching, so it cannot have seen either stream end.
    #[test]
    fn a_fragment_never_claims_a_stream_reached_its_own_end() {
        let fragment = StdioFragment::new(
            RecordId::generate(RecordKind::StdioFragment),
            WakingId::generate(),
            &facts(),
        );

        assert!(!fragment.stdio().stdout().complete());
        assert!(!fragment.stdio().stderr().complete());
        assert!(
            fragment.stdio().stdout().truncated(),
            "and everything else the reader observed survives"
        );
        assert_eq!(fragment.stdio().stdout().retained_bytes(), 12);
        assert_eq!(
            fragment.stdio().stdout().head(),
            Some(digest(b"what it said"))
        );
        assert_eq!(
            fragment.stdio().stdout().tail(),
            Some(digest(b"and lastly"))
        );
    }

    /// The body reads back exactly, and a body claiming completeness is refused
    /// on the way out as well as on the way in.
    #[test]
    fn a_fragment_body_round_trips_and_refuses_a_completed_stream() {
        let fragment = StdioFragment::new(
            RecordId::generate(RecordKind::StdioFragment),
            WakingId::generate(),
            &facts(),
        );
        let bytes = fragment.to_canonical_bytes();
        assert_eq!(StdioFragment::decode(&bytes).unwrap(), fragment);
        assert_eq!(
            fragment
                .observed_at()
                .expect("new fact has a timestamp")
                .clock(),
            giwri_domain::ClockQuality::Unknown
        );

        let legacy = without_record_member(&bytes, "observed_at");
        let decoded_legacy = StdioFragment::decode(&legacy)
            .expect("legacy fragment is readable without synthetic chronology");
        assert_eq!(decoded_legacy.observed_at(), None);
        assert_eq!(decoded_legacy.to_canonical_bytes(), legacy);

        let rendered = String::from_utf8(bytes).expect("canonical bytes");
        let claiming = rendered.replacen("\"complete\":false", "\"complete\":true", 1);
        assert!(matches!(
            StdioFragment::decode(claiming.as_bytes()).unwrap_err(),
            RecordDecodeError::Malformed(_)
        ));

        let foreign = rendered.replace("stdio_fragment:", "waking_result:");
        assert!(StdioFragment::decode(foreign.as_bytes()).is_err());

        let widened = rendered.replacen('{', "{\"extra\":1,", 1);
        assert!(
            StdioFragment::decode(widened.as_bytes()).is_err(),
            "a member this build never wrote is refused rather than read past"
        );
    }

    /// The fragment becomes authoritative on its own, because the terminal fact
    /// it would have been grouped with is precisely what does not exist.
    #[test]
    fn a_fragment_is_recorded_in_a_transaction_of_its_own() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let fragment = StdioFragment::new(
            RecordId::generate(RecordKind::StdioFragment),
            WakingId::generate(),
            &facts(),
        );

        record_stdio_fragment(&content, &registry, &fragment).expect("the store answers");
        let read = registry
            .lookup(fragment.id())
            .expect("the registry answers")
            .expect("the fragment is authoritative");
        assert_eq!(
            StdioFragment::decode(&content.load(&read.digest()).expect("the body")).unwrap(),
            fragment
        );
    }
}
