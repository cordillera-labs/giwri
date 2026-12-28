use super::{documents, fault_overlay, project_config, reserved, ritual_document};

/// Every closed table this grammar defines, named as an author would find it,
/// with the exact key set that table admits. Each entry is exercised against
/// its parser by an accept-every-key / refuse-one-undeclared pair, so this
/// list is also the enumeration of what the parsers are held to.
const CLOSED_TABLES: &[(&str, &[&str])] = &[
    ("giwri.toml", project_config::document::KEYS),
    ("[project]", project_config::project::KEYS),
    ("[capture]", project_config::capture::KEYS),
    ("[ritual.<alias>]", project_config::ritual_binding::KEYS),
    ("ritual document", ritual_document::document::KEYS),
    ("[ritual]", ritual_document::ritual::KEYS),
    ("[ritual.argument.<name>]", ritual_document::argument::KEYS),
    ("json shape", ritual_document::json_shape::KEYS),
    ("max_visits declaration", ritual_document::max_visits::KEYS),
    ("state declaration", ritual_document::state::KEYS),
    ("attempt predicate", ritual_document::attempt_test::KEYS),
    ("detail predicate", ritual_document::detail_test::KEYS),
    ("value comparison", ritual_document::value_comparison::KEYS),
    ("[ritual.runtime.<name>]", ritual_document::runtime::KEYS),
    ("runtime secrets entry", ritual_document::secret::KEYS),
    ("runtime source", ritual_document::runtime_source::KEYS),
    ("nix package set", ritual_document::nix_package_set::KEYS),
    ("[ritual.summon.<name>]", ritual_document::summon::KEYS),
    ("summon retry", ritual_document::retry::KEYS),
    ("summon binding entry", ritual_document::binding::KEYS),
    ("summon input entry", ritual_document::input::KEYS),
    ("summon stdin", ritual_document::stdin::KEYS),
    ("summon slot", ritual_document::summon_slot::KEYS),
    ("gather slot", ritual_document::gather_slot::KEYS),
    ("capture summon", ritual_document::capture_summon::KEYS),
    ("publish summon", ritual_document::publish_summon::KEYS),
    (
        "[ritual.expansion.<name>]",
        ritual_document::expansion::KEYS,
    ),
    ("[ritual.gather.<name>]", ritual_document::gather::KEYS),
    ("[ritual.alcove.<name>]", ritual_document::alcove::KEYS),
    ("alcove input", ritual_document::alcove_input::KEYS),
    ("alcove output", ritual_document::alcove_output::KEYS),
    ("[ritual.contract]", ritual_document::contract::KEYS),
    ("contract input", ritual_document::contract_input::KEYS),
    ("contract output", ritual_document::contract_output::KEYS),
    ("[fault_overlay]", fault_overlay::overlay::KEYS),
    ("fault rule", fault_overlay::rule::KEYS),
];

/// Every table name this grammar defines.
const TABLE_NAMES: &[&str] = &[
    project_config::project::TABLE,
    project_config::capture::TABLE,
    project_config::ritual_binding::TABLE,
    ritual_document::document::RITUAL,
    ritual_document::document::FAULT_OVERLAY,
    ritual_document::document::METADATA,
];

/// A TOML bare key: one or more of `A-Za-z0-9_-`.
fn is_bare_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[test]
fn every_declared_key_is_a_toml_bare_key() {
    for (table, keys) in CLOSED_TABLES {
        for key in *keys {
            assert!(is_bare_key(key), "{table}: '{key}' is not a TOML bare key");
        }
    }
    for table in TABLE_NAMES {
        assert!(is_bare_key(table), "'{table}' is not a TOML bare key");
    }
    assert!(is_bare_key(documents::SCHEMA_KEY));
}

/// The manifest is a file name rather than a key, so it is held to the one
/// property a key set cannot state: it names a file, and a portable one.
#[test]
fn the_project_manifest_is_a_plain_relative_file_name() {
    let manifest = documents::PROJECT_MANIFEST;
    assert_ne!(manifest, "");
    assert!(!manifest.contains('/'));
    assert!(!manifest.contains('\\'));
    assert!(!manifest.starts_with('.'));
    assert!(
        manifest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    );
    assert!(
        !is_bare_key(manifest),
        "the manifest is a file name, not a key"
    );
}

#[test]
fn no_table_declares_one_spelling_twice() {
    for (table, keys) in CLOSED_TABLES {
        let mut seen: Vec<&str> = Vec::new();
        for key in *keys {
            assert!(!seen.contains(key), "{table}: '{key}' is declared twice");
            seen.push(key);
        }
    }
}

/// A closed table with no keys could not be exercised by an accept-every-key
/// test, so the enumeration above would silently stop meaning anything.
#[test]
fn every_closed_table_declares_at_least_one_key() {
    for (table, keys) in CLOSED_TABLES {
        assert!(!keys.is_empty(), "{table} declares no key");
    }
}

/// The one authored constant this build accepts is the one the schema table
/// resolves, and both are the same string in one place.
#[test]
fn the_schema_version_constant_has_one_home() {
    assert_eq!(documents::SCHEMA_VERSION, crate::document::SCHEMA_VERSION);
}

/// Test fixtures spell a document's version line through `schema_line!()`,
/// so the macro must say exactly what an author writes: the vocabulary's key
/// and the one version constant, on a line of its own.
#[test]
fn the_schema_line_spells_the_key_and_the_version() {
    assert_eq!(crate::schema_version!(), documents::SCHEMA_VERSION);
    assert_eq!(
        crate::schema_line!(),
        format!(
            "{} = \"{}\"\n",
            documents::SCHEMA_KEY,
            documents::SCHEMA_VERSION
        )
    );
}

/// The reserved authored names are `Name` invariants rather than TOML keys, so
/// they stay on `Name` and are re-exported — not redeclared — here. Naming
/// them through the grammar module is the whole check: this compiles only
/// while the re-export stands, and comparing the two paths would compare a
/// constant with itself, since they are one symbol.
#[test]
fn the_reserved_authored_names_are_reachable_from_the_grammar() {
    let _: &str = super::RESERVED_PRODUCER_NAME;
    let _: &str = super::RESERVED_PROJECT_SLOT;
}

/// The reserved names reach the authored-grammar family through one re-export,
/// and are the very constants `giwri_domain` defines rather than copies of
/// them.
#[test]
fn the_reserved_names_are_re_exported_from_their_one_home() {
    assert_eq!(
        reserved::ENGINE_STATE_DIRECTORY,
        giwri_domain::ENGINE_STATE_DIRECTORY
    );
    assert_eq!(reserved::GIT_DIRECTORY, giwri_domain::GIT_DIRECTORY);
    assert_eq!(
        reserved::ENGINE_RESERVED_CAPTURE_SEGMENTS,
        giwri_domain::ENGINE_RESERVED_CAPTURE_SEGMENTS
    );
    assert_eq!(
        crate::ENGINE_RESERVED_CAPTURE_SEGMENTS,
        reserved::ENGINE_RESERVED_CAPTURE_SEGMENTS,
        "the array keeps its existing public path through the scope module"
    );
}

/// The authored surface refuses exactly the names the reserved array holds,
/// and it reads them from the re-export rather than from a list of its own.
#[test]
fn a_capture_pattern_naming_a_reserved_directory_is_refused_by_that_name() {
    for name in reserved::ENGINE_RESERVED_CAPTURE_SEGMENTS {
        assert_eq!(
            crate::CapturePattern::new(name).expect_err("the reserved name has no pattern"),
            crate::CapturePatternError::EngineReserved(name)
        );
    }
}
