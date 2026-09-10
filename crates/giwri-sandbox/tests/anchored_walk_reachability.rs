//! The witness that this side of the dependency edge can reach the walk.
//!
//! `bind_scope` in the sandbox helper attaches a mount source it resolved as a
//! pathname, which is the check-then-use seam the descriptor-anchored walk
//! exists to close. The walk could not be used there while it lived in
//! `giwri-engine`: the crate edge runs engine → sandbox, so nothing here may
//! name an engine module, and the defect and its mechanism sat on opposite
//! sides of an arrow. Moving the walk into `giwri-threshold` is what makes the
//! hardening a composition rather than a second implementation.
//!
//! Reachability is a compile-time fact, so this target's whole job is to
//! compile. It is an integration test rather than a `#[cfg(test)]` `use` in the
//! library for two reasons: an unused import is denied under `-D warnings`, so
//! a `use` would have to construct something anyway, and `scripts/coverage.sh`
//! runs `--lib`, which leaves a witness that exists only to compile out of a
//! coverage gate it would otherwise dilute.
//!
//! Gated for the same reason every mechanism in the boundary crate is: there is
//! no non-Linux `openat`, and off Linux the module this names does not exist.
#![cfg(target_os = "linux")]

use giwri_threshold::anchored_walk::{Directory, NodeState};
use std::ffi::OsStr;
use tempfile::TempDir;

/// The mechanism the helper's scope binding will hold, held from this crate.
#[test]
fn the_sandbox_side_of_the_edge_can_hold_a_descriptor_anchored_directory() {
    let root = TempDir::new().expect("a temporary directory");
    std::fs::write(root.path().join("scope"), b"a source\n").expect("the fixture entry");

    let held = Directory::open(root.path()).expect("the anchor opens");

    assert_eq!(
        held.inspect(OsStr::new("scope"))
            .expect("the entry classifies"),
        NodeState::File,
        "what stands at the name is answered through the held descriptor"
    );
    assert_eq!(
        held.observe(OsStr::new("absent"))
            .expect("absence is an answer where the caller asked for one"),
        NodeState::Absent,
    );
    assert!(
        held.descriptor_path().starts_with("/proc/self/fd/"),
        "and the held descriptor has a spelling for something that takes a pathname"
    );
}
