//! The versioned text protocol the engine and the helper speak.
//!
//! Two directions, one encoding. The engine writes stage 1 a request on its
//! standard input; stage 1 writes the identical request, restaged, to the
//! standard input of the stage-2 process it re-executes; stage 2 writes a
//! payload-started marker the moment its payload exists, then one report back
//! on its standard output. Nothing else crosses the boundary — no shared
//! file, no environment channel, no ambient inheritance — which is what makes
//! the whole authorization inspectable as text and testable without a kernel.
//!
//! # Why the request travels on a pipe rather than in `argv`
//!
//! Protocol version 1 handed the request to the helper as `argv[1]`, which is
//! world-readable through `/proc/<pid>/cmdline` for the life of the process.
//! That was survivable while a request carried only non-secret authorization,
//! and it stopped being survivable the moment
//! `docs/runtime-environment-and-secret-semantics.md` §8's ephemeral secret
//! delivery had to reach a sandboxed payload: a delivered credential in `argv`
//! is a credential published to every process on the host. A pipe is private to
//! the two ends that hold it, so version 2 moves the whole request there rather
//! than carrying a second, differently-shaped channel beside the first.
//!
//! # Why the Runtime projection claimed no protocol revision
//!
//! `runtime` names the resolved Runtime realization's userspace, and a request
//! that carries none is byte-identical to the ones version 2 already carried —
//! which every bootstrap-realization Waking still produces. The transport,
//! the header, the escaping, and every other field are unchanged, so the
//! move version 1 → 2 made (a request that could no longer safely travel in
//! `argv`) has no counterpart here.
//!
//! What makes adding it safe rather than merely convenient is the decoder's
//! closed vocabulary: an unrecognized line is
//! [`ProtocolError::Field`] and nothing else. A helper of an older build
//! handed a request carrying `runtime` therefore refuses at
//! [`SetupStep::ProtocolDecode`] before it has created a single namespace. The
//! failure mode a version bump exists to prevent — a helper silently ignoring
//! authority it does not understand and running the payload in a sandbox
//! missing its whole base userspace — is unreachable by construction.
//!
//! # Stop-control frame (codec only)
//!
//! The active launch path remains protocol v6. This module also defines a
//! version-7 outer request frame: a v7 header, a bounded byte count, then the
//! existing complete v6 request body. Newline-delimited coordinator-to-helper
//! `control stop` frames follow that body (stage 1 may relay them to stage 2).
//! A v6 helper rejects the outer header before setup; a v7
//! reader can consume the length-delimited request and continue reading control
//! frames. The helper and engine do not yet use this codec, and no runtime stop
//! or grace-period behavior is claimed here. The provisional fixed grace is
//! five seconds; the durable stop-claim ordering is not wired into this codec.
//!
//! # The payload-started marker
//!
//! The marker is a phase boundary rather than an outcome. A helper can die
//! without reporting — killed, or ended by the engine's backstop — and the
//! engine then has to decide whether what died was a running Waking or the
//! setup that would have created one. The marker is the recorded fact that
//! decides it: written and flushed immediately after a successful payload
//! spawn, before supervision begins, so its absence means no payload ever
//! started and no terminal fact may be fabricated for it.
//!
//! # Secret fields
//!
//! `secret-env` and `secret-file` carry values, and nothing else in this module
//! does. Their decode arms therefore never echo the offending line into a
//! [`ProtocolError`]: an error message is exactly the kind of place a
//! credential ends up in a log. That holds for a line of the wrong shape as
//! much as for a field of the wrong content, so a secret-bearing keyword is
//! recognized before the general dispatch that would have quoted it.
//!
//! # Why the version line is defensive rather than decorative
//!
//! Stage 1 re-executes *the same binary path*, so a helper of a foreign build
//! can only appear if that path was replaced between the engine's launch and
//! the re-exec, or if an engine was pointed at a helper it does not ship with.
//! Both are installation faults that would otherwise present as an inexplicable
//! mount failure. A build fingerprint in the header turns them into
//! [`crate::UnavailableReason::HelperProtocolMismatch`] at the first line read.
//!
//! # Escaping
//!
//! Fields are space-separated, so a space inside a field is escaped rather than
//! quoted: `\\` for a backslash, `\s` for a space, and `\n`, `\r`, `\t` for the
//! three whitespace characters that would otherwise break the line structure.
//! Unescaping refuses anything else, which is what keeps a malformed request
//! from being silently read as a differently-shaped valid one.

use crate::boundary::TerminalOutcome;
use crate::failure::{SandboxError, SetupStage, SetupStep, Unavailability, UnavailableReason};
use crate::spec::{
    CacheMount, DeliveredSecret, InputRouting, NetworkAuthority, OutputRouting, ResourceCeiling,
    RuntimeProjection, SandboxSpec, ScopeGrant, SecretDelivery, SharedMemoryBound, Writability,
};
use giwri_grammar::{CacheName, NameService, ViewPath};
use std::collections::BTreeMap;
use std::fmt;
use std::io::BufRead;
use std::path::PathBuf;
use std::time::Duration;
use zeroize::Zeroizing;

/// The protocol revision this build speaks.
///
/// Revision 2 moved the request from `argv[1]` to the standard-input pipe so
/// a delivered secret is never published through `/proc/<pid>/cmdline`;
/// revision 3 added the payload-started marker between the request and the
/// report; revision 4 introduced the fixed non-root payload-identity boundary;
/// revision 8 gives every payload the home facility and GIWRI's generated
/// `/etc`, and carries whether the Runtime chose the realization's own name
/// service instead. (Revision 7 is the stop-control framing's own number,
/// which wraps a request of this one.) Revision 9 backs the scratch surface
/// with a host directory the request names, bound in place of a tmpfs, and
/// drops the tmpfs's `scratch-bytes`/`scratch-entries` bound, which the
/// engine's watchdog now holds. A helper of revision 8 would mount a bounded
/// tmpfs where the engine is watching a directory, so the two must not meet:
/// the version says so at the first line rather than leaving it to the
/// closed field vocabulary. Revision 10 carries the optional namespace-root
/// payload identity. Revision 11 carries the bound on the payload's
/// private `/dev/shm`.
pub const PROTOCOL_VERSION: u32 = 11;

/// The build both ends must agree on.
pub const BUILD_FINGERPRINT: &str = concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION"));

const REQUEST_HEADER: &str = "GIWRI-SANDBOX-REQUEST";
const REPORT_HEADER: &str = "GIWRI-SANDBOX-REPORT";
const PAYLOAD_STARTED_HEADER: &str = "GIWRI-SANDBOX-PAYLOAD-STARTED";

/// The independently framed stop-control request revision. Legacy one-shot
/// requests continue to use [`PROTOCOL_VERSION`].
pub const STOP_CONTROL_PROTOCOL_VERSION: u32 = 7;

/// Maximum byte length of the nested legacy request in a framed v7 request.
pub const STOP_REQUEST_MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Provisional fixed grace between v7's stop request and forced termination.
/// The durable stop claim, not delivery of this frame, decides cancellation.
pub const STOP_REQUEST_GRACE: Duration = Duration::from_secs(5);

const MAX_CONTROL_LINE_BYTES: usize = 128;

/// The currently registered v7 coordinator-to-helper control messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperControl {
    /// Begin graceful termination before the caller's fixed grace expires.
    Stop,
}

/// Why a message could not be read as the protocol this build speaks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    /// The first line does not begin the expected message.
    Header {
        /// What the header line should have started with.
        expected: &'static str,
        /// What was found, truncated to the first line.
        found: String,
    },
    /// The message announces a protocol revision this build does not speak.
    Version {
        /// The revision this build speaks.
        expected: u32,
        /// The revision announced.
        found: String,
    },
    /// The message announces a build this one does not match.
    Build {
        /// The fingerprint this build carries.
        expected: &'static str,
        /// The fingerprint announced.
        found: String,
    },
    /// A line could not be read.
    Field {
        /// The offending line.
        line: String,
        /// Why it could not be read.
        detail: String,
    },
    /// A required field never appeared.
    Missing {
        /// The field that should have been there.
        field: &'static str,
    },
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Header { expected, found } => {
                write!(f, "expected a {expected} header, found {found:?}")
            }
            Self::Version { expected, found } => write!(
                f,
                "sandbox protocol {found:?} is not the {expected} this build speaks"
            ),
            Self::Build { expected, found } => write!(
                f,
                "sandbox helper build {found:?} is not the {expected} this build ships"
            ),
            Self::Field { line, detail } => write!(f, "{line:?} could not be read: {detail}"),
            Self::Missing { field } => write!(f, "the {field} field is required"),
        }
    }
}

impl std::error::Error for ProtocolError {}

impl ProtocolError {
    /// The unavailability a report this build cannot read diagnoses.
    ///
    /// Every protocol refusal is an installation fault rather than a host
    /// facility being absent, so all of them classify the same way, and the
    /// diagnosis carries which refusal it actually was.
    #[must_use]
    pub fn as_unavailability(&self) -> Unavailability {
        Unavailability::new(UnavailableReason::HelperProtocolMismatch, self.to_string())
    }
}

fn field(line: &str, detail: impl Into<String>) -> ProtocolError {
    ProtocolError::Field {
        line: line.to_owned(),
        detail: detail.into(),
    }
}

/// Reads one bounded UTF-8 line, preserving its trailing newline.
///
/// `fill_buf` is consumed a chunk at a time so even a hostile peer cannot make
/// the line allocation exceed `maximum` before the refusal is reached.
fn bounded_line<R: BufRead>(
    reader: &mut R,
    maximum: usize,
    label: &'static str,
) -> Result<Option<String>, ProtocolError> {
    let mut bytes = Vec::new();
    loop {
        let (count, ended) = {
            let available = reader
                .fill_buf()
                .map_err(|error| field(label, format!("could not read {label}: {error}")))?;
            if available.is_empty() {
                if bytes.is_empty() {
                    return Ok(None);
                }
                return Err(field(label, format!("truncated {label} line")));
            }
            let count = available
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(available.len(), |index| index + 1);
            if bytes.len().saturating_add(count) > maximum {
                return Err(field(
                    label,
                    format!("{label} line exceeds {maximum} bytes"),
                ));
            }
            bytes.extend_from_slice(&available[..count]);
            (count, bytes.last() == Some(&b'\n'))
        };
        reader.consume(count);
        if ended {
            return String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| field(label, format!("{label} line is not UTF-8")));
        }
    }
}

fn control_header<R: BufRead>(reader: &mut R) -> Result<(), ProtocolError> {
    let line = bounded_line(reader, MAX_CONTROL_LINE_BYTES, "v7 header")?.ok_or(
        ProtocolError::Header {
            expected: REQUEST_HEADER,
            found: String::new(),
        },
    )?;
    control_header_line(&line)
}

fn control_header_line(line: &str) -> Result<(), ProtocolError> {
    let Some(line) = line.strip_suffix('\n') else {
        return Err(field(line, "the v7 header must end with a newline"));
    };
    let mut parts = line.split(' ');
    if parts.next() != Some(REQUEST_HEADER) {
        return Err(ProtocolError::Header {
            expected: REQUEST_HEADER,
            found: line.to_owned(),
        });
    }
    let version = parts.next().unwrap_or_default();
    if version.parse::<u32>() != Ok(STOP_CONTROL_PROTOCOL_VERSION) {
        return Err(ProtocolError::Version {
            expected: STOP_CONTROL_PROTOCOL_VERSION,
            found: version.to_owned(),
        });
    }
    let build = parts.next().unwrap_or_default();
    if build != BUILD_FINGERPRINT {
        return Err(ProtocolError::Build {
            expected: BUILD_FINGERPRINT,
            found: build.to_owned(),
        });
    }
    if parts.next().is_some() {
        return Err(field(line, "the v7 header has extra fields"));
    }
    Ok(())
}

/// Renders a field so the line structure survives any content.
fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(escaped_len(value));
    escape_into(&mut escaped, value);
    escaped
}

/// Renders `value` escaped onto the end of `out`.
///
/// Secret-bearing fields take this path rather than [`escape`]: it mints no
/// intermediate `String`, so the only buffer their plaintext ever reaches is
/// the caller's, which is the buffer that clears itself.
fn escape_into(out: &mut String, value: &str) {
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            ' ' => out.push_str("\\s"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
}

/// The length [`escape_into`] will append for `value`, without escaping it.
///
/// The escape table rewrites five characters into two ASCII bytes each and
/// leaves every other character at its own UTF-8 width, so the rendered length
/// is exact rather than an estimate. `encode_request` reserves by it.
fn escaped_len(value: &str) -> usize {
    value
        .chars()
        .map(|character| match character {
            '\\' | ' ' | '\n' | '\r' | '\t' => 2,
            other => other.len_utf8(),
        })
        .sum()
}

/// Reads a rendered field back, refusing any escape this protocol never emits.
fn unescape(value: &str) -> Result<String, String> {
    let mut plain = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            plain.push(character);
            continue;
        }
        match characters.next() {
            Some('\\') => plain.push('\\'),
            Some('s') => plain.push(' '),
            Some('n') => plain.push('\n'),
            Some('r') => plain.push('\r'),
            Some('t') => plain.push('\t'),
            Some(other) => return Err(format!("\\{other} is not an escape this protocol emits")),
            None => return Err("a field ends in a dangling backslash".to_owned()),
        }
    }
    Ok(plain)
}

fn header_line(header: &'static str) -> String {
    format!("{header} {PROTOCOL_VERSION} {BUILD_FINGERPRINT}")
}

fn read_header<'a>(
    text: &'a str,
    header: &'static str,
) -> Result<std::str::Lines<'a>, ProtocolError> {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    let mut parts = first.split(' ');
    if parts.next() != Some(header) {
        return Err(ProtocolError::Header {
            expected: header,
            found: first.to_owned(),
        });
    }
    let version = parts.next().unwrap_or_default();
    if version.parse::<u32>() != Ok(PROTOCOL_VERSION) {
        return Err(ProtocolError::Version {
            expected: PROTOCOL_VERSION,
            found: version.to_owned(),
        });
    }
    let build = parts.next().unwrap_or_default();
    if build != BUILD_FINGERPRINT {
        return Err(ProtocolError::Build {
            expected: BUILD_FINGERPRINT,
            found: build.to_owned(),
        });
    }
    Ok(lines)
}

fn absolute_path(line: &str, value: &str) -> Result<PathBuf, ProtocolError> {
    let plain = unescape(value).map_err(|detail| field(line, detail))?;
    let path = PathBuf::from(plain);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(field(line, "the path is not absolute"))
    }
}

/// Refuses a secret-bearing `shape` without reproducing any of it.
///
/// Every other decode arm reports the whole offending line, which is the most
/// useful diagnosis there is. Here it would be the most dangerous one, so the
/// refusal names what was being read and nothing of its content.
fn redacted(shape: &'static str, detail: impl Into<String>) -> ProtocolError {
    ProtocolError::Field {
        line: format!("<a secret-bearing {shape}, not quoted>"),
        detail: detail.into(),
    }
}

/// Reads one field of a secret-bearing line, refusing without quoting it.
fn secret_field(value: &str) -> Result<String, ProtocolError> {
    unescape(value).map_err(|detail| redacted("field", detail))
}

/// The delivery the decoded secret fields describe.
fn secret_delivery(
    facility: Option<ViewPath>,
    files: BTreeMap<String, DeliveredSecret>,
    environment: BTreeMap<String, DeliveredSecret>,
) -> SecretDelivery {
    let delivery = SecretDelivery::none().telling(environment).writing(files);
    match facility {
        Some(facility) => delivery.at_facility(facility),
        None => delivery,
    }
}

fn view_path(line: &str, value: &str) -> Result<ViewPath, ProtocolError> {
    let plain = unescape(value).map_err(|detail| field(line, detail))?;
    ViewPath::new(plain).map_err(|error| field(line, error.to_string()))
}

fn number<T: std::str::FromStr>(
    line: &str,
    value: &str,
    subject: &str,
) -> Result<T, ProtocolError> {
    value
        .parse()
        .map_err(|_| field(line, format!("{value:?} is not a {subject}")))
}

fn input_routing(line: &str, parts: &[&str]) -> Result<InputRouting, ProtocolError> {
    match parts {
        ["null"] => Ok(InputRouting::Null),
        ["file", path] => Ok(InputRouting::File(absolute_path(line, path)?)),
        _ => Err(field(line, "the routing names no source")),
    }
}

fn encode_input_routing(value: &InputRouting) -> String {
    match value {
        InputRouting::File(path) => {
            format!("stdin file {}", escape(&path.display().to_string()))
        }
        InputRouting::Null => "stdin null".to_owned(),
    }
}

fn routing(line: &str, parts: &[&str]) -> Result<OutputRouting, ProtocolError> {
    match parts {
        ["discard"] => Ok(OutputRouting::Discard),
        ["file", path] => Ok(OutputRouting::File(absolute_path(line, path)?)),
        ["pipe", path] => Ok(OutputRouting::Pipe(absolute_path(line, path)?)),
        _ => Err(field(line, "the routing names no destination")),
    }
}

fn encode_routing(keyword: &str, value: &OutputRouting) -> String {
    match value.path() {
        Some(path) => format!(
            "{keyword} {} {}",
            value.keyword(),
            escape(&path.to_string_lossy())
        ),
        None => format!("{keyword} {}", value.keyword()),
    }
}

/// Joins rendered lines into a message, with the terminating newline every
/// line carries.
fn message(lines: &[String]) -> String {
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// Renders `spec` as the request `stage` should act on.
///
/// # Errors
///
/// Returns [`SandboxError::Refused`] when the specification cannot be realized;
/// the encoding never invents an authorization the specification did not carry.
pub fn encode_request(
    spec: &SandboxSpec,
    stage: SetupStage,
) -> Result<Zeroizing<String>, SandboxError> {
    spec.validate()?;
    spec.validate_scratch()?;
    let shared_memory = spec.validate_shared_memory()?;
    let mut lines = vec![
        header_line(REQUEST_HEADER),
        format!("stage {}", stage.keyword()),
        format!("root {}", escape(&spec.sandbox_root().to_string_lossy())),
    ];
    // Before the scopes, because the wire order is the order the helper applies
    // them and the realization's base userspace is what everything else is
    // layered over.
    for projection in spec.runtime() {
        lines.push(format!(
            "runtime {} {}",
            escape(&projection.target().to_string_lossy()),
            escape(&projection.source().to_string_lossy()),
        ));
    }
    for scope in spec.scopes() {
        lines.push(format!(
            "scope {} {} {}",
            scope.writability().keyword(),
            escape(&scope.view_path().to_authored()),
            escape(&scope.host_path().to_string_lossy()),
        ));
    }
    // After the scopes, because a cache is mounted over the view the scopes
    // built, and the wire order is the order the helper applies them.
    for cache in spec.caches() {
        lines.push(format!(
            "cache {} {} {} {} {} {}",
            cache.cache(),
            escape(&cache.view_path().to_authored()),
            escape(&cache.lower().to_string_lossy()),
            escape(&cache.upper().to_string_lossy()),
            escape(&cache.work().to_string_lossy()),
            escape(&cache.fallback().to_string_lossy()),
        ));
    }
    lines.push(format!("network {}", spec.network().keyword()));
    if spec.payload_identity() == giwri_grammar::PayloadIdentity::Root {
        lines.push("identity root".to_owned());
    }
    lines.push(format!(
        "timeout-ms {}",
        u64::try_from(spec.timeout().as_millis()).unwrap_or(u64::MAX)
    ));
    for (ceiling, value) in spec.ceilings() {
        lines.push(format!("rlimit {} {value}", ceiling.keyword()));
    }
    // `validate_scratch` above refused a specification naming no directory.
    if let Some(directory) = spec.scratch_directory() {
        lines.push(format!("scratch {}", escape(&directory.to_string_lossy())));
    }
    lines.push(format!(
        "shared-memory {} {}",
        shared_memory.bytes(),
        shared_memory.entries()
    ));
    for (name, value) in spec.environment() {
        lines.push(format!("env {} {}", escape(name), escape(value)));
    }
    // Only the departure from the default crosses: the template itself is
    // this crate's constant, and both ends are the same build.
    if spec.name_service() == NameService::Realization {
        lines.push(format!(
            "name-service {}",
            NameService::Realization.keyword()
        ));
    }
    if let Some(facility) = spec.secrets().facility() {
        lines.push(format!(
            "secret-facility {}",
            escape(&facility.to_authored())
        ));
    }
    // The secret-bearing lines belong here in the wire order, and they are the
    // only lines never rendered into a `String` of their own: they are written
    // straight into the returned buffer below. So the lines that follow them
    // are rendered now and appended after them.
    let mut tail = vec![
        format!(
            "workdir {}",
            escape(&spec.working_directory().to_authored())
        ),
        encode_input_routing(spec.stdin()),
        encode_routing("stdout", spec.stdout()),
        encode_routing("stderr", spec.stderr()),
    ];
    for argument in spec.argv() {
        tail.push(format!("arg {}", escape(argument)));
    }

    let secrets = spec.secrets();
    let length = lines
        .iter()
        .chain(tail.iter())
        .map(|line| line.len() + 1)
        .sum::<usize>()
        + secret_lines_len(SECRET_FILE_KEYWORD, secrets.files())
        + secret_lines_len(SECRET_ENV_KEYWORD, secrets.environment());
    // Reserved exactly, before the first secret byte is written. A `String`
    // that grew mid-message would copy what it already held into a fresh
    // allocation and free the old one unscrubbed — the plaintext-behind-a-
    // freed-pointer leak `Zeroizing` exists to prevent, reintroduced by the
    // growth itself. No test can observe that the allocator kept the freed
    // bytes, so the construction removes the question instead of asserting
    // about it: `escaped_len` predicts the rendered length exactly (proved by
    // test), nothing after this point can force a reallocation, and every
    // secret byte written lands in this one buffer, which clears itself on
    // drop.
    let mut text = Zeroizing::new(String::with_capacity(length));
    push_lines(&mut text, &lines);
    push_secret_lines(&mut text, SECRET_FILE_KEYWORD, secrets.files());
    push_secret_lines(&mut text, SECRET_ENV_KEYWORD, secrets.environment());
    push_lines(&mut text, &tail);
    Ok(text)
}

/// The keyword an ephemeral secret file is delivered under.
const SECRET_FILE_KEYWORD: &str = "secret-file";

/// The keyword a told secret environment entry is delivered under.
const SECRET_ENV_KEYWORD: &str = "secret-env";

/// Appends each already-rendered line, with the newline every line carries.
fn push_lines(text: &mut String, lines: &[String]) {
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
}

/// The exact length [`push_secret_lines`] will append for `secrets`.
fn secret_lines_len(keyword: &str, secrets: &BTreeMap<String, DeliveredSecret>) -> usize {
    secrets
        .iter()
        .map(|(name, value)| {
            // keyword, space, name, space, value, newline.
            keyword.len() + 2 + escaped_len(name) + escaped_len(value.expose_for_delivery()) + 1
        })
        .sum()
}

/// Renders each delivered secret as its wire line, directly onto `text`.
///
/// Every other field is rendered by `format!` into a `String` that is dropped
/// unscrubbed; a secret rendered that way would leave its plaintext in freed
/// heap. These lines are assembled a character at a time into the caller's
/// buffer so that no copy exists to leave behind.
fn push_secret_lines(
    text: &mut String,
    keyword: &str,
    secrets: &BTreeMap<String, DeliveredSecret>,
) {
    for (name, value) in secrets {
        text.push_str(keyword);
        text.push(' ');
        escape_into(text, name);
        text.push(' ');
        escape_into(text, value.expose_for_delivery());
        text.push('\n');
    }
}

/// Encodes a stop-capable v7 stream's initial request frame.
///
/// The outer v7 header and byte-counted frame are followed by the unchanged
/// v6 request encoding. This lets a v7 reader stop at the exact point where
/// later control lines begin. A stoppable launch uses it; every other launch
/// keeps the v6 one-shot request.
///
/// # Errors
///
/// Returns the same refusal as [`encode_request`], or refuses a nested request
/// above [`STOP_REQUEST_MAX_BYTES`].
pub fn encode_stop_control_request(
    spec: &SandboxSpec,
    stage: SetupStage,
) -> Result<Zeroizing<String>, SandboxError> {
    let request = encode_request(spec, stage)?;
    // A length beyond u64 saturates, and is refused as oversized below.
    let request_bytes = u64::try_from(request.len()).unwrap_or(u64::MAX);
    if request_bytes > STOP_REQUEST_MAX_BYTES {
        return Err(SandboxError::Refused(format!(
            "the stop request is {request_bytes} bytes, exceeding the {STOP_REQUEST_MAX_BYTES}-byte maximum"
        )));
    }
    let mut framed = Zeroizing::new(format!(
        "{REQUEST_HEADER} {STOP_CONTROL_PROTOCOL_VERSION} {BUILD_FINGERPRINT}\nrequest-bytes {request_bytes}\n"
    ));
    framed.push_str(request.as_str());
    Ok(framed)
}

/// Consumes a v7 initial request frame and leaves the reader at its control
/// stream. The framed body is decoded through the existing closed v6 reader.
///
/// # Errors
///
/// Refuses an unsupported header, malformed or oversized frame, truncated
/// body, or nested request that the v6 reader cannot verify.
pub fn decode_stop_control_request<R: BufRead>(
    reader: &mut R,
) -> Result<(SetupStage, SandboxSpec), ProtocolError> {
    control_header(reader)?;
    framed_request(reader)
}

/// Reads whichever request revision the stream begins with: a v6 one-shot
/// request, read to its end, or a v7 framed request, after which the reader
/// is left at its control stream. The answer says which, because only a v7
/// stream carries later control frames.
///
/// # Errors
///
/// Refuses what [`decode_request`] or [`decode_stop_control_request`] refuses.
pub fn decode_any_request<R: BufRead>(
    reader: &mut R,
) -> Result<(SetupStage, SandboxSpec, bool), ProtocolError> {
    let first = bounded_line(reader, MAX_CONTROL_LINE_BYTES, "request header")?.unwrap_or_default();
    if first.starts_with(&format!(
        "{REQUEST_HEADER} {STOP_CONTROL_PROTOCOL_VERSION} "
    )) {
        control_header_line(&first)?;
        let (stage, spec) = framed_request(reader)?;
        return Ok((stage, spec, true));
    }
    let mut text = Zeroizing::new(first);
    reader
        .read_to_string(&mut text)
        .map_err(|error| field("request", format!("the request could not be read: {error}")))?;
    let (stage, spec) = decode_request(&text)?;
    Ok((stage, spec, false))
}

fn framed_request<R: BufRead>(reader: &mut R) -> Result<(SetupStage, SandboxSpec), ProtocolError> {
    let line = bounded_line(reader, MAX_CONTROL_LINE_BYTES, "request length")?.ok_or(
        ProtocolError::Missing {
            field: "request-bytes",
        },
    )?;
    let content = line
        .strip_suffix('\n')
        .expect("bounded_line returns only newline-terminated lines");
    let length_text = content
        .strip_prefix("request-bytes ")
        .ok_or_else(|| field(content, "expected request-bytes length"))?;
    if length_text.is_empty() || !length_text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(field(
            content,
            "request length must be an unsigned decimal integer",
        ));
    }
    let request_bytes = length_text
        .parse::<u64>()
        .map_err(|_| field(content, "request length is out of range"))?;
    if request_bytes > STOP_REQUEST_MAX_BYTES {
        return Err(field(
            content,
            format!(
                "request frame of {request_bytes} bytes exceeds the {STOP_REQUEST_MAX_BYTES}-byte maximum"
            ),
        ));
    }
    // Bounded above by STOP_REQUEST_MAX_BYTES, so the length fits every
    // host's address space and the buffer is never larger than that bound.
    let capacity =
        usize::try_from(request_bytes).expect("a request bounded by 16 MiB fits in usize");
    let mut bytes = Zeroizing::new(vec![0; capacity]);
    reader
        .read_exact(bytes.as_mut_slice())
        .map_err(|error| field("request frame", format!("truncated request frame: {error}")))?;
    let request = std::str::from_utf8(&bytes)
        .map_err(|_| field("request frame", "nested request is not UTF-8"))?;
    decode_request(request)
}

/// Renders one v7 control frame.
#[must_use]
pub const fn encode_control_frame(control: HelperControl) -> &'static str {
    match control {
        HelperControl::Stop => "control stop\n",
    }
}

/// Reads the next v7 control frame, or `None` at clean end-of-stream.
///
/// # Errors
///
/// Refuses overlong, truncated, non-UTF-8, or unrecognized control lines.
pub fn read_control_frame<R: BufRead>(
    reader: &mut R,
) -> Result<Option<HelperControl>, ProtocolError> {
    let Some(line) = bounded_line(reader, MAX_CONTROL_LINE_BYTES, "control frame")? else {
        return Ok(None);
    };
    match line.as_str() {
        "control stop\n" => Ok(Some(HelperControl::Stop)),
        _ => Err(field(&line, "unknown control frame")),
    }
}

/// Reads a request back as the stage it addresses and the sandbox it describes.
///
/// # Errors
///
/// Returns [`ProtocolError`] when the text is not a request this build speaks,
/// carries a field it cannot read, or omits a required one.
#[allow(clippy::too_many_lines)]
pub fn decode_request(text: &str) -> Result<(SetupStage, SandboxSpec), ProtocolError> {
    let lines = read_header(text, REQUEST_HEADER)?;

    let mut stage = None;
    let mut root = None;
    let mut runtime = Vec::new();
    let mut scopes = Vec::new();
    let mut caches = Vec::new();
    let mut network = None;
    let mut identity = giwri_grammar::PayloadIdentity::User;
    let mut timeout = None;
    let mut ceilings = BTreeMap::new();
    let mut scratch = None;
    let mut shared_memory = None;
    let mut environment = BTreeMap::new();
    let mut facility = None;
    let mut name_service = NameService::Generated;
    let mut secret_files = BTreeMap::new();
    let mut secret_environment = BTreeMap::new();
    let mut working_directory = None;
    let mut stdin = None;
    let mut stdout = None;
    let mut stderr = None;
    let mut argv = Vec::new();

    for line in lines {
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split(' ').collect();
        match parts.as_slice() {
            ["stage", value] => {
                stage = Some(
                    SetupStage::from_keyword(value)
                        .ok_or_else(|| field(line, "no such isolation stage"))?,
                );
            }
            ["root", value] => root = Some(absolute_path(line, value)?),
            ["runtime", target, source] => runtime.push(RuntimeProjection::new(
                absolute_path(line, source)?,
                absolute_path(line, target)?,
            )),
            ["scope", authority, path, host] => {
                let writability = Writability::from_keyword(authority)
                    .ok_or_else(|| field(line, "no such scope authority"))?;
                scopes.push(ScopeGrant::new(
                    view_path(line, path)?,
                    absolute_path(line, host)?,
                    writability,
                ));
            }
            ["cache", name, path, lower, upper, work, fallback] => {
                caches.push(CacheMount::new(
                    CacheName::new(*name).map_err(|error| field(line, error.to_string()))?,
                    view_path(line, path)?,
                    absolute_path(line, lower)?,
                    absolute_path(line, upper)?,
                    absolute_path(line, work)?,
                    absolute_path(line, fallback)?,
                ));
            }
            ["network", value] => {
                network = Some(
                    NetworkAuthority::from_keyword(value)
                        .ok_or_else(|| field(line, "no such network authority"))?,
                );
            }
            ["identity", value] => {
                identity = match *value {
                    "user" => giwri_grammar::PayloadIdentity::User,
                    "root" => giwri_grammar::PayloadIdentity::Root,
                    _ => return Err(field(line, "no such payload identity")),
                };
            }
            ["timeout-ms", value] => {
                timeout = Some(Duration::from_millis(number(
                    line,
                    value,
                    "millisecond count",
                )?));
            }
            ["rlimit", name, value] => {
                let ceiling = ResourceCeiling::from_keyword(name)
                    .ok_or_else(|| field(line, "no such resource ceiling"))?;
                ceilings.insert(ceiling, number(line, value, "ceiling")?);
            }
            ["scratch", value] => scratch = Some(absolute_path(line, value)?),
            ["shared-memory", bytes, entries] => {
                shared_memory = Some(SharedMemoryBound::new(
                    number(line, bytes, "byte count")?,
                    number(line, entries, "entry count")?,
                ));
            }
            ["env", name, value] => {
                environment.insert(
                    unescape(name).map_err(|detail| field(line, detail))?,
                    unescape(value).map_err(|detail| field(line, detail))?,
                );
            }
            ["name-service", value] => {
                name_service = NameService::of_keyword(value)
                    .ok_or_else(|| field(line, "no such name-service source"))?;
            }
            ["secret-facility", value] => facility = Some(view_path(line, value)?),
            // The two arms below are the only ones carrying a value, and the
            // only ones whose refusal must not quote the line it came from.
            ["secret-file", name, value] => {
                secret_files.insert(
                    secret_field(name)?,
                    DeliveredSecret::new(secret_field(value)?),
                );
            }
            ["secret-env", name, value] => {
                secret_environment.insert(
                    secret_field(name)?,
                    DeliveredSecret::new(secret_field(value)?),
                );
            }
            // A secret-bearing line of any other shape must never reach the
            // catch-all below, which reports the line it could not read: a
            // wrong arity is exactly as capable of carrying a credential as a
            // wrong escape is, and an error message is where a credential ends
            // up in a log.
            ["secret-file" | "secret-env", ..] => {
                return Err(redacted("line", "a secret takes a name and a value"));
            }
            ["workdir", value] => working_directory = Some(view_path(line, value)?),
            ["stdin", rest @ ..] => stdin = Some(input_routing(line, rest)?),
            ["stdout", rest @ ..] => stdout = Some(routing(line, rest)?),
            ["stderr", rest @ ..] => stderr = Some(routing(line, rest)?),
            ["arg", value] => argv.push(unescape(value).map_err(|detail| field(line, detail))?),
            _ => return Err(field(line, "no such request field")),
        }
    }

    let spec = SandboxSpec::new(
        root.ok_or(ProtocolError::Missing { field: "root" })?,
        argv,
        timeout.ok_or(ProtocolError::Missing {
            field: "timeout-ms",
        })?,
    )
    .identifying_payload_as(identity)
    .projecting(runtime)
    .granting(scopes)
    .mounting_caches(caches)
    .reaching(network.ok_or(ProtocolError::Missing { field: "network" })?)
    .bounded_by(ceilings)
    .scratch_in(scratch.ok_or(ProtocolError::Missing { field: "scratch" })?)
    .sharing_memory(shared_memory.ok_or(ProtocolError::Missing {
        field: "shared-memory",
    })?)
    .told(environment)
    .resolving_names_through(name_service)
    .delivering(secret_delivery(facility, secret_files, secret_environment))
    .starting_in(working_directory.ok_or(ProtocolError::Missing { field: "workdir" })?)
    .routing(
        stdout.ok_or(ProtocolError::Missing { field: "stdout" })?,
        stderr.ok_or(ProtocolError::Missing { field: "stderr" })?,
    )
    .reading(stdin.ok_or(ProtocolError::Missing { field: "stdin" })?);
    Ok((
        stage.ok_or(ProtocolError::Missing { field: "stage" })?,
        spec,
    ))
}

/// The one terminal fact a helper reports back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperReport {
    /// Isolation setup failed before the payload was authorized to exist.
    SetupFailed {
        /// The stage that reported it.
        stage: SetupStage,
        /// The step that failed.
        step: SetupStep,
        /// What the operating system said.
        detail: String,
    },
    /// Isolation held and the payload image could not be started.
    SpawnFailed {
        /// What the operating system said.
        detail: String,
    },
    /// The payload chose its own exit status.
    Exited {
        /// The status it chose.
        code: i32,
    },
    /// The payload was terminated by a signal.
    Signalled {
        /// The signal number.
        signal: i32,
    },
    /// The wall-clock ceiling was reached and the namespace was collapsed.
    TimedOut {
        /// The ceiling that was reached.
        limit_ms: u64,
    },
}

impl HelperReport {
    /// The engine-side terminal fact this report carries.
    ///
    /// The split is the one `docs/control-execution-semantics.md` already
    /// draws: a setup failure is a pre-authorization staging failure and never
    /// a half-created Waking, while an exit, a signal, and a timeout are all
    /// outcomes of a Waking that existed.
    ///
    /// # Errors
    ///
    /// Returns the setup or spawn failure the helper reported.
    pub fn into_outcome(self) -> Result<TerminalOutcome, SandboxError> {
        match self {
            Self::SetupFailed {
                stage,
                step,
                detail,
            } => Err(SandboxError::SetupFailed {
                stage,
                step,
                detail,
            }),
            Self::SpawnFailed { detail } => Err(SandboxError::SpawnFailed { detail }),
            Self::Exited { code } => Ok(TerminalOutcome::Exited { code }),
            Self::Signalled { signal } => Ok(TerminalOutcome::Signalled { signal }),
            Self::TimedOut { limit_ms } => Ok(TerminalOutcome::TimedOut {
                limit: Duration::from_millis(limit_ms),
            }),
        }
    }
}

/// Renders the marker stage 2 writes the moment its payload exists.
///
/// It carries the same version and build fingerprint every other message
/// does, for the same defensive reason: a foreign helper's marker must not be
/// believed as evidence that this build's payload started.
#[must_use]
pub fn encode_payload_started() -> String {
    message(&[header_line(PAYLOAD_STARTED_HEADER)])
}

/// Whether the captured stream says a payload started.
///
/// This is what separates a sandbox that died mid-Waking, whose end is a
/// terminal fact however ambiguous, from one that died during setup, which is
/// no Waking at all. Only this build's own marker counts.
#[must_use]
pub fn payload_started(captured: &str) -> bool {
    captured.lines().next() == Some(&header_line(PAYLOAD_STARTED_HEADER))
}

/// Renders a helper's terminal report.
#[must_use]
pub fn encode_report(report: &HelperReport) -> String {
    encode_report_noting(report, &[])
}

/// The one line a report's terminal fact is.
fn outcome_line(report: &HelperReport) -> String {
    match report {
        HelperReport::SetupFailed {
            stage,
            step,
            detail,
        } => format!(
            "outcome setup-failed {} {} {}",
            stage.keyword(),
            step.keyword(),
            escape(detail)
        ),
        HelperReport::SpawnFailed { detail } => {
            format!("outcome spawn-failed {}", escape(detail))
        }
        HelperReport::Exited { code } => format!("outcome exited {code}"),
        HelperReport::Signalled { signal } => format!("outcome signalled {signal}"),
        HelperReport::TimedOut { limit_ms } => format!("outcome timeout {limit_ms}"),
    }
}

/// One cache whose overlay the helper could not mount, and why.
///
/// The helper bound the cache's empty fallback directory instead, so the
/// payload ran against an empty cache; the engine never publishes what it
/// wrote there. A line of the terminal report rather than a field of
/// [`HelperReport`], so a report naming none is byte for byte the report
/// every earlier helper wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheFallback {
    cache: CacheName,
    reason: String,
}

impl CacheFallback {
    /// `cache` fell back, for `reason`.
    #[must_use]
    pub const fn new(cache: CacheName, reason: String) -> Self {
        Self { cache, reason }
    }

    /// Which cache.
    #[must_use]
    pub const fn cache(&self) -> &CacheName {
        &self.cache
    }

    /// Why its overlay could not be mounted.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

/// The keyword a cache fallback is reported under.
const CACHE_FALLBACK_KEYWORD: &str = "cache-fallback";

/// Renders a helper's terminal report, noting every cache that fell back
/// ahead of the outcome.
#[must_use]
pub fn encode_report_noting(report: &HelperReport, fallbacks: &[CacheFallback]) -> String {
    let mut lines = vec![header_line(REPORT_HEADER)];
    for fallback in fallbacks {
        lines.push(format!(
            "{CACHE_FALLBACK_KEYWORD} {} {}",
            fallback.cache,
            escape(&fallback.reason)
        ));
    }
    lines.push(outcome_line(report));
    message(&lines)
}

/// The report's lines after its header, stepping over a payload-started
/// marker ahead of it.
fn report_lines(text: &str) -> Result<std::str::Lines<'_>, ProtocolError> {
    // A report ordinarily arrives behind the payload-started marker on the
    // same captured stream; the marker is a phase fact, not part of the
    // report, so it is stepped over here.
    let text = if payload_started(text) {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        text
    };
    read_header(text, REPORT_HEADER)
}

/// Reads every cache fallback a helper's terminal report notes.
///
/// # Errors
///
/// Returns [`ProtocolError`] when the text is not a report this build speaks,
/// or a fallback line cannot be read.
pub fn decode_cache_fallbacks(text: &str) -> Result<Vec<CacheFallback>, ProtocolError> {
    let mut fallbacks = Vec::new();
    for line in report_lines(text)? {
        let parts: Vec<&str> = line.split(' ').collect();
        match parts.as_slice() {
            [CACHE_FALLBACK_KEYWORD, name, reason] => fallbacks.push(CacheFallback::new(
                CacheName::new(*name).map_err(|error| field(line, error.to_string()))?,
                unescape(reason).map_err(|detail| field(line, detail))?,
            )),
            [CACHE_FALLBACK_KEYWORD, ..] => {
                return Err(field(line, "a cache fallback takes a name and a reason"));
            }
            _ => {}
        }
    }
    Ok(fallbacks)
}

/// Reads a helper's terminal report back.
///
/// # Errors
///
/// Returns [`ProtocolError`] when the text is not a report this build speaks or
/// carries no readable outcome.
pub fn decode_report(text: &str) -> Result<HelperReport, ProtocolError> {
    for line in report_lines(text)? {
        // Cache fallbacks are read by [`decode_cache_fallbacks`]; the
        // terminal fact is the outcome line alone.
        if line.is_empty() || line.starts_with(CACHE_FALLBACK_KEYWORD) {
            continue;
        }
        let parts: Vec<&str> = line.split(' ').collect();
        return match parts.as_slice() {
            ["outcome", "setup-failed", stage, step, detail] => Ok(HelperReport::SetupFailed {
                stage: SetupStage::from_keyword(stage)
                    .ok_or_else(|| field(line, "no such isolation stage"))?,
                step: SetupStep::from_keyword(step)
                    .ok_or_else(|| field(line, "no such setup step"))?,
                detail: unescape(detail).map_err(|detail| field(line, detail))?,
            }),
            ["outcome", "spawn-failed", detail] => Ok(HelperReport::SpawnFailed {
                detail: unescape(detail).map_err(|detail| field(line, detail))?,
            }),
            ["outcome", "exited", code] => Ok(HelperReport::Exited {
                code: number(line, code, "exit status")?,
            }),
            ["outcome", "signalled", signal] => Ok(HelperReport::Signalled {
                signal: number(line, signal, "signal number")?,
            }),
            ["outcome", "timeout", limit] => Ok(HelperReport::TimedOut {
                limit_ms: number(line, limit, "millisecond count")?,
            }),
            _ => Err(field(line, "no such report field")),
        };
    }
    Err(ProtocolError::Missing { field: "outcome" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use zeroize::ZeroizeOnDrop;

    /// The same specification, naming the scratch directory the engine always
    /// names for one, so a fixture exercises the encoder rather than the
    /// refusal.
    fn scratch_bounded(spec: SandboxSpec) -> SandboxSpec {
        spec.scratch_in(PathBuf::from("/engine/scratch/waking"))
            .sharing_memory(SharedMemoryBound::new(64 << 20, 4_096))
    }

    fn path(value: &str) -> ViewPath {
        ViewPath::new(value).unwrap()
    }

    fn full_spec() -> SandboxSpec {
        SandboxSpec::new(
            PathBuf::from("/engine/sandbox root"),
            vec!["/bin/sh".to_owned(), "-c".to_owned(), "echo a b".to_owned()],
            Duration::from_millis(1500),
        )
        .scratch_in(PathBuf::from("/engine/scratch dir/waking"))
        .sharing_memory(SharedMemoryBound::new(1 << 30, 77))
        .projecting(vec![
            RuntimeProjection::new(
                PathBuf::from("/engine/runtime/aa/rootfs"),
                PathBuf::from("/"),
            ),
            RuntimeProjection::new(
                PathBuf::from("/engine/runtime/aa/opt dir"),
                PathBuf::from("/opt/held"),
            ),
        ])
        .granting(vec![
            ScopeGrant::new(
                path("/app/"),
                PathBuf::from("/views/w0/app"),
                Writability::ReadOnly,
            ),
            ScopeGrant::new(
                path("/app/out"),
                PathBuf::from("/views/w0/app/out dir"),
                Writability::Writable,
            ),
        ])
        .reaching(NetworkAuthority::Granted)
        .resolving_names_through(NameService::Realization)
        .bounded_by(BTreeMap::from([
            (ResourceCeiling::CpuSeconds, 30),
            (ResourceCeiling::AddressSpaceBytes, 1 << 30),
        ]))
        .told(BTreeMap::from([
            ("PATH".to_owned(), "/bin:/usr/bin".to_owned()),
            ("GREETING".to_owned(), "hello\tworld\nagain".to_owned()),
        ]))
        .starting_in(path("/app/out"))
        .routing(
            OutputRouting::File(PathBuf::from("/engine/out log")),
            OutputRouting::Discard,
        )
    }

    #[test]
    fn the_v7_framed_request_round_trips_and_leaves_control_frames_readable() {
        let spec = full_spec();
        let mut text = encode_stop_control_request(&spec, SetupStage::NamespaceCreation).unwrap();
        text.push_str(encode_control_frame(HelperControl::Stop));
        let mut input = std::io::Cursor::new(text.as_bytes());

        let (stage, decoded) = decode_stop_control_request(&mut input).unwrap();
        assert_eq!(stage, SetupStage::NamespaceCreation);
        assert_eq!(decoded, spec);
        assert_eq!(
            read_control_frame(&mut input).unwrap(),
            Some(HelperControl::Stop)
        );
        assert_eq!(read_control_frame(&mut input).unwrap(), None);
    }

    #[test]
    fn the_v11_reader_refuses_stop_frames_as_requests_and_keeps_its_wire_version() {
        let spec = full_spec();
        let v7 = encode_stop_control_request(&spec, SetupStage::RootConstruction).unwrap();
        assert_eq!(
            decode_request(&v7),
            Err(ProtocolError::Version {
                expected: PROTOCOL_VERSION,
                found: STOP_CONTROL_PROTOCOL_VERSION.to_string(),
            })
        );

        let v11 = encode_request(&spec, SetupStage::RootConstruction).unwrap();
        assert!(v11.starts_with(&format!("{REQUEST_HEADER} {PROTOCOL_VERSION} ")));
        assert_eq!(
            PROTOCOL_VERSION, 11,
            "the shared memory bound changes the helper request; stop control keeps its own revision"
        );
    }

    #[test]
    fn either_request_revision_is_read_and_says_whether_control_follows() {
        let spec = full_spec();
        let mut text = encode_stop_control_request(&spec, SetupStage::NamespaceCreation).unwrap();
        text.push_str(encode_control_frame(HelperControl::Stop));
        let mut input = std::io::Cursor::new(text.as_bytes());
        let (stage, decoded, controlled) = decode_any_request(&mut input).unwrap();
        assert_eq!((stage, controlled), (SetupStage::NamespaceCreation, true));
        assert_eq!(decoded, spec);
        assert_eq!(
            read_control_frame(&mut input).unwrap(),
            Some(HelperControl::Stop)
        );

        let v6 = encode_request(&spec, SetupStage::RootConstruction).unwrap();
        let (stage, decoded, controlled) =
            decode_any_request(&mut std::io::Cursor::new(v6.as_bytes())).unwrap();
        assert_eq!((stage, controlled), (SetupStage::RootConstruction, false));
        assert_eq!(decoded, spec);

        let foreign = format!("{REQUEST_HEADER} {STOP_CONTROL_PROTOCOL_VERSION} other/0\n");
        assert!(matches!(
            decode_any_request(&mut std::io::Cursor::new(foreign.as_bytes())),
            Err(ProtocolError::Build { .. })
        ));
        assert!(matches!(
            decode_any_request(&mut std::io::Cursor::new(b"")),
            Err(ProtocolError::Header { .. })
        ));
        assert!(
            control_header_line("GIWRI-SANDBOX-REQUEST 7 x")
                .unwrap_err()
                .to_string()
                .contains("must end with a newline")
        );
        let unreadable: &[u8] = b"GIWRI-SANDBOX-REQUEST 6 x\n\xff\n";
        let error = decode_any_request(&mut std::io::Cursor::new(unreadable)).unwrap_err();
        assert!(error.to_string().contains("could not be read"), "{error}");
    }

    #[test]
    fn the_v7_request_frame_is_bounded_before_its_body_is_read() {
        let text = format!(
            "{REQUEST_HEADER} {STOP_CONTROL_PROTOCOL_VERSION} {BUILD_FINGERPRINT}\nrequest-bytes {}\n",
            STOP_REQUEST_MAX_BYTES + 1
        );
        let error = decode_stop_control_request(&mut std::io::Cursor::new(text.as_bytes()))
            .expect_err("oversized frame is refused before allocating or reading its body");
        assert!(error.to_string().contains("maximum"));
    }

    #[test]
    fn malformed_v7_control_frames_are_refused() {
        let error = read_control_frame(&mut std::io::Cursor::new(b"control launch\n"))
            .expect_err("control vocabulary is closed");
        assert!(error.to_string().contains("unknown control frame"));

        let truncated = read_control_frame(&mut std::io::Cursor::new(b"control stop"))
            .expect_err("control frames require a complete newline-terminated line");
        assert!(
            truncated
                .to_string()
                .contains("truncated control frame line")
        );
    }

    #[test]
    fn a_truncated_v7_request_body_is_refused() {
        let spec = full_spec();
        let mut text = encode_stop_control_request(&spec, SetupStage::RootConstruction).unwrap();
        text.pop();
        let error = decode_stop_control_request(&mut std::io::Cursor::new(text.as_bytes()))
            .expect_err("the declared frame length is authoritative");
        assert!(error.to_string().contains("truncated request frame"));
    }

    #[test]
    fn every_request_field_survives_the_round_trip_exactly() {
        let spec = full_spec();
        let text = encode_request(&spec, SetupStage::RootConstruction).unwrap();
        let (stage, decoded) = decode_request(&text).unwrap();
        assert_eq!(stage, SetupStage::RootConstruction);
        assert_eq!(decoded, spec, "encoded: {}", text.as_str());
        assert_eq!(
            decoded.working_directory().to_authored(),
            "/app/out",
            "an authored spelling is preserved, not merely its node"
        );
        assert_eq!(
            decoded.scopes()[0].view_path().to_authored(),
            "/app/",
            "the inert trailing slash survives too"
        );
        assert_eq!(
            decoded.runtime()[0].target(),
            std::path::Path::new("/"),
            "the whole-tree form survives as itself, not as an expansion"
        );
        assert_eq!(
            decoded.runtime()[1].source(),
            std::path::Path::new("/engine/runtime/aa/opt dir"),
            "a space inside a projected source is escaped rather than splitting the field"
        );
        assert_eq!(
            decoded.scopes()[1].host_path(),
            Path::new("/views/w0/app/out dir"),
            "a space inside a path is escaped rather than splitting the field"
        );
    }

    #[test]
    fn an_explicit_namespace_root_identity_survives_the_request_round_trip() {
        let spec = full_spec().identifying_payload_as(giwri_grammar::PayloadIdentity::Root);
        let text = encode_request(&spec, SetupStage::RootConstruction).unwrap();
        assert!(text.contains("identity root\n"));
        let (_, decoded) = decode_request(&text).unwrap();
        assert_eq!(
            decoded.payload_identity(),
            giwri_grammar::PayloadIdentity::Root
        );
        assert_eq!(decoded, spec);

        let user_text = text.replace("identity root", "identity user");
        let (_, user) = decode_request(&user_text).expect("the explicit default is accepted");
        assert_eq!(
            user.payload_identity(),
            giwri_grammar::PayloadIdentity::User
        );

        let unknown_text = text.replace("identity root", "identity robot");
        assert!(
            decode_request(&unknown_text)
                .expect_err("unknown payload identities are rejected")
                .to_string()
                .contains("no such payload identity")
        );
    }

    /// The generated template is the default and crosses as nothing; the
    /// realization's own name service crosses as one line; anything else is
    /// refused.
    #[test]
    fn the_name_service_source_crosses_only_when_it_is_the_realizations() {
        let plain = encode_request(
            &full_spec().resolving_names_through(NameService::Generated),
            SetupStage::RootConstruction,
        )
        .unwrap();
        assert!(!plain.contains("name-service"), "{plain:?}");
        let text = encode_request(&full_spec(), SetupStage::RootConstruction).unwrap();
        assert!(text.contains("\nname-service realization\n"), "{text:?}");
        let corrupted = text.replace("name-service realization", "name-service host");
        assert_eq!(
            decode_request(&corrupted),
            Err(field("name-service host", "no such name-service source"))
        );
    }

    #[test]
    fn delivered_secrets_and_secret_bearing_requests_zeroize_on_drop() {
        fn requires_zeroize_on_drop<T: ZeroizeOnDrop>(_: &T) {}

        let secret = DeliveredSecret::new("credential");
        requires_zeroize_on_drop(&secret);
        let request = encode_request(
            &full_spec().delivering(
                SecretDelivery::none().telling(BTreeMap::from([("API_KEY".to_owned(), secret)])),
            ),
            SetupStage::RootConstruction,
        )
        .unwrap();
        requires_zeroize_on_drop(&request);

        // What a test can see of the construction discipline: the buffer the
        // secret was written into is exactly the size that was reserved for
        // it, so it never grew, so no earlier allocation holding part of the
        // message was freed on the way. What no test can see is what the
        // allocator does with freed bytes; that is why the encoding avoids
        // freeing any buffer that ever held plaintext rather than asserting
        // about the heap afterwards.
        assert_eq!(
            request.len(),
            request.capacity(),
            "the request is written into an exactly reserved buffer, never a grown one"
        );
    }

    /// The reserved length is the rendered length. If these ever disagree the
    /// buffer would grow mid-message, so this is the assertion the encoding's
    /// no-reallocation property rests on.
    #[test]
    fn the_predicted_length_of_an_escaped_field_is_what_it_renders() {
        for value in ["", "plain", "a b\\c\nd\re\tf", "\u{e9}\u{4e2d} \u{1f5dd}"] {
            assert_eq!(
                escaped_len(value),
                escape(value).len(),
                "escaping {value:?}"
            );
        }
    }

    /// The same prediction, over the whole secret line the encoding appends.
    #[test]
    fn the_predicted_length_of_secret_lines_is_what_they_render() {
        let secrets = BTreeMap::from([
            ("API_KEY".to_owned(), DeliveredSecret::new("sk live")),
            (
                "token \u{e9}".to_owned(),
                DeliveredSecret::new("p\tt\nok\\en"),
            ),
        ]);
        let mut rendered = String::new();
        push_secret_lines(&mut rendered, SECRET_ENV_KEYWORD, &secrets);

        assert_eq!(
            secret_lines_len(SECRET_ENV_KEYWORD, &secrets),
            rendered.len()
        );
        assert_eq!(
            rendered,
            "secret-env API_KEY sk\\slive\nsecret-env token\\s\u{e9} p\\tt\\nok\\\\en\n"
        );
        assert_eq!(secret_lines_len(SECRET_ENV_KEYWORD, &BTreeMap::new()), 0);
    }

    /// The ephemeral secret delivery crosses the boundary whole — a facility, a
    /// file whose value survives escaping, and an environment entry — and it
    /// crosses it on the private channel rather than in a command line.
    #[test]
    fn an_ephemeral_secret_delivery_survives_the_round_trip_exactly() {
        let delivery = SecretDelivery::none()
            .into_facility(
                path("/run/giwri-secrets"),
                BTreeMap::from([(
                    "github-token".to_owned(),
                    DeliveredSecret::new("gh p\tt\nok\\en"),
                )]),
            )
            .telling(BTreeMap::from([(
                "API_KEY".to_owned(),
                DeliveredSecret::new("sk live"),
            )]));
        let spec = full_spec().delivering(delivery);
        let text = encode_request(&spec, SetupStage::RootConstruction).unwrap();
        let (_, decoded) = decode_request(&text).unwrap();

        assert_eq!(decoded, spec);
        assert_eq!(
            decoded.secrets().files()["github-token"].expose_for_delivery(),
            "gh p\tt\nok\\en"
        );
        assert_eq!(
            decoded.secrets().environment()["API_KEY"].expose_for_delivery(),
            "sk live"
        );
        assert_eq!(
            decoded.secrets().facility().map(ViewPath::to_authored),
            Some("/run/giwri-secrets".to_owned())
        );
        assert!(
            !text.lines().any(|line| line.starts_with("env API_KEY")),
            "a delivered secret must never travel as composed environment"
        );
    }

    /// A malformed secret field is refused like any other, and — unlike any
    /// other — the refusal does not quote the line it came from, because the
    /// line is the credential.
    #[test]
    fn a_malformed_secret_field_is_refused_without_quoting_it() {
        let mut text = encode_request(&full_spec(), SetupStage::RootConstruction).unwrap();
        text.push_str("secret-env API_KEY sk\\qlive\n");
        let error = decode_request(&text).expect_err("\\q is not an escape this protocol emits");
        let rendered = error.to_string();
        assert!(
            rendered.contains("not an escape this protocol emits"),
            "{rendered}"
        );
        assert!(!rendered.contains("sk"), "{rendered}");
        assert!(rendered.contains("not quoted"), "{rendered}");

        let mut text = encode_request(&full_spec(), SetupStage::RootConstruction).unwrap();
        text.push_str("secret-file token gh\\qp\n");
        let rendered = decode_request(&text)
            .expect_err("the same refusal reaches the file adapter")
            .to_string();
        assert!(!rendered.contains("gh"), "{rendered}");
    }

    /// A secret-bearing line of the wrong shape is refused for its shape, and —
    /// for exactly the reason a malformed escape is — without quoting it. The
    /// arity is what the general dispatch would otherwise have handled, and its
    /// refusal names the whole line.
    #[test]
    fn a_secret_line_of_the_wrong_arity_is_refused_without_quoting_it() {
        for line in [
            "secret-env",
            "secret-env API_KEY",
            "secret-env API_KEY sk\\slive extra",
            "secret-file",
            "secret-file github-token",
            "secret-file github-token ghp\\stoken extra",
        ] {
            let mut text = valid_request();
            text.push_str(line);
            text.push('\n');
            let error = decode_failure(&text);
            let rendered = error.to_string();
            let diagnosis = error.as_unavailability().diagnosis().to_owned();
            for exposed in ["API_KEY", "sk", "github-token", "ghp", "extra"] {
                assert!(
                    !rendered.contains(exposed),
                    "{line} leaked {exposed} into {rendered}"
                );
                assert!(
                    !diagnosis.contains(exposed),
                    "{line} leaked {exposed} into {diagnosis}"
                );
            }
            assert!(rendered.contains("not quoted"), "{rendered}");
            assert_eq!(
                error.as_unavailability().reason(),
                UnavailableReason::HelperProtocolMismatch
            );
        }
    }

    /// A file delivered with no facility is carried rather than dropped, so the
    /// specification — not the decoder — is what refuses it.
    #[test]
    fn a_secret_file_with_no_facility_decodes_and_is_then_refused() {
        let spec = full_spec().delivering(SecretDelivery::none().writing(BTreeMap::from([(
            "t".to_owned(),
            DeliveredSecret::new("v"),
        )])));
        // `encode_request` validates, so the text is built by hand from a valid
        // one: what is under test is that decoding preserves the file.
        let mut text = encode_request(&full_spec(), SetupStage::RootConstruction).unwrap();
        text.push_str("secret-file t v\n");
        let (_, decoded) = decode_request(&text).unwrap();
        assert_eq!(decoded.secrets().files()["t"].expose_for_delivery(), "v");
        assert!(decoded.secrets().facility().is_none());
        assert!(spec.validate().is_err());
    }

    /// The probe form: every setup step, no payload, nothing granted.
    #[test]
    fn the_no_payload_form_round_trips() {
        let spec = scratch_bounded(SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            Vec::new(),
            Duration::from_millis(250),
        ));
        let text = encode_request(&spec, SetupStage::NamespaceCreation).unwrap();
        let (stage, decoded) = decode_request(&text).unwrap();
        assert_eq!(stage, SetupStage::NamespaceCreation);
        assert_eq!(decoded, spec);
        assert_eq!(decoded.argv(), &[] as &[String]);
        assert_eq!(decoded.network(), NetworkAuthority::Denied);
    }

    #[test]
    fn an_argument_may_be_empty_and_still_round_trip() {
        let spec = scratch_bounded(SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            vec!["/bin/sh".to_owned(), String::new()],
            Duration::from_millis(10),
        ));
        let text = encode_request(&spec, SetupStage::NamespaceCreation).unwrap();
        assert_eq!(decode_request(&text).unwrap().1.argv(), ["/bin/sh", ""]);
    }

    /// A payload's standard input is opened for it rather than inherited, so
    /// the request has to carry which of the two sources it is — and version 5
    /// is the version that carries it.
    #[test]
    fn every_input_routing_round_trips() {
        for stdin in [
            InputRouting::Null,
            InputRouting::File(PathBuf::from("/engine/capture/stdin value")),
        ] {
            let spec = scratch_bounded(
                SandboxSpec::new(
                    PathBuf::from("/engine/sandbox"),
                    Vec::new(),
                    Duration::from_millis(10),
                )
                .reading(stdin.clone()),
            );
            let text = encode_request(&spec, SetupStage::NamespaceCreation).unwrap();
            assert_eq!(decode_request(&text).unwrap().1.stdin(), &stdin);
        }

        assert_eq!(InputRouting::default(), InputRouting::Null);
        assert_eq!(InputRouting::Null.keyword(), "null");
        assert_eq!(InputRouting::File(PathBuf::from("/v")).keyword(), "file");
        assert_eq!(OutputRouting::default(), OutputRouting::Discard);
        assert_eq!(InputRouting::Null.to_string(), "null");
        assert_eq!(
            InputRouting::File(PathBuf::from("/v")).to_string(),
            "file /v"
        );
        assert_eq!(InputRouting::Null.path(), None);
        assert_eq!(
            OutputRouting::Pipe(PathBuf::from("/f")).to_string(),
            "pipe /f"
        );
        assert_eq!(OutputRouting::Discard.path(), None);
    }

    #[test]
    fn every_output_routing_round_trips() {
        for (out, err) in [
            (OutputRouting::Discard, OutputRouting::Discard),
            (
                OutputRouting::File(PathBuf::from("/shared log")),
                OutputRouting::Discard,
            ),
            (
                OutputRouting::File(PathBuf::from("/o")),
                OutputRouting::File(PathBuf::from("/e")),
            ),
            (
                OutputRouting::Pipe(PathBuf::from("/engine/capture/out fifo")),
                OutputRouting::Pipe(PathBuf::from("/engine/capture/err")),
            ),
            (
                OutputRouting::Pipe(PathBuf::from("/engine/capture/out")),
                OutputRouting::Discard,
            ),
        ] {
            let spec = scratch_bounded(
                SandboxSpec::new(
                    PathBuf::from("/engine/sandbox"),
                    Vec::new(),
                    Duration::from_millis(10),
                )
                .routing(out.clone(), err.clone()),
            );
            let text = encode_request(&spec, SetupStage::NamespaceCreation).unwrap();
            let decoded = decode_request(&text).unwrap().1;
            assert_eq!(decoded.stdout(), &out);
            assert_eq!(decoded.stderr(), &err);
        }
    }

    #[test]
    fn a_specification_that_cannot_be_realized_is_never_encoded() {
        let spec = scratch_bounded(SandboxSpec::new(
            PathBuf::from("relative"),
            Vec::new(),
            Duration::from_secs(1),
        ));
        assert!(matches!(
            encode_request(&spec, SetupStage::NamespaceCreation),
            Err(SandboxError::Refused(_))
        ));
    }

    fn decode_failure(text: &str) -> ProtocolError {
        decode_request(text).expect_err("the request is malformed")
    }

    fn valid_request() -> String {
        encode_request(&full_spec(), SetupStage::NamespaceCreation)
            .unwrap()
            .to_string()
    }

    #[test]
    fn a_message_that_is_not_this_protocol_is_refused_at_the_header() {
        assert_eq!(
            decode_failure(""),
            ProtocolError::Header {
                expected: REQUEST_HEADER,
                found: String::new()
            }
        );
        let error = decode_failure("hello there\nstage namespace-creation\n");
        assert_eq!(
            error.to_string(),
            format!("expected a {REQUEST_HEADER} header, found \"hello there\"")
        );
        assert_eq!(
            error.as_unavailability().reason(),
            UnavailableReason::HelperProtocolMismatch
        );
    }

    #[test]
    fn a_foreign_revision_or_build_is_refused_before_any_field_is_read() {
        let version = decode_failure(&format!("{REQUEST_HEADER} 99 {BUILD_FINGERPRINT}\n"));
        assert_eq!(
            version,
            ProtocolError::Version {
                expected: PROTOCOL_VERSION,
                found: "99".to_owned()
            }
        );
        assert!(
            version
                .to_string()
                .contains(&format!("is not the {PROTOCOL_VERSION} this build speaks"))
        );

        let missing_version = decode_failure(REQUEST_HEADER);
        assert!(matches!(missing_version, ProtocolError::Version { .. }));

        let build = decode_failure(&format!(
            "{REQUEST_HEADER} {PROTOCOL_VERSION} giwri-sandbox/0.0.0-other\n"
        ));
        assert_eq!(
            build,
            ProtocolError::Build {
                expected: BUILD_FINGERPRINT,
                found: "giwri-sandbox/0.0.0-other".to_owned()
            }
        );
        assert!(build.to_string().contains("this build ships"));

        let no_build = decode_failure(&format!("{REQUEST_HEADER} {PROTOCOL_VERSION}\n"));
        assert!(matches!(no_build, ProtocolError::Build { .. }));
    }

    #[test]
    fn an_unreadable_field_names_the_line_that_could_not_be_read() {
        let mut text = valid_request();
        text.push_str("teleport yes\n");
        assert_eq!(
            decode_failure(&text),
            field("teleport yes", "no such request field")
        );

        let cases = [
            ("stage stage-3", "no such isolation stage"),
            ("scope maybe /app /views/app", "no such scope authority"),
            ("runtime opt /held/rootfs", "the path is not absolute"),
            ("runtime /opt held/rootfs", "the path is not absolute"),
            ("network partial", "no such network authority"),
            ("rlimit goodwill 4", "no such resource ceiling"),
            ("stdout somewhere", "the routing names no destination"),
            ("stderr file", "the routing names no destination"),
            ("stdout pipe", "the routing names no destination"),
            ("stdout pipe relative/fifo", "the path is not absolute"),
            ("stdin somewhere", "the routing names no source"),
            ("stdin file", "the routing names no source"),
            ("stdin file relative/value", "the path is not absolute"),
            ("root relative/path", "the path is not absolute"),
            ("scope ro /app relative", "the path is not absolute"),
        ];
        for (line, detail) in cases {
            let mut text = valid_request();
            text.push_str(line);
            text.push('\n');
            assert_eq!(decode_failure(&text), field(line, detail));
        }

        let mut text = valid_request();
        text.push_str("timeout-ms soon\n");
        assert_eq!(
            decode_failure(&text),
            field("timeout-ms soon", "\"soon\" is not a millisecond count")
        );

        let mut text = valid_request();
        text.push_str("rlimit cpu-seconds lots\n");
        assert_eq!(
            decode_failure(&text),
            field("rlimit cpu-seconds lots", "\"lots\" is not a ceiling")
        );

        let mut text = valid_request();
        text.push_str("workdir app\n");
        assert!(matches!(decode_failure(&text), ProtocolError::Field { .. }));
    }

    /// An escape the protocol never emits must not be read as anything: a
    /// decoder that quietly dropped the backslash would accept two distinct
    /// requests as one.
    #[test]
    fn only_the_escapes_this_protocol_emits_are_accepted() {
        assert_eq!(escape("a b\\c\nd\re\tf"), "a\\sb\\\\c\\nd\\re\\tf");
        assert_eq!(
            unescape("a\\sb\\\\c\\nd\\re\\tf").unwrap(),
            "a b\\c\nd\re\tf"
        );
        assert_eq!(
            unescape("a\\qb").unwrap_err(),
            "\\q is not an escape this protocol emits"
        );
        assert_eq!(
            unescape("trailing\\").unwrap_err(),
            "a field ends in a dangling backslash"
        );

        for line in [
            "arg bad\\q",
            "env NAME bad\\q",
            "env BAD\\q value",
            "runtime /opt /bad\\q",
            "runtime /bad\\q /held/rootfs",
            "root /bad\\q",
            "workdir /bad\\q",
            "stdout file /bad\\q",
        ] {
            let mut text = valid_request();
            text.push_str(line);
            text.push('\n');
            assert!(
                matches!(decode_failure(&text), ProtocolError::Field { .. }),
                "{line} must be refused"
            );
        }
    }

    #[test]
    fn every_required_field_is_required() {
        let text = valid_request();
        for (dropped, expected) in [
            ("stage ", "stage"),
            ("root ", "root"),
            ("network ", "network"),
            ("timeout-ms ", "timeout-ms"),
            ("workdir ", "workdir"),
            ("stdout ", "stdout"),
            ("stderr ", "stderr"),
            ("scratch ", "scratch"),
            ("shared-memory ", "shared-memory"),
        ] {
            let kept: Vec<String> = text
                .lines()
                .filter(|line| !line.starts_with(dropped))
                .map(str::to_owned)
                .collect();
            let pruned = message(&kept);
            assert_eq!(
                decode_request(&pruned).expect_err("a required field is missing"),
                ProtocolError::Missing { field: expected }
            );
        }
        assert_eq!(
            ProtocolError::Missing { field: "root" }.to_string(),
            "the root field is required"
        );
    }

    /// The helper is told the one admitted `setrlimit` slot and the directory
    /// that backs the scratch surface — and no scratch bound, because the
    /// bound is the engine's watchdog's and the helper has nothing to apply it
    /// with.
    #[test]
    fn the_request_carries_the_mapped_ceiling_and_the_scratch_directory() {
        let spec = full_spec().bounded_by(BTreeMap::from([(ResourceCeiling::CoreFileBytes, 0)]));
        let text = encode_request(&spec, SetupStage::NamespaceCreation).unwrap();
        let rendered: &str = &text;
        assert!(
            rendered.contains("\nrlimit core-file-bytes 0\n"),
            "{rendered}"
        );
        assert!(
            rendered.contains("\nscratch /engine/scratch\\sdir/waking\n"),
            "{rendered}"
        );
        assert!(!rendered.contains("scratch-bytes"), "{rendered}");
        assert!(!rendered.contains("scratch-entries"), "{rendered}");

        let (_, decoded) = decode_request(&text).unwrap();
        assert_eq!(
            decoded.scratch_directory(),
            Some(Path::new("/engine/scratch dir/waking"))
        );
        assert_eq!(
            decoded.ceilings(),
            &BTreeMap::from([(ResourceCeiling::CoreFileBytes, 0)])
        );
        assert_eq!(decoded, spec);

        // Shared memory is the opposite: a tmpfs of the helper's own, so its
        // whole bound crosses.
        assert!(
            rendered.contains("\nshared-memory 1073741824 77\n"),
            "{rendered}"
        );
        assert_eq!(
            decoded.shared_memory(),
            Some(SharedMemoryBound::new(1 << 30, 77))
        );
        for broken in ["shared-memory 1073741824", "shared-memory many 77"] {
            let text = rendered.replace("shared-memory 1073741824 77", broken);
            assert!(
                matches!(decode_request(&text), Err(ProtocolError::Field { .. })),
                "{broken}"
            );
        }

        // A request of the tmpfs era is refused at its first retired field
        // rather than read as a surface with no backing.
        let retired = rendered.replace(
            "scratch /engine/scratch\\sdir/waking",
            "scratch-bytes 1048576",
        );
        assert!(matches!(
            decode_request(&retired),
            Err(ProtocolError::Field { .. })
        ));
        let relative =
            decode_request(&rendered.replace("/engine/scratch\\sdir/waking", "relative"));
        assert!(
            matches!(relative, Err(ProtocolError::Field { .. })),
            "a scratch directory is an absolute host path"
        );
    }

    fn cache_mount(name: &str, view: &str) -> crate::spec::CacheMount {
        crate::spec::CacheMount::new(
            giwri_grammar::CacheName::new(name).unwrap(),
            path(view),
            PathBuf::from(format!("/engine/cache/{name}/gen one")),
            PathBuf::from(format!("/engine/cache/{name}/waking/upper")),
            PathBuf::from(format!("/engine/cache/{name}/waking/work")),
            PathBuf::from(format!("/views/w0/cache {name}")),
        )
    }

    /// A cache travels as one line naming the cache, where it is mounted,
    /// and the four host directories the helper composes it from — and reads
    /// back as itself. Every directory is an absolute host path.
    #[test]
    fn the_request_carries_each_cache_mount_and_reads_it_back() {
        let spec = full_spec().mounting_caches(vec![
            cache_mount("cargo", "/cache/target"),
            cache_mount("npm", "/cache/npm"),
        ]);
        let text = encode_request(&spec, SetupStage::RootConstruction).unwrap();
        let rendered: &str = &text;
        assert!(
            rendered.contains(
                "\ncache cargo /cache/target /engine/cache/cargo/gen\\sone \
                 /engine/cache/cargo/waking/upper /engine/cache/cargo/waking/work \
                 /views/w0/cache\\scargo\n"
            ),
            "{rendered}"
        );
        let (_, decoded) = decode_request(&text).unwrap();
        assert_eq!(decoded, spec);
        assert_eq!(decoded.caches().len(), 2);
        assert_eq!(decoded.caches()[0].cache().as_str(), "cargo");
        assert_eq!(decoded.caches()[0].view_path(), &path("/cache/target"));
        assert_eq!(
            decoded.caches()[0].lower(),
            Path::new("/engine/cache/cargo/gen one")
        );
        assert_eq!(
            decoded.caches()[0].upper(),
            Path::new("/engine/cache/cargo/waking/upper")
        );
        assert_eq!(
            decoded.caches()[0].work(),
            Path::new("/engine/cache/cargo/waking/work")
        );
        assert_eq!(
            decoded.caches()[0].fallback(),
            Path::new("/views/w0/cache cargo")
        );

        for broken in [
            rendered.replace("/engine/cache/cargo/waking/upper", "relative"),
            rendered.replace("cache cargo /cache/target", "cache a/b /cache/target"),
            rendered.replace("cache cargo /cache/target", "cache cargo relative"),
            rendered.replace(" /views/w0/cache\\scargo\n", "\n"),
        ] {
            assert!(
                matches!(decode_request(&broken), Err(ProtocolError::Field { .. })),
                "{broken}"
            );
        }
    }

    /// A cache whose overlay could not be mounted is a line of the terminal
    /// report, ahead of the outcome, naming the cache and the reason; a
    /// report with none decodes exactly as it always did.
    #[test]
    fn a_report_carries_each_cache_fallback_ahead_of_its_outcome() {
        let fallbacks = vec![
            CacheFallback::new(
                giwri_grammar::CacheName::new("cargo").unwrap(),
                "overlay refused: Invalid argument".to_owned(),
            ),
            CacheFallback::new(
                giwri_grammar::CacheName::new("npm").unwrap(),
                "metacopy=on".to_owned(),
            ),
        ];
        let report = HelperReport::Exited { code: 3 };
        let text = encode_report_noting(&report, &fallbacks);
        assert!(
            text.contains("\ncache-fallback cargo overlay\\srefused:\\sInvalid\\sargument\n"),
            "{text}"
        );
        assert!(
            text.find("cache-fallback").unwrap() < text.find("outcome").unwrap(),
            "{text}"
        );
        assert_eq!(decode_report(&text).unwrap(), report);
        assert_eq!(decode_cache_fallbacks(&text).unwrap(), fallbacks);
        assert_eq!(fallbacks[0].cache().as_str(), "cargo");
        assert_eq!(fallbacks[0].reason(), "overlay refused: Invalid argument");

        let plain = encode_report(&report);
        assert_eq!(encode_report_noting(&report, &[]), plain);
        assert_eq!(decode_cache_fallbacks(&plain).unwrap(), Vec::new());
        let started = format!("{}{text}", encode_payload_started());
        assert_eq!(decode_cache_fallbacks(&started).unwrap(), fallbacks);
        for broken in [
            text.replace("cache-fallback cargo", "cache-fallback a/b"),
            text.replace(
                "cache-fallback cargo overlay\\srefused:\\sInvalid\\sargument",
                "cache-fallback cargo",
            ),
            text.replace("overlay\\srefused", "overlay\\qrefused"),
        ] {
            assert!(decode_cache_fallbacks(&broken).is_err(), "{broken}");
        }
        assert!(decode_cache_fallbacks("not a report").is_err());
    }

    /// A specification naming no scratch directory never reaches a helper.
    ///
    /// The refusal is here rather than in `validate` because this is the one
    /// backend that binds the surface: the explicitly unsandboxed path records
    /// the dimension as not established and has nothing to bind.
    #[test]
    fn a_specification_with_no_scratch_directory_is_refused_before_the_helper() {
        let spec = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            vec!["/bin/true".to_owned()],
            Duration::from_secs(1),
        );
        let refusal = encode_request(&spec, SetupStage::NamespaceCreation)
            .expect_err("a surface with no backing is refused");
        assert!(matches!(
            &refusal,
            SandboxError::Refused(detail) if detail.contains("names no directory")
        ));
    }

    /// Nor does one stating no shared memory bound: a tmpfs with none would
    /// default to half of host memory.
    #[test]
    fn a_specification_with_no_shared_memory_bound_is_refused_before_the_helper() {
        let spec = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            vec!["/bin/true".to_owned()],
            Duration::from_secs(1),
        )
        .scratch_in(PathBuf::from("/engine/scratch/waking"));
        assert_eq!(spec.shared_memory(), None);
        let refusal = encode_request(&spec, SetupStage::NamespaceCreation)
            .expect_err("an unbounded surface is refused");
        assert!(matches!(
            &refusal,
            SandboxError::Refused(detail) if detail.contains("states no bound")
        ));
    }

    #[test]
    fn blank_lines_are_ignored_in_both_directions() {
        let text = valid_request().replace("\nnetwork", "\n\nnetwork");
        assert_eq!(decode_request(&text).unwrap().1, full_spec());

        let report =
            encode_report(&HelperReport::Exited { code: 0 }).replace("\noutcome", "\n\noutcome");
        assert_eq!(
            decode_report(&report).unwrap(),
            HelperReport::Exited { code: 0 }
        );
    }

    #[test]
    fn every_report_variant_round_trips_and_carries_its_terminal_fact() {
        let reports = [
            HelperReport::SetupFailed {
                stage: SetupStage::RootConstruction,
                step: SetupStep::MountProc,
                detail: "Operation not permitted (os error 1)".to_owned(),
            },
            HelperReport::SpawnFailed {
                detail: "No such file or directory (os error 2)".to_owned(),
            },
            HelperReport::Exited { code: 3 },
            HelperReport::Signalled { signal: 9 },
            HelperReport::TimedOut { limit_ms: 800 },
        ];
        for report in reports {
            let text = encode_report(&report);
            assert_eq!(decode_report(&text).unwrap(), report, "encoded: {text}");
        }

        assert_eq!(
            HelperReport::Exited { code: 3 }.into_outcome().unwrap(),
            TerminalOutcome::Exited { code: 3 }
        );
        assert_eq!(
            HelperReport::Signalled { signal: 9 }
                .into_outcome()
                .unwrap(),
            TerminalOutcome::Signalled { signal: 9 }
        );
        assert_eq!(
            HelperReport::TimedOut { limit_ms: 800 }
                .into_outcome()
                .unwrap(),
            TerminalOutcome::TimedOut {
                limit: Duration::from_millis(800)
            }
        );
        assert_eq!(
            HelperReport::SetupFailed {
                stage: SetupStage::NamespaceCreation,
                step: SetupStep::UidMap,
                detail: "EPERM".to_owned()
            }
            .into_outcome()
            .unwrap_err(),
            SandboxError::SetupFailed {
                stage: SetupStage::NamespaceCreation,
                step: SetupStep::UidMap,
                detail: "EPERM".to_owned()
            }
        );
        assert_eq!(
            HelperReport::SpawnFailed {
                detail: "ENOENT".to_owned()
            }
            .into_outcome()
            .unwrap_err(),
            SandboxError::SpawnFailed {
                detail: "ENOENT".to_owned()
            }
        );

        let sample = HelperReport::Exited { code: 0 };
        assert_eq!(sample.clone(), sample);
        assert_ne!(sample, HelperReport::Exited { code: 1 });
        assert!(format!("{sample:?}").contains("Exited"));
    }

    /// The marker is the phase boundary the setup-death invariant needs:
    /// whatever ends the helper after this line was written ended a running
    /// payload, and whatever ends it before ended setup, never a Waking.
    #[test]
    fn a_payload_started_marker_round_trips_and_a_report_may_follow_it() {
        let marker = encode_payload_started();
        assert!(payload_started(&marker));
        assert!(
            payload_started(marker.trim_end_matches('\n')),
            "the trailing newline belongs to the stream, not to the marker"
        );
        assert!(!payload_started(""));
        assert!(!payload_started("not a marker\n"));
        assert!(
            !payload_started(&encode_report(&HelperReport::Exited { code: 0 })),
            "a report is not a marker"
        );
        assert!(
            !payload_started("GIWRI-SANDBOX-PAYLOAD-STARTED 99 giwri-sandbox/0.0.0-other\n"),
            "a foreign build's marker is not believed, exactly as its report would not be"
        );

        let mut text = marker;
        text.push_str(&encode_report(&HelperReport::Signalled { signal: 9 }));
        assert_eq!(
            decode_report(&text).unwrap(),
            HelperReport::Signalled { signal: 9 },
            "a report is read straight past the marker that preceded it"
        );
    }

    /// The marker says a payload started; it never says how anything ended.
    #[test]
    fn a_marker_with_no_report_after_it_is_still_not_a_report() {
        let marker = encode_payload_started();
        assert!(matches!(
            decode_report(&marker),
            Err(ProtocolError::Header { .. })
        ));
        assert!(matches!(
            decode_report(marker.trim_end_matches('\n')),
            Err(ProtocolError::Header { .. })
        ));
        let mut text = marker;
        text.push_str("static on the line\n");
        assert!(matches!(
            decode_report(&text),
            Err(ProtocolError::Header { .. })
        ));
    }

    /// A setup failure whose detail contains spaces and newlines must come
    /// back byte-identical; it is the evidence an operator diagnoses from.
    #[test]
    fn a_report_detail_survives_whitespace_intact() {
        let report = HelperReport::SetupFailed {
            stage: SetupStage::NamespaceCreation,
            step: SetupStep::UidMap,
            detail: "write /proc/self/uid_map:\n  Operation not permitted".to_owned(),
        };
        assert_eq!(decode_report(&encode_report(&report)).unwrap(), report);
    }

    #[test]
    fn a_report_this_build_cannot_read_is_refused_rather_than_guessed_at() {
        assert!(matches!(
            decode_report("nonsense\n"),
            Err(ProtocolError::Header { .. })
        ));
        assert_eq!(
            decode_report(&header_line(REPORT_HEADER)),
            Err(ProtocolError::Missing { field: "outcome" })
        );

        let header = header_line(REPORT_HEADER);
        let cases = [
            ("outcome ascended", "no such report field"),
            (
                "outcome setup-failed nowhere uid-map x",
                "no such isolation stage",
            ),
            (
                "outcome setup-failed namespace-creation nowhere x",
                "no such setup step",
            ),
            ("outcome exited soon", "\"soon\" is not a exit status"),
            ("outcome signalled soon", "\"soon\" is not a signal number"),
            (
                "outcome timeout soon",
                "\"soon\" is not a millisecond count",
            ),
            (
                "outcome setup-failed namespace-creation uid-map bad\\q",
                "\\q is not an escape this protocol emits",
            ),
            (
                "outcome spawn-failed bad\\q",
                "\\q is not an escape this protocol emits",
            ),
        ];
        for (line, detail) in cases {
            assert_eq!(
                decode_report(&format!("{header}\n{line}\n")),
                Err(field(line, detail)),
            );
        }

        let error = field("x", "y");
        assert_eq!(error.to_string(), "\"x\" could not be read: y");
        assert_eq!(error.clone(), error);
        assert!(format!("{error:?}").contains("Field"));
        let as_error: &dyn std::error::Error = &error;
        assert!(as_error.source().is_none());
    }

    /// A reader whose every read fails, as a broken pipe does.
    struct Unreadable;

    impl std::io::Read for Unreadable {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("the pipe broke"))
        }
    }

    impl BufRead for Unreadable {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            Err(std::io::Error::other("the pipe broke"))
        }

        fn consume(&mut self, _: usize) {}
    }

    fn framed_error(text: &[u8]) -> String {
        decode_stop_control_request(&mut std::io::Cursor::new(text))
            .unwrap_err()
            .to_string()
    }

    #[test]
    fn unreadable_overlong_and_non_utf8_control_lines_are_refused() {
        let mut pipe = Unreadable;
        assert!(std::io::Read::read(&mut pipe, &mut [0]).is_err());
        pipe.consume(0);
        let broken = read_control_frame(&mut pipe).unwrap_err();
        assert_eq!(
            broken,
            field(
                "control frame",
                "could not read control frame: the pipe broke"
            )
        );
        let long = format!("control {}\n", "x".repeat(MAX_CONTROL_LINE_BYTES));
        assert!(
            read_control_frame(&mut std::io::Cursor::new(long.as_bytes()))
                .unwrap_err()
                .to_string()
                .contains(&format!(
                    "control frame line exceeds {MAX_CONTROL_LINE_BYTES} bytes"
                ))
        );
        assert_eq!(
            read_control_frame(&mut std::io::Cursor::new(b"control \xff\n")).unwrap_err(),
            field("control frame", "control frame line is not UTF-8")
        );
    }

    #[test]
    fn a_v7_header_is_refused_unless_it_is_exactly_this_build_s() {
        let version = STOP_CONTROL_PROTOCOL_VERSION;
        assert_eq!(
            decode_stop_control_request(&mut std::io::Cursor::new(b"")).unwrap_err(),
            ProtocolError::Header {
                expected: REQUEST_HEADER,
                found: String::new(),
            }
        );
        assert_eq!(
            decode_stop_control_request(&mut std::io::Cursor::new(b"OTHER 7 x\n")).unwrap_err(),
            ProtocolError::Header {
                expected: REQUEST_HEADER,
                found: "OTHER 7 x".to_owned(),
            }
        );
        let older = format!("{REQUEST_HEADER} 6 {BUILD_FINGERPRINT}\n");
        assert_eq!(
            decode_stop_control_request(&mut std::io::Cursor::new(older.as_bytes())).unwrap_err(),
            ProtocolError::Version {
                expected: version,
                found: "6".to_owned(),
            }
        );
        let extra = format!("{REQUEST_HEADER} {version} {BUILD_FINGERPRINT} more\n");
        let error = framed_error(extra.as_bytes());
        assert!(error.contains("the v7 header has extra fields"), "{error}");
    }

    #[test]
    fn a_malformed_v7_request_length_is_refused_before_the_body() {
        let header =
            format!("{REQUEST_HEADER} {STOP_CONTROL_PROTOCOL_VERSION} {BUILD_FINGERPRINT}\n");
        for (length, refusal) in [
            ("", "the request-bytes field is required"),
            ("request-bytes 12", "truncated request length line"),
            ("bytes 12\n", "expected request-bytes length"),
            (
                "request-bytes 1x\n",
                "request length must be an unsigned decimal integer",
            ),
            (
                "request-bytes \n",
                "request length must be an unsigned decimal integer",
            ),
            (
                "request-bytes 99999999999999999999999\n",
                "request length is out of range",
            ),
        ] {
            let text = format!("{header}{length}");
            let error = framed_error(text.as_bytes());
            assert!(error.contains(refusal), "{length:?}: {error}");
        }
        let text = format!("{header}request-bytes 2\n..");
        let mut bytes = text.into_bytes();
        let len = bytes.len();
        bytes[len - 2] = 0xff;
        bytes[len - 1] = 0xfe;
        assert!(framed_error(&bytes).contains("nested request is not UTF-8"));
    }

    #[test]
    fn an_oversized_stop_request_is_refused_before_it_is_framed() {
        let huge = "x".repeat(usize::try_from(STOP_REQUEST_MAX_BYTES).unwrap());
        let spec = full_spec().told(BTreeMap::from([("HUGE".to_owned(), huge)]));
        let error = encode_stop_control_request(&spec, SetupStage::RootConstruction).unwrap_err();
        assert!(
            matches!(&error, SandboxError::Refused(message) if message.contains("-byte maximum")),
            "{error:?}"
        );
    }
}
