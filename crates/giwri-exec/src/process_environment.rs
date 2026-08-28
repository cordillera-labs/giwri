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
//!   definition (`giwri-definition`'s [`RuntimeDefinition::env`]).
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
}
