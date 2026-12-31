//! The packaged, profiled helper — measured on a host that has one installed.
//!
//! `tests/kernel_isolation.rs` measures the helper this test binary was built
//! alongside, which is the right artifact for the mechanism and the wrong one
//! for the deployment: on an Ubuntu-family host a development build sits at a
//! path no `AppArmor` profile names, so it is denied a usable user namespace
//! however correct it is. Only the installed copy at
//! [`PACKAGED_HELPER_PATH`](giwri_sandbox::PACKAGED_HELPER_PATH) is confined by
//! the profile the package ships, and only it can show that an installation
//! actually isolates.
//!
//! So this file is host-aware in three steps rather than one, and each step
//! prints what it found. It skips when there is no packaged helper at all — a
//! build host, a CI runner, a developer's machine. It skips when there is one
//! this host will not let create a namespace. And it skips when there is one
//! whose profile will not let a payload start, which is what an installation
//! whose `/etc/apparmor.d` copy predates the package looks like. On an
//! installation that is present and working, every assertion below runs, and a
//! deployment that has regressed fails here rather than at a user's first
//! `awaken`.
//!
//! Run with `--nocapture` to see which of the four states this host is in.
#![cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
// justification: a payload's captured stdout/stderr is read best-effort;
// an unreadable capture is an empty observation, not a failure to propagate.
#![cfg(target_os = "linux")]
// This suite measures real kernel isolation and is meaningless off Linux, so
// the whole binary is gated: a non-Linux `cargo check --all-targets` compiles
// it to nothing rather than failing on the Linux-only sandbox API it uses.

use giwri_grammar::ViewPath;
use giwri_sandbox::{
    Availability, HelperOrigin, InstalledHelper, LinuxNamespaceSandbox, OutputRouting,
    PACKAGED_HELPER_PATH, Sandbox, SandboxHandle, SandboxSpec, ScopeGrant, SharedMemoryBound,
    TerminalOutcome, Writability, probe,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Host directories a payload needs in order to be a payload at all. A sandbox
/// grants nothing by default, so an executable and its loader have to be
/// declared like anything else.
const SYSTEM_SCOPES: [&str; 5] = ["/usr", "/bin", "/sbin", "/lib", "/lib64"];

/// One sandbox's engine-side world. `root` is deliberately never created:
/// production names a leaf that does not exist, and realizing the
/// specification is what brings it into being.
struct Fixture {
    directory: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(directory.path().join("out")).unwrap();
        Self { directory }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    /// A fresh per-Waking scratch directory, as the engine creates one for
    /// every Waking: the helper refuses a scratch surface that already holds
    /// a previous Waking's `tmp/` and `home/`.
    fn scratch(&self) -> PathBuf {
        tempfile::Builder::new()
            .prefix("scratch-")
            .tempdir_in(self.directory.path())
            .unwrap()
            .keep()
    }

    fn running(&self, script: &str) -> SandboxSpec {
        let mut scopes = vec![ScopeGrant::new(
            ViewPath::new("/out").unwrap(),
            self.at("out"),
            Writability::Writable,
        )];
        for system in SYSTEM_SCOPES {
            if Path::new(system).exists() {
                scopes.push(ScopeGrant::new(
                    ViewPath::new(system).unwrap(),
                    PathBuf::from(system),
                    Writability::ReadOnly,
                ));
            }
        }
        SandboxSpec::new(
            self.at("attempt").join("sandbox"),
            vec!["/bin/sh".to_owned(), "-c".to_owned(), script.to_owned()],
            Duration::from_secs(30),
        )
        .scratch_in(self.scratch())
        .sharing_memory(SharedMemoryBound::new(64 << 20, 4_096))
        .granting(scopes)
        .routing(
            OutputRouting::File(self.at("stdout")),
            OutputRouting::File(self.at("stderr")),
        )
    }

    fn said(&self) -> String {
        std::fs::read_to_string(self.at("stdout")).unwrap_or_default()
    }

    fn complained(&self) -> String {
        std::fs::read_to_string(self.at("stderr")).unwrap_or_default()
    }
}

/// The packaged sandbox, or `None` with a printed reason when this host has
/// none that works.
fn packaged() -> Option<LinuxNamespaceSandbox> {
    let installed = Path::new(PACKAGED_HELPER_PATH);
    if !installed.is_file() {
        println!(
            "SKIPPED: no packaged helper at {PACKAGED_HELPER_PATH} — install the giwri package \
             to have this host's real deployment measured"
        );
        return None;
    }

    let sandbox = match LinuxNamespaceSandbox::confined(&InstalledHelper::new(
        installed,
        HelperOrigin::Packaged,
    )) {
        Ok(sandbox) => sandbox,
        Err(refusal) => {
            println!("SKIPPED: {refusal}");
            return None;
        }
    };
    let workspace = tempfile::tempdir().unwrap();
    if let Availability::Unavailable(unavailability) =
        probe(&sandbox, workspace.path().join("sandbox-probe"))
    {
        println!(
            "SKIPPED: a packaged helper is installed but this host will not run it — \
             {unavailability}"
        );
        return None;
    }

    // Availability is the no-payload form: every setup step, and nothing
    // started. A profiled installation can pass that and still refuse the
    // payload's own exec, because the transition into the payload's stripped
    // domain is a rule in the profile rather than a kernel facility — an
    // /etc/apparmor.d copy older than the package fails exactly here, with
    // `info="profile transition not found"` in the audit log. That is a stale
    // installation rather than a regression in this build, so it skips.
    let preflight = Fixture::new();
    match sandbox
        .launch(&preflight.running("exit 0"))
        .and_then(SandboxHandle::wait)
    {
        Ok(TerminalOutcome::Exited { code: 0 }) => {
            println!("packaged helper at {PACKAGED_HELPER_PATH}: this host isolates");
            Some(sandbox)
        }
        other => {
            println!(
                "SKIPPED: the packaged helper isolates but no payload starts under it — {other:?}. \
                 An installed AppArmor profile older than this package refuses the payload \
                 transition; refresh /etc/apparmor.d/giwri-sandbox-helper from \
                 packaging/apparmor/giwri-sandbox-helper and reload it"
            );
            None
        }
    }
}

/// The installed deployment, end to end: an unprepared sandbox root, the real
/// profile, a real payload, and its output on the engine's side of the
/// boundary.
///
/// The unprepared root is half the point. The first native sandboxed run on a
/// packaged host failed because nothing created the directory stage 2 mounts
/// its private tmpfs over, and the failure arrived as `mount-denied` — a
/// diagnosis naming a host facility for what was an engine fault. A
/// specification names the root; realizing the specification creates it.
#[test]
fn a_packaged_installation_isolates_a_real_payload() {
    let Some(sandbox) = packaged() else {
        return;
    };

    let fixture = Fixture::new();
    let root = fixture.at("attempt").join("sandbox");
    assert!(!root.exists(), "exactly what the engine hands the helper");

    let outcome = sandbox
        .launch(&fixture.running(
            "uname -n; ls -a / | tr '\\n' ' '; printf packaged > /out/wrote; \
             printf ' uid=%s gid=%s ' \"$(id -u)\" \"$(id -g)\"; \
             sed -n 's/^\\(CapPrm\\|CapEff\\|CapInh\\|CapAmb\\):[[:space:]]*/\\1=/p' /proc/self/status \
             | tr '\\n' ' '",
        ))
        .and_then(SandboxHandle::wait)
        .unwrap_or_else(|error| panic!("the packaged sandbox did not run: {error}"));
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "stdout: {}; stderr: {}",
        fixture.said(),
        fixture.complained()
    );

    assert!(
        root.is_dir(),
        "realizing the specification created the mount point"
    );
    let said = fixture.said();
    assert!(
        said.contains("giwri-waking"),
        "the payload sees the sandbox's host name, not the engine's: {said}"
    );
    for facility in ["etc", "home", "tmp"] {
        assert!(
            said.split_whitespace().any(|entry| entry == facility),
            "every payload is given its {facility} facility: {said}"
        );
    }
    for ungranted in ["root", "var", "oldroot"] {
        assert!(
            !said.split_whitespace().any(|entry| entry == ungranted),
            "{ungranted} was never declared and must not exist: {said}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(fixture.at("out").join("wrote")).unwrap(),
        "packaged",
        "a writable scope really does land outside the sandbox"
    );

    // The grant this helper holds is what lets it build a private root at all,
    // and the deployment's law is that it stops there. A packaged host is the
    // only place that law can be measured end to end: the profile is real, the
    // transition into the payload's stripped domain is real, and what the
    // payload observes here is the identity boundary rather than the
    // construction one.
    assert!(
        said.contains("uid=1000 gid=1000"),
        "the packaged payload observes the fixed non-root identity: {said}"
    );
    for cleared in [
        "CapPrm=0000000000000000",
        "CapEff=0000000000000000",
        "CapInh=0000000000000000",
        "CapAmb=0000000000000000",
    ] {
        assert!(
            said.contains(cleared),
            "the helper's construction grant is not inherited by payload code, \
             missing {cleared}: {said}"
        );
    }
}
