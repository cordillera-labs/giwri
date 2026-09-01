from pathlib import Path
import re
import subprocess


def replace_once(text: str, old: str, new: str) -> str:
    if old not in text:
        raise RuntimeError(f"missing replacement anchor: {old[:80]!r}")
    return text.replace(old, new, 1)


p = Path("crates/giwri-definition/src/ritual.rs")
text = p.read_text()
anchor = "    #[test]\n    fn ordering_only_predecessors_are_declared_by_the_consumer() {\n"
tests = r'''    #[test]
    fn boundary_summons_are_exactly_one_of_command_capture_or_publish() {
        let missing = ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\n",
            "after = []\n"
        ))
        .expect_err("a Summon must declare one operation kind");
        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingSummonKind);

        for body in [
            "command = [\"true\"]\ncapture = { source = \"src\" }\nslots.out = { kind = \"tree\" }\n",
            "command = [\"true\"]\npublish = { from = \"a.out\", destination = \"dist\" }\n",
            "capture = { source = \"src\" }\npublish = { from = \"a.out\", destination = \"dist\" }\nslots.out = { kind = \"tree\" }\n",
        ] {
            let text = format!(
                "name = \"r\"\nentries = [\"only\"]\n[ritual.summon.only]\n{body}"
            );
            assert_eq!(
                ritual(&text).expect_err("operation kinds are exclusive").kind(),
                &DefinitionErrorKind::ConflictingSummonKind
            );
        }
    }

    #[test]
    fn capture_summon_has_one_pathless_file_or_tree_slot_and_no_command_fields() {
        let parsed = ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"observe\"]\n",
            "[ritual.summon.observe]\n",
            "capture = { source = \"src\", include = [\"src/lib.rs\"], exclude = [\"src/generated\"] }\n",
            "slots.snapshot = { kind = \"tree\" }\n"
        ))
        .expect("the accepted Capture shape parses");
        let summon = &parsed.summons[&name("observe")];
        let Some(BoundarySummon::Capture(capture)) = summon.boundary() else {
            panic!("the Summon must be Capture");
        };
        assert_eq!(capture.source.path().as_str(), "src");
        assert_eq!(capture.include[0].path().as_str(), "src/lib.rs");
        assert_eq!(capture.exclude[0].path().as_str(), "src/generated");
        assert_eq!(summon.slots[&name("snapshot")].path, None);
        assert_eq!(summon.slots[&name("snapshot")].kind, SlotKind::Tree);

        for (extra, expected) in [
            ("", DefinitionErrorKind::CaptureSlotCardinality),
            ("slots.a = { kind = \"tree\" }\nslots.b = { kind = \"tree\" }\n", DefinitionErrorKind::CaptureSlotCardinality),
            ("slots.a = { path = \"/a\", kind = \"tree\" }\n", DefinitionErrorKind::CaptureSlotPath),
            ("slots.a = { kind = \"collection\" }\n", DefinitionErrorKind::CaptureSlotKind),
        ] {
            let body = format!(
                "name = \"r\"\nentries = [\"c\"]\n[ritual.summon.c]\ncapture = {{ source = \"src\" }}\n{extra}"
            );
            assert_eq!(ritual(&body).expect_err("invalid Capture slot shape").kind(), &expected);
        }

        for field in [
            "reuse = \"never\"",
            "ambiguous_retry = \"safe\"",
            "runtime = \"local\"",
            "timeout = \"1s\"",
            "binding = [{ kind = \"read\", path = \"/x\" }]",
            "input = [{ from = \"project.capture\", target = \"/x\", access = \"read\" }]",
        ] {
            let body = format!(
                "name = \"r\"\nentries = [\"c\"]\n[ritual.summon.c]\ncapture = {{ source = \"src\" }}\nslots.a = {{ kind = \"tree\" }}\n{field}\n"
            );
            assert_eq!(
                ritual(&body).expect_err("command-only field on Capture").kind(),
                &DefinitionErrorKind::CommandFieldOnBoundarySummon
            );
        }
    }

    #[test]
    fn publish_summon_is_a_no_slot_safe_sink_with_closed_fields() {
        let parsed = ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"a\"]\n",
            "[ritual.summon.a]\n",
            "command = [\"true\"]\n",
            "slots.out = { path = \"/out\", kind = \"file\" }\n",
            "[ritual.summon.p]\n",
            "publish = { from = \"a.out\", destination = \"dist/out\" }\n"
        ))
        .expect("the accepted Publish shape parses");
        let Some(BoundarySummon::Publish(publish)) = parsed.summons[&name("p")].boundary() else {
            panic!("the Summon must be Publish");
        };
        assert_eq!(publish.from, SlotRef::parse("a.out").unwrap());
        assert_eq!(publish.destination.path().as_str(), "dist/out");

        let with_slot = ritual(concat!(
            "name = \"r\"\nentries = [\"p\"]\n",
            "[ritual.summon.p]\npublish = { from = \"project.capture\", destination = \"dist\" }\n",
            "slots.out = { kind = \"tree\" }\n"
        ))
        .expect_err("Publish exposes no value slots");
        assert_eq!(with_slot.kind(), &DefinitionErrorKind::PublishHasSlots);

        let mode = ritual(concat!(
            "name = \"r\"\nentries = [\"p\"]\n",
            "[ritual.summon.p]\npublish = { from = \"project.capture\", destination = \"dist\", mode = \"safe\" }\n"
        ))
        .expect_err("0.3.0 has no authored mode key");
        assert_eq!(mode.kind(), &DefinitionErrorKind::UnknownKey("mode".to_owned()));
    }

    #[test]
    fn retired_effect_binding_and_reserved_boundary_paths_are_refused() {
        assert_eq!(
            kind_of("binding = [{ kind = \"effect\", path = \"/x\" }]\n"),
            DefinitionErrorKind::UnknownValue {
                value: "effect".to_owned(),
                expected: "\"read\", \"edit\", \"create\", \"scratch\"",
            }
        );
        for source in [".giwri", ".giwri/store", ".git", ".git/objects"] {
            let body = format!(
                "name = \"r\"\nentries = [\"c\"]\n[ritual.summon.c]\ncapture = {{ source = \"{source}\" }}\nslots.a = {{ kind = \"tree\" }}\n"
            );
            assert!(ritual(&body).is_err(), "{source} is engine/repository-private");
        }
        for destination in [".giwri/out", ".git/out"] {
            let body = format!(
                "name = \"r\"\nentries = [\"p\"]\n[ritual.summon.p]\npublish = {{ from = \"project.capture\", destination = \"{destination}\" }}\n"
            );
            assert!(ritual(&body).is_err(), "{destination} cannot be published to");
        }
    }

'''
if "boundary_summons_are_exactly_one_of_command_capture_or_publish" not in text:
    text = replace_once(text, anchor, tests + anchor)
p.write_text(text)

p = Path("crates/giwri-definition/src/worked_example.rs")
text = p.read_text()
text = text.replace('entries = ["fetch-sources"]', 'entries = ["observe-sources"]')
if "[ritual.summon.observe-sources]" not in text:
    text = replace_once(
        text,
        "[ritual.summon.fetch-sources]\n",
        '[ritual.summon.observe-sources]\ncapture = { source = "config/sources.lock" }\nslots.sources-lock = { kind = "file" }\npolicy.resolved = ["fetch-sources"]\n\n[ritual.summon.fetch-sources]\n',
    )
text = text.replace(
    '{ from = "project.capture", target = "/config/", access = "read" },',
    '{ from = "observe-sources.sources-lock", target = "/config/sources.lock", access = "read" },',
)
if "[ritual.summon.publish-report]" not in text:
    text = replace_once(
        text,
        "[fault_overlay]\n",
        '[ritual.summon.vigil-report]\ncommand = ["scripts/vigil-report.sh"]\ninput = [\n  { from = "report.report", target = "/report.html", access = "read" },\n]\nslots.approved = { path = "/report.html", kind = "file" }\npolicy.resolved = ["publish-report"]\n\n[ritual.summon.publish-report]\npublish = { from = "vigil-report.approved", destination = "published/report.html" }\n\n[fault_overlay]\n',
    )
p.write_text(text)

source = p.read_text()
start = source.index('pub const WORKED_EXAMPLE: &str = r#"') + len('pub const WORKED_EXAMPLE: &str = r#"')
end = source.index('"#;', start)
example = source[start:end]
p = Path("docs/authored-surface-schema.md")
doc = p.read_text()
heading = doc.index("## Worked example")
fence_start = doc.index("```toml\n", heading) + len("```toml\n")
fence_end = doc.index("```", fence_start)
doc = doc[:fence_start] + example + doc[fence_end:]
doc = doc.replace(
    "The worked example below remains an implemented `0.2.3` command-Summon example. The `0.3.0` implementation must regenerate it with the accepted boundary-Summon surface rather than pretending the current parser already accepts that syntax.",
    "The worked example below is the implemented `0.3.0` surface. It demonstrates a causal explicit Capture, ordinary command computation, a Vigil-style command gate, and safe Publish.",
)
p.write_text(doc)

subprocess.run(["cargo", "+stable", "fmt", "--all"], check=True)
first = subprocess.run(
    ["cargo", "+stable", "test", "-p", "giwri-definition", "--lib"],
    text=True,
    stdout=subprocess.PIPE,
    stderr=subprocess.STDOUT,
)
Path("/tmp/b1-tests.log").write_text(first.stdout)
print(first.stdout)

p = Path("crates/giwri-definition/src/document_identity.rs")
identity = p.read_text()
for prefix in ["definition-text:b3:", "normalized-definition:b3:"]:
    values = re.findall(re.escape(prefix) + r"[0-9a-f]{64}", first.stdout)
    for value in values:
        if value not in identity:
            old = re.search(re.escape(prefix) + r"[0-9a-f]{64}", identity)
            if old:
                identity = identity[: old.start()] + value + identity[old.end() :]
                break
p.write_text(identity)
subprocess.run(["cargo", "+stable", "fmt", "--all"], check=True)
subprocess.run(["cargo", "+stable", "test", "-p", "giwri-definition", "--lib"], check=True)
