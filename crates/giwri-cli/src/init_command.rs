//! `giwri init`: establish a project root explicitly, with a starter
//! configuration that documents itself.
//!
//! The `giwri.toml` this command writes is the marker every project-state
//! command requires: nothing operates on — or founds a substrate beneath — a
//! directory that was never established as a project, so a mistyped path is
//! a refusal naming this command rather than a stray engine root. Within an
//! initialized project the substrates still come into being on their own
//! first use: the engine substrate on the first `invoke`/`capture`, the
//! definition history on the first `ritual track`. `init` writes a starter
//! whose commented sections describe the surface in place, and refuses to
//! touch a configuration that already exists — it initializes, it never
//! reinitializes.

use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use giwri_domain::ProjectId;
use giwri_grammar::vocabulary::documents::PROJECT_MANIFEST;
use giwri_grammar::vocabulary::reserved::ENGINE_RESERVED_CAPTURE_SEGMENTS;
use giwri_grammar::{CapturePattern, SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Directories this repository ships as build output rather than authored
/// content, excluded from a generated mapping when they are present.
///
/// This is shipped policy, not a runtime choice: an author who wants one
/// captured moves it from `exclude` to `include`, in a file they can see.
const INIT_EXCLUDED_BUILD_DIRS: [&str; 6] = [
    "target",
    "node_modules",
    "build",
    "dist",
    "vendor",
    "__pycache__",
];

/// The broad `[capture]` mapping explicitly requested by `--grant-existing`.
///
/// It is one listing, top level only: no descent and no content inspection.
/// The root's `.gitignore`, when it has one, is read only to annotate the
/// grant (see [`gitignore_plain_names`]); it never changes what is granted.
/// The names are sorted because `read_dir` order is not
/// stable. This is deliberately not the default: representable non-hidden
/// entries other than the shipped build-output names become includes, so
/// credential files and private exports can be included. Hidden and known
/// build-output names become excludes. The command flag is the explicit
/// operator choice; the generated manifest also tells the author to review
/// the grant before capturing.
///
/// An entry with no [`CapturePattern`] spelling — a backslash, a control
/// character, or a name that is not UTF-8 at all — is omitted from both lists
/// and counted in a comment. Refusing to establish a project because one
/// filename is unspellable is worse than a visible incomplete mapping, and
/// omitting keeps this module's own invariant: what `init` writes, the
/// current schema accepts.
///
/// # Errors
///
/// Returns the [`std::io::Error`] the listing failed with. The opt-in mapping
/// is never written if its listing could not be derived.
fn capture_block(root: &Path) -> Result<String, std::io::Error> {
    let mut names = entry_names(std::fs::read_dir(root)?)?;
    names.sort();

    let mut include = Vec::new();
    let mut exclude = Vec::new();
    let mut omitted = 0_usize;
    for name in &names {
        let Some(name) = name.to_str() else {
            omitted += 1;
            continue;
        };
        // The manifest is project-reserved and captured without being listed;
        // the engine-reserved directories are never captured and may not be
        // named at all.
        if name == PROJECT_MANIFEST || ENGINE_RESERVED_CAPTURE_SEGMENTS.contains(&name) {
            continue;
        }
        if CapturePattern::new(name).is_err() {
            omitted += 1;
            continue;
        }
        if name.starts_with('.') || INIT_EXCLUDED_BUILD_DIRS.contains(&name) {
            exclude.push(name);
        } else {
            include.push(name);
        }
    }

    let mut block = format!(
        concat!(
            "# --- Capture ----------------------------------------------------------------\n",
            "# `giwri capture` preserves the mutable project root as one immutable,\n",
            "# durably recorded observation. What participates is exactly what `include`\n",
            "# grants: a path no entry covers is not captured, and there is no whole-root\n",
            "# default — `include = []` is how a project says it captures nothing. The\n",
            "# {} is always captured. Tracked Ritual documents must be covered by\n",
            "# this grant; they do not widen it. GIWRI engine state under .giwri/ is\n",
            "# excluded unconditionally; Git's .git/ administrative state is never\n",
            "# captured as project content.\n",
            "#\n",
            "# `--grant-existing` explicitly granted these representable visible\n",
            "# top-level entries without inspecting contents. Review this grant before\n",
            "# the first capture, and edit it to the project's intended boundary.\n",
        ),
        PROJECT_MANIFEST
    );
    let listed = gitignore_plain_names(root);
    let ignored: Vec<&str> = include
        .iter()
        .copied()
        .filter(|name| listed.contains(*name))
        .collect();
    if !ignored.is_empty() {
        use std::fmt::Write as _;
        let names: Vec<String> = ignored.iter().map(|name| format!("\"{name}\"")).collect();
        writeln!(
            block,
            "#\n# .gitignore also lists these granted entries, so review them first:\n# {}",
            names.join(", "),
        )
        .expect("a String accepts every write");
    }
    if omitted > 0 {
        use std::fmt::Write as _;
        writeln!(
            block,
            "#\n# {omitted} entr{} omitted: no portable Capture spelling exists for {} name.",
            if omitted == 1 { "y was" } else { "ies were" },
            if omitted == 1 { "that" } else { "those" },
        )
        .expect("a String accepts every write");
    }
    if include.is_empty() && exclude.is_empty() {
        block.push_str(concat!(
            "#\n",
            "# This root held nothing to map. An empty grant captures no project\n",
            "# content at all, and reports nothing unmapped, however the root fills\n",
            "# up later: add what participates here.\n",
        ));
    }
    block.push_str("[capture]\n");
    {
        use std::fmt::Write as _;
        writeln!(block, "include = {}", toml_array(&include))
            .expect("a String accepts every write");
        if !exclude.is_empty() {
            writeln!(block, "exclude = {}", toml_array(&exclude))
                .expect("a String accepts every write");
        }
    }
    block.push_str(concat!(
        "# What to do about a path under this root that no entry above maps:\n",
        "# \"warn\" (the default) or \"refuse\". `giwri status` reports unmapped\n",
        "# paths; `refuse` also blocks admission when the project boundary is\n",
        "# broader than this machine's observed paths.\n",
        "# unmapped = \"warn\"\n",
    ));
    Ok(block)
}

/// Collects directory entry names while preserving an iterator's first error.
fn entry_names(
    entries: impl Iterator<Item = Result<std::fs::DirEntry, std::io::Error>>,
) -> Result<Vec<std::ffi::OsString>, std::io::Error> {
    entries
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect()
}

/// The plain top-level names `root/.gitignore` lists, in one of the spellings
/// `.gitignore` uses for a directory or file at the root.
///
/// This annotates the grant only and is not gitignore matching: a `.gitignore`
/// that cannot be read as UTF-8 text, or cannot be read at all, lists nothing
/// and never fails the command.
fn gitignore_plain_names(root: &Path) -> std::collections::BTreeSet<String> {
    std::fs::read_to_string(root.join(".gitignore")).map_or_else(
        |_| std::collections::BTreeSet::new(),
        |text| {
            text.lines()
                .filter_map(plain_gitignore_name)
                .map(str::to_owned)
                .collect()
        },
    )
}

/// The name a `.gitignore` line spells, when the line is exactly one plain
/// top-level name with at most one leading and one trailing slash.
///
/// Comments, blank lines, negations, nested paths and globs are not names and
/// yield `None`, as does anything else `.gitignore` would read differently.
fn plain_gitignore_name(line: &str) -> Option<&str> {
    let name = line.strip_prefix('/').unwrap_or(line);
    let name = name.strip_suffix('/').unwrap_or(name);
    let plain = !name.is_empty()
        && !name.starts_with(['#', '!'])
        && !name.contains(['/', '\\', '*', '?', '[', ']']);
    plain.then_some(name)
}

/// The safe default `[capture]` block: a new project grants no root content
/// until its author chooses and reviews entries.
fn empty_capture_block() -> String {
    String::from(concat!(
        "# --- Capture ----------------------------------------------------------------\n",
        "# A new project starts with no project-root content granted. Add only\n",
        "# paths you have reviewed to `include` before the first capture. To opt\n",
        "# into a broad top-level mapping instead, initialize with\n",
        "# `giwri init --grant-existing` and review the generated grant.\n",
        "[capture]\n",
        "include = []\n",
        "# What to do about a path under this root that no entry above maps:\n",
        "# \"warn\" (the default) or \"refuse\". `giwri status` reports unmapped\n",
        "# paths; `refuse` also blocks admission when the project boundary is\n",
        "# broader than this machine's observed paths.\n",
        "# unmapped = \"warn\"\n",
    ))
}

/// A TOML array of basic strings.
fn toml_array(entries: &[&str]) -> String {
    let rendered: Vec<String> = entries
        .iter()
        .map(|entry| format!("\"{}\"", escape_toml_basic_string(entry)))
        .collect();
    format!("[{}]", rendered.join(", "))
}

/// The `--json` payload of a successful `init`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitPayload {
    /// The project name the starter configuration declares.
    pub project: String,
    /// The configuration file that was written.
    pub configuration: String,
}

/// The starter `giwri.toml` for a project named `name`, carrying `capture`
/// as its generated Capture mapping.
///
/// Everything beyond the required declarations is present as commentary: the
/// file teaches its own surface, and every commented option is real —
/// uncommenting it (with real values) must always yield a configuration the
/// current schema accepts. The `[capture]` block is the exception, and it is
/// generated rather than commented: `include` is required, so a project
/// cannot be established with a commented-out one.
fn starter_configuration(name: &str, capture: &str) -> String {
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

{capture}
# --- Tracked Rituals --------------------------------------------------------
# Project-facing aliases for tracked Ritual definition histories. Establish
# one with `giwri ritual track <path>`: the operation records the history and
# prints the exact stanza to declare here. The values below are schematic —
# the real identities come from that operation's output. The bound path must
# also be covered by [capture].include; a Ritual binding does not widen it.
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
# giwri invoke <ritual.toml>     execute its declared entries (within an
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
/// in `giwri-grammar`), not a constrained identity, so any string is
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

fn summary_line(payload: &InitPayload, grant_existing: bool) -> String {
    if grant_existing {
        format!(
            "initialized project '{}': {} written (review the generated Capture grant before capturing)",
            payload.project, payload.configuration
        )
    } else {
        format!(
            "initialized project '{}': {} written (Capture grant is empty; add reviewed paths to capture.include before capturing)",
            payload.project, payload.configuration
        )
    }
}

/// Writes the starter configuration for the project rooted at `project_root`.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the refusal: the root is not an existing
/// directory, a `giwri.toml` already exists there (this command never
/// overwrites one), or the file could not be written.
pub fn run(json: bool, project_root: &Path, grant_existing: bool) -> Result<String, GiwriError> {
    if !project_root.is_dir() {
        return Err(GiwriError::from(CliError::new(
            project_root.display().to_string(),
            CliErrorKind::ProjectRootMissing,
        )));
    }
    let configuration = project_root.join(PROJECT_MANIFEST);
    let name = implied_name(project_root);
    // Listing is opt-in because every generated include is a grant, and a
    // visible path can contain secrets. The default establishes an empty
    // grant; `--grant-existing` is an explicit choice to map the root.
    let capture = if grant_existing {
        capture_block(project_root).map_err(|source| {
            GiwriError::from(CliError::new(
                project_root.display().to_string(),
                CliErrorKind::ProjectRootUnreadable(source.to_string()),
            ))
        })?
    } else {
        empty_capture_block()
    };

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
            std::io::Write::write_all(&mut file, starter_configuration(&name, &capture).as_bytes())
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
        |_| summary_line(&payload, grant_existing),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::ProjectConfig;
    use giwri_grammar::vocabulary::project_config::{capture, ritual_binding};
    use std::fs;
    use tempfile::TempDir;

    /// The starter must parse as-written: a generated configuration the
    /// current schema refuses would teach the surface wrongly from the first
    /// minute of a project's life.
    /// A root holding the entries `names` implies.
    fn populated(names: &[&str]) -> TempDir {
        let root = TempDir::new().unwrap();
        for name in names {
            fs::write(root.path().join(name), b"x").unwrap();
        }
        root
    }

    #[test]
    fn entry_listing_propagates_an_iterator_error() {
        let error = entry_names(std::iter::once(Err::<std::fs::DirEntry, _>(
            std::io::Error::other("entry disappeared"),
        )))
        .expect_err("a failed directory entry prevents a partial grant");
        assert_eq!(error.to_string(), "entry disappeared");
    }

    #[test]
    fn the_starter_configuration_parses_at_the_current_schema() {
        let config =
            ProjectConfig::parse(&starter_configuration("fresh", &empty_capture_block())).unwrap();
        assert_eq!(config.project.name, "fresh");
        assert!(
            config.rituals.is_empty(),
            "the tracked-Ritual stanzas are commentary until `ritual track` supplies real ones"
        );
        assert_eq!(
            config.capture.include.len(),
            0,
            "the safe starter does not grant existing project content"
        );
    }

    /// The explicit `--grant-existing` mapping preserves the previous
    /// deterministic top-level suggestion when the author requests it.
    #[test]
    fn init_maps_the_root_it_listed_into_an_include_and_an_exclude() {
        let root = populated(&["src", "docs", "target", ".env", "node_modules", "README.md"]);
        let block = capture_block(root.path()).unwrap();
        assert!(
            block.contains("include = [\"README.md\", \"docs\", \"src\"]"),
            "{block}"
        );
        assert!(
            block.contains("exclude = [\".env\", \"node_modules\", \"target\"]"),
            "{block}"
        );
        assert_eq!(
            block,
            capture_block(root.path()).unwrap(),
            "two inits over one root produce one block, so the listing is sorted"
        );
    }

    /// The generated Capture lists never name engine-reserved paths or the
    /// automatically captured manifest; prose may explain all three.
    #[test]
    fn the_reserved_names_are_absent_from_the_generated_capture_lists() {
        let root = TempDir::new().unwrap();
        fs::create_dir(root.path().join(".giwri")).unwrap();
        fs::create_dir(root.path().join(".git")).unwrap();
        fs::write(root.path().join("giwri.toml"), b"x").unwrap();
        fs::write(root.path().join("src"), b"x").unwrap();
        let block = capture_block(root.path()).unwrap();
        let include = block
            .lines()
            .find(|line| line.starts_with("include = "))
            .expect("the generated block states its include grant");
        assert_eq!(include, "include = [\"src\"]", "{block}");
        assert!(
            !block.lines().any(|line| line.starts_with("exclude = ")),
            "no exclude is needed: {block}"
        );
    }

    /// An empty root gets an empty grant and the consequence stated in the
    /// file, because an empty grant captures nothing however the root fills up
    /// later.
    #[test]
    fn an_empty_root_gets_an_empty_grant_and_says_what_that_means() {
        let root = TempDir::new().unwrap();
        let block = capture_block(root.path()).unwrap();
        assert!(block.contains("include = []"), "{block}");
        assert!(!block.contains("exclude ="), "{block}");
        assert!(block.contains("captures no project"), "{block}");
        ProjectConfig::parse(&starter_configuration("empty", &block))
            .expect("what init writes, the schema accepts");
    }

    /// A filename with no portable Capture spelling is omitted from both
    /// lists and counted, rather than refusing to establish the project or
    /// writing a manifest the schema would refuse.
    ///
    /// Two ways a name can be unspellable, and both are met here: a name that
    /// is valid UTF-8 but holds a character the scope vocabulary refuses, and
    /// a name that is not UTF-8 at all — which the operating system admits and
    /// no authored surface can express.
    #[test]
    fn an_unspellable_entry_is_omitted_and_counted() {
        use std::os::unix::ffi::OsStrExt as _;
        let root = populated(&["src", "od\\d"]);
        let block = capture_block(root.path()).unwrap();
        assert!(block.contains("include = [\"src\"]"), "{block}");
        assert!(block.contains("1 entry was omitted"), "{block}");
        ProjectConfig::parse(&starter_configuration("odd", &block))
            .expect("what init writes, the schema accepts");

        fs::write(
            root.path()
                .join(std::ffi::OsStr::from_bytes(&[0xFF, 0xFE, b'x'])),
            b"x",
        )
        .unwrap();
        let block = capture_block(root.path()).unwrap();
        assert!(block.contains("include = [\"src\"]"), "{block}");
        assert!(block.contains("2 entries were omitted"), "{block}");
        ProjectConfig::parse(&starter_configuration("odder", &block))
            .expect("what init writes, the schema accepts");
    }

    /// The explicit broad mapping refuses a root that cannot be listed,
    /// before it writes any manifest.
    #[test]
    fn an_unlistable_root_is_a_located_refusal_that_writes_nothing() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = TempDir::new().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o000)).unwrap();
        let error = run(false, root.path(), true).unwrap_err();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(crate::error_code::code(&error), "project_root_unreadable");
        assert_eq!(error.location(), root.path().display().to_string());
        assert!(
            !root.path().join("giwri.toml").exists(),
            "no manifest is written when the mapping could not be derived"
        );
    }

    /// A root holding `names` and a `.gitignore` with the bytes `ignore`.
    fn with_gitignore(names: &[&str], ignore: &[u8]) -> TempDir {
        let root = populated(names);
        fs::write(root.path().join(".gitignore"), ignore).unwrap();
        root
    }

    const GITIGNORE_NOTE: &str = ".gitignore also lists these granted entries";

    /// Each plain spelling of a top-level name — bare, one leading slash, one
    /// trailing slash, both — names the granted entry, which stays in `include`.
    #[test]
    fn a_gitignore_plain_name_is_called_out_in_any_of_its_spellings() {
        for ignore in ["cache", "/cache", "cache/", "/cache/"] {
            let root = with_gitignore(&["cache", "src"], format!("{ignore}\n").as_bytes());
            let block = capture_block(root.path()).unwrap();
            assert!(block.contains(GITIGNORE_NOTE), "{ignore}: {block}");
            assert!(block.contains("# \"cache\"\n"), "{ignore}: {block}");
            assert!(
                block.contains("include = [\"cache\", \"src\"]"),
                "the grant is unchanged: {block}"
            );
            let written = starter_configuration("ignored", &block);
            let config = ProjectConfig::parse(&written)
                .expect("a configuration with the call-out comment parses");
            assert_eq!(config.capture.include.len(), 2, "{ignore}");
        }
    }

    /// Matching names are listed in sorted order whatever order `.gitignore`
    /// names them in, and only granted entries are named.
    #[test]
    fn called_out_entries_are_named_in_sorted_order() {
        let root = with_gitignore(
            &["zeta", "alpha", "mid", "kept"],
            b"zeta\nalpha/\nmid\nunknown\n",
        );
        let block = capture_block(root.path()).unwrap();
        assert!(
            block.contains("# \"alpha\", \"mid\", \"zeta\"\n"),
            "{block}"
        );
        assert!(!block.contains("unknown"), "{block}");
        assert!(!block.contains("# \"kept\""), "{block}");
    }

    /// Every line that is not exactly one plain top-level name is ignored, so
    /// the block is byte-identical to one generated with no `.gitignore` at all.
    #[test]
    fn every_other_gitignore_line_is_ignored() {
        let names = ["cache", "logs", "src", "docs"];
        let ignored = b"# cache\n\n!src\nlogs/sub\n*.log\ncache/*\n/docs/x\n//cache\ncache \n/\n";
        // An empty `.gitignore` is the baseline: the file is itself a hidden
        // root entry, so it appears in `exclude` either way.
        let without = capture_block(with_gitignore(&names, b"").path()).unwrap();
        let with = capture_block(with_gitignore(&names, ignored).path()).unwrap();
        assert_eq!(with, without);
        assert!(!with.contains(GITIGNORE_NOTE), "{with}");
    }

    /// A `.gitignore` that cannot be read as UTF-8 text, or cannot be read at
    /// all (here, a directory of that name), annotates nothing and never fails
    /// the command.
    #[test]
    fn an_unreadable_gitignore_annotates_nothing_and_never_fails_init() {
        let without = capture_block(with_gitignore(&["cache"], b"").path()).unwrap();

        let binary = with_gitignore(&["cache"], &[0xFF, 0xFE, b'\n', b'c', b'a']);
        assert_eq!(capture_block(binary.path()).unwrap(), without);

        let directory = populated(&["cache"]);
        fs::create_dir(directory.path().join(".gitignore")).unwrap();
        assert_eq!(capture_block(directory.path()).unwrap(), without);

        let rendered = run(false, directory.path(), true).expect("init still succeeds");
        assert!(rendered.contains("initialized project"), "{rendered}");
        let written = fs::read_to_string(directory.path().join("giwri.toml")).unwrap();
        ProjectConfig::parse(&written).expect("the generated mapping parses");
    }

    /// Every project established is a different project. `init` is the one
    /// place an identity is minted, so two of them must never agree — a shared
    /// identity would attribute two projects' observations to one, and no
    /// later change could take them apart again.
    #[test]
    fn two_initialized_projects_mint_different_identities() {
        let here = TempDir::new().unwrap();
        let there = TempDir::new().unwrap();
        run(false, here.path(), false).unwrap();
        run(false, there.path(), false).unwrap();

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
    /// template's stanzas with the binding's path explicitly granted must yield
    /// a configuration the current schema accepts. This guards the template,
    /// which is prose by design and cannot be assembled from grammar constants
    /// without becoming unreadable — and it caught the old `[rituals.build]`
    /// spelling the parser did not recognize.
    #[test]
    fn every_commented_stanza_round_trips_when_its_path_is_explicitly_granted() {
        let template = starter_configuration("fresh", &empty_capture_block());
        let stanzas = uncommented_stanzas(&template);
        assert!(
            !stanzas.contains(&format!("[{}]", capture::TABLE)),
            "the Capture block is generated, not commented: a second [capture] table \
             would make the concatenation below a duplicate-key refusal"
        );
        assert!(
            stanzas.contains(&format!("[{}.build]", ritual_binding::TABLE)),
            "the tracked-Ritual stanza was not recognized"
        );

        let granted = template.replace("include = []", "include = [\"ritual.toml\"]");
        let config = ProjectConfig::parse(&format!("{granted}\n{stanzas}"))
            .expect("what the template offers, the current schema accepts");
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
        let rendered = run(false, root.path(), false).unwrap();
        let name = root.path().file_name().unwrap().to_string_lossy();
        assert!(rendered.contains(&format!("initialized project '{name}'")));
        assert!(rendered.contains("Capture grant is empty"), "{rendered}");
        let written = fs::read_to_string(root.path().join("giwri.toml")).unwrap();
        let config = ProjectConfig::parse(&written).expect("what init writes, the schema accepts");
        assert_eq!(
            config.capture.include,
            [] as [giwri_grammar::CapturePattern; 0]
        );
    }

    #[test]
    fn explicit_grant_existing_maps_the_root_and_warns_to_review_it() {
        let root = populated(&["src", "README.md", "credentials.json"]);
        let rendered = run(false, root.path(), true).unwrap();
        assert!(rendered.contains("review the generated Capture grant"));
        let written = fs::read_to_string(root.path().join("giwri.toml")).unwrap();
        let config = ProjectConfig::parse(&written).expect("the generated mapping parses");
        assert_eq!(
            config.capture.include.len(),
            3,
            "the explicit flag grants visible representable entries, including sensitive names"
        );
        assert!(written.contains("Review this grant before"));
    }

    #[test]
    fn init_refuses_to_reinitialize() {
        let root = TempDir::new().unwrap();
        run(false, root.path(), false).unwrap();
        let error = run(false, root.path(), false).unwrap_err();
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
        let error = run(false, root.path(), false).unwrap_err();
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
        let error = run(false, Path::new("/nonexistent/giwri-init-root"), false).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "project_root_missing");
    }

    #[test]
    fn the_json_payload_names_the_project_and_the_file() {
        let root = TempDir::new().unwrap();
        let rendered = run(true, root.path(), false).unwrap();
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

        let error = run(false, root.path(), false).unwrap_err();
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
        let error = run(false, root.path(), false).unwrap_err();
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
        let rendered = run(false, &root, false).unwrap();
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
        let configuration = starter_configuration(name, "[capture]\ninclude = []\n");
        let parsed = giwri_grammar::ProjectConfig::parse(&configuration)
            .expect("every escaped control character parses back");
        assert_eq!(parsed.project.name, name);
    }

    #[test]
    fn a_newline_bearing_name_is_escaped() {
        assert_eq!(escape_toml_basic_string("a\nb"), "a\\nb");
        assert_eq!(escape_toml_basic_string("a\\b\"c"), "a\\\\b\\\"c");
        assert_eq!(escape_toml_basic_string("a\u{1}b"), "a\\u0001b");

        let config = ProjectConfig::parse(&starter_configuration(
            "line\nbreak",
            "[capture]\ninclude = []\n",
        ))
        .unwrap();
        assert_eq!(config.project.name, "line\nbreak");
    }
}
