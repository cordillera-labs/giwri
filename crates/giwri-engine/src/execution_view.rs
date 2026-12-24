//! The assembled private directory tree one Waking sees, and the structure
//! that decides what may later be observed from it.
//!
//! An execution view is deliberately ordinary. It is a directory of real files,
//! real directories, and real symlinks; nothing in it is a projection, a
//! placeholder, or a window onto engine-authoritative storage. That is the
//! whole content of `docs/storage-and-execution-view-semantics.md` §4's
//! promise that "workflow processes receive ordinary filesystem views, not
//! aliases into engine-authoritative CAS storage", and [`ExecutionView::aliases`]
//! is that promise made checkable rather than asserted.
//!
//! # Harvest roots exclude scratch by construction, not by policy
//!
//! §13 says scratch "never enters the harvest candidate set". The obvious
//! implementation — walk every scope and skip the scratch ones — makes that a
//! filter, and a filter is one forgotten condition away from retaining
//! disposable state. So the exclusion is structural instead:
//!
//! - a [`HarvestRoot`] is built only for a persistence-eligible scope, so a
//!   scratch scope has no root of its own to be walked from; and
//! - every root's walk stops at the boundary of any scope nested strictly
//!   inside it, whatever kind that nested scope is, so a scratch subspace
//!   inside an `edit` or `create` tree is not reachable from the enclosing
//!   root either.
//!
//! The walk therefore has no notion of [`BindingKind`] at all — there is no
//! condition in it that could be written wrongly — and the same rule
//! simultaneously keeps a nested `read` subpath from being re-preserved as
//! though the Waking had produced it.

use giwri_domain::{ContentDigest, DigestDomain, TreeEntryKind};
use giwri_grammar::{BindingKind, ViewPath};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

/// The host path a view path names inside an assembled view.
///
/// A [`ViewPath`] is absolute, portable, and free of `.` and `..` segments, so
/// this is a plain join that can never escape `root`.
pub(crate) fn host_path(root: &Path, path: &ViewPath) -> PathBuf {
    match path.as_node().strip_prefix('/') {
        Some("") | None => root.to_path_buf(),
        Some(relative) => root.join(relative),
    }
}

/// How specific a view path is, for ordering ancestors before descendants.
///
/// Ordering by node depth and then bytewise makes the sequence total and
/// deterministic, which is what lets a narrower `create` reliably hide the
/// inherited content a broader `read` placed at the same location.
pub(crate) fn specificity(path: &ViewPath) -> (usize, String) {
    let node = path.as_node();
    let depth = if node == "/" {
        0
    } else {
        node.split('/').count()
    };
    (depth, node.to_owned())
}

/// One declared scope after composition, bound to where it actually sits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedScope {
    path: ViewPath,
    kind: BindingKind,
    host: PathBuf,
}

impl ResolvedScope {
    /// The scope `kind` grants over `path`, sitting at `host`.
    ///
    /// Assembly is what ordinarily produces these. The constructor is public so
    /// a downstream layer — the sandbox, which binds each scope with the
    /// authority its kind carries — can describe a view it did not assemble.
    #[must_use]
    pub const fn new(path: ViewPath, kind: BindingKind, host: PathBuf) -> Self {
        Self { path, kind, host }
    }

    /// The view path this scope governs, together with everything beneath it.
    #[must_use]
    pub const fn view_path(&self) -> &ViewPath {
        &self.path
    }

    /// The effective binding kind, after equal-scope composition.
    #[must_use]
    pub const fn kind(&self) -> BindingKind {
        self.kind
    }

    /// Where the scope actually lives on the host filesystem.
    #[must_use]
    pub fn host_path(&self) -> &Path {
        &self.host
    }
}

/// One cache binding's mount point in the assembled view.
///
/// Not a scope: nothing is materialized into it and nothing is harvested from
/// it. The directory is empty and writable — the mount point a sandbox mounts
/// the cache's overlay over, and the empty, unpublished cache a Waking gets
/// where no overlay can be mounted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCache {
    name: giwri_grammar::CacheName,
    path: ViewPath,
    host: PathBuf,
}

impl ResolvedCache {
    /// The cache `name`, mounted at `path`, whose mount point is `host`.
    #[must_use]
    pub const fn new(name: giwri_grammar::CacheName, path: ViewPath, host: PathBuf) -> Self {
        Self { name, path, host }
    }

    /// Which cache this is.
    #[must_use]
    pub const fn name(&self) -> &giwri_grammar::CacheName {
        &self.name
    }

    /// Where the payload sees it.
    #[must_use]
    pub const fn view_path(&self) -> &ViewPath {
        &self.path
    }

    /// The empty mount-point directory inside the view.
    #[must_use]
    pub fn host_path(&self) -> &Path {
        &self.host
    }
}

/// One filesystem entry as observed, without preserving anything.
///
/// The content identity is computed from the bytes that are there; nothing is
/// written to the CAS, because observation is not preservation. A directory
/// carries no content identity, since a tree's identity follows from the
/// entries a harvest record would build — which is not this slice's work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedEntry {
    kind: TreeEntryKind,
    content: Option<ContentDigest>,
}

impl ObservedEntry {
    /// One observation of `kind` whose bytes are identified by `content`.
    ///
    /// `content` is `None` exactly for a directory, whose identity follows from
    /// the entries a harvest record would build rather than from bytes at the
    /// node itself.
    #[must_use]
    pub const fn new(kind: TreeEntryKind, content: Option<ContentDigest>) -> Self {
        Self { kind, content }
    }

    /// What the entry is.
    #[must_use]
    pub const fn kind(&self) -> TreeEntryKind {
        self.kind
    }

    /// The identity of the entry's bytes — its content for a file, its raw
    /// unresolved target bytes for a symlink, and `None` for a directory.
    #[must_use]
    pub const fn content(&self) -> Option<ContentDigest> {
        self.content
    }
}

/// A persistence-eligible scope, its stopping boundaries, and the state it was
/// initialized with.
///
/// This exists only for `edit` and `create`. Nothing constructs one for
/// `scratch`, `read`, or `effect`, which is what makes §13's scratch exclusion
/// a fact about the structure rather than a rule the walk has to remember.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarvestRoot {
    scope: ResolvedScope,
    boundaries: Vec<PathBuf>,
    base: BTreeMap<String, ObservedEntry>,
}

impl HarvestRoot {
    pub(crate) const fn new(
        scope: ResolvedScope,
        boundaries: Vec<PathBuf>,
        base: BTreeMap<String, ObservedEntry>,
    ) -> Self {
        Self {
            scope,
            boundaries,
            base,
        }
    }

    /// The scope this root harvests from.
    #[must_use]
    pub const fn scope(&self) -> &ResolvedScope {
        &self.scope
    }

    /// The state the scope was initialized with, against which later
    /// observation is a difference.
    ///
    /// For an `edit` scope this is the inherited immutable input as
    /// materialized; for a `create` scope it is empty, because a fresh
    /// namespace inherits nothing.
    #[must_use]
    pub const fn base(&self) -> &BTreeMap<String, ObservedEntry> {
        &self.base
    }

    /// Every entry currently beneath the scope, keyed by its path relative to
    /// the scope node, excluding everything under a nested scope's boundary.
    ///
    /// A scope that names a file or symlink has no descendants (§8), so the
    /// node itself is the single observable thing and is keyed by the empty
    /// relative path. A scope node that is no longer there at all observes
    /// nothing: the Waking deleted it, which is an observation rather than a
    /// failure.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the scope cannot be walked,
    /// or a refusal when an entry's name is not valid UTF-8 — an execution view
    /// whose contents cannot even be named is not one GIWRI will silently
    /// report as observed.
    pub fn observe(&self) -> io::Result<BTreeMap<String, ObservedEntry>> {
        let mut observed = BTreeMap::new();
        let metadata = match fs::symlink_metadata(&self.scope.host) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(observed),
            Err(error) => return Err(error),
        };
        if metadata.file_type().is_dir() {
            observe_directory(&self.scope.host, "", &self.boundaries, &mut observed)?;
        } else {
            observed.insert(String::new(), observe_leaf(&self.scope.host, &metadata)?);
        }
        Ok(observed)
    }
}

/// The content bytes one non-directory entry has, and the entry kind that goes
/// with them: a symlink's raw unresolved target, or a file's content under its
/// recorded owner-execute bit.
///
/// This is the one place the question *what are this leaf's content bytes* is
/// answered. Observation digests them; terminal harvesting preserves them; a
/// second answer in either place could give one leaf two identities.
pub(crate) fn leaf_content(
    host: &Path,
    metadata: &fs::Metadata,
) -> io::Result<(TreeEntryKind, Vec<u8>)> {
    if metadata.file_type().is_symlink() {
        let target = fs::read_link(host)?;
        let bytes = std::os::unix::ffi::OsStrExt::as_bytes(target.as_os_str()).to_vec();
        return Ok((TreeEntryKind::Symlink, bytes));
    }
    let bytes = fs::read(host)?;
    let kind = if metadata.permissions().mode() & 0o100 == 0 {
        TreeEntryKind::File
    } else {
        TreeEntryKind::ExecutableFile
    };
    Ok((kind, bytes))
}

/// Observes one non-directory entry as its kind and the identity of its
/// content.
fn observe_leaf(host: &Path, metadata: &fs::Metadata) -> io::Result<ObservedEntry> {
    let (kind, bytes) = leaf_content(host, metadata)?;
    Ok(ObservedEntry {
        kind,
        content: Some(ContentDigest::compute(DigestDomain::FileContent, &bytes)),
    })
}

/// Walks one directory into `observed`, stopping at every recorded boundary.
///
/// The boundary check is the entire mechanism by which nested scopes — scratch
/// among them — stay out of the candidate set: an entry that *is* a boundary
/// contributes neither itself nor anything beneath it, and this function never
/// asks what kind of scope put it there.
fn observe_directory(
    directory: &Path,
    prefix: &str,
    boundaries: &[PathBuf],
    observed: &mut BTreeMap<String, ObservedEntry>,
) -> io::Result<()> {
    let mut names = Vec::new();
    for entry in fs::read_dir(directory)? {
        names.push(entry?.file_name());
    }
    names.sort();

    for name in names {
        let host = directory.join(&name);
        if boundaries.iter().any(|boundary| boundary == &host) {
            continue;
        }
        let Some(name) = name.to_str() else {
            return Err(io::Error::other(format!(
                "{} is not a nameable execution-view entry",
                host.display()
            )));
        };
        let relative = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };

        let metadata = fs::symlink_metadata(&host)?;
        if metadata.file_type().is_dir() {
            observed.insert(
                relative.clone(),
                ObservedEntry {
                    kind: TreeEntryKind::Directory,
                    content: None,
                },
            );
            observe_directory(&host, &relative, boundaries, observed)?;
        } else {
            observed.insert(relative, observe_leaf(&host, &metadata)?);
        }
    }
    Ok(())
}

/// Why one process-visible path is an alias into engine-authoritative storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AliasReason {
    /// The path resolves, through symlinks and mounts, into the engine-private
    /// root.
    ResolvesInto(PathBuf),
    /// The file shares its inode with something outside the view. Since
    /// assembly only ever places fresh copies, more than one link means
    /// somebody made the view's bytes reachable, and writable, from elsewhere.
    SharedInode(u64),
}

impl fmt::Display for AliasReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ResolvesInto(target) => {
                write!(
                    f,
                    "resolves into engine-private storage at {}",
                    target.display()
                )
            }
            Self::SharedInode(links) => write!(
                f,
                "shares its inode with {} other path(s) outside the view",
                links - 1
            ),
        }
    }
}

/// One forbidden alias found in an assembled view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alias {
    path: PathBuf,
    reason: AliasReason,
}

impl Alias {
    /// The process-visible path that aliases.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub const fn reason(&self) -> &AliasReason {
        &self.reason
    }
}

impl fmt::Display for Alias {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.reason)
    }
}

/// An assembled private filesystem view for one Waking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionView {
    root: PathBuf,
    scopes: Vec<ResolvedScope>,
    harvest_roots: Vec<HarvestRoot>,
    caches: Vec<ResolvedCache>,
}

impl ExecutionView {
    /// The view rooted at `root`, governed by `scopes`, whose persistence-
    /// eligible subtrees are `harvest_roots`.
    ///
    /// Assembly is what ordinarily produces one. The constructor is public so a
    /// downstream layer can describe a view it did not assemble.
    #[must_use]
    pub const fn new(
        root: PathBuf,
        scopes: Vec<ResolvedScope>,
        harvest_roots: Vec<HarvestRoot>,
    ) -> Self {
        Self {
            root,
            scopes,
            harvest_roots,
            caches: Vec::new(),
        }
    }

    /// The same view, with `caches` mounted over it.
    #[must_use]
    pub fn with_caches(mut self, caches: Vec<ResolvedCache>) -> Self {
        self.caches = caches;
        self
    }

    /// Every cache binding's mount point, in declaration order.
    #[must_use]
    pub fn caches(&self) -> &[ResolvedCache] {
        &self.caches
    }

    /// The directory the Waking's view is rooted at.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Every effective scope, ancestors before descendants.
    #[must_use]
    pub fn scopes(&self) -> &[ResolvedScope] {
        &self.scopes
    }

    /// The persistence-eligible roots later observation may walk.
    #[must_use]
    pub fn harvest_roots(&self) -> &[HarvestRoot] {
        &self.harvest_roots
    }

    /// The host path a view path names inside this view.
    #[must_use]
    pub fn host_path(&self, path: &ViewPath) -> PathBuf {
        host_path(&self.root, path)
    }

    /// Every process-visible path that aliases into `engine_root`, in walk
    /// order.
    ///
    /// An empty result is the check `docs/storage-and-execution-view-semantics.md`
    /// §4 demands: no symlink, hardlink, writable mount, or other alias leads
    /// from the view into engine-authoritative storage. Assembly runs this
    /// before it hands a view onward, so the guarantee is enforced rather than
    /// merely tested.
    ///
    /// A dangling symlink resolves nowhere and therefore aliases nothing; every
    /// other resolution refusal is reported rather than assumed harmless.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the view cannot be walked or
    /// a present entry cannot be resolved.
    pub fn aliases(&self, engine_root: &Path) -> io::Result<Vec<Alias>> {
        aliases_beneath(&self.root, engine_root)
    }

    /// Removes the view, restoring write authority first so read scopes cannot
    /// refuse their own disposal.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the view cannot be removed.
    /// Removing an absent view succeeds.
    pub fn discard(&self) -> io::Result<()> {
        discard_tree(&self.root)
    }
}

/// Restores write authority throughout `root` and removes it.
///
/// Public because sealing is not private to view assembly: anything that
/// disposes of a tree GIWRI made read-only needs this walk, and a second
/// implementation of it would be a second answer to "may this be removed".
///
/// # Errors
///
/// Returns the operating system's refusal when the tree cannot be relaxed or
/// removed. Removing an absent tree succeeds.
pub fn discard_tree(root: &Path) -> io::Result<()> {
    if !root.exists() {
        return Ok(());
    }
    relax(root)?;
    fs::remove_dir_all(root)
}

/// A scratch directory that disposes of what a test assembled inside it.
///
/// An assembled view is read-only by contract, and a read-only directory
/// refuses the removal of its own children — so a bare [`tempfile::TempDir`]
/// holding one cannot delete it. `TempDir` reports nothing when its cleanup
/// fails, so every such test used to leave its whole tree behind in the
/// system temporary directory, silently, on every run.
///
/// The disposal is [`discard_tree`], the same primitive
/// [`ExecutionView::discard`] uses in the product path, for the reason stated
/// there: write authority is restored first so read scopes cannot refuse their
/// own disposal. A test that assembles a view therefore cleans up the way the
/// engine does, rather than through a second implementation of the same walk.
#[cfg(test)]
pub(crate) struct Scratch(tempfile::TempDir);

#[cfg(test)]
impl Scratch {
    pub(crate) fn new() -> Self {
        Self(tempfile::tempdir().expect("a scratch directory"))
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }
}

#[cfg(test)]
impl Drop for Scratch {
    fn drop(&mut self) {
        // Relaxed rather than removed: `TempDir` still owns the removal, and
        // this only ensures nothing in the tree can refuse it. A failure here
        // is not worth a panic during unwinding — the tree is temporary either
        // way — but it is worth not leaving behind.
        drop(discard_tree(self.0.path()));
    }
}

/// Grants the owner write and traverse authority over every directory and file
/// beneath `directory`, so removal is never refused by the very read-only bits
/// assembly applied.
fn relax(directory: &Path) -> io::Result<()> {
    fs::set_permissions(directory, fs::Permissions::from_mode(0o755))?;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let host = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            relax(&host)?;
        } else {
            fs::set_permissions(&host, fs::Permissions::from_mode(0o644))?;
        }
    }
    Ok(())
}

/// Every path beneath `root` that aliases into `engine_root`, in walk order.
///
/// The ban `docs/storage-and-execution-view-semantics.md` §4 states applies to
/// every tree GIWRI produces from authoritative storage, not only to an
/// assembled execution view: Publish's created output must satisfy it too
/// (§17 case 17). The walk therefore lives here once, and
/// [`ExecutionView::aliases`] is one caller of it rather than its owner.
///
/// # Errors
///
/// Returns the operating system's refusal when the tree cannot be walked or a
/// present entry cannot be resolved.
pub(crate) fn aliases_beneath(root: &Path, engine_root: &Path) -> io::Result<Vec<Alias>> {
    let resolved_engine_root = match fs::canonicalize(engine_root) {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => engine_root.to_path_buf(),
        Err(error) => return Err(error),
    };
    let mut found = Vec::new();
    collect_aliases(root, &resolved_engine_root, &mut found)?;
    Ok(found)
}

fn collect_aliases(directory: &Path, engine_root: &Path, found: &mut Vec<Alias>) -> io::Result<()> {
    let mut children = Vec::new();
    for entry in fs::read_dir(directory)? {
        children.push(entry?.path());
    }
    children.sort();

    for host in children {
        let metadata = fs::symlink_metadata(&host)?;
        let file_type = metadata.file_type();

        match fs::canonicalize(&host) {
            Ok(resolved) if resolved.starts_with(engine_root) => found.push(Alias {
                path: host.clone(),
                reason: AliasReason::ResolvesInto(resolved),
            }),
            Ok(_) => {}
            // A dangling symlink points at nothing and therefore aliases
            // nothing; a symlink is materialized from recorded target bytes and
            // is never resolved during assembly, so this is an ordinary case.
            Err(error) if file_type.is_symlink() && error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }

        if file_type.is_file() && metadata.nlink() > 1 {
            found.push(Alias {
                path: host.clone(),
                reason: AliasReason::SharedInode(metadata.nlink()),
            });
        }
        if file_type.is_dir() {
            collect_aliases(&host, engine_root, found)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(value: &str) -> ViewPath {
        ViewPath::new(value).unwrap()
    }

    #[test]
    fn a_view_path_maps_onto_a_host_path_beneath_the_root() {
        let root = Path::new("/views/w0");
        assert_eq!(host_path(root, &path("/")), root);
        assert_eq!(host_path(root, &path("/app")), root.join("app"));
        assert_eq!(
            host_path(root, &path("/app/src/")),
            root.join("app").join("src"),
            "the inert trailing slash never changes where a scope lands"
        );
    }

    #[test]
    fn specificity_orders_ancestors_before_descendants() {
        let mut paths = [
            path("/app/src/cli"),
            path("/"),
            path("/app/src"),
            path("/app"),
            path("/app/out"),
        ];
        paths.sort_by_key(specificity);
        let ordered: Vec<&str> = paths.iter().map(ViewPath::as_node).collect();
        assert_eq!(
            ordered,
            ["/", "/app", "/app/out", "/app/src", "/app/src/cli"]
        );
        assert_eq!(
            specificity(&path("/app/")),
            specificity(&path("/app")),
            "both spellings of one node order identically"
        );
    }

    #[test]
    fn a_resolved_scope_reports_what_it_governs() {
        let scope = ResolvedScope::new(
            path("/app/src/"),
            BindingKind::Edit,
            PathBuf::from("/views/w0/app/src"),
        );
        assert_eq!(scope.view_path().to_authored(), "/app/src/");
        assert_eq!(scope.kind(), BindingKind::Edit);
        assert_eq!(scope.host_path(), Path::new("/views/w0/app/src"));
        assert_eq!(scope.clone(), scope);
    }

    fn write(path: &Path, contents: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    #[test]
    fn observation_reports_every_entry_kind_it_can_see() {
        let view = tempfile::tempdir().unwrap();
        let scope_root = view.path().join("app");
        write(&scope_root.join("plain.txt"), b"plain");
        write(&scope_root.join("run.sh"), b"#!/bin/sh\n");
        fs::set_permissions(scope_root.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::create_dir_all(scope_root.join("nested")).unwrap();
        write(&scope_root.join("nested").join("deep.txt"), b"deep");
        std::os::unix::fs::symlink("plain.txt", scope_root.join("link")).unwrap();

        let root = HarvestRoot::new(
            ResolvedScope::new(path("/app"), BindingKind::Create, scope_root.clone()),
            Vec::new(),
            BTreeMap::new(),
        );
        let observed = root.observe().unwrap();

        let names: Vec<&str> = observed.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            ["link", "nested", "nested/deep.txt", "plain.txt", "run.sh"]
        );
        assert_eq!(observed["plain.txt"].kind(), TreeEntryKind::File);
        assert_eq!(
            observed["plain.txt"].content(),
            Some(ContentDigest::compute(DigestDomain::FileContent, b"plain"))
        );
        assert_eq!(observed["run.sh"].kind(), TreeEntryKind::ExecutableFile);
        assert_eq!(observed["nested"].kind(), TreeEntryKind::Directory);
        assert_eq!(observed["nested"].content(), None);
        assert_eq!(observed["link"].kind(), TreeEntryKind::Symlink);
        assert_eq!(
            observed["link"].content(),
            Some(ContentDigest::compute(
                DigestDomain::FileContent,
                b"plain.txt"
            )),
            "a symlink is identified by its raw unresolved target bytes"
        );
        assert!(root.base().is_empty());
        assert_eq!(root.scope().kind(), BindingKind::Create);
    }

    /// The boundary is the whole exclusion mechanism, and it does not consult
    /// the kind of scope that placed it: content beneath a boundary is not
    /// observed even though the very same bytes elsewhere in the root are.
    #[test]
    fn a_boundary_removes_a_subtree_from_the_walk_entirely() {
        let view = tempfile::tempdir().unwrap();
        let scope_root = view.path().join("work");
        write(&scope_root.join("kept.txt"), b"same bytes");
        write(&scope_root.join("tmp").join("hidden.txt"), b"same bytes");
        write(
            &scope_root.join("tmp").join("deeper").join("also.txt"),
            b"x",
        );

        let boundaries = vec![scope_root.join("tmp")];
        let root = HarvestRoot::new(
            ResolvedScope::new(path("/work"), BindingKind::Create, scope_root),
            boundaries,
            BTreeMap::new(),
        );

        let observed = root.observe().unwrap();
        assert_eq!(
            observed.keys().map(String::as_str).collect::<Vec<_>>(),
            ["kept.txt"],
            "neither the boundary itself nor anything beneath it is observed"
        );
    }

    #[test]
    fn an_unnameable_entry_is_refused_rather_than_reported_as_observed() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;

        let view = tempfile::tempdir().unwrap();
        let scope_root = view.path().join("work");
        fs::create_dir_all(&scope_root).unwrap();
        fs::write(scope_root.join(OsStr::from_bytes(b"bad\xff name")), b"x").unwrap();

        let root = HarvestRoot::new(
            ResolvedScope::new(path("/work"), BindingKind::Create, scope_root),
            Vec::new(),
            BTreeMap::new(),
        );
        let error = root.observe().expect_err("the name is not valid UTF-8");
        assert!(
            error
                .to_string()
                .contains("not a nameable execution-view entry")
        );
    }

    /// §8: a scope naming a file has no descendants, so the node itself is the
    /// one observable thing. A node the Waking deleted observes nothing, which
    /// is what makes its disappearance a reportable difference rather than a
    /// failure to look.
    #[test]
    fn a_leaf_scope_observes_its_own_node_and_a_deleted_one_observes_nothing() {
        let view = tempfile::tempdir().unwrap();
        let host = view.path().join("run.sh");
        fs::write(&host, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(&host, fs::Permissions::from_mode(0o755)).unwrap();

        let root = HarvestRoot::new(
            ResolvedScope::new(path("/run.sh"), BindingKind::Edit, host.clone()),
            Vec::new(),
            BTreeMap::new(),
        );
        let observed = root.observe().unwrap();
        assert_eq!(
            observed.keys().map(String::as_str).collect::<Vec<_>>(),
            [""]
        );
        assert_eq!(observed[""].kind(), TreeEntryKind::ExecutableFile);

        fs::remove_file(&host).unwrap();
        assert!(root.observe().unwrap().is_empty());
    }

    #[test]
    fn an_unreadable_scope_is_a_refusal() {
        let view = tempfile::tempdir().unwrap();
        let host = view.path().join("sealed");
        fs::create_dir(&host).unwrap();
        fs::set_permissions(&host, fs::Permissions::from_mode(0o000)).unwrap();

        let root = HarvestRoot::new(
            ResolvedScope::new(path("/sealed"), BindingKind::Edit, host.clone()),
            Vec::new(),
            BTreeMap::new(),
        );
        assert_eq!(
            root.observe().unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );

        // A scope the walk cannot even reach is refused too, rather than being
        // read as the empty observation a genuinely deleted node produces.
        let unreachable = HarvestRoot::new(
            ResolvedScope::new(path("/sealed/inner"), BindingKind::Edit, host.join("inner")),
            Vec::new(),
            BTreeMap::new(),
        );
        assert_eq!(
            unreachable.observe().unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );

        fs::set_permissions(&host, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn an_ordinary_view_aliases_nothing() {
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let engine_root = project.path().join(".giwri");
        fs::create_dir_all(engine_root.join("store").join("objects")).unwrap();
        fs::write(
            engine_root.join("store").join("objects").join("o"),
            b"authoritative",
        )
        .unwrap();

        write(&view.path().join("app").join("main.rs"), b"fn main() {}");
        std::os::unix::fs::symlink("main.rs", view.path().join("app").join("link")).unwrap();
        std::os::unix::fs::symlink("nowhere", view.path().join("app").join("dangling")).unwrap();

        let assembled = ExecutionView::new(view.path().to_path_buf(), Vec::new(), Vec::new());
        assert_eq!(assembled.aliases(&engine_root).unwrap(), Vec::new());
        assert_eq!(assembled.root(), view.path());
        assert_eq!(assembled.scopes(), []);
        assert_eq!(assembled.harvest_roots(), []);
        assert_eq!(
            assembled.host_path(&path("/app/main.rs")),
            view.path().join("app").join("main.rs")
        );

        // An engine root that does not exist yet cannot be aliased into either.
        assert_eq!(
            assembled
                .aliases(&project.path().join("absent-root"))
                .unwrap(),
            Vec::new()
        );
    }

    /// The planted cases are exactly the two §4 forbids: a symlink leading into
    /// authoritative storage, and a hardlink sharing an authoritative inode.
    #[test]
    fn symlinks_and_hardlinks_into_engine_storage_are_reported() {
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let objects = project.path().join(".giwri").join("store").join("objects");
        fs::create_dir_all(&objects).unwrap();
        let authoritative = objects.join("value");
        fs::write(&authoritative, b"authoritative bytes").unwrap();

        fs::create_dir_all(view.path().join("app")).unwrap();
        std::os::unix::fs::symlink(&authoritative, view.path().join("app").join("aliased"))
            .unwrap();
        fs::hard_link(&authoritative, view.path().join("app").join("linked")).unwrap();

        let assembled = ExecutionView::new(view.path().to_path_buf(), Vec::new(), Vec::new());
        let found = assembled.aliases(&project.path().join(".giwri")).unwrap();

        assert_eq!(found.len(), 2, "both planted aliases are found: {found:?}");
        assert_eq!(found[0].path(), view.path().join("app").join("aliased"));
        assert!(matches!(found[0].reason(), AliasReason::ResolvesInto(_)));
        assert!(
            found[0]
                .to_string()
                .contains("resolves into engine-private storage at")
        );
        // A hardlink resolves to its own view path, so only the shared inode
        // gives it away — which is exactly why the inode check exists beside
        // the resolution one rather than instead of it.
        assert_eq!(found[1].path(), view.path().join("app").join("linked"));
        assert_eq!(found[1].reason(), &AliasReason::SharedInode(2));
        assert_eq!(
            found[1].to_string(),
            format!(
                "{}: shares its inode with 1 other path(s) outside the view",
                view.path().join("app").join("linked").display()
            )
        );
        assert_eq!(found[0].clone(), found[0]);
    }

    #[test]
    fn an_unresolvable_present_entry_is_refused_rather_than_assumed_harmless() {
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let blocked = view.path().join("blocked");
        fs::create_dir_all(blocked.join("inner")).unwrap();
        fs::write(blocked.join("inner").join("file"), b"x").unwrap();
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();

        let assembled = ExecutionView::new(view.path().to_path_buf(), Vec::new(), Vec::new());
        let error = assembled
            .aliases(&project.path().join(".giwri"))
            .expect_err("an unreadable directory cannot be cleared of aliases");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);

        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A dangling link aliases nothing, but every other refusal to resolve a
    /// symlink is reported: an entry whose destination cannot be established
    /// has not been cleared of aliasing.
    #[test]
    fn a_symlink_that_cannot_be_resolved_at_all_is_refused() {
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("second", view.path().join("first")).unwrap();
        std::os::unix::fs::symlink("first", view.path().join("second")).unwrap();

        let assembled = ExecutionView::new(view.path().to_path_buf(), Vec::new(), Vec::new());
        let error = assembled
            .aliases(&project.path().join(".giwri"))
            .expect_err("a symlink loop resolves nowhere and is not simply dangling");
        assert_ne!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_refused_engine_root_resolution_propagates() {
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let outer = project.path().join("outer");
        fs::create_dir_all(outer.join("inner")).unwrap();
        fs::set_permissions(&outer, fs::Permissions::from_mode(0o000)).unwrap();

        let assembled = ExecutionView::new(view.path().to_path_buf(), Vec::new(), Vec::new());
        let error = assembled
            .aliases(&outer.join("inner"))
            .expect_err("the engine root itself cannot be resolved");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);

        fs::set_permissions(&outer, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn discarding_a_view_removes_it_even_through_read_only_bits() {
        let view = tempfile::tempdir().unwrap();
        let root = view.path().join("assembled");
        write(&root.join("app").join("main.rs"), b"fn main() {}");
        std::os::unix::fs::symlink("main.rs", root.join("app").join("link")).unwrap();
        fs::set_permissions(
            root.join("app").join("main.rs"),
            fs::Permissions::from_mode(0o444),
        )
        .unwrap();
        fs::set_permissions(root.join("app"), fs::Permissions::from_mode(0o555)).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o555)).unwrap();

        let assembled = ExecutionView::new(root.clone(), Vec::new(), Vec::new());
        assembled.discard().unwrap();
        assert!(!root.exists());
        assembled
            .discard()
            .expect("discarding an absent view succeeds");
    }
}
