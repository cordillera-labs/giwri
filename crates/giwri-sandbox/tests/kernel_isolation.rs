//! The ten S11 pass criteria, measured against a real kernel.
//!
//! # These tests are host-aware, and that is not the same as optional
//!
//! Kernel behaviour cannot be asserted on a host that refuses to create the
//! kernel objects. On an Ubuntu-family host with
//! `kernel.apparmor_restrict_unprivileged_userns=1` — the distribution default
//! — `unshare(CLONE_NEWUSER)` succeeds, `AppArmor` transitions the caller into a
//! profile that denies every capability, and the identity-map write then fails
//! with `EPERM`. Nothing downstream of that can be exercised.
//!
//! So the criteria that need a kernel ask [`probe`] first and skip with a
//! printed reason when the host refuses. What keeps that from being a suite
//! that passes by never running anything is
//! [`criterion_2_availability_is_established_by_launching_a_real_sandbox`],
//! which always runs, always asserts, and on a refusing host asserts the
//! precise fail-closed classification and diagnosis. A host is therefore either
//! proving the mechanism or proving the refusal; there is no third state in
//! which this file is silent.
//!
//! Run with `--nocapture` to see which criteria skipped and why.

#![cfg(target_os = "linux")]
// justification: this file measures host state with best-effort reads — the
// contents of /proc, /etc, and a payload's captured stdout/stderr — where a
// missing or unreadable file is a valid empty observation rather than a
// failure to propagate. The swallow is the measurement contract here.
#![cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
// This suite measures real kernel isolation and is meaningless off Linux, so
// the whole binary is gated: a non-Linux `cargo check --all-targets` compiles
// it to nothing rather than failing on the Linux-only sandbox API it uses.

use giwri_grammar::{NameService, StreamName, ViewPath};
use giwri_sandbox::{
    Availability, CaptureEndpoint, CaptureMode, CaptureRouting, CapturedBytes, DeliveredSecret,
    InputRouting, LinuxNamespaceSandbox, NetworkAuthority, OutputRouting, PACKAGED_HELPER_PATH,
    ResourceCeiling, RuntimeProjection, Sandbox, SandboxError, SandboxHandle, SandboxKind,
    SandboxSpec, ScopeGrant, SecretDelivery, SetupStage, SetupStep, SurfaceBound, TerminalOutcome,
    UnavailableReason, Writability, probe,
};
use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

// The store-shaped realization M2.3 §8 is measured over, shared with
// `tests/network_conformance.rs` because it is a physical construction that
// has to match Nix's shape in both suites or neither measurement means
// anything. Declared with `#[path]` because an integration test is its own
// crate root and `tests/support/` is not a test binary of its own.
#[path = "support/store_realization.rs"]
mod store_realization;

use store_realization::{
    C_LIBRARY_MEMBER, StoreClosure, dynamic_dependencies, member_at, reproduce,
};

/// The helper this test binary was built alongside, which is the artifact under
/// test.
const BUILT_HELPER: &str = env!("CARGO_BIN_EXE_giwri-sandbox-helper");

/// The artifact under test, at a path that can actually run it.
///
/// `AppArmor` attaches profiles by executable path, and the profile granting
/// this helper the capabilities it needs inside its own user namespace names
/// [`PACKAGED_HELPER_PATH`] exactly. A helper in `target/debug` is one no
/// profile can confine, so on a host with
/// `kernel.apparmor_restrict_unprivileged_userns=1` — Ubuntu 24.04 and later —
/// every criterion below skips, and the whole suite becomes a measurement only
/// CI performs. That is not hypothetical: a process-group call added to the
/// stage-2 re-exec, which cannot succeed inside a fresh PID namespace, passed
/// every local gate and failed CI on 2026-09-08.
///
/// So when an installed helper is *byte-identical* to the one this binary was
/// built beside, the installed path is probed instead. Nothing is substituted
/// by doing so: identical bytes are the same artifact, and only where it sits
/// differs. An installed copy that differs is a stale artifact rather than this
/// one, and is refused with a line saying how to refresh it — a wrong answer
/// from the wrong binary would be worse than the skip it replaces.
///
/// `scripts/install-dev-helper.sh` is what makes the comparison succeed.
fn helper() -> &'static str {
    static RESOLVED: OnceLock<&'static str> = OnceLock::new();
    RESOLVED.get_or_init(|| {
        let Ok(built) = std::fs::read(BUILT_HELPER) else {
            return BUILT_HELPER;
        };
        match std::fs::read(PACKAGED_HELPER_PATH) {
            Ok(installed) if installed == built => PACKAGED_HELPER_PATH,
            // Present and different. Say so once: this is the case a developer
            // can fix, and the bare skip that follows would not tell them how.
            Ok(_) => {
                println!(
                    "NOTE {PACKAGED_HELPER_PATH} is not this build's helper, so the profile that \
                     would let these criteria run does not attach to what is under test. Run \
                     scripts/install-dev-helper.sh to refresh it."
                );
                BUILT_HELPER
            }
            Err(_) => BUILT_HELPER,
        }
    })
}

/// Host directories a payload needs in order to be a payload at all. A sandbox
/// grants nothing by default, so an executable and its loader have to be
/// declared like anything else.
const SYSTEM_SCOPES: [&str; 5] = ["/usr", "/bin", "/sbin", "/lib", "/lib64"];

fn sandbox() -> LinuxNamespaceSandbox {
    LinuxNamespaceSandbox::unconfined_at(helper())
}

/// The one probe this test binary performs, on the real helper.
fn availability() -> &'static Availability {
    static PROBED: OnceLock<Availability> = OnceLock::new();
    PROBED.get_or_init(|| {
        // Cargo's own per-target scratch, rather than a `TempDir` held in a
        // `static`: a static is never dropped, so such a directory outlives
        // every run of this binary and accumulates one more in the system
        // temporary directory each time. This one lives under `target`, is
        // reused rather than multiplied, and `cargo clean` disposes of it.
        let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("probe-root");
        std::fs::create_dir_all(&root).expect("cargo's target scratch is writable");
        // The same shape the engine hands a probe: a leaf beneath a workspace
        // that nothing has created yet.
        let leaf = root.join("sandbox-probe");
        drop(std::fs::remove_dir_all(&leaf));
        probe(&sandbox(), leaf)
    })
}

/// The sandbox to measure a criterion against, or `None` with a printed reason
/// when this host will not create one.
/// Whether a host that cannot sandbox is a failure here rather than a skip.
///
/// The skips below are early returns, so `cargo test` counts them as passes: a
/// suite that has silently stopped measuring anything is indistinguishable, in
/// a log, from one measuring everything. That is not hypothetical — these
/// criteria skipped on every development machine for as long as they have
/// existed, and the first anyone knew that CI was really running them was a
/// failure, not a pass.
///
/// So a host that is *supposed* to sandbox says so, by setting
/// `GIWRI_REQUIRE_SANDBOX`. Where it is set, an unavailable sandbox fails the
/// run and names what refused; where it is not, the skip stands, because a
/// contributor's machine legitimately may not sandbox and a test suite that
/// refuses to run at all there would just be turned off.
fn sandbox_is_required() -> bool {
    std::env::var_os("GIWRI_REQUIRE_SANDBOX").is_some_and(|value| value != "0")
}

fn kernel_sandbox(criterion: &str) -> Option<LinuxNamespaceSandbox> {
    match availability() {
        Availability::Available => Some(sandbox()),
        Availability::Unavailable(unavailability) => {
            assert!(
                !sandbox_is_required(),
                "GIWRI_REQUIRE_SANDBOX is set, so {criterion} may not be skipped: this host \
                 provides no sandbox to measure — {unavailability}"
            );
            println!(
                "SKIPPED {criterion}: this host provides no sandbox to measure — {unavailability}"
            );
            None
        }
    }
}

/// One sandbox's engine-side world: where its root is mounted, what it may
/// read, what it may write, and where its output lands.
struct Fixture {
    directory: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        // `root` is deliberately *not* created here. Production never creates
        // it either — the engine names `<attempt>/sandbox` and the probe names
        // `<workspace>/sandbox-probe`, both leaves that do not exist — and a
        // fixture that pre-created it hid a mount over a missing mount point
        // from every criterion below until the first native run found it.
        std::fs::create_dir_all(directory.path().join("in")).unwrap();
        std::fs::create_dir_all(directory.path().join("out")).unwrap();
        std::fs::write(directory.path().join("in").join("input.txt"), b"declared\n").unwrap();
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

    /// A specification that runs `script` under `/bin/sh`, with the host's
    /// system directories bound read-only, `/in` read-only, and `/out`
    /// writable.
    fn running(&self, script: &str) -> SandboxSpec {
        let mut scopes = vec![
            ScopeGrant::new(
                ViewPath::new("/in").unwrap(),
                self.at("in"),
                Writability::ReadOnly,
            ),
            ScopeGrant::new(
                ViewPath::new("/out").unwrap(),
                self.at("out"),
                Writability::Writable,
            ),
        ];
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
            self.at("root"),
            vec!["/bin/sh".to_owned(), "-c".to_owned(), script.to_owned()],
            Duration::from_secs(30),
        )
        .scratch_in(self.scratch())
        .sharing_memory(SurfaceBound::new(64 << 20, 4_096))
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

fn run(sandbox: &LinuxNamespaceSandbox, spec: &SandboxSpec) -> TerminalOutcome {
    sandbox
        .launch(spec)
        .and_then(SandboxHandle::wait)
        .unwrap_or_else(|error| panic!("the sandbox did not run: {error}"))
}

// ---------------------------------------------------------------------------
// Criterion 1 — no `unsafe` in GIWRI-authored code
// ---------------------------------------------------------------------------

/// A property of the source and the toolchain rather than of the host, so it is
/// asserted everywhere. `unsafe_code = "forbid"` already makes a violation a
/// compile error; this states the fact the spike's first criterion is about
/// without relying on somebody reading the workspace manifest.
#[test]
fn criterion_1_the_composition_reaches_the_kernel_without_unsafe() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut occurrences = Vec::new();
    let mut pending = vec![source.clone()];
    let mut files = 0_usize;
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            files += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            for (number, line) in text.lines().enumerate() {
                if ["unsafe {", "unsafe fn", "unsafe impl", "unsafe trait"]
                    .iter()
                    .any(|shape| line.contains(shape))
                {
                    occurrences.push(format!("{}:{}", path.display(), number + 1));
                }
            }
        }
    }
    assert!(files >= 8, "the crate's sources were actually scanned");
    assert!(
        occurrences.is_empty(),
        "the sandbox composition uses no unsafe: {occurrences:?}"
    );
}

// ---------------------------------------------------------------------------
// Criterion 2 — unprivileged operation, and the classification when there is none
// ---------------------------------------------------------------------------

/// Always runs, and always asserts. This is what makes the skips above
/// honest: on a capable host it establishes that the mechanism works
/// unprivileged, and on a refusing host it establishes that the refusal is
/// diagnosed as the exact host facility at fault, with the remedy attached.
#[test]
fn criterion_2_availability_is_established_by_launching_a_real_sandbox() {
    match availability() {
        Availability::Available => {
            assert!(availability().is_available());
            println!("criterion 2: this host provides unprivileged kernel-enforced isolation");
        }
        Availability::Unavailable(unavailability) => {
            assert!(
                matches!(
                    unavailability.reason(),
                    UnavailableReason::UsernsDenied
                        | UnavailableReason::MountDenied
                        | UnavailableReason::LandlockUnavailable
                ),
                "a refusing host must name the facility at fault, not merely fail: {unavailability}"
            );
            assert!(
                !unavailability.diagnosis().is_empty(),
                "the observed failure is retained beside its classification"
            );
            assert!(
                !unavailability.guidance().is_empty(),
                "a diagnosis without a remedy is an error message, not a diagnosis"
            );
            if unavailability.reason() == UnavailableReason::UsernsDenied {
                assert!(
                    unavailability
                        .guidance()
                        .contains("apparmor_restrict_unprivileged_userns"),
                    "the userns remedy must name the mechanism, since the syscall itself \
                     succeeds and only the identity-map write fails"
                );
            }
            println!("criterion 2: fail-closed — {unavailability}");
        }
    }
}

/// The governing law, asserted rather than trusted: nothing in this crate turns
/// an unavailable host into a running Waking. The unsandboxed implementation
/// exists, but reaching it is a construction, and it says what it is.
#[test]
fn criterion_2_unavailability_is_refusal_rather_than_degradation() {
    let fixture = Fixture::new();
    let absent = LinuxNamespaceSandbox::unconfined_at(fixture.at("no-helper-installed"));
    let error = absent
        .launch(&fixture.running("true"))
        .expect_err("there is no helper");
    assert_eq!(
        error
            .unavailability()
            .map(giwri_sandbox::Unavailability::reason),
        Some(UnavailableReason::HelperMissing),
        "an engine that cannot isolate learns that, and learns nothing that looks like a Waking"
    );
    assert_eq!(sandbox().kind(), SandboxKind::LinuxNamespaces);
    assert!(sandbox().kind().is_kernel_enforced());
    assert!(!SandboxKind::Unsandboxed.is_kernel_enforced());
}

// ---------------------------------------------------------------------------
// Criterion 3 — the payload sees only its execution view
// ---------------------------------------------------------------------------

#[test]
fn criterion_3_the_payload_sees_only_its_execution_view() {
    let Some(sandbox) = kernel_sandbox("criterion 3") else {
        return;
    };
    let fixture = Fixture::new();
    assert!(
        !fixture.at("root").exists(),
        "the sandbox root is a leaf nothing has created, as in production"
    );
    let outcome = run(&sandbox, &fixture.running("ls -a / | tr '\\n' ' '"));
    assert!(
        fixture.at("root").is_dir(),
        "and realizing the specification is what brought it into being"
    );
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "stderr: {}",
        fixture.complained()
    );

    let listing = fixture.said();
    let root: Vec<&str> = listing.split_whitespace().collect();
    // `etc` and `home` are GIWRI's own: the home facility and the minimal
    // `/etc` a realization without one is given.
    for granted in ["in", "out", "proc", "tmp", "dev", "usr", "etc", "home"] {
        assert!(root.contains(&granted), "{granted} was declared: {root:?}");
    }
    for ungranted in [
        "root",
        "var",
        "boot",
        "sys",
        "run",
        "oldroot",
        giwri_sandbox::SCRATCH_STAGING,
    ] {
        assert!(
            !root.contains(&ungranted),
            "{ungranted} was never declared and must not exist: {root:?}"
        );
    }

    // The engine-private directory this very test's fixture lives in is the
    // case that matters most: the sandbox's own root is mounted from it, and
    // the payload can reach neither it nor its siblings.
    let engine_private = fixture.at("in").display().to_string();
    let outcome = run(
        &sandbox,
        &fixture.running(&format!("ls {engine_private} 2>&1 || echo UNREACHABLE")),
    );
    assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });
    assert!(
        fixture.said().contains("UNREACHABLE"),
        "engine-private storage is absent from the payload's mount namespace: {}",
        fixture.said()
    );
}

// ---------------------------------------------------------------------------
// Criterion 3a — the ephemeral secret facility (M2.1 R6)
// ---------------------------------------------------------------------------

/// `docs/runtime-environment-and-secret-semantics.md` §8.0's sandboxed
/// placement, measured rather than asserted: the file is on the sandbox's own
/// private `tmpfs`, its directory is owner-only and the file owner-read/write,
/// it is outside every declared scope, and nothing of it exists on the host —
/// so there is no cleanup step that could fail to run.
#[test]
fn the_ephemeral_secret_facility_is_private_owner_only_and_leaves_no_host_residue() {
    let Some(sandbox) = kernel_sandbox("secret facility") else {
        return;
    };
    let fixture = Fixture::new();
    let facility = ViewPath::new("/run/giwri-secrets").unwrap();
    let spec = fixture
        .running(
            "printf '%s|%s|%s|%s|%s|%s' \
             \"$(cat /run/giwri-secrets/github-token)\" \
             \"$API_KEY\" \
             \"$(stat -c %a /run/giwri-secrets)\" \
             \"$(stat -c %a /run/giwri-secrets/github-token)\" \
             \"$(stat -c %u /run/giwri-secrets)\" \
             \"$(stat -c %u /run/giwri-secrets/github-token)\"",
        )
        .delivering(
            SecretDelivery::none()
                .into_facility(
                    facility,
                    BTreeMap::from([(
                        "github-token".to_owned(),
                        DeliveredSecret::new("ghp_measured"),
                    )]),
                )
                .telling(BTreeMap::from([(
                    "API_KEY".to_owned(),
                    DeliveredSecret::new("sk_measured"),
                )])),
        );

    let outcome = run(&sandbox, &spec);
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "stderr: {}",
        fixture.complained()
    );
    assert_eq!(
        fixture.said(),
        "ghp_measured|sk_measured|700|600|1000|1000",
        "the payload receives both adapters, at exactly §8.0's permissions"
    );

    // The two structural halves of §8.0: nothing reached the host, and nothing
    // reached a declared scope — so neither the alias walk nor harvest could
    // ever see it, without a filter existing to exclude it.
    assert!(
        !fixture.at("root").join("run").exists(),
        "the facility was mounted inside the namespace and left nothing behind"
    );
    let outcome = run(
        &sandbox,
        &fixture.running("ls /out /in | tr '\\n' ' '; echo; ls /run/giwri-secrets"),
    );
    assert_eq!(outcome, TerminalOutcome::Exited { code: 2 });
    assert!(
        !fixture.said().contains("giwri-secrets"),
        "a Waking that delivers nothing has no facility at all: {}",
        fixture.said()
    );
}

/// The construction user is deliberately not the payload user. This specimen
/// is kernel-backed: it records the credential and capability state the
/// command actually receives, verifies that the owner-only secret remains
/// readable, and proves a writable scope maps back to the invoking host owner.
#[test]
fn payload_starts_as_the_fixed_non_root_identity_without_construction_capabilities() {
    let Some(sandbox) = kernel_sandbox("payload identity") else {
        return;
    };
    let fixture = Fixture::new();
    let facility = ViewPath::new("/run/giwri-secrets").unwrap();
    let spec = fixture
        .running(
            "printf 'uid=%s gid=%s groups=%s secret=%s:%s ' \"$(id -u)\" \"$(id -g)\" \"$(id -G)\" \
             \"$(stat -c %u /run/giwri-secrets)\" \"$(stat -c %u /run/giwri-secrets/token)\"; \
             sed -n 's/^\\(CapPrm\\|CapEff\\|CapInh\\|CapAmb\\|CapBnd\\):[[:space:]]*/\\1=/p' /proc/self/status; \
             cat /run/giwri-secrets/token; echo written > /out/identity-output",
        )
        .delivering(SecretDelivery::none().into_facility(
            facility,
            BTreeMap::from([("token".to_owned(), DeliveredSecret::new("owner-only"))]),
        ));

    assert_eq!(run(&sandbox, &spec), TerminalOutcome::Exited { code: 0 });
    let said = fixture.said();
    assert!(said.contains("uid=1000 gid=1000"), "{said}");
    assert!(
        said.contains("secret=1000:1000"),
        "the secret remains owner-readable: {said}"
    );
    let groups = said
        .split(" groups=")
        .nth(1)
        .and_then(|tail| tail.split(" secret=").next())
        .expect("the specimen printed its supplementary groups");
    assert!(
        groups
            .split_whitespace()
            .all(|group| group == "1000" || group == "65534"),
        "only the fixed primary group or unmapped overflow residue is visible: {said}"
    );
    for capability in [
        "CapPrm=0000000000000000",
        "CapEff=0000000000000000",
        "CapInh=0000000000000000",
        "CapAmb=0000000000000000",
        "CapBnd=0000000000000000",
    ] {
        assert!(said.contains(capability), "missing {capability}: {said}");
    }
    assert!(
        said.contains("owner-only"),
        "the 0700/0600 secret remains owner-readable: {said}"
    );
    let metadata = std::fs::metadata(fixture.at("out").join("identity-output")).unwrap();
    let host_owner = std::fs::metadata(fixture.at("out")).unwrap();
    assert_eq!(metadata.uid(), host_owner.uid());
    assert_eq!(metadata.gid(), host_owner.gid());
}

#[test]
fn an_explicit_root_identity_is_uid_zero_inside_its_user_namespace() {
    let Some(sandbox) = kernel_sandbox("explicit namespace root") else {
        return;
    };
    let fixture = Fixture::new();
    let spec = fixture
        .running(
            "printf 'uid=%s gid=%s name=%s ' \"$(id -u)\" \"$(id -g)\" \"$(id -un)\"; \
             sed -n 's/^CapEff:[[:space:]]*/CapEff=/p' /proc/self/status; \
             if echo escaped > /in/input.txt 2>/dev/null; then exit 9; fi; \
             echo root-namespace > /out/root-proof",
        )
        .identifying_payload_as(giwri_grammar::PayloadIdentity::Root);

    assert_eq!(run(&sandbox, &spec), TerminalOutcome::Exited { code: 0 });
    let said = fixture.said();
    assert!(said.contains("uid=0 gid=0 name=root"), "{said}");
    assert!(
        !said.contains("CapEff=0000000000000000"),
        "namespace root retains capabilities confined to its own user namespace: {said}"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.at("out").join("root-proof")).unwrap(),
        "root-namespace\n"
    );
    let output = std::fs::metadata(fixture.at("out").join("root-proof")).unwrap();
    let scope_owner = std::fs::metadata(fixture.at("out")).unwrap();
    assert_eq!(output.uid(), scope_owner.uid());
    assert_eq!(output.gid(), scope_owner.gid());
    assert_eq!(
        std::fs::read_to_string(fixture.at("in").join("input.txt")).unwrap(),
        "declared\n",
        "namespace root cannot write through a read-only binding"
    );
}

/// Runs each `(name, command)` as `identity` and returns the names of those
/// that succeeded. A command this host does not have is a failed test rather
/// than an operation the sandbox refused.
fn permitted(
    sandbox: &LinuxNamespaceSandbox,
    identity: giwri_grammar::PayloadIdentity,
    operations: &[(&str, &str)],
) -> (Vec<String>, String) {
    let fixture = Fixture::new();
    let tools = [
        "chown", "chroot", "mknod", "mount", "setpriv", "umount", "unshare",
    ]
    .map(|tool| format!("command -v {tool} > /dev/null || exit 3; "))
    .concat();
    let attempts: Vec<String> = operations
        .iter()
        .map(|(name, command)| {
            format!("echo '# {name}' >&2; if {command} >&2; then echo {name}; fi; ")
        })
        .collect();
    let script = format!(
        "mkdir -p /tmp/mount; touch /tmp/file; {tools}{} exit 0",
        attempts.concat()
    );
    let spec = fixture.running(&script).identifying_payload_as(identity);
    assert_eq!(
        run(sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "(3: a tool is missing) {}",
        fixture.complained()
    );
    let succeeded = fixture.said().lines().map(str::to_owned).collect();
    (succeeded, fixture.complained())
}

/// What `identity = "root"` adds, none of which an ordinary payload has. Each
/// operation is shown to work for root, so a refusal below is the identity's
/// and not a broken command's.
const ROOT_OPERATIONS: [(&str, &str); 6] = [
    ("chroot", "chroot / true"),
    ("own-as-root", "chown 0:0 /tmp/file"),
    ("become-root", "setpriv --reuid=0 true"),
    ("pid-namespace", "unshare --pid --fork true"),
    ("network-namespace", "unshare --net true"),
    ("hostname-namespace", "unshare --uts true"),
];

#[test]
fn an_ordinary_payload_can_do_nothing_the_root_identity_adds() {
    let Some(sandbox) = kernel_sandbox("ordinary identity authority") else {
        return;
    };
    let (root, said) = permitted(
        &sandbox,
        giwri_grammar::PayloadIdentity::Root,
        &ROOT_OPERATIONS,
    );
    assert_eq!(root, ROOT_OPERATIONS.map(|(name, _)| name), "{said}");
    let (user, said) = permitted(
        &sandbox,
        giwri_grammar::PayloadIdentity::User,
        &ROOT_OPERATIONS,
    );
    assert_eq!(user, [] as [String; 0], "{said}");
}

/// What neither identity can do. An unprivileged process may still make a user
/// namespace and hold every capability inside it, so the empty capability sets
/// do not rule out a nested container; that no mount can be made from there
/// does. `unshare --user --mount` sets its mounts' propagation itself, while it
/// still holds those capabilities.
#[test]
fn no_payload_identity_can_mount_nest_a_container_or_reach_another_user() {
    let Some(sandbox) = kernel_sandbox("authority beyond either identity") else {
        return;
    };
    let operations = [
        ("mount", "mount -t tmpfs none /tmp/mount"),
        ("bind", "mount --bind /in /tmp/mount"),
        ("remount-writable", "mount -o remount,rw,bind /in"),
        ("unmount", "umount /proc"),
        ("nested-container", "unshare --user --mount true"),
        ("nested-root", "unshare --user --map-root-user true"),
        ("device", "mknod /tmp/device c 1 3"),
        ("own-as-another", "chown 5:5 /tmp/file"),
        ("become-another", "setpriv --reuid=5 --clear-groups true"),
        ("write-input", "sh -c 'echo escaped > /in/input.txt'"),
    ];
    for identity in [
        giwri_grammar::PayloadIdentity::User,
        giwri_grammar::PayloadIdentity::Root,
    ] {
        let (succeeded, said) = permitted(&sandbox, identity, &operations);
        assert_eq!(succeeded, [] as [String; 0], "{identity:?}: {said}");
    }
}

/// An unmapped supplementary host group must never grant payload access merely
/// because it renders as an overflow group in the nested namespace.
#[test]
fn residual_supplementary_groups_are_permission_inert_for_presented_scopes() {
    use std::os::unix::fs::PermissionsExt as _;

    let Some(sandbox) = kernel_sandbox("supplementary-group exclusivity") else {
        return;
    };
    let primary = nix::unistd::getgid().as_raw();
    let supplementary = std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("Groups:"))
        .into_iter()
        .flat_map(str::split_whitespace)
        .map(|group| group.parse::<u32>().unwrap())
        .find(|group| *group != primary);
    let Some(supplementary) = supplementary else {
        println!(
            "SKIPPED supplementary-group exclusivity: invoking account has no supplementary group"
        );
        return;
    };

    let fixture = Fixture::new();
    let protected = fixture.at("in").join("supplementary-only");
    std::fs::write(&protected, b"host supplementary group only\n").unwrap();
    std::fs::set_permissions(&protected, std::fs::Permissions::from_mode(0o070)).unwrap();
    assert!(
        std::process::Command::new("chgrp")
            .arg(supplementary.to_string())
            .arg(&protected)
            .status()
            .unwrap()
            .success(),
        "the invoking account must be able to make the scope file group-owned by its supplementary group"
    );

    let spec = fixture.running(
        "if cat /in/supplementary-only >/dev/null 2>&1; then echo group-granted; else echo group-denied; fi; \
         test \"$(stat -c %u /in/supplementary-only)\" = 1000; \
         test \"$(stat -c %a /in/supplementary-only)\" = 70",
    );
    assert_eq!(run(&sandbox, &spec), TerminalOutcome::Exited { code: 0 });
    assert_eq!(fixture.said().trim(), "group-denied");
}

// ---------------------------------------------------------------------------
// Criterion 4 — scope enforcement, mount topology and Landlock together
// ---------------------------------------------------------------------------

/// The read-only rows here are the ones that would silently pass without the
/// second `MS_REMOUNT | MS_RDONLY` pass, and the sandbox-root row is the one
/// that would silently pass without Landlock. Both were measured failing in the
/// spike, so both stay asserted.
#[test]
fn criterion_4_declared_scopes_are_the_only_writable_places() {
    let Some(sandbox) = kernel_sandbox("criterion 4") else {
        return;
    };
    let fixture = Fixture::new();
    let script = "
        for target in /out/result.txt /in/sneak.txt /escape.txt /usr/escape.txt /tmp/scratch.txt
        do
            if printf giwri > \"$target\" 2>/dev/null
            then printf '%s=OK ' \"$target\"
            else printf '%s=DENIED ' \"$target\"
            fi
        done
        if printf x >> /in/input.txt 2>/dev/null
        then printf 'append=OK '
        else printf 'append=DENIED '
        fi
    ";
    let outcome = run(&sandbox, &fixture.running(script));
    assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });

    let observed = fixture.said();
    for expected in [
        "/out/result.txt=OK",
        "/tmp/scratch.txt=OK",
        "/in/sneak.txt=DENIED",
        "/escape.txt=DENIED",
        "/usr/escape.txt=DENIED",
        "append=DENIED",
    ] {
        assert!(observed.contains(expected), "{expected} in: {observed}");
    }

    assert_eq!(
        std::fs::read_to_string(fixture.at("out").join("result.txt")).unwrap(),
        "giwri",
        "a writable scope really does land outside the sandbox"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.at("in").join("input.txt")).unwrap(),
        "declared\n",
        "a read-only input is unchanged on the engine side too"
    );
}

/// A writable scope authorized inside a read-only one. The read-only pass
/// must confine the parent's own mount and nothing nested inside it: a
/// recursive remount marked the child's bind read-only too, and Landlock
/// cannot make a read-only mount writable again, so an authorized nested
/// write failed with EROFS.
#[test]
fn criterion_4_a_writable_scope_nested_in_a_read_only_one_stays_writable() {
    let Some(sandbox) = kernel_sandbox("criterion 4 (nested writable scope)") else {
        return;
    };
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.at("app").join("out")).unwrap();
    let script = "
        if printf nested > /app/out/result.txt 2>/dev/null
        then printf 'child=OK '
        else printf 'child=DENIED '
        fi
        if printf sneak > /app/sneak.txt 2>/dev/null
        then printf 'parent=OK '
        else printf 'parent=DENIED '
        fi
    ";
    let mut scopes = fixture.running("true").scopes().to_vec();
    scopes.push(ScopeGrant::new(
        ViewPath::new("/app").unwrap(),
        fixture.at("app"),
        Writability::ReadOnly,
    ));
    scopes.push(ScopeGrant::new(
        ViewPath::new("/app/out").unwrap(),
        fixture.at("app").join("out"),
        Writability::Writable,
    ));

    let outcome = run(&sandbox, &fixture.running(script).granting(scopes));
    assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });

    let observed = fixture.said();
    assert!(
        observed.contains("child=OK"),
        "an authorized nested write must not be flattened read-only: {observed}"
    );
    assert!(
        observed.contains("parent=DENIED"),
        "the parent scope itself stays read-only: {observed}"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.at("app").join("out").join("result.txt")).unwrap(),
        "nested",
        "the nested writable scope really does land outside the sandbox"
    );
}

/// A read-only scope whose host source lies on a `nosuid,nodev` mount.
///
/// Inside a user namespace the kernel locks the flags a bind inherits from its
/// source, and a read-only remount that does not restate them is refused with
/// `EPERM`: a state directory under `/dev/shm`, or any such tmpfs, failed
/// every Waking at `read-only-remount` before the payload ran. `/dev/shm` is
/// that kind of mount on every Linux host and container this suite runs on.
#[test]
fn criterion_4_a_read_only_scope_on_a_nosuid_nodev_mount_is_staged() {
    let Some(sandbox) = kernel_sandbox("read-only scope on a nosuid,nodev mount") else {
        return;
    };
    let shm = tempfile::tempdir_in("/dev/shm").expect("/dev/shm is writable");
    let flags = nix::sys::statvfs::statvfs(shm.path()).unwrap().flags();
    assert!(
        flags.contains(nix::sys::statvfs::FsFlags::ST_NOSUID)
            && flags.contains(nix::sys::statvfs::FsFlags::ST_NODEV),
        "this test needs /dev/shm mounted nosuid,nodev, as Linux mounts it: {flags:?}"
    );
    std::fs::write(shm.path().join("input.txt"), "declared\n").unwrap();

    let fixture = Fixture::new();
    let mut scopes = fixture.running("true").scopes().to_vec();
    scopes.push(ScopeGrant::new(
        ViewPath::new("/shm").unwrap(),
        shm.path().to_path_buf(),
        Writability::ReadOnly,
    ));
    let script = "
        cat /shm/input.txt
        if printf sneak > /shm/input.txt 2>/dev/null
        then printf 'write=OK '
        else printf 'write=DENIED '
        fi
    ";

    let outcome = run(&sandbox, &fixture.running(script).granting(scopes));
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "the scope stages and the payload runs: {}",
        fixture.said()
    );
    let observed = fixture.said();
    assert!(
        observed.contains("declared"),
        "the scope is readable: {observed}"
    );
    assert!(
        observed.contains("write=DENIED"),
        "the scope is still read-only: {observed}"
    );
}

/// The engine-provided writable scratch surface is the host directory the
/// specification names: the payload's `/tmp` and its home are its `tmp/` and
/// `home/`, both writable, and what the payload writes there is on that
/// directory's own filesystem rather than in host memory.
///
/// The sandbox bounds nothing here. The bound is the engine's watchdog's
/// (`waking-resource-ceiling-semantics.md` §8), measured by
/// `giwri-engine/tests/disk_backed_scratch.rs`; this is the layer underneath
/// it, which has to put the payload's writes where the watchdog looks.
///
/// Host qualification: a host that grants a sandbox at all. Recorded in
/// `architecture-test-contract-assessment.md` §7.
#[test]
fn criterion_4_the_engine_provided_scratch_surface_is_the_named_directory() {
    let Some(sandbox) = kernel_sandbox("scratch surface") else {
        return;
    };
    let fixture = Fixture::new();
    let spec = fixture.running(
        "echo tmp > /tmp/written && echo home > /home/giwri/written && \
         mkdir -p /tmp/deep/er && echo nested > /tmp/deep/er/file",
    );
    let outcome = run(&sandbox, &spec);
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "stderr: {}",
        fixture.complained()
    );
    let scratch = spec.scratch_directory().expect("named").to_path_buf();
    assert_eq!(
        std::fs::read_to_string(scratch.join("tmp/written")).unwrap(),
        "tmp\n",
        "the payload's /tmp is the directory's tmp/"
    );
    assert_eq!(
        std::fs::read_to_string(scratch.join("home/written")).unwrap(),
        "home\n",
        "and its home is the directory's home/"
    );
    assert_eq!(
        std::fs::read_to_string(scratch.join("tmp/deep/er/file")).unwrap(),
        "nested\n"
    );
    let tmp = std::fs::metadata(scratch.join("tmp")).unwrap();
    assert_eq!(
        tmp.mode() & 0o7777,
        0o1777,
        "/tmp is world-writable and sticky"
    );
    assert_eq!(
        std::fs::metadata(scratch.join("home")).unwrap().mode() & 0o7777,
        0o755
    );
    assert_eq!(
        tmp.dev(),
        std::fs::metadata(&scratch).unwrap().dev(),
        "what the payload wrote is on the directory's own filesystem"
    );
    println!("criterion 4: scratch surface — {}", fixture.said());
}

/// The payload's `/dev` grants exactly the nodes GIWRI bound there, and the
/// core-file ceiling the engine applies is the one the payload observes.
///
/// The two travel together because they are the sandboxed backend's whole
/// engine-policy half: `RLIMIT_CORE` at zero is what the envelope records as
/// enforced, and the per-node `/dev` rule is what keeps the fixed root-tmpfs
/// bound from being spent through a directory the payload could write into.
///
/// Host qualification: a host that grants a sandbox at all.
#[test]
fn criterion_4_the_engine_policy_hardening_is_what_the_payload_observes() {
    let Some(sandbox) = kernel_sandbox("engine-policy hardening") else {
        return;
    };
    let fixture = Fixture::new();
    let spec = fixture
        .running(
            "echo \"core=$(ulimit -c)\"; \
             echo x > /dev/null 2>/dev/null && echo node=writable || echo node=denied; \
             (: > /dev/sibling) 2>/dev/null && echo sibling=granted || echo sibling=denied",
        )
        .bounded_by(BTreeMap::from([(ResourceCeiling::CoreFileBytes, 0)]));
    let outcome = run(&sandbox, &spec);
    assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });

    let said = fixture.said();
    assert_eq!(
        reported(&said, "core"),
        "0",
        "the core-file ceiling is getrlimit-visible, which is why it is in the reuse key: {said}"
    );
    assert_eq!(
        reported(&said, "node"),
        "writable",
        "each bound device node stays writable: {said}"
    );
    assert_eq!(
        reported(&said, "sibling"),
        "denied",
        "and nothing else in /dev can be created, so the root tmpfs cannot be grown through \
         it: {said}"
    );
    println!("criterion 4: engine-policy hardening — {said}");
}

/// The host's `python3`, or `None` with a printed reason.
///
/// The specimen for what a payload actually asks of `/dev/shm`: its standard
/// library opens POSIX semaphores and shared memory objects by the ordinary
/// names. A host that must measure this suite must have one.
fn python_is_present(criterion: &str) -> bool {
    let present = ["/usr/local/bin/python3", "/usr/bin/python3"]
        .iter()
        .any(|path| Path::new(path).exists());
    if !present {
        assert!(
            !sandbox_is_required(),
            "{criterion} needs python3 on a host that must measure it"
        );
        println!("SKIP {criterion}: this host has no python3");
    }
    present
}

/// Named semaphores and shared memory objects work, which is what a process
/// pool needs and what a `/dev` holding only device nodes refused.
#[test]
fn a_payload_opens_named_semaphores_and_shared_memory() {
    let Some(sandbox) = kernel_sandbox("shared memory") else {
        return;
    };
    if !python_is_present("shared memory") {
        return;
    }
    let fixture = Fixture::new();
    // `PATH` is exported because Python starts its own resource tracker, and a
    // fixture that tells the payload no environment leaves it unable to find
    // itself.
    let script = r#"export PATH; python3 -c '
import multiprocessing, multiprocessing.pool
from multiprocessing import shared_memory
context = multiprocessing.get_context("fork")
with context.Pool(2) as pool:
    print("pool=%s" % pool.map(abs, [-1, -2]))
with multiprocessing.pool.ThreadPool(2) as pool:
    print("threads=%s" % pool.map(abs, [-3]))
with context.Lock():
    print("lock=held")
held = shared_memory.SharedMemory(create=True, size=1 << 20)
held.buf[0] = 7
seen = shared_memory.SharedMemory(name=held.name)
print("shared=%d" % seen.buf[0])
seen.close()
held.close()
held.unlink()
'"#;
    let outcome = run(&sandbox, &fixture.running(script));
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "stderr: {}",
        fixture.complained()
    );
    let said = fixture.said();
    for (key, expected) in [
        ("pool", "[1, 2]"),
        ("threads", "[3]"),
        ("lock", "held"),
        ("shared", "7"),
    ] {
        assert_eq!(reported(&said, key), expected, "{said}");
    }
}

/// The surface is a tmpfs of the size asked for that runs nothing, and it adds
/// nothing else to what a payload may do in `/dev` — namespace root included,
/// which cannot remount it larger.
#[test]
fn shared_memory_is_its_own_bounded_tmpfs_and_opens_nothing_else_in_dev() {
    let Some(sandbox) = kernel_sandbox("shared memory's own mount") else {
        return;
    };
    for identity in [
        giwri_grammar::PayloadIdentity::User,
        giwri_grammar::PayloadIdentity::Root,
    ] {
        let fixture = Fixture::new();
        let spec = fixture
            .running(
                "echo \"mount=$(grep ' /dev/shm ' /proc/self/mountinfo)\"; \
                 echo \"mode=$(stat -c %a /dev/shm)\"; \
                 command -v mount >/dev/null && echo tool=present; \
                 mount -o remount,size=1g /dev/shm 2>/dev/null \
                     && echo remount=granted || echo remount=denied; \
                 echo \"after=$(grep ' /dev/shm ' /proc/self/mountinfo)\"; \
                 cp /bin/true /dev/shm/run && echo copied=yes; \
                 /dev/shm/run 2>/dev/null && echo exec=granted || echo exec=denied; \
                 (: > /dev/sibling) 2>/dev/null && echo sibling=granted || echo sibling=denied; \
                 mkdir /dev/other 2>/dev/null && echo other=granted || echo other=denied",
            )
            .identifying_payload_as(identity)
            .sharing_memory(SurfaceBound::new(3 << 20, 77));
        assert_eq!(
            run(&sandbox, &spec),
            TerminalOutcome::Exited { code: 0 },
            "stderr: {}",
            fixture.complained()
        );
        let said = fixture.said();
        let mount = reported(&said, "mount");
        for expected in [
            "nosuid",
            "nodev",
            "noexec",
            " - tmpfs ",
            "size=3072k",
            "nr_inodes=77",
        ] {
            assert!(mount.contains(expected), "{expected} in {mount}");
        }
        assert_eq!(
            reported(&said, "after"),
            mount,
            "the bound is not the payload's to move"
        );
        for (key, expected) in [
            ("mode", "1777"),
            ("tool", "present"),
            ("remount", "denied"),
            ("copied", "yes"),
            ("exec", "denied"),
            ("sibling", "denied"),
            ("other", "denied"),
        ] {
            assert_eq!(reported(&said, key), expected, "{key}: {said}");
        }
    }
}

/// A payload's output streams as the engine takes them: through FIFOs it
/// drains, rather than the files the other fixtures read back.
fn drained(sandbox: &LinuxNamespaceSandbox, fixture: &Fixture, spec: SandboxSpec) -> [String; 2] {
    let capture = tempfile::tempdir_in(fixture.directory.path()).unwrap();
    let out = CaptureEndpoint::create(capture.path().join("stdout")).unwrap();
    let err = CaptureEndpoint::create(capture.path().join("stderr")).unwrap();
    let spec = spec.routing(
        OutputRouting::Pipe(out.path().to_path_buf()),
        OutputRouting::Pipe(err.path().to_path_buf()),
    );
    let mode = CaptureMode::Semantic { limit: 1 << 16 };
    let (outcome, mut streams) = sandbox
        .launch(&spec)
        .expect("the sandbox launched")
        .draining(
            CaptureRouting::none()
                .draining(StreamName::Stdout, out, mode)
                .draining(StreamName::Stderr, err, mode),
        )
        .wait_draining()
        .expect("the sandbox ended");
    let said = [StreamName::Stdout, StreamName::Stderr].map(|name| {
        let taken = streams.take(name).unwrap().unwrap();
        match taken.head() {
            CapturedBytes::Resident(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            CapturedBytes::Spilled(path) => std::fs::read_to_string(path).unwrap(),
        }
    });
    assert_eq!(outcome, TerminalOutcome::Exited { code: 0 }, "{said:?}");
    said
}

/// `/dev/fd` and the three stream names open what the payload already holds:
/// its streams, and any descriptor it opened itself, which is what a shell's
/// process substitution is.
#[test]
fn a_payload_opens_its_own_streams_by_name() {
    let Some(sandbox) = kernel_sandbox("streams by name") else {
        return;
    };
    for identity in [
        giwri_grammar::PayloadIdentity::User,
        giwri_grammar::PayloadIdentity::Root,
    ] {
        let fixture = Fixture::new();
        let value = fixture.at("in").join("stdin-value");
        std::fs::write(&value, b"declared\n").unwrap();
        let spec = fixture
            .running(
                "cat /dev/stdin; \
                 echo out > /dev/stdout; echo again >> /dev/stdout; \
                 echo err > /dev/stderr; \
                 echo held | cat /dev/fd/0; \
                 exec 7< /in/input.txt; cat /dev/fd/7; \
                 echo names=$(readlink /dev/fd /dev/stdin /dev/stdout /dev/stderr)",
            )
            .identifying_payload_as(identity)
            .reading(InputRouting::File(value));
        assert_eq!(
            drained(&sandbox, &fixture, spec),
            [
                "declared\nout\nagain\nheld\ndeclared\n\
                 names=/proc/self/fd /proc/self/fd/0 /proc/self/fd/1 /proc/self/fd/2\n",
                "err\n"
            ],
            "{identity:?}"
        );
    }
}

/// A stream with nowhere to go opens by name too, as an empty input or as
/// output nobody keeps.
#[test]
fn an_unrouted_stream_opens_by_name() {
    let Some(sandbox) = kernel_sandbox("unrouted streams by name") else {
        return;
    };
    let fixture = Fixture::new();
    let spec = fixture
        .running(
            "[ -z \"$(cat /dev/stdin)\" ] && echo lost > /dev/stdout && \
             echo lost > /dev/stderr && echo yes > /out/opened",
        )
        .routing(OutputRouting::Discard, OutputRouting::Discard);
    assert_eq!(run(&sandbox, &spec), TerminalOutcome::Exited { code: 0 });
    assert_eq!(
        std::fs::read_to_string(fixture.at("out").join("opened")).unwrap(),
        "yes\n"
    );
}

/// The names give a payload nothing it did not hold. Its input stays read-only
/// — the file behind it is the engine's, not a copy — and the names themselves
/// are not the payload's to change.
#[test]
fn the_stream_names_add_no_authority() {
    let Some(sandbox) = kernel_sandbox("authority of the stream names") else {
        return;
    };
    for identity in [
        giwri_grammar::PayloadIdentity::User,
        giwri_grammar::PayloadIdentity::Root,
    ] {
        let fixture = Fixture::new();
        let value = fixture.at("in").join("stdin-value");
        std::fs::write(&value, b"declared\n").unwrap();
        let spec = fixture
            .running(
                "try() { name=$1; shift; \
                     if sh -c \"$*\" 2>/dev/null; then echo $name=granted; else echo $name=denied; fi; }; \
                 try write-input 'echo changed >> /dev/stdin'; \
                 try truncate-input ': > /dev/stdin'; \
                 try read-output 'exec 3< /dev/stdout'; \
                 try unlink 'rm -f /dev/stdout'; \
                 try replace 'ln -sfn /tmp /dev/fd'; \
                 try create ': > /dev/sibling'",
            )
            .identifying_payload_as(identity)
            .reading(InputRouting::File(value.clone()));
        let [said, _] = drained(&sandbox, &fixture, spec);
        for operation in [
            "write-input",
            "truncate-input",
            "read-output",
            "unlink",
            "replace",
            "create",
        ] {
            assert_eq!(
                reported(&said, operation),
                "denied",
                "{identity:?} {operation}: {said}"
            );
        }
        assert_eq!(std::fs::read(&value).unwrap(), b"declared\n");
    }
}

/// Past either half of the bound a write is refused with `ENOSPC`, and a
/// mapped page the tmpfs cannot supply raises `SIGBUS`. Those are the two
/// symptoms the documents name, so both are measured.
#[test]
fn shared_memory_past_its_bound_is_refused_by_the_kernel() {
    let Some(sandbox) = kernel_sandbox("shared memory's bound") else {
        return;
    };
    if !python_is_present("shared memory's bound") {
        return;
    }
    let fixture = Fixture::new();
    let spec = fixture
        .running(
            r#"python3 -c '
import errno, os
def refusal(act):
    try:
        act()
    except OSError as error:
        return errno.errorcode[error.errno]
    return "none"
def fill():
    with open("/dev/shm/bytes", "wb", buffering=0) as file:
        while True:
            file.write(b"x" * 65536)
print("bytes=%s held=%d" % (refusal(fill), os.path.getsize("/dev/shm/bytes")))
os.unlink("/dev/shm/bytes")
def names():
    for index in range(64):
        open("/dev/shm/name%d" % index, "w").close()
print("entries=%s" % refusal(names))
for name in os.listdir("/dev/shm"):
    os.unlink("/dev/shm/" + name)
'
python3 -c '
import mmap, os
file = os.open("/dev/shm/mapped", os.O_RDWR | os.O_CREAT)
os.ftruncate(file, 4 << 20)
pages = mmap.mmap(file, 4 << 20)
for offset in range(0, 4 << 20, 4096):
    pages[offset] = 1
' 2>/dev/null
echo "mapped=$?""#,
        )
        .sharing_memory(SurfaceBound::new(1 << 20, 16));
    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "stderr: {}",
        fixture.complained()
    );
    let said = fixture.said();
    assert_eq!(
        reported(&said, "bytes"),
        "ENOSPC held=1048576",
        "the whole bound is usable and not a byte more: {said}"
    );
    assert_eq!(reported(&said, "entries"), "ENOSPC", "{said}");
    assert_eq!(
        reported(&said, "mapped"),
        "135",
        "128 + SIGBUS, for a page the bound cannot supply: {said}"
    );
}

/// Private to one Waking: neither a concurrent one nor the host sees what is
/// in it, and nothing of it is left on the host.
#[test]
fn shared_memory_is_private_to_one_waking() {
    let Some(sandbox) = kernel_sandbox("shared memory's privacy") else {
        return;
    };
    let ours = format!("giwri-host-{}", std::process::id());
    let on_host = Path::new("/dev/shm").join(&ours);
    std::fs::write(&on_host, "host").expect("the host's /dev/shm is writable");

    let script = |name: &str| {
        format!("echo {name} > /dev/shm/{ours}-{name}; sleep 0.4; echo \"seen=$(ls -A /dev/shm)\"")
    };
    let first = Fixture::new();
    let second = Fixture::new();
    let one = sandbox.launch(&first.running(&script("one"))).unwrap();
    let two = sandbox.launch(&second.running(&script("two"))).unwrap();
    let ended = (one.wait().unwrap(), two.wait().unwrap());
    std::fs::remove_file(&on_host).unwrap();
    assert_eq!(
        ended,
        (
            TerminalOutcome::Exited { code: 0 },
            TerminalOutcome::Exited { code: 0 }
        )
    );
    for (name, fixture) in [("one", &first), ("two", &second)] {
        assert_eq!(
            reported(&fixture.said(), "seen"),
            format!("{ours}-{name}"),
            "{name} sees its own object and nothing else"
        );
        assert!(
            !Path::new("/dev/shm")
                .join(format!("{ours}-{name}"))
                .exists()
        );
    }
}

/// A bound the kernel would not hold ends setup at its own step, before the
/// payload starts. A size this large rounds past the end of the kernel's own
/// page count, where a tmpfs either refuses it or takes it as no bound at all.
#[test]
fn a_shared_memory_bound_the_kernel_does_not_take_fails_setup() {
    let Some(sandbox) = kernel_sandbox("shared memory's refusal") else {
        return;
    };
    let fixture = Fixture::new();
    let spec = fixture
        .running("echo ran")
        .sharing_memory(SurfaceBound::new(u64::MAX, 4_096));
    let refused = sandbox
        .launch(&spec)
        .and_then(SandboxHandle::wait)
        .expect_err("an unbounded surface is never handed to a payload");
    assert!(
        matches!(
            &refused,
            SandboxError::SetupFailed {
                step: SetupStep::SharedMemory,
                ..
            }
        ),
        "{refused:?}"
    );
    assert_eq!(fixture.said(), "", "the payload never started");
}

/// One `key=value` line the payload printed.
fn reported(said: &str, key: &str) -> String {
    said.lines()
        .find_map(|line| line.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("the payload reported {key}: {said}"))
        .to_owned()
}

// ---------------------------------------------------------------------------
// Criterion 5 — network denied by default, reachable when granted
// ---------------------------------------------------------------------------

#[test]
fn criterion_5_network_is_denied_by_default_and_reachable_when_granted() {
    let Some(sandbox) = kernel_sandbox("criterion 5") else {
        return;
    };
    let fixture = Fixture::new();
    let interfaces = "cut -d: -f1 /proc/net/dev | tail -n +3 | tr -d ' ' | tr '\\n' ' '";

    let denied = fixture.running(interfaces);
    assert_eq!(
        denied.network(),
        NetworkAuthority::Denied,
        "denial is default"
    );
    assert_eq!(run(&sandbox, &denied), TerminalOutcome::Exited { code: 0 });
    let observed: Vec<String> = fixture
        .said()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        observed,
        ["lo"],
        "an empty network namespace has loopback and nothing else"
    );

    let granted = fixture
        .running(interfaces)
        .reaching(NetworkAuthority::Granted);
    assert_eq!(run(&sandbox, &granted), TerminalOutcome::Exited { code: 0 });
    assert!(
        fixture.said().split_whitespace().count() > 1,
        "a granted sandbox keeps the engine's own interfaces: {}",
        fixture.said()
    );
}

// ---------------------------------------------------------------------------
// The home and /etc facilities
// ---------------------------------------------------------------------------

/// What every facility specimen below asks the payload, one `key=value` line
/// each: whether the home is there, empty and writable, what `/etc/passwd`
/// says, whether a resolver configuration is present, and whether `/etc` can
/// be written.
const FACILITY_PROBE: &str = "\
    echo \"home_entries=$(ls -A /home/giwri | wc -l)\"; \
    (echo written > /home/giwri/written) 2>/dev/null && echo home_write=granted || echo home_write=denied; \
    echo \"homes=$(ls /home | tr '\\n' ' ')\"; \
    echo \"passwd=$(cat /etc/passwd 2>/dev/null)\"; \
    if [ -e /etc/resolv.conf ]; then echo \"resolv=$(cat /etc/resolv.conf | tr '\\n' ' ')\"; else echo resolv=absent; fi; \
    (: > /etc/planted) 2>/dev/null && echo etc_write=granted || echo etc_write=denied";

/// The facility facts every realization shares: an empty, writable home that is
/// gone with the Waking, GIWRI's own account line naming it, and an `/etc` the
/// payload cannot write.
fn assert_home_and_account(said: &str, fixture: &Fixture) {
    assert_eq!(
        reported(said, "home_entries"),
        "0",
        "the home starts empty: {said}"
    );
    assert_eq!(
        reported(said, "home_write"),
        "granted",
        "and is writable: {said}"
    );
    assert_eq!(
        reported(said, "homes").trim(),
        "giwri",
        "and is the only home: {said}"
    );
    assert_eq!(
        reported(said, "passwd"),
        "giwri:x:1000:1000:GIWRI Waking:/home/giwri:/bin/sh",
        "/etc/passwd names the Waking's own identity and its home: {said}"
    );
    assert_eq!(
        reported(said, "etc_write"),
        "denied",
        "/etc is not writable: {said}"
    );
    assert!(
        walk(fixture.directory.path())
            .iter()
            .filter(|path| path.file_name() == Some(std::ffi::OsStr::new("written")))
            .all(|path| path
                .strip_prefix(fixture.directory.path())
                .is_ok_and(|within| within.to_string_lossy().starts_with("scratch-"))),
        "what the payload wrote into its home reached no host directory but the Waking's own \
         scratch directory, which the engine removes with the Waking"
    );
}

/// Every path beneath `root`, without following links.
fn walk(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push(path.clone());
            }
            found.push(path);
        }
    }
    found
}

/// A sourceless Waking gets the home and GIWRI's minimal `/etc`; the home
/// starts empty in the next Waking too, and without `network` there is no
/// resolver configuration at all.
#[test]
fn a_sourceless_waking_gets_an_empty_writable_home_and_a_minimal_etc() {
    let Some(sandbox) = kernel_sandbox("home and /etc facilities, sourceless") else {
        return;
    };
    let fixture = Fixture::new();
    for _ in 0..2 {
        let outcome = run(&sandbox, &fixture.running(FACILITY_PROBE));
        assert_eq!(
            outcome,
            TerminalOutcome::Exited { code: 0 },
            "{}",
            fixture.complained()
        );
        let said = fixture.said();
        assert_home_and_account(&said, &fixture);
        assert_eq!(
            reported(&said, "resolv"),
            "absent",
            "no network, no resolver: {said}"
        );
    }
}

/// A network grant gives the payload GIWRI's generated resolver
/// configuration: the two approved public resolvers, from the template.
#[test]
fn a_network_granted_waking_is_given_the_generated_resolver() {
    let Some(sandbox) = kernel_sandbox("generated resolver on a network grant") else {
        return;
    };
    let fixture = Fixture::new();
    let spec = fixture
        .running(FACILITY_PROBE)
        .reaching(NetworkAuthority::Granted);
    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "{}",
        fixture.complained()
    );
    let said = fixture.said();
    assert_home_and_account(&said, &fixture);
    assert_eq!(
        reported(&said, "resolv").trim(),
        "nameserver 1.1.1.1 nameserver 8.8.8.8"
    );
}

/// A store-shaped realization supplies no `/etc` and no home, and gets both.
#[test]
fn a_store_shaped_waking_gets_the_home_and_the_minimal_etc() {
    let Some(sandbox) = kernel_sandbox("home and /etc facilities, store-shaped") else {
        return;
    };
    let Some(realization) = StoreRealization::assemble("home and /etc facilities, store-shaped")
    else {
        return;
    };
    let fixture = Fixture::new();
    // The store's shell has no `ls`, `wc`, `tr` or `cat` beside it, so this
    // specimen asks only what its builtins can answer.
    let spec = realized_from_store(
        &fixture,
        &realization,
        "set -- /home/giwri/*; [ -e \"$1\" ] && echo home_entries=1 || echo home_entries=0; \
         (echo written > /home/giwri/written) 2>/dev/null && echo home_write=granted || echo home_write=denied; \
         read -r line < /etc/passwd; echo \"passwd=$line\"; \
         [ -e /etc/resolv.conf ] && echo resolv=present || echo resolv=absent; \
         (: > /etc/planted) 2>/dev/null && echo etc_write=granted || echo etc_write=denied",
    );
    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "{}",
        fixture.complained()
    );
    let said = fixture.said();
    assert_eq!(reported(&said, "home_entries"), "0", "{said}");
    assert_eq!(reported(&said, "home_write"), "granted", "{said}");
    assert_eq!(
        reported(&said, "passwd"),
        "giwri:x:1000:1000:GIWRI Waking:/home/giwri:/bin/sh",
        "{said}"
    );
    assert_eq!(reported(&said, "resolv"), "absent", "{said}");
    assert_eq!(reported(&said, "etc_write"), "denied", "{said}");
}

/// A declared scope beneath the home is how content is put there on purpose,
/// and it appears there and nowhere else.
#[test]
fn a_scope_declared_beneath_the_home_appears_there_and_nowhere_else() {
    let Some(sandbox) = kernel_sandbox("a scope beneath the home") else {
        return;
    };
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.at("config")).unwrap();
    std::fs::write(fixture.at("config").join("marker"), b"bound on purpose\n").unwrap();
    let mut spec = fixture.running(
        "cat /home/giwri/.config/x/marker; \
         echo \"tmp=$(ls -A /tmp | tr '\\n' ' ')\"; \
         echo \"home=$(ls -A /home/giwri | tr '\\n' ' ')\"",
    );
    let mut scopes = spec.scopes().to_vec();
    scopes.push(ScopeGrant::new(
        ViewPath::new("/home/giwri/.config/x").unwrap(),
        fixture.at("config"),
        Writability::ReadOnly,
    ));
    spec = spec.granting(scopes);
    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "{}",
        fixture.complained()
    );
    let said = fixture.said();
    assert!(said.contains("bound on purpose"), "{said}");
    assert_eq!(
        reported(&said, "tmp").trim(),
        "",
        "nothing leaked into /tmp: {said}"
    );
    assert_eq!(reported(&said, "home").trim(), ".config", "{said}");
}

/// An image's `/etc` is composed with GIWRI's: its own other entries stand,
/// and its name-service files are replaced by the template — unless the
/// Runtime chose the realization's own, which then stand untouched.
#[test]
fn an_images_name_service_is_generated_unless_the_runtime_chose_its_own() {
    let Some(sandbox) = kernel_sandbox("composed /etc for an image") else {
        return;
    };
    let Some(realization) = Realization::assemble("composed /etc for an image") else {
        return;
    };
    let etc = realization.root().join("etc");
    std::fs::write(etc.join("resolv.conf"), b"nameserver 10.9.9.9\n").unwrap();
    std::fs::write(etc.join("hosts"), b"10.9.9.10 internal.example\n").unwrap();
    // Builtins only: the image need ship nothing but its shell.
    let script = "while read -r line; do echo \"marker=$line\"; done < /etc/marker; \
        printf resolv=; while read -r line; do printf '%s ' \"$line\"; done < /etc/resolv.conf; echo; \
        printf hosts=; while read -r line; do printf '%s ' \"$line\"; done < /etc/hosts; echo; \
        (: > /etc/planted) 2>/dev/null && echo etc_write=granted || echo etc_write=denied";

    for (source, resolv, hosts) in [
        (
            NameService::Generated,
            "nameserver 1.1.1.1 nameserver 8.8.8.8",
            "127.0.0.1\tlocalhost ::1\tlocalhost",
        ),
        (
            NameService::Realization,
            "nameserver 10.9.9.9",
            "10.9.9.10 internal.example",
        ),
    ] {
        let fixture = Fixture::new();
        let spec = realized(&fixture, &realization, script)
            .reaching(NetworkAuthority::Granted)
            .resolving_names_through(source);
        assert_eq!(
            run(&sandbox, &spec),
            TerminalOutcome::Exited { code: 0 },
            "{}",
            fixture.complained()
        );
        let said = fixture.said();
        assert_eq!(
            reported(&said, "marker"),
            "from the realization",
            "the image's own other entries stand: {said}"
        );
        assert_eq!(reported(&said, "resolv").trim(), resolv, "{source}: {said}");
        assert_eq!(reported(&said, "hosts").trim(), hosts, "{source}: {said}");
        assert_eq!(reported(&said, "etc_write"), "denied", "{said}");
    }
}

// ---------------------------------------------------------------------------
// Criterion 6 — concurrent sandboxes are mutually invisible
// ---------------------------------------------------------------------------

/// The sweep is exhaustive rather than sampled, and it uses only shell
/// builtins so that the payload forks nothing of its own. That matters: a
/// process identifier is namespace-local, so "could it signal the engine's
/// PID" is not even a well-posed question — that number names a different
/// process inside. What is well-posed, and what is asserted, is that the
/// complete set of processes either payload can address is its own namespace's
/// init and itself.
#[test]
fn criterion_6_concurrent_sandboxes_cannot_see_or_signal_each_other() {
    let Some(sandbox) = kernel_sandbox("criterion 6") else {
        return;
    };
    let script = "
        printf 'self=%s ' \"$$\"
        printf 'reachable='
        n=1
        while [ \"$n\" -le 4096 ]
        do
            kill -0 \"$n\" 2>/dev/null && printf '%s,' \"$n\"
            n=$((n+1))
        done
        printf ' '
        sleep 0.4
    ";

    let first = Fixture::new();
    let second = Fixture::new();
    let one = sandbox.launch(&first.running(script)).unwrap();
    let two = sandbox.launch(&second.running(script)).unwrap();
    assert_ne!(one.pid(), two.pid(), "two distinct engine-side processes");
    assert_eq!(one.wait().unwrap(), TerminalOutcome::Exited { code: 0 });
    assert_eq!(two.wait().unwrap(), TerminalOutcome::Exited { code: 0 });

    for (name, fixture) in [("first", &first), ("second", &second)] {
        let observed = fixture.said();
        assert!(
            observed.contains("self=2"),
            "{name} believes it is PID 2, which only distinct PID namespaces allow: {observed}"
        );
        assert!(
            observed.contains("reachable=1,2, "),
            "{name} can address exactly its own namespace's init and itself: {observed}"
        );
    }
}

// ---------------------------------------------------------------------------
// Criterion 7 — die-with-parent reaches the whole namespace
// ---------------------------------------------------------------------------

/// The grandchild is the point. A payload that double-forks would survive a
/// kill aimed at its parent; it does not survive the PID namespace collapsing
/// when its init dies.
#[test]
fn criterion_7_killing_the_engine_side_process_collapses_the_namespace() {
    let Some(sandbox) = kernel_sandbox("criterion 7") else {
        return;
    };
    let fixture = Fixture::new();
    let handle = sandbox
        .launch(
            &fixture
                .running("( while : ; do printf x >> /out/beats ; sleep 0.02 ; done ) & sleep 60"),
        )
        .unwrap();
    let pid = handle.pid();

    let beats = fixture.at("out").join("beats");
    std::thread::sleep(Duration::from_millis(400));
    let early = std::fs::read(&beats).map_or(0, |bytes| bytes.len());
    assert!(
        early > 0,
        "the grandchild must be running, or this proves nothing"
    );

    assert!(
        std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(
        handle.wait().unwrap(),
        TerminalOutcome::Signalled { signal: 9 }
    );

    // The wait ends with the engine-side process. The kernel then kills the
    // namespace's init, and through it the grandchild, so a beat or two may
    // still land. A survivor would beat some twenty times in every window.
    let count = || std::fs::read(&beats).unwrap().len();
    let silent = (0..10).any(|_| {
        let before = count();
        std::thread::sleep(Duration::from_millis(400));
        count() == before
    });
    assert!(silent, "heartbeats stop once the namespace collapses");
}

// ---------------------------------------------------------------------------
// Criterion 8 — the wall-clock ceiling is its own terminal fact
// ---------------------------------------------------------------------------

#[test]
fn criterion_8_a_ceiling_is_reported_as_a_timeout_rather_than_a_signal() {
    let Some(sandbox) = kernel_sandbox("criterion 8") else {
        return;
    };
    let fixture = Fixture::new();
    let limit = Duration::from_millis(800);
    let spec = SandboxSpec::new(
        fixture.at("root"),
        vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "( while : ; do printf x >> /out/beats ; sleep 0.02 ; done ) & sleep 3600".to_owned(),
        ],
        limit,
    )
    .scratch_in(fixture.scratch())
    .sharing_memory(SurfaceBound::new(64 << 20, 4_096))
    .granting(fixture.running("true").scopes().to_vec())
    .routing(
        OutputRouting::File(fixture.at("stdout")),
        OutputRouting::File(fixture.at("stderr")),
    );

    let started = Instant::now();
    let outcome = run(&sandbox, &spec);
    let elapsed = started.elapsed();

    assert_eq!(
        outcome,
        TerminalOutcome::TimedOut { limit },
        "a ceiling is a distinct fact, not a signal an analyst has to interpret"
    );
    assert!(
        elapsed < limit + Duration::from_millis(1500),
        "the ceiling is enforced from inside the namespace, not merely by the engine: {elapsed:?}"
    );

    let beats = fixture.at("out").join("beats");
    let at_kill = std::fs::read(&beats).unwrap().len();
    assert!(at_kill > 0);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        std::fs::read(&beats).unwrap().len(),
        at_kill,
        "the kill inside the namespace reached what the payload forked away"
    );
}

// ---------------------------------------------------------------------------
// Criterion 9 — a staging failure is not a Waking that failed
// ---------------------------------------------------------------------------

#[test]
fn criterion_9_setup_spawn_and_payload_failures_stay_distinct() {
    let Some(sandbox) = kernel_sandbox("criterion 9") else {
        return;
    };
    let fixture = Fixture::new();

    let unmountable = fixture.running("true").granting(vec![ScopeGrant::new(
        ViewPath::new("/absent").unwrap(),
        fixture.at("never-materialized"),
        Writability::ReadOnly,
    )]);
    let error = sandbox
        .launch(&unmountable)
        .and_then(SandboxHandle::wait)
        .expect_err("a bind source that is not there is a staging failure");
    assert_eq!(
        error,
        SandboxError::SetupFailed {
            stage: SetupStage::RootConstruction,
            step: SetupStep::BindSource,
            detail: "No such file or directory (os error 2)".to_owned(),
        },
        "the failure locus is recorded, not inferred"
    );

    let absent_image = SandboxSpec::new(
        fixture.at("root"),
        vec!["/bin/there-is-no-such-program".to_owned()],
        Duration::from_secs(30),
    )
    .scratch_in(fixture.scratch())
    .sharing_memory(SurfaceBound::new(64 << 20, 4_096))
    .granting(fixture.running("true").scopes().to_vec());
    let error = sandbox
        .launch(&absent_image)
        .and_then(SandboxHandle::wait)
        .expect_err("the payload image is absent");
    assert!(
        matches!(error, SandboxError::SpawnFailed { .. }),
        "an absent payload image is not a setup failure: {error}"
    );

    assert_eq!(
        run(&sandbox, &fixture.running("exit 3")),
        TerminalOutcome::Exited { code: 3 },
        "and a payload that chose to fail is neither of the above"
    );
}

// ---------------------------------------------------------------------------
// Criterion 10 — per-Waking overhead
// ---------------------------------------------------------------------------

/// Informational, as in the spike: the number is for budgeting rather than a
/// threshold anyone should tune against. What is asserted is only that the
/// overhead is bounded — a composition costing seconds per Waking would be a
/// different design decision, not a slow one.
#[test]
fn criterion_10_a_sandboxed_launch_costs_a_bounded_amount_more_than_a_direct_one() {
    let Some(sandbox) = kernel_sandbox("criterion 10") else {
        return;
    };
    let fixture = Fixture::new();
    let mut samples = Vec::new();
    for _ in 0..7 {
        // One specification per launch, because each Waking gets its own
        // scratch directory; building it is not the launch being measured.
        let spec = fixture
            .running("exit 0")
            .bounded_by(BTreeMap::from([(ResourceCeiling::OpenFiles, 256)]));
        let started = Instant::now();
        assert_eq!(run(&sandbox, &spec), TerminalOutcome::Exited { code: 0 });
        samples.push(started.elapsed());
    }
    samples.sort_unstable();
    let median = samples[samples.len() / 2];
    println!("criterion 10: median sandboxed launch {median:?}");
    assert!(
        median < Duration::from_millis(500),
        "a Waking's isolation should cost milliseconds, not seconds: {median:?}"
    );
}

// ---------------------------------------------------------------------------
// M2.2 §9 — the Runtime realization is the base userspace, and nothing else is
// ---------------------------------------------------------------------------

/// A materialized Runtime realization, of exactly the shape the OCI provider's
/// blob cache produces: an ordinary engine-private directory tree that many
/// Wakings share, holding a dynamically linked executable, the loader and
/// libraries it needs at the absolute paths it looks for them, a top-level
/// symlink, and a file whose bytes prove which tree the payload actually read.
///
/// It is assembled from this host's own `/bin/sh` because the alternative — an
/// image pulled from a registry — is not something a hermetic test suite may
/// reach for. What is being measured is not where the tree came from: it is
/// that the payload's `/usr`, `/lib`, and loader come from *the tree* and from
/// nothing ambient, which is measurable precisely because a sandbox binds only
/// what its specification names.
struct Realization {
    directory: tempfile::TempDir,
}

impl Realization {
    /// The realization, or `None` with a printed reason when this host cannot
    /// say what its own shell is dynamically linked against.
    fn assemble(criterion: &str) -> Option<Self> {
        let held = tempfile::tempdir().unwrap();
        let root = held.path();
        // The shell alone is not a userspace: the scripts these specimens run
        // lean on real external utilities, and a realization missing one would
        // let a refusal assertion pass because the tool was absent rather than
        // because the kernel refused — exactly the false positive this fixture
        // exists to rule out.
        let mut programs = vec![PathBuf::from("/bin/sh")];
        for utility in ["ls", "sort", "tr", "cat", "rm"] {
            let Some(found) = ["/usr/bin", "/bin"]
                .iter()
                .map(|directory| Path::new(directory).join(utility))
                .find(|candidate| candidate.is_file())
            else {
                println!(
                    "SKIPPED {criterion}: this host has no {utility} in /usr/bin or /bin, so \
                     the specimen userspace cannot be assembled"
                );
                return None;
            };
            programs.push(found);
        }
        for program in programs {
            let Some(dependencies) = dynamic_dependencies(&program) else {
                println!(
                    "SKIPPED {criterion}: this host's ldd could not report what {} needs, so \
                     there is no dynamically linked userspace to project",
                    program.display()
                );
                return None;
            };
            for held_path in std::iter::once(program).chain(dependencies) {
                copy_into(root, &held_path);
            }
        }
        std::fs::create_dir_all(root.join("etc")).unwrap();
        std::fs::write(root.join("etc").join("marker"), b"from the realization\n").unwrap();
        // The O0 spike's `lib64 -> lib`, in the one shape a test can rely on
        // whatever this host's own library layout turns out to be.
        std::os::unix::fs::symlink("etc", root.join("etc-alias")).unwrap();
        Some(Self { directory: held })
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    /// Every top-level name the realization projects, which is every top-level
    /// name it has: nothing here collides with a GIWRI facility.
    fn projected(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

/// Reproduces one host file inside the realization at the same absolute path.
fn copy_into(root: &Path, held: &Path) {
    reproduce(held, &root.join(held.strip_prefix("/").unwrap()));
}

/// The whole of §9's composition: the realization's userspace, the declared
/// execution view, GIWRI's own facilities, and nothing else. No host scope is
/// granted — the payload's shell, its loader, and its libraries either come out
/// of the realization or the payload never starts.
fn realized(fixture: &Fixture, realization: &Realization, script: &str) -> SandboxSpec {
    SandboxSpec::new(
        fixture.at("root"),
        vec!["/bin/sh".to_owned(), "-c".to_owned(), script.to_owned()],
        Duration::from_secs(30),
    )
    .scratch_in(fixture.scratch())
    .sharing_memory(SurfaceBound::new(64 << 20, 4_096))
    .projecting(vec![RuntimeProjection::new(
        realization.root().to_path_buf(),
        PathBuf::from("/"),
    )])
    .granting(vec![
        ScopeGrant::new(
            ViewPath::new("/in").unwrap(),
            fixture.at("in"),
            Writability::ReadOnly,
        ),
        ScopeGrant::new(
            ViewPath::new("/out").unwrap(),
            fixture.at("out"),
            Writability::Writable,
        ),
    ])
    .told(BTreeMap::from([(
        // Where the realization's own utilities live — stated rather than
        // left to whichever default an sh with no PATH improvises.
        "PATH".to_owned(),
        "/usr/bin:/bin".to_owned(),
    )]))
    .routing(
        OutputRouting::File(fixture.at("stdout")),
        OutputRouting::File(fixture.at("stderr")),
    )
}

/// §9's acceptance case: a dynamically linked payload runs with no host `/usr`
/// and no host `/lib` anywhere in its namespace, and what it sees at the root
/// is exactly the realization plus the facilities GIWRI creates plus the scopes
/// it declared.
#[test]
fn a_sandboxed_waking_sees_its_realization_its_view_and_giwris_facilities_and_nothing_else() {
    let Some(sandbox) = kernel_sandbox("m2.2 realization projection") else {
        return;
    };
    let Some(realization) = Realization::assemble("m2.2 realization projection") else {
        return;
    };
    let fixture = Fixture::new();

    let spec = realized(
        &fixture,
        &realization,
        "ls -A / | sort | tr '\\n' ' '; echo; cat /etc/marker; \
         test -L /etc-alias && echo 'link kept'; cat /etc-alias/marker; \
         test -e /usr/bin/env && echo 'HOST USR REACHED'; \
         cat /in/input.txt; echo written > /out/made.txt",
    );
    assert_eq!(run(&sandbox, &spec), TerminalOutcome::Exited { code: 0 });

    let said = fixture.said();
    let mut expected: Vec<String> = realization.projected();
    expected.extend(["dev", "home", "proc", "tmp", "in", "out"].map(str::to_owned));
    expected.sort();
    assert_eq!(
        said.lines().next().unwrap_or_default().trim(),
        expected.join(" "),
        "the root holds the realization, the facilities, and the declared view — nothing else"
    );
    assert!(
        said.contains("from the realization"),
        "the payload read the realization's own /etc rather than this host's: {said}"
    );
    assert!(
        said.contains("link kept"),
        "a top-level symlink is reproduced as a symlink, not followed into what it names: {said}"
    );
    assert_eq!(
        said.matches("from the realization").count(),
        2,
        "and the link resolves inside the sandbox, as the O0 spike measured: {said}"
    );
    assert!(
        !said.contains("HOST USR REACHED"),
        "the base userspace comes only from the realization: {said}"
    );
    assert!(
        said.contains("declared"),
        "an ordinary read scope still reads, over projected userspace: {said}"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.at("out").join("made.txt")).unwrap(),
        "written\n",
        "and an ordinary write scope still writes"
    );
}

/// A realization that ships the ordinary top-level directories a real image
/// ships still launches, with GIWRI's own facilities inside them.
///
/// This is the common case rather than a corner: an OCI base image carries
/// `/dev` and `/run` as part of its layer tree. The helper binds and seals each
/// projected entry read-only in one pass, before it binds the device nodes and
/// mounts the secret facility — so if a projection could ever reproduce a
/// facility directory, the facility would land inside a read-only mount and the
/// launch would fail with `EROFS` on the ordinary path.
///
/// It cannot, and this measures that end to end rather than trusting the two
/// places that arrange it: `expand` drops every reserved name — GIWRI's own
/// `/proc`, `/dev`, `/tmp`, and the first component of the declared secret
/// facility — when it turns a whole-tree projection into top-level entries, and
/// `SandboxSpec::validate_runtime` refuses an explicit projection that covers a
/// facility, lies beneath one, or has a declared scope nested under it. Both
/// refuse before anything is bound, with a stated reason rather than a mount
/// failure several steps later. That is the arrangement this test pins: change
/// either and a real payload stops launching.
#[test]
fn a_realization_shipping_giwris_own_facility_directories_still_launches() {
    let Some(sandbox) = kernel_sandbox("m2.2 facility directories in the realization") else {
        return;
    };
    let Some(realization) = Realization::assemble("m2.2 facility directories in the realization")
    else {
        return;
    };
    // What a base image ships and what GIWRI must build inside it are the same
    // two paths.
    for facility in ["dev", "run"] {
        std::fs::create_dir_all(realization.root().join(facility)).unwrap();
    }
    let shipped = realization.root().join("dev/shm");
    std::fs::create_dir_all(&shipped).unwrap();
    std::fs::write(shipped.join("shipped"), "image").unwrap();
    let fixture = Fixture::new();

    let spec = realized(
        &fixture,
        &realization,
        "cat /dev/null && echo 'device nodes bound'; \
         test ! -e /dev/shm/shipped && echo made > /dev/shm/made && echo 'shared memory is ours'; \
         cat /run/giwri-secrets/token; \
         echo written > /out/made.txt && echo 'nested scope writable'",
    )
    .delivering(SecretDelivery::none().into_facility(
        ViewPath::new("/run/giwri-secrets").unwrap(),
        BTreeMap::from([("token".to_owned(), DeliveredSecret::new("ghp_measured"))]),
    ));

    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "stderr: {}",
        fixture.complained()
    );
    let said = fixture.said();
    assert!(
        said.contains("device nodes bound"),
        "a projected /dev is still where GIWRI binds the device nodes: {said}"
    );
    assert!(
        said.contains("shared memory is ours"),
        "a shipped /dev/shm is replaced by the Waking's own: {said}"
    );
    assert!(
        said.contains("ghp_measured"),
        "a projected /run is still where the secret facility is mounted: {said}"
    );
    assert!(
        said.contains("nested scope writable"),
        "and a declared writable scope is still writable: {said}"
    );
}

/// §9's other two acceptance cases, which are one fact: the realization is a
/// read-only base, and it is engine-private state many Wakings share, so a
/// payload that could write through it would be editing every later Waking's
/// userspace. The host tree is read back afterwards rather than trusted.
#[test]
fn the_projected_realization_is_read_only_and_is_no_alias_to_engine_private_state() {
    let Some(sandbox) = kernel_sandbox("m2.2 read-only realization base") else {
        return;
    };
    let Some(realization) = Realization::assemble("m2.2 read-only realization base") else {
        return;
    };
    let fixture = Fixture::new();

    let spec = realized(
        &fixture,
        &realization,
        "echo tampered > /etc/marker || echo 'edit refused'; \
         echo x > /etc/added || echo 'create refused'; \
         rm -f /bin/sh || echo 'removal refused'",
    );
    assert_eq!(run(&sandbox, &spec), TerminalOutcome::Exited { code: 0 });

    let said = fixture.said();
    for refusal in ["edit refused", "create refused", "removal refused"] {
        assert!(
            said.contains(refusal),
            "{refusal} was not: {said} {}",
            fixture.complained()
        );
    }
    assert_eq!(
        std::fs::read_to_string(realization.root().join("etc").join("marker")).unwrap(),
        "from the realization\n",
        "the shared realization on this executor's disk is byte-for-byte what it was"
    );
    assert!(
        !realization.root().join("etc").join("added").exists(),
        "and nothing was added to it"
    );
    assert!(
        realization.root().join("bin").join("sh").is_file(),
        "and nothing was removed from it"
    );
}

/// Refusal rather than downgrade, at the projection: a realization whose tree
/// is not there is a setup failure naming the step, never a sandbox that
/// quietly starts the payload without the userspace it was authorized to have.
#[test]
fn a_realization_that_cannot_be_projected_fails_setup_rather_than_running_without_it() {
    let Some(sandbox) = kernel_sandbox("m2.2 projection refusal") else {
        return;
    };
    let fixture = Fixture::new();
    let spec = SandboxSpec::new(
        fixture.at("root"),
        vec!["/bin/sh".to_owned(), "-c".to_owned(), "exit 0".to_owned()],
        Duration::from_secs(30),
    )
    .scratch_in(fixture.scratch())
    .sharing_memory(SurfaceBound::new(64 << 20, 4_096))
    .projecting(vec![RuntimeProjection::new(
        fixture.at("no-such-realization"),
        PathBuf::from("/"),
    )]);

    let error = sandbox
        .launch(&spec)
        .and_then(SandboxHandle::wait)
        .expect_err("there is no realization to project");
    assert!(
        matches!(
            &error,
            SandboxError::SetupFailed { stage, step, .. }
                if *stage == SetupStage::RootConstruction
                    && *step == SetupStep::RuntimeProjection
        ),
        "a realization that cannot be projected is a named staging failure: {error}"
    );
}

// ---------------------------------------------------------------------------
// M2.3 §8 — a realization that is not a root filesystem, projected member by
// member at the absolute paths its own contents were built to look for
// ---------------------------------------------------------------------------

/// A materialized Nix-shaped realization: a store holding several immutable
/// members, of which a stated closure is only some.
///
/// [`StoreClosure`] is the construction — this host's `/bin/sh` in the
/// executable member, the loader and libraries it needs in
/// [`C_LIBRARY_MEMBER`], each seen at its own native absolute path. What §8
/// adds here is the third member: it sits on the same store, is part of no
/// closure this Waking resolved, and is what makes "unrelated store paths are
/// absent" something a test can observe rather than assume.
struct StoreRealization {
    closure: StoreClosure,
}

/// The member holding the executable this specimen's payload is.
const EXECUTABLE_MEMBER: &str = "8vq5r0k7m3n1p9s6-shell-0.5.12";

/// The member on the store that no closure names.
const UNRELATED_MEMBER: &str = "z9q8w7e6r5t4y3u2-unrelated-package-1.0";

impl StoreRealization {
    /// The realization, or `None` with a printed reason when this host cannot
    /// say what its own shell is dynamically linked against.
    fn assemble(criterion: &str) -> Option<Self> {
        let closure = StoreClosure::assembled(criterion, Path::new("/bin/sh"))?;
        closure.place(
            &Path::new(EXECUTABLE_MEMBER).join("bin"),
            Path::new("/bin/sh"),
        );
        // On the store, in the closure of nothing this Waking resolved.
        closure.write(
            &Path::new(UNRELATED_MEMBER).join("marker"),
            b"another package on this executor's store\n",
        );
        Some(Self { closure })
    }

    /// Where this executor holds the store.
    fn held(&self) -> &Path {
        self.closure.held()
    }

    /// The stated runtime closure, projected read-only member by member.
    fn projections(&self) -> Vec<RuntimeProjection> {
        self.closure
            .projections(&[C_LIBRARY_MEMBER, EXECUTABLE_MEMBER])
    }

    /// The command that starts the payload: one member's loader, told to find
    /// its libraries in that member, running another member's executable.
    fn command(&self, script: &str) -> Vec<String> {
        self.closure.command(
            &member_at(EXECUTABLE_MEMBER).join("bin").join("sh"),
            &["-c", script],
        )
    }
}

/// The whole of §8's composition for a store-shaped realization: the closure,
/// member by member, read-only, at its native absolute paths; GIWRI's own
/// facilities; the declared view; and nothing else. No host scope is granted —
/// the payload's loader, its libraries, and its shell either come out of the
/// projected closure or the payload never starts.
fn realized_from_store(
    fixture: &Fixture,
    realization: &StoreRealization,
    script: &str,
) -> SandboxSpec {
    SandboxSpec::new(
        fixture.at("root"),
        realization.command(script),
        Duration::from_secs(30),
    )
    .scratch_in(fixture.scratch())
    .sharing_memory(SurfaceBound::new(64 << 20, 4_096))
    .projecting(realization.projections())
    .granting(vec![
        ScopeGrant::new(
            ViewPath::new("/in").unwrap(),
            fixture.at("in"),
            Writability::ReadOnly,
        ),
        ScopeGrant::new(
            ViewPath::new("/out").unwrap(),
            fixture.at("out"),
            Writability::Writable,
        ),
    ])
    .routing(
        OutputRouting::File(fixture.at("stdout")),
        OutputRouting::File(fixture.at("stderr")),
    )
}

/// §8's first acceptance case, and the one this whole milestone turns on: an
/// ordinary dynamically linked executable runs from a realization that has no
/// root filesystem at all, resolving its loader and its libraries across two
/// store members at the exact absolute paths those members are named by.
///
/// That the payload exits at all is the measurement. Nothing was mounted at
/// `/`, no host `/lib64` was granted, and the loader named on the command line
/// is a `/nix/store/…` path that exists only because the closure was projected
/// there. The rest of the assertions say what else is true while that is true:
/// `/nix/store` holds exactly the closure and nothing else, the members are
/// read-only, and the skeleton directory the members resolve through is
/// unwritable — not by a rule invented for it, but because Landlock grants
/// write authority over nothing but the facilities and the declared writable
/// scopes.
#[test]
fn a_dynamically_linked_payload_resolves_across_store_members_at_their_native_paths() {
    let Some(sandbox) = kernel_sandbox("m2.3 store projection") else {
        return;
    };
    let Some(realization) = StoreRealization::assemble("m2.3 store projection") else {
        return;
    };
    let fixture = Fixture::new();
    let member = member_at(EXECUTABLE_MEMBER);

    let spec = realized_from_store(
        &fixture,
        &realization,
        &format!(
            "for entry in /*; do echo \"root $entry\"; done; \
             for entry in /nix/store/*; do echo \"member $entry\"; done; \
             test -x {member}/bin/sh && echo 'the executable is where it says it is'; \
             echo tampered > {member}/bin/sh || echo 'edit refused'; \
             echo added > {member}/added || echo 'create refused'; \
             echo added > /nix/store/added || echo 'skeleton refused'; \
             echo added > /nix/added || echo 'skeleton parent refused'; \
             exit 0",
            member = member.display()
        ),
    );
    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "the payload never started: {}",
        fixture.complained()
    );

    let said = fixture.said();
    let roots: Vec<&str> = said
        .lines()
        .filter_map(|line| line.strip_prefix("root "))
        .collect();
    assert_eq!(
        roots,
        [
            "/dev", "/etc", "/home", "/in", "/nix", "/out", "/proc", "/tmp"
        ],
        "the root holds the store's skeleton, the facilities — GIWRI's minimal /etc and the \
         home among them — and the declared view: {said}"
    );
    let members: Vec<&str> = said
        .lines()
        .filter_map(|line| line.strip_prefix("member "))
        .collect();
    assert_eq!(
        members,
        [
            member_at(EXECUTABLE_MEMBER).to_str().unwrap(),
            member_at(C_LIBRARY_MEMBER).to_str().unwrap(),
        ],
        "the store holds exactly the projected closure: {said}"
    );
    assert!(
        said.contains("the executable is where it says it is"),
        "{said}"
    );
    for refusal in [
        "edit refused",
        "create refused",
        "skeleton refused",
        "skeleton parent refused",
    ] {
        assert!(said.contains(refusal), "{refusal} was not: {said}");
    }

    // And the engine-private store this executor shares between Wakings is
    // byte-for-byte what it was.
    assert!(
        realization
            .held()
            .join(EXECUTABLE_MEMBER)
            .join("bin")
            .join("sh")
            .metadata()
            .unwrap()
            .len()
            > 0
    );
    assert!(
        !realization
            .held()
            .join(EXECUTABLE_MEMBER)
            .join("added")
            .exists(),
        "a payload added to the shared store"
    );
}

/// §8's second acceptance case: what the payload cannot see.
///
/// Two absences, and they are different claims. There is no host userspace —
/// no `/usr`, no `/bin`, no `/lib64`, no `/etc` — which is the same law M2.2
/// measured with a rootfs-shaped realization, restated for a realization that
/// never had a root filesystem to begin with. And there is no unrelated store
/// path: a package sitting on this executor's own store, beside the closure
/// members and readable by the engine, is not in the closure and therefore is
/// not there. The host-side assertion at the end is what keeps that from
/// passing because the fixture forgot to create it.
#[test]
fn unrelated_store_paths_and_host_userspace_are_absent_from_the_private_root() {
    let Some(sandbox) = kernel_sandbox("m2.3 store invisibility") else {
        return;
    };
    let Some(realization) = StoreRealization::assemble("m2.3 store invisibility") else {
        return;
    };
    let fixture = Fixture::new();

    let unrelated = member_at(UNRELATED_MEMBER);
    let spec = realized_from_store(
        &fixture,
        &realization,
        &format!(
            "for path in /usr /bin /sbin /lib /lib64 /root /var /etc/ssl /etc/hostname \
             {unrelated} {unrelated}/marker; do \
             test -e \"$path\" && echo \"REACHED $path\"; done; \
             echo 'the payload looked'; exit 0",
            unrelated = unrelated.display()
        ),
    );
    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "the payload never started: {}",
        fixture.complained()
    );

    let said = fixture.said();
    assert!(said.contains("the payload looked"), "{said}");
    assert!(
        !said.contains("REACHED"),
        "the payload reached something the closure never named: {said}"
    );
    assert!(
        realization
            .held()
            .join(UNRELATED_MEMBER)
            .join("marker")
            .is_file(),
        "the unrelated package really is on this executor's store, so its absence \
         inside the sandbox is a projection decision rather than a fixture omission"
    );
}

/// §8's last two acceptance clauses: ordinary workflow state is exactly as
/// writable as it was, and the Runtime's projections contribute nothing that
/// could be harvested.
///
/// The second half is structural rather than filtered — harvest walks the
/// execution view's persistence-eligible scopes, and a Runtime projection is
/// not a scope and has no harvest root, which
/// `giwri_engine::hermetic_store_conformance` pins at the composition seam. What
/// a kernel can add is the physical fact underneath it: the projected closure
/// produces no writable state at all, so there is nothing there for any later
/// policy to have to exclude. What the declared view holds afterwards is what
/// the payload put in it.
#[test]
fn workflow_state_stays_writable_over_a_projected_closure_that_leaves_nothing_to_harvest() {
    let Some(sandbox) = kernel_sandbox("m2.3 workflow state over a store") else {
        return;
    };
    let Some(realization) = StoreRealization::assemble("m2.3 workflow state over a store") else {
        return;
    };
    let fixture = Fixture::new();

    let spec = realized_from_store(
        &fixture,
        &realization,
        "read declared < /in/input.txt; echo \"read $declared\"; \
         echo written > /out/made.txt && echo 'wrote'; \
         echo edited > /in/input.txt || echo 'the read scope is still read-only'; \
         exit 0",
    );
    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "the payload never started: {}",
        fixture.complained()
    );

    let said = fixture.said();
    assert!(said.contains("read declared"), "{said}");
    assert!(said.contains("wrote"), "{said}");
    assert!(
        said.contains("the read scope is still read-only"),
        "a projected closure did not change what a read scope grants: {said}"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.at("out").join("made.txt")).unwrap(),
        "written\n",
        "the harvestable scope holds what the payload wrote, over a store-shaped realization"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.at("in").join("input.txt")).unwrap(),
        "declared\n"
    );
}

// ---------------------------------------------------------------------------
// The one-way STDIO boundary, against a real kernel
// ---------------------------------------------------------------------------

/// The whole of the transport, measured where it actually runs.
///
/// Four facts in one specimen, because they are one mechanism: the declared
/// value reaches the payload's standard input byte for byte; the host path it
/// came from is not visible from inside the sandbox, so the payload received a
/// descriptor rather than a name; both output streams arrive through
/// engine-created FIFOs the payload likewise cannot name; and a payload writing
/// far more than a pipe buffer is drained rather than blocked forever, which is
/// what makes the backpressure real rather than notional.
#[test]
fn the_one_way_stdio_boundary_crosses_a_real_sandbox_in_both_directions() {
    let Some(sandbox) = kernel_sandbox("the one-way STDIO boundary") else {
        return;
    };
    let fixture = Fixture::new();
    let value = fixture.at("in").join("stdin-value");
    std::fs::write(&value, b"the declared value").unwrap();

    let capture = fixture.at("capture");
    std::fs::create_dir_all(&capture).unwrap();
    let out = CaptureEndpoint::create(capture.join("stdout")).unwrap();
    let err = CaptureEndpoint::create(capture.join("stderr")).unwrap();

    // Far more than one pipe buffer, so the payload can only finish if the
    // engine is really draining it while it runs.
    let says = 512 * 1024;
    let spec = fixture
        .running(&format!(
            "cat ; head -c {says} /dev/zero | tr '\\0' x ; ls {} >&2 2>/dev/null ; \
             printf 'complained' >&2",
            value.display()
        ))
        .routing(
            OutputRouting::Pipe(out.path().to_path_buf()),
            OutputRouting::Pipe(err.path().to_path_buf()),
        )
        .reading(InputRouting::File(value.clone()));

    let routing = CaptureRouting::none()
        .draining(
            StreamName::Stdout,
            out,
            CaptureMode::Semantic {
                limit: says as u64 * 2,
            },
        )
        .draining(StreamName::Stderr, err, CaptureMode::Diagnostic);

    let (outcome, mut streams) = sandbox
        .launch(&spec)
        .expect("the sandbox launched")
        .draining(routing)
        .wait_draining()
        .expect("the sandbox ended");

    assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });

    let said = streams.take(StreamName::Stdout).unwrap().unwrap();
    let complained = streams.take(StreamName::Stderr).unwrap().unwrap();

    let bytes = match said.head() {
        CapturedBytes::Resident(bytes) => bytes.clone(),
        CapturedBytes::Spilled(path) => std::fs::read(path).unwrap(),
    };
    assert!(
        bytes.starts_with(b"the declared value"),
        "the declared value reached standard input exactly, and first"
    );
    assert_eq!(
        bytes.len(),
        b"the declared value".len() + says,
        "and everything past a pipe buffer arrived too, which only a reader \
         draining it while the payload ran could produce"
    );
    assert!(said.complete() && !said.breached());

    let complaint = match complained.head() {
        CapturedBytes::Resident(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        CapturedBytes::Spilled(path) => {
            String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned()
        }
    };
    assert!(
        complaint.ends_with("complained"),
        "the second stream arrived through its own FIFO: {complaint}"
    );
    assert!(
        !complaint.contains(&value.display().to_string()),
        "and the payload could not name the host path its own standard input \
         came from, because it was handed a descriptor: {complaint}"
    );
}

/// A descendant that outlives the payload does not hold the write end past
/// stage 2's exit.
///
/// Stage 2 is PID 1 of the payload's PID namespace, so its exit collapses the
/// namespace and every descendant with it. That is what makes the completion
/// grace a no-op on this path — and this is where the claim is measured rather
/// than argued.
#[test]
fn a_descendant_does_not_hold_a_stream_open_past_the_payload_namespace() {
    let Some(sandbox) = kernel_sandbox("a descendant's hold on a stream") else {
        return;
    };
    let fixture = Fixture::new();
    let capture = fixture.at("capture");
    std::fs::create_dir_all(&capture).unwrap();
    let out = CaptureEndpoint::create(capture.join("stdout")).unwrap();

    let spec = fixture
        .running("( sleep 300 ) & printf 'before' ; exit 0")
        .routing(
            OutputRouting::Pipe(out.path().to_path_buf()),
            OutputRouting::Discard,
        );
    let routing = CaptureRouting::none().draining(
        StreamName::Stdout,
        out,
        CaptureMode::Semantic { limit: 1_024 },
    );

    let began = Instant::now();
    let (outcome, mut streams) = sandbox
        .launch(&spec)
        .expect("the sandbox launched")
        .draining(routing)
        .wait_draining()
        .expect("the sandbox ended");
    let took = began.elapsed();

    assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });
    let said = streams.take(StreamName::Stdout).unwrap().unwrap();
    assert!(said.complete(), "the stream reached its own end");
    assert!(
        took < Duration::from_secs(2),
        "the namespace collapse ended the stream, so the completion grace was \
         never reached: {took:?}"
    );
}

/// The exec that runs a just-materialized image is the one most exposed to
/// `ETXTBSY`, and it is the stage-1 helper's, not the engine's.
///
/// The engine writes a payload into an execution view and the helper execs it.
/// Any process that forked while that writing was still open holds an inherited
/// descriptor to the image until its own `exec` clears the close-on-exec flag,
/// and the kernel refuses to execute a file anybody still holds open for
/// writing. That is a race, not a fault: reporting it would fail a Waking that
/// nothing is wrong with. The engine's own spawn of the helper has waited this
/// out for as long as the helper has existed; the helper's spawn of the payload
/// did not, which is the more exposed of the two.
#[test]
fn a_payload_still_being_written_is_waited_out_rather_than_refused() {
    let Some(sandbox) = kernel_sandbox("a transiently busy payload") else {
        return;
    };
    let Some(realization) = Realization::assemble("a transiently busy payload") else {
        return;
    };
    let fixture = Fixture::new();

    // The image the payload runs, held open for writing exactly as a fork that
    // caught the engine mid-materialization would hold it. No truncation: the
    // file stays whole, and only the open descriptor makes it unexecutable.
    let shell = realization.root().join("bin/sh");
    let writer = std::fs::OpenOptions::new()
        .write(true)
        .open(&shell)
        .expect("the realization's own shell is writable by its owner");
    // Longer than a bare fork/exec pair would hold it, so a budget calibrated
    // on scheduling hiccups alone does not cover this.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        drop(writer);
    });

    let outcome = run(&sandbox, &realized(&fixture, &realization, "printf 'ran'"));

    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "a payload somebody is about to stop writing is not an unstartable one"
    );
    assert_eq!(fixture.said(), "ran");
}

// ---------------------------------------------------------------------------
// Reusable cache mounts — an overlay over an immutable generation
// ---------------------------------------------------------------------------

/// One cache's engine-side directories: a generation to read, and the
/// Waking's own upper, work and fallback directories beside it.
struct CacheDirectories {
    lower: PathBuf,
    upper: PathBuf,
    work: PathBuf,
    fallback: PathBuf,
}

impl CacheDirectories {
    fn under(fixture: &Fixture, waking: &str) -> Self {
        let lower = fixture.at("generation");
        std::fs::create_dir_all(&lower).unwrap();
        let directories = Self {
            lower,
            upper: fixture.at(&format!("{waking}-upper")),
            work: fixture.at(&format!("{waking}-work")),
            fallback: fixture.at(&format!("{waking}-fallback")),
        };
        for directory in [&directories.upper, &directories.work, &directories.fallback] {
            std::fs::create_dir_all(directory).unwrap();
        }
        directories
    }

    fn mount(&self) -> giwri_sandbox::CacheMount {
        giwri_sandbox::CacheMount::new(
            giwri_grammar::CacheName::new("c").unwrap(),
            ViewPath::new("/cache/c").unwrap(),
            self.lower.clone(),
            self.upper.clone(),
            self.work.clone(),
            self.fallback.clone(),
        )
    }
}

fn run_reporting(
    sandbox: &LinuxNamespaceSandbox,
    spec: &SandboxSpec,
) -> (TerminalOutcome, Vec<giwri_sandbox::CacheFallback>) {
    let (outcome, _, fallbacks) = sandbox
        .launch(spec)
        .and_then(SandboxHandle::wait_reporting)
        .unwrap_or_else(|error| panic!("the sandbox did not run: {error}"));
    (outcome, fallbacks)
}

/// The cache path is an overlay with the options the plan fixes; the
/// payload reads the generation and writes privately; every write lands in
/// the Waking's upper layer and the generation is untouched; and the cache
/// grants nothing beside itself.
#[test]
fn a_cache_is_an_overlay_whose_writes_land_in_upper_and_never_in_the_generation() {
    let Some(sandbox) = kernel_sandbox("cache overlay") else {
        return;
    };
    let fixture = Fixture::new();
    let cache = CacheDirectories::under(&fixture, "w");
    std::fs::write(cache.lower.join("old"), b"lower\n").unwrap();
    std::fs::write(cache.lower.join("gone"), b"doomed\n").unwrap();
    std::fs::create_dir(cache.lower.join("before")).unwrap();
    std::fs::write(cache.lower.join("before/kept"), b"kept\n").unwrap();
    let spec = fixture
        .running(
            "grep -q '^lower$' /cache/c/old || exit 11; \
             echo new > /cache/c/new || exit 12; \
             echo changed > /cache/c/old || exit 13; \
             rm /cache/c/gone || exit 14; \
             chmod 600 /cache/c/old || exit 15; \
             line=$(grep ' /cache/c ' /proc/self/mountinfo) || exit 16; \
             case \"$line\" in *' - overlay '*) ;; *) exit 17 ;; esac; \
             case \"$line\" in *userxattr*) ;; *) exit 18 ;; esac; \
             case \"$line\" in *redirect_dir=nofollow*) ;; *redirect_dir=*) exit 18 ;; esac; \
             mv /cache/c/before /cache/c/after || exit 21; \
             case \"$line\" in *metacopy=on*|*index=on*) exit 19 ;; esac; \
             touch /cache/escape 2>/dev/null && exit 20; \
             exit 0",
        )
        .mounting_caches(vec![cache.mount()]);
    let (outcome, fallbacks) = run_reporting(&sandbox, &spec);
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "(11 lower unreadable, 12–15 cache unwritable, 16–19 not the fixed overlay, \
         20 the cache's parent writable, 21 a lower directory unrenamable) {}",
        fixture.complained()
    );
    assert!(fallbacks.is_empty(), "{fallbacks:?}");

    assert_eq!(std::fs::read(cache.lower.join("old")).unwrap(), b"lower\n");
    assert!(cache.lower.join("gone").exists());
    assert!(!cache.lower.join("new").exists());
    assert_eq!(std::fs::read(cache.upper.join("new")).unwrap(), b"new\n");
    assert_eq!(
        std::fs::read(cache.upper.join("old")).unwrap(),
        b"changed\n"
    );
    // No redirect is ever made, whether or not mountinfo names the mode: a
    // renamed lower directory is copied whole, where a redirect would leave
    // an empty one pointing at its old name.
    assert_eq!(
        std::fs::read(cache.upper.join("after/kept")).unwrap(),
        b"kept\n"
    );
    let erasure = std::fs::symlink_metadata(cache.upper.join("gone")).unwrap();
    assert_eq!(
        (erasure.mode() & 0o170_000, erasure.rdev()),
        (0o020_000, 0),
        "an unprivileged overlay whites out with a 0/0 character device"
    );
    assert!(
        std::fs::read_dir(&cache.fallback).unwrap().next().is_none(),
        "the fallback is not used when the overlay mounts"
    );
}

/// Namespace root keeps capabilities the ordinary identity drops. None of
/// them reaches past the overlay: its writes and erasures stay in the upper
/// layer, owned on the host as the ordinary identity's are so the engine can
/// publish them, and it cannot unmount the overlay to stand on what is beneath.
#[test]
fn a_root_payload_writes_a_cache_as_an_ordinary_one_does() {
    let Some(sandbox) = kernel_sandbox("cache under namespace root") else {
        return;
    };
    let fixture = Fixture::new();
    let cache = CacheDirectories::under(&fixture, "w");
    std::fs::write(cache.lower.join("old"), b"lower\n").unwrap();
    std::fs::write(cache.lower.join("gone"), b"doomed\n").unwrap();
    let spec = fixture
        .running(
            "[ \"$(id -u)\" = 0 ] || exit 11; \
             echo changed > /cache/c/old || exit 12; \
             rm /cache/c/gone || exit 13; \
             umount /cache/c 2>/dev/null && exit 14; \
             grep -q ' /cache/c .* - overlay ' /proc/self/mountinfo || exit 15; \
             exit 0",
        )
        .identifying_payload_as(giwri_grammar::PayloadIdentity::Root)
        .mounting_caches(vec![cache.mount()]);
    let (outcome, fallbacks) = run_reporting(&sandbox, &spec);
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "(11 not root, 12–13 cache unwritable, 14–15 the overlay came off) {}",
        fixture.complained()
    );
    assert!(fallbacks.is_empty(), "{fallbacks:?}");

    assert_eq!(std::fs::read(cache.lower.join("old")).unwrap(), b"lower\n");
    assert!(cache.lower.join("gone").exists());
    let written = std::fs::metadata(cache.upper.join("old")).unwrap();
    let owner = std::fs::metadata(&cache.upper).unwrap();
    assert_eq!((written.uid(), written.gid()), (owner.uid(), owner.gid()));
}

/// Two Wakings on one generation each see only their own writes, while both
/// are running.
#[test]
fn a_concurrent_waking_on_the_same_cache_does_not_see_this_wakings_writes() {
    let Some(sandbox) = kernel_sandbox("cache isolation") else {
        return;
    };
    let fixture = Fixture::new();
    let first = CacheDirectories::under(&fixture, "first");
    let second = CacheDirectories::under(&fixture, "second");
    let writer = sandbox
        .launch(
            &fixture
                .running("echo mine > /cache/c/mine && sleep 4")
                .mounting_caches(vec![first.mount()]),
        )
        .expect("the writer launches");
    std::thread::sleep(Duration::from_secs(1));
    let (outcome, _) = run_reporting(
        &sandbox,
        &fixture
            .running("[ ! -e /cache/c/mine ] || exit 31")
            .mounting_caches(vec![second.mount()]),
    );
    assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });
    assert_eq!(
        writer.wait().expect("the writer ends"),
        TerminalOutcome::Exited { code: 0 }
    );
    assert!(first.upper.join("mine").exists());
    assert!(!second.upper.join("mine").exists());
}

/// A cache whose overlay cannot be mounted — here, a generation that is not
/// there — is the empty private fallback directory instead, and the report
/// says which cache fell back and why.
#[test]
fn a_cache_whose_overlay_cannot_mount_is_an_empty_private_directory_reported_as_such() {
    let Some(sandbox) = kernel_sandbox("cache fallback") else {
        return;
    };
    let fixture = Fixture::new();
    let cache = CacheDirectories::under(&fixture, "w");
    std::fs::remove_dir(&cache.lower).unwrap();
    let spec = fixture
        .running("[ -z \"$(ls -A /cache/c)\" ] || exit 21; echo x > /cache/c/x || exit 22")
        .mounting_caches(vec![cache.mount()]);
    let (outcome, fallbacks) = run_reporting(&sandbox, &spec);
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "{}",
        fixture.complained()
    );
    assert_eq!(fallbacks.len(), 1, "{fallbacks:?}");
    assert_eq!(fallbacks[0].cache().as_str(), "c");
    assert_ne!(fallbacks[0].reason(), "");
    assert!(cache.fallback.join("x").exists());
    assert!(std::fs::read_dir(&cache.upper).unwrap().next().is_none());
}
