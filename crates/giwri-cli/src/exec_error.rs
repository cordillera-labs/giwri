//! Located rejections raised while composing `giwri-exec` into `awaken`,
//! `capture`, and `publish`: entry selection, the dataflow this CLI resolves
//! itself while walking the graph, sandbox availability, and the execution,
//! Capture, and Publish infrastructure failures those crates report.
//!
//! Every variant follows the same house style as [`crate::cli_error::CliError`]:
//! a located message naming the construct that failed. Foreign error types this
//! crate does not own (`giwri-exec`, `giwri-sandbox`, `giwri-store`) are carried
//! as their rendered `Display` text rather than the value itself, matching
//! [`crate::cli_error::CliErrorKind::UnreadableFile`]'s existing precedent for a
//! wrapped error that is not `Clone`/`Eq`.

use std::fmt;

/// What this CLI's own execution composition rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecErrorKind {
    /// `--entry` named something this Ritual does not declare as an entry.
    UndeclaredEntry(String),
    /// This Ritual declares several entries and none was selected.
    NoEntrySelected(Vec<String>),
    /// `--entry` was given a value that is not a valid authored name.
    InvalidEntryName(String),
    /// The graph declares a producer this traversal cannot route through: V1
    /// has no runtime expansion, so a Gather ends an `awaken` invocation here
    /// rather than mid-execution.
    UndecidableProducer(String),
    /// The derived edges admit no order to walk. Validation rejects cycles,
    /// so reaching this from a validated graph would itself be a bug.
    GraphUnorderable(String),
    /// An `evidence-from` input binding was routed. Recovery dataflow from
    /// retained failure evidence is not implemented by this slice; only
    /// ordinary `from` (`resolved`) inputs are.
    UnsupportedEvidenceInput { producer: String, consumer: String },
    /// A `collection` slot was routed into a downstream input. This slice
    /// resolves `file`/`tree` dataflow only.
    UnsupportedCollectionInput { producer: String, slot: String },
    /// A `from = "project.capture"` input was routed. This slice's Awaken
    /// composition does not perform or bind an initial project Capture.
    UnsupportedProjectCaptureInput { consumer: String },
    /// The declared inputs of one Activation could not be composed into one
    /// coherent execution view.
    InputResolution(String),
    /// The declared inputs of one Activation contradict each other.
    InputConflicted(String),
    /// The private execution view could not be staged.
    ExecutionStaging(String),
    /// A Waking could not be made authoritative.
    ExecutionAuthorization(String),
    /// An authorized Waking's outcome could not be observed.
    ExecutionUnobserved(String),
    /// An NDJSON event could not be written to the requested `--events`
    /// stream. A streamed invocation promises every authoritative fact as a
    /// line, so a sink that will not take one fails the invocation rather
    /// than letting it report success over a truncated stream.
    EventStream(String),
    /// Kernel-enforced isolation is unavailable on this host and
    /// `--unsandboxed` was not given.
    SandboxUnavailable(String),
    /// The packaged sandbox helper is not one the host will confine — it is a
    /// symlink, not root-owned, or writable by an unprivileged user — so it is
    /// refused as a tamper indicator rather than trusted to isolate a payload.
    SandboxHelperUnauthenticated(String),
    /// The mutable project root could not be observed truthfully.
    CaptureObservation(String),
    /// A Capture observation could not be canonicalized.
    CaptureEncoding(String),
    /// A Capture observation could not become durable or authoritative.
    CaptureStorage(String),
    /// The immutable tree named for Publish could not be fully produced.
    PublishSource(String),
    /// The Publish destination could not be inspected.
    PublishDestination(String),
    /// A Publish attempt could not be canonicalized.
    PublishEncoding(String),
    /// A Publish attempt could not become durable or authoritative.
    PublishStorage(String),
    /// The `<tree-digest>` argument to `publish` does not name a value.
    MalformedTreeDigest(String),
    /// `why waking`/`why activation`/`why input-conflict`: the given value is
    /// not a durable observation identity at all.
    MalformedObservationId {
        /// What kind of identity the question wanted.
        expected: &'static str,
        /// What was given.
        value: String,
    },
    /// `why waking`: no admitted Waking record names this attempt.
    UnknownWaking(String),
    /// `why activation`: no admitted record mentions this Activation.
    UnknownActivation(String),
    /// The given identity names a recorded fact of a family the question is
    /// not about — a Waking handed to `why activation`, or the reverse.
    RecordKindMismatch {
        /// The identity that was given.
        value: String,
        /// The kind the question is about.
        asked: &'static str,
        /// The kind the recorded facts say it actually is.
        found: &'static str,
    },
    /// `why input-conflict`: the Activation exists and no contradiction
    /// terminalized it.
    ActivationNotConflicted {
        /// The Activation that was asked about.
        activation: String,
        /// The frontier row its recorded facts put it on instead.
        state: &'static str,
    },
    /// Recorded history could not be read back, so no question about it can be
    /// answered truthfully.
    UnreadableRecordedHistory(String),
    /// The shared engine substrate beneath `--project` could not be opened.
    Storage(String),
}

impl fmt::Display for ExecErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UndeclaredEntry(name) => {
                write!(f, "'{name}' is not a declared entry of this Ritual")
            }
            Self::NoEntrySelected(declared) => write!(
                f,
                "this Ritual declares {} entries and an invocation must select at least one of: {}",
                declared.len(),
                declared.join(", ")
            ),
            Self::InvalidEntryName(message) => {
                write!(f, "'--entry' is not a valid name: {message}")
            }
            Self::UndecidableProducer(name) => write!(
                f,
                "'{name}' is not a Summon, and only a Summon reaches a terminal disposition \
                 awaken can route on"
            ),
            Self::GraphUnorderable(remaining) => {
                write!(f, "the derived edges admit no order over {remaining}")
            }
            Self::UnsupportedEvidenceInput { producer, consumer } => write!(
                f,
                "'{consumer}' routes an evidence-from input from '{producer}', which this slice \
                 does not resolve"
            ),
            Self::UnsupportedCollectionInput { producer, slot } => write!(
                f,
                "'{producer}.{slot}' is a collection slot, which this slice does not route into \
                 a downstream input"
            ),
            Self::UnsupportedProjectCaptureInput { consumer } => write!(
                f,
                "'{consumer}' routes an input from 'project.capture', which this Awaken \
                 composition does not bind"
            ),
            Self::InputResolution(message) => write!(f, "input resolution failed: {message}"),
            Self::InputConflicted(message) => {
                write!(f, "the declared inputs contradict: {message}")
            }
            Self::EventStream(message) => write!(f, "could not write an NDJSON event: {message}"),
            Self::SandboxUnavailable(message) => write!(
                f,
                "kernel-enforced isolation is unavailable on this host: {message}; pass \
                 --unsandboxed to run without it, or provide a host that supports user, mount, \
                 and PID namespaces plus Landlock"
            ),
            Self::SandboxHelperUnauthenticated(message) => write!(
                f,
                "the packaged sandbox helper is not one this host will confine: {message}; a \
                 packaged helper must be a root-owned, non-symlink file no unprivileged user can \
                 replace, or a payload could run outside the kernel boundary"
            ),
            // Every one of these wraps a foreign crate's own, already
            // located `Display` rendering (the executor, sandbox, Capture,
            // and Publish infrastructure failures this module composes),
            // and this module adds nothing beyond `ExecError`'s own
            // location prefix, so one rendering serves all of them.
            Self::ExecutionStaging(message)
            | Self::ExecutionAuthorization(message)
            | Self::ExecutionUnobserved(message)
            | Self::CaptureObservation(message)
            | Self::CaptureEncoding(message)
            | Self::CaptureStorage(message)
            | Self::PublishSource(message)
            | Self::PublishDestination(message)
            | Self::PublishEncoding(message)
            | Self::PublishStorage(message) => write!(f, "{message}"),
            Self::MalformedTreeDigest(message) => {
                write!(f, "'<tree-digest>' does not name a value: {message}")
            }
            Self::MalformedObservationId { expected, value } => write!(
                f,
                "'{value}' does not name a durable observation: {expected} identities are \
                 version 7 UUIDs"
            ),
            Self::UnknownWaking(id) => {
                write!(f, "no recorded Waking is identified by '{id}'")
            }
            Self::UnknownActivation(id) => {
                write!(
                    f,
                    "no recorded fact mentions an Activation identified by '{id}'"
                )
            }
            Self::RecordKindMismatch {
                value,
                asked,
                found,
            } => write!(
                f,
                "'{value}' identifies a recorded fact of the {found} family, and this question \
                 is about the {asked} family"
            ),
            Self::ActivationNotConflicted { activation, state } => write!(
                f,
                "no input-conflict fact terminalized Activation '{activation}'; its recorded \
                 facts leave it '{state}'"
            ),
            Self::UnreadableRecordedHistory(message) => {
                write!(f, "recorded history could not be read: {message}")
            }
            Self::Storage(message) => write!(f, "could not open the engine substrate: {message}"),
        }
    }
}

/// A rejection of an `awaken`/`capture`/`publish` invocation, located at the
/// construct that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecError {
    location: String,
    kind: ExecErrorKind,
}

impl ExecError {
    #[must_use]
    pub fn new(location: impl Into<String>, kind: ExecErrorKind) -> Self {
        Self {
            location: location.into(),
            kind,
        }
    }

    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &ExecErrorKind {
        &self.kind
    }
}

impl fmt::Display for ExecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for ExecError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_errors_render_their_location_and_kind() {
        let error = ExecError::new("--entry", ExecErrorKind::UndeclaredEntry("x".to_owned()));
        assert_eq!(error.location(), "--entry");
        assert_eq!(
            error.kind(),
            &ExecErrorKind::UndeclaredEntry("x".to_owned())
        );
        assert_eq!(
            error.to_string(),
            "--entry: 'x' is not a declared entry of this Ritual"
        );
    }

    #[test]
    fn every_exec_error_kind_has_a_stable_message() {
        let cases: Vec<(ExecErrorKind, &str)> = vec![
            (
                ExecErrorKind::NoEntrySelected(vec!["a".to_owned(), "b".to_owned()]),
                "this Ritual declares 2 entries and an invocation must select at least one of: a, b",
            ),
            (
                ExecErrorKind::InvalidEntryName("empty".to_owned()),
                "'--entry' is not a valid name: empty",
            ),
            (
                ExecErrorKind::UndecidableProducer("gather".to_owned()),
                "'gather' is not a Summon, and only a Summon reaches a terminal disposition \
                 awaken can route on",
            ),
            (
                ExecErrorKind::GraphUnorderable("a, b".to_owned()),
                "the derived edges admit no order over a, b",
            ),
            (
                ExecErrorKind::UnsupportedEvidenceInput {
                    producer: "build".to_owned(),
                    consumer: "diagnose".to_owned(),
                },
                "'diagnose' routes an evidence-from input from 'build', which this slice does \
                 not resolve",
            ),
            (
                ExecErrorKind::UnsupportedCollectionInput {
                    producer: "list".to_owned(),
                    slot: "items".to_owned(),
                },
                "'list.items' is a collection slot, which this slice does not route into a \
                 downstream input",
            ),
            (
                ExecErrorKind::UnsupportedProjectCaptureInput {
                    consumer: "fetch".to_owned(),
                },
                "'fetch' routes an input from 'project.capture', which this Awaken composition \
                 does not bind",
            ),
            (
                ExecErrorKind::InputResolution("bad".to_owned()),
                "input resolution failed: bad",
            ),
            (
                ExecErrorKind::InputConflicted("bad".to_owned()),
                "the declared inputs contradict: bad",
            ),
            (ExecErrorKind::ExecutionStaging("bad".to_owned()), "bad"),
            (
                ExecErrorKind::ExecutionAuthorization("bad".to_owned()),
                "bad",
            ),
            (ExecErrorKind::ExecutionUnobserved("bad".to_owned()), "bad"),
            (
                ExecErrorKind::EventStream("bad".to_owned()),
                "could not write an NDJSON event: bad",
            ),
            (
                ExecErrorKind::SandboxUnavailable("no landlock".to_owned()),
                "kernel-enforced isolation is unavailable on this host: no landlock; pass \
                 --unsandboxed to run without it, or provide a host that supports user, mount, \
                 and PID namespaces plus Landlock",
            ),
            (
                ExecErrorKind::SandboxHelperUnauthenticated("world-writable".to_owned()),
                "the packaged sandbox helper is not one this host will confine: world-writable; a \
                 packaged helper must be a root-owned, non-symlink file no unprivileged user can \
                 replace, or a payload could run outside the kernel boundary",
            ),
            (ExecErrorKind::CaptureObservation("bad".to_owned()), "bad"),
            (ExecErrorKind::CaptureEncoding("bad".to_owned()), "bad"),
            (ExecErrorKind::CaptureStorage("bad".to_owned()), "bad"),
            (ExecErrorKind::PublishSource("bad".to_owned()), "bad"),
            (ExecErrorKind::PublishDestination("bad".to_owned()), "bad"),
            (ExecErrorKind::PublishEncoding("bad".to_owned()), "bad"),
            (ExecErrorKind::PublishStorage("bad".to_owned()), "bad"),
            (
                ExecErrorKind::MalformedTreeDigest("bad".to_owned()),
                "'<tree-digest>' does not name a value: bad",
            ),
            (
                ExecErrorKind::Storage("bad".to_owned()),
                "could not open the engine substrate: bad",
            ),
        ];
        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    /// The `why` family's recorded-history rejections state which identity
    /// failed and, for a family mismatch, both kinds involved.
    #[test]
    fn every_recorded_history_exec_error_kind_has_a_stable_message() {
        let cases: Vec<(ExecErrorKind, &str)> = vec![
            (
                ExecErrorKind::MalformedObservationId {
                    expected: "Waking",
                    value: "nope".to_owned(),
                },
                "'nope' does not name a durable observation: Waking identities are version 7 \
                 UUIDs",
            ),
            (
                ExecErrorKind::UnknownWaking("018f".to_owned()),
                "no recorded Waking is identified by '018f'",
            ),
            (
                ExecErrorKind::UnknownActivation("018f".to_owned()),
                "no recorded fact mentions an Activation identified by '018f'",
            ),
            (
                ExecErrorKind::RecordKindMismatch {
                    value: "018f".to_owned(),
                    asked: "Activation",
                    found: "Waking",
                },
                "'018f' identifies a recorded fact of the Waking family, and this question is \
                 about the Activation family",
            ),
            (
                ExecErrorKind::ActivationNotConflicted {
                    activation: "018f".to_owned(),
                    state: "resolved",
                },
                "no input-conflict fact terminalized Activation '018f'; its recorded facts \
                 leave it 'resolved'",
            ),
            (
                ExecErrorKind::UnreadableRecordedHistory("bad".to_owned()),
                "recorded history could not be read: bad",
            ),
        ];
        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }
}
