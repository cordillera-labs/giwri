//! Pure pieces of the computed-scope analysis.

use std::collections::{BTreeMap, BTreeSet};

/// Refusal from deriving a free node's scope from explicitly lifted facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NonMemberScopeError<L> {
    /// Supplied lifted frontier scopes do not lie on one nesting chain (§5.2).
    NotOneChain,
    /// A supplied lifted scope is absent from the traversed loop-parent chains.
    UnknownLoop(L),
    /// A traversed parent chain contains a loop.
    CyclicParent(L),
}

/// What the abstract scope state says about one producer in one reachable
/// state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FactSettlement {
    /// The producer is visible but has not settled yet.
    Unsettled,
    /// The producer settled with this result identity.
    Settled(usize),
    /// The scope state cannot determine the producer's settlement.
    Unknown,
}

/// Classify whether the selected result facts are once facts of a loop.
///
/// `observations` must include every reachable abstract state in that loop's
/// scope, with the correct continuing flag and settlement projection for the
/// producer. `fact_results` must be the exact result identities selected by
/// frontier restriction (atoms and required slots). This is the spike's
/// `once_in` predicate over already-computed explorer output: a matching
/// settlement or an unknown projection in any continuing state means the fact
/// is not once. It does not build abstract states, decide reachability, infer
/// continuing states, or derive `fact_results`.
#[must_use]
pub fn is_once_fact_on_continuing_visits(
    observations: &[(bool, FactSettlement)],
    fact_results: &BTreeSet<usize>,
) -> bool {
    !observations.iter().any(|(continuing, settlement)| {
        *continuing
            && match settlement {
                FactSettlement::Unsettled => false,
                FactSettlement::Settled(result) => fact_results.contains(result),
                FactSettlement::Unknown => true,
            }
    })
}

/// Lift one fact from its producer's scope while that fact is once at the
/// current loop, following §5.2.
///
/// `once_scopes` must be the scopes where the reachable-state analysis has
/// already established that the particular fact/result is once. This helper
/// only applies that classification to the parent chain; it does not compute
/// fact alphabets, once-fact status, or reachability. `None` means the producer
/// starts at root, and lifting an inner fact through every once scope also
/// returns root.
///
/// # Errors
///
/// Refuses an unknown traversed loop or a cycle among traversed parents. It
/// does not inspect parent-map entries beyond the first loop where the fact is
/// not once.
pub fn lift_fact_scope<L: Clone + Ord>(
    loop_parents: &BTreeMap<L, Option<L>>,
    producer_scope: Option<L>,
    once_scopes: &BTreeSet<L>,
) -> Result<Option<L>, NonMemberScopeError<L>> {
    let Some(mut current) = producer_scope else {
        return Ok(None);
    };
    let mut visited = BTreeSet::new();
    loop {
        if !visited.insert(current.clone()) {
            return Err(NonMemberScopeError::CyclicParent(current));
        }
        let parent = loop_parents
            .get(&current)
            .ok_or_else(|| NonMemberScopeError::UnknownLoop(current.clone()))?;
        if !once_scopes.contains(&current) {
            return Ok(Some(current));
        }
        let Some(outer) = parent else {
            return Ok(None);
        };
        current.clone_from(outer);
    }
}

/// Choose the deepest scope among the lifted frontier facts of a non-member.
///
/// `loop_parents` must be the parent relation from the computed loop forest.
/// `alternatives` must contain the scope of each frontier fact after the
/// reference model's once-fact lifting analysis. This helper checks the
/// §5.2 one-chain condition and selects the deepest scope, but does not derive
/// frontier facts, once-fact status, or reachability.
///
/// # Errors
///
/// Refuses incomparable scopes, unknown loops, and cyclic parent relations.
/// Only parent chains reached from a supplied `Some(scope)` are checked; unused
/// entries in `loop_parents` are not inspected.
pub fn compute_non_member_scope<L: Clone + Ord>(
    loop_parents: &BTreeMap<L, Option<L>>,
    alternatives: &[Vec<Option<L>>],
) -> Result<Option<L>, NonMemberScopeError<L>> {
    let scopes: BTreeSet<_> = alternatives
        .iter()
        .flat_map(|facts| facts.iter().flatten().cloned())
        .collect();
    let mut ancestors = BTreeMap::new();
    for scope in &scopes {
        let mut chain = BTreeSet::new();
        let mut current = Some(scope.clone());
        while let Some(name) = current.take() {
            if !chain.insert(name.clone()) {
                return Err(NonMemberScopeError::CyclicParent(name));
            }
            current.clone_from(
                loop_parents
                    .get(&name)
                    .ok_or_else(|| NonMemberScopeError::UnknownLoop(name.clone()))?,
            );
        }
        ancestors.insert(scope.clone(), chain);
    }
    let on_one_chain = scopes.iter().all(|left| {
        scopes.iter().all(|right| {
            ancestors
                .get(left)
                .is_some_and(|chain| chain.contains(right))
                || ancestors
                    .get(right)
                    .is_some_and(|chain| chain.contains(left))
        })
    });
    if !on_one_chain {
        return Err(NonMemberScopeError::NotOneChain);
    }
    Ok(scopes
        .iter()
        .find(|scope| {
            scopes.iter().all(|other| {
                ancestors
                    .get(scope)
                    .is_some_and(|chain| chain.contains(other))
            })
        })
        .cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cyclic_parent_relation_is_refused() {
        let parents = BTreeMap::from([(0, Some(1)), (1, Some(0))]);
        assert_eq!(
            lift_fact_scope(&parents, Some(0), &BTreeSet::from([0, 1])),
            Err(NonMemberScopeError::CyclicParent(0))
        );
        assert_eq!(
            compute_non_member_scope(&parents, &[vec![Some(0)]]),
            Err(NonMemberScopeError::CyclicParent(0))
        );
        assert_eq!(
            lift_fact_scope(&parents, Some(2), &BTreeSet::new()),
            Err(NonMemberScopeError::UnknownLoop(2))
        );
        assert_eq!(
            compute_non_member_scope(&parents, &[vec![Some(2)]]),
            Err(NonMemberScopeError::UnknownLoop(2))
        );
    }
}
