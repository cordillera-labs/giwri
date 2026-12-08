//! Read-only comparison of verified Merkle trees.

use crate::{ContentStore, PhysicalObjectStore, StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{ContentDigest, DigestDomain, TreeEntry, TreeEntryKind, TreeRecord};
use std::collections::BTreeMap;

/// One side of a changed path, with its verified payload for a file or link.
pub struct ComparedEntry {
    /// The portable entry kind, including executable intent for regular files.
    pub kind: TreeEntryKind,
    /// The entry's immutable content identity.
    pub digest: ContentDigest,
    /// File bytes or raw symlink target bytes. Empty for directories.
    pub bytes: Vec<u8>,
}

/// An addition, deletion, or modification at a single relative path.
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
    fn new(prefix: String, before: Option<TreeRecord>, after: Option<TreeRecord>) -> Self {
        let mut entries = BTreeMap::<_, EntryPair>::new();
        for entry in before.iter().flat_map(TreeRecord::entries) {
            entries.entry(entry.name().to_owned()).or_default().0 = Some(entry.clone());
        }
        for entry in after.iter().flat_map(TreeRecord::entries) {
            entries.entry(entry.name().to_owned()).or_default().1 = Some(entry.clone());
        }
        Self { prefix, entries: entries.into_values() }
    }

    fn next_change(&mut self) -> Option<(String, EntryPair)> {
        let (before, after) = self.entries.find(|(before, after)| before != after)?;
        let entry = before.as_ref().or(after.as_ref()).expect("entry on either side");
        Some((format!("{}{}", self.prefix, entry.name()), (before, after)))
    }
}

fn is_directory(entry: &TreeEntry) -> bool {
    entry.kind() == TreeEntryKind::Directory
}

impl<P: PhysicalObjectStore> ContentStore<P> {
    /// Visits changed paths in depth-first, bytewise component order.
    ///
    /// Both root identities must name readable canonical trees. Identical
    /// entries in the two trees are pruned by identity. A directory present on
    /// both sides is represented by its descendant changes. An added or
    /// removed directory is visited before its contents, even when empty.
    /// The visitor can discard changes to bound its output while verification
    /// continues through the changed portion. Only publish a report after
    /// this method succeeds.
    ///
    /// # Errors
    ///
    /// Returns a domain, storage or decode error if a root or any object
    /// needed to describe a change cannot be verified.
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
        let mut stack = vec![DirectoryComparison::new(String::new(), Some(before_tree), Some(after_tree))];
        while let Some(directory) = stack.last_mut() {
            let Some((path, (before, after))) = directory.next_change() else {
                stack.pop();
                continue;
            };
            let old_dir = self.comparison_subtree(before.as_ref())?;
            let new_dir = self.comparison_subtree(after.as_ref())?;
            let child = (old_dir.is_some() || new_dir.is_some())
                .then(|| DirectoryComparison::new(format!("{path}/"), old_dir, new_dir));
            if !before.as_ref().is_some_and(is_directory) || !after.as_ref().is_some_and(is_directory) {
                visit(TreeChange {
                    path,
                    before: self.comparison_entry(before.as_ref())?,
                    after: self.comparison_entry(after.as_ref())?,
                });
            }
            stack.extend(child);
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
        entry.filter(|entry| is_directory(entry))
            .map(|entry| self.load_tree(entry.child()))
            .transpose()
    }

    fn comparison_entry(&self, entry: Option<&TreeEntry>) -> StoreResult<Option<ComparedEntry>> {
        entry.map(|entry| {
            Ok(ComparedEntry {
                kind: entry.kind(),
                digest: *entry.child(),
                bytes: if is_directory(entry) { Vec::new() } else { self.load(entry.child())? },
            })
        }).transpose()
    }
}

#[cfg(test)]
mod tests;
