//! The one visitor composition rewrites a Ritual with.
//!
//! Every reference a Ritual can hold reaches one [`Mapper`] method, together
//! with the [`Site`] it was written at, and every struct is destructured
//! without `..`: a field added to the grammar fails to compile here until
//! this visitor says what composition does with it. Namespacing a fill,
//! aliasing a parent, substituting a standalone fill's contract reads, and
//! the checks that refuse a reference composition cannot give meaning to are
//! all mappers over this one walk.
//!
//! The one reference stored as a string, a `timing_dependent_input`
//! acknowledgement qualifier, is parsed as a value path and mapped like any
//! other read; every other qualifier is a label and is kept as written.

use giwri_grammar::{
    Acknowledgements, AdmissionAtom, AdmissionPredicate, AdmissionValuePath, AdmissionValueSource,
    BoundarySummon, ConsumerControl, ConsumerExpansion, ConsumerGather, ConsumerGroup,
    ConsumerInput, ConsumerInputSource, ConsumerRitual, ConsumerStdin, ConsumerSummon, Name,
    PublishSummon, ReportKind, ReportQualifier, SlotRef, StateDeclaration,
};
use std::collections::BTreeMap;
use std::convert::Infallible;

/// What a reference is, where it was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// A Summon input's `from`.
    Input {
        optional: bool,
    },
    /// A Summon input's `evidence-from`.
    Evidence,
    /// An input's current-occurrence guard.
    InputGuard,
    Stdin,
    StateInitial,
    StatePrevious,
    When,
    Again,
    After,
    Publish,
    Collection,
    /// A group member, an expansion template, or a gather's expansion.
    Construct,
    AcknowledgementKey,
    Qualifier,
}

/// One written reference: where, and as what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Site {
    pub(super) location: String,
    pub(super) role: Role,
}

impl Site {
    fn new(location: impl Into<String>, role: Role) -> Self {
        Self {
            location: location.into(),
            role,
        }
    }
}

/// What one walk does with each reference it reaches. Every method but
/// [`Mapper::path`] keeps the reference as written unless overridden.
pub(super) trait Mapper {
    type Error;

    /// A value path: an input, stdin, state source, or value test.
    fn path(
        &mut self,
        path: &AdmissionValuePath,
        site: &Site,
    ) -> Result<AdmissionValuePath, Self::Error>;

    /// A slot reference: evidence, a Publish's source, an expansion's
    /// collection.
    fn slot(&mut self, slot: &SlotRef, _site: &Site) -> Result<SlotRef, Self::Error> {
        Ok(slot.clone())
    }

    /// A producer an atom, `after`, or an acknowledgement names.
    fn producer(&mut self, name: &Name, _site: &Site) -> Result<Name, Self::Error> {
        Ok(name.clone())
    }

    /// The loop entry an `exhausted` atom names.
    fn exhausted(&mut self, name: &Name, _site: &Site) -> Result<Name, Self::Error> {
        Ok(name.clone())
    }

    /// A construct a group, expansion or gather is built from.
    fn construct(&mut self, name: &Name, _site: &Site) -> Result<Name, Self::Error> {
        Ok(name.clone())
    }

    /// A declared construct or entry name.
    fn declared(&self, name: &Name) -> Name {
        name.clone()
    }

    /// A declared or selected Runtime name.
    fn runtime(&self, name: &Name) -> Name {
        name.clone()
    }
}

/// The Ritual `mapper` makes of `ritual`.
#[expect(
    clippy::too_many_lines,
    reason = "one exhaustive destructuring of the Ritual, so a construct added to it cannot escape the walk"
)]
pub(super) fn map_ritual<M: Mapper>(
    ritual: &ConsumerRitual,
    mapper: &mut M,
) -> Result<ConsumerRitual, M::Error> {
    let ConsumerRitual {
        name,
        entries,
        default_runtime,
        diagnostic_capture,
        arguments,
        runtimes,
        summons,
        expansions,
        gathers,
        groups,
        acknowledge,
    } = ritual;
    let mut mapped_summons = BTreeMap::new();
    for (summon_name, summon) in summons {
        let location = format!("ritual.summon.{summon_name}");
        mapped_summons.insert(
            mapper.declared(summon_name),
            map_summon(summon, &location, mapper)?,
        );
    }
    let mut mapped_expansions = BTreeMap::new();
    for (site_name, site) in expansions {
        let location = format!("ritual.expansion.{site_name}");
        let ConsumerExpansion {
            template,
            collection,
            key,
        } = site;
        mapped_expansions.insert(
            mapper.declared(site_name),
            ConsumerExpansion {
                template: mapper.construct(
                    template,
                    &Site::new(format!("{location}.template"), Role::Construct),
                )?,
                collection: mapper.slot(
                    collection,
                    &Site::new(format!("{location}.collection"), Role::Collection),
                )?,
                key: key.clone(),
            },
        );
    }
    let mut mapped_gathers = BTreeMap::new();
    for (gather_name, gather) in gathers {
        let ConsumerGather {
            expansion,
            member_slot,
            declares_slots,
            outcomes,
        } = gather;
        mapped_gathers.insert(
            mapper.declared(gather_name),
            ConsumerGather {
                expansion: mapper.construct(
                    expansion,
                    &Site::new(
                        format!("ritual.gather.{gather_name}.expansion"),
                        Role::Construct,
                    ),
                )?,
                member_slot: member_slot.clone(),
                declares_slots: *declares_slots,
                outcomes: outcomes.clone(),
            },
        );
    }
    let mut mapped_groups = BTreeMap::new();
    for (group_name, group) in groups {
        let ConsumerGroup {
            members,
            fail_fast,
            outcomes,
        } = group;
        let site = Site::new(
            format!("ritual.group.{group_name}.members"),
            Role::Construct,
        );
        mapped_groups.insert(
            mapper.declared(group_name),
            ConsumerGroup {
                members: members
                    .iter()
                    .map(|member| mapper.construct(member, &site))
                    .collect::<Result<_, _>>()?,
                fail_fast: fail_fast.clone(),
                outcomes: outcomes.clone(),
            },
        );
    }
    Ok(ConsumerRitual {
        name: name.clone(),
        entries: entries.iter().map(|entry| mapper.declared(entry)).collect(),
        default_runtime: default_runtime
            .as_ref()
            .map(|runtime| mapper.runtime(runtime)),
        diagnostic_capture: *diagnostic_capture,
        arguments: arguments.clone(),
        runtimes: runtimes
            .iter()
            .map(|(runtime, definition)| (mapper.runtime(runtime), definition.clone()))
            .collect(),
        summons: mapped_summons,
        expansions: mapped_expansions,
        gathers: mapped_gathers,
        groups: mapped_groups,
        acknowledge: map_acknowledgements(acknowledge, mapper)?,
    })
}

fn map_summon<M: Mapper>(
    summon: &ConsumerSummon,
    location: &str,
    mapper: &mut M,
) -> Result<ConsumerSummon, M::Error> {
    let ConsumerSummon {
        command,
        boundary,
        reuse,
        ambiguous_retry,
        retry,
        runtime,
        timeout,
        scratch,
        shared_memory,
        identity,
        diagnostic_capture,
        control,
        bindings,
        slots,
    } = summon;
    let boundary = match boundary {
        None => None,
        Some(BoundarySummon::Capture(capture)) => Some(BoundarySummon::Capture(capture.clone())),
        Some(BoundarySummon::Publish(PublishSummon { from, destination })) => {
            Some(BoundarySummon::Publish(PublishSummon {
                from: mapper.slot(
                    from,
                    &Site::new(format!("{location}.publish.from"), Role::Publish),
                )?,
                destination: destination.clone(),
            }))
        }
    };
    Ok(ConsumerSummon {
        command: command.clone(),
        boundary,
        reuse: *reuse,
        ambiguous_retry: *ambiguous_retry,
        retry: retry.clone(),
        runtime: runtime.as_ref().map(|runtime| mapper.runtime(runtime)),
        timeout: *timeout,
        scratch: *scratch,
        shared_memory: *shared_memory,
        identity: *identity,
        diagnostic_capture: *diagnostic_capture,
        control: map_control(control, location, mapper)?,
        bindings: bindings.clone(),
        slots: slots.clone(),
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "one exhaustive destructuring of a Summon's control, so a reference added to it cannot escape the walk"
)]
fn map_control<M: Mapper>(
    control: &ConsumerControl,
    location: &str,
    mapper: &mut M,
) -> Result<ConsumerControl, M::Error> {
    let ConsumerControl {
        inputs,
        stdin,
        when,
        after,
        again,
        max_visits,
        state,
        outcomes,
    } = control;
    let mut mapped_inputs = Vec::with_capacity(inputs.len());
    for (index, input) in inputs.iter().enumerate() {
        let at = format!("{location}.input[{index}]");
        let ConsumerInput {
            source,
            delivery,
            optional_declared,
            when,
        } = input;
        let source = match source {
            ConsumerInputSource::Semantic(path) => ConsumerInputSource::Semantic(mapper.path(
                path,
                &Site::new(
                    format!("{at}.from"),
                    Role::Input {
                        optional: input.optional(),
                    },
                ),
            )?),
            ConsumerInputSource::Evidence(slot) => ConsumerInputSource::Evidence(mapper.slot(
                slot,
                &Site::new(format!("{at}.evidence-from"), Role::Evidence),
            )?),
        };
        mapped_inputs.push(ConsumerInput {
            source,
            delivery: delivery.clone(),
            optional_declared: *optional_declared,
            when: map_optional_predicate(
                when.as_ref(),
                &Site::new(format!("{at}.when"), Role::InputGuard),
                mapper,
            )?,
        });
    }
    let stdin = match stdin {
        None => None,
        Some(ConsumerStdin { source }) => Some(ConsumerStdin {
            source: mapper.path(
                source,
                &Site::new(format!("{location}.stdin.from"), Role::Stdin),
            )?,
        }),
    };
    let mut mapped_state = BTreeMap::new();
    for (slot, declared) in state {
        let StateDeclaration {
            kind,
            shape,
            initial,
            previous,
        } = declared;
        let at = format!("{location}.state.{slot}");
        mapped_state.insert(
            slot.clone(),
            StateDeclaration {
                kind: *kind,
                shape: shape.clone(),
                initial: mapper.path(
                    initial,
                    &Site::new(format!("{at}.initial"), Role::StateInitial),
                )?,
                previous: mapper.path(
                    previous,
                    &Site::new(format!("{at}.previous"), Role::StatePrevious),
                )?,
            },
        );
    }
    let after_site = Site::new(format!("{location}.after"), Role::After);
    Ok(ConsumerControl {
        inputs: mapped_inputs,
        stdin,
        when: map_optional_predicate(
            when.as_ref(),
            &Site::new(format!("{location}.when"), Role::When),
            mapper,
        )?,
        after: after
            .iter()
            .map(|producer| mapper.producer(producer, &after_site))
            .collect::<Result<_, _>>()?,
        again: map_optional_predicate(
            again.as_ref(),
            &Site::new(format!("{location}.again"), Role::Again),
            mapper,
        )?,
        max_visits: max_visits.clone(),
        state: mapped_state,
        outcomes: outcomes.clone(),
    })
}

fn map_optional_predicate<M: Mapper>(
    predicate: Option<&AdmissionPredicate>,
    site: &Site,
    mapper: &mut M,
) -> Result<Option<AdmissionPredicate>, M::Error> {
    predicate
        .map(|predicate| map_predicate(predicate, site, mapper))
        .transpose()
}

/// The predicate `mapper` makes of `predicate`, written at `site`.
pub(super) fn map_predicate<M: Mapper>(
    predicate: &AdmissionPredicate,
    site: &Site,
    mapper: &mut M,
) -> Result<AdmissionPredicate, M::Error> {
    Ok(match predicate {
        AdmissionPredicate::All(children) => AdmissionPredicate::All(
            children
                .iter()
                .map(|child| map_predicate(child, site, mapper))
                .collect::<Result<_, _>>()?,
        ),
        AdmissionPredicate::Any(children) => AdmissionPredicate::Any(
            children
                .iter()
                .map(|child| map_predicate(child, site, mapper))
                .collect::<Result<_, _>>()?,
        ),
        AdmissionPredicate::Atom(atom) => AdmissionPredicate::Atom(match atom {
            AdmissionAtom::Outcome { producer, outcome } => AdmissionAtom::Outcome {
                producer: mapper.producer(producer, site)?,
                outcome: outcome.clone(),
            },
            AdmissionAtom::Disposition {
                producer,
                disposition,
                detail,
                attempt,
            } => AdmissionAtom::Disposition {
                producer: mapper.producer(producer, site)?,
                disposition: *disposition,
                detail: detail.clone(),
                attempt: *attempt,
            },
            AdmissionAtom::Value { path, comparison } => AdmissionAtom::Value {
                path: mapper.path(path, site)?,
                comparison: comparison.clone(),
            },
            AdmissionAtom::Exhausted(entry) => {
                AdmissionAtom::Exhausted(mapper.exhausted(entry, site)?)
            }
        }),
    })
}

fn map_acknowledgements<M: Mapper>(
    acknowledge: &Acknowledgements,
    mapper: &mut M,
) -> Result<Acknowledgements, M::Error> {
    let mut acknowledged: Acknowledgements = BTreeMap::new();
    for (node, kinds) in acknowledge {
        let at = format!("ritual.acknowledge.{node}");
        let key = mapper.producer(node, &Site::new(at.clone(), Role::AcknowledgementKey))?;
        let entry = acknowledged.entry(key).or_default();
        for (kind, qualifiers) in kinds {
            let site = Site::new(format!("{at}.{}", kind.keyword()), Role::Qualifier);
            let set = entry.entry(*kind).or_default();
            for qualifier in qualifiers {
                set.insert(map_qualifier(*kind, qualifier, &site, mapper)?);
            }
        }
    }
    Ok(acknowledged)
}

/// A `timing_dependent_input` qualifier names the reference read, so it is
/// mapped as a read; every other qualifier is a label.
pub(super) fn map_qualifier<M: Mapper>(
    kind: ReportKind,
    qualifier: &ReportQualifier,
    site: &Site,
    mapper: &mut M,
) -> Result<ReportQualifier, M::Error> {
    if kind != ReportKind::TimingDependentInput {
        return Ok(qualifier.clone());
    }
    let ReportQualifier::Named(reference) = qualifier else {
        return Ok(qualifier.clone());
    };
    match AdmissionValuePath::parse(reference) {
        Ok(path) => Ok(ReportQualifier::Named(
            mapper.path(&path, site)?.to_string(),
        )),
        Err(_) => Ok(qualifier.clone()),
    }
}

/// `<alcove>/<name>`, which is a name because neither part holds `.`.
pub(super) fn namespaced(alcove: &Name, name: &Name) -> Name {
    Name::new(format!("{alcove}/{name}")).expect("two names joined by '/' are a name")
}

/// Appends `fields` beneath a substituted source.
fn with_fields(mut path: AdmissionValuePath, fields: &[Name]) -> AdmissionValuePath {
    path.fields.extend(fields.iter().cloned());
    path
}

/// The producer through which a fill reads its contract inputs.
pub(super) const CONTRACT: &str = "contract";

/// Renames every construct, Runtime and reference of a fill under its
/// Alcove, and substitutes each contract read with its bound source.
struct FillRename<'r> {
    alcove: &'r Name,
    sources: &'r BTreeMap<Name, AdmissionValuePath>,
}

// clone-accepted: each Mapper states, in one exhaustive match, how it rewrites
// every admission source; the shared tail (unnamed sources kept, fields
// carried) is the trivial half of that statement, and folding it into a
// helper would hide which sources a mapper leaves alone.
impl Mapper for FillRename<'_> {
    type Error = Infallible;

    fn path(
        &mut self,
        path: &AdmissionValuePath,
        _: &Site,
    ) -> Result<AdmissionValuePath, Infallible> {
        let source = match &path.source {
            AdmissionValueSource::Slot(slot) if slot.producer.as_str() == CONTRACT => {
                if let Some(bound) = self.sources.get(&slot.slot) {
                    return Ok(with_fields(bound.clone(), &path.fields));
                }
                AdmissionValueSource::Slot(self.slot_ref(slot))
            }
            AdmissionValueSource::Slot(slot) => AdmissionValueSource::Slot(self.slot_ref(slot)),
            AdmissionValueSource::Disposition(producer) => {
                AdmissionValueSource::Disposition(namespaced(self.alcove, producer))
            }
            AdmissionValueSource::State { entry, slot } => AdmissionValueSource::State {
                entry: namespaced(self.alcove, entry),
                slot: slot.clone(),
            },
            AdmissionValueSource::Iteration { entry, field } => AdmissionValueSource::Iteration {
                entry: namespaced(self.alcove, entry),
                field: *field,
            },
            unnamed @ (AdmissionValueSource::Invocation(_)
            | AdmissionValueSource::ProjectCapture
            | AdmissionValueSource::ExpansionItem) => unnamed.clone(),
        };
        Ok(AdmissionValuePath {
            source,
            fields: path.fields.clone(),
        })
    }

    fn slot(&mut self, slot: &SlotRef, _: &Site) -> Result<SlotRef, Infallible> {
        Ok(self.slot_ref(slot))
    }

    fn producer(&mut self, name: &Name, _: &Site) -> Result<Name, Infallible> {
        Ok(namespaced(self.alcove, name))
    }

    fn exhausted(&mut self, name: &Name, _: &Site) -> Result<Name, Infallible> {
        Ok(namespaced(self.alcove, name))
    }

    fn construct(&mut self, name: &Name, _: &Site) -> Result<Name, Infallible> {
        Ok(namespaced(self.alcove, name))
    }

    fn declared(&self, name: &Name) -> Name {
        namespaced(self.alcove, name)
    }

    fn runtime(&self, name: &Name) -> Name {
        namespaced(self.alcove, name)
    }
}

impl FillRename<'_> {
    fn slot_ref(&self, slot: &SlotRef) -> SlotRef {
        SlotRef {
            producer: namespaced(self.alcove, &slot.producer),
            slot: slot.slot.clone(),
        }
    }
}

/// `fill` with every name namespaced under `alcove`, and each contract read
/// replaced by its bound source in `sources`.
pub(super) fn namespaced_fill(
    alcove: &Name,
    fill: &ConsumerRitual,
    sources: &BTreeMap<Name, AdmissionValuePath>,
) -> ConsumerRitual {
    let Ok(renamed) = map_ritual(fill, &mut FillRename { alcove, sources });
    renamed
}

/// Substitutes each contract read with what it reads when the Ritual runs on
/// its own; every other name stays as written.
struct Standalone<'s> {
    sources: &'s BTreeMap<Name, AdmissionValuePath>,
}

impl Mapper for Standalone<'_> {
    type Error = Infallible;

    fn path(
        &mut self,
        path: &AdmissionValuePath,
        _: &Site,
    ) -> Result<AdmissionValuePath, Infallible> {
        Ok(match &path.source {
            AdmissionValueSource::Slot(slot) if slot.producer.as_str() == CONTRACT => {
                self.sources.get(&slot.slot).map_or_else(
                    || path.clone(),
                    |bound| with_fields(bound.clone(), &path.fields),
                )
            }
            _ => path.clone(),
        })
    }
}

/// `fill` as it runs on its own: each contract read replaced by its
/// standalone source in `sources`.
pub(super) fn substituted(
    fill: &ConsumerRitual,
    sources: &BTreeMap<Name, AdmissionValuePath>,
) -> ConsumerRitual {
    let Ok(substituted) = map_ritual(fill, &mut Standalone { sources });
    substituted
}
