//! Closed structured reasons for an authorized attempt that never launched.
//!
//! Human-readable diagnostics are separate. Route decisions must never parse
//! a sandbox or secret failure's prose to infer its cause.

use crate::{
    CanonicalJson, DetailCode, SecretUnavailable, SetupStage, SetupStep, UnavailableReason,
};

/// The exact, inspectable cause and typed subtype of a pre-launch refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PreLaunchReason {
    SandboxUnavailable(UnavailableReason),
    SandboxRefused,
    SandboxSetupFailed { stage: SetupStage, step: SetupStep },
    SandboxSpawnFailed,
    SecretUnavailable(SecretUnavailable),
    CaptureUnenforceable,
}

impl PreLaunchReason {
    #[must_use]
    pub const fn detail_code(self) -> DetailCode {
        match self {
            Self::SandboxUnavailable(_)
            | Self::SandboxRefused
            | Self::SandboxSetupFailed { .. }
            | Self::SandboxSpawnFailed => DetailCode::SpawnFailed,
            Self::SecretUnavailable(_) => DetailCode::SecretUnresolved,
            Self::CaptureUnenforceable => DetailCode::CaptureUnenforceable,
        }
    }

    #[must_use]
    pub const fn category(self) -> &'static str {
        match self {
            Self::SandboxUnavailable(_) => "sandbox_unavailable",
            Self::SandboxRefused => "sandbox_refused",
            Self::SandboxSetupFailed { .. } => "sandbox_setup_failed",
            Self::SandboxSpawnFailed => "sandbox_spawn_failed",
            Self::SecretUnavailable(_) => "secret_unresolved",
            Self::CaptureUnenforceable => "capture_unenforceable",
        }
    }

    #[must_use]
    pub fn to_canonical_value(self) -> CanonicalJson {
        let mut members = vec![(
            "category".to_owned(),
            CanonicalJson::string(self.category()),
        )];
        match self {
            Self::SandboxUnavailable(reason) => {
                members.push(("reason".to_owned(), CanonicalJson::string(reason.keyword())));
            }
            Self::SandboxSetupFailed { stage, step } => {
                members.push(("stage".to_owned(), CanonicalJson::string(stage.keyword())));
                members.push(("step".to_owned(), CanonicalJson::string(step.keyword())));
            }
            Self::SecretUnavailable(reason) => {
                members.push(("reason".to_owned(), CanonicalJson::string(reason.keyword())));
            }
            Self::SandboxRefused | Self::SandboxSpawnFailed | Self::CaptureUnenforceable => {}
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    /// Decode a closed reason object without accepting unknown or mismatched
    /// members. This is used both by durable-record validation and predicates.
    #[must_use]
    pub fn from_canonical(value: &CanonicalJson) -> Option<Self> {
        let members = value.members()?;
        let field = |name| {
            members
                .iter()
                .find(|(key, _)| key == name)
                .and_then(|(_, value)| value.text())
        };
        let category = field("category")?;
        let reason = match category {
            "sandbox_unavailable" if members.len() == 2 => {
                Self::SandboxUnavailable(UnavailableReason::from_keyword(field("reason")?)?)
            }
            "sandbox_refused" if members.len() == 1 => Self::SandboxRefused,
            "sandbox_setup_failed" if members.len() == 3 => {
                let stage = SetupStage::from_keyword(field("stage")?)?;
                let step = SetupStep::from_keyword(field("step")?)?;
                let dual_stage = matches!(step, SetupStep::ProtocolDecode | SetupStep::DeathSignal);
                if stage != step.stage() && !dual_stage {
                    return None;
                }
                Self::SandboxSetupFailed { stage, step }
            }
            "sandbox_spawn_failed" if members.len() == 1 => Self::SandboxSpawnFailed,
            "secret_unresolved" if members.len() == 2 => {
                Self::SecretUnavailable(SecretUnavailable::of_keyword(field("reason")?)?)
            }
            "capture_unenforceable" if members.len() == 1 => Self::CaptureUnenforceable,
            _ => return None,
        };
        Some(reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_typed_reason_round_trips_without_diagnostic_text() {
        let mut reasons = vec![
            PreLaunchReason::SandboxRefused,
            PreLaunchReason::SandboxSpawnFailed,
            PreLaunchReason::CaptureUnenforceable,
        ];
        reasons.extend(
            UnavailableReason::ALL
                .into_iter()
                .map(PreLaunchReason::SandboxUnavailable),
        );
        reasons.extend(
            SecretUnavailable::ALL
                .into_iter()
                .map(PreLaunchReason::SecretUnavailable),
        );
        reasons.extend(SetupStep::ALL.into_iter().map(|step| {
            PreLaunchReason::SandboxSetupFailed {
                stage: step.stage(),
                step,
            }
        }));
        for reason in reasons {
            let encoded = reason.to_canonical_value();
            assert_eq!(PreLaunchReason::from_canonical(&encoded), Some(reason));
            let expected_detail = match reason {
                PreLaunchReason::SecretUnavailable(_) => DetailCode::SecretUnresolved,
                PreLaunchReason::CaptureUnenforceable => DetailCode::CaptureUnenforceable,
                PreLaunchReason::SandboxUnavailable(_)
                | PreLaunchReason::SandboxRefused
                | PreLaunchReason::SandboxSetupFailed { .. }
                | PreLaunchReason::SandboxSpawnFailed => DetailCode::SpawnFailed,
            };
            assert_eq!(reason.detail_code(), expected_detail);
        }
    }

    #[test]
    fn missing_extra_and_mismatched_subtypes_refuse() {
        for text in [
            r#"{"category":"sandbox_unavailable"}"#,
            r#"{"category":"sandbox_refused","reason":"helper-missing"}"#,
            r#"{"category":"sandbox_setup_failed","stage":"namespace-creation","step":"pivot-root"}"#,
            r#"{"category":"secret_unresolved","reason":"helper-missing"}"#,
            r#"{"category":"sandbox_unavailable","reason":"unknown"}"#,
        ] {
            let value = CanonicalJson::parse(text.as_bytes()).unwrap();
            assert_eq!(PreLaunchReason::from_canonical(&value), None, "{text}");
        }
    }

    #[test]
    fn closed_reason_decoder_refuses_unknown_categories_members_and_stage_pairs() {
        for text in [
            r#"{"category":"unknown"}"#,
            r#"{"category":"sandbox_refused","extra":true}"#,
            r#"{"category":"sandbox_spawn_failed","reason":"spawn"}"#,
            r#"{"category":"sandbox_setup_failed","stage":"runtime-setup","step":"pivot-root"}"#,
            r#"{"category":"secret_unresolved","reason":"unknown"}"#,
        ] {
            let value = CanonicalJson::parse(text.as_bytes()).unwrap();
            assert_eq!(PreLaunchReason::from_canonical(&value), None, "{text}");
        }

        for (stage, step) in [
            ("namespace-creation", "protocol-decode"),
            ("root-construction", "death-signal"),
        ] {
            let value = CanonicalJson::parse(
                format!(
                    r#"{{"category":"sandbox_setup_failed","stage":"{stage}","step":"{step}"}}"#
                )
                .as_bytes(),
            )
            .unwrap();
            assert!(matches!(
                PreLaunchReason::from_canonical(&value),
                Some(PreLaunchReason::SandboxSetupFailed { .. })
            ));
        }
    }
}
