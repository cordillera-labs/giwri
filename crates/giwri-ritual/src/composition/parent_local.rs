//! The checks a parent passes where no fill is bound (plan §5, review 2 N6,
//! review 3 N10).
//!
//! A shared parent is authored where nothing fills its Alcoves, and is
//! recorded there. Graph-level validity always needs a fill, so what can be
//! checked is local to the parent: the grammar, the Alcove-reference
//! refusals, the abstract acknowledgement checks, each Alcove input's binding
//! to a tree, and the plain validator's reference checks over the parent's
//! own nodes. For those, each Alcove stands in as an abstract producer named
//! like it: a Summon whose slots are the contract's outputs, whose outcome
//! labels are the contract's, and whose inputs read the Alcove's bound
//! sources. Parent references then resolve against the contract, or are
//! refused, with no fill.

use super::acknowledgements::abstract_check;
use super::checks::{AliasTarget, ParentAlias};
use super::rename::map_ritual;
use super::{
    Component, CompositionRefusal, admission, bound_sources, check_bindings, pushed_admission,
};
use crate::view_scopes::check_slots_at_fresh_directories;
use crate::{ConsumerGraph, ConsumerRefusal, DocumentIdentity};
use giwri_grammar::{
    AccessMode, Adapter, Alcove, Binding, BindingKind, ConsumerControl, ConsumerInput,
    ConsumerInputSource, ConsumerRitual, ConsumerSummon, GateOutcome, GateSelector, InputDelivery,
    Name, RuntimeDefinition, SlotRef, SummonSlot, ViewPath,
};
use std::collections::BTreeMap;

/// The parent-local checks of `parent`, whose Alcoves are `alcoves`.
pub(super) fn check(
    parent: &ConsumerRitual,
    alcoves: &BTreeMap<Name, Alcove>,
) -> Result<(), CompositionRefusal> {
    let targets: BTreeMap<Name, AliasTarget> = alcoves
        .iter()
        .map(|(name, alcove)| {
            let outputs = alcove
                .contract
                .outputs
                .keys()
                .map(|output| {
                    let slot = SlotRef {
                        producer: name.clone(),
                        slot: output.clone(),
                    };
                    (output.clone(), slot)
                })
                .collect();
            let target = AliasTarget {
                outputs,
                result: name.clone(),
            };
            (name.clone(), target)
        })
        .collect();
    let root = |fault: super::Fault| fault.in_component(Component::Root);
    abstract_check(parent, alcoves, &targets).map_err(root)?;
    let mut standing = map_ritual(parent, &mut ParentAlias { alcoves: &targets }).map_err(root)?;
    let runtime = stand_in_runtime(&mut standing);
    let mut sources = BTreeMap::new();
    for (name, alcove) in alcoves {
        let bound = bound_sources(name, alcove, &targets)?;
        let admission = pushed_admission(name, alcove, &targets)?;
        standing.summons.insert(
            name.clone(),
            stand_in(alcove, &bound, admission, runtime.clone()),
        );
        sources.insert(name, bound);
    }
    for (name, bound) in sources {
        check_bindings(&standing, name, &bound)?;
    }
    crate::consumer_contracts::check_contracts(&standing)
        .and_then(|()| {
            ConsumerGraph::from_ritual(&standing)
                .map(drop)
                .map_err(ConsumerRefusal::from)
        })
        .map_err(|error| {
            let location = stand_in_location(error.location(), alcoves);
            admission(Component::Root, error.with_location(location))
        })
}

/// The Runtime the stand-ins select: the parent's own default, any Runtime
/// it declares, or, for a parent with none, one added for them alone under a
/// name no parent Runtime can have.
fn stand_in_runtime(ritual: &mut ConsumerRitual) -> Name {
    if let Some(runtime) = ritual
        .default_runtime
        .clone()
        .or_else(|| ritual.runtimes.keys().next().cloned())
    {
        return runtime;
    }
    let runtime = Name::new("alcove/stand-in").expect("a name");
    ritual
        .runtimes
        .insert(runtime.clone(), RuntimeDefinition::default());
    runtime
}

fn view(path: &str) -> ViewPath {
    ViewPath::new(path).expect("a stand-in view path is portable")
}

/// An Alcove as an abstract producer of its contract.
fn stand_in(
    alcove: &Alcove,
    sources: &BTreeMap<Name, giwri_grammar::AdmissionValuePath>,
    (when, after): (Option<giwri_grammar::AdmissionPredicate>, Vec<Name>),
    runtime: Name,
) -> ConsumerSummon {
    let inputs = sources
        .iter()
        .map(|(input, source)| ConsumerInput {
            source: ConsumerInputSource::Semantic(source.clone()),
            delivery: InputDelivery::Materialized {
                target: view(&format!("/in/{input}")),
                access: AccessMode::Read,
            },
            optional_declared: None,
            when: None,
        })
        .collect();
    let outcomes = (!alcove.contract.outcomes.is_empty()).then(|| {
        alcove
            .contract
            .outcomes
            .iter()
            .zip(0..)
            .map(|(label, code)| {
                let outcome = GateOutcome {
                    selector: GateSelector::Exit([code].into()),
                    slots: None,
                };
                (label.clone(), outcome)
            })
            .collect()
    });
    let slots = alcove
        .contract
        .outputs
        .iter()
        .map(|(output, contract)| {
            let slot = SummonSlot {
                adapter: Some(Adapter::Path(view(&format!("/out/{output}")))),
                kind: contract.kind,
                shape: contract.shape.clone(),
            };
            (output.clone(), slot)
        })
        .collect();
    ConsumerSummon {
        command: vec!["alcove".to_owned()],
        boundary: None,
        reuse: None,
        ambiguous_retry: None,
        retry: None,
        runtime: Some(runtime),
        timeout: None,
        scratch: None,
        identity: None,
        diagnostic_capture: None,
        control: ConsumerControl {
            inputs,
            stdin: None,
            when,
            after,
            again: None,
            max_visits: None,
            state: BTreeMap::new(),
            outcomes,
        },
        bindings: vec![Binding {
            kind: BindingKind::Create,
            path: view("/out/"),
            cache: None,
        }],
        slots,
    }
}

/// A refusal about a stand-in, located at the Alcove it stands in for.
fn stand_in_location(location: &str, alcoves: &BTreeMap<Name, Alcove>) -> String {
    alcoves
        .keys()
        .find_map(|alcove| {
            let summon = format!("ritual.summon.{alcove}");
            location
                .strip_prefix(&summon)
                .filter(|rest| rest.is_empty() || rest.starts_with('.'))
                .map(|rest| format!("ritual.alcove.{alcove}{rest}"))
        })
        .unwrap_or_else(|| location.to_owned())
}

impl super::Composition {
    /// The checks a parent passes where no fill is bound: its grammar, its
    /// Alcove references, its acknowledgements against each contract, each
    /// Alcove input's binding, and the validator's reference checks over its
    /// own nodes, with each Alcove standing in as an abstract producer, and
    /// [`Self::check_authoring`]'s rule. It claims no graph-level validity. A root that declares no Alcove is
    /// composed as it stands.
    ///
    /// # Errors
    ///
    /// Returns the first refusal, located in the parent.
    pub fn check_parent(root: &str) -> Result<DocumentIdentity, CompositionRefusal> {
        let (identity, document) = DocumentIdentity::compute(root)
            .map_err(|error| super::identity_refusal(Component::Root, error))?;
        if let Some(giwri_grammar::CompositionDeclarations::Alcoves(alcoves)) =
            document.composition()
        {
            check(document.ritual(), alcoves)?;
        } else {
            Self::compose(root, &BTreeMap::new())?;
        }
        check_slots_at_fresh_directories(document.ritual())
            .map_err(|error| admission(Component::Root, error))?;
        Ok(identity)
    }
}
