//! Real process death at every named durability boundary.
//!
//! The in-process matrix stops an operation at a boundary and asks what the
//! durable state became. That proves the semantics of every boundary, and it
//! proves them while the process stays alive to answer: an interrupted redb
//! transaction is dropped through redb's own abort path, and an interrupted
//! insertion unwinds through Rust's.
//!
//! This test removes that courtesy. A child process is driven to the same named
//! boundary, parks there, and is killed outright — no unwinding, no destructor,
//! no abort path, and no chance to tidy anything up. The parent then reopens the
//! same project directory and runs the ordinary verifier and classifier over it.
//! What that adds is the recovery the backends have to perform themselves: a
//! registry file abandoned mid-transaction, and an object layout abandoned
//! between a link and its barrier.
//!
//! It does **not** add power loss. Killing a process leaves the operating
//! system's page cache intact, so every write the child issued is still visible
//! to the next reader whether or not it ever reached the device. Proving the
//! other half needs a harness that can lose those caches; that is recorded as
//! deferred work rather than implied by a green run here.
//!
//! ## How the subject is built
//!
//! There is no separate harness binary. This test binary re-executes *itself*
//! with `GIWRI_CRASH_AT` set, and the ignored `crash_subject` case below is what
//! the child runs. A `src/bin/` target would put a crash harness on the crate's
//! ordinary surface — buildable, installable, and documented as a program the
//! project ships — for a program that exists only to be killed. Re-execution
//! keeps it exactly as test-only as the assertions around it, and keeps it out
//! of the `--lib` coverage run, whose figures come from the in-process matrix
//! that covers the same classification logic.
//!
//! The kill is deterministic rather than timed. The child announces that it has
//! reached its boundary and then parks forever; the parent kills it only after
//! reading that announcement, so the durable state at the moment of death is
//! exactly the state the boundary describes.

use giwri_domain::RecordId;
use giwri_store::{
    Continue, CrashProject, DurabilityObservation, DurabilityObserver, FailPoint, Promised,
    RecordRegistry as _, RecordTransaction as _, RecoveryState, RegistryFailPoint,
    VerificationReport,
};
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use tempfile::TempDir;

/// The boundary the child should park at.
const CRASH_AT: &str = "GIWRI_CRASH_AT";

/// The project directory the child should work in.
const CRASH_ROOT: &str = "GIWRI_CRASH_ROOT";

/// What the child prints once it has reached its boundary and can be killed.
const HALTED: &str = "giwri-crash-subject-halted";

/// Where the child records the identities it is about to admit, so the parent
/// can classify the recovered state against them without guessing.
const IDENTITIES: &str = "identities";

#[test]
fn an_insertion_killed_at_any_boundary_recovers_into_a_valid_state() {
    for boundary in FailPoint::ALL {
        let killed = kill_at(boundary.as_str());
        let (report, state) = killed.recover();

        assert!(
            report.is_clean(),
            "process death {boundary} left a fault: {report}"
        );
        assert_eq!(
            state,
            RecoveryState::UnreachableResidue,
            "process death {boundary} recorded nothing, so its content is residue"
        );
        assert_eq!(
            report.admissions_verified(),
            0,
            "process death {boundary} must not have made anything authoritative"
        );
        let installed = usize::from(boundary >= FailPoint::AfterLogicalInstall);
        assert_eq!(
            report.residue().len(),
            installed,
            "process death {boundary} leaves {installed} reachable object(s)"
        );
    }
}

#[test]
fn a_transaction_killed_at_any_boundary_recovers_whole_or_not_at_all() {
    for boundary in RegistryFailPoint::ALL {
        let killed = kill_at(boundary.as_str());
        let (report, state) = killed.recover();

        assert!(
            report.is_clean(),
            "process death {boundary} left a fault: {report}"
        );
        assert_eq!(
            report.objects_enumerated(),
            2,
            "both record bodies were durable before the transaction"
        );

        let finalized = matches!(
            boundary,
            RegistryFailPoint::AfterFinalizationBarrier | RegistryFailPoint::BeforeAcknowledgement
        );
        let expected = if finalized {
            RecoveryState::TruthfulPartial
        } else {
            RecoveryState::UnreachableResidue
        };
        assert_eq!(
            state, expected,
            "process death {boundary} must leave the group whole or absent"
        );
        assert_eq!(
            report.admissions_verified(),
            if finalized { 2 } else { 0 },
            "process death {boundary} must never expose a subset of the group"
        );
    }
}

#[test]
fn a_group_killed_after_its_barrier_survives_and_a_retry_converges() {
    let killed = kill_at(RegistryFailPoint::BeforeAcknowledgement.as_str());
    let (report, state) = killed.recover();

    assert_eq!(
        state,
        RecoveryState::TruthfulPartial,
        "no acknowledgement is not evidence that the transaction did not finalize"
    );
    assert_eq!(report.admissions_verified(), 2);

    // The retry an interrupted caller performs after restarting: the same
    // identities, admitted to the same record bodies.
    let project = CrashProject::at(killed.root());
    let open = project.opened().expect("reopens the project");
    let (grimoire, revision) = killed.identities();
    let staged = [
        (
            grimoire,
            open.preserve(b"a grimoire body").expect("preserves"),
        ),
        (
            revision,
            open.preserve(b"a root revision body").expect("preserves"),
        ),
    ];
    let converged = open.record(&staged).expect("the retry converges");
    assert_eq!(converged.len(), 2);
    assert_eq!(
        open.registry().enumerate(None).expect("enumerates").len(),
        2,
        "the retry admitted no second history"
    );
    drop(open);

    let (after, state) = killed.recover();
    assert_eq!(state, RecoveryState::TruthfulPartial);
    assert_eq!(after.admissions_verified(), 2);
}

/// One project whose writer was killed at a named boundary.
struct Killed {
    project: TempDir,
    identities: (RecordId, RecordId),
}

impl Killed {
    fn root(&self) -> &Path {
        self.project.path()
    }

    fn identities(&self) -> (RecordId, RecordId) {
        self.identities
    }

    /// Reopens the project and classifies what the dead writer left behind.
    fn recover(&self) -> (VerificationReport, RecoveryState) {
        let (grimoire, revision) = self.identities;
        CrashProject::at(self.root())
            .recover(&Promised::nothing().atomic_group(&[grimoire, revision]))
            .expect("the reopened store answers")
    }
}

/// Runs a child process up to `boundary` and kills it there.
fn kill_at(boundary: &str) -> Killed {
    let project = TempDir::new().expect("a temporary project directory");
    let subject = std::env::current_exe().expect("this test binary can re-execute itself");

    let mut child = Command::new(subject)
        .args(["crash_subject", "--exact", "--ignored", "--nocapture"])
        .env(CRASH_AT, boundary)
        .env(CRASH_ROOT, project.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawns the crash subject");

    let announced = {
        let stdout = child.stdout.take().expect("the subject's output is piped");
        BufReader::new(stdout)
            .lines()
            .map_while(Result::ok)
            .any(|line| line.trim() == HALTED)
    };
    // Killing only after the announcement makes the durable state at the moment
    // of death exactly the state the boundary describes, rather than whatever a
    // timer happened to catch.
    let killed = child.kill();
    child.wait().expect("reaps the subject");
    assert!(
        announced,
        "the subject never reached {boundary}; it must not be reported as a crash there"
    );
    killed.expect("the subject was still parked and could be killed");

    let recorded = std::fs::read_to_string(project.path().join(IDENTITIES))
        .expect("the subject recorded the identities it was about to admit");
    let mut lines = recorded.lines();
    let mut next = || {
        lines
            .next()
            .expect("two identities were recorded")
            .parse::<RecordId>()
            .expect("a canonical record identity")
    };
    let identities = (next(), next());
    Killed {
        project,
        identities,
    }
}

/// An observer that parks the process at one boundary so it can be killed there.
///
/// It announces the boundary first, so the kill is ordered after the state the
/// boundary describes rather than racing it.
struct ParkAt {
    boundary: String,
    parked: AtomicBool,
}

impl ParkAt {
    fn park(&self, reached: &str) -> Continue {
        if reached != self.boundary || self.parked.swap(true, Ordering::SeqCst) {
            return Continue::Proceed;
        }
        let mut out = std::io::stdout();
        writeln!(out, "{HALTED}").expect("announces the boundary");
        out.flush().expect("the announcement must precede the kill");
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    }
}

impl DurabilityObserver for ParkAt {
    fn reach(&self, point: FailPoint) -> Continue {
        self.park(point.as_str())
    }

    fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
        self.park(point.as_str())
    }
}

/// The crash subject itself.
///
/// It is ignored so that an ordinary `cargo test` run never executes it; the
/// parent cases above re-execute this binary with `--ignored` and a filter that
/// selects only this case.
#[test]
#[ignore = "re-executed as a child process by the cases above"]
fn crash_subject() {
    let (Ok(boundary), Ok(root)) = (std::env::var(CRASH_AT), std::env::var(CRASH_ROOT)) else {
        // Somebody ran the whole suite with --ignored. There is nothing to be a
        // subject of, and parking forever would hang their run.
        return;
    };
    let root = Path::new(&root);

    let grimoire = RecordId::generate(giwri_domain::RecordKind::Grimoire);
    let revision = RecordId::generate(giwri_domain::RecordKind::RitualRevision);
    std::fs::write(root.join(IDENTITIES), format!("{grimoire}\n{revision}\n"))
        .expect("records the identities before anything durable happens");

    let observer = std::sync::Arc::new(ParkAt {
        boundary,
        parked: AtomicBool::new(false),
    });
    let project = CrashProject::at(root);
    let open = project
        .open(&DurabilityObservation::by(observer))
        .expect("opens the project");

    let bodies = [
        (
            grimoire,
            open.preserve(b"a grimoire body").expect("preserves"),
        ),
        (
            revision,
            open.preserve(b"a root revision body").expect("preserves"),
        ),
    ];
    let mut transaction = open.registry().begin().expect("opens a transaction");
    for (id, body) in bodies {
        transaction.admit(id, body).expect("admits");
    }
    transaction.finalize().expect("finalizes");
}
