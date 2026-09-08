//! The shared conformance suite every physical object adapter must survive.
//!
//! The storage architecture only stays replaceable if alternative backends are
//! directly comparable, and they are only comparable if they are held to one
//! set of cases rather than to whatever each adapter's own tests thought to
//! check. This module is that one set.
//!
//! An adapter declares [`ObjectStoreCapabilities`](crate::ObjectStoreCapabilities),
//! and the suite reads the declaration:
//!
//! - a case whose required property the adapter claims **must pass**. Claiming
//!   a property and failing its case is a hard failure, not a caveat;
//! - a case whose required property the adapter does not claim is **skipped**,
//!   and the report says which property caused the skip;
//! - a property that no case exercises yet is reported as **not exercised**,
//!   because a passing report that quietly proves less than it appears to is
//!   worse than an honest gap. A successful check, a skipped check, and a check
//!   that never ran are three different states and the report distinguishes all
//!   three.
//!
//! The suite takes a factory rather than a store so it can open the same
//! backing storage twice, which is the only way to ask an adapter whether an
//! acknowledged write actually survived being closed. Every case names its
//! objects by preserving distinct payloads through the ordinary content
//! identity function, so cases sharing one backing store cannot collide, and so
//! the suite exercises the same identities the engine really uses.

use crate::content::physical_identity;
use crate::object_store::{ObjectStat, ObjectStoreProperty, PhysicalObjectStore, PutOutcome};
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{ContentDigest, DigestDomain, StorageObjectId};
use std::fmt;

/// How many writers race for one identity in the concurrency case.
const RACING_WRITERS: usize = 8;

/// What one conformance case did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaseOutcome {
    /// The adapter claimed what the case requires and honoured it.
    Passed,
    /// The adapter does not claim this property, so the case did not run.
    Skipped(ObjectStoreProperty),
    /// The adapter claimed what the case requires and did not honour it.
    Failed(Vec<String>),
}

/// One case of the suite, and what the adapter did with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceCase {
    name: &'static str,
    requires: &'static [ObjectStoreProperty],
    outcome: CaseOutcome,
}

impl ConformanceCase {
    /// The stable name of this case.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The properties an adapter must claim for this case to run.
    #[must_use]
    pub const fn requires(&self) -> &'static [ObjectStoreProperty] {
        self.requires
    }

    /// What the adapter did with this case.
    #[must_use]
    pub const fn outcome(&self) -> &CaseOutcome {
        &self.outcome
    }
}

/// What one adapter did with the whole suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceReport {
    cases: Vec<ConformanceCase>,
}

impl ConformanceReport {
    /// Every case, in the order the suite ran them.
    pub fn cases(&self) -> impl Iterator<Item = &ConformanceCase> {
        self.cases.iter()
    }

    /// The cases the adapter honoured.
    pub fn passed(&self) -> impl Iterator<Item = &ConformanceCase> {
        self.cases
            .iter()
            .filter(|case| matches!(case.outcome, CaseOutcome::Passed))
    }

    /// The cases that did not run, because the adapter does not claim what they
    /// require.
    pub fn skipped(&self) -> impl Iterator<Item = &ConformanceCase> {
        self.cases
            .iter()
            .filter(|case| matches!(case.outcome, CaseOutcome::Skipped(_)))
    }

    /// The cases the adapter claimed and then broke.
    pub fn failed(&self) -> impl Iterator<Item = &ConformanceCase> {
        self.cases
            .iter()
            .filter(|case| matches!(case.outcome, CaseOutcome::Failed(_)))
    }

    /// Whether the adapter honoured every claim it made.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.failed().count() == 0
    }

    /// The properties no case of this suite exercises yet.
    ///
    /// An adapter may claim these, and nothing here has held it to them.
    #[must_use]
    pub fn unexercised_properties(&self) -> Vec<ObjectStoreProperty> {
        ObjectStoreProperty::ALL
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

// clone-accepted: the three-state rendering (passed, skipped with its property, FAILED with its failures, then not-exercised) is the report contract each harness promises; a report type generic over the property enum would merge two public report types for a parameter that tells a reader of either report nothing
impl fmt::Display for ConformanceReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for case in &self.cases {
            match &case.outcome {
                CaseOutcome::Passed => writeln!(f, "passed   {}", case.name)?,
                CaseOutcome::Skipped(property) => {
                    writeln!(f, "skipped  {} ({property} not claimed)", case.name)?;
                }
                CaseOutcome::Failed(failures) => {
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

/// One adapter under test, with its concrete type erased.
///
/// The suite is deliberately not generic below this point. Every case then has
/// one body rather than one body per adapter, which keeps a case that some
/// adapter skips from becoming unexercised machine code.
type Adapter = Box<dyn PhysicalObjectStore + Sync>;

/// A factory that opens the same backing storage each time it is called.
type NewAdapter<'a> = &'a dyn Fn() -> Adapter;

/// One case of the suite.
type Case = fn(NewAdapter<'_>) -> StoreResult<Vec<String>>;

/// Runs every case of the suite against the adapter `new_store` builds.
///
/// The factory must open the same backing storage each time it is called, so
/// that the durability case can ask whether acknowledged bytes survive being
/// closed and reopened.
#[must_use]
pub fn run_object_store_conformance<P, F>(new_store: &F) -> ConformanceReport
where
    P: PhysicalObjectStore + Sync + 'static,
    F: Fn() -> P,
{
    run_cases(&|| Box::new(new_store()) as Adapter)
}

// clone-accepted: the claim-or-skip loop is the capability contract stated where the cases are listed; a generic runner would take the case signature (case(new_store) here, case(new_registry, bodies) in the registry suite) as a type parameter and hide which factory each suite feeds its cases
fn run_cases(new_store: NewAdapter<'_>) -> ConformanceReport {
    let cases: [(&'static str, &'static [ObjectStoreProperty], Case); 7] = [
        (
            "identity_round_trip",
            &[ObjectStoreProperty::ReadAfterWrite],
            identity_round_trip,
        ),
        (
            "an_absent_identity_names_nothing",
            &[],
            absent_identity_names_nothing,
        ),
        (
            "identical_bytes_converge",
            &[ObjectStoreProperty::NoOverwrite],
            identical_bytes_converge,
        ),
        (
            "different_bytes_are_refused",
            &[ObjectStoreProperty::NoOverwrite],
            different_bytes_are_refused,
        ),
        (
            "racing_identical_writers_converge",
            &[
                ObjectStoreProperty::AtomicCreateIfAbsent,
                ObjectStoreProperty::ConcurrentWriterSafe,
            ],
            racing_identical_writers_converge,
        ),
        (
            "acknowledged_bytes_survive_reopen",
            &[ObjectStoreProperty::DurableAfterAck],
            acknowledged_bytes_survive_reopen,
        ),
        (
            "removal_reports_what_it_removed",
            &[ObjectStoreProperty::SupportsRemove],
            removal_reports_what_it_removed,
        ),
    ];

    let capabilities = new_store().capabilities();
    let mut ran = Vec::with_capacity(cases.len());
    for (name, requires, case) in cases {
        let unclaimed = requires
            .iter()
            .copied()
            .find(|property| !capabilities.claims(*property));
        let outcome = match unclaimed {
            Some(property) => CaseOutcome::Skipped(property),
            None => match case(new_store) {
                Ok(failures) if failures.is_empty() => CaseOutcome::Passed,
                Ok(failures) => CaseOutcome::Failed(failures),
                Err(error) => CaseOutcome::Failed(vec![error.to_string()]),
            },
        };
        ran.push(ConformanceCase {
            name,
            requires,
            outcome,
        });
    }
    ConformanceReport { cases: ran }
}

/// Records `detail` when an expectation did not hold. This is the one place a
/// conformance failure is written down.
fn require(failures: &mut Vec<String>, holds: bool, detail: &str) {
    if !holds {
        failures.push(detail.to_owned());
    }
}

/// The payload one case stores, distinct from every other case's.
fn payload(case: &str, tag: &str) -> Vec<u8> {
    format!("giwri object-store conformance/{case}/{tag}").into_bytes()
}

/// The identity these bytes would be preserved under, so cases exercise the
/// same names the engine does.
fn identity_of(bytes: &[u8]) -> StorageObjectId {
    physical_identity(&ContentDigest::compute(DigestDomain::FileContent, bytes))
}

fn size_of(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

fn identity_round_trip(new_store: NewAdapter<'_>) -> StoreResult<Vec<String>> {
    let store = new_store();
    let bytes = payload("identity_round_trip", "a");
    let id = identity_of(&bytes);
    let mut failures = Vec::new();

    let outcome = store.put_if_absent(&id, &bytes)?;
    require(
        &mut failures,
        outcome == PutOutcome::Stored,
        &format!("an unused identity must report Stored, reported {outcome:?}"),
    );
    let read = store.get(&id)?;
    require(
        &mut failures,
        read.as_deref() == Some(bytes.as_slice()),
        "the bytes an identity names must read back exactly",
    );
    require(
        &mut failures,
        store.contains(&id)?,
        "a stored object must report itself present",
    );
    let stat = store.stat(&id)?;
    require(
        &mut failures,
        stat == Some(ObjectStat::of_size(size_of(&bytes))),
        &format!("a stored object must report its size, reported {stat:?}"),
    );
    Ok(failures)
}

fn absent_identity_names_nothing(new_store: NewAdapter<'_>) -> StoreResult<Vec<String>> {
    let store = new_store();
    let id = identity_of(&payload("an_absent_identity_names_nothing", "never stored"));
    let mut failures = Vec::new();

    require(
        &mut failures,
        store.get(&id)?.is_none(),
        "an identity nothing was stored under must read as nothing",
    );
    require(
        &mut failures,
        !store.contains(&id)?,
        "an identity nothing was stored under must not report itself present",
    );
    require(
        &mut failures,
        store.stat(&id)?.is_none(),
        "an identity nothing was stored under has nothing to report",
    );
    Ok(failures)
}

fn identical_bytes_converge(new_store: NewAdapter<'_>) -> StoreResult<Vec<String>> {
    let store = new_store();
    let bytes = payload("identical_bytes_converge", "a");
    let id = identity_of(&bytes);
    let mut failures = Vec::new();

    store.put_if_absent(&id, &bytes)?;
    let again = store.put_if_absent(&id, &bytes)?;
    require(
        &mut failures,
        again == PutOutcome::AlreadyPresent,
        &format!("identical bytes must converge, reported {again:?}"),
    );
    require(
        &mut failures,
        store.get(&id)?.as_deref() == Some(bytes.as_slice()),
        "convergence must leave the installed object untouched",
    );
    Ok(failures)
}

fn different_bytes_are_refused(new_store: NewAdapter<'_>) -> StoreResult<Vec<String>> {
    let store = new_store();
    let bytes = payload("different_bytes_are_refused", "installed");
    let other = payload("different_bytes_are_refused", "intruder");
    let id = identity_of(&bytes);
    let mut failures = Vec::new();

    store.put_if_absent(&id, &bytes)?;
    let refused = store.put_if_absent(&id, &other);
    require(
        &mut failures,
        matches!(
            refused.as_ref().map_err(StoreError::kind),
            Err(StoreErrorKind::ObjectIdentityConflict)
        ),
        &format!("different bytes must be refused as a conflict, got {refused:?}"),
    );
    require(
        &mut failures,
        store.get(&id)?.as_deref() == Some(bytes.as_slice()),
        "a refused write must leave the installed object untouched",
    );
    Ok(failures)
}

// clone-accepted: the spawn/join/died tally is the racing-writer shape; a helper would take the per-writer closure as a parameter and hide that racing put_if_absent is the whole case
fn racing_identical_writers_converge(new_store: NewAdapter<'_>) -> StoreResult<Vec<String>> {
    let store = new_store();
    let bytes = payload("racing_identical_writers_converge", "a");
    let id = identity_of(&bytes);
    let mut failures = Vec::new();

    let mut outcomes = Vec::with_capacity(RACING_WRITERS);
    let mut died = 0_usize;
    std::thread::scope(|scope| {
        let mut writers = Vec::with_capacity(RACING_WRITERS);
        for _ in 0..RACING_WRITERS {
            writers.push(scope.spawn(|| store.put_if_absent(&id, &bytes)));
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
        &format!("{died} racing writers panicked"),
    );
    let stored = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, Ok(PutOutcome::Stored)))
        .count();
    let converged = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, Ok(PutOutcome::AlreadyPresent)))
        .count();
    require(
        &mut failures,
        stored == 1,
        &format!("exactly one racing writer may install the object, {stored} did"),
    );
    require(
        &mut failures,
        stored + converged == outcomes.len(),
        &format!("racing identical writers must all succeed, got {outcomes:?}"),
    );
    require(
        &mut failures,
        store.get(&id)?.as_deref() == Some(bytes.as_slice()),
        "the raced identity must name the bytes every writer submitted",
    );
    Ok(failures)
}

fn acknowledged_bytes_survive_reopen(new_store: NewAdapter<'_>) -> StoreResult<Vec<String>> {
    let bytes = payload("acknowledged_bytes_survive_reopen", "a");
    let id = identity_of(&bytes);
    let mut failures = Vec::new();

    {
        let store = new_store();
        store.put_if_absent(&id, &bytes)?;
    }

    let reopened = new_store();
    require(
        &mut failures,
        reopened.get(&id)?.as_deref() == Some(bytes.as_slice()),
        "an acknowledged write must survive the store that acknowledged it",
    );
    Ok(failures)
}

fn removal_reports_what_it_removed(new_store: NewAdapter<'_>) -> StoreResult<Vec<String>> {
    let store = new_store();
    let bytes = payload("removal_reports_what_it_removed", "a");
    let id = identity_of(&bytes);
    let mut failures = Vec::new();

    store.put_if_absent(&id, &bytes)?;
    require(
        &mut failures,
        store.remove(&id)?,
        "removing a stored object must report that it was there",
    );
    require(
        &mut failures,
        store.get(&id)?.is_none(),
        "a removed object must be gone",
    );
    require(
        &mut failures,
        !store.remove(&id)?,
        "removing an absent object must report that nothing was there",
    );
    Ok(failures)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory_objects::MemoryObjectStore;
    use crate::object_store::ObjectStoreCapabilities;

    /// One operation a deliberately broken adapter refuses.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Operation {
        Put,
        Get,
        Contains,
        Stat,
        Remove,
    }

    /// An adapter that claims what it likes and then misbehaves on purpose.
    ///
    /// It exists to prove that the suite bites. A suite that has only ever been
    /// observed green is weak evidence that it can detect a broken backend, so
    /// every way a backend can betray a claim it made — holding nothing,
    /// refusing one operation, dying mid-insertion — is represented here and
    /// run through the same cases a real adapter faces.
    struct BrokenObjectStore {
        claims: ObjectStoreCapabilities,
        refuses: Option<Operation>,
        dies: bool,
    }

    impl BrokenObjectStore {
        /// Claims everything, holds nothing, and answers every question as
        /// though the store were empty.
        fn dishonest() -> Self {
            Self {
                claims: ObjectStoreCapabilities::claiming(&ObjectStoreProperty::ALL),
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

        /// Claims the concurrency properties and kills every writer.
        fn dying() -> Self {
            Self {
                claims: ObjectStoreCapabilities::claiming(&[
                    ObjectStoreProperty::AtomicCreateIfAbsent,
                    ObjectStoreProperty::ConcurrentWriterSafe,
                ]),
                refuses: None,
                dies: true,
            }
        }

        /// Claims durability alone, and forgets everything it acknowledged.
        fn forgetful() -> Self {
            Self {
                claims: ObjectStoreCapabilities::claiming(&[ObjectStoreProperty::DurableAfterAck]),
                refuses: None,
                dies: false,
            }
        }

        fn refuse(&self, operation: Operation) -> StoreResult<()> {
            if self.refuses == Some(operation) {
                return Err(StoreError::new(
                    "everywhere",
                    StoreErrorKind::UnreadableObjectStore("refused".to_owned()),
                ));
            }
            Ok(())
        }
    }

    impl PhysicalObjectStore for BrokenObjectStore {
        fn put_if_absent(&self, _id: &StorageObjectId, _bytes: &[u8]) -> StoreResult<PutOutcome> {
            assert!(!self.dies, "a writer died mid-insertion");
            self.refuse(Operation::Put)?;
            Ok(PutOutcome::AlreadyPresent)
        }

        fn get(&self, _id: &StorageObjectId) -> StoreResult<Option<Vec<u8>>> {
            self.refuse(Operation::Get)?;
            Ok(None)
        }

        fn contains(&self, _id: &StorageObjectId) -> StoreResult<bool> {
            self.refuse(Operation::Contains)?;
            Ok(false)
        }

        fn stat(&self, _id: &StorageObjectId) -> StoreResult<Option<ObjectStat>> {
            self.refuse(Operation::Stat)?;
            Ok(None)
        }

        fn remove(&self, _id: &StorageObjectId) -> StoreResult<bool> {
            self.refuse(Operation::Remove)?;
            Ok(false)
        }

        fn capabilities(&self) -> ObjectStoreCapabilities {
            self.claims
        }
    }

    #[test]
    fn a_sound_adapter_passes_the_cases_it_claims_and_skips_the_rest() {
        let report = run_object_store_conformance(&MemoryObjectStore::new);

        assert!(report.is_clean());
        assert_eq!(report.failed().count(), 0);
        assert_eq!(report.cases().count(), 7);
        assert_eq!(report.passed().count(), 6);

        let skipped: Vec<&ConformanceCase> = report.skipped().collect();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].name(), "acknowledged_bytes_survive_reopen");
        assert_eq!(
            skipped[0].outcome(),
            &CaseOutcome::Skipped(ObjectStoreProperty::DurableAfterAck)
        );
        assert_eq!(
            skipped[0].requires(),
            &[ObjectStoreProperty::DurableAfterAck]
        );
    }

    #[test]
    fn the_report_says_which_properties_no_case_exercises() {
        let report = run_object_store_conformance(&MemoryObjectStore::new);

        assert_eq!(
            report.unexercised_properties(),
            vec![
                ObjectStoreProperty::VerifiesIntegrity,
                ObjectStoreProperty::Streaming,
            ],
            "a claim no case checks must be visible as an unchecked claim"
        );

        let rendered = report.to_string();
        assert!(rendered.contains("passed   identity_round_trip"));
        assert!(rendered.contains(
            "skipped  acknowledged_bytes_survive_reopen (durable_after_ack not claimed)"
        ));
        assert!(rendered.contains("not exercised: verifies_integrity, streaming"));
    }

    #[test]
    fn a_suite_that_leaves_nothing_unexercised_says_nothing_about_it() {
        let complete = ConformanceReport {
            cases: vec![ConformanceCase {
                name: "everything_at_once",
                requires: &ObjectStoreProperty::ALL,
                outcome: CaseOutcome::Passed,
            }],
        };

        assert_eq!(complete.unexercised_properties(), Vec::new());
        assert_eq!(complete.to_string(), "passed   everything_at_once\n");
    }

    #[test]
    fn an_adapter_that_claims_what_it_does_not_do_fails_every_case_it_broke() {
        let report = run_object_store_conformance(&BrokenObjectStore::dishonest);

        assert!(!report.is_clean(), "the suite must detect a broken backend");
        assert_eq!(report.skipped().count(), 0, "it claimed everything");
        let broken: Vec<&'static str> = report.failed().map(ConformanceCase::name).collect();
        assert_eq!(
            broken,
            vec![
                "identity_round_trip",
                "identical_bytes_converge",
                "different_bytes_are_refused",
                "racing_identical_writers_converge",
                "acknowledged_bytes_survive_reopen",
                "removal_reports_what_it_removed",
            ],
            "only the absent-identity case is satisfied by a store that holds nothing"
        );

        let rendered = report.to_string();
        assert!(rendered.contains("FAILED   identity_round_trip"));
        assert!(rendered.contains("must report Stored, reported AlreadyPresent"));
    }

    #[test]
    fn an_adapter_that_refuses_an_operation_fails_rather_than_passes_quietly() {
        for operation in [
            Operation::Put,
            Operation::Get,
            Operation::Contains,
            Operation::Stat,
            Operation::Remove,
        ] {
            let report = run_object_store_conformance(&|| BrokenObjectStore::refusing(operation));

            assert!(
                !report.is_clean(),
                "a store that refuses {operation:?} conforms to nothing: {report}"
            );
            assert!(
                report.to_string().contains("everywhere: could not read"),
                "the refusal must reach the report for {operation:?}"
            );
        }
    }

    #[test]
    fn a_dead_writer_is_reported_rather_than_counted_as_a_success() {
        let report = run_object_store_conformance(&BrokenObjectStore::dying);
        let raced: Vec<&ConformanceCase> = report
            .cases()
            .filter(|case| case.name() == "racing_identical_writers_converge")
            .collect();

        assert_eq!(raced.len(), 1);
        assert_eq!(
            raced[0].outcome(),
            &CaseOutcome::Failed(vec![
                "8 racing writers panicked".to_owned(),
                "exactly one racing writer may install the object, 0 did".to_owned(),
                "the raced identity must name the bytes every writer submitted".to_owned(),
            ]),
            "every dead writer must be counted rather than passed over"
        );
    }

    #[test]
    fn an_adapter_that_forgets_what_it_acknowledged_fails_the_durability_case() {
        let report = run_object_store_conformance(&BrokenObjectStore::forgetful);
        let durability: Vec<&ConformanceCase> = report
            .cases()
            .filter(|case| case.name() == "acknowledged_bytes_survive_reopen")
            .collect();

        assert_eq!(
            durability[0].outcome(),
            &CaseOutcome::Failed(vec![
                "an acknowledged write must survive the store that acknowledged it".to_owned()
            ]),
            "claiming durability and forgetting is a hard failure, not a skip"
        );
        assert_eq!(
            report.skipped().count(),
            5,
            "every case whose property it declined is skipped, not silently passed"
        );
        assert_eq!(
            report.passed().count(),
            1,
            "only the case that requires nothing of it can pass"
        );
    }
}
