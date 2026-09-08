//! The frozen v1 Merkle record for immutable directory/state trees.
//!
//! `docs/persistence-schema-freeze-requirements.md` §6 settles the shape:
//! entries sorted bytewise by name, each carrying the name, a small closed
//! entry kind, and the child [`ContentDigest`], canonically encoded and
//! digested under [`DigestDomain::Tree`]. This module is that record and
//! nothing else — it performs no filesystem I/O and knows nothing about how
//! bytes are stored or fetched. It is the identity layer a store is built
//! under, not a store.
//!
//! # Why subtree digests are first-class
//!
//! A `Directory` entry's child is itself a tree digest, so a tree slot
//! (`docs/authored-surface-schema.md`, "Slots") resolves to an existing
//! subtree digest by reading it off an entry rather than by copying bytes.
//! [`TreeRecord::resolve`] walks a path across record boundaries for exactly
//! that purpose, borrowing each intermediate record from a caller-supplied
//! loader so the walk stays storage-agnostic.
//!
//! # The frozen v1 tree encoding
//!
//! A tree record encodes to one JSON object holding a `schema` version marker
//! and an `entries` array, under the same conventions the workspace's other
//! canonical records follow (RFC 8785: members in sorted order, minimal
//! escapes, no insignificant whitespace). Because a tree record is a closed
//! fixed shape whose only variable text is entry names and rendered digests,
//! the encoder is written here as a direct deterministic byte emission rather
//! than by routing a general JSON value model through JCS — `giwri-domain`
//! carries no such model, and must not depend on the crate that does.
//!
//! ```text
//! {"entries":[{"child":"<digest>","kind":"<kind>","name":"<name>"}],"schema":1}
//! ```
//!
//! Two consequences of that shape are deliberate rather than incidental:
//!
//! - **Entries are a JSON array, not a JSON object keyed by name.** RFC 8785
//!   sorts object members by UTF-16 code unit, while the freeze requires
//!   entries sorted *bytewise* by name. The two orders disagree for names
//!   above the basic multilingual plane, so entry order is carried by an
//!   array whose order this module fixes, and only the fixed ASCII member
//!   names (`child`, `kind`, `name`, `entries`, `schema`) are subject to the
//!   JSON member ordering rule — where both orders trivially agree.
//! - **Every member is present on every entry.** Nothing is elided for
//!   compactness, so an entry's encoding never depends on its kind.
//!
//! Changing any of this requires a new digest derivation context, never a
//! silent reuse of `giwri:v1:tree`.

use crate::digest::{ContentDigest, DigestDomain};
use crate::error::ErrorCode;
use std::fmt;

/// The canonical-record schema version every v1 tree record carries.
const TREE_RECORD_SCHEMA: u8 = 1;

/// What a tree entry names, as a closed vocabulary.
///
/// The set is deliberately minimal: it is what a POSIX-shaped immutable
/// project tree must distinguish in order to be published back to a mutable
/// filesystem without losing meaning. Widening it later is a new schema
/// version, not an additive change, because the encoded keyword participates
/// in the tree digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TreeEntryKind {
    /// A regular file. The child is the payload's `file-content` digest.
    File,
    /// A regular file whose owner-execute bit is set. GIWRI records only that
    /// one bit: full POSIX modes, ownership, and timestamps are deliberately
    /// outside immutable tree identity, since they would make otherwise equal
    /// content fail to converge.
    ExecutableFile,
    /// A symbolic link. The child is the digest of the link's **raw
    /// target-path bytes** under the `file-content` domain — the link is
    /// identified by what it points at, textually and unresolved, so a tree
    /// containing a dangling or absolute link still has one stable identity.
    /// Use [`TreeEntry::symlink`] rather than digesting the target by hand.
    Symlink,
    /// A subdirectory. The child is another tree record's `tree` digest, so
    /// subtrees are shared by identity and never copied.
    Directory,
}

impl TreeEntryKind {
    /// Every entry kind the frozen v1 vocabulary admits.
    pub const ALL: [Self; 4] = [
        Self::File,
        Self::ExecutableFile,
        Self::Symlink,
        Self::Directory,
    ];

    /// The keyword this kind encodes as. Part of the digested bytes.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::ExecutableFile => "executable_file",
            Self::Symlink => "symlink",
            Self::Directory => "directory",
        }
    }

    /// The entry kind one encoded keyword names, or `None` when it names none.
    ///
    /// The inverse of [`Self::as_str`], for a record body that states the kind
    /// of an immutable value and is read back later.
    #[must_use]
    pub fn of_str(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    /// The identity domain this kind's child digest must belong to.
    ///
    /// Enforcing this is what keeps a tree a Merkle tree: a `Directory` child
    /// is always another tree, and every leaf kind resolves to raw content.
    #[must_use]
    pub const fn child_domain(self) -> DigestDomain {
        match self {
            Self::File | Self::ExecutableFile | Self::Symlink => DigestDomain::FileContent,
            Self::Directory => DigestDomain::Tree,
        }
    }
}

impl fmt::Display for TreeEntryKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Error returned when a value cannot become part of a canonical tree record.
///
/// Every variant carries the offending name so a rejection locates itself
/// inside the tree being built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeError {
    /// A tree entry named nothing.
    EmptyName,
    /// A name contained `/`, which separates names rather than appearing in
    /// one.
    NameSeparator(String),
    /// A name contained a NUL byte, which no filesystem can round-trip.
    NameNulByte(String),
    /// A name contained a control character. GIWRI refuses these for the same
    /// portability reasons [`crate::LogicalPath`] does.
    NameControlCharacter(String),
    /// A name was `.` or `..`, which address a directory rather than name an
    /// entry within one.
    ReservedName(String),
    /// An entry's child digest belonged to a domain its kind cannot reference.
    ChildDomain {
        /// The entry that mismatched.
        name: String,
        /// The kind that was declared.
        kind: TreeEntryKind,
        /// The domain the supplied child digest actually belongs to.
        found: DigestDomain,
    },
    /// Entries were not supplied in bytewise name order.
    UnsortedEntries {
        /// The name that appeared first.
        previous: String,
        /// The name that followed it out of order.
        next: String,
    },
    /// Two entries claimed the same name.
    DuplicateName(String),
    /// Resolving a path revisited a subtree digest already open on the
    /// current walk.
    ///
    /// Under content addressing a genuine cycle requires a forged closure: a
    /// subtree's digest is derived from its own bytes, so an honestly built
    /// tree can never embed a not-yet-existing ancestor's digest. This is
    /// therefore fail-closed hardening against a hostile or malformed `load`
    /// closure (including one backed by deliberately corrupted storage),
    /// never a case an honest tree can reach.
    ResolutionCycle {
        /// The subtree digest the walk revisited.
        digest: ContentDigest,
    },
    /// Resolving a path would open more than [`TreeRecord::RESOLVE_DEPTH_LIMIT`]
    /// subtrees. Reachable only from a pathologically long segment list or a
    /// forged closure, for the same reason [`Self::ResolutionCycle`] is: an
    /// honest tree of any depth a real filesystem could produce stays
    /// comfortably under the ceiling.
    ResolutionDepthExceeded {
        /// The ceiling that was exceeded.
        limit: usize,
    },
}

impl TreeError {
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        ErrorCode::InvalidTreeRecord
    }
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => f.write_str("tree entry name must not be empty"),
            Self::NameSeparator(name) => {
                write!(f, "tree entry name '{name}' must not contain '/'")
            }
            Self::NameNulByte(name) => {
                write!(f, "tree entry name '{name}' must not contain a NUL byte")
            }
            Self::NameControlCharacter(name) => {
                write!(
                    f,
                    "tree entry name '{name}' must not contain control characters"
                )
            }
            Self::ReservedName(name) => {
                write!(f, "'{name}' addresses a directory and cannot name an entry")
            }
            Self::ChildDomain { name, kind, found } => write!(
                f,
                "tree entry '{name}' of kind {kind} requires a {} child digest, not {found}",
                kind.child_domain()
            ),
            Self::UnsortedEntries { previous, next } => write!(
                f,
                "tree entries must be sorted bytewise by name, but '{next}' follows '{previous}'"
            ),
            Self::DuplicateName(name) => {
                write!(f, "tree declares the entry name '{name}' twice")
            }
            Self::ResolutionCycle { digest } => write!(
                f,
                "resolving this path revisited subtree {digest}, which the walk already opened"
            ),
            Self::ResolutionDepthExceeded { limit } => write!(
                f,
                "resolving this path would open more than {limit} subtrees"
            ),
        }
    }
}

impl std::error::Error for TreeError {}

fn validate_name(name: &str) -> Result<(), TreeError> {
    if name.is_empty() {
        return Err(TreeError::EmptyName);
    }
    if name.contains('/') {
        return Err(TreeError::NameSeparator(name.to_owned()));
    }
    if name.contains('\0') {
        return Err(TreeError::NameNulByte(name.to_owned()));
    }
    if name.chars().any(char::is_control) {
        return Err(TreeError::NameControlCharacter(name.to_owned()));
    }
    if name == "." || name == ".." {
        return Err(TreeError::ReservedName(name.to_owned()));
    }
    Ok(())
}

/// One validated name-to-child binding within a tree record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    name: String,
    kind: TreeEntryKind,
    child: ContentDigest,
}

impl TreeEntry {
    /// Binds `name` to `child` as a `kind` entry.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError`] when `name` cannot name a filesystem entry, or
    /// when `child` belongs to a digest domain `kind` cannot reference — a
    /// `Directory` child must be a tree digest and every leaf kind's child
    /// must be a file-content digest.
    pub fn new(
        name: impl Into<String>,
        kind: TreeEntryKind,
        child: ContentDigest,
    ) -> Result<Self, TreeError> {
        Self::build(name.into(), kind, child)
    }

    /// The non-generic body of [`TreeEntry::new`]. Validation lives here so
    /// one copy of it is compiled and measured regardless of how many `Into`
    /// types call in.
    fn build(name: String, kind: TreeEntryKind, child: ContentDigest) -> Result<Self, TreeError> {
        validate_name(&name)?;
        if child.domain() != kind.child_domain() {
            return Err(TreeError::ChildDomain {
                name,
                kind,
                found: child.domain(),
            });
        }
        Ok(Self { name, kind, child })
    }

    /// Whether `name` can name an entry of a canonical tree.
    ///
    /// A walk that observes a mutable filesystem needs this answer *before* it
    /// has a child digest to bind — an entry it cannot name is one it must
    /// refuse rather than read, since reading it first would preserve bytes for
    /// a tree that can never contain them. The rule itself lives once, in the
    /// validation [`TreeEntry::new`] already performs; this is the same check
    /// asked without an entry.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError`] when `name` is empty, contains `/`, a NUL byte, or
    /// a control character, or is `.` or `..`.
    pub fn check_name(name: &str) -> Result<(), TreeError> {
        validate_name(name)
    }

    /// Binds `name` to a symbolic link pointing at `target`.
    ///
    /// The link's identity is the digest of the raw, unresolved target-path
    /// bytes under [`DigestDomain::FileContent`]; this constructor exists so
    /// that rule is applied in one place rather than restated at each call
    /// site.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError`] when `name` cannot name a filesystem entry.
    pub fn symlink(name: impl Into<String>, target: &[u8]) -> Result<Self, TreeError> {
        Self::build(
            name.into(),
            TreeEntryKind::Symlink,
            ContentDigest::compute(DigestDomain::FileContent, target),
        )
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn kind(&self) -> TreeEntryKind {
        self.kind
    }

    /// The identity of what this entry names — for a `Directory`, the subtree
    /// digest itself.
    #[must_use]
    pub const fn child(&self) -> &ContentDigest {
        &self.child
    }
}

/// An immutable, validated Merkle record of one directory state.
///
/// A `TreeRecord` that exists is already canonical: its entries are in
/// bytewise name order with no duplicates, and every child digest matches its
/// entry kind's domain. [`TreeRecord::encode`] is therefore total, and
/// [`TreeRecord::digest`] is the identity of exactly one directory state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRecord {
    entries: Vec<TreeEntry>,
}

impl TreeRecord {
    /// Builds a tree record from entries **already in bytewise name order**.
    ///
    /// The strict contract is deliberate. Sorting on the caller's behalf
    /// would silently accept two different orderings of the same input as
    /// equally canonical, which invites a caller to believe its own order is
    /// meaningful; refusing instead makes the canonical order visible at
    /// every construction site. Callers holding unordered entries sort by
    /// [`TreeEntry::name`] bytes first — for Rust's `str`, the default
    /// ordering already *is* bytewise over UTF-8.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError::UnsortedEntries`] when two adjacent entries are
    /// out of bytewise name order, and [`TreeError::DuplicateName`] when two
    /// entries share a name.
    pub fn new(entries: impl IntoIterator<Item = TreeEntry>) -> Result<Self, TreeError> {
        Self::from_ordered(entries.into_iter().collect())
    }

    /// The non-generic body of [`TreeRecord::new`].
    fn from_ordered(entries: Vec<TreeEntry>) -> Result<Self, TreeError> {
        for pair in entries.windows(2) {
            let (previous, next) = (&pair[0], &pair[1]);
            match previous.name.as_bytes().cmp(next.name.as_bytes()) {
                std::cmp::Ordering::Less => {}
                std::cmp::Ordering::Equal => {
                    return Err(TreeError::DuplicateName(next.name.clone()));
                }
                std::cmp::Ordering::Greater => {
                    return Err(TreeError::UnsortedEntries {
                        previous: previous.name.clone(),
                        next: next.name.clone(),
                    });
                }
            }
        }
        Ok(Self { entries })
    }

    /// The record's entries, in canonical bytewise name order.
    #[must_use]
    pub fn entries(&self) -> &[TreeEntry] {
        &self.entries
    }

    /// The entry `name` binds within this directory, if any.
    #[must_use]
    pub fn lookup(&self, name: &str) -> Option<&TreeEntry> {
        self.entries
            .binary_search_by(|entry| entry.name.as_bytes().cmp(name.as_bytes()))
            .ok()
            .map(|index| &self.entries[index])
    }

    /// The most subtrees one [`TreeRecord::resolve`] walk may open before it
    /// fails closed with [`TreeError::ResolutionDepthExceeded`].
    ///
    /// No directory tree a real filesystem produces approaches this depth;
    /// the ceiling exists to bound the work a single call does against a
    /// `segments` slice or `load` closure the caller does not fully control,
    /// not to accommodate any legitimate deep project.
    pub const RESOLVE_DEPTH_LIMIT: usize = 4096;

    /// Walks `segments` from this record and returns the entry the path
    /// names, or `None` when any segment is missing or an interior segment is
    /// not a directory.
    ///
    /// Resolution crosses record boundaries, and this layer performs no I/O,
    /// so `load` supplies each interior subtree by its digest. Returning the
    /// entry rather than only its child digest lets a caller check the
    /// resolved kind against a slot's declared `kind` in the same step; the
    /// subtree digest a tree slot wants is [`TreeEntry::child`] of the result.
    ///
    /// An empty `segments` yields `None`: a path of no segments names the
    /// directory itself, which no entry of this record describes.
    ///
    /// `load` is taken as `&mut dyn` rather than as a generic parameter so
    /// that one copy of the walk is compiled and measured no matter how many
    /// loaders a program has.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError::ResolutionDepthExceeded`] when `segments` would
    /// require opening more than [`Self::RESOLVE_DEPTH_LIMIT`] subtrees, and
    /// [`TreeError::ResolutionCycle`] when the walk would reopen a subtree
    /// digest it already opened earlier in the same call. Both are fail-closed
    /// hardening against a hostile or malformed `load` closure — an honest
    /// digest-addressed tree can never actually cycle — and the guard lives
    /// here once so every caller of `resolve`, in this crate or above it,
    /// inherits it rather than re-deriving its own.
    pub fn resolve<'a>(
        &'a self,
        segments: &[&str],
        load: &mut dyn FnMut(&ContentDigest) -> Option<&'a Self>,
    ) -> Result<Option<&'a TreeEntry>, TreeError> {
        if segments.len() > Self::RESOLVE_DEPTH_LIMIT {
            return Err(TreeError::ResolutionDepthExceeded {
                limit: Self::RESOLVE_DEPTH_LIMIT,
            });
        }
        let mut current = self;
        let mut resolved: Option<&'a TreeEntry> = None;
        let mut opened: std::collections::HashSet<ContentDigest> = std::collections::HashSet::new();
        for segment in segments.iter().copied() {
            if let Some(entry) = resolved {
                if entry.kind != TreeEntryKind::Directory {
                    return Ok(None);
                }
                let child = entry.child;
                if !opened.insert(child) {
                    return Err(TreeError::ResolutionCycle { digest: child });
                }
                let Some(next) = load(&child) else {
                    return Ok(None);
                };
                current = next;
            }
            let Some(entry) = current.lookup(segment) else {
                return Ok(None);
            };
            resolved = Some(entry);
        }
        Ok(resolved)
    }

    /// The frozen v1 canonical encoding of this record — the exact bytes
    /// [`TreeRecord::digest`] hashes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = String::from("{\"entries\":[");
        for (index, entry) in self.entries.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str("{\"child\":\"");
            // A rendered digest is `<domain>:<algo>:<hex>` and needs no
            // escaping by construction.
            out.push_str(&entry.child.to_string());
            out.push_str("\",\"kind\":\"");
            out.push_str(entry.kind.as_str());
            out.push_str("\",\"name\":\"");
            write_escaped_name(&entry.name, &mut out);
            out.push_str("\"}");
        }
        out.push_str("],\"schema\":");
        out.push_str(&TREE_RECORD_SCHEMA.to_string());
        out.push('}');
        out.into_bytes()
    }

    /// This directory state's content identity, under
    /// [`DigestDomain::Tree`].
    #[must_use]
    pub fn digest(&self) -> ContentDigest {
        ContentDigest::compute(DigestDomain::Tree, &self.encode())
    }
}

/// Writes `name` as the body of a JSON string.
///
/// Names cannot contain control characters, so RFC 8785 §3.2.2.2's two
/// mandatory two-character escapes are the only ones reachable; every other
/// permitted character is emitted literally, which is what "minimal escapes"
/// requires.
fn write_escaped_name(name: &str, out: &mut String) {
    for ch in name.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            other => out.push(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn file_digest(content: &[u8]) -> ContentDigest {
        ContentDigest::compute(DigestDomain::FileContent, content)
    }

    fn file(name: &str, content: &[u8]) -> TreeEntry {
        TreeEntry::new(name, TreeEntryKind::File, file_digest(content)).unwrap()
    }

    /// The small tree every byte-exact fixture below is anchored on. Its
    /// three entries cover every leaf kind, and their names are in bytewise
    /// order (`R` 0x52, `l` 0x6c, `r` 0x72).
    fn small_tree() -> TreeRecord {
        TreeRecord::new([
            file("README.md", b"readme\n"),
            TreeEntry::symlink("link", b"README.md").unwrap(),
            TreeEntry::new(
                "run.sh",
                TreeEntryKind::ExecutableFile,
                file_digest(b"#!/bin/sh\nexit 0\n"),
            )
            .unwrap(),
        ])
        .unwrap()
    }

    fn nested_tree() -> TreeRecord {
        TreeRecord::new([
            TreeEntry::new("docs", TreeEntryKind::Directory, small_tree().digest()).unwrap(),
            file("top.txt", b"top\n"),
        ])
        .unwrap()
    }

    fn encoded(record: &TreeRecord) -> String {
        String::from_utf8(record.encode()).unwrap()
    }

    const SMALL_TREE_DIGEST: &str =
        "tree:b3:6835cef6cf098d452fb337abd4e450e9bf976d98f60761813e241fa2a3238946";

    #[test]
    fn the_empty_tree_is_a_valid_record_with_a_pinned_identity() {
        let empty = TreeRecord::new([]).unwrap();
        assert!(empty.entries().is_empty());
        assert_eq!(encoded(&empty), r#"{"entries":[],"schema":1}"#);
        assert_eq!(
            empty.digest().to_string(),
            "tree:b3:338a8dd8616a770f1f875f65f85b67ca8ab602e78da6ef6f01e6134488ae42a9"
        );
        assert_eq!(empty.lookup("anything"), None);
    }

    #[test]
    fn the_small_tree_encodes_to_exactly_these_bytes() {
        let record = small_tree();
        assert_eq!(
            encoded(&record),
            concat!(
                r#"{"entries":["#,
                r#"{"child":"file-content:b3:1b82210939e86129ecfee60d6d0c8933550a1921dc8dccca35d292af56d0d616","kind":"file","name":"README.md"},"#,
                r#"{"child":"file-content:b3:c0681d3a7dc3053635176899676763480f5cb14723d848235fe57fbb3cacaeef","kind":"symlink","name":"link"},"#,
                r#"{"child":"file-content:b3:46fe16aa56b3ed432dfbb25ac3d33c5fdfe11683deaadb1767271c8f29dc1e10","kind":"executable_file","name":"run.sh"}"#,
                r#"],"schema":1}"#,
            )
        );
        assert_eq!(record.digest().to_string(), SMALL_TREE_DIGEST);
        assert!(record.digest().verifies(&record.encode()));
    }

    /// A symlink's child is the digest of its raw, unresolved target bytes
    /// under the file-content domain — the rule §6 leaves to the record.
    #[test]
    fn a_symlink_child_digests_its_raw_target_bytes() {
        let link = TreeEntry::symlink("link", b"README.md").unwrap();
        assert_eq!(link.kind(), TreeEntryKind::Symlink);
        assert_eq!(link.child(), &file_digest(b"README.md"));

        // Unresolved: a dangling absolute target still has one identity, and
        // it differs from the identity of a file whose *contents* are that
        // path only because the link kind is part of the encoded entry.
        let dangling = TreeEntry::symlink("link", b"/nowhere").unwrap();
        assert_ne!(dangling.child(), link.child());

        let as_file = file("link", b"README.md");
        assert_eq!(as_file.child(), link.child());
        assert_ne!(
            TreeRecord::new([as_file]).unwrap().digest(),
            TreeRecord::new([link]).unwrap().digest()
        );
    }

    #[test]
    fn the_nested_tree_carries_its_subtree_digest_verbatim() {
        let record = nested_tree();
        assert_eq!(
            encoded(&record),
            concat!(
                r#"{"entries":["#,
                r#"{"child":"tree:b3:6835cef6cf098d452fb337abd4e450e9bf976d98f60761813e241fa2a3238946","kind":"directory","name":"docs"},"#,
                r#"{"child":"file-content:b3:682f913362cd08b6e4e2258ce219fe535fcb4612ef0448b5b958f542598d9db6","kind":"file","name":"top.txt"}"#,
                r#"],"schema":1}"#,
            )
        );
        assert_eq!(
            record.digest().to_string(),
            "tree:b3:39ab4b579f47c4faa6d36a74416c5281b9850e6e0316df9ff6f576d760720264"
        );
        // The subtree digest appears in the parent unchanged: a tree slot
        // reads it off without rehashing or copying the subtree.
        assert_eq!(
            record.lookup("docs").unwrap().child().to_string(),
            SMALL_TREE_DIGEST
        );
    }

    #[test]
    fn a_name_needing_json_escapes_escapes_minimally() {
        let record = TreeRecord::new([file(r#"a"b\c"#, b"x")]).unwrap();
        assert!(encoded(&record).ends_with(r#","name":"a\"b\\c"}],"schema":1}"#));
        assert_eq!(record.lookup(r#"a"b\c"#).unwrap().name(), r#"a"b\c"#);
    }

    /// Bytewise order is not UTF-16 code-unit order. U+FFFD encodes as
    /// `EF BF BD` and U+10000 as `F0 90 80 80`, so bytewise puts U+FFFD
    /// first; UTF-16 would put U+10000 first, because its lead surrogate
    /// D800 sorts below FFFD. RFC 8785 orders *object members* by UTF-16,
    /// which is exactly why tree entries are an array this module orders.
    #[test]
    fn entry_order_is_bytewise_not_utf16_or_naive() {
        let astral = file("\u{10000}", b"astral");
        let bmp = file("\u{fffd}", b"replacement");
        assert!(TreeRecord::new([bmp.clone(), astral.clone()]).is_ok());
        assert_eq!(
            TreeRecord::new([astral, bmp]),
            Err(TreeError::UnsortedEntries {
                previous: "\u{10000}".to_owned(),
                next: "\u{fffd}".to_owned(),
            })
        );

        // Multi-byte UTF-8 always sorts after ASCII, bytewise.
        let ascii = file("z", b"z");
        let accented = file("\u{e9}", b"e-acute");
        assert!(TreeRecord::new([ascii.clone(), accented.clone()]).is_ok());
        assert_eq!(
            TreeRecord::new([accented, ascii]),
            Err(TreeError::UnsortedEntries {
                previous: "\u{e9}".to_owned(),
                next: "z".to_owned(),
            })
        );
    }

    /// The constructor's strict contract: a different insertion order is a
    /// rejection, not a silent re-sort, so one canonical order is visible at
    /// every construction site.
    #[test]
    fn reordered_and_duplicated_entries_are_rejected_rather_than_normalized() {
        let first = file("a", b"a");
        let second = file("b", b"b");
        assert_eq!(
            TreeRecord::new([second.clone(), first.clone()]),
            Err(TreeError::UnsortedEntries {
                previous: "b".to_owned(),
                next: "a".to_owned(),
            })
        );
        assert_eq!(
            TreeRecord::new([first.clone(), file("a", b"different")]),
            Err(TreeError::DuplicateName("a".to_owned()))
        );

        let record = TreeRecord::new([first, second]).unwrap();
        assert_eq!(record.entries().len(), 2);
        assert_eq!(record.entries()[0].name(), "a");
    }

    #[test]
    fn the_digest_changes_when_any_name_kind_or_child_changes() {
        let baseline = small_tree().digest();

        let renamed = TreeRecord::new([
            file("README.mdx", b"readme\n"),
            TreeEntry::symlink("link", b"README.md").unwrap(),
            TreeEntry::new(
                "run.sh",
                TreeEntryKind::ExecutableFile,
                file_digest(b"#!/bin/sh\nexit 0\n"),
            )
            .unwrap(),
        ])
        .unwrap();
        assert_ne!(renamed.digest(), baseline);

        let rekinded = TreeRecord::new([
            file("README.md", b"readme\n"),
            TreeEntry::symlink("link", b"README.md").unwrap(),
            file("run.sh", b"#!/bin/sh\nexit 0\n"),
        ])
        .unwrap();
        assert_ne!(rekinded.digest(), baseline);

        let rechilded = TreeRecord::new([
            file("README.md", b"readme!\n"),
            TreeEntry::symlink("link", b"README.md").unwrap(),
            TreeEntry::new(
                "run.sh",
                TreeEntryKind::ExecutableFile,
                file_digest(b"#!/bin/sh\nexit 0\n"),
            )
            .unwrap(),
        ])
        .unwrap();
        assert_ne!(rechilded.digest(), baseline);

        // A changed subtree propagates: that is the whole point of Merkle
        // identity.
        let restructured =
            TreeRecord::new([
                TreeEntry::new("docs", TreeEntryKind::Directory, rechilded.digest()).unwrap(),
            ])
            .unwrap();
        let original =
            TreeRecord::new([TreeEntry::new("docs", TreeEntryKind::Directory, baseline).unwrap()])
                .unwrap();
        assert_ne!(restructured.digest(), original.digest());
    }

    #[test]
    fn a_child_digest_must_belong_to_its_kinds_domain() {
        let tree = small_tree().digest();
        let content = file_digest(b"x");

        assert_eq!(
            TreeEntry::new("d", TreeEntryKind::Directory, content),
            Err(TreeError::ChildDomain {
                name: "d".to_owned(),
                kind: TreeEntryKind::Directory,
                found: DigestDomain::FileContent,
            })
        );
        for kind in [
            TreeEntryKind::File,
            TreeEntryKind::ExecutableFile,
            TreeEntryKind::Symlink,
        ] {
            assert_eq!(
                TreeEntry::new("f", kind, tree),
                Err(TreeError::ChildDomain {
                    name: "f".to_owned(),
                    kind,
                    found: DigestDomain::Tree,
                })
            );
            assert_eq!(kind.child_domain(), DigestDomain::FileContent);
        }
        assert_eq!(TreeEntryKind::Directory.child_domain(), DigestDomain::Tree);

        // Unrelated domains are refused too: a tree never references a
        // collection value or a normalized definition as file content.
        assert_eq!(
            TreeEntry::new(
                "f",
                TreeEntryKind::File,
                ContentDigest::compute(DigestDomain::CollectionValue, b"[]"),
            ),
            Err(TreeError::ChildDomain {
                name: "f".to_owned(),
                kind: TreeEntryKind::File,
                found: DigestDomain::CollectionValue,
            })
        );
    }

    #[test]
    fn entry_names_must_be_able_to_name_a_filesystem_entry() {
        let child = file_digest(b"x");
        let reject = |name: &str| TreeEntry::new(name, TreeEntryKind::File, child).unwrap_err();

        // The same rule, asked without an entry to bind, is the same rule.
        for name in ["", "a/b", "a\u{0}b", "a\u{7f}b", ".", ".."] {
            assert_eq!(
                TreeEntry::check_name(name).expect_err("no entry can be named this"),
                reject(name)
            );
        }
        assert_eq!(TreeEntry::check_name("README.md"), Ok(()));

        assert_eq!(reject(""), TreeError::EmptyName);
        assert_eq!(reject("a/b"), TreeError::NameSeparator("a/b".to_owned()));
        assert_eq!(
            reject("a\u{0}b"),
            TreeError::NameNulByte("a\u{0}b".to_owned())
        );
        assert_eq!(
            reject("a\u{7f}b"),
            TreeError::NameControlCharacter("a\u{7f}b".to_owned())
        );
        assert_eq!(reject("."), TreeError::ReservedName(".".to_owned()));
        assert_eq!(reject(".."), TreeError::ReservedName("..".to_owned()));
        assert_eq!(
            TreeEntry::symlink("../escape", b"t").unwrap_err(),
            TreeError::NameSeparator("../escape".to_owned())
        );

        // Names that merely look awkward remain legal, because filesystems
        // permit them and refusing would make real trees unrepresentable.
        for name in [".hidden", "...", "-", " leading space ", "\u{1f9b4}"] {
            assert_eq!(
                TreeEntry::new(name, TreeEntryKind::File, child)
                    .unwrap()
                    .name(),
                name
            );
        }
    }

    #[test]
    fn resolve_walks_subtrees_by_digest_without_copying_them() {
        let leaf = small_tree();
        let root = nested_tree();
        let store: HashMap<ContentDigest, TreeRecord> =
            [(leaf.digest(), leaf.clone())].into_iter().collect();
        let mut load = |digest: &ContentDigest| store.get(digest);

        let resolved = root
            .resolve(&["docs", "run.sh"], &mut load)
            .unwrap()
            .unwrap();
        assert_eq!(resolved.kind(), TreeEntryKind::ExecutableFile);
        assert_eq!(resolved.child(), leaf.lookup("run.sh").unwrap().child());

        // A tree slot reads a subtree digest straight off the entry.
        let subtree = root.resolve(&["docs"], &mut load).unwrap().unwrap();
        assert_eq!(subtree.kind(), TreeEntryKind::Directory);
        assert_eq!(subtree.child().to_string(), SMALL_TREE_DIGEST);
        assert_eq!(
            root.resolve(&["top.txt"], &mut load)
                .unwrap()
                .unwrap()
                .name(),
            "top.txt"
        );

        // No segments names the directory itself, which no entry describes.
        assert_eq!(root.resolve(&[], &mut load), Ok(None));
        // Missing name, non-directory interior segment, and an unavailable
        // subtree each fail closed.
        assert_eq!(root.resolve(&["absent"], &mut load), Ok(None));
        assert_eq!(root.resolve(&["top.txt", "deeper"], &mut load), Ok(None));
        assert_eq!(
            root.resolve(&["docs", "run.sh"], &mut |_: &ContentDigest| None),
            Ok(None)
        );
    }

    /// A forged closure that hands back the very record it was asked to open
    /// creates a directory that (were the guard absent) would let a repeated
    /// segment name reopen the same subtree indefinitely. Under real content
    /// addressing this cannot happen honestly — this loader is the forgery
    /// the doc comment describes.
    #[test]
    fn a_forged_cyclic_closure_fails_closed_instead_of_looping() {
        let cyclic = TreeRecord::new([TreeEntry::new(
            "self",
            TreeEntryKind::Directory,
            small_tree().digest(),
        )
        .unwrap()])
        .unwrap();
        let mut load = |_: &ContentDigest| Some(&cyclic);

        let error = cyclic
            .resolve(&["self", "self", "self"], &mut load)
            .unwrap_err();
        assert_eq!(
            error,
            TreeError::ResolutionCycle {
                digest: small_tree().digest()
            }
        );
        assert_eq!(
            error.to_string(),
            format!(
                "resolving this path revisited subtree {}, which the walk already opened",
                small_tree().digest()
            )
        );
    }

    /// A `segments` slice longer than the ceiling fails closed before any
    /// lookup happens, regardless of whether the tree or loader are honest.
    #[test]
    fn a_path_deeper_than_the_ceiling_fails_closed() {
        let root = small_tree();
        let deep: Vec<&str> =
            std::iter::repeat_n("x", TreeRecord::RESOLVE_DEPTH_LIMIT + 1).collect();

        let error = root
            .resolve(&deep, &mut |_: &ContentDigest| None)
            .unwrap_err();
        assert_eq!(
            error,
            TreeError::ResolutionDepthExceeded {
                limit: TreeRecord::RESOLVE_DEPTH_LIMIT
            }
        );
        assert_eq!(
            error.to_string(),
            format!(
                "resolving this path would open more than {} subtrees",
                TreeRecord::RESOLVE_DEPTH_LIMIT
            )
        );

        // Exactly at the ceiling is still permitted; only exceeding it fails.
        let at_limit: Vec<&str> =
            std::iter::repeat_n("x", TreeRecord::RESOLVE_DEPTH_LIMIT).collect();
        assert_eq!(
            root.resolve(&at_limit, &mut |_: &ContentDigest| None),
            Ok(None)
        );
    }

    #[test]
    fn entry_kinds_render_their_frozen_keywords() {
        let keywords: Vec<&str> = TreeEntryKind::ALL
            .into_iter()
            .map(TreeEntryKind::as_str)
            .collect();
        assert_eq!(
            keywords,
            ["file", "executable_file", "symlink", "directory"]
        );
        for kind in TreeEntryKind::ALL {
            assert_eq!(kind.to_string(), kind.as_str());
        }
    }

    #[test]
    fn tree_error_messages_are_stable_and_coded() {
        let cases = [
            (TreeError::EmptyName, "tree entry name must not be empty"),
            (
                TreeError::NameSeparator("a/b".to_owned()),
                "tree entry name 'a/b' must not contain '/'",
            ),
            (
                TreeError::NameNulByte("ab".to_owned()),
                "tree entry name 'ab' must not contain a NUL byte",
            ),
            (
                TreeError::NameControlCharacter("ab".to_owned()),
                "tree entry name 'ab' must not contain control characters",
            ),
            (
                TreeError::ReservedName("..".to_owned()),
                "'..' addresses a directory and cannot name an entry",
            ),
            (
                TreeError::ChildDomain {
                    name: "d".to_owned(),
                    kind: TreeEntryKind::Directory,
                    found: DigestDomain::FileContent,
                },
                "tree entry 'd' of kind directory requires a tree child digest, not file-content",
            ),
            (
                TreeError::UnsortedEntries {
                    previous: "b".to_owned(),
                    next: "a".to_owned(),
                },
                "tree entries must be sorted bytewise by name, but 'a' follows 'b'",
            ),
            (
                TreeError::DuplicateName("a".to_owned()),
                "tree declares the entry name 'a' twice",
            ),
        ];

        for (error, message) in cases {
            assert_eq!(error.to_string(), message);
            assert_eq!(error.code(), ErrorCode::InvalidTreeRecord);
        }
    }
}
