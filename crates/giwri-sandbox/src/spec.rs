//! What one Waking is authorized to see, reach, spend, and be told.
//!
//! A [`SandboxSpec`] is the whole of the engine's side of the isolation
//! contract. Everything the helper does is derived from one, and nothing the
//! helper does is derived from anything else — no ambient environment, no host
//! configuration read at the far end, no inherited working directory. That is
//! what makes the effective execution envelope a recorded fact rather than a
//! property of whichever machine happened to run it.
//!
//! # Writability is the binding algebra, not a second opinion
//!
//! [`Writability::of_binding`] is the only place this crate decides what a
//! declared scope may do, and it agrees with the permission pass
//! `giwri-exec`'s view assembly already applies: `edit`, `create` and `scratch`
//! grant write authority and `read` does not. `effect` is writable because it
//! names an authorized external mutable destination — the one binding kind
//! whose whole purpose is to reach outside the private view.
//!
//! # This crate knows nothing about execution views
//!
//! A [`ScopeGrant`] is a view path, a host path, and an authority. Where those
//! came from — an assembled execution view, a test, a future remote stager — is
//! not this crate's business, and the Waking lifecycle in `giwri-exec` is what
//! turns one into the other. The dependency runs that way and only that way: an
//! executor composes a sandbox, a sandbox never composes an executor.

use crate::failure::SandboxError;
use giwri_definition::{BindingKind, Capability, ViewPath};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Whether a bound scope may be written through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Writability {
    /// Bound, then remounted read-only. The second pass is not optional: a bind
    /// mount does not inherit read-only from the flags of the original call, so
    /// omitting it yields a silently writable "read-only" input.
    ReadOnly,
    /// Bound writable, and granted read-write in the Landlock ruleset.
    Writable,
}

impl Writability {
    /// The authority a declared binding kind grants inside the sandbox.
    #[must_use]
    pub const fn of_binding(kind: BindingKind) -> Self {
        match kind {
            BindingKind::Read => Self::ReadOnly,
            BindingKind::Edit
            | BindingKind::Create
            | BindingKind::Scratch
            | BindingKind::Effect => Self::Writable,
        }
    }

    /// The stable wire spelling of this authority.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::ReadOnly => "ro",
            Self::Writable => "rw",
        }
    }

    /// The authority a wire spelling names, or `None` when it names none.
    #[must_use]
    pub const fn from_keyword(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"ro" => Some(Self::ReadOnly),
            b"rw" => Some(Self::Writable),
            _ => None,
        }
    }
}

impl fmt::Display for Writability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// One resolved scope, bound where the payload will see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeGrant {
    view_path: ViewPath,
    host_path: PathBuf,
    writability: Writability,
}

impl ScopeGrant {
    /// The grant that binds `host_path` at `view_path` with `writability`.
    #[must_use]
    pub const fn new(view_path: ViewPath, host_path: PathBuf, writability: Writability) -> Self {
        Self {
            view_path,
            host_path,
            writability,
        }
    }

    /// Where the payload sees this scope.
    #[must_use]
    pub const fn view_path(&self) -> &ViewPath {
        &self.view_path
    }

    /// Where the scope actually lives, outside the sandbox.
    #[must_use]
    pub fn host_path(&self) -> &Path {
        &self.host_path
    }

    /// What the payload may do through it.
    #[must_use]
    pub const fn writability(&self) -> Writability {
        self.writability
    }
}

/// Whether the payload keeps any network reachability at all.
///
/// V1 is all-or-nothing, and deliberately says so rather than implying the
/// graduated grant `docs/execution-sandbox-isolation.md` promises. Denial is an
/// empty network namespace, in which even loopback is unreachable and the
/// failure is an immediate `ENETUNREACH` rather than a timeout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NetworkAuthority {
    /// The payload runs in an empty network namespace.
    Denied,
    /// The payload keeps the engine's own network namespace.
    Granted,
}

impl NetworkAuthority {
    /// The authority a Summon's declared capabilities grant.
    #[must_use]
    pub fn of_capabilities(capabilities: &[Capability]) -> Self {
        if capabilities.contains(&Capability::Network) {
            Self::Granted
        } else {
            Self::Denied
        }
    }

    /// The stable wire spelling of this authority.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Denied => "denied",
            Self::Granted => "granted",
        }
    }

    /// The authority a wire spelling names, or `None` when it names none.
    #[must_use]
    pub const fn from_keyword(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"denied" => Some(Self::Denied),
            b"granted" => Some(Self::Granted),
            _ => None,
        }
    }
}

impl fmt::Display for NetworkAuthority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// One `setrlimit` ceiling the payload runs under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ResourceCeiling {
    /// `RLIMIT_CPU`, in seconds of processor time.
    CpuSeconds,
    /// `RLIMIT_AS`, in bytes of address space.
    AddressSpaceBytes,
    /// `RLIMIT_FSIZE`, in bytes of any single file written.
    FileSizeBytes,
    /// `RLIMIT_NOFILE`, in open descriptors.
    OpenFiles,
    /// `RLIMIT_NPROC`, in processes.
    Processes,
    /// `RLIMIT_CORE`, in bytes of core dump.
    CoreFileBytes,
}

impl ResourceCeiling {
    /// Every ceiling, in the order they are documented.
    pub const ALL: [Self; 6] = [
        Self::CpuSeconds,
        Self::AddressSpaceBytes,
        Self::FileSizeBytes,
        Self::OpenFiles,
        Self::Processes,
        Self::CoreFileBytes,
    ];

    /// The stable wire spelling of this ceiling.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::CpuSeconds => "cpu-seconds",
            Self::AddressSpaceBytes => "address-space-bytes",
            Self::FileSizeBytes => "file-size-bytes",
            Self::OpenFiles => "open-files",
            Self::Processes => "processes",
            Self::CoreFileBytes => "core-file-bytes",
        }
    }

    /// The ceiling a wire spelling names, or `None` when it names none.
    #[must_use]
    pub fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|ceiling| ceiling.keyword() == value)
    }
}

impl fmt::Display for ResourceCeiling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// Where one of the payload's output streams goes.
///
/// Inheriting the engine's own streams is deliberately not offered. A Waking's
/// output is evidence and has to be captured somewhere an engine can read it
/// back, and an inherited descriptor is additionally an unaudited channel out
/// of the sandbox that no mount topology or Landlock rule governs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputRouting {
    /// Straight to `/dev/null`.
    Discard,
    /// Into a host file the engine owns, opened by the helper before the pivot
    /// so the path is resolved outside the sandbox and the payload never sees
    /// it.
    File(PathBuf),
}

impl OutputRouting {
    /// The stable wire spelling of this routing.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Discard => "discard",
            Self::File(_) => "file",
        }
    }
}

impl fmt::Display for OutputRouting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => write!(f, "file {}", path.display()),
            Self::Discard => f.write_str(self.keyword()),
        }
    }
}

/// The complete authorization one Waking runs under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxSpec {
    sandbox_root: PathBuf,
    scopes: Vec<ScopeGrant>,
    network: NetworkAuthority,
    timeout: Duration,
    ceilings: BTreeMap<ResourceCeiling, u64>,
    environment: BTreeMap<String, String>,
    working_directory: ViewPath,
    argv: Vec<String>,
    stdout: OutputRouting,
    stderr: OutputRouting,
}

impl SandboxSpec {
    /// A sandbox rooted at `sandbox_root` that runs `argv` within `timeout`.
    ///
    /// `sandbox_root` is an empty directory the engine owns and the helper
    /// mounts the sandbox's private tmpfs over. It is deliberately not the
    /// execution view's own root: the tmpfs would hide the very content the
    /// scope binds are sourced from.
    ///
    /// An empty `argv` is the no-payload form. The helper performs every setup
    /// step and reports success without spawning anything, which is what lets
    /// [`crate::probe`] exercise the real path on a host whose sandbox contains
    /// no executable at all.
    #[must_use]
    pub fn new(sandbox_root: PathBuf, argv: Vec<String>, timeout: Duration) -> Self {
        Self {
            sandbox_root,
            scopes: Vec::new(),
            network: NetworkAuthority::Denied,
            timeout,
            ceilings: BTreeMap::new(),
            environment: BTreeMap::new(),
            working_directory: ViewPath::root(),
            argv,
            stdout: OutputRouting::Discard,
            stderr: OutputRouting::Discard,
        }
    }

    /// The same sandbox, granting `scopes`.
    #[must_use]
    pub fn granting(mut self, scopes: Vec<ScopeGrant>) -> Self {
        self.scopes = scopes;
        self
    }

    /// The same sandbox, with `network` authority.
    #[must_use]
    pub const fn reaching(mut self, network: NetworkAuthority) -> Self {
        self.network = network;
        self
    }

    /// The same sandbox, bounded by `ceilings`.
    #[must_use]
    pub fn bounded_by(mut self, ceilings: BTreeMap<ResourceCeiling, u64>) -> Self {
        self.ceilings = ceilings;
        self
    }

    /// The same sandbox, whose payload is told exactly `environment`.
    #[must_use]
    pub fn told(mut self, environment: BTreeMap<String, String>) -> Self {
        self.environment = environment;
        self
    }

    /// The same sandbox, whose payload starts in `working_directory`.
    #[must_use]
    pub fn starting_in(mut self, working_directory: ViewPath) -> Self {
        self.working_directory = working_directory;
        self
    }

    /// The same sandbox, routing the payload's streams.
    #[must_use]
    pub fn routing(mut self, stdout: OutputRouting, stderr: OutputRouting) -> Self {
        self.stdout = stdout;
        self.stderr = stderr;
        self
    }

    /// The directory the private tmpfs root is mounted over.
    #[must_use]
    pub fn sandbox_root(&self) -> &Path {
        &self.sandbox_root
    }

    /// Every bound scope.
    #[must_use]
    pub fn scopes(&self) -> &[ScopeGrant] {
        &self.scopes
    }

    /// Whether the payload keeps network reachability.
    #[must_use]
    pub const fn network(&self) -> NetworkAuthority {
        self.network
    }

    /// The wall-clock ceiling on the whole sandbox.
    #[must_use]
    pub const fn timeout(&self) -> Duration {
        self.timeout
    }

    /// The resource ceilings, by kind.
    #[must_use]
    pub const fn ceilings(&self) -> &BTreeMap<ResourceCeiling, u64> {
        &self.ceilings
    }

    /// The complete environment the payload is told, and nothing else.
    #[must_use]
    pub const fn environment(&self) -> &BTreeMap<String, String> {
        &self.environment
    }

    /// Where the payload starts.
    #[must_use]
    pub const fn working_directory(&self) -> &ViewPath {
        &self.working_directory
    }

    /// The payload's argument vector, empty for the no-payload form.
    #[must_use]
    pub fn argv(&self) -> &[String] {
        &self.argv
    }

    /// Where the payload's standard output goes.
    #[must_use]
    pub const fn stdout(&self) -> &OutputRouting {
        &self.stdout
    }

    /// Where the payload's standard error goes.
    #[must_use]
    pub const fn stderr(&self) -> &OutputRouting {
        &self.stderr
    }

    /// Refuses a specification that cannot be realized as a sandbox.
    ///
    /// Every rule here is a mount-topology or protocol fact rather than a
    /// preference, and each is checked before anything is launched so that a
    /// bad specification is never mistaken for a host that cannot sandbox.
    ///
    /// # Errors
    ///
    /// Returns [`SandboxError::Refused`] naming the offending element.
    pub fn validate(&self) -> Result<(), SandboxError> {
        absolute_utf8(&self.sandbox_root, "the sandbox root")?;
        if self.timeout.is_zero() {
            return Err(refused("the wall-clock ceiling is zero"));
        }
        u64::try_from(self.timeout.as_millis())
            .map_err(|_| refused("the wall-clock ceiling does not fit a millisecond count"))?;

        let mut seen: Vec<&str> = Vec::new();
        for scope in &self.scopes {
            let node = scope.view_path.as_node();
            if node == "/" {
                return Err(refused(
                    "a scope at / has no mount point: the sandbox root is the engine-owned \
                     tmpfs the pivot is performed from",
                ));
            }
            if seen.contains(&node) {
                return Err(refused(format!("{node} is bound twice")));
            }
            seen.push(node);
            absolute_utf8(&scope.host_path, node)?;
        }

        for (name, value) in &self.environment {
            if name.is_empty() || name.contains('=') || name.contains('\0') {
                return Err(refused(format!(
                    "{name:?} is not an environment variable name"
                )));
            }
            if value.contains('\0') {
                return Err(refused(format!("the value of {name} contains a NUL")));
            }
        }

        for argument in &self.argv {
            if argument.contains('\0') {
                return Err(refused("an argument contains a NUL"));
            }
        }

        for routing in [&self.stdout, &self.stderr] {
            if let OutputRouting::File(path) = routing {
                absolute_utf8(path, "an output routing")?;
            }
        }
        Ok(())
    }

    /// Makes the mount point this sandbox's private root will be mounted over
    /// exist.
    ///
    /// This lives on the specification, rather than in each implementation or
    /// each producer of one, because `sandbox_root` is documented as a
    /// directory the engine owns — and owning it means creating it. There were
    /// two producers, the availability probe and a real Waking, and only the
    /// second created its root; the first therefore reached
    /// `mount("tmpfs", root, ...)` against a path that did not exist, failed
    /// with `ENOENT`, and was diagnosed as a host refusing mounts. One owner,
    /// reached from the single place a specification is realized, is what makes
    /// both paths the same path.
    ///
    /// Creating the root is idempotent, so a producer that has already made it
    /// is neither refused nor disturbed.
    ///
    /// # Errors
    ///
    /// Returns [`SandboxError::Refused`] naming the root and the reason. A root
    /// that cannot be created is a specification that cannot be realized: a
    /// staging refusal recorded before anything is launched, never a mount
    /// failure reported from inside a sandbox that should not have started.
    pub fn prepare_root(&self) -> Result<(), SandboxError> {
        std::fs::create_dir_all(&self.sandbox_root).map_err(|error| {
            refused(format!(
                "{} could not be prepared as the sandbox root: {error}",
                self.sandbox_root.display()
            ))
        })
    }
}

fn refused(detail: impl Into<String>) -> SandboxError {
    SandboxError::Refused(detail.into())
}

/// Every path crossing the boundary must be absolute — the helper's working
/// directory is its own business — and nameable, because the request encoding
/// is text and a path that cannot be spelled cannot be authorized.
fn absolute_utf8(path: &Path, subject: &str) -> Result<(), SandboxError> {
    if path.to_str().is_none() {
        return Err(refused(format!(
            "{subject} is not valid UTF-8 and cannot be named across the sandbox boundary"
        )));
    }
    if !path.is_absolute() {
        return Err(refused(format!(
            "{subject} is relative: {}",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn view_path(value: &str) -> ViewPath {
        ViewPath::new(value).unwrap()
    }

    fn spec() -> SandboxSpec {
        SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            vec!["/bin/sh".to_owned()],
            Duration::from_millis(500),
        )
    }

    /// Read is the only binding kind that grants nothing, and effect is
    /// writable because reaching an authorized external destination is its
    /// entire purpose.
    #[test]
    fn writability_follows_the_binding_algebra() {
        assert_eq!(
            Writability::of_binding(BindingKind::Read),
            Writability::ReadOnly
        );
        for kind in [
            BindingKind::Edit,
            BindingKind::Create,
            BindingKind::Scratch,
            BindingKind::Effect,
        ] {
            assert_eq!(
                Writability::of_binding(kind),
                Writability::Writable,
                "{kind:?} grants write authority"
            );
        }
        for writability in [Writability::ReadOnly, Writability::Writable] {
            assert_eq!(
                Writability::from_keyword(writability.keyword()),
                Some(writability)
            );
            assert_eq!(writability.to_string(), writability.keyword());
        }
        assert_eq!(Writability::from_keyword("maybe"), None);
    }

    #[test]
    fn network_authority_follows_the_closed_capability_vocabulary() {
        assert_eq!(
            NetworkAuthority::of_capabilities(&[]),
            NetworkAuthority::Denied,
            "denial is what an undeclared Summon gets"
        );
        assert_eq!(
            NetworkAuthority::of_capabilities(&[Capability::Network]),
            NetworkAuthority::Granted
        );
        for authority in [NetworkAuthority::Denied, NetworkAuthority::Granted] {
            assert_eq!(
                NetworkAuthority::from_keyword(authority.keyword()),
                Some(authority)
            );
            assert_eq!(authority.to_string(), authority.keyword());
        }
        assert_eq!(NetworkAuthority::from_keyword("partial"), None);
    }

    #[test]
    fn every_ceiling_round_trips_its_wire_spelling() {
        for ceiling in ResourceCeiling::ALL {
            assert_eq!(
                ResourceCeiling::from_keyword(ceiling.keyword()),
                Some(ceiling)
            );
            assert_eq!(ceiling.to_string(), ceiling.keyword());
        }
        assert_eq!(ResourceCeiling::from_keyword("goodwill"), None);
    }

    #[test]
    fn output_routing_renders_its_destination() {
        assert_eq!(OutputRouting::Discard.to_string(), "discard");
        assert_eq!(OutputRouting::Discard.keyword(), "discard");
        let file = OutputRouting::File(PathBuf::from("/engine/out.log"));
        assert_eq!(file.keyword(), "file");
        assert_eq!(file.to_string(), "file /engine/out.log");
        assert_eq!(file.clone(), file);
        assert_ne!(file, OutputRouting::Discard);
    }

    #[test]
    fn a_grant_carries_where_a_scope_is_seen_and_where_it_lives() {
        let grant = ScopeGrant::new(
            view_path("/app/src"),
            PathBuf::from("/views/w0/app/src"),
            Writability::Writable,
        );
        assert_eq!(grant.view_path().as_node(), "/app/src");
        assert_eq!(grant.host_path(), Path::new("/views/w0/app/src"));
        assert_eq!(grant.writability(), Writability::Writable);
        assert_eq!(grant.clone(), grant);
        assert!(format!("{grant:?}").contains("Writable"));
    }

    #[test]
    fn a_spec_reports_every_authorization_it_carries() {
        let ceilings = BTreeMap::from([(ResourceCeiling::CpuSeconds, 30)]);
        let environment = BTreeMap::from([("PATH".to_owned(), "/bin".to_owned())]);
        let built = spec()
            .granting(vec![ScopeGrant::new(
                view_path("/app"),
                PathBuf::from("/views/w0/app"),
                Writability::ReadOnly,
            )])
            .reaching(NetworkAuthority::Granted)
            .bounded_by(ceilings.clone())
            .told(environment.clone())
            .starting_in(view_path("/app"))
            .routing(
                OutputRouting::File(PathBuf::from("/engine/out.log")),
                OutputRouting::File(PathBuf::from("/engine/err.log")),
            );

        assert_eq!(built.sandbox_root(), Path::new("/engine/sandbox"));
        assert_eq!(built.scopes().len(), 1);
        assert_eq!(built.network(), NetworkAuthority::Granted);
        assert_eq!(built.timeout(), Duration::from_millis(500));
        assert_eq!(built.ceilings(), &ceilings);
        assert_eq!(built.environment(), &environment);
        assert_eq!(built.working_directory().as_node(), "/app");
        assert_eq!(built.argv(), ["/bin/sh"]);
        assert_eq!(
            built.stdout(),
            &OutputRouting::File(PathBuf::from("/engine/out.log"))
        );
        assert_eq!(
            built.stderr(),
            &OutputRouting::File(PathBuf::from("/engine/err.log"))
        );
        built.validate().unwrap();
        assert_eq!(built.clone(), built);
        assert_ne!(built, spec());
        assert!(format!("{built:?}").contains("Granted"));

        let bare = spec();
        assert_eq!(bare.network(), NetworkAuthority::Denied);
        assert_eq!(bare.working_directory().as_node(), "/");
        assert!(bare.scopes().is_empty());
        assert!(bare.ceilings().is_empty());
        assert!(bare.environment().is_empty());
        assert_eq!(bare.stdout(), &OutputRouting::Discard);
        assert_eq!(bare.stderr(), &OutputRouting::Discard);
        bare.validate().unwrap();
    }

    /// The grants an assembled view earns are constructed by the Waking
    /// lifecycle, above this crate; what this crate owns is that a granted
    /// scope keeps the authority and the host path it was handed.
    #[test]
    fn a_granted_scope_keeps_its_authority_and_its_host_path() {
        let built = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            vec!["/bin/true".to_owned()],
            Duration::from_secs(1),
        )
        .granting(vec![
            ScopeGrant::new(
                view_path("/app"),
                PathBuf::from("/views/w0/app"),
                Writability::of_binding(BindingKind::Read),
            ),
            ScopeGrant::new(
                view_path("/app/out"),
                PathBuf::from("/views/w0/app/out"),
                Writability::of_binding(BindingKind::Create),
            ),
        ]);
        let grants: Vec<(&str, Writability)> = built
            .scopes()
            .iter()
            .map(|grant| (grant.view_path().as_node(), grant.writability()))
            .collect();
        assert_eq!(
            grants,
            [
                ("/app", Writability::ReadOnly),
                ("/app/out", Writability::Writable)
            ]
        );
        assert_eq!(
            built.scopes()[1].host_path(),
            Path::new("/views/w0/app/out"),
            "a grant binds where the view actually put the scope"
        );
        built.validate().unwrap();
    }

    fn refusal(spec: &SandboxSpec) -> String {
        spec.validate()
            .expect_err("the specification is invalid")
            .refusal()
            .expect("an invalid specification is refused rather than diagnosed as a host")
            .to_owned()
    }

    /// The tmpfs root is what the pivot is performed from, so a scope covering
    /// the whole view has nowhere to be mounted that the pivot could then use.
    #[test]
    fn a_scope_at_the_root_is_refused_rather_than_stacked() {
        let built = spec().granting(vec![ScopeGrant::new(
            view_path("/"),
            PathBuf::from("/views/w0"),
            Writability::ReadOnly,
        )]);
        assert!(refusal(&built).contains("a scope at / has no mount point"));
    }

    #[test]
    fn a_duplicated_scope_is_refused() {
        let grant = |writability| {
            ScopeGrant::new(
                view_path("/app"),
                PathBuf::from("/views/w0/app"),
                writability,
            )
        };
        let built = spec().granting(vec![
            grant(Writability::ReadOnly),
            grant(Writability::Writable),
        ]);
        assert_eq!(refusal(&built), "/app is bound twice");
    }

    #[test]
    fn every_path_crossing_the_boundary_must_be_absolute_and_nameable() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt as _;

        let relative = SandboxSpec::new(
            PathBuf::from("engine/sandbox"),
            Vec::new(),
            Duration::from_secs(1),
        );
        assert_eq!(
            refusal(&relative),
            "the sandbox root is relative: engine/sandbox"
        );

        let unnameable = SandboxSpec::new(
            PathBuf::from(OsString::from_vec(b"/engine/\xff".to_vec())),
            Vec::new(),
            Duration::from_secs(1),
        );
        assert!(refusal(&unnameable).contains("is not valid UTF-8"));

        let scope = spec().granting(vec![ScopeGrant::new(
            view_path("/app"),
            PathBuf::from("app"),
            Writability::ReadOnly,
        )]);
        assert_eq!(refusal(&scope), "/app is relative: app");

        let routed = spec().routing(
            OutputRouting::File(PathBuf::from("out.log")),
            OutputRouting::Discard,
        );
        assert_eq!(refusal(&routed), "an output routing is relative: out.log");
        let routed_error = spec().routing(
            OutputRouting::Discard,
            OutputRouting::File(PathBuf::from("err.log")),
        );
        assert_eq!(
            refusal(&routed_error),
            "an output routing is relative: err.log"
        );
    }

    #[test]
    fn a_ceiling_that_cannot_be_enforced_is_refused() {
        let zero = SandboxSpec::new(PathBuf::from("/engine/sandbox"), Vec::new(), Duration::ZERO);
        assert_eq!(refusal(&zero), "the wall-clock ceiling is zero");

        let enormous =
            SandboxSpec::new(PathBuf::from("/engine/sandbox"), Vec::new(), Duration::MAX);
        assert_eq!(
            refusal(&enormous),
            "the wall-clock ceiling does not fit a millisecond count"
        );
    }

    #[test]
    fn an_environment_or_argument_that_cannot_be_told_is_refused() {
        let named = spec().told(BTreeMap::from([("A=B".to_owned(), "x".to_owned())]));
        assert_eq!(
            refusal(&named),
            "\"A=B\" is not an environment variable name"
        );

        let empty = spec().told(BTreeMap::from([(String::new(), "x".to_owned())]));
        assert_eq!(refusal(&empty), "\"\" is not an environment variable name");

        let nul_name = spec().told(BTreeMap::from([("A\0B".to_owned(), "x".to_owned())]));
        assert!(refusal(&nul_name).contains("is not an environment variable name"));

        let nul_value = spec().told(BTreeMap::from([("A".to_owned(), "x\0y".to_owned())]));
        assert_eq!(refusal(&nul_value), "the value of A contains a NUL");

        let nul_argument = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            vec!["ok".to_owned(), "b\0d".to_owned()],
            Duration::from_secs(1),
        );
        assert_eq!(refusal(&nul_argument), "an argument contains a NUL");
    }

    /// The defect this method exists for: the engine names a root whose leaf
    /// has never been created, and the mount point has to exist before anything
    /// is mounted over it. Preparation is also idempotent, because a producer
    /// that already made the directory is the ordinary case.
    #[test]
    fn a_root_that_does_not_exist_yet_is_prepared_before_it_is_mounted_over() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().join("attempt").join("sandbox-probe");
        assert!(
            !root.exists(),
            "the leaf is absent, as production produces it"
        );

        let spec = SandboxSpec::new(root.clone(), Vec::new(), Duration::from_secs(1));
        spec.prepare_root().expect("the root can be created");
        assert!(root.is_dir(), "the mount point exists before any mount");

        spec.prepare_root()
            .expect("preparing an existing root disturbs nothing");
        assert!(root.is_dir());
    }

    /// A root that cannot be created is a specification that cannot be
    /// realized, and it says which root and why.
    #[test]
    fn a_root_that_cannot_be_created_is_refused_rather_than_left_to_the_mount() {
        use std::os::unix::fs::PermissionsExt as _;

        let scratch = tempfile::tempdir().unwrap();
        let mut permissions = std::fs::metadata(scratch.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        std::fs::set_permissions(scratch.path(), permissions.clone()).unwrap();

        let root = scratch.path().join("sandbox");
        let refusal = SandboxSpec::new(root.clone(), Vec::new(), Duration::from_secs(1))
            .prepare_root()
            .expect_err("an unwritable parent cannot hold a sandbox root");

        permissions.set_mode(0o755);
        std::fs::set_permissions(scratch.path(), permissions).unwrap();

        let detail = refusal.refusal().unwrap_or_default().to_owned();
        assert!(detail.contains(&root.display().to_string()), "{refusal}");
        assert!(
            detail.contains("could not be prepared as the sandbox root"),
            "{refusal}"
        );
    }
}
