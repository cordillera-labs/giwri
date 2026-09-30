use super::*;

/// A decider that runs each Summon's Activation through the executor, so
/// the traversal and the lifecycle are exercised as one.
struct Running<'engine, P: PhysicalObjectStore, R: RecordRegistry, S: Sandbox> {
    executor: &'engine Executor<'engine, P, R, S>,
    graph: &'engine ValidatedRitual,
    continuation: ExecutionContinuationId,
    attempts: Vec<Attempt>,
    skipped: Vec<Name>,
}

impl<P: PhysicalObjectStore, R: RecordRegistry, S: Sandbox> ActivationDecider
    for Running<'_, P, R, S>
{
    type Error = String;

    fn decide(
        &mut self,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<Disposition, Self::Error> {
        let declared = self
            .graph
            .ritual()
            .summons
            .get(summon)
            .expect("the traversal only ever decides Summons the graph declares");
        let scopes: Vec<BoundScope> = declared
            .bindings
            .iter()
            .map(|binding| BoundScope::fresh(binding.kind, binding.path.clone()))
            .collect();
        let plan = ActivationPlan::of_summon(
            activation,
            self.continuation,
            summon.clone(),
            declared,
            self.graph
                .runtime(summon)
                .expect("every declared Summon resolves to one Runtime"),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new(scopes),
        );
        let runtime = giwri_ritual::effective_runtime(self.graph, summon)
            .expect("every declared Summon resolves to one Runtime");
        let attempt = self
            .executor
            .execute(&plan, runtime)
            .map_err(|failure| failure.to_string())?
            .expect_attempted();
        let disposition = attempt.disposition();
        self.attempts.push(attempt);
        Ok(disposition)
    }

    fn skip(&mut self, summon: &Name, _activation: ActivationId) -> Result<(), Self::Error> {
        self.skipped.push(summon.clone());
        Ok(())
    }
}

/// End to end: a two-Summon graph runs real shell commands through the
/// scheduler and leaves verifiable records. No network, no fixture beyond
/// `/bin/sh`, and nothing that needs a terminal.
#[test]
fn a_two_summon_graph_executes_through_the_scheduler_into_verifiable_records() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let graph = ValidatedRitual::validate(
            RitualDocument::parse(concat!(
                "giwri_schema = \"0.5.0\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"pipeline\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\n",
                "command = [\"/bin/sh\", \"-c\", \"printf hello > dist/report.txt\"]\n",
                "binding = [{ kind = \"create\", path = \"/dist\" }]\n",
                "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n\n",
                "[ritual.summon.check]\n",
                "command = [\"/bin/sh\", \"-c\", \"printf '[1]' > out/items.json\"]\n",
                "binding = [{ kind = \"create\", path = \"/out\" }]\n",
                "slots.items = { path = \"/out/items.json\", kind = \"collection\" }\n",
                "input = [{ from = \"build.report\", target = \"/in\", access = \"read\" }]\n",
            ))
            .expect("the document parses")
            .ritual,
        )
        .expect("the graph validates");

    let mut runner = Running {
        executor: &executor,
        graph: &graph,
        continuation: ExecutionContinuationId::generate(),
        attempts: Vec::new(),
        skipped: Vec::new(),
    };
    let traversal = traverse(&graph, &BTreeSet::new(), &mut runner).expect("the graph runs");

    assert_eq!(
        traversal
            .visits()
            .iter()
            .map(|visit| (visit.summon().as_str(), visit.disposition()))
            .collect::<Vec<_>>(),
        [
            ("build", Disposition::Resolved),
            ("check", Disposition::Resolved)
        ]
    );
    assert!(runner.skipped.is_empty());
    assert_eq!(runner.attempts.len(), 2);

    // Every record the two attempts produced is authoritative, and every
    // value they named is in the store the records point at.
    for attempt in &runner.attempts {
        assert!(registry.lookup(attempt.waking().id()).unwrap().is_some());
        assert!(registry.lookup(attempt.result().id()).unwrap().is_some());
        let fate = attempt
            .fate()
            .expect("a resolved attempt settles its Activation");
        assert!(registry.lookup(fate.id()).unwrap().is_some());
        for value in attempt.result().referenced_values() {
            assert!(engine.store.contains(&value).unwrap());
        }
        assert_eq!(attempt.result().cleanup(), &CleanupOutcome::Removed);
    }

    // The values the processes actually wrote are the values the records
    // name.
    let report = ContentDigest::compute(DigestDomain::FileContent, b"hello");
    let items = ContentDigest::compute(DigestDomain::CollectionValue, b"[1]");
    let resolved: BTreeMap<&str, ContentDigest> = runner
        .attempts
        .iter()
        .filter_map(|attempt| attempt.fate().and_then(ActivationFate::resolution))
        .flat_map(ActivationResolution::slots)
        .map(|candidate| (candidate.slot().as_str(), candidate.value()))
        .collect();
    assert_eq!(resolved["report"], report);
    assert_eq!(resolved["items"], items);
    assert!(engine.store.contains(&report).unwrap());
    assert!(engine.store.contains(&items).unwrap());

    assert_eq!(
        registry.enumerate(Some(RecordKind::Waking)).unwrap().len(),
        2,
        "one Waking per Activation, run one at a time"
    );
}

/// A failure upstream skips downstream, and a skipped Activation has no
/// Waking to have failed.
#[test]
fn a_failed_producer_leaves_its_consumer_skipped_with_no_waking_of_its_own() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let graph = ValidatedRitual::validate(
            RitualDocument::parse(concat!(
                "giwri_schema = \"0.5.0\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"pipeline\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\ncommand = [\"/bin/sh\", \"-c\", \"exit 4\"]\n",
                "binding = [{ kind = \"create\", path = \"/dist\" }]\n",
                "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n\n",
                "[ritual.summon.check]\ncommand = [\"/bin/true\"]\n",
                "input = [{ from = \"build.report\", target = \"/in\", access = \"read\" }]\n",
            ))
            .expect("the document parses")
            .ritual,
        )
        .expect("the graph validates");

    let mut runner = Running {
        executor: &executor,
        graph: &graph,
        continuation: ExecutionContinuationId::generate(),
        attempts: Vec::new(),
        skipped: Vec::new(),
    };
    let traversal = traverse(&graph, &BTreeSet::new(), &mut runner).expect("the graph runs");

    assert_eq!(
        traversal.disposition(&name("build")),
        Some(Disposition::ExecutionFailed)
    );
    assert_eq!(
        traversal.disposition(&name("check")),
        Some(Disposition::Skipped)
    );
    assert_eq!(runner.skipped, [name("check")]);
    assert_eq!(
        registry.enumerate(Some(RecordKind::Waking)).unwrap().len(),
        1,
        "a skipped Activation never had a Waking to skip"
    );
    assert_eq!(runner.attempts.len(), 1);
    assert_eq!(
        runner.attempts[0]
            .result()
            .classification()
            .detail()
            .map(DispositionDetail::code),
        Some(DetailCode::NonzeroExit)
    );
}

/// A decider whose executor refuses stops the traversal rather than
/// inventing a disposition for an Activation nothing decided.
#[test]
fn an_execution_failure_stops_the_traversal_rather_than_becoming_a_disposition() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        // A cache whose engine root the view would alias is refused, which
        // is a staging failure the decider surfaces rather than absorbs.
        &engine.cache,
        engine.cache.engine_root().join("inside"),
        ExecutorInstanceId::generate(),
    );

    let graph = ValidatedRitual::validate(
            RitualDocument::parse(concat!(
                "giwri_schema = \"0.5.0\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"one\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\ncommand = [\"/bin/true\"]\n",
                "binding = [{ kind = \"create\", path = \"/dist\" }]\n",
            ))
            .expect("the document parses")
            .ritual,
        )
        .expect("the graph validates");

    let mut runner = Running {
        executor: &executor,
        graph: &graph,
        continuation: ExecutionContinuationId::generate(),
        attempts: Vec::new(),
        skipped: Vec::new(),
    };
    let stopped = traverse(&graph, &BTreeSet::new(), &mut runner)
        .expect_err("the view aliases engine-private storage");
    assert!(matches!(
        stopped,
        crate::scheduler::TraversalError::Decision(_)
    ));
    assert!(runner.attempts.is_empty());
    assert!(
        registry
            .enumerate(Some(RecordKind::Waking))
            .unwrap()
            .is_empty(),
        "an aliasing view is refused before any Waking exists"
    );
}
