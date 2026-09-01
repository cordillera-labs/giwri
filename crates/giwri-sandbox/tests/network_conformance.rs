//! M2.2 §10 — DNS, TLS, and network usability, measured rather than asserted.
//!
//! The plan states the law this file exists to prove:
//!
//! > Prove a representative network workload with DNS resolution and TLS
//! > validation when `network` is granted, and denial when it is absent.
//! > Provider-supplied userspace must provide required trust/runtime facilities
//! > rather than GIWRI ambiently copying host `/etc` or trust state.
//!
//! # The network model this measures, exactly
//!
//! `docs/execution-sandbox-isolation.md` describes it and this file holds it to
//! it. Denial is an empty network namespace: `lo` exists, it is down, and a
//! connection fails immediately rather than hanging. A grant is the *absence*
//! of `CLONE_NEWNET`, so a granted Waking keeps the engine's own network
//! namespace — coarse, recorded as coarse, and the reason a loopback endpoint
//! this test process owns is reachable from inside the sandbox at all.
//!
//! That is what makes a hermetic specimen possible. Nothing here leaves the
//! loopback interface, and nothing here contacts a name server, a registry, or
//! a certificate authority on the internet.
//!
//! # What "representative" means for the landed workload
//!
//! The payload is an ordinary dynamically linked program that does what a real
//! network workload does, in the order it does it:
//!
//! ```text
//! read /proc/net/dev            what reachability does this Waking actually have
//! getaddrinfo("<name>", port)   resolve a name through libc, not through an address literal
//! connect                       an ordinary TCP connection
//! load the OS trust store       whatever this root says the trust anchors are
//! TLS handshake + verification  a real rustls client against a real TLS server
//! request/response              bytes across the validated channel
//! ```
//!
//! Name resolution is the libc path — `ToSocketAddrs` is `getaddrinfo(3)` — and
//! every input to it is supplied by the projected realization: its
//! `/etc/nsswitch.conf` states the policy, its `/etc/hosts` holds the database,
//! and its `/etc/resolv.conf` is the resolver configuration. The claim being
//! measured is *not* that a DNS packet crossed a wire; it is that a payload
//! resolving a name reads the realization's resolver configuration and never
//! this host's. A name server of GIWRI's own could not strengthen that: a
//! resolver reached through `resolv.conf` is reachable only on port 53, which
//! an unprivileged test process cannot bind, so an in-process name server would
//! have had to be reached through a resolver GIWRI wrote itself — which is less
//! representative than libc's, not more. `DEFERRED.md` records the graduated
//! network grant that would let a future specimen own the namespace it resolves
//! in.
//!
//! Trust is the same shape. The payload loads the operating system trust store
//! the way any TLS client does, and inside the sandbox that store is the
//! realization's `/etc/ssl/certs` — which holds one throwaway authority this
//! test process generated moments earlier and which exists nowhere on this
//! host. [`the_conformance_authority_is_not_trusted_by_this_host`] proves the
//! second half of that sentence unconditionally, so a passing granted case
//! cannot be explained by ambient trust.
//!
//! # Host-aware, which is not the same as optional
//!
//! Four tests here need no kernel and always run: the source scan, the
//! projection algebra, the endpoint's own trust behaviour on this host, and the
//! completeness of the fixture realization the sandboxed cases project. The
//! two that need a real sandbox ask [`kernel_sandbox`] first and skip with a
//! printed reason, exactly as `tests/kernel_isolation.rs` does. The skip helper
//! is restated rather than shared because an integration test is its own
//! binary and the two files have no other common ground; both remain readable
//! alone.
//!
//! Run with `--nocapture` to see which cases skipped and why.
#![cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
// justification: this file measures host state with best-effort reads (/proc,
// /etc, a payload's captured stdout/stderr) where a missing or unreadable
// file is a valid empty observation rather than a failure to propagate.

use giwri_definition::Capability;
use giwri_sandbox::{
    Availability, GIWRI_FACILITIES, LinuxNamespaceSandbox, NetworkAuthority, OutputRouting,
    ProjectedEntry, RuntimeProjection, Sandbox, SandboxHandle, SandboxSpec, TerminalOutcome, probe,
};
use std::io::{Read as _, Write as _};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection};

/// The helper this test binary was built alongside, which is the artifact under
/// test.
const HELPER: &str = env!("CARGO_BIN_EXE_giwri-sandbox-helper");

/// The name the fixture realization's own `/etc/hosts` resolves, and the name
/// the endpoint's certificate is issued for. It is under `.test`, which
/// RFC 6761 reserves precisely so that it can never be delegated.
const ENDPOINT_NAME: &str = "endpoint.giwri.test";

/// Where the workload lives inside the fixture realization.
const WORKLOAD_PATH: &str = "/usr/local/bin/giwri-network-conformance";

/// How the harness tells the workload it is the payload rather than an ordinary
/// test run, and what to reach.
const ROLE_VARIABLE: &str = "GIWRI_O5_ROLE";
const AUTHORITY_VARIABLE: &str = "GIWRI_O5_AUTHORITY";

/// What the client says and what a validated channel says back.
const REQUEST: &[u8] = b"giwri-o5\n";
const RESPONSE: &[u8] = b"giwri-o5-validated\n";

// ---------------------------------------------------------------------------
// The hermetic TLS endpoint, and the authority that signs for it
// ---------------------------------------------------------------------------

/// A throwaway certificate authority, and a leaf it signed for
/// [`ENDPOINT_NAME`] and for `127.0.0.1`.
///
/// Both subject alternative names are present for one reason: the sandboxed
/// case reaches the endpoint by *name*, because resolving that name through the
/// realization's own configuration is half of what is being measured, while the
/// unconditional cases reach it by address, because this host's resolver knows
/// nothing about `.test` and must not be asked to.
struct Authority {
    ca_pem: String,
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
}

impl Authority {
    fn mint() -> Self {
        use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair};

        let ca_key = KeyPair::generate().unwrap();
        let mut ca_params = CertificateParams::new(Vec::new()).unwrap();
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        ca_params
            .distinguished_name
            .push(DnType::CommonName, "GIWRI O5 conformance authority");
        let ca = ca_params.self_signed(&ca_key).unwrap();
        let issuer = Issuer::from_params(&ca_params, &ca_key);

        let leaf_key = KeyPair::generate().unwrap();
        let mut leaf_params =
            CertificateParams::new(vec![ENDPOINT_NAME.to_owned(), "127.0.0.1".to_owned()]).unwrap();
        leaf_params
            .distinguished_name
            .push(DnType::CommonName, ENDPOINT_NAME);
        let leaf = leaf_params.signed_by(&leaf_key, &issuer).unwrap();

        Self {
            ca_pem: ca.pem(),
            chain: vec![leaf.der().clone(), ca.der().clone()],
            key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
        }
    }
}

/// A real TLS server on the loopback interface, in this process, for as long as
/// the value lives.
struct Endpoint {
    address: SocketAddr,
    ca_pem: String,
    stopping: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Endpoint {
    fn start() -> Self {
        let authority = Authority::mint();
        let config = Arc::new(
            ServerConfig::builder()
                .with_no_client_auth()
                .with_single_cert(authority.chain.clone(), authority.key.clone_key())
                .unwrap(),
        );
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let stopping = Arc::new(AtomicBool::new(false));
        let halt = Arc::clone(&stopping);
        let worker = std::thread::spawn(move || {
            for accepted in listener.incoming() {
                if halt.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(socket) = accepted {
                    // justification: a refused handshake is a case this file
                    // deliberately measures, so it ends this connection and
                    // nothing else.
                    #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                    let _ = answer(socket, &config);
                }
            }
        });
        Self {
            address,
            ca_pem: authority.ca_pem,
            stopping,
            worker: Some(worker),
        }
    }

    /// What a payload is told to reach, in `name:port` form.
    fn authority_by_name(&self) -> String {
        format!("{ENDPOINT_NAME}:{}", self.address.port())
    }

    fn authority_by_address(&self) -> String {
        self.address.to_string()
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // justification: this connection exists only so the accept loop wakes
        // and observes the stop flag; whether it succeeded is irrelevant.
        #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
        let _ = TcpStream::connect(self.address);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Completes one handshake, reads the request line, and answers it.
fn answer(mut socket: TcpStream, config: &Arc<ServerConfig>) -> std::io::Result<()> {
    socket.set_read_timeout(Some(Duration::from_secs(20)))?;
    socket.set_write_timeout(Some(Duration::from_secs(20)))?;
    let mut connection = ServerConnection::new(Arc::clone(config))
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    {
        let mut tls = rustls::Stream::new(&mut connection, &mut socket);
        let mut byte = [0_u8; 1];
        while tls.read(&mut byte)? == 1 && byte[0] != b'\n' {}
        tls.write_all(RESPONSE)?;
        tls.flush()?;
    }
    connection.send_close_notify();
    connection.write_tls(&mut socket)?;
    socket.shutdown(Shutdown::Write)
}

// ---------------------------------------------------------------------------
// The workload itself, which is the same code in and out of the sandbox
// ---------------------------------------------------------------------------

/// Where a client's trust anchors come from.
enum Trust {
    /// Whatever this root says the operating system trust store is. Inside a
    /// sandbox that is the projected realization's, and nothing else.
    OperatingSystem,
    /// One authority read from a named file, for the cases that run on this
    /// host and must not consult this host's trust state.
    Anchor(String),
}

fn roots(trust: &Trust) -> RootCertStore {
    let mut store = RootCertStore::empty();
    match trust {
        Trust::OperatingSystem => {
            for certificate in rustls_native_certs::load_native_certs().certs {
                let _ = store.add(certificate);
            }
        }
        Trust::Anchor(pem) => {
            for certificate in CertificateDer::pem_slice_iter(pem.as_bytes()).flatten() {
                let _ = store.add(certificate);
            }
        }
    }
    store
}

/// Every network interface this root can see, from the kernel's own accounting
/// rather than from a tool that might not be in the realization.
fn interfaces() -> Vec<String> {
    std::fs::read_to_string("/proc/net/dev")
        .unwrap_or_default()
        .lines()
        .skip(2)
        .filter_map(|line| line.split(':').next())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect()
}

/// Runs the representative workload against `authority` and reports each step
/// it completed.
///
/// The report is returned rather than printed so that one implementation serves
/// both callers: the sandboxed payload prints it, and the in-process cases
/// assert on it. Two reporting paths would be two workloads, and the whole
/// value of this specimen is that the sandboxed and unsandboxed cases measure
/// the same client.
///
/// Nothing here panics on a network failure: an unreachable endpoint is one of
/// the two outcomes this specimen exists to distinguish, so it is reported and
/// the caller decides whether it was the expected one.
fn perform(authority: &str, trust: &Trust) -> Vec<String> {
    let mut report = vec![format!("O5 INTERFACES {}", interfaces().join(" "))];

    let name = authority
        .rsplit_once(':')
        .map_or(authority, |(host, _)| host);
    let address = match authority.to_socket_addrs() {
        Ok(mut addresses) => addresses.next(),
        Err(error) => {
            report.push(format!("O5 UNREACHABLE resolve {error}"));
            return report;
        }
    };
    let Some(address) = address else {
        report.push("O5 UNREACHABLE resolve the name resolved to no address at all".to_owned());
        return report;
    };
    report.push(format!("O5 RESOLVED {address}"));

    let store = roots(trust);
    report.push(format!("O5 TRUST-ROOTS {}", store.len()));

    let mut socket = match TcpStream::connect(address) {
        Ok(socket) => socket,
        Err(error) => {
            report.push(format!("O5 UNREACHABLE connect {error}"));
            return report;
        }
    };
    // justification: the timeouts are a best-effort guard so a wedged probe
    // fails by timeout instead of hanging the suite; a socket that refuses
    // them still produces a measured, reported outcome either way.
    #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
    let _ = socket.set_read_timeout(Some(Duration::from_secs(20)));
    #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
    let _ = socket.set_write_timeout(Some(Duration::from_secs(20)));

    let config = ClientConfig::builder()
        .with_root_certificates(store)
        .with_no_client_auth();
    let mut connection = match ServerName::try_from(name.to_owned())
        .map_err(|error| error.to_string())
        .and_then(|server_name| {
            ClientConnection::new(Arc::new(config), server_name).map_err(|error| error.to_string())
        }) {
        Ok(connection) => connection,
        Err(error) => {
            report.push(format!("O5 UNREACHABLE tls {error}"));
            return report;
        }
    };
    let mut tls = rustls::Stream::new(&mut connection, &mut socket);
    let mut answered = Vec::new();
    let exchange = tls
        .write_all(REQUEST)
        .and_then(|()| tls.flush())
        .and_then(|()| tls.read_to_end(&mut answered).map(|_| ()));
    report.push(match exchange {
        Ok(()) => format!("O5 TLS-OK {}", String::from_utf8_lossy(&answered).trim()),
        Err(error) => format!("O5 UNREACHABLE tls {error}"),
    });
    report
}

/// The role a sandboxed payload plays, reached by running this very binary
/// inside the sandbox with one test selected by name.
///
/// Making the payload a test rather than a second binary is what keeps the
/// specimen a fixture: the workload is built by the same `cargo test` that runs
/// the harness, needs no artifact checked into the repository, and cannot drift
/// from the client the unconditional cases measure, because it *is* that
/// client. Without the harness's direction it does nothing, which is what
/// happens on every ordinary run of this suite.
#[test]
fn the_payload_role_runs_the_workload_when_a_harness_directs_it() {
    let Ok(role) = std::env::var(ROLE_VARIABLE) else {
        println!("not the payload role: this is an ordinary run of the conformance suite");
        return;
    };
    assert_eq!(role, "workload", "the only role this binary plays");
    let listing = |directory: &str| {
        let mut names: Vec<String> = std::fs::read_dir(directory)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names.join(" ")
    };
    let mut report = vec![
        format!("O5 ETC {}", listing("/etc")),
        format!(
            "O5 RESOLV {}",
            std::fs::read_to_string("/etc/resolv.conf")
                .unwrap_or_default()
                .replace('\n', " ")
                .trim()
        ),
    ];
    report.extend(perform(
        &std::env::var(AUTHORITY_VARIABLE).unwrap(),
        &Trust::OperatingSystem,
    ));
    for line in report {
        println!("{line}");
    }
}

// ---------------------------------------------------------------------------
// Always runs — the trust anchor is the realization's, never this host's
// ---------------------------------------------------------------------------

/// The endpoint works, and the authority behind it is trusted nowhere ambient.
///
/// Both halves matter. The first establishes that a passing sandboxed case is
/// measuring a working TLS exchange rather than a lucky one. The second is what
/// makes the sandboxed case *mean* something: the authority the payload
/// validates against inside the sandbox is one this host would reject, so the
/// only place it can have come from is the projected realization's trust store.
#[test]
fn the_conformance_authority_is_not_trusted_by_this_host() {
    let endpoint = Endpoint::start();

    let anchored = Trust::Anchor(endpoint.ca_pem.clone());
    let said = perform(&endpoint.authority_by_address(), &anchored).join("\n");
    assert!(
        said.contains("O5 TLS-OK giwri-o5-validated"),
        "the endpoint validates against the authority that signed for it: {said}"
    );
    assert!(
        said.contains("O5 TRUST-ROOTS 1"),
        "and against exactly one anchor, so nothing else can have validated it: {said}"
    );

    let said = perform(&endpoint.authority_by_address(), &Trust::OperatingSystem).join("\n");
    assert!(
        said.contains("O5 UNREACHABLE tls"),
        "this host's own trust store must reject an authority minted seconds ago: {said}"
    );
    assert!(
        !said.contains("O5 TLS-OK"),
        "a host that ambiently trusted it would make every case below vacuous: {said}"
    );
}

// ---------------------------------------------------------------------------
// Always runs — GIWRI reads no host resolver, trust, or identity configuration
// ---------------------------------------------------------------------------

/// The structural half of "no ambient host trust or configuration": nothing in
/// this crate names one of the host files a sandbox would have to read in order
/// to copy it inward.
///
/// The scan is over code rather than prose — a line whose first non-blank
/// characters begin a comment is skipped — because the documentation in these
/// modules discusses `/etc` at length and must go on being able to. What it
/// forbids is a *literal*: the moment spec construction, projection, or the
/// helper's root building mentions one of these paths, this fails, and the only
/// honest way to make it pass again is to stop reading the host's.
#[test]
fn no_host_resolver_trust_or_identity_file_is_named_anywhere_in_this_crate() {
    const FORBIDDEN: [&str; 12] = [
        "/etc/resolv.conf",
        "/etc/hosts",
        "/etc/nsswitch.conf",
        "/etc/gai.conf",
        "/etc/ssl",
        "/etc/pki",
        "/etc/ca-certificates",
        "/usr/lib/ssl",
        "/etc/passwd",
        "/etc/group",
        "/etc/hostname",
        "/etc/localtime",
    ];

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut occurrences = Vec::new();
    let mut scanned = 0_usize;
    let mut pending = vec![source];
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
            scanned += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            for (number, line) in text.lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                for forbidden in FORBIDDEN {
                    if line.contains(forbidden) {
                        occurrences.push(format!("{}:{} {forbidden}", path.display(), number + 1));
                    }
                }
            }
        }
    }
    assert!(scanned >= 8, "the crate's sources were actually scanned");
    assert!(
        occurrences.is_empty(),
        "GIWRI supplies no resolver configuration and no trust state; a realization does: \
         {occurrences:?}"
    );
}

/// The behavioural half, in process and without a kernel: `/etc` inside a
/// sandbox is whatever the realization put there, and GIWRI contributes nothing
/// to it.
///
/// This uses the real projection algebra rather than restating it. A
/// realization holding a resolver configuration and a trust store projects
/// exactly those, at exactly those paths, from exactly the realization's own
/// tree — and `/etc` is not among the facilities GIWRI reserves for itself, so
/// there is no arrangement in which GIWRI supplies one.
#[test]
fn etc_inside_a_sandbox_can_only_have_come_from_the_projected_realization() {
    assert!(
        !GIWRI_FACILITIES.contains(&"/etc"),
        "GIWRI creates /proc, /dev and /tmp; a realization supplies everything else"
    );

    let realization = Realization::assemble_offline();
    let spec = SandboxSpec::new(
        PathBuf::from("/engine/attempt/sandbox"),
        vec![WORKLOAD_PATH.to_owned()],
        Duration::from_secs(5),
    )
    .projecting(vec![RuntimeProjection::new(
        realization.root().to_path_buf(),
        PathBuf::from("/"),
    )]);

    let projected = giwri_sandbox::projected_entries(&spec).unwrap();
    let etc = projected
        .iter()
        .find(|entry| entry.target() == Path::new("/etc"))
        .expect("the realization's /etc is projected");
    assert_eq!(
        etc,
        &ProjectedEntry::Directory {
            source: realization.root().join("etc"),
            target: PathBuf::from("/etc"),
        },
        "the only /etc a payload can see is a read-only bind of the realization's own"
    );
    assert!(
        spec.facilities().iter().all(|facility| facility != &"/etc"),
        "and no facility ever shadows it"
    );
    assert!(
        spec.scopes().is_empty(),
        "this specimen grants no host scope at all, so no scope can smuggle one in either"
    );
}

/// The fixture is a fixture on every host, whether or not this one will run a
/// sandbox.
///
/// Without this the assembly below would be exercised only where kernel
/// isolation is available, and a realization that had quietly stopped carrying
/// the workload's loader, or its trust anchor, would look like a skip rather
/// than like the breakage it is.
#[test]
fn the_fixture_realization_is_a_complete_network_capable_userspace() {
    let case = "m2.2 fixture realization";
    let authority = Authority::mint();
    let Some(realization) = Realization::assemble(case, &authority.ca_pem) else {
        return;
    };
    let root = realization.root();

    let workload = root.join(WORKLOAD_PATH.trim_start_matches('/'));
    assert!(workload.is_file(), "the workload is in the realization");
    assert!(
        std::os::unix::fs::MetadataExt::mode(&std::fs::metadata(&workload).unwrap()) & 0o111 != 0,
        "and it is executable, which a copy that lost its mode would not be"
    );
    for dependency in dynamic_dependencies(&workload).unwrap() {
        assert!(
            root.join(dependency.strip_prefix("/").unwrap()).is_file(),
            "the loader and every library the workload names are at the absolute paths it \
             looks for them: {}",
            dependency.display()
        );
    }
    assert_eq!(
        realization.etc(),
        ["hosts", "nsswitch.conf", "resolv.conf", "ssl"],
        "the realization's /etc is a resolver policy, a hosts database, a resolver \
         configuration, and a trust store — and nothing borrowed from this host"
    );
    let trust = std::fs::read_to_string(root.join("etc/ssl/certs").join(TRUST_FILE)).unwrap();
    assert_eq!(
        CertificateDer::pem_slice_iter(trust.as_bytes()).count(),
        1,
        "holding exactly one anchor, so a sandboxed payload reporting one anchor reported this"
    );
    assert!(
        realization.projected().contains(&"etc".to_owned()),
        "and the whole tree projects as its own top-level entries: {:?}",
        realization.projected()
    );
}

// ---------------------------------------------------------------------------
// The fixture realization, assembled by test support
// ---------------------------------------------------------------------------

/// A materialized Runtime realization of the shape the OCI provider's blob
/// cache produces, holding the conformance workload, the loader and libraries
/// it needs at the absolute paths it looks for them, and the `/etc` that makes
/// it a network-capable userspace: a resolver policy, a hosts database, a
/// resolver configuration, and a trust store containing one authority.
///
/// It is assembled from this host's own files because a hermetic suite may not
/// pull an image. What is being measured is not where the tree came from: it is
/// that the payload's resolution and its trust anchors come from *the tree*,
/// which is measurable precisely because a sandbox binds only what its
/// specification names.
struct Realization {
    directory: tempfile::TempDir,
}

impl Realization {
    /// The realization with a real workload in it, or `None` with a printed
    /// reason when this host cannot say what its own binaries need.
    fn assemble(case: &str, ca_pem: &str) -> Option<Self> {
        let held = Self::assemble_offline();
        let root = held.root();
        std::fs::write(
            root.join("etc").join("ssl").join("certs").join(TRUST_FILE),
            ca_pem,
        )
        .unwrap();

        let workload = std::env::current_exe().unwrap();
        let Some(dependencies) = dynamic_dependencies(&workload) else {
            println!(
                "SKIPPED {case}: this host's ldd could not report what the conformance workload \
                 is linked against, so there is no userspace to assemble one from"
            );
            return None;
        };
        copy_into(root, &workload, Path::new(WORKLOAD_PATH));
        for dependency in &dependencies {
            copy_into(root, dependency, dependency);
        }
        // Name resolution is dlopened rather than linked, so `ldd` cannot
        // report it. Every NSS module beside this host's libc is carried in:
        // on a modern glibc `files` is built in and none of them are needed,
        // and on an older one the absence of `libnss_files.so.2` would be a
        // resolution failure with no diagnosis worth reading.
        for dependency in &dependencies {
            let Some(directory) = dependency.parent() else {
                continue;
            };
            for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
                let path = entry.path();
                if entry.file_name().to_string_lossy().starts_with("libnss_") && path.is_file() {
                    copy_into(root, &path, &path);
                }
            }
        }
        Some(held)
    }

    /// The realization's configuration alone, with no host binaries in it. The
    /// in-process case needs only the tree's shape.
    fn assemble_offline() -> Self {
        let held = tempfile::tempdir().unwrap();
        let root = held.path();
        let etc = root.join("etc");
        std::fs::create_dir_all(etc.join("ssl").join("certs")).unwrap();
        // `hosts` alone, deliberately: the database this realization ships is
        // the whole of its resolution policy, so a lookup either finds the name
        // here or fails, and cannot quietly succeed through a name server this
        // test does not control.
        std::fs::write(etc.join("nsswitch.conf"), b"hosts: files\n").unwrap();
        // One address family, deliberately. A second `::1` record would let
        // `getaddrinfo` hand back whichever it preferred, and the endpoint this
        // resolves to listens on one of them.
        std::fs::write(etc.join("hosts"), format!("127.0.0.1 {ENDPOINT_NAME}\n")).unwrap();
        std::fs::write(
            etc.join("resolv.conf"),
            b"# supplied by the Runtime realization, never by the host\n",
        )
        .unwrap();
        std::fs::write(etc.join("ssl").join("certs").join(TRUST_FILE), b"").unwrap();
        Self { directory: held }
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    /// Every top-level name this realization projects.
    fn projected(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Every name in the realization's own `/etc`, which is exactly what a
    /// payload must see at `/etc` and nothing more.
    fn etc(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root().join("etc"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

/// Where the realization keeps its one trust anchor. The name is the one
/// `openssl-probe` looks for first on a Debian-family layout, which is what
/// makes an ordinary TLS client find it without being told to.
const TRUST_FILE: &str = "ca-certificates.crt";

/// The absolute paths `program` is dynamically linked against, or `None` when
/// this host cannot answer.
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

/// Reproduces one host file inside the realization at `target`, with its mode,
/// because a loader that is not executable is not a loader.
fn copy_into(root: &Path, held: &Path, target: &Path) {
    use std::os::unix::fs::PermissionsExt as _;

    let destination = root.join(target.strip_prefix("/").unwrap_or(target));
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::fs::copy(held, &destination).unwrap();
    let mode = std::fs::metadata(held).unwrap().permissions().mode();
    std::fs::set_permissions(&destination, std::fs::Permissions::from_mode(mode)).unwrap();
}

// ---------------------------------------------------------------------------
// The sandbox side
// ---------------------------------------------------------------------------

fn sandbox() -> LinuxNamespaceSandbox {
    LinuxNamespaceSandbox::unconfined_at(HELPER)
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
        let leaf = root.join("sandbox-probe");
        drop(std::fs::remove_dir_all(&leaf));
        probe(&sandbox(), leaf)
    })
}

/// The sandbox to measure a case against, or `None` with a printed reason when
/// this host will not create one.
fn kernel_sandbox(case: &str) -> Option<LinuxNamespaceSandbox> {
    match availability() {
        Availability::Available => Some(sandbox()),
        Availability::Unavailable(unavailability) => {
            println!("SKIPPED {case}: this host provides no sandbox to measure — {unavailability}");
            None
        }
    }
}

/// One Waking's engine-side world.
struct Fixture {
    directory: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            directory: tempfile::tempdir().unwrap(),
        }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn said(&self) -> String {
        std::fs::read_to_string(self.at("stdout")).unwrap_or_default()
    }

    fn complained(&self) -> String {
        std::fs::read_to_string(self.at("stderr")).unwrap_or_default()
    }

    /// The whole specimen: the realization is the only userspace, no host scope
    /// is granted, and the payload is this very binary in its workload role.
    fn specimen(
        &self,
        realization: &Realization,
        authority: &str,
        capabilities: &[Capability],
    ) -> SandboxSpec {
        SandboxSpec::new(
            self.at("root"),
            vec![
                WORKLOAD_PATH.to_owned(),
                "--exact".to_owned(),
                "--nocapture".to_owned(),
                "--test-threads=1".to_owned(),
                "the_payload_role_runs_the_workload_when_a_harness_directs_it".to_owned(),
            ],
            Duration::from_secs(60),
        )
        .projecting(vec![RuntimeProjection::new(
            realization.root().to_path_buf(),
            PathBuf::from("/"),
        )])
        .reaching(NetworkAuthority::of_capabilities(capabilities))
        .told(std::collections::BTreeMap::from([
            (ROLE_VARIABLE.to_owned(), "workload".to_owned()),
            (AUTHORITY_VARIABLE.to_owned(), authority.to_owned()),
        ]))
        .routing(
            OutputRouting::File(self.at("stdout")),
            OutputRouting::File(self.at("stderr")),
        )
    }
}

fn run(sandbox: &LinuxNamespaceSandbox, spec: &SandboxSpec) -> TerminalOutcome {
    sandbox
        .launch(spec)
        .and_then(SandboxHandle::wait)
        .unwrap_or_else(|error| panic!("the sandbox did not run: {error}"))
}

// ---------------------------------------------------------------------------
// Kernel-gated — granted networking resolves a name and validates TLS
// ---------------------------------------------------------------------------

/// §10's first half, end to end.
///
/// The payload resolves a name that exists only in the realization's own hosts
/// database, connects to it, loads the operating system trust store — which,
/// inside this root, is the realization's `/etc/ssl/certs` — and completes a
/// verified TLS exchange with an authority this host rejects. Its `/etc` is
/// asserted to be byte-for-byte the set of names the realization supplied, so
/// the resolver configuration it read cannot have been this host's.
#[test]
fn granted_networking_resolves_a_name_and_validates_tls_from_the_projected_trust_store() {
    let case = "m2.2 granted DNS and TLS";
    let Some(sandbox) = kernel_sandbox(case) else {
        return;
    };
    let endpoint = Endpoint::start();
    let Some(realization) = Realization::assemble(case, &endpoint.ca_pem) else {
        return;
    };
    let fixture = Fixture::new();
    let spec = fixture.specimen(
        &realization,
        &endpoint.authority_by_name(),
        &[Capability::Network],
    );
    assert_eq!(
        spec.network(),
        NetworkAuthority::Granted,
        "the authored `network` capability is what grants this, not the test"
    );

    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "the workload ran to completion: {} {}",
        fixture.said(),
        fixture.complained()
    );
    let said = fixture.said();

    assert!(
        said.contains(&format!("O5 ETC {}", realization.etc().join(" "))),
        "the payload's /etc is exactly what the realization supplied: {said}"
    );
    assert!(
        said.contains("supplied by the Runtime realization"),
        "including the resolver configuration it resolved through: {said}"
    );
    assert!(
        said.contains(&format!(
            "O5 RESOLVED 127.0.0.1:{}",
            endpoint.address.port()
        )),
        "the name resolved through libc, out of the realization's own hosts database: {said}"
    );
    assert!(
        said.contains("O5 TRUST-ROOTS 1"),
        "against exactly the one anchor the realization ships, so nothing ambient validated \
         anything: {said}"
    );
    assert!(
        said.contains("O5 TLS-OK giwri-o5-validated"),
        "and the verified channel carried bytes both ways: {said}"
    );
    let interfaces = said
        .lines()
        .find_map(|line| line.strip_prefix("O5 INTERFACES "))
        .unwrap_or_default();
    assert!(
        interfaces.split_whitespace().count() > 1,
        "a granted sandbox keeps the engine's own network namespace, interfaces and all: {said}"
    );
    assert!(
        realization.projected().contains(&"etc".to_owned()),
        "the realization is what put an /etc in the root in the first place"
    );
}

// ---------------------------------------------------------------------------
// Kernel-gated — denied networking reaches nothing at all
// ---------------------------------------------------------------------------

/// §10's second half, against the identical workload and the identical
/// endpoint.
///
/// Only the authority differs, and the difference is total: the payload's whole
/// network is a loopback interface that is down, so the endpoint the granted
/// case validated against is not merely unauthenticated here — it is
/// unreachable, and the failure is immediate rather than a timeout.
#[test]
fn denied_networking_cannot_reach_the_endpoint_granted_networking_reached() {
    let case = "m2.2 denied networking";
    let Some(sandbox) = kernel_sandbox(case) else {
        return;
    };
    let endpoint = Endpoint::start();
    let Some(realization) = Realization::assemble(case, &endpoint.ca_pem) else {
        return;
    };
    let fixture = Fixture::new();
    let spec = fixture.specimen(&realization, &endpoint.authority_by_name(), &[]);
    assert_eq!(
        spec.network(),
        NetworkAuthority::Denied,
        "denial is what a Summon declaring no network capability gets"
    );

    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "the workload ran to completion and reported: {} {}",
        fixture.said(),
        fixture.complained()
    );
    let said = fixture.said();

    let interfaces: Vec<&str> = said
        .lines()
        .find_map(|line| line.strip_prefix("O5 INTERFACES "))
        .unwrap_or_default()
        .split_whitespace()
        .collect();
    assert_eq!(
        interfaces,
        ["lo"],
        "an empty network namespace has loopback and nothing else: {said}"
    );
    assert!(
        said.contains("O5 UNREACHABLE"),
        "the endpoint the granted case validated against is unreachable here: {said}"
    );
    assert!(
        !said.contains("O5 TLS-OK"),
        "and no TLS exchange completed, with any anchor: {said}"
    );
}
