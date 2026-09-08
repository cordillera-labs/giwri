//! Merkle [`TreeRecord`]s preserved and loaded through the logical CAS.
//!
//! This module is a thin bridge, not a second identity layer: it Preserves
//! and loads exactly [`TreeRecord::encode`]'s bytes under
//! [`DigestDomain::Tree`], and every byte that comes back out is re-validated
//! through [`TreeRecord::new`] — the one constructor that already knows what
//! a canonical tree looks like. There is no parallel decoder here that
//! duplicates sortedness, duplicate-name, or child-domain checking; this
//! module only turns the frozen JSON syntax into the plain values
//! [`TreeEntry::new`] and [`TreeRecord::new`] already validate.
//!
//! # Children must already be durably preserved
//!
//! [`ContentStore::preserve_tree`] takes proof that every child a tree names
//! is already durably preserved, as a slice of [`Preserved`] tokens. A live
//! existence check (`contains`) was the other candidate design, but this
//! crate's own [`Preserved`] token exists precisely so *durably preserved*
//! is a fact the type system carries rather than one a caller reasons about
//! after the fact — `contains` only proves that *some* bytes sit at a
//! physical location, which planted, corrupted, or merely converged residue
//! could also satisfy. Requiring the caller's own `Preserved` proof for every
//! child keeps a preserved tree's own guarantee exactly as strong as a leaf
//! value's, and it costs no extra store I/O: the caller already holds these
//! tokens from preserving each child (a file, or a smaller `preserve_tree`)
//! before it can honestly build the parent [`TreeRecord`] that references
//! them.
//!
//! # `resolve_path` delegates the walk to `TreeRecord::resolve`
//!
//! [`ContentStore::resolve_path`] does not re-implement path walking. A
//! digest-addressed structure can only appear to cycle if the closure handing
//! out subtrees is dishonest, and [`TreeRecord::resolve`] already carries the
//! one guard against that (a visited-set and a depth ceiling) so every
//! caller inherits it uniformly. `resolve_path` first fetches, in a single
//! bounded pass over `path`'s segments, every subtree the walk could possibly
//! need into an ordinary in-memory cache — this pass cannot loop, because it
//! never visits more segments than `path` has — and then hands `resolve` a
//! closure that only reads that cache. The guard's cycle and depth
//! rejections therefore apply to storage-backed resolution exactly as they
//! do to the in-memory case `giwri-domain`'s own tests exercise.
//!
//! That prefetch pass never lets an unavailable or malformed subtree pass
//! silently into the cache-miss path: absence (a name genuinely not present,
//! or an interior entry that is not a directory) and unavailability (a named
//! subtree the store cannot actually produce) are different claims, and only
//! the former resolves to `Ok(None)`. GIWRI never treats missing local
//! content as evidence of absence, so [`ContentStore::resolve_path`] fails
//! closed with the real storage error the moment a needed subtree cannot be
//! loaded, rather than reporting it as though the path simply did not exist.

use crate::content::{ContentStore, Preserved};
use crate::object_store::PhysicalObjectStore;
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{
    ContentDigest, DigestDomain, LogicalPath, TreeEntry, TreeEntryKind, TreeRecord,
};
use std::collections::HashMap;

impl<P: PhysicalObjectStore> ContentStore<P> {
    /// Preserves `record` as a canonical v1 tree, returning only once it is
    /// durable.
    ///
    /// `children` must contain a [`Preserved`] proof for every distinct
    /// child digest `record`'s entries name — one for each leaf's content and
    /// one for each subtree, however those were obtained. Extra tokens for
    /// digests `record` does not reference are harmless and ignored.
    ///
    /// # Errors
    ///
    /// Returns [`StoreErrorKind::MissingContent`], located at the child
    /// digest, when `children` carries no proof for some entry's child —
    /// the same kind an ordinary [`ContentStore::load`] of that identity
    /// would report, since nothing establishes the child is actually there.
    /// Otherwise returns whatever storage failure prevented the tree's own
    /// bytes from becoming durable.
    pub fn preserve_tree(
        &self,
        record: &TreeRecord,
        children: &[Preserved],
    ) -> StoreResult<Preserved> {
        for entry in record.entries() {
            let child = *entry.child();
            if !children.iter().any(|proven| proven.digest() == child) {
                return Err(StoreError::new(
                    child.to_string(),
                    StoreErrorKind::MissingContent,
                ));
            }
        }
        self.preserve(DigestDomain::Tree, &record.encode())
    }

    /// Loads and re-validates the tree record preserved under `digest`.
    ///
    /// `load_tree(digest)?.digest() == *digest` is an invariant of this
    /// method, not merely a property of honestly-encoded trees: bytes that
    /// decode to a semantically valid record but are not themselves
    /// [`TreeRecord::encode`]'s exact canonical output (reordered members,
    /// incidental whitespace, a non-minimal escape) are rejected rather than
    /// accepted under a digest they do not actually hash to.
    ///
    /// # Errors
    ///
    /// Returns whatever [`ContentStore::load`] would for a missing or
    /// corrupted identity, or [`StoreErrorKind::MalformedTreeRecord`] when
    /// the loaded bytes are not valid JSON in the frozen tree shape, decode to
    /// entries [`TreeRecord::new`] refuses, or decode validly but do not
    /// re-encode to exactly the loaded bytes.
    pub fn load_tree(&self, digest: &ContentDigest) -> StoreResult<TreeRecord> {
        let bytes = self.load(digest)?;
        decode_tree(&digest.to_string(), &bytes)
    }

    /// Resolves `path` from the tree rooted at `root`, or `Ok(None)` when a
    /// segment name is genuinely absent from an available directory, or an
    /// interior segment names a non-directory entry (a symlink included).
    ///
    /// `Ok(None)` is strictly an absence answer, never an unavailability one:
    /// GIWRI never treats missing local content as evidence that something
    /// does not exist, so a directory entry that names a subtree the store
    /// cannot actually produce — because it was never preserved, or is
    /// corrupted — fails closed with the typed storage error instead, even
    /// though that entry's own directory is otherwise perfectly available.
    ///
    /// A symlink entry is a leaf: resolution never follows one to a further
    /// segment, matching how [`TreeRecord::resolve`] treats every non-`Directory`
    /// kind. Naming a symlink itself as the final segment still resolves to
    /// it.
    ///
    /// # Errors
    ///
    /// Returns a storage or decode failure from loading `root` or any subtree
    /// the walk opens — including [`StoreErrorKind::MissingContent`] for a
    /// directory entry whose named subtree is unavailable — or
    /// [`giwri_domain::TreeError::ResolutionCycle`] /
    /// [`giwri_domain::TreeError::ResolutionDepthExceeded`] (surfaced as
    /// [`StoreErrorKind::MalformedTreeRecord`]) when the walk itself is
    /// rejected by [`TreeRecord::resolve`]'s guard.
    pub fn resolve_path(
        &self,
        root: &ContentDigest,
        path: &LogicalPath,
    ) -> StoreResult<Option<TreeEntry>> {
        let root_record = self.load_tree(root)?;
        let segments: Vec<&str> = path.as_str().split('/').collect();
        let cache = self.preload_subtrees(&root_record, &segments)?;

        let mut load = |digest: &ContentDigest| cache.get(digest);
        root_record
            .resolve(&segments, &mut load)
            .map(<Option<&TreeEntry>>::cloned)
            .map_err(|error| {
                StoreError::new(
                    root.to_string(),
                    StoreErrorKind::MalformedTreeRecord(error.to_string()),
                )
            })
    }

    /// Fetches, ahead of the real walk, every subtree
    /// [`TreeRecord::resolve`] could open while walking `segments` from
    /// `root_record`.
    ///
    /// This pass mirrors `resolve`'s own directory-crossing shape closely
    /// enough to know what to fetch, and it stops early (without error) at
    /// exactly the two points that are genuine *absence*, matching what
    /// `resolve` itself would find at the same step: a segment name missing
    /// from the current directory, or an interior segment that is not a
    /// directory. It does not carry `resolve`'s cycle/depth authority — that
    /// guard lives once, in `resolve` itself, over the cache this method
    /// builds.
    ///
    /// Every subtree this pass *does* attempt to open is loaded with `?`, so
    /// an unavailable or malformed interior subtree propagates as a real
    /// error immediately, here, rather than surfacing later as a silent
    /// cache miss that `resolve` could mistake for the closure honestly
    /// having nothing to say (which `resolve` — with no notion of storage —
    /// treats as ordinary absence, `Ok(None)`). Absence and unavailability
    /// must never be conflated, so this method never lets an unavailable
    /// subtree fall through to that path.
    ///
    /// It can never loop, because it visits at most `segments.len()` entries
    /// no matter what those entries name, and it can never revisit a digest
    /// either: each step's child digest can only be known once its parent's
    /// bytes are fixed, and every parent along this single downward walk is
    /// itself a descendant of the step before it, so no step can ever name a
    /// digest a shallower step already opened. There is therefore no cache
    /// to consult here, only one to build for `resolve` to read afterward.
    fn preload_subtrees(
        &self,
        root_record: &TreeRecord,
        segments: &[&str],
    ) -> StoreResult<HashMap<ContentDigest, TreeRecord>> {
        let mut cache: HashMap<ContentDigest, TreeRecord> = HashMap::new();
        let mut current = root_record.clone();
        for segment in &segments[..segments.len().saturating_sub(1)] {
            let Some(entry) = current.lookup(segment) else {
                break;
            };
            if entry.kind() != TreeEntryKind::Directory {
                break;
            }
            let child = *entry.child();
            let loaded = self.load_tree(&child)?;
            cache.insert(child, loaded.clone());
            current = loaded;
        }
        Ok(cache)
    }
}

/// Decodes `bytes` as the frozen v1 tree JSON shape, feeding every extracted
/// field through [`TreeEntry::new`] and [`TreeRecord::new`] rather than
/// re-deriving their validation here, then requires the decoded record's own
/// canonical encoding to match `bytes` exactly — anything else under the tree
/// domain is malformed, not merely non-canonical.
fn decode_tree(location: &str, bytes: &[u8]) -> StoreResult<TreeRecord> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| malformed(location, error.to_string()))?;
    let object = value
        .as_object()
        .ok_or_else(|| malformed(location, "a tree record must be a JSON object".to_owned()))?;
    if object.len() != 2 {
        return Err(malformed(
            location,
            "a tree record must have exactly 'entries' and 'schema'".to_owned(),
        ));
    }

    let schema = object
        .get("schema")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| {
            malformed(
                location,
                "'schema' must be a non-negative integer".to_owned(),
            )
        })?;
    if schema != 1 {
        return Err(malformed(
            location,
            format!("unsupported tree record schema {schema}"),
        ));
    }

    let raw_entries = object
        .get("entries")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| malformed(location, "'entries' must be an array".to_owned()))?;

    let mut entries = Vec::with_capacity(raw_entries.len());
    for raw_entry in raw_entries {
        entries.push(decode_entry(location, raw_entry)?);
    }

    let record =
        TreeRecord::new(entries).map_err(|error| malformed(location, error.to_string()))?;

    // The frozen contract is that preserved tree bytes are *exactly*
    // `TreeRecord::encode()` — RFC 8785 member order, no insignificant
    // whitespace, minimal escapes. Everything above only checked that
    // `bytes` decode to a semantically valid record; a non-canonical
    // encoding of that same record (reordered members, extra whitespace,
    // a differently-escaped but equal name) would decode and validate
    // identically while hashing to a different digest than the one it was
    // loaded by. Requiring the exact byte round trip here is what makes
    // `load_tree(d).digest() == *d` an actual invariant rather than
    // something that merely holds for honestly-encoded bytes.
    if record.encode() != bytes {
        return Err(malformed(
            location,
            "the stored bytes are not the canonical tree encoding".to_owned(),
        ));
    }

    Ok(record)
}

/// Decodes one entry object's syntax, then hands its fields to
/// [`TreeEntry::new`] for the actual validation.
fn decode_entry(location: &str, raw_entry: &serde_json::Value) -> StoreResult<TreeEntry> {
    let object = raw_entry
        .as_object()
        .ok_or_else(|| malformed(location, "a tree entry must be a JSON object".to_owned()))?;
    if object.len() != 3 {
        return Err(malformed(
            location,
            "a tree entry must have exactly 'child', 'kind', and 'name'".to_owned(),
        ));
    }

    let name = entry_string(location, object, "name")?;
    let kind_keyword = entry_string(location, object, "kind")?;
    let child_rendered = entry_string(location, object, "child")?;

    let kind = TreeEntryKind::ALL
        .into_iter()
        .find(|candidate| candidate.as_str() == kind_keyword)
        .ok_or_else(|| {
            malformed(
                location,
                format!("unknown tree entry kind '{kind_keyword}'"),
            )
        })?;
    let child: ContentDigest = child_rendered
        .parse()
        .map_err(|error: giwri_domain::DigestError| malformed(location, error.to_string()))?;

    TreeEntry::new(name, kind, child).map_err(|error| malformed(location, error.to_string()))
}

fn entry_string(
    location: &str,
    object: &serde_json::Map<String, serde_json::Value>,
    member: &str,
) -> StoreResult<String> {
    object
        .get(member)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            malformed(
                location,
                format!("a tree entry '{member}' must be a string"),
            )
        })
}

fn malformed(location: &str, reason: String) -> StoreError {
    StoreError::new(location, StoreErrorKind::MalformedTreeRecord(reason))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assumed_durable::AssumedDurable;
    use crate::memory_objects::MemoryObjectStore;

    fn store() -> ContentStore<AssumedDurable<MemoryObjectStore>> {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    fn preserve_file(
        store: &ContentStore<AssumedDurable<MemoryObjectStore>>,
        content: &[u8],
    ) -> Preserved {
        store
            .preserve(DigestDomain::FileContent, content)
            .expect("preserves")
    }

    #[test]
    fn a_deep_tree_round_trips_and_shares_unchanged_subtrees() {
        let store = store();

        let leaf_file = preserve_file(&store, b"leaf contents");
        let leaf_tree =
            TreeRecord::new([
                TreeEntry::new("leaf.txt", TreeEntryKind::File, leaf_file.digest()).unwrap(),
            ])
            .unwrap();
        let leaf_preserved = store
            .preserve_tree(&leaf_tree, &[leaf_file])
            .expect("preserves the leaf directory");

        let sibling_file = preserve_file(&store, b"sibling contents");
        let root_tree = TreeRecord::new([
            TreeEntry::new("nested", TreeEntryKind::Directory, leaf_preserved.digest()).unwrap(),
            TreeEntry::new("sibling.txt", TreeEntryKind::File, sibling_file.digest()).unwrap(),
        ])
        .unwrap();
        let root_preserved = store
            .preserve_tree(&root_tree, &[leaf_preserved, sibling_file])
            .expect("preserves the root directory");

        let loaded_root = store.load_tree(&root_preserved.digest()).expect("loads");
        assert_eq!(loaded_root, root_tree);
        // load_tree's own invariant: what comes back hashes to the digest it
        // was loaded by.
        assert_eq!(loaded_root.digest(), root_preserved.digest());
        let loaded_leaf = store
            .load_tree(&loaded_root.lookup("nested").unwrap().child().to_owned())
            .expect("loads the shared subtree");
        assert_eq!(loaded_leaf, leaf_tree);
        assert_eq!(loaded_leaf.digest(), leaf_preserved.digest());

        // Changing the sibling leaves the shared subtree's digest untouched.
        let changed_sibling = preserve_file(&store, b"a different sibling");
        let changed_root = TreeRecord::new([
            TreeEntry::new("nested", TreeEntryKind::Directory, leaf_preserved.digest()).unwrap(),
            TreeEntry::new("sibling.txt", TreeEntryKind::File, changed_sibling.digest()).unwrap(),
        ])
        .unwrap();
        let changed_preserved = store
            .preserve_tree(&changed_root, &[leaf_preserved, changed_sibling])
            .expect("preserves the changed root");

        assert_ne!(changed_preserved.digest(), root_preserved.digest());
        assert_eq!(
            changed_root.lookup("nested").unwrap().child(),
            root_tree.lookup("nested").unwrap().child(),
            "an unchanged subtree keeps its digest when a sibling changes"
        );
    }

    #[test]
    fn bytes_that_do_not_decode_are_rejected_with_a_located_error() {
        let store = store();
        let preserved = store
            .preserve(DigestDomain::Tree, b"not json at all")
            .expect("preserves arbitrary bytes under the tree domain");

        let error = store
            .load_tree(&preserved.digest())
            .expect_err("malformed JSON is not a tree record");
        assert_eq!(error.location(), preserved.digest().to_string());
        assert!(matches!(
            error.kind(),
            StoreErrorKind::MalformedTreeRecord(_)
        ));
    }

    /// Bytes that decode to a semantically valid record — right entries,
    /// right sortedness, right domains — but are not themselves
    /// `TreeRecord::encode()`'s exact canonical output must still be
    /// rejected, even though they are honestly preserved under their own
    /// (necessarily different) content digest: since a digest is a function
    /// of the exact bytes, non-canonical bytes never collide with the
    /// canonical encoding's digest. Absent this check, `load_tree` would
    /// happily decode them into a `TreeRecord` whose own `.digest()` is the
    /// *canonical* digest — silently different from the digest this call
    /// loaded them by, breaking the `load_tree(d)?.digest() == *d` invariant.
    #[test]
    fn non_canonical_but_semantically_valid_bytes_are_rejected() {
        let store = store();
        let file = preserve_file(&store, b"x");

        // Same members, same values as a one-entry canonical tree, but with
        // the top-level members swapped and insignificant whitespace added,
        // and the entry's own members reordered too.
        let non_canonical = format!(
            r#"{{ "schema": 1, "entries": [ {{"name": "a", "kind": "file", "child": "{child}"}} ] }}"#,
            child = file.digest(),
        );
        let canonical_record =
            TreeRecord::new([TreeEntry::new("a", TreeEntryKind::File, file.digest()).unwrap()])
                .unwrap();
        assert_ne!(
            non_canonical.as_bytes(),
            canonical_record.encode().as_slice(),
            "the fixture must actually differ byte-for-byte from the canonical encoding"
        );

        let preserved = store
            .preserve(DigestDomain::Tree, non_canonical.as_bytes())
            .expect("preserves the non-canonical bytes honestly, under their own digest");
        assert_ne!(
            preserved.digest(),
            canonical_record.digest(),
            "distinct bytes must never collide onto the canonical record's digest"
        );

        let error = store
            .load_tree(&preserved.digest())
            .expect_err("non-canonical bytes are not a valid tree record");
        assert_eq!(error.location(), preserved.digest().to_string());
        assert!(matches!(
            error.kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("canonical")
        ));
    }

    #[test]
    fn bytes_that_decode_but_violate_tree_invariants_are_rejected() {
        let store = store();
        let file = preserve_file(&store, b"x");

        // Two entries share the name "a": TreeRecord::new refuses this, and
        // load_tree must refuse it the same way rather than trusting the
        // stored bytes.
        let hand_built = format!(
            concat!(
                r#"{{"entries":[{{"child":"{child}","kind":"file","name":"a"}},"#,
                r#"{{"child":"{child}","kind":"file","name":"a"}}],"schema":1}}"#,
            ),
            child = file.digest(),
        );
        let preserved = store
            .preserve(DigestDomain::Tree, hand_built.as_bytes())
            .expect("preserves hand-built bytes that parse as JSON");

        let error = store
            .load_tree(&preserved.digest())
            .expect_err("a duplicate name is not a valid tree record");
        assert_eq!(error.location(), preserved.digest().to_string());
        assert!(matches!(
            error.kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("twice")
        ));
    }

    #[test]
    fn a_child_domain_violation_surviving_to_storage_is_still_rejected() {
        let store = store();
        let tree_shaped = TreeRecord::new([]).unwrap();
        let subtree = store
            .preserve_tree(&tree_shaped, &[])
            .expect("preserves the empty subtree");

        // A "file" entry whose child is a tree digest: TreeEntry::new refuses
        // this domain mismatch on decode, exactly as it would on construction.
        let hand_built = format!(
            r#"{{"entries":[{{"child":"{child}","kind":"file","name":"a"}}],"schema":1}}"#,
            child = subtree.digest(),
        );
        let preserved = store
            .preserve(DigestDomain::Tree, hand_built.as_bytes())
            .expect("preserves");

        let error = store
            .load_tree(&preserved.digest())
            .expect_err("a domain mismatch is not a valid tree record");
        assert!(matches!(
            error.kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("file-content")
        ));
    }

    #[test]
    fn every_malformed_syntax_shape_is_a_located_rejection() {
        let store = store();
        let reject = |bytes: &'static [u8]| {
            let preserved = store
                .preserve(DigestDomain::Tree, bytes)
                .expect("preserves the raw bytes");
            store
                .load_tree(&preserved.digest())
                .expect_err("not a valid tree record")
        };

        assert!(matches!(
            reject(b"[]").kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("object")
        ));
        assert!(matches!(
            reject(br#"{"entries":[],"schema":1,"extra":true}"#).kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("exactly 'entries'")
        ));
        assert!(matches!(
            reject(br#"{"entries":[],"schema":"1"}"#).kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("non-negative integer")
        ));
        assert!(matches!(
            reject(br#"{"entries":[],"schema":2}"#).kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("unsupported")
        ));
        assert!(matches!(
            reject(br#"{"entries":"nope","schema":1}"#).kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("'entries' must be an array")
        ));
        assert!(matches!(
            reject(br#"{"entries":[7],"schema":1}"#).kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("entry must be a JSON object")
        ));
        assert!(matches!(
            reject(br#"{"entries":[{"child":"x","kind":"file"}],"schema":1}"#).kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("exactly 'child'")
        ));
        assert!(matches!(
            reject(br#"{"entries":[{"child":7,"kind":"file","name":"a"}],"schema":1}"#).kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("'child' must be a string")
        ));
        assert!(matches!(
            reject(br#"{"entries":[{"child":"x","kind":7,"name":"a"}],"schema":1}"#).kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("'kind' must be a string")
        ));
        assert!(matches!(
            reject(br#"{"entries":[{"child":"x","kind":7,"name":"a"}],"schema":1}"#).kind(),
            StoreErrorKind::MalformedTreeRecord(_)
        ));
        assert!(matches!(
            reject(br#"{"entries":[{"child":"x","kind":"orbit","name":"a"}],"schema":1}"#).kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("unknown tree entry kind")
        ));
        assert!(matches!(
            reject(
                br#"{"entries":[{"child":"not-a-digest","kind":"file","name":"a"}],"schema":1}"#
            )
            .kind(),
            StoreErrorKind::MalformedTreeRecord(_)
        ));
    }

    #[test]
    fn preserving_a_tree_without_proof_for_every_child_is_rejected() {
        let store = store();
        let file = preserve_file(&store, b"x");
        let record =
            TreeRecord::new([TreeEntry::new("a", TreeEntryKind::File, file.digest()).unwrap()])
                .unwrap();

        let error = store
            .preserve_tree(&record, &[])
            .expect_err("no proof was supplied for the child");
        assert_eq!(error.location(), file.digest().to_string());
        assert_eq!(error.kind(), &StoreErrorKind::MissingContent);

        // With the proof supplied, the same tree preserves.
        store
            .preserve_tree(&record, &[file])
            .expect("preserves once the child is proven");
    }

    #[test]
    fn loading_a_tree_nothing_was_preserved_under_is_the_ordinary_missing_content_error() {
        let store = store();
        let never = ContentDigest::compute(DigestDomain::Tree, b"never preserved");

        let error = store.load_tree(&never).expect_err("nothing is stored here");
        assert_eq!(error.kind(), &StoreErrorKind::MissingContent);
    }

    #[test]
    fn resolve_path_walks_directories_and_never_follows_a_symlink() {
        let store = store();
        let file = preserve_file(&store, b"contents");
        let target = preserve_file(&store, b"run.sh");
        let leaf = TreeRecord::new([
            TreeEntry::new("run.sh", TreeEntryKind::File, file.digest()).unwrap(),
            TreeEntry::symlink("shortcut", b"run.sh").unwrap(),
        ])
        .unwrap();
        let leaf_preserved = store
            .preserve_tree(&leaf, &[file, target])
            .expect("preserves");

        let root = TreeRecord::new([TreeEntry::new(
            "docs",
            TreeEntryKind::Directory,
            leaf_preserved.digest(),
        )
        .unwrap()])
        .unwrap();
        let root_preserved = store
            .preserve_tree(&root, &[leaf_preserved])
            .expect("preserves");

        let resolved = store
            .resolve_path(
                &root_preserved.digest(),
                &LogicalPath::new("docs/run.sh").unwrap(),
            )
            .expect("resolves")
            .expect("the path exists");
        assert_eq!(resolved.kind(), TreeEntryKind::File);
        assert_eq!(resolved.child(), &file.digest());

        // The symlink itself, named directly, resolves as a leaf.
        let symlink_entry = store
            .resolve_path(
                &root_preserved.digest(),
                &LogicalPath::new("docs/shortcut").unwrap(),
            )
            .expect("resolves")
            .expect("the symlink exists");
        assert_eq!(symlink_entry.kind(), TreeEntryKind::Symlink);

        // Walking *through* the symlink as though it were a directory does
        // not traverse the filesystem; it fails closed like any other
        // non-directory interior segment.
        assert_eq!(
            store
                .resolve_path(
                    &root_preserved.digest(),
                    &LogicalPath::new("docs/shortcut/run.sh").unwrap(),
                )
                .expect("resolves"),
            None
        );

        // An absent path resolves to Ok(None), not an error.
        assert_eq!(
            store
                .resolve_path(
                    &root_preserved.digest(),
                    &LogicalPath::new("docs/absent").unwrap()
                )
                .expect("resolves"),
            None
        );
    }

    /// Absence and unavailability are different claims. A name genuinely not
    /// present in an available directory resolves to `Ok(None)`; a directory
    /// entry that names a subtree the store cannot actually produce (missing,
    /// or malformed) must never be read as "the path does not exist" — GIWRI
    /// never treats missing local content as evidence of absence. This test
    /// forges the unavailable case directly at the physical seam (not through
    /// `preserve_tree`, whose child-first discipline `resolve_path` itself
    /// cannot see) to prove `resolve_path` still distinguishes the two.
    #[test]
    fn resolve_path_distinguishes_absence_from_an_unavailable_interior_subtree() {
        let store = store();

        // A genuinely absent name in an otherwise fully available tree.
        let leaf = TreeRecord::new([]).unwrap();
        let leaf_preserved = store.preserve_tree(&leaf, &[]).expect("preserves");
        let root = TreeRecord::new([TreeEntry::new(
            "docs",
            TreeEntryKind::Directory,
            leaf_preserved.digest(),
        )
        .unwrap()])
        .unwrap();
        let root_preserved = store
            .preserve_tree(&root, &[leaf_preserved])
            .expect("preserves");
        assert_eq!(
            store
                .resolve_path(
                    &root_preserved.digest(),
                    &LogicalPath::new("docs/nothing-here").unwrap(),
                )
                .expect("an absent name is not a storage failure"),
            None
        );

        // A directory entry naming a subtree that was never preserved. Built
        // by hand-preserving the root's own bytes, since `preserve_tree`
        // itself refuses to create this structure (invariant 3).
        let never_preserved = ContentDigest::compute(DigestDomain::Tree, b"never preserved");
        let forged_root =
            TreeRecord::new([
                TreeEntry::new("docs", TreeEntryKind::Directory, never_preserved).unwrap(),
            ])
            .unwrap();
        let forged_root_preserved = store
            .preserve(DigestDomain::Tree, &forged_root.encode())
            .expect("preserves the root bytes directly, bypassing preserve_tree's proof check");

        let error = store
            .resolve_path(
                &forged_root_preserved.digest(),
                &LogicalPath::new("docs/anything").unwrap(),
            )
            .expect_err("an unavailable interior subtree must fail closed, not read as absence");
        assert_eq!(error.kind(), &StoreErrorKind::MissingContent);
        assert_eq!(error.location(), never_preserved.to_string());
    }

    /// A genuine subtree cycle cannot survive real storage: `load_tree`
    /// verifies every digest against its bytes, and a tree's digest is a
    /// function of its own already-fixed bytes, so no two honestly-hashed
    /// records can name each other. `giwri-domain`'s own tests exercise
    /// [`giwri_domain::TreeError::ResolutionCycle`] directly with a hand-rolled dishonest
    /// loader; the one guard failure `resolve_path` can actually reach
    /// through verified storage is the depth ceiling, from an ordinary
    /// oversized path.
    #[test]
    fn resolve_path_surfaces_the_depth_guard_for_an_oversized_path() {
        let store = store();
        let leaf = TreeRecord::new([]).unwrap();
        let mut current = store.preserve_tree(&leaf, &[]).expect("preserves");
        for _ in 0..4 {
            let record = TreeRecord::new([TreeEntry::new(
                "next",
                TreeEntryKind::Directory,
                current.digest(),
            )
            .unwrap()])
            .unwrap();
            current = store.preserve_tree(&record, &[current]).expect("preserves");
        }

        let deep_path: Vec<&str> =
            std::iter::repeat_n("next", TreeRecord::RESOLVE_DEPTH_LIMIT + 1).collect();
        let path = LogicalPath::new(deep_path.join("/")).unwrap();

        let error = store
            .resolve_path(&current.digest(), &path)
            .expect_err("a path deeper than the ceiling is rejected");
        assert!(matches!(
            error.kind(),
            StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("more than")
        ));
    }
}
