//! Pure admission of typed, named invocation values before any CAS write.
//!
//! The effective value of each declaration is chosen once from the invocation
//! or its pinned default. Its canonical JSON bytes and typed digest are then
//! immutable inputs to `GraphInstance` identity. A caller may preserve those
//! bytes only after the entire set has passed validation.

use giwri_domain::{CanonicalJson, ContentDigest, DigestDomain};
use giwri_grammar::{ArgumentDefinition, JsonShape, JsonShapeViolation, Name};
use giwri_store::{ContentStore, PhysicalObjectStore, StoreResult};
use std::collections::BTreeMap;
use std::fmt;

/// A declared JSON argument and its optional authored default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgumentDeclaration {
    shape: Option<JsonShape>,
    default_bytes: Option<Vec<u8>>,
}

impl ArgumentDeclaration {
    /// Validate an authored default against the same shape used at invocation.
    ///
    /// # Errors
    ///
    /// Returns the shape violation when a default does not satisfy its own
    /// declaration. A missing default means the argument is required.
    pub fn new(
        shape: Option<JsonShape>,
        default: Option<CanonicalJson>,
    ) -> Result<Self, JsonShapeViolation> {
        if let (Some(shape), Some(default)) = (&shape, &default) {
            shape.validate(default)?;
        }
        Ok(Self {
            shape,
            default_bytes: default.map(|value| value.to_canonical_bytes()),
        })
    }

    #[must_use]
    pub const fn shape(&self) -> Option<&JsonShape> {
        self.shape.as_ref()
    }

    #[must_use]
    pub fn default_bytes(&self) -> Option<&[u8]> {
        self.default_bytes.as_deref()
    }
}

impl TryFrom<&ArgumentDefinition> for ArgumentDeclaration {
    type Error = JsonShapeViolation;

    fn try_from(authored: &ArgumentDefinition) -> Result<Self, Self::Error> {
        Self::new(authored.shape.clone(), authored.default.clone())
    }
}

/// Whether one effective value was provided or came from its pinned default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvocationValueOrigin {
    Provided,
    Default,
}

impl InvocationValueOrigin {
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Provided => "provided",
            Self::Default => "default",
        }
    }

    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        match value {
            "provided" => Some(Self::Provided),
            "default" => Some(Self::Default),
            _ => None,
        }
    }
}

/// One exact semantic JSON value admitted for a named argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveInvocationValue {
    name: Name,
    origin: InvocationValueOrigin,
    digest: ContentDigest,
    canonical_bytes: Vec<u8>,
}

impl EffectiveInvocationValue {
    #[must_use]
    pub const fn name(&self) -> &Name {
        &self.name
    }

    #[must_use]
    pub const fn origin(&self) -> InvocationValueOrigin {
        self.origin
    }

    #[must_use]
    pub const fn digest(&self) -> ContentDigest {
        self.digest
    }

    #[must_use]
    pub fn canonical_bytes(&self) -> &[u8] {
        &self.canonical_bytes
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            (
                "digest".to_owned(),
                CanonicalJson::string(self.digest.to_string()),
            ),
            ("name".to_owned(), CanonicalJson::string(self.name.as_str())),
            (
                "origin".to_owned(),
                CanonicalJson::string(self.origin.keyword()),
            ),
        ])
    }
}

/// Why a complete invocation cannot be admitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvocationValuesError {
    UnknownArgument(Name),
    MissingRequiredArgument(Name),
    ShapeViolation {
        name: Name,
        violation: JsonShapeViolation,
    },
}

impl fmt::Display for InvocationValuesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownArgument(name) => write!(f, "unknown invocation argument '{name}'"),
            Self::MissingRequiredArgument(name) => {
                write!(f, "missing required invocation argument '{name}'")
            }
            Self::ShapeViolation { name, violation } => {
                write!(
                    f,
                    "invocation argument '{name}' violates its JSON shape: {violation:?}"
                )
            }
        }
    }
}

impl std::error::Error for InvocationValuesError {}

/// The fully validated, deterministic effective invocation value set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvocationValues {
    values: Vec<EffectiveInvocationValue>,
}

impl InvocationValues {
    /// Rebuild a previously admitted invocation set from its pinned canonical
    /// values. Resume uses this rather than consulting current defaults.
    ///
    /// The caller must additionally compare the resulting digests to the
    /// effective configuration and `InvocationValues` record that named them.
    ///
    /// # Errors
    ///
    /// Refuses unknown, missing, or shape-invalid pinned values.
    pub fn from_pinned(
        declarations: &BTreeMap<Name, ArgumentDeclaration>,
        pinned: &BTreeMap<Name, (InvocationValueOrigin, CanonicalJson)>,
    ) -> Result<Self, InvocationValuesError> {
        if let Some(unknown) = pinned.keys().find(|name| !declarations.contains_key(*name)) {
            return Err(InvocationValuesError::UnknownArgument(unknown.clone()));
        }
        let mut values = Vec::with_capacity(declarations.len());
        for (name, declaration) in declarations {
            let (origin, value) = pinned
                .get(name)
                .ok_or_else(|| InvocationValuesError::MissingRequiredArgument(name.clone()))?;
            validate_argument_shape(name, declaration, value)?;
            let canonical_bytes = value.to_canonical_bytes();
            values.push(EffectiveInvocationValue {
                name: name.clone(),
                origin: *origin,
                digest: ContentDigest::compute(DigestDomain::JsonValue, &canonical_bytes),
                canonical_bytes,
            });
        }
        Ok(Self { values })
    }

    /// Resolve every declaration before any value is preserved or any
    /// `GraphInstance` fact becomes authoritative.
    ///
    /// # Errors
    ///
    /// Refuses unknown, missing, and out-of-shape values. A map cannot encode
    /// duplicate names; CLI duplicate detection must precede map construction.
    ///
    /// # Panics
    ///
    /// Only if a declaration's private canonical default bytes are corrupted
    /// after construction; its constructor always writes parseable bytes.
    pub fn resolve(
        declarations: &BTreeMap<Name, ArgumentDeclaration>,
        provided: &BTreeMap<Name, CanonicalJson>,
    ) -> Result<Self, InvocationValuesError> {
        if let Some(unknown) = provided
            .keys()
            .find(|name| !declarations.contains_key(*name))
        {
            return Err(InvocationValuesError::UnknownArgument(unknown.clone()));
        }

        let mut values = Vec::with_capacity(declarations.len());
        for (name, declaration) in declarations {
            let (value, origin) = if let Some(value) = provided.get(name) {
                (value.clone(), InvocationValueOrigin::Provided)
            } else if let Some(bytes) = declaration.default_bytes() {
                (
                    CanonicalJson::parse(bytes)
                        .expect("a declaration stores canonical default bytes"),
                    InvocationValueOrigin::Default,
                )
            } else {
                return Err(InvocationValuesError::MissingRequiredArgument(name.clone()));
            };
            validate_argument_shape(name, declaration, &value)?;
            let canonical_bytes = value.to_canonical_bytes();
            values.push(EffectiveInvocationValue {
                name: name.clone(),
                origin,
                digest: ContentDigest::compute(DigestDomain::JsonValue, &canonical_bytes),
                canonical_bytes,
            });
        }
        Ok(Self { values })
    }

    #[must_use]
    pub fn values(&self) -> &[EffectiveInvocationValue] {
        &self.values
    }

    #[must_use]
    pub fn get(&self, name: &Name) -> Option<&EffectiveInvocationValue> {
        self.values.iter().find(|value| value.name() == name)
    }

    /// The sorted value references and origins included in effective
    /// `GraphInstance` configuration identity.
    #[must_use]
    pub fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::array(
            self.values
                .iter()
                .map(EffectiveInvocationValue::to_canonical_value),
        )
    }

    /// Preserve every already-validated JSON value before a run root refers
    /// to it. Repeated values converge on their typed content identity.
    ///
    /// # Errors
    ///
    /// Returns the first storage failure; no `GraphInstance` admission is
    /// performed here.
    pub fn preserve<P: PhysicalObjectStore>(&self, store: &ContentStore<P>) -> StoreResult<()> {
        for value in &self.values {
            store.preserve(DigestDomain::JsonValue, value.canonical_bytes())?;
        }
        Ok(())
    }
}

fn validate_argument_shape(
    name: &Name,
    declaration: &ArgumentDeclaration,
    value: &CanonicalJson,
) -> Result<(), InvocationValuesError> {
    if let Some(shape) = declaration.shape()
        && let Err(violation) = shape.validate(value)
    {
        return Err(InvocationValuesError::ShapeViolation {
            name: name.clone(),
            violation,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    fn tier() -> ArgumentDeclaration {
        ArgumentDeclaration::new(
            Some(JsonShape::Enum {
                values: BTreeSet::from(["mid".to_owned(), "high".to_owned()]),
            }),
            Some(CanonicalJson::string("mid")),
        )
        .unwrap()
    }

    #[test]
    fn authored_argument_reaches_the_same_admission_validator() {
        let table = toml::Value::Table(
            toml::from_str(
                "kind = 'json'\nshape = { type = 'integer', min = 1, max = 10 }\ndefault = 5",
            )
            .unwrap(),
        );
        let authored = ArgumentDefinition::from_authored(&table, "ritual.argument.rounds").unwrap();
        let declaration = ArgumentDeclaration::try_from(&authored).unwrap();
        let values = InvocationValues::resolve(
            &BTreeMap::from([(name("rounds"), declaration)]),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(values.values()[0].canonical_bytes(), b"5");
        assert_eq!(values.values()[0].origin(), InvocationValueOrigin::Default);
    }

    #[test]
    fn defaults_and_overrides_have_distinct_origins_and_canonical_identities() {
        let declarations = BTreeMap::from([(name("model_tier"), tier())]);
        let defaulted = InvocationValues::resolve(&declarations, &BTreeMap::new()).unwrap();
        let provided = InvocationValues::resolve(
            &declarations,
            &BTreeMap::from([(name("model_tier"), CanonicalJson::string("mid"))]),
        )
        .unwrap();
        assert_eq!(
            defaulted.values()[0].digest(),
            provided.values()[0].digest()
        );
        assert_eq!(
            defaulted.values()[0].origin(),
            InvocationValueOrigin::Default
        );
        assert_eq!(
            provided.values()[0].origin(),
            InvocationValueOrigin::Provided
        );
        assert_ne!(
            defaulted.to_canonical_value(),
            provided.to_canonical_value()
        );
    }

    #[test]
    fn unknown_missing_and_wrong_shape_refuse_before_preservation() {
        let declarations = BTreeMap::from([(
            name("rounds"),
            ArgumentDeclaration::new(Some(JsonShape::Integer { min: 1, max: 10 }), None).unwrap(),
        )]);
        assert!(matches!(
            InvocationValues::resolve(&declarations, &BTreeMap::new()),
            Err(InvocationValuesError::MissingRequiredArgument(_))
        ));
        assert!(matches!(
            InvocationValues::resolve(
                &declarations,
                &BTreeMap::from([(name("unknown"), CanonicalJson::integer(1))]),
            ),
            Err(InvocationValuesError::UnknownArgument(_))
        ));
        assert!(matches!(
            InvocationValues::resolve(
                &declarations,
                &BTreeMap::from([(name("rounds"), CanonicalJson::integer(11))]),
            ),
            Err(InvocationValuesError::ShapeViolation { .. })
        ));
        assert!(
            ArgumentDeclaration::new(
                Some(JsonShape::Integer { min: 1, max: 10 }),
                Some(CanonicalJson::integer(11)),
            )
            .is_err()
        );
    }

    #[test]
    fn pinned_invocation_values_reject_unknown_missing_and_out_of_shape_data() {
        assert_eq!(InvocationValueOrigin::of_keyword("unknown"), None);

        let declarations = BTreeMap::from([(
            name("rounds"),
            ArgumentDeclaration::new(Some(JsonShape::Integer { min: 1, max: 10 }), None).unwrap(),
        )]);
        assert!(matches!(
            InvocationValues::from_pinned(
                &declarations,
                &BTreeMap::from([(
                    name("extra"),
                    (InvocationValueOrigin::Provided, CanonicalJson::integer(2)),
                )]),
            ),
            Err(InvocationValuesError::UnknownArgument(_))
        ));
        assert!(matches!(
            InvocationValues::from_pinned(&declarations, &BTreeMap::new()),
            Err(InvocationValuesError::MissingRequiredArgument(_))
        ));
        assert!(matches!(
            InvocationValues::from_pinned(
                &declarations,
                &BTreeMap::from([(
                    name("rounds"),
                    (InvocationValueOrigin::Provided, CanonicalJson::integer(11)),
                )]),
            ),
            Err(InvocationValuesError::ShapeViolation { .. })
        ));

        let pinned = InvocationValues::from_pinned(
            &declarations,
            &BTreeMap::from([(
                name("rounds"),
                (InvocationValueOrigin::Default, CanonicalJson::integer(7)),
            )]),
        )
        .expect("a correctly shaped pinned argument restores");
        assert_eq!(pinned.values()[0].canonical_bytes(), b"7");
        assert_eq!(pinned.values()[0].origin(), InvocationValueOrigin::Default);
    }
}
