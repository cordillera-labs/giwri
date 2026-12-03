//! A shipped example's Ritual, re-pointed at the local bootstrap Runtime.
//!
//! The loop examples name a `busybox` image because their payloads are shell
//! and a sandboxed Waking sees only the userspace its Runtime supplies. A
//! hermetic test may not pull an image, and what these tests pin is the
//! engine's loop and admission law, not the Runtime's. So they run the same
//! graph with the image source removed, unsandboxed, the way
//! `boundary_summon_execution.rs` runs the boundary example.

/// The one declaration every loop example ships its Runtime with.
const SHIPPED_SOURCE: &str = "source = { oci = \"docker.io/library/busybox:latest\" }\n";

/// `shipped` with its image source removed, so the `busybox` Runtime is the
/// bootstrap one.
///
/// # Panics
///
/// Panics when the shipped Ritual does not declare that source exactly once,
/// so a change to the example's Runtime cannot leave these tests running
/// something other than what they say.
pub fn on_the_local_runtime(shipped: &str) -> String {
    assert_eq!(
        shipped.matches(SHIPPED_SOURCE).count(),
        1,
        "the shipped example declares its busybox source exactly once"
    );
    shipped.replace(SHIPPED_SOURCE, "")
}
