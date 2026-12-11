//! Read-only comparison of verified Merkle trees.

use crate::{ContentStore, PhysicalObjectStore, StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{ContentDigest, DigestDomain, TreeEntry, TreeEntryKind, TreeRecord};
use std::collections::BTreeMap;

/// One side of a changed path, with its verified payload for a file or link.
#[derive(Debug)]
pub struct ComparedEntry {
    /// The portable entry kind, including executable intent for regular files.
    pub kind: TreeEntryKind,
    /// The entry's immutable content identity.
    pub digest: ContentDigest,
    /// File bytes or raw symlink target bytes. Empty for directories.
    pub bytes: Vec<u8>,
}

/// An addition, deletion, or modification at a single relative path.
#[derive(Debug)]
pub struct TreeChange {
    /// Slash-separated components relative to the compared roots.
    pub path: String,
    /// The old entry, if present.
    pub before: Option<ComparedEntry>,
    /// The new entry, if present.
    pub after: Option<ComparedEntry>,
}

type EntryPair = (Option<TreeEntry>, Option<TreeEntry>);

struct DirectoryComparison {
    prefix: String,
    entries: std::collections::btree_map::IntoValues<String, EntryPair>,
}

impl DirectoryComparison {
    fn new(prefix: String, before: Option<&TreeRecord>, after: Option<&TreeRecord>) -> Self {
        let mut entries = BTreeMap::<String, EntryPair>::new();
        for entry in before.into_iter().flat_map(TreeRecord::entries) {
            entries.entry(entry.name().to_owned()).or_default().0 = Some(entry.clone());
        }
        for entry in after.into_iter().flat_map(TreeRecord::entries) {
            entries.entry(entry.name().to_owned()).or_default().1 = Some(entry.clone());
        }
        Self {
            prefix,
            entries: entries.into_values(),
        }
    }

    fn next_change(&mut self) -> Option<(String, EntryPair)> {
        let (before, after) = self.entries.find(|(before, after)| before != after)?;
        let entry = before
            .as_ref()
            .or(after.as_ref())
            .expect("one side of a tree entry is present");
        Some((format!("{}{}", self.prefix, entry.name()), (before, after)))
    }
}

fn is_directory(entry: &TreeEntry) -> bool {
    entry.kind() == TreeEntryKind::Directory
}

impl<P: PhysicalObjectStore> ContentStore<P> {
    /// Visits changed paths in depth-first, bytewise component order.
    ///
    /// Identical entries are pruned by identity. A directory present on both
    /// sides is represented by its descendant changes. An added or removed
    /// directory is visited before its contents, including when it is empty.
    ///
    /// # Errors
    ///
    /// Returns a domain, storage or decode error if a root or any object needed
    /// to describe a change cannot be verified.
    pub fn compare_trees(
        &self,
        before: ContentDigest,
        after: ContentDigest,
        mut visit: impl FnMut(TreeChange),
    ) -> StoreResult<()> {
        let before_tree = self.comparison_root(&before)?;
        if before == after {
            return Ok(());
        }
        let after_tree = self.comparison_root(&after)?;
        let mut stack = vec![DirectoryComparison::new(
            String::new(),
            Some(&before_tree),
            Some(&after_tree),
        )];

        while let Some(directory) = stack.last_mut() {
            let Some((path, (before, after))) = directory.next_change() else {
                stack.pop();
                continue;
            };
            let old_dir = self.comparison_subtree(before.as_ref())?;
            let new_dir = self.comparison_subtree(after.as_ref())?;
            let child = (old_dir.is_some() || new_dir.is_some()).then(|| {
                DirectoryComparison::new(format!("{path}/"), old_dir.as_ref(), new_dir.as_ref())
            });
            if !before.as_ref().is_some_and(is_directory)
                || !after.as_ref().is_some_and(is_directory)
            {
                visit(TreeChange {
                    path,
                    before: self.comparison_entry(before.as_ref())?,
                    after: self.comparison_entry(after.as_ref())?,
                });
            }
            if let Some(child) = child {
                stack.push(child);
            }
        }
        Ok(())
    }

    fn comparison_root(&self, digest: &ContentDigest) -> StoreResult<TreeRecord> {
        if digest.domain() != DigestDomain::Tree {
            return Err(StoreError::new(
                digest.to_string(),
                StoreErrorKind::MalformedTreeRecord("expected a tree content identity".into()),
            ));
        }
        self.load_tree(digest)
    }

    fn comparison_subtree(&self, entry: Option<&TreeEntry>) -> StoreResult<Option<TreeRecord>> {
        entry
            .filter(|entry| is_directory(entry))
            .map(|entry| self.load_tree(entry.child()))
            .transpose()
    }

    fn comparison_entry(&self, entry: Option<&TreeEntry>) -> StoreResult<Option<ComparedEntry>> {
        entry
            .map(|entry| {
                Ok(ComparedEntry {
                    kind: entry.kind(),
                    digest: *entry.child(),
                    bytes: if is_directory(entry) {
                        Vec::new()
                    } else {
                        self.load(entry.child())?
                    },
                })
            })
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use crate::{AssumedDurable, ContentStore, MemoryObjectStore};
    use giwri_domain::{DigestDomain, TreeEntry, TreeEntryKind, TreeRecord};

    fn store() -> ContentStore<AssumedDurable<MemoryObjectStore>> {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    /// Every change the comparison visits, in visiting order, or the refusal
    /// that stopped it.
    fn compare(
        store: &ContentStore<AssumedDurable<MemoryObjectStore>>,
        before: giwri_domain::ContentDigest,
        after: giwri_domain::ContentDigest,
    ) -> crate::StoreResult<Vec<crate::TreeChange>> {
        let mut changes = Vec::new();
        store.compare_trees(before, after, |change| changes.push(change))?;
        Ok(changes)
    }

    #[test]
    fn reports_a_changed_file_at_its_project_relative_path() {
        let store = store();
        let before_file = store
            .preserve(DigestDomain::FileContent, b"before\n")
            .unwrap();
        let after_file = store
            .preserve(DigestDomain::FileContent, b"after\n")
            .unwrap();
        let before_tree = TreeRecord::new([TreeEntry::new(
            "notes.txt",
            TreeEntryKind::File,
            before_file.digest(),
        )
        .unwrap()])
        .unwrap();
        let before_tree = store.preserve_tree(&before_tree, &[before_file]).unwrap();
        let after_tree = TreeRecord::new([TreeEntry::new(
            "notes.txt",
            TreeEntryKind::File,
            after_file.digest(),
        )
        .unwrap()])
        .unwrap();
        let after_tree = store.preserve_tree(&after_tree, &[after_file]).unwrap();

        let changes = compare(&store, before_tree.digest(), after_tree.digest()).unwrap();

        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].path, "notes.txt");
        assert_eq!(
            changes[0].before.as_ref().unwrap().kind,
            TreeEntryKind::File
        );
        assert_eq!(changes[0].after.as_ref().unwrap().kind, TreeEntryKind::File);
        assert_ne!(
            changes[0].before.as_ref().unwrap().digest,
            changes[0].after.as_ref().unwrap().digest
        );
    }

    #[test]
    fn walks_nested_changes_in_stable_order_and_prunes_an_equal_subtree() {
        let store = store();
        let shared_file = store
            .preserve(DigestDomain::FileContent, b"unchanged")
            .unwrap();
        let shared_tree = TreeRecord::new([TreeEntry::new(
            "stable.txt",
            TreeEntryKind::File,
            shared_file.digest(),
        )
        .unwrap()])
        .unwrap();
        let shared_tree = store.preserve_tree(&shared_tree, &[shared_file]).unwrap();

        let old_nested_file = store.preserve(DigestDomain::FileContent, b"old").unwrap();
        let old_nested = TreeRecord::new([TreeEntry::new(
            "a.txt",
            TreeEntryKind::File,
            old_nested_file.digest(),
        )
        .unwrap()])
        .unwrap();
        let old_nested = store
            .preserve_tree(&old_nested, &[old_nested_file])
            .unwrap();
        let before = TreeRecord::new([
            TreeEntry::new("nested", TreeEntryKind::Directory, old_nested.digest()).unwrap(),
            TreeEntry::new("shared", TreeEntryKind::Directory, shared_tree.digest()).unwrap(),
        ])
        .unwrap();
        let before = store
            .preserve_tree(&before, &[old_nested, shared_tree])
            .unwrap();

        let new_nested_file = store.preserve(DigestDomain::FileContent, b"new").unwrap();
        let added_file = store.preserve(DigestDomain::FileContent, b"added").unwrap();
        let new_nested = TreeRecord::new([
            TreeEntry::new("a.txt", TreeEntryKind::File, new_nested_file.digest()).unwrap(),
            TreeEntry::new("z.txt", TreeEntryKind::File, added_file.digest()).unwrap(),
        ])
        .unwrap();
        let new_nested = store
            .preserve_tree(&new_nested, &[new_nested_file, added_file])
            .unwrap();
        let after = TreeRecord::new([
            TreeEntry::new("nested", TreeEntryKind::Directory, new_nested.digest()).unwrap(),
            TreeEntry::new("shared", TreeEntryKind::Directory, shared_tree.digest()).unwrap(),
        ])
        .unwrap();
        let after = store
            .preserve_tree(&after, &[new_nested, shared_tree])
            .unwrap();

        let paths = compare(&store, before.digest(), after.digest())
            .unwrap()
            .into_iter()
            .map(|change| change.path)
            .collect::<Vec<_>>();

        assert_eq!(paths, ["nested/a.txt", "nested/z.txt"]);
    }

    #[test]
    fn reports_empty_directories_type_changes_symlink_targets_and_executable_intent() {
        let store = store();
        let same_file = store
            .preserve(DigestDomain::FileContent, b"same bytes")
            .unwrap();
        let old_link = store
            .preserve(DigestDomain::FileContent, b"../old-target")
            .unwrap();
        let new_link = store
            .preserve(DigestDomain::FileContent, b"../new-target")
            .unwrap();
        let empty = TreeRecord::new([]).unwrap();
        let empty = store.preserve_tree(&empty, &[]).unwrap();

        let before_record = TreeRecord::new([
            TreeEntry::new("gone", TreeEntryKind::Directory, empty.digest()).unwrap(),
            TreeEntry::new("item", TreeEntryKind::File, same_file.digest()).unwrap(),
            TreeEntry::new("link", TreeEntryKind::Symlink, old_link.digest()).unwrap(),
            TreeEntry::new("mode", TreeEntryKind::File, same_file.digest()).unwrap(),
            TreeEntry::new("old-only", TreeEntryKind::File, same_file.digest()).unwrap(),
        ])
        .unwrap();
        let before = store
            .preserve_tree(&before_record, &[empty, same_file, old_link])
            .unwrap();
        let after_record = TreeRecord::new([
            TreeEntry::new("item", TreeEntryKind::Directory, empty.digest()).unwrap(),
            TreeEntry::new("link", TreeEntryKind::Symlink, new_link.digest()).unwrap(),
            TreeEntry::new("mode", TreeEntryKind::ExecutableFile, same_file.digest()).unwrap(),
            TreeEntry::new("new", TreeEntryKind::Directory, empty.digest()).unwrap(),
        ])
        .unwrap();
        let after = store
            .preserve_tree(&after_record, &[empty, same_file, new_link, old_link])
            .unwrap();

        let changes = compare(&store, before.digest(), after.digest()).unwrap();

        assert_eq!(
            changes
                .iter()
                .map(|change| change.path.as_str())
                .collect::<Vec<_>>(),
            ["gone", "item", "link", "mode", "new", "old-only"]
        );
        assert_eq!(changes[0].before.as_ref().unwrap().bytes.as_slice(), b"");
        assert!(changes[0].after.is_none());
        assert_eq!(
            changes[1].before.as_ref().unwrap().kind,
            TreeEntryKind::File
        );
        assert_eq!(
            changes[1].after.as_ref().unwrap().kind,
            TreeEntryKind::Directory
        );
        assert_eq!(changes[2].before.as_ref().unwrap().bytes, b"../old-target");
        assert_eq!(changes[2].after.as_ref().unwrap().bytes, b"../new-target");
        assert_eq!(
            changes[3].before.as_ref().unwrap().digest,
            changes[3].after.as_ref().unwrap().digest
        );
        assert_eq!(
            changes[3].after.as_ref().unwrap().kind,
            TreeEntryKind::ExecutableFile
        );
        assert!(changes[4].before.is_none());
        assert_eq!(changes[4].after.as_ref().unwrap().bytes.as_slice(), b"");
        assert!(changes[5].before.is_some());
        assert!(changes[5].after.is_none());
    }

    #[test]
    fn refuses_wrong_domain_missing_and_unreadable_tree_content() {
        let store = store();
        let file = store.preserve(DigestDomain::FileContent, b"leaf").unwrap();
        let empty = TreeRecord::new([]).unwrap();
        let empty = store.preserve_tree(&empty, &[]).unwrap();

        let wrong_domain = compare(&store, file.digest(), empty.digest()).unwrap_err();
        assert!(matches!(
            wrong_domain.kind(),
            crate::StoreErrorKind::MalformedTreeRecord(reason) if reason.contains("tree")
        ));

        let absent = giwri_domain::ContentDigest::compute(DigestDomain::Tree, b"absent");
        assert_eq!(
            compare(&store, absent, empty.digest()).unwrap_err().kind(),
            &crate::StoreErrorKind::MissingContent
        );

        let malformed = store
            .preserve(DigestDomain::Tree, b"not a canonical tree")
            .unwrap();
        let malformed = compare(&store, malformed.digest(), empty.digest()).unwrap_err();
        assert!(matches!(
            malformed.kind(),
            crate::StoreErrorKind::MalformedTreeRecord(_)
        ));

        let missing_child =
            giwri_domain::ContentDigest::compute(DigestDomain::FileContent, b"not preserved");
        let broken_tree =
            TreeRecord::new([
                TreeEntry::new("broken.txt", TreeEntryKind::File, missing_child).unwrap(),
            ])
            .unwrap();
        let broken_tree = store
            .preserve(DigestDomain::Tree, &broken_tree.encode())
            .unwrap();
        let error = compare(&store, empty.digest(), broken_tree.digest()).unwrap_err();
        assert_eq!(error.kind(), &crate::StoreErrorKind::MissingContent);
        assert_eq!(error.location(), missing_child.to_string());
    }
}
