//! Argument parsing for the `giwri` binary.
//!
//! CLI spelling is deliberately unfrozen (see the crate documentation): this
//! is a reasonable surface over the static-definition stack and the
//! definition-revision store beside it, not a frozen contract. `main` is a
//! one-line delegation to [`crate::execute::run`]; every other line of
//! behavior lives in a library function so it is unit-testable without
//! spawning a process.

use crate::document_loading::FileArgs;
use crate::why_execution_command::{ExplainedQuestion, RecordedQuestion};
use clap::{ArgGroup, Parser, Subcommand};
use std::path::PathBuf;

/// Static analysis of GIWRI Ritual documents — parse, validate, render the
/// static topology, explain why a recorded fact holds — and the durable history of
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
    about = "Inspect GIWRI projects and Rituals, run workflows, and explore their durable history."
)]
pub struct Cli {
    /// Emit a machine-readable `MachineEnvelope`/`MachineErrorEnvelope` on
    /// stdout instead of a human-readable report.
    #[arg(long, global = true)]
    pub json: bool,

    /// For `validate`, `graph`, and `check` of a document: the tracked
    /// `giwri.toml` project configuration file, parsed and validated when
    /// given (V1 static analysis of a Ritual document does not otherwise
    /// depend on it). For `status`, `ritual`, `invoke`, `capture`, `publish`,
    /// `reclaim`, `store stats`, `report`, and the recorded-history `why` questions: the
    /// initialized project root the
    /// engine substrate is rooted under for `resume`, `status`, `invoke`, and
    /// the other project-state commands. Given, it must itself be initialized
    /// (`giwri init`); omitted, the nearest initialized ancestor of the
    /// working directory is used — this flag names a different kind of thing
    /// for those. For `init`: the directory to establish, the working
    /// directory by default.
    #[arg(long, global = true)]
    pub project: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, PartialEq, Subcommand)]
pub enum Command {
    /// Establish this directory as a project root with an empty Capture grant.
    /// Review `giwri.toml` and use `giwri status` before invoking a Ritual.
    /// Never overwrites an existing configuration. Every project-state
    /// command requires an initialized root; within one, the engine substrate
    /// and definition history come into being on their own first use.
    Init {
        /// Generate the broad top-level include/exclude mapping. Review it
        /// before capturing; included files may contain credentials.
        #[arg(long)]
        grant_existing: bool,
    },
    /// Summarize the resolved project root, Capture health, recent runs, and Ritual documents.
    ///
    /// Without `--project`, GIWRI walks upward to the nearest initialized
    /// root. Use `capture status` for the detailed path mapping.
    Status,
    /// Parse and graph-validate a Ritual root document.
    Validate {
        #[command(flatten)]
        file: FileArgs,
    },
    /// Describe the static topology of a 0.6.0 Ritual: nodes, edges, loops,
    /// cohorts, claimants, diagnostics, and work ceilings. Given a typed
    /// `graph_instance:<uuid>` instead of a document, overlay that recorded
    /// run on its pinned definition's topology: visits, Activations, group
    /// results, live claimants, and leaves. `--file` always names a document.
    Graph {
        #[command(flatten)]
        file: FileArgs,
        /// Render only one Summon's neighbourhood of a document: its
        /// inputs and their producers, its cases and their potential
        /// claimants, its loops and groups, and the reports that name it.
        #[arg(long)]
        summon: Option<String>,
    },
    /// Validate a 0.6.0 Ritual and list the reports that do not refuse it:
    /// unhandled outcomes and failures, cohort coverage gaps, timing-dependent
    /// reads, and per-visit work. Each one `[ritual.acknowledge]` accepts is
    /// marked acknowledged.
    Check {
        #[command(flatten)]
        file: FileArgs,
        /// Exit 3 when any report is not acknowledged.
        #[arg(long)]
        strict: bool,
    },
    /// Explain why a fact holds: an immutable workflow-history fact, or a
    /// recorded execution fact from the project.
    Why {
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
    /// Start a Ritual in the initialized project.
    ///
    /// GIWRI captures the project under its Capture grant and gives each
    /// Waking a private filesystem view. Inspect the result with `giwri why`
    /// or `giwri report`; use publish to apply a retained result to the
    /// project. Network effects follow the Ritual's Runtime authority.
    #[command(name = "invoke")]
    Awaken {
        /// The Ritual root document to execute. Omit it to list available Rituals.
        path: Option<PathBuf>,
        /// The declared entry to activate. Required when the Ritual declares
        /// more than one; repeatable to select several.
        #[arg(long = "entry")]
        entry: Vec<String>,
        /// Supply one declared JSON invocation argument as `<name>=<json>`.
        /// Repeatable, once per named argument.
        #[arg(long = "argument", value_name = "NAME=JSON")]
        argument: Vec<String>,
        /// Maximum number of independent Wakings the local scheduler may
        /// execute at once (1–64; default 2).
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=64), default_value_t = 2)]
        max_in_flight: u8,
        /// Run every Waking without kernel-enforced isolation, under the
        /// weak, unsandboxed bootstrap Runtime realization. The default is
        /// the real sandbox; this is an explicit, recorded fallback.
        ///
        /// Deprecated: transitional migration sugar for explicit
        /// Runtime-realization selection. It remains functional and will not
        /// be removed before a later milestone.
        #[arg(long)]
        unsandboxed: bool,
        /// Keep scratch only when the scratch watchdog stops a Waking.
        #[arg(long)]
        retain_scratch_on_limit: bool,
        /// Resolve one declared payload-secret requirement from the named
        /// variable of the invocation environment `giwri` itself was run
        /// with: `<reference>=<VARIABLE>`. Repeatable, one per declared
        /// requirement. A requirement with no `--secret` selection is
        /// `unconfigured` and its Waking never launches.
        #[arg(long = "secret", value_name = "REF=VAR")]
        secret: Vec<String>,
        /// Explicitly link to this matching existing `RitualRevision` when
        /// automatic project-history association cannot decide.
        #[arg(
            long = "history-revision",
            value_name = "RITUAL_REVISION",
            conflicts_with = "unlinked"
        )]
        history_revision: Option<String>,
        /// Explicitly continue without a history link when automatic
        /// association cannot decide.
        #[arg(long, conflicts_with = "history_revision")]
        unlinked: bool,
        /// Exit 3 when every end succeeded and yet something went wrong on
        /// the way: a step failed, or a loop ran out of rounds, and the
        /// Ritual handled it. Without this, such a run exits 0. A run with an
        /// unsuccessful end exits 1 either way.
        #[arg(long)]
        strict: bool,
    },
    /// Continue the selected leaf of a recorded execution branch.
    ///
    /// The `GraphInstance`'s pinned definition, entry selection, and sandbox
    /// profile are restored from durable records; only secret references are
    /// selected again because secret values are never persisted.
    Resume {
        /// The typed `ExecutionContinuation` record id to continue.
        continuation: String,
        /// Maximum number of independent Wakings the local scheduler may
        /// execute at once (1–64; default 2).
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=64), default_value_t = 2)]
        max_in_flight: u8,
        /// Resolve one declared payload-secret requirement from the named
        /// variable of the invocation environment: `<reference>=<VARIABLE>`.
        /// Repeatable, one per declared requirement.
        #[arg(long = "secret", value_name = "REF=VAR")]
        secret: Vec<String>,
        /// Keep a Waking's scratch directory when its watchdog stops it.
        #[arg(long)]
        retain_scratch_on_limit: bool,
        /// Exit 3 when every end succeeded and yet something went wrong on
        /// the way: a step failed, or a loop ran out of rounds, and the
        /// Ritual handled it. Without this, such a run exits 0. A run with an
        /// unsuccessful end exits 1 either way.
        #[arg(long)]
        strict: bool,
    },
    /// Inspect a recorded invocation, or list recent `GraphInstance`s without an ID.
    ///
    /// Each selected leaf continuation is reported separately; terminal
    /// occurrences shared by sibling histories are counted only once.
    #[command(group(ArgGroup::new("run_selection").args(["graph_instance", "latest"])))]
    Report {
        /// The typed `GraphInstance` record id to report; omit it to list recent runs.
        graph_instance: Option<String>,
        /// Report the project's most recent run, the first one `list runs`
        /// lists, without typing its ID.
        #[arg(long)]
        latest: bool,
        /// Also list every leaf, unclaimed fact and claimant with its record
        /// identity beneath the run's tree. `--json` always carries them.
        /// Needs a run: a `graph_instance` ID or `--latest`.
        #[arg(long, requires = "run_selection")]
        verbose: bool,
    },
    /// Show what a step of a recorded run produced: its slots, and the
    /// standard output and error that were kept.
    ///
    /// `giwri show <GRAPH_INSTANCE>` lists every step that ran.
    /// `giwri show <GRAPH_INSTANCE> <STEP>` prints how one ended and what it
    /// kept. With `--slot`, `--stdout` or `--stderr` it writes exactly that
    /// value's bytes and nothing else. With `--latest`, leave the run out:
    /// `giwri show --latest <STEP>`. Omit both to list recent runs.
    Show(ShowArgs),
    /// Release engine-held provider realization content the recorded history
    /// says nothing is standing on any more. Durable records are never
    /// touched, and nothing here happens on a timer.
    Reclaim {
        #[command(subcommand)]
        target: ReclaimTarget,
    },
    /// Inspect the current local content store without changing it.
    Store {
        #[command(subcommand)]
        action: StoreCommand,
    },
    /// Inspect and reclaim the project's reusable caches beneath
    /// `.giwri/cache/`, which live outside the content store.
    Cache {
        #[command(subcommand)]
        action: CacheCommand,
    },
    /// Compare two retained tree identities without Git or mutable project reads.
    Diff {
        /// The earlier tree's canonical digest or bare content id.
        before: String,
        /// The later tree's canonical digest or bare content id.
        after: String,
    },
    /// Preserve or inspect the current project under its Capture grant.
    /// `.git` and `.giwri` are excluded; Ritual invocations capture
    /// automatically. Use `capture status` to inspect the grant.
    Capture {
        #[command(subcommand)]
        action: Option<CaptureCommand>,
    },
    /// List recent runs or Ritual documents available in the project.
    List {
        #[command(subcommand)]
        target: ListTarget,
    },
    /// Apply an already-preserved immutable file or tree to an external
    /// mutable filesystem.
    Publish {
        /// The content to publish, as a bare 64-hex id or a canonical digest.
        content_ref: String,
        /// The external destination to publish to.
        #[arg(long = "to")]
        to: PathBuf,
        /// How to treat destination state that is already there: `safe`
        /// creates what is absent and refuses every collision, `merge`
        /// reconciles three ways against `--base`, and `force` applies the
        /// target over conflicting managed state. Only `merge` may target the
        /// project's own root.
        #[arg(long = "mode", default_value = "safe")]
        mode: PublicationModeArgument,
        /// The common base, as a bare 64-hex id or a canonical digest.
        /// Required by `merge`, where it is the state both sides came from.
        /// Optional for `force`, where it is the deletion authority and
        /// nothing else: without one, force deletes nothing.
        #[arg(long = "base")]
        base: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum CaptureCommand {
    /// Report how project paths map against the Capture grant.
    Status,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum ListTarget {
    /// List recent `GraphInstance` records with IDs accepted by `giwri report`.
    Runs,
    /// List Ritual documents found under this project root.
    Rituals,
}

/// The publication mode a `publish` invocation asks for.
///
/// A separate spelling from `giwri_engine::PublicationMode` because this one is
/// the *operator surface* — it is what `--mode` accepts and what `--help`
/// prints — and the two are kept in agreement by one total conversion rather
/// than by a derive that would make a rename of either silently rename the
/// other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum PublicationModeArgument {
    /// Create-only: create what is absent, refuse every collision, overwrite
    /// and delete nothing.
    Safe,
    /// Three-way reconciliation against an explicit common base.
    Merge,
    /// Apply the target over conflicting managed state, preservation-first.
    Force,
}

impl From<PublicationModeArgument> for giwri_engine::PublicationMode {
    fn from(argument: PublicationModeArgument) -> Self {
        match argument {
            PublicationModeArgument::Safe => Self::Safe,
            PublicationModeArgument::Merge => Self::Merge,
            PublicationModeArgument::Force => Self::Force,
        }
    }
}

/// What a `reclaim` invocation is asking to release.
///
/// Scoped from the start, and deliberately. `giwri reclaim` on its own belongs
/// to the wider reclamation of durable payload copies that preservation policy
/// governs; this is engine-private provider residency, which no preservation
/// root governs. Naming the target here means the later, larger verb never has
/// to repurpose a spelling that already meant something narrower.
#[derive(Debug, PartialEq, Subcommand)]
pub enum ReclaimTarget {
    /// Engine-held provider realization content: Nix garbage-collection roots
    /// and materialized OCI root filesystems.
    #[command(name = "runtime-cache")]
    RuntimeCache {
        #[command(subcommand)]
        form: RuntimeCacheForm,
    },
    /// Local content-addressed objects no admitted history record can reach.
    #[command(name = "objects")]
    Objects {
        #[command(subcommand)]
        form: LocalObjectsForm,
    },
}

/// Whether a local-object reclamation invocation reports or removes.
#[derive(Debug, Clone, Copy, PartialEq, Subcommand)]
pub enum LocalObjectsForm {
    /// Report unreachable local objects without changing the store.
    Plan,
    /// Recompute reachability and remove unreachable local objects.
    Apply,
}

/// A read-only report over the local content-addressed store.
#[derive(Debug, PartialEq, Subcommand)]
pub enum StoreCommand {
    /// Report currently retained object count and payload bytes.
    Stats,
}

/// What `giwri cache` does.
#[derive(Debug, PartialEq, Subcommand)]
pub enum CacheCommand {
    /// Report each cache's size, generations, and whether a Waking holds it.
    List,
    /// Remove every generation that is neither current nor held, and every
    /// abandoned Waking directory.
    Prune {
        /// Prune only this cache.
        name: Option<String>,
    },
    /// Move a whole cache away, so its next Waking starts empty.
    Clear {
        /// The cache to clear.
        name: String,
    },
}

/// Whether a runtime-cache invocation reports or acts.
#[derive(Debug, PartialEq, Subcommand)]
pub enum RuntimeCacheForm {
    /// Report what could be released, and change nothing at all.
    Plan {
        #[command(flatten)]
        idle: IdleArgs,
    },
    /// Recompute from scratch and release. Whatever an earlier `plan` printed
    /// is advisory: a Waking authorized since then keeps its content.
    Apply {
        #[command(flatten)]
        idle: IdleArgs,
    },
}

impl RuntimeCacheForm {
    /// The form and threshold this invocation asked for.
    #[must_use]
    pub const fn asked(&self) -> (crate::reclaim_command::Form, u32) {
        match self {
            Self::Plan { idle } => (crate::reclaim_command::Form::Plan, idle.idle_days),
            Self::Apply { idle } => (crate::reclaim_command::Form::Apply, idle.idle_days),
        }
    }
}

/// The one operator-chosen threshold this surface has.
///
/// Stated once and flattened into both forms rather than declared twice: a
/// `plan` and the `apply` that follows it must mean the same thing by the same
/// flag, and the surest way to keep that true is for there to be one flag.
#[derive(Debug, PartialEq, clap::Args)]
pub struct IdleArgs {
    /// How long an entry's newest evidence must have been idle before its
    /// content may be released. `0` is refused: releasing content the moment
    /// nothing is using it is the automatic reclamation this surface exists
    /// not to perform.
    #[arg(long = "idle-days", default_value_t = giwri_engine::IdleThreshold::DEFAULT_DAYS)]
    pub idle_days: u32,
}

/// One operation against the definition-revision store for a tracked Ritual.
///
/// Every variant that names a document takes exactly one path, given
/// positionally: unlike `validate`/`graph`/`check`, there is no `--file`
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
    /// Show working-definition divergence and current Alcove fill contracts.
    ///
    /// For a parent Ritual, mismatches name the imported Ritual path and the
    /// differing contract members. The comparison reads current working files
    /// and configuration; recorded runs keep their pinned composition.
    Status {
        /// The Ritual root document to report on; for a parent, also inspect
        /// each selected fill's restated contract and name differing members.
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
    /// Verify everything the project holds: every admission's content present
    /// and byte-true, every record decodable, every history invariant intact.
    Verify,
}

/// What `giwri show` reads, and which part of it to write.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
#[command(group(ArgGroup::new("output").args(["slot", "stdout", "stderr"])))]
pub struct ShowArgs {
    /// The typed `GraphInstance` record id; omit it with `--latest`.
    #[arg(value_name = "GRAPH_INSTANCE")]
    pub first: Option<String>,
    /// The step, as `giwri report` names it: `build` (its latest visit),
    /// `fix#3` (one visit), `fix#3/test`, or `review[div.py]` (one member
    /// by its key).
    #[arg(value_name = "STEP")]
    pub second: Option<String>,
    /// Show a step of the project's most recent run.
    #[arg(long)]
    pub latest: bool,
    /// Write this slot's exact bytes. For a directory, add a path inside
    /// it: `--slot population/0001/value`.
    #[arg(long, value_name = "NAME[/PATH]")]
    pub slot: Option<String>,
    /// Write the kept standard output's exact bytes.
    #[arg(long)]
    pub stdout: bool,
    /// Write the kept standard error's exact bytes.
    #[arg(long)]
    pub stderr: bool,
    /// Show this try of a retried step, counted from 1, not the last.
    #[arg(long = "try", value_name = "N")]
    pub attempt: Option<u32>,
}

/// One question the `why` family answers.
///
/// No question names a document: a recorded fact is explained from its
/// admitted history rather than by re-reading today's definition.
#[derive(Debug, PartialEq, Subcommand)]
pub enum WhyQuestion {
    /// What the recorded facts of one physical attempt say.
    Waking { id: String },
    /// Where the recorded facts leave one Activation. With `--trace`, where
    /// its inputs came from: its pins followed back through each pinned
    /// fact's producer to invocation values, the admission Capture, state
    /// seeds and visit counters.
    Activation {
        id: String,
        #[arg(long)]
        trace: bool,
    },
    /// Why one Summon was admitted, or not, in each scope of each selected
    /// branch of a recorded run: its recorded admissions, and the
    /// frontier's first failed check for each claimant not admitted.
    Summon {
        /// The Summon, by its name in the run's pinned definition.
        name: String,
        /// The typed `GraphInstance` record id of the run.
        #[arg(long)]
        instance: String,
    },
    /// Which consumers used one fact (an Activation, `Exhaustion` or
    /// `GroupResult`, or `<activation>.<slot>` for one slot's pins), read
    /// off what they recorded: so far, before the branch is quiescent.
    Fact {
        id: String,
        /// The typed `GraphInstance` record id the fact must belong to.
        #[arg(long)]
        instance: Option<String>,
    },
    /// Why one loop exhausted: its final visit, the decision point at the
    /// budget, and who claimed the `Exhaustion`.
    Exhaustion { id: String },
    /// Why one group occurrence resolved as it did: its members' final
    /// records, each declared outcome and whether it held, its claimants.
    #[command(name = "group-result")]
    GroupResult { id: String },
    /// Why one fail-fast group stopped: the member that fired it, the
    /// members it cancelled or left unsettled, and the result it led to.
    #[command(name = "group-stop")]
    GroupStop { id: String },
    /// What one engine-side boundary Activation did at the mutable
    /// filesystem: which direction it crossed, what it observed or created,
    /// and — for an ambiguous Publish — what may be done about it.
    Boundary { id: String },
    /// What one Runtime-provider operation recorded: a resolved realization,
    /// a provider refusal with no Waking, or an ambiguous operation with
    /// neither.
    #[command(name = "runtime-resolution")]
    RuntimeResolution { id: String },
    /// The immutable source, selection, Capture, configuration, and Activation
    /// history pinned by one execution root.
    #[command(name = "graph-instance")]
    GraphInstance { id: String },
    /// What one Grimoire and the workflow history it contains record.
    Grimoire { id: String },
    /// What one immutable Ritual definition observation records.
    #[command(name = "ritual-revision")]
    RitualRevision { id: String },
    /// What one named maintained continuation's selection history records.
    Bloodline { id: String },
}

/// Which query domain a parsed `why` question belongs to.
///
/// Both domains read `--project` as a project root. Splitting them once here
/// keeps each command half from carrying an arm for a question it cannot
/// answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyTarget<'a> {
    /// Answered from recorded execution facts, about the named identity.
    Recorded(RecordedQuestion, &'a str),
    /// Answered from the project's immutable Ritual workflow history.
    Workflow(WorkflowQuestion, &'a str),
    /// An execution-understanding question about a recorded run.
    Explained(ExplainedQuestion<'a>),
}

/// A query over immutable Grimoire, `RitualRevision`, and Bloodline facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowQuestion {
    /// The named Grimoire and its related workflow facts.
    Grimoire,
    /// One immutable definition observation and its provenance/placement.
    RitualRevision,
    /// One maintained continuation and its exact selection frontier.
    Bloodline,
}

impl WhyQuestion {
    /// Which query domain this question belongs to, and what it names.
    #[must_use]
    pub fn target(&self) -> WhyTarget<'_> {
        match self {
            Self::Waking { id } => WhyTarget::Recorded(RecordedQuestion::Waking, id),
            Self::Activation { id, trace: false } => {
                WhyTarget::Recorded(RecordedQuestion::Activation, id)
            }
            Self::Activation { id, trace: true } => {
                WhyTarget::Explained(ExplainedQuestion::Trace(id))
            }
            Self::Summon { name, instance } => {
                WhyTarget::Explained(ExplainedQuestion::Summon { name, instance })
            }
            Self::Fact { id, instance } => WhyTarget::Explained(ExplainedQuestion::Fact {
                fact: id,
                instance: instance.as_deref(),
            }),
            Self::Exhaustion { id } => WhyTarget::Explained(ExplainedQuestion::Exhaustion(id)),
            Self::GroupResult { id } => WhyTarget::Explained(ExplainedQuestion::GroupResult(id)),
            Self::GroupStop { id } => WhyTarget::Explained(ExplainedQuestion::GroupStop(id)),
            Self::Boundary { id } => WhyTarget::Recorded(RecordedQuestion::Boundary, id),
            Self::RuntimeResolution { id } => {
                WhyTarget::Recorded(RecordedQuestion::RuntimeResolution, id)
            }
            Self::GraphInstance { id } => WhyTarget::Recorded(RecordedQuestion::GraphInstance, id),
            Self::Grimoire { id } => WhyTarget::Workflow(WorkflowQuestion::Grimoire, id),
            Self::RitualRevision { id } => {
                WhyTarget::Workflow(WorkflowQuestion::RitualRevision, id)
            }
            Self::Bloodline { id } => WhyTarget::Workflow(WorkflowQuestion::Bloodline, id),
        }
    }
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
            Command::Init { .. } => "init".to_owned(),
            Command::Status => "status".to_owned(),
            Command::Validate { .. } => "validate".to_owned(),
            Command::Graph { .. } => "graph".to_owned(),
            Command::Check { .. } => "check".to_owned(),
            Command::Why { question, .. } => format!(
                "why.{}",
                match question {
                    WhyQuestion::Waking { .. } => "waking",
                    WhyQuestion::Activation { .. } => "activation",
                    WhyQuestion::Summon { .. } => "summon",
                    WhyQuestion::Fact { .. } => "fact",
                    WhyQuestion::Exhaustion { .. } => "exhaustion",
                    WhyQuestion::GroupResult { .. } => "group-result",
                    WhyQuestion::GroupStop { .. } => "group-stop",
                    WhyQuestion::Boundary { .. } => "boundary",
                    WhyQuestion::RuntimeResolution { .. } => "runtime-resolution",
                    WhyQuestion::GraphInstance { .. } => "graph-instance",
                    WhyQuestion::Grimoire { .. } => "grimoire",
                    WhyQuestion::RitualRevision { .. } => "ritual-revision",
                    WhyQuestion::Bloodline { .. } => "bloodline",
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
                    RitualCommand::Verify => "verify",
                }
            ),
            Command::Awaken { .. } => "invoke".to_owned(),
            Command::Resume { .. } => "resume".to_owned(),
            Command::Report { .. } => "report".to_owned(),
            Command::Show(_) => "show".to_owned(),
            Command::Capture { action } => match action {
                Some(CaptureCommand::Status) => "capture.status".to_owned(),
                None => "capture".to_owned(),
            },
            Command::List { target } => format!(
                "list.{}",
                match target {
                    ListTarget::Runs => "runs",
                    ListTarget::Rituals => "rituals",
                }
            ),
            Command::Publish { .. } => "publish".to_owned(),
            Command::Reclaim {
                target: ReclaimTarget::RuntimeCache { form },
            } => format!(
                "reclaim.runtime-cache.{}",
                match form {
                    RuntimeCacheForm::Plan { .. } => "plan",
                    RuntimeCacheForm::Apply { .. } => "apply",
                }
            ),
            Command::Reclaim {
                target: ReclaimTarget::Objects { form },
            } => format!(
                "reclaim.objects.{}",
                match form {
                    LocalObjectsForm::Plan => "plan",
                    LocalObjectsForm::Apply => "apply",
                }
            ),
            Command::Store {
                action: StoreCommand::Stats,
            } => "store.stats".to_owned(),
            Command::Cache { action } => format!(
                "cache.{}",
                match action {
                    CacheCommand::List => "list",
                    CacheCommand::Prune { .. } => "prune",
                    CacheCommand::Clear { .. } => "clear",
                }
            ),
            Command::Diff { .. } => "diff".to_owned(),
        }
    }

    /// The form and threshold `command` asked for, when it is the one command
    /// that asks. Written as a total function over `Command` rather than as a
    /// refutable destructuring, so the non-matching answer is a value a test
    /// can produce rather than an arm nothing reaches.
    fn asked(command: &Command) -> Option<(crate::reclaim_command::Form, u32)> {
        match command {
            Command::Reclaim {
                target: ReclaimTarget::RuntimeCache { form },
            } => Some(form.asked()),
            _ => None,
        }
    }

    /// `giwri cache` takes exactly one of its three actions; `clear` needs a
    /// name and `prune` takes one optionally.
    #[test]
    fn the_cache_verb_lists_prunes_and_clears() {
        let parsed = |args: &[&str]| Cli::try_parse_from(args).map(|cli| cli.command);
        assert_eq!(
            parsed(&["giwri", "cache", "list"]).unwrap(),
            Command::Cache {
                action: CacheCommand::List
            }
        );
        assert_eq!(
            parsed(&["giwri", "cache", "prune"]).unwrap(),
            Command::Cache {
                action: CacheCommand::Prune { name: None }
            }
        );
        assert_eq!(
            parsed(&["giwri", "cache", "prune", "cargo"]).unwrap(),
            Command::Cache {
                action: CacheCommand::Prune {
                    name: Some("cargo".to_owned())
                }
            }
        );
        assert_eq!(
            parsed(&["giwri", "cache", "clear", "cargo"]).unwrap(),
            Command::Cache {
                action: CacheCommand::Clear {
                    name: "cargo".to_owned()
                }
            }
        );
        assert!(parsed(&["giwri", "cache", "clear"]).is_err());
        assert!(parsed(&["giwri", "cache"]).is_err());
        for (action, label) in [
            (CacheCommand::List, "cache.list"),
            (CacheCommand::Prune { name: None }, "cache.prune"),
            (
                CacheCommand::Clear {
                    name: String::new(),
                },
                "cache.clear",
            ),
        ] {
            assert_eq!(shape(&Command::Cache { action }), label);
        }
    }

    /// The verb is scoped, both forms parse, and the threshold defaults to the
    /// one the library states rather than to a second copy of it.
    #[test]
    fn reclaim_names_its_target_and_its_form() {
        let planned = Cli::try_parse_from(["giwri", "reclaim", "runtime-cache", "plan"]).unwrap();
        assert_eq!(shape(&planned.command), "reclaim.runtime-cache.plan");
        let shown = Cli::try_parse_from(["giwri", "show", "--latest", "build"]).unwrap();
        assert_eq!(shape(&shown.command), "show");

        let applied = Cli::try_parse_from([
            "giwri",
            "reclaim",
            "runtime-cache",
            "apply",
            "--idle-days",
            "30",
        ])
        .unwrap();
        assert_eq!(shape(&applied.command), "reclaim.runtime-cache.apply");
        assert_eq!(
            asked(&applied.command),
            Some((crate::reclaim_command::Form::Apply, 30))
        );
        assert_eq!(
            asked(&planned.command),
            Some((
                crate::reclaim_command::Form::Plan,
                giwri_engine::IdleThreshold::DEFAULT_DAYS
            ))
        );
        assert_eq!(
            asked(&Cli::try_parse_from(["giwri", "init"]).unwrap().command),
            None,
            "no other command asks this question"
        );

        let objects_plan = Cli::try_parse_from(["giwri", "reclaim", "objects", "plan"]).unwrap();
        assert_eq!(shape(&objects_plan.command), "reclaim.objects.plan");
        let objects_apply = Cli::try_parse_from(["giwri", "reclaim", "objects", "apply"]).unwrap();
        assert_eq!(shape(&objects_apply.command), "reclaim.objects.apply");

        // A bare `giwri reclaim` names no target and is a usage error, so the
        // wider reclamation M3 brings can claim that spelling later.
        assert!(Cli::try_parse_from(["giwri", "reclaim"]).is_err());
    }

    #[test]
    fn store_stats_is_an_explicit_store_subcommand() {
        let parsed = Cli::try_parse_from(["giwri", "store", "stats"]).unwrap();

        assert_eq!(shape(&parsed.command), "store.stats");
    }

    #[test]
    fn init_defaults_to_no_existing_capture_grant() {
        let cli = Cli::try_parse_from(["giwri", "init"]).unwrap();
        assert_eq!(shape(&cli.command), "init");
        assert_eq!(
            cli.command,
            Command::Init {
                grant_existing: false
            }
        );
    }

    #[test]
    fn init_requires_an_explicit_flag_to_grant_existing_entries() {
        let cli = Cli::try_parse_from(["giwri", "init", "--grant-existing"]).unwrap();
        assert_eq!(shape(&cli.command), "init");
        assert_eq!(
            cli.command,
            Command::Init {
                grant_existing: true
            }
        );
    }

    #[test]
    fn validate_parses_a_positional_file_and_the_json_flag() {
        let cli = Cli::try_parse_from(["giwri", "--json", "validate", "r.toml"]).unwrap();
        assert!(cli.json);
        assert!(cli.project.is_none());
        assert_eq!(shape(&cli.command), "validate");
    }

    #[test]
    fn check_parses_a_flagged_file_and_a_project() {
        let cli = Cli::try_parse_from([
            "giwri",
            "--project",
            "giwri.toml",
            "check",
            "--file",
            "r.toml",
        ])
        .unwrap();
        assert_eq!(cli.project, Some(PathBuf::from("giwri.toml")));
        assert_eq!(shape(&cli.command), "check");
    }

    #[test]
    fn bare_status_is_distinct_from_tracked_ritual_status() {
        let status = Cli::try_parse_from(["giwri", "status"]).unwrap();
        assert_eq!(shape(&status.command), "status");

        let ritual_status = Cli::try_parse_from(["giwri", "ritual", "status", "r.toml"]).unwrap();
        assert_eq!(shape(&ritual_status.command), "ritual.status");
    }

    /// Renders which half of the `why` family a question narrows to and what
    /// it names, for a plain string comparison — the same reason [`shape`] is
    /// a string rather than a matched pattern.
    fn narrowed(question: &WhyQuestion) -> String {
        match question.target() {
            WhyTarget::Recorded(recorded, id) => {
                format!("recorded {} {id}", recorded.location())
            }
            WhyTarget::Workflow(question, id) => format!("workflow {question:?} {id}"),
            WhyTarget::Explained(question) => {
                format!("explained {} {question:?}", question.location())
            }
        }
    }

    /// Both halves of the family narrow to the half that can answer them, and
    /// each carries exactly what it names.
    #[test]
    fn every_why_question_narrows_to_the_half_that_answers_it() {
        let named = |value: &str| value.to_owned();
        let cases: Vec<(WhyQuestion, &str)> = vec![
            (
                WhyQuestion::Waking { id: named("i") },
                "recorded why.waking i",
            ),
            (
                WhyQuestion::Activation {
                    id: named("i"),
                    trace: false,
                },
                "recorded why.activation i",
            ),
            (
                WhyQuestion::Activation {
                    id: named("i"),
                    trace: true,
                },
                "explained why.activation Trace(\"i\")",
            ),
            (
                WhyQuestion::Summon {
                    name: named("s"),
                    instance: named("g"),
                },
                "explained why.summon Summon { name: \"s\", instance: \"g\" }",
            ),
            (
                WhyQuestion::Fact {
                    id: named("f"),
                    instance: None,
                },
                "explained why.fact Fact { fact: \"f\", instance: None }",
            ),
            (
                WhyQuestion::Exhaustion { id: named("i") },
                "explained why.exhaustion Exhaustion(\"i\")",
            ),
            (
                WhyQuestion::GroupResult { id: named("i") },
                "explained why.group-result GroupResult(\"i\")",
            ),
            (
                WhyQuestion::GroupStop { id: named("i") },
                "explained why.group-stop GroupStop(\"i\")",
            ),
            (
                WhyQuestion::Boundary { id: named("i") },
                "recorded why.boundary i",
            ),
            (
                WhyQuestion::RuntimeResolution { id: named("i") },
                "recorded why.runtime-resolution i",
            ),
            (
                WhyQuestion::GraphInstance { id: named("i") },
                "recorded why.graph-instance i",
            ),
            (
                WhyQuestion::Grimoire { id: named("i") },
                "workflow Grimoire i",
            ),
            (
                WhyQuestion::RitualRevision { id: named("i") },
                "workflow RitualRevision i",
            ),
            (
                WhyQuestion::Bloodline { id: named("i") },
                "workflow Bloodline i",
            ),
        ];
        for (question, expected) in cases {
            assert_eq!(narrowed(&question), expected);
        }
    }

    /// No `why` question names a Ritual document, and the static
    /// producer-routed questions are gone.
    #[test]
    fn why_parses_every_recorded_history_question_without_a_document() {
        for (argument, shape_name) in [
            ("waking", "why.waking"),
            ("activation", "why.activation"),
            ("fact", "why.fact"),
            ("exhaustion", "why.exhaustion"),
            ("group-result", "why.group-result"),
            ("group-stop", "why.group-stop"),
            ("boundary", "why.boundary"),
            ("runtime-resolution", "why.runtime-resolution"),
            ("graph-instance", "why.graph-instance"),
        ] {
            let cli = Cli::try_parse_from(["giwri", "why", argument, "an-id"]).unwrap();
            assert_eq!(shape(&cli.command), shape_name);
        }
        let summon =
            Cli::try_parse_from(["giwri", "why", "summon", "s", "--instance", "g"]).unwrap();
        assert_eq!(shape(&summon.command), "why.summon");

        // Durable workflow-history questions use typed entity nouns.
        for (entity, id) in [
            ("grimoire", "grimoire:01920000-0000-7000-8000-000000000001"),
            (
                "ritual-revision",
                "ritual_revision:01920000-0000-7000-8000-000000000002",
            ),
            (
                "bloodline",
                "bloodline:01920000-0000-7000-8000-000000000003",
            ),
        ] {
            let cli = Cli::try_parse_from(["giwri", "--json", "why", entity, id])
                .expect("workflow history questions parse without a Ritual path");
            assert_eq!(shape(&cli.command), format!("why.{entity}"));
        }

        for removed in [
            vec!["giwri", "why", "r.toml", "summon", "build"],
            vec!["giwri", "why", "edge", "a", "b"],
            vec!["giwri", "why", "skipped-if", "a"],
            vec!["giwri", "inspect", "r.toml"],
        ] {
            assert!(Cli::try_parse_from(removed).is_err());
        }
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

        assert!(
            about.contains("projects and Rituals"),
            "about was {about:?}"
        );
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
    fn invoke_names_the_ritual_command_and_explains_project_isolation() {
        assert!(Cli::try_parse_from(["giwri", "invoke", "r.toml", "--unlinked"]).is_ok());
        assert!(Cli::try_parse_from(["giwri", "awaken", "r.toml"]).is_err());
        let help = Cli::try_parse_from(["giwri", "invoke", "--help"])
            .unwrap_err()
            .to_string();
        assert!(help.contains("Capture"), "{help}");
        assert!(help.contains("private"), "{help}");
        assert!(help.contains("publish"), "{help}");
        let init = Cli::try_parse_from(["giwri", "init", "--help"])
            .unwrap_err()
            .to_string();
        assert!(init.contains("giwri status"), "{init}");
        let capture = Cli::try_parse_from(["giwri", "capture", "--help"])
            .unwrap_err()
            .to_string();
        assert!(capture.contains(".git"), "{capture}");
    }

    #[test]
    fn project_and_ritual_status_help_explain_the_next_inspection_steps() {
        let status = Cli::try_parse_from(["giwri", "status", "--help"])
            .unwrap_err()
            .to_string();
        assert!(status.contains("walks upward"), "{status}");
        assert!(status.contains("capture status"), "{status}");

        let ritual = Cli::try_parse_from(["giwri", "ritual", "status", "--help"])
            .unwrap_err()
            .to_string();
        assert!(ritual.contains("imported Ritual path"), "{ritual}");
        assert!(ritual.contains("current working files"), "{ritual}");
        assert!(ritual.contains("pinned composition"), "{ritual}");
    }

    #[test]
    fn invoke_parses_debug_scratch_retention_flag() {
        let cli = Cli::try_parse_from(["giwri", "invoke", "r.toml", "--retain-scratch-on-limit"])
            .unwrap();
        assert!(matches!(
            cli.command,
            Command::Awaken {
                retain_scratch_on_limit: true,
                ..
            }
        ));
        let help = Cli::try_parse_from(["giwri", "invoke", "--help"])
            .unwrap_err()
            .to_string();
        assert!(help.contains("--retain-scratch-on-limit"));
    }

    #[test]
    fn invoke_parses_a_path_repeated_entries_and_the_unsandboxed_flag() {
        let cli = Cli::try_parse_from([
            "giwri",
            "invoke",
            "r.toml",
            "--entry",
            "a",
            "--entry",
            "b",
            "--unsandboxed",
        ])
        .unwrap();
        assert_eq!(shape(&cli.command), "invoke");
        assert_eq!(
            cli.command,
            Command::Awaken {
                path: Some(PathBuf::from("r.toml")),
                entry: vec!["a".to_owned(), "b".to_owned()],
                argument: Vec::new(),
                max_in_flight: 2,
                unsandboxed: true,
                retain_scratch_on_limit: false,
                secret: Vec::new(),
                history_revision: None,
                unlinked: false,
                strict: false,
            }
        );
    }

    #[test]
    fn bare_invoke_lists_available_rituals() {
        let cli = Cli::try_parse_from(["giwri", "invoke"]).unwrap();
        assert!(matches!(cli.command, Command::Awaken { path: None, .. }));
    }

    #[test]
    fn invoke_worker_limit_defaults_to_two_and_is_bounded() {
        let default = Cli::try_parse_from(["giwri", "invoke", "r.toml"]).unwrap();
        assert!(matches!(
            default.command,
            Command::Awaken {
                max_in_flight: 2,
                ..
            }
        ));

        let explicit =
            Cli::try_parse_from(["giwri", "invoke", "r.toml", "--max-in-flight", "8"]).unwrap();
        assert!(matches!(
            explicit.command,
            Command::Awaken {
                max_in_flight: 8,
                ..
            }
        ));

        for invalid in ["0", "65"] {
            assert!(
                Cli::try_parse_from(["giwri", "invoke", "r.toml", "--max-in-flight", invalid,])
                    .is_err()
            );
        }
    }

    #[test]
    fn resume_accepts_an_explicit_worker_limit() {
        let cli = Cli::try_parse_from([
            "giwri",
            "resume",
            "execution_continuation:01920000-0000-7000-8000-000000000001",
            "--max-in-flight",
            "7",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Command::Resume {
                max_in_flight: 7,
                ..
            }
        ));
    }

    #[test]
    fn resume_accepts_debug_scratch_retention() {
        let cli = Cli::try_parse_from([
            "giwri",
            "resume",
            "execution_continuation:01920000-0000-7000-8000-000000000001",
            "--retain-scratch-on-limit",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Command::Resume {
                retain_scratch_on_limit: true,
                ..
            }
        ));
        let help = Cli::try_parse_from(["giwri", "resume", "--help"])
            .unwrap_err()
            .to_string();
        assert!(help.contains("--retain-scratch-on-limit"));
    }

    #[test]
    fn invoke_parses_explicit_history_association_choices_and_rejects_both() {
        let revision = "ritual_revision:blake3:0123456789abcdef";
        let linked =
            Cli::try_parse_from(["giwri", "invoke", "r.toml", "--history-revision", revision])
                .unwrap();
        assert_eq!(
            linked.command,
            Command::Awaken {
                path: Some(PathBuf::from("r.toml")),
                entry: Vec::new(),
                argument: Vec::new(),
                max_in_flight: 2,
                unsandboxed: false,
                retain_scratch_on_limit: false,
                secret: Vec::new(),
                history_revision: Some(revision.to_owned()),
                unlinked: false,
                strict: false,
            }
        );

        let unlinked = Cli::try_parse_from(["giwri", "invoke", "r.toml", "--unlinked"]).unwrap();
        assert!(matches!(
            unlinked.command,
            Command::Awaken {
                history_revision: None,
                unlinked: true,
                strict: false,
                ..
            }
        ));

        assert!(
            Cli::try_parse_from([
                "giwri",
                "invoke",
                "r.toml",
                "--history-revision",
                revision,
                "--unlinked",
            ])
            .is_err()
        );
    }

    /// `--secret` is repeatable, one `<reference>=<VARIABLE>` selection per
    /// declared payload-secret requirement.
    #[test]
    fn invoke_parses_repeated_secret_selections() {
        let cli = Cli::try_parse_from([
            "giwri",
            "invoke",
            "r.toml",
            "--secret",
            "agent-api=OPENAI_API_KEY",
            "--secret",
            "github=GITHUB_TOKEN",
        ])
        .unwrap();
        assert_eq!(
            cli.command,
            Command::Awaken {
                path: Some(PathBuf::from("r.toml")),
                entry: Vec::new(),
                argument: Vec::new(),
                max_in_flight: 2,
                unsandboxed: false,
                retain_scratch_on_limit: false,
                secret: vec![
                    "agent-api=OPENAI_API_KEY".to_owned(),
                    "github=GITHUB_TOKEN".to_owned(),
                ],
                history_revision: None,
                unlinked: false,
                strict: false,
            }
        );
    }

    #[test]
    fn invoke_parses_repeated_named_json_arguments() {
        let cli = Cli::try_parse_from([
            "giwri",
            "invoke",
            "r.toml",
            "--argument",
            "region=\"west\"",
            "--argument",
            "retries=3",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Command::Awaken { argument, .. }
                if argument == vec!["region=\"west\"", "retries=3"]
        ));
    }

    #[test]
    fn events_is_not_a_flag_of_invoke_or_resume() {
        // No event stream is defined for a run, so neither verb offers one:
        // the parser refuses the flag as it would any unknown argument.
        for args in [
            vec!["giwri", "invoke", "r.toml", "--events"],
            vec![
                "giwri",
                "resume",
                "execution_continuation:01920000-0000-7000-8000-000000000001",
                "--events",
            ],
        ] {
            let error = Cli::try_parse_from(args.iter().copied()).unwrap_err();
            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::UnknownArgument,
                "{args:?}"
            );
        }
    }

    #[test]
    fn resume_parses_a_continuation_and_repeated_secret_selections() {
        let cli = Cli::try_parse_from([
            "giwri",
            "resume",
            "execution_continuation:01920000-0000-7000-8000-000000000001",
            "--secret",
            "agent-api=OPENAI_API_KEY",
        ])
        .unwrap();
        assert_eq!(
            cli.command,
            Command::Resume {
                continuation: "execution_continuation:01920000-0000-7000-8000-000000000001"
                    .to_owned(),
                max_in_flight: 2,
                secret: vec!["agent-api=OPENAI_API_KEY".to_owned()],
                retain_scratch_on_limit: false,
                strict: false,
            }
        );
        assert_eq!(shape(&cli.command), "resume");
    }

    #[test]
    fn report_parses_a_graph_instance_identity() {
        let cli = Cli::try_parse_from([
            "giwri",
            "report",
            "graph_instance:01920000-0000-7000-8000-000000000001",
        ])
        .unwrap();
        assert_eq!(shape(&cli.command), "report");
        assert_eq!(
            cli.command,
            Command::Report {
                graph_instance: Some(
                    "graph_instance:01920000-0000-7000-8000-000000000001".to_owned()
                ),
                latest: false,
                verbose: false,
            }
        );
        assert!(matches!(
            Cli::try_parse_from(["giwri", "report"]).unwrap().command,
            Command::Report {
                graph_instance: None,
                latest: false,
                verbose: false,
            }
        ));
    }

    /// `--latest` names the newest run without an ID, so it stands alone.
    /// `--verbose` parses with either selection and is refused by the parser
    /// without one, because the list of runs has no further detail to show.
    #[test]
    fn report_latest_is_a_selection_of_its_own() {
        let id = "graph_instance:01920000-0000-7000-8000-000000000001";
        assert!(matches!(
            Cli::try_parse_from(["giwri", "report", "--latest"])
                .unwrap()
                .command,
            Command::Report {
                graph_instance: None,
                latest: true,
                verbose: false,
            }
        ));
        assert!(matches!(
            Cli::try_parse_from(["giwri", "report", "--latest", "--verbose"])
                .unwrap()
                .command,
            Command::Report {
                graph_instance: None,
                latest: true,
                verbose: true,
            }
        ));
        assert!(matches!(
            Cli::try_parse_from(["giwri", "report", "--verbose", id])
                .unwrap()
                .command,
            Command::Report {
                graph_instance: Some(_),
                latest: false,
                verbose: true,
            }
        ));
        for conflicting in [
            ["giwri", "report", "--latest", id],
            ["giwri", "report", id, "--latest"],
        ] {
            let error = Cli::try_parse_from(conflicting).unwrap_err();
            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "{conflicting:?}"
            );
        }
        let alone = Cli::try_parse_from(["giwri", "report", "--verbose"]).unwrap_err();
        assert_eq!(
            alone.kind(),
            clap::error::ErrorKind::MissingRequiredArgument,
            "--verbose alone is refused by the parser"
        );
    }

    #[test]
    fn capture_parses_with_no_further_arguments() {
        let cli = Cli::try_parse_from(["giwri", "--project", "p", "capture"]).unwrap();
        assert_eq!(shape(&cli.command), "capture");
        assert_eq!(cli.command, Command::Capture { action: None });
    }

    #[test]
    fn project_discovery_commands_parse() {
        let capture = Cli::try_parse_from(["giwri", "capture", "status"]).unwrap();
        assert_eq!(shape(&capture.command), "capture.status");
        let runs = Cli::try_parse_from(["giwri", "list", "runs"]).unwrap();
        assert_eq!(shape(&runs.command), "list.runs");
        let rituals = Cli::try_parse_from(["giwri", "list", "rituals"]).unwrap();
        assert_eq!(shape(&rituals.command), "list.rituals");
        let diff = Cli::try_parse_from(["giwri", "diff", "b3:00", "b3:11"]).unwrap();
        assert_eq!(shape(&diff.command), "diff");
        assert_eq!(
            diff.command,
            Command::Diff {
                before: "b3:00".to_owned(),
                after: "b3:11".to_owned(),
            }
        );
    }

    #[test]
    fn publish_parses_a_content_ref_and_a_destination() {
        let cli =
            Cli::try_parse_from(["giwri", "publish", "tree:blake3:ab", "--to", "out"]).unwrap();
        assert_eq!(shape(&cli.command), "publish");
        assert_eq!(
            cli.command,
            Command::Publish {
                content_ref: "tree:blake3:ab".to_owned(),
                to: PathBuf::from("out"),
                mode: PublicationModeArgument::Safe,
                base: None,
            }
        );
    }

    /// The default is the mode it has always been, and the two displacing
    /// modes are reachable only by naming them. A mode this build does not
    /// implement is refused by the parser rather than read as the default.
    #[test]
    fn publish_defaults_to_safe_and_names_the_two_displacing_modes() {
        let parsed = |arguments: &[&str]| Cli::try_parse_from(arguments).map(|cli| cli.command);
        for (mode, expected, base) in [
            ("merge", PublicationModeArgument::Merge, Some("f0")),
            ("force", PublicationModeArgument::Force, Some("f0")),
            ("force", PublicationModeArgument::Force, None),
        ] {
            let mut arguments = vec!["giwri", "publish", "ab", "--to", "out", "--mode", mode];
            if let Some(base) = base {
                arguments.extend(["--base", base]);
            }
            assert_eq!(
                parsed(&arguments).unwrap(),
                Command::Publish {
                    content_ref: "ab".to_owned(),
                    to: PathBuf::from("out"),
                    mode: expected,
                    base: base.map(ToOwned::to_owned),
                }
            );
        }
        assert!(
            parsed(&[
                "giwri", "publish", "ab", "--to", "out", "--mode", "reckless"
            ])
            .is_err(),
            "a mode this build does not implement is not read as the default"
        );
    }

    #[test]
    fn graph_parses_its_document() {
        let cli = Cli::try_parse_from(["giwri", "--json", "graph", "r.toml"]).unwrap();
        assert!(cli.json);
        assert_eq!(shape(&cli.command), "graph");
    }

    #[test]
    fn check_parses_its_document() {
        let cli = Cli::try_parse_from(["giwri", "check", "r.toml"]).unwrap();
        assert!(!cli.json);
        assert_eq!(shape(&cli.command), "check");
        assert!(matches!(cli.command, Command::Check { strict: false, .. }));
        let cli = Cli::try_parse_from(["giwri", "check", "--strict", "r.toml"]).unwrap();
        assert!(matches!(cli.command, Command::Check { strict: true, .. }));
    }
}
