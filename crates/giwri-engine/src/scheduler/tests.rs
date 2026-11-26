use super::*;
use crate::{
    ExecutionContinuationRecord, GraphInstanceRecord, GraphInstanceSource, LoopVisitRecord,
    RouteTargetSelection,
};
use giwri_domain::{ClockQuality, ContentDigest, DigestDomain, ObservationTimestamp};
use giwri_grammar::RitualDocument;
use giwri_ritual::EdgeBinding;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

struct DefaultHooksDecider;

impl ActivationDecider for DefaultHooksDecider {
    type Error = std::convert::Infallible;

    fn decide(
        &mut self,
        _summon: &Name,
        _activation: ActivationId,
    ) -> Result<Disposition, Self::Error> {
        Ok(Disposition::Resolved)
    }

    fn skip(&mut self, _summon: &Name, _activation: ActivationId) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[test]
fn activation_decider_default_hooks_preserve_serial_and_non_recurrent_behavior() {
    let mut decider = DefaultHooksDecider;
    let summon = name("review");
    let activation = ActivationId::generate();
    let visit = first_cycle_visit();
    let context = ActivationContext {
        summon: summon.clone(),
        activation,
        origin: ActivationOrigin::Entry {
            selected: true,
            selection: EntrySelectionSource::Explicit,
        },
        loop_visit: None,
        obligations: Vec::new(),
    };

    assert!(!decider.supports_bounded_cycles());
    assert!(!decider.supports_bounded_cycle_resume());
    assert!(
        decider
            .resumed_activation_in_visit(&summon, &visit)
            .is_none()
    );
    assert!(decider.first_loop_visit(&summon).unwrap().is_none());
    decider.visit(&context).unwrap();
    let dispatched = std::thread::scope(|scope| decider.dispatch(scope, &summon, activation))
        .expect("the default dispatch synchronously delegates to decide");
    assert_eq!(dispatched, DecisionDispatch::Settled(Disposition::Resolved));
    assert_eq!(
        decider
            .decide_batch(&[(summon.clone(), activation)])
            .unwrap(),
        [Disposition::Resolved]
    );

    assert_eq!(decider.receive_completion().unwrap(), None);
    assert_eq!(decider.max_in_flight(), 1);
    decider
        .replay(&summon, activation, Disposition::Resolved)
        .unwrap();
    assert_eq!(
        decider.disposition_for_routing(&summon, activation, Disposition::ExecutionFailed),
        Some(Disposition::ExecutionFailed)
    );
    assert_eq!(
        decider
            .route_targets(&summon, activation, Disposition::Resolved)
            .unwrap(),
        None
    );
    assert_eq!(
        decider
            .route_targets_in_visit(&summon, activation, Disposition::Resolved, &visit)
            .unwrap(),
        None
    );
    assert_eq!(
        decider
            .policy_targets(&summon, activation, Disposition::Resolved, BTreeSet::new())
            .unwrap(),
        None
    );
    let selected = BTreeSet::from([name("next")]);
    assert_eq!(
        decider
            .policy_targets_in_visit(
                &summon,
                activation,
                Disposition::Resolved,
                selected.clone(),
                &visit,
            )
            .unwrap()
            .unwrap()
            .targets(),
        &selected
    );
}

fn name(value: &str) -> Name {
    Name::new(value).expect("a canonical producer name")
}

fn incoming_edges(origin: &ActivationOrigin) -> Option<&[ActivationEdgeOrigin]> {
    match origin {
        ActivationOrigin::IncomingEdges(edges) => Some(edges),
        ActivationOrigin::Entry { .. } | ActivationOrigin::Admission(_) => None,
    }
}

fn graph(body: &str) -> ValidatedRitual {
    let document = format!("giwri_schema = \"0.5.1\"\n\n{body}");
    ValidatedRitual::validate(
        RitualDocument::parse(&document)
            .expect("the document parses")
            .ritual,
    )
    .expect("the graph validates")
}

#[test]
fn bounded_visit_order_keeps_the_back_edge_out_of_the_body_order_and_scopes_exits() {
    let ritual = graph(
        r#"
[ritual]
name = "bounded"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    );
    let selected = BTreeSet::from([name("review")]);
    let reached = routed_reach(&ritual, selected.iter().collect());
    let visitable: BTreeSet<_> = ritual
        .summons()
        .iter()
        .filter(|summon| !ritual.templates().contains(*summon))
        .collect();

    let (once, repeated) = bounded_visit_orders::<String>(&ritual, &reached, &visitable).unwrap();

    assert_eq!(once, [] as [&giwri_grammar::Name; 0]);
    assert_eq!(
        repeated.into_iter().map(Name::as_str).collect::<Vec<_>>(),
        ["review", "check", "report"]
    );
}

#[test]
fn bounded_visit_order_keeps_an_acyclic_graph_in_the_once_only_prefix() {
    let ritual = graph(
        r#"
[ritual]
name = "acyclic"
entries = ["start"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.summon.start]
command = ["true"]
policy.resolved = ["finish"]

[ritual.summon.finish]
command = ["true"]
"#,
    );
    let selected = BTreeSet::from([name("start")]);
    let reached = routed_reach(&ritual, selected.iter().collect());
    let visitable: BTreeSet<_> = ritual
        .summons()
        .iter()
        .filter(|summon| !ritual.templates().contains(*summon))
        .collect();

    let (once, recurrent) =
        bounded_visit_orders::<std::convert::Infallible>(&ritual, &reached, &visitable)
            .expect("an acyclic graph has only a once-only artifact order");

    assert_eq!(
        once.into_iter().map(Name::as_str).collect::<Vec<_>>(),
        ["start", "finish"]
    );
    assert_eq!(recurrent, [] as [&giwri_grammar::Name; 0]);
}

fn first_cycle_visit() -> LoopVisitRecord {
    let instance = GraphInstanceRecord::new(
        RecordId::generate(RecordKind::GraphInstance),
        ContentDigest::compute(DigestDomain::DefinitionText, b"bounded ritual"),
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"bounded ritual"),
        None,
        None,
        ContentDigest::compute(DigestDomain::ElaboratedGraph, b"bounded graph"),
        ContentDigest::compute(DigestDomain::EffectiveConfiguration, b"configuration"),
        RecordId::generate(RecordKind::Capture),
        ContentDigest::compute(DigestDomain::Tree, b"admission tree"),
        GraphInstanceSource::ExternalLocalPath(PathBuf::from("/outside/ritual.toml")),
        ObservationTimestamp::new(1_759_500_000_001, ClockQuality::Unknown),
        "test",
        "0.1",
        None,
    )
    .unwrap();
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        instance.id(),
    )
    .unwrap();
    LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        &instance,
        &continuation,
        name("review"),
        2,
        Vec::new(),
    )
    .unwrap()
}

#[derive(Default)]
struct BoundedCycleDecider {
    first: Option<LoopVisitRecord>,
    resumed: BTreeMap<(Name, [u8; 16]), ResumedActivation>,
    recorded_next_visit: Option<LoopVisitRecord>,
    contexts: Vec<ActivationContext>,
    policy_visits: Vec<(Name, Disposition)>,
    omit_check_policy_target: bool,
    omit_check_next_visit: bool,
    refuse_visit: Option<Name>,
    no_routing_for: Option<Name>,
}

impl ActivationDecider for BoundedCycleDecider {
    type Error = String;

    fn supports_bounded_cycles(&self) -> bool {
        true
    }

    fn supports_bounded_cycle_resume(&self) -> bool {
        true
    }

    fn first_loop_visit(&mut self, _entry: &Name) -> Result<Option<LoopVisitRecord>, Self::Error> {
        Ok(self.first.clone())
    }

    fn resumed_activation_in_visit(
        &mut self,
        summon: &Name,
        visit: &LoopVisitRecord,
    ) -> Option<ResumedActivation> {
        self.resumed
            .get(&(summon.clone(), *visit.id().as_uuid().as_bytes()))
            .cloned()
    }

    fn visit(&mut self, context: &ActivationContext) -> Result<(), Self::Error> {
        self.contexts.push(context.clone());
        if self.refuse_visit.as_ref() == Some(context.summon()) {
            return Err("fixture visit refusal".to_owned());
        }
        Ok(())
    }

    fn disposition_for_routing(
        &mut self,
        summon: &Name,
        _activation: ActivationId,
        disposition: Disposition,
    ) -> Option<Disposition> {
        (self.no_routing_for.as_ref() != Some(summon)).then_some(disposition)
    }

    fn decide(
        &mut self,
        _summon: &Name,
        _activation: ActivationId,
    ) -> Result<Disposition, Self::Error> {
        Ok(Disposition::Resolved)
    }

    fn policy_targets_in_visit(
        &mut self,
        summon: &Name,
        _activation: ActivationId,
        disposition: Disposition,
        targets: BTreeSet<Name>,
        visit: &LoopVisitRecord,
    ) -> Result<Option<RouteTargetSelection>, Self::Error> {
        self.policy_visits.push((summon.clone(), disposition));
        if self.omit_check_policy_target && summon.as_str() == "check" {
            return Ok(None);
        }
        if summon.as_str() != "check" {
            return Ok(Some(RouteTargetSelection::without_next_visit(targets)));
        }
        if visit.ordinal() == 1 {
            let targets = BTreeSet::from([name("review"), name("report")]);
            if self.omit_check_next_visit {
                return Ok(Some(RouteTargetSelection::without_next_visit(targets)));
            }
            let next = if let Some(next) = &self.recorded_next_visit {
                next.clone()
            } else {
                let next = LoopVisitRecord::next(
                    RecordId::generate(RecordKind::LoopVisit),
                    visit,
                    RecordId::generate(RecordKind::RouteDecision),
                    Vec::new(),
                )
                .map_err(|error| error.to_string())?;
                self.recorded_next_visit = Some(next.clone());
                next
            };
            Ok(Some(RouteTargetSelection::with_next_visit(targets, next)))
        } else {
            Ok(Some(RouteTargetSelection::without_next_visit(
                BTreeSet::from([name("report")]),
            )))
        }
    }

    fn policy_targets(
        &mut self,
        summon: &Name,
        _activation: ActivationId,
        disposition: Disposition,
        targets: BTreeSet<Name>,
    ) -> Result<Option<RouteTargetSelection>, Self::Error> {
        self.policy_visits.push((summon.clone(), disposition));
        Ok(Some(RouteTargetSelection::without_next_visit(targets)))
    }

    fn skip(&mut self, _summon: &Name, _activation: ActivationId) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[test]
fn an_unselected_bounded_entry_does_not_create_a_skipped_policy_route() {
    let ritual = graph(
        r#"
[ritual]
name = "bounded"
entries = ["review", "unused"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]

[ritual.summon.unused]
command = ["true"]
policy.resolved = []
"#,
    );
    let mut decider = BoundedCycleDecider {
        first: Some(first_cycle_visit()),
        ..BoundedCycleDecider::default()
    };

    let traversal =
        traverse_bounded_routed(&ritual, &BTreeSet::from([name("review")]), &mut decider)
            .expect("an unselected entry is not a live policy route");

    assert_eq!(
        traversal.disposition(&name("unused")),
        Some(Disposition::Skipped)
    );
    assert!(
        !decider
            .policy_visits
            .contains(&(name("unused"), Disposition::Skipped))
    );
}

fn bounded_cycle() -> ValidatedRitual {
    graph(
        r#"
[ritual]
name = "bounded"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    )
}

#[test]
fn bounded_cycle_runs_an_acyclic_prefix_before_its_first_visit() {
    let ritual = graph(
        r#"
[ritual]
name = "bounded-prefix"
entries = ["prepare", "review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.prepare]
command = ["true"]

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    );
    let mut decider = BoundedCycleDecider {
        first: Some(first_cycle_visit()),
        ..BoundedCycleDecider::default()
    };

    let selected = BTreeSet::from([name("prepare"), name("review")]);
    let traversal = traverse_bounded_routed(&ritual, &selected, &mut decider)
        .expect("an acyclic entry and recurrent entry are visited in their own scopes");

    assert!(
        traversal
            .visits()
            .iter()
            .any(|visit| visit.summon() == &name("prepare"))
    );
    assert!(
        decider.contexts.iter().any(|context| {
            context.summon() == &name("review") && context.loop_visit().is_some()
        })
    );
}

#[test]
fn bounded_cycle_visit_order_is_total_for_infallible_callers() {
    let ritual = bounded_cycle();
    let reached: BTreeSet<_> = ritual.ritual().summons.keys().collect();
    let visitable = reached.clone();

    let (once, recurrent) =
        super::bounded_visit_orders::<std::convert::Infallible>(&ritual, &reached, &visitable)
            .expect("the validated bounded cycle has a stable per-visit order");

    let ordered: Vec<_> = once.iter().chain(&recurrent).copied().collect();
    let ordered_set: BTreeSet<_> = ordered.iter().copied().collect();
    assert_eq!(ordered_set, visitable);
    assert_eq!(ordered.len(), ordered_set.len());
    assert!(
        !recurrent.is_empty(),
        "the inferred cycle retains a visit scope"
    );
}

#[test]
fn bounded_traversal_refuses_a_missing_visit_scoped_policy_selection() {
    let ritual = bounded_cycle();
    let mut decider = BoundedCycleDecider {
        first: Some(first_cycle_visit()),
        omit_check_policy_target: true,
        ..BoundedCycleDecider::default()
    };

    let error = traverse_bounded_routed(&ritual, &BTreeSet::from([name("review")]), &mut decider)
        .expect_err("a bounded cycle cannot guess an absent persisted route decision");

    assert_eq!(
        error,
        TraversalError::RouteDecisionUnavailable(name("check"))
    );
}

#[test]
fn conflicting_next_visit_state_refuses_the_second_route_selection() {
    let ritual = bounded_cycle();
    let previous = first_cycle_visit();
    let next = || {
        LoopVisitRecord::next(
            RecordId::generate(RecordKind::LoopVisit),
            &previous,
            RecordId::generate(RecordKind::RouteDecision),
            Vec::new(),
        )
        .unwrap()
    };
    let first_next = next();
    let conflicting_next = next();
    let mut state = TraversalState {
        next_loop_visit: Some(first_next),
        ..TraversalState::default()
    };

    let result = apply_route_targets::<String>(
        &ritual,
        &name("check"),
        loop_scope_key(Some(&previous)),
        Some(&previous),
        RouteTargetSelection::with_next_visit(
            BTreeSet::from([name("review"), name("report")]),
            conflicting_next,
        ),
        &mut state,
    );

    assert_eq!(
        result,
        Err(TraversalError::RouteDecisionUnavailable(name("check")))
    );
}

#[test]
fn bounded_route_refuses_a_back_edge_without_its_next_visit() {
    let ritual = bounded_cycle();
    let mut decider = BoundedCycleDecider {
        first: Some(first_cycle_visit()),
        omit_check_next_visit: true,
        ..BoundedCycleDecider::default()
    };

    let error = traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut decider)
        .expect_err("admitting the back edge requires a corresponding LoopVisit");

    assert_eq!(
        error,
        TraversalError::RouteDecisionUnavailable(name("check"))
    );
}

#[test]
fn bounded_route_refuses_a_next_visit_that_does_not_follow_the_current_visit() {
    let ritual = bounded_cycle();
    let mut decider = BoundedCycleDecider {
        first: Some(first_cycle_visit()),
        recorded_next_visit: Some(first_cycle_visit()),
        ..BoundedCycleDecider::default()
    };

    let error = traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut decider)
        .expect_err("a selected back edge cannot jump to an unrelated visit");

    assert_eq!(
        error,
        TraversalError::RouteDecisionUnavailable(name("check"))
    );
}

#[test]
fn bounded_back_edge_refuses_a_next_visit_without_its_prior_visit() {
    let ritual = bounded_cycle();
    let mut state = TraversalState::default();
    let result = apply_route_targets::<String>(
        &ritual,
        &name("check"),
        loop_scope_key(None),
        None,
        RouteTargetSelection::with_next_visit(
            BTreeSet::from([name("review"), name("report")]),
            first_cycle_visit(),
        ),
        &mut state,
    );

    assert_eq!(
        result,
        Err(TraversalError::RouteDecisionUnavailable(name("check")))
    );
}

#[test]
fn an_acyclic_route_cannot_admit_a_recurrent_visit() {
    let ritual = graph(
        r#"
[ritual]
name = "acyclic"
entries = ["build"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.summon.build]
command = ["true"]
policy.resolved = ["report"]

[ritual.summon.report]
command = ["true"]
"#,
    );
    let mut state = TraversalState::default();

    let result = apply_route_targets::<String>(
        &ritual,
        &name("build"),
        loop_scope_key(None),
        None,
        RouteTargetSelection::with_next_visit(
            BTreeSet::from([name("report")]),
            first_cycle_visit(),
        ),
        &mut state,
    );

    assert_eq!(
        result,
        Err(TraversalError::RouteDecisionUnavailable(name("build")))
    );
}

#[test]
fn a_duplicate_loop_cursor_admission_is_idempotent() {
    let visit = first_cycle_visit();
    let mut cursors = BTreeMap::new();
    let mut ready = VecDeque::new();
    let mut known = BTreeSet::new();

    enqueue_loop_cursor(
        visit.clone(),
        None,
        &mut cursors,
        &mut ready,
        &mut known,
        false,
    );
    enqueue_loop_cursor(visit, None, &mut cursors, &mut ready, &mut known, false);

    assert_eq!(cursors.len(), 1);
    assert_eq!(ready.len(), 1);
    assert_eq!(known.len(), 1);
}

#[derive(Default)]
struct OverlapGate {
    report_started: AtomicBool,
    second_check_started: AtomicBool,
    second_check_finished: AtomicBool,
    overlapped: AtomicBool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CompletionFault {
    #[default]
    None,
    Duplicate,
    WrongSummon,
    Omitted,
}

struct EventedBoundedDecider {
    inner: BoundedCycleDecider,
    sender: Sender<(Name, ActivationId, Disposition)>,
    receiver: Receiver<(Name, ActivationId, Disposition)>,
    gate: Arc<OverlapGate>,
    completion_fault: CompletionFault,
    report_completes_first: bool,
    completion_order: Vec<Name>,
    pending_summons: BTreeSet<Name>,
}

impl EventedBoundedDecider {
    fn new(first: LoopVisitRecord) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            inner: BoundedCycleDecider {
                first: Some(first),
                ..BoundedCycleDecider::default()
            },
            sender,
            receiver,
            gate: Arc::new(OverlapGate::default()),
            completion_fault: CompletionFault::None,
            report_completes_first: true,
            completion_order: Vec::new(),
            pending_summons: BTreeSet::new(),
        }
    }

    fn with_completion_order(first: LoopVisitRecord, report_completes_first: bool) -> Self {
        let mut decider = Self::new(first);
        decider.report_completes_first = report_completes_first;
        decider
    }

    fn without_completion(first: LoopVisitRecord) -> Self {
        let mut decider = Self::new(first);
        decider.completion_fault = CompletionFault::Omitted;
        decider
    }

    fn with_duplicate_completion(first: LoopVisitRecord) -> Self {
        let mut decider = Self::new(first);
        decider.completion_fault = CompletionFault::Duplicate;
        decider
    }

    fn with_wrong_summon_completion(first: LoopVisitRecord) -> Self {
        let mut decider = Self::new(first);
        decider.completion_fault = CompletionFault::WrongSummon;
        decider
    }
}

impl ActivationDecider for EventedBoundedDecider {
    type Error = String;

    fn supports_bounded_cycles(&self) -> bool {
        true
    }

    fn supports_bounded_cycle_resume(&self) -> bool {
        true
    }

    fn first_loop_visit(&mut self, entry: &Name) -> Result<Option<LoopVisitRecord>, Self::Error> {
        self.inner.first_loop_visit(entry)
    }

    fn resumed_activation_in_visit(
        &mut self,
        summon: &Name,
        visit: &LoopVisitRecord,
    ) -> Option<ResumedActivation> {
        self.inner.resumed_activation_in_visit(summon, visit)
    }

    fn visit(&mut self, context: &ActivationContext) -> Result<(), Self::Error> {
        self.inner.visit(context)
    }

    fn decide(
        &mut self,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<Disposition, Self::Error> {
        self.inner.decide(summon, activation)
    }

    fn dispatch<'scope>(
        &mut self,
        scope: &'scope std::thread::Scope<'scope, '_>,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<DecisionDispatch, Self::Error>
    where
        Self: 'scope,
    {
        let disposition = self.inner.decide(summon, activation)?;
        let visit_ordinal = self
            .inner
            .contexts
            .iter()
            .rev()
            .find(|context| context.activation() == activation)
            .and_then(ActivationContext::loop_visit)
            .map(LoopVisitRecord::ordinal);
        let report_from_first_visit = summon.as_str() == "report" && visit_ordinal == Some(1);
        let check_from_second_visit = summon.as_str() == "check" && visit_ordinal == Some(2);
        let queued_for_completion = self.pending_summons.contains(summon);
        if !report_from_first_visit && !check_from_second_visit && !queued_for_completion {
            return Ok(DecisionDispatch::Settled(disposition));
        }
        if self.completion_fault == CompletionFault::Omitted {
            return Ok(DecisionDispatch::Pending);
        }

        let gate = Arc::clone(&self.gate);
        let sender = self.sender.clone();
        let duplicate_completion = self.completion_fault == CompletionFault::Duplicate;
        let reported_summon = if self.completion_fault == CompletionFault::WrongSummon {
            name("unexpected")
        } else {
            summon.clone()
        };
        let report_completes_first = self.report_completes_first;
        scope.spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(3);
            if queued_for_completion {
                // These fixture workers complete independently; the
                // coordinator test needs multiple pending jobs in one
                // recurrent batch, not another timing dependency.
            } else if report_from_first_visit {
                gate.report_started.store(true, Ordering::SeqCst);
                while !gate.second_check_started.load(Ordering::SeqCst) && Instant::now() < deadline
                {
                    std::thread::yield_now();
                }
                if gate.second_check_started.load(Ordering::SeqCst)
                    && !gate.second_check_finished.load(Ordering::SeqCst)
                {
                    gate.overlapped.store(true, Ordering::SeqCst);
                }
                if !report_completes_first {
                    while !gate.second_check_finished.load(Ordering::SeqCst)
                        && Instant::now() < deadline
                    {
                        std::thread::yield_now();
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            } else {
                gate.second_check_started.store(true, Ordering::SeqCst);
                while !gate.report_started.load(Ordering::SeqCst) && Instant::now() < deadline {
                    std::thread::yield_now();
                }
                if gate.report_started.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                gate.second_check_finished.store(true, Ordering::SeqCst);
            }
            let completion = (reported_summon, activation, disposition);
            let _ = sender.send(completion.clone());
            if duplicate_completion {
                let _ = sender.send(completion);
            }
        });
        Ok(DecisionDispatch::Pending)
    }

    fn receive_completion(
        &mut self,
    ) -> Result<Option<(Name, ActivationId, Disposition)>, Self::Error> {
        if self.completion_fault == CompletionFault::Omitted {
            return Ok(None);
        }
        let completion = self
            .receiver
            .recv_timeout(Duration::from_secs(4))
            .map(Some)
            .map_err(|error| format!("test worker completion was not received: {error}"))?;
        if let Some((summon, _, _)) = &completion {
            self.completion_order.push(summon.clone());
        }
        Ok(completion)
    }

    fn max_in_flight(&self) -> usize {
        2
    }

    fn policy_targets_in_visit(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        disposition: Disposition,
        targets: BTreeSet<Name>,
        visit: &LoopVisitRecord,
    ) -> Result<Option<RouteTargetSelection>, Self::Error> {
        self.inner
            .policy_targets_in_visit(summon, activation, disposition, targets, visit)
    }

    fn skip(&mut self, summon: &Name, activation: ActivationId) -> Result<(), Self::Error> {
        self.inner.skip(summon, activation)
    }
}

#[test]
fn bounded_traversal_repeats_the_scoped_body_and_keeps_exit_visits_in_each_iteration() {
    let ritual = graph(
        r#"
[ritual]
name = "bounded"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    );
    let mut decider = BoundedCycleDecider {
        first: Some(first_cycle_visit()),
        ..BoundedCycleDecider::default()
    };

    let traversal = traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut decider).unwrap();

    assert_eq!(traversal.visits().len(), 6);
    let entry_visits: Vec<_> = traversal
        .visits()
        .iter()
        .filter(|visit| visit.summon().as_str() == "review")
        .collect();
    assert_eq!(entry_visits.len(), 2);
    assert_ne!(entry_visits[0].loop_visit(), entry_visits[1].loop_visit());
    let report_visits: Vec<_> = traversal
        .visits()
        .iter()
        .filter(|visit| visit.summon().as_str() == "report")
        .collect();
    assert_eq!(report_visits.len(), 2);
    assert_ne!(report_visits[0].loop_visit(), report_visits[1].loop_visit());
    for report in &report_visits {
        assert!(
            entry_visits
                .iter()
                .any(|entry| entry.loop_visit() == report.loop_visit()),
            "each report retains the exact cycle visit whose path admitted it"
        );
    }
    let check_visits: Vec<_> = traversal
        .visits()
        .iter()
        .filter(|visit| visit.summon().as_str() == "check")
        .collect();
    assert_eq!(check_visits.len(), 2);
    for check in check_visits {
        assert!(
            entry_visits
                .iter()
                .any(|entry| entry.loop_visit() == check.loop_visit())
        );
    }
    let second_origin = decider
        .contexts
        .iter()
        .find(|context| {
            context.summon().as_str() == "review" && context.loop_visit().unwrap().ordinal() == 2
        })
        .unwrap()
        .origin();
    assert!(matches!(
        second_origin,
        ActivationOrigin::IncomingEdges(edges)
            if edges.iter().any(|edge| edge.producer().as_str() == "check"
                && edge.activated()
                && edge.source_activation().is_some())
    ));
}

#[test]
fn a_side_branch_remains_in_flight_while_the_recurrent_visit_advances() {
    let ritual = graph(
        r#"
[ritual]
name = "bounded-overlap"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    );
    let mut decider = EventedBoundedDecider::new(first_cycle_visit());

    let traversal = traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut decider).unwrap();

    assert_eq!(traversal.visits().len(), 6);
    assert!(
        decider.gate.overlapped.load(Ordering::SeqCst),
        "the first-visit report was still pending when the second-visit check ran"
    );
}

#[test]
fn recurrent_cursor_requeues_a_partially_dispatched_parallel_batch() {
    let ritual = graph(
        r#"
[ritual]
name = "bounded-parallel-batch"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["left", "middle", "right"]

[ritual.summon.left]
command = ["true"]
after = ["review"]
policy.resolved = ["check"]

[ritual.summon.middle]
command = ["true"]
after = ["review"]
policy.resolved = ["check"]

[ritual.summon.right]
command = ["true"]
after = ["review"]
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
after = ["left", "middle", "right"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    );
    let mut decider = EventedBoundedDecider::new(first_cycle_visit());
    decider.pending_summons = BTreeSet::from([name("left"), name("middle"), name("right")]);

    let traversal = traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut decider)
        .expect("the coordinator requeues and drains a partially dispatched batch");

    for summon in ["left", "middle", "right"] {
        assert_eq!(
            traversal
                .visits()
                .iter()
                .filter(|visit| visit.summon() == &name(summon))
                .count(),
            2,
            "each recurrent batch member runs once per admitted visit"
        );
    }
    assert!(decider.completion_order.len() >= 6);
}

#[test]
fn recurrence_projection_is_independent_of_worker_completion_order() {
    let ritual = graph(
        r#"
[ritual]
name = "bounded-completion-order"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    );

    let mut report_first = EventedBoundedDecider::with_completion_order(first_cycle_visit(), true);
    let report_first_traversal =
        traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut report_first).unwrap();
    let mut check_first = EventedBoundedDecider::with_completion_order(first_cycle_visit(), false);
    let check_first_traversal =
        traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut check_first).unwrap();

    let semantic_projection = |traversal: &Traversal, decider: &EventedBoundedDecider| {
        let ordinals: BTreeMap<_, _> = decider
            .inner
            .contexts
            .iter()
            .filter_map(|context| {
                context
                    .loop_visit()
                    .map(|visit| (context.activation(), visit.ordinal()))
            })
            .collect();
        traversal
            .visits()
            .iter()
            .map(|visit| {
                (
                    visit.summon().clone(),
                    visit.disposition(),
                    ordinals.get(&visit.activation()).copied(),
                )
            })
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        semantic_projection(&report_first_traversal, &report_first),
        semantic_projection(&check_first_traversal, &check_first),
        "opposite completion orders preserve the same visit and terminal projection"
    );
    assert_eq!(
        report_first
            .inner
            .policy_visits
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>(),
        check_first
            .inner
            .policy_visits
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>(),
        "the coordinator applies the same policy decisions regardless of completion order"
    );
    assert!(
        report_first.gate.overlapped.load(Ordering::SeqCst)
            && check_first.gate.overlapped.load(Ordering::SeqCst),
        "both orderings exercise actual cross-visit overlap"
    );
    assert_eq!(
        report_first.completion_order,
        [name("report"), name("check")],
        "the first run actually observes the earlier side branch complete first"
    );
    assert_eq!(
        check_first.completion_order,
        [name("check"), name("report")],
        "the second run actually observes the later recurrence branch complete first"
    );
}

#[test]
fn a_pending_worker_without_a_completion_stops_the_coordinator() {
    let ritual = graph(
        r#"
[ritual]
name = "bounded-missing-completion"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    );
    let mut decider = EventedBoundedDecider::without_completion(first_cycle_visit());

    assert_eq!(
        traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut decider),
        Err(TraversalError::DecisionCompletionUnavailable),
        "the coordinator fails closed instead of routing or hanging on an unreported worker"
    );
}

#[test]
fn a_duplicate_late_worker_completion_is_rejected_not_applied_twice() {
    let ritual = graph(
        r#"
[ritual]
name = "bounded-duplicate-completion"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    );
    let mut decider = EventedBoundedDecider::with_duplicate_completion(first_cycle_visit());

    let error = traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut decider)
        .expect_err("the second notification cannot claim a completion twice");

    assert!(matches!(
        error,
        TraversalError::UnexpectedDecisionCompletion(_)
    ));
}

#[test]
fn a_worker_completion_with_the_wrong_summon_is_rejected() {
    let ritual = bounded_cycle();
    let mut decider = EventedBoundedDecider::with_wrong_summon_completion(first_cycle_visit());

    let error = traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut decider)
        .expect_err("a worker cannot complete a different Summon than it was assigned");

    assert!(matches!(
        error,
        TraversalError::UnexpectedDecisionCompletion(_)
    ));
}

#[test]
fn bounded_cycle_uses_the_serial_cursor_path_without_a_thread_scope() {
    let ritual = bounded_cycle();
    let selected = BTreeSet::from([name("review")]);
    let mut decider = BoundedCycleDecider {
        first: Some(first_cycle_visit()),
        ..BoundedCycleDecider::default()
    };

    let traversal = super::traverse_inner(&ritual, &selected, None, true, true, None, &mut decider)
        .expect("the serial fallback follows the same bounded recurrence rules");

    assert_eq!(traversal.visits().len(), 6);
    assert_eq!(
        traversal
            .visits()
            .iter()
            .filter(|visit| visit.summon() == &name("review"))
            .count(),
        2
    );
}

#[test]
fn bounded_cycle_refusals_cover_prefix_serial_and_evented_visit_admission() {
    let prefix = graph(
        r#"
[ritual]
name = "bounded-prefix-refusal"
entries = ["prepare", "review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.prepare]
command = ["true"]

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    );
    let selected = BTreeSet::from([name("prepare"), name("review")]);
    let mut prefix_refusal = BoundedCycleDecider {
        first: Some(first_cycle_visit()),
        refuse_visit: Some(name("prepare")),
        ..BoundedCycleDecider::default()
    };
    assert_eq!(
        traverse_bounded_routed(&prefix, &selected, &mut prefix_refusal),
        Err(TraversalError::Decision("fixture visit refusal".to_owned()))
    );

    let ritual = bounded_cycle();
    let mut serial_refusal = BoundedCycleDecider {
        first: Some(first_cycle_visit()),
        refuse_visit: Some(name("review")),
        ..BoundedCycleDecider::default()
    };
    assert_eq!(
        super::traverse_inner(
            &ritual,
            &BTreeSet::new(),
            None,
            true,
            true,
            None,
            &mut serial_refusal,
        ),
        Err(TraversalError::Decision("fixture visit refusal".to_owned()))
    );

    let mut evented_refusal = EventedBoundedDecider::new(first_cycle_visit());
    evented_refusal.inner.refuse_visit = Some(name("review"));
    assert_eq!(
        traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut evented_refusal),
        Err(TraversalError::Decision("fixture visit refusal".to_owned()))
    );
}

#[test]
fn bounded_cycle_does_not_route_a_disposition_without_authority() {
    let ritual = graph(
        r#"
[ritual]
name = "no-routing-authority"
entries = ["build"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.summon.build]
command = ["true"]
policy.resolved = ["report"]

[ritual.summon.report]
command = ["true"]
"#,
    );
    let mut decider = BoundedCycleDecider {
        no_routing_for: Some(name("build")),
        ..BoundedCycleDecider::default()
    };

    let traversal = traverse_routed(&ritual, &BTreeSet::new(), &mut decider)
        .expect("an unobserved routing disposition creates no successor obligation");

    let report = traversal
        .visits()
        .iter()
        .find(|visit| visit.summon() == &name("report"))
        .expect("unselected Summons remain visible as skipped visits");
    assert_eq!(report.disposition(), Disposition::Skipped);
    assert!(!report.attempted());
}

#[test]
fn bounded_cycle_refuses_a_first_visit_that_is_not_ordinal_one() {
    let ritual = bounded_cycle();
    let first = first_cycle_visit();
    let second = LoopVisitRecord::next(
        RecordId::generate(RecordKind::LoopVisit),
        &first,
        RecordId::generate(RecordKind::RouteDecision),
        Vec::new(),
    )
    .unwrap();
    let mut decider = BoundedCycleDecider {
        first: Some(second),
        ..BoundedCycleDecider::default()
    };

    assert_eq!(
        traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut decider),
        Err(TraversalError::LoopVisitUnavailable(name("review")))
    );
}

#[test]
fn routed_resume_rejects_a_prior_name_outside_the_graph() {
    let ritual = bounded_cycle();
    let prior = BTreeMap::from([(
        name("not_a_summon"),
        ResumedActivation::new(
            ActivationId::generate(),
            ActivationOrigin::Entry {
                selected: true,
                selection: EntrySelectionSource::Explicit,
            },
            None,
        ),
    )]);
    let mut decider = BoundedCycleDecider::default();

    assert_eq!(
        traverse_routed_resuming(&ritual, &BTreeSet::new(), &prior, &mut decider),
        Err(TraversalError::UnknownPriorActivation(name("not_a_summon")))
    );
}

#[test]
fn bounded_resume_rejects_a_skipped_disposition_for_an_eligible_visit() {
    let ritual = bounded_cycle();
    let first = first_cycle_visit();
    let mut initial = BoundedCycleDecider {
        first: Some(first.clone()),
        ..BoundedCycleDecider::default()
    };
    let _ = traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut initial).unwrap();
    let review = initial
        .contexts
        .iter()
        .find(|context| context.summon() == &name("review") && context.loop_visit() == Some(&first))
        .expect("the first recurrent visit retains the selected entry origin");
    let resumed = ResumedActivation::new(
        review.activation(),
        review.origin().clone(),
        Some(Disposition::Skipped),
    );
    let mut decider = BoundedCycleDecider {
        first: Some(first.clone()),
        resumed: BTreeMap::from([((name("review"), *first.id().as_uuid().as_bytes()), resumed)]),
        ..BoundedCycleDecider::default()
    };

    assert_eq!(
        traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut decider),
        Err(TraversalError::ResumeDispositionMismatch(name("review")))
    );
}

struct EmptyBatchDecider;

impl ActivationDecider for EmptyBatchDecider {
    type Error = std::convert::Infallible;

    fn decide(
        &mut self,
        _summon: &Name,
        _activation: ActivationId,
    ) -> Result<Disposition, Self::Error> {
        Ok(Disposition::Resolved)
    }

    fn skip(&mut self, _summon: &Name, _activation: ActivationId) -> Result<(), Self::Error> {
        Ok(())
    }

    fn decide_batch(
        &mut self,
        _activations: &[(Name, ActivationId)],
    ) -> Result<Vec<Disposition>, Self::Error> {
        Ok(Vec::new())
    }
}

#[test]
fn traversal_refuses_a_decider_that_returns_a_short_batch() {
    let ritual = graph(
        r#"
[ritual]
name = "short-batch"
entries = ["build"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.summon.build]
command = ["true"]
"#,
    );
    let mut decider = EmptyBatchDecider;

    assert_eq!(
        traverse(&ritual, &BTreeSet::new(), &mut decider),
        Err(TraversalError::DecisionCountMismatch {
            expected: 1,
            actual: 0,
        })
    );
}

#[test]
fn bounded_routed_resume_preserves_first_visit_identity_and_admitted_next_visit() {
    let ritual = graph(
        r#"
[ritual]
name = "bounded"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    );
    let first = first_cycle_visit();
    let mut initial = BoundedCycleDecider {
        first: Some(first.clone()),
        ..BoundedCycleDecider::default()
    };
    let original = traverse_bounded_routed(&ritual, &BTreeSet::new(), &mut initial).unwrap();
    let next = initial
        .recorded_next_visit
        .clone()
        .expect("the first visit durably admits its successor visit");
    let first_activation_ids: BTreeSet<_> = original
        .visits()
        .iter()
        .filter(|visit| visit.loop_visit() == Some(first.id()))
        .map(super::Visit::activation)
        .collect();
    let resumed: BTreeMap<_, _> = initial
        .contexts
        .iter()
        .filter(|context| context.loop_visit() == Some(&first))
        .map(|context| {
            (
                (context.summon().clone(), *first.id().as_uuid().as_bytes()),
                ResumedActivation::new(
                    context.activation(),
                    context.origin().clone(),
                    Some(Disposition::Resolved),
                ),
            )
        })
        .collect();
    assert_eq!(
        resumed.len(),
        3,
        "each settled first-visit Activation is scoped"
    );

    let mut continuation = BoundedCycleDecider {
        first: Some(first.clone()),
        resumed,
        recorded_next_visit: Some(next.clone()),
        ..BoundedCycleDecider::default()
    };
    let replayed = traverse_bounded_routed_resuming(
        &ritual,
        &BTreeSet::new(),
        &BTreeMap::new(),
        &mut continuation,
    )
    .expect("resume accepts the persisted visit lineage and target set");

    let replayed_first: BTreeSet<_> = replayed
        .visits()
        .iter()
        .filter(|visit| visit.loop_visit() == Some(first.id()))
        .map(super::Visit::activation)
        .collect();
    assert_eq!(replayed_first, first_activation_ids);
    assert!(replayed.visits().iter().any(|visit| {
        visit.summon() == &name("review") && visit.loop_visit() == Some(next.id())
    }));
    assert_eq!(
        continuation
            .recorded_next_visit
            .as_ref()
            .map(LoopVisitRecord::id),
        Some(next.id()),
        "replay reuses the already-admitted next LoopVisit instead of minting another"
    );
}

#[test]
fn bounded_routed_resume_refuses_unknown_prior_and_missing_cycle_authority() {
    let ritual = graph(
        r#"
[ritual]
name = "bounded"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["check"]

[ritual.summon.check]
command = ["true"]
policy.resolved = ["review", "report"]

[ritual.summon.report]
command = ["true"]
"#,
    );

    let unknown = BTreeMap::from([(
        name("not_a_summon"),
        ResumedActivation::new(
            ActivationId::generate(),
            ActivationOrigin::Entry {
                selected: true,
                selection: EntrySelectionSource::AutomaticSoleEntry,
            },
            Some(Disposition::Resolved),
        ),
    )]);
    assert_eq!(
        traverse_bounded_routed_resuming(
            &ritual,
            &BTreeSet::new(),
            &unknown,
            &mut BoundedCycleDecider::default(),
        )
        .unwrap_err(),
        TraversalError::UnknownPriorActivation(name("not_a_summon"))
    );

    let missing_visit = traverse_bounded_routed_resuming(
        &ritual,
        &BTreeSet::new(),
        &BTreeMap::new(),
        &mut BoundedCycleDecider::default(),
    )
    .unwrap_err();
    assert_eq!(
        missing_visit,
        TraversalError::LoopVisitUnavailable(name("review")),
        "resume requires the recorded first visit that anchors its cycle lineage"
    );

    let unsupported = traverse_bounded_routed_resuming(
        &ritual,
        &BTreeSet::new(),
        &BTreeMap::new(),
        &mut Tabulated::default(),
    )
    .unwrap_err();
    assert!(matches!(
        unsupported,
        TraversalError::UnsupportedExecution(UnsupportedExecution::BoundedCycle(entry))
            if entry == name("review")
    ));
}

/// Which of a decider's two answers refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refuses {
    Nothing,
    Deciding,
    Skipping,
}

/// A decider that answers from a table and records what it was asked, so a
/// traversal's rules can be tested without a process.
///
/// It is one type rather than three so that `traverse` is instantiated once
/// for it: a generic function's coverage is measured per instantiation, and
/// three near-identical doubles would each leave the others' paths
/// unmeasured.
#[derive(Debug)]
struct Tabulated {
    answers: BTreeMap<String, Disposition>,
    refuses: Refuses,
    decided: Vec<String>,
    skipped: Vec<String>,
    contexts: Vec<ActivationContext>,
    lifecycle: Vec<(String, &'static str)>,
    replayed: Vec<String>,
    routes: BTreeMap<String, BTreeSet<Name>>,
}

impl Default for Tabulated {
    fn default() -> Self {
        Self {
            answers: BTreeMap::new(),
            refuses: Refuses::Nothing,
            decided: Vec::new(),
            skipped: Vec::new(),
            contexts: Vec::new(),
            lifecycle: Vec::new(),
            replayed: Vec::new(),
            routes: BTreeMap::new(),
        }
    }
}

impl Tabulated {
    fn answering(pairs: &[(&str, Disposition)]) -> Self {
        Self {
            answers: pairs
                .iter()
                .map(|(name, disposition)| ((*name).to_owned(), *disposition))
                .collect(),
            ..Self::default()
        }
    }

    fn refusing(refuses: Refuses) -> Self {
        Self {
            // Deciding the entry as failed is what makes the traversal
            // reach a skip at all, so a skip-refusing decider has something
            // to refuse.
            answers: BTreeMap::from([("build".to_owned(), Disposition::ExecutionFailed)]),
            refuses,
            ..Self::default()
        }
    }

    fn routing(mut self, routes: &[(&str, &[&str])]) -> Self {
        self.routes = routes
            .iter()
            .map(|(summon, targets)| {
                (
                    (*summon).to_owned(),
                    targets.iter().map(|target| name(target)).collect(),
                )
            })
            .collect();
        self
    }
}

const REFUSED: &str = "the decider refused";

impl ActivationDecider for Tabulated {
    type Error = String;

    fn visit(&mut self, context: &ActivationContext) -> Result<(), Self::Error> {
        self.contexts.push(context.clone());
        self.lifecycle
            .push((context.summon().as_str().to_owned(), "visit"));
        Ok(())
    }

    fn decide(
        &mut self,
        summon: &Name,
        _activation: ActivationId,
    ) -> Result<Disposition, Self::Error> {
        self.lifecycle.push((summon.as_str().to_owned(), "decide"));
        if self.refuses == Refuses::Deciding {
            return Err(REFUSED.to_owned());
        }
        self.decided.push(summon.as_str().to_owned());
        Ok(self
            .answers
            .get(summon.as_str())
            .copied()
            .unwrap_or(Disposition::Resolved))
    }

    fn skip(&mut self, summon: &Name, _activation: ActivationId) -> Result<(), Self::Error> {
        self.lifecycle.push((summon.as_str().to_owned(), "skip"));
        if self.refuses == Refuses::Skipping {
            return Err(REFUSED.to_owned());
        }
        self.skipped.push(summon.as_str().to_owned());
        Ok(())
    }

    fn route_targets(
        &mut self,
        summon: &Name,
        _activation: ActivationId,
        _disposition: Disposition,
    ) -> Result<Option<BTreeSet<Name>>, Self::Error> {
        Ok(self.routes.get(summon.as_str()).cloned())
    }

    fn replay(
        &mut self,
        summon: &Name,
        _activation: ActivationId,
        _disposition: Disposition,
    ) -> Result<(), Self::Error> {
        self.lifecycle.push((summon.as_str().to_owned(), "replay"));
        self.replayed.push(summon.as_str().to_owned());
        Ok(())
    }
}

const CHAIN: &str = concat!(
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"chain\"\nentries = [\"build\"]\n\n",
    "[ritual.summon.build]\ncommand = [\"make\"]\n",
    "slots.out = { path = \"/dist\", kind = \"tree\" }\n\n",
    "[ritual.summon.test]\ncommand = [\"test\"]\n",
    "input = [{ from = \"build.out\", target = \"/app\", access = \"read\" }]\n\n",
    "[ritual.summon.report]\ncommand = [\"report\"]\nafter = [\"test\"]\n",
);

/// What an invocation must have in place is decided by what it can reach,
/// and an unselected branch is not reachable.
///
/// The reach is the selection plus the declared edges beneath it, taken
/// without regard to which successors a policy would route: what a
/// disposition will be is not known before the traversal, and the caller
/// asking this is asking *before* it.
#[test]
fn the_reach_of_a_selection_stops_at_the_branches_it_did_not_choose() {
    let forked = concat!(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"forked\"\nentries = [\"observe\", \"build\"]\n\n",
        "[ritual.summon.observe]\ncommand = [\"look\"]\n",
        "slots.out = { path = \"/o\", kind = \"tree\" }\n\n",
        "[ritual.summon.build]\ncommand = [\"make\"]\n",
        "slots.out = { path = \"/b\", kind = \"tree\" }\n\n",
        "[ritual.summon.package]\ncommand = [\"pack\"]\n",
        "input = [{ from = \"build.out\", target = \"/b\", access = \"read\" }]\n",
    );
    let built = graph(forked);

    assert_eq!(
        reachable_from(&built, &BTreeSet::from([name("observe")])),
        BTreeSet::from([&name("observe")]),
        "a selection reaches its own entry and nothing the other branch declares"
    );
    assert_eq!(
        reachable_from(&built, &BTreeSet::from([name("build")])),
        BTreeSet::from([&name("build"), &name("package")]),
        "and everything the declared edges put beneath it, however it resolves"
    );

    // A single-entry Ritual needs no selection, exactly as the traversal
    // needs none, because the reach is resolved by the traversal's own rule.
    assert_eq!(
        reachable_from(&graph(CHAIN), &BTreeSet::new()),
        BTreeSet::from([&name("build"), &name("test"), &name("report")])
    );

    // A selection this Ritual does not offer, and an absent selection where
    // one is mandatory, both reach nothing: the traversal that follows is
    // about to refuse the invocation by name, and arranging capabilities
    // for it would be arranging for a refusal.
    assert!(reachable_from(&built, &BTreeSet::from([name("absent")])).is_empty());
    assert!(reachable_from(&built, &BTreeSet::new()).is_empty());
}

#[test]
fn a_chain_is_walked_in_dependency_order_one_activation_at_a_time() {
    let mut decider = Tabulated::default();
    let traversal = traverse(&graph(CHAIN), &BTreeSet::new(), &mut decider).unwrap();

    assert_eq!(decider.decided, ["build", "test", "report"]);
    assert_eq!(decider.skipped, [] as [std::string::String; 0]);
    assert_eq!(
        traversal.attempted(),
        [&name("build"), &name("test"), &name("report")]
    );
    for visit in traversal.visits() {
        assert_eq!(visit.disposition(), Disposition::Resolved);
        assert!(visit.attempted());
    }

    // Every visit is its own independently created Activation, and no
    // identity is derived from another.
    let identities: BTreeSet<_> = traversal.visits().iter().map(Visit::activation).collect();
    assert_eq!(identities.len(), 3);
    assert_eq!(
        traversal.disposition(&name("test")),
        Some(Disposition::Resolved)
    );
    assert_eq!(traversal.disposition(&name("absent")), None);
    assert!(format!("{traversal:?}").contains("Traversal"));
    assert_eq!(traversal.clone(), traversal);
}

#[test]
fn unsupported_execution_semantics_are_refused_before_any_decider_hook() {
    let cases = [
        (
            "an ordered route",
            concat!(
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"routed\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\ncommand = [\"make\"]\n",
                "route = [{ when = \"otherwise\", to = [\"report\"] }]\n\n",
                "[ritual.summon.report]\ncommand = [\"report\"]\nafter = [\"build\"]\n",
            ),
            UnsupportedExecution::Route(name("build")),
        ),
        (
            "a bounded visit cycle",
            concat!(
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"cycle\"\nentries = [\"build\"]\n\n",
                "[ritual.argument.rounds]\nkind = \"json\"\n",
                "shape = { type = \"integer\", min = 1, max = 4 }\ndefault = 3\n\n",
                "[ritual.summon.build]\ncommand = [\"true\"]\n",
                "max_visits = { from = \"invocation.rounds\" }\n",
                "policy.resolved = [\"build\"]\n",
            ),
            UnsupportedExecution::BoundedCycle(name("build")),
        ),
        (
            "a typed value from a prior Summon",
            concat!(
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"typed-input\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\ncommand = [\"make\"]\n",
                "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
                "slots.result = { path = \"/out/result.json\", kind = \"json\", shape = { type = \"enum\", values = [\"ok\"] } }\n\n",
                "[ritual.summon.consume]\ncommand = [\"consume\"]\n",
                "input = [{ from = \"build.result\", env = \"RESULT\" }]\n",
            ),
            UnsupportedExecution::TypedInput(name("consume")),
        ),
    ];

    for (label, body, expected) in cases {
        let ritual = graph(body);
        let mut decider = Tabulated::default();
        assert_eq!(
            unsupported_execution(&ritual, &BTreeSet::from([name("build")])),
            Some(expected.clone()),
            "preflight identifies {label}"
        );
        match &expected {
            UnsupportedExecution::Route(_) => {
                assert_eq!(
                    unsupported_execution_routed(&ritual, &BTreeSet::from([name("build")])),
                    None,
                    "the routed scheduler accepts the acyclic route"
                );
                assert_eq!(
                    unsupported_execution_bounded_routed(&ritual, &BTreeSet::from([name("build")])),
                    None,
                    "the bounded routed scheduler accepts an acyclic route"
                );
            }
            UnsupportedExecution::BoundedCycle(_) => {
                assert_eq!(
                    unsupported_execution_routed(&ritual, &BTreeSet::from([name("build")])),
                    Some(expected.clone()),
                    "the acyclic router refuses bounded recurrence"
                );
                assert_eq!(
                    unsupported_execution_bounded_routed(&ritual, &BTreeSet::from([name("build")])),
                    None,
                    "the bounded routed scheduler accepts the bounded cycle"
                );
            }
            UnsupportedExecution::TypedInput(_) => {
                assert_eq!(
                    expected.to_string(),
                    "Summon 'consume' uses typed input delivery"
                );
                assert_eq!(
                    unsupported_execution_routed(&ritual, &BTreeSet::from([name("build")])),
                    Some(expected.clone()),
                    "the routed scheduler still refuses an unsupported typed source"
                );
                assert_eq!(
                    unsupported_execution_bounded_routed(&ritual, &BTreeSet::from([name("build")])),
                    Some(expected.clone()),
                    "the bounded router also refuses an unsupported typed source"
                );
            }
        }
        assert!(matches!(
            traverse(&ritual, &BTreeSet::from([name("build")]), &mut decider),
            Err(TraversalError::UnsupportedExecution(actual)) if actual == expected
        ));
        assert!(decider.lifecycle.is_empty(), "{label} reached a hook");
        assert!(
            decider.contexts.is_empty(),
            "{label} admitted an Activation"
        );
    }
}

#[test]
fn invocation_typed_environment_is_supported_and_invocation_stdin_fails_static_validation() {
    let typed_env = graph(concat!(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"typed-env\"\nentries = [\"build\"]\n\n",
        "[ritual.argument.tier]\nkind = \"json\"\n",
        "shape = { type = \"enum\", values = [\"high\"] }\ndefault = \"high\"\n\n",
        "[ritual.summon.build]\ncommand = [\"make\"]\n",
        "input = [{ from = \"invocation.tier\", env = \"TIER\" }]\n",
    ));
    assert_eq!(
        unsupported_execution(&typed_env, &BTreeSet::from([name("build")])),
        None
    );
    let mut decider = Tabulated::default();
    assert!(traverse(&typed_env, &BTreeSet::from([name("build")]), &mut decider).is_ok());
    assert_eq!(decider.decided, ["build"]);

    let stdin_document = format!(
        "giwri_schema = \"0.5.1\"\n\n{}",
        concat!(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"typed-stdin\"\nentries = [\"build\"]\n\n",
            "[ritual.argument.prompt]\nkind = \"json\"\ndefault = \"hello\"\n\n",
            "[ritual.summon.build]\ncommand = [\"make\"]\n",
            "stdin = { from = \"invocation.prompt\" }\n",
        )
    );
    let error = ValidatedRitual::validate(
        RitualDocument::parse(&stdin_document)
            .expect("the authored document parses before semantic validation")
            .ritual,
    )
    .expect_err("invocation JSON cannot satisfy immutable-file stdin");
    assert!(
        error
            .to_string()
            .contains("stdin requires a value statically proven to be one immutable file"),
        "{error}"
    );
}

#[test]
fn an_unknown_pending_outcome_does_not_guess_successor_routing() {
    struct UnknownOutcome;

    impl ActivationDecider for UnknownOutcome {
        type Error = std::convert::Infallible;

        fn decide(&mut self, _: &Name, _: ActivationId) -> Result<Disposition, Self::Error> {
            Ok(Disposition::ExecutionFailed)
        }

        fn disposition_for_routing(
            &mut self,
            summon: &Name,
            _: ActivationId,
            disposition: Disposition,
        ) -> Option<Disposition> {
            (summon.as_str() != "build").then_some(disposition)
        }

        fn skip(&mut self, _: &Name, _: ActivationId) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    let ritual = graph(concat!(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"unknown-outcome\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
        "policy.execution_failed = [\"diagnose\"]\n\n",
        "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
    ));

    let traversal = traverse(&ritual, &BTreeSet::new(), &mut UnknownOutcome).unwrap();

    assert_eq!(traversal.attempted(), [&name("build")]);
    assert_eq!(
        traversal.disposition(&name("diagnose")),
        Some(Disposition::Skipped)
    );
}

#[test]
fn synchronous_deciders_use_the_settled_dispatch_fallback() {
    struct Synchronous;

    impl ActivationDecider for Synchronous {
        type Error = std::convert::Infallible;

        fn decide(&mut self, _: &Name, _: ActivationId) -> Result<Disposition, Self::Error> {
            Ok(Disposition::Resolved)
        }

        fn skip(&mut self, _: &Name, _: ActivationId) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    std::thread::scope(|scope| {
        let mut decider = Synchronous;
        assert_eq!(
            decider.dispatch(scope, &name("build"), ActivationId::generate()),
            Ok(DecisionDispatch::Settled(Disposition::Resolved))
        );
        assert_eq!(decider.receive_completion(), Ok(None));
    });
}

#[test]
fn resuming_replays_settled_identity_and_allocates_new_downstream_visits() {
    let ritual = graph(CHAIN);
    let mut first_decider = Tabulated::default();
    let first = traverse(&ritual, &BTreeSet::new(), &mut first_decider).unwrap();
    let build_origin = first_decider
        .contexts
        .iter()
        .find(|context| context.summon().as_str() == "build")
        .unwrap()
        .origin()
        .clone();
    let build_activation = first
        .visits()
        .iter()
        .find(|visit| visit.summon().as_str() == "build")
        .unwrap()
        .activation();
    let prior = BTreeMap::from([(
        name("build"),
        ResumedActivation::new(build_activation, build_origin, Some(Disposition::Resolved)),
    )]);

    let mut resumed_decider = Tabulated::default();
    let resumed =
        traverse_resuming(&ritual, &BTreeSet::new(), &prior, &mut resumed_decider).unwrap();

    let resumed_build = resumed
        .visits()
        .iter()
        .find(|visit| visit.summon().as_str() == "build")
        .unwrap();
    assert_eq!(resumed_build.activation(), build_activation);
    assert_eq!(resumed_build.disposition(), Disposition::Resolved);
    assert_eq!(resumed_decider.replayed, ["build"]);
    assert_eq!(resumed_decider.decided, ["test", "report"]);
    assert_ne!(
        resumed
            .visits()
            .iter()
            .find(|visit| visit.summon().as_str() == "test")
            .unwrap()
            .activation(),
        build_activation
    );
}

#[test]
fn resuming_refuses_when_the_pinned_graph_changes_an_activation_origin() {
    let prior = BTreeMap::from([(
        name("build"),
        ResumedActivation::new(
            ActivationId::generate(),
            ActivationOrigin::Entry {
                selected: false,
                selection: EntrySelectionSource::AutomaticSoleEntry,
            },
            None,
        ),
    )]);
    let error = traverse_resuming(
        &graph(CHAIN),
        &BTreeSet::new(),
        &prior,
        &mut Tabulated::default(),
    )
    .unwrap_err();
    assert_eq!(error, TraversalError::ResumeOriginMismatch(name("build")));
}

#[test]
fn resuming_rejects_unknown_prior_names_and_inconsistent_recorded_fates() {
    let ritual = graph(CHAIN);
    let unknown = BTreeMap::from([(
        name("not_a_summon"),
        ResumedActivation::new(
            ActivationId::generate(),
            ActivationOrigin::Entry {
                selected: true,
                selection: EntrySelectionSource::AutomaticSoleEntry,
            },
            None,
        ),
    )]);
    assert_eq!(
        traverse_resuming(
            &ritual,
            &BTreeSet::new(),
            &unknown,
            &mut Tabulated::default()
        )
        .unwrap_err(),
        TraversalError::UnknownPriorActivation(name("not_a_summon"))
    );

    let mut completed = Tabulated::default();
    let settled = traverse(&ritual, &BTreeSet::new(), &mut completed).unwrap();
    let build = settled
        .visits()
        .iter()
        .find(|visit| visit.summon().as_str() == "build")
        .unwrap();
    let build_origin = completed
        .contexts
        .iter()
        .find(|context| context.summon().as_str() == "build")
        .unwrap()
        .origin()
        .clone();
    let skipped_eligible = BTreeMap::from([(
        name("build"),
        ResumedActivation::new(build.activation(), build_origin, Some(Disposition::Skipped)),
    )]);
    assert_eq!(
        traverse_resuming(
            &ritual,
            &BTreeSet::new(),
            &skipped_eligible,
            &mut Tabulated::default(),
        )
        .unwrap_err(),
        TraversalError::ResumeDispositionMismatch(name("build"))
    );

    let mut failed = Tabulated::answering(&[("build", Disposition::ExecutionFailed)]);
    let first = traverse(&ritual, &BTreeSet::new(), &mut failed).unwrap();
    let prior: BTreeMap<_, _> = first
        .visits()
        .iter()
        .map(|visit| {
            let origin = failed
                .contexts
                .iter()
                .find(|context| context.summon() == visit.summon())
                .unwrap()
                .origin()
                .clone();
            let disposition = match visit.summon().as_str() {
                "build" => Disposition::ExecutionFailed,
                "test" => Disposition::Resolved,
                _ => Disposition::Skipped,
            };
            (
                visit.summon().clone(),
                ResumedActivation::new(visit.activation(), origin, Some(disposition)),
            )
        })
        .collect();
    assert_eq!(
        traverse_resuming(&ritual, &BTreeSet::new(), &prior, &mut Tabulated::default())
            .unwrap_err(),
        TraversalError::ResumeDispositionMismatch(name("test"))
    );
}

#[test]
fn a_non_skipped_prior_fate_cannot_be_replayed_for_an_ineligible_visit() {
    let ritual = graph(CHAIN);
    let summon = ritual
        .summons()
        .iter()
        .find(|summon| summon.as_str() == "build")
        .unwrap();
    let activation = ActivationId::generate();
    let resumed = ResumedActivation::new(
        activation,
        ActivationOrigin::Entry {
            selected: true,
            selection: EntrySelectionSource::AutomaticSoleEntry,
        },
        Some(Disposition::Resolved),
    );
    let visit = PreparedVisit {
        summon,
        activation,
        loop_scope: None,
        scope: None,
        eligible: false,
        resumed: Some(resumed),
        loop_visit: None,
    };
    let mut state = TraversalState::default();
    let mut decider = DefaultHooksDecider;

    assert_eq!(
        finish_prepared_visit(&ritual, &visit, None, &mut state, &mut decider),
        Err(TraversalError::ResumeDispositionMismatch(summon.clone()))
    );
}

/// The default policy activates nothing but `resolved`, so a failure stops
/// the branch and the stop propagates as ordinary skips.
#[test]
fn a_failure_under_the_default_policy_skips_everything_downstream() {
    let mut decider = Tabulated::answering(&[("build", Disposition::ExecutionFailed)]);
    let traversal = traverse(&graph(CHAIN), &BTreeSet::new(), &mut decider).unwrap();

    assert_eq!(decider.decided, ["build"], "only the entry ever runs");
    assert_eq!(decider.skipped, ["test", "report"]);
    assert_eq!(
        traversal.disposition(&name("build")),
        Some(Disposition::ExecutionFailed)
    );
    for downstream in ["test", "report"] {
        assert_eq!(
            traversal.disposition(&name(downstream)),
            Some(Disposition::Skipped),
            "for {downstream}"
        );
    }
    assert_eq!(traversal.attempted(), [&name("build")]);
    assert!(
        traversal
            .visits()
            .iter()
            .filter(|visit| !visit.attempted())
            .all(|visit| visit.disposition() == Disposition::Skipped),
        "a skip is a decided disposition, not an absence of one"
    );
}

/// A declared failure route runs on the disposition that activates it, and
/// the successors the disposition does *not* name are skipped.
#[test]
fn a_declared_policy_routes_each_disposition_to_its_own_successors() {
    let routed = concat!(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"routed\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"make\"]\n",
        "slots.out = { path = \"/dist\", kind = \"tree\" }\n",
        "policy.resolved = [\"ship\"]\n",
        "policy.contract_failed = [\"diagnose\"]\n\n",
        "[ritual.summon.ship]\ncommand = [\"ship\"]\n",
        "input = [{ from = \"build.out\", target = \"/app\", access = \"read\" }]\n\n",
        "[ritual.summon.diagnose]\ncommand = [\"why\"]\n",
        "input = [{ evidence-from = \"build.out\", target = \"/app\", access = \"read\" }]\n",
    );

    let failed = traverse(
        &graph(routed),
        &BTreeSet::new(),
        &mut Tabulated::answering(&[("build", Disposition::ContractFailed)]),
    )
    .unwrap();
    assert_eq!(
        failed.disposition(&name("diagnose")),
        Some(Disposition::Resolved),
        "the failure route runs on the disposition that activates it"
    );
    assert_eq!(
        failed.disposition(&name("ship")),
        Some(Disposition::Skipped)
    );

    let resolved = traverse(&graph(routed), &BTreeSet::new(), &mut Tabulated::default()).unwrap();
    assert_eq!(
        resolved.disposition(&name("ship")),
        Some(Disposition::Resolved)
    );
    assert_eq!(
        resolved.disposition(&name("diagnose")),
        Some(Disposition::Skipped),
        "and the route the disposition does not name is skipped, not left pending"
    );
}

const ROUTED_FORK_AND_JOIN: &str = concat!(
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"routed\"\nentries = [\"fork\"]\n\n",
    "[ritual.summon.fork]\ncommand = [\"true\"]\n",
    "binding = [{ kind = \"create\", path = \"/out\" }]\n",
    "slots.choice = { path = \"/out/choice\", kind = \"json\", shape = { type = \"enum\", values = [\"go\"] } }\n",
    "route = [{ when = { output = \"choice\", eq = \"go\" }, to = [\"left\", \"right\"] }]\n\n",
    "[ritual.summon.left]\ncommand = [\"true\"]\n",
    "input = [{ from = \"fork.choice\", target = \"/in/choice\", access = \"read\" }]\n",
    "binding = [{ kind = \"create\", path = \"/out\" }]\n",
    "slots.result = { path = \"/out/result\", kind = \"file\" }\n\n",
    "[ritual.summon.right]\ncommand = [\"true\"]\n",
    "input = [{ from = \"fork.choice\", target = \"/in/choice\", access = \"read\" }]\n",
    "binding = [{ kind = \"create\", path = \"/out\" }]\n",
    "slots.result = { path = \"/out/result\", kind = \"file\" }\n\n",
    "[ritual.summon.join]\ncommand = [\"true\"]\n",
    "input = [\n",
    "  { from = \"left.result\", target = \"/in/left\", access = \"read\" },\n",
    "  { from = \"right.result\", target = \"/in/right\", access = \"read\" },\n",
    "]\n",
);

#[test]
fn routed_traversal_uses_the_finalized_target_set_for_fanout_and_join() {
    let mut decider = Tabulated::default().routing(&[("fork", &["right", "left"])]);
    let ritual = graph(ROUTED_FORK_AND_JOIN);
    let traversal = traverse_routed(&ritual, &BTreeSet::new(), &mut decider)
        .expect("the admitted unordered target set drives both fork branches");

    assert_eq!(
        traversal.attempted(),
        [&name("fork"), &name("left"), &name("right"), &name("join")]
    );
    assert_eq!(
        traversal.disposition(&name("join")),
        Some(Disposition::Resolved)
    );

    let prior: BTreeMap<_, _> = traversal
        .visits()
        .iter()
        .zip(&decider.contexts)
        .map(|(visit, context)| {
            (
                visit.summon().clone(),
                ResumedActivation::new(
                    visit.activation(),
                    context.origin().clone(),
                    Some(visit.disposition()),
                ),
            )
        })
        .collect();
    let mut resumed = Tabulated::default().routing(&[("fork", &["left", "right"])]);
    let replayed =
        traverse_routed_resuming(&ritual, &BTreeSet::new(), &prior, &mut resumed).unwrap();
    assert_eq!(
        replayed.disposition(&name("join")),
        Some(Disposition::Resolved)
    );
    assert_eq!(resumed.replayed, ["fork", "left", "right", "join"]);
}

#[test]
fn routed_policy_selection_works_with_an_infallible_decider() {
    struct InfallibleDecider;

    impl ActivationDecider for InfallibleDecider {
        type Error = std::convert::Infallible;

        fn decide(&mut self, _: &Name, _: ActivationId) -> Result<Disposition, Self::Error> {
            Ok(Disposition::Resolved)
        }

        fn policy_targets(
            &mut self,
            _: &Name,
            _: ActivationId,
            _: Disposition,
            targets: BTreeSet<Name>,
        ) -> Result<Option<RouteTargetSelection>, Self::Error> {
            Ok(Some(RouteTargetSelection::without_next_visit(targets)))
        }

        fn skip(&mut self, _: &Name, _: ActivationId) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    let ritual = graph(concat!(
        "[ritual]\nname = \"infallible-route\"\nentries = [\"start\"]\n",
        "default-runtime = \"offline\"\n[ritual.runtime.offline]\n\n",
        "[ritual.summon.start]\ncommand = [\"true\"]\npolicy.resolved = [\"finish\"]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\n",
    ));
    let mut decider = InfallibleDecider;

    let traversal = traverse_routed(&ritual, &BTreeSet::new(), &mut decider)
        .expect("an infallible decider routes its finalized policy targets");

    assert_eq!(traversal.attempted(), [&name("start"), &name("finish")]);
}

#[test]
fn route_target_selection_accessors_report_targets_and_visit() {
    let visit = first_cycle_visit();
    let targets = BTreeSet::from([name("review"), name("report")]);
    let selection = RouteTargetSelection::with_next_visit(targets.clone(), visit.clone());

    assert_eq!(selection.targets(), &targets);
    assert_eq!(selection.next_loop_visit(), Some(&visit));
    let terminal = RouteTargetSelection::without_next_visit(targets.clone());
    assert_eq!(terminal.targets(), &targets);
    assert_eq!(terminal.next_loop_visit(), None);
}

#[test]
fn activation_edge_state_is_scoped_and_falls_back_to_an_unscoped_source() {
    let ritual = graph(concat!(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"scoped\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"build\"]\n",
        "policy.resolved = [\"check\"]\n\n",
        "[ritual.summon.check]\ncommand = [\"check\"]\n",
    ));
    let edge = ritual
        .edges()
        .iter()
        .find(|edge| edge.producer == name("build") && edge.consumer == name("check"))
        .unwrap();
    let incoming = [edge];
    let selected = BTreeSet::new();
    let scope_one = Some([1; 16]);
    let scope_two = Some([2; 16]);
    let scope_without_local_source = Some([3; 16]);
    let activation_one = ActivationId::generate();
    let activation_two = ActivationId::generate();
    let activation_before_cycle = ActivationId::generate();
    let activations = BTreeMap::from([
        ((name("build"), scope_one), activation_one),
        ((name("build"), scope_two), activation_two),
        ((name("build"), None), activation_before_cycle),
    ]);
    let activated = BTreeSet::from([(&edge.producer, &edge.consumer, scope_one)]);
    let state = TraversalState {
        activation_by_summon: activations,
        activated,
        ..TraversalState::default()
    };

    let first = activation_origin(
        &ritual,
        &name("check"),
        &incoming,
        &selected,
        EntrySelectionSource::AutomaticSoleEntry,
        &state,
        scope_one,
        None,
        false,
    );
    let second = activation_origin(
        &ritual,
        &name("check"),
        &incoming,
        &selected,
        EntrySelectionSource::AutomaticSoleEntry,
        &state,
        scope_two,
        None,
        false,
    );

    let first_edge = &incoming_edges(&first).unwrap()[0];
    assert!(first_edge.activated());
    assert_eq!(first_edge.source_activation(), Some(activation_one));
    let second_edge = &incoming_edges(&second).unwrap()[0];
    assert!(!second_edge.activated());
    assert_eq!(second_edge.source_activation(), Some(activation_two));

    let inherited_state = TraversalState {
        activation_by_summon: state.activation_by_summon.clone(),
        activated: BTreeSet::from([(&edge.producer, &edge.consumer, None)]),
        ..TraversalState::default()
    };
    let inherited = activation_origin(
        &ritual,
        &name("check"),
        &incoming,
        &selected,
        EntrySelectionSource::AutomaticSoleEntry,
        &inherited_state,
        scope_without_local_source,
        None,
        false,
    );
    let inherited_edge = &incoming_edges(&inherited).unwrap()[0];
    assert!(inherited_edge.activated());
    assert_eq!(
        inherited_edge.source_activation(),
        Some(activation_before_cycle)
    );
}

#[test]
fn routed_traversal_refuses_missing_and_non_successor_decisions() {
    let routed = graph(ROUTED_FORK_AND_JOIN);
    let missing = traverse_routed(&routed, &BTreeSet::new(), &mut Tabulated::default());
    assert!(
        matches!(missing, Err(TraversalError::RouteDecisionUnavailable(summon)) if summon == name("fork"))
    );

    let mut invalid = Tabulated::default().routing(&[("fork", &["rogue"])]);
    let refused = traverse_routed(&routed, &BTreeSet::new(), &mut invalid);
    assert!(
        matches!(refused, Err(TraversalError::InvalidRouteTargets { summon, targets }) if summon == name("fork") && targets == BTreeSet::from([name("rogue")]))
    );
}

/// The AND-join: one non-activated incoming edge is enough, even when
/// every other predecessor resolved.
#[test]
fn a_consumer_is_skipped_when_any_one_incoming_dependency_is_not_activated() {
    let joined = concat!(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"join\"\nentries = [\"left\", \"right\"]\n\n",
        "[ritual.summon.left]\ncommand = [\"l\"]\n",
        "slots.out = { path = \"/l\", kind = \"tree\" }\n\n",
        "[ritual.summon.right]\ncommand = [\"r\"]\n",
        "slots.out = { path = \"/r\", kind = \"tree\" }\n\n",
        "[ritual.summon.merge]\ncommand = [\"m\"]\ninput = [\n",
        "  { from = \"left.out\", target = \"/left\", access = \"read\" },\n",
        "  { from = \"right.out\", target = \"/right\", access = \"read\" },\n]\n",
    );
    let both = BTreeSet::from([name("left"), name("right")]);

    let mut decider = Tabulated::answering(&[("right", Disposition::ExecutionFailed)]);
    let traversal = traverse(&graph(joined), &both, &mut decider).unwrap();
    assert_eq!(
        traversal.disposition(&name("merge")),
        Some(Disposition::Skipped),
        "one unactivated dependency skips the join however well the others went"
    );
    assert_eq!(
        traversal.disposition(&name("left")),
        Some(Disposition::Resolved)
    );

    let all = traverse(&graph(joined), &both, &mut Tabulated::default()).unwrap();
    assert_eq!(
        all.disposition(&name("merge")),
        Some(Disposition::Resolved),
        "and the join runs when every dependency activated"
    );
}

/// Entry selection is an invocation-time fact, and an unselected branch
/// propagates through the same AND-join as any other non-activation.
#[test]
fn entry_selection_decides_which_roots_activate_and_the_rest_propagate_as_skips() {
    let two = concat!(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"two\"\nentries = [\"alpha\", \"beta\"]\n\n",
        "[ritual.summon.alpha]\ncommand = [\"a\"]\n",
        "slots.out = { path = \"/a\", kind = \"tree\" }\n\n",
        "[ritual.summon.beta]\ncommand = [\"b\"]\n",
        "slots.out = { path = \"/b\", kind = \"tree\" }\n\n",
        "[ritual.summon.after-alpha]\ncommand = [\"x\"]\n",
        "input = [{ from = \"alpha.out\", target = \"/in\", access = \"read\" }]\n",
    );
    let built = graph(two);

    let mut decider = Tabulated::default();
    let traversal = traverse(&built, &BTreeSet::from([name("alpha")]), &mut decider).unwrap();
    assert_eq!(
        decider.decided,
        ["alpha", "after-alpha"],
        "the selected branch runs in dependency order"
    );
    assert_eq!(decider.skipped, ["beta"]);
    assert_eq!(
        traversal.disposition(&name("beta")),
        Some(Disposition::Skipped),
        "an unselected entry is decided, not left pending"
    );
    assert_eq!(
        traversal.disposition(&name("after-alpha")),
        Some(Disposition::Resolved)
    );

    // Selection is mandatory with two or more declared entries.
    let missing = traverse(&built, &BTreeSet::new(), &mut Tabulated::default())
        .expect_err("an invocation must say which entries activate");
    assert!(matches!(missing, TraversalError::NoEntrySelected(_)));
    assert!(missing.to_string().contains("alpha, beta"));

    let unknown = traverse(
        &built,
        &BTreeSet::from([name("gamma")]),
        &mut Tabulated::default(),
    )
    .expect_err("'gamma' is not a declared entry");
    assert_eq!(unknown, TraversalError::UndeclaredEntry(name("gamma")));
    assert!(unknown.to_string().contains("not a declared entry"));

    // A sole entry needs no selection.
    let sole = traverse(&graph(CHAIN), &BTreeSet::new(), &mut Tabulated::default()).unwrap();
    assert_eq!(sole.visits().len(), 3);
}

/// Provenance receives each invocation-time origin before a decision is
/// made. Root selection records distinguish explicit selection from the
/// automatic sole-entry rule, and an AND-join records every predecessor,
/// including the edge that caused the consumer to be skipped.
#[test]
fn each_visit_carries_its_entry_or_full_and_join_origin() {
    let automatic = graph(CHAIN);
    let mut decider = Tabulated::default();
    traverse(&automatic, &BTreeSet::new(), &mut decider).unwrap();
    let root = decider
        .contexts
        .iter()
        .find(|context| context.summon() == &name("build"))
        .unwrap();
    assert!(incoming_edges(root.origin()).is_none());
    assert_eq!(
        root.origin(),
        &ActivationOrigin::Entry {
            selected: true,
            selection: EntrySelectionSource::AutomaticSoleEntry,
        }
    );
    assert_eq!(
        &decider.lifecycle[..2],
        &[
            ("build".to_owned(), "visit"),
            ("build".to_owned(), "decide")
        ]
    );

    let joined = r#"
[ritual]
runtime.local.capabilities = []
default-runtime = "local"
name = "join"
entries = ["left", "right"]

[ritual.summon.left]
command = ["l"]
slots.out = { path = "/l", kind = "tree" }

[ritual.summon.right]
command = ["r"]
slots.out = { path = "/r", kind = "tree" }

[ritual.summon.merge]
command = ["m"]
input = [{ from = "left.out", target = "/left", access = "read" }, { from = "right.out", target = "/right", access = "read" }]
"#;
    let mut decider = Tabulated::answering(&[("right", Disposition::ExecutionFailed)]);
    traverse(
        &graph(joined),
        &BTreeSet::from([name("left"), name("right")]),
        &mut decider,
    )
    .unwrap();

    let left = decider
        .contexts
        .iter()
        .find(|context| context.summon() == &name("left"))
        .unwrap();
    assert_eq!(
        left.origin(),
        &ActivationOrigin::Entry {
            selected: true,
            selection: EntrySelectionSource::Explicit,
        }
    );
    let merge = decider
        .contexts
        .iter()
        .find(|context| context.summon() == &name("merge"))
        .unwrap();
    let edges = incoming_edges(merge.origin()).expect("the consumer records predecessor edges");
    assert_eq!(edges.len(), 2);
    let left_edge = edges
        .iter()
        .find(|edge| edge.producer() == &name("left"))
        .unwrap();
    let right_edge = edges
        .iter()
        .find(|edge| edge.producer() == &name("right"))
        .unwrap();
    assert_eq!(left_edge.source_activation(), Some(left.activation()));
    assert!(left_edge.activated());
    let right = decider
        .contexts
        .iter()
        .find(|context| context.summon() == &name("right"))
        .unwrap();
    assert_eq!(right_edge.source_activation(), Some(right.activation()));
    assert!(!right_edge.activated());
    assert_eq!(
        &decider.lifecycle[decider.lifecycle.len() - 2..],
        &[("merge".to_owned(), "visit"), ("merge".to_owned(), "skip"),],
        "even a join skip is recorded before the traversal reports it"
    );
}

/// Neither half of a decider's contract may be lost: a decision that fails
/// stops the traversal, and so does a skip that cannot be recorded, because
/// a skip is a durable terminal fact rather than bookkeeping.
#[test]
fn a_failed_decision_or_skip_stops_the_traversal_rather_than_becoming_a_disposition() {
    for refuses in [Refuses::Deciding, Refuses::Skipping] {
        let mut decider = Tabulated::refusing(refuses);
        let refused = traverse(&graph(CHAIN), &BTreeSet::new(), &mut decider)
            .expect_err("the decider refused");
        assert_eq!(
            refused,
            TraversalError::Decision(REFUSED.to_owned()),
            "for {refuses:?}"
        );
        assert_eq!(refused.to_string(), REFUSED);
    }

    // The same decider refusing nothing completes, so the assertions above
    // are about the refusal rather than about a graph that never runs.
    let mut willing = Tabulated::refusing(Refuses::Nothing);
    assert_eq!(
        traverse(&graph(CHAIN), &BTreeSet::new(), &mut willing)
            .unwrap()
            .visits()
            .len(),
        3
    );
}

/// An expansion template is declared, validated, and not visited: V1 has
/// no runtime expansion, so nothing instantiates one.
#[test]
fn an_expansion_template_is_not_visited() {
    let expanded = concat!(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"mapped\"\nentries = [\"list\"]\n\n",
        "[ritual.summon.list]\ncommand = [\"ls\"]\n",
        "slots.items = { path = \"/items.json\", kind = \"collection\" }\n\n",
        "[ritual.expansion.each]\ntemplate = \"work\"\n",
        "collection = \"list.items\"\nkey = \"item_id\"\n",
        "item = { target = \"/item\", access = \"read\" }\n\n",
        "[ritual.summon.work]\ncommand = [\"do\"]\n",
    );
    let built = graph(expanded);
    assert!(built.templates().contains(&name("work")));

    let mut decider = Tabulated::default();
    let traversal = traverse(&built, &BTreeSet::new(), &mut decider).unwrap();
    assert_eq!(decider.decided, ["list"]);
    assert_eq!(traversal.disposition(&name("work")), None);
}

/// Fan-out cardinality is not concurrency: many consumers are many
/// sequential visits, and nothing about the traversal changes.
#[test]
fn a_wide_fan_out_is_many_sequential_visits_rather_than_a_special_case() {
    let mut body = String::from(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"wide\"\nentries = [\"root\"]\n\n\
             [ritual.summon.root]\ncommand = [\"r\"]\n\
             slots.out = { path = \"/out\", kind = \"tree\" }\n\n",
    );
    for index in 0..24 {
        use std::fmt::Write as _;
        let _ = write!(
            body,
            "[ritual.summon.leaf-{index:02}]\ncommand = [\"l\"]\n\
                 input = [{{ from = \"root.out\", target = \"/in\", access = \"read\" }}]\n\n"
        );
    }

    let mut decider = Tabulated::default();
    let traversal = traverse(&graph(&body), &BTreeSet::new(), &mut decider).unwrap();
    assert_eq!(traversal.visits().len(), 25);
    assert_eq!(decider.decided.len(), 25);
    assert_eq!(
        decider.decided.first().map(String::as_str),
        Some("root"),
        "the producer is decided before any of its consumers"
    );
}

/// The ordering guard, exercised directly against the shape it refuses,
/// because validation makes that shape unreachable through `traverse`.
#[test]
fn edges_that_admit_no_order_are_refused_rather_than_looped_over() {
    let alpha = name("alpha");
    let beta = name("beta");
    let visitable = BTreeSet::from([&alpha, &beta]);
    let cyclic = [
        DerivedEdge {
            producer: alpha.clone(),
            consumer: beta.clone(),
            bindings: Vec::<EdgeBinding>::new(),
        },
        DerivedEdge {
            producer: beta.clone(),
            consumer: alpha.clone(),
            bindings: Vec::new(),
        },
    ];

    let refused = order_of::<String>(&visitable, &cyclic).expect_err("a cycle admits no order");
    assert_eq!(
        refused,
        TraversalError::Unorderable(BTreeSet::from([alpha.clone(), beta.clone()]))
    );
    assert!(refused.to_string().contains("alpha, beta"));

    // The same two producers, acyclic, do admit one — so the assertion
    // above is about the cycle rather than about the function never
    // succeeding.
    let ordered = order_of::<String>(&visitable, &cyclic[..1]).unwrap();
    assert_eq!(ordered, [&alpha, &beta]);

    // An edge naming a producer outside the visitable set — an expansion
    // template's own edges — constrains nothing.
    let outside = [DerivedEdge {
        producer: name("template"),
        consumer: alpha.clone(),
        bindings: Vec::new(),
    }];
    assert_eq!(order_of::<String>(&visitable, &outside).unwrap().len(), 2);
}

/// The refusal is about the selection's own reach, not about the document.
///
/// A Ritual may declare more than any one invocation runs; that is what an
/// entry selection is for. A gather sitting in a branch this invocation
/// never enters is content it will not route through, and refusing the
/// whole invocation over it would let an unrelated part of the document
/// decide whether a valid selection may run. Select that branch and the
/// same refusal is back.
#[test]
fn an_unselected_gather_branch_does_not_refuse_a_selection_that_never_routes_through_it() {
    let both = concat!(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"both\"\n",
        "entries = [\"plain\", \"list\"]\n\n",
        "[ritual.summon.plain]\ncommand = [\"true\"]\n\n",
        "[ritual.summon.list]\ncommand = [\"ls\"]\n",
        "slots.items = { path = \"/items.json\", kind = \"collection\" }\n\n",
        "[ritual.expansion.each]\ntemplate = \"work\"\n",
        "collection = \"list.items\"\nkey = \"item_id\"\n",
        "item = { target = \"/item\", access = \"read\" }\n\n",
        "[ritual.summon.work]\ncommand = [\"do\"]\n",
        "slots.out = { path = \"/out\", kind = \"tree\" }\n\n",
        "[ritual.gather.results]\nexpansion = \"each\"\nmember-slot = \"out\"\n",
        "slots.population = { kind = \"collection\" }\n\n",
        "[ritual.summon.report]\ncommand = [\"r\"]\n",
        "input = [{ from = \"results.population\", target = \"/pop\", access = \"read\" }]\n",
    );
    let graph = graph(both);

    let mut decider = Tabulated::default();
    let traversal = traverse(&graph, &BTreeSet::from([name("plain")]), &mut decider)
        .expect("a selection that never routes through the gather is not the gather's problem");
    assert!(
        traversal.visits.iter().any(
            |visit| visit.summon == name("plain") && visit.disposition == Disposition::Resolved
        ),
        "the selected ordinary branch actually ran: {traversal:?}"
    );
    let report = decider
        .contexts
        .iter()
        .find(|context| context.summon() == &name("report"))
        .unwrap();
    let edges = incoming_edges(report.origin()).expect("the report records its Gather dependency");
    let population = edges
        .iter()
        .find(|edge| edge.producer() == &name("results"))
        .unwrap();
    assert_eq!(population.producer_kind(), ProducerKind::Gather);
    assert_eq!(population.source_activation(), None);
    assert!(!population.activated());

    let mut decider = Tabulated::default();
    let refused = traverse(&graph, &BTreeSet::from([name("list")]), &mut decider)
        .expect_err("selecting the branch that routes through the gather still refuses");
    assert_eq!(
        refused,
        TraversalError::UndecidableProducer(name("results")),
        "the expansion wiring is declared connectivity, so the gather is inside this reach"
    );
}

/// A gather reaches no terminal disposition and declares no output policy,
/// so a consumer downstream of one has a dependency this traversal could
/// only decide by inventing an answer. It refuses instead.
#[test]
fn a_gather_is_a_producer_this_traversal_cannot_route_through() {
    let gathered = concat!(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"gathered\"\nentries = [\"list\"]\n\n",
        "[ritual.summon.list]\ncommand = [\"ls\"]\n",
        "slots.items = { path = \"/items.json\", kind = \"collection\" }\n\n",
        "[ritual.expansion.each]\ntemplate = \"work\"\n",
        "collection = \"list.items\"\nkey = \"item_id\"\n",
        "item = { target = \"/item\", access = \"read\" }\n\n",
        "[ritual.summon.work]\ncommand = [\"do\"]\n",
        "slots.out = { path = \"/out\", kind = \"tree\" }\n\n",
        "[ritual.gather.results]\nexpansion = \"each\"\nmember-slot = \"out\"\n",
        "slots.population = { kind = \"collection\" }\n\n",
        "[ritual.summon.report]\ncommand = [\"r\"]\n",
        "input = [{ from = \"results.population\", target = \"/pop\", access = \"read\" }]\n",
    );

    let mut decider = Tabulated::default();
    let refused = traverse(&graph(gathered), &BTreeSet::new(), &mut decider)
        .expect_err("a gather-produced dependency cannot be routed on a disposition");
    assert_eq!(
        refused,
        TraversalError::UndecidableProducer(name("results"))
    );
    assert!(
        refused.to_string().contains("is not a Summon"),
        "the refusal names the producer it cannot route through"
    );
    assert!(
        decider.decided.is_empty(),
        "and refuses before deciding anything, rather than part-way through"
    );
}

/// A rejection carries the decider's own failure and nothing else claims
/// to have one.
#[test]
fn only_a_failed_decision_carries_an_underlying_cause() {
    let decision = TraversalError::Decision(io::Error::other("the decider refused"));
    assert!(std::error::Error::source(&decision).is_some());
    assert_eq!(decision.to_string(), "the decider refused");

    for (unsupported, expected) in [
        (
            UnsupportedExecution::Route(name("check")),
            "Summon 'check' uses value-sensitive routing",
        ),
        (
            UnsupportedExecution::BoundedCycle(name("review")),
            "Ritual contains a bounded cycle at 'review'",
        ),
        (
            UnsupportedExecution::TypedInput(name("report")),
            "Summon 'report' uses typed input delivery",
        ),
    ] {
        assert_eq!(unsupported.to_string(), expected);
    }

    for structural in [
        TraversalError::<io::Error>::UndeclaredEntry(name("gamma")),
        TraversalError::NoEntrySelected(BTreeSet::from([name("alpha")])),
        TraversalError::UndecidableProducer(name("results")),
        TraversalError::Unorderable(BTreeSet::from([name("alpha")])),
        TraversalError::UnsupportedExecution(UnsupportedExecution::Route(name("check"))),
        TraversalError::ResumeOriginMismatch(name("build")),
        TraversalError::ResumeDispositionMismatch(name("build")),
        TraversalError::UnknownPriorActivation(name("unknown")),
        TraversalError::RouteDecisionUnavailable(name("check")),
        TraversalError::DecisionCountMismatch {
            expected: 2,
            actual: 1,
        },
        TraversalError::DecisionCompletionUnavailable,
        TraversalError::UnexpectedDecisionCompletion(ActivationId::generate()),
        TraversalError::LoopVisitUnavailable(name("review")),
        TraversalError::InvalidRouteTargets {
            summon: name("check"),
            targets: BTreeSet::from([name("rogue")]),
        },
    ] {
        assert!(
            std::error::Error::source(&structural).is_none(),
            "a graph GIWRI refuses has no underlying cause to report: {structural}"
        );
        assert_ne!(structural.to_string(), "");
    }
}
