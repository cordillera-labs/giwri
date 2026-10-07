//! Infers the one bounded control cycle allowed by the proposed first slice.
//!
//! The author supplies a visit ceiling on the entry Summon, not a second
//! declaration of graph connectivity. This analysis deliberately consumes
//! only normalized node/edge sets: authored order, policy evaluation order,
//! and worker completion order cannot influence the inferred back edge.

use giwri_grammar::Name;
use std::collections::{BTreeMap, BTreeSet};

/// One structured cycle inferred from authored control connectivity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredCycle {
    /// The Summon carrying `max_visits` and `carry` declarations.
    pub entry: Name,
    /// The unique edge whose removal makes the cycle body a DAG.
    pub back_edge: (Name, Name),
    /// All Summons in the cyclic strongly connected component.
    pub members: BTreeSet<Name>,
}

/// A graph shape the first bounded-recurrence slice cannot execute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecurrenceError {
    /// An edge refers to a node outside the supplied node set.
    UnknownEdgeEndpoint,
    /// A cycle exists but no visit ceiling is authored on its entry.
    UnboundedCycle,
    /// A ceiling is authored on a Summon that is not in a cycle.
    BoundOutsideCycle,
    /// The first slice admits one cyclic component, not two independent loops.
    MultipleCycles,
    /// The annotated entry is not the only externally reachable cycle member.
    MultipleEntries,
    /// No single edge into the entry breaks all cycles in the component.
    AmbiguousBackEdge,
}

/// Infer the one cycle and back edge from the derived control graph.
///
/// `bounded_entry` is the Summon with an authored `max_visits`; it is not an
/// authored region or back-edge declaration. Acyclic graphs without one return
/// `None`. All other shapes fail closed until later slices define them.
///
/// # Errors
///
/// Returns [`RecurrenceError`] for unknown endpoints, an unbounded cycle, a
/// misplaced bound, multiple cycles, multiple entries, or an ambiguous back
/// edge.
pub fn infer_bounded_cycle(
    nodes: &BTreeSet<Name>,
    edges: &BTreeSet<(Name, Name)>,
    bounded_entry: Option<&Name>,
) -> Result<Option<InferredCycle>, RecurrenceError> {
    let mut forward = nodes
        .iter()
        .cloned()
        .map(|node| (node, BTreeSet::new()))
        .collect::<BTreeMap<_, _>>();
    let mut reverse = forward.clone();
    for (from, to) in edges {
        let Some(successors) = forward.get_mut(from) else {
            return Err(RecurrenceError::UnknownEdgeEndpoint);
        };
        successors.insert(to.clone());
        let Some(predecessors) = reverse.get_mut(to) else {
            return Err(RecurrenceError::UnknownEdgeEndpoint);
        };
        predecessors.insert(from.clone());
    }

    // Iterative Kosaraju avoids recursive DFS on an authored graph of
    // untrusted size. BTree ordering makes diagnostics and results stable.
    let mut visited = BTreeSet::new();
    let mut finish_order = Vec::with_capacity(nodes.len());
    for start in nodes {
        let mut stack = vec![(start.clone(), false)];
        while let Some((node, finishing)) = stack.pop() {
            if finishing {
                finish_order.push(node);
                continue;
            }
            if !visited.insert(node.clone()) {
                continue;
            }
            stack.push((node.clone(), true));
            for next in forward[&node].iter().rev() {
                if !visited.contains(next) {
                    stack.push((next.clone(), false));
                }
            }
        }
    }

    visited.clear();
    let mut cyclic = Vec::new();
    for start in finish_order.into_iter().rev() {
        if !visited.insert(start.clone()) {
            continue;
        }
        let mut members = BTreeSet::from([start.clone()]);
        let mut stack = vec![start];
        while let Some(node) = stack.pop() {
            for previous in &reverse[&node] {
                if visited.insert(previous.clone()) {
                    members.insert(previous.clone());
                    stack.push(previous.clone());
                }
            }
        }
        if members.len() > 1
            || members
                .iter()
                .any(|node| edges.contains(&(node.clone(), node.clone())))
        {
            cyclic.push(members);
        }
    }

    let Some(members) = cyclic.pop() else {
        return if bounded_entry.is_some() {
            Err(RecurrenceError::BoundOutsideCycle)
        } else {
            Ok(None)
        };
    };
    if !cyclic.is_empty() {
        return Err(RecurrenceError::MultipleCycles);
    }
    let Some(entry) = bounded_entry else {
        return Err(RecurrenceError::UnboundedCycle);
    };
    if !members.contains(entry) {
        return Err(RecurrenceError::BoundOutsideCycle);
    }
    if edges
        .iter()
        .any(|(from, to)| !members.contains(from) && members.contains(to) && to != entry)
    {
        return Err(RecurrenceError::MultipleEntries);
    }

    let candidates = edges
        .iter()
        .filter(|(from, to)| members.contains(from) && to == entry)
        .filter(|edge| acyclic_without(&members, edges, edge))
        .collect::<Vec<_>>();
    let [back_edge] = candidates.as_slice() else {
        return Err(RecurrenceError::AmbiguousBackEdge);
    };
    Ok(Some(InferredCycle {
        entry: entry.clone(),
        back_edge: (*back_edge).clone(),
        members,
    }))
}

fn acyclic_without(
    members: &BTreeSet<Name>,
    edges: &BTreeSet<(Name, Name)>,
    removed: &(Name, Name),
) -> bool {
    let mut indegree = members
        .iter()
        .cloned()
        .map(|node| (node, 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut forward = members
        .iter()
        .cloned()
        .map(|node| (node, Vec::new()))
        .collect::<BTreeMap<_, _>>();
    for (from, to) in edges {
        if !(from == &removed.0 && to == &removed.1)
            && members.contains(from)
            && members.contains(to)
        {
            indegree.entry(to.clone()).and_modify(|count| *count += 1);
            forward.entry(from.clone()).or_default().push(to.clone());
        }
    }
    let mut ready = indegree
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(node, _)| node.clone())
        .collect::<BTreeSet<_>>();
    let mut seen = 0;
    while let Some(node) = ready.pop_first() {
        seen += 1;
        for next in &forward[&node] {
            let count = indegree
                .get_mut(next)
                .expect("edge endpoints belong to component");
            *count -= 1;
            if *count == 0 {
                ready.insert(next.clone());
            }
        }
    }
    seen == members.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(values: &[&str]) -> BTreeSet<Name> {
        values
            .iter()
            .map(|value| Name::new(*value).unwrap())
            .collect()
    }

    fn edges(values: &[(&str, &str)]) -> BTreeSet<(Name, Name)> {
        values
            .iter()
            .map(|(from, to)| (Name::new(*from).unwrap(), Name::new(*to).unwrap()))
            .collect()
    }

    #[test]
    fn parallel_body_and_exit_have_one_inferred_back_edge() {
        let nodes = names(&["review", "summarize", "check", "decide", "fold", "report"]);
        let edges = edges(&[
            ("review", "summarize"),
            ("review", "check"),
            ("summarize", "decide"),
            ("check", "decide"),
            ("decide", "fold"),
            ("decide", "report"),
            ("fold", "review"),
        ]);
        let entry = Name::new("review").unwrap();
        let cycle = infer_bounded_cycle(&nodes, &edges, Some(&entry))
            .unwrap()
            .unwrap();
        assert_eq!(cycle.back_edge, (Name::new("fold").unwrap(), entry));
        assert!(!cycle.members.contains(&Name::new("report").unwrap()));
        assert_eq!(cycle.members.len(), 5);
    }

    #[test]
    fn acyclic_graph_needs_no_annotation() {
        assert_eq!(
            infer_bounded_cycle(&names(&["a", "b"]), &edges(&[("a", "b")]), None),
            Ok(None)
        );
    }

    #[test]
    fn an_acyclic_graph_rejects_an_unused_cycle_annotation() {
        let entry = Name::new("a").unwrap();
        assert_eq!(
            infer_bounded_cycle(&names(&["a", "b"]), &edges(&[("a", "b")]), Some(&entry)),
            Err(RecurrenceError::BoundOutsideCycle)
        );
    }

    #[test]
    fn unknown_edge_endpoints_are_rejected_on_either_side() {
        let nodes = names(&["a"]);
        assert_eq!(
            infer_bounded_cycle(&nodes, &edges(&[("missing", "a")]), None),
            Err(RecurrenceError::UnknownEdgeEndpoint)
        );
        assert_eq!(
            infer_bounded_cycle(&nodes, &edges(&[("a", "missing")]), None),
            Err(RecurrenceError::UnknownEdgeEndpoint)
        );
    }

    #[test]
    fn cycle_without_ceiling_is_refused() {
        assert_eq!(
            infer_bounded_cycle(&names(&["a", "b"]), &edges(&[("a", "b"), ("b", "a")]), None),
            Err(RecurrenceError::UnboundedCycle)
        );
    }

    #[test]
    fn ceiling_on_noncycle_node_is_refused() {
        let entry = Name::new("c").unwrap();
        assert_eq!(
            infer_bounded_cycle(
                &names(&["a", "b", "c"]),
                &edges(&[("a", "b"), ("b", "a")]),
                Some(&entry)
            ),
            Err(RecurrenceError::BoundOutsideCycle)
        );
    }

    #[test]
    fn second_external_entry_is_refused() {
        let entry = Name::new("a").unwrap();
        assert_eq!(
            infer_bounded_cycle(
                &names(&["a", "b", "outside"]),
                &edges(&[("a", "b"), ("b", "a"), ("outside", "b")]),
                Some(&entry)
            ),
            Err(RecurrenceError::MultipleEntries)
        );
    }

    #[test]
    fn several_feedback_edges_are_refused() {
        let entry = Name::new("a").unwrap();
        assert_eq!(
            infer_bounded_cycle(
                &names(&["a", "b", "c"]),
                &edges(&[("a", "b"), ("a", "c"), ("b", "a"), ("c", "a")]),
                Some(&entry)
            ),
            Err(RecurrenceError::AmbiguousBackEdge)
        );
    }

    #[test]
    fn second_cycle_is_refused() {
        let entry = Name::new("a").unwrap();
        assert_eq!(
            infer_bounded_cycle(
                &names(&["a", "b", "c", "d"]),
                &edges(&[("a", "b"), ("b", "a"), ("c", "d"), ("d", "c")]),
                Some(&entry)
            ),
            Err(RecurrenceError::MultipleCycles)
        );
    }

    #[test]
    fn a_single_self_loop_is_a_bounded_cycle() {
        let entry = Name::new("a").unwrap();
        let cycle = infer_bounded_cycle(&names(&["a"]), &edges(&[("a", "a")]), Some(&entry))
            .unwrap()
            .unwrap();
        assert_eq!(cycle.back_edge, (entry.clone(), entry));
    }
}
