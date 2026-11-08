//! Closed predicates over the governing physical attempt of one activation.
//!
//! This is intentionally standalone until the 0.5.1 Ritual cutover. The
//! predicate carries typed categories, never a diagnostic string.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::route_attempt;
use giwri_domain::{
    AttemptKind, Disposition, PreLaunchReason, SecretUnavailable, SetupStage, SetupStep,
    UnavailableReason,
};

/// A route test against one governing `WakingResult.outcome`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteAttempt {
    Exited(i32),
    Signalled(i32),
    TimedOut,
    NeverLaunched(PreLaunchMatch),
}

/// Category-only matching is allowed; optional subtype members narrow it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreLaunchMatch {
    SandboxUnavailable(Option<UnavailableReason>),
    SandboxRefused,
    SandboxSetupFailed {
        stage: Option<SetupStage>,
        step: Option<SetupStep>,
    },
    SandboxSpawnFailed,
    SecretUnavailable(Option<SecretUnavailable>),
    CaptureUnenforceable,
}

impl PreLaunchMatch {
    /// Whether a recorded typed cause satisfies this authored predicate.
    #[must_use]
    pub fn matches(self, reason: PreLaunchReason) -> bool {
        match (self, reason) {
            (Self::SandboxUnavailable(expected), PreLaunchReason::SandboxUnavailable(actual)) => {
                expected.is_none_or(|expected| expected == actual)
            }
            (Self::SandboxRefused, PreLaunchReason::SandboxRefused)
            | (Self::SandboxSpawnFailed, PreLaunchReason::SandboxSpawnFailed)
            | (Self::CaptureUnenforceable, PreLaunchReason::CaptureUnenforceable) => true,
            (
                Self::SandboxSetupFailed { stage, step },
                PreLaunchReason::SandboxSetupFailed {
                    stage: actual_stage,
                    step: actual_step,
                },
            ) => {
                stage.is_none_or(|stage| stage == actual_stage)
                    && step.is_none_or(|step| step == actual_step)
            }
            (Self::SecretUnavailable(expected), PreLaunchReason::SecretUnavailable(actual)) => {
                expected.is_none_or(|expected| expected == actual)
            }
            _ => false,
        }
    }
}

impl RouteAttempt {
    /// Whether this attempt kind can coexist with the stated terminal class.
    /// An exit-zero process can still fail its output contract or capture
    /// boundary, while nonzero/signal/timeout/non-launch are physical failures.
    #[must_use]
    pub const fn permits_disposition(self, disposition: Disposition) -> bool {
        match self {
            Self::Exited(0) => matches!(
                disposition,
                Disposition::Resolved | Disposition::ContractFailed | Disposition::ExecutionFailed
            ),
            Self::Exited(_) | Self::Signalled(_) | Self::TimedOut | Self::NeverLaunched(_) => {
                matches!(disposition, Disposition::ExecutionFailed)
            }
        }
    }

    /// Parse an authored `attempt = { ... }` table.
    ///
    /// # Errors
    ///
    /// Refuses unknown kinds/categories/subtypes, inappropriate members,
    /// out-of-range numbers, and inconsistent setup stage/step pairs.
    #[expect(
        clippy::too_many_lines,
        reason = "the legacy parser keeps its complete pre-launch taxonomy together until route syntax is removed"
    )]
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        let value = ValueReader::new(location, value);
        let mut reader = value.table()?;
        let kind_entry = reader.required(route_attempt::KIND)?;
        let kind = AttemptKind::of_keyword(kind_entry.string()?).ok_or_else(|| {
            kind_entry.error(DefinitionErrorKind::InvalidRouteAttempt(
                "kind must be exited, signalled, timed_out, or never_launched".to_owned(),
            ))
        })?;
        let attempt = match kind {
            AttemptKind::Exited => Self::Exited(narrow(
                &reader.required(route_attempt::EXIT_CODE)?,
                "exit code",
            )?),
            AttemptKind::Signalled => {
                Self::Signalled(narrow(&reader.required(route_attempt::SIGNAL)?, "signal")?)
            }
            AttemptKind::TimedOut => Self::TimedOut,
            AttemptKind::Cancelled => {
                return Err(kind_entry.error(DefinitionErrorKind::InvalidRouteAttempt(
                    "cancelled is not a legacy route attempt".to_owned(),
                )));
            }
            AttemptKind::NeverLaunched => {
                let category = reader.required(route_attempt::CATEGORY)?;
                match category.string()? {
                    "sandbox_unavailable" => {
                        Self::NeverLaunched(PreLaunchMatch::SandboxUnavailable(
                            reader
                                .optional(route_attempt::REASON)
                                .map(|value| {
                                    UnavailableReason::from_keyword(value.string()?).ok_or_else(
                                        || {
                                            value.error(DefinitionErrorKind::InvalidRouteAttempt(
                                                "unknown sandbox unavailability reason".to_owned(),
                                            ))
                                        },
                                    )
                                })
                                .transpose()?,
                        ))
                    }
                    "sandbox_refused" => Self::NeverLaunched(PreLaunchMatch::SandboxRefused),
                    "sandbox_setup_failed" => {
                        let stage = reader
                            .optional(route_attempt::STAGE)
                            .map(|value| {
                                SetupStage::from_keyword(value.string()?).ok_or_else(|| {
                                    value.error(DefinitionErrorKind::InvalidRouteAttempt(
                                        "unknown sandbox setup stage".to_owned(),
                                    ))
                                })
                            })
                            .transpose()?;
                        let step = reader
                            .optional(route_attempt::STEP)
                            .map(|value| {
                                SetupStep::from_keyword(value.string()?).ok_or_else(|| {
                                    value.error(DefinitionErrorKind::InvalidRouteAttempt(
                                        "unknown sandbox setup step".to_owned(),
                                    ))
                                })
                            })
                            .transpose()?;
                        if let (Some(stage), Some(step)) = (stage, step) {
                            let dual_stage =
                                matches!(step, SetupStep::ProtocolDecode | SetupStep::DeathSignal);
                            if stage != step.stage() && !dual_stage {
                                return Err(category.error(
                                    DefinitionErrorKind::InvalidRouteAttempt(
                                        "setup stage and step disagree".to_owned(),
                                    ),
                                ));
                            }
                        }
                        Self::NeverLaunched(PreLaunchMatch::SandboxSetupFailed { stage, step })
                    }
                    "sandbox_spawn_failed" => {
                        Self::NeverLaunched(PreLaunchMatch::SandboxSpawnFailed)
                    }
                    "secret_unresolved" => Self::NeverLaunched(PreLaunchMatch::SecretUnavailable(
                        reader
                            .optional(route_attempt::REASON)
                            .map(|value| {
                                SecretUnavailable::of_keyword(value.string()?).ok_or_else(|| {
                                    value.error(DefinitionErrorKind::InvalidRouteAttempt(
                                        "unknown secret unavailability reason".to_owned(),
                                    ))
                                })
                            })
                            .transpose()?,
                    )),
                    "capture_unenforceable" => {
                        Self::NeverLaunched(PreLaunchMatch::CaptureUnenforceable)
                    }
                    _ => {
                        return Err(category.error(DefinitionErrorKind::InvalidRouteAttempt(
                            "unknown pre-launch cause category".to_owned(),
                        )));
                    }
                }
            }
        };
        reader.finish()?;
        Ok(attempt)
    }
}

fn narrow(value: &ValueReader<'_>, what: &str) -> Result<i32> {
    i32::try_from(value.integer()?).map_err(|_| {
        value.error(DefinitionErrorKind::InvalidRouteAttempt(format!(
            "{what} is outside the i32 range"
        )))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> std::result::Result<RouteAttempt, DefinitionError> {
        let table = toml::Value::Table(toml::from_str(text).unwrap());
        RouteAttempt::from_authored(&table, "ritual.summon.review.route[0].when.attempt")
    }

    #[test]
    fn parses_numeric_attempts_and_closed_prelaunch_subtypes() {
        assert_eq!(
            parse("kind = 'exited'\nexit_code = 2").unwrap(),
            RouteAttempt::Exited(2)
        );
        assert_eq!(
            parse("kind = 'signalled'\nsignal = 9").unwrap(),
            RouteAttempt::Signalled(9)
        );
        assert_eq!(parse("kind = 'timed_out'").unwrap(), RouteAttempt::TimedOut);
        let broad = PreLaunchMatch::SandboxUnavailable(None);
        assert_eq!(
            parse("kind = 'never_launched'\ncategory = 'sandbox_unavailable'").unwrap(),
            RouteAttempt::NeverLaunched(broad)
        );
        assert!(broad.matches(PreLaunchReason::SandboxUnavailable(
            UnavailableReason::ALL[0]
        )));
        assert!(!broad.matches(PreLaunchReason::SandboxRefused));
        let narrow_unavailable = parse(
            "kind = 'never_launched'\ncategory = 'sandbox_unavailable'\nreason = 'userns-denied'",
        )
        .unwrap();
        assert_eq!(
            narrow_unavailable,
            RouteAttempt::NeverLaunched(PreLaunchMatch::SandboxUnavailable(Some(
                UnavailableReason::UsernsDenied,
            )))
        );
        let narrow_unavailable =
            PreLaunchMatch::SandboxUnavailable(Some(UnavailableReason::UsernsDenied));
        assert!(
            narrow_unavailable.matches(PreLaunchReason::SandboxUnavailable(
                UnavailableReason::UsernsDenied
            ))
        );
        assert!(
            !narrow_unavailable.matches(PreLaunchReason::SandboxUnavailable(
                UnavailableReason::HelperMissing
            ))
        );
        let narrow = PreLaunchMatch::SecretUnavailable(Some(SecretUnavailable::Unconfigured));
        assert_eq!(
            parse(
                "kind = 'never_launched'\ncategory = 'secret_unresolved'\nreason = 'unconfigured'"
            )
            .unwrap(),
            RouteAttempt::NeverLaunched(narrow)
        );
        assert!(narrow.matches(PreLaunchReason::SecretUnavailable(
            SecretUnavailable::Unconfigured
        )));
        assert!(!narrow.matches(PreLaunchReason::SecretUnavailable(
            SecretUnavailable::Absent
        )));
        let setup = PreLaunchMatch::SandboxSetupFailed {
            stage: None,
            step: Some(SetupStep::PivotRoot),
        };
        assert_eq!(
            parse(
                "kind = 'never_launched'\ncategory = 'sandbox_setup_failed'\nstep = 'pivot-root'"
            )
            .unwrap(),
            RouteAttempt::NeverLaunched(setup)
        );
        assert!(setup.matches(PreLaunchReason::SandboxSetupFailed {
            stage: SetupStage::RootConstruction,
            step: SetupStep::PivotRoot,
        }));
        assert!(!setup.matches(PreLaunchReason::SandboxSetupFailed {
            stage: SetupStage::NamespaceCreation,
            step: SetupStep::Unshare,
        }));
    }

    #[test]
    fn refuses_mismatched_fields_and_unknown_subtypes() {
        for text in [
            "kind = 'other'",
            "kind = 'exited'",
            "kind = 'signalled'",
            "kind = 'exited'\nsignal = 1",
            "kind = 'exited'\ncode = 2", // obsolete authored spelling
            "kind = 'timed_out'\nexit_code = 0",
            "kind = 'exited'\nexit_code = 2147483648",
            "kind = 'never_launched'",
            "kind = 'never_launched'\ncategory = 'sandbox_refused'\nreason = 'x'",
            "kind = 'never_launched'\ncategory = 'sandbox_setup_failed'\nstage = 'namespace-creation'\nstep = 'pivot-root'",
            "kind = 'never_launched'\ncategory = 'secret_unresolved'\nreason = 'other'",
            "kind = 'never_launched'\ncategory = 'sandbox_unavailable'\nreason = 'other'",
            "kind = 'never_launched'\ncategory = 'sandbox_setup_failed'\nstage = 'other'",
            "kind = 'never_launched'\ncategory = 'sandbox_setup_failed'\nstep = 'other'",
            "kind = 'never_launched'\ncategory = 'other'",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn physical_attempts_admit_only_possible_terminal_classes() {
        use std::hint::black_box;

        let succeeds_with = [
            Disposition::Resolved,
            Disposition::ContractFailed,
            Disposition::ExecutionFailed,
        ];
        for disposition in Disposition::ALL {
            assert_eq!(
                black_box(RouteAttempt::Exited(0)).permits_disposition(black_box(disposition)),
                succeeds_with.contains(&disposition),
                "exit zero with {disposition:?}"
            );
            assert_eq!(
                black_box(RouteAttempt::Exited(2)).permits_disposition(black_box(disposition)),
                disposition == Disposition::ExecutionFailed,
                "nonzero exit with {disposition:?}"
            );
        }
        for attempt in [
            RouteAttempt::Signalled(9),
            RouteAttempt::TimedOut,
            RouteAttempt::NeverLaunched(PreLaunchMatch::CaptureUnenforceable),
        ] {
            for disposition in Disposition::ALL {
                assert_eq!(
                    black_box(attempt).permits_disposition(black_box(disposition)),
                    disposition == Disposition::ExecutionFailed,
                    "{attempt:?} with {disposition:?}"
                );
            }
        }
    }

    #[test]
    fn every_prelaunch_category_matches_only_its_recorded_cause() {
        let cases = [
            (
                "kind = 'never_launched'\ncategory = 'sandbox_refused'",
                PreLaunchReason::SandboxRefused,
            ),
            (
                "kind = 'never_launched'\ncategory = 'sandbox_spawn_failed'",
                PreLaunchReason::SandboxSpawnFailed,
            ),
            (
                "kind = 'never_launched'\ncategory = 'capture_unenforceable'",
                PreLaunchReason::CaptureUnenforceable,
            ),
            (
                "kind = 'never_launched'\ncategory = 'secret_unresolved'",
                PreLaunchReason::SecretUnavailable(SecretUnavailable::ALL[0]),
            ),
        ];
        for (authored, reason) in cases {
            assert!(matches!(
                parse(authored).unwrap(),
                RouteAttempt::NeverLaunched(predicate) if predicate.matches(reason)
            ));
        }

        let predicate = parse(
            "kind = 'never_launched'\ncategory = 'sandbox_setup_failed'\nstage = 'namespace-creation'",
        )
        .unwrap();
        assert!(matches!(predicate, RouteAttempt::NeverLaunched(_)));
        let predicate = PreLaunchMatch::SandboxSetupFailed {
            stage: Some(SetupStage::NamespaceCreation),
            step: None,
        };
        assert!(predicate.matches(PreLaunchReason::SandboxSetupFailed {
            stage: SetupStage::NamespaceCreation,
            step: SetupStep::Unshare,
        }));
    }
}
