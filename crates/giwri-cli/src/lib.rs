//! CLI boundary for GIWRI: the `giwri` binary's command library.
//!
//! Library-first, CLI-thin: `giwri-cli`'s `main` is a one-line delegation to
//! [`run`]. Every command's actual behavior — reading a file, parsing and
//! validating it, deriving what `inspect` and `why` report — lives in a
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
//! - `giwri validate <file>` — parse and graph-validate a Ritual root
//!   document. Success prints a one-line summary; `--json` prints a
//!   [`giwri_protocol::MachineEnvelope`] around
//!   [`validate_command::ValidatePayload`], or around
//!   [`validate_command::ConsumerValidatePayload`] for a consumer-declared
//!   Ritual, which no other command accepts.
//! - `giwri inspect <file>` — the full static plan, derived edges, and
//!   expansion/gather wiring. `--json` prints
//!   [`giwri_protocol::MachineEnvelope`] around
//!   [`inspect_command::InspectPayload`].
//! - `giwri why <file> edge <producer> <consumer>` /
//!   `giwri why <file> summon <name>` /
//!   `giwri why <file> skipped-if <name>` — a static explanation of one fact.
//!   `--json` prints [`giwri_protocol::MachineEnvelope`] around
//!   [`why_command::WhyEdge`], [`why_command::WhySummon`], or
//!   [`why_command::WhySkippedIf`] respectively.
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
//!   A settled branch reports no-work without admitting a child; mapped
//!   Expansion/Gather and unresolved Publish reconciliation are not supported.
//! - `giwri why waking <waking-id>` / `giwri why activation <activation-id>` /
//!   `giwri why input-conflict <activation-id>` — a causal explanation over
//!   the project's *recorded execution facts*: one attempt, one Activation's
//!   place on the reconstructed frontier, or the deterministic witness of one
//!   input contradiction. These name no Ritual document — they read recorded
//!   history rather than a definition — and read `--project` as the project
//!   root, exactly as `awaken`/`capture`/`publish` do. `--json` prints
//!   [`giwri_protocol::MachineEnvelope`] around
//!   [`why_execution_command::WhyWaking`],
//!   [`why_execution_command::WhyActivation`], or
//!   [`why_execution_command::WhyInputConflict`] respectively.
//! - `giwri status` — read the initialized project's current Capture
//!   classification: included, excluded and unmapped host roots, project-
//!   reserved paths, reachable grant entries that match nothing, and the
//!   effective unmapped policy with both scopes' provenance. It records
//!   nothing and does not open or create the engine substrate. `--json` prints
//!   a `MachineEnvelope` around the Capture-only `StatusPayload`; later status
//!   sections can extend that payload.
//! - `giwri store stats` — report the current local CAS object count and the
//!   sum of retained payload bytes, without creating an absent store or
//!   claiming filesystem allocation or physical I/O. `--json` prints a
//!   `MachineEnvelope` with `object_count` and `retained_payload_bytes`.
//!
//! Every document-analysis subcommand accepts the Ritual document positionally
//! or as `--file`, and a global `--project <giwri.toml>` that is parsed and
//! validated (V1 static analysis of a Ritual does not otherwise depend on it)
//! and a global `--json`. The commands that touch the project's own durable
//! state or report project state — `status`, `awaken`, `capture`, `publish`,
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
mod capture_command;
mod capture_warning_report;
mod cli;
mod cli_error;
mod content_substrate;
mod document_loading;
mod error_code;
mod exec_error;
mod execute;
mod graph_command;
mod history_association;
mod identity_payload;
mod init_command;
mod inspect_command;
mod local_cas_reclamation_command;
mod local_config;
mod project_resolution;
mod provenance;
mod publish_command;
mod publish_transition;
mod reclaim_command;
mod ritual_command;
mod sandbox_warning_report;
mod status_command;
mod store_stats_command;
mod validate_command;
mod why_command;
mod why_execution_command;
mod why_history_command;

pub use capture_warning_report::{capture_warnings, warning_line};
pub use cli::{Cli, Command, RitualCommand, WhyQuestion, WorkflowQuestion};
pub use cli_error::{CliError, CliErrorKind, GiwriError};
pub use document_loading::{FileArgs, Loaded, load, load_project};
pub use execute::{execute, run};
pub use identity_payload::{IdentityPayload, identity_payload};
pub use inspect_command::{
    BindingPayload, EdgePayload, ExpansionPayload, GatherPayload, InspectPayload, RelationPayload,
    SlotPayload, SummonPayload, inspect_payload, render_table,
};
pub use project_resolution::resolve_project;
pub use ritual_command::{
    DivergencePayload, RevisionIdentityPayload, RitualImportPayload, RitualRecordPayload,
    RitualSnapshotPayload, RitualStatusPayload, RitualTrackPayload, run as run_ritual,
};
pub use validate_command::{
    ConsumerValidatePayload, ValidatePayload, consumer_summary_line, consumer_validate_payload,
    summary_line, validate_payload,
};
pub use why_command::{
    ExpansionActivation, PredecessorRouting, WhyBinding, WhyEdge, WhySkippedIf, WhySummon,
    explain_edge, explain_skipped_if, explain_summon, render_edge, render_skipped_if,
    render_summon,
};
pub use why_history_command::{
    WhyBloodline, WhyGrimoire, WhyRitualRevision, WorkflowAdvance, WorkflowAuthorship,
    WorkflowBloodline, WorkflowDerivation, WorkflowRevision, WorkflowSelection,
    run_anchored as run_why_workflow_history,
};
