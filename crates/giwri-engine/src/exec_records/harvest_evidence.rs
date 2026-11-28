use crate::execution_view::{ExecutionView, leaf_content};
use crate::harvest::{CandidateChange, HarvestError, harvest_candidates};
use crate::record_encoding::{BodyReader, RecordDecodeError, member};
use giwri_domain::{CanonicalJson, ContentDigest, DigestDomain, TreeEntryKind};
use giwri_grammar::{Disposition, ViewPath};
use giwri_store::{ContentStore, PhysicalObjectStore, StoreError};
use std::fmt;
use std::io;

/// How one entry in a persistence-eligible scope differs from the state that
/// scope was initialized with, with its content preserved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HarvestedChange {
    /// The entry was not in the initialized base.
    Added {
        /// What kind of entry it is.
        kind: TreeEntryKind,
        /// Its preserved content, absent for a directory.
        value: Option<ContentDigest>,
    },
    /// The entry was in the base and is now something else.
    Modified {
        /// What kind of entry it now is.
        kind: TreeEntryKind,
        /// Its preserved content, absent for a directory.
        value: Option<ContentDigest>,
    },
    /// The entry was in the base and is gone.
    Removed,
}

impl HarvestedChange {
    /// The stable keyword this change is recorded as.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Added { .. } => "added",
            Self::Modified { .. } => "modified",
            Self::Removed => "removed",
        }
    }

    /// The preserved content, when this change has any.
    #[must_use]
    pub const fn value(&self) -> Option<ContentDigest> {
        match self {
            Self::Added { value, .. } | Self::Modified { value, .. } => *value,
            Self::Removed => None,
        }
    }
}

/// One preserved difference a Waking made to a persistence-eligible scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarvestedValue {
    pub(super) scope: ViewPath,
    pub(super) path: ViewPath,
    pub(super) change: HarvestedChange,
}

impl HarvestedValue {
    #[must_use]
    pub const fn scope(&self) -> &ViewPath {
        &self.scope
    }

    #[must_use]
    pub const fn path(&self) -> &ViewPath {
        &self.path
    }

    #[must_use]
    pub const fn change(&self) -> &HarvestedChange {
        &self.change
    }

    pub(super) fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![
            member("change", CanonicalJson::string(self.change.keyword())),
            member("path", CanonicalJson::string(self.path.as_node())),
            member("scope", CanonicalJson::string(self.scope.as_node())),
        ];
        if let HarvestedChange::Added { kind, .. } | HarvestedChange::Modified { kind, .. } =
            &self.change
        {
            members.push(member("kind", CanonicalJson::string(kind.as_str())));
        }
        if let Some(value) = self.change.value() {
            members.push(member("value", CanonicalJson::string(value.to_string())));
        }
        CanonicalJson::object_of_distinct_members(members)
    }
}

impl HarvestedValue {
    /// Reads a harvested item's preserved content identity after validating
    /// the complete item shape.
    ///
    /// The optional members are optional in exactly one direction: `kind` is
    /// written when — and only when — the change added or modified something,
    /// and `value` when that something had preserved content. A body that states
    /// either for a removal is one this encoder never wrote, and reading past it
    /// would be reading a change GIWRI did not record.
    pub(super) fn content_reference(
        value: &CanonicalJson,
    ) -> Result<Option<ContentDigest>, RecordDecodeError> {
        BodyReader::item("harvested", value, |item| {
            let removed = item.named("change", |change| match change {
                "added" | "modified" => Some(false),
                "removed" => Some(true),
                _ => None,
            })?;
            for spelled in ["path", "scope"] {
                ViewPath::new(item.text(spelled)?).map_err(|error| {
                    RecordDecodeError::Malformed(format!("harvested {spelled}: {error}"))
                })?;
            }
            let kind = item.optional_text("kind")?;
            let preserved = item
                .optional_text("value")?
                .map(|text| {
                    text.parse()
                        .map_err(|_| RecordDecodeError::UnreadableValue {
                            member: "value".to_owned(),
                            value: text.to_owned(),
                        })
                })
                .transpose()?;
            if removed {
                return match (kind, preserved) {
                    (None, None) => Ok(None),
                    _ => Err(RecordDecodeError::Malformed(
                        "a removed harvested entry states a kind or a value".to_owned(),
                    )),
                };
            }
            let stated = kind.ok_or_else(|| {
                RecordDecodeError::Malformed(
                    "an added or modified harvested entry states no kind".to_owned(),
                )
            })?;
            if TreeEntryKind::of_str(stated).is_none() {
                return Err(RecordDecodeError::UnreadableValue {
                    member: "kind".to_owned(),
                    value: stated.to_owned(),
                });
            }
            // A directory has no preserved content of its own, so an absent
            // value is an ordinary reading rather than an omission.
            Ok(preserved)
        })
    }

    pub(super) fn validate(value: &CanonicalJson) -> Result<(), RecordDecodeError> {
        Self::content_reference(value).map(|_| ())
    }
}

/// Which terminal outcomes retain eligible writable state as evidence.
///
/// `docs/storage-and-execution-view-semantics.md` §13 splits harvesting into
/// *what can be harvested*, settled by binding type, and *which eligible state
/// is retained*, settled by terminal persistence policy. V1's authored surface
/// declares no retention policy, so the second half is this small seam rather
/// than a field nobody can write.
///
/// The default retains for every disposition, and that is not laxity: an
/// `evidence-from` binding of a consumer admitted on `execution_failed` or `contract_failed`
/// has nothing to bind unless the failing attempt's eligible state was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EvidenceRetention {
    /// Retain eligible state whatever the attempt came to.
    #[default]
    Always,
    /// Retain eligible state only from an attempt that satisfied its contract.
    OnlyWhenResolved,
}

impl EvidenceRetention {
    /// Whether an attempt classified `disposition` retains its eligible state.
    #[must_use]
    pub const fn retains(self, disposition: Disposition) -> bool {
        match self {
            Self::Always => true,
            Self::OnlyWhenResolved => matches!(disposition, Disposition::Resolved),
        }
    }

    /// The stable keyword this policy is recorded as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::OnlyWhenResolved => "only_when_resolved",
        }
    }

    /// The policy one recorded keyword names, or `None` when it names none.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        [Self::Always, Self::OnlyWhenResolved]
            .into_iter()
            .find(|policy| policy.keyword() == value)
    }
}

/// The engine could not harvest, which is never a workflow outcome.
#[derive(Debug)]
pub enum HarvestEvidenceError {
    /// A persistence-eligible scope could not be observed.
    Unobservable(HarvestError),
    /// A harvested entry could not be read.
    Unreadable {
        /// The view path of the entry.
        path: ViewPath,
        /// What the operating system said.
        source: io::Error,
    },
    /// A harvested value could not be preserved.
    Storage(StoreError),
}

impl fmt::Display for HarvestEvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unobservable(error) => {
                write!(f, "eligible state could not be observed: {error}")
            }
            Self::Unreadable { path, source } => {
                write!(f, "{path} could not be read for harvesting: {source}")
            }
            Self::Storage(error) => write!(f, "a harvested value could not be preserved: {error}"),
        }
    }
}

impl std::error::Error for HarvestEvidenceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unobservable(error) => Some(error),
            Self::Unreadable { source, .. } => Some(source),
            Self::Storage(error) => Some(error),
        }
    }
}

impl From<StoreError> for HarvestEvidenceError {
    fn from(value: StoreError) -> Self {
        Self::Storage(value)
    }
}

impl From<HarvestError> for HarvestEvidenceError {
    fn from(value: HarvestError) -> Self {
        Self::Unobservable(value)
    }
}

/// Preserves every eligible difference this Waking made to its view.
///
/// Eligibility is not decided here and cannot be: `scratch` scopes have no
/// harvest root, a `scratch` subspace nested inside an `edit` or `create` tree
/// is a boundary the observing walk stops at, and `read` scopes are input
/// rather than product. There is no filter to get wrong, because there is
/// nothing ineligible to filter — which is what makes §10's guarantee that
/// scratch is never retained "regardless of Waking outcome or failure-retention
/// policy" hold even under [`EvidenceRetention::Always`].
///
/// # Errors
///
/// Returns [`HarvestEvidenceError`] when a scope cannot be observed, an entry
/// cannot be read, or a value cannot be preserved.
pub fn harvest_evidence<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    view: &ExecutionView,
) -> Result<Vec<HarvestedValue>, HarvestEvidenceError> {
    let mut harvested = Vec::new();
    for candidate in harvest_candidates(view)? {
        let change = match candidate.change() {
            CandidateChange::Removed => HarvestedChange::Removed,
            CandidateChange::Added(entry) | CandidateChange::Modified(entry) => {
                let value = match entry.kind() {
                    TreeEntryKind::Directory => None,
                    _ => Some(preserve_leaf(store, view, candidate.path())?),
                };
                let kind = entry.kind();
                if matches!(candidate.change(), CandidateChange::Added(_)) {
                    HarvestedChange::Added { kind, value }
                } else {
                    HarvestedChange::Modified { kind, value }
                }
            }
        };
        harvested.push(HarvestedValue {
            scope: candidate.scope().clone(),
            path: candidate.path().clone(),
            change,
        });
    }
    Ok(harvested)
}

/// Preserves the content of one non-directory entry, through the same rule
/// observation used to identify it.
pub(super) fn preserve_leaf<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    view: &ExecutionView,
    path: &ViewPath,
) -> Result<ContentDigest, HarvestEvidenceError> {
    let host = view.host_path(path);
    let unreadable = |source: io::Error| HarvestEvidenceError::Unreadable {
        path: path.clone(),
        source,
    };
    let metadata = std::fs::symlink_metadata(&host).map_err(unreadable)?;
    let (_, bytes) = leaf_content(&host, &metadata).map_err(unreadable)?;
    Ok(store.preserve(DigestDomain::FileContent, &bytes)?.digest())
}
