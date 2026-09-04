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
    ActivationId, Assurance, AuthorityContext, ClockQuality, ExecutionContinuationId,
    ExecutorInstanceId, GraphInstanceId, Interface, InvocationCause, ObservationTimestamp,
    OperationMessage, PrincipalId, PrincipalKind, PrincipalRef, PrincipalUse, SelectionSource,
    WakingId,
};
use std::fmt;
use std::str::FromStr;

// # One vocabulary, spelled once
//
// Each closed vocabulary below is defined exactly once, by an exhaustive
// `match` in its `*_keyword` function. Exhaustiveness is what makes the
// compiler the guard: a variant added to a core enumeration stops the build
// rather than quietly encoding as the empty string.
//
// The public tables beside them are *derived* from those functions rather than
// restated. A table is what a decoder needs — it has to enumerate the
// vocabulary to turn a recorded keyword back into a value, which a match on the
// value cannot do — but a table written out by hand would be a second copy of
// every spelling, free to drift from the encoder's copy the first time one of
// them changed. Here the table lists only which variants exist; what each is
// called comes from the one function that says so. The fixed-size array lengths
// remain, so a variant added to the enumeration and forgotten here is a length
// mismatch the compiler reports.

/// The canonical spelling of every [`ClockQuality`].
pub const CLOCK_QUALITIES: [(ClockQuality, &str); 3] = [
    (
        ClockQuality::Synchronized,
        clock_quality_keyword(ClockQuality::Synchronized),
    ),
    (
        ClockQuality::Unsynchronized,
        clock_quality_keyword(ClockQuality::Unsynchronized),
    ),
    (
        ClockQuality::Unknown,
        clock_quality_keyword(ClockQuality::Unknown),
    ),
];

/// The canonical spelling of every [`PrincipalKind`].
pub const PRINCIPAL_KINDS: [(PrincipalKind, &str); 4] = [
    (
        PrincipalKind::Human,
        principal_kind_keyword(PrincipalKind::Human),
    ),
    (
        PrincipalKind::Agent,
        principal_kind_keyword(PrincipalKind::Agent),
    ),
    (
        PrincipalKind::Service,
        principal_kind_keyword(PrincipalKind::Service),
    ),
    (
        PrincipalKind::Unknown,
        principal_kind_keyword(PrincipalKind::Unknown),
    ),
];

/// The canonical spelling of every [`SelectionSource`].
pub const SELECTION_SOURCES: [(SelectionSource, &str); 4] = [
    (
        SelectionSource::InvocationOverride,
        selection_source_keyword(SelectionSource::InvocationOverride),
    ),
    (
        SelectionSource::SessionContext,
        selection_source_keyword(SelectionSource::SessionContext),
    ),
    (
        SelectionSource::ConfiguredDefault,
        selection_source_keyword(SelectionSource::ConfiguredDefault),
    ),
    (
        SelectionSource::Unknown,
        selection_source_keyword(SelectionSource::Unknown),
    ),
];

/// The canonical spelling of every [`Assurance`].
pub const ASSURANCES: [(Assurance, &str); 2] = [
    (Assurance::Asserted, assurance_keyword(Assurance::Asserted)),
    (
        Assurance::Authenticated,
        assurance_keyword(Assurance::Authenticated),
    ),
];

/// The canonical spelling of every [`Interface`].
pub const INTERFACES: [(Interface, &str); 3] = [
    (Interface::Cli, interface_keyword(Interface::Cli)),
    (Interface::Api, interface_keyword(Interface::Api)),
    (Interface::Other, interface_keyword(Interface::Other)),
];

/// The canonical spelling of one principal kind.
#[must_use]
pub const fn principal_kind_keyword(value: PrincipalKind) -> &'static str {
    match value {
        PrincipalKind::Human => "human",
        PrincipalKind::Agent => "agent",
        PrincipalKind::Service => "service",
        PrincipalKind::Unknown => "unknown",
    }
}
#[must_use]
pub const fn clock_quality_keyword(value: ClockQuality) -> &'static str {
    match value {
        ClockQuality::Synchronized => "synchronized",
        ClockQuality::Unsynchronized => "unsynchronized",
        ClockQuality::Unknown => "unknown",
    }
}
#[must_use]
pub const fn selection_source_keyword(value: SelectionSource) -> &'static str {
    match value {
        SelectionSource::InvocationOverride => "invocation_override",
        SelectionSource::SessionContext => "session_context",
        SelectionSource::ConfiguredDefault => "configured_default",
        SelectionSource::Unknown => "unknown",
    }
}
#[must_use]
pub const fn assurance_keyword(value: Assurance) -> &'static str {
    match value {
        Assurance::Asserted => "asserted",
        Assurance::Authenticated => "authenticated",
    }
}
#[must_use]
pub const fn interface_keyword(value: Interface) -> &'static str {
    match value {
        Interface::Cli => "cli",
        Interface::Api => "api",
        Interface::Other => "other",
    }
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
        CanonicalJson::string(principal_kind_keyword(principal.kind())),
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
            CanonicalJson::string(clock_quality_keyword(authority.timestamp().clock())),
        ),
        ("utc_ms".to_owned(), reading),
    ]);

    let used = authority.principal();
    let principal = CanonicalJson::object_of_distinct_members(vec![
        (
            "assurance".to_owned(),
            CanonicalJson::string(assurance_keyword(used.assurance())),
        ),
        (
            "principal".to_owned(),
            principal_ref_value(used.principal()),
        ),
        (
            "selection_source".to_owned(),
            CanonicalJson::string(selection_source_keyword(used.selection_source())),
        ),
    ]);

    let invocation = match authority.invocation() {
        InvocationCause::Direct { interface } => CanonicalJson::object_of_distinct_members(vec![
            ("cause".to_owned(), CanonicalJson::string("direct")),
            (
                "interface".to_owned(),
                CanonicalJson::string(interface_keyword(*interface)),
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
        InvocationCause::Boundary {
            continuation,
            activation,
        } => CanonicalJson::object_of_distinct_members(vec![
            (
                "activation".to_owned(),
                CanonicalJson::string(activation.to_string()),
            ),
            ("cause".to_owned(), CanonicalJson::string("boundary")),
            (
                "continuation".to_owned(),
                CanonicalJson::string(continuation.to_string()),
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

/// One record body's members, as the envelope reader needs to ask for them.
///
/// The envelope is written by exactly one encoder above and must be read back
/// by exactly one reader, but the two crates that read it hold their bodies in
/// different shapes: `giwri-history` claims members out of a scanned body and
/// refuses any it did not claim, while `giwri-exec` reads named members out of
/// a parsed [`CanonicalJson`] value. This trait is the narrow surface those two
/// shapes have in common, so the *interpretation* of the envelope — which
/// members exist, which vocabulary each spells, which are optional, and what a
/// cause keyword implies — lives here beside [`authority_envelope`] and is
/// never written twice.
pub trait EnvelopeReader: Sized {
    /// What this reader reports when a member is missing, is the wrong shape,
    /// or says something the envelope does not admit.
    type Error;

    /// The object this member is.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the member is absent or is not an object.
    fn nested_object(&mut self, name: &str) -> Result<Self, Self::Error>;

    /// The string this member is.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the member is absent or is not a string.
    fn required_text(&mut self, name: &str) -> Result<String, Self::Error>;

    /// The string this member is, when the body states it at all.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the member is present and is not a string.
    fn optional_text(&mut self, name: &str) -> Result<Option<String>, Self::Error>;

    /// The whole number this member is.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] when the member is absent or is not a whole
    /// number.
    fn whole_number(&mut self, name: &str) -> Result<i64, Self::Error>;

    /// Closes this object, however the implementing reader accounts for
    /// members nothing claimed.
    ///
    /// # Errors
    ///
    /// Returns [`Self::Error`] for a reader whose discipline refuses an
    /// unclaimed member.
    fn close(self) -> Result<(), Self::Error>;

    /// The refusal this reader reports for a member whose value the envelope
    /// vocabulary does not admit.
    fn malformed(&self, name: &str, detail: String) -> Self::Error;
}

/// The value `text` names in `table`, or this reader's refusal.
fn spelled<R: EnvelopeReader, T: Copy>(
    reader: &R,
    name: &str,
    table: &[(T, &'static str)],
    text: &str,
) -> Result<T, R::Error> {
    table
        .iter()
        .find(|(_, spelling)| *spelling == text)
        .map(|(value, _)| *value)
        .ok_or_else(|| reader.malformed(name, format!("'{text}' names no known keyword")))
}

/// The identity `text` renders, or this reader's refusal.
fn identity<R: EnvelopeReader, T>(reader: &R, name: &str, text: &str) -> Result<T, R::Error>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    text.parse()
        .map_err(|error: T::Err| reader.malformed(name, error.to_string()))
}

/// The principal reference one `principal`-shaped member states.
///
/// # Errors
///
/// Returns the reader's refusal when the member is absent, malformed, or
/// contains an unknown principal kind or invalid stable identity.
pub fn read_principal_reference<R: EnvelopeReader>(
    reader: &mut R,
    name: &str,
) -> Result<PrincipalRef, R::Error> {
    let mut actor = reader.nested_object(name)?;
    let kind_text = actor.required_text("kind")?;
    let kind = spelled(&actor, "kind", &PRINCIPAL_KINDS, &kind_text)?;
    let stable_id = match actor.optional_text("stable_id")? {
        None => None,
        Some(text) => Some(
            PrincipalId::new(&text)
                .map_err(|error| actor.malformed("stable_id", error.to_string()))?,
        ),
    };
    let label = actor.optional_text("label")?;
    actor.close()?;
    Ok(PrincipalRef::new(kind, stable_id, label))
}

/// The provenance envelope [`authority_envelope`] wrote, read back.
///
/// This is the sole inverse of that encoder. Every vocabulary it consults is
/// one of the tables above — the same tables the writer spelled from — so a
/// reader can never admit a keyword the writer cannot produce, and a cause the
/// writer gained is a cause this reader gains with it.
///
/// # Errors
///
/// Returns the reader's own refusal for a member that is absent, is the wrong
/// shape, spells a keyword no table lists, renders an identity that will not
/// parse, or carries annotation text no [`OperationMessage`] admits.
pub fn read_authority_envelope<R: EnvelopeReader>(
    reader: &mut R,
    name: &str,
) -> Result<AuthorityContext, R::Error> {
    let mut authority = reader.nested_object(name)?;

    let mut timestamp = authority.nested_object("timestamp")?;
    let utc_ms = timestamp.whole_number("utc_ms")?;
    let clock_text = timestamp.required_text("clock")?;
    let clock = spelled(&timestamp, "clock", &CLOCK_QUALITIES, &clock_text)?;
    timestamp.close()?;

    let mut principal = authority.nested_object("principal")?;
    let actor = read_principal_reference(&mut principal, "principal")?;
    let selection_text = principal.required_text("selection_source")?;
    let selection_source = spelled(
        &principal,
        "selection_source",
        &SELECTION_SOURCES,
        &selection_text,
    )?;
    let assurance_text = principal.required_text("assurance")?;
    let assurance = spelled(&principal, "assurance", &ASSURANCES, &assurance_text)?;
    principal.close()?;

    let mut invocation = authority.nested_object("invocation")?;
    let cause_text = invocation.required_text("cause")?;
    let cause = match cause_text.as_str() {
        "direct" => {
            let interface_text = invocation.required_text("interface")?;
            InvocationCause::Direct {
                interface: spelled(&invocation, "interface", &INTERFACES, &interface_text)?,
            }
        }
        "workflow" => {
            let graph_text = invocation.required_text("graph_instance")?;
            let activation_text = invocation.required_text("activation")?;
            let waking_text = invocation.required_text("waking")?;
            InvocationCause::Workflow {
                graph_instance: identity::<R, GraphInstanceId>(
                    &invocation,
                    "graph_instance",
                    &graph_text,
                )?,
                activation: identity::<R, ActivationId>(
                    &invocation,
                    "activation",
                    &activation_text,
                )?,
                waking: identity::<R, WakingId>(&invocation, "waking", &waking_text)?,
            }
        }
        "boundary" => {
            let continuation_text = invocation.required_text("continuation")?;
            let activation_text = invocation.required_text("activation")?;
            InvocationCause::Boundary {
                continuation: identity::<R, ExecutionContinuationId>(
                    &invocation,
                    "continuation",
                    &continuation_text,
                )?,
                activation: identity::<R, ActivationId>(
                    &invocation,
                    "activation",
                    &activation_text,
                )?,
            }
        }
        other => {
            return Err(invocation.malformed("cause", format!("'{other}' names no known cause")));
        }
    };
    invocation.close()?;

    let executor = match authority.optional_text("executor")? {
        None => None,
        Some(text) => Some(identity::<R, ExecutorInstanceId>(
            &authority, "executor", &text,
        )?),
    };
    let message = match authority.optional_text("message")? {
        None => None,
        Some(text) => Some(
            OperationMessage::new(text)
                .map_err(|error| authority.malformed("message", error.to_string()))?,
        ),
    };
    authority.close()?;

    Ok(AuthorityContext::new(
        ObservationTimestamp::new(utc_ms, clock),
        PrincipalUse::new(actor, selection_source, assurance),
        cause,
    )
    .with_executor(executor)
    .with_message(message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_core::{
        ActivationId, ExecutionContinuationId, ExecutorInstanceId, GraphInstanceId,
        ObservationTimestamp, OperationMessage, PrincipalCandidates, PrincipalId, PrincipalUse,
        WakingId,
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

    /// A boundary Activation's cause is pinned to exactly these bytes: the
    /// Activation and the run's continuation, no Waking, and no
    /// `graph_instance` the engine never mints.
    #[test]
    fn the_boundary_cause_is_pinned_to_the_identities_the_engine_mints() {
        let continuation = ExecutionContinuationId::generate();
        let activation = ActivationId::generate();
        let rendered = encoded(&AuthorityContext::new(
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            PrincipalCandidates::none().select(),
            InvocationCause::Boundary {
                continuation,
                activation,
            },
        ));
        assert_eq!(
            rendered,
            format!(
                concat!(
                    r#"{{"invocation":{{"activation":"{activation}","cause":"boundary","#,
                    r#""continuation":"{continuation}"}},"#,
                    r#""principal":{{"assurance":"asserted","principal":{{"kind":"unknown"}},"#,
                    r#""selection_source":"unknown"}},"#,
                    r#""timestamp":{{"clock":"synchronized","utc_ms":1724700000000}}}}"#,
                ),
                activation = activation,
                continuation = continuation,
            )
        );
        assert!(!rendered.contains("waking"), "{rendered}");
        assert!(!rendered.contains("graph_instance"), "{rendered}");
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

    /// Every variant is spelled by the running program, not only by the
    /// compiler.
    ///
    /// The tables are derived from these functions, so the agreement itself is
    /// settled at compile time and this asserts nothing a build could get
    /// wrong. What it does do is *call* each spelling at run time: a table
    /// evaluated during constant folding leaves the arms it folded unexecuted,
    /// and an arm no test ever runs is an arm nothing would notice going wrong
    /// if it later stopped being const.
    #[test]
    fn every_vocabulary_variant_is_spelled_by_the_running_program() {
        for (value, name) in CLOCK_QUALITIES {
            assert_eq!(clock_quality_keyword(value), name);
        }
        for (value, name) in PRINCIPAL_KINDS {
            assert_eq!(principal_kind_keyword(value), name);
        }
        for (value, name) in SELECTION_SOURCES {
            assert_eq!(selection_source_keyword(value), name);
        }
        for (value, name) in ASSURANCES {
            assert_eq!(assurance_keyword(value), name);
        }
        for (value, name) in INTERFACES {
            assert_eq!(interface_keyword(value), name);
        }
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
