//! Closed sandbox stage, step, and host-unavailability vocabulary shared with
//! durable route predicates.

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
    /// The engine-provided scratch surface: staged once, its `tmp/` and
    /// `home/` bound at `/tmp` and the home facility, and the staging mount
    /// detached.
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
    /// GIWRI's own `/etc`: the directory and the files it writes there.
    EtcFacility,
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
    pub const ALL: [Self; 31] = [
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
        Self::ScratchTmpfs,
        Self::ScratchBound,
        Self::BindSource,
        Self::BindTarget,
        Self::Bind,
        Self::ReadOnlyRemount,
        Self::DeviceNodes,
        Self::EtcFacility,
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
            Self::EtcFacility => "etc-facility",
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

    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::HelperMissing => "helper-missing",
            Self::HelperUnconfined => "helper-unconfined",
            Self::HelperProtocolMismatch => "helper-protocol-mismatch",
            Self::HelperDiedInSetup => "helper-died-in-setup",
            Self::UsernsDenied => "userns-denied",
            Self::MountDenied => "mount-denied",
            Self::ScratchBoundUnavailable => "scratch-bound-unavailable",
            Self::LandlockUnavailable => "landlock-unavailable",
            Self::ProbeFailed => "probe-failed",
        }
    }

    #[must_use]
    pub fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|reason| reason.keyword() == value)
    }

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
            | SetupStep::EtcFacility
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
        f.write_str(self.keyword())
    }
}
