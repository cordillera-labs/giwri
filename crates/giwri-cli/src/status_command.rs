//! `giwri status`: read the project root against its authored Capture grant.
//!
//! This is a report of the host and current configuration, not a Capture: it
//! has no content store, writes no durable fact, and reports the same host
//! classes that the classifying walk observed.

use crate::cli_error::GiwriError;
use crate::local_config::{LocalConfig, PolicyProvenance, resolve_unmapped_policy};
use crate::project_resolution::{capture_failure, read_anchored_project};
use giwri_engine::{
    AdmissionCaptureFailure, CaptureFailure, Classification, ExcludedRoot, ExclusionReason,
    IncludedRoot, PatternOrigin, ProjectAnchor, UnmatchedPattern, classify_project_at,
};
use giwri_grammar::vocabulary::documents::PROJECT_MANIFEST;
use giwri_grammar::{ExcludeIndex, UnmappedPolicy};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// The machine-readable Capture section of `giwri status`.
///
/// The outer status command is intentionally ready to gain later sections by
/// adding fields; this first payload reports Capture classification only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusPayload {
    pub included: Vec<IncludedStatusRoot>,
    pub excluded: Vec<ExcludedStatusRoot>,
    pub unmapped: Vec<String>,
    pub unmatched: Vec<UnmatchedStatusPattern>,
    pub policy: PolicyStatus,
    pub empty_grant: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncludedStatusRoot {
    pub path: String,
    pub reserved: bool,
    pub excluded: Vec<ExcludedStatusRoot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExcludedStatusRoot {
    pub path: String,
    pub by: ExclusionStatus,
}

/// The winning authored exclusion, retaining its table and position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "index", rename_all = "snake_case")]
pub enum ExclusionStatus {
    Grant(usize),
    Selection(usize),
    EmptyGrant,
    GrantUnmapped,
    SelectionUnmapped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnmatchedStatusPattern {
    pub origin: String,
    pub index: usize,
    pub entry: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyStatus {
    pub effective: String,
    pub project: String,
    pub project_source: String,
    pub local: String,
    pub local_source: Option<String>,
}

/// Classifies and renders a root already resolved and held by the caller.
///
/// `local` is read by the command dispatcher; this function reads the project
/// manifest through `anchored` exactly once and resolves both policy scopes by
/// the shared resolver in `local_config`.
///
/// # Errors
///
/// Returns the located manifest/configuration refusal or the ordinary
/// `capture_observation_failed` refusal when the host cannot be classified
/// truthfully.
pub(crate) fn run_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    local: &LocalConfig,
) -> Result<(String, bool), GiwriError> {
    let config = read_anchored_project(anchored)?;
    let (effective, provenance) = resolve_unmapped_policy(&config, local);
    let classification = classify_project_at(anchored, &config).map_err(|error| {
        capture_failure(
            anchored.path(),
            AdmissionCaptureFailure::Capture(CaptureFailure::Observation(error)),
            &provenance,
        )
    })?;
    let empty_grant = config.capture.include.is_empty();
    let payload = status_payload(&classification, &provenance, effective, empty_grant);
    let sound = effective != UnmappedPolicy::Refuse || classification.unmapped.is_empty();
    let rendered = crate::execute::render_success(
        json,
        crate::capture_warning_report::host_warnings(&classification.host_warnings()),
        payload.clone(),
        render_summary,
    );
    Ok((rendered, sound))
}

fn status_payload(
    classification: &Classification,
    provenance: &PolicyProvenance,
    effective: UnmappedPolicy,
    empty_grant: bool,
) -> StatusPayload {
    StatusPayload {
        included: classification
            .included
            .iter()
            .map(included_status)
            .collect(),
        excluded: classification
            .excluded
            .iter()
            .map(excluded_status)
            .collect(),
        unmapped: classification.unmapped.clone(),
        unmatched: classification
            .unmatched
            .iter()
            .map(unmatched_status)
            .collect(),
        policy: PolicyStatus {
            effective: policy_name(effective).to_owned(),
            project: policy_name(provenance.project).to_owned(),
            project_source: PROJECT_MANIFEST.to_owned(),
            local: policy_name(provenance.local).to_owned(),
            local_source: provenance
                .source
                .as_ref()
                .map(|path| path.display().to_string()),
        },
        empty_grant,
    }
}

fn included_status(root: &IncludedRoot) -> IncludedStatusRoot {
    IncludedStatusRoot {
        path: root.path.clone(),
        reserved: root.reserved,
        excluded: root.excluded.iter().map(excluded_status).collect(),
    }
}

fn excluded_status(root: &ExcludedRoot) -> ExcludedStatusRoot {
    ExcludedStatusRoot {
        path: root.path.clone(),
        by: match root.by {
            ExclusionReason::Grant(ExcludeIndex::Authored(index)) => ExclusionStatus::Grant(index),
            ExclusionReason::Grant(ExcludeIndex::EmptyGrant)
            | ExclusionReason::Selection(ExcludeIndex::EmptyGrant) => ExclusionStatus::EmptyGrant,
            ExclusionReason::Selection(ExcludeIndex::Authored(index)) => {
                ExclusionStatus::Selection(index)
            }
            ExclusionReason::GrantUnmapped => ExclusionStatus::GrantUnmapped,
            ExclusionReason::SelectionUnmapped => ExclusionStatus::SelectionUnmapped,
        },
    }
}

fn unmatched_status(entry: &UnmatchedPattern) -> UnmatchedStatusPattern {
    let (origin, index) = match entry.origin {
        PatternOrigin::Include(index) => ("include", index),
        PatternOrigin::Exclude(index) => ("exclude", index),
    };
    UnmatchedStatusPattern {
        origin: origin.to_owned(),
        index,
        entry: entry.entry.clone(),
    }
}

fn policy_name(policy: UnmappedPolicy) -> &'static str {
    match policy {
        UnmappedPolicy::Warn => "warn",
        UnmappedPolicy::Refuse => "refuse",
    }
}

fn render_summary(payload: &StatusPayload) -> String {
    let mut report = String::from("Capture classification\n");
    if payload.empty_grant {
        writeln!(
            report,
            "This project captures only the fixed {PROJECT_MANIFEST} manifest; nothing else can be unmapped against an empty grant."
        )
        .expect("a String accepts every write");
    }
    report.push_str("Included:\n");
    for root in &payload.included {
        let reserved = if root.reserved { " (reserved)" } else { "" };
        writeln!(report, "  {}{reserved}", root.path).expect("a String accepts every write");
        for excluded in &root.excluded {
            writeln!(
                report,
                "    excluded: {} ({})",
                excluded.path,
                exclusion_summary(excluded)
            )
            .expect("a String accepts every write");
        }
    }
    report.push_str("Excluded:\n");
    for root in &payload.excluded {
        writeln!(report, "  {} ({})", root.path, exclusion_summary(root))
            .expect("a String accepts every write");
    }
    report.push_str("Unmapped:\n");
    for path in &payload.unmapped {
        writeln!(report, "  {path}").expect("a String accepts every write");
    }
    report.push_str("Unmatched grant entries:\n");
    for entry in &payload.unmatched {
        writeln!(
            report,
            "  capture.{}[{}]: {}",
            entry.origin, entry.index, entry.entry
        )
        .expect("a String accepts every write");
    }
    writeln!(
        report,
        "Unmapped policy: effective {}; project {} from {}; machine/user {} from {}",
        payload.policy.effective,
        payload.policy.project,
        payload.policy.project_source,
        payload.policy.local,
        payload
            .policy
            .local_source
            .as_deref()
            .unwrap_or("absent machine-local configuration"),
    )
    .expect("a String accepts every write");
    report
}

fn exclusion_summary(root: &ExcludedStatusRoot) -> String {
    match root.by {
        ExclusionStatus::Grant(index) => format!("capture.exclude[{index}]"),
        ExclusionStatus::Selection(index) => format!("selection.exclude[{index}]"),
        ExclusionStatus::EmptyGrant => "empty grant".to_owned(),
        ExclusionStatus::GrantUnmapped => "unmapped grant".to_owned(),
        ExclusionStatus::SelectionUnmapped => "unmapped selection".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_config::{LocalConfig, LocalConfigSearch};
    use crate::project_resolution::resolve_anchored_project;
    use std::fs;
    use tempfile::TempDir;

    const STATUS_GRANT: &str = concat!(
        giwri_grammar::schema_line!(),
        "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"report\"\n",
        "[capture]\n",
        "include = [\"src/\", \"missing/\"]\n",
        "exclude = [\"src/cache/\", \"build/cache/\", \"target/\", \"gone/\"]\n",
    );

    fn anchored_with_config(text: &str) -> (TempDir, giwri_engine::ProjectAnchor) {
        let root = TempDir::new().expect("a temporary project root");
        fs::write(root.path().join("giwri.toml"), text).expect("the manifest is written");
        let anchor = resolve_anchored_project(Some(root.path())).expect("the root is anchored");
        (root, anchor)
    }

    fn default_local() -> LocalConfig {
        LocalConfig::read(&LocalConfigSearch::new(None, None, None))
            .expect("an absent machine-local file is the default")
    }

    fn mkdir(root: &TempDir, path: &str) {
        fs::create_dir_all(root.path().join(path)).expect("the fixture directory is created");
    }

    #[test]
    fn json_report_carries_the_classes_provenance_and_derived_warnings() {
        let (root, anchor) = anchored_with_config(STATUS_GRANT);
        mkdir(&root, "src/cache");
        mkdir(&root, "build/cache");
        fs::write(root.path().join("src/main.rs"), "fn main() {}")
            .expect("the included file is written");
        fs::write(root.path().join("src/cache/old"), "old")
            .expect("the nested excluded file is written");

        let (rendered, sound) = super::run_anchored(true, &anchor, &default_local())
            .expect("status classifies the project");
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        let payload = &value["payload"];

        assert!(sound, "warn is not a failing policy");
        let included = payload["included"].as_array().unwrap();
        let reserved_manifest = included
            .iter()
            .find(|root| root["path"] == "giwri.toml")
            .expect("the manifest is listed as included");
        assert_eq!(reserved_manifest["reserved"], true);
        let src = included
            .iter()
            .find(|root| root["path"] == "src")
            .expect("the authored include is listed");
        assert_eq!(src["excluded"][0]["path"], "src/cache");
        assert_eq!(src["excluded"][0]["by"]["kind"], "grant");
        assert_eq!(src["excluded"][0]["by"]["index"], 0);
        assert!(
            payload["excluded"]
                .as_array()
                .unwrap()
                .iter()
                .any(|excluded| excluded["path"] == "build/cache")
        );
        assert_eq!(payload["unmapped"], serde_json::json!(["build"]));
        assert_eq!(payload["unmatched"].as_array().unwrap().len(), 3);
        assert_eq!(payload["policy"]["effective"], "warn");
        assert_eq!(payload["policy"]["project_source"], "giwri.toml");
        assert_eq!(payload["policy"]["local_source"], serde_json::Value::Null);

        let warnings = value["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 4);
        assert_eq!(warnings[0]["code"], "capture_unmapped");
        assert_eq!(warnings[0]["location"], "build");
        assert!(
            warnings[1..]
                .iter()
                .all(|warning| warning["code"] == "capture_pattern_unmatched")
        );
        for (warning, pattern) in warnings[1..]
            .iter()
            .zip(payload["unmatched"].as_array().unwrap())
        {
            let location = format!(
                "capture.{}[{}]",
                pattern["origin"].as_str().unwrap(),
                pattern["index"].as_u64().unwrap()
            );
            assert_eq!(warning["location"], location);
        }
        assert!(
            !root.path().join(".giwri").exists(),
            "status creates no substrate"
        );
    }

    #[test]
    fn human_empty_grant_names_its_reserved_only_meaning() {
        let text = concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"empty\"\n",
            "[capture]\ninclude = []\nunmapped = \"refuse\"\n",
        );
        let (root, anchor) = anchored_with_config(text);
        mkdir(&root, "stray");

        let (rendered, sound) = super::run_anchored(false, &anchor, &default_local())
            .expect("an empty grant is a complete classification");
        assert!(
            sound,
            "an empty grant maps every non-reserved path to excluded"
        );
        assert!(
            rendered.contains("captures only the fixed giwri.toml manifest"),
            "{rendered}"
        );
        assert!(
            rendered.contains("nothing else can be unmapped against an empty grant"),
            "{rendered}"
        );
        assert!(rendered.contains("giwri.toml (reserved)"), "{rendered}");
        assert!(rendered.contains("Excluded:\n  stray"), "{rendered}");
        assert!(
            rendered.contains("Unmapped:\nUnmatched grant entries:"),
            "{rendered}"
        );
    }

    #[test]
    fn local_refuse_provenance_makes_an_unmapped_report_unsound() {
        let text = concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"refusal\"\n",
            "[capture]\ninclude = [\"known/\"]\n",
        );
        let (root, anchor) = anchored_with_config(text);
        mkdir(&root, "known");
        mkdir(&root, "stray");
        let local_root = TempDir::new().expect("a separate machine-local config directory");
        let local_path = local_root.path().join("operator-config.toml");
        fs::write(
            &local_path,
            "giwri_local_schema = \"0.1.0\"\n[capture]\nunmapped = \"refuse\"\n",
        )
        .expect("the local policy is written");
        let local = LocalConfig::read(&LocalConfigSearch::new(
            Some(local_path.clone()),
            None,
            None,
        ))
        .expect("the local policy parses");

        let (rendered, sound) = super::run_anchored(true, &anchor, &local)
            .expect("an unsound classification is still a successful report");
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert!(!sound);
        assert_eq!(value["payload"]["policy"]["effective"], "refuse");
        assert_eq!(
            value["payload"]["policy"]["local_source"],
            local_path.display().to_string()
        );
        assert_eq!(value["payload"]["unmapped"], serde_json::json!(["stray"]));
        assert_eq!(value["warnings"][0]["code"], "capture_unmapped");
    }

    #[test]
    fn exclusion_sources_keep_their_table_and_index_in_machine_and_human_forms() {
        let cases = [
            (
                ExclusionReason::Grant(ExcludeIndex::Authored(4)),
                ExclusionStatus::Grant(4),
                "capture.exclude[4]",
            ),
            (
                ExclusionReason::Grant(ExcludeIndex::EmptyGrant),
                ExclusionStatus::EmptyGrant,
                "empty grant",
            ),
            (
                ExclusionReason::Selection(ExcludeIndex::Authored(2)),
                ExclusionStatus::Selection(2),
                "selection.exclude[2]",
            ),
            (
                ExclusionReason::Selection(ExcludeIndex::EmptyGrant),
                ExclusionStatus::EmptyGrant,
                "empty grant",
            ),
            (
                ExclusionReason::GrantUnmapped,
                ExclusionStatus::GrantUnmapped,
                "unmapped grant",
            ),
            (
                ExclusionReason::SelectionUnmapped,
                ExclusionStatus::SelectionUnmapped,
                "unmapped selection",
            ),
        ];
        for (reason, expected, human) in cases {
            let root = ExcludedRoot {
                path: "node".to_owned(),
                by: reason,
            };
            let rendered = excluded_status(&root);
            assert_eq!(rendered.by, expected);
            assert_eq!(exclusion_summary(&rendered), human);
        }
    }

    #[test]
    fn human_renderer_emits_each_populated_section_and_scope_source() {
        let payload = StatusPayload {
            included: vec![IncludedStatusRoot {
                path: "src".to_owned(),
                reserved: false,
                excluded: vec![ExcludedStatusRoot {
                    path: "src/private".to_owned(),
                    by: ExclusionStatus::Grant(0),
                }],
            }],
            excluded: vec![ExcludedStatusRoot {
                path: "build/cache".to_owned(),
                by: ExclusionStatus::Grant(1),
            }],
            unmapped: vec!["build".to_owned()],
            unmatched: vec![
                UnmatchedStatusPattern {
                    origin: "include".to_owned(),
                    index: 2,
                    entry: "missing/".to_owned(),
                },
                UnmatchedStatusPattern {
                    origin: "exclude".to_owned(),
                    index: 3,
                    entry: "gone/".to_owned(),
                },
            ],
            policy: PolicyStatus {
                effective: "refuse".to_owned(),
                project: "warn".to_owned(),
                project_source: "giwri.toml".to_owned(),
                local: "refuse".to_owned(),
                local_source: Some("/machine/config.toml".to_owned()),
            },
            empty_grant: false,
        };

        let rendered = render_summary(&payload);
        assert!(rendered.contains("  src\n    excluded: src/private (capture.exclude[0])"));
        assert!(rendered.contains("Excluded:\n  build/cache (capture.exclude[1])"));
        assert!(rendered.contains("Unmapped:\n  build"));
        assert!(rendered.contains("capture.include[2]: missing/"));
        assert!(rendered.contains("capture.exclude[3]: gone/"));
        assert!(rendered.contains("effective refuse; project warn from giwri.toml"));
        assert!(rendered.contains("machine/user refuse from /machine/config.toml"));
    }
}
