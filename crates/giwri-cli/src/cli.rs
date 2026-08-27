//! Argument parsing for the `giwri` binary.
//!
//! CLI spelling is deliberately unfrozen (see the crate documentation): this
//! is a reasonable surface over the static-definition stack and the
//! definition-revision store beside it, not a frozen contract. `main` is a
//! one-line delegation to [`crate::execute::run`]; every other line of
//! behavior lives in a library function so it is unit-testable without
//! spawning a process.

use crate::document_loading::FileArgs;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

/// Static analysis of GIWRI Ritual documents — parse, graph-validate, inspect
/// the derived plan, explain why a fact holds — and the durable history of
/// those documents: registering a tracked Ritual, reporting how the working
/// file diverges from its recorded revision, recording new revisions, and
/// auditing the store that keeps them.
///
/// `#[command(about)]` would otherwise fall back to the crate's Cargo
/// description, which names only the static-analysis half, so the about text
/// is stated here explicitly.
#[derive(Debug, Parser)]
#[command(
    name = "giwri",
    version,
    about = "Static analysis of GIWRI Ritual documents, and the durable history of their definitions."
)]
pub struct Cli {
    /// Emit a machine-readable `MachineEnvelope`/`MachineErrorEnvelope` on
    /// stdout instead of a human-readable report.
    #[arg(long, global = true)]
    pub json: bool,

    /// For `validate`/`inspect`/`why`: the tracked `giwri.toml` project
    /// configuration file, parsed and validated when given (V1 static
    /// analysis of a Ritual document does not otherwise depend on it). For
    /// `ritual` subcommands: the project root directory the
    /// definition-revision store is rooted under, defaulting to the current
    /// directory — this flag names a different kind of thing for that
    /// command group.
    #[arg(long, global = true)]
    pub project: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, PartialEq, Subcommand)]
pub enum Command {
    /// Parse and graph-validate a Ritual root document.
    Validate {
        #[command(flatten)]
        file: FileArgs,
    },
    /// Report the static plan, derived edges, and wiring of a Ritual root
    /// document.
    Inspect {
        #[command(flatten)]
        file: FileArgs,
    },
    /// Explain why a static fact about a Ritual root document holds.
    Why {
        #[command(flatten)]
        file: FileArgs,
        #[command(subcommand)]
        question: WhyQuestion,
    },
    /// Tracked-Ritual definition history: registration, status, revision
    /// creation, and auditing the store that keeps it. Unstable, like the rest
    /// of this CLI surface.
    Ritual {
        #[command(subcommand)]
        action: RitualCommand,
    },
    /// Parse, validate, and execute a Ritual root document's declared
    /// entries against the project's engine substrate.
    Awaken {
        /// The Ritual root document to execute.
        path: PathBuf,
        /// The declared entry to activate. Required when the Ritual declares
        /// more than one; repeatable to select several.
        #[arg(long = "entry")]
        entry: Vec<String>,
        /// Stream one `EventEnvelope` NDJSON line per authoritative
        /// execution fact as it is recorded, ending with the same terminal
        /// envelope `--json` alone would print.
        #[arg(long)]
        events: bool,
        /// Run every Waking without kernel-enforced isolation. The default
        /// is the real sandbox; this is an explicit, recorded fallback.
        #[arg(long)]
        unsandboxed: bool,
    },
    /// Preserve the mutable project root's current state as one immutable,
    /// durably recorded observation.
    Capture,
    /// Apply an already-preserved immutable tree to an external mutable
    /// filesystem in safe, create-only mode.
    Publish {
        /// The tree to publish.
        tree_digest: String,
        /// The external destination to publish to.
        #[arg(long = "to")]
        to: PathBuf,
    },
}

/// One operation against the definition-revision store for a tracked Ritual.
///
/// Every variant that names a document takes exactly one path, given
/// positionally: unlike `validate`/`inspect`/`why`, there is no `--file`
/// alternative form, because a store operation also has to say *where in the
/// project* that document lives, and one plain positional path keeps that one
/// unambiguous. [`Self::Verify`] names no document at all — it audits the
/// whole store, which the `--project` root already identifies.
#[derive(Debug, PartialEq, Subcommand)]
pub enum RitualCommand {
    /// Establish a Ritual's history and a maintained continuation through it.
    Track {
        /// The Ritual root document to track.
        path: PathBuf,
        /// The label to establish the Ritual history under.
        #[arg(long)]
        name: String,
        /// What is known about this operation.
        #[arg(long)]
        note: Option<String>,
    },
    /// Show whether the working definition matches the revision its
    /// continuation currently selects.
    Status {
        /// The Ritual root document to report on.
        path: PathBuf,
    },
    /// Record a new revision and, separately, select it.
    Record {
        /// The Ritual root document to record.
        path: PathBuf,
        /// The exact revision the author observed as selected. Defaults to
        /// whatever is selected when this command starts. A stale value still
        /// records the revision — the authoring observation is true either
        /// way — and governs only the selection.
        #[arg(long = "expect-head", value_name = "REVISION_ID")]
        expect_head: Option<String>,
        /// Record an authoring event even when nothing about the definition
        /// changed since the selected revision.
        #[arg(long)]
        allow_identical: bool,
        /// Proceed from a stale observed selection, knowingly leaving the
        /// continuation with rival claimants to settle.
        #[arg(long = "accept-rival")]
        accept_rival: bool,
        /// What is known about this operation.
        #[arg(long)]
        note: Option<String>,
    },
    /// Preserve the exact working definition as a revision whose placement in
    /// history is unresolved: raw-edited history kept, nothing selected.
    Snapshot {
        /// The Ritual root document to preserve.
        path: PathBuf,
        /// What is known about this snapshot's provenance.
        #[arg(long)]
        note: Option<String>,
    },
    /// Bring in a complete Ritual definition and record what is — and is
    /// not — known about its origin.
    Import {
        /// The definition to import.
        path: PathBuf,
        /// Establish the definition as the root of a new history with a
        /// maintained continuation, instead of preserving it apocryphal.
        #[arg(long = "new-root", requires = "name")]
        new_root: bool,
        /// The label to establish the new history under. Required with
        /// `--new-root`.
        #[arg(long)]
        name: Option<String>,
        /// What is known about this import's provenance.
        #[arg(long)]
        note: Option<String>,
    },
    /// Read the retired pre-M2 layout once and record an equivalent history.
    Migrate,
    /// Verify everything the project holds: every admission's content present
    /// and byte-true, every record decodable, every history invariant intact.
    Verify,
}

#[derive(Debug, PartialEq, Subcommand)]
pub enum WhyQuestion {
    /// Why a derived edge exists between two named producers.
    Edge { producer: String, consumer: String },
    /// Why a Summon is placed in the plan.
    Summon { name: String },
    /// Which upstream dispositions would leave a Summon skipped.
    SkippedIf { name: String },
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory as _;

    /// Renders which subcommand and (for `why`) which question `command`
    /// parsed to, for a plain string comparison. `matches!` would work too,
    /// but a `match` guard's untaken arm is an untaken branch a single
    /// always-matching fixture can never cover; a debug-rendered discriminant
    /// string carries the same fact without an uncoverable branch.
    fn shape(command: &Command) -> String {
        match command {
            Command::Validate { .. } => "validate".to_owned(),
            Command::Inspect { .. } => "inspect".to_owned(),
            Command::Why { question, .. } => format!(
                "why.{}",
                match question {
                    WhyQuestion::Edge { .. } => "edge",
                    WhyQuestion::Summon { .. } => "summon",
                    WhyQuestion::SkippedIf { .. } => "skipped-if",
                }
            ),
            Command::Ritual { action } => format!(
                "ritual.{}",
                match action {
                    RitualCommand::Track { .. } => "track",
                    RitualCommand::Status { .. } => "status",
                    RitualCommand::Record { .. } => "record",
                    RitualCommand::Snapshot { .. } => "snapshot",
                    RitualCommand::Import { .. } => "import",
                    RitualCommand::Migrate => "migrate",
                    RitualCommand::Verify => "verify",
                }
            ),
            Command::Awaken { .. } => "awaken".to_owned(),
            Command::Capture => "capture".to_owned(),
            Command::Publish { .. } => "publish".to_owned(),
        }
    }

    /// The one-way migration names no document: it reads whatever retired
    /// layout the project root already has.
    #[test]
    fn ritual_migrate_names_no_document() {
        let cli = Cli::try_parse_from(["giwri", "ritual", "migrate"]).unwrap();
        assert_eq!(shape(&cli.command), "ritual.migrate");
    }

    #[test]
    fn validate_parses_a_positional_file_and_the_json_flag() {
        let cli = Cli::try_parse_from(["giwri", "--json", "validate", "r.toml"]).unwrap();
        assert!(cli.json);
        assert!(cli.project.is_none());
        assert_eq!(shape(&cli.command), "validate");
    }

    #[test]
    fn inspect_parses_a_flagged_file_and_a_project() {
        let cli = Cli::try_parse_from([
            "giwri",
            "--project",
            "giwri.toml",
            "inspect",
            "--file",
            "r.toml",
        ])
        .unwrap();
        assert_eq!(cli.project, Some(PathBuf::from("giwri.toml")));
        assert_eq!(shape(&cli.command), "inspect");
    }

    #[test]
    fn why_parses_every_question_shape() {
        let edge = Cli::try_parse_from(["giwri", "why", "r.toml", "edge", "a", "b"]).unwrap();
        assert_eq!(shape(&edge.command), "why.edge");

        let summon = Cli::try_parse_from(["giwri", "why", "r.toml", "summon", "a"]).unwrap();
        assert_eq!(shape(&summon.command), "why.summon");

        let skipped_if =
            Cli::try_parse_from(["giwri", "why", "r.toml", "skipped-if", "a"]).unwrap();
        assert_eq!(shape(&skipped_if.command), "why.skipped-if");
    }

    #[test]
    fn json_may_follow_the_subcommand_because_it_is_a_global_flag() {
        let cli = Cli::try_parse_from(["giwri", "validate", "r.toml", "--json"]).unwrap();
        assert!(cli.json);
    }

    #[test]
    fn an_unknown_command_is_a_parse_error() {
        assert!(Cli::try_parse_from(["giwri", "frobnicate"]).is_err());
    }

    #[test]
    fn ritual_parses_every_action_shape() {
        let track =
            Cli::try_parse_from(["giwri", "ritual", "track", "r.toml", "--name", "ci"]).unwrap();
        assert_eq!(shape(&track.command), "ritual.track");

        let status = Cli::try_parse_from(["giwri", "ritual", "status", "r.toml"]).unwrap();
        assert_eq!(shape(&status.command), "ritual.status");

        let record = Cli::try_parse_from([
            "giwri",
            "ritual",
            "record",
            "r.toml",
            "--expect-head",
            "0",
            "--allow-identical",
        ])
        .unwrap();
        assert_eq!(shape(&record.command), "ritual.record");

        let snapshot = Cli::try_parse_from([
            "giwri", "ritual", "snapshot", "r.toml", "--note", "raw edit",
        ])
        .unwrap();
        assert_eq!(shape(&snapshot.command), "ritual.snapshot");

        let import = Cli::try_parse_from(["giwri", "ritual", "import", "r.toml"]).unwrap();
        assert_eq!(shape(&import.command), "ritual.import");

        let verify = Cli::try_parse_from(["giwri", "ritual", "verify"]).unwrap();
        assert_eq!(shape(&verify.command), "ritual.verify");
    }

    #[test]
    fn the_about_text_names_both_halves_of_the_surface() {
        let about = Cli::command()
            .get_about()
            .expect("an explicit about")
            .to_string();

        assert!(about.contains("Static analysis"), "about was {about:?}");
        assert!(about.contains("durable history"), "about was {about:?}");
    }

    #[test]
    fn ritual_import_requires_a_name_with_new_root() {
        assert!(
            Cli::try_parse_from(["giwri", "ritual", "import", "r.toml", "--new-root"]).is_err()
        );

        let with_name = Cli::try_parse_from([
            "giwri",
            "ritual",
            "import",
            "r.toml",
            "--new-root",
            "--name",
            "new-lineage",
        ])
        .unwrap();
        assert_eq!(shape(&with_name.command), "ritual.import");
    }

    #[test]
    fn ritual_track_requires_a_name() {
        assert!(Cli::try_parse_from(["giwri", "ritual", "track", "r.toml"]).is_err());
    }

    #[test]
    fn awaken_parses_a_path_repeated_entries_and_the_unsandboxed_flag() {
        let cli = Cli::try_parse_from([
            "giwri",
            "awaken",
            "r.toml",
            "--entry",
            "a",
            "--entry",
            "b",
            "--unsandboxed",
        ])
        .unwrap();
        assert_eq!(shape(&cli.command), "awaken");
        assert_eq!(
            cli.command,
            Command::Awaken {
                path: PathBuf::from("r.toml"),
                entry: vec!["a".to_owned(), "b".to_owned()],
                events: false,
                unsandboxed: true,
            }
        );
    }

    #[test]
    fn awaken_json_and_events_both_parse_at_the_clap_level() {
        // `--json` and `--events` sit at different parser levels (global vs.
        // subcommand-local), so clap cannot express their conflict; `execute`
        // enforces it instead, as a usage error, the same way `FileArgs`
        // does for its own two-forms-at-once case.
        let cli = Cli::try_parse_from(["giwri", "--json", "awaken", "r.toml", "--events"]).unwrap();
        assert!(cli.json);
        assert_eq!(
            cli.command,
            Command::Awaken {
                path: PathBuf::from("r.toml"),
                entry: Vec::new(),
                events: true,
                unsandboxed: false,
            }
        );
    }

    #[test]
    fn capture_parses_with_no_further_arguments() {
        let cli = Cli::try_parse_from(["giwri", "--project", "p", "capture"]).unwrap();
        assert_eq!(shape(&cli.command), "capture");
        assert_eq!(cli.command, Command::Capture);
    }

    #[test]
    fn publish_parses_a_tree_digest_and_a_destination() {
        let cli =
            Cli::try_parse_from(["giwri", "publish", "tree:blake3:ab", "--to", "out"]).unwrap();
        assert_eq!(shape(&cli.command), "publish");
        assert_eq!(
            cli.command,
            Command::Publish {
                tree_digest: "tree:blake3:ab".to_owned(),
                to: PathBuf::from("out"),
            }
        );
    }
}
