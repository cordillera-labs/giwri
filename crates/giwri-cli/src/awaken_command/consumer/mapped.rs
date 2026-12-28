//! The driver's half of a mapped expansion: deciding and recording a site's
//! membership, delivering each member its item, and resolving a Gather
//! (`docs/mapped-expansion-runtime-semantics.md`).

use super::{
    AwakenVisit, ConsumerFact, ContentStore, Driver, GiwriError, LocalObjectStore, Located,
    PredecessorValue, ResolvedValues, SettledResult, cohort_fact, disposition_keyword, pinned_node,
};
use giwri_domain::{
    CanonicalJson, ClockQuality, ContentDigest, DetailCode, Disposition, ObservationTimestamp,
    RecordId, RecordKind,
};
use giwri_engine::consumer_admission::{FactFamily, PlannedAdmission, VisitPath};
use giwri_engine::{
    AdmissionRecordKey, ConsumerFactWrite, DispositionDetail, ExpansionInstanceParts,
    ExpansionInstanceRecord, ExpansionResult, GatherPopulation, GatherResolutionParts,
    GatherResolutionRecord, GatheredMember, ImmutableValue, MappedOccurrenceRecord, MemberFate,
    PopulationMember, TerminalEvidence, decide_membership, observed_condition_holds,
    preserve_gather_delivery, record_consumer_fact,
};
use giwri_grammar::Name;
use giwri_ritual::{ConsumerExecutionPlan, PlanNode};
use std::collections::{BTreeSet, HashMap};

/// One recorded member of one expansion.
#[derive(Debug, Clone)]
struct Mapped {
    expansion: RecordId,
    ordinal: usize,
    key: String,
}

/// Every recorded membership and Gather of the run's lineage.
#[derive(Debug, Default)]
pub(super) struct Populations {
    /// Each `MappedOccurrence`.
    members: HashMap<RecordId, Mapped>,
    /// Each resolved expansion's preserved collection.
    collections: HashMap<RecordId, ContentDigest>,
    /// The collections this run has read, whose elements are the items.
    items: HashMap<RecordId, CanonicalJson>,
    /// Why each failed expansion failed.
    failures: HashMap<RecordId, DispositionDetail>,
    /// The directory each `GatherResolution` delivers.
    deliveries: HashMap<RecordId, ContentDigest>,
}

impl Populations {
    /// The mapped key of one occurrence.
    pub(super) fn key(&self, occurrence: RecordId) -> &str {
        &self.member(occurrence).key
    }

    /// One occurrence, as the runtime overlay names it.
    pub(super) fn overlay_member(&self, occurrence: RecordId) -> giwri_protocol::OverlayMember {
        let member = self.member(occurrence);
        giwri_protocol::OverlayMember {
            expansion: member.expansion.to_string(),
            occurrence: occurrence.to_string(),
            key: member.key.clone(),
        }
    }

    fn member(&self, occurrence: RecordId) -> &Mapped {
        self.members
            .get(&occurrence)
            .expect("an occurrence is recorded with its expansion, before any member names it")
    }

    /// The element one occurrence was mapped from.
    fn item(&self, occurrence: RecordId) -> &CanonicalJson {
        let member = self.member(occurrence);
        self.items
            .get(&member.expansion)
            .and_then(CanonicalJson::items)
            .and_then(|items| items.get(member.ordinal))
            .expect("a membership has one occurrence per element of its preserved collection")
    }

    /// Why a site failed, or `None` when it resolved.
    pub(super) fn failure(&self, expansion: RecordId) -> Option<&DispositionDetail> {
        self.failures.get(&expansion)
    }

    /// Read every recorded membership's items back, for the members a
    /// resumed run may still launch or gather.
    pub(super) fn load_items(
        &mut self,
        content: &ContentStore<LocalObjectStore>,
    ) -> Result<(), String> {
        for (expansion, digest) in &self.collections {
            let bytes = content.load(digest).text()?;
            let collection = CanonicalJson::parse(&bytes).text()?;
            let recorded = self
                .members
                .values()
                .filter(|member| member.expansion == *expansion)
                .count();
            if collection.items().map(<[CanonicalJson]>::len) != Some(recorded) {
                return Err(format!(
                    "{expansion} records {recorded} members, which is not its collection's size"
                ));
            }
            self.items.insert(*expansion, collection);
        }
        Ok(())
    }

    fn record_expansion(
        &mut self,
        instance: &ExpansionInstanceRecord,
        occurrences: &[MappedOccurrenceRecord],
    ) {
        let parts = instance.parts();
        if let Some(detail) = instance.failure() {
            self.failures.insert(instance.id(), detail.clone());
            return;
        }
        self.collections.insert(instance.id(), parts.collection);
        for (ordinal, occurrence) in occurrences.iter().enumerate() {
            self.members.insert(
                occurrence.id(),
                Mapped {
                    expansion: instance.id(),
                    ordinal,
                    key: occurrence.key().to_owned(),
                },
            );
        }
    }
}

/// What a settled expansion offers the scheduler, live and recovered: it
/// resolved, or it `contract_failed` with a detail its handlers may test.
fn site_result(node: &PlanNode, result: &ExpansionResult) -> SettledResult {
    let ExpansionResult::Failed(detail) = result else {
        return SettledResult::recorded(None);
    };
    let disposition = detail.disposition();
    let mut settled = SettledResult::failed(disposition);
    settled.tests = (0..node.tests.len())
        .filter(|test| {
            observed_condition_holds(&node.tests[*test], disposition, None, Some(detail), None)
        })
        .collect();
    settled
}

/// Why a site has no membership, for the operator.
fn failure_text(detail: &DispositionDetail, key: &Name) -> String {
    match detail.evidence() {
        TerminalEvidence::Members(members) => format!(
            "its collection has {members} elements, more than the {} an expansion may have",
            giwri_ritual::MAX_EXPANSION_POPULATION
        ),
        TerminalEvidence::Element(element) if detail.code() == DetailCode::MappedKeyDuplicate => {
            format!("element {element} of its collection repeats an earlier '{key}'")
        }
        TerminalEvidence::Element(element) => {
            format!("element {element} of its collection has no JSON string '{key}'")
        }
        _ => detail.to_string(),
    }
}

impl Driver<'_, '_> {
    /// Decide one site's membership from its preserved collection and record
    /// it whole, before any member is admitted. A collection that has none
    /// is the site's own `contract_failed` result.
    pub(super) fn expand(&mut self, admission: &PlannedAdmission) -> Result<(), GiwriError> {
        let node = &self.plan.nodes()[admission.node];
        let site = &self.ritual.expansions[&node.name];
        let location = format!("ritual.expansion.{}", node.name);
        let resolution = admission.inputs[0]
            .fact()
            .and_then(|producer| self.fates[&producer].1.as_ref())
            .expect("the scheduler expands a site only on its collection's resolution");
        let digest = resolution
            .value(&site.collection.slot)
            .expect("the scheduler expands a site only on a collection its producer resolved");
        let provenance = resolution.id();
        let collection = self.json(&location, digest)?;
        let elements = collection
            .items()
            .expect("classification verified the collection slot is an array");
        let id = RecordId::generate(RecordKind::ExpansionInstance);
        let owner = self.continuation_record.id();
        let (result, occurrences) = match decide_membership(elements, &site.key) {
            Ok(keys) => {
                let occurrences = (0..)
                    .zip(keys)
                    .map(|(ordinal, key)| {
                        MappedOccurrenceRecord::new(
                            RecordId::generate(RecordKind::MappedOccurrence),
                            owner,
                            id,
                            ordinal,
                            key.to_owned(),
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .at(&location)?;
                let ids = occurrences.iter().map(MappedOccurrenceRecord::id).collect();
                (ExpansionResult::Resolved(ids), occurrences)
            }
            Err(detail) => (ExpansionResult::Failed(detail), Vec::new()),
        };
        let anchors = admission.anchors.clone();
        let key = self.population_key(&location, admission.node, &admission.scope, anchors)?;
        let instance = ExpansionInstanceRecord::new(
            id,
            ExpansionInstanceParts {
                owner,
                key,
                collection: digest,
                provenance,
                result,
                observed_at: ObservationTimestamp::observe(ClockQuality::Unknown),
            },
        )
        .at(&location)?;
        record_consumer_fact(
            self.content,
            self.registry,
            ConsumerFactWrite::Expansion {
                instance: &instance,
                occurrences: &occurrences,
            },
        )
        .at(&location)?;
        self.populations.record_expansion(&instance, &occurrences);
        if let Some(detail) = instance.failure() {
            self.visits_report.push(AwakenVisit {
                summon: node.name.to_string(),
                member: None,
                disposition: disposition_keyword(detail.disposition()).to_owned(),
                attempted: false,
                diagnostic: Some(failure_text(detail, &site.key)),
                created: None,
                caches: Vec::new(),
            });
        } else {
            self.populations.items.insert(id, collection);
        }
        let fact = admission.expansion_fact(
            site_result(node, &instance.parts().result),
            instance.occurrences().unwrap_or_default().to_vec(),
        );
        self.facts.insert(id, fact).at(&location)
    }

    fn population_key(
        &self,
        location: &str,
        node: usize,
        scope: &[(usize, u32)],
        anchors: Vec<RecordId>,
    ) -> Result<AdmissionRecordKey, GiwriError> {
        AdmissionRecordKey::new(
            self.scope,
            self.plan.nodes()[node].name.clone(),
            self.visit_ids(scope),
            anchors,
        )
        .at(location)
    }

    /// Record a Gather over a complete population: its canonical value, the
    /// directory its consumers read, and the fact every member's entry was
    /// read from.
    pub(super) fn gather(
        &mut self,
        node: usize,
        scope: &VisitPath,
        anchors: &[RecordId],
        members: &[RecordId],
        outcomes: &BTreeSet<Name>,
    ) -> Result<RecordId, GiwriError> {
        let name = &self.plan.nodes()[node].name;
        let declared = &self.ritual.gathers[name];
        let location = format!("ritual.gather.{name}");
        let outcomes: Vec<Name> = outcomes.iter().cloned().collect();
        let (population, gathered): (Vec<_>, Vec<_>) = members
            .iter()
            .map(|member| {
                let occurrence = self.occurrence_of(*member);
                (
                    self.population_member(*member, occurrence),
                    GatheredMember {
                        occurrence,
                        activation: *member,
                        settlement: self.fates[member].0,
                    },
                )
            })
            .unzip();
        let population = GatherPopulation::new(population, outcomes.clone()).at(&location)?;
        let digest = self
            .content
            .preserve(GatherPopulation::DOMAIN, &population.to_canonical_bytes())
            .at(&location)?
            .digest();
        let delivery = preserve_gather_delivery(self.content, &population, &declared.member_slot)
            .at(&location)?
            .digest();
        let record = GatherResolutionRecord::new(
            RecordId::generate(RecordKind::GatherResolution),
            GatherResolutionParts {
                owner: self.continuation_record.id(),
                key: self.population_key(&location, node, scope, anchors.to_vec())?,
                population: digest,
                delivery,
                outcomes,
                members: gathered,
                observed_at: ObservationTimestamp::observe(ClockQuality::Unknown),
            },
        )
        .at(&location)?;
        record_consumer_fact(
            self.content,
            self.registry,
            ConsumerFactWrite::Gather(&record),
        )
        .at(&location)?;
        self.populations.deliveries.insert(record.id(), delivery);
        Ok(record.id())
    }

    fn occurrence_of(&self, member: RecordId) -> RecordId {
        *self
            .facts
            .fact(member)
            .and_then(|fact| fact.occurrences.first())
            .expect("a member of an expansion runs one occurrence")
    }

    /// The mapped key of `activation`'s occurrence, when it is a member.
    pub(super) fn mapped_key(&self, activation: RecordId) -> Option<String> {
        let occurrence = self.facts.fact(activation)?.occurrences.first()?;
        Some(self.populations.key(*occurrence).to_owned())
    }

    /// One settled member, as its population states it.
    fn population_member(&self, member: RecordId, occurrence: RecordId) -> PopulationMember {
        let fact = self
            .facts
            .fact(member)
            .expect("a cohort's members are facts of its projection");
        let disposition = fact
            .result
            .as_ref()
            .expect("a complete cohort's members are settled")
            .disposition;
        let resolution = self.fates[&member].1.as_ref();
        let governing = self.attempts.get(&member);
        let fate = match disposition {
            Disposition::Resolved => MemberFate::Resolved(
                resolution
                    .and_then(ResolvedValues::outcomes)
                    .into_iter()
                    .flatten()
                    .cloned()
                    .collect(),
            ),
            Disposition::Cancelled => MemberFate::Cancelled {
                started: self.started.contains(&member),
            },
            _ => MemberFate::Failed(
                governing
                    .and_then(|governing| governing.conditions.classification().detail())
                    .expect("a template runs a payload, whose failure has a registered detail")
                    .clone(),
            ),
        };
        let template = &self.ritual.summons[&self.plan.nodes()[fact.node].name];
        let slots = template
            .slots
            .keys()
            .map(|slot| {
                let value = match resolution {
                    Some(resolution) => resolution.value(slot),
                    None => governing
                        .and_then(|governing| governing.candidate(slot))
                        .map(|(_, value)| value),
                };
                (slot.clone(), value)
            })
            .collect();
        PopulationMember {
            key: self.populations.key(occurrence).to_owned(),
            item: self.populations.item(occurrence).clone(),
            fate,
            slots,
        }
    }

    /// `expansion.item`: the element this member was mapped from.
    pub(super) fn item_value(&self, occurrence: RecordId) -> giwri_engine::VerifiedTypedValue {
        giwri_engine::VerifiedTypedValue::opaque_json(
            giwri_grammar::ValueSource::Resolution(
                giwri_grammar::SlotRef::parse("expansion.item")
                    .expect("the reserved item source is a slot reference"),
            ),
            occurrence,
            self.populations.item(occurrence).clone(),
        )
        .expect("a mapped item is authoritative by its occurrence")
    }

    /// `<gather>.population`: the directory its resolution recorded, or
    /// `None` when `fact` is no Gather's.
    pub(super) fn gathered_slot(&self, fact: RecordId, slot: &Name) -> Option<PredecessorValue> {
        let delivery = self.populations.deliveries.get(&fact)?;
        Some(
            PredecessorValue::new(
                giwri_ritual::ValueSource::Resolution,
                fact,
                slot.clone(),
                ImmutableValue::tree(*delivery).expect("a Gather delivers a tree"),
            )
            .expect("a GatherResolution is authoritative for its population"),
        )
    }
}

/// Read back every expansion and Gather a lineage recorded: the memberships
/// for a resumed driver, and the facts for its projection.
pub(super) fn recover(
    load: &impl Fn(RecordKind) -> Result<Vec<Vec<u8>>, String>,
    plan: &ConsumerExecutionPlan,
    scope_of: &impl Fn(&[RecordId]) -> Result<VisitPath, String>,
) -> Result<(Populations, Vec<(RecordId, ConsumerFact)>), String> {
    let mut populations = Populations::default();
    let mut facts = Vec::new();
    let mut claimed = HashMap::new();
    let mut occurrences: HashMap<RecordId, MappedOccurrenceRecord> = HashMap::new();
    for bytes in load(RecordKind::MappedOccurrence)? {
        let record = MappedOccurrenceRecord::decode(&bytes).text()?;
        occurrences.insert(record.id(), record);
    }
    for bytes in load(RecordKind::ExpansionInstance)? {
        let instance = ExpansionInstanceRecord::decode(&bytes).text()?;
        let (id, parts) = (instance.id(), instance.parts());
        claim(&mut claimed, &parts.key, id)?;
        let node = pinned_node(plan, parts.key.consumer(), id)?;
        let named = instance.occurrences().unwrap_or_default();
        let members = (0..)
            .zip(named)
            .map(|(ordinal, occurrence)| {
                occurrences
                    .remove(occurrence)
                    .filter(|record| record.expansion() == id && record.ordinal() == ordinal)
                    .ok_or_else(|| format!("{id} has no recorded member {ordinal} {occurrence}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        populations.record_expansion(&instance, &members);
        let anchors = parts.key.anchors().to_vec();
        facts.push((
            id,
            ConsumerFact {
                family: FactFamily::Expansion,
                node,
                scope: scope_of(parts.key.scope_path())?,
                // The collection's producer is both what the site waited for
                // and what it read.
                reads: anchors.clone(),
                anchors,
                result: Some(site_result(&plan.nodes()[node], &parts.result)),
                states: Vec::new(),
                occurrences: named.to_vec(),
            },
        ));
    }
    for bytes in load(RecordKind::GatherResolution)? {
        let record = GatherResolutionRecord::decode(&bytes).text()?;
        let parts = record.parts();
        claim(&mut claimed, &parts.key, record.id())?;
        let node = pinned_node(plan, parts.key.consumer(), record.id())?;
        populations.deliveries.insert(record.id(), parts.delivery);
        facts.push((
            record.id(),
            cohort_fact(
                &plan.nodes()[node],
                node,
                scope_of(parts.key.scope_path())?,
                parts.key.anchors().to_vec(),
                parts.members.iter().map(|one| one.activation).collect(),
                parts.outcomes.iter().cloned(),
            ),
        ));
    }
    Ok((populations, facts))
}

/// One lineage records one result of one occurrence: a second one is a
/// divergent claim, never a choice between them.
fn claim(
    claimed: &mut HashMap<AdmissionRecordKey, RecordId>,
    key: &AdmissionRecordKey,
    record: RecordId,
) -> Result<(), String> {
    claimed.insert(key.clone(), record).map_or(Ok(()), |rival| {
        Err(format!(
            "{rival} and {record} both claim one occurrence of '{}'",
            key.consumer()
        ))
    })
}

/// The expansion a member's recorded admission is anchored on: its key names
/// its occurrence, whose expansion is what the projection orders it behind.
pub(super) fn member_anchor(
    populations: &Populations,
    decision: &giwri_engine::AdmissionRecord,
) -> Result<Option<(RecordId, RecordId)>, String> {
    if decision.kind() != giwri_engine::AdmissionKind::Member {
        return Ok(None);
    }
    let occurrence = decision.key().anchors()[0];
    populations
        .members
        .get(&occurrence)
        .map(|member| Some((member.expansion, occurrence)))
        .ok_or_else(|| {
            format!(
                "{} names {occurrence}, which no recorded expansion has",
                decision.id()
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_site_says_what_is_wrong_with_its_collection() {
        let key = Name::new("id").unwrap();
        for (detail, expected) in [
            (
                DispositionDetail::population_limit_exceeded(1001),
                "1001 elements, more than the 1000",
            ),
            (
                DispositionDetail::mapped_key_duplicate(2),
                "element 2 of its collection repeats an earlier 'id'",
            ),
            (
                DispositionDetail::mapped_key_invalid(0),
                "element 0 of its collection has no JSON string 'id'",
            ),
            (DispositionDetail::timeout(), "timeout"),
        ] {
            assert!(failure_text(&detail, &key).contains(expected), "{expected}");
        }
    }

    /// A member's admission is refused when no expansion recorded the
    /// occurrence it is anchored on.
    #[test]
    fn a_member_of_no_recorded_expansion_is_refused() {
        let occurrence = RecordId::generate(RecordKind::MappedOccurrence);
        let continuation = RecordId::generate(RecordKind::ExecutionContinuation);
        let decision = giwri_engine::AdmissionRecord::new(
            RecordId::generate(RecordKind::AdmissionDecision),
            giwri_engine::AdmissionParts {
                owner: continuation,
                key: AdmissionRecordKey::new(
                    continuation,
                    Name::new("part").unwrap(),
                    Vec::new(),
                    vec![occurrence],
                )
                .unwrap(),
                kind: giwri_engine::AdmissionKind::Member,
                alternative: Vec::new(),
                evidence: Vec::new(),
                activation: RecordId::generate(RecordKind::Activation),
                resolved_inputs: RecordId::generate(RecordKind::ResolvedInputSet),
                visit: None,
            },
        )
        .unwrap();
        let refused = member_anchor(&Populations::default(), &decision).unwrap_err();
        assert!(
            refused.contains("which no recorded expansion has"),
            "{refused}"
        );
    }
}
