//! `EffectiveResourceCeilings`: the resource-ceiling sub-component of the
//! effective Waking execution envelope.
//!
//! `docs/waking-resource-ceiling-semantics.md` §1 states one law and §8 closes
//! one vocabulary on measurement. This module is both of them as a value: the
//! wall clock, the two stream capture ceilings, core-file bytes fixed at zero,
//! the engine-provided writable-scratch footprint, and the private `/dev/shm`
//! — and nothing else, not
//! because five further `setrlimit` slots are unavailable but because R0
//! measured each of them and none bounds *the Waking* (`§8`, "Measured and
//! deliberately not admitted").
//!
//! # One value, one encoder
//!
//! Every dimension lives here and only here. The wall clock is not also a
//! member of [`crate::EnvelopeSummary`]; a stream's ceiling is not also a
//! member of its [`crate::StreamEnvelope`]. Two encodings of one contract can
//! drift, and the exact-reuse key digests the envelope wholesale, so a ceiling
//! stated twice would let two conforming encoders disagree about the program a
//! recorded key was computed for.
//!
//! # Why the engine-policy dimensions carry a status
//!
//! Core-file bytes and the scratch footprint are engine-established: the
//! engine, not the payload's own process group, is what holds them. No author
//! sets core-file bytes or the scratch entry bound; a Summon may author the
//! scratch byte half (`scratch`, owner decision 2026-12-04), whose default is
//! still engine policy. Choice 13 of the ceilings plan — owner direction,
//! 2026-09-05 — gives the explicitly selected unsandboxed backend a third
//! legitimate outcome beside enforce and refuse for those two, which is to
//! record them as **not established**, authored byte half included: the
//! development path has no scratch surface to watch, and says so. That is a recorded fact rather than a best-effort claim, and
//! it is required to sit inside this value rather than beside it by the reuse
//! key's own law: `RLIMIT_CORE = 0` and a bounded scratch filesystem are
//! `getrlimit`-visible and write-visible respectively, `crate::ReuseKeyBody`
//! carries the process-visible contract and nothing else, and `SandboxKind` is
//! not a key member. Without the status an unsandboxed consumer could take a
//! sandboxed source's result under an identical key.
//!
//! Authored dimensions carry no status, because every backend enforces them at
//! the scope the record states: the wall clock bounds the payload's process
//! group on both backends, and whether that group is the whole Waking is a
//! property of the recorded `SandboxKind` rather than of the ceiling.

use crate::record_encoding::{BodyReader, RecordDecodeError, member};
use giwri_domain::CanonicalJson;
use giwri_grammar::{AuthoredDuration, ByteLimit};
use giwri_sandbox::{ResourceCeiling, SandboxKind, SharedMemoryBound};
use std::collections::BTreeMap;
use std::time::Duration;

/// The wall-clock ceiling a Waking runs under when its Summon authors none.
///
/// A ceiling is not optional: the sandbox refuses a specification without one,
/// and an unbounded Waking is one an interruption can never distinguish from a
/// slow one. The value is stated here rather than left implicit, and the
/// *effective* ceiling — authored or this — is recorded on every Waking, so a
/// history never has to be read against a build's private assumption.
pub const DEFAULT_CEILING: Duration = Duration::from_secs(3_600);

/// The byte ceiling a stream capture is enforced under when its slot authors
/// none.
///
/// A ceiling is not optional here either: an unbounded capture is a promise to
/// consume whatever a payload chooses to produce, and a value assembled from
/// one is not a value. The number is generous — a command whose *semantic
/// output* is 64 MiB of bytes on a stream is unusual, and one that exceeds it
/// by accident has almost certainly gone wrong rather than been
/// under-budgeted.
pub const DEFAULT_CAPTURE_LIMIT: u64 = 64 * 1024 * 1024;

/// The byte footprint the engine-provided writable scratch surface is bounded
/// at when its Summon authors no `scratch`.
///
/// One gibibyte is generous for the surface it governs — a payload's `/tmp`
/// and home, which hold intermediate work rather than results, and whose
/// results leave through a declared writable scope instead. The surface is a
/// per-Waking directory on disk, so the bound is what keeps one runaway
/// Waking from filling the state directory's filesystem (§8).
pub const DEFAULT_SCRATCH_BYTES: u64 = 1024 * 1024 * 1024;

/// The number of filesystem entries the engine-provided writable scratch
/// surface admits.
///
/// Bytes alone are not the footprint: R0 measured `RLIMIT_FSIZE` permitting 512
/// individually legal files, and a payload can exhaust a filesystem's inodes
/// while writing almost nothing. Both halves are therefore recorded, and both
/// are watched. The entry half also bounds what one watchdog poll costs, since
/// the poll walks every entry.
pub const DEFAULT_SCRATCH_ENTRIES: u64 = 65_536;

/// How often the engine's watchdog measures a sandboxed Waking's scratch
/// directory.
///
/// An engine constant, recorded on every Waking it governs as
/// `scratch_poll_ms`, because it is the overshoot window: a payload can write
/// past the bound for up to one interval, plus one walk, plus the stop's own
/// delivery, before it is stopped. The measured walk cost and overshoot that
/// chose it are in `docs/waking-resource-ceiling-semantics.md` §8.
pub const SCRATCH_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// The bound on the engine-provided writable scratch surface: bytes and
/// entries, both halves needed and neither a substitute for the other.
///
/// R0 measured `RLIMIT_FSIZE` permitting 512 individually legal files, and a
/// payload can exhaust a filesystem's inodes while writing almost nothing.
/// The engine's watchdog holds both halves across every process the payload
/// starts; it needs no `setrlimit` slot and no mount option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScratchBound {
    bytes: u64,
    entries: u64,
}

impl ScratchBound {
    /// The bound admitting `bytes` of allocated content across `entries`
    /// names.
    #[must_use]
    pub const fn new(bytes: u64, entries: u64) -> Self {
        Self { bytes, entries }
    }

    /// The byte half.
    #[must_use]
    pub const fn bytes(self) -> u64 {
        self.bytes
    }

    /// The entry half.
    #[must_use]
    pub const fn entries(self) -> u64 {
        self.entries
    }
}

/// The size of a Waking's private `/dev/shm` when its Summon authors no
/// `shared_memory` (owner decision, 2026-12-31).
///
/// What container runtimes give by default. The surface is in memory, so this
/// is also what one Waking can pin there without its author asking for more;
/// pages are taken only as they are written.
pub const DEFAULT_SHARED_MEMORY_BYTES: u64 = 64 * 1024 * 1024;

/// The number of names a Waking's `/dev/shm` admits.
///
/// Never authored. A process pool uses a handful of names, and the bound is
/// there because an empty file costs kernel memory the byte half never counts.
pub const DEFAULT_SHARED_MEMORY_ENTRIES: u64 = 4_096;

/// What one Waking's private `/dev/shm` was bounded at, and whether the
/// backend held it there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedMemoryCeiling {
    bound: SharedMemoryBound,
    status: EnforcementStatus,
}

impl SharedMemoryCeiling {
    /// The bytes and names admitted.
    #[must_use]
    pub const fn bound(self) -> SharedMemoryBound {
        self.bound
    }

    /// Whether the backend established the bound. The unsandboxed path gives
    /// a payload the host's own `/dev/shm`, so there it is not established.
    #[must_use]
    pub const fn status(self) -> EnforcementStatus {
        self.status
    }
}

/// The core-file ceiling every Waking runs under.
///
/// Fixed at zero and never authored. R0 confirmed the leaning §8 already had:
/// at zero the dump is suppressed before `core_pattern` is consulted, the crash
/// signal is unchanged, and no value a workflow could choose changes anything
/// the Waking can observe. It is hardening with no authoring surface, and it is
/// recorded because it is `getrlimit`-visible and therefore part of the
/// process-visible contract the reuse key compares.
pub const CORE_FILE_BYTES: u64 = 0;

/// Whether a backend actually established an engine-policy dimension.
///
/// Three values, each a statement of exactly what held, and no "partial" or
/// "best effort": `docs/waking-resource-ceiling-semantics.md` §9 forbids
/// claiming a ceiling held when it did not, and the answer to a backend that
/// cannot establish one is either a refusal — for every authored ceiling — or
/// one of these recorded facts, for the dimensions no author can set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EnforcementStatus {
    /// The backend established the dimension and the payload ran under it.
    Enforced,
    /// The backend has no mechanism for the dimension and none was applied.
    /// Only the explicitly selected unsandboxed backend records this, and only
    /// for an engine-policy dimension.
    NotEstablished,
    /// The engine watched the dimension and would have stopped the payload
    /// over it, but a write between two polls can pass the bound before the
    /// stop. The record states the poll interval beside it, so the overshoot
    /// window a historical Waking ran under is a recorded fact too.
    Monitored,
}

impl EnforcementStatus {
    /// Every status, in the order they are documented.
    pub const ALL: [Self; 3] = [Self::Enforced, Self::NotEstablished, Self::Monitored];

    /// The stable spelling this status is recorded as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Enforced => "enforced",
            Self::NotEstablished => "not_established",
            Self::Monitored => "monitored",
        }
    }

    /// The status a recorded spelling names, or `None` when it names none.
    #[must_use]
    pub fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|status| status.keyword() == value)
    }

    /// What `sandbox` can establish for a ceiling its helper applies: the
    /// core-file ceiling and the shared memory bound.
    ///
    /// The one place the backend decides that status, so a second backend
    /// cannot arrive with a third opinion: the namespace helper applies
    /// `RLIMIT_CORE` and mounts `/dev/shm`, and the development path does
    /// neither.
    #[must_use]
    pub const fn of_backend(sandbox: SandboxKind) -> Self {
        match sandbox {
            SandboxKind::LinuxNamespaces => Self::Enforced,
            SandboxKind::Unsandboxed => Self::NotEstablished,
        }
    }

    /// What `sandbox` establishes for the scratch footprint: the engine
    /// watches a kernel-sandboxed Waking's disk-backed scratch directory, and
    /// the development path has no scratch surface to watch.
    #[must_use]
    pub const fn of_scratch_backend(sandbox: SandboxKind) -> Self {
        match sandbox {
            SandboxKind::LinuxNamespaces => Self::Monitored,
            SandboxKind::Unsandboxed => Self::NotEstablished,
        }
    }
}

/// The mechanism one semantic dimension is enforced by.
///
/// A closed set, exhaustively matched, so a dimension cannot join the
/// vocabulary without an answer to "what actually bounds this?". §2 of the
/// semantics makes an enforceable-or-truthfully-refusable mechanism a
/// membership condition, and this type is where that condition is checkable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CeilingMechanism {
    /// The Waking supervisor's deadline and process-tree kill.
    WakingSupervisor,
    /// The engine-side bounded reader that drains the stream endpoint.
    BoundedReader,
    /// One `setrlimit` slot applied by the sandbox helper.
    Rlimit(ResourceCeiling),
    /// The engine's watchdog over the Waking's disk-backed scratch directory.
    ScratchWatchdog,
    /// The size and inode options of the tmpfs the helper mounts.
    BoundedTmpfs,
}

/// One dimension of the closed V1 resource vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ResourceDimension {
    /// Wall-clock time, authored as `timeout`.
    WallClock,
    /// Standard-output capture bytes, authored as the claiming slot's `limit`.
    StdoutBytes,
    /// Standard-error capture bytes, authored the same way.
    StderrBytes,
    /// Core-file bytes, engine policy, fixed at zero.
    CoreFileBytes,
    /// The scratch surface's byte footprint, authored as `scratch`, else
    /// engine policy.
    ScratchBytes,
    /// The scratch surface's entry count, engine policy.
    ScratchEntries,
    /// The private `/dev/shm`'s bytes, authored as `shared_memory`, else engine
    /// policy.
    SharedMemoryBytes,
    /// The private `/dev/shm`'s entry count, engine policy.
    SharedMemoryEntries,
}

impl ResourceDimension {
    /// Every dimension the V1 vocabulary admits, in the order §8 tabulates
    /// them.
    pub const ALL: [Self; 8] = [
        Self::WallClock,
        Self::StdoutBytes,
        Self::StderrBytes,
        Self::CoreFileBytes,
        Self::ScratchBytes,
        Self::ScratchEntries,
        Self::SharedMemoryBytes,
        Self::SharedMemoryEntries,
    ];

    /// The stable name this dimension is explained under.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::WallClock => "wall_clock_ms",
            Self::StdoutBytes => "stdout_bytes",
            Self::StderrBytes => "stderr_bytes",
            Self::CoreFileBytes => "core_file_bytes",
            Self::ScratchBytes => "scratch_bytes",
            Self::ScratchEntries => "scratch_entries",
            Self::SharedMemoryBytes => "shared_memory_bytes",
            Self::SharedMemoryEntries => "shared_memory_entries",
        }
    }

    /// What actually bounds this dimension.
    #[must_use]
    pub const fn mechanism(self) -> CeilingMechanism {
        match self {
            Self::WallClock => CeilingMechanism::WakingSupervisor,
            Self::StdoutBytes | Self::StderrBytes => CeilingMechanism::BoundedReader,
            Self::CoreFileBytes => CeilingMechanism::Rlimit(ResourceCeiling::CoreFileBytes),
            Self::ScratchBytes | Self::ScratchEntries => CeilingMechanism::ScratchWatchdog,
            Self::SharedMemoryBytes | Self::SharedMemoryEntries => CeilingMechanism::BoundedTmpfs,
        }
    }

    /// Whether this dimension is engine-established rather than bounded on
    /// the payload's own process group, and therefore carries an enforcement
    /// status. The scratch byte half is one even when authored: what holds it
    /// is the engine's watchdog, which the development path does not run.
    #[must_use]
    pub const fn engine_policy(self) -> bool {
        match self {
            Self::WallClock | Self::StdoutBytes | Self::StderrBytes => false,
            Self::CoreFileBytes
            | Self::ScratchBytes
            | Self::ScratchEntries
            | Self::SharedMemoryBytes
            | Self::SharedMemoryEntries => true,
        }
    }
}

/// The resolved finite ceilings one Waking is authorized and enforced under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveResourceCeilings {
    wall_clock: Duration,
    stdout_bytes: Option<u64>,
    stderr_bytes: Option<u64>,
    core_file_bytes: u64,
    core_file: EnforcementStatus,
    scratch: ScratchBound,
    scratch_status: EnforcementStatus,
    scratch_poll: Option<Duration>,
    /// `None` only for a Waking recorded before payloads had a `/dev/shm`.
    shared_memory: Option<SharedMemoryCeiling>,
}

impl EffectiveResourceCeilings {
    /// The wall-clock ceiling `authored` resolves to.
    ///
    /// The one resolver for this dimension. `ActivationPlan::effective_ceiling`
    /// calls it rather than restating the default, so the policy seam a pinned
    /// execution policy will later occupy is one place rather than two
    /// (`agent-plans/2026-09-06-pinned-execution-resource-policy.md`).
    #[must_use]
    pub fn wall_clock_of(authored: Option<AuthoredDuration>) -> Duration {
        authored.map_or(DEFAULT_CEILING, AuthoredDuration::to_duration)
    }

    /// The stream capture ceiling `authored` resolves to.
    ///
    /// The same seam for the other authored dimension. Only the *semantic*
    /// capture arm resolves here: a diagnostic fragment's bound is a retention
    /// decision, which §5 places outside the reuse contract, and admitting it
    /// would put a retention setting in the envelope.
    #[must_use]
    pub fn stream_bytes_of(authored: Option<ByteLimit>) -> u64 {
        authored.map_or(DEFAULT_CAPTURE_LIMIT, ByteLimit::bytes)
    }

    /// The scratch byte half `authored` resolves to.
    ///
    /// The same seam for the one authored half of the footprint. The entry
    /// half has no resolver because it has no authored branch: it also bounds
    /// what one watchdog walk costs (§8), so it stays engine policy.
    #[must_use]
    pub fn scratch_bytes_of(authored: Option<ByteLimit>) -> u64 {
        authored.map_or(DEFAULT_SCRATCH_BYTES, ByteLimit::bytes)
    }

    /// The same ceilings, with the scratch footprint's byte half `bytes`.
    ///
    /// The status and poll interval are untouched: they are the backend's
    /// answer, and an authored bound changes what is watched for, not whether
    /// anything watches.
    #[must_use]
    pub const fn with_scratch_bytes(mut self, bytes: u64) -> Self {
        self.scratch = ScratchBound::new(bytes, self.scratch.entries());
        self
    }

    /// The shared memory byte half `authored` resolves to.
    #[must_use]
    pub fn shared_memory_bytes_of(authored: Option<ByteLimit>) -> u64 {
        authored.map_or(DEFAULT_SHARED_MEMORY_BYTES, ByteLimit::bytes)
    }

    /// The same ceilings, with the shared memory bound's byte half `bytes`.
    #[must_use]
    pub fn with_shared_memory_bytes(mut self, bytes: u64) -> Self {
        self.shared_memory = self.shared_memory.map(|held| SharedMemoryCeiling {
            bound: SharedMemoryBound::new(bytes, held.bound.entries()),
            ..held
        });
        self
    }

    /// The ceilings a Waking of `sandbox` runs under, whose streams are
    /// captured under the stated effective ceilings.
    ///
    /// `None` for a stream is the dimension being *inactive* rather than
    /// unbounded: no declared slot claimed it, so nothing was captured and
    /// there is no ceiling for history to explain. Every active dimension is
    /// finite here, which is §1's second law.
    #[must_use]
    pub const fn resolved(
        wall_clock: Duration,
        stdout_bytes: Option<u64>,
        stderr_bytes: Option<u64>,
        sandbox: SandboxKind,
    ) -> Self {
        let scratch_status = EnforcementStatus::of_scratch_backend(sandbox);
        Self {
            wall_clock,
            stdout_bytes,
            stderr_bytes,
            core_file_bytes: CORE_FILE_BYTES,
            core_file: EnforcementStatus::of_backend(sandbox),
            scratch: ScratchBound::new(DEFAULT_SCRATCH_BYTES, DEFAULT_SCRATCH_ENTRIES),
            scratch_status,
            scratch_poll: match scratch_status {
                EnforcementStatus::Monitored => Some(SCRATCH_POLL_INTERVAL),
                EnforcementStatus::Enforced | EnforcementStatus::NotEstablished => None,
            },
            shared_memory: Some(SharedMemoryCeiling {
                bound: SharedMemoryBound::new(
                    DEFAULT_SHARED_MEMORY_BYTES,
                    DEFAULT_SHARED_MEMORY_ENTRIES,
                ),
                status: EnforcementStatus::of_backend(sandbox),
            }),
        }
    }

    /// The same ceilings, with the scratch footprint recorded as `status`
    /// polled at `poll` — the shape a body of an earlier scratch backing
    /// decodes to, built directly so a test can compare the two.
    #[cfg(test)]
    pub(crate) const fn with_scratch_status(
        mut self,
        status: EnforcementStatus,
        poll: Option<Duration>,
    ) -> Self {
        self.scratch_status = status;
        self.scratch_poll = poll;
        self
    }

    /// The ceilings of a kernel-confined Waking bounded by `wall_clock` whose
    /// streams no slot claimed.
    ///
    /// The ordinary shape, stated once so a caller that has nothing to say
    /// about captures does not have to spell two `None`s and a backend to say
    /// it.
    #[must_use]
    pub const fn sandboxed(wall_clock: Duration) -> Self {
        Self::resolved(wall_clock, None, None, SandboxKind::LinuxNamespaces)
    }

    /// The wall-clock ceiling this attempt ran under.
    #[must_use]
    pub const fn wall_clock(&self) -> Duration {
        self.wall_clock
    }

    /// The effective standard-output capture ceiling, absent when no slot
    /// claimed the stream.
    #[must_use]
    pub const fn stdout_bytes(&self) -> Option<u64> {
        self.stdout_bytes
    }

    /// The effective standard-error capture ceiling, absent for the same
    /// reason.
    #[must_use]
    pub const fn stderr_bytes(&self) -> Option<u64> {
        self.stderr_bytes
    }

    /// The core-file ceiling, always [`CORE_FILE_BYTES`].
    #[must_use]
    pub const fn core_file_bytes(&self) -> u64 {
        self.core_file_bytes
    }

    /// Whether the backend established the core-file ceiling.
    #[must_use]
    pub const fn core_file_status(&self) -> EnforcementStatus {
        self.core_file
    }

    /// The engine-provided writable-scratch footprint.
    #[must_use]
    pub const fn scratch(&self) -> ScratchBound {
        self.scratch
    }

    /// Whether the backend established the scratch footprint.
    #[must_use]
    pub const fn scratch_status(&self) -> EnforcementStatus {
        self.scratch_status
    }

    /// The interval the engine's watchdog polled the scratch footprint at,
    /// present exactly when the footprint was [`EnforcementStatus::Monitored`].
    #[must_use]
    pub const fn scratch_poll(&self) -> Option<Duration> {
        self.scratch_poll
    }

    /// The private `/dev/shm`, absent only for a Waking recorded before
    /// payloads had one.
    #[must_use]
    pub const fn shared_memory(&self) -> Option<SharedMemoryCeiling> {
        self.shared_memory
    }

    /// The value of `dimension`, absent exactly when the dimension is
    /// inactive.
    ///
    /// Total over the vocabulary, so an analysis comparing two Wakings never
    /// has to know which member of this struct a dimension is spelled in.
    #[must_use]
    pub fn value(&self, dimension: ResourceDimension) -> Option<u64> {
        match dimension {
            ResourceDimension::WallClock => Some(millisecond_count(self.wall_clock)),
            ResourceDimension::StdoutBytes => self.stdout_bytes,
            ResourceDimension::StderrBytes => self.stderr_bytes,
            ResourceDimension::CoreFileBytes => Some(self.core_file_bytes),
            ResourceDimension::ScratchBytes => Some(self.scratch.bytes()),
            ResourceDimension::ScratchEntries => Some(self.scratch.entries()),
            ResourceDimension::SharedMemoryBytes => {
                self.shared_memory.map(|held| held.bound.bytes())
            }
            ResourceDimension::SharedMemoryEntries => {
                self.shared_memory.map(|held| held.bound.entries())
            }
        }
    }

    /// The status of `dimension`, absent for an authored dimension.
    #[must_use]
    pub fn status(&self, dimension: ResourceDimension) -> Option<EnforcementStatus> {
        match dimension {
            ResourceDimension::WallClock
            | ResourceDimension::StdoutBytes
            | ResourceDimension::StderrBytes => None,
            ResourceDimension::CoreFileBytes => Some(self.core_file),
            ResourceDimension::ScratchBytes | ResourceDimension::ScratchEntries => {
                Some(self.scratch_status)
            }
            ResourceDimension::SharedMemoryBytes | ResourceDimension::SharedMemoryEntries => {
                self.shared_memory.map(SharedMemoryCeiling::status)
            }
        }
    }

    /// The `setrlimit` ceilings a backend applies for these dimensions.
    ///
    /// The one conversion from the semantic vocabulary to the enforcement
    /// adapter, exhaustive over [`ResourceDimension::ALL`], so a dimension
    /// whose mechanism is an rlimit cannot be admitted without appearing here.
    /// The five slots §8 measured and did not admit are absent: this plan
    /// populates none of them, and a later one that wants defence in depth adds
    /// the constant, its envelope record, and its constancy test together.
    #[must_use]
    pub fn backend_ceilings(&self) -> BTreeMap<ResourceCeiling, u64> {
        let mut ceilings = BTreeMap::new();
        for dimension in ResourceDimension::ALL {
            if let CeilingMechanism::Rlimit(slot) = dimension.mechanism()
                && let Some(value) = self.value(dimension)
            {
                ceilings.insert(slot, value);
            }
        }
        ceilings
    }

    /// The canonical value these ceilings are recorded and keyed as.
    ///
    /// `pub(crate)` for the reason [`crate::EnvelopeSummary`]'s own encoder is:
    /// the reuse key is computed over the same value the Waking records,
    /// through this encoder rather than through a second spelling of it.
    pub(crate) fn to_canonical_value(self) -> CanonicalJson {
        let mut members = vec![
            member(
                ResourceDimension::CoreFileBytes.keyword(),
                CanonicalJson::saturating_integer(i128::from(self.core_file_bytes)),
            ),
            member(
                "core_file_status",
                CanonicalJson::string(self.core_file.keyword()),
            ),
            member(
                ResourceDimension::ScratchBytes.keyword(),
                CanonicalJson::saturating_integer(i128::from(self.scratch.bytes())),
            ),
            member(
                ResourceDimension::ScratchEntries.keyword(),
                CanonicalJson::saturating_integer(i128::from(self.scratch.entries())),
            ),
            member(
                "scratch_status",
                CanonicalJson::string(self.scratch_status.keyword()),
            ),
            member(
                ResourceDimension::WallClock.keyword(),
                CanonicalJson::saturating_integer(i128::from(millisecond_count(self.wall_clock))),
            ),
        ];
        // Present exactly when the footprint was monitored: the overshoot
        // window belongs to a watchdog, and a status that watched nothing has
        // none to state.
        if let Some(poll) = self.scratch_poll {
            members.push(member(
                "scratch_poll_ms",
                CanonicalJson::saturating_integer(i128::from(millisecond_count(poll))),
            ));
        }
        if let Some(held) = self.shared_memory {
            members.extend([
                member(
                    ResourceDimension::SharedMemoryBytes.keyword(),
                    CanonicalJson::saturating_integer(i128::from(held.bound.bytes())),
                ),
                member(
                    ResourceDimension::SharedMemoryEntries.keyword(),
                    CanonicalJson::saturating_integer(i128::from(held.bound.entries())),
                ),
                member(
                    SHARED_MEMORY_STATUS,
                    CanonicalJson::string(held.status.keyword()),
                ),
            ]);
        }
        // Absent rather than zero: a stream no slot claimed has no capture
        // ceiling, and stating one would claim a bound on a capture that never
        // happened.
        for (dimension, value) in [
            (ResourceDimension::StderrBytes, self.stderr_bytes),
            (ResourceDimension::StdoutBytes, self.stdout_bytes),
        ] {
            if let Some(value) = value {
                members.push(member(
                    dimension.keyword(),
                    CanonicalJson::saturating_integer(i128::from(value)),
                ));
            }
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    /// Reads the ceilings a record states.
    ///
    /// `scratch_poll_ms` is read as optional rather than gated on a layout
    /// version: every body written before the watchdog states `enforced` or
    /// `not_established` and no interval, which is exactly what it means, so
    /// it decodes unchanged. What is refused is disagreement — an interval
    /// beside a status that watched nothing, or a `monitored` status without
    /// the interval that makes its overshoot window a recorded fact.
    ///
    /// The three shared memory members are read the same way: a body with none
    /// of them was written when a payload had no `/dev/shm`, and one with only
    /// some is refused.
    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        reader.object("ceilings", |ceilings| {
            let scratch_status =
                ceilings.named("scratch_status", EnforcementStatus::from_keyword)?;
            let scratch_poll =
                optional_count(ceilings, "scratch_poll_ms")?.map(Duration::from_millis);
            if scratch_poll.is_some() != (scratch_status == EnforcementStatus::Monitored) {
                return Err(BodyReader::wrong_shape(
                    "scratch_poll_ms",
                    "a poll interval stated exactly when the scratch footprint is monitored",
                ));
            }
            let shared_memory = decode_shared_memory(ceilings)?;
            Ok(Self {
                wall_clock: Duration::from_millis(
                    ceilings.count(ResourceDimension::WallClock.keyword())?,
                ),
                stdout_bytes: optional_count(ceilings, ResourceDimension::StdoutBytes.keyword())?,
                stderr_bytes: optional_count(ceilings, ResourceDimension::StderrBytes.keyword())?,
                core_file_bytes: ceilings.count(ResourceDimension::CoreFileBytes.keyword())?,
                core_file: ceilings.named("core_file_status", EnforcementStatus::from_keyword)?,
                scratch: ScratchBound::new(
                    ceilings.count(ResourceDimension::ScratchBytes.keyword())?,
                    ceilings.count(ResourceDimension::ScratchEntries.keyword())?,
                ),
                scratch_status,
                scratch_poll,
                shared_memory,
            })
        })
    }
}

/// The member stating whether the shared memory bound was established.
const SHARED_MEMORY_STATUS: &str = "shared_memory_status";

/// The shared memory ceiling, when the record states one.
fn decode_shared_memory(
    ceilings: &BodyReader<'_>,
) -> Result<Option<SharedMemoryCeiling>, RecordDecodeError> {
    let bytes = ResourceDimension::SharedMemoryBytes.keyword();
    let entries = ResourceDimension::SharedMemoryEntries.keyword();
    if [bytes, entries, SHARED_MEMORY_STATUS]
        .iter()
        .all(|member| ceilings.optional_member(member).is_none())
    {
        return Ok(None);
    }
    Ok(Some(SharedMemoryCeiling {
        bound: SharedMemoryBound::new(ceilings.count(bytes)?, ceilings.count(entries)?),
        status: ceilings.named(SHARED_MEMORY_STATUS, EnforcementStatus::from_keyword)?,
    }))
}

/// A ceiling as a millisecond count, saturating rather than refusing for the
/// reason the record encoder's own millisecond helper does.
fn millisecond_count(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// A count that is absent rather than zero when the member is not stated.
fn optional_count(
    reader: &BodyReader<'_>,
    member: &'static str,
) -> Result<Option<u64>, RecordDecodeError> {
    if reader.optional_member(member).is_some() {
        reader.count(member).map(Some)
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record_encoding::parsed;

    /// The enclosing object a `ceilings` member is read out of, which is what
    /// [`crate::EnvelopeSummary`] hands the decoder.
    fn enclosing(value: &EffectiveResourceCeilings) -> Vec<u8> {
        CanonicalJson::object_of_distinct_members(vec![member(
            "ceilings",
            value.to_canonical_value(),
        )])
        .to_canonical_bytes()
    }

    fn ceilings() -> EffectiveResourceCeilings {
        EffectiveResourceCeilings::resolved(
            Duration::from_secs(900),
            Some(4_096),
            Some(8_192),
            SandboxKind::LinuxNamespaces,
        )
    }

    fn round_trip(value: &EffectiveResourceCeilings) -> EffectiveResourceCeilings {
        let bytes = enclosing(value);
        let parsed = parsed(&bytes).expect("the body parses");
        BodyReader::item("envelope", &parsed, EffectiveResourceCeilings::decode)
            .expect("the ceilings decode")
    }

    #[test]
    fn a_resolver_yields_the_authored_value_and_otherwise_the_build_constant() {
        assert_eq!(
            EffectiveResourceCeilings::wall_clock_of(Some(
                AuthoredDuration::parse("15m").expect("a duration")
            )),
            Duration::from_secs(900)
        );
        assert_eq!(
            EffectiveResourceCeilings::wall_clock_of(None),
            DEFAULT_CEILING
        );
        assert_eq!(
            EffectiveResourceCeilings::stream_bytes_of(Some(
                ByteLimit::parse("4KiB").expect("a byte limit")
            )),
            4_096
        );
        assert_eq!(
            EffectiveResourceCeilings::stream_bytes_of(None),
            DEFAULT_CAPTURE_LIMIT
        );
        assert_eq!(
            EffectiveResourceCeilings::scratch_bytes_of(Some(
                ByteLimit::parse("4GiB").expect("a byte limit")
            )),
            4 << 30
        );
        assert_eq!(
            EffectiveResourceCeilings::scratch_bytes_of(None),
            DEFAULT_SCRATCH_BYTES
        );
        assert_eq!(
            EffectiveResourceCeilings::shared_memory_bytes_of(Some(
                ByteLimit::parse("1GiB").expect("a byte limit")
            )),
            1 << 30
        );
        assert_eq!(
            EffectiveResourceCeilings::shared_memory_bytes_of(None),
            DEFAULT_SHARED_MEMORY_BYTES
        );
    }

    /// A Waking recorded before payloads had a `/dev/shm` reads as having had
    /// none, and encodes back to its own bytes; a body stating only part of
    /// the ceiling is refused.
    #[test]
    fn an_older_body_had_no_shared_memory_and_a_partial_one_is_refused() {
        let current = ceilings();
        let text = String::from_utf8(enclosing(&current)).expect("canonical bytes are text");
        let members = [
            r#""shared_memory_bytes":67108864,"#,
            r#""shared_memory_entries":4096,"#,
            r#""shared_memory_status":"enforced","#,
        ];
        assert!(text.contains(&members.concat()), "{text}");

        let older = text.replace(&members.concat(), "");
        let body = parsed(older.as_bytes()).expect("the body parses");
        let read = BodyReader::item("envelope", &body, EffectiveResourceCeilings::decode)
            .expect("a body from before the ceiling decodes");
        assert_eq!(read.shared_memory(), None);
        assert_eq!(read.with_shared_memory_bytes(1), read);
        for dimension in [
            ResourceDimension::SharedMemoryBytes,
            ResourceDimension::SharedMemoryEntries,
        ] {
            assert_eq!(read.value(dimension), None);
            assert_eq!(read.status(dimension), None);
        }
        assert_eq!(enclosing(&read), older.as_bytes());
        assert_ne!(read, current);

        for dropped in members {
            let partial = text.replace(dropped, "");
            let body = parsed(partial.as_bytes()).expect("the body still parses");
            let refused = BodyReader::item("envelope", &body, EffectiveResourceCeilings::decode)
                .expect_err("part of a ceiling is not one");
            assert!(format!("{refused}").contains("shared_memory"), "{refused}");
        }
    }

    /// An authored byte half replaces the default and leaves the entry half,
    /// the status, and the poll interval exactly as the backend decided them.
    #[test]
    fn an_authored_scratch_moves_only_the_byte_half() {
        for sandbox in [SandboxKind::LinuxNamespaces, SandboxKind::Unsandboxed] {
            let default = EffectiveResourceCeilings::resolved(DEFAULT_CEILING, None, None, sandbox);
            let authored = default.with_scratch_bytes(2 << 30);
            assert_eq!(
                authored.scratch(),
                ScratchBound::new(2 << 30, DEFAULT_SCRATCH_ENTRIES)
            );
            assert_eq!(authored.scratch_status(), default.scratch_status());
            assert_eq!(authored.scratch_poll(), default.scratch_poll());
            assert_eq!(authored.wall_clock(), default.wall_clock());
            assert_eq!(round_trip(&authored), authored);
            assert_ne!(authored, default);
        }
    }

    #[test]
    fn the_footprint_default_is_finite_and_nonzero_in_both_halves() {
        // What there is to hold of the default is that the pinned policy is a
        // real bound in both halves. Bytes alone would leave the
        // inode exhaustion R0 measured wide open.
        let resolved = EffectiveResourceCeilings::sandboxed(DEFAULT_CEILING);
        assert_eq!(resolved.scratch().bytes(), DEFAULT_SCRATCH_BYTES);
        assert_eq!(resolved.scratch().entries(), DEFAULT_SCRATCH_ENTRIES);
        assert!(resolved.scratch().bytes() > 0 && resolved.scratch().entries() > 0);
        // Both halves are real bounds rather than stated zeros, which is what
        // an inactive dimension would look like.
        assert_eq!(
            [
                resolved.value(ResourceDimension::ScratchBytes),
                resolved.value(ResourceDimension::ScratchEntries),
            ],
            [Some(DEFAULT_SCRATCH_BYTES), Some(DEFAULT_SCRATCH_ENTRIES)]
        );
    }

    #[test]
    fn every_dimension_has_a_mechanism_and_states_whether_it_is_engine_policy() {
        // The whole-set test §4 asks for: a dimension cannot join the
        // vocabulary without an answer to what bounds it. Stated as one table
        // rather than as a loop, so a failure names the dimension that moved
        // instead of relying on a message nobody reads until it fires.
        let resolved = ceilings();
        let stated: Vec<(&str, CeilingMechanism, bool, bool, bool)> = ResourceDimension::ALL
            .into_iter()
            .map(|dimension| {
                (
                    dimension.keyword(),
                    dimension.mechanism(),
                    dimension.engine_policy(),
                    resolved.status(dimension).is_some(),
                    resolved.value(dimension).is_some(),
                )
            })
            .collect();
        assert_eq!(
            stated,
            vec![
                (
                    "wall_clock_ms",
                    CeilingMechanism::WakingSupervisor,
                    false,
                    false,
                    true
                ),
                (
                    "stdout_bytes",
                    CeilingMechanism::BoundedReader,
                    false,
                    false,
                    true
                ),
                (
                    "stderr_bytes",
                    CeilingMechanism::BoundedReader,
                    false,
                    false,
                    true
                ),
                (
                    "core_file_bytes",
                    CeilingMechanism::Rlimit(ResourceCeiling::CoreFileBytes),
                    true,
                    true,
                    true
                ),
                (
                    "scratch_bytes",
                    CeilingMechanism::ScratchWatchdog,
                    true,
                    true,
                    true
                ),
                (
                    "scratch_entries",
                    CeilingMechanism::ScratchWatchdog,
                    true,
                    true,
                    true
                ),
                (
                    "shared_memory_bytes",
                    CeilingMechanism::BoundedTmpfs,
                    true,
                    true,
                    true
                ),
                (
                    "shared_memory_entries",
                    CeilingMechanism::BoundedTmpfs,
                    true,
                    true,
                    true
                ),
            ],
            "each dimension names what bounds it, carries a status exactly when the engine \
             rather than the author sets it, and resolves to a finite value"
        );
    }

    #[test]
    fn an_inactive_stream_dimension_states_no_ceiling() {
        let bare = EffectiveResourceCeilings::sandboxed(Duration::from_secs(60));
        assert_eq!(bare.value(ResourceDimension::StdoutBytes), None);
        assert_eq!(bare.value(ResourceDimension::StderrBytes), None);
        assert_eq!(bare.stdout_bytes(), None);
        assert_eq!(bare.stderr_bytes(), None);
        assert_eq!(round_trip(&bare), bare);
    }

    #[test]
    fn the_recorded_member_set_is_closed() {
        // The non-regression assertion §4 requires: neither retention policy
        // nor any other member may join the ceilings — and hence the reuse
        // key — unnoticed.
        let encoded = ceilings().to_canonical_value();
        let members = encoded.members().expect("the ceilings encode as an object");
        let names: Vec<&str> = members.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "core_file_bytes",
                "core_file_status",
                "scratch_bytes",
                "scratch_entries",
                "scratch_poll_ms",
                "scratch_status",
                "shared_memory_bytes",
                "shared_memory_entries",
                "shared_memory_status",
                "stderr_bytes",
                "stdout_bytes",
                "wall_clock_ms",
            ]
        );
    }

    #[test]
    fn the_backend_conversion_carries_exactly_the_one_admitted_rlimit() {
        let mapped = ceilings().backend_ceilings();
        assert_eq!(
            mapped,
            BTreeMap::from([(ResourceCeiling::CoreFileBytes, 0)]),
            "this plan populates none of the five slots R0 measured and did not admit"
        );
    }

    #[test]
    fn the_backend_decides_each_engine_policy_status() {
        let sandboxed = EffectiveResourceCeilings::resolved(
            Duration::from_secs(1),
            None,
            None,
            SandboxKind::LinuxNamespaces,
        );
        assert_eq!(sandboxed.core_file_status(), EnforcementStatus::Enforced);
        assert_eq!(
            sandboxed.scratch_status(),
            EnforcementStatus::Monitored,
            "a disk-backed scratch is watched, and a write between polls can pass the bound"
        );
        assert_eq!(sandboxed.scratch_poll(), Some(SCRATCH_POLL_INTERVAL));

        let weak = EffectiveResourceCeilings::resolved(
            Duration::from_secs(1),
            None,
            None,
            SandboxKind::Unsandboxed,
        );
        assert_eq!(
            weak.core_file_status(),
            EnforcementStatus::NotEstablished,
            "the development path sets no rlimit and says so"
        );
        assert_eq!(weak.scratch_status(), EnforcementStatus::NotEstablished);
        assert_eq!(weak.scratch_poll(), None, "nothing watched, so no interval");
        assert_ne!(sandboxed, weak);
    }

    #[test]
    fn recorded_ceilings_round_trip_and_refuse_an_unknown_status() {
        let value = ceilings();
        assert_eq!(round_trip(&value), value);

        let text = String::from_utf8(enclosing(&value)).expect("canonical bytes are text");
        let broken = text.replace(
            r#""core_file_status":"enforced""#,
            r#""core_file_status":"probably""#,
        );
        let parsed = parsed(broken.as_bytes()).expect("the body still parses");
        let refused = BodyReader::item("envelope", &parsed, EffectiveResourceCeilings::decode)
            .expect_err("an unrecorded status is refused");
        assert!(format!("{refused}").contains("core_file_status"));
    }

    #[test]
    fn every_status_and_dimension_spelling_is_stable() {
        for status in EnforcementStatus::ALL {
            assert_eq!(
                EnforcementStatus::from_keyword(status.keyword()),
                Some(status)
            );
        }
        assert_eq!(
            EnforcementStatus::from_keyword("monitored"),
            Some(EnforcementStatus::Monitored)
        );
        assert_eq!(EnforcementStatus::from_keyword("partly"), None);
        for dimension in ResourceDimension::ALL {
            assert_ne!(dimension.keyword(), "");
        }
        assert!(format!("{:?}", ResourceDimension::WallClock).contains("WallClock"));
        assert!(format!("{:?}", CeilingMechanism::ScratchWatchdog).contains("ScratchWatchdog"));
        assert!(format!("{:?}", EnforcementStatus::Enforced).contains("Enforced"));
        assert!(format!("{:?}", ceilings()).contains("EffectiveResourceCeilings"));
    }

    /// A monitored scratch states the interval it was polled at, and only a
    /// monitored one does: the member is the overshoot window a historical
    /// Waking ran under, and a status that watched nothing has none.
    #[test]
    fn a_monitored_scratch_records_its_poll_interval_and_nothing_else_does() {
        let monitored = ceilings();
        let text = String::from_utf8(enclosing(&monitored)).expect("canonical bytes are text");
        assert!(
            text.contains(&format!(
                r#""scratch_poll_ms":{},"scratch_status":"monitored""#,
                SCRATCH_POLL_INTERVAL.as_millis()
            )),
            "{text}"
        );
        assert_eq!(round_trip(&monitored), monitored);

        let weak = EffectiveResourceCeilings::resolved(
            Duration::from_secs(1),
            None,
            None,
            SandboxKind::Unsandboxed,
        );
        let weak_text = String::from_utf8(enclosing(&weak)).expect("canonical bytes are text");
        assert!(!weak_text.contains("scratch_poll_ms"), "{weak_text}");
        assert_eq!(round_trip(&weak), weak);

        // A body written before the status existed carries `enforced` and no
        // interval, and reads back as exactly that: no interval is invented.
        let tmpfs_era = text
            .replace(
                &format!(
                    r#""scratch_poll_ms":{},"#,
                    SCRATCH_POLL_INTERVAL.as_millis()
                ),
                "",
            )
            .replace(
                r#""scratch_status":"monitored""#,
                r#""scratch_status":"enforced""#,
            );
        let parsed_era = parsed(tmpfs_era.as_bytes()).expect("the body parses");
        let era = BodyReader::item("envelope", &parsed_era, EffectiveResourceCeilings::decode)
            .expect("an enforced body without an interval decodes");
        assert_eq!(era.scratch_status(), EnforcementStatus::Enforced);
        assert_eq!(era.scratch_poll(), None);

        // The two disagreements are refused rather than resolved in favour of
        // either member.
        for broken in [
            text.replace(
                &format!(
                    r#""scratch_poll_ms":{},"#,
                    SCRATCH_POLL_INTERVAL.as_millis()
                ),
                "",
            ),
            text.replace(
                r#""scratch_status":"monitored""#,
                r#""scratch_status":"enforced""#,
            ),
        ] {
            let parsed = parsed(broken.as_bytes()).expect("the body still parses");
            let refused = BodyReader::item("envelope", &parsed, EffectiveResourceCeilings::decode)
                .expect_err("a poll interval disagreeing with the status is refused");
            assert!(
                format!("{refused}").contains("scratch_poll_ms"),
                "{refused}"
            );
        }
    }

    #[test]
    fn an_enormous_ceiling_saturates_rather_than_wrapping() {
        let enormous = EffectiveResourceCeilings::sandboxed(Duration::MAX);
        assert_eq!(
            enormous.value(ResourceDimension::WallClock),
            Some(u64::MAX),
            "a record that could not say how long an attempt was bounded for would be worse \
             than one stating a ceiling no real attempt reaches"
        );
    }
}
