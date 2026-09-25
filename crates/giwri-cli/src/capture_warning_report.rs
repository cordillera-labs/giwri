//! Surfaces what a Capture has to say beyond the identity it produced.
//!
//! There are two families, and they are separate because they are answerable
//! from different places. The **authored** family is the narrowings that are
//! valid but narrow nothing — a fact about `giwri.toml` alone, available before
//! any filesystem is touched. The **host** family is what the walk actually
//! found beneath the project root, which only a walk can say.
//!
//! Neither ever fails a command or touches a digest: both leave the exit code
//! at success and the reported identities untouched. This module is the one
//! place either becomes the two shapes the binary reports — a `warning:` line
//! on stderr, and a [`MachineWarning`] in the `--json` envelope's `warnings`
//! array — and it is one module rather than two so that Capture's warnings have
//! one home rather than a second one to drift against.

use crate::error_code::{CAPTURE_UNMAPPED_CODE, warning_code};
use giwri_engine::HostWarning;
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

/// Every observation a Capture's own walk made of the host, as machine
/// warnings carrying their stable code, the project-relative node, and the
/// message.
///
/// The `location` is a project-relative node rather than an authored location,
/// because that is what the observation is *about*: the operator's next action
/// is to name that node in `capture.include` or `capture.exclude`.
#[must_use]
pub fn host_warnings(warnings: &[HostWarning]) -> Vec<MachineWarning> {
    warnings
        .iter()
        .map(|warning| match warning {
            HostWarning::UnmappedRoot { path } => MachineWarning::new(
                CAPTURE_UNMAPPED_CODE,
                path,
                format!(
                    "'{path}' is neither included nor excluded by this project's Capture grant,                      so it was not captured and nothing beneath it was read; name it in                      capture.include or capture.exclude to say which it is"
                ),
            ),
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
            "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n{text}"
        ))
        .unwrap()
    }

    #[test]
    fn an_effective_capture_reports_no_warnings() {
        assert!(capture_warnings(&config("")).is_empty());
        assert!(
            capture_warnings(&config(
                "[capture]\ninclude = [\"src/\"]\nexclude = [\"src/generated/\"]\n"
            ))
            .is_empty()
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
}
