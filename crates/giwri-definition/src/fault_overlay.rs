//! The `[fault_overlay]` domain: deterministic fault injection layered over a
//! Ritual.
//!
//! The overlay is its own semantic domain with its own lineage: changing only
//! fault configuration must not imply the functional Ritual became a new
//! conceptual revision. The rule schema beyond this illustrative shape is
//! deliberately open, so this type stays loose — typed and located, but not
//! pretending to settle a vocabulary the semantics have not settled.
//!
//! What is settled is the cardinality: a declared Summon carries at most one
//! rule. Two rules over one target would need a precedence order to mean
//! anything, and an implied precedence order is a rule GIWRI never states.

use crate::document::{SchemaVersion, read_schema_version};
use crate::error::DefinitionErrorKind;
use crate::name::Name;
use crate::reader::{Result, ValueReader};
use crate::ritual::Ritual;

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
    /// Parses one rule against the Ritual it targets and the rules already
    /// parsed, which together decide whether this rule's target is a declared
    /// Summon and whether that Summon is still unclaimed.
    fn parse(value: &ValueReader<'_>, ritual: &Ritual, declared: &[Self]) -> Result<Self> {
        let mut reader = value.table()?;
        let target_entry = reader.required("target")?;
        let target = target_entry.name()?;
        if !ritual.summons.contains_key(&target) {
            return Err(
                target_entry.error(DefinitionErrorKind::UndeclaredFaultTarget(target.clone()))
            );
        }
        if declared.iter().any(|rule| rule.target == target) {
            return Err(
                target_entry.error(DefinitionErrorKind::DuplicateFaultTarget(target.clone()))
            );
        }
        let family = reader.required("family")?.string()?.to_owned();
        let probability_entry = reader.required("probability")?;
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
    /// The authored `fault_overlay_schema`: the version of the overlay
    /// surface this overlay is written against. The overlay has its own
    /// lineage, so it versions independently of the Ritual document surface
    /// around it.
    pub schema_version: SchemaVersion,
    /// Seed material for the overlay's deterministic derivation.
    pub root_seed: String,
    /// The named derivation the seed feeds.
    pub derivation: String,
    pub rules: Vec<FaultRule>,
}

impl FaultOverlay {
    /// Parses the overlay against the Ritual it layers over.
    ///
    /// The Ritual is the only cross-domain fact the overlay needs: a rule
    /// targets the Wakings of a declared Summon, so an unresolvable target is
    /// an orphaned rule rather than an inert one. Reading it here keeps the
    /// check at the one place that sees both a rule and the declared Summons.
    ///
    /// The overlay carries its own `fault_overlay_schema`: overlay lineage is
    /// separate from Ritual lineage, so the two surfaces version separately
    /// and under keys that name the surface each versions.
    pub(crate) fn parse(value: &ValueReader<'_>, ritual: &Ritual) -> Result<Self> {
        let mut reader = value.table()?;
        let schema_version = read_schema_version(&reader.required("fault_overlay_schema")?)?;
        let root_seed = reader.required("root_seed")?.string()?.to_owned();
        let derivation = reader.required("derivation")?.string()?.to_owned();

        let mut rules = Vec::new();
        if let Some(entry) = reader.optional("rule") {
            for rule in entry.array()? {
                let parsed = FaultRule::parse(&rule, ritual, &rules)?;
                rules.push(parsed);
            }
        }
        reader.finish()?;
        Ok(Self {
            schema_version,
            root_seed,
            derivation,
            rules,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{RitualDocument, SCHEMA_VERSION, SchemaVersionError};
    use crate::error::{DefinitionError, DefinitionErrorKind};
    use crate::name::NameError;

    fn overlay(body: &str) -> std::result::Result<FaultOverlay, DefinitionError> {
        let text = format!(
            concat!(
                "ritual_schema = \"0.0.1\"\n",
                "[ritual]\n",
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
        RitualDocument::parse(&text).map(|document| document.fault_overlay.unwrap())
    }

    const VERSIONED: &str = "fault_overlay_schema = \"0.0.1\"\n";

    const SEEDED: &str = concat!(
        "fault_overlay_schema = \"0.0.1\"\n",
        "root_seed = \"b7f2\"\n",
        "derivation = \"giwri-fault-prng-v1\"\n"
    );

    #[test]
    fn an_overlay_carries_its_version_seed_derivation_and_rules() {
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

        assert_eq!(parsed.schema_version.to_string(), SCHEMA_VERSION);
        assert_eq!(parsed.root_seed, "b7f2");
        assert_eq!(parsed.derivation, "giwri-fault-prng-v1");
        assert_eq!(parsed.rules.len(), 2);
        assert_eq!(parsed.rules[1].family, "slow-io");
        assert!((parsed.rules[1].probability - 1.0).abs() < f64::EPSILON);
    }

    /// The overlay surface versions independently of the Ritual surface, so
    /// the overlay declares its own version rather than inheriting one.
    #[test]
    fn the_overlay_declares_its_own_schema_version() {
        let missing = overlay("root_seed = \"b7f2\"\nderivation = \"d\"\n")
            .err()
            .unwrap();
        assert_eq!(missing.location(), "fault_overlay.fault_overlay_schema");
        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingKey);

        let unsupported = overlay("fault_overlay_schema = \"0.0.2\"\nroot_seed = \"b7f2\"\n")
            .err()
            .unwrap();
        assert_eq!(unsupported.location(), "fault_overlay.fault_overlay_schema");
        assert_eq!(
            unsupported.kind(),
            &DefinitionErrorKind::UnsupportedSchemaVersion("0.0.2".to_owned())
        );

        let malformed = overlay("fault_overlay_schema = \"0.1\"\nroot_seed = \"b7f2\"\n")
            .err()
            .unwrap();
        assert_eq!(
            malformed.kind(),
            &DefinitionErrorKind::MalformedSchemaVersion(SchemaVersionError::ComponentCount)
        );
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
        assert!(overlay(SEEDED).unwrap().rules.is_empty());
    }

    #[test]
    fn overlay_seeds_are_required_and_the_table_is_closed() {
        assert_eq!(
            overlay(&format!("{VERSIONED}derivation = \"d\"\n"))
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::MissingKey
        );
        assert_eq!(
            overlay(&format!("{VERSIONED}root_seed = \"s\"\n"))
                .err()
                .unwrap()
                .kind(),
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
            overlay(&format!("{VERSIONED}root_seed = 1\nderivation = \"d\"\n"))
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
            overlay(&format!("{VERSIONED}root_seed = \"s\"\nderivation = 1\n"))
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
