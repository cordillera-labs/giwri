//! The `RitualRevision`: one immutable authoring observation inside exactly one
//! Grimoire.
//!
//! Ancestry is one of three settled variants and nothing else
//! (`history-authority-record-shape-sketch.md` §4, §16.1):
//!
//! ```text
//! Root         an affirmative claim that this revision is the Grimoire root
//! Parents      authored parentage is authoritative in this observation
//! Unresolved   the revision belongs to the Grimoire, but its placement into
//!              the Grimoire's root-connected ancestry is entirely unresolved
//! ```
//!
//! `Unresolved` carries no partial parent fields, and the encoding makes that
//! structural rather than conventional: an `unresolved` ancestry object with a
//! `parents` member fails closed as an unclaimed member. The stricter
//! representation is deliberate — it refuses the open-world reading "these
//! parents are known, but perhaps more are missing", which would weaken
//! `Unresolved` into evidence.
//!
//! Interior relationships inside a disconnected component use ordinary
//! `Parents`; only the unresolved attachment boundary needs `Unresolved`.
//!
//! Provenance is three independent dimensions. `authority.principal` answers who
//! exercised authority to record this observation; `authorship` answers who
//! authored the content, only where GIWRI has evidence for that claim; `source`
//! preserves external/import provenance independently of both. Recording or
//! importing pre-existing bytes never silently assigns authorship to the
//! importing principal.

use crate::history_error::{HistoryError, HistoryErrorKind, HistoryResult};
use crate::record_body::{
    AuthorshipEvidence, BodyReader, BodyWriter, GrimoireId, RitualRevisionId, SourceEvidence,
    canonical_order, read_authority, read_authorship, read_digest, read_identity,
    read_schema_version, read_source, strictly_ascending, write_authorship, write_source,
};
use giwri_definition::SchemaVersion;
use giwri_domain::{AuthorityContext, ContentDigest, DigestDomain};

/// The asserted parents of one revision, in their one canonical spelling.
///
/// Parentage is semantically a set: explicitly asserted parent edges compose by
/// set union, so their persisted order carries no meaning and exists only to
/// make the encoding deterministic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParentSet(Vec<RitualRevisionId>);

impl ParentSet {
    /// Asserts parentage, putting the parents into canonical order.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::EmptyParentSet`] when no parent is named and
    /// [`HistoryErrorKind::DuplicateParent`] when one revision is named twice.
    pub fn assert(
        location: impl Into<String>,
        parents: Vec<RitualRevisionId>,
    ) -> HistoryResult<Self> {
        Self::from_canonical(location, canonical_order(parents))
    }

    /// Adopts parentage exactly as it was persisted, refusing a non-canonical
    /// array rather than quietly reordering one.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::EmptyParentSet`] when no parent is named and
    /// [`HistoryErrorKind::DuplicateParent`] when the array is not strictly
    /// ascending.
    pub fn from_canonical(
        location: impl Into<String>,
        parents: Vec<RitualRevisionId>,
    ) -> HistoryResult<Self> {
        let location = location.into();
        if parents.is_empty() {
            return Err(HistoryError::new(
                location,
                HistoryErrorKind::EmptyParentSet,
            ));
        }
        if !strictly_ascending(&parents) {
            return Err(HistoryError::new(
                location,
                HistoryErrorKind::DuplicateParent,
            ));
        }
        Ok(Self(parents))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[RitualRevisionId] {
        &self.0
    }
}

/// Where one revision stands in its Grimoire's ancestry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ancestry {
    /// An affirmative claim that this revision is the Grimoire root.
    Root,
    /// Authored parentage, authoritative in this observation.
    Parents(ParentSet),
    /// The revision belongs to the Grimoire; its placement is entirely
    /// unresolved.
    Unresolved,
}

impl Ancestry {
    /// The keyword this variant is persisted under.
    #[must_use]
    pub const fn placement(&self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Parents(_) => "parents",
            Self::Unresolved => "unresolved",
        }
    }

    /// The intrinsically asserted parents, which only `Parents` has.
    #[must_use]
    pub fn intrinsic_parents(&self) -> &[RitualRevisionId] {
        match self {
            Self::Parents(parents) => parents.as_slice(),
            Self::Root | Self::Unresolved => &[],
        }
    }
}

/// The independently normalized semantic domains a revision pins.
///
/// The wrappers and their domains are the already-settled canonical content
/// identity contract rather than a history-specific encoding: each digest must
/// have been taken in the domain its field names, and a digest from another
/// domain fails closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedDomains {
    ritual: ContentDigest,
    fault_overlay: Option<ContentDigest>,
    run_metadata: Option<ContentDigest>,
}

impl NormalizedDomains {
    /// Pins the normalized domains, checking each digest's identity domain.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::DigestDomainMismatch`] when a digest was
    /// taken in a different identity domain.
    pub fn new(
        location: impl Into<String>,
        ritual: ContentDigest,
        fault_overlay: Option<ContentDigest>,
        run_metadata: Option<ContentDigest>,
    ) -> HistoryResult<Self> {
        let location = location.into();
        let check = |member: &str, digest: ContentDigest, expected: DigestDomain| {
            if digest.domain() == expected {
                Ok(digest)
            } else {
                Err(HistoryError::new(
                    format!("{location}:{member}"),
                    HistoryErrorKind::DigestDomainMismatch {
                        expected,
                        found: digest.domain(),
                    },
                ))
            }
        };
        Ok(Self {
            ritual: check("ritual", ritual, DigestDomain::NormalizedDefinition)?,
            fault_overlay: fault_overlay
                .map(|digest| {
                    check(
                        "fault_overlay",
                        digest,
                        DigestDomain::NormalizedFaultOverlay,
                    )
                })
                .transpose()?,
            run_metadata: run_metadata
                .map(|digest| check("run_metadata", digest, DigestDomain::NormalizedRunMetadata))
                .transpose()?,
        })
    }

    #[must_use]
    pub const fn ritual(&self) -> ContentDigest {
        self.ritual
    }

    #[must_use]
    pub const fn fault_overlay(&self) -> Option<ContentDigest> {
        self.fault_overlay
    }

    #[must_use]
    pub const fn run_metadata(&self) -> Option<ContentDigest> {
        self.run_metadata
    }
}

/// One immutable `RitualRevision` authoring observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RitualRevision {
    id: RitualRevisionId,
    grimoire: GrimoireId,
    ancestry: Ancestry,
    document_snapshot: ContentDigest,
    normalized: NormalizedDomains,
    normalization_schema: SchemaVersion,
    authority: AuthorityContext,
    authorship: Option<AuthorshipEvidence>,
    source: Option<SourceEvidence>,
}

impl RitualRevision {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::HistoryRitualRevision;

    /// Records one revision observation.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::DigestDomainMismatch`] when the document
    /// snapshot was not taken in the definition-text domain.
    #[expect(
        clippy::too_many_arguments,
        reason = "the frozen record shape has exactly these fields; collapsing them into a builder would hide which are required"
    )]
    pub fn new(
        id: RitualRevisionId,
        grimoire: GrimoireId,
        ancestry: Ancestry,
        document_snapshot: ContentDigest,
        normalized: NormalizedDomains,
        normalization_schema: SchemaVersion,
        authority: AuthorityContext,
        authorship: Option<AuthorshipEvidence>,
        source: Option<SourceEvidence>,
    ) -> HistoryResult<Self> {
        if document_snapshot.domain() != DigestDomain::DefinitionText {
            return Err(HistoryError::new(
                format!("{id}:document_snapshot"),
                HistoryErrorKind::DigestDomainMismatch {
                    expected: DigestDomain::DefinitionText,
                    found: document_snapshot.domain(),
                },
            ));
        }
        Ok(Self {
            id,
            grimoire,
            ancestry,
            document_snapshot,
            normalized,
            normalization_schema,
            authority,
            authorship,
            source,
        })
    }

    #[must_use]
    pub const fn id(&self) -> RitualRevisionId {
        self.id
    }

    #[must_use]
    pub const fn grimoire(&self) -> GrimoireId {
        self.grimoire
    }

    #[must_use]
    pub const fn ancestry(&self) -> &Ancestry {
        &self.ancestry
    }

    /// Whether this observation affirmatively claims to be its Grimoire's root.
    #[must_use]
    pub const fn is_root(&self) -> bool {
        matches!(self.ancestry, Ancestry::Root)
    }

    #[must_use]
    pub const fn document_snapshot(&self) -> ContentDigest {
        self.document_snapshot
    }

    #[must_use]
    pub const fn normalized(&self) -> &NormalizedDomains {
        &self.normalized
    }

    #[must_use]
    pub const fn normalization_schema(&self) -> SchemaVersion {
        self.normalization_schema
    }

    #[must_use]
    pub const fn authority(&self) -> &AuthorityContext {
        &self.authority
    }

    #[must_use]
    pub const fn authorship(&self) -> Option<&AuthorshipEvidence> {
        self.authorship.as_ref()
    }

    #[must_use]
    // clone-accepted: same body opening as Grimoire; the revision body diverges immediately into nested ancestry and is written out whole
    pub const fn source(&self) -> Option<&SourceEvidence> {
        self.source.as_ref()
    }

    /// The canonical RFC 8785 bytes of this record body.
    ///
    /// # Errors
    ///
    /// Returns a rejection when the authority context carries a wall-clock
    /// reading with no exact canonical JSON number.
    pub fn to_canonical_bytes(&self) -> HistoryResult<Vec<u8>> {
        let location = self.id.to_string();
        let mut writer = BodyWriter::body(&location);
        writer.text("id", location.clone());
        writer.text("grimoire", self.grimoire.to_string());

        let mut ancestry = BodyWriter::nested(format!("{location}:ancestry"));
        ancestry.text("placement", self.ancestry.placement());
        if let Ancestry::Parents(parents) = &self.ancestry {
            ancestry.list(
                "parents",
                parents.as_slice().iter().map(ToString::to_string),
            );
        }
        writer.nest("ancestry", ancestry);

        writer.text("document_snapshot", self.document_snapshot.to_string());

        let mut normalized = BodyWriter::nested(format!("{location}:normalized"));
        normalized.text("ritual", self.normalized.ritual().to_string());
        normalized.optional_text(
            "fault_overlay",
            self.normalized.fault_overlay().map(|d| d.to_string()),
        );
        normalized.optional_text(
            "run_metadata",
            self.normalized.run_metadata().map(|d| d.to_string()),
        );
        writer.nest("normalized", normalized);

        writer.text(
            "normalization_schema",
            self.normalization_schema.to_string(),
        );
        writer.authority("authority", &self.authority);
        writer.optional_nest(
            "authorship",
            self.authorship
                .as_ref()
                .map(|evidence| write_authorship(&format!("{location}:authorship"), evidence)),
        );
        writer.optional_nest(
            "source",
            self.source
                .as_ref()
                .map(|evidence| write_source(&format!("{location}:source"), evidence)),
        );
        writer.finish()
    }

    /// Reads one canonical record body.
    ///
    /// # Errors
    ///
    /// Returns a rejection when `bytes` are not one canonical `RitualRevision`
    /// body.
    pub fn decode(location: &str, bytes: &[u8]) -> HistoryResult<Self> {
        let mut reader = BodyReader::body(location, bytes)?;
        let id_text = reader.text("id")?;
        let id = read_identity::<RitualRevisionId>(&reader, "id", &id_text)?;
        let grimoire_text = reader.text("grimoire")?;
        let grimoire = read_identity::<GrimoireId>(&reader, "grimoire", &grimoire_text)?;

        let mut ancestry_reader = reader.nested("ancestry")?;
        let placement = ancestry_reader.text("placement")?;
        let ancestry = match placement.as_str() {
            "root" => Ancestry::Root,
            "unresolved" => Ancestry::Unresolved,
            "parents" => {
                let rendered = ancestry_reader.list("parents")?;
                let location = ancestry_reader.member_location("parents");
                let mut parents = Vec::with_capacity(rendered.len());
                for text in &rendered {
                    parents.push(read_identity::<RitualRevisionId>(
                        &ancestry_reader,
                        "parents",
                        text,
                    )?);
                }
                Ancestry::Parents(ParentSet::from_canonical(location, parents)?)
            }
            other => {
                return Err(ancestry_reader.fault(
                    "placement",
                    HistoryErrorKind::MalformedMemberValue(format!(
                        "'{other}' names no known ancestry placement"
                    )),
                ));
            }
        };
        ancestry_reader.finish()?;

        let snapshot_text = reader.text("document_snapshot")?;
        let document_snapshot = read_digest(
            &reader,
            "document_snapshot",
            &snapshot_text,
            DigestDomain::DefinitionText,
        )?;

        let mut normalized_reader = reader.nested("normalized")?;
        let ritual_text = normalized_reader.text("ritual")?;
        let ritual = read_digest(
            &normalized_reader,
            "ritual",
            &ritual_text,
            DigestDomain::NormalizedDefinition,
        )?;
        let fault_overlay = match normalized_reader.optional_text("fault_overlay")? {
            None => None,
            Some(text) => Some(read_digest(
                &normalized_reader,
                "fault_overlay",
                &text,
                DigestDomain::NormalizedFaultOverlay,
            )?),
        };
        let run_metadata = match normalized_reader.optional_text("run_metadata")? {
            None => None,
            Some(text) => Some(read_digest(
                &normalized_reader,
                "run_metadata",
                &text,
                DigestDomain::NormalizedRunMetadata,
            )?),
        };
        let normalized_location = reader.member_location("normalized");
        normalized_reader.finish()?;
        let normalized =
            NormalizedDomains::new(normalized_location, ritual, fault_overlay, run_metadata)?;

        let schema_text = reader.text("normalization_schema")?;
        let normalization_schema =
            read_schema_version(&reader, "normalization_schema", &schema_text)?;
        let authority = read_authority(&mut reader, "authority")?;
        let authorship = read_authorship(&mut reader, "authorship")?;
        let source = read_source(&mut reader, "source")?;
        reader.finish()?;

        Self::new(
            id,
            grimoire,
            ancestry,
            document_snapshot,
            normalized,
            normalization_schema,
            authority,
            authorship,
            source,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_fixture as fixture;
    use crate::history_fixture::NARROW_AUTHORITY;

    fn encoded(revision: &RitualRevision) -> String {
        String::from_utf8(revision.to_canonical_bytes().expect("encodes")).expect("UTF-8")
    }

    #[test]
    fn a_root_revision_body_is_pinned_to_exactly_these_bytes() {
        let grimoire = fixture::identity_at::<GrimoireId>(1);
        let record = fixture::root(10, grimoire);

        assert_eq!(
            encoded(&record),
            format!(
                concat!(
                    r#"{{"ancestry":{{"placement":"root"}},{authority},"#,
                    r#""document_snapshot":"definition-text:b3:"#,
                    "f3d011669f41f190080199389bd683b71b0e3d74605085d0236de6bf5160e3be\",",
                    r#""grimoire":"grimoire:01920000-0000-7000-8000-000000000001","#,
                    r#""id":"ritual_revision:01920000-0000-7000-8000-00000000000a","#,
                    r#""normalization_schema":"0.1.0","#,
                    r#""normalized":{{"ritual":"normalized-definition:b3:"#,
                    "56e8ff0a9735fd47782f36262f49978fc092a7bae650a5a236c71c06964d5313\"}},",
                    r#""schema":1}}"#
                ),
                authority = NARROW_AUTHORITY
            )
        );
        assert_eq!(
            RitualRevision::decode("r", encoded(&record).as_bytes()).expect("reads back"),
            record
        );
        assert!(record.is_root());
        assert_eq!(record.ancestry().placement(), "root");
        assert!(record.ancestry().intrinsic_parents().is_empty());
        assert_eq!(record.grimoire(), grimoire);
        assert_eq!(record.normalization_schema(), fixture::schema());
        assert_eq!(record.authority(), &fixture::authority());
        assert_eq!(record.authorship(), None);
        assert_eq!(record.source(), None);
        assert_eq!(
            record.normalized().ritual(),
            fixture::normalized("normalized 10").ritual()
        );
        assert_eq!(record.normalized().fault_overlay(), None);
        assert_eq!(record.normalized().run_metadata(), None);
    }

    /// `Unresolved` carries no partial parent set, and the encoding makes that
    /// structural: the ancestry object spells a placement and nothing else.
    #[test]
    fn an_unresolved_revision_carries_no_parent_member_at_all() {
        let grimoire = fixture::identity_at::<GrimoireId>(1);
        let record = fixture::unresolved(12, grimoire);
        let bytes = encoded(&record);

        assert!(
            bytes.contains(r#""ancestry":{"placement":"unresolved"}"#),
            "{bytes}"
        );
        assert!(!bytes.contains("parents"), "{bytes}");
        assert!(!bytes.contains("known_parents"), "{bytes}");
        assert_eq!(record.ancestry(), &Ancestry::Unresolved);
        assert!(record.ancestry().intrinsic_parents().is_empty());
        assert!(!record.is_root());

        // A forged body that smuggles a parent set into `Unresolved` is not a
        // generous reading of the surface; it is an unclaimed member.
        let forged = bytes.replace(
            r#"{"placement":"unresolved"}"#,
            r#"{"parents":["ritual_revision:01920000-0000-7000-8000-00000000000a"],"placement":"unresolved"}"#,
        );
        assert_eq!(
            RitualRevision::decode("r", forged.as_bytes())
                .expect_err("Unresolved has no parent member")
                .code(),
            "unknown_record_member"
        );
    }

    #[test]
    fn parentage_is_persisted_as_a_canonical_set() {
        let grimoire = fixture::identity_at::<GrimoireId>(1);
        // Reticulate ancestry, authored out of order.
        let reticulate = fixture::child(13, grimoire, &[11, 10]);
        let bytes = encoded(&reticulate);
        assert!(
            bytes.contains(concat!(
                r#""parents":["ritual_revision:01920000-0000-7000-8000-00000000000a","#,
                r#""ritual_revision:01920000-0000-7000-8000-00000000000b"]"#
            )),
            "authored order carries no meaning, so it is sorted: {bytes}"
        );
        assert_eq!(reticulate.ancestry().intrinsic_parents().len(), 2);

        let one = ParentSet::assert("here", vec![fixture::identity_at(10)]).expect("one parent");
        assert_eq!(one.as_slice().len(), 1);

        assert_eq!(
            ParentSet::assert("here", Vec::new())
                .expect_err("parentage names at least one parent")
                .kind(),
            &HistoryErrorKind::EmptyParentSet
        );
        assert_eq!(
            ParentSet::assert(
                "here",
                vec![fixture::identity_at(10), fixture::identity_at(10)]
            )
            .expect_err("a revision is named once")
            .kind(),
            &HistoryErrorKind::DuplicateParent
        );

        // Reading refuses a non-canonical array rather than reordering it.
        let unsorted = bytes.replace(
            concat!(
                r#""ritual_revision:01920000-0000-7000-8000-00000000000a","#,
                r#""ritual_revision:01920000-0000-7000-8000-00000000000b""#
            ),
            concat!(
                r#""ritual_revision:01920000-0000-7000-8000-00000000000b","#,
                r#""ritual_revision:01920000-0000-7000-8000-00000000000a""#
            ),
        );
        assert_eq!(
            RitualRevision::decode("r", unsorted.as_bytes())
                .expect_err("a persisted set has one spelling")
                .code(),
            "duplicate_parent"
        );
    }

    #[test]
    fn every_optional_dimension_survives_a_round_trip_together() {
        let grimoire = fixture::identity_at::<GrimoireId>(1);
        let record = RitualRevision::new(
            fixture::identity_at(13),
            grimoire,
            fixture::parents_of(&[11, 10]),
            fixture::digest_of(DigestDomain::DefinitionText, "document 13"),
            fixture::rich_normalized("normalized 13"),
            fixture::schema(),
            fixture::rich_authority(),
            Some(fixture::authorship()),
            Some(fixture::source()),
        )
        .expect("the snapshot is a definition-text digest");
        let bytes = encoded(&record);

        for present in [
            "authorship",
            "source",
            "fault_overlay",
            "run_metadata",
            "executor",
        ] {
            assert!(bytes.contains(present), "{present} is missing from {bytes}");
        }
        // Each optional normalized domain is checked in its own identity domain.
        for (from, to) in [
            (
                r#""fault_overlay":"normalized-fault-overlay:"#,
                r#""fault_overlay":"tree:"#,
            ),
            (
                r#""run_metadata":"normalized-run-metadata:"#,
                r#""run_metadata":"tree:"#,
            ),
        ] {
            let corrupted = bytes.replace(from, to);
            assert_ne!(corrupted, bytes, "the case rewrites something: {from}");
            assert_eq!(
                RitualRevision::decode("r", corrupted.as_bytes())
                    .expect_err("a tree digest is not a normalized domain")
                    .code(),
                "digest_domain_mismatch",
                "for {from}"
            );
        }

        let decoded = RitualRevision::decode("r", bytes.as_bytes()).expect("reads back");
        assert_eq!(decoded, record);
        assert_eq!(decoded.authorship(), Some(&fixture::authorship()));
        assert_eq!(decoded.source(), Some(&fixture::source()));
        assert_eq!(decoded.document_snapshot(), record.document_snapshot());
        assert!(decoded.normalized().fault_overlay().is_some());
        assert!(decoded.normalized().run_metadata().is_some());
    }

    #[test]
    fn a_digest_from_the_wrong_identity_domain_is_refused_in_every_position() {
        let grimoire = fixture::identity_at::<GrimoireId>(1);
        let wrong = fixture::digest_of(DigestDomain::Tree, "not a definition");

        let refused = RitualRevision::new(
            fixture::identity_at(10),
            grimoire,
            Ancestry::Root,
            wrong,
            fixture::normalized("n"),
            fixture::schema(),
            fixture::authority(),
            None,
            None,
        )
        .expect_err("a tree digest is not a document snapshot");
        assert_eq!(refused.code(), "digest_domain_mismatch");
        assert_eq!(
            refused.location(),
            format!(
                "{}:document_snapshot",
                fixture::rendered::<RitualRevisionId>(10)
            )
        );

        for (ritual, overlay, metadata) in [
            (wrong, None, None),
            (
                fixture::digest_of(DigestDomain::NormalizedDefinition, "n"),
                Some(wrong),
                None,
            ),
            (
                fixture::digest_of(DigestDomain::NormalizedDefinition, "n"),
                None,
                Some(wrong),
            ),
        ] {
            assert_eq!(
                NormalizedDomains::new("here", ritual, overlay, metadata)
                    .expect_err("every digest is taken in its own domain")
                    .code(),
                "digest_domain_mismatch"
            );
        }
    }

    #[test]
    fn a_body_that_is_not_one_canonical_revision_fails_closed() {
        let grimoire = fixture::identity_at::<GrimoireId>(1);
        let good = encoded(&fixture::child(11, grimoire, &[10]));

        let cases = [
            (
                r#""placement":"parents""#,
                r#""placement":"grafted""#,
                "malformed_member_value",
            ),
            (
                r#""normalization_schema":"0.1.0""#,
                r#""normalization_schema":"0.1""#,
                "malformed_member_value",
            ),
            (
                r#""grimoire":"grimoire:"#,
                r#""grimoire":"bloodline:"#,
                "record_kind_mismatch",
            ),
            (
                r#""id":"ritual_revision:"#,
                r#""id":"grimoire:"#,
                "record_kind_mismatch",
            ),
            (
                r#""document_snapshot":"definition-text:"#,
                r#""document_snapshot":"tree:"#,
                "digest_domain_mismatch",
            ),
            (
                r#""ritual":"normalized-definition:"#,
                r#""ritual":"tree:"#,
                "digest_domain_mismatch",
            ),
            (
                r#""parents":["ritual_revision:"#,
                r#""parents":["bloodline:"#,
                "record_kind_mismatch",
            ),
            (
                r#""schema":1"#,
                r#""schema":1,"tethered":"true""#,
                "unknown_record_member",
            ),
        ];
        for (from, to, code) in cases {
            let corrupted = good.replace(from, to);
            assert_ne!(corrupted, good, "the case rewrites something: {from}");
            assert_eq!(
                RitualRevision::decode("r", corrupted.as_bytes())
                    .expect_err("not one canonical revision body")
                    .code(),
                code,
                "for {from}"
            );
        }

        // The optional normalized domains are optional; the required one is not.
        assert_eq!(
            RitualRevision::decode(
                "r",
                good.replace(
                    r#""normalized":{"ritual""#,
                    r#""normalized":{"fault_overlay""#
                )
                .as_bytes()
            )
            .expect_err("a revision always pins its normalized ritual")
            .code(),
            "missing_record_member"
        );
    }
}
