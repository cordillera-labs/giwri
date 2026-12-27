//! The semantic fate of one Activation, and the one way a Waking-free fate is
//! recorded.
//!
//! [`TerminalDisposition`] states which Activation reached which member of the
//! closed disposition vocabulary, and nothing else. It is the shape every
//! terminal disposition uses: execution-failure, contract-failure, skip,
//! cancellation and abandonment dispositions are this record with another
//! [`Disposition`] in it, not a new family. Anything specific to *how* a
//! particular disposition was reached belongs to the record that determined it
//! (a `WakingResult`, or a boundary failure), never to the disposition.

use giwri_domain::CanonicalJson;
use giwri_domain::{
    ActivationId, DigestDomain, ExecutionContinuationId, ObservationTimestamp, RecordId, RecordKind,
};
use giwri_grammar::Disposition;
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction,
};

use crate::input_resolution::InputResolutionError;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, activation_observation_members, body, current_timestamp, member,
    optional_timestamp, parsed, record_identity,
};

/// The semantic fate of one Activation.
///
/// Deliberately minimal: which Activation, which member of the closed
/// disposition vocabulary. Every terminal disposition GIWRI records uses this
/// shape, whether or not a Waking stood behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalDisposition {
    id: RecordId,
    activation: ActivationId,
    disposition: Disposition,
    continuation: Option<ExecutionContinuationId>,
    observed_at: Option<ObservationTimestamp>,
}

impl TerminalDisposition {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::TerminalDisposition;

    #[must_use]
    pub fn new(id: RecordId, activation: ActivationId, disposition: Disposition) -> Self {
        Self::new_at(id, activation, disposition, current_timestamp())
    }

    /// Creates a terminal disposition with an explicit chronology value.
    #[must_use]
    pub const fn new_at(
        id: RecordId,
        activation: ActivationId,
        disposition: Disposition,
        observed_at: ObservationTimestamp,
    ) -> Self {
        Self {
            id,
            activation,
            disposition,
            continuation: None,
            observed_at: Some(observed_at),
        }
    }

    /// Assigns this terminal disposition to its owning continuation.
    #[must_use]
    pub fn in_continuation(mut self, continuation: ExecutionContinuationId) -> Self {
        self.continuation = Some(continuation);
        self
    }

    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    #[must_use]
    pub const fn disposition(&self) -> Disposition {
        self.disposition
    }

    /// The continuation that owns this terminal disposition, when recorded.
    #[must_use]
    pub const fn continuation(&self) -> Option<ExecutionContinuationId> {
        self.continuation
    }

    /// When this terminal fact was observed; absent only on legacy bodies.
    #[must_use]
    pub const fn observed_at(&self) -> Option<ObservationTimestamp> {
        self.observed_at
    }

    /// Whether a Waking stands behind this disposition, and therefore whether
    /// there is any physical attempt retry could repeat.
    ///
    /// A Publish has no Waking, whether it is ambiguous or in conflict, and
    /// `cancelled` can be either started or not, so a disposition alone cannot
    /// establish a retryable Waking for any of them.
    #[must_use]
    pub const fn is_waking_backed(&self) -> bool {
        match self.disposition {
            Disposition::ExecutionFailed | Disposition::ContractFailed | Disposition::Abandoned => {
                true
            }
            // `resolved` may or may not have had a Waking — exact substitution
            // resolves an Activation with none — so it is not claimed here.
            Disposition::Resolved
            | Disposition::Cancelled
            | Disposition::PublishAmbiguous
            | Disposition::PublishConflict => false,
        }
    }

    /// The canonical RFC 8785 bytes of this record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = activation_observation_members(
            self.id,
            self.activation,
            self.continuation,
            self.observed_at,
        );
        members.push(member(
            "disposition",
            CanonicalJson::string(self.disposition.key()),
        ));
        body(members)
    }

    /// The terminal disposition one recorded body states.
    ///
    /// The body is three exactly-stated members, so this round trip is
    /// lossless — which is what lets restart read an Activation's semantic fate
    /// back without asking any attempt what it thought had happened.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        BodyReader::of_record(&body, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::TerminalDisposition)?,
                activation: reader.named("activation", |id| id.parse().ok())?,
                disposition: reader.named("disposition", Disposition::from_key)?,
                continuation: reader.optional_continuation()?,
                observed_at: optional_timestamp(reader, "observed_at")?,
            })
        })
    }
}

/// The record a terminal disposition is determined by, ready to be made
/// durable: which identity it will be admitted under, which domain its body is
/// digested in, and the canonical body itself.
///
/// Named rather than a triple because the three are only meaningful together
/// and only in that order: an identity of one family carrying another family's
/// body would be durable history that reads as authoritative.
pub(crate) struct Evidence {
    /// The identity the body is admitted under.
    pub(crate) id: RecordId,
    /// The domain the body is digested in.
    pub(crate) domain: DigestDomain,
    /// The canonical body, exactly as it will be preserved.
    pub(crate) bytes: Vec<u8>,
}

/// The one preserve-then-admit sequence every Waking-free terminal disposition
/// is recorded through, with the evidence body that determines it when one
/// exists.
///
/// Both bodies are preserved before either identity is admitted and the
/// admissions finalize together, so the one invalid recovered state — an
/// authoritative record whose body the store cannot produce — has no moment at
/// which it could be created, and a group is either wholly visible or wholly
/// absent.
pub(crate) fn record_disposition<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    evidence: Option<&Evidence>,
    disposition: &TerminalDisposition,
) -> Result<Finalized, InputResolutionError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let preserved_evidence = match evidence {
        None => None,
        Some(evidence) => Some((
            evidence.id,
            content.preserve(evidence.domain, &evidence.bytes)?,
        )),
    };
    let stated = disposition.to_canonical_bytes();
    let disposition_body = content.preserve(TerminalDisposition::DOMAIN, &stated)?;

    let mut transaction = registry.begin()?;
    if let Some((id, body)) = preserved_evidence {
        transaction.admit(id, body)?;
    }
    transaction.admit(disposition.id(), disposition_body)?;
    Ok(transaction.finalize()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_disposition_states_one_activations_fate_and_nothing_else() {
        let activation = ActivationId::generate();
        let record = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            activation,
            Disposition::Abandoned,
        );
        let encoded = String::from_utf8(record.to_canonical_bytes()).expect("UTF-8");
        let observed_at = record.observed_at().expect("new facts have a timestamp");
        assert_eq!(observed_at.clock(), giwri_domain::ClockQuality::Unknown);

        assert_eq!(
            encoded,
            format!(
                concat!(
                    r#"{{"activation":"{activation}","disposition":"abandoned","#,
                    r#""id":"{id}","observed_at":{{"clock":"unknown","utc_ms":{utc_ms}}},"schema":1}}"#
                ),
                activation = activation,
                id = record.id(),
                utc_ms = observed_at.utc_ms(),
            )
        );
        let legacy_member = format!(
            r#","observed_at":{{"clock":"unknown","utc_ms":{}}}"#,
            observed_at.utc_ms()
        );
        let legacy = encoded.replace(&legacy_member, "");
        let decoded = TerminalDisposition::decode(legacy.as_bytes())
            .expect("legacy fact without chronology remains readable");
        assert_eq!(decoded.observed_at(), None);
        assert_eq!(decoded.to_canonical_bytes(), legacy.as_bytes());
        let malformed = encoded.replace("\"clock\":\"unknown\"", "\"clock\":\"untrusted\"");
        assert!(TerminalDisposition::decode(malformed.as_bytes()).is_err());
        assert_eq!(record.activation(), activation);
        assert_eq!(record.disposition(), Disposition::Abandoned);
        assert_eq!(
            TerminalDisposition::DOMAIN,
            DigestDomain::TerminalDisposition
        );
        assert!(format!("{record:?}").contains("TerminalDisposition"));

        // The shape S13 reuses: the same record with another disposition.
        for (disposition, waking_backed) in [
            (Disposition::Resolved, false),
            (Disposition::ExecutionFailed, true),
            (Disposition::ContractFailed, true),
            (Disposition::Abandoned, true),
            (Disposition::PublishAmbiguous, false),
            (Disposition::PublishConflict, false),
            (Disposition::Cancelled, false),
        ] {
            let other = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                activation,
                disposition,
            );
            assert_eq!(
                other.is_waking_backed(),
                waking_backed,
                "for {disposition:?}"
            );
            assert!(
                String::from_utf8(other.to_canonical_bytes())
                    .expect("UTF-8")
                    .contains(disposition.key())
            );
        }
        assert_eq!(Disposition::ALL.len(), 7);
    }

    /// A strict full decoder refuses a member this build does not read, and a
    /// projection still refuses a layout schema it does not implement — the
    /// two refusals of the closed-body law, each named.
    #[test]
    fn the_closed_body_refusals_name_the_member_and_the_schema() {
        let disposition = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            ActivationId::generate(),
            Disposition::ExecutionFailed,
        );
        let spelled = String::from_utf8(disposition.to_canonical_bytes()).expect("canonical text");

        let padded = spelled.replace(",\"id\":", ",\"extra\":true,\"id\":");
        let refused = TerminalDisposition::decode(padded.as_bytes())
            .expect_err("an unread member is refused, not discarded");
        assert!(
            matches!(&refused, RecordDecodeError::UnclaimedMember(member) if member == "extra"),
            "{refused:?}"
        );

        let advanced = spelled.replace("\"schema\":1", "\"schema\":9");
        let refused = crate::exec_records::WakingResultFacts::decode(advanced.as_bytes())
            .expect_err("a projection still refuses a layout it does not implement");
        assert!(
            matches!(refused, RecordDecodeError::UnsupportedSchema(9)),
            "{refused:?}"
        );
    }

    /// Every terminal disposition is this one record with another member of the
    /// closed vocabulary in it, and every one of them reads back.
    #[test]
    fn every_terminal_disposition_reads_back_as_the_fate_it_recorded() {
        for disposition in Disposition::ALL {
            let recorded = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                ActivationId::generate(),
                disposition,
            );
            assert_eq!(
                TerminalDisposition::decode(&recorded.to_canonical_bytes()),
                Ok(recorded),
            );
        }
        let continuation = ExecutionContinuationId::generate();
        let owned = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            ActivationId::generate(),
            Disposition::Cancelled,
        )
        .in_continuation(continuation);
        let owned_read = TerminalDisposition::decode(&owned.to_canonical_bytes())
            .expect("an owned disposition reads back");
        assert_eq!(owned_read, owned);
        assert_eq!(owned_read.continuation(), Some(continuation));
        let unknown = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            ActivationId::generate(),
            Disposition::Cancelled,
        );
        let tampered = String::from_utf8(unknown.to_canonical_bytes())
            .expect("canonical bytes are UTF-8")
            .replace(
                r#""disposition":"cancelled""#,
                r#""disposition":"invented""#,
            );
        assert_eq!(
            TerminalDisposition::decode(tampered.as_bytes()).expect_err("refused"),
            RecordDecodeError::UnreadableValue {
                member: "disposition".to_owned(),
                value: "invented".to_owned(),
            },
        );
        assert_eq!(
            TerminalDisposition::decode(b"[]").expect_err("refused"),
            RecordDecodeError::NotARecordBody,
        );
    }
}
