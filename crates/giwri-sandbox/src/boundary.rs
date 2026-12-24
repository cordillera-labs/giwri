//! The replaceable boundary itself: what a sandbox is, what it yields, and
//! what kind of thing produced it.
//!
//! [`SandboxKind`] is the load-bearing part of this module. Every Waking
//! records the kind it ran under, because a sandboxed run and an unsandboxed
//! one are different execution envelopes and comparing them without saying so
//! quietly breaks the comparability contract. There is no variant meaning
//! "sandboxed if the host allowed it": unavailability is refusal, never
//! degradation, and the two implementations are separately constructed by a
//! caller who has decided which one it wants.

#[cfg(target_os = "linux")]
use crate::failure::SandboxError;
#[cfg(target_os = "linux")]
use crate::spec::SandboxSpec;
use std::fmt;
use std::time::Duration;

/// The portable identity every kernel-sandboxed V1 payload receives.
///
/// This is a sandbox execution invariant rather than anything a Ritual author
/// or a Runtime provider chooses. A command Summon may expressly select
/// namespace-local root; an OCI image's `Config.User` cannot choose or
/// override either identity.
/// Construction is a different job done by a different identity — stage 2 builds
/// the private root as uid 0 of its own user namespace — and this is the
/// identity that construction root is finally mapped down to, once every
/// privileged setup step is complete and before any payload code runs.
pub const SANDBOX_PAYLOAD_UID: u32 = giwri_grammar::PayloadIdentity::User.uid();
/// The portable primary group every kernel-sandboxed V1 payload receives.
///
/// The payload namespace maps this one gid and denies `setgroups` before it, so
/// no host supplementary group is ever mapped into the sandbox identity.
pub const SANDBOX_PAYLOAD_GID: u32 = giwri_grammar::PayloadIdentity::User.gid();

#[cfg(target_os = "linux")]
use crate::capture::CaptureEndpoint;
#[cfg(target_os = "linux")]
use crate::failure::{Unavailability, UnavailableReason};
#[cfg(target_os = "linux")]
use crate::protocol::{CacheFallback, decode_cache_fallbacks, decode_report, payload_started};
#[cfg(target_os = "linux")]
use crate::spec::{CaptureMode, StreamCapture};
#[cfg(target_os = "linux")]
use crate::supervision::{Reader, RunOutcome, StreamDrain, Supervised};
#[cfg(target_os = "linux")]
use giwri_grammar::StreamName;
#[cfg(target_os = "linux")]
use std::sync::Arc;
#[cfg(target_os = "linux")]
use std::sync::atomic::AtomicBool;

/// A request to stop one running Waking, shared between the thread that
/// waits on it and the coordinator that decides to stop it.
///
/// Setting it is not the stop: the durable stop claim the coordinator admits
/// first is what makes the member `cancelled` (plan §4.8). This is only the
/// delivery, which a stoppable launch's wait loop acts on — termination, the
/// grace, then a forced kill of the whole process tree — and which may be
/// requested before the launch has even happened.
#[derive(Debug, Clone, Default)]
pub struct StopRequest(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl StopRequest {
    /// A request nobody has made yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Requests the stop. Idempotent: a second request changes nothing.
    pub fn request(&self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Whether the stop has been requested.
    #[must_use]
    pub fn is_requested(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// What kind of isolation a Waking actually ran under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SandboxKind {
    /// Linux user, mount, PID, IPC, UTS and optionally network namespaces, a
    /// pivoted private root, and an enforced Landlock ruleset.
    LinuxNamespaces,
    /// No kernel-enforced isolation at all. A development convenience, never a
    /// supported deployment mode.
    Unsandboxed,
}

impl SandboxKind {
    /// Both kinds, strongest first.
    pub const ALL: [Self; 2] = [Self::LinuxNamespaces, Self::Unsandboxed];

    /// The stable wire spelling of this kind, which is what a Waking records.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::LinuxNamespaces => "linux-namespaces",
            Self::Unsandboxed => "unsandboxed",
        }
    }

    /// The kind a wire spelling names, or `None` when it names none.
    #[must_use]
    pub fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.keyword() == value)
    }

    /// Whether the operating system, rather than convention, enforced the
    /// execution-view contract.
    #[must_use]
    pub const fn is_kernel_enforced(self) -> bool {
        matches!(self, Self::LinuxNamespaces)
    }

    /// The environment defaults this backend's own facilities supply, which an
    /// authored Runtime `env` overrides and a provider default does not.
    ///
    /// The kernel sandbox names its home facility as `HOME`. The explicitly
    /// unsandboxed path creates no facility and supplies nothing.
    #[must_use]
    pub fn facility_environment(self) -> std::collections::BTreeMap<String, String> {
        match self {
            Self::LinuxNamespaces => std::collections::BTreeMap::from([(
                "HOME".to_owned(),
                crate::spec::HOME_FACILITY.to_owned(),
            )]),
            Self::Unsandboxed => std::collections::BTreeMap::new(),
        }
    }

    /// Numeric identity the payload actually observes for this realization.
    ///
    /// Kernel-sandboxed execution follows the Summon's declared namespace
    /// identity. Unsandboxed execution cannot
    /// synthesize that identity and does not pretend to: the payload is an
    /// ordinary child of the engine process and observes the invoking host
    /// account, which is one of the reasons that realization stays weak.
    #[must_use]
    pub fn effective_identity(self, identity: giwri_grammar::PayloadIdentity) -> (u32, u32) {
        match self {
            Self::LinuxNamespaces => match identity {
                giwri_grammar::PayloadIdentity::User => (SANDBOX_PAYLOAD_UID, SANDBOX_PAYLOAD_GID),
                giwri_grammar::PayloadIdentity::Root => (0, 0),
            },
            Self::Unsandboxed => unsandboxed_identity(),
        }
    }
}

#[cfg(target_os = "linux")]
fn unsandboxed_identity() -> (u32, u32) {
    (
        nix::unistd::getuid().as_raw(),
        nix::unistd::getgid().as_raw(),
    )
}

/// A non-Linux build compiles this crate — `scripts/portable-check.sh` proves
/// the Linux-only helper and executor stay behind their `cfg` gates — but it
/// provides no path that executes a payload at all, so no identity is ever
/// observed there. Saying so with the kernel's own spelling for an identity
/// that maps to nothing is truthful; claiming uid 0 would not be.
#[cfg(not(target_os = "linux"))]
const fn unsandboxed_identity() -> (u32, u32) {
    (65_534, 65_534)
}

impl fmt::Display for SandboxKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// How a Waking that existed came to an end.
///
/// Setup and spawn failures are deliberately absent: they are
/// [`SandboxError`]s, because a Waking that never started is not a Waking that
/// ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalOutcome {
    /// The payload chose its own exit status.
    Exited {
        /// The status it chose.
        code: i32,
    },
    /// The payload, or the sandbox around it, was terminated by a signal.
    Signalled {
        /// The signal number.
        signal: i32,
    },
    /// The wall-clock ceiling was reached and everything in the sandbox was
    /// killed.
    TimedOut {
        /// The ceiling that was reached.
        limit: Duration,
    },
}

impl fmt::Display for TerminalOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exited { code } => write!(f, "exited {code}"),
            Self::Signalled { signal } => write!(f, "signalled {signal}"),
            Self::TimedOut { limit } => write!(f, "timed out after {}ms", limit.as_millis()),
        }
    }
}

/// Which of a payload's streams the engine drains, through which endpoint, and
/// for what.
///
/// The endpoints come from the engine because the engine created them: the
/// FIFOs live in a directory it owns, outside every declared scope, and their
/// paths are already in the specification the helper was handed. What this adds
/// is the *policy* — and the policy stays out of the wire request, because the
/// helper opens a path and what the engine keeps is the engine's business.
#[cfg(target_os = "linux")]
#[derive(Debug, Default)]
pub struct CaptureRouting {
    streams: Vec<(StreamName, CaptureEndpoint, CaptureMode)>,
}

#[cfg(target_os = "linux")]
impl CaptureRouting {
    /// Draining nothing, which is every Waking whose streams no slot claims
    /// and whose diagnostic capture is not kept.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            streams: Vec::new(),
        }
    }

    /// The same routing, additionally draining `stream` through `endpoint`
    /// under `mode`.
    ///
    /// # Panics
    ///
    /// When `stream` is already routed. One stream has one reader:
    /// [`DrainedStreams::take`] answers a name with the one capture recorded
    /// under it, so a second reader under the same name would run to its end
    /// and never be collected. That is a caller constructing the routing
    /// wrongly, never a condition of the Waking, so it is refused here rather
    /// than tolerated as data.
    #[must_use]
    pub fn draining(
        mut self,
        stream: StreamName,
        endpoint: CaptureEndpoint,
        mode: CaptureMode,
    ) -> Self {
        assert!(
            self.streams.iter().all(|(routed, ..)| *routed != stream),
            "{stream} is already routed: one stream has one reader"
        );
        self.streams.push((stream, endpoint, mode));
        self
    }
}

/// A launched sandbox, waiting to report how it ended.
#[cfg(target_os = "linux")]
#[derive(Debug)]
pub struct SandboxHandle {
    kind: SandboxKind,
    limit: Duration,
    supervised: Supervised,
    drain: Option<StreamDrain>,
}

/// What one attempt's own streams came to, beside the terminal fact.
///
/// Empty for a Waking whose streams nothing drained, which is every Waking the
/// availability probe and the boundary's own specimens run.
#[cfg(target_os = "linux")]
#[derive(Debug, Default)]
pub struct DrainedStreams(Vec<(StreamName, std::io::Result<StreamCapture>)>);

#[cfg(target_os = "linux")]
impl DrainedStreams {
    /// What `stream`'s reader observed, or `None` when nothing drained it.
    ///
    /// # Errors
    ///
    /// Returns the filesystem error the engine could not keep the capture
    /// with, which is an engine-side storage fault rather than anything the
    /// payload did.
    pub fn take(&mut self, stream: StreamName) -> Option<std::io::Result<StreamCapture>> {
        let at = self.0.iter().position(|(named, _)| *named == stream)?;
        Some(self.0.swap_remove(at).1)
    }

    /// Whether anything was drained at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(target_os = "linux")]
impl SandboxHandle {
    /// The handle onto a supervised helper, whose report carries the terminal
    /// fact.
    pub(crate) const fn of_helper(supervised: Supervised, limit: Duration) -> Self {
        Self {
            kind: SandboxKind::LinuxNamespaces,
            limit,
            supervised,
            drain: None,
        }
    }

    /// The handle onto a payload supervised directly, with no isolation
    /// between it and the engine.
    pub(crate) const fn of_payload(supervised: Supervised, limit: Duration) -> Self {
        Self {
            kind: SandboxKind::Unsandboxed,
            limit,
            supervised,
            drain: None,
        }
    }

    /// The same handle, draining the payload's own streams under `routing`.
    ///
    /// Called between the launch and the wait, because the readers have to be
    /// running while the payload does: a ceiling enforced by a reader that
    /// started afterwards would be a ceiling measured after the fact, which is
    /// the thing the FIFO transport exists to avoid.
    ///
    #[must_use]
    pub fn draining(mut self, routing: CaptureRouting) -> Self {
        let breached = Arc::new(AtomicBool::new(false));
        let give_up = Arc::new(AtomicBool::new(false));
        let mut engine_ends = Vec::new();
        let mut readers = Vec::new();
        for (stream, endpoint, mode) in routing.streams {
            // Beside the endpoint rather than inside the capture directory's
            // own naming: a spill belongs to exactly one capture, and deriving
            // it from that capture's own path is what keeps the two from ever
            // being paired wrongly.
            let spill = endpoint.path().with_extension("spill");
            let (reading, engine_end) = endpoint.split();
            let (raising, giving_up) = (Arc::clone(&breached), Arc::clone(&give_up));
            readers.push(Reader {
                stream,
                reading: std::thread::spawn(move || {
                    crate::capture::capture(reading, mode, spill, &raising, &giving_up)
                }),
            });
            engine_ends.push(engine_end);
        }
        self.drain = Some(StreamDrain::new(engine_ends, readers, breached, give_up));
        self
    }

    /// What kind of isolation this Waking is running under.
    #[must_use]
    pub const fn kind(&self) -> SandboxKind {
        self.kind
    }

    /// The engine-visible process identifier of the sandbox, which is the
    /// stage-1 helper for a real sandbox and the payload itself otherwise.
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.supervised.pid()
    }

    /// Waits for the sandbox to end, killing everything in it if the
    /// wall-clock ceiling is reached first.
    ///
    /// # Errors
    ///
    /// Returns the setup or spawn failure the sandbox reported, or an
    /// [`SandboxError::Unavailable`] when a real sandbox ended without a
    /// report this build can read — whether it announced a foreign protocol,
    /// or died before its payload-started marker, which is setup's death and
    /// never a Waking's terminal fact.
    pub fn wait(self) -> Result<TerminalOutcome, SandboxError> {
        self.wait_draining().map(|(outcome, _)| outcome)
    }

    /// Waits as [`Self::wait`] does, and additionally hands back what the
    /// payload's own streams came to.
    ///
    /// The two travel together because they are observed together: the wait is
    /// what ends the readers, and a caller that had to ask twice could be
    /// handed a terminal fact whose captures were still arriving.
    ///
    /// # Errors
    ///
    /// The same failures [`Self::wait`] reports.
    pub fn wait_draining(self) -> Result<(TerminalOutcome, DrainedStreams), SandboxError> {
        self.wait_reporting()
            .map(|(outcome, streams, _)| (outcome, streams))
    }

    /// Waits as [`Self::wait_draining`] does, and additionally hands back
    /// every cache whose overlay the helper could not mount.
    ///
    /// A report that notes none, an unreadable one, and the unsandboxed path
    /// — which mounts nothing — all hand back none.
    ///
    /// # Errors
    ///
    /// The same failures [`Self::wait`] reports.
    pub fn wait_reporting(
        self,
    ) -> Result<(TerminalOutcome, DrainedStreams, Vec<CacheFallback>), SandboxError> {
        let kind = self.kind;
        let limit = self.limit;
        let mut drain = self.drain;
        let outcome = self
            .supervised
            .wait_draining(drain.as_mut())
            .map_err(unwaitable)?;
        let streams = DrainedStreams(drain.map(StreamDrain::collect).unwrap_or_default());
        let fallbacks = if kind == SandboxKind::Unsandboxed {
            Vec::new()
        } else {
            decode_cache_fallbacks(outcome.captured()).unwrap_or_default()
        };
        Self::terminal(kind, limit, &outcome).map(|terminal| (terminal, streams, fallbacks))
    }

    /// The terminal fact one ended sandbox reports.
    fn terminal(
        kind: SandboxKind,
        limit: Duration,
        outcome: &RunOutcome,
    ) -> Result<TerminalOutcome, SandboxError> {
        if kind == SandboxKind::Unsandboxed {
            return Ok(direct_outcome(outcome, limit));
        }

        // A report is believed whenever it can be read, whatever status the
        // helper exited with: the helper's own status is an implementation
        // detail of the composition, while the report is the recorded fact.
        if let Ok(report) = decode_report(outcome.captured()) {
            return report.into_outcome();
        }
        // No readable report. Whether the death was a Waking's or setup's is
        // decided by the payload-started marker, which stage 2 writes the
        // moment its payload exists: behind the marker a kill or the backstop
        // ended a running payload, which the ambiguous terminal facts below
        // exist to record, while before it nothing had started and a Waking
        // that never started is not a Waking that ended.
        match outcome {
            RunOutcome::TimedOut { .. } | RunOutcome::Signalled { .. }
                if payload_started(outcome.captured()) =>
            {
                Ok(direct_outcome(outcome, limit))
            }
            RunOutcome::Signalled { signal, captured } => {
                Err(SandboxError::Unavailable(Unavailability::new(
                    UnavailableReason::HelperDiedInSetup,
                    format!(
                        "the sandbox helper was killed by signal {signal} during isolation \
                         setup, before any payload started: {captured:?}"
                    ),
                )))
            }
            RunOutcome::TimedOut { captured } => {
                Err(SandboxError::Unavailable(Unavailability::new(
                    UnavailableReason::HelperDiedInSetup,
                    format!(
                        "the sandbox helper was ended by the engine's backstop during \
                         isolation setup, before any payload started: {captured:?}"
                    ),
                )))
            }
            RunOutcome::Exited { code, captured } => {
                Err(SandboxError::Unavailable(Unavailability::new(
                    UnavailableReason::HelperProtocolMismatch,
                    format!(
                        "the sandbox helper exited {code} without a readable report: {captured:?}"
                    ),
                )))
            }
        }
    }
}

/// A sandbox whose process cannot even be waited on has told the engine
/// nothing, so there is no terminal fact to record and the host is what is in
/// question.
#[cfg(target_os = "linux")]
// The signature is dictated by `Result::map_err`, which hands the error over by
// value. Taking a reference instead would force a closure at the call site, and
// a closure that only a failure can enter is a function no test can reach.
#[allow(clippy::needless_pass_by_value)]
fn unwaitable(error: std::io::Error) -> SandboxError {
    SandboxError::Unavailable(Unavailability::new(
        UnavailableReason::ProbeFailed,
        format!("the sandbox process could not be waited on: {error}"),
    ))
}

#[cfg(target_os = "linux")]
fn direct_outcome(outcome: &RunOutcome, limit: Duration) -> TerminalOutcome {
    match *outcome {
        RunOutcome::Exited { code, .. } => TerminalOutcome::Exited { code },
        RunOutcome::Signalled { signal, .. } => TerminalOutcome::Signalled { signal },
        RunOutcome::TimedOut { .. } => TerminalOutcome::TimedOut { limit },
    }
}

/// One way of running a Waking under a stated degree of isolation.
///
/// The trait exists so the mechanism can be replaced — a future VM-backed or
/// remote implementation, or the development implementation that provides none
/// — without the Waking lifecycle learning anything about namespaces. What the
/// lifecycle does learn is [`Sandbox::kind`], which it records.
///
/// Implementations are shared by local worker threads: `launch` may be called
/// concurrently for distinct Awakenings and must not rely on serialized calls.
#[cfg(target_os = "linux")]
pub trait Sandbox: Sync {
    /// What kind of isolation this implementation provides. Recorded on every
    /// Waking it runs.
    fn kind(&self) -> SandboxKind;

    /// Starts `spec` and hands back a handle onto it.
    ///
    /// Isolation setup happens after this returns: the handle's
    /// [`SandboxHandle::wait`] is where a setup failure surfaces, because the
    /// stage that performs setup is the sandbox itself.
    ///
    /// # Errors
    ///
    /// Returns [`SandboxError::Refused`] when the specification cannot be
    /// realized and [`SandboxError::Unavailable`] when the host cannot provide
    /// this kind of isolation at all. Neither leaves a process running.
    fn launch(&self, spec: &SandboxSpec) -> Result<SandboxHandle, SandboxError>;

    /// Starts `spec` as [`Self::launch`] does, so that `stop` can end it while
    /// it runs: its wait delivers the request once — a control frame to a
    /// helper, `SIGTERM` to a directly supervised payload's group — and kills
    /// the whole tree once the grace has run out.
    ///
    /// # Errors
    ///
    /// As [`Self::launch`]. The default refuses, because an implementation
    /// that cannot stop a running Waking must say so rather than run one it
    /// would then be unable to cancel.
    fn launch_stoppable(
        &self,
        spec: &SandboxSpec,
        stop: &StopRequest,
    ) -> Result<SandboxHandle, SandboxError> {
        let _ = (spec, stop);
        Err(SandboxError::Refused(
            "this sandbox cannot stop a running Waking".to_owned(),
        ))
    }

    /// The installed image this implementation reaches the kernel through,
    /// when it has one.
    ///
    /// [`crate::probe`] names it in every diagnosis it produces. That is not
    /// decoration: `AppArmor` attaches profiles by executable path, so on the
    /// host the S11 spike measured, whether a helper is confined at all is a
    /// property of *which* binary ran. A `userns-denied` report that does not
    /// say which one was probed cannot distinguish a missing profile from a
    /// helper resolved out of a build directory no profile could name.
    ///
    /// The default is `None`, for an implementation that spawns the payload
    /// itself and so has no separate image of its own to name.
    fn image(&self) -> Option<&std::path::Path> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_request_is_shared_and_idempotent() {
        let request = StopRequest::new();
        let shared = request.clone();
        assert!(!shared.is_requested());
        request.request();
        request.request();
        assert!(shared.is_requested());
        assert!(format!("{request:?}").contains("StopRequest"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_sandbox_that_cannot_stop_refuses_a_stoppable_launch() {
        struct Plain;
        impl Sandbox for Plain {
            fn kind(&self) -> SandboxKind {
                SandboxKind::Unsandboxed
            }
            fn launch(&self, _: &SandboxSpec) -> Result<SandboxHandle, SandboxError> {
                Err(SandboxError::Refused("plain".to_owned()))
            }
        }
        let scratch = tempfile::tempdir().unwrap();
        let spec = SandboxSpec::new(
            scratch.path().to_path_buf(),
            vec!["true".to_owned()],
            Duration::from_secs(1),
        );
        assert!(Plain.launch(&spec).is_err());
        let refused = Plain
            .launch_stoppable(&spec, &StopRequest::new())
            .unwrap_err();
        assert!(refused.to_string().contains("cannot stop"), "{refused}");
        assert_eq!(Plain.kind(), SandboxKind::Unsandboxed);
    }

    #[test]
    fn every_kind_round_trips_and_says_whether_the_kernel_enforced_it() {
        for kind in SandboxKind::ALL {
            assert_eq!(SandboxKind::from_keyword(kind.keyword()), Some(kind));
            assert_eq!(kind.to_string(), kind.keyword());
        }
        assert_eq!(SandboxKind::from_keyword("hopeful"), None);
        assert!(SandboxKind::LinuxNamespaces.is_kernel_enforced());
        assert!(
            !SandboxKind::Unsandboxed.is_kernel_enforced(),
            "the development implementation must never claim kernel enforcement"
        );
        assert_ne!(SandboxKind::LinuxNamespaces, SandboxKind::Unsandboxed);
        assert!(format!("{:?}", SandboxKind::Unsandboxed).contains("Unsandboxed"));
    }

    /// The two realizations answer the identity question differently, and the
    /// difference is the point: one is a fixed engine invariant a host cannot
    /// perturb, the other is whatever account the engine itself is running as.
    #[test]
    fn each_realization_states_the_identity_its_payload_observes() {
        assert_eq!(
            SandboxKind::LinuxNamespaces.effective_identity(giwri_grammar::PayloadIdentity::User),
            (SANDBOX_PAYLOAD_UID, SANDBOX_PAYLOAD_GID),
            "the kernel realization's identity is fixed, never read from the host"
        );
        assert_ne!(
            SANDBOX_PAYLOAD_UID, 0,
            "construction root is mechanism; a payload never observes it"
        );
        assert_ne!(SANDBOX_PAYLOAD_GID, 0);
        #[cfg(target_os = "linux")]
        assert_eq!(
            SandboxKind::Unsandboxed.effective_identity(giwri_grammar::PayloadIdentity::User),
            (
                nix::unistd::getuid().as_raw(),
                nix::unistd::getgid().as_raw()
            ),
            "the development realization observes the invoking account, truthfully"
        );
        assert_eq!(
            SandboxKind::LinuxNamespaces.effective_identity(giwri_grammar::PayloadIdentity::Root),
            (0, 0),
            "namespace root is an explicit identity choice"
        );
    }

    #[test]
    fn each_terminal_outcome_renders_the_fact_it_carries() {
        assert_eq!(TerminalOutcome::Exited { code: 3 }.to_string(), "exited 3");
        assert_eq!(
            TerminalOutcome::Signalled { signal: 9 }.to_string(),
            "signalled 9"
        );
        assert_eq!(
            TerminalOutcome::TimedOut {
                limit: Duration::from_millis(800)
            }
            .to_string(),
            "timed out after 800ms"
        );
        let outcome = TerminalOutcome::Exited { code: 0 };
        assert_eq!(outcome, outcome);
        assert_ne!(outcome, TerminalOutcome::Exited { code: 1 });
        assert!(format!("{outcome:?}").contains("Exited"));
    }

    /// One stream, one reader. A second routing under a name already routed
    /// would spawn a reader nothing can ever collect — `DrainedStreams::take`
    /// answers the first by name, and the orphan keeps `is_empty` false for
    /// good — so it is refused at construction as the programming error it is
    /// rather than tolerated as data.
    #[cfg(target_os = "linux")]
    #[test]
    #[should_panic(expected = "stdout is already routed: one stream has one reader")]
    fn routing_one_stream_twice_is_refused_at_construction() {
        let scratch = tempfile::tempdir().unwrap();
        let first = CaptureEndpoint::create(scratch.path().join("out")).unwrap();
        let second = CaptureEndpoint::create(scratch.path().join("out-again")).unwrap();
        let _ = CaptureRouting::none()
            .draining(StreamName::Stdout, first, CaptureMode::Discard)
            .draining(StreamName::Stdout, second, CaptureMode::Discard);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_unwaitable_sandbox_is_unavailability_rather_than_a_terminal_fact() {
        let error = unwaitable(std::io::Error::other("no child processes"));
        let unavailability = error.unavailability().expect("the host is in question");
        assert_eq!(unavailability.reason(), UnavailableReason::ProbeFailed);
        assert!(
            unavailability
                .diagnosis()
                .contains("could not be waited on: no child processes")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_direct_outcome_is_the_run_outcome_with_the_ceiling_restored() {
        let limit = Duration::from_millis(400);
        assert_eq!(
            direct_outcome(
                &RunOutcome::Exited {
                    code: 7,
                    captured: String::new()
                },
                limit
            ),
            TerminalOutcome::Exited { code: 7 }
        );
        assert_eq!(
            direct_outcome(
                &RunOutcome::Signalled {
                    signal: 6,
                    captured: String::new()
                },
                limit
            ),
            TerminalOutcome::Signalled { signal: 6 }
        );
        assert_eq!(
            direct_outcome(
                &RunOutcome::TimedOut {
                    captured: String::new()
                },
                limit
            ),
            TerminalOutcome::TimedOut { limit },
            "the ceiling reached is the ceiling the specification asked for"
        );
    }
}
