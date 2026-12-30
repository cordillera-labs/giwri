//! What an Activation's inputs are, decided before anything else may happen to
//! it.
//!
//! `docs/control-execution-semantics.md` freezes this ordering:
//!
//! ```text
//! causal predecessors resolve
//!         |
//! assemble declared immutable input projections at disjoint targets
//!         |
//!         +-- construct immutable ResolvedInputSet
//! ```
//!
//! Validation refuses two inputs of one Summon whose targets are identical or
//! nested (`overlapping_input_targets`), so no two values of one set ever
//! describe one node of the execution view, and nothing about their values can
//! make an admitted Activation's inputs contradict. [`resolve_inputs`] still
//! refuses an overlapping set as a fault of its caller rather than assume the
//! property away: there is no constructor anywhere that can produce a
//! [`ResolvedInputSet`] whose targets overlap.
//!
//! # Dataflow is by immutable value reference
//!
//! > **Data flows through a Ritual by immutable value reference, never by
//! > mutable pathname, producer name, scheduler order, or "latest result."**
//!
//! Nothing in this module searches for a value. A caller hands over
//! [`BoundInput`]s, each pairing one declared [`EdgeBinding`] with the exact
//! [`PredecessorValue`] its producer's recorded fact supplies — the value, and
//! the [`RecordId`] of the record that made it authoritative. There is no map
//! from producer names to current state to consult, no ordering to prefer, and
//! no "most recent" anything. That is a structural property of the interface
//! rather than a rule this code remembers to follow.
//!
//! [`BoundInput::new`] enforces the runtime half of the source-class law that
//! `giwri-ritual` already enforces statically: an ordinary `from` input
//! resolves against a producer's `ActivationResolution`, an `evidence-from`
//! input resolves against a failed Waking's retained candidates, and a Capture
//! Summon's engine-produced value resolves against the recorded `Capture`
//! fact that produced it. A value carrying the wrong provenance family for its
//! declared class is refused before it can reach the algebra.
//!
//! # A retry re-executes; it does not re-resolve
//!
//! §6: "Every retry uses exactly the same resolved semantic input set as the
//! Activation it retries." A [`ResolvedInputSet`] is therefore a durable record
//! rather than a computation replayed per attempt — a retry reads
//! [`ResolvedInputSet::inputs`] and never calls [`resolve_inputs`] again. Values
//! other branches record while the retry is pending cannot reach it, because
//! nothing consults them. An execution that should see different upstream
//! values is a different Activation.

use giwri_domain::CanonicalJson;
use giwri_domain::{
    ActivationId, ExecutionContinuationId, ObservationTimestamp, RecordId, RecordKind,
};
use giwri_grammar::{AccessMode, Name, ViewPath, containment};
use giwri_ritual::{EdgeBinding, ValueSource};
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
};
use std::fmt;

use crate::projection::ImmutableValue;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, activation_observation_members, body, current_timestamp, member,
    optional_timestamp, parsed, record_identity,
};
use crate::typed_input_delivery::{TypedDeliveryProvenance, TypedDeliveryTarget};

/// The record family whose recorded fact makes a value of one source class
/// authoritative.
///
/// This is the closed V1 matrix from "Evidence inputs — settled for V1", in the
/// only form runtime resolution needs: `from` values come from an
/// `ActivationResolution` or `GatherResolution`, `evidence-from` values from the triggering failed
/// Waking's `WakingResult`, and a Capture Summon's engine-produced value from
/// the recorded `Capture` fact that produced it.
const fn provenance_kinds(source: ValueSource) -> &'static [RecordKind] {
    match source {
        ValueSource::Resolution => &[
            RecordKind::ActivationResolution,
            RecordKind::GatherResolution,
        ],
        ValueSource::Capture => &[RecordKind::Capture],
        ValueSource::Evidence => &[RecordKind::WakingResult],
    }
}

/// Failure of one Activation's input resolution.
///
/// Every variant is a fault of the caller or of the store, never a semantic
/// outcome of the Activation: an admitted Activation's inputs cannot
/// contradict, because their targets are disjoint by validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputResolutionError {
    /// A value was offered for a source class its provenance record cannot
    /// supply — evidence attributed to an `ActivationResolution`, or an
    /// ordinary resolution value attributed to a `WakingResult`.
    MisattributedSource {
        /// The class the binding declared.
        declared: ValueSource,
        /// The record family the offered provenance actually belongs to.
        found: RecordKind,
    },
    /// A value was offered for a binding that declared another source class.
    MismatchedSourceClass {
        /// The class the binding declared.
        declared: ValueSource,
        /// The class the offered value carries.
        offered: ValueSource,
    },
    /// A value was offered for a binding that declared another slot.
    MismatchedSlot {
        /// The slot the binding declared.
        declared: Name,
        /// The slot the offered value carries.
        offered: Name,
    },
    /// Two inputs offered for one set land on one node of the view, or one
    /// beneath the other. Validation refuses every such Ritual, so a caller
    /// that offers them has bypassed it.
    OverlappingTargets {
        /// The target of the input that sorts first.
        first: ViewPath,
        /// The target that overlaps it.
        second: ViewPath,
    },
    /// The store could not answer while the set was being made durable.
    Storage(StoreError),
}

impl fmt::Display for InputResolutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MisattributedSource { declared, found } => write!(
                f,
                "a '{}' input resolves against {}, not {found}",
                declared.keyword(),
                provenance_kinds(*declared)[0]
            ),
            Self::MismatchedSourceClass { declared, offered } => write!(
                f,
                "this binding declares '{}' but the offered value is '{}'",
                declared.keyword(),
                offered.keyword()
            ),
            Self::MismatchedSlot { declared, offered } => write!(
                f,
                "this binding declares slot '{declared}' but the offered value is slot '{offered}'"
            ),
            Self::OverlappingTargets { first, second } => write!(
                f,
                "the inputs at {first} and {second} overlap; the inputs of one Summon must have disjoint targets"
            ),
            Self::Storage(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for InputResolutionError {}

impl From<StoreError> for InputResolutionError {
    fn from(error: StoreError) -> Self {
        Self::Storage(error)
    }
}

/// One immutable value a realized causal predecessor supplies, and the recorded
/// fact that made it authoritative.
///
/// `provenance` is the immutable value reference a consumer pulls. It names
/// *which recorded fact says so*, never a producer whose current state could be
/// looked up again later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PredecessorValue {
    source: ValueSource,
    provenance: RecordId,
    slot: Name,
    value: ImmutableValue,
}

// clone-accepted: source/provenance/slot accessors; PredecessorValue and ResolvedInput share three fields and diverge on value versus target and access, so a shared accessor trait would name a "resolved-ish value" concept neither the dataflow doc nor a caller has
impl PredecessorValue {
    /// Names one value a predecessor supplies.
    ///
    /// # Errors
    ///
    /// Returns [`InputResolutionError::MisattributedSource`] when `provenance`
    /// is not the record family `source` resolves against.
    pub fn new(
        source: ValueSource,
        provenance: RecordId,
        slot: Name,
        value: ImmutableValue,
    ) -> Result<Self, InputResolutionError> {
        if provenance_kinds(source).contains(&provenance.kind()) {
            Ok(Self {
                source,
                provenance,
                slot,
                value,
            })
        } else {
            Err(InputResolutionError::MisattributedSource {
                declared: source,
                found: provenance.kind(),
            })
        }
    }

    #[must_use]
    pub const fn source(&self) -> ValueSource {
        self.source
    }

    /// The recorded fact this value is authoritative through.
    #[must_use]
    pub const fn provenance(&self) -> RecordId {
        self.provenance
    }

    #[must_use]
    pub const fn slot(&self) -> &Name {
        &self.slot
    }

    #[must_use]
    pub const fn value(&self) -> ImmutableValue {
        self.value
    }
}

/// One declared binding together with the exact immutable value realized for
/// it.
///
/// Modelling the supply side explicitly is what keeps [`resolve_inputs`] free of
/// any lookup at all. S13 constructs these from real recorded predecessors; a
/// test constructs them directly. Neither can express "whatever is at this path
/// now", because there is no field in which to write it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundInput {
    binding: EdgeBinding,
    supply: PredecessorValue,
}

impl BoundInput {
    /// Pairs a declared binding with the value its consumer pulled for it.
    ///
    /// # Errors
    ///
    /// Returns [`InputResolutionError::MismatchedSourceClass`] or
    /// [`InputResolutionError::MismatchedSlot`] when the offered value is not
    /// the one this binding declares. Static validation established that the
    /// declared source *can* supply this class of value; this is the runtime
    /// half, which
    /// establishes that the value actually offered is that one.
    pub fn new(
        binding: EdgeBinding,
        supply: PredecessorValue,
    ) -> Result<Self, InputResolutionError> {
        if binding.source != supply.source() {
            return Err(InputResolutionError::MismatchedSourceClass {
                declared: binding.source,
                offered: supply.source(),
            });
        }
        if binding.slot != *supply.slot() {
            return Err(InputResolutionError::MismatchedSlot {
                declared: binding.slot,
                offered: supply.slot().clone(),
            });
        }
        Ok(Self { binding, supply })
    }

    fn resolved(&self) -> ResolvedInput {
        ResolvedInput {
            source: self.supply.source(),
            provenance: self.supply.provenance(),
            slot: self.binding.slot.clone(),
            target: self.binding.target.clone(),
            access: self.binding.access,
            value: self.supply.value(),
        }
    }
}

/// The source class and the recorded fact one resolved value is authoritative
/// through, read together because the pair is what makes either trustworthy.
///
/// [`PredecessorValue::new`]'s source-class law is re-applied on the way *in*
/// rather than restated: a recorded value whose provenance belongs to the wrong
/// record family for its source class is refused, whether it names a target or
/// reaches a payload's standard input.
fn decode_provenance(
    reader: &BodyReader<'_>,
) -> Result<(ValueSource, RecordId), RecordDecodeError> {
    let source = reader.named("source", ValueSource::of_keyword)?;
    let provenance: RecordId = reader.named("provenance", |id| id.parse().ok())?;
    if provenance_kinds(source).contains(&provenance.kind()) {
        Ok((source, provenance))
    } else {
        Err(RecordDecodeError::UnexpectedShape {
            member: "provenance".to_owned(),
            expected: "a provenance record of the family this source class resolves against",
        })
    }
}

/// The one immutable file value a Waking's payload reads on its standard
/// input, resolved.
///
/// A near-sibling of [`ResolvedInput`] with two members deliberately missing:
/// there is no `target` and no `access`, because a stdin declaration
/// contributes no projection at any node of the execution view. The bytes reach
/// the payload as an ephemeral descriptor, which is why the disjoint-target
/// rule has nothing of this value to see — a value with no target cannot
/// overlap one that has a target.
///
/// What it keeps is what makes it dataflow: which class supplied it, the
/// recorded fact it is authoritative through, the slot it came from, and the
/// value itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedStdin {
    source: ValueSource,
    provenance: RecordId,
    slot: Name,
    value: ImmutableValue,
}

impl ResolvedStdin {
    /// The value `slot` supplied, authoritative through `supply`.
    ///
    /// # Errors
    ///
    /// Returns [`InputResolutionError::MismatchedSlot`] when the offered value
    /// is not the one this declaration names.
    pub fn new(slot: Name, supply: &PredecessorValue) -> Result<Self, InputResolutionError> {
        if slot != *supply.slot() {
            return Err(InputResolutionError::MismatchedSlot {
                declared: slot,
                offered: supply.slot().clone(),
            });
        }
        Ok(Self {
            source: supply.source(),
            provenance: supply.provenance(),
            slot,
            value: supply.value(),
        })
    }

    /// Which durable source class supplied this value.
    #[must_use]
    pub const fn source(&self) -> ValueSource {
        self.source
    }

    /// The recorded fact this value is authoritative through.
    #[must_use]
    pub const fn provenance(&self) -> RecordId {
        self.provenance
    }

    /// The producer slot it came from.
    #[must_use]
    pub const fn slot(&self) -> &Name {
        &self.slot
    }

    /// The value itself.
    #[must_use]
    pub const fn value(&self) -> ImmutableValue {
        self.value
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member(
                "provenance",
                CanonicalJson::string(self.provenance.to_string()),
            ),
            member("slot", CanonicalJson::string(self.slot.as_str())),
            member("source", CanonicalJson::string(self.source.keyword())),
            member("value", self.value.to_canonical_value()),
        ])
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let (source, provenance) = decode_provenance(reader)?;
        Ok(Self {
            source,
            provenance,
            slot: reader.named("slot", |slot| Name::new(slot).ok())?,
            value: ImmutableValue::decode("value", reader.required_member("value")?)?,
        })
    }
}

/// One input of a resolved set: the exact value, where it lands, how it is
/// exposed, and the recorded fact it is authoritative through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedInput {
    source: ValueSource,
    provenance: RecordId,
    slot: Name,
    target: ViewPath,
    access: AccessMode,
    value: ImmutableValue,
}

// clone-accepted: same three accessors as PredecessorValue; the types are kept separate because one is what a predecessor supplies and the other is where it lands, and the accessors stay with their own struct
impl ResolvedInput {
    /// Which durable source class supplied this value.
    #[must_use]
    pub const fn source(&self) -> ValueSource {
        self.source
    }

    /// The recorded fact this value is authoritative through.
    #[must_use]
    pub const fn provenance(&self) -> RecordId {
        self.provenance
    }

    #[must_use]
    pub const fn slot(&self) -> &Name {
        &self.slot
    }

    #[must_use]
    pub const fn target(&self) -> &ViewPath {
        &self.target
    }

    #[must_use]
    pub const fn access(&self) -> AccessMode {
        self.access
    }

    #[must_use]
    pub const fn value(&self) -> ImmutableValue {
        self.value
    }

    /// The order inputs are recorded in.
    ///
    /// Every component is declared or recorded rather than observed, so the
    /// order is the same on every replica and every rerun. Scheduler order,
    /// arrival order, and insertion order are not among them.
    fn canonical_key(&self) -> (&str, &'static str, &str, String) {
        (
            self.target.as_node(),
            self.source.keyword(),
            self.slot.as_str(),
            self.provenance.to_string(),
        )
    }

    /// The resolved input one recorded object states.
    ///
    /// The inverse of [`Self::to_canonical_value`], beside it. Every member is
    /// stated exactly — a keyword, a record identity, an authored name, a
    /// canonical view node, an immutable value — so the round trip is
    /// lossless. [`PredecessorValue::new`]'s source-class law is re-applied by
    /// construction rather than restated: a recorded input whose provenance
    /// belongs to the wrong record family for its source class is refused.
    pub(crate) fn decode(member: &str, value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        BodyReader::item(member, value, |reader| {
            let (source, provenance) = decode_provenance(reader)?;
            Ok(Self {
                source,
                provenance,
                slot: reader.named("slot", |slot| Name::new(slot).ok())?,
                target: reader.named("target", |target| ViewPath::new(target).ok())?,
                access: reader.named("access", AccessMode::of_keyword)?,
                value: ImmutableValue::decode("value", reader.required_member("value")?)?,
            })
        })
    }

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("access", CanonicalJson::string(self.access.keyword())),
            member(
                "provenance",
                CanonicalJson::string(self.provenance.to_string()),
            ),
            member("slot", CanonicalJson::string(self.slot.as_str())),
            member("source", CanonicalJson::string(self.source.keyword())),
            member("target", CanonicalJson::string(self.target.as_node())),
            member("value", self.value.to_canonical_value()),
        ])
    }
}

impl fmt::Display for ResolvedInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} -> {} = {} ({} {})",
            self.source.keyword(),
            self.slot,
            self.target,
            self.value,
            self.access.keyword(),
            self.provenance
        )
    }
}

/// The exact immutable inputs one Activation — and every retry of it — executes
/// against.
///
/// The set exists only when its projections were proved to compose. §4.1: "an
/// Activation's successful semantic inputs must be durably reconstructable and
/// must not be rediscovered from mutable ambient state."
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedInputSet {
    id: RecordId,
    activation: ActivationId,
    continuation: Option<ExecutionContinuationId>,
    observed_at: Option<ObservationTimestamp>,
    inputs: Vec<ResolvedInput>,
    stdin: Option<ResolvedStdin>,
    typed_deliveries: Vec<TypedDeliveryProvenance>,
    /// A consumer-declared Activation's pins, by authored input position.
    admission: Option<Vec<crate::consumer_inputs::AdmittedInput>>,
}

impl ResolvedInputSet {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: giwri_domain::DigestDomain = giwri_domain::DigestDomain::ResolvedInputSet;

    /// The same set with a consumer-declared Activation's positional pins.
    ///
    /// # Errors
    ///
    /// Refuses a pin that names a wrong family or contradicts its guard.
    pub fn with_admission(
        mut self,
        admission: Vec<crate::consumer_inputs::AdmittedInput>,
    ) -> Result<Self, RecordDecodeError> {
        for input in &admission {
            input.validate()?;
        }
        self.admission = Some(admission);
        Ok(self)
    }

    /// A consumer-declared Activation's positional pins.
    #[must_use]
    pub fn admission(&self) -> Option<&[crate::consumer_inputs::AdmittedInput]> {
        self.admission.as_deref()
    }

    /// The durable identity of this record.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The Activation these inputs resolve.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// The continuation that owns this input observation, when recorded.
    ///
    /// `None` is retained only for legacy bodies and for constructor callers
    /// that have not yet assigned continuation provenance.
    #[must_use]
    pub const fn continuation(&self) -> Option<ExecutionContinuationId> {
        self.continuation
    }

    /// When this resolved-input observation was created; absent only on
    /// legacy bodies.
    #[must_use]
    pub const fn observed_at(&self) -> Option<ObservationTimestamp> {
        self.observed_at
    }

    /// Assigns this input observation to its owning continuation.
    #[must_use]
    pub fn in_continuation(mut self, continuation: ExecutionContinuationId) -> Self {
        self.continuation = Some(continuation);
        self
    }

    /// Every resolved input, in canonical order.
    ///
    /// This is what a retry executes against. It is read, never recomputed:
    /// values other branches record after this set was constructed are not
    /// consulted and cannot reach the retry.
    #[must_use]
    pub fn inputs(&self) -> &[ResolvedInput] {
        &self.inputs
    }

    /// Invocation-sourced typed delivery identities included in this exact
    /// input set. Older records omit this member and read as an empty slice.
    #[must_use]
    pub fn typed_deliveries(&self) -> &[TypedDeliveryProvenance] {
        &self.typed_deliveries
    }

    /// Adds the typed delivery descriptors that were prepared for this
    /// Activation before its input set becomes authoritative.
    #[must_use]
    pub fn with_typed_deliveries(mut self, mut deliveries: Vec<TypedDeliveryProvenance>) -> Self {
        deliveries.sort_by_key(TypedDeliveryProvenance::canonical_bytes);
        self.typed_deliveries = deliveries;
        self
    }

    /// The value the payload reads on its standard input, absent for a Summon
    /// that declares none.
    ///
    /// Read exactly as [`Self::inputs`] is, and for the same reason: a retry
    /// executes against the recorded set rather than against whatever a
    /// producer has recorded since.
    #[must_use]
    pub const fn stdin(&self) -> Option<&ResolvedStdin> {
        self.stdin.as_ref()
    }

    /// The canonical RFC 8785 bytes of this record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = activation_observation_members(
            self.id,
            self.activation,
            self.continuation,
            self.observed_at,
        );
        if let Some(admission) = &self.admission {
            members.push(member(
                "admission",
                CanonicalJson::array(
                    admission
                        .iter()
                        .map(crate::consumer_inputs::AdmittedInput::to_canonical_value),
                ),
            ));
        }
        members.push(member(
            "inputs",
            CanonicalJson::array(self.inputs.iter().map(ResolvedInput::to_canonical_value)),
        ));
        // Absent rather than null: no `stdin` means empty input, not an
        // unspecified named value.
        if let Some(stdin) = &self.stdin {
            members.push(member("stdin", stdin.to_canonical_value()));
        }
        if !self.typed_deliveries.is_empty() {
            members.push(member(
                "typed_inputs",
                CanonicalJson::array(
                    self.typed_deliveries
                        .iter()
                        .map(TypedDeliveryProvenance::to_canonical_value),
                ),
            ));
        }
        body(members)
    }

    /// The resolved input set one recorded body states.
    ///
    /// The inverse of [`Self::to_canonical_bytes`], beside it. This is the
    /// read direction §4.1 requires: an Activation's successful semantic
    /// inputs "must be durably reconstructable and must not be rediscovered
    /// from mutable ambient state", which is only true of a record that can be
    /// read back into the same set that was written.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        let decoded = BodyReader::of_record(&body, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::ResolvedInputSet)?,
                activation: reader.named("activation", |id| id.parse().ok())?,
                continuation: reader.optional_continuation()?,
                observed_at: optional_timestamp(reader, "observed_at")?,
                inputs: reader
                    .array("inputs")?
                    .iter()
                    .map(|input| ResolvedInput::decode("inputs", input))
                    .collect::<Result<Vec<_>, _>>()?,
                stdin: match reader.optional_member("stdin") {
                    Some(_) => Some(reader.object("stdin", ResolvedStdin::decode)?),
                    None => None,
                },
                typed_deliveries: match reader.optional_member("typed_inputs") {
                    Some(_) => reader
                        .array("typed_inputs")?
                        .iter()
                        .map(TypedDeliveryProvenance::decode)
                        .collect::<Result<Vec<_>, _>>()?,
                    None => Vec::new(),
                },
                admission: match reader.optional_member("admission") {
                    Some(_) => Some(
                        reader
                            .array("admission")?
                            .iter()
                            .map(|item| {
                                BodyReader::item(
                                    "admission",
                                    item,
                                    crate::consumer_inputs::AdmittedInput::decode,
                                )
                            })
                            .collect::<Result<Vec<_>, _>>()?,
                    ),
                    None => None,
                },
            })
        })?;
        validate_typed_deliveries(&decoded.inputs, &decoded.typed_deliveries)?;
        Ok(decoded)
    }
}

fn validate_typed_deliveries(
    ordinary: &[ResolvedInput],
    typed: &[TypedDeliveryProvenance],
) -> Result<(), RecordDecodeError> {
    let invalid = || RecordDecodeError::UnexpectedShape {
        member: "typed_inputs".to_owned(),
        expected: "sorted, distinct invocation deliveries with non-colliding destinations",
    };
    let canonical: Vec<_> = typed
        .iter()
        .map(TypedDeliveryProvenance::canonical_bytes)
        .collect();
    if canonical.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(invalid());
    }
    let mut targets = Vec::new();
    let mut environment = std::collections::BTreeSet::new();
    for delivery in typed {
        match delivery.target() {
            TypedDeliveryTarget::View(target) => {
                if ordinary
                    .iter()
                    .any(|input| containment(target, input.target()).is_some())
                    || targets
                        .iter()
                        .any(|prior| containment(target, prior).is_some())
                {
                    return Err(invalid());
                }
                targets.push(target.clone());
            }
            TypedDeliveryTarget::Environment(name) => {
                if name.as_str().starts_with("GIWRI_") || !environment.insert(name.as_str()) {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(())
}

/// Makes one Activation's resolved input set authoritative.
///
/// The Waking that follows names this record, and §4.1 requires the inputs it
/// names to be durably reconstructable — so the set becomes durable *before*
/// the attempt that executes against it, in its own transaction. There is
/// nothing atomic to group it with: it is one fact about one Activation, true
/// whether or not any attempt ever follows.
///
/// # Errors
///
/// Returns [`InputResolutionError::Storage`] when the body could not be
/// preserved or the admission could not finalize.
pub fn record_resolved_inputs<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    resolved: &ResolvedInputSet,
) -> Result<Finalized, InputResolutionError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let preserved = content.preserve(ResolvedInputSet::DOMAIN, &resolved.to_canonical_bytes())?;
    let mut transaction = registry.begin()?;
    transaction.admit(resolved.id(), preserved)?;
    Ok(transaction.finalize()?)
}

/// Assembles one Activation's declared immutable inputs into its resolved
/// input set, in canonical order.
///
/// # Errors
///
/// Returns [`InputResolutionError::OverlappingTargets`] when two inputs land on
/// one node of the view or one beneath the other. Validation refuses every such
/// Ritual, so this is a caller's fault and never a semantic outcome.
pub fn resolve_inputs(
    activation: ActivationId,
    bound: &[BoundInput],
    stdin: Option<ResolvedStdin>,
) -> Result<ResolvedInputSet, InputResolutionError> {
    let mut inputs: Vec<ResolvedInput> = bound.iter().map(BoundInput::resolved).collect();
    inputs.sort_by(|left, right| left.canonical_key().cmp(&right.canonical_key()));
    for (index, first) in inputs.iter().enumerate() {
        if let Some(second) = inputs[index + 1..]
            .iter()
            .find(|second| containment(first.target(), second.target()).is_some())
        {
            return Err(InputResolutionError::OverlappingTargets {
                first: first.target().clone(),
                second: second.target().clone(),
            });
        }
    }
    Ok(ResolvedInputSet {
        id: RecordId::generate(RecordKind::ResolvedInputSet),
        activation,
        continuation: None,
        observed_at: Some(current_timestamp()),
        inputs,
        stdin,
        typed_deliveries: Vec::new(),
        admission: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataflow_fixture as fixture;
    use crate::{VerifiedTypedValue, prepare_typed_inputs};
    use std::collections::BTreeMap;

    /// The source-class law holds in the read direction too: a recorded input
    /// whose provenance belongs to a family its declared source class does not
    /// resolve against is refused, exactly as [`PredecessorValue::new`] refuses
    /// to build one.
    #[test]
    fn a_recorded_input_reads_back_whole_and_refuses_a_misattributed_provenance() {
        let (store, _) = fixture::store();
        let payload = fixture::file(&store, b"hello");
        let set = fixture::resolved_set(&[fixture::bound(
            "artifacts",
            "/app/out.txt",
            fixture::file_value(payload),
        )])
        .expect("one input composes with nothing");

        let round_trip = ResolvedInputSet::decode(&set.to_canonical_bytes())
            .expect("what was written reads back");
        assert_eq!(round_trip, set);
        assert_eq!(
            round_trip.continuation(),
            None,
            "legacy bodies remain readable"
        );

        let malformed_member = String::from_utf8(set.to_canonical_bytes())
            .expect("canonical JSON is UTF-8")
            .replace("\"access\":\"read\"", "\"access\":\"not-an-access-mode\"");
        assert!(
            ResolvedInputSet::decode(malformed_member.as_bytes()).is_err(),
            "a malformed member inside the inputs array refuses the whole record"
        );

        let continuation = ExecutionContinuationId::generate();
        let owned = set.clone().in_continuation(continuation);
        let owned_bytes = owned.to_canonical_bytes();
        let owned_read = ResolvedInputSet::decode(&owned_bytes).expect("ownership reads back");
        assert_eq!(owned_read, owned);
        assert_eq!(owned_read.continuation(), Some(continuation));

        let foreign_owner = RecordId::generate(RecordKind::Activation).to_string();
        let malformed_owner = String::from_utf8(owned_bytes)
            .expect("canonical JSON is UTF-8")
            .replace(&continuation.to_string(), &foreign_owner);
        assert_eq!(
            ResolvedInputSet::decode(malformed_owner.as_bytes()).expect_err("bad owner refused"),
            RecordDecodeError::UnreadableValue {
                member: "continuation".to_owned(),
                value: foreign_owner,
            }
        );

        // And the body's own identity is held to this family. The registry is
        // content-opaque by contract, so a body admitted under another family's
        // name is exactly as durable as a truthful one; the decoder is where
        // that pairing is checked at all, and it used to accept any identity
        // that merely parsed.
        let written = String::from_utf8(set.to_canonical_bytes()).expect("canonical JSON is UTF-8");
        for foreign in [
            RecordKind::TerminalDisposition,
            RecordKind::Capture,
            RecordKind::WakingResult,
        ] {
            let substituted = written.replace(
                &set.id().to_string(),
                &RecordId::generate(foreign).to_string(),
            );
            assert!(
                ResolvedInputSet::decode(substituted.as_bytes()).is_err(),
                "a {foreign} identity was read as a resolved input set"
            );
        }

        let misattributed = CanonicalJson::object_of_distinct_members(vec![
            member("access", CanonicalJson::string(AccessMode::Read.keyword())),
            member(
                "provenance",
                CanonicalJson::string(RecordId::generate(RecordKind::WakingResult).to_string()),
            ),
            member("slot", CanonicalJson::string("artifacts")),
            member(
                "source",
                CanonicalJson::string(ValueSource::Resolution.keyword()),
            ),
            member("target", CanonicalJson::string("/app/out.txt")),
            member("value", fixture::file_value(payload).to_canonical_value()),
        ]);
        assert_eq!(
            ResolvedInput::decode("inputs", &misattributed).unwrap_err(),
            RecordDecodeError::UnexpectedShape {
                member: "provenance".to_owned(),
                expected: "a provenance record of the family this source class resolves against",
            }
        );
    }

    fn typed_input(text: &str) -> giwri_grammar::TypedInput {
        let table: toml::Table = toml::from_str(text).expect("typed input table parses");
        let text_of = |key: &str| table.get(key).and_then(toml::Value::as_str);
        let source = giwri_grammar::InputValueSource::Semantic(
            giwri_grammar::ValueSource::parse(text_of("from").expect("a typed source"))
                .expect("typed source parses"),
        );
        let delivery = match text_of("env") {
            Some(env) => giwri_grammar::InputDelivery::Environment(
                giwri_grammar::EnvironmentVariableName::new(env).expect("environment name"),
            ),
            None => giwri_grammar::InputDelivery::Materialized {
                target: giwri_grammar::ViewPath::new(text_of("target").expect("a target"))
                    .expect("view path"),
                access: giwri_grammar::AccessMode::Read,
            },
        };
        giwri_grammar::TypedInput { source, delivery }
    }

    #[test]
    fn typed_delivery_descriptors_are_canonical_and_fail_closed() {
        let (content, _) = fixture::store();
        let source = giwri_grammar::ValueSource::Invocation(Name::new("tier").unwrap());
        let record = RecordId::generate(RecordKind::InvocationValues);
        let value =
            VerifiedTypedValue::opaque_json(source.clone(), record, CanonicalJson::string("high"))
                .unwrap();
        let declaration =
            typed_input("from = 'invocation.tier'\ntarget = '/in/tier.json'\naccess = 'read'");
        let prepared = prepare_typed_inputs(
            &content,
            &[declaration],
            &[value],
            &BTreeMap::new(),
            &[],
            &[],
        )
        .unwrap();
        let set = fixture::reading(&[], None)
            .unwrap()
            .with_typed_deliveries(prepared.provenance().to_vec());
        let rendered = String::from_utf8(set.to_canonical_bytes()).unwrap();
        let descriptor = String::from_utf8(
            prepared.provenance()[0]
                .to_canonical_value()
                .to_canonical_bytes(),
        )
        .unwrap();
        let duplicate = rendered.replace(
            &format!("\"typed_inputs\":[{descriptor}]"),
            &format!("\"typed_inputs\":[{descriptor},{descriptor}]"),
        );
        assert!(ResolvedInputSet::decode(duplicate.as_bytes()).is_err());

        let later_target = descriptor.replace("/in/tier.json", "/in/zzz.json");
        let unsorted = rendered.replace(
            &format!("\"typed_inputs\":[{descriptor}]"),
            &format!("\"typed_inputs\":[{later_target},{descriptor}]"),
        );
        assert!(ResolvedInputSet::decode(unsorted.as_bytes()).is_err());

        let impossible = rendered.replace("canonical_json_file", "json_environment_utf8");
        assert!(ResolvedInputSet::decode(impossible.as_bytes()).is_err());
    }

    #[test]
    fn typed_delivery_validation_refuses_colliding_paths_and_environment_names() {
        use crate::{VerifiedTypedValue, prepare_typed_inputs};

        let (content, _) = fixture::store();
        let prepare_one = |argument: &str, delivery: &str| {
            let source = giwri_grammar::ValueSource::Invocation(fixture::name(argument));
            let value = VerifiedTypedValue::json(
                source.clone(),
                RecordId::generate(RecordKind::InvocationValues),
                CanonicalJson::string("value"),
                giwri_grammar::JsonShape::String { max_bytes: 16 },
            )
            .unwrap();
            let authored = format!("from = 'invocation.{argument}'\n{delivery}");
            let input = typed_input(&authored);
            let prepared =
                prepare_typed_inputs(&content, &[input], &[value], &BTreeMap::new(), &[], &[])
                    .unwrap();
            prepared.provenance()[0].clone()
        };

        let mut colliding_paths = vec![
            prepare_one("alpha", "target = '/in/shared.json'\naccess = 'read'"),
            prepare_one("beta", "target = '/in/shared.json'\naccess = 'read'"),
        ];
        colliding_paths.sort_by_key(TypedDeliveryProvenance::canonical_bytes);
        assert!(validate_typed_deliveries(&[], &colliding_paths).is_err());

        let mut colliding_environment = vec![
            prepare_one("alpha", "env = 'MODEL_TIER'"),
            prepare_one("beta", "env = 'MODEL_TIER'"),
        ];
        colliding_environment.sort_by_key(TypedDeliveryProvenance::canonical_bytes);
        assert!(validate_typed_deliveries(&[], &colliding_environment).is_err());

        let valid_environment = prepare_one("gamma", "env = 'MODEL_TIER'");
        let encoded = String::from_utf8(valid_environment.canonical_bytes()).unwrap();
        let reserved = encoded.replace("MODEL_TIER", "GIWRI_INTERNAL");
        let reserved = CanonicalJson::parse(reserved.as_bytes()).unwrap();
        let reserved = TypedDeliveryProvenance::decode(&reserved).unwrap();
        assert!(validate_typed_deliveries(&[], &[reserved]).is_err());
    }

    /// Disjoint inputs become one set, recorded in canonical order and
    /// exactly as bound.
    #[test]
    fn disjoint_projections_become_one_resolved_input_set() {
        let (store, _) = fixture::store();
        let config = fixture::file(&store, b"{}");
        let assets = fixture::tree(&store, &[("logo.svg", config)]);
        let workspace = fixture::tree(&store, &[("config.json", config), ("assets", assets)]);

        let set = fixture::resolved_set(&[
            fixture::bound("workspace", "/app", fixture::tree_value(workspace)),
            // A sibling that shares the text prefix of the tree, not its node.
            fixture::bound("config", "/apple.json", fixture::file_value(config)),
            fixture::bound("notes", "/notes.md", fixture::file_value(config)),
        ])
        .expect("disjoint targets always resolve");

        assert_eq!(set.inputs().len(), 3);
        assert_eq!(set.id().kind(), RecordKind::ResolvedInputSet);
        // Canonical order is by target node, not by the order bound.
        assert_eq!(
            set.inputs()
                .iter()
                .map(|input| input.target().as_node())
                .collect::<Vec<_>>(),
            ["/app", "/apple.json", "/notes.md"]
        );

        let first = &set.inputs()[0];
        assert_eq!(first.slot().as_str(), "workspace");
        assert_eq!(first.source(), ValueSource::Resolution);
        assert_eq!(first.access(), AccessMode::Read);
        assert_eq!(first.value().content(), workspace);
        assert_eq!(first.provenance().kind(), RecordKind::ActivationResolution);
        assert!(first.to_string().contains("resolution workspace -> /app"));
        assert!(format!("{set:?}").contains("ResolvedInputSet"));
        assert_eq!(
            ResolvedInputSet::DOMAIN,
            giwri_domain::DigestDomain::ResolvedInputSet
        );
    }

    /// Validation refuses overlapping input targets, so a set that offers
    /// them is a caller's fault: refused whatever the values, never a set, and
    /// never a semantic outcome.
    #[test]
    fn overlapping_targets_never_produce_a_resolved_input_set() {
        let (store, _) = fixture::store();
        let held = fixture::file(&store, b"{}");
        let workspace = fixture::tree(&store, &[("config.json", held)]);
        // Canonical order is by node, then slot: `config` sorts before
        // `workspace` when both name one node.
        for (broad, narrow, first, second) in [
            ("/app", "/app/config.json", "/app", "/app/config.json"),
            ("/app", "/app/", "/app/", "/app"),
        ] {
            // Even a narrow value the tree already holds is refused.
            let fault = resolve_inputs(
                ActivationId::generate(),
                &[
                    fixture::bound("config", narrow, fixture::file_value(held)),
                    fixture::bound("workspace", broad, fixture::tree_value(workspace)),
                ],
                None,
            )
            .expect_err("overlapping targets are refused");
            assert_eq!(
                fault,
                InputResolutionError::OverlappingTargets {
                    first: ViewPath::new(first).unwrap(),
                    second: ViewPath::new(second).unwrap(),
                },
                "reported in canonical order"
            );
            assert!(
                fault
                    .to_string()
                    .contains("the inputs of one Summon must have disjoint targets"),
                "{fault}"
            );
        }
    }

    /// §6 and §20.8: a retry executes against the recorded set, and newer
    /// values recorded meanwhile cannot reach it.
    #[test]
    fn a_retry_executes_against_the_recorded_set_not_a_fresh_resolution() {
        let (store, _) = fixture::store();
        let original = fixture::file(&store, b"original");
        let newer = fixture::file(&store, b"newer");

        let bound = [fixture::bound(
            "workspace",
            "/app",
            fixture::file_value(original),
        )];
        let set = fixture::resolved_set(&bound).expect("one input never overlaps");
        let recorded: Vec<_> = set.inputs().to_vec();

        // Another branch records a newer value at the same declared target.
        let later = fixture::resolved_set(&[fixture::bound(
            "workspace",
            "/app",
            fixture::file_value(newer),
        )])
        .expect("and so does the newer one");
        assert_eq!(later.inputs()[0].value().content(), newer);

        // The Activation's own set is untouched, and that is what a retry reads.
        assert_eq!(set.inputs(), recorded.as_slice());
        assert_eq!(set.inputs()[0].value().content(), original);
        assert_ne!(
            set.inputs()[0].provenance(),
            later.inputs()[0].provenance(),
            "the newer value is a different recorded fact entirely"
        );
    }

    /// The runtime half of the source-class law. Static validation established
    /// the declared source can supply this class; this establishes the value
    /// offered is it.
    #[test]
    fn a_value_must_arrive_through_the_source_class_that_can_supply_it() {
        let (store, _) = fixture::store();
        let value = fixture::file_value(fixture::file(&store, b"x"));

        // `from` resolves against an ActivationResolution.
        let resolution = PredecessorValue::new(
            ValueSource::Resolution,
            RecordId::generate(RecordKind::ActivationResolution),
            fixture::name("workspace"),
            value,
        )
        .expect("an ordinary resolution value");
        assert_eq!(resolution.source(), ValueSource::Resolution);
        assert_eq!(resolution.slot().as_str(), "workspace");
        assert_eq!(resolution.value(), value);
        assert_eq!(
            resolution.provenance().kind(),
            RecordKind::ActivationResolution
        );

        // `evidence-from` resolves against the triggering failed Waking.
        PredecessorValue::new(
            ValueSource::Evidence,
            RecordId::generate(RecordKind::WakingResult),
            fixture::name("workspace"),
            value,
        )
        .expect("retained evidence of a failed attempt");

        // A Capture Summon's value is authoritative through the Capture
        // observation that recorded it. There is no Activation resolution
        // behind an engine-side boundary transition to borrow instead.
        let captured = PredecessorValue::new(
            ValueSource::Capture,
            RecordId::generate(RecordKind::Capture),
            fixture::name("workspace"),
            value,
        )
        .expect("an explicit Capture Summon's observed value");
        assert_eq!(captured.source(), ValueSource::Capture);
        assert_eq!(captured.provenance().kind(), RecordKind::Capture);

        // Neither may borrow the other's authority.
        for (source, provenance) in [
            (ValueSource::Resolution, RecordKind::WakingResult),
            (ValueSource::Evidence, RecordKind::ActivationResolution),
            (ValueSource::Capture, RecordKind::ActivationResolution),
            (ValueSource::Resolution, RecordKind::Capture),
            // Nor may a bare terminal disposition supply either class.
            (ValueSource::Resolution, RecordKind::TerminalDisposition),
            (ValueSource::Evidence, RecordKind::TerminalDisposition),
        ] {
            let fault = PredecessorValue::new(
                source,
                RecordId::generate(provenance),
                fixture::name("workspace"),
                value,
            )
            .expect_err("the provenance family cannot supply this class");
            assert_eq!(
                fault,
                InputResolutionError::MisattributedSource {
                    declared: source,
                    found: provenance,
                }
            );
        }
        assert!(
            PredecessorValue::new(
                ValueSource::Resolution,
                RecordId::generate(RecordKind::WakingResult),
                fixture::name("workspace"),
                value,
            )
            .expect_err("refused")
            .to_string()
            .contains("resolves against activation_resolution")
        );
    }

    #[test]
    fn a_binding_only_accepts_the_value_it_declares() {
        let (store, _) = fixture::store();
        let value = fixture::file_value(fixture::file(&store, b"x"));
        let binding = fixture::binding("workspace", "/app", ValueSource::Resolution);

        let wrong_class = BoundInput::new(
            binding.clone(),
            PredecessorValue::new(
                ValueSource::Evidence,
                RecordId::generate(RecordKind::WakingResult),
                fixture::name("workspace"),
                value,
            )
            .expect("evidence"),
        )
        .expect_err("this binding declares an ordinary resolution input");
        assert_eq!(
            wrong_class,
            InputResolutionError::MismatchedSourceClass {
                declared: ValueSource::Resolution,
                offered: ValueSource::Evidence,
            }
        );
        assert!(wrong_class.to_string().contains("declares 'resolution'"));

        let wrong_slot = BoundInput::new(
            binding,
            PredecessorValue::new(
                ValueSource::Resolution,
                RecordId::generate(RecordKind::ActivationResolution),
                fixture::name("report"),
                value,
            )
            .expect("a resolution value"),
        )
        .expect_err("this binding declares the workspace slot");
        assert_eq!(
            wrong_slot,
            InputResolutionError::MismatchedSlot {
                declared: fixture::name("workspace"),
                offered: fixture::name("report"),
            }
        );
        assert!(wrong_slot.to_string().contains("slot 'workspace'"));
    }

    #[test]
    fn an_activation_with_no_declared_inputs_resolves_to_an_empty_set() {
        let set = fixture::resolved_set(&[]).expect("nothing overlaps nothing");
        assert_eq!(set.inputs(), []);
        assert!(
            String::from_utf8(set.to_canonical_bytes())
                .expect("UTF-8")
                .contains(r#""inputs":[]"#)
        );
    }

    #[test]
    fn a_resolved_input_set_body_is_pinned_to_exactly_these_bytes() {
        let (store, _) = fixture::store();
        let payload = fixture::file(&store, b"{}");
        let set = fixture::resolved_set(&[fixture::bound(
            "workspace",
            "/app/",
            fixture::file_value(payload),
        )])
        .expect("one input never overlaps");
        let encoded = String::from_utf8(set.to_canonical_bytes()).expect("UTF-8");
        let observed_at = set.observed_at().expect("new facts have a timestamp");
        assert_eq!(observed_at.clock(), giwri_domain::ClockQuality::Unknown);

        assert_eq!(
            encoded,
            format!(
                concat!(
                    r#"{{"activation":"{activation}","id":"{id}","inputs":[{{"#,
                    r#""access":"read","provenance":"{provenance}","slot":"workspace","#,
                    r#""source":"resolution","target":"/app","#,
                    r#""value":{{"content":"{payload}","kind":"file"}}}}],"observed_at":{{"clock":"unknown","utc_ms":{utc_ms}}},"schema":1}}"#
                ),
                activation = set.activation(),
                id = set.id(),
                provenance = set.inputs()[0].provenance(),
                payload = payload,
                utc_ms = observed_at.utc_ms(),
            )
        );
        let legacy_member = format!(
            r#","observed_at":{{"clock":"unknown","utc_ms":{}}}"#,
            observed_at.utc_ms()
        );
        let legacy = encoded.replace(&legacy_member, "");
        let decoded = ResolvedInputSet::decode(legacy.as_bytes())
            .expect("legacy fact without chronology remains readable");
        assert_eq!(decoded.observed_at(), None);
        assert_eq!(decoded.to_canonical_bytes(), legacy.as_bytes());
        // The canonical target is the node, not the authored trailing slash:
        // two spellings of one target must not encode as two facts.
        assert!(!encoded.contains(r#""target":"/app/""#));
    }

    /// A stdin declaration is dataflow with no target, and the record says so:
    /// the member is present with a source, a provenance, a slot and a value,
    /// and it carries no `target` and no `access` because there are none.
    #[test]
    fn a_resolved_standard_input_round_trips_and_states_no_target() {
        let (content, _) = fixture::store();
        let payload = fixture::file(&content, b"the declared value");
        let provenance = fixture::provenance();
        let supply = PredecessorValue::new(
            ValueSource::Resolution,
            provenance,
            fixture::name("value"),
            fixture::file_value(payload),
        )
        .expect("a resolution value");
        let stdin = ResolvedStdin::new(fixture::name("value"), &supply).expect("one slot");

        assert_eq!(stdin.source(), ValueSource::Resolution);
        assert_eq!(stdin.provenance(), provenance);
        assert_eq!(stdin.slot(), &fixture::name("value"));
        assert_eq!(stdin.value(), fixture::file_value(payload));

        let set = fixture::reading(&[], Some(stdin.clone()))
            .expect("one value with no target overlaps nothing");

        let rendered = String::from_utf8(set.to_canonical_bytes()).expect("canonical bytes");
        assert!(rendered.contains(r#""stdin":{"provenance""#), "{rendered}");
        assert!(
            !rendered.contains("\"target\"") && !rendered.contains("\"access\""),
            "a value with no target states neither: {rendered}"
        );

        let read = ResolvedInputSet::decode(&set.to_canonical_bytes()).expect("it reads back");
        assert_eq!(read.stdin(), Some(&stdin));
        assert_eq!(read, set);

        let none = fixture::reading(&[], None).expect("nothing overlaps nothing");
        assert_eq!(none.stdin(), None);
        assert!(
            !String::from_utf8(none.to_canonical_bytes())
                .unwrap()
                .contains("stdin"),
            "an omitted declaration is absent rather than null"
        );
    }

    /// The same source-class law every resolved value answers to, applied to
    /// the one that reaches a payload's standard input.
    #[test]
    fn a_standard_input_whose_provenance_is_the_wrong_family_is_refused() {
        let (content, _) = fixture::store();
        let payload = fixture::file(&content, b"value");
        let supply = PredecessorValue::new(
            ValueSource::Resolution,
            fixture::provenance(),
            fixture::name("value"),
            fixture::file_value(payload),
        )
        .expect("a resolution value");

        assert_eq!(
            ResolvedStdin::new(fixture::name("other"), &supply).unwrap_err(),
            InputResolutionError::MismatchedSlot {
                declared: fixture::name("other"),
                offered: fixture::name("value"),
            },
            "the declaration and its supply must name one slot"
        );

        let set = fixture::reading(
            &[],
            Some(ResolvedStdin::new(fixture::name("value"), &supply).unwrap()),
        )
        .expect("one value overlaps nothing");
        let misattributed = String::from_utf8(set.to_canonical_bytes())
            .unwrap()
            .replace("activation_resolution:", "capture:");
        assert_eq!(
            ResolvedInputSet::decode(misattributed.as_bytes()).unwrap_err(),
            RecordDecodeError::UnexpectedShape {
                member: "provenance".to_owned(),
                expected: "a provenance record of the family this source class resolves against",
            }
        );
    }
}
