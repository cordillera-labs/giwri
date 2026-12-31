//! The M2.2 O6 least-authority conformance specimen, measured against a real
//! kernel: does a payload inside a projected Runtime realization actually see
//! only its own Runtime's declared secrets, and nothing an ambient host
//! account would carry.
//!
//! `crates/giwri-engine/src/hermetic_least_authority_conformance.rs` proves the
//! specification-level half of this claim — that the `SandboxSpec` a Waking
//! would run under carries exactly one Runtime's secrets and network
//! authority, composed from a real OCI realization, never another Runtime's.
//! This file is that claim's kernel half: given the *same* delivery shapes
//! (`SecretDelivery`, a projected [`RuntimeProjection`]), does a real mount
//! namespace actually enforce what the specification says. It reuses
//! `crates/giwri-sandbox/tests/kernel_isolation.rs`'s host-aware skip
//! convention rather than a shared module, since no shared test-support
//! module exists yet in this crate (see this file's own note below).
//!
//! # Host-awareness, exactly as `kernel_isolation.rs`
//!
//! Every criterion here needs a kernel that grants unprivileged user
//! namespaces. On a host that refuses — the Ubuntu-family default this
//! repository develops on — every kernel-dependent test skips with a printed
//! reason, and [`availability_is_measured`] always runs and always asserts the
//! precise refusal, so this file is never silently empty. Run with
//! `--nocapture` to see which criteria skipped and why.
//!
//! # Why the fixture is duplicated rather than shared
//!
//! `kernel_isolation.rs` and this file are separate integration-test
//! binaries, so neither can `use` the other's local helpers — Rust gives each
//! `tests/*.rs` file its own crate. Factoring the skip helper and the
//! realization fixture into a shared `tests/support/` module is a real
//! improvement a later pass can make once more than one specimen needs it;
//! this file duplicates the small pieces it needs (`kernel_sandbox`,
//! `Realization::assemble`) rather than reshaping `kernel_isolation.rs` to
//! export them.
//!
//! # What this specimen deliberately does not claim
//!
//! Every payload here runs to completion, receives exactly the secrets its
//! own delivery declares, and cannot see another delivery's — but a process
//! that legitimately receives a credential may still copy it into its own
//! output, a file, or the network. Nothing here or in
//! `crate::runtime_conformance`/`hermetic_least_authority_conformance` claims
//! otherwise (their own module docs draw the same line).
#![cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
// justification: a payload's captured stdout/stderr is read best-effort;
// an unreadable capture is an empty observation, not a failure to propagate.

use giwri_grammar::ViewPath;
use giwri_sandbox::{
    Availability, DeliveredSecret, LinuxNamespaceSandbox, RuntimeProjection, Sandbox, SandboxSpec,
    ScopeGrant, SecretDelivery, SharedMemoryBound, TerminalOutcome, UnavailableReason, Writability,
    probe,
};
use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// The helper this test binary was built alongside.
const HELPER: &str = env!("CARGO_BIN_EXE_giwri-sandbox-helper");

fn sandbox() -> LinuxNamespaceSandbox {
    LinuxNamespaceSandbox::unconfined_at(HELPER)
}

/// The one probe this test binary performs, on the real helper. Duplicated
/// from `kernel_isolation.rs` (see module doc): each `tests/*.rs` file is its
/// own compilation unit.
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
        let leaf = root.join("sandbox-probe");
        drop(std::fs::remove_dir_all(&leaf));
        probe(&sandbox(), leaf)
    })
}

/// The sandbox to measure a criterion against, or `None` with a printed
/// reason when this host will not create one.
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

/// Always runs, always asserts: the fact that keeps every skip above honest.
///
/// A skip is only legitimate when the host is what refused. These five reasons
/// name a host facility an operator controls — no helper binary, a helper the
/// host will not confine, no unprivileged user namespace (the `AppArmor`
/// default this repository develops on), a namespace whose mount topology the
/// host forbids, or a kernel without enforcing Landlock. Every other reason —
/// a protocol mismatch, a helper that died mid-setup, a probe that failed
/// somewhere naming no host facility — is GIWRI's own defect wearing an
/// unavailability's clothes, and it fails this binary rather than skipping it
/// silently.
#[test]
fn availability_is_measured() {
    const HOST_LIMITATIONS: [UnavailableReason; 5] = [
        UnavailableReason::HelperMissing,
        UnavailableReason::HelperUnconfined,
        UnavailableReason::UsernsDenied,
        UnavailableReason::MountDenied,
        UnavailableReason::LandlockUnavailable,
    ];

    match availability() {
        Availability::Available => {
            println!("this host provides unprivileged kernel-enforced isolation");
        }
        Availability::Unavailable(unavailability) => {
            println!("fail-closed — {unavailability}");
            assert!(
                HOST_LIMITATIONS.contains(&unavailability.reason()),
                "the criteria below skip for a host limitation, and {:?} is not one: {unavailability}",
                unavailability.reason()
            );
            assert!(
                !unavailability.diagnosis().is_empty(),
                "an unavailability an operator cannot act on is not a diagnosis: {unavailability}"
            );
        }
    }
}

/// One sandboxed launch's engine-side world.
struct Fixture {
    directory: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(directory.path().join("in")).unwrap();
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
        .and_then(giwri_sandbox::SandboxHandle::wait)
        .unwrap_or_else(|error| panic!("the sandbox did not run: {error}"))
}

/// A materialized Runtime realization, of the O0/O3 shape: this host's own
/// `/bin/sh`, its loader, and its libraries, at the absolute paths they need.
/// Duplicated from `kernel_isolation.rs`'s `Realization` (see module doc).
struct Realization {
    directory: tempfile::TempDir,
}

impl Realization {
    fn assemble(criterion: &str) -> Option<Self> {
        let held = tempfile::tempdir().unwrap();
        let root = held.path();
        // The shell alone is not a userspace: these specimens read and list
        // with real external utilities, and a missing tool would fail (or,
        // worse, pass) an assertion for a reason that has nothing to do with
        // the authority boundary being measured.
        let mut programs = vec![PathBuf::from("/bin/sh")];
        for utility in ["ls", "sort", "tr", "cat", "stat", "id", "sed"] {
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
        Some(Self { directory: held })
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }
}

fn dynamic_dependencies(program: &Path) -> Option<Vec<PathBuf>> {
    let output = std::process::Command::new("ldd")
        .arg(program)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut paths = Vec::new();
    for line in text.lines() {
        let candidate = line.rsplit(" => ").next().unwrap_or(line);
        let candidate = candidate.split(" (").next().unwrap_or(candidate).trim();
        let path = Path::new(candidate);
        if path.is_absolute() && path.is_file() {
            paths.push(path.to_path_buf());
        }
    }
    (!paths.is_empty()).then_some(paths)
}

fn copy_into(root: &Path, held: &Path) {
    use std::os::unix::fs::PermissionsExt as _;

    let target = root.join(held.strip_prefix("/").unwrap());
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::copy(held, &target).unwrap();
    let mode = std::fs::metadata(held).unwrap().permissions().mode();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// The credential only `repair`'s delivery carries.
const MODEL_CREDENTIAL: &str = "specimen-MODELMARKER-least-authority";

/// The credential only `publish`'s delivery carries.
const PUBLISH_CREDENTIAL: &str = "specimen-PUBLISHMARKER-least-authority";

/// A sandbox specification projecting `realization` at `/`, scoped exactly as
/// `kernel_isolation.rs`'s own `realized()` helper, delivering `secrets`.
fn spec(
    fixture: &Fixture,
    realization: &Realization,
    script: &str,
    secrets: SecretDelivery,
) -> SandboxSpec {
    SandboxSpec::new(
        fixture.at("root"),
        vec!["/bin/sh".to_owned(), "-c".to_owned(), script.to_owned()],
        Duration::from_secs(30),
    )
    .scratch_in(fixture.scratch())
    .sharing_memory(SharedMemoryBound::new(64 << 20, 4_096))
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
    .told(std::collections::BTreeMap::from([(
        // Where the realization's own utilities live — stated rather than
        // left to whichever default an sh with no PATH improvises.
        "PATH".to_owned(),
        "/usr/bin:/bin".to_owned(),
    )]))
    .routing(
        giwri_sandbox::OutputRouting::File(fixture.at("stdout")),
        giwri_sandbox::OutputRouting::File(fixture.at("stderr")),
    )
    .delivering(secrets)
}

/// §11's central kernel claim: a payload realized from a projected rootfs and
/// delivered `repair`'s own secret reads exactly that secret, and observably
/// cannot read `publish`'s — the file is simply not there, and the variable is
/// simply unset, rather than anything the payload had to be trusted to avoid.
#[test]
fn a_repair_payload_sees_its_own_delivered_secret_and_not_publishs() {
    let Some(sandbox) = kernel_sandbox("O6 repair separation") else {
        return;
    };
    let Some(realization) = Realization::assemble("O6 repair separation") else {
        return;
    };
    let fixture = Fixture::new();

    let secrets = SecretDelivery::none().telling(BTreeMap::from([(
        "MODEL_API_KEY".to_owned(),
        DeliveredSecret::new(MODEL_CREDENTIAL),
    )]));
    let launch = spec(
        &fixture,
        &realization,
        "printf 'model=%s ' \"$MODEL_API_KEY\"; \
         if [ -e /run/giwri-secrets/publish-token ]; \
         then printf 'publish=present'; else printf 'publish=absent'; fi",
        secrets,
    );

    let outcome = run(&sandbox, &launch);
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "stderr: {}",
        fixture.complained()
    );
    assert_eq!(
        fixture.said(),
        format!("model={MODEL_CREDENTIAL} publish=absent"),
        "repair reads exactly its own secret, and publish's file is simply not there"
    );
}

/// §11's other separation direction: `publish`'s file-delivered secret is
/// readable at exactly its declared facility path, at exactly §8.0's
/// permissions, and `repair`'s environment variable is simply unset.
#[test]
fn a_publish_payload_sees_its_own_delivered_secret_and_not_repairs() {
    let Some(sandbox) = kernel_sandbox("O6 publish separation") else {
        return;
    };
    let Some(realization) = Realization::assemble("O6 publish separation") else {
        return;
    };
    let fixture = Fixture::new();

    let facility = ViewPath::new("/run/giwri-secrets").unwrap();
    let secrets = SecretDelivery::none().into_facility(
        facility,
        BTreeMap::from([(
            "publish-token".to_owned(),
            DeliveredSecret::new(PUBLISH_CREDENTIAL),
        )]),
    );
    let launch = spec(
        &fixture,
        &realization,
        "printf 'publish=%s|%s:%s ' \
             \"$(cat /run/giwri-secrets/publish-token)\" \
             \"$(stat -c %a /run/giwri-secrets)\" \
             \"$(stat -c %a /run/giwri-secrets/publish-token)\"; \
         if [ -n \"$MODEL_API_KEY\" ]; \
         then printf 'model=present'; else printf 'model=absent'; fi; \
         ls /run/giwri-secrets | tr '\\n' ',' > /out/listing",
        secrets,
    );

    let outcome = run(&sandbox, &launch);
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "stderr: {}",
        fixture.complained()
    );
    assert_eq!(
        fixture.said(),
        format!("publish={PUBLISH_CREDENTIAL}|700:600 model=absent"),
        "publish reads exactly its own file, at §8.0's owner-only permissions — 0700 \
         facility, 0600 file — and repair's environment variable is simply unset"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.at("out").join("listing")).unwrap(),
        "publish-token,",
        "the facility holds exactly publish's own file, never repair's"
    );

    // R6's structural halves, in this composed context: nothing reached the
    // host, and the facility leaves no host residue once the sandbox exits.
    assert!(
        !fixture.at("root").join("run").exists(),
        "the facility was mounted inside the namespace and left nothing behind"
    );
}

/// A `test` Waking declares no secret at all, and receives none: no facility,
/// no environment entry, over the same projected realization the other two
/// Runtimes share.
#[test]
fn a_test_payload_with_no_declared_secret_receives_neither() {
    let Some(sandbox) = kernel_sandbox("O6 test receives nothing") else {
        return;
    };
    let Some(realization) = Realization::assemble("O6 test receives nothing") else {
        return;
    };
    let fixture = Fixture::new();

    let launch = spec(
        &fixture,
        &realization,
        "if [ -n \"$MODEL_API_KEY\" ]; then printf 'model=present '; else printf 'model=absent '; fi; \
         if [ -e /run/giwri-secrets ]; then printf 'facility=present'; else printf 'facility=absent'; fi",
        SecretDelivery::none(),
    );

    let outcome = run(&sandbox, &launch);
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "stderr: {}",
        fixture.complained()
    );
    assert_eq!(
        fixture.said(),
        "model=absent facility=absent",
        "a Runtime that declares nothing is delivered nothing"
    );
}

/// The behavioral half of "no ambient host credential visibility": the
/// projected root holds only the realization, GIWRI's own facilities, and the
/// declared view — the classic host credential-bearing locations
/// (`~/.docker`, `~/.ssh`, `~/.aws`, and a `/home`/`/root` to hold them at
/// all) are simply absent, over the same composition the secret tests above
/// use.
#[test]
fn no_ambient_host_credential_location_is_visible_from_inside() {
    let Some(sandbox) = kernel_sandbox("O6 no ambient host credentials") else {
        return;
    };
    let Some(realization) = Realization::assemble("O6 no ambient host credentials") else {
        return;
    };
    let fixture = Fixture::new();

    let script = "
        for shape in /root /root/.ssh /root/.docker /root/.aws \
                     /root/.docker/config.json
        do
            if [ -e \"$shape\" ]
            then printf '%s=PRESENT ' \"$shape\"
            else printf '%s=absent ' \"$shape\"
            fi
        done
        while IFS=: read -r user rest; do printf 'account=%s ' \"$user\"; done < /etc/passwd
        printf 'homes=%s ' \"$(ls -A /home | tr '\\n' ',')\"
        printf 'home=%s ' \"$(ls -A /home/giwri | tr '\\n' ',')\"
        ls -a / | sort | tr '\\n' ' '
    ";
    let launch = spec(&fixture, &realization, script, SecretDelivery::none());

    let outcome = run(&sandbox, &launch);
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "stderr: {}",
        fixture.complained()
    );
    let said = fixture.said();
    for shape in [
        "/root=absent",
        "/root/.ssh=absent",
        "/root/.docker=absent",
        "/root/.aws=absent",
        "/root/.docker/config.json=absent",
        // The only account is GIWRI's generated one: nothing of the host's.
        "account=giwri ",
        // The only home is GIWRI's own, empty: nothing of the host's.
        "homes=giwri, ",
        "home= ",
    ] {
        assert!(said.contains(shape), "{shape} was not: {said}");
    }
    assert_eq!(said.matches("account=").count(), 1, "one account: {said}");
    let root: Vec<&str> = said.split_whitespace().collect();
    assert!(
        !root.contains(&"root"),
        "root must never appear at the projected root: {root:?}"
    );
}

/// The identity half of least authority, inside a projected Runtime rather
/// than over the host's own userspace.
///
/// A projected realization is exactly where an image's own account metadata
/// could have crept in, so this measures what the payload actually observes
/// there: the fixed non-root identity, no mapped supplementary-group
/// authority, and none of the capabilities stage 2 spent building the root.
/// Its owner-only secret is still readable at §8.0's permissions, and what it
/// writes through a writable scope still lands owned by the invoking host
/// account — the identity is portable inside the sandbox and mapped outside it.
#[test]
fn a_projected_payload_runs_as_the_fixed_non_root_identity() {
    let Some(sandbox) = kernel_sandbox("O6 payload identity") else {
        return;
    };
    let Some(realization) = Realization::assemble("O6 payload identity") else {
        return;
    };
    let fixture = Fixture::new();

    let secrets = SecretDelivery::none().into_facility(
        ViewPath::new("/run/giwri-secrets").unwrap(),
        BTreeMap::from([(
            "publish-token".to_owned(),
            DeliveredSecret::new(PUBLISH_CREDENTIAL),
        )]),
    );
    let launch = spec(
        &fixture,
        &realization,
        "printf 'uid=%s gid=%s groups=%s owner=%s ' \"$(id -u)\" \"$(id -g)\" \"$(id -G)\" \
         \"$(stat -c %u /run/giwri-secrets/publish-token)\"; \
         printf 'secret=%s ' \"$(cat /run/giwri-secrets/publish-token)\"; \
         sed -n 's/^\\(CapPrm\\|CapEff\\|CapInh\\|CapAmb\\|CapBnd\\):[[:space:]]*/\\1=/p' /proc/self/status \
         | tr '\\n' ' '; \
         echo projected > /out/identity-output",
        secrets,
    );

    let outcome = run(&sandbox, &launch);
    assert_eq!(
        outcome,
        TerminalOutcome::Exited { code: 0 },
        "stderr: {}",
        fixture.complained()
    );
    let said = fixture.said();
    assert!(
        said.contains("uid=1000 gid=1000"),
        "the projected payload observes the fixed identity: {said}"
    );
    assert!(
        said.contains("owner=1000"),
        "its own secret facility is owned by the identity that must read it: {said}"
    );
    assert!(
        said.contains(&format!("secret={PUBLISH_CREDENTIAL}")),
        "owner-only delivery survives the identity boundary: {said}"
    );
    let groups = said
        .split(" groups=")
        .nth(1)
        .and_then(|tail| tail.split(" owner=").next())
        .expect("the specimen printed its supplementary groups");
    assert!(
        groups
            .split_whitespace()
            .all(|group| group == "1000" || group == "65534"),
        "no host supplementary group is mapped into the sandbox identity: {said}"
    );
    for cleared in [
        "CapPrm=0000000000000000",
        "CapEff=0000000000000000",
        "CapInh=0000000000000000",
        "CapAmb=0000000000000000",
        "CapBnd=0000000000000000",
    ] {
        assert!(
            said.contains(cleared),
            "construction authority must not reach the payload, missing {cleared}: {said}"
        );
    }

    let written = std::fs::metadata(fixture.at("out").join("identity-output"))
        .expect("the payload wrote through its writable scope");
    let host = std::fs::metadata(fixture.at("out")).expect("the scope exists on the host");
    assert_eq!(
        (written.uid(), written.gid()),
        (host.uid(), host.gid()),
        "the portable inner identity still maps out to the invoking host account"
    );
}
