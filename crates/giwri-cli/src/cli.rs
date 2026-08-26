//! Argument parsing for the `giwri` binary.
//!
//! CLI spelling is deliberately unfrozen (see the crate documentation): this
//! is a reasonable surface over the static-definition stack, not a committed
//! contract. `main` is a one-line delegation to [`crate::execute::run`]; every
//! other line of behavior lives in a library function so it is unit-testable
//! without spawning a process.

use crate::document_loading::FileArgs;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

/// Static analysis of GIWRI Ritual documents: parse, graph-validate, inspect
/// the derived plan, and explain why a fact holds.
#[derive(Debug, Parser)]
#[command(name = "giwri", version, about)]
pub struct Cli {
    /// Emit a machine-readable `MachineEnvelope`/`MachineErrorEnvelope` on
    /// stdout instead of a human-readable report.
    #[arg(long, global = true)]
    pub json: bool,

    /// The tracked `giwri.toml` project configuration. Parsed and validated
    /// when given; V1 static analysis of a Ritual document does not depend
    /// on it, so passing it only adds that validation.
    #[arg(long, global = true)]
    pub project: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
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
}

impl Command {
    /// The Ritual document arguments this invocation carries, whichever
    /// subcommand named them.
    ///
    /// Every subcommand takes the same one document the same two ways, so
    /// resolving it is one step the caller takes once rather than a step each
    /// command arm repeats.
    #[must_use]
    pub const fn file_args(&self) -> &FileArgs {
        match self {
            Self::Validate { file } | Self::Inspect { file } | Self::Why { file, .. } => file,
        }
    }
}

#[derive(Debug, Subcommand)]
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
        }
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
}
