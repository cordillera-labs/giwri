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
//! # And the same two laws over a realization with no root filesystem
//!
//! M2.3 N4 asks §12 of the Nix plan for the same proof, over the physical
//! model that milestone exists to keep honest: a closure of store members
//! projected at their native absolute paths, with no rootfs and therefore no
//! `/etc` for anything to be found in unaided. The store-shaped specimen at
//! the end of this file measures it. Its trust anchor lives in a projected
//! store member and is named by the realization's own environment; its
//! executables are reached through the `PATH` a Nix realization contributes;
//! and name resolution, which a closure has nothing to supply, has no ambient
//! answer at all. The contrast between the two specimens is the measurement:
//! neither payload receives one byte of this host's trust or configuration,
//! and what differs is only where each realization keeps what it supplies.
//!
//! # Host-aware, which is not the same as optional
//!
//! Four tests here need no kernel and always run: the source scan, the
//! projection algebra, the endpoint's own trust behaviour on this host, and the
//! completeness of the fixture realization the sandboxed cases project. The
//! two that need a real sandbox ask [`kernel_sandbox`] first and skip with a
//! printed reason, exactly as `tests/kernel_isolation.rs` does. The skip helper
//! is restated rather than shared because an integration test is its own
//! binary and restating a four-line probe keeps this file readable alone. What
//! the two files do share is `tests/support/store_realization.rs`, and that
//! module's own documentation says why the trade goes the other way there: a
//! store-shaped realization is a physical construction that has to match Nix's
//! shape in both suites, and two spellings of it could drift apart while both
//! suites still passed.
//!
//! Run with `--nocapture` to see which cases skipped and why.
#![cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
// justification: this file measures host state with best-effort reads (/proc,
// /etc, a payload's captured stdout/stderr) where a missing or unreadable
// file is a valid empty observation rather than a failure to propagate.

use giwri_grammar::{Capability, NameService};
use giwri_sandbox::{
    Availability, GIWRI_FACILITIES, LinuxNamespaceSandbox, NetworkAuthority, OutputRouting,
    ProjectedEntry, RuntimeProjection, Sandbox, SandboxHandle, SandboxSpec, SharedMemoryBound,
    TerminalOutcome, probe,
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

// The store-shaped realization N4's laws are measured over, shared with
// `tests/kernel_isolation.rs` because it is a physical construction that has
// to match Nix's shape in both suites or neither measurement means anything.
// Declared with `#[path]` because an integration test is its own crate root
// and `tests/support/` is not a test binary of its own.
#[path = "support/store_realization.rs"]
mod store_realization;

use store_realization::{
    C_LIBRARY_MEMBER, StoreClosure, dynamic_dependencies, member_at, reproduce,
};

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
    let flattened = |path: &str| {
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .replace('\n', " ")
            .trim()
            .to_owned()
    };
    let mut report = vec![
        format!("O5 ETC {}", listing("/etc")),
        format!("O5 RESOLV {}", flattened("/etc/resolv.conf")),
        format!("O5 HOSTS {}", flattened("/etc/hosts")),
        format!("O5 NSSWITCH {}", flattened("/etc/nsswitch.conf")),
        format!("O5 SSL {}", listing("/etc/ssl")),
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
// Always runs — GIWRI's /etc is its template and the realization's, never the host's
// ---------------------------------------------------------------------------

/// In process and without a kernel: an image's `/etc` reaches the payload
/// only as the image's own entries, projected from the image's own tree, beside
/// GIWRI's generated files — never as anything of this host's.
///
/// This uses the real projection algebra rather than restating it. Under the
/// generated template, the image's resolver configuration, hosts database and
/// name-service policy are not projected (GIWRI writes its own in their place)
/// while its trust store is; under the realization's own name service, all
/// four are the image's. Every projected source is beneath the realization's
/// root, so nothing in `/etc` can have come from the host's.
#[test]
fn an_images_etc_is_its_own_entries_beside_what_giwri_generates() {
    assert!(
        GIWRI_FACILITIES.contains(&"/etc"),
        "GIWRI always composes /etc"
    );

    let realization = Realization::assemble_offline();
    let spec = |source: NameService| {
        SandboxSpec::new(
            PathBuf::from("/engine/attempt/sandbox"),
            vec![WORKLOAD_PATH.to_owned()],
            Duration::from_secs(5),
        )
        .scratch_in(PathBuf::from("/engine/attempt/scratch"))
        .sharing_memory(SharedMemoryBound::new(64 << 20, 4_096))
        .projecting(vec![RuntimeProjection::new(
            realization.root().to_path_buf(),
            PathBuf::from("/"),
        )])
        .reaching(NetworkAuthority::Granted)
        .resolving_names_through(source)
    };
    let beneath_etc = |source: NameService| -> Vec<ProjectedEntry> {
        giwri_sandbox::projected_entries(&spec(source))
            .unwrap()
            .into_iter()
            .filter(|entry| entry.target().starts_with("/etc"))
            .collect()
    };

    let generated = beneath_etc(NameService::Generated);
    assert_eq!(
        generated,
        [ProjectedEntry::Directory {
            source: realization.root().join("etc/ssl"),
            target: PathBuf::from("/etc/ssl"),
        }],
        "only the image's trust store is projected; GIWRI writes the name-service files"
    );
    let own = beneath_etc(NameService::Realization);
    let targets: Vec<&Path> = own.iter().map(ProjectedEntry::target).collect();
    assert_eq!(
        targets,
        [
            Path::new("/etc/hosts"),
            Path::new("/etc/nsswitch.conf"),
            Path::new("/etc/resolv.conf"),
            Path::new("/etc/ssl"),
        ]
    );
    assert!(
        own.iter().all(|entry| match entry {
            ProjectedEntry::Directory { source, .. } | ProjectedEntry::File { source, .. } =>
                source.starts_with(realization.root()),
            ProjectedEntry::Link { .. } => false,
        }),
        "every one of them is the image's own: {own:?}"
    );
    assert!(
        spec(NameService::Generated).scopes().is_empty(),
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

/// Reproduces one host file inside the realization at `target`.
fn copy_into(root: &Path, held: &Path, target: &Path) {
    reproduce(held, &root.join(target.strip_prefix("/").unwrap_or(target)));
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
        .scratch_in(self.scratch())
        .sharing_memory(SharedMemoryBound::new(64 << 20, 4_096))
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
/// Under the realization's own name service, the payload resolves a name that
/// exists only in the realization's own hosts database, connects to it, loads the operating system trust store — which,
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
    // The realization carries a network configuration of its own, which is
    // exactly what an author chooses `name_service = "realization"` for.
    let spec = fixture
        .specimen(
            &realization,
            &endpoint.authority_by_name(),
            &[Capability::Network],
        )
        .resolving_names_through(NameService::Realization);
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

    let mut expected = realization.etc();
    expected.extend(["group".to_owned(), "passwd".to_owned()]);
    expected.sort();
    assert!(
        said.contains(&format!("O5 ETC {}\n", expected.join(" "))),
        "the payload's /etc is what the realization supplied, beside GIWRI's account files: \
         {said}"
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

/// The law "GIWRI never copies host resolver, name-service or trust state into
/// a sandbox", measured end to end against a real kernel.
///
/// A network-granted image whose own `/etc` carries a resolver configuration,
/// a hosts database and a name-service policy runs under the default generated
/// name service. Inside, each of the three is GIWRI's template byte for byte —
/// not the image's, and not this host's, whose own files are read here only to
/// show they differ — while the image's trust store is the only one present.
#[test]
fn the_generated_name_service_is_the_template_and_never_the_hosts() {
    const RESOLV: &str = "nameserver 1.1.1.1 nameserver 8.8.8.8";
    const HOSTS: &str = "127.0.0.1\tlocalhost ::1\tlocalhost";
    const NSSWITCH: &str = "hosts: files dns";

    let case = "generated name service";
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
        &endpoint.authority_by_address(),
        &[Capability::Network],
    );
    assert_eq!(spec.name_service(), NameService::Generated, "the default");
    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "the workload ran to completion: {} {}",
        fixture.said(),
        fixture.complained()
    );
    let said = fixture.said();
    // A line's own `O5` marker, wherever it falls: the first shares its line
    // with the test harness's own `test ... ` preamble.
    let reported = |key: &str| {
        said.lines()
            .find_map(|line| {
                line.split_once(&format!("O5 {key} "))
                    .map(|(_, value)| value)
            })
            .unwrap_or_else(|| panic!("the workload reported {key}: {said}"))
            .to_owned()
    };

    assert_eq!(reported("RESOLV"), RESOLV, "{said}");
    assert_eq!(reported("HOSTS"), HOSTS, "{said}");
    assert_eq!(reported("NSSWITCH"), NSSWITCH, "{said}");
    let flattened = |path: &Path| {
        std::fs::read_to_string(path)
            .ok()
            .map(|text| text.replace('\n', " ").trim().to_owned())
    };
    for (key, file, generated) in [
        ("RESOLV", "resolv.conf", RESOLV),
        ("HOSTS", "hosts", HOSTS),
        ("NSSWITCH", "nsswitch.conf", NSSWITCH),
    ] {
        assert_ne!(
            flattened(&realization.root().join("etc").join(file)).as_deref(),
            Some(generated),
            "the image's own {file} differs, so the template is what replaced it"
        );
        // This host's own file, wherever it differs from the template, is not
        // what the payload read.
        if let Some(host) = flattened(&Path::new("/etc").join(file))
            && host != generated
        {
            assert_ne!(
                reported(key),
                host,
                "this host's {file} reached the payload"
            );
        }
    }
    assert_eq!(
        reported("SSL"),
        "certs",
        "the only trust store is the image's own: {said}"
    );
    assert!(
        said.contains("O5 TRUST-ROOTS 1"),
        "holding exactly its one anchor, so no host anchor was loaded: {said}"
    );
    assert_eq!(
        reported("ETC"),
        "group hosts nsswitch.conf passwd resolv.conf ssl",
        "{said}"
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

// ---------------------------------------------------------------------------
// M2.3 N4 — the same two laws over a realization that has no root filesystem
// ---------------------------------------------------------------------------

/// The three store members the Nix-shaped specimen's closure holds: the
/// executable environment, the C library its loader lives in, and the trust
/// anchor. Named the way Nix names outputs, because the point of the specimen
/// is that these are the *native absolute paths* the projection binds at.
const STORE_ENVIRONMENT: &str = "5v1k9c3n7q2w8e4r-giwri-network-env-1.0";
const STORE_TRUST: &str = "c7t2y9u4i1o6p3a8-ca-certificates-3.101";

/// Where the trust member keeps its anchor, inside the member. It is not
/// `/etc/ssl/certs`: a store-shaped realization has no `/etc` to put one in,
/// which is exactly why the environment below has to name the file.
const STORE_TRUST_PATH: &str = "etc/ssl/certs/ca-certificates.crt";

/// A Nix-shaped realization of the conformance workload: a closure of three
/// store members and nothing else at all — no root filesystem, no `/etc`, and
/// no host userspace.
///
/// It stands in for the same thing [`Realization`] does, one physical model
/// over: `giwri_engine`'s Nix provider states a realized output and the closure
/// Nix reports for it, and GIWRI binds each member read-only at the absolute
/// path Nix named it by. What is assembled here is that *shape*, from this
/// host's own files, with GIWRI stating on the command line the loader and
/// library path a `patchelf`-ed Nix binary would carry in its own ELF header.
/// Nothing here claims Nix built anything.
///
/// The two facilities a network workload needs arrive the way a store-shaped
/// realization can actually supply them, which is the whole reason this
/// specimen exists beside the rootfs one:
///
/// ```text
/// executables     PATH into <output>/bin      the provider's own contribution
/// trust anchors   SSL_CERT_FILE into a member the realization's environment
/// resolver state  nothing                      a closure has no /etc to hold one
/// ```
struct StoreRealization {
    closure: StoreClosure,
    /// The workload's own file name, which is what `<output>/bin` holds.
    workload: String,
}

impl StoreRealization {
    /// The realization, or `None` with a printed reason when this host cannot
    /// say what its own binaries are linked against.
    fn assemble(case: &str, ca_pem: &str) -> Option<Self> {
        let workload = std::env::current_exe().unwrap();
        // Placed relative to the store this executor holds, which is where the
        // members physically are; `member_at` is where they are *seen*, and the
        // two are deliberately different paths.
        let closure = StoreClosure::assembled(case, &workload)?;
        closure.place(&Path::new(STORE_ENVIRONMENT).join("bin"), &workload);
        closure.write(
            &Path::new(STORE_TRUST).join(STORE_TRUST_PATH),
            ca_pem.as_bytes(),
        );

        Some(Self {
            closure,
            workload: workload.file_name().unwrap().to_string_lossy().into_owned(),
        })
    }

    /// Where this executor holds the store.
    fn held(&self) -> &Path {
        self.closure.held()
    }

    /// The stated closure, projected read-only member by member. The store
    /// directory itself is never among them.
    fn projections(&self) -> Vec<RuntimeProjection> {
        self.closure
            .projections(&[STORE_ENVIRONMENT, C_LIBRARY_MEMBER, STORE_TRUST])
    }

    /// The absolute path the executable environment's `bin` has, which is what
    /// `giwri_engine`'s Nix realization contributes to `PATH`.
    fn executables() -> PathBuf {
        member_at(STORE_ENVIRONMENT).join("bin")
    }

    /// The anchor's path inside the projected closure.
    fn anchor() -> PathBuf {
        member_at(STORE_TRUST).join(STORE_TRUST_PATH)
    }

    /// The command that starts the payload: one member's loader, told to find
    /// its libraries in that member, running the executable environment's own
    /// workload in its role.
    fn command(&self) -> Vec<String> {
        self.closure.command(
            &Self::executables().join(&self.workload),
            &[
                "--exact",
                "--nocapture",
                "--test-threads=1",
                "the_payload_role_runs_the_workload_when_a_harness_directs_it",
            ],
        )
    }

    /// The whole non-secret environment such a payload is told: the provider's
    /// `PATH` contribution, the realization's own trust anchor, and the two
    /// variables that direct the workload role.
    ///
    /// `SSL_CERT_FILE` is not GIWRI's: it stands for what a Nix wrapper or the
    /// Runtime's authored `env` supplies, and naming it is the only way a
    /// closure's anchor can be found, since the location an ordinary TLS
    /// client would look in unaided — `/etc/ssl/certs` — does not exist in a
    /// root that no rootfs was projected into. What GIWRI contributes is
    /// `PATH` and nothing else; it never names a host trust path.
    fn told(authority: &str) -> std::collections::BTreeMap<String, String> {
        std::collections::BTreeMap::from([
            (ROLE_VARIABLE.to_owned(), "workload".to_owned()),
            (AUTHORITY_VARIABLE.to_owned(), authority.to_owned()),
            ("PATH".to_owned(), Self::executables().display().to_string()),
            (
                "SSL_CERT_FILE".to_owned(),
                Self::anchor().display().to_string(),
            ),
        ])
    }
}

impl Fixture {
    /// The store-shaped specimen: the closure is the only userspace, no host
    /// scope is granted, and the payload is this very binary in its workload
    /// role, started across two store members.
    fn store_specimen(
        &self,
        realization: &StoreRealization,
        authority: &str,
        capabilities: &[Capability],
    ) -> SandboxSpec {
        SandboxSpec::new(
            self.at("root"),
            realization.command(),
            Duration::from_secs(60),
        )
        .scratch_in(self.scratch())
        .sharing_memory(SharedMemoryBound::new(64 << 20, 4_096))
        .projecting(realization.projections())
        .reaching(NetworkAuthority::of_capabilities(capabilities))
        .told(StoreRealization::told(authority))
        .routing(
            OutputRouting::File(self.at("stdout")),
            OutputRouting::File(self.at("stderr")),
        )
    }
}

/// The store-shaped fixture is a fixture on every host, for the same reason
/// the rootfs one is: a closure that had quietly stopped carrying the
/// workload's loader, or its anchor, must look like breakage rather than like
/// a skip.
#[test]
fn the_store_shaped_fixture_realization_is_a_closure_and_not_a_root_filesystem() {
    let case = "m2.3 store-shaped fixture realization";
    let authority = Authority::mint();
    let Some(realization) = StoreRealization::assemble(case, &authority.ca_pem) else {
        return;
    };
    let store = realization.held();

    let mut members: Vec<String> = std::fs::read_dir(store)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    members.sort();
    assert_eq!(
        members,
        [STORE_ENVIRONMENT, C_LIBRARY_MEMBER, STORE_TRUST],
        "the realization is three store members, and there is no root filesystem \
         anywhere in it: {members:?}"
    );

    let workload = store
        .join(STORE_ENVIRONMENT)
        .join("bin")
        .join(&realization.workload);
    assert!(
        workload.is_file(),
        "the workload is in the executable member"
    );
    assert!(
        std::os::unix::fs::MetadataExt::mode(&std::fs::metadata(&workload).unwrap()) & 0o111 != 0,
        "and it is executable, which a copy that lost its mode would not be"
    );
    for dependency in dynamic_dependencies(&workload).unwrap() {
        assert!(
            store
                .join(C_LIBRARY_MEMBER)
                .join("lib")
                .join(dependency.file_name().unwrap())
                .is_file(),
            "every library the workload names is in the C library member: {}",
            dependency.display()
        );
    }
    let trust = std::fs::read_to_string(store.join(STORE_TRUST).join(STORE_TRUST_PATH)).unwrap();
    assert_eq!(
        CertificateDer::pem_slice_iter(trust.as_bytes()).count(),
        1,
        "holding exactly one anchor, so a payload reporting one anchor reported this"
    );

    // And the environment such a payload is told is the provider's `PATH`
    // contribution plus what names the anchor — never a host trust path.
    let told = StoreRealization::told("127.0.0.1:1");
    assert_eq!(
        told["PATH"],
        StoreRealization::executables().display().to_string()
    );
    assert!(told["SSL_CERT_FILE"].starts_with("/nix/store/"));
    assert!(
        realization
            .projections()
            .iter()
            .all(|projection| projection.target().parent() == Some(Path::new("/nix/store"))),
        "every projection is a store member, and none is the store"
    );
}

/// §12's first half over a store-shaped realization: granted network, a real
/// TLS exchange, and trust anchored in a projected closure member.
///
/// The contrast with
/// [`granted_networking_resolves_a_name_and_validates_tls_from_the_projected_trust_store`]
/// is the milestone's own thesis in one pair of tests. Neither payload
/// receives one byte of ambient host trust; what differs is where the
/// realization *keeps* what it supplies. The rootfs one has an
/// `/etc/ssl/certs` an ordinary client finds unaided. This one has no `/etc`
/// of its own — GIWRI's minimal one names only the Waking's account, its anchor
/// is in a store member named by the realization's own environment — and the
/// client validates against exactly that one anchor.
#[test]
fn a_store_shaped_realization_validates_tls_against_an_anchor_in_its_own_closure() {
    let case = "m2.3 granted TLS over a closure";
    let Some(sandbox) = kernel_sandbox(case) else {
        return;
    };
    let endpoint = Endpoint::start();
    let Some(realization) = StoreRealization::assemble(case, &endpoint.ca_pem) else {
        return;
    };
    let fixture = Fixture::new();
    let spec = fixture.store_specimen(
        &realization,
        &endpoint.authority_by_address(),
        &[Capability::Network],
    );
    assert_eq!(spec.network(), NetworkAuthority::Granted);

    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "the workload ran to completion: {} {}",
        fixture.said(),
        fixture.complained()
    );
    let said = fixture.said();

    assert!(
        said.contains("O5 ETC group hosts nsswitch.conf passwd resolv.conf\n"),
        "a projected closure puts no /etc of its own in the root, and GIWRI's generated one \
         holds the account and the name-service template — no trust state at all: {said}"
    );
    assert!(
        said.contains(&format!("O5 RESOLVED {}", endpoint.address)),
        "the payload reached the endpoint by address, which needs no resolver: {said}"
    );
    assert!(
        said.contains("O5 TRUST-ROOTS 1"),
        "against exactly the one anchor the closure ships, so nothing ambient validated \
         anything: {said}"
    );
    assert!(
        said.contains("O5 TLS-OK giwri-o5-validated"),
        "and the verified channel carried bytes both ways: {said}"
    );
}

/// §12's second half, against the identical closure and the identical
/// endpoint: only the authority differs, and the difference is total.
#[test]
fn a_store_shaped_realization_denied_network_reaches_nothing_at_all() {
    let case = "m2.3 denied network over a closure";
    let Some(sandbox) = kernel_sandbox(case) else {
        return;
    };
    let endpoint = Endpoint::start();
    let Some(realization) = StoreRealization::assemble(case, &endpoint.ca_pem) else {
        return;
    };
    let fixture = Fixture::new();
    let spec = fixture.store_specimen(&realization, &endpoint.authority_by_address(), &[]);
    assert_eq!(spec.network(), NetworkAuthority::Denied);

    assert_eq!(
        run(&sandbox, &spec),
        TerminalOutcome::Exited { code: 0 },
        "the workload ran to completion: {} {}",
        fixture.said(),
        fixture.complained()
    );
    let said = fixture.said();

    assert!(
        said.contains("O5 UNREACHABLE connect"),
        "the endpoint the granted case validated against is unreachable here: {said}"
    );
    assert!(
        !said.contains("O5 TLS-OK"),
        "nothing was validated over a network that is not there: {said}"
    );
    let interfaces = said
        .lines()
        .find_map(|line| line.strip_prefix("O5 INTERFACES "))
        .unwrap_or_default();
    assert_eq!(
        interfaces.split_whitespace().collect::<Vec<_>>(),
        ["lo"],
        "a denied Waking's whole network is a loopback interface that is down: {said}"
    );
}

/// What a store-shaped realization does *not* supply, measured rather than
/// assumed: name resolution of its own.
///
/// A closure is store paths, with no `/etc`, so its payload resolves only
/// through GIWRI's generated template: localhost, and the two public resolvers.
/// A name that exists only in the rootfs-shaped realization's own hosts
/// database therefore has no answer here, with network authority fully granted
/// and the endpoint listening — and nothing of this host's resolver state
/// answers it either. The rootfs-shaped case resolves the very same name under
/// `name_service = "realization"`, which is what makes this a property of
/// where the configuration lives rather than of the sandbox.
#[test]
fn a_store_shaped_realization_supplies_no_ambient_name_resolution() {
    let case = "m2.3 name resolution over a closure";
    let Some(sandbox) = kernel_sandbox(case) else {
        return;
    };
    let endpoint = Endpoint::start();
    let Some(realization) = StoreRealization::assemble(case, &endpoint.ca_pem) else {
        return;
    };
    let fixture = Fixture::new();
    let spec = fixture.store_specimen(
        &realization,
        &endpoint.authority_by_name(),
        &[Capability::Network],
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
        said.contains("O5 UNREACHABLE resolve"),
        "a name the template does not hold has no answer: {said}"
    );
    assert!(
        !said.contains("O5 RESOLVED"),
        "and nothing resolved it on this host's behalf either: {said}"
    );
}
