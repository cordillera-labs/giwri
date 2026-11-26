//! What an Activation's inputs are, decided before anything else may happen to
//! it.
//!
//! `docs/control-execution-semantics.md` freezes this ordering:
//!
//! ```text
//! causal predecessors resolve
//!         |
//! assemble declared immutable input projections
//!         |
//!         +-- contradictory -> input_conflicted, no ResolvedInputSet, no Waking
//!         |
//!         +-- coherent -> construct immutable ResolvedInputSet
//! ```
//!
//! [`resolve_inputs`] is that fork, and its return type is the whole point:
//! [`Resolution`] is one or the other and never a partially valid set. §4.2 is
//! explicit that "a failed input resolution is not represented as though a valid
//! `ResolvedInputSet` had existed", so there is no constructor anywhere that can
//! produce a [`ResolvedInputSet`] holding inputs that were never proved to
//! cohere.
//!
//! # Routing is by immutable value reference
//!
//! > **Data flows through a Ritual by immutable value reference, never by
//! > mutable pathname, producer name, scheduler order, or "latest result."**
//!
//! Nothing in this module searches for a value. A caller hands over
//! [`RoutedInput`]s, each pairing one declared [`EdgeBinding`] with the exact
//! [`PredecessorValue`] its producer's recorded fact supplies — the value, and
//! the [`RecordId`] of the record that made it authoritative. There is no map
//! from producer names to current state to consult, no ordering to prefer, and
//! no "most recent" anything. That is a structural property of the interface
//! rather than a rule this code remembers to follow.
//!
//! [`RoutedInput::new`] enforces the runtime half of the source-class law that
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

use crate::edge_obligation_record::EdgeBindingDestination;
use crate::input_conflict::{InputConflictFact, OverlapWitness, WitnessedOverlap};
use crate::projection::{Coherence, ImmutableValue, Projection, compose};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, activation_observation_members, body, current_timestamp, member,
    optional_timestamp, parsed, record_identity,
};
use crate::typed_input_delivery::{TypedDeliveryProvenance, TypedDeliveryTarget};
use crate::{EdgeBindingReference, EdgeBindingSourceReference};

/// The record family whose recorded fact makes a value of one source class
/// authoritative.
///
/// This is the closed V1 matrix from "Evidence inputs — settled for V1", in the
/// only form runtime resolution needs: `from` values come from an
/// `ActivationResolution`, `evidence-from` values from the triggering failed
/// Waking's `WakingResult`, and a Capture Summon's engine-produced value from
/// the recorded `Capture` fact that produced it.
const fn provenance_kind(source: ValueSource) -> RecordKind {
    match source {
        ValueSource::Resolution => RecordKind::ActivationResolution,
        ValueSource::Capture => RecordKind::Capture,
        ValueSource::Evidence => RecordKind::WakingResult,
    }
}

/// Failure of one Activation's input resolution that is *not* a contradiction.
///
/// A contradiction is a legitimate terminal control outcome and travels as
/// [`Resolution::Conflicted`]; everything here is a routing or storage fault
/// instead. §4.2 draws that line deliberately: input conflict "fails
/// semantically rather than as an engine/staging error", so the two must not
/// share a channel.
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
    /// The store could not answer while the projections were being composed.
    Storage(StoreError),
}

impl fmt::Display for InputResolutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MisattributedSource { declared, found } => write!(
                f,
                "a '{}' input resolves against {}, not {found}",
                declared.keyword(),
                provenance_kind(*declared)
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
/// `provenance` is the immutable value reference dataflow routes by. It names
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
        if provenance.kind() == provenance_kind(source) {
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
pub struct RoutedInput {
    binding: EdgeBinding,
    supply: PredecessorValue,
}

impl RoutedInput {
    /// Pairs a declared binding with the value routed into it.
    ///
    /// # Errors
    ///
    /// Returns [`InputResolutionError::MismatchedSourceClass`] or
    /// [`InputResolutionError::MismatchedSlot`] when the offered value is not
    /// the one this binding declares. Static validation established that the
    /// route *can* carry this class of value; this is the runtime half, which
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

    /// Project this realized input into the exact typed source selector an
    /// `EdgeObligation` must retain before dispatch. The projection uses the
    /// provenance already paired with the value; it performs no producer or
    /// registry lookup.
    ///
    /// # Errors
    ///
    /// Returns a record-shape error if the already-validated source and
    /// provenance cannot form a closed obligation selector.
    pub fn edge_binding_reference(&self) -> Result<EdgeBindingReference, RecordDecodeError> {
        let source = match self.supply.source() {
            ValueSource::Resolution => EdgeBindingSourceReference::ActivationResolution {
                resolution: self.supply.provenance(),
                slot: self.binding.slot.clone(),
            },
            ValueSource::Capture => EdgeBindingSourceReference::Capture {
                capture: self.supply.provenance(),
            },
            ValueSource::Evidence => EdgeBindingSourceReference::Evidence {
                waking_result: self.supply.provenance(),
                slot: self.binding.slot.clone(),
            },
        };
        EdgeBindingReference::new(
            EdgeBindingDestination::View {
                target: self.binding.target.clone(),
                access: self.binding.access,
            },
            source,
        )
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
    if provenance.kind() == provenance_kind(source) {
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
/// the payload as an ephemeral descriptor, which is why the overlap and
/// conflict walks have nothing of this value to see — a value with no target
/// cannot overlap one that has a target.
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
///
/// This is also the shape a conflict witness names its participating sources
/// with, so `--why` describes a contradicting input in exactly the vocabulary a
/// coherent one is recorded in.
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

    /// The projection this input contributes to the execution view.
    #[must_use]
    pub fn projection(&self) -> Projection {
        Projection::new(self.target.clone(), self.value, self.access)
    }

    /// The order inputs are composed and recorded in.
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
        validate_typed_deliveries(
            &decoded.inputs,
            &decoded.typed_deliveries,
            decoded.stdin.is_some(),
        )?;
        Ok(decoded)
    }
}

fn validate_typed_deliveries(
    ordinary: &[ResolvedInput],
    typed: &[TypedDeliveryProvenance],
    has_resolved_stdin: bool,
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
    let mut has_stdin = has_resolved_stdin;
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
            TypedDeliveryTarget::Stdin => {
                if has_stdin {
                    return Err(invalid());
                }
                has_stdin = true;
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

/// What assembling an Activation's declared immutable inputs decided.
///
/// There is no third arm and no partial one. Either the projections compose
/// into one execution view, or they contradict and the Activation is terminal
/// before a Waking could exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// The projections compose. Reuse planning may now be reached.
    Coherent(ResolvedInputSet),
    /// The projections contradict. No `ResolvedInputSet` exists, no reuse
    /// planning is reached, and no Waking is authorized.
    Conflicted(InputConflictFact),
}

impl Resolution {
    /// The coherent input set, or `None` when the projections contradicted.
    #[must_use]
    pub fn coherent(self) -> Option<ResolvedInputSet> {
        match self {
            Self::Coherent(set) => Some(set),
            Self::Conflicted(_) => None,
        }
    }
}

/// Assembles one Activation's declared immutable inputs into a coherent
/// execution view, or into the fact that they contradict.
///
/// Every pair of inputs is composed, in canonical order, and *every*
/// contradiction is witnessed rather than only the first: a user asking why an
/// Activation conflicted deserves the whole disagreement, and collecting all of
/// them keeps the witness independent of which pair happened to be examined
/// first.
///
/// # Errors
///
/// Returns [`InputResolutionError::Storage`] when the store could not answer
/// while a broad projection was being walked. A contradiction is not an error:
/// it is [`Resolution::Conflicted`].
pub fn resolve_inputs<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    activation: ActivationId,
    routed: &[RoutedInput],
    stdin: Option<ResolvedStdin>,
) -> Result<Resolution, InputResolutionError> {
    let mut inputs: Vec<ResolvedInput> = routed.iter().map(RoutedInput::resolved).collect();
    inputs.sort_by(|left, right| left.canonical_key().cmp(&right.canonical_key()));

    let mut overlaps = Vec::new();
    for (index, first) in inputs.iter().enumerate() {
        for second in &inputs[index + 1..] {
            if let Coherence::Contradict(overlap) =
                compose(content, &first.projection(), &second.projection())?
            {
                overlaps.push(WitnessedOverlap::new(
                    first.clone(),
                    second.clone(),
                    overlap,
                ));
            }
        }
    }

    if overlaps.is_empty() {
        Ok(Resolution::Coherent(ResolvedInputSet {
            id: RecordId::generate(RecordKind::ResolvedInputSet),
            activation,
            continuation: None,
            observed_at: Some(current_timestamp()),
            inputs,
            stdin,
            typed_deliveries: Vec::new(),
            admission: None,
        }))
    } else {
        Ok(Resolution::Conflicted(InputConflictFact::new(
            RecordId::generate(RecordKind::InputConflict),
            activation,
            OverlapWitness::new(overlaps),
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataflow_fixture as fixture;
    use crate::projection::Disagreement;
    use crate::{VerifiedTypedValue, prepare_typed_inputs};
    use giwri_grammar::Containment;
    use std::collections::BTreeMap;

    /// The source-class law holds in the read direction too: a recorded input
    /// whose provenance belongs to a family its declared source class does not
    /// resolve against is refused, exactly as [`PredecessorValue::new`] refuses
    /// to build one.
    #[test]
    fn a_recorded_input_reads_back_whole_and_refuses_a_misattributed_provenance() {
        let (store, _) = fixture::store();
        let payload = fixture::file(&store, b"hello");
        let set = fixture::coherent(
            &store,
            &[fixture::routed(
                "artifacts",
                "/app/out.txt",
                fixture::file_value(payload),
            )],
        )
        .expect("one input composes with nothing");

        let round_trip = ResolvedInputSet::decode(&set.to_canonical_bytes())
            .expect("what was written reads back");
        assert_eq!(round_trip, set);
        assert_eq!(
            round_trip.continuation(),
            None,
            "legacy bodies remain readable"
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
            RecordKind::InputConflict,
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

    #[test]
    fn typed_delivery_descriptors_are_canonical_and_fail_closed() {
        let (content, _) = fixture::store();
        let source = giwri_grammar::ValueSource::Invocation(Name::new("tier").unwrap());
        let record = RecordId::generate(RecordKind::InvocationValues);
        let value =
            VerifiedTypedValue::opaque_json(source.clone(), record, CanonicalJson::string("high"))
                .unwrap();
        let declaration = giwri_grammar::TypedInput::from_authored(
            &toml::Value::Table(
                toml::from_str(
                    "from = 'invocation.tier'\ntarget = '/in/tier.json'\naccess = 'read'",
                )
                .unwrap(),
            ),
            "input",
        )
        .unwrap();
        let prepared = prepare_typed_inputs(
            &content,
            &[declaration],
            None,
            &[value],
            &BTreeMap::new(),
            &[],
            &[],
        )
        .unwrap();
        let set = fixture::reading(&content, &[], None)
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
    fn typed_stdin_descriptor_round_trips_without_a_duplicate_resolved_stdin() {
        use crate::{VerifiedTypedValue, prepare_typed_inputs};

        let (content, _) = fixture::store();
        let source = giwri_grammar::ValueSource::Visit(giwri_grammar::VisitValue::Carry(
            fixture::name("payload"),
        ));
        let record = RecordId::generate(RecordKind::LoopVisit);
        let payload = fixture::file(&content, b"typed stdin");
        let supplied = VerifiedTypedValue::file(source.clone(), record, payload).unwrap();
        let typed_stdin = giwri_grammar::TypedStdin::from_authored(
            &toml::Value::Table(toml::from_str("from = 'visit.payload'").unwrap()),
            "stdin",
        )
        .unwrap();
        let prepared = prepare_typed_inputs(
            &content,
            &[],
            Some(&typed_stdin),
            &[supplied],
            &BTreeMap::new(),
            &[],
            &[],
        )
        .unwrap();
        assert!(matches!(
            prepared.provenance()[0].target(),
            TypedDeliveryTarget::Stdin
        ));

        let set = fixture::reading(&content, &[], None)
            .unwrap()
            .with_typed_deliveries(prepared.provenance().to_vec());
        let decoded = ResolvedInputSet::decode(&set.to_canonical_bytes())
            .expect("the typed descriptor is the authoritative stdin delivery");
        assert_eq!(decoded.typed_deliveries(), prepared.provenance());
        assert_eq!(decoded.stdin(), None);

        let resolved_payload = fixture::file(&content, b"resolved stdin");
        let predecessor = PredecessorValue::new(
            ValueSource::Resolution,
            fixture::provenance(),
            fixture::name("value"),
            fixture::file_value(resolved_payload),
        )
        .unwrap();
        let resolved_stdin = ResolvedStdin::new(fixture::name("value"), &predecessor).unwrap();
        let contradictory = fixture::reading(&content, &[], Some(resolved_stdin))
            .unwrap()
            .with_typed_deliveries(prepared.provenance().to_vec());
        assert!(ResolvedInputSet::decode(&contradictory.to_canonical_bytes()).is_err());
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
            let input = giwri_grammar::TypedInput::from_authored(
                &toml::Value::Table(toml::from_str(&authored).unwrap()),
                "input",
            )
            .unwrap();
            let prepared = prepare_typed_inputs(
                &content,
                &[input],
                None,
                &[value],
                &BTreeMap::new(),
                &[],
                &[],
            )
            .unwrap();
            prepared.provenance()[0].clone()
        };

        let mut colliding_paths = vec![
            prepare_one("alpha", "target = '/in/shared.json'\naccess = 'read'"),
            prepare_one("beta", "target = '/in/shared.json'\naccess = 'read'"),
        ];
        colliding_paths.sort_by_key(TypedDeliveryProvenance::canonical_bytes);
        assert!(validate_typed_deliveries(&[], &colliding_paths, false).is_err());

        let mut colliding_environment = vec![
            prepare_one("alpha", "env = 'MODEL_TIER'"),
            prepare_one("beta", "env = 'MODEL_TIER'"),
        ];
        colliding_environment.sort_by_key(TypedDeliveryProvenance::canonical_bytes);
        assert!(validate_typed_deliveries(&[], &colliding_environment, false).is_err());

        let valid_environment = prepare_one("gamma", "env = 'MODEL_TIER'");
        let encoded = String::from_utf8(valid_environment.canonical_bytes()).unwrap();
        let reserved = encoded.replace("MODEL_TIER", "GIWRI_INTERNAL");
        let reserved = CanonicalJson::parse(reserved.as_bytes()).unwrap();
        let reserved = TypedDeliveryProvenance::decode(&reserved).unwrap();
        assert!(validate_typed_deliveries(&[], &[reserved], false).is_err());
    }

    /// §20.3 and §20.4 through the whole path: converging bindings and a
    /// broad/narrow pair that agrees both yield one set, and that set records
    /// exactly what was routed.
    #[test]
    fn coherent_projections_become_one_resolved_input_set() {
        let (store, _) = fixture::store();
        let config = fixture::file(&store, b"{}");
        let workspace = fixture::tree(&store, &[("config.json", config)]);

        let set = fixture::coherent(
            &store,
            &[
                fixture::routed("workspace", "/app", fixture::tree_value(workspace)),
                // The same file, asserted narrowly inside that tree.
                fixture::routed("config", "/app/config.json", fixture::file_value(config)),
                // And a disjoint target that never meets either.
                fixture::routed("notes", "/notes.md", fixture::file_value(config)),
            ],
        )
        .expect("every projection composes");

        assert_eq!(set.inputs().len(), 3);
        assert_eq!(set.id().kind(), RecordKind::ResolvedInputSet);
        // Canonical order is by target node, not by the order routed.
        assert_eq!(
            set.inputs()
                .iter()
                .map(|input| input.target().as_node())
                .collect::<Vec<_>>(),
            ["/app", "/app/config.json", "/notes.md"]
        );

        let first = &set.inputs()[0];
        assert_eq!(first.slot().as_str(), "workspace");
        assert_eq!(first.source(), ValueSource::Resolution);
        assert_eq!(first.access(), AccessMode::Read);
        assert_eq!(first.value().content(), workspace);
        assert_eq!(first.provenance().kind(), RecordKind::ActivationResolution);
        assert!(first.to_string().contains("resolution workspace -> /app"));
        // And the same routing yields no conflict fact at all.
        assert!(
            fixture::conflicted(
                &store,
                &[fixture::routed(
                    "workspace",
                    "/app",
                    fixture::tree_value(workspace)
                )]
            )
            .is_none(),
            "a coherent resolution records no contradiction"
        );
        assert!(format!("{set:?}").contains("ResolvedInputSet"));
        assert_eq!(
            ResolvedInputSet::DOMAIN,
            giwri_domain::DigestDomain::ResolvedInputSet
        );
    }

    /// §20.5 and §20.6 through the whole path: a contradiction never produces a
    /// set, and the witness names both participating sources.
    #[test]
    fn contradictory_projections_never_produce_a_resolved_input_set() {
        let (store, _) = fixture::store();
        let held = fixture::file(&store, b"{}");
        let other = fixture::file(&store, b"{\"changed\":true}");
        let workspace = fixture::tree(&store, &[("config.json", held)]);

        let fact = fixture::conflicted(
            &store,
            &[
                fixture::routed("workspace", "/app", fixture::tree_value(workspace)),
                fixture::routed("config", "/app/config.json", fixture::file_value(other)),
            ],
        )
        .expect("the narrow value is not what the tree holds");

        // The name of this test, asserted: no set exists on this path.
        assert!(
            fixture::coherent(
                &store,
                &[
                    fixture::routed("workspace", "/app", fixture::tree_value(workspace)),
                    fixture::routed("config", "/app/config.json", fixture::file_value(other)),
                ]
            )
            .is_none(),
            "a contradiction never yields a ResolvedInputSet"
        );

        assert_eq!(fact.witness().overlaps().len(), 1);
        let witnessed = &fact.witness().overlaps()[0];
        assert_eq!(witnessed.first().slot().as_str(), "workspace");
        assert_eq!(witnessed.second().slot().as_str(), "config");
        assert_eq!(witnessed.overlap().relation(), Containment::Contains);
        assert_eq!(witnessed.overlap().disagreement(), Disagreement::Content);
        assert_eq!(witnessed.overlap().held().expect("held").content(), held);
        assert_eq!(witnessed.overlap().asserted().content(), other);
        // The witness carries both source classes and both access semantics.
        assert_eq!(witnessed.first().source(), ValueSource::Resolution);
        assert_eq!(witnessed.first().access(), AccessMode::Read);
    }

    /// Every contradiction is witnessed, not only the first pair examined.
    #[test]
    fn a_witness_carries_every_contradicting_pair() {
        let (store, _) = fixture::store();
        let held = fixture::file(&store, b"{}");
        let first_other = fixture::file(&store, b"one");
        let second_other = fixture::file(&store, b"two");
        let workspace = fixture::tree(&store, &[("config.json", held)]);

        let fact = fixture::conflicted(
            &store,
            &[
                fixture::routed("workspace", "/app", fixture::tree_value(workspace)),
                fixture::routed(
                    "config",
                    "/app/config.json",
                    fixture::file_value(first_other),
                ),
                fixture::routed(
                    "review",
                    "/app/config.json",
                    fixture::file_value(second_other),
                ),
            ],
        )
        .expect("three pairs, all contradicting");
        // broad/config, broad/review, and config/review: three disagreements.
        assert_eq!(fact.witness().overlaps().len(), 3);
    }

    /// §6 and §20.8: a retry executes against the recorded set, and newer
    /// values recorded meanwhile cannot reach it.
    #[test]
    fn a_retry_executes_against_the_recorded_set_not_a_fresh_resolution() {
        let (store, _) = fixture::store();
        let original = fixture::file(&store, b"original");
        let newer = fixture::file(&store, b"newer");

        let routed = [fixture::routed(
            "workspace",
            "/app",
            fixture::file_value(original),
        )];
        let set = fixture::coherent(&store, &routed).expect("one input always coheres");
        let recorded: Vec<_> = set.inputs().to_vec();

        // Another branch records a newer value at the same declared target.
        let later = fixture::coherent(
            &store,
            &[fixture::routed(
                "workspace",
                "/app",
                fixture::file_value(newer),
            )],
        )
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
    /// the route can carry this class; this establishes the value offered is it.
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
            // Nor may an input_conflicted Activation supply either class: it
            // has neither an ActivationResolution nor a triggering Waking.
            (ValueSource::Resolution, RecordKind::InputConflict),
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

        let wrong_class = RoutedInput::new(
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

        let wrong_slot = RoutedInput::new(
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
    fn realized_inputs_project_to_exact_obligation_binding_sources() {
        let (store, _) = fixture::store();
        let value = fixture::file_value(fixture::file(&store, b"payload"));
        for (source, kind) in [
            (ValueSource::Resolution, RecordKind::ActivationResolution),
            (ValueSource::Capture, RecordKind::Capture),
            (ValueSource::Evidence, RecordKind::WakingResult),
        ] {
            let provenance = RecordId::generate(kind);
            let routed = RoutedInput::new(
                fixture::binding("workspace", "/app", source),
                PredecessorValue::new(source, provenance, fixture::name("workspace"), value)
                    .unwrap(),
            )
            .unwrap();
            let binding = routed.edge_binding_reference().unwrap();
            assert!(matches!(
                binding.destination(),
                EdgeBindingDestination::View { target, access }
                    if target.as_node() == "/app" && *access == AccessMode::Read
            ));
            let expected = match source {
                ValueSource::Resolution => EdgeBindingSourceReference::ActivationResolution {
                    resolution: provenance,
                    slot: fixture::name("workspace"),
                },
                ValueSource::Capture => EdgeBindingSourceReference::Capture {
                    capture: provenance,
                },
                ValueSource::Evidence => EdgeBindingSourceReference::Evidence {
                    waking_result: provenance,
                    slot: fixture::name("workspace"),
                },
            };
            assert_eq!(binding.source(), &expected);
        }
    }

    #[test]
    fn a_store_that_cannot_answer_is_a_fault_rather_than_a_contradiction() {
        let (store, _) = fixture::store();
        let payload = fixture::file(&store, b"{}");
        let inner = fixture::tree(&store, &[("main.rs", payload)]);
        let workspace = fixture::tree(&store, &[("src", inner)]);

        let (partial, _) = fixture::store();
        let orphan = store.load_tree(&workspace).expect("loads");
        partial
            .preserve(giwri_domain::DigestDomain::Tree, &orphan.encode())
            .expect("the parent alone");

        let fault = resolve_inputs(
            &partial,
            ActivationId::generate(),
            &[
                fixture::routed("workspace", "/app", fixture::tree_value(workspace)),
                fixture::routed("source", "/app/src/main.rs", fixture::file_value(payload)),
            ],
            None,
        )
        .expect_err("an unanswerable store is not a semantic conflict");
        assert!(matches!(fault, InputResolutionError::Storage(_)));
        assert_ne!(fault.to_string(), "");
        let as_error: &dyn std::error::Error = &fault;
        assert_ne!(as_error.to_string(), "");
    }

    #[test]
    fn an_activation_with_no_declared_inputs_resolves_to_an_empty_set() {
        let (store, _) = fixture::store();
        let set = fixture::coherent(&store, &[]).expect("nothing contradicts nothing");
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
        let set = fixture::coherent(
            &store,
            &[fixture::routed(
                "workspace",
                "/app/",
                fixture::file_value(payload),
            )],
        )
        .expect("one input coheres");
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

        let set = fixture::reading(&content, &[], Some(stdin.clone()))
            .expect("one value with no target contradicts nothing");

        let rendered = String::from_utf8(set.to_canonical_bytes()).expect("canonical bytes");
        assert!(rendered.contains(r#""stdin":{"provenance""#), "{rendered}");
        assert!(
            !rendered.contains("\"target\"") && !rendered.contains("\"access\""),
            "a value with no target states neither: {rendered}"
        );

        let read = ResolvedInputSet::decode(&set.to_canonical_bytes()).expect("it reads back");
        assert_eq!(read.stdin(), Some(&stdin));
        assert_eq!(read, set);

        let none = fixture::reading(&content, &[], None).expect("nothing contradicts nothing");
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
            &content,
            &[],
            Some(ResolvedStdin::new(fixture::name("value"), &supply).unwrap()),
        )
        .expect("one value contradicts nothing");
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
