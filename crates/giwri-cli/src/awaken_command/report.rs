//! Stable human and machine-readable awaken result reports.

use super::BoundaryProgress;
use crate::exec_error::ExecError;
use giwri_domain::ActivationId;
use giwri_engine::Traversal;
use giwri_grammar::{Disposition, Name};
use giwri_protocol::EventEnvelope;
use giwri_sandbox::SandboxKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;

/// One Activation's outcome, as reported to `--json`/`--events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwakenVisit {
    pub summon: String,
    pub disposition: String,
    pub attempted: bool,
    /// The live reason a known-never-launched attempt gave, rendered for the
    /// operator. An annotation, not a recorded fact: the durable `WakingResult`
    /// carries the registered detail code, and this carries the prose the
    /// engine still held when the attempt was decided — a refused sandbox
    /// specification, an unstartable image, an undeliverable secret — which
    /// would otherwise be invisible until someone re-derived it. Absent for
    /// every attempt whose payload actually ran.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub diagnostic: Option<String>,
    /// How many destination paths an engine-side boundary crossing brought
    /// into existence. Absent for every ordinary command Activation, which
    /// creates nothing outside its own private view — so a reader never has to
    /// tell "created nothing" from "is not a boundary crossing".
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub created: Option<usize>,
}

pub(super) fn disposition_keyword(disposition: Disposition) -> &'static str {
    match disposition {
        Disposition::Resolved => "resolved",
        Disposition::ExecutionFailed => "execution_failed",
        Disposition::ContractFailed => "contract_failed",
        Disposition::InputConflicted => "input_conflicted",
        Disposition::Abandoned => "abandoned",
        Disposition::Skipped => "skipped",
        Disposition::PublishAmbiguous => "publish_ambiguous",
    }
}

/// The `--json`/`--events`-terminal payload of an `awaken` invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwakenPayload {
    pub entries: Vec<String>,
    pub sandbox: String,
    pub visits: Vec<AwakenVisit>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub resume: Option<ResumeReport>,
}

/// The selected branch and child created by `resume`. `child` is absent only
/// when the branch had no resumable work, in which case no continuation is
/// admitted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeReport {
    pub parent: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub child: Option<String>,
    pub no_work: bool,
}

pub(super) fn payload(
    entries: &[String],
    sandbox: SandboxKind,
    traversal: &Traversal,
    diagnostics: &BTreeMap<Name, String>,
    boundaries: &BTreeMap<Name, BoundaryProgress>,
) -> AwakenPayload {
    AwakenPayload {
        entries: entries.to_vec(),
        sandbox: sandbox.keyword().to_owned(),
        visits: traversal
            .visits()
            .iter()
            .map(|visit| AwakenVisit {
                summon: visit.summon().as_str().to_owned(),
                disposition: disposition_keyword(visit.disposition()).to_owned(),
                attempted: visit.attempted(),
                diagnostic: diagnostics.get(visit.summon()).cloned(),
                created: boundaries
                    .get(visit.summon())
                    .map(|progress| progress.created),
            })
            .collect(),
        resume: None,
    }
}

/// Whether every attempted Activation resolved. A visit the AND-join itself
/// skipped is not a failure; a visit that was attempted and did not resolve
/// is.
pub(super) fn is_sound(payload: &AwakenPayload) -> bool {
    payload
        .visits
        .iter()
        .filter(|visit| visit.attempted)
        .all(|visit| visit.disposition == "resolved")
}

pub(super) fn summary_line(payload: &AwakenPayload) -> String {
    if let Some(resume) = &payload.resume {
        if resume.no_work {
            return format!("resume: no work remains in continuation {}", resume.parent);
        }
        let child = resume
            .child
            .as_deref()
            .expect("a resumed traversal admits exactly one child continuation");
        return format!(
            "resumed {} as {}; {}",
            resume.parent,
            child,
            summary_line_for_visits(payload)
        );
    }
    summary_line_for_visits(payload)
}

pub(super) fn summary_line_for_visits(payload: &AwakenPayload) -> String {
    let attempted = payload
        .visits
        .iter()
        .filter(|visit| visit.attempted)
        .count();
    let resolved = payload
        .visits
        .iter()
        .filter(|visit| visit.attempted && visit.disposition == "resolved")
        .count();
    if is_sound(payload) {
        format!("awakened: {resolved}/{attempted} summon(s) resolved")
    } else {
        let failing: Vec<String> = payload
            .visits
            .iter()
            .filter(|visit| visit.attempted && visit.disposition != "resolved")
            .map(|visit| {
                let mut rendered = match &visit.diagnostic {
                    Some(diagnostic) => {
                        format!("{} ({}: {diagnostic})", visit.summon, visit.disposition)
                    }
                    None => format!("{} ({})", visit.summon, visit.disposition),
                };
                // An ambiguous Publish is the one disposition whose meaning an
                // operator cannot act on without being told what it implies:
                // the destination moved, and nothing may replay it.
                if visit.disposition == disposition_keyword(Disposition::PublishAmbiguous) {
                    rendered.push_str(
                        " [the destination may have changed; no automatic replay — route \
                         diagnosis, Capture, notification, or review]",
                    );
                }
                rendered
            })
            .collect();
        format!(
            "awakened: {resolved}/{attempted} summon(s) resolved; not resolved: {}",
            failing.join(", ")
        )
    }
}

/// One authoritative fact this decider reports, before it becomes an
/// [`EventEnvelope`] line.
pub(super) struct EventFact {
    pub(super) kind: &'static str,
    pub(super) summon: String,
    pub(super) activation: ActivationId,
    pub(super) disposition: Disposition,
    /// The attempt this fact reports, absent when the Activation was
    /// terminalized before any Waking existed (an input conflict, or a skip).
    ///
    /// A conservative, additive anchor rather than a duplication of `why
    /// waking`'s whole rendering into every NDJSON line: the full Runtime
    /// realization, payload-secret status, and weak-enforcement warning for
    /// this attempt are one `giwri why waking <id>` call away.
    pub(super) waking: Option<giwri_domain::WakingId>,
    /// What a boundary Activation did at the mutable filesystem. Absent for
    /// every ordinary Waking terminal and every skip.
    pub(super) boundary: Option<BoundaryProgress>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct EventDetail {
    pub(super) summon: String,
    pub(super) activation: String,
    pub(super) disposition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) waking: Option<String>,
    /// How many destination paths a boundary Publish brought into existence.
    /// Absent for every fact that is not a boundary terminal, so the lines the
    /// stream already emitted are byte-identical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created: Option<usize>,
    /// Whether the destination may now differ from both its prior state and
    /// the complete intended state. Carried rather than derived, so a consumer
    /// never has to know which disposition keyword means that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ambiguous: Option<bool>,
}

/// Writes one event line, whose failure is the caller's to report: the
/// `--events` stream is a machine contract, and a consumer must be able to
/// distinguish a complete stream from one truncated by a broken pipe.
pub(super) fn write_event(out: &mut dyn Write, fact: &EventFact) -> Result<(), ExecError> {
    let detail = EventDetail {
        summon: fact.summon.clone(),
        activation: fact.activation.to_string(),
        disposition: disposition_keyword(fact.disposition).to_owned(),
        waking: fact.waking.map(|waking| waking.to_string()),
        created: fact.boundary.map(|progress| progress.created),
        ambiguous: fact.boundary.map(|progress| progress.ambiguous),
    };
    let envelope = EventEnvelope::new(fact.kind, detail);
    let rendered = serde_json::to_string(&envelope).expect("an event envelope always serializes");
    writeln!(out, "{rendered}").map_err(|error| {
        ExecError::new(
            "--events",
            crate::exec_error::ExecErrorKind::EventStream(error.to_string()),
        )
    })
}
