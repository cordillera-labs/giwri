//! The crash matrix every durable backend must survive, in one process.
//!
//! > **For every injected interruption, recovered state must be either one of
//! > the explicitly valid partial states, or a correctly surfaced
//! > storage/integrity failure.**
//!
//! The durability contract names the boundaries an implementation has to be
//! interrupted at, and this module is that list made executable. Every
//! [`FailPoint`] of one physical insertion, every [`RegistryFailPoint`] of one
//! transaction, and the cross-layer sequences the contract lists separately are
//! each driven to their boundary, stopped there with [`Continue::Abort`], and
//! then answered the only way recovery is allowed to answer: reopen the durable
//! state, walk it with the ordinary verifier, and classify what survived.
//!
//! Stopping an operation at a named boundary leaves exactly the durable state an
//! interruption there would have left, because the boundaries are the real ones
//! the shipped write sequence crosses rather than test scaffolding compiled in
//! beside it. What that does *not* reproduce is a dirty operating-system or
//! device cache losing writes the process believed it had issued. That is a
//! different question, it needs a different harness, and nothing here should be
//! read as evidence about it.
//!
//! ## Why every case gets its own directory
//!
//! A case is only meaningful if the state it recovers is the state its own
//! interruption left. Sharing one project between cases would let an earlier
//! case's residue answer a later case's question, so the runner gives each case
//! a fresh project directory beneath the root it was handed.
//!
//! ## What the workload is, and what it is not
//!
//! The bodies are content-opaque placeholder bytes admitted under Grimoire and
//! `RitualRevision` identities. That is deliberate: this slice proves the
//! substrate's durability boundaries, and the substrate is content-opaque. When
//! real execution records exist, the same matrix runs against them by handing
//! this harness a different workload — which is why the pieces here are public
//! rather than buried in a test module.

use crate::content::{ContentStore, Preserved};
use crate::durability::{
    Continue, DurabilityObservation, DurabilityObserver, DurabilityPoint, FailPoint,
    RecordingDurability, RegistryFailPoint,
};
use crate::durable_registry::DurableRecordRegistry;
use crate::local_objects::LocalObjectStore;
use crate::record_registry::{
    Finalized, PreservedContent, RecordRegistry, RecordTransaction, RegisteredRecord,
};
use crate::recovery::{Promised, RecoveryState, VerificationReport, verify};
use crate::store_error::StoreResult;
use giwri_domain::{DigestDomain, RecordId, RecordKind};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The domain the placeholder record bodies are preserved in.
///
/// The registry is content-opaque and the substrate has no record encoding yet,
/// so the domain is a stand-in rather than a claim about record bodies.
const BODY_DOMAIN: DigestDomain = DigestDomain::FileContent;

/// An observer that stops the operation the `occurrence`-th time it reaches one
/// boundary.
///
/// The shipped [`RecordingDurability`] stops at the first arrival, which is the
/// right instrument for almost every case. Interrupting *between* two
/// admissions of one group needs the second arrival at the same boundary, so
/// this counts.
#[derive(Debug)]
pub struct InterruptedAt {
    point: DurabilityPoint,
    occurrence: usize,
    seen: AtomicUsize,
}

impl InterruptedAt {
    /// An observer that stops the operation the `occurrence`-th time it reaches
    /// `point`. The first arrival is occurrence 1.
    #[must_use]
    pub const fn arrival(point: DurabilityPoint, occurrence: usize) -> Self {
        Self {
            point,
            occurrence,
            seen: AtomicUsize::new(0),
        }
    }

    fn decide(&self, point: DurabilityPoint) -> Continue {
        if point != self.point {
            return Continue::Proceed;
        }
        if self.seen.fetch_add(1, Ordering::Relaxed) + 1 == self.occurrence {
            Continue::Abort
        } else {
            Continue::Proceed
        }
    }
}

impl DurabilityObserver for InterruptedAt {
    fn reach(&self, point: FailPoint) -> Continue {
        self.decide(DurabilityPoint::Content(point))
    }

    fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
        self.decide(DurabilityPoint::Registry(point))
    }
}

/// A project directory whose storage can be opened, interrupted, and opened
/// again.
///
/// Reopening is the whole point: an interrupted attempt is closed, and the next
/// open sees only what the filesystem and the registry file actually kept.
#[derive(Debug, Clone)]
pub struct CrashProject {
    root: PathBuf,
}

impl CrashProject {
    /// The project rooted at `root`.
    #[must_use]
    pub fn at(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    /// Opens the landed adapters over this project, with `observation` watching
    /// every durability boundary of both layers.
    ///
    /// The registry takes an exclusive lock on its file, so an open project must
    /// be dropped before the next one over the same directory.
    ///
    /// # Errors
    ///
    /// Returns the storage failure that prevented the object layout or the
    /// registry from being opened.
    pub fn open(&self, observation: &DurabilityObservation) -> StoreResult<OpenProject> {
        let objects = LocalObjectStore::observed_by(&self.root, observation.clone())?;
        let content = Arc::new(ContentStore::observed_by(objects, observation.clone()));
        let registry =
            DurableRecordRegistry::observed_by(&self.root, content.clone(), observation.clone())?;
        Ok(OpenProject { content, registry })
    }

    /// Opens the project with nobody watching.
    ///
    /// # Errors
    ///
    /// Returns the storage failure that prevented the project from being opened.
    pub fn opened(&self) -> StoreResult<OpenProject> {
        self.open(&DurabilityObservation::unobserved())
    }

    /// Opens the project under an observer that stops the first arrival at
    /// `point`.
    ///
    /// # Errors
    ///
    /// Returns the storage failure that prevented the project from being opened.
    pub fn interrupted_at(&self, point: DurabilityPoint) -> StoreResult<OpenProject> {
        let observer: Arc<dyn DurabilityObserver> = match point {
            DurabilityPoint::Content(point) => Arc::new(RecordingDurability::aborting_at(point)),
            DurabilityPoint::Registry(point) => {
                Arc::new(RecordingDurability::aborting_at_registry(point))
            }
        };
        self.open(&DurabilityObservation::by(observer))
    }

    /// Reopens the durable state, walks it with the ordinary verifier, and
    /// classifies what survived against what was promised.
    ///
    /// # Errors
    ///
    /// Returns the storage failure that prevented the project from being
    /// reopened or the authority from being re-asked.
    pub fn recover(&self, promised: &Promised) -> StoreResult<(VerificationReport, RecoveryState)> {
        let project = self.opened()?;
        let report = verify(project.content(), project.registry());
        let state = RecoveryState::of(&report, project.content(), project.registry(), promised)?;
        Ok((report, state))
    }
}

/// One open view of a project's durable storage.
#[derive(Debug)]
pub struct OpenProject {
    content: Arc<ContentStore<LocalObjectStore>>,
    registry: DurableRecordRegistry,
}

impl OpenProject {
    /// The logical content store.
    #[must_use]
    pub fn content(&self) -> &ContentStore<LocalObjectStore> {
        &self.content
    }

    /// The authoritative admission layer over it.
    #[must_use]
    pub const fn registry(&self) -> &DurableRecordRegistry {
        &self.registry
    }

    /// Preserves one placeholder record body.
    ///
    /// # Errors
    ///
    /// Returns the storage failure, or the interruption, that stopped the
    /// insertion.
    pub fn preserve(&self, bytes: &[u8]) -> StoreResult<Preserved> {
        self.content.preserve_body(BODY_DOMAIN, bytes)
    }

    /// Admits every association in one transaction and finalizes it.
    ///
    /// # Errors
    ///
    /// Returns the storage failure, the identity conflict, or the interruption
    /// that stopped the transaction.
    pub fn record(&self, admissions: &[(RecordId, Preserved)]) -> StoreResult<Finalized> {
        let mut transaction = self.registry.begin()?;
        for (id, body) in admissions {
            transaction.admit(*id, *body)?;
        }
        transaction.finalize()
    }
}

/// What one crash case did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrashOutcome {
    /// The interruption left a state the contract permits, and the classifier
    /// agreed with the state the case expected.
    Recovered(RecoveryState),
    /// The interruption left something the case did not accept.
    Failed(Vec<String>),
}

/// One case of the matrix, and what the storage did with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashCase {
    name: String,
    interrupted_at: Option<DurabilityPoint>,
    outcome: CrashOutcome,
}

impl CrashCase {
    /// The stable name of this case.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The boundary this case stopped the operation at, where it stopped one.
    #[must_use]
    pub const fn interrupted_at(&self) -> Option<DurabilityPoint> {
        self.interrupted_at
    }

    /// What the storage did with this case.
    #[must_use]
    pub const fn outcome(&self) -> &CrashOutcome {
        &self.outcome
    }
}

/// What one storage stack did with the whole matrix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashConformanceReport {
    cases: Vec<CrashCase>,
}

impl CrashConformanceReport {
    /// Every case, in the order the matrix ran them.
    pub fn cases(&self) -> impl Iterator<Item = &CrashCase> {
        self.cases.iter()
    }

    /// The cases whose recovered state the contract permits.
    pub fn recovered(&self) -> impl Iterator<Item = &CrashCase> {
        self.cases
            .iter()
            .filter(|case| matches!(case.outcome, CrashOutcome::Recovered(_)))
    }

    /// The cases whose recovered state the contract does not permit.
    pub fn failed(&self) -> impl Iterator<Item = &CrashCase> {
        self.cases
            .iter()
            .filter(|case| matches!(case.outcome, CrashOutcome::Failed(_)))
    }

    /// Whether every interruption left a state the contract permits.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.failed().count() == 0
    }
}

impl fmt::Display for CrashConformanceReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for case in &self.cases {
            match &case.outcome {
                CrashOutcome::Recovered(state) => {
                    writeln!(f, "recovered {} -> {state}", case.name)?;
                }
                CrashOutcome::Failed(failures) => {
                    writeln!(f, "FAILED    {}: {}", case.name, failures.join("; "))?;
                }
            }
        }
        Ok(())
    }
}

/// What one case expects, and everything it found that disagreed.
struct Recovered {
    state: RecoveryState,
    failures: Vec<String>,
}

impl Recovered {
    fn of(state: RecoveryState) -> Self {
        Self {
            state,
            failures: Vec::new(),
        }
    }

    fn expecting(state: RecoveryState, expected: RecoveryState) -> Self {
        let mut recovered = Self::of(state);
        recovered.expect(
            state == expected,
            format!("recovered {state}, expected {expected}"),
        );
        recovered
    }

    /// Records `described` unless `held`.
    ///
    /// The description is built whether or not it is needed. A lazily built one
    /// would be a closure that never runs in a passing matrix, and a harness
    /// whose own reporting is never executed is a harness nobody has shown can
    /// report anything.
    fn expect(&mut self, held: bool, described: String) {
        if !held {
            self.failures.push(described);
        }
    }

    fn into_outcome(self) -> CrashOutcome {
        if self.failures.is_empty() {
            CrashOutcome::Recovered(self.state)
        } else {
            CrashOutcome::Failed(self.failures)
        }
    }
}

/// One case of the matrix.
type Case = fn(&CrashProject) -> StoreResult<Recovered>;

/// Runs the whole crash matrix beneath `root`, giving each case its own project
/// directory.
///
/// The matrix is:
///
/// ```text
/// content       every FailPoint of one insertion
/// authority     every RegistryFailPoint of one transaction
/// cross-layer   the sequences the durability contract lists separately
/// ```
#[must_use]
pub fn run_crash_conformance(root: &Path) -> CrashConformanceReport {
    let mut cases = Vec::new();

    for boundary in FailPoint::ALL {
        let point = DurabilityPoint::Content(boundary);
        cases.push(run(
            root,
            &format!("content_{}", boundary.as_str()),
            Some(point),
            |project| interrupted_insertion(project, point),
        ));
    }
    for boundary in RegistryFailPoint::ALL {
        let point = DurabilityPoint::Registry(boundary);
        cases.push(run(
            root,
            &format!("authority_{}", boundary.as_str()),
            Some(point),
            |project| interrupted_transaction(project, point),
        ));
    }

    let cross: [(&str, Option<DurabilityPoint>, Case); 7] = [
        (
            "preserve_succeeded_record_absent",
            None,
            preserve_succeeded_record_absent,
        ),
        (
            "record_finalized_external_action_not_started",
            None,
            record_finalized_external_action_not_started,
        ),
        (
            "interrupted_while_preserving_group_bodies",
            Some(DurabilityPoint::Content(FailPoint::MidPhysicalWrite)),
            interrupted_while_preserving_group_bodies,
        ),
        (
            "interrupted_before_the_group_transaction",
            Some(DurabilityPoint::Registry(
                RegistryFailPoint::BeforeTransaction,
            )),
            interrupted_before_the_group_transaction,
        ),
        (
            "interrupted_mid_group",
            Some(DurabilityPoint::Registry(RegistryFailPoint::MidTransaction)),
            interrupted_mid_group,
        ),
        (
            "finalization_succeeded_acknowledgement_lost",
            Some(DurabilityPoint::Registry(
                RegistryFailPoint::BeforeAcknowledgement,
            )),
            finalization_succeeded_acknowledgement_lost,
        ),
        (
            "between_separately_finalized_primitives",
            Some(DurabilityPoint::Registry(
                RegistryFailPoint::BeforeTransaction,
            )),
            between_separately_finalized_primitives,
        ),
    ];
    for (name, point, case) in cross {
        cases.push(run(root, name, point, case));
    }

    CrashConformanceReport { cases }
}

/// Runs one case in its own project directory.
fn run(
    root: &Path,
    name: &str,
    interrupted_at: Option<DurabilityPoint>,
    case: impl FnOnce(&CrashProject) -> StoreResult<Recovered>,
) -> CrashCase {
    let directory = root.join(name);
    let outcome = match std::fs::create_dir_all(&directory) {
        Err(error) => CrashOutcome::Failed(vec![format!("no project directory: {error}")]),
        Ok(()) => match case(&CrashProject::at(&directory)) {
            Ok(recovered) => recovered.into_outcome(),
            Err(error) => CrashOutcome::Failed(vec![format!("the case could not run: {error}")]),
        },
    };
    CrashCase {
        name: name.to_owned(),
        interrupted_at,
        outcome,
    }
}

/// The two identities the ordinary Grimoire-creation group admits.
fn creation_group() -> (RecordId, RecordId) {
    (
        RecordId::generate(RecordKind::Grimoire),
        RecordId::generate(RecordKind::RitualRevision),
    )
}

/// One insertion stopped at a physical boundary.
///
/// Whatever survived, the authority is untouched: nothing was recorded, so the
/// only valid answer is unreachable residue. Whether the body itself survived
/// depends on which side of the logical install the interruption fell.
fn interrupted_insertion(project: &CrashProject, point: DurabilityPoint) -> StoreResult<Recovered> {
    let (grimoire, revision) = creation_group();
    let installed = {
        let open = project.interrupted_at(point)?;
        open.preserve(b"a grimoire body")
            .expect_err("the observer stops the insertion");
        matches!(point, DurabilityPoint::Content(point) if point >= FailPoint::AfterLogicalInstall)
    };

    let promised = Promised::nothing().atomic_group(&[grimoire, revision]);
    let (report, state) = project.recover(&promised)?;
    let mut recovered = Recovered::expecting(state, RecoveryState::UnreachableResidue);
    let residue = report.residue().len();
    let installed = usize::from(installed);
    recovered.expect(
        report.is_clean(),
        format!("the walk found faults: {report}"),
    );
    recovered.expect(
        report.admissions_verified() == 0,
        "an interrupted insertion recorded nothing".to_owned(),
    );
    recovered.expect(
        residue == installed,
        format!("{residue} objects survived, expected {installed}"),
    );
    Ok(recovered)
}

/// One transaction stopped at a registry boundary, over two durably preserved
/// bodies.
///
/// Before the barrier the group is not there at all; at or after it, the whole
/// group is. There is no boundary at which a subset is visible, which is what
/// the finalization guarantee requires.
fn interrupted_transaction(
    project: &CrashProject,
    point: DurabilityPoint,
) -> StoreResult<Recovered> {
    let (grimoire, revision) = creation_group();
    let finalized = matches!(
        point,
        DurabilityPoint::Registry(
            RegistryFailPoint::AfterFinalizationBarrier | RegistryFailPoint::BeforeAcknowledgement
        )
    );
    {
        let open = project.interrupted_at(point)?;
        let bodies = [
            (grimoire, open.preserve(b"a grimoire body")?),
            (revision, open.preserve(b"a root revision body")?),
        ];
        open.record(&bodies)
            .expect_err("the observer stops the transaction");
    }

    let promised = Promised::nothing().atomic_group(&[grimoire, revision]);
    let (report, state) = project.recover(&promised)?;
    let expected = if finalized {
        RecoveryState::TruthfulPartial
    } else {
        RecoveryState::UnreachableResidue
    };
    let mut recovered = Recovered::expecting(state, expected);
    let admitted = report.admissions_verified();
    let expected_admissions = if finalized { 2 } else { 0 };
    recovered.expect(
        report.is_clean(),
        format!("the walk found faults: {report}"),
    );
    recovered.expect(
        report.objects_enumerated() == 2,
        "both record bodies were durably preserved before the transaction".to_owned(),
    );
    recovered.expect(
        admitted == expected_admissions,
        format!("{admitted} admissions survived, expected {expected_admissions}"),
    );
    Ok(recovered)
}

/// Preserve completed and the Record that would have named it never happened.
fn preserve_succeeded_record_absent(project: &CrashProject) -> StoreResult<Recovered> {
    let (grimoire, _) = creation_group();
    let body = {
        let open = project.opened()?;
        open.preserve(b"a grimoire body")?
    };

    let promised = Promised::nothing()
        .attempted(grimoire)
        .acknowledged_content(body.digest());
    let (report, state) = project.recover(&promised)?;
    let mut recovered = Recovered::expecting(state, RecoveryState::UnreachableResidue);
    recovered.expect(
        report.residue().len() == 1,
        "the acknowledged body is present and unreferenced".to_owned(),
    );
    Ok(recovered)
}

/// Authority finalized and the external action it authorizes never started.
///
/// The load-bearing V1 case is a Waking, which does not exist yet; the shape is
/// the same for any observation whose semantics require durable authority before
/// an external effect, so a placeholder identity stands in for it. What the case
/// proves is the ordering: the authority is durable, and the effect is not
/// there, so the effect can never have preceded it.
fn record_finalized_external_action_not_started(project: &CrashProject) -> StoreResult<Recovered> {
    let (_, authority) = creation_group();
    let effect = project.root.join("external-effect");
    let admitted = {
        let open = project.opened()?;
        let body = open.preserve(b"an authority body")?;
        open.record(&[(authority, body)])?
    };

    let promised = Promised::nothing()
        .attempted(authority)
        .acknowledged_record(RegisteredRecord::new(
            authority,
            admitted.admitted()[0].digest(),
        ));
    let (report, state) = project.recover(&promised)?;
    let mut recovered = Recovered::expecting(state, RecoveryState::TruthfulPartial);
    recovered.expect(
        report.admissions_verified() == 1,
        "the authority is durable after recovery".to_owned(),
    );
    recovered.expect(
        !effect.exists(),
        "the external action must not have started before its authority".to_owned(),
    );
    Ok(recovered)
}

/// Interrupted part-way through preserving a group's bodies.
fn interrupted_while_preserving_group_bodies(project: &CrashProject) -> StoreResult<Recovered> {
    let (grimoire, revision) = creation_group();
    {
        let open = project.opened()?;
        open.preserve(b"a grimoire body")?;
    }
    {
        let open = project.interrupted_at(DurabilityPoint::Content(FailPoint::MidPhysicalWrite))?;
        open.preserve(b"a root revision body")
            .expect_err("the observer stops the second insertion");
    }

    let promised = Promised::nothing().atomic_group(&[grimoire, revision]);
    let (report, state) = project.recover(&promised)?;
    let mut recovered = Recovered::expecting(state, RecoveryState::UnreachableResidue);
    let residue = report.residue().len();
    recovered.expect(
        residue == 1,
        format!("only the first body was installed, found {residue} objects"),
    );
    Ok(recovered)
}

/// Every body durable, and the transaction never opened.
fn interrupted_before_the_group_transaction(project: &CrashProject) -> StoreResult<Recovered> {
    let (grimoire, revision) = creation_group();
    {
        let open = project.opened()?;
        open.preserve(b"a grimoire body")?;
        open.preserve(b"a root revision body")?;
    }
    {
        let open = project.interrupted_at(DurabilityPoint::Registry(
            RegistryFailPoint::BeforeTransaction,
        ))?;
        open.registry()
            .begin()
            .expect_err("the observer stops the transaction before it opens");
    }

    let promised = Promised::nothing().atomic_group(&[grimoire, revision]);
    let (report, state) = project.recover(&promised)?;
    let mut recovered = Recovered::expecting(state, RecoveryState::UnreachableResidue);
    recovered.expect(
        report.residue().len() == 2,
        "both bodies are durable residue that no authority names".to_owned(),
    );
    Ok(recovered)
}

/// Interrupted between two admissions of one group.
///
/// The staged design puts no durability boundary *inside* finalization between
/// two admissions: a transaction stages its group in memory and the backend
/// transaction is opened, filled, and finalized in one step, so there is no
/// moment at which one admission is durable and the next is not. A visible
/// subset is therefore unreachable in-process rather than merely untested. What
/// this case can interrupt is the second admission joining the group, and the
/// equivalent backend boundary — the whole group staged into the backend
/// transaction with nothing finalized — is covered by the
/// `before_finalization_barrier` case of the authority matrix.
fn interrupted_mid_group(project: &CrashProject) -> StoreResult<Recovered> {
    let (grimoire, revision) = creation_group();
    {
        let observer = Arc::new(InterruptedAt::arrival(
            DurabilityPoint::Registry(RegistryFailPoint::MidTransaction),
            2,
        ));
        let open = project.open(&DurabilityObservation::by(observer))?;
        let first = open.preserve(b"a grimoire body")?;
        let second = open.preserve(b"a root revision body")?;
        let mut transaction = open.registry().begin()?;
        transaction.admit(grimoire, first)?;
        transaction
            .admit(revision, second)
            .expect_err("the observer stops the second admission");
    }

    let promised = Promised::nothing().atomic_group(&[grimoire, revision]);
    let (report, state) = project.recover(&promised)?;
    let mut recovered = Recovered::expecting(state, RecoveryState::UnreachableResidue);
    recovered.expect(
        report.admissions_verified() == 0,
        "an unfinalized group leaves no admission at all, never a subset".to_owned(),
    );
    Ok(recovered)
}

/// Finalization crossed its barrier and the caller was never told.
///
/// No acknowledgement is not evidence of non-completion, so recovery re-asks the
/// identities and the retry converges instead of admitting a second history.
fn finalization_succeeded_acknowledgement_lost(project: &CrashProject) -> StoreResult<Recovered> {
    let (grimoire, revision) = creation_group();
    let bodies: [&[u8]; 2] = [b"a grimoire body", b"a root revision body"];
    {
        let open = project.interrupted_at(DurabilityPoint::Registry(
            RegistryFailPoint::BeforeAcknowledgement,
        ))?;
        let staged = [
            (grimoire, open.preserve(bodies[0])?),
            (revision, open.preserve(bodies[1])?),
        ];
        open.record(&staged)
            .expect_err("the caller is never told the transaction finalized");
    }

    let promised = Promised::nothing().atomic_group(&[grimoire, revision]);
    let (report, state) = project.recover(&promised)?;
    let mut recovered = Recovered::expecting(state, RecoveryState::TruthfulPartial);
    recovered.expect(
        report.admissions_verified() == 2,
        "the whole group was durable before the acknowledgement was lost".to_owned(),
    );

    // The retry an interrupted caller performs: preserve the same bodies and
    // admit the same identities to the same record bodies.
    let converged = {
        let open = project.opened()?;
        let staged = [
            (grimoire, open.preserve(bodies[0])?),
            (revision, open.preserve(bodies[1])?),
        ];
        open.record(&staged)?
    };
    recovered.expect(
        converged.len() == 2,
        "the idempotent retry converges on the same two admissions".to_owned(),
    );

    let (after, state) = project.recover(&promised)?;
    recovered.expect(
        state == RecoveryState::TruthfulPartial,
        format!("the retry changed the recovered state to {state}"),
    );
    recovered.expect(
        after.admissions_verified() == 2,
        "the retry admitted no second history".to_owned(),
    );
    Ok(recovered)
}

/// Interrupted between two separately finalized porcelain primitives.
///
/// The earlier truthful observation stays authoritative and the later optional
/// one is simply absent. That is not a transaction to roll back.
fn between_separately_finalized_primitives(project: &CrashProject) -> StoreResult<Recovered> {
    let revision = RecordId::generate(RecordKind::RitualRevision);
    let advance = RecordId::generate(RecordKind::BloodlineAdvance);
    let admitted = {
        let open = project.opened()?;
        let body = open.preserve(b"a revision body")?;
        open.record(&[(revision, body)])?
    };
    {
        let open = project.interrupted_at(DurabilityPoint::Registry(
            RegistryFailPoint::BeforeTransaction,
        ))?;
        open.registry()
            .begin()
            .expect_err("the second primitive never opens its transaction");
    }

    let promised = Promised::nothing()
        .attempted(revision)
        .attempted(advance)
        .acknowledged_record(RegisteredRecord::new(
            revision,
            admitted.admitted()[0].digest(),
        ));
    let (report, state) = project.recover(&promised)?;
    let mut recovered = Recovered::expecting(state, RecoveryState::TruthfulPartial);
    recovered.expect(
        report.admissions_verified() == 1,
        "the earlier observation remains authoritative on its own".to_owned(),
    );
    Ok(recovered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object_store::PhysicalObjectStore as _;
    use crate::recovery::IntegrityFailureKind;
    use crate::store_error::StoreErrorKind;
    use tempfile::TempDir;

    #[test]
    fn every_named_boundary_leaves_a_state_the_contract_permits() {
        let root = TempDir::new().expect("a temporary directory");

        let report = run_crash_conformance(root.path());

        assert!(
            report.is_clean(),
            "every interruption must leave a valid recovered state:\n{report}"
        );
        assert_eq!(
            report.failed().count(),
            0,
            "no case may be left unaccounted for"
        );
        assert_eq!(
            report.recovered().count(),
            report.cases().count(),
            "every case reports a recovered state"
        );
        assert_eq!(
            report.cases().count(),
            FailPoint::ALL.len() + RegistryFailPoint::ALL.len() + 7,
            "the matrix runs every boundary of both layers, plus the cross-layer cases"
        );
        for case in report.cases() {
            let name = case.name();
            let valid =
                matches!(case.outcome(), CrashOutcome::Recovered(state) if state.is_valid());
            assert!(valid, "{name} recovered into an invalid state");
        }
    }

    #[test]
    fn the_matrix_covers_every_boundary_the_contract_names() {
        let root = TempDir::new().expect("a temporary directory");
        let report = run_crash_conformance(root.path());
        let interrupted: Vec<DurabilityPoint> = report
            .cases()
            .filter_map(CrashCase::interrupted_at)
            .collect();

        for point in FailPoint::ALL {
            assert!(
                interrupted.contains(&DurabilityPoint::Content(point)),
                "the matrix must interrupt an insertion {point}"
            );
        }
        for point in RegistryFailPoint::ALL {
            assert!(
                interrupted.contains(&DurabilityPoint::Registry(point)),
                "the matrix must interrupt a transaction {point}"
            );
        }
        assert!(
            report
                .cases()
                .any(|case| case.interrupted_at().is_none() && case.name().starts_with("preserve")),
            "a cross-layer case may stop without an injected boundary"
        );
        assert!(
            report.to_string().starts_with("recovered content_"),
            "the report renders every case: {report}"
        );
    }

    #[test]
    fn an_observer_counting_arrivals_stops_only_at_the_one_it_was_given() {
        let observer = InterruptedAt::arrival(
            DurabilityPoint::Registry(RegistryFailPoint::MidTransaction),
            2,
        );

        assert_eq!(
            observer.reach(FailPoint::MidPhysicalWrite),
            Continue::Proceed,
            "a boundary of the other layer never matches"
        );
        assert_eq!(
            observer.reach_registry(RegistryFailPoint::BeforeTransaction),
            Continue::Proceed
        );
        assert_eq!(
            observer.reach_registry(RegistryFailPoint::MidTransaction),
            Continue::Proceed,
            "the first arrival is allowed through"
        );
        assert_eq!(
            observer.reach_registry(RegistryFailPoint::MidTransaction),
            Continue::Abort,
            "the second arrival is the one that stops"
        );
        assert_eq!(
            observer.reach_registry(RegistryFailPoint::MidTransaction),
            Continue::Proceed,
            "the count passes the occurrence and stops nothing further"
        );
        assert!(format!("{observer:?}").contains("InterruptedAt"));

        let physical =
            InterruptedAt::arrival(DurabilityPoint::Content(FailPoint::BeforeLogicalInstall), 1);
        assert_eq!(
            physical.reach(FailPoint::BeforeLogicalInstall),
            Continue::Abort
        );
    }

    #[test]
    fn an_open_project_reaches_both_layers_and_survives_being_reopened() {
        let root = TempDir::new().expect("a temporary directory");
        let project = CrashProject::at(root.path());
        let id = RecordId::generate(RecordKind::Grimoire);
        let body = {
            let open = project.opened().expect("opens the project");
            assert!(
                open.registry()
                    .capabilities()
                    .claims(crate::record_registry::RegistryProperty::AtomicGroup),
                "the open project exposes the real durable registry"
            );
            let body = open.preserve(b"a grimoire body").expect("preserves");
            let finalized = open.record(&[(id, body)]).expect("records");
            assert_eq!(finalized.len(), 1);
            body
        };

        let reopened = project.opened().expect("reopens the project");
        assert_eq!(
            reopened.content().load(&body.digest()).expect("loads"),
            b"a grimoire body",
            "the acknowledged body survived being closed"
        );
        assert_eq!(
            reopened.registry().lookup(id).expect("answers"),
            Some(RegisteredRecord::new(id, body.digest())),
            "the acknowledged admission survived being closed"
        );
        assert!(format!("{project:?}").contains("CrashProject"));
        assert_eq!(project.clone().root, project.root);
        assert!(format!("{reopened:?}").contains("OpenProject"));
    }

    #[test]
    fn recovery_reports_an_existing_registry_lock_and_succeeds_after_release() {
        let root = TempDir::new().expect("a temporary directory");
        let project = CrashProject::at(root.path());
        let held = project.opened().expect("the project opens");

        assert!(project.recover(&Promised::nothing()).is_err());
        drop(held);
        let (report, state) = project
            .recover(&Promised::nothing())
            .expect("the released project reopens");
        assert!(report.is_clean());
        assert!(state.is_valid());
    }

    /// A case body that does nothing but open its project, so both the
    /// could-not-run and the nowhere-to-run paths are driven by one function
    /// rather than by two closures only one of which is ever called.
    fn open_and_report(project: &CrashProject) -> StoreResult<Recovered> {
        drop(project.opened()?);
        Ok(Recovered::of(RecoveryState::TruthfulPartial))
    }

    #[test]
    fn a_project_that_cannot_be_opened_reports_the_case_as_failed() {
        let root = TempDir::new().expect("a temporary directory");
        let blocked = root.path().join("blocked");
        std::fs::write(&blocked, b"not a directory").expect("a file where a project belongs");

        let refused = CrashProject::at(&blocked)
            .opened()
            .expect_err("no layout can be created beneath a file");
        crate::store_error::assert_kind(
            &refused,
            &StoreErrorKind::UnwritableObjectStore(String::new()),
        );

        let obstructed = root.path().join("obstructed");
        std::fs::create_dir_all(&obstructed).expect("a project directory");
        std::fs::write(obstructed.join(".giwri"), b"not a directory")
            .expect("a file where the engine-private root belongs");
        let sound = run(root.path(), "sound", None, open_and_report);
        assert_eq!(
            sound.outcome(),
            &CrashOutcome::Recovered(RecoveryState::TruthfulPartial),
            "the same case body reports what it found when its project does open"
        );

        let case = run(root.path(), "obstructed", None, open_and_report);
        assert!(
            matches!(case.outcome(), CrashOutcome::Failed(failures) if failures[0].contains("could not run")),
            "a case that cannot run is failed rather than silently recovered"
        );

        let unmakeable = run(&blocked, "nested", None, open_and_report);
        assert!(
            matches!(unmakeable.outcome(), CrashOutcome::Failed(failures) if failures[0].contains("no project directory")),
            "a case with nowhere to run is failed too"
        );
    }

    #[test]
    fn a_case_that_recovers_the_wrong_state_is_reported_as_a_failure() {
        let mismatched = Recovered::expecting(
            RecoveryState::UnreachableResidue,
            RecoveryState::TruthfulPartial,
        );
        let outcome = mismatched.into_outcome();
        assert_eq!(
            outcome,
            CrashOutcome::Failed(vec![
                "recovered unreachable residue, expected truthful partial completion".to_owned()
            ])
        );

        let failed = CrashConformanceReport {
            cases: vec![CrashCase {
                name: "invented".to_owned(),
                interrupted_at: Some(DurabilityPoint::Content(FailPoint::MidPhysicalWrite)),
                outcome,
            }],
        };
        assert!(!failed.is_clean());
        assert_eq!(failed.failed().count(), 1);
        assert_eq!(failed.recovered().count(), 0);
        assert!(
            failed
                .to_string()
                .starts_with("FAILED    invented: recovered unreachable residue"),
            "a failure renders what disagreed: {failed}"
        );
        assert_eq!(failed.clone(), failed);
        assert_eq!(
            failed.cases().next().map(CrashCase::interrupted_at),
            Some(Some(DurabilityPoint::Content(FailPoint::MidPhysicalWrite)))
        );

        let clean = CrashConformanceReport {
            cases: vec![CrashCase {
                name: "sound".to_owned(),
                interrupted_at: None,
                outcome: CrashOutcome::Recovered(RecoveryState::TruthfulPartial),
            }],
        };
        assert!(clean.is_clean());
        assert_eq!(
            clean.to_string(),
            "recovered sound -> truthful partial completion\n"
        );
    }

    #[test]
    fn the_matrix_notices_when_a_recovered_state_is_an_integrity_failure() {
        let root = TempDir::new().expect("a temporary directory");
        let project = CrashProject::at(root.path());
        let id = RecordId::generate(RecordKind::Grimoire);
        let body = {
            let open = project.opened().expect("opens the project");
            let body = open.preserve(b"a grimoire body").expect("preserves");
            open.record(&[(id, body)]).expect("records");
            body
        };

        // The one invalid recovered state: authority whose required content the
        // store can no longer provide.
        let open = project.opened().expect("reopens the project");
        assert_eq!(
            open.content()
                .physical_objects()
                .remove(&crate::content::physical_identity(&body.digest())),
            Ok(true)
        );
        drop(open);

        let (report, state) = project
            .recover(&Promised::nothing().attempted(id))
            .expect("the walk still answers");
        assert!(!report.is_clean());
        assert_eq!(
            state,
            RecoveryState::IntegrityFailure(IntegrityFailureKind::AdmissionBodyMissing),
            "the harness fails closed rather than reading a different history"
        );
        assert!(!state.is_valid());
    }
}
