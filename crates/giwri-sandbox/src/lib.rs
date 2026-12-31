//! Kernel-enforced isolation for one Waking, behind a boundary that can be
//! replaced.
//!
//! `docs/execution-sandbox-isolation.md` states the law this crate implements:
//!
//! > **Every physical Waking runs inside kernel-enforced isolation. The sandbox
//! > boundary is the mechanism by which GIWRI's execution-view,
//! > effect-authority, and storage-integrity contracts become operating-system
//! > truth rather than documentation.**
//!
//! # The composition, in one picture
//!
//! ```text
//! engine
//!   |  Command::spawn, one text request written on its standard input
//!   v
//! stage 1  (giwri-sandbox-helper)
//!   |    PR_SET_PDEATHSIG(SIGKILL)        -> dies with the engine
//!   |    unshare(NEWUSER|NEWNS|NEWPID|NEWIPC|NEWUTS[|NEWNET])
//!   |    setgroups=deny, uid_map, gid_map -> ordinary std::fs writes
//!   |  Command::spawn(current_exe, stage 2)
//!   v
//! stage 2  (the same binary, PID 1 of the new PID namespace)
//!   |    PR_SET_PDEATHSIG(SIGKILL)        -> its death collapses the namespace
//!   |    make the inherited mount tree private
//!   |    tmpfs root; the Runtime realization's userspace, read-only
//!   |    binds; read-only remount pass; tmpfs /tmp; minimal /dev
//!   |    mount /proc  <- BEFORE pivot_root
//!   |    pivot_root; detach the old root
//!   |    Landlock ruleset; setrlimit; host name
//!   |  Command::spawn(the payload)        -> PID 2
//!   v
//! payload
//! ```
//!
//! [`protocol`] is the transport authority for the request itself — the wire
//! encoding, its protocol-revision negotiation, and why the request travels
//! on the standard-input pipe rather than `argv` — so it is not duplicated
//! here.
//!
//! Three things about that shape are not arbitrary, and each was paid for in
//! the S11 spike:
//!
//! - **Two stages, not one.** `unshare(CLONE_NEWPID)` affects the caller's
//!   subsequent children rather than the caller, so a single-stage helper is
//!   outside the namespace it created: it cannot mount a procfs reflecting it,
//!   and it cannot act as the init whose death collapses it.
//! - **`/proc` before `pivot_root`.** The kernel refuses a fresh procfs when
//!   the mount namespace is owned by a non-initial user namespace and no fully
//!   visible procfs is present; detaching the old root removes the last one.
//! - **Landlock is load-bearing.** Mount topology alone leaves the sandbox's own
//!   tmpfs root writable. The spike measured a payload writing to `/escape.txt`
//!   with the ruleset off and being refused with it on, at no measurable cost.
//!
//! # No `unsafe`, by compilation rather than by inspection
//!
//! The draft mechanism — `clone(2)` plus `pre_exec` — needs `unsafe` in two
//! places, both correctly so, since `pre_exec` runs arbitrary code in the
//! post-fork window where only async-signal-safe operations are legal and this
//! setup allocates throughout. Re-executing a helper reaches the identical
//! isolation contract through safe wrappers only, so `unsafe_code = "forbid"`
//! remains workspace-wide with no per-crate exception.
//!
//! # Unavailability is refusal
//!
//! [`probe`] establishes availability once per engine process by launching a
//! real sandbox, and an engine that cannot establish isolation must refuse to
//! run Wakings. [`Unsandboxed`] exists, but nothing selects it: it is
//! constructed by name, it reports [`SandboxKind::Unsandboxed`], and every
//! Waking it runs records that it ran under a different execution envelope.
//!
//! # What this crate deliberately is not
//!
//! It installs no seccomp filter and creates no cgroup — both are optional
//! hardening recorded in `DEFERRED.md` rather than parts of the contract here.
//! Its network grant is all-or-nothing, which is deny-by-default plus a coarse
//! grant, and is explicitly not the graduated "only to the extent declared"
//! authority the isolation document promises. It has no macOS strategy. And it
//! creates no Waking record: what it produces is a [`TerminalOutcome`] and a
//! [`SandboxKind`], which the Waking lifecycle records.

mod boundary;
mod failure;
mod installation;
mod protocol;
mod runtime_projection;
mod spec;

#[cfg(target_os = "linux")]
mod availability;
#[cfg(target_os = "linux")]
mod capture;
#[cfg(target_os = "linux")]
mod linux_namespaces;
#[cfg(target_os = "linux")]
mod supervision;
#[cfg(target_os = "linux")]
mod unsandboxed;

pub use boundary::{
    SANDBOX_PAYLOAD_GID, SANDBOX_PAYLOAD_UID, SandboxKind, StopRequest, TerminalOutcome,
};
pub use failure::{SandboxError, SetupStage, SetupStep, Unavailability, UnavailableReason};
pub use installation::{
    HELPER_FILE_NAME, HELPER_PATH_VARIABLE, HelperOrigin, HelperResolutionError, HelperSearch,
    HelperTrust, InstalledHelper, PACKAGED_HELPER_PATH, ShadowedHelper, installed_helper,
};
pub use protocol::{
    BUILD_FINGERPRINT, CacheFallback, HelperControl, HelperReport, PROTOCOL_VERSION, ProtocolError,
    STOP_CONTROL_PROTOCOL_VERSION, STOP_REQUEST_GRACE, STOP_REQUEST_MAX_BYTES, decode_any_request,
    decode_cache_fallbacks, decode_report, decode_request, decode_stop_control_request,
    encode_control_frame, encode_payload_started, encode_report, encode_report_noting,
    encode_request, encode_stop_control_request, payload_started, read_control_frame,
};
pub use runtime_projection::{
    PIVOT_PARKING, ProjectedEntry, ProjectionFailure, SCRATCH_STAGING, projected_entries,
};
pub use spec::{
    CAPTURE_BUDGET_BYTES, CacheMount, CaptureMode, CapturedBytes, DIAGNOSTIC_HEAD_BYTES,
    DIAGNOSTIC_TAIL_BYTES, DeliveredSecret, ETC_FACILITY, GENERATED_NAMESERVERS, GIWRI_FACILITIES,
    HOME_FACILITY, InputRouting, NAME_SERVICE_FILES, NetworkAuthority, OutputRouting,
    ResourceCeiling, RuntimeProjection, SandboxSpec, ScopeGrant, SecretDelivery, SharedMemoryBound,
    StreamCapture, Writability, cache_overlay_refusal,
};

#[cfg(target_os = "linux")]
pub use availability::{Availability, availability, probe};
#[cfg(target_os = "linux")]
pub use boundary::{CaptureRouting, DrainedStreams, Sandbox, SandboxHandle};
#[cfg(target_os = "linux")]
pub use capture::{
    COMPLETION_GRACE, CaptureEndpoint, EngineWriteEnd, POLL_INTERVAL, capture, drain,
};
#[cfg(target_os = "linux")]
pub use linux_namespaces::LinuxNamespaceSandbox;
#[cfg(target_os = "linux")]
pub use unsandboxed::Unsandboxed;
