//! Named, switchable interpretation choices.
//!
//! Every place where the plan is ambiguous or where a finding contrasts an
//! older rule with a newer one is a field here.
//!
//! - `Config::default()` is the literal reading of revision 4 (phase 0.2a).
//! - `Config::rev3()` is the revision-3 reading the first spike run modelled,
//!   so each of F1–F11 can still be exhibited.
//! - Refinements for the revision-4 findings (N1–N5 in FINDINGS.md) are named
//!   non-default settings.

/// §5.4: how requirements outside the consumer's context are resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HistoryRule {
    /// Revision 3 rules 1–6: scoped to the nearest common enclosing visit.
    Rev3Scoped,
    /// Revision 2 (finding M2): walk the anchor history without a scope bound
    /// and take the latest matching fact.
    Rev2Unscoped,
}

/// §5.4 rule 3: "the visit of `L_P` through which the anchor history leaves `L_P`".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LeaveDirection {
    /// Forward (execution-time) exit: the `L_P` visit whose fact is consumed by
    /// a fact outside `L_P` (or by the consumer). The intended reading.
    ForwardExit,
    /// Walk direction: the `L_P` visit where the backward walk leaves `L_P`
    /// (into the lead-in). A literal reading of "the walk leaves".
    WalkExit,
}

/// §4.4/§5.3: what the decision point of an `again` alternative is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecisionPointRule {
    /// Revision 3: the frontier of the alternative's atoms only.
    AtomsFrontier,
    /// Revision 2 (finding Mo1): the frontier of the whole alternative,
    /// including the `previous` sources.
    FullFrontier,
}

/// §6 leaf classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LeafRule {
    /// Revisions 3 and 4: `blocked` is "impossible only because a
    /// co-requirement is final-absent", so a gate-stranded lead-in is
    /// `success` (F9).
    Blocked,
    /// Revision 3's enumerated example (F9): every resolved lead-in of a loop
    /// whose visit 1 never came is `blocked`, even when a gate said no.
    Rev3LeadInExample,
    /// Revision 2 (finding M3): no `blocked`; a stranded sibling is `success`.
    Rev2NoBlocked,
}

/// §6: "an `AdmissionDecision` in its own scope or any enclosing scope".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClaimScope {
    /// Literal: the deciding scope must be the fact's own scope or enclose it.
    OwnOrEnclosing,
    /// Any decision claims what it anchors on or consumes.
    Any,
}

/// §5.5: the `scope path` of a loop entry's `AdmissionDecision`. Unspecified.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryDecisionScope {
    /// The parent visit (the scope in which the `LoopVisit` is minted).
    Parent,
    /// The new visit itself (the scope of the entry's Activation).
    NewVisit,
}

/// §4.7/§4.8: what a cohort result body contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GroupBody {
    /// Revision 3: `{ outcome, n }` only.
    OrderFree,
    /// Revision 2 (finding Mo2a): the body also lists stop triggers and
    /// cancelled members.
    WithTriggers,
}

/// §4.4 rule 1 / `previous` / `again` atoms: "P's fact in visit n−1" when `P`
/// is nested in an inner loop of the entry's loop. Unspecified.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NestedVisitLookup {
    /// Literal: any fact of `P` inside visit n−1; more than one is ambiguous.
    Literal,
    /// Refinement: descend through the inner loops by their exit (rule 3 inside
    /// visit n−1).
    ViaExitHistory,
}

/// §4.4 back-edge inputs: when they must be decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackEdgeDecided {
    /// §4.4 literal: "by the decision point of visit n−1".
    DecisionPoint,
    /// §4.1: at visit n's anchor (decision point plus `previous`).
    Anchor,
}

/// §7.1: what the checker enumerates for exclusivity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CheckerMode {
    /// Revision 3: reachable abstract states.
    Reachable,
    /// Revision 2 (finding M4): the joint outcome space of the atoms' producers.
    JointSpace,
}

/// §4.8 final records of fail-fast members (F6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemberFinal {
    /// Revision 4: one final record per member. The runner writes it, or the
    /// coordinator writes `cancelled` for a member that never launched; no
    /// Waking launches after `GroupStop`, and nothing overrides the record.
    /// At the fact level a launched-then-cancelled and a never-launched member
    /// are the same `cancelled` record (only provenance differs), so the model
    /// keeps one cancel event.
    OneFinalRecord,
    /// Revision 3 merge precedence: a member that was running when cancelled
    /// may later have its own settlement merged in, and it stands.
    MergePrecedence,
}

/// §4.8 "Restrictions": what resume does with a fail-fast member Activation
/// that has no result (finding N2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Recovery {
    /// "Resume consults `GroupStop` before replaying any member": recovery
    /// writes `cancelled` only for a member of a group occurrence that already
    /// has a `GroupStop`. Fact-identical to an ordinary cancel, so it adds no
    /// event. The default, because it is the reading under which revision 4's
    /// determinism claim holds.
    AfterStopOnly,
    /// The other reading of the same paragraph: "A member Activation with no
    /// Waking gets the final record `cancelled`. So does a launched Waking
    /// with no result", with no condition on a `GroupStop`. Modelled as a
    /// crash-and-resume event that may cancel any pending fail-fast member.
    Unconditional,
}

/// §4.3/§5.2/§5.5: what "at most once" is counted over, and the §4.4 work
/// ceiling (F2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AdmissionIdentity {
    /// Revision 4: at most once per scope and attachment; the ceiling
    /// multiplies a side branch by the loops it exits.
    Attachment,
    /// Revision 3: at most once per scope; the ceiling is the enclosing loops.
    Scope,
}

/// §5.2 "an admission's attachment is the deepest visit path among its anchor
/// facts" (finding N1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttachmentRule {
    /// Literal revision 4: a fact's visit path is its scope, and a side branch
    /// is a non-member whose frontier exits a loop. A consumer of a side
    /// branch therefore attaches to the side branch's scope, not its visit.
    AnchorScopes,
    /// Refinement: an anchor contributes its own attachment, and a consumer
    /// whose frontier holds a side-branch fact is itself a side branch.
    Inherited,
}

/// §5.4 rule 5's single-attachment check (F3c, finding N3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SingleAttachment {
    /// Revision 3: no such check.
    Off,
    /// Literal revision 4: two frontier facts that exit one loop must both
    /// descend from ONE once-per-parent-visit fact of it.
    OneFact,
    /// Refinement: each must descend from SOME once-per-parent-visit fact of
    /// it. Every such fact lies in the loop's exiting visit, so that suffices.
    AnyOnceFact,
}

/// §4.4 continuation-only conjunct (F10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CoConjunct {
    /// Revision 4: "a continuation follows": some `again` alternative held at
    /// this visit's decision point, and the visit is not final.
    ContinuationFollows,
    /// Revision 3: "this visit is not exhausted".
    NotExhausted,
}

/// §4.1/§7.3 timing-dependent inputs (F11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimingFlag {
    /// Revision 4: the producer can be cancelled in some reachable state that
    /// satisfies the alternative.
    Reachable,
    /// Revision 3: any optional read of a fail-fast member.
    Syntactic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::struct_excessive_bools)]
pub struct Config {
    pub history: HistoryRule,
    pub leave: LeaveDirection,
    pub decision_point: DecisionPointRule,
    pub leaves: LeafRule,
    pub claim_scope: ClaimScope,
    pub entry_decision_scope: EntryDecisionScope,
    pub group_body: GroupBody,
    pub nested_lookup: NestedVisitLookup,
    pub member_final: MemberFinal,
    pub recovery: Recovery,
    pub back_edge_decided: BackEdgeDecided,
    pub checker_mode: CheckerMode,
    /// Revision 2 (finding M1): back-edge inputs stay in the skeleton.
    pub back_edge_inputs_in_skeleton: bool,
    /// Revision 2 count forms (`at-most`, `"completed"`) are accepted.
    pub allow_rev2_forms: bool,
    /// §5.2 membership. Literal (`false`): only nodes on a skeleton path from
    /// the entry to its back-edge dependencies. Refinement (`true`): closed
    /// under nesting, so a loop whose entry is a member brings all its members.
    pub membership_closed: bool,
    /// §5.4 rule 0 (F3a). Revision 3 (`false`): an input naming a frontier
    /// producer resolves by rules 1–3 like any other. Revision 4 (`true`): it
    /// resolves to the anchor fact itself.
    pub frontier_inputs_use_anchor: bool,
    /// §5.4 rules 2–3 (F3b). Revision 4 (`true`): a side-branch producer is
    /// resolved by rule 3, through the exiting visit of the loop it attaches
    /// to. Revision 3 (`false`): by rule 2, which assumes one Activation per
    /// scope.
    pub side_branches_rule3: bool,
    pub admission_identity: AdmissionIdentity,
    pub attachment: AttachmentRule,
    pub single_attachment: SingleAttachment,
    pub co_conjunct: CoConjunct,
    pub timing_flag: TimingFlag,
    /// Finding N5. Literal revision 4 (`false`): §7.2 rule 2 governs Summons
    /// that reach a continuation, so an enclosing entry's own `again` atom on
    /// a member of a nested loop is unrestricted. Refinement (`true`): such an
    /// atom must name a once-per-parent-visit outcome of the nested loop, or
    /// its exhaustion.
    pub again_exit_gated: bool,
}

/// The literal revision-4 reading.
impl Default for Config {
    fn default() -> Self {
        Self {
            history: HistoryRule::Rev3Scoped,
            leave: LeaveDirection::ForwardExit,
            decision_point: DecisionPointRule::AtomsFrontier,
            leaves: LeafRule::Blocked,
            claim_scope: ClaimScope::Any,
            entry_decision_scope: EntryDecisionScope::Parent,
            group_body: GroupBody::OrderFree,
            nested_lookup: NestedVisitLookup::ViaExitHistory,
            member_final: MemberFinal::OneFinalRecord,
            recovery: Recovery::AfterStopOnly,
            back_edge_decided: BackEdgeDecided::Anchor,
            checker_mode: CheckerMode::Reachable,
            back_edge_inputs_in_skeleton: false,
            allow_rev2_forms: false,
            membership_closed: true,
            frontier_inputs_use_anchor: true,
            side_branches_rule3: true,
            admission_identity: AdmissionIdentity::Attachment,
            attachment: AttachmentRule::AnchorScopes,
            single_attachment: SingleAttachment::OneFact,
            co_conjunct: CoConjunct::ContinuationFollows,
            timing_flag: TimingFlag::Reachable,
            again_exit_gated: false,
        }
    }
}

impl Config {
    /// The revision-3 reading of the first spike run, with each of F1–F11's
    /// defects in place. (The first run's default kept two refinements of
    /// revision 3: the parent-scoped entry decision and the forward exit.)
    #[must_use]
    pub fn rev3() -> Self {
        Self {
            leaves: LeafRule::Rev3LeadInExample,
            claim_scope: ClaimScope::OwnOrEnclosing,
            nested_lookup: NestedVisitLookup::Literal,
            member_final: MemberFinal::MergePrecedence,
            recovery: Recovery::AfterStopOnly,
            back_edge_decided: BackEdgeDecided::DecisionPoint,
            membership_closed: false,
            frontier_inputs_use_anchor: false,
            side_branches_rule3: false,
            admission_identity: AdmissionIdentity::Scope,
            attachment: AttachmentRule::AnchorScopes,
            single_attachment: SingleAttachment::Off,
            co_conjunct: CoConjunct::NotExhausted,
            timing_flag: TimingFlag::Syntactic,
            ..Self::default()
        }
    }

    /// Revision 4 with every refinement this run proposes (N1, N3, N5).
    #[must_use]
    pub fn rev4_refined() -> Self {
        Self {
            attachment: AttachmentRule::Inherited,
            single_attachment: SingleAttachment::AnyOnceFact,
            again_exit_gated: true,
            ..Self::default()
        }
    }
}
