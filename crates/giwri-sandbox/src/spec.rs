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
//! `giwri-engine`'s view assembly already applies: `edit`, `create` and `scratch`
//! grant write authority and `read` does not. `effect` is writable because it
//! names an authorized external mutable destination — the one binding kind
//! whose whole purpose is to reach outside the private view.
//!
//! # This crate knows nothing about execution views
//!
//! A [`ScopeGrant`] is a view path, a host path, and an authority. Where those
//! came from — an assembled execution view, a test, a future remote stager — is
//! not this crate's business, and the Waking lifecycle in `giwri-engine` is what
//! turns one into the other. The dependency runs that way and only that way: an
//! executor composes a sandbox, a sandbox never composes an executor.

use crate::boundary::{SANDBOX_PAYLOAD_GID, SANDBOX_PAYLOAD_UID};
use crate::failure::SandboxError;
use giwri_grammar::{BindingKind, CacheName, Capability, NameService, PayloadIdentity, ViewPath};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use zeroize::{Zeroize as _, ZeroizeOnDrop, Zeroizing};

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
            BindingKind::Edit | BindingKind::Create | BindingKind::Scratch | BindingKind::Cache => {
                Self::Writable
            }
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

/// Why a mounted cache overlay whose super options read back as `options` is
/// not the one asked for, or `None` when it is.
///
/// A kernel that ignored an option, or one whose defaults differ, would
/// otherwise hand the engine an upper layer holding redirects or metacopy
/// stubs it cannot replay. overlayfs lists `redirect_dir` only when it differs
/// from the module's own default, so a mount that omits it says nothing of
/// the mode by itself. `userxattr` does: the kernel admits no mode but
/// `nofollow` beside it, and always lists it.
#[must_use]
pub fn cache_overlay_refusal(options: &str) -> Option<String> {
    let options: Vec<&str> = options.split(',').collect();
    if !options.contains(&"userxattr") {
        return Some("the overlay did not read back userxattr".to_owned());
    }
    options
        .into_iter()
        .find(|option| {
            matches!(*option, "metacopy=on" | "index=on")
                || (option.starts_with("redirect_dir=") && *option != "redirect_dir=nofollow")
        })
        .map(|refused| format!("the overlay read back {refused}"))
}

/// One reusable cache, mounted over the view as an overlay of its own.
///
/// Four host directories compose it. `lower` is the immutable generation the
/// Waking reads from; `upper` and `work` are this Waking's private overlay
/// layers, which the engine publishes or discards once it ends; and
/// `fallback` is the empty directory the helper binds instead when the
/// kernel refuses the overlay — an empty cache the engine never publishes.
/// The helper mounts it with `userxattr,redirect_dir=nofollow,metacopy=off,
/// index=off` and refuses an overlay [`cache_overlay_refusal`] refuses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheMount {
    cache: CacheName,
    view_path: ViewPath,
    lower: PathBuf,
    upper: PathBuf,
    work: PathBuf,
    fallback: PathBuf,
}

impl CacheMount {
    /// The cache `cache`, mounted at `view_path` over `lower`, writing into
    /// `upper` through `work`, or binding `fallback` when no overlay mounts.
    #[must_use]
    pub const fn new(
        cache: CacheName,
        view_path: ViewPath,
        lower: PathBuf,
        upper: PathBuf,
        work: PathBuf,
        fallback: PathBuf,
    ) -> Self {
        Self {
            cache,
            view_path,
            lower,
            upper,
            work,
            fallback,
        }
    }

    /// Which cache this is.
    #[must_use]
    pub const fn cache(&self) -> &CacheName {
        &self.cache
    }

    /// Where the payload sees it.
    #[must_use]
    pub const fn view_path(&self) -> &ViewPath {
        &self.view_path
    }

    /// The immutable generation read through.
    #[must_use]
    pub fn lower(&self) -> &Path {
        &self.lower
    }

    /// This Waking's private write layer.
    #[must_use]
    pub fn upper(&self) -> &Path {
        &self.upper
    }

    /// The overlay's work directory, on the upper layer's filesystem.
    #[must_use]
    pub fn work(&self) -> &Path {
        &self.work
    }

    /// The empty directory bound when the overlay cannot be mounted.
    #[must_use]
    pub fn fallback(&self) -> &Path {
        &self.fallback
    }
}

/// The minimal facilities GIWRI creates inside every private root, in the order
/// the helper creates them.
///
/// They are named here rather than only in the helper because they are part of
/// the authorization algebra: a Runtime realization may not cover one, and its
/// own `./proc`, `./dev`, `./tmp`, `./home` and `./etc` are shadowed by these
/// rather than binding over them — an image's `etc` entries are projected one
/// level down, inside GIWRI's `/etc`, beside the files GIWRI generates.
/// `docs/execution-sandbox-isolation.md` states the same list as the facilities
/// the sandbox supplies itself. The secret facility joins them whenever a file
/// is delivered.
pub const GIWRI_FACILITIES: [&str; 5] = ["/proc", "/dev", "/tmp", HOME_FACILITY, ETC_FACILITY];

/// The facilities no declared scope may sit at or beneath: the scope would be
/// hidden by what GIWRI mounts there, or would hide it. The home is the one
/// facility a scope may sit beneath, which is how content is put there on
/// purpose.
const SCOPE_EXCLUDED: [&str; 4] = ["/proc", "/dev", ETC_FACILITY, "/tmp"];

/// Where every sandboxed Waking's home is: an empty, writable directory GIWRI
/// creates on the same engine-provided scratch surface as `/tmp`, under the
/// same engine-watched bound, and gone with the Waking.
///
/// One path for every provider, never an image's own user home, so one rule
/// holds whatever realized the userspace.
pub const HOME_FACILITY: &str = "/home/giwri";

/// GIWRI's own `/etc`: the files it generates from a fixed template, beside an
/// image's other `/etc` entries.
pub const ETC_FACILITY: &str = "/etc";

/// The name-service files GIWRI's template replaces an image's own copies of,
/// unless the Runtime chose the realization's ([`NameService::Realization`]).
pub const NAME_SERVICE_FILES: [&str; 3] = ["hosts", "nsswitch.conf", "resolv.conf"];

/// The resolvers the generated `resolv.conf` names, for a network-granted
/// Waking only. Fixed and public, so what a payload resolves through never
/// depends on the host it ran on (owner-approved, 2026-12-03).
pub const GENERATED_NAMESERVERS: [&str; 2] = ["1.1.1.1", "8.8.8.8"];

/// The generated `hosts`: localhost, and nothing of the host's.
const GENERATED_HOSTS: &str = "127.0.0.1\tlocalhost\n::1\tlocalhost\n";

/// The generated `nsswitch.conf`: hosts from the generated `hosts`, then DNS.
const GENERATED_NSSWITCH: &str = "hosts: files dns\n";

/// The account line GIWRI's `/etc` gives the payload: its own fixed identity,
/// with the home facility as its home.
fn account_lines(identity: PayloadIdentity) -> String {
    let user = format!(
        "giwri:x:{SANDBOX_PAYLOAD_UID}:{SANDBOX_PAYLOAD_GID}:GIWRI Waking:{HOME_FACILITY}:/bin/sh\n"
    );
    if identity == PayloadIdentity::Root {
        format!("root:x:0:0:root:{HOME_FACILITY}:/bin/sh\n{user}")
    } else {
        user
    }
}

/// The group line beside it.
fn group_lines(identity: PayloadIdentity) -> String {
    let user = format!("giwri:x:{SANDBOX_PAYLOAD_GID}:\n");
    if identity == PayloadIdentity::Root {
        format!("root:x:0:\n{user}")
    } else {
        user
    }
}

/// The generated `resolv.conf`.
fn resolver_lines() -> String {
    GENERATED_NAMESERVERS
        .iter()
        .flat_map(|server| ["nameserver ", server, "\n"])
        .collect()
}

/// One region of the resolved Runtime realization's userspace, and where the
/// payload sees it.
///
/// A projection is always read-only. The realization is the base userspace many
/// Wakings share out of one engine-private tree, so a payload that could write
/// through it would be writing into engine-private state and into every later
/// Waking that reuses the same realization. There is deliberately no writable
/// constructor to reach for.
///
/// A target of `/` is the whole-tree form every rootfs-shaped provider produces.
/// It is not a mount over the sandbox root — the root is the engine-owned tmpfs
/// the pivot is performed from — so it is projected as its own top-level
/// entries, which is what [`crate::projected_entries`] works out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeProjection {
    source: PathBuf,
    target: PathBuf,
}

impl RuntimeProjection {
    /// The projection that makes the realization's `source` visible at
    /// `target`, read-only.
    #[must_use]
    pub const fn new(source: PathBuf, target: PathBuf) -> Self {
        Self { source, target }
    }

    /// Where this executor currently holds the realization's content.
    #[must_use]
    pub fn source(&self) -> &Path {
        &self.source
    }

    /// Where the payload sees it.
    #[must_use]
    pub fn target(&self) -> &Path {
        &self.target
    }

    /// Whether this is the whole-tree form, projected as top-level entries.
    #[must_use]
    pub fn is_whole_tree(&self) -> bool {
        self.target == Path::new("/")
    }
}

/// Whether `covering` is `covered` or an ancestor directory of it, compared as
/// path text rather than by touching a filesystem: both sides are validated
/// absolute and free of `.` and `..`, so text is the whole of the answer.
fn covers(covering: &str, covered: &str) -> bool {
    let covering = covering.trim_end_matches('/');
    covered == covering || covered.starts_with(&format!("{covering}/"))
}

/// One absolute path's canonical spelling: the node it names, with no trailing
/// slash, no repeated separator, and no inert `.`.
///
/// Two projections are the same projection when they name the same node, and
/// `/opt` and `/opt/` name the same node. Comparing authored text instead would
/// let a pair through that the helper then mounts twice at one path, where the
/// second bind hides the first and the payload is given userspace nobody chose.
/// `Path::components` already drops the separators and the `.`, so this is that
/// normalization written back out.
fn normalized(target: &Path) -> String {
    let mut node = String::new();
    for component in target.components() {
        if let std::path::Component::Normal(name) = component {
            node.push('/');
            node.push_str(&name.to_string_lossy());
        }
    }
    if node.is_empty() {
        "/".to_owned()
    } else {
        node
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
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum OutputRouting {
    /// Straight to `/dev/null`.
    #[default]
    Discard,
    /// Into a host file the engine owns, opened by the helper before the pivot
    /// so the path is resolved outside the sandbox and the payload never sees
    /// it.
    File(PathBuf),
    /// Into an engine-created FIFO the engine holds the read end of, opened by
    /// the helper at the same place and under the same rule as [`Self::File`].
    ///
    /// A file is written and then read, which measures a ceiling after the
    /// payload has already exceeded it. A FIFO the engine drains is
    /// *enforcement*: when this side stops reading, the payload's writes block,
    /// and when this side ends the group they stop altogether. That is the
    /// whole of the difference, and it is why a Waking's own streams take this
    /// routing rather than the file one.
    Pipe(PathBuf),
}

impl OutputRouting {
    /// The stable wire spelling of this routing.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Discard => "discard",
            Self::File(_) => "file",
            Self::Pipe(_) => "pipe",
        }
    }

    /// The host path this routing opens, absent when it opens `/dev/null`.
    #[must_use]
    pub const fn path(&self) -> Option<&PathBuf> {
        match self {
            Self::File(path) | Self::Pipe(path) => Some(path),
            Self::Discard => None,
        }
    }
}

impl fmt::Display for OutputRouting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) | Self::Pipe(path) => {
                write!(f, "{} {}", self.keyword(), path.display())
            }
            Self::Discard => f.write_str(self.keyword()),
        }
    }
}

/// Where the payload's standard input comes from.
///
/// Stage 2's own standard input is the protocol request, so a payload's is
/// opened for it rather than inherited — which is also the only way it could
/// be, since the payload must never hold a descriptor onto the engine's side
/// of the protocol channel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum InputRouting {
    /// Straight from `/dev/null`: an empty standard input.
    #[default]
    Null,
    /// From a host file the engine materialized, opened read-only by the
    /// helper before the pivot, so the payload inherits a descriptor onto a
    /// file whose path it can no longer name.
    File(PathBuf),
}

impl InputRouting {
    /// The stable wire spelling of this routing.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::File(_) => "file",
        }
    }

    /// The host path this routing opens, absent when it opens `/dev/null`.
    #[must_use]
    pub const fn path(&self) -> Option<&PathBuf> {
        match self {
            Self::File(path) => Some(path),
            Self::Null => None,
        }
    }
}

impl fmt::Display for InputRouting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => write!(f, "file {}", path.display()),
            Self::Null => f.write_str(self.keyword()),
        }
    }
}

/// One ephemeral secret value on its way into a payload, whose `Debug` never
/// renders it.
///
/// This crate delivers secrets; it never resolves, compares, or retains them.
/// The wrapper exists for the same reason `giwri-engine`'s own secret value type
/// does: a derived `Debug` anywhere above it would otherwise put a credential
/// into every panic message and every rendered [`SandboxSpec`].
#[derive(PartialEq, Eq)]
pub struct DeliveredSecret(Zeroizing<Vec<u8>>);

// Its only field is `Zeroizing`, so dropping this wrapper retains the same
// volatile clear and compiler fence guarantee.
impl ZeroizeOnDrop for DeliveredSecret {}

#[cfg_attr(dylint_lib = "giwri_lints", allow(secret_value_hygiene))]
impl Clone for DeliveredSecret {
    /// Copies only where a caller explicitly asks to retain a sandbox
    /// specification for observation; the new buffer receives the same
    /// zeroize-on-drop protection as the original.
    fn clone(&self) -> Self {
        Self::new(self.expose_for_delivery())
    }
}

// clone-accepted: owner-decision: giwri-engine's SecretValue::new is this constructor; whether the two authority stages share one zeroizing type is a cross-crate decision
impl DeliveredSecret {
    /// The value `value`, held for delivery and for nothing else.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        let mut source = value.into();
        let mut bytes = Vec::with_capacity(source.len());
        bytes.extend_from_slice(source.as_bytes());
        source.zeroize();
        Self(Zeroizing::new(bytes))
    }

    /// The value itself, at the one boundary where it must exist in the clear:
    /// the environment a payload is told, or the bytes of the ephemeral file it
    /// is written into.
    ///
    /// # Panics
    ///
    /// Never: [`Self::new`] copies only valid UTF-8 and this buffer is not
    /// mutated before its zeroizing destructor runs.
    #[must_use]
    pub fn expose_for_delivery(&self) -> &str {
        std::str::from_utf8(&self.0).expect("a DeliveredSecret always contains UTF-8")
    }
}

impl fmt::Debug for DeliveredSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DeliveredSecret(<redacted>)")
    }
}

/// The ephemeral secret delivery of one Waking: a GIWRI-created private
/// facility, the files written into it, and the environment entries the payload
/// is told secretly.
///
/// `docs/runtime-environment-and-secret-semantics.md` §8.0 makes the sandboxed
/// placement a law rather than a convenience: the file lives "under a
/// GIWRI-created sandbox facility path on the sandbox's own private `tmpfs` —
/// the same class of minimal facility as the sandbox's `/proc`, `/dev`, and
/// `/tmp`". That is exactly what [`Self::facility`] names and what the helper
/// mounts, so the file never touches the host filesystem and dies with the
/// mount namespace.
///
/// The environment half is held here rather than in [`SandboxSpec::told`] for
/// the same reason [`DeliveredSecret`] exists: the composed non-secret
/// environment is a value the engine explains and retains, and a credential
/// merged into it would be retained with it.
// The sandbox specification is retained by test-only observers; this carrier
// remains an explicit, reviewed copying boundary and each copied value still
// zeroizes on drop.
#[cfg_attr(dylint_lib = "giwri_lints", allow(secret_value_hygiene))]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecretDelivery {
    facility: Option<ViewPath>,
    files: BTreeMap<String, DeliveredSecret>,
    environment: BTreeMap<String, DeliveredSecret>,
}

impl SecretDelivery {
    /// Delivering nothing, which is what every Waking whose Runtime declares no
    /// secret requirement gets.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// The same delivery, writing `files` — keyed by their single-component
    /// file name — into a private `tmpfs` facility mounted at `facility`.
    #[must_use]
    pub fn into_facility(
        self,
        facility: ViewPath,
        files: BTreeMap<String, DeliveredSecret>,
    ) -> Self {
        self.at_facility(facility).writing(files)
    }

    /// The same delivery, mounting its private facility at `facility`.
    #[must_use]
    pub fn at_facility(mut self, facility: ViewPath) -> Self {
        self.facility = Some(facility);
        self
    }

    /// The same delivery, writing `files` into whatever facility it has.
    ///
    /// A file with no facility is not silently dropped and not silently written
    /// somewhere else: it is a delivery [`SandboxSpec::validate`] refuses, which
    /// is why this may be set on its own at all.
    #[must_use]
    pub fn writing(mut self, files: BTreeMap<String, DeliveredSecret>) -> Self {
        self.files = files;
        self
    }

    /// The same delivery, additionally telling the payload `environment`.
    #[must_use]
    pub fn telling(mut self, environment: BTreeMap<String, DeliveredSecret>) -> Self {
        self.environment = environment;
        self
    }

    /// Where the private facility is mounted, absent when no file is delivered.
    #[must_use]
    pub const fn facility(&self) -> Option<&ViewPath> {
        self.facility.as_ref()
    }

    /// Each ephemeral file, by the name it takes within the facility.
    #[must_use]
    pub const fn files(&self) -> &BTreeMap<String, DeliveredSecret> {
        &self.files
    }

    /// Each environment entry the payload is told and nothing retains.
    #[must_use]
    pub const fn environment(&self) -> &BTreeMap<String, DeliveredSecret> {
        &self.environment
    }

    /// Whether anything at all is delivered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.environment.is_empty()
    }
}

/// How much of a diagnostic stream's beginning is kept.
///
/// A command that fails says why near the start — the invocation it could not
/// perform, the file it could not find — and says it again, differently, at
/// the end, where the stack unwinds and the summary lands. What sits between
/// them on a talkative command is progress output nobody reads twice.
pub const DIAGNOSTIC_HEAD_BYTES: usize = 64 * 1024;

/// How much of a diagnostic stream's end is kept.
pub const DIAGNOSTIC_TAIL_BYTES: usize = 64 * 1024;

/// How much of a semantic capture a reader holds in memory before it spills.
///
/// A semantic ceiling is measured in mebibytes and a Waking can run for hours,
/// so holding the whole of two streams resident for the length of the attempt
/// is a cost that scales with the wrong thing. Past this, the bytes go to a
/// file the engine owns and are read from there once, at the terminal
/// boundary, rather than being carried the whole way.
///
/// The value is the diagnostic budget deliberately: a reader is never asked to
/// hold more than the largest thing this crate keeps in memory anyway.
pub const CAPTURE_BUDGET_BYTES: usize = DIAGNOSTIC_HEAD_BYTES + DIAGNOSTIC_TAIL_BYTES;

/// What one of a payload's streams is read for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    /// A declared slot claims this stream, so the capture is a semantic value:
    /// exact up to `limit` bytes, and a failure past it. The reader takes one
    /// byte more than the ceiling, because "there was more" is an observation
    /// and not an inference from a length.
    Semantic {
        /// The effective ceiling, in bytes.
        limit: u64,
    },
    /// Nothing claims this stream, and the engine keeps a bounded head and
    /// tail of it as failure evidence. Overflow here is truncation, recorded
    /// as such, and never a breach.
    Diagnostic,
    /// Nothing claims this stream and the engine keeps nothing. It is still
    /// read, and read under the same discipline — see
    /// `docs/state-transition-and-dataflow-semantics.md` §3.1: an unclaimed
    /// stream is always drained, and the retention policy decides only what is
    /// kept. A payload therefore meets the same descriptor and the same
    /// backpressure whichever policy is in force, and cannot detect from its
    /// own execution which one it ran under.
    Discard,
}

/// Where a completed capture's bytes are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapturedBytes {
    /// Small enough to have stayed in the reader's own buffer.
    Resident(Vec<u8>),
    /// Past [`CAPTURE_BUDGET_BYTES`], and written to this engine-owned file.
    Spilled(PathBuf),
}

/// Everything one stream's reader observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamCapture {
    mode: CaptureMode,
    head: CapturedBytes,
    tail: Vec<u8>,
    retained: u64,
    written: u64,
    complete: bool,
    breached: bool,
}

impl StreamCapture {
    /// The capture a reader observed. Crate-private because the only truthful
    /// producer of one is the reader that did the reading, and every reader is
    /// Linux-only.
    #[cfg(target_os = "linux")]
    pub(crate) const fn observed(
        mode: CaptureMode,
        head: CapturedBytes,
        tail: Vec<u8>,
        retained: u64,
        written: u64,
        complete: bool,
        breached: bool,
    ) -> Self {
        Self {
            mode,
            head,
            tail,
            retained,
            written,
            complete,
            breached,
        }
    }

    /// What this stream was read for.
    #[must_use]
    pub const fn mode(&self) -> CaptureMode {
        self.mode
    }

    /// The capture itself for a semantic stream, and the retained beginning
    /// for a diagnostic one.
    #[must_use]
    pub const fn head(&self) -> &CapturedBytes {
        &self.head
    }

    /// The retained end of a diagnostic stream, empty when nothing was
    /// dropped between it and the head, and always empty for the other modes.
    ///
    /// It is a separate value rather than bytes appended after a marker, so
    /// the discontinuity is structural: nothing a payload can write makes its
    /// own output look continuous across the gap.
    #[must_use]
    pub fn tail(&self) -> &[u8] {
        &self.tail
    }

    /// How many bytes this capture actually holds.
    #[must_use]
    pub const fn retained(&self) -> u64 {
        self.retained
    }

    /// Whether the reader saw the stream reach its own end.
    ///
    /// False for a capture the engine stopped taking — a breach, or a Waking
    /// the engine gave up on — which is exactly when a recorded value must not
    /// claim to be the whole of what the payload said.
    #[must_use]
    pub const fn complete(&self) -> bool {
        self.complete
    }

    /// Whether more was written than is held.
    #[must_use]
    pub const fn truncated(&self) -> bool {
        self.written > self.retained
    }

    /// Whether a semantic capture exceeded its ceiling.
    #[must_use]
    pub const fn breached(&self) -> bool {
        self.breached
    }
}

/// The bound on a writable surface the engine provides — a Waking's scratch, or
/// its private `/dev/shm`: bytes and entries, both halves needed and neither a
/// substitute for the other.
///
/// R0 measured `RLIMIT_FSIZE` permitting 512 individually legal files, and a
/// payload can exhaust a filesystem's inodes while writing almost nothing. What
/// holds the bound differs: the engine's watchdog for the scratch, and the
/// tmpfs itself for `/dev/shm`. Neither needs a `setrlimit` slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceBound {
    bytes: u64,
    entries: u64,
}

impl SurfaceBound {
    /// The bound admitting `bytes` of content across `entries` names.
    #[must_use]
    pub const fn new(bytes: u64, entries: u64) -> Self {
        Self { bytes, entries }
    }

    /// The byte half.
    #[must_use]
    pub const fn bytes(self) -> u64 {
        self.bytes
    }

    /// The entry half.
    #[must_use]
    pub const fn entries(self) -> u64 {
        self.entries
    }
}

/// The complete authorization one Waking runs under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxSpec {
    sandbox_root: PathBuf,
    runtime: Vec<RuntimeProjection>,
    scopes: Vec<ScopeGrant>,
    caches: Vec<CacheMount>,
    network: NetworkAuthority,
    timeout: Duration,
    ceilings: BTreeMap<ResourceCeiling, u64>,
    scratch: Option<PathBuf>,
    shared_memory: Option<SurfaceBound>,
    environment: BTreeMap<String, String>,
    secrets: SecretDelivery,
    name_service: NameService,
    working_directory: ViewPath,
    argv: Vec<String>,
    stdin: InputRouting,
    stdout: OutputRouting,
    stderr: OutputRouting,
    payload_identity: PayloadIdentity,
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
            runtime: Vec::new(),
            scopes: Vec::new(),
            caches: Vec::new(),
            network: NetworkAuthority::Denied,
            timeout,
            ceilings: BTreeMap::new(),
            scratch: None,
            shared_memory: None,
            environment: BTreeMap::new(),
            secrets: SecretDelivery::none(),
            name_service: NameService::Generated,
            working_directory: ViewPath::root(),
            argv,
            stdin: InputRouting::Null,
            stdout: OutputRouting::Discard,
            stderr: OutputRouting::Discard,
            payload_identity: PayloadIdentity::User,
        }
    }

    /// The payload identity expressly declared by its Summon. `Root` means
    /// uid/gid 0 only inside the private user namespace; it is never host root.
    #[must_use]
    pub fn identifying_payload_as(mut self, identity: PayloadIdentity) -> Self {
        self.payload_identity = identity;
        self
    }

    /// The identity the payload receives inside its private user namespace.
    #[must_use]
    pub const fn payload_identity(&self) -> PayloadIdentity {
        self.payload_identity
    }

    /// The same sandbox, projecting the resolved Runtime realization's
    /// `runtime` userspace into its private root.
    ///
    /// Order matters and is preserved all the way to the kernel: the base
    /// userspace is projected first, and GIWRI's own facilities and the
    /// workflow's declared scopes are applied over it. A realization that
    /// supplies no projection — the bootstrap one does not — leaves this empty
    /// and the sandbox is built exactly as it was before Runtime realizations
    /// could contribute one.
    #[must_use]
    pub fn projecting(mut self, runtime: Vec<RuntimeProjection>) -> Self {
        self.runtime = runtime;
        self
    }

    /// The same sandbox, granting `scopes`.
    #[must_use]
    pub fn granting(mut self, scopes: Vec<ScopeGrant>) -> Self {
        self.scopes = scopes;
        self
    }

    /// The same sandbox, mounting `caches` over its view.
    #[must_use]
    pub fn mounting_caches(mut self, caches: Vec<CacheMount>) -> Self {
        self.caches = caches;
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

    /// The same sandbox, whose engine-provided scratch surface is the host
    /// directory `directory`.
    ///
    /// The engine creates the directory, one per Waking, and bounds what is
    /// written there with its own watchdog; the helper binds it and bounds
    /// nothing. The directory's `tmp/` and `home/` become the payload's `/tmp`
    /// and home.
    #[must_use]
    pub fn scratch_in(mut self, directory: PathBuf) -> Self {
        self.scratch = Some(directory);
        self
    }

    /// The same sandbox, whose payload has a private `/dev/shm` of at most
    /// `bound`.
    ///
    /// A tmpfs rather than part of the scratch surface: POSIX semaphores and
    /// shared memory objects live there, older C libraries accept nothing
    /// else, and the mount is what holds the bound. Stating none is refused by
    /// [`Self::validate_shared_memory`] rather than mounted unbounded.
    #[must_use]
    pub fn sharing_memory(mut self, bound: impl Into<Option<SurfaceBound>>) -> Self {
        self.shared_memory = bound.into();
        self
    }

    /// The same sandbox, whose payload is told exactly `environment`.
    #[must_use]
    pub fn told(mut self, environment: BTreeMap<String, String>) -> Self {
        self.environment = environment;
        self
    }

    /// The same sandbox, delivering `secrets` into its payload.
    ///
    /// The delivery is separate from [`Self::told`] on purpose: a secret is
    /// never merged into the composed non-secret environment the engine
    /// explains and retains, and the file half needs a private facility the
    /// non-secret environment has no concept of.
    #[must_use]
    pub fn delivering(mut self, secrets: SecretDelivery) -> Self {
        self.secrets = secrets;
        self
    }

    /// The same sandbox, taking the payload's name-service files from
    /// `source`: GIWRI's template by default, or the realization's own files,
    /// untouched, when the Runtime chose them.
    #[must_use]
    pub const fn resolving_names_through(mut self, source: NameService) -> Self {
        self.name_service = source;
        self
    }

    /// The same sandbox, whose payload starts in `working_directory`.
    #[must_use]
    pub fn starting_in(mut self, working_directory: ViewPath) -> Self {
        self.working_directory = working_directory;
        self
    }

    /// The same sandbox, routing the payload's output streams.
    #[must_use]
    pub fn routing(mut self, stdout: OutputRouting, stderr: OutputRouting) -> Self {
        self.stdout = stdout;
        self.stderr = stderr;
        self
    }

    /// The same sandbox, whose payload reads `stdin`.
    #[must_use]
    pub fn reading(mut self, stdin: InputRouting) -> Self {
        self.stdin = stdin;
        self
    }

    /// The directory the private tmpfs root is mounted over.
    #[must_use]
    pub fn sandbox_root(&self) -> &Path {
        &self.sandbox_root
    }

    /// Every region of Runtime userspace projected into the private root,
    /// empty for a realization that supplies none.
    #[must_use]
    pub fn runtime(&self) -> &[RuntimeProjection] {
        &self.runtime
    }

    /// Every bound scope.
    #[must_use]
    pub fn scopes(&self) -> &[ScopeGrant] {
        &self.scopes
    }

    /// Every cache mounted over the view, in the order the helper mounts them.
    #[must_use]
    pub fn caches(&self) -> &[CacheMount] {
        &self.caches
    }

    /// Every path inside the private root that GIWRI creates itself, in the
    /// order the helper creates them.
    ///
    /// The Runtime realization contributes the base userspace and GIWRI
    /// contributes these; where the two name one path, this side wins, because
    /// a `/proc` an image happened to ship is not a procfs reflecting this
    /// Waking's PID namespace and an image's `/run` is not the private tmpfs a
    /// credential is written onto.
    #[must_use]
    pub fn facilities(&self) -> Vec<&str> {
        let mut facilities: Vec<&str> = GIWRI_FACILITIES.to_vec();
        if let Some(facility) = self.secrets.facility() {
            facilities.push(facility.as_node());
        }
        facilities
    }

    /// Where the payload's name-service files come from.
    #[must_use]
    pub const fn name_service(&self) -> NameService {
        self.name_service
    }

    /// Every file GIWRI writes into the payload's `/etc`, by name, in name
    /// order: the fixed template, and nothing read from the host.
    ///
    /// The account files always. The name-service files unless the Runtime
    /// chose the realization's: `hosts` and `nsswitch.conf` always, and
    /// `resolv.conf` only with a network grant, since without one there is no
    /// resolver to name. An image's own entries of these names are not
    /// projected ([`crate::projected_entries`]); its other `/etc` entries are.
    #[must_use]
    pub fn etc_files(&self) -> Vec<(&'static str, Vec<u8>)> {
        let mut files = vec![
            ("group", group_lines(self.payload_identity).into_bytes()),
            ("passwd", account_lines(self.payload_identity).into_bytes()),
        ];
        if self.name_service == NameService::Generated {
            files.push(("hosts", GENERATED_HOSTS.as_bytes().to_vec()));
            files.push(("nsswitch.conf", GENERATED_NSSWITCH.as_bytes().to_vec()));
            if self.network == NetworkAuthority::Granted {
                files.push(("resolv.conf", resolver_lines().into_bytes()));
            }
        }
        files
    }

    /// The names of an image's own `/etc` entries GIWRI's take the place of:
    /// the account files always, and every name-service file under the
    /// generated template, whether or not this Waking is given that file.
    #[must_use]
    pub fn etc_replaced(&self) -> Vec<&'static str> {
        let mut replaced = vec!["group", "passwd"];
        if self.name_service == NameService::Generated {
            replaced.extend(NAME_SERVICE_FILES);
        }
        replaced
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

    /// The host directory backing the engine-provided scratch surface, when
    /// one is named.
    #[must_use]
    pub fn scratch_directory(&self) -> Option<&Path> {
        self.scratch.as_deref()
    }

    /// The bound on the payload's private `/dev/shm`, when one is stated.
    #[must_use]
    pub const fn shared_memory(&self) -> Option<SurfaceBound> {
        self.shared_memory
    }

    /// The complete environment the payload is told, and nothing else.
    #[must_use]
    pub const fn environment(&self) -> &BTreeMap<String, String> {
        &self.environment
    }

    /// The ephemeral secret delivery, empty for a Waking that requires none.
    #[must_use]
    pub const fn secrets(&self) -> &SecretDelivery {
        &self.secrets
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

    /// Where the payload's standard input comes from.
    #[must_use]
    pub const fn stdin(&self) -> &InputRouting {
        &self.stdin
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

        self.validate_runtime()?;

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
            self.validate_scope_placement(node)?;
        }

        self.validate_caches()?;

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

        self.validate_secrets()?;

        for routing in [&self.stdout, &self.stderr] {
            if let Some(path) = routing.path() {
                absolute_utf8(path, "an output routing")?;
            }
        }
        if let Some(path) = self.stdin.path() {
            absolute_utf8(path, "the standard-input routing")?;
        }
        Ok(())
    }

    /// Refuses a specification whose engine-provided scratch surface names no
    /// directory, or names one the helper could not resolve.
    ///
    /// Checked where the namespace request is built rather than in
    /// [`Self::validate`], because this is the one backend that binds the
    /// surface: the explicitly unsandboxed path has no mount namespace, records
    /// the dimension as not established, and would gain nothing from carrying a
    /// directory it cannot bind.
    ///
    /// # Errors
    ///
    /// Returns [`SandboxError::Refused`] when no directory is named, or when
    /// the one named is not an absolute UTF-8 path the separately executed
    /// helper can resolve.
    pub fn validate_scratch(&self) -> Result<(), SandboxError> {
        let Some(directory) = &self.scratch else {
            return Err(refused(
                "the engine-provided scratch surface names no directory: the payload's /tmp \
                 and home would have nothing to be",
            ));
        };
        absolute_utf8(directory, "the scratch directory").map(drop)
    }

    /// Refuses a specification that states no bound for the payload's
    /// `/dev/shm`, for the backend that mounts one.
    ///
    /// # Errors
    ///
    /// Returns [`SandboxError::Refused`] when no bound is stated.
    pub fn validate_shared_memory(&self) -> Result<SurfaceBound, SandboxError> {
        self.shared_memory.ok_or_else(|| {
            refused(
                "the payload's /dev/shm states no bound: a tmpfs mounted without one takes \
                 half of host memory",
            )
        })
    }

    /// Refuses a Runtime projection that could not be carried out, or could
    /// only be carried out by quietly giving the payload something other than
    /// what was authorized.
    ///
    /// Refusal is the whole point of checking here. The alternative to naming
    /// these before anything is launched is a helper that fails on a read-only
    /// filesystem halfway through building a root, or worse, one that succeeds
    /// with a facility the realization overwrote.
    fn validate_runtime(&self) -> Result<(), SandboxError> {
        let facilities = self.facilities();
        let mut seen: Vec<String> = Vec::new();
        for projection in &self.runtime {
            let spelled = absolute_utf8(&projection.target, "a runtime projection")?;
            absolute_utf8(
                &projection.source,
                &format!("the runtime projection at {spelled}"),
            )?;
            if projection
                .target
                .components()
                .any(|component| matches!(component, std::path::Component::ParentDir))
            {
                return Err(refused(format!(
                    "the runtime projection at {spelled} names a parent directory, which could \
                     place it outside the private root"
                )));
            }
            // Compared as nodes rather than as authored text: `/opt` and `/opt/`
            // are one target, and `/usr` and `/usr/local` are two that cannot
            // both survive the helper's ordering — it binds the first read-only
            // before the second's mount point could be created inside it, and
            // reversing the order would only hide the second instead.
            let target = normalized(&projection.target);
            if seen.contains(&target) {
                return Err(refused(format!("{target} is projected twice")));
            }
            // The whole-tree form is excluded from the overlap comparison
            // rather than treated as an ancestor of everything: it is not
            // mounted at `/` at all, but expanded into the realization's own
            // top-level names, so whether it collides with another projection
            // is a fact about the realization's contents rather than about the
            // two targets. [`crate::projected_entries`] settles that one, where
            // the tree has actually been read.
            if target != "/"
                && let Some(other) = seen.iter().find(|other| {
                    *other != "/" && (covers(other, &target) || covers(&target, other))
                })
            {
                return Err(refused(format!(
                    "the runtime projection at {target} overlaps the one at {other}, and only \
                     one of the two could survive: the ancestor is bound read-only, leaving the \
                     descendant no mount point that could be created, and binding the ancestor \
                     last would hide the descendant instead"
                )));
            }
            seen.push(target.clone());

            if projection.is_whole_tree() {
                // The whole-tree form covers everything by construction; its
                // top-level entries are what actually get projected, and the
                // facilities are excluded from them there rather than here.
                continue;
            }
            if let Some(facility) = facilities
                .iter()
                .find(|facility| covers(&target, facility))
                .copied()
            {
                return Err(refused(format!(
                    "the runtime projection at {target} would cover {facility}, which GIWRI \
                     creates itself"
                )));
            }
            if let Some(facility) = facilities
                .iter()
                .find(|facility| covers(facility, &target))
                .copied()
            {
                // The other direction, and just as pointless to carry out: the
                // projection would be built and then hidden the moment GIWRI
                // mounted its facility over the path it sits beneath, leaving a
                // payload with userspace it was told it had and cannot see.
                return Err(refused(format!(
                    "the runtime projection at {target} lies beneath {facility}, which GIWRI \
                     creates itself and would mount over it"
                )));
            }
            if let Some(scope) = self
                .scopes
                .iter()
                .map(|scope| scope.view_path.as_node())
                .find(|scope| *scope != target && covers(&target, scope))
            {
                return Err(refused(format!(
                    "{scope} is declared beneath the runtime projection at {target}, where its \
                     mount point cannot be created because the projected userspace is read-only"
                )));
            }
        }

        // A scope beneath the *whole-tree* form is not settled here. Its mount
        // point is only unreachable when the realization actually supplies the
        // top-level name the scope sits under, which validation cannot see and
        // must not guess; [`crate::projected_entries`] refuses that pair once
        // the tree has been read, with the same reason and the same locus.
        Ok(())
    }

    /// Refuses a cache that could not be its own mount: at `/`, over or
    /// beneath a facility, overlapping a scope or another cache, or composed
    /// from a directory the helper could not resolve.
    ///
    /// The overlap rules are the definition layer's, checked again where the
    /// mounts are made: a cache mounted inside a scope would hide part of it,
    /// and a scope inside a cache would be hidden by the overlay.
    fn validate_caches(&self) -> Result<(), SandboxError> {
        let mut seen: Vec<&str> = Vec::new();
        for cache in &self.caches {
            let node = cache.view_path.as_node();
            if node == "/" {
                return Err(refused(
                    "a cache at / has no mount point: the sandbox root is the engine-owned \
                     tmpfs the pivot is performed from",
                ));
            }
            for directory in [&cache.lower, &cache.upper, &cache.work, &cache.fallback] {
                absolute_utf8(directory, &format!("a directory of the cache at {node}"))?;
            }
            self.validate_scope_placement(node)?;
            if let Some(other) = self
                .scopes
                .iter()
                .map(|scope| scope.view_path.as_node())
                .chain(seen.iter().copied())
                .find(|other| covers(other, node) || covers(node, other))
            {
                return Err(refused(format!(
                    "the cache at {node} overlaps {other}; a cache is its own mount, and \
                     nothing else may equal, contain, or lie inside it"
                )));
            }
            seen.push(node);
        }
        Ok(())
    }

    /// Refuses a scope GIWRI's own facilities would hide, or that would hide
    /// one of them.
    ///
    /// The helper binds every scope after the scratch surface and before the
    /// other facilities, so a scope beneath `/proc`, `/dev` or `/etc` would be
    /// mounted over, and one beneath `/tmp` would hide part of the recorded
    /// scratch surface. Beneath the home is the exception: a scope there is
    /// bound over the home's own directory, which is how content is placed in
    /// the home on purpose.
    fn validate_scope_placement(&self, node: &str) -> Result<(), SandboxError> {
        if let Some(facility) = SCOPE_EXCLUDED
            .iter()
            .find(|facility| covers(facility, node))
        {
            return Err(refused(format!(
                "{node} is declared at or beneath {facility}, which GIWRI creates itself"
            )));
        }
        // The secret facility is left to `validate_secrets`, which refuses a
        // scope holding it for the reason that matters there: the alias walk
        // and harvest reach inside a scope.
        let secret = self.secrets.facility().map(ViewPath::as_node);
        if let Some(facility) = self
            .facilities()
            .into_iter()
            .filter(|facility| Some(*facility) != secret)
            .find(|facility| covers(node, facility))
        {
            return Err(refused(format!(
                "a scope at {node} would cover {facility}, which GIWRI creates itself"
            )));
        }
        Ok(())
    }

    /// Refuses an ephemeral secret delivery that could not be carried out as
    /// §8.0 states it.
    ///
    /// Every refusal here names the requirement's non-secret target — a
    /// variable name, a file name, a facility path — and never a value.
    fn validate_secrets(&self) -> Result<(), SandboxError> {
        for name in self.secrets.environment.keys() {
            if name.is_empty() || name.contains('=') || name.contains('\0') {
                return Err(refused(format!(
                    "{name:?} is not an environment variable name"
                )));
            }
            if self.environment.contains_key(name) {
                return Err(refused(format!(
                    "{name} is told both as composed environment and as a delivered secret, and \
                     no order between them would be a decision the engine made"
                )));
            }
        }
        for value in self.secrets.environment.values() {
            if value.expose_for_delivery().contains('\0') {
                return Err(refused("a delivered secret value contains a NUL"));
            }
        }

        let Some(facility) = self.secrets.facility.as_ref() else {
            if self.secrets.files.is_empty() {
                return Ok(());
            }
            return Err(refused(
                "an ephemeral secret file was delivered with no private facility to write it \
                 into, and the host filesystem is not an alternative",
            ));
        };
        if facility.as_node() == "/" {
            return Err(refused(
                "the secret facility cannot be the process root: it is a private tmpfs mounted \
                 within the sandbox, not the sandbox itself",
            ));
        }
        for scope in &self.scopes {
            if giwri_grammar::containment(&scope.view_path, facility).is_some() {
                return Err(refused(format!(
                    "{} would place the secret facility inside a declared scope, where the alias \
                     walk and harvest reach",
                    scope.view_path.as_node()
                )));
            }
        }
        for name in self.secrets.files.keys() {
            if name.is_empty()
                || name == "."
                || name == ".."
                || name.contains('/')
                || name.contains('\0')
            {
                return Err(refused(format!(
                    "{name:?} is not a single-component secret file name"
                )));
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
///
/// And it must mean the same thing on the far side. The helper is a separately
/// executed program, so a name beneath `/proc/self` or `/proc/thread-self` —
/// a held descriptor's `/proc/self/fd/<n>` is the standing case — is resolved
/// against the *helper's* descriptor table, where it names nothing or
/// something else entirely. Refusing it here says so before anything is
/// launched, rather than as a setup failure deep inside root construction.
fn absolute_utf8<'path>(path: &'path Path, subject: &str) -> Result<&'path str, SandboxError> {
    let Some(spelled) = path.to_str() else {
        return Err(refused(format!(
            "{subject} is not valid UTF-8 and cannot be named across the sandbox boundary"
        )));
    };
    if !path.is_absolute() {
        return Err(refused(format!("{subject} is relative: {spelled}")));
    }
    if giwri_threshold::process_relative::is_process_relative(path.as_os_str()) {
        return Err(refused(format!(
            "{subject} names this process's own descriptor table, which the separately \
             executed sandbox helper would resolve against its own: {spelled}"
        )));
    }
    Ok(spelled)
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

    /// Read is the only binding kind that grants nothing; edit/create/scratch
    /// are the complete private-filesystem write-authority vocabulary.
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
            BindingKind::Cache,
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

    fn path(value: &str) -> ViewPath {
        ViewPath::new(value).expect("a view path")
    }

    fn cache(name: &str, view: &str, upper: &str) -> CacheMount {
        CacheMount::new(
            giwri_grammar::CacheName::new(name).unwrap(),
            path(view),
            PathBuf::from("/engine/cache/gen"),
            PathBuf::from(upper),
            PathBuf::from("/engine/cache/work"),
            PathBuf::from("/views/w0/c"),
        )
    }

    /// A cache is mounted where nothing else is: not over a facility GIWRI
    /// creates, not beside a scope it overlaps, not twice, and composed only
    /// from absolute host directories.
    #[test]
    fn a_cache_mount_is_refused_where_it_cannot_be_its_own_mount() {
        let with = |caches: Vec<CacheMount>| {
            spec()
                .granting(vec![ScopeGrant::new(
                    path("/out"),
                    PathBuf::from("/views/w0/out"),
                    Writability::Writable,
                )])
                .mounting_caches(caches)
        };
        assert!(with(vec![cache("c", "/cache/c", "/u")]).validate().is_ok());
        for (caches, why) in [
            (vec![cache("c", "/tmp/c", "/u")], "/tmp"),
            (vec![cache("c", "/out/c", "/u")], "/out"),
            (vec![cache("c", "/", "/u")], "/"),
            (
                vec![cache("c", "/cache", "/u"), cache("d", "/cache/d", "/v")],
                "/cache",
            ),
            (vec![cache("c", "/cache/c", "relative")], "relative"),
        ] {
            let refusal = with(caches).validate().expect_err(why);
            assert!(
                refusal.refusal().is_some_and(|text| text.contains(why)),
                "{refusal}"
            );
        }
        let mounted = with(vec![cache("c", "/cache/c", "/u")]);
        assert_eq!(mounted.caches().len(), 1);
        assert_eq!(mounted.caches()[0].cache().as_str(), "c");
        assert!(format!("{:?}", mounted.caches()[0]).contains("CacheMount"));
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
        assert_eq!(bare.scopes(), []);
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

    /// A name that resolves through this process's descriptor table means
    /// something else in the separately executed helper, so it is refused
    /// wherever a host path crosses — the runtime projection source an
    /// anchored project's cache once handed over is the standing case.
    #[test]
    fn a_path_through_this_processs_own_descriptors_cannot_cross_the_boundary() {
        let descriptor = "/proc/self/fd/3/.giwri/runtime/roots/sha256-00";
        let projected = spec().projecting(vec![RuntimeProjection::new(
            PathBuf::from(descriptor),
            PathBuf::from("/"),
        )]);
        assert_eq!(
            refusal(&projected),
            format!(
                "the runtime projection at / names this process's own descriptor table, which \
                 the separately executed sandbox helper would resolve against its own: \
                 {descriptor}"
            )
        );
        let scope = spec().granting(vec![ScopeGrant::new(
            view_path("/app"),
            PathBuf::from("/proc/thread-self/fd/4/view"),
            Writability::ReadOnly,
        )]);
        assert!(refusal(&scope).starts_with("/app names this process's own descriptor table"));
        let unrelated = spec().granting(vec![ScopeGrant::new(
            view_path("/app"),
            PathBuf::from("/proc/selfish/view"),
            Writability::ReadOnly,
        )]);
        assert_eq!(
            unrelated.validate(),
            Ok(()),
            "only the process's own names are refused"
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

    /// The scratch surface is a directory the engine owns and the helper
    /// binds; the sandbox states which one and bounds nothing.
    #[test]
    fn a_scratch_surface_names_the_directory_that_backs_it() {
        assert_eq!(spec().scratch_directory(), None);
        assert!(
            spec().validate().is_ok(),
            "a surface with no directory is not a malformed specification: the unsandboxed \
             backend binds nothing and records the dimension as not established"
        );
        assert!(spec().validate_scratch().is_err());

        let named = spec().scratch_in(PathBuf::from("/engine/scratch/waking"));
        assert_eq!(
            named.scratch_directory(),
            Some(Path::new("/engine/scratch/waking"))
        );
        assert!(named.validate_scratch().is_ok());
        assert!(
            spec()
                .scratch_in(PathBuf::from("scratch/waking"))
                .validate_scratch()
                .is_err(),
            "the helper is a separate program, so the directory is named absolutely"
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

    /// A projection is where a payload's base userspace comes from, and the
    /// specification carries it as it carries every other authorization: as a
    /// value the request renders and nothing at the far end invents.
    #[test]
    fn a_spec_carries_the_runtime_userspace_it_projects_and_the_facilities_it_supplies() {
        let bare = spec();
        assert!(
            bare.runtime().is_empty(),
            "a realization that projects nothing is the shape every sandbox had before this"
        );
        assert_eq!(
            bare.facilities(),
            ["/proc", "/dev", "/tmp", "/home/giwri", "/etc"]
        );

        let projection = RuntimeProjection::new(
            PathBuf::from("/engine/runtime/aa/rootfs"),
            PathBuf::from("/"),
        );
        assert_eq!(
            projection.source(),
            Path::new("/engine/runtime/aa/rootfs"),
            "executor-local, and never durable identity"
        );
        assert_eq!(projection.target(), Path::new("/"));
        assert!(projection.is_whole_tree());
        assert_eq!(projection.clone(), projection);
        assert!(format!("{projection:?}").contains("RuntimeProjection"));

        let placed = RuntimeProjection::new(
            PathBuf::from("/engine/runtime/aa/store"),
            PathBuf::from("/nix/store"),
        );
        assert!(!placed.is_whole_tree());
        assert_ne!(placed, projection);

        let built = spec().projecting(vec![projection.clone(), placed]);
        assert_eq!(built.runtime().len(), 2);
        assert_eq!(built.runtime()[0], projection);
        built.validate().unwrap();

        let delivering =
            spec().delivering(SecretDelivery::none().at_facility(view_path("/run/giwri-secrets")));
        assert_eq!(
            delivering.facilities(),
            [
                "/proc",
                "/dev",
                "/tmp",
                "/home/giwri",
                "/etc",
                "/run/giwri-secrets"
            ],
            "the secret facility is a GIWRI-created facility like the others"
        );
    }

    /// Every arrangement of a projection that could only be carried out by
    /// giving the payload something other than what was authorized.
    #[test]
    fn a_runtime_projection_that_cannot_be_carried_out_is_refused_before_anything_is_launched() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt as _;

        let projecting = |source: &str, target: &str| {
            spec().projecting(vec![RuntimeProjection::new(
                PathBuf::from(source),
                PathBuf::from(target),
            )])
        };

        assert_eq!(
            refusal(&projecting("/held/rootfs", "opt")),
            "a runtime projection is relative: opt"
        );
        let unnameable = spec().projecting(vec![RuntimeProjection::new(
            PathBuf::from("/held/rootfs"),
            PathBuf::from(OsString::from_vec(b"/\xff".to_vec())),
        )]);
        assert!(refusal(&unnameable).contains("is not valid UTF-8"));
        assert_eq!(
            refusal(&projecting("held/rootfs", "/opt")),
            "the runtime projection at /opt is relative: held/rootfs"
        );
        assert!(
            refusal(&projecting("/held/rootfs", "/opt/../../escape")).contains(
                "names a parent directory, which could place it outside the private root"
            )
        );

        let twice = spec().projecting(vec![
            RuntimeProjection::new(PathBuf::from("/held/one"), PathBuf::from("/opt")),
            RuntimeProjection::new(PathBuf::from("/held/two"), PathBuf::from("/opt")),
        ]);
        assert_eq!(refusal(&twice), "/opt is projected twice");

        for (target, facility) in [("/dev", "/dev"), ("/", "/proc")] {
            if target == "/" {
                // The whole-tree form covers every facility by construction and
                // is projected as its top-level entries instead, so it is the
                // one target this rule must not reach.
                projecting("/held/rootfs", target).validate().unwrap();
                continue;
            }
            assert_eq!(
                refusal(&projecting("/held/rootfs", target)),
                format!(
                    "the runtime projection at {target} would cover {facility}, which GIWRI \
                     creates itself"
                )
            );
        }
        assert_eq!(
            refusal(&projecting("/held/rootfs", "/tmp/inner")),
            "the runtime projection at /tmp/inner lies beneath /tmp, which GIWRI creates itself \
             and would mount over it",
            "userspace GIWRI would hide is refused as surely as userspace that would hide GIWRI"
        );

        let over_secrets = projecting("/held/rootfs", "/run/")
            .delivering(SecretDelivery::none().at_facility(view_path("/run/giwri-secrets")));
        assert!(
            refusal(&over_secrets).contains("would cover /run/giwri-secrets"),
            "a trailing slash is inert, and the secret facility is still covered"
        );
    }

    /// Two projections that cannot both survive the helper's ordering, and the
    /// trailing slash that would otherwise smuggle one past the duplicate
    /// check. Mount order is documented and unambiguous: an ancestor bound
    /// first is read-only before the descendant's mount point could be created
    /// in it, and an ancestor bound last hides the descendant.
    #[test]
    fn projections_that_overlap_or_alias_one_another_are_refused() {
        let pair = |first: &str, second: &str| {
            spec().projecting(vec![
                RuntimeProjection::new(PathBuf::from("/held/one"), PathBuf::from(first)),
                RuntimeProjection::new(PathBuf::from("/held/two"), PathBuf::from(second)),
            ])
        };

        let stated = refusal(&pair("/usr", "/usr/local"));
        assert!(
            stated.contains(
                "the runtime projection at /usr/local overlaps the one at /usr, and only one of \
                 the two could survive"
            ),
            "{stated}"
        );
        assert!(
            refusal(&pair("/usr/local", "/usr"))
                .contains("the runtime projection at /usr overlaps the one at /usr/local"),
            "the order the two are stated in changes nothing"
        );
        assert_eq!(
            refusal(&pair("/opt", "/opt/")),
            "/opt is projected twice",
            "a trailing slash is inert, and two spellings of one node are one target"
        );
        assert_eq!(
            refusal(&pair("/opt", "/opt/./")),
            "/opt is projected twice",
            "and so is an inert . component"
        );

        pair("/opt", "/usr/local")
            .validate()
            .expect("disjoint projections never meet");
        pair("/opt", "/opt-tools")
            .validate()
            .expect("a shared prefix is not a shared path");
    }

    /// The whole-tree form is deliberately not treated as an ancestor of every
    /// other target: it is expanded into the realization's own top-level names
    /// rather than mounted at `/`, so whether it collides with anything is a
    /// fact about the tree. `projected_entries` settles that once the tree has
    /// been read.
    #[test]
    fn the_whole_tree_form_is_not_an_ancestor_of_every_other_projection() {
        spec()
            .projecting(vec![
                RuntimeProjection::new(PathBuf::from("/held/rootfs"), PathBuf::from("/")),
                RuntimeProjection::new(PathBuf::from("/held/opt"), PathBuf::from("/opt/held")),
            ])
            .validate()
            .expect("the collision, if any, is in the realization rather than in the pair");

        let twice = spec().projecting(vec![
            RuntimeProjection::new(PathBuf::from("/held/one"), PathBuf::from("/")),
            RuntimeProjection::new(PathBuf::from("/held/two"), PathBuf::from("/")),
        ]);
        assert_eq!(
            refusal(&twice),
            "/ is projected twice",
            "two whole trees are still two projections of one node"
        );
    }

    /// A scope *over* a projected path is an ordinary overmount and the scope
    /// wins. A scope *beneath* one has no mount point that could be created,
    /// because the userspace it would be created in is read-only — so it is
    /// refused rather than discovered halfway through building a root.
    #[test]
    fn a_scope_beneath_projected_userspace_is_refused_and_a_scope_over_it_is_not() {
        let projected = || {
            spec().projecting(vec![RuntimeProjection::new(
                PathBuf::from("/held/rootfs/usr"),
                PathBuf::from("/usr"),
            )])
        };
        let scope = |node: &str| {
            ScopeGrant::new(
                view_path(node),
                PathBuf::from("/views/w0/app"),
                Writability::ReadOnly,
            )
        };

        projected()
            .granting(vec![scope("/usr")])
            .validate()
            .expect("a scope at the projected path is bound over it, in that order");
        projected()
            .granting(vec![scope("/app")])
            .validate()
            .expect("an unrelated scope never meets the projection at all");

        assert_eq!(
            refusal(&projected().granting(vec![scope("/usr/local/app")])),
            "/usr/local/app is declared beneath the runtime projection at /usr, where its mount \
             point cannot be created because the projected userspace is read-only"
        );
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

    fn secret(value: &str) -> DeliveredSecret {
        DeliveredSecret::new(value)
    }

    fn delivering(files: &[(&str, &str)], environment: &[(&str, &str)]) -> SecretDelivery {
        SecretDelivery::none()
            .into_facility(
                view_path("/run/giwri-secrets"),
                files
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), secret(value)))
                    .collect(),
            )
            .telling(
                environment
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), secret(value)))
                    .collect(),
            )
    }

    /// A delivered secret exists to be handed to a payload and to appear
    /// nowhere else — not in a rendered specification, not in a panic message,
    /// not in a log line somebody added later.
    #[test]
    fn a_delivered_secret_is_carried_without_ever_being_rendered() {
        let delivery = delivering(&[("github-token", "ghp_live")], &[("API_KEY", "sk_live")]);
        let built = spec().delivering(delivery.clone());

        assert_eq!(
            built.secrets().facility().map(ViewPath::as_node),
            Some("/run/giwri-secrets")
        );
        assert_eq!(
            built.secrets().files()["github-token"].expose_for_delivery(),
            "ghp_live"
        );
        assert_eq!(
            built.secrets().environment()["API_KEY"].expose_for_delivery(),
            "sk_live"
        );
        assert!(!built.secrets().is_empty());
        assert!(SecretDelivery::none().is_empty());
        assert!(spec().secrets().is_empty());
        built.validate().unwrap();

        let rendered = format!("{built:?}");
        assert!(
            !rendered.contains("ghp_live") && !rendered.contains("sk_live"),
            "a rendered specification published a credential: {rendered}"
        );
        assert!(rendered.contains("DeliveredSecret(<redacted>)"));
        assert!(format!("{:?}", secret("ghp_live")).contains("<redacted>"));
        assert_eq!(delivery.clone(), delivery);
        assert_ne!(delivery, SecretDelivery::none());
        assert_eq!(secret("a"), secret("a"));
        assert_ne!(secret("a"), secret("b"));
    }

    /// §8.0 makes the sandboxed placement a law, so every way of breaking it is
    /// a refusal before anything is launched rather than a secret written
    /// somewhere weaker than the law allows. None of the refusals quotes a
    /// value.
    #[test]
    fn an_ephemeral_secret_delivery_that_would_break_the_placement_law_is_refused() {
        let no_facility = spec().delivering(
            SecretDelivery::none()
                .writing(BTreeMap::from([("token".to_owned(), secret("ghp_live"))])),
        );
        let detail = refusal(&no_facility);
        assert!(detail.contains("no private facility"), "{detail}");
        assert!(!detail.contains("ghp_live"), "{detail}");

        let at_root = spec().delivering(SecretDelivery::none().at_facility(view_path("/")));
        assert!(refusal(&at_root).contains("cannot be the process root"));

        let inside_scope = spec()
            .granting(vec![ScopeGrant::new(
                view_path("/run"),
                PathBuf::from("/views/w0/run"),
                Writability::ReadOnly,
            )])
            .delivering(delivering(&[("token", "ghp_live")], &[]));
        let detail = refusal(&inside_scope);
        assert!(detail.contains("inside a declared scope"), "{detail}");

        for name in ["", ".", "..", "a/b", "a\0b"] {
            let bad = spec().delivering(SecretDelivery::none().into_facility(
                view_path("/run/giwri-secrets"),
                BTreeMap::from([(name.to_owned(), secret("ghp_live"))]),
            ));
            let detail = refusal(&bad);
            assert!(
                detail.contains("single-component secret file name"),
                "{name:?}: {detail}"
            );
            assert!(!detail.contains("ghp_live"));
        }

        for name in ["", "A=B", "A\0B"] {
            let bad = spec().delivering(
                SecretDelivery::none()
                    .telling(BTreeMap::from([(name.to_owned(), secret("sk_live"))])),
            );
            assert!(
                refusal(&bad).contains("is not an environment variable name"),
                "{name:?}"
            );
        }

        let nul = spec().delivering(
            SecretDelivery::none()
                .telling(BTreeMap::from([("API_KEY".to_owned(), secret("a\0b"))])),
        );
        assert!(refusal(&nul).contains("contains a NUL"));

        let collides = spec()
            .told(BTreeMap::from([(
                "API_KEY".to_owned(),
                "public".to_owned(),
            )]))
            .delivering(
                SecretDelivery::none()
                    .telling(BTreeMap::from([("API_KEY".to_owned(), secret("sk_live"))])),
            );
        let detail = refusal(&collides);
        assert!(
            detail.contains("told both as composed environment"),
            "{detail}"
        );
        assert!(!detail.contains("sk_live"));
    }

    fn whole_tree() -> RuntimeProjection {
        RuntimeProjection::new(PathBuf::from("/held/rootfs"), PathBuf::from("/"))
    }

    fn store_member() -> RuntimeProjection {
        RuntimeProjection::new(
            PathBuf::from("/nix/store/aaa-env"),
            PathBuf::from("/nix/store/aaa-env"),
        )
    }

    /// Every sandboxed Waking gets the home facility and GIWRI's own `/etc`,
    /// whatever realized its userspace.
    #[test]
    fn the_home_and_etc_are_always_facilities() {
        for realized in [
            spec(),
            spec().projecting(vec![store_member()]),
            spec().projecting(vec![whole_tree()]),
        ] {
            let facilities = realized.facilities();
            assert!(facilities.contains(&HOME_FACILITY), "{facilities:?}");
            assert!(facilities.contains(&ETC_FACILITY), "{facilities:?}");
        }
    }

    /// A scope may sit beneath the home — that is how content is put there on
    /// purpose — and nowhere at or beneath any other facility, where it would
    /// be hidden or would hide what GIWRI built.
    #[test]
    fn a_scope_beneath_the_home_is_accepted_and_beneath_any_other_facility_refused() {
        let scoped = |path: &str| {
            spec().granting(vec![ScopeGrant::new(
                view_path(path),
                PathBuf::from("/host/scope"),
                Writability::Writable,
            )])
        };
        scoped("/home/giwri/.config/x").validate().unwrap();
        for path in ["/proc/x", "/dev/x", "/etc/x", "/tmp/x", "/tmp", "/etc"] {
            assert!(
                refusal(&scoped(path)).contains("which GIWRI creates itself"),
                "{path} is refused"
            );
        }
        for covering in ["/home", "/home/giwri"] {
            assert!(
                refusal(&scoped(covering)).contains("would cover /home/giwri"),
                "{covering} would hide the home"
            );
        }
    }

    /// The generated `/etc` is a fixed template: the Waking's own account,
    /// localhost, DNS after files, and — only with a network grant — the two
    /// approved public resolvers. Nothing in it depends on the host.
    #[test]
    fn the_generated_etc_is_the_fixed_template() {
        let files = |spec: &SandboxSpec| -> Vec<(String, String)> {
            spec.etc_files()
                .into_iter()
                .map(|(name, content)| (name.to_owned(), String::from_utf8(content).unwrap()))
                .collect()
        };
        let account = (
            "passwd".to_owned(),
            format!(
                "giwri:x:{SANDBOX_PAYLOAD_UID}:{SANDBOX_PAYLOAD_GID}:GIWRI Waking:/home/giwri:/bin/sh\n"
            ),
        );
        let group = (
            "group".to_owned(),
            format!("giwri:x:{SANDBOX_PAYLOAD_GID}:\n"),
        );
        let hosts = (
            "hosts".to_owned(),
            "127.0.0.1\tlocalhost\n::1\tlocalhost\n".to_owned(),
        );
        let nsswitch = ("nsswitch.conf".to_owned(), "hosts: files dns\n".to_owned());
        let resolver = (
            "resolv.conf".to_owned(),
            "nameserver 1.1.1.1\nnameserver 8.8.8.8\n".to_owned(),
        );

        assert_eq!(
            files(&spec()),
            [
                group.clone(),
                account.clone(),
                hosts.clone(),
                nsswitch.clone()
            ],
            "without a grant there is no resolver to name"
        );
        let granted = spec().reaching(NetworkAuthority::Granted);
        assert_eq!(
            files(&granted),
            [group.clone(), account.clone(), hosts, nsswitch, resolver]
        );

        let root_identity = spec().identifying_payload_as(PayloadIdentity::Root);
        let root_files = files(&root_identity);
        assert!(root_files.iter().any(|(name, contents)| {
            name == "passwd" && contents.starts_with("root:x:0:0:root:/home/giwri:/bin/sh\n")
        }));
        assert!(
            root_files
                .iter()
                .any(|(name, contents)| name == "group" && contents.starts_with("root:x:0:\n"))
        );
        assert_eq!(
            files(
                &spec()
                    .projecting(vec![whole_tree()])
                    .reaching(NetworkAuthority::Granted)
            ),
            files(&granted),
            "an image is given the same template, in place of its own copies"
        );
        assert_eq!(
            granted.etc_replaced(),
            ["group", "passwd", "hosts", "nsswitch.conf", "resolv.conf"]
        );

        let own = granted.resolving_names_through(NameService::Realization);
        assert_eq!(own.name_service(), NameService::Realization);
        assert_eq!(
            files(&own),
            [group, account],
            "under the realization's own name service GIWRI writes only the account"
        );
        assert_eq!(own.etc_replaced(), ["group", "passwd"]);
        assert_eq!(spec().name_service(), NameService::Generated);
    }

    /// The kernel sandbox names its home facility as `HOME`; the explicitly
    /// unsandboxed path creates no facility and so names nothing.
    #[test]
    fn the_kernel_sandbox_names_its_home_and_the_unsandboxed_path_names_nothing() {
        assert_eq!(
            crate::SandboxKind::LinuxNamespaces.facility_environment(),
            BTreeMap::from([("HOME".to_owned(), HOME_FACILITY.to_owned())])
        );
        assert!(
            crate::SandboxKind::Unsandboxed
                .facility_environment()
                .is_empty()
        );
    }

    /// The read-backs were measured under every default the overlay module
    /// can be given; the omitted mode is the one a host whose default is
    /// already `nofollow` lists.
    #[test]
    fn a_cache_overlay_is_accepted_only_when_its_redirect_mode_can_only_be_nofollow() {
        for accepted in [
            "rw,lowerdir=l,upperdir=u,workdir=w,uuid=on,userxattr",
            "rw,lowerdir=l,upperdir=u,workdir=w,redirect_dir=nofollow,uuid=on,userxattr",
        ] {
            assert_eq!(cache_overlay_refusal(accepted), None, "{accepted}");
        }
        for (refused, why) in [
            ("rw,redirect_dir=nofollow", "did not read back userxattr"),
            ("rw,lowerdir=l", "did not read back userxattr"),
            ("rw,redirect_dir=on,userxattr", "read back redirect_dir=on"),
            (
                "rw,redirect_dir=follow,userxattr",
                "read back redirect_dir=follow",
            ),
            ("rw,metacopy=on,userxattr", "read back metacopy=on"),
            ("rw,index=on,userxattr", "read back index=on"),
        ] {
            let said = cache_overlay_refusal(refused).expect(refused);
            assert_eq!(said, format!("the overlay {why}"));
        }
    }
}
