//! What a named Runtime *requires* of the engine's private secret authority,
//! and the form in which the payload receives it.
//!
//! `docs/runtime-environment-and-secret-semantics.md` §8 draws the line this
//! module implements:
//!
//! > A Runtime may declare named secret requirements. The definition names a
//! > secret reference/requirement and a delivery adapter; it does not contain
//! > the secret value.
//!
//! Everything here is therefore a *name*: which credential this environment
//! needs, and how the process is handed it. A secret **value** has no
//! representation on this surface at all — not an optional key, not an inline
//! literal, not an escape hatch — so it cannot reach an authored document, the
//! normalized record digested from it, or the Runtime-definition identity taken
//! over that record. That is a structural property of the type, not a check
//! performed somewhere.
//!
//! # The two V1 delivery adapters
//!
//! §8 names exactly two first adapters, and this module implements exactly
//! those two:
//!
//! - **environment variable** — the value becomes one process-environment
//!   variable, named by the author;
//! - **ephemeral file** — the value is written to a file the engine creates,
//!   named by the author.
//!
//! Anonymous-memory delivery (`memfd`/file-descriptor passing) is §8's
//! deliberately deferred third adapter. Nothing here assumes it exists.
//!
//! # Why the file adapter names a leaf, not a path
//!
//! §8.0 makes the ephemeral file's *placement* a law rather than an authoring
//! choice: it lives on a GIWRI-created private facility, outside every declared
//! scope, outside the project and engine-private roots, and unreachable by the
//! alias walk. An author who could write an absolute path could place a secret
//! inside a declared scope and defeat the law by writing a document. So the
//! author names the file — one path component and no separator — and GIWRI owns
//! the directory it lands in. The exact path convention within the law is
//! explicitly left open by the design document, and this is the convention that
//! keeps the law enforceable by construction.

use std::fmt;
use unicode_normalization::is_nfc;

/// Why an authored environment-variable name cannot name a process-environment
/// variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvironmentVariableNameError {
    Empty,
    /// A character outside `A-Z`, `a-z`, `0-9`, and `_`.
    ///
    /// The accepted set is deliberately the portable one: `=` and NUL cannot
    /// appear in an environment-variable name at all, and everything else
    /// outside this set varies by shell and by libc.
    NonPortableCharacter,
    /// A leading digit, which no portable environment-variable name carries.
    LeadingDigit,
}

impl fmt::Display for EnvironmentVariableNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("environment-variable name must not be empty"),
            Self::NonPortableCharacter => f.write_str(
                "environment-variable name must use only ASCII letters, digits, and '_'",
            ),
            Self::LeadingDigit => {
                f.write_str("environment-variable name must not start with a digit")
            }
        }
    }
}

impl std::error::Error for EnvironmentVariableNameError {}

/// The name of one process-environment variable a secret is delivered as.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EnvironmentVariableName(String);

impl EnvironmentVariableName {
    /// Creates the variable name after validating its portable form.
    ///
    /// # Errors
    ///
    /// Returns [`EnvironmentVariableNameError`] when `value` is empty, starts
    /// with a digit, or holds any character outside the portable set.
    pub fn new(value: impl Into<String>) -> Result<Self, EnvironmentVariableNameError> {
        let value = value.into();
        if value.is_empty() {
            return Err(EnvironmentVariableNameError::Empty);
        }
        if !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return Err(EnvironmentVariableNameError::NonPortableCharacter);
        }
        if value.as_bytes()[0].is_ascii_digit() {
            return Err(EnvironmentVariableNameError::LeadingDigit);
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EnvironmentVariableName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Why an authored ephemeral-secret file name cannot name a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretFileNameError {
    Empty,
    /// A `/`, which would let the author choose placement rather than a name.
    Separator,
    /// `.` or `..`, which name a directory rather than a file within one.
    RelativeComponent,
    ControlCharacter,
    Whitespace,
    NotNormalized,
}

impl fmt::Display for SecretFileNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("secret file name must not be empty"),
            Self::Separator => f.write_str(
                "secret file name must be one path component; GIWRI owns where the file is placed",
            ),
            Self::RelativeComponent => {
                f.write_str("secret file name must not be '.' or '..'")
            }
            Self::ControlCharacter => {
                f.write_str("secret file name must not contain control characters")
            }
            Self::Whitespace => f.write_str("secret file name must not contain whitespace"),
            Self::NotNormalized => f.write_str(
                "secret file name must already be Unicode NFC; GIWRI does not normalize authored text",
            ),
        }
    }
}

impl std::error::Error for SecretFileNameError {}

/// The name of the ephemeral file a secret is delivered in.
///
/// One path component. The directory is GIWRI's, per §8.0's placement law.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SecretFileName(String);

impl SecretFileName {
    /// Creates the file name after validating that it names a file and not a
    /// placement.
    ///
    /// # Errors
    ///
    /// Returns [`SecretFileNameError`] when `value` is empty, holds a `/`, is a
    /// relative component, holds control characters or whitespace, or is not
    /// already Unicode NFC.
    pub fn new(value: impl Into<String>) -> Result<Self, SecretFileNameError> {
        let value = value.into();
        if value.is_empty() {
            return Err(SecretFileNameError::Empty);
        }
        if value.contains('/') {
            return Err(SecretFileNameError::Separator);
        }
        if value == "." || value == ".." {
            return Err(SecretFileNameError::RelativeComponent);
        }
        if value.chars().any(char::is_control) {
            return Err(SecretFileNameError::ControlCharacter);
        }
        if value.chars().any(char::is_whitespace) {
            return Err(SecretFileNameError::Whitespace);
        }
        if !is_nfc(&value) {
            return Err(SecretFileNameError::NotNormalized);
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SecretFileName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// How one required secret reaches the payload.
///
/// The vocabulary is closed at the two adapters §8 names first. Widening it is
/// a schema-version change, exactly as widening the capability vocabulary is:
/// a delivery form is part of the environment contract a Runtime's identity is
/// taken over, so an unrecognized one cannot be tolerated and ignored.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SecretDelivery {
    /// One process-environment variable of the given name.
    Environment(EnvironmentVariableName),
    /// One ephemeral file of the given name, in the engine-owned secret
    /// directory §8.0 governs.
    File(SecretFileName),
}

impl SecretDelivery {
    /// The stable keyword this delivery form is authored and recorded as.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Environment(_) => "env",
            Self::File(_) => "file",
        }
    }

    /// The name the author gave the variable or the file.
    ///
    /// This is a *target* name and never a value: it says where in the process
    /// the secret appears, not what the secret is.
    #[must_use]
    pub fn target(&self) -> &str {
        match self {
            Self::Environment(variable) => variable.as_str(),
            Self::File(file) => file.as_str(),
        }
    }
}

impl fmt::Display for SecretDelivery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} = \"{}\"", self.keyword(), self.target())
    }
}

/// The companion process-environment variable that tells a payload where the
/// file-delivered secret `reference` was placed.
///
/// §8.0 makes the placement GIWRI's decision rather than the author's, so the
/// path cannot be authored and the payload cannot know it unless it is told.
/// The variable is `GIWRI_SECRET_FILE_<REFERENCE>`: the requirement's own
/// reference, upper-cased, with every character that cannot appear in a
/// portable variable name replaced by `_`.
///
/// That canonicalization is deliberately lossy and therefore **not injective**
/// — a reference is an authored [`crate::name::Name`], which admits far more
/// than a variable name does, so `model-prod` and `model_prod` are two
/// references and one variable. This function is the single statement of the
/// mapping: the authored surface refuses a Runtime whose file-delivered
/// secrets collide under it (see `RuntimeDefinition`'s parse), and delivery
/// names the variable through this same function, so no second spelling of the
/// rule can drift from the one validation enforced.
#[must_use]
pub fn secret_path_variable(reference: &str) -> String {
    let mut name = String::from("GIWRI_SECRET_FILE_");
    for character in reference.chars() {
        if character.is_ascii_alphanumeric() {
            name.extend(character.to_uppercase());
        } else {
            name.push('_');
        }
    }
    name
}

/// One secret a named Runtime requires, and the adapter it is delivered
/// through.
///
/// `reference` is the engine-private secret the Runtime needs — a name the
/// engine's own secret authority interprets, never a workflow value and never
/// routable through ordinary dataflow. `delivery` is how the resolved value
/// reaches the process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretRequirement {
    /// Which secret the engine must resolve.
    pub reference: crate::name::Name,
    /// How the resolved value reaches the payload.
    pub delivery: SecretDelivery,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The portable environment-variable form, and every way of missing it.
    #[test]
    fn an_environment_variable_name_is_portable_or_refused() {
        assert_eq!(
            EnvironmentVariableName::new("OPENAI_API_KEY")
                .expect("an ordinary variable name")
                .as_str(),
            "OPENAI_API_KEY"
        );
        assert_eq!(
            EnvironmentVariableName::new("_private")
                .unwrap()
                .to_string(),
            "_private"
        );
        assert_eq!(
            EnvironmentVariableName::new("TOKEN2").unwrap().as_str(),
            "TOKEN2"
        );

        assert_eq!(
            EnvironmentVariableName::new(""),
            Err(EnvironmentVariableNameError::Empty)
        );
        assert_eq!(
            EnvironmentVariableName::new("2TOKEN"),
            Err(EnvironmentVariableNameError::LeadingDigit)
        );
        for rejected in ["API-KEY", "API KEY", "API=KEY", "APIKÉY"] {
            assert_eq!(
                EnvironmentVariableName::new(rejected),
                Err(EnvironmentVariableNameError::NonPortableCharacter),
                "{rejected} is not a portable environment-variable name"
            );
        }

        for error in [
            EnvironmentVariableNameError::Empty,
            EnvironmentVariableNameError::NonPortableCharacter,
            EnvironmentVariableNameError::LeadingDigit,
        ] {
            assert!(error.to_string().contains("environment-variable name"));
            assert!(!format!("{error:?}").is_empty());
        }
    }

    /// The file adapter names a file, never a placement: a separator, a
    /// relative component, or anything unspellable is refused, so no authored
    /// document can put a secret file where §8.0 forbids one.
    #[test]
    fn a_secret_file_name_names_one_component_or_is_refused() {
        assert_eq!(
            SecretFileName::new("github-token")
                .expect("an ordinary file name")
                .as_str(),
            "github-token"
        );
        assert_eq!(SecretFileName::new("token").unwrap().to_string(), "token");

        assert_eq!(SecretFileName::new(""), Err(SecretFileNameError::Empty));
        assert_eq!(
            SecretFileName::new("/run/secrets/github"),
            Err(SecretFileNameError::Separator),
            "an absolute path would let a document choose placement"
        );
        assert_eq!(
            SecretFileName::new("../../etc/shadow"),
            Err(SecretFileNameError::Separator)
        );
        assert_eq!(
            SecretFileName::new(".."),
            Err(SecretFileNameError::RelativeComponent)
        );
        assert_eq!(
            SecretFileName::new("."),
            Err(SecretFileNameError::RelativeComponent)
        );
        assert_eq!(
            SecretFileName::new("to\u{0}ken"),
            Err(SecretFileNameError::ControlCharacter)
        );
        assert_eq!(
            SecretFileName::new("api token"),
            Err(SecretFileNameError::Whitespace)
        );
        assert_eq!(
            SecretFileName::new("cafe\u{301}"),
            Err(SecretFileNameError::NotNormalized)
        );

        for error in [
            SecretFileNameError::Empty,
            SecretFileNameError::Separator,
            SecretFileNameError::RelativeComponent,
            SecretFileNameError::ControlCharacter,
            SecretFileNameError::Whitespace,
            SecretFileNameError::NotNormalized,
        ] {
            assert!(error.to_string().contains("secret file name"));
            assert!(!format!("{error:?}").is_empty());
        }
    }

    /// A delivery states its adapter and its target name, and nothing else: a
    /// requirement carries no place for a value to sit.
    #[test]
    fn a_delivery_states_its_adapter_and_target_and_carries_no_value() {
        let environment =
            SecretDelivery::Environment(EnvironmentVariableName::new("OPENAI_API_KEY").unwrap());
        assert_eq!(environment.keyword(), "env");
        assert_eq!(environment.target(), "OPENAI_API_KEY");
        assert_eq!(environment.to_string(), "env = \"OPENAI_API_KEY\"");

        let file = SecretDelivery::File(SecretFileName::new("github-token").unwrap());
        assert_eq!(file.keyword(), "file");
        assert_eq!(file.target(), "github-token");
        assert_eq!(file.to_string(), "file = \"github-token\"");

        assert_ne!(environment, file);
        assert!(environment < file || file < environment);

        let requirement = SecretRequirement {
            reference: crate::name::Name::new("agent-api").unwrap(),
            delivery: environment.clone(),
        };
        assert_eq!(requirement.clone(), requirement);
        // The whole of a requirement is two names. `Debug` can therefore only
        // ever render names, which is what makes it safe to log.
        let rendered = format!("{requirement:?}");
        assert!(rendered.contains("agent-api"));
        assert!(rendered.contains("OPENAI_API_KEY"));
    }

    /// The companion variable is derived from the reference and from nothing
    /// else, and the derivation is lossy: distinct references can name one
    /// variable, which is exactly why the authored surface refuses a Runtime
    /// whose file deliveries collide under it.
    #[test]
    fn a_companion_path_variable_is_derived_from_the_reference_and_is_not_injective() {
        assert_eq!(
            secret_path_variable("agent-api"),
            "GIWRI_SECRET_FILE_AGENT_API"
        );
        assert_eq!(secret_path_variable("github"), "GIWRI_SECRET_FILE_GITHUB");
        assert_eq!(secret_path_variable("a.b-c"), "GIWRI_SECRET_FILE_A_B_C");
        assert_eq!(
            secret_path_variable("model-prod"),
            secret_path_variable("model_prod"),
            "the mapping is not injective, and the authored surface is what makes that safe"
        );
    }
}
