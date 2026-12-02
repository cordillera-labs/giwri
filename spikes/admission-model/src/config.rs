//! Named, switchable interpretation choices.
//!
//! Every place where the plan is ambiguous or where a finding contrasts an
//! older rule with a newer one is a field here.
//!
//! - `Config::default()` is revision 8.3 (phase 0.5f, `Config::rev8_3()`),
//!   with `Config::rev8_3_refined()` this run's refinement (FINDINGS.md §14).
//! - `Config::rev8_2()` is revision 8.2 (phase 0.5d);
//!   `Config::rev8_1()` is revision 8.1 (phase 0.5b) and
//!   `Config::rev8_2_literal()` 8.2's other readings (FINDINGS.md §13).
//! - `Config::rev8()` is the reading of revision 8 (phase 0.5): the
//!   bounded causal walk, previous-visit inputs of any member, launch at
//!   dispatch, fenced recovery, scope-continuation keys, the ancestor rule
//!   for template inputs. `Config::rev8_literal()` takes the other reading
//!   of revision 8's two-reading sentences, and `Config::rev8_refined()`
//!   adds this run's proposed refinements (FINDINGS.md §11).
//! - `Config::rev7()` is the literal reading of revision 7 (phase 0.2g):
//!   revision 6's computed scope with the S1–S5 rules folded in.
//! - `Config::rev6()` is the literal revision-6 reading (phase 0.2e), so each
//!   of S1–S5 can still be exhibited.
//! - `Config::rev5()` is the literal revision-5 reading (phase 0.2c), so each
//!   of R1–R5 can still be exhibited.
//! - `Config::rev4()` is the literal revision-4 reading of the second run
//!   (phase 0.2a), so each of N1–N5 can still be exhibited.
//! - `Config::rev3()` is the revision-3 reading the first spike run modelled,
//!   so each of F1–F11 can still be exhibited.
//! - `Config::rev4_refined()`, `Config::rev5_refined()` and
//!   `Config::rev7_refined()` add each run's proposed refinements.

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
    /// Revision 5 (N2): launch and cancel are two claims on the member's
    /// final-record key, and the first registered wins. A launched member's
    /// final record is its runner's one terminal outcome; a coordinator
    /// writes one only for a member whose cancel claim won. Launch is
    /// explicit, and a stale coordinator may launch after `GroupStop`.
    LaunchOrCancel,
}

/// §4.8 "Restrictions": what resume does with a fail-fast member Activation
/// that has no result (finding N2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Recovery {
    /// "Resume consults `GroupStop` before replaying any member": recovery
    /// writes `cancelled` only for a member of a group occurrence that already
    /// has a `GroupStop`. Without a modelled crash it is fact-identical to an
    /// ordinary cancel. With crashes (`Env::crashes`), recovery also writes
    /// `cancelled` for a launched member with no result, so its runner's late
    /// report is a second writer (N2). Revision 4's default.
    AfterStopOnly,
    /// The other reading of the same paragraph: "A member Activation with no
    /// Waking gets the final record `cancelled`. So does a launched Waking
    /// with no result", with no condition on a `GroupStop`. Modelled as a
    /// crash-and-resume event that may cancel any pending fail-fast member.
    Unconditional,
    /// Revision 5: recovery cancels (through the launch-or-cancel key) only
    /// an unlaunched member of an occurrence with a `GroupStop`. A launched
    /// member with an unknown result is held, and recovery never writes its
    /// final record. Without a `GroupStop` a crash changes nothing.
    Held,
    /// Revision 8 as worded (round 3, M1): only under a `GroupStop`, a
    /// member with no Waking is claimed `cancelled` through the
    /// launch-or-cancel key, and a launched Waking with no result is closed
    /// `cancelled { started: true, outcome: unknown }` (fenced: its runner
    /// died with the coordinator and never reports). A member whose launch
    /// claim was registered at dispatch but whose worker died before
    /// recording a Waking has a won launch claim, so the cancel claim loses.
    Fenced,
    /// Refinement (finding U4): as `Fenced`, but recovery also closes a
    /// dispatched member with no Waking `cancelled { started: false }`,
    /// whatever claim the key holds: no worker survives the coordinator.
    FencedDispatched,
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
    /// Revision 5: a per-scope Summon at most once per scope, counted over
    /// its enclosing loops; a per-visit Summon at most once per attachment,
    /// counted over its enclosing loops and the loops its attachment names.
    ByClass,
}

/// §5.2: where a node's Activations live.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScopeRule {
    /// Revisions 3–5: a node's scope is its membership context (its innermost
    /// enclosing loop, or the root for a non-member). Revisions 4–5 add
    /// attachment on top of it for side branches.
    Membership,
    /// Revision 6: members keep their context. A non-member's scope is the
    /// deepest lifted scope among its frontier facts, where a fact lifts out
    /// of a loop while §7.1 shows it is a once fact of that loop. Cohort
    /// results, Gathers, sites and `Exhaustion` nodes are scoped the same way;
    /// a template has its site's scope.
    Computed,
}

/// §4.8: how launch and cancel claims on a fail-fast member's final-record
/// key are registered (R5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClaimRegistration {
    /// Revision 5: claims race. A coordinator that has not yet seen the
    /// `GroupStop` may still launch (explored with crashes or `Env::divergent`).
    Racing,
    /// Revision 6: both claims register through the per-continuation
    /// admission serialization, so one coordinator never launches after a
    /// `GroupStop`. Only merging two independent coordinators' records for
    /// one continuation (`Env::divergent`) can produce both claims.
    PerContinuation,
}

/// §5.2 non-members: how the lifted scopes of a node's alternatives combine
/// (finding S1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlternativeScopes {
    /// Revision 6: every alternative must give the same scope.
    Agree,
    /// The 0.2e refinement: the deepest over all alternatives, with the
    /// one-chain check made per alternative only.
    Deepest,
    /// Revision 7: the deepest over all alternatives, and the lifted scopes
    /// must lie on one nesting chain across all alternatives.
    DeepestOnOneChain,
}

/// §5.2 templates: what a template's own inputs count for (finding S2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TemplateInputs {
    /// Revision 6: a template has its site's scope, and its inputs are never
    /// frontier facts, so no scope check sees them.
    Off,
    /// Revision 7's wording: every input other than `expansion.item`
    /// (optional ones and skeleton ancestors of the site included) counts as
    /// a frontier fact *for scope consistency*. Uniform lifting and exit
    /// inheritance still see only the site.
    ScopeConsistency,
    /// The 0.2e refinement: the frontier of the site plus the non-optional
    /// inputs (skeleton ancestors pruned) is the template's frontier for
    /// scope consistency, uniform lifting and exit inheritance.
    Frontier,
    /// This run's proposal (findings T1, T2, T4): as `Frontier`, but with
    /// optional inputs too. Every input other than `expansion.item`, minus
    /// skeleton ancestors of another requirement, is a frontier fact for
    /// scope consistency and for §5.4 rule 5.
    Pruned,
    /// Revision 8 (§4.9 item 2, §5.2 "Templates", round 3 Mo6): every input
    /// other than `expansion.item`, optional ones included, must come from a
    /// skeleton ancestor of the site, or from a producer that can never be
    /// admitted in the site's visit. Otherwise `TemplateInputNotAncestor`.
    /// The inputs then resolve through the site's history and never enter a
    /// scope alternative.
    Ancestors,
}

/// §5.4: how an input is resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResolutionRule {
    /// Revisions 3–7: the case rules (rule 0 the anchor, rule 1 the previous
    /// visit, rule 2 the same visit, rule 3 the exiting visit, rule 5 joins).
    Cases,
    /// Revision 8: the bounded causal walk. The first Activation of `P`
    /// found walking back from the anchor through admission anchors and
    /// resolved inputs, never into an earlier visit of a loop enclosing the
    /// reader's loop.
    Walk,
}

/// §5.4 revision 8: what "the first Activation found" means when the
/// history is a DAG (finding U2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WalkFirst {
    /// Literal "Unique" check: the first hit on every path, and every path
    /// must find the same Activation.
    PerPath,
    /// The first hits that are not causal ancestors of another first hit
    /// ("the most recent `P` before me"); unique when there is one.
    Maximal,
    /// Revision 8.1 as worded (U2's fix): every Activation of `P` in the
    /// bounded history, not only first hits, keeping those no other one
    /// causally follows ("the causally latest"). Equal to `Maximal` by
    /// construction; kept literal so the equality is checked, not assumed.
    Latest,
}

/// §4.4 previous-visit inputs: which inputs are classified, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrevVisitRule {
    /// Revisions 3–7 (spike decision 2): only a loop entry's inputs, from a
    /// producer the entry reaches without that edge, greedily.
    EntryOnly,
    /// Revision 8 as worded: an input of any member `M` from `P` whose edge
    /// closes a cycle, with `M` and `P` in a common loop, solved as a
    /// fixpoint. The model enumerates every fixpoint (reachability in the
    /// skeleton the fixpoint leaves) and refuses when there is not exactly
    /// one (`AmbiguousPreviousVisit`).
    Members,
    /// Refinement (finding U3): as `Members`, but a non-optional input is
    /// never a candidate, since it is a requirement and so fixes the order
    /// within the visit. An entry's non-optional read of a later member is
    /// then an `UnboundedCycle`, not a `NonOptionalBackEdgeInput`.
    MembersOptional,
    /// Revision 8.1 (§4.4, U3's fix): one non-iterative construction. The
    /// required skeleton is every dependency except optional inputs and the
    /// entries' `again`/`previous`; loops and members are computed on it with
    /// only `again`/`previous` as back-edge dependencies; an optional input
    /// of `M` from `P` is previous-visit when `M` and `P` share a loop and
    /// `P` is not a required-skeleton ancestor of `M`.
    RequiredSkeleton,
    /// Revision 8.2 (§4.4 steps 3–4, V3): as `RequiredSkeleton`, and an
    /// optional in-loop input is previous-visit also when some admission
    /// alternative of `M` makes `P` impossible in `M`'s visit (§7.1, with
    /// `Config::bypass_quantifier` saying over which states). Computed on
    /// the 8.1 model by the reachable-state analysis, then the model is
    /// compiled again with those inputs classified, and the analysis is
    /// re-run to check the answer is stable (`PreviousVisitUnstable`).
    RequiredSkeletonBypass,
}

/// §4.4 step 3 (revision 8.2): "some admission alternative of `M` makes `P`
/// impossible in `M`'s visit". Over which reachable states.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BypassQuantifier {
    /// In SOME reachable state satisfying the alternative, `P` can never be
    /// admitted in the visit. Exactly the states in which the walk passes
    /// the visit without meeting `P`.
    SomeState,
    /// The alternative excludes `P` in EVERY reachable state satisfying it
    /// (the alternative "makes `P` impossible").
    EveryState,
}

/// §4.1 "Decided at the anchor" (revision 8.2): which previous-visit
/// inputs are also checked in the reader's current visit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecidedCurrent {
    /// Revisions 3–8.1: a previous-visit input is checked only when its
    /// visit is admitted (§4.4), never at the reader's anchor.
    Skip,
    /// Revision 8.2 as worded: every optional input, previous-visit ones
    /// included, needs its producer final or impossible in the reader's
    /// current visit at the anchor.
    Literal,
    /// The reading under which 8.2's claims hold: the current-visit check
    /// applies to a previous-visit input only when its producer is a
    /// required-skeleton ancestor of the reader (it can be upstream in
    /// this visit); a downstream producer is never in this visit's history.
    Ancestors,
}

/// §4.8: where a fail-fast member's launch claim is registered (round 3, M2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LaunchPoint {
    /// Revisions 5–7 as the model read them: launching is one atomic step,
    /// serialized with the coordinator's other claims.
    Serialized,
    /// Revision 7 as the landed code would execute it (M2): the coordinator
    /// hands the member to a worker, and the worker registers the launch
    /// claim when it records the Waking, outside the serialization and
    /// without checking for a `GroupStop`. Explored with `Env::dispatch`.
    WorkerWaking,
    /// Revision 8: the coordinator registers the launch claim at dispatch;
    /// the worker checks the stop flag immediately before recording the
    /// Waking and, on a stop, reports a pre-launch cancellation. Explored
    /// with `Env::dispatch`; without it, fact-identical to `Serialized`.
    Dispatch,
}

/// §5.5: what admission, `LoopVisitKey` and `GroupStop` keys use across
/// resume (round 3, Mo5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContinuationKeys {
    /// Revision 7: the plain continuation, which resume mints anew.
    Plain,
    /// Revision 8: the scope continuation, retained across resume.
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
    /// Revision 6: no attachment. Identity, resolution and the ceiling use the
    /// computed scope path alone.
    None,
    /// Revision 5 §5.2: a set of visit paths, inherited from the anchor
    /// Activations (loop entries and expansion members included), normalized
    /// to the deepest visit on each nesting chain. Per-scope versus per-visit
    /// classification replaces "side branch" (`PerScopeRule`).
    Sets,
}

/// §5.2 revision 5: when an exit consumer is per-scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PerScopeRule {
    /// Literal revision 5: "every attached visit comes from a once-per-parent-
    /// visit fact". After normalization an attachment keeps only the deepest
    /// visit on each nesting chain, so only the deepest loops are checked.
    DeepestVisit,
    /// Refinement: every loop the attachment names, outer ones included, needs
    /// a once-per-parent-visit fact of *that* loop, where such a fact is any
    /// fact visible in the loop's scope that §7.1 never finds settled on a
    /// continuing visit (a nested loop's exit counts). The ceiling then
    /// multiplies only by the loops without one.
    EveryLoop,
}

/// §7.2 rule 1: what a loop's `again` may name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgainRule {
    /// Revisions 3 and 4: outcomes of gates that are members of the loop
    /// (nested members included), or cohort gates over members.
    MemberGate,
    /// Revision 5: outcomes of gates whose context is the loop itself, cohort
    /// gates over them, or the `Exhaustion` of a directly nested loop.
    OwnLevel,
    /// Revision 6: gate outcomes, cohort-gate outcomes or `Exhaustion` facts
    /// whose lifted scope (§5.2) is the loop itself.
    Lifted,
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
    /// §7.2 rule 1 (N5, revision 5).
    pub again_rule: AgainRule,
    /// §5.2 per-scope classification (revision 5, `AttachmentRule::Sets`).
    pub per_scope: PerScopeRule,
    /// Refinement of revision 5's §5.2: a group result, a Gather result and an
    /// `Exhaustion` pass their anchors' attachments on, like an Activation.
    /// Literal (`false`): "the anchor Activations' own attachments" only.
    pub records_inherit: bool,
    /// Refinement of revision 5's §5.2 claim "Members and root Summons are
    /// per-scope": refuse a per-visit Summon that can reach a continuation
    /// (a loop member or entry), whatever its frontier exits.
    pub per_visit_gated: bool,
    /// §5.2 scope (revision 6).
    pub scope: ScopeRule,
    /// §5.4 rule 5's uniform-lifting rule (revision 6): for each loop, a
    /// consumer's frontier facts from inside it either all lift out of it or
    /// all stay local to it.
    pub uniform_lifting: bool,
    /// §5.2 alternatives (S1).
    pub alternative_scopes: AlternativeScopes,
    /// §5.2 templates (S2).
    pub template_inputs: TemplateInputs,
    /// §4.8 claim registration (R5).
    pub claim_registration: ClaimRegistration,
    /// Refinement of this run (finding S4): §7.2 rule 2 also accepts an exit
    /// anchored on any fact that lifts out of the exited loop (a once fact
    /// of it), as R4 did for rule 1. Literal (`false`): only the exited
    /// loop's own exit-gate outcomes, their outcome-specific slots, and its
    /// exhaustion.
    pub exit_gate_lifted: bool,
    /// §5.2 "Alphabet-independent" (revision 7, finding S3): once facts are
    /// decided as if every Summon could settle with every failure
    /// disposition. Revision 6 (`false`): over the derived alphabets.
    pub alphabet_independent: bool,
    /// §7.1 "Order" (revision 7, finding S5): an `again` atom that no
    /// reachable state satisfies is left to §7.3 and not presented to §7.2
    /// rule 1. Revision 6 (`false`): rule 1 sees it, as a vacuous once fact
    /// lifted to the root, and reports `UngatedAgain`.
    pub satisfiability_first: bool,
    /// §5.4 (revision 8): the walk, or the earlier case rules.
    pub resolution: ResolutionRule,
    /// §5.4 revision 8: "first" on a DAG history.
    pub walk_first: WalkFirst,
    /// §4.4 previous-visit inputs.
    pub prev_visit: PrevVisitRule,
    /// §4.8 launch claims.
    pub launch: LaunchPoint,
    /// §5.5 keys across resume.
    pub continuation_keys: ContinuationKeys,
    /// §4.8 revision 8: a fail-fast member declaring
    /// `ambiguous_retry = "unsafe"` is refused (`UnsafeFailFastMember`).
    pub unsafe_fail_fast_refused: bool,
    /// Refinement (finding U1): under the walk, a producer inside the
    /// reader's innermost common loop is found only in that loop's current
    /// or previous visit; an older hit counts as not found. Revision 8 as
    /// worded (`false`): the walk may return any earlier visit's fact.
    pub walk_previous_bound: bool,
    /// Revision 8.1 (U5): an optional input whose producer can never be in
    /// the reader's causal history is refused as `UndeliverableInput`, in
    /// place of the timing refusals.
    pub undeliverable_refused: bool,
    /// Revision 8.1 (owner decision U1): property 4 is "never across the
    /// enclosing-visit bound, and a previous-visit read never older than the
    /// latest earlier fact in the round". Revision 8 (`false`): the
    /// revision-7 property, under which reaching past visit n−1 is stale.
    pub most_recent_semantics: bool,
    /// §4.4 step 3 quantifier (revision 8.2, V3).
    pub bypass_quantifier: BypassQuantifier,
    /// §4.1 decided rule for previous-visit inputs (revision 8.2, V3).
    pub decided_current: DecidedCurrent,
    /// Revision 8.2 property 4 (§4.4 "Previous-visit inputs"): a
    /// previous-visit read returns this visit's `P` when it is in the
    /// reader's causal history, and otherwise the latest earlier one.
    /// Revision 8.1 (`false`): always an earlier visit's.
    pub most_recent_current: bool,
    /// Revision 8.2 §4.4 step 4 (V1): a previous-visit input whose loop
    /// encloses the reader's innermost loop is refused
    /// (`OuterVisitUnreachable`).
    pub outer_previous_refused: bool,
    /// Revision 8.2 §4.4 exact reuse (V2): a previous-visit input counts as
    /// varying only when its producer is admitted under every `again`
    /// alternative. Revision 8.1 (`false`): any previous-visit input.
    pub reuse_previous_every_again: bool,
    /// Revision 8.2 §4.4 step 1 (V4): the required-skeleton cycle refusal
    /// names the non-optional reads that, made optional, a loop closes.
    pub cycle_suggests_optional: bool,
    /// §4.4 exact reuse, "a member whose outcome feeds its own loop's
    /// `again`": `true` reads "feeds" through the `when` atoms of the
    /// Summons whose outcomes `again` names (the reading §11 fixture 33
    /// needs); `false` (revisions 3–8.1 in the model) only an outcome
    /// `again` names directly.
    pub reuse_feeds_transitive: bool,
    /// Refinement of this run (finding W2): §4.4 step 3's bypass clause
    /// also covers a reader that is not a member but lives in a visit of
    /// the producer's loop (its computed scope is inside it).
    pub bypass_scope: bool,
    /// Revision 8.3 (§4.4 step 3 definitions): a loop visit *holds* `M`
    /// when `M` is a member or its computed scope is inside the loop; `P`
    /// is *upstream in `M`'s visit* when it is in a loop whose visit holds
    /// `M` and is a required-skeleton ancestor of `M`. Both clauses of step
    /// 3 range over loops whose visit holds `M` (so a non-member's read of
    /// a non-upstream member is previous-visit too), and §4.1's
    /// current-visit check applies exactly to upstream producers.
    pub holds_rule: bool,
    /// Refinement of this run (finding X1): "feeds" for exact reuse also
    /// follows data reads (any required-skeleton path within the loop to a
    /// producer `again` names). Revision 8.3 (`false`): `again` and `when`
    /// atoms only.
    pub reuse_feeds_data: bool,
}

/// `Default` is revision 8.3 (`Config::rev8_3()`). `Config::rev8_2()` is
/// the revision-8.2 reading (phase 0.5d): revision 8.1 with V1–V4 folded:
/// bypassed producers classified previous-visit (V3), the outer-visit
/// refusal (V1), exact-reuse eligibility (V2) and the closable-cycle
/// message (V4). Where 8.2 has two readings, it is the one under which the
/// plan's claims hold; `Config::rev8_2_literal()` is the other.
impl Default for Config {
    fn default() -> Self {
        Self::rev8_3()
    }
}

impl Config {
    /// Revision 8.3 as worded (phase 0.5f), the default: 8.2 with the
    /// "holds" and "upstream in `M`'s visit" definitions (W1–W3) and
    /// "feeds" through `again` and `when` atoms (W4).
    #[must_use]
    pub fn rev8_3() -> Self {
        Self {
            holds_rule: true,
            bypass_scope: true,
            ..Self::rev8_2()
        }
    }

    /// Revision 8.3 with this run's proposed refinement (FINDINGS.md §14):
    /// data reads count for "feeds" (X1).
    #[must_use]
    pub fn rev8_3_refined() -> Self {
        Self {
            reuse_feeds_data: true,
            ..Self::rev8_3()
        }
    }

    /// Revision 8.2 (phase 0.5d), the previous default.
    #[must_use]
    pub fn rev8_2() -> Self {
        Self {
            prev_visit: PrevVisitRule::RequiredSkeletonBypass,
            bypass_quantifier: BypassQuantifier::SomeState,
            decided_current: DecidedCurrent::Ancestors,
            most_recent_current: true,
            outer_previous_refused: true,
            reuse_previous_every_again: true,
            cycle_suggests_optional: true,
            reuse_feeds_transitive: true,
            ..Self::rev8_1()
        }
    }

    /// Revision 8.2 with the other reading of its two-reading sentences:
    /// §4.1's decided rule applied to every previous-visit input in the
    /// reader's current visit, and "makes `P` impossible" read over every
    /// state satisfying the alternative (FINDINGS.md §13).
    #[must_use]
    pub fn rev8_2_literal() -> Self {
        Self {
            bypass_quantifier: BypassQuantifier::EveryState,
            decided_current: DecidedCurrent::Literal,
            ..Self::rev8_2()
        }
    }

    /// Revision 8.2 with this run's proposed refinements (FINDINGS.md §13):
    /// the bypass clause for non-member readers in the loop's visit (W2).
    #[must_use]
    pub fn rev8_2_refined() -> Self {
        Self {
            bypass_scope: true,
            ..Self::rev8_2()
        }
    }

    /// The revision-8.1 reading (phase 0.5b, the seventh run's default): the
    /// causally latest `P` (U2), most-recent previous-visit reads (U1, owner
    /// decision), the required-skeleton classification (U3), dispatch
    /// fencing (U4) and undeliverable reads refused as such (U5).
    #[must_use]
    pub fn rev8_1() -> Self {
        Self {
            walk_first: WalkFirst::Latest,
            prev_visit: PrevVisitRule::RequiredSkeleton,
            undeliverable_refused: true,
            most_recent_semantics: true,
            ..Self::rev8()
        }
    }

    /// The revision-8 reading (phase 0.5, the sixth run's default). Where a
    /// revision-8 sentence has two readings, it is the one under which the
    /// plan's own claims hold, and the literal other reading is a named
    /// setting (`WalkFirst::PerPath`, `Recovery::Fenced`,
    /// `PrevVisitRule::Members`).
    #[must_use]
    pub fn rev8() -> Self {
        Self {
            resolution: ResolutionRule::Walk,
            walk_first: WalkFirst::Maximal,
            prev_visit: PrevVisitRule::Members,
            launch: LaunchPoint::Dispatch,
            continuation_keys: ContinuationKeys::Scope,
            recovery: Recovery::FencedDispatched,
            template_inputs: TemplateInputs::Ancestors,
            unsafe_fail_fast_refused: true,
            ..Self::rev7()
        }
    }

    /// The literal revision-7 reading (the fifth run's default).
    #[must_use]
    pub fn rev7() -> Self {
        Self {
            alternative_scopes: AlternativeScopes::DeepestOnOneChain,
            template_inputs: TemplateInputs::ScopeConsistency,
            exit_gate_lifted: true,
            alphabet_independent: true,
            satisfiability_first: true,
            ..Self::rev6()
        }
    }

    /// Revision 8 with the other reading of its two-reading sentences: the
    /// per-path "Unique" walk (U2) and recovery's cancel claim competing on
    /// the launch-or-cancel key (U4).
    #[must_use]
    pub fn rev8_literal() -> Self {
        Self {
            walk_first: WalkFirst::PerPath,
            recovery: Recovery::Fenced,
            ..Self::rev8()
        }
    }

    /// Revision 8 with this run's proposed refinements (FINDINGS.md §11):
    /// the previous-visit bound on the walk (U1) and optional-only
    /// classification for non-entry members (U3).
    #[must_use]
    pub fn rev8_refined() -> Self {
        Self {
            walk_previous_bound: true,
            prev_visit: PrevVisitRule::MembersOptional,
            ..Self::rev8()
        }
    }

    /// The literal revision-6 reading (the fourth run's default, with S5's
    /// ordering made a switch).
    #[must_use]
    pub fn rev6() -> Self {
        Self {
            scope: ScopeRule::Computed,
            admission_identity: AdmissionIdentity::Scope,
            attachment: AttachmentRule::None,
            side_branches_rule3: false,
            single_attachment: SingleAttachment::Off,
            uniform_lifting: true,
            again_rule: AgainRule::Lifted,
            claim_registration: ClaimRegistration::PerContinuation,
            ..Self::rev5()
        }
    }

    /// Revision 7 with this run's refinement (FINDINGS.md §10): template
    /// inputs, optional ones included, are frontier facts for every scope
    /// check, with skeleton ancestors pruned.
    #[must_use]
    pub fn rev7_refined() -> Self {
        Self {
            template_inputs: TemplateInputs::Pruned,
            ..Self::rev7()
        }
    }

    /// The literal revision-5 reading (the third run's default).
    #[must_use]
    pub fn rev5() -> Self {
        Self {
            member_final: MemberFinal::LaunchOrCancel,
            recovery: Recovery::Held,
            admission_identity: AdmissionIdentity::ByClass,
            attachment: AttachmentRule::Sets,
            single_attachment: SingleAttachment::AnyOnceFact,
            again_rule: AgainRule::OwnLevel,
            per_scope: PerScopeRule::DeepestVisit,
            records_inherit: false,
            ..Self::rev4()
        }
    }

    /// The literal revision-4 reading (the second run's default).
    #[must_use]
    pub fn rev4() -> Self {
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
            again_rule: AgainRule::MemberGate,
            per_scope: PerScopeRule::DeepestVisit,
            records_inherit: false,
            per_visit_gated: false,
            scope: ScopeRule::Membership,
            uniform_lifting: false,
            alternative_scopes: AlternativeScopes::Agree,
            template_inputs: TemplateInputs::Off,
            claim_registration: ClaimRegistration::Racing,
            exit_gate_lifted: false,
            alphabet_independent: false,
            satisfiability_first: false,
            resolution: ResolutionRule::Cases,
            walk_first: WalkFirst::Maximal,
            prev_visit: PrevVisitRule::EntryOnly,
            launch: LaunchPoint::Serialized,
            continuation_keys: ContinuationKeys::Scope,
            unsafe_fail_fast_refused: false,
            walk_previous_bound: false,
            undeliverable_refused: false,
            most_recent_semantics: false,
            bypass_quantifier: BypassQuantifier::SomeState,
            decided_current: DecidedCurrent::Skip,
            most_recent_current: false,
            outer_previous_refused: false,
            reuse_previous_every_again: false,
            cycle_suggests_optional: false,
            reuse_feeds_transitive: false,
            bypass_scope: false,
            holds_rule: false,
            reuse_feeds_data: false,
        }
    }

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
            ..Self::rev4()
        }
    }

    /// Revision 4 with every refinement this run proposes (N1, N3, N5).
    #[must_use]
    pub fn rev4_refined() -> Self {
        Self {
            attachment: AttachmentRule::Inherited,
            single_attachment: SingleAttachment::AnyOnceFact,
            again_exit_gated: true,
            ..Self::rev4()
        }
    }

    /// Revision 5 with every refinement this run proposes (FINDINGS.md §8).
    #[must_use]
    pub fn rev5_refined() -> Self {
        Self {
            per_scope: PerScopeRule::EveryLoop,
            records_inherit: true,
            per_visit_gated: true,
            ..Self::rev5()
        }
    }
}
