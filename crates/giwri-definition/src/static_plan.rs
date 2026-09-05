//! A deterministic static execution-planning order over a validated graph.
//!
//! A [`StaticPlan`] is not a persisted or hashed identity — it carries no
//! digest domain of its own and is not part of the frozen persistence
//! contract in `docs/persistence-schema-freeze-requirements.md`. It is a
//! planning convenience computed from facts that contract already settles:
//! the derived edge set and the structural relations
//! [`crate::graph::ValidatedRitual::validate`] derives. Two different
//! deterministic engines building a plan from the same validated graph must
//! reach the same plan, but nothing here claims to be new schema.
//!
//! # Topological order
//!
//! The plan orders every Summon so that a producer always precedes every
//! consumer reachable from it, by Kahn's algorithm over the union of the
//! derived edge set and the structural relations, breaking every tie
//! lexicographically by name: the "ready" set at each step — nodes with no
//! remaining unprocessed predecessor — is walked in `Name` order rather than
//! discovery order, so the plan does not depend on iteration order over any
//! hash-based collection or on authored declaration order.
//!
//! Expansion sites and gathers are real structural dependencies (an
//! expansion site waits on its collection producer; both its template and
//! the gathers over its population wait on it) but are not Summons, so they
//! participate in the topological walk and then are dropped from the
//! reported order and ranks. Concretely: `list.items` before the expansion
//! site before both the template and the gather before the gather's
//! consumers still holds precedence-wise, but only the Summons among them
//! are listed. A template and a gather over the same site may therefore
//! share a rank: what makes the gather wait for the template's mapped
//! Activations is the runtime population of that expansion instance, not a
//! static edge.
//! An expansion template therefore appears in the plan positioned exactly
//! where its structural relations place it, never inferred from an incoming
//! edge — a template has none.
//!
//! # Ranks
//!
//! [`StaticPlan::ranks`] groups Summons into waves by topological depth: each
//! wave is exactly the "ready" set Kahn's algorithm consumes in one step,
//! filtered to Summons and lexicographically sorted, in wave order. Two
//! Summons in the same wave have no dependency path between them and may be
//! planned in parallel; consecutive waves may still contain no Summon at all
//! (a wave was consumed entirely by expansion or gather wiring) and such an
//! empty wave is omitted rather than reported as a no-op step.
//! [`StaticPlan::order`] is the concatenation of every rank, in rank order.

use crate::graph::ValidatedRitual;
use crate::name::Name;
use std::collections::{BTreeMap, BTreeSet};

/// A deterministic execution-planning order and parallel-wave grouping over
/// one validated graph's Summons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticPlan {
    order: Vec<Name>,
    ranks: Vec<Vec<Name>>,
}

impl StaticPlan {
    /// Computes the plan: topological order over derived edges and
    /// structural relations, ties broken lexicographically by name.
    ///
    /// # Panics
    ///
    /// Never, for any `graph` [`ValidatedRitual::validate`] actually
    /// produced: every edge and structural relation it derives connects two
    /// declared producers, so every successor this walk visits is already a
    /// tracked node.
    #[must_use]
    pub fn compute(graph: &ValidatedRitual) -> Self {
        let ritual = graph.ritual();

        let mut nodes: BTreeSet<Name> = ritual.summons.keys().cloned().collect();
        nodes.extend(ritual.expansions.keys().cloned());
        nodes.extend(ritual.gathers.keys().cloned());

        let successors = graph.successors();

        let mut indegree: BTreeMap<Name, usize> =
            nodes.iter().cloned().map(|name| (name, 0)).collect();
        for targets in successors.values() {
            for target in targets {
                // Every edge and relation connects two declared producers, so
                // `target` is always a member of `nodes` and therefore of
                // `indegree`.
                *indegree
                    .get_mut(target)
                    .expect("edge and relation targets are declared producers") += 1;
            }
        }

        let mut remaining = nodes;
        let mut ranks: Vec<Vec<Name>> = Vec::new();
        while !remaining.is_empty() {
            // `graph` is already validated, so this walk can never stall on a
            // dependency cycle: `ready` is non-empty on every iteration.
            let ready: Vec<Name> = remaining
                .iter()
                .filter(|name| indegree[*name] == 0)
                .cloned()
                .collect();

            for name in &ready {
                remaining.remove(name);
                for target in successors.get(name).into_iter().flatten() {
                    *indegree
                        .get_mut(target)
                        .expect("edge and relation targets are declared producers") -= 1;
                }
            }

            let summon_wave: Vec<Name> = ready
                .into_iter()
                .filter(|name| ritual.summons.contains_key(name))
                .collect();
            if !summon_wave.is_empty() {
                ranks.push(summon_wave);
            }
        }

        let order = ranks.iter().flatten().cloned().collect();
        Self { order, ranks }
    }

    /// Every Summon in topological order, ties broken lexicographically.
    #[must_use]
    pub fn order(&self) -> &[Name] {
        &self.order
    }

    /// Summons grouped into parallel waves by topological depth, each wave
    /// sorted lexicographically, in wave order.
    #[must_use]
    pub fn ranks(&self) -> &[Vec<Name>] {
        &self.ranks
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::RitualDocument;
    use crate::graph::ValidatedRitual;
    use crate::worked_example::WORKED_EXAMPLE;

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    fn plan(text: &str) -> StaticPlan {
        let document = RitualDocument::parse(text).expect("fixture must parse");
        let graph = ValidatedRitual::validate(document.ritual).expect("fixture must validate");
        StaticPlan::compute(&graph)
    }

    /// The exact plan the worked example of the surface documentation
    /// produces: expansion and gather wiring positions `run-scenario`
    /// without appearing in the plan itself.
    #[test]
    fn the_worked_examples_plan_is_exact() {
        let computed = plan(WORKED_EXAMPLE);

        assert_eq!(
            computed.order(),
            [
                name("fetch-sources"),
                name("build"),
                name("list-scenarios"),
                name("lint"),
                name("unit-tests"),
                name("audit-log"),
                name("diagnose"),
                name("run-scenario"),
                name("report"),
                name("observe-external"),
                name("vigil"),
                name("publish-report"),
            ]
        );

        assert_eq!(
            computed.ranks(),
            [
                vec![name("fetch-sources")],
                vec![name("build"), name("list-scenarios")],
                vec![name("lint"), name("unit-tests")],
                vec![name("audit-log"), name("diagnose"), name("run-scenario")],
                vec![name("report")],
                vec![name("observe-external")],
                vec![name("vigil")],
                vec![name("publish-report")],
            ]
        );
    }

    /// The plan does not depend on the order Summons were declared in.
    #[test]
    fn the_plan_is_independent_of_authored_declaration_order() {
        let reordered = concat!(
            "giwri_schema = \"0.3.1\"\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"r\"\n",
            "entries = [\"fetch-sources\"]\n",
            "[ritual.summon.report]\n",
            "command = [\"true\"]\n",
            "input = [\n",
            "  { from = \"unit-tests.test-report\", target = \"/t.json\", access = \"read\" },\n",
            "  { from = \"lint.lint-report\",       target = \"/l.json\", access = \"read\" },\n",
            "]\n",
            "[ritual.summon.lint]\n",
            "command = [\"true\"]\n",
            "input = [{ from = \"build.artifacts\", target = \"/dist/\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/results/lint.json\" }]\n",
            "slots.lint-report = { path = \"/results/lint.json\", kind = \"file\" }\n",
            "[ritual.summon.unit-tests]\n",
            "command = [\"true\"]\n",
            "input = [{ from = \"build.artifacts\", target = \"/dist/\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/results/report.json\" }]\n",
            "slots.test-report = { path = \"/results/report.json\", kind = \"file\" }\n",
            "[ritual.summon.build]\n",
            "command = [\"true\"]\n",
            "input = [{ from = \"fetch-sources.sources\", target = \"/workspace/\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
            "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
            "[ritual.summon.fetch-sources]\n",
            "command = [\"true\"]\n",
            "binding = [{ kind = \"create\", path = \"/workspace/\" }]\n",
            "slots.sources = { path = \"/workspace/\", kind = \"tree\" }\n"
        );
        let canonical = concat!(
            "giwri_schema = \"0.3.1\"\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"r\"\n",
            "entries = [\"fetch-sources\"]\n",
            "[ritual.summon.fetch-sources]\n",
            "command = [\"true\"]\n",
            "binding = [{ kind = \"create\", path = \"/workspace/\" }]\n",
            "slots.sources = { path = \"/workspace/\", kind = \"tree\" }\n",
            "[ritual.summon.build]\n",
            "command = [\"true\"]\n",
            "input = [{ from = \"fetch-sources.sources\", target = \"/workspace/\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
            "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
            "[ritual.summon.lint]\n",
            "command = [\"true\"]\n",
            "input = [{ from = \"build.artifacts\", target = \"/dist/\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/results/lint.json\" }]\n",
            "slots.lint-report = { path = \"/results/lint.json\", kind = \"file\" }\n",
            "[ritual.summon.unit-tests]\n",
            "command = [\"true\"]\n",
            "input = [{ from = \"build.artifacts\", target = \"/dist/\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/results/report.json\" }]\n",
            "slots.test-report = { path = \"/results/report.json\", kind = \"file\" }\n",
            "[ritual.summon.report]\n",
            "command = [\"true\"]\n",
            "input = [\n",
            "  { from = \"lint.lint-report\",       target = \"/l.json\", access = \"read\" },\n",
            "  { from = \"unit-tests.test-report\", target = \"/t.json\", access = \"read\" },\n",
            "]\n"
        );

        assert_eq!(plan(reordered), plan(canonical));
    }

    /// A pair with no expansion wiring: the simplest possible plan.
    #[test]
    fn a_wired_pair_plans_producer_before_consumer() {
        let text = concat!(
            "giwri_schema = \"0.3.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"a\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\n",
            "slots.out = { path = \"/a-out\", kind = \"file\" }\n",
            "[ritual.summon.b]\ncommand = [\"true\"]\n",
            "input = [{ from = \"a.out\", target = \"/in\", access = \"read\" }]\n"
        );
        let computed = plan(text);
        assert_eq!(computed.order(), [name("a"), name("b")]);
        assert_eq!(computed.ranks(), [vec![name("a")], vec![name("b")]]);
    }

    #[test]
    fn plans_are_plain_comparable_values() {
        let computed = plan(concat!(
            "giwri_schema = \"0.3.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n"
        ));
        let cloned = computed.clone();
        assert_eq!(cloned, computed);
        assert!(format!("{computed:?}").contains("only"));
    }
}
