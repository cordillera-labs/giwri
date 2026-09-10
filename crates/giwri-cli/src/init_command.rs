//! `giwri init`: establish a project root explicitly, with a starter
//! configuration that documents itself.
//!
//! The `giwri.toml` this command writes is the marker every project-state
//! command requires: nothing operates on — or founds a substrate beneath — a
//! directory that was never established as a project, so a mistyped path is
//! a refusal naming this command rather than a stray engine root. Within an
//! initialized project the substrates still come into being on their own
//! first use: the engine substrate on the first `awaken`/`capture`, the
//! definition history on the first `ritual track`. `init` writes a starter
//! whose commented sections describe the surface in place, and refuses to
//! touch a configuration that already exists — it initializes, it never
//! reinitializes.

use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use giwri_definition::SCHEMA_VERSION;
use giwri_domain::ProjectId;
use giwri_definition::grammar::documents::PROJECT_MANIFEST;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The `--json` payload of a successful `init`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitPayload {
    /// The project name the starter configuration declares.
    pub project: String,
    /// The configuration file that was written.
    pub configuration: String,
}

/// The starter `giwri.toml` for a project named `name`.
///
/// Everything beyond the two required declarations is present as commentary:
/// the file teaches its own surface, and every commented option is real —
/// uncommenting it (with real values) must always yield a configuration the
/// current schema accepts.
fn starter_configuration(name: &str) -> String {
    let name = escape_toml_basic_string(name);
    // Minted here and nowhere else. A project's identity is established once,
    // when the project is; every copy of the directory preserves it, and a
    // fork is a deliberate act that mints a new one and records what it
    // derived from. There is no migration command for an already-initialized
    // project: those are edited by hand, by owner decision.
    let id = ProjectId::generate();
    format!(
        r#"# giwri project configuration.
#
# This file and the project's Ritual root documents are one authored surface
# across several files: they declare the same giwri_schema constant, and it
# moves in lockstep when the surface changes. Which paths participate in a
# Capture is answered by this file alone — there is deliberately no separate
# ignore file.

giwri_schema = "{SCHEMA_VERSION}"

[project]
# This project's durable identity: what every observation recorded for it is
# attributed to. A copy of this directory preserves it; only a deliberate fork
# mints a new one. It is a claim, not a credential — nothing in GIWRI consults
# it to decide anything.
id = "{id}"
name = "{name}"

# --- Capture ----------------------------------------------------------------
# `giwri capture` preserves the mutable project root as one immutable,
# durably recorded observation. With no [capture] table the whole project
# root participates. GIWRI's own engine state under .giwri/ is always
# excluded, unconditionally, and Git's .git/ administrative state is never
# captured as project content.
#
# [capture]
# # Narrow what participates; omission means the whole project root.
# include = ["src/", "docs/"]
# # Refine the effective boundary: excluded from whatever include selects.
# exclude = ["target/", "node_modules/"]

# --- Tracked Rituals --------------------------------------------------------
# Project-facing aliases for tracked Ritual definition histories. Establish
# one with `giwri ritual track <path>`: the operation records the history and
# prints the exact stanza to declare here. The values below are schematic —
# the real identities come from that operation's output.
#
# [ritual.build]
# # The tracked document's project-root-relative path.
# path = "ritual.toml"
# # The authoritative Grimoire this alias consumes.
# grimoire = "grimoire:01890000-0000-7000-8000-000000000000"
# # The Bloodline ordinary operations select through, when one is maintained.
# default_bloodline = "bloodline:01890000-0000-7000-8000-000000000000"

# --- What happens next ------------------------------------------------------
# giwri validate <ritual.toml>   parse and graph-validate a Ritual document
# giwri awaken <ritual.toml>     execute its declared entries (within an
#                                initialized project the engine substrate
#                                under .giwri/ is created on first use)
# giwri capture                  preserve this project root as an observation
# giwri ritual track <path>      establish a document's definition history
# giwri why ...                  ask the recorded history why a fact holds
"#
    )
}

/// The project name a root directory implies: its own name, when it has a
/// spellable one.
fn implied_name(project_root: &Path) -> String {
    project_root.file_name().map_or_else(
        || "project".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Escapes `value` as the body of a TOML basic string (the quotes are not
/// included).
///
/// The project label is a free-form human description (see [`Project::name`]
/// in `giwri-definition`), not a constrained identity, so any string is
/// representable — the starter configuration only needs to spell it back as
/// valid TOML rather than splicing it in raw. Backslashes and double quotes
/// are escaped, and control characters (including newlines and tabs) are
/// escaped either by their short form or as a `\u00XX` escape, matching the
/// TOML basic-string grammar.
fn escape_toml_basic_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\u{8}' => escaped.push_str("\\b"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\u{c}' => escaped.push_str("\\f"),
            '\r' => escaped.push_str("\\r"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                use std::fmt::Write as _;
                write!(escaped, "\\u{:04X}", c as u32).expect("a String accepts every write");
            }
            c => escaped.push(c),
        }
    }
    escaped
}

/// The one spelling of "this configuration could not be written", shared by
/// the create fallback and the write itself so both failures read alike.
fn unwritable(configuration: &std::path::Path, source: &std::io::Error) -> GiwriError {
    GiwriError::from(CliError::new(
        configuration.display().to_string(),
        CliErrorKind::UnwritableProjectConfiguration(source.to_string()),
    ))
}

fn summary_line(payload: &InitPayload) -> String {
    format!(
        "initialized project '{}': {} written",
        payload.project, payload.configuration
    )
}

/// Writes the starter configuration for the project rooted at `project_root`.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the refusal: the root is not an existing
/// directory, a `giwri.toml` already exists there (this command never
/// overwrites one), or the file could not be written.
pub fn run(json: bool, project_root: &Path) -> Result<String, GiwriError> {
    if !project_root.is_dir() {
        return Err(GiwriError::from(CliError::new(
            project_root.display().to_string(),
            CliErrorKind::ProjectRootMissing,
        )));
    }
    let configuration = project_root.join(PROJECT_MANIFEST);
    let name = implied_name(project_root);

    // Create the file atomically: `create_new` fails with `AlreadyExists`
    // when anything is already at that path — including a dangling symlink,
    // which on Linux `create_new` refuses rather than following (unlike a
    // separate `exists()` check, which follows symlinks and would report a
    // dangling one as absent). That refusal is the single authority for
    // "already initialized"; there is no separate pre-check, so there is no
    // TOCTOU window between checking and writing.
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&configuration)
        .and_then(|mut file| {
            std::io::Write::write_all(&mut file, starter_configuration(&name).as_bytes())
        })
        .map_err(|source| match source.kind() {
            std::io::ErrorKind::AlreadyExists => GiwriError::from(CliError::new(
                configuration.display().to_string(),
                CliErrorKind::ProjectAlreadyInitialized,
            )),
            _ => unwritable(&configuration, &source),
        })?;

    let payload = InitPayload {
        project: name,
        configuration: configuration.display().to_string(),
    };
    Ok(crate::execute::render_success(
        json,
        Vec::new(),
        payload.clone(),
        |_| summary_line(&payload),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_definition::ProjectConfig;
    use giwri_definition::grammar::project_config::{capture, ritual_binding};
    use std::fs;
    use tempfile::TempDir;

    /// The starter must parse as-written: a generated configuration the
    /// current schema refuses would teach the surface wrongly from the first
    /// minute of a project's life.
    #[test]
    fn the_starter_configuration_parses_at_the_current_schema() {
        let config = ProjectConfig::parse(&starter_configuration("fresh")).unwrap();
        assert_eq!(config.project.name, "fresh");
        assert!(
            config.rituals.is_empty(),
            "the tracked-Ritual stanzas are commentary until `ritual track` supplies real ones"
        );
        assert!(
            config.capture.include.is_none() && config.capture.exclude.is_empty(),
            "the Capture boundary defaults to the whole root until authored"
        );
    }

    /// Every project established is a different project. `init` is the one
    /// place an identity is minted, so two of them must never agree — a shared
    /// identity would attribute two projects' observations to one, and no
    /// later change could take them apart again.
    #[test]
    fn two_initialized_projects_mint_different_identities() {
        let here = TempDir::new().unwrap();
        let there = TempDir::new().unwrap();
        run(false, here.path()).unwrap();
        run(false, there.path()).unwrap();

        let identity = |root: &std::path::Path| {
            ProjectConfig::parse(&fs::read_to_string(root.join("giwri.toml")).unwrap())
                .expect("the starter parses")
                .project
                .id
        };
        assert_ne!(identity(here.path()), identity(there.path()));
    }

    /// The template's commented *stanzas*, uncommented.
    ///
    /// A stanza begins at a commented table header and ends at the first blank
    /// or non-`# ` line; one leading `# ` is stripped from each of its lines,
    /// so a commented prose line inside a stanza stays a comment. Commented
    /// prose outside a stanza is never touched.
    fn uncommented_stanzas(template: &str) -> String {
        let mut stanzas = String::new();
        let mut inside = false;
        for line in template.lines() {
            let Some(body) = line.strip_prefix("# ") else {
                inside = false;
                continue;
            };
            if body.starts_with('[') {
                inside = true;
            }
            if inside {
                stanzas.push_str(body);
                stanzas.push('\n');
            }
        }
        stanzas
    }

    /// Every commented option is real surface, not lore: uncommenting the
    /// template's stanzas exactly as shown must yield a configuration the
    /// current schema accepts. This is the whole guard on the template, which
    /// is prose by design and cannot be assembled from the grammar constants
    /// without becoming unreadable — and it is what caught the template
    /// naming a `[rituals.build]` table the parser reads as `[ritual.<alias>]`.
    #[test]
    fn every_commented_stanza_uncomments_into_a_valid_configuration() {
        let template = starter_configuration("fresh");
        let stanzas = uncommented_stanzas(&template);
        assert!(
            stanzas.contains(&format!("[{}]", capture::TABLE)),
            "the Capture stanza was not recognized"
        );
        assert!(
            stanzas.contains(&format!("[{}.build]", ritual_binding::TABLE)),
            "the tracked-Ritual stanza was not recognized"
        );

        let config = ProjectConfig::parse(&format!("{template}\n{stanzas}"))
            .expect("what the template offers, the current schema accepts");
        assert_eq!(
            config.capture.include.as_ref().map(Vec::len),
            Some(2),
            "the example include patterns are accepted as authored"
        );
        assert_eq!(config.capture.exclude.len(), 2);
        let binding = config
            .rituals
            .get("build")
            .expect("the tracked-Ritual stanza declares its alias");
        assert_eq!(binding.path.as_str(), "ritual.toml");
        assert!(
            binding.default_bloodline.is_some(),
            "the schematic identities are version-7 shaped, as every durable reference must be"
        );
    }

    #[test]
    fn init_writes_the_starter_and_reports_it() {
        let root = TempDir::new().unwrap();
        let rendered = run(false, root.path()).unwrap();
        let name = root.path().file_name().unwrap().to_string_lossy();
        assert!(rendered.contains(&format!("initialized project '{name}'")));
        let written = fs::read_to_string(root.path().join("giwri.toml")).unwrap();
        ProjectConfig::parse(&written).expect("what init writes, the schema accepts");
    }

    #[test]
    fn init_refuses_to_reinitialize() {
        let root = TempDir::new().unwrap();
        run(false, root.path()).unwrap();
        let error = run(false, root.path()).unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "project_already_initialized"
        );
        assert_eq!(
            error.location(),
            root.path().join("giwri.toml").display().to_string()
        );
    }

    /// An unwritable root refuses with the write failure located at the file
    /// it could not create.
    #[test]
    fn an_unwritable_root_is_a_located_refusal() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = TempDir::new().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o555)).unwrap();
        let error = run(false, root.path()).unwrap_err();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_project_configuration"
        );
        assert_eq!(
            error.location(),
            root.path().join("giwri.toml").display().to_string()
        );
    }

    #[test]
    fn a_missing_project_root_is_a_located_refusal() {
        let error = run(false, Path::new("/nonexistent/giwri-init-root")).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "project_root_missing");
    }

    #[test]
    fn the_json_payload_names_the_project_and_the_file() {
        let root = TempDir::new().unwrap();
        let rendered = run(true, root.path()).unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(
            envelope["payload"]["configuration"],
            root.path().join("giwri.toml").display().to_string()
        );
    }

    /// A root spelled as `.` has no file name; the starter still gets a name
    /// rather than an empty one.
    #[test]
    fn a_nameless_root_still_names_its_project() {
        assert_eq!(implied_name(Path::new("/")), "project");
    }

    /// A dangling `giwri.toml` symlink must never be followed: `init` refuses
    /// exactly as it would for a real existing configuration, and the link's
    /// target is never created or truncated.
    #[test]
    fn a_dangling_configuration_symlink_is_refused_without_following_it() {
        use std::os::unix::fs::symlink;
        let root = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let target = outside.path().join("escaped.toml");
        assert!(!target.exists());
        symlink(&target, root.path().join("giwri.toml")).unwrap();

        let error = run(false, root.path()).unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "project_already_initialized"
        );
        assert!(
            !target.exists(),
            "the dangling symlink's target must never be created by init"
        );
    }

    /// The plain existing-file case (no symlink involved) still refuses, now
    /// via the atomic-create path rather than a separate `exists()` check.
    #[test]
    fn init_still_refuses_a_plain_existing_configuration() {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join("giwri.toml"), "not a real config").unwrap();
        let error = run(false, root.path()).unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "project_already_initialized"
        );
        assert_eq!(
            fs::read_to_string(root.path().join("giwri.toml")).unwrap(),
            "not a real config",
            "an existing file's content must never be overwritten"
        );
    }

    /// A quote in the directory name must not break out of the TOML string:
    /// the written configuration still parses, and the name round-trips.
    #[test]
    fn a_quote_bearing_directory_name_escapes_into_valid_toml() {
        let parent = TempDir::new().unwrap();
        let root = parent.path().join("we\"ird");
        fs::create_dir(&root).unwrap();
        let rendered = run(false, &root).unwrap();
        assert!(rendered.contains("initialized project"));
        let written = fs::read_to_string(root.join("giwri.toml")).unwrap();
        let config = ProjectConfig::parse(&written)
            .expect("an escaped quote in the name must still parse as valid TOML");
        assert_eq!(config.project.name, "we\"ird");
    }

    /// A newline (and other control characters) in the directory name must be
    /// escaped rather than splicing a raw line break into the TOML string.
    /// Every short-form escape arm, plus the numeric fallback, spelled out
    /// and parsed back.
    #[test]
    fn every_control_escape_form_round_trips() {
        let name = "a\u{8}b\tc\u{c}d\re\u{1}f";
        assert_eq!(escape_toml_basic_string(name), "a\\bb\\tc\\fd\\re\\u0001f");
        let configuration = starter_configuration(name);
        let parsed = giwri_definition::ProjectConfig::parse(&configuration)
            .expect("every escaped control character parses back");
        assert_eq!(parsed.project.name, name);
    }

    #[test]
    fn a_newline_bearing_name_is_escaped() {
        assert_eq!(escape_toml_basic_string("a\nb"), "a\\nb");
        assert_eq!(escape_toml_basic_string("a\\b\"c"), "a\\\\b\\\"c");
        assert_eq!(escape_toml_basic_string("a\u{1}b"), "a\\u0001b");

        let config = ProjectConfig::parse(&starter_configuration("line\nbreak")).unwrap();
        assert_eq!(config.project.name, "line\nbreak");
    }
}
