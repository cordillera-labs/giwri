//! Surfaces authored warnings and host-classification observations.
//!
//! There are two families, and they are separate because they are answerable
//! from different places. The **authored** family is the narrowings that are
//! valid but narrow nothing — a fact about `giwri.toml` alone, available before
//! any filesystem is touched. The **host** family is what a filesystem walk
//! actually found beneath the project root, which only a walk can say.
//! Admission Capture and `giwri status` both use this converter; status
//! derives its warnings from the same `Classification` it renders.
//!
//! The warnings themselves never touch a digest or change the identity
//! reported. This module is the one place they become `MachineWarning`s for
//! `--json` and human warning lines. Capture/Awaken emit those lines on stderr;
//! `status` carries host warning entries in its report envelope without
//! repeating facts already listed in the body.

use crate::error_code::{CAPTURE_PATTERN_UNMATCHED_CODE, CAPTURE_UNMAPPED_CODE, warning_code};
use giwri_engine::{HostWarning, PatternOrigin};
use giwri_grammar::ProjectConfig;
use giwri_protocol::MachineWarning;

/// Every useless Capture narrowing of `config`, as machine warnings carrying
/// their stable code, authored location, and message.
#[must_use]
pub fn capture_warnings(config: &ProjectConfig) -> Vec<MachineWarning> {
    config
        .capture
        .useless_narrowing()
        .iter()
        .map(|warning| {
            MachineWarning::new(
                warning_code(warning.kind()),
                warning.location(),
                warning.kind().to_string(),
            )
        })
        .collect()
}

/// Every host observation the walk made, as machine warnings carrying their
/// stable code, relevant location, and message. An unmapped observation is
/// located at its project-relative node; an unmatched pattern is located at
/// its authored include/exclude position.
#[must_use]
pub fn host_warnings(warnings: &[HostWarning]) -> Vec<MachineWarning> {
    warnings
        .iter()
        .map(|warning| match warning {
            HostWarning::UnmappedRoot { path } => MachineWarning::new(
                CAPTURE_UNMAPPED_CODE,
                path,
                // Owner, 2026-12-04: say why GIWRI will not decide this
                // itself — a dot-name or `.gitignore` is not a universal
                // statement of "outside source control" — and steer toward
                // exclusion for local state, since persisting build output
                // into the CAS is usually a mistake.
                format!(
                    "'{path}' is not named by this project's [capture] grant, so it was \
                     neither captured nor inspected. GIWRI does not infer this from \
                     dot-names or .gitignore. Add it to capture.include if a Ritual reads \
                     it, or to capture.exclude if it is local state or build output that \
                     should not be persisted."
                ),
            ),
            HostWarning::UnmatchedPattern { entry } => {
                let location = match entry.origin {
                    PatternOrigin::Include(index) => format!("capture.include[{index}]"),
                    PatternOrigin::Exclude(index) => format!("capture.exclude[{index}]"),
                };
                MachineWarning::new(
                    CAPTURE_PATTERN_UNMATCHED_CODE,
                    location,
                    format!(
                        "Capture pattern '{}' matches no reachable host node",
                        entry.entry
                    ),
                )
            }
        })
        .collect()
}

/// The human-readable stderr line for one warning.
#[must_use]
pub fn warning_line(warning: &MachineWarning) -> String {
    format!("warning: {}: {}", warning.location, warning.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This module has no fixture tree at all — the helper only feeds
    /// `capture_warnings` — so an effective grant is the whole of what the
    /// empty argument needs to mean.
    const EFFECTIVE_GRANT: &str = "[capture]\ninclude = [\"src/\"]\n";

    fn config(text: &str) -> ProjectConfig {
        let text = if text.is_empty() {
            EFFECTIVE_GRANT
        } else {
            text
        };
        ProjectConfig::parse(&format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n{text}", giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        ))
        .unwrap()
    }

    #[test]
    fn an_effective_capture_reports_no_warnings() {
        assert_eq!(
            capture_warnings(&config("")),
            [] as [giwri_protocol::MachineWarning; 0]
        );
        assert_eq!(
            capture_warnings(&config(
                "[capture]\ninclude = [\"src/\"]\nexclude = [\"src/generated/\"]\n"
            )),
            [] as [giwri_protocol::MachineWarning; 0]
        );
    }

    #[test]
    fn each_useless_narrowing_becomes_a_coded_located_machine_warning() {
        let warnings = capture_warnings(&config(
            "[capture]\ninclude = [\"src/\"]\nexclude = [\"docs/api/\", \"docs/\"]\n",
        ));
        assert_eq!(
            warnings,
            vec![MachineWarning::new(
                "exclude_covered_by_exclude",
                "capture.exclude[0]",
                "exclude 'docs/api/' is already covered by exclude 'docs/' and removes nothing further",
            )]
        );
        assert_eq!(
            warning_line(&warnings[0]),
            concat!(
                "warning: capture.exclude[0]: exclude 'docs/api/' is already covered by ",
                "exclude 'docs/' and removes nothing further"
            )
        );
    }

    /// The unmapped warning asks for an explicit decision and says why GIWRI
    /// will not guess one; its code and location are the machine contract
    /// and do not move.
    #[test]
    fn an_unmapped_root_asks_for_an_explicit_decision_at_its_own_path() {
        let warnings = host_warnings(&[HostWarning::UnmappedRoot {
            path: ".cache".to_owned(),
        }]);
        assert_eq!(
            warnings,
            vec![MachineWarning::new(
                CAPTURE_UNMAPPED_CODE,
                ".cache",
                concat!(
                    "'.cache' is not named by this project's [capture] grant, so it was ",
                    "neither captured nor inspected. GIWRI does not infer this from ",
                    "dot-names or .gitignore. Add it to capture.include if a Ritual reads ",
                    "it, or to capture.exclude if it is local state or build output that ",
                    "should not be persisted."
                ),
            )]
        );
        assert_eq!(CAPTURE_UNMAPPED_CODE, "capture_unmapped");
    }

    #[test]
    fn unmatched_host_patterns_keep_their_authored_origin_and_stable_code() {
        let warnings = host_warnings(&[
            HostWarning::UnmatchedPattern {
                entry: giwri_engine::UnmatchedPattern {
                    origin: PatternOrigin::Include(2),
                    entry: "missing/".to_owned(),
                },
            },
            HostWarning::UnmatchedPattern {
                entry: giwri_engine::UnmatchedPattern {
                    origin: PatternOrigin::Exclude(1),
                    entry: "gone/".to_owned(),
                },
            },
        ]);
        assert_eq!(
            warnings,
            vec![
                MachineWarning::new(
                    CAPTURE_PATTERN_UNMATCHED_CODE,
                    "capture.include[2]",
                    "Capture pattern 'missing/' matches no reachable host node",
                ),
                MachineWarning::new(
                    CAPTURE_PATTERN_UNMATCHED_CODE,
                    "capture.exclude[1]",
                    "Capture pattern 'gone/' matches no reachable host node",
                ),
            ]
        );
    }
}
