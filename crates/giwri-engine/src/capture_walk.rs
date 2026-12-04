//! The canonical filesystem walk Capture is built on, with its store-free
//! reader for classifying a project root: mutable directory state in, either
//! one durably preserved [`TreeRecord`] or a [`Classification`] out.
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
//! The shared Capture sink composes the walk and identity with either direct
//! CAS preservation or refusal-safe staging; the classifying sink reads the
//! same boundary decisions without preserving content. This module records
//! nothing, mints no observation identity, and reaches no registry — the fact
//! *about* what a Capture preserved belongs to [`crate::capture`].
//!
//! # Why the walk is deterministic
//!
//! Every name is listed from the descriptor the walk is holding —
//! `Directory::entry_names` — and sorted bytewise before any of them is opened,
//! so the filesystem's arbitrary listing order never reaches either reader.
//! The Capture sink decides the four closed entry kinds by one no-follow
//! inspection and reads bytes and link targets descriptor-relative; its CAS
//! and spool materializers differ only in where child objects are retained.
//! Two walks of one tree therefore produce byte-identical records. The
//! classifying sink uses the same sorted names and boundary answers but reads
//! no file or link contents. No timestamp, inode, owner, or size participates
//! in either answer.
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
//! every file, link, and subtree beneath it already is. The CAS materializer
//! retains that proof discipline; the spool materializer retains the same
//! child-before-parent order in its manifest, then establishes durable proofs
//! only after admission accepts. Recursing depth-first and materializing on the
//! way back up is why neither path can produce a tree naming content it cannot
//! supply.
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
//!
//! # Admission and classification have different readers
//!
//! The admission Capture's storing sink leaves an `Unmapped` node just as it
//! leaves an `Excluded` one: it is not descended, and the shallowest unmapped
//! root is added to [`WalkObservations`]. A socket, fifo, mode-`000` directory
//! or entry removed during a build under such a node therefore cannot refuse
//! admission.
//!
//! `classify_root_at`, the read-only `giwri status` reader, also prunes an
//! `Unmapped` node. It does not enumerate unrelated trees: includes already
//! make their proper ancestors `Traverse`, and excludes beneath an unmapped
//! root are checked by probing only their authored path components. Such a
//! probe reads no file or link contents and never lists siblings. A refusal to
//! inspect or descend a component below an unmapped root is absorbed, leaving
//! descendant grant entries unknown rather than falsely unmatched.

//! # What the readers return
//!
//! Admission returns its preserved tree and keeps only the shallowest
//! unmapped roots in [`WalkObservations`], the observations its caller needs
//! to decide whether admission proceeds. Classification returns no tree and
//! no bytes: its [`Classification`] is a host report with four observations.
//! `included` holds the shallowest included roots, each marked when the
//! [`CaptureBoundary`] says its path is project-reserved and each carrying its
//! shallowest nested excludes with the winning [`ExclusionReason`]; `excluded`
//! holds shallowest excludes beneath no included root, including ones found by
//! targeted probes below unmapped roots; `unmapped` holds only the shallowest
//! unmapped roots; and `unmatched` holds reachable authored grant entries
//! whose exact positions were absent, with [`PatternOrigin`] identifying the
//! table and authored index. `Classification::host_warnings` derives the warning view
//! from those same unmapped and unmatched members, so a caller does not
//! reconstruct either set from rendered text.
//!
//! # Refusals on the classifying traversal
//!
//! The classifying reader raises five of [`CaptureError`]'s eight variants.
//! The table is closed; the last two rows group the storing reader's leaf and
//! persistence sites, none of which the classifier reaches.
//!
//! | Site | Refusal | Relation to the boundary | Classification behavior |
//! | --- | --- | --- | --- |
//! | `Directory::entry_names` | `Unreadable` | Before; it lists the current directory | Propagates at the root and beneath included/traversal nodes. Unmapped subtrees are never listed. Listing `EIO` and descriptor-clone `EMFILE` have no test hook. |
//! | Decode a listed name as UTF-8 | `UnnameableBytes` | Before | Propagates in listed directories; names beneath an unmapped root are not decoded. |
//! | `TreeEntry::check_name` | `Unnameable` | Before | Propagates in listed directories; it is the same name rule `TreeEntry::build` uses. |
//! | `CapturePattern::new` | `Unlocatable` | Before; engine-reserved first segments continue instead | A drive-prefix refusal can occur only at the project root's first segment. |
//! | `Directory::inspect` | `Unreadable` | After | Used only at included/traversal nodes; never used for an unmapped subtree. |
//! | The `Other`/`Absent` kind arm | `Unrepresentable` | After | Used only at included/traversal nodes; unmapped entries remain leaves. |
//! | The storing walk's kind-directed `Directory::descend` | `Unreadable` | After | Used only after inspection at an included/traversal directory. |
//! | Targeted exclusion-path `Directory::observe`/`descend` | `Unreadable` | After | Any refusal below an unmapped root is absorbed; descendant grant entries remain unknown, and no sibling tree is listed. |
//! | `read_symlink` and `read_file` | `Unreadable` | Storing reader, after | The classifying reader opens neither link targets nor file contents. |
//! | Record/name construction, CAS writes, and temporary staging | `Unnameable`, `Storage`, `Staging` | Storing reader, after | The classifying reader constructs no records, stages no payloads, and holds no store. `UnusableSource` belongs to `preserve_subtree_at`, not this root classifier. |
//!
//! None of these refusals is an admission refusal: admission never descends an
//! unmapped node. The status command converts a refusal from this read-only
//! traversal to the ordinary located observation error.

use crate::reserved_name_policy::ReservedNamePolicy;
use giwri_domain::{ContentDigest, DigestDomain, TreeEntry, TreeEntryKind, TreeError, TreeRecord};
use giwri_grammar::{
    Capture, CapturePattern, CapturePatternError, Containment, ExcludeIndex, NodeDisposition,
    ReservedPaths, capture_containment, disposition,
};
use giwri_store::{ContentStore, PhysicalObjectStore, Preserved, StoreError};
use giwri_threshold::anchored_walk::{Directory, NodeState};
use std::ffi::OsStr;
use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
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
    /// Writing or reading the temporary spool for a policy-gated Capture failed.
    Staging(io::Error),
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
            Self::Staging(error) => write!(f, "temporary Capture staging failed: {error}"),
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
            Self::Staging(error) => Some(error),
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
/// The authored answer is [`NodeDisposition`], which `giwri-grammar` states
/// once over each table (`docs/boundary-summon-semantics.md` §3.1). The walk
/// carries [`BoundaryDisposition`] so an exclusion keeps the table its index
/// belongs to after a grant and selection are composed.
pub trait Boundary {
    /// What this boundary says about the node `pattern` names.
    fn participation(&self, pattern: &CapturePattern) -> BoundaryDisposition;
}

/// The source of a removal from a composed Capture boundary.
///
/// An authored index is meaningful only together with the table that owns it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExclusionReason {
    /// The project's maximum grant excluded the node.
    Grant(ExcludeIndex),
    /// The explicit Capture Summon's selection excluded the node.
    Selection(ExcludeIndex),
    /// The grant gave the node no disposition.
    GrantUnmapped,
    /// The selection gave the node no disposition.
    SelectionUnmapped,
}

/// What the engine walk does with one node, retaining exclusion provenance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryDisposition {
    /// Preserve the node and its selected descendants.
    Included,
    /// Descend to reach an included node beneath this one.
    Traverse,
    /// Do not preserve or descend, for the stated reason.
    Excluded { by: ExclusionReason },
    /// The grant did not map this node; report it on admission.
    Unmapped,
}

impl From<NodeDisposition> for BoundaryDisposition {
    fn from(answer: NodeDisposition) -> Self {
        match answer {
            NodeDisposition::Included => Self::Included,
            NodeDisposition::Traverse => Self::Traverse,
            NodeDisposition::Excluded { by } => Self::Excluded {
                by: ExclusionReason::Grant(by),
            },
            NodeDisposition::Unmapped => Self::Unmapped,
        }
    }
}

/// Everything beneath the root, with no authored boundary at all.
///
/// This is the boundary of a walk whose participation question was already
/// settled elsewhere: a `tree` slot observing a view the binding algebra
/// already carved, and the pre-state a Publish preserves before mutating a
/// destination. Neither is reading a project Capture grant, and neither may
/// be narrowed by one.
///
/// It is a boundary rather than an absent one so that "everything" is a thing
/// the walk is *told*, not a value some `Default` happens to mean. The
/// engine-reserved names stay the walk's own concern, a separate parameter at
/// both call sites, exactly as they are under an authored boundary.
#[derive(Debug, Clone, Copy)]
pub struct WholeRoot;

impl Boundary for WholeRoot {
    fn participation(&self, _pattern: &CapturePattern) -> BoundaryDisposition {
        BoundaryDisposition::Included
    }
}

/// The effective Capture boundary, as the walk asks it.
///
/// It holds the authored [`Capture`] and the project-reserved set that grant
/// resolves to, and nothing derived beyond them: the include/exclude algebra
/// is [`disposition`]'s, applied per node, so an exclude refines every level
/// of the walk rather than only the level it was written against.
///
/// The reserved set is the **grant's**, built once where the boundary is and
/// readable back out of it, so a later consumer that needs it beside a
/// boundary reads this one rather than deriving a second copy that could
/// disagree with the one the walk and the record used.
#[derive(Debug, Clone, Copy)]
pub struct CaptureBoundary<'a> {
    capture: &'a Capture,
    reserved: &'a ReservedPaths,
}

impl<'a> CaptureBoundary<'a> {
    /// The boundary `capture` authored, over the project-reserved set
    /// `reserved`.
    #[must_use]
    pub const fn new(capture: &'a Capture, reserved: &'a ReservedPaths) -> Self {
        Self { capture, reserved }
    }

    /// The project-reserved set this boundary was constructed with.
    #[must_use]
    pub const fn reserved(&self) -> &'a ReservedPaths {
        self.reserved
    }

    /// The grammar's answer before the walk adds its exclusion origin.
    fn authored_disposition(&self, pattern: &CapturePattern) -> NodeDisposition {
        disposition(self.capture, self.reserved, pattern)
    }
}

impl Boundary for CaptureBoundary<'_> {
    /// What the boundary says about the node `pattern` names, read from the one
    /// statement of the relation and decided nowhere here.
    fn participation(&self, pattern: &CapturePattern) -> BoundaryDisposition {
        self.authored_disposition(pattern).into()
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
    selection: &'a Capture,
}

impl<'a> RefinedBoundary<'a> {
    /// The boundary `selection` carves out of `grant`.
    ///
    /// `reserved` is the grant's project-reserved set. A selection reserves
    /// nothing of its own: the selection side is always evaluated with an
    /// empty reserved set, so callers cannot widen it by supplying paths.
    #[must_use]
    pub const fn new(
        grant: &'a Capture,
        reserved: &'a ReservedPaths,
        selection: &'a Capture,
    ) -> Self {
        Self {
            grant: CaptureBoundary::new(grant, reserved),
            selection,
        }
    }

    /// The project-reserved set the grant side was constructed with.
    #[must_use]
    pub const fn reserved(&self) -> &'a ReservedPaths {
        self.grant.reserved()
    }
}

impl Boundary for RefinedBoundary<'_> {
    fn participation(&self, pattern: &CapturePattern) -> BoundaryDisposition {
        conjoin(
            self.grant.authored_disposition(pattern),
            disposition(self.selection, &ReservedPaths::empty(), pattern),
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
/// The `Excluded` answer carries its source explicitly: grant before
/// selection when both remove a node, including when both leave it unmapped.
const fn conjoin(grant: NodeDisposition, selection: NodeDisposition) -> BoundaryDisposition {
    match (grant, selection) {
        (NodeDisposition::Excluded { by }, _) => BoundaryDisposition::Excluded {
            by: ExclusionReason::Grant(by),
        },
        (_, NodeDisposition::Excluded { by }) => BoundaryDisposition::Excluded {
            by: ExclusionReason::Selection(by),
        },
        (NodeDisposition::Unmapped, _) => BoundaryDisposition::Excluded {
            by: ExclusionReason::GrantUnmapped,
        },
        (_, NodeDisposition::Unmapped) => BoundaryDisposition::Excluded {
            by: ExclusionReason::SelectionUnmapped,
        },
        (NodeDisposition::Included, NodeDisposition::Included) => BoundaryDisposition::Included,
        _ => BoundaryDisposition::Traverse,
    }
}

/// One included root in the project-root classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncludedRoot {
    /// The project-relative node, in canonical form.
    pub path: String,
    /// Whether the project reserves this path independently of the grant.
    pub reserved: bool,
    /// The shallowest excluded roots beneath this included root.
    pub excluded: Vec<ExcludedRoot>,
}

/// One excluded root, either nested beneath an included root or at the
/// classification's top level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExcludedRoot {
    /// The project-relative node, in canonical form.
    pub path: String,
    /// The authored exclude that removed this node.
    pub by: ExclusionReason,
}

/// Which authored table contains an unmatched Capture pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternOrigin {
    /// An entry in `capture.include`, by authored index.
    Include(usize),
    /// An entry in `capture.exclude`, by authored index.
    Exclude(usize),
}

/// One authored grant entry whose own position was reachable but no host node
/// equalled it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmatchedPattern {
    /// The authored table and position this entry came from.
    pub origin: PatternOrigin,
    /// The entry as authored, including an optional trailing slash.
    pub entry: String,
}

/// What the read-only classifying walk observed beneath a project root.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Classification {
    /// The shallowest included roots, each with its nested excluded roots.
    pub included: Vec<IncludedRoot>,
    /// The shallowest excluded roots that are beneath no included root.
    pub excluded: Vec<ExcludedRoot>,
    /// The shallowest unmapped roots.
    pub unmapped: Vec<String>,
    /// Reachable grant entries that match no host node.
    pub unmatched: Vec<UnmatchedPattern>,
}

/// The storing result for one directory and whether anything participates in
/// it. `populated` stays in the traversal core: it governs whether a
/// traversed-only directory contributes, independent of the sink's result.
struct Subtree<D> {
    directory: D,
    populated: bool,
}

/// The distinction between observing a selected node and stopping at one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VisitAction {
    Observe,
    Prune,
}

/// The one operation-specific result consumer for the shared traversal.
trait Sink {
    type Directory;
    type Node;
    type Accumulator;

    fn accumulator(&mut self) -> &mut Self::Accumulator;
    fn visit(
        &mut self,
        relative: &str,
        pattern: &CapturePattern,
        disposition: BoundaryDisposition,
    ) -> VisitAction;
    fn entered(&mut self, _relative: &str, _disposition: BoundaryDisposition) {}
    fn left(&mut self, _relative: &str) {}
    fn symlink(
        &mut self,
        host: &Directory,
        name: &str,
        at: &Path,
    ) -> Result<Self::Node, CaptureError>;
    fn file(&mut self, host: &Directory, name: &str, at: &Path)
    -> Result<Self::Node, CaptureError>;
    fn directory(
        &mut self,
        name: &str,
        subtree: Self::Directory,
        at: &Path,
    ) -> Result<Self::Node, CaptureError>;
    fn finish_directory(
        &mut self,
        nodes: Vec<Self::Node>,
        at: &Path,
    ) -> Result<Self::Directory, CaptureError>;
}

/// What one walk observed that no per-node question can answer.
///
/// Crate-private and deliberately unexported: the one entry that hands it
/// back is [`preserve_root_at`], the admission Capture uses it, and
/// [`crate::capture`]'s `capture_at` is where it stops — it derives the host
/// warnings from this and passes *those* on, so nothing above `capture_at`
/// ever sees one.
///
/// It holds exactly one member. The included roots, the excludes nested
/// beneath them, the reserved marking and the grant entries no visited node
/// equalled are members a *report* needs, and this walk has no reader for
/// them; they arrive with the report that reads them.
#[derive(Debug, Default)]
pub(crate) struct WalkObservations {
    /// Every project-relative node the walk stopped at because the grant
    /// neither includes nor excludes it, in the order the walk reached them.
    /// Each is the shallowest unmapped node of its own subtree.
    pub(crate) unmapped: Vec<String>,
}

/// One staged object in a Capture that may still be refused by policy.
///
/// Payload bytes live in a private temporary spool until the entire walk has
/// established that admission may proceed. Trees refer only to earlier staged
/// objects, preserving the same bottom-up proof order as [`CasMaterializer`].
enum StagedObject {
    Payload {
        domain: DigestDomain,
        offset: u64,
        length: usize,
    },
    Tree {
        record: TreeRecord,
        children: Vec<usize>,
    },
}

/// A complete, not-yet-persisted Capture tree.
///
/// An admission Capture using `unmapped = "refuse"` walks into this staging
/// value first. Dropping it on refusal discards all observed source bytes
/// without adding them to durable CAS.
pub(crate) struct StagedPreservation {
    spool: File,
    objects: Vec<StagedObject>,
    root: usize,
}

impl StagedPreservation {
    /// Preserves the complete staged tree in child-before-parent order.
    pub(crate) fn preserve<P: PhysicalObjectStore>(
        mut self,
        store: &ContentStore<P>,
    ) -> Result<Preserved, CaptureError> {
        let mut preserved = Vec::with_capacity(self.objects.len());
        for object in self.objects {
            let value = match object {
                StagedObject::Payload {
                    domain,
                    offset,
                    length,
                } => {
                    self.spool
                        .seek(SeekFrom::Start(offset))
                        .map_err(CaptureError::Staging)?;
                    let mut bytes = vec![0; length];
                    self.spool
                        .read_exact(&mut bytes)
                        .map_err(CaptureError::Staging)?;
                    store.preserve(domain, &bytes)?
                }
                StagedObject::Tree { record, children } => {
                    let children = children
                        .into_iter()
                        .map(|index| preserved[index])
                        .collect::<Vec<_>>();
                    store.preserve_tree(&record, &children)?
                }
            };
            preserved.push(value);
        }
        Ok(preserved[self.root])
    }
}

struct CapturedNode<Object> {
    entry: TreeEntry,
    object: Object,
}

/// The directory result types differ because one is already durable and the
/// other is only an index into a not-yet-persisted manifest.
struct StagedDirectory {
    digest: ContentDigest,
    object: usize,
}

/// The storage-specific operations behind the shared Capture sink.
///
/// This is a type-level strategy, not a runtime mode: CAS nodes carry the
/// store's `Preserved` proof, while staged nodes carry manifest indexes. The
/// common sink therefore shares canonical tree construction without allowing
/// an index to masquerade as a durable object.
trait CaptureMaterializer {
    type Object;
    type Directory;

    fn preserve_payload(
        &mut self,
        domain: DigestDomain,
        bytes: &[u8],
    ) -> Result<Self::Object, CaptureError>;
    fn directory_digest(&self, directory: &Self::Directory) -> ContentDigest;
    fn directory_object(&self, directory: Self::Directory) -> Self::Object;
    fn finish_tree(
        &mut self,
        record: TreeRecord,
        children: Vec<Self::Object>,
    ) -> Result<Self::Directory, CaptureError>;
}

/// One traversal result consumer shared by direct-preserve and staged Capture.
struct CaptureSink<Materializer> {
    materializer: Materializer,
    observations: WalkObservations,
}

impl<Materializer> CaptureSink<Materializer> {
    fn new(materializer: Materializer) -> Self {
        Self {
            materializer,
            observations: WalkObservations::default(),
        }
    }

    fn into_parts(self) -> (Materializer, WalkObservations) {
        (self.materializer, self.observations)
    }
}

impl<Materializer: CaptureMaterializer> Sink for CaptureSink<Materializer> {
    type Directory = Materializer::Directory;
    type Node = CapturedNode<Materializer::Object>;
    type Accumulator = WalkObservations;

    fn accumulator(&mut self) -> &mut Self::Accumulator {
        &mut self.observations
    }

    fn visit(
        &mut self,
        relative: &str,
        _pattern: &CapturePattern,
        disposition: BoundaryDisposition,
    ) -> VisitAction {
        match disposition {
            BoundaryDisposition::Unmapped => {
                self.observations.unmapped.push(relative.to_owned());
                VisitAction::Prune
            }
            BoundaryDisposition::Excluded { .. } => VisitAction::Prune,
            BoundaryDisposition::Included | BoundaryDisposition::Traverse => VisitAction::Observe,
        }
    }

    fn symlink(
        &mut self,
        host: &Directory,
        name: &str,
        at: &Path,
    ) -> Result<Self::Node, CaptureError> {
        let target = host
            .read_symlink(OsStr::new(name))
            .map_err(unreadable(at))?;
        let bytes = target.into_vec();
        let entry = TreeEntry::symlink(name, &bytes).map_err(unnameable(at))?;
        let object = self
            .materializer
            .preserve_payload(TreeEntryKind::Symlink.child_domain(), &bytes)?;
        Ok(CapturedNode { entry, object })
    }

    fn file(
        &mut self,
        host: &Directory,
        name: &str,
        at: &Path,
    ) -> Result<Self::Node, CaptureError> {
        let (bytes, executable) = host.read_file(OsStr::new(name)).map_err(unreadable(at))?;
        let kind = if executable {
            TreeEntryKind::ExecutableFile
        } else {
            TreeEntryKind::File
        };
        let digest = ContentDigest::compute(kind.child_domain(), &bytes);
        let entry = TreeEntry::new(name, kind, digest).map_err(unnameable(at))?;
        let object = self
            .materializer
            .preserve_payload(kind.child_domain(), &bytes)?;
        Ok(CapturedNode { entry, object })
    }

    fn directory(
        &mut self,
        name: &str,
        subtree: Self::Directory,
        at: &Path,
    ) -> Result<Self::Node, CaptureError> {
        let digest = self.materializer.directory_digest(&subtree);
        let entry =
            TreeEntry::new(name, TreeEntryKind::Directory, digest).map_err(unnameable(at))?;
        let object = self.materializer.directory_object(subtree);
        Ok(CapturedNode { entry, object })
    }

    fn finish_directory(
        &mut self,
        nodes: Vec<Self::Node>,
        at: &Path,
    ) -> Result<Self::Directory, CaptureError> {
        let (entries, children): (Vec<_>, Vec<_>) = nodes
            .into_iter()
            .map(|node| (node.entry, node.object))
            .unzip();
        let record = TreeRecord::new(entries).map_err(unnameable(at))?;
        self.materializer.finish_tree(record, children)
    }
}

/// Immediate materialization into the authoritative content store.
struct CasMaterializer<'store, P: PhysicalObjectStore> {
    store: &'store ContentStore<P>,
}

impl<P: PhysicalObjectStore> CaptureMaterializer for CasMaterializer<'_, P> {
    type Object = Preserved;
    type Directory = Preserved;

    fn preserve_payload(
        &mut self,
        domain: DigestDomain,
        bytes: &[u8],
    ) -> Result<Self::Object, CaptureError> {
        Ok(self.store.preserve(domain, bytes)?)
    }

    fn directory_digest(&self, directory: &Self::Directory) -> ContentDigest {
        directory.digest()
    }

    fn directory_object(&self, directory: Self::Directory) -> Self::Object {
        directory
    }

    fn finish_tree(
        &mut self,
        record: TreeRecord,
        children: Vec<Self::Object>,
    ) -> Result<Self::Directory, CaptureError> {
        Ok(self.store.preserve_tree(&record, &children)?)
    }
}

/// The admission reader used when unmapped policy may still refuse the walk.
/// Payload bytes go to an unlinked spool and tree metadata to an in-memory
/// manifest; the caller preserves them only after the policy check accepts.
struct SpoolMaterializer {
    spool: File,
    objects: Vec<StagedObject>,
}

impl SpoolMaterializer {
    fn new() -> Result<Self, CaptureError> {
        Ok(Self {
            spool: tempfile::tempfile().map_err(CaptureError::Staging)?,
            objects: Vec::new(),
        })
    }

    fn stage_payload(&mut self, domain: DigestDomain, bytes: &[u8]) -> Result<usize, CaptureError> {
        let offset = self
            .spool
            .seek(SeekFrom::End(0))
            .map_err(CaptureError::Staging)?;
        self.spool.write_all(bytes).map_err(CaptureError::Staging)?;
        let object = self.objects.len();
        self.objects.push(StagedObject::Payload {
            domain,
            offset,
            length: bytes.len(),
        });
        Ok(object)
    }

    fn finish(self, root: usize) -> StagedPreservation {
        StagedPreservation {
            spool: self.spool,
            objects: self.objects,
            root,
        }
    }
}

impl CaptureMaterializer for SpoolMaterializer {
    type Object = usize;
    type Directory = StagedDirectory;

    fn preserve_payload(
        &mut self,
        domain: DigestDomain,
        bytes: &[u8],
    ) -> Result<Self::Object, CaptureError> {
        self.stage_payload(domain, bytes)
    }

    fn directory_digest(&self, directory: &Self::Directory) -> ContentDigest {
        directory.digest
    }

    fn directory_object(&self, directory: Self::Directory) -> Self::Object {
        directory.object
    }

    fn finish_tree(
        &mut self,
        record: TreeRecord,
        children: Vec<Self::Object>,
    ) -> Result<Self::Directory, CaptureError> {
        let digest = record.digest();
        let object = self.objects.len();
        self.objects.push(StagedObject::Tree { record, children });
        Ok(StagedDirectory { digest, object })
    }
}

#[derive(Debug)]
struct ClassificationFrame {
    path: String,
    included_root: Option<usize>,
}

/// The store-free reader: it keeps the classification and never opens a
/// selected file or reads a link target.
struct ClassificationSink<'a> {
    capture: &'a Capture,
    reserved: &'a ReservedPaths,
    report: Classification,
    frames: Vec<ClassificationFrame>,
    matched_includes: Vec<bool>,
    matched_excludes: Vec<bool>,
    unreachable_includes: Vec<bool>,
    unreachable_excludes: Vec<bool>,
}

fn is_at_or_below(scope: &CapturePattern, node: &CapturePattern) -> bool {
    matches!(
        capture_containment(scope, node),
        Some(Containment::Equal | Containment::Contains)
    )
}

impl<'a> ClassificationSink<'a> {
    fn new(boundary: &'a CaptureBoundary<'_>) -> Self {
        Self {
            capture: boundary.capture,
            reserved: boundary.reserved(),
            report: Classification::default(),
            frames: Vec::new(),
            matched_includes: vec![false; boundary.capture.include.len()],
            matched_excludes: vec![false; boundary.capture.exclude.len()],
            unreachable_includes: vec![false; boundary.capture.include.len()],
            unreachable_excludes: vec![false; boundary.capture.exclude.len()],
        }
    }

    fn included_root(&self) -> Option<usize> {
        self.frames.last().and_then(|frame| frame.included_root)
    }

    fn is_reserved(&self, pattern: &CapturePattern) -> bool {
        self.reserved.paths().iter().any(|scope| {
            matches!(
                capture_containment(scope, pattern),
                Some(Containment::Equal | Containment::Contains)
            )
        })
    }

    fn record_matches(&mut self, pattern: &CapturePattern) {
        for (matched, entry) in self.matched_includes.iter_mut().zip(&self.capture.include) {
            if capture_containment(entry, pattern) == Some(Containment::Equal) {
                *matched = true;
            }
        }
        for (matched, entry) in self.matched_excludes.iter_mut().zip(&self.capture.exclude) {
            if capture_containment(entry, pattern) == Some(Containment::Equal) {
                *matched = true;
            }
        }
    }

    /// Marks only descendants: the entry at `pattern` was already compared
    /// with its authored entries before this prune was reported.
    fn mark_unreachable_descendants(&mut self, pattern: &CapturePattern) {
        for (blocked, entry) in self
            .unreachable_includes
            .iter_mut()
            .zip(&self.capture.include)
        {
            if capture_containment(pattern, entry) == Some(Containment::Contains) {
                *blocked = true;
            }
        }
        for (blocked, entry) in self
            .unreachable_excludes
            .iter_mut()
            .zip(&self.capture.exclude)
        {
            if capture_containment(pattern, entry) == Some(Containment::Contains) {
                *blocked = true;
            }
        }
    }

    fn mark_unreachable_at_or_below(&mut self, pattern: &CapturePattern) {
        for (blocked, entry) in self
            .unreachable_includes
            .iter_mut()
            .zip(&self.capture.include)
        {
            *blocked |= is_at_or_below(pattern, entry);
        }
        for (blocked, entry) in self
            .unreachable_excludes
            .iter_mut()
            .zip(&self.capture.exclude)
        {
            *blocked |= is_at_or_below(pattern, entry);
        }
    }

    /// Resolves exclusion entries beneath unmapped roots by probing only their
    /// authored path components, never by recursively listing unrelated trees.
    fn resolve_unmapped_excludes(&mut self, anchor: &Directory, boundary: CaptureBoundary<'_>) {
        for index in 0..self.capture.exclude.len() {
            if self.matched_excludes[index] || self.unreachable_excludes[index] {
                continue;
            }
            let exclusion = self.capture.exclude[index].clone();
            if !self.has_unmapped_ancestor(&exclusion) {
                continue;
            }
            self.probe_exclusion_path(anchor, boundary, &exclusion);
        }
    }

    fn has_unmapped_ancestor(&self, pattern: &CapturePattern) -> bool {
        self.report.unmapped.iter().any(|path| {
            let root = CapturePattern::new(path)
                .expect("an unmapped root was already accepted as a Capture pattern");
            capture_containment(&root, pattern) == Some(Containment::Contains)
        })
    }

    fn probe_exclusion_path(
        &mut self,
        anchor: &Directory,
        boundary: CaptureBoundary<'_>,
        exclusion: &CapturePattern,
    ) {
        self.probe_exclusion_path_with(anchor, boundary, exclusion, |parent, name| {
            parent.observe(name)
        });
    }

    /// The observation seam is kept separate so a refusal after descending a
    /// component can be exercised deterministically without a chmod race.
    fn probe_exclusion_path_with(
        &mut self,
        anchor: &Directory,
        boundary: CaptureBoundary<'_>,
        exclusion: &CapturePattern,
        mut observe: impl FnMut(&Directory, &OsStr) -> io::Result<NodeState>,
    ) {
        let segments = exclusion.path().as_str().split('/').collect::<Vec<_>>();
        let mut prefix = Vec::with_capacity(segments.len());
        let mut current = None;

        for segment in &segments {
            prefix.push(*segment);
            let relative = prefix.join("/");
            let pattern = CapturePattern::new(&relative)
                .expect("a prefix of an authored Capture exclusion is portable");
            let parent = current.as_ref().unwrap_or(anchor);
            let state = match observe(parent, OsStr::new(segment)) {
                Ok(NodeState::Absent) => {
                    // A node already listed as an unmapped root may vanish
                    // before this targeted probe. Its descendants were not
                    // observed, so they are unknown rather than unmatched.
                    if self.report.unmapped.iter().any(|path| path == &relative) {
                        self.mark_unreachable_descendants(&pattern);
                    }
                    break;
                }
                Ok(state) => state,
                Err(_) => {
                    // As with the former list-only descent, a host refusal
                    // below an unmapped node is absorbed and suppresses claims
                    // about the inaccessible subtree.
                    self.mark_unreachable_at_or_below(&pattern);
                    break;
                }
            };

            self.record_matches(&pattern);
            match boundary.participation(&pattern) {
                BoundaryDisposition::Excluded { by } => {
                    self.record_excluded(&relative, by);
                    self.mark_unreachable_descendants(&pattern);
                    break;
                }
                BoundaryDisposition::Included
                | BoundaryDisposition::Traverse
                | BoundaryDisposition::Unmapped => {}
            }

            if state != NodeState::Directory {
                self.mark_unreachable_descendants(&pattern);
                break;
            }
            if let Ok(descended) = parent.descend(OsStr::new(segment)) {
                current = Some(descended);
            } else {
                self.mark_unreachable_descendants(&pattern);
                break;
            }
        }
    }

    fn record_excluded(&mut self, path: &str, by: ExclusionReason) {
        self.report.excluded.push(ExcludedRoot {
            path: path.to_owned(),
            by,
        });
    }

    fn finish(mut self) -> Classification {
        // An explicitly empty grant is the complete answer: its excludes do
        // not become host questions merely because the root was listed.
        if !self.capture.include.is_empty() {
            for (index, entry) in self.capture.include.iter().enumerate() {
                if !self.matched_includes[index] && !self.unreachable_includes[index] {
                    self.report.unmatched.push(UnmatchedPattern {
                        origin: PatternOrigin::Include(index),
                        entry: entry.to_authored(),
                    });
                }
            }
            for (index, entry) in self.capture.exclude.iter().enumerate() {
                if !self.matched_excludes[index] && !self.unreachable_excludes[index] {
                    self.report.unmatched.push(UnmatchedPattern {
                        origin: PatternOrigin::Exclude(index),
                        entry: entry.to_authored(),
                    });
                }
            }
        }
        self.report
    }
}

impl Sink for ClassificationSink<'_> {
    type Directory = ();
    type Node = ();
    type Accumulator = Classification;

    fn accumulator(&mut self) -> &mut Self::Accumulator {
        &mut self.report
    }

    fn visit(
        &mut self,
        relative: &str,
        pattern: &CapturePattern,
        disposition: BoundaryDisposition,
    ) -> VisitAction {
        // Equality is recorded before the core prunes an excluded subtree, so
        // an authored entry at the node itself is not mistaken for one hidden
        // beneath it.
        self.record_matches(pattern);

        match disposition {
            BoundaryDisposition::Included => {
                if self.included_root().is_none() {
                    self.report.included.push(IncludedRoot {
                        path: relative.to_owned(),
                        reserved: self.is_reserved(pattern),
                        excluded: Vec::new(),
                    });
                    // `entered` recognizes this root by exact path equality;
                    // it does not infer nesting from path prefixes.
                }
                VisitAction::Observe
            }
            BoundaryDisposition::Traverse => VisitAction::Observe,
            BoundaryDisposition::Excluded { by } => {
                let excluded = ExcludedRoot {
                    path: relative.to_owned(),
                    by,
                };
                if let Some(root) = self.included_root() {
                    self.report.included[root].excluded.push(excluded);
                } else {
                    self.report.excluded.push(excluded);
                }
                self.mark_unreachable_descendants(pattern);
                VisitAction::Prune
            }
            BoundaryDisposition::Unmapped => {
                self.report.unmapped.push(relative.to_owned());
                VisitAction::Prune
            }
        }
    }

    fn entered(&mut self, relative: &str, _disposition: BoundaryDisposition) {
        let parent_root = self.included_root();
        let own_root = self
            .report
            .included
            .iter()
            .position(|root| root.path == relative);
        self.frames.push(ClassificationFrame {
            path: relative.to_owned(),
            included_root: own_root.or(parent_root),
        });
    }

    fn left(&mut self, relative: &str) {
        let frame = self
            .frames
            .pop()
            .expect("every descended directory is left");
        debug_assert_eq!(frame.path, relative);
    }

    fn symlink(
        &mut self,
        _host: &Directory,
        _name: &str,
        _at: &Path,
    ) -> Result<Self::Node, CaptureError> {
        Ok(())
    }

    fn file(
        &mut self,
        _host: &Directory,
        _name: &str,
        _at: &Path,
    ) -> Result<Self::Node, CaptureError> {
        Ok(())
    }

    fn directory(
        &mut self,
        _name: &str,
        _subtree: Self::Directory,
        _at: &Path,
    ) -> Result<Self::Node, CaptureError> {
        Ok(())
    }

    fn finish_directory(
        &mut self,
        _nodes: Vec<Self::Node>,
        _at: &Path,
    ) -> Result<Self::Directory, CaptureError> {
        Ok(())
    }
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
    // The accumulator is constructed, threaded and discarded: this entry
    // preserves and returns, and a caller that wants what the walk observed
    // about the grant wants the admission entry below.
    let mut sink = CaptureSink::new(CasMaterializer { store });
    preserve_directory(&mut sink, anchor, at, "", boundary, policy).map(|subtree| subtree.directory)
}

/// [`preserve_root`] against an anchor the caller already holds, and what the
/// walk observed about the grant while it ran.
///
/// The project-anchored spelling of [`preserve_anchored_at`]: the policy a
/// project's own root is walked under is not a caller's choice.
///
/// This is the **admission** entry, and it is the one place [`WalkObservations`]
/// leaves the walk. It drives the core itself rather than delegating to
/// [`preserve_anchored_at`], which keeps its own return and its own callers: a
/// second root entry would be a second place for one piece of bookkeeping to
/// drift.
///
/// # Errors
///
/// The refusals [`preserve_anchored_at`] returns.
pub fn preserve_root_at<P: PhysicalObjectStore, B: Boundary + Copy>(
    store: &ContentStore<P>,
    anchor: &Directory,
    at: &Path,
    boundary: B,
) -> Result<(Preserved, WalkObservations), CaptureError> {
    let mut sink = CaptureSink::new(CasMaterializer { store });
    let subtree = preserve_directory(
        &mut sink,
        anchor,
        at,
        "",
        boundary,
        ReservedNamePolicy::FirstSegment,
    )?;
    let (_, observations) = sink.into_parts();
    Ok((subtree.directory, observations))
}

/// Walks an admission root into temporary staging without preserving objects
/// in CAS. Payload bytes are spooled to an unlinked temporary file; tree
/// metadata stays in memory.
///
/// The caller preserves the returned tree only after deciding that policy allows
/// admission. In particular, dropping it when `unmapped = "refuse"` applies
/// leaves the content store untouched.
pub(crate) fn stage_root_at<B: Boundary + Copy>(
    anchor: &Directory,
    at: &Path,
    boundary: B,
) -> Result<(StagedPreservation, WalkObservations), CaptureError> {
    let mut sink = CaptureSink::new(SpoolMaterializer::new()?);
    let subtree = preserve_directory(
        &mut sink,
        anchor,
        at,
        "",
        boundary,
        ReservedNamePolicy::FirstSegment,
    )?;
    let root = subtree.directory.object;
    let (materializer, observations) = sink.into_parts();
    Ok((materializer.finish(root), observations))
}

/// Classifies the project-relative entries beneath the held project root
/// against its Capture grant, without preserving or reading file contents.
///
/// The classifying reader shares the canonical traversal with admission. It
/// prunes unmapped nodes and only probes authored exclusion paths beneath them;
/// it never lists unrelated names or reads file/link contents. `at` is used
/// for locating refusals only; the walk resolves every entry through `anchor`.
///
/// # Errors
///
/// Returns [`CaptureError`] when the root listing or a reachable name cannot
/// be decoded, named or classified, or when an included/traversal node cannot
/// be observed truthfully.
pub fn classify_root_at(
    anchor: &Directory,
    at: &Path,
    boundary: CaptureBoundary<'_>,
) -> Result<Classification, CaptureError> {
    let mut sink = ClassificationSink::new(&boundary);
    let _ = preserve_directory(
        &mut sink,
        anchor,
        at,
        "",
        boundary,
        ReservedNamePolicy::FirstSegment,
    )?;
    sink.resolve_unmapped_excludes(anchor, boundary);
    Ok(sink.finish())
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
    let mut sink = CaptureSink::new(CasMaterializer { store });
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
            preserve_directory(&mut sink, &within, &at, node, boundary, policy)
                .map(|subtree| subtree.directory)
        }
        // A file-valued source preserves the single-entry tree it selects. The
        // observation is the walk's own — same kind vocabulary, same execute
        // bit, same refusals — so a file reached as a source and the same file
        // reached as an entry of its parent preserve identically; only which
        // tree names it differs.
        NodeState::File => {
            let observed = observe(
                &mut sink,
                held,
                &at,
                name,
                node,
                boundary.participation(prefix),
                boundary,
                policy,
            )?;
            sink.finish_directory(observed.into_iter().collect(), &at)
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
fn preserve_directory<S: Sink, B: Boundary + Copy>(
    sink: &mut S,
    host: &Directory,
    at: &Path,
    prefix: &str,
    boundary: B,
    policy: ReservedNamePolicy,
) -> Result<Subtree<S::Directory>, CaptureError> {
    // The associated accumulator is owned by the reader, not the traversal;
    // each public entry decides whether to return it.
    let _ = sink.accumulator();
    let mut nodes = Vec::new();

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
        match sink.visit(&relative, &pattern, participation) {
            VisitAction::Prune => continue,
            VisitAction::Observe => {}
        }

        if let Some(entry) = observe(
            sink,
            host,
            &child,
            &name,
            &relative,
            participation,
            boundary,
            policy,
        )? {
            nodes.push(entry);
        }
    }

    let populated = !nodes.is_empty();
    // Names were sorted before anything was opened, and every entry that
    // survived kept its name, so the record is already in canonical order.
    Ok(Subtree {
        directory: sink.finish_directory(nodes, at)?,
        populated,
    })
}

/// Observes one entry through `host`'s descriptor, asking its reader to retain
/// the value or classify it without reading its contents.
#[expect(
    clippy::too_many_arguments,
    reason = "the walk's whole state — sink, held descriptor, \
              diagnostic path, entry name, project-relative node, this node's \
              participation, the boundary, and the reserved-name policy — is \
              what one observation needs; bundling the rest into a second \
              context struct would hide the fact that only the first three \
              change between an entry and its parent"
)]
fn observe<S: Sink, B: Boundary + Copy>(
    sink: &mut S,
    host: &Directory,
    at: &Path,
    name: &str,
    relative: &str,
    participation: BoundaryDisposition,
    boundary: B,
    policy: ReservedNamePolicy,
) -> Result<Option<S::Node>, CaptureError> {
    let entry_name = OsStr::new(name);
    let node = host.inspect(entry_name).map_err(unreadable(at))?;

    match node {
        NodeState::Symlink => leaf(participation, || sink.symlink(host, name, at)),
        NodeState::Directory => {
            let held = host.descend(entry_name).map_err(unreadable(at))?;
            sink.entered(relative, participation);
            let subtree = preserve_directory(sink, &held, at, relative, boundary, policy);
            sink.left(relative);
            let subtree = subtree?;
            // A directory reached only because an include sits beneath it is not
            // itself selected, so it appears only if something under it does.
            if participation == BoundaryDisposition::Traverse && !subtree.populated {
                return Ok(None);
            }
            sink.directory(name, subtree.directory, at).map(Some)
        }
        NodeState::File => leaf(participation, || sink.file(host, name, at)),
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
fn leaf<T>(
    participation: BoundaryDisposition,
    observe: impl FnOnce() -> Result<T, CaptureError>,
) -> Result<Option<T>, CaptureError> {
    match participation {
        BoundaryDisposition::Included => observe().map(Some),
        // None of the three selects this leaf: `Traverse` is a way past a node
        // that is not one, `Excluded` is a removal, and `Unmapped` is a node
        // the grant never spoke for. Nothing beneath any of them is read.
        BoundaryDisposition::Traverse
        | BoundaryDisposition::Excluded { .. }
        | BoundaryDisposition::Unmapped => Ok(None),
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

    #[path = "../tests/differential.rs"]
    mod differential;

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    fn store() -> Store {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    /// Every top-level entry this module's fixture roots build, as one
    /// grant.
    ///
    /// Under the allowlist there is no "everything", so the tests whose
    /// subject is *not* the boundary say so once here rather than fifty
    /// times at their call sites. The set is measured from the roots the
    /// module actually constructs — `project()`, the nested-reserved root,
    /// the escaping-link root, and the two sockets — and an include entry
    /// naming nothing on a given root is inert, which is what lets one set
    /// serve every root. `socket` must be named or the walk never reaches the
    /// node whose kind two tests exist to see refused. `giwri.toml` is not
    /// named: it is project-reserved and captured without being listed.
    const EVERY_FIXTURE_ENTRY: &str = concat!(
        "[capture]\ninclude = [",
        "\"README.md\", \"a\", \"dangling\", \"escape\", \"file\", \"link\", ",
        "\"run.sh\", \"secret\", \"secret.txt\", \"socket\", \"src\", \"sub\", ",
        "\"target\", \"up\", \"upward\"",
        "]\n"
    );

    fn config(capture: &str) -> ProjectConfig {
        let capture = if capture.is_empty() {
            EVERY_FIXTURE_ENTRY
        } else {
            capture
        };
        ProjectConfig::parse(&format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n{capture}", giwri_schema_version = giwri_grammar::SCHEMA_VERSION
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
        let reserved = ReservedPaths::from(&config);
        preserve_root(
            store,
            root,
            CaptureBoundary::new(&config.capture, &reserved),
        )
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

    #[test]
    fn refusal_staging_preserves_granted_symlinks_and_executable_files_only_after_policy_check() {
        let store = store();
        let root = TempDir::new().expect("a temporary root");
        std::os::unix::fs::symlink("destination", root.path().join("link"))
            .expect("the fixture link is created");
        write(root.path(), "run.sh", b"#!/bin/sh\nexit 0\n");
        fs::set_permissions(
            root.path().join("run.sh"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("the fixture is made executable");
        write(root.path(), "ignored/cache", b"excluded\n");
        let config =
            config("[capture]\ninclude = [\"link\", \"run.sh\"]\nexclude = [\"ignored/\"]\n");
        let reserved = ReservedPaths::from(&config);
        let boundary = CaptureBoundary::new(&config.capture, &reserved);
        let anchor = Directory::open(root.path()).expect("the fixture root opens");

        let (staged, observations) =
            stage_root_at(&anchor, root.path(), boundary).expect("the source stages");
        assert_eq!(observations.unmapped, [] as [std::string::String; 0]);
        let preserved = staged
            .preserve(&store)
            .expect("the clean staged tree is preserved child-before-parent");

        let tree = store
            .load_tree(&preserved.digest())
            .expect("the preserved tree loads");
        let link = tree.lookup("link").expect("the granted symlink is present");
        assert_eq!(link.kind(), TreeEntryKind::Symlink);
        assert_eq!(
            store.load(link.child()).expect("the link target loads"),
            b"destination"
        );

        let executable = tree
            .lookup("run.sh")
            .expect("the granted executable file is present");
        assert_eq!(executable.kind(), TreeEntryKind::ExecutableFile);
        assert_eq!(
            store
                .load(executable.child())
                .expect("the executable loads"),
            b"#!/bin/sh\nexit 0\n"
        );
        assert!(
            tree.lookup("ignored").is_none(),
            "excluded content is pruned"
        );
    }

    #[test]
    fn direct_and_staged_materializers_build_the_same_tree() {
        let direct_store = store();
        let staged_store = store();
        let root = project();
        let anchor = Directory::open(root.path()).expect("the fixture root opens");

        let direct = preserve_root(&direct_store, root.path(), WholeRoot)
            .expect("the direct materializer preserves the fixture");
        let (staged, observations) =
            stage_root_at(&anchor, root.path(), WholeRoot).expect("the staged walk completes");

        assert_eq!(observations.unmapped, [] as [std::string::String; 0]);
        assert!(
            staged_store.physical_objects().is_empty(),
            "staging computes the same tree without persisting before acceptance"
        );
        let staged = staged
            .preserve(&staged_store)
            .expect("the accepted staging manifest persists child-before-parent");

        assert_eq!(
            direct.digest(),
            staged.digest(),
            "the storage strategy must not alter canonical tree identity"
        );
        assert_eq!(
            direct_store
                .load_tree(&direct.digest())
                .expect("the direct tree loads"),
            staged_store
                .load_tree(&staged.digest())
                .expect("the staged tree loads")
        );
    }

    #[test]
    fn staging_errors_preserve_their_io_cause_and_have_a_stable_message() {
        let error = CaptureError::Staging(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "temporary spool unavailable",
        ));

        assert_eq!(
            error.to_string(),
            "temporary Capture staging failed: temporary spool unavailable"
        );
        assert!(std::error::Error::source(&error).is_some());
        assert_eq!(refusal(&error).0, "staging");
    }

    #[test]
    fn staging_propagates_a_walk_refusal_without_persisting_any_objects() {
        let root = TempDir::new().expect("a temporary root");
        let unnameable = std::ffi::OsStr::from_bytes(b"unnameable-\xff");
        fs::write(root.path().join(unnameable), b"unnameable\n")
            .expect("the non-UTF-8 fixture is written");
        let anchor = Directory::open(root.path()).expect("the fixture root opens");

        let error = stage_root_at(&anchor, root.path(), WholeRoot)
            .err()
            .expect("the unnameable entry must refuse staging");
        assert!(matches!(error, CaptureError::UnnameableBytes { .. }));
    }

    /// The boundary carries the reserved set it was built with, so a consumer
    /// that needs the set beside a boundary reads it back out rather than
    /// deriving a second copy that could disagree with the walk's.
    #[test]
    fn a_boundary_answers_with_the_reserved_set_it_was_constructed_with() {
        let grant = config("[capture]\ninclude = [\"src/\"]\n");
        let reserved = ReservedPaths::from(&grant);
        assert_eq!(
            CaptureBoundary::new(&grant.capture, &reserved).reserved(),
            &reserved
        );

        let selection = Capture {
            include: vec![pattern("src")],
            exclude: Vec::new(),
            unmapped: giwri_grammar::UnmappedPolicy::Warn,
        };
        let refined = RefinedBoundary::new(&grant.capture, &reserved, &selection);
        assert_eq!(
            refined.reserved(),
            &reserved,
            "the grant's set is the one a refinement carries; the selection reserves nothing"
        );
    }

    /// A caller inspecting a composed answer can resolve its authored index
    /// against the correct table, or see which table left the node unmapped.
    #[test]
    fn a_refined_boundary_exposes_the_origin_of_its_exclusion() {
        let grant = config("[capture]\ninclude = [\"src/\"]\nexclude = [\"src/private/\"]\n");
        let reserved = ReservedPaths::from(&grant);
        let selection = Capture {
            include: vec![pattern("src/")],
            exclude: vec![pattern("src/selected/")],
            unmapped: giwri_grammar::UnmappedPolicy::Warn,
        };
        let refined = RefinedBoundary::new(&grant.capture, &reserved, &selection);
        assert_eq!(
            refined.participation(&pattern("src/private/file")),
            BoundaryDisposition::Excluded {
                by: ExclusionReason::Grant(ExcludeIndex::Authored(0))
            }
        );
        assert_eq!(
            refined.participation(&pattern("src/selected/file")),
            BoundaryDisposition::Excluded {
                by: ExclusionReason::Selection(ExcludeIndex::Authored(0))
            }
        );
        assert_eq!(
            refined.participation(&pattern("outside")),
            BoundaryDisposition::Excluded {
                by: ExclusionReason::GrantUnmapped
            }
        );

        let narrower = Capture {
            include: vec![pattern("src/selected/")],
            exclude: Vec::new(),
            unmapped: giwri_grammar::UnmappedPolicy::Warn,
        };
        assert_eq!(
            RefinedBoundary::new(&grant.capture, &reserved, &narrower)
                .participation(&pattern("src/other")),
            BoundaryDisposition::Excluded {
                by: ExclusionReason::SelectionUnmapped
            }
        );
    }

    /// `WholeRoot` answers `Included` for every node, which is what the two
    /// walks whose participation question was settled elsewhere need.
    #[test]
    fn the_whole_root_boundary_takes_every_node() {
        for node in ["src", "src/lib.rs", "anything/at/all"] {
            assert_eq!(
                WholeRoot.participation(&pattern(node)),
                BoundaryDisposition::Included
            );
        }
        assert!(format!("{WholeRoot:?}").contains("WholeRoot"));
        let copied = WholeRoot;
        assert_eq!(
            copied.participation(&pattern("src")),
            BoundaryDisposition::Included
        );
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
            include: vec![pattern("src")],
            exclude: Vec::new(),
            unmapped: giwri_grammar::UnmappedPolicy::Warn,
        };
        assert_eq!(
            subtree_digest(
                &store,
                root.path(),
                "src",
                RefinedBoundary::new(&grant.capture, &ReservedPaths::from(&grant), &selection,),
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
            include: vec![pattern("sub")],
            exclude: Vec::new(),
            unmapped: giwri_grammar::UnmappedPolicy::Warn,
        };
        let reserved = ReservedPaths::from(&grant);
        let refined = RefinedBoundary::new(&grant.capture, &reserved, &selection);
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
            include: vec![pattern("a")],
            exclude: Vec::new(),
            unmapped: giwri_grammar::UnmappedPolicy::Warn,
        };
        let digest = subtree_digest(
            &store,
            root.path(),
            "a",
            RefinedBoundary::new(&grant.capture, &ReservedPaths::from(&grant), &selection),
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

        let grant = config("[capture]\ninclude = [\"a\"]\nexclude = [\"a/secrets\"]\n");
        for selection in [
            Capture {
                include: vec![pattern("a")],
                exclude: Vec::new(),
                unmapped: giwri_grammar::UnmappedPolicy::Warn,
            },
            Capture {
                include: vec![pattern("a"), pattern("a/secrets")],
                exclude: Vec::new(),
                unmapped: giwri_grammar::UnmappedPolicy::Warn,
            },
        ] {
            let digest = subtree_digest(
                &store,
                root.path(),
                "a",
                RefinedBoundary::new(&grant.capture, &ReservedPaths::from(&grant), &selection),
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
    /// the composed `Excluded` names which table supplied the reason. A bare
    /// authored index cannot identify one of two `exclude` arrays.
    #[test]
    fn the_conjunction_answers_every_pairing_of_two_boundaries() {
        use ExcludeIndex::{Authored, EmptyGrant};
        use NodeDisposition::{Excluded, Included, Traverse, Unmapped};
        let by_grant = Excluded { by: Authored(0) };
        let by_selection = Excluded { by: Authored(1) };
        let grant = |by| BoundaryDisposition::Excluded {
            by: ExclusionReason::Grant(by),
        };
        let selection = |by| BoundaryDisposition::Excluded {
            by: ExclusionReason::Selection(by),
        };
        let grant_unmapped = BoundaryDisposition::Excluded {
            by: ExclusionReason::GrantUnmapped,
        };
        let selection_unmapped = BoundaryDisposition::Excluded {
            by: ExclusionReason::SelectionUnmapped,
        };
        for (grant, selection, composed) in [
            (Included, Included, BoundaryDisposition::Included),
            (Included, Traverse, BoundaryDisposition::Traverse),
            (Included, by_selection, selection(Authored(1))),
            (Included, Unmapped, selection_unmapped),
            (Traverse, Included, BoundaryDisposition::Traverse),
            (Traverse, Traverse, BoundaryDisposition::Traverse),
            (Traverse, by_selection, selection(Authored(1))),
            (Traverse, Unmapped, selection_unmapped),
            (by_grant, Included, grant(Authored(0))),
            (by_grant, Traverse, grant(Authored(0))),
            (by_grant, by_selection, grant(Authored(0))),
            (by_grant, Unmapped, grant(Authored(0))),
            (Unmapped, Included, grant_unmapped),
            (Unmapped, Traverse, grant_unmapped),
            (Unmapped, by_selection, selection(Authored(1))),
            (Unmapped, Unmapped, grant_unmapped),
            (Excluded { by: EmptyGrant }, Included, grant(EmptyGrant)),
            (Included, Excluded { by: EmptyGrant }, selection(EmptyGrant)),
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
                assert_ne!(conjoin(grant, selection), BoundaryDisposition::Unmapped);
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
            include: vec![pattern("absent")],
            exclude: Vec::new(),
            unmapped: giwri_grammar::UnmappedPolicy::Warn,
        };
        let refused = preserve_subtree(
            &store,
            root.path(),
            &pattern("absent"),
            RefinedBoundary::new(&grant.capture, &ReservedPaths::from(&grant), &selection),
            ReservedNamePolicy::FirstSegment,
        )
        .expect_err("there is no such subtree");
        assert_eq!(refusal(&refused), ("unreadable", true));
        assert!(refused.to_string().contains("absent"));

        let missing = preserve_root(
            &store,
            &root.path().join("absent"),
            CaptureBoundary::new(&grant.capture, &ReservedPaths::from(&grant)),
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

        // `WholeRoot` is the only boundary that now means "everything", and
        // it is the only one that could put a root-level engine-reserved name
        // inside a boundary at all: no `CapturePattern` spells a reserved
        // first segment, and none covers the root. So the walk's own refusal
        // is proved against it.
        let whole = preserve_root(&store, root.path(), WholeRoot).expect("the fixture walks");
        let listed = names(&store, &whole.digest());
        assert!(!listed.is_empty(), "the whole root observes real content");
        assert!(!listed.contains(&".giwri".to_owned()), "{listed:?}");
        assert!(!listed.contains(&".git".to_owned()), "{listed:?}");

        let granted = names(
            &store,
            &digest_of(&store, root.path(), "[capture]\ninclude = [\"src/\"]\n"),
        );
        assert!(!granted.contains(&".giwri".to_owned()), "{granted:?}");
        assert!(!granted.contains(&".git".to_owned()), "{granted:?}");

        // Attempting to include one is not a boundary this module evaluates: it
        // is a configuration the definition layer refuses outright, which is why
        // there is no second reserved-name check here to keep in agreement.
        for attempt in [".giwri/", ".git/", ".git/config"] {
            assert!(
                ProjectConfig::parse(&format!(
                    "giwri_schema = \"{giwri_schema_version}\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"{attempt}\"]\n", giwri_schema_version = giwri_grammar::SCHEMA_VERSION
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

    /// Invariant 3: the three authored configurations, each producing the
    /// boundary the authored-surface schema states.
    ///
    /// There were four while omission meant the whole root. Under the
    /// allowlist a manifest that states no `include` does not parse, so the
    /// omission arm and the exclude-over-the-default arm are retired with the
    /// default they demonstrated; what they pinned — that omission and
    /// `include = []` are different boundaries — is now the parse refusal
    /// `giwri-grammar` states.
    #[test]
    fn the_three_authored_boundaries_each_select_what_they_say() {
        let store = store();
        let root = project();

        // An explicitly empty Capture: an intentionally empty project state,
        // which is a real preserved tree rather than nothing at all.
        let empty = digest_of(&store, root.path(), "[capture]\ninclude = []\n");
        assert_eq!(names(&store, &empty), [] as [std::string::String; 0]);
        assert_eq!(
            empty,
            TreeRecord::new([]).expect("the empty record").digest(),
            "an empty Capture is the empty tree, and converges with every other"
        );

        // An include set, taken whole.
        assert_eq!(
            names(
                &store,
                &digest_of(
                    &store,
                    root.path(),
                    "[capture]\ninclude = [\"README.md\", \"src/\"]\n"
                )
            ),
            vec!["README.md".to_owned(), "src".to_owned()]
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
        assert_eq!(names(&store, &nothing), [] as [std::string::String; 0]);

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
        let inert =
            config("[capture]\ninclude = [\"src/\"]\nexclude = [\"docs/api/\", \"docs/\"]\n");

        let warnings = inert.capture.useless_narrowing();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].location(), "capture.exclude[0]");

        let preserved = preserve_root(
            &store,
            root.path(),
            CaptureBoundary::new(&inert.capture, &ReservedPaths::from(&inert)),
        )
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
            CaptureBoundary::new(&swallowed.capture, &ReservedPaths::from(&swallowed)),
        )
        .expect("an emptied include never fails a Capture");
        assert_eq!(
            names(&store, &empty.digest()),
            [] as [std::string::String; 0]
        );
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
            CaptureError::Staging(_) => "staging",
        };
        (named, std::error::Error::source(error).is_some())
    }

    /// The refusal these fixtures exist for is the *walk's*, so the boundary
    /// is [`WholeRoot`]: an entry the walk cannot name has no `CapturePattern`
    /// spelling either, so no authored grant could reach it to be refused.
    fn walk_err(store: &Store, root: &Path) -> CaptureError {
        preserve_root(store, root, WholeRoot)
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

        let refused = preserve_root(
            &store,
            root.path(),
            CaptureBoundary::new(&config.capture, &ReservedPaths::from(&config)),
        )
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
        let preserved = preserve_root(
            &store,
            root.path(),
            CaptureBoundary::new(&config.capture, &ReservedPaths::from(&config)),
        )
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
                include: vec![selected.clone()],
                exclude: Vec::new(),
                unmapped: giwri_grammar::UnmappedPolicy::Warn,
            };
            let preserved = preserve_subtree(
                &store,
                root.path(),
                &selected,
                RefinedBoundary::new(&config.capture, &ReservedPaths::from(&config), &selection),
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
        let config =
            config("[capture]\ninclude = [\"src/\", \"README.md\"]\nexclude = [\"README.md\"]\n");
        let source = CapturePattern::new("README.md").expect("the fixture source is a scope");

        let preserved = preserve_subtree(
            &store,
            root.path(),
            &source,
            CaptureBoundary::new(&config.capture, &ReservedPaths::from(&config)),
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
                include: vec![selected.clone()],
                exclude: Vec::new(),
                unmapped: giwri_grammar::UnmappedPolicy::Warn,
            };
            let refused = preserve_subtree(
                &store,
                root.path(),
                &selected,
                RefinedBoundary::new(&config.capture, &ReservedPaths::from(&config), &selection),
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
            include: vec![source.clone()],
            exclude: Vec::new(),
            unmapped: giwri_grammar::UnmappedPolicy::Warn,
        };
        let refused = preserve_subtree(
            &store,
            root.path(),
            &source,
            RefinedBoundary::new(&config.capture, &ReservedPaths::from(&config), &selection),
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
            include: vec![pattern("src/")],
            exclude: Vec::new(),
            unmapped: giwri_grammar::UnmappedPolicy::Warn,
        };
        assert_eq!(
            giwri_grammar::validate_refinement(
                &grant.capture,
                &ReservedPaths::from(&grant),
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
            RefinedBoundary::new(&grant.capture, &ReservedPaths::from(&grant), &selection),
            ReservedNamePolicy::FirstSegment,
        );
        assert_eq!(
            names(&store, &digest),
            ["lib.rs"],
            "the grant exclude prunes src/generated even though the selection names all of src"
        );
    }

    /// Every unmapped node one admission walk stopped at, in the order the
    /// walk reached them.
    ///
    /// The admission entry is the only one that hands the accumulator back,
    /// so this is also the only spelling a test of the unmapped set can use.
    fn unmapped(store: &Store, root: &Path, capture: &str) -> Vec<String> {
        let config = config(capture);
        let reserved = ReservedPaths::from(&config);
        let anchor = Directory::open(root).expect("the fixture root opens");
        let (_, observations) = preserve_root_at(
            store,
            &anchor,
            root,
            CaptureBoundary::new(&config.capture, &reserved),
        )
        .expect("the fixture walks");
        observations.unmapped
    }

    /// Makes `path` mode `000`, and hands back a guard that reopens it so the
    /// temporary root can be removed.
    fn closed(path: &Path) {
        fs::set_permissions(path, fs::Permissions::from_mode(0o000))
            .expect("the fixture is closed");
    }

    fn reopen(path: &Path) {
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))
            .expect("the fixture is reopened so the temporary root can be removed");
    }

    /// The shallowest-node rule, measured rather than selected: the walk never
    /// descends a node the grant does not map, so every node it records is
    /// already the shallowest of its subtree.
    ///
    /// The reserved names are classified before the relation is consulted —
    /// `.giwri` and `.git` have no `CapturePattern` at all, and `giwri.toml`
    /// is project-reserved and therefore included — so neither ever appears
    /// among the nodes the grant left unspoken for.
    #[test]
    fn the_unmapped_set_names_the_shallowest_node_of_every_unspoken_subtree() {
        let store = store();
        let grant = "[capture]\ninclude = [\"src\"]\nexclude = [\"target\"]\n";

        let build = |reversed: bool| -> TempDir {
            let root = TempDir::new().expect("a temporary root");
            let path = root.path();
            let mut steps: Vec<Box<dyn Fn()>> = vec![
                Box::new(|| write(path, "giwri.toml", b"")),
                Box::new(|| write(path, ".giwri/store/object", b"engine state")),
                Box::new(|| write(path, ".git/config", b"[core]\n")),
                Box::new(|| write(path, "src/lib.rs", b"pub fn main() {}\n")),
                Box::new(|| write(path, "target/debris.o", b"\0\0")),
                Box::new(|| write(path, "vendor/giwri.toml", b"")),
                Box::new(|| write(path, "vendor/lib/thing.c", b"int main(void);\n")),
                Box::new(|| write(path, "notes.md", b"notes\n")),
                Box::new(|| {
                    std::os::unix::fs::symlink("src", path.join("link"))
                        .expect("the fixture link is created");
                }),
            ];
            if reversed {
                steps.reverse();
            }
            for step in steps {
                step();
            }
            root
        };

        let root = build(false);
        assert_eq!(
            unmapped(&store, root.path(), grant),
            vec![
                "link".to_owned(),
                "notes.md".to_owned(),
                "vendor".to_owned()
            ],
            "a symlink is one leaf, a directory holding a nested manifest is one node, \
             and nothing beneath either is named"
        );

        let elsewhere = build(true);
        assert_eq!(
            unmapped(&store, elsewhere.path(), grant),
            unmapped(&store, root.path(), grant),
            "the set is a function of the tree, not of the order its entries were created in"
        );
    }

    /// An unmapped sibling costs the store exactly what an excluded sibling
    /// costs it: the same root tree, and no object from beneath it.
    #[test]
    fn an_unmapped_sibling_writes_exactly_what_an_excluded_sibling_writes() {
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "src/lib.rs", b"pub fn main() {}\n");
        write(root.path(), "target/debris.o", b"\0\0");

        // What the sibling's own content would have been, preserved somewhere
        // neither walk below can see.
        let elsewhere = store();
        let whole = preserve_root(&elsewhere, root.path(), WholeRoot).expect("the walk completes");
        let beneath = elsewhere
            .load_tree(&whole.digest())
            .expect("loads")
            .lookup("target")
            .expect("the sibling is there")
            .child()
            .to_owned();

        let excluded = store();
        let with_exclude = digest_of(
            &excluded,
            root.path(),
            "[capture]\ninclude = [\"src\"]\nexclude = [\"target\"]\n",
        );
        let unspoken = store();
        let with_unmapped = digest_of(&unspoken, root.path(), "[capture]\ninclude = [\"src\"]\n");

        assert_eq!(
            with_unmapped, with_exclude,
            "an unmapped sibling and an excluded one leave the same tree"
        );
        for (store, named) in [(&excluded, "excluded"), (&unspoken, "unmapped")] {
            assert!(
                !store.contains(&beneath).expect("reads"),
                "nothing beneath the {named} sibling was listed, opened or preserved"
            );
        }
        assert_eq!(
            unmapped(&unspoken, root.path(), "[capture]\ninclude = [\"src\"]\n"),
            vec!["target".to_owned()]
        );
    }

    /// Nothing beneath an unmapped node is listed or opened, so nothing
    /// beneath one can refuse: the junk under it is exactly the junk a real
    /// project has under the directories its author never spoke for.
    #[test]
    fn nested_junk_under_an_unmapped_directory_costs_one_warning_and_no_read() {
        let store = store();
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "keep.txt", b"kept\n");
        write(root.path(), "junk/locked.txt", b"locked\n");
        fs::create_dir(root.path().join("junk/closed")).expect("the fixture directory");
        let _socket =
            UnixListener::bind(root.path().join("junk/socket")).expect("the fixture socket");
        posix::unistd::mkfifo(
            &root.path().join("junk/fifo"),
            posix::sys::stat::Mode::from_bits_truncate(0o644),
        )
        .expect("the fixture fifo");
        closed(&root.path().join("junk/closed"));
        closed(&root.path().join("junk/locked.txt"));

        assert_eq!(
            unmapped(&store, root.path(), "[capture]\ninclude = [\"keep.txt\"]\n"),
            vec!["junk".to_owned()],
            "one warning at the shallowest node, and nothing deeper is even named"
        );

        reopen(&root.path().join("junk/closed"));
        reopen(&root.path().join("junk/locked.txt"));
    }

    /// An unmapped node the walk never opens costs one warning and no refusal.
    ///
    /// Each probe would refuse if the walk asked anything of it — a mode-`000`
    /// directory refuses the descent, a socket and a fifo refuse by kind, and
    /// an entry removed after the listing refuses the inspection — and the
    /// disposition is decided from the name alone, so none of them is asked.
    #[test]
    fn an_unmapped_node_the_walk_never_opens_costs_one_warning_and_no_refusal() {
        let store = store();
        let grant = "[capture]\ninclude = [\"keep.txt\"]\n";

        let closed_directory = TempDir::new().expect("a temporary root");
        write(closed_directory.path(), "keep.txt", b"kept\n");
        fs::create_dir(closed_directory.path().join("zzz")).expect("the fixture directory");
        closed(&closed_directory.path().join("zzz"));
        assert_eq!(
            unmapped(&store, closed_directory.path(), grant),
            vec!["zzz".to_owned()]
        );
        reopen(&closed_directory.path().join("zzz"));

        let socket_root = TempDir::new().expect("a temporary root");
        write(socket_root.path(), "keep.txt", b"kept\n");
        let _socket = UnixListener::bind(socket_root.path().join("zzz")).expect("the fixture");
        assert_eq!(
            unmapped(&store, socket_root.path(), grant),
            vec!["zzz".to_owned()]
        );

        let fifo_root = TempDir::new().expect("a temporary root");
        write(fifo_root.path(), "keep.txt", b"kept\n");
        posix::unistd::mkfifo(
            &fifo_root.path().join("zzz"),
            posix::sys::stat::Mode::from_bits_truncate(0o644),
        )
        .expect("the fixture fifo");
        assert_eq!(
            unmapped(&store, fifo_root.path(), grant),
            vec!["zzz".to_owned()]
        );

        // Removed between the listing and the disposition: the names are read
        // before anything is opened, and the included sibling sorts first, so
        // preserving it is a moment after the listing and before the unmapped
        // name is classified.
        let removed = TempDir::new().expect("a temporary root");
        write(removed.path(), "keep.txt", b"kept\n");
        write(removed.path(), "zzz", b"about to go\n");
        let vanishing = std::sync::Arc::new(Vanishing::removing(removed.path().join("zzz")));
        let watched = ContentStore::observed_by(
            AssumedDurable::new(MemoryObjectStore::new()),
            giwri_store::DurabilityObservation::by(vanishing.clone()),
        );
        assert_eq!(
            unmapped(&watched, removed.path(), grant),
            vec!["zzz".to_owned()],
            "the disposition is decided from the name, so an entry that has gone still reports"
        );
        assert!(
            !removed.path().join("zzz").exists(),
            "the fixture really did remove the entry mid-walk"
        );
    }

    /// An observer that removes one path the first time the store reaches a
    /// durability boundary, which is how a test puts a real filesystem change
    /// *inside* one walk.
    #[derive(Debug)]
    struct Vanishing {
        path: PathBuf,
        removed: std::sync::atomic::AtomicBool,
    }

    impl Vanishing {
        fn removing(path: PathBuf) -> Self {
            Self {
                path,
                removed: std::sync::atomic::AtomicBool::new(false),
            }
        }
    }

    impl giwri_store::DurabilityObserver for Vanishing {
        fn reach(&self, _point: giwri_store::FailPoint) -> giwri_store::Continue {
            if !self.removed.swap(true, std::sync::atomic::Ordering::SeqCst) {
                fs::remove_file(&self.path).expect("the race probe starts with a present file");
            }
            giwri_store::Continue::Proceed
        }
    }

    /// *(guard)* The same probes at an **included** position still refuse with
    /// the variants they refuse with today, and the illegal names in the
    /// project root still refuse before the boundary is consulted at all.
    #[test]
    fn at_an_included_position_the_same_probes_still_refuse() {
        let store = store();
        let included = |root: &Path, entry: &str| -> CaptureError {
            let config = config(&format!("[capture]\ninclude = [\"{entry}\"]\n"));
            let reserved = ReservedPaths::from(&config);
            preserve_root(
                &store,
                root,
                CaptureBoundary::new(&config.capture, &reserved),
            )
            .expect_err("an included node that cannot be observed is refused")
        };

        let closed_directory = TempDir::new().expect("a temporary root");
        fs::create_dir(closed_directory.path().join("zzz")).expect("the fixture directory");
        closed(&closed_directory.path().join("zzz"));
        let refused = included(closed_directory.path(), "zzz");
        assert_eq!(refusal(&refused), ("unreadable", true));
        reopen(&closed_directory.path().join("zzz"));

        let socket_root = TempDir::new().expect("a temporary root");
        let _socket = UnixListener::bind(socket_root.path().join("zzz")).expect("the fixture");
        let refused = included(socket_root.path(), "zzz");
        assert_eq!(refusal(&refused), ("unrepresentable", false));

        // The three name-level refusals run before the relation is asked
        // anything, so they are unchanged at every position.
        let unlocatable = TempDir::new().expect("a temporary root");
        write(unlocatable.path(), "C:drive", b"x");
        assert_eq!(
            refusal(&walk_err(&store, unlocatable.path())),
            ("unlocatable", true)
        );

        let raw = TempDir::new().expect("a temporary root");
        fs::write(
            raw.path().join(std::ffi::OsStr::from_bytes(b"not\xffutf8")),
            b"x",
        )
        .expect("the fixture is written");
        assert_eq!(
            refusal(&walk_err(&store, raw.path())),
            ("unnameable_bytes", false)
        );

        let unnameable = TempDir::new().expect("a temporary root");
        write(unnameable.path(), "bell\u{7}name", b"x");
        assert_eq!(
            refusal(&walk_err(&store, unnameable.path())),
            ("unnameable", true)
        );
    }

    /// *(guard)* An excluded, an engine-reserved and an unmapped directory are
    /// all left unopened, which an unopenable directory at each position
    /// measures: the walk succeeds.
    #[test]
    fn an_excluded_a_reserved_and_an_unmapped_directory_are_never_listed() {
        let store = store();
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "keep.txt", b"kept\n");
        for name in ["removed", ".giwri", "unspoken"] {
            fs::create_dir(root.path().join(name)).expect("the fixture directory");
            closed(&root.path().join(name));
        }

        assert_eq!(
            unmapped(
                &store,
                root.path(),
                "[capture]\ninclude = [\"keep.txt\"]\nexclude = [\"removed\"]\n"
            ),
            vec!["unspoken".to_owned()],
            "none of the three was opened, and only the unmapped one is reported"
        );

        for name in ["removed", ".giwri", "unspoken"] {
            reopen(&root.path().join(name));
        }
    }

    /// A directory the walk only passes through to reach an include is
    /// `Traverse`, not `Unmapped`, so it is never reported.
    #[test]
    fn a_directory_that_is_only_an_ancestor_of_an_include_yields_no_warning() {
        let store = store();
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "a/b/keep.txt", b"kept\n");

        assert_eq!(
            unmapped(
                &store,
                root.path(),
                "[capture]\ninclude = [\"a/b/keep.txt\"]\n"
            ),
            Vec::<String>::new()
        );
    }

    fn classify(root: &Path, grant: &str) -> Classification {
        let config = config(grant);
        let reserved = ReservedPaths::from(&config);
        let anchor = Directory::open(root).expect("the fixture root opens");
        classify_root_at(
            &anchor,
            root,
            CaptureBoundary::new(&config.capture, &reserved),
        )
        .expect("the fixture classifies")
    }

    fn classify_error(root: &Path, grant: &str) -> CaptureError {
        let config = config(grant);
        let reserved = ReservedPaths::from(&config);
        let anchor = Directory::open(root).expect("the fixture root opens");
        classify_root_at(
            &anchor,
            root,
            CaptureBoundary::new(&config.capture, &reserved),
        )
        .expect_err("the fixture refusal is reported")
    }

    struct RemovingSink<'a> {
        inner: ClassificationSink<'a>,
        remove: PathBuf,
    }

    impl Sink for RemovingSink<'_> {
        type Directory = ();
        type Node = ();
        type Accumulator = Classification;

        fn accumulator(&mut self) -> &mut Self::Accumulator {
            self.inner.accumulator()
        }

        fn visit(
            &mut self,
            relative: &str,
            pattern: &CapturePattern,
            disposition: BoundaryDisposition,
        ) -> VisitAction {
            let action = self.inner.visit(relative, pattern, disposition);
            if relative == "target" && disposition == BoundaryDisposition::Unmapped {
                fs::remove_dir_all(&self.remove)
                    .expect("the unmapped directory is removed after the listing");
            }
            action
        }

        fn entered(&mut self, relative: &str, disposition: BoundaryDisposition) {
            self.inner.entered(relative, disposition);
        }

        fn left(&mut self, relative: &str) {
            self.inner.left(relative);
        }

        fn symlink(
            &mut self,
            host: &Directory,
            name: &str,
            at: &Path,
        ) -> Result<Self::Node, CaptureError> {
            self.inner.symlink(host, name, at)
        }

        fn file(
            &mut self,
            host: &Directory,
            name: &str,
            at: &Path,
        ) -> Result<Self::Node, CaptureError> {
            self.inner.file(host, name, at)
        }

        fn directory(
            &mut self,
            name: &str,
            subtree: Self::Directory,
            at: &Path,
        ) -> Result<Self::Node, CaptureError> {
            self.inner.directory(name, subtree, at)
        }

        fn finish_directory(
            &mut self,
            nodes: Vec<Self::Node>,
            at: &Path,
        ) -> Result<Self::Directory, CaptureError> {
            self.inner.finish_directory(nodes, at)
        }
    }

    #[test]
    fn classification_reports_shallowest_classes_nested_excludes_and_reserved_paths() {
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "giwri.toml", b"manifest\n");
        write(root.path(), "src/lib.rs", b"source\n");
        write(root.path(), "src/generated/table.rs", b"generated\n");
        write(root.path(), "target/debris.o", b"build\n");
        write(root.path(), "README.md", b"unmapped\n");

        let report = classify(
            root.path(),
            "[capture]\ninclude = [\"src/\"]\nexclude = [\"src/generated/\", \"target/\"]\n",
        );

        assert_eq!(
            report.included,
            vec![
                IncludedRoot {
                    path: "giwri.toml".to_owned(),
                    reserved: true,
                    excluded: Vec::new(),
                },
                IncludedRoot {
                    path: "src".to_owned(),
                    reserved: false,
                    excluded: vec![ExcludedRoot {
                        path: "src/generated".to_owned(),
                        by: ExclusionReason::Grant(ExcludeIndex::Authored(0)),
                    }],
                },
            ]
        );
        assert_eq!(
            report.excluded,
            vec![ExcludedRoot {
                path: "target".to_owned(),
                by: ExclusionReason::Grant(ExcludeIndex::Authored(1)),
            }]
        );
        assert_eq!(report.unmapped, ["README.md"]);
        assert_eq!(
            report.unmatched,
            [] as [crate::capture_walk::UnmatchedPattern; 0]
        );

        let grant = config(
            "[capture]\ninclude = [\"src/\"]\nexclude = [\"src/generated/\", \"target/\"]\n",
        );
        let reserved = ReservedPaths::from(&grant);
        let boundary = CaptureBoundary::new(&grant.capture, &reserved);
        assert_eq!(
            boundary.participation(&pattern("src")),
            BoundaryDisposition::Included
        );
        assert_eq!(
            boundary.participation(&pattern("src/generated")),
            BoundaryDisposition::Excluded {
                by: ExclusionReason::Grant(ExcludeIndex::Authored(0))
            }
        );
        assert_eq!(
            boundary.participation(&pattern("README.md")),
            BoundaryDisposition::Unmapped
        );
    }

    #[test]
    fn classification_does_not_report_traversal_ancestors_as_included_roots() {
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "a/b/keep.txt", b"included\n");
        write(root.path(), "outside.txt", b"unmapped\n");

        let report = classify(root.path(), "[capture]\ninclude = [\"a/b/keep.txt\"]\n");

        assert_eq!(
            report
                .included
                .iter()
                .map(|entry| entry.path.as_str())
                .collect::<Vec<_>>(),
            ["a/b/keep.txt"]
        );
        assert_eq!(report.unmapped, ["outside.txt"]);
        assert_eq!(
            report.excluded,
            [] as [crate::capture_walk::ExcludedRoot; 0]
        );
    }

    #[test]
    fn classification_probes_exclusion_paths_beneath_unmapped_roots_without_listing_siblings() {
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "giwri.toml", b"manifest\n");
        write(root.path(), "src/lib.rs", b"source\n");
        write(root.path(), "target/build.o", b"build\n");
        let grant = "[capture]\ninclude = [\"src/\"]\nexclude = [\"target/cache/\"]\n";

        let absent = classify(root.path(), grant);
        assert_eq!(absent.unmapped, ["target"]);
        assert_eq!(
            absent.excluded,
            [] as [crate::capture_walk::ExcludedRoot; 0]
        );
        assert_eq!(
            absent.unmatched,
            vec![UnmatchedPattern {
                origin: PatternOrigin::Exclude(0),
                entry: "target/cache/".to_owned(),
            }]
        );

        write(root.path(), "target/cache/index", b"cache\n");
        let present = classify(root.path(), grant);
        assert_eq!(present.unmapped, ["target"]);
        assert_eq!(
            present.excluded,
            vec![ExcludedRoot {
                path: "target/cache".to_owned(),
                by: ExclusionReason::Grant(ExcludeIndex::Authored(0)),
            }]
        );
        assert_eq!(
            present.unmatched,
            [] as [crate::capture_walk::UnmatchedPattern; 0]
        );
    }

    #[test]
    fn unmatched_patterns_omit_positions_pruned_by_an_ancestor_and_empty_grants() {
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "giwri.toml", b"manifest\n");
        write(root.path(), "src/lib.rs", b"source\n");
        write(root.path(), "a/b/value", b"excluded\n");

        let pruned = classify(
            root.path(),
            "[capture]\ninclude = [\"src/\", \"a/b/\", \"missing/\"]\nexclude = [\"a/\", \"a/b/\", \"target/\"]\n",
        );
        assert_eq!(
            pruned.unmatched,
            vec![
                UnmatchedPattern {
                    origin: PatternOrigin::Include(2),
                    entry: "missing/".to_owned(),
                },
                UnmatchedPattern {
                    origin: PatternOrigin::Exclude(2),
                    entry: "target/".to_owned(),
                },
            ]
        );
        assert!(!pruned.unmatched.iter().any(|entry| entry.entry == "a/b"));

        let empty = classify(
            root.path(),
            "[capture]\ninclude = []\nexclude = [\"absent/\"]\n",
        );
        assert_eq!(
            empty.unmatched,
            [] as [crate::capture_walk::UnmatchedPattern; 0]
        );
    }

    #[test]
    fn project_classification_uses_its_anchor_and_marks_only_giwri_toml_reserved() {
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "giwri.toml", b"manifest\n");
        write(root.path(), "rituals/review.toml", b"ritual\n");
        write(root.path(), "src/lib.rs", b"source\n");
        let config = config(concat!(
            "[capture]\ninclude = [\"src/\", \"rituals/review.toml\"]\n",
            "[ritual.review]\npath = \"rituals/review.toml\"\n",
            "grimoire = \"grimoire:01890000-0000-7000-8000-000000000000\"\n"
        ));
        let reserved = ReservedPaths::from(&config);
        let anchor = Directory::open(root.path()).expect("the fixture root opens");

        let boundary_report = classify_root_at(
            &anchor,
            root.path(),
            CaptureBoundary::new(&config.capture, &reserved),
        )
        .expect("the hand-built grant boundary classifies");
        let project_anchor = crate::capture::ProjectAnchor::open(root.path())
            .expect("the fixture project anchor opens");
        let project_report = crate::capture::classify_project_at(&project_anchor, &config)
            .expect("the project entry classifies through its anchor");

        assert_eq!(project_report, boundary_report);
        assert_eq!(
            project_report
                .included
                .iter()
                .filter(|entry| entry.reserved)
                .map(|entry| entry.path.as_str())
                .collect::<Vec<_>>(),
            ["giwri.toml"]
        );
        assert!(
            project_report
                .included
                .iter()
                .any(|entry| { entry.path == "rituals/review.toml" && !entry.reserved })
        );
    }

    #[test]
    fn classification_marks_grant_entries_unknown_when_a_descended_probe_refuses() {
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "src/lib.rs", b"source\n");
        write(root.path(), "target/cache/item", b"uninspectable\n");
        let config = config(
            "[capture]\ninclude = [\"src/\", \"target/cache/required.txt\"]\nexclude = [\"target/cache/\"]\n",
        );
        let reserved = ReservedPaths::from(&config);
        let boundary = CaptureBoundary::new(&config.capture, &reserved);
        let anchor = Directory::open(root.path()).expect("the fixture root opens");
        let mut sink = ClassificationSink::new(&boundary);

        sink.probe_exclusion_path_with(
            &anchor,
            boundary,
            &pattern("target/cache"),
            |parent, name| {
                if name == OsStr::new("cache") {
                    Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "probe refused after descent",
                    ))
                } else {
                    parent.observe(name)
                }
            },
        );

        assert_eq!(sink.unreachable_includes, [false, true]);
        assert_eq!(sink.unreachable_excludes, [true]);
        assert_eq!(sink.matched_includes, [false, false]);
        assert_eq!(sink.matched_excludes, [false]);
    }

    #[test]
    fn classification_absorbs_a_refused_targeted_probe_beneath_an_unmapped_root() {
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "src/lib.rs", b"source\n");
        fs::create_dir(root.path().join("target")).expect("the unmapped directory is created");
        closed(&root.path().join("target"));

        let report = classify(
            root.path(),
            "[capture]\ninclude = [\"src/\", \"missing/\"]\nexclude = [\"target/cache/\"]\n",
        );

        assert_eq!(report.unmapped, ["target"]);
        assert_eq!(
            report.unmatched,
            vec![UnmatchedPattern {
                origin: PatternOrigin::Include(1),
                entry: "missing/".to_owned(),
            }],
            "the report cannot claim an entry beneath the unmapped directory is absent"
        );
        reopen(&root.path().join("target"));
    }

    #[test]
    fn a_node_removed_between_listing_and_unmapped_descent_is_not_reported_unmatched() {
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "keep.txt", b"included\n");
        write(root.path(), "src/file.txt", b"included\n");
        write(
            root.path(),
            "target/cache/item",
            b"removed before descent\n",
        );
        std::os::unix::fs::symlink("keep.txt", root.path().join("link"))
            .expect("the fixture link is created");
        let config = config(
            "[capture]\ninclude = [\"keep.txt\", \"link\", \"src/\"]\nexclude = [\"target/cache/\"]\n",
        );
        let reserved = ReservedPaths::from(&config);
        let boundary = CaptureBoundary::new(&config.capture, &reserved);
        let anchor = Directory::open(root.path()).expect("the fixture root opens");
        let mut sink = RemovingSink {
            inner: ClassificationSink::new(&boundary),
            remove: root.path().join("target"),
        };

        let _ = preserve_directory(
            &mut sink,
            &anchor,
            root.path(),
            "",
            boundary,
            ReservedNamePolicy::FirstSegment,
        )
        .expect("the vanished unmapped directory becomes a leaf");
        sink.inner.resolve_unmapped_excludes(&anchor, boundary);
        let report = sink.inner.finish();

        assert_eq!(report.unmapped, ["target"]);
        assert_eq!(
            report.unmatched,
            [] as [crate::capture_walk::UnmatchedPattern; 0]
        );
        assert!(!root.path().join("target").exists());
    }

    #[test]
    fn nested_unmapped_names_and_engine_reserved_trees_do_not_create_extra_roots() {
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "giwri.toml", b"manifest\n");
        write(root.path(), "keep.txt", b"included\n");
        write(root.path(), "vendor/giwri.toml", b"nested manifest\n");
        write(
            root.path(),
            "vendor/lib.rs",
            b"unmapped beneath an unmapped root\n",
        );
        write(root.path(), ".giwri/store/object", b"private\n");
        write(root.path(), ".git/config", b"git\n");

        let report = classify(root.path(), "[capture]\ninclude = [\"keep.txt\"]\n");

        assert_eq!(report.unmapped, ["vendor"]);
        assert_eq!(
            report
                .included
                .iter()
                .map(|entry| entry.path.as_str())
                .collect::<Vec<_>>(),
            ["giwri.toml", "keep.txt"]
        );
        assert_eq!(
            report.excluded,
            [] as [crate::capture_walk::ExcludedRoot; 0]
        );
    }

    #[test]
    fn unmapped_links_sockets_and_fifos_are_leaves_not_refusals_or_unmatched_children() {
        #[derive(Debug, Clone, Copy)]
        enum NodeKind {
            Symlink,
            Socket,
            Fifo,
        }

        for node_kind in [NodeKind::Symlink, NodeKind::Socket, NodeKind::Fifo] {
            let root = TempDir::new().expect("a temporary root");
            write(root.path(), "keep.txt", b"included\n");
            match node_kind {
                NodeKind::Symlink => {
                    std::os::unix::fs::symlink("keep.txt", root.path().join("zzz"))
                        .expect("the fixture link is created");
                }
                NodeKind::Socket => {
                    let _listener = UnixListener::bind(root.path().join("zzz"))
                        .expect("the fixture socket is created");
                    let report = classify(
                        root.path(),
                        "[capture]\ninclude = [\"keep.txt\"]\nexclude = [\"zzz/cache/\"]\n",
                    );
                    assert_eq!(report.unmapped, ["zzz"], "{node_kind:?}");
                    assert!(report.unmatched.is_empty(), "{node_kind:?}");
                    continue;
                }
                NodeKind::Fifo => posix::unistd::mkfifo(
                    &root.path().join("zzz"),
                    posix::sys::stat::Mode::from_bits_truncate(0o644),
                )
                .expect("the fixture fifo is created"),
            }
            let report = classify(
                root.path(),
                "[capture]\ninclude = [\"keep.txt\"]\nexclude = [\"zzz/cache/\"]\n",
            );
            assert_eq!(report.unmapped, ["zzz"], "{node_kind:?}");
            assert!(report.unmatched.is_empty(), "{node_kind:?}");
        }
    }

    #[test]
    fn classification_remains_deterministic_when_creation_order_changes() {
        let build = |reversed: bool| {
            let root = TempDir::new().expect("a temporary root");
            let mut entries = vec![
                ("giwri.toml", b"manifest\n".as_slice()),
                ("src/lib.rs", b"source\n".as_slice()),
                ("src/generated/a.rs", b"generated\n".as_slice()),
                ("vendor/nested/data", b"unmapped\n".as_slice()),
                ("README.md", b"readme\n".as_slice()),
            ];
            if reversed {
                entries.reverse();
            }
            for (path, bytes) in entries {
                write(root.path(), path, bytes);
            }
            root
        };

        let grant = "[capture]\ninclude = [\"src/\"]\nexclude = [\"src/generated/\"]\n";
        let first = build(false);
        let second = build(true);
        assert_eq!(
            classify(first.path(), grant),
            classify(second.path(), grant)
        );
    }

    #[test]
    fn classifying_a_populated_root_leaves_a_fresh_store_empty() {
        let root = TempDir::new().expect("a temporary root");
        write(root.path(), "src/lib.rs", b"source bytes\n");
        let store = store();
        assert!(store.physical_objects().is_empty());

        let report = classify(root.path(), "[capture]\ninclude = [\"src/\"]\n");

        assert_eq!(report.included[0].path, "src");
        assert!(
            store.physical_objects().is_empty(),
            "the store-free reader leaves no preserved objects"
        );
    }

    #[test]
    fn names_beneath_an_unmapped_directory_are_not_listed_or_decoded() {
        let non_utf8 = TempDir::new().expect("a temporary root");
        fs::create_dir(non_utf8.path().join("vendor")).expect("the unmapped directory is created");
        fs::write(
            non_utf8
                .path()
                .join("vendor")
                .join(std::ffi::OsStr::from_bytes(b"not\xffutf8")),
            b"x",
        )
        .expect("the nested non-UTF-8 fixture is written");
        let report = classify(non_utf8.path(), "[capture]\ninclude = [\"keep.txt\"]\n");
        assert_eq!(report.unmapped, ["vendor"]);
        assert_eq!(report.unmatched[0].entry, "keep.txt");

        let unnameable = TempDir::new().expect("a temporary root");
        write(unnameable.path(), "vendor/bell\u{7}name", b"x");
        let report = classify(unnameable.path(), "[capture]\ninclude = [\"keep.txt\"]\n");
        assert_eq!(report.unmapped, ["vendor"]);
        assert_eq!(report.unmatched[0].entry, "keep.txt");
    }

    #[test]
    fn classification_does_not_read_included_files_and_refuses_the_walks_existing_bad_names() {
        let unread_file = TempDir::new().expect("a temporary root");
        write(unread_file.path(), "locked.txt", b"not read\n");
        closed(&unread_file.path().join("locked.txt"));
        let report = classify(
            unread_file.path(),
            "[capture]\ninclude = [\"locked.txt\"]\n",
        );
        assert_eq!(report.included[0].path, "locked.txt");
        reopen(&unread_file.path().join("locked.txt"));

        let non_utf8 = TempDir::new().expect("a temporary root");
        fs::write(
            non_utf8
                .path()
                .join(std::ffi::OsStr::from_bytes(b"not\xffutf8")),
            b"x",
        )
        .expect("the non-UTF-8 fixture is written");
        assert!(matches!(
            classify_error(non_utf8.path(), "[capture]\ninclude = []\n"),
            CaptureError::UnnameableBytes { .. }
        ));

        let unnameable = TempDir::new().expect("a temporary root");
        write(unnameable.path(), "bell\u{7}name", b"x");
        assert!(matches!(
            classify_error(unnameable.path(), "[capture]\ninclude = []\n"),
            CaptureError::Unnameable { .. }
        ));

        let unlocatable = TempDir::new().expect("a temporary root");
        write(unlocatable.path(), "C:drive", b"x");
        assert!(matches!(
            classify_error(unlocatable.path(), "[capture]\ninclude = []\n"),
            CaptureError::Unlocatable { .. }
        ));

        let socket = TempDir::new().expect("a temporary root");
        let _listener = UnixListener::bind(socket.path().join("socket"))
            .expect("the socket fixture is created");
        assert!(matches!(
            classify_error(socket.path(), "[capture]\ninclude = [\"socket\"]\n"),
            CaptureError::Unrepresentable { .. }
        ));

        let unreadable = TempDir::new().expect("a temporary root");
        fs::create_dir(unreadable.path().join("closed"))
            .expect("the included directory fixture is created");
        closed(&unreadable.path().join("closed"));
        assert!(matches!(
            classify_error(unreadable.path(), "[capture]\ninclude = [\"closed/\"]\n"),
            CaptureError::Unreadable { .. }
        ));
        reopen(&unreadable.path().join("closed"));
    }
}

#[cfg(test)]
mod golden_boundary_table {
    use super::{Boundary, BoundaryDisposition, CaptureBoundary, RefinedBoundary};
    use giwri_grammar::{Capture, CapturePattern, ReservedPaths};

    /// What the boundaries answered about one node on the `0.5.0` tree,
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
        &'static [&'static str],
        &'static [&'static str],
        Option<&'static [&'static str]>,
        &'static str,
        Recorded,
    );

    /// Every grant shape the boundary relation distinguishes —
    /// intentionally empty, includes only, and an exclude nested inside an
    /// include — crossed with no selection and, for every shape but the empty
    /// grant, which nothing can narrow, one narrowing selection.
    ///
    /// The whole-root rows are retired with the boundary they recorded: under
    /// the allowlist a manifest that states no `include` does not parse, and
    /// the boundary that now means "everything" is [`WholeRoot`], which
    /// answers `Included` unconditionally and has no table to cross.
    const GOLDEN: &[GoldenRow] = &[
        // empty grant, selection None
        (&[], &[], None, "src", Recorded::Skip),
        (&[], &[], None, "src/lib.rs", Recorded::Skip),
        (&[], &[], None, "src/generated", Recorded::Skip),
        (&[], &[], None, "src/generated/table.rs", Recorded::Skip),
        (&[], &[], None, "docs", Recorded::Skip),
        (&[], &[], None, "docs/build", Recorded::Skip),
        (&[], &[], None, "target", Recorded::Skip),
        (&[], &[], None, "target/debris.o", Recorded::Skip),
        (&[], &[], None, "other", Recorded::Skip),
        // includes only, selection None
        (
            &["src/generated", "docs"],
            &[],
            None,
            "src",
            Recorded::Traverse,
        ),
        (
            &["src/generated", "docs"],
            &[],
            None,
            "src/lib.rs",
            Recorded::Skip,
        ),
        (
            &["src/generated", "docs"],
            &[],
            None,
            "src/generated",
            Recorded::Take,
        ),
        (
            &["src/generated", "docs"],
            &[],
            None,
            "src/generated/table.rs",
            Recorded::Take,
        ),
        (
            &["src/generated", "docs"],
            &[],
            None,
            "docs",
            Recorded::Take,
        ),
        (
            &["src/generated", "docs"],
            &[],
            None,
            "docs/build",
            Recorded::Take,
        ),
        (
            &["src/generated", "docs"],
            &[],
            None,
            "target",
            Recorded::Skip,
        ),
        (
            &["src/generated", "docs"],
            &[],
            None,
            "target/debris.o",
            Recorded::Skip,
        ),
        (
            &["src/generated", "docs"],
            &[],
            None,
            "other",
            Recorded::Skip,
        ),
        // includes only, selection Some(&["src"])
        (
            &["src/generated", "docs"],
            &[],
            Some(&["src"]),
            "src",
            Recorded::Traverse,
        ),
        (
            &["src/generated", "docs"],
            &[],
            Some(&["src"]),
            "src/lib.rs",
            Recorded::Skip,
        ),
        (
            &["src/generated", "docs"],
            &[],
            Some(&["src"]),
            "src/generated",
            Recorded::Take,
        ),
        (
            &["src/generated", "docs"],
            &[],
            Some(&["src"]),
            "src/generated/table.rs",
            Recorded::Take,
        ),
        (
            &["src/generated", "docs"],
            &[],
            Some(&["src"]),
            "docs",
            Recorded::Skip,
        ),
        (
            &["src/generated", "docs"],
            &[],
            Some(&["src"]),
            "docs/build",
            Recorded::Skip,
        ),
        (
            &["src/generated", "docs"],
            &[],
            Some(&["src"]),
            "target",
            Recorded::Skip,
        ),
        (
            &["src/generated", "docs"],
            &[],
            Some(&["src"]),
            "target/debris.o",
            Recorded::Skip,
        ),
        (
            &["src/generated", "docs"],
            &[],
            Some(&["src"]),
            "other",
            Recorded::Skip,
        ),
        // both, selection None
        (
            &["src", "docs"],
            &["docs/build"],
            None,
            "src",
            Recorded::Take,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            None,
            "src/lib.rs",
            Recorded::Take,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            None,
            "src/generated",
            Recorded::Take,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            None,
            "src/generated/table.rs",
            Recorded::Take,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            None,
            "docs",
            Recorded::Take,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            None,
            "docs/build",
            Recorded::Skip,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            None,
            "target",
            Recorded::Skip,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            None,
            "target/debris.o",
            Recorded::Skip,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            None,
            "other",
            Recorded::Skip,
        ),
        // both, selection Some(&["src"])
        (
            &["src", "docs"],
            &["docs/build"],
            Some(&["src"]),
            "src",
            Recorded::Take,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            Some(&["src"]),
            "src/lib.rs",
            Recorded::Take,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            Some(&["src"]),
            "src/generated",
            Recorded::Take,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            Some(&["src"]),
            "src/generated/table.rs",
            Recorded::Take,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            Some(&["src"]),
            "docs",
            Recorded::Skip,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            Some(&["src"]),
            "docs/build",
            Recorded::Skip,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            Some(&["src"]),
            "target",
            Recorded::Skip,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            Some(&["src"]),
            "target/debris.o",
            Recorded::Skip,
        ),
        (
            &["src", "docs"],
            &["docs/build"],
            Some(&["src"]),
            "other",
            Recorded::Skip,
        ),
        // nested exclude, selection None
        (&["src"], &["src/generated"], None, "src", Recorded::Take),
        (
            &["src"],
            &["src/generated"],
            None,
            "src/lib.rs",
            Recorded::Take,
        ),
        (
            &["src"],
            &["src/generated"],
            None,
            "src/generated",
            Recorded::Skip,
        ),
        (
            &["src"],
            &["src/generated"],
            None,
            "src/generated/table.rs",
            Recorded::Skip,
        ),
        (&["src"], &["src/generated"], None, "docs", Recorded::Skip),
        (
            &["src"],
            &["src/generated"],
            None,
            "docs/build",
            Recorded::Skip,
        ),
        (&["src"], &["src/generated"], None, "target", Recorded::Skip),
        (
            &["src"],
            &["src/generated"],
            None,
            "target/debris.o",
            Recorded::Skip,
        ),
        (&["src"], &["src/generated"], None, "other", Recorded::Skip),
        // nested exclude, selection Some(&["src"])
        (
            &["src"],
            &["src/generated"],
            Some(&["src"]),
            "src",
            Recorded::Take,
        ),
        (
            &["src"],
            &["src/generated"],
            Some(&["src"]),
            "src/lib.rs",
            Recorded::Take,
        ),
        (
            &["src"],
            &["src/generated"],
            Some(&["src"]),
            "src/generated",
            Recorded::Skip,
        ),
        (
            &["src"],
            &["src/generated"],
            Some(&["src"]),
            "src/generated/table.rs",
            Recorded::Skip,
        ),
        (
            &["src"],
            &["src/generated"],
            Some(&["src"]),
            "docs",
            Recorded::Skip,
        ),
        (
            &["src"],
            &["src/generated"],
            Some(&["src"]),
            "docs/build",
            Recorded::Skip,
        ),
        (
            &["src"],
            &["src/generated"],
            Some(&["src"]),
            "target",
            Recorded::Skip,
        ),
        (
            &["src"],
            &["src/generated"],
            Some(&["src"]),
            "target/debris.o",
            Recorded::Skip,
        ),
        (
            &["src"],
            &["src/generated"],
            Some(&["src"]),
            "other",
            Recorded::Skip,
        ),
    ];

    fn pattern(value: &str) -> CapturePattern {
        CapturePattern::new(value).expect("the fixture pattern is a portable scope")
    }

    fn capture(include: &[&str], exclude: &[&str]) -> Capture {
        Capture {
            include: include.iter().map(|e| pattern(e)).collect(),
            exclude: exclude.iter().map(|e| pattern(e)).collect(),
            unmapped: giwri_grammar::UnmappedPolicy::Warn,
        }
    }

    const fn recorded(answer: BoundaryDisposition) -> Recorded {
        match answer {
            BoundaryDisposition::Included => Recorded::Take,
            BoundaryDisposition::Traverse => Recorded::Traverse,
            BoundaryDisposition::Excluded { .. } | BoundaryDisposition::Unmapped => Recorded::Skip,
        }
    }

    #[test]
    fn the_boundaries_answer_the_golden_table() {
        for (include, exclude, selection, node, expected) in GOLDEN {
            let grant = capture(include, exclude);
            let node = pattern(node);
            let reserved = ReservedPaths::empty();
            let answer = match selection {
                None => CaptureBoundary::new(&grant, &reserved).participation(&node),
                Some(entries) => {
                    let selection = capture(entries, &[]);
                    RefinedBoundary::new(&grant, &reserved, &selection).participation(&node)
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
