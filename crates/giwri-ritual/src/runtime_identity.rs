//! The content identity of the exact Runtime definition a Summon executes
//! under.
//!
//! A Summon's authored `runtime` reference is a *name*, and a name is not
//! execution provenance: the definition it points at may be edited, and the
//! Ritual's `default-runtime` may be re-aimed. Elaboration already resolves
//! that name once — [`ValidatedRitual::runtime_selection`] pins which
//! definition each Summon executes under, and the elaborated-graph record
//! digests that resolution. This module takes the remaining step and gives the
//! pinned definition its own content identity, so that everything downstream —
//! the provider resolution that obtains a realization for it, and the
//! per-Waking provenance that records which realization was actually used —
//! names one immutable environment contract rather than re-resolving an
//! author-facing name at execution time, when its meaning may have moved.
//!
//! # What may reach this identity
//!
//! The identity is taken over the *same* canonical record the normalized and
//! elaborated identities already carry the definition as —
//! `runtime_definition_record` — under this module's own digest domain.
//! There is no second encoding of a Runtime definition and no second
//! canonicalization path: what the authored surface treats as a set stays a
//! set here, and what it treats as authored decoration never arrives here at
//! all.
//!
//! That the record is the *only* input is the structural guarantee about
//! secrets. A Runtime definition is an authored, non-secret contract; it holds
//! no secret material today, and this identity has no way to be handed any.
//! When secret requirements are declared on Runtimes (R5), a secret reference
//! *name* or delivery form may legitimately participate, because which secret
//! a Summon requires and how it is delivered are part of the environment
//! contract. A secret **value** never may, and cannot be smuggled in through
//! this seam without first being placed in the authored definition, where the
//! authored surface itself refuses it.
//!
//! [`runtime_definition_identity`] enforces the same thing at compile time by
//! naming every field of [`RuntimeDefinition`] exhaustively: a field added to
//! that type fails to compile here until someone states, deliberately, whether
//! it belongs in the identity.

use crate::document_normalization::runtime_definition_record;
use crate::graph::ValidatedRitual;
use giwri_domain::{ContentDigest, DigestDomain};
use giwri_grammar::Name;
use giwri_grammar::RuntimeDefinition;

/// The exact Runtime definition one Summon of a pinned graph executes under:
/// the name elaboration resolved to, that name's definition, and the
/// definition's content identity.
///
/// This is the whole seam a consumer needs. Holding one of these, provider
/// resolution never looks a Runtime name up again — the pinned definition and
/// its identity are already in hand, so a later edit to the Ritual cannot
/// silently change what a resolution was for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveRuntime<'graph> {
    name: &'graph Name,
    definition: &'graph RuntimeDefinition,
    identity: ContentDigest,
}

impl<'graph> EffectiveRuntime<'graph> {
    /// The declared Runtime name this Summon resolved to.
    ///
    /// It is provenance — what the author selected, or what
    /// `default-runtime` supplied — and not the thing to resolve again.
    #[must_use]
    pub const fn name(&self) -> &'graph Name {
        self.name
    }

    /// The pinned definition itself.
    #[must_use]
    pub const fn definition(&self) -> &'graph RuntimeDefinition {
        self.definition
    }

    /// The definition's content identity, under
    /// [`DigestDomain::RuntimeDefinition`].
    ///
    /// Two Summons — in one Ritual or in two — that execute under the same
    /// environment contract carry the same identity here, whatever names their
    /// authors gave it. Two contracts that differ in any execution-relevant
    /// authored field never do.
    #[must_use]
    pub const fn identity(&self) -> ContentDigest {
        self.identity
    }
}

/// The content identity of the Runtime definition `definition`.
///
/// Taken over the canonical record of the definition, under
/// [`DigestDomain::RuntimeDefinition`]: the authored spelling that produced it
/// is not identity, and neither is the name any Ritual filed it under.
#[must_use]
pub fn runtime_definition_identity(definition: &RuntimeDefinition) -> ContentDigest {
    // Naming every field is the point of this binding, not a use of it: a
    // field added to `RuntimeDefinition` stops compiling here, so no future
    // field — least of all a secret-bearing one — reaches or misses this
    // identity by inattention.
    //
    // `env` (R4) is deliberately included: it is Runtime-authored, non-secret,
    // and execution-relevant in exactly the sense `capabilities` already is —
    // see this module's own doc comment on what may reach this identity. A
    // provider resolution obtained for one `env` contract must never be
    // silently reused for a Runtime whose authored environment differs.
    // `secrets` (R5) is deliberately included, and is exactly the case this
    // module's doc comment anticipated: a secret *reference name* and its
    // *delivery form* are the environment contract — which credential this
    // Runtime needs and where in the process it appears — while a secret
    // *value* has no representation on the authored surface at all
    // (`SecretRequirement` is two names). Including the requirement therefore
    // adds no way to smuggle a value in, and excluding it would let a
    // realization obtained for a Runtime requiring no credential be reused for
    // one that requires a publishing token.
    // `source` (Milestone 2.2 O1) is deliberately included: which provider
    // realizes this Runtime, and that provider's own reference, is exactly the
    // kind of execution-relevant, non-secret fact `capabilities`, `env`, and
    // `secrets` already are. A realization obtained for one declared source —
    // or for no declared source at all — must never be reused for another.
    let RuntimeDefinition {
        capabilities: _,
        env: _,
        secrets: _,
        source: _,
    } = definition;

    ContentDigest::compute(
        DigestDomain::RuntimeDefinition,
        &runtime_definition_record(definition).to_canonical_bytes(),
    )
}

/// The exact Runtime `summon` executes under in the pinned graph `graph`, or
/// `None` when `graph` declares no such Summon.
///
/// The resolution itself already happened, once, during validation; this reads
/// it. Nothing here consults `default-runtime` or an authored `runtime` key,
/// because by this point there is no name left to interpret.
#[must_use]
pub fn effective_runtime<'graph>(
    graph: &'graph ValidatedRitual,
    summon: &Name,
) -> Option<EffectiveRuntime<'graph>> {
    let name = graph.runtime_selection().get(summon)?;
    // The selection map only ever names a declared Runtime — validation
    // refuses a dangling reference — so this lookup restates that invariant.
    let definition = &graph.ritual().runtimes[name];
    Some(EffectiveRuntime {
        name,
        definition,
        identity: runtime_definition_identity(definition),
    })
}

/// The Runtime a consumer-declared Summon runs on: its own selection, or the
/// Ritual's default. `None` for an undeclared Summon or Runtime, which
/// consumer validation already refuses.
#[must_use]
pub fn consumer_effective_runtime<'ritual>(
    ritual: &'ritual giwri_grammar::ConsumerRitual,
    summon: &Name,
) -> Option<EffectiveRuntime<'ritual>> {
    let name = ritual
        .summons
        .get(summon)?
        .runtime
        .as_ref()
        .or(ritual.default_runtime.as_ref())?;
    let (name, definition) = ritual.runtimes.get_key_value(name)?;
    Some(EffectiveRuntime {
        name,
        definition,
        identity: runtime_definition_identity(definition),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::DigestDomain;

    #[test]
    fn a_consumer_summon_runs_on_its_selection_or_the_default() {
        let ritual = giwri_grammar::ConsumerRitualDocument::parse(
            r#"
giwri_schema = "0.6.0"
[ritual]
name = "r"
entries = ["a"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.runtime.other]
[ritual.summon.a]
command = ["true"]
[ritual.summon.b]
command = ["true"]
runtime = "other"
when = { producer = "a", disposition = "resolved" }
"#,
        )
        .unwrap()
        .ritual;
        let runtime = |name: &str| {
            consumer_effective_runtime(&ritual, &Name::new(name).unwrap())
                .map(|runtime| runtime.name().to_string())
        };
        assert_eq!(runtime("a").as_deref(), Some("local"));
        assert_eq!(runtime("b").as_deref(), Some("other"));
        assert_eq!(runtime("c"), None);
    }
    use giwri_grammar::RitualDocument;

    fn graph(text: &str) -> ValidatedRitual {
        let document = RitualDocument::parse(text).expect("fixture must parse");
        ValidatedRitual::validate(document.ritual).expect("fixture must validate")
    }

    fn name(text: &str) -> Name {
        Name::new(text).expect("fixture name")
    }

    /// One Summon, one Runtime table, everything else held still.
    fn ritual(runtimes: &str, default: &str, selection: &str) -> String {
        format!(
            "giwri_schema = \"0.5.1\"\n[ritual]\n{runtimes}default-runtime = \"{default}\"\n\
             name = \"r\"\nentries = [\"only\"]\n[ritual.summon.only]\n\
             command = [\"make\"]\n{selection}"
        )
    }

    fn identity_of(text: &str) -> ContentDigest {
        let graph = graph(text);
        effective_runtime(&graph, &name("only"))
            .expect("the fixture declares this Summon")
            .identity()
    }

    /// Two Runtime definitions that grant different authority are two
    /// contracts, and an identity that collapsed them would let R2 reuse a
    /// realization obtained under authority the Summon was never granted.
    #[test]
    fn materially_different_runtime_definitions_have_different_identities() {
        let inert = ritual("runtime.local.capabilities = []\n", "local", "");
        let effectful = ritual("runtime.local.capabilities = [\"network\"]\n", "local", "");

        assert_ne!(identity_of(&inert), identity_of(&effectful));
        assert_eq!(
            identity_of(&inert).domain(),
            DigestDomain::RuntimeDefinition,
            "the identity states which kind of thing it identifies"
        );
    }

    /// Two Runtime definitions differing only in their authored `env` are two
    /// environment contracts, exactly as differing `capabilities` are (R4):
    /// a provider resolution obtained for one must never be reused for the
    /// other.
    #[test]
    fn runtime_definitions_differing_only_in_env_have_different_identities() {
        let bare = ritual("runtime.local.capabilities = []\n", "local", "");
        let with_env = ritual(
            "runtime.local = { capabilities = [], env = { RUST_LOG = \"debug\" } }\n",
            "local",
            "",
        );
        let with_different_env = ritual(
            "runtime.local = { capabilities = [], env = { RUST_LOG = \"trace\" } }\n",
            "local",
            "",
        );

        assert_ne!(identity_of(&bare), identity_of(&with_env));
        assert_ne!(identity_of(&with_env), identity_of(&with_different_env));
    }

    /// `env` is a keyed table, so which order its variables were authored in
    /// is not identity, mirroring the guarantee `capabilities` already gets
    /// from the shared canonical encoding.
    #[test]
    fn env_key_ordering_does_not_reach_the_identity() {
        let first = ritual(
            "runtime.local = { capabilities = [], env = { A = \"1\", B = \"2\" } }\n",
            "local",
            "",
        );
        let second = ritual(
            "runtime.local = { capabilities = [], env = { B = \"2\", A = \"1\" } }\n",
            "local",
            "",
        );
        assert_eq!(
            identity_of(&first),
            identity_of(&second),
            "authored env-key order is not execution-relevant content"
        );

        let empty = ritual(
            "runtime.local = { capabilities = [], env = {} }\n",
            "local",
            "",
        );
        let omitted = ritual("runtime.local.capabilities = []\n", "local", "");
        assert_eq!(
            identity_of(&empty),
            identity_of(&omitted),
            "an empty env table and an omitted one are one contract"
        );
    }

    /// Two Runtime definitions requiring different credentials, or delivering
    /// one credential differently, are two environment contracts (R5). The
    /// identity separates them for the same reason it separates `capabilities`:
    /// a realization obtained for a Runtime that receives no credential must
    /// never be reused for one that receives a publishing token.
    ///
    /// The secret *value* is absent from both sides of every comparison here,
    /// and structurally so: the whole of a requirement is two names, and there
    /// is no authored key a value could occupy.
    #[test]
    fn runtime_definitions_differing_only_in_secret_requirements_have_different_identities() {
        let bare = ritual("runtime.local.capabilities = []\n", "local", "");
        let agent = ritual(
            "runtime.local = { secrets = [{ ref = \"agent-api\", env = \"KEY\" }] }\n",
            "local",
            "",
        );
        let publish = ritual(
            "runtime.local = { secrets = [{ ref = \"github\", env = \"KEY\" }] }\n",
            "local",
            "",
        );
        let by_file = ritual(
            "runtime.local = { secrets = [{ ref = \"agent-api\", file = \"KEY\" }] }\n",
            "local",
            "",
        );

        assert_ne!(identity_of(&bare), identity_of(&agent));
        assert_ne!(
            identity_of(&agent),
            identity_of(&publish),
            "which credential the environment requires is the contract"
        );
        assert_ne!(
            identity_of(&agent),
            identity_of(&by_file),
            "and so is the form it arrives in"
        );

        let reordered_one = ritual(
            "runtime.local = { secrets = [{ ref = \"a\", env = \"A\" }, { ref = \"b\", env = \"B\" }] }\n",
            "local",
            "",
        );
        let reordered_two = ritual(
            "runtime.local = { secrets = [{ ref = \"b\", env = \"B\" }, { ref = \"a\", env = \"A\" }] }\n",
            "local",
            "",
        );
        assert_eq!(
            identity_of(&reordered_one),
            identity_of(&reordered_two),
            "authored requirement order is not execution-relevant content"
        );

        let empty = ritual("runtime.local = { secrets = [] }\n", "local", "");
        assert_eq!(
            identity_of(&empty),
            identity_of(&ritual("runtime.local = {}\n", "local", "")),
            "an empty requirement list and an omitted one are one contract"
        );
    }

    /// Two Runtime definitions differing only in declared `source` are two
    /// environment contracts (Milestone 2.2 O1): a realization obtained for
    /// one declared source, or for none at all, must never be reused for
    /// another.
    #[test]
    fn runtime_definitions_differing_only_in_source_have_different_identities() {
        let bare = ritual("runtime.local.capabilities = []\n", "local", "");
        let sourced = ritual(
            "runtime.local = { source = { oci = \"example.test/base:v1\" } }\n",
            "local",
            "",
        );
        let other_repository = ritual(
            "runtime.local = { source = { oci = \"example.test/other:v1\" } }\n",
            "local",
            "",
        );
        let digest = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let by_digest = ritual(
            &format!("runtime.local = {{ source = {{ oci = \"example.test/base@{digest}\" }} }}\n"),
            "local",
            "",
        );

        assert_ne!(
            identity_of(&bare),
            identity_of(&sourced),
            "a declared source is a different environment contract than none at all"
        );
        assert_ne!(
            identity_of(&sourced),
            identity_of(&other_repository),
            "two different repositories are two different contracts"
        );
        assert_ne!(
            identity_of(&sourced),
            identity_of(&by_digest),
            "a tag and a digest of the same repository are two different contracts"
        );

        // Milestone 2.3 N1: the second provider tag is a third contract, not a
        // second spelling of either of the first two. Nothing here or
        // downstream may infer that an OCI userspace and a Nix closure are the
        // same execution environment.
        let by_installable = ritual(
            "runtime.local = { source = { nix = \"./runtime#offline\" } }\n",
            "local",
            "",
        );
        let other_installable = ritual(
            "runtime.local = { source = { nix = \"./runtime#online\" } }\n",
            "local",
            "",
        );
        assert_ne!(
            identity_of(&bare),
            identity_of(&by_installable),
            "a declared Nix source is a different contract than none at all"
        );
        assert_ne!(
            identity_of(&sourced),
            identity_of(&by_installable),
            "two providers are two contracts, whatever either one realizes"
        );
        assert_ne!(
            identity_of(&by_installable),
            identity_of(&other_installable),
            "two installables are two contracts"
        );
    }

    /// `capabilities` is a set and the Runtime table is keyed, so neither
    /// authored order nor authored repetition is semantic content. This layer
    /// asserts the guarantee the shared canonical encoding already provides.
    #[test]
    fn authored_ordering_and_repetition_do_not_reach_the_identity() {
        let once = ritual("runtime.local.capabilities = [\"network\"]\n", "local", "");
        let twice = ritual(
            "runtime.local.capabilities = [\"network\", \"network\"]\n",
            "local",
            "",
        );
        assert_eq!(identity_of(&once), identity_of(&twice));

        let empty = ritual("runtime.local.capabilities = []\n", "local", "");
        let omitted = ritual("runtime.local = {}\n", "local", "");
        assert_eq!(
            identity_of(&empty),
            identity_of(&omitted),
            "an empty capability set and an omitted one are one contract"
        );

        let first = ritual(
            "runtime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\n",
            "local",
            "",
        );
        let second = ritual(
            "runtime.net.capabilities = [\"network\"]\nruntime.local.capabilities = []\n",
            "local",
            "",
        );
        assert_eq!(
            identity_of(&first),
            identity_of(&second),
            "which order the Runtime tables were authored in is not identity"
        );
    }

    /// The identity is taken over the definition the pinned graph resolved to,
    /// not over the author-facing name that pointed at it.
    #[test]
    fn the_identity_is_rooted_in_the_pinned_definition_not_the_authored_name() {
        let under_one_name = ritual("runtime.local.capabilities = [\"network\"]\n", "local", "");
        let under_another = ritual("runtime.net.capabilities = [\"network\"]\n", "net", "");
        assert_eq!(
            identity_of(&under_one_name),
            identity_of(&under_another),
            "one contract under two names is one identity"
        );

        let renamed = ritual("runtime.local.capabilities = []\n", "local", "");
        assert_ne!(
            identity_of(&under_one_name),
            identity_of(&renamed),
            "one name over two contracts is two identities"
        );

        let selected = ritual(
            "runtime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\n",
            "local",
            "runtime = \"net\"\n",
        );
        assert_eq!(
            identity_of(&selected),
            identity_of(&under_one_name),
            "an explicit selection pins the definition it names"
        );
        assert_eq!(
            identity_of(&ritual(
                "runtime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\n",
                "net",
                "",
            )),
            identity_of(&under_one_name),
            "so does the Ritual default, resolved once at elaboration"
        );
    }

    /// The whole seam R2 consumes, in one value: the pinned name, the exact
    /// definition, and its identity, with no name left to re-resolve.
    #[test]
    fn the_effective_runtime_carries_the_pinned_name_definition_and_identity() {
        let text = ritual(
            "runtime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\n",
            "local",
            "runtime = \"net\"\n",
        );
        let graph = graph(&text);
        let effective = effective_runtime(&graph, &name("only")).expect("declared Summon");

        assert_eq!(effective.name(), &name("net"));
        assert_eq!(
            effective.definition(),
            graph.runtime(&name("only")).expect("declared Summon")
        );
        assert_eq!(
            effective.identity(),
            runtime_definition_identity(effective.definition())
        );

        let copied = effective;
        assert_eq!(copied, effective);
        assert!(format!("{effective:?}").contains("identity"));
    }

    /// A name this graph never declared has no effective Runtime at all.
    #[test]
    fn a_summon_the_graph_does_not_declare_has_no_effective_runtime() {
        let graph = graph(&ritual("runtime.local.capabilities = []\n", "local", ""));
        assert!(effective_runtime(&graph, &name("absent")).is_none());
    }

    /// A layout snapshot of the identity's canonical bytes.
    ///
    /// Its purpose is not the digits. A field added to [`RuntimeDefinition`]
    /// that reaches this identity moves these digests, so the addition cannot
    /// land without someone stating, deliberately, that the new field is
    /// execution-relevant and non-secret. Secret reference *names* may
    /// legitimately move them; a secret *value* never may.
    #[test]
    fn the_identity_layout_is_pinned_against_a_silent_field_addition() {
        assert_eq!(
            identity_of(&ritual("runtime.local.capabilities = []\n", "local", "")).to_string(),
            "runtime-definition:b3:\
             7238f081b286e6c1cd4b09b42a42ccca06f17a467df97d5e36b606df1df1412c"
        );
        assert_eq!(
            identity_of(&ritual(
                "runtime.local.capabilities = [\"network\"]\n",
                "local",
                ""
            ))
            .to_string(),
            "runtime-definition:b3:\
             54f4cf8d5c2f2681a8deeab1d514cfb733a48f55ff87af32f4a3bc8f78f6697b"
        );
    }
}
