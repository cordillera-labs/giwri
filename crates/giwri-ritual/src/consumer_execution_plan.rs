//! What an executor of a consumer-declared Ritual runs: the admission model
//! validation proved its properties on, read back without a second
//! derivation.
//!
//! Every index in this plan is a node position in [`ConsumerExecutionPlan::nodes`]
//! or a loop position in [`ConsumerExecutionPlan::loops`]. Nothing here is
//! recomputed from the authored file: alternatives, frontiers, decision
//! points, the loop forest, computed scopes, continuation-only members, and
//! the classification of previous-visit inputs are the exact values the
//! reachable-state analysis explored.

use crate::AdmissionCondition;
use crate::admission_model::{
    AdmissionModel, AtomTest, ModelAlternative, ModelSource, NodeKind as ModelKind,
};
use giwri_domain::Disposition;
use giwri_grammar::{CohortOutcome, FailFast, Name};
use std::collections::{BTreeMap, BTreeSet};

/// What kind of fact source a plan node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanNodeKind {
    /// A Summon, which runs a process or crosses a boundary.
    Summon,
    /// A concurrency group's cohort result.
    Group,
    /// An expansion site.
    Site,
    /// A Gather over an expansion's population.
    Gather,
    /// A loop's exhaustion fact.
    Exhaustion,
}

/// What one input, state side, or collection reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanSource {
    /// A resolved slot of a producer.
    Slot(usize, Name),
    /// A producer's settled disposition projection.
    Disposition(usize),
    /// A failed producer's retained candidate of one slot.
    Evidence(usize, Name),
    /// One engine-selected state of a loop entry.
    State(usize, Name),
    /// A loop entry's visit ordinal.
    VisitNumber(usize),
    /// A loop entry's visit budget.
    VisitLimit(usize),
    /// A value fixed before any producer runs, or the expansion item.
    Given,
}

// clone-accepted: the plan is the validator's model published as its own public vocabulary; sharing the private model type would expose it, so the one-line projection is restated.
impl PlanSource {
    /// The producer node the source reads, if any.
    #[must_use]
    pub const fn producer(&self) -> Option<usize> {
        match self {
            Self::Slot(node, _)
            | Self::Disposition(node)
            | Self::Evidence(node, _)
            | Self::State(node, _)
            | Self::VisitNumber(node)
            | Self::VisitLimit(node) => Some(*node),
            Self::Given => None,
        }
    }

    fn of(source: &ModelSource) -> Self {
        match source {
            ModelSource::Slot(node, slot) => Self::Slot(*node, slot.clone()),
            ModelSource::Disposition(node) => Self::Disposition(*node),
            ModelSource::Evidence(node, slot) => Self::Evidence(*node, slot.clone()),
            ModelSource::State(node, name) => Self::State(*node, name.clone()),
            ModelSource::VisitNumber(node) => Self::VisitNumber(*node),
            ModelSource::VisitLimit(node) => Self::VisitLimit(*node),
            ModelSource::Given => Self::Given,
        }
    }
}

/// One input of a node, in authored order: the declared inputs, then stdin,
/// then a Publish boundary's source. A site's one input is its collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanInput {
    /// What the input reads.
    pub source: PlanSource,
    /// Whether the input may be absent.
    pub optional: bool,
    /// The classifier node and label that decide whether this input is a
    /// required current-occurrence value.
    pub guard: Option<(usize, Name)>,
    /// Whether the walk may resolve this input to an earlier visit.
    pub previous: bool,
    /// The loop whose earlier visits a previous-visit input reads.
    pub previous_loop: Option<usize>,
}

/// One declared state of a loop entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanState {
    /// The declared state name.
    pub name: Name,
    /// The source selected on visit 1.
    pub initial: PlanSource,
    /// The source selected on every later visit.
    pub previous: PlanSource,
}

/// What one atom of an alternative tests on its producer's settled fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanTest {
    /// The resolved producer carries at least one of these labels.
    Labels(BTreeSet<Name>),
    /// The producer settled with this disposition.
    Disposition(Disposition),
    /// A test on an observed value, detail, or attempt: an index into the
    /// producer's [`PlanNode::tests`].
    Observed(usize),
    /// The producer exists only by settling, as an exhaustion does.
    Settled,
}

/// One normalized atom of an alternative.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanAtom {
    /// The producer node the atom is evaluated on.
    pub producer: usize,
    /// What it tests.
    pub test: PlanTest,
}

/// One admission alternative, as validation compiled it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanAlternative {
    /// The normalized conditions, in canonical order.
    pub conditions: Vec<AdmissionCondition>,
    /// The atoms indexed from those conditions.
    pub atoms: Vec<PlanAtom>,
    /// Every node the alternative requires.
    pub requirements: BTreeSet<usize>,
    /// The requirements that are not skeleton ancestors of another.
    pub frontier: BTreeSet<usize>,
    /// For `again`, the frontier of the atoms alone.
    pub decision_point: BTreeSet<usize>,
}

impl PlanAlternative {
    fn of(alternative: &ModelAlternative) -> Self {
        Self {
            conditions: alternative.conditions.clone(),
            atoms: alternative
                .atoms
                .iter()
                .map(|atom| PlanAtom {
                    producer: atom.producer,
                    test: match &atom.test {
                        AtomTest::Labels(labels) => PlanTest::Labels(labels.clone()),
                        AtomTest::Disposition(disposition) => PlanTest::Disposition(*disposition),
                        AtomTest::Observed(test) => PlanTest::Observed(*test),
                        AtomTest::Settled => PlanTest::Settled,
                    },
                })
                .collect(),
            requirements: alternative.requirements.clone(),
            frontier: alternative.frontier.clone(),
            decision_point: alternative.decision_point.clone(),
        }
    }
}

/// A group's or Gather's cohort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanCohort {
    /// Static members, in declared order.
    pub members: Vec<usize>,
    /// The expansion site whose population is the cohort, if any.
    pub site: Option<usize>,
    /// The fail-fast stop, if declared.
    pub fail_fast: Option<FailFast>,
    /// The declared count outcomes.
    pub outcomes: BTreeMap<Name, CohortOutcome>,
    /// The slots a Gather resolves; a group has none.
    pub slots: BTreeSet<Name>,
}

/// One node of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanNode {
    /// The authored name; an exhaustion carries its loop entry's name.
    pub name: Name,
    /// What kind of fact source it is.
    pub kind: PlanNodeKind,
    /// The loop whose visits its occurrences live in; `None` is the root.
    pub scope: Option<usize>,
    /// The innermost loop it is a member of.
    pub member_loop: Option<usize>,
    /// The loop it is the entry of.
    pub entry_of: Option<usize>,
    /// The loop it is the exhaustion of.
    pub exhaustion_of: Option<usize>,
    /// The group it is a member of.
    pub group_of: Option<usize>,
    /// The expansion site it is the template of.
    pub template_of: Option<usize>,
    /// The template a site admits once per member.
    pub template: Option<usize>,
    /// A continuation-only member anchored at or after the decision point:
    /// it is admitted only when a continuation follows.
    pub runs_only_when_continuing: bool,
    /// Its inputs, in authored order.
    pub inputs: Vec<PlanInput>,
    /// Its declared state, by name.
    pub states: Vec<PlanState>,
    /// The alternatives of its `when`, or of a loop entry's first visit.
    pub first: Vec<PlanAlternative>,
    /// The alternatives of a loop entry's `again`.
    pub again: Vec<PlanAlternative>,
    /// The cohort of a group or Gather.
    pub cohort: Option<PlanCohort>,
    /// The value, detail and attempt conditions other nodes test on this
    /// one's settled result; [`PlanTest::Observed`] indexes them.
    pub tests: Vec<AdmissionCondition>,
}

/// One loop of the forest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanLoop {
    /// The entry node.
    pub entry: usize,
    /// Every member node, nested loops' members included.
    pub members: BTreeSet<usize>,
    /// The enclosing loop.
    pub parent: Option<usize>,
    /// The exhaustion node.
    pub exhaustion: usize,
}

/// The whole admission plan of one validated Ritual.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerExecutionPlan {
    nodes: Vec<PlanNode>,
    loops: Vec<PlanLoop>,
}

impl ConsumerExecutionPlan {
    pub(crate) fn of_model(
        model: &AdmissionModel,
        alphabets: &crate::admission_results::ResultAlphabets,
    ) -> Self {
        let nodes = model
            .nodes
            .iter()
            .enumerate()
            .map(|(index, node)| PlanNode {
                name: node.name.clone(),
                kind: plan_kind(node.kind),
                scope: model.scope[index],
                member_loop: model.member_loop[index],
                entry_of: node.entry_of,
                exhaustion_of: node.exhaustion_of,
                group_of: node.group_of,
                template_of: node.template_of,
                template: node.template,
                runs_only_when_continuing: model.continuation_only[index]
                    && model.runs_before_continuation[index],
                inputs: node
                    .inputs
                    .iter()
                    .map(|input| PlanInput {
                        source: PlanSource::of(&input.source),
                        optional: input.optional,
                        guard: input.guard.clone(),
                        previous: input.previous,
                        previous_loop: input.previous_loop,
                    })
                    .chain(node.collection.iter().map(|collection| PlanInput {
                        source: PlanSource::of(collection),
                        optional: false,
                        guard: None,
                        previous: false,
                        previous_loop: None,
                    }))
                    .collect(),
                states: node
                    .states
                    .iter()
                    .map(|state| PlanState {
                        name: state.name.clone(),
                        initial: PlanSource::of(&state.initial),
                        previous: PlanSource::of(&state.previous),
                    })
                    .collect(),
                first: model.first[index].iter().map(PlanAlternative::of).collect(),
                again: model.again[index].iter().map(PlanAlternative::of).collect(),
                cohort: node.cohort.as_ref().map(|cohort| PlanCohort {
                    members: cohort.members.clone(),
                    site: cohort.site,
                    fail_fast: cohort.fail_fast.clone(),
                    outcomes: cohort.outcomes.clone(),
                    slots: alphabets.derived[&node.name][0].slots.clone(),
                }),
                tests: alphabets.tests.get(&node.name).cloned().unwrap_or_default(),
            })
            .collect();
        let loops = model
            .loops
            .iter()
            .map(|item| PlanLoop {
                entry: item.entry,
                members: item.members.clone(),
                parent: item.parent,
                exhaustion: item.exhaustion,
            })
            .collect();
        Self { nodes, loops }
    }

    /// Every node, indexed as the plan's references are.
    #[must_use]
    pub fn nodes(&self) -> &[PlanNode] {
        &self.nodes
    }

    /// Every loop, indexed as the plan's references are.
    #[must_use]
    pub fn loops(&self) -> &[PlanLoop] {
        &self.loops
    }

    /// The node with this authored name, Summons, groups, sites and Gathers
    /// before exhaustions of the same name.
    #[must_use]
    pub fn node_named(&self, name: &Name) -> Option<usize> {
        self.nodes
            .iter()
            .position(|node| &node.name == name && node.kind != PlanNodeKind::Exhaustion)
    }

    /// Whether loop `outer` is `inner` or encloses it.
    // clone-accepted: the same parent walk as the validator's private model, over the plan's own published loop list.
    #[must_use]
    pub fn encloses(&self, outer: usize, inner: usize) -> bool {
        let mut current = Some(inner);
        while let Some(index) = current {
            if index == outer {
                return true;
            }
            current = self.loops[index].parent;
        }
        false
    }
}

const fn plan_kind(kind: ModelKind) -> PlanNodeKind {
    match kind {
        ModelKind::Summon => PlanNodeKind::Summon,
        ModelKind::Group => PlanNodeKind::Group,
        ModelKind::Site => PlanNodeKind::Site,
        ModelKind::Gather => PlanNodeKind::Gather,
        ModelKind::Exhaustion => PlanNodeKind::Exhaustion,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ValidatedConsumerRitual;
    use giwri_grammar::ConsumerRitualDocument;

    fn plan(text: &str) -> ConsumerExecutionPlan {
        let document = ConsumerRitualDocument::parse(text).expect("the specimen parses");
        ValidatedConsumerRitual::validate(document.into_plain().unwrap())
            .expect("the specimen validates")
            .execution_plan()
            .clone()
    }

    const RETRY: &str = concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "retry"
entries = ["attempt"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.limit]
kind = "json"
shape = { type = "integer", min = 1, max = 4 }
default = 3
[ritual.summon.attempt]
command = ["true"]
max_visits = { from = "invocation.limit" }
again = { producer = "attempt", outcome = "retry" }
input = [{ from = "attempt.iteration.number", env = "ROUND" }]
outcomes.ok = { exit = 0 }
outcomes.retry = { exit = 75 }
[ritual.summon.done]
command = ["true"]
when = { any = [{ producer = "attempt", outcome = "ok" }, { exhausted = "attempt" }] }
"#
    );

    #[test]
    fn a_loop_and_its_exit_are_read_off_the_validated_model() {
        let plan = plan(RETRY);
        let attempt = plan.node_named(&Name::new("attempt").unwrap()).unwrap();
        let done = plan.node_named(&Name::new("done").unwrap()).unwrap();
        assert_eq!(plan.node_named(&Name::new("missing").unwrap()), None);
        assert_eq!(plan.loops().len(), 1, "one loop: {:?}", plan.loops());
        let looped = &plan.loops()[0];
        assert_eq!(looped.entry, attempt);
        assert_eq!(looped.parent, None);
        assert!(looped.members.contains(&attempt));
        let exhaustion = &plan.nodes()[looped.exhaustion];
        assert_eq!(exhaustion.kind, PlanNodeKind::Exhaustion);
        assert_eq!(exhaustion.exhaustion_of, Some(0));
        let entry = &plan.nodes()[attempt];
        assert_eq!(entry.entry_of, Some(0));
        assert_eq!(entry.scope, Some(0));
        assert_eq!(entry.member_loop, Some(0));
        assert_eq!(entry.again.len(), 1);
        assert_eq!(
            entry.again[0].atoms,
            vec![PlanAtom {
                producer: attempt,
                test: PlanTest::Labels(BTreeSet::from([Name::new("retry").unwrap()])),
            }]
        );
        assert_eq!(entry.again[0].decision_point, BTreeSet::from([attempt]));
        assert_eq!(entry.first.len(), 1);
        assert!(entry.first[0].frontier.is_empty());
        assert_eq!(entry.inputs[0].source, PlanSource::VisitNumber(attempt));
        assert_eq!(entry.inputs[0].source.producer(), Some(attempt));
        let exit = &plan.nodes()[done];
        assert_eq!(exit.scope, None);
        assert_eq!(exit.first.len(), 2);
        assert!(
            exit.first
                .iter()
                .any(|alternative| alternative.atoms[0].test == PlanTest::Settled)
        );
        assert!(plan.encloses(0, 0));
        assert!(!exit.runs_only_when_continuing);
    }

    #[test]
    fn sources_guards_and_groups_survive_the_reading() {
        let plan = plan(concat!(
            "\n",
            giwri_grammar::schema_line!(),
            r#"[ritual]
name = "shapes"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.limit]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2
[ritual.summon.seed]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
outcomes.pick = { exit = 0 }
outcomes.other = { exit = 1 }
[ritual.summon.one]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.two]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.group.both]
members = ["one", "two"]
fail-fast = { stop-on = ["fail"] }
outcomes.ok = { all = "pass" }
outcomes.stopped = "stopped"
[ritual.summon.after]
command = ["true"]
when = { producer = "both", outcome = "ok" }
input = [
  { from = "seed.value", target = "/in/value", access = "read", when = { producer = "seed", outcome = "pick" } },
  { from = "seed.disposition", target = "/in/seed.json", access = "read" },
  { from = "invocation.limit", env = "LIMIT" },
]
"#
        ));
        let seed = plan.node_named(&Name::new("seed").unwrap()).unwrap();
        let group = plan.node_named(&Name::new("both").unwrap()).unwrap();
        let after = &plan.nodes()[plan.node_named(&Name::new("after").unwrap()).unwrap()];
        assert_eq!(
            after.inputs[0].guard,
            Some((seed, Name::new("pick").unwrap()))
        );
        assert_eq!(after.inputs[1].source, PlanSource::Disposition(seed));
        assert_eq!(after.inputs[2].source, PlanSource::Given);
        assert_eq!(after.inputs[2].source.producer(), None);
        let cohort = plan.nodes()[group].cohort.as_ref().unwrap();
        assert_eq!(cohort.members.len(), 2);
        assert!(cohort.fail_fast.is_some());
        assert_eq!(cohort.site, None);
        assert_eq!(cohort.outcomes.len(), 2);
        assert_eq!(plan.nodes()[group].kind, PlanNodeKind::Group);
        for member in &cohort.members {
            assert_eq!(plan.nodes()[*member].group_of, Some(group));
        }
    }

    #[test]
    fn every_model_source_and_test_has_a_plan_counterpart() {
        let slot = Name::new("out").unwrap();
        for (model, expected) in [
            (
                ModelSource::Slot(1, slot.clone()),
                PlanSource::Slot(1, slot),
            ),
            (ModelSource::Disposition(2), PlanSource::Disposition(2)),
            (
                ModelSource::Evidence(3, Name::new("e").unwrap()),
                PlanSource::Evidence(3, Name::new("e").unwrap()),
            ),
            (
                ModelSource::State(4, Name::new("s").unwrap()),
                PlanSource::State(4, Name::new("s").unwrap()),
            ),
            (ModelSource::VisitNumber(5), PlanSource::VisitNumber(5)),
            (ModelSource::VisitLimit(6), PlanSource::VisitLimit(6)),
            (ModelSource::Given, PlanSource::Given),
        ] {
            let read = PlanSource::of(&model);
            assert_eq!(read.producer(), model.producer());
            assert_eq!(read, expected);
        }
        let alternative = ModelAlternative {
            conditions: Vec::new(),
            atoms: vec![
                crate::admission_model::ModelAtom {
                    producer: 0,
                    test: AtomTest::Disposition(Disposition::ExecutionFailed),
                },
                crate::admission_model::ModelAtom {
                    producer: 0,
                    test: AtomTest::Observed(0),
                },
            ],
            requirements: BTreeSet::new(),
            frontier: BTreeSet::new(),
            decision_point: BTreeSet::new(),
        };
        let read = PlanAlternative::of(&alternative);
        assert_eq!(
            read.atoms[0].test,
            PlanTest::Disposition(Disposition::ExecutionFailed)
        );
        assert_eq!(read.atoms[1].test, PlanTest::Observed(0));
    }

    #[test]
    fn every_node_kind_is_named_by_the_plan() {
        for (model, expected) in [
            (ModelKind::Summon, PlanNodeKind::Summon),
            (ModelKind::Group, PlanNodeKind::Group),
            (ModelKind::Site, PlanNodeKind::Site),
            (ModelKind::Gather, PlanNodeKind::Gather),
            (ModelKind::Exhaustion, PlanNodeKind::Exhaustion),
        ] {
            assert_eq!(plan_kind(model), expected);
        }
    }

    #[test]
    fn a_nested_loop_does_not_enclose_its_parent() {
        let plan = plan(include_str!(
            "../../giwri-cli/tests/fixtures/admission-feature-loop.toml"
        ));
        let (inner, outer) = (0..plan.loops().len())
            .find_map(|index| plan.loops()[index].parent.map(|parent| (index, parent)))
            .expect("the feature loop nests a loop");
        assert!(plan.encloses(outer, inner));
        assert!(plan.encloses(inner, inner));
        assert!(!plan.encloses(inner, outer));
    }
}
