//! The references composition cannot give meaning to, each refused where it
//! was written: a fill's contract reads and reads beyond its contract, and a
//! parent's reaches into an Alcove. Each is a [`Mapper`] over the one walk,
//! and the parent's aliasing is the same mapper that refuses.

use super::rename::{CONTRACT, Mapper, Role, Site, map_ritual, namespaced};
use super::{CompositionCode as Code, Fault};
use giwri_grammar::{
    AdmissionValuePath, AdmissionValueSource, ConsumerGather, ConsumerRitual, ImportedContract,
    Name, SlotRef, ValueContract, validate_value_contract_compatibility,
};
use std::collections::{BTreeMap, BTreeSet};

fn fault(code: Code, site: &Site, message: impl Into<String>) -> Fault {
    Fault {
        code,
        location: site.location.clone(),
        message: message.into(),
    }
}

/// Refuses every use of `contract.*` but a required input `from` naming a
/// declared input (plan §3 step 3).
struct ContractUse<'c> {
    inputs: &'c BTreeSet<Name>,
}

impl ContractUse<'_> {
    fn refuse(site: &Site, what: &str) -> Fault {
        fault(
            Code::InvalidContract,
            site,
            format!("{what}; a contract input is read only as a required Summon input's 'from'"),
        )
    }

    fn producer_named(name: &Name, site: &Site) -> Result<Name, Fault> {
        if name.as_str() == CONTRACT {
            return Err(Self::refuse(site, "'contract' is not a producer"));
        }
        Ok(name.clone())
    }
}

impl Mapper for ContractUse<'_> {
    type Error = Fault;

    fn path(
        &mut self,
        path: &AdmissionValuePath,
        site: &Site,
    ) -> Result<AdmissionValuePath, Fault> {
        match &path.source {
            AdmissionValueSource::Slot(slot) if slot.producer.as_str() == CONTRACT => {
                if !self.inputs.contains(&slot.slot) {
                    return Err(fault(
                        Code::InvalidContract,
                        site,
                        format!("the contract declares no input '{}'", slot.slot),
                    ));
                }
                match site.role {
                    Role::Input { optional: true } => {
                        Err(Self::refuse(site, &format!("'{path}' is read optionally")))
                    }
                    Role::Input { optional: false } if path.fields.is_empty() => Ok(path.clone()),
                    _ => Err(Self::refuse(site, &format!("'{path}' is read here"))),
                }
            }
            AdmissionValueSource::Disposition(producer)
            | AdmissionValueSource::State {
                entry: producer, ..
            }
            | AdmissionValueSource::Iteration {
                entry: producer, ..
            } if producer.as_str() == CONTRACT => Err(Self::refuse(
                site,
                &format!("'{path}' is not a contract input"),
            )),
            _ => Ok(path.clone()),
        }
    }

    fn slot(&mut self, slot: &SlotRef, site: &Site) -> Result<SlotRef, Fault> {
        Self::producer_named(&slot.producer, site)?;
        Ok(slot.clone())
    }

    fn producer(&mut self, name: &Name, site: &Site) -> Result<Name, Fault> {
        Self::producer_named(name, site)
    }

    fn exhausted(&mut self, name: &Name, site: &Site) -> Result<Name, Fault> {
        Self::producer_named(name, site)
    }
}

/// Refuses a fill's direct read of what only the contract may supply
/// (plan §3 step 5, note §11.7).
struct ReadBeyond;

impl Mapper for ReadBeyond {
    type Error = Fault;

    fn path(
        &mut self,
        path: &AdmissionValuePath,
        site: &Site,
    ) -> Result<AdmissionValuePath, Fault> {
        match path.source {
            AdmissionValueSource::Invocation(_) | AdmissionValueSource::ProjectCapture
                if site.role != Role::Qualifier =>
            {
                Err(fault(
                    Code::ReadBeyondContract,
                    site,
                    format!(
                        "an imported Ritual reads only its contract inputs, and '{path}' reaches past them; declare a contract input the parent binds instead"
                    ),
                ))
            }
            _ => Ok(path.clone()),
        }
    }
}

/// The value contract of a fill producer's slot, or `None` when no Summon
/// declares it.
fn slot_contract(ritual: &ConsumerRitual, slot: &SlotRef) -> Option<ValueContract> {
    let declared = ritual.summons.get(&slot.producer)?.slots.get(&slot.slot)?;
    Some(ValueContract {
        kind: declared.kind,
        shape: declared.shape.clone(),
    })
}

/// The outcome labels `producer` declares, or `None` when it is not a Summon,
/// group or Gather of `ritual`.
fn declared_labels(ritual: &ConsumerRitual, producer: &Name) -> Option<BTreeSet<Name>> {
    if let Some(summon) = ritual.summons.get(producer) {
        return Some(
            summon
                .control
                .outcomes
                .iter()
                .flatten()
                .map(|(label, _)| label.clone())
                .collect(),
        );
    }
    if let Some(group) = ritual.groups.get(producer) {
        return Some(group.outcomes.keys().cloned().collect());
    }
    ritual.gathers.get(producer).map(|gather| {
        gather
            .outcomes
            .iter()
            .flat_map(BTreeMap::keys)
            .cloned()
            .collect()
    })
}

/// Every rule a fill's own text decides (plan §3 steps 3 and 5, minus
/// equality with an Alcove), so that a fill valid on its own is composable up
/// to that equality.
pub(super) fn fill_local(
    ritual: &ConsumerRitual,
    contract: &ImportedContract,
) -> Result<(), Fault> {
    let inputs = contract.contract.inputs.keys().cloned().collect();
    map_ritual(ritual, &mut ContractUse { inputs: &inputs })?;
    let result = Site {
        location: "ritual.contract.result".to_owned(),
        role: Role::Construct,
    };
    match declared_labels(ritual, &contract.result) {
        None => {
            return Err(fault(
                Code::InvalidContract,
                &result,
                format!(
                    "'{}' is no Summon, group or Gather of this Ritual, so nothing settles the Alcove",
                    contract.result
                ),
            ));
        }
        Some(labels) if labels != contract.contract.outcomes => {
            return Err(fault(
                Code::InvalidContract,
                &result,
                format!(
                    "'{}' declares the outcomes {}, and the contract's are {}; they must be equal",
                    contract.result,
                    spelled(&labels),
                    spelled(&contract.contract.outcomes)
                ),
            ));
        }
        Some(_) => {}
    }
    for (output, from) in &contract.output_from {
        let site = Site {
            location: format!("ritual.contract.output.{output}.from"),
            role: Role::Construct,
        };
        let declared = slot_contract(ritual, from).ok_or_else(|| {
            let gathered = ritual.gathers.contains_key(&from.producer);
            let why = if gathered && from.slot == ConsumerGather::output() {
                "is a Gather's population, which only an input of the same Ritual can read"
            } else {
                "is no slot of a producer of this Ritual"
            };
            fault(Code::InvalidContract, &site, format!("'{from}' {why}"))
        })?;
        validate_value_contract_compatibility(&declared, &contract.contract.outputs[output])
            .map_err(|error| {
                fault(
                    Code::InvalidContract,
                    &site,
                    format!("'{from}' cannot be the output '{output}': {error}"),
                )
            })?;
    }
    map_ritual(ritual, &mut ReadBeyond)?;
    Ok(())
}

fn spelled(labels: &BTreeSet<Name>) -> String {
    let names: Vec<&str> = labels.iter().map(Name::as_str).collect();
    format!("[{}]", names.join(", "))
}

/// What a parent reference to one Alcove denotes in the flattened graph.
#[derive(Debug, Clone)]
pub(super) struct AliasTarget {
    /// The fill slot each contract output is, by output.
    pub(super) outputs: BTreeMap<Name, SlotRef>,
    /// The result producer, whose outcome and disposition are the Alcove's.
    pub(super) result: Name,
}

/// Rewrites a parent's references to its Alcoves into the fill nodes they
/// denote, and refuses what an Alcove does not expose: loop state, loop
/// exhaustion, and any imported internal (plan §3 step 4).
pub(super) struct ParentAlias<'a> {
    pub(super) alcoves: &'a BTreeMap<Name, AliasTarget>,
}

impl ParentAlias<'_> {
    fn reaching(&self, name: &Name, site: &Site) -> Result<(), Fault> {
        let Some((alcove, _)) = name.as_str().split_once('/') else {
            return Ok(());
        };
        if self
            .alcoves
            .keys()
            .any(|declared| declared.as_str() == alcove)
        {
            return Err(fault(
                Code::InvalidAlcoveReference,
                site,
                format!(
                    "'{name}' is imported into Alcove '{alcove}', and a parent depends only on an Alcove's contract"
                ),
            ));
        }
        Ok(())
    }

    fn output(&self, slot: &SlotRef, site: &Site) -> Result<SlotRef, Fault> {
        self.reaching(&slot.producer, site)?;
        let Some(target) = self.alcoves.get(&slot.producer) else {
            return Ok(slot.clone());
        };
        target.outputs.get(&slot.slot).cloned().ok_or_else(|| {
            fault(
                Code::InvalidAlcoveReference,
                site,
                format!(
                    "Alcove '{}' declares no output '{}'",
                    slot.producer, slot.slot
                ),
            )
        })
    }

    fn unexposed(&self, name: &Name, site: &Site, what: &str) -> Result<(), Fault> {
        self.reaching(name, site)?;
        if self.alcoves.contains_key(name) {
            return Err(fault(
                Code::InvalidAlcoveReference,
                site,
                format!(
                    "Alcove '{name}' has no {what}; its contract exposes outputs, outcomes and a disposition"
                ),
            ));
        }
        Ok(())
    }
}

// clone-accepted: each Mapper states, in one exhaustive match, how it rewrites
// every admission source; the shared tail (unnamed sources kept, fields
// carried) is the trivial half of that statement, and folding it into a
// helper would hide which sources a mapper leaves alone.
impl Mapper for ParentAlias<'_> {
    type Error = Fault;

    fn path(
        &mut self,
        path: &AdmissionValuePath,
        site: &Site,
    ) -> Result<AdmissionValuePath, Fault> {
        let source = match &path.source {
            AdmissionValueSource::Slot(slot) => {
                AdmissionValueSource::Slot(self.output(slot, site)?)
            }
            AdmissionValueSource::Disposition(producer) => {
                AdmissionValueSource::Disposition(self.producer(producer, site)?)
            }
            AdmissionValueSource::State { entry, .. } => {
                self.unexposed(entry, site, "loop state")?;
                path.source.clone()
            }
            AdmissionValueSource::Iteration { entry, .. } => {
                self.unexposed(entry, site, "loop iteration")?;
                path.source.clone()
            }
            unnamed @ (AdmissionValueSource::Invocation(_)
            | AdmissionValueSource::ProjectCapture
            | AdmissionValueSource::ExpansionItem) => unnamed.clone(),
        };
        Ok(AdmissionValuePath {
            source,
            fields: path.fields.clone(),
        })
    }

    fn slot(&mut self, slot: &SlotRef, site: &Site) -> Result<SlotRef, Fault> {
        self.output(slot, site)
    }

    fn producer(&mut self, name: &Name, site: &Site) -> Result<Name, Fault> {
        self.reaching(name, site)?;
        Ok(self
            .alcoves
            .get(name)
            .map_or_else(|| name.clone(), |target| target.result.clone()))
    }

    fn exhausted(&mut self, name: &Name, site: &Site) -> Result<Name, Fault> {
        self.unexposed(name, site, "loop to exhaust")?;
        Ok(name.clone())
    }

    fn construct(&mut self, name: &Name, site: &Site) -> Result<Name, Fault> {
        self.unexposed(name, site, "construct to build from")?;
        Ok(name.clone())
    }
}

/// The alias targets of a parent's Alcoves under their fills: each output
/// namespaced into its fill's slot, and each result likewise.
pub(super) fn alias_targets<'c>(
    contracts: impl IntoIterator<Item = (&'c Name, &'c ImportedContract)>,
) -> BTreeMap<Name, AliasTarget> {
    contracts
        .into_iter()
        .map(|(alcove, contract)| {
            (
                alcove.clone(),
                AliasTarget {
                    outputs: contract
                        .output_from
                        .iter()
                        .map(|(output, from)| {
                            (
                                output.clone(),
                                SlotRef {
                                    producer: namespaced(alcove, &from.producer),
                                    slot: from.slot.clone(),
                                },
                            )
                        })
                        .collect(),
                    result: namespaced(alcove, &contract.result),
                },
            )
        })
        .collect()
}
