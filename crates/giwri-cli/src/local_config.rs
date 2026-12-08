//! The machine-local configuration file, and the one place the two scopes of
//! the unmapped policy are combined.
//!
//! `giwri.toml` is the project's authored surface: it travels with the project,
//! it is recorded, and every replica reads the same one. This file is the
//! opposite of that in every respect. It belongs to one machine and one
//! account, it is never recorded, never replicated and never merged, and the
//! only thing it can do is *escalate* a policy the project already states —
//! which is why the combination below is an `OR` rather than an override.
//! `docs/decentralized-project-state.md` says why a local policy must not enter
//! history at all: a fact about one operator's host is not a fact about the
//! project, and a replica that merged one would be asserting something it has
//! no evidence for.
//!
//! # Where it is
//!
//! `$XDG_CONFIG_HOME/giwri/config.toml`, defaulting to
//! `~/.config/giwri/config.toml`, with `GIWRI_CONFIG` naming a file directly
//! and taking precedence over both. An absent file is not an error: it is the
//! defaults. `docs/packaging-and-host-integration.md` states the location
//! beside the sandbox helper's, which is the other host-integration fact this
//! binary resolves from the environment.
//!
//! # Why the search is a value
//!
//! [`LocalConfigSearch`] is built from the host by
//! [`LocalConfigSearch::of_this_process`] and by hand everywhere else — the
//! shape `giwri_sandbox`'s `HelperSearch` and `giwri_engine`'s `NixEnvironment`
//! already use, and the only testable one: `std::env::set_var` is `unsafe` in
//! the 2024 edition and this workspace forbids `unsafe` outright, so a test
//! that mutated the process environment could not be written at all.

use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use giwri_grammar::UnmappedPolicy;
use std::path::{Path, PathBuf};

/// The variable that names the machine-local configuration file directly.
pub(crate) const CONFIG_VARIABLE: &str = "GIWRI_CONFIG";

/// The required schema declaration, and the only version this binary reads.
const SCHEMA_KEY: &str = "giwri_local_schema";
const SCHEMA_VERSION: &str = "0.1.0";

/// The one key the file may carry, under the one table it may carry it in.
const CAPTURE_TABLE: &str = "capture";
const UNMAPPED_KEY: &str = "unmapped";

/// The layers to search, in order: the stated override, then the XDG
/// configuration home, then the account's home.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalConfigSearch {
    stated: Option<PathBuf>,
    xdg_config_home: Option<PathBuf>,
    home: Option<PathBuf>,
}

impl LocalConfigSearch {
    /// The search with `stated` overriding, and the two directory layers
    /// beneath it.
    pub(crate) const fn new(
        stated: Option<PathBuf>,
        xdg_config_home: Option<PathBuf>,
        home: Option<PathBuf>,
    ) -> Self {
        Self {
            stated,
            xdg_config_home,
            home,
        }
    }

    /// The search this process is subject to.
    pub(crate) fn of_this_process() -> Self {
        Self::new(
            std::env::var_os(CONFIG_VARIABLE).map(PathBuf::from),
            std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
            std::env::var_os("HOME").map(PathBuf::from),
        )
    }

    /// The file this search names, if it names one at all.
    ///
    /// The stated override wins outright and is *not* checked for existence
    /// here — an operator who names a file that is not there has made a
    /// mistake worth reporting, which the read below does. The two directory
    /// layers are conveniences, so an absent file under either is simply no
    /// file. A present non-file or a candidate whose metadata cannot be read
    /// is passed through to `read_to_string`, which reports it rather than
    /// silently dropping a local refusal policy.
    fn located(&self) -> Option<PathBuf> {
        if let Some(stated) = &self.stated {
            return Some(stated.clone());
        }
        let candidate = |base: &Path| base.join("giwri").join("config.toml");
        if let Some(xdg) = &self.xdg_config_home {
            return implicit_candidate(candidate(xdg));
        }
        implicit_candidate(candidate(&self.home.as_ref()?.join(".config")))
    }
}

/// Keeps every implicit candidate except one that is definitely absent.
///
/// `Path::is_file` collapses directories and metadata errors into `false`.
/// That made a damaged or inaccessible local config indistinguishable from
/// no config, potentially relaxing an operator's `refuse` policy. Here only
/// `NotFound` means defaults; other candidates reach `read_to_string` and its
/// located unreadable-file error. `symlink_metadata` also keeps a dangling
/// candidate visible so it cannot silently fall through to defaults.
fn implicit_candidate(path: PathBuf) -> Option<PathBuf> {
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Ok(_) | Err(_) => Some(path),
    }
}

/// What the machine-local file states, and where it was read from.
///
/// The source travels with the value because an operator who meets a refusal
/// needs the file to edit, not the name of a scope.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct LocalConfig {
    unmapped: UnmappedPolicy,
    source: Option<PathBuf>,
}

impl LocalConfig {
    /// Reads the file `search` names, or the defaults when it names none.
    ///
    /// # Errors
    ///
    /// Returns [`GiwriError`] located at the file when it cannot be read, is
    /// not TOML, does not declare `giwri_local_schema = "0.1.0"`, carries a key
    /// this binary does not read, or states a value the closed pair does not
    /// admit.
    pub(crate) fn read(search: &LocalConfigSearch) -> Result<Self, GiwriError> {
        let Some(path) = search.located() else {
            return Ok(Self::default());
        };
        let located = |message: String| {
            GiwriError::from(CliError::new(
                path.display().to_string(),
                CliErrorKind::MalformedLocalConfig(message),
            ))
        };
        let text = std::fs::read_to_string(&path).map_err(|source| {
            GiwriError::from(CliError::new(
                path.display().to_string(),
                CliErrorKind::UnreadableFile(source.to_string()),
            ))
        })?;
        let table: toml::Table = text
            .parse()
            .map_err(|error: toml::de::Error| located(error.message().to_owned()))?;

        match table.get(SCHEMA_KEY).and_then(toml::Value::as_str) {
            Some(SCHEMA_VERSION) => {}
            Some(other) => {
                return Err(located(format!(
                    "{SCHEMA_KEY} is '{other}', and this binary reads '{SCHEMA_VERSION}'"
                )));
            }
            None => {
                return Err(located(format!(
                    "every machine-local configuration states {SCHEMA_KEY} = \"{SCHEMA_VERSION}\""
                )));
            }
        }

        let mut unmapped = UnmappedPolicy::default();
        for (key, value) in &table {
            match key.as_str() {
                SCHEMA_KEY => {}
                CAPTURE_TABLE => {
                    unmapped = read_capture(value, &located)?;
                }
                other => return Err(located(unknown(other, [SCHEMA_KEY, CAPTURE_TABLE]))),
            }
        }

        Ok(Self {
            unmapped,
            source: Some(path),
        })
    }
}

/// The `[capture]` table's one key.
fn read_capture(
    value: &toml::Value,
    located: &impl Fn(String) -> GiwriError,
) -> Result<UnmappedPolicy, GiwriError> {
    let table = value
        .as_table()
        .ok_or_else(|| located(format!("[{CAPTURE_TABLE}] is a table")))?;
    let mut unmapped = UnmappedPolicy::default();
    for (key, value) in table {
        if key.as_str() == UNMAPPED_KEY {
            let stated = value
                .as_str()
                .ok_or_else(|| located(format!("{CAPTURE_TABLE}.{UNMAPPED_KEY} is a string")))?;
            unmapped = match stated {
                "warn" => UnmappedPolicy::Warn,
                "refuse" => UnmappedPolicy::Refuse,
                other => {
                    return Err(located(format!(
                        "{CAPTURE_TABLE}.{UNMAPPED_KEY} is '{other}', and the closed pair is \
                         'warn' or 'refuse'"
                    )));
                }
            };
        } else {
            return Err(located(unknown(
                &format!("{CAPTURE_TABLE}.{key}"),
                [UNMAPPED_KEY],
            )));
        }
    }
    Ok(unmapped)
}

/// One refusal shape for a key this binary does not read, wherever it sits.
fn unknown<const N: usize>(found: &str, admitted: [&str; N]) -> String {
    format!(
        "'{found}' is not a key this binary reads; the machine-local \
         configuration carries exactly {}",
        admitted
            .iter()
            .map(|key| format!("'{key}'"))
            .collect::<Vec<_>>()
            .join(" and ")
    )
}

/// Where the effective unmapped policy came from, kept beside the effective
/// value so a refusal can say which scope demanded it and which file to edit.
///
/// Spelled with its subject because `crate::provenance` already owns the bare
/// word for execution attribution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PolicyProvenance {
    /// What `giwri.toml`'s `[capture] unmapped` states.
    pub(crate) project: UnmappedPolicy,
    /// What the machine-local file states, or the default when there is none.
    pub(crate) local: UnmappedPolicy,
    /// The machine-local file actually read, or `None` when there was none.
    pub(crate) source: Option<PathBuf>,
}

/// The effective policy, and where each scope stood.
///
/// The two scopes combine by `OR`: `refuse` from either is `refuse`. It is the
/// one home of that combination because three callers need it — `capture`,
/// `invoke`, and the operator report that reads the same resolution — and a
/// resolution placed inside one command is one the others either re-implement
/// or reach across for.
///
/// A local scope can only ever escalate. It cannot relax a project that states
/// `refuse`, because that would let one machine quietly admit what the project
/// says must not be admitted.
pub(crate) fn resolve_unmapped_policy(
    project: &giwri_grammar::ProjectConfig,
    local: &LocalConfig,
) -> (UnmappedPolicy, PolicyProvenance) {
    let project_policy = project.capture.unmapped;
    let effective =
        if project_policy == UnmappedPolicy::Refuse || local.unmapped == UnmappedPolicy::Refuse {
            UnmappedPolicy::Refuse
        } else {
            UnmappedPolicy::Warn
        };
    (
        effective,
        PolicyProvenance {
            project: project_policy,
            local: local.unmapped,
            source: local.source.clone(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn project(capture: &str) -> giwri_grammar::ProjectConfig {
        giwri_grammar::ProjectConfig::parse(&format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"src/\"]\n{capture}", giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        ))
        .expect("the fixture configuration parses")
    }

    fn stated(path: &Path) -> LocalConfigSearch {
        LocalConfigSearch::new(Some(path.to_path_buf()), None, None)
    }

    fn write(root: &Path, relative: &str, text: &str) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("a parent")).expect("the fixture directory");
        fs::write(&path, text).expect("the fixture is written");
        path
    }

    /// No file at all is the defaults, and it says so: there is no source.
    #[test]
    fn an_absent_file_is_the_defaults_with_no_source() {
        let empty = LocalConfigSearch::new(None, None, None);
        let read = LocalConfig::read(&empty).expect("no file is not a failure");
        assert_eq!(read, LocalConfig::default());
        assert_eq!(read.source, None);
        assert_eq!(read.unmapped, UnmappedPolicy::Warn);
    }

    /// The value and the path it was read from arrive together.
    #[test]
    fn a_stated_policy_arrives_with_the_file_it_was_read_from() {
        let root = TempDir::new().expect("a temporary root");
        let path = write(
            root.path(),
            "config.toml",
            "giwri_local_schema = \"0.1.0\"\n[capture]\nunmapped = \"refuse\"\n",
        );
        let read = LocalConfig::read(&stated(&path)).expect("the file parses");
        assert_eq!(read.unmapped, UnmappedPolicy::Refuse);
        assert_eq!(read.source.as_deref(), Some(path.as_path()));

        let warned = write(
            root.path(),
            "warn.toml",
            "giwri_local_schema = \"0.1.0\"\n[capture]\nunmapped = \"warn\"\n",
        );
        assert_eq!(
            LocalConfig::read(&stated(&warned))
                .expect("the file parses")
                .unmapped,
            UnmappedPolicy::Warn
        );

        let bare = write(root.path(), "bare.toml", "giwri_local_schema = \"0.1.0\"\n");
        assert_eq!(
            LocalConfig::read(&stated(&bare))
                .expect("a file stating only its schema is the defaults")
                .unmapped,
            UnmappedPolicy::Warn
        );
    }

    /// Every way the file can be wrong is a located refusal naming it.
    #[test]
    fn a_malformed_file_is_a_located_refusal_naming_it() {
        let root = TempDir::new().expect("a temporary root");
        let cases = [
            ("not toml at all\n", "expected"),
            ("[capture]\nunmapped = \"warn\"\n", "giwri_local_schema"),
            ("giwri_local_schema = \"0.2.0\"\n", "0.1.0"),
            (
                "giwri_local_schema = \"0.1.0\"\n[capture]\nunmapped = \"ignore\"\n",
                "closed pair",
            ),
            (
                "giwri_local_schema = \"0.1.0\"\n[capture]\nunmapped = 7\n",
                "is a string",
            ),
            (
                "giwri_local_schema = \"0.1.0\"\n[capture]\nelsewhere = \"x\"\n",
                "capture.elsewhere",
            ),
            (
                "giwri_local_schema = \"0.1.0\"\n[publish]\nmode = \"x\"\n",
                "publish",
            ),
            (
                "giwri_local_schema = \"0.1.0\"\ncapture = 3\n",
                "is a table",
            ),
        ];
        for (index, (text, expected)) in cases.into_iter().enumerate() {
            let path = write(root.path(), &format!("case{index}.toml"), text);
            let refused = LocalConfig::read(&stated(&path)).expect_err("this file is not read");
            assert_eq!(
                crate::error_code::code(&refused),
                "malformed_local_config",
                "case {index}"
            );
            assert_eq!(refused.location(), path.display().to_string());
            assert!(
                refused.to_string().contains(expected),
                "case {index}: {refused}"
            );
        }

        let absent = root.path().join("nothing-here.toml");
        let refused = LocalConfig::read(&stated(&absent))
            .expect_err("an override naming nothing is the operator's mistake");
        assert_eq!(crate::error_code::code(&refused), "unreadable_file");
        assert_eq!(refused.location(), absent.display().to_string());
    }

    /// The search resolves the XDG path, and the override stands ahead of it —
    /// measured against real directories, with no test touching this process's
    /// own environment.
    #[test]
    fn the_search_resolves_the_xdg_path_and_the_override_ahead_of_it() {
        let root = TempDir::new().expect("a temporary root");
        let xdg = root.path().join("xdg");
        let home = root.path().join("home");
        let under_xdg = write(
            &xdg,
            "giwri/config.toml",
            "giwri_local_schema = \"0.1.0\"\n[capture]\nunmapped = \"refuse\"\n",
        );
        let under_home = write(
            &home,
            ".config/giwri/config.toml",
            "giwri_local_schema = \"0.1.0\"\n[capture]\nunmapped = \"refuse\"\n",
        );
        let override_path = write(
            root.path(),
            "elsewhere.toml",
            "giwri_local_schema = \"0.1.0\"\n[capture]\nunmapped = \"warn\"\n",
        );

        let xdg_search = LocalConfigSearch::new(None, Some(xdg.clone()), Some(home.clone()));
        assert_eq!(xdg_search.located(), Some(under_xdg));

        let home_search = LocalConfigSearch::new(None, None, Some(home.clone()));
        assert_eq!(home_search.located(), Some(under_home));

        let stated_search = LocalConfigSearch::new(
            Some(override_path.clone()),
            Some(xdg.clone()),
            Some(home.clone()),
        );
        assert_eq!(stated_search.located(), Some(override_path));
        assert_eq!(
            LocalConfig::read(&stated_search)
                .expect("the override parses")
                .unmapped,
            UnmappedPolicy::Warn,
            "the override is what was read, not the XDG file beneath it"
        );

        // Neither layer holding a file is no file, not a refusal.
        let bare = TempDir::new().expect("a temporary root");
        assert_eq!(
            LocalConfigSearch::new(
                None,
                Some(bare.path().to_path_buf()),
                Some(bare.path().to_path_buf())
            )
            .located(),
            None
        );
        assert_eq!(LocalConfigSearch::new(None, None, None).located(), None);

        // The process's own search is constructible and states nothing this
        // test asserts about, because it is the host's answer rather than a
        // fixture's.
        let _ = LocalConfigSearch::of_this_process();
        assert_eq!(CONFIG_VARIABLE, "GIWRI_CONFIG");
    }

    /// A directory at an implicit config filename is present but unreadable
    /// as a file. It must fail closed instead of becoming default `warn`.
    #[test]
    fn an_implicit_directory_candidate_is_a_located_error_not_defaults() {
        let root = TempDir::new().expect("a temporary root");
        let xdg = root.path().join("xdg");
        let path = xdg.join("giwri/config.toml");
        fs::create_dir_all(&path).expect("the config candidate is a directory");
        let search = LocalConfigSearch::new(None, Some(xdg), None);

        let refused = LocalConfig::read(&search).expect_err("a directory is not a config file");
        assert_eq!(crate::error_code::code(&refused), "unreadable_file");
        assert_eq!(refused.location(), path.display().to_string());
    }

    /// A non-directory parent makes metadata lookup fail with `NotADirectory`,
    /// not `NotFound`. The candidate must still be read so the operator sees
    /// a refusal rather than a silently relaxed policy.
    #[test]
    fn an_implicit_candidate_with_a_non_directory_parent_is_not_defaults() {
        let root = TempDir::new().expect("a temporary root");
        let xdg = root.path().join("xdg");
        fs::create_dir(&xdg).expect("the XDG directory exists");
        fs::write(xdg.join("giwri"), b"not a directory").expect("the parent collision");
        let path = xdg.join("giwri/config.toml");
        let search = LocalConfigSearch::new(None, Some(xdg), None);

        let refused = LocalConfig::read(&search).expect_err("the candidate cannot be read");
        assert_eq!(crate::error_code::code(&refused), "unreadable_file");
        assert_eq!(refused.location(), path.display().to_string());
    }

    /// The two scopes combine by `OR`, and each scope's value survives beside
    /// the effective one.
    #[test]
    fn the_two_scopes_combine_by_or_and_both_values_survive() {
        let root = TempDir::new().expect("a temporary root");
        let refusing = LocalConfig {
            unmapped: UnmappedPolicy::Refuse,
            source: Some(write(
                root.path(),
                "config.toml",
                "giwri_local_schema = \"0.1.0\"\n[capture]\nunmapped = \"refuse\"\n",
            )),
        };
        let warning = LocalConfig::default();

        let cases = [
            ("unmapped = \"warn\"\n", &warning, UnmappedPolicy::Warn),
            ("unmapped = \"refuse\"\n", &warning, UnmappedPolicy::Refuse),
            ("unmapped = \"warn\"\n", &refusing, UnmappedPolicy::Refuse),
            ("unmapped = \"refuse\"\n", &refusing, UnmappedPolicy::Refuse),
        ];
        for (stated, local, expected) in cases {
            let config = project(stated);
            let (effective, provenance) = resolve_unmapped_policy(&config, local);
            assert_eq!(effective, expected, "project {stated:?}, local {local:?}");
            assert_eq!(provenance.project, config.capture.unmapped);
            assert_eq!(provenance.local, local.unmapped);
            assert_eq!(provenance.source.as_deref(), local.source.as_deref());
        }
    }
}
