//! The one canonical encoding of the provenance envelope every
//! authority-bearing observation carries.
//!
//! [`giwri_core::AuthorityContext`] is written by more than one record family —
//! the history-authority bodies above this crate, and the Capture observation
//! beside them — and all of them digest their bodies. Two hand-written encoders
//! of one envelope would be two canonicalizations of one fact, which is exactly
//! the duplication GIWRI's one-canonical-implementation rule forbids: they could
//! disagree by a member name or an absent-versus-empty decision and produce two
//! digests for one provenance. The encoding therefore lives here, once, beside
//! the [`CanonicalJson`] encoder it is expressed in.
//!
//! # What the shape promises
//!
//! The envelope's dimensions stay independent in the bytes exactly as they are
//! in the type: `timestamp`, `principal`, and `invocation` are always present,
//! and `executor` and `message` are **absent members** rather than empty values
//! when they do not apply — an absent dimension is not a dimension with nothing
//! in it.
//!
//! Every closed vocabulary is spelled by one of the tables below, and those
//! tables are public because a reader that turns these bytes back into values
//! must consult the same spellings the writer used rather than restate them.
//!
//! The envelope carries no schema marker of its own: the layout version belongs
//! to the record that nests it, not to each of its parts.
//!
//! # The one thing that can fail
//!
//! A wall-clock reading outside the range IEEE-754 doubles represent exactly has
//! no JCS spelling, so it is refused rather than silently rounded onto a
//! neighbouring millisecond. Nothing else here can fail: every other member is a
//! string drawn from a closed vocabulary, a rendered identity, or text already
//! constrained to exclude the characters that would need an exotic escape.

use crate::canonical_json::CanonicalJson;
use giwri_core::{
    Assurance, AuthorityContext, ClockQuality, Interface, InvocationCause, PrincipalKind,
    PrincipalRef, SelectionSource,
};
use std::fmt;

/// The canonical spelling of every [`ClockQuality`].
pub const CLOCK_QUALITIES: [(ClockQuality, &str); 3] = [
    (ClockQuality::Synchronized, "synchronized"),
    (ClockQuality::Unsynchronized, "unsynchronized"),
    (ClockQuality::Unknown, "unknown"),
];

/// The canonical spelling of every [`PrincipalKind`].
pub const PRINCIPAL_KINDS: [(PrincipalKind, &str); 4] = [
    (PrincipalKind::Human, "human"),
    (PrincipalKind::Agent, "agent"),
    (PrincipalKind::Service, "service"),
    (PrincipalKind::Unknown, "unknown"),
];

/// The canonical spelling of every [`SelectionSource`].
pub const SELECTION_SOURCES: [(SelectionSource, &str); 4] = [
    (SelectionSource::InvocationOverride, "invocation_override"),
    (SelectionSource::SessionContext, "session_context"),
    (SelectionSource::ConfiguredDefault, "configured_default"),
    (SelectionSource::Unknown, "unknown"),
];

/// The canonical spelling of every [`Assurance`].
pub const ASSURANCES: [(Assurance, &str); 2] = [
    (Assurance::Asserted, "asserted"),
    (Assurance::Authenticated, "authenticated"),
];

/// The canonical spelling of every [`Interface`].
pub const INTERFACES: [(Interface, &str); 3] = [
    (Interface::Cli, "cli"),
    (Interface::Api, "api"),
    (Interface::Other, "other"),
];

/// The spelling `value` encodes as, from a table that lists every variant.
///
/// A table missing a variant would return the empty string rather than panic,
/// which is why each table above is a fixed-size array whose length the compiler
/// checks against the enumeration it spells.
fn keyword<T: Copy + PartialEq>(table: &[(T, &'static str)], value: T) -> &'static str {
    table
        .iter()
        .find(|(candidate, _)| *candidate == value)
        .map_or("", |(_, name)| *name)
}

/// Error returned when an authority envelope has no canonical spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorityEnvelopeError {
    /// A wall-clock reading outside the range IEEE-754 doubles represent
    /// exactly. JCS numbers are doubles, so encoding it would change what the
    /// observation says the clock read.
    UnencodableTimestamp(i64),
}

impl AuthorityEnvelopeError {
    /// The reading that could not be encoded.
    #[must_use]
    pub const fn utc_ms(self) -> i64 {
        match self {
            Self::UnencodableTimestamp(value) => value,
        }
    }
}

impl fmt::Display for AuthorityEnvelopeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnencodableTimestamp(value) => write!(
                f,
                "the reading {value} has no exact JCS number and cannot be encoded"
            ),
        }
    }
}

impl std::error::Error for AuthorityEnvelopeError {}

/// The canonical value of the principal reference an authority or authorship
/// envelope names.
#[must_use]
pub fn principal_ref_value(principal: &PrincipalRef) -> CanonicalJson {
    let mut members = vec![(
        "kind".to_owned(),
        CanonicalJson::string(keyword(&PRINCIPAL_KINDS, principal.kind())),
    )];
    if let Some(stable_id) = principal.stable_id() {
        members.push((
            "stable_id".to_owned(),
            CanonicalJson::string(stable_id.to_string()),
        ));
    }
    if let Some(label) = principal.label() {
        members.push(("label".to_owned(), CanonicalJson::string(label)));
    }
    CanonicalJson::object_of_distinct_members(members)
}

/// The canonical value of the provenance envelope `authority` describes.
///
/// # Errors
///
/// Returns [`AuthorityEnvelopeError::UnencodableTimestamp`] when the envelope's
/// wall-clock reading has no exact JCS number.
pub fn authority_envelope(
    authority: &AuthorityContext,
) -> Result<CanonicalJson, AuthorityEnvelopeError> {
    let utc_ms = authority.timestamp().utc_ms();
    let reading = CanonicalJson::exact_integer(utc_ms)
        .map_err(|_| AuthorityEnvelopeError::UnencodableTimestamp(utc_ms))?;
    let timestamp = CanonicalJson::object_of_distinct_members(vec![
        (
            "clock".to_owned(),
            CanonicalJson::string(keyword(&CLOCK_QUALITIES, authority.timestamp().clock())),
        ),
        ("utc_ms".to_owned(), reading),
    ]);

    let used = authority.principal();
    let principal = CanonicalJson::object_of_distinct_members(vec![
        (
            "assurance".to_owned(),
            CanonicalJson::string(keyword(&ASSURANCES, used.assurance())),
        ),
        (
            "principal".to_owned(),
            principal_ref_value(used.principal()),
        ),
        (
            "selection_source".to_owned(),
            CanonicalJson::string(keyword(&SELECTION_SOURCES, used.selection_source())),
        ),
    ]);

    let invocation = match authority.invocation() {
        InvocationCause::Direct { interface } => CanonicalJson::object_of_distinct_members(vec![
            ("cause".to_owned(), CanonicalJson::string("direct")),
            (
                "interface".to_owned(),
                CanonicalJson::string(keyword(&INTERFACES, *interface)),
            ),
        ]),
        InvocationCause::Workflow {
            graph_instance,
            activation,
            waking,
        } => CanonicalJson::object_of_distinct_members(vec![
            (
                "activation".to_owned(),
                CanonicalJson::string(activation.to_string()),
            ),
            ("cause".to_owned(), CanonicalJson::string("workflow")),
            (
                "graph_instance".to_owned(),
                CanonicalJson::string(graph_instance.to_string()),
            ),
            (
                "waking".to_owned(),
                CanonicalJson::string(waking.to_string()),
            ),
        ]),
    };

    let mut members = vec![
        ("invocation".to_owned(), invocation),
        ("principal".to_owned(), principal),
        ("timestamp".to_owned(), timestamp),
    ];
    if let Some(executor) = authority.executor() {
        members.push((
            "executor".to_owned(),
            CanonicalJson::string(executor.to_string()),
        ));
    }
    if let Some(message) = authority.message() {
        members.push((
            "message".to_owned(),
            CanonicalJson::string(message.to_string()),
        ));
    }
    Ok(CanonicalJson::object_of_distinct_members(members))
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_core::{
        ActivationId, ExecutorInstanceId, GraphInstanceId, ObservationTimestamp, OperationMessage,
        PrincipalCandidates, PrincipalId, PrincipalUse, WakingId,
    };

    fn narrow() -> AuthorityContext {
        AuthorityContext::new(
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            PrincipalCandidates::none().select(),
            InvocationCause::Direct {
                interface: Interface::Cli,
            },
        )
    }

    fn rich() -> AuthorityContext {
        AuthorityContext::new(
            ObservationTimestamp::new(-1000, ClockQuality::Unknown),
            PrincipalUse::new(
                PrincipalRef::new(
                    PrincipalKind::Agent,
                    Some(PrincipalId::new("agent-3").expect("a canonical identifier")),
                    Some("Agent Three".to_owned()),
                ),
                SelectionSource::InvocationOverride,
                Assurance::Authenticated,
            ),
            InvocationCause::Workflow {
                graph_instance: GraphInstanceId::generate(),
                activation: ActivationId::generate(),
                waking: WakingId::generate(),
            },
        )
        .with_executor(Some(ExecutorInstanceId::generate()))
        .with_message(Some(
            OperationMessage::new("because the fixture said so").expect("valid annotation"),
        ))
    }

    fn encoded(authority: &AuthorityContext) -> String {
        String::from_utf8(
            authority_envelope(authority)
                .expect("encodes")
                .to_canonical_bytes(),
        )
        .expect("canonical bytes are UTF-8")
    }

    #[test]
    fn the_narrow_envelope_is_pinned_to_exactly_these_bytes() {
        assert_eq!(
            encoded(&narrow()),
            concat!(
                r#"{"invocation":{"cause":"direct","interface":"cli"},"#,
                r#""principal":{"assurance":"asserted","principal":{"kind":"unknown"},"#,
                r#""selection_source":"unknown"},"#,
                r#""timestamp":{"clock":"synchronized","utc_ms":1724700000000}}"#,
            )
        );
    }

    /// An absent optional dimension has no member at all, because absence is
    /// not an empty value.
    #[test]
    fn absent_dimensions_are_missing_members_rather_than_empty_ones() {
        let narrow = encoded(&narrow());
        for absent in ["executor", "message", "stable_id", "label"] {
            assert!(!narrow.contains(absent), "{absent} in {narrow}");
        }

        let rich = rich();
        let rendered = encoded(&rich);
        for present in ["executor", "message", "stable_id", "label"] {
            assert!(
                rendered.contains(present),
                "{present} missing from {rendered}"
            );
        }
        assert!(rendered.contains(r#""utc_ms":-1000"#), "{rendered}");
        assert!(rendered.contains(r#""cause":"workflow""#), "{rendered}");
        assert!(rendered.contains(&rich.executor().expect("present").to_string()));
    }

    /// Every closed vocabulary this envelope spells is listed by its table, so
    /// no variant can encode as the empty string.
    #[test]
    fn every_vocabulary_variant_has_a_spelling() {
        for (value, name) in CLOCK_QUALITIES {
            assert_eq!(keyword(&CLOCK_QUALITIES, value), name);
        }
        for (value, name) in PRINCIPAL_KINDS {
            assert_eq!(keyword(&PRINCIPAL_KINDS, value), name);
        }
        for (value, name) in SELECTION_SOURCES {
            assert_eq!(keyword(&SELECTION_SOURCES, value), name);
        }
        for (value, name) in ASSURANCES {
            assert_eq!(keyword(&ASSURANCES, value), name);
        }
        for (value, name) in INTERFACES {
            assert_eq!(keyword(&INTERFACES, value), name);
        }
        assert_eq!(
            keyword::<Assurance>(&[], Assurance::Asserted),
            "",
            "only a table missing its variant can miss, which none of these is"
        );
    }

    #[test]
    fn a_reading_no_jcs_number_represents_is_refused_rather_than_rounded() {
        let refused = authority_envelope(&AuthorityContext::new(
            ObservationTimestamp::new(i64::MAX, ClockQuality::Unknown),
            PrincipalCandidates::none().select(),
            InvocationCause::Direct {
                interface: Interface::Other,
            },
        ))
        .expect_err("2^63-1 has no exact JCS number");

        assert_eq!(
            refused,
            AuthorityEnvelopeError::UnencodableTimestamp(i64::MAX)
        );
        assert_eq!(refused.utc_ms(), i64::MAX);
        assert!(refused.to_string().contains("no exact JCS number"));
        assert!(format!("{refused:?}").contains("UnencodableTimestamp"));
        let as_error: &dyn std::error::Error = &refused;
        assert!(!as_error.to_string().is_empty());
    }

    /// The envelope is a function of the context alone: the same context
    /// encodes to the same bytes, and a changed dimension changes them.
    #[test]
    fn the_envelope_is_a_function_of_the_context_alone() {
        assert_eq!(encoded(&narrow()), encoded(&narrow()));

        let annotated = narrow().with_message(Some(
            OperationMessage::new("annotation").expect("valid annotation"),
        ));
        assert_ne!(encoded(&annotated), encoded(&narrow()));
        assert_eq!(
            principal_ref_value(&PrincipalRef::unknown()).to_canonical_bytes(),
            br#"{"kind":"unknown"}"#.to_vec()
        );
    }
}
