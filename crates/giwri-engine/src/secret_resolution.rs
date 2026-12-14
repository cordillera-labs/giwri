//! Engine-private secret resolution, its delivery into a payload, and the
//! non-secret provenance that survives it.
//!
//! `docs/runtime-environment-and-secret-semantics.md` §8.1 draws the authority
//! boundary this module implements:
//!
//! > Secret providers and provider credentials remain engine/executor
//! > authority. Workflow code receives only the selected delivered secret
//! > value, never authority to query arbitrary secrets.
//!
//! and §8.2 fixes when it may be crossed:
//!
//! > Payload-secret resolution/delivery must occur **after durable Waking
//! > authorization and before payload launch**.
//!
//! # The timing law is a type, not a convention
//!
//! [`SecretSource::resolve`] takes a [`SecretAuthority`], and a
//! `SecretAuthority` exists only where a [`giwri_store::Finalized`] names the
//! Waking it is authority for. Resolution therefore *cannot* be performed
//! before the Waking is durable — not because this module remembers to do it in
//! the right order, but because the value that permits resolution cannot be
//! constructed before the admission that justifies it. This is deliberately the
//! same shape as [`crate::ProviderAuthority`], which does the same job one
//! layer down for provider credentials; §8.1 keeps the two distinct:
//!
//! > Runtime provider credentials after RuntimeResolution authority; payload
//! > secrets after Waking authority.
//!
//! # And "only for declared requirements" is a lookup, not a filter
//!
//! [`resolve_runtime_secrets`] iterates the pinned Runtime definition's own
//! requirements, and [`resolve_declared_secret`] answers
//! [`SecretUnresolved::Undeclared`] for anything else. A source configured to
//! answer for a credential the Runtime never required is therefore never asked
//! — there is no path through this module that reaches a source for an
//! undeclared reference, so least authority is a property of the traversal
//! rather than of a check that could be forgotten.
//!
//! # What leaves this module, and what cannot
//!
//! A resolved value lives in [`SecretValue`], whose [`std::fmt::Debug`] renders
//! a placeholder and which has no [`std::fmt::Display`], no serialization, and
//! no digest. The only way to read one is [`SecretValue::expose_for_delivery`],
//! whose name is the documentation: it exists so the value can be written into
//! a process environment or an ephemeral file, and nowhere else.
//!
//! Everything durable comes from [`SecretDeliveryProvenance`], which §8.3
//! defines by what it may and may not retain. It carries the requirement name,
//! the delivery class and its authored target name, the source class, whether
//! resolution succeeded, and the cleanup outcome. It carries no secret bytes
//! and — deliberately — no digest of them either:
//!
//! > Hashing a secret is not automatically secret-safe: low-entropy values may
//! > become offline-guessable, and stable hashes can create tracking
//! > identifiers.

use crate::exec_records::CleanupOutcome;
use crate::process_environment::InvocationEnvironmentSelection;
use crate::record_encoding::{BodyReader, RecordDecodeError, member};
use crate::secret_placement::{
    EphemeralSecretDirectory, sandbox_facility_root, sandbox_secret_path,
};
use giwri_domain::CanonicalJson;
use giwri_domain::RecordId;
use giwri_grammar::{Name, SecretDelivery, SecretRequirement, ViewPath};
use giwri_ritual::EffectiveRuntime;
use giwri_sandbox::{DeliveredSecret, SecretDelivery as SandboxSecretDelivery};
use giwri_store::Finalized;
use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::PathBuf;
use zeroize::{Zeroize as _, ZeroizeOnDrop, Zeroizing};

/// One resolved secret value, on its way from an engine-private source into
/// exactly one payload.
///
/// It is deliberately inert: it renders as a placeholder, has no `Display`, no
/// canonical form, and no digest. [`Self::expose_for_delivery`] is the only
/// exit, and the only two callers it exists for are the environment adapter and
/// the ephemeral-file adapter.
#[derive(PartialEq, Eq)]
pub struct SecretValue(Zeroizing<Vec<u8>>);

// Its only field is `Zeroizing`, so dropping this wrapper retains the same
// volatile clear and compiler fence guarantee.
impl ZeroizeOnDrop for SecretValue {}

// clone-accepted: owner-decision: the zeroizing string-to-bytes constructor is the same as giwri-sandbox's DeliveredSecret::new; giwri-engine already depends on giwri-sandbox, so the question is whether a resolved secret and a delivered secret should be one type or share a secret-bytes primitive across that boundary
impl SecretValue {
    /// The value a source resolved.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        let mut source = value.into();
        let mut bytes = Vec::with_capacity(source.len());
        bytes.extend_from_slice(source.as_bytes());
        source.zeroize();
        Self(Zeroizing::new(bytes))
    }

    /// The value itself, for the delivery adapter that is about to place it in
    /// a process environment or an ephemeral file.
    ///
    /// Nothing else may call this. It is not a getter: reading a secret out of
    /// this type is exactly the act §8.3 forbids everywhere except delivery.
    ///
    /// # Panics
    ///
    /// Never: [`Self::new`] copies only valid UTF-8 and this buffer is not
    /// mutated before its zeroizing destructor runs.
    #[must_use]
    pub fn expose_for_delivery(&self) -> &str {
        // `new` copies from a valid Rust string and this byte buffer is never
        // mutated until its zeroizing destructor runs.
        std::str::from_utf8(&self.0).expect("a SecretValue always contains UTF-8")
    }
}

impl fmt::Debug for SecretValue {
    /// Renders a placeholder.
    ///
    /// A `Debug` that rendered the value would put credentials into every
    /// panic message, every `dbg!`, and every derived `Debug` of anything
    /// holding one. This is the single place that has to be right for all of
    /// them.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretValue(<redacted>)")
    }
}

/// The authority to resolve one Waking's declared payload secrets.
///
/// It exists only where a [`Finalized`] names the Waking admission that
/// authorized the attempt, which is §8.2's ordering law expressed as a type:
/// resolving a secret may itself be externally observable or audited by the
/// secret provider, so GIWRI does not perform that access for an execution
/// attempt with no authoritative Waking identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecretAuthority {
    waking: RecordId,
}

impl SecretAuthority {
    /// The authority `admitted` grants for the payload secrets of `waking`.
    ///
    /// The token is not sufficient merely because *something* finalized: the
    /// exact `waking` must appear among the admissions the token proves
    /// durable, exactly as [`crate::ProviderAuthority`] requires of its
    /// resolution one layer down. A mismatch is an internal invariant
    /// violation — a caller pairing the wrong transaction's proof with a
    /// Waking is a bug, not a runtime condition — and cannot yield a secret
    /// authority value.
    ///
    /// # Panics
    ///
    /// Panics when `admitted` does not prove `waking`'s own admission; see
    /// above — this is an internal invariant, never a runtime condition.
    #[must_use]
    pub fn granted(admitted: &Finalized, waking: RecordId) -> Self {
        assert!(
            admitted
                .admitted()
                .iter()
                .any(|record| record.id() == waking),
            "SecretAuthority requires the exact Waking admission"
        );
        Self { waking }
    }

    /// The durable Waking these secrets are resolved for.
    #[must_use]
    pub const fn waking(&self) -> RecordId {
        self.waking
    }
}

/// Why one declared secret could not be resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretUnresolved {
    /// The Runtime this Waking executes under declares no such requirement, so
    /// there is nothing the engine is authorized to resolve. This is the shape
    /// least authority takes: a payload does not acquire a credential by naming
    /// one.
    Undeclared,
    /// The engine holds no explicit selection for this reference. A source
    /// never guesses: an unconfigured requirement is unresolved, not searched
    /// for.
    Unconfigured,
    /// The explicitly selected source held no value.
    Absent,
}

impl SecretUnresolved {
    /// The stable keyword this reason is reported as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Undeclared => "undeclared",
            Self::Unconfigured => "unconfigured",
            Self::Absent => "absent",
        }
    }
}

impl fmt::Display for SecretUnresolved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Undeclared => f.write_str(
                "the selected Runtime declares no such secret requirement, and a payload does not acquire a credential by naming one",
            ),
            Self::Unconfigured => f.write_str(
                "no engine-private source selection is configured for this secret requirement",
            ),
            Self::Absent => {
                f.write_str("the explicitly selected engine-private source held no value")
            }
        }
    }
}

/// One declared requirement that could not be resolved, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretResolutionFailure {
    reference: Name,
    reason: SecretUnresolved,
}

impl SecretResolutionFailure {
    /// The requirement that failed.
    #[must_use]
    pub const fn reference(&self) -> &Name {
        &self.reference
    }

    /// Why it failed.
    #[must_use]
    pub const fn reason(&self) -> SecretUnresolved {
        self.reason
    }
}

impl fmt::Display for SecretResolutionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "secret '{}' is unresolved: {}",
            self.reference, self.reason
        )
    }
}

impl std::error::Error for SecretResolutionFailure {}

/// One engine-private secret source: the narrow interface GIWRI resolves a
/// declared requirement through.
///
/// A source answers for exactly the references it was explicitly configured
/// for. It is never handed a Runtime, a graph, or a workflow value, and it is
/// never asked to enumerate anything — §8.1 gives workflow code "only the
/// selected delivered secret value, never authority to query arbitrary
/// secrets", and a source that could be asked for an arbitrary reference would
/// be that authority sitting one call away.
///
/// One source may resolve different declared references concurrently when
/// independent Awakenings are in flight.
pub trait SecretSource: Sync {
    /// This source's stable class, recorded as non-secret provenance.
    fn class(&self) -> &'static str;

    /// Resolves `reference`, under the authority of a durable Waking.
    ///
    /// # Errors
    ///
    /// Returns [`SecretUnresolved`] when this source is not configured for
    /// `reference` or holds no value for it.
    fn resolve(
        &self,
        authority: &SecretAuthority,
        reference: &Name,
    ) -> Result<SecretValue, SecretUnresolved>;
}

/// The minimal V1 secret source: an explicitly configured, one-variable-at-a-
/// time read of the process environment GIWRI itself was invoked with.
///
/// Every reference it can answer for was named, individually, when the source
/// was built, and each is bound to exactly one
/// [`InvocationEnvironmentSelection`] — R4's narrow read seam, which "names
/// exactly one variable and reads exactly that one". There is no ambient
/// inheritance anywhere in this path: a reference with no selection is
/// [`SecretUnresolved::Unconfigured`], never a search of the environment for
/// something plausibly named.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InvocationSecretSource {
    selections: BTreeMap<Name, InvocationEnvironmentSelection>,
}

impl InvocationSecretSource {
    /// The source that can answer for nothing at all.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The same empty source, constructible in a constant.
    ///
    /// An executor given no source resolves through one of these, so it has to
    /// exist without a heap allocation at start-up. It answers exactly as
    /// [`Self::new`] does, because it *is* the same source: no selection is
    /// configured, so every reference is
    /// [`SecretUnresolved::Unconfigured`].
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            selections: BTreeMap::new(),
        }
    }

    /// The same source, additionally able to answer for `reference` by reading
    /// `selection`.
    #[must_use]
    pub fn selecting(mut self, reference: Name, selection: InvocationEnvironmentSelection) -> Self {
        self.selections.insert(reference, selection);
        self
    }

    /// The one selection configured for `reference`, or `None`.
    #[must_use]
    pub fn selection(&self, reference: &Name) -> Option<&InvocationEnvironmentSelection> {
        self.selections.get(reference)
    }
}

impl SecretSource for InvocationSecretSource {
    fn class(&self) -> &'static str {
        "invocation-environment"
    }

    fn resolve(
        &self,
        authority: &SecretAuthority,
        reference: &Name,
    ) -> Result<SecretValue, SecretUnresolved> {
        // The authority is the precondition of the call rather than an input to
        // the lookup: holding one is what makes reading a credential
        // permissible at all, and this restates that it was required.
        let _ = authority.waking();
        let selection = self
            .selections
            .get(reference)
            .ok_or(SecretUnresolved::Unconfigured)?;
        selection
            .read()
            .map_or(Err(SecretUnresolved::Absent), |value| {
                Ok(SecretValue::new(value))
            })
    }
}

/// Resolves exactly `reference`, and only if the pinned Runtime requires it.
///
/// # Errors
///
/// Returns [`SecretResolutionFailure`] when `runtime` declares no such
/// requirement, or when the source could not supply it.
pub fn resolve_declared_secret<S: SecretSource + ?Sized>(
    authority: &SecretAuthority,
    runtime: EffectiveRuntime<'_>,
    source: &S,
    reference: &Name,
) -> Result<SecretValue, SecretResolutionFailure> {
    // The declaration check precedes the source, so an undeclared reference is
    // never even presented to an engine-private source.
    if runtime.definition().secret(reference).is_none() {
        return Err(SecretResolutionFailure {
            reference: reference.clone(),
            reason: SecretUnresolved::Undeclared,
        });
    }
    source
        .resolve(authority, reference)
        .map_err(|reason| SecretResolutionFailure {
            reference: reference.clone(),
            reason,
        })
}

/// Every secret `required` names, resolved through `source`.
///
/// The traversal is over the requirement list the *plan* carries, so a source
/// configured for anything else is never asked for it. The plan's list is the
/// pinned Runtime's own, derived once when the plan was built; taking it here
/// rather than re-reading the definition keeps one statement of what this
/// attempt requires, which is also the statement the exact-reuse key is
/// computed over — two readings could disagree about what was asked for, and
/// a key that disagreed would describe a program nobody ran.
///
/// # Errors
///
/// Returns the first [`SecretResolutionFailure`] encountered. §8.2 makes this a
/// pre-launch failure: the payload never launched, and the Waking outcome is
/// known rather than ambiguous.
pub fn resolve_runtime_secrets<S: SecretSource + ?Sized>(
    authority: &SecretAuthority,
    runtime: EffectiveRuntime<'_>,
    required: &[SecretRequirement],
    source: &S,
) -> Result<ResolvedSecrets, SecretResolutionFailure> {
    let mut entries = Vec::new();
    for requirement in required {
        let value = resolve_declared_secret(authority, runtime, source, &requirement.reference)?;
        entries.push((requirement.clone(), value));
    }
    Ok(ResolvedSecrets {
        entries,
        source: source.class(),
    })
}

/// Every declared secret of one Waking, resolved and not yet delivered.
#[derive(Debug)]
pub struct ResolvedSecrets {
    entries: Vec<(SecretRequirement, SecretValue)>,
    source: &'static str,
}

impl ResolvedSecrets {
    /// How many requirements were resolved.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the Runtime required nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether any resolved requirement is delivered as an ephemeral file, and
    /// therefore needs a placement to be delivered into.
    #[must_use]
    pub fn needs_ephemeral_directory(&self) -> bool {
        self.entries
            .iter()
            .any(|(requirement, _)| matches!(requirement.delivery, SecretDelivery::File(_)))
    }

    /// The non-secret provenance of the resolution alone, before delivery.
    #[must_use]
    pub fn provenance(&self) -> SecretDeliveryProvenance {
        SecretDeliveryProvenance {
            secrets: self
                .entries
                .iter()
                .map(|(requirement, _)| SecretProvenance::of(requirement, self.source))
                .collect(),
            cleanup: None,
        }
    }
}

/// Why a resolved secret could not be delivered into the payload.
#[derive(Debug)]
pub enum DeliveryFailure {
    /// A requirement is delivered as an ephemeral file and no placement was
    /// supplied. §8.0 makes the directory GIWRI's to create; a caller that did
    /// not create one has not chosen a worse placement, it has chosen none.
    NoPlacement(Name),
    /// The filesystem refused the ephemeral file.
    Unwritable { reference: Name, source: io::Error },
    /// A declared file name has no in-sandbox path, which is the one thing a
    /// sandboxed delivery can still refuse: it writes nothing itself.
    Unnameable {
        /// The requirement whose file could not be named.
        reference: Name,
        /// Why the name has no execution-view spelling.
        detail: String,
    },
}

impl fmt::Display for DeliveryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPlacement(reference) => write!(
                f,
                "secret '{reference}' is delivered as an ephemeral file and no secret directory was established"
            ),
            Self::Unwritable { reference, source } => {
                write!(f, "secret '{reference}' could not be written: {source}")
            }
            Self::Unnameable { reference, detail } => write!(
                f,
                "secret '{reference}' has no in-sandbox path for its declared file name: {detail}"
            ),
        }
    }
}

impl DeliveryFailure {
    /// The requirement that could not be delivered.
    #[must_use]
    pub const fn reference(&self) -> &Name {
        match self {
            Self::NoPlacement(reference)
            | Self::Unwritable { reference, .. }
            | Self::Unnameable { reference, .. } => reference,
        }
    }
}

impl std::error::Error for DeliveryFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoPlacement(_) | Self::Unnameable { .. } => None,
            Self::Unwritable { source, .. } => Some(source),
        }
    }
}

/// A delivery that was refused, with the provenance the attempt had already
/// established when it was.
///
/// §8.3 retains "whether resolution/delivery succeeded" as a durable fact about
/// every declared requirement, and a refusal is exactly when that fact is worth
/// the most: it is the record that says which credential the payload never
/// received. Returning the failure alone would discard it — both the entries
/// for requirements already delivered before the refusal and the entry naming
/// the requirement that caused it — leaving the terminal record silent about
/// secrets it has plenty to say about.
#[derive(Debug)]
pub struct DeliveryRefusal {
    failure: DeliveryFailure,
    provenance: SecretDeliveryProvenance,
}

impl DeliveryRefusal {
    /// Why the delivery was refused.
    #[must_use]
    pub const fn failure(&self) -> &DeliveryFailure {
        &self.failure
    }

    /// The requirement the refusal belongs to.
    #[must_use]
    pub const fn reference(&self) -> &Name {
        self.failure.reference()
    }

    /// What the attempt established about every declared requirement before it
    /// was refused, including the one that refused it.
    #[must_use]
    pub fn provenance(&self) -> &SecretDeliveryProvenance {
        &self.provenance
    }

    /// Takes the provenance for a terminal record to keep.
    #[must_use]
    pub fn into_provenance(self) -> SecretDeliveryProvenance {
        self.provenance
    }
}

impl fmt::Display for DeliveryRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.failure.fmt(f)
    }
}

impl std::error::Error for DeliveryRefusal {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        std::error::Error::source(&self.failure)
    }
}

/// The refusal one delivery adapter reports, carrying what the attempt had
/// already established.
///
/// Both adapters build it the same way and neither decides the shape: the
/// entries pushed before the refusal, then the refusing requirement recorded as
/// the one that was not delivered.
fn refusal(
    failure: DeliveryFailure,
    delivered: &[SecretProvenance],
    refusing: &SecretRequirement,
    source: &'static str,
) -> DeliveryRefusal {
    let mut secrets = delivered.to_vec();
    secrets.push(SecretProvenance::unresolved(refusing, source));
    DeliveryRefusal {
        failure,
        provenance: SecretDeliveryProvenance {
            secrets,
            cleanup: None,
        },
    }
}

/// Delivers every resolved secret through its declared adapter.
///
/// Environment deliveries become a contribution the launch path merges into the
/// payload's process environment; file deliveries are written into `placement`,
/// which §8.0 requires to be a GIWRI-created owner-only directory outside every
/// declared scope and outside the project and engine-private roots.
///
/// # Errors
///
/// Returns [`DeliveryFailure`] when a file delivery has no placement to land
/// in, or when the filesystem refuses it.
pub fn deliver_secrets(
    resolved: ResolvedSecrets,
    placement: Option<&EphemeralSecretDirectory>,
) -> Result<DeliveredSecrets, DeliveryRefusal> {
    let mut environment = BTreeMap::new();
    let mut files = BTreeMap::new();
    let mut secrets = Vec::new();
    for (requirement, value) in resolved.entries {
        let refused = |failure, secrets: &[SecretProvenance], requirement: &SecretRequirement| {
            refusal(failure, secrets, requirement, resolved.source)
        };
        match &requirement.delivery {
            SecretDelivery::Environment(variable) => {
                environment.insert(
                    variable.as_str().to_owned(),
                    Zeroizing::new(value.expose_for_delivery().to_owned()),
                );
            }
            SecretDelivery::File(file) => {
                let placement = placement.ok_or_else(|| {
                    refused(
                        DeliveryFailure::NoPlacement(requirement.reference.clone()),
                        &secrets,
                        &requirement,
                    )
                })?;
                let path = placement.place(file, &value).map_err(|source| {
                    refused(
                        DeliveryFailure::Unwritable {
                            reference: requirement.reference.clone(),
                            source,
                        },
                        &secrets,
                        &requirement,
                    )
                })?;
                files.insert(requirement.reference.clone(), path);
            }
        }
        secrets.push(SecretProvenance::of(&requirement, resolved.source));
    }
    Ok(DeliveredSecrets {
        environment,
        files,
        provenance: SecretDeliveryProvenance {
            secrets,
            cleanup: None,
        },
    })
}

/// Delivers every resolved secret into a sandboxed realization's own private
/// facility, without any of it touching the host filesystem.
///
/// This is §8.0's sandboxed placement, and it is a different operation from
/// [`deliver_secrets`] rather than a parameter of it: there is no engine-side
/// write at all. The values are handed to `giwri-sandbox` as part of the
/// specification, and the helper writes them onto a `tmpfs` that exists only
/// inside the Waking's mount namespace — so the file "never touches the host
/// filesystem" and "dies with the mount namespace, needing no separate deletion
/// step to be correct".
///
/// Because nothing is written here, nothing here can fail on a filesystem. The
/// one refusal left is a file name with no execution-view spelling.
///
/// # Errors
///
/// Returns [`DeliveryFailure::Unnameable`] when a declared file name has no
/// in-sandbox path.
pub fn deliver_secrets_into_sandbox(
    resolved: ResolvedSecrets,
) -> Result<SandboxDeliveredSecrets, DeliveryRefusal> {
    let mut environment = BTreeMap::new();
    let mut files = BTreeMap::new();
    let mut paths = BTreeMap::new();
    let mut secrets = Vec::new();
    for (requirement, value) in resolved.entries {
        match &requirement.delivery {
            SecretDelivery::Environment(variable) => {
                environment.insert(
                    variable.as_str().to_owned(),
                    DeliveredSecret::new(value.expose_for_delivery()),
                );
            }
            SecretDelivery::File(file) => {
                let path = sandbox_secret_path(file).map_err(|source| {
                    refusal(
                        DeliveryFailure::Unnameable {
                            reference: requirement.reference.clone(),
                            detail: source.to_string(),
                        },
                        &secrets,
                        &requirement,
                        resolved.source,
                    )
                })?;
                files.insert(
                    file.as_str().to_owned(),
                    DeliveredSecret::new(value.expose_for_delivery()),
                );
                paths.insert(requirement.reference.clone(), path);
            }
        }
        secrets.push(SecretProvenance::of(&requirement, resolved.source));
    }
    Ok(SandboxDeliveredSecrets {
        delivery: SandboxSecretDelivery::none()
            .into_facility(sandbox_facility_root(), files)
            .telling(environment),
        paths,
        provenance: SecretDeliveryProvenance {
            secrets,
            // The facility is the removal: it exists only inside a mount
            // namespace that collapses with the Waking, so there is no state
            // left to remove and the record says so rather than promising a
            // deletion step that never runs.
            cleanup: Some(CleanupOutcome::Removed),
        },
    })
}

/// Everything one sandboxed Waking's declared secrets became.
#[derive(Debug)]
pub struct SandboxDeliveredSecrets {
    delivery: SandboxSecretDelivery,
    paths: BTreeMap<Name, ViewPath>,
    provenance: SecretDeliveryProvenance,
}

impl SandboxDeliveredSecrets {
    /// The delivery the launch path hands to the sandbox specification.
    #[must_use]
    pub const fn delivery(&self) -> &SandboxSecretDelivery {
        &self.delivery
    }

    /// Where each file-delivered secret will be, as the payload sees it.
    #[must_use]
    pub const fn paths(&self) -> &BTreeMap<Name, ViewPath> {
        &self.paths
    }

    /// The non-secret provenance the `WakingResult` records.
    #[must_use]
    pub const fn provenance(&self) -> &SecretDeliveryProvenance {
        &self.provenance
    }
}

/// Everything one Waking's declared secrets became: an environment
/// contribution, the ephemeral files that were written, and the non-secret
/// provenance of both.
#[derive(Debug)]
pub struct DeliveredSecrets {
    environment: BTreeMap<String, Zeroizing<String>>,
    files: BTreeMap<Name, PathBuf>,
    provenance: SecretDeliveryProvenance,
}

impl DeliveredSecrets {
    /// The process-environment contribution the launch path merges in.
    ///
    /// This is a delivery exit in the same sense
    /// [`SecretValue::expose_for_delivery`] is, and it is deliberately separate
    /// from [`crate::EffectiveEnvironment`]: that map is the composed
    /// *non-secret* environment, and merging secrets into it would put
    /// credentials into a value built to be explained and retained.
    #[must_use]
    pub const fn process_environment_contribution(&self) -> &BTreeMap<String, Zeroizing<String>> {
        &self.environment
    }

    /// Where each file-delivered secret was written.
    #[must_use]
    pub const fn files(&self) -> &BTreeMap<Name, PathBuf> {
        &self.files
    }

    /// The non-secret provenance R6 persists.
    #[must_use]
    pub const fn provenance(&self) -> &SecretDeliveryProvenance {
        &self.provenance
    }

    /// The same provenance, stating `cleanup` as the recorded removal outcome
    /// of the ephemeral delivery state.
    #[must_use]
    pub fn provenance_after(&self, cleanup: CleanupOutcome) -> SecretDeliveryProvenance {
        self.provenance.clone().with_cleanup(cleanup)
    }
}

/// One requirement's non-secret provenance: what was required, how it was
/// delivered, from which class of source, and whether it was resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretProvenance {
    reference: Name,
    delivery: &'static str,
    target: String,
    source: &'static str,
    resolved: bool,
}

impl SecretProvenance {
    fn of(requirement: &SecretRequirement, source: &'static str) -> Self {
        Self {
            reference: requirement.reference.clone(),
            delivery: requirement.delivery.keyword(),
            target: requirement.delivery.target().to_owned(),
            source,
            resolved: true,
        }
    }

    /// The provenance of a requirement that was *not* resolved, which §8.3
    /// retains exactly as it retains a successful one: "whether
    /// resolution/delivery succeeded" is a durable fact.
    #[must_use]
    pub fn unresolved(requirement: &SecretRequirement, source: &'static str) -> Self {
        Self {
            resolved: false,
            ..Self::of(requirement, source)
        }
    }

    /// Which secret was required.
    #[must_use]
    pub const fn reference(&self) -> &Name {
        &self.reference
    }

    /// The delivery adapter's keyword.
    #[must_use]
    pub const fn delivery(&self) -> &'static str {
        self.delivery
    }

    /// The authored destination name — a variable name or a file name, never a
    /// value.
    #[must_use]
    pub fn target(&self) -> &str {
        &self.target
    }

    /// The class of engine-private source consulted.
    #[must_use]
    pub const fn source(&self) -> &'static str {
        self.source
    }

    /// Whether the requirement was resolved and delivered.
    #[must_use]
    pub const fn resolved(&self) -> bool {
        self.resolved
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("delivery", CanonicalJson::string(self.delivery)),
            member("ref", CanonicalJson::string(self.reference.as_str())),
            member("resolved", CanonicalJson::boolean(self.resolved)),
            member("source", CanonicalJson::string(self.source)),
            member("target", CanonicalJson::string(&self.target)),
        ])
    }
}

/// The complete non-secret provenance of one Waking's secret requirements and
/// their ephemeral delivery state.
///
/// This is the value R6 persists. Everything §8.3 permits is here; nothing it
/// forbids can be — there is no member for a secret value, and deliberately
/// none for a digest of one either.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecretDeliveryProvenance {
    secrets: Vec<SecretProvenance>,
    cleanup: Option<CleanupOutcome>,
}

impl SecretDeliveryProvenance {
    /// The provenance of exactly `secrets`, with no cleanup outcome yet.
    #[must_use]
    pub fn of(secrets: Vec<SecretProvenance>) -> Self {
        Self {
            secrets,
            cleanup: None,
        }
    }

    /// The same provenance, stating `cleanup`.
    #[must_use]
    pub fn with_cleanup(mut self, cleanup: CleanupOutcome) -> Self {
        self.cleanup = Some(cleanup);
        self
    }

    /// Each requirement's provenance.
    #[must_use]
    pub fn secrets(&self) -> &[SecretProvenance] {
        &self.secrets
    }

    /// The recorded removal outcome of the ephemeral delivery state, or `None`
    /// when there was none to remove.
    #[must_use]
    pub const fn cleanup(&self) -> Option<&CleanupOutcome> {
        self.cleanup.as_ref()
    }

    /// The canonical value R6 embeds in a durable record.
    ///
    /// Requirements are ordered by their canonical bytes, so authored order is
    /// not recorded content, exactly as it is not in the Runtime definition
    /// this provenance explains.
    #[must_use]
    pub fn to_canonical_value(&self) -> CanonicalJson {
        let mut secrets: Vec<CanonicalJson> = self
            .secrets
            .iter()
            .map(SecretProvenance::to_canonical_value)
            .collect();
        secrets.sort_by_key(CanonicalJson::to_canonical_bytes);
        let mut members = vec![member("secret", CanonicalJson::array(secrets))];
        if let Some(cleanup) = &self.cleanup {
            let mut cleanup_members =
                vec![member("outcome", CanonicalJson::string(cleanup.keyword()))];
            if let Some(detail) = cleanup.failure() {
                cleanup_members.push(member("detail", CanonicalJson::string(detail)));
            }
            members.push(member(
                "cleanup",
                CanonicalJson::object_of_distinct_members(cleanup_members),
            ));
        }
        CanonicalJson::object_of_distinct_members(members)
    }
}

/// One requirement's provenance, exactly as a recorded `WakingResult` states
/// it.
///
/// Deliberately distinct from [`SecretProvenance`] rather than reused for
/// reading: a live resolution's `delivery`/`source` are always `&'static str`
/// literals an in-process [`SecretSource`]/[`giwri_grammar::SecretDelivery`]
/// supplied, and a recorded body can only ever state what those literals
/// *were*, as owned text read back from storage — the same reason
/// [`crate::RecordedSlot`] is not a [`crate::SlotObservation`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedSecretProvenance {
    reference: Name,
    delivery: String,
    target: String,
    source: String,
    resolved: bool,
}

impl RecordedSecretProvenance {
    /// Which secret was required.
    #[must_use]
    pub const fn reference(&self) -> &Name {
        &self.reference
    }

    /// The recorded delivery adapter keyword (`env`/`file`).
    #[must_use]
    pub fn delivery(&self) -> &str {
        &self.delivery
    }

    /// The recorded authored destination name — a variable name or a file
    /// name, never a value.
    #[must_use]
    pub fn target(&self) -> &str {
        &self.target
    }

    /// The recorded class of engine-private source consulted.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Whether the requirement was resolved and delivered.
    #[must_use]
    pub const fn resolved(&self) -> bool {
        self.resolved
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            reference: reader.named("ref", |value| Name::new(value).ok())?,
            delivery: reader.text("delivery")?.to_owned(),
            target: reader.text("target")?.to_owned(),
            source: reader.text("source")?.to_owned(),
            resolved: reader.boolean("resolved")?,
        })
    }
}

/// The complete non-secret provenance of one Waking's secret requirements and
/// their ephemeral delivery state, exactly as a recorded `WakingResult`
/// states it.
///
/// The read half of [`SecretDeliveryProvenance::to_canonical_value`], kept
/// beside it for that reason; [`CleanupOutcome::decode`] is reused rather
/// than restated, because the `cleanup` member is written in exactly that
/// shape.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordedSecretDelivery {
    secrets: Vec<RecordedSecretProvenance>,
    cleanup: Option<CleanupOutcome>,
}

impl RecordedSecretDelivery {
    /// Each requirement's recorded provenance.
    #[must_use]
    pub fn secrets(&self) -> &[RecordedSecretProvenance] {
        &self.secrets
    }

    /// The recorded removal outcome of the ephemeral delivery state, or
    /// `None` when there was none to remove.
    #[must_use]
    pub const fn cleanup(&self) -> Option<&CleanupOutcome> {
        self.cleanup.as_ref()
    }

    /// The `secret_delivery` member one recorded `WakingResult` body states.
    ///
    /// `pub(crate)` because [`BodyReader`] is itself crate-private: the public
    /// read path is [`crate::WakingResultEvidence::decode`], which opens the
    /// member and calls this.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let secrets = reader
            .array("secret")?
            .iter()
            .map(|item| BodyReader::item("secret", item, RecordedSecretProvenance::decode))
            .collect::<Result<Vec<_>, _>>()?;
        let cleanup = match reader.optional_member("cleanup") {
            Some(value) => Some(BodyReader::item("cleanup", value, CleanupOutcome::decode)?),
            None => None,
        };
        Ok(Self { secrets, cleanup })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec_records::Waking;
    use crate::secret_placement::{EphemeralSecretDirectory, PlacementBoundary};
    use giwri_domain::{DigestDomain, RecordKind};
    use giwri_grammar::ConsumerRitualDocument;
    use giwri_ritual::{
        ValidatedConsumerRitual, effective_runtime, normalized_consumer_ritual_record,
        runtime_definition_identity,
    };
    use giwri_store::AssumedDurable;
    use giwri_store::{
        ContentStore, LocalObjectStore, MemoryObjectStore, MemoryRecordRegistry, RecordRegistry,
        RecordTransaction,
    };
    use std::fs;
    use tempfile::tempdir;
    use zeroize::ZeroizeOnDrop;

    #[test]
    fn secret_values_zeroize_on_drop_and_never_overallocate() {
        fn requires_zeroize_on_drop<T: ZeroizeOnDrop>(_: &T) {}

        let value = SecretValue::new("credential");
        requires_zeroize_on_drop(&value);
        assert_eq!(value.0.capacity(), value.0.len());
    }

    /// The one variable these tests read a fixture credential from. Cargo sets
    /// it for every test binary it runs, so this is a real read of the real
    /// invoking environment rather than a value the test fabricated — reading
    /// is safe in the 2024 edition, and only *mutating* the process
    /// environment is `unsafe`, which this workspace forbids outright.
    const FIXTURE_VARIABLE: &str = "CARGO_PKG_NAME";

    fn fixture_plaintext() -> String {
        std::env::var(FIXTURE_VARIABLE).expect("cargo sets this for every test binary")
    }

    fn name(text: &str) -> Name {
        Name::new(text).expect("a canonical fixture name")
    }

    fn document(secrets: &str) -> ConsumerRitualDocument {
        let text = format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\ndefault-runtime = \"agent\"\n\
             name = \"r\"\nentries = [\"only\"]\n[ritual.runtime.agent]\n{secrets}\
             [ritual.summon.only]\ncommand = [\"true\"]\n",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        );
        ConsumerRitualDocument::parse(&text).expect("the fixture must parse")
    }

    fn graph(secrets: &str) -> ValidatedConsumerRitual {
        ValidatedConsumerRitual::validate(document(secrets).into_plain().unwrap())
            .expect("the fixture must validate")
    }

    /// One durable admission, and the authority it grants.
    ///
    /// The [`Finalized`] is a real one from a real transaction, because that is
    /// the whole point of the type: there is no other way to obtain a
    /// [`SecretAuthority`], and a test that manufactured one would be testing
    /// something GIWRI cannot do.
    fn authorized(registry: &MemoryRecordRegistry, waking: RecordId) -> SecretAuthority {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let preserved = content
            .preserve(Waking::DOMAIN, b"{\"schema\":1}")
            .expect("an available store");
        let mut transaction = registry.begin().expect("an open registry");
        transaction
            .admit(waking, preserved)
            .expect("a fresh identity");
        let admitted = transaction.finalize().expect("the admission is durable");
        SecretAuthority::granted(&admitted, waking)
    }

    /// The token must prove the exact Waking's admission: a proof from some
    /// other transaction — however genuine — grants nothing for this Waking.
    /// Mirrors `ProviderAuthority`'s identical invariant one layer down.
    #[test]
    #[should_panic(expected = "SecretAuthority requires the exact Waking admission")]
    fn an_unrelated_admission_grants_no_secret_authority() {
        let registry = MemoryRecordRegistry::new();
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let preserved = content
            .preserve(Waking::DOMAIN, b"{\"schema\":1}")
            .expect("an available store");
        let mut transaction = registry.begin().expect("an open registry");
        transaction
            .admit(RecordId::generate(RecordKind::Waking), preserved)
            .expect("a fresh identity");
        let admitted = transaction.finalize().expect("the admission is durable");
        let _ = SecretAuthority::granted(&admitted, RecordId::generate(RecordKind::Waking));
    }

    fn source() -> InvocationSecretSource {
        InvocationSecretSource::new().selecting(
            name("agent-api"),
            InvocationEnvironmentSelection::named(FIXTURE_VARIABLE),
        )
    }

    const BOTH_ADAPTERS: &str = concat!(
        "secrets = [\n",
        "  { ref = \"agent-api\", env = \"AGENT_API_KEY\" },\n",
        "  { ref = \"github\", file = \"github-token\" },\n",
        "]\n"
    );

    /// The coupling the unsandboxed launch path relies on, asserted rather
    /// than assumed.
    ///
    /// `launch_unsandboxed` establishes an ephemeral directory only when
    /// `needs_ephemeral_directory` says one is needed, and computes a cleanup
    /// outcome of `removed` when there is no directory to discard. That reading
    /// is honest only while a resolution needing no directory also cannot fail
    /// to deliver — otherwise the record would claim a removal of something
    /// that never existed. Both facts are `matches!(_, SecretDelivery::File(_))`
    /// over the same entries today, and nothing in the type system ties them
    /// together, so a new delivery adapter that can fail without a placement
    /// would silently reintroduce the false claim. This is the guard that
    /// notices.
    #[test]
    fn a_resolution_needing_no_ephemeral_directory_cannot_fail_to_deliver() {
        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));
        let graph = graph("secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n");
        let runtime = effective_runtime(graph.ritual(), &name("only")).unwrap();
        let resolved = resolve_runtime_secrets(
            &authority,
            runtime,
            &runtime.definition().secrets,
            &source(),
        )
        .unwrap();

        assert!(
            !resolved.needs_ephemeral_directory(),
            "nothing here is delivered as a file"
        );
        assert!(
            deliver_secrets(resolved, None).is_ok(),
            "a delivery needing no placement cannot be refused for the want of one"
        );
    }

    /// The destination-uniqueness invariant both adapters depend on and neither
    /// enforces.
    ///
    /// Each adapter routes a delivery into a map keyed by its destination, and
    /// `BTreeMap::insert` overwrites rather than refusing. Nothing is lost only
    /// because the authored surface already refused two requirements naming one
    /// destination, so the keys cannot collide by the time delivery runs. That
    /// is a property of the parse boundary, asserted here from the delivery
    /// side: every declared requirement arrives at its own destination, and the
    /// count proves none was overwritten on the way.
    #[test]
    fn every_declared_requirement_reaches_a_destination_of_its_own() {
        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));
        let graph = graph(BOTH_ADAPTERS);
        let runtime = effective_runtime(graph.ritual(), &name("only")).unwrap();
        let both = source().selecting(
            name("github"),
            InvocationEnvironmentSelection::named(FIXTURE_VARIABLE),
        );

        let host = tempdir().unwrap();
        let placement =
            EphemeralSecretDirectory::create_within(&PlacementBoundary::new(), host.path())
                .unwrap();
        let onto_host = deliver_secrets(
            resolve_runtime_secrets(
                &authority,
                effective_runtime(graph.ritual(), &name("only")).unwrap(),
                &effective_runtime(graph.ritual(), &name("only"))
                    .unwrap()
                    .definition()
                    .secrets,
                &both,
            )
            .unwrap(),
            Some(&placement),
        )
        .unwrap();
        assert_eq!(
            onto_host.process_environment_contribution().len() + onto_host.files().len(),
            2
        );
        assert_eq!(onto_host.provenance().secrets().len(), 2);

        let into_sandbox = deliver_secrets_into_sandbox(
            resolve_runtime_secrets(&authority, runtime, &runtime.definition().secrets, &both)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(into_sandbox.paths().len(), 1);
        assert_eq!(into_sandbox.provenance().secrets().len(), 2);

        // And the parse boundary is why: two requirements cannot name one
        // destination in the first place.
        let text = format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\ndefault-runtime = \"agent\"\n\
             name = \"r\"\nentries = [\"only\"]\n[ritual.runtime.agent]\n{}\
             [ritual.summon.only]\ncommand = [\"true\"]\n",
            concat!(
                "secrets = [\n",
                "  { ref = \"agent-api\", env = \"KEY\" },\n",
                "  { ref = \"github\", env = \"KEY\" },\n",
                "]\n"
            ),
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        );
        // Asserted specifically, not merely `is_err`: the fixture declared a
        // stale schema version for years and passed on *that* refusal rather
        // than the one it names.
        let refusal = ConsumerRitualDocument::parse(&text)
            .expect_err("one destination cannot serve two requirements");
        assert_eq!(
            refusal.kind(),
            &giwri_grammar::DefinitionErrorKind::DuplicateSecretDeliveryTarget("KEY".to_owned()),
            "the refusal is the duplicate destination, not the schema version"
        );
    }

    /// §8.2's timing law, stated as the only thing a test can state about a
    /// type: an authority exists only where a durable admission does, and the
    /// authority it produces names that Waking.
    #[test]
    fn secret_authority_names_the_durable_waking_that_authorized_it() {
        let registry = MemoryRecordRegistry::new();
        let waking = RecordId::generate(RecordKind::Waking);
        let authority = authorized(&registry, waking);

        assert_eq!(authority.waking(), waking);
        assert_eq!(authority, authority);
        let copied = authority;
        assert_eq!(copied, authority);
        assert!(format!("{authority:?}").contains("waking"));
    }

    /// Resolution reaches a source only for a requirement the pinned Runtime
    /// actually declares. A source configured for something else is never
    /// asked, and asking for an undeclared reference is refused before any
    /// source is consulted.
    #[test]
    fn only_a_declared_requirement_is_ever_resolved() {
        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));
        let graph = graph("secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n");
        let runtime = effective_runtime(graph.ritual(), &name("only")).expect("a declared Summon");

        // A source that would happily answer for a publishing credential the
        // Runtime never required.
        let over_configured = source().selecting(
            name("github"),
            InvocationEnvironmentSelection::named(FIXTURE_VARIABLE),
        );
        assert!(over_configured.selection(&name("github")).is_some());

        let resolved = resolve_runtime_secrets(
            &authority,
            runtime,
            &runtime.definition().secrets,
            &over_configured,
        )
        .expect("the one declared requirement resolves");
        assert_eq!(resolved.len(), 1);
        assert!(!resolved.is_empty());
        assert_eq!(
            resolved
                .provenance()
                .secrets()
                .iter()
                .map(SecretProvenance::reference)
                .collect::<Vec<_>>(),
            vec![&name("agent-api")],
            "the traversal is over the Runtime's requirements, not the source's configuration"
        );

        let refused =
            resolve_declared_secret(&authority, runtime, &over_configured, &name("github"))
                .expect_err("the Runtime declares no such requirement");
        assert_eq!(refused.reason(), SecretUnresolved::Undeclared);
        assert_eq!(refused.reference(), &name("github"));
        assert!(
            refused
                .to_string()
                .contains("does not acquire a credential")
        );
        assert!(std::error::Error::source(&refused).is_none());
        assert_eq!(refused.clone(), refused);
    }

    /// The minimal source reads exactly one explicitly selected variable per
    /// requirement, and every way of not having one is its own reason.
    #[test]
    fn the_invocation_source_reads_one_explicitly_selected_variable_and_never_searches() {
        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));
        let configured = source();

        assert_eq!(configured.class(), "invocation-environment");
        assert_eq!(
            configured
                .selection(&name("agent-api"))
                .expect("configured")
                .variable(),
            FIXTURE_VARIABLE
        );
        assert_eq!(
            configured
                .resolve(&authority, &name("agent-api"))
                .expect("the selected variable is set")
                .expose_for_delivery(),
            fixture_plaintext()
        );

        assert_eq!(
            InvocationSecretSource::new().resolve(&authority, &name("agent-api")),
            Err(SecretUnresolved::Unconfigured),
            "an unconfigured reference is unresolved, never searched for"
        );
        assert_eq!(
            InvocationSecretSource::new()
                .selecting(
                    name("agent-api"),
                    InvocationEnvironmentSelection::named("GIWRI_R5_VARIABLE_THAT_IS_NEVER_SET"),
                )
                .resolve(&authority, &name("agent-api")),
            Err(SecretUnresolved::Absent)
        );

        for reason in [
            SecretUnresolved::Undeclared,
            SecretUnresolved::Unconfigured,
            SecretUnresolved::Absent,
        ] {
            assert_ne!(reason.keyword(), "");
            assert_ne!(reason.to_string(), "");
            assert_ne!(format!("{reason:?}"), "");
        }
        assert_eq!(
            InvocationSecretSource::default(),
            InvocationSecretSource::new()
        );
        assert!(format!("{configured:?}").contains("agent-api"));
        assert_eq!(configured.clone(), configured);
    }

    /// A requirement the source cannot supply stops the whole resolution: §8.2
    /// makes this a pre-launch failure, so no partial delivery follows it.
    #[test]
    fn an_unresolvable_requirement_stops_the_resolution() {
        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));
        let graph = graph(BOTH_ADAPTERS);
        let runtime = effective_runtime(graph.ritual(), &name("only")).expect("a declared Summon");

        let failure = resolve_runtime_secrets(
            &authority,
            runtime,
            &runtime.definition().secrets,
            &source(),
        )
        .expect_err("the second requirement has no configured selection");
        assert_eq!(failure.reference(), &name("github"));
        assert_eq!(failure.reason(), SecretUnresolved::Unconfigured);

        // The provenance of a requirement that was not resolved is retained as
        // a fact, exactly as a resolved one is (§8.3).
        let requirement = runtime
            .definition()
            .secret(&name("github"))
            .expect("declared");
        let provenance = SecretProvenance::unresolved(requirement, "invocation-environment");
        assert!(!provenance.resolved());
        assert_eq!(provenance.delivery(), "file");
        assert_eq!(provenance.target(), "github-token");
        assert_eq!(provenance.source(), "invocation-environment");
    }

    /// Both V1 adapters deliver, each to its own destination, and the file
    /// adapter's destination is the engine-owned placement §8.0 governs.
    #[test]
    fn both_adapters_deliver_to_their_own_destinations() {
        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));
        let graph = graph(BOTH_ADAPTERS);
        let runtime = effective_runtime(graph.ritual(), &name("only")).expect("a declared Summon");
        let both = source().selecting(
            name("github"),
            InvocationEnvironmentSelection::named(FIXTURE_VARIABLE),
        );

        let resolved =
            resolve_runtime_secrets(&authority, runtime, &runtime.definition().secrets, &both)
                .expect("both requirements resolve");
        assert!(resolved.needs_ephemeral_directory());

        let host = tempdir().unwrap();
        let placement =
            EphemeralSecretDirectory::create_within(&PlacementBoundary::new(), host.path())
                .expect("an admitted placement");
        let delivered = deliver_secrets(resolved, Some(&placement)).expect("both adapters deliver");

        assert_eq!(
            delivered.process_environment_contribution()["AGENT_API_KEY"].as_str(),
            fixture_plaintext()
        );
        let file = delivered.files()[&name("github")].clone();
        assert_eq!(file, placement.path().join("github-token"));
        assert_eq!(fs::read_to_string(&file).unwrap(), fixture_plaintext());
        assert_eq!(delivered.files().len(), 1);

        assert_eq!(placement.discard(), CleanupOutcome::Removed);
        assert!(!file.exists());
    }

    /// A Runtime requiring nothing needs no placement and delivers nothing,
    /// while a file requirement with no placement is a delivery failure rather
    /// than a worse placement chosen silently.
    #[test]
    fn a_file_delivery_without_a_placement_is_refused_rather_than_placed_anywhere() {
        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));

        let bare = graph("capabilities = []\n");
        let nothing = resolve_runtime_secrets(
            &authority,
            effective_runtime(bare.ritual(), &name("only")).unwrap(),
            &effective_runtime(bare.ritual(), &name("only"))
                .unwrap()
                .definition()
                .secrets,
            &source(),
        )
        .expect("a Runtime requiring nothing resolves to nothing");
        assert!(nothing.is_empty());
        assert!(!nothing.needs_ephemeral_directory());
        let delivered = deliver_secrets(nothing, None).expect("nothing to deliver");
        assert!(delivered.process_environment_contribution().is_empty());
        assert!(delivered.files().is_empty());
        assert_eq!(delivered.provenance().secrets(), []);

        let filed = graph("secrets = [{ ref = \"agent-api\", file = \"token\" }]\n");
        let resolved = resolve_runtime_secrets(
            &authority,
            effective_runtime(filed.ritual(), &name("only")).unwrap(),
            &effective_runtime(filed.ritual(), &name("only"))
                .unwrap()
                .definition()
                .secrets,
            &source(),
        )
        .unwrap();
        let error = deliver_secrets(resolved, None).expect_err("there is nowhere lawful to write");
        assert!(matches!(error.failure(), DeliveryFailure::NoPlacement(_)));
        assert!(error.to_string().contains("no secret directory"));
        assert!(std::error::Error::source(&error).is_none());
        assert!(format!("{error:?}").contains("NoPlacement"));
        // §8.3's fact about the requirement that was refused, which is the one
        // an operator reads to learn what the payload never received.
        let refused = error.into_provenance();
        assert_eq!(refused.secrets().len(), 1);
        assert_eq!(refused.secrets()[0].reference(), &name("agent-api"));
        assert!(!refused.secrets()[0].resolved());
    }

    /// A filesystem refusal during delivery names the requirement and carries
    /// the operating system's own reason, without carrying the credential.
    #[test]
    fn a_refused_ephemeral_file_is_reported_against_its_requirement() {
        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));
        let graph = graph("secrets = [{ ref = \"agent-api\", file = \"token\" }]\n");
        let runtime = effective_runtime(graph.ritual(), &name("only")).unwrap();

        let host = tempdir().unwrap();
        let placement =
            EphemeralSecretDirectory::create_within(&PlacementBoundary::new(), host.path())
                .unwrap();
        // The name is already taken, so the create-new placement refuses.
        fs::write(placement.path().join("token"), b"already here").unwrap();

        let resolved = resolve_runtime_secrets(
            &authority,
            runtime,
            &runtime.definition().secrets,
            &source(),
        )
        .unwrap();
        let error = deliver_secrets(resolved, Some(&placement))
            .expect_err("the file already exists and delivery never overwrites");
        assert!(
            matches!(error.failure(), DeliveryFailure::Unwritable { .. }),
            "the placement existed; the failure is the filesystem's"
        );
        assert_eq!(error.reference(), &name("agent-api"));
        assert_eq!(error.provenance().secrets().len(), 1);
        assert!(!error.provenance().secrets()[0].resolved());
        assert!(
            error
                .to_string()
                .starts_with("secret 'agent-api' could not be written"),
            "the refusal names the requirement it belongs to"
        );
        assert!(std::error::Error::source(&error).is_some());
        assert!(!error.to_string().contains(&fixture_plaintext()));
    }

    /// §8.3's durable provenance, in full: everything it permits and, checked
    /// as bytes, nothing it forbids.
    #[test]
    fn the_provenance_states_names_delivery_source_and_cleanup_and_nothing_else() {
        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));
        let graph = graph(BOTH_ADAPTERS);
        let runtime = effective_runtime(graph.ritual(), &name("only")).unwrap();
        let both = source().selecting(
            name("github"),
            InvocationEnvironmentSelection::named(FIXTURE_VARIABLE),
        );

        let host = tempdir().unwrap();
        let placement =
            EphemeralSecretDirectory::create_within(&PlacementBoundary::new(), host.path())
                .unwrap();
        let delivered = deliver_secrets(
            resolve_runtime_secrets(&authority, runtime, &runtime.definition().secrets, &both)
                .unwrap(),
            Some(&placement),
        )
        .unwrap();

        let cleanup = placement.discard();
        let provenance = delivered.provenance_after(cleanup);
        assert_eq!(
            String::from_utf8(provenance.to_canonical_value().to_canonical_bytes()).unwrap(),
            concat!(
                r#"{"cleanup":{"outcome":"removed"},"secret":["#,
                r#"{"delivery":"env","ref":"agent-api","resolved":true,"#,
                r#""source":"invocation-environment","target":"AGENT_API_KEY"},"#,
                r#"{"delivery":"file","ref":"github","resolved":true,"#,
                r#""source":"invocation-environment","target":"github-token"}]}"#
            )
        );
        assert_eq!(
            provenance.cleanup(),
            Some(&CleanupOutcome::Removed),
            "whether ephemeral delivery state was removed is a fact the record carries"
        );
        assert_eq!(provenance.secrets().len(), 2);

        // Before delivery there is no cleanup outcome to state, and a failed
        // one states what refused.
        assert!(delivered.provenance().cleanup().is_none());
        let failed = SecretDeliveryProvenance::of(provenance.secrets().to_vec())
            .with_cleanup(CleanupOutcome::Failed("device busy".to_owned()));
        assert!(
            String::from_utf8(failed.to_canonical_value().to_canonical_bytes())
                .unwrap()
                .contains(r#"{"detail":"device busy","outcome":"failed"}"#)
        );
        assert_eq!(SecretDeliveryProvenance::default().secrets(), &[]);
        assert_eq!(
            String::from_utf8(
                SecretDeliveryProvenance::default()
                    .to_canonical_value()
                    .to_canonical_bytes()
            )
            .unwrap(),
            r#"{"secret":[]}"#,
            "a Waking with no ephemeral delivery state states no cleanup outcome"
        );
        assert_eq!(provenance.clone(), provenance);
        assert!(format!("{provenance:?}").contains("agent-api"));
    }

    /// The read direction of the same canonical bytes `SecretDeliveryProvenance`
    /// writes: a `WakingResult`'s `secret_delivery` member is read back by
    /// name and status, without ever reconstructing a value that could carry
    /// a credential.
    #[test]
    fn recorded_secret_delivery_reads_back_the_encoded_shape_without_a_value() {
        let requirement = SecretRequirement {
            reference: name("agent-api"),
            delivery: SecretDelivery::Environment(
                giwri_grammar::EnvironmentVariableName::new("AGENT_API_KEY").unwrap(),
            ),
        };
        let provenance = SecretDeliveryProvenance::of(vec![SecretProvenance::of(
            &requirement,
            "invocation-environment",
        )])
        .with_cleanup(CleanupOutcome::Removed);
        let failed = SecretDeliveryProvenance::of(provenance.secrets().to_vec())
            .with_cleanup(CleanupOutcome::Failed("device busy".to_owned()));

        let body = provenance.to_canonical_value();
        let reader = BodyReader::test_item("secret_delivery", &body).expect("an object");
        let recorded = RecordedSecretDelivery::decode(&reader).expect("the encoded shape decodes");
        assert_eq!(recorded.cleanup(), Some(&CleanupOutcome::Removed));
        assert_eq!(recorded.secrets().len(), 1);
        let agent = &recorded.secrets()[0];
        assert_eq!(agent.reference().as_str(), "agent-api");
        assert_eq!(agent.delivery(), "env");
        assert_eq!(agent.target(), "AGENT_API_KEY");
        assert_eq!(agent.source(), "invocation-environment");
        assert!(agent.resolved());

        let empty_body = SecretDeliveryProvenance::default().to_canonical_value();
        let empty_reader =
            BodyReader::test_item("secret_delivery", &empty_body).expect("an object");
        let empty_recorded =
            RecordedSecretDelivery::decode(&empty_reader).expect("the empty shape decodes");
        assert_eq!(empty_recorded.secrets(), []);
        assert_eq!(empty_recorded.cleanup(), None);

        let unresolved = SecretProvenance::unresolved(&requirement, "invocation-environment");
        let unresolved_provenance = SecretDeliveryProvenance::of(vec![unresolved]);
        let unresolved_body = unresolved_provenance.to_canonical_value();
        let unresolved_reader =
            BodyReader::test_item("secret_delivery", &unresolved_body).expect("an object");
        let unresolved_recorded = RecordedSecretDelivery::decode(&unresolved_reader)
            .expect("an unresolved requirement decodes");
        assert!(!unresolved_recorded.secrets()[0].resolved());

        let malformed_secret = CanonicalJson::object_of_distinct_members(vec![member(
            "secret",
            CanonicalJson::array(vec![CanonicalJson::string("not-an-object")]),
        )]);
        let malformed_secret_reader =
            BodyReader::test_item("secret_delivery", &malformed_secret).expect("an object");
        RecordedSecretDelivery::decode(&malformed_secret_reader)
            .expect_err("each recorded secret entry must have its declared shape");

        let failed_body = failed.to_canonical_value();
        let failed_reader =
            BodyReader::test_item("secret_delivery", &failed_body).expect("an object");
        let failed_recorded = RecordedSecretDelivery::decode(&failed_reader)
            .expect("a failed cleanup outcome decodes");
        assert_eq!(
            failed_recorded.cleanup(),
            Some(&CleanupOutcome::Failed("device busy".to_owned()))
        );

        // A `cleanup` member whose own shape does not decode is this
        // family's failure too, not silently absorbed into "no cleanup was
        // recorded" — the same law every other recorded member follows.
        let malformed_body = CanonicalJson::object_of_distinct_members(vec![
            member("secret", CanonicalJson::array(Vec::new())),
            member(
                "cleanup",
                CanonicalJson::object_of_distinct_members(vec![member(
                    "outcome",
                    CanonicalJson::string("not-a-real-outcome"),
                )]),
            ),
        ]);
        let malformed_reader =
            BodyReader::test_item("secret_delivery", &malformed_body).expect("an object");
        RecordedSecretDelivery::decode(&malformed_reader)
            .expect_err("an unrecorded cleanup keyword must not decode");
    }

    /// The scan §8.3 exists for: no durable byte GIWRI writes around a Waking
    /// that receives a credential, and no provenance value it hands R6 to
    /// persist, holds the credential — or a stable digest of it, which "may
    /// become offline-guessable" and "create tracking identifiers".
    ///
    /// The scan covers the authored document's own normalized record, the
    /// Runtime-definition identity taken over it, every durable object written
    /// by the provider-operation flow that precedes the Waking, and the
    /// provenance value itself. It also covers the one leak vector no encoding
    /// rule catches: the `Debug` rendering of every value the pipeline holds.
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "every durable record and provenance value the pipeline writes is searched in one place"
    )]
    fn no_durable_record_or_provenance_value_holds_the_secret_or_a_digest_of_it() {
        let plaintext = fixture_plaintext();
        let digests: Vec<String> = [
            DigestDomain::Waking,
            DigestDomain::RuntimeDefinition,
            DigestDomain::NormalizedDefinition,
        ]
        .into_iter()
        .map(|domain| {
            giwri_domain::ContentDigest::compute(domain, plaintext.as_bytes()).to_string()
        })
        .collect();

        let scan = |what: &str, bytes: &[u8]| {
            let rendered = String::from_utf8_lossy(bytes).into_owned();
            assert!(
                !rendered.contains(&plaintext),
                "{what} holds the credential in plaintext"
            );
            for digest in &digests {
                let hex = digest.rsplit(':').next().expect("a digest renders its hex");
                assert!(
                    !rendered.contains(hex),
                    "{what} holds a stable plaintext-comparable digest of the credential"
                );
            }
        };

        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));
        let document = document(BOTH_ADAPTERS);
        let graph = ValidatedConsumerRitual::validate(document.ritual().clone()).unwrap();
        let runtime = effective_runtime(graph.ritual(), &name("only")).unwrap();
        let both = source().selecting(
            name("github"),
            InvocationEnvironmentSelection::named(FIXTURE_VARIABLE),
        );

        // The authored surface and everything digested from it.
        scan(
            "the normalized Ritual record",
            &normalized_consumer_ritual_record(document.ritual(), &document.schemas)
                .expect("the fixture has a canonical record")
                .to_canonical_bytes(),
        );
        scan(
            "the Runtime-definition identity",
            runtime_definition_identity(runtime.definition())
                .to_string()
                .as_bytes(),
        );

        // The durable objects the provider-operation flow writes before a
        // Waking receiving this credential can exist. They go to real files, so
        // the scan below is a walk of everything that actually reached durable
        // media rather than of the values this test happens to hold.
        let engine = tempdir().unwrap();
        let content = ContentStore::new(
            LocalObjectStore::create(engine.path()).expect("a writable engine root"),
        );
        let provider = crate::runtime_fixture::QueuedProvider::answering(
            "fixture",
            [Ok(crate::runtime_fixture::WholeTreeRuntime::exactly(
                "sha256:0f",
                "/executor/local",
            ))],
        );
        let request = crate::runtime_resolution::ResolutionRequest::new(
            runtime,
            giwri_domain::ExecutionContinuationId::generate(),
            giwri_domain::ExecutorInstanceId::generate(),
        );
        let mut held = crate::runtime_resolution::HeldRuntimes::new();
        held.obtain(
            &content,
            &registry,
            &provider,
            &request,
            giwri_domain::ClockQuality::Synchronized,
        )
        .expect("the fixture provider realizes once");

        let host = tempdir().unwrap();
        let placement =
            EphemeralSecretDirectory::create_within(&PlacementBoundary::new(), host.path())
                .unwrap();
        let delivered = deliver_secrets(
            resolve_runtime_secrets(&authority, runtime, &runtime.definition().secrets, &both)
                .unwrap(),
            Some(&placement),
        )
        .unwrap();
        let cleanup = placement.discard();
        let provenance = delivered.provenance_after(cleanup);

        crate::durable_scan::scan_durable_tree(engine.path(), &scan);
        scan(
            "the provenance value",
            &provenance.to_canonical_value().to_canonical_bytes(),
        );

        // And the rendering vector: a `Debug` that leaked would put the
        // credential into every panic message and every enclosing `Debug`.
        let value = SecretValue::new(plaintext.clone());
        assert_eq!(format!("{value:?}"), "SecretValue(<redacted>)");
        assert_eq!(value.expose_for_delivery(), plaintext);
        for rendered in [
            format!("{provenance:?}"),
            format!("{:?}", delivered.provenance()),
            format!(
                "{:?}",
                resolve_runtime_secrets(&authority, runtime, &runtime.definition().secrets, &both)
                    .unwrap()
            ),
        ] {
            scan("a Debug rendering", rendered.as_bytes());
        }
    }

    /// §8.0's sandboxed placement, at the boundary this module owns: nothing is
    /// written, the values become part of the specification the helper realizes,
    /// and the cleanup outcome is `removed` because the facility exists only
    /// inside a mount namespace that collapses with the Waking.
    #[test]
    fn a_sandboxed_delivery_writes_nothing_and_needs_no_removal_step() {
        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));
        let graph = graph(BOTH_ADAPTERS);
        let runtime = effective_runtime(graph.ritual(), &name("only")).expect("a declared Summon");
        let source = source().selecting(
            name("github"),
            InvocationEnvironmentSelection::named(FIXTURE_VARIABLE),
        );
        let expected = std::env::var(FIXTURE_VARIABLE).expect("cargo sets this");

        let resolved =
            resolve_runtime_secrets(&authority, runtime, &runtime.definition().secrets, &source)
                .expect("both resolve");
        let delivered = deliver_secrets_into_sandbox(resolved).expect("nothing can refuse this");

        let delivery = delivered.delivery();
        assert_eq!(
            delivery.facility().map(ViewPath::as_node),
            Some(crate::secret_placement::SANDBOX_SECRET_FACILITY)
        );
        assert_eq!(
            delivery.files()["github-token"].expose_for_delivery(),
            expected
        );
        assert_eq!(
            delivery.environment()["AGENT_API_KEY"].expose_for_delivery(),
            expected
        );
        assert_eq!(
            delivered.paths()[&name("github")].as_node(),
            "/run/giwri-secrets/github-token"
        );
        assert_eq!(
            delivered.provenance().cleanup(),
            Some(&CleanupOutcome::Removed)
        );
        assert_eq!(delivered.provenance().secrets().len(), 2);
        assert!(!format!("{delivered:?}").contains(&expected));
    }

    /// The one refusal a sandboxed delivery can still produce, and the only one
    /// it can: it writes nothing, so nothing filesystem-shaped can fail.
    #[test]
    fn a_file_name_with_no_in_sandbox_path_is_refused_by_name_alone() {
        let unnameable = DeliveryFailure::Unnameable {
            reference: name("github"),
            detail: "a view path refuses the separator style".to_owned(),
        };
        assert_eq!(unnameable.reference(), &name("github"));
        assert!(
            unnameable
                .to_string()
                .contains("no in-sandbox path for its declared file name")
        );
        assert!(std::error::Error::source(&unnameable).is_none());
        assert_eq!(
            DeliveryFailure::NoPlacement(name("github")).reference(),
            &name("github")
        );
    }

    /// The source an executor that was given none resolves through answers
    /// exactly as an unconfigured one does, because it is one.
    #[test]
    fn the_constant_empty_source_is_configured_for_nothing() {
        let empty = InvocationSecretSource::empty();
        let registry = MemoryRecordRegistry::new();
        let authority = authorized(&registry, RecordId::generate(RecordKind::Waking));

        assert_eq!(empty, InvocationSecretSource::new());
        assert_eq!(empty.selection(&name("agent-api")), None);
        assert_eq!(
            empty.resolve(&authority, &name("agent-api")),
            Err(SecretUnresolved::Unconfigured)
        );
    }
}
