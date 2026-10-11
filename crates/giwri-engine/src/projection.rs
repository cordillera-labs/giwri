//! Whether two immutable values bound into one execution view can both be
//! true at once.
//!
//! `docs/state-transition-and-dataflow-semantics.md` §3 states the law this
//! module implements:
//!
//! > Several bindings may name overlapping scopes without introducing priority
//! > or merge semantics. They are compatible exactly when every process-visible
//! > node in their overlap is described identically by all projections.
//!
//! So composition answers one question — *can one process-visible view satisfy
//! both of these declared facts?* — and it answers it three ways: the scopes are
//! disjoint and never meet; they meet and agree; or they meet and disagree, in
//! which case the disagreement is reported as an [`Overlap`] naming the exact
//! node and the exact values that could not both hold.
//!
//! # Agreement creates nothing
//!
//! §10 is emphatic that coherent overlap is not a merge: "If two incoming
//! immutable values project identical content onto the same process-visible
//! node(s), accepting both introduces no new state; each is simply evidence for
//! the same execution-view fact." [`Coherence::Agree`] therefore carries no
//! value. There is nothing to carry: the projections were already describing
//! the same thing, and synthesising a third value from them would be exactly
//! the implicit merge GIWRI refuses.
//!
//! Its converse is the two-trees case. Two different trees at one target
//! contradict even when their internal changes are disjoint, because a
//! projection is the *complete* state of its target rather than a patch over
//! it. A recursive union would be the "combining divergent state is
//! computation" rule broken by storage behaviour.
//!
//! # Borrowed algebras
//!
//! Two decisions this module needs are already settled elsewhere and are called
//! rather than restated. `giwri-grammar`'s [`containment`] decides whether
//! two declared targets overlap and which sits above the other, on the same
//! segment boundaries authoring-time diagnostics used. `giwri-store`'s
//! [`ContentStore::resolve_path`] walks a broad tree down to the node a narrow
//! projection asserts, carrying the cycle and depth guards every other caller
//! of that walk inherits. A second copy of either could disagree with the
//! answer a user has already been given.

use giwri_domain::CanonicalJson;
use giwri_domain::{ContentDigest, DigestDomain, LogicalPath, TreeEntry, TreeEntryKind};
use giwri_grammar::{AccessMode, Containment, ViewPath, containment};
use giwri_store::{ContentStore, PhysicalObjectStore, StoreResult};
use std::fmt;

use crate::record_encoding::{BodyReader, RecordDecodeError, member};

/// One immutable value, as the view sees it: what kind of node it is and which
/// content identity fills it.
///
/// The process-visible pair is exactly what a resolved [`TreeEntry`] carries,
/// which lets a narrow projection be compared against a broad tree's entry.
/// A JSON source also retains its separate semantic identity: its canonical
/// bytes become a file node, but that delivery projection is not a conversion
/// of the value's type or a replacement for its source digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ImmutableValue {
    kind: TreeEntryKind,
    content: ContentDigest,
    /// Semantic identity when the filesystem node is only a delivery
    /// projection of a differently typed value (currently JSON).
    semantic: Option<ContentDigest>,
}

/// Error returned when a value cannot describe a node of an execution view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueError {
    /// The content identity belongs to a domain this node kind cannot name — a
    /// directory whose child is not a tree, or a file whose child is.
    ChildDomain {
        /// The kind that was declared.
        kind: TreeEntryKind,
        /// The domain the supplied content identity actually belongs to.
        found: giwri_domain::DigestDomain,
    },
    /// A JSON-file projection named something other than a JSON value.
    SemanticDomain {
        /// The supplied semantic domain.
        found: DigestDomain,
    },
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChildDomain { kind, found } => write!(
                f,
                "a {kind} value requires a {} content identity, not {found}",
                kind.child_domain()
            ),
            Self::SemanticDomain { found } => {
                write!(
                    f,
                    "a JSON-file projection requires a JSON value, not {found}"
                )
            }
        }
    }
}

impl std::error::Error for ValueError {}

impl ImmutableValue {
    /// Names one immutable value of an execution view.
    ///
    /// # Errors
    ///
    /// Returns [`ValueError::ChildDomain`] when `content` belongs to a domain
    /// `kind` cannot reference. This is the same Merkle rule
    /// [`giwri_domain::TreeEntry::new`] enforces, so a value that could never
    /// appear inside a tree can never be asserted at a target either.
    pub fn new(kind: TreeEntryKind, content: ContentDigest) -> Result<Self, ValueError> {
        if content.domain() == kind.child_domain() {
            Ok(Self {
                kind,
                content,
                semantic: None,
            })
        } else {
            Err(ValueError::ChildDomain {
                kind,
                found: content.domain(),
            })
        }
    }

    /// The immutable whole-directory value one tree digest names.
    ///
    /// # Errors
    ///
    /// Returns [`ValueError::ChildDomain`] when `content` is not a tree.
    pub fn tree(content: ContentDigest) -> Result<Self, ValueError> {
        Self::new(TreeEntryKind::Directory, content)
    }

    /// The immutable regular-file value one payload digest names.
    ///
    /// # Errors
    ///
    /// Returns [`ValueError::ChildDomain`] when `content` is not file content.
    pub fn file(content: ContentDigest) -> Result<Self, ValueError> {
        Self::new(TreeEntryKind::File, content)
    }

    /// A canonical JSON value delivered through an ordinary filesystem file.
    /// The file digest decides view overlap; the JSON digest remains the exact
    /// semantic source identity in the recorded input and reuse contract.
    ///
    /// # Errors
    ///
    /// Refuses a file or JSON digest from the wrong domain.
    pub fn json_file(file: ContentDigest, json: ContentDigest) -> Result<Self, ValueError> {
        let mut value = Self::file(file)?;
        if json.domain() != DigestDomain::JsonValue {
            return Err(ValueError::SemanticDomain {
                found: json.domain(),
            });
        }
        value.semantic = Some(json);
        Ok(value)
    }

    /// What kind of node this value fills.
    #[must_use]
    pub const fn kind(&self) -> TreeEntryKind {
        self.kind
    }

    /// The process-visible content identity used for materialization and
    /// view agreement. Use [`Self::semantic_content`] for typed source identity.
    #[must_use]
    pub const fn content(&self) -> ContentDigest {
        self.content
    }

    /// The source's typed content identity, which equals the view identity
    /// for an ordinary file or tree.
    #[must_use]
    pub const fn semantic_content(&self) -> ContentDigest {
        match self.semantic {
            Some(content) => content,
            None => self.content,
        }
    }

    /// The process-visible node fact, excluding provenance/type metadata.
    #[must_use]
    pub fn same_view_node(&self, other: &Self) -> bool {
        self.kind == other.kind && self.content == other.content
    }

    /// The value one already-resolved tree entry describes.
    fn of_entry(entry: &TreeEntry) -> Self {
        Self {
            kind: entry.kind(),
            content: *entry.child(),
            semantic: None,
        }
    }

    pub(crate) fn to_canonical_value(self) -> CanonicalJson {
        let mut members = vec![
            member("content", CanonicalJson::string(self.content.to_string())),
            member("kind", CanonicalJson::string(self.kind.as_str())),
        ];
        if let Some(semantic) = self.semantic {
            members.push(member(
                "semantic",
                CanonicalJson::string(semantic.to_string()),
            ));
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    /// The immutable value one recorded object states.
    ///
    /// The inverse of [`Self::to_canonical_value`], beside it: the pair of
    /// members is stated exactly, and [`Self::new`] re-applies the same Merkle
    /// rule the value was built under, so a body claiming a directory filled
    /// by file content is refused rather than read.
    pub(crate) fn decode(member: &str, value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        BodyReader::item(member, value, |reader| {
            let kind = reader.named("kind", TreeEntryKind::of_str)?;
            let content = reader.named("content", |content| content.parse().ok())?;
            let mut decoded =
                Self::new(kind, content).map_err(|_| RecordDecodeError::UnexpectedShape {
                    member: member.to_owned(),
                    expected: "an immutable value whose content identity matches its kind",
                })?;
            if reader.optional_member("semantic").is_some() {
                let semantic: ContentDigest = reader.named("semantic", |text| text.parse().ok())?;
                if kind != TreeEntryKind::File || semantic.domain() != DigestDomain::JsonValue {
                    return Err(RecordDecodeError::UnexpectedShape {
                        member: "semantic".to_owned(),
                        expected: "a JSON semantic identity projected as a file",
                    });
                }
                decoded.semantic = Some(semantic);
            }
            Ok(decoded)
        })
    }
}

impl fmt::Display for ImmutableValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.kind, self.content)
    }
}

/// One declared immutable fact about an execution view: this value, at this
/// target, under this access.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projection {
    target: ViewPath,
    value: ImmutableValue,
    access: AccessMode,
}

impl Projection {
    #[must_use]
    pub const fn new(target: ViewPath, value: ImmutableValue, access: AccessMode) -> Self {
        Self {
            target,
            value,
            access,
        }
    }

    #[must_use]
    pub const fn target(&self) -> &ViewPath {
        &self.target
    }

    #[must_use]
    pub const fn value(&self) -> ImmutableValue {
        self.value
    }

    #[must_use]
    pub const fn access(&self) -> AccessMode {
        self.access
    }
}

/// Why two projections could not both be true.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disagreement {
    /// One projection says the node is a directory and the other says it is a
    /// file, or any other kind mismatch.
    Kind,
    /// The node has the same kind under both projections but different
    /// immutable content.
    Content,
    /// The containing projection has no node at all where the narrower one
    /// asserts a value. Presence versus absence is a disagreement like any
    /// other.
    Absent,
    /// The containing projection is not a directory, so it cannot hold the
    /// node the narrower one asserts beneath it.
    NonDirectoryAncestor,
}

impl Disagreement {
    /// Every way two projections can disagree, in vocabulary order.
    pub const ALL: [Self; 4] = [
        Self::Kind,
        Self::Content,
        Self::Absent,
        Self::NonDirectoryAncestor,
    ];

    /// The stable keyword this disagreement is recorded as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Kind => "kind",
            Self::Content => "content",
            Self::Absent => "absent",
            Self::NonDirectoryAncestor => "non_directory_ancestor",
        }
    }

    /// The disagreement a recorded keyword names, or `None` when it names
    /// none.
    ///
    /// A recorded overlap witness is read back by the surface that explains a
    /// contradiction to an operator, and reading it needs the same table that
    /// wrote it.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|disagreement| disagreement.keyword() == value)
    }
}

impl fmt::Display for Disagreement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// The exact node at which two projections contradict, and what each says
/// about it.
///
/// This is the deterministic overlap witness §4.2 requires: every field is
/// derived from the two projections and the immutable state they name, so the
/// same operands produce the same witness on every replica and every rerun.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlap {
    relation: Containment,
    node: ViewPath,
    held: Option<ImmutableValue>,
    asserted: ImmutableValue,
    disagreement: Disagreement,
}

impl Overlap {
    /// How the two targets sit relative to each other, read from the first
    /// projection towards the second.
    #[must_use]
    pub const fn relation(&self) -> Containment {
        self.relation
    }

    /// The exact process-visible node the two projections disagree about.
    #[must_use]
    pub const fn node(&self) -> &ViewPath {
        &self.node
    }

    /// What the containing projection holds at [`Self::node`], or `None` when
    /// it holds nothing there at all.
    #[must_use]
    pub const fn held(&self) -> Option<ImmutableValue> {
        self.held
    }

    /// What the narrower projection asserts at [`Self::node`].
    #[must_use]
    pub const fn asserted(&self) -> ImmutableValue {
        self.asserted
    }

    #[must_use]
    pub const fn disagreement(&self) -> Disagreement {
        self.disagreement
    }

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![
            member(
                "disagreement",
                CanonicalJson::string(self.disagreement.keyword()),
            ),
            member("node", CanonicalJson::string(self.node.as_node())),
            member(
                "relation",
                CanonicalJson::string(relation_keyword(self.relation)),
            ),
            member("asserted", self.asserted.to_canonical_value()),
        ];
        // Absence is no member rather than an empty one: the witness must not
        // spell "nothing is here" as though it were a value.
        if let Some(held) = self.held {
            members.push(member("held", held.to_canonical_value()));
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    /// The overlap one recorded witness object states.
    ///
    /// The inverse of [`Self::to_canonical_value`], beside it. Every member is
    /// stated exactly — a keyword, a canonical view node, an immutable value —
    /// so the round trip is lossless, and an absent `held` reads back as the
    /// absence it was written to mean rather than as a value.
    pub(crate) fn decode(member: &str, value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        BodyReader::item(member, value, |reader| {
            Ok(Self {
                relation: reader.named("relation", relation_of_keyword)?,
                node: reader.named("node", |node| ViewPath::new(node).ok())?,
                held: reader
                    .optional_member("held")
                    .map(|held| ImmutableValue::decode("held", held))
                    .transpose()?,
                asserted: ImmutableValue::decode("asserted", reader.required_member("asserted")?)?,
                disagreement: reader.named("disagreement", Disagreement::of_keyword)?,
            })
        })
    }
}

impl fmt::Display for Overlap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.held {
            Some(held) => write!(
                f,
                "{} holds {held} but {} is asserted ({})",
                self.node, self.asserted, self.disagreement
            ),
            None => write!(
                f,
                "{} holds nothing but {} is asserted ({})",
                self.node, self.asserted, self.disagreement
            ),
        }
    }
}

/// The stable keyword one containment relation is recorded as.
///
/// Public because a recorded overlap witness states it and the surface that
/// explains a contradiction reports it; the table that writes the keyword is
/// the only table allowed to name it.
#[must_use]
pub const fn relation_keyword(relation: Containment) -> &'static str {
    match relation {
        Containment::Equal => "equal",
        Containment::Contains => "contains",
        Containment::ContainedBy => "contained_by",
    }
}

/// Every containment relation a witness can state, in vocabulary order.
const RELATIONS: [Containment; 3] = [
    Containment::Equal,
    Containment::Contains,
    Containment::ContainedBy,
];

/// The containment relation one recorded keyword names, the inverse of
/// [`relation_keyword`].
fn relation_of_keyword(value: &str) -> Option<Containment> {
    RELATIONS
        .into_iter()
        .find(|relation| relation_keyword(*relation) == value)
}

/// Whether one process-visible execution view can satisfy two projections at
/// once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Coherence {
    /// The targets never meet, so both hold with nothing to reconcile.
    Disjoint,
    /// The targets meet and every node in the overlap is described identically.
    /// Deliberately carries no value: agreement synthesises nothing.
    Agree,
    /// The targets meet and disagree.
    Contradict(Overlap),
}

/// The relative path from a containing target down to the node a narrower
/// target names.
///
/// Both are canonical absolute view nodes and containment has already been
/// established on a segment boundary, so the remainder after stripping the
/// broad node is always a non-empty relative path.
fn descent(broad: &ViewPath, narrow: &ViewPath) -> LogicalPath {
    let broad = broad.as_node();
    // The root's node spelling *is* its separator, so its prefix is empty.
    let prefix = if broad == "/" { 0 } else { broad.len() };
    let relative = &narrow.as_node()[prefix..];
    LogicalPath::new(relative.trim_start_matches('/'))
        .expect("a canonical view node beneath another is a canonical relative path")
}

/// Decides whether two declared immutable facts describe one coherent
/// execution view.
///
/// Ordering matters only to the witness: [`Overlap::relation`] is read from
/// `first` towards `second`, so a caller that composes pairs in a canonical
/// order gets a canonical witness. The verdict itself is symmetric.
///
/// # Errors
///
/// Returns the storage failure that stopped a broad tree from being walked
/// down to the asserted node. An unavailable subtree is never reported as
/// absence: GIWRI does not treat missing local content as evidence that
/// something does not exist.
pub fn compose<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    first: &Projection,
    second: &Projection,
) -> StoreResult<Coherence> {
    let Some(relation) = containment(first.target(), second.target()) else {
        return Ok(Coherence::Disjoint);
    };
    match relation {
        Containment::Equal => Ok(same_target(relation, first, second)),
        Containment::Contains => descend(content, relation, first, second),
        Containment::ContainedBy => descend(content, relation, second, first),
    }
}

/// Two projections at exactly one node: they agree only by being the same
/// value.
///
/// This is where the two-trees case is refused. Nothing here looks inside
/// either tree, because a tree bound at a target is the complete state of that
/// target; disjoint internal changes do not make two complete states one.
fn same_target(relation: Containment, first: &Projection, second: &Projection) -> Coherence {
    let held = first.value();
    let asserted = second.value();
    if held.same_view_node(&asserted) {
        return Coherence::Agree;
    }
    Coherence::Contradict(Overlap {
        relation,
        node: second.target().clone(),
        held: Some(held),
        asserted,
        disagreement: if held.kind() == asserted.kind() {
            Disagreement::Content
        } else {
            Disagreement::Kind
        },
    })
}

/// A broad projection and a narrower one inside it agree exactly when the
/// broad value already holds the narrow value at that relative path.
fn descend<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    relation: Containment,
    broad: &Projection,
    narrow: &Projection,
) -> StoreResult<Coherence> {
    let asserted = narrow.value();
    let node = narrow.target().clone();
    let contradiction = |held, disagreement| {
        Ok(Coherence::Contradict(Overlap {
            relation,
            node: node.clone(),
            held,
            asserted,
            disagreement,
        }))
    };

    if broad.value().kind() != TreeEntryKind::Directory {
        return contradiction(None, Disagreement::NonDirectoryAncestor);
    }
    let descent = descent(broad.target(), narrow.target());
    let Some(entry) = content.resolve_path(&broad.value().content(), &descent)? else {
        return contradiction(None, Disagreement::Absent);
    };
    let held = ImmutableValue::of_entry(&entry);
    if held.same_view_node(&asserted) {
        return Ok(Coherence::Agree);
    }
    contradiction(
        Some(held),
        if held.kind() == asserted.kind() {
            Disagreement::Content
        } else {
            Disagreement::Kind
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataflow_fixture as fixture;
    use giwri_domain::DigestDomain;

    /// The read direction re-applies the same Merkle rule the write direction
    /// enforced, so a body claiming a value its content identity cannot fill
    /// is refused rather than read back into an impossible value.
    #[test]
    fn a_recorded_value_whose_content_contradicts_its_kind_is_refused() {
        let (store, _) = fixture::store();
        let payload = fixture::file(&store, b"hello");
        let tree = fixture::tree(&store, &[("a.txt", payload)]);

        let round_trip = fixture::tree_value(tree).to_canonical_value();
        assert_eq!(
            ImmutableValue::decode("value", &round_trip).expect("what was written reads back"),
            fixture::tree_value(tree)
        );

        let impossible = CanonicalJson::object_of_distinct_members(vec![
            member("content", CanonicalJson::string(tree.to_string())),
            member("kind", CanonicalJson::string(TreeEntryKind::File.as_str())),
        ]);
        assert_eq!(
            ImmutableValue::decode("value", &impossible).unwrap_err(),
            RecordDecodeError::UnexpectedShape {
                member: "value".to_owned(),
                expected: "an immutable value whose content identity matches its kind",
            }
        );
    }

    #[test]
    fn value_errors_and_semantic_projection_domains_render_and_decode() {
        let file = ContentDigest::compute(DigestDomain::FileContent, b"file");
        let tree = ContentDigest::compute(DigestDomain::Tree, b"tree");
        let json = ContentDigest::compute(DigestDomain::JsonValue, b"{}");

        let child_domain = ImmutableValue::tree(file).expect_err("a tree requires tree content");
        assert!(child_domain.to_string().contains("tree content identity"));
        let semantic_domain = ImmutableValue::json_file(file, file)
            .expect_err("a semantic JSON identity must use the JSON domain");
        assert!(
            semantic_domain
                .to_string()
                .contains("requires a JSON value")
        );

        let non_file_semantic = CanonicalJson::object_of_distinct_members(vec![
            member(
                "kind",
                CanonicalJson::string(TreeEntryKind::Directory.as_str()),
            ),
            member("content", CanonicalJson::string(tree.to_string())),
            member("semantic", CanonicalJson::string(json.to_string())),
        ]);
        assert!(matches!(
            ImmutableValue::decode("value", &non_file_semantic),
            Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "semantic"
        ));

        let wrong_semantic_domain = CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string(TreeEntryKind::File.as_str())),
            member("content", CanonicalJson::string(file.to_string())),
            member("semantic", CanonicalJson::string(file.to_string())),
        ]);
        assert!(matches!(
            ImmutableValue::decode("value", &wrong_semantic_domain),
            Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "semantic"
        ));
    }

    #[test]
    fn json_delivery_retains_semantic_identity_without_changing_view_coherence() {
        let (store, _) = fixture::store();
        let file = fixture::file(&store, b"{\"ok\":true}");
        let json = ContentDigest::compute(DigestDomain::JsonValue, b"{\"ok\":true}");
        let projected = ImmutableValue::json_file(file, json).unwrap();
        let ordinary = ImmutableValue::file(file).unwrap();

        assert_eq!(projected.semantic_content(), json);
        assert_eq!(ordinary.semantic_content(), file);
        assert_ne!(projected, ordinary, "recorded source types differ");
        assert_eq!(
            ImmutableValue::decode("value", &projected.to_canonical_value()).unwrap(),
            projected
        );
        assert_eq!(
            compose(
                &store,
                &fixture::projection("/in.json", projected),
                &fixture::projection("/in.json", ordinary),
            )
            .unwrap(),
            Coherence::Agree,
            "the same process-visible file is coherent regardless of source type"
        );
        assert!(ImmutableValue::json_file(file, file).is_err());
    }

    /// Both witness vocabularies read back through the tables that wrote them.
    #[test]
    fn every_recorded_witness_keyword_names_what_wrote_it() {
        for disagreement in Disagreement::ALL {
            assert_eq!(
                Disagreement::of_keyword(disagreement.keyword()),
                Some(disagreement)
            );
        }
        assert_eq!(Disagreement::of_keyword("bored"), None);

        for relation in RELATIONS {
            assert_eq!(
                relation_of_keyword(relation_keyword(relation)),
                Some(relation)
            );
        }
        assert_eq!(relation_of_keyword("adjacent"), None);
    }

    #[test]
    fn a_value_may_only_name_content_its_kind_can_reference() {
        let (store, _) = fixture::store();
        let payload = fixture::file(&store, b"hello");
        let tree = fixture::tree(&store, &[("a.txt", payload)]);

        assert_eq!(
            ImmutableValue::file(payload).expect("a file names file content"),
            ImmutableValue::new(TreeEntryKind::File, payload).expect("the same value")
        );
        assert_eq!(
            ImmutableValue::tree(tree).expect("a tree").kind(),
            TreeEntryKind::Directory
        );
        assert_eq!(ImmutableValue::tree(tree).expect("a tree").content(), tree);

        let fault = ImmutableValue::tree(payload).expect_err("a directory needs a tree child");
        assert_eq!(
            fault,
            ValueError::ChildDomain {
                kind: TreeEntryKind::Directory,
                found: DigestDomain::FileContent,
            }
        );
        assert!(
            fault
                .to_string()
                .contains("requires a tree content identity")
        );
        let as_error: &dyn std::error::Error = &fault;
        assert_ne!(as_error.to_string(), "");
        assert!(format!("{fault:?}").contains("ChildDomain"));

        assert!(
            ImmutableValue::file(tree).is_err(),
            "and a file needs file content"
        );
        assert!(
            ImmutableValue::tree(tree)
                .expect("a tree")
                .to_string()
                .starts_with("directory tree:")
        );
    }

    /// §20.1 and §20.2: parallel branches produce distinct descendants that
    /// coexist, and two Activations may hold different tree digests at one
    /// target. Neither clobbers the other, because neither is ever asked to.
    #[test]
    fn separate_activations_hold_different_trees_at_one_target() {
        let (store, _) = fixture::store();
        let base = fixture::file(&store, b"base");
        let left = fixture::file(&store, b"left");
        let right = fixture::file(&store, b"right");
        let root = fixture::tree(&store, &[("main.rs", base)]);
        let branch_a = fixture::tree(&store, &[("main.rs", left)]);
        let branch_b = fixture::tree(&store, &[("main.rs", right)]);

        assert_ne!(
            branch_a, branch_b,
            "divergent branches keep distinct identities"
        );
        assert_ne!(branch_a, root);
        // Each remains independently readable: nothing was overwritten.
        for digest in [root, branch_a, branch_b] {
            assert!(store.load_tree(&digest).is_ok());
        }

        // One Activation's view, and another's, at the same declared target.
        let first = fixture::projection("/app", ImmutableValue::tree(branch_a).expect("tree"));
        let second = fixture::projection("/app", ImmutableValue::tree(branch_b).expect("tree"));
        // Each on its own is a complete, coherent one-input view.
        assert_eq!(
            compose(&store, &first, &first).expect("composes"),
            Coherence::Agree
        );
        assert_eq!(
            compose(&store, &second, &second).expect("composes"),
            Coherence::Agree
        );

        // §20.6: brought into ONE view they contradict, and never union — even
        // though each tree's changed path is the same single entry.
        let overlap = fixture::contradiction(&store, &first, &second)
            .expect("two different trees at one target cannot both hold");
        assert_eq!(overlap.relation(), Containment::Equal);
        assert_eq!(overlap.disagreement(), Disagreement::Content);
        assert_eq!(overlap.node().as_node(), "/app");
        assert_eq!(overlap.held().expect("held").content(), branch_a);
        assert_eq!(overlap.asserted().content(), branch_b);
    }

    /// §20.6 again, with genuinely disjoint internal changes: a union would be
    /// possible in principle and is still refused.
    #[test]
    fn two_trees_with_disjoint_internal_changes_still_never_union() {
        let (store, _) = fixture::store();
        let common = fixture::file(&store, b"common");
        let changed_left = fixture::file(&store, b"left");
        let changed_right = fixture::file(&store, b"right");
        // Disjoint changed paths: one touches only `a`, the other only `b`.
        let left = fixture::tree(&store, &[("a", changed_left), ("b", common)]);
        let right = fixture::tree(&store, &[("a", common), ("b", changed_right)]);

        let overlap = fixture::contradiction(
            &store,
            &fixture::projection("/w", ImmutableValue::tree(left).expect("tree")),
            &fixture::projection("/w", ImmutableValue::tree(right).expect("tree")),
        )
        .expect("disjoint internal changes do not make two trees one");
        assert_eq!(overlap.disagreement(), Disagreement::Content);
        assert_eq!(overlap.node().as_node(), "/w");
    }

    /// §20.3: exact same-target bindings of the same immutable value converge,
    /// and converging creates nothing.
    #[test]
    fn the_same_value_at_the_same_target_is_trivially_coherent() {
        let (store, _) = fixture::store();
        let payload = fixture::file(&store, b"config");
        let value = ImmutableValue::file(payload).expect("file");

        assert_eq!(
            compose(
                &store,
                &fixture::projection("/config.json", value),
                &fixture::projection("/config.json", value),
            )
            .expect("composes"),
            Coherence::Agree,
            "agreement carries no synthesized value"
        );

        // A trailing slash is inert: it names the same node.
        assert_eq!(
            compose(
                &store,
                &fixture::projection("/app", ImmutableValue::file(payload).expect("file")),
                &fixture::projection("/app/", ImmutableValue::file(payload).expect("file")),
            )
            .expect("composes"),
            Coherence::Agree
        );

        // Establishing the absence assertion has something to detect: the same
        // helper reports a real contradiction when one exists.
        let same = fixture::projection("/config.json", value);
        assert_eq!(
            fixture::contradiction(&store, &same, &same),
            None,
            "one value asserted twice contradicts nothing"
        );

        // A tree and a file claiming exactly one node disagree about its kind
        // rather than about its content.
        let workspace = fixture::tree(&store, &[("config.json", payload)]);
        let kind_clash = fixture::contradiction(
            &store,
            &fixture::projection("/app", ImmutableValue::tree(workspace).expect("tree")),
            &fixture::projection("/app", ImmutableValue::file(payload).expect("file")),
        )
        .expect("one node cannot be both a directory and a file");
        assert_eq!(kind_clash.disagreement(), Disagreement::Kind);
        assert_eq!(kind_clash.relation(), Containment::Equal);
        assert_eq!(
            kind_clash.held().expect("held").kind(),
            TreeEntryKind::Directory
        );
        assert_eq!(kind_clash.asserted().kind(), TreeEntryKind::File);
    }

    #[test]
    fn disjoint_targets_coexist_without_being_compared_at_all() {
        let (store, _) = fixture::store();
        let left = fixture::file(&store, b"left");
        let right = fixture::file(&store, b"right");

        assert_eq!(
            compose(
                &store,
                &fixture::projection("/a.txt", ImmutableValue::file(left).expect("file")),
                &fixture::projection("/b.txt", ImmutableValue::file(right).expect("file")),
            )
            .expect("composes"),
            Coherence::Disjoint
        );
        // Segment boundaries: /app does not contain /appliance.
        assert_eq!(
            compose(
                &store,
                &fixture::projection("/app", ImmutableValue::file(left).expect("file")),
                &fixture::projection("/appliance", ImmutableValue::file(right).expect("file")),
            )
            .expect("composes"),
            Coherence::Disjoint
        );
    }

    /// §20.4: a broad tree and a narrower value inside it compose when the
    /// narrow projection is exactly what the broad tree already holds there.
    #[test]
    fn a_broad_tree_and_a_narrow_value_compose_when_the_tree_already_holds_it() {
        let (store, _) = fixture::store();
        let config = fixture::file(&store, b"{}");
        let source = fixture::file(&store, b"fn main() {}");
        let inner = fixture::tree(&store, &[("main.rs", source)]);
        let workspace = fixture::tree(&store, &[("config.json", config), ("src", inner)]);

        let broad = fixture::projection("/app", ImmutableValue::tree(workspace).expect("tree"));

        // A file one level down.
        assert_eq!(
            compose(
                &store,
                &broad,
                &fixture::projection(
                    "/app/config.json",
                    ImmutableValue::file(config).expect("file")
                ),
            )
            .expect("composes"),
            Coherence::Agree
        );
        // A subtree, several levels down, and in the other argument order.
        assert_eq!(
            compose(
                &store,
                &fixture::projection("/app/src", ImmutableValue::tree(inner).expect("tree")),
                &broad,
            )
            .expect("composes"),
            Coherence::Agree
        );
        assert_eq!(
            compose(
                &store,
                &broad,
                &fixture::projection(
                    "/app/src/main.rs",
                    ImmutableValue::file(source).expect("file")
                ),
            )
            .expect("composes"),
            Coherence::Agree
        );
        // The view root contains every target.
        assert_eq!(
            compose(
                &store,
                &fixture::projection("/", ImmutableValue::tree(workspace).expect("tree")),
                &fixture::projection("/config.json", ImmutableValue::file(config).expect("file")),
            )
            .expect("composes"),
            Coherence::Agree
        );
    }

    /// §20.5: the same broad/narrow pair contradicts when the narrow value
    /// differs, when it has another kind, when the tree lacks the path, and
    /// when the containing projection is not a directory at all.
    #[test]
    fn a_broad_tree_and_a_narrow_value_contradict_in_four_distinguishable_ways() {
        let (store, _) = fixture::store();
        let held = fixture::file(&store, b"{}");
        let other = fixture::file(&store, b"{\"changed\":true}");
        let inner = fixture::tree(&store, &[("main.rs", held)]);
        let workspace = fixture::tree(&store, &[("config.json", held), ("src", inner)]);
        let broad = fixture::projection("/app", ImmutableValue::tree(workspace).expect("tree"));

        // Different content at the asserted path.
        let overlap = fixture::contradiction(
            &store,
            &broad,
            &fixture::projection(
                "/app/config.json",
                ImmutableValue::file(other).expect("file"),
            ),
        )
        .expect("the tree holds another value there");
        assert_eq!(overlap.disagreement(), Disagreement::Content);
        assert_eq!(overlap.relation(), Containment::Contains);
        assert_eq!(overlap.node().as_node(), "/app/config.json");
        assert_eq!(overlap.held().expect("held").content(), held);
        assert_eq!(overlap.asserted().content(), other);
        assert!(overlap.to_string().contains("/app/config.json holds file"));
        assert!(format!("{overlap:?}").contains("Overlap"));

        // A different kind at the asserted path: the tree holds a directory.
        let kind_clash = fixture::contradiction(
            &store,
            &broad,
            &fixture::projection("/app/src", ImmutableValue::file(held).expect("file")),
        )
        .expect("the tree holds a directory there");
        assert_eq!(kind_clash.disagreement(), Disagreement::Kind);
        assert_eq!(
            kind_clash.held().expect("held").kind(),
            TreeEntryKind::Directory
        );

        // The tree lacks the asserted path entirely.
        let absent = fixture::contradiction(
            &store,
            &broad,
            &fixture::projection("/app/absent.txt", ImmutableValue::file(held).expect("file")),
        )
        .expect("the tree holds nothing there");
        assert_eq!(absent.disagreement(), Disagreement::Absent);
        assert_eq!(absent.held(), None);
        assert!(absent.to_string().contains("holds nothing"));

        // An interior segment that is not a directory is likewise absence.
        assert_eq!(
            fixture::contradiction(
                &store,
                &broad,
                &fixture::projection(
                    "/app/config.json/deeper",
                    ImmutableValue::file(held).expect("file")
                ),
            )
            .expect("an interior non-directory yields absence")
            .disagreement(),
            Disagreement::Absent
        );

        // A containing projection that is a file cannot hold anything beneath.
        let non_directory = fixture::contradiction(
            &store,
            &fixture::projection("/app", ImmutableValue::file(held).expect("file")),
            &fixture::projection(
                "/app/config.json",
                ImmutableValue::file(held).expect("file"),
            ),
        )
        .expect("a file ancestor holds nothing beneath it");
        assert_eq!(
            non_directory.disagreement(),
            Disagreement::NonDirectoryAncestor
        );
        assert_eq!(non_directory.held(), None);
        assert_eq!(non_directory.relation(), Containment::Contains);

        // And in the other argument order, which is the ContainedBy arm.
        let reversed = fixture::contradiction(
            &store,
            &fixture::projection(
                "/app/config.json",
                ImmutableValue::file(other).expect("file"),
            ),
            &broad,
        )
        .expect("the same disagreement, read the other way");
        assert_eq!(reversed.relation(), Containment::ContainedBy);
        assert_eq!(reversed.node().as_node(), "/app/config.json");
        assert_eq!(reversed.asserted().content(), other);
    }

    /// Unavailable content is never reported as absence: §20.5's "the broad
    /// tree lacks the asserted path" must not be satisfiable by a store that
    /// merely cannot answer.
    #[test]
    fn an_unavailable_subtree_fails_closed_rather_than_reading_as_absence() {
        let (store, _) = fixture::store();
        let payload = fixture::file(&store, b"{}");
        let inner = fixture::tree(&store, &[("main.rs", payload)]);
        let workspace = fixture::tree(&store, &[("src", inner)]);

        // A second store that never saw the interior subtree, only its parent.
        let (partial, _) = fixture::store();
        let orphan = store.load_tree(&workspace).expect("loads");
        partial
            .preserve(giwri_domain::DigestDomain::Tree, &orphan.encode())
            .expect("the parent alone is preservable as ordinary bytes");

        let fault = compose(
            &partial,
            &fixture::projection("/app", ImmutableValue::tree(workspace).expect("tree")),
            &fixture::projection(
                "/app/src/main.rs",
                ImmutableValue::file(payload).expect("file"),
            ),
        )
        .expect_err("an unavailable subtree is not an absence answer");
        assert_eq!(
            fault.kind(),
            &giwri_store::StoreErrorKind::MissingContent,
            "{fault}"
        );
    }

    #[test]
    fn every_recorded_keyword_is_stable() {
        for (disagreement, keyword) in [
            (Disagreement::Kind, "kind"),
            (Disagreement::Content, "content"),
            (Disagreement::Absent, "absent"),
            (Disagreement::NonDirectoryAncestor, "non_directory_ancestor"),
        ] {
            assert_eq!(disagreement.keyword(), keyword);
            assert_eq!(disagreement.to_string(), keyword);
        }
        for (relation, keyword) in [
            (Containment::Equal, "equal"),
            (Containment::Contains, "contains"),
            (Containment::ContainedBy, "contained_by"),
        ] {
            assert_eq!(relation_keyword(relation), keyword);
        }
    }

    #[test]
    fn a_projection_reports_exactly_what_it_was_declared_with() {
        let (store, _) = fixture::store();
        let value = ImmutableValue::file(fixture::file(&store, b"x")).expect("file");
        let projection = fixture::projection("/app/", value);

        assert_eq!(projection.target().to_authored(), "/app/");
        assert_eq!(projection.value(), value);
        assert_eq!(projection.access(), AccessMode::Read);
        assert!(format!("{projection:?}").contains("Projection"));
        assert_eq!(projection.clone(), projection);
    }
}
