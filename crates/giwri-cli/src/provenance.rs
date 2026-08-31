//! The provenance envelope `awaken`, `capture`, and `publish` each record
//! their operation under.
//!
//! Mirrors `ritual_command`'s own `invocation_authority`: the principal is
//! recorded as unknown because it *is* unknown, and every execution-surface
//! command records the same shape of authority for the operations it performs
//! against the project's shared engine substrate.

use giwri_core::{
    Assurance, AuthorityContext, ClockQuality, Interface, InvocationCause, ObservationTimestamp,
    PrincipalRef, PrincipalUse, SelectionSource,
};

/// The authority context this invocation performs its operation under.
#[must_use]
pub fn invocation_authority() -> AuthorityContext {
    AuthorityContext::new(
        ObservationTimestamp::observe(ClockQuality::Unknown),
        PrincipalUse::new(
            PrincipalRef::unknown(),
            SelectionSource::Unknown,
            Assurance::Asserted,
        ),
        InvocationCause::Direct {
            interface: Interface::Cli,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recorded_authority_is_an_unknown_direct_cli_invocation() {
        let authority = invocation_authority();
        assert_eq!(authority.message(), None);
        assert!(format!("{authority:?}").contains("Cli"));
    }
}
