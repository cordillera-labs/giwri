//! CLI boundary for GIWRI: the `giwri` binary's command library.
//!
//! Library-first, CLI-thin: `giwri-cli`'s `main` is a one-line delegation to
//! [`run`]. Every command's actual behavior — reading a file, parsing and
//! validating it, deriving what `graph` and `why` report — lives in a
//! small, independently testable library function that returns `Result`
//! rather than printing or exiting. [`execute`] is the seam: it decides exit
//! codes and where output goes, and is itself tested by capturing writers
//! instead of touching the real process.
//!
//! # Command surface
//!
//! **This surface's spelling is deliberately unfrozen.** Subcommand names,
//! flag names, human-readable report wording, and `--json` field names may
//! all change in a later milestone without notice. What is stable within one
//! build is the *shape* documented on each `--json` payload type and the
//! machine error codes [`error_code::code`] assigns — a caller scripting
//! against `--json` should match on those codes, not on prose.
//!
//! - `giwri validate <file>` — parse and validate a Ritual root document.
//!   Success prints a one-line summary; `--json` prints a
//!   [`giwri_protocol::MachineEnvelope`] around
//!   [`validate_command::ValidatePayload`].
//! - `giwri graph <file>` / `giwri check <file>` — the static topology
//!   document of a validated Ritual, and its coverage reports.
//! - `giwri why graph-instance <graph-instance-id>` — the exact definition,
//!   effective selection/configuration, admission Capture, optional semantic
//!   `RitualRevision` association, continuation tree, branch-scoped Activation
//!   states, and per-continuation Activation/Waking provenance pinned by one run.
//! - `giwri why grimoire <id>`, `giwri why ritual-revision <id>`, and
//!   `giwri why bloodline <id>` — read-only projections of the local,
//!   admitted Ritual workflow history: revisions, explicit provenance and
//!   ancestry, source/authorship evidence, and Bloodline selection frontiers.
//!   They do not read the current Ritual document, infer provenance from equal
//!   content, or treat identity ordering and timestamps as chronology.
//!   `--json` wraps [`WhyGrimoire`], [`WhyRitualRevision`], or [`WhyBloodline`]
//!   in a [`giwri_protocol::MachineEnvelope`].
//! - `giwri resume <execution_continuation:UUID>` — continue one explicitly
//!   selected leaf of a pinned `GraphInstance`, restoring definition/configuration
//!   from CAS and re-selecting any required secrets with repeatable `--secret`.
//!   A settled branch reports no-work without admitting a child; a recorded
//!   mapped membership is read back, never decided again. Unresolved Publish
//!   reconciliation is not supported.
//! - `giwri why waking <waking-id>` / `giwri why activation <activation-id>` —
//!   a causal explanation over the project's *recorded execution facts*: one
//!   attempt, or one Activation's place on the reconstructed frontier. These
//!   name no Ritual document — they read recorded
//!   history rather than a definition — and read `--project` as the project
//!   root, exactly as `invoke`/`capture`/`publish` do. `--json` prints
//!   [`giwri_protocol::MachineEnvelope`] around
//!   [`why_execution_command::WhyWaking`] or
//!   [`why_execution_command::WhyActivation`] respectively.
//! - `giwri status` — summarize the resolved project root, Capture health,
//!   recent `GraphInstance` IDs, and discovered Ritual documents. `giwri list
//!   runs|rituals` shows either inventory directly. `giwri capture status`
//!   reports the detailed Capture classification: included, excluded and
//!   unmapped host roots, reserved paths, unmatched grant entries, and policy
//!   provenance. These reports do not record a Capture.
//! - `giwri store stats` — report the current local CAS object count and the
//!   sum of retained payload bytes, without creating an absent store or
//!   claiming filesystem allocation or physical I/O. `--json` prints a
//!   `MachineEnvelope` with `object_count` and `retained_payload_bytes`.
//! - `giwri diff <before> <after>` — compare two retained tree identities
//!   directly through verified CAS reads. The report is read-only, works
//!   without Git, and makes path and text-detail truncation explicit.
//!
//! Every document-analysis subcommand accepts the Ritual document positionally
//! or as `--file`, and a global `--project <giwri.toml>` that is parsed and
//! validated (V1 static analysis of a Ritual does not otherwise depend on it)
//! and a global `--json`. The commands that touch the project's own durable
//! state or report project state — `status`, `list`, `invoke`, `capture`, `publish`,
//! `reclaim`, `resume`, and the recorded-history `why` questions — read
//! `--project` as the project *root directory* instead. Both workflow-history
//! and execution-history `why` queries are read-only; an absent history store
//! is not created or repaired.
//!
//! A `--project` configuration whose Capture boundary is valid but has no
//! effect is reported without failing: [`capture_warnings`] names each inert
//! exclude entry and each include some exclude empties, human mode prints
//! each as a `warning: <location>: <message>` line on stderr before the
//! report, and `--json` carries them in the envelope's `warnings` array.
//! These authored warnings do not change an exit code and never enter any
//! digest.
//!
//! On an ordinary command error, the command exits nonzero and prints the
//! located error message to stderr; `--json` instead prints a
//! [`giwri_protocol::MachineErrorEnvelope`] to stdout, carrying the stable
//! code from [`error_code::code`] and the same `warnings` array, so that a
//! warning about the invocation is not lost when the command fails. The
//! completed `giwri ritual verify` and `giwri status` reports can also return
//! exit 1 without being errors: `verify` found store problems, or `status`
//! found unmapped roots under the effective `refuse` policy. Those reports
//! remain success envelopes under `--json`. The `--json` error-envelope
//! contract covers command *execution* errors only. A usage or argument-parse
//! failure — an unknown subcommand, the Ritual document named neither or both
//! ways, or a non-UTF-8 argument the OS itself hands the process before
//! parsing can begin — is always an exit-2 diagnostic on stderr, `--json` or
//! not, matching how `clap` reports its own usage errors.

mod awaken_command;
pub use awaken_command::{
    AwakenPayload, AwakeningExecutionPolicy, run_anchored_with_arguments,
    run_anchored_with_arguments_and_policy, run_resume_anchored_with_policy,
};
mod cache_command;
mod capture_command;
mod capture_warning_report;
mod cli;
mod cli_error;
#[cfg(test)]
mod composed_example_tests;
mod content_substrate;
mod diff_command;
mod document_loading;
mod error_code;
mod exec_error;
mod execute;
mod graph_command;
mod history_association;
mod identity_payload;
mod init_command;
mod local_cas_reclamation_command;
mod local_config;
mod project_overview;
mod project_resolution;
mod provenance;
mod publish_command;
mod publish_transition;
mod reclaim_command;
mod ritual_command;
mod run_tree;
mod sandbox_warning_report;
mod status_command;
mod store_stats_command;
mod validate_command;
mod verdict;
mod why_execution_command;
mod why_history_command;

pub use capture_warning_report::{capture_warnings, warning_line};
pub use cli::{Cli, Command, RitualCommand, WhyQuestion, WorkflowQuestion};
pub use cli_error::{CliError, CliErrorKind, GiwriError};
pub use document_loading::{FileArgs, Loaded, load, load_project};
pub use execute::{execute, run};
pub use graph_command::{static_topology, text_view};
pub use identity_payload::DocumentDigests;
pub use project_resolution::resolve_project;
pub use ritual_command::{
    DivergencePayload, RevisionIdentityPayload, RitualImportPayload, RitualRecordPayload,
    RitualSnapshotPayload, RitualStatusPayload, RitualTrackPayload, run as run_ritual,
};
pub use validate_command::{ValidatePayload, summary_line, validate_payload};
pub use why_history_command::{
    WhyBloodline, WhyGrimoire, WhyRitualRevision, WorkflowAdvance, WorkflowAuthorship,
    WorkflowBloodline, WorkflowDerivation, WorkflowRevision, WorkflowSelection,
    run_anchored as run_why_workflow_history,
};
