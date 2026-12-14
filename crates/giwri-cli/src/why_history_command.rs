//! `giwri why grimoire|ritual-revision|bloodline`: explanations over the
//! immutable Ritual workflow history, without consulting a working document.

use crate::cli::WorkflowQuestion;
use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use crate::why_execution_command::typed_id;
use giwri_domain::{Assurance, PrincipalRef, RecordId};
use giwri_engine::ProjectAnchor;
use giwri_history::{
    Ancestry, AuthorshipEvidence, Bloodline, BloodlineId, GrimoireDerivation, GrimoireDerivationId,
    GrimoireId, HistoryClosure, HistoryError, HistoryErrorKind, HistoryIdentity, RitualRevision,
    RitualRevisionId, Selection, advance_frontier, effective_parents, grimoire_root, scion,
    scion_claimants, tethered,
};
use giwri_lore::{LoreError, LoreStore};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What one Bloodline's current immutable selection frontier says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowSelection {
    pub state: String,
    pub claimants: Vec<String>,
    pub frontier: Vec<String>,
}

/// One immutable advance on a Bloodline's selection history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowAdvance {
    pub id: String,
    pub target: String,
    pub observed_frontier: Vec<String>,
}

/// Authorship is deliberately distinct from the principal who recorded a fact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowAuthorship {
    pub author: PrincipalRef,
    pub assurance: Assurance,
}

/// One immutable Bloodline observation and its derived selection view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowBloodline {
    pub id: String,
    pub grimoire: String,
    pub name: String,
    pub authority: giwri_domain::AuthorityContext,
    pub selection: WorkflowSelection,
    pub advances: Vec<WorkflowAdvance>,
}

/// One Grimoire derivation fact, including its explicitly typed endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowDerivation {
    pub id: String,
    pub source_revision: String,
    pub destination_root: String,
    pub authority: giwri_domain::AuthorityContext,
}

/// A concise immutable view of one `RitualRevision`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowRevision {
    pub id: String,
    pub grimoire: String,
    pub ancestry: String,
    pub placement: String,
    pub intrinsic_parents: Vec<String>,
    pub effective_parents: Vec<String>,
    pub tethered: bool,
    pub document_snapshot: String,
    pub normalized_ritual: String,
    pub normalized_fault_overlay: Option<String>,
    pub normalized_run_metadata: Option<String>,
    pub normalization_schema: String,
    pub source_origin: Option<String>,
    pub authorship: Option<WorkflowAuthorship>,
    pub authority: giwri_domain::AuthorityContext,
    pub derivations: Vec<WorkflowDerivation>,
}

/// The answer to `why grimoire <id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGrimoire {
    pub grimoire: String,
    pub label: Option<String>,
    pub authority: giwri_domain::AuthorityContext,
    pub root_revision: Option<String>,
    pub revisions: Vec<WorkflowRevision>,
    pub bloodlines: Vec<WorkflowBloodline>,
    pub derivations: Vec<WorkflowDerivation>,
}

/// The answer to `why ritual-revision <id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyRitualRevision {
    pub ritual_revision: String,
    #[serde(flatten)]
    pub facts: WorkflowRevision,
}

/// The answer to `why bloodline <id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyBloodline {
    #[serde(flatten)]
    pub bloodline: WorkflowBloodline,
}

enum RequestedIdentity {
    Grimoire(GrimoireId),
    RitualRevision(RitualRevisionId),
    Bloodline(BloodlineId),
}

/// Opens existing history read-only and explains the requested workflow fact.
///
/// The project descriptor is already held by `ProjectAnchor`; resolving a
/// query never reads `giwri.toml` bindings or a current Ritual definition.
///
/// # Errors
///
/// Returns a typed argument error for malformed or wrong-family identities
/// (`malformed_history_id`, `id_kind_mismatch`),
/// a missing-local-record error for unknown identities, or the read-only
/// store's integrity/availability error.
pub fn run_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    question: WorkflowQuestion,
    text_id: &str,
) -> Result<String, GiwriError> {
    let requested = match question {
        WorkflowQuestion::Grimoire => RequestedIdentity::Grimoire(parse_identity::<GrimoireId>(
            "grimoire",
            &typed_id::GRIMOIRE,
            text_id,
        )?),
        WorkflowQuestion::RitualRevision => {
            RequestedIdentity::RitualRevision(parse_identity::<RitualRevisionId>(
                "ritual-revision",
                &typed_id::RITUAL_REVISION,
                text_id,
            )?)
        }
        WorkflowQuestion::Bloodline => RequestedIdentity::Bloodline(parse_identity::<BloodlineId>(
            "bloodline",
            &typed_id::BLOODLINE,
            text_id,
        )?),
    };
    let store = LoreStore::open_read_only(&anchored.descriptor_path())?;
    let closure = store.history();
    match requested {
        RequestedIdentity::Grimoire(id) => {
            let answer = explain_grimoire(closure, id)?;
            Ok(answered(json, answer, render_grimoire))
        }
        RequestedIdentity::RitualRevision(id) => {
            let answer = explain_revision(closure, id)?;
            Ok(answered(json, answer, render_revision))
        }
        RequestedIdentity::Bloodline(id) => {
            let answer = explain_bloodline(closure, id)?;
            Ok(answered(json, answer, render_bloodline))
        }
    }
}

fn answered<T: Serialize>(json: bool, payload: T, human: impl FnOnce(&T) -> String) -> String {
    crate::execute::render_success(json, Vec::new(), payload, human)
}

/// The identity `text` names: a malformed value is `malformed_history_id`,
/// and a typed identity of another family is refused by the one parser every
/// `why` question shares ([`typed_id`]), as `id_kind_mismatch`, before any
/// store is opened.
fn parse_identity<T: HistoryIdentity>(
    entity: &str,
    accepts: &typed_id::Accepts,
    text: &str,
) -> Result<T, GiwriError> {
    let location = format!("why.{entity}");
    let id = text.parse::<RecordId>().map_err(|source| {
        CliError::new(
            location.clone(),
            CliErrorKind::MalformedHistoryId {
                entity: entity.to_owned(),
                source,
            },
        )
    })?;
    let id = accepts.admit(&location, text, id)?;
    Ok(T::adopt(location, id).expect("an admitted identity is of the question's family"))
}

fn history_error(error: HistoryError) -> GiwriError {
    LoreError::from(error).into()
}

fn unknown(entity: &str, id: impl HistoryIdentity) -> GiwriError {
    history_error(HistoryError::new(
        format!("why.{entity}"),
        HistoryErrorKind::UnknownReferent(id.as_record_id()),
    ))
}

fn explain_grimoire(closure: &HistoryClosure, id: GrimoireId) -> Result<WhyGrimoire, GiwriError> {
    let record = closure
        .grimoire(id)
        .ok_or_else(|| unknown("grimoire", id))?;
    let revisions = closure
        .revisions_of(id)
        .into_iter()
        .map(|revision| workflow_revision(closure, revision))
        .collect();
    let bloodlines = closure
        .bloodlines_of(id)
        .into_iter()
        .map(|bloodline| workflow_bloodline_record(closure, bloodline))
        .collect();
    let derivations = closure
        .revisions_of(id)
        .into_iter()
        .flat_map(|revision| closure.derivations_touching_revision(revision.id()))
        .map(|derivation| (derivation.id(), workflow_derivation(derivation)))
        .collect::<BTreeMap<GrimoireDerivationId, _>>()
        .into_values()
        .collect();

    Ok(WhyGrimoire {
        grimoire: id.to_string(),
        label: record.label().map(ToString::to_string),
        authority: record.authority().clone(),
        root_revision: grimoire_root(closure, id).map(|root| root.to_string()),
        revisions,
        bloodlines,
        derivations,
    })
}

fn explain_revision(
    closure: &HistoryClosure,
    id: RitualRevisionId,
) -> Result<WhyRitualRevision, GiwriError> {
    let revision = closure
        .revision(id)
        .ok_or_else(|| unknown("ritual-revision", id))?;
    Ok(WhyRitualRevision {
        ritual_revision: id.to_string(),
        facts: workflow_revision(closure, revision),
    })
}

fn explain_bloodline(
    closure: &HistoryClosure,
    id: BloodlineId,
) -> Result<WhyBloodline, GiwriError> {
    Ok(WhyBloodline {
        bloodline: workflow_bloodline(closure, id)?,
    })
}

fn workflow_revision(closure: &HistoryClosure, record: &RitualRevision) -> WorkflowRevision {
    let id = record.id();
    let ancestry = record.ancestry();
    let is_tethered = tethered(closure, id);
    let authorship = record.authorship().map(workflow_authorship);
    let derivations = closure
        .derivations_touching_revision(id)
        .into_iter()
        .map(workflow_derivation)
        .collect();
    WorkflowRevision {
        id: id.to_string(),
        grimoire: record.grimoire().to_string(),
        ancestry: ancestry.placement().to_owned(),
        placement: match (is_tethered, ancestry) {
            (true, _) => "tethered",
            (false, Ancestry::Unresolved) => "unresolved",
            (false, Ancestry::Root | Ancestry::Parents(_)) => "untethered",
        }
        .to_owned(),
        intrinsic_parents: ancestry
            .intrinsic_parents()
            .iter()
            .map(ToString::to_string)
            .collect(),
        effective_parents: effective_parents(closure, id)
            .into_iter()
            .map(|parent| parent.to_string())
            .collect(),
        tethered: is_tethered,
        document_snapshot: record.document_snapshot().to_string(),
        normalized_ritual: record.normalized().ritual().to_string(),
        normalized_fault_overlay: record
            .normalized()
            .fault_overlay()
            .map(|digest| digest.to_string()),
        normalized_run_metadata: record
            .normalized()
            .run_metadata()
            .map(|digest| digest.to_string()),
        normalization_schema: record.normalization_schema().to_string(),
        source_origin: record.source().map(|source| source.origin().to_string()),
        authorship,
        authority: record.authority().clone(),
        derivations,
    }
}

fn workflow_authorship(evidence: &AuthorshipEvidence) -> WorkflowAuthorship {
    WorkflowAuthorship {
        author: evidence.author().clone(),
        assurance: evidence.assurance(),
    }
}

fn workflow_bloodline(
    closure: &HistoryClosure,
    id: BloodlineId,
) -> Result<WorkflowBloodline, GiwriError> {
    let record = closure
        .bloodline(id)
        .ok_or_else(|| unknown("bloodline", id))?;
    Ok(workflow_bloodline_record(closure, record))
}

fn workflow_bloodline_record(closure: &HistoryClosure, record: &Bloodline) -> WorkflowBloodline {
    let id = record.id();
    let resolved = scion(closure, id);
    let frontier = advance_frontier(closure, id)
        .into_iter()
        .map(|advance| advance.to_string())
        .collect();
    let selection = match &resolved {
        Selection::Unselected => WorkflowSelection {
            state: "unselected".to_owned(),
            claimants: Vec::new(),
            frontier,
        },
        Selection::Scion(_) => WorkflowSelection {
            state: "scion".to_owned(),
            claimants: scion_claimants(closure, id)
                .into_iter()
                .map(|revision| revision.to_string())
                .collect(),
            frontier,
        },
        Selection::Rival(claimants) => WorkflowSelection {
            state: "rival".to_owned(),
            claimants: claimants.iter().map(ToString::to_string).collect(),
            frontier,
        },
    };
    let advances = closure
        .advances_of(id)
        .into_iter()
        .map(|advance| WorkflowAdvance {
            id: advance.id().to_string(),
            target: advance.target().to_string(),
            observed_frontier: advance
                .observed_frontier()
                .as_slice()
                .iter()
                .map(ToString::to_string)
                .collect(),
        })
        .collect();
    WorkflowBloodline {
        id: id.to_string(),
        grimoire: record.grimoire().to_string(),
        name: record.name().to_string(),
        authority: record.authority().clone(),
        selection,
        advances,
    }
}

fn workflow_derivation(record: &GrimoireDerivation) -> WorkflowDerivation {
    WorkflowDerivation {
        id: record.id().to_string(),
        source_revision: record.source_revision().to_string(),
        destination_root: record.destination_root().to_string(),
        authority: record.authority().clone(),
    }
}

fn render_grimoire(answer: &WhyGrimoire) -> String {
    let mut lines = vec![format!("Grimoire {}", answer.grimoire)];
    if let Some(label) = &answer.label {
        lines.push(format!("label: {label}"));
    }
    lines.push(format!(
        "root revision: {}",
        answer.root_revision.as_deref().unwrap_or("not held")
    ));
    lines.push(format!("{} RitualRevision records", answer.revisions.len()));
    for bloodline in &answer.bloodlines {
        lines.push(render_bloodline_line(bloodline));
    }
    lines.push("Ordering uses canonical identity order; not chronology.".to_owned());
    lines.join("\n")
}

fn render_revision(answer: &WhyRitualRevision) -> String {
    let revision = &answer.facts;
    let mut lines = vec![format!("RitualRevision {}", revision.id)];
    lines.push(format!("Grimoire: {}", revision.grimoire));
    lines.push(format!("ancestry: {}", revision.ancestry));
    lines.push(format!("placement: {}", revision.placement));
    lines.push(format!("document snapshot: {}", revision.document_snapshot));
    if let Some(origin) = &revision.source_origin {
        lines.push(format!("source origin: {origin}"));
    }
    if let Some(authorship) = &revision.authorship {
        lines.push(format!(
            "authorship: {} ({:?})",
            authorship.author.label().unwrap_or("unlabeled principal"),
            authorship.assurance
        ));
    }
    if !revision.derivations.is_empty() {
        lines.push(format!(
            "{} explicit Grimoire derivation(s)",
            revision.derivations.len()
        ));
    }
    lines.join("\n")
}

fn render_bloodline(answer: &WhyBloodline) -> String {
    let mut lines = vec![render_bloodline_line(&answer.bloodline)];
    lines.push(format!(
        "{} advance record(s)",
        answer.bloodline.advances.len()
    ));
    lines.push("Ordering uses canonical identity order; not chronology.".to_owned());
    lines.join("\n")
}

fn render_bloodline_line(bloodline: &WorkflowBloodline) -> String {
    match bloodline.selection.state.as_str() {
        "unselected" => format!(
            "Bloodline {} ({}) is unselected",
            bloodline.name, bloodline.id
        ),
        "scion" => format!(
            "Bloodline {} ({}) selects {}",
            bloodline.name,
            bloodline.id,
            bloodline.selection.claimants.join(", ")
        ),
        _ => format!(
            "Bloodline {} ({}) has rival Scion claimants: {}",
            bloodline.name,
            bloodline.id,
            bloodline.selection.claimants.join(", ")
        ),
    }
}
