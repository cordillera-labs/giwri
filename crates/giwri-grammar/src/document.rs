//! The Ritual root document: three independently normalized domains, and the
//! one authored constant that says which surface they are written against.
//!
//! The domains are separate types because the table boundary *is* the domain
//! boundary. No key straddles them, descriptive metadata cannot reach the
//! functional definition, and the fault overlay carries its own lineage.
//!
//! An author declares one version, `giwri_schema`, and this module's table
//! maps it to the per-domain schema versions the engine actually applies. One
//! authored constant cannot name an invalid combination of domain versions,
//! and the domains still version separately underneath it.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::fault_overlay::FaultOverlay;
use crate::name::Name;
use crate::reader::{Result, TableReader, ValueReader, parse_document};
use crate::ritual::{ConsumerRitual, Ritual};
use crate::vocabulary::documents::SCHEMA_KEY;
use crate::vocabulary::ritual_document::document;
use std::fmt;

/// The authored `giwri_schema` this build executes, and the one it only
/// validates.
///
/// Defined once, with the rest of the authored grammar, in
/// [`crate::vocabulary::documents`]; re-exported here because the surface
/// version is a fact about this module's schema table as much as about the
/// grammar, and every existing caller reads it at this path.
pub use crate::vocabulary::documents::{CONSUMER_SCHEMA_VERSION, SCHEMA_VERSION};

/// Error returned when an authored surface version is not a V1 semver
/// version string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaVersionError {
    /// Not exactly three dot-separated components.
    ComponentCount,
    EmptyComponent,
    NonDecimalComponent,
    LeadingZero,
    ComponentOutOfRange,
}

impl fmt::Display for SchemaVersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ComponentCount => {
                f.write_str("schema version must be written as '<major>.<minor>.<patch>'")
            }
            Self::EmptyComponent => f.write_str("schema version component must not be empty"),
            Self::NonDecimalComponent => {
                f.write_str("schema version component must be decimal digits only")
            }
            Self::LeadingZero => {
                f.write_str("schema version component must not carry a leading zero")
            }
            Self::ComponentOutOfRange => {
                f.write_str("schema version component does not fit a 64-bit number")
            }
        }
    }
}

impl std::error::Error for SchemaVersionError {}

/// The semantic version of one authored surface.
///
/// The accepted spelling is deliberately narrow: exactly three decimal
/// components, no leading zeros, and none of semver's pre-release or build
/// suffixes. A surface version is a coordination fact between an author and a
/// build, so every version has exactly one spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SchemaVersion {
    /// Parses `<major>.<minor>.<patch>`.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaVersionError`] when `text` is not exactly three
    /// dot-separated decimal components without leading zeros.
    pub fn new(text: &str) -> std::result::Result<Self, SchemaVersionError> {
        let components: Vec<&str> = text.split('.').collect();
        let [major, minor, patch] = components.as_slice() else {
            return Err(SchemaVersionError::ComponentCount);
        };
        Ok(Self {
            major: component(major)?,
            minor: component(minor)?,
            patch: component(patch)?,
        })
    }
}

fn component(text: &str) -> std::result::Result<u64, SchemaVersionError> {
    if text.is_empty() {
        return Err(SchemaVersionError::EmptyComponent);
    }
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(SchemaVersionError::NonDecimalComponent);
    }
    if text.len() > 1 && text.starts_with('0') {
        return Err(SchemaVersionError::LeadingZero);
    }
    text.parse()
        .map_err(|_| SchemaVersionError::ComponentOutOfRange)
}

impl fmt::Display for SchemaVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The per-domain schema versions one authored `giwri_schema` selects.
///
/// The domains still version separately — a `giwri_schema` bump may move one
/// domain and leave the others exactly where they were — but an author never
/// spells the combination, so no document can name a combination this build
/// does not implement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DomainSchemas {
    /// The `[ritual]` domain, and with it the Ritual root document surface.
    pub ritual: SchemaVersion,
    /// The `[fault_overlay]` domain, which has its own lineage.
    pub fault_overlay: SchemaVersion,
    /// The `giwri.toml` project configuration surface.
    pub project: SchemaVersion,
}

/// Every authored `giwri_schema` this build accepts, and the per-domain
/// schema versions each one selects.
///
/// This table is the only statement of the mapping. Rows are append-only
/// history: a published row's domain versions are frozen, because they are
/// what already-computed normalized identities were taken under. Adding a row
/// is how a new authored constant enters, and a row that moves only one
/// domain leaves every other domain's identities byte-identical by
/// construction.
///
/// The table is history, not an acceptance list: it records what each
/// published constant selected. A build executes exactly the row
/// [`SCHEMA_VERSION`] names — see [`read_schema_version`] — and validates the
/// newest, see [`ConsumerRitualDocument`].
const SCHEMA_TABLE: &[(&str, DomainSchemas)] = &[
    (
        "0.0.1",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
        },
    ),
    // `ambiguous_retry` and the closed capability vocabulary move the Ritual
    // surface; project bindings move the project surface. The overlay surface
    // is untouched by both, so its version deliberately stays where it was —
    // which is the domain-isolation property this table exists to provide,
    // demonstrated rather than merely asserted.
    (
        "0.1.0",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 1,
                patch: 0,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 1,
                patch: 0,
            },
        },
    ),
    // Named Ritual Runtime definitions move the Ritual surface: capabilities
    // leave the retired per-Summon `runtime` table for the named Runtime a
    // Summon selects, and `timeout` stays on the Summon as a plain key. The
    // overlay and project surfaces are untouched, so both versions deliberately
    // stay where they were — every normalized-Ritual identity changes across
    // this row and no overlay or project identity does.
    (
        "0.2.0",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 2,
                patch: 0,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 1,
                patch: 0,
            },
        },
    ),
    // Runtime-authored non-secret `env` moves the Ritual surface: it is a
    // backward-compatible addition to the named Runtime definition (R4), so
    // the authored constant advances by patch rather than by minor, per the
    // pre-1.0 rule stated on `SCHEMA_VERSION`. The overlay and project
    // surfaces are untouched, so both versions deliberately stay where they
    // were — every normalized-Ritual identity that declares `env` changes
    // across this row, and no ritual that omits it does, because an omitted
    // table is absent from the record exactly as every other omitted
    // collection is.
    (
        "0.2.1",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 2,
                patch: 1,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 1,
                patch: 0,
            },
        },
    ),
    // Runtime secret requirements move the Ritual surface: `secrets` is a
    // backward-compatible addition to the named Runtime definition (R5) naming
    // which engine-private credentials the environment requires and through
    // which delivery adapter each reaches the payload, so the authored constant
    // advances by patch rather than by minor. It carries names only — a secret
    // value has no member on this surface — so what enters the digested record
    // across this row is a contract, never a credential. The overlay and
    // project surfaces are untouched, so both versions deliberately stay where
    // they were.
    (
        "0.2.2",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 2,
                patch: 2,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 1,
                patch: 0,
            },
        },
    ),
    // A named Runtime's optional `source` moves the Ritual surface: it is a
    // backward-compatible addition (Milestone 2.2 O1) naming which provider
    // realizes the Runtime's userspace and that provider's own reference, so
    // the authored constant advances by patch rather than by minor, exactly as
    // R4's `env` and R5's `secrets` did. A Runtime with no `source` keeps
    // meaning the bootstrap/host realization, byte-identical to before this
    // row. The overlay and project surfaces are untouched, so both versions
    // deliberately stay where they were.
    (
        "0.2.3",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 2,
                patch: 3,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 1,
                patch: 0,
            },
        },
    ),
    // A second provider tag under that same `source` moves the Ritual surface:
    // `source = { nix = "<installable>" }` (Milestone 2.3 N1) joins the `oci`
    // tag the row above admitted, and joining it is all it does — the outer
    // table, the `oci` tag, and every Runtime that declares neither are
    // untouched. So it is again a backward-compatible addition and the
    // authored constant advances by patch. A Runtime declaring no `nix` tag
    // records exactly the members it recorded before this row, and the overlay
    // and project surfaces are untouched, so both versions deliberately stay
    // where they were.
    (
        "0.2.4",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 2,
                patch: 4,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 1,
                patch: 0,
            },
        },
    ),
    // Boundary Summons replace path-shaped `effect` bindings with explicit
    // engine-side Capture/Publish transitions. This is a breaking Ritual-only
    // surface change, so the pre-1.0 authored minor advances while the project
    // and fault-overlay domains remain byte-identical.
    (
        "0.3.0",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 3,
                patch: 0,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 1,
                patch: 0,
            },
        },
    ),
    // The one-way STDIO boundary joins the Ritual surface: a Summon-level
    // `stdin`, a `stream` slot adapter with its own `limit`, and
    // `diagnostic_capture` at both Summon and Ritual level. Every one of them
    // is an addition — nothing already authorable changes meaning or spelling —
    // so the authored constant advances by patch, per the pre-1.0 rule stated
    // on `SCHEMA_VERSION`. The overlay and project surfaces are untouched.
    (
        "0.3.1",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 3,
                patch: 1,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 1,
                patch: 0,
            },
        },
    ),
    // A project declares its own durable identity: `[project].id`, required.
    // This moves only the `giwri.toml` surface, and it is the first breaking
    // change that surface has taken — a manifest accepted before this row is
    // refused after it, because the key is required rather than optional — so
    // the project domain advances its pre-1.0 minor, and the authored constant
    // advances its own minor for the same reason. The Ritual and fault-overlay
    // surfaces are untouched, so both versions deliberately stay where they
    // were and every normalized identity taken under them is byte-identical
    // across this row.
    (
        "0.4.0",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 3,
                patch: 1,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 2,
                patch: 0,
            },
        },
    ),
    // Capture becomes an explicit allowlist: `[capture] include` is required
    // and omission is a refusal, a grant `exclude` may not reach the fixed
    // project-reserved manifest, a bound Ritual path must be authorized by
    // the effective grant, and the recorded Capture evidence gains the
    // resolved reserved set. This is the second breaking change to the `giwri.toml`
    // surface — a manifest accepted before this row is refused after it — so
    // the project domain advances its pre-1.0 minor and the authored constant
    // advances its own. The `unmapped` policy key rides the same row so the
    // grammar is complete in one bump. The Ritual and fault-overlay surfaces
    // are untouched, so every normalized Ritual and fault-overlay identity is
    // byte-identical across this row.
    (
        "0.5.0",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 3,
                patch: 1,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 3,
                patch: 0,
            },
        },
    ),
    // Typed invocation values, bounded recurrence, route decisions, and
    // consumer-side typed inputs extend the Ritual surface. The project and
    // fault-overlay domains are unchanged; 0.5.0 remains historical mapping
    // data, while this build accepts only the new latest row.
    (
        "0.5.1",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 3,
                patch: 2,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 3,
                patch: 0,
            },
        },
    ),
    // Consumer-declared admission replaces producer-side routing: a breaking
    // Ritual-only change, so the authored minor advances. This build validates
    // the surface and does not execute it, so no normalized-Ritual identity is
    // taken under this row yet. The project and fault-overlay domains are
    // untouched.
    (
        "0.6.0",
        DomainSchemas {
            ritual: SchemaVersion {
                major: 0,
                minor: 4,
                patch: 0,
            },
            fault_overlay: SchemaVersion {
                major: 0,
                minor: 0,
                patch: 1,
            },
            project: SchemaVersion {
                major: 0,
                minor: 3,
                patch: 0,
            },
        },
    ),
];

/// The domain versions [`SCHEMA_VERSION`] selects, resolved at compile time.
///
/// That this row is the one [`SCHEMA_VERSION`] names is pinned by
/// `the_schema_table_pins_what_each_authored_version_selects`, so the accepted
/// version's resolution needs no runtime search and cannot fail.
const CURRENT_SCHEMAS: DomainSchemas = SCHEMA_TABLE[SCHEMA_TABLE.len() - 2].1;

/// The domain versions [`CONSUMER_SCHEMA_VERSION`] selects: the newest row,
/// pinned by the same test.
const CONSUMER_SCHEMAS: DomainSchemas = SCHEMA_TABLE[SCHEMA_TABLE.len() - 1].1;

/// Reads and validates the authored `giwri_schema`, returning it with the
/// per-domain versions it selects.
///
/// Acceptance is equality with [`SCHEMA_VERSION`], never membership in
/// [`SCHEMA_TABLE`]. The table's earlier rows are the frozen record of what
/// each already-published constant selected — they are history a build reads,
/// not a list of authored versions it still runs — so adding a row must never
/// widen what this build accepts.
///
/// The caller supplies the entry rather than the key, so a rejection is
/// located at the key the author actually wrote in the file at hand.
pub(crate) fn read_schema_version(
    entry: &ValueReader<'_>,
) -> Result<(SchemaVersion, DomainSchemas)> {
    let text = entry.string()?;
    let version = SchemaVersion::new(text)
        .map_err(|error| entry.error(DefinitionErrorKind::MalformedSchemaVersion(error)))?;
    if text != SCHEMA_VERSION {
        return Err(entry.error(DefinitionErrorKind::UnsupportedSchemaVersion(
            text.to_owned(),
        )));
    }
    Ok((version, CURRENT_SCHEMAS))
}

/// A parsed Ritual root document.
#[derive(Debug, Clone, PartialEq)]
pub struct RitualDocument {
    /// The authored `giwri_schema`, exactly as declared.
    pub schema_version: SchemaVersion,
    /// The per-domain versions [`Self::schema_version`] selects. Held beside
    /// the authored constant rather than looked up again, so that every
    /// consumer of a parsed document reads the same resolution the parse
    /// accepted.
    pub schemas: DomainSchemas,
    pub ritual: Ritual,
    /// Absent when the Ritual is unfaulted.
    pub fault_overlay: Option<FaultOverlay>,
    /// Descriptive only, never execution-affecting, and therefore preserved
    /// as an opaque table rather than constrained by this surface.
    pub metadata: Option<toml::Table>,
}

impl RitualDocument {
    /// Parses a Ritual root document.
    ///
    /// This is parse plus local validation: names, paths, closed
    /// vocabularies, and per-construct shape. Cross-construct graph validation
    /// — reachability, cycles, derived edges, and binding overlap — is graph
    /// elaboration and is deliberately not performed here.
    ///
    /// # Errors
    ///
    /// Returns [`DefinitionError`] locating the first authored key that is not
    /// well-formed TOML, is unknown, is missing, has the wrong type, or
    /// violates a local rule of the authored surface.
    pub fn parse(text: &str) -> std::result::Result<Self, DefinitionError> {
        let document = parse_document("ritual document", text)?;
        let mut reader = TableReader::new("", &document);
        let version = reader.required(SCHEMA_KEY)?;
        if version.value().as_str() == Some(CONSUMER_SCHEMA_VERSION) {
            return Err(version.error(DefinitionErrorKind::SchemaNotExecutable));
        }
        let (schema_version, schemas) = read_schema_version(&version)?;

        let ritual = Ritual::parse(&reader.required(document::RITUAL)?)?;
        let (fault_overlay, metadata) =
            read_other_domains(reader, &|name| ritual.summons.contains_key(name))?;

        Ok(Self {
            schema_version,
            schemas,
            ritual,
            fault_overlay,
            metadata,
        })
    }
}

/// Reads the two domains beside `[ritual]`, which every surface shares.
fn read_other_domains(
    mut reader: TableReader<'_>,
    is_summon: &dyn Fn(&Name) -> bool,
) -> std::result::Result<(Option<FaultOverlay>, Option<toml::Table>), DefinitionError> {
    let fault_overlay = match reader.optional(document::FAULT_OVERLAY) {
        Some(entry) => Some(FaultOverlay::parse(&entry, is_summon)?),
        None => None,
    };
    let metadata = match reader.optional(document::METADATA) {
        Some(entry) => Some(entry.raw_table()?),
        None => None,
    };
    reader.finish()?;
    Ok((fault_overlay, metadata))
}

/// A parsed consumer-declared Ritual root document.
///
/// It is a separate type because it has no executable meaning in this build:
/// nothing that runs, records, or reports on a [`RitualDocument`] can be handed
/// one.
#[derive(Debug, Clone, PartialEq)]
pub struct ConsumerRitualDocument {
    /// The authored `giwri_schema`, exactly as declared.
    pub schema_version: SchemaVersion,
    /// The per-domain versions [`Self::schema_version`] selects.
    pub schemas: DomainSchemas,
    pub ritual: ConsumerRitual,
    /// Absent when the Ritual is unfaulted.
    pub fault_overlay: Option<FaultOverlay>,
    /// Descriptive only, and preserved as an opaque table.
    pub metadata: Option<toml::Table>,
}

impl ConsumerRitualDocument {
    /// Whether `text` declares the consumer-declared surface.
    ///
    /// Text that is not TOML, or declares no version, declares no surface;
    /// parsing it as a [`RitualDocument`] reports why.
    #[must_use]
    pub fn is_declared_by(text: &str) -> bool {
        parse_document("ritual document", text).is_ok_and(|document| {
            document.get(SCHEMA_KEY).and_then(toml::Value::as_str) == Some(CONSUMER_SCHEMA_VERSION)
        })
    }

    /// Parses a consumer-declared Ritual root document.
    ///
    /// Like [`RitualDocument::parse`], this is parse plus local validation.
    ///
    /// # Errors
    ///
    /// Returns [`DefinitionError`] locating the first authored key that
    /// violates a local rule of the authored surface.
    pub fn parse(text: &str) -> std::result::Result<Self, DefinitionError> {
        let document = parse_document("ritual document", text)?;
        let mut reader = TableReader::new("", &document);
        let version = reader.required(SCHEMA_KEY)?;
        let authored = version.string()?;
        let schema_version = SchemaVersion::new(authored)
            .map_err(|error| version.error(DefinitionErrorKind::MalformedSchemaVersion(error)))?;
        if authored != CONSUMER_SCHEMA_VERSION {
            return Err(version.error(DefinitionErrorKind::UnsupportedSchemaVersion(
                authored.to_owned(),
            )));
        }
        let entry = reader.required(document::RITUAL)?;
        let ritual = ConsumerRitual::from_authored(entry.value(), entry.location())?;
        let (fault_overlay, metadata) =
            read_other_domains(reader, &|name| ritual.summons.contains_key(name))?;
        Ok(Self {
            schema_version,
            schemas: CONSUMER_SCHEMAS,
            ritual,
            fault_overlay,
            metadata,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authored_duration::AuthoredDuration;
    use crate::name::SlotRef;
    use crate::ritual::{
        AccessMode, AmbiguousRetry, BindingKind, Capability, Disposition, GatherSlot, InputSource,
        ReusePolicy, SlotKind,
    };
    use crate::worked_example::WORKED_EXAMPLE;

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    /// The Ritual root document's top level is closed and is exactly the four
    /// names the grammar declares: the shared surface-version key and the
    /// three independently normalized domains.
    #[test]
    fn a_document_spelling_every_declared_top_level_key_parses() {
        let spelled = [
            SCHEMA_KEY,
            document::RITUAL,
            document::FAULT_OVERLAY,
            document::METADATA,
        ];
        assert_eq!(
            spelled.as_slice(),
            document::KEYS,
            "the exercised top-level keys are not the declared grammar"
        );
        let text = format!(
            concat!(
                "{} = \"{}\"\n",
                "[{}]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"whole\"\nentries = [\"only\"]\n",
                "[{}.summon.only]\ncommand = [\"true\"]\n",
                "[{}]\nroot_seed = \"b7f2\"\nderivation = \"giwri-fault-prng-v1\"\n",
                "[{}]\nowner = \"platform\"\n",
            ),
            SCHEMA_KEY,
            SCHEMA_VERSION,
            document::RITUAL,
            document::RITUAL,
            document::FAULT_OVERLAY,
            document::METADATA,
        );
        let parsed = RitualDocument::parse(&text).expect("every declared domain is claimed");
        assert!(parsed.fault_overlay.is_some());
        assert!(parsed.metadata.is_some());
    }

    #[test]
    fn one_undeclared_top_level_key_is_refused() {
        let error = RitualDocument::parse(&format!(
            "{SCHEMA_KEY} = \"{SCHEMA_VERSION}\"\nstray = 1\n[{}]\nname = \"r\"\nentries = [\"only\"]\n[{}.summon.only]\ncommand = [\"true\"]\n",
            document::RITUAL,
            document::RITUAL,
        ))
        .expect_err("the document top level is closed");
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::UnknownKey("stray".to_owned())
        );
    }

    /// `[metadata]` is the one authored table this surface deliberately does
    /// not constrain, so it has no declared key set to hold it to.
    #[test]
    fn the_metadata_table_admits_any_authored_key() {
        let parsed = RitualDocument::parse(&minimal(&format!(
            "[{}]\nan-unenumerated-key = {{ nested = true }}\n",
            document::METADATA
        )))
        .expect("descriptive metadata is preserved, not constrained");
        assert!(
            parsed
                .metadata
                .expect("the table was authored")
                .contains_key("an-unenumerated-key")
        );
    }

    fn minimal(extra: &str) -> String {
        format!(
            concat!(
                "giwri_schema = \"0.5.1\"\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"minimal\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n",
                "{}\n"
            ),
            extra
        )
    }

    /// A minimal document carrying one extra root-level key.
    fn with_root_key(entry: &str) -> String {
        format!(
            concat!(
                "giwri_schema = \"0.5.1\"\n",
                "{}\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"minimal\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n"
            ),
            entry
        )
    }

    /// The worked example is the least-authority idiom in miniature: two named
    /// Runtimes, one of them the Ritual default, and the one Summon that needs
    /// network authority selecting the Runtime that grants it.
    #[test]
    fn the_worked_example_declares_its_authority_on_named_runtimes() {
        let ritual = RitualDocument::parse(WORKED_EXAMPLE).unwrap().ritual;

        assert_eq!(ritual.default_runtime, Some(name("offline")));
        let fetch = &ritual.summons[&name("fetch-sources")];
        assert_eq!(fetch.runtime, Some(name("networked")));
        assert_eq!(
            fetch.timeout,
            Some(AuthoredDuration::parse("5m").unwrap()),
            "one attempt's ceiling stays authored on the Summon"
        );

        let fetch_runtime = &ritual.runtimes[&name("networked")];
        let offline = &ritual.runtimes[&name("offline")];
        assert_eq!(fetch_runtime.capabilities, vec![Capability::Network]);
        assert_eq!(offline.capabilities, [] as [crate::ritual::Capability; 0]);
        assert!(fetch.has_external_effect_authority(fetch_runtime));
        assert_eq!(
            fetch.effective_ambiguous_retry(fetch_runtime),
            AmbiguousRetry::Unsafe,
            "AR-02: declared network authority derives the conservative default"
        );
        assert_eq!(
            ritual.summons[&name("build")].effective_ambiguous_retry(offline),
            AmbiguousRetry::Safe,
            "AR-01: a Summon confined to its private execution view is replayable"
        );
    }

    #[test]
    fn the_worked_example_parses_into_three_separate_domains() {
        let document = RitualDocument::parse(WORKED_EXAMPLE).unwrap();
        assert_eq!(document.schema_version.to_string(), SCHEMA_VERSION);

        let ritual = &document.ritual;
        assert_eq!(ritual.name, name("ci-pipeline"));
        assert_eq!(ritual.entries, vec![name("fetch-sources")]);
        assert_eq!(ritual.summons.len(), 12);
        assert_eq!(ritual.expansions.len(), 1);
        assert_eq!(ritual.gathers.len(), 1);
        assert!(ritual.declares_producer(&name("run-scenario")));
        assert!(ritual.declares_producer(&name("scenario-runs")));
        assert!(ritual.declares_producer(&name("scenario-results")));
        assert!(!ritual.declares_producer(&name("project")));

        let fetch = &ritual.summons[&name("fetch-sources")];
        assert_eq!(fetch.command, vec!["scripts/fetch-sources.sh".to_owned()]);
        assert_eq!(fetch.reuse, None, "an omitted reuse is not a declared one");
        assert_eq!(fetch.ambiguous_retry, None);
        assert_eq!(
            fetch
                .bindings
                .iter()
                .map(|binding| binding.kind)
                .collect::<Vec<_>>(),
            vec![BindingKind::Read, BindingKind::Create]
        );
        assert_eq!(fetch.bindings[0].path.as_node(), "/config/sources.lock");
        assert_eq!(fetch.bindings[1].path.to_authored(), "/workspace/");
        assert_eq!(
            fetch.inputs[0].source,
            InputSource::Resolution(SlotRef::parse("project.capture").unwrap()),
            "the reserved project producer is referenceable but not declarable"
        );
        assert_eq!(fetch.inputs[0].target.to_authored(), "/config/");
        assert_eq!(fetch.inputs[0].access, AccessMode::Read);
        assert_eq!(fetch.slots[&name("sources")].kind, SlotKind::Tree);
        assert_eq!(
            fetch.slots[&name("sources")].path().unwrap().to_authored(),
            "/workspace/"
        );
        assert!(
            fetch.policy.is_none(),
            "omitted policy is not an empty policy"
        );
        assert_eq!(fetch.after, [] as [crate::name::Name; 0]);

        assert_eq!(
            ritual.summons[&name("build")].reuse,
            Some(ReusePolicy::Exact)
        );

        let unit_tests = &ritual.summons[&name("unit-tests")];
        let policy = unit_tests.policy.as_ref().expect("policy is declared");
        assert_eq!(
            policy.successors[&Disposition::Resolved],
            vec![name("report"), name("audit-log")]
        );
        assert_eq!(
            policy.successors[&Disposition::ContractFailed],
            vec![name("diagnose"), name("audit-log")]
        );
        assert_eq!(
            policy.successors.keys().copied().collect::<Vec<_>>(),
            vec![
                Disposition::Resolved,
                Disposition::ExecutionFailed,
                Disposition::ContractFailed,
                Disposition::Abandoned,
                Disposition::Skipped,
            ]
        );
        assert_eq!(unit_tests.slots[&name("test-report")].kind, SlotKind::File);

        let diagnose = &ritual.summons[&name("diagnose")];
        assert!(diagnose.inputs[0].source.is_evidence());
        assert_eq!(
            diagnose.inputs[0].source.slot_ref().to_string(),
            "unit-tests.workspace"
        );
        assert!(!unit_tests.inputs[0].source.is_evidence());

        assert!(ritual.summons[&name("audit-log")].slots.is_empty());
        assert_eq!(
            ritual.summons[&name("list-scenarios")].slots[&name("scenarios")].kind,
            SlotKind::Collection
        );
    }

    #[test]
    fn the_worked_example_maps_expansions_gathers_and_the_other_domains() {
        let document = RitualDocument::parse(WORKED_EXAMPLE).unwrap();
        let ritual = &document.ritual;

        let expansion = &ritual.expansions[&name("scenario-runs")];
        assert_eq!(expansion.template, name("run-scenario"));
        assert_eq!(expansion.collection.to_string(), "list-scenarios.scenarios");
        assert_eq!(expansion.key, name("scenario_id"));
        assert_eq!(expansion.item.target.to_authored(), "/scenario.json");
        assert_eq!(expansion.item.access, AccessMode::Read);

        let gather = &ritual.gathers[&name("scenario-results")];
        assert_eq!(gather.expansion, name("scenario-runs"));
        assert_eq!(gather.member_slot, name("result"));
        assert_eq!(
            gather.slots[&name("population")],
            GatherSlot {
                kind: SlotKind::Collection
            }
        );

        let overlay = document
            .fault_overlay
            .as_ref()
            .expect("overlay is declared");
        assert_eq!(
            document.schemas.fault_overlay.to_string(),
            "0.0.1",
            "the overlay surface versions separately, under the mapped row"
        );
        assert_eq!(overlay.root_seed, "b7f2a6e1c9d84f3aa210e5c7b8914d02");
        assert_eq!(overlay.derivation, "giwri-fault-prng-v1");
        assert_eq!(overlay.rules.len(), 1);
        assert_eq!(overlay.rules[0].target, name("unit-tests"));
        assert_eq!(overlay.rules[0].family, "process-kill");
        assert!((overlay.rules[0].probability - 0.05).abs() < f64::EPSILON);

        let metadata = document.metadata.as_ref().expect("metadata is declared");
        assert_eq!(
            metadata["study"].as_str(),
            Some("ci-pipeline-reliability"),
            "descriptive metadata is preserved, not interpreted"
        );
        assert_eq!(metadata.len(), 3);
    }

    #[test]
    fn parsed_documents_are_plain_comparable_values() {
        let document = RitualDocument::parse(WORKED_EXAMPLE).unwrap();
        let copy = document.clone();
        assert_eq!(document, copy);
        assert_eq!(
            RitualDocument::parse(WORKED_EXAMPLE).unwrap(),
            document,
            "parsing is deterministic"
        );

        let mut reordered = document.clone();
        reordered.ritual.entries.push(name("build"));
        assert_ne!(reordered, document);

        let rendered = format!("{document:?}");
        assert!(rendered.contains("ci-pipeline"));
    }

    #[test]
    fn authoring_style_does_not_change_the_parsed_structure() {
        let keyed = minimal("slots.report = { path = \"/report.json\", kind = \"file\" }");
        let expanded = minimal(concat!(
            "[ritual.summon.only.slots.report]\n",
            "path = \"/report.json\"\n",
            "kind = \"file\"\n"
        ));
        assert_eq!(
            RitualDocument::parse(&keyed).unwrap(),
            RitualDocument::parse(&expanded).unwrap()
        );
    }

    #[test]
    fn optional_domains_are_absent_rather_than_defaulted() {
        let document = RitualDocument::parse(&minimal("")).unwrap();
        assert_eq!(document.fault_overlay, None);
        assert_eq!(document.metadata, None);
    }

    #[test]
    fn document_syntax_errors_are_reported_as_toml_errors() {
        let error = RitualDocument::parse("giwri_schema = ").err().unwrap();
        assert_eq!(error.location(), "ritual document");
        assert!(error.to_string().contains("invalid TOML"));
    }

    #[test]
    fn duplicate_constructs_are_rejected_by_the_keyed_table_form() {
        let text = format!(
            "{}[ritual.summon.only]\ncommand = [\"true\"]\n",
            minimal("")
        );
        let error = RitualDocument::parse(&text).err().unwrap();
        assert!(error.to_string().contains("invalid TOML: duplicate key"),);
    }

    /// The mapping table is pinned in full. A row's domain versions are what
    /// already-computed normalized identities were taken under, so a row may
    /// never change silently: this test is the record of what each accepted
    /// authored constant selects, and editing it is the deliberate act.
    #[test]
    #[allow(clippy::too_many_lines)]
    fn the_schema_table_pins_what_each_authored_version_selects() {
        assert_eq!(
            SCHEMA_TABLE,
            &[
                (
                    "0.0.1",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                    }
                ),
                (
                    "0.1.0",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 1,
                            patch: 0
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 1,
                            patch: 0
                        },
                    }
                ),
                (
                    "0.2.0",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 2,
                            patch: 0
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 1,
                            patch: 0
                        },
                    }
                ),
                (
                    "0.2.1",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 2,
                            patch: 1
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 1,
                            patch: 0
                        },
                    }
                ),
                (
                    "0.2.2",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 2,
                            patch: 2
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 1,
                            patch: 0
                        },
                    }
                ),
                (
                    "0.2.3",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 2,
                            patch: 3
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 1,
                            patch: 0
                        },
                    }
                ),
                (
                    "0.2.4",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 2,
                            patch: 4
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 1,
                            patch: 0
                        },
                    }
                ),
                (
                    "0.3.0",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 3,
                            patch: 0
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 1,
                            patch: 0
                        },
                    }
                ),
                (
                    "0.3.1",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 3,
                            patch: 1
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 1,
                            patch: 0
                        },
                    }
                ),
                (
                    "0.4.0",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 3,
                            patch: 1
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 2,
                            patch: 0
                        },
                    }
                ),
                (
                    "0.5.0",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 3,
                            patch: 1
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 3,
                            patch: 0
                        },
                    }
                ),
                (
                    "0.5.1",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 3,
                            patch: 2
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 3,
                            patch: 0
                        },
                    }
                ),
                (
                    "0.6.0",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 4,
                            patch: 0
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 3,
                            patch: 0
                        },
                    }
                ),
            ]
        );

        // The domain-isolation property the table exists to provide, stated as
        // a relation between rows rather than as prose: the first bump moves
        // two domains and leaves the third where it was, the second moves only
        // the Ritual surface and leaves both others where they were, and the
        // third — the R4 `env` addition — fourth — the R5 `secrets`
        // addition — fifth — the Milestone 2.2 O1 `source` addition — and
        // sixth — the Milestone 2.3 N1 second provider tag — do the same, the
        // seventh — boundary Summons — moves only the Ritual surface, and the
        // eighth — the one-way STDIO boundary — moves only the Ritual surface
        // additively, and the ninth — the project's own durable identity —
        // moves only the project surface, the first row since the first to
        // leave the Ritual domain standing still, and the tenth — Capture as
        // an explicit allowlist — moves only the project surface too, for the
        // same reason and with the same consequence. The eleventh — bounded
        // recurrence and typed routing — moves only the Ritual surface.
        assert_eq!(SCHEMA_TABLE.len(), 13);
        let (
            first,
            second,
            third,
            fourth,
            fifth,
            sixth,
            seventh,
            eighth,
            ninth,
            tenth,
            eleventh,
            twelfth,
        ) = (
            SCHEMA_TABLE[0].1,
            SCHEMA_TABLE[1].1,
            SCHEMA_TABLE[2].1,
            SCHEMA_TABLE[3].1,
            SCHEMA_TABLE[4].1,
            SCHEMA_TABLE[5].1,
            SCHEMA_TABLE[6].1,
            SCHEMA_TABLE[7].1,
            SCHEMA_TABLE[8].1,
            SCHEMA_TABLE[9].1,
            SCHEMA_TABLE[10].1,
            SCHEMA_TABLE[11].1,
        );
        assert_ne!(first.ritual, second.ritual);
        assert_ne!(first.project, second.project);
        assert_eq!(
            first.fault_overlay, second.fault_overlay,
            "nothing in the overlay surface changed, so its version does not move"
        );
        assert_ne!(
            second.ritual, third.ritual,
            "named Runtime definitions move the Ritual surface"
        );
        assert_eq!(
            (second.fault_overlay, second.project),
            (third.fault_overlay, third.project),
            "and move neither of the domains they do not touch"
        );
        assert_ne!(
            third.ritual, fourth.ritual,
            "Runtime-authored non-secret env moves the Ritual surface"
        );
        assert_eq!(
            (third.fault_overlay, third.project),
            (fourth.fault_overlay, fourth.project),
            "and, again, moves neither of the domains it does not touch"
        );
        assert_ne!(
            fourth.ritual, fifth.ritual,
            "Runtime secret requirements move the Ritual surface"
        );
        assert_eq!(
            (fourth.fault_overlay, fourth.project),
            (fifth.fault_overlay, fifth.project),
            "and, again, move neither of the domains they do not touch"
        );
        assert_ne!(
            fifth.ritual, sixth.ritual,
            "a Runtime's optional provider source moves the Ritual surface"
        );
        assert_eq!(
            (fifth.fault_overlay, fifth.project),
            (sixth.fault_overlay, sixth.project),
            "and, again, moves neither of the domains it does not touch"
        );
        assert_ne!(
            sixth.ritual, seventh.ritual,
            "a second provider tag under that same source moves the Ritual surface"
        );
        assert_eq!(
            (sixth.fault_overlay, sixth.project),
            (seventh.fault_overlay, seventh.project),
            "and, again, moves neither of the domains it does not touch"
        );
        assert_ne!(
            seventh.ritual, eighth.ritual,
            "boundary Summons move the Ritual surface"
        );
        assert_eq!(
            (seventh.fault_overlay, seventh.project),
            (eighth.fault_overlay, eighth.project),
            "and preserve the overlay and project domain versions"
        );
        assert_ne!(
            eighth.ritual, ninth.ritual,
            "the one-way STDIO boundary moves the Ritual surface"
        );
        assert_eq!(
            (eighth.fault_overlay, eighth.project),
            (ninth.fault_overlay, ninth.project),
            "and, again, moves neither of the domains it does not touch"
        );
        assert_ne!(
            ninth.project, tenth.project,
            "a required `[project].id` moves the manifest surface"
        );
        assert_eq!(
            (ninth.ritual, ninth.fault_overlay),
            (tenth.ritual, tenth.fault_overlay),
            "and is the first row since the first to leave the Ritual domain \
             standing still, so every normalized-Ritual identity survives it"
        );
        assert_ne!(
            tenth.project, eleventh.project,
            "Capture as an explicit allowlist moves the manifest surface"
        );
        assert_eq!(
            (tenth.ritual, tenth.fault_overlay),
            (eleventh.ritual, eleventh.fault_overlay),
            "and leaves the Ritual and fault-overlay domains standing still, so \
             every normalized identity taken under them is byte-identical across it"
        );
        assert_ne!(eleventh.ritual, twelfth.ritual);
        assert_eq!(
            (eleventh.fault_overlay, eleventh.project),
            (twelfth.fault_overlay, twelfth.project),
            "bounded recurrence and typed routing move only the Ritual surface"
        );
        let consumer = SCHEMA_TABLE[12];
        assert_ne!(twelfth.ritual, consumer.1.ritual);
        assert_eq!(
            (twelfth.fault_overlay, twelfth.project),
            (consumer.1.fault_overlay, consumer.1.project),
            "consumer-declared admission moves only the Ritual surface"
        );
        assert_eq!(
            (SCHEMA_TABLE[11].0, consumer.0),
            (SCHEMA_VERSION, CONSUMER_SCHEMA_VERSION),
            "the executed constant is the row before the validated one"
        );

        let row = SCHEMA_TABLE[0].1;
        let copied = row;
        assert_eq!(copied, row);
        assert!(format!("{row:?}").contains("fault_overlay"));
        assert_eq!(
            CURRENT_SCHEMAS, twelfth,
            "the accepted version resolves to its own row, with no runtime search"
        );
        assert_eq!(CONSUMER_SCHEMAS, consumer.1);
    }

    /// Acceptance is `text == SCHEMA_VERSION`, not "`text` appears somewhere in
    /// `SCHEMA_TABLE`".
    ///
    /// The distinction is invisible while the table holds one row and is the
    /// whole point once it holds two: a historical row is kept so that already
    /// computed identities can be read back under the domain versions they
    /// were taken under, and keeping it must never make this build accept a
    /// document authored against that older surface. This test states the rule
    /// so that a second row cannot quietly change it — a lookup-based
    /// acceptance would have to delete history to keep the same behaviour.
    #[test]
    fn the_accepted_version_is_the_one_constant_rather_than_any_row_of_the_table() {
        let authored = |version: &str| {
            format!(
                concat!(
                    "giwri_schema = \"{}\"\n",
                    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                    "name = \"minimal\"\n",
                    "entries = [\"only\"]\n",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n"
                ),
                version
            )
        };

        assert_eq!(
            RitualDocument::parse(&authored(SCHEMA_VERSION))
                .unwrap()
                .schemas,
            CURRENT_SCHEMAS,
            "the one accepted constant selects the newest row's domain versions"
        );

        // A well-formed version that is not the accepted constant is rejected
        // whether or not the table has ever carried it. `0.0.1` is the case
        // that makes the rule bite: the table still carries its row, and this
        // build still refuses documents authored against it. That is the
        // documented pre-1.0 behaviour — reconstructing an older definition
        // means running the binary that matches its declared version.
        assert!(
            SCHEMA_TABLE.iter().any(|(version, _)| *version == "0.0.1"),
            "the precondition of the next assertion: history retains the row"
        );
        for version in [
            "0.0.0", "0.0.1", "0.0.2", "0.2.2", "0.2.3", "0.5.0", "1.0.0",
        ] {
            let rejected = RitualDocument::parse(&authored(version)).err().unwrap();
            assert_eq!(
                (version, rejected.kind()),
                (
                    version,
                    &DefinitionErrorKind::UnsupportedSchemaVersion(version.to_owned())
                ),
                "acceptance is equality with the newest version, not table membership"
            );
            assert_eq!(
                (version, rejected.location()),
                (version, "giwri_schema"),
                "and the rejection is located at the key the author wrote"
            );
        }
    }

    const CONSUMER: &str = concat!(
        "giwri_schema = \"0.6.0\"\n",
        "[ritual]\nname = \"r\"\nentries = [\"only\"]\n",
        "[ritual.summon.only]\ncommand = [\"true\"]\n",
    );

    #[test]
    fn a_consumer_declared_document_parses_into_its_own_type() {
        assert!(ConsumerRitualDocument::is_declared_by(CONSUMER));
        let document = ConsumerRitualDocument::parse(&format!(
            "{CONSUMER}[metadata]\nnote = \"x\"\n[fault_overlay]\nroot_seed = \"b7f2\"\nderivation = \"giwri-fault-prng-v1\"\n[[fault_overlay.rule]]\ntarget = \"only\"\nfamily = \"process-kill\"\nprobability = 0.5\n"
        ))
        .unwrap();
        assert_eq!(document.schema_version.to_string(), CONSUMER_SCHEMA_VERSION);
        assert_eq!(document.schemas, CONSUMER_SCHEMAS);
        assert_eq!(document.ritual.summons.len(), 1);
        assert_eq!(document.fault_overlay.unwrap().rules.len(), 1);
        assert_eq!(document.metadata.unwrap().len(), 1);
        let plain = ConsumerRitualDocument::parse(CONSUMER).unwrap();
        assert_eq!((plain.fault_overlay, plain.metadata), (None, None));
    }

    #[test]
    fn a_consumer_declared_document_is_refused_wherever_one_would_run() {
        let refused = RitualDocument::parse(CONSUMER).unwrap_err();
        assert_eq!(refused.kind(), &DefinitionErrorKind::SchemaNotExecutable);
        assert_eq!(refused.location(), "giwri_schema");
    }

    #[test]
    fn only_its_own_version_declares_the_consumer_surface() {
        for text in [
            "giwri_schema = ",
            "",
            "giwri_schema = 6",
            "giwri_schema = \"0.5.1\"",
        ] {
            assert!(!ConsumerRitualDocument::is_declared_by(text), "{text}");
            assert!(ConsumerRitualDocument::parse(text).is_err(), "{text}");
        }
        for (from, to, location) in [
            ("0.6.0", "0.6", "giwri_schema"),
            ("[ritual]", "stray = 1\n[ritual]", "stray"),
            ("[ritual]", "metadata = 1\n[ritual]", "metadata"),
            ("[ritual]", "fault_overlay = 1\n[ritual]", "fault_overlay"),
            ("command", "unknown", "ritual.summon.only"),
        ] {
            let error = ConsumerRitualDocument::parse(&CONSUMER.replace(from, to)).unwrap_err();
            assert!(error.location().starts_with(location), "{error}");
        }
    }

    #[test]
    fn the_schema_version_is_required_typed_and_pinned() {
        let missing = RitualDocument::parse(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        )
        .err()
        .unwrap();
        assert_eq!(missing.location(), "giwri_schema");
        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingKey);

        let mistyped = RitualDocument::parse("giwri_schema = 1\n").err().unwrap();
        assert_eq!(
            mistyped.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            }
        );

        let unsupported = RitualDocument::parse("giwri_schema = \"0.0.2\"\n")
            .err()
            .unwrap();
        assert_eq!(
            unsupported.kind(),
            &DefinitionErrorKind::UnsupportedSchemaVersion("0.0.2".to_owned())
        );
        assert_eq!(unsupported.location(), "giwri_schema");

        let malformed = RitualDocument::parse("giwri_schema = \"one\"\n")
            .err()
            .unwrap();
        assert_eq!(
            malformed.kind(),
            &DefinitionErrorKind::MalformedSchemaVersion(SchemaVersionError::ComponentCount)
        );
        assert_eq!(malformed.location(), "giwri_schema");
    }

    /// The accepted spelling is exactly three decimal components: one version
    /// has one spelling, so a build and an author cannot disagree about which
    /// surface a document was written against.
    #[test]
    fn a_schema_version_is_three_decimal_components_and_nothing_else() {
        let parsed = SchemaVersion::new("1.20.300").unwrap();
        assert_eq!(
            parsed,
            SchemaVersion {
                major: 1,
                minor: 20,
                patch: 300
            }
        );
        assert_eq!(parsed.to_string(), "1.20.300", "Display round-trips");
        assert_eq!(SchemaVersion::new("0.0.0").unwrap().to_string(), "0.0.0");

        let copied = parsed;
        assert_eq!(copied, parsed);
        assert!(format!("{parsed:?}").contains("300"));

        for (text, expected) in [
            ("0.0", SchemaVersionError::ComponentCount),
            ("0.0.1.2", SchemaVersionError::ComponentCount),
            ("0..1", SchemaVersionError::EmptyComponent),
            ("", SchemaVersionError::ComponentCount),
            ("0.0.", SchemaVersionError::EmptyComponent),
            ("0.0.+1", SchemaVersionError::NonDecimalComponent),
            ("0.0.-1", SchemaVersionError::NonDecimalComponent),
            ("0.0. 1", SchemaVersionError::NonDecimalComponent),
            ("0.0.1-rc.1", SchemaVersionError::ComponentCount),
            ("0.0.1+build", SchemaVersionError::NonDecimalComponent),
            ("0.0.01", SchemaVersionError::LeadingZero),
            ("00.0.1", SchemaVersionError::LeadingZero),
            (
                "0.0.99999999999999999999",
                SchemaVersionError::ComponentOutOfRange,
            ),
        ] {
            assert_eq!(
                (text, SchemaVersion::new(text).err().unwrap()),
                (text, expected)
            );
        }
    }

    #[test]
    fn every_schema_version_rejection_has_a_stable_message() {
        for (error, message) in [
            (
                SchemaVersionError::ComponentCount,
                "schema version must be written as '<major>.<minor>.<patch>'",
            ),
            (
                SchemaVersionError::EmptyComponent,
                "schema version component must not be empty",
            ),
            (
                SchemaVersionError::NonDecimalComponent,
                "schema version component must be decimal digits only",
            ),
            (
                SchemaVersionError::LeadingZero,
                "schema version component must not carry a leading zero",
            ),
            (
                SchemaVersionError::ComponentOutOfRange,
                "schema version component does not fit a 64-bit number",
            ),
        ] {
            assert_eq!(error.to_string(), message);
        }
    }

    #[test]
    fn the_ritual_domain_is_required_and_the_others_must_be_tables() {
        let missing = RitualDocument::parse("giwri_schema = \"0.5.1\"\n")
            .err()
            .unwrap();
        assert_eq!(missing.location(), "ritual");
        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingKey);

        let overlay = RitualDocument::parse(&with_root_key("fault_overlay = 1"))
            .err()
            .unwrap();
        assert_eq!(overlay.location(), "fault_overlay");
        assert_eq!(
            overlay.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );

        let metadata = RitualDocument::parse(&with_root_key("metadata = 1"))
            .err()
            .unwrap();
        assert_eq!(metadata.location(), "metadata");
        assert_eq!(
            metadata.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );
    }

    #[test]
    fn unknown_top_level_keys_are_rejected() {
        let error = RitualDocument::parse(&with_root_key("extras = 1"))
            .err()
            .unwrap();
        assert_eq!(error.location(), "extras");
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::UnknownKey("extras".to_owned())
        );
    }
}
