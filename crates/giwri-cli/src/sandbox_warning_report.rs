//! Surfaces [`giwri_sandbox::ShadowedHelper`] as this CLI's own warning
//! shapes.
//!
//! `giwri-sandbox` resolves which helper an invocation runs, and notices
//! when the packaged helper it chose sat in front of a development build
//! that would otherwise have resolved — a trap for a contributor who
//! rebuilds the helper and runs the engine from the build tree without
//! reinstalling the package. That crate reports the fact as data; this
//! module is the one place that turns it into the two shapes this binary
//! reports: a `warning:` line on stderr, and a [`MachineWarning`] in the
//! `--json`/`--events` envelope's `warnings` array, exactly as
//! [`crate::capture_warning_report`] does for a useless Capture narrowing.

use crate::error_code::{SANDBOX_HELPER_SHADOWED_CODE, SANDBOX_HELPER_UNCONFINED_CODE};
use giwri_protocol::MachineWarning;
use giwri_sandbox::{HELPER_PATH_VARIABLE, HelperOrigin, ShadowedHelper};

/// The machine warning for one shadowed development helper.
#[must_use]
pub fn shadowed_helper_warning(shadow: &ShadowedHelper) -> MachineWarning {
    MachineWarning::new(
        SANDBOX_HELPER_SHADOWED_CODE,
        shadow.packaged().display().to_string(),
        format!(
            "the packaged sandbox helper at {} ran; a development build at {} was shadowed and \
             did not. Set {HELPER_PATH_VARIABLE} to run the development build instead, or \
             refresh the packaged helper to pick up your changes",
            shadow.packaged().display(),
            shadow.development().display()
        ),
    )
}

/// The machine warning for a selected helper the host will not confine.
///
/// An override or a development build is the operator's explicit choice, so it
/// is used rather than refused — but it carries no kernel-enforced isolation
/// guarantee the way the packaged helper does, and that is stated where a
/// machine consumer can see it. A packaged helper that fails the same check is
/// a tamper indicator and is refused elsewhere rather than warned about.
#[must_use]
pub fn unconfined_helper_warning(origin: HelperOrigin, path: &str, reason: &str) -> MachineWarning {
    MachineWarning::new(
        SANDBOX_HELPER_UNCONFINED_CODE,
        path.to_owned(),
        format!(
            "the {origin} sandbox helper at {path} is not one this host will confine ({reason}); \
             it is used as an explicit choice, but the payload's isolation is not kernel-enforced \
             the way a packaged, root-owned helper's is"
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shadowed_helper_becomes_a_coded_located_machine_warning() {
        let shadow = ShadowedHelper::new(
            "/usr/lib/giwri/giwri-sandbox-helper",
            "/build/target/debug/giwri-sandbox-helper",
        );
        let warning = shadowed_helper_warning(&shadow);
        assert_eq!(warning.code, "sandbox_helper_shadowed");
        assert_eq!(warning.location, "/usr/lib/giwri/giwri-sandbox-helper");
        assert!(
            warning
                .message
                .contains("/usr/lib/giwri/giwri-sandbox-helper")
        );
        assert!(
            warning
                .message
                .contains("/build/target/debug/giwri-sandbox-helper")
        );
        assert!(warning.message.contains("GIWRI_SANDBOX_HELPER"));
        assert!(warning.message.contains("refresh the packaged helper"));
    }
}
