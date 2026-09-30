use super::{Recorded, RecordedQuestion, resolve_activation};
use crate::cli_error::GiwriError;
use crate::exec_error::{ExecError, ExecErrorKind};
use crate::publish_transition::PublishTransition;
use giwri_domain::{ActivationId, AuthorityContext, InvocationCause};
use giwri_domain::{assurance_keyword, principal_kind_keyword, selection_source_keyword};
use giwri_engine::{BoundaryFailure, TerminalDisposition};
use serde::{Deserialize, Serialize};

/// The provenance envelope one boundary crossing recorded, as this surface
/// states it: whose authority was exercised, what caused the operation, and
/// which execution environment physically performed it. The three stay
/// separate here exactly as they do in the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyAuthority {
    /// The run the boundary Activation belonged to.
    pub continuation: String,
    /// The kind of actor whose authority was exercised.
    pub principal: String,
    /// How the recorded principal was established.
    pub selection_source: String,
    /// The strength of the evidence behind it.
    pub assurance: String,
    /// The execution environment that performed the crossing, absent for an
    /// operation no engine executed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executor: Option<String>,
}

/// The answer to `why boundary <activation-id>`: what one engine-side
/// filesystem crossing did, and what it left behind.
///
/// No Waking appears anywhere in it, because none exists: a boundary
/// Activation is executed by the engine itself. What takes a Waking's place is
/// the recorded crossing — a `CaptureRecord` for an observation, a
/// `PublishAttempt` for an application — and its own cause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyBoundary {
    pub activation: String,
    /// Which direction the boundary was crossed in: `capture` or `publish`.
    pub kind: String,
    /// The record that says so.
    pub record: String,
    /// The frontier row's stable keyword.
    pub state: String,
    /// The recorded outcome's own keyword, as the crossing's family spells it.
    pub outcome: String,
    /// Where the crossing touched the mutable filesystem.
    pub location: String,
    /// The immutable value the crossing produced or applied.
    pub value: String,
    /// What the crossing did to the destination: what it created, replaced,
    /// removed, could not settle, left standing under a staging name, and what
    /// it preserved or merged on the way.
    ///
    /// The same conversion `giwri publish` reports its own outcome through, so
    /// the explanation an operator reaches for long afterwards says exactly
    /// what the publication said at the time. Omitted when the crossing states
    /// none of it — an observation, or a failure that touched nothing.
    #[serde(default, skip_serializing_if = "PublishTransition::is_silent")]
    pub transition: PublishTransition,
    /// Whether the destination may now differ from both its prior state and
    /// the complete intended state.
    pub ambiguous: bool,
    /// What an operator may do about an ambiguous destination. Present only
    /// when the crossing was ambiguous, because there is nothing to guide
    /// otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guidance: Option<String>,
    pub authority: WhyAuthority,
    /// The engine's own account of the crossing.
    pub statement: String,
}

/// What an operator may do about a destination GIWRI could not establish.
///
/// `docs/boundary-summon-semantics.md` §6: there is no automatic replay and no
/// automatic cleanup, and a second Publish must never be triggered from
/// `publish_ambiguous` as a retry shortcut. Control policy may route
/// diagnosis, Capture, notification, or human review — and the graph layer
/// refuses to author a Publish successor at all.
pub(super) const AMBIGUITY_GUIDANCE: &str = "the destination may differ from both its prior state and the \
                                  complete intended state; there is no automatic replay and no \
                                  automatic cleanup — route diagnosis, a Capture of the \
                                  destination, notification, or human review, never a second \
                                  Publish";

/// The Activation one boundary-caused record names, when a boundary
/// Activation caused it at all.
pub(super) fn boundary_cause(authority: &AuthorityContext) -> Option<(String, ActivationId)> {
    match authority.invocation() {
        InvocationCause::Boundary {
            continuation,
            activation,
        } => Some((continuation.to_string(), *activation)),
        InvocationCause::Direct { .. }
        | InvocationCause::InstanceAdmission { .. }
        | InvocationCause::Workflow { .. } => None,
    }
}

/// The provenance envelope of one boundary crossing, rendered.
fn why_authority(continuation: String, authority: &AuthorityContext) -> WhyAuthority {
    let used = authority.principal();
    WhyAuthority {
        continuation,
        principal: principal_kind_keyword(used.principal().kind()).to_owned(),
        selection_source: selection_source_keyword(used.selection_source()).to_owned(),
        assurance: assurance_keyword(used.assurance()).to_owned(),
        executor: authority.executor().map(|executor| executor.to_string()),
    }
}

/// Answers `why boundary <activation-id>`: what one engine-side filesystem
/// crossing did at the mutable filesystem, and what it left behind.
///
/// The association is read out of the crossing's own recorded cause. No second
/// record family names it, and none needs to: the cause *is* where a boundary
/// Activation says which operation it performed.
///
/// # Errors
///
/// Returns [`GiwriError`] when the identity is unreadable, names no recorded
/// Activation, names a recorded fact of another family, or names an Activation
/// that crossed no filesystem boundary.
pub fn explain_boundary(recorded: &Recorded, value: &str) -> Result<WhyBoundary, GiwriError> {
    let id = resolve_activation(recorded, RecordedQuestion::Boundary.location(), value)?;
    let state = recorded.frontier.of(id);

    if let Some((continuation, observation)) = recorded.captures.iter().find_map(|record| {
        boundary_cause(record.authority())
            .filter(|(_, named)| *named == id)
            .map(|(continuation, _)| (continuation, record))
    }) {
        return Ok(WhyBoundary {
            activation: id.to_string(),
            kind: "capture".to_owned(),
            record: observation.id().to_string(),
            state: state.keyword().to_owned(),
            outcome: "observed".to_owned(),
            location: observation.source().root().display().to_string(),
            value: observation.tree().to_string(),
            transition: PublishTransition::default(),
            ambiguous: false,
            guidance: None,
            authority: why_authority(continuation, observation.authority()),
            statement: format!(
                "the Activation observed {} and preserved it as {}",
                observation.source().root().display(),
                observation.tree()
            ),
        });
    }

    if let Some((continuation, attempt)) = recorded.attempts.iter().find_map(|attempt| {
        boundary_cause(attempt.authority())
            .filter(|(_, named)| *named == id)
            .map(|(continuation, _)| (continuation, attempt))
    }) {
        let ambiguous = giwri_engine::safe_publish_disposition(attempt.outcome())
            == giwri_grammar::Disposition::PublishAmbiguous;
        return Ok(WhyBoundary {
            activation: id.to_string(),
            kind: "publish".to_owned(),
            record: attempt.id().to_string(),
            state: state.keyword().to_owned(),
            outcome: attempt.outcome().keyword().to_owned(),
            location: attempt.destination().root().display().to_string(),
            value: attempt.source().to_string(),
            transition: PublishTransition::of(attempt),
            ambiguous,
            guidance: ambiguous.then(|| AMBIGUITY_GUIDANCE.to_owned()),
            authority: why_authority(continuation, attempt.authority()),
            statement: format!(
                "the Activation published {} to {} in {} mode: {}",
                attempt.source(),
                attempt.destination().root().display(),
                attempt.mode(),
                attempt.outcome()
            ),
        });
    }

    if let Some(answer) = terminal_only_boundary_failure(recorded, id, state.keyword()) {
        return Ok(answer);
    }

    Err(GiwriError::from(ExecError::new(
        RecordedQuestion::Boundary.location(),
        ExecErrorKind::ActivationNotBoundary {
            activation: id.to_string(),
            state: state.keyword(),
        },
    )))
}

/// Whether a terminal disposition is one the boundary dispatcher mints
/// without a Waking — the only dispositions a terminal-only boundary answer
/// may claim.
pub(super) const fn boundary_failure_disposition(disposition: giwri_grammar::Disposition) -> bool {
    matches!(
        disposition,
        giwri_grammar::Disposition::ExecutionFailed | giwri_grammar::Disposition::PublishAmbiguous
    )
}

/// The explanation a Waking-free failed boundary crossing can still prove.
///
/// A failed Capture records no `CaptureRecord`, and a Publish that cannot
/// reach an outcome records no `PublishAttempt`. Those dispositions are
/// minted without a Waking only by the boundary dispatcher.
///
/// The dispatcher now records a `BoundaryFailure` beside the disposition, so
/// the crossing, where it was aimed, what refused it, what it had established,
/// and whose authority it ran under all survive the process that knew them —
/// and this answer states them. A history recorded before that family existed
/// has only the disposition, and gets the minimal answer below rather than a
/// confident one: an old history must still answer honestly.
fn terminal_only_boundary_failure(
    recorded: &Recorded,
    activation: ActivationId,
    state: &str,
) -> Option<WhyBoundary> {
    if !recorded.attempts_at(activation).is_empty() {
        return None;
    }
    let terminal = recorded.terminals.iter().find(|terminal| {
        terminal.activation() == activation && boundary_failure_disposition(terminal.disposition())
    })?;
    let disposition = terminal.disposition().key();
    if let Some((continuation, detail)) = recorded.boundary_failures.iter().find_map(|failure| {
        boundary_cause(failure.authority())
            .filter(|(_, named)| *named == activation)
            .map(|(continuation, _)| (continuation, failure))
    }) {
        return Some(recorded_boundary_failure(
            continuation,
            detail,
            terminal,
            state,
        ));
    }
    let ambiguous = terminal.disposition() == giwri_grammar::Disposition::PublishAmbiguous;
    Some(WhyBoundary {
        activation: activation.to_string(),
        kind: "boundary".to_owned(),
        record: terminal.id().to_string(),
        state: state.to_owned(),
        outcome: disposition.to_owned(),
        location: "not recorded".to_owned(),
        value: "not recorded".to_owned(),
        transition: PublishTransition::default(),
        ambiguous,
        guidance: ambiguous.then(|| AMBIGUITY_GUIDANCE.to_owned()),
        authority: WhyAuthority {
            continuation: "not recorded".to_owned(),
            principal: "not recorded".to_owned(),
            selection_source: "not recorded".to_owned(),
            assurance: "not recorded".to_owned(),
            executor: None,
        },
        statement: format!(
            "failed boundary capture/publish Activation; disposition {disposition}; durable failure detail is not recorded"
        ),
    })
}

/// The answer a recorded `BoundaryFailure` proves, stated in full.
///
/// The disposition still comes from the terminal, because the terminal is the
/// fact that governs the frontier; everything else comes from the detail. The
/// crossing is named singularly — `capture` or `publish` — so the answer reads
/// like every other boundary answer rather than like a category.
fn recorded_boundary_failure(
    continuation: String,
    detail: &BoundaryFailure,
    terminal: &TerminalDisposition,
    state: &str,
) -> WhyBoundary {
    let ambiguous = terminal.disposition() == giwri_grammar::Disposition::PublishAmbiguous;
    WhyBoundary {
        activation: detail.activation().to_string(),
        kind: detail.crossing().keyword().to_owned(),
        record: detail.id().to_string(),
        state: state.to_owned(),
        outcome: terminal.disposition().key().to_owned(),
        location: detail.location().to_owned(),
        // A crossing that did not resolve produced no immutable value, and a
        // value member that named one would be the answer inventing a fact.
        value: "none".to_owned(),
        transition: PublishTransition {
            created: detail
                .established()
                .iter()
                .map(|path| path.display().to_string())
                .collect(),
            ..PublishTransition::default()
        },
        ambiguous,
        guidance: ambiguous.then(|| AMBIGUITY_GUIDANCE.to_owned()),
        authority: why_authority(continuation, detail.authority()),
        statement: format!(
            "the boundary {} of {} did not complete: {}",
            detail.crossing(),
            detail.location(),
            detail.refusal()
        ),
    }
}

/// Renders one boundary crossing for a person.
#[must_use]
pub fn render_boundary(answer: &WhyBoundary) -> String {
    if answer.kind == "boundary" {
        return [
            format!("activation {}: {}", answer.activation, answer.statement),
            format!(
                "  boundary {} recorded as {}, frontier state '{}'",
                answer.outcome, answer.record, answer.state
            ),
            "  no Waking: the engine performed this crossing itself".to_owned(),
        ]
        .join("\n");
    }
    let mut lines = vec![
        format!("activation {}: {}", answer.activation, answer.statement),
        format!(
            "  {} {} recorded as {}, frontier state '{}'",
            answer.kind, answer.outcome, answer.record, answer.state
        ),
        format!("  at {}", answer.location),
        "  no Waking: the engine performed this crossing itself".to_owned(),
    ];
    // Every fact the record carries about the transition, in the vocabulary the
    // publication itself used. A destructive crossing is exactly the one an
    // operator asks about, and an answer naming only what was created would
    // leave out the whole of what they came to find out.
    for (what, paths) in [
        ("created", &answer.transition.created),
        ("replaced", &answer.transition.replaced),
        ("removed", &answer.transition.removed),
        ("left as residue", &answer.transition.residue),
        ("could not settle", &answer.transition.conflicts),
        (
            "displaced and still standing aside",
            &answer.transition.displaced,
        ),
        (
            "could not be established beyond the first disagreement",
            &answer.transition.unresolved,
        ),
    ] {
        if paths.is_empty() {
            continue;
        }
        lines.push(format!("  {what} {} path(s):", paths.len()));
        for path in paths {
            lines.push(format!("    {path}"));
        }
    }
    if let Some(tree) = &answer.transition.preserved_pre_state {
        lines.push(format!(
            "  the prior destination state is preserved as {tree}"
        ));
    }
    if let Some(tree) = &answer.transition.merged_result {
        lines.push(format!("  the three-way resolution produced {tree}"));
    }
    lines.push(format!(
        "  caused by the boundary Activation of continuation {}, under a {} principal ({}, {})",
        answer.authority.continuation,
        answer.authority.principal,
        answer.authority.selection_source,
        answer.authority.assurance
    ));
    match &answer.authority.executor {
        Some(executor) => lines.push(format!("  performed by executor {executor}")),
        None => lines.push("  no executor was recorded for it".to_owned()),
    }
    if let Some(guidance) = &answer.guidance {
        lines.push(format!("  ambiguous: {guidance}"));
    }
    lines.join("\n")
}
