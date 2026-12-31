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
//! *`uid`/`gid`, the home facility, and GIWRI's generated `/etc`.*
//! Process-visible. The home and template remain build constants, while the
//! Summon's payload identity is explicit and is carried in the envelope. A
//! substitution therefore cannot cross from unprivileged execution to namespace
//! root.
//!
//! # The layout integer
//!
//! The body carries its own [`REUSE_KEY_LAYOUT`], so a stored key says which
//! shape computed it. It is not the record layout marker: a key is not a
//! record, it is a claim carried *on* one, and changing what the claim covers
//! must change the digest rather than being silently absorbed.

use crate::activation::{OutcomeContract, OutcomeSelectors};
use crate::exec_records::EnvelopeSummary;
use crate::record_encoding::member;
use crate::typed_input_delivery::TypedDeliveryProvenance;
use giwri_domain::CanonicalJson;
use giwri_domain::{ContentDigest, DigestDomain};
use giwri_grammar::{AccessMode, Adapter, GateSelector, Name, SecretRequirement, SummonSlot};
use std::collections::BTreeMap;
use std::fmt;

/// The shape this build computes a key from.
///
/// Owned by the key rather than by any record family: two builds that compute
/// over different member sets must not accidentally agree, and a build reading
/// a stored key must be able to see which set produced it.
///
/// Layout 4 marks the sandbox's own engine constants changing under every key:
/// since it, a kernel-sandboxed payload has a home at `/home/giwri`, is told
/// `HOME`, and reads GIWRI's generated `/etc`. Those are process-visible and,
/// like uid/gid, omitted as build constants — so a key computed before them
/// must not equal one computed after, or a substitution would carry a result
/// across a contract the source never ran under. The envelope's
/// `name_service` member, present for every kernel-sandboxed Waking, arrived
/// with it.
///
/// Layout 5 marks the scratch surface moving from a tmpfs to a per-Waking
/// directory on disk. The envelope already differs — the footprint's status is
/// `monitored` and states its poll interval — but the process-visible
/// filesystem behind `/tmp` and the home changed shape too (`statfs` answers
/// differently), which is the same reasoning layout 4 bumped on. Layout 6
/// adds the selected payload identity to the envelope. Layout 7 marks a
/// kernel-sandboxed payload gaining a private `/dev/shm`, whose bound the
/// envelope states. Layout 8 marks one gaining `/dev/fd`, `/dev/stdin`,
/// `/dev/stdout` and `/dev/stderr`.
pub const REUSE_KEY_LAYOUT: i32 = 8;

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
    outcomes: Option<OutcomeSelectors>,
}

/// The canonical selector contract one outcome-classified Activation is
/// classified under: each label's selector and outcome-specific slots,
/// sorted, with an absent slot list and an empty one stated alike.
///
/// It is the classification half of the declared result contract, beside the
/// slots the key already states: two programs that agree on every
/// process-visible member but classify one result into different labels are
/// not one result (plan item 6.5; the reference model's
/// `compatible_reuse`). The common slots are not stated separately, because
/// they are the declared slots no label names, and both are already here.
///
/// An exit label is `{"exit": [codes], "slots": [...]}`, exactly as before
/// value selectors were keyed, so no exit-classified key moved. A value
/// label is `{"comparison": <record>, "slots": [...], "value": "<path>"}`,
/// its comparison spelled by the normalization's own encoder.
fn outcome_contract_value(selectors: &OutcomeSelectors) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(
        selectors
            .iter()
            .map(|(label, (selector, slots))| {
                let mut members = match selector {
                    GateSelector::Exit(codes) => vec![member(
                        "exit",
                        CanonicalJson::array(codes.iter().copied().map(CanonicalJson::integer)),
                    )],
                    GateSelector::Value { path, comparison } => vec![
                        member(
                            "comparison",
                            giwri_ritual::exact_comparison_record(comparison),
                        ),
                        member("value", CanonicalJson::string(path.to_string())),
                    ],
                };
                members.push(member(
                    "slots",
                    CanonicalJson::array(
                        slots
                            .iter()
                            .map(|slot| CanonicalJson::string(slot.as_str())),
                    ),
                ));
                member(
                    label.as_str(),
                    CanonicalJson::object_of_distinct_members(members),
                )
            })
            .collect(),
    )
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
            outcomes: None,
        }
    }

    /// The same contract, classified into outcome sets by `contract`.
    ///
    /// Absent for every Activation with no outcome contract, so the key of
    /// every such Activation is
    /// byte-identical to the one this layout always computed.
    #[must_use]
    pub fn classified_by(mut self, contract: &OutcomeContract) -> Self {
        self.outcomes = Some(contract.selectors().clone());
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
            member("layout", CanonicalJson::integer(REUSE_KEY_LAYOUT)),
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
        if let Some(outcomes) = &self.outcomes {
            members.push(member("outcomes", outcome_contract_value(outcomes)));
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
        BindingKind, ByteLimit, SecretDelivery, SecretFileName, SlotKind, StreamName, StreamSlot,
        ViewPath,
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

    #[test]
    fn namespace_root_and_unprivileged_payloads_have_different_reuse_keys() {
        let user = body();
        let mut root = body();
        root.envelope = root
            .envelope
            .clone()
            .identifying_payload_as(giwri_grammar::PayloadIdentity::Root);
        assert_ne!(user.key(), root.key());
        assert!(
            String::from_utf8(root.to_canonical_bytes())
                .unwrap()
                .contains("\"payload_identity\":\"root\"")
        );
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
                r#""scratch_bytes":1073741824,"scratch_entries":65536,"scratch_poll_ms":500,"#,
                r#""scratch_status":"monitored","#,
                r#""shared_memory_bytes":67108864,"shared_memory_entries":4096,"#,
                r#""shared_memory_status":"enforced","stdout_bytes":4096,"wall_clock_ms":900000},"#,
                r#""network":"denied","scope":[{"kind":"create","path":"/dist"}],"#,
                r#""stderr":{"mode":"uncaptured"},"stdout":{"mode":"captured"}}"#
            ),
            &format!(
                r#""inputs":[{{"access":"read","target":"/in/source.txt","value":"{}"}}]"#,
                digest(b"the source")
            ),
            r#""layout":8"#,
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
        assert_eq!(REUSE_KEY_LAYOUT, 8);
        assert!(!rendered.contains("gate_selectors"));
        assert_eq!(
            body().key().to_string(),
            "reuse-key:b3:87d49e1b8496c3005317929d197b492f1319acc1607cd087c61bd9ddaa4d1081"
        );
        assert_eq!(body().key().digest().domain(), DigestDomain::ReuseKey);
        assert_eq!(body(), body().clone());
        assert!(format!("{:?}", body()).contains("ReuseKeyBody"));
    }

    fn cache(name: &str, path: &str) -> crate::exec_records::EnvelopeCache {
        crate::exec_records::EnvelopeCache::new(
            giwri_grammar::CacheName::new(name).unwrap(),
            ViewPath::new(path).unwrap(),
        )
    }

    /// The declared cache contract — which cache, mounted where — is
    /// process-visible and keys like every other binding. What the cache
    /// holds is not in the body at all, so no layout bump is needed: a body
    /// that declares no cache renders exactly as it always did (the pinned
    /// key above), and two runs that differ only in cache contents compute
    /// one key.
    #[test]
    fn the_declared_cache_contract_keys_and_its_contents_do_not() {
        let mut cached = body();
        cached.envelope = envelope().with_caches(vec![cache("cargo", "/cache/target")]);
        let rendered = String::from_utf8(cached.to_canonical_bytes()).expect("canonical JSON");
        assert!(
            rendered.contains(r#""cache":[{"name":"cargo","path":"/cache/target"}]"#),
            "{rendered}"
        );
        assert_ne!(cached.key(), body().key());
        assert!(
            !String::from_utf8(body().to_canonical_bytes())
                .unwrap()
                .contains("\"cache\""),
            "an envelope without a cache states no cache member"
        );

        let mut renamed = body();
        renamed.envelope = envelope().with_caches(vec![cache("npm", "/cache/target")]);
        let mut moved = body();
        moved.envelope = envelope().with_caches(vec![cache("cargo", "/cache/elsewhere")]);
        assert_ne!(renamed.key(), cached.key());
        assert_ne!(moved.key(), cached.key());

        // Declared in either order, the contract is one set.
        let mut one = body();
        one.envelope = envelope().with_caches(vec![cache("a", "/a"), cache("b", "/b")]);
        let mut other = body();
        other.envelope = envelope().with_caches(vec![cache("b", "/b"), cache("a", "/a")]);
        assert_eq!(one.key(), other.key());
        assert_eq!(cached.envelope.caches().len(), 1);
        assert_eq!(cached.envelope.caches()[0].name().as_str(), "cargo");
        assert_eq!(
            cached.envelope.caches()[0].path().as_node(),
            "/cache/target"
        );
    }

    /// A tmpfs-era scratch (`enforced`) and a disk-backed one (`monitored`)
    /// are different process-visible contracts — `statfs` on `/tmp` answers
    /// differently — so they never substitute for each other.
    #[test]
    fn an_enforced_and_a_monitored_scratch_compute_different_keys() {
        let monitored = body();
        let mut enforced = body();
        enforced.envelope = EnvelopeSummary::new(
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
            )
            .with_scratch_status(crate::EnforcementStatus::Enforced, None),
        );
        assert_ne!(monitored.key(), enforced.key());
        assert!(
            String::from_utf8(enforced.to_canonical_bytes())
                .unwrap()
                .contains(r#""scratch_status":"enforced""#)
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

    /// Plan item 6.5: the selector contract is keyed — absent for an
    /// unclassified Activation, so its key is unchanged, and canonical, so
    /// only what a label selects and requires moves it.
    #[test]
    fn an_outcome_contract_is_keyed_canonically_and_only_when_present() {
        let contract = |codes: &[i32], slots: Option<&[&str]>| {
            OutcomeContract::new(
                &body().slots,
                [(
                    Name::new("fail").unwrap(),
                    giwri_grammar::GateOutcome {
                        selector: giwri_grammar::GateSelector::Exit(
                            codes.iter().copied().collect(),
                        ),
                        slots: slots.map(|slots| {
                            slots.iter().map(|slot| Name::new(*slot).unwrap()).collect()
                        }),
                    },
                )]
                .into_iter()
                .collect(),
            )
        };
        let base = body().key();
        let classified = body().classified_by(&contract(&[1, 2], None)).key();
        assert_ne!(classified, base);
        assert!(
            String::from_utf8(
                body()
                    .classified_by(&contract(&[2, 1], None))
                    .to_canonical_bytes()
            )
            .unwrap()
            .contains(r#""outcomes":{"fail":{"exit":[1,2],"slots":[]}}"#)
        );
        assert_eq!(
            body().classified_by(&contract(&[2, 1], Some(&[]))).key(),
            classified,
            "an empty slot list is an absent one, and exit order is not authored identity"
        );
        assert_differing(
            classified,
            vec![
                (
                    "an exit code",
                    body().classified_by(&contract(&[1], None)).key(),
                ),
                (
                    "an outcome-specific slot",
                    body()
                        .classified_by(&contract(&[1, 2], Some(&["report"])))
                        .key(),
                ),
            ],
        );
    }

    /// An exit-classified key is byte-identical to the one the exit-only
    /// layout computed before value selectors were keyed.
    #[test]
    fn an_exit_classified_key_is_pinned() {
        let contract = OutcomeContract::new(
            &body().slots,
            [
                (
                    Name::new("fail").unwrap(),
                    giwri_grammar::GateOutcome {
                        selector: giwri_grammar::GateSelector::Exit(BTreeSet::from([1, 2])),
                        slots: Some(BTreeSet::from([Name::new("report").unwrap()])),
                    },
                ),
                (
                    Name::new("pass").unwrap(),
                    giwri_grammar::GateOutcome {
                        selector: giwri_grammar::GateSelector::Exit(BTreeSet::from([0])),
                        slots: None,
                    },
                ),
            ]
            .into_iter()
            .collect(),
        );
        let classified = body().classified_by(&contract);
        assert!(
            String::from_utf8(classified.to_canonical_bytes())
                .unwrap()
                .contains(
                    r#""outcomes":{"fail":{"exit":[1,2],"slots":["report"]},"pass":{"exit":[0],"slots":[]}}"#
                )
        );
        assert_eq!(
            classified.key().to_string(),
            "reuse-key:b3:5f9786477d4b58db1a9381c6c2f6e1927aa9b3842c85ec33e466be496f497afe"
        );
    }

    /// A value-selected contract keys each label by its selector path, its
    /// comparison (as the normalization records it) and its outcome-specific
    /// slots; nothing an authored order chooses moves it.
    #[test]
    fn a_value_contract_is_keyed_by_path_comparison_and_slots() {
        let gate = |text: &str| {
            giwri_grammar::GateOutcome::from_authored(&toml::from_str(text).unwrap(), "outcome")
                .unwrap()
        };
        let contract = |outcomes: &[(&str, &str)]| {
            OutcomeContract::new(
                &body().slots,
                outcomes
                    .iter()
                    .map(|(label, text)| (Name::new(*label).unwrap(), gate(text)))
                    .collect(),
            )
        };
        let base = [
            ("go", "value='report.decision'\neq='go'"),
            (
                "hold",
                "value='report.decision'\nin=['hold','wait']\nslots=['report']",
            ),
        ];
        let keyed = body().classified_by(&contract(&base));
        assert!(
            String::from_utf8(keyed.to_canonical_bytes())
                .unwrap()
                .contains(concat!(
                    r#""outcomes":{"go":{"comparison":{"operator":"eq","value":"go"},"slots":[],"#,
                    r#""value":"report.decision"},"hold":{"comparison":{"operator":"in","#,
                    r#""values":["hold","wait"]},"slots":["report"],"value":"report.decision"}}"#
                ))
        );
        let key = keyed.key();
        assert_ne!(key, body().key());
        assert_eq!(
            body()
                .classified_by(&contract(&[
                    (
                        "hold",
                        "value='report.decision'\nin=['wait','hold']\nslots=['report']"
                    ),
                    base[0],
                ]))
                .key(),
            key,
            "neither label order nor membership order is authored identity"
        );
        assert_differing(
            key,
            vec![
                (
                    "a comparison",
                    body()
                        .classified_by(&contract(&[
                            ("go", "value='report.decision'\nin=['go']"),
                            base[1],
                        ]))
                        .key(),
                ),
                (
                    "an operand",
                    body()
                        .classified_by(&contract(&[
                            ("go", "value='report.decision'\neq='ship'"),
                            base[1],
                        ]))
                        .key(),
                ),
                (
                    "a path",
                    body()
                        .classified_by(&contract(&[
                            ("go", "value='report.verdict'\neq='go'"),
                            base[1],
                        ]))
                        .key(),
                ),
                (
                    "an outcome-specific slot",
                    body()
                        .classified_by(&contract(&[
                            base[0],
                            ("hold", "value='report.decision'\nin=['hold','wait']"),
                        ]))
                        .key(),
                ),
            ],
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
