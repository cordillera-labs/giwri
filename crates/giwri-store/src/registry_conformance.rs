//! The shared conformance suite every record-registry adapter must survive.
//!
//! The admission architecture only stays replaceable if alternative backends are
//! directly comparable, and they are only comparable if they are held to one set
//! of cases rather than to whatever each adapter's own tests thought to check.
//! This module is that one set, and it is the executable form of invariant
//! five: the same cases run unchanged against an embedded transactional database
//! and against a mutex around two maps.
//!
//! An adapter declares [`RegistryCapabilities`], and the suite reads the
//! declaration:
//!
//! - a case whose required property the adapter claims **must pass**. Claiming a
//!   property and failing its case is a hard failure, not a caveat;
//! - a case whose required property the adapter does not claim is **skipped**,
//!   and the report says which property caused the skip;
//! - a property that no case exercises yet is reported as **not exercised**,
//!   because a passing report that quietly proves less than it appears to is
//!   worse than an honest gap. A successful check, a skipped check, and a check
//!   that never ran are three different states and the report distinguishes all
//!   three.
//!
//! The suite takes a factory rather than a registry so it can reopen the same
//! durable state twice, which is the only way to ask an adapter whether a
//! finalized transaction actually survived being closed. It also takes the
//! preserved content the record bodies live in, because *Preserve before
//! Record* is not a rule the suite may work around: every body a case admits is
//! preserved through the ordinary content store first, and the
//! [`Preserved`] token it gets back is the only thing an admission accepts.
//!
//! Every case mints fresh record identities, so cases sharing one backing
//! registry cannot collide and a case can still make exact claims about the
//! admissions it made.

use crate::content::Preserved;
use crate::record_registry::{
    Finalized, PreservedContent, RecordRegistry, RecordTransaction, RegisteredRecord,
    RegistryCapabilities, RegistryProperty,
};
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{DigestDomain, RecordId, RecordKind};
use std::fmt;

/// How many independent transactions race in the concurrency case.
const RACING_TRANSACTIONS: usize = 8;

/// The domain the suite preserves its opaque record bodies in.
///
/// The registry is content-opaque: it never inspects a body and never chooses a
/// domain. The suite has to choose one to preserve anything at all, and picks
/// the domain that carries the least semantics.
const BODY_DOMAIN: DigestDomain = DigestDomain::FileContent;

/// What one conformance case did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryCaseOutcome {
    /// The adapter claimed what the case requires and honoured it.
    Passed,
    /// The adapter does not claim this property, so the case did not run.
    Skipped(RegistryProperty),
    /// The adapter claimed what the case requires and did not honour it.
    Failed(Vec<String>),
}

/// One case of the suite, and what the adapter did with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryConformanceCase {
    name: &'static str,
    requires: &'static [RegistryProperty],
    outcome: RegistryCaseOutcome,
}

impl RegistryConformanceCase {
    /// The stable name of this case.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The properties an adapter must claim for this case to run.
    #[must_use]
    pub const fn requires(&self) -> &'static [RegistryProperty] {
        self.requires
    }

    /// What the adapter did with this case.
    #[must_use]
    pub const fn outcome(&self) -> &RegistryCaseOutcome {
        &self.outcome
    }
}

/// What one adapter did with the whole suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryConformanceReport {
    cases: Vec<RegistryConformanceCase>,
}

impl RegistryConformanceReport {
    /// Every case, in the order the suite ran them.
    pub fn cases(&self) -> impl Iterator<Item = &RegistryConformanceCase> {
        self.cases.iter()
    }

    /// The cases the adapter honoured.
    pub fn passed(&self) -> impl Iterator<Item = &RegistryConformanceCase> {
        self.cases
            .iter()
            .filter(|case| matches!(case.outcome, RegistryCaseOutcome::Passed))
    }

    /// The cases that did not run, because the adapter does not claim what they
    /// require.
    pub fn skipped(&self) -> impl Iterator<Item = &RegistryConformanceCase> {
        self.cases
            .iter()
            .filter(|case| matches!(case.outcome, RegistryCaseOutcome::Skipped(_)))
    }

    /// The cases the adapter claimed and then broke.
    pub fn failed(&self) -> impl Iterator<Item = &RegistryConformanceCase> {
        self.cases
            .iter()
            .filter(|case| matches!(case.outcome, RegistryCaseOutcome::Failed(_)))
    }

    /// Whether the adapter honoured every claim it made.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.failed().count() == 0
    }

    /// The properties no case of this suite exercises yet.
    ///
    /// An adapter may claim these, and nothing here has held it to them. Both
    /// current entries are adapter-inherent rather than contract-level: a
    /// defensive body-presence check needs a forged token the public API cannot
    /// produce, and discarding an index needs a handle on the index
    /// representation, which is precisely what the contract refuses to expose.
    /// Their proofs live in the adapters' own tests, and the honest thing for
    /// this report to say is that it did not check them.
    #[must_use]
    pub fn unexercised_properties(&self) -> Vec<RegistryProperty> {
        RegistryProperty::ALL
            .into_iter()
            .filter(|property| {
                !self
                    .cases
                    .iter()
                    .any(|case| case.requires.contains(property))
            })
            .collect()
    }
}

// clone-accepted: same three-state rendering as ConformanceReport, kept as this suite's own public type rather than a shared generic one
impl fmt::Display for RegistryConformanceReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for case in &self.cases {
            match &case.outcome {
                RegistryCaseOutcome::Passed => writeln!(f, "passed   {}", case.name)?,
                RegistryCaseOutcome::Skipped(property) => {
                    writeln!(f, "skipped  {} ({property} not claimed)", case.name)?;
                }
                RegistryCaseOutcome::Failed(failures) => {
                    writeln!(f, "FAILED   {}: {}", case.name, failures.join("; "))?;
                }
            }
        }
        let names: Vec<&str> = self
            .unexercised_properties()
            .iter()
            .map(|property| property.as_str())
            .collect();
        if names.is_empty() {
            return Ok(());
        }
        writeln!(f, "not exercised: {}", names.join(", "))
    }
}

/// One transaction under test, with its concrete type erased.
///
/// [`RecordTransaction::finalize`] consumes the transaction, which is the right
/// contract and the wrong shape for a trait object. Taking a boxed receiver
/// instead recovers object safety without weakening the public rule that a
/// finalized transaction cannot be used again.
trait ErasedTransaction {
    fn admit(&mut self, id: RecordId, body: Preserved) -> StoreResult<()>;

    fn finalize_erased(self: Box<Self>) -> StoreResult<Finalized>;
}

impl<T: RecordTransaction> ErasedTransaction for T {
    fn admit(&mut self, id: RecordId, body: Preserved) -> StoreResult<()> {
        RecordTransaction::admit(self, id, body)
    }

    fn finalize_erased(self: Box<Self>) -> StoreResult<Finalized> {
        (*self).finalize()
    }
}

/// One registry under test, with its concrete type erased.
///
/// The suite is deliberately not generic below this point. Every case then has
/// one body rather than one body per adapter, which keeps a case that some
/// adapter skips from becoming unexercised machine code.
trait ErasedRegistry: Sync {
    fn lookup(&self, id: RecordId) -> StoreResult<Option<RegisteredRecord>>;

    fn enumerate(&self, kind: Option<RecordKind>) -> StoreResult<Vec<RegisteredRecord>>;

    fn begin_erased(&self) -> StoreResult<Box<dyn ErasedTransaction + '_>>;

    fn capabilities(&self) -> RegistryCapabilities;
}

impl<R: RecordRegistry + Sync> ErasedRegistry for R {
    fn lookup(&self, id: RecordId) -> StoreResult<Option<RegisteredRecord>> {
        RecordRegistry::lookup(self, id)
    }

    fn enumerate(&self, kind: Option<RecordKind>) -> StoreResult<Vec<RegisteredRecord>> {
        RecordRegistry::enumerate(self, kind)
    }

    fn begin_erased(&self) -> StoreResult<Box<dyn ErasedTransaction + '_>> {
        Ok(Box::new(self.begin()?))
    }

    fn capabilities(&self) -> RegistryCapabilities {
        RecordRegistry::capabilities(self)
    }
}

/// A factory that opens the same durable state each time it is called.
type NewRegistry<'a> = &'a dyn Fn() -> Box<dyn ErasedRegistry>;

/// One case of the suite.
type Case = fn(NewRegistry<'_>, &dyn PreservedContent) -> StoreResult<Vec<String>>;

/// Runs every case of the suite against the registry `new_registry` builds,
/// preserving every record body through `bodies` first.
///
/// The factory must open the same durable state each time it is called, so that
/// the durability case can ask whether a finalized transaction survives being
/// closed and reopened. `bodies` must be the same preserved content the registry
/// consults, or an adapter that checks body presence will correctly refuse
/// every admission.
#[must_use]
pub fn run_record_registry_conformance<R, F>(
    new_registry: &F,
    bodies: &dyn PreservedContent,
) -> RegistryConformanceReport
where
    R: RecordRegistry + Sync + 'static,
    F: Fn() -> R,
{
    run_cases(
        &|| Box::new(new_registry()) as Box<dyn ErasedRegistry>,
        bodies,
    )
}

// clone-accepted: same claim-or-skip loop as the object-store suite, kept beside its own case table and its own two-argument case signature
fn run_cases(
    new_registry: NewRegistry<'_>,
    bodies: &dyn PreservedContent,
) -> RegistryConformanceReport {
    let cases: [(&'static str, &'static [RegistryProperty], Case); 11] = [
        (
            "an_unadmitted_identity_names_nothing",
            &[],
            unadmitted_identity_names_nothing,
        ),
        (
            "an_admission_becomes_authoritative",
            &[RegistryProperty::ReadAfterFinalization],
            admission_becomes_authoritative,
        ),
        (
            "re_admitting_one_body_converges",
            &[RegistryProperty::IdempotentAdmission],
            re_admitting_one_body_converges,
        ),
        (
            "re_pointing_an_identity_is_refused",
            &[RegistryProperty::IdentityConflictRejected],
            re_pointing_an_identity_is_refused,
        ),
        (
            "an_abandoned_transaction_is_invisible",
            &[RegistryProperty::AbandonedTransactionIsInvisible],
            abandoned_transaction_is_invisible,
        ),
        (
            "an_atomic_group_is_whole_or_absent",
            &[RegistryProperty::AtomicGroup],
            atomic_group_is_whole_or_absent,
        ),
        (
            "enumeration_reports_every_admission_once",
            &[RegistryProperty::ReadAfterFinalization],
            enumeration_reports_every_admission_once,
        ),
        (
            "enumeration_is_a_point_in_time_admitted_snapshot",
            &[RegistryProperty::ReadAfterFinalization],
            enumeration_is_a_point_in_time_admitted_snapshot,
        ),
        (
            "kind_scoped_enumeration_reports_one_family",
            &[RegistryProperty::KindScopedEnumeration],
            kind_scoped_enumeration_reports_one_family,
        ),
        (
            "finalized_admissions_survive_reopen",
            &[RegistryProperty::DurableAfterFinalization],
            finalized_admissions_survive_reopen,
        ),
        (
            "racing_transactions_all_become_authoritative",
            &[RegistryProperty::ConcurrentTransactionSafe],
            racing_transactions_all_become_authoritative,
        ),
    ];

    let capabilities = new_registry().capabilities();
    let mut ran = Vec::with_capacity(cases.len());
    for (name, requires, case) in cases {
        let unclaimed = requires
            .iter()
            .copied()
            .find(|property| !capabilities.claims(*property));
        let outcome = match unclaimed {
            Some(property) => RegistryCaseOutcome::Skipped(property),
            None => match case(new_registry, bodies) {
                Ok(failures) if failures.is_empty() => RegistryCaseOutcome::Passed,
                Ok(failures) => RegistryCaseOutcome::Failed(failures),
                Err(error) => RegistryCaseOutcome::Failed(vec![error.to_string()]),
            },
        };
        ran.push(RegistryConformanceCase {
            name,
            requires,
            outcome,
        });
    }
    RegistryConformanceReport { cases: ran }
}

/// Records `detail` when an expectation did not hold. This is the one place a
/// conformance failure is written down.
fn require(failures: &mut Vec<String>, holds: bool, detail: &str) {
    if !holds {
        failures.push(detail.to_owned());
    }
}

/// The body one case admits, distinct from every other case's.
fn body(bodies: &dyn PreservedContent, case: &str, tag: &str) -> StoreResult<Preserved> {
    bodies.preserve_body(
        BODY_DOMAIN,
        format!("giwri record-registry conformance/{case}/{tag}").as_bytes(),
    )
}

/// Admits one identity in a transaction of its own, the way most primitive
/// observations are recorded.
fn record_alone(
    registry: &dyn ErasedRegistry,
    id: RecordId,
    preserved: Preserved,
) -> StoreResult<Finalized> {
    let mut transaction = registry.begin_erased()?;
    transaction.admit(id, preserved)?;
    transaction.finalize_erased()
}

fn unadmitted_identity_names_nothing(
    new_registry: NewRegistry<'_>,
    _bodies: &dyn PreservedContent,
) -> StoreResult<Vec<String>> {
    let registry = new_registry();
    let never = RecordId::generate(RecordKind::Waking);
    let mut failures = Vec::new();

    require(
        &mut failures,
        registry.lookup(never)?.is_none(),
        "an identity nothing admitted must name nothing",
    );
    Ok(failures)
}

fn admission_becomes_authoritative(
    new_registry: NewRegistry<'_>,
    bodies: &dyn PreservedContent,
) -> StoreResult<Vec<String>> {
    let registry = new_registry();
    let id = RecordId::generate(RecordKind::Grimoire);
    let preserved = body(bodies, "an_admission_becomes_authoritative", "a")?;
    let mut failures = Vec::new();

    let finalized = record_alone(registry.as_ref(), id, preserved)?;
    require(
        &mut failures,
        finalized.admitted() == [RegisteredRecord::new(id, preserved.digest())],
        &format!("finalization must name what it admitted, named {finalized}"),
    );
    let found = registry.lookup(id)?;
    require(
        &mut failures,
        found == Some(RegisteredRecord::new(id, preserved.digest())),
        &format!("a finalized admission must be visible to the next lookup, found {found:?}"),
    );
    Ok(failures)
}

fn re_admitting_one_body_converges(
    new_registry: NewRegistry<'_>,
    bodies: &dyn PreservedContent,
) -> StoreResult<Vec<String>> {
    let registry = new_registry();
    let id = RecordId::generate(RecordKind::RitualRevision);
    let preserved = body(bodies, "re_admitting_one_body_converges", "a")?;
    let mut failures = Vec::new();

    record_alone(registry.as_ref(), id, preserved)?;
    let again = record_alone(registry.as_ref(), id, preserved);
    require(
        &mut failures,
        again.is_ok(),
        &format!("re-admitting one identity to one body must converge, got {again:?}"),
    );
    require(
        &mut failures,
        registry.lookup(id)?.map(|record| record.digest()) == Some(preserved.digest()),
        "convergence must leave the admission untouched",
    );
    let admissions = registry
        .enumerate(None)?
        .into_iter()
        .filter(|record| record.id() == id)
        .count();
    require(
        &mut failures,
        admissions == 1,
        &format!("convergence must not duplicate the admission, found {admissions}"),
    );
    Ok(failures)
}

fn re_pointing_an_identity_is_refused(
    new_registry: NewRegistry<'_>,
    bodies: &dyn PreservedContent,
) -> StoreResult<Vec<String>> {
    let registry = new_registry();
    let id = RecordId::generate(RecordKind::TetherResolution);
    let admitted = body(bodies, "re_pointing_an_identity_is_refused", "admitted")?;
    let other = body(bodies, "re_pointing_an_identity_is_refused", "other")?;
    let mut failures = Vec::new();

    record_alone(registry.as_ref(), id, admitted)?;
    let refused = record_alone(registry.as_ref(), id, other);
    require(
        &mut failures,
        matches!(
            refused.as_ref().map_err(StoreError::kind),
            Err(StoreErrorKind::RecordIdentityConflict)
        ),
        &format!("a second record body must be refused as a conflict, got {refused:?}"),
    );
    require(
        &mut failures,
        registry.lookup(id)?.map(|record| record.digest()) == Some(admitted.digest()),
        "a refused admission must leave the authoritative association untouched",
    );
    Ok(failures)
}

fn abandoned_transaction_is_invisible(
    new_registry: NewRegistry<'_>,
    bodies: &dyn PreservedContent,
) -> StoreResult<Vec<String>> {
    let registry = new_registry();
    let id = RecordId::generate(RecordKind::Activation);
    let preserved = body(bodies, "an_abandoned_transaction_is_invisible", "a")?;
    let mut failures = Vec::new();

    {
        let mut transaction = registry.begin_erased()?;
        transaction.admit(id, preserved)?;
    }

    require(
        &mut failures,
        registry.lookup(id)?.is_none(),
        "an abandoned transaction must admit nothing",
    );

    // The identity must still be usable afterwards: an abandoned transaction
    // that poisoned its identities would be leaving partial state behind under
    // another name.
    record_alone(registry.as_ref(), id, preserved)?;
    require(
        &mut failures,
        registry.lookup(id)?.is_some(),
        "an abandoned transaction must not poison the identities it staged",
    );
    Ok(failures)
}

fn atomic_group_is_whole_or_absent(
    new_registry: NewRegistry<'_>,
    bodies: &dyn PreservedContent,
) -> StoreResult<Vec<String>> {
    let registry = new_registry();
    let grimoire = RecordId::generate(RecordKind::Grimoire);
    let revision = RecordId::generate(RecordKind::RitualRevision);
    let grimoire_body = body(bodies, "an_atomic_group_is_whole_or_absent", "grimoire")?;
    let revision_body = body(bodies, "an_atomic_group_is_whole_or_absent", "revision")?;
    let mut failures = Vec::new();

    // A group that is given up on leaves neither half behind.
    {
        let mut abandoned = registry.begin_erased()?;
        abandoned.admit(grimoire, grimoire_body)?;
        abandoned.admit(revision, revision_body)?;
    }
    require(
        &mut failures,
        registry.lookup(grimoire)?.is_none() && registry.lookup(revision)?.is_none(),
        "an abandoned group must leave neither of its admissions visible",
    );

    let mut transaction = registry.begin_erased()?;
    transaction.admit(grimoire, grimoire_body)?;
    transaction.admit(revision, revision_body)?;
    let finalized = transaction.finalize_erased()?;

    require(
        &mut failures,
        finalized.len() == 2,
        &format!("the group must finalize as one, finalized {finalized}"),
    );
    let visible = [
        registry.lookup(grimoire)?.is_some(),
        registry.lookup(revision)?.is_some(),
    ];
    require(
        &mut failures,
        visible == [true, true],
        &format!("a finalized group must be wholly visible, found {visible:?}"),
    );
    Ok(failures)
}

fn enumeration_reports_every_admission_once(
    new_registry: NewRegistry<'_>,
    bodies: &dyn PreservedContent,
) -> StoreResult<Vec<String>> {
    let registry = new_registry();
    let mut expected = Vec::new();
    let mut failures = Vec::new();

    for tag in ["a", "b", "c"] {
        let id = RecordId::generate(RecordKind::Capture);
        let preserved = body(bodies, "enumeration_reports_every_admission_once", tag)?;
        record_alone(registry.as_ref(), id, preserved)?;
        expected.push(RegisteredRecord::new(id, preserved.digest()));
    }

    let enumerated = registry.enumerate(None)?;
    require(
        &mut failures,
        !enumerated.is_empty(),
        "enumeration must report the admissions this case just made, or the absence \
         assertion below would hold for the wrong reason",
    );
    let never = RecordId::generate(RecordKind::Capture);
    require(
        &mut failures,
        !enumerated.iter().any(|record| record.id() == never),
        "an identity nothing admitted must not appear in a non-empty enumeration",
    );
    for record in &expected {
        let seen = enumerated.iter().filter(|found| *found == record).count();
        require(
            &mut failures,
            seen == 1,
            &format!("{record} must appear exactly once in enumeration, appeared {seen} times"),
        );
    }
    let mut keys: Vec<String> = enumerated.iter().map(RegisteredRecord::key).collect();
    let ordered = keys.clone();
    keys.sort();
    require(
        &mut failures,
        keys == ordered,
        "enumeration must report admissions in record-identity order",
    );
    keys.dedup();
    require(
        &mut failures,
        keys.len() == enumerated.len(),
        "enumeration must never report one identity twice",
    );
    Ok(failures)
}

fn enumeration_is_a_point_in_time_admitted_snapshot(
    new_registry: NewRegistry<'_>,
    bodies: &dyn PreservedContent,
) -> StoreResult<Vec<String>> {
    let registry = new_registry();
    let admitted = RecordId::generate(RecordKind::Activation);
    let staged = RecordId::generate(RecordKind::Waking);
    let admitted_body = body(
        bodies,
        "enumeration_is_a_point_in_time_admitted_snapshot",
        "admitted",
    )?;
    let staged_body = body(
        bodies,
        "enumeration_is_a_point_in_time_admitted_snapshot",
        "staged",
    )?;
    let mut failures = Vec::new();

    record_alone(registry.as_ref(), admitted, admitted_body)?;
    let before = registry.enumerate(None)?;
    let count = |records: &[RegisteredRecord], id| {
        records.iter().filter(|record| record.id() == id).count()
    };
    require(
        &mut failures,
        count(&before, admitted) == 1,
        "an admission finalized before enumeration must appear exactly once in its snapshot",
    );

    let mut transaction = registry.begin_erased()?;
    transaction.admit(staged, staged_body)?;
    let during = registry.enumerate(None)?;
    require(
        &mut failures,
        count(&during, admitted) == 1 && count(&during, staged) == 0,
        "enumeration must include admitted records and exclude a still-staged admission",
    );

    transaction.finalize_erased()?;
    let after = registry.enumerate(None)?;
    require(
        &mut failures,
        count(&after, admitted) == 1 && count(&after, staged) == 1,
        "a later enumeration must include the newly admitted record exactly once",
    );
    require(
        &mut failures,
        count(&before, staged) == 0 && count(&during, staged) == 0,
        "finalizing later must not change an already returned enumeration snapshot",
    );
    Ok(failures)
}

fn kind_scoped_enumeration_reports_one_family(
    new_registry: NewRegistry<'_>,
    bodies: &dyn PreservedContent,
) -> StoreResult<Vec<String>> {
    let registry = new_registry();
    let waking = RecordId::generate(RecordKind::Waking);
    let result = RecordId::generate(RecordKind::WakingResult);
    let disposition = RecordId::generate(RecordKind::TerminalDisposition);
    let mut failures = Vec::new();

    for (id, tag) in [
        (waking, "waking"),
        (result, "result"),
        (disposition, "disposition"),
    ] {
        let preserved = body(bodies, "kind_scoped_enumeration_reports_one_family", tag)?;
        record_alone(registry.as_ref(), id, preserved)?;
    }

    let wakings = registry.enumerate(Some(RecordKind::Waking))?;
    require(
        &mut failures,
        wakings.iter().any(|record| record.id() == waking),
        "kind-scoped enumeration must report the family's own admissions",
    );
    require(
        &mut failures,
        wakings
            .iter()
            .all(|record| record.kind() == RecordKind::Waking),
        "kind-scoped enumeration must report nothing from another family",
    );
    require(
        &mut failures,
        registry
            .enumerate(Some(RecordKind::WakingResult))?
            .iter()
            .any(|record| record.id() == result),
        "each family must be discoverable on its own",
    );
    let dispositions = registry.enumerate(Some(RecordKind::TerminalDisposition))?;
    require(
        &mut failures,
        dispositions.iter().any(|record| record.id() == disposition),
        "a third family must be discoverable without disturbing the other two",
    );
    require(
        &mut failures,
        dispositions
            .iter()
            .all(|record| record.kind() == RecordKind::TerminalDisposition),
        "each family's scope must exclude every other family's admissions",
    );
    Ok(failures)
}

fn finalized_admissions_survive_reopen(
    new_registry: NewRegistry<'_>,
    bodies: &dyn PreservedContent,
) -> StoreResult<Vec<String>> {
    let grimoire = RecordId::generate(RecordKind::Grimoire);
    let revision = RecordId::generate(RecordKind::RitualRevision);
    let grimoire_body = body(bodies, "finalized_admissions_survive_reopen", "grimoire")?;
    let revision_body = body(bodies, "finalized_admissions_survive_reopen", "revision")?;
    let mut failures = Vec::new();

    {
        let registry = new_registry();
        let mut transaction = registry.begin_erased()?;
        transaction.admit(grimoire, grimoire_body)?;
        transaction.admit(revision, revision_body)?;
        transaction.finalize_erased()?;
    }

    let reopened = new_registry();
    let recovered = [reopened.lookup(grimoire)?, reopened.lookup(revision)?];
    require(
        &mut failures,
        recovered
            == [
                Some(RegisteredRecord::new(grimoire, grimoire_body.digest())),
                Some(RegisteredRecord::new(revision, revision_body.digest())),
            ],
        &format!(
            "a finalized group must survive the registry that finalized it, recovered {recovered:?}"
        ),
    );
    require(
        &mut failures,
        reopened
            .enumerate(Some(RecordKind::Grimoire))?
            .iter()
            .any(|record| record.id() == grimoire),
        "kind-scoped discovery must survive recovery too",
    );
    Ok(failures)
}

// clone-accepted: same spawn/join/died tally as the object-store racing case; the closure each writer runs (a whole transaction) is the case, and it stays in line
fn racing_transactions_all_become_authoritative(
    new_registry: NewRegistry<'_>,
    bodies: &dyn PreservedContent,
) -> StoreResult<Vec<String>> {
    let registry = new_registry();
    let mut admissions = Vec::with_capacity(RACING_TRANSACTIONS);
    for index in 0..RACING_TRANSACTIONS {
        let preserved = body(bodies, "racing_transactions", &index.to_string())?;
        admissions.push((RecordId::generate(RecordKind::Waking), preserved));
    }
    let mut failures = Vec::new();

    let mut outcomes = Vec::with_capacity(RACING_TRANSACTIONS);
    let mut died = 0_usize;
    std::thread::scope(|scope| {
        let registry = registry.as_ref();
        let mut writers = Vec::with_capacity(RACING_TRANSACTIONS);
        for (id, preserved) in &admissions {
            writers.push(scope.spawn(move || record_alone(registry, *id, *preserved)));
        }
        for writer in writers {
            match writer.join() {
                Ok(outcome) => outcomes.push(outcome),
                Err(_) => died += 1,
            }
        }
    });

    require(
        &mut failures,
        died == 0,
        &format!("{died} racing transactions panicked"),
    );
    let finalized = outcomes.iter().filter(|outcome| outcome.is_ok()).count();
    require(
        &mut failures,
        finalized == RACING_TRANSACTIONS,
        &format!("every independent transaction must finalize, {finalized} did: {outcomes:?}"),
    );
    let mut authoritative = 0_usize;
    for (id, preserved) in &admissions {
        if registry.lookup(*id)? == Some(RegisteredRecord::new(*id, preserved.digest())) {
            authoritative += 1;
        }
    }
    require(
        &mut failures,
        authoritative == RACING_TRANSACTIONS,
        &format!(
            "every racing transaction's admission must be authoritative afterwards, {authoritative} were"
        ),
    );
    Ok(failures)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assumed_durable::AssumedDurable;
    use crate::content::ContentStore;
    use crate::memory_objects::MemoryObjectStore;
    use crate::memory_registry::MemoryRecordRegistry;
    use giwri_domain::ContentDigest;

    fn bodies() -> ContentStore<AssumedDurable<MemoryObjectStore>> {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    /// A preserved-content adapter that refuses exactly one fixture body.
    ///
    /// The conformance runner must report a case whose setup cannot preserve
    /// its inputs as failed, rather than allowing the setup error to escape or
    /// silently treating the case as passed. All unrelated fixture bodies go
    /// through the ordinary content store so the suite reaches the selected
    /// case.
    struct RefusingOneBody<'content> {
        content: &'content dyn PreservedContent,
        refused: Vec<u8>,
    }

    impl PreservedContent for RefusingOneBody<'_> {
        fn preserve_body(&self, domain: DigestDomain, bytes: &[u8]) -> StoreResult<Preserved> {
            if bytes == self.refused {
                return Err(StoreError::new(
                    "selected conformance body",
                    StoreErrorKind::UnwritableObjectStore("injected refusal".to_owned()),
                ));
            }
            self.content.preserve_body(domain, bytes)
        }

        fn holds_body(&self, digest: &ContentDigest) -> StoreResult<bool> {
            self.content.holds_body(digest)
        }
    }

    /// One operation a deliberately broken registry refuses.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Operation {
        Begin,
        Admit,
        Finalize,
        Lookup,
        Enumerate,
    }

    /// A registry that claims what it likes and then misbehaves on purpose.
    ///
    /// It exists to prove that the suite bites. A suite that has only ever been
    /// observed green is weak evidence that it can detect a broken backend, so
    /// the ways an admission layer can betray a claim it made — admitting
    /// nothing, refusing one operation, dying inside a transaction — are
    /// represented here and run through the same cases a real adapter faces.
    struct BrokenRecordRegistry {
        claims: RegistryCapabilities,
        refuses: Option<Operation>,
        dies: bool,
    }

    impl BrokenRecordRegistry {
        /// Claims everything, admits nothing, and answers every question as
        /// though nothing had ever been recorded.
        fn dishonest() -> Self {
            Self {
                claims: RegistryCapabilities::claiming(&RegistryProperty::ALL),
                refuses: None,
                dies: false,
            }
        }

        /// Claims everything and refuses exactly one operation.
        fn refusing(operation: Operation) -> Self {
            Self {
                refuses: Some(operation),
                ..Self::dishonest()
            }
        }

        /// Claims concurrency safety and kills every writer.
        fn dying() -> Self {
            Self {
                claims: RegistryCapabilities::claiming(&[
                    RegistryProperty::ConcurrentTransactionSafe,
                ]),
                refuses: None,
                dies: true,
            }
        }

        /// Claims durability alone, and forgets everything it finalized.
        fn forgetful() -> Self {
            Self {
                claims: RegistryCapabilities::claiming(&[
                    RegistryProperty::DurableAfterFinalization,
                ]),
                refuses: None,
                dies: false,
            }
        }

        fn refuse(&self, operation: Operation) -> StoreResult<()> {
            if self.refuses == Some(operation) {
                return Err(StoreError::new(
                    "everywhere",
                    StoreErrorKind::UnreadableRecordRegistry("refused".to_owned()),
                ));
            }
            Ok(())
        }
    }

    struct BrokenTransaction<'registry> {
        registry: &'registry BrokenRecordRegistry,
    }

    impl RecordTransaction for BrokenTransaction<'_> {
        fn admit(&mut self, _id: RecordId, _body: Preserved) -> StoreResult<()> {
            assert!(!self.registry.dies, "a writer died inside a transaction");
            self.registry.refuse(Operation::Admit)
        }

        fn finalize(self) -> StoreResult<Finalized> {
            self.registry.refuse(Operation::Finalize)?;
            Ok(Finalized::of(Vec::new()))
        }
    }

    impl RecordRegistry for BrokenRecordRegistry {
        type Transaction<'registry> = BrokenTransaction<'registry>;

        fn lookup(&self, _id: RecordId) -> StoreResult<Option<RegisteredRecord>> {
            self.refuse(Operation::Lookup)?;
            Ok(None)
        }

        fn enumerate(&self, _kind: Option<RecordKind>) -> StoreResult<Vec<RegisteredRecord>> {
            self.refuse(Operation::Enumerate)?;
            Ok(Vec::new())
        }

        fn begin(&self) -> StoreResult<Self::Transaction<'_>> {
            self.refuse(Operation::Begin)?;
            Ok(BrokenTransaction { registry: self })
        }

        fn capabilities(&self) -> RegistryCapabilities {
            self.claims
        }
    }

    #[test]
    fn a_sound_adapter_passes_the_cases_it_claims_and_skips_the_rest() {
        let report = run_record_registry_conformance(&MemoryRecordRegistry::new, &bodies());

        assert!(report.is_clean());
        assert_eq!(report.failed().count(), 0);
        assert_eq!(report.cases().count(), 11);
        assert_eq!(report.passed().count(), 10);

        let skipped: Vec<&RegistryConformanceCase> = report.skipped().collect();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].name(), "finalized_admissions_survive_reopen");
        assert_eq!(
            skipped[0].outcome(),
            &RegistryCaseOutcome::Skipped(RegistryProperty::DurableAfterFinalization)
        );
        assert_eq!(
            skipped[0].requires(),
            &[RegistryProperty::DurableAfterFinalization]
        );
    }

    #[test]
    fn a_preserve_refusal_fails_the_point_in_time_case_during_setup() {
        const CASE: &str = "enumeration_is_a_point_in_time_admitted_snapshot";

        for tag in ["admitted", "staged"] {
            let content = bodies();
            let refusing = RefusingOneBody {
                content: &content,
                refused: format!("giwri record-registry conformance/{CASE}/{tag}").into_bytes(),
            };
            let unrelated = refusing
                .preserve_body(DigestDomain::FileContent, b"unrelated conformance body")
                .expect("the fault adapter preserves unrelated content");
            assert!(
                refusing.holds_body(&unrelated.digest()).unwrap(),
                "the selected refusal does not hide unrelated preserved content"
            );
            let report = run_record_registry_conformance(&MemoryRecordRegistry::new, &refusing);
            let case = report
                .cases()
                .find(|case| case.name() == CASE)
                .expect("the selected conformance case is reported");

            assert!(
                matches!(case.outcome(), RegistryCaseOutcome::Failed(failures)
                    if failures.len() == 1
                        && failures[0].contains("selected conformance body")
                        && failures[0].contains("injected refusal")),
                "refusing the {tag} fixture body must become a failed case, not escape: {report}"
            );
        }
    }

    #[test]
    fn the_report_says_which_properties_no_case_exercises() {
        let report = run_record_registry_conformance(&MemoryRecordRegistry::new, &bodies());

        assert_eq!(
            report.unexercised_properties(),
            vec![
                RegistryProperty::PreserveBeforeRecord,
                RegistryProperty::RebuildableIndexes,
            ],
            "a claim no case checks must be visible as an unchecked claim"
        );

        let rendered = report.to_string();
        assert!(rendered.contains("passed   an_admission_becomes_authoritative"));
        assert!(rendered.contains(
            "skipped  finalized_admissions_survive_reopen (durable_after_finalization not claimed)"
        ));
        assert!(rendered.contains("not exercised: preserve_before_record, rebuildable_indexes"));
    }

    #[test]
    fn a_suite_that_leaves_nothing_unexercised_says_nothing_about_it() {
        let complete = RegistryConformanceReport {
            cases: vec![RegistryConformanceCase {
                name: "everything_at_once",
                requires: &RegistryProperty::ALL,
                outcome: RegistryCaseOutcome::Passed,
            }],
        };

        assert_eq!(complete.unexercised_properties(), Vec::new());
        assert_eq!(complete.to_string(), "passed   everything_at_once\n");
    }

    #[test]
    fn an_adapter_that_claims_what_it_does_not_do_fails_every_case_it_broke() {
        let report = run_record_registry_conformance(&BrokenRecordRegistry::dishonest, &bodies());

        assert!(!report.is_clean(), "the suite must detect a broken backend");
        assert_eq!(report.skipped().count(), 0, "it claimed everything");
        let broken: Vec<&'static str> =
            report.failed().map(RegistryConformanceCase::name).collect();
        assert_eq!(
            broken,
            vec![
                "an_admission_becomes_authoritative",
                "re_admitting_one_body_converges",
                "re_pointing_an_identity_is_refused",
                "an_abandoned_transaction_is_invisible",
                "an_atomic_group_is_whole_or_absent",
                "enumeration_reports_every_admission_once",
                "enumeration_is_a_point_in_time_admitted_snapshot",
                "kind_scoped_enumeration_reports_one_family",
                "finalized_admissions_survive_reopen",
                "racing_transactions_all_become_authoritative",
            ],
            "only the unadmitted-identity case is satisfied by a registry that admits nothing"
        );

        let rendered = report.to_string();
        assert!(rendered.contains("FAILED   an_admission_becomes_authoritative"));
        assert!(rendered.contains("must be visible to the next lookup"));
    }

    #[test]
    fn an_adapter_that_refuses_an_operation_fails_rather_than_passes_quietly() {
        for operation in [
            Operation::Begin,
            Operation::Admit,
            Operation::Finalize,
            Operation::Lookup,
            Operation::Enumerate,
        ] {
            let report = run_record_registry_conformance(
                &|| BrokenRecordRegistry::refusing(operation),
                &bodies(),
            );

            assert!(
                !report.is_clean(),
                "a registry that refuses {operation:?} conforms to nothing: {report}"
            );
            assert!(
                report.to_string().contains("everywhere: could not read"),
                "the refusal must reach the report for {operation:?}"
            );
        }
    }

    #[test]
    fn a_dead_writer_is_reported_rather_than_counted_as_a_success() {
        let report = run_record_registry_conformance(&BrokenRecordRegistry::dying, &bodies());
        let raced: Vec<&RegistryConformanceCase> = report
            .cases()
            .filter(|case| case.name() == "racing_transactions_all_become_authoritative")
            .collect();

        assert_eq!(raced.len(), 1);
        assert_eq!(
            raced[0].outcome(),
            &RegistryCaseOutcome::Failed(vec![
                "8 racing transactions panicked".to_owned(),
                "every independent transaction must finalize, 0 did: []".to_owned(),
                "every racing transaction's admission must be authoritative afterwards, 0 were"
                    .to_owned(),
            ]),
            "every dead writer must be counted rather than passed over"
        );
        assert_eq!(
            report.skipped().count(),
            9,
            "a registry that claims one property runs one case beyond the free one"
        );
    }

    #[test]
    fn an_adapter_that_forgets_what_it_finalized_fails_the_durability_case() {
        let report = run_record_registry_conformance(&BrokenRecordRegistry::forgetful, &bodies());
        let durability: Vec<&RegistryConformanceCase> = report
            .cases()
            .filter(|case| case.name() == "finalized_admissions_survive_reopen")
            .collect();

        assert!(
            matches!(durability[0].outcome(), RegistryCaseOutcome::Failed(failures)
                if failures[0].contains("must survive the registry that finalized it")),
            "claiming durability and forgetting is a hard failure, not a skip: {report}"
        );
        assert_eq!(
            report.skipped().count(),
            9,
            "every case whose property it declined is skipped, not silently passed"
        );
        assert_eq!(
            report.passed().count(),
            1,
            "only the case that requires nothing of it can pass"
        );
    }
}
