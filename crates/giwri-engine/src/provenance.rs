//! Durable execution-provenance records and their canonical codecs.

use crate::EntrySelectionSource;
use crate::invocation_values::{InvocationValueOrigin, InvocationValues};
use crate::record_encoding::typed_references::{typed_reference, validate_record_kind};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, current_timestamp, decode_timestamp, member,
    optional_timestamp, optional_timestamp_member, parsed, path_member, path_value,
    record_identity, timestamp_value,
};
use giwri_domain::CanonicalJson;
use giwri_domain::{
    ActivationId, ContentDigest, DigestDomain, LogicalPath, ObservationTimestamp, RecordId,
    RecordKind, TreeEntryKind,
};
use giwri_grammar::Name;
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
    StoreErrorKind,
};
use std::collections::BTreeMap;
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
    normalized_ritual: ContentDigest,
    normalized_fault_overlay: Option<ContentDigest>,
    normalized_run_metadata: Option<ContentDigest>,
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
            normalized_ritual,
            normalized_fault_overlay,
            normalized_run_metadata,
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

    /// Normalized authored Ritual identity.
    #[must_use]
    pub const fn normalized_ritual(&self) -> ContentDigest {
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
        members.push(member(
            "normalized_ritual",
            CanonicalJson::string(self.normalized_ritual.to_string()),
        ));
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
            let normalized_ritual =
                reader.digest("normalized_ritual", DigestDomain::NormalizedDefinition)?;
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
                configuration,
                admission_capture,
                admission_tree,
                source,
                started_at,
                executor_profile,
                giwri_version,
                ritual_revision,
            )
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

/// One fill a composed run pins: the Alcove it fills, and its exact text.
///
/// No alias, path or Grimoire is pinned (review 1 I3): those are locators,
/// and renaming one must change no identity. Nothing later resolves a fill
/// through the live `giwri.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedFill {
    alcove: Name,
    definition_text: ContentDigest,
}

impl PinnedFill {
    #[must_use]
    pub const fn new(alcove: Name, definition_text: ContentDigest) -> Self {
        Self {
            alcove,
            definition_text,
        }
    }

    /// The Alcove this text fills.
    #[must_use]
    pub const fn alcove(&self) -> &Name {
        &self.alcove
    }

    /// The fill's exact `DefinitionText` identity.
    #[must_use]
    pub const fn definition_text(&self) -> ContentDigest {
        self.definition_text
    }
}

/// What a composed run pins beside its parent text: every fill text, and the
/// flattened-definition identity they compose to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedComposition {
    flattened_definition: ContentDigest,
    fills: Vec<PinnedFill>,
}

impl PinnedComposition {
    /// A pinned composition, its fills strictly ordered by Alcove.
    ///
    /// # Errors
    ///
    /// Refuses no fill, fills not strictly ordered by Alcove, or a digest in
    /// the wrong domain.
    pub fn new(
        flattened_definition: ContentDigest,
        fills: Vec<PinnedFill>,
    ) -> Result<Self, RecordDecodeError> {
        if flattened_definition.domain() != DigestDomain::NormalizedDefinition {
            return Err(BodyReader::wrong_shape(
                "composition.flattened_definition",
                "a normalized-definition digest",
            ));
        }
        if fills.is_empty()
            || fills
                .windows(2)
                .any(|pair| pair[0].alcove >= pair[1].alcove)
            || fills
                .iter()
                .any(|fill| fill.definition_text.domain() != DigestDomain::DefinitionText)
        {
            return Err(BodyReader::wrong_shape(
                "composition.fills",
                "definition-text fills strictly ordered by Alcove",
            ));
        }
        Ok(Self {
            flattened_definition,
            fills,
        })
    }

    /// The flattened-definition identity: an identity, never a CAS object.
    #[must_use]
    pub const fn flattened_definition(&self) -> ContentDigest {
        self.flattened_definition
    }

    /// The pinned fills, ordered by Alcove.
    #[must_use]
    pub fn fills(&self) -> &[PinnedFill] {
        &self.fills
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member(
                "fills",
                CanonicalJson::array(self.fills.iter().map(|fill| {
                    CanonicalJson::object_of_distinct_members(vec![
                        member("alcove", CanonicalJson::string(fill.alcove.as_str())),
                        member(
                            "definition_text",
                            CanonicalJson::string(fill.definition_text.to_string()),
                        ),
                    ])
                })),
            ),
            member(
                "flattened_definition",
                CanonicalJson::string(self.flattened_definition.to_string()),
            ),
        ])
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        reader.object("composition", |composition| {
            let flattened_definition =
                composition.digest("flattened_definition", DigestDomain::NormalizedDefinition)?;
            let fills = composition
                .array("fills")?
                .iter()
                .map(|value| {
                    BodyReader::item("fills", value, |item| {
                        Ok(PinnedFill {
                            alcove: item.named("alcove", |alcove| Name::new(alcove).ok())?,
                            definition_text: item
                                .digest("definition_text", DigestDomain::DefinitionText)?,
                        })
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Self::new(flattened_definition, fills)
        })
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
    /// Present exactly for a composed run, which is schema 3.
    composition: Option<PinnedComposition>,
}

/// Whether a snapshot states the shared memory default.
///
/// Every snapshot this build writes does. One written before payloads had a
/// `/dev/shm` does not, and must encode back to its own bytes, because those
/// bytes are what its run root names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SharedMemoryDefault {
    Stated,
    Unstated,
}

impl EffectiveConfigurationSnapshot {
    /// Creates the V1 snapshot of effective selection and execution-resource defaults.
    #[must_use]
    pub fn new(entries: &[Name], selection: EntrySelectionSource) -> Self {
        Self::build(entries, selection, None, None, SharedMemoryDefault::Stated)
    }

    /// Build the configuration with exact typed argument references and
    /// their default-versus-provided origins: V2, or V3 when `composition`
    /// pins a composed run's fills. This is the one builder of both, so
    /// admission's rebuild round-trips either.
    #[must_use]
    pub fn with_invocation_values(
        entries: &[Name],
        selection: EntrySelectionSource,
        values: &InvocationValues,
        composition: Option<PinnedComposition>,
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
        Self::build(
            entries,
            selection,
            Some(arguments),
            composition,
            SharedMemoryDefault::Stated,
        )
    }

    fn build(
        entries: &[Name],
        selection: EntrySelectionSource,
        arguments: Option<Vec<EffectiveArgumentReference>>,
        composition: Option<PinnedComposition>,
        shared_memory: SharedMemoryDefault,
    ) -> Self {
        let schema = match (&arguments, &composition) {
            (_, Some(_)) => 3,
            (Some(_), None) => 2,
            (None, None) => 1,
        };
        let mut entries = entries.to_vec();
        entries.sort();
        entries.dedup();
        let entry_values = entries
            .iter()
            .map(|entry| CanonicalJson::string(entry.as_str()));
        let defaults = resource_defaults(shared_memory)
            .into_iter()
            .map(|(name, value)| member(name, CanonicalJson::saturating_integer(i128::from(value))))
            .collect();
        let mut members = vec![
            member("entries", CanonicalJson::array(entry_values)),
            member(
                "resource_defaults",
                CanonicalJson::object_of_distinct_members(defaults),
            ),
            member("schema", CanonicalJson::integer(schema)),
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
        if let Some(composition) = &composition {
            members.push(member("composition", composition.to_canonical_value()));
        }
        let bytes = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        let digest = ContentDigest::compute(DigestDomain::EffectiveConfiguration, &bytes);
        Self {
            digest,
            canonical_bytes: bytes,
            entries,
            selection_source: selection,
            arguments,
            composition,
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
            .ok_or_else(|| BodyReader::wrong_shape("schema", "a V1, V2 or V3 integer schema"))?;
        let expected_schema = match schema {
            1 => 1,
            2 => 2,
            3 => 3,
            other => return Err(RecordDecodeError::UnsupportedSchema(other)),
        };
        let (entries, selection_source, arguments, composition, shared_memory) =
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
                let shared_memory = decode_effective_resource_defaults(reader)?;
                let arguments = if expected_schema >= 2 {
                    Some(decode_effective_arguments(reader)?)
                } else {
                    None
                };
                let composition = if expected_schema == 3 {
                    Some(PinnedComposition::decode(reader)?)
                } else {
                    None
                };
                Ok((
                    entries,
                    selection_source,
                    arguments,
                    composition,
                    shared_memory,
                ))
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
        let snapshot = Self::build(
            &entries,
            selection_source,
            arguments,
            composition,
            shared_memory,
        );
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

    /// The pinned composition of a composed run (schema 3), or `None`.
    #[must_use]
    pub const fn composition(&self) -> Option<&PinnedComposition> {
        self.composition.as_ref()
    }

    /// Every CAS object this configuration keeps reachable: its argument
    /// values and its pinned fill texts. The flattened-definition identity is
    /// not among them: it is an identity, and no object holds it.
    #[must_use]
    pub fn content_references(&self) -> Vec<ContentDigest> {
        self.arguments
            .iter()
            .flatten()
            .map(EffectiveArgumentReference::value)
            .chain(
                self.composition
                    .iter()
                    .flat_map(|composition| &composition.fills)
                    .map(PinnedFill::definition_text),
            )
            .collect()
    }
}

/// The defaults a snapshot pins, encoded and checked from this one table.
fn resource_defaults(shared_memory: SharedMemoryDefault) -> Vec<(&'static str, u64)> {
    let mut defaults = vec![
        ("core_file_bytes", crate::CORE_FILE_BYTES),
        ("scratch_bytes", crate::DEFAULT_SCRATCH_BYTES),
        ("scratch_entries", crate::DEFAULT_SCRATCH_ENTRIES),
        ("stderr_bytes", crate::DEFAULT_CAPTURE_LIMIT),
        ("stdout_bytes", crate::DEFAULT_CAPTURE_LIMIT),
        ("wall_clock_ms", crate::DEFAULT_CEILING.as_secs() * 1_000),
    ];
    if shared_memory == SharedMemoryDefault::Stated {
        defaults.extend([
            ("shared_memory_bytes", crate::DEFAULT_SHARED_MEMORY_BYTES),
            (
                "shared_memory_entries",
                crate::DEFAULT_SHARED_MEMORY_ENTRIES,
            ),
        ]);
    }
    defaults
}

/// Checks every stated default against this build's, and says whether the
/// shared memory one is among them. Stating only half of it is refused by the
/// canonical comparison that follows.
fn decode_effective_resource_defaults(
    reader: &BodyReader<'_>,
) -> Result<SharedMemoryDefault, RecordDecodeError> {
    reader.object("resource_defaults", |defaults| {
        let shared_memory = if defaults.optional_member("shared_memory_bytes").is_some() {
            SharedMemoryDefault::Stated
        } else {
            SharedMemoryDefault::Unstated
        };
        for (name, expected) in resource_defaults(shared_memory) {
            let actual = defaults.integral(name)?;
            if u64::try_from(actual) != Ok(expected) {
                return Err(RecordDecodeError::UnreadableValue {
                    member: format!("resource_defaults.{name}"),
                    value: actual.to_string(),
                });
            }
        }
        Ok(shared_memory)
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
    fills: &BTreeMap<Name, &str>,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let reconstructed = EffectiveConfigurationSnapshot::with_invocation_values(
        effective_configuration.entries(),
        effective_configuration.selection_source(),
        values,
        effective_configuration.composition().cloned(),
    );
    if reconstructed != *effective_configuration
        || !composes(source_text, effective_configuration.composition(), fills)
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
    for text in fills.values() {
        content.preserve(DigestDomain::DefinitionText, text.as_bytes())?;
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

/// Whether `fills` are exactly the texts `composition` pins, and compose with
/// `root` to its flattened-definition identity. A plain configuration pins no
/// fill. Recomposing here means a wrong composition can never be admitted
/// and then fail to load.
fn composes(
    root: &[u8],
    composition: Option<&PinnedComposition>,
    fills: &BTreeMap<Name, &str>,
) -> bool {
    let Some(composition) = composition else {
        return fills.is_empty();
    };
    let pinned = composition
        .fills()
        .iter()
        .map(|fill| (fill.alcove(), fill.definition_text()));
    let given = fills.iter().map(|(alcove, text)| {
        (
            alcove,
            ContentDigest::compute(DigestDomain::DefinitionText, text.as_bytes()),
        )
    });
    pinned.eq(given)
        && std::str::from_utf8(root).is_ok_and(|root| {
            giwri_ritual::Composition::compose(root, fills).is_ok_and(|composed| {
                composed.flattened_definition() == composition.flattened_definition()
            })
        })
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

/// One admitted Summon and the `AdmissionDecision` that admitted it.
///
/// The decision, not a producer, is why an Activation exists: it is admitted
/// in the same registry transaction as the decision it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationRecord {
    id: RecordId,
    continuation: RecordId,
    summon: Name,
    decision: RecordId,
    loop_visit: Option<RecordId>,
    observed_at: ObservationTimestamp,
}

impl ActivationRecord {
    /// The digest domain for this `ActivationRecord`'s canonical bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::Activation;

    /// The Activation an `AdmissionDecision` admits.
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
        validate_record_kind(decision, RecordKind::AdmissionDecision, "decision")?;
        if let Some(visit) = loop_visit {
            validate_record_kind(visit, RecordKind::LoopVisit, "loop_visit")?;
        }
        Ok(Self {
            id,
            continuation,
            summon,
            decision,
            loop_visit,
            observed_at,
        })
    }

    /// This Activation's typed record identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// This Activation's typed identity.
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

    /// The `AdmissionDecision` that admitted this Activation.
    #[must_use]
    pub const fn decision(&self) -> RecordId {
        self.decision
    }

    /// The bounded-cycle visit that scopes this Activation, if any.
    #[must_use]
    pub const fn loop_visit(&self) -> Option<RecordId> {
        self.loop_visit
    }

    /// When this Activation fact was observed.
    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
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
            member("decision", CanonicalJson::string(self.decision.to_string())),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("observed_at", timestamp_value(self.observed_at)),
            member("summon", CanonicalJson::string(self.summon.as_str())),
        ];
        if let Some(visit) = self.loop_visit {
            members.push(member("visit", CanonicalJson::string(visit.to_string())));
        }
        body(members)
    }

    /// Reads a canonical body, refusing missing, unknown, ill-typed, or
    /// cross-family references.
    ///
    /// # Errors
    ///
    /// Returns an error when the body is not canonical or its continuation,
    /// summon, or decision is invalid.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        BodyReader::of_record(&value, |reader| {
            let id = record_identity(reader, RecordKind::Activation)?;
            let observed_at = reader.object("observed_at", decode_timestamp)?;
            let continuation =
                typed_reference(reader, "continuation", RecordKind::ExecutionContinuation)?;
            let summon = reader.named("summon", |value| value.parse::<Name>().ok())?;
            let decision = typed_reference(reader, "decision", RecordKind::AdmissionDecision)?;
            let loop_visit = reader
                .optional_text("visit")?
                .map(|value| parse_reference(value, "visit", RecordKind::LoopVisit))
                .transpose()?;
            Ok(Self {
                id,
                continuation,
                summon,
                decision,
                loop_visit,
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
            | RecordKind::ExpansionInstance
            | RecordKind::MappedOccurrence
            | RecordKind::GatherResolution
            | RecordKind::RuntimeResolution
            | RecordKind::RuntimeResolutionResult
            | RecordKind::ReuseDecision
            | RecordKind::Waking
            | RecordKind::WakingResult
            | RecordKind::ActivationResolution
            | RecordKind::LoopVisit
            | RecordKind::TerminalDisposition
            | RecordKind::Capture
            | RecordKind::PublishAttempt
            | RecordKind::BoundaryFailure
            | RecordKind::StdioFragment
    )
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

#[cfg(test)]
pub(crate) mod composition_tests;

#[cfg(test)]
mod tests {
    use super::{
        ActivationRecord, EffectiveConfigurationSnapshot, ExecutionContinuationRecord,
        GraphInstanceRecord, GraphInstanceSource, RecordDecodeError,
    };
    use crate::record_encoding::member;
    use crate::{EntrySelectionSource, InvocationValueOrigin};
    use giwri_domain::{
        CanonicalJson, ClockQuality, ContentDigest, DigestDomain, LogicalPath,
        ObservationTimestamp, RecordId, RecordKind, TreeEntryKind,
    };
    use giwri_grammar::Name;
    use giwri_store::{
        AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry, RecordRegistry,
        StoreErrorKind,
    };
    use std::path::PathBuf;

    #[derive(Debug)]
    struct RefusePreserve {
        remaining: std::sync::atomic::AtomicUsize,
    }

    impl giwri_store::DurabilityObserver for RefusePreserve {
        fn reach(&self, point: giwri_store::FailPoint) -> giwri_store::Continue {
            if point == giwri_store::FailPoint::BeforeAcknowledgement
                && self
                    .remaining
                    .fetch_sub(1, std::sync::atomic::Ordering::SeqCst)
                    == 0
            {
                giwri_store::Continue::Abort
            } else {
                giwri_store::Continue::Proceed
            }
        }
    }

    #[derive(Debug)]
    struct RefuseAdmission {
        point: giwri_store::RegistryFailPoint,
        remaining: std::sync::atomic::AtomicUsize,
    }

    impl giwri_store::DurabilityObserver for RefuseAdmission {
        fn reach_registry(&self, point: giwri_store::RegistryFailPoint) -> giwri_store::Continue {
            if point == self.point
                && self
                    .remaining
                    .fetch_sub(1, std::sync::atomic::Ordering::SeqCst)
                    == 0
            {
                giwri_store::Continue::Abort
            } else {
                giwri_store::Continue::Proceed
            }
        }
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

    /// A typed root and everything its admission names: one declared argument,
    /// its resolved values, and the invocation fact that records them.
    struct TypedRoot {
        declarations: std::collections::BTreeMap<Name, crate::ArgumentDeclaration>,
        values: crate::InvocationValues,
        configuration: EffectiveConfigurationSnapshot,
        instance: GraphInstanceRecord,
        root: ExecutionContinuationRecord,
        invocation: crate::InvocationValuesRecord,
    }

    impl TypedRoot {
        fn new() -> Self {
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
                None,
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
            Self {
                declarations,
                values,
                configuration,
                instance,
                root,
                invocation,
            }
        }

        /// Whether the root was admitted with `values` as its invocation.
        fn admits(
            &self,
            content: &ContentStore<AssumedDurable<MemoryObjectStore>>,
            registry: &MemoryRecordRegistry,
            values: &crate::InvocationValues,
        ) -> bool {
            super::admit_execution_root_with_invocation(
                content,
                registry,
                &self.instance,
                &self.root,
                b"provenance fixture",
                &self.configuration,
                values,
                &self.invocation,
                &std::collections::BTreeMap::new(),
            )
            .is_ok()
        }
    }

    #[test]
    fn typed_root_requires_and_admits_matching_invocation_fact() {
        let typed = TypedRoot::new();
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();

        assert!(
            super::admit_execution_root(
                &content,
                &registry,
                &typed.instance,
                &typed.root,
                b"provenance fixture",
                &typed.configuration,
            )
            .is_err()
        );
        assert!(registry.is_empty());

        let mismatched_values = crate::InvocationValues::resolve(
            &typed.declarations,
            &std::collections::BTreeMap::from([(
                Name::new("tier").unwrap(),
                CanonicalJson::string("high"),
            )]),
        )
        .unwrap();
        assert!(!typed.admits(&content, &registry, &mismatched_values));
        assert!(registry.is_empty());

        assert!(typed.admits(&content, &registry, &typed.values));
        assert_eq!(registry.len(), 3);
        let admitted = registry
            .enumerate(Some(RecordKind::InvocationValues))
            .unwrap();
        assert_eq!(admitted.len(), 1);
        assert_eq!(admitted[0].id(), typed.invocation.id());
    }

    /// Every preserve is a distinct admission boundary. In particular, an
    /// `InvocationValues` body that cannot be retained must never leave a
    /// root or continuation admitted without it.
    #[test]
    fn typed_root_is_not_admitted_when_a_body_cannot_be_preserved() {
        let typed = TypedRoot::new();
        for boundary in 0..6 {
            let observer = std::sync::Arc::new(RefusePreserve {
                remaining: std::sync::atomic::AtomicUsize::new(boundary),
            });
            let content = ContentStore::observed_by(
                AssumedDurable::new(MemoryObjectStore::new()),
                giwri_store::DurabilityObservation::by(observer),
            );
            let registry = MemoryRecordRegistry::new();
            assert!(
                !typed.admits(&content, &registry, &typed.values),
                "preserve boundary {boundary} must be reached"
            );
            assert!(
                registry.is_empty(),
                "boundary {boundary} admitted a partial root"
            );
        }
    }

    #[test]
    fn typed_root_admission_is_atomic_at_every_registry_boundary() {
        let typed = TypedRoot::new();
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        for (point, skip) in [
            (giwri_store::RegistryFailPoint::BeforeTransaction, 0),
            (giwri_store::RegistryFailPoint::MidTransaction, 0),
            (giwri_store::RegistryFailPoint::MidTransaction, 1),
            (giwri_store::RegistryFailPoint::MidTransaction, 2),
            (giwri_store::RegistryFailPoint::BeforeFinalizationBarrier, 0),
        ] {
            let observer = std::sync::Arc::new(RefuseAdmission {
                point,
                remaining: std::sync::atomic::AtomicUsize::new(skip),
            });
            let registry =
                MemoryRecordRegistry::observed_by(giwri_store::DurabilityObservation::by(observer));
            assert!(
                !typed.admits(&content, &registry, &typed.values),
                "registry boundary {point:?}, skip {skip}"
            );
            assert!(registry.is_empty(), "the admission must remain atomic");
        }
    }

    #[derive(Clone)]
    struct GraphInstanceFields {
        id: RecordId,
        definition_text: ContentDigest,
        normalized_ritual: ContentDigest,
        normalized_fault_overlay: Option<ContentDigest>,
        normalized_run_metadata: Option<ContentDigest>,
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
        let malformed_revision = rewrite_member(
            &associated.to_canonical_bytes(),
            "ritual_revision",
            Some(CanonicalJson::string(
                record_id(RecordKind::Grimoire).to_string(),
            )),
        );
        assert!(
            GraphInstanceRecord::decode(&malformed_revision).is_err(),
            "an optional Ritual revision reference must retain its family"
        );
        assert_eq!(
            associated.definition_text(),
            digest(DigestDomain::DefinitionText)
        );
        assert_eq!(
            associated.normalized_ritual(),
            digest(DigestDomain::NormalizedDefinition)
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
    fn graph_instance_decoder_rejects_each_malformed_required_field() {
        let record = graph_instance(GraphInstanceSource::ExternalLocalPath(PathBuf::from(
            "/fixture/ritual.toml",
        )));
        let bytes = record.to_canonical_bytes();
        let malformed = [
            (
                "id",
                CanonicalJson::string(record_id(RecordKind::Capture).to_string()),
            ),
            (
                "definition_text",
                CanonicalJson::string(digest(DigestDomain::Tree).to_string()),
            ),
            (
                "normalized_ritual",
                CanonicalJson::string(digest(DigestDomain::Tree).to_string()),
            ),
            (
                "normalized_fault_overlay",
                CanonicalJson::string(digest(DigestDomain::Tree).to_string()),
            ),
            (
                "normalized_run_metadata",
                CanonicalJson::string(digest(DigestDomain::Tree).to_string()),
            ),
            (
                "effective_configuration",
                CanonicalJson::string(digest(DigestDomain::Tree).to_string()),
            ),
            (
                "admission_capture",
                CanonicalJson::string(record_id(RecordKind::Waking).to_string()),
            ),
            (
                "admission_tree",
                CanonicalJson::string(digest(DigestDomain::DefinitionText).to_string()),
            ),
            ("source", CanonicalJson::integer(1)),
            ("started_at", CanonicalJson::integer(1)),
            ("executor_profile", CanonicalJson::integer(1)),
            ("giwri_version", CanonicalJson::integer(1)),
            (
                "ritual_revision",
                CanonicalJson::string(record_id(RecordKind::Grimoire).to_string()),
            ),
        ];

        for (member, value) in malformed {
            assert!(
                GraphInstanceRecord::decode(&rewrite_member(&bytes, member, Some(value))).is_err(),
                "the GraphInstance decoder accepted malformed {member}"
            );
        }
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
            ("core_file_bytes", 0),
            ("scratch_bytes", 1_i64 << 30),
            ("scratch_entries", 65_536),
            ("shared_memory_bytes", 64 << 20),
            ("shared_memory_entries", 4_096),
            ("stderr_bytes", 64 << 20),
            ("stdout_bytes", 64 << 20),
            ("wall_clock_ms", 3_600_000),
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
                Some(CanonicalJson::integer(4)),
            )),
            Err(RecordDecodeError::UnsupportedSchema(4))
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

    /// A run admitted before payloads had a `/dev/shm` pinned no default for
    /// it. Its snapshot keeps its own bytes and identity, so the run resumes;
    /// stating half of the default, or another one, is refused.
    #[test]
    fn a_snapshot_from_before_shared_memory_still_reads_as_itself() {
        let entry = Name::new("only").unwrap();
        let current = EffectiveConfigurationSnapshot::new(
            std::slice::from_ref(&entry),
            EntrySelectionSource::AutomaticSoleEntry,
        );
        let without = |bytes: &[u8], name: &str| {
            rewrite_nested_member(bytes, "resource_defaults", name, None)
        };
        let half = without(current.canonical_bytes(), "shared_memory_bytes");
        let older = without(&half, "shared_memory_entries");
        let decoded = EffectiveConfigurationSnapshot::decode(&older).unwrap();
        assert_eq!(decoded.canonical_bytes(), older);
        assert_ne!(decoded.digest(), current.digest());
        assert_eq!(decoded.entries(), current.entries());

        for broken in [
            half,
            without(current.canonical_bytes(), "shared_memory_entries"),
            rewrite_nested_member(
                current.canonical_bytes(),
                "resource_defaults",
                "shared_memory_bytes",
                Some(CanonicalJson::integer(1)),
            ),
        ] {
            assert!(EffectiveConfigurationSnapshot::decode(&broken).is_err());
        }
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
            None,
        );
        let v2_provided = EffectiveConfigurationSnapshot::with_invocation_values(
            std::slice::from_ref(&entry),
            EntrySelectionSource::AutomaticSoleEntry,
            &provided,
            None,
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
    fn continuation_decoder_rejects_malformed_parent_frontier_and_timestamp() {
        let child = ExecutionContinuationRecord::child(
            record_id(RecordKind::ExecutionContinuation),
            record_id(RecordKind::GraphInstance),
            record_id(RecordKind::ExecutionContinuation),
            vec![record_id(RecordKind::Activation)],
        )
        .unwrap();
        let bytes = child.to_canonical_bytes();
        for (field, invalid) in [
            ("parent", CanonicalJson::integer(3)),
            (
                "parent",
                CanonicalJson::string(record_id(RecordKind::Activation).to_string()),
            ),
            ("frontier", CanonicalJson::integer(3)),
            (
                "frontier",
                CanonicalJson::array([CanonicalJson::boolean(true)]),
            ),
            ("observed_at", CanonicalJson::integer(3)),
        ] {
            assert!(
                ExecutionContinuationRecord::decode(&rewrite_member(&bytes, field, Some(invalid)))
                    .is_err(),
                "{field}"
            );
        }
        for (id, graph, parent) in [
            (
                record_id(RecordKind::Activation),
                record_id(RecordKind::GraphInstance),
                record_id(RecordKind::ExecutionContinuation),
            ),
            (
                record_id(RecordKind::ExecutionContinuation),
                record_id(RecordKind::Activation),
                record_id(RecordKind::ExecutionContinuation),
            ),
            (
                record_id(RecordKind::ExecutionContinuation),
                record_id(RecordKind::GraphInstance),
                record_id(RecordKind::Activation),
            ),
        ] {
            assert!(ExecutionContinuationRecord::child(id, graph, parent, vec![]).is_err());
        }
        assert!(
            ExecutionContinuationRecord::child(
                record_id(RecordKind::ExecutionContinuation),
                record_id(RecordKind::GraphInstance),
                record_id(RecordKind::ExecutionContinuation),
                vec![record_id(RecordKind::GraphInstance)],
            )
            .is_err()
        );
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
    fn source_path_spelling_keeps_the_canonical_local_path_text() {
        assert_eq!(
            super::source_path_spelling(std::path::Path::new("/tmp/ritual.toml")),
            "/tmp/ritual.toml"
        );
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
        assert_eq!(record.decision(), decision);
        assert_eq!(record.summon().as_str(), "join");
        assert_eq!(record.loop_visit(), None);
        assert_eq!(
            ActivationRecord::decode(&record.to_canonical_bytes()),
            Ok(record.clone())
        );
        assert!(
            ActivationRecord::admitted(
                RecordId::generate(RecordKind::Activation),
                RecordId::generate(RecordKind::ExecutionContinuation),
                Name::new("join").unwrap(),
                RecordId::generate(RecordKind::Capture),
                None,
                crate::record_encoding::current_timestamp(),
            )
            .is_err()
        );
        let visit = RecordId::generate(RecordKind::LoopVisit);
        let scoped = ActivationRecord::admitted(
            RecordId::generate(RecordKind::Activation),
            RecordId::generate(RecordKind::ExecutionContinuation),
            Name::new("join").unwrap(),
            decision,
            Some(visit),
            crate::record_encoding::current_timestamp(),
        )
        .unwrap();
        assert_eq!(scoped.loop_visit(), Some(visit));
        assert_eq!(
            ActivationRecord::decode(&scoped.to_canonical_bytes()),
            Ok(scoped)
        );
        assert!(
            ActivationRecord::admitted(
                RecordId::generate(RecordKind::Activation),
                RecordId::generate(RecordKind::ExecutionContinuation),
                Name::new("join").unwrap(),
                decision,
                Some(RecordId::generate(RecordKind::Capture)),
                crate::record_encoding::current_timestamp(),
            )
            .is_err()
        );
        let text = String::from_utf8(record.to_canonical_bytes()).unwrap();
        let foreign = text.replacen(
            &decision.to_string(),
            &RecordId::generate(RecordKind::Capture).to_string(),
            1,
        );
        assert_ne!(foreign, text);
        assert!(ActivationRecord::decode(foreign.as_bytes()).is_err());
        assert_eq!(
            ActivationRecord::decode(&rewrite_member(
                &record.to_canonical_bytes(),
                "visit",
                Some(CanonicalJson::string("not-an-id")),
            )),
            Err(RecordDecodeError::UnreadableValue {
                member: "visit".to_owned(),
                value: "not-an-id".to_owned(),
            })
        );
    }

    #[test]
    fn activation_decoder_rejects_malformed_required_fields() {
        let record = ActivationRecord::admitted(
            record_id(RecordKind::Activation),
            record_id(RecordKind::ExecutionContinuation),
            Name::new("build").unwrap(),
            record_id(RecordKind::AdmissionDecision),
            None,
            crate::record_encoding::current_timestamp(),
        )
        .unwrap();
        let bytes = record.to_canonical_bytes();
        for (field, invalid) in [
            (
                "id",
                CanonicalJson::string(record_id(RecordKind::Capture).to_string()),
            ),
            ("observed_at", CanonicalJson::integer(1)),
            (
                "continuation",
                CanonicalJson::string(record_id(RecordKind::Capture).to_string()),
            ),
            ("summon", CanonicalJson::string("invalid name")),
            ("visit", CanonicalJson::integer(1)),
        ] {
            assert!(
                ActivationRecord::decode(&rewrite_member(&bytes, field, Some(invalid))).is_err(),
                "{field}"
            );
        }
        assert!(
            ActivationRecord::admitted(
                record_id(RecordKind::Capture),
                record_id(RecordKind::ExecutionContinuation),
                Name::new("build").unwrap(),
                record_id(RecordKind::AdmissionDecision),
                None,
                crate::record_encoding::current_timestamp(),
            )
            .is_err()
        );
    }

    #[test]
    fn an_effective_configuration_names_only_a_known_selection_source() {
        let snapshot = EffectiveConfigurationSnapshot::new(
            &[Name::new("only").unwrap()],
            EntrySelectionSource::Explicit,
        );
        assert_eq!(
            EffectiveConfigurationSnapshot::decode(snapshot.canonical_bytes())
                .unwrap()
                .canonical_bytes(),
            snapshot.canonical_bytes()
        );
        assert!(
            EffectiveConfigurationSnapshot::decode(&rewrite_member(
                snapshot.canonical_bytes(),
                "selection_source",
                Some(CanonicalJson::string("guessed")),
            ))
            .is_err()
        );
        assert!(
            EffectiveConfigurationSnapshot::decode(&rewrite_member(
                snapshot.canonical_bytes(),
                "entries",
                Some(CanonicalJson::array([CanonicalJson::integer(1)])),
            ))
            .is_err()
        );
    }
}
