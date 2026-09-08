//! The observation half of terminal harvesting: what a Waking actually did to
//! the writable parts of its execution view.
//!
//! `docs/storage-and-execution-view-semantics.md` §13 splits terminal
//! harvesting into two questions. *What state can be harvested* is settled by
//! binding type, and is answered here. *Which eligible state is retained* is
//! settled by terminal persistence policy against a classified outcome, and is
//! not answered here at all — this module preserves nothing, records nothing,
//! and reaches no registry. It reports differences.
//!
//! # Candidates are differences, not contents
//!
//! An `edit` scope begins from inherited immutable content, so reporting its
//! whole final state would say nothing about what the Waking contributed.
//! Every candidate is therefore stated against the base the scope was
//! initialized with: an entry that appeared, an entry whose bytes or kind
//! changed, or an entry that was deleted. A `create` scope's base is empty
//! because §9 gives it a fresh namespace, so everything under it is an
//! addition — the same rule, not a second one.
//!
//! # Scratch is unreachable here rather than filtered out
//!
//! There is no mention of [`giwri_definition::BindingKind`] in this module.
//! There is nothing to mention: a scratch scope has no
//! [`HarvestRoot`](crate::HarvestRoot), and a scratch subspace nested inside an
//! `edit` or `create` tree is a boundary its enclosing root's walk stops at.
//! §10's guarantee that scratch content is never retained "regardless of Waking
//! outcome or failure-retention policy" therefore cannot be undone by a policy
//! decision, because no policy is consulted to reach it.

use crate::execution_view::{ExecutionView, ObservedEntry};
use giwri_definition::{ViewPath, ViewPathError};
use std::collections::BTreeSet;
use std::fmt;
use std::io;
use std::path::PathBuf;

/// How one entry differs from the state its scope was initialized with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CandidateChange {
    /// The entry was not in the initialized base.
    Added(ObservedEntry),
    /// The entry was in the base and is now something else.
    Modified(ObservedEntry),
    /// The entry was in the base and is gone.
    Removed,
}

/// One observed difference in a persistence-eligible scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarvestCandidate {
    scope: ViewPath,
    path: ViewPath,
    change: CandidateChange,
}

impl HarvestCandidate {
    /// The persistence-eligible scope this difference was observed in.
    #[must_use]
    pub const fn scope(&self) -> &ViewPath {
        &self.scope
    }

    /// The view path of the entry itself.
    #[must_use]
    pub const fn path(&self) -> &ViewPath {
        &self.path
    }

    #[must_use]
    pub const fn change(&self) -> &CandidateChange {
        &self.change
    }
}

/// What prevented a view from being observed.
#[derive(Debug)]
pub enum HarvestError {
    /// A writable scope could not be walked.
    Unreadable { scope: ViewPath, source: io::Error },
    /// An entry exists under a scope but its name cannot form a view path, so
    /// GIWRI cannot state where it is. Reporting it under a guessed or
    /// sanitized path would misidentify the candidate, so it is refused.
    Unnameable {
        scope: ViewPath,
        name: String,
        source: ViewPathError,
    },
}

impl fmt::Display for HarvestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { scope, source } => {
                write!(f, "{scope} could not be observed: {source}")
            }
            Self::Unnameable {
                scope,
                name,
                source,
            } => write!(
                f,
                "{scope} holds an entry '{name}' with no view path: {source}"
            ),
        }
    }
}

impl std::error::Error for HarvestError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unreadable { source, .. } => Some(source),
            Self::Unnameable { source, .. } => Some(source),
        }
    }
}

/// Every difference the Waking made to the view's persistence-eligible scopes,
/// ordered by scope and then by path.
///
/// Read content is absent because it is input rather than product, and §13
/// declines to preserve it again merely for having appeared in a view. Scratch
/// content is absent because nothing here can reach it.
///
/// # Errors
///
/// Returns [`HarvestError`] when a scope cannot be walked, or when an entry's
/// name has no view path.
pub fn harvest_candidates(view: &ExecutionView) -> Result<Vec<HarvestCandidate>, HarvestError> {
    let mut candidates = Vec::new();
    for root in view.harvest_roots() {
        let scope = root.scope().view_path();
        let base = root.base();
        let current = root.observe().map_err(|source| HarvestError::Unreadable {
            scope: scope.clone(),
            source,
        })?;

        let names: BTreeSet<&String> = base.keys().chain(current.keys()).collect();
        for name in names {
            let change = match (base.get(name), current.get(name)) {
                (None, Some(entry)) => CandidateChange::Added(entry.clone()),
                (Some(before), Some(after)) if before != after => {
                    CandidateChange::Modified(after.clone())
                }
                (Some(_), None) => CandidateChange::Removed,
                // Unchanged inherited content is not something the Waking
                // produced, and an entry in neither map cannot be reached from
                // the union of their keys.
                (Some(_), Some(_)) | (None, None) => continue,
            };
            candidates.push(HarvestCandidate {
                scope: scope.clone(),
                path: entry_path(scope, name)?,
                change,
            });
        }
    }
    Ok(candidates)
}

/// The absolute view path of `name` beneath `scope`.
///
/// The empty name is the scope node itself, which is what a scope naming a
/// file or symlink observes: §8 gives such a node no descendants.
fn entry_path(scope: &ViewPath, name: &str) -> Result<ViewPath, HarvestError> {
    if name.is_empty() {
        return Ok(scope.clone());
    }
    let node = scope.as_node();
    let separator = if node == "/" { "" } else { "/" };
    ViewPath::new(format!("{node}{separator}{name}")).map_err(|source| HarvestError::Unnameable {
        scope: scope.clone(),
        name: name.to_owned(),
        source,
    })
}

/// The host paths of every persistence-eligible scope, for a caller that needs
/// to reach the observed entries themselves.
#[must_use]
pub fn harvestable_roots(view: &ExecutionView) -> Vec<PathBuf> {
    view.harvest_roots()
        .iter()
        .map(|root| root.scope().host_path().to_path_buf())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materialization_cache::{CopyMechanism, MaterializationCache};
    use crate::view_assembly::{BoundScope, MaterializationSource, ViewSpec, assemble};
    use giwri_definition::BindingKind;
    use giwri_domain::{ContentDigest, DigestDomain, TreeEntry, TreeEntryKind, TreeRecord};
    use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, Preserved};
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;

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

    fn source_tree(store: &Store) -> ContentDigest {
        let main = file(store, b"fn main() {}\n");
        let doomed = file(store, b"delete me\n");
        let record = TreeRecord::new([
            TreeEntry::new("doomed.rs", TreeEntryKind::File, doomed.digest()).unwrap(),
            TreeEntry::new("main.rs", TreeEntryKind::File, main.digest()).unwrap(),
        ])
        .unwrap();
        store
            .preserve_tree(&record, &[doomed, main])
            .unwrap()
            .digest()
    }

    struct Assembled {
        _project: crate::execution_view::Scratch,
        _views: crate::execution_view::Scratch,
        view: ExecutionView,
    }

    fn assembled(spec: &ViewSpec, store: &Store) -> Assembled {
        let project = crate::execution_view::Scratch::new();
        let views = crate::execution_view::Scratch::new();
        let cache = MaterializationCache::with_mechanism(project.path(), CopyMechanism::Cloning);
        let view = assemble(spec, store, &cache, &views.path().join("w0")).unwrap();
        Assembled {
            _project: project,
            _views: views,
            view,
        }
    }

    fn digest(content: &[u8]) -> ContentDigest {
        ContentDigest::compute(DigestDomain::FileContent, content)
    }

    #[test]
    fn an_untouched_view_yields_no_candidates() {
        let store = store();
        let spec = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Edit,
                path("/src"),
                MaterializationSource::Tree(source_tree(&store)),
            ),
            BoundScope::fresh(BindingKind::Create, path("/out")),
        ]);
        let assembled = assembled(&spec, &store);

        assert_eq!(harvest_candidates(&assembled.view).unwrap(), Vec::new());
        assert_eq!(
            harvestable_roots(&assembled.view),
            vec![
                assembled.view.host_path(&path("/out")),
                assembled.view.host_path(&path("/src")),
            ]
        );
    }

    #[test]
    fn additions_modifications_and_deletions_are_all_observed() {
        let store = store();
        let spec = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Edit,
                path("/src"),
                MaterializationSource::Tree(source_tree(&store)),
            ),
            BoundScope::fresh(BindingKind::Create, path("/out")),
        ]);
        let assembled = assembled(&spec, &store);
        let src = assembled.view.host_path(&path("/src"));
        let out = assembled.view.host_path(&path("/out"));

        fs::write(src.join("main.rs"), b"fn main() { changed() }\n").unwrap();
        fs::remove_file(src.join("doomed.rs")).unwrap();
        fs::create_dir(src.join("module")).unwrap();
        fs::write(src.join("module").join("new.rs"), b"// new\n").unwrap();
        std::os::unix::fs::symlink("main.rs", src.join("shortcut")).unwrap();
        fs::write(out.join("report.json"), b"{}\n").unwrap();

        let candidates = harvest_candidates(&assembled.view).unwrap();
        let rendered: Vec<(&str, &str)> = candidates
            .iter()
            .map(|candidate| (candidate.scope().as_node(), candidate.path().as_node()))
            .collect();
        assert_eq!(
            rendered,
            [
                ("/out", "/out/report.json"),
                ("/src", "/src/doomed.rs"),
                ("/src", "/src/main.rs"),
                ("/src", "/src/module"),
                ("/src", "/src/module/new.rs"),
                ("/src", "/src/shortcut"),
            ]
        );

        assert_eq!(
            candidates[0].change(),
            &CandidateChange::Added(ObservedEntry::new(
                TreeEntryKind::File,
                Some(digest(b"{}\n"))
            ))
        );
        assert_eq!(candidates[1].change(), &CandidateChange::Removed);
        assert_eq!(
            candidates[2].change(),
            &CandidateChange::Modified(ObservedEntry::new(
                TreeEntryKind::File,
                Some(digest(b"fn main() { changed() }\n"))
            ))
        );
        assert_eq!(
            candidates[3].change(),
            &CandidateChange::Added(ObservedEntry::new(TreeEntryKind::Directory, None))
        );
        assert_eq!(
            candidates[5].change(),
            &CandidateChange::Added(ObservedEntry::new(
                TreeEntryKind::Symlink,
                Some(digest(b"main.rs"))
            ))
        );
        assert_eq!(candidates[0].clone(), candidates[0]);
        assert!(format!("{:?}", candidates[0]).contains("Added"));
    }

    /// §17 case 13, at its strongest: everything else in the view is retained
    /// and scratch still contributes nothing, in either position.
    #[test]
    fn scratch_contributes_nothing_however_much_is_written_to_it() {
        let store = store();
        let spec = ViewSpec::new([
            BoundScope::fresh(BindingKind::Create, path("/work")),
            BoundScope::fresh(BindingKind::Scratch, path("/work/tmp")),
            BoundScope::fresh(BindingKind::Scratch, path("/tmp")),
        ]);
        let assembled = assembled(&spec, &store);
        let work = assembled.view.host_path(&path("/work"));

        fs::write(work.join("kept.txt"), b"kept").unwrap();
        for scratch in ["/work/tmp", "/tmp"] {
            let host = assembled.view.host_path(&path(scratch));
            fs::create_dir_all(host.join("deep").join("deeper")).unwrap();
            fs::write(host.join("deep").join("deeper").join("noise"), b"noise").unwrap();
            fs::write(host.join("noise"), b"noise").unwrap();
        }

        let candidates = harvest_candidates(&assembled.view).unwrap();
        let paths: Vec<&str> = candidates
            .iter()
            .map(|candidate| candidate.path().as_node())
            .collect();
        assert_eq!(paths, ["/work/kept.txt"]);
    }

    /// A nested `read` subpath is excluded by exactly the same boundary rule:
    /// input is not re-preserved merely for having appeared in a view.
    #[test]
    fn a_nested_read_subpath_is_not_observed_as_a_product() {
        let store = store();
        let vendored = file(&store, b"vendored\n");
        let spec = ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Edit,
                path("/src"),
                MaterializationSource::Tree(source_tree(&store)),
            ),
            BoundScope::inheriting(
                BindingKind::Read,
                path("/src/vendor.rs"),
                MaterializationSource::File {
                    content: vendored.digest(),
                    executable: false,
                },
            ),
        ]);
        let assembled = assembled(&spec, &store);

        fs::write(
            assembled.view.host_path(&path("/src")).join("added.rs"),
            b"// added\n",
        )
        .unwrap();

        let candidates = harvest_candidates(&assembled.view).unwrap();
        let paths: Vec<&str> = candidates
            .iter()
            .map(|candidate| candidate.path().as_node())
            .collect();
        assert_eq!(paths, ["/src/added.rs"]);
    }

    /// §8: an `edit` scope naming a file has no descendants, so the one
    /// candidate it can produce is the node itself.
    #[test]
    fn a_file_valued_scope_reports_its_own_node_as_the_candidate() {
        let store = store();
        let original = file(&store, b"original\n");
        let spec = ViewSpec::new([BoundScope::inheriting(
            BindingKind::Edit,
            path("/report.json"),
            MaterializationSource::File {
                content: original.digest(),
                executable: false,
            },
        )]);
        let assembled = assembled(&spec, &store);
        let host = assembled.view.host_path(&path("/report.json"));

        assert_eq!(harvest_candidates(&assembled.view).unwrap(), Vec::new());

        fs::write(&host, b"rewritten\n").unwrap();
        let candidates = harvest_candidates(&assembled.view).unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].path().as_node(), "/report.json");
        assert_eq!(candidates[0].scope().as_node(), "/report.json");
        assert_eq!(
            candidates[0].change(),
            &CandidateChange::Modified(ObservedEntry::new(
                TreeEntryKind::File,
                Some(digest(b"rewritten\n"))
            ))
        );

        // Deleting the node itself needs write authority over the *parent*,
        // which the structural root does not grant — exactly as §8 says, since
        // editing a node's contents is not authority over its entry in its
        // parent. Once granted, the disappearance is the candidate.
        let parent = assembled.view.root();
        fs::set_permissions(parent, fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_file(&host).unwrap();
        let removed = harvest_candidates(&assembled.view).unwrap();
        assert_eq!(removed[0].change(), &CandidateChange::Removed);
        assert_eq!(removed[0].path().as_node(), "/report.json");
    }

    #[test]
    fn a_root_scope_names_its_entries_without_a_doubled_separator() {
        let store = store();
        let spec = ViewSpec::new([BoundScope::fresh(BindingKind::Create, path("/"))]);
        let assembled = assembled(&spec, &store);
        fs::write(assembled.view.root().join("report.json"), b"{}\n").unwrap();

        let candidates = harvest_candidates(&assembled.view).unwrap();
        assert_eq!(candidates[0].path().as_node(), "/report.json");
        assert_eq!(candidates[0].scope().as_node(), "/");
    }

    #[test]
    fn an_unwalkable_scope_is_a_located_refusal() {
        let store = store();
        let spec = ViewSpec::new([BoundScope::fresh(BindingKind::Create, path("/out"))]);
        let assembled = assembled(&spec, &store);
        let out = assembled.view.host_path(&path("/out"));
        fs::set_permissions(&out, fs::Permissions::from_mode(0o000)).unwrap();

        let error = harvest_candidates(&assembled.view).expect_err("the scope cannot be read");
        assert!(matches!(error, HarvestError::Unreadable { .. }));
        assert!(error.to_string().starts_with("/out could not be observed:"));
        assert!(std::error::Error::source(&error).is_some());
        assert!(format!("{error:?}").contains("Unreadable"));

        fs::set_permissions(&out, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn an_entry_with_no_view_path_is_refused_rather_than_renamed() {
        let store = store();
        let spec = ViewSpec::new([BoundScope::fresh(BindingKind::Create, path("/out"))]);
        let assembled = assembled(&spec, &store);
        let out = assembled.view.host_path(&path("/out"));
        // A newline is a legal filename byte and an illegal view-path one.
        fs::write(out.join("re\nport"), b"{}\n").unwrap();

        let error = harvest_candidates(&assembled.view).expect_err("the name has no view path");
        assert!(matches!(error, HarvestError::Unnameable { .. }));
        assert!(error.to_string().contains("with no view path"));
        assert!(std::error::Error::source(&error).is_some());
    }
}
