//! The `[fault_overlay]` domain: deterministic fault injection layered over a
//! Ritual.
//!
//! The overlay is its own semantic domain with its own lineage: changing only
//! fault configuration must not imply the functional Ritual became a new
//! conceptual revision. The authored `fault_overlay` 0.0.1 shape parsed here
//! is deliberately small but closed and versioned: unknown fields require a
//! future schema-version change rather than being silently accepted.
//!
//! This surface settlement does not settle the Milestone-7 fault engine. The
//! fault-family vocabulary remains open, and concrete interventions, richer
//! policy, and fault execution semantics remain deferred. What is additionally
//! settled here is cardinality: a declared Summon carries at most one rule.
//! Two rules over one target would need a precedence order to mean anything,
//! and an implied precedence order is a rule GIWRI never states.

use crate::error::DefinitionErrorKind;
use crate::name::Name;
use crate::reader::{Result, ValueReader};
use crate::vocabulary::fault_overlay::{overlay, rule};

/// One authored fault rule.
#[derive(Debug, Clone, PartialEq)]
pub struct FaultRule {
    /// The declared Summon whose Wakings the rule targets.
    pub target: Name,
    /// The fault family. The family vocabulary is open and not validated here.
    pub family: String,
    pub probability: f64,
}

impl FaultRule {
    /// Parses one rule against the Summons it may target and the rules already
    /// parsed, which together decide whether this rule's target is a declared
    /// Summon and whether that Summon is still unclaimed.
    fn parse(
        value: &ValueReader<'_>,
        is_summon: &dyn Fn(&Name) -> bool,
        declared: &[Self],
    ) -> Result<Self> {
        let mut reader = value.table()?;
        let target_entry = reader.required(rule::TARGET)?;
        let target = target_entry.name()?;
        if !is_summon(&target) {
            return Err(
                target_entry.error(DefinitionErrorKind::UndeclaredFaultTarget(target.clone()))
            );
        }
        if declared.iter().any(|rule| rule.target == target) {
            return Err(
                target_entry.error(DefinitionErrorKind::DuplicateFaultTarget(target.clone()))
            );
        }
        let family = reader.required(rule::FAMILY)?.string()?.to_owned();
        let probability_entry = reader.required(rule::PROBABILITY)?;
        let probability = probability_entry.float()?;
        if !(0.0..=1.0).contains(&probability) {
            return Err(
                probability_entry.error(DefinitionErrorKind::ProbabilityOutOfRange(probability))
            );
        }
        reader.finish()?;
        Ok(Self {
            target,
            family,
            probability,
        })
    }
}

/// The execution-overlay domain of a Ritual root document.
#[derive(Debug, Clone, PartialEq)]
pub struct FaultOverlay {
    /// Seed material for the overlay's deterministic derivation.
    pub root_seed: String,
    /// The named derivation the seed feeds.
    pub derivation: String,
    pub rules: Vec<FaultRule>,
}

impl FaultOverlay {
    /// Parses the overlay against the Summons it may target.
    ///
    /// The declared Summons are the only cross-domain fact the overlay needs: a rule
    /// targets the Wakings of a declared Summon, so an unresolvable target is
    /// an orphaned rule rather than an inert one. Reading it here keeps the
    /// check at the one place that sees both a rule and the declared Summons.
    ///
    /// The overlay declares no version of its own. The document's single
    /// `giwri_schema` selects the overlay domain's schema version through the
    /// table in [`crate::document`], so overlay lineage stays separate from
    /// Ritual lineage without a second authored constant to keep consistent.
    pub(crate) fn parse(
        value: &ValueReader<'_>,
        is_summon: &dyn Fn(&Name) -> bool,
    ) -> Result<Self> {
        let mut reader = value.table()?;
        let root_seed = reader.required(overlay::ROOT_SEED)?.string()?.to_owned();
        let derivation = reader.required(overlay::DERIVATION)?.string()?.to_owned();

        let mut rules = Vec::new();
        if let Some(entry) = reader.optional(overlay::RULE) {
            for rule in entry.array()? {
                let parsed = FaultRule::parse(&rule, is_summon, &rules)?;
                rules.push(parsed);
            }
        }
        reader.finish()?;
        Ok(Self {
            root_seed,
            derivation,
            rules,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::ConsumerRitualDocument;
    use crate::error::{DefinitionError, DefinitionErrorKind};
    use crate::name::NameError;

    fn overlay(body: &str) -> std::result::Result<FaultOverlay, DefinitionError> {
        let text = format!(
            concat!(
                giwri_grammar::schema_line!(),
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n",
                "[ritual.summon.other]\n",
                "command = [\"true\"]\n",
                "[fault_overlay]\n",
                "{}"
            ),
            body
        );
        ConsumerRitualDocument::parse(&text).map(|document| document.fault_overlay.unwrap())
    }

    const SEEDED: &str = concat!(
        "root_seed = \"b7f2\"\n",
        "derivation = \"giwri-fault-prng-v1\"\n"
    );

    /// `[fault_overlay]` is closed and versioned: an unknown field requires a
    /// future schema version rather than being silently accepted. So the
    /// declared key set and what the parser claims must be the same set.
    #[test]
    fn an_overlay_spelling_every_declared_key_parses() {
        let spelled = [overlay::ROOT_SEED, overlay::DERIVATION, overlay::RULE];
        assert_eq!(
            spelled.as_slice(),
            overlay::KEYS,
            "the exercised overlay keys are not the declared grammar"
        );
        let rule_keys = [rule::TARGET, rule::FAMILY, rule::PROBABILITY];
        assert_eq!(
            rule_keys.as_slice(),
            rule::KEYS,
            "the exercised rule keys are not the declared grammar"
        );
        let parsed = overlay(&format!(
            "{} = \"b7f2\"\n{} = \"giwri-fault-prng-v1\"\n{} = [{{ {} = \"only\", {} = \"process-exit\", {} = 0.25 }}]\n",
            overlay::ROOT_SEED,
            overlay::DERIVATION,
            overlay::RULE,
            rule::TARGET,
            rule::FAMILY,
            rule::PROBABILITY,
        ))
        .expect("every key the grammar declares is one the parser claims");
        assert_eq!(parsed.rules.len(), 1);
        assert_eq!(parsed.rules[0].family, "process-exit");
    }

    #[test]
    fn one_undeclared_overlay_or_rule_key_is_refused() {
        let stray = DefinitionErrorKind::UnknownKey("giwri-undeclared-key".to_owned());
        let error = overlay(&format!("{SEEDED}giwri-undeclared-key = 1\n"))
            .expect_err("the overlay table is closed");
        assert_eq!(error.kind(), &stray);

        let error = overlay(&format!(
            "{SEEDED}{} = [{{ {} = \"only\", {} = \"process-exit\", {} = 0.25, giwri-undeclared-key = 1 }}]\n",
            overlay::RULE,
            rule::TARGET,
            rule::FAMILY,
            rule::PROBABILITY,
        ))
        .expect_err("a fault rule is closed");
        assert_eq!(error.kind(), &stray);
    }

    #[test]
    fn an_overlay_carries_its_seed_derivation_and_rules() {
        let parsed = overlay(&format!(
            concat!(
                "{}",
                "[[fault_overlay.rule]]\n",
                "target = \"only\"\n",
                "family = \"process-kill\"\n",
                "probability = 0.05\n",
                "[[fault_overlay.rule]]\n",
                "target = \"other\"\n",
                "family = \"slow-io\"\n",
                "probability = 1.0\n"
            ),
            SEEDED
        ))
        .unwrap();

        assert_eq!(parsed.root_seed, "b7f2");
        assert_eq!(parsed.derivation, "giwri-fault-prng-v1");
        assert_eq!(parsed.rules.len(), 2);
        assert_eq!(parsed.rules[1].family, "slow-io");
        assert!((parsed.rules[1].probability - 1.0).abs() < f64::EPSILON);
    }

    /// A Summon carries at most one fault rule: a second rule over one target
    /// would need a precedence order GIWRI refuses to imply.
    #[test]
    fn a_summon_carries_at_most_one_fault_rule() {
        let duplicated = overlay(&format!(
            "{SEEDED}[[fault_overlay.rule]]\n\
             target = \"only\"\nfamily = \"process-kill\"\nprobability = 0.05\n\
             [[fault_overlay.rule]]\n\
             target = \"only\"\nfamily = \"slow-io\"\nprobability = 0.5\n"
        ))
        .err()
        .unwrap();
        assert_eq!(duplicated.location(), "fault_overlay.rule[1].target");
        assert_eq!(
            duplicated.kind(),
            &DefinitionErrorKind::DuplicateFaultTarget(Name::new("only").unwrap())
        );
    }

    #[test]
    fn an_overlay_without_rules_is_a_declared_but_inert_overlay() {
        assert_eq!(overlay(SEEDED).unwrap().rules, [] as [crate::FaultRule; 0]);
    }

    #[test]
    fn overlay_seeds_are_required_and_the_table_is_closed() {
        assert_eq!(
            overlay("derivation = \"d\"\n").err().unwrap().kind(),
            &DefinitionErrorKind::MissingKey
        );
        assert_eq!(
            overlay("root_seed = \"s\"\n").err().unwrap().kind(),
            &DefinitionErrorKind::MissingKey
        );
        assert_eq!(
            overlay(&format!("{SEEDED}strategy = \"chaos\"\n"))
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::UnknownKey("strategy".to_owned())
        );
        assert_eq!(
            overlay("root_seed = 1\nderivation = \"d\"\n")
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            }
        );
        assert_eq!(
            overlay(&format!("{SEEDED}rule = 1\n"))
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "an array",
                found: "integer",
            }
        );
    }

    #[test]
    fn rules_are_typed_targeted_and_probabilistic() {
        fn rule(body: &str) -> DefinitionError {
            overlay(&format!("{SEEDED}[[fault_overlay.rule]]\n{body}"))
                .err()
                .unwrap()
        }

        assert_eq!(
            rule("family = \"process-kill\"\nprobability = 0.5\n").kind(),
            &DefinitionErrorKind::MissingKey
        );
        assert_eq!(
            rule("target = \"a b\"\nfamily = \"f\"\nprobability = 0.5\n").kind(),
            &DefinitionErrorKind::InvalidName(NameError::Whitespace)
        );
        assert_eq!(
            rule("target = \"only\"\nfamily = \"f\"\nprobability = 1\n").kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a float",
                found: "integer",
            }
        );

        let out_of_range = rule("target = \"only\"\nfamily = \"f\"\nprobability = 1.5\n");
        assert_eq!(
            out_of_range.kind(),
            &DefinitionErrorKind::ProbabilityOutOfRange(1.5)
        );
        assert_eq!(out_of_range.location(), "fault_overlay.rule[0].probability");
        assert_eq!(
            rule("target = \"only\"\nfamily = \"f\"\nprobability = -0.5\n").kind(),
            &DefinitionErrorKind::ProbabilityOutOfRange(-0.5)
        );
        assert_eq!(
            rule("target = \"only\"\nfamily = \"f\"\nprobability = 0.5\nsince = \"now\"\n").kind(),
            &DefinitionErrorKind::UnknownKey("since".to_owned())
        );
    }

    #[test]
    fn a_rule_targets_the_wakings_of_a_declared_summon() {
        let orphaned = overlay(&format!(
            "{SEEDED}[[fault_overlay.rule]]\n\
             target = \"no-such-summon\"\nfamily = \"process-kill\"\nprobability = 0.05\n"
        ))
        .err()
        .unwrap();
        assert_eq!(orphaned.location(), "fault_overlay.rule[0].target");
        assert_eq!(
            orphaned.kind(),
            &DefinitionErrorKind::UndeclaredFaultTarget(Name::new("no-such-summon").unwrap())
        );

        let resolved = overlay(&format!(
            "{SEEDED}[[fault_overlay.rule]]\n\
             target = \"only\"\nfamily = \"process-kill\"\nprobability = 0.05\n"
        ))
        .unwrap();
        assert_eq!(resolved.rules[0].target, Name::new("only").unwrap());
    }

    #[test]
    fn overlay_keys_are_typed_and_located() {
        let string_expected = DefinitionErrorKind::UnexpectedType {
            expected: "a string",
            found: "integer",
        };

        assert_eq!(
            overlay("root_seed = \"s\"\nderivation = 1\n")
                .err()
                .unwrap()
                .kind(),
            &string_expected
        );
        assert_eq!(
            overlay(&format!("{SEEDED}rule = [1]\n"))
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );

        for (body, expected) in [
            (
                "target = \"only\"\nprobability = 0.5\n",
                &DefinitionErrorKind::MissingKey,
            ),
            (
                "target = \"only\"\nfamily = 1\nprobability = 0.5\n",
                &string_expected,
            ),
            (
                "target = \"only\"\nfamily = \"f\"\n",
                &DefinitionErrorKind::MissingKey,
            ),
        ] {
            let kind = overlay(&format!("{SEEDED}[[fault_overlay.rule]]\n{body}"))
                .err()
                .unwrap()
                .kind()
                .clone();
            assert_eq!((body, &kind), (body, expected));
        }
    }
}
