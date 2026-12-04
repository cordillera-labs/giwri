//! Deterministic, explicit construction of the non-secret process environment
//! a Waking's payload actually receives.
//!
//! `docs/runtime-environment-and-secret-semantics.md` states the layer this
//! module implements (§1, §8):
//!
//! ```text
//! Runtime realization
//!     executable userspace
//!     runtime dependencies
//!     non-secret environment      <- this module composes this
//!     ambient capability envelope
//!     ephemeral secret injections
//! ```
//!
//! A payload's process environment is not an inherited host accident. It is
//! composed, deterministically, from exactly two non-secret sources:
//!
//! - a **provider-default contribution** — the environment a Runtime provider
//!   supplies as part of realizing executable userspace (a seam here; R2/R3
//!   supply providers and therefore real contributions);
//! - the **Runtime-authored `env`** declared on the selected Runtime
//!   definition (`giwri-grammar`'s [`RuntimeDefinition::env`]).
//!
//! # The conflict rule
//!
//! `docs/runtime-environment-and-secret-semantics.md` §9's open-questions list
//! (bottom of the document) names "how provider-supplied default environment
//! and Ritual-authored environment compose" as unsettled at the document
//! level. M2.1 R4 needs a *total*, deterministic rule to compose anything at
//! all, so this module states and freezes one:
//!
//! > **Runtime-authored environment wins over provider defaults.**
//!
//! An author who names a variable is making an explicit, reviewable
//! declaration about this Summon's environment contract; a provider default is
//! ambient convenience supplied *underneath* that contract, not a peer
//! authority over it. The rule is also order-independent by construction:
//! composing two `BTreeMap`s by "start from provider defaults, then let
//! authored entries overwrite" does not depend on any iteration order, because
//! both inputs are already keyed and deduplicated.
//!
//! That deduplication is a fact about the map's keys, and it means what it says
//! only because the authored surface already refused any key the operating
//! system would read as a different name than Rust does. A key holding `=`
//! would be one: `Command::env` accepts it and the kernel takes the part before
//! the separator as the variable's name, so two Rust-distinct keys could arrive
//! as one variable and the rule above would decide nothing. `RuntimeDefinition`
//! parsing is where that is refused — through the same `EnvironmentVariableName`
//! a secret's environment delivery answers to — and this layer composes names
//! that are already names.
//!
//! # What is deliberately excluded
//!
//! Nothing here reads the engine's own ambient process environment as a
//! source. [`EffectiveEnvironment::compose`] takes two explicit maps and
//! produces a third; the payload's actual environment is exactly what
//! [`EffectiveEnvironment::as_process_environment`] returns, told to
//! [`giwri_sandbox::SandboxSpec`] over a spec that already `env_clear`s before
//! launch (see `giwri-sandbox`'s `unsandboxed` and `linux_namespaces` launch
//! paths). An engine operational variable such as `GIWRI_SANDBOX_HELPER`
//! therefore cannot leak into a payload merely because the engine process
//! itself received it: nothing in the construction path ever consults
//! [`std::env`] on the engine's own behalf.
//!
//! The one place this module deliberately does read [`std::env`] is
//! [`InvocationEnvironmentSelection::read`], and it is narrow by construction:
//! it names exactly one variable and reads exactly that one. This is the
//! explicit-selection seam a future engine-private secret source (R5) will
//! hold configuration for and call into; it performs no delivery into a
//! payload and grants no ambient inheritance of anything else the engine's
//! own environment happens to carry.

use std::collections::BTreeMap;

// The companion variable's name is one rule, stated once. It lives in
// `giwri-grammar` because the authored surface is what refuses a Runtime
// whose file-delivered secrets collide under it, and a second spelling here
// would be a second opinion about which destinations a payload receives.
pub use giwri_grammar::secret_path_variable;

/// Where one effective process-environment variable's value came from.
///
/// Retained so a Waking can explain, for every variable a payload actually
/// received, whether it arrived because the Runtime's provider supplied it as
/// a default or because the author declared it on the Runtime definition.
/// Explicit invocation-environment secret selection (R5) is a distinct,
/// narrower thing — a single named read, never merged into this composed,
/// non-secret map — and therefore does not appear here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EnvironmentVariableSource {
    /// Contributed by the Runtime provider's default environment.
    ///
    /// M2.1 has no provider yet (R2/R3), so in this slice a caller only
    /// reaches this variant by supplying a non-empty `provider_default` to
    /// [`EffectiveEnvironment::compose`] itself — the seam a future provider
    /// fills.
    ProviderDefault,
    /// Authored on the selected Runtime definition's `env` table.
    Authored,
    /// Named by GIWRI itself, as the companion variable that tells a payload
    /// where a file-delivered secret was placed.
    ///
    /// The *path* is not a secret — the secret is the file's content — and it
    /// cannot be authored, because §8.0 makes placement GIWRI's to decide. So
    /// it is a third non-secret source rather than a fourth adapter: a variable
    /// the payload receives, whose value the engine chose, and which is recorded
    /// as engine-supplied so nobody later mistakes it for something the author
    /// wrote.
    SecretFilePath,
    /// Named by GIWRI itself, as the companion variable that tells a payload
    /// where one of its declared scopes actually is.
    ///
    /// Authored view paths are addressed relative to the payload's initial
    /// working directory in every realization, but a payload that changes
    /// directory — real tools do — loses that anchor, and the absolute
    /// spelling differs by realization: the view path itself inside a kernel
    /// sandbox, the assembled host location under the bootstrap. So the
    /// engine tells the payload, per scope, the absolute path that scope has
    /// in the payload's own world, exactly as it already tells it where a
    /// file-delivered secret was placed.
    ScopePath,
    /// Named by GIWRI itself as a default its sandbox's own facilities
    /// supply: `HOME`, naming the home facility.
    ///
    /// It outranks a provider default — the home is always the facility,
    /// never an image's own user home, so one rule holds for every provider —
    /// and an authored entry outranks it, under the same composition rule
    /// that lets an author override anything a provider supplies.
    FacilityDefault,
}

impl EnvironmentVariableSource {
    /// Every source, in the order they are documented.
    pub const ALL: [Self; 5] = [
        Self::ProviderDefault,
        Self::Authored,
        Self::SecretFilePath,
        Self::ScopePath,
        Self::FacilityDefault,
    ];

    /// The stable keyword this source is recorded as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::ProviderDefault => "provider_default",
            Self::Authored => "authored",
            Self::SecretFilePath => "secret_file_path",
            Self::ScopePath => "scope_path",
            Self::FacilityDefault => "facility_default",
        }
    }

    /// The source a recorded keyword names, or `None` when it names none.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|source| source.keyword() == value)
    }
}

/// One effective process-environment variable: its value and where it came
/// from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveVariable {
    value: String,
    source: EnvironmentVariableSource,
}

impl EffectiveVariable {
    /// The value the payload's process environment carries for this name.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Which non-secret source supplied [`Self::value`].
    #[must_use]
    pub const fn source(&self) -> EnvironmentVariableSource {
        self.source
    }
}

/// The complete effective non-secret process environment for one Waking,
/// composed deterministically from a provider-default contribution and the
/// selected Runtime's authored `env`.
///
/// This is the value the executor produces and the value R5 extends with
/// secret delivery: nothing here places a value into a payload by itself.
/// [`Self::as_process_environment`] is what a launch path tells a
/// [`giwri_sandbox::SandboxSpec`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectiveEnvironment {
    variables: BTreeMap<String, EffectiveVariable>,
}

impl EffectiveEnvironment {
    /// Composes `provider_default` with `authored` under the frozen conflict
    /// rule stated in this module's documentation: an authored entry always
    /// wins over a provider-default entry sharing the same name.
    ///
    /// The result is deterministic and does not depend on either map's
    /// iteration order — both are `BTreeMap`s, so there is no order to depend
    /// on, and the rule itself is a per-key overwrite rather than an
    /// order-sensitive merge.
    #[must_use]
    pub fn compose(
        provider_default: &BTreeMap<String, String>,
        authored: &BTreeMap<String, String>,
    ) -> Self {
        let mut variables = BTreeMap::new();
        for (name, value) in provider_default {
            variables.insert(
                name.clone(),
                EffectiveVariable {
                    value: value.clone(),
                    source: EnvironmentVariableSource::ProviderDefault,
                },
            );
        }
        // Authored entries are applied second and therefore always win a
        // name collision, which is the whole of the conflict rule.
        for (name, value) in authored {
            variables.insert(
                name.clone(),
                EffectiveVariable {
                    value: value.clone(),
                    source: EnvironmentVariableSource::Authored,
                },
            );
        }
        Self { variables }
    }

    /// The same environment under the defaults the sandbox's own facilities
    /// supply (`giwri_sandbox::SandboxKind::facility_environment`).
    ///
    /// A facility default replaces a provider default of the same name and
    /// never an authored one: provider default, then facility default, then
    /// authored `env`, each winning over what came before it.
    #[must_use]
    pub fn under_facilities(mut self, defaults: &BTreeMap<String, String>) -> Self {
        for (name, value) in defaults {
            let authored = self
                .variables
                .get(name)
                .is_some_and(|variable| variable.source == EnvironmentVariableSource::Authored);
            if !authored {
                self.variables.insert(
                    name.clone(),
                    EffectiveVariable {
                        value: value.clone(),
                        source: EnvironmentVariableSource::FacilityDefault,
                    },
                );
            }
        }
        self
    }

    /// Whether no variable is effective at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.variables.is_empty()
    }

    /// How many variables are effective.
    #[must_use]
    pub fn len(&self) -> usize {
        self.variables.len()
    }

    /// Which source supplied `name`'s effective value, or `None` when `name`
    /// is not effective at all.
    #[must_use]
    pub fn source_of(&self, name: &str) -> Option<EnvironmentVariableSource> {
        self.variables.get(name).map(EffectiveVariable::source)
    }

    /// Every effective variable, with its retained non-secret provenance.
    ///
    /// This is the retained explanation metadata: for any variable a payload
    /// received, a caller can answer *why* it received exactly that value.
    #[must_use]
    pub const fn variables(&self) -> &BTreeMap<String, EffectiveVariable> {
        &self.variables
    }

    /// The same environment, additionally telling the payload where each
    /// file-delivered secret was placed.
    ///
    /// §8.0 makes the placement GIWRI's decision rather than the author's, so a
    /// payload cannot know the path unless it is told: this is the convention
    /// M2.1 R6 settles for telling it. The variable is
    /// [`secret_path_variable`]: `GIWRI_SECRET_FILE_<REFERENCE>`, with the
    /// requirement's canonical name upper-cased and every character that
    /// cannot appear in a variable name replaced by `_`. That naming is not
    /// injective, so two file-delivered requirements could name one variable —
    /// which the authored surface refuses (`RuntimeDefinition`'s parse), and
    /// this method therefore never has to arbitrate.
    ///
    /// The value is a path, not a credential, and it is recorded as
    /// [`EnvironmentVariableSource::SecretFilePath`] rather than merged into
    /// the secret delivery — which is the point: a payload can be told where to
    /// look through the ordinary, explainable, retained environment, while the
    /// content itself only ever exists in the file.
    #[must_use]
    pub fn telling_secret_paths<'name>(
        mut self,
        paths: impl IntoIterator<Item = (&'name str, String)>,
    ) -> Self {
        for (reference, path) in paths {
            self.variables.insert(
                secret_path_variable(reference),
                EffectiveVariable {
                    value: path,
                    source: EnvironmentVariableSource::SecretFilePath,
                },
            );
        }
        self
    }

    /// The same environment, additionally telling the payload where each of
    /// its declared scopes actually is.
    ///
    /// One variable per scope, named [`scope_path_variable`] from the authored
    /// view path, valued with the absolute path that scope has in the
    /// payload's own world: the view path itself inside a kernel sandbox, the
    /// assembled host location under the bootstrap realization. This is what
    /// makes one authored command portable across realizations, and what
    /// gives a payload that changes directory a stable anchor.
    #[must_use]
    pub fn telling_scope_paths<'path>(
        mut self,
        paths: impl IntoIterator<Item = (&'path str, String)>,
    ) -> Self {
        for (view_path, effective) in paths {
            self.variables.insert(
                scope_path_variable(view_path),
                EffectiveVariable {
                    value: effective,
                    source: EnvironmentVariableSource::ScopePath,
                },
            );
        }
        self
    }

    /// Where each effective variable came from, without any of their values.
    ///
    /// This is what a durable Waking body retains (§8.3): the explanation, not
    /// the content.
    #[must_use]
    pub fn provenance(&self) -> BTreeMap<String, EnvironmentVariableSource> {
        self.variables
            .iter()
            .map(|(name, variable)| (name.clone(), variable.source))
            .collect()
    }

    /// The bare name-to-value mapping a launch path tells the sandbox
    /// specification to construct the payload's process environment from.
    ///
    /// This carries no ambient host inheritance: it is exactly, and only,
    /// what [`Self::compose`] produced. A [`giwri_sandbox::SandboxSpec`]
    /// launch path `env_clear`s before applying it, so a payload's complete
    /// environment is this map and nothing else.
    #[must_use]
    pub fn as_process_environment(&self) -> BTreeMap<String, String> {
        self.variables
            .iter()
            .map(|(name, variable)| (name.clone(), variable.value.clone()))
            .collect()
    }
}

/// The companion variable that tells a payload where the scope declared at
/// `view_path` actually is.
///
/// The authored path is upper-cased with every character that cannot appear
/// in a variable name replaced by `_`, exactly as [`secret_path_variable`]
/// mangles a requirement's name; enclosing slashes contribute nothing, so
/// `/work/` and `/work` name one variable. A root scope, which no slash
/// survives, is named `GIWRI_SCOPE_ROOT`.
#[must_use]
pub fn scope_path_variable(view_path: &str) -> String {
    let trimmed = view_path.trim_matches('/');
    if trimmed.is_empty() {
        return String::from("GIWRI_SCOPE_ROOT");
    }
    let mut name = String::from("GIWRI_SCOPE_");
    for character in trimmed.chars() {
        if character.is_ascii_alphanumeric() {
            name.extend(character.to_uppercase());
        } else {
            name.push('_');
        }
    }
    name
}

/// A declared, engine-private read of exactly one named value from the
/// process environment GIWRI itself was invoked with.
///
/// This is the narrow explicit-selection seam a future invocation-environment
/// secret source (R5) holds as its configuration. It performs no delivery or
/// placement into a payload — it only names which one variable an explicit
/// selection is permitted to read — and it grants no ambient inheritance of
/// anything else the invoking environment happens to carry: reading it never
/// consults any name other than the one it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvocationEnvironmentSelection {
    variable: String,
}

impl InvocationEnvironmentSelection {
    /// The selection that reads exactly `variable`.
    #[must_use]
    pub fn named(variable: impl Into<String>) -> Self {
        Self {
            variable: variable.into(),
        }
    }

    /// The one variable name this selection is permitted to read.
    #[must_use]
    pub fn variable(&self) -> &str {
        &self.variable
    }

    /// Reads exactly the named variable from the invoking process's own
    /// environment, or `None` when it is unset or not valid Unicode.
    ///
    /// This is a read, not a delivery: the value it returns is not thereby
    /// placed into any payload's environment or any durable record. R5
    /// implements what happens to the value after this call.
    #[must_use]
    pub fn read(&self) -> Option<String> {
        std::env::var(&self.variable).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    /// With no conflict, both sources' variables are effective and each keeps
    /// its own recorded provenance.
    #[test]
    fn distinct_variables_from_both_sources_are_all_effective_with_their_own_provenance() {
        let effective = EffectiveEnvironment::compose(
            &map(&[("PATH", "/provider/bin")]),
            &map(&[("RUST_LOG", "debug")]),
        );

        assert_eq!(effective.len(), 2);
        assert_eq!(
            effective.source_of("PATH"),
            Some(EnvironmentVariableSource::ProviderDefault)
        );
        assert_eq!(
            effective.source_of("RUST_LOG"),
            Some(EnvironmentVariableSource::Authored)
        );
        assert_eq!(
            effective.as_process_environment(),
            map(&[("PATH", "/provider/bin"), ("RUST_LOG", "debug")])
        );
        assert_eq!(
            effective.variables()[&"PATH".to_owned()].value(),
            "/provider/bin"
        );
    }

    /// The frozen conflict rule: an authored entry always wins a name
    /// collision against a provider default.
    #[test]
    fn authored_environment_wins_over_a_conflicting_provider_default() {
        let effective = EffectiveEnvironment::compose(
            &map(&[("PATH", "/provider/bin")]),
            &map(&[("PATH", "/authored/bin")]),
        );

        assert_eq!(effective.len(), 1);
        assert_eq!(
            effective.as_process_environment(),
            map(&[("PATH", "/authored/bin")])
        );
        assert_eq!(
            effective.source_of("PATH"),
            Some(EnvironmentVariableSource::Authored),
            "provenance records who actually won, not merely who was declared"
        );
    }

    /// The rule is a per-key overwrite over two already-ordered maps, so it
    /// cannot depend on any iteration order: composing the same two maps
    /// however their entries were built produces one result.
    #[test]
    fn composition_is_order_independent() {
        let provider_default = map(&[("PATH", "/provider/bin"), ("HOME", "/provider/home")]);
        let authored = map(&[("PATH", "/authored/bin"), ("RUST_LOG", "debug")]);

        let forward = EffectiveEnvironment::compose(&provider_default, &authored);

        // A `BTreeMap` cannot itself be built "out of order" -- order is not
        // an input a caller can vary -- so the independence claim is checked
        // the way it is checkable: composing twice from the same two maps,
        // rebuilt from differently-ordered source pairs, agrees.
        let reordered_provider_default =
            map(&[("HOME", "/provider/home"), ("PATH", "/provider/bin")]);
        let reordered_authored = map(&[("RUST_LOG", "debug"), ("PATH", "/authored/bin")]);
        let backward =
            EffectiveEnvironment::compose(&reordered_provider_default, &reordered_authored);

        assert_eq!(forward, backward);
    }

    /// No sources at all is the empty environment, not an error.
    #[test]
    fn no_sources_is_the_empty_environment() {
        let effective = EffectiveEnvironment::compose(&BTreeMap::new(), &BTreeMap::new());
        assert!(effective.is_empty());
        assert_eq!(effective.len(), 0);
        assert!(effective.as_process_environment().is_empty());
        assert_eq!(effective.source_of("ANYTHING"), None);
    }

    /// A `Debug` render and equality hold, exercised because both are part of
    /// this type's public contract.
    #[test]
    fn the_effective_environment_is_debuggable_and_comparable() {
        let one = EffectiveEnvironment::compose(&BTreeMap::new(), &map(&[("A", "1")]));
        let two = EffectiveEnvironment::compose(&BTreeMap::new(), &map(&[("A", "1")]));
        assert_eq!(one, two);
        assert!(format!("{one:?}").contains('A'));
        assert!(format!("{:?}", one.variables()[&"A".to_owned()]).contains("Authored"));
    }

    /// The read seam names exactly one variable and reads exactly that one:
    /// two different selections against the real process environment produce
    /// two independent answers, neither leaking into the other.
    #[test]
    fn the_invocation_selection_reads_exactly_the_named_variable() {
        // `CARGO_PKG_NAME` is set by cargo for every test binary it runs, so
        // this is a real read of the real invoking environment rather than a
        // value this test fabricated -- reading is safe in the 2024 edition,
        // only mutating the process environment is `unsafe`, and this
        // workspace forbids `unsafe` outright.
        let present = InvocationEnvironmentSelection::named("CARGO_PKG_NAME");
        assert_eq!(present.variable(), "CARGO_PKG_NAME");
        assert!(present.read().is_some());

        let absent =
            InvocationEnvironmentSelection::named("GIWRI_R4_TEST_VARIABLE_THAT_IS_NEVER_SET");
        assert_eq!(absent.read(), None);

        assert_ne!(present, absent);
        assert!(format!("{present:?}").contains("CARGO_PKG_NAME"));
    }

    /// The recorded vocabulary, whole: every source has one keyword, every
    /// keyword names one source, and nothing else names any of them.
    #[test]
    fn every_environment_source_round_trips_its_recorded_keyword() {
        let expected = [
            (
                EnvironmentVariableSource::ProviderDefault,
                "provider_default",
            ),
            (EnvironmentVariableSource::Authored, "authored"),
            (
                EnvironmentVariableSource::SecretFilePath,
                "secret_file_path",
            ),
            (EnvironmentVariableSource::ScopePath, "scope_path"),
            (
                EnvironmentVariableSource::FacilityDefault,
                "facility_default",
            ),
        ];
        assert_eq!(expected.len(), EnvironmentVariableSource::ALL.len());
        for (index, (source, keyword)) in expected.into_iter().enumerate() {
            assert_eq!(EnvironmentVariableSource::ALL[index], source);
            assert_eq!(source.keyword(), keyword);
            assert_eq!(EnvironmentVariableSource::of_keyword(keyword), Some(source));
        }
        assert_eq!(EnvironmentVariableSource::of_keyword("ambient"), None);
    }

    /// `HOME` names the home facility by default: over a provider's own
    /// default, under an authored entry, and recorded as the facility's.
    #[test]
    fn a_facility_default_outranks_a_provider_default_and_yields_to_an_authored_entry() {
        let facility = map(&[("HOME", "/home/giwri")]);

        let defaulted = EffectiveEnvironment::compose(
            &map(&[("HOME", "/root"), ("PATH", "/provider/bin")]),
            &map(&[("RUST_LOG", "debug")]),
        )
        .under_facilities(&facility);
        assert_eq!(
            defaulted.as_process_environment(),
            map(&[
                ("HOME", "/home/giwri"),
                ("PATH", "/provider/bin"),
                ("RUST_LOG", "debug")
            ])
        );
        assert_eq!(
            defaulted.source_of("HOME"),
            Some(EnvironmentVariableSource::FacilityDefault)
        );

        let authored = EffectiveEnvironment::compose(&BTreeMap::new(), &map(&[("HOME", "/work")]))
            .under_facilities(&facility);
        assert_eq!(authored.as_process_environment(), map(&[("HOME", "/work")]));
        assert_eq!(
            authored.source_of("HOME"),
            Some(EnvironmentVariableSource::Authored)
        );

        let unsandboxed = EffectiveEnvironment::compose(&BTreeMap::new(), &BTreeMap::new())
            .under_facilities(&BTreeMap::new());
        assert!(unsandboxed.is_empty(), "no facility, no default");
    }

    /// The scope companion variable mirrors the secret-path convention: the
    /// authored view path, upper-cased, non-variable characters to `_`,
    /// enclosing slashes contributing nothing.
    #[test]
    fn a_scope_companion_variable_is_named_from_the_authored_view_path() {
        assert_eq!(scope_path_variable("/work"), "GIWRI_SCOPE_WORK");
        assert_eq!(
            scope_path_variable("/work/"),
            "GIWRI_SCOPE_WORK",
            "an enclosing slash is spelling, not identity"
        );
        assert_eq!(
            scope_path_variable("/results/report.json"),
            "GIWRI_SCOPE_RESULTS_REPORT_JSON"
        );
        assert_eq!(scope_path_variable("/"), "GIWRI_SCOPE_ROOT");
    }

    /// A told scope path is recorded as engine-supplied, exactly as a secret
    /// file path is: nobody later mistakes it for something the author wrote.
    #[test]
    fn a_told_scope_path_is_recorded_as_engine_supplied() {
        let environment = EffectiveEnvironment::compose(&BTreeMap::new(), &BTreeMap::new())
            .telling_scope_paths([("/work", String::from("/somewhere/view/work"))]);
        assert_eq!(
            environment.source_of("GIWRI_SCOPE_WORK"),
            Some(EnvironmentVariableSource::ScopePath)
        );
        assert_eq!(
            environment.as_process_environment()["GIWRI_SCOPE_WORK"],
            "/somewhere/view/work"
        );
    }

    /// §8.0 makes the placement GIWRI's decision, so a payload has to be told
    /// where the file went. The companion variable is derived from the
    /// requirement's own name, is recorded as engine-supplied rather than
    /// authored, and carries a path rather than a credential.
    #[test]
    fn a_file_delivered_secret_is_named_to_the_payload_by_a_companion_variable() {
        // The naming itself is `giwri-grammar`'s one statement of the rule
        // and is tested there; what this asserts is the delivery through it.
        let composed = EffectiveEnvironment::compose(
            &BTreeMap::from([("PATH".to_owned(), "/bin".to_owned())]),
            &BTreeMap::from([("LANG".to_owned(), "C".to_owned())]),
        )
        .telling_secret_paths([("agent-api", "/run/giwri-secrets/token".to_owned())]);

        assert_eq!(
            composed.source_of("GIWRI_SECRET_FILE_AGENT_API"),
            Some(EnvironmentVariableSource::SecretFilePath)
        );
        assert_eq!(
            composed.as_process_environment()["GIWRI_SECRET_FILE_AGENT_API"],
            "/run/giwri-secrets/token"
        );
        assert_eq!(
            composed.provenance(),
            BTreeMap::from([
                (
                    "PATH".to_owned(),
                    EnvironmentVariableSource::ProviderDefault
                ),
                ("LANG".to_owned(), EnvironmentVariableSource::Authored),
                (
                    "GIWRI_SECRET_FILE_AGENT_API".to_owned(),
                    EnvironmentVariableSource::SecretFilePath
                ),
            ]),
            "the provenance explains every variable and states none of their values"
        );
    }
}
