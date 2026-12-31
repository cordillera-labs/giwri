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

pub use giwri_domain::{SetupStage, SetupStep, UnavailableReason};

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
            SetupStep::ScratchSurface,
            SetupStep::DeviceNodes,
            SetupStep::SharedMemory,
            SetupStep::EtcFacility,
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

    /// The scratch surface is a bind of an engine-owned directory, so a
    /// failure to stage it is a mount-topology refusal like any other bind.
    /// No step and no reason remains for a mount bound: the bound is the
    /// engine's watchdog's, and the helper no longer establishes one.
    #[test]
    fn the_scratch_surface_is_a_mount_step_and_carries_no_bound_of_its_own() {
        assert_eq!(
            UnavailableReason::of_step(SetupStep::ScratchSurface),
            UnavailableReason::MountDenied
        );
        assert_eq!(
            SetupStep::ScratchSurface.stage(),
            SetupStage::RootConstruction
        );
        assert_eq!(SetupStep::ScratchSurface.keyword(), "scratch-surface");
        for retired in ["scratch-bound", "scratch-tmpfs"] {
            assert_eq!(SetupStep::from_keyword(retired), None, "{retired}");
        }
        assert_eq!(
            UnavailableReason::from_keyword("scratch-bound-unavailable"),
            None
        );
    }

    /// Shared memory has the helper's own bound, so mounting it and holding it
    /// to that bound are one named step.
    #[test]
    fn shared_memory_is_a_mount_step_of_its_own() {
        assert_eq!(SetupStep::SharedMemory.keyword(), "shared-memory");
        assert_eq!(
            SetupStep::from_keyword("shared-memory"),
            Some(SetupStep::SharedMemory)
        );
        assert_eq!(
            SetupStep::SharedMemory.stage(),
            SetupStage::RootConstruction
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
