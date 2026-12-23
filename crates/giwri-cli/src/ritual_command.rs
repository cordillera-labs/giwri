//! `giwri ritual …`: establishing, inspecting, and recording Ritual history.
//!
//! Every subcommand but `verify` takes exactly one plain positional Ritual
//! document path (no `--file` alternative), and all of them
//! read the global `--project` flag as the project root, defaulting to the
//! current directory. The command spelling is deliberately transitional; the
//! semantics beneath it are not.
//!
//! # Porcelain composes primitives; it never fuses them
//!
//! Recording an immutable revision and advancing a maintained continuation onto
//! it are separate authorities, and this layer keeps them separate even while
//! offering them as one convenient action. `track` establishes a Grimoire and
//! its Root in one atomic pair, then a Bloodline, then its first selection —
//! three finalizations, truthfully partially completable. `record` records a
//! `RitualRevision` and then, separately, attempts the advancement. When the
//! advancement is refused the revision still stands, because refusing to select
//! something has never made the authoring observation false. A command whose
//! composition only partly completed says so and exits nonzero; it never
//! pretends the whole thing happened, and never rolls back a truthful fact to
//! tidy the report.
//!
//! # Where a project says which history it consumes
//!
//! A Grimoire is portable and floats across projects, so a project *consumes*
//! one through ordinary configuration rather than owning it. The binding lives
//! in `giwri.toml`:
//!
//! The bound path must also be covered by `[capture].include`; the binding
//! never widens the project's Capture grant.
//!
//! ```toml
//! [ritual.ci]
//! path = "rituals/ci.toml"
//! grimoire = "grimoire:…"
//! default_bloodline = "bloodline:…"
//! ```
//!
//! `track` therefore *reports* the stanza to add rather than writing it. The
//! alternative would be for a history command to edit the author's own source
//! file, discarding its comments and formatting to save one paste.

use crate::cli::RitualCommand;
use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use crate::error_code;
use crate::execute::render_success;
use giwri_domain::{
    Assurance, AuthorityContext, ClockQuality, Interface, InvocationCause, LogicalPath,
    ObservationTimestamp, OperationMessage, PrincipalRef, PrincipalUse, ProjectId, SelectionSource,
};
use giwri_grammar::vocabulary::documents::PROJECT_MANIFEST;
use giwri_grammar::vocabulary::project_config::ritual_binding;
use giwri_grammar::{Name, ProjectConfig, RitualBinding};
use giwri_history::{HistoryIdentity, RitualRevision, RitualRevisionId};
use giwri_lore::{
    AdvanceOutcome, BoundRitual, DivergedDomain, Divergence, IdenticalContentPolicy, ImportOutcome,
    ImportPlan, LoreError, LoreErrorKind, LoreStore, RecordIntent, RitualRegistration,
    RitualStatus, RivalPolicy, StoreAudit,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// The four content identities a revision record carries, rendered as their
/// canonical `domain:algorithm:hex` strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionIdentityPayload {
    pub definition_text: String,
    pub normalized_definition: String,
    pub normalized_fault_overlay: Option<String>,
    pub normalized_run_metadata: Option<String>,
    /// The authored schema whose normalizer produced these identities.
    pub normalization_schema: String,
}

fn revision_identity_payload(revision: &RitualRevision) -> RevisionIdentityPayload {
    let normalized = revision.normalized();
    RevisionIdentityPayload {
        definition_text: revision.document_snapshot().to_string(),
        normalized_definition: normalized.ritual().to_string(),
        normalized_fault_overlay: normalized.fault_overlay().map(|digest| digest.to_string()),
        normalized_run_metadata: normalized.run_metadata().map(|digest| digest.to_string()),
        normalization_schema: revision.normalization_schema().to_string(),
    }
}

/// The `giwri.toml` stanza a project must declare to consume what an operation
/// established.
///
/// It is reported rather than written: a history command that edited the
/// author's own configuration would be discarding their comments and formatting
/// to save a paste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingPayload {
    pub alias: String,
    pub path: String,
    pub grimoire: String,
    pub default_bloodline: Option<String>,
    /// The exact TOML to add to `giwri.toml`.
    pub toml: String,
}

fn binding_payload(
    alias: &str,
    tracked_path: &LogicalPath,
    registration: &RitualRegistration,
) -> BindingPayload {
    let grimoire = registration.grimoire.to_string();
    let bloodline = registration
        .continuation
        .as_ref()
        .map(|continuation| continuation.bloodline.to_string());
    let mut toml = format!(
        "[{table}.{alias}]\n{path} = \"{}\"\n{grimoire_key} = \"{grimoire}\"\n",
        tracked_path.as_str(),
        table = ritual_binding::TABLE,
        path = ritual_binding::PATH,
        grimoire_key = ritual_binding::GRIMOIRE,
    );
    if let Some(bloodline) = &bloodline {
        let _ = writeln!(
            toml,
            "{} = \"{bloodline}\"",
            ritual_binding::DEFAULT_BLOODLINE
        );
    }
    BindingPayload {
        alias: alias.to_owned(),
        path: tracked_path.as_str().to_owned(),
        grimoire,
        default_bloodline: bloodline,
        toml,
    }
}

/// The `--json` payload of a successful `ritual track`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RitualTrackPayload {
    pub grimoire: String,
    pub root_revision: String,
    pub bloodline: Option<String>,
    pub first_advance: Option<String>,
    /// Why no maintained continuation was established, when none was.
    pub incomplete: Option<StoreProblemPayload>,
    pub identity: RevisionIdentityPayload,
    pub binding: BindingPayload,
}

fn track_payload(
    alias: &str,
    tracked_path: &LogicalPath,
    registration: &RitualRegistration,
) -> RitualTrackPayload {
    RitualTrackPayload {
        grimoire: registration.grimoire.to_string(),
        root_revision: registration.root_revision.id().to_string(),
        bloodline: registration
            .continuation
            .as_ref()
            .map(|continuation| continuation.bloodline.to_string()),
        first_advance: registration
            .continuation
            .as_ref()
            .map(|continuation| continuation.advance.to_string()),
        incomplete: registration.incomplete.as_ref().map(problem_payload),
        identity: revision_identity_payload(&registration.root_revision),
        binding: binding_payload(alias, tracked_path, registration),
    }
}

fn track_summary_line(payload: &RitualTrackPayload) -> String {
    let mut rendered = format!(
        "tracked: {} at {}",
        payload.binding.alias, payload.root_revision
    );
    match &payload.incomplete {
        None => {
            let _ = write!(
                rendered,
                "\n  add this to {PROJECT_MANIFEST}:\n{}",
                indented(&payload.binding.toml)
            );
        }
        Some(problem) => {
            let _ = write!(
                rendered,
                "\n  no continuation was established: {}: {}\n  add this to {PROJECT_MANIFEST}:\n{}",
                problem.code,
                problem.message,
                indented(&payload.binding.toml)
            );
        }
    }
    let _ = write!(
        rendered,
        "\n  Capture grant: ensure [capture].include covers {}; the binding does not widen the grant",
        payload.binding.path
    );
    rendered
}

fn indented(block: &str) -> String {
    block
        .lines()
        .map(|line| format!("    {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Two-level semantic divergence of one tracked working definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DivergencePayload {
    pub level: String,
    pub diverged_domains: Vec<String>,
}

fn divergence_payload(divergence: &Divergence) -> DivergencePayload {
    match divergence {
        Divergence::Clean => DivergencePayload {
            level: "clean".to_owned(),
            diverged_domains: Vec::new(),
        },
        Divergence::TextuallyDiverged => DivergencePayload {
            level: "textually_diverged".to_owned(),
            diverged_domains: Vec::new(),
        },
        Divergence::SemanticallyDiverged(domains) => DivergencePayload {
            level: "semantically_diverged".to_owned(),
            diverged_domains: domains
                .iter()
                .map(|domain| domain.as_str().to_owned())
                .collect(),
        },
    }
}

/// The `--json` payload of a successful `ritual status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RitualStatusPayload {
    pub tracked: bool,
    pub alias: Option<String>,
    pub grimoire: Option<String>,
    pub bloodline: Option<String>,
    /// What the continuation resolves to: `scion`, `unselected`, or `rival`.
    pub selection: Option<String>,
    pub scion: Option<String>,
    /// The rival claimants, when the succession has diverged. Valid preserved
    /// history, not corruption: it must be settled before invocation.
    pub claimants: Vec<String>,
    pub divergence: Option<DivergencePayload>,
    /// Revision observations carrying exactly the same authored bytes.
    /// Equality is correspondence only and does not claim provenance.
    pub content_matches: Vec<String>,
    pub definition_text: Option<String>,
    /// Current working Alcove/fill relationships. These describe live files,
    /// while `scion` above remains the selected historical revision.
    pub alcove_fills: Vec<AlcoveFillStatus>,
}

/// One Alcove of the current parent, and what its fill turned out to be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlcoveFillStatus {
    pub alcove: String,
    pub parent: ContractSide,
    pub fill: FillState,
}

/// One side of a contract comparison: a readable definition and the contract
/// it states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractSide {
    pub path: String,
    pub normalized_definition_identity: String,
    pub contract: ContractMembers,
}

/// What a parent's Alcove currently resolves to. Each state carries exactly
/// what was established before it was reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum FillState {
    /// The project does not bind the parent, so nothing selects a fill.
    Untracked,
    /// The parent is bound but selects no fill for this Alcove.
    Unselected,
    /// The selected alias names no bound Ritual.
    MissingBinding { alias: String },
    /// The selected fill document does not exist.
    Missing { path: String },
    /// The selected fill document exists but cannot be read.
    Unavailable { path: String },
    /// The selected fill document states no contract to compare.
    Malformed {
        path: String,
        #[serde(flatten)]
        reason: MalformedFill,
    },
    /// The fill restates the parent's contract.
    Matches {
        #[serde(flatten)]
        fill: ContractSide,
        history: FillHistory,
    },
    /// The fill's contract differs from the parent's.
    Mismatch {
        #[serde(flatten)]
        fill: ContractSide,
        history: FillHistory,
        differences: Vec<String>,
    },
}

/// Why a readable fill document has no contract to compare.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum MalformedFill {
    /// The document is not a valid current definition.
    InvalidDefinition,
    /// The definition is valid but restates no imported contract.
    NoContract {
        normalized_definition_identity: String,
    },
}

/// What the fill's own Ritual history says of its working text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillHistory {
    Selected,
    Unselected,
    Rival,
    Untracked,
    Unavailable,
}

impl FillHistory {
    const fn keyword(self) -> &'static str {
        match self {
            Self::Selected => "selected",
            Self::Unselected => "unselected",
            Self::Rival => "rival",
            Self::Untracked => "untracked",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractMembers {
    pub inputs: BTreeMap<String, ContractValue>,
    pub outputs: BTreeMap<String, ContractValue>,
    pub outcomes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractValue {
    pub kind: String,
    pub shape: Option<serde_json::Value>,
}

fn status_payload(status: &RitualStatus) -> RitualStatusPayload {
    let empty = RitualStatusPayload {
        tracked: true,
        alias: None,
        grimoire: None,
        bloodline: None,
        selection: None,
        scion: None,
        claimants: Vec::new(),
        divergence: None,
        content_matches: Vec::new(),
        definition_text: None,
        alcove_fills: Vec::new(),
    };
    match status {
        RitualStatus::Tracked {
            bound,
            scion,
            divergence,
        } => RitualStatusPayload {
            selection: Some("scion".to_owned()),
            scion: Some(scion.id().to_string()),
            divergence: Some(divergence_payload(divergence)),
            definition_text: Some(scion.document_snapshot().to_string()),
            ..bound_fields(bound, empty)
        },
        RitualStatus::Unselected {
            bound,
            definition_text,
        } => RitualStatusPayload {
            selection: Some("unselected".to_owned()),
            definition_text: Some(definition_text.to_string()),
            ..bound_fields(bound, empty)
        },
        RitualStatus::RivalScions { bound, claimants } => RitualStatusPayload {
            selection: Some("rival".to_owned()),
            claimants: claimants.iter().map(ToString::to_string).collect(),
            ..bound_fields(bound, empty)
        },
        RitualStatus::Untracked {
            content_matches,
            definition_text,
        } => RitualStatusPayload {
            tracked: false,
            content_matches: content_matches.iter().map(ToString::to_string).collect(),
            definition_text: Some(definition_text.to_string()),
            ..empty
        },
    }
}

fn bound_fields(bound: &BoundRitual, payload: RitualStatusPayload) -> RitualStatusPayload {
    RitualStatusPayload {
        alias: Some(bound.alias.clone()),
        grimoire: Some(bound.grimoire.to_string()),
        bloodline: Some(bound.bloodline.to_string()),
        ..payload
    }
}

fn status_summary_line(status: &RitualStatus) -> String {
    match status {
        RitualStatus::Tracked {
            bound, divergence, ..
        } => {
            let base = format!("tracked: {} ({})", bound.alias, bound.grimoire);
            match divergence {
                Divergence::Clean => format!("{base} -- clean"),
                Divergence::TextuallyDiverged => {
                    format!("{base} -- textually diverged, semantically identical")
                }
                Divergence::SemanticallyDiverged(domains) => {
                    let names = domains
                        .iter()
                        .map(|domain| domain.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    if domains.contains(&DivergedDomain::Ritual) {
                        format!("{base} -- unrecorded workflow changes: {names}")
                    } else {
                        format!("{base} -- recorded identity changed: {names}")
                    }
                }
            }
        }
        RitualStatus::Unselected { bound, .. } => format!(
            "tracked: {} -- the bloodline has selected nothing yet",
            bound.alias
        ),
        RitualStatus::RivalScions { bound, claimants } => format!(
            "tracked: {} -- the bloodline has rival scions; its succession must be settled before invocation: {}",
            bound.alias,
            render_ids(claimants)
        ),
        RitualStatus::Untracked {
            content_matches, ..
        } if content_matches.is_empty() => {
            "untracked -- no exact-content correspondence".to_owned()
        }
        RitualStatus::Untracked {
            content_matches, ..
        } => format!(
            "untracked -- exact content matches {} recorded revision(s): {}",
            content_matches.len(),
            render_ids(content_matches)
        ),
    }
}

fn render_ids(ids: &[RitualRevisionId]) -> String {
    ids.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// What the selection half of a composed `ritual record` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum AdvancePayload {
    /// The continuation advanced onto the newly recorded revision.
    Advanced { advance: String },
    /// The author knowingly proceeded from a stale observed selection, so this
    /// continuation now has rival claimants.
    RivalCreated { advance: String },
    /// The advancement was refused. The recorded revision remains history.
    Refused(StoreProblemPayload),
}

fn advance_payload(advance: &AdvanceOutcome) -> AdvancePayload {
    match advance {
        AdvanceOutcome::Advanced(id) => AdvancePayload::Advanced {
            advance: id.to_string(),
        },
        AdvanceOutcome::RivalCreated(id) => AdvancePayload::RivalCreated {
            advance: id.to_string(),
        },
        AdvanceOutcome::Refused(error) => AdvancePayload::Refused(problem_payload(error)),
    }
}

/// The `--json` payload of a successful `ritual record`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RitualRecordPayload {
    pub revision: String,
    pub grimoire: String,
    pub parents: Vec<String>,
    pub identity: RevisionIdentityPayload,
    pub advance: AdvancePayload,
}

fn record_payload(outcome: &giwri_lore::RecordOutcome) -> RitualRecordPayload {
    let revision = &outcome.revision;
    RitualRecordPayload {
        revision: revision.id().to_string(),
        grimoire: revision.grimoire().to_string(),
        parents: revision
            .ancestry()
            .intrinsic_parents()
            .iter()
            .map(ToString::to_string)
            .collect(),
        identity: revision_identity_payload(revision),
        advance: advance_payload(&outcome.advance),
    }
}

fn record_summary_line(payload: &RitualRecordPayload) -> String {
    let recorded = format!(
        "recorded: {} ({} parent(s))",
        payload.revision,
        payload.parents.len()
    );
    match &payload.advance {
        AdvancePayload::Advanced { .. } => format!("{recorded} -- selected"),
        AdvancePayload::RivalCreated { .. } => format!(
            "{recorded} -- selected from a stale frontier; the bloodline now has rival scions"
        ),
        AdvancePayload::Refused(problem) => format!(
            "{recorded} -- recorded, not selected: {}: {}",
            problem.code, problem.message
        ),
    }
}

/// The `--json` payload of a successful `ritual snapshot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RitualSnapshotPayload {
    pub revision: String,
    pub grimoire: String,
    pub ancestry: String,
    pub identity: RevisionIdentityPayload,
    pub note: Option<String>,
}

fn snapshot_payload(revision: &RitualRevision) -> RitualSnapshotPayload {
    RitualSnapshotPayload {
        revision: revision.id().to_string(),
        grimoire: revision.grimoire().to_string(),
        ancestry: revision.ancestry().placement().to_owned(),
        identity: revision_identity_payload(revision),
        note: revision.authority().message().map(ToString::to_string),
    }
}

fn snapshot_summary_line(payload: &RitualSnapshotPayload) -> String {
    match &payload.note {
        Some(note) => format!("snapshot: {} (unresolved) -- {note}", payload.revision),
        None => format!("snapshot: {} (unresolved)", payload.revision),
    }
}

/// The `--json` payload of a successful `ritual import`, discriminated by what
/// the import did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum RitualImportPayload {
    /// Exact authored bytes already occur in these revision observations.
    /// This reports content correspondence, not origin.
    ContentMatched { revisions: Vec<String> },
    /// The definition was established as the root of a new history with a
    /// maintained continuation.
    NewRoot(Box<RitualTrackPayload>),
    /// A provenance-incomplete revision was preserved as the root of a history
    /// nothing continues.
    Apocryphal {
        grimoire: String,
        revision: String,
        identity: RevisionIdentityPayload,
    },
}

fn import_payload(
    alias: &str,
    tracked_path: &LogicalPath,
    outcome: &ImportOutcome,
) -> RitualImportPayload {
    match outcome {
        ImportOutcome::ContentMatched(matches) => RitualImportPayload::ContentMatched {
            revisions: matches.iter().map(ToString::to_string).collect(),
        },
        ImportOutcome::RootEstablished(registration) => {
            RitualImportPayload::NewRoot(Box::new(track_payload(alias, tracked_path, registration)))
        }
        ImportOutcome::ApocryphalPreserved(registration) => RitualImportPayload::Apocryphal {
            grimoire: registration.grimoire.to_string(),
            revision: registration.root_revision.id().to_string(),
            identity: revision_identity_payload(&registration.root_revision),
        },
    }
}

fn import_summary_line(payload: &RitualImportPayload) -> String {
    match payload {
        RitualImportPayload::ContentMatched { revisions } => format!(
            "exact content matches {} recorded revision(s): {}",
            revisions.len(),
            revisions.join(", ")
        ),
        RitualImportPayload::NewRoot(track) => track_summary_line(track),
        RitualImportPayload::Apocryphal { revision, .. } => format!("apocryphal: {revision}"),
    }
}

/// One thing an operation found wrong, carrying the same stable machine code
/// the equivalent command failure would have carried.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreProblemPayload {
    pub code: String,
    pub location: String,
    pub message: String,
}

fn problem_payload(error: &LoreError) -> StoreProblemPayload {
    StoreProblemPayload {
        code: error_code::code(&GiwriError::from(error.clone())).to_owned(),
        location: error.location().to_owned(),
        message: error.kind().to_string(),
    }
}

/// The `--json` payload of `ritual verify`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RitualVerifyPayload {
    pub sound: bool,
    pub admissions: usize,
    pub records: usize,
    pub revisions: usize,
    pub problems: Vec<StoreProblemPayload>,
}

fn verify_payload(audit: &StoreAudit) -> RitualVerifyPayload {
    RitualVerifyPayload {
        sound: audit.is_clean(),
        admissions: audit.admissions,
        records: audit.records,
        revisions: audit.revisions,
        problems: audit.problems.iter().map(problem_payload).collect(),
    }
}

fn verify_summary_line(payload: &RitualVerifyPayload) -> String {
    let counted = format!(
        "verified: {} admission(s), {} history record(s), {} revision identity claim(s)",
        payload.admissions, payload.records, payload.revisions
    );
    if payload.problems.is_empty() {
        return format!("{counted} -- sound");
    }
    let mut rendered = format!("{counted} -- {} problem(s)", payload.problems.len());
    for problem in &payload.problems {
        let _ = write!(
            rendered,
            "\n  {}: {}: {}",
            problem.code, problem.location, problem.message
        );
    }
    rendered
}

fn absolute(path: &Path) -> PathBuf {
    lexically_normalized(&std::path::absolute(path).expect("the current directory is available"))
}

fn lexically_normalized(path: &Path) -> PathBuf {
    let mut kept: Vec<Component<'_>> = Vec::new();
    for component in path.components() {
        if component == Component::ParentDir {
            if matches!(kept.last(), Some(Component::Normal(_))) {
                kept.pop();
            }
        } else {
            kept.push(component);
        }
    }
    kept.iter().collect()
}

fn canonicalize_for_containment(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| absolute(path))
}

fn tracked_path_of(project_root: &Path, path: &Path) -> Result<LogicalPath, GiwriError> {
    let root = canonicalize_for_containment(project_root);
    let file = canonicalize_for_containment(path);
    let relative = file.strip_prefix(&root).map_err(|_| {
        GiwriError::from(CliError::new(
            path.display().to_string(),
            CliErrorKind::PathOutsideProject,
        ))
    })?;
    let relative_str = relative
        .to_str()
        .expect("argv is already valid UTF-8, and resolving it does not corrupt that");
    let normalized = relative_str.replace(std::path::MAIN_SEPARATOR, "/");
    LogicalPath::new(normalized).map_err(|source| {
        GiwriError::from(CliError::new(
            path.display().to_string(),
            CliErrorKind::MalformedTrackedPath(source),
        ))
    })
}

fn read_text(path: &Path) -> Result<String, GiwriError> {
    fs::read_to_string(path)
        .map_err(|source| {
            CliError::new(
                path.display().to_string(),
                CliErrorKind::UnreadableFile(source.to_string()),
            )
        })
        .map_err(GiwriError::from)
}

/// Reads `path` and validates it, so history records only Rituals that
/// would run (review 2 N6). A Ritual whose binding fills its Alcoves is
/// validated composed with those fills, through the live loader; anything
/// else is checked as the composer checks it with no fill: a plain Ritual
/// and a fill validate on their own, and a parent passes its parent-local
/// checks, which claim no graph-level validity.
fn read_and_validate(
    project_root: &Path,
    config: &ProjectConfig,
    path: &Path,
) -> Result<String, GiwriError> {
    let text = read_text(path)?;
    let project = crate::document_loading::LiveProject {
        root: project_root,
        config,
    };
    let bound = crate::history_association::binding_for_path(project_root, path, config)
        .is_some_and(|(_, binding)| !binding.fill.is_empty());
    if bound {
        crate::document_loading::load_live_text(text.clone(), path, Some(project))?;
    } else {
        giwri_ritual::Composition::check_parent(&text)
            .map_err(|refusal| GiwriError::composed(refusal, None))?;
    }
    Ok(text)
}

fn parse_name(location: &str, value: &str) -> Result<Name, GiwriError> {
    Name::new(value)
        .map_err(|source| CliError::new(location, CliErrorKind::InvalidRitualName(source)))
        .map_err(GiwriError::from)
}

fn parse_revision_id(value: &str) -> Result<RitualRevisionId, GiwriError> {
    let id = value
        .parse()
        .map_err(|source| CliError::new("--expect-head", CliErrorKind::MalformedRevisionId(source)))
        .map_err(GiwriError::from)?;
    RitualRevisionId::adopt("--expect-head", id)
        .map_err(LoreError::from)
        .map_err(GiwriError::from)
}

/// The provenance envelope every authority-bearing observation this invocation
/// records will carry.
///
/// The principal is recorded as unknown because it *is* unknown: stable local
/// principal profiles are separate deferred work, and GIWRI never infers
/// human-versus-agent identity from process heuristics.
fn invocation_authority(
    note: Option<&str>,
    project: ProjectId,
) -> Result<AuthorityContext, GiwriError> {
    let message = note
        .map(|text| {
            OperationMessage::new(text)
                .map_err(|source| {
                    CliError::new("--note", CliErrorKind::InvalidProvenanceNote(source))
                })
                .map_err(GiwriError::from)
        })
        .transpose()?;
    Ok(AuthorityContext::new(
        ObservationTimestamp::observe(ClockQuality::Unknown),
        PrincipalUse::new(
            PrincipalRef::unknown(),
            SelectionSource::Unknown,
            Assurance::Asserted,
        ),
        InvocationCause::Direct {
            interface: Interface::Cli,
        },
        project,
    )
    .with_message(message))
}

/// The project's declared bindings, or none when it declares no configuration.
///
/// The project's declared configuration. Every resolved project root is
/// initialized, so the marker is present to read; a project that declares no
/// `[rituals]` bindings consumes no Grimoire, which is an ordinary state.
fn project_bindings(project_root: &Path) -> Result<ProjectConfig, GiwriError> {
    let text = read_text(&project_root.join(PROJECT_MANIFEST))?;
    Ok(ProjectConfig::parse(&text)?)
}

fn binding_for<'a>(
    config: Option<&'a ProjectConfig>,
    tracked_path: &LogicalPath,
) -> Option<(&'a str, &'a RitualBinding)> {
    config.and_then(|config| config.binding_for_path(tracked_path))
}

fn require_binding<'a>(
    config: Option<&'a ProjectConfig>,
    tracked_path: &LogicalPath,
) -> Result<(&'a str, &'a RitualBinding), GiwriError> {
    binding_for(config, tracked_path).ok_or_else(|| {
        GiwriError::from(LoreError::new(
            tracked_path.as_str().to_owned(),
            LoreErrorKind::RitualNotTracked(tracked_path.as_str().to_owned()),
        ))
    })
}

/// The binding of `tracked_path`, refused unless it names a Grimoire.
///
/// It is asked before any store is opened, so an untracked binding is refused
/// with the command that starts its history even where no store exists yet.
fn require_tracked<'a>(
    config: Option<&'a ProjectConfig>,
    tracked_path: &LogicalPath,
) -> Result<(&'a str, &'a RitualBinding), GiwriError> {
    let (alias, binding) = require_binding(config, tracked_path)?;
    giwri_lore::tracked_grimoire(alias, binding)?;
    Ok((alias, binding))
}

/// One `ritual` action's already-rendered report.
///
/// `sound` is what the exit code reads. It is false for a verification that
/// found problems *and* for a composition that only truthfully partly
/// completed, because a caller must be able to tell "the revision is recorded
/// but nothing selected it" from "everything you asked for happened".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RitualReport {
    pub rendered: String,
    pub sound: bool,
}

impl RitualReport {
    fn sound(rendered: String) -> Self {
        Self {
            rendered,
            sound: true,
        }
    }
}

/// Runs one `ritual` action and returns its already-rendered report.
///
/// # Errors
///
/// Returns a located CLI, definition, or history error when the requested
/// operation cannot be completed.
pub fn run(
    json: bool,
    project: Option<&Path>,
    action: &RitualCommand,
) -> Result<RitualReport, GiwriError> {
    run_from(
        json,
        project,
        std::env::current_dir().ok().as_deref(),
        action,
    )
}

/// [`run`] with the directory the invocation stands in named rather than read
/// from the process, so the upward walk to an enclosing project can start
/// somewhere other than the process-global working directory.
///
/// # Errors
///
/// As [`run`].
pub(crate) fn run_from(
    json: bool,
    project: Option<&Path>,
    invoked_from: Option<&Path>,
    action: &RitualCommand,
) -> Result<RitualReport, GiwriError> {
    let root = crate::project_resolution::resolve_project_from(project, invoked_from)?;
    crate::execute::with_project_context(&root, project.is_some(), || {
        run_resolved(json, &root, action)
    })
}

/// Runs one `ritual` action under a root the CLI already resolved for
/// project-context rendering.
pub(crate) fn run_resolved(
    json: bool,
    root: &Path,
    action: &RitualCommand,
) -> Result<RitualReport, GiwriError> {
    match action {
        RitualCommand::Track { path, name, note } => {
            run_track(json, root, path, name, note.as_deref())
        }
        RitualCommand::Status { path } => run_status(json, root, path),
        RitualCommand::Record {
            path,
            expect_head,
            allow_identical,
            accept_rival,
            note,
        } => run_record(
            json,
            root,
            path,
            expect_head.as_deref(),
            *allow_identical,
            *accept_rival,
            note.as_deref(),
        ),
        RitualCommand::Snapshot { path, note } => run_snapshot(json, root, path, note.as_deref()),
        RitualCommand::Import {
            path,
            new_root,
            name,
            note,
        } => run_import(
            json,
            root,
            path,
            *new_root,
            name.as_deref(),
            note.as_deref(),
        ),
        RitualCommand::Verify => run_verify(json, root),
    }
}

fn run_track(
    json: bool,
    project_root: &Path,
    path: &Path,
    name: &str,
    note: Option<&str>,
) -> Result<RitualReport, GiwriError> {
    let tracked_path = tracked_path_of(project_root, path)?;
    let name = parse_name("--name", name)?;
    let config = project_bindings(project_root)?;
    let text = read_and_validate(project_root, &config, path)?;
    let authority = invocation_authority(note, config.project.id)?;
    let mut store = LoreStore::initialize(project_root)?;
    let registration = store.track(&authority, &name, tracked_path.as_str(), &text)?;
    let payload = track_payload(name.as_str(), &tracked_path, &registration);
    let sound = registration.is_complete();
    Ok(RitualReport {
        rendered: render_success(json, Vec::new(), payload.clone(), |_| {
            track_summary_line(&payload)
        }),
        sound,
    })
}

fn run_status(json: bool, project_root: &Path, path: &Path) -> Result<RitualReport, GiwriError> {
    let tracked_path = tracked_path_of(project_root, path)?;
    let text = read_text(path)?;
    let config = project_bindings(project_root)?;
    let binding = binding_for(Some(&config), &tracked_path);
    if let Some((alias, binding)) = binding {
        giwri_lore::tracked_grimoire(alias, binding)?;
    }
    let store = LoreStore::open(project_root)?;
    let status = store.status(binding, tracked_path.as_str(), &text)?;
    let mut payload = status_payload(&status);
    payload.alcove_fills = current_alcove_fills(project_root, &tracked_path, path, &config, &text);
    let alcove_fills = payload.alcove_fills.clone();
    Ok(RitualReport::sound(render_success(
        json,
        Vec::new(),
        payload,
        |_| {
            let mut summary = status_summary_line(&status);
            for fill in &alcove_fills {
                render_alcove_fill(&mut summary, fill);
            }
            if !alcove_fills.is_empty() {
                summary.push_str("\n  compared with current working definitions; historical runs keep their recorded composition");
            }
            summary
        },
    )))
}

/// Append one Alcove's fill to the human status summary.
fn render_alcove_fill(summary: &mut String, status: &AlcoveFillStatus) {
    let no_alias = format!("no fill alias is selected in {PROJECT_MANIFEST}");
    let (state, path, compared, identity, detail) = match &status.fill {
        FillState::Untracked => ("untracked", None, None, None, Some(no_alias)),
        FillState::Unselected => ("unselected", None, None, None, Some(no_alias)),
        FillState::MissingBinding { alias } => (
            "missing_binding",
            None,
            None,
            None,
            Some(format!("fill alias '{alias}' is not bound")),
        ),
        FillState::Missing { path } => (
            "missing",
            Some(path),
            None,
            None,
            Some("the selected fill document does not exist".to_owned()),
        ),
        FillState::Unavailable { path } => (
            "unavailable",
            Some(path),
            None,
            None,
            Some("the selected fill document cannot be read".to_owned()),
        ),
        FillState::Malformed { path, reason } => {
            let (identity, detail) = match reason {
                MalformedFill::InvalidDefinition => (
                    None,
                    "the selected fill document has no valid current definition",
                ),
                MalformedFill::NoContract {
                    normalized_definition_identity,
                } => (
                    Some(normalized_definition_identity),
                    "the selected Ritual does not restate an imported contract",
                ),
            };
            (
                "malformed",
                Some(path),
                None,
                identity,
                Some(detail.to_owned()),
            )
        }
        FillState::Matches { fill, history } => (
            "matches",
            Some(&fill.path),
            Some((*history, &[][..])),
            Some(&fill.normalized_definition_identity),
            None,
        ),
        FillState::Mismatch {
            fill,
            history,
            differences,
        } => (
            "mismatch",
            Some(&fill.path),
            Some((*history, differences.as_slice())),
            Some(&fill.normalized_definition_identity),
            Some("revise the fill contract at the reported path to match the parent, then rerun `giwri ritual status` before invoking it".to_owned()),
        ),
    };
    let _ = write!(summary, "\n  Alcove '{}': {state}", status.alcove);
    if let Some(path) = path {
        let _ = write!(summary, " ({path})");
    }
    if let Some((history, _)) = compared {
        let _ = write!(summary, "; fill history: {}", history.keyword());
    }
    let _ = write!(
        summary,
        "\n    parent normalized Ritual definition identity: {}",
        status.parent.normalized_definition_identity
    );
    if let Some(identity) = identity {
        let _ = write!(
            summary,
            "\n    fill normalized Ritual definition identity: {identity}"
        );
    }
    for difference in compared.map_or(&[][..], |(_, differences)| differences) {
        let _ = write!(summary, "\n    differs: {difference}");
    }
    if let Some(detail) = detail {
        let _ = write!(summary, "\n    {detail}");
    }
}

fn contract_members(contract: &giwri_grammar::AlcoveContract) -> ContractMembers {
    let render = |members: &BTreeMap<Name, giwri_grammar::ValueContract>| {
        members
            .iter()
            .map(|(name, value)| {
                (
                    name.to_string(),
                    ContractValue {
                        kind: value.kind.keyword().to_owned(),
                        shape: value.shape.as_ref().map(json_shape_payload),
                    },
                )
            })
            .collect()
    };
    ContractMembers {
        inputs: render(&contract.inputs),
        outputs: render(&contract.outputs),
        outcomes: contract.outcomes.iter().map(ToString::to_string).collect(),
    }
}

fn json_shape_payload(shape: &giwri_grammar::JsonShape) -> serde_json::Value {
    use giwri_grammar::JsonShape;
    match shape {
        JsonShape::Any => serde_json::json!({"type": "any"}),
        JsonShape::Boolean => serde_json::json!({"type": "boolean"}),
        JsonShape::Integer { min, max } => {
            serde_json::json!({"type": "integer", "min": min, "max": max})
        }
        JsonShape::String { max_bytes } => {
            serde_json::json!({"type": "string", "max_bytes": max_bytes})
        }
        JsonShape::Enum { values } => serde_json::json!({"type": "enum", "values": values}),
        JsonShape::Object { fields } => {
            let fields: BTreeMap<_, _> = fields
                .iter()
                .map(|(name, shape)| (name.to_string(), json_shape_payload(shape)))
                .collect();
            serde_json::json!({"type": "object", "fields": fields})
        }
    }
}

fn contract_differences(
    parent: &giwri_grammar::AlcoveContract,
    fill: &giwri_grammar::AlcoveContract,
) -> Vec<String> {
    fn show(value: Option<&giwri_grammar::ValueContract>) -> String {
        value.map_or_else(
            || "<absent>".to_owned(),
            |value| match &value.shape {
                Some(shape) => format!(
                    "{} shape {}",
                    value.kind.keyword(),
                    json_shape_payload(shape)
                ),
                None => value.kind.keyword().to_owned(),
            },
        )
    }
    let mut differences = Vec::new();
    for (side, parent_members, fill_members) in [
        ("input", &parent.inputs, &fill.inputs),
        ("output", &parent.outputs, &fill.outputs),
    ] {
        for member in parent_members
            .keys()
            .chain(fill_members.keys())
            .collect::<std::collections::BTreeSet<_>>()
        {
            if parent_members.get(member) != fill_members.get(member) {
                differences.push(format!(
                    "{side}.{member}: parent {}, fill {}",
                    show(parent_members.get(member)),
                    show(fill_members.get(member))
                ));
            }
        }
    }
    if parent.outcomes != fill.outcomes {
        differences.push(format!(
            "outcomes: parent {:?}, fill {:?}",
            parent
                .outcomes
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            fill.outcomes
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        ));
    }
    differences
}

/// The history state of a tracked fill, from its status when one was read.
fn fill_history(status: Option<&RitualStatus>) -> FillHistory {
    match status {
        Some(RitualStatus::Tracked { .. }) => FillHistory::Selected,
        Some(RitualStatus::Unselected { .. }) => FillHistory::Unselected,
        Some(RitualStatus::RivalScions { .. }) => FillHistory::Rival,
        Some(RitualStatus::Untracked { .. }) => FillHistory::Untracked,
        None => FillHistory::Unavailable,
    }
}

fn current_alcove_fills(
    project_root: &Path,
    parent_path: &LogicalPath,
    parent_file: &Path,
    config: &ProjectConfig,
    parent_text: &str,
) -> Vec<AlcoveFillStatus> {
    let Ok((parent_identity, parent_document)) =
        giwri_ritual::DocumentIdentity::compute(parent_text)
    else {
        return Vec::new();
    };
    let Some(giwri_grammar::CompositionDeclarations::Alcoves(alcoves)) =
        parent_document.composition()
    else {
        return Vec::new();
    };
    let binding = config
        .binding_for_path(parent_path)
        .map(|(_, binding)| binding);
    alcoves
        .iter()
        .map(|(name, alcove)| AlcoveFillStatus {
            alcove: name.to_string(),
            parent: ContractSide {
                path: parent_file.display().to_string(),
                normalized_definition_identity: parent_identity.normalized_definition().to_string(),
                contract: contract_members(&alcove.contract),
            },
            fill: match binding {
                None => FillState::Untracked,
                Some(binding) => binding
                    .fill
                    .get(name)
                    .map_or(FillState::Unselected, |alias| {
                        selected_fill(project_root, config, alias, &alcove.contract)
                    }),
            },
        })
        .collect()
}

/// Compare the fill document `alias` selects with the parent's `contract`.
fn selected_fill(
    project_root: &Path,
    config: &ProjectConfig,
    alias: &str,
    contract: &giwri_grammar::AlcoveContract,
) -> FillState {
    let Some(binding) = config.rituals.get(alias) else {
        return FillState::MissingBinding {
            alias: alias.to_string(),
        };
    };
    let document_path = project_root.join(binding.path.as_str());
    let path = document_path.display().to_string();
    let Ok(text) = read_text(&document_path) else {
        return if document_path.exists() {
            FillState::Unavailable { path }
        } else {
            FillState::Missing { path }
        };
    };
    let Ok((identity, document)) = giwri_ritual::DocumentIdentity::compute(&text) else {
        return FillState::Malformed {
            path,
            reason: MalformedFill::InvalidDefinition,
        };
    };
    let normalized_definition_identity = identity.normalized_definition().to_string();
    let Some(giwri_grammar::CompositionDeclarations::Contract(stated)) = document.composition()
    else {
        return FillState::Malformed {
            path,
            reason: MalformedFill::NoContract {
                normalized_definition_identity,
            },
        };
    };
    let history = if binding.grimoire.is_none() {
        FillHistory::Untracked
    } else {
        let status = LoreStore::open(project_root)
            .and_then(|store| store.status(Some((alias, binding)), binding.path.as_str(), &text));
        fill_history(status.as_ref().ok())
    };
    let fill = ContractSide {
        path,
        normalized_definition_identity,
        contract: contract_members(&stated.contract),
    };
    let differences = contract_differences(contract, &stated.contract);
    if differences.is_empty() {
        FillState::Matches { fill, history }
    } else {
        FillState::Mismatch {
            fill,
            history,
            differences,
        }
    }
}

fn run_record(
    json: bool,
    project_root: &Path,
    path: &Path,
    expect_head: Option<&str>,
    allow_identical: bool,
    accept_rival: bool,
    note: Option<&str>,
) -> Result<RitualReport, GiwriError> {
    let tracked_path = tracked_path_of(project_root, path)?;
    let config = project_bindings(project_root)?;
    let text = read_and_validate(project_root, &config, path)?;
    let expected = expect_head.map(parse_revision_id).transpose()?;
    let authority = invocation_authority(note, config.project.id)?;
    let (alias, binding) = require_tracked(Some(&config), &tracked_path)?;
    let mut store = LoreStore::open(project_root)?;
    let bound = store.resolve(alias, binding)?;
    let outcome = store.record(
        &authority,
        &bound,
        tracked_path.as_str(),
        &text,
        &RecordIntent {
            expected,
            identical: if allow_identical {
                IdenticalContentPolicy::Record
            } else {
                IdenticalContentPolicy::Refuse
            },
            rivals: if accept_rival {
                RivalPolicy::Accept
            } else {
                RivalPolicy::Refuse
            },
        },
    )?;
    let payload = record_payload(&outcome);
    let sound = outcome.is_complete();
    Ok(RitualReport {
        rendered: render_success(json, Vec::new(), payload.clone(), |_| {
            record_summary_line(&payload)
        }),
        sound,
    })
}

fn run_snapshot(
    json: bool,
    project_root: &Path,
    path: &Path,
    note: Option<&str>,
) -> Result<RitualReport, GiwriError> {
    let tracked_path = tracked_path_of(project_root, path)?;
    let text = read_text(path)?;
    let config = project_bindings(project_root)?;
    let authority = invocation_authority(note, config.project.id)?;
    let (alias, binding) = require_tracked(Some(&config), &tracked_path)?;
    let mut store = LoreStore::open(project_root)?;
    let grimoire = store.resolve_grimoire(alias, binding)?;
    let revision = store.snapshot_unresolved(&authority, grimoire, tracked_path.as_str(), &text)?;
    let payload = snapshot_payload(&revision);
    Ok(RitualReport::sound(render_success(
        json,
        Vec::new(),
        payload.clone(),
        |_| snapshot_summary_line(&payload),
    )))
}

fn run_import(
    json: bool,
    project_root: &Path,
    path: &Path,
    new_root: bool,
    name: Option<&str>,
    note: Option<&str>,
) -> Result<RitualReport, GiwriError> {
    let text = read_text(path)?;
    let authority = invocation_authority(note, project_bindings(project_root)?.project.id)?;
    let mut store = LoreStore::initialize(project_root)?;
    let (alias, tracked_path, plan) = if new_root {
        let tracked_path = tracked_path_of(project_root, path)?;
        let name = parse_name(
            "--name",
            name.expect("clap requires --name whenever --new-root is given"),
        )?;
        (
            name.as_str().to_owned(),
            tracked_path,
            ImportPlan::EstablishNewRoot { name },
        )
    } else {
        (
            "imported".to_owned(),
            LogicalPath::new("imported.toml").expect("a portable literal path"),
            ImportPlan::PreserveApocryphal,
        )
    };
    let outcome = store.import(&authority, "import", &text, &plan)?;
    let payload = import_payload(&alias, &tracked_path, &outcome);
    Ok(RitualReport::sound(render_success(
        json,
        Vec::new(),
        payload.clone(),
        |_| import_summary_line(&payload),
    )))
}

fn run_verify(json: bool, project_root: &Path) -> Result<RitualReport, GiwriError> {
    let store = LoreStore::open(project_root)?;
    let payload = verify_payload(&store.verify());
    let sound = payload.sound;
    Ok(RitualReport {
        rendered: render_success(json, Vec::new(), payload, verify_summary_line),
        sound,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execute::execute;
    use giwri_grammar::SCHEMA_VERSION;
    use giwri_grammar::vocabulary::documents::SCHEMA_KEY;
    use giwri_grammar::vocabulary::project_config::project as project_grammar;
    use serde_json::Value;
    use tempfile::TempDir;

    #[test]
    fn fill_history_distinguishes_untracked_from_unavailable() {
        let untracked = RitualStatus::Untracked {
            content_matches: Vec::new(),
            definition_text: giwri_domain::ContentDigest::compute(
                giwri_domain::DigestDomain::DefinitionText,
                b"ritual",
            ),
        };
        assert_eq!(fill_history(Some(&untracked)), FillHistory::Untracked);
        assert_eq!(fill_history(None), FillHistory::Unavailable);
    }

    #[test]
    fn contract_status_keeps_inputs_outputs_and_outcomes_as_separate_members() {
        let mut inputs = BTreeMap::new();
        inputs.insert(
            Name::new("source").unwrap(),
            giwri_grammar::ValueContract::opaque(giwri_grammar::SlotKind::Tree),
        );
        let contract = giwri_grammar::AlcoveContract {
            inputs,
            outputs: BTreeMap::new(),
            outcomes: [Name::new("pass").unwrap()].into_iter().collect(),
        };
        let rendered = contract_members(&contract);
        assert_eq!(
            rendered
                .inputs
                .get("source")
                .map(|value| value.kind.as_str()),
            Some("tree")
        );
        assert!(rendered.outputs.is_empty());
        assert_eq!(rendered.outcomes, ["pass"]);
    }

    #[test]
    fn contract_status_explains_every_differing_member() {
        let parent = giwri_grammar::AlcoveContract {
            inputs: [
                (
                    Name::new("source").unwrap(),
                    giwri_grammar::ValueContract::opaque(giwri_grammar::SlotKind::Tree),
                ),
                (
                    Name::new("config").unwrap(),
                    giwri_grammar::ValueContract::json(Some(giwri_grammar::JsonShape::Boolean)),
                ),
            ]
            .into_iter()
            .collect(),
            outputs: [(
                Name::new("log").unwrap(),
                giwri_grammar::ValueContract::opaque(giwri_grammar::SlotKind::File),
            )]
            .into_iter()
            .collect(),
            outcomes: [Name::new("pass").unwrap()].into_iter().collect(),
        };
        let fill = giwri_grammar::AlcoveContract {
            inputs: [
                (
                    Name::new("source").unwrap(),
                    giwri_grammar::ValueContract::opaque(giwri_grammar::SlotKind::File),
                ),
                (
                    Name::new("config").unwrap(),
                    giwri_grammar::ValueContract::json(Some(giwri_grammar::JsonShape::Integer {
                        min: 0,
                        max: 10,
                    })),
                ),
            ]
            .into_iter()
            .collect(),
            outputs: [(
                Name::new("artifact").unwrap(),
                giwri_grammar::ValueContract::opaque(giwri_grammar::SlotKind::Tree),
            )]
            .into_iter()
            .collect(),
            outcomes: [Name::new("fail").unwrap()].into_iter().collect(),
        };
        let differences = contract_differences(&parent, &fill);
        assert_eq!(differences.len(), 5);
        assert!(
            differences
                .iter()
                .any(|difference| difference.starts_with("input.source:"))
        );
        assert!(
            differences
                .iter()
                .any(|difference| difference.starts_with("output.artifact:"))
        );
        assert!(
            differences
                .iter()
                .any(|difference| difference.starts_with("outcomes:"))
        );
        assert!(differences.iter().any(|difference| {
            difference.starts_with("input.config:") && difference.contains("shape")
        }));
    }

    #[test]
    fn every_json_shape_has_a_machine_status_representation() {
        use giwri_grammar::JsonShape;

        assert_eq!(
            json_shape_payload(&JsonShape::Any),
            serde_json::json!({"type": "any"})
        );
        assert_eq!(
            json_shape_payload(&JsonShape::Boolean),
            serde_json::json!({"type": "boolean"})
        );
        assert_eq!(
            json_shape_payload(&JsonShape::Integer { min: 1, max: 8 }),
            serde_json::json!({"type": "integer", "min": 1, "max": 8})
        );
        assert_eq!(
            json_shape_payload(&JsonShape::String { max_bytes: 16 }),
            serde_json::json!({"type": "string", "max_bytes": 16})
        );
        assert_eq!(
            json_shape_payload(&JsonShape::Enum {
                values: ["a".to_owned(), "b".to_owned()].into_iter().collect(),
            }),
            serde_json::json!({"type": "enum", "values": ["a", "b"]})
        );
        assert_eq!(
            json_shape_payload(&JsonShape::Object {
                fields: [(Name::new("enabled").unwrap(), JsonShape::Boolean)]
                    .into_iter()
                    .collect(),
            }),
            serde_json::json!({"type": "object", "fields": {"enabled": {"type": "boolean"}}})
        );
    }

    /// The JSON of one Alcove's fill, as a reader of `ritual status` sees it.
    fn fill_json(fills: &[AlcoveFillStatus], alcove: &str) -> Value {
        let status = fills.iter().find(|fill| fill.alcove == alcove).unwrap();
        serde_json::to_value(&status.fill).unwrap()
    }

    fn differs(fill: &Value, member: &str) -> bool {
        fill["differences"]
            .as_array()
            .unwrap()
            .iter()
            .any(|difference| difference.as_str().unwrap().starts_with(member))
    }

    #[test]
    fn a_fill_state_without_a_document_states_only_what_is_known() {
        for (state, json, human) in [
            (
                FillState::Untracked,
                serde_json::json!({"state": "untracked"}),
                "untracked\n",
            ),
            (
                FillState::MissingBinding {
                    alias: "gone".to_owned(),
                },
                serde_json::json!({"state": "missing_binding", "alias": "gone"}),
                "missing_binding\n",
            ),
            (
                FillState::Malformed {
                    path: "f".to_owned(),
                    reason: MalformedFill::InvalidDefinition,
                },
                serde_json::json!({"state": "malformed", "path": "f", "reason": "invalid_definition"}),
                "malformed (f)\n",
            ),
        ] {
            assert_eq!(serde_json::to_value(&state).unwrap(), json);
            assert_eq!(
                serde_json::from_value::<FillState>(json).unwrap(),
                state,
                "a reader recovers the state"
            );
            let mut summary = String::new();
            render_alcove_fill(
                &mut summary,
                &AlcoveFillStatus {
                    alcove: "build".to_owned(),
                    parent: ContractSide {
                        path: "p".to_owned(),
                        normalized_definition_identity: "id".to_owned(),
                        contract: ContractMembers {
                            inputs: BTreeMap::new(),
                            outputs: BTreeMap::new(),
                            outcomes: Vec::new(),
                        },
                    },
                    fill: state,
                },
            );
            assert!(
                summary.starts_with(&format!("\n  Alcove 'build': {human}")),
                "{summary}"
            );
        }
    }

    #[test]
    fn fill_history_keywords_agree_with_the_json() {
        for history in [
            FillHistory::Selected,
            FillHistory::Unselected,
            FillHistory::Rival,
            FillHistory::Untracked,
            FillHistory::Unavailable,
        ] {
            assert_eq!(serde_json::to_value(history).unwrap(), history.keyword());
        }
    }

    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "This integration-style fixture exercises every distinct per-fill status in one parent report."
    )]
    fn current_parent_status_compares_selected_fill_definitions() {
        const PARENT: &str =
            include_str!("../../../examples/composed-feature-loop/rituals/sdlc.ritual.toml");
        const FILL: &str =
            include_str!("../../../examples/composed-feature-loop/rituals/build.ritual.toml");
        const PROJECT: &str = include_str!("../../../examples/composed-feature-loop/giwri.toml");
        let root = TempDir::new().unwrap();
        let rituals = root.path().join("rituals");
        fs::create_dir_all(&rituals).unwrap();
        let parent_path = rituals.join("sdlc.ritual.toml");
        let fill_path = rituals.join("build.ritual.toml");
        fs::write(&parent_path, PARENT).unwrap();
        fs::write(&fill_path, FILL).unwrap();
        let base_config = ProjectConfig::parse(PROJECT).unwrap();
        let authority = invocation_authority(None, base_config.project.id).unwrap();
        let mut parent_history = LoreStore::initialize(root.path()).unwrap();
        let parent_registration = parent_history
            .track(
                &authority,
                &Name::new("sdlc").unwrap(),
                "rituals/sdlc.ritual.toml",
                PARENT,
            )
            .unwrap();
        let parent_continuation = parent_registration.continuation.as_ref().unwrap();
        let tracked_project = PROJECT.replace(
            "[ritual.sdlc]\npath = \"rituals/sdlc.ritual.toml\"",
            &format!(
                "[ritual.sdlc]\npath = \"rituals/sdlc.ritual.toml\"\ngrimoire = \"{}\"\ndefault_bloodline = \"{}\"",
                parent_registration.grimoire, parent_continuation.bloodline
            ),
        );
        fs::write(root.path().join(PROJECT_MANIFEST), &tracked_project).unwrap();
        drop(parent_history);
        let config = ProjectConfig::parse(&tracked_project).unwrap();
        let logical_parent = LogicalPath::new("rituals/sdlc.ritual.toml").unwrap();

        let rendered = run(
            false,
            Some(root.path()),
            &RitualCommand::Status {
                path: parent_path.clone(),
            },
        )
        .unwrap()
        .rendered;
        assert!(rendered.contains("Alcove 'build': matches"), "{rendered}");
        assert!(rendered.contains("fill history: untracked"), "{rendered}");
        assert!(
            rendered.contains("parent normalized Ritual definition identity:"),
            "{rendered}"
        );
        assert!(
            rendered.contains("fill normalized Ritual definition identity:"),
            "{rendered}"
        );
        assert!(rendered.contains("compared with current working definitions"));

        let untracked_parent_config = ProjectConfig::parse(&PROJECT.replace(
            "[ritual.sdlc]\npath = \"rituals/sdlc.ritual.toml\"\nfill = { build = \"build\", test = \"test\" }\n",
            "",
        ))
        .unwrap();
        let untracked_parent = current_alcove_fills(
            root.path(),
            &logical_parent,
            &parent_path,
            &untracked_parent_config,
            PARENT,
        );
        assert_eq!(fill_json(&untracked_parent, "build")["state"], "untracked");
        assert_eq!(
            current_alcove_fills(
                root.path(),
                &logical_parent,
                &parent_path,
                &config,
                "not a Ritual document",
            ),
            Vec::<AlcoveFillStatus>::new()
        );

        let mut missing_alias_config = ProjectConfig::parse(&tracked_project).unwrap();
        missing_alias_config.rituals.remove("build");
        let missing_alias = current_alcove_fills(
            root.path(),
            &logical_parent,
            &parent_path,
            &missing_alias_config,
            PARENT,
        );
        assert_eq!(
            fill_json(&missing_alias, "build")["state"],
            "missing_binding"
        );

        let matches =
            current_alcove_fills(root.path(), &logical_parent, &parent_path, &config, PARENT);
        let build = fill_json(&matches, "build");
        assert_eq!(build["state"], "matches");
        assert_eq!(build["history"], "untracked");
        assert_eq!(build["path"], fill_path.to_str().unwrap());
        assert!(build["contract"]["outputs"]["log"].is_object());
        assert!(build["normalized_definition_identity"].is_string());
        assert!(build.get("differences").is_none());
        let parent = serde_json::to_value(&matches[0].parent).unwrap();
        assert_eq!(parent["path"], parent_path.to_str().unwrap());
        assert!(parent["normalized_definition_identity"].is_string());
        assert!(parent["contract"]["outputs"].is_object());

        let changed_parent = PARENT.replace(
            "output.log = { kind = \"file\" }",
            "output.log = { kind = \"tree\" }",
        );
        assert_ne!(changed_parent, PARENT, "the fixture contract must be found");
        let parent_changed = current_alcove_fills(
            root.path(),
            &logical_parent,
            &parent_path,
            &config,
            &changed_parent,
        );
        let build = fill_json(&parent_changed, "build");
        assert_eq!(build["state"], "mismatch");
        assert!(differs(&build, "output.log: parent tree"), "{build}");
        fs::write(&parent_path, changed_parent).unwrap();
        fs::write(&fill_path, FILL).unwrap();
        let rendered = run(
            false,
            Some(root.path()),
            &RitualCommand::Status {
                path: parent_path.clone(),
            },
        )
        .unwrap()
        .rendered;
        assert!(rendered.contains("Alcove 'build': mismatch"), "{rendered}");
        assert!(rendered.contains("differs: output.log:"), "{rendered}");
        assert!(rendered.contains("revise the fill contract at the reported path"));
        fs::write(&parent_path, PARENT).unwrap();

        let mut history = LoreStore::open(root.path()).unwrap();
        let fill_registration = history
            .track(
                &authority,
                &Name::new("build").unwrap(),
                "rituals/build.ritual.toml",
                FILL,
            )
            .unwrap();
        let unselected_bloodline = giwri_history::BloodlineId::generate();
        history
            .admit(&giwri_history::HistoryRecord::Bloodline(
                giwri_history::Bloodline::new(
                    unselected_bloodline,
                    fill_registration.grimoire,
                    giwri_history::HistoryName::new("build", "unselected-status").unwrap(),
                    authority.clone(),
                ),
            ))
            .unwrap();
        drop(history);
        let tracked_fill_project = tracked_project.replace(
            "[ritual.build]\npath = \"rituals/build.ritual.toml\"",
            &format!(
                "[ritual.build]\npath = \"rituals/build.ritual.toml\"\ngrimoire = \"{}\"\ndefault_bloodline = \"{}\"",
                fill_registration.grimoire,
                unselected_bloodline.as_record_id(),
            ),
        );
        let tracked_fill_config = ProjectConfig::parse(&tracked_fill_project).unwrap();
        let unselected_history = current_alcove_fills(
            root.path(),
            &logical_parent,
            &parent_path,
            &tracked_fill_config,
            PARENT,
        );
        assert_eq!(
            fill_json(&unselected_history, "build")["history"],
            "unselected"
        );

        let unselected_config = ProjectConfig::parse(&PROJECT.replace(
            "fill = { build = \"build\", test = \"test\" }",
            "fill = { test = \"test\" }",
        ))
        .unwrap();
        let unselected = current_alcove_fills(
            root.path(),
            &logical_parent,
            &parent_path,
            &unselected_config,
            PARENT,
        );
        assert_eq!(fill_json(&unselected, "build")["state"], "unselected");
        assert!(
            fill_json(&unselected, "build").get("history").is_none(),
            "an unselected Alcove has no fill history to classify"
        );
        fs::write(
            root.path().join(PROJECT_MANIFEST),
            tracked_project.replace(
                "fill = { build = \"build\", test = \"test\" }",
                "fill = { test = \"test\" }",
            ),
        )
        .unwrap();
        let rendered = run(
            false,
            Some(root.path()),
            &RitualCommand::Status {
                path: parent_path.clone(),
            },
        )
        .unwrap()
        .rendered;
        assert!(
            rendered.contains("Alcove 'build': unselected"),
            "{rendered}"
        );
        assert!(rendered.contains("no fill alias is selected"), "{rendered}");
        fs::write(root.path().join(PROJECT_MANIFEST), &tracked_project).unwrap();

        let changed = FILL.replace(
            "output.log = { kind = \"file\", from = \"compile.log\" }",
            "output.log = { kind = \"tree\", from = \"compile.log\" }",
        );
        fs::write(&fill_path, changed).unwrap();
        let mismatches =
            current_alcove_fills(root.path(), &logical_parent, &parent_path, &config, PARENT);
        let build = fill_json(&mismatches, "build");
        assert_eq!(build["state"], "mismatch");
        assert_eq!(build["path"], fill_path.to_str().unwrap());
        assert!(differs(&build, "output.log"), "{build}");

        fs::remove_file(&fill_path).unwrap();
        let unavailable =
            current_alcove_fills(root.path(), &logical_parent, &parent_path, &config, PARENT);
        assert_eq!(fill_json(&unavailable, "build")["state"], "missing");
        let rendered = run(
            false,
            Some(root.path()),
            &RitualCommand::Status {
                path: parent_path.clone(),
            },
        )
        .unwrap()
        .rendered;
        assert!(rendered.contains("Alcove 'build': missing"), "{rendered}");
        assert!(rendered.contains("selected fill document does not exist"));
        assert!(unavailable.iter().any(|fill| fill.alcove == "test"));
        fs::create_dir(&fill_path).unwrap();
        let unreadable =
            current_alcove_fills(root.path(), &logical_parent, &parent_path, &config, PARENT);
        assert_eq!(fill_json(&unreadable, "build")["state"], "unavailable");
        let rendered = run(
            false,
            Some(root.path()),
            &RitualCommand::Status {
                path: parent_path.clone(),
            },
        )
        .unwrap()
        .rendered;
        assert!(
            rendered.contains("Alcove 'build': unavailable"),
            "{rendered}"
        );
        assert!(rendered.contains("the selected fill document cannot be read"));
        fs::remove_dir(&fill_path).unwrap();
        fs::write(&fill_path, "not a Ritual document").unwrap();
        let malformed =
            current_alcove_fills(root.path(), &logical_parent, &parent_path, &config, PARENT);
        assert_eq!(
            fill_json(&malformed, "build"),
            serde_json::json!({
                "state": "malformed",
                "path": fill_path,
                "reason": "invalid_definition",
            })
        );
        assert!(malformed.iter().any(|fill| fill.alcove == "test"));
        fs::write(&fill_path, BASE).unwrap();
        let non_contract =
            current_alcove_fills(root.path(), &logical_parent, &parent_path, &config, PARENT);
        let build = fill_json(&non_contract, "build");
        assert_eq!(build["state"], "malformed");
        assert_eq!(build["reason"], "no_contract");
        assert!(build["normalized_definition_identity"].is_string());
        let rendered = run(
            false,
            Some(root.path()),
            &RitualCommand::Status {
                path: parent_path.clone(),
            },
        )
        .unwrap()
        .rendered;
        assert!(rendered.contains("the selected Ritual does not restate an imported contract"));
        assert!(
            rendered.contains("fill normalized Ritual definition identity:"),
            "{rendered}"
        );

        let authority = invocation_authority(None, config.project.id).unwrap();
        let mut lore = LoreStore::initialize(root.path()).unwrap();
        let registration = lore
            .track(
                &authority,
                &Name::new("build").unwrap(),
                "rituals/build.ritual.toml",
                FILL,
            )
            .unwrap();
        fs::write(&fill_path, FILL).unwrap();
        let continuation = registration.continuation.as_ref().unwrap();
        let bound = BoundRitual {
            alias: "build".to_owned(),
            grimoire: registration.grimoire,
            bloodline: continuation.bloodline,
        };
        let root_scion = registration.root_revision.id();
        let selected_binding = tracked_project.replace(
            "[ritual.build]\npath = \"rituals/build.ritual.toml\"",
            &format!(
                "[ritual.build]\npath = \"rituals/build.ritual.toml\"\ngrimoire = \"{}\"\ndefault_bloodline = \"{}\"",
                bound.grimoire, bound.bloodline
            ),
        );
        let selected_config = ProjectConfig::parse(&selected_binding).unwrap();
        let held_history = current_alcove_fills(
            root.path(),
            &logical_parent,
            &parent_path,
            &selected_config,
            PARENT,
        );
        assert_eq!(fill_json(&held_history, "build")["history"], "unavailable");
        drop(lore);
        let mut lore = LoreStore::initialize(root.path()).unwrap();
        lore.record(
            &authority,
            &bound,
            "rituals/build.ritual.toml",
            &format!("{FILL}\n# selected revision\n"),
            &RecordIntent::ordinary(),
        )
        .unwrap();
        drop(lore);
        let selected = current_alcove_fills(
            root.path(),
            &logical_parent,
            &parent_path,
            &selected_config,
            PARENT,
        );
        assert_eq!(fill_json(&selected, "build")["history"], "selected");
        let mut lore = LoreStore::initialize(root.path()).unwrap();
        lore.record(
            &authority,
            &bound,
            "rituals/build.ritual.toml",
            &format!("{FILL}\n# rival revision\n"),
            &RecordIntent {
                expected: Some(root_scion),
                identical: IdenticalContentPolicy::Refuse,
                rivals: RivalPolicy::Accept,
            },
        )
        .unwrap();
        drop(lore);
        fs::write(&fill_path, FILL).unwrap();
        let tracked_config = ProjectConfig::parse(&PROJECT.replace(
            "[ritual.build]\npath = \"rituals/build.ritual.toml\"",
            &format!(
                "[ritual.build]\npath = \"rituals/build.ritual.toml\"\ngrimoire = \"{}\"\ndefault_bloodline = \"{}\"",
                bound.grimoire, bound.bloodline
            ),
        ))
        .unwrap();
        let rival = current_alcove_fills(
            root.path(),
            &logical_parent,
            &parent_path,
            &tracked_config,
            PARENT,
        );
        let build = fill_json(&rival, "build");
        assert_eq!(build["state"], "matches");
        assert_eq!(build["history"], "rival");
        assert!(rival.iter().any(|fill| fill.alcove == "test"));
    }

    const BASE: &str = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"make\"]\n",
    );
    const EDITED: &str = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"make\", \"release\"]\n",
    );
    const INVALID_GRAPH: &str = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"a\", \"b\"]\n",
        "[ritual.summon.a]\ncommand = [\"true\"]\n",
        "slots.out = { path = \"/a-out\", kind = \"file\" }\n",
        "[ritual.summon.b]\ncommand = [\"true\"]\n",
        "input = [{ from = \"a.out\", target = \"/in\", access = \"read\" }]\n",
    );

    fn run_args(args: &[&str]) -> (String, String) {
        let (stdout, stderr, _) = run_args_with_status(args);
        (stdout, stderr)
    }

    fn strip_project_context(stdout: String) -> String {
        if stdout.starts_with("Project: ") {
            stdout
                .split_once('\n')
                .map_or(stdout.clone(), |(_, report)| report.to_owned())
        } else {
            stdout
        }
    }

    fn run_args_with_status(args: &[&str]) -> (String, String, std::process::ExitCode) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let status = execute(args, &mut out, &mut err);
        (
            strip_project_context(String::from_utf8(out).unwrap()),
            String::from_utf8(err).unwrap(),
            status,
        )
    }

    fn write(project: &Path, relative: &str, text: &str) -> PathBuf {
        let full = project.join(relative);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, text).unwrap();
        full
    }

    fn json(rendered: &str) -> Value {
        serde_json::from_str(rendered).unwrap()
    }

    /// A project set up the way an author's would be: a document, and a
    /// `giwri.toml` that does not yet consume anything.
    struct Project {
        directory: TempDir,
    }

    impl Project {
        fn new() -> Self {
            let directory = TempDir::new().unwrap();
            write(directory.path(), "ci.toml", BASE);
            write(
                directory.path(),
                "giwri.toml",
                concat!(
                    giwri_grammar::schema_line!(),
                    "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent.toml\", \"ci.toml\", \"nested\", \"novel.toml\"]\n"
                ),
            );
            Self { directory }
        }

        fn root(&self) -> &str {
            self.directory.path().to_str().unwrap()
        }

        fn file(&self) -> String {
            self.directory
                .path()
                .join("ci.toml")
                .to_str()
                .unwrap()
                .to_owned()
        }

        fn edit(&self, text: &str) {
            fs::write(self.directory.path().join("ci.toml"), text).unwrap();
        }

        fn ritual(&self, args: &[&str]) -> (String, String) {
            let mut all = vec!["giwri", "--project", self.root(), "ritual"];
            all.extend_from_slice(args);
            run_args(&all)
        }

        fn ritual_json(&self, args: &[&str]) -> Value {
            let mut all = vec!["giwri", "--json", "--project", self.root(), "ritual"];
            all.extend_from_slice(args);
            json(&run_args(&all).0)
        }

        /// Tracks the document and declares the binding `track` reported, which
        /// is the whole round trip a real author performs.
        fn track(&self) -> Value {
            let file = self.file();
            let payload = self.ritual_json(&["track", &file, "--name", "ci"])["payload"].clone();
            self.declare(payload["binding"]["toml"].as_str().unwrap());
            payload
        }

        fn declare(&self, stanza: &str) {
            write(
                self.directory.path(),
                "giwri.toml",
                &format!(
                    "giwri_schema = \"{giwri_schema_version}\"\n\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent.toml\", \"ci.toml\", \"nested\", \"novel.toml\"]\n\n{stanza}",
                    giwri_schema_version = giwri_grammar::SCHEMA_VERSION
                ),
            );
        }
    }

    /// The stanza `track` prints and the `giwri.toml` parser reads are one
    /// grammar. The emitter renders every binding key from the same constants
    /// the parser claims, so the printed stanza round-trips — and its key set
    /// is exactly the binding grammar, with `default_bloodline` present only
    /// when a continuation was established.
    #[test]
    fn the_emitted_binding_stanza_round_trips_through_the_manifest_parser() {
        fn stanza_keys(stanza: &str) -> Vec<&str> {
            stanza
                .lines()
                .skip(1)
                .filter_map(|line| line.split_once(" = "))
                .map(|(key, _)| key)
                .collect()
        }

        let project = Project::new();
        let tracked = project.track();
        let stanza = tracked["binding"]["toml"].as_str().unwrap();
        assert!(stanza.starts_with(&format!("[{}.ci]\n", ritual_binding::TABLE)));
        assert_eq!(
            stanza_keys(stanza),
            vec![
                ritual_binding::PATH,
                ritual_binding::GRIMOIRE,
                ritual_binding::DEFAULT_BLOODLINE,
            ]
        );

        let config = ProjectConfig::parse(&format!(
            "{SCHEMA_KEY} = \"{SCHEMA_VERSION}\"\n\n[{}]\n\
             {} = \"01920000-0000-7000-8000-000000000001\"\n{} = \"p\"\n\n\
             [capture]\ninclude = [\"ci.toml\"]\n\n{stanza}",
            project_grammar::TABLE,
            project_grammar::ID,
            project_grammar::NAME,
        ))
        .expect("what the emitter prints, the manifest parser reads");
        assert!(config.rituals.contains_key("ci"));

        // With no continuation the stanza names no Bloodline at all, so its
        // key set is the binding grammar minus the optional one.
        let root = scion_fixture();
        let registration = RitualRegistration {
            grimoire: root.grimoire(),
            root_revision: Box::new(root),
            continuation: None,
            incomplete: None,
        };
        let bound = binding_payload("ci", &LogicalPath::new("ci.toml").unwrap(), &registration);
        assert_eq!(
            stanza_keys(&bound.toml),
            vec![ritual_binding::PATH, ritual_binding::GRIMOIRE]
        );
    }

    /// `track` establishes the history and *reports* the configuration a
    /// project needs to consume it. It never edits `giwri.toml` itself: a
    /// history command that rewrote the author's own source would discard their
    /// comments and formatting to save a paste.
    #[test]
    fn tracking_establishes_a_history_and_reports_the_binding_to_declare() {
        let project = Project::new();
        let file = project.file();
        let (rendered, stderr) = project.ritual(&["track", &file, "--name", "ci"]);
        assert_eq!(stderr, "");
        assert!(rendered.starts_with("tracked: ci at ritual_revision:"));
        assert!(
            rendered.contains("add this to giwri.toml:"),
            "the stanza is reported: {rendered}"
        );
        assert!(rendered.contains("[ritual.ci]"));
        assert!(
            rendered.contains("Capture grant: ensure [capture].include covers"),
            "the binding's separate grant requirement is explicit: {rendered}"
        );

        let payload = project.ritual_json(&["track", &file, "--name", "ci"])["payload"].clone();
        assert!(
            payload["grimoire"]
                .as_str()
                .unwrap()
                .starts_with("grimoire:")
        );
        assert!(
            payload["root_revision"]
                .as_str()
                .unwrap()
                .starts_with("ritual_revision:")
        );
        assert!(
            payload["bloodline"]
                .as_str()
                .unwrap()
                .starts_with("bloodline:")
        );
        assert!(
            payload["first_advance"]
                .as_str()
                .unwrap()
                .starts_with("bloodline_advance:")
        );
        assert!(payload["incomplete"].is_null());
        assert_eq!(payload["binding"]["path"], "ci.toml");
        assert_eq!(payload["binding"]["alias"], "ci");
        assert_eq!(
            payload["identity"]["definition_text"]
                .as_str()
                .unwrap()
                .split(':')
                .next(),
            Some("definition-text")
        );
    }

    #[test]
    fn a_tracked_lifecycle_exercises_clean_textual_and_semantic_divergence() {
        let project = Project::new();
        let file = project.file();
        project.track();

        assert!(project.ritual(&["status", &file]).0.contains("clean"));

        project.edit(&format!("# comment\n{BASE}"));
        assert!(
            project
                .ritual(&["status", &file])
                .0
                .contains("textually diverged, semantically identical")
        );

        project.edit(EDITED);
        assert!(
            project
                .ritual(&["status", &file])
                .0
                .contains("unrecorded workflow changes: ritual")
        );

        let recorded = project.ritual(&["record", &file]).0;
        assert!(recorded.starts_with("recorded: "));
        assert!(recorded.contains("-- selected"), "{recorded}");
        assert!(project.ritual(&["status", &file]).0.contains("clean"));
    }

    #[test]
    fn recording_identical_content_must_be_deliberate() {
        let project = Project::new();
        let file = project.file();
        project.track();

        let refused = project.ritual_json(&["record", &file]);
        assert_eq!(refused["error"]["code"], "identical_content");

        let allowed = project.ritual_json(&["record", &file, "--allow-identical"]);
        assert_eq!(allowed["payload"]["advance"]["outcome"], "advanced");
    }

    /// The composed action's two halves are reported separately, and a refused
    /// selection never erases the truthful authoring observation.
    #[test]
    fn a_stale_expectation_records_the_revision_and_refuses_only_the_selection() {
        let project = Project::new();
        let file = project.file();
        let tracked = project.track();
        let stale = tracked["root_revision"].as_str().unwrap().to_owned();

        project.edit(EDITED);
        project.ritual(&["record", &file]);

        project.edit(&format!("# a third author\n{BASE}"));
        let (rendered, _, status) = run_args_with_status(&[
            "giwri",
            "--project",
            project.root(),
            "ritual",
            "record",
            &file,
            "--expect-head",
            &stale,
        ]);
        assert!(rendered.contains("recorded, not selected: stale_observed_frontier"));
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", std::process::ExitCode::from(1)),
            "a composition that only partly completed does not report success"
        );

        let payload = project.ritual_json(&["status", &file])["payload"].clone();
        assert_eq!(
            payload["selection"], "scion",
            "a refused selection moved nothing"
        );
    }

    /// Proceeding from a known stale frontier is a legitimate explicit choice,
    /// and the divergence it creates is reported in the documented words.
    #[test]
    fn an_accepted_stale_expectation_leaves_the_bloodline_with_rival_scions() {
        let project = Project::new();
        let file = project.file();
        let tracked = project.track();
        let stale = tracked["root_revision"].as_str().unwrap().to_owned();

        project.edit(EDITED);
        project.ritual(&["record", &file]);

        project.edit(&format!("# a rival\n{BASE}"));
        let rendered = project
            .ritual(&["record", &file, "--expect-head", &stale, "--accept-rival"])
            .0;
        assert!(rendered.contains("the bloodline now has rival scions"));

        let status = project.ritual(&["status", &file]).0;
        assert!(
            status.contains(
                "the bloodline has rival scions; its succession must be settled before invocation"
            ),
            "{status}"
        );
        let payload = project.ritual_json(&["status", &file])["payload"].clone();
        assert_eq!(payload["selection"], "rival");
        assert_eq!(payload["claimants"].as_array().unwrap().len(), 2);

        // Ordinary advancement is unavailable until the succession is settled.
        project.edit(&format!("# another\n{BASE}"));
        assert_eq!(
            project.ritual_json(&["record", &file])["error"]["code"],
            "divergent_bloodline"
        );
    }

    #[test]
    fn an_expectation_that_names_nothing_this_bloodline_selected_is_refused() {
        let project = Project::new();
        let file = project.file();
        project.track();
        project.edit(EDITED);

        let foreign = giwri_history::RitualRevisionId::generate().to_string();
        assert_eq!(
            project.ritual_json(&["record", &file, "--expect-head", &foreign])["error"]["code"],
            "expected_head_mismatch"
        );
        assert_eq!(
            project.ritual_json(&["record", &file, "--expect-head", "not-an-identity"])["error"]["code"],
            "malformed_revision_id"
        );
        assert_eq!(
            project.ritual_json(&[
                "record",
                &file,
                "--expect-head",
                &giwri_history::BloodlineId::generate().to_string()
            ])["error"]["code"],
            "record_kind_mismatch",
            "an --expect-head naming another record family is refused, not adopted"
        );
    }

    /// An unbound path is not an error: `status` reports what it can, which is
    /// exact-content correspondence and never origin.
    #[test]
    fn an_unbound_path_reports_content_correspondence_rather_than_failing() {
        let project = Project::new();
        project.track();
        // A document the project declares no binding for.
        let other = write(project.directory.path(), "other.toml", BASE);
        let other = other.to_str().unwrap();

        let rendered = project.ritual(&["status", other]).0;
        assert!(rendered.starts_with("untracked -- exact content matches 1 recorded revision(s)"));
        let payload = project.ritual_json(&["status", other])["payload"].clone();
        assert_eq!(payload["tracked"], false);
        assert_eq!(payload["content_matches"].as_array().unwrap().len(), 1);

        write(project.directory.path(), "novel.toml", EDITED);
        let novel = project.directory.path().join("novel.toml");
        assert!(
            project
                .ritual(&["status", novel.to_str().unwrap()])
                .0
                .contains("no exact-content correspondence")
        );
    }

    #[test]
    fn recording_and_snapshotting_require_a_declared_binding() {
        let project = Project::new();
        let file = project.file();
        project.track();
        // Undeclare it again.
        write(
            project.directory.path(),
            "giwri.toml",
            concat!(
                giwri_grammar::schema_line!(),
                "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent.toml\", \"ci.toml\", \"nested\", \"novel.toml\"]\n"
            ),
        );
        for action in [
            vec!["record", file.as_str()],
            vec!["snapshot", file.as_str()],
        ] {
            assert_eq!(
                project.ritual_json(&action)["error"]["code"],
                "ritual_not_tracked"
            );
        }
    }

    /// An untracked binding names a file and no history. The commands that
    /// need its Grimoire refuse it, before or after a store exists, with the
    /// command that starts one; `track` starts one and only reports the
    /// stanza, leaving `giwri.toml` byte-identical.
    #[test]
    fn an_untracked_binding_is_refused_by_history_commands_and_tracked_by_track() {
        let project = Project::new();
        let file = project.file();
        project.declare("[ritual.ci]\npath = \"ci.toml\"\n");
        let manifest = project.directory.path().join("giwri.toml");
        let declared = fs::read(&manifest).unwrap();
        let refused = |project: &Project| {
            for action in [
                vec!["status", file.as_str()],
                vec!["record", file.as_str()],
                vec!["snapshot", file.as_str()],
            ] {
                let error = &project.ritual_json(&action)["error"];
                assert_eq!(error["code"], "binding_untracked", "{action:?}: {error}");
                assert!(
                    error["message"]
                        .as_str()
                        .unwrap()
                        .contains("giwri ritual track"),
                    "{error}"
                );
            }
        };
        refused(&project);
        let tracked = project.ritual_json(&["track", &file, "--name", "ci"]);
        assert!(
            tracked["payload"]["binding"]["toml"]
                .as_str()
                .unwrap()
                .contains("grimoire = \"grimoire:"),
            "{tracked}"
        );
        assert_eq!(fs::read(&manifest).unwrap(), declared);
        refused(&project);
    }

    /// A raw edit is preserved with its placement unresolved, and nothing is
    /// selected. Unlike `record`, it does not require a valid graph: preserving
    /// what was actually written matters more here than judging it.
    #[test]
    fn a_snapshot_preserves_an_unresolved_revision_without_selecting_it() {
        let project = Project::new();
        let file = project.file();
        project.track();
        project.edit(INVALID_GRAPH);

        let rendered = project
            .ritual(&["snapshot", &file, "--note", "raw edit, unreconciled"])
            .0;
        assert!(rendered.starts_with("snapshot: ritual_revision:"));
        assert!(
            rendered.contains("(unresolved) -- raw edit, unreconciled"),
            "{rendered}"
        );

        let payload = project.ritual_json(&["snapshot", &file])["payload"].clone();
        assert_eq!(payload["ancestry"], "unresolved");
        assert!(payload["note"].is_null());

        project.edit(BASE);
        assert!(
            project.ritual(&["status", &file]).0.contains("clean"),
            "a snapshot records history; it does not resolve divergence"
        );
    }

    #[test]
    fn an_import_reports_correspondence_or_establishes_a_new_history() {
        let project = Project::new();
        let file = project.file();
        project.track();

        let matched = project.ritual(&["import", &file]).0;
        assert!(matched.starts_with("exact content matches 1 recorded revision(s)"));

        let borrowed = write(project.directory.path(), "borrowed.toml", EDITED);
        let borrowed = borrowed.to_str().unwrap();
        let apocryphal = project.ritual(&["import", borrowed]).0;
        assert!(apocryphal.starts_with("apocryphal: ritual_revision:"));
        assert_eq!(
            project.ritual_json(&["import", borrowed])["payload"]["outcome"],
            "content_matched",
            "the second import of those bytes reports correspondence"
        );

        let novel = write(
            project.directory.path(),
            "novel.toml",
            &format!("# novel\n{EDITED}"),
        );
        let novel = novel.to_str().unwrap();
        let rooted = project.ritual_json(&["import", novel, "--new-root", "--name", "borrowed-ci"]);
        assert_eq!(rooted["payload"]["outcome"], "new_root");
        assert_eq!(rooted["payload"]["binding"]["alias"], "borrowed-ci");
        assert!(
            project
                .ritual(&["import", novel, "--new-root", "--name", "borrowed-ci"])
                .0
                .contains("add this to giwri.toml:")
        );
    }

    /// `verify` is the one command whose report decides its exit code: 0 for a
    /// sound project, 1 for one with problems, the way a linter reports lint.
    #[test]
    fn verify_reports_what_it_found_and_its_verdict_is_the_exit_code() {
        let project = Project::new();
        let file = project.file();
        project.track();

        let (rendered, stderr, status) =
            run_args_with_status(&["giwri", "--project", project.root(), "ritual", "verify"]);
        assert_eq!(stderr, "");
        assert!(rendered.contains("-- sound"), "{rendered}");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", std::process::ExitCode::SUCCESS)
        );

        let payload = project.ritual_json(&["verify"])["payload"].clone();
        assert_eq!(payload["sound"], true);
        assert_eq!(payload["records"], 4);
        assert_eq!(payload["revisions"], 1);
        assert_eq!(
            payload["problems"].as_array().unwrap().as_slice(),
            &[] as &[serde_json::Value]
        );

        // Damage one preserved definition and the verdict flips.
        corrupt_one_object(project.directory.path(), BASE.as_bytes());
        let (rendered, _, status) =
            run_args_with_status(&["giwri", "--project", project.root(), "ritual", "verify"]);
        assert!(rendered.contains("problem(s)"), "{rendered}");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", std::process::ExitCode::from(1))
        );
        let payload = project.ritual_json(&["verify"])["payload"].clone();
        assert_eq!(payload["sound"], false);
        assert_ne!(
            payload["problems"].as_array().unwrap().as_slice(),
            &[] as &[serde_json::Value]
        );
        assert_eq!(payload["problems"][0]["code"], "content_digest_mismatch");
        let _ = file;
    }

    /// The rebuildable content index is audited as metadata: a planted entry
    /// the layout contradicts flips the verdict under its own stable code,
    /// and never masquerades as content damage.
    #[test]
    fn verify_reports_a_planted_index_defect_with_its_own_code() {
        use giwri_store::ContentIndex as _;

        let project = Project::new();
        let file = project.file();
        project.track();

        let stale = giwri_store::ContentDescriptor::whole(giwri_domain::ContentDigest::compute(
            giwri_domain::DigestDomain::FileContent,
            b"never preserved here",
        ));
        let index = giwri_store::DurableContentIndex::create(project.directory.path()).unwrap();
        index.install(&stale).unwrap();
        drop(index);

        let payload = project.ritual_json(&["verify"])["payload"].clone();
        assert_eq!(payload["sound"], false);
        let problems = payload["problems"].as_array().unwrap();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0]["code"], "content_index_defect");
        let _ = file;
    }

    fn corrupt_one_object(project_root: &Path, original: &[u8]) {
        let mut pending = vec![
            project_root
                .join(giwri_domain::ENGINE_STATE_DIRECTORY)
                .join("store")
                .join("objects"),
        ];
        let mut holding = None;
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(&directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else if fs::read(&path).unwrap() == original {
                    holding = Some(path);
                }
            }
        }
        let holding = holding.expect("the object holding those bytes is stored somewhere");
        fs::write(holding, b"not the definition").unwrap();
    }

    #[test]
    fn commands_that_need_a_project_refuse_one_that_is_not_there() {
        let project = Project::new();
        let file = project.file();
        let missing = project.directory.path().join("absent");
        let missing = missing.to_str().unwrap();
        let error = run_args(&[
            "giwri",
            "--json",
            "--project",
            missing,
            "ritual",
            "status",
            &file,
        ])
        .0;
        assert_eq!(json(&error)["error"]["code"], "project_root_missing");

        // An initialized project root with no substrate has nothing to report
        // on or verify.
        let bare = TempDir::new().unwrap();
        write(bare.path(), "ci.toml", BASE);
        write(
            bare.path(),
            "giwri.toml",
            concat!(
                giwri_grammar::schema_line!(),
                "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent.toml\", \"ci.toml\", \"nested\", \"novel.toml\"]\n"
            ),
        );
        for action in ["status", "verify"] {
            let mut args = vec![
                "giwri",
                "--json",
                "--project",
                bare.path().to_str().unwrap(),
                "ritual",
                action,
            ];
            let owned = bare.path().join("ci.toml");
            if action == "status" {
                args.push(owned.to_str().unwrap());
            }
            assert_eq!(
                json(&run_args(&args).0)["error"]["code"],
                "store_not_initialized"
            );
        }
    }

    #[test]
    fn a_document_outside_the_project_has_no_portable_path_to_track_it_under() {
        let project = Project::new();
        let elsewhere = TempDir::new().unwrap();
        let outside = write(elsewhere.path(), "ci.toml", BASE);
        let outside = outside.to_str().unwrap();
        assert_eq!(
            project.ritual_json(&["track", outside, "--name", "ci"])["error"]["code"],
            "path_outside_project"
        );
    }

    #[test]
    fn arguments_that_cannot_be_resolved_are_refused_before_the_substrate_is_touched() {
        let project = Project::new();
        let file = project.file();
        assert_eq!(
            project.ritual_json(&["track", &file, "--name", "not a name"])["error"]["code"],
            "invalid_ritual_name"
        );
        assert_eq!(
            project.ritual_json(&["track", &file, "--name", "ci", "--note", ""])["error"]["code"],
            "invalid_provenance_note"
        );
        let absent = project.directory.path().join("absent.toml");
        assert_eq!(
            project.ritual_json(&["status", absent.to_str().unwrap()])["error"]["code"],
            "unreadable_file"
        );
    }

    /// `track` and `record` fully graph-validate; an invalid Ritual is never
    /// established or recorded.
    #[test]
    fn tracking_and_recording_refuse_a_ritual_whose_graph_is_invalid() {
        let project = Project::new();
        let file = project.file();
        project.track();
        project.edit(INVALID_GRAPH);
        assert_eq!(
            project.ritual_json(&["record", &file])["error"]["code"],
            "invalid_entry"
        );

        let broken = Project::new();
        broken.edit(INVALID_GRAPH);
        let broken_file = broken.file();
        assert_eq!(
            broken.ritual_json(&["track", &broken_file, "--name", "ci"])["error"]["code"],
            "invalid_entry"
        );
    }

    #[test]
    fn a_malformed_project_configuration_is_reported_as_the_definition_error_it_is() {
        let project = Project::new();
        let file = project.file();
        project.track();
        write(
            project.directory.path(),
            "giwri.toml",
            concat!(
                giwri_grammar::schema_line!(),
                "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent.toml\", \"ci.toml\", \"nested\", \"novel.toml\"]\n\n[ritual.ci]\npath = 3\n"
            ),
        );
        assert_eq!(
            project.ritual_json(&["status", &file])["error"]["code"],
            "unexpected_type"
        );
    }

    /// A binding whose Grimoire this project's history does not hold fails
    /// closed rather than being adopted.
    #[test]
    fn a_binding_naming_a_history_this_project_does_not_hold_is_refused() {
        let project = Project::new();
        let file = project.file();
        project.track();
        project.declare(&format!(
            "[ritual.ci]\npath = \"ci.toml\"\ngrimoire = \"{}\"\ndefault_bloodline = \"{}\"\n",
            giwri_history::GrimoireId::generate(),
            giwri_history::BloodlineId::generate()
        ));
        project.edit(EDITED);
        assert_eq!(
            project.ritual_json(&["record", &file])["error"]["code"],
            "unknown_referent"
        );
    }

    /// A binding that names no maintained continuation can still preserve an
    /// unresolved revision — `snapshot` needs a Grimoire, not a Bloodline.
    #[test]
    fn a_binding_without_a_continuation_can_still_preserve_but_not_record() {
        let project = Project::new();
        let file = project.file();
        let tracked = project.track();
        project.declare(&format!(
            "[ritual.ci]\npath = \"ci.toml\"\ngrimoire = \"{}\"\n",
            tracked["grimoire"].as_str().unwrap()
        ));
        project.edit(EDITED);
        assert_eq!(
            project.ritual_json(&["record", &file])["error"]["code"],
            "no_default_bloodline"
        );
        assert_eq!(
            project.ritual_json(&["snapshot", &file])["payload"]["ancestry"],
            "unresolved"
        );
        assert_eq!(
            project.ritual_json(&["status", &file])["error"]["code"],
            "no_default_bloodline"
        );
    }

    /// The renderers are pure functions over the facade's outcomes, so the
    /// states the CLI cannot itself provoke — an interrupted continuation, a
    /// Bloodline that has selected nothing — are still rendered and pinned here
    /// rather than left to be discovered in the field.
    #[test]
    fn every_report_state_the_facade_can_return_renders() {
        let probe_bound = BoundRitual {
            alias: "ci".to_owned(),
            grimoire: giwri_history::GrimoireId::generate(),
            bloodline: giwri_history::BloodlineId::generate(),
        };
        let digest = giwri_ritual::DocumentIdentity::compute(BASE)
            .unwrap()
            .0
            .definition_text();

        // A Bloodline that has recorded no selection.
        let unselected = RitualStatus::Unselected {
            bound: probe_bound.clone(),
            definition_text: digest,
        };
        let payload = status_payload(&unselected);
        assert_eq!(payload.selection.as_deref(), Some("unselected"));
        assert_eq!(payload.alias.as_deref(), Some("ci"));
        assert_eq!(payload.definition_text, Some(digest.to_string()));
        assert!(
            status_summary_line(&unselected).contains("the bloodline has selected nothing yet")
        );

        // A divergence in a domain other than the workflow itself.
        let overlay_only = RitualStatus::Tracked {
            bound: probe_bound,
            scion: Box::new(scion_fixture()),
            divergence: Divergence::SemanticallyDiverged(vec![DivergedDomain::FaultOverlay]),
        };
        assert!(
            status_summary_line(&overlay_only).contains("recorded identity changed: fault_overlay"),
            "only a `ritual` divergence is an unrecorded *workflow* change"
        );
        assert_eq!(
            status_payload(&overlay_only).divergence.unwrap(),
            DivergencePayload {
                level: "semantically_diverged".to_owned(),
                diverged_domains: vec!["fault_overlay".to_owned()],
            }
        );

        // A `track` whose continuation did not finalize still reports the
        // Grimoire it established, because the author needs it to bind.
        let root = scion_fixture();
        let registration = RitualRegistration {
            grimoire: root.grimoire(),
            root_revision: Box::new(root),
            continuation: None,
            incomplete: Some(giwri_lore::LoreError::new(
                "store/registry.giwri",
                giwri_lore::LoreErrorKind::StoreNotInitialized,
            )),
        };
        let payload = track_payload("ci", &LogicalPath::new("ci.toml").unwrap(), &registration);
        assert!(payload.bloodline.is_none());
        assert!(payload.first_advance.is_none());
        assert!(
            !payload.binding.toml.contains("default_bloodline"),
            "a binding with no continuation names none"
        );
        assert_eq!(payload.binding.default_bloodline, None);
        let rendered = track_summary_line(&payload);
        assert!(rendered.contains("no continuation was established: store_not_initialized"));
        assert!(
            rendered.contains("add this to giwri.toml:"),
            "the Grimoire it did establish is still reported: {rendered}"
        );
    }

    /// One `RitualRevision` to render a status against.
    fn scion_fixture() -> giwri_history::RitualRevision {
        let project = Project::new();
        let mut store = giwri_lore::LoreStore::initialize(project.directory.path()).unwrap();
        let authority = giwri_domain::AuthorityContext::new(
            giwri_domain::ObservationTimestamp::new(0, giwri_domain::ClockQuality::Unknown),
            giwri_domain::PrincipalUse::new(
                giwri_domain::PrincipalRef::unknown(),
                giwri_domain::SelectionSource::Unknown,
                giwri_domain::Assurance::Asserted,
            ),
            giwri_domain::InvocationCause::Direct {
                interface: giwri_domain::Interface::Cli,
            },
            project_bindings(project.directory.path())
                .expect("the fixture project is initialized")
                .project
                .id,
        );
        *store
            .track(&authority, &Name::new("ci").unwrap(), "ci.toml", BASE)
            .unwrap()
            .root_revision
    }

    /// A Ritual that declares a fault overlay and run metadata pins those
    /// domains too, and the report carries all four identities rather than the
    /// one that is always present.
    #[test]
    fn a_ritual_with_every_optional_domain_reports_every_identity() {
        let project = Project::new();
        project.edit(giwri_grammar::WORKED_EXAMPLE);
        let file = project.file();
        let identity =
            project.ritual_json(&["track", &file, "--name", "ci"])["payload"]["identity"].clone();
        for domain in [
            "definition_text",
            "normalized_definition",
            "normalized_fault_overlay",
            "normalized_run_metadata",
        ] {
            assert!(
                identity[domain].is_string(),
                "{domain} is pinned by this document"
            );
        }
    }

    /// `--project` is optional: omitting it means the nearest initialized
    /// ancestor of where the author stands, however deep in the project that
    /// is. The fixture names the starting directory rather than moving the
    /// process there, because the working directory is shared by every test
    /// running in this process.
    #[test]
    fn omitting_the_project_root_means_the_nearest_initialized_ancestor() {
        let project = Project::new();
        project.track();
        let nested = project.directory.path().join("nested").join("deeper");
        fs::create_dir_all(&nested).unwrap();

        let report = run_from(false, None, Some(&nested), &RitualCommand::Verify)
            .expect("the walk finds the enclosing initialized project");
        assert!(report.sound, "{}", report.rendered);
        assert!(
            report
                .rendered
                .starts_with(&format!("Project: {} (discovered)\n", project.root())),
            "discovery is identified in the human report: {}",
            report.rendered
        );
        assert!(
            report
                .rendered
                .split_once('\n')
                .is_some_and(|(_, body)| body.starts_with("verified:")),
            "{}",
            report.rendered
        );

        // Starting where no project encloses the invocation finds nothing to
        // verify, rather than some other project.
        let outside = TempDir::new().unwrap();
        let error = run_from(false, None, Some(outside.path()), &RitualCommand::Verify)
            .expect_err("no initialized ancestor encloses a bare directory");
        assert_eq!(crate::error_code::code(&error), "no_enclosing_project");
        assert_eq!(error.location(), outside.path().display().to_string());
    }

    #[test]
    fn a_snapshot_with_nothing_known_about_its_provenance_still_renders() {
        let project = Project::new();
        let file = project.file();
        project.track();
        project.edit(EDITED);
        let rendered = project.ritual(&["snapshot", &file]).0;
        assert!(rendered.contains("(unresolved)"), "{rendered}");
        assert!(!rendered.contains(" -- "), "no note, so nothing after it");
    }

    /// A path spelled with `..` resolves lexically before it is made
    /// project-relative, so the tracked path is the one the file actually has.
    #[test]
    fn a_path_spelled_with_a_parent_component_resolves_before_it_is_tracked() {
        let project = Project::new();
        let spelled = project
            .directory
            .path()
            .join("nested")
            .join("..")
            .join("ci.toml");
        assert_eq!(
            tracked_path_of(project.directory.path(), &spelled)
                .unwrap()
                .as_str(),
            "ci.toml"
        );
    }

    #[test]
    fn lexical_path_normalization_removes_a_parent_after_a_normal_component() {
        assert_eq!(
            lexically_normalized(Path::new("/project/nested/../ritual.toml")),
            PathBuf::from("/project/ritual.toml")
        );
    }

    /// The project root is not a document, and naming it leaves nothing for a
    /// tracked path to be.
    #[test]
    fn the_project_root_itself_has_no_portable_tracked_path() {
        let project = Project::new();
        let error =
            tracked_path_of(project.directory.path(), project.directory.path()).unwrap_err();
        assert_eq!(error_code::code(&error), "malformed_tracked_path");
    }

    #[test]
    fn an_import_that_establishes_a_new_root_still_checks_the_name_it_was_given() {
        let project = Project::new();
        let file = project.file();
        assert_eq!(
            project.ritual_json(&["import", &file, "--new-root", "--name", "not a name"])["error"]
                ["code"],
            "invalid_ritual_name"
        );
    }

    #[test]
    fn every_report_payload_round_trips_and_renders() {
        let project = Project::new();
        let file = project.file();
        let tracked = project.track();
        project.edit(EDITED);
        project.ritual(&["record", &file]);

        for action in [
            vec!["status", file.as_str()],
            vec!["snapshot", file.as_str()],
            vec!["verify"],
        ] {
            let payload = project.ritual_json(&action);
            assert!(payload["payload"].is_object(), "{action:?}");
        }
        assert!(tracked["binding"]["toml"].as_str().unwrap().ends_with('\n'));
        assert!(
            RitualReport::sound("x".to_owned()).sound,
            "a plain report is sound"
        );
        assert!(format!("{:?}", RitualReport::sound("x".to_owned())).contains("RitualReport"));
    }
}
