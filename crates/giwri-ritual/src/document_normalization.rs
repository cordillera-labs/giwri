//! Canonical normalized records for the three semantic domains of a Ritual
//! root document.
//!
//! Normalization is **minimal and syntactic**. It erases comments, formatting,
//! and table/key ordering — parsing has already erased the first two — and it
//! does not fill defaults, desugar, or resolve anything: an omitted field is
//! absent from the record, and default resolution happens later, under the
//! elaborated-graph identity. Authored identifiers are never rewritten; the
//! surface requires NFC at validation instead.
//!
//! # Record layout, version 1
//!
//! Every record carries `"schema": 1` inside the digested bytes, so the
//! canonicalization version travels with the content rather than beside it.
//! Changing any decision below is a new layout version.
//!
//! `"schema"` and the per-domain surface versions are two different kinds of
//! version and are not interchangeable: `"schema"` is
//! [`CANONICAL_RECORD_SCHEMA`], the version of this record encoding, decided
//! by this build; `"ritual_schema"` and `"fault_overlay_schema"` are the
//! versions of the surfaces the domains were authored against. A record
//! therefore states both what it encodes and what it was encoded from.
//!
//! Those per-domain members carry the **mapped** versions from
//! [`DomainSchemas`], never the authored `giwri_schema` constant, and the
//! distinction is load-bearing rather than cosmetic. Domains are
//! independently normalized: a change confined to one domain must not disturb
//! another domain's identity. A future `giwri_schema` that moves only the
//! overlay surface would, if the records carried the authored constant,
//! silently renumber every Ritual record and invalidate every stored
//! `normalized-definition` digest. Carrying the mapped per-domain version
//! instead means an unmoved domain's bytes stay byte-identical across an
//! authored-constant bump, by construction.
//!
//! Record keys mirror the authored key vocabulary (`ritual_schema`,
//! `fault_overlay_schema`, `default-runtime`, `runtime`, `command`, `reuse`,
//! `ambiguous_retry`, `retry`, `timeout`, `scratch`, `shared_memory`, `input`, `binding`,
//! `slots`, `after`, `summon`, `expansion`, `gather`, `root_seed`,
//! `derivation`, `rule`), so a record can be read against the surface it came
//! from. A Summon's `runtime` is the name it selects, not a restatement of what
//! that Runtime declares: the definition is recorded once, in the Ritual's own
//! `runtime` table.
//!
//! ## Ordering
//!
//! Object members are ordered by RFC 8785's rule — member names compared as
//! UTF-16 code units — which covers every keyed map: `summon`, `expansion`,
//! `gather`, `slots`, and `env`.
//!
//! Array order is decided per list, because RFC 8785 deliberately does not
//! reorder arrays:
//!
//! - **`command`** keeps its authored order. Argv order is semantic.
//! - **Metadata arrays** keep their authored order. The metadata domain is
//!   unconstrained content preserved faithfully, not interpreted.
//! - **Every other list is a set**: `entries`, `input`, `binding`, `after`,
//!   each Runtime definition's `capabilities`, a `retry`'s `on`, and
//!   `fault_overlay.rule`.
//!   These are ordered by the canonical bytes of each element and
//!   deduplicated, because a repeated element carries no additional semantic
//!   content. One rule covers lists of names and lists of records alike.
//!   `fault_overlay.rule` joins them because a Summon carries at most one
//!   fault rule: with targets unique, authored rule order cannot express
//!   anything, and preserving it would let a reordered file claim a new
//!   overlay identity.
//!
//! ## Absence
//!
//! An omitted `reuse`, `ambiguous_retry`, `retry`, `runtime`, `timeout`,
//! `scratch`, `shared_memory`, or `policy` is absent from the record, so an explicitly authored default and an
//! omitted field have
//! distinct normalized identities, exactly as the settled contract requires.
//! For `ambiguous_retry` that distinction carries a further obligation: AR-03
//! and AR-04 require provenance to record that an explicit declaration
//! authorized or blocked replay, so a record that filled the derived default
//! would erase the very fact recovery has to explain.
//!
//! Empty lists and empty keyed tables are also absent, because the typed model
//! cannot distinguish `input = []` from an omitted `input`: both mean no
//! inputs. This is an equivalence between empty and absent *collections*, not
//! default filling.
//!
//! ## Metadata
//!
//! The metadata domain is unconstrained, so its record nests the authored
//! table under a `metadata` member rather than merging it into the record
//! root, where an author's own `schema` key would collide with the layout
//! marker. TOML datetimes have no canonical JSON form and are refused rather
//! than given an invented spelling; integers outside ±(2^53 − 1) and non-finite
//! floats are refused for the reasons RFC 8785 gives.

use crate::condition_normalization::attempt_record;
use crate::declaration_normalization::normalized_argument_definitions_record;
use crate::record_members;
use giwri_domain::{CANONICAL_RECORD_SCHEMA, CanonicalJson, CanonicalJsonError};
use giwri_grammar::ConsumerGather;
use giwri_grammar::DomainSchemas;
use giwri_grammar::FaultOverlay;
use giwri_grammar::Name;
use giwri_grammar::SlotRef;
use giwri_grammar::{
    Adapter, Binding, BoundarySummon, CaptureSummon, NameService, PublishDestination,
    PublishSummon, RuntimeDefinition, SlotKind, SummonSlot,
};
use std::fmt;

/// What could not be normalized into a canonical value.
#[derive(Debug, Clone, PartialEq)]
pub enum NormalizationErrorKind {
    /// TOML dates and times have no canonical JSON representation, and
    /// inventing one would make the digest depend on this implementation's
    /// choice of spelling.
    UnsupportedDatetime,
    /// The value has no canonical JSON encoding.
    Unrepresentable(CanonicalJsonError),
}

impl fmt::Display for NormalizationErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedDatetime => f.write_str(
                "TOML datetimes have no canonical JSON representation; record the value as a string",
            ),
            Self::Unrepresentable(error) => write!(f, "{error}"),
        }
    }
}

/// A rejection of a canonical record, located at the value that failed.
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizationError {
    location: String,
    kind: NormalizationErrorKind,
}

impl NormalizationError {
    pub(crate) fn new(location: impl Into<String>, kind: NormalizationErrorKind) -> Self {
        Self {
            location: location.into(),
            kind,
        }
    }

    /// The authored key path that failed, such as `metadata.started_at`.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &NormalizationErrorKind {
        &self.kind
    }
}

impl fmt::Display for NormalizationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for NormalizationError {}

/// The members every Ritual domain record opens with: its
/// layout and surface versions, its name and entries, and the declarations
/// every Ritual declares (diagnostic capture, default Runtime, arguments, and
/// Runtime definitions).
pub(crate) struct RitualHead<'a> {
    pub(crate) schemas: &'a DomainSchemas,
    pub(crate) name: &'a Name,
    pub(crate) entries: &'a [Name],
    pub(crate) diagnostic_capture: Option<giwri_grammar::DiagnosticCapture>,
    pub(crate) default_runtime: Option<&'a Name>,
    pub(crate) arguments: &'a std::collections::BTreeMap<Name, giwri_grammar::ArgumentDefinition>,
    pub(crate) runtimes: &'a std::collections::BTreeMap<Name, RuntimeDefinition>,
}

pub(crate) fn ritual_head_members(head: &RitualHead<'_>) -> Vec<(String, CanonicalJson)> {
    let mut members = vec![
        schema_marker(),
        member(
            "ritual_schema",
            CanonicalJson::string(head.schemas.ritual.to_string()),
        ),
        member("name", CanonicalJson::string(head.name.as_str())),
        member(
            "entries",
            CanonicalJson::array(canonical_set(names(head.entries))),
        ),
    ];
    if let Some(capture) = head.diagnostic_capture {
        members.push(member(
            "diagnostic_capture",
            CanonicalJson::string(capture.keyword()),
        ));
    }
    if let Some(default_runtime) = head.default_runtime {
        members.push(member(
            "default-runtime",
            CanonicalJson::string(default_runtime.as_str()),
        ));
    }
    if !head.arguments.is_empty() {
        members.push(member(
            "argument",
            normalized_argument_definitions_record(head.arguments),
        ));
    }
    push_keyed_constructs(
        &mut members,
        record_members::RUNTIME,
        head.runtimes,
        runtime_definition_record,
    );
    members
}

/// The canonical record of the `[fault_overlay]` domain, digested under
/// `normalized-fault-overlay`. An unfaulted Ritual has no record and no
/// digest in that domain at all.
///
/// `schemas` supplies the overlay domain's schema version, which the document
/// selects through its authored `giwri_schema`; only
/// [`DomainSchemas::fault_overlay`] can reach this record.
///
/// # Errors
///
/// Returns [`NormalizationError`] when a rule's probability is not finite and
/// therefore has no JSON representation.
pub fn normalized_fault_overlay_record(
    schemas: &DomainSchemas,
    overlay: &FaultOverlay,
) -> Result<CanonicalJson, NormalizationError> {
    let mut members = vec![
        schema_marker(),
        member(
            "fault_overlay_schema",
            CanonicalJson::string(schemas.fault_overlay.to_string()),
        ),
        member("root_seed", CanonicalJson::string(&overlay.root_seed)),
        member("derivation", CanonicalJson::string(&overlay.derivation)),
    ];

    let mut rules = Vec::with_capacity(overlay.rules.len());
    for (index, rule) in overlay.rules.iter().enumerate() {
        let location = format!("fault_overlay.rule[{index}].probability");
        let probability = CanonicalJson::number(rule.probability).map_err(|error| {
            NormalizationError::new(location, NormalizationErrorKind::Unrepresentable(error))
        })?;
        rules.push(CanonicalJson::object_of_distinct_members(vec![
            member("target", CanonicalJson::string(rule.target.as_str())),
            member("family", CanonicalJson::string(&rule.family)),
            member("probability", probability),
        ]));
    }
    // Rules are a set: a Summon carries at most one, so authored order is not
    // content. See the module's ordering rules.
    push_unless_empty(&mut members, "rule", canonical_set(rules));

    Ok(CanonicalJson::object_of_distinct_members(members))
}

/// The canonical record of the `[metadata]` domain, digested under
/// `normalized-run-metadata`.
///
/// # Errors
///
/// Returns [`NormalizationError`] locating the first metadata value with no
/// canonical JSON representation: a datetime, a non-finite float, or an
/// integer outside the exactly representable range.
pub fn normalized_run_metadata_record(
    metadata: &toml::Table,
) -> Result<CanonicalJson, NormalizationError> {
    Ok(CanonicalJson::object_of_distinct_members(vec![
        schema_marker(),
        member("metadata", metadata_table("metadata", metadata)?),
    ]))
}

pub(crate) fn schema_marker() -> (String, CanonicalJson) {
    member("schema", CanonicalJson::integer(CANONICAL_RECORD_SCHEMA))
}

pub(crate) fn member(name: &str, value: CanonicalJson) -> (String, CanonicalJson) {
    (name.to_owned(), value)
}

/// Adds a keyed construct table as an object member, unless no construct of
/// that kind is declared.
pub(crate) fn push_keyed_constructs<T>(
    members: &mut Vec<(String, CanonicalJson)>,
    key: &str,
    constructs: &std::collections::BTreeMap<Name, T>,
    record: impl Fn(&T) -> CanonicalJson,
) {
    if constructs.is_empty() {
        return;
    }
    let entries = constructs
        .iter()
        .map(|(name, construct)| member(name.as_str(), record(construct)))
        .collect();
    members.push(member(
        key,
        CanonicalJson::object_of_distinct_members(entries),
    ));
}

pub(crate) fn push_unless_empty(
    members: &mut Vec<(String, CanonicalJson)>,
    key: &str,
    values: Vec<CanonicalJson>,
) {
    if values.is_empty() {
        return;
    }
    members.push(member(key, CanonicalJson::array(values)));
}

pub(crate) fn names(names: &[Name]) -> Vec<CanonicalJson> {
    names
        .iter()
        .map(|name| CanonicalJson::string(name.as_str()))
        .collect()
}

/// Orders a set-valued list by the canonical bytes of its elements and drops
/// repeats, which carry no additional semantic content.
pub(crate) fn canonical_set(items: Vec<CanonicalJson>) -> Vec<CanonicalJson> {
    let mut keyed: Vec<(Vec<u8>, CanonicalJson)> = items
        .into_iter()
        .map(|item| (item.to_canonical_bytes(), item))
        .collect();
    keyed.sort_by(|left, right| left.0.cmp(&right.0));
    keyed.dedup_by(|left, right| left.0 == right.0);
    keyed.into_iter().map(|(_, item)| item).collect()
}

pub(crate) fn capture_summon_record(capture: &CaptureSummon) -> CanonicalJson {
    let mut members = vec![member(
        "source",
        CanonicalJson::string(capture.source.to_authored()),
    )];
    push_unless_empty(
        &mut members,
        record_members::INCLUDE,
        canonical_set(
            capture
                .include
                .iter()
                .map(|p| CanonicalJson::string(p.to_authored()))
                .collect(),
        ),
    );
    push_unless_empty(
        &mut members,
        "exclude",
        canonical_set(
            capture
                .exclude
                .iter()
                .map(|p| CanonicalJson::string(p.to_authored()))
                .collect(),
        ),
    );
    CanonicalJson::object_of_distinct_members(members)
}

pub(crate) fn publish_summon_record(publish: &PublishSummon) -> CanonicalJson {
    let mut members = vec![
        member("from", CanonicalJson::string(publish.from.to_string())),
        member(
            "destination",
            CanonicalJson::string(publish.destination.to_authored()),
        ),
    ];
    if publish.destination == PublishDestination::MergeIntoRoot {
        members.push(member(
            "mode",
            CanonicalJson::string(PublishDestination::MERGE),
        ));
        members.push(member(
            "base",
            CanonicalJson::string(PublishDestination::BASE),
        ));
    }
    CanonicalJson::object_of_distinct_members(members)
}

/// The failures as a set, so one test and a list of it are one policy, and
/// the delay only when authored.
fn retry_record(retry: &giwri_grammar::RetryPolicy) -> CanonicalJson {
    let on = retry.on().iter().copied().map(attempt_record).collect();
    let mut members = vec![
        member("on", CanonicalJson::array(canonical_set(on))),
        member(
            "attempts",
            CanonicalJson::saturating_integer(i128::from(retry.attempts())),
        ),
    ];
    if let Some(delay) = retry.delay() {
        members.push(member("delay", CanonicalJson::string(delay.to_string())));
    }
    CanonicalJson::object_of_distinct_members(members)
}

/// The members of a command or boundary Summon's process contract: what runs, under which
/// Runtime and ceiling, what it may write, and which slots it declares.
/// Members are sorted by the encoder, so the order they are pushed in carries
/// nothing.
pub(crate) struct ProcessContract<'a> {
    pub(crate) command: &'a [String],
    pub(crate) boundary: Option<&'a BoundarySummon>,
    pub(crate) reuse: Option<giwri_grammar::ReusePolicy>,
    pub(crate) ambiguous_retry: Option<giwri_grammar::AmbiguousRetry>,
    pub(crate) retry: Option<&'a giwri_grammar::RetryPolicy>,
    pub(crate) runtime: Option<&'a Name>,
    pub(crate) timeout: Option<&'a giwri_grammar::AuthoredDuration>,
    pub(crate) scratch: Option<giwri_grammar::ByteLimit>,
    pub(crate) shared_memory: Option<giwri_grammar::ByteLimit>,
    pub(crate) identity: Option<giwri_grammar::PayloadIdentity>,
    pub(crate) diagnostic_capture: Option<giwri_grammar::DiagnosticCapture>,
    pub(crate) bindings: &'a [Binding],
    pub(crate) slots: &'a std::collections::BTreeMap<Name, SummonSlot>,
}

pub(crate) fn process_contract_members(
    contract: &ProcessContract<'_>,
) -> Vec<(String, CanonicalJson)> {
    let mut members = match contract.boundary {
        None => vec![member(
            record_members::COMMAND,
            // Argv order is semantic and is never reordered.
            CanonicalJson::array(contract.command.iter().map(CanonicalJson::string)),
        )],
        Some(BoundarySummon::Capture(capture)) => {
            vec![member("capture", capture_summon_record(capture))]
        }
        Some(BoundarySummon::Publish(publish)) => {
            vec![member("publish", publish_summon_record(publish))]
        }
    };
    if let Some(reuse) = contract.reuse {
        members.push(member("reuse", CanonicalJson::string(reuse.keyword())));
    }
    if let Some(ambiguous_retry) = contract.ambiguous_retry {
        members.push(member(
            "ambiguous_retry",
            CanonicalJson::string(ambiguous_retry.keyword()),
        ));
    }
    if let Some(retry) = contract.retry {
        members.push(member("retry", retry_record(retry)));
    }
    if let Some(runtime) = contract.runtime {
        members.push(member(
            record_members::RUNTIME,
            CanonicalJson::string(runtime.as_str()),
        ));
    }
    if let Some(timeout) = contract.timeout {
        // The rendering is byte-identical to the accepted authored text, so
        // stating the parsed duration digests exactly what was written.
        members.push(member(
            record_members::TIMEOUT,
            CanonicalJson::string(timeout.to_string()),
        ));
    }
    if let Some(scratch) = contract.scratch {
        // Stated as authored for the reason `timeout` is: `ByteLimit`
        // renders byte-identically to the accepted text.
        members.push(member(
            record_members::SCRATCH,
            CanonicalJson::string(scratch.to_string()),
        ));
    }
    if let Some(shared_memory) = contract.shared_memory {
        members.push(member(
            record_members::SHARED_MEMORY,
            CanonicalJson::string(shared_memory.to_string()),
        ));
    }
    if let Some(identity) = contract.identity {
        members.push(member(
            record_members::IDENTITY,
            CanonicalJson::string(identity.keyword()),
        ));
    }
    if let Some(capture) = contract.diagnostic_capture {
        members.push(member(
            "diagnostic_capture",
            CanonicalJson::string(capture.keyword()),
        ));
    }
    // The normalized record is the authored document's identity, so every path
    // is stated exactly as the author spelled it.
    let bindings = contract.bindings.iter().map(binding_record).collect();
    push_unless_empty(&mut members, "binding", canonical_set(bindings));
    push_keyed_constructs(&mut members, "slots", contract.slots, summon_slot_record);
    members
}

pub(crate) fn runtime_definition_record(runtime: &RuntimeDefinition) -> CanonicalJson {
    let mut members = Vec::new();
    let capabilities = runtime
        .capabilities
        .iter()
        .map(|capability| CanonicalJson::string(capability.keyword()))
        .collect();
    push_unless_empty(&mut members, "capabilities", canonical_set(capabilities));
    // `env` is a keyed map, like `slots`: RFC 8785 member
    // ordering already sorts it, and an empty table is absent exactly like
    // every other empty collection this record digests (see the module's
    // "Absence" rule).
    if !runtime.env.is_empty() {
        let entries = runtime
            .env
            .iter()
            .map(|(key, value)| member(key, CanonicalJson::string(value)))
            .collect();
        members.push(member(
            "env",
            CanonicalJson::object_of_distinct_members(entries),
        ));
    }
    // Secret requirements are names, so the record digests names: which
    // credential this environment requires and the form it arrives in are part
    // of the environment contract, and a value has no member to occupy. The
    // list is authored, but two requirements never share a reference or a
    // delivery target, so it is a set exactly as `capabilities` is.
    let secrets = runtime
        .secrets
        .iter()
        .map(|requirement| {
            CanonicalJson::object_of_distinct_members(vec![
                member("ref", CanonicalJson::string(requirement.reference.as_str())),
                member(
                    requirement.delivery.keyword(),
                    CanonicalJson::string(requirement.delivery.target()),
                ),
            ])
        })
        .collect();
    push_unless_empty(&mut members, "secret", canonical_set(secrets));
    // `source` is execution-relevant and non-secret (Milestone 2.2 O1): which
    // provider realizes this Runtime, and that provider's own source value, is
    // exactly the kind of environment-contract fact `capabilities`, `env`,
    // and `secrets` already are. Absence is absence, matching every other
    // omitted member this record digests.
    if let Some(source) = &runtime.source {
        members.push(member("source", runtime_source_record(source)));
    }
    // Where the payload's name-service files come from is part of the
    // environment contract: a realization's own resolver configuration and
    // GIWRI's template are two environments. The default is absent, so every
    // Runtime recorded before the key existed keeps its identity.
    if runtime.name_service != NameService::Generated {
        members.push(member(
            "name_service",
            CanonicalJson::string(runtime.name_service.keyword()),
        ));
    }
    CanonicalJson::object_of_distinct_members(members)
}

/// One declared `source`, recorded under the provider tag it was authored
/// with.
///
/// Each provider's member is that provider's own vocabulary and nothing else:
/// the record never states a shape both providers share, because they share
/// none. An OCI reference decomposes into the components this crate parsed it
/// into; a Nix installable is one preserved string, because that is the whole
/// of what the authored surface holds (`giwri_grammar`, module doc).
/// The tag is therefore load-bearing rather than decorative — two Runtimes
/// whose sources differ only in which tag they were authored under record
/// different bytes and so have different identities, which is the answer
/// Milestone 2.3 needs: an OCI userspace and a Nix closure are two execution
/// environments, never two spellings of one.
fn runtime_source_record(source: &giwri_grammar::RuntimeSource) -> CanonicalJson {
    match source {
        giwri_grammar::RuntimeSource::Oci(oci) => {
            let reference = oci.reference();
            let mut members = vec![member(
                "repository",
                CanonicalJson::string(reference.repository()),
            )];
            if let Some(tag) = reference.tag() {
                members.push(member("tag", CanonicalJson::string(tag.as_str())));
            }
            if let Some(digest) = reference.digest() {
                members.push(member("digest", CanonicalJson::string(digest.as_str())));
            }
            CanonicalJson::object_of_distinct_members(vec![member(
                "oci",
                CanonicalJson::object_of_distinct_members(members),
            )])
        }
        giwri_grammar::RuntimeSource::Nix(giwri_grammar::NixRuntimeSource::Installable(
            installable,
        )) => CanonicalJson::object_of_distinct_members(vec![member(
            "nix",
            CanonicalJson::string(installable.as_str()),
        )]),
        // The table form records the table: the pinned revision, and the
        // packages as the set they are, so two spellings differing only in
        // authored order are one definition.
        giwri_grammar::RuntimeSource::Nix(giwri_grammar::NixRuntimeSource::PackageSet(set)) => {
            CanonicalJson::object_of_distinct_members(vec![member(
                "nix",
                CanonicalJson::object_of_distinct_members(vec![
                    member("nixpkgs", CanonicalJson::string(set.nixpkgs().as_str())),
                    member(
                        "packages",
                        CanonicalJson::array(canonical_set(
                            set.packages()
                                .iter()
                                .map(|package| CanonicalJson::string(package.as_str()))
                                .collect(),
                        )),
                    ),
                ]),
            )])
        }
    }
}

/// A slot's record. Every path is stated exactly as the author spelled it,
/// because the normalized record is the authored document's identity.
pub(crate) fn summon_slot_record(slot: &SummonSlot) -> CanonicalJson {
    let mut members = Vec::new();
    match &slot.adapter {
        Some(Adapter::Path(path)) => {
            members.push(member("path", CanonicalJson::string(path.to_authored())));
        }
        Some(Adapter::Stream(stream)) => {
            members.push(member(
                "stream",
                CanonicalJson::string(stream.stream.keyword()),
            ));
            // Layered exactly as `timeout` is, in *both* records: an omitted
            // ceiling selects the executor's stated default, and a record that
            // filled that default in could no longer say the author omitted it.
            // The effective value is recorded on the Waking's envelope, which
            // is where an effective ceiling belongs.
            if let Some(limit) = stream.limit {
                members.push(member("limit", CanonicalJson::string(limit.to_string())));
            }
        }
        None => {}
    }
    members.push(member("kind", CanonicalJson::string(slot.kind.keyword())));
    if let Some(shape) = &slot.shape {
        members.push(member("shape", shape.to_canonical_json()));
    }
    CanonicalJson::object_of_distinct_members(members)
}

pub(crate) fn binding_record(binding: &Binding) -> CanonicalJson {
    let mut members = vec![
        member("kind", CanonicalJson::string(binding.kind.keyword())),
        member("path", CanonicalJson::string(binding.path.to_authored())),
    ];
    // Only a cache binding names anything beyond its kind and path, so every
    // other binding records exactly the two members it always did.
    if let Some(cache) = &binding.cache {
        members.push(member("name", CanonicalJson::string(cache.as_str())));
    }
    CanonicalJson::object_of_distinct_members(members)
}

/// The members an Expansion site has: what it expands,
/// over which collection, keyed by which field.
pub(crate) fn expansion_site_members(
    template: &Name,
    collection: &SlotRef,
    key: &Name,
) -> Vec<(String, CanonicalJson)> {
    vec![
        member("template", CanonicalJson::string(template.as_str())),
        member("collection", CanonicalJson::string(collection.to_string())),
        member("key", CanonicalJson::string(key.as_str())),
    ]
}

/// The members a Gather has: its Expansion, the member slot it gathers, and
/// `slots`.
///
/// `slots` is a constant. An author used to spell it out and could write only
/// this, so keeping it gives a Ritual the same identity with the line and
/// without it, and every identity recorded before the line went still holds.
pub(crate) fn gather_members(expansion: &Name, member_slot: &Name) -> Vec<(String, CanonicalJson)> {
    let kind = CanonicalJson::string(SlotKind::Collection.keyword());
    let population = CanonicalJson::object_of_distinct_members(vec![member("kind", kind)]);
    let slots = vec![member(ConsumerGather::output().as_str(), population)];
    vec![
        member("expansion", CanonicalJson::string(expansion.as_str())),
        member("member-slot", CanonicalJson::string(member_slot.as_str())),
        member("slots", CanonicalJson::object_of_distinct_members(slots)),
    ]
}

fn metadata_table(
    location: &str,
    table: &toml::Table,
) -> Result<CanonicalJson, NormalizationError> {
    let mut members = Vec::with_capacity(table.len());
    for (key, value) in table {
        members.push(member(
            key,
            metadata_value(&format!("{location}.{key}"), value)?,
        ));
    }
    Ok(CanonicalJson::object_of_distinct_members(members))
}

/// Converts one preserved metadata value, which this surface deliberately does
/// not constrain, into its canonical JSON counterpart.
fn metadata_value(
    location: &str,
    value: &toml::Value,
) -> Result<CanonicalJson, NormalizationError> {
    let unrepresentable = |error: CanonicalJsonError| {
        NormalizationError::new(location, NormalizationErrorKind::Unrepresentable(error))
    };
    match value {
        toml::Value::String(text) => Ok(CanonicalJson::string(text)),
        toml::Value::Integer(number) => {
            CanonicalJson::exact_integer(*number).map_err(unrepresentable)
        }
        toml::Value::Float(number) => CanonicalJson::number(*number).map_err(unrepresentable),
        toml::Value::Boolean(flag) => Ok(CanonicalJson::boolean(*flag)),
        toml::Value::Datetime(_) => Err(NormalizationError::new(
            location,
            NormalizationErrorKind::UnsupportedDatetime,
        )),
        toml::Value::Array(items) => {
            let mut values = Vec::with_capacity(items.len());
            for (index, item) in items.iter().enumerate() {
                // Authored order is preserved; metadata is opaque content.
                values.push(metadata_value(&format!("{location}[{index}]"), item)?);
            }
            Ok(CanonicalJson::array(values))
        }
        toml::Value::Table(table) => metadata_table(location, table),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::{FaultOverlay, FaultRule};

    fn document(text: &str) -> giwri_grammar::ConsumerRitualDocument {
        giwri_grammar::ConsumerRitualDocument::parse(text).unwrap()
    }

    fn rendered(record: &CanonicalJson) -> String {
        String::from_utf8(record.to_canonical_bytes()).unwrap()
    }

    fn ritual_record(text: &str) -> String {
        let document = document(text);
        rendered(
            &crate::normalized_consumer_ritual_record(document.ritual(), &document.schemas)
                .unwrap(),
        )
    }

    fn metadata_record(body: &str) -> Result<String, NormalizationError> {
        let text = format!(
            concat!(
                giwri_grammar::schema_line!(),
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n",
                "[metadata]\n",
                "{}"
            ),
            body
        );
        let parsed = document(&text);
        let metadata = parsed.metadata.as_ref().unwrap();
        normalized_run_metadata_record(metadata).map(|record| rendered(&record))
    }

    const MINIMAL: &str = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"minimal\"\n",
        "entries = [\"only\"]\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n"
    );

    /// The record carries the layout version and exactly what was authored:
    /// no defaults, no empty collections, no constructs that do not exist.
    #[test]
    fn a_minimal_ritual_records_the_schema_and_nothing_undeclared() {
        assert_eq!(CANONICAL_RECORD_SCHEMA, 1);
        assert_eq!(
            ritual_record(MINIMAL),
            concat!(
                r#"{"default-runtime":"local","entries":["only"],"name":"minimal","#,
                r#""ritual_schema":"0.4.0","runtime":{"local":{}},"schema":1,"#,
                r#""summon":{"only":{"command":["true"]}}}"#
            ),
            "a Runtime declaring nothing records an empty definition",
        );
        assert!(
            !ritual_record(MINIMAL).contains(r#""capabilities""#),
            "an empty capability list is an absent collection like every other"
        );
    }

    /// A boundary Summon records the transition it is, under the same key the
    /// author wrote, and records no `command` — the record says what the
    /// Summon *is* rather than describing it as a command that happens to be
    /// empty.
    ///
    /// The refinement lists are set-like: authored order is not identity, so
    /// two Rituals that list one Capture's excludes in different orders are
    /// one definition and one digest.
    #[test]
    fn a_boundary_summon_records_its_transition_rather_than_an_empty_command() {
        let boundary = |body: &str| {
            format!(
                concat!(
                    giwri_grammar::schema_line!(),
                    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                    "name = \"r\"\n",
                    "entries = [\"only\"]\n",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n",
                    "slots.out = {{ path = \"/out\", kind = \"file\" }}\n",
                    "{}"
                ),
                body
            )
        };

        let captured = ritual_record(&boundary(concat!(
            "[ritual.summon.snapshot]\n",
            "capture = { source = \"results/\", include = [\"results/reports\"], ",
            "exclude = [\"results/logs\", \"results/cache\"] }\n",
            "slots.tree = { kind = \"tree\" }\n",
            "after = [\"only\"]\n"
        )));
        assert!(
            captured.contains(concat!(
                r#""snapshot":{"after":["only"],"capture":{"exclude":["results/cache","results/logs"],"#,
                r#""include":["results/reports"],"source":"results/"},"slots":{"tree":{"kind":"tree"}}}"#
            )),
            "the Capture records its source and both refinement lists: {captured}"
        );
        assert!(
            !captured.contains(r#""snapshot":{"after":["only"],"command""#),
            "a Capture Summon launches nothing and records no command: {captured}"
        );

        let reordered = ritual_record(&boundary(concat!(
            "[ritual.summon.snapshot]\n",
            "capture = { source = \"results/\", include = [\"results/reports\"], ",
            "exclude = [\"results/cache\", \"results/logs\"] }\n",
            "slots.tree = { kind = \"tree\" }\n",
            "after = [\"only\"]\n"
        )));
        assert_eq!(
            reordered, captured,
            "a refinement list is a set, so authored order is not identity"
        );

        let omitted = ritual_record(&boundary(concat!(
            "[ritual.summon.snapshot]\n",
            "capture = { source = \"results/\" }\n",
            "slots.tree = { kind = \"tree\" }\n",
            "after = [\"only\"]\n"
        )));
        assert!(
            omitted.contains(r#""capture":{"source":"results/"}"#),
            "an omitted refinement list is absent rather than empty: {omitted}"
        );

        let published = ritual_record(&boundary(concat!(
            "[ritual.summon.release]\n",
            "publish = { from = \"only.out\", destination = \"dist/report.txt\" }\n"
        )));
        assert!(
            published.contains(
                r#""release":{"publish":{"destination":"dist/report.txt","from":"only.out"}}"#
            ),
            "the Publish records exactly its one source and its destination: {published}"
        );
        assert!(
            !published.contains(r#""slots":{},"#),
            "a sink records no slot table at all: {published}"
        );
    }

    #[test]
    fn a_json_slot_records_its_shape() {
        let record = ritual_record(concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nname = \"r\"\nentries = [\"only\"]\n",
            "default-runtime = \"local\"\nruntime.local.capabilities = []\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
            "slots.score = { path = \"/score.json\", kind = \"json\", ",
            "shape = { type = \"integer\", min = 1, max = 5 } }\n",
        ));

        assert!(record.contains(
            r#""slots":{"score":{"kind":"json","path":"/score.json","shape":{"max":5,"min":1,"type":"integer"}}}"#
        ));
    }

    /// Authored order survives only where order is semantic.
    #[test]
    fn set_valued_lists_are_ordered_and_deduplicated_while_argv_is_not() {
        let text = concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "runtime.net.capabilities = [\"network\", \"network\"]\n",
            "name = \"r\"\n",
            "entries = [\"zeta\", \"alpha\", \"zeta\"]\n",
            "[ritual.summon.zeta]\n",
            "command = [\"z\", \"a\", \"z\"]\n",
            "reuse = \"never\"\n",
            "after = [\"alpha\", \"beta\", \"alpha\"]\n",
            "binding = [\n",
            "  { kind = \"create\", path = \"/b\" },\n",
            "  { kind = \"read\", path = \"/a\" },\n",
            "  { kind = \"create\", path = \"/b\" },\n",
            "]\n",
            "[ritual.summon.alpha]\n",
            "command = [\"true\"]\n"
        );
        let record = ritual_record(text);
        assert!(
            record.starts_with(r#"{"default-runtime":"local","entries":["alpha","zeta"],"#),
            "{record}"
        );
        assert!(record.contains(r#""after":["alpha","beta"]"#), "{record}");
        assert!(
            record.contains(
                r#""binding":[{"kind":"create","path":"/b"},{"kind":"read","path":"/a"}]"#
            ),
            "records sort by their own canonical bytes: {record}"
        );
        assert!(
            record.contains(r#""capabilities":["network"]"#),
            "capabilities stay a canonical set once the vocabulary closes: {record}"
        );
        assert!(
            record.contains(r#""command":["z","a","z"]"#),
            "argv order is semantic and is preserved verbatim: {record}"
        );
        assert!(record.contains(r#""reuse":"never""#), "{record}");
    }

    /// Normalization does not fill defaults, so an explicitly authored default
    /// and an omitted field are different records.
    #[test]
    fn an_explicit_default_is_recorded_and_an_omitted_field_is_absent() {
        let explicit = ritual_record(&MINIMAL.replace(
            "command = [\"true\"]\n",
            "command = [\"true\"]\nreuse = \"never\"\n",
        ));
        assert!(explicit.contains(r#""reuse":"never""#));
        assert!(!ritual_record(MINIMAL).contains("reuse"));

        // An `ambiguous_retry` equal to the value the same Summon would derive
        // is still recorded, because AR-03/AR-04 provenance turns on whether
        // the author declared it, not on what it resolves to.
        let explicit_default = ritual_record(&MINIMAL.replace(
            "command = [\"true\"]\n",
            "command = [\"true\"]\nambiguous_retry = \"safe\"\n",
        ));
        assert!(explicit_default.contains(r#""ambiguous_retry":"safe""#));
        assert!(
            !ritual_record(MINIMAL).contains("ambiguous_retry"),
            "an omitted policy is absent from the authored document's identity"
        );

        // A Summon selecting the very Runtime it would have resolved to by
        // default still records the selection, for the same reason `reuse` and
        // `ambiguous_retry` do: this record digests what was written.
        let explicit_selection = ritual_record(&MINIMAL.replace(
            "command = [\"true\"]\n",
            "command = [\"true\"]\nruntime = \"local\"\n",
        ));
        assert!(
            explicit_selection.contains(r#""runtime":"local""#),
            "a Summon's runtime member is the name it selects: {explicit_selection}"
        );
        assert!(
            ritual_record(MINIMAL).contains(r#""only":{"command":["true"]}"#),
            "and an unselected Runtime is absent rather than resolved here"
        );

        let timeout = ritual_record(&MINIMAL.replace(
            "command = [\"true\"]\n",
            "command = [\"true\"]\ntimeout = \"90s\"\n",
        ));
        assert!(
            timeout.contains(r#""timeout":"90s""#),
            "the authored ceiling is a plain Summon-level key: {timeout}"
        );

        // Each byte ceiling joins the record only when authored, so every Ritual
        // that omits it keeps the bytes the minimal-record pin above states.
        for key in ["scratch", "shared_memory"] {
            let authored = ritual_record(&MINIMAL.replace(
                "command = [\"true\"]\n",
                &format!("command = [\"true\"]\n{key} = \"4GiB\"\n"),
            ));
            assert!(
                authored.contains(&format!(r#""only":{{"command":["true"],"{key}":"4GiB"}}"#)),
                "the authored ceiling is stated exactly as written: {authored}"
            );
            assert!(
                !ritual_record(MINIMAL).contains(key),
                "an omitted ceiling is absent from the authored document's identity"
            );
        }

        // `retry` joins the record only when authored, too, and its failures
        // are a set: one test and a list of it are one policy.
        let retry = |on: &str| {
            ritual_record(&MINIMAL.replace(
                "command = [\"true\"]\n",
                &format!(
                    "command = [\"true\"]\nretry = {{ on = {on}, attempts = 3, delay = \"1m\" }}\n"
                ),
            ))
        };
        let one = retry("{ kind = \"exited\", exit_code = 75 }");
        assert!(
            one.contains(
                r#""only":{"command":["true"],"retry":{"attempts":3,"delay":"1m","on":[{"code":75,"kind":"exited"}]}}"#
            ),
            "{one}"
        );
        assert_eq!(one, retry("[{ kind = \"exited\", exit_code = 75 }]"));
        assert_eq!(
            retry("[{ kind = \"timed_out\" }, { kind = \"exited\", exit_code = 75 }]"),
            retry("[{ kind = \"exited\", exit_code = 75 }, { kind = \"timed_out\" }]")
        );
        assert!(
            !ritual_record(MINIMAL).contains("retry"),
            "an omitted retry policy leaves every existing identity unchanged"
        );

        let empty_list = ritual_record(&MINIMAL.replace(
            "command = [\"true\"]\n",
            "command = [\"true\"]\nafter = []\ninput = []\nbinding = []\n",
        ));
        assert_eq!(
            empty_list,
            ritual_record(MINIMAL),
            "an empty collection and an omitted collection both mean none"
        );
    }

    /// The bump's whole point, checked rather than asserted: the `giwri_schema`
    /// the author writes has moved to `0.6.0`, and the overlay domain — which
    /// no row has ever moved — still records `0.0.1`, so every stored
    /// `normalized-fault-overlay` digest survives every bump byte for byte.
    ///
    /// The `0.6.0` row moves the Ritual surface to `0.4.0` while the overlay
    /// remains at `0.0.1` and project at `0.3.0`. The earlier `0.5.0` row is
    /// retained unchanged in the historical mapping table. Two domains unmoved by one authored bump is the
    /// same property the overlay has demonstrated all along, and the authored
    /// constant and a domain version being different numbers at the same time
    /// is exactly what the table exists to make possible.
    ///
    /// The overlay bytes below are the byte-identity claim itself: they are the
    /// same literal this test pinned before the Runtime bump, before the
    /// second provider tag joined `source`, before boundary Summons moved the
    /// Ritual surface, before the project identity moved the manifest surface,
    /// and before the Capture allowlist moved it again, unedited across all
    /// five.
    #[test]
    fn an_unmoved_domain_records_its_own_version_across_an_authored_bump() {
        use giwri_grammar::SCHEMA_VERSION;

        assert_eq!(SCHEMA_VERSION, "0.6.0");
        let schemas = document(MINIMAL).schemas;
        assert_eq!(schemas.fault_overlay.to_string(), "0.0.1");
        assert_eq!(
            schemas.ritual.to_string(),
            "0.4.0",
            "the `0.6.0` row moves the Ritual domain for consumer-declared admission"
        );
        assert_eq!(schemas.project.to_string(), "0.3.0");

        let overlay = FaultOverlay {
            root_seed: "b7f2".to_owned(),
            derivation: "giwri-fault-prng-v1".to_owned(),
            rules: vec![FaultRule {
                target: Name::new("only").unwrap(),
                family: "process-kill".to_owned(),
                probability: 0.05,
            }],
        };
        assert_eq!(
            normalized_fault_overlay_record(&schemas, &overlay)
                .unwrap()
                .to_canonical_bytes(),
            concat!(
                r#"{"derivation":"giwri-fault-prng-v1","fault_overlay_schema":"0.0.1","#,
                r#""root_seed":"b7f2","#,
                r#""rule":[{"family":"process-kill","probability":0.05,"target":"only"}],"#,
                r#""schema":1}"#
            )
            .as_bytes(),
            "the overlay bytes are pinned across the authored-constant bump"
        );
        assert!(
            ritual_record(MINIMAL).contains(r#""ritual_schema":"0.4.0""#),
            "while the moved domain carries the new surface version"
        );
    }

    /// R4's and R5's shared additive claim: a Ritual that declares neither
    /// `env` nor `secrets` records exactly the members it did before either
    /// addition existed, because an omitted table or list is absent from the
    /// record like every other omitted collection. Each addition only ever
    /// shows up when authored, so the only thing either bump changes for an
    /// unaffected Ritual is the surface version the record states.
    #[test]
    fn a_ritual_declaring_neither_env_nor_secrets_records_no_member_for_either() {
        assert_eq!(
            ritual_record(MINIMAL),
            concat!(
                r#"{"default-runtime":"local","entries":["only"],"name":"minimal","#,
                r#""ritual_schema":"0.4.0","runtime":{"local":{}},"schema":1,"#,
                r#""summon":{"only":{"command":["true"]}}}"#
            ),
            "neither `env` nor `secrets` was authored, so neither member appears"
        );
    }

    /// A Runtime's secret requirements record names and nothing else: which
    /// credential the environment requires, and the adapter it arrives through.
    /// The list is a set, exactly as `capabilities` is, and there is no member
    /// a value could occupy — the authored surface has no such key
    /// (`docs/runtime-environment-and-secret-semantics.md` §8).
    #[test]
    fn runtime_secret_requirements_record_reference_and_delivery_as_a_set() {
        let text = concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\n",
            "default-runtime = \"publish\"\n",
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.runtime.publish]\n",
            "capabilities = [\"network\"]\n",
            "secrets = [\n",
            "  { ref = \"github\", file = \"github-token\" },\n",
            "  { ref = \"agent-api\", env = \"OPENAI_API_KEY\" },\n",
            "]\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n"
        );
        let record = ritual_record(text);
        assert!(
            record.contains(concat!(
                r#""secret":[{"env":"OPENAI_API_KEY","ref":"agent-api"},"#,
                r#"{"file":"github-token","ref":"github"}]"#
            )),
            "the set is ordered by canonical bytes, not by authored order: {record}"
        );

        // Authored order is not content, exactly as it is not for capabilities.
        let reordered = ritual_record(&text.replace(
            concat!(
                "  { ref = \"github\", file = \"github-token\" },\n",
                "  { ref = \"agent-api\", env = \"OPENAI_API_KEY\" },\n"
            ),
            concat!(
                "  { ref = \"agent-api\", env = \"OPENAI_API_KEY\" },\n",
                "  { ref = \"github\", file = \"github-token\" },\n"
            ),
        ));
        assert_eq!(record, reordered);

        let empty = ritual_record(&text.replace(
            concat!(
                "secrets = [\n",
                "  { ref = \"github\", file = \"github-token\" },\n",
                "  { ref = \"agent-api\", env = \"OPENAI_API_KEY\" },\n",
                "]\n"
            ),
            "secrets = []\n",
        ));
        assert!(
            !empty.contains("secret"),
            "an empty requirement list is an absent collection like every other: {empty}"
        );
    }

    /// A declared `source` records the provider tag it was authored under and
    /// that provider's own vocabulary beneath it. The two tags share no shape,
    /// and nothing here invents one for them: an OCI reference is recorded as
    /// the components this crate parsed it into, and a Nix installable as the
    /// one string the authored surface holds.
    #[test]
    fn a_runtime_source_records_its_provider_tag_and_that_provider_vocabulary() {
        let sourced = |declaration: &str| {
            ritual_record(&format!(
                concat!(
                    giwri_grammar::schema_line!(),
                    "[ritual]\n",
                    "default-runtime = \"local\"\n",
                    "name = \"minimal\"\n",
                    "entries = [\"only\"]\n",
                    "[ritual.runtime.local]\n",
                    "source = {{ {declaration} }}\n",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n"
                ),
                declaration = declaration
            ))
        };

        let digest = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let oci = sourced(&format!("oci = \"example.test/base:v1@{digest}\""));
        assert!(
            oci.contains(&format!(
                r#""source":{{"oci":{{"digest":"{digest}","repository":"example.test/base","tag":"v1"}}}}"#
            )),
            "{oci}"
        );

        let nix = sourced("nix = \"./runtime#offline\"");
        assert!(
            nix.contains(r#""source":{"nix":"./runtime#offline"}"#),
            "the installable is preserved exactly, undecomposed: {nix}"
        );

        assert_eq!(
            ritual_record(MINIMAL).matches("source").count(),
            0,
            "a Runtime declaring no source records no member for one"
        );
    }

    /// The table form records the pinned revision and the package set, sorted.
    /// The inline and standalone TOML spellings, and every authored order, are
    /// one definition; the installable form beside it is unchanged.
    #[test]
    fn a_nix_package_set_records_its_revision_and_its_sorted_packages() {
        const REVISION: &str = "478c8314389ef60a6286b825d8ab363ab62f73bd";
        let document = |runtime: &str| {
            ritual_record(&format!(
                concat!(
                    giwri_grammar::schema_line!(),
                    "[ritual]\n",
                    "default-runtime = \"local\"\n",
                    "name = \"minimal\"\n",
                    "entries = [\"only\"]\n",
                    "{runtime}",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n"
                ),
                runtime = runtime
            ))
        };
        let inline = document(&format!(
            "[ritual.runtime.local]\nsource = {{ nix = {{ nixpkgs = \"{REVISION}\", packages = \
             [\"coreutils\", \"bashInteractive\", \"python3Packages.numpy\"] }} }}\n"
        ));
        assert!(
            inline.contains(&format!(
                r#""source":{{"nix":{{"nixpkgs":"{REVISION}","packages":["bashInteractive","coreutils","python3Packages.numpy"]}}}}"#
            )),
            "{inline}"
        );
        let standalone = document(&format!(
            "[ritual.runtime.local.source.nix]\nnixpkgs = \"{REVISION}\"\npackages = \
             [\"python3Packages.numpy\", \"coreutils\", \"bashInteractive\"]\n"
        ));
        assert_eq!(standalone, inline, "spelling and order are not identity");

        let other = document(&format!(
            "[ritual.runtime.local]\nsource = {{ nix = {{ nixpkgs = \"{REVISION}\", packages = \
             [\"coreutils\"] }} }}\n"
        ));
        assert_ne!(other, inline, "a different set is a different definition");
    }

    /// `name_service` is recorded only when it departs from its default, so
    /// every Runtime identity taken before the key existed is unchanged and a
    /// Runtime spelling the default is the same Runtime as one omitting it.
    #[test]
    fn a_runtimes_name_service_is_recorded_only_when_it_is_the_realizations() {
        let declared = |declaration: &str| {
            ritual_record(&MINIMAL.replace(
                "runtime.local.capabilities = []",
                &format!("runtime.local.capabilities = []\nruntime.local.{declaration}"),
            ))
        };
        let realization = declared("name_service = \"realization\"");
        assert!(
            realization.contains(r#""name_service":"realization""#),
            "{realization}"
        );
        assert_eq!(
            declared("name_service = \"generated\""),
            ritual_record(MINIMAL)
        );
        assert!(!ritual_record(MINIMAL).contains("name_service"));
    }

    /// Runtime-authored `env` is a keyed set: authored order and repetition
    /// carry no content, and it appears only when authored, mirroring
    /// `capabilities`'s own equivalences one section up.
    #[test]
    fn runtime_env_is_a_keyed_map_absent_when_omitted() {
        let text = concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\n",
            "runtime.local.capabilities = []\n",
            "runtime.local.env = { RUST_LOG = \"debug\", PATH = \"/usr/bin\" }\n",
            "default-runtime = \"local\"\n",
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n"
        );
        let record = ritual_record(text);
        assert!(
            record.contains(r#""env":{"PATH":"/usr/bin","RUST_LOG":"debug"}"#),
            "env members are sorted by key like every other object: {record}"
        );

        assert!(
            !ritual_record(MINIMAL).contains(r#""env""#),
            "an omitted env table is absent, not an empty one"
        );

        let empty = ritual_record(&MINIMAL.replace(
            "runtime.local.capabilities = []\n",
            "runtime.local.capabilities = []\nruntime.local.env = {}\n",
        ));
        assert_eq!(
            empty,
            ritual_record(MINIMAL),
            "an empty env table and an omitted one are one contract"
        );
    }

    #[test]
    fn a_fault_overlay_records_its_version_seed_derivation_and_sorted_rules() {
        let schemas = document(MINIMAL).schemas;
        let overlay = FaultOverlay {
            root_seed: "b7f2".to_owned(),
            derivation: "giwri-fault-prng-v1".to_owned(),
            rules: vec![
                FaultRule {
                    target: Name::new("zeta").unwrap(),
                    family: "slow-io".to_owned(),
                    probability: 1.0,
                },
                FaultRule {
                    target: Name::new("alpha").unwrap(),
                    family: "process-kill".to_owned(),
                    probability: 0.05,
                },
            ],
        };
        assert_eq!(
            rendered(&normalized_fault_overlay_record(&schemas, &overlay).unwrap()),
            concat!(
                r#"{"derivation":"giwri-fault-prng-v1","#,
                r#""fault_overlay_schema":"0.0.1","root_seed":"b7f2","#,
                r#""rule":[{"family":"process-kill","probability":0.05,"target":"alpha"},"#,
                r#"{"family":"slow-io","probability":1,"target":"zeta"}],"#,
                r#""schema":1}"#
            ),
            "rules are a set ordered by canonical bytes: a Summon carries at most one"
        );

        let reordered = FaultOverlay {
            rules: overlay.rules.iter().rev().cloned().collect(),
            ..overlay.clone()
        };
        assert_eq!(
            rendered(&normalized_fault_overlay_record(&schemas, &reordered).unwrap()),
            rendered(&normalized_fault_overlay_record(&schemas, &overlay).unwrap()),
            "authored rule order is not overlay content"
        );

        let inert = FaultOverlay {
            rules: Vec::new(),
            ..overlay.clone()
        };
        assert_eq!(
            rendered(&normalized_fault_overlay_record(&schemas, &inert).unwrap()),
            concat!(
                r#"{"derivation":"giwri-fault-prng-v1","#,
                r#""fault_overlay_schema":"0.0.1","root_seed":"b7f2","schema":1}"#
            )
        );

        let unrepresentable = FaultOverlay {
            rules: vec![FaultRule {
                target: Name::new("gamma").unwrap(),
                family: "process-kill".to_owned(),
                probability: f64::INFINITY,
            }],
            ..overlay
        };
        let error = normalized_fault_overlay_record(&schemas, &unrepresentable).unwrap_err();
        assert_eq!(error.location(), "fault_overlay.rule[0].probability");
        assert_eq!(
            error.to_string(),
            concat!(
                "fault_overlay.rule[0].probability: ",
                "JSON has no representation for the number inf"
            )
        );
    }

    /// Descriptive metadata is unconstrained content, preserved faithfully.
    #[test]
    fn metadata_is_preserved_faithfully_under_its_own_member() {
        assert_eq!(
            metadata_record(concat!(
                "study = \"ci-pipeline-reliability\"\n",
                "replicates = 30\n",
                "threshold = 0.5\n",
                "published = false\n",
                "tags = [\"ci\", \"demo\", \"ci\"]\n",
                "nested = { b = 1, a = 2 }\n"
            ))
            .unwrap(),
            concat!(
                r#"{"metadata":{"nested":{"a":2,"b":1},"published":false,"#,
                r#""replicates":30,"study":"ci-pipeline-reliability","#,
                r#""tags":["ci","demo","ci"],"threshold":0.5},"schema":1}"#
            ),
            "metadata array order is authored order and repeats are kept"
        );
    }

    #[test]
    fn metadata_values_without_a_canonical_json_form_are_refused_and_located() {
        let datetime = metadata_record("started_at = 2026-08-23T10:00:00Z\n").unwrap_err();
        assert_eq!(datetime.location(), "metadata.started_at");
        assert_eq!(
            datetime.kind(),
            &NormalizationErrorKind::UnsupportedDatetime
        );
        assert_eq!(
            datetime.to_string(),
            concat!(
                "metadata.started_at: TOML datetimes have no canonical JSON ",
                "representation; record the value as a string"
            )
        );

        let wide = metadata_record("counts = [1, 9007199254740992]\n").unwrap_err();
        assert_eq!(wide.location(), "metadata.counts[1]");
        assert_eq!(
            wide.kind(),
            &NormalizationErrorKind::Unrepresentable(CanonicalJsonError::InexactInteger(
                9_007_199_254_740_992
            ))
        );

        let infinite = metadata_record("ratio = { observed = inf }\n").unwrap_err();
        assert_eq!(infinite.location(), "metadata.ratio.observed");
        assert!(
            infinite
                .to_string()
                .ends_with("JSON has no representation for the number inf")
        );

        let cloned = infinite.clone();
        assert_eq!(cloned, infinite);
        assert!(format!("{infinite:?}").contains("observed"));
    }

    /// The normalized record digests what was *written*: an omitted ceiling,
    /// an omitted retention policy, and an omitted `stdin` are each absent,
    /// and each authored one is stated exactly as authored.
    #[test]
    fn the_stdio_keys_are_recorded_only_when_they_were_authored() {
        let bare = ritual_record(MINIMAL);
        for absent in ["stdin", "diagnostic_capture", "stream", "limit"] {
            assert!(
                !bare.contains(&format!("\"{absent}\"")),
                "{absent} was not authored, so the record does not state it: {bare}"
            );
        }

        let stream = ritual_record(&MINIMAL.replace(
            "command = [\"true\"]\n",
            "command = [\"true\"]\nslots.said = { stream = \"stderr\", limit = \"1MiB\", kind = \"collection\" }\n",
        ));
        assert!(
            stream.contains(r#""said":{"kind":"collection","limit":"1MiB","stream":"stderr"}"#),
            "the adapter and its ceiling are stated as authored: {stream}"
        );

        let unbounded = ritual_record(&MINIMAL.replace(
            "command = [\"true\"]\n",
            "command = [\"true\"]\nslots.said = { stream = \"stderr\", kind = \"file\" }\n",
        ));
        assert!(
            unbounded.contains(r#""said":{"kind":"file","stream":"stderr"}"#)
                && !unbounded.contains("\"limit\""),
            "an omitted ceiling is absent exactly as an omitted timeout is: {unbounded}"
        );

        let declared = ritual_record(&MINIMAL.replace(
            "command = [\"true\"]\n",
            "command = [\"true\"]\ndiagnostic_capture = \"retain\"\n",
        ));
        assert!(
            declared.contains(r#""diagnostic_capture":"retain""#),
            "an explicit declaration equal to the derived value is still an explicit one, \
             and provenance has to be able to say so: {declared}"
        );

        let ritual_wide = ritual_record(&MINIMAL.replace(
            "name = \"minimal\"\n",
            "name = \"minimal\"\ndiagnostic_capture = \"discard\"\n",
        ));
        assert!(
            ritual_wide
                .starts_with(r#"{"default-runtime":"local","diagnostic_capture":"discard","#),
            "the Ritual-wide setting is an authored key of the Ritual domain: {ritual_wide}"
        );
    }

    /// A `stdin` declaration is recorded as the table it is authored as, so a
    /// later source class joins it additively rather than reinterpreting a
    /// bare string.
    #[test]
    fn a_stdin_declaration_is_recorded_as_its_authored_table() {
        let text = concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"minimal\"\nentries = [\"a\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\n",
            "slots.out = { path = \"/out\", kind = \"file\" }\n",
            "[ritual.summon.b]\ncommand = [\"true\"]\nstdin = { from = \"a.out\" }\n"
        );
        let record = ritual_record(text);
        assert!(record.contains(r#""stdin":{"from":"a.out"}"#), "{record}");
    }
}
