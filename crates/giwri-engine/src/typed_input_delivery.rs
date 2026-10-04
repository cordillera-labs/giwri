//! Preparation of typed, immutable source values for one command Waking.
//!
//! This module is the engine-side seam between typed declarations and the
//! existing execution view, effective environment, and private stdin stream.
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
    JsonShapeViolation, TypedInput, TypedStdin, ValueSource, ViewPath, containment,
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

    /// An opaque invocation JSON value, admissible for file materialization.
    ///
    /// # Errors
    ///
    /// Refuses a provenance record outside the `InvocationValues` family.
    pub fn opaque_json(
        source: ValueSource,
        provenance: RecordId,
        value: CanonicalJson,
    ) -> Result<Self, TypedInputDeliveryError> {
        check_provenance(&source, provenance)?;
        if !matches!(source, ValueSource::Invocation(_)) {
            return Err(TypedInputDeliveryError::IncompatibleValueKind {
                source,
                expected: "an invocation JSON value",
            });
        }
        Ok(Self {
            source,
            provenance,
            kind: VerifiedTypedValueKind::OpaqueJson(value),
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
    /// Supplied through the private stdin file.
    Stdin,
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

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        let (target_kind, target) = match &self.target {
            TypedDeliveryTarget::View(path) => ("view", path.as_node()),
            TypedDeliveryTarget::Environment(name) => ("environment", name.as_str()),
            TypedDeliveryTarget::Stdin => ("stdin", ""),
        };
        CanonicalJson::object_of_distinct_members(vec![
            (
                "encoding".to_owned(),
                CanonicalJson::string(self.encoding.keyword()),
            ),
            (
                "provenance".to_owned(),
                CanonicalJson::string(self.record.to_string()),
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
        ])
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
        let (target_kind, target) = match &self.target {
            TypedDeliveryTarget::View(path) => ("view", path.as_node()),
            TypedDeliveryTarget::Environment(name) => ("environment", name.as_str()),
            TypedDeliveryTarget::Stdin => ("stdin", ""),
        };
        CanonicalJson::object_of_distinct_members(vec![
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
        ])
    }

    pub(crate) fn decode(
        value: &CanonicalJson,
    ) -> Result<Self, crate::record_encoding::RecordDecodeError> {
        use crate::record_encoding::{BodyReader, RecordDecodeError};

        BodyReader::item("typed_inputs", value, |reader| {
            let source: ValueSource =
                reader.named("source", |text| ValueSource::parse(text).ok())?;
            let record: RecordId = reader.named("provenance", |text| text.parse().ok())?;
            check_provenance(&source, record).map_err(|_| RecordDecodeError::UnexpectedShape {
                member: "provenance".to_owned(),
                expected: "an InvocationValues record for an invocation source",
            })?;
            if !matches!(source, ValueSource::Invocation(_)) {
                return Err(RecordDecodeError::UnexpectedShape {
                    member: "source".to_owned(),
                    expected: "an invocation source in this execution slice",
                });
            }
            let semantic_content: ContentDigest =
                reader.named("semantic_content", |text| text.parse().ok())?;
            if semantic_content.domain() != DigestDomain::JsonValue {
                return Err(RecordDecodeError::UnexpectedShape {
                    member: "semantic_content".to_owned(),
                    expected: "a canonical JSON value digest",
                });
            }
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
                "stdin" if target_text.is_empty() => TypedDeliveryTarget::Stdin,
                _ => {
                    return Err(RecordDecodeError::UnexpectedShape {
                        member: "target_kind".to_owned(),
                        expected: "view, environment, or stdin",
                    });
                }
            };
            if matches!(target, TypedDeliveryTarget::Stdin)
                || !matches!(
                    (&target, encoding),
                    (
                        TypedDeliveryTarget::View(_),
                        TypedDeliveryEncoding::CanonicalJsonFile
                    ) | (
                        TypedDeliveryTarget::Environment(_),
                        TypedDeliveryEncoding::JsonEnvironmentUtf8
                    )
                )
            {
                return Err(RecordDecodeError::UnexpectedShape {
                    member: "encoding".to_owned(),
                    expected: "canonical JSON file or scalar environment delivery",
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
    /// Immutable file content bytes.
    FileContent,
    /// A complete immutable tree.
    TreeContent,
    /// A scalar JSON value encoded as UTF-8 environment text.
    JsonEnvironmentUtf8,
    /// Immutable file bytes supplied through stdin.
    StdinFile,
}

impl TypedDeliveryEncoding {
    pub(crate) const fn keyword(self) -> &'static str {
        match self {
            Self::CanonicalJsonFile => "canonical_json_file",
            Self::FileContent => "file_content",
            Self::TreeContent => "tree_content",
            Self::JsonEnvironmentUtf8 => "json_environment_utf8",
            Self::StdinFile => "stdin_file",
        }
    }

    pub(crate) fn of_keyword(value: &str) -> Option<Self> {
        Some(match value {
            "canonical_json_file" => Self::CanonicalJsonFile,
            "file_content" => Self::FileContent,
            "tree_content" => Self::TreeContent,
            "json_environment_utf8" => Self::JsonEnvironmentUtf8,
            "stdin_file" => Self::StdinFile,
            _ => return None,
        })
    }
}

/// The complete prepared additions for one command's typed input contract.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PreparedTypedInputs {
    view_scopes: Vec<BoundScope>,
    environment: BTreeMap<String, String>,
    stdin: Option<ContentDigest>,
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

    /// The immutable file digest for existing private stdin delivery.
    #[must_use]
    pub const fn stdin(&self) -> Option<ContentDigest> {
        self.stdin
    }

    /// Source refs and exact encodings for durable resolved-input/reuse
    /// integration.
    #[must_use]
    pub fn provenance(&self) -> &[TypedDeliveryProvenance] {
        &self.provenance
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
        if !matches!(delivery.source, ValueSource::Invocation(_))
            || delivery.record.kind() != RecordKind::InvocationValues
        {
            return Err(TypedInputDeliveryError::WrongProvenance {
                source: delivery.source.clone(),
                found: delivery.record.kind(),
            });
        }
        let bytes = content.load(&delivery.semantic_content)?;
        let json = CanonicalJson::parse(&bytes).map_err(|_| {
            TypedInputDeliveryError::IncompatibleValueKind {
                source: delivery.source.clone(),
                expected: "canonical JSON content",
            }
        })?;
        if json.to_canonical_bytes() != bytes {
            return Err(TypedInputDeliveryError::IncompatibleValueKind {
                source: delivery.source.clone(),
                expected: "canonical JSON content",
            });
        }
        match (&delivery.target, delivery.encoding) {
            (TypedDeliveryTarget::View(target), TypedDeliveryEncoding::CanonicalJsonFile) => {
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
            (
                TypedDeliveryTarget::Environment(name),
                TypedDeliveryEncoding::JsonEnvironmentUtf8,
            ) => {
                let encoded = encode_process_environment_value(&json)
                    .map_err(TypedInputDeliveryError::EnvironmentEncoding)?;
                prepared
                    .environment
                    .insert(name.as_str().to_owned(), encoded);
            }
            _ => {
                return Err(TypedInputDeliveryError::IncompatibleValueKind {
                    source: delivery.source.clone(),
                    expected: "an invocation JSON file or scalar environment delivery",
                });
            }
        }
        prepared.provenance.push(delivery.clone());
    }
    Ok(prepared)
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
    /// A value did not exist as an immutable file, so it cannot be stdin.
    StdinMustBeFile,
    /// A declaration named a source value that does not match its slot/value.
    SourceMismatch {
        declared: ValueSource,
        supplied: ValueSource,
    },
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
            Self::StdinMustBeFile => f.write_str("typed stdin requires an immutable file value"),
            Self::SourceMismatch { declared, supplied } => write!(
                f,
                "typed input declares source '{declared}' but was supplied '{supplied}'"
            ),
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
pub fn prepare_typed_inputs<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    declarations: &[TypedInput],
    stdin_declaration: Option<&TypedStdin>,
    supplied: &[VerifiedTypedValue],
    existing_environment: &BTreeMap<String, String>,
    secret_names: &[EnvironmentVariableName],
    existing_input_targets: &[ViewPath],
) -> Result<PreparedTypedInputs, TypedInputDeliveryError> {
    let values = index_supplied_values(supplied)?;
    validate_typed_input_preflight(
        declarations,
        stdin_declaration,
        &values,
        existing_environment,
        secret_names,
        existing_input_targets,
    )?;
    let mut result = PreparedTypedInputs::default();
    for declaration in declarations {
        let source = match &declaration.source {
            InputValueSource::Semantic(source) => source,
            InputValueSource::Evidence(_) => {
                return Err(TypedInputDeliveryError::EvidenceSourceUnsupported);
            }
        };
        let value = values
            .get(source)
            .copied()
            .ok_or_else(|| TypedInputDeliveryError::MissingSource(source.clone()))?;
        if value.source() != source {
            return Err(TypedInputDeliveryError::SourceMismatch {
                declared: source.clone(),
                supplied: value.source().clone(),
            });
        }

        materialize_typed_delivery(content, source, value, &declaration.delivery, &mut result)?;
    }

    if let Some(stdin_declaration) = stdin_declaration {
        let source = &stdin_declaration.source;
        let value = values
            .get(source)
            .copied()
            .ok_or_else(|| TypedInputDeliveryError::MissingSource(source.clone()))?;
        let VerifiedTypedValueKind::File(digest) = value.kind() else {
            return Err(TypedInputDeliveryError::StdinMustBeFile);
        };
        result.stdin = Some(*digest);
        result.provenance.push(TypedDeliveryProvenance {
            source: source.clone(),
            record: value.provenance(),
            semantic_content: *digest,
            target: TypedDeliveryTarget::Stdin,
            encoding: TypedDeliveryEncoding::StdinFile,
        });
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
    stdin_declaration: Option<&TypedStdin>,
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
    if let Some(stdin) = stdin_declaration {
        let value = lookup_value(values, &stdin.source)?;
        if !matches!(value.kind(), VerifiedTypedValueKind::File(_)) {
            return Err(TypedInputDeliveryError::StdinMustBeFile);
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
    encode_process_environment_value(json).map_err(TypedInputDeliveryError::EnvironmentEncoding)?;
    Ok(())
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
            let VerifiedTypedValueKind::Json { value: json, .. } = value.kind() else {
                return Err(TypedInputDeliveryError::IncompatibleValueKind {
                    source: source.clone(),
                    expected: "a constrained JSON scalar for environment delivery",
                });
            };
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

fn check_provenance(
    source: &ValueSource,
    provenance: RecordId,
) -> Result<(), TypedInputDeliveryError> {
    let required = match source {
        ValueSource::Invocation(_) => RecordKind::InvocationValues,
        ValueSource::Visit(_) => RecordKind::LoopVisit,
        ValueSource::Resolution(_) => RecordKind::ActivationResolution,
    };
    if provenance.kind() == required {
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
    use giwri_grammar::Name;
    use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore};

    fn store() -> ContentStore<AssumedDurable<MemoryObjectStore>> {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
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
        TypedInput::from_authored(
            &toml::Value::Table(toml::from_str(text).expect("typed input table parses")),
            "input",
        )
        .expect("typed input declaration parses")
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
        let declaration = typed_input("from = 'invocation.model_tier'\nenv = 'MODEL_TIER'");

        let prepared = prepare_typed_inputs(
            &content,
            &[declaration],
            None,
            &[value],
            &BTreeMap::new(),
            &[],
            &[],
        )
        .expect("the semantic scalar is prepared");

        assert_eq!(prepared.environment().get("MODEL_TIER").unwrap(), "déjà 🧪");
        assert!(prepared.view_scopes().is_empty());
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
        let value = VerifiedTypedValue::json(source.clone(), provenance, json, JsonShape::Any)
            .expect("opaque JSON remains a valid semantic value");
        let declaration = typed_input(
            "from = 'review.assessment'\ntarget = '/in/assessment.json'\naccess = 'read'",
        );

        let prepared = prepare_typed_inputs(
            &content,
            &[declaration],
            None,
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
    }

    #[test]
    fn file_and_tree_values_use_existing_view_and_private_stdin_representations() {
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
        let declaration = typed_input("from = 'review.plan'\ntarget = '/in/plan'\naccess = 'read'");
        let stdin = TypedStdin {
            source: source.clone(),
        };

        let prepared = prepare_typed_inputs(
            &content,
            &[declaration],
            Some(&stdin),
            &[file_value],
            &BTreeMap::new(),
            &[],
            &[],
        )
        .expect("file delivery uses both the view and private stdin paths");

        assert_eq!(prepared.stdin(), Some(file_digest));
        assert_eq!(prepared.view_scopes().len(), 1);
        assert_eq!(prepared.provenance().len(), 2);
        assert!(
            prepared
                .provenance()
                .iter()
                .all(|reference| reference.record() == provenance && reference.source() == &source)
        );
        assert!(prepared.provenance().iter().any(|reference| {
            reference.target() == &TypedDeliveryTarget::Stdin
                && reference.encoding() == TypedDeliveryEncoding::StdinFile
        }));

        let tree_source = ValueSource::parse("visit.plan").expect("typed source parses");
        let tree_digest = ContentDigest::compute(DigestDomain::Tree, b"tree");
        let tree = VerifiedTypedValue::tree(
            tree_source.clone(),
            RecordId::generate(RecordKind::LoopVisit),
            tree_digest,
        )
        .expect("visit carry is an immutable tree");
        let tree_input = typed_input("from = 'visit.plan'\ntarget = '/in/tree'\naccess = 'read'");
        let prepared = prepare_typed_inputs(
            &content,
            &[tree_input],
            None,
            &[tree],
            &BTreeMap::new(),
            &[],
            &[],
        )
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
                None,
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
                None,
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
                None,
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
                None,
                &[value, other],
                &BTreeMap::new(),
                &[],
                &[],
            ),
            Err(TypedInputDeliveryError::DestinationCollision { .. })
        ));
    }

    #[test]
    fn incompatible_kinds_shapes_provenance_and_stdin_are_rejected() {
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
                None,
                std::slice::from_ref(&object),
                &BTreeMap::new(),
                &[],
                &[],
            ),
            Err(TypedInputDeliveryError::IncompatibleValueKind { .. })
        ));
        let stdin = TypedStdin { source };
        assert_eq!(
            prepare_typed_inputs(
                &content,
                &[],
                Some(&stdin),
                &[object],
                &BTreeMap::new(),
                &[],
                &[],
            ),
            Err(TypedInputDeliveryError::StdinMustBeFile)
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
                None,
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
                None,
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
                None,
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
        let missing_stdin = TypedStdin {
            source: source("visit.plan"),
        };

        assert!(matches!(
            prepare_typed_inputs(
                &content,
                &[input],
                Some(&missing_stdin),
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
