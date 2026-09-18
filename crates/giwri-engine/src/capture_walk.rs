//! The canonical filesystem walk Capture is built on: mutable directory state
//! in, one durably preserved [`TreeRecord`] out.
//!
//! `docs/state-transition-and-dataflow-semantics.md` §11 fixes the pipeline and
//! its order:
//!
//! ```text
//! mutable filesystem tree
//!         |
//! canonical filesystem walk
//!         |
//! Merkle/content identity
//!         |
//! store novel immutable objects
//! ```
//!
//! This module is those three stages and stops there. It records nothing, mints
//! no observation identity, and reaches no registry — the fact *about* what it
//! preserved belongs to [`crate::capture`].
//!
//! # Why the walk is deterministic
//!
//! Nothing here consults anything that could differ between two runs over one
//! unchanged tree. Every name is listed from the descriptor the walk is
//! holding — `Directory::entry_names` — and sorted
//! bytewise before any of them is opened, so the filesystem's arbitrary
//! listing order never reaches the encoding; the four closed entry kinds are
//! decided by one no-follow inspection of that same held descriptor, so a link
//! is classified as the link it is rather than as whatever it names; bytes and
//! link targets are read descriptor-relative, resolving no path component; the
//! only mode bit consulted is owner-execute; and no timestamp, inode, owner, or
//! size participates. Two walks of one tree therefore produce byte-identical
//! records, and two different roots holding identical content converge on one
//! `TreeDigest` — which is what makes structure sharing free: an unchanged
//! subtree is already preserved under the digest it had before.
//!
//! # What the anchoring guarantees, and what it does not
//!
//! Every descent here is through a held descriptor, so what the walk observes is
//! contained: no link redirects it out of the anchor, no rename relocates a
//! subtree it has already entered, and the descriptor a step inspected is the
//! descriptor the next step reads. That is a guarantee about *where* the
//! preserved bytes came from, and it is the whole of the guarantee.
//!
//! It is not point-in-time atomicity, and the difference matters enough to state
//! rather than let a reader infer. A project mutated while a Capture runs
//! produces a tree that is a valid *interleaving* of the states the project
//! passed through — a file rewritten after the walk passed it is preserved as it
//! was, one rewritten before the walk reached it is preserved as it became —
//! and no arrangement of those bytes need ever have existed all at once. Each
//! entry was really there; the tree as a whole may correspond to no moment.
//!
//! That is deliberate. A Capture observes a mutable root GIWRI does not own and
//! the operator is free to keep working in, so the alternatives are freezing
//! somebody's working tree or refusing an observation a concurrent editor
//! touched. The recorded identity stays honest either way: the `TreeDigest`
//! names exactly the bytes preserved, so the result reproduces and verifies —
//! it simply is not a photograph.
//! `docs/boundary-summon-semantics.md` §5.1 states this alongside the same-user
//! threat bound it shares with §7.1.
//!
//! # Preserve is bottom-up, and that is the durability contract
//!
//! [`giwri_store::ContentStore::preserve_tree`] takes a [`Preserved`] proof for
//! every child a tree names, so a directory's record cannot be preserved until
//! every file, link, and subtree beneath it already is. Recursing depth-first
//! and preserving on the way back up is not an implementation preference — it
//! is the only order that discipline admits, and it is why an interrupted walk
//! can leave unreferenced residue but never a tree naming content the store
//! cannot produce.
//!
//! # Symlinks are read, never followed
//!
//! A link's identity is the digest of its raw, unresolved target bytes. The walk
//! therefore never calls anything that resolves one, which is also why it
//! terminates: a link pointing at its own parent, or at somewhere outside the
//! root entirely, is a leaf holding some bytes rather than a door.
//!
//! # What the boundary consumes rather than re-decides
//!
//! `giwri.toml` alone decides participation — there is no `.giwriignore` and no
//! ambient ignore file — and the entries it carries are the node-and-descendants
//! scopes [`CapturePattern`] already defines, not globs. The engine-reserved
//! directories are excluded here by *consuming* that type: a project-relative
//! node whose first segment is `.giwri` or `.git` has no `CapturePattern` at
//! all, so the same rejection that stops an author from listing one stops the
//! walk from entering one. There is no second reserved-name list in this file:
//! the two names live in `giwri_domain::reserved` and reach the authored
//! surface through `giwri_grammar::vocabulary::reserved`.
//!
//! What the boundary *says* about a node is not decided here either. The
//! Capture boundary relation is stated once, in
//! `giwri_grammar::capture_disposition`, and this walk reads it
//! ([`giwri_grammar::disposition`], through [`Boundary`]) and composes it with
//! a descent policy of its own — which is the only part of the question a walk
//! has. `docs/boundary-summon-semantics.md` §3.1 records why.

use crate::reserved_name_policy::ReservedNamePolicy;
use giwri_domain::{TreeEntry, TreeEntryKind, TreeError, TreeRecord};
use giwri_grammar::{
    Capture, CapturePattern, CapturePatternError, ExcludeIndex, NodeDisposition, disposition,
};
use giwri_store::{ContentStore, PhysicalObjectStore, Preserved, StoreError};
use giwri_threshold::anchored_walk::{Directory, NodeState};
use std::ffi::OsStr;
use std::fmt;
use std::io;
use std::os::unix::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};

/// What stopped a Capture from observing the mutable root truthfully.
///
/// Every variant is a refusal rather than an omission. A walk that cannot read,
/// name, locate, or represent one entry must not hand back a tree that silently
/// lacks it: the digest would name a project state that never existed.
#[derive(Debug)]
pub enum CaptureError {
    /// The operating system refused a directory listing, an entry's metadata,
    /// a file's bytes, or a link's target.
    Unreadable {
        /// The entry that could not be read.
        path: PathBuf,
        /// What the operating system said.
        source: io::Error,
    },
    /// An entry's name is not valid UTF-8, so GIWRI cannot state what it is
    /// called, in a record or in a diagnostic.
    UnnameableBytes {
        /// The entry, as the operating system spells it.
        path: PathBuf,
    },
    /// An entry's name cannot name an entry of a canonical tree.
    Unnameable {
        /// The entry that cannot be named.
        path: PathBuf,
        /// Which rule the name broke.
        source: TreeError,
    },
    /// An entry's project-relative path is not a portable Capture scope, so no
    /// configuration could address it and no record could locate it.
    Unlocatable {
        /// The entry that cannot be located.
        path: PathBuf,
        /// Which portability rule the path broke.
        source: CapturePatternError,
    },
    /// An entry is none of the four kinds the frozen tree vocabulary admits —
    /// a socket, a fifo, or a device node. Widening that vocabulary is a schema
    /// version, so the entry is refused rather than dropped.
    Unrepresentable {
        /// The entry with no canonical tree kind.
        path: PathBuf,
    },
    /// An explicit Capture source names a node that is neither a directory nor
    /// a regular file. A Capture Summon produces one tree or one file matching
    /// the source kind, so a link — or a socket, fifo, or device node — has no
    /// value to produce. It is refused by kind rather than read: honouring an
    /// alias would let path spelling, not the project grant, decide which
    /// content leaves the project.
    UnusableSource {
        /// The source that was named.
        path: PathBuf,
        /// What actually stands there.
        found: NodeState,
    },
    /// Preserving observed content did not complete durably.
    Storage(StoreError),
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { path, source } => {
                write!(f, "{} could not be read: {source}", path.display())
            }
            Self::UnnameableBytes { path } => write!(
                f,
                "{} is named in bytes that are not valid UTF-8",
                path.display()
            ),
            Self::Unnameable { path, source } => {
                write!(f, "{} cannot name a tree entry: {source}", path.display())
            }
            Self::Unlocatable { path, source } => write!(
                f,
                "{} has no portable project-relative scope: {source}",
                path.display()
            ),
            Self::Unrepresentable { path } => write!(
                f,
                "{} is not a file, executable file, symbolic link, or directory",
                path.display()
            ),
            Self::UnusableSource { path, found } => write!(
                f,
                "{} is a {found} and an explicit Capture source names a directory or a regular file",
                path.display()
            ),
            Self::Storage(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for CaptureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unreadable { source, .. } => Some(source),
            Self::Unnameable { source, .. } => Some(source),
            Self::Unlocatable { source, .. } => Some(source),
            Self::Storage(error) => Some(error),
            Self::UnnameableBytes { .. }
            | Self::Unrepresentable { .. }
            | Self::UnusableSource { .. } => None,
        }
    }
}

impl From<StoreError> for CaptureError {
    fn from(error: StoreError) -> Self {
        Self::Storage(error)
    }
}

/// The one question the walk asks of a boundary about one project-relative
/// node.
///
/// The answer is [`NodeDisposition`], which `giwri-grammar` states once over
/// the authored table (`docs/boundary-summon-semantics.md` §3.1). No boundary
/// here restates it: [`CaptureBoundary`] reads it, and [`RefinedBoundary`]
/// answers by asking it twice and conjoining the two answers.
pub trait Boundary {
    /// What this boundary says about the node `pattern` names.
    fn participation(&self, pattern: &CapturePattern) -> NodeDisposition;
}

/// The effective Capture boundary, as the walk asks it.
///
/// It holds the authored [`Capture`] and nothing derived: the include/exclude
/// algebra is [`disposition`]'s, applied per node, so an exclude refines every
/// level of the walk rather than only the level it was written against.
#[derive(Debug, Clone, Copy)]
pub struct CaptureBoundary<'a> {
    capture: &'a Capture,
}

impl<'a> CaptureBoundary<'a> {
    /// The boundary `capture` authored.
    #[must_use]
    pub const fn new(capture: &'a Capture) -> Self {
        Self { capture }
    }
}

impl Boundary for CaptureBoundary<'_> {
    /// What the boundary says about the node `pattern` names, read from the one
    /// statement of the relation and decided nowhere here.
    fn participation(&self, pattern: &CapturePattern) -> NodeDisposition {
        disposition(self.capture, pattern)
    }
}

/// A project Capture grant refined by one explicit selection.
///
/// The two boundaries are asked separately and their answers conjoined, which
/// is what makes a selection unable to widen: whatever the grant Skips is
/// Skipped, whatever the selection Skips is Skipped, and a node is Taken only
/// when both take it. A node either side merely traverses is traversed, so an
/// include beneath a Traversed directory is still reachable.
///
/// The selection's patterns are **not** re-based onto the source subtree. They
/// stay project-relative, exactly as authored, and the walk carries the
/// project-relative prefix down with it — which is why a source subtree needs no
/// pattern spelling of its own and why a nested engine-reserved name beneath the
/// source behaves exactly as it does under a whole-project Capture.
#[derive(Debug, Clone, Copy)]
pub struct RefinedBoundary<'a> {
    grant: CaptureBoundary<'a>,
    selection: CaptureBoundary<'a>,
}

impl<'a> RefinedBoundary<'a> {
    /// The boundary `selection` carves out of `grant`.
    #[must_use]
    pub const fn new(grant: &'a Capture, selection: &'a Capture) -> Self {
        Self {
            grant: CaptureBoundary::new(grant),
            selection: CaptureBoundary::new(selection),
        }
    }
}

impl Boundary for RefinedBoundary<'_> {
    fn participation(&self, pattern: &CapturePattern) -> NodeDisposition {
        conjoin(
            self.grant.participation(pattern),
            self.selection.participation(pattern),
        )
    }
}

/// Two boundaries' answers about one node, as one answer.
///
/// A node either side removes is removed, and a node either side does not map
/// at all is removed too — a composition cannot authorize what neither of its
/// halves does. That is why a [`RefinedBoundary`] never answers `Unmapped`: the
/// state exists to be *reported*, and there is no single authored table a
/// composed answer could report it against.
///
/// The `Excluded` answer carries the grant's authored reason when the grant
/// supplied one, then the selection's; when neither did, no authored entry is
/// responsible, which is what [`ExcludeIndex::EmptyGrant`] says.
const fn conjoin(grant: NodeDisposition, selection: NodeDisposition) -> NodeDisposition {
    match (grant, selection) {
        (removed @ NodeDisposition::Excluded { .. }, _)
        | (_, removed @ NodeDisposition::Excluded { .. }) => removed,
        (NodeDisposition::Unmapped, _) | (_, NodeDisposition::Unmapped) => {
            NodeDisposition::Excluded {
                by: ExcludeIndex::EmptyGrant,
            }
        }
        (NodeDisposition::Included, NodeDisposition::Included) => NodeDisposition::Included,
        _ => NodeDisposition::Traverse,
    }
}

/// One preserved subtree and whether anything actually participates in it.
struct Subtree {
    preserved: Preserved,
    populated: bool,
}

/// Walks `root` under `boundary`, preserving every observed value bottom-up, and
/// returns the durable proof of the root tree.
///
/// The root itself always participates: it is the project state being observed,
/// not an entry a boundary selects. An intentionally empty Capture
/// (`include = []`) therefore preserves the empty tree rather than nothing at
/// all, which is exactly the distinction the definition layer keeps between an
/// omitted `[capture]` and an explicitly empty one.
///
/// `root` is opened once and every name beneath it is resolved against the
/// descriptor the walk holds, so a directory replaced mid-walk cannot redirect
/// what the walk reads.
///
/// # Errors
///
/// Returns [`CaptureError`] when `root` cannot be opened, when any entry
/// beneath it cannot be read, named, located, or represented, or when
/// preserving an observed value fails. Nothing is ever omitted to keep the walk
/// going.
pub fn preserve_root<P: PhysicalObjectStore, B: Boundary + Copy>(
    store: &ContentStore<P>,
    root: &Path,
    boundary: B,
) -> Result<Preserved, CaptureError> {
    preserve_anchored(store, root, boundary, ReservedNamePolicy::FirstSegment)
}

/// [`preserve_root`] with the reserved-name policy chosen by the caller.
///
/// A project-anchored walk is [`preserve_root`] and needs no second spelling.
/// An **operator-anchored** walk — one whose root is an arbitrary destination
/// that may sit above projects rather than at one — needs
/// [`ReservedNamePolicy::EveryDepth`], so that preserving a destination which
/// happens to contain a whole project never reads that project's
/// engine-private storage. Both are this one walk under different policies
/// rather than two walks, which is what keeps the refusal list stated once.
///
/// Like [`preserve_subtree`] it preserves and returns; it records nothing.
///
/// # Errors
///
/// The same refusals [`preserve_root`] returns.
pub fn preserve_anchored<P: PhysicalObjectStore, B: Boundary + Copy>(
    store: &ContentStore<P>,
    root: &Path,
    boundary: B,
    policy: ReservedNamePolicy,
) -> Result<Preserved, CaptureError> {
    let anchor = Directory::open(root).map_err(unreadable(root))?;
    preserve_anchored_at(store, &anchor, root, boundary, policy)
}

/// [`preserve_anchored`] against an anchor the caller already holds.
///
/// A caller with earlier stages to bind to this same directory — a Capture that
/// read the project's configuration and opened its substrate before walking, a
/// Publish that checked its destination before mutating it — opens the root
/// once and walks it here, rather than handing over a pathname this would
/// resolve for itself. Resolving it twice is what leaves a window for the
/// directory to be replaced between the check and the walk; there is no such
/// window when the descriptor never leaves the caller's hand. `at` names the
/// anchor for diagnostics only and is never resolved.
///
/// # Errors
///
/// The refusals [`preserve_root`] returns, less the one for a root that cannot
/// be opened: the caller already holds it open.
pub fn preserve_anchored_at<P: PhysicalObjectStore, B: Boundary + Copy>(
    store: &ContentStore<P>,
    anchor: &Directory,
    at: &Path,
    boundary: B,
    policy: ReservedNamePolicy,
) -> Result<Preserved, CaptureError> {
    preserve_directory(store, anchor, at, "", boundary, policy).map(|subtree| subtree.preserved)
}

/// [`preserve_root`] against an anchor the caller already holds.
///
/// The project-anchored spelling of [`preserve_anchored_at`]: the policy a
/// project's own root is walked under is not a caller's choice.
///
/// # Errors
///
/// The refusals [`preserve_anchored_at`] returns.
pub fn preserve_root_at<P: PhysicalObjectStore, B: Boundary + Copy>(
    store: &ContentStore<P>,
    anchor: &Directory,
    at: &Path,
    boundary: B,
) -> Result<Preserved, CaptureError> {
    preserve_anchored_at(
        store,
        anchor,
        at,
        boundary,
        ReservedNamePolicy::FirstSegment,
    )
}

/// Walks the subtree at `prefix` beneath `root`, preserving every observed
/// value bottom-up.
///
/// This is [`preserve_root`] with the walk anchored below the project root
/// while the boundary is still asked in project-relative terms — the seeded
/// prefix is what keeps an authored `include`/`exclude` meaning the same thing
/// here as it does in a whole-project Capture, with no pattern re-based onto
/// the subtree and no spelling invented for the subtree's own root.
///
/// The subtree is reached by descending every component of `prefix` *above*
/// its last from the root's own held descriptor with the ordinary no-follow
/// walk. A component that is a symbolic link — wherever it points — is
/// therefore a refusal, not a traversal: path spelling inside the project must
/// not become authority over whatever filesystem state an alias names.
///
/// The last component is inspected rather than descended, because a
/// [`CapturePattern`] names a node without saying which kind it is. A
/// directory source preserves its subtree; a regular-file source preserves the
/// single-entry tree holding exactly that file, observed by the same walk that
/// would have observed it as an entry of its parent; anything else — a link
/// above all — is [`CaptureError::UnusableSource`], refused by kind before a
/// byte of it is read.
///
/// It preserves and returns; it records nothing. A caller that wants a durable
/// Capture observation of a subtree wants [`crate::capture_within`], which has
/// a project configuration to draw the ordinary source evidence from. A caller
/// preserving a destination's pre-state before displacing it — merge and force
/// Publish — wants exactly this and no record at all, because source evidence
/// shaped like a project's would be a false statement about where the content
/// came from.
///
/// # Errors
///
/// The same refusals [`preserve_root`] returns, over the subtree, plus
/// [`CaptureError::UnusableSource`] when the source itself is neither a
/// directory nor a regular file.
pub fn preserve_subtree<P: PhysicalObjectStore, B: Boundary + Copy>(
    store: &ContentStore<P>,
    root: &Path,
    prefix: &CapturePattern,
    boundary: B,
    policy: ReservedNamePolicy,
) -> Result<Preserved, CaptureError> {
    let anchor = Directory::open(root).map_err(unreadable(root))?;
    preserve_subtree_at(store, &anchor, root, prefix, boundary, policy)
}

/// [`preserve_subtree`] against an anchor the caller already holds.
///
/// The subtree walk stands to [`preserve_subtree`] exactly as
/// [`preserve_root_at`] stands to [`preserve_root`], and for the same reason: a
/// refined Capture reads the project's configuration and takes its Git
/// provenance before it walks anything, and those stages are only one
/// observation of one project if they are all bound to one held root. Opening
/// the root again here would put a second resolution of the same pathname in the
/// middle of that sequence, which is the whole seam the anchor exists to close.
/// `at` names the anchor for diagnostics only and is never resolved.
///
/// # Errors
///
/// The refusals [`preserve_subtree`] returns, less the one for a root that
/// cannot be opened: the caller already holds it open.
pub fn preserve_subtree_at<P: PhysicalObjectStore, B: Boundary + Copy>(
    store: &ContentStore<P>,
    anchor: &Directory,
    at: &Path,
    prefix: &CapturePattern,
    boundary: B,
    policy: ReservedNamePolicy,
) -> Result<Preserved, CaptureError> {
    let root = at;
    let node = prefix.path().as_str();
    // The source's own final component is held back from the descent. Every
    // component above it must be a directory to reach the next one, so
    // descending them is the walk's ordinary no-follow step; the last one is
    // whatever the author named, and a `CapturePattern` says nothing about
    // which kind that is.
    let (parents, name) = node.rsplit_once('/').unwrap_or(("", node));

    // The descent starts from the descriptor the caller is holding, so the
    // project root is never resolved twice: every component below it is the
    // ordinary no-follow step, and the root itself was resolved once, by
    // whoever opened the anchor. The chain is kept rather than replaced because
    // the anchor is borrowed and the descended directories are owned; the last
    // one held — the anchor itself when the source is a direct entry — is what
    // the source is then asked of.
    let mut at = root.to_path_buf();
    let mut descended: Vec<Directory> = Vec::new();
    for parent in parents.split('/').filter(|segment| !segment.is_empty()) {
        let segment = OsStr::new(parent);
        at.push(segment);
        let from = descended.last().unwrap_or(anchor);
        descended.push(from.descend(segment).map_err(unreadable(&at))?);
    }
    let held = descended.last().unwrap_or(anchor);

    let entry_name = OsStr::new(name);
    at.push(entry_name);
    // Asked of the descriptor the walk is holding, without following a link at
    // the name, so the kind that decides what happens next is the kind of the
    // node the walk then reads — not of whatever the name meant a moment ago.
    let source = held.inspect(entry_name).map_err(unreadable(&at))?;

    match source {
        NodeState::Directory => {
            let within = held.descend(entry_name).map_err(unreadable(&at))?;
            preserve_directory(store, &within, &at, node, boundary, policy)
                .map(|subtree| subtree.preserved)
        }
        // A file-valued source preserves the single-entry tree it selects. The
        // observation is the walk's own — same kind vocabulary, same execute
        // bit, same refusals — so a file reached as a source and the same file
        // reached as an entry of its parent preserve identically; only which
        // tree names it differs.
        NodeState::File => {
            let observed = observe(
                store,
                held,
                &at,
                name,
                node,
                boundary.participation(prefix),
                boundary,
                policy,
            )?;
            let (entries, children) = observed
                .map(|observed| (vec![observed.entry], vec![observed.child]))
                .unwrap_or_default();
            let record = TreeRecord::new(entries).map_err(unnameable(&at))?;
            Ok(store.preserve_tree(&record, &children)?)
        }
        // A link, a socket, a fifo, a device node: none of them is a value this
        // boundary can hand over. §4 of the boundary semantics has a Capture
        // Summon produce one tree or one file matching the source kind, and a
        // source with neither kind has nothing to produce. Reading through a
        // link would be worse than useless: it would let an alias, rather than
        // the project grant, decide which content leaves the project.
        state @ (NodeState::Symlink | NodeState::Other | NodeState::Absent) => {
            Err(CaptureError::UnusableSource {
                path: at,
                found: state,
            })
        }
    }
}

/// Preserves the directory `host` holds open, whose project-relative node is
/// `prefix` (empty for the root itself). `at` names it for diagnostics only and
/// is never resolved.
fn preserve_directory<P: PhysicalObjectStore, B: Boundary + Copy>(
    store: &ContentStore<P>,
    host: &Directory,
    at: &Path,
    prefix: &str,
    boundary: B,
    policy: ReservedNamePolicy,
) -> Result<Subtree, CaptureError> {
    let mut entries = Vec::new();
    let mut children = Vec::new();

    for name in sorted_names(host, at)? {
        let child = at.join(&name);
        TreeEntry::check_name(&name).map_err(unnameable(&child))?;
        let relative = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };

        // Consuming `CapturePattern` here is what excludes `.giwri` and `.git`
        // at the first segment: the engine-reserved rejection the definition
        // layer already enforces against configuration is the same rejection
        // the walk reads as "never enter this".
        let pattern = match CapturePattern::new(&relative) {
            Ok(pattern) => pattern,
            Err(CapturePatternError::EngineReserved(_)) => continue,
            Err(source) => {
                return Err(CaptureError::Unlocatable {
                    path: child,
                    source,
                });
            }
        };
        // And this is the only thing a wider policy adds: the nested depths the
        // pattern vocabulary treats as ordinary content. It consumes the same
        // one list rather than restating it.
        if policy.refuses_nested(&name) {
            continue;
        }
        let participation = boundary.participation(&pattern);
        // `Unmapped` is handled exactly as `Excluded` is, because nothing
        // reports the distinction yet: a node the grant does not map is a node
        // this walk neither preserves nor descends, which is what the walk has
        // always done with it.
        if matches!(
            participation,
            NodeDisposition::Excluded { .. } | NodeDisposition::Unmapped
        ) {
            continue;
        }

        if let Some(entry) = observe(
            store,
            host,
            &child,
            &name,
            &relative,
            participation,
            boundary,
            policy,
        )? {
            children.push(entry.child);
            entries.push(entry.entry);
        }
    }

    let populated = !entries.is_empty();
    // Names were sorted before anything was opened, and every entry that
    // survived kept its name, so the record is already in canonical order.
    let record = TreeRecord::new(entries).map_err(unnameable(at))?;
    Ok(Subtree {
        preserved: store.preserve_tree(&record, &children)?,
        populated,
    })
}

/// One observed entry and the proof its child value is durable.
struct Observed {
    entry: TreeEntry,
    child: Preserved,
}

/// Observes one entry through `host`'s descriptor, preserving whatever value it
/// names, or reports that a merely-traversed node contributes nothing.
#[expect(
    clippy::too_many_arguments,
    reason = "the walk's whole state — store, held descriptor, diagnostic path, \
              entry name, project-relative node, this node's participation, the \
              boundary, and the reserved-name policy — is what one observation \
              needs; bundling it into a context struct would hide the fact that \
              only the first three change between an entry and its parent"
)]
fn observe<P: PhysicalObjectStore, B: Boundary + Copy>(
    store: &ContentStore<P>,
    host: &Directory,
    at: &Path,
    name: &str,
    relative: &str,
    participation: NodeDisposition,
    boundary: B,
    policy: ReservedNamePolicy,
) -> Result<Option<Observed>, CaptureError> {
    let entry_name = OsStr::new(name);
    let node = host.inspect(entry_name).map_err(unreadable(at))?;

    match node {
        NodeState::Symlink => leaf(participation, || {
            let target = host.read_symlink(entry_name).map_err(unreadable(at))?;
            let bytes = target.into_vec();
            let child = store.preserve(TreeEntryKind::Symlink.child_domain(), &bytes)?;
            let entry = TreeEntry::symlink(name, &bytes).map_err(unnameable(at))?;
            Ok(Observed { entry, child })
        }),
        NodeState::Directory => {
            let held = host.descend(entry_name).map_err(unreadable(at))?;
            let subtree = preserve_directory(store, &held, at, relative, boundary, policy)?;
            // A directory reached only because an include sits beneath it is not
            // itself selected, so it appears only if something under it does.
            if participation == NodeDisposition::Traverse && !subtree.populated {
                return Ok(None);
            }
            let entry = TreeEntry::new(name, TreeEntryKind::Directory, subtree.preserved.digest())
                .map_err(unnameable(at))?;
            Ok(Some(Observed {
                entry,
                child: subtree.preserved,
            }))
        }
        // The kind `inspect` answered chooses the arm; it does not decide the
        // record. `read_file` resolves the name once and answers with the
        // execute bit and the bytes from that one descriptor, so a file swapped
        // for another file between the classification and the read cannot
        // contribute its mode to one entry and its bytes to another — and a
        // file swapped for something that is not one refuses there rather than
        // being recorded as a file.
        NodeState::File => leaf(participation, || {
            let (bytes, executable) = host.read_file(entry_name).map_err(unreadable(at))?;
            let kind = if executable {
                TreeEntryKind::ExecutableFile
            } else {
                TreeEntryKind::File
            };
            let child = store.preserve(kind.child_domain(), &bytes)?;
            let entry = TreeEntry::new(name, kind, child.digest()).map_err(unnameable(at))?;
            Ok(Observed { entry, child })
        }),
        // `Absent` cannot arrive: `inspect` refuses an entry that is no longer
        // there rather than answering, because a listing that named it and a
        // walk that cannot find it disagree about the state being preserved.
        NodeState::Other | NodeState::Absent => Err(CaptureError::Unrepresentable {
            path: at.to_path_buf(),
        }),
    }
}

/// The refusal an operating-system read failure at `path` becomes.
///
/// Every site that reads the mutable root shares this one constructor rather
/// than restating the variant, so a listing, a metadata call, a link target, and
/// a file's bytes all refuse in exactly the same shape.
fn unreadable(path: &Path) -> impl FnOnce(io::Error) -> CaptureError + use<'_> {
    move |source| CaptureError::Unreadable {
        path: path.to_path_buf(),
        source,
    }
}

/// The refusal a name that cannot name a canonical tree entry becomes.
///
/// Shared for the same reason: the walk asks the tree layer's one name rule
/// before it reads an entry, and asks it again at every point a name reaches a
/// record, and every one of those answers is the same refusal.
fn unnameable(path: &Path) -> impl FnOnce(TreeError) -> CaptureError + use<'_> {
    move |source| CaptureError::Unnameable {
        path: path.to_path_buf(),
        source,
    }
}

/// Observes a leaf only when it participates in its own right.
///
/// Nothing sits beneath a file or a link, so a node reached only on the way to
/// an include has nothing there to reach: `Traverse` contributes no leaf, and
/// the bytes are never read. `Excluded` and `Unmapped` reach here too — a
/// file-valued Capture source hands its own disposition straight over — and all
/// three are answered identically, because a leaf that selects nothing, a leaf
/// that is excluded, and a leaf the grant never mapped contribute the same
/// nothing.
fn leaf(
    participation: NodeDisposition,
    observe: impl FnOnce() -> Result<Observed, CaptureError>,
) -> Result<Option<Observed>, CaptureError> {
    match participation {
        NodeDisposition::Included => observe().map(Some),
        // None of the three selects this leaf: `Traverse` is a way past a node
        // that is not one, `Excluded` is a removal, and `Unmapped` is a node
        // the grant never spoke for. Nothing beneath any of them is read.
        NodeDisposition::Traverse
        | NodeDisposition::Excluded { .. }
        | NodeDisposition::Unmapped => Ok(None),
    }
}

/// Every entry name in the directory `host` holds, in bytewise order, read
/// before any of them is opened. `at` names it for diagnostics only.
fn sorted_names(host: &Directory, at: &Path) -> Result<Vec<String>, CaptureError> {
    let mut names = Vec::new();
    for raw in host.entry_names().map_err(unreadable(at))? {
        let name = raw
            .into_string()
            .map_err(|raw| CaptureError::UnnameableBytes { path: at.join(raw) })?;
        names.push(name);
    }
    // Rust's `String` ordering is already bytewise over UTF-8, which is the
    // order the frozen tree encoding requires.
    names.sort_unstable();
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::ProjectConfig;
    use giwri_store::AssumedDurable;
    use giwri_store::MemoryObjectStore;
    use std::fs;
    use std::os::unix::ffi::OsStrExt as _;
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::net::UnixListener;
    use tempfile::TempDir;

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    fn store() -> Store {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    fn config(capture: &str) -> ProjectConfig {
        ProjectConfig::parse(&format!(
            "giwri_schema = \"0.4.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n{capture}"
        ))
        .expect("the fixture configuration parses")
    }

    fn write(root: &Path, relative: &str, contents: &[u8]) {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the fixture directory is created");
        }
        fs::write(&path, contents).expect("the fixture file is written");
    }

    /// A small project holding every leaf kind, a nested directory, and both
    /// engine-reserved directories.
    fn project() -> TempDir {
        let root = TempDir::new().expect("a temporary root");
        let path = root.path();
        write(path, "README.md", b"readme\n");
        write(path, "run.sh", b"#!/bin/sh\nexit 0\n");
        fs::set_permissions(path.join("run.sh"), fs::Permissions::from_mode(0o755))
            .expect("the fixture is made executable");
        write(path, "src/lib.rs", b"pub fn main() {}\n");
        write(path, "src/generated/table.rs", b"// generated\n");
        write(path, "target/debris.o", b"\0\0");
        std::os::unix::fs::symlink("README.md", path.join("link"))
            .expect("the fixture link is created");
        write(path, ".giwri/store/object", b"engine state");
        write(path, ".git/config", b"[core]\n");
        root
    }

    fn digest_of(store: &Store, root: &Path, capture: &str) -> giwri_domain::ContentDigest {
        let config = config(capture);
        preserve_root(store, root, CaptureBoundary::new(&config.capture))
            .expect("the fixture walks")
            .digest()
    }

    fn names(store: &Store, digest: &giwri_domain::ContentDigest) -> Vec<String> {
        store
            .load_tree(digest)
            .expect("the preserved tree loads")
            .entries()
            .iter()
            .map(|entry| entry.name().to_owned())
            .collect()
    }

    /// Invariant 1: the walk is a function of the tree alone. Two walks agree,
    /// and two different roots holding identical content converge on one
    /// identity — which is also what makes an unchanged subtree keep its digest.
    #[test]
    fn two_walks_of_one_tree_and_two_roots_of_one_content_all_agree() {
        let store = store();
        let root = project();

        let first = digest_of(&store, root.path(), "");
        let second = digest_of(&store, root.path(), "");
        assert_eq!(first, second, "the walk consults nothing that varies");

        let elsewhere = project();
        assert_ne!(root.path(), elsewhere.path());
        assert_eq!(
            digest_of(&store, elsewhere.path(), ""),
            first,
            "content identity does not depend on where the content sits"
        );

        // An unchanged subtree keeps its digest when a sibling changes: that is
        // structure sharing, and it falls out of Merkle identity rather than
        // being arranged here.
        let unchanged = store
            .load_tree(&first)
            .expect("loads")
            .lookup("src")
            .expect("src participates")
            .child()
            .to_owned();
        write(root.path(), "README.md", b"a different readme\n");
        let changed = digest_of(&store, root.path(), "");
        assert_ne!(changed, first);
        assert_eq!(
            store
                .load_tree(&changed)
                .expect("loads")
                .lookup("src")
                .expect("src still participates")
                .child(),
            &unchanged
        );
    }

    /// Invariant 1 again, at the leaf: the executable bit is recorded and is the
    /// only mode information that is, and a link is its unresolved target bytes.
    #[test]
    fn leaf_kinds_record_the_execute_bit_and_the_unresolved_link_target() {
        let store = store();
        let root = project();
        let tree = store
            .load_tree(&digest_of(&store, root.path(), ""))
            .expect("loads");

        assert_eq!(
            tree.lookup("run.sh").expect("present").kind(),
            TreeEntryKind::ExecutableFile
        );
        assert_eq!(
            tree.lookup("README.md").expect("present").kind(),
            TreeEntryKind::File
        );
        let link = tree.lookup("link").expect("present");
        assert_eq!(link.kind(), TreeEntryKind::Symlink);
        assert_eq!(
            link.child(),
            TreeEntry::symlink("link", b"README.md")
                .expect("a valid link")
                .child(),
            "a link is identified by what it points at, textually"
        );

        // Clearing the execute bit changes the kind and therefore the identity,
        // while an ordinary permission change that is not that bit does not.
        let executable = digest_of(&store, root.path(), "");
        fs::set_permissions(
            root.path().join("run.sh"),
            fs::Permissions::from_mode(0o644),
        )
        .expect("the bit is cleared");
        assert_ne!(digest_of(&store, root.path(), ""), executable);
        fs::set_permissions(
            root.path().join("README.md"),
            fs::Permissions::from_mode(0o600),
        )
        .expect("an unrelated mode change");
        assert_eq!(
            digest_of(&store, root.path(), ""),
            digest_of(&store, root.path(), ""),
            "modes other than owner-execute are outside tree identity"
        );
    }

    fn pattern(value: &str) -> CapturePattern {
        CapturePattern::new(value).expect("the fixture pattern is a portable scope")
    }

    fn subtree_digest(
        store: &Store,
        root: &Path,
        source: &str,
        boundary: RefinedBoundary<'_>,
        policy: ReservedNamePolicy,
    ) -> giwri_domain::ContentDigest {
        preserve_subtree(store, root, &pattern(source), boundary, policy)
            .expect("the subtree walks")
            .digest()
    }

    /// Decision 5, pinned: a subtree-anchored walk observes exactly what the
    /// whole-project walk observes under that subtree — same digest, so
    /// byte-for-byte the same entries, verbatim links included.
    #[test]
    fn a_subtree_walk_matches_the_whole_project_walk_restricted_to_it() {
        let store = store();
        let root = project();
        std::os::unix::fs::symlink("../README.md", root.path().join("src").join("up"))
            .expect("the fixture link is created");

        let whole = store
            .load_tree(&digest_of(&store, root.path(), ""))
            .expect("loads");
        let under_src = *whole.lookup("src").expect("present").child();

        let grant = config("");
        let selection = Capture {
            include: Some(vec![pattern("src")]),
            exclude: Vec::new(),
        };
        assert_eq!(
            subtree_digest(
                &store,
                root.path(),
                "src",
                RefinedBoundary::new(&grant.capture, &selection),
                ReservedNamePolicy::FirstSegment,
            ),
            under_src,
            "the subtree walk converges on the very tree the whole-project walk preserved"
        );

        let listed = names(&store, &under_src);
        assert_eq!(listed, ["generated", "lib.rs", "up"]);
        assert_eq!(
            store
                .load_tree(&under_src)
                .expect("loads")
                .lookup("up")
                .expect("present")
                .child(),
            TreeEntry::symlink("up", b"../README.md")
                .expect("a valid link")
                .child(),
            "and a link is still its own target bytes, unresolved"
        );
    }

    /// Decision 5's nested-reserved-name half: `sub/.git` is ordinary content
    /// under the project-anchored policy, and it is the same ordinary content
    /// whether the walk started at the project root or at `sub`.
    #[test]
    fn a_nested_reserved_name_is_content_from_either_anchor_and_gone_at_every_depth() {
        let store = store();
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "sub/.git/config", b"[core]\n");
        write(root.path(), "sub/kept.txt", b"kept\n");
        write(root.path(), ".git/config", b"[core]\n");

        let whole = store
            .load_tree(&digest_of(&store, root.path(), ""))
            .expect("loads");
        assert_eq!(
            names(&store, &digest_of(&store, root.path(), "")),
            ["sub"],
            "the first-segment reserved name is never entered"
        );
        let under_sub = *whole.lookup("sub").expect("present").child();
        assert_eq!(
            names(&store, &under_sub),
            [".git", "kept.txt"],
            "while a nested one is ordinary content"
        );

        let grant = config("");
        let selection = Capture {
            include: Some(vec![pattern("sub")]),
            exclude: Vec::new(),
        };
        let refined = RefinedBoundary::new(&grant.capture, &selection);
        assert_eq!(
            subtree_digest(
                &store,
                root.path(),
                "sub",
                refined,
                ReservedNamePolicy::FirstSegment
            ),
            under_sub,
            "and the subtree-anchored walk agrees with the whole-project walk exactly"
        );

        // The operator-anchored policy is the one that refuses it at depth,
        // which is what a walk anchored above a project needs.
        assert_eq!(
            names(
                &store,
                &subtree_digest(
                    &store,
                    root.path(),
                    "sub",
                    refined,
                    ReservedNamePolicy::EveryDepth
                )
            ),
            ["kept.txt"]
        );
    }

    /// Decision 6, pinned: a source broader than the grant's include yields
    /// exactly the granted part of the subtree — the conjunction traverses to
    /// reach it and takes nothing beside it.
    #[test]
    fn a_source_above_the_grant_yields_exactly_the_granted_part() {
        let store = store();
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "a/b/kept.txt", b"kept\n");
        write(root.path(), "a/c/other.txt", b"other\n");

        let grant = config("[capture]\ninclude = [\"a/b\"]\n");
        let selection = Capture {
            include: Some(vec![pattern("a")]),
            exclude: Vec::new(),
        };
        let digest = subtree_digest(
            &store,
            root.path(),
            "a",
            RefinedBoundary::new(&grant.capture, &selection),
            ReservedNamePolicy::FirstSegment,
        );
        assert_eq!(names(&store, &digest), ["b"], "only the granted part");
        let under_b = *store
            .load_tree(&digest)
            .expect("loads")
            .lookup("b")
            .expect("present")
            .child();
        assert_eq!(names(&store, &under_b), ["kept.txt"]);
    }

    /// A project exclude survives every composition: a selection cannot take
    /// back what the project removed, whichever side of the conjunction asks.
    #[test]
    fn a_project_exclude_survives_every_composition() {
        let store = store();
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "a/secrets/key", b"secret\n");
        write(root.path(), "a/kept.txt", b"kept\n");

        let grant = config("[capture]\nexclude = [\"a/secrets\"]\n");
        for selection in [
            Capture {
                include: Some(vec![pattern("a")]),
                exclude: Vec::new(),
            },
            Capture {
                include: Some(vec![pattern("a"), pattern("a/secrets")]),
                exclude: Vec::new(),
            },
        ] {
            let digest = subtree_digest(
                &store,
                root.path(),
                "a",
                RefinedBoundary::new(&grant.capture, &selection),
                ReservedNamePolicy::FirstSegment,
            );
            assert_eq!(names(&store, &digest), ["kept.txt"]);
        }
    }

    /// The conjunction, asked directly at every pairing, because a composed
    /// predicate that is right in one walk and wrong in another is not a
    /// composition.
    ///
    /// Four states, sixteen pairings. An `Excluded` or `Unmapped` answer on
    /// either side removes the node; only two `Included` answers take it; and
    /// the composed `Excluded` carries the grant's authored reason when the
    /// grant had one, then the selection's.
    #[test]
    fn the_conjunction_answers_every_pairing_of_two_boundaries() {
        use ExcludeIndex::{Authored, EmptyGrant};
        use NodeDisposition::{Excluded, Included, Traverse, Unmapped};
        let by_grant = Excluded { by: Authored(0) };
        let by_selection = Excluded { by: Authored(1) };
        let unauthored = Excluded { by: EmptyGrant };
        for (grant, selection, composed) in [
            (Included, Included, Included),
            (Included, Traverse, Traverse),
            (Included, by_selection, by_selection),
            (Included, Unmapped, unauthored),
            (Traverse, Included, Traverse),
            (Traverse, Traverse, Traverse),
            (Traverse, by_selection, by_selection),
            (Traverse, Unmapped, unauthored),
            (by_grant, Included, by_grant),
            (by_grant, Traverse, by_grant),
            (by_grant, by_selection, by_grant),
            (by_grant, Unmapped, by_grant),
            (Unmapped, Included, unauthored),
            (Unmapped, Traverse, unauthored),
            (Unmapped, by_selection, by_selection),
            (Unmapped, Unmapped, unauthored),
        ] {
            assert_eq!(
                conjoin(grant, selection),
                composed,
                "{grant:?}/{selection:?}"
            );
        }
    }

    /// A composed boundary never answers `Unmapped`: an unmapped node on
    /// either side is excluded by the composition, which is a property of
    /// [`conjoin`] rather than of any particular grant.
    #[test]
    fn a_refined_boundary_never_answers_unmapped() {
        use NodeDisposition::{Excluded, Included, Traverse, Unmapped};
        for grant in [
            Included,
            Traverse,
            Excluded {
                by: ExcludeIndex::Authored(0),
            },
            Unmapped,
        ] {
            for selection in [
                Included,
                Traverse,
                Excluded {
                    by: ExcludeIndex::Authored(0),
                },
                Unmapped,
            ] {
                assert_ne!(conjoin(grant, selection), Unmapped);
            }
        }
    }

    /// A subtree that cannot be opened at all is a refusal naming it, not an
    /// empty tree.
    #[test]
    fn an_unopenable_anchor_is_refused_rather_than_walked_as_empty() {
        let store = store();
        let root = TempDir::new().expect("a temporary root");
        let grant = config("");
        let selection = Capture {
            include: Some(vec![pattern("absent")]),
            exclude: Vec::new(),
        };
        let refused = preserve_subtree(
            &store,
            root.path(),
            &pattern("absent"),
            RefinedBoundary::new(&grant.capture, &selection),
            ReservedNamePolicy::FirstSegment,
        )
        .expect_err("there is no such subtree");
        assert_eq!(refusal(&refused), ("unreadable", true));
        assert!(refused.to_string().contains("absent"));

        let missing = preserve_root(
            &store,
            &root.path().join("absent"),
            CaptureBoundary::new(&grant.capture),
        )
        .expect_err("there is no such root");
        assert_eq!(refusal(&missing), ("unreadable", true));
    }

    /// A link pointing outside the root is captured as its target bytes and is
    /// never followed, so nothing above the root can be dragged in and the walk
    /// cannot wander.
    #[test]
    fn a_link_out_of_the_root_is_captured_as_bytes_rather_than_followed() {
        let store = store();
        let root = TempDir::new().expect("a temporary root");
        let outside = TempDir::new().expect("somewhere else entirely");
        write(outside.path(), "secret.txt", b"not part of the project\n");

        std::os::unix::fs::symlink(
            outside.path().join("secret.txt"),
            root.path().join("escape"),
        )
        .expect("the escaping link is created");
        std::os::unix::fs::symlink("..", root.path().join("upward"))
            .expect("the parent link is created");
        std::os::unix::fs::symlink("nowhere-at-all", root.path().join("dangling"))
            .expect("the dangling link is created");

        let tree = store
            .load_tree(&digest_of(&store, root.path(), ""))
            .expect("loads");
        assert_eq!(
            names(&store, &digest_of(&store, root.path(), "")),
            vec![
                "dangling".to_owned(),
                "escape".to_owned(),
                "upward".to_owned()
            ]
        );
        for name in ["dangling", "escape", "upward"] {
            assert_eq!(
                tree.lookup(name).expect("present").kind(),
                TreeEntryKind::Symlink
            );
        }
        assert_eq!(
            tree.lookup("escape").expect("present").child(),
            TreeEntry::symlink(
                "escape",
                outside.path().join("secret.txt").as_os_str().as_bytes()
            )
            .expect("a valid link")
            .child(),
            "the absolute target is the identity; the file it names is not read"
        );
        assert!(
            !store
                .contains(&giwri_domain::ContentDigest::compute(
                    giwri_domain::DigestDomain::FileContent,
                    b"not part of the project\n",
                ))
                .expect("reads"),
            "nothing outside the root was preserved"
        );
    }

    /// Invariant 2: the engine-reserved directories never participate, and the
    /// definition layer is what refuses to let configuration say otherwise.
    #[test]
    fn the_engine_reserved_directories_are_never_captured_and_never_configurable() {
        let store = store();
        let root = project();

        for capture in ["", "[capture]\ninclude = [\"src/\"]\n"] {
            let listed = names(&store, &digest_of(&store, root.path(), capture));
            assert!(!listed.contains(&".giwri".to_owned()), "{listed:?}");
            assert!(!listed.contains(&".git".to_owned()), "{listed:?}");
        }

        // Attempting to include one is not a boundary this module evaluates: it
        // is a configuration the definition layer refuses outright, which is why
        // there is no second reserved-name check here to keep in agreement.
        for attempt in [".giwri/", ".git/", ".git/config"] {
            assert!(
                ProjectConfig::parse(&format!(
                    "giwri_schema = \"0.4.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"{attempt}\"]\n"
                ))
                .is_err(),
                "{attempt} must not be listable"
            );
        }

        // A `.git` that is not the project root's own is ordinary content: the
        // reserved rule is anchored at the first segment exactly as
        // `CapturePattern` anchors it, so configuration and walk agree.
        write(root.path(), "src/.git/keep", b"a vendored fixture\n");
        let src = store
            .load_tree(&digest_of(&store, root.path(), ""))
            .expect("loads")
            .lookup("src")
            .expect("present")
            .child()
            .to_owned();
        assert!(names(&store, &src).contains(&".git".to_owned()));
        assert!(CapturePattern::new("src/.git").is_ok());
    }

    /// Invariant 3: the four authored configurations, each producing the
    /// boundary the authored-surface schema states.
    #[test]
    fn the_four_authored_boundaries_each_select_what_they_say() {
        let store = store();
        let root = project();

        // Omitted: the whole root minus the reserved paths.
        assert_eq!(
            names(&store, &digest_of(&store, root.path(), "")),
            vec![
                "README.md".to_owned(),
                "link".to_owned(),
                "run.sh".to_owned(),
                "src".to_owned(),
                "target".to_owned(),
            ]
        );

        // An explicitly empty Capture: an intentionally empty project state,
        // which is a real preserved tree rather than nothing at all.
        let empty = digest_of(&store, root.path(), "[capture]\ninclude = []\n");
        assert!(names(&store, &empty).is_empty());
        assert_eq!(
            empty,
            TreeRecord::new([]).expect("the empty record").digest(),
            "an empty Capture is the empty tree, and converges with every other"
        );
        assert_ne!(
            empty,
            digest_of(&store, root.path(), ""),
            "omission and an explicit empty include are different boundaries"
        );

        // Include refined by a narrower exclude, at every level of the walk.
        let refined = digest_of(
            &store,
            root.path(),
            "[capture]\ninclude = [\"src/\", \"README.md\"]\nexclude = [\"src/generated/\"]\n",
        );
        assert_eq!(
            names(&store, &refined),
            vec!["README.md".to_owned(), "src".to_owned()]
        );
        let src = store
            .load_tree(&refined)
            .expect("loads")
            .lookup("src")
            .expect("present")
            .child()
            .to_owned();
        assert_eq!(names(&store, &src), vec!["lib.rs".to_owned()]);

        // An exclude also refines the whole-root default, without an include.
        let defaulted = digest_of(&store, root.path(), "[capture]\nexclude = [\"target/\"]\n");
        assert_eq!(
            names(&store, &defaulted),
            vec![
                "README.md".to_owned(),
                "link".to_owned(),
                "run.sh".to_owned(),
                "src".to_owned(),
            ]
        );
    }

    /// A directory entered only to reach an include beneath it is not itself
    /// selected: it appears when something under it participates and vanishes
    /// when nothing does, rather than being preserved as an empty stub.
    #[test]
    fn a_directory_traversed_to_reach_an_include_appears_only_if_something_does() {
        let store = store();
        let root = project();

        let reached = digest_of(
            &store,
            root.path(),
            "[capture]\ninclude = [\"src/generated/table.rs\"]\n",
        );
        assert_eq!(names(&store, &reached), vec!["src".to_owned()]);
        let src = store
            .load_tree(&reached)
            .expect("loads")
            .lookup("src")
            .expect("present")
            .child()
            .to_owned();
        assert_eq!(names(&store, &src), vec!["generated".to_owned()]);

        // A *selected* directory emptied by an exclude beneath it still
        // participates: the author named that node, and an empty directory is
        // real project content. Only the directories traversed to reach it
        // depend on something being there.
        let emptied = digest_of(
            &store,
            root.path(),
            concat!(
                "[capture]\ninclude = [\"src/generated/\"]\n",
                "exclude = [\"src/generated/table.rs\"]\n",
            ),
        );
        let generated = store
            .load_tree(&emptied)
            .expect("loads")
            .lookup("src")
            .expect("src was traversed to reach the include")
            .child()
            .to_owned();
        assert_eq!(names(&store, &generated), vec!["generated".to_owned()]);
        assert!(
            names(
                &store,
                store
                    .load_tree(&generated)
                    .expect("loads")
                    .lookup("generated")
                    .expect("present")
                    .child()
            )
            .is_empty(),
            "the selected directory survives its exclude as an empty directory"
        );

        // Nothing selected and nothing beneath: the traversed directory is not
        // preserved as a stub, and the root holds nothing.
        let nothing = digest_of(
            &store,
            root.path(),
            "[capture]\ninclude = [\"src/absent/\"]\n",
        );
        assert!(names(&store, &nothing).is_empty());

        // An include naming a file selects the file and not its siblings, and a
        // sibling *file* on the way is never read.
        let one_file = digest_of(
            &store,
            root.path(),
            "[capture]\ninclude = [\"src/lib.rs\"]\n",
        );
        let src = store
            .load_tree(&one_file)
            .expect("loads")
            .lookup("src")
            .expect("present")
            .child()
            .to_owned();
        assert_eq!(names(&store, &src), vec!["lib.rs".to_owned()]);
    }

    /// A boundary that narrows nothing is still a boundary: the walk applies it
    /// and succeeds, and the warning about it is the definition layer's to
    /// report. A useless narrowing is never a rejection.
    #[test]
    fn a_useless_narrowing_captures_and_warns_rather_than_failing() {
        let store = store();
        let root = project();
        let inert = config("[capture]\ninclude = [\"src/\"]\nexclude = [\"docs/\"]\n");

        let warnings = inert.capture.useless_narrowing();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].location(), "capture.exclude[0]");

        let preserved = preserve_root(&store, root.path(), CaptureBoundary::new(&inert.capture))
            .expect("an inert exclude never fails a Capture");
        assert_eq!(
            names(&store, &preserved.digest()),
            vec!["src".to_owned()],
            "the include still selects exactly what it says"
        );

        // An include some exclude swallows whole captures nothing, and is a
        // warning at the include rather than a refusal.
        let swallowed = config("[capture]\ninclude = [\"src/lib.rs\"]\nexclude = [\"src/\"]\n");
        assert_eq!(swallowed.capture.useless_narrowing().len(), 1);
        let empty = preserve_root(
            &store,
            root.path(),
            CaptureBoundary::new(&swallowed.capture),
        )
        .expect("an emptied include never fails a Capture");
        assert!(names(&store, &empty.digest()).is_empty());
    }

    /// Invariant 6: an entry the walk cannot read, name, locate, or represent is
    /// a typed refusal. A tree that silently lacked it would name a project
    /// state that never existed.
    #[test]
    fn an_entry_that_cannot_be_observed_is_refused_rather_than_dropped() {
        let store = store();

        let unreadable = TempDir::new().expect("a temporary root");
        write(unreadable.path(), "secret", b"unreadable\n");
        fs::set_permissions(
            unreadable.path().join("secret"),
            fs::Permissions::from_mode(0o000),
        )
        .expect("the fixture is made unreadable");
        let refused = walk_err(&store, unreadable.path());
        assert_eq!(refusal(&refused), ("unreadable", true));
        assert!(refused.to_string().contains("secret could not be read"));

        // A directory that cannot be listed refuses just as loudly as a file
        // that cannot be read.
        let unlistable = TempDir::new().expect("a temporary root");
        fs::create_dir(unlistable.path().join("closed")).expect("the fixture directory");
        fs::set_permissions(
            unlistable.path().join("closed"),
            fs::Permissions::from_mode(0o000),
        )
        .expect("the fixture is closed");
        let refused = walk_err(&store, unlistable.path());
        assert_eq!(refusal(&refused), ("unreadable", true));
        assert!(refused.to_string().contains("closed could not be read"));
        fs::set_permissions(
            unlistable.path().join("closed"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("the fixture is reopened so the temporary root can be removed");

        // A directory that can be listed but not entered: the names are known
        // and the entries behind them are not, which is still a refusal.
        let unsearchable = TempDir::new().expect("a temporary root");
        fs::create_dir(unsearchable.path().join("listed")).expect("the fixture directory");
        write(unsearchable.path(), "listed/inside", b"x");
        fs::set_permissions(
            unsearchable.path().join("listed"),
            fs::Permissions::from_mode(0o400),
        )
        .expect("the fixture is made unsearchable");
        let refused = walk_err(&store, unsearchable.path());
        assert_eq!(refusal(&refused), ("unreadable", true));
        assert!(refused.to_string().contains("inside could not be read"));
        fs::set_permissions(
            unsearchable.path().join("listed"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("the fixture is reopened so the temporary root can be removed");

        let unnameable = TempDir::new().expect("a temporary root");
        write(unnameable.path(), "bell\u{7}name", b"x");
        let refused = walk_err(&store, unnameable.path());
        assert_eq!(refusal(&refused), ("unnameable", true));
        assert!(refused.to_string().contains("must not contain control"));

        let unlocatable = TempDir::new().expect("a temporary root");
        write(unlocatable.path(), "C:drive", b"x");
        let refused = walk_err(&store, unlocatable.path());
        assert_eq!(refusal(&refused), ("unlocatable", true));
        assert!(refused.to_string().contains("Windows drive prefix"));

        let raw = TempDir::new().expect("a temporary root");
        let invalid = std::ffi::OsStr::from_bytes(b"not\xffutf8");
        fs::write(raw.path().join(invalid), b"x").expect("the fixture is written");
        let refused = walk_err(&store, raw.path());
        assert_eq!(refusal(&refused), ("unnameable_bytes", false));
        assert!(refused.to_string().contains("not valid UTF-8"));

        let odd = TempDir::new().expect("a temporary root");
        let _socket = UnixListener::bind(odd.path().join("socket")).expect("the fixture socket");
        let refused = walk_err(&store, odd.path());
        assert_eq!(refusal(&refused), ("unrepresentable", false));
        assert!(refused.to_string().contains("not a file, executable file"));
    }

    /// Which refusal this is, and whether it carries the cause underneath it.
    ///
    /// Reported as one comparable value so a mismatch says which refusal
    /// actually happened rather than only that the expected one did not.
    fn refusal(error: &CaptureError) -> (&'static str, bool) {
        let named = match error {
            CaptureError::Unreadable { .. } => "unreadable",
            CaptureError::UnnameableBytes { .. } => "unnameable_bytes",
            CaptureError::Unnameable { .. } => "unnameable",
            CaptureError::Unlocatable { .. } => "unlocatable",
            CaptureError::Unrepresentable { .. } => "unrepresentable",
            CaptureError::UnusableSource { .. } => "unusable_source",
            CaptureError::Storage(_) => "storage",
        };
        (named, std::error::Error::source(error).is_some())
    }

    fn walk_err(store: &Store, root: &Path) -> CaptureError {
        let whole_root = config("");
        preserve_root(store, root, CaptureBoundary::new(&whole_root.capture))
            .expect_err("this fixture cannot be observed truthfully")
    }

    /// A leaf reached only because an include names something *below* it has
    /// nothing there to reach, so its bytes are never read.
    #[test]
    fn a_leaf_traversed_toward_an_include_beneath_it_contributes_nothing() {
        let store = store();
        let root = project();

        let through_a_file = digest_of(
            &store,
            root.path(),
            "[capture]\ninclude = [\"README.md/deeper\"]\n",
        );
        assert!(
            names(&store, &through_a_file).is_empty(),
            "a file has nothing beneath it, so the include selects nothing"
        );
        assert_eq!(
            through_a_file,
            TreeRecord::new([]).expect("the empty record").digest()
        );
    }

    /// Preserve is bottom-up because it must be: an interrupted walk leaves
    /// unreferenced residue, never a tree naming content the store cannot
    /// produce. The observer stops the very first leaf, so nothing above it
    /// could have been preserved.
    #[test]
    fn an_interrupted_walk_preserves_no_tree_naming_absent_content() {
        use giwri_store::{DurabilityObservation, FailPoint, RecordingDurability};
        use std::sync::Arc;

        let observer = Arc::new(RecordingDurability::aborting_at(
            FailPoint::BeforeAcknowledgement,
        ));
        let store = ContentStore::observed_by(
            AssumedDurable::new(MemoryObjectStore::new()),
            DurabilityObservation::by(observer.clone()),
        );
        let root = project();
        let config = config("");

        let refused = preserve_root(&store, root.path(), CaptureBoundary::new(&config.capture))
            .expect_err("the observer stops the first Preserve");
        assert_eq!(refusal(&refused), ("storage", true));
        assert!(
            observer
                .reached()
                .contains(&FailPoint::BeforeAcknowledgement)
        );

        // Nothing survived, so in particular no tree survived that could name
        // content the store cannot provide.
        assert!(
            !store
                .contains(&TreeRecord::new([]).expect("the empty record").digest())
                .expect("reads"),
            "no tree was preserved at all"
        );

        // Without the interruption the same walk completes, and every value the
        // root tree names is present.
        let store = self::store();
        let preserved = preserve_root(&store, root.path(), CaptureBoundary::new(&config.capture))
            .expect("the walk completes");
        let tree = store.load_tree(&preserved.digest()).expect("loads");
        let absent: Vec<&str> = tree
            .entries()
            .iter()
            .filter(|entry| !store.contains(entry.child()).expect("reads"))
            .map(giwri_domain::TreeEntry::name)
            .collect();
        assert_eq!(
            absent,
            Vec::<&str>::new(),
            "every value the root tree names is present"
        );
    }

    #[test]
    fn a_root_that_is_not_a_directory_is_an_ordinary_read_refusal() {
        let store = store();
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "file", b"x");
        let refused = walk_err(&store, &root.path().join("file"));
        assert_eq!(refusal(&refused), ("unreadable", true));
    }

    #[test]
    fn a_storage_failure_carries_the_stores_own_error() {
        let error = StoreError::new("somewhere", giwri_store::StoreErrorKind::MissingContent);
        let wrapped = CaptureError::from(error.clone());
        assert_eq!(wrapped.to_string(), error.to_string());
        assert!(std::error::Error::source(&wrapped).is_some());
        assert!(format!("{wrapped:?}").contains("Storage"));
    }

    /// A Capture source names a project-relative node, and that spelling
    /// encodes no kind: `README.md` is as ordinary a source as `src/`. A
    /// file-valued source therefore preserves the single-entry tree it selects
    /// — the one node the source names, under the name it has — instead of
    /// being descended as a directory it never was.
    #[test]
    fn a_file_valued_source_preserves_the_one_entry_tree_it_selects() {
        let store = store();
        let root = project();
        let config = config("");

        for (source, kind, bytes) in [
            ("README.md", TreeEntryKind::File, b"readme\n".to_vec()),
            (
                "run.sh",
                TreeEntryKind::ExecutableFile,
                b"#!/bin/sh\nexit 0\n".to_vec(),
            ),
            (
                "src/lib.rs",
                TreeEntryKind::File,
                b"pub fn main() {}\n".to_vec(),
            ),
        ] {
            let selected = CapturePattern::new(source).expect("the fixture source is a scope");
            let selection = Capture {
                include: Some(vec![selected.clone()]),
                exclude: Vec::new(),
            };
            let preserved = preserve_subtree(
                &store,
                root.path(),
                &selected,
                RefinedBoundary::new(&config.capture, &selection),
                ReservedNamePolicy::FirstSegment,
            )
            .expect("a file-valued source preserves");

            let name = source.rsplit('/').next().expect("a source names a node");
            assert_eq!(
                names(&store, &preserved.digest()),
                vec![name.to_owned()],
                "{source}: the selected node alone, never its siblings"
            );
            let tree = store
                .load_tree(&preserved.digest())
                .expect("the preserved tree loads");
            let entry = tree.lookup(name).expect("the selected node is the entry");
            assert_eq!(
                entry.kind(),
                kind,
                "{source}: the leaf kind is the walk's own"
            );
            assert_eq!(
                store.load(entry.child()).expect("the leaf loads"),
                bytes,
                "{source}: and the bytes are the file's"
            );
        }
    }

    /// A boundary that does not take the file-valued source it was handed
    /// preserves the empty tree, exactly as a wholly excluded directory source
    /// does — and reads no bytes on the way, because a leaf the boundary
    /// refuses is never opened.
    #[test]
    fn a_file_valued_source_the_boundary_refuses_preserves_the_empty_tree() {
        let store = store();
        let root = project();
        let config = config("[capture]\nexclude = [\"README.md\"]\n");
        let source = CapturePattern::new("README.md").expect("the fixture source is a scope");

        let preserved = preserve_subtree(
            &store,
            root.path(),
            &source,
            CaptureBoundary::new(&config.capture),
            ReservedNamePolicy::FirstSegment,
        )
        .expect("the refused source still preserves an observation");

        assert!(
            names(&store, &preserved.digest()).is_empty(),
            "an observation of nothing is still an observation"
        );
        assert!(
            !store
                .contains(&giwri_domain::ContentDigest::compute(
                    giwri_domain::DigestDomain::FileContent,
                    b"readme\n",
                ))
                .expect("reads"),
            "and the refused leaf's bytes were never read"
        );
    }

    /// A source that is neither a directory nor a regular file is refused by
    /// kind. An alias has no boundary value of its own — a Capture Summon
    /// produces a tree or a file matching the source kind — and honouring one
    /// would let path spelling decide which content the project hands over.
    #[test]
    fn a_source_that_is_neither_directory_nor_file_is_refused_by_kind() {
        let store = store();
        let root = project();
        let config = config("");
        let listener = UnixListener::bind(root.path().join("socket")).expect("the fixture socket");
        drop(listener);

        for (source, found) in [("link", NodeState::Symlink), ("socket", NodeState::Other)] {
            let selected = CapturePattern::new(source).expect("the fixture source is a scope");
            let selection = Capture {
                include: Some(vec![selected.clone()]),
                exclude: Vec::new(),
            };
            let refused = preserve_subtree(
                &store,
                root.path(),
                &selected,
                RefinedBoundary::new(&config.capture, &selection),
                ReservedNamePolicy::FirstSegment,
            )
            .expect_err("a source of no publishable kind is refused");

            assert!(
                matches!(&refused, CaptureError::UnusableSource { found: state, .. }
                    if *state == found),
                "{source}: refused by kind: {refused:?}"
            );
            assert!(
                refused.to_string().contains(source),
                "{source}: the refusal names the source: {refused}"
            );
            assert!(
                !refused.to_string().contains("readme"),
                "{source}: and never what the alias points at: {refused}"
            );
            assert_eq!(refusal(&refused), ("unusable_source", false));
        }
    }

    /// A file-valued source the operating system will not let the walk read is
    /// the ordinary read refusal, not an empty tree: a single-entry tree that
    /// named content nobody observed would be a statement about project state
    /// that never happened.
    #[test]
    fn a_file_valued_source_that_cannot_be_read_is_refused_rather_than_emptied() {
        let store = store();
        let root = project();
        let config = config("");
        let sealed = root.path().join("README.md");
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o000))
            .expect("the fixture file is sealed");

        let source = CapturePattern::new("README.md").expect("the fixture source is a scope");
        let selection = Capture {
            include: Some(vec![source.clone()]),
            exclude: Vec::new(),
        };
        let refused = preserve_subtree(
            &store,
            root.path(),
            &source,
            RefinedBoundary::new(&config.capture, &selection),
            ReservedNamePolicy::FirstSegment,
        )
        .expect_err("a sealed source cannot be observed truthfully");

        assert_eq!(refusal(&refused), ("unreadable", true));
        assert!(refused.to_string().contains("README.md"));
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o644)).expect("restored");
    }

    /// Decision 8's no-behaviour-change pin: an exclude that refines an include
    /// rather than emptying it leaves the selection a valid refinement, and it
    /// is the walk — not the validator — that removes the excluded subtree.
    #[test]
    fn a_selection_equal_to_the_grant_still_has_the_grant_exclude_pruned_beneath_it() {
        let store = store();
        let root = project();
        let grant = config("[capture]\ninclude = [\"src/\"]\nexclude = [\"src/generated/\"]\n");
        let selection = Capture {
            include: Some(vec![pattern("src/")]),
            exclude: Vec::new(),
        };
        assert_eq!(
            giwri_grammar::validate_refinement(
                &grant.capture,
                &pattern("src"),
                std::slice::from_ref(&pattern("src/")),
                &[],
            ),
            Ok(()),
            "a selection asking for exactly what the grant grants is a refinement"
        );
        let digest = subtree_digest(
            &store,
            root.path(),
            "src",
            RefinedBoundary::new(&grant.capture, &selection),
            ReservedNamePolicy::FirstSegment,
        );
        assert_eq!(
            names(&store, &digest),
            ["lib.rs"],
            "the grant exclude prunes src/generated even though the selection names all of src"
        );
    }
}

#[cfg(test)]
mod golden_boundary_table {
    use super::{Boundary, CaptureBoundary, RefinedBoundary};
    use giwri_grammar::{Capture, CapturePattern, NodeDisposition};

    /// What the boundaries answered about one node on the `0.4.0` tree,
    /// recorded as a literal before the relation replaced `Participation` and
    /// surviving its retirement as the walk's contract.
    ///
    /// The mapping the relation must reproduce is `Take` to `Included`,
    /// `Traverse` to `Traverse`, and `Skip` to either `Excluded` or `Unmapped`:
    /// the split between those two is new vocabulary, not new behaviour, and
    /// nothing here may tell them apart.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Recorded {
        Take,
        Traverse,
        Skip,
    }

    /// One recorded answer: a grant `include`/`exclude`, an optional narrowing
    /// selection `include`, the node asked about, and what came back.
    type GoldenRow = (
        Option<&'static [&'static str]>,
        &'static [&'static str],
        Option<&'static [&'static str]>,
        &'static str,
        Recorded,
    );

    /// Every grant shape the boundary relation distinguishes — whole-root,
    /// intentionally empty, includes only, excludes only, both, and an exclude
    /// nested inside an include — crossed with no selection and, for every
    /// shape but the empty grant, which nothing can narrow, one narrowing
    /// selection.
    const GOLDEN: &[GoldenRow] = &[
        // whole-root, selection None
        (None, &[], None, "src", Recorded::Take),
        (None, &[], None, "src/lib.rs", Recorded::Take),
        (None, &[], None, "src/generated", Recorded::Take),
        (None, &[], None, "src/generated/table.rs", Recorded::Take),
        (None, &[], None, "docs", Recorded::Take),
        (None, &[], None, "docs/build", Recorded::Take),
        (None, &[], None, "target", Recorded::Take),
        (None, &[], None, "target/debris.o", Recorded::Take),
        (None, &[], None, "other", Recorded::Take),
        // whole-root, selection Some(&["src/generated"])
        (
            None,
            &[],
            Some(&["src/generated"]),
            "src",
            Recorded::Traverse,
        ),
        (
            None,
            &[],
            Some(&["src/generated"]),
            "src/lib.rs",
            Recorded::Skip,
        ),
        (
            None,
            &[],
            Some(&["src/generated"]),
            "src/generated",
            Recorded::Take,
        ),
        (
            None,
            &[],
            Some(&["src/generated"]),
            "src/generated/table.rs",
            Recorded::Take,
        ),
        (None, &[], Some(&["src/generated"]), "docs", Recorded::Skip),
        (
            None,
            &[],
            Some(&["src/generated"]),
            "docs/build",
            Recorded::Skip,
        ),
        (
            None,
            &[],
            Some(&["src/generated"]),
            "target",
            Recorded::Skip,
        ),
        (
            None,
            &[],
            Some(&["src/generated"]),
            "target/debris.o",
            Recorded::Skip,
        ),
        (None, &[], Some(&["src/generated"]), "other", Recorded::Skip),
        // empty grant, selection None
        (Some(&[]), &[], None, "src", Recorded::Skip),
        (Some(&[]), &[], None, "src/lib.rs", Recorded::Skip),
        (Some(&[]), &[], None, "src/generated", Recorded::Skip),
        (
            Some(&[]),
            &[],
            None,
            "src/generated/table.rs",
            Recorded::Skip,
        ),
        (Some(&[]), &[], None, "docs", Recorded::Skip),
        (Some(&[]), &[], None, "docs/build", Recorded::Skip),
        (Some(&[]), &[], None, "target", Recorded::Skip),
        (Some(&[]), &[], None, "target/debris.o", Recorded::Skip),
        (Some(&[]), &[], None, "other", Recorded::Skip),
        // includes only, selection None
        (
            Some(&["src/generated", "docs"]),
            &[],
            None,
            "src",
            Recorded::Traverse,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            None,
            "src/lib.rs",
            Recorded::Skip,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            None,
            "src/generated",
            Recorded::Take,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            None,
            "src/generated/table.rs",
            Recorded::Take,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            None,
            "docs",
            Recorded::Take,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            None,
            "docs/build",
            Recorded::Take,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            None,
            "target",
            Recorded::Skip,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            None,
            "target/debris.o",
            Recorded::Skip,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            None,
            "other",
            Recorded::Skip,
        ),
        // includes only, selection Some(&["src"])
        (
            Some(&["src/generated", "docs"]),
            &[],
            Some(&["src"]),
            "src",
            Recorded::Traverse,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            Some(&["src"]),
            "src/lib.rs",
            Recorded::Skip,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            Some(&["src"]),
            "src/generated",
            Recorded::Take,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            Some(&["src"]),
            "src/generated/table.rs",
            Recorded::Take,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            Some(&["src"]),
            "docs",
            Recorded::Skip,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            Some(&["src"]),
            "docs/build",
            Recorded::Skip,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            Some(&["src"]),
            "target",
            Recorded::Skip,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            Some(&["src"]),
            "target/debris.o",
            Recorded::Skip,
        ),
        (
            Some(&["src/generated", "docs"]),
            &[],
            Some(&["src"]),
            "other",
            Recorded::Skip,
        ),
        // excludes only, selection None
        (None, &["target"], None, "src", Recorded::Take),
        (None, &["target"], None, "src/lib.rs", Recorded::Take),
        (None, &["target"], None, "src/generated", Recorded::Take),
        (
            None,
            &["target"],
            None,
            "src/generated/table.rs",
            Recorded::Take,
        ),
        (None, &["target"], None, "docs", Recorded::Take),
        (None, &["target"], None, "docs/build", Recorded::Take),
        (None, &["target"], None, "target", Recorded::Skip),
        (None, &["target"], None, "target/debris.o", Recorded::Skip),
        (None, &["target"], None, "other", Recorded::Take),
        // excludes only, selection Some(&["src"])
        (None, &["target"], Some(&["src"]), "src", Recorded::Take),
        (
            None,
            &["target"],
            Some(&["src"]),
            "src/lib.rs",
            Recorded::Take,
        ),
        (
            None,
            &["target"],
            Some(&["src"]),
            "src/generated",
            Recorded::Take,
        ),
        (
            None,
            &["target"],
            Some(&["src"]),
            "src/generated/table.rs",
            Recorded::Take,
        ),
        (None, &["target"], Some(&["src"]), "docs", Recorded::Skip),
        (
            None,
            &["target"],
            Some(&["src"]),
            "docs/build",
            Recorded::Skip,
        ),
        (None, &["target"], Some(&["src"]), "target", Recorded::Skip),
        (
            None,
            &["target"],
            Some(&["src"]),
            "target/debris.o",
            Recorded::Skip,
        ),
        (None, &["target"], Some(&["src"]), "other", Recorded::Skip),
        // both, selection None
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            None,
            "src",
            Recorded::Take,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            None,
            "src/lib.rs",
            Recorded::Take,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            None,
            "src/generated",
            Recorded::Take,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            None,
            "src/generated/table.rs",
            Recorded::Take,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            None,
            "docs",
            Recorded::Take,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            None,
            "docs/build",
            Recorded::Skip,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            None,
            "target",
            Recorded::Skip,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            None,
            "target/debris.o",
            Recorded::Skip,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            None,
            "other",
            Recorded::Skip,
        ),
        // both, selection Some(&["src"])
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            Some(&["src"]),
            "src",
            Recorded::Take,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            Some(&["src"]),
            "src/lib.rs",
            Recorded::Take,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            Some(&["src"]),
            "src/generated",
            Recorded::Take,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            Some(&["src"]),
            "src/generated/table.rs",
            Recorded::Take,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            Some(&["src"]),
            "docs",
            Recorded::Skip,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            Some(&["src"]),
            "docs/build",
            Recorded::Skip,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            Some(&["src"]),
            "target",
            Recorded::Skip,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            Some(&["src"]),
            "target/debris.o",
            Recorded::Skip,
        ),
        (
            Some(&["src", "docs"]),
            &["docs/build"],
            Some(&["src"]),
            "other",
            Recorded::Skip,
        ),
        // nested exclude, selection None
        (
            Some(&["src"]),
            &["src/generated"],
            None,
            "src",
            Recorded::Take,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            None,
            "src/lib.rs",
            Recorded::Take,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            None,
            "src/generated",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            None,
            "src/generated/table.rs",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            None,
            "docs",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            None,
            "docs/build",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            None,
            "target",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            None,
            "target/debris.o",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            None,
            "other",
            Recorded::Skip,
        ),
        // nested exclude, selection Some(&["src"])
        (
            Some(&["src"]),
            &["src/generated"],
            Some(&["src"]),
            "src",
            Recorded::Take,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            Some(&["src"]),
            "src/lib.rs",
            Recorded::Take,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            Some(&["src"]),
            "src/generated",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            Some(&["src"]),
            "src/generated/table.rs",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            Some(&["src"]),
            "docs",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            Some(&["src"]),
            "docs/build",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            Some(&["src"]),
            "target",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            Some(&["src"]),
            "target/debris.o",
            Recorded::Skip,
        ),
        (
            Some(&["src"]),
            &["src/generated"],
            Some(&["src"]),
            "other",
            Recorded::Skip,
        ),
    ];

    fn pattern(value: &str) -> CapturePattern {
        CapturePattern::new(value).expect("the fixture pattern is a portable scope")
    }

    fn capture(include: Option<&[&str]>, exclude: &[&str]) -> Capture {
        Capture {
            include: include.map(|entries| entries.iter().map(|e| pattern(e)).collect()),
            exclude: exclude.iter().map(|e| pattern(e)).collect(),
        }
    }

    const fn recorded(answer: NodeDisposition) -> Recorded {
        match answer {
            NodeDisposition::Included => Recorded::Take,
            NodeDisposition::Traverse => Recorded::Traverse,
            NodeDisposition::Excluded { .. } | NodeDisposition::Unmapped => Recorded::Skip,
        }
    }

    #[test]
    fn the_boundaries_answer_the_golden_table() {
        for (include, exclude, selection, node, expected) in GOLDEN {
            let grant = capture(*include, exclude);
            let node = pattern(node);
            let answer = match selection {
                None => CaptureBoundary::new(&grant).participation(&node),
                Some(entries) => {
                    let selection = capture(Some(entries), &[]);
                    RefinedBoundary::new(&grant, &selection).participation(&node)
                }
            };
            assert_eq!(
                recorded(answer),
                *expected,
                "grant include {include:?} exclude {exclude:?}, selection {selection:?}, node {node}"
            );
        }
    }
}
