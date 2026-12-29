//! The declaration-level rules of one Summon's execution view: its Runtime
//! selection, and how its declared path scopes compose.

use crate::graph_error::{GraphError, GraphErrorKind};
use crate::{ConsumerRefusal, ConsumerRefusalCode};
use giwri_grammar::{
    Binding, BindingKind, ConsumerRitual, Containment, InputDelivery, Name, ReusePolicy,
    RuntimeDefinition, SlotKind, ViewPath, containment, equal_scope_join, refines,
};
use std::collections::BTreeMap;

/// Resolves every Summon's Runtime reference — explicit or Ritual default —
/// into the exact declared Runtime definition it names.
///
/// This runs first among the cross-construct rules, because the effective
/// external-effect authority every later derivation reads is composed from the
/// Summon's own bindings *and* the resolved Runtime's capabilities: nothing may
/// ask what a Summon is authorized to do before that resolution has succeeded.
///
/// There are exactly two sources of a selection and no implicit third one. A
/// Ritual that declares no `default-runtime` requires every Summon to select
/// one by name, exactly as entry roots are declared rather than inferred.
pub(crate) fn resolve_runtimes<'a>(
    default_runtime: Option<&Name>,
    runtimes: &BTreeMap<Name, RuntimeDefinition>,
    requests: impl IntoIterator<Item = RuntimeRequest<'a>>,
) -> Result<BTreeMap<Name, Name>, GraphError> {
    // A dangling default is refused whether or not any Summon falls back to
    // it: an unusable default is an authoring error at the line that wrote it,
    // not a latent one that surfaces when a Summon later omits its selection.
    if let Some(default) = default_runtime
        && !runtimes.contains_key(default)
    {
        return Err(GraphError::new(
            "ritual.default-runtime",
            GraphErrorKind::UndeclaredRuntime(default.clone()),
        ));
    }

    let mut selection = BTreeMap::new();
    for RuntimeRequest {
        summon: name,
        runtime,
        reuse,
    } in requests
    {
        let selected = match runtime {
            Some(reference) => {
                if !runtimes.contains_key(reference) {
                    return Err(GraphError::new(
                        format!("ritual.summon.{name}.runtime"),
                        GraphErrorKind::UndeclaredRuntime(reference.clone()),
                    ));
                }
                reference.clone()
            }
            None => default_runtime.cloned().ok_or_else(|| {
                GraphError::new(
                    format!("ritual.summon.{name}"),
                    GraphErrorKind::UnselectedRuntime(name.clone()),
                )
            })?,
        };
        // Asked here, inside the loop that just resolved the reference,
        // because this is the first moment both halves of the contradiction
        // are in hand: the Summon that declared `exact` and the exact Runtime
        // definition whose capabilities decide effect authority. Asking later
        // would mean resolving the selection a second time.
        if reuse == Some(ReusePolicy::Exact) && runtimes[&selected].grants_external_effect() {
            return Err(GraphError::new(
                format!("ritual.summon.{name}.reuse"),
                GraphErrorKind::EffectfulExactReuse {
                    summon: name.clone(),
                    runtime: selected,
                },
            ));
        }
        selection.insert(name.clone(), selected);
    }
    Ok(selection)
}

/// One command Summon's Runtime selection. Boundary Summons select none.
pub(crate) struct RuntimeRequest<'a> {
    pub(crate) summon: &'a Name,
    /// The explicit selection, or `None` for the Ritual's default.
    pub(crate) runtime: Option<&'a Name>,
    pub(crate) reuse: Option<ReusePolicy>,
}

/// One path scope a Summon's execution view is composed from.
pub(crate) struct DeclaredScope {
    path: ViewPath,
    kind: BindingKind,
    location: String,
    /// The authored `input` index of an immutable input projection, or `None`
    /// for a declaration of local binding authority.
    input: Option<usize>,
}

/// The scopes of one Summon's deliveries and declared bindings.
pub(crate) fn delivery_scopes<'a>(
    name: &Name,
    deliveries: impl Iterator<Item = &'a InputDelivery>,
    bindings: &[Binding],
) -> Vec<DeclaredScope> {
    let mut scopes = Vec::new();
    for (index, delivery) in deliveries.enumerate() {
        if let InputDelivery::Materialized { target, .. } = delivery {
            scopes.push(DeclaredScope {
                path: target.clone(),
                kind: BindingKind::Read,
                location: format!("ritual.summon.{name}.input[{index}].target"),
                input: Some(index),
            });
        }
    }
    for (index, binding) in bindings.iter().enumerate() {
        scopes.push(DeclaredScope {
            path: binding.path.clone(),
            kind: binding.kind,
            location: format!("ritual.summon.{name}.binding[{index}].path"),
            input: None,
        });
    }
    scopes
}

/// Refuses a declared slot that would read its value out of a cache.
///
/// Cache contents are tool-owned state outside the CAS, and they never enter
/// the result graph: a slot path at or beneath a cache path is the one way
/// they could.
pub(crate) fn check_slots_outside_caches<'a>(
    name: &Name,
    scopes: &[DeclaredScope],
    slots: impl IntoIterator<Item = (&'a Name, &'a ViewPath)>,
) -> Result<(), GraphError> {
    for (slot, path) in slots {
        if let Some(cache) = scopes.iter().find(|scope| {
            scope.kind == BindingKind::Cache
                && matches!(
                    containment(&scope.path, path),
                    Some(Containment::Equal | Containment::Contains)
                )
        }) {
            return Err(GraphError::new(
                format!("ritual.summon.{name}.slots.{slot}"),
                GraphErrorKind::OverlappingCacheScope {
                    path: path.clone(),
                    cache: cache.path.clone(),
                },
            ));
        }
    }
    Ok(())
}

/// Refuses a slot whose value is a file at, or above, a scope the engine
/// makes as a fresh directory: the payload cannot write that file.
pub(crate) fn check_slots_at_fresh_directories(
    ritual: &ConsumerRitual,
) -> Result<(), ConsumerRefusal> {
    for (name, summon) in &ritual.summons {
        for (slot, declared) in &summon.slots {
            let Some(path) = declared.path().filter(|_| declared.kind != SlotKind::Tree) else {
                continue;
            };
            let fresh = summon.bindings.iter().find(|binding| {
                matches!(binding.kind, BindingKind::Create | BindingKind::Scratch)
                    && matches!(
                        containment(path, &binding.path),
                        Some(Containment::Equal | Containment::Contains)
                    )
            });
            if let Some(binding) = fresh {
                let node = path.as_node();
                let file = node.rsplit('/').next().unwrap_or(node);
                return Err(ConsumerRefusal::new(
                    ConsumerRefusalCode::SlotAtFreshDirectory,
                    format!("ritual.summon.{name}.slots.{slot}"),
                    format!(
                        "slot '{slot}' is a {} at '{path}', and the {} binding at '{}' makes a directory there; bind the directory that will hold it instead, for example '/out/' with the slot at '/out/{file}'",
                        declared.kind, binding.kind, binding.path
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// Enforces the scope algebra on one composed view.
pub(crate) fn check_scope_composition(scopes: &[DeclaredScope]) -> Result<(), GraphError> {
    for (index, later) in scopes.iter().enumerate() {
        for earlier in &scopes[..index] {
            check_scope_pair(earlier, later)?;
        }
    }
    Ok(())
}

/// Enforces the settled rules for two overlapping declared scopes.
fn check_scope_pair(earlier: &DeclaredScope, later: &DeclaredScope) -> Result<(), GraphError> {
    let Some(overlap) = containment(&earlier.path, &later.path) else {
        return Ok(());
    };
    // Before every other rule: a cache composes with nothing, so whichever
    // pair it is in, the overlap is the whole diagnosis.
    if let Some(cache) = [earlier, later]
        .into_iter()
        .find(|scope| scope.kind == BindingKind::Cache)
    {
        let other = if std::ptr::eq(cache, later) {
            earlier
        } else {
            later
        };
        return Err(GraphError::new(
            later.location.clone(),
            GraphErrorKind::OverlappingCacheScope {
                path: other.path.clone(),
                cache: cache.path.clone(),
            },
        ));
    }

    if let (Some(earlier_input), Some(input)) = (earlier.input, later.input) {
        // Two incoming values may not describe one node of the view, whatever
        // their sources, guards, or optionality: overlap is decided from the
        // declared targets alone, so no value can turn it into a runtime
        // event.
        return Err(GraphError::new(
            later.location.clone(),
            GraphErrorKind::OverlappingInputTargets {
                input,
                target: later.path.clone(),
                earlier_input,
                earlier_target: earlier.path.clone(),
            },
        ));
    }

    let (broad, narrow) = match overlap {
        Containment::Equal if equal_scope_join(earlier.kind, later.kind).is_some() => return Ok(()),
        Containment::Equal => {
            return Err(GraphError::new(
                later.location.clone(),
                GraphErrorKind::ContradictoryScopes {
                    path: later.path.clone(),
                    declared_at: earlier.location.clone(),
                },
            ));
        }
        Containment::Contains => (earlier, later),
        Containment::ContainedBy => (later, earlier),
    };
    if refines(broad.kind, narrow.kind) {
        return Ok(());
    }
    Err(GraphError::new(
        later.location.clone(),
        GraphErrorKind::IncoherentRefinement {
            broad: broad.kind,
            broad_path: broad.path.clone(),
            narrow: narrow.kind,
            narrow_path: narrow.path.clone(),
        },
    ))
}
