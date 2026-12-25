//! What a command Summon's `identity` declaration gives its payload, from the
//! authored text to the running process. The full list of what each identity may
//! and may not do is `giwri-sandbox`'s `tests/kernel_isolation.rs`; this holds
//! that a Summon which declares nothing never gets the root identity's half.
#![cfg(target_os = "linux")]

mod support;

use giwri_domain::Disposition;
use giwri_engine::{CopyMechanism, MaterializationCache};
use support::{busybox, run, sandbox};

#[test]
fn only_a_summon_that_declares_root_gets_its_uid_and_its_authority() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(sandbox) = sandbox(scratch.path()) else {
        return;
    };
    let Some(busybox) = busybox() else {
        return;
    };
    let project = scratch.path().join("project");
    let cache = MaterializationCache::with_mechanism(&project, CopyMechanism::Copying);
    std::fs::create_dir_all(cache.engine_root()).unwrap();

    let enter_root = "/bin/busybox chroot / /bin/busybox true";
    let ordinary = format!("set -e; test \"$(/bin/busybox id -u)\" = 1000; ! {enter_root}");
    let root = format!("set -e; test \"$(/bin/busybox id -u)\" = 0; {enter_root}");
    for (declared, holds, fails) in [
        ("", &ordinary, &root),
        ("identity = \"root\"", &root, &ordinary),
    ] {
        for (script, expected) in [
            (holds, Disposition::Resolved),
            (fails, Disposition::ExecutionFailed),
        ] {
            let (disposition, _) = run(
                &sandbox,
                &cache,
                scratch.path().join("attempts"),
                &busybox,
                declared,
                script,
            );
            assert_eq!(disposition, expected, "'{declared}' ran: {script}");
        }
    }
}
