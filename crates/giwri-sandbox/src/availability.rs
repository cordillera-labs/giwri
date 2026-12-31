//! Whether this host can provide kernel-enforced isolation, established by
//! trying it.
//!
//! # The probe is the real thing
//!
//! Reading a sysctl, or listing the kernel's LSMs, would have given the wrong
//! answer on the very host the S11 spike ran on:
//! `kernel.apparmor_restrict_unprivileged_userns` is a proxy, and the
//! observable failure was three steps downstream of it —
//! `unshare(CLONE_NEWUSER)` succeeded, `AppArmor` moved the caller into a
//! capability-stripped profile, and the identity-map write then failed with
//! `EPERM`. So the probe launches an actual sandbox through the actual
//! implementation and classifies whatever comes back.
//!
//! That is the same rule `CLAUDE.md` states for storage verification:
//! availability is established by exercising the trusted primitive, never by a
//! parallel reimplementation of what the primitive needs.
//!
//! The probe's specification is the no-payload form. Every setup step runs —
//! namespaces, identity maps, the mount topology, the pivot, the Landlock
//! ruleset, the ceilings — and only the payload spawn is skipped, because a
//! sandbox with no scopes granted contains no executable for a payload to be.
//! Requiring one would force the probe to bind host paths a real Waking never
//! would, which would make it a different code path from the one it is
//! supposed to be evidence about.
//!
//! # Once, at startup
//!
//! Availability is a property of the host and its configuration, both stable
//! for an engine session. Discovering unavailability part-way through a Waking
//! would mean either a half-created Waking or a silent downgrade, and the
//! lifecycle forbids the first while the governing law forbids the second:
//!
//! > **Sandbox unavailability is refusal, not degradation.**

use crate::boundary::{Sandbox, SandboxHandle, TerminalOutcome};
use crate::failure::{SandboxError, Unavailability, UnavailableReason};
use crate::spec::{SandboxSpec, SharedMemoryBound};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// How long a probe may take before the host is treated as refusing.
///
/// The spike measured a sandboxed launch at roughly 10ms. Anything three orders
/// of magnitude beyond that is a wedged host rather than a slow one.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The shared memory the probe asks for. No payload runs, so the size only has
/// to be one a host will mount.
const PROBE_SHARED_MEMORY: SharedMemoryBound = SharedMemoryBound::new(1 << 20, 64);

static PROBED: OnceLock<Availability> = OnceLock::new();

/// What a probe established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// The host performed every isolation step.
    Available,
    /// The host refused, diagnosed.
    Unavailable(Unavailability),
}

impl Availability {
    /// Whether Wakings may run under this sandbox.
    #[must_use]
    pub const fn is_available(&self) -> bool {
        matches!(self, Self::Available)
    }

    /// The diagnosis, when the host refused.
    #[must_use]
    pub const fn unavailability(&self) -> Option<&Unavailability> {
        match self {
            Self::Available => None,
            Self::Unavailable(unavailability) => Some(unavailability),
        }
    }
}

impl fmt::Display for Availability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Available => f.write_str("sandbox available"),
            Self::Unavailable(unavailability) => unavailability.fmt(f),
        }
    }
}

/// Establishes whether `sandbox` works on this host, by using it.
///
/// `sandbox_root` is an empty directory the caller owns, used exactly as a real
/// Waking's would be. Its scratch surface is a sibling directory the probe
/// creates and removes, standing where the engine's per-Waking one would: the
/// question is whether this host will bind a host directory there, and a
/// probe that ran no payload writes nothing into it.
#[must_use]
pub fn probe(sandbox: &dyn Sandbox, sandbox_root: PathBuf) -> Availability {
    let mut scratch = sandbox_root.clone().into_os_string();
    scratch.push("-scratch");
    let scratch = PathBuf::from(scratch);
    // A directory that cannot be created is not refused here: the helper's
    // bind then fails at its own scratch-surface step, which names the host
    // facility at fault just as a real Waking's would.
    drop(std::fs::create_dir_all(&scratch));
    let spec = SandboxSpec::new(sandbox_root, Vec::new(), PROBE_TIMEOUT)
        .scratch_in(scratch.clone())
        .sharing_memory(PROBE_SHARED_MEMORY);
    let image = sandbox.image();
    let ended = sandbox.launch(&spec).and_then(SandboxHandle::wait);
    drop(std::fs::remove_dir_all(&scratch));
    match ended {
        Ok(TerminalOutcome::Exited { code: 0 }) => Availability::Available,
        Ok(other) => unavailable(
            image,
            Unavailability::new(
                UnavailableReason::ProbeFailed,
                format!("the probe sandbox {other} rather than completing its setup"),
            ),
        ),
        Err(SandboxError::Unavailable(unavailability)) => unavailable(image, unavailability),
        // The reported locus is what names the host facility, which is the
        // whole reason every setup step is individually named.
        Err(SandboxError::SetupFailed {
            stage,
            step,
            detail,
        }) => unavailable(
            image,
            Unavailability::new(
                UnavailableReason::of_step(step),
                format!("{stage}/{step}: {detail}"),
            ),
        ),
        Err(other) => unavailable(
            image,
            Unavailability::new(UnavailableReason::ProbeFailed, other.to_string()),
        ),
    }
}

/// The diagnosis, attributed to the binary that produced it.
///
/// Every unavailability a probe reports names the helper that was probed. The
/// classification alone is not actionable on an `AppArmor` host: `userns-denied`
/// against `/usr/lib/giwri/giwri-sandbox-helper` means the profile is missing or
/// not loaded, while the same classification against a path in a build tree
/// means no profile could ever have attached, because `AppArmor` names one fixed
/// path. Only the second half of that sentence tells an operator what to do, and
/// only the probed path supplies it.
fn unavailable(image: Option<&Path>, unavailability: Unavailability) -> Availability {
    let Some(image) = image else {
        return Availability::Unavailable(unavailability);
    };
    Availability::Unavailable(Unavailability::new(
        unavailability.reason(),
        format!(
            "{} (probed helper {})",
            unavailability.diagnosis(),
            image.display()
        ),
    ))
}

/// The probe result for this engine process, established once.
///
/// The first caller pays for a launch; every later caller reads the answer.
/// Later arguments are ignored by construction, which is the point: a host's
/// answer must not change part-way through a session.
pub fn availability(sandbox: &dyn Sandbox, sandbox_root: PathBuf) -> &'static Availability {
    PROBED.get_or_init(|| probe(sandbox, sandbox_root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::failure::{SetupStage, SetupStep};
    use crate::linux_namespaces::LinuxNamespaceSandbox;
    use crate::linux_namespaces::tests::reporting;
    use crate::protocol::HelperReport;
    use crate::unsandboxed::Unsandboxed;

    fn probed(report: &HelperReport) -> Availability {
        let scratch = tempfile::tempdir().unwrap();
        probe(&reporting(report), scratch.path().to_path_buf())
    }

    #[test]
    fn a_sandbox_that_completes_its_setup_is_available() {
        let availability = probed(&HelperReport::Exited { code: 0 });
        assert_eq!(availability, Availability::Available);
        assert!(availability.is_available());
        assert!(availability.unavailability().is_none());
        assert_eq!(availability.to_string(), "sandbox available");
        assert_eq!(availability.clone(), availability);
        assert!(format!("{availability:?}").contains("Available"));
    }

    /// The probe is handed the shape the engine actually produces: a root
    /// beneath a per-invocation workspace whose leaf nothing has created yet.
    /// It was this, and not a host facility, that made the first native
    /// sandboxed run fail — stage 2 mounted its tmpfs over a path that did not
    /// exist and reported ENOENT, which classifies as `mount-denied`.
    #[test]
    fn a_probe_prepares_the_root_it_was_given_rather_than_requiring_one() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path().join("sandbox-probe");
        assert!(!root.exists(), "exactly what `awaken` hands the probe");

        let availability = probe(&reporting(&HelperReport::Exited { code: 0 }), root.clone());
        assert_eq!(availability, Availability::Available);
        assert!(
            root.is_dir(),
            "the probe's own mount point exists before the helper mounts over it"
        );
        assert!(
            !workspace.path().join("sandbox-probe-scratch").exists(),
            "and the scratch directory it bound is removed once it has answered"
        );
    }

    /// The classification the S11 host actually produces, and the one this
    /// crate must get right before any other: the identity-map write is where
    /// an `AppArmor`-restricted host stops.
    #[test]
    fn a_denied_user_namespace_classifies_from_the_step_that_failed() {
        let availability = probed(&HelperReport::SetupFailed {
            stage: SetupStage::NamespaceCreation,
            step: SetupStep::UidMap,
            detail: "Operation not permitted (os error 1)".to_owned(),
        });
        let unavailability = availability.unavailability().expect("the host refused");
        assert!(!availability.is_available());
        assert_eq!(unavailability.reason(), UnavailableReason::UsernsDenied);
        assert!(
            unavailability
                .diagnosis()
                .starts_with("namespace-creation/uid-map: Operation not permitted (os error 1)")
        );
        assert!(
            unavailability
                .guidance()
                .contains("apparmor_restrict_unprivileged_userns")
        );
    }

    /// The classification alone does not tell an operator whether a profile is
    /// missing or could never have attached. The probed path does, so every
    /// diagnosis carries it — including the ones whose own detail names only a
    /// stage and a step.
    #[test]
    fn every_diagnosis_names_the_helper_that_was_probed() {
        let denied = probed(&HelperReport::SetupFailed {
            stage: SetupStage::NamespaceCreation,
            step: SetupStep::UidMap,
            detail: "Operation not permitted (os error 1)".to_owned(),
        });
        let diagnosis = denied.unavailability().unwrap().diagnosis().to_owned();
        assert!(
            diagnosis.contains("probed helper "),
            "the diagnosis attributes itself to a binary: {diagnosis}"
        );
        assert!(
            diagnosis.contains("giwri-sandbox-helper"),
            "and that binary is the one the sandbox was built around: {diagnosis}"
        );

        let scratch = tempfile::tempdir().unwrap();
        let absent = scratch.path().join("absent-helper");
        let missing = probe(
            &LinuxNamespaceSandbox::unconfined_at(&absent),
            scratch.path().to_path_buf(),
        );
        assert!(
            missing
                .unavailability()
                .unwrap()
                .diagnosis()
                .contains(&format!("probed helper {}", absent.display())),
            "a missing helper names the path it was missing from"
        );
    }

    /// An implementation with no separate image of its own reports the
    /// diagnosis unchanged rather than attributing it to a binary that does not
    /// exist.
    #[test]
    fn an_implementation_with_no_image_attributes_nothing() {
        let scratch = tempfile::tempdir().unwrap();
        let unsandboxed = Unsandboxed::new();
        assert_eq!(unsandboxed.image(), None);
        let availability = probe(&unsandboxed, scratch.path().to_path_buf());
        assert!(
            !availability
                .unavailability()
                .unwrap()
                .diagnosis()
                .contains("probed helper")
        );
    }

    #[test]
    fn every_other_setup_locus_classifies_to_the_facility_it_names() {
        for (step, reason) in [
            (SetupStep::MountProc, UnavailableReason::MountDenied),
            (SetupStep::Landlock, UnavailableReason::LandlockUnavailable),
            (SetupStep::HostName, UnavailableReason::ProbeFailed),
        ] {
            let availability = probed(&HelperReport::SetupFailed {
                stage: step.stage(),
                step,
                detail: "refused".to_owned(),
            });
            assert_eq!(
                availability.unavailability().unwrap().reason(),
                reason,
                "{step} names {reason}"
            );
        }
    }

    #[test]
    fn a_missing_helper_is_unavailability_carried_through_unchanged() {
        let scratch = tempfile::tempdir().unwrap();
        let sandbox = LinuxNamespaceSandbox::unconfined_at(scratch.path().join("absent"));
        let availability = probe(&sandbox, scratch.path().to_path_buf());
        assert_eq!(
            availability.unavailability().unwrap().reason(),
            UnavailableReason::HelperMissing
        );
    }

    /// A probe that reaches the payload boundary at all has failed: the
    /// no-payload form should complete setup and report success, so a spawn
    /// failure means the helper interpreted the request differently.
    #[test]
    fn a_probe_that_ends_any_other_way_is_refused_rather_than_read_as_success() {
        let spawn = probed(&HelperReport::SpawnFailed {
            detail: "No such file or directory".to_owned(),
        });
        assert_eq!(
            spawn.unavailability().unwrap().reason(),
            UnavailableReason::ProbeFailed
        );
        assert!(
            spawn
                .unavailability()
                .unwrap()
                .diagnosis()
                .contains("image could not be started")
        );

        let nonzero = probed(&HelperReport::Exited { code: 1 });
        assert!(
            nonzero
                .unavailability()
                .unwrap()
                .diagnosis()
                .contains("exited 1 rather than completing its setup")
        );

        let timed_out = probed(&HelperReport::TimedOut { limit_ms: 10 });
        assert!(
            timed_out
                .unavailability()
                .unwrap()
                .diagnosis()
                .contains("timed out")
        );
        assert!(timed_out.to_string().starts_with("sandbox unavailable"));
    }

    /// The development implementation has no setup to prove, so probing it
    /// refuses rather than reporting an availability that would mean nothing.
    #[test]
    fn probing_the_development_implementation_refuses() {
        let scratch = tempfile::tempdir().unwrap();
        let availability = probe(&Unsandboxed::new(), scratch.path().to_path_buf());
        assert_eq!(
            availability.unavailability().unwrap().reason(),
            UnavailableReason::ProbeFailed
        );
        assert!(
            availability
                .unavailability()
                .unwrap()
                .diagnosis()
                .contains("no payload to run")
        );
    }

    /// A host's answer must not change part-way through a session, so the
    /// second call is the first call's answer even when it is handed a sandbox
    /// that would answer differently.
    #[test]
    fn the_cached_answer_is_established_exactly_once() {
        let first = tempfile::tempdir().unwrap();
        let available = reporting(&HelperReport::Exited { code: 0 });
        let established = availability(&available, first.path().to_path_buf());
        assert_eq!(established, &Availability::Available);

        let second = tempfile::tempdir().unwrap();
        let refusing = LinuxNamespaceSandbox::unconfined_at(second.path().join("absent"));
        assert_eq!(
            availability(&refusing, second.path().to_path_buf()),
            established,
            "a later caller reads the established answer rather than re-probing"
        );
    }
}
