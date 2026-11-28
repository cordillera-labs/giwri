//! One immutable value bound into an execution view.
//!
//! A value names the kind of node it fills and the content identity that
//! fills it. Two inputs of one Summon never describe one node: validation
//! refuses overlapping input targets, so there is no composition of values to
//! decide here, only the values themselves.

use giwri_domain::CanonicalJson;
use giwri_domain::{ContentDigest, DigestDomain, TreeEntryKind};
use std::fmt;

use crate::record_encoding::{BodyReader, RecordDecodeError, member};

/// One immutable value, as the view sees it: what kind of node it is and which
/// content identity fills it.
///
/// The process-visible pair is exactly what a [`giwri_domain::TreeEntry`]
/// carries. A JSON source also retains its separate semantic identity: its canonical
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
    /// The file digest is what the view holds; the JSON digest remains the exact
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

    /// The process-visible content identity used for materialization. Use [`Self::semantic_content`] for typed source identity.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataflow_fixture as fixture;
    use giwri_domain::DigestDomain;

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
    fn json_delivery_retains_semantic_identity_without_changing_the_view_node() {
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
            (projected.kind(), projected.content()),
            (ordinary.kind(), ordinary.content()),
            "the view holds the same file regardless of source type"
        );
        assert!(ImmutableValue::json_file(file, file).is_err());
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
}
