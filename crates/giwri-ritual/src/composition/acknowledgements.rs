//! Acknowledgements across the Alcove boundary (plan §3 step 7).
//!
//! Each document acknowledges reports about its own nodes. A fill's entries
//! on its result producer's outcomes and dispositions exist only to keep it
//! strict-clean on its own, so composing drops them: composed, those cases
//! are the Alcove's, and only the parent may acknowledge them. Every other
//! fill entry keeps today's strict staleness rule. A parent entry keyed by an
//! Alcove is checked against the contract when parsed, and is refused as
//! stale composed only when the parent's own claimants alone cover its case.
//! A parent `timing_dependent_input` qualifier naming an Alcove output is
//! checked against the contract and stays exempt from composed staleness,
//! because whether that read is timing-dependent depends on a fill internal
//! the contract hides.

use super::checks::{AliasTarget, ParentAlias};
use super::rename::{Mapper, Role, Site};
use super::{Component, CompositionCode as Code, Fault};
use crate::{TopologyCaseKind, TopologyCoverage, TopologyProducer};
use giwri_grammar::{
    Acknowledgements, AdmissionValuePath, AdmissionValueSource, Alcove, ConsumerInputSource,
    ConsumerRitual, Disposition, Name, ReportKind, ReportQualifier,
};
use std::collections::{BTreeMap, BTreeSet};

/// Flattened `(node, kind, qualifier)` entries exempt from staleness.
pub(super) type Exempt = BTreeSet<(Name, ReportKind, ReportQualifier)>;

fn refuse(node: &Name, kind: ReportKind, message: impl Into<String>) -> Fault {
    Fault {
        code: Code::InvalidAlcoveReference,
        location: format!("ritual.acknowledge.{node}.{}", kind.keyword()),
        message: message.into(),
    }
}

/// A qualifier as written: a named report, or none for a node's one report.
fn spelling(qualifier: &ReportQualifier) -> &str {
    match qualifier {
        ReportQualifier::Named(named) => named,
        ReportQualifier::Whole => "",
    }
}

/// The parent's acknowledgements checked against its Alcoves' contracts,
/// and the aliased timing qualifiers that stay exempt from staleness.
pub(super) fn abstract_check(
    parent: &ConsumerRitual,
    alcoves: &BTreeMap<Name, Alcove>,
    targets: &BTreeMap<Name, AliasTarget>,
) -> Result<Exempt, Fault> {
    let mut exempt = Exempt::new();
    for (node, kinds) in &parent.acknowledge {
        for (kind, qualifiers) in kinds {
            if let Some(alcove) = alcoves.get(node) {
                for qualifier in qualifiers {
                    let named = spelling(qualifier);
                    let known = match kind {
                        ReportKind::UnhandledOutcome => alcove
                            .contract
                            .outcomes
                            .iter()
                            .any(|label| label.as_str() == named),
                        ReportKind::UnhandledFailure => Disposition::from_key(named).is_some(),
                        _ => {
                            return Err(refuse(
                                node,
                                *kind,
                                format!(
                                    "Alcove '{node}' is acknowledged only for its unhandled outcomes and dispositions"
                                ),
                            ));
                        }
                    };
                    if !known {
                        return Err(refuse(
                            node,
                            *kind,
                            format!("'{named}' is no outcome or disposition of Alcove '{node}'"),
                        ));
                    }
                }
            } else if *kind == ReportKind::TimingDependentInput {
                for qualifier in qualifiers {
                    if let Some(aliased) = aliased_read(parent, node, qualifier, alcoves, targets)?
                    {
                        exempt.insert((node.clone(), *kind, aliased));
                    }
                }
            }
        }
    }
    Ok(exempt)
}

/// A parent timing qualifier that names an Alcove output, aliased, or `None`
/// for one that names no Alcove.
fn aliased_read(
    parent: &ConsumerRitual,
    node: &Name,
    qualifier: &ReportQualifier,
    alcoves: &BTreeMap<Name, Alcove>,
    targets: &BTreeMap<Name, AliasTarget>,
) -> Result<Option<ReportQualifier>, Fault> {
    let kind = ReportKind::TimingDependentInput;
    let reference = spelling(qualifier);
    let named = AdmissionValuePath::parse(reference)
        .ok()
        .and_then(|path| match &path.source {
            AdmissionValueSource::Slot(slot) => alcoves
                .get(&slot.producer)
                .map(|alcove| (alcove, slot.clone(), path.clone())),
            _ => None,
        });
    let Some((alcove, slot, path)) = named else {
        return Ok(None);
    };
    if !alcove.contract.outputs.contains_key(&slot.slot) {
        return Err(refuse(
            node,
            kind,
            format!(
                "Alcove '{}' declares no output '{}'",
                slot.producer, slot.slot
            ),
        ));
    }
    let read_optionally = parent.summons.get(node).is_some_and(|summon| {
        summon.control.inputs.iter().any(|input| {
            input.optional()
                && matches!(&input.source, ConsumerInputSource::Semantic(read) if *read == path)
        })
    });
    if !read_optionally {
        return Err(refuse(
            node,
            kind,
            format!(
                "'{node}' does not read '{reference}' optionally, so that read cannot be timing-dependent"
            ),
        ));
    }
    let site = Site {
        location: format!("ritual.acknowledge.{node}.{}", kind.keyword()),
        role: Role::Qualifier,
    };
    let aliased = ParentAlias { alcoves: targets }.path(&path, &site)?;
    Ok(Some(ReportQualifier::Named(aliased.to_string())))
}

/// Where one flattened acknowledgement entry was written.
#[derive(Debug, Clone)]
struct Origin {
    component: Component,
    key: Name,
    /// Keyed by an Alcove, and aliased to its result producer.
    aliased: bool,
}

/// The flattened acknowledgements, merged by union, with each entry's origin.
#[derive(Debug, Clone, Default)]
pub(super) struct Merged {
    acknowledge: Acknowledgements,
    origins: BTreeMap<(Name, ReportKind), Origin>,
}

impl Merged {
    /// The parent's entries, `aliased` as the parent's rewrite made them.
    pub(super) fn of_parent(
        authored: &Acknowledgements,
        aliased: Acknowledgements,
        targets: &BTreeMap<Name, AliasTarget>,
    ) -> Self {
        let mut merged = Self::default();
        for (key, kinds) in authored {
            let target = targets.get(key);
            let node = target.map_or_else(|| key.clone(), |target| target.result.clone());
            for kind in kinds.keys() {
                merged.origins.insert(
                    (node.clone(), *kind),
                    Origin {
                        component: Component::Root,
                        key: key.clone(),
                        aliased: target.is_some(),
                    },
                );
            }
        }
        merged.union(aliased);
        merged
    }

    /// One fill's renamed entries: `authored` are its entries as written, and
    /// `renamed` the same entries under `alcove`.
    pub(super) fn add_fill(
        &mut self,
        alcove: &Name,
        authored: &Acknowledgements,
        renamed: Acknowledgements,
    ) {
        for (key, kinds) in authored {
            for kind in kinds.keys() {
                self.origins.insert(
                    (super::namespaced(alcove, key), *kind),
                    Origin {
                        component: Component::Fill(alcove.clone()),
                        key: key.clone(),
                        aliased: false,
                    },
                );
            }
        }
        self.union(renamed);
    }

    fn union(&mut self, entries: Acknowledgements) {
        for (node, kinds) in entries {
            let held = self.acknowledge.entry(node).or_default();
            for (kind, qualifiers) in kinds {
                held.entry(kind).or_default().extend(qualifiers);
            }
        }
    }

    /// The merged entries.
    pub(super) fn acknowledgements(&self) -> Acknowledgements {
        self.acknowledge.clone()
    }

    /// The component and authored location of a refusal located at a
    /// flattened acknowledgement entry, or `None` for any other location.
    pub(super) fn origin_of(&self, location: &str) -> Option<(Component, String)> {
        let (node, kind) = location
            .strip_prefix("ritual.acknowledge.")?
            .rsplit_once('.')?;
        let kind = ReportKind::of_keyword(kind)?;
        let origin = self.origins.get(&(Name::new(node).ok()?, kind))?;
        Some((
            origin.component.clone(),
            format!("ritual.acknowledge.{}.{}", origin.key, kind.keyword()),
        ))
    }

    /// Whether an Alcove-keyed parent entry that matched no report stays
    /// exempt: unless the parent's own claimants alone cover its case, the
    /// report is absent because of this fill, and the same parent must hold
    /// under every fill.
    pub(super) fn alias_exempt(
        &self,
        node: &Name,
        kind: ReportKind,
        qualifier: &ReportQualifier,
        producers: &[TopologyProducer],
        component_of: &dyn Fn(&str) -> Component,
    ) -> bool {
        if !self
            .origins
            .get(&(node.clone(), kind))
            .is_some_and(|origin| origin.aliased)
        {
            return false;
        }
        let case_kind = match kind {
            ReportKind::UnhandledOutcome => TopologyCaseKind::Outcome,
            _ => TopologyCaseKind::Disposition,
        };
        let named = spelling(qualifier);
        let case = producers
            .iter()
            .filter(|producer| producer.producer == node.as_str())
            .flat_map(|producer| &producer.cases)
            .find(|case| case.case == case_kind && case.name == named);
        let Some(case) = case else {
            return true;
        };
        !case.claimants.iter().any(|claim| {
            let claimant = claim.claimant.split('.').next().unwrap_or_default();
            claim.covers == TopologyCoverage::All && component_of(claimant) == Component::Root
        })
    }
}
