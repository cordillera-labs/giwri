//! The key→source projection: which eligible prior resolution, if any, a new
//! Activation's execution contract may be answered from.
//!
//! This is a **projection over the causal fact graph**, in exactly the sense
//! `docs/causal-history-and-convergence-semantics.md` gives the word, and it is
//! written beside [`crate::instance_recovery`] for that reason — that module is
//! the same shape, reading recorded facts and deriving a current-state answer
//! that is never itself recorded. Nothing here is stored, merged, or treated as
//! authority. Losing it costs a scan and never an answer, and rebuilding it
//! from any identity-compatible history yields the same answer.
//!
//! # Why a scan, at this scale
//!
//! `RecordRegistry::enumerate` yields identities and body digests. Each planned
//! `exact` Activation takes one complete registry snapshot, then one CAS read
//! and canonical decode per `Waking` in that snapshot and — only once some
//! attempt has survived the eligibility filters — one more per admitted
//! `ActivationResolution`. Resolution facts are projected by their exact
//! `(Activation, Waking)` pair, so sibling attempts cannot lend one another
//! values. The cost is the sum of the two families and never their product: a
//! store holding no candidate reads no resolution body, and a second candidate
//! re-reads nothing.
//! `FUTURE_SCALING_CONCERNS.md` asks for minimal rebuildable indexes first and
//! names the trigger conditions under which a persisted index becomes worth its
//! migration; none of them has appeared, and this is the number those triggers
//! are measured against.
//!
//! # Eligibility, and why each test is where it is
//!
//! A source must be a `Waking` that:
//!
//! - recorded the same [`crate::ReuseKey`] — the whole of the contract
//!   comparison, including the provider's strong realization identity, so no
//!   separate equivalence check is asked: two equal keys already contain two
//!   equal identities;
//! - declared `reuse = "exact"` — a `never` producer is the author saying this
//!   result is *not* a function of its contract, and reading its output as
//!   though it were would substitute against the one declaration that forbids
//!   it;
//! - ran under kernel-enforced isolation — under the weak unsandboxed path the
//!   process-visible contract is not what was enforced, so a key computed for
//!   it describes less than the payload could actually see;
//! - resolved its Activation, with every slot value still present here.
//!
//! Disposition is not tested separately: only a resolved Activation has an
//! `ActivationResolution` at all, so an unresolved one never enters the
//! candidate set and has no moment at which it could be refused.
//!
//! # Fault blindness, on both sides
//!
//! `docs/fault-injection-semantics-and-conformance.md` forbids reuse planning
//! from consulting whether the *current* Activation is fault-targeted, and
//! nothing in this tree yet records an intervention on a Waking, so "no fault
//! is active on the source" is vacuously true. It is written as a total
//! function over [`FaultPresence`], a seam with one inhabitant, rather than as
//! a check that returns an unbuildable refusal: a reason no history can hold is
//! a spelling frozen before anything can mean it.
//!
//! # Choosing among witnesses
//!
//! Two eligible sources may hold different values under one key. That is
//! recorded evidence that an `exact` assertion was false, not an integrity
//! failure: a key is a claim about a program rather than a record identity, so
//! the same-identity/different-body law has no jurisdiction here, and every one
//! of those facts is kept. The engine selects the source whose record identity
//! spells lowest in the one canonical `kind:uuid` spelling — the same
//! lexicographic order [`giwri_store::RecordRegistry::enumerate`] already
//! yields, so no second ordering notion is introduced — and records how many
//! *distinct* slot-value vectors it chose among.
//!
//! That order is arbitrary and deterministic and is explicitly **not** a
//! chronology. [`RecordId`] derives no `Ord` and must not gain one; the
//! comparison is by canonical spelling, here, at the one site that needs it.

use crate::activation::OutcomeContract;
use crate::exec_records::{
    ActivationResolutionFacts, OutcomeSelectionEvidence, Waking, recorded_slot_values,
};
use crate::record_encoding::RecordDecodeError;
use crate::reuse_decision::{MissReason, ReuseAnswer};
use crate::reuse_key::ReuseKey;
use giwri_domain::{ActivationId, ContentDigest, RecordId, RecordKind, WakingId};
use giwri_grammar::{Name, ReusePolicy};
use giwri_sandbox::SandboxKind;
use giwri_store::{ContentStore, PhysicalObjectStore, RecordRegistry, StoreError};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What one resolution states, by declared slot name.
///
/// Named because it appears in three signatures here and reads better than the
/// pair spelled out each time.
type SlotValues = Vec<(Name, ContentDigest)>;

/// What a schema-4 classifier resolution states about its classification:
/// its whole authored label set and how it was selected.
type Classification = (BTreeSet<Name>, OutcomeSelectionEvidence);

/// One resolution's values and, when it was classified, its classification:
/// the vector witnesses are counted over.
type Stated = (SlotValues, Option<Classification>);

/// Every eligible source, keyed by its record identity's one canonical
/// spelling — which is both the deterministic selection order and the order a
/// `BTreeMap` already holds.
type Eligible = BTreeMap<String, (RecordId, Stated)>;

/// Every admitted attempt-based resolution, by the exact Activation/Waking
/// pair it resolves, with what it states about its classification: its
/// label set and selection evidence, or `None` for an unclassified one.
///
/// Built once per lookup, from the same immutable registry snapshot as the
/// candidate Wakings. No order is asked of it: the selection order lives in
/// [`Eligible`], and snapshot order only decides which duplicate resolutions
/// of one exact attempt is kept.
type Resolutions = HashMap<(ActivationId, WakingId), (RecordId, SlotValues, Recorded)>;

/// A resolution's recorded classification, before it is checked against the
/// requesting contract.
type Recorded = Option<(BTreeSet<Name>, Option<OutcomeSelectionEvidence>)>;

/// Whether a recorded fault intervention applies to one attempt.
///
/// One inhabitant, deliberately. The fault engine is post-V1 and nothing in
/// this tree records an intervention on a Waking, so the only honest answer
/// today is that none is active. The seam exists as a *type* so that the
/// eligibility rule is a total function over it: when interventions become
/// recordable, a second variant makes every match site a compile error rather
/// than a place somebody has to remember to look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultPresence {
    /// No recorded intervention applies to this attempt.
    None,
}

/// Why a source projection could not be built.
///
/// Never a miss. A store that could not be read has not established that no
/// source exists, and recording `no_source` for it would put a fabricated
/// search into history.
#[derive(Debug)]
pub enum LookupFailure {
    /// The registry or the content store refused.
    Storage(StoreError),
    /// No admitted record states a fact reuse planning must read. History
    /// that cannot supply an Activation's own inputs cannot say what that
    /// Activation would run.
    Absent {
        /// The record nothing admitted.
        record: RecordId,
    },
    /// A recorded body could not be read by this build.
    Unreadable {
        /// The record whose body refused.
        record: RecordId,
        /// What the decoder said.
        cause: RecordDecodeError,
    },
}

impl std::fmt::Display for LookupFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Storage(error) => error.fmt(f),
            Self::Absent { record } => write!(f, "no admitted record is {record}"),
            Self::Unreadable { record, cause } => {
                write!(f, "{record} could not be read: {cause}")
            }
        }
    }
}

impl std::error::Error for LookupFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error),
            Self::Absent { .. } => None,
            Self::Unreadable { cause, .. } => Some(cause),
        }
    }
}

impl From<StoreError> for LookupFailure {
    fn from(value: StoreError) -> Self {
        Self::Storage(value)
    }
}

/// One eligible source, and the values it would supply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Substitution {
    source: RecordId,
    values: SlotValues,
    classification: Option<Classification>,
    witnesses: u32,
}

impl Substitution {
    /// The prior resolution whose values would be copied.
    #[must_use]
    pub const fn source(&self) -> RecordId {
        self.source
    }

    /// The values it states, by declared slot name.
    #[must_use]
    pub fn values(&self) -> &[(Name, ContentDigest)] {
        &self.values
    }

    /// The label set and selection evidence the source was classified
    /// with, when the requesting Activation is classified by an outcome
    /// contract.
    #[must_use]
    pub fn classification(&self) -> Option<(&BTreeSet<Name>, OutcomeSelectionEvidence)> {
        self.classification
            .as_ref()
            .map(|(outcomes, evidence)| (outcomes, *evidence))
    }

    /// How many distinct slot-value vectors the eligible sources held.
    #[must_use]
    pub const fn witnesses(&self) -> u32 {
        self.witnesses
    }
}

/// What the projection found for `key`, as the answer planning records.
///
/// `contract` is the requesting Activation's outcome contract. Key equality
/// already proves a source was classified under the same canonical selector
/// contract; a source is still eligible only when its recorded selection
/// evidence re-derives, under `contract`, exactly the label set and slots it
/// recorded (the reference model's `compatible_reuse`): an exit source from
/// its recorded exit, a value source from its own recorded selector-source
/// values. A value source whose selector source is not resident is absent
/// (`source_absent`), as any other absent value is. An unclassified request
/// accepts only unclassified sources.
///
/// # Errors
///
/// Returns [`LookupFailure`] when the histories could not be read. That is not
/// a miss and must not be recorded as one.
pub fn find_substitution<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    key: ReuseKey,
    contract: Option<&OutcomeContract>,
) -> Result<(ReuseAnswer, Option<Substitution>), LookupFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let mut unconfined = false;
    let mut absent = false;
    // One point-in-time admission view governs both candidate discovery and
    // resolution association. In particular, a concurrent admission cannot
    // enter one family scan but not the other.
    let snapshot = registry.enumerate(None)?;
    // The exact Activation/Waking pair of every attempt the key, declaration,
    // and confinement test admit — collected before resolution bodies are
    // read, so a store with no candidate does not load that family.
    let mut candidates: Vec<(ActivationId, WakingId)> = Vec::new();

    for registered in snapshot
        .iter()
        .filter(|registered| registered.kind() == RecordKind::Waking)
    {
        let bytes = content.load(&registered.digest())?;
        let waking = Waking::decode(&bytes).map_err(|cause| LookupFailure::Unreadable {
            record: registered.id(),
            cause,
        })?;
        if waking.reuse_key() != Some(key) {
            continue;
        }
        // The author's own declaration, read off the attempt rather than off a
        // definition that may since have been revised.
        if waking.policy() != ReusePolicy::Exact {
            continue;
        }
        match (waking.sandbox(), FaultPresence::None) {
            (SandboxKind::Unsandboxed, FaultPresence::None) => {
                unconfined = true;
                continue;
            }
            (SandboxKind::LinuxNamespaces, FaultPresence::None) => {}
        }
        candidates.push((waking.activation(), waking.waking()));
    }

    // Keyed by the source's canonical `kind:uuid` spelling, which is both the
    // deterministic selection order and the order a `BTreeMap` already holds:
    // the first entry is the selected source, and no second ordering notion is
    // introduced to get it.
    let mut eligible: Eligible = BTreeMap::new();
    if !candidates.is_empty() {
        let resolutions = admitted_resolutions(content, &snapshot)?;
        for (activation, waking) in candidates {
            let Some((source, values, recorded)) = resolutions.get(&(activation, waking)) else {
                continue;
            };
            let classification = match reproduced(content, *source, contract, values, recorded)? {
                Reproduced::Ineligible => continue,
                Reproduced::Absent => {
                    absent = true;
                    continue;
                }
                Reproduced::Lends(classification) => classification,
            };
            if first_absent_value(content, values)?.is_some() {
                absent = true;
                continue;
            }
            eligible.insert(
                source.to_string(),
                (*source, (values.clone(), classification)),
            );
        }
    }

    let Some((_, (source, (values, classification)))) = eligible.iter().next() else {
        return Ok((
            ReuseAnswer::Miss {
                reason: refusal(unconfined, absent),
            },
            None,
        ));
    };
    let witnesses = distinct_witnesses(&eligible);
    Ok((
        ReuseAnswer::Hit {
            source: *source,
            witnesses,
        },
        Some(Substitution {
            source: *source,
            values: values.clone(),
            classification: classification.clone(),
            witnesses,
        }),
    ))
}

/// Which refusal a candidate-less search reached.
///
/// A candidate that was refused says more than one that never existed, so a
/// concrete refusal outranks `no_source`; residency outranks confinement
/// because it is the one an operator can act on by rehydrating rather than by
/// re-authoring.
const fn refusal(unconfined: bool, absent: bool) -> MissReason {
    if absent {
        MissReason::SourceAbsent
    } else if unconfined {
        MissReason::SourceUnconfined
    } else {
        MissReason::NoSource
    }
}

/// What a recorded resolution's classification makes of it as a source.
enum Reproduced {
    /// It is not the classification the requesting contract gives it.
    Ineligible,
    /// Re-deriving it needs a selector-source value this store cannot
    /// produce.
    Absent,
    /// It is, and it lends this classification (none when unclassified).
    Lends(Option<Classification>),
}

/// Whether a recorded resolution's classification is the one `contract`
/// gives it, and if so what it lends.
///
/// An unclassified request takes only an unclassified source. A classified
/// one takes only a source whose selection evidence, under `contract`,
/// re-derives exactly its recorded label set and exactly the slots it
/// resolved — the selection evidence is what is checked, never trusted. An
/// exit source re-derives from its recorded exit; a value source from the
/// selector-source values its own resolution records, loaded through the
/// trusted content store.
///
/// # Errors
///
/// A store that refuses, or a resident selector-source value that is not
/// JSON, is a history this lookup could not read — never a miss.
fn reproduced<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    source: RecordId,
    contract: Option<&OutcomeContract>,
    values: &SlotValues,
    recorded: &Recorded,
) -> Result<Reproduced, LookupFailure> {
    let (contract, outcomes, evidence) = match (contract, recorded) {
        (None, None) => return Ok(Reproduced::Lends(None)),
        (Some(contract), Some((outcomes, Some(evidence)))) => (contract, outcomes, *evidence),
        _ => return Ok(Reproduced::Ineligible),
    };
    let (code, selected) = match evidence {
        OutcomeSelectionEvidence::Exit { exit_code } if contract.selector_sources().is_empty() => {
            (exit_code, BTreeMap::new())
        }
        OutcomeSelectionEvidence::Value if !contract.selector_sources().is_empty() => {
            let sources = contract.selector_sources();
            let read: SlotValues = values
                .iter()
                .filter(|(slot, _)| sources.contains(slot))
                .cloned()
                .collect();
            if first_absent_value(content, &read)?.is_some() {
                return Ok(Reproduced::Absent);
            }
            let mut selected = BTreeMap::new();
            for (slot, value) in read {
                let bytes = content.load(&value)?;
                let json = giwri_domain::CanonicalJson::parse(&bytes).map_err(|cause| {
                    LookupFailure::Unreadable {
                        record: source,
                        cause: cause.into(),
                    }
                })?;
                selected.insert(slot, json);
            }
            (0, selected)
        }
        _ => return Ok(Reproduced::Ineligible),
    };
    let resolved: BTreeSet<&Name> = values.iter().map(|(slot, _)| slot).collect();
    Ok(match contract.select(code, &selected) {
        Some((labels, required))
            if labels == *outcomes && required.iter().collect::<BTreeSet<_>>() == resolved =>
        {
            Reproduced::Lends(Some((labels, evidence)))
        }
        _ => Reproduced::Ineligible,
    })
}

/// How many distinct slot-value vectors the eligible sources held.
///
/// Record identity, Activation and basis are excluded from the comparison
/// because each of them is per-Activation-unique: counting them would make
/// every additional source a new witness and the number would say nothing about
/// whether the `exact` claim held. A classified source's label set and exit
/// are part of its vector: two sources classified differently are evidence
/// the `exact` claim was false even when their values agree.
fn distinct_witnesses(eligible: &Eligible) -> u32 {
    let mut vectors: Vec<&Stated> = Vec::new();
    for (_, values) in eligible.values() {
        if !vectors.contains(&values) {
            vectors.push(values);
        }
    }
    u32::try_from(vectors.len()).unwrap_or(u32::MAX)
}

/// Every admitted attempt-based resolution, by the exact attempt it resolves,
/// from the lookup's immutable registry snapshot.
///
/// Each body is read through the ordinary trusted path — the projection to find
/// which record it is, then the whole-record decode of that one body — so the
/// values a substitution copies are read by the same decoder that wrote them.
///
/// A resolution based on a substitution is not an exact-reuse source: the
/// projection needs the values produced by the candidate Waking itself. Where
/// duplicate resolutions state one exact Activation/Waking pair, snapshot
/// order deterministically keeps the first.
fn admitted_resolutions<P>(
    content: &ContentStore<P>,
    snapshot: &[giwri_store::RegisteredRecord],
) -> Result<Resolutions, LookupFailure>
where
    P: PhysicalObjectStore,
{
    let mut resolutions = Resolutions::new();
    for registered in snapshot
        .iter()
        .filter(|registered| registered.kind() == RecordKind::ActivationResolution)
    {
        let bytes = content.load(&registered.digest())?;
        let facts = ActivationResolutionFacts::decode(&bytes).map_err(|cause| {
            LookupFailure::Unreadable {
                record: registered.id(),
                cause,
            }
        })?;
        let values = recorded_slot_values(&bytes).map_err(|cause| LookupFailure::Unreadable {
            record: registered.id(),
            cause,
        })?;
        let Some(waking) = facts.basis().waking() else {
            continue;
        };
        // Schemas 2 and 3 record one outcome name, not the whole set a 0.6
        // contract classifies, so they cannot reproduce a classification and
        // stay out of exact-reuse eligibility.
        if facts.outcome().is_some() {
            continue;
        }
        let recorded = facts
            .outcomes()
            .map(|outcomes| (outcomes.clone(), facts.outcome_selection()));
        resolutions
            .entry((facts.activation(), waking))
            .or_insert((facts.id(), values, recorded));
    }
    Ok(resolutions)
}

/// The first slot value of `resolution` this store cannot produce.
///
/// Residency is checked here and deliberately not *held*: V1 collapses
/// availability to present-or-absent, and a value reclaimed between this check
/// and the admission is refused there rather than silently producing a partial
/// resolution.
fn first_absent_value<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    values: &[(Name, ContentDigest)],
) -> Result<Option<ContentDigest>, StoreError> {
    crate::exec_records::first_absent(content, values.iter().map(|(_, value)| *value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activation::{ActivationPlan, ReuseOutcome};
    use crate::exec_records::{
        ActivationResolution, Basis, EnvelopeSummary, Waking, WakingAdmissions, record_waking,
    };
    use crate::resource_ceilings::EffectiveResourceCeilings;
    use crate::reuse_key::ReuseKeyBody;
    use crate::runtime_fixture::{any_obtained_runtime, any_plan, name};
    use crate::slot_observation::SlotCandidate;
    use giwri_domain::{
        ActivationId, ClockQuality, DigestDomain, ExecutorInstanceId, ObservationTimestamp,
        RecordId, WakingId,
    };
    use giwri_grammar::SlotKind;
    use giwri_sandbox::NetworkAuthority;
    use giwri_store::{
        ContentStore, LocalObjectStore, MemoryRecordRegistry, RecordTransaction as _,
    };
    use std::time::Duration;
    use tempfile::TempDir;

    fn key(bytes: &[u8]) -> ReuseKey {
        ReuseKey::of_recorded(&ContentDigest::compute(DigestDomain::ReuseKey, bytes).to_string())
            .expect("a contract digest is a key")
    }

    fn envelope() -> EnvelopeSummary {
        EnvelopeSummary::new(
            Vec::new(),
            NetworkAuthority::Denied,
            EffectiveResourceCeilings::sandboxed(Duration::from_secs(1)),
        )
    }

    /// One recorded attempt, with the three facts eligibility reads.
    fn waking(
        plan: &ActivationPlan,
        key: Option<ReuseKey>,
        policy: ReusePolicy,
        sandbox: SandboxKind,
    ) -> Waking {
        // The declared policy is derived inside `Waking::new` from the plan
        // rather than taken as an argument, so `plan` is what carries it and
        // `policy` is only what the caller is claiming about that plan.
        assert_eq!(plan.reuse(), policy, "the plan carries the declaration");
        Waking::new(
            plan.mint_record(giwri_domain::RecordKind::Waking),
            WakingId::generate(),
            plan,
            ReuseOutcome::Miss,
            key,
            &any_obtained_runtime(),
            envelope(),
            sandbox,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        )
    }

    /// A plan whose Summon declares `exact`, so the Waking it authorizes
    /// records that declaration.
    fn exact_plan() -> ActivationPlan {
        let graph = crate::runtime_fixture::shared_graph();
        ActivationPlan::of_summon(
            ActivationId::generate(),
            giwri_domain::ExecutionContinuationId::generate(),
            name("only"),
            &{
                let mut summon = graph.ritual().summons[&name("only")].clone();
                summon.reuse = Some(ReusePolicy::Exact);
                summon
            },
            graph
                .runtime(&name("only"))
                .expect("every declared Summon resolves to one Runtime"),
            None,
            RecordId::generate(giwri_domain::RecordKind::ResolvedInputSet),
            crate::view_assembly::ViewSpec::new([]),
        )
    }

    struct Fixture {
        _root: TempDir,
        content: ContentStore<LocalObjectStore>,
        registry: MemoryRecordRegistry,
    }

    impl Fixture {
        fn new() -> Self {
            let root = TempDir::new().expect("a temporary root");
            let content =
                ContentStore::new(LocalObjectStore::create(root.path()).expect("an object store"));
            Self {
                _root: root,
                content,
                registry: MemoryRecordRegistry::new(),
            }
        }

        /// Records one attempt and, when `values` is `Some`, the resolution it
        /// reached — through the ordinary admission path, so what the scan
        /// reads is what the engine writes.
        fn attempt(
            &self,
            plan: &ActivationPlan,
            key: Option<ReuseKey>,
            policy: ReusePolicy,
            sandbox: SandboxKind,
            values: Option<&[(&str, &[u8])]>,
        ) -> Option<RecordId> {
            let waking = waking(plan, key, policy, sandbox);
            self.attempt_waking(&waking, values)
        }

        /// Records a prepared attempt and, when `values` is `Some`, the
        /// resolution based on precisely its Waking identity.
        fn attempt_waking(
            &self,
            waking: &Waking,
            values: Option<&[(&str, &[u8])]>,
        ) -> Option<RecordId> {
            record_waking(
                &self.content,
                &self.registry,
                &WakingAdmissions::new(),
                waking,
                None,
            )
            .expect("the Waking is authorized");
            let values = values?;
            Some(self.resolve_waking(
                waking,
                RecordId::generate(giwri_domain::RecordKind::ActivationResolution),
                values,
            ))
        }

        /// Admits values for one already-authorized Waking under a caller-
        /// selected Resolution identity, for deterministic ordering cases.
        fn resolve_waking(
            &self,
            waking: &Waking,
            id: RecordId,
            values: &[(&str, &[u8])],
        ) -> RecordId {
            self.resolve_waking_with_outcome(waking, id, values, None)
        }

        fn resolve_waking_with_outcome(
            &self,
            waking: &Waking,
            id: RecordId,
            values: &[(&str, &[u8])],
            outcome: Option<Name>,
        ) -> RecordId {
            self.resolve_waking_as(waking, id, values, |resolution| match outcome {
                Some(outcome) => resolution.with_outcome(outcome),
                None => resolution,
            })
        }

        /// Admits a schema-4 classified resolution: `labels` selected by
        /// `exit_code`.
        fn resolve_classified(
            &self,
            waking: &Waking,
            values: &[(&str, &[u8])],
            labels: &[&str],
            exit_code: i32,
        ) -> RecordId {
            self.resolve_waking_as(
                waking,
                RecordId::generate(giwri_domain::RecordKind::ActivationResolution),
                values,
                |resolution| {
                    resolution.with_outcome_set(
                        labels.iter().map(|label| name(label)).collect(),
                        OutcomeSelectionEvidence::Exit { exit_code },
                    )
                },
            )
        }

        /// Admits a schema-4 value-classified resolution: a JSON `verdict`
        /// preserved as `verdict`'s bytes (unless `resident` is false, when
        /// they are named but never preserved), the file `values`, and
        /// `labels` with value evidence.
        fn resolve_valued(
            &self,
            waking: &Waking,
            verdict: &[u8],
            resident: bool,
            values: &[(&str, &[u8])],
            labels: &[&str],
        ) -> RecordId {
            let verdict = if resident {
                self.content
                    .preserve(DigestDomain::JsonValue, verdict)
                    .expect("the verdict preserves")
                    .digest()
            } else {
                ContentDigest::compute(DigestDomain::JsonValue, verdict)
            };
            self.resolve_waking_as(
                waking,
                RecordId::generate(giwri_domain::RecordKind::ActivationResolution),
                values,
                |resolution| {
                    let mut slots = resolution.slots().to_vec();
                    slots.push(SlotCandidate::new(name("verdict"), SlotKind::Json, verdict));
                    ActivationResolution::new(
                        resolution.id(),
                        resolution.activation(),
                        resolution.basis(),
                        slots,
                    )
                    .with_outcome_set(
                        labels.iter().map(|label| name(label)).collect(),
                        OutcomeSelectionEvidence::Value,
                    )
                },
            )
        }

        fn resolve_waking_as(
            &self,
            waking: &Waking,
            id: RecordId,
            values: &[(&str, &[u8])],
            classify: impl FnOnce(ActivationResolution) -> ActivationResolution,
        ) -> RecordId {
            let slots = values
                .iter()
                .map(|(slot, bytes)| {
                    let value = self
                        .content
                        .preserve(DigestDomain::FileContent, bytes)
                        .expect("a value preserves")
                        .digest();
                    SlotCandidate::new(name(slot), SlotKind::File, value)
                })
                .collect();
            let resolution = ActivationResolution::new(
                id,
                waking.activation(),
                Basis::Waking(waking.waking()),
                slots,
            );
            let resolution = classify(resolution);
            let body = self
                .content
                .preserve(
                    ActivationResolution::DOMAIN,
                    &resolution.to_canonical_bytes(),
                )
                .expect("the body preserves");
            let mut transaction = self.registry.begin().expect("a transaction");
            transaction
                .admit(resolution.id(), body)
                .expect("the resolution admits");
            transaction.finalize().expect("the group finalizes");
            resolution.id()
        }

        fn find(&self, key: ReuseKey) -> (ReuseAnswer, Option<Substitution>) {
            self.find_under(key, None)
        }

        fn find_under(
            &self,
            key: ReuseKey,
            contract: Option<&OutcomeContract>,
        ) -> (ReuseAnswer, Option<Substitution>) {
            find_substitution(&self.content, &self.registry, key, contract)
                .expect("the histories read")
        }

        /// One confined `exact` attempt under `key`, with no resolution yet.
        fn exact_attempt(&self, key: ReuseKey) -> Waking {
            let waking = waking(
                &exact_plan(),
                Some(key),
                ReusePolicy::Exact,
                SandboxKind::LinuxNamespaces,
            );
            self.attempt_waking(&waking, None);
            waking
        }
    }

    /// `pass` on exits 0 and 3, `fail` on exit 1 requiring `log`, and a
    /// common `report` slot.
    fn contract() -> OutcomeContract {
        let slots = ["report", "log"]
            .into_iter()
            .map(|slot| {
                (
                    name(slot),
                    giwri_grammar::SummonSlot {
                        kind: SlotKind::File,
                        adapter: None,
                        shape: None,
                    },
                )
            })
            .collect();
        let exit = |codes: &[i32], slots: Option<&[&str]>| giwri_grammar::GateOutcome {
            selector: giwri_grammar::GateSelector::Exit(codes.iter().copied().collect()),
            slots: slots.map(|slots| slots.iter().map(|slot| name(slot)).collect()),
        };
        OutcomeContract::new(
            &slots,
            [
                (name("pass"), exit(&[0, 3], None)),
                (name("fail"), exit(&[1], Some(&["log"]))),
            ]
            .into_iter()
            .collect(),
        )
    }

    /// `pass` on `verdict.ok = true`, `fail` on `false` requiring `log`;
    /// `verdict` is the common selector source.
    fn value_contract() -> OutcomeContract {
        let slot = |kind| giwri_grammar::SummonSlot {
            kind,
            adapter: None,
            shape: None,
        };
        let gate = |text: &str| {
            giwri_grammar::GateOutcome::from_authored(&toml::from_str(text).unwrap(), "outcome")
                .unwrap()
        };
        OutcomeContract::new(
            &BTreeMap::from([
                (name("verdict"), slot(SlotKind::Json)),
                (name("log"), slot(SlotKind::File)),
            ]),
            BTreeMap::from([
                (name("pass"), gate("value='verdict.ok'\neq=true")),
                (
                    name("fail"),
                    gate("value='verdict.ok'\neq=false\nslots=['log']"),
                ),
            ]),
        )
    }

    /// A value-classified source lends its label set with value evidence
    /// only when the requesting contract re-derives, from the source's own
    /// recorded verdict, exactly its labels and resolved slots.
    #[test]
    fn a_value_classified_source_is_eligible_only_when_its_verdict_reproduces() {
        let contract = value_contract();
        let shared = key(b"a value contract");
        let fixture = Fixture::new();
        let source = fixture.resolve_valued(
            &fixture.exact_attempt(shared),
            br#"{"ok":false}"#,
            true,
            &[("log", b"l")],
            &["fail"],
        );
        let (answer, found) = fixture.find_under(shared, Some(&contract));
        assert_eq!(
            answer,
            ReuseAnswer::Hit {
                source,
                witnesses: 1
            }
        );
        let found = found.expect("an eligible source");
        assert_eq!(
            found.classification(),
            Some((
                &BTreeSet::from([name("fail")]),
                OutcomeSelectionEvidence::Value
            ))
        );
        // The substitution lends a schema-4 resolution with that evidence.
        let (labels, evidence) = found.classification().expect("classified");
        let substituted = ActivationResolution::of_substitution(
            RecordId::generate(giwri_domain::RecordKind::ActivationResolution),
            ActivationId::generate(),
            found.source(),
            Vec::new(),
        )
        .with_outcome_set(labels.clone(), evidence);
        let stored = ActivationResolutionFacts::decode(&substituted.to_canonical_bytes())
            .expect("the substitution reads back");
        assert_eq!(stored.outcomes(), Some(&BTreeSet::from([name("fail")])));
        assert_eq!(
            stored.outcome_selection(),
            Some(OutcomeSelectionEvidence::Value)
        );
        // An exit contract takes no value-classified source.
        assert_eq!(fixture.find_under(shared, Some(&self::contract())).1, None);

        for (verdict, values, labels) in [
            // A recorded label set the verdict does not select.
            (
                &br#"{"ok":false}"#[..],
                &[("log", &b"l"[..])][..],
                &["pass"][..],
            ),
            // A selected label's slot that was not resolved.
            (&br#"{"ok":false}"#[..], &[][..], &["fail"][..]),
            // A slot resolved that the selection does not require.
            (
                &br#"{"ok":true}"#[..],
                &[("log", &b"l"[..])][..],
                &["pass"][..],
            ),
        ] {
            let fixture = Fixture::new();
            fixture.resolve_valued(
                &fixture.exact_attempt(shared),
                verdict,
                true,
                values,
                labels,
            );
            assert_eq!(
                fixture.find_under(shared, Some(&contract)),
                (
                    ReuseAnswer::Miss {
                        reason: MissReason::NoSource
                    },
                    None
                ),
                "{labels:?}"
            );
        }
    }

    /// Owner decision 3: a value-selected source whose verdict is no longer
    /// resident is absent, exactly like any other absent value.
    #[test]
    fn a_value_source_whose_verdict_is_not_resident_is_source_absent() {
        let shared = key(b"a value contract");
        let fixture = Fixture::new();
        fixture.resolve_valued(
            &fixture.exact_attempt(shared),
            br#"{"ok":true}"#,
            false,
            &[],
            &["pass"],
        );
        assert_eq!(
            fixture.find_under(shared, Some(&value_contract())).0,
            ReuseAnswer::Miss {
                reason: MissReason::SourceAbsent
            }
        );
    }

    /// A resident verdict that is not JSON is a history this build cannot
    /// read, never a miss.
    #[test]
    fn a_value_source_whose_verdict_does_not_parse_is_unreadable() {
        let shared = key(b"a value contract");
        let fixture = Fixture::new();
        let source = fixture.resolve_valued(
            &fixture.exact_attempt(shared),
            b"not json",
            true,
            &[],
            &["pass"],
        );
        let failure = find_substitution(
            &fixture.content,
            &fixture.registry,
            shared,
            Some(&value_contract()),
        )
        .expect_err("an unreadable verdict is not a miss");
        assert!(
            matches!(failure, LookupFailure::Unreadable { record, .. } if record == source),
            "{failure}"
        );
    }

    /// Two value sources with one verdict and one value vector are one
    /// witness: their labels and evidence are derived from the values, so
    /// they cannot differ.
    #[test]
    fn value_witnesses_count_values_labels_and_evidence() {
        let shared = key(b"a value contract");
        let fixture = Fixture::new();
        for log in [&b"same"[..], b"same", b"other"] {
            fixture.resolve_valued(
                &fixture.exact_attempt(shared),
                br#"{"ok":false}"#,
                true,
                &[("log", log)],
                &["fail"],
            );
        }
        let (answer, _) = fixture.find_under(shared, Some(&value_contract()));
        assert!(
            matches!(answer, ReuseAnswer::Hit { witnesses: 2, .. }),
            "{answer:?}"
        );
    }

    /// Plan item 6.5: a classified source lends its label set and selecting
    /// exit only when that evidence re-derives, under the requesting
    /// contract, exactly what it recorded.
    #[test]
    fn a_classified_source_is_eligible_only_when_its_selection_evidence_reproduces() {
        let contract = contract();
        let fixture = Fixture::new();
        let shared = key(b"a classified contract");
        let source = fixture.resolve_classified(
            &fixture.exact_attempt(shared),
            &[("report", b"r"), ("log", b"l")],
            &["fail"],
            1,
        );
        let (answer, found) = fixture.find_under(shared, Some(&contract));
        assert_eq!(
            answer,
            ReuseAnswer::Hit {
                source,
                witnesses: 1
            }
        );
        let found = found.expect("an eligible source");
        assert_eq!(
            found.classification(),
            Some((
                &BTreeSet::from([name("fail")]),
                OutcomeSelectionEvidence::Exit { exit_code: 1 }
            ))
        );
        // An unclassified request takes no classified source.
        assert_eq!(fixture.find(shared).1, None);

        for (labels, exit, values) in [
            // A label the exit does not select.
            (
                &["pass"][..],
                1,
                &[("report", &b"r"[..]), ("log", &b"l"[..])][..],
            ),
            // A selected outcome-specific slot that was not resolved.
            (&["fail"][..], 1, &[("report", &b"r"[..])][..]),
            // An unclaimed nonzero exit resolves nothing.
            (&[][..], 2, &[("report", &b"r"[..])][..]),
        ] {
            let fixture = Fixture::new();
            fixture.resolve_classified(&fixture.exact_attempt(shared), values, labels, exit);
            let (answer, found) = fixture.find_under(shared, Some(&contract));
            assert!(found.is_none(), "{labels:?} on exit {exit}");
            assert_eq!(
                answer,
                ReuseAnswer::Miss {
                    reason: MissReason::NoSource
                }
            );
        }

        // A classified request takes no unclassified source.
        let fixture = Fixture::new();
        fixture.resolve_waking(
            &fixture.exact_attempt(shared),
            RecordId::generate(giwri_domain::RecordKind::ActivationResolution),
            &[("report", b"r")],
        );
        assert_eq!(fixture.find_under(shared, Some(&contract)).1, None);
        assert!(fixture.find(shared).1.is_some());
    }

    /// Two sources with one value vector but different selecting exits are
    /// two witnesses: the `exact` claim did not hold.
    #[test]
    fn classified_witnesses_count_label_sets_and_exits() {
        let contract = contract();
        let fixture = Fixture::new();
        let shared = key(b"a classified contract");
        for exit in [0, 3] {
            fixture.resolve_classified(
                &fixture.exact_attempt(shared),
                &[("report", b"same")],
                &["pass"],
                exit,
            );
        }
        let (answer, _) = fixture.find_under(shared, Some(&contract));
        assert!(
            matches!(answer, ReuseAnswer::Hit { witnesses: 2, .. }),
            "{answer:?}"
        );
    }

    /// A store holding nothing has established nothing, and says so with the
    /// reason an operator can act on.
    #[test]
    fn a_history_with_no_matching_contract_is_a_no_source_miss() {
        let fixture = Fixture::new();
        let (answer, found) = fixture.find(key(b"a contract"));
        assert_eq!(
            answer,
            ReuseAnswer::Miss {
                reason: MissReason::NoSource
            }
        );
        assert!(found.is_none());

        // An attempt under a different contract is not this Activation's.
        fixture.attempt(
            &exact_plan(),
            Some(key(b"another contract")),
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
            Some(&[("report", b"a value")]),
        );
        assert_eq!(
            fixture.find(key(b"a contract")).0,
            ReuseAnswer::Miss {
                reason: MissReason::NoSource
            }
        );
    }

    /// An explicitly unsandboxed consumer is offered nothing a sandboxed
    /// source produced, and the *key* is what keeps them apart.
    ///
    /// Before the ceilings landed, the two backends computed one key and were
    /// separated only by the source-side filter above. They now compute two,
    /// because the envelope records core-file zero and the scratch footprint as
    /// enforced on one backend and not established on the other, and both are
    /// process-visible. That is the answer two replicas reach without
    /// consulting a filter, and its cost is stated rather than discovered: the
    /// developer path consumes no substitution at all.
    #[test]
    fn an_unsandboxed_consumer_shares_no_contract_with_a_sandboxed_source() {
        let plan = exact_plan();
        let scopes = Vec::new();
        let contract = |sandbox| {
            let envelope = EnvelopeSummary::new(
                scopes.clone(),
                NetworkAuthority::Denied,
                plan.effective_ceilings(sandbox),
            );
            ReuseKeyBody::new(
                plan.command().to_vec(),
                BTreeMap::new(),
                Vec::new(),
                Vec::new(),
                None,
                BTreeMap::new(),
                Vec::new(),
                envelope,
                "sha256:abcdef",
            )
            .key()
        };
        let confined = contract(SandboxKind::LinuxNamespaces);
        let weak = contract(SandboxKind::Unsandboxed);
        assert_ne!(
            confined, weak,
            "the two differ by the enforcement statuses alone, and that is enough"
        );

        let fixture = Fixture::new();
        fixture.attempt(
            &exact_plan(),
            Some(confined),
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
            Some(&[("report", b"a value")]),
        );
        assert_eq!(
            fixture.find(weak).0,
            ReuseAnswer::Miss {
                reason: MissReason::NoSource
            },
            "an unsandboxed consumer never reaches the eligibility filter, because it never \
             reaches the source's contract"
        );
    }

    /// Each eligibility test refuses with its own reason, and a candidate that
    /// was refused says more than one that never existed.
    #[test]
    fn each_eligibility_test_produces_its_own_recorded_reason() {
        let contract = key(b"a contract");

        // A `never` producer is the author declaring nondeterminism, so its
        // result is never a source — and its refusal is indistinguishable from
        // absence, because there was never a claim to refuse.
        let declared = Fixture::new();
        declared.attempt(
            &any_plan(),
            Some(contract),
            ReusePolicy::Never,
            SandboxKind::LinuxNamespaces,
            Some(&[("report", b"a value")]),
        );
        assert_eq!(
            declared.find(contract).0,
            ReuseAnswer::Miss {
                reason: MissReason::NoSource
            },
            "a never producer is not a source"
        );

        // Under the weak unsandboxed path the process-visible contract is not
        // what was enforced.
        let unconfined = Fixture::new();
        unconfined.attempt(
            &exact_plan(),
            Some(contract),
            ReusePolicy::Exact,
            SandboxKind::Unsandboxed,
            Some(&[("report", b"a value")]),
        );
        assert_eq!(
            unconfined.find(contract).0,
            ReuseAnswer::Miss {
                reason: MissReason::SourceUnconfined
            }
        );

        // An unresolved Activation has no resolution at all, so it never
        // enters the candidate set and has no moment at which it is refused.
        let unresolved = Fixture::new();
        unresolved.attempt(
            &exact_plan(),
            Some(contract),
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
            None,
        );
        assert_eq!(
            unresolved.find(contract).0,
            ReuseAnswer::Miss {
                reason: MissReason::NoSource
            }
        );

        // A Waking whose realization identity was weak recorded no key, so it
        // matches nothing.
        let weak = Fixture::new();
        weak.attempt(
            &exact_plan(),
            None,
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
            Some(&[("report", b"a value")]),
        );
        assert_eq!(
            weak.find(contract).0,
            ReuseAnswer::Miss {
                reason: MissReason::NoSource
            }
        );
    }

    /// Residency is a property of the store being asked, and its absence is a
    /// different fact from having found nothing.
    #[test]
    fn a_source_whose_value_this_store_cannot_produce_is_absent_rather_than_missing() {
        let fixture = Fixture::new();
        let contract = key(b"a contract");
        let plan = exact_plan();
        let waking = waking(
            &plan,
            Some(contract),
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
        );
        record_waking(
            &fixture.content,
            &fixture.registry,
            &WakingAdmissions::new(),
            &waking,
            None,
        )
        .expect("the Waking is authorized");

        // A resolution naming a value nothing preserved. Ordinary admission
        // refuses that, so it is written directly to build the state a
        // reclamation between two runs would leave.
        let resolution = ActivationResolution::new(
            RecordId::generate(giwri_domain::RecordKind::ActivationResolution),
            plan.activation(),
            Basis::Waking(waking.waking()),
            vec![SlotCandidate::new(
                name("report"),
                SlotKind::File,
                ContentDigest::compute(DigestDomain::FileContent, b"reclaimed"),
            )],
        );
        let body = fixture
            .content
            .preserve(
                ActivationResolution::DOMAIN,
                &resolution.to_canonical_bytes(),
            )
            .expect("the body preserves");
        let mut transaction = fixture.registry.begin().expect("a transaction");
        transaction
            .admit(resolution.id(), body)
            .expect("the resolution admits");
        transaction.finalize().expect("it finalizes");

        assert_eq!(
            fixture.find(contract).0,
            ReuseAnswer::Miss {
                reason: MissReason::SourceAbsent
            },
            "a refused candidate says more than one that never existed"
        );
    }

    /// Two sources agreeing are one witness; two disagreeing are two, and the
    /// selection is by canonical spelling rather than by anything a store
    /// happens to remember.
    #[test]
    fn disagreeing_sources_are_counted_as_witnesses_and_selected_deterministically() {
        let contract = key(b"a contract");

        let agreeing = Fixture::new();
        for _ in 0..2 {
            agreeing.attempt(
                &exact_plan(),
                Some(contract),
                ReusePolicy::Exact,
                SandboxKind::LinuxNamespaces,
                Some(&[("report", b"one answer")]),
            );
        }
        let (answer, found) = agreeing.find(contract);
        let found = found.expect("an eligible source");
        assert_eq!(found.witnesses(), 1, "one program, one answer");
        assert_eq!(
            answer,
            ReuseAnswer::Hit {
                source: found.source(),
                witnesses: 1
            }
        );
        assert_eq!(found.values().len(), 1);
        assert_eq!(found.values()[0].0, name("report"));
        assert!(format!("{found:?}").contains("Substitution"));
        assert_eq!(found, found.clone());

        let disagreeing = Fixture::new();
        let first = disagreeing
            .attempt(
                &exact_plan(),
                Some(contract),
                ReusePolicy::Exact,
                SandboxKind::LinuxNamespaces,
                Some(&[("report", b"one answer")]),
            )
            .expect("a resolution");
        let second = disagreeing
            .attempt(
                &exact_plan(),
                Some(contract),
                ReusePolicy::Exact,
                SandboxKind::LinuxNamespaces,
                Some(&[("report", b"another answer")]),
            )
            .expect("a resolution");
        let (answer, found) = disagreeing.find(contract);
        let found = found.expect("an eligible source");
        assert_eq!(found.witnesses(), 2, "the exact claim was false");
        // The one canonical `kind:uuid` spelling, sorted by the same
        // lexicographic order the registry enumerates in.
        let mut ordered = [first, second];
        ordered.sort_by_key(ToString::to_string);
        let expected = ordered[0];
        assert_eq!(found.source(), expected, "the canonical-lowest spelling");
        assert_eq!(
            answer,
            ReuseAnswer::Hit {
                source: expected,
                witnesses: 2
            }
        );
        assert_eq!(
            disagreeing
                .find(contract)
                .1
                .expect("the same answer")
                .source(),
            expected,
            "the selection does not depend on when it was asked"
        );
    }

    /// One Activation resumed in sibling continuations can have multiple
    /// attempt-based resolutions. Each eligible Waking contributes only its
    /// own values to the project-global exact-reuse projection.
    #[test]
    fn sibling_attempt_resolutions_for_one_activation_are_paired_by_waking() {
        let fixture = Fixture::new();
        let contract = key(b"a contract");
        let plan = exact_plan();
        let first_waking = waking(
            &plan,
            Some(contract),
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
        );
        let second_waking = waking(
            &plan,
            Some(contract),
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
        );
        fixture.attempt_waking(&first_waking, None);
        fixture.attempt_waking(&second_waking, None);
        let mut resolution_ids = [
            RecordId::generate(giwri_domain::RecordKind::ActivationResolution),
            RecordId::generate(giwri_domain::RecordKind::ActivationResolution),
        ];
        resolution_ids.sort_by_key(ToString::to_string);
        let first = fixture.resolve_waking(
            &first_waking,
            resolution_ids[1],
            &[("report", b"first sibling")],
        );
        let second = fixture.resolve_waking(
            &second_waking,
            resolution_ids[0],
            &[("report", b"second sibling")],
        );

        let (answer, found) = fixture.find(contract);
        let found = found.expect("both exact source attempts are eligible");
        assert_eq!(first, resolution_ids[1]);
        assert_eq!(second, resolution_ids[0]);
        let expected_source = second;

        assert_eq!(found.source(), expected_source);
        assert_eq!(found.witnesses(), 2, "the sibling attempts disagree");
        assert_eq!(
            found.values(),
            &[(
                name("report"),
                ContentDigest::compute(DigestDomain::FileContent, b"second sibling")
            )]
        );
        assert_eq!(
            answer,
            ReuseAnswer::Hit {
                source: expected_source,
                witnesses: 2
            }
        );
    }

    #[test]
    fn outcome_bearing_sources_are_ineligible_without_selection_evidence() {
        let fixture = Fixture::new();
        let contract = key(b"same slots, different outcome");
        let plan = exact_plan();
        let first_waking = waking(
            &plan,
            Some(contract),
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
        );
        let second_waking = waking(
            &plan,
            Some(contract),
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
        );
        fixture.attempt_waking(&first_waking, None);
        fixture.attempt_waking(&second_waking, None);
        let mut ids = [
            RecordId::generate(RecordKind::ActivationResolution),
            RecordId::generate(RecordKind::ActivationResolution),
        ];
        ids.sort_by_key(ToString::to_string);
        fixture.resolve_waking_with_outcome(
            &first_waking,
            ids[0],
            &[("report", b"same bytes")],
            Some(name("accepted")),
        );
        fixture.resolve_waking_with_outcome(
            &second_waking,
            ids[1],
            &[("report", b"same bytes")],
            Some(name("rejected")),
        );

        let (answer, found) = fixture.find(contract);
        assert!(
            found.is_none(),
            "outcome-only records lack selector evidence"
        );
        assert_eq!(
            answer,
            ReuseAnswer::Miss {
                reason: MissReason::NoSource,
            }
        );
    }

    /// A substitution records copied values, not values produced by the
    /// candidate Waking itself. It must therefore never become an exact-reuse
    /// source, even when its Waking carries the matching key and policy.
    #[test]
    fn a_substitution_resolution_is_not_an_exact_reuse_source() {
        let fixture = Fixture::new();
        let contract = key(b"a contract");
        let plan = exact_plan();
        let source = fixture
            .attempt(
                &plan,
                Some(contract),
                ReusePolicy::Exact,
                SandboxKind::LinuxNamespaces,
                Some(&[("report", b"physical source")]),
            )
            .expect("the physical source resolves from a Waking");

        let copied = waking(
            &plan,
            Some(contract),
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
        );
        fixture.attempt_waking(&copied, None);
        let copied_resolution = ActivationResolution::of_substitution(
            RecordId::generate(giwri_domain::RecordKind::ActivationResolution),
            copied.activation(),
            source,
            vec![SlotCandidate::new(
                name("report"),
                SlotKind::File,
                ContentDigest::compute(DigestDomain::FileContent, b"copied value"),
            )],
        );
        let body = fixture
            .content
            .preserve(
                ActivationResolution::DOMAIN,
                &copied_resolution.to_canonical_bytes(),
            )
            .expect("the copied resolution preserves");
        let mut transaction = fixture.registry.begin().expect("a transaction");
        transaction
            .admit(copied_resolution.id(), body)
            .expect("the copied resolution admits");
        transaction.finalize().expect("the group finalizes");

        let (answer, found) = fixture.find(contract);
        let found = found.expect("the physical source remains eligible");
        assert_eq!(found.source(), source);
        assert_eq!(found.witnesses(), 1);
        assert_eq!(
            found.values(),
            &[(
                name("report"),
                ContentDigest::compute(DigestDomain::FileContent, b"physical source")
            )]
        );
        assert_eq!(
            answer,
            ReuseAnswer::Hit {
                source,
                witnesses: 1
            }
        );
    }

    /// An unresolved/retryable source attempt cannot borrow the successful
    /// resolution of another Waking for the same Activation. The sibling has
    /// no reuse key, so it is deliberately not a candidate for this lookup.
    #[test]
    fn an_unresolved_waking_cannot_borrow_a_siblings_resolution() {
        let fixture = Fixture::new();
        let contract = key(b"a contract");
        let plan = exact_plan();
        let unresolved = waking(
            &plan,
            Some(contract),
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
        );
        fixture.attempt_waking(&unresolved, None);

        let sibling = waking(
            &plan,
            None,
            ReusePolicy::Exact,
            SandboxKind::LinuxNamespaces,
        );
        fixture.attempt_waking(&sibling, Some(&[("report", b"sibling value")]));

        assert_eq!(
            fixture.find(contract).0,
            ReuseAnswer::Miss {
                reason: MissReason::NoSource
            },
            "the candidate Waking has no resolution based on its own identity"
        );
    }

    /// A store that cannot be read has established nothing, and answering
    /// `no_source` for it would put a fabricated search into history.
    #[test]
    fn a_history_that_cannot_be_read_is_a_failure_rather_than_a_miss() {
        let fixture = Fixture::new();
        let contract = key(b"a contract");
        let body = fixture
            .content
            .preserve(Waking::DOMAIN, b"{\"schema\":4}")
            .expect("bytes preserve");
        let mut transaction = fixture.registry.begin().expect("a transaction");
        transaction
            .admit(RecordId::generate(giwri_domain::RecordKind::Waking), body)
            .expect("it admits");
        transaction.finalize().expect("it finalizes");

        let failure = find_substitution(&fixture.content, &fixture.registry, contract, None)
            .expect_err("this build cannot read that body");
        assert!(matches!(failure, LookupFailure::Unreadable { .. }));
        assert!(failure.to_string().contains("could not be read"));
        assert!(std::error::Error::source(&failure).is_some());
        assert!(format!("{failure:?}").contains("Unreadable"));

        // A resolution body whose header this build reads and whose values it
        // cannot: the two reads are separate refusals, and each names the
        // record it failed on.
        let plan = exact_plan();
        let honest = crate::exec_records::ActivationResolution::new(
            RecordId::generate(giwri_domain::RecordKind::ActivationResolution),
            plan.activation(),
            Basis::Waking(WakingId::generate()),
            Vec::new(),
        )
        .to_canonical_bytes();
        for corrupted in [
            b"{\"schema\":1}".to_vec(),
            String::from_utf8(honest)
                .expect("canonical bytes are UTF-8")
                .replace(r#""slot":{}"#, r#""slot":{"report":7}"#)
                .into_bytes(),
        ] {
            let fixture = Fixture::new();
            fixture.attempt(
                &plan,
                Some(contract),
                ReusePolicy::Exact,
                SandboxKind::LinuxNamespaces,
                None,
            );
            let body = fixture
                .content
                .preserve(
                    crate::exec_records::ActivationResolution::DOMAIN,
                    &corrupted,
                )
                .expect("bytes preserve");
            let mut transaction = fixture.registry.begin().expect("a transaction");
            transaction
                .admit(
                    RecordId::generate(giwri_domain::RecordKind::ActivationResolution),
                    body,
                )
                .expect("it admits");
            transaction.finalize().expect("it finalizes");
            let failure = find_substitution(&fixture.content, &fixture.registry, contract, None)
                .expect_err("this build cannot read that resolution");
            assert!(matches!(failure, LookupFailure::Unreadable { .. }));
        }

        // History that cannot supply an Activation's own inputs cannot say what
        // that Activation would run: an absence, with nothing beneath it to
        // explain.
        let absent = LookupFailure::Absent {
            record: RecordId::generate(giwri_domain::RecordKind::ResolvedInputSet),
        };
        assert!(absent.to_string().contains("no admitted record is"));
        assert!(std::error::Error::source(&absent).is_none());
        assert!(format!("{absent:?}").contains("Absent"));

        let storage = LookupFailure::from(giwri_store::StoreError::new(
            "the registry is unreachable",
            giwri_store::StoreErrorKind::UnreadableObjectStore("no such registry".to_owned()),
        ));
        assert!(matches!(storage, LookupFailure::Storage(_)));
        assert!(storage.to_string().contains("unreachable"));
        assert!(std::error::Error::source(&storage).is_some());
    }

    /// A registry that remembers each snapshot request made through it.
    ///
    /// The projection must enumerate exactly one complete snapshot rather
    /// than taking inconsistent family-scoped views. Everything else it does
    /// delegates.
    struct CountingRegistry<'registry> {
        inner: &'registry MemoryRecordRegistry,
        asked: std::cell::RefCell<Vec<Option<RecordKind>>>,
    }

    impl<'registry> CountingRegistry<'registry> {
        fn new(inner: &'registry MemoryRecordRegistry) -> Self {
            Self {
                inner,
                asked: std::cell::RefCell::new(Vec::new()),
            }
        }

        /// The exact point-in-time snapshot requests made.
        fn requests(&self) -> Vec<Option<RecordKind>> {
            self.asked.borrow().clone()
        }
    }

    impl RecordRegistry for CountingRegistry<'_> {
        type Transaction<'registry>
            = giwri_store::MemoryTransaction<'registry>
        where
            Self: 'registry;

        fn lookup(
            &self,
            id: RecordId,
        ) -> giwri_store::StoreResult<Option<giwri_store::RegisteredRecord>> {
            self.inner.lookup(id)
        }

        fn enumerate(
            &self,
            kind: Option<RecordKind>,
        ) -> giwri_store::StoreResult<Vec<giwri_store::RegisteredRecord>> {
            self.asked.borrow_mut().push(kind);
            self.inner.enumerate(kind)
        }

        fn begin(&self) -> giwri_store::StoreResult<Self::Transaction<'_>> {
            self.inner.begin()
        }

        fn capabilities(&self) -> giwri_store::RegistryCapabilities {
            self.inner.capabilities()
        }
    }

    /// Candidate discovery, cut of eligible resolutions, and source pairing
    /// all use one immutable complete registry snapshot.
    #[test]
    fn one_complete_registry_snapshot_drives_the_whole_lookup() {
        let fixture = Fixture::new();
        let contract = key(b"a contract");
        for _ in 0..3 {
            fixture.attempt(
                &exact_plan(),
                Some(contract),
                ReusePolicy::Exact,
                SandboxKind::LinuxNamespaces,
                Some(&[("report", b"one answer")]),
            );
        }

        let counting = CountingRegistry::new(&fixture.registry);
        let (answer, found) = find_substitution(&fixture.content, &counting, contract, None)
            .expect("the histories read");
        assert!(matches!(answer, ReuseAnswer::Hit { .. }));
        assert_eq!(found.expect("an eligible source").witnesses(), 1);
        assert_eq!(counting.requests(), [None], "one complete immutable view");

        // A search that reaches no candidate pays nothing for the resolutions
        // it would never have read.
        let counting = CountingRegistry::new(&fixture.registry);
        assert_eq!(
            find_substitution(&fixture.content, &counting, key(b"another contract"), None)
                .expect("the histories read")
                .0,
            ReuseAnswer::Miss {
                reason: MissReason::NoSource
            }
        );
        assert_eq!(counting.requests(), [None], "even a miss has one snapshot");

        // The double is the registry underneath it in everything it does not
        // count.
        assert_eq!(counting.capabilities(), fixture.registry.capabilities());
        assert!(
            counting
                .lookup(RecordId::generate(giwri_domain::RecordKind::Waking))
                .expect("the registry answers")
                .is_none()
        );
        drop(counting.begin().expect("a transaction"));
    }

    /// The fault seam is a type with one inhabitant rather than a check that
    /// can never fail: a second variant must be a compile error at every
    /// decision site, not a place somebody remembers to look.
    #[test]
    fn the_fault_seam_is_total_over_one_inhabitant() {
        let present = FaultPresence::None;
        assert_eq!(present, FaultPresence::None);
        assert!(format!("{present:?}").contains("None"));
        match present {
            FaultPresence::None => {}
        }
    }
}
