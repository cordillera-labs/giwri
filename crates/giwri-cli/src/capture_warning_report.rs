//! Surfaces the Capture narrowings that are valid but narrow nothing.
//!
//! A useless narrowing never fails a command and never touches a digest: it
//! leaves the exit code at success and the reported identities untouched, and
//! only says loudly that an authored exclude entry has no effect. This module
//! is the one place that turns [`giwri_grammar::CaptureWarning`] into the
//! two shapes the binary reports: a `warning:` line on stderr, and a
//! [`MachineWarning`] in the `--json` envelope's `warnings` array.

use crate::error_code::warning_code;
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
