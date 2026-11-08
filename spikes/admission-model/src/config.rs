//! Named, switchable interpretation choices.
//!
//! Every place where the plan is ambiguous or where a review finding contrasts
//! a revision-2 rule with a revision-3 rule is a field here. `Config::default()`
//! is the most literal reading of revision 3, except where FINDINGS.md says the
//! literal reading is unworkable and names the refinement used instead.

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
    /// Revision 3: `blocked` exists.
    Rev3Blocked,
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
    /// §4.8 merge precedence: a member that was running when cancelled may
    /// later have its own settlement merged in, which then stands.
    pub late_member_results: bool,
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
    /// §5.4 does not special-case frontier producers. Literal (`false`): an
    /// input naming a frontier producer resolves by rules 1–3 like any other.
    /// Refinement (`true`): it resolves to the anchor fact itself.
    pub frontier_inputs_use_anchor: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            history: HistoryRule::Rev3Scoped,
            leave: LeaveDirection::ForwardExit,
            decision_point: DecisionPointRule::AtomsFrontier,
            leaves: LeafRule::Rev3Blocked,
            claim_scope: ClaimScope::OwnOrEnclosing,
            entry_decision_scope: EntryDecisionScope::Parent,
            group_body: GroupBody::OrderFree,
            nested_lookup: NestedVisitLookup::Literal,
            late_member_results: false,
            back_edge_decided: BackEdgeDecided::DecisionPoint,
            checker_mode: CheckerMode::Reachable,
            back_edge_inputs_in_skeleton: false,
            allow_rev2_forms: false,
            membership_closed: false,
            frontier_inputs_use_anchor: false,
        }
    }
}
