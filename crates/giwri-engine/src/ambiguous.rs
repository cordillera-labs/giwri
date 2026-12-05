//! The one recorded state `ambiguous_retry` governs, and what it decides.
//!
//! `docs/effect-ambiguity-and-retry-semantics.md` §1 makes the state narrow
//! enough to name in two lines:
//!
//! ```text
//! Waking exists
//! WakingResult absent
//! ```
//!
//! > **Known Waking outcomes use ordinary retry policy. Missing Waking outcomes
//! > use `ambiguous_retry`.**
//!
//! Everything here follows from that one boundary. A recorded terminal outcome
//! — a timeout, a non-zero exit, a refused launch, an unsatisfied contract — is
//! *known*, and ordinary retry policy governs it (AR-INV-04); this module is
//! never consulted. Only the absence of a `WakingResult` reaches it.
//!
//! # The policy is read, never recomputed
//!
//! The effective policy is the one **recorded on the Waking**. S13 derives it
//! once, through [`giwri_grammar::ConsumerSummon::effective_ambiguous_retry`] — the
//! single place AR-INV-05 and AR-INV-06 live — and writes it into the record
//! that authorized the attempt. Recovery reads that member back and obeys it.
//!
//! Recomputing it from the definition at restart would be a different rule with
//! the same name: an author who edits `ambiguous_retry` after a crash would be
//! rewriting the policy an already-authorized attempt ran under, and an
//! `unsafe` attempt could be replayed automatically by an edit alone. The
//! recorded value is history; the declaration is only the input that produced
//! it.
//!
//! # What each answer permits, and what it records
//!
//! `safe` (AR-01, AR-03): the incomplete attempt is fenced and another Waking
//! of the still-unresolved Activation may be created "under the ordinary
//! recovery/retry limits". Fencing is recorded rather than assumed: the
//! successor Waking carries [`AttemptCoordinates`] naming the fenced attempt as
//! its `previous_waking`, which is the retry coordinate
//! `docs/control-execution-semantics.md` already requires a Waking to carry.
//! That recorded chain is what §2 asks for — "which Waking became ambiguous and
//! which effective `ambiguous_retry` policy prevented or permitted automatic
//! replay" — with the fenced attempt's own recorded policy naming the second
//! half. Nothing is invented to say it: no synthesized outcome, no fabricated
//! observation of a process nobody watched.
//!
//! `unsafe` (AR-02, AR-04): automatic replay is blocked. The Activation stays
//! **unresolved** — not abandoned, not failed — pending explicit reconciliation,
//! and [`ReplayDecision`] states why in prose an operator can act on. Recovery
//! records nothing at all here, because there is nothing new that is true.
//!
//! # What is never done
//!
//! AR-06 is a prohibition on this module specifically:
//!
//! > recovery does not synthesize `execution_failed`, `timeout`, or another
//! > terminal result merely to make ordinary retry policy applicable.
//!
//! There is no constructor here that produces a [`crate::WakingResult`], a
//! [`crate::TerminalDisposition`], or any other terminal fact, which is why the
//! prohibition holds structurally rather than by review.
//!
//! > **Unknown is not failed. Safe to replay is not exactly once.**

use crate::activation::AttemptCoordinates;
use crate::exec_records::Waking;
use giwri_domain::{ActivationId, ExecutionContinuationId, WakingId};
use giwri_grammar::AmbiguousRetry;
use std::fmt;

/// One recorded Waking that never reported.
///
/// Constructed only from a recorded [`Waking`], because every field it carries
/// is a fact that Waking already states. There is no constructor taking a
/// policy directly: one would be an invitation to supply a recomputed value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmbiguousWaking {
    waking: WakingId,
    activation: ActivationId,
    continuation: ExecutionContinuationId,
    policy: AmbiguousRetry,
    coordinates: AttemptCoordinates,
}

impl AmbiguousWaking {
    /// The ambiguity of `waking`, whose `WakingResult` never became
    /// authoritative.
    #[must_use]
    pub fn of_record(waking: &Waking) -> Self {
        Self {
            waking: waking.waking(),
            activation: waking.activation(),
            continuation: waking.continuation(),
            policy: waking.ambiguous_retry(),
            coordinates: waking.coordinates(),
        }
    }

    /// The attempt that may have executed.
    #[must_use]
    pub const fn waking(&self) -> WakingId {
        self.waking
    }

    /// The Activation it attempted, which is still unresolved.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// The continuation that authorized it.
    #[must_use]
    pub const fn continuation(&self) -> ExecutionContinuationId {
        self.continuation
    }

    /// The effective policy recorded on the Waking itself.
    #[must_use]
    pub const fn policy(&self) -> AmbiguousRetry {
        self.policy
    }

    /// Where the attempt sat among the attempts at its Activation.
    #[must_use]
    pub const fn coordinates(&self) -> AttemptCoordinates {
        self.coordinates
    }
}

/// Whether the recorded policy permits another Waking of the unresolved
/// Activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayPermission {
    /// `safe`. The ambiguous attempt is fenced, and a successor Waking may be
    /// created at these coordinates. Recording that successor is what makes the
    /// fencing durable: it names the fenced attempt as the one it follows.
    Fenced(AttemptCoordinates),
    /// `unsafe`. Automatic replay is blocked and the Activation stays
    /// unresolved. GIWRI has not decided that an effect occurred (AR-INV-08);
    /// it has recorded that it cannot decide that one did not.
    Blocked,
}

impl ReplayPermission {
    /// Whether automatic replay is permitted.
    #[must_use]
    pub const fn replays(self) -> bool {
        matches!(self, Self::Fenced(_))
    }
}

/// What the effective policy decided about one ambiguous attempt, and the
/// provenance of that decision.
///
/// Both halves are kept because §2 requires both: the attempt that became
/// ambiguous, and the policy that permitted or refused replay. A caller that
/// only wanted the answer would still be recording an explanation it could not
/// reconstruct later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayDecision {
    ambiguous: AmbiguousWaking,
    permission: ReplayPermission,
}

impl ReplayDecision {
    /// The decision the policy recorded on `ambiguous` reaches.
    #[must_use]
    pub fn of(ambiguous: AmbiguousWaking) -> Self {
        let permission = match ambiguous.policy() {
            // A successor must carry a strictly greater ordinal than the
            // fenced attempt; at u32::MAX there is none, so the ordinal is
            // exhausted and automatic replay stops rather than reusing it.
            AmbiguousRetry::Safe => match ambiguous.coordinates().ordinal().checked_add(1) {
                Some(next) => {
                    ReplayPermission::Fenced(AttemptCoordinates::after(next, ambiguous.waking()))
                }
                None => ReplayPermission::Blocked,
            },
            AmbiguousRetry::Unsafe => ReplayPermission::Blocked,
        };
        Self {
            ambiguous,
            permission,
        }
    }

    /// The attempt that became ambiguous.
    #[must_use]
    pub const fn ambiguous(&self) -> &AmbiguousWaking {
        &self.ambiguous
    }

    /// The effective policy that decided this, as the Waking recorded it.
    #[must_use]
    pub const fn policy(&self) -> AmbiguousRetry {
        self.ambiguous.policy
    }

    /// What the policy permits.
    #[must_use]
    pub const fn permission(&self) -> ReplayPermission {
        self.permission
    }

    /// The coordinates a successor Waking must carry, when one is permitted.
    ///
    /// They name the fenced attempt, so recording the successor is what makes
    /// the fencing a durable fact rather than an engine intention.
    #[must_use]
    pub const fn fencing(&self) -> Option<AttemptCoordinates> {
        match self.permission {
            ReplayPermission::Fenced(coordinates) => Some(coordinates),
            ReplayPermission::Blocked => None,
        }
    }

    /// Whether automatic replay is permitted.
    #[must_use]
    pub const fn replays(&self) -> bool {
        self.permission.replays()
    }
}

impl fmt::Display for ReplayDecision {
    /// The operator-facing diagnostic, which states the attempt, the policy,
    /// and what follows from it. Identities are spelled typed
    /// (`waking:<uuid>`, `activation:<uuid>`), so each pastes into `why`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let consequence = match self.permission {
            ReplayPermission::Fenced(coordinates) => format!(
                "attempt {} is fenced and attempt {} may follow it",
                self.ambiguous.coordinates.ordinal(),
                coordinates.ordinal()
            ),
            ReplayPermission::Blocked => "automatic replay is blocked and the Activation stays \
                 unresolved pending explicit reconciliation"
                .to_owned(),
        };
        write!(
            f,
            "{} of {} recorded no result and may have executed; ambiguous_retry is {}: \
             {consequence}",
            self.ambiguous.waking.typed(),
            self.ambiguous.activation.typed(),
            self.policy().keyword()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activation::{ActivationPlan, ReuseOutcome};
    use crate::exec_records::EnvelopeSummary;
    use crate::resource_ceilings::EffectiveResourceCeilings;
    use crate::runtime_fixture::any_obtained_runtime;
    use crate::view_assembly::{BoundScope, ViewSpec};
    use giwri_domain::{
        ActivationId, ClockQuality, ExecutorInstanceId, ObservationTimestamp, RecordId, RecordKind,
    };
    use giwri_grammar::{
        BindingKind, ConsumerRitualDocument, ConsumerSummon, Name, RuntimeDefinition, ViewPath,
    };
    use giwri_ritual::ValidatedConsumerRitual;
    use giwri_sandbox::{NetworkAuthority, SandboxKind};
    use std::time::Duration;

    fn name(value: &str) -> Name {
        Name::new(value).expect("a canonical name")
    }

    /// A real Summon, parsed from a real document, so the effective policy is
    /// derived by the one place that derives it rather than chosen here.
    fn fixture(body: &str) -> ValidatedConsumerRitual {
        let document = format!(
            "giwri_schema = \"{giwri_schema_version}\"\n\n[ritual]\nruntime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\n\
             [ritual.summon.build]\ncommand = [\"make\"]\n{body}",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        );
        let ritual = ConsumerRitualDocument::parse(&document)
            .expect("the document parses")
            .into_plain()
            .unwrap();
        ValidatedConsumerRitual::validate(ritual).expect("the fixture is a valid graph")
    }

    /// The Summon this fixture declares.
    fn summon(body: &str) -> ConsumerSummon {
        fixture(body).ritual().summons[&name("build")].clone()
    }

    /// The Runtime that Summon selects, resolved by the same graph rule
    /// execution uses rather than by a second copy of it.
    fn runtime_of(body: &str) -> RuntimeDefinition {
        fixture(body)
            .runtime(&name("build"))
            .expect("every declared Summon resolves to one Runtime")
            .clone()
    }

    /// A Waking authorized for `body`'s Summon, at `coordinates`.
    fn authorized(body: &str, coordinates: AttemptCoordinates) -> Waking {
        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon(body),
            &runtime_of(body),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(
                BindingKind::Create,
                ViewPath::new("/dist").expect("an absolute view path"),
            )]),
        )
        .at(coordinates);
        Waking::new(
            plan.mint_record(RecordKind::Waking),
            plan.mint_waking(),
            &plan,
            ReuseOutcome::Miss,
            None,
            &any_obtained_runtime(),
            EnvelopeSummary::new(
                Vec::new(),
                NetworkAuthority::Denied,
                EffectiveResourceCeilings::sandboxed(Duration::ZERO),
            ),
            SandboxKind::Unsandboxed,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        )
    }

    /// AR-01. `safe` fences the incomplete attempt and authorizes a successor
    /// that names it, which is the recorded fact the fencing is.
    #[test]
    fn safe_fences_the_ambiguous_attempt_and_names_it_from_the_successor() {
        let waking = authorized("", AttemptCoordinates::first());
        assert_eq!(
            waking.ambiguous_retry(),
            AmbiguousRetry::Safe,
            "a Summon with no external-effect authority defaults to safe"
        );

        let ambiguous = AmbiguousWaking::of_record(&waking);
        assert_eq!(ambiguous.waking(), waking.waking());
        assert_eq!(ambiguous.activation(), waking.activation());
        assert_eq!(ambiguous.continuation(), waking.continuation());
        assert_eq!(ambiguous.policy(), AmbiguousRetry::Safe);
        assert_eq!(ambiguous.coordinates(), AttemptCoordinates::first());
        assert_eq!(ambiguous.clone(), ambiguous);
        assert!(format!("{ambiguous:?}").contains("AmbiguousWaking"));

        let decision = ReplayDecision::of(ambiguous);
        assert!(decision.replays());
        assert_eq!(decision.policy(), AmbiguousRetry::Safe);
        assert_eq!(
            decision.fencing(),
            Some(AttemptCoordinates::after(1, waking.waking())),
            "the successor follows the fenced attempt, at the next ordinal"
        );
        assert_eq!(
            decision.permission(),
            ReplayPermission::Fenced(AttemptCoordinates::after(1, waking.waking()))
        );
        assert_eq!(decision.ambiguous().waking(), waking.waking());
        assert!(decision.permission().replays());

        let rendered = decision.to_string();
        assert!(rendered.contains(&waking.waking().to_string()));
        assert!(rendered.contains("ambiguous_retry is safe"));
        assert!(rendered.contains("attempt 0 is fenced and attempt 1 may follow it"));
        assert_eq!(decision.clone(), decision);
        assert!(format!("{decision:?}").contains("ReplayDecision"));
    }

    /// AR-02 and AR-04. `unsafe` blocks automatic replay, records nothing, and
    /// leaves the Activation unresolved with a diagnostic that says so.
    #[test]
    fn unsafe_blocks_automatic_replay_and_says_why() {
        for body in [
            // AR-02: declared network authority and no explicit policy.
            "runtime = \"net\"\n",
            // AR-04: no external effects at all, and an explicit declaration
            // that wins over the mechanical default anyway.
            "ambiguous_retry = \"unsafe\"\n",
        ] {
            let waking = authorized(body, AttemptCoordinates::first());
            assert_eq!(waking.ambiguous_retry(), AmbiguousRetry::Unsafe);

            let decision = ReplayDecision::of(AmbiguousWaking::of_record(&waking));
            assert!(!decision.replays());
            assert!(!decision.permission().replays());
            assert_eq!(decision.permission(), ReplayPermission::Blocked);
            assert_eq!(
                decision.fencing(),
                None,
                "nothing is fenced, because nothing may follow it automatically"
            );

            let rendered = decision.to_string();
            assert!(rendered.contains("ambiguous_retry is unsafe"));
            assert!(rendered.contains("automatic replay is blocked"));
            assert!(rendered.contains("stays unresolved pending explicit reconciliation"));
        }
    }

    /// AR-03. An explicit `safe` on an effectful Summon overrides the
    /// conservative default, and the decision carries the policy that
    /// authorized the replay rather than the one the default would have chosen.
    #[test]
    fn an_explicit_declaration_is_what_the_decision_carries() {
        let waking = authorized(
            "runtime = \"net\"\nambiguous_retry = \"safe\"\n",
            AttemptCoordinates::first(),
        );
        let decision = ReplayDecision::of(AmbiguousWaking::of_record(&waking));
        assert!(
            decision.replays(),
            "the author's declaration wins over the mechanical default"
        );
        assert!(decision.to_string().contains("ambiguous_retry is safe"));
    }

    /// The successor ordinal follows the ordinal the ambiguous attempt
    /// recorded, and one that cannot be advanced stops rather than wrapping
    /// back to an earlier attempt.
    #[test]
    fn the_successor_follows_the_recorded_attempt_ordinal() {
        let earlier = authorized("", AttemptCoordinates::first());
        let retried = authorized("", AttemptCoordinates::after(4, earlier.waking()));
        let decision = ReplayDecision::of(AmbiguousWaking::of_record(&retried));
        assert_eq!(decision.fencing().map(AttemptCoordinates::ordinal), Some(5));
        assert!(decision.to_string().contains("attempt 4 is fenced"));

        let exhausted = authorized("", AttemptCoordinates::after(u32::MAX, earlier.waking()));
        let stopped = ReplayDecision::of(AmbiguousWaking::of_record(&exhausted));
        assert!(
            !stopped.replays(),
            "an ordinal that cannot advance exhausts automatic replay rather than reusing it"
        );
        assert_eq!(
            stopped.fencing(),
            None,
            "no successor is authorized once the ordinal cannot advance"
        );
        assert_eq!(stopped.permission(), ReplayPermission::Blocked);
        assert!(
            stopped.to_string().contains("automatic replay is blocked"),
            "the diagnostic explains the stop"
        );
    }
}
