//! Preparation of typed, immutable source values for one command Waking.
//!
//! This module is the engine-side seam between typed declarations and the
//! existing execution view and effective environment.
//! It accepts only caller-supplied values whose source and authoritative
//! record identity have already been verified. It has no ambient-state or
//! producer lookup path.

use crate::semantic_delivery::{
    SemanticDeliveryEncodingError, canonical_json_file_bytes, encode_process_environment_value,
};
use crate::view_assembly::{BoundScope, MaterializationSource};
use giwri_domain::{CanonicalJson, ContentDigest, DigestDomain, RecordId, RecordKind};
use giwri_grammar::{
    BindingKind, EnvironmentVariableName, InputDelivery, InputValueSource, JsonShape,
    JsonShapeViolation, TypedInput, ValueSource, ViewPath, containment,
};
use giwri_store::{ContentStore, PhysicalObjectStore, StoreError};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The kind of an already verified immutable typed source value.
#[derive(Debug, Clone, PartialEq)]
pub enum VerifiedTypedValueKind {
    /// Canonical JSON, together with the pinned source shape it was checked
    /// against.
    Json {
        value: CanonicalJson,
        shape: JsonShape,
    },
    /// Canonical JSON without a declared shape; file delivery only.
    OpaqueJson(CanonicalJson),
    /// Canonical JSON array whose identity remains in the collection domain.
    Collection(CanonicalJson),
    /// Immutable regular file content.
    File(ContentDigest),
    /// Immutable complete tree content.
    Tree(ContentDigest),
}

/// One typed source value tied to the fact that made it authoritative.
///
/// Construction checks the source/provenance family. JSON construction also
/// checks its pinned shape, so callers cannot smuggle an unchecked semantic
/// value into the preparation path.
#[derive(Debug, Clone, PartialEq)]
pub struct VerifiedTypedValue {
    source: ValueSource,
    provenance: RecordId,
    kind: VerifiedTypedValueKind,
}

impl VerifiedTypedValue {
    /// A source whose JSON value has already been decoded canonically.
    ///
    /// # Errors
    ///
    /// Refuses a provenance record of the wrong family or a value outside the
    /// source's pinned JSON shape.
    pub fn json(
        source: ValueSource,
        provenance: RecordId,
        value: CanonicalJson,
        shape: JsonShape,
    ) -> Result<Self, TypedInputDeliveryError> {
        check_provenance(&source, provenance)?;
        shape
            .validate(&value)
            .map_err(TypedInputDeliveryError::ShapeViolation)?;
        Ok(Self {
            source,
            provenance,
            kind: VerifiedTypedValueKind::Json { value, shape },
        })
    }

    /// An opaque semantic JSON value, admissible for file materialization.
    ///
    /// # Errors
    ///
    /// Refuses a provenance record outside the source's authoritative family.
    pub fn opaque_json(
        source: ValueSource,
        provenance: RecordId,
        value: CanonicalJson,
    ) -> Result<Self, TypedInputDeliveryError> {
        check_provenance(&source, provenance)?;
        Ok(Self {
            source,
            provenance,
            kind: VerifiedTypedValueKind::OpaqueJson(value),
        })
    }

    /// A collection value retained under the collection semantic domain.
    ///
    /// # Errors
    ///
    /// Refuses a provenance record outside the source's authoritative family
    /// or a JSON value that is not an array.
    pub fn collection(
        source: ValueSource,
        provenance: RecordId,
        value: CanonicalJson,
    ) -> Result<Self, TypedInputDeliveryError> {
        check_provenance(&source, provenance)?;
        if value.items().is_none() {
            return Err(TypedInputDeliveryError::IncompatibleValueKind {
                source,
                expected: "a JSON array collection value",
            });
        }
        Ok(Self {
            source,
            provenance,
            kind: VerifiedTypedValueKind::Collection(value),
        })
    }

    /// An already verified immutable file source.
    ///
    /// # Errors
    ///
    /// Refuses a digest outside the file-content domain or a provenance record
    /// of the wrong family.
    pub fn file(
        source: ValueSource,
        provenance: RecordId,
        content: ContentDigest,
    ) -> Result<Self, TypedInputDeliveryError> {
        check_provenance(&source, provenance)?;
        if content.domain() != DigestDomain::FileContent {
            return Err(TypedInputDeliveryError::IncompatibleValueKind {
                source,
                expected: "file content",
            });
        }
        Ok(Self {
            source,
            provenance,
            kind: VerifiedTypedValueKind::File(content),
        })
    }

    /// An already verified immutable tree source.
    ///
    /// # Errors
    ///
    /// Refuses a digest outside the tree domain or a provenance record of the
    /// wrong family.
    pub fn tree(
        source: ValueSource,
        provenance: RecordId,
        content: ContentDigest,
    ) -> Result<Self, TypedInputDeliveryError> {
        check_provenance(&source, provenance)?;
        if content.domain() != DigestDomain::Tree {
            return Err(TypedInputDeliveryError::IncompatibleValueKind {
                source,
                expected: "tree content",
            });
        }
        Ok(Self {
            source,
            provenance,
            kind: VerifiedTypedValueKind::Tree(content),
        })
    }

    /// The typed source this value answers.
    #[must_use]
    pub const fn source(&self) -> &ValueSource {
        &self.source
    }

    /// The record that made this value authoritative.
    #[must_use]
    pub const fn provenance(&self) -> RecordId {
        self.provenance
    }

    /// The immutable value kind and content.
    #[must_use]
    pub const fn kind(&self) -> &VerifiedTypedValueKind {
        &self.kind
    }
}

/// How a prepared immutable input is presented to the payload.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum TypedDeliveryTarget {
    /// Materialized at this view path.
    View(ViewPath),
    /// Encoded into this environment variable.
    Environment(EnvironmentVariableName),
}

/// Exact source identity and delivery encoding retained by the preparation
/// result for resolved-input/reuse-record integration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedDeliveryProvenance {
    source: ValueSource,
    record: RecordId,
    semantic_content: ContentDigest,
    target: TypedDeliveryTarget,
    encoding: TypedDeliveryEncoding,
}

impl TypedDeliveryProvenance {
    #[must_use]
    pub const fn source(&self) -> &ValueSource {
        &self.source
    }

    #[must_use]
    pub const fn record(&self) -> RecordId {
        self.record
    }

    #[must_use]
    pub const fn semantic_content(&self) -> ContentDigest {
        self.semantic_content
    }

    #[must_use]
    pub const fn target(&self) -> &TypedDeliveryTarget {
        &self.target
    }

    #[must_use]
    pub const fn encoding(&self) -> TypedDeliveryEncoding {
        self.encoding
    }

    fn reuse_descriptor_members(&self) -> Vec<(String, CanonicalJson)> {
        let (target_kind, target) = match &self.target {
            TypedDeliveryTarget::View(path) => ("view", path.as_node()),
            TypedDeliveryTarget::Environment(name) => ("environment", name.as_str()),
        };
        vec![
            (
                "encoding".to_owned(),
                CanonicalJson::string(self.encoding.keyword()),
            ),
            (
                "semantic_content".to_owned(),
                CanonicalJson::string(self.semantic_content.to_string()),
            ),
            (
                "source".to_owned(),
                CanonicalJson::string(self.source.to_string()),
            ),
            ("target".to_owned(), CanonicalJson::string(target)),
            ("target_kind".to_owned(), CanonicalJson::string(target_kind)),
        ]
    }

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = self.reuse_descriptor_members();
        members.push((
            "provenance".to_owned(),
            CanonicalJson::string(self.record.to_string()),
        ));
        CanonicalJson::object_of_distinct_members(members)
    }

    /// Canonical durable descriptor bytes, for comparison with a pinned
    /// authored delivery contract during replay.
    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        self.to_canonical_value().to_canonical_bytes()
    }

    /// The reuse contract observes semantic source selection, immutable value
    /// content, destination, and encoding — never the UUID of the historical
    /// `InvocationValues` observation that happened to name the same value.
    pub(crate) fn to_reuse_key_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(self.reuse_descriptor_members())
    }

    pub(crate) fn decode(
        value: &CanonicalJson,
    ) -> Result<Self, crate::record_encoding::RecordDecodeError> {
        use crate::record_encoding::{BodyReader, RecordDecodeError};

        BodyReader::item("typed_inputs", value, |reader| {
            let spelling: String = reader.named("source", |text| Some(text.to_owned()))?;
            let record: RecordId = reader.named("provenance", |text| text.parse().ok())?;
            let source = recorded_source(&spelling, record).ok_or_else(|| {
                RecordDecodeError::UnexpectedShape {
                    member: "source".to_owned(),
                    expected: "a two-component value source",
                }
            })?;
            check_provenance(&source, record).map_err(|_| RecordDecodeError::UnexpectedShape {
                member: "provenance".to_owned(),
                expected: "an InvocationValues record for an invocation source",
            })?;
            let semantic_content: ContentDigest =
                reader.named("semantic_content", |text| text.parse().ok())?;
            let encoding = reader.named("encoding", TypedDeliveryEncoding::of_keyword)?;
            let target_kind = reader.named("target_kind", |text| Some(text.to_owned()))?;
            let target_text = reader.named("target", |text| Some(text.to_owned()))?;
            let target = match target_kind.as_str() {
                "view" => TypedDeliveryTarget::View(ViewPath::new(&target_text).map_err(|_| {
                    RecordDecodeError::UnexpectedShape {
                        member: "target".to_owned(),
                        expected: "a canonical view path",
                    }
                })?),
                "environment" => TypedDeliveryTarget::Environment(
                    EnvironmentVariableName::new(&target_text).map_err(|_| {
                        RecordDecodeError::UnexpectedShape {
                            member: "target".to_owned(),
                            expected: "a valid environment variable name",
                        }
                    })?,
                ),
                _ => {
                    return Err(RecordDecodeError::UnexpectedShape {
                        member: "target_kind".to_owned(),
                        expected: "view or environment",
                    });
                }
            };
            let expected_domain = match encoding {
                TypedDeliveryEncoding::CanonicalJsonFile
                | TypedDeliveryEncoding::JsonEnvironmentUtf8 => DigestDomain::JsonValue,
                TypedDeliveryEncoding::CollectionJsonFile => DigestDomain::CollectionValue,
                TypedDeliveryEncoding::FileContent => DigestDomain::FileContent,
                TypedDeliveryEncoding::TreeContent => DigestDomain::Tree,
            };
            let valid_target_encoding = matches!(
                (&target, encoding),
                (
                    TypedDeliveryTarget::View(_),
                    TypedDeliveryEncoding::CanonicalJsonFile
                        | TypedDeliveryEncoding::CollectionJsonFile
                        | TypedDeliveryEncoding::FileContent
                        | TypedDeliveryEncoding::TreeContent
                ) | (
                    TypedDeliveryTarget::Environment(_),
                    TypedDeliveryEncoding::JsonEnvironmentUtf8
                )
            );
            if !valid_target_encoding || semantic_content.domain() != expected_domain {
                return Err(RecordDecodeError::UnexpectedShape {
                    member: "encoding".to_owned(),
                    expected: "an encoding compatible with its target and semantic content domain",
                });
            }
            Ok(Self {
                source,
                record,
                semantic_content,
                target,
                encoding,
            })
        })
    }
}

/// Closed byte/text encoding used for one prepared typed value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypedDeliveryEncoding {
    /// Canonical JSON bytes staged as file content.
    CanonicalJsonFile,
    /// Canonical JSON array bytes from an immutable collection value.
    CollectionJsonFile,
    /// Immutable file content bytes.
    FileContent,
    /// A complete immutable tree.
    TreeContent,
    /// A scalar JSON value encoded as UTF-8 environment text.
    JsonEnvironmentUtf8,
}

impl TypedDeliveryEncoding {
    pub(crate) const fn keyword(self) -> &'static str {
        match self {
            Self::CanonicalJsonFile => "canonical_json_file",
            Self::CollectionJsonFile => "collection_json_file",
            Self::FileContent => "file_content",
            Self::TreeContent => "tree_content",
            Self::JsonEnvironmentUtf8 => "json_environment_utf8",
        }
    }

    pub(crate) fn of_keyword(value: &str) -> Option<Self> {
        Some(match value {
            "canonical_json_file" => Self::CanonicalJsonFile,
            "collection_json_file" => Self::CollectionJsonFile,
            "file_content" => Self::FileContent,
            "tree_content" => Self::TreeContent,
            "json_environment_utf8" => Self::JsonEnvironmentUtf8,
            _ => return None,
        })
    }
}

/// The complete prepared additions for one command's typed input contract.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PreparedTypedInputs {
    view_scopes: Vec<BoundScope>,
    environment: BTreeMap<String, String>,
    provenance: Vec<TypedDeliveryProvenance>,
}

impl PreparedTypedInputs {
    /// Immutable input scopes to append to the Activation's view declaration.
    #[must_use]
    pub fn view_scopes(&self) -> &[BoundScope] {
        &self.view_scopes
    }

    /// Semantic environment additions. These never overwrite the supplied
    /// Runtime/provider/secret environment.
    #[must_use]
    pub const fn environment(&self) -> &BTreeMap<String, String> {
        &self.environment
    }

    /// Source refs and exact encodings for durable resolved-input/reuse
    /// integration.
    #[must_use]
    pub fn provenance(&self) -> &[TypedDeliveryProvenance] {
        &self.provenance
    }

    /// Add another preparation's deliveries to this one.
    ///
    /// A consumer-declared Summon prepares each typed input on its own,
    /// because one source (`visit.number` of two loops, or two field
    /// projections of one slot) may legitimately supply two different
    /// values there. Validation has already refused colliding targets and
    /// environment names, so the union is exact: nothing is overwritten.
    ///
    /// Validation refuses two typed inputs naming one environment variable,
    /// so the union cannot drop a value.
    pub fn absorb(&mut self, other: Self) {
        self.view_scopes.extend(other.view_scopes);
        self.environment.extend(other.environment);
        self.provenance.extend(other.provenance);
    }
}

/// Rebuilds the invocation-source delivery portion of a resolved input set.
/// The descriptor carries the `InvocationValues` identity and JSON digest; the
/// bytes are always read back from immutable storage.
///
/// # Errors
///
/// Refuses malformed/noncanonical JSON, unsupported delivery combinations,
/// or unavailable immutable content.
pub fn materialize_recorded_typed_inputs<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    deliveries: &[TypedDeliveryProvenance],
) -> Result<PreparedTypedInputs, TypedInputDeliveryError> {
    let mut prepared = PreparedTypedInputs::default();
    for delivery in deliveries {
        check_provenance(&delivery.source, delivery.record)?;
        let bytes = match delivery.encoding {
            TypedDeliveryEncoding::TreeContent => Vec::new(),
            _ => content.load(&delivery.semantic_content)?,
        };

        if let (
            TypedDeliveryTarget::Environment(name),
            TypedDeliveryEncoding::JsonEnvironmentUtf8,
        ) = (&delivery.target, delivery.encoding)
        {
            let json = parse_canonical_json(delivery, &bytes)?;
            let encoded = encode_process_environment_value(&json)
                .map_err(TypedInputDeliveryError::EnvironmentEncoding)?;
            prepared
                .environment
                .insert(name.as_str().to_owned(), encoded);
            prepared.provenance.push(delivery.clone());
            continue;
        }

        validate_recorded_json(delivery, &bytes)?;
        match (&delivery.target, delivery.encoding) {
            (
                TypedDeliveryTarget::View(target),
                TypedDeliveryEncoding::CanonicalJsonFile
                | TypedDeliveryEncoding::CollectionJsonFile,
            ) => {
                let file = content
                    .preserve(DigestDomain::FileContent, &bytes)?
                    .digest();
                prepared.view_scopes.push(BoundScope::inheriting(
                    BindingKind::Read,
                    target.clone(),
                    MaterializationSource::File {
                        content: file,
                        executable: false,
                    },
                ));
            }
            (TypedDeliveryTarget::View(target), TypedDeliveryEncoding::FileContent) => {
                prepared.view_scopes.push(BoundScope::inheriting(
                    BindingKind::Read,
                    target.clone(),
                    MaterializationSource::File {
                        content: delivery.semantic_content,
                        executable: false,
                    },
                ));
            }
            (TypedDeliveryTarget::View(target), TypedDeliveryEncoding::TreeContent) => {
                prepared.view_scopes.push(BoundScope::inheriting(
                    BindingKind::Read,
                    target.clone(),
                    MaterializationSource::Tree(delivery.semantic_content),
                ));
            }
            _ => {
                return Err(TypedInputDeliveryError::IncompatibleValueKind {
                    source: delivery.source.clone(),
                    expected: "a recorded typed delivery compatible with its target",
                });
            }
        }
        prepared.provenance.push(delivery.clone());
    }
    Ok(prepared)
}

fn validate_recorded_json(
    delivery: &TypedDeliveryProvenance,
    bytes: &[u8],
) -> Result<(), TypedInputDeliveryError> {
    if !matches!(
        delivery.encoding,
        TypedDeliveryEncoding::CanonicalJsonFile
            | TypedDeliveryEncoding::CollectionJsonFile
            | TypedDeliveryEncoding::JsonEnvironmentUtf8
    ) {
        return Ok(());
    }
    let parsed = parse_canonical_json(delivery, bytes)?;
    if delivery.encoding == TypedDeliveryEncoding::CollectionJsonFile && parsed.items().is_none() {
        return Err(TypedInputDeliveryError::IncompatibleValueKind {
            source: delivery.source.clone(),
            expected: "canonical JSON content of the declared semantic kind",
        });
    }
    Ok(())
}

fn parse_canonical_json(
    delivery: &TypedDeliveryProvenance,
    bytes: &[u8],
) -> Result<CanonicalJson, TypedInputDeliveryError> {
    let parsed = CanonicalJson::parse(bytes).map_err(|_| {
        TypedInputDeliveryError::IncompatibleValueKind {
            source: delivery.source.clone(),
            expected: "canonical JSON content",
        }
    })?;
    if parsed.to_canonical_bytes() != bytes {
        return Err(TypedInputDeliveryError::IncompatibleValueKind {
            source: delivery.source.clone(),
            expected: "canonical JSON content",
        });
    }
    Ok(parsed)
}

/// Why one typed value could not be prepared for a Waking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypedInputDeliveryError {
    /// The authoritative record family does not match the declared source.
    WrongProvenance {
        source: ValueSource,
        found: RecordKind,
    },
    /// The immutable digest or value kind cannot satisfy this destination.
    IncompatibleValueKind {
        source: ValueSource,
        expected: &'static str,
    },
    /// The source value does not satisfy its pinned JSON contract.
    ShapeViolation(JsonShapeViolation),
    /// The source's content or file/tree data could not be preserved.
    Storage(StoreError),
    /// No already verified value was supplied for a declared semantic source.
    MissingSource(ValueSource),
    /// The caller supplied more than one value for the same semantic source.
    DuplicateSource(ValueSource),
    /// Failure-evidence values are not semantic typed input values.
    EvidenceSourceUnsupported,
    /// Two declared or existing materialized input destinations overlap.
    DestinationCollision { first: ViewPath, second: ViewPath },
    /// The typed input env collides with a base Runtime/provider/secret env.
    EnvironmentCollision(String),
    /// Two typed inputs target the same environment variable.
    DuplicateEnvironment(String),
    /// Environment destination is reserved to the engine.
    EngineEnvironmentName(String),
    /// The scalar JSON value has no legal environment representation.
    EnvironmentEncoding(SemanticDeliveryEncodingError),
}

impl fmt::Display for TypedInputDeliveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongProvenance { source, found } => write!(
                f,
                "typed source '{source}' requires its authoritative record family, not {found}"
            ),
            Self::IncompatibleValueKind { source, expected } => {
                write!(f, "typed source '{source}' must be {expected}")
            }
            Self::ShapeViolation(violation) => {
                write!(
                    f,
                    "typed JSON source violates its pinned shape: {violation:?}"
                )
            }
            Self::Storage(error) => write!(f, "could not preserve typed input content: {error}"),
            Self::MissingSource(source) => {
                write!(f, "no verified value was supplied for '{source}'")
            }
            Self::DuplicateSource(source) => write!(
                f,
                "more than one verified value was supplied for '{source}'"
            ),
            Self::EvidenceSourceUnsupported => {
                f.write_str("retained failure evidence is not a semantic typed input value")
            }
            Self::DestinationCollision { first, second } => write!(
                f,
                "typed input destinations '{first}' and '{second}' overlap"
            ),
            Self::EnvironmentCollision(name) => write!(
                f,
                "typed input environment name '{name}' collides with an existing environment destination"
            ),
            Self::DuplicateEnvironment(name) => write!(
                f,
                "more than one typed input targets environment name '{name}'"
            ),
            Self::EngineEnvironmentName(name) => write!(
                f,
                "typed input environment name '{name}' is reserved for the engine"
            ),
            Self::EnvironmentEncoding(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for TypedInputDeliveryError {}

impl From<StoreError> for TypedInputDeliveryError {
    fn from(error: StoreError) -> Self {
        Self::Storage(error)
    }
}

/// Prepare typed semantic inputs from a closed set of already verified values.
///
/// `existing_environment` is the explicitly composed environment for this
/// Waking (Runtime/provider and any prevalidated engine delivery names).
/// `secret_names` reserves names from the selected Runtime's secret contract.
/// `existing_input_targets` carries ordinary resolved-input destinations so
/// typed inputs cannot alias them. No process environment or producer index is
/// read here.
///
/// # Errors
///
/// Refuses absent/misattributed sources, invalid kinds/shapes, destination or
/// environment collisions, and storage failures. No partial result is
/// returned.
///
/// # Panics
///
/// Panics only if the preceding preflight accepted an input source but the
/// verified source index does not contain it.
pub fn prepare_typed_inputs<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    declarations: &[TypedInput],
    supplied: &[VerifiedTypedValue],
    existing_environment: &BTreeMap<String, String>,
    secret_names: &[EnvironmentVariableName],
    existing_input_targets: &[ViewPath],
) -> Result<PreparedTypedInputs, TypedInputDeliveryError> {
    let values = index_supplied_values(supplied)?;
    validate_typed_input_preflight(
        declarations,
        &values,
        existing_environment,
        secret_names,
        existing_input_targets,
    )?;
    let mut result = PreparedTypedInputs::default();
    for declaration in declarations {
        let source = semantic_source(&declaration.source)?;
        let value = values
            .get(source)
            .copied()
            .expect("preflight has already required every declared semantic source");

        materialize_typed_delivery(content, source, value, &declaration.delivery, &mut result)?;
    }

    result.provenance.sort_by(|left, right| {
        (&left.target, &left.source, left.record.to_string()).cmp(&(
            &right.target,
            &right.source,
            right.record.to_string(),
        ))
    });
    Ok(result)
}

fn index_supplied_values(
    supplied: &[VerifiedTypedValue],
) -> Result<BTreeMap<ValueSource, &VerifiedTypedValue>, TypedInputDeliveryError> {
    let mut values = BTreeMap::new();
    for value in supplied {
        if values.insert(value.source.clone(), value).is_some() {
            return Err(TypedInputDeliveryError::DuplicateSource(
                value.source.clone(),
            ));
        }
    }
    Ok(values)
}

fn validate_typed_input_preflight(
    declarations: &[TypedInput],
    values: &BTreeMap<ValueSource, &VerifiedTypedValue>,
    existing_environment: &BTreeMap<String, String>,
    secret_names: &[EnvironmentVariableName],
    existing_input_targets: &[ViewPath],
) -> Result<(), TypedInputDeliveryError> {
    let mut targets = existing_input_targets.to_vec();
    let mut env_names = BTreeSet::new();
    let reserved: BTreeSet<&str> = secret_names
        .iter()
        .map(EnvironmentVariableName::as_str)
        .collect();
    for declaration in declarations {
        let source = semantic_source(&declaration.source)?;
        let value = lookup_value(values, source)?;
        match &declaration.delivery {
            InputDelivery::Environment(name) => {
                validate_environment_delivery(
                    source,
                    value,
                    name,
                    existing_environment,
                    &reserved,
                    &mut env_names,
                )?;
            }
            InputDelivery::Materialized { target, access } => {
                match access {
                    giwri_grammar::AccessMode::Read => {}
                }
                reject_target_collision(target, &targets)?;
                targets.push(target.clone());
            }
        }
    }
    Ok(())
}

fn semantic_source(source: &InputValueSource) -> Result<&ValueSource, TypedInputDeliveryError> {
    match source {
        InputValueSource::Semantic(source) => Ok(source),
        InputValueSource::Evidence(_) => Err(TypedInputDeliveryError::EvidenceSourceUnsupported),
    }
}

fn lookup_value<'a>(
    values: &BTreeMap<ValueSource, &'a VerifiedTypedValue>,
    source: &ValueSource,
) -> Result<&'a VerifiedTypedValue, TypedInputDeliveryError> {
    values
        .get(source)
        .copied()
        .ok_or_else(|| TypedInputDeliveryError::MissingSource(source.clone()))
}

fn validate_environment_delivery(
    source: &ValueSource,
    value: &VerifiedTypedValue,
    name: &EnvironmentVariableName,
    existing_environment: &BTreeMap<String, String>,
    reserved: &BTreeSet<&str>,
    names: &mut BTreeSet<String>,
) -> Result<(), TypedInputDeliveryError> {
    let text = name.as_str();
    if text.starts_with("GIWRI_") {
        return Err(TypedInputDeliveryError::EngineEnvironmentName(
            text.to_owned(),
        ));
    }
    if existing_environment.contains_key(text) || reserved.contains(text) {
        return Err(TypedInputDeliveryError::EnvironmentCollision(
            text.to_owned(),
        ));
    }
    if !names.insert(text.to_owned()) {
        return Err(TypedInputDeliveryError::DuplicateEnvironment(
            text.to_owned(),
        ));
    }
    let json = environment_json(source, value)?;
    encode_process_environment_value(json).map_err(TypedInputDeliveryError::EnvironmentEncoding)?;
    Ok(())
}

fn environment_json<'a>(
    source: &ValueSource,
    value: &'a VerifiedTypedValue,
) -> Result<&'a CanonicalJson, TypedInputDeliveryError> {
    let VerifiedTypedValueKind::Json { value: json, shape } = value.kind() else {
        return Err(TypedInputDeliveryError::IncompatibleValueKind {
            source: source.clone(),
            expected: "a constrained JSON scalar for environment delivery",
        });
    };
    if !matches!(
        shape,
        JsonShape::Boolean
            | JsonShape::Integer { .. }
            | JsonShape::String { .. }
            | JsonShape::Enum { .. }
    ) {
        return Err(TypedInputDeliveryError::IncompatibleValueKind {
            source: source.clone(),
            expected: "a constrained JSON string, enum, integer, or boolean for environment delivery",
        });
    }
    Ok(json)
}

fn materialize_typed_delivery<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    source: &ValueSource,
    value: &VerifiedTypedValue,
    delivery: &InputDelivery,
    result: &mut PreparedTypedInputs,
) -> Result<(), TypedInputDeliveryError> {
    match delivery {
        InputDelivery::Environment(name) => {
            let json = environment_json(source, value)?;
            let encoded = encode_process_environment_value(json)
                .map_err(TypedInputDeliveryError::EnvironmentEncoding)?;
            let digest =
                ContentDigest::compute(DigestDomain::JsonValue, &json.to_canonical_bytes());
            result.environment.insert(name.as_str().to_owned(), encoded);
            result.provenance.push(TypedDeliveryProvenance {
                source: source.clone(),
                record: value.provenance(),
                semantic_content: digest,
                target: TypedDeliveryTarget::Environment(name.clone()),
                encoding: TypedDeliveryEncoding::JsonEnvironmentUtf8,
            });
        }
        InputDelivery::Materialized { target, access: _ } => {
            materialize_view_value(content, source, value, target, result)?;
        }
    }
    Ok(())
}

fn materialize_view_value<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    source: &ValueSource,
    value: &VerifiedTypedValue,
    target: &ViewPath,
    result: &mut PreparedTypedInputs,
) -> Result<(), TypedInputDeliveryError> {
    let (materialization, semantic, encoding) = match value.kind() {
        VerifiedTypedValueKind::Json { value: json, .. }
        | VerifiedTypedValueKind::OpaqueJson(json) => {
            let bytes = canonical_json_file_bytes(json);
            let semantic = content.preserve(DigestDomain::JsonValue, &bytes)?.digest();
            let file = content
                .preserve(DigestDomain::FileContent, &bytes)?
                .digest();
            (
                MaterializationSource::File {
                    content: file,
                    executable: false,
                },
                semantic,
                TypedDeliveryEncoding::CanonicalJsonFile,
            )
        }
        VerifiedTypedValueKind::Collection(collection) => {
            let bytes = collection.to_canonical_bytes();
            let semantic = content
                .preserve(DigestDomain::CollectionValue, &bytes)?
                .digest();
            let file = content
                .preserve(DigestDomain::FileContent, &bytes)?
                .digest();
            (
                MaterializationSource::File {
                    content: file,
                    executable: false,
                },
                semantic,
                TypedDeliveryEncoding::CollectionJsonFile,
            )
        }
        VerifiedTypedValueKind::File(digest) => (
            MaterializationSource::File {
                content: *digest,
                executable: false,
            },
            *digest,
            TypedDeliveryEncoding::FileContent,
        ),
        VerifiedTypedValueKind::Tree(digest) => (
            MaterializationSource::Tree(*digest),
            *digest,
            TypedDeliveryEncoding::TreeContent,
        ),
    };
    result.view_scopes.push(BoundScope::inheriting(
        BindingKind::Read,
        target.clone(),
        materialization,
    ));
    result.provenance.push(TypedDeliveryProvenance {
        source: source.clone(),
        record: value.provenance(),
        semantic_content: semantic,
        target: TypedDeliveryTarget::View(target.clone()),
        encoding,
    });
    Ok(())
}

fn reject_target_collision(
    target: &ViewPath,
    prior: &[ViewPath],
) -> Result<(), TypedInputDeliveryError> {
    if let Some(other) = prior
        .iter()
        .find(|other| containment(target, other).is_some())
    {
        return Err(TypedInputDeliveryError::DestinationCollision {
            first: other.clone(),
            second: target.clone(),
        });
    }
    Ok(())
}

/// The reserved slot name of the engine-projected disposition fact.
const DISPOSITION_SLOT: &str = "disposition";

/// The reserved producer of `expansion.item`.
const EXPANSION: &str = "expansion";

/// The source a recorded descriptor names. A loop-visit counter is spelled
/// `visit.number` or `visit.max_visits`, which is also how a resolution of a
/// Summon named `visit` is spelled, so the record the descriptor names, a
/// `LoopVisit` for exactly the counters, decides which one it is.
fn recorded_source(spelling: &str, record: RecordId) -> Option<ValueSource> {
    let counter = match spelling {
        "visit.number" => Some(giwri_grammar::VisitValue::Number),
        "visit.max_visits" => Some(giwri_grammar::VisitValue::MaxVisits),
        _ => None,
    };
    match counter {
        Some(counter) if record.kind() == RecordKind::LoopVisit => {
            Some(ValueSource::Visit(counter))
        }
        _ => ValueSource::parse(spelling).ok(),
    }
}

fn check_provenance(
    source: &ValueSource,
    provenance: RecordId,
) -> Result<(), TypedInputDeliveryError> {
    let required: &[RecordKind] = match source {
        ValueSource::Invocation(_) => &[RecordKind::InvocationValues],
        ValueSource::Visit(_) => &[RecordKind::LoopVisit],
        // `<producer>.disposition` is the engine-projected result of a
        // settled fact, never a written slot: the consumer surface reserves
        // the slot name, and only that surface prepares a typed resolution
        // value. It is authoritative by the fact's own settling record.
        // A resolved boundary Capture is settled by its own observation.
        ValueSource::Resolution(reference) if reference.slot.as_str() == DISPOSITION_SLOT => &[
            RecordKind::ActivationResolution,
            RecordKind::TerminalDisposition,
            RecordKind::GroupResult,
            RecordKind::GatherResolution,
            RecordKind::ExpansionInstance,
            RecordKind::Capture,
        ],
        // `expansion` is a reserved producer name, so this names only the
        // item one member of an expansion was mapped from.
        ValueSource::Resolution(reference) if reference.producer.as_str() == EXPANSION => {
            &[RecordKind::MappedOccurrence]
        }
        ValueSource::Resolution(_) => &[RecordKind::ActivationResolution],
    };
    if required.contains(&provenance.kind()) {
        Ok(())
    } else {
        Err(TypedInputDeliveryError::WrongProvenance {
            source: source.clone(),
            found: provenance.kind(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::{ContentDigest, DigestDomain, RecordKind};
    use giwri_grammar::{JsonShapeViolationKind, Name};
    use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, StoreErrorKind};

    fn store() -> ContentStore<AssumedDurable<MemoryObjectStore>> {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    #[derive(Debug)]
    struct RefusePreserve(std::sync::atomic::AtomicUsize);

    impl giwri_store::DurabilityObserver for RefusePreserve {
        fn reach(&self, point: giwri_store::FailPoint) -> giwri_store::Continue {
            if point == giwri_store::FailPoint::BeforeAcknowledgement
                && self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst) == 0
            {
                giwri_store::Continue::Abort
            } else {
                giwri_store::Continue::Proceed
            }
        }
    }

    #[test]
    fn typed_materialization_propagates_storage_refusals_without_delivering_partial_inputs() {
        let source = source("invocation.payload");
        let declaration = typed_input(
            "from = 'invocation.payload'\ntarget = '/in/payload.json'\naccess = 'read'",
        );
        let json = VerifiedTypedValue::json(
            source.clone(),
            invocation_record(),
            CanonicalJson::string("payload"),
            JsonShape::Any,
        )
        .unwrap();
        let collection = VerifiedTypedValue::collection(
            source.clone(),
            invocation_record(),
            CanonicalJson::array(Vec::new()),
        )
        .unwrap();
        for value in [json, collection] {
            for skip in 0..2 {
                let observer =
                    std::sync::Arc::new(RefusePreserve(std::sync::atomic::AtomicUsize::new(skip)));
                let content = ContentStore::observed_by(
                    AssumedDurable::new(MemoryObjectStore::new()),
                    giwri_store::DurabilityObservation::by(observer),
                );
                let result = prepare_typed_inputs(
                    &content,
                    std::slice::from_ref(&declaration),
                    std::slice::from_ref(&value),
                    &BTreeMap::new(),
                    &[],
                    &[],
                );
                assert!(
                    matches!(result, Err(TypedInputDeliveryError::Storage(_))),
                    "preserve {skip}"
                );
            }
        }

        let missing = TypedDeliveryProvenance {
            source,
            record: invocation_record(),
            semantic_content: ContentDigest::compute(DigestDomain::JsonValue, b"missing"),
            target: TypedDeliveryTarget::View(ViewPath::new("/in/payload.json").unwrap()),
            encoding: TypedDeliveryEncoding::CanonicalJsonFile,
        };
        assert!(matches!(
            materialize_recorded_typed_inputs(&store(), &[missing]),
            Err(TypedInputDeliveryError::Storage(_))
        ));
    }

    #[test]
    fn replay_refuses_bad_provenance_unrepresentable_environment_and_failed_file_preservation() {
        let source = source("invocation.payload");
        let recorded = |record, digest, target, encoding| TypedDeliveryProvenance {
            source: source.clone(),
            record,
            semantic_content: digest,
            target,
            encoding,
        };
        let target = TypedDeliveryTarget::View(ViewPath::new("/in/payload").unwrap());
        let wrong = recorded(
            activation_resolution_record(),
            ContentDigest::compute(DigestDomain::JsonValue, b"null"),
            target.clone(),
            TypedDeliveryEncoding::CanonicalJsonFile,
        );
        assert!(matches!(
            materialize_recorded_typed_inputs(&store(), &[wrong]),
            Err(TypedInputDeliveryError::WrongProvenance { .. })
        ));

        let content = store();
        let json = CanonicalJson::array(Vec::new());
        let digest = content
            .preserve(DigestDomain::JsonValue, &json.to_canonical_bytes())
            .unwrap()
            .digest();
        let environment = recorded(
            invocation_record(),
            digest,
            TypedDeliveryTarget::Environment(EnvironmentVariableName::new("PAYLOAD").unwrap()),
            TypedDeliveryEncoding::JsonEnvironmentUtf8,
        );
        assert!(matches!(
            materialize_recorded_typed_inputs(&content, &[environment]),
            Err(TypedInputDeliveryError::EnvironmentEncoding(_))
        ));

        let observer = std::sync::Arc::new(RefusePreserve(std::sync::atomic::AtomicUsize::new(1)));
        let refusing = ContentStore::observed_by(
            AssumedDurable::new(MemoryObjectStore::new()),
            giwri_store::DurabilityObservation::by(observer),
        );
        let digest = refusing
            .preserve(DigestDomain::JsonValue, b"null")
            .unwrap()
            .digest();
        let file = recorded(
            invocation_record(),
            digest,
            target,
            TypedDeliveryEncoding::CanonicalJsonFile,
        );
        assert!(matches!(
            materialize_recorded_typed_inputs(&refusing, &[file]),
            Err(TypedInputDeliveryError::Storage(_))
        ));
    }

    fn source(text: &str) -> ValueSource {
        ValueSource::parse(text).expect("typed source parses")
    }

    fn invocation_record() -> RecordId {
        RecordId::generate(RecordKind::InvocationValues)
    }

    fn activation_resolution_record() -> RecordId {
        RecordId::generate(RecordKind::ActivationResolution)
    }

    fn typed_input(text: &str) -> TypedInput {
        let table: toml::Table = toml::from_str(text).expect("typed input table parses");
        let text_of = |key: &str| table.get(key).and_then(toml::Value::as_str);
        let source = giwri_grammar::InputValueSource::Semantic(
            giwri_grammar::ValueSource::parse(text_of("from").expect("a typed source"))
                .expect("typed source parses"),
        );
        let delivery = match text_of("env") {
            Some(env) => giwri_grammar::InputDelivery::Environment(
                giwri_grammar::EnvironmentVariableName::new(env).expect("environment name"),
            ),
            None => giwri_grammar::InputDelivery::Materialized {
                target: giwri_grammar::ViewPath::new(text_of("target").expect("a target"))
                    .expect("view path"),
                access: giwri_grammar::AccessMode::Read,
            },
        };
        TypedInput { source, delivery }
    }

    #[test]
    fn typed_input_refusals_have_stable_operator_diagnostics() {
        let invocation_source = source("invocation.tier");
        let cases = [
            (
                TypedInputDeliveryError::WrongProvenance {
                    source: invocation_source.clone(),
                    found: RecordKind::Capture,
                },
                "typed source 'invocation.tier' requires its authoritative record family, not capture",
            ),
            (
                TypedInputDeliveryError::IncompatibleValueKind {
                    source: invocation_source.clone(),
                    expected: "a file",
                },
                "typed source 'invocation.tier' must be a file",
            ),
            (
                TypedInputDeliveryError::ShapeViolation(JsonShapeViolation {
                    path: Vec::new(),
                    kind: JsonShapeViolationKind::WrongType,
                }),
                "typed JSON source violates its pinned shape:",
            ),
            (
                TypedInputDeliveryError::Storage(StoreError::new(
                    "cas/missing",
                    StoreErrorKind::MissingContent,
                )),
                "could not preserve typed input content:",
            ),
            (
                TypedInputDeliveryError::MissingSource(invocation_source.clone()),
                "no verified value was supplied for 'invocation.tier'",
            ),
            (
                TypedInputDeliveryError::DuplicateSource(invocation_source.clone()),
                "more than one verified value was supplied for 'invocation.tier'",
            ),
            (
                TypedInputDeliveryError::EvidenceSourceUnsupported,
                "retained failure evidence is not a semantic typed input value",
            ),
            (
                TypedInputDeliveryError::DestinationCollision {
                    first: ViewPath::new("/in/first").unwrap(),
                    second: ViewPath::new("/in/second").unwrap(),
                },
                "typed input destinations '/in/first' and '/in/second' overlap",
            ),
            (
                TypedInputDeliveryError::EnvironmentCollision("TIER".to_owned()),
                "typed input environment name 'TIER' collides with an existing environment destination",
            ),
            (
                TypedInputDeliveryError::DuplicateEnvironment("TIER".to_owned()),
                "more than one typed input targets environment name 'TIER'",
            ),
            (
                TypedInputDeliveryError::EngineEnvironmentName("GIWRI_ROOT".to_owned()),
                "typed input environment name 'GIWRI_ROOT' is reserved for the engine",
            ),
            (
                TypedInputDeliveryError::EnvironmentEncoding(SemanticDeliveryEncodingError::Null),
                "JSON null cannot be delivered as a process environment value",
            ),
        ];

        for (error, expected) in cases {
            let rendered = error.to_string();
            assert!(rendered.starts_with(expected), "{rendered}");
            assert!(std::error::Error::source(&error).is_none());
        }
    }

    fn replace_member(
        value: &CanonicalJson,
        wanted: &str,
        replacement: &CanonicalJson,
    ) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(
            value
                .members()
                .expect("descriptor is an object")
                .iter()
                .map(|(name, member)| {
                    (
                        name.clone(),
                        if name == wanted {
                            replacement.clone()
                        } else {
                            member.clone()
                        },
                    )
                })
                .collect(),
        )
    }

    #[test]
    fn typed_delivery_descriptor_refuses_invalid_targets_and_domain_pairs() {
        let source = source("invocation.tier");
        let valid = TypedDeliveryProvenance {
            source,
            record: invocation_record(),
            semantic_content: ContentDigest::compute(DigestDomain::JsonValue, br#"\"high\""#),
            target: TypedDeliveryTarget::View(ViewPath::new("/in/tier.json").unwrap()),
            encoding: TypedDeliveryEncoding::CanonicalJsonFile,
        }
        .to_canonical_value();

        let invalid_cases = [
            replace_member(&valid, "source", &CanonicalJson::boolean(true)),
            replace_member(&valid, "provenance", &CanonicalJson::string("not-a-record")),
            replace_member(
                &valid,
                "semantic_content",
                &CanonicalJson::string("not-a-digest"),
            ),
            replace_member(&valid, "target_kind", &CanonicalJson::boolean(true)),
            replace_member(&valid, "target", &CanonicalJson::boolean(true)),
            replace_member(&valid, "target", &CanonicalJson::string("/in/../escape")),
            replace_member(&valid, "target_kind", &CanonicalJson::string("mystery")),
            replace_member(&valid, "target_kind", &CanonicalJson::string("environment")),
            replace_member(&valid, "encoding", &CanonicalJson::string("unknown")),
            replace_member(&valid, "encoding", &CanonicalJson::string("file_content")),
            replace_member(
                &valid,
                "provenance",
                &CanonicalJson::string(activation_resolution_record().to_string()),
            ),
            replace_member(
                &valid,
                "semantic_content",
                &CanonicalJson::string(
                    ContentDigest::compute(DigestDomain::FileContent, b"not JSON domain")
                        .to_string(),
                ),
            ),
        ];
        for malformed in invalid_cases {
            assert!(TypedDeliveryProvenance::decode(&malformed).is_err());
        }
    }

    #[test]
    fn verified_typed_constructors_reject_wrong_families_domains_and_kinds() {
        let invocation = source("invocation.tier");
        let invocation_record = invocation_record();
        let wrong_family = activation_resolution_record();
        let bytes = ContentDigest::compute(DigestDomain::FileContent, b"file");
        let tree = ContentDigest::compute(DigestDomain::Tree, b"tree");
        assert!(matches!(
            VerifiedTypedValue::file(invocation.clone(), wrong_family, bytes),
            Err(TypedInputDeliveryError::WrongProvenance { .. })
        ));
        assert!(matches!(
            VerifiedTypedValue::tree(invocation.clone(), wrong_family, tree),
            Err(TypedInputDeliveryError::WrongProvenance { .. })
        ));
        assert!(matches!(
            VerifiedTypedValue::collection(
                invocation.clone(),
                wrong_family,
                CanonicalJson::array(Vec::new())
            ),
            Err(TypedInputDeliveryError::WrongProvenance { .. })
        ));
        assert!(matches!(
            VerifiedTypedValue::json(
                invocation.clone(),
                wrong_family,
                CanonicalJson::string("high"),
                JsonShape::Any
            ),
            Err(TypedInputDeliveryError::WrongProvenance { .. })
        ));
        assert!(matches!(
            VerifiedTypedValue::collection(
                invocation.clone(),
                invocation_record,
                CanonicalJson::string("not a collection")
            ),
            Err(TypedInputDeliveryError::IncompatibleValueKind { .. })
        ));
        assert!(matches!(
            VerifiedTypedValue::file(
                invocation.clone(),
                invocation_record,
                ContentDigest::compute(DigestDomain::Tree, b"tree")
            ),
            Err(TypedInputDeliveryError::IncompatibleValueKind { .. })
        ));
        assert!(matches!(
            VerifiedTypedValue::tree(
                invocation,
                invocation_record,
                ContentDigest::compute(DigestDomain::FileContent, b"file")
            ),
            Err(TypedInputDeliveryError::IncompatibleValueKind { .. })
        ));

        let storage_error = TypedInputDeliveryError::from(StoreError::new(
            "cas/missing",
            StoreErrorKind::MissingContent,
        ));
        assert!(matches!(storage_error, TypedInputDeliveryError::Storage(_)));
    }

    #[test]
    fn json_scalars_are_delivered_to_env_with_source_and_encoding_provenance() {
        let content = store();
        let source = source("invocation.model_tier");
        let provenance = invocation_record();
        let value = VerifiedTypedValue::json(
            source.clone(),
            provenance,
            CanonicalJson::string("déjà 🧪"),
            JsonShape::Enum {
                values: BTreeSet::from(["déjà 🧪".to_owned()]),
            },
        )
        .expect("the invocation value has the right shape");
        let canonical = CanonicalJson::string("déjà 🧪").to_canonical_bytes();
        content
            .preserve(DigestDomain::JsonValue, &canonical)
            .expect("the invocation JSON is available for replay");
        let declaration = typed_input("from = 'invocation.model_tier'\nenv = 'MODEL_TIER'");

        let prepared = prepare_typed_inputs(
            &content,
            &[declaration],
            &[value],
            &BTreeMap::new(),
            &[],
            &[],
        )
        .expect("the semantic scalar is prepared");

        assert_eq!(prepared.environment().get("MODEL_TIER").unwrap(), "déjà 🧪");
        assert_eq!(prepared.view_scopes(), []);
        assert_eq!(prepared.provenance().len(), 1);
        let reference = &prepared.provenance()[0];
        assert_eq!(reference.source(), &source);
        assert_eq!(reference.record(), provenance);
        assert_eq!(
            reference.target(),
            &TypedDeliveryTarget::Environment(EnvironmentVariableName::new("MODEL_TIER").unwrap())
        );
        assert_eq!(
            reference.encoding(),
            TypedDeliveryEncoding::JsonEnvironmentUtf8
        );

        let decoded = TypedDeliveryProvenance::decode(&reference.to_canonical_value())
            .expect("the environment descriptor is canonical and decodable");
        let replayed = materialize_recorded_typed_inputs(&content, &[decoded])
            .expect("recorded scalar bytes reconstitute the same environment");
        assert_eq!(replayed.environment(), prepared.environment());
        assert_eq!(replayed.provenance(), prepared.provenance());
    }

    /// A loop-visit counter and a resolution of a Summon that happens to be
    /// named `visit` share one spelling, `visit.number`; the authoritative
    /// record each descriptor names tells them apart, so both decode as the
    /// source they were recorded from.
    #[test]
    fn a_visit_counter_and_a_summon_named_visit_each_decode_as_recorded() {
        let content = ContentDigest::compute(DigestDomain::JsonValue, b"2");
        let target = TypedDeliveryTarget::Environment(EnvironmentVariableName::new("N").unwrap());
        for (source, record) in [
            (
                ValueSource::Visit(giwri_grammar::VisitValue::Number),
                RecordId::generate(RecordKind::LoopVisit),
            ),
            (
                ValueSource::Visit(giwri_grammar::VisitValue::MaxVisits),
                RecordId::generate(RecordKind::LoopVisit),
            ),
            (source("visit.number"), activation_resolution_record()),
            (source("visit.max_visits"), activation_resolution_record()),
        ] {
            let recorded = TypedDeliveryProvenance {
                source: source.clone(),
                record,
                semantic_content: content,
                target: target.clone(),
                encoding: TypedDeliveryEncoding::JsonEnvironmentUtf8,
            };
            let decoded = TypedDeliveryProvenance::decode(&recorded.to_canonical_value())
                .expect("each recorded descriptor decodes");
            assert_eq!(decoded, recorded);
        }
        // A spelling that names no value source at all is refused.
        let recorded = TypedDeliveryProvenance {
            source: source("visit.number"),
            record: activation_resolution_record(),
            semantic_content: content,
            target,
            encoding: TypedDeliveryEncoding::JsonEnvironmentUtf8,
        };
        let members: Vec<(String, CanonicalJson)> = recorded
            .to_canonical_value()
            .members()
            .unwrap()
            .iter()
            .map(|(name, value)| {
                let value = if name == "source" {
                    CanonicalJson::string("nonsense")
                } else {
                    value.clone()
                };
                (name.clone(), value)
            })
            .collect();
        let error =
            TypedDeliveryProvenance::decode(&CanonicalJson::object_of_distinct_members(members))
                .unwrap_err();
        assert!(error.to_string().contains("source"), "{error}");
    }

    /// Several typed inputs are recorded in target order, however authored.
    #[test]
    fn typed_provenance_is_recorded_in_target_order() {
        let content = store();
        let mut values = Vec::new();
        let mut declarations = Vec::new();
        for (name, env) in [("zeta", "Z_VALUE"), ("alpha", "A_VALUE")] {
            let canonical = CanonicalJson::string(name);
            content
                .preserve(DigestDomain::JsonValue, &canonical.to_canonical_bytes())
                .unwrap();
            values.push(
                VerifiedTypedValue::json(
                    source(&format!("invocation.{name}")),
                    invocation_record(),
                    canonical,
                    JsonShape::String { max_bytes: 16 },
                )
                .unwrap(),
            );
            declarations.push(typed_input(&format!(
                "from = 'invocation.{name}'\nenv = '{env}'"
            )));
        }
        let prepared =
            prepare_typed_inputs(&content, &declarations, &values, &BTreeMap::new(), &[], &[])
                .unwrap();
        let targets: Vec<String> = prepared
            .provenance()
            .iter()
            .map(|reference| format!("{:?}", reference.target()))
            .collect();
        let mut sorted = targets.clone();
        sorted.sort();
        assert_eq!(targets.len(), 2);
        assert_eq!(targets, sorted);
    }

    #[test]
    fn reuse_identity_omits_the_historical_invocation_record_id() {
        let source = source("invocation.model_tier");
        let semantic_content = ContentDigest::compute(DigestDomain::JsonValue, br#"\"high\""#);
        let first = TypedDeliveryProvenance {
            source: source.clone(),
            record: invocation_record(),
            semantic_content,
            target: TypedDeliveryTarget::Environment(
                EnvironmentVariableName::new("MODEL_TIER").unwrap(),
            ),
            encoding: TypedDeliveryEncoding::JsonEnvironmentUtf8,
        };
        let second = TypedDeliveryProvenance {
            record: invocation_record(),
            ..first.clone()
        };

        assert_ne!(first.record(), second.record());
        assert_ne!(first.to_canonical_value(), second.to_canonical_value());
        assert_eq!(first.to_reuse_key_value(), second.to_reuse_key_value());
    }

    #[test]
    fn json_materialization_is_canonical_and_keeps_both_typed_and_file_identities() {
        let content = store();
        let source = source("review.assessment");
        let provenance = activation_resolution_record();
        let json = CanonicalJson::parse(br#"{"z":2,"a":"yes"}"#).expect("source JSON is valid");
        let value = VerifiedTypedValue::opaque_json(source.clone(), provenance, json)
            .expect("opaque JSON remains a valid semantic value");
        let declaration = typed_input(
            "from = 'review.assessment'\ntarget = '/in/assessment.json'\naccess = 'read'",
        );

        let prepared = prepare_typed_inputs(
            &content,
            &[declaration],
            &[value],
            &BTreeMap::new(),
            &[],
            &[],
        )
        .expect("canonical JSON is staged as one immutable file");

        let expected = br#"{"a":"yes","z":2}"#;
        let semantic = ContentDigest::compute(DigestDomain::JsonValue, expected);
        let file = ContentDigest::compute(DigestDomain::FileContent, expected);
        assert_eq!(content.load(&semantic).unwrap(), expected);
        assert_eq!(content.load(&file).unwrap(), expected);
        assert_eq!(prepared.view_scopes().len(), 1);
        assert_eq!(
            prepared.view_scopes()[0].path.as_node(),
            "/in/assessment.json"
        );
        assert_eq!(prepared.view_scopes()[0].kind, BindingKind::Read);
        assert_eq!(
            prepared.view_scopes()[0].source,
            Some(MaterializationSource::File {
                content: file,
                executable: false,
            })
        );
        assert_eq!(prepared.provenance()[0].semantic_content(), semantic);
        assert_eq!(
            prepared.provenance()[0].encoding(),
            TypedDeliveryEncoding::CanonicalJsonFile
        );
        assert_eq!(
            prepared.provenance()[0].canonical_bytes(),
            prepared.provenance()[0]
                .to_canonical_value()
                .to_canonical_bytes()
        );
    }

    #[test]
    fn file_and_tree_values_use_the_existing_view_representation() {
        let content = store();
        let source = source("review.plan");
        let provenance = activation_resolution_record();
        let file_bytes = b"immutable plan";
        let file_digest = content
            .preserve(DigestDomain::FileContent, file_bytes)
            .unwrap()
            .digest();
        let file_value = VerifiedTypedValue::file(source.clone(), provenance, file_digest)
            .expect("the source is an immutable file");
        assert_eq!(file_value.source(), &source);
        let declaration = typed_input("from = 'review.plan'\ntarget = '/in/plan'\naccess = 'read'");
        let prepared = prepare_typed_inputs(
            &content,
            &[declaration],
            &[file_value],
            &BTreeMap::new(),
            &[],
            &[],
        )
        .expect("file delivery uses the view path");

        assert_eq!(prepared.view_scopes().len(), 1);
        assert_eq!(prepared.provenance().len(), 1);
        assert!(
            prepared
                .provenance()
                .iter()
                .all(|reference| reference.record() == provenance && reference.source() == &source)
        );
        assert!(
            prepared
                .provenance()
                .iter()
                .all(|reference| { reference.encoding() == TypedDeliveryEncoding::FileContent })
        );
        let descriptors = prepared
            .provenance()
            .iter()
            .map(|reference| {
                TypedDeliveryProvenance::decode(&reference.to_canonical_value())
                    .expect("the file descriptor is canonical")
            })
            .collect::<Vec<_>>();
        let replayed = materialize_recorded_typed_inputs(&content, &descriptors)
            .expect("a recorded file input reconstitutes its original delivery");
        assert_eq!(replayed, prepared);
        for reference in prepared.provenance() {
            let reuse_key = reference.to_reuse_key_value();
            assert_eq!(
                reuse_key.members().unwrap().len(),
                5,
                "every destination kind contributes a complete reuse key"
            );
        }

        let tree_source = ValueSource::parse("review.plan").expect("typed source parses");
        let tree_digest = ContentDigest::compute(DigestDomain::Tree, b"tree");
        let tree = VerifiedTypedValue::tree(
            tree_source.clone(),
            activation_resolution_record(),
            tree_digest,
        )
        .expect("a resolved slot is an immutable tree");
        let tree_input = typed_input("from = 'review.plan'\ntarget = '/in/tree'\naccess = 'read'");
        let prepared =
            prepare_typed_inputs(&content, &[tree_input], &[tree], &BTreeMap::new(), &[], &[])
                .expect("tree delivery uses the ordinary view materializer");
        assert_eq!(
            prepared.view_scopes()[0].source,
            Some(MaterializationSource::Tree(tree_digest))
        );
        assert_eq!(
            prepared.provenance()[0].encoding(),
            TypedDeliveryEncoding::TreeContent
        );
    }

    #[test]
    fn resolved_collection_delivery_preserves_its_domain_and_replays_from_its_descriptor() {
        let content = store();
        let source = source("review.items");
        let resolution = activation_resolution_record();
        let value = VerifiedTypedValue::collection(
            source.clone(),
            resolution,
            CanonicalJson::array([CanonicalJson::string("a"), CanonicalJson::string("b")]),
        )
        .expect("the resolution supplies a collection");
        let declaration =
            typed_input("from = 'review.items'\ntarget = '/in/items.json'\naccess = 'read'");

        let prepared = prepare_typed_inputs(
            &content,
            &[declaration],
            &[value],
            &BTreeMap::new(),
            &[],
            &[],
        )
        .expect("the visit collection is staged for the payload");
        let reference = &prepared.provenance()[0];
        assert_eq!(reference.source(), &source);
        assert_eq!(reference.record(), resolution);
        assert_eq!(
            reference.semantic_content().domain(),
            DigestDomain::CollectionValue
        );
        assert_eq!(
            reference.encoding(),
            TypedDeliveryEncoding::CollectionJsonFile
        );

        let decoded = TypedDeliveryProvenance::decode(&reference.to_canonical_value())
            .expect("the visit-scoped descriptor is durable");
        let replayed = materialize_recorded_typed_inputs(&content, &[decoded])
            .expect("the recorded visit value can be rematerialized");
        assert_eq!(replayed.view_scopes(), prepared.view_scopes());
        assert_eq!(replayed.provenance(), prepared.provenance());
    }

    #[test]
    fn resolved_tree_delivery_descriptor_replays_the_exact_tree_reference() {
        let content = store();
        let source = source("review.plan");
        let resolution = activation_resolution_record();
        let tree_digest = ContentDigest::compute(DigestDomain::Tree, b"opaque tree record");
        let value = VerifiedTypedValue::tree(source.clone(), resolution, tree_digest)
            .expect("the resolution references an immutable tree");
        let declaration = typed_input("from = 'review.plan'\ntarget = '/in/plan'\naccess = 'read'");
        let prepared = prepare_typed_inputs(
            &content,
            &[declaration],
            &[value],
            &BTreeMap::new(),
            &[],
            &[],
        )
        .expect("the tree is bound into the input view");
        let decoded =
            TypedDeliveryProvenance::decode(&prepared.provenance()[0].to_canonical_value())
                .expect("the visit/tree descriptor decodes");
        let replayed = materialize_recorded_typed_inputs(&content, &[decoded])
            .expect("replay uses the immutable tree reference, not copied bytes");
        assert_eq!(replayed.view_scopes(), prepared.view_scopes());
        assert_eq!(replayed.provenance(), prepared.provenance());
    }

    #[test]
    fn recorded_typed_delivery_refuses_corrupt_json_and_incompatible_pairs() {
        let content = store();
        let source = source("invocation.payload");
        let record = invocation_record();

        let noncanonical = b"{ \"answer\" : true }";
        let noncanonical_digest = content
            .preserve(DigestDomain::JsonValue, noncanonical)
            .unwrap()
            .digest();
        let descriptor = TypedDeliveryProvenance {
            source: source.clone(),
            record,
            semantic_content: noncanonical_digest,
            target: TypedDeliveryTarget::View(ViewPath::new("/in/payload.json").unwrap()),
            encoding: TypedDeliveryEncoding::CanonicalJsonFile,
        };
        assert!(matches!(
            materialize_recorded_typed_inputs(&content, &[descriptor]),
            Err(TypedInputDeliveryError::IncompatibleValueKind { .. })
        ));

        let invalid_json_digest = content
            .preserve(DigestDomain::JsonValue, b"not JSON")
            .unwrap()
            .digest();
        let invalid_json = TypedDeliveryProvenance {
            source: source.clone(),
            record,
            semantic_content: invalid_json_digest,
            target: TypedDeliveryTarget::View(ViewPath::new("/in/invalid.json").unwrap()),
            encoding: TypedDeliveryEncoding::CanonicalJsonFile,
        };
        assert!(matches!(
            materialize_recorded_typed_inputs(&content, &[invalid_json]),
            Err(TypedInputDeliveryError::IncompatibleValueKind { .. })
        ));

        let object = CanonicalJson::object_of_distinct_members(vec![(
            "answer".to_owned(),
            CanonicalJson::boolean(true),
        )]);
        let object_bytes = object.to_canonical_bytes();
        let collection_digest = content
            .preserve(DigestDomain::CollectionValue, &object_bytes)
            .unwrap()
            .digest();
        let collection = TypedDeliveryProvenance {
            source: source.clone(),
            record,
            semantic_content: collection_digest,
            target: TypedDeliveryTarget::View(ViewPath::new("/in/collection.json").unwrap()),
            encoding: TypedDeliveryEncoding::CollectionJsonFile,
        };
        assert!(matches!(
            materialize_recorded_typed_inputs(&content, &[collection]),
            Err(TypedInputDeliveryError::IncompatibleValueKind { .. })
        ));

        let json_digest = content
            .preserve(DigestDomain::JsonValue, &object_bytes)
            .unwrap()
            .digest();
        let incompatible = TypedDeliveryProvenance {
            source,
            record,
            semantic_content: json_digest,
            target: TypedDeliveryTarget::View(ViewPath::new("/in/environment.json").unwrap()),
            encoding: TypedDeliveryEncoding::JsonEnvironmentUtf8,
        };
        assert!(matches!(
            materialize_recorded_typed_inputs(&content, &[incompatible]),
            Err(TypedInputDeliveryError::IncompatibleValueKind { .. })
        ));
    }

    #[test]
    fn collisions_and_invalid_runtime_shapes_refuse_before_a_result_exists() {
        let content = store();
        let tier_source = source("invocation.tier");
        let value = VerifiedTypedValue::json(
            tier_source.clone(),
            invocation_record(),
            CanonicalJson::string("high"),
            JsonShape::Enum {
                values: BTreeSet::from(["high".to_owned()]),
            },
        )
        .unwrap();
        let env = typed_input("from = 'invocation.tier'\nenv = 'TIER'");
        assert!(matches!(
            prepare_typed_inputs(
                &content,
                std::slice::from_ref(&env),
                std::slice::from_ref(&value),
                &BTreeMap::from([("TIER".to_owned(), "runtime".to_owned())]),
                &[],
                &[],
            ),
            Err(TypedInputDeliveryError::EnvironmentCollision(name)) if name == "TIER"
        ));
        assert!(matches!(
            prepare_typed_inputs(
                &content,
                &[env],
                std::slice::from_ref(&value),
                &BTreeMap::new(),
                &[EnvironmentVariableName::new("TIER").unwrap()],
                &[],
            ),
            Err(TypedInputDeliveryError::EnvironmentCollision(name)) if name == "TIER"
        ));

        let a = typed_input("from = 'invocation.tier'\ntarget = '/in/value'\naccess = 'read'");
        let b =
            typed_input("from = 'invocation.tier'\ntarget = '/in/value/child'\naccess = 'read'");
        assert!(
            prepare_typed_inputs(
                &content,
                &[a],
                std::slice::from_ref(&value),
                &BTreeMap::new(),
                &[],
                &[],
            )
            .is_ok()
        );
        let file = content
            .preserve(DigestDomain::FileContent, b"file")
            .unwrap()
            .digest();
        let other_source = ValueSource::parse("review.output").expect("typed source parses");
        let other =
            VerifiedTypedValue::file(other_source.clone(), activation_resolution_record(), file)
                .unwrap();
        assert!(matches!(
            prepare_typed_inputs(
                &content,
                &[
                    typed_input("from = 'invocation.tier'\ntarget = '/in/value'\naccess = 'read'"),
                    b
                ],
                &[value, other],
                &BTreeMap::new(),
                &[],
                &[],
            ),
            Err(TypedInputDeliveryError::DestinationCollision { .. })
        ));
    }

    #[test]
    fn distinct_sources_cannot_share_an_environment_destination() {
        let content = store();
        let flag_source = source("invocation.flag");
        let flag = VerifiedTypedValue::json(
            flag_source,
            invocation_record(),
            CanonicalJson::boolean(true),
            JsonShape::Boolean,
        )
        .unwrap();
        let tier_source = source("invocation.tier");
        let tier = VerifiedTypedValue::json(
            tier_source,
            invocation_record(),
            CanonicalJson::string("high"),
            JsonShape::Enum {
                values: BTreeSet::from(["high".to_owned()]),
            },
        )
        .unwrap();
        assert!(matches!(
            prepare_typed_inputs(
                &content,
                &[
                    typed_input("from = 'invocation.flag'\nenv = 'SHARED'"),
                    typed_input("from = 'invocation.tier'\nenv = 'SHARED'"),
                ],
                &[flag, tier],
                &BTreeMap::new(),
                &[],
                &[],
            ),
            Err(TypedInputDeliveryError::DuplicateEnvironment(name)) if name == "SHARED"
        ));
    }

    #[test]
    fn file_values_cannot_be_delivered_as_environment_values() {
        let content = store();
        let file_digest = content
            .preserve(DigestDomain::FileContent, b"not JSON")
            .unwrap()
            .digest();
        let source = source("review.plan");
        let file_value =
            VerifiedTypedValue::file(source.clone(), activation_resolution_record(), file_digest)
                .unwrap();
        assert!(matches!(
            prepare_typed_inputs(
                &content,
                &[typed_input("from = 'review.plan'\nenv = 'PLAN'")],
                &[file_value],
                &BTreeMap::new(),
                &[],
                &[],
            ),
            Err(TypedInputDeliveryError::IncompatibleValueKind { .. })
        ));
    }

    #[test]
    fn incompatible_kinds_shapes_and_provenance_are_rejected() {
        let source = source("invocation.count");
        assert!(matches!(
            VerifiedTypedValue::json(
                source.clone(),
                invocation_record(),
                CanonicalJson::string("wrong"),
                JsonShape::Integer { min: 1, max: 5 },
            ),
            Err(TypedInputDeliveryError::ShapeViolation(_))
        ));
        assert!(matches!(
            VerifiedTypedValue::json(
                source.clone(),
                activation_resolution_record(),
                CanonicalJson::exact_integer(3).unwrap(),
                JsonShape::Integer { min: 1, max: 5 },
            ),
            Err(TypedInputDeliveryError::WrongProvenance { .. })
        ));

        let object = VerifiedTypedValue::json(
            source.clone(),
            invocation_record(),
            CanonicalJson::object_of_distinct_members(vec![(
                "key".to_owned(),
                CanonicalJson::string("value"),
            )]),
            JsonShape::Object {
                fields: BTreeMap::from([(
                    Name::new("key").unwrap(),
                    JsonShape::String { max_bytes: 20 },
                )]),
            },
        )
        .unwrap();
        let env = typed_input("from = 'invocation.count'\nenv = 'OBJECT'");
        let content = store();
        assert!(matches!(
            prepare_typed_inputs(
                &content,
                &[env],
                std::slice::from_ref(&object),
                &BTreeMap::new(),
                &[],
                &[],
            ),
            Err(TypedInputDeliveryError::IncompatibleValueKind { .. })
        ));

        let evidence = TypedInput {
            source: InputValueSource::Evidence(
                "review.failure"
                    .parse()
                    .expect("evidence reference is typed"),
            ),
            delivery: InputDelivery::Environment(EnvironmentVariableName::new("EVIDENCE").unwrap()),
        };
        assert_eq!(
            prepare_typed_inputs(&content, &[evidence], &[], &BTreeMap::new(), &[], &[],),
            Err(TypedInputDeliveryError::EvidenceSourceUnsupported)
        );
    }

    #[test]
    fn duplicate_values_and_engine_owned_environment_names_are_refused() {
        let content = store();
        let source = source("invocation.flag");
        let value = VerifiedTypedValue::json(
            source.clone(),
            invocation_record(),
            CanonicalJson::boolean(true),
            JsonShape::Boolean,
        )
        .unwrap();
        let input = typed_input("from = 'invocation.flag'\nenv = 'GIWRI_INTERNAL'");
        assert!(matches!(
            prepare_typed_inputs(
                &content,
                &[input],
                std::slice::from_ref(&value),
                &BTreeMap::new(),
                &[],
                &[],
            ),
            Err(TypedInputDeliveryError::EngineEnvironmentName(_))
        ));
        assert!(matches!(
            prepare_typed_inputs(
                &content,
                &[],
                &[value.clone(), value],
                &BTreeMap::new(),
                &[],
                &[],
            ),
            Err(TypedInputDeliveryError::DuplicateSource(_))
        ));

        let target = ViewPath::new("/in/existing").unwrap();
        let input =
            typed_input("from = 'invocation.flag'\ntarget = '/in/existing/child'\naccess = 'read'");
        let value = VerifiedTypedValue::json(
            source,
            invocation_record(),
            CanonicalJson::boolean(true),
            JsonShape::Boolean,
        )
        .unwrap();
        assert!(matches!(
            prepare_typed_inputs(
                &content,
                &[input],
                &[value],
                &BTreeMap::new(),
                &[],
                &[target],
            ),
            Err(TypedInputDeliveryError::DestinationCollision { .. })
        ));
    }

    #[test]
    fn late_source_refusal_happens_before_json_projection_is_preserved() {
        let content = store();
        let json_source = source("invocation.payload");
        let json = CanonicalJson::object_of_distinct_members(vec![(
            "answer".to_owned(),
            CanonicalJson::boolean(true),
        )]);
        let expected_bytes = json.to_canonical_bytes();
        let semantic = ContentDigest::compute(DigestDomain::JsonValue, &expected_bytes);
        let file = ContentDigest::compute(DigestDomain::FileContent, &expected_bytes);
        let value =
            VerifiedTypedValue::json(json_source, invocation_record(), json, JsonShape::Any)
                .unwrap();
        let input = typed_input(
            "from = 'invocation.payload'\ntarget = '/in/payload.json'\naccess = 'read'",
        );
        let missing = typed_input("from = 'review.plan'\ntarget = '/in/plan'\naccess = 'read'");

        assert!(matches!(
            prepare_typed_inputs(
                &content,
                &[input, missing],
                &[value],
                &BTreeMap::new(),
                &[],
                &[],
            ),
            Err(TypedInputDeliveryError::MissingSource(_))
        ));
        assert!(content.load(&semantic).is_err());
        assert!(content.load(&file).is_err());
    }
}
