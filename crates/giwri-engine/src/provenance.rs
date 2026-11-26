//! Durable execution-provenance records and their canonical codecs.

use crate::invocation_values::{InvocationValueOrigin, InvocationValues};
use crate::record_encoding::typed_references::{typed_reference, validate_record_kind};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, current_timestamp, decode_timestamp, member,
    optional_timestamp, optional_timestamp_member, parsed, path_member, path_value,
    record_identity, timestamp_value,
};
use crate::{
    ActivationContext, ActivationEdgeOrigin, ActivationOrigin, EdgeObligationOrigin,
    EdgeObligationRecord, EntrySelectionSource, JoinBranchEvidence, JoinDecisionOutcome,
    JoinDecisionRecord, LoopVisitRecord, RouteDecisionRecord, TerminalOccurrenceCategory,
    TerminalOccurrenceCause, TerminalOccurrencePath, TerminalOccurrenceRecord,
};
use giwri_domain::CanonicalJson;
use giwri_domain::{
    ActivationId, ContentDigest, DigestDomain, ExecutionContinuationId, LogicalPath,
    ObservationTimestamp, RecordId, RecordKind, TreeEntryKind,
};
use giwri_grammar::Name;
use giwri_ritual::ProducerKind;
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
    StoreErrorKind,
};
use std::path::PathBuf;

/// The canonical, lossless spelling used when a local source path is rendered
/// outside the engine crate. Non-UTF-8 operating-system bytes are escaped with
/// the same path codec used by durable records, so inspection never silently
/// replaces part of a typed locator.
///
/// # Panics
///
/// Panics only if the canonical path encoder ever stops producing a string,
/// which would violate the persisted source-path codec contract.
#[must_use]
pub fn source_path_spelling(path: &std::path::Path) -> String {
    path_value(path)
        .text()
        .expect("the canonical path codec always produces a string")
        .to_owned()
}

/// The recorded spelling of a consumer-declared (0.6) `GraphInstance`.
const CONSUMER_DECLARED_SURFACE: &str = "consumer_declared";

/// The typed source locator pinned by a `GraphInstance`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphInstanceSource {
    /// The loaded source is a portable path represented in the admission tree.
    ProjectRelative {
        path: LogicalPath,
        captured_kind: Option<TreeEntryKind>,
        captured_value: Option<ContentDigest>,
        matches_loaded_text: Option<bool>,
    },
    /// The source was opened through a caller-supplied host path outside the
    /// project tree. This annotation is intentionally machine-local evidence,
    /// never part of the effective-configuration digest.
    ExternalLocalPath(PathBuf),
}

/// One durable run root, joining exact source bytes and effective invocation
/// configuration to the admission Capture that supplied its project state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphInstanceRecord {
    id: RecordId,
    definition_text: ContentDigest,
    /// `None` exactly for a consumer-declared (0.6) instance, whose surface
    /// has no producer-routed normalization or elaboration to pin.
    normalized_ritual: Option<ContentDigest>,
    normalized_fault_overlay: Option<ContentDigest>,
    normalized_run_metadata: Option<ContentDigest>,
    elaborated_graph: Option<ContentDigest>,
    effective_configuration: ContentDigest,
    admission_capture: RecordId,
    admission_tree: ContentDigest,
    source: GraphInstanceSource,
    started_at: ObservationTimestamp,
    executor_profile: String,
    giwri_version: String,
    ritual_revision: Option<RecordId>,
}

impl GraphInstanceRecord {
    /// The digest domain for this `GraphInstanceRecord`'s canonical bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::GraphInstance;

    /// Constructs a run root after all referenced content has been preserved.
    ///
    /// # Errors
    ///
    /// Returns an error when an identity has the wrong record family, a digest
    /// belongs to the wrong domain, or the source locator is malformed.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: RecordId,
        definition_text: ContentDigest,
        normalized_ritual: ContentDigest,
        normalized_fault_overlay: Option<ContentDigest>,
        normalized_run_metadata: Option<ContentDigest>,
        elaborated_graph: ContentDigest,
        effective_configuration: ContentDigest,
        admission_capture: RecordId,
        admission_tree: ContentDigest,
        source: GraphInstanceSource,
        started_at: ObservationTimestamp,
        executor_profile: impl Into<String>,
        giwri_version: impl Into<String>,
        ritual_revision: Option<RecordId>,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::GraphInstance, "id")?;
        validate_digest(
            definition_text,
            DigestDomain::DefinitionText,
            "definition_text",
        )?;
        validate_digest(
            normalized_ritual,
            DigestDomain::NormalizedDefinition,
            "normalized_ritual",
        )?;
        validate_optional_digest(
            normalized_fault_overlay,
            DigestDomain::NormalizedFaultOverlay,
            "normalized_fault_overlay",
        )?;
        validate_optional_digest(
            normalized_run_metadata,
            DigestDomain::NormalizedRunMetadata,
            "normalized_run_metadata",
        )?;
        validate_digest(
            elaborated_graph,
            DigestDomain::ElaboratedGraph,
            "elaborated_graph",
        )?;
        validate_digest(
            effective_configuration,
            DigestDomain::EffectiveConfiguration,
            "effective_configuration",
        )?;
        validate_record_kind(admission_capture, RecordKind::Capture, "admission_capture")?;
        validate_digest(admission_tree, DigestDomain::Tree, "admission_tree")?;
        if let Some(revision) = ritual_revision {
            validate_record_kind(revision, RecordKind::RitualRevision, "ritual_revision")?;
        }
        let executor_profile = executor_profile.into();
        let giwri_version = giwri_version.into();
        if executor_profile.is_empty() || giwri_version.is_empty() {
            return Err(BodyReader::wrong_shape(
                "executor_profile/giwri_version",
                "non-empty versioned text",
            ));
        }
        validate_source(&source)?;
        Ok(Self {
            id,
            definition_text,
            normalized_ritual: Some(normalized_ritual),
            normalized_fault_overlay,
            normalized_run_metadata,
            elaborated_graph: Some(elaborated_graph),
            effective_configuration,
            admission_capture,
            admission_tree,
            source,
            started_at,
            executor_profile,
            giwri_version,
            ritual_revision,
        })
    }

    /// This run root's identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// Exact loaded source snapshot identity.
    #[must_use]
    pub const fn definition_text(&self) -> ContentDigest {
        self.definition_text
    }

    /// A run root on the consumer-declared surface; see
    /// [`Self::on_consumer_surface`].
    ///
    /// # Errors
    ///
    /// As [`Self::new`], for the members both surfaces share.
    #[allow(clippy::too_many_arguments)]
    pub fn consumer_declared(
        id: RecordId,
        definition_text: ContentDigest,
        normalized_fault_overlay: Option<ContentDigest>,
        normalized_run_metadata: Option<ContentDigest>,
        effective_configuration: ContentDigest,
        admission_capture: RecordId,
        admission_tree: ContentDigest,
        source: GraphInstanceSource,
        started_at: ObservationTimestamp,
        executor_profile: impl Into<String>,
        giwri_version: impl Into<String>,
        ritual_revision: Option<RecordId>,
    ) -> Result<Self, RecordDecodeError> {
        // The shared constructor validates every member both surfaces have;
        // the routed pair it also requires is removed before the value exists.
        Self::new(
            id,
            definition_text,
            ContentDigest::compute(DigestDomain::NormalizedDefinition, b""),
            normalized_fault_overlay,
            normalized_run_metadata,
            ContentDigest::compute(DigestDomain::ElaboratedGraph, b""),
            effective_configuration,
            admission_capture,
            admission_tree,
            source,
            started_at,
            executor_profile,
            giwri_version,
            ritual_revision,
        )
        .map(Self::on_consumer_surface)
    }

    /// The same run root pinned on the consumer-declared surface: it has the
    /// exact definition text and its unchanged overlay and metadata
    /// identities, and no producer-routed normalization or elaborated graph.
    #[must_use = "the consumer-declared root is a new value"]
    pub fn on_consumer_surface(mut self) -> Self {
        self.normalized_ritual = None;
        self.elaborated_graph = None;
        self
    }

    /// Whether this instance runs the consumer-declared (0.6) surface.
    #[must_use]
    pub const fn is_consumer_declared(&self) -> bool {
        self.normalized_ritual.is_none()
    }

    /// Normalized authored Ritual identity; `None` on the consumer surface.
    #[must_use]
    pub const fn normalized_ritual(&self) -> Option<ContentDigest> {
        self.normalized_ritual
    }

    /// Optional normalized fault-overlay identity.
    #[must_use]
    pub const fn normalized_fault_overlay(&self) -> Option<ContentDigest> {
        self.normalized_fault_overlay
    }

    /// Optional normalized run-metadata identity.
    #[must_use]
    pub const fn normalized_run_metadata(&self) -> Option<ContentDigest> {
        self.normalized_run_metadata
    }

    /// Elaborated graph identity; `None` on the consumer surface.
    #[must_use]
    pub const fn elaborated_graph(&self) -> Option<ContentDigest> {
        self.elaborated_graph
    }

    /// Effective non-secret configuration snapshot identity.
    #[must_use]
    pub const fn effective_configuration(&self) -> ContentDigest {
        self.effective_configuration
    }

    /// Admission Capture observation linked to this run root.
    #[must_use]
    pub const fn admission_capture(&self) -> RecordId {
        self.admission_capture
    }

    /// The immutable project tree the admission Capture established.
    #[must_use]
    pub const fn admission_tree(&self) -> ContentDigest {
        self.admission_tree
    }

    /// Typed source origin and any correspondence to the captured project tree.
    #[must_use]
    pub const fn source(&self) -> &GraphInstanceSource {
        &self.source
    }

    /// Root observation time with its clock quality.
    #[must_use]
    pub const fn started_at(&self) -> ObservationTimestamp {
        self.started_at
    }

    /// Coarse executor profile recorded for this run.
    #[must_use]
    pub fn executor_profile(&self) -> &str {
        &self.executor_profile
    }

    /// GIWRI version that created the root.
    #[must_use]
    pub fn giwri_version(&self) -> &str {
        &self.giwri_version
    }

    /// Optional typed association with a semantically matching history revision.
    #[must_use]
    pub const fn ritual_revision(&self) -> Option<RecordId> {
        self.ritual_revision
    }

    /// Encodes this value as its one canonical record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member(
                "admission_capture",
                CanonicalJson::string(self.admission_capture.to_string()),
            ),
            member(
                "admission_tree",
                CanonicalJson::string(self.admission_tree.to_string()),
            ),
            member(
                "definition_text",
                CanonicalJson::string(self.definition_text.to_string()),
            ),
            member(
                "effective_configuration",
                CanonicalJson::string(self.effective_configuration.to_string()),
            ),
            member(
                "executor_profile",
                CanonicalJson::string(&self.executor_profile),
            ),
            member("giwri_version", CanonicalJson::string(&self.giwri_version)),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("source", source_value(&self.source)),
            member("started_at", timestamp_value(self.started_at)),
        ];
        match (self.normalized_ritual, self.elaborated_graph) {
            (Some(normalized), Some(elaborated)) => {
                members.push(member(
                    "elaborated_graph",
                    CanonicalJson::string(elaborated.to_string()),
                ));
                members.push(member(
                    "normalized_ritual",
                    CanonicalJson::string(normalized.to_string()),
                ));
            }
            _ => members.push(member(
                "surface",
                CanonicalJson::string(CONSUMER_DECLARED_SURFACE),
            )),
        }
        if let Some(digest) = self.normalized_fault_overlay {
            members.push(member(
                "normalized_fault_overlay",
                CanonicalJson::string(digest.to_string()),
            ));
        }
        if let Some(digest) = self.normalized_run_metadata {
            members.push(member(
                "normalized_run_metadata",
                CanonicalJson::string(digest.to_string()),
            ));
        }
        if let Some(revision) = self.ritual_revision {
            members.push(member(
                "ritual_revision",
                CanonicalJson::string(revision.to_string()),
            ));
        }
        body(members)
    }

    /// Reads a canonical body, refusing unknown fields, wrong digest domains,
    /// and references to another record family.
    ///
    /// # Errors
    ///
    /// Returns an error when the body is not the one canonical shape or any
    /// typed reference or digest domain is invalid.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        BodyReader::of_record(&value, |reader| {
            let id = record_identity(reader, RecordKind::GraphInstance)?;
            let definition_text = reader.digest("definition_text", DigestDomain::DefinitionText)?;
            let consumer_declared = match reader.optional_text("surface")? {
                None => false,
                Some(CONSUMER_DECLARED_SURFACE) => true,
                Some(other) => {
                    return Err(RecordDecodeError::UnreadableValue {
                        member: "surface".to_owned(),
                        value: other.to_owned(),
                    });
                }
            };
            let producer_routed = |reader: &BodyReader<'_>| -> Result<_, RecordDecodeError> {
                Ok((
                    reader.digest("normalized_ritual", DigestDomain::NormalizedDefinition)?,
                    reader.digest("elaborated_graph", DigestDomain::ElaboratedGraph)?,
                ))
            };
            // The consumer surface pins a placeholder pair only while the
            // shared constructor validates; it is removed below, so its
            // bytes never carry one.
            let (normalized_ritual, elaborated_graph) = if consumer_declared {
                (
                    ContentDigest::compute(DigestDomain::NormalizedDefinition, b""),
                    ContentDigest::compute(DigestDomain::ElaboratedGraph, b""),
                )
            } else {
                producer_routed(reader)?
            };
            let overlay_domain = DigestDomain::NormalizedFaultOverlay;
            let fault_overlay =
                reader.optional_digest("normalized_fault_overlay", overlay_domain)?;
            let metadata_domain = DigestDomain::NormalizedRunMetadata;
            let run_metadata =
                reader.optional_digest("normalized_run_metadata", metadata_domain)?;
            let configuration_domain = DigestDomain::EffectiveConfiguration;
            let configuration = reader.digest("effective_configuration", configuration_domain)?;
            let admission_capture =
                typed_reference(reader, "admission_capture", RecordKind::Capture)?;
            let admission_tree = reader.digest("admission_tree", DigestDomain::Tree)?;
            let source = reader.object("source", decode_source)?;
            let started_at = reader.object("started_at", decode_timestamp)?;
            let executor_profile = reader.text("executor_profile")?.to_owned();
            let giwri_version = reader.text("giwri_version")?.to_owned();
            let ritual_revision = reader
                .optional_text("ritual_revision")?
                .map(|text| parse_reference(text, "ritual_revision", RecordKind::RitualRevision))
                .transpose()?;
            Self::new(
                id,
                definition_text,
                normalized_ritual,
                fault_overlay,
                run_metadata,
                elaborated_graph,
                configuration,
                admission_capture,
                admission_tree,
                source,
                started_at,
                executor_profile,
                giwri_version,
                ritual_revision,
            )
            .map(|record| {
                if consumer_declared {
                    record.on_consumer_surface()
                } else {
                    record
                }
            })
        })
    }
}

/// Canonical effective invocation configuration, stored separately from the
/// observation record so its digest remains portable and comparable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveArgumentReference {
    name: Name,
    value: ContentDigest,
    origin: InvocationValueOrigin,
}

impl EffectiveArgumentReference {
    #[must_use]
    pub const fn name(&self) -> &Name {
        &self.name
    }

    #[must_use]
    pub const fn value(&self) -> ContentDigest {
        self.value
    }

    #[must_use]
    pub const fn origin(&self) -> InvocationValueOrigin {
        self.origin
    }

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("digest", CanonicalJson::string(self.value.to_string())),
            member("name", CanonicalJson::string(self.name.as_str())),
            member("origin", CanonicalJson::string(self.origin.keyword())),
        ])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveConfigurationSnapshot {
    digest: ContentDigest,
    canonical_bytes: Vec<u8>,
    entries: Vec<Name>,
    selection_source: EntrySelectionSource,
    /// `None` is the exact legacy V1 encoding; `Some` is V2, including an
    /// empty argument set when the new admission contract applies.
    arguments: Option<Vec<EffectiveArgumentReference>>,
}

impl EffectiveConfigurationSnapshot {
    /// Creates the V1 snapshot of effective selection and execution-resource defaults.
    #[must_use]
    pub fn new(entries: &[Name], selection: EntrySelectionSource) -> Self {
        Self::build(entries, selection, None)
    }

    /// Build the V2 configuration with exact typed argument references and
    /// their default-versus-provided origins.
    #[must_use]
    pub fn with_invocation_values(
        entries: &[Name],
        selection: EntrySelectionSource,
        values: &InvocationValues,
    ) -> Self {
        let arguments = values
            .values()
            .iter()
            .map(|value| EffectiveArgumentReference {
                name: value.name().clone(),
                value: value.digest(),
                origin: value.origin(),
            })
            .collect();
        Self::build(entries, selection, Some(arguments))
    }

    fn build(
        entries: &[Name],
        selection: EntrySelectionSource,
        arguments: Option<Vec<EffectiveArgumentReference>>,
    ) -> Self {
        let mut entries = entries.to_vec();
        entries.sort();
        entries.dedup();
        let entry_values = entries
            .iter()
            .map(|entry| CanonicalJson::string(entry.as_str()));
        let mut members = vec![
            member("entries", CanonicalJson::array(entry_values)),
            member(
                "resource_defaults",
                CanonicalJson::object_of_distinct_members(vec![
                    member(
                        "core_file_bytes",
                        CanonicalJson::saturating_integer(i128::from(crate::CORE_FILE_BYTES)),
                    ),
                    member(
                        "scratch_bytes",
                        CanonicalJson::saturating_integer(i128::from(crate::DEFAULT_SCRATCH_BYTES)),
                    ),
                    member(
                        "scratch_entries",
                        CanonicalJson::saturating_integer(i128::from(
                            crate::DEFAULT_SCRATCH_ENTRIES,
                        )),
                    ),
                    member(
                        "stderr_bytes",
                        CanonicalJson::saturating_integer(i128::from(crate::DEFAULT_CAPTURE_LIMIT)),
                    ),
                    member(
                        "stdout_bytes",
                        CanonicalJson::saturating_integer(i128::from(crate::DEFAULT_CAPTURE_LIMIT)),
                    ),
                    member(
                        "wall_clock_ms",
                        CanonicalJson::saturating_integer(
                            i128::from(crate::DEFAULT_CEILING.as_secs()) * 1_000,
                        ),
                    ),
                ]),
            ),
            member(
                "schema",
                CanonicalJson::integer(if arguments.is_some() { 2 } else { 1 }),
            ),
            member(
                "selection_source",
                CanonicalJson::string(selection_keyword(selection)),
            ),
        ];
        if let Some(arguments) = &arguments {
            members.push(member(
                "arguments",
                CanonicalJson::array(
                    arguments
                        .iter()
                        .map(EffectiveArgumentReference::to_canonical_value),
                ),
            ));
        }
        let bytes = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        let digest = ContentDigest::compute(DigestDomain::EffectiveConfiguration, &bytes);
        Self {
            digest,
            canonical_bytes: bytes,
            entries,
            selection_source: selection,
            arguments,
        }
    }

    /// Reads and validates a pinned V1 or V2 effective configuration.
    ///
    /// The snapshot is executable authority on resume, so this decoder accepts
    /// only the schemas and resource defaults this build can enforce. It also
    /// requires the exact canonical spelling produced by the constructors; an
    /// unknown member, reordered/duplicate entry, or changed default is a
    /// refusal rather than a request to reinterpret historical work.
    ///
    /// # Errors
    ///
    /// Returns an error when the JSON is malformed, its schema/defaults are
    /// unsupported, a selected entry is invalid, or the bytes are not this
    /// build's canonical snapshot for that version.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let schema = value
            .members()
            .ok_or(RecordDecodeError::NotARecordBody)?
            .iter()
            .find(|(name, _)| name == "schema")
            .and_then(|(_, value)| value.integral())
            .ok_or_else(|| BodyReader::wrong_shape("schema", "a V1 or V2 integer schema"))?;
        let expected_schema = match schema {
            1 => 1,
            2 => 2,
            other => return Err(RecordDecodeError::UnsupportedSchema(other)),
        };
        let (entries, selection_source, arguments) =
            BodyReader::of_record_schema(&value, expected_schema, |reader| {
                let entries = reader
                    .array("entries")?
                    .iter()
                    .map(|value| {
                        value
                            .text()
                            .and_then(|text| text.parse::<Name>().ok())
                            .ok_or_else(|| BodyReader::wrong_shape("entries", "an array of names"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let selection_source = reader.named("selection_source", selection_of_keyword)?;
                decode_effective_resource_defaults(reader)?;
                let arguments = if expected_schema == 2 {
                    Some(decode_effective_arguments(reader)?)
                } else {
                    None
                };
                Ok((entries, selection_source, arguments))
            })?;

        if entries.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(BodyReader::wrong_shape(
                "entries",
                "strictly sorted, duplicate-free entry names",
            ));
        }
        if let Some(arguments) = &arguments
            && arguments
                .windows(2)
                .any(|pair| pair[0].name >= pair[1].name)
        {
            return Err(BodyReader::wrong_shape(
                "arguments",
                "strictly sorted, duplicate-free argument names",
            ));
        }
        let snapshot = Self::build(&entries, selection_source, arguments);
        if snapshot.canonical_bytes != bytes {
            return Err(BodyReader::wrong_shape(
                "effective_configuration",
                "the exact canonical encoding for the stated version",
            ));
        }
        Ok(snapshot)
    }

    /// Content identity of the exact canonical configuration bytes.
    #[must_use]
    pub const fn digest(&self) -> ContentDigest {
        self.digest
    }

    /// Exact canonical bytes that must be preserved before the run root names them.
    #[must_use]
    pub fn canonical_bytes(&self) -> &[u8] {
        &self.canonical_bytes
    }

    /// The exact selected entry set pinned by this configuration.
    #[must_use]
    pub fn entries(&self) -> &[Name] {
        &self.entries
    }

    /// Whether entry selection was explicit or the automatic sole-entry rule.
    #[must_use]
    pub const fn selection_source(&self) -> EntrySelectionSource {
        self.selection_source
    }

    /// The V2 effective argument references, including their origins. `None`
    /// identifies a legacy V1 configuration rather than an empty V2 set.
    #[must_use]
    pub fn arguments(&self) -> Option<&[EffectiveArgumentReference]> {
        self.arguments.as_deref()
    }
}

fn decode_effective_resource_defaults(reader: &BodyReader<'_>) -> Result<(), RecordDecodeError> {
    reader.object("resource_defaults", |defaults| {
        for (name, expected) in [
            (
                "core_file_bytes",
                i64::try_from(crate::CORE_FILE_BYTES).unwrap_or(i64::MAX),
            ),
            (
                "scratch_bytes",
                i64::try_from(crate::DEFAULT_SCRATCH_BYTES).unwrap_or(i64::MAX),
            ),
            (
                "scratch_entries",
                i64::try_from(crate::DEFAULT_SCRATCH_ENTRIES).unwrap_or(i64::MAX),
            ),
            (
                "stderr_bytes",
                i64::try_from(crate::DEFAULT_CAPTURE_LIMIT).unwrap_or(i64::MAX),
            ),
            (
                "stdout_bytes",
                i64::try_from(crate::DEFAULT_CAPTURE_LIMIT).unwrap_or(i64::MAX),
            ),
            (
                "wall_clock_ms",
                i64::try_from(crate::DEFAULT_CEILING.as_millis()).unwrap_or(i64::MAX),
            ),
        ] {
            let actual = defaults.integral(name)?;
            if actual != expected {
                return Err(RecordDecodeError::UnreadableValue {
                    member: format!("resource_defaults.{name}"),
                    value: actual.to_string(),
                });
            }
        }
        Ok(())
    })
}

pub(crate) fn decode_effective_arguments(
    reader: &BodyReader<'_>,
) -> Result<Vec<EffectiveArgumentReference>, RecordDecodeError> {
    reader
        .array("arguments")?
        .iter()
        .map(|value| {
            BodyReader::item("arguments", value, |item| {
                let name = item.named("name", |name| Name::new(name).ok())?;
                let value: ContentDigest = item.named("digest", |digest| digest.parse().ok())?;
                if value.domain() != DigestDomain::JsonValue {
                    return Err(BodyReader::wrong_shape(
                        "arguments.digest",
                        "a JSON-value digest",
                    ));
                }
                let origin = item.named("origin", InvocationValueOrigin::of_keyword)?;
                Ok(EffectiveArgumentReference {
                    name,
                    value,
                    origin,
                })
            })
        })
        .collect()
}

fn validate_digest(
    digest: ContentDigest,
    expected: DigestDomain,
    member_name: &str,
) -> Result<(), RecordDecodeError> {
    if digest.domain() == expected {
        Ok(())
    } else {
        Err(RecordDecodeError::UnreadableValue {
            member: member_name.to_owned(),
            value: digest.to_string(),
        })
    }
}

fn validate_optional_digest(
    digest: Option<ContentDigest>,
    expected: DigestDomain,
    member_name: &str,
) -> Result<(), RecordDecodeError> {
    if let Some(digest) = digest {
        validate_digest(digest, expected, member_name)?;
    }
    Ok(())
}

fn validate_source(source: &GraphInstanceSource) -> Result<(), RecordDecodeError> {
    match source {
        GraphInstanceSource::ProjectRelative {
            captured_kind,
            captured_value,
            matches_loaded_text,
            ..
        } => {
            if captured_kind.is_some() != captured_value.is_some() {
                return Err(BodyReader::wrong_shape(
                    "source.capture_relation",
                    "captured_kind and captured_value together, or neither",
                ));
            }
            if let Some(kind) = captured_kind
                && captured_value.is_some_and(|value| value.domain() != kind.child_domain())
            {
                return Err(BodyReader::wrong_shape(
                    "source.captured_value",
                    "the child digest domain required by captured_kind",
                ));
            }
            let is_file = matches!(
                captured_kind,
                Some(TreeEntryKind::File | TreeEntryKind::ExecutableFile)
            );
            if is_file != matches_loaded_text.is_some() {
                return Err(BodyReader::wrong_shape(
                    "source.matches_loaded_text",
                    "present exactly when the captured entry is a regular file",
                ));
            }
        }
        GraphInstanceSource::ExternalLocalPath(path) if path.as_os_str().is_empty() => {
            return Err(BodyReader::wrong_shape(
                "source.path",
                "a non-empty external local path",
            ));
        }
        GraphInstanceSource::ExternalLocalPath(_) => {}
    }
    Ok(())
}

fn source_value(source: &GraphInstanceSource) -> CanonicalJson {
    match source {
        GraphInstanceSource::ProjectRelative {
            path,
            captured_kind,
            captured_value,
            matches_loaded_text,
        } => {
            let mut members = vec![
                member("kind", CanonicalJson::string("project_relative")),
                member("path", CanonicalJson::string(path.as_str())),
            ];
            if let (Some(kind), Some(value)) = (captured_kind, captured_value) {
                members.push(member(
                    "captured_kind",
                    CanonicalJson::string(kind.as_str()),
                ));
                members.push(member(
                    "captured_value",
                    CanonicalJson::string(value.to_string()),
                ));
            }
            if let Some(matches) = matches_loaded_text {
                members.push(member(
                    "matches_loaded_text",
                    CanonicalJson::boolean(*matches),
                ));
            }
            CanonicalJson::object_of_distinct_members(members)
        }
        GraphInstanceSource::ExternalLocalPath(path) => {
            CanonicalJson::object_of_distinct_members(vec![
                member("kind", CanonicalJson::string("external_local_path")),
                member("path", path_value(path)),
            ])
        }
    }
}

fn decode_source(reader: &BodyReader<'_>) -> Result<GraphInstanceSource, RecordDecodeError> {
    let kind = reader.text("kind")?.to_owned();
    match kind.as_str() {
        "project_relative" => {
            let path = reader.named("path", |text| LogicalPath::new(text).ok())?;
            let captured_kind = reader
                .optional_text("captured_kind")?
                .map(|text| {
                    TreeEntryKind::of_str(text).ok_or_else(|| RecordDecodeError::UnreadableValue {
                        member: "captured_kind".to_owned(),
                        value: text.to_owned(),
                    })
                })
                .transpose()?;
            let captured_value = match reader.optional_text("captured_value")? {
                None => None,
                Some(text) => Some(text.parse::<ContentDigest>().map_err(|error| {
                    RecordDecodeError::UnreadableValue {
                        member: "captured_value".to_owned(),
                        value: error.to_string(),
                    }
                })?),
            };
            let matches_loaded_text = match reader.optional_member("matches_loaded_text") {
                None => None,
                Some(_) => Some(reader.boolean("matches_loaded_text")?),
            };
            let source = GraphInstanceSource::ProjectRelative {
                path,
                captured_kind,
                captured_value,
                matches_loaded_text,
            };
            validate_source(&source)?;
            Ok(source)
        }
        "external_local_path" => {
            let source = GraphInstanceSource::ExternalLocalPath(path_member(reader, "path")?);
            validate_source(&source)?;
            Ok(source)
        }
        _ => Err(RecordDecodeError::UnreadableValue {
            member: "source.kind".to_owned(),
            value: kind,
        }),
    }
}

/// Preserves the exact source/configuration values and atomically admits the
/// `GraphInstance` plus its root continuation.
///
/// The caller invokes this only after its admission Capture has finalized. The
/// source and effective-configuration values are then preserved first, both
/// root bodies are preserved second, and one registry transaction makes the
/// pair authoritative together.
///
/// # Errors
///
/// Returns an error if a pinned digest does not match its supplied bytes, a
/// record body cannot be preserved, or the registry cannot finalize both roots
/// atomically.
pub fn admit_execution_root<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    instance: &GraphInstanceRecord,
    continuation: &ExecutionContinuationRecord,
    source_text: &[u8],
    effective_configuration: &EffectiveConfigurationSnapshot,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    admit_execution_root_inner(
        content,
        registry,
        instance,
        continuation,
        source_text,
        effective_configuration,
        None,
    )
}

/// Admit a V2 root with its invocation fact in the same registry transaction
/// that makes the `GraphInstance` and root continuation authoritative.
///
/// # Errors
///
/// Refuses any mismatched value/configuration/fact before CAS writes, or
/// returns a storage/registry failure. Values are already semantically
/// validated by [`InvocationValues::resolve`].
#[allow(clippy::too_many_arguments)]
pub fn admit_execution_root_with_invocation<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    instance: &GraphInstanceRecord,
    continuation: &ExecutionContinuationRecord,
    source_text: &[u8],
    effective_configuration: &EffectiveConfigurationSnapshot,
    values: &InvocationValues,
    invocation: &crate::InvocationValuesRecord,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let reconstructed = EffectiveConfigurationSnapshot::with_invocation_values(
        effective_configuration.entries(),
        effective_configuration.selection_source(),
        values,
    );
    if reconstructed != *effective_configuration
        || !invocation.matches_configuration(effective_configuration)
        || invocation.graph_instance() != instance.id()
        || invocation.continuation() != continuation.id()
        || continuation.parent().is_some()
        || continuation.frontier().is_some()
    {
        return Err(StoreError::new(
            instance.id().to_string(),
            StoreErrorKind::ContentDigestMismatch,
        ));
    }
    admit_execution_root_inner(
        content,
        registry,
        instance,
        continuation,
        source_text,
        effective_configuration,
        Some((values, invocation)),
    )
}

#[allow(clippy::too_many_arguments)]
fn admit_execution_root_inner<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    instance: &GraphInstanceRecord,
    continuation: &ExecutionContinuationRecord,
    source_text: &[u8],
    effective_configuration: &EffectiveConfigurationSnapshot,
    invocation: Option<(&InvocationValues, &crate::InvocationValuesRecord)>,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    if ContentDigest::compute(DigestDomain::DefinitionText, source_text) != instance.definition_text
        || ContentDigest::compute(
            DigestDomain::EffectiveConfiguration,
            effective_configuration.canonical_bytes(),
        ) != instance.effective_configuration
        || effective_configuration.digest() != instance.effective_configuration
        || continuation.graph_instance != instance.id
        || effective_configuration.arguments().is_some() != invocation.is_some()
    {
        return Err(StoreError::new(
            instance.id.to_string(),
            StoreErrorKind::ContentDigestMismatch,
        ));
    }

    if let Some((values, _)) = invocation {
        values.preserve(content)?;
    }
    content.preserve(DigestDomain::DefinitionText, source_text)?;
    let configuration_bytes = effective_configuration.canonical_bytes();
    content.preserve(DigestDomain::EffectiveConfiguration, configuration_bytes)?;
    let instance_body =
        content.preserve(GraphInstanceRecord::DOMAIN, &instance.to_canonical_bytes())?;
    let continuation_bytes = continuation.to_canonical_bytes();
    let continuation_body =
        content.preserve(ExecutionContinuationRecord::DOMAIN, &continuation_bytes)?;
    let invocation_body = invocation
        .map(|(_, record)| {
            content.preserve(
                crate::InvocationValuesRecord::DOMAIN,
                &record.to_canonical_bytes(),
            )
        })
        .transpose()?;

    let mut transaction = registry.begin()?;
    transaction.admit(instance.id, instance_body)?;
    transaction.admit(continuation.id, continuation_body)?;
    if let (Some((_, record)), Some(body)) = (invocation, invocation_body) {
        transaction.admit(record.id(), body)?;
    }
    transaction.finalize()
}

/// Preserves and admits one child continuation after its branch and exact
/// parent cut have been validated from a single admitted registry snapshot.
///
/// This writes no new `GraphInstance`, source text, effective configuration, or
/// admission Capture. The caller must pass a child produced from the verified
/// selected leaf's direct segment; the record constructor enforces the closed
/// frontier family, canonical order, parent identity, and typed links.
///
/// # Errors
///
/// Returns an error when the record is a root rather than a child, its body
/// cannot be preserved, or its registry transaction cannot be finalized.
pub fn admit_execution_continuation<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    continuation: &ExecutionContinuationRecord,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    if continuation.parent.is_none() || continuation.frontier.is_none() {
        return Err(StoreError::new(
            continuation.id.to_string(),
            StoreErrorKind::UnexpectedRegistryEntry(
                "a resumed execution must admit a child continuation".to_owned(),
            ),
        ));
    }
    let body = content.preserve(
        ExecutionContinuationRecord::DOMAIN,
        &continuation.to_canonical_bytes(),
    )?;
    let mut transaction = registry.begin()?;
    transaction.admit(continuation.id, body)?;
    transaction.finalize()
}

/// Preserves and admits one Activation before the decider performs any other
/// per-Activation work.
///
/// # Errors
///
/// Returns an error when the record body cannot be preserved or the registry
/// cannot durably admit it.
pub fn record_activation<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    activation: &ActivationRecord,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let body = content.preserve(ActivationRecord::DOMAIN, &activation.to_canonical_bytes())?;
    let mut transaction = registry.begin()?;
    transaction.admit(activation.id, body)?;
    transaction.finalize()
}

/// Preserves and admits the first `LoopVisit` before its cycle-entry
/// Activation can be admitted.
///
/// Later visits are admitted atomically with the `RouteDecision` and all of
/// its selected `EdgeObligation`s by
/// [`record_route_admission_with_next_visit`]. The first visit has no such
/// predecessor decision, so it is its own single-record admission boundary.
///
/// # Errors
///
/// Returns an error when the record body cannot be preserved or the registry
/// cannot durably admit it.
pub fn record_loop_visit<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    visit: &LoopVisitRecord,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    if visit.ordinal() != 1 || visit.previous().is_some() {
        return Err(StoreError::new(
            visit.id().to_string(),
            StoreErrorKind::UnexpectedRegistryEntry(
                "only the first LoopVisit may be admitted independently".to_owned(),
            ),
        ));
    }
    let body = content.preserve(LoopVisitRecord::DOMAIN, &visit.to_canonical_bytes())?;
    let mut transaction = registry.begin()?;
    transaction.admit(visit.id(), body)?;
    transaction.finalize()
}

/// Admits an Activation that claims one or more already-admitted path
/// obligations. The caller serializes this check-and-admit operation with the
/// continuation's local writer lock; the registry transaction makes the
/// Activation itself the durable claim, so recovery can safely discover it.
///
/// # Errors
///
/// Refuses missing obligations, obligations for another continuation or
/// Summon, or obligations already claimed by another Activation. Store and
/// content failures are returned unchanged.
pub fn record_obligation_activation<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    activation: &ActivationRecord,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    record_obligation_activation_with_join(content, registry, activation, None, &[])
}

/// Atomically admits an eligible AND-join decision together with the
/// obligation-claiming Activation it authorizes.
///
/// The join's satisfied branch set must identify exactly the obligations
/// claimed by the Activation. Keeping both facts in one registry transaction
/// prevents recovery from observing an admitted joined Activation without its
/// causal join decision, or a join decision that never admitted its consumer.
///
/// # Errors
///
/// Refuses a skipped/ineligible decision, mismatched consumer or continuation,
/// a different branch-obligation set, or any invalid/missing/already-claimed
/// obligation. Store and content failures are returned unchanged.
pub fn record_join_activation<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    activation: &ActivationRecord,
    decision: &JoinDecisionRecord,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    record_obligation_activation_with_join(content, registry, activation, Some(decision), &[])
}

/// Atomically admits a skipped join, the Activation the scheduler skipped,
/// and one blocked terminal occurrence for each stranded admitted branch.
///
/// # Errors
///
/// Refuses a mismatched skipped decision, activation claim, or blocked-path
/// occurrence, as well as invalid or already-claimed obligations.
pub fn record_skipped_join_activation<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    activation: &ActivationRecord,
    decision: &JoinDecisionRecord,
    blocked_occurrences: &[TerminalOccurrenceRecord],
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    record_obligation_activation_with_join(
        content,
        registry,
        activation,
        Some(decision),
        blocked_occurrences,
    )
}

#[expect(
    clippy::too_many_lines,
    reason = "the joined Activation claim and its shared path-claim validation form one admission barrier"
)]
fn record_obligation_activation_with_join<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    activation: &ActivationRecord,
    join: Option<&JoinDecisionRecord>,
    terminal_occurrences: &[TerminalOccurrenceRecord],
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    if activation.obligations().is_empty()
        && !matches!(
            join.map(JoinDecisionRecord::outcome),
            Some(JoinDecisionOutcome::Skipped { .. })
        )
    {
        return Err(StoreError::new(
            activation.id().to_string(),
            StoreErrorKind::UnexpectedRegistryEntry(
                "an obligation-backed Activation must claim at least one EdgeObligation".to_owned(),
            ),
        ));
    }

    if let Some(decision) = join {
        let eligible_activation = match decision.outcome() {
            JoinDecisionOutcome::Eligible { activation } => Some(*activation),
            JoinDecisionOutcome::Skipped { .. } => None,
        };
        let mut joined_obligations: Vec<_> = decision
            .required_branches()
            .iter()
            .filter_map(|branch| {
                matches!(
                    branch.evidence(),
                    JoinBranchEvidence::Satisfied { .. } | JoinBranchEvidence::Blocked { .. }
                )
                .then_some(branch.join_obligation())
                .flatten()
            })
            .map(|id| id.to_string())
            .collect();
        joined_obligations.sort_unstable();
        let mut activation_obligations: Vec<_> = activation
            .obligations()
            .iter()
            .map(ToString::to_string)
            .collect();
        activation_obligations.sort_unstable();
        if eligible_activation.is_some_and(|id| id != activation.activation_id())
            || decision.continuation() != activation.continuation()
            || decision.join_summon() != activation.summon()
            || joined_obligations != activation_obligations
        {
            return Err(StoreError::new(
                decision.id().to_string(),
                StoreErrorKind::UnexpectedRegistryEntry(
                    "eligible JoinDecision does not authorize this Activation and its exact incoming obligations"
                        .to_owned(),
                ),
            ));
        }
        match decision.outcome() {
            JoinDecisionOutcome::Eligible { .. } if !terminal_occurrences.is_empty() => {
                return Err(StoreError::new(
                    decision.id().to_string(),
                    StoreErrorKind::UnexpectedRegistryEntry(
                        "an eligible JoinDecision cannot close blocked path occurrences".to_owned(),
                    ),
                ));
            }
            JoinDecisionOutcome::Skipped { .. } => {
                let mut expected_blocked: Vec<_> = decision
                    .required_branches()
                    .iter()
                    .filter_map(|branch| {
                        matches!(branch.evidence(), JoinBranchEvidence::Blocked { .. })
                            .then_some(branch.join_obligation())
                            .flatten()
                    })
                    .map(|id| id.to_string())
                    .collect();
                let mut stated_blocked: Vec<_> = terminal_occurrences
                    .iter()
                    .filter_map(|occurrence| match occurrence.path() {
                        TerminalOccurrencePath::Obligation { obligation } => {
                            Some(obligation.to_string())
                        }
                        _ => None,
                    })
                    .collect();
                expected_blocked.sort_unstable();
                stated_blocked.sort_unstable();
                if expected_blocked != stated_blocked
                    || terminal_occurrences.iter().any(|occurrence| {
                        occurrence.continuation() != decision.continuation()
                            || occurrence.visit() != decision.visit()
                            || occurrence.cohort() != Some(decision.cohort())
                            || !matches!(
                                occurrence.cause(),
                                TerminalOccurrenceCause::BlockedJoin {
                                    decision: join_id,
                                    blocked_path,
                                } if join_id == decision.id()
                                    && occurrence.path().token() == blocked_path
                            )
                            || occurrence.category() != TerminalOccurrenceCategory::Blocked
                    })
                {
                    return Err(StoreError::new(
                        decision.id().to_string(),
                        StoreErrorKind::UnexpectedRegistryEntry(
                            "skipped JoinDecision does not match its exact blocked path occurrences"
                                .to_owned(),
                        ),
                    ));
                }
            }
            JoinDecisionOutcome::Eligible { .. } => {}
        }
    }

    let admitted_obligations: std::collections::HashMap<_, _> = registry
        .enumerate(Some(RecordKind::EdgeObligation))?
        .into_iter()
        .map(|record| (record.id(), record.digest()))
        .collect();
    for obligation_id in activation.obligations() {
        let Some(digest) = admitted_obligations.get(obligation_id) else {
            return Err(StoreError::new(
                activation.id().to_string(),
                StoreErrorKind::UnexpectedRegistryEntry(format!(
                    "Activation {} claims missing EdgeObligation {obligation_id}",
                    activation.id()
                )),
            ));
        };
        let body = content.load(digest)?;
        let obligation = EdgeObligationRecord::decode(&body).map_err(|error| {
            StoreError::new(
                activation.id().to_string(),
                StoreErrorKind::UnexpectedRegistryEntry(format!(
                    "EdgeObligation {obligation_id} has an invalid body: {error}"
                )),
            )
        })?;
        let continuation_authorized = obligation.continuation() == activation.continuation()
            || obligation_is_in_descendant_cut(
                content,
                registry,
                obligation.id(),
                obligation.continuation(),
                activation.continuation(),
            )?;
        if obligation.id() != *obligation_id
            || !continuation_authorized
            || obligation.target() != activation.summon()
        {
            return Err(StoreError::new(
                activation.id().to_string(),
                StoreErrorKind::UnexpectedRegistryEntry(format!(
                    "EdgeObligation {obligation_id} does not authorize Activation {}",
                    activation.id()
                )),
            ));
        }
    }

    let claimed: Vec<_> = registry
        .enumerate(Some(RecordKind::Activation))?
        .into_iter()
        .map(|record| {
            let body = content.load(&record.digest())?;
            let prior = ActivationRecord::decode(&body).map_err(|error| {
                StoreError::new(
                    record.id().to_string(),
                    StoreErrorKind::UnexpectedRegistryEntry(format!(
                        "Activation {} has an invalid body: {error}",
                        record.id()
                    )),
                )
            })?;
            Ok::<_, StoreError>((record.id(), prior.obligations().to_vec()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(duplicate) = activation.obligations().iter().find(|obligation| {
        claimed.iter().any(|(prior_id, prior_obligations)| {
            *prior_id != activation.id() && prior_obligations.contains(obligation)
        })
    }) {
        return Err(StoreError::new(
            activation.id().to_string(),
            StoreErrorKind::UnexpectedRegistryEntry(format!(
                "EdgeObligation {duplicate} is already claimed by an Activation"
            )),
        ));
    }

    let activation_body =
        content.preserve(ActivationRecord::DOMAIN, &activation.to_canonical_bytes())?;
    let join_body = join
        .map(|decision| {
            content.preserve(JoinDecisionRecord::DOMAIN, &decision.to_canonical_bytes())
        })
        .transpose()?;
    let terminal_bodies = terminal_occurrences
        .iter()
        .map(|occurrence| {
            content.preserve(
                TerminalOccurrenceRecord::DOMAIN,
                &occurrence.to_canonical_bytes(),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut transaction = registry.begin()?;
    if let (Some(decision), Some(body)) = (join, join_body) {
        transaction.admit(decision.id(), body)?;
    }
    transaction.admit(activation.id(), activation_body)?;
    for (occurrence, body) in terminal_occurrences.iter().zip(terminal_bodies) {
        transaction.admit(occurrence.id(), body)?;
    }
    transaction.finalize()
}

/// Whether `obligation` was carried across the exact continuation edge from
/// its owning continuation to a descendant. A resumed Activation may claim a
/// parent-owned route obligation only when the first child of that owner pins
/// the obligation in its immutable direct frontier; sibling continuations do
/// not inherit that authority merely by sharing an ancestor.
fn obligation_is_in_descendant_cut<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    obligation: RecordId,
    owner: RecordId,
    descendant: RecordId,
) -> Result<bool, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let registered: std::collections::HashMap<_, _> = registry
        .enumerate(Some(RecordKind::ExecutionContinuation))?
        .into_iter()
        .map(|record| (record.id(), record.digest()))
        .collect();
    let mut current = descendant;
    let mut visited = std::collections::HashSet::new();
    while current != owner {
        if !visited.insert(current) {
            return Ok(false);
        }
        let Some(digest) = registered.get(&current) else {
            return Ok(false);
        };
        let bytes = content.load(digest)?;
        let continuation = ExecutionContinuationRecord::decode(&bytes).map_err(|error| {
            StoreError::new(
                current.to_string(),
                StoreErrorKind::UnexpectedRegistryEntry(format!(
                    "invalid descendant ExecutionContinuation: {error}"
                )),
            )
        })?;
        if continuation.id() != current {
            return Ok(false);
        }
        let Some(parent) = continuation.parent() else {
            return Ok(false);
        };
        if parent == owner {
            return Ok(continuation
                .frontier()
                .is_some_and(|frontier| frontier.contains(&obligation)));
        }
        current = parent;
    }
    Ok(false)
}

/// Atomically admits one finalized route decision and all selected successor
/// obligations. A coordinator must call this barrier before dispatching any
/// target; replay can then reuse the same immutable edge set without
/// reevaluating predicates.
///
/// # Errors
///
/// Refuses any obligation that does not exactly represent one admitted target
/// of this decision, and propagates CAS or registry failures. A refusal before
/// the transaction leaves no authoritative route decision or obligation.
pub fn record_route_admission<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    decision: &RouteDecisionRecord,
    obligations: &[EdgeObligationRecord],
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    record_route_admission_with_next_visit(content, registry, decision, obligations, None)
}

/// Atomically admits a routed back-edge choice, its complete successor edge
/// set, and the next bounded-cycle visit it authorizes.
///
/// The new visit must advance exactly the decision's source visit, preserve
/// that visit's scope and budget, and name the cycle entry as both a requested
/// and admitted target. Recovery additionally proves continuation ancestry
/// from the immutable continuation records.
///
/// # Errors
///
/// Refuses an obligation set that disagrees with the decision, or a next visit
/// that does not follow the exact source visit and selected back edge. Store
/// failures are propagated. A refusal before finalization leaves none of these
/// records authoritative.
pub fn record_route_admission_with_next_visit<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    decision: &RouteDecisionRecord,
    obligations: &[EdgeObligationRecord],
    next_visit: Option<(&LoopVisitRecord, &LoopVisitRecord)>,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    record_route_admission_with_outcome(content, registry, decision, obligations, next_visit, None)
}

/// Atomically admits a route decision, its selected obligations, the optional
/// next recurrence visit, and an optional exhaustion occurrence for a
/// requested-but-unadmitted back edge.
///
/// # Errors
///
/// Refuses records that do not agree on the decision, continuation, visit,
/// selected obligations, or exhausted edge; storage failures are propagated.
#[expect(
    clippy::too_many_lines,
    reason = "one transaction validates and atomically admits the complete route outcome"
)]
pub fn record_route_admission_with_outcome<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    decision: &RouteDecisionRecord,
    obligations: &[EdgeObligationRecord],
    next_visit: Option<(&LoopVisitRecord, &LoopVisitRecord)>,
    exhausted: Option<&TerminalOccurrenceRecord>,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let terminal_matches_decision = exhausted.is_some_and(|occurrence| match occurrence.path() {
        TerminalOccurrencePath::RequestedEdge {
            decision: path_decision,
            target,
        } => {
            *path_decision == decision.id()
                && decision.requested_targets().binary_search(target).is_ok()
                && decision.admitted_targets().binary_search(target).is_err()
                && occurrence.cause()
                    == (TerminalOccurrenceCause::ExhaustedRoute {
                        decision: decision.id(),
                    })
                && occurrence.category() == TerminalOccurrenceCategory::Exhausted
        }
        TerminalOccurrencePath::ClosedRoute {
            decision: path_decision,
        } => {
            let category_matches = matches!(
                occurrence.category(),
                TerminalOccurrenceCategory::Success | TerminalOccurrenceCategory::Failure
            );
            *path_decision == decision.id()
                && decision.requested_targets().is_empty()
                && decision.admitted_targets().is_empty()
                && occurrence.cause()
                    == (TerminalOccurrenceCause::ClosedRoute {
                        decision: decision.id(),
                    })
                && category_matches
        }
        TerminalOccurrencePath::Obligation { .. } | TerminalOccurrencePath::Joined { .. } => false,
    });
    if let Some(occurrence) = exhausted
        && (occurrence.continuation() != decision.continuation()
            || !terminal_matches_decision
            || occurrence.visit() != decision.visit())
    {
        return Err(StoreError::new(
            decision.id().to_string(),
            StoreErrorKind::UnexpectedRegistryEntry(
                "terminal occurrence does not identify its exhausted or empty outcome of the RouteDecision"
                    .to_owned(),
            ),
        ));
    }
    if let Some((prior, next)) = next_visit {
        if exhausted.is_some() {
            return Err(StoreError::new(
                decision.id().to_string(),
                StoreErrorKind::UnexpectedRegistryEntry(
                    "one RouteDecision cannot both admit and exhaust its back edge".to_owned(),
                ),
            ));
        }
        let follows_prior = next.previous().is_some_and(|previous| {
            previous.visit() == prior.id() && previous.back_edge_decision() == decision.id()
        });
        if decision.visit() != Some(prior.id())
            || next.continuation() != decision.continuation()
            || next.scope_continuation() != prior.scope_continuation()
            || next.cycle_entry() != prior.cycle_entry()
            || next.budget() != prior.budget()
            || prior.ordinal().checked_add(1) != Some(next.ordinal())
            || !follows_prior
            || !decision.requested_targets().contains(prior.cycle_entry())
            || !decision.admitted_targets().contains(prior.cycle_entry())
        {
            return Err(StoreError::new(
                decision.id().to_string(),
                StoreErrorKind::UnexpectedRegistryEntry(format!(
                    "LoopVisit {} does not follow the admitted back edge from LoopVisit {}",
                    next.id(),
                    prior.id()
                )),
            ));
        }
    }
    let mut targets = std::collections::BTreeSet::new();
    let expected_cohort = if decision.admitted_targets().len() > 1 {
        Some(decision.id())
    } else {
        decision.cohort()
    };
    for obligation in obligations {
        if obligation.continuation() != decision.continuation()
            || obligation.origin()
                != (EdgeObligationOrigin::RouteDecision {
                    decision: decision.id(),
                })
            || obligation.source() != Some(decision.route_site())
            || obligation.visit() != decision.visit()
            || obligation.cohort() != expected_cohort
            || !decision.admitted_targets().contains(obligation.target())
            || !targets.insert(obligation.target().clone())
        {
            return Err(StoreError::new(
                decision.id().to_string(),
                StoreErrorKind::UnexpectedRegistryEntry(format!(
                    "EdgeObligation {} does not uniquely represent an admitted target of RouteDecision {}",
                    obligation.id(),
                    decision.id()
                )),
            ));
        }
    }
    let admitted_targets: std::collections::BTreeSet<_> =
        decision.admitted_targets().iter().cloned().collect();
    if targets != admitted_targets {
        return Err(StoreError::new(
            decision.id().to_string(),
            StoreErrorKind::UnexpectedRegistryEntry(format!(
                "RouteDecision {} and its EdgeObligation set disagree",
                decision.id()
            )),
        ));
    }

    let decision_body =
        content.preserve(RouteDecisionRecord::DOMAIN, &decision.to_canonical_bytes())?;
    let obligation_bodies = obligations
        .iter()
        .map(|obligation| {
            content.preserve(
                EdgeObligationRecord::DOMAIN,
                &obligation.to_canonical_bytes(),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let next_visit_body = next_visit
        .map(|(_, visit)| content.preserve(LoopVisitRecord::DOMAIN, &visit.to_canonical_bytes()))
        .transpose()?;
    let exhausted_body = exhausted
        .map(|occurrence| {
            content.preserve(
                TerminalOccurrenceRecord::DOMAIN,
                &occurrence.to_canonical_bytes(),
            )
        })
        .transpose()?;
    let mut transaction = registry.begin()?;
    transaction.admit(decision.id(), decision_body)?;
    for (obligation, body) in obligations.iter().zip(obligation_bodies) {
        transaction.admit(obligation.id(), body)?;
    }
    if let (Some((_, visit)), Some(body)) = (next_visit, next_visit_body) {
        transaction.admit(visit.id(), body)?;
    }
    if let (Some(occurrence), Some(body)) = (exhausted, exhausted_body) {
        transaction.admit(occurrence.id(), body)?;
    }
    transaction.finalize()
}

/// One continuation in a `GraphInstance`'s immutable parent/frontier lineage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionContinuationRecord {
    id: RecordId,
    graph_instance: RecordId,
    parent: Option<RecordId>,
    frontier: Option<Vec<RecordId>>,
    max_in_flight: Option<u8>,
    observed_at: Option<ObservationTimestamp>,
}

impl ExecutionContinuationRecord {
    /// The digest domain for this `ExecutionContinuationRecord`'s canonical bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::ExecutionContinuation;

    /// Creates the root continuation for a `GraphInstance`.
    ///
    /// # Errors
    ///
    /// Returns an error when either identity has the wrong record family.
    pub fn root(id: RecordId, graph_instance: RecordId) -> Result<Self, RecordDecodeError> {
        Self::root_at(id, graph_instance, current_timestamp())
    }

    /// Creates a root continuation with an explicit chronology value.
    ///
    /// This form is useful when the caller has captured the observation time
    /// at a more precise semantic boundary than record construction.
    ///
    /// # Errors
    ///
    /// Returns an error when either identity has the wrong record family.
    pub fn root_at(
        id: RecordId,
        graph_instance: RecordId,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::ExecutionContinuation, "id")?;
        validate_record_kind(graph_instance, RecordKind::GraphInstance, "graph_instance")?;
        Ok(Self {
            id,
            graph_instance,
            parent: None,
            frontier: None,
            max_in_flight: None,
            observed_at: Some(observed_at),
        })
    }

    /// This continuation's typed identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The `GraphInstance` this continuation belongs to.
    #[must_use]
    pub const fn graph_instance(&self) -> RecordId {
        self.graph_instance
    }

    /// The parent continuation, if this is not the `GraphInstance` root.
    #[must_use]
    pub const fn parent(&self) -> Option<RecordId> {
        self.parent
    }

    /// This child's exact direct execution-record segment from its parent.
    #[must_use]
    pub fn frontier(&self) -> Option<&[RecordId]> {
        self.frontier.as_deref()
    }

    /// The local worker cap governing new Awakening dispatch in this
    /// continuation. Absent only on legacy continuations.
    #[must_use]
    pub const fn max_in_flight(&self) -> Option<u8> {
        self.max_in_flight
    }

    /// Attach the execution policy chosen for this continuation.
    ///
    /// # Errors
    ///
    /// Returns an error unless the worker cap is between 1 and 64.
    pub fn with_max_in_flight(mut self, max_in_flight: u8) -> Result<Self, RecordDecodeError> {
        if !(1..=64).contains(&max_in_flight) {
            return Err(BodyReader::wrong_shape(
                "max_in_flight",
                "an integer between 1 and 64",
            ));
        }
        self.max_in_flight = Some(max_in_flight);
        Ok(self)
    }

    /// When this continuation fact was observed; absent only on legacy bodies.
    #[must_use]
    pub const fn observed_at(&self) -> Option<ObservationTimestamp> {
        self.observed_at
    }

    /// Creates a child continuation from one exact parent segment.
    ///
    /// An empty `frontier` is valid: it means the parent had no direct records
    /// in the cut, not that the composed ancestry contains no resumable work.
    ///
    /// # Errors
    ///
    /// Returns an error when an identity has the wrong record family, the
    /// parent is the child itself, or the frontier is not a strictly sorted,
    /// duplicate-free list of allowed execution record families.
    pub fn child(
        id: RecordId,
        graph_instance: RecordId,
        parent: RecordId,
        frontier: Vec<RecordId>,
    ) -> Result<Self, RecordDecodeError> {
        Self::child_at(id, graph_instance, parent, frontier, current_timestamp())
    }

    /// Creates a child continuation with an explicit chronology value.
    ///
    /// # Errors
    ///
    /// Returns an error when an identity has the wrong record family, the
    /// parent is the child itself, or the frontier is not a strictly sorted,
    /// duplicate-free list of allowed execution record families.
    pub fn child_at(
        id: RecordId,
        graph_instance: RecordId,
        parent: RecordId,
        frontier: Vec<RecordId>,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::ExecutionContinuation, "id")?;
        validate_record_kind(graph_instance, RecordKind::GraphInstance, "graph_instance")?;
        validate_record_kind(parent, RecordKind::ExecutionContinuation, "parent")?;
        if id == parent {
            return Err(BodyReader::wrong_shape(
                "parent",
                "a different execution-continuation identity",
            ));
        }
        validate_frontier(&frontier)?;
        Ok(Self {
            id,
            graph_instance,
            parent: Some(parent),
            frontier: Some(frontier),
            max_in_flight: None,
            observed_at: Some(observed_at),
        })
    }

    /// Encodes this value as its one canonical record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member(
                "graph_instance",
                CanonicalJson::string(self.graph_instance.to_string()),
            ),
            member("id", CanonicalJson::string(self.id.to_string())),
        ];
        if let Some(parent) = self.parent {
            members.push(member("parent", CanonicalJson::string(parent.to_string())));
        }
        if let Some(frontier) = &self.frontier {
            members.push(member(
                "frontier",
                CanonicalJson::array(
                    frontier
                        .iter()
                        .map(|id| CanonicalJson::string(id.to_string())),
                ),
            ));
        }
        if let Some(max_in_flight) = self.max_in_flight {
            members.push(member(
                "max_in_flight",
                CanonicalJson::integer(i32::from(max_in_flight)),
            ));
        }
        members.extend(optional_timestamp_member(self.observed_at));
        body(members)
    }

    /// Reads a canonical body, refusing missing, unknown, ill-typed, or
    /// cross-family references.
    ///
    /// # Errors
    ///
    /// Returns an error when the body is not canonical or a typed reference is
    /// invalid.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        BodyReader::of_record(&value, |reader| {
            let id = record_identity(reader, RecordKind::ExecutionContinuation)?;
            let observed_at = optional_timestamp(reader, "observed_at")?;
            let max_in_flight = reader
                .optional_member("max_in_flight")
                .map(|value| {
                    let value = value.integral().ok_or_else(|| {
                        BodyReader::wrong_shape("max_in_flight", "an integer between 1 and 64")
                    })?;
                    u8::try_from(value).map_err(|_| {
                        BodyReader::wrong_shape("max_in_flight", "an integer between 1 and 64")
                    })
                })
                .transpose()?;
            if max_in_flight.is_some_and(|value| !(1..=64).contains(&value)) {
                return Err(BodyReader::wrong_shape(
                    "max_in_flight",
                    "an integer between 1 and 64",
                ));
            }
            let graph_instance =
                typed_reference(reader, "graph_instance", RecordKind::GraphInstance)?;
            let parent_kind = RecordKind::ExecutionContinuation;
            let parent = match reader.optional_text("parent")? {
                Some(_) => Some(typed_reference(reader, "parent", parent_kind)?),
                None => None,
            };
            let frontier = if reader.optional_member("frontier").is_some() {
                let mut frontier = Vec::new();
                for item in reader.array("frontier")? {
                    let text = item.text().ok_or_else(|| {
                        BodyReader::wrong_shape(
                            "frontier",
                            "an array of execution-segment record identities",
                        )
                    })?;
                    frontier.push(parse_frontier_reference(text)?);
                }
                validate_frontier(&frontier)?;
                Some(frontier)
            } else {
                None
            };
            if parent.is_some() != frontier.is_some() {
                return Err(BodyReader::wrong_shape(
                    "parent/frontier",
                    "both absent on a root or both present on a child",
                ));
            }
            if parent == Some(id) {
                return Err(BodyReader::wrong_shape(
                    "parent",
                    "a different execution-continuation identity",
                ));
            }
            Ok(Self {
                id,
                graph_instance,
                parent,
                frontier,
                max_in_flight,
                observed_at,
            })
        })
    }
}

/// One visited Summon and the exact scheduler origin that made it eligible or
/// skipped it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationRecord {
    id: RecordId,
    continuation: RecordId,
    summon: Name,
    origin: ActivationOrigin,
    loop_visit: Option<RecordId>,
    obligations: Vec<RecordId>,
    observed_at: Option<ObservationTimestamp>,
}

impl ActivationRecord {
    /// The digest domain for this `ActivationRecord`'s canonical bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::Activation;

    /// Creates the durable fact for one scheduler visit.
    ///
    /// # Panics
    ///
    /// Panics only if a typed scheduler identity cannot be represented as its
    /// corresponding durable record identity. The scheduler creates both
    /// inputs from validated `UUIDv7` identifiers and owns the closed origin
    /// constructors.
    #[must_use]
    pub fn new(context: &ActivationContext, continuation: ExecutionContinuationId) -> Self {
        Self::new_at(context, continuation, current_timestamp())
    }

    /// Creates an Activation fact with an explicit chronology value.
    ///
    /// # Panics
    ///
    /// Panics only if a typed scheduler identity cannot be represented as its
    /// corresponding durable record identity. The scheduler creates both
    /// inputs from validated `UUIDv7` identifiers and owns the closed origin
    /// constructors.
    #[must_use]
    pub fn new_at(
        context: &ActivationContext,
        continuation: ExecutionContinuationId,
        observed_at: ObservationTimestamp,
    ) -> Self {
        let id = RecordId::new(RecordKind::Activation, context.activation().as_uuid())
            .expect("an ActivationId is a valid UUIDv7 record identity");
        let continuation = RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
            .expect("an ExecutionContinuationId is a valid UUIDv7 record identity");
        Self {
            id,
            continuation,
            summon: context.summon().clone(),
            origin: context.origin().clone(),
            loop_visit: context.loop_visit().map(crate::LoopVisitRecord::id),
            obligations: context.obligations().to_vec(),
            observed_at: Some(observed_at),
        }
    }

    /// The Activation a consumer-declared `AdmissionDecision` admits.
    ///
    /// # Errors
    ///
    /// Refuses references of the wrong families.
    pub fn admitted(
        id: RecordId,
        continuation: RecordId,
        summon: Name,
        decision: RecordId,
        loop_visit: Option<RecordId>,
        observed_at: ObservationTimestamp,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::Activation, "id")?;
        validate_record_kind(
            continuation,
            RecordKind::ExecutionContinuation,
            "continuation",
        )?;
        validate_record_kind(decision, RecordKind::AdmissionDecision, "origin.decision")?;
        if let Some(visit) = loop_visit {
            validate_record_kind(visit, RecordKind::LoopVisit, "loop_visit")?;
        }
        Ok(Self {
            id,
            continuation,
            summon,
            origin: ActivationOrigin::Admission(decision),
            loop_visit,
            obligations: Vec::new(),
            observed_at: Some(observed_at),
        })
    }

    /// This Activation's typed record identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// This Activation's identity in the scheduler vocabulary.
    ///
    /// # Panics
    ///
    /// Panics only if a valid `UUIDv7` `Activation` record cannot be converted back
    /// to the engine's `UUIDv7` `Activation` identifier.
    #[must_use]
    pub fn activation_id(&self) -> ActivationId {
        ActivationId::from_uuid(self.id.as_uuid()).expect("RecordId already guarantees UUIDv7")
    }

    /// The owning root or child continuation.
    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    /// The visited Summon.
    #[must_use]
    pub const fn summon(&self) -> &Name {
        &self.summon
    }

    /// Why the scheduler created this visit.
    #[must_use]
    pub const fn origin(&self) -> &ActivationOrigin {
        &self.origin
    }

    /// The bounded-cycle visit that scopes this Activation, if any.
    #[must_use]
    pub const fn loop_visit(&self) -> Option<RecordId> {
        self.loop_visit
    }

    /// The admitted path obligations claimed by this Activation.
    #[must_use]
    pub fn obligations(&self) -> &[RecordId] {
        &self.obligations
    }

    /// When this Activation fact was observed; absent only on legacy bodies.
    #[must_use]
    pub const fn observed_at(&self) -> Option<ObservationTimestamp> {
        self.observed_at
    }

    /// Encodes this value as its one canonical record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member(
                "continuation",
                CanonicalJson::string(self.continuation.to_string()),
            ),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("origin", origin_value(&self.origin)),
            member("summon", CanonicalJson::string(self.summon.as_str())),
        ];
        if let Some(visit) = self.loop_visit {
            members.push(member("visit", CanonicalJson::string(visit.to_string())));
        }
        if !self.obligations.is_empty() {
            members.push(member(
                "obligations",
                CanonicalJson::array(
                    self.obligations
                        .iter()
                        .map(|id| CanonicalJson::string(id.to_string())),
                ),
            ));
        }
        members.extend(optional_timestamp_member(self.observed_at));
        body(members)
    }

    /// Reads a canonical body, refusing missing, unknown, ill-typed, or
    /// cross-family references.
    ///
    /// # Errors
    ///
    /// Returns an error when the body is not canonical or its continuation,
    /// summon, or origin is invalid.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        BodyReader::of_record(&value, |reader| {
            let id = record_identity(reader, RecordKind::Activation)?;
            let observed_at = optional_timestamp(reader, "observed_at")?;
            let continuation =
                typed_reference(reader, "continuation", RecordKind::ExecutionContinuation)?;
            let summon = reader.named("summon", |value| value.parse::<Name>().ok())?;
            let origin = reader.object("origin", decode_origin)?;
            validate_origin(&origin)?;
            let obligations = reader
                .optional_array("obligations")?
                .unwrap_or_default()
                .iter()
                .map(|value| {
                    value
                        .text()
                        .and_then(|value| value.parse::<RecordId>().ok())
                        .ok_or_else(|| BodyReader::wrong_shape("obligations", "record IDs"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            validate_obligations(&obligations)?;
            let loop_visit = reader
                .optional_text("visit")?
                .map(|value| parse_reference(value, "visit", RecordKind::LoopVisit))
                .transpose()?;
            Ok(Self {
                id,
                continuation,
                summon,
                origin,
                loop_visit,
                obligations,
                observed_at,
            })
        })
    }
}

fn parse_reference(
    value: &str,
    member: &str,
    expected: RecordKind,
) -> Result<RecordId, RecordDecodeError> {
    value
        .parse::<RecordId>()
        .ok()
        .filter(|id| id.kind() == expected)
        .ok_or_else(
            || crate::record_encoding::RecordDecodeError::UnreadableValue {
                member: member.to_owned(),
                value: value.to_owned(),
            },
        )
}

fn source_activation_reference(value: &str) -> Result<RecordId, RecordDecodeError> {
    parse_reference(value, "source_activation", RecordKind::Activation)
}

fn validate_frontier(frontier: &[RecordId]) -> Result<(), RecordDecodeError> {
    if frontier
        .iter()
        .any(|id| !is_execution_segment_family(id.kind()))
        || frontier
            .windows(2)
            .any(|pair| pair[0].to_string() >= pair[1].to_string())
    {
        return Err(BodyReader::wrong_shape(
            "frontier",
            "a strictly sorted list of distinct execution-segment references",
        ));
    }
    Ok(())
}

fn parse_frontier_reference(value: &str) -> Result<RecordId, RecordDecodeError> {
    let id = value.parse::<RecordId>().map_err(|_| {
        crate::record_encoding::RecordDecodeError::UnreadableValue {
            member: "frontier".to_owned(),
            value: value.to_owned(),
        }
    })?;
    if is_execution_segment_family(id.kind()) {
        Ok(id)
    } else {
        Err(BodyReader::wrong_shape(
            "frontier",
            "a reference to a resumable execution-segment record family",
        ))
    }
}

pub(crate) const fn is_execution_segment_family(kind: RecordKind) -> bool {
    matches!(
        kind,
        RecordKind::Activation
            | RecordKind::ResolvedInputSet
            | RecordKind::AdmissionDecision
            | RecordKind::Exhaustion
            | RecordKind::GroupStop
            | RecordKind::GroupResult
            | RecordKind::MemberClaim
            | RecordKind::InputConflict
            | RecordKind::RuntimeResolution
            | RecordKind::RuntimeResolutionResult
            | RecordKind::ReuseDecision
            | RecordKind::Waking
            | RecordKind::WakingResult
            | RecordKind::ActivationResolution
            | RecordKind::LoopVisit
            | RecordKind::RouteDecision
            | RecordKind::EdgeObligation
            | RecordKind::JoinDecision
            | RecordKind::TerminalOccurrence
            | RecordKind::TerminalDisposition
            | RecordKind::Capture
            | RecordKind::PublishAttempt
            | RecordKind::BoundaryFailure
            | RecordKind::StdioFragment
    )
}

fn validate_origin(origin: &ActivationOrigin) -> Result<(), RecordDecodeError> {
    if let ActivationOrigin::IncomingEdges(edges) = origin {
        if edges
            .windows(2)
            .any(|pair| pair[0].producer() >= pair[1].producer())
        {
            return Err(BodyReader::wrong_shape(
                "origin.edges",
                "strictly sorted distinct incoming producers",
            ));
        }
        for edge in edges {
            match (edge.producer_kind(), edge.source_activation()) {
                (ProducerKind::Summon, Some(_)) => {}
                (ProducerKind::Gather, None) if !edge.activated() => {}
                _ => {
                    return Err(BodyReader::wrong_shape(
                        "origin.edges",
                        "producer-kind-consistent source Activation references",
                    ));
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_obligations(obligations: &[RecordId]) -> Result<(), RecordDecodeError> {
    if obligations
        .windows(2)
        .any(|pair| pair[0].to_string() >= pair[1].to_string())
    {
        return Err(BodyReader::wrong_shape(
            "obligations",
            "a strictly sorted set of EdgeObligation record IDs",
        ));
    }
    if obligations
        .iter()
        .any(|obligation| obligation.kind() != RecordKind::EdgeObligation)
    {
        return Err(BodyReader::wrong_shape(
            "obligations",
            "EdgeObligation record IDs",
        ));
    }
    Ok(())
}

fn origin_value(origin: &ActivationOrigin) -> CanonicalJson {
    match origin {
        ActivationOrigin::Entry {
            selected,
            selection,
        } => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("entry")),
            member("selected", CanonicalJson::boolean(*selected)),
            member(
                "selection",
                CanonicalJson::string(selection_keyword(*selection)),
            ),
        ]),
        ActivationOrigin::IncomingEdges(edges) => CanonicalJson::object_of_distinct_members(vec![
            member("edges", CanonicalJson::array(edges.iter().map(edge_value))),
            member("kind", CanonicalJson::string("incoming_edges")),
        ]),
        ActivationOrigin::Admission(decision) => CanonicalJson::object_of_distinct_members(vec![
            member("decision", CanonicalJson::string(decision.to_string())),
            member("kind", CanonicalJson::string("admission")),
        ]),
    }
}

fn edge_value(edge: &ActivationEdgeOrigin) -> CanonicalJson {
    let mut members = vec![
        member("activated", CanonicalJson::boolean(edge.activated())),
        member("producer", CanonicalJson::string(edge.producer().as_str())),
        member(
            "producer_kind",
            CanonicalJson::string(producer_kind_keyword(edge.producer_kind())),
        ),
    ];
    if let Some(activation) = edge.source_activation() {
        let id = RecordId::new(RecordKind::Activation, activation.as_uuid())
            .expect("ActivationId is UUIDv7");
        members.push(member(
            "source_activation",
            CanonicalJson::string(id.to_string()),
        ));
    }
    CanonicalJson::object_of_distinct_members(members)
}

fn decode_origin(reader: &BodyReader<'_>) -> Result<ActivationOrigin, RecordDecodeError> {
    let kind = reader.text("kind")?.to_owned();
    match kind.as_str() {
        "entry" => Ok(ActivationOrigin::Entry {
            selected: reader.boolean("selected")?,
            selection: reader.named("selection", selection_of_keyword)?,
        }),
        "incoming_edges" => {
            let edges = reader
                .array("edges")?
                .iter()
                .map(|item| {
                    BodyReader::item("origin.edges", item, |edge| {
                        let producer =
                            edge.named("producer", |value| value.parse::<Name>().ok())?;
                        let producer_kind =
                            edge.named("producer_kind", producer_kind_of_keyword)?;
                        let activated = edge.boolean("activated")?;
                        let source_activation = match edge.optional_text("source_activation")? {
                            Some(value) => Some(source_activation_reference(value)?),
                            None => None,
                        };
                        let source_activation = source_activation.map(|record| {
                            // `source_activation_reference` has already admitted
                            // only UUIDv7 RecordIds of the Activation
                            // family, so this typed projection is
                            // infallible by construction.
                            ActivationId::from_uuid(record.as_uuid())
                                .expect("a parsed Activation RecordId contains UUIDv7")
                        });
                        Ok(ActivationEdgeOrigin::from_recorded(
                            producer,
                            producer_kind,
                            source_activation,
                            activated,
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ActivationOrigin::IncomingEdges(edges))
        }
        "admission" => Ok(ActivationOrigin::Admission(parse_reference(
            reader.text("decision")?,
            "origin.decision",
            RecordKind::AdmissionDecision,
        )?)),
        _ => Err(RecordDecodeError::UnreadableValue {
            member: "origin.kind".to_owned(),
            value: kind,
        }),
    }
}

fn selection_keyword(source: EntrySelectionSource) -> &'static str {
    match source {
        EntrySelectionSource::Explicit => "explicit",
        EntrySelectionSource::AutomaticSoleEntry => "automatic_sole_entry",
    }
}

fn selection_of_keyword(value: &str) -> Option<EntrySelectionSource> {
    match value {
        "explicit" => Some(EntrySelectionSource::Explicit),
        "automatic_sole_entry" => Some(EntrySelectionSource::AutomaticSoleEntry),
        _ => None,
    }
}

fn producer_kind_keyword(kind: ProducerKind) -> &'static str {
    match kind {
        ProducerKind::Summon => "summon",
        ProducerKind::Gather => "gather",
    }
}

fn producer_kind_of_keyword(value: &str) -> Option<ProducerKind> {
    match value {
        "summon" => Some(ProducerKind::Summon),
        "gather" => Some(ProducerKind::Gather),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ActivationRecord, EffectiveConfigurationSnapshot, ExecutionContinuationRecord,
        GraphInstanceRecord, GraphInstanceSource, LoopVisitRecord, RecordDecodeError,
        is_execution_segment_family, record_loop_visit, record_obligation_activation,
    };
    use crate::record_encoding::member;
    use crate::{
        ActivationContext, ActivationDecider, ActivationEdgeOrigin, ActivationOrigin,
        EdgeObligationOrigin, EdgeObligationRecord, EntrySelectionSource, InvocationValueOrigin,
        JoinDecisionOutcome, JoinDecisionRecord, JoinRequiredBranch, record_join_activation,
        traverse,
    };
    use giwri_domain::{
        ActivationId, CanonicalJson, ClockQuality, ContentDigest, DigestDomain,
        ExecutionContinuationId, LogicalPath, ObservationTimestamp, RecordId, RecordKind,
        TreeEntryKind,
    };
    use giwri_grammar::{Disposition, Name, RitualDocument};
    use giwri_ritual::{ProducerKind, ValidatedRitual};
    use giwri_store::{
        AssumedDurable, ContentStore, Continue, DurabilityObservation, DurabilityObserver,
        MemoryObjectStore, MemoryRecordRegistry, RecordRegistry, RecordTransaction,
        RegistryFailPoint, StoreErrorKind,
    };
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct ArmedJoinAbort(AtomicBool);

    impl DurabilityObserver for ArmedJoinAbort {
        fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
            if point == RegistryFailPoint::MidTransaction && self.0.load(Ordering::SeqCst) {
                Continue::Abort
            } else {
                Continue::Proceed
            }
        }
    }

    #[test]
    fn join_decision_is_a_resumable_execution_segment_family() {
        assert!(is_execution_segment_family(RecordKind::JoinDecision));
        assert!(is_execution_segment_family(RecordKind::TerminalOccurrence));
        assert!(is_execution_segment_family(RecordKind::AdmissionDecision));
        assert!(is_execution_segment_family(RecordKind::Exhaustion));
        assert!(is_execution_segment_family(RecordKind::GroupStop));
    }

    #[test]
    fn an_interrupted_join_transaction_exposes_neither_join_nor_activation() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let observer = Arc::new(ArmedJoinAbort(AtomicBool::new(false)));
        let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(Arc::clone(
            &observer,
        )
            as Arc<dyn DurabilityObserver>));
        let graph = record_id(RecordKind::GraphInstance);
        let continuation =
            ExecutionContinuationRecord::root(record_id(RecordKind::ExecutionContinuation), graph)
                .unwrap();
        let cohort = record_id(RecordKind::RouteDecision);
        let fork_paths = [
            record_id(RecordKind::EdgeObligation),
            record_id(RecordKind::EdgeObligation),
        ];
        let join_paths = [
            record_id(RecordKind::EdgeObligation),
            record_id(RecordKind::EdgeObligation),
        ];
        let expected_sources = [Name::new("left").unwrap(), Name::new("right").unwrap()];
        let join_target = Name::new("second").unwrap();
        let mut branches = (0..2)
            .map(|index| {
                JoinRequiredBranch::satisfied(
                    fork_paths[index],
                    expected_sources[index].clone(),
                    join_paths[index],
                    record_id(RecordKind::ActivationResolution),
                )
            })
            .collect::<Vec<_>>();
        branches.sort_by_key(|branch| branch.fork_obligation().to_string());
        let activation_context = consumer_context()
            .with_obligations({
                let mut obligations = join_paths.to_vec();
                obligations.sort_by_key(ToString::to_string);
                obligations
            })
            .unwrap();
        let continuation_id =
            ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap();
        let activation = ActivationRecord::new(&activation_context, continuation_id);
        let decision = JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            join_target.clone(),
            cohort,
            None,
            branches,
            JoinDecisionOutcome::Eligible {
                activation: activation.activation_id(),
            },
        )
        .unwrap();
        let join_obligations = join_paths
            .iter()
            .zip(expected_sources)
            .map(|(id, source)| {
                EdgeObligationRecord::new(
                    *id,
                    &continuation,
                    EdgeObligationOrigin::RouteDecision { decision: cohort },
                    Some(source),
                    join_target.clone(),
                    None,
                    Some(cohort),
                    Vec::new(),
                )
                .unwrap()
            })
            .collect::<Vec<_>>();
        let mut seed = registry.begin().unwrap();
        for obligation in &join_obligations {
            let body = content
                .preserve(
                    EdgeObligationRecord::DOMAIN,
                    &obligation.to_canonical_bytes(),
                )
                .unwrap();
            seed.admit(obligation.id(), body).unwrap();
        }
        seed.finalize().unwrap();

        observer.0.store(true, Ordering::SeqCst);
        assert!(record_join_activation(&content, &registry, &activation, &decision).is_err());

        assert_eq!(
            registry.enumerate(Some(RecordKind::JoinDecision)).unwrap(),
            [] as [giwri_store::RegisteredRecord; 0]
        );
        assert_eq!(
            registry.enumerate(Some(RecordKind::Activation)).unwrap(),
            [] as [giwri_store::RegisteredRecord; 0]
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::EdgeObligation))
                .unwrap()
                .len(),
            2,
            "the preexisting branch obligations remain, but the failed join claim leaks neither record"
        );
    }

    #[test]
    fn join_activation_refuses_empty_mismatched_and_terminalized_claims() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let graph = record_id(RecordKind::GraphInstance);
        let continuation =
            ExecutionContinuationRecord::root(record_id(RecordKind::ExecutionContinuation), graph)
                .unwrap();
        let continuation_id =
            ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap();
        let join_paths = [
            record_id(RecordKind::EdgeObligation),
            record_id(RecordKind::EdgeObligation),
        ];
        let fork_paths = [
            record_id(RecordKind::EdgeObligation),
            record_id(RecordKind::EdgeObligation),
        ];
        let sources = [Name::new("left").unwrap(), Name::new("right").unwrap()];
        let mut obligations = join_paths.to_vec();
        obligations.sort_by_key(ToString::to_string);
        let activation_context = consumer_context()
            .with_obligations(obligations.clone())
            .unwrap();
        let activation = ActivationRecord::new(&activation_context, continuation_id);
        let cohort = record_id(RecordKind::RouteDecision);
        let mut branches = (0..2)
            .map(|index| {
                JoinRequiredBranch::satisfied(
                    fork_paths[index],
                    sources[index].clone(),
                    join_paths[index],
                    record_id(RecordKind::ActivationResolution),
                )
            })
            .collect::<Vec<_>>();
        branches.sort_by_key(|branch| branch.fork_obligation().to_string());
        let decision = JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            Name::new("second").unwrap(),
            cohort,
            None,
            branches,
            JoinDecisionOutcome::Eligible {
                activation: activation.activation_id(),
            },
        )
        .unwrap();

        let empty_activation = ActivationRecord::new(&consumer_context(), continuation_id);
        assert!(
            super::record_obligation_activation_with_join(
                &content,
                &registry,
                &empty_activation,
                Some(&decision),
                &[],
            )
            .is_err()
        );

        let wrong_context = consumer_context()
            .with_obligations(vec![record_id(RecordKind::EdgeObligation)])
            .unwrap();
        let wrong_activation = ActivationRecord::new(&wrong_context, continuation_id);
        assert!(
            super::record_obligation_activation_with_join(
                &content,
                &registry,
                &wrong_activation,
                Some(&decision),
                &[],
            )
            .is_err()
        );

        let route = record_id(RecordKind::RouteDecision);
        let terminal = crate::TerminalOccurrenceRecord::new(
            record_id(RecordKind::TerminalOccurrence),
            &continuation,
            crate::TerminalOccurrencePath::ClosedRoute { decision: route },
            crate::TerminalOccurrenceCause::ClosedRoute { decision: route },
            None,
            None,
            crate::TerminalOccurrenceCategory::Success,
        )
        .unwrap();
        assert!(
            super::record_obligation_activation_with_join(
                &content,
                &registry,
                &activation,
                Some(&decision),
                &[terminal],
            )
            .is_err()
        );

        let missing_context = consumer_context()
            .with_obligations(vec![record_id(RecordKind::EdgeObligation)])
            .unwrap();
        let missing_activation = ActivationRecord::new(&missing_context, continuation_id);
        assert!(record_obligation_activation(&content, &registry, &missing_activation).is_err());
        assert!(registry.is_empty());
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "blocked-join admission requires jointly checking the branch edge and its precise terminal occurrence"
    )]
    fn skipped_join_activation_requires_its_exact_blocked_path_occurrence() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let graph = record_id(RecordKind::GraphInstance);
        let continuation =
            ExecutionContinuationRecord::root(record_id(RecordKind::ExecutionContinuation), graph)
                .unwrap();
        let continuation_id =
            ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap();
        let cohort = record_id(RecordKind::RouteDecision);
        let left_path = record_id(RecordKind::EdgeObligation);
        let right_path = record_id(RecordKind::EdgeObligation);
        let blocked_join_edge = record_id(RecordKind::EdgeObligation);
        let mut branches = vec![
            JoinRequiredBranch::closed(
                left_path,
                Name::new("left").unwrap(),
                None,
                crate::JoinPathClosure::TerminalDisposition {
                    disposition: record_id(RecordKind::TerminalDisposition),
                },
            ),
            JoinRequiredBranch::blocked(
                right_path,
                Name::new("right").unwrap(),
                Some(blocked_join_edge),
                left_path,
            ),
        ];
        branches.sort_by_key(|branch| branch.fork_obligation().to_string());
        let decision = JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            Name::new("second").unwrap(),
            cohort,
            None,
            branches,
            JoinDecisionOutcome::Skipped {
                blocked_paths: vec![right_path],
            },
        )
        .unwrap();
        let activation_context = consumer_context()
            .with_obligations(vec![blocked_join_edge])
            .unwrap();
        let activation = ActivationRecord::new(&activation_context, continuation_id);
        let obligation = EdgeObligationRecord::new(
            blocked_join_edge,
            &continuation,
            EdgeObligationOrigin::RouteDecision { decision: cohort },
            Some(Name::new("right").unwrap()),
            Name::new("second").unwrap(),
            None,
            Some(cohort),
            Vec::new(),
        )
        .unwrap();
        let body = content
            .preserve(
                EdgeObligationRecord::DOMAIN,
                &obligation.to_canonical_bytes(),
            )
            .unwrap();
        let mut seed = registry.begin().unwrap();
        seed.admit(obligation.id(), body).unwrap();
        seed.finalize().unwrap();

        assert!(super::record_skipped_join_activation(
            &content,
            &registry,
            &activation,
            &decision,
            &[],
        )
        .is_err());
        assert_eq!(
            registry.enumerate(Some(RecordKind::JoinDecision)).unwrap(),
            []
        );

        let occurrence = crate::TerminalOccurrenceRecord::new(
            record_id(RecordKind::TerminalOccurrence),
            &continuation,
            crate::TerminalOccurrencePath::Obligation {
                obligation: blocked_join_edge,
            },
            crate::TerminalOccurrenceCause::BlockedJoin {
                decision: decision.id(),
                blocked_path: blocked_join_edge,
            },
            None,
            Some(cohort),
            crate::TerminalOccurrenceCategory::Blocked,
        )
        .unwrap();
        let unrelated_decision = record_id(RecordKind::RouteDecision);
        let unrelated_path = crate::TerminalOccurrenceRecord::new(
            record_id(RecordKind::TerminalOccurrence),
            &continuation,
            crate::TerminalOccurrencePath::ClosedRoute {
                decision: unrelated_decision,
            },
            crate::TerminalOccurrenceCause::ClosedRoute {
                decision: unrelated_decision,
            },
            None,
            None,
            crate::TerminalOccurrenceCategory::Success,
        )
        .unwrap();
        assert!(
            super::record_skipped_join_activation(
                &content,
                &registry,
                &activation,
                &decision,
                &[occurrence.clone(), unrelated_path],
            )
            .is_err()
        );
        super::record_skipped_join_activation(
            &content,
            &registry,
            &activation,
            &decision,
            std::slice::from_ref(&occurrence),
        )
        .expect("the exact blocked path occurrence and skipped join finalize together");
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::JoinDecision))
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::TerminalOccurrence))
                .unwrap()
                .len(),
            1
        );
    }

    fn graph(body: &str) -> ValidatedRitual {
        let document = format!("giwri_schema = \"0.5.1\"\n{body}");
        ValidatedRitual::validate(
            RitualDocument::parse(&document)
                .expect("the fixture parses")
                .ritual,
        )
        .expect("the fixture graph validates")
    }

    fn record_id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    fn digest(domain: DigestDomain) -> ContentDigest {
        ContentDigest::compute(domain, b"provenance fixture")
    }

    fn graph_instance(source: GraphInstanceSource) -> GraphInstanceRecord {
        graph_instance_with_configuration(source, digest(DigestDomain::EffectiveConfiguration))
    }

    fn graph_instance_with_configuration(
        source: GraphInstanceSource,
        effective_configuration: ContentDigest,
    ) -> GraphInstanceRecord {
        GraphInstanceRecord::new(
            record_id(RecordKind::GraphInstance),
            digest(DigestDomain::DefinitionText),
            digest(DigestDomain::NormalizedDefinition),
            Some(digest(DigestDomain::NormalizedFaultOverlay)),
            None,
            digest(DigestDomain::ElaboratedGraph),
            effective_configuration,
            RecordId::generate(RecordKind::Capture),
            digest(DigestDomain::Tree),
            source,
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            "linux-namespaces",
            "0.1.0",
            None,
        )
        .unwrap()
    }

    #[test]
    fn root_admission_validates_all_pins_before_preserving_and_admits_the_pair_together() {
        let entry = Name::new("only").unwrap();
        let snapshot = EffectiveConfigurationSnapshot::new(
            std::slice::from_ref(&entry),
            EntrySelectionSource::AutomaticSoleEntry,
        );
        let changed_snapshot = EffectiveConfigurationSnapshot::new(
            std::slice::from_ref(&entry),
            EntrySelectionSource::Explicit,
        );
        let instance = graph_instance_with_configuration(
            GraphInstanceSource::ProjectRelative {
                path: LogicalPath::new("ritual.toml").unwrap(),
                captured_kind: None,
                captured_value: None,
                matches_loaded_text: None,
            },
            snapshot.digest(),
        );
        let continuation = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .unwrap();
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();

        for (source_text, configuration, root) in [
            (b"different source".as_slice(), &snapshot, &continuation),
            (
                b"provenance fixture".as_slice(),
                &changed_snapshot,
                &continuation,
            ),
        ] {
            let error = super::admit_execution_root(
                &content,
                &registry,
                &instance,
                root,
                source_text,
                configuration,
            )
            .unwrap_err();
            assert_eq!(
                error.kind(),
                &giwri_store::StoreErrorKind::ContentDigestMismatch
            );
            assert!(registry.is_empty());
        }

        let wrong_root = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            record_id(RecordKind::GraphInstance),
        )
        .unwrap();
        let error = super::admit_execution_root(
            &content,
            &registry,
            &instance,
            &wrong_root,
            b"provenance fixture",
            &snapshot,
        )
        .unwrap_err();
        assert_eq!(
            error.kind(),
            &giwri_store::StoreErrorKind::ContentDigestMismatch
        );
        assert!(registry.is_empty());

        super::admit_execution_root(
            &content,
            &registry,
            &instance,
            &continuation,
            b"provenance fixture",
            &snapshot,
        )
        .unwrap();
        assert_eq!(registry.len(), 2);

        let continuation_id = ExecutionContinuationId::from_uuid(continuation.id().as_uuid())
            .expect("the root id is a valid continuation identity");
        let activation = ActivationRecord::new(&one_context(), continuation_id);
        super::record_activation(&content, &registry, &activation).unwrap();
        assert_eq!(registry.len(), 3);
    }

    #[test]
    fn first_loop_visit_is_admitted_before_the_cycle_entry_activation() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let instance = graph_instance(GraphInstanceSource::ExternalLocalPath(PathBuf::from(
            "/outside/ritual.toml",
        )));
        let continuation = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .unwrap();
        let visit = LoopVisitRecord::first(
            record_id(RecordKind::LoopVisit),
            &instance,
            &continuation,
            Name::new("review").unwrap(),
            3,
            Vec::new(),
        )
        .unwrap();

        record_loop_visit(&content, &registry, &visit).unwrap();

        assert_eq!(registry.len(), 1);
        let registered = registry
            .enumerate(Some(RecordKind::LoopVisit))
            .unwrap()
            .into_iter()
            .find(|record| record.id() == visit.id())
            .unwrap();
        assert_eq!(
            content.load(&registered.digest()).unwrap(),
            visit.to_canonical_bytes()
        );
    }

    #[test]
    fn a_later_loop_visit_cannot_bypass_its_route_admission() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let instance = graph_instance(GraphInstanceSource::ExternalLocalPath(PathBuf::from(
            "/outside/ritual.toml",
        )));
        let continuation = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .unwrap();
        let first = LoopVisitRecord::first(
            record_id(RecordKind::LoopVisit),
            &instance,
            &continuation,
            Name::new("review").unwrap(),
            3,
            Vec::new(),
        )
        .unwrap();
        let decision = record_id(RecordKind::RouteDecision);
        let next = LoopVisitRecord::next(
            record_id(RecordKind::LoopVisit),
            &first,
            decision,
            Vec::new(),
        )
        .unwrap();

        let error = record_loop_visit(&content, &registry, &next).unwrap_err();

        assert!(matches!(
            error.kind(),
            StoreErrorKind::UnexpectedRegistryEntry(_)
        ));
        assert!(registry.is_empty());
    }

    #[test]
    fn obligation_activation_claims_only_admitted_unclaimed_paths() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let continuation = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            record_id(RecordKind::GraphInstance),
        )
        .unwrap();
        let obligation = EdgeObligationRecord::new(
            record_id(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::InitialEntry {
                invocation_values: record_id(RecordKind::InvocationValues),
            },
            None,
            Name::new("only").unwrap(),
            None,
            None,
            vec![],
        )
        .unwrap();
        let body = content
            .preserve(
                EdgeObligationRecord::DOMAIN,
                &obligation.to_canonical_bytes(),
            )
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(obligation.id(), body).unwrap();
        transaction.finalize().unwrap();

        let continuation_id =
            ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap();
        let activation = ActivationRecord::new(
            &one_context()
                .with_obligations(vec![obligation.id()])
                .unwrap(),
            continuation_id,
        );
        record_obligation_activation(&content, &registry, &activation).unwrap();
        record_obligation_activation(&content, &registry, &activation)
            .expect("retrying the same immutable Activation is idempotent");

        let retry_claim = ActivationRecord::new(
            &one_context()
                .with_obligations(vec![obligation.id()])
                .unwrap(),
            continuation_id,
        );
        assert!(record_obligation_activation(&content, &registry, &retry_claim).is_err());
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::Activation))
                .unwrap()
                .len(),
            1
        );

        let wrong_target = ActivationRecord::new(
            &consumer_context()
                .with_obligations(vec![obligation.id()])
                .unwrap(),
            continuation_id,
        );
        assert!(record_obligation_activation(&content, &registry, &wrong_target).is_err());
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::Activation))
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one admission transaction is altered across several independently malformed durable facts"
    )]
    fn obligation_activation_refuses_malformed_admitted_facts() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let continuation = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            record_id(RecordKind::GraphInstance),
        )
        .unwrap();
        let continuation_id =
            ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap();

        let obligation = EdgeObligationRecord::new(
            record_id(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::InitialEntry {
                invocation_values: record_id(RecordKind::InvocationValues),
            },
            None,
            Name::new("only").unwrap(),
            None,
            None,
            Vec::new(),
        )
        .unwrap();
        let malformed_edge = rewrite_member(
            &obligation.to_canonical_bytes(),
            "target",
            Some(CanonicalJson::integer(7)),
        );
        let edge_body = content
            .preserve(EdgeObligationRecord::DOMAIN, &malformed_edge)
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(obligation.id(), edge_body).unwrap();
        transaction.finalize().unwrap();
        let activation = ActivationRecord::new(
            &one_context()
                .with_obligations(vec![obligation.id()])
                .unwrap(),
            continuation_id,
        );
        assert!(record_obligation_activation(&content, &registry, &activation).is_err());

        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let continuation = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            record_id(RecordKind::GraphInstance),
        )
        .unwrap();
        let continuation_id =
            ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap();
        let obligation = EdgeObligationRecord::new(
            record_id(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::InitialEntry {
                invocation_values: record_id(RecordKind::InvocationValues),
            },
            None,
            Name::new("only").unwrap(),
            None,
            None,
            Vec::new(),
        )
        .unwrap();
        let edge_body = content
            .preserve(
                EdgeObligationRecord::DOMAIN,
                &obligation.to_canonical_bytes(),
            )
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(obligation.id(), edge_body).unwrap();
        transaction.finalize().unwrap();
        let prior = ActivationRecord::new(&one_context(), continuation_id);
        let malformed_prior = rewrite_member(
            &prior.to_canonical_bytes(),
            "summon",
            Some(CanonicalJson::integer(7)),
        );
        let prior_body = content
            .preserve(ActivationRecord::DOMAIN, &malformed_prior)
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(prior.id(), prior_body).unwrap();
        transaction.finalize().unwrap();
        let activation = ActivationRecord::new(
            &one_context()
                .with_obligations(vec![obligation.id()])
                .unwrap(),
            continuation_id,
        );
        assert!(record_obligation_activation(&content, &registry, &activation).is_err());

        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let graph_instance = record_id(RecordKind::GraphInstance);
        let parent = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            graph_instance,
        )
        .unwrap();
        let obligation = EdgeObligationRecord::new(
            record_id(RecordKind::EdgeObligation),
            &parent,
            EdgeObligationOrigin::RouteDecision {
                decision: record_id(RecordKind::RouteDecision),
            },
            Some(Name::new("build").unwrap()),
            Name::new("only").unwrap(),
            None,
            None,
            Vec::new(),
        )
        .unwrap();
        let edge_body = content
            .preserve(
                EdgeObligationRecord::DOMAIN,
                &obligation.to_canonical_bytes(),
            )
            .unwrap();
        let child = ExecutionContinuationRecord::child(
            record_id(RecordKind::ExecutionContinuation),
            graph_instance,
            parent.id(),
            vec![obligation.id()],
        )
        .unwrap();
        let malformed_child = rewrite_member(
            &child.to_canonical_bytes(),
            "parent",
            Some(CanonicalJson::integer(7)),
        );
        let child_body = content
            .preserve(ExecutionContinuationRecord::DOMAIN, &malformed_child)
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(obligation.id(), edge_body).unwrap();
        transaction.admit(child.id(), child_body).unwrap();
        transaction.finalize().unwrap();
        let child_id = ExecutionContinuationId::from_uuid(child.id().as_uuid()).unwrap();
        let activation = ActivationRecord::new(
            &one_context()
                .with_obligations(vec![obligation.id()])
                .unwrap(),
            child_id,
        );
        assert!(record_obligation_activation(&content, &registry, &activation).is_err());
    }

    #[test]
    fn a_resumed_activation_claims_an_obligation_only_through_its_pinned_child_cut() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let graph_instance = record_id(RecordKind::GraphInstance);
        let parent = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            graph_instance,
        )
        .unwrap();
        let obligation = EdgeObligationRecord::new(
            record_id(RecordKind::EdgeObligation),
            &parent,
            EdgeObligationOrigin::RouteDecision {
                decision: record_id(RecordKind::RouteDecision),
            },
            Some(Name::new("build").unwrap()),
            Name::new("only").unwrap(),
            None,
            None,
            vec![],
        )
        .unwrap();
        let body = content
            .preserve(
                EdgeObligationRecord::DOMAIN,
                &obligation.to_canonical_bytes(),
            )
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(obligation.id(), body).unwrap();
        transaction.finalize().unwrap();

        let sibling = ExecutionContinuationRecord::child(
            record_id(RecordKind::ExecutionContinuation),
            graph_instance,
            parent.id(),
            vec![],
        )
        .unwrap();
        super::admit_execution_continuation(&content, &registry, &sibling).unwrap();
        let sibling_id = ExecutionContinuationId::from_uuid(sibling.id().as_uuid()).unwrap();
        let sibling_claim = ActivationRecord::new(
            &one_context()
                .with_obligations(vec![obligation.id()])
                .unwrap(),
            sibling_id,
        );
        assert!(record_obligation_activation(&content, &registry, &sibling_claim).is_err());

        let child = ExecutionContinuationRecord::child(
            record_id(RecordKind::ExecutionContinuation),
            graph_instance,
            parent.id(),
            vec![obligation.id()],
        )
        .unwrap();
        super::admit_execution_continuation(&content, &registry, &child).unwrap();
        let child_id = ExecutionContinuationId::from_uuid(child.id().as_uuid()).unwrap();
        let child_claim = ActivationRecord::new(
            &one_context()
                .with_obligations(vec![obligation.id()])
                .unwrap(),
            child_id,
        );
        record_obligation_activation(&content, &registry, &child_claim)
            .expect("the exact parent cut authorizes the resumed successor");
    }

    #[test]
    fn typed_root_requires_and_atomically_admits_matching_invocation_fact() {
        let declarations = std::collections::BTreeMap::from([(
            Name::new("tier").unwrap(),
            crate::ArgumentDeclaration::new(None, Some(CanonicalJson::string("mid"))).unwrap(),
        )]);
        let values =
            crate::InvocationValues::resolve(&declarations, &std::collections::BTreeMap::new())
                .unwrap();
        let configuration = EffectiveConfigurationSnapshot::with_invocation_values(
            &[],
            EntrySelectionSource::AutomaticSoleEntry,
            &values,
        );
        let instance = graph_instance_with_configuration(
            GraphInstanceSource::ExternalLocalPath(PathBuf::from("/fixture/ritual.toml")),
            configuration.digest(),
        );
        let root = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .unwrap();
        let invocation = crate::InvocationValuesRecord::new(
            record_id(RecordKind::InvocationValues),
            &instance,
            &root,
            &configuration,
        )
        .unwrap();
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();

        assert!(
            super::admit_execution_root(
                &content,
                &registry,
                &instance,
                &root,
                b"provenance fixture",
                &configuration,
            )
            .is_err()
        );
        assert!(registry.is_empty());

        let mismatched_values = crate::InvocationValues::resolve(
            &declarations,
            &std::collections::BTreeMap::from([(
                Name::new("tier").unwrap(),
                CanonicalJson::string("high"),
            )]),
        )
        .unwrap();
        assert!(
            super::admit_execution_root_with_invocation(
                &content,
                &registry,
                &instance,
                &root,
                b"provenance fixture",
                &configuration,
                &mismatched_values,
                &invocation,
            )
            .is_err()
        );
        assert!(registry.is_empty());

        super::admit_execution_root_with_invocation(
            &content,
            &registry,
            &instance,
            &root,
            b"provenance fixture",
            &configuration,
            &values,
            &invocation,
        )
        .unwrap();
        assert_eq!(registry.len(), 3);
        let admitted = registry
            .enumerate(Some(RecordKind::InvocationValues))
            .unwrap();
        assert_eq!(admitted.len(), 1);
        assert_eq!(admitted[0].id(), invocation.id());
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "target coverage, closed decisions and durable admission must be checked against one shared route fixture"
    )]
    fn route_admission_checks_target_coverage_and_closed_outcomes_before_recording() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let continuation = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            record_id(RecordKind::GraphInstance),
        )
        .unwrap();
        let continuation_id =
            ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap();

        let make_decision = |targets: Vec<Name>| {
            let activation_context = one_context();
            let activation = ActivationRecord::new(&activation_context, continuation_id);
            let fate = crate::ActivationFate::Terminal(crate::TerminalDisposition::new(
                record_id(RecordKind::TerminalDisposition),
                activation.activation_id(),
                Disposition::Resolved,
            ));
            crate::RouteDecisionRecord::new(
                record_id(RecordKind::RouteDecision),
                &activation,
                &fate,
                None,
                None,
                None,
                Vec::new(),
                crate::RouteDecisionMatch::PolicyDisposition {
                    disposition: Disposition::Resolved,
                    targets: targets.clone(),
                },
                targets.clone(),
                targets,
            )
            .unwrap()
        };

        let empty = make_decision(Vec::new());
        let closed = crate::TerminalOccurrenceRecord::new(
            record_id(RecordKind::TerminalOccurrence),
            &continuation,
            crate::TerminalOccurrencePath::ClosedRoute {
                decision: empty.id(),
            },
            crate::TerminalOccurrenceCause::ClosedRoute {
                decision: empty.id(),
            },
            None,
            None,
            crate::TerminalOccurrenceCategory::Success,
        )
        .unwrap();
        let unrelated_decision = record_id(RecordKind::RouteDecision);
        let mismatched_closed = crate::TerminalOccurrenceRecord::new(
            record_id(RecordKind::TerminalOccurrence),
            &continuation,
            crate::TerminalOccurrencePath::ClosedRoute {
                decision: unrelated_decision,
            },
            crate::TerminalOccurrenceCause::ClosedRoute {
                decision: unrelated_decision,
            },
            None,
            None,
            crate::TerminalOccurrenceCategory::Success,
        )
        .unwrap();
        assert!(
            super::record_route_admission_with_outcome(
                &content,
                &registry,
                &empty,
                &[],
                None,
                Some(&mismatched_closed),
            )
            .is_err()
        );
        assert!(registry.is_empty());
        super::record_route_admission_with_outcome(
            &content,
            &registry,
            &empty,
            &[],
            None,
            Some(&closed),
        )
        .expect("a canonical empty route can be finalized with its terminal occurrence");

        let empty_failure = make_decision(Vec::new());
        let failed_closed = crate::TerminalOccurrenceRecord::new(
            record_id(RecordKind::TerminalOccurrence),
            &continuation,
            crate::TerminalOccurrencePath::ClosedRoute {
                decision: empty_failure.id(),
            },
            crate::TerminalOccurrenceCause::ClosedRoute {
                decision: empty_failure.id(),
            },
            None,
            None,
            crate::TerminalOccurrenceCategory::Failure,
        )
        .unwrap();
        super::record_route_admission_with_outcome(
            &content,
            &registry,
            &empty_failure,
            &[],
            None,
            Some(&failed_closed),
        )
        .expect("a failed empty route is a valid terminal occurrence");

        let blocked_join = record_id(RecordKind::JoinDecision);
        let blocked_path = record_id(RecordKind::EdgeObligation);
        let non_route_occurrence = crate::TerminalOccurrenceRecord::new(
            record_id(RecordKind::TerminalOccurrence),
            &continuation,
            crate::TerminalOccurrencePath::Obligation {
                obligation: blocked_path,
            },
            crate::TerminalOccurrenceCause::BlockedJoin {
                decision: blocked_join,
                blocked_path,
            },
            None,
            None,
            crate::TerminalOccurrenceCategory::Blocked,
        )
        .unwrap();
        assert!(
            super::record_route_admission_with_outcome(
                &content,
                &registry,
                &make_decision(Vec::new()),
                &[],
                None,
                Some(&non_route_occurrence),
            )
            .is_err()
        );

        let target = Name::new("next").unwrap();
        let decision = make_decision(vec![target.clone()]);
        assert!(super::record_route_admission(&content, &registry, &decision, &[]).is_err());
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::RouteDecision))
                .unwrap()
                .len(),
            2,
            "a route missing its admitted edge is not partially recorded"
        );

        let obligation = EdgeObligationRecord::new(
            record_id(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::RouteDecision {
                decision: decision.id(),
            },
            Some(decision.route_site().clone()),
            target.clone(),
            None,
            None,
            Vec::new(),
        )
        .unwrap();
        let mismatched_obligation = EdgeObligationRecord::new(
            record_id(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::RouteDecision {
                decision: decision.id(),
            },
            Some(decision.route_site().clone()),
            Name::new("other").unwrap(),
            None,
            None,
            Vec::new(),
        )
        .unwrap();
        assert!(
            super::record_route_admission(
                &content,
                &registry,
                &decision,
                std::slice::from_ref(&mismatched_obligation),
            )
            .is_err()
        );
        let duplicate_obligation = EdgeObligationRecord::new(
            record_id(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::RouteDecision {
                decision: decision.id(),
            },
            Some(decision.route_site().clone()),
            target.clone(),
            None,
            None,
            Vec::new(),
        )
        .unwrap();
        assert!(
            super::record_route_admission(
                &content,
                &registry,
                &decision,
                &[obligation.clone(), duplicate_obligation],
            )
            .is_err()
        );
        super::record_route_admission(
            &content,
            &registry,
            &decision,
            std::slice::from_ref(&obligation),
        )
        .expect("one exact obligation covers the admitted target");
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::RouteDecision))
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::EdgeObligation))
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn descendant_cut_rejects_a_cyclic_continuation_chain_without_spinning() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let graph = record_id(RecordKind::GraphInstance);
        let first_id = record_id(RecordKind::ExecutionContinuation);
        let second_id = record_id(RecordKind::ExecutionContinuation);
        let unrelated_owner = record_id(RecordKind::ExecutionContinuation);
        let obligation = record_id(RecordKind::EdgeObligation);
        let first =
            ExecutionContinuationRecord::child(first_id, graph, second_id, vec![obligation])
                .unwrap();
        let second =
            ExecutionContinuationRecord::child(second_id, graph, first_id, Vec::new()).unwrap();
        super::admit_execution_continuation(&content, &registry, &first).unwrap();
        super::admit_execution_continuation(&content, &registry, &second).unwrap();

        assert!(
            !super::obligation_is_in_descendant_cut(
                &content,
                &registry,
                obligation,
                unrelated_owner,
                second_id,
            )
            .unwrap()
        );
    }

    #[test]
    fn descendant_cut_requires_a_registered_matching_child_with_the_exact_frontier() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let graph = record_id(RecordKind::GraphInstance);
        let owner =
            ExecutionContinuationRecord::root(record_id(RecordKind::ExecutionContinuation), graph)
                .unwrap();
        let owner_id = owner.id();
        let child_id = record_id(RecordKind::ExecutionContinuation);
        let obligation = record_id(RecordKind::EdgeObligation);
        let child = ExecutionContinuationRecord::child(child_id, graph, owner_id, vec![obligation])
            .unwrap();
        let admit_identity = |record: &ExecutionContinuationRecord| {
            let preserved = content
                .preserve(
                    ExecutionContinuationRecord::DOMAIN,
                    &record.to_canonical_bytes(),
                )
                .unwrap();
            let mut transaction = registry.begin().unwrap();
            transaction.admit(record.id(), preserved).unwrap();
            transaction.finalize().unwrap();
        };
        admit_identity(&owner);
        admit_identity(&child);

        assert!(
            super::obligation_is_in_descendant_cut(
                &content, &registry, obligation, owner_id, child_id,
            )
            .unwrap()
        );
        assert!(
            !super::obligation_is_in_descendant_cut(
                &content,
                &registry,
                obligation,
                owner_id,
                record_id(RecordKind::ExecutionContinuation),
            )
            .unwrap()
        );
        assert!(
            !super::obligation_is_in_descendant_cut(
                &content, &registry, obligation, child_id, owner_id,
            )
            .unwrap()
        );
        assert!(
            !super::obligation_is_in_descendant_cut(
                &content, &registry, obligation, owner_id, owner_id,
            )
            .unwrap()
        );

        let second_root =
            ExecutionContinuationRecord::root(record_id(RecordKind::ExecutionContinuation), graph)
                .unwrap();
        admit_identity(&second_root);
        assert!(
            !super::obligation_is_in_descendant_cut(
                &content,
                &registry,
                obligation,
                owner_id,
                second_root.id(),
            )
            .unwrap()
        );

        let mismatched_identity = record_id(RecordKind::ExecutionContinuation);
        let other_body =
            ExecutionContinuationRecord::root(record_id(RecordKind::ExecutionContinuation), graph)
                .unwrap();
        let preserved = content
            .preserve(
                ExecutionContinuationRecord::DOMAIN,
                &other_body.to_canonical_bytes(),
            )
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(mismatched_identity, preserved).unwrap();
        transaction.finalize().unwrap();
        assert!(
            !super::obligation_is_in_descendant_cut(
                &content,
                &registry,
                obligation,
                owner_id,
                mismatched_identity,
            )
            .unwrap()
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "next-visit pinning and the back-edge record are one causally connected admission witness"
    )]
    fn route_admission_pins_only_the_exact_next_loop_visit_from_its_back_edge() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let instance = graph_instance(GraphInstanceSource::ExternalLocalPath(PathBuf::from(
            "/fixture/ritual.toml",
        )));
        let continuation = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .unwrap();
        let prior = LoopVisitRecord::first(
            record_id(RecordKind::LoopVisit),
            &instance,
            &continuation,
            Name::new("iterate").unwrap(),
            2,
            Vec::new(),
        )
        .unwrap();
        let activation_context = one_context().with_loop_visit(&prior);
        let continuation_id =
            ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap();
        let activation = ActivationRecord::new(&activation_context, continuation_id);
        let fate = crate::ActivationFate::Terminal(crate::TerminalDisposition::new(
            record_id(RecordKind::TerminalDisposition),
            activation.activation_id(),
            Disposition::Resolved,
        ));
        let target = prior.cycle_entry().clone();
        let decision = crate::RouteDecisionRecord::new(
            record_id(RecordKind::RouteDecision),
            &activation,
            &fate,
            Some(&prior),
            None,
            None,
            Vec::new(),
            crate::RouteDecisionMatch::PolicyDisposition {
                disposition: Disposition::Resolved,
                targets: vec![target.clone()],
            },
            vec![target.clone()],
            vec![target.clone()],
        )
        .unwrap();
        let next = LoopVisitRecord::next(
            record_id(RecordKind::LoopVisit),
            &prior,
            decision.id(),
            Vec::new(),
        )
        .unwrap();
        let other_prior = LoopVisitRecord::first(
            record_id(RecordKind::LoopVisit),
            &instance,
            &continuation,
            target.clone(),
            2,
            Vec::new(),
        )
        .unwrap();
        let unrelated_next = LoopVisitRecord::next(
            record_id(RecordKind::LoopVisit),
            &other_prior,
            decision.id(),
            Vec::new(),
        )
        .unwrap();
        let obligation = EdgeObligationRecord::new(
            record_id(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::RouteDecision {
                decision: decision.id(),
            },
            Some(decision.route_site().clone()),
            target.clone(),
            Some(prior.id()),
            None,
            Vec::new(),
        )
        .unwrap();

        assert!(
            super::record_route_admission_with_next_visit(
                &content,
                &registry,
                &decision,
                std::slice::from_ref(&obligation),
                Some((&prior, &unrelated_next)),
            )
            .is_err()
        );
        assert!(registry.is_empty());

        super::record_route_admission_with_next_visit(
            &content,
            &registry,
            &decision,
            &[obligation],
            Some((&prior, &next)),
        )
        .expect("the admitted back edge and its exact next visit are finalized together");
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::LoopVisit))
                .unwrap()
                .len(),
            1
        );

        let exhausted_activation = ActivationRecord::new(&activation_context, continuation_id);
        let exhausted_fate = crate::ActivationFate::Terminal(crate::TerminalDisposition::new(
            record_id(RecordKind::TerminalDisposition),
            exhausted_activation.activation_id(),
            Disposition::Resolved,
        ));
        let exhausted_decision = crate::RouteDecisionRecord::new(
            record_id(RecordKind::RouteDecision),
            &exhausted_activation,
            &exhausted_fate,
            Some(&prior),
            None,
            None,
            Vec::new(),
            crate::RouteDecisionMatch::PolicyDisposition {
                disposition: Disposition::Resolved,
                targets: vec![target.clone()],
            },
            vec![target.clone()],
            Vec::new(),
        )
        .unwrap();
        let exhaustion = crate::TerminalOccurrenceRecord::new(
            record_id(RecordKind::TerminalOccurrence),
            &continuation,
            crate::TerminalOccurrencePath::RequestedEdge {
                decision: exhausted_decision.id(),
                target: target.clone(),
            },
            crate::TerminalOccurrenceCause::ExhaustedRoute {
                decision: exhausted_decision.id(),
            },
            Some(prior.id()),
            None,
            crate::TerminalOccurrenceCategory::Exhausted,
        )
        .unwrap();
        super::record_route_admission_with_outcome(
            &content,
            &registry,
            &exhausted_decision,
            &[],
            None,
            Some(&exhaustion),
        )
        .expect("an unadmitted requested back edge closes as an exhaustion");
        assert!(
            super::record_route_admission_with_outcome(
                &content,
                &registry,
                &exhausted_decision,
                &[],
                Some((&prior, &next)),
                Some(&exhaustion),
            )
            .is_err()
        );
    }

    #[derive(Clone)]
    struct GraphInstanceFields {
        id: RecordId,
        definition_text: ContentDigest,
        normalized_ritual: ContentDigest,
        normalized_fault_overlay: Option<ContentDigest>,
        normalized_run_metadata: Option<ContentDigest>,
        elaborated_graph: ContentDigest,
        effective_configuration: ContentDigest,
        admission_capture: RecordId,
        admission_tree: ContentDigest,
        source: GraphInstanceSource,
        executor_profile: String,
        giwri_version: String,
        ritual_revision: Option<RecordId>,
    }

    impl GraphInstanceFields {
        fn valid(source: GraphInstanceSource) -> Self {
            Self {
                id: record_id(RecordKind::GraphInstance),
                definition_text: digest(DigestDomain::DefinitionText),
                normalized_ritual: digest(DigestDomain::NormalizedDefinition),
                normalized_fault_overlay: Some(digest(DigestDomain::NormalizedFaultOverlay)),
                normalized_run_metadata: None,
                elaborated_graph: digest(DigestDomain::ElaboratedGraph),
                effective_configuration: digest(DigestDomain::EffectiveConfiguration),
                admission_capture: RecordId::generate(RecordKind::Capture),
                admission_tree: digest(DigestDomain::Tree),
                source,
                executor_profile: "linux-namespaces".to_owned(),
                giwri_version: "0.1.0".to_owned(),
                ritual_revision: None,
            }
        }

        fn build(self) -> Result<GraphInstanceRecord, RecordDecodeError> {
            GraphInstanceRecord::new(
                self.id,
                self.definition_text,
                self.normalized_ritual,
                self.normalized_fault_overlay,
                self.normalized_run_metadata,
                self.elaborated_graph,
                self.effective_configuration,
                self.admission_capture,
                self.admission_tree,
                self.source,
                ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
                self.executor_profile,
                self.giwri_version,
                self.ritual_revision,
            )
        }
    }

    #[derive(Default)]
    struct Contexts(Vec<ActivationContext>);

    impl ActivationDecider for Contexts {
        type Error = std::convert::Infallible;

        fn visit(&mut self, activation_context: &ActivationContext) -> Result<(), Self::Error> {
            self.0.push(activation_context.clone());
            Ok(())
        }

        fn decide(
            &mut self,
            _summon: &Name,
            _activation: ActivationId,
        ) -> Result<Disposition, Self::Error> {
            Ok(Disposition::Resolved)
        }

        fn skip(&mut self, _summon: &Name, _activation: ActivationId) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    fn one_context() -> ActivationContext {
        let mut contexts = Contexts::default();
        let ritual = graph(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"one\"\nentries = [\"only\"]\n\n\
             [ritual.summon.only]\ncommand = [\"true\"]\n",
        );
        let traversal = traverse(&ritual, &BTreeSet::new(), &mut contexts);
        assert!(traversal.is_ok());
        contexts.0.pop().unwrap()
    }

    fn consumer_context() -> ActivationContext {
        let mut contexts = Contexts::default();
        let ritual = graph(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"chain\"\nentries = [\"first\"]\n\n\
             [ritual.summon.first]\ncommand = [\"true\"]\npolicy.resolved = [\"second\"]\n\n\
             [ritual.summon.second]\ncommand = [\"true\"]\n",
        );
        traverse(&ritual, &BTreeSet::new(), &mut contexts).unwrap();
        contexts
            .0
            .into_iter()
            .find(|activation_context| activation_context.summon().as_str() == "second")
            .unwrap()
    }

    fn incoming_edges(origin: &ActivationOrigin) -> Option<&[ActivationEdgeOrigin]> {
        match origin {
            ActivationOrigin::IncomingEdges(edges) => Some(edges),
            ActivationOrigin::Entry { .. } | ActivationOrigin::Admission(_) => None,
        }
    }

    fn rewrite_member(bytes: &[u8], name: &str, value: Option<CanonicalJson>) -> Vec<u8> {
        let parsed = CanonicalJson::parse(bytes).unwrap();
        let mut members = parsed.members().unwrap().to_vec();
        members.retain(|(key, _)| key != name);
        if let Some(value) = value {
            members.push((name.to_owned(), value));
        }
        CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
    }

    fn rewrite_nested_member(
        bytes: &[u8],
        parent: &str,
        name: &str,
        value: Option<CanonicalJson>,
    ) -> Vec<u8> {
        let parsed = CanonicalJson::parse(bytes).unwrap();
        let mut members = parsed.members().unwrap().to_vec();
        let nested = members
            .iter_mut()
            .find(|(key, _)| key == parent)
            .unwrap()
            .1
            .members()
            .unwrap()
            .to_vec();
        let mut nested = nested;
        nested.retain(|(key, _)| key != name);
        if let Some(value) = value {
            nested.push((name.to_owned(), value));
        }
        let replacement = CanonicalJson::object_of_distinct_members(nested);
        members.retain(|(key, _)| key != parent);
        members.push((parent.to_owned(), replacement));
        CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
    }

    #[test]
    fn a_graph_instance_round_trips_typed_local_source_evidence_and_domain_links() {
        let instance = graph_instance(GraphInstanceSource::ExternalLocalPath(PathBuf::from(
            "/tmp/ritual.toml",
        )));
        let decoded = GraphInstanceRecord::decode(&instance.to_canonical_bytes()).unwrap();

        assert_eq!(decoded, instance);
        assert_eq!(decoded.id().kind(), RecordKind::GraphInstance);
        assert_eq!(decoded.admission_capture().kind(), RecordKind::Capture);
        assert_eq!(decoded.admission_tree().domain(), DigestDomain::Tree);
        assert_eq!(
            decoded.source(),
            &GraphInstanceSource::ExternalLocalPath(PathBuf::from("/tmp/ritual.toml"))
        );

        let mut fields = GraphInstanceFields::valid(GraphInstanceSource::ProjectRelative {
            path: LogicalPath::new("ritual.toml").unwrap(),
            captured_kind: None,
            captured_value: None,
            matches_loaded_text: None,
        });
        fields.normalized_run_metadata = Some(digest(DigestDomain::NormalizedRunMetadata));
        fields.ritual_revision = Some(RecordId::generate(RecordKind::RitualRevision));
        let associated = fields.build().unwrap();
        assert_eq!(
            GraphInstanceRecord::decode(&associated.to_canonical_bytes()).unwrap(),
            associated
        );
        assert_eq!(
            associated.definition_text(),
            digest(DigestDomain::DefinitionText)
        );
        assert_eq!(
            associated.normalized_ritual(),
            Some(digest(DigestDomain::NormalizedDefinition))
        );
        assert_eq!(
            associated.normalized_fault_overlay(),
            Some(digest(DigestDomain::NormalizedFaultOverlay))
        );
        assert_eq!(
            associated.normalized_run_metadata(),
            Some(digest(DigestDomain::NormalizedRunMetadata))
        );
        assert_eq!(
            associated.elaborated_graph(),
            Some(digest(DigestDomain::ElaboratedGraph))
        );
        assert_eq!(
            associated.effective_configuration(),
            digest(DigestDomain::EffectiveConfiguration)
        );
        assert_eq!(associated.executor_profile(), "linux-namespaces");
        assert_eq!(associated.giwri_version(), "0.1.0");
        assert_eq!(
            associated.ritual_revision().unwrap().kind(),
            RecordKind::RitualRevision
        );
        assert_eq!(
            associated.started_at(),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized)
        );
    }

    #[test]
    fn a_consumer_declared_instance_pins_no_routed_identity_and_round_trips() {
        let routed = graph_instance(GraphInstanceSource::ExternalLocalPath(PathBuf::from(
            "/elsewhere/ritual.toml",
        )));
        assert!(!routed.is_consumer_declared());
        let consumer = routed.clone().on_consumer_surface();
        assert!(consumer.is_consumer_declared());
        let built = GraphInstanceRecord::consumer_declared(
            routed.id(),
            routed.definition_text(),
            routed.normalized_fault_overlay(),
            routed.normalized_run_metadata(),
            routed.effective_configuration(),
            routed.admission_capture(),
            routed.admission_tree(),
            routed.source().clone(),
            routed.started_at(),
            routed.executor_profile(),
            routed.giwri_version(),
            routed.ritual_revision(),
        )
        .unwrap();
        assert_eq!(built, consumer);
        assert_eq!(consumer.normalized_ritual(), None);
        assert_eq!(consumer.elaborated_graph(), None);
        let bytes = consumer.to_canonical_bytes();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("\"surface\":\"consumer_declared\""));
        assert!(!text.contains("normalized_ritual") && !text.contains("elaborated_graph"));
        assert_eq!(GraphInstanceRecord::decode(&bytes).unwrap(), consumer);
        assert_eq!(
            GraphInstanceRecord::decode(&routed.to_canonical_bytes()).unwrap(),
            routed
        );
        let other = text.replace("consumer_declared", "elsewhere");
        assert!(GraphInstanceRecord::decode(other.as_bytes()).is_err());
        let routed_text = String::from_utf8(routed.to_canonical_bytes()).unwrap();
        let both = routed_text.replacen(
            "\"source\"",
            "\"surface\":\"consumer_declared\",\"source\"",
            1,
        );
        assert!(GraphInstanceRecord::decode(both.as_bytes()).is_err());
    }

    #[test]
    fn graph_instance_decode_refuses_corrupt_or_noncanonical_source_paths() {
        let external = graph_instance(GraphInstanceSource::ExternalLocalPath(PathBuf::from(
            "/tmp/ritual.toml",
        )));
        let noncanonical_external_path = rewrite_nested_member(
            &external.to_canonical_bytes(),
            "source",
            "path",
            Some(CanonicalJson::string("/tmp/ritual%2f.toml")),
        );
        assert!(
            GraphInstanceRecord::decode(&noncanonical_external_path).is_err(),
            "an escaped separator is not the canonical spelling of this local path"
        );

        let project_relative = graph_instance(GraphInstanceSource::ProjectRelative {
            path: LogicalPath::new("ritual.toml").unwrap(),
            captured_kind: None,
            captured_value: None,
            matches_loaded_text: None,
        });
        let traversal_path = rewrite_nested_member(
            &project_relative.to_canonical_bytes(),
            "source",
            "path",
            Some(CanonicalJson::string("../ritual.toml")),
        );
        assert!(
            GraphInstanceRecord::decode(&traversal_path).is_err(),
            "a project-relative source cannot escape its project root"
        );
    }

    #[test]
    fn a_graph_instance_rejects_missing_unknown_ill_typed_wrong_domain_and_wrong_family_fields() {
        let instance = graph_instance(GraphInstanceSource::ProjectRelative {
            path: LogicalPath::new("ritual.toml").unwrap(),
            captured_kind: Some(TreeEntryKind::File),
            captured_value: Some(digest(DigestDomain::FileContent)),
            matches_loaded_text: Some(false),
        });
        let bytes = instance.to_canonical_bytes();

        assert!(
            GraphInstanceRecord::decode(&rewrite_member(&bytes, "admission_capture", None))
                .is_err()
        );
        assert!(
            GraphInstanceRecord::decode(&rewrite_member(
                &bytes,
                "unknown",
                Some(CanonicalJson::boolean(true)),
            ))
            .is_err()
        );
        assert!(
            GraphInstanceRecord::decode(&rewrite_member(
                &bytes,
                "definition_text",
                Some(CanonicalJson::integer(3)),
            ))
            .is_err()
        );
        assert!(
            GraphInstanceRecord::decode(&rewrite_member(
                &bytes,
                "definition_text",
                Some(CanonicalJson::string(
                    digest(DigestDomain::FileContent).to_string()
                )),
            ))
            .is_err(),
            "a syntactically valid digest from another domain is still invalid here"
        );
        assert!(
            GraphInstanceRecord::decode(&rewrite_member(
                &bytes,
                "admission_capture",
                Some(CanonicalJson::string(
                    record_id(RecordKind::Activation).to_string()
                )),
            ))
            .is_err()
        );
        assert!(
            GraphInstanceRecord::decode(&rewrite_nested_member(
                &bytes,
                "source",
                "kind",
                Some(CanonicalJson::string("unknown_source")),
            ))
            .is_err()
        );
        assert!(
            GraphInstanceRecord::decode(&rewrite_nested_member(
                &bytes,
                "source",
                "matches_loaded_text",
                None,
            ))
            .is_err()
        );
        assert!(
            GraphInstanceRecord::decode(&rewrite_nested_member(
                &bytes,
                "source",
                "captured_kind",
                Some(CanonicalJson::string("not_a_tree_kind")),
            ))
            .is_err()
        );
        assert!(
            GraphInstanceRecord::decode(&rewrite_nested_member(
                &bytes,
                "source",
                "captured_value",
                Some(CanonicalJson::string("not-a-digest")),
            ))
            .is_err()
        );
    }

    #[test]
    fn graph_instance_construction_refuses_every_wrong_domain_and_reference_owner() {
        let source = GraphInstanceSource::ProjectRelative {
            path: LogicalPath::new("ritual.toml").unwrap(),
            captured_kind: None,
            captured_value: None,
            matches_loaded_text: None,
        };
        let valid = GraphInstanceFields::valid(source.clone());

        let mut invalid = valid.clone();
        invalid.id = record_id(RecordKind::Activation);
        assert!(invalid.clone().build().is_err());

        let mut invalid = valid.clone();
        invalid.definition_text = digest(DigestDomain::FileContent);
        assert!(invalid.clone().build().is_err());

        let mut invalid = valid.clone();
        invalid.normalized_ritual = digest(DigestDomain::DefinitionText);
        assert!(invalid.clone().build().is_err());

        let mut invalid = valid.clone();
        invalid.normalized_fault_overlay = Some(digest(DigestDomain::NormalizedDefinition));
        assert!(invalid.clone().build().is_err());

        let mut invalid = valid.clone();
        invalid.normalized_run_metadata = Some(digest(DigestDomain::NormalizedDefinition));
        assert!(invalid.build().is_err());

        let mut invalid = valid.clone();
        invalid.elaborated_graph = digest(DigestDomain::NormalizedDefinition);
        assert!(invalid.build().is_err());

        let mut invalid = valid.clone();
        invalid.effective_configuration = digest(DigestDomain::NormalizedDefinition);
        assert!(invalid.build().is_err());

        let mut invalid = valid.clone();
        invalid.admission_capture = RecordId::generate(RecordKind::Activation);
        assert!(invalid.build().is_err());

        let mut invalid = valid.clone();
        invalid.admission_tree = digest(DigestDomain::FileContent);
        assert!(invalid.build().is_err());

        let mut invalid = valid.clone();
        invalid.ritual_revision = Some(RecordId::generate(RecordKind::Grimoire));
        assert!(invalid.build().is_err());

        let mut invalid = valid.clone();
        invalid.executor_profile.clear();
        assert!(invalid.build().is_err());

        let mut invalid = valid.clone();
        invalid.giwri_version.clear();
        assert!(invalid.build().is_err());
    }

    #[test]
    fn graph_instance_source_construction_refuses_incoherent_capture_relations() {
        let mut invalid = GraphInstanceFields::valid(GraphInstanceSource::ProjectRelative {
            path: LogicalPath::new("ritual.toml").unwrap(),
            captured_kind: Some(TreeEntryKind::File),
            captured_value: None,
            matches_loaded_text: Some(true),
        });
        assert!(invalid.clone().build().is_err());

        invalid.source = GraphInstanceSource::ProjectRelative {
            path: LogicalPath::new("ritual.toml").unwrap(),
            captured_kind: Some(TreeEntryKind::File),
            captured_value: Some(digest(DigestDomain::Tree)),
            matches_loaded_text: Some(true),
        };
        assert!(invalid.clone().build().is_err());

        invalid.source = GraphInstanceSource::ProjectRelative {
            path: LogicalPath::new("ritual.toml").unwrap(),
            captured_kind: Some(TreeEntryKind::File),
            captured_value: Some(digest(DigestDomain::FileContent)),
            matches_loaded_text: None,
        };
        assert!(invalid.clone().build().is_err());

        invalid.source = GraphInstanceSource::ProjectRelative {
            path: LogicalPath::new("ritual.toml").unwrap(),
            captured_kind: Some(TreeEntryKind::Directory),
            captured_value: Some(digest(DigestDomain::Tree)),
            matches_loaded_text: Some(false),
        };
        assert!(invalid.clone().build().is_err());

        invalid.source = GraphInstanceSource::ExternalLocalPath(PathBuf::new());
        assert!(invalid.build().is_err());
    }

    #[test]
    fn effective_configuration_pins_selection_and_resource_defaults_but_not_machine_paths() {
        let entry = Name::new("only").unwrap();
        let snapshot = EffectiveConfigurationSnapshot::new(
            std::slice::from_ref(&entry),
            EntrySelectionSource::AutomaticSoleEntry,
        );
        let encoded = std::str::from_utf8(snapshot.canonical_bytes()).unwrap();
        assert!(encoded.contains("automatic_sole_entry"));
        assert!(encoded.contains("\"schema\":1"));
        for (field, value) in [
            ("core_file_bytes", i128::from(crate::CORE_FILE_BYTES)),
            ("scratch_bytes", i128::from(crate::DEFAULT_SCRATCH_BYTES)),
            (
                "scratch_entries",
                i128::from(crate::DEFAULT_SCRATCH_ENTRIES),
            ),
            ("stderr_bytes", i128::from(crate::DEFAULT_CAPTURE_LIMIT)),
            ("stdout_bytes", i128::from(crate::DEFAULT_CAPTURE_LIMIT)),
            (
                "wall_clock_ms",
                i128::from(crate::DEFAULT_CEILING.as_secs()) * 1_000,
            ),
        ] {
            assert!(
                encoded.contains(&format!("\"{field}\":{value}")),
                "{encoded}"
            );
        }
        assert!(!encoded.contains("/tmp/"));
        assert!(!encoded.contains("API_SECRET_VALUE"));
        assert!(!encoded.contains("unmapped"));
        assert!(!encoded.contains("refuse"));
        assert_eq!(
            snapshot.digest().domain(),
            DigestDomain::EffectiveConfiguration
        );

        let explicit = EffectiveConfigurationSnapshot::new(
            std::slice::from_ref(&entry),
            EntrySelectionSource::Explicit,
        );
        assert_ne!(snapshot.digest(), explicit.digest());

        let local_path = PathBuf::from("/machine/private/project/ritual.toml");
        let instance = graph_instance(GraphInstanceSource::ExternalLocalPath(local_path.clone()));
        let instance_body = String::from_utf8(instance.to_canonical_bytes()).unwrap();
        assert!(instance_body.contains(local_path.to_str().unwrap()));
        assert!(
            !encoded.contains(local_path.to_str().unwrap()),
            "the typed external locator is provenance, not effective execution configuration"
        );

        let decoded = EffectiveConfigurationSnapshot::decode(snapshot.canonical_bytes()).unwrap();
        assert_eq!(decoded, snapshot);
        assert_eq!(decoded.entries(), std::slice::from_ref(&entry));
        assert_eq!(
            decoded.selection_source(),
            EntrySelectionSource::AutomaticSoleEntry
        );
        assert!(matches!(
            EffectiveConfigurationSnapshot::decode(&rewrite_member(
                snapshot.canonical_bytes(),
                "schema",
                Some(CanonicalJson::integer(3)),
            )),
            Err(RecordDecodeError::UnsupportedSchema(3))
        ));

        assert!(
            EffectiveConfigurationSnapshot::decode(&rewrite_member(
                snapshot.canonical_bytes(),
                "schema",
                Some(CanonicalJson::integer(2)),
            ))
            .is_err()
        );
        assert!(
            EffectiveConfigurationSnapshot::decode(&rewrite_nested_member(
                snapshot.canonical_bytes(),
                "resource_defaults",
                "wall_clock_ms",
                Some(CanonicalJson::integer(1)),
            ))
            .is_err()
        );

        let duplicated = rewrite_member(
            snapshot.canonical_bytes(),
            "entries",
            Some(CanonicalJson::array(vec![
                CanonicalJson::string(entry.as_str()),
                CanonicalJson::string(entry.as_str()),
            ])),
        );
        assert!(
            EffectiveConfigurationSnapshot::decode(&duplicated).is_err(),
            "the pinned entry list must remain strictly sorted and duplicate-free"
        );

        let mut noncanonical = snapshot.canonical_bytes().to_vec();
        noncanonical.push(b' ');
        assert!(
            EffectiveConfigurationSnapshot::decode(&noncanonical).is_err(),
            "semantically equivalent but noncanonical bytes are not pinned authority"
        );
    }

    #[test]
    fn v2_effective_configuration_pins_argument_values_and_origins() {
        let entry = Name::new("review").unwrap();
        let model = Name::new("model_tier").unwrap();
        let declarations = std::collections::BTreeMap::from([(
            model.clone(),
            crate::ArgumentDeclaration::new(
                Some(giwri_grammar::JsonShape::Enum {
                    values: ["mid".to_owned(), "high".to_owned()].into(),
                }),
                Some(CanonicalJson::string("mid")),
            )
            .unwrap(),
        )]);
        let defaulted =
            crate::InvocationValues::resolve(&declarations, &std::collections::BTreeMap::new())
                .unwrap();
        let provided = crate::InvocationValues::resolve(
            &declarations,
            &std::collections::BTreeMap::from([(model.clone(), CanonicalJson::string("mid"))]),
        )
        .unwrap();
        let legacy = EffectiveConfigurationSnapshot::new(
            std::slice::from_ref(&entry),
            EntrySelectionSource::AutomaticSoleEntry,
        );
        let v2_defaulted = EffectiveConfigurationSnapshot::with_invocation_values(
            std::slice::from_ref(&entry),
            EntrySelectionSource::AutomaticSoleEntry,
            &defaulted,
        );
        let v2_provided = EffectiveConfigurationSnapshot::with_invocation_values(
            std::slice::from_ref(&entry),
            EntrySelectionSource::AutomaticSoleEntry,
            &provided,
        );
        assert_ne!(legacy.digest(), v2_defaulted.digest());
        assert_ne!(v2_defaulted.digest(), v2_provided.digest());
        assert_eq!(v2_defaulted.arguments().unwrap()[0].name(), &model);
        assert_eq!(
            v2_defaulted.arguments().unwrap()[0].value(),
            defaulted.values()[0].digest()
        );
        assert_eq!(
            v2_defaulted.arguments().unwrap()[0].origin(),
            InvocationValueOrigin::Default
        );
        assert_eq!(
            v2_provided.arguments().unwrap()[0].origin(),
            InvocationValueOrigin::Provided
        );
        assert_eq!(
            EffectiveConfigurationSnapshot::decode(v2_defaulted.canonical_bytes()).unwrap(),
            v2_defaulted
        );

        let duplicate = v2_defaulted.arguments().unwrap()[0].to_canonical_value();
        let malformed = rewrite_member(
            v2_defaulted.canonical_bytes(),
            "arguments",
            Some(CanonicalJson::array([duplicate.clone(), duplicate])),
        );
        assert!(EffectiveConfigurationSnapshot::decode(&malformed).is_err());
        let wrong_domain = CanonicalJson::object_of_distinct_members(vec![
            member(
                "digest",
                CanonicalJson::string(
                    ContentDigest::compute(DigestDomain::FileContent, b"mid").to_string(),
                ),
            ),
            member("name", CanonicalJson::string(model.as_str())),
            member("origin", CanonicalJson::string("default")),
        ]);
        let malformed = rewrite_member(
            v2_defaulted.canonical_bytes(),
            "arguments",
            Some(CanonicalJson::array([wrong_domain])),
        );
        assert!(EffectiveConfigurationSnapshot::decode(&malformed).is_err());
    }

    #[test]
    fn fault_overlay_identity_changes_without_entering_effective_configuration() {
        let entry = Name::new("only").unwrap();
        let configuration = EffectiveConfigurationSnapshot::new(
            std::slice::from_ref(&entry),
            EntrySelectionSource::AutomaticSoleEntry,
        );
        let make = |overlay: &[u8]| {
            GraphInstanceRecord::new(
                record_id(RecordKind::GraphInstance),
                digest(DigestDomain::DefinitionText),
                digest(DigestDomain::NormalizedDefinition),
                Some(ContentDigest::compute(
                    DigestDomain::NormalizedFaultOverlay,
                    overlay,
                )),
                None,
                digest(DigestDomain::ElaboratedGraph),
                configuration.digest(),
                RecordId::generate(RecordKind::Capture),
                digest(DigestDomain::Tree),
                GraphInstanceSource::ProjectRelative {
                    path: LogicalPath::new("ritual.toml").unwrap(),
                    captured_kind: None,
                    captured_value: None,
                    matches_loaded_text: None,
                },
                ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
                "linux-namespaces",
                "0.1.0",
                None,
            )
            .unwrap()
        };
        let first = make(b"fault treatment one");
        let second = make(b"fault treatment two");
        assert_ne!(
            first.normalized_fault_overlay(),
            second.normalized_fault_overlay()
        );
        assert_eq!(
            first.effective_configuration(),
            second.effective_configuration(),
            "fault identity has its own normalized domain and is not duplicated in config"
        );
    }

    #[test]
    fn a_root_continuation_round_trips_as_a_closed_typed_record() {
        let graph_instance = record_id(RecordKind::GraphInstance);
        let id = record_id(RecordKind::ExecutionContinuation);
        let continuation = ExecutionContinuationRecord::root(id, graph_instance).unwrap();
        let bytes = continuation.to_canonical_bytes();

        let decoded = ExecutionContinuationRecord::decode(&bytes).unwrap();
        assert_eq!(decoded, continuation);
        assert_eq!(decoded.id(), id);
        assert_eq!(decoded.graph_instance(), graph_instance);
        assert!(decoded.parent().is_none());
        assert!(decoded.frontier().is_none());
        assert_eq!(
            decoded.max_in_flight(),
            None,
            "legacy constructor is retained"
        );
        assert_eq!(
            decoded
                .observed_at()
                .expect("new fact has a timestamp")
                .clock(),
            giwri_domain::ClockQuality::Unknown
        );

        let legacy = rewrite_member(&continuation.to_canonical_bytes(), "observed_at", None);
        let decoded_legacy = ExecutionContinuationRecord::decode(&legacy)
            .expect("the earlier body without time remains readable");
        assert_eq!(decoded_legacy.observed_at(), None);
        assert_eq!(decoded_legacy.to_canonical_bytes(), legacy);

        let governed = continuation.clone().with_max_in_flight(2).unwrap();
        let governed_bytes = governed.to_canonical_bytes();
        let governed_decoded = ExecutionContinuationRecord::decode(&governed_bytes).unwrap();
        assert_eq!(governed_decoded, governed);
        assert_eq!(governed_decoded.max_in_flight(), Some(2));
        for invalid in [0_u8, 65_u8] {
            assert!(continuation.clone().with_max_in_flight(invalid).is_err());
        }
        for invalid in [
            CanonicalJson::integer(0),
            CanonicalJson::integer(65),
            CanonicalJson::integer(256),
            CanonicalJson::string("2"),
        ] {
            assert!(
                ExecutionContinuationRecord::decode(&rewrite_member(
                    &bytes,
                    "max_in_flight",
                    Some(invalid),
                ))
                .is_err()
            );
        }
    }

    #[test]
    fn a_child_continuation_round_trips_its_parent_and_closed_execution_segment() {
        let graph_instance = record_id(RecordKind::GraphInstance);
        let parent = record_id(RecordKind::ExecutionContinuation);
        let id = record_id(RecordKind::ExecutionContinuation);
        let mut frontier = [
            record_id(RecordKind::Activation),
            record_id(RecordKind::Waking),
        ];
        frontier.sort_by_key(ToString::to_string);

        let child =
            ExecutionContinuationRecord::child(id, graph_instance, parent, frontier.to_vec())
                .expect("a well-formed child continuation is accepted");
        let decoded = ExecutionContinuationRecord::decode(&child.to_canonical_bytes()).unwrap();

        assert_eq!(decoded, child);
        assert_eq!(decoded.parent(), Some(parent));
        assert_eq!(decoded.frontier(), Some(frontier.as_slice()));
    }

    #[test]
    fn a_root_continuation_rejects_missing_unknown_ill_typed_and_wrong_family_fields() {
        let continuation = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            record_id(RecordKind::GraphInstance),
        )
        .unwrap();
        let bytes = continuation.to_canonical_bytes();

        let without_optional_parent = rewrite_member(&bytes, "parent", None);
        assert_eq!(
            ExecutionContinuationRecord::decode(&without_optional_parent).unwrap(),
            continuation,
            "the root continuation omits parent and frontier rather than storing nulls"
        );
        assert!(
            ExecutionContinuationRecord::decode(&rewrite_member(&bytes, "graph_instance", None))
                .is_err()
        );
        assert!(
            ExecutionContinuationRecord::decode(&rewrite_member(
                &bytes,
                "unexpected",
                Some(CanonicalJson::boolean(true)),
            ))
            .is_err()
        );
        assert!(
            ExecutionContinuationRecord::decode(&rewrite_member(
                &bytes,
                "graph_instance",
                Some(CanonicalJson::string(
                    record_id(RecordKind::Activation).to_string()
                )),
            ))
            .is_err(),
            "a typed reference cannot name the wrong record family"
        );
        assert!(
            ExecutionContinuationRecord::decode(&rewrite_member(
                &bytes,
                "id",
                Some(CanonicalJson::integer(1)),
            ))
            .is_err()
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one malformed-continuation matrix checks every frontier shape before any body is admitted"
    )]
    fn continuation_rejects_invalid_family_ids_and_frontier_shapes() {
        let graph_instance = record_id(RecordKind::GraphInstance);
        assert!(
            ExecutionContinuationRecord::root(record_id(RecordKind::Activation), graph_instance)
                .is_err()
        );
        assert!(
            ExecutionContinuationRecord::root(
                record_id(RecordKind::ExecutionContinuation),
                RecordId::generate(RecordKind::Capture)
            )
            .is_err()
        );

        let root = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            graph_instance,
        )
        .unwrap();
        let bytes = root.to_canonical_bytes();
        assert!(
            ExecutionContinuationRecord::child(root.id(), graph_instance, root.id(), Vec::new(),)
                .is_err(),
            "the typed constructor refuses a self-parenting child"
        );
        assert!(
            ExecutionContinuationRecord::decode(&rewrite_member(
                &rewrite_member(
                    &bytes,
                    "parent",
                    Some(CanonicalJson::string(root.id().to_string())),
                ),
                "frontier",
                Some(CanonicalJson::array(Vec::new())),
            ))
            .is_err(),
            "a continuation cannot name itself as its parent"
        );
        let parent =
            CanonicalJson::string(record_id(RecordKind::ExecutionContinuation).to_string());
        assert!(
            ExecutionContinuationRecord::decode(&rewrite_member(
                &bytes,
                "parent",
                Some(parent.clone()),
            ))
            .is_err()
        );

        let activation_a = record_id(RecordKind::Activation);
        let activation_b = record_id(RecordKind::Activation);
        let waking = record_id(RecordKind::Waking);
        let mut sorted = [activation_a, activation_b, waking];
        sorted.sort_by_key(ToString::to_string);
        let frontier = |items: Vec<CanonicalJson>| CanonicalJson::array(items);
        let valid_child = rewrite_member(
            &rewrite_member(&bytes, "parent", Some(parent.clone())),
            "frontier",
            Some(frontier(
                sorted
                    .iter()
                    .map(|id| CanonicalJson::string(id.to_string()))
                    .collect(),
            )),
        );
        let child = ExecutionContinuationRecord::decode(&valid_child).unwrap();
        assert_eq!(
            ExecutionContinuationRecord::decode(&child.to_canonical_bytes()).unwrap(),
            child
        );

        let parent_without_frontier = rewrite_member(&bytes, "parent", Some(parent.clone()));
        assert!(ExecutionContinuationRecord::decode(&parent_without_frontier).is_err());
        let frontier_without_parent = rewrite_member(
            &bytes,
            "frontier",
            Some(frontier(vec![CanonicalJson::string(
                activation_a.to_string(),
            )])),
        );
        assert!(ExecutionContinuationRecord::decode(&frontier_without_parent).is_err());

        for invalid_frontier in [
            frontier(vec![CanonicalJson::integer(1)]),
            frontier(vec![CanonicalJson::string("not-a-record-id")]),
            frontier(vec![CanonicalJson::string(
                record_id(RecordKind::GraphInstance).to_string(),
            )]),
            frontier(vec![CanonicalJson::string(
                record_id(RecordKind::Promotion).to_string(),
            )]),
            frontier(vec![
                CanonicalJson::string(sorted[1].to_string()),
                CanonicalJson::string(sorted[0].to_string()),
            ]),
        ] {
            let malformed = rewrite_member(
                &rewrite_member(&bytes, "parent", Some(parent.clone())),
                "frontier",
                Some(invalid_frontier),
            );
            assert!(ExecutionContinuationRecord::decode(&malformed).is_err());
        }
        let duplicate = rewrite_member(
            &rewrite_member(&bytes, "parent", Some(parent.clone())),
            "frontier",
            Some(frontier(vec![
                CanonicalJson::string(activation_a.to_string()),
                CanonicalJson::string(activation_a.to_string()),
            ])),
        );
        assert!(ExecutionContinuationRecord::decode(&duplicate).is_err());
    }

    #[test]
    fn resumed_continuation_admission_refuses_a_root_and_admits_a_child() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let graph = record_id(RecordKind::GraphInstance);
        let root =
            ExecutionContinuationRecord::root(record_id(RecordKind::ExecutionContinuation), graph)
                .unwrap();
        assert!(super::admit_execution_continuation(&content, &registry, &root).is_err());
        assert!(
            registry
                .enumerate(Some(RecordKind::ExecutionContinuation))
                .unwrap()
                .is_empty(),
            "refusing a root as a resumed child admits no record"
        );

        let child = ExecutionContinuationRecord::child(
            record_id(RecordKind::ExecutionContinuation),
            graph,
            root.id(),
            Vec::new(),
        )
        .unwrap();
        super::admit_execution_continuation(&content, &registry, &child)
            .expect("a resumed child continuation is durably admitted");
        let admitted = registry
            .enumerate(Some(RecordKind::ExecutionContinuation))
            .unwrap();
        assert_eq!(admitted.len(), 1);
        assert_eq!(admitted[0].id(), child.id());

        let unclaimed_content = ContentStore::new(MemoryObjectStore::new());
        let unclaimed_registry = MemoryRecordRegistry::new();
        let unclaimed_child = ExecutionContinuationRecord::child(
            record_id(RecordKind::ExecutionContinuation),
            graph,
            root.id(),
            Vec::new(),
        )
        .unwrap();
        let refusal = super::admit_execution_continuation(
            &unclaimed_content,
            &unclaimed_registry,
            &unclaimed_child,
        )
        .expect_err("child admission must propagate a missing durability claim");
        assert_eq!(refusal.kind(), &StoreErrorKind::DurabilityNotClaimed);
        assert_eq!(
            unclaimed_registry
                .enumerate(Some(RecordKind::ExecutionContinuation))
                .unwrap(),
            [] as [giwri_store::RegisteredRecord; 0]
        );
    }

    #[test]
    fn an_activation_round_trips_its_selection_or_predecessor_origin() {
        let continuation = ExecutionContinuationId::generate();
        let continuation_record =
            RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid()).unwrap();
        let context = one_context();
        let activation = ActivationRecord::new(&context, continuation);
        let decoded = ActivationRecord::decode(&activation.to_canonical_bytes()).unwrap();

        assert_eq!(decoded, activation);
        assert_eq!(decoded.id().kind(), RecordKind::Activation);
        assert_eq!(decoded.continuation(), continuation_record);
        assert_eq!(decoded.activation_id(), context.activation());
        assert_eq!(decoded.summon(), context.summon());
        assert_eq!(
            decoded.origin(),
            &ActivationOrigin::Entry {
                selected: true,
                selection: EntrySelectionSource::AutomaticSoleEntry,
            }
        );
        assert_eq!(
            decoded
                .observed_at()
                .expect("new fact has a timestamp")
                .clock(),
            giwri_domain::ClockQuality::Unknown
        );
        assert!(incoming_edges(decoded.origin()).is_none());

        let legacy = rewrite_member(&activation.to_canonical_bytes(), "observed_at", None);
        let decoded_legacy = ActivationRecord::decode(&legacy)
            .expect("the earlier body without time remains readable");
        assert_eq!(decoded_legacy.observed_at(), None);
        assert_eq!(decoded_legacy.to_canonical_bytes(), legacy);
    }

    #[test]
    fn an_activation_round_trips_the_obligations_that_authorize_its_path() {
        let obligation = record_id(RecordKind::EdgeObligation);
        let context = one_context()
            .with_obligations(vec![obligation])
            .expect("the obligation reference is typed");
        let activation = ActivationRecord::new(&context, ExecutionContinuationId::generate());
        let decoded = ActivationRecord::decode(&activation.to_canonical_bytes()).unwrap();
        assert_eq!(decoded.obligations(), &[obligation]);
        assert_eq!(decoded, activation);

        assert!(
            one_context()
                .with_obligations(vec![record_id(RecordKind::Capture)])
                .is_err()
        );
        assert!(
            one_context()
                .with_obligations(vec![obligation, obligation])
                .is_err()
        );

        let malformed = rewrite_member(
            &activation.to_canonical_bytes(),
            "obligations",
            Some(CanonicalJson::array([CanonicalJson::string(
                record_id(RecordKind::Capture).to_string(),
            )])),
        );
        assert!(ActivationRecord::decode(&malformed).is_err());

        let unreadable = rewrite_member(
            &activation.to_canonical_bytes(),
            "obligations",
            Some(CanonicalJson::array([CanonicalJson::string(
                "not-a-record-id",
            )])),
        );
        assert!(ActivationRecord::decode(&unreadable).is_err());
    }

    #[test]
    fn an_activation_round_trips_its_bounded_cycle_visit_scope() {
        let graph = graph_instance(GraphInstanceSource::ExternalLocalPath(PathBuf::from(
            "/fixture/ritual.toml",
        )));
        let continuation = ExecutionContinuationRecord::root(
            record_id(RecordKind::ExecutionContinuation),
            graph.id(),
        )
        .unwrap();
        let visit = crate::LoopVisitRecord::first(
            record_id(RecordKind::LoopVisit),
            &graph,
            &continuation,
            Name::new("review").unwrap(),
            3,
            vec![crate::LoopCarryValueReference::new(
                Name::new("plan").unwrap(),
                graph.admission_tree(),
                crate::LoopCarryOrigin::first(crate::LoopCarryValueOrigin::ProjectCapture {
                    graph_instance: graph.id(),
                    capture: graph.admission_capture(),
                }),
            )],
        )
        .unwrap();
        let context = one_context().with_loop_visit(&visit);
        let activation = ActivationRecord::new(
            &context,
            ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap(),
        );
        let decoded = ActivationRecord::decode(&activation.to_canonical_bytes()).unwrap();

        assert_eq!(decoded, activation);
        assert_eq!(decoded.loop_visit(), Some(visit.id()));
    }

    #[test]
    fn an_activation_round_trips_the_full_activated_predecessor_edge() {
        let continuation = ExecutionContinuationId::generate();
        let context = consumer_context();
        let activation = ActivationRecord::new(&context, continuation);
        let decoded = ActivationRecord::decode(&activation.to_canonical_bytes()).unwrap();

        assert_eq!(decoded, activation);
        let edges = incoming_edges(decoded.origin()).expect("the consumer has predecessor edges");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].producer().as_str(), "first");
        assert_eq!(edges[0].producer_kind(), ProducerKind::Summon);
        assert!(edges[0].source_activation().is_some());
        assert!(edges[0].activated());
    }

    #[test]
    fn source_path_spelling_keeps_the_canonical_local_path_text() {
        assert_eq!(
            super::source_path_spelling(std::path::Path::new("/tmp/ritual.toml")),
            "/tmp/ritual.toml"
        );
    }

    #[test]
    fn the_scheduler_fixture_can_mark_a_visit_skipped() {
        let mut contexts = Contexts::default();
        contexts
            .skip(&Name::new("skipped").unwrap(), ActivationId::generate())
            .unwrap();
    }

    #[test]
    fn an_activation_rejects_missing_unknown_ill_typed_and_wrong_family_fields() {
        let activation = ActivationRecord::new(&one_context(), ExecutionContinuationId::generate());
        let bytes = activation.to_canonical_bytes();

        assert!(ActivationRecord::decode(&rewrite_member(&bytes, "origin", None)).is_err());
        assert!(
            ActivationRecord::decode(&rewrite_member(
                &bytes,
                "unexpected",
                Some(CanonicalJson::string("unknown")),
            ))
            .is_err()
        );
        assert!(
            ActivationRecord::decode(&rewrite_member(
                &bytes,
                "continuation",
                Some(CanonicalJson::string(
                    record_id(RecordKind::GraphInstance).to_string()
                )),
            ))
            .is_err()
        );
        assert!(
            ActivationRecord::decode(&rewrite_member(
                &bytes,
                "summon",
                Some(CanonicalJson::integer(7)),
            ))
            .is_err()
        );
    }

    #[test]
    fn an_activation_rejects_duplicate_incoming_producers() {
        let activation =
            ActivationRecord::new(&consumer_context(), ExecutionContinuationId::generate());
        let body = CanonicalJson::parse(&activation.to_canonical_bytes()).unwrap();
        let origin = body
            .members()
            .unwrap()
            .iter()
            .find(|(name, _)| name == "origin")
            .map(|(_, value)| value)
            .unwrap();
        let edges = origin
            .members()
            .unwrap()
            .iter()
            .find(|(name, _)| name == "edges")
            .map(|(_, value)| value)
            .unwrap();
        let edge = edges.items().unwrap().first().unwrap().clone();
        let duplicate_origin = CanonicalJson::object_of_distinct_members(vec![
            member("edges", CanonicalJson::array(vec![edge.clone(), edge])),
            member("kind", CanonicalJson::string("incoming_edges")),
        ]);

        assert!(
            ActivationRecord::decode(&rewrite_member(
                &activation.to_canonical_bytes(),
                "origin",
                Some(duplicate_origin),
            ))
            .is_err()
        );
    }

    #[test]
    fn an_activation_refuses_unreadable_or_wrong_family_source_activation_links() {
        let activation =
            ActivationRecord::new(&consumer_context(), ExecutionContinuationId::generate());
        let bytes = activation.to_canonical_bytes();
        let body = CanonicalJson::parse(&bytes).unwrap();
        let origin = body
            .members()
            .unwrap()
            .iter()
            .find(|(name, _)| name == "origin")
            .map(|(_, value)| value)
            .unwrap();
        let edges = origin
            .members()
            .unwrap()
            .iter()
            .find(|(name, _)| name == "edges")
            .map(|(_, value)| value)
            .unwrap();
        let edge = edges.items().unwrap().first().unwrap();

        for source_activation in [
            "not-a-record-id".to_owned(),
            record_id(RecordKind::Capture).to_string(),
        ] {
            let malformed_edge = CanonicalJson::parse(&rewrite_member(
                &edge.to_canonical_bytes(),
                "source_activation",
                Some(CanonicalJson::string(source_activation.clone())),
            ))
            .unwrap();
            let malformed_origin = CanonicalJson::object_of_distinct_members(vec![
                member("edges", CanonicalJson::array([malformed_edge])),
                member("kind", CanonicalJson::string("incoming_edges")),
            ]);
            let malformed = rewrite_member(&bytes, "origin", Some(malformed_origin));

            assert!(matches!(
                ActivationRecord::decode(&malformed),
                Err(RecordDecodeError::UnreadableValue { member, value })
                    if member == "source_activation" && value == source_activation
            ));
        }
    }

    #[test]
    fn activation_codecs_refuse_unknown_origin_selection_and_producer_kinds() {
        let activation = ActivationRecord::new(&one_context(), ExecutionContinuationId::generate());
        let bytes = activation.to_canonical_bytes();

        let unknown_origin = CanonicalJson::object_of_distinct_members(vec![member(
            "kind",
            CanonicalJson::string("future-origin"),
        )]);
        assert!(
            ActivationRecord::decode(&rewrite_member(&bytes, "origin", Some(unknown_origin),))
                .is_err()
        );

        let unknown_selection = CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("entry")),
            member("selected", CanonicalJson::boolean(true)),
            member("selection", CanonicalJson::string("future-selection")),
        ]);
        assert!(
            ActivationRecord::decode(&rewrite_member(&bytes, "origin", Some(unknown_selection),))
                .is_err()
        );

        let valid_edge = ActivationEdgeOrigin::from_recorded(
            Name::new("first").unwrap(),
            ProducerKind::Summon,
            Some(ActivationId::generate()),
            true,
        );
        let edge = super::edge_value(&valid_edge);
        let invalid_edge = CanonicalJson::parse(&rewrite_member(
            &edge.to_canonical_bytes(),
            "producer_kind",
            Some(CanonicalJson::string("future-producer")),
        ))
        .unwrap();
        let unknown_producer = CanonicalJson::object_of_distinct_members(vec![
            member("edges", CanonicalJson::array([invalid_edge])),
            member("kind", CanonicalJson::string("incoming_edges")),
        ]);
        assert!(
            ActivationRecord::decode(&rewrite_member(&bytes, "origin", Some(unknown_producer),))
                .is_err()
        );
    }

    #[test]
    fn gather_edges_round_trip_and_inconsistent_producer_references_are_refused() {
        let mut activation =
            ActivationRecord::new(&consumer_context(), ExecutionContinuationId::generate());
        let gather_edge = ActivationEdgeOrigin::from_recorded(
            Name::new("population").unwrap(),
            ProducerKind::Gather,
            None,
            false,
        );
        activation.origin = ActivationOrigin::IncomingEdges(vec![gather_edge]);
        let decoded = ActivationRecord::decode(&activation.to_canonical_bytes()).unwrap();
        assert_eq!(decoded, activation);

        for invalid_edge in [
            ActivationEdgeOrigin::from_recorded(
                Name::new("population").unwrap(),
                ProducerKind::Gather,
                Some(ActivationId::generate()),
                true,
            ),
            ActivationEdgeOrigin::from_recorded(
                Name::new("first").unwrap(),
                ProducerKind::Summon,
                None,
                false,
            ),
            ActivationEdgeOrigin::from_recorded(
                Name::new("population").unwrap(),
                ProducerKind::Gather,
                None,
                true,
            ),
        ] {
            activation.origin = ActivationOrigin::IncomingEdges(vec![invalid_edge]);
            assert!(ActivationRecord::decode(&activation.to_canonical_bytes()).is_err());
        }
    }

    #[test]
    fn an_admitted_activation_checks_its_continuation_and_decision_families() {
        let decision = RecordId::generate(RecordKind::AdmissionDecision);
        let admitted = |continuation: RecordKind| {
            ActivationRecord::admitted(
                RecordId::generate(RecordKind::Activation),
                RecordId::generate(continuation),
                Name::new("join").unwrap(),
                decision,
                None,
                crate::record_encoding::current_timestamp(),
            )
        };
        assert!(admitted(RecordKind::Activation).is_err());
        let record = admitted(RecordKind::ExecutionContinuation).unwrap();
        assert_eq!(record.origin(), &ActivationOrigin::Admission(decision));
        let text = String::from_utf8(record.to_canonical_bytes()).unwrap();
        let foreign = text.replacen(
            &decision.to_string(),
            &RecordId::generate(RecordKind::RouteDecision).to_string(),
            1,
        );
        assert_ne!(foreign, text);
        assert!(ActivationRecord::decode(foreign.as_bytes()).is_err());
    }
}
