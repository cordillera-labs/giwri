//! Turning immutable state plus a Summon's binding declarations into one
//! ordinary private directory tree.
//!
//! Assembly is where `docs/storage-and-execution-view-semantics.md` §§5, 7–13
//! stop being prose. It composes declared scopes by specificity, materializes
//! the immutable inputs they inherit, hides inherited content beneath fresh
//! namespaces, applies the write authority each scope grants, and refuses to
//! hand anything onward until all of that has succeeded.
//!
//! # The scope algebra is borrowed, never restated
//!
//! `giwri-grammar`'s [`containment`], [`equal_scope_join`], and [`refines`]
//! already settle how two declared scopes relate, which equal-scope pairs join,
//! and which ancestries are incoherent. This module calls them. It does not
//! re-derive segment-boundary containment, does not re-decide that
//! `read + edit` is one editable scope, and does not keep its own table of
//! invalid refinements — a second copy of that algebra could disagree with the
//! authoring-time diagnosis a user already saw, which is exactly the failure
//! GIWRI's one-canonical-implementation rule exists to prevent.
//!
//! What assembly adds is what only runtime resolution knows: whether each scope
//! actually carries the immutable value its binding kind requires. `read` and
//! `edit` begin from inherited content and must have a resolved source;
//! `create` and `scratch` begin from no content at all and must not.
//!
//! # Nothing partial is ever handed onward
//!
//! §4 requires every declared immutable input to be materialized before user
//! execution may begin, and requires a retrieval failure to be an
//! infrastructure/staging failure rather than an input that merely appears
//! missing to the process. [`assemble`] therefore builds into a directory it
//! creates, and removes that directory on any failure: a caller receives a
//! complete [`ExecutionView`] or a typed rejection, never a half-built tree it
//! could mistake for a runnable one. [`AssemblyError::class`] is the
//! declaration-versus-infrastructure split that classification depends on.
//!
//! # Authority is applied by coverage, once, at the end
//!
//! Every path in the view belongs to exactly one effective scope — the most
//! specific one containing it — or to none at all. A final post-order pass
//! reads that coverage and sets the mode: writable beneath `edit`, `create`,
//! and `scratch`; read-only beneath `read` and beneath the bare structural
//! directories that exist only to hold declared scopes, which no binding
//! granted anything over. §5 asks for read content to be "made non-writable
//! where the backend can enforce that reliably", and permission bits are the
//! portable floor of that; kernel-level enforcement is the sandbox's job, not
//! this layer's.

use crate::exec_records::EnvelopeScope;
use crate::execution_view::{
    Alias, ExecutionView, HarvestRoot, ResolvedCache, ResolvedScope, discard_tree, host_path,
    specificity,
};
use crate::materialization_cache::{CacheError, MaterializationCache};
use giwri_domain::{ContentDigest, TreeEntryKind};
use giwri_grammar::{BindingKind, Containment, ViewPath, containment, equal_scope_join, refines};
use giwri_store::{ContentStore, PhysicalObjectStore, StoreError};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

/// Modes an assembled entry can carry, by whether the covering scope grants
/// write authority and whether the entry is traversable or executable.
const WRITABLE_TRAVERSABLE: u32 = 0o755;
const WRITABLE_PLAIN: u32 = 0o644;
const READ_ONLY_TRAVERSABLE: u32 = 0o555;
const READ_ONLY_PLAIN: u32 = 0o444;

/// The resolved immutable value a scope is materialized from.
///
/// Only `read` and `edit` carry one. A `create` or `scratch` scope begins from
/// a fresh namespace, so for those the absence of a source is the declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MaterializationSource {
    /// A Merkle tree, materialized recursively as ordinary directories, files,
    /// and symlinks.
    Tree(ContentDigest),
    /// One file's content, materialized at the scope's own node.
    File {
        content: ContentDigest,
        executable: bool,
    },
}

/// One declared binding of a Summon's execution view, with its resolved input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundScope {
    pub kind: BindingKind,
    pub path: ViewPath,
    pub source: Option<MaterializationSource>,
}

impl BoundScope {
    /// A scope that begins from `source`.
    #[must_use]
    pub const fn inheriting(
        kind: BindingKind,
        path: ViewPath,
        source: MaterializationSource,
    ) -> Self {
        Self {
            kind,
            path,
            source: Some(source),
        }
    }

    /// A scope that inherits nothing.
    #[must_use]
    pub const fn fresh(kind: BindingKind, path: ViewPath) -> Self {
        Self {
            kind,
            path,
            source: None,
        }
    }
}

/// One declared `cache` binding: which reusable cache, mounted where.
///
/// Kept apart from [`BoundScope`] because a cache is not a scope of the view:
/// its contents are tool-owned state outside the CAS, nothing is materialized
/// into it, and nothing is harvested from it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CacheBinding {
    name: giwri_grammar::CacheName,
    path: ViewPath,
}

impl CacheBinding {
    /// The cache `name`, mounted at `path`.
    #[must_use]
    pub const fn new(name: giwri_grammar::CacheName, path: ViewPath) -> Self {
        Self { name, path }
    }

    #[must_use]
    pub const fn name(&self) -> &giwri_grammar::CacheName {
        &self.name
    }

    #[must_use]
    pub const fn path(&self) -> &ViewPath {
        &self.path
    }
}

/// Everything one Waking's view is assembled from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ViewSpec {
    scopes: Vec<BoundScope>,
    caches: Vec<CacheBinding>,
}

impl ViewSpec {
    #[must_use]
    pub fn new(scopes: impl IntoIterator<Item = BoundScope>) -> Self {
        Self {
            scopes: scopes.into_iter().collect(),
            caches: Vec::new(),
        }
    }

    /// The same view, mounting `caches` over it.
    #[must_use]
    pub fn with_caches(mut self, caches: Vec<CacheBinding>) -> Self {
        self.caches = caches;
        self
    }

    #[must_use]
    pub fn scopes(&self) -> &[BoundScope] {
        &self.scopes
    }

    /// Every declared cache binding, in declaration order.
    #[must_use]
    pub fn caches(&self) -> &[CacheBinding] {
        &self.caches
    }
}

/// Whether a rejection is the author's problem or the engine's.
///
/// The distinction is normative: §4 requires a storage retrieval or
/// materialization failure to be classified as infrastructure/staging, so it
/// can never be mistaken for a declared input the workflow simply did not
/// provide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureClass {
    /// The declarations do not describe an assemblable view.
    Declaration,
    /// The declarations are fine; the engine could not stage them.
    Infrastructure,
}

/// What was wrong with one assembly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssemblyErrorKind {
    /// Two declarations name one scope with no defined composition.
    ContradictoryScopes {
        declared: BindingKind,
        against: BindingKind,
    },
    /// A narrower scope depends on inherited content its ancestor removed.
    IncoherentRefinement {
        broad: BindingKind,
        broad_path: ViewPath,
        narrow: BindingKind,
    },
    /// A scope that begins from inherited content resolved to no value.
    MissingInput(BindingKind),
    /// A scope that begins from a fresh namespace was handed an inherited value
    /// it has nowhere to put.
    UnexpectedInput(BindingKind),
    /// Something already occupies the directory the view would be built in.
    /// Assembly never merges into existing state, because it must be free to
    /// remove everything it created when staging fails.
    OccupiedRoot,
    /// A declared immutable input could not be retrieved or expanded.
    Staging(CacheError),
    /// The operating system refused part of the view's construction.
    Unwritable(String),
    /// The assembled view reaches engine-authoritative storage.
    Aliased(Alias),
    /// A `cache` binding was handed to assembly as a scope. A cache is mounted
    /// over the view, never materialized into it or harvested from it.
    CacheAsScope,
}

impl AssemblyErrorKind {
    /// Whose problem this rejection is.
    #[must_use]
    pub const fn class(&self) -> FailureClass {
        match self {
            Self::ContradictoryScopes { .. }
            | Self::IncoherentRefinement { .. }
            | Self::MissingInput(_)
            | Self::UnexpectedInput(_)
            | Self::CacheAsScope => FailureClass::Declaration,
            Self::OccupiedRoot | Self::Staging(_) | Self::Unwritable(_) | Self::Aliased(_) => {
                FailureClass::Infrastructure
            }
        }
    }
}

impl fmt::Display for AssemblyErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ContradictoryScopes { declared, against } => write!(
                f,
                "'{declared}' and '{against}' both name this scope and have no defined composition"
            ),
            Self::IncoherentRefinement {
                broad,
                broad_path,
                narrow,
            } => write!(
                f,
                "'{narrow}' begins from inherited content that '{broad}' at {broad_path} removed"
            ),
            Self::MissingInput(kind) => write!(
                f,
                "'{kind}' begins from inherited content, but no immutable value resolved here"
            ),
            Self::UnexpectedInput(kind) => write!(
                f,
                "'{kind}' begins from a fresh namespace and cannot inherit an immutable value"
            ),
            Self::OccupiedRoot => {
                f.write_str("an execution view is assembled into a directory of its own")
            }
            Self::Staging(error) => write!(f, "the declared input could not be staged: {error}"),
            Self::Unwritable(message) => {
                write!(f, "could not write the execution view: {message}")
            }
            Self::Aliased(alias) => write!(
                f,
                "the assembled view aliases engine-private storage: {alias}"
            ),
            Self::CacheAsScope => f.write_str(
                "a cache binding is mounted over the view, not assembled into it as a scope",
            ),
        }
    }
}

/// A rejection of one assembly, located at the view path, content identity, or
/// host path that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssemblyError {
    location: String,
    kind: AssemblyErrorKind,
}

impl AssemblyError {
    fn new(location: impl Into<String>, kind: AssemblyErrorKind) -> Self {
        Self {
            location: location.into(),
            kind,
        }
    }

    /// The view path, content identity, or host path that failed.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &AssemblyErrorKind {
        &self.kind
    }

    /// Whose problem this rejection is.
    #[must_use]
    pub const fn class(&self) -> FailureClass {
        self.kind.class()
    }
}

impl fmt::Display for AssemblyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for AssemblyError {}

/// The one translation from an operating-system failure to a located assembly
/// rejection, so every filesystem operation the assembler performs reports the
/// same kind with the same wording.
trait LocatedView<T> {
    fn view_write(self, location: &Path) -> Result<T, AssemblyError>;
}

impl<T> LocatedView<T> for io::Result<T> {
    fn view_write(self, location: &Path) -> Result<T, AssemblyError> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(AssemblyError::new(
                location.display().to_string(),
                AssemblyErrorKind::Unwritable(error.to_string()),
            )),
        }
    }
}

/// The one translation from a failure to produce a declared immutable value
/// into the staging classification §4 requires.
trait Staged<T> {
    fn staged(self, digest: &ContentDigest) -> Result<T, AssemblyError>;
}

impl<T> Staged<T> for Result<T, CacheError> {
    fn staged(self, digest: &ContentDigest) -> Result<T, AssemblyError> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(AssemblyError::new(
                digest.to_string(),
                AssemblyErrorKind::Staging(error),
            )),
        }
    }
}

impl<T> Staged<T> for Result<T, StoreError> {
    fn staged(self, digest: &ContentDigest) -> Result<T, AssemblyError> {
        self.map_err(|error| CacheError::unavailable(digest.to_string(), error))
            .staged(digest)
    }
}

/// Where a scope's initial content comes from, once composition has proved the
/// declaration coherent.
///
/// Carrying the resolved value in the variant — rather than an `Option` beside
/// a kind — is what lets placement be total: there is no state in which an
/// inheriting scope exists without the value it inherits.
#[derive(Debug, Clone)]
enum Origin {
    /// `read` and `edit`: existing immutable content.
    Inherited(MaterializationSource),
    /// `create` and `scratch`: a fresh private namespace.
    Fresh,
}

/// One scope after equal-scope composition, ready to be placed.
#[derive(Debug, Clone)]
struct EffectiveScope {
    path: ViewPath,
    kind: BindingKind,
    origin: Origin,
    host: PathBuf,
}

/// Assembles `spec` into a private execution view rooted at `root`.
///
/// `root` must not already exist: assembly owns everything beneath it,
/// including the authority to remove all of it when staging fails.
///
/// # Errors
///
/// Returns an [`AssemblyError`] whose [`AssemblyError::class`] separates a
/// declaration problem from an infrastructure one. Nothing is left behind on
/// the filesystem in either case.
pub fn assemble<P: PhysicalObjectStore>(
    spec: &ViewSpec,
    store: &ContentStore<P>,
    cache: &MaterializationCache,
    root: &Path,
) -> Result<ExecutionView, AssemblyError> {
    let scopes = compose(spec, root)?;

    if root.exists() {
        return Err(AssemblyError::new(
            root.display().to_string(),
            AssemblyErrorKind::OccupiedRoot,
        ));
    }
    fs::create_dir_all(root).view_write(root)?;

    match build(&scopes, spec.caches(), store, cache, root) {
        Ok(view) => Ok(view),
        Err(error) => {
            // §4: a failed staging never yields a view. Whatever was placed
            // before the failure is removed rather than handed onward.
            drop(discard_tree(root));
            Err(error)
        }
    }
}

/// Everything after the view root exists, so one caller can undo all of it.
fn build<P: PhysicalObjectStore>(
    scopes: &[EffectiveScope],
    caches: &[CacheBinding],
    store: &ContentStore<P>,
    cache: &MaterializationCache,
    root: &Path,
) -> Result<ExecutionView, AssemblyError> {
    for scope in scopes {
        ensure_ancestors(root, &scope.path)?;
        place(scope, store, cache)?;
    }
    // Each cache's mount point: an empty directory, made writable below by
    // the same coverage pass that governs every scope.
    let mut mounted = Vec::with_capacity(caches.len());
    for declared in caches {
        ensure_ancestors(root, declared.path())?;
        let host = host_path(root, declared.path());
        fs::create_dir(&host).view_write(&host)?;
        mounted.push(ResolvedCache::new(
            declared.name().clone(),
            declared.path().clone(),
            host,
        ));
    }

    let resolved: Vec<ResolvedScope> = scopes
        .iter()
        .map(|scope| ResolvedScope::new(scope.path.clone(), scope.kind, scope.host.clone()))
        .collect();

    let staged = ExecutionView::new(root.to_path_buf(), resolved.clone(), Vec::new());
    let aliases = staged.aliases(cache.engine_root()).view_write(root)?;
    if let Some(alias) = aliases.into_iter().next() {
        return Err(AssemblyError::new(
            alias.path().display().to_string(),
            AssemblyErrorKind::Aliased(alias),
        ));
    }

    let coverage: Vec<(PathBuf, BindingKind)> = scopes
        .iter()
        .map(|scope| (scope.host.clone(), scope.kind))
        .chain(
            mounted
                .iter()
                .map(|cache| (cache.host_path().to_path_buf(), BindingKind::Cache)),
        )
        .collect();
    apply_authority(root, &coverage).view_write(root)?;

    Ok(ExecutionView::new(
        root.to_path_buf(),
        resolved.clone(),
        harvest_roots(scopes, &resolved)?,
    )
    .with_caches(mounted))
}

/// Folds equal scopes through the definition layer's join, checks the surviving
/// refinements through its containment relation, resolves each scope's origin,
/// and orders the result from broadest to narrowest.
fn compose(spec: &ViewSpec, root: &Path) -> Result<Vec<EffectiveScope>, AssemblyError> {
    let joined = composed_scopes(spec)?;

    let mut effective = Vec::with_capacity(joined.len());
    for scope in joined {
        let origin = match (scope.kind, scope.source) {
            (BindingKind::Read | BindingKind::Edit, Some(source)) => Origin::Inherited(source),
            (BindingKind::Read | BindingKind::Edit, None) => {
                return Err(AssemblyError::new(
                    scope.path.to_authored(),
                    AssemblyErrorKind::MissingInput(scope.kind),
                ));
            }
            // A cache never reaches here — `composed_scopes` refused it — and
            // were it to, it would be the fresh namespace its mount point is.
            (BindingKind::Create | BindingKind::Scratch | BindingKind::Cache, None) => {
                Origin::Fresh
            }
            (kind, Some(_)) => {
                return Err(AssemblyError::new(
                    scope.path.to_authored(),
                    AssemblyErrorKind::UnexpectedInput(kind),
                ));
            }
        };
        effective.push(EffectiveScope {
            host: host_path(root, &scope.path),
            path: scope.path,
            kind: scope.kind,
            origin,
        });
    }

    effective.sort_by_key(|scope| specificity(&scope.path));
    Ok(effective)
}

/// The composed scopes of `spec`, as the *process-visible* execution envelope
/// states them.
///
/// The one thing an exact-reuse key needs from view composition and the one
/// thing it must not learn from staging: which scopes the payload could see,
/// and under which binding kind. No host path, no origin, no materialization —
/// `docs/storage-and-execution-view-semantics.md` §14 keeps the mechanism out
/// of the envelope, and this is the shape that has none to leak.
///
/// It is the same fold [`assemble`] performs, called rather than copied: two
/// spec orderings that compose to one envelope must produce one key, and a
/// second implementation of the join could reach a different answer than the
/// one the Waking records.
///
/// # Errors
///
/// Returns the same [`AssemblyError`] assembly would: scopes that contradict at
/// one node, or a refinement the containment relation refuses. A contract that
/// cannot compose is a staging failure and decides nothing about reuse.
pub fn composed_envelope_scopes(spec: &ViewSpec) -> Result<Vec<EnvelopeScope>, AssemblyError> {
    let mut composed: Vec<BoundScope> = composed_scopes(spec)?;
    composed.sort_by_key(|scope| specificity(&scope.path));
    Ok(composed
        .into_iter()
        .map(|scope| EnvelopeScope::new(scope.path, scope.kind))
        .collect())
}

/// Folds equal scopes through the definition layer's join and checks the
/// surviving refinements through its containment relation.
///
/// The half of composition that reads only the declaration, extracted so that
/// the envelope and the assembled view are composed by one implementation.
fn composed_scopes(spec: &ViewSpec) -> Result<Vec<BoundScope>, AssemblyError> {
    let mut joined: Vec<BoundScope> = Vec::new();
    for declared in &spec.scopes {
        if declared.kind == BindingKind::Cache {
            return Err(AssemblyError::new(
                declared.path.to_authored(),
                AssemblyErrorKind::CacheAsScope,
            ));
        }
        let Some(existing) = joined
            .iter_mut()
            .find(|scope| scope.path.as_node() == declared.path.as_node())
        else {
            joined.push(declared.clone());
            continue;
        };
        let Some(kind) = equal_scope_join(existing.kind, declared.kind) else {
            return Err(AssemblyError::new(
                declared.path.to_authored(),
                AssemblyErrorKind::ContradictoryScopes {
                    declared: declared.kind,
                    against: existing.kind,
                },
            ));
        };
        existing.kind = kind;
        // §8: the read side identifies the inherited base and the edit side
        // grants mutation authority, so the join keeps whichever declaration
        // actually carried the value.
        existing.source = existing.source.take().or_else(|| declared.source.clone());
    }

    for (index, later) in joined.iter().enumerate() {
        for earlier in &joined[..index] {
            let (broad, narrow) = match containment(&earlier.path, &later.path) {
                Some(Containment::Contains) => (earlier, later),
                Some(Containment::ContainedBy) => (later, earlier),
                // Equal is unreachable here — equal nodes were folded above —
                // and disjoint scopes constrain nothing.
                Some(Containment::Equal) | None => continue,
            };
            if !refines(broad.kind, narrow.kind) {
                return Err(AssemblyError::new(
                    narrow.path.to_authored(),
                    AssemblyErrorKind::IncoherentRefinement {
                        broad: broad.kind,
                        broad_path: broad.path.clone(),
                        narrow: narrow.kind,
                    },
                ));
            }
        }
    }

    Ok(joined)
}

/// Creates the structural directories a scope's node hangs from.
///
/// Derived from the view path rather than from the host path's parent, because
/// the view root is known to exist and every scope node is beneath it by
/// construction: there is no case in which a scope has nowhere to hang, and so
/// no branch here pretending to handle one. These directories are covered by no
/// binding and therefore end up read-only, which is what makes an uncovered
/// path in the view grant nothing.
fn ensure_ancestors(root: &Path, path: &ViewPath) -> Result<(), AssemblyError> {
    let segments: Vec<&str> = path
        .as_node()
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let mut directory = root.to_path_buf();
    for segment in &segments[..segments.len().saturating_sub(1)] {
        directory.push(segment);
    }
    fs::create_dir_all(&directory).view_write(&directory)
}

/// Puts one scope's initial state where it belongs.
fn place<P: PhysicalObjectStore>(
    scope: &EffectiveScope,
    store: &ContentStore<P>,
    cache: &MaterializationCache,
) -> Result<(), AssemblyError> {
    match &scope.origin {
        Origin::Inherited(source) => materialize(source, store, cache, &scope.host),
        // §9 and §10: a fresh namespace hides whatever a broader scope already
        // placed here, so inherited content is removed rather than merged into.
        Origin::Fresh => {
            clear(&scope.host)?;
            fs::create_dir_all(&scope.host).view_write(&scope.host)
        }
    }
}

/// Removes whatever already occupies `host`, whether it is a file, a symlink,
/// or a whole inherited subtree.
fn clear(host: &Path) -> Result<(), AssemblyError> {
    let Ok(metadata) = fs::symlink_metadata(host) else {
        return Ok(());
    };
    if metadata.file_type().is_dir() {
        discard_tree(host).view_write(host)
    } else {
        fs::remove_file(host).view_write(host)
    }
}

fn materialize<P: PhysicalObjectStore>(
    source: &MaterializationSource,
    store: &ContentStore<P>,
    cache: &MaterializationCache,
    host: &Path,
) -> Result<(), AssemblyError> {
    match source {
        MaterializationSource::Tree(digest) => materialize_tree(digest, store, cache, host),
        MaterializationSource::File {
            content,
            executable,
        } => {
            cache.place_file(store, content, host).staged(content)?;
            if *executable {
                set_mode(host, WRITABLE_TRAVERSABLE)?;
            }
            Ok(())
        }
    }
}

fn materialize_tree<P: PhysicalObjectStore>(
    digest: &ContentDigest,
    store: &ContentStore<P>,
    cache: &MaterializationCache,
    directory: &Path,
) -> Result<(), AssemblyError> {
    let record = store.load_tree(digest).staged(digest)?;
    fs::create_dir_all(directory).view_write(directory)?;

    for entry in record.entries() {
        // A tree entry name can never be empty, `.`, `..`, or contain a
        // separator, so this join stays inside the view by construction.
        let host = directory.join(entry.name());
        let child = entry.child();
        match entry.kind() {
            TreeEntryKind::Directory => materialize_tree(child, store, cache, &host)?,
            TreeEntryKind::File => cache.place_file(store, child, &host).staged(child)?,
            TreeEntryKind::ExecutableFile => {
                cache.place_file(store, child, &host).staged(child)?;
                set_mode(&host, WRITABLE_TRAVERSABLE)?;
            }
            // The recorded target bytes are written verbatim. The link is never
            // followed or resolved here, so a dangling or absolute target is a
            // faithful materialization rather than a failure.
            TreeEntryKind::Symlink => {
                let target = cache.content(store, child).staged(child)?;
                std::os::unix::fs::symlink(std::ffi::OsStr::from_bytes(&target), &host)
                    .view_write(&host)?;
            }
        }
    }
    Ok(())
}

fn set_mode(host: &Path, mode: u32) -> Result<(), AssemblyError> {
    fs::set_permissions(host, fs::Permissions::from_mode(mode)).view_write(host)
}

/// Sets every entry's mode from the authority its covering scope grants,
/// children before parents so a read-only directory is never sealed while its
/// own contents still need writing.
fn apply_authority(host: &Path, coverage: &[(PathBuf, BindingKind)]) -> io::Result<()> {
    let metadata = fs::symlink_metadata(host)?;
    let file_type = metadata.file_type();
    // A symlink's own mode is inert on Linux, and chmod would follow the link
    // and rewrite whatever it points at instead.
    if file_type.is_symlink() {
        return Ok(());
    }
    if file_type.is_dir() {
        let mut children = Vec::new();
        for entry in fs::read_dir(host)? {
            children.push(entry?.path());
        }
        for child in children {
            apply_authority(&child, coverage)?;
        }
    }

    // `coverage` is ordered broadest first, so the last matching scope is the
    // most specific one containing this entry.
    let writable = coverage
        .iter()
        .rev()
        .find(|(scope, _)| host.starts_with(scope))
        .is_some_and(|(_, kind)| {
            matches!(
                kind,
                BindingKind::Edit | BindingKind::Create | BindingKind::Scratch | BindingKind::Cache
            )
        });
    let traversable = file_type.is_dir() || metadata.permissions().mode() & 0o100 != 0;
    let mode = match (writable, traversable) {
        (true, true) => WRITABLE_TRAVERSABLE,
        (true, false) => WRITABLE_PLAIN,
        (false, true) => READ_ONLY_TRAVERSABLE,
        (false, false) => READ_ONLY_PLAIN,
    };
    fs::set_permissions(host, fs::Permissions::from_mode(mode))
}

/// Builds a harvest root for every persistence-eligible scope, and for no other
/// kind.
///
/// Each root's boundaries are the host paths of every scope strictly inside it,
/// whatever kind those are. That single rule keeps a nested `scratch` subspace
/// out of the enclosing harvest without the walk ever naming scratch, and
/// simultaneously keeps a nested `read` subpath from being observed as though
/// the Waking had produced it.
fn harvest_roots(
    scopes: &[EffectiveScope],
    resolved: &[ResolvedScope],
) -> Result<Vec<HarvestRoot>, AssemblyError> {
    let mut roots = Vec::new();
    for (index, scope) in scopes.iter().enumerate() {
        if !matches!(scope.kind, BindingKind::Edit | BindingKind::Create) {
            continue;
        }
        let boundaries: Vec<PathBuf> = scopes
            .iter()
            .filter(|candidate| {
                containment(&scope.path, &candidate.path) == Some(Containment::Contains)
            })
            .map(|candidate| candidate.host.clone())
            .collect();

        let provisional =
            HarvestRoot::new(resolved[index].clone(), boundaries.clone(), BTreeMap::new());
        let base = provisional.observe().view_write(&scope.host)?;
        roots.push(HarvestRoot::new(resolved[index].clone(), boundaries, base));
    }
    Ok(roots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materialization_cache::CopyMechanism;
    use giwri_domain::{DigestDomain, TreeEntry, TreeRecord};
    use giwri_store::AssumedDurable;
    use giwri_store::{MemoryObjectStore, Preserved, StoreErrorKind};

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    fn store() -> Store {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    fn path(value: &str) -> ViewPath {
        ViewPath::new(value).unwrap()
    }

    fn file(store: &Store, content: &[u8]) -> Preserved {
        store.preserve(DigestDomain::FileContent, content).unwrap()
    }

    /// `/app` as a small but complete tree: a plain file, an executable, a
    /// symlink, and a nested directory.
    fn app_tree(store: &Store) -> ContentDigest {
        let main = file(store, b"fn main() {}\n");
        let nested =
            TreeRecord::new([
                TreeEntry::new("main.rs", TreeEntryKind::File, main.digest()).unwrap(),
            ])
            .unwrap();
        let nested_preserved = store.preserve_tree(&nested, &[main]).unwrap();

        let readme = file(store, b"readme\n");
        let script = file(store, b"#!/bin/sh\nexit 0\n");
        let link_target = file(store, b"README.md");
        let root = TreeRecord::new([
            TreeEntry::new("README.md", TreeEntryKind::File, readme.digest()).unwrap(),
            TreeEntry::symlink("link", b"README.md").unwrap(),
            TreeEntry::new("run.sh", TreeEntryKind::ExecutableFile, script.digest()).unwrap(),
            TreeEntry::new("src", TreeEntryKind::Directory, nested_preserved.digest()).unwrap(),
        ])
        .unwrap();
        store
            .preserve_tree(&root, &[readme, script, link_target, nested_preserved])
            .unwrap()
            .digest()
    }

    fn nested_of(store: &Store, tree: ContentDigest) -> ContentDigest {
        *store
            .load_tree(&tree)
            .unwrap()
            .lookup("src")
            .unwrap()
            .child()
    }

    struct Fixture {
        _project: crate::execution_view::Scratch,
        _views: crate::execution_view::Scratch,
        cache: MaterializationCache,
        root: PathBuf,
    }

    fn fixture(mechanism: CopyMechanism) -> Fixture {
        let project = crate::execution_view::Scratch::new();
        let views = crate::execution_view::Scratch::new();
        let cache = MaterializationCache::with_mechanism(project.path(), mechanism);
        let root = views.path().join("w0");
        Fixture {
            _project: project,
            _views: views,
            cache,
            root,
        }
    }

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
    }

    /// A canonical re-walk of an assembled view, independent of the scopes that
    /// produced it, so two views can be compared for observable identity.
    fn walk_identity(directory: &Path) -> String {
        use std::fmt::Write as _;

        let mut entries: Vec<PathBuf> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        entries.sort();
        let mut rendered = String::new();
        for entry in entries {
            let name = entry.file_name().unwrap().to_str().unwrap().to_owned();
            let metadata = fs::symlink_metadata(&entry).unwrap();
            let file_type = metadata.file_type();
            if file_type.is_symlink() {
                writeln!(
                    rendered,
                    "symlink {name} -> {}",
                    fs::read_link(&entry).unwrap().display()
                )
                .unwrap();
            } else if file_type.is_dir() {
                writeln!(rendered, "dir {name} {:o}", mode(&entry)).unwrap();
                for line in walk_identity(&entry).lines() {
                    writeln!(rendered, "  {line}").unwrap();
                }
            } else {
                writeln!(
                    rendered,
                    "file {name} {:o} {}",
                    mode(&entry),
                    ContentDigest::compute(DigestDomain::FileContent, &fs::read(&entry).unwrap())
                )
                .unwrap();
            }
        }
        rendered
    }

    // ---- §17 case 9 and 15: the physical mechanism is not semantic ----

    #[test]
    fn cloning_and_copying_assemble_indistinguishable_views() {
        let store = store();
        let tree = app_tree(&store);
        let spec = ViewSpec::new([BoundScope::inheriting(
            BindingKind::Read,
            path("/app/"),
            MaterializationSource::Tree(tree),
        )]);

        let mut identities = Vec::new();
        for mechanism in [CopyMechanism::Cloning, CopyMechanism::Copying] {
            let fixture = fixture(mechanism);
            let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
            identities.push(walk_identity(view.root()));
            view.discard().unwrap();
        }

        assert_eq!(identities[0], identities[1]);
        let rendered = &identities[0];
        assert!(
            rendered.contains("symlink link -> README.md")
                && rendered.contains("dir src 555")
                && rendered.contains("file run.sh 555"),
            "the fixture must actually exercise every entry kind: {rendered}"
        );
    }

    // ---- §17 case 8: staging failure prevents execution ----

    #[test]
    fn an_unretrievable_input_is_an_infrastructure_failure_leaving_no_view() {
        let store = store();
        let never = ContentDigest::compute(DigestDomain::Tree, b"never preserved");
        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([BoundScope::inheriting(
            BindingKind::Read,
            path("/app/"),
            MaterializationSource::Tree(never),
        )]);

        let error = assemble(&spec, &store, &fixture.cache, &fixture.root)
            .expect_err("the declared input cannot be retrieved");
        assert_eq!(error.class(), FailureClass::Infrastructure);
        assert!(matches!(error.kind(), AssemblyErrorKind::Staging(_)));
        assert_eq!(error.location(), never.to_string());
        assert!(
            !fixture.root.exists(),
            "a failed staging never leaves a partially assembled view behind"
        );
    }

    /// A tree whose second leaf was never preserved fails after the first one
    /// already landed. Nothing survives that either.
    #[test]
    fn a_partially_materializable_tree_leaves_nothing_behind() {
        let store = store();
        let present = file(&store, b"present\n");
        let absent = ContentDigest::compute(DigestDomain::FileContent, b"never preserved");
        let record = TreeRecord::new([
            TreeEntry::new("a-present.txt", TreeEntryKind::File, present.digest()).unwrap(),
            TreeEntry::new("b-absent.txt", TreeEntryKind::File, absent).unwrap(),
        ])
        .unwrap();
        // Preserved directly: `preserve_tree` refuses to build this by design.
        let forged = store
            .preserve(DigestDomain::Tree, &record.encode())
            .unwrap();

        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([BoundScope::inheriting(
            BindingKind::Read,
            path("/app"),
            MaterializationSource::Tree(forged.digest()),
        )]);

        let error = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap_err();
        assert_eq!(error.class(), FailureClass::Infrastructure);
        assert_eq!(error.location(), absent.to_string());
        assert!(!fixture.root.exists());
    }

    // ---- §17 case 10: read /app/ + edit /app/src/ ----

    #[test]
    fn a_narrow_edit_is_writable_while_the_broader_read_is_not() {
        let store = store();
        let tree = app_tree(&store);
        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Read,
                path("/app/"),
                MaterializationSource::Tree(tree),
            ),
            BoundScope::inheriting(
                BindingKind::Edit,
                path("/app/src/"),
                MaterializationSource::Tree(nested_of(&store, tree)),
            ),
        ]);

        let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
        let app = view.host_path(&path("/app"));

        // Creation is permitted under the edit scope.
        fs::write(app.join("src").join("new.rs"), b"// new\n")
            .expect("the edit scope grants creation beneath it");
        assert_eq!(mode(&app.join("src")), WRITABLE_TRAVERSABLE);
        assert_eq!(mode(&app.join("src").join("main.rs")), WRITABLE_PLAIN);

        // Everything the read scope covers is non-writable, including the
        // directory itself, so nothing may be created beside it either.
        assert_eq!(mode(&app), READ_ONLY_TRAVERSABLE);
        assert_eq!(mode(&app.join("README.md")), READ_ONLY_PLAIN);
        assert_eq!(
            mode(&app.join("run.sh")),
            READ_ONLY_TRAVERSABLE,
            "the recorded owner-execute bit survives the read-only pass"
        );
        assert!(
            fs::write(app.join("elsewhere.txt"), b"x").is_err(),
            "the read scope refuses creation"
        );
        assert!(
            fs::OpenOptions::new()
                .write(true)
                .open(app.join("README.md"))
                .is_err(),
            "the read scope refuses modification"
        );

        view.discard().unwrap();
    }

    // ---- §17 case 11: equal-scope read + edit ----

    #[test]
    fn an_equal_scope_read_and_edit_compose_to_one_writable_scope() {
        let store = store();
        let tree = app_tree(&store);
        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Read,
                path("/app/"),
                MaterializationSource::Tree(tree),
            ),
            BoundScope::fresh(BindingKind::Edit, path("/app")),
        ]);

        let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
        assert_eq!(
            view.scopes().len(),
            1,
            "two declarations, one effective scope"
        );
        assert_eq!(view.scopes()[0].kind(), BindingKind::Edit);

        let app = view.host_path(&path("/app"));
        assert_eq!(mode(&app), WRITABLE_TRAVERSABLE);
        assert_eq!(fs::read(app.join("README.md")).unwrap(), b"readme\n");
        fs::write(app.join("anywhere.txt"), b"x")
            .expect("creation is permitted anywhere beneath the joined scope");
        fs::write(app.join("src").join("main.rs"), b"changed\n")
            .expect("modification of inherited content is permitted");

        view.discard().unwrap();
    }

    /// §8 calls the join algebraic rather than a precedence rule, so which
    /// declaration happens to carry the inherited value cannot matter.
    #[test]
    fn the_equal_scope_join_does_not_depend_on_declaration_order() {
        let store = store();
        let tree = app_tree(&store);
        let read = BoundScope::inheriting(
            BindingKind::Read,
            path("/app/"),
            MaterializationSource::Tree(tree),
        );
        let edit = BoundScope::fresh(BindingKind::Edit, path("/app"));

        let mut identities = Vec::new();
        for spec in [
            ViewSpec::new([read.clone(), edit.clone()]),
            ViewSpec::new([edit, read]),
        ] {
            let fixture = fixture(CopyMechanism::Cloning);
            let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
            assert_eq!(view.scopes().len(), 1);
            assert_eq!(view.scopes()[0].kind(), BindingKind::Edit);
            identities.push(walk_identity(view.root()));
            view.discard().unwrap();
        }
        assert_eq!(identities[0], identities[1]);
    }

    // ---- §17 case 12: create begins fresh ----

    #[test]
    fn a_create_scope_begins_fresh_over_inherited_content() {
        let store = store();
        let tree = app_tree(&store);
        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Read,
                path("/app/"),
                MaterializationSource::Tree(tree),
            ),
            BoundScope::fresh(BindingKind::Create, path("/app/src/")),
        ]);

        let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
        let src = view.host_path(&path("/app/src"));

        assert!(src.is_dir());
        assert_eq!(
            fs::read_dir(&src).unwrap().count(),
            0,
            "the fresh namespace hides the inherited main.rs entirely"
        );
        assert_eq!(mode(&src), WRITABLE_TRAVERSABLE);
        assert!(
            view.host_path(&path("/app/README.md")).is_file(),
            "the surrounding read scope is untouched"
        );

        view.discard().unwrap();
    }

    /// The inherited node at a `create` path can also be a file or a symlink
    /// rather than a directory; a fresh namespace still replaces it.
    #[test]
    fn a_create_scope_replaces_inherited_leaves() {
        let store = store();
        let tree = app_tree(&store);
        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Read,
                path("/app/"),
                MaterializationSource::Tree(tree),
            ),
            BoundScope::fresh(BindingKind::Create, path("/app/README.md")),
            BoundScope::fresh(BindingKind::Create, path("/app/link")),
        ]);

        let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
        assert!(view.host_path(&path("/app/README.md")).is_dir());
        assert!(view.host_path(&path("/app/link")).is_dir());
        view.discard().unwrap();
    }

    // ---- §17 case 13: scratch is never a candidate ----

    #[test]
    fn scratch_is_absent_from_the_harvest_structure_entirely() {
        let store = store();
        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([
            BoundScope::fresh(BindingKind::Create, path("/work/")),
            BoundScope::fresh(BindingKind::Scratch, path("/work/tmp/")),
            BoundScope::fresh(BindingKind::Scratch, path("/elsewhere/")),
        ]);

        let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
        fs::write(view.host_path(&path("/work")).join("kept.txt"), b"kept").unwrap();
        fs::write(
            view.host_path(&path("/work/tmp")).join("disposable.txt"),
            b"disposable",
        )
        .unwrap();
        fs::write(
            view.host_path(&path("/elsewhere")).join("also.txt"),
            b"also",
        )
        .unwrap();

        let roots: Vec<&str> = view
            .harvest_roots()
            .iter()
            .map(|root| root.scope().view_path().as_node())
            .collect();
        assert_eq!(roots, ["/work"], "no scratch scope has a harvest root");

        let observed = view.harvest_roots()[0].observe().unwrap();
        assert_eq!(
            observed.keys().map(String::as_str).collect::<Vec<_>>(),
            ["kept.txt"],
            "the nested scratch subspace is not reachable from the enclosing root"
        );

        view.discard().unwrap();
    }

    // ---- §17 case 14: invalid overlaps, slash-insensitively ----

    #[test]
    fn an_incoherent_refinement_is_rejected_however_the_scopes_are_spelled() {
        let store = store();
        let tree = app_tree(&store);

        for (broad, narrow) in [
            ("/app/src/", "/app/src/cli"),
            ("/app/src", "/app/src/cli/"),
            ("/app/src/", "/app/src/cli/"),
        ] {
            let fixture = fixture(CopyMechanism::Cloning);
            let spec = ViewSpec::new([
                BoundScope::fresh(BindingKind::Create, path(broad)),
                BoundScope::inheriting(
                    BindingKind::Edit,
                    path(narrow),
                    MaterializationSource::Tree(tree),
                ),
            ]);

            let error = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap_err();
            assert_eq!(error.class(), FailureClass::Declaration);
            assert_eq!(error.location(), narrow);
            assert!(matches!(
                error.kind(),
                AssemblyErrorKind::IncoherentRefinement {
                    broad: BindingKind::Create,
                    narrow: BindingKind::Edit,
                    ..
                }
            ));
            assert!(
                !fixture.root.exists(),
                "a rejected declaration never creates a view directory"
            );
        }
    }

    /// The envelope's scopes are composed from the declaration alone, through
    /// the same fold assembly performs — so two spec orderings that compose to
    /// one view state one envelope, and a contract that cannot compose refuses
    /// here exactly as it would there.
    #[test]
    fn the_envelope_composes_from_the_declaration_without_staging_anything() {
        let store = store();
        let tree = app_tree(&store);

        let one = ViewSpec::new([
            BoundScope::fresh(BindingKind::Create, path("/dist")),
            BoundScope::inheriting(
                BindingKind::Read,
                path("/app"),
                MaterializationSource::Tree(tree),
            ),
        ]);
        let other = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Read,
                path("/app"),
                MaterializationSource::Tree(tree),
            ),
            BoundScope::fresh(BindingKind::Create, path("/dist")),
        ]);
        let composed = composed_envelope_scopes(&one).expect("the declaration composes");
        assert_eq!(
            composed,
            composed_envelope_scopes(&other).expect("and so does the other ordering"),
            "two orderings that compose to one view state one envelope"
        );
        assert_eq!(
            composed
                .iter()
                .map(|scope| (scope.path().as_node(), scope.kind()))
                .collect::<Vec<_>>(),
            [("/app", BindingKind::Read), ("/dist", BindingKind::Create)],
        );

        // Equal nodes fold through the definition layer's own join before the
        // envelope sees them, so two declarations at one node reach the
        // envelope as the one scope the payload actually received.
        assert_eq!(
            composed_envelope_scopes(&ViewSpec::new([
                BoundScope::inheriting(
                    BindingKind::Read,
                    path("/app"),
                    MaterializationSource::Tree(tree),
                ),
                BoundScope::inheriting(
                    BindingKind::Edit,
                    path("/app"),
                    MaterializationSource::Tree(tree),
                ),
            ]))
            .expect("read and edit at one node join"),
            [EnvelopeScope::new(path("/app"), BindingKind::Edit)],
        );

        let contradictory = composed_envelope_scopes(&ViewSpec::new([
            BoundScope::fresh(BindingKind::Create, path("/dist")),
            BoundScope::fresh(BindingKind::Scratch, path("/dist")),
        ]))
        .expect_err("two kinds at one node are not one contract");
        assert!(matches!(
            contradictory.kind(),
            AssemblyErrorKind::ContradictoryScopes { .. }
        ));

        let incoherent = composed_envelope_scopes(&ViewSpec::new([
            BoundScope::fresh(BindingKind::Scratch, path("/app/src")),
            BoundScope::inheriting(
                BindingKind::Edit,
                path("/app/src/cli"),
                MaterializationSource::Tree(tree),
            ),
        ]))
        .expect_err("a refinement the containment relation refuses");
        assert!(matches!(
            incoherent.kind(),
            AssemblyErrorKind::IncoherentRefinement { .. }
        ));
        assert_eq!(incoherent.class(), FailureClass::Declaration);
    }

    #[test]
    fn declaration_order_does_not_change_the_refinement_diagnosis() {
        let store = store();
        let tree = app_tree(&store);
        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Edit,
                path("/app/src/cli"),
                MaterializationSource::Tree(tree),
            ),
            BoundScope::fresh(BindingKind::Scratch, path("/app/src")),
        ]);

        let error = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap_err();
        assert_eq!(error.location(), "/app/src/cli");
        assert!(matches!(
            error.kind(),
            AssemblyErrorKind::IncoherentRefinement {
                broad: BindingKind::Scratch,
                narrow: BindingKind::Edit,
                ..
            }
        ));
        assert!(
            error
                .to_string()
                .contains("begins from inherited content that 'scratch' at /app/src removed")
        );
    }

    #[test]
    fn contradictory_equal_scopes_are_rejected_however_they_are_spelled() {
        let store = store();
        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([
            BoundScope::fresh(BindingKind::Create, path("/app/src/")),
            BoundScope::fresh(BindingKind::Scratch, path("/app/src")),
        ]);

        let error = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap_err();
        assert_eq!(error.class(), FailureClass::Declaration);
        assert_eq!(error.location(), "/app/src");
        assert_eq!(
            error.kind(),
            &AssemblyErrorKind::ContradictoryScopes {
                declared: BindingKind::Scratch,
                against: BindingKind::Create,
            }
        );
    }

    // ---- valid refinements the algebra admits ----

    #[test]
    fn every_settled_refinement_assembles() {
        let store = store();
        let tree = app_tree(&store);
        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Read,
                path("/app/"),
                MaterializationSource::Tree(tree),
            ),
            BoundScope::inheriting(
                BindingKind::Edit,
                path("/app/src"),
                MaterializationSource::Tree(nested_of(&store, tree)),
            ),
            BoundScope::fresh(BindingKind::Create, path("/app/src/generated")),
            BoundScope::fresh(BindingKind::Scratch, path("/app/src/generated/tmp")),
            BoundScope::fresh(BindingKind::Scratch, path("/detached")),
        ]);

        let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
        let nodes: Vec<&str> = view
            .scopes()
            .iter()
            .map(|scope| scope.view_path().as_node())
            .collect();
        assert_eq!(
            nodes,
            [
                "/app",
                "/detached",
                "/app/src",
                "/app/src/generated",
                "/app/src/generated/tmp"
            ],
            "scopes are ordered broadest first so a narrower one can hide what a broader one placed"
        );

        let roots: Vec<&str> = view
            .harvest_roots()
            .iter()
            .map(|root| root.scope().view_path().as_node())
            .collect();
        assert_eq!(roots, ["/app/src", "/app/src/generated"]);
        assert_eq!(
            view.harvest_roots()[0]
                .base()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["main.rs"],
            "the edit base stops at the nested create boundary"
        );

        view.discard().unwrap();
    }

    // ---- source-requirement checks, which only runtime resolution knows ----

    #[test]
    fn an_inheriting_scope_without_a_resolved_value_is_a_declaration_failure() {
        let store = store();
        for kind in [BindingKind::Read, BindingKind::Edit] {
            let fixture = fixture(CopyMechanism::Cloning);
            let spec = ViewSpec::new([BoundScope::fresh(kind, path("/app/"))]);
            let error = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap_err();
            assert_eq!(error.class(), FailureClass::Declaration);
            assert_eq!(error.kind(), &AssemblyErrorKind::MissingInput(kind));
            assert_eq!(error.location(), "/app/");
        }
    }

    #[test]
    fn a_fresh_scope_handed_a_value_is_a_declaration_failure() {
        let store = store();
        let tree = app_tree(&store);
        for kind in [BindingKind::Create, BindingKind::Scratch] {
            let fixture = fixture(CopyMechanism::Cloning);
            let spec = ViewSpec::new([BoundScope::inheriting(
                kind,
                path("/app"),
                MaterializationSource::Tree(tree),
            )]);
            let error = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap_err();
            assert_eq!(error.class(), FailureClass::Declaration);
            assert_eq!(error.kind(), &AssemblyErrorKind::UnexpectedInput(kind));
        }
    }

    // ---- cache mount points ----

    fn cache_binding(name: &str, at: &str) -> CacheBinding {
        CacheBinding::new(giwri_grammar::CacheName::new(name).unwrap(), path(at))
    }

    /// A cache is not a scope: nothing is materialized into it and nothing is
    /// harvested from it. Assembly only makes its mount point — an empty
    /// writable directory, even beneath a read-only structural parent — which
    /// is also the empty, unpublished cache a Waking gets when no overlay can
    /// be mounted there.
    #[test]
    fn a_cache_binding_gets_an_empty_writable_mount_point_and_no_scope() {
        let store = store();
        let tree = app_tree(&store);
        let fixture = fixture(CopyMechanism::Copying);
        let spec = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Read,
                path("/app/src"),
                MaterializationSource::Tree(tree),
            ),
            BoundScope::fresh(BindingKind::Create, path("/out")),
        ])
        .with_caches(vec![cache_binding("cargo", "/app/cache")]);
        assert_eq!(spec.caches().len(), 1);
        let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();

        let caches = view.caches();
        assert_eq!(caches.len(), 1);
        assert_eq!(caches[0].name().as_str(), "cargo");
        assert_eq!(caches[0].view_path(), &path("/app/cache"));
        assert_eq!(caches[0].host_path(), fixture.root.join("app/cache"));
        assert!(
            fs::read_dir(caches[0].host_path())
                .unwrap()
                .next()
                .is_none()
        );
        assert_eq!(mode(caches[0].host_path()), WRITABLE_TRAVERSABLE);
        assert_eq!(mode(&fixture.root.join("app")), READ_ONLY_TRAVERSABLE);
        assert!(
            view.scopes()
                .iter()
                .all(|scope| scope.view_path() != &path("/app/cache")),
            "a cache is not a scope of the view"
        );
        assert!(
            view.harvest_roots()
                .iter()
                .all(|root| !format!("{root:?}").contains("cache")),
            "nothing is harvested out of a cache"
        );
    }

    /// A cache handed to assembly as a scope is refused: its contents are not
    /// an immutable value and its writes are never harvested, so it has no
    /// meaning as one.
    #[test]
    fn a_cache_declared_as_a_scope_is_a_declaration_failure() {
        let store = store();
        let fixture = fixture(CopyMechanism::Copying);
        let spec = ViewSpec::new([BoundScope::fresh(BindingKind::Cache, path("/c"))]);
        let error = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap_err();
        assert_eq!(error.class(), FailureClass::Declaration);
        assert_eq!(error.kind(), &AssemblyErrorKind::CacheAsScope);
        assert!(error.to_string().contains("cache"), "{error}");
        assert_eq!(
            composed_envelope_scopes(&spec).unwrap_err().kind(),
            &AssemblyErrorKind::CacheAsScope
        );
    }

    // ---- file-valued scopes ----

    #[test]
    fn a_file_valued_scope_materializes_one_file_with_its_recorded_execute_bit() {
        let store = store();
        let plain = file(&store, b"{}\n");
        let script = file(&store, b"#!/bin/sh\n");
        let fixture = fixture(CopyMechanism::Copying);
        let spec = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Read,
                path("/config.json"),
                MaterializationSource::File {
                    content: plain.digest(),
                    executable: false,
                },
            ),
            BoundScope::inheriting(
                BindingKind::Edit,
                path("/bin/run.sh"),
                MaterializationSource::File {
                    content: script.digest(),
                    executable: true,
                },
            ),
        ]);

        let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
        assert_eq!(
            fs::read(view.host_path(&path("/config.json"))).unwrap(),
            b"{}\n"
        );
        assert_eq!(
            mode(&view.host_path(&path("/config.json"))),
            READ_ONLY_PLAIN
        );
        assert_eq!(
            mode(&view.host_path(&path("/bin/run.sh"))),
            WRITABLE_TRAVERSABLE,
            "an edit scope keeps the execute bit and gains write authority"
        );
        assert_eq!(
            mode(&view.host_path(&path("/bin"))),
            READ_ONLY_TRAVERSABLE,
            "the structural parent grants nothing, because no binding covered it"
        );
        assert_eq!(mode(view.root()), READ_ONLY_TRAVERSABLE);

        view.discard().unwrap();
    }

    /// The root itself may be a scope, in which case nothing structural is left
    /// uncovered.
    #[test]
    fn the_view_root_can_itself_be_a_scope() {
        let store = store();
        let tree = app_tree(&store);
        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([BoundScope::inheriting(
            BindingKind::Edit,
            path("/"),
            MaterializationSource::Tree(tree),
        )]);

        let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
        assert_eq!(view.scopes()[0].host_path(), view.root());
        assert_eq!(mode(view.root()), WRITABLE_TRAVERSABLE);
        assert_eq!(view.harvest_roots().len(), 1);
        assert_eq!(
            view.harvest_roots()[0]
                .base()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["README.md", "link", "run.sh", "src", "src/main.rs"],
            "the base is the whole materialized tree"
        );

        view.discard().unwrap();
    }

    // ---- the no-alias invariant, enforced rather than only tested ----

    #[test]
    fn an_assembled_view_never_aliases_engine_private_storage() {
        let store = store();
        let tree = app_tree(&store);
        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([BoundScope::inheriting(
            BindingKind::Read,
            path("/app"),
            MaterializationSource::Tree(tree),
        )]);

        let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
        assert!(
            fixture.cache.root().is_dir(),
            "the cache really did expand the values, so the absence of aliases is meaningful"
        );
        assert_eq!(
            view.aliases(fixture.cache.engine_root()).unwrap(),
            Vec::new()
        );

        view.discard().unwrap();
    }

    /// The enforcement is real: a tree whose recorded symlink target points at
    /// engine-private storage is refused, and leaves nothing behind.
    #[test]
    fn a_view_that_would_alias_engine_storage_is_refused() {
        let store = store();
        let project = crate::execution_view::Scratch::new();
        let views = crate::execution_view::Scratch::new();
        let cache = MaterializationCache::under(project.path());
        let objects = cache.engine_root().join("store").join("objects");
        fs::create_dir_all(&objects).unwrap();
        let target = objects.join("value");
        fs::write(&target, b"authoritative").unwrap();

        let link_target = file(&store, target.as_os_str().as_bytes());
        let record =
            TreeRecord::new([TreeEntry::symlink("escape", target.as_os_str().as_bytes()).unwrap()])
                .unwrap();
        let preserved = store.preserve_tree(&record, &[link_target]).unwrap();

        let root = views.path().join("w0");
        let spec = ViewSpec::new([BoundScope::inheriting(
            BindingKind::Read,
            path("/app"),
            MaterializationSource::Tree(preserved.digest()),
        )]);

        let error = assemble(&spec, &store, &cache, &root).unwrap_err();
        assert_eq!(error.class(), FailureClass::Infrastructure);
        assert!(matches!(error.kind(), AssemblyErrorKind::Aliased(_)));
        assert!(
            error
                .to_string()
                .contains("the assembled view aliases engine-private storage")
        );
        assert!(!root.exists());
    }

    // ---- symlink fidelity ----

    #[test]
    fn symlinks_materialize_verbatim_and_are_never_followed() {
        let store = store();
        let relative = file(&store, b"README.md");
        let dangling = file(&store, b"../nowhere/at/all");
        let absolute = file(&store, b"/etc/hostname");
        let readme = file(&store, b"readme\n");
        let record = TreeRecord::new([
            TreeEntry::new("README.md", TreeEntryKind::File, readme.digest()).unwrap(),
            TreeEntry::symlink("absolute", b"/etc/hostname").unwrap(),
            TreeEntry::symlink("dangling", b"../nowhere/at/all").unwrap(),
            TreeEntry::symlink("relative", b"README.md").unwrap(),
        ])
        .unwrap();
        let preserved = store
            .preserve_tree(&record, &[readme, relative, dangling, absolute])
            .unwrap();

        let fixture = fixture(CopyMechanism::Cloning);
        let spec = ViewSpec::new([BoundScope::inheriting(
            BindingKind::Read,
            path("/app"),
            MaterializationSource::Tree(preserved.digest()),
        )]);
        let view = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap();
        let app = view.host_path(&path("/app"));

        for (name, target) in [
            ("relative", "README.md"),
            ("dangling", "../nowhere/at/all"),
            ("absolute", "/etc/hostname"),
        ] {
            let link = app.join(name);
            assert!(
                fs::symlink_metadata(&link)
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
            assert_eq!(fs::read_link(&link).unwrap().to_str().unwrap(), target);
        }
        assert!(
            !app.join("nowhere").exists(),
            "a dangling target is never created to make the link resolve"
        );

        view.discard().unwrap();
    }

    // ---- failure shapes of the assembly itself ----

    #[test]
    fn an_occupied_root_is_refused_rather_than_merged_into() {
        let store = store();
        let fixture = fixture(CopyMechanism::Cloning);
        fs::create_dir_all(&fixture.root).unwrap();
        fs::write(fixture.root.join("existing"), b"someone else's").unwrap();

        let spec = ViewSpec::new([BoundScope::fresh(BindingKind::Create, path("/out"))]);
        let error = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap_err();
        assert_eq!(error.class(), FailureClass::Infrastructure);
        assert_eq!(error.kind(), &AssemblyErrorKind::OccupiedRoot);
        assert_eq!(
            fs::read(fixture.root.join("existing")).unwrap(),
            b"someone else's",
            "the refusal leaves the occupant untouched"
        );
    }

    #[test]
    fn a_refused_view_write_is_an_infrastructure_failure() {
        let store = store();
        let fixture = fixture(CopyMechanism::Cloning);
        let parent = fixture.root.parent().unwrap().to_path_buf();
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).unwrap();

        let spec = ViewSpec::new([BoundScope::fresh(BindingKind::Create, path("/out"))]);
        let error = assemble(&spec, &store, &fixture.cache, &fixture.root).unwrap_err();
        assert_eq!(error.class(), FailureClass::Infrastructure);
        assert!(matches!(error.kind(), AssemblyErrorKind::Unwritable(_)));
        assert!(
            error
                .to_string()
                .contains("could not write the execution view")
        );

        fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn assembly_error_kinds_render_stable_messages() {
        let cases = [
            (
                AssemblyErrorKind::ContradictoryScopes {
                    declared: BindingKind::Scratch,
                    against: BindingKind::Create,
                },
                "'scratch' and 'create' both name this scope and have no defined composition",
            ),
            (
                AssemblyErrorKind::IncoherentRefinement {
                    broad: BindingKind::Create,
                    broad_path: path("/app/src/"),
                    narrow: BindingKind::Edit,
                },
                "'edit' begins from inherited content that 'create' at /app/src/ removed",
            ),
            (
                AssemblyErrorKind::MissingInput(BindingKind::Read),
                "'read' begins from inherited content, but no immutable value resolved here",
            ),
            (
                AssemblyErrorKind::UnexpectedInput(BindingKind::Scratch),
                "'scratch' begins from a fresh namespace and cannot inherit an immutable value",
            ),
            (
                AssemblyErrorKind::OccupiedRoot,
                "an execution view is assembled into a directory of its own",
            ),
            (
                AssemblyErrorKind::Unwritable("read-only".to_owned()),
                "could not write the execution view: read-only",
            ),
        ];
        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
            assert_ne!(format!("{kind:?}"), "");
        }

        let staging = AssemblyError::new(
            "file-content:b3:00",
            AssemblyErrorKind::Staging(CacheError::unavailable(
                "file-content:b3:00",
                StoreError::new("here", StoreErrorKind::MissingContent),
            )),
        );
        assert!(
            staging
                .to_string()
                .starts_with("file-content:b3:00: the declared input could not be staged:")
        );
        assert_eq!(staging.clone(), staging);
        assert!(format!("{staging:?}").contains("Staging"));
    }

    #[test]
    fn a_specification_reports_what_it_declares() {
        let scope = BoundScope::fresh(BindingKind::Create, path("/out"));
        let spec = ViewSpec::new([scope.clone()]);
        assert_eq!(spec.scopes(), &[scope]);
        assert_eq!(ViewSpec::default().scopes(), &[]);
        assert_eq!(spec.clone(), spec);
        assert!(format!("{spec:?}").contains("Create"));
        assert_eq!(
            AssemblyErrorKind::MissingInput(BindingKind::Read).class(),
            FailureClass::Declaration
        );
        let source = MaterializationSource::File {
            content: ContentDigest::compute(DigestDomain::FileContent, b"x"),
            executable: true,
        };
        assert_eq!(source.clone(), source);
        assert!(format!("{source:?}").contains("executable"));
        assert_eq!(
            format!("{:?}", FailureClass::Infrastructure),
            "Infrastructure"
        );
    }
}
