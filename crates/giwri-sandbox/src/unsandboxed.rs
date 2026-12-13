//! Running a payload with no isolation at all, on purpose and on the record.
//!
//! This exists so that a developer on a host without a usable sandbox can still
//! run a Ritual, and for no other reason. It is never selected automatically:
//! [`crate::probe`] returning unavailable is a refusal, and an engine that then
//! ran the Waking anyway would have silently changed the execution envelope
//! while continuing to record comparisons against sandboxed runs. Reaching this
//! implementation therefore requires a caller to construct it by name.
//!
//! # What it does and does not enforce
//!
//! It enforces exactly two things, and it enforces them through the same
//! [`crate::supervision`] primitive the real sandbox uses, so that the timeout
//! and the process-group kill behave identically on both sides: the wall-clock
//! ceiling, and the collapse of everything the payload started.
//!
//! It enforces nothing else. There is no private filesystem view, so the
//! declared scopes are not bound and the payload sees the whole host
//! filesystem; the resource ceilings are not applied, because `setrlimit`
//! between fork and exec is the one thing this composition avoids; there is no
//! mount namespace, so the writable-scratch footprint has no mount to bound;
//! and network denial is not available without a network namespace. Every one
//! of those is why [`crate::SandboxKind`] is recorded on the Waking rather than
//! assumed.
//!
//! The two engine-policy ceilings — core-file bytes and the scratch footprint —
//! are recorded per dimension as **not established** on the Waking's envelope,
//! which is `docs/waking-resource-ceiling-semantics.md` §9's third legitimate
//! outcome beside enforce and refuse, and available to this backend only. That
//! is a recorded fact rather than a best-effort claim: nothing here is asked to
//! approximate a ceiling, the specification's numbers are simply not applied,
//! and the record says so. It has a price, and the price is the point: the
//! statuses are in the envelope and therefore in the reuse key, so a Waking run
//! here shares a contract with no kernel-confined one and consumes no
//! substitution at all. Every *authored* ceiling — the wall clock and the two
//! stream capture ceilings — is engine-enforced identically on both backends,
//! so there is none this path must refuse.

use crate::boundary::StopRequest;
use crate::boundary::{Sandbox, SandboxHandle, SandboxKind};
use crate::failure::SandboxError;
use crate::protocol::STOP_REQUEST_GRACE;
use crate::spec::{InputRouting, OutputRouting, SandboxSpec};
use crate::supervision::{StopDelivery, Supervised};
use std::fs::{File, OpenOptions};
use std::process::{Command, Stdio};

/// No kernel-enforced isolation. A development convenience, never a supported
/// deployment mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Unsandboxed;

impl Unsandboxed {
    /// The development implementation, constructed by name because choosing it
    /// is a decision rather than a fallback.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

fn routed(routing: &OutputRouting) -> Result<Stdio, SandboxError> {
    match routing {
        OutputRouting::Discard => Ok(Stdio::null()),
        OutputRouting::File(path) => File::create(path).map(Stdio::from).map_err(|error| {
            SandboxError::Refused(format!("{} cannot be written: {error}", path.display()))
        }),
        // Never `File::create`: an `O_CREAT` would quietly make an ordinary
        // file if the FIFO the engine promised were missing, and the payload
        // would then write into something nobody is draining under a record
        // saying its capture was enforced.
        OutputRouting::Pipe(path) => OpenOptions::new()
            .write(true)
            .open(path)
            .map(Stdio::from)
            .map_err(|error| {
                SandboxError::Refused(format!("{} cannot be written: {error}", path.display()))
            }),
    }
}

/// Where the payload reads its standard input from.
fn sourced(routing: &InputRouting) -> Result<Stdio, SandboxError> {
    match routing {
        InputRouting::Null => Ok(Stdio::null()),
        InputRouting::File(path) => File::open(path).map(Stdio::from).map_err(|error| {
            SandboxError::Refused(format!("{} cannot be read: {error}", path.display()))
        }),
    }
}

impl Sandbox for Unsandboxed {
    fn kind(&self) -> SandboxKind {
        SandboxKind::Unsandboxed
    }

    fn launch(&self, spec: &SandboxSpec) -> Result<SandboxHandle, SandboxError> {
        if spec.payload_identity() == giwri_grammar::PayloadIdentity::Root {
            return Err(SandboxError::Refused(
                "namespace-root identity requires the kernel sandbox".to_owned(),
            ));
        }
        let supervised = Self::supervised(spec)?;
        Ok(SandboxHandle::of_payload(supervised, spec.timeout()))
    }

    /// The same payload, stopped by `SIGTERM` to its own process group, then
    /// `SIGKILL` once [`STOP_REQUEST_GRACE`] has run out — the one line there
    /// is here, since there is no PID namespace to collapse.
    fn launch_stoppable(
        &self,
        spec: &SandboxSpec,
        stop: &StopRequest,
    ) -> Result<SandboxHandle, SandboxError> {
        let supervised = Self::supervised(spec)?.stoppable(
            stop.clone(),
            StopDelivery::Signal,
            STOP_REQUEST_GRACE,
        );
        Ok(SandboxHandle::of_payload(supervised, spec.timeout()))
    }
}

impl Unsandboxed {
    fn supervised(spec: &SandboxSpec) -> Result<Supervised, SandboxError> {
        spec.validate()?;
        if !spec.runtime().is_empty() {
            // The one authorization this implementation must not approximate.
            // Everything else it omits it omits *downwards*: an unbound scope
            // leaves the payload seeing more host than it should, which is
            // recorded on the Waking as `SandboxKind::Unsandboxed` and compared
            // against nothing. A Runtime realization is not like that. Ignoring
            // it would run the payload against this host's `/usr` and `/lib`
            // while the Waking records the realization it never used, which is
            // the one thing a hermetic Runtime exists to make impossible.
            return Err(SandboxError::Refused(
                "a Runtime realization projects userspace that only a private mount namespace can \
                 supply: the development implementation would run the payload against this host's \
                 own userspace instead, and record a realization it never used"
                    .to_owned(),
            ));
        }
        let Some((program, arguments)) = spec.argv().split_first() else {
            return Err(SandboxError::Refused(
                "the development implementation has no payload to run: the no-payload form \
                 exists to prove a real sandbox's setup steps, and there are none here"
                    .to_owned(),
            ));
        };

        let mut command = Command::new(program);
        command
            .args(arguments)
            .current_dir(spec.sandbox_root())
            .stdin(sourced(spec.stdin())?)
            .stdout(routed(spec.stdout())?)
            .stderr(routed(spec.stderr())?)
            .env_clear()
            .envs(spec.environment())
            // The bootstrap realization has no private facility, so a file
            // delivery is placed on the host by the engine before this point
            // and never reaches here; the environment half is delivered
            // identically on both realizations.
            .envs(
                spec.secrets()
                    .environment()
                    .iter()
                    .map(|(name, value)| (name, value.expose_for_delivery())),
            );

        Supervised::start(command, spec.timeout())
            .map_err(|error| SandboxError::unstartable(program, &error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boundary::{CaptureRouting, TerminalOutcome};
    use crate::capture::{COMPLETION_GRACE, CaptureEndpoint};
    use crate::spec::{
        CaptureMode, CapturedBytes, NetworkAuthority, ScopeGrant, StreamCapture, Writability,
    };
    use giwri_grammar::StreamName;
    use giwri_grammar::ViewPath;
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    fn refusal(spec: &SandboxSpec) -> String {
        Unsandboxed::new()
            .launch(spec)
            .expect_err("the specification cannot be carried out")
            .refusal()
            .expect("an unrealizable specification is refused, never approximated")
            .to_owned()
    }

    #[test]
    fn an_unsandboxed_backend_refuses_an_explicit_namespace_root_request() {
        let scratch = tempfile::tempdir().unwrap();
        let request = spec(scratch.path(), "true")
            .identifying_payload_as(giwri_grammar::PayloadIdentity::Root);
        assert!(refusal(&request).contains("requires the kernel sandbox"));
    }

    fn spec(root: &Path, script: &str) -> SandboxSpec {
        SandboxSpec::new(
            root.to_path_buf(),
            vec!["/bin/sh".to_owned(), "-c".to_owned(), script.to_owned()],
            Duration::from_secs(30),
        )
    }

    /// The development implementation stops a running payload through its
    /// own process group, and refuses what it would refuse to launch.
    #[test]
    fn a_stoppable_payload_is_ended_through_its_group() {
        let scratch = tempfile::tempdir().unwrap();
        let stop = StopRequest::new();
        let handle = Unsandboxed::new()
            .launch_stoppable(&spec(scratch.path(), "exec sleep 30"), &stop)
            .unwrap();
        stop.request();
        assert_eq!(
            handle.wait().unwrap(),
            TerminalOutcome::Signalled { signal: 15 }
        );

        let empty = SandboxSpec::new(
            scratch.path().to_path_buf(),
            Vec::new(),
            Duration::from_secs(1),
        );
        assert!(Unsandboxed::new().launch_stoppable(&empty, &stop).is_err());
    }

    #[test]
    fn the_development_implementation_never_claims_kernel_enforcement() {
        let sandbox = Unsandboxed::new();
        assert_eq!(sandbox.kind(), SandboxKind::Unsandboxed);
        assert!(!sandbox.kind().is_kernel_enforced());
        assert_eq!(sandbox.kind().keyword(), "unsandboxed");
        assert_eq!(sandbox, Unsandboxed);
        assert!(format!("{sandbox:?}").contains("Unsandboxed"));
    }

    #[test]
    fn a_payload_runs_with_exactly_the_environment_it_was_told() {
        let scratch = tempfile::tempdir().unwrap();
        let output = scratch.path().join("out");
        // `CARGO_PKG_NAME` is set in this process by the test runner, so its
        // absence in the payload is evidence that nothing ambient crossed
        // rather than evidence that the variable was never set. `PATH` would
        // not do: a shell synthesizes one when it is unset.
        assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
        let spec = spec(
            scratch.path(),
            "printf '%s|%s|%s' \"$GREETING\" \"$CARGO_PKG_NAME\" \"$(pwd)\"",
        )
        .told(BTreeMap::from([("GREETING".to_owned(), "hi".to_owned())]))
        .routing(OutputRouting::File(output.clone()), OutputRouting::Discard);

        let handle = Unsandboxed::new().launch(&spec).unwrap();
        assert_eq!(handle.kind(), SandboxKind::Unsandboxed);
        assert!(handle.pid() > 0);
        assert_eq!(handle.wait().unwrap(), TerminalOutcome::Exited { code: 0 });

        let written = std::fs::read_to_string(&output).unwrap();
        let fields: Vec<&str> = written.split('|').collect();
        assert_eq!(fields[0], "hi");
        assert_eq!(fields[1], "", "nothing ambient is inherited");
        assert_eq!(fields.len(), 3);
        assert_eq!(
            std::fs::canonicalize(fields[2]).unwrap(),
            std::fs::canonicalize(scratch.path()).unwrap()
        );
    }

    /// The environment half of §8's ephemeral delivery reaches the payload on
    /// the bootstrap realization too, beside the composed non-secret
    /// environment and without being merged into it.
    #[test]
    fn a_delivered_secret_reaches_the_payload_beside_the_composed_environment() {
        use crate::spec::{DeliveredSecret, SecretDelivery};

        let scratch = tempfile::tempdir().unwrap();
        let output = scratch.path().join("out");
        let spec = spec(scratch.path(), "printf '%s|%s' \"$GREETING\" \"$API_KEY\"")
            .told(BTreeMap::from([("GREETING".to_owned(), "hi".to_owned())]))
            .delivering(SecretDelivery::none().telling(BTreeMap::from([(
                "API_KEY".to_owned(),
                DeliveredSecret::new("sk_live"),
            )])))
            .routing(OutputRouting::File(output.clone()), OutputRouting::Discard);

        assert!(
            !format!("{spec:?}").contains("sk_live"),
            "the specification that carries it must still not render it"
        );
        let handle = Unsandboxed::new().launch(&spec).unwrap();
        assert_eq!(handle.wait().unwrap(), TerminalOutcome::Exited { code: 0 });
        assert_eq!(std::fs::read_to_string(&output).unwrap(), "hi|sk_live");
        assert!(
            spec.environment().len() == 1,
            "the composed environment gained nothing: it is what the engine retains"
        );
    }

    #[test]
    fn an_exit_status_and_a_signal_stay_distinct() {
        let scratch = tempfile::tempdir().unwrap();
        assert_eq!(
            Unsandboxed::new()
                .launch(&spec(scratch.path(), "exit 5"))
                .unwrap()
                .wait()
                .unwrap(),
            TerminalOutcome::Exited { code: 5 }
        );
        assert_eq!(
            Unsandboxed::new()
                .launch(&spec(scratch.path(), "kill -9 $$"))
                .unwrap()
                .wait()
                .unwrap(),
            TerminalOutcome::Signalled { signal: 9 }
        );
    }

    /// The equivalence the brief requires: a ceiling here collapses everything
    /// the payload started, exactly as the real sandbox's does, because both
    /// go through the same supervisor.
    #[test]
    fn a_ceiling_collapses_everything_the_payload_started() {
        let scratch = tempfile::tempdir().unwrap();
        let beats = scratch.path().join("beats");
        let script = format!(
            "( while : ; do printf x >> {beats} ; sleep 0.02 ; done ) & sleep 30",
            beats = beats.display()
        );
        let limit = Duration::from_millis(300);
        let spec = SandboxSpec::new(
            scratch.path().to_path_buf(),
            vec!["/bin/sh".to_owned(), "-c".to_owned(), script],
            limit,
        );

        assert_eq!(
            Unsandboxed::new().launch(&spec).unwrap().wait().unwrap(),
            TerminalOutcome::TimedOut { limit }
        );
        let at_kill = std::fs::read(&beats).unwrap().len();
        assert!(at_kill > 0, "the grandchild must have been running");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(std::fs::read(&beats).unwrap().len(), at_kill);
    }

    #[test]
    fn a_specification_it_cannot_carry_out_is_refused_rather_than_approximated() {
        let scratch = tempfile::tempdir().unwrap();

        let no_payload = SandboxSpec::new(
            scratch.path().to_path_buf(),
            Vec::new(),
            Duration::from_secs(1),
        );
        assert!(refusal(&no_payload).contains("no payload to run"));

        let invalid = SandboxSpec::new(
            PathBuf::from("relative"),
            vec!["/bin/true".to_owned()],
            Duration::from_secs(1),
        );
        assert!(matches!(
            Unsandboxed::new().launch(&invalid),
            Err(SandboxError::Refused(_))
        ));

        let unwritable = spec(scratch.path(), "true").routing(
            OutputRouting::File(scratch.path().join("absent").join("out")),
            OutputRouting::Discard,
        );
        assert!(refusal(&unwritable).contains("cannot be written"));
        let unwritable_error = spec(scratch.path(), "true").routing(
            OutputRouting::Discard,
            OutputRouting::File(scratch.path().join("absent").join("err")),
        );
        assert!(matches!(
            Unsandboxed::new().launch(&unwritable_error),
            Err(SandboxError::Refused(_))
        ));
    }

    /// The one thing this implementation refuses rather than omits. Everything
    /// else it leaves out leaves the payload with *more* than a sandbox would
    /// give it, recorded as [`SandboxKind::Unsandboxed`]. Running a payload
    /// against this host's userspace while its Waking records a hermetic
    /// realization is not that: it is a Waking whose recorded Runtime is a
    /// fiction.
    #[test]
    fn a_runtime_realization_is_refused_rather_than_run_against_the_hosts_own_userspace() {
        let scratch = tempfile::tempdir().unwrap();
        let projected =
            spec(scratch.path(), "true").projecting(vec![crate::spec::RuntimeProjection::new(
                scratch.path().join("rootfs"),
                PathBuf::from("/"),
            )]);
        let refused = refusal(&projected);
        assert!(
            refused.contains("only a private mount namespace can supply"),
            "{refused}"
        );
        assert!(
            refused.contains("record a realization it never used"),
            "{refused}"
        );

        spec(scratch.path(), "true")
            .validate()
            .expect("a bootstrap realization projects nothing and is unaffected");
    }

    #[test]
    fn a_payload_image_that_is_not_there_is_reported_as_such() {
        let scratch = tempfile::tempdir().unwrap();
        let spec = SandboxSpec::new(
            scratch.path().to_path_buf(),
            vec![scratch.path().join("no-such-program").display().to_string()],
            Duration::from_secs(1),
        );
        let error = Unsandboxed::new()
            .launch(&spec)
            .expect_err("there is no such payload image");
        let unavailability = error.unavailability().expect("the image is unreachable");
        assert!(unavailability.diagnosis().contains("no-such-program"));
    }

    /// Declared scopes and network denial are accepted and then not enforced.
    /// The test states that explicitly so the gap is a recorded property of the
    /// development implementation rather than a surprise.
    #[test]
    fn declared_scopes_and_network_denial_are_accepted_but_not_enforced() {
        let scratch = tempfile::tempdir().unwrap();
        let outside = scratch.path().join("outside-every-scope");
        std::fs::write(&outside, b"reachable").unwrap();
        let output = scratch.path().join("out");

        let spec = spec(scratch.path(), &format!("cat {}", outside.display()))
            .granting(vec![ScopeGrant::new(
                ViewPath::new("/app").unwrap(),
                scratch.path().join("app"),
                Writability::ReadOnly,
            )])
            .reaching(NetworkAuthority::Denied)
            .routing(OutputRouting::File(output.clone()), OutputRouting::Discard);

        assert_eq!(
            Unsandboxed::new().launch(&spec).unwrap().wait().unwrap(),
            TerminalOutcome::Exited { code: 0 }
        );
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            "reachable",
            "with no mount namespace the payload reads a path no scope granted"
        );
    }

    /// One attempt of the development implementation, with both output streams
    /// on engine-created FIFOs and a declared value on standard input.
    ///
    /// The whole of the one-way boundary, end to end, on the path that has no
    /// kernel isolation to hide behind: what the payload read, what it wrote,
    /// and where the engine kept it.
    fn piped(
        root: &Path,
        script: &str,
        stdin: InputRouting,
        modes: (CaptureMode, CaptureMode),
    ) -> (TerminalOutcome, StreamCapture, StreamCapture) {
        let capture = root.join("capture");
        std::fs::create_dir_all(&capture).unwrap();
        let out = CaptureEndpoint::create(capture.join("stdout")).unwrap();
        let err = CaptureEndpoint::create(capture.join("stderr")).unwrap();
        let spec = spec(root, script)
            .routing(
                OutputRouting::Pipe(out.path().to_path_buf()),
                OutputRouting::Pipe(err.path().to_path_buf()),
            )
            .reading(stdin);

        let routing = CaptureRouting::none()
            .draining(StreamName::Stdout, out, modes.0)
            .draining(StreamName::Stderr, err, modes.1);
        let (outcome, mut streams) = Unsandboxed::new()
            .launch(&spec)
            .expect("the payload started")
            .draining(routing)
            .wait_draining()
            .expect("the payload ended");
        let said = streams.take(StreamName::Stdout).unwrap().unwrap();
        let complained = streams.take(StreamName::Stderr).unwrap().unwrap();
        assert!(streams.is_empty(), "both streams were claimed");
        (outcome, said, complained)
    }

    fn bytes(capture: &StreamCapture) -> Vec<u8> {
        match capture.head() {
            CapturedBytes::Resident(bytes) => bytes.clone(),
            CapturedBytes::Spilled(path) => std::fs::read(path).unwrap(),
        }
    }

    /// The bytes cross in both directions, exactly, and the payload never
    /// names either endpoint: it is handed descriptors.
    #[test]
    fn a_declared_value_reaches_standard_input_and_both_streams_come_back() {
        let scratch = tempfile::tempdir().unwrap();
        let value = scratch.path().join("value");
        std::fs::write(&value, b"the declared value").unwrap();

        let (outcome, said, complained) = piped(
            scratch.path(),
            "cat ; printf 'went wrong' >&2",
            InputRouting::File(value),
            (
                CaptureMode::Semantic { limit: 1_024 },
                CaptureMode::Diagnostic,
            ),
        );

        assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });
        assert_eq!(bytes(&said), b"the declared value");
        assert!(said.complete() && !said.breached());
        assert_eq!(bytes(&complained), b"went wrong");
        assert_eq!(complained.mode(), CaptureMode::Diagnostic);
    }

    /// A semantic capture larger than the resident budget spills to a file
    /// beside its own endpoint, and the value read back is the whole of it.
    #[test]
    fn a_large_semantic_capture_spills_beside_its_own_endpoint() {
        let scratch = tempfile::tempdir().unwrap();
        let says = crate::spec::CAPTURE_BUDGET_BYTES + 4_096;
        let (outcome, said, _) = piped(
            scratch.path(),
            &format!("head -c {says} /dev/zero | tr '\\0' p"),
            InputRouting::Null,
            (
                CaptureMode::Semantic {
                    limit: says as u64 * 2,
                },
                CaptureMode::Discard,
            ),
        );

        assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });
        assert_eq!(
            said.head(),
            &CapturedBytes::Spilled(scratch.path().join("capture").join("stdout.spill")),
            "the spill is derived from the capture's own endpoint path"
        );
        assert_eq!(bytes(&said).len(), says);
        assert!(said.complete() && !said.breached());
    }

    /// An undeclared standard input is empty rather than the engine's own.
    #[test]
    fn a_payload_with_no_declared_standard_input_reads_nothing() {
        let scratch = tempfile::tempdir().unwrap();
        let (outcome, said, _) = piped(
            scratch.path(),
            "wc -c",
            InputRouting::Null,
            (CaptureMode::Semantic { limit: 1_024 }, CaptureMode::Discard),
        );

        assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });
        assert_eq!(
            String::from_utf8(bytes(&said)).unwrap().trim(),
            "0",
            "the payload read an empty standard input, not the engine's"
        );
    }

    /// A standard-input value the engine cannot open is a refusal before
    /// anything is started, not a payload that silently read nothing.
    #[test]
    fn a_standard_input_that_cannot_be_opened_is_refused_before_the_payload() {
        let scratch = tempfile::tempdir().unwrap();
        let refusal = refusal(
            &spec(scratch.path(), "true")
                .reading(InputRouting::File(scratch.path().join("no-such-value"))),
        );
        assert!(refusal.contains("cannot be read"), "{refusal}");
    }

    /// A FIFO the engine promised and did not create is refused rather than
    /// created as an ordinary file nobody is draining.
    #[test]
    fn an_absent_pipe_is_refused_rather_than_created_as_an_ordinary_file() {
        let scratch = tempfile::tempdir().unwrap();
        let missing = scratch.path().join("absent").join("stdout");
        let refusal = refusal(
            &spec(scratch.path(), "true")
                .routing(OutputRouting::Pipe(missing.clone()), OutputRouting::Discard),
        );
        assert!(refusal.contains("cannot be written"), "{refusal}");
        assert!(
            !missing.exists(),
            "and nothing was created in its place, which an O_CREAT would have done"
        );
    }

    /// The development implementation has no PID namespace, so a descendant
    /// that outlives the payload keeps the write end open. The completion
    /// grace ends the group, the stream reaches its end, and the reader is
    /// bounded by the attempt rather than by the escapee's lifetime.
    ///
    /// The real sandbox reaches this path too and finds nothing to do: stage 2
    /// is PID 1 of the payload's namespace, so its exit has already collapsed
    /// every descendant. One implementation for both is what keeps the two
    /// comparable.
    #[test]
    fn a_stream_that_outlives_the_payload_is_ended_by_the_completion_grace() {
        let scratch = tempfile::tempdir().unwrap();
        let began = std::time::Instant::now();
        let (outcome, said, _) = piped(
            scratch.path(),
            "( sleep 300 ) & printf 'before' ; exit 0",
            InputRouting::Null,
            (CaptureMode::Semantic { limit: 1_024 }, CaptureMode::Discard),
        );
        let took = began.elapsed();

        assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });
        assert_eq!(bytes(&said), b"before");
        assert!(
            took < COMPLETION_GRACE * 3,
            "the reader is bounded by the grace, not by the escapee: {took:?}"
        );
    }
}
