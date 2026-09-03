//! The worked example of `docs/authored-surface-schema.md`, verbatim.
//!
//! One document, authored once, exercised everywhere: parsing, identity,
//! graph validation, elaboration, planning, and every CLI command are all
//! tested against the same real Ritual rather than against a family of ad hoc
//! fragments that could each drift from the documented surface on their own.
//! The fidelity test below is what makes that claim checkable: the constant is
//! the documented block byte for byte, and an edit to either that is not made
//! to both fails here.

/// The worked example of the `docs/authored-surface-schema.md` "Worked
/// example" section, byte for byte.
pub const WORKED_EXAMPLE: &str = r#"giwri_schema = "0.3.0"

[ritual]
name = "ci-pipeline"
entries = ["fetch-sources"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.runtime.networked]
capabilities = ["network"]

[ritual.summon.fetch-sources]
command = ["scripts/fetch-sources.sh"]
runtime = "networked"
timeout = "5m"
binding = [
  { kind = "read",   path = "/config/sources.lock" },
  { kind = "create", path = "/workspace/" },
]
input = [
  { from = "project.capture", target = "/config/", access = "read" },
]
slots.sources = { path = "/workspace/", kind = "tree" }

[ritual.summon.build]
command = ["make", "build"]
reuse   = "exact"
input = [
  { from = "fetch-sources.sources", target = "/workspace/", access = "read" },
]
binding = [
  { kind = "edit",    path = "/workspace/generated/" },
  { kind = "create",  path = "/dist/" },
  { kind = "scratch", path = "/scratch/" },
]
slots.artifacts = { path = "/dist/", kind = "tree" }

[ritual.summon.unit-tests]
command = ["make", "test"]
input = [
  { from = "build.artifacts", target = "/dist/", access = "read" },
]
binding = [
  { kind = "create", path = "/results/report.json" },
  { kind = "create", path = "/test-workspace/" },
]
slots.test-report = { path = "/results/report.json", kind = "file" }
slots.workspace   = { path = "/test-workspace/", kind = "tree" }
policy.resolved         = ["report", "audit-log"]
policy.contract_failed  = ["diagnose", "audit-log"]
policy.execution_failed = ["audit-log"]
policy.abandoned        = ["audit-log"]
policy.skipped          = ["audit-log"]

[ritual.summon.lint]
command = ["make", "lint"]
input = [
  { from = "build.artifacts", target = "/dist/", access = "read" },
]
binding = [
  { kind = "create", path = "/results/lint.json" },
]
slots.lint-report = { path = "/results/lint.json", kind = "file" }

[ritual.summon.diagnose]
command = ["scripts/diagnose.sh"]
input = [
  { evidence-from = "unit-tests.workspace", target = "/evidence/workspace/", access = "read" },
]
binding = [
  { kind = "create", path = "/diagnosis.json" },
]
slots.diagnosis = { path = "/diagnosis.json", kind = "file" }

[ritual.summon.audit-log]
command = ["scripts/send-audit.sh"]
runtime = "networked"

[ritual.summon.list-scenarios]
command = ["scripts/list-scenarios.sh"]
input = [
  { from = "fetch-sources.sources", target = "/workspace/", access = "read" },
]
binding = [
  { kind = "create", path = "/manifest.json" },
]
slots.scenarios = { path = "/manifest.json", kind = "collection" }

[ritual.summon.run-scenario]
command = ["scripts/run-scenario.sh", "/scenario.json"]
binding = [
  { kind = "create", path = "/result.json" },
]
slots.result = { path = "/result.json", kind = "file" }

[ritual.expansion.scenario-runs]
template   = "run-scenario"
collection = "list-scenarios.scenarios"
key        = "scenario_id"
item       = { target = "/scenario.json", access = "read" }

[ritual.gather.scenario-results]
expansion   = "scenario-runs"
member-slot = "result"
slots.population = { kind = "collection" }

[ritual.summon.report]
command = ["scripts/report.sh"]
input = [
  { from = "unit-tests.test-report",      target = "/inputs/tests.json", access = "read" },
  { from = "lint.lint-report",            target = "/inputs/lint.json",  access = "read" },
  { from = "scenario-results.population", target = "/inputs/scenarios/", access = "read" },
]
binding = [
  { kind = "create", path = "/report.html" },
]
slots.report = { path = "/report.html", kind = "file" }

[ritual.summon.observe-external]
capture = { source = "external-results/", exclude = ["external-results/scratch"] }
slots.observations = { kind = "tree" }
after = ["report"]

[ritual.summon.vigil]
command = ["scripts/verify-report.sh"]
input = [
  { from = "report.report",             target = "/inputs/report.html", access = "read" },
  { from = "observe-external.observations", target = "/inputs/external/", access = "read" },
]

[ritual.summon.publish-report]
publish = { from = "report.report", destination = "published/report.html" }
after = ["vigil"]

[fault_overlay]
root_seed  = "b7f2a6e1c9d84f3aa210e5c7b8914d02"
derivation = "giwri-fault-prng-v1"

[[fault_overlay.rule]]
target      = "unit-tests"
family      = "process-kill"
probability = 0.05

[metadata]
study     = "ci-pipeline-reliability"
condition = "baseline"
tags      = ["ci", "demo"]
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// The one place the fixture and the documented surface are compared: the
    /// constant must appear in the surface document byte for byte, so neither
    /// can be edited alone.
    #[test]
    fn the_constant_is_the_documented_block_byte_for_byte() {
        const SURFACE: &str = include_str!("../../../docs/authored-surface-schema.md");
        assert!(
            SURFACE.contains(WORKED_EXAMPLE),
            "the worked example no longer matches docs/authored-surface-schema.md"
        );
    }
}
