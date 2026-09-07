//! Where isolation failed, and whether the host can host isolation at all.
//!
//! The spike's ninth criterion is the reason this module exists as a
//! vocabulary rather than as error strings: three failures a naive
//! implementation collapses into "non-zero exit" — a bind source that is not
//! there, a payload image that is not there, and a payload that chose to exit
//! non-zero — must stay distinct, because only the first is a staging failure
//! that never produced a Waking at all.
//!
//! Every setup step is therefore named individually, and the name is the wire
//! spelling. That is what makes the availability classification in
//! [`UnavailableReason::of_step`] a match on a recorded locus rather than a
//! guess about a message, and what made the spike's own two real failures —
//! `namespace-creation/unshare` and `root-construction/mount-proc` —
//! diagnosable at all.

use std::fmt;

/// Which of the two isolation stages a setup failure occurred in.
///
/// The composition needs two: after `unshare(CLONE_NEWPID)` the caller is not
/// itself in the new PID namespace, so only a re-executed child can mount a
/// procfs reflecting it or act as the namespace's init.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SetupStage {
    /// Stage 1: the process that creates the namespaces, writes the identity
    /// maps, and re-executes itself.
    NamespaceCreation,
    /// Stage 2: PID 1 of the new namespace, which builds the private root,
    /// confines it, and supervises the payload.
    RootConstruction,
}

impl SetupStage {
    /// Both stages, in the order they run.
    pub const ALL: [Self; 2] = [Self::NamespaceCreation, Self::RootConstruction];

    /// The stable wire spelling of this stage.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::NamespaceCreation => "namespace-creation",
            Self::RootConstruction => "root-construction",
        }
    }

    /// The stage a wire spelling names, or `None` when it names none.
    #[must_use]
    pub fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|stage| stage.keyword() == value)
    }
}

impl fmt::Display for SetupStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// The individual setup step a sandbox failed at.
///
/// The set is closed and exhaustive on purpose: a step that cannot be named
/// cannot be classified, and an unclassifiable staging failure is exactly the
/// case that would otherwise be reported as a Waking that ran and failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SetupStep {
    /// The helper could not read the request the engine encoded for it. A
    /// stage-2 helper of a foreign build refuses here.
    ProtocolDecode,
    /// `prctl(PR_SET_PDEATHSIG)`, without which an abandoned sandbox outlives
    /// the engine.
    DeathSignal,
    /// `unshare` of the user, mount, PID, IPC, UTS and optionally network
    /// namespaces.
    Unshare,
    /// Writing `deny` to `/proc/self/setgroups`, which the identity maps
    /// require.
    SetgroupsDeny,
    /// Writing `/proc/self/uid_map`.
    UidMap,
    /// Writing `/proc/self/gid_map`.
    GidMap,
    /// Re-executing the helper as stage 2, which becomes PID 1 of the new PID
    /// namespace.
    ReExec,
    /// Making the inherited mount tree private, so nothing propagates out.
    PrivateRoot,
    /// Mounting the engine-owned directory that becomes the sandbox root as a
    /// fresh tmpfs.
    RootTmpfs,
    /// Projecting the resolved Runtime realization's userspace into the private
    /// root: reading the realization's own tree, and reproducing each of its
    /// top-level entries as a read-only bind or as the symlink it is.
    RuntimeProjection,
    /// Inspecting a declared scope's host path before binding it.
    BindSource,
    /// Creating the mount point a declared scope binds onto.
    BindTarget,
    /// The bind mount itself.
    Bind,
    /// The second `MS_BIND | MS_REMOUNT | MS_RDONLY` pass, without which a
    /// read-only scope is silently writable.
    ReadOnlyRemount,
    /// The private `/tmp` tmpfs.
    ScratchTmpfs,
    /// Establishing the recorded `size=`/`nr_inodes=` bound on that tmpfs, and
    /// verifying that the kernel actually took it.
    ///
    /// Its own step rather than part of [`Self::ScratchTmpfs`] because the two
    /// failures have different remedies and name different host facilities: a
    /// mount that will not attach is `mount_denied`, and a mount that attaches
    /// while ignoring the bound is a host that cannot carry a recorded
    /// resource ceiling.
    ScratchBound,
    /// The minimal `/dev` and its device nodes.
    DeviceNodes,
    /// The private secret facility tmpfs, and the ephemeral files written into
    /// it.
    SecretFacility,
    /// Mounting `/proc`, which must happen before the pivot.
    MountProc,
    /// `pivot_root` into the constructed root.
    PivotRoot,
    /// Detaching the old root, which removes it from the mount namespace
    /// entirely rather than merely making it unreachable by path.
    DetachOldRoot,
    /// Building and enforcing the Landlock ruleset.
    Landlock,
    /// Applying one `setrlimit` ceiling.
    ResourceCeiling,
    /// Setting the sandbox host name.
    HostName,
    /// Entering the payload's working directory.
    WorkingDirectory,
    /// Creating the nested payload user namespace after root construction.
    PayloadUserNamespace,
    /// Denying supplementary-group changes in the payload user namespace.
    PayloadSetgroupsDeny,
    /// Mapping the fixed payload uid through construction uid 0.
    PayloadUidMap,
    /// Mapping the fixed payload gid through construction gid 0.
    PayloadGidMap,
    /// Clearing construction-derived payload capability sets.
    PayloadCapabilities,
}

impl SetupStep {
    /// Every step, in the order the composition performs them.
    ///
    /// Two adjacencies are laws rather than incidental orderings. The host name
    /// precedes the payload identity boundary because `sethostname` spends
    /// authority that boundary gives up. Landlock follows it because the
    /// ruleset grants no write access under `/proc`, so the nested identity
    /// maps can only be written while no ruleset is enforced yet.
    pub const ALL: [Self; 30] = [
        Self::ProtocolDecode,
        Self::DeathSignal,
        Self::Unshare,
        Self::SetgroupsDeny,
        Self::UidMap,
        Self::GidMap,
        Self::ReExec,
        Self::PrivateRoot,
        Self::RootTmpfs,
        Self::RuntimeProjection,
        Self::BindSource,
        Self::BindTarget,
        Self::Bind,
        Self::ReadOnlyRemount,
        Self::ScratchTmpfs,
        Self::ScratchBound,
        Self::DeviceNodes,
        Self::SecretFacility,
        Self::MountProc,
        Self::PivotRoot,
        Self::DetachOldRoot,
        Self::ResourceCeiling,
        Self::HostName,
        Self::PayloadUserNamespace,
        Self::PayloadSetgroupsDeny,
        Self::PayloadUidMap,
        Self::PayloadGidMap,
        Self::PayloadCapabilities,
        Self::Landlock,
        Self::WorkingDirectory,
    ];

    /// The stable wire spelling of this step.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::ProtocolDecode => "protocol-decode",
            Self::DeathSignal => "death-signal",
            Self::Unshare => "unshare",
            Self::SetgroupsDeny => "setgroups-deny",
            Self::UidMap => "uid-map",
            Self::GidMap => "gid-map",
            Self::ReExec => "re-exec",
            Self::PrivateRoot => "private-root",
            Self::RootTmpfs => "root-tmpfs",
            Self::RuntimeProjection => "runtime-projection",
            Self::BindSource => "bind-source",
            Self::BindTarget => "bind-target",
            Self::Bind => "bind",
            Self::ReadOnlyRemount => "read-only-remount",
            Self::ScratchTmpfs => "scratch-tmpfs",
            Self::ScratchBound => "scratch-bound",
            Self::DeviceNodes => "device-nodes",
            Self::SecretFacility => "secret-facility",
            Self::MountProc => "mount-proc",
            Self::PivotRoot => "pivot-root",
            Self::DetachOldRoot => "detach-old-root",
            Self::Landlock => "landlock",
            Self::ResourceCeiling => "resource-ceiling",
            Self::HostName => "host-name",
            Self::WorkingDirectory => "working-directory",
            Self::PayloadUserNamespace => "payload-user-namespace",
            Self::PayloadSetgroupsDeny => "payload-setgroups-deny",
            Self::PayloadUidMap => "payload-uid-map",
            Self::PayloadGidMap => "payload-gid-map",
            Self::PayloadCapabilities => "payload-capabilities",
        }
    }

    /// The step a wire spelling names, or `None` when it names none.
    #[must_use]
    pub fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|step| step.keyword() == value)
    }

    /// The stage this step belongs to.
    ///
    /// `ProtocolDecode` and `DeathSignal` occur in both stages; they are
    /// attributed to the stage that reported them rather than derived, so this
    /// names the earliest stage they can occur in.
    #[must_use]
    pub const fn stage(self) -> SetupStage {
        match self {
            Self::ProtocolDecode
            | Self::DeathSignal
            | Self::Unshare
            | Self::SetgroupsDeny
            | Self::UidMap
            | Self::GidMap
            | Self::ReExec => SetupStage::NamespaceCreation,
            _ => SetupStage::RootConstruction,
        }
    }
}

impl fmt::Display for SetupStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// Why a host cannot provide kernel-enforced isolation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnavailableReason {
    /// The helper binary is missing, unreadable, or not executable.
    HelperMissing,
    /// The helper file is not one the host will confine: replaceable by an
    /// unprivileged user, a symlink, or not a regular file at all.
    HelperUnconfined,
    /// The helper answered in a protocol this build cannot read.
    HelperProtocolMismatch,
    /// The helper was killed or ended by the engine's backstop during
    /// isolation setup, before any payload was authorized to exist.
    HelperDiedInSetup,
    /// An unprivileged user namespace could not be created, or could be
    /// created but carried no capabilities.
    UsernsDenied,
    /// The namespace exists but its mount topology could not be built.
    MountDenied,
    /// The scratch tmpfs mounted, but the recorded byte/entry bound could not
    /// be established on it.
    ScratchBoundUnavailable,
    /// Landlock is absent or would not enforce the ruleset.
    LandlockUnavailable,
    /// The probe failed somewhere that names no single host facility.
    ProbeFailed,
}

impl UnavailableReason {
    /// Every reason, in the order they are documented.
    pub const ALL: [Self; 9] = [
        Self::HelperMissing,
        Self::HelperUnconfined,
        Self::HelperProtocolMismatch,
        Self::HelperDiedInSetup,
        Self::UsernsDenied,
        Self::MountDenied,
        Self::ScratchBoundUnavailable,
        Self::LandlockUnavailable,
        Self::ProbeFailed,
    ];

    /// The reason a failed setup step diagnoses.
    ///
    /// This is the spike's classification table, and it is a match on the
    /// reported locus precisely so that no proxy — a sysctl, an LSM listing —
    /// stands in for the observable failure. On the S11 host the observable
    /// failure was three steps downstream of the sysctl that caused it.
    #[must_use]
    pub const fn of_step(step: SetupStep) -> Self {
        match step {
            SetupStep::Unshare
            | SetupStep::SetgroupsDeny
            | SetupStep::UidMap
            | SetupStep::GidMap
            | SetupStep::PayloadUserNamespace
            | SetupStep::PayloadSetgroupsDeny
            | SetupStep::PayloadUidMap
            | SetupStep::PayloadGidMap
            | SetupStep::PayloadCapabilities => Self::UsernsDenied,
            SetupStep::PrivateRoot
            | SetupStep::RootTmpfs
            | SetupStep::BindSource
            | SetupStep::BindTarget
            | SetupStep::Bind
            | SetupStep::ReadOnlyRemount
            | SetupStep::ScratchTmpfs
            | SetupStep::DeviceNodes
            | SetupStep::SecretFacility
            | SetupStep::MountProc
            | SetupStep::PivotRoot
            | SetupStep::DetachOldRoot => Self::MountDenied,
            SetupStep::ScratchBound => Self::ScratchBoundUnavailable,
            SetupStep::Landlock => Self::LandlockUnavailable,
            SetupStep::ProtocolDecode => Self::HelperProtocolMismatch,
            _ => Self::ProbeFailed,
        }
    }

    /// The operator remedy for this reason.
    ///
    /// The user-namespace guidance is the sharpest finding of the S11 spike: on
    /// an Ubuntu-family host `unshare(CLONE_NEWUSER)` succeeds, `AppArmor` moves
    /// the caller into a capability-stripped profile, and the identity-map
    /// write then fails. Neither the syscall nor the sysctl says so on its own.
    #[must_use]
    pub const fn guidance(self) -> &'static str {
        match self {
            Self::HelperMissing => {
                "install giwri-sandbox-helper at a fixed, non-user-writable path and \
                 point the engine at it"
            }
            Self::HelperUnconfined => {
                "the helper file is not one the host will confine: an AppArmor profile \
                 attaches by executable path, and a path an unprivileged user can rewrite — \
                 a non-root owner, group or other write permission, a symlink — makes any \
                 profile worthless. Install the packaged helper root-owned at its fixed, \
                 non-user-writable path, or state the insecure choice explicitly through an \
                 override"
            }
            Self::HelperProtocolMismatch => {
                "the installed giwri-sandbox-helper is from a different build; reinstall \
                 the helper that ships with this engine"
            }
            Self::HelperDiedInSetup => {
                "the sandbox helper was ended while it was still building isolation, before \
                 any payload was authorized to exist, so no Waking started and none is \
                 recorded. Look for whatever ended it — memory pressure and the kernel's OOM \
                 killer, an outer supervisor's kill, or a setup step wedged until the \
                 engine's backstop — and retry once the host is quiet"
            }
            Self::UsernsDenied => {
                "this host refuses unprivileged user namespaces. On Ubuntu 24.04 and later, \
                 kernel.apparmor_restrict_unprivileged_userns=1 lets unshare(CLONE_NEWUSER) \
                 succeed while transitioning the caller into the stock unprivileged_userns \
                 AppArmor profile, which denies every capability, so writing \
                 /proc/self/uid_map fails with EPERM. Either load an AppArmor profile for the \
                 installed giwri-sandbox-helper path granting userns, capability, mount and \
                 pivot_root, or, for a development or CI host only, set \
                 kernel.apparmor_restrict_unprivileged_userns=0"
            }
            Self::MountDenied => {
                "the user namespace was created but its mount topology was refused. Read the \
                 diagnosis before the remedy: a root-tmpfs or bind failure reporting ENOENT (No \
                 such file or directory) is a missing mount point, not a denied mount — the \
                 engine-owned directory the mount would attach to was never created, which is an \
                 engine fault on this host rather than a host restriction. Any other refusal, and \
                 EPERM in particular, points outward: an outer container is most likely blocking \
                 mount, umount2 or pivot_root through its seccomp profile, or masking /proc \
                 submounts"
            }
            Self::ScratchBoundUnavailable => {
                "the payload's /tmp mounted but would not take the size= and nr_inodes= bound \
                 the Waking's envelope records, or took it and reported something else back. A \
                 bounded scratch surface is a recorded resource ceiling rather than hardening, \
                 so an unbounded one is refusal rather than degradation: a filesystem defaulting \
                 to half of host memory is not a bound any record could call enforced"
            }
            Self::LandlockUnavailable => {
                "Landlock is absent or would not enforce; it requires Linux 5.13 or later with \
                 landlock present in /sys/kernel/security/lsm. Mount topology alone leaves the \
                 sandbox root writable, so this is refusal rather than degradation"
            }
            Self::ProbeFailed => {
                "the availability probe failed without naming a host facility; the reported \
                 stage and step identify where"
            }
        }
    }
}

impl fmt::Display for UnavailableReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let keyword = match self {
            Self::HelperMissing => "helper-missing",
            Self::HelperUnconfined => "helper-unconfined",
            Self::HelperProtocolMismatch => "helper-protocol-mismatch",
            Self::HelperDiedInSetup => "helper-died-in-setup",
            Self::UsernsDenied => "userns-denied",
            Self::MountDenied => "mount-denied",
            Self::ScratchBoundUnavailable => "scratch-bound-unavailable",
            Self::LandlockUnavailable => "landlock-unavailable",
            Self::ProbeFailed => "probe-failed",
        };
        f.write_str(keyword)
    }
}

/// A diagnosed inability to provide kernel-enforced isolation.
///
/// Both halves are load-bearing. The reason is what an engine matches on; the
/// diagnosis is the observed detail that produced it, and keeping it means the
/// classification is recordable evidence rather than a category with the
/// evidence thrown away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unavailability {
    reason: UnavailableReason,
    diagnosis: String,
}

impl Unavailability {
    /// The unavailability `reason` diagnosed by `diagnosis`.
    #[must_use]
    pub fn new(reason: UnavailableReason, diagnosis: impl Into<String>) -> Self {
        Self {
            reason,
            diagnosis: diagnosis.into(),
        }
    }

    /// What the host refuses.
    #[must_use]
    pub const fn reason(&self) -> UnavailableReason {
        self.reason
    }

    /// What was observed.
    #[must_use]
    pub fn diagnosis(&self) -> &str {
        &self.diagnosis
    }

    /// What an operator can do about it.
    #[must_use]
    pub const fn guidance(&self) -> &'static str {
        self.reason.guidance()
    }
}

impl fmt::Display for Unavailability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "sandbox unavailable ({}): {}. {}",
            self.reason,
            self.diagnosis,
            self.guidance()
        )
    }
}

/// Why a sandbox produced no Waking.
///
/// The split matters more than the variants. `Unavailable` and `Refused` mean
/// nothing was launched at all; `SetupFailed` means the staging steps that
/// precede authorization failed, which
/// `docs/control-execution-semantics.md` requires be recorded as an
/// infrastructure failure rather than as a half-created Waking; `SpawnFailed`
/// means isolation was established and the payload image itself could not be
/// started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxError {
    /// The host cannot provide isolation. Never a reason to run anything
    /// anyway.
    Unavailable(Unavailability),
    /// The specification cannot be realized as a sandbox, so nothing was
    /// launched.
    Refused(String),
    /// Isolation setup failed at a named step of a named stage.
    SetupFailed {
        /// The stage that reported the failure.
        stage: SetupStage,
        /// The individual step that failed.
        step: SetupStep,
        /// What the operating system said.
        detail: String,
    },
    /// An image that is present could not be started.
    ///
    /// Ordinarily this is the payload, after isolation was established. It also
    /// covers a helper that exists and cannot be executed right now — which is
    /// a different fact from a helper that was never installed, and must not be
    /// collapsed into one.
    SpawnFailed {
        /// What the operating system said.
        detail: String,
    },
}

impl SandboxError {
    /// The refusal a failure to start `program` earns.
    ///
    /// The distinction this draws is the whole point of it. An image that is
    /// absent, unreadable, or not executable is an installation fault, and
    /// naming it [`UnavailableReason::HelperMissing`] sends an operator to
    /// check the installation. An image that is present and momentarily
    /// unexecutable is not: `ETXTBSY` means some process still holds it open
    /// for writing, which on a busy machine is transient and says nothing at
    /// all about whether the host can sandbox. Reporting that as a missing
    /// helper would send an operator to look for a file that is right there.
    ///
    /// The transient case is retried before it ever reaches here — see
    /// [`crate::supervision`] — so arriving with `ETXTBSY` means it persisted,
    /// and what is recorded is the errno the kernel actually gave.
    #[must_use]
    pub fn unstartable(program: &str, error: &std::io::Error) -> Self {
        let detail = format!("{program}: {error}");
        if error.kind() == std::io::ErrorKind::ExecutableFileBusy {
            return Self::SpawnFailed { detail };
        }
        Self::Unavailable(Unavailability::new(
            UnavailableReason::HelperMissing,
            detail,
        ))
    }

    /// The diagnosis this error carries, when the host refused.
    ///
    /// An engine classifies a failed launch by asking this rather than by
    /// matching a message, so that the reason and its guidance stay one value.
    #[must_use]
    pub const fn unavailability(&self) -> Option<&Unavailability> {
        match self {
            Self::Unavailable(unavailability) => Some(unavailability),
            _ => None,
        }
    }

    /// What was wrong with the specification, when one was refused.
    #[must_use]
    pub fn refusal(&self) -> Option<&str> {
        match self {
            Self::Refused(detail) => Some(detail),
            _ => None,
        }
    }
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(unavailability) => unavailability.fmt(f),
            Self::Refused(detail) => write!(f, "sandbox specification refused: {detail}"),
            Self::SetupFailed {
                stage,
                step,
                detail,
            } => write!(f, "sandbox setup failed at {stage}/{step}: {detail}"),
            Self::SpawnFailed { detail } => write!(f, "image could not be started: {detail}"),
        }
    }
}

impl std::error::Error for SandboxError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn every_stage_and_step_round_trips_its_wire_spelling() {
        for stage in SetupStage::ALL {
            assert_eq!(SetupStage::from_keyword(stage.keyword()), Some(stage));
            assert_eq!(stage.to_string(), stage.keyword());
        }
        assert_eq!(SetupStage::from_keyword("stage-3"), None);

        let mut spellings: Vec<&str> = SetupStep::ALL.iter().map(|step| step.keyword()).collect();
        spellings.sort_unstable();
        let count = spellings.len();
        spellings.dedup();
        assert_eq!(spellings.len(), count, "no two steps share a wire spelling");

        for step in SetupStep::ALL {
            assert_eq!(SetupStep::from_keyword(step.keyword()), Some(step));
            assert_eq!(step.to_string(), step.keyword());
        }
        assert_eq!(SetupStep::from_keyword("teleport"), None);
    }

    /// Stage attribution is what tells an operator whether the namespace was
    /// ever created. Everything from the private-root mount onward can only
    /// happen inside it.
    #[test]
    fn steps_are_attributed_to_the_stage_that_can_perform_them() {
        assert_eq!(
            SetupStep::Unshare.stage(),
            SetupStage::NamespaceCreation,
            "unsharing happens before there is a namespace to build a root in"
        );
        assert_eq!(SetupStep::ReExec.stage(), SetupStage::NamespaceCreation);
        assert_eq!(
            SetupStep::MountProc.stage(),
            SetupStage::RootConstruction,
            "procfs can only be mounted from inside the new PID namespace"
        );
        for step in SetupStep::ALL {
            let stage = step.stage();
            assert!(SetupStage::ALL.contains(&stage));
        }
    }

    #[test]
    fn each_step_classifies_to_the_host_facility_it_names() {
        assert_eq!(
            UnavailableReason::of_step(SetupStep::UidMap),
            UnavailableReason::UsernsDenied
        );
        assert_eq!(
            UnavailableReason::of_step(SetupStep::Unshare),
            UnavailableReason::UsernsDenied
        );
        assert_eq!(
            UnavailableReason::of_step(SetupStep::SetgroupsDeny),
            UnavailableReason::UsernsDenied
        );
        assert_eq!(
            UnavailableReason::of_step(SetupStep::GidMap),
            UnavailableReason::UsernsDenied
        );
        for step in [
            SetupStep::PayloadUserNamespace,
            SetupStep::PayloadSetgroupsDeny,
            SetupStep::PayloadUidMap,
            SetupStep::PayloadGidMap,
            SetupStep::PayloadCapabilities,
        ] {
            assert_eq!(
                UnavailableReason::of_step(step),
                UnavailableReason::UsernsDenied,
                "{step} is refused by the same host restriction as the namespace it nests in"
            );
        }
        for step in [
            SetupStep::PrivateRoot,
            SetupStep::RootTmpfs,
            SetupStep::BindSource,
            SetupStep::BindTarget,
            SetupStep::Bind,
            SetupStep::ReadOnlyRemount,
            SetupStep::ScratchTmpfs,
            SetupStep::DeviceNodes,
            SetupStep::MountProc,
            SetupStep::PivotRoot,
            SetupStep::DetachOldRoot,
        ] {
            assert_eq!(
                UnavailableReason::of_step(step),
                UnavailableReason::MountDenied,
                "{step} is a mount-topology step"
            );
        }
        assert_eq!(
            UnavailableReason::of_step(SetupStep::Landlock),
            UnavailableReason::LandlockUnavailable
        );
        assert_eq!(
            UnavailableReason::of_step(SetupStep::ProtocolDecode),
            UnavailableReason::HelperProtocolMismatch
        );
        for step in [
            SetupStep::DeathSignal,
            SetupStep::ReExec,
            SetupStep::ResourceCeiling,
            SetupStep::HostName,
            SetupStep::WorkingDirectory,
        ] {
            assert_eq!(
                UnavailableReason::of_step(step),
                UnavailableReason::ProbeFailed,
                "{step} names no single host facility"
            );
        }
    }

    /// The bounded scratch mount names its own facility, because a kernel that
    /// will not take `size=` needs a different answer from a host that denies
    /// mounts altogether.
    #[test]
    fn a_scratch_bound_that_cannot_be_established_names_its_own_facility() {
        assert_eq!(
            UnavailableReason::of_step(SetupStep::ScratchBound),
            UnavailableReason::ScratchBoundUnavailable
        );
        assert_ne!(
            UnavailableReason::of_step(SetupStep::ScratchBound),
            UnavailableReason::of_step(SetupStep::ScratchTmpfs),
            "the mount attaching and the mount taking its bound are two questions"
        );
        assert_eq!(
            SetupStep::ScratchBound.stage(),
            SetupStage::RootConstruction
        );
        assert_eq!(SetupStep::ScratchBound.keyword(), "scratch-bound");
        assert!(
            UnavailableReason::ScratchBoundUnavailable
                .guidance()
                .contains("refusal rather than degradation"),
            "a bounded scratch surface is a recorded ceiling, not hardening"
        );
    }

    #[test]
    fn every_reason_carries_distinct_guidance_and_a_distinct_spelling() {
        let mut guidance: Vec<&str> = UnavailableReason::ALL
            .iter()
            .map(|reason| reason.guidance())
            .collect();
        let count = guidance.len();
        guidance.sort_unstable();
        guidance.dedup();
        assert_eq!(guidance.len(), count);

        let mut spellings: Vec<String> = UnavailableReason::ALL
            .iter()
            .map(ToString::to_string)
            .collect();
        spellings.sort();
        spellings.dedup();
        assert_eq!(spellings.len(), count);

        assert!(
            UnavailableReason::UsernsDenied
                .guidance()
                .contains("apparmor_restrict_unprivileged_userns"),
            "the userns remedy must name the mechanism the spike measured"
        );
        assert!(
            UnavailableReason::LandlockUnavailable
                .guidance()
                .contains("refusal rather than degradation")
        );
    }

    /// The first native sandboxed run was diagnosed `mount-denied` for a
    /// missing mount point, and the guidance sent its reader looking for an
    /// outer container that did not exist. The cheap, local cause must be named
    /// before the expensive, remote speculation.
    #[test]
    fn the_mount_guidance_names_a_missing_mount_point_before_an_outer_container() {
        let guidance = UnavailableReason::MountDenied.guidance();
        let missing = guidance
            .find("ENOENT")
            .expect("the guidance names the errno a missing mount point produces");
        let container = guidance
            .find("outer container")
            .expect("and still names the case it was written for");
        assert!(
            missing < container,
            "the local cause is read first: {guidance}"
        );
    }

    #[test]
    fn an_unavailability_reports_what_was_observed_beside_what_it_means() {
        let unavailability = Unavailability::new(
            UnavailableReason::UsernsDenied,
            "namespace-creation/uid-map: Operation not permitted (os error 1)",
        );
        assert_eq!(unavailability.reason(), UnavailableReason::UsernsDenied);
        assert_eq!(
            unavailability.diagnosis(),
            "namespace-creation/uid-map: Operation not permitted (os error 1)"
        );
        assert_eq!(
            unavailability.guidance(),
            UnavailableReason::UsernsDenied.guidance()
        );
        let rendered = unavailability.to_string();
        assert!(rendered.starts_with("sandbox unavailable (userns-denied): "));
        assert!(rendered.contains("uid-map"));
        assert!(rendered.contains("AppArmor"));
        assert_eq!(unavailability.clone(), unavailability);
        assert!(format!("{unavailability:?}").contains("UsernsDenied"));
    }

    /// A present-but-busy image and an absent one are different operator
    /// problems, and the reason an engine reports decides which one somebody
    /// goes looking for.
    #[test]
    fn a_busy_image_is_not_a_missing_one() {
        let busy = SandboxError::unstartable(
            "/usr/lib/giwri/giwri-sandbox-helper",
            &io::Error::from(io::ErrorKind::ExecutableFileBusy),
        );
        assert!(
            busy.unavailability().is_none(),
            "a file that is merely open for writing somewhere says nothing about the host"
        );
        let detail = busy.to_string();
        assert!(detail.starts_with("image could not be started: "));
        assert!(detail.contains("/usr/lib/giwri/giwri-sandbox-helper"));
        assert!(
            detail.contains("busy"),
            "the errno the kernel gave is what gets recorded: {detail}"
        );

        let absent = SandboxError::unstartable(
            "/usr/lib/giwri/giwri-sandbox-helper",
            &io::Error::from(io::ErrorKind::NotFound),
        );
        assert_eq!(
            absent.unavailability().map(Unavailability::reason),
            Some(UnavailableReason::HelperMissing),
            "an image that is not there is an installation fault"
        );

        let unexecutable = SandboxError::unstartable(
            "/usr/lib/giwri/giwri-sandbox-helper",
            &io::Error::from(io::ErrorKind::PermissionDenied),
        );
        assert_eq!(
            unexecutable.unavailability().map(Unavailability::reason),
            Some(UnavailableReason::HelperMissing)
        );
    }

    #[test]
    fn each_error_says_which_side_of_the_authorization_boundary_it_falls_on() {
        let unavailable = SandboxError::Unavailable(Unavailability::new(
            UnavailableReason::HelperMissing,
            "no such file",
        ));
        assert!(unavailable.to_string().contains("sandbox unavailable"));

        let refused = SandboxError::Refused("a scope at / has no mount point".to_owned());
        assert_eq!(
            refused.to_string(),
            "sandbox specification refused: a scope at / has no mount point"
        );

        let setup = SandboxError::SetupFailed {
            stage: SetupStage::RootConstruction,
            step: SetupStep::MountProc,
            detail: "Operation not permitted (os error 1)".to_owned(),
        };
        assert_eq!(
            setup.to_string(),
            "sandbox setup failed at root-construction/mount-proc: \
             Operation not permitted (os error 1)"
        );

        let spawn = SandboxError::SpawnFailed {
            detail: "No such file or directory (os error 2)".to_owned(),
        };
        assert_eq!(
            spawn.to_string(),
            "image could not be started: No such file or directory (os error 2)"
        );

        assert_eq!(
            unavailable.unavailability().map(Unavailability::reason),
            Some(UnavailableReason::HelperMissing)
        );
        assert!(setup.unavailability().is_none());
        assert_eq!(refused.refusal(), Some("a scope at / has no mount point"));
        assert!(spawn.refusal().is_none());

        assert_ne!(setup, spawn);
        assert_eq!(setup.clone(), setup);
        assert!(format!("{setup:?}").contains("MountProc"));
        let as_error: &dyn std::error::Error = &spawn;
        assert!(as_error.source().is_none());
    }
}
