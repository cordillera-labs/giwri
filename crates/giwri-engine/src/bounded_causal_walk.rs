//! Staged bounded causal input lookup over an explicitly supplied fact graph.
//!
//! The caller must build this graph from verified admission anchors and input
//! provenance, with visit paths from the selected lineage. This helper does
//! not read records, infer those edges, or authorize an input.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// One loop entry and its visit ordinal in an outer-to-inner scope path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisitStep {
    pub entry: String,
    pub ordinal: u32,
}

/// One verified causal fact and the producer activation, if it is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CausalFact<V> {
    pub id: u64,
    pub producer: Option<String>,
    pub predecessors: Vec<u64>,
    pub visit_path: Vec<VisitStep>,
    pub slots: BTreeMap<String, V>,
}

/// The selected producer and its slot, which can be absent independently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CausalSlotResolution<V> {
    pub producer_fact: Option<u64>,
    pub value: Option<V>,
}

/// The supplied causal graph cannot establish a unique answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CausalWalkError {
    DuplicateFact,
    MissingFact,
    CyclicHistory,
    AmbiguousProducer,
}

/// Find the causally latest producer within the reader's enclosing round.
///
/// The supplied anchors and every traversed predecessor must exist. A fact
/// whose path differs from the reader's enclosing-visit prefix is a boundary:
/// neither that fact nor its predecessors are visited. If the latest producer
/// did not write `slot`, its value is absent; older producers are not queried.
///
/// # Errors
///
/// Refuses duplicate or missing fact IDs, cyclic reachable history, and
/// incomparable latest producers. Reachability, visit paths, and slot contents
/// are caller-provided and are not verified against durable records here.
pub fn resolve_bounded_causal_slot<V: Clone>(
    facts: &[CausalFact<V>],
    anchors: &[u64],
    reader_path: &[VisitStep],
    producer: &str,
    slot: &str,
) -> Result<CausalSlotResolution<V>, CausalWalkError> {
    let mut by_id = BTreeMap::new();
    for fact in facts {
        if by_id.insert(fact.id, fact).is_some() {
            return Err(CausalWalkError::DuplicateFact);
        }
    }
    let bound = &reader_path[..reader_path.len().saturating_sub(1)];
    let mut reachable = BTreeSet::new();
    let mut pending = anchors.to_vec();
    while let Some(id) = pending.pop() {
        let fact = by_id.get(&id).ok_or(CausalWalkError::MissingFact)?;
        if !fact.visit_path.iter().zip(bound).all(|(a, b)| a == b) || !reachable.insert(id) {
            continue;
        }
        pending.extend(fact.predecessors.iter().copied());
    }

    // A verified causal history is acyclic. Refuse a malformed graph rather
    // than silently turning a cycle into an arbitrary "latest" producer.
    let mut incoming: BTreeMap<u64, usize> = reachable.iter().map(|id| (*id, 0)).collect();
    for id in &reachable {
        for predecessor in &by_id[id].predecessors {
            if let Some(count) = incoming.get_mut(predecessor) {
                *count += 1;
            }
        }
    }
    let mut queue: VecDeque<_> = incoming
        .iter()
        .filter_map(|(id, count)| (*count == 0).then_some(*id))
        .collect();
    let mut processed = 0;
    while let Some(id) = queue.pop_front() {
        processed += 1;
        for predecessor in &by_id[&id].predecessors {
            if let Some(count) = incoming.get_mut(predecessor) {
                *count -= 1;
                if *count == 0 {
                    queue.push_back(*predecessor);
                }
            }
        }
    }
    if processed != reachable.len() {
        return Err(CausalWalkError::CyclicHistory);
    }

    let hits: BTreeSet<_> = reachable
        .iter()
        .copied()
        .filter(|id| by_id[id].producer.as_deref() == Some(producer))
        .collect();
    let mut older = BTreeSet::new();
    for hit in &hits {
        let mut seen = BTreeSet::new();
        let mut pending = by_id[hit].predecessors.clone();
        while let Some(id) = pending.pop() {
            if !reachable.contains(&id) || !seen.insert(id) {
                continue;
            }
            if hits.contains(&id) {
                older.insert(id);
            }
            pending.extend(by_id[&id].predecessors.iter().copied());
        }
    }
    let mut latest = hits.difference(&older);
    let Some(id) = latest.next() else {
        return Ok(CausalSlotResolution {
            producer_fact: None,
            value: None,
        });
    };
    if latest.next().is_some() {
        return Err(CausalWalkError::AmbiguousProducer);
    }
    Ok(CausalSlotResolution {
        producer_fact: Some(*id),
        value: by_id[id].slots.get(slot).cloned(),
    })
}
