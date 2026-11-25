//! Public graph validation facade.
//!
//! Structural validation and graph derivation live in `graph_structural.rs`.
//! This facade adds the V1 dataflow-satisfiability law that depends on the
//! already-derived effective producer policy: every input-derived edge must be
//! activatable, and every disposition that can activate it must be capable of
//! supplying the input's declared source class.

#[path = "graph_structural.rs"]
pub(crate) mod structural;

pub use structural::{
    DerivedEdge, EdgeBinding, EffectivePolicy, ProducerKind, RelationKind, StructuralRelation,
    ValueSource,
};

use crate::graph_error::{GraphError, GraphErrorKind};
use crate::recurrence::InferredCycle;
use giwri_grammar::Name;
use giwri_grammar::{
    Disposition, InputSource, InputValueSource, Ritual, RouteWhen, RuntimeDefinition,
    ValueSource as SemanticValueSource,
};
use std::collections::{BTreeMap, BTreeSet};

/// A Ritual whose references, graph shape, scopes, and input-routing
/// satisfiability have all been statically validated.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedRitual {
    inner: structural::ValidatedRitual,
}

impl ValidatedRitual {
    /// Validates the structural graph and then rejects any input declaration
    /// whose producer policy makes its value source statically impossible.
    ///
    /// `from` is successful semantic dataflow and is therefore available only
    /// when the producer is `resolved`. `evidence-from` is failure-recovery
    /// dataflow from a triggering Waking and is therefore available only on
    /// `execution_failed` or `contract_failed`. Gather and `project.capture`
    /// inputs do not use Summon disposition routing and are unaffected.
    ///
    /// # Errors
    ///
    /// Returns [`GraphError`] for any structural rejection or unsatisfiable
    /// input-routing combination.
    pub fn validate(ritual: Ritual) -> Result<Self, GraphError> {
        let inner = structural::ValidatedRitual::validate(ritual)?;
        check_input_routing(&inner)?;
        Ok(Self { inner })
    }

    #[must_use]
    pub const fn ritual(&self) -> &Ritual {
        self.inner.ritual()
    }

    #[must_use]
    pub fn producer_kind(&self, producer: &Name) -> Option<ProducerKind> {
        self.inner.producer_kind(producer)
    }

    #[must_use]
    pub fn summons(&self) -> &[Name] {
        self.inner.summons()
    }

    /// Which Runtime definition each declared Summon resolved to, total over
    /// the declared Summons.
    #[must_use]
    pub const fn runtime_selection(&self) -> &BTreeMap<Name, Name> {
        self.inner.runtime_selection()
    }

    /// The exact Runtime definition `summon` executes under.
    #[must_use]
    pub fn runtime(&self, summon: &Name) -> Option<&RuntimeDefinition> {
        self.inner.runtime(summon)
    }

    #[must_use]
    pub const fn entries(&self) -> &BTreeSet<Name> {
        self.inner.entries()
    }

    #[must_use]
    pub const fn templates(&self) -> &BTreeSet<Name> {
        self.inner.templates()
    }

    #[must_use]
    pub fn edges(&self) -> &[DerivedEdge] {
        self.inner.edges()
    }

    #[must_use]
    pub fn relations(&self) -> &[StructuralRelation] {
        self.inner.relations()
    }

    #[must_use]
    pub const fn policies(&self) -> &BTreeMap<Name, EffectivePolicy> {
        self.inner.policies()
    }

    #[must_use]
    pub fn policy(&self, summon: &Name) -> Option<&EffectivePolicy> {
        self.inner.policy(summon)
    }

    /// The statically inferred bounded cycle, if this Ritual has one.
    #[must_use]
    pub const fn cycle(&self) -> Option<&InferredCycle> {
        self.inner.cycle()
    }

    #[must_use]
    pub fn successors(&self) -> BTreeMap<Name, BTreeSet<Name>> {
        self.inner.successors()
    }
}

/// Rejects an input whose derived edge is dead under the producer's effective
/// policy, or whose source class cannot exist on every disposition that may
/// activate that edge.
fn check_input_routing(graph: &structural::ValidatedRitual) -> Result<(), GraphError> {
    let ritual = graph.ritual();

    for (consumer, summon) in &ritual.summons {
        // A stdin declaration is not an input entry, and it is checked here
        // anyway: it derives the same edge from the same producer, and its
        // value is the same successful semantic dataflow an ordinary `from`
        // is. Exempting it would make one of two spellings of "read this
        // producer's resolved value" statically satisfiable and the other not.
        if let Some(stdin) = &summon.stdin {
            let location = format!("ritual.summon.{consumer}.stdin.from");
            for disposition in routed_dispositions(graph, &stdin.producer, consumer, &location)? {
                if disposition != Disposition::Resolved {
                    return Err(GraphError::new(
                        location,
                        GraphErrorKind::ResolutionInputUnavailable {
                            reference: stdin.clone(),
                            disposition,
                        },
                    ));
                }
            }
        }

        for (index, input) in summon.typed_inputs.iter().enumerate() {
            let (reference, source) = match &input.source {
                InputValueSource::Semantic(SemanticValueSource::Resolution(reference)) => {
                    (reference, InputSource::Resolution(reference.clone()))
                }
                InputValueSource::Evidence(reference) => {
                    (reference, InputSource::Evidence(reference.clone()))
                }
                InputValueSource::Semantic(
                    SemanticValueSource::Invocation(_) | SemanticValueSource::Visit(_),
                ) => continue,
            };
            let producer = &reference.producer;

            // Instance-initial project state and Gather projection completion
            // are value sources, but neither is activated by a Summon terminal
            // disposition.
            if producer.is_reserved_producer() || ritual.gathers.contains_key(producer) {
                continue;
            }

            let key = if source.is_evidence() {
                "evidence-from"
            } else {
                "from"
            };
            let location = format!("ritual.summon.{consumer}.input[{index}].{key}");
            let routed = routed_dispositions(graph, producer, consumer, &location)?;

            for disposition in routed {
                match &source {
                    InputSource::Resolution(_) if disposition != Disposition::Resolved => {
                        return Err(GraphError::new(
                            location,
                            GraphErrorKind::ResolutionInputUnavailable {
                                reference: reference.clone(),
                                disposition,
                            },
                        ));
                    }
                    InputSource::Evidence(_)
                        if !matches!(
                            disposition,
                            Disposition::ExecutionFailed | Disposition::ContractFailed
                        ) =>
                    {
                        return Err(GraphError::new(
                            location,
                            GraphErrorKind::EvidenceInputUnavailable {
                                reference: reference.clone(),
                                disposition,
                            },
                        ));
                    }
                    InputSource::Resolution(_) | InputSource::Evidence(_) => {}
                }
            }
        }
    }

    Ok(())
}

/// Every producer disposition that activates the derived `producer`→`consumer`
/// edge, refusing an edge no disposition activates at all.
///
/// The structural validator has already rejected expansion sites, undeclared
/// producers, and evidence from non-Summons, so exactly one effective Summon
/// policy has this producer name. The map is iterated instead of partially
/// indexed so this layer introduces no unreachable panic branch solely to
/// restate that invariant.
///
/// The reserved project producer and gathers never reach here: both are value
/// sources no Summon terminal disposition activates, and their callers skip
/// them.
fn routed_dispositions(
    graph: &structural::ValidatedRitual,
    producer: &Name,
    consumer: &Name,
    location: &str,
) -> Result<Vec<Disposition>, GraphError> {
    let mut routed = Vec::new();
    for (candidate, policy) in graph.policies() {
        if candidate != producer {
            continue;
        }
        if let Some(route) = policy.route() {
            for rule in &route.0 {
                if !rule.targets.contains(consumer) {
                    continue;
                }
                match &rule.when {
                    RouteWhen::Output { .. } => routed.push(Disposition::Resolved),
                    RouteWhen::Classified { disposition, .. } => routed.push(*disposition),
                    // The fallback is checked after ordinary rules. The
                    // static graph cannot prove which terminal class remains
                    // unmatched, so each class remains a possible route here.
                    RouteWhen::Otherwise => routed.extend(Disposition::ALL),
                }
            }
            continue;
        }
        for disposition in Disposition::ALL {
            if policy.successors(disposition).contains(consumer) {
                routed.push(disposition);
            }
        }
    }
    if routed.is_empty() {
        return Err(GraphError::new(
            location.to_owned(),
            GraphErrorKind::InputEdgeNeverActivated {
                producer: producer.clone(),
                consumer: consumer.clone(),
            },
        ));
    }
    Ok(routed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::RitualDocument;
    use giwri_grammar::SlotRef;

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    #[test]
    fn validated_graph_exposes_its_structural_projection() {
        let graph = validate(concat!(
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
        ))
        .unwrap();
        let only = name("only");

        assert_eq!(graph.producer_kind(&only), Some(ProducerKind::Summon));
        assert_eq!(graph.summons(), std::slice::from_ref(&only));
        assert_eq!(graph.runtime_selection().get(&only), Some(&name("local")));
        assert!(graph.runtime(&only).is_some());
        assert!(graph.entries().contains(&only));
        assert!(graph.templates().is_empty());
        assert_eq!(graph.edges(), []);
        assert_eq!(graph.relations(), []);
        assert!(graph.policies().contains_key(&only));
        assert!(graph.policy(&only).is_some());
        assert!(graph.cycle().is_none());
        assert!(graph.successors().is_empty());
    }

    fn validate(body: &str) -> Result<ValidatedRitual, GraphError> {
        let text = format!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\n{body}"
        );
        let ritual = RitualDocument::parse(&text)
            .expect("fixture must parse before graph validation")
            .ritual;
        ValidatedRitual::validate(ritual)
    }

    fn routed_input(source: &str, policy: &str) -> String {
        format!(
            concat!(
                "entries = [\"a\"]\n",
                "[ritual.summon.a]\n",
                "command = [\"true\"]\n",
                "slots.out = {{ path = \"/out\", kind = \"file\" }}\n",
                "{}\n",
                "[ritual.summon.b]\n",
                "command = [\"true\"]\n",
                "input = [{{ {} = \"a.out\", target = \"/in\", access = \"read\" }}]\n"
            ),
            policy, source
        )
    }

    /// A stdin declaration is a different spelling of the same successful
    /// semantic dataflow an ordinary `from` is, so the same static rule
    /// governs it: exempting it would make one of two spellings satisfiable
    /// and the other not.
    #[test]
    fn a_stdin_source_is_routable_only_on_resolved() {
        let routed = |policy: &str| {
            format!(
                concat!(
                    "entries = [\"a\"]\n",
                    "[ritual.summon.a]\n",
                    "command = [\"true\"]\n",
                    "slots.out = {{ path = \"/out\", kind = \"file\" }}\n",
                    "{}\n",
                    "[ritual.summon.b]\n",
                    "command = [\"true\"]\n",
                    "stdin = {{ from = \"a.out\" }}\n"
                ),
                policy
            )
        };

        assert!(validate(&routed("policy.resolved = [\"b\"]")).is_ok());

        let rejected = validate(&routed("policy.execution_failed = [\"b\"]")).unwrap_err();
        assert_eq!(rejected.location(), "ritual.summon.b.stdin.from");
        assert_eq!(
            rejected.kind(),
            &GraphErrorKind::ResolutionInputUnavailable {
                reference: SlotRef::parse("a.out").unwrap(),
                disposition: Disposition::ExecutionFailed,
            }
        );

        let dead = validate(&routed("policy.resolved = []")).unwrap_err();
        assert_eq!(dead.location(), "ritual.summon.b.stdin.from");
        assert_eq!(
            dead.kind(),
            &GraphErrorKind::InputEdgeNeverActivated {
                producer: name("a"),
                consumer: name("b"),
            },
            "an edge no disposition activates is dead wiring wherever it came from"
        );
    }

    #[test]
    fn resolution_inputs_are_only_available_on_resolved() {
        assert!(validate(&routed_input("from", "policy.resolved = [\"b\"]")).is_ok());

        let rejected =
            validate(&routed_input("from", "policy.contract_failed = [\"b\"]")).unwrap_err();
        assert_eq!(rejected.location(), "ritual.summon.b.input[0].from");
        assert_eq!(
            rejected.kind(),
            &GraphErrorKind::ResolutionInputUnavailable {
                reference: SlotRef::parse("a.out").unwrap(),
                disposition: Disposition::ContractFailed,
            }
        );

        let rejected = validate(&routed_input(
            "from",
            "policy.resolved = [\"b\"]\npolicy.contract_failed = [\"b\"]",
        ))
        .unwrap_err();
        assert_eq!(
            rejected.kind(),
            &GraphErrorKind::ResolutionInputUnavailable {
                reference: SlotRef::parse("a.out").unwrap(),
                disposition: Disposition::ContractFailed,
            },
            "every activating disposition must be capable of supplying the binding"
        );
    }

    #[test]
    fn an_otherwise_route_is_not_proof_of_resolved_input_availability() {
        let error = validate(concat!(
            "entries = [\"a\"]\n",
            "[ritual.summon.a]\n",
            "command = [\"true\"]\n",
            "slots.out = { path = \"/out\", kind = \"file\" }\n",
            "route = [{ when = \"otherwise\", to = [\"b\"] }]\n",
            "[ritual.summon.b]\n",
            "command = [\"true\"]\n",
            "input = [{ from = \"a.out\", target = \"/in\", access = \"read\" }]\n",
        ))
        .expect_err("otherwise can match any disposition, including failure");

        assert!(matches!(
            error.kind(),
            GraphErrorKind::ResolutionInputUnavailable { reference, .. }
                if reference == &SlotRef::parse("a.out").unwrap()
        ));
    }

    #[test]
    fn evidence_inputs_are_failure_recovery_only() {
        assert!(
            validate(&routed_input(
                "evidence-from",
                concat!(
                    "policy.execution_failed = [\"b\"]\n",
                    "policy.contract_failed = [\"b\"]"
                ),
            ))
            .is_ok(),
            "both V1 Waking-backed failure dispositions may supply retained evidence"
        );

        for disposition in [
            Disposition::Resolved,
            Disposition::InputConflicted,
            Disposition::Abandoned,
            Disposition::Skipped,
        ] {
            let policy = format!("policy.{} = [\"b\"]", disposition.key());
            let rejected = validate(&routed_input("evidence-from", &policy)).unwrap_err();
            assert_eq!(
                rejected.kind(),
                &GraphErrorKind::EvidenceInputUnavailable {
                    reference: SlotRef::parse("a.out").unwrap(),
                    disposition,
                }
            );
        }
    }

    #[test]
    fn an_input_edge_must_be_activatable() {
        let rejected = validate(&routed_input("from", "policy.resolved = []")).unwrap_err();
        assert_eq!(rejected.location(), "ritual.summon.b.input[0].from");
        assert_eq!(
            rejected.kind(),
            &GraphErrorKind::InputEdgeNeverActivated {
                producer: name("a"),
                consumer: name("b"),
            }
        );
    }

    #[test]
    fn gather_and_project_inputs_do_not_use_summon_disposition_routing() {
        assert!(
            validate(concat!(
                "entries = [\"list\"]\n",
                "[ritual.summon.list]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"project.capture\", target = \"/src\", access = \"read\" }]\n",
                "slots.items = { path = \"/items.json\", kind = \"collection\" }\n",
                "[ritual.summon.run]\n",
                "command = [\"true\"]\n",
                "slots.result = { path = \"/result\", kind = \"file\" }\n",
                "[ritual.summon.report]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"results.population\", target = \"/population\", access = \"read\" }]\n",
                "[ritual.expansion.runs]\n",
                "template = \"run\"\n",
                "collection = \"list.items\"\n",
                "key = \"id\"\n",
                "item = { target = \"/item\", access = \"read\" }\n",
                "[ritual.gather.results]\n",
                "expansion = \"runs\"\n",
                "member-slot = \"result\"\n",
                "slots.population = { kind = \"collection\" }\n"
            ))
            .is_ok()
        );
    }
}
