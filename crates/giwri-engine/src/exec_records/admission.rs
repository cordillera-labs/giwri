use crate::reuse_decision::ReuseDecision;
use crate::terminal::AttemptOutcome;
use giwri_domain::{ActivationId, ContentDigest, RecordId, RecordKind, WakingId};
use giwri_grammar::Disposition;
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
};
use std::fmt;

use super::activation_resolution::{
    ActivationFate, ActivationResolution, Basis, OutcomeSelectionEvidence,
};
use super::waking::Waking;
use super::waking_result::WakingResult;

/// Why a terminal group would not have been one truthful fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalGroupError {
    /// The fate settles a different Activation than the attempt attempted.
    DivergentActivation {
        /// The Activation the result names.
        result: ActivationId,
        /// The Activation the fate names.
        fate: ActivationId,
    },
    /// The fate is a different disposition than the attempt was classified as.
    DivergentDisposition {
        /// The disposition the classification reached.
        classified: Disposition,
        /// The disposition the fate claims.
        fate: Disposition,
    },
    /// The resolution names a different basis than the attempt that produced
    /// it — a different attempt, or a substitution, which is a resolution
    /// reached without any attempt and therefore never a terminal group's.
    DivergentBasis {
        /// The attempt whose result this is.
        result: WakingId,
        /// The basis the resolution names.
        basis: Basis,
    },
    /// A schema-3 selected outcome was paired with no physical exit result.
    OutcomeSelectionRequiresExit {
        /// The resolution whose evidence requires a physical exit.
        resolution: RecordId,
    },
    /// An exit-selected outcome records a different code from the attempt.
    ExitSelectionCodeMismatch {
        /// The resolution carrying selection evidence.
        resolution: RecordId,
        /// The code stated by the resolution.
        expected: i32,
        /// The code the process actually returned.
        actual: i32,
    },
    /// A value-selected outcome may resolve only after physical exit zero.
    ValueSelectionRequiresZeroExit {
        /// The resolution carrying selection evidence.
        resolution: RecordId,
        /// The nonzero code the process returned.
        actual: i32,
    },
    /// No admitted `Waking` authorizes the attempt this result reports. A
    /// terminal fact of an attempt that was never launch-authorized is forged
    /// history, whatever its bytes say.
    UnauthorizedAttempt {
        /// The attempt the result claims to be the outcome of.
        attempt: WakingId,
    },
    /// An admitted `Waking` authorizes the attempt, but for a different
    /// Activation than the result attributes it to.
    MisauthorizedActivation {
        /// The attempt both records name.
        attempt: WakingId,
        /// The Activation the authorizing Waking was for.
        authorized: ActivationId,
        /// The Activation the result attributes the attempt to.
        claimed: ActivationId,
    },
}

impl fmt::Display for TerminalGroupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DivergentActivation { result, fate } => write!(
                f,
                "the attempt attempted {result} but the fate settles {fate}"
            ),
            Self::DivergentDisposition { classified, fate } => write!(
                f,
                "the attempt was classified '{}' and the fate claims '{}'",
                classified.key(),
                fate.key()
            ),
            Self::DivergentBasis { result, basis } => write!(
                f,
                "this is the result of {result} and the resolution is based on {basis}"
            ),
            Self::OutcomeSelectionRequiresExit { resolution } => write!(
                f,
                "resolution {resolution} records gate selection evidence but the attempt did not exit"
            ),
            Self::ExitSelectionCodeMismatch {
                resolution,
                expected,
                actual,
            } => write!(
                f,
                "resolution {resolution} records selected exit code {expected}, but the attempt exited {actual}"
            ),
            Self::ValueSelectionRequiresZeroExit { resolution, actual } => write!(
                f,
                "value-selected resolution {resolution} requires exit code 0, but the attempt exited {actual}"
            ),
            Self::UnauthorizedAttempt { attempt } => write!(
                f,
                "no admitted Waking authorizes attempt {attempt}; a terminal fact cannot precede \
                 its launch authorization"
            ),
            Self::MisauthorizedActivation {
                attempt,
                authorized,
                claimed,
            } => write!(
                f,
                "attempt {attempt} was authorized for {authorized} but this result attributes it \
                 to {claimed}"
            ),
        }
    }
}

impl std::error::Error for TerminalGroupError {}

/// Why recording an execution record did not succeed.
#[derive(Debug)]
pub enum ExecutionRecordError {
    /// The records would not have described one truthful fact.
    Group(TerminalGroupError),
    /// The store could not make the records durable.
    Storage(StoreError),
}

// clone-accepted: Display and source over a Group/Storage error pair; a macro generating both impls for ExecutionRecordError and SubstitutionError would hide that the two Group variants carry different group-error types with their own messages
impl fmt::Display for ExecutionRecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Group(error) => error.fmt(f),
            Self::Storage(error) => error.fmt(f),
        }
    }
}

// clone-accepted: source() over the same Group/Storage pair as the Display above; kept literal with it
impl std::error::Error for ExecutionRecordError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Group(error) => Some(error),
            Self::Storage(error) => Some(error),
        }
    }
}

impl From<StoreError> for ExecutionRecordError {
    fn from(value: StoreError) -> Self {
        Self::Storage(value)
    }
}

impl From<TerminalGroupError> for ExecutionRecordError {
    fn from(value: TerminalGroupError) -> Self {
        Self::Group(value)
    }
}

/// Which admitted `Waking` record authorized which attempt, remembered for as
/// long as the executor that admitted it runs.
///
/// # Why an index, and why only in memory
///
/// A terminal fact may not precede the Waking it is the outcome of, and
/// [`record_terminal`] proves that by reading the registry. The registry is
/// keyed by the *record's* identity while the result names the *attempt's*, so
/// the only way to find the admission from the result alone is to enumerate the
/// whole `Waking` family, load each body, and decode it. That is linear in the
/// project's history per terminal and quadratic across a run's attempts, on the
/// completion path of every Waking — history a long-lived project accumulates
/// forever, re-read to answer a question this process already knows the answer
/// to.
///
/// So the executor remembers what it admitted. `record_waking` records the
/// attempt and the record that authorized it here; `record_terminal` asks here
/// first and, on a hit, loads and validates *that one* body through exactly the
/// checks the enumeration applies to every body — the same trusted CAS read
/// against the identity that named it, the same decoder, the same refusal of a
/// body stating an identity other than the key it was admitted under. An index
/// entry is a shortcut to a body, never a substitute for reading one.
///
/// A miss falls back to the enumeration, and a miss is the ordinary case for
/// anything this process did not itself admit: a restarted engine, a recovery,
/// a second executor finishing an attempt a first one authorized. That is why
/// nothing durable is added. The index is a cache of a question storage can
/// always answer, so losing it costs a scan and never an answer — and a new
/// durable record family would have to be frozen, migrated, and verified for a
/// fact that is already recorded.
#[derive(Debug, Default)]
pub struct WakingAdmissions {
    /// Interior mutability because admitting is not conceptually a mutation of
    /// the executor: an executor that records a Waking is doing the same thing
    /// to itself as one that does not, and threading `&mut` through the launch
    /// path to hold a cache would say otherwise.
    admitted: std::sync::Mutex<std::collections::HashMap<WakingId, RecordId>>,
}

impl WakingAdmissions {
    /// The index an executor starts with: empty, and answering nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Remembers that `record` admitted `attempt`.
    pub(super) fn remember(&self, attempt: WakingId, record: RecordId) {
        if let Ok(mut admitted) = self.admitted.lock() {
            admitted.insert(attempt, record);
        }
    }

    /// Which record admitted `attempt`, when this index saw it happen.
    ///
    /// A poisoned lock answers `None`, which is the fallback answer: a
    /// panicking writer is a reason to re-read storage, not to refuse.
    pub(super) fn record_for(&self, attempt: WakingId) -> Option<RecordId> {
        self.admitted.lock().ok()?.get(&attempt).copied()
    }
}

/// Makes one Waking authoritative, which is what authorizes user code to run.
///
/// The body is preserved and the identity admitted in its own transaction.
/// Returning is the boundary; a caller that has not seen this return has no
/// authority to spawn anything, and nothing this function is handed could spawn
/// anything if it wanted to.
///
/// `decision` is the `exact` reuse miss this attempt exists *because of*, and
/// it is admitted in the same transaction rather than beside it. A miss is only
/// true of the attempt it authorized: recorded alone it would be a claim that
/// substitution was declined for an Activation nothing then attempted, and an
/// interruption between two transactions would leave exactly that. A Summon
/// declaring `never` passes `None` — its miss is explained by the resolved
/// keyword and the absence of any decision, and a record for it would be a
/// second answer to a question the definition already answers.
///
/// # Errors
///
/// Returns [`ExecutionRecordError::Storage`] when the body could not be
/// preserved or the admission could not finalize. A caller that receives one
/// must not spawn: the attempt was never authorized.
pub fn record_waking<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    admissions: &WakingAdmissions,
    waking: &Waking,
    decision: Option<&ReuseDecision>,
) -> Result<Finalized, ExecutionRecordError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let preserved = content.preserve(Waking::DOMAIN, &waking.to_canonical_bytes())?;
    let explained = match decision {
        Some(decision) => Some((
            decision.id(),
            content.preserve(ReuseDecision::DOMAIN, &decision.to_canonical_bytes())?,
        )),
        None => None,
    };
    let mut transaction = registry.begin()?;
    transaction.admit(waking.id(), preserved)?;
    if let Some((id, body)) = explained {
        transaction.admit(id, body)?;
    }
    let finalized = transaction.finalize()?;
    // Only after the admission is durable. An index entry naming a record the
    // registry never accepted would send `record_terminal` to a digest that is
    // not there, and its fallback would find the same absence more slowly.
    admissions.remember(waking.waking(), waking.id());
    Ok(finalized)
}

/// Records the terminal fact of one attempt and, when that attempt determines
/// it, the Activation's semantic fate — atomically.
///
/// `fate` is `None` exactly when the attempt does not settle the Activation.
/// The `WakingResult` then records alone and the Activation stays unresolved,
/// which is the recorded state meaning *a terminal attempt was observed and
/// another may still be allowed*.
///
/// # Errors
///
/// Returns [`ExecutionRecordError::Group`] when the records would not describe
/// one truthful fact — decided before anything is preserved — and
/// [`ExecutionRecordError::Storage`] when the group could not become durable.
pub fn record_terminal<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    admissions: &WakingAdmissions,
    result: &WakingResult,
    fate: Option<&ActivationFate>,
) -> Result<Finalized, ExecutionRecordError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let (result_body, fate_body) =
        preserve_terminal(content, content, registry, admissions, result, fate)?;
    let mut transaction = registry.begin()?;
    transaction.admit(result.id(), result_body)?;
    if let (Some(fate), Some(body)) = (fate, fate_body) {
        transaction.admit(fate.id(), body)?;
    }
    Ok(transaction.finalize()?)
}

/// Checks a terminal group and preserves its bodies into `target`, after
/// every value it references is already there. `authority` is the store
/// whose admitted `Waking` authorizes the attempt.
///
/// The one implementation behind [`record_terminal`], which preserves into
/// the CAS, and [`stage_terminal`], which preserves into a fail-fast
/// member's private staging.
fn preserve_terminal<P, Q, R>(
    authority: &ContentStore<P>,
    target: &ContentStore<Q>,
    registry: &R,
    admissions: &WakingAdmissions,
    result: &WakingResult,
    fate: Option<&ActivationFate>,
) -> Result<(giwri_store::Preserved, Option<giwri_store::Preserved>), ExecutionRecordError>
where
    P: PhysicalObjectStore,
    Q: PhysicalObjectStore,
    R: RecordRegistry,
{
    let content = target;
    if let Some(fate) = fate {
        agree(result, fate)?;
    }

    // The attempt must have been launch-authorized: a terminal fact cannot
    // precede the Waking it is the outcome of. This is a read of the same
    // registry through the same trusted decode ordinary recovery uses — the
    // Waking is admitted before its result on the executor recording both — so
    // it needs no distributed coordination, only that the authorization it
    // names is present here and for the Activation it claims.
    authorize_attempt(authority, registry, admissions, result)?;

    // Every referenced value first — the result's and, when the attempt
    // settles the Activation, the resolution's. `Preserved` is unforgeable, so
    // a body that named content the store could not provide has no way to
    // reach the transaction below.
    let resolved_values = fate
        .and_then(ActivationFate::resolution)
        .map(ActivationResolution::referenced_values)
        .unwrap_or_default();
    let referenced = result
        .referenced_values()
        .into_iter()
        .chain(resolved_values);
    if let Some(absent) = first_absent(content, referenced)? {
        return Err(ExecutionRecordError::Storage(StoreError::new(
            absent.to_string(),
            giwri_store::StoreErrorKind::MissingContent,
        )));
    }

    let result_body = content.preserve(WakingResult::DOMAIN, &result.to_canonical_bytes())?;
    let fate_body = match fate {
        Some(fate) => Some(content.preserve(fate.domain(), &fate.to_canonical_bytes())?),
        None => None,
    };
    Ok((result_body, fate_body))
}

/// Checks one fail-fast member's terminal group exactly as
/// [`record_terminal`] does, and preserves its bodies into `staging` rather
/// than the CAS. Nothing is admitted: the group becomes authoritative only
/// through [`publish_staged_terminal`], once the member's settlement claim
/// has won, or through [`publish_staged_result`] when the attempt settles
/// nothing. Returns the identities of the bodies: the result's, and the
/// fate's when there is one.
///
/// # Errors
///
/// As [`record_terminal`].
pub fn stage_terminal<P, Q, R>(
    content: &ContentStore<P>,
    staging: &ContentStore<Q>,
    registry: &R,
    admissions: &WakingAdmissions,
    result: &WakingResult,
    fate: Option<&ActivationFate>,
) -> Result<(ContentDigest, Option<ContentDigest>), ExecutionRecordError>
where
    P: PhysicalObjectStore,
    Q: PhysicalObjectStore,
    R: RecordRegistry,
{
    let (result_body, fate_body) =
        preserve_terminal(content, staging, registry, admissions, result, fate)?;
    Ok((result_body.digest(), fate_body.map(|body| body.digest())))
}

/// Publishes a won settlement: every staged object is preserved into the
/// CAS, verified against the identity the claim bound, and then the bound
/// `WakingResult` and fate are admitted together.
///
/// Idempotent, because preservation converges and so does re-admitting an
/// identity with its own body: recovery repeats exactly this after a crash
/// at any point of it, and never decides anything new.
///
/// # Errors
///
/// A staged object that is missing or does not verify is refused with the
/// store's own vocabulary and nothing is admitted; such a settlement is held
/// for repair, never turned into a different result.
///
/// # Panics
///
/// Never: a [`crate::SettlementBinding`] stages both of its final bodies.
pub fn publish_staged_terminal<P, Q, R>(
    content: &ContentStore<P>,
    staging: &ContentStore<Q>,
    registry: &R,
    binding: &crate::SettlementBinding,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    Q: PhysicalObjectStore,
    R: RecordRegistry,
{
    publish_staged(
        content,
        staging,
        registry,
        binding.staged(),
        &[binding.result(), binding.fate()],
    )
}

/// Publishes the staged result of an attempt that leaves its member open:
/// every staged object, then the `WakingResult` alone.
///
/// Nothing durable claims it first, so a crash before its admission leaves
/// the Waking without a result, which is ambiguous like any other.
///
/// # Errors
///
/// As [`publish_staged_terminal`].
pub(crate) fn publish_staged_result<P, Q, R>(
    content: &ContentStore<P>,
    staging: &ContentStore<Q>,
    registry: &R,
    staged: &[ContentDigest],
    result: (RecordId, ContentDigest),
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    Q: PhysicalObjectStore,
    R: RecordRegistry,
{
    publish_staged(content, staging, registry, staged, &[result])
}

/// Preserves every object of `staged` into the CAS, verified, and then
/// admits `records`, whose bodies are among them, together.
fn publish_staged<P, Q, R>(
    content: &ContentStore<P>,
    staging: &ContentStore<Q>,
    registry: &R,
    staged: &[ContentDigest],
    records: &[(RecordId, ContentDigest)],
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    Q: PhysicalObjectStore,
    R: RecordRegistry,
{
    let mut bodies = Vec::with_capacity(records.len());
    for digest in staged {
        let bytes = staging.load(digest)?;
        let preserved = content.preserve(digest.domain(), &bytes)?;
        let admitted = records.iter().find(|(_, body)| *body == preserved.digest());
        bodies.extend(admitted.map(|(id, _)| (*id, preserved)));
    }
    assert_eq!(
        bodies.len(),
        records.len(),
        "every record's body is among the staged objects"
    );
    let mut transaction = registry.begin()?;
    for (id, body) in bodies {
        transaction.admit(id, body)?;
    }
    transaction.finalize()
}

/// The first value of `referenced` the store cannot produce, or `None` when it
/// can produce all of them.
///
/// The one place the preserve-before-record obligation of §"every body is
/// preserved before any identity is admitted" is *checked* for referenced
/// values, shared by every admission entry point that carries them rather than
/// copied into each. What each caller does with an absence is its own — a
/// terminal group answers with the store's own vocabulary for missing content,
/// a substitution group with the refusal that says the source was reclaimed
/// between the lookup and the admission — but *which* values must be present,
/// and how the question is asked, is one implementation.
pub(crate) fn first_absent<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    referenced: impl IntoIterator<Item = ContentDigest>,
) -> Result<Option<ContentDigest>, StoreError> {
    for value in referenced {
        if !content.contains(&value)? {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

/// Refuses a terminal fact whose attempt no admitted `Waking` authorizes, or
/// whose Activation the authorizing Waking disagrees with.
///
/// Composed from the ordinary trusted reads: a body is loaded through the CAS
/// read that verifies it against the identity that named it, then decoded
/// through the one decoder. Nothing is written.
///
/// *Which* bodies are read is the only thing [`WakingAdmissions`] changes. On a
/// hit it names the one record to read and the checks below run against that
/// body exactly as they run against an enumerated one; on a miss —
/// or on an entry storage no longer agrees with, which is a stale index and not
/// a refusal — [`RecordRegistry::enumerate`] lists the whole `Waking` family
/// and every body is read in turn, which is the answer that never depends on
/// what this process happens to remember.
fn authorize_attempt<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    admissions: &WakingAdmissions,
    result: &WakingResult,
) -> Result<(), ExecutionRecordError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    if let Some(record) = admissions.record_for(result.waking())
        && let Some(registered) = registry.lookup(record)?
        && let Some(answer) = authorized_by(content, &registered, result)?
    {
        return answer;
    }
    for registered in registry.enumerate(Some(RecordKind::Waking))? {
        if let Some(answer) = authorized_by(content, &registered, result)? {
            return answer;
        }
    }
    Err(ExecutionRecordError::Group(
        TerminalGroupError::UnauthorizedAttempt {
            attempt: result.waking(),
        },
    ))
}

/// Whether `registered` is the admission that authorized `result`.
///
/// `None` means it is some other attempt's Waking and the caller should keep
/// looking. `Some` is the whole answer: the authorization, or the refusal of a
/// terminal whose Waking names a different Activation.
///
/// One function, so that the indexed read and the enumerated read cannot apply
/// different checks to the same body. Every check here is about *this* body: it
/// is loaded through the CAS read that verifies it against the digest the
/// registry named, decoded through the one decoder, and refused if it states an
/// identity other than the key it was admitted under.
fn authorized_by<P>(
    content: &ContentStore<P>,
    registered: &giwri_store::RegisteredRecord,
    result: &WakingResult,
) -> Result<Option<Result<(), ExecutionRecordError>>, ExecutionRecordError>
where
    P: PhysicalObjectStore,
{
    let bytes = content.load(&registered.digest())?;
    let waking = Waking::decode(&bytes).map_err(|error| {
        ExecutionRecordError::Storage(StoreError::new(
            registered.id().to_string(),
            giwri_store::StoreErrorKind::MalformedTreeRecord(error.to_string()),
        ))
    })?;
    // A Waking authorizes only under the identity its own body states:
    // `record_waking` admits the body under `Waking::id`, so a registry key
    // pointing at a body stating another identity is corrupted or forged
    // authority, refused rather than read past.
    if waking.id() != registered.id() {
        return Ok(Some(Err(ExecutionRecordError::Storage(misadmitted(
            registered.id(),
            waking.id(),
        )))));
    }
    if waking.waking() != result.waking() {
        return Ok(None);
    }
    if waking.activation() != result.activation() {
        return Ok(Some(Err(ExecutionRecordError::Group(
            TerminalGroupError::MisauthorizedActivation {
                attempt: result.waking(),
                authorized: waking.activation(),
                claimed: result.activation(),
            },
        ))));
    }
    Ok(Some(Ok(())))
}

/// The located storage rejection for a record admitted under one identity
/// whose decoded body states another.
///
/// [`record_waking`] and [`record_terminal`] admit every body under the
/// identity the body itself states, so an admission whose body states a
/// different one is corrupted or forged history — named with the store's own
/// vocabulary for an identity pointed at the wrong body, never a skippable
/// entry.
pub(crate) fn misadmitted(admitted: RecordId, stated: RecordId) -> StoreError {
    StoreError::new(
        format!("{admitted} is admitted with a body that states {stated}"),
        giwri_store::StoreErrorKind::RecordIdentityConflict,
    )
}

/// Refuses a pairing in which the attempt fact and the Activation fact would
/// disagree.
fn agree(result: &WakingResult, fate: &ActivationFate) -> Result<(), TerminalGroupError> {
    if result.activation() != fate.activation() {
        return Err(TerminalGroupError::DivergentActivation {
            result: result.activation(),
            fate: fate.activation(),
        });
    }
    if result.classification().disposition() != fate.disposition() {
        return Err(TerminalGroupError::DivergentDisposition {
            classified: result.classification().disposition(),
            fate: fate.disposition(),
        });
    }
    if let ActivationFate::Resolved(resolution) = fate
        && resolution.basis() != Basis::Waking(result.waking())
    {
        return Err(TerminalGroupError::DivergentBasis {
            result: result.waking(),
            basis: resolution.basis(),
        });
    }
    if let ActivationFate::Resolved(resolution) = fate
        && let Some(selection) = resolution.outcome_selection()
    {
        let AttemptOutcome::Ended(giwri_sandbox::TerminalOutcome::Exited { code }) =
            result.outcome()
        else {
            return Err(TerminalGroupError::OutcomeSelectionRequiresExit {
                resolution: resolution.id(),
            });
        };
        match selection {
            OutcomeSelectionEvidence::Exit { exit_code } if exit_code != *code => {
                return Err(TerminalGroupError::ExitSelectionCodeMismatch {
                    resolution: resolution.id(),
                    expected: exit_code,
                    actual: *code,
                });
            }
            OutcomeSelectionEvidence::Value if *code != 0 => {
                return Err(TerminalGroupError::ValueSelectionRequiresZeroExit {
                    resolution: resolution.id(),
                    actual: *code,
                });
            }
            OutcomeSelectionEvidence::Exit { .. } | OutcomeSelectionEvidence::Value => {}
        }
    }
    Ok(())
}
