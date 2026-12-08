//! The provenance envelope `invoke`, `capture`, and `publish` each record
//! their operation under.
//!
//! Mirrors `ritual_command`'s own `invocation_authority`: the principal is
//! recorded as unknown because it *is* unknown, and every execution-surface
//! command records the same shape of authority for the operations it performs
//! against the project's shared engine substrate.
//!
//! The dimensions stay independent here exactly as they do in the type. What
//! varies between a person typing `giwri capture` and an engine executing a
//! boundary Activation is the *cause* and the *executor*, never the principal
//! and never the clock: both operations are performed under the same unknown
//! principal, and one of them additionally names the Activation that asked for
//! it and the executor instance that physically performed it. So there is one
//! constructor, parameterized by those two dimensions, rather than two envelopes
//! that could disagree about the rest.

use giwri_domain::{
    ActivationId, Assurance, AuthorityContext, ClockQuality, ExecutionContinuationId,
    ExecutorInstanceId, Interface, InvocationCause, ObservationTimestamp, PrincipalRef,
    PrincipalUse, ProjectId, SelectionSource,
};

/// The authority context this invocation performs `cause` under, for `project`,
/// executed by `executor` where one applies.
///
/// `project` is the identity the caller already holds from the configuration it
/// read through the project anchor. It is passed rather than re-read: resolving
/// the manifest a second time at the construction site would re-open the seam
/// `read_anchored_project` exists to close, and two resolutions of one name can
/// disagree.
fn authority_for(
    cause: InvocationCause,
    executor: Option<ExecutorInstanceId>,
    project: ProjectId,
) -> AuthorityContext {
    AuthorityContext::new(
        ObservationTimestamp::observe(ClockQuality::Unknown),
        PrincipalUse::new(
            PrincipalRef::unknown(),
            SelectionSource::Unknown,
            Assurance::Asserted,
        ),
        cause,
        project,
    )
    .with_executor(executor)
}

/// The authority context this invocation performs a directly requested
/// operation under. No executor: a person asking for a Capture is not an
/// execution environment.
#[must_use]
pub fn invocation_authority(project: ProjectId) -> AuthorityContext {
    authority_for(
        InvocationCause::Direct {
            interface: Interface::Cli,
        },
        None,
        project,
    )
}

/// Authority context for the Capture that establishes the project state of a
/// new execution root. The cause remains distinct from both a standalone
/// Capture and the later evidence link from `GraphInstance` to Capture.
#[must_use]
pub fn instance_admission_authority(
    executor: ExecutorInstanceId,
    project: ProjectId,
) -> AuthorityContext {
    authority_for(
        InvocationCause::InstanceAdmission {
            interface: Interface::Cli,
        },
        Some(executor),
        project,
    )
}

/// The authority context one engine-side boundary Activation performs its
/// filesystem crossing under.
///
/// `docs/boundary-summon-semantics.md` §8 requires the boundary Activation as
/// the immediate workflow cause and the executor that physically performed the
/// operation. There is no Waking to name, so the cause names the Activation
/// itself together with the run identity the engine minted for it.
#[must_use]
pub fn boundary_authority(
    continuation: ExecutionContinuationId,
    activation: ActivationId,
    executor: ExecutorInstanceId,
    project: ProjectId,
) -> AuthorityContext {
    authority_for(
        InvocationCause::Boundary {
            continuation,
            activation,
        },
        Some(executor),
        project,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> ProjectId {
        ProjectId::generate()
    }

    #[test]
    fn the_recorded_authority_is_an_unknown_direct_cli_invocation() {
        let project = project();
        let authority = invocation_authority(project);
        assert_eq!(
            authority.project(),
            project,
            "the operation is attributed to the project it was performed for"
        );
        assert_eq!(authority.message(), None);
        assert!(format!("{authority:?}").contains("Cli"));
        assert!(
            authority.executor().is_none(),
            "a directly requested operation names no execution environment"
        );
    }

    #[test]
    fn instance_admission_is_not_mislabeled_as_a_direct_capture() {
        let project = project();
        let executor = ExecutorInstanceId::generate();
        let authority = instance_admission_authority(executor, project);
        assert_eq!(authority.project(), project);
        assert_eq!(authority.executor(), Some(executor));
        assert!(matches!(
            authority.invocation(),
            InvocationCause::InstanceAdmission {
                interface: Interface::Cli
            }
        ));
        assert_eq!(
            authority.principal(),
            invocation_authority(project).principal()
        );
    }

    /// A boundary Activation records the Activation as the cause and the
    /// executor that performed it, while the principal and its evidence stay
    /// exactly what a direct invocation would have recorded.
    #[test]
    fn a_boundary_activation_names_its_cause_and_its_executor() {
        let continuation = ExecutionContinuationId::generate();
        let activation = ActivationId::generate();
        let executor = ExecutorInstanceId::generate();
        let project = project();
        let authority = boundary_authority(continuation, activation, executor, project);
        assert_eq!(authority.project(), project);

        assert_eq!(
            authority.invocation(),
            &InvocationCause::Boundary {
                continuation,
                activation,
            }
        );
        assert_eq!(authority.executor(), Some(executor));
        assert_eq!(
            authority.principal(),
            invocation_authority(project).principal(),
            "the cause changes; whose authority is exercised does not"
        );
        assert_eq!(authority.message(), None);
    }
}
