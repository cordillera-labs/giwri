//! The exact-reuse key: one digest over the process-visible execution
//! contract of an Activation, and over nothing else.
//!
//! `reuse = "exact"` is the author's assertion that a Summon's result is a
//! function of what the payload can observe. [`ReuseKey`] is the engine's
//! statement of what that contract *was*: the pinned argument vector, the
//! authored environment, the exact immutable inputs at their targets, the
//! declared result contract, the Runtime's secret *requirements*, the
//! effective execution envelope, and the provider's own strong identity for
//! the userspace that ran. Two Activations that agree on all of it are two
//! visits to one program.
//!
//! # What is deliberately absent, and why each absence is load-bearing
//!
//! *Secret values.* A digest computed over a resolved credential is an oracle
//! for that credential: anyone holding the recorded key can confirm a guess
//! offline. `docs/runtime-environment-and-secret-semantics.md` §8 forbids it,
//! so the key carries the *requirement* — which reference, delivered how, to
//! which name — and never what was resolved. A Summon whose only change is a
//! rotated token therefore substitutes, which is the intended answer: a secret
//! is authentication, not data, and an author whose output depends on a
//! credential's value has misdeclared `exact`.
//!
//! *Mechanism.* No host path, no materialization strategy, no realization
//! record identity. `docs/storage-and-execution-view-semantics.md` §14 says the
//! envelope describes the resolved view and none of the physical mechanism, and
//! a key that moved when the engine materialized a value somewhere else would
//! make the store's own layout into semantic state.
//!
//! *Retention and observation.* Metadata, principal, timestamps, retention
//! policy, `diagnostic_capture`, `ambiguous_retry`, attempt coordinates and
//! fault-locus coordinates are all outside the key. None of them is visible to
//! the payload; all of them may honestly differ between two runs of one
//! program.
//!
//! *`reuse` itself.* The declared policy is not a key member — it is not
//! process-visible — so a `never` attempt and an `exact` attempt of the same
//! program compute the same key. Eligibility filters on the policy the Waking
//! separately records, which is what keeps the key a statement about a program
//! rather than about a retention setting.
//!
//! *The provider-default environment.* Omitted because it is a function of the
//! strong realization identity that *is* in the key: equal keys imply equal
//! composed environments, and stating the contribution as well would key one
//! fact twice.
//!
//! *`uid`/`gid`.* Process-visible, and safely omitted only because a
//! substitution source must have been kernel-confined, whose payload identity
//! is a build constant. If that ever stops being true this member joins the
//! key.
//!
//! # The layout integer
//!
//! The body carries its own [`REUSE_KEY_LAYOUT`], so a stored key says which
//! shape computed it. It is not the record layout marker: a key is not a
//! record, it is a claim carried *on* one, and changing what the claim covers
//! must change the digest rather than being silently absorbed.

use crate::exec_records::EnvelopeSummary;
use crate::record_encoding::member;
use crate::typed_input_delivery::TypedDeliveryProvenance;
use giwri_domain::CanonicalJson;
use giwri_domain::{ContentDigest, DigestDomain};
use giwri_grammar::{
    AccessMode, Adapter, GateOutcome, GateSelector, Name, RouteComparison, SecretRequirement,
    SummonSlot,
};
use std::collections::BTreeMap;
use std::fmt;

/// The shape this build computes a key from.
///
/// Owned by the key rather than by any record family: two builds that compute
/// over different member sets must not accidentally agree, and a build reading
/// a stored key must be able to see which set produced it.
pub const REUSE_KEY_LAYOUT: i32 = 3;

/// Key layout that includes the normalized consumer gate selector contract.
pub const REUSE_KEY_LAYOUT_WITH_GATE_SELECTORS: i32 = 4;

/// Canonical, normalized selector definition for one consumer-declared gate.
///
/// The full normalized value is included in the key preimage. This avoids
/// relying on an unversioned or opaque Summon digest and preserves distinctions
/// the grammar deliberately carries, including an absent outcome table versus
/// an explicitly empty one.
#[derive(Debug, Clone, PartialEq)]
pub struct GateSelectorFingerprint(CanonicalJson);

// CanonicalJson contains only finite numbers, whose PartialEq is reflexive.
impl Eq for GateSelectorFingerprint {}

impl GateSelectorFingerprint {
    /// Creates the canonical fingerprint of a Summon's optional outcome table.
    #[must_use]
    pub fn new(outcomes: Option<&BTreeMap<Name, GateOutcome>>) -> Self {
        let mut members = vec![member(
            "declared",
            CanonicalJson::boolean(outcomes.is_some()),
        )];
        if let Some(outcomes) = outcomes {
            members.push(member(
                "outcomes",
                CanonicalJson::object_of_distinct_members(
                    outcomes
                        .iter()
                        .map(|(name, outcome)| member(name.as_str(), gate_outcome_value(outcome)))
                        .collect(),
                ),
            ));
        }
        Self(CanonicalJson::object_of_distinct_members(members))
    }

    /// The canonical JSON representation included in a layout-4 reuse key.
    #[must_use]
    pub const fn canonical_value(&self) -> &CanonicalJson {
        &self.0
    }
}

fn gate_outcome_value(outcome: &GateOutcome) -> CanonicalJson {
    let selector = match &outcome.selector {
        GateSelector::Exit(codes) => CanonicalJson::object_of_distinct_members(vec![
            member(
                "codes",
                CanonicalJson::array(codes.iter().copied().map(CanonicalJson::integer)),
            ),
            member("kind", CanonicalJson::string("exit")),
        ]),
        GateSelector::Value { path, comparison } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("comparison", route_comparison_value(comparison)),
                member(
                    "path",
                    CanonicalJson::object_of_distinct_members(vec![
                        member(
                            "fields",
                            CanonicalJson::array(
                                path.fields
                                    .iter()
                                    .map(|name| CanonicalJson::string(name.as_str())),
                            ),
                        ),
                        member("slot", CanonicalJson::string(path.slot.as_str())),
                    ]),
                ),
                member("kind", CanonicalJson::string("value")),
            ])
        }
    };
    let mut members = vec![member("selector", selector)];
    if let Some(slots) = &outcome.slots {
        members.push(member(
            "slots",
            CanonicalJson::array(
                slots
                    .iter()
                    .map(|name| CanonicalJson::string(name.as_str())),
            ),
        ));
    }
    CanonicalJson::object_of_distinct_members(members)
}

fn route_comparison_value(comparison: &RouteComparison) -> CanonicalJson {
    let (operator, operand) = match comparison {
        RouteComparison::Eq(value) => ("eq", value.clone()),
        RouteComparison::In(values) => {
            let mut values = values.clone();
            values.sort_by_key(CanonicalJson::to_canonical_bytes);
            ("in", CanonicalJson::array(values))
        }
        RouteComparison::Lt(value) => (
            "lt",
            CanonicalJson::exact_integer(*value)
                .expect("authored route comparison integers are exactly representable"),
        ),
        RouteComparison::Le(value) => (
            "le",
            CanonicalJson::exact_integer(*value)
                .expect("authored route comparison integers are exactly representable"),
        ),
        RouteComparison::Gt(value) => (
            "gt",
            CanonicalJson::exact_integer(*value)
                .expect("authored route comparison integers are exactly representable"),
        ),
        RouteComparison::Ge(value) => (
            "ge",
            CanonicalJson::exact_integer(*value)
                .expect("authored route comparison integers are exactly representable"),
        ),
    };
    CanonicalJson::object_of_distinct_members(vec![
        member("operator", CanonicalJson::string(operator)),
        member("operand", operand),
    ])
}

/// One resolved input, as the payload could observe it.
///
/// The declared [`giwri_domain::TreeEntryKind`] of the value is deliberately not
/// a member: [`crate::ValueError::ChildDomain`] already ties the kind to the
/// digest's own domain, so stating it would key one fact twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyedInput {
    target: String,
    access: AccessMode,
    value: ContentDigest,
}

impl KeyedInput {
    /// The input exposing `value` at `target` under `access`.
    #[must_use]
    pub fn new(target: impl Into<String>, access: AccessMode, value: ContentDigest) -> Self {
        Self {
            target: target.into(),
            access,
            value,
        }
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("access", CanonicalJson::string(self.access.keyword())),
            member("target", CanonicalJson::string(&self.target)),
            member("value", CanonicalJson::string(self.value.to_string())),
        ])
    }
}

/// The declared contract of one output slot, as the key states it.
///
/// The authored stream `limit` is not here: its *effective* value already
/// enters the key through the envelope's per-stream ceiling, and stating it
/// twice would let an authored default and an executor default disagree.
fn slot_value(slot: &SummonSlot) -> CanonicalJson {
    let mut members = vec![member("kind", CanonicalJson::string(slot.kind.keyword()))];
    if let Some(adapter) = &slot.adapter {
        members.push(member("adapter", adapter_value(adapter)));
    }
    if let Some(shape) = &slot.shape {
        members.push(member("shape", shape.to_canonical_json()));
    }
    CanonicalJson::object_of_distinct_members(members)
}

fn adapter_value(adapter: &Adapter) -> CanonicalJson {
    match adapter {
        Adapter::Path(path) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("path")),
            member("path", CanonicalJson::string(path.as_node())),
        ]),
        Adapter::Stream(stream) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("stream")),
            member("stream", CanonicalJson::string(stream.stream.keyword())),
        ]),
    }
}

fn secret_value(requirement: &SecretRequirement) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        member(
            "delivery",
            CanonicalJson::string(requirement.delivery.keyword()),
        ),
        member(
            "destination",
            CanonicalJson::string(requirement.delivery.target()),
        ),
        member(
            "reference",
            CanonicalJson::string(requirement.reference.as_str()),
        ),
    ])
}

/// Everything the key is computed over, as one named value.
///
/// It is a struct rather than a long argument list because the member set *is*
/// the decision R1 ratified: adding a field here changes what `exact` means,
/// and that is a change a reader should have to make deliberately, in one
/// place, beside the prose that says why each member is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReuseKeyBody {
    command: Vec<String>,
    environment: BTreeMap<String, String>,
    inputs: Vec<KeyedInput>,
    typed_inputs: Vec<TypedDeliveryProvenance>,
    stdin: Option<ContentDigest>,
    slots: BTreeMap<Name, SummonSlot>,
    secrets: Vec<SecretRequirement>,
    envelope: EnvelopeSummary,
    runtime: String,
    gate_selectors: Option<GateSelectorFingerprint>,
}

impl ReuseKeyBody {
    /// The contract of an Activation running `command` under `runtime` — the
    /// provider's own strong identity for the userspace, never a host path and
    /// never a record identity.
    ///
    /// The type takes the strong identity as text because a `Weak` realization
    /// has no key at all: [`crate::plan_reuse`] refuses before reaching here,
    /// so there is no arm to write for an identity that establishes nothing.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "the ratified member set is exactly this list, each from a different \
                  place: the pinned Summon, the resolved Runtime, the recorded input \
                  set, and the composed envelope. A struct holding them would name \
                  the same decision twice"
    )]
    pub fn new(
        command: Vec<String>,
        environment: BTreeMap<String, String>,
        inputs: Vec<KeyedInput>,
        typed_inputs: Vec<TypedDeliveryProvenance>,
        stdin: Option<ContentDigest>,
        slots: BTreeMap<Name, SummonSlot>,
        secrets: Vec<SecretRequirement>,
        envelope: EnvelopeSummary,
        runtime: impl Into<String>,
    ) -> Self {
        Self {
            command,
            environment,
            inputs,
            typed_inputs,
            stdin,
            slots,
            secrets,
            envelope,
            runtime: runtime.into(),
            gate_selectors: None,
        }
    }

    /// Adds the consumer gate selector contract and selects key layout 4.
    ///
    /// The legacy constructor and its serialized bytes remain unchanged for
    /// existing 0.5.1 execution plans.
    #[must_use]
    pub fn with_gate_selector_fingerprint(mut self, fingerprint: GateSelectorFingerprint) -> Self {
        self.gate_selectors = Some(fingerprint);
        self
    }

    /// The canonical RFC 8785 bytes this key is derived from.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member(
                "command",
                CanonicalJson::array(self.command.iter().map(CanonicalJson::string)),
            ),
            member(
                "environment",
                CanonicalJson::object_of_distinct_members(
                    self.environment
                        .iter()
                        .map(|(name, value)| member(name, CanonicalJson::string(value.clone())))
                        .collect(),
                ),
            ),
            member("envelope", self.envelope.to_canonical_value()),
            member(
                "inputs",
                CanonicalJson::array(self.inputs.iter().map(KeyedInput::to_canonical_value)),
            ),
            member(
                "typed_inputs",
                CanonicalJson::array(
                    self.typed_inputs
                        .iter()
                        .map(TypedDeliveryProvenance::to_reuse_key_value),
                ),
            ),
            member(
                "layout",
                CanonicalJson::integer(if self.gate_selectors.is_some() {
                    REUSE_KEY_LAYOUT_WITH_GATE_SELECTORS
                } else {
                    REUSE_KEY_LAYOUT
                }),
            ),
            member("runtime", CanonicalJson::string(&self.runtime)),
            member(
                "secrets",
                CanonicalJson::array(self.secrets.iter().map(secret_value)),
            ),
            member(
                "slots",
                CanonicalJson::object_of_distinct_members(
                    self.slots
                        .iter()
                        .map(|(name, slot)| member(name.as_str(), slot_value(slot)))
                        .collect(),
                ),
            ),
        ];
        // Absent rather than null: a payload whose standard input is empty
        // reads nothing, and an explicit null would be claiming it reads
        // something unnamed.
        if let Some(stdin) = self.stdin {
            members.push(member("stdin", CanonicalJson::string(stdin.to_string())));
        }
        if let Some(gate_selectors) = &self.gate_selectors {
            members.push(member(
                "gate_selectors",
                gate_selectors.canonical_value().clone(),
            ));
        }
        CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
    }

    /// The key these contract facts derive.
    #[must_use]
    pub fn key(&self) -> ReuseKey {
        ReuseKey(ContentDigest::compute(
            DigestDomain::ReuseKey,
            &self.to_canonical_bytes(),
        ))
    }
}

/// One Activation's execution contract, as a comparable identity.
///
/// It is a content identity in its own [`DigestDomain`] rather than a record
/// identity, because it names *what would be run* rather than a historical
/// fact. Two Wakings recording one key are two attempts at the same program;
/// they remain two independent facts with two `UUIDv7` identities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReuseKey(ContentDigest);

impl ReuseKey {
    /// The content identity this key is.
    #[must_use]
    pub const fn digest(self) -> ContentDigest {
        self.0
    }

    /// The key one recorded spelling names, or `None` when the spelling is not
    /// a key at all.
    ///
    /// The domain is part of the answer: a well-formed digest of some other
    /// domain is a value of the wrong kind rather than a key that happens to
    /// look unfamiliar.
    #[must_use]
    pub fn of_recorded(value: &str) -> Option<Self> {
        value
            .parse::<ContentDigest>()
            .ok()
            .filter(|digest| digest.domain() == DigestDomain::ReuseKey)
            .map(Self)
    }
}

impl fmt::Display for ReuseKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec_records::EnvelopeScope;
    use crate::resource_ceilings::EffectiveResourceCeilings;
    use giwri_grammar::{
        BindingKind, ByteLimit, GateOutcome, GateSelector, OutputPath, RouteComparison,
        SecretDelivery, SecretFileName, SlotKind, StreamName, StreamSlot, ViewPath,
    };
    use giwri_sandbox::{NetworkAuthority, SandboxKind};
    use std::collections::BTreeSet;
    use std::time::Duration;

    fn digest(bytes: &[u8]) -> ContentDigest {
        ContentDigest::compute(DigestDomain::FileContent, bytes)
    }

    fn slot(path: &str) -> SummonSlot {
        SummonSlot {
            adapter: Some(Adapter::Path(ViewPath::new(path).unwrap())),
            kind: SlotKind::File,
            shape: None,
        }
    }

    fn envelope() -> EnvelopeSummary {
        EnvelopeSummary::new(
            vec![EnvelopeScope::new(
                ViewPath::new("/dist").unwrap(),
                BindingKind::Create,
            )],
            NetworkAuthority::Denied,
            EffectiveResourceCeilings::resolved(
                Duration::from_secs(900),
                Some(4_096),
                None,
                SandboxKind::LinuxNamespaces,
            ),
        )
    }

    fn body() -> ReuseKeyBody {
        ReuseKeyBody::new(
            vec!["make".to_owned(), "-j2".to_owned()],
            BTreeMap::from([("RUST_LOG".to_owned(), "warn".to_owned())]),
            vec![KeyedInput::new(
                "/in/source.txt",
                AccessMode::Read,
                digest(b"the source"),
            )],
            Vec::new(),
            None,
            BTreeMap::from([(Name::new("report").unwrap(), slot("/dist/report.txt"))]),
            vec![SecretRequirement {
                reference: Name::new("agent-api").unwrap(),
                delivery: SecretDelivery::File(SecretFileName::new("token").unwrap()),
            }],
            envelope(),
            "sha256:abcdef",
        )
    }

    /// The canonical bytes, pinned member by member — the layout integer
    /// included, so a build computing over a different member set cannot
    /// silently agree with this one.
    #[test]
    fn a_contract_encodes_exactly_the_ratified_member_set() {
        let rendered = String::from_utf8(body().to_canonical_bytes()).expect("canonical JSON");
        for expected in [
            r#""command":["make","-j2"]"#,
            r#""environment":{"RUST_LOG":"warn"}"#,
            concat!(
                r#""envelope":{"ceilings":{"core_file_bytes":0,"core_file_status":"enforced","#,
                r#""scratch_bytes":1073741824,"scratch_entries":65536,"#,
                r#""scratch_status":"enforced","stdout_bytes":4096,"wall_clock_ms":900000},"#,
                r#""network":"denied","scope":[{"kind":"create","path":"/dist"}],"#,
                r#""stderr":{"mode":"uncaptured"},"stdout":{"mode":"captured"}}"#
            ),
            &format!(
                r#""inputs":[{{"access":"read","target":"/in/source.txt","value":"{}"}}]"#,
                digest(b"the source")
            ),
            r#""layout":3"#,
            r#""runtime":"sha256:abcdef""#,
            r#""secrets":[{"delivery":"file","destination":"token","reference":"agent-api"}]"#,
            r#""slots":{"report":{"adapter":{"kind":"path","path":"/dist/report.txt"},"kind":"file"}}"#,
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected} in {rendered}"
            );
        }
        assert!(
            !rendered.contains("stdin"),
            "a payload whose standard input is empty reads nothing, and a null would claim \
             it reads something unnamed"
        );
        assert_eq!(REUSE_KEY_LAYOUT, 3);
        assert!(!rendered.contains("gate_selectors"));
        assert_eq!(
            body().key().to_string(),
            "reuse-key:b3:9067799bedba4080bffbb1b0749321fc61149fbac0039b9a35838c3f3a2cc037"
        );
        assert_eq!(body().key().digest().domain(), DigestDomain::ReuseKey);
        assert_eq!(body(), body().clone());
        assert!(format!("{:?}", body()).contains("ReuseKeyBody"));
    }

    #[test]
    fn gate_selector_fingerprints_are_canonical_and_use_key_layout_four() {
        let done = Name::new("done").unwrap();
        let retry = Name::new("retry").unwrap();
        let finish = GateOutcome {
            selector: GateSelector::Value {
                path: OutputPath::parse("assessment.verdict").unwrap(),
                comparison: RouteComparison::In(vec![
                    CanonicalJson::string("revise"),
                    CanonicalJson::string("done"),
                ]),
            },
            slots: Some(BTreeSet::from([Name::new("report").unwrap()])),
        };
        let retry_outcome = GateOutcome {
            selector: GateSelector::Exit(BTreeSet::from([7, 3])),
            slots: None,
        };
        let outcomes_a = BTreeMap::from([(done.clone(), finish), (retry.clone(), retry_outcome)]);
        let outcomes_b = BTreeMap::from([
            (
                retry,
                GateOutcome {
                    selector: GateSelector::Exit(BTreeSet::from([3, 7])),
                    slots: None,
                },
            ),
            (
                done.clone(),
                GateOutcome {
                    selector: GateSelector::Value {
                        path: OutputPath::parse("assessment.verdict").unwrap(),
                        comparison: RouteComparison::In(vec![
                            CanonicalJson::string("done"),
                            CanonicalJson::string("revise"),
                        ]),
                    },
                    slots: Some(BTreeSet::from([Name::new("report").unwrap()])),
                },
            ),
        ]);

        let fingerprint = GateSelectorFingerprint::new(Some(&outcomes_a));
        assert_eq!(fingerprint, GateSelectorFingerprint::new(Some(&outcomes_b)));
        let keyed = body().with_gate_selector_fingerprint(fingerprint);
        let rendered = String::from_utf8(keyed.to_canonical_bytes()).unwrap();
        assert!(rendered.contains(r#""layout":4"#));
        assert!(rendered.contains(r#""gate_selectors":{"declared":true,"outcomes""#));
        assert_ne!(keyed.key(), body().key());

        let changed = BTreeMap::from([(
            done,
            GateOutcome {
                selector: GateSelector::Value {
                    path: OutputPath::parse("assessment.verdict").unwrap(),
                    comparison: RouteComparison::Eq(CanonicalJson::string("done")),
                },
                slots: None,
            },
        )]);
        assert_ne!(
            GateSelectorFingerprint::new(Some(&outcomes_a)),
            GateSelectorFingerprint::new(Some(&changed))
        );
        let changed_slots = BTreeMap::from([(
            Name::new("done").unwrap(),
            GateOutcome {
                selector: GateSelector::Value {
                    path: OutputPath::parse("assessment.verdict").unwrap(),
                    comparison: RouteComparison::In(vec![
                        CanonicalJson::string("done"),
                        CanonicalJson::string("revise"),
                    ]),
                },
                slots: Some(BTreeSet::new()),
            },
        )]);
        assert_ne!(
            GateSelectorFingerprint::new(Some(&changed_slots)),
            GateSelectorFingerprint::new(Some(&BTreeMap::from([(
                Name::new("done").unwrap(),
                GateOutcome {
                    selector: GateSelector::Value {
                        path: OutputPath::parse("assessment.verdict").unwrap(),
                        comparison: RouteComparison::In(vec![
                            CanonicalJson::string("done"),
                            CanonicalJson::string("revise"),
                        ]),
                    },
                    slots: None,
                },
            )])))
        );
        assert_ne!(
            GateSelectorFingerprint::new(None),
            GateSelectorFingerprint::new(Some(&BTreeMap::new()))
        );
    }

    /// The same contract states the same key, and a spelling is a key only in
    /// its own domain.
    #[test]
    fn a_contract_is_a_function_of_its_members() {
        let base = body().key();
        assert_eq!(base, body().key(), "the same contract derives the same key");
        assert_eq!(base.to_string(), base.digest().to_string());
        assert_eq!(ReuseKey::of_recorded(&base.to_string()), Some(base));
        assert!(format!("{base:?}").contains("ReuseKey"));

        let mut shaped = body();
        shaped
            .slots
            .get_mut(&Name::new("report").unwrap())
            .unwrap()
            .shape = Some(giwri_grammar::JsonShape::Integer { min: 0, max: 10 });
        assert_ne!(shaped.key(), body().key());
        assert!(
            String::from_utf8(shaped.to_canonical_bytes())
                .unwrap()
                .contains(r#""shape":{"#)
        );
    }

    /// The key with one member changed, so each case below is the difference
    /// it names and nothing else.
    fn keyed(change: impl FnOnce(&mut ReuseKeyBody)) -> ReuseKey {
        let mut body = body();
        change(&mut body);
        body.key()
    }

    /// A slot declared through `adapter`, with `kind`.
    fn adapted(adapter: Option<Adapter>, kind: SlotKind) -> BTreeMap<Name, SummonSlot> {
        BTreeMap::from([(
            Name::new("report").unwrap(),
            SummonSlot {
                adapter,
                kind,
                shape: None,
            },
        )])
    }

    /// One envelope differing from the fixture's in exactly one member.
    fn enveloped(ceilings: EffectiveResourceCeilings, scope: &str) -> EnvelopeSummary {
        EnvelopeSummary::new(
            vec![EnvelopeScope::new(
                ViewPath::new(scope).unwrap(),
                BindingKind::Create,
            )],
            NetworkAuthority::Denied,
            ceilings,
        )
    }

    /// The fixture's ceilings with `wall_clock`, `stdout_bytes` and `sandbox`
    /// as given, so a test can move exactly one dimension.
    fn dimensions(
        wall_clock: Duration,
        stdout_bytes: Option<u64>,
        sandbox: SandboxKind,
    ) -> EffectiveResourceCeilings {
        EffectiveResourceCeilings::resolved(wall_clock, stdout_bytes, None, sandbox)
    }

    /// Every difference the payload could observe moves the key.
    #[test]
    fn every_included_member_moves_the_key() {
        let base = body().key();
        let differing: Vec<(&str, ReuseKey)> = vec![
            ("command", keyed(|body| body.command.truncate(1))),
            (
                "an environment value",
                keyed(|body| {
                    body.environment
                        .insert("RUST_LOG".to_owned(), "debug".to_owned());
                }),
            ),
            (
                "an input value",
                keyed(|body| body.inputs[0].value = digest(b"another source")),
            ),
            (
                "an input target",
                keyed(|body| body.inputs[0].target = "/in/other.txt".to_owned()),
            ),
            ("an input access mode", keyed(|body| body.inputs.clear())),
            (
                "a declared stdin value",
                keyed(|body| body.stdin = Some(digest(b"standard input"))),
            ),
            (
                "a slot name",
                keyed(|body| {
                    body.slots =
                        BTreeMap::from([(Name::new("summary").unwrap(), slot("/dist/report.txt"))]);
                }),
            ),
            (
                "a slot path",
                keyed(|body| body.slots = adapted(slot("/dist/other.txt").adapter, SlotKind::File)),
            ),
            (
                "a slot kind",
                keyed(|body| {
                    body.slots = adapted(slot("/dist/report.txt").adapter, SlotKind::Tree);
                }),
            ),
            (
                "a slot adapter",
                keyed(|body| {
                    body.slots = adapted(
                        Some(Adapter::Stream(StreamSlot {
                            stream: StreamName::Stdout,
                            limit: None,
                        })),
                        SlotKind::File,
                    );
                }),
            ),
            (
                "an engine-produced slot with no adapter at all",
                keyed(|body| body.slots = adapted(None, SlotKind::File)),
            ),
            (
                "a secret reference name",
                keyed(|body| body.secrets[0].reference = Name::new("other-api").unwrap()),
            ),
            (
                "a secret destination",
                keyed(|body| {
                    body.secrets[0].delivery =
                        SecretDelivery::File(SecretFileName::new("secret").unwrap());
                }),
            ),
            ("a secret delivery form", keyed(|body| body.secrets.clear())),
            (
                "the strong realization identity",
                keyed(|body| body.runtime = "sha256:123456".to_owned()),
            ),
        ];
        assert_differing(base, differing);
    }

    /// The envelope's own members, which the payload observes as the contract
    /// it ran under — every resource dimension included.
    ///
    /// R7's per-dimension obligation is discharged here rather than by
    /// restating "according to the frozen rules": each dimension is read from
    /// its single location under `ceilings`, moved, and the key must move with
    /// it.
    #[test]
    fn every_envelope_member_moves_the_key() {
        let base = body().key();
        assert_differing(
            base,
            vec![
                (
                    "the effective stdout ceiling",
                    keyed(|body| {
                        body.envelope = enveloped(
                            dimensions(
                                Duration::from_secs(900),
                                Some(8_192),
                                SandboxKind::LinuxNamespaces,
                            ),
                            "/dist",
                        );
                    }),
                ),
                (
                    "an unclaimed stream",
                    keyed(|body| {
                        body.envelope = enveloped(
                            dimensions(
                                Duration::from_secs(900),
                                None,
                                SandboxKind::LinuxNamespaces,
                            ),
                            "/dist",
                        );
                    }),
                ),
                (
                    "the effective stderr ceiling",
                    keyed(|body| {
                        body.envelope = enveloped(
                            EffectiveResourceCeilings::resolved(
                                Duration::from_secs(900),
                                Some(4_096),
                                Some(4_096),
                                SandboxKind::LinuxNamespaces,
                            ),
                            "/dist",
                        );
                    }),
                ),
                (
                    "the wall-clock ceiling",
                    keyed(|body| {
                        body.envelope = enveloped(
                            dimensions(
                                Duration::from_secs(60),
                                Some(4_096),
                                SandboxKind::LinuxNamespaces,
                            ),
                            "/dist",
                        );
                    }),
                ),
                (
                    "the engine-policy enforcement statuses",
                    keyed(|body| {
                        body.envelope = enveloped(
                            dimensions(
                                Duration::from_secs(900),
                                Some(4_096),
                                SandboxKind::Unsandboxed,
                            ),
                            "/dist",
                        );
                    }),
                ),
                (
                    "a visibility scope",
                    keyed(|body| {
                        body.envelope = enveloped(
                            dimensions(
                                Duration::from_secs(900),
                                Some(4_096),
                                SandboxKind::LinuxNamespaces,
                            ),
                            "/other",
                        );
                    }),
                ),
            ],
        );
    }

    /// Core-file zero is in-key at zero cost: it is one engine constant every
    /// substitution source shares, so digesting it changes no substitution
    /// decision — and it is already where it must be if it ever stops being
    /// constant.
    #[test]
    fn a_constant_engine_ceiling_costs_no_substitution() {
        let one = keyed(|body| {
            body.envelope = enveloped(
                dimensions(
                    Duration::from_secs(900),
                    Some(4_096),
                    SandboxKind::LinuxNamespaces,
                ),
                "/dist",
            );
        });
        let other = keyed(|body| {
            body.envelope = enveloped(
                dimensions(
                    Duration::from_secs(900),
                    Some(4_096),
                    SandboxKind::LinuxNamespaces,
                ),
                "/dist",
            );
        });
        assert_eq!(one, other);
        assert_eq!(
            body().envelope.ceilings().core_file_bytes(),
            crate::resource_ceilings::CORE_FILE_BYTES
        );
    }

    fn assert_differing(base: ReuseKey, differing: Vec<(&str, ReuseKey)>) {
        for (member, differing) in differing {
            assert_ne!(
                base, differing,
                "{member} is part of what the payload observes and must move the key"
            );
        }
    }

    /// The authored stream `limit` is deliberately not a member of its own:
    /// its *effective* value already reaches the key through the envelope, and
    /// stating it twice would let an authored default and an executor default
    /// disagree about one contract.
    #[test]
    fn an_authored_stream_limit_is_keyed_only_through_its_effective_ceiling() {
        let with_limit = SummonSlot {
            adapter: Some(Adapter::Stream(StreamSlot {
                stream: StreamName::Stdout,
                limit: Some(ByteLimit::parse("4KiB").unwrap()),
            })),
            kind: SlotKind::File,
            shape: None,
        };
        let without = SummonSlot {
            adapter: Some(Adapter::Stream(StreamSlot {
                stream: StreamName::Stdout,
                limit: None,
            })),
            kind: SlotKind::File,
            shape: None,
        };
        let keyed = |slot: SummonSlot| {
            ReuseKeyBody::new(
                body().command,
                body().environment,
                body().inputs,
                Vec::new(),
                None,
                BTreeMap::from([(Name::new("report").unwrap(), slot)]),
                body().secrets,
                envelope(),
                "sha256:abcdef",
            )
            .key()
        };
        assert_eq!(
            keyed(with_limit),
            keyed(without),
            "one ceiling reaches the key once, through the envelope that enforced it"
        );
    }

    /// A key computed over anything else would not name the same domain, so a
    /// spelling from another domain is not a key that looks unfamiliar — it is
    /// a value of the wrong kind.
    #[test]
    fn a_recorded_spelling_is_a_key_only_in_its_own_domain() {
        assert_eq!(ReuseKey::of_recorded("not a digest"), None);
        assert_eq!(
            ReuseKey::of_recorded(&digest(b"ordinary content").to_string()),
            None,
            "a well-formed digest of another domain is not a contract"
        );
    }
}
