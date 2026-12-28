use super::*;
use crate::attempt_test::AttemptTest;
use crate::authored_duration::AuthoredDurationError;
use crate::document::ConsumerRitualDocument;
use crate::error::DefinitionError;
use crate::name::{NameError, SlotRefError};
use crate::scope::ViewPathError;
use crate::secret_requirement::{EnvironmentVariableNameError, SecretFileNameError};
use crate::vocabulary::ritual_document::{input, retry, stdin};

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

/// Wraps an authored `[ritual]` body in a document that declares no
/// Runtime of its own, for the tests whose subject *is* the Runtime
/// declaration.
fn bare_ritual(body: &str) -> std::result::Result<ConsumerRitual, DefinitionError> {
    let text = format!(
        "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\n{body}\n",
        giwri_schema_version = giwri_grammar::SCHEMA_VERSION
    );
    ConsumerRitualDocument::parse(&text).and_then(ConsumerRitualDocument::into_plain)
}

/// Wraps an authored `[ritual]` body in the smallest valid document.
fn ritual(body: &str) -> std::result::Result<ConsumerRitual, DefinitionError> {
    let text = format!(
        "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n{body}\n",
        giwri_schema_version = giwri_grammar::SCHEMA_VERSION
    );
    ConsumerRitualDocument::parse(&text).and_then(ConsumerRitualDocument::into_plain)
}

/// Wraps an authored Summon body in the smallest valid document.
/// A Ritual whose one Runtime is `agent`, so a test can state just the
/// runtime body it is about.
fn agent_runtime(body: &str) -> std::result::Result<ConsumerRitual, DefinitionError> {
    bare_ritual(&format!(
        concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "{}\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n"
        ),
        body
    ))
}

fn summon(body: &str) -> std::result::Result<ConsumerSummon, DefinitionError> {
    let text = format!(
        "name = \"r\"\nentries = [\"only\"]\n[ritual.summon.only]\ncommand = [\"true\"]\n{body}"
    );
    ritual(&text).map(|parsed| parsed.summons[&name("only")].clone())
}

fn kind_of(body: &str) -> DefinitionErrorKind {
    summon(body).err().unwrap().kind().clone()
}

/// Wraps an authored Summon body that declares its own kind, so a
/// boundary Summon is not silently given a `command` it must then reject.
fn kindless_summon(body: &str) -> std::result::Result<ConsumerSummon, DefinitionError> {
    let text = format!("name = \"r\"\nentries = [\"only\"]\n[ritual.summon.only]\n{body}");
    ritual(&text).map(|parsed| parsed.summons[&name("only")].clone())
}

fn kindless_kind_of(body: &str) -> DefinitionErrorKind {
    kindless_summon(body).err().unwrap().kind().clone()
}

/// A Capture Summon's refinement lists are ordinary path scopes, parsed
/// into the same `CapturePattern` the project grant is written in, so the
/// refinement and the grant are comparable rather than two vocabularies.
#[test]
fn a_capture_summon_parses_its_source_and_both_refinement_lists() {
    let parsed = kindless_summon(concat!(
        "capture = { source = \"external-results/\", ",
        "include = [\"external-results/reports\", \"external-results/logs\"], ",
        "exclude = [\"external-results/logs/scratch\"] }\n",
        "slots.snapshot = { kind = \"tree\" }\n"
    ))
    .expect("a Capture Summon declaring only Capture keys is admitted");

    let boundary = parsed
        .boundary()
        .expect("the `capture` key declares a boundary transition");
    assert_eq!(
        boundary.publish(),
        None,
        "a Capture is not also the other direction"
    );
    let capture = boundary
        .capture()
        .expect("the `capture` key selects a Capture boundary Summon");
    assert_eq!(capture.source.to_authored(), "external-results/");
    assert_eq!(
        capture
            .include
            .iter()
            .map(CapturePattern::to_authored)
            .collect::<Vec<_>>(),
        vec![
            "external-results/reports".to_owned(),
            "external-results/logs".to_owned()
        ],
        "authored order is retained here; canonicalization is normalization's job"
    );
    assert_eq!(
        capture
            .exclude
            .iter()
            .map(CapturePattern::to_authored)
            .collect::<Vec<_>>(),
        vec!["external-results/logs/scratch".to_owned()]
    );
    assert!(
        parsed.command.is_empty(),
        "a boundary Summon launches no payload"
    );
    assert_eq!(
        parsed.slots[&name("snapshot")].adapter,
        None,
        "an engine-produced slot has no private-view path to observe it through"
    );
}

/// A malformed refinement entry is refused at the entry rather than
/// silently dropped from the scope algebra.
#[test]
fn a_capture_refinement_entry_is_a_located_capture_pattern() {
    assert!(matches!(
        kindless_kind_of(concat!(
            "capture = { source = \"results/\", include = [\"/absolute\"] }\n",
            "slots.snapshot = { kind = \"tree\" }\n"
        )),
        DefinitionErrorKind::InvalidCapturePattern(_)
    ));
    assert!(matches!(
        kindless_kind_of(concat!(
            "capture = { source = \"results/\", exclude = [\"../escape\"] }\n",
            "slots.snapshot = { kind = \"tree\" }\n"
        )),
        DefinitionErrorKind::InvalidCapturePattern(_)
    ));
}

/// The three Summon kinds are mutually exclusive, and declaring none is
/// as much an error as declaring two: a Summon that names no transition
/// has no execution meaning to fall back on.
#[test]
fn the_three_summon_kinds_are_exclusive_and_one_is_required() {
    assert_eq!(kindless_kind_of(""), DefinitionErrorKind::MissingSummonKind);
    assert_eq!(
        kindless_kind_of(concat!(
            "command = [\"true\"]\n",
            "capture = { source = \"results/\" }\n"
        )),
        DefinitionErrorKind::ConflictingSummonKind
    );
    assert_eq!(
        kindless_kind_of(concat!(
            "command = [\"true\"]\n",
            "publish = { from = \"a.b\", destination = \"dist/\" }\n"
        )),
        DefinitionErrorKind::ConflictingSummonKind
    );
    assert_eq!(
        kindless_kind_of(concat!(
            "capture = { source = \"results/\" }\n",
            "publish = { from = \"a.b\", destination = \"dist/\" }\n"
        )),
        DefinitionErrorKind::ConflictingSummonKind
    );
}

/// Every command-only key is refused on both boundary kinds. A boundary
/// Summon has no Runtime, no sandbox, and no Waking, so a `timeout` or an
/// `ambiguous_retry` on one would be an authored instruction nothing could
/// ever carry out.
#[test]
fn both_boundary_kinds_refuse_every_command_only_field() {
    let capture = "capture = { source = \"results/\" }\nslots.s = { kind = \"tree\" }\n";
    let publish = "publish = { from = \"a.b\", destination = \"dist/\" }\n";
    let command_only = [
        "reuse = \"never\"\n",
        "ambiguous_retry = \"safe\"\n",
        "runtime = \"local\"\n",
        "timeout = \"90s\"\n",
        "scratch = \"2GiB\"\n",
        "identity = \"root\"\n",
        "input = [{ from = \"a.b\", target = \"/in\", access = \"read\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out\" }]\n",
    ];
    for field in command_only {
        for kind in [capture, publish] {
            assert_eq!(
                kindless_kind_of(&format!("{kind}{field}")),
                DefinitionErrorKind::CommandFieldOnBoundarySummon,
                "a boundary Summon cannot declare {field}"
            );
        }
    }
}

/// A Capture Summon resolves exactly one immutable value, and its slot is
/// engine-produced: no view path, and never a collection.
#[test]
fn a_capture_summon_declares_exactly_one_pathless_file_or_tree_slot() {
    let capture = "capture = { source = \"results/\" }\n";
    assert_eq!(
        kindless_kind_of(capture),
        DefinitionErrorKind::CaptureSlotCardinality,
        "a Capture with no slot resolves nothing"
    );
    assert_eq!(
        kindless_kind_of(&format!(
            "{capture}slots.a = {{ kind = \"tree\" }}\nslots.b = {{ kind = \"file\" }}\n"
        )),
        DefinitionErrorKind::CaptureSlotCardinality,
        "one observation resolves one value"
    );
    assert_eq!(
        kindless_kind_of(&format!(
            "{capture}slots.a = {{ path = \"/snapshot\", kind = \"tree\" }}\n"
        )),
        DefinitionErrorKind::CaptureSlotPath
    );
    assert_eq!(
        kindless_kind_of(&format!("{capture}slots.a = {{ kind = \"collection\" }}\n")),
        DefinitionErrorKind::CaptureSlotKind
    );
    for slot_kind in ["file", "tree"] {
        assert!(
            kindless_summon(&format!(
                "{capture}slots.a = {{ kind = \"{slot_kind}\" }}\n"
            ))
            .is_ok(),
            "a Capture resolves the {slot_kind} kind its source is"
        );
    }
}

/// Every authored boundary path is a `CapturePattern`, which is where the
/// reserved-path and project-root rules already live: an absolute path,
/// an upward escape, and the two engine-reserved first segments have no
/// pattern at all. Consuming that type is the whole mechanism — there is
/// no second reserved-name list on the Summon surface for the two to
/// disagree about.
#[test]
fn boundary_paths_are_project_relative_and_reserved_paths_have_no_pattern() {
    for body in [
        "capture = { source = \"/absolute\" }\nslots.s = { kind = \"tree\" }\n",
        "capture = { source = \"../outside\" }\nslots.s = { kind = \"tree\" }\n",
        "capture = { source = \".git/\" }\nslots.s = { kind = \"tree\" }\n",
        "capture = { source = \".giwri/\" }\nslots.s = { kind = \"tree\" }\n",
        "capture = { source = \"results/\", include = [\".git/hooks\"] }\nslots.s = { kind = \"tree\" }\n",
        "capture = { source = \"results/\", exclude = [\".giwri/cas\"] }\nslots.s = { kind = \"tree\" }\n",
        "publish = { from = \"a.b\", destination = \"/absolute\" }\n",
        "publish = { from = \"a.b\", destination = \"../outside\" }\n",
        "publish = { from = \"a.b\", destination = \".git/\" }\n",
        "publish = { from = \"a.b\", destination = \".giwri/\" }\n",
    ] {
        let refused = matches!(
            kindless_kind_of(body),
            DefinitionErrorKind::InvalidCapturePattern(_)
        );
        assert_eq!(
            (body, refused),
            (body, true),
            "a boundary path is a permitted project-relative capture pattern"
        );
    }
}

/// A Capture Summon observes current mutable state, which is the whole
/// point of asking for one — so there is no authored way to substitute a
/// previous observation for it. `reuse` is refused as a command-only
/// field, so every Activation of a Capture Summon performs a fresh
/// observation by construction rather than by a runtime rule.
#[test]
fn a_capture_summon_has_no_authored_way_to_reuse_an_earlier_observation() {
    assert_eq!(
        kindless_kind_of(concat!(
            "capture = { source = \"results/\" }\n",
            "slots.s = { kind = \"tree\" }\n",
            "reuse = \"exact\"\n"
        )),
        DefinitionErrorKind::CommandFieldOnBoundarySummon
    );
    let parsed = kindless_summon(concat!(
        "capture = { source = \"results/\" }\n",
        "slots.s = { kind = \"tree\" }\n"
    ))
    .expect("a Capture Summon is admitted");
    assert_eq!(
        parsed.reuse, None,
        "no authored reuse, and no settled default that could elide an observation"
    );
}

/// A merge names its mode, the project root and its base, and nothing else is
/// a merge: another mode, destination or base is refused where it is written.
#[test]
fn a_publish_merges_only_into_the_project_root_from_the_admission_capture() {
    let publish = |keys: &str| format!("publish = {{ from = \"a.b\", {keys} }}\n");
    let parsed = kindless_summon(&publish(
        "destination = \".\", mode = \"merge\", base = \"project.capture\"",
    ))
    .expect("the merge form is admitted");
    let merge = parsed.boundary().unwrap().publish().unwrap();
    assert_eq!(merge.destination, PublishDestination::MergeIntoRoot);
    assert_eq!(merge.destination.to_authored(), ".");

    for (keys, refused) in [
        (
            "destination = \".\", mode = \"force\", base = \"project.capture\"",
            "force",
        ),
        (
            "destination = \"dist/\", mode = \"merge\", base = \"project.capture\"",
            "dist/",
        ),
        (
            "destination = \".\", mode = \"merge\", base = \"a.b\"",
            "a.b",
        ),
    ] {
        let kind = kindless_kind_of(&publish(keys));
        assert!(
            matches!(&kind, DefinitionErrorKind::UnknownValue { value, .. } if value == refused),
            "{keys}: {kind:?}"
        );
    }
    assert_eq!(
        kindless_kind_of(&publish("destination = \".\", mode = \"merge\"")),
        DefinitionErrorKind::MissingKey,
        "a base is never guessed"
    );
    assert_eq!(
        kindless_kind_of(&publish(
            "destination = \"dist/\", base = \"project.capture\""
        )),
        DefinitionErrorKind::UnknownKey("base".to_owned()),
        "create-only publication reconciles nothing"
    );
    assert!(matches!(
        kindless_kind_of(&publish("destination = \".\"")),
        DefinitionErrorKind::InvalidCapturePattern(_)
    ));
}

/// Publish is a dataflow sink: it consumes one immutable value and
/// produces none, so any declared slot is an authored value edge that
/// could never be satisfied.
#[test]
fn a_publish_summon_declares_no_value_slots() {
    let parsed =
        kindless_summon("publish = { from = \"build.artifacts\", destination = \"dist/\" }\n")
            .expect("a Publish Summon declaring only Publish keys is admitted");
    let boundary = parsed
        .boundary()
        .expect("the `publish` key declares a boundary transition");
    assert_eq!(
        boundary.capture(),
        None,
        "a Publish is not also the other direction"
    );
    let publish = boundary
        .publish()
        .expect("the `publish` key selects a Publish boundary Summon");
    assert_eq!(publish.from.to_string(), "build.artifacts");
    assert_eq!(publish.destination.to_authored(), "dist/");
    assert!(parsed.slots.is_empty());

    assert_eq!(
        kindless_kind_of(concat!(
            "publish = { from = \"build.artifacts\", destination = \"dist/\" }\n",
            "slots.published = { kind = \"tree\" }\n"
        )),
        DefinitionErrorKind::PublishHasSlots
    );
}

#[test]
fn a_summon_declaring_only_a_command_takes_every_settled_default() {
    let parsed = summon("").unwrap();
    assert_eq!(parsed.command, vec!["true".to_owned()]);
    assert_eq!(parsed.reuse, None);
    assert_eq!(parsed.ambiguous_retry, None);
    assert_eq!(
        parsed.runtime, None,
        "an unselected Runtime is the Ritual default, resolved during graph validation"
    );
    assert_eq!(parsed.timeout, None);
    assert_eq!(parsed.scratch, None);
    assert_eq!(parsed.control.inputs, Vec::new());
    assert_eq!(parsed.bindings, [] as [crate::ritual::Binding; 0]);
    assert!(parsed.slots.is_empty());
    assert_eq!(parsed.control.when, None);
    assert_eq!(parsed.control.after, [] as [crate::name::Name; 0]);
}

#[test]
fn ordering_only_predecessors_are_declared_by_the_consumer() {
    let parsed = ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"first\"]\n",
        "[ritual.summon.first]\n",
        "command = [\"true\"]\n",
        "[ritual.summon.second]\n",
        "command = [\"true\"]\n",
        "after = [\"first\"]\n"
    ))
    .unwrap();
    assert_eq!(
        parsed.summons[&name("second")].control.after,
        vec![name("first")]
    );
    assert!(
        parsed.summons[&name("first")].control.after.is_empty(),
        "the producer states nothing about ordering"
    );
}

#[test]
fn the_command_is_a_required_non_empty_argv_of_strings() {
    let missing = ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "[ritual.summon.only]\n",
        "reuse = \"never\"\n"
    ))
    .err()
    .unwrap();
    assert_eq!(missing.location(), "ritual.summon.only");
    assert_eq!(missing.kind(), &DefinitionErrorKind::MissingSummonKind);

    assert_eq!(
        ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\n",
            "command = []\n"
        ))
        .err()
        .unwrap()
        .kind(),
        &DefinitionErrorKind::EmptyList
    );

    assert_eq!(
        ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\n",
            "command = [1]\n"
        ))
        .err()
        .unwrap()
        .kind(),
        &DefinitionErrorKind::UnexpectedType {
            expected: "a string",
            found: "integer",
        }
    );
}

#[test]
fn closed_vocabularies_reject_unknown_spellings() {
    assert_eq!(
        kind_of("reuse = \"always\"\n"),
        DefinitionErrorKind::UnknownValue {
            value: "always".to_owned(),
            expected: "\"never\", \"exact\"",
        }
    );
    assert_eq!(
        kind_of("binding = [{ kind = \"delete\", path = \"/x\" }]\n"),
        DefinitionErrorKind::UnknownValue {
            value: "delete".to_owned(),
            expected: "\"read\", \"edit\", \"create\", \"scratch\", \"cache\"",
        }
    );
    assert_eq!(
        kind_of("slots.a = { path = \"/x\", kind = \"stream\" }\n"),
        DefinitionErrorKind::UnknownValue {
            value: "stream".to_owned(),
            expected: "\"file\", \"tree\", \"collection\" (a stream is an adapter beside 'path', not a slot kind)",
        },
        "a stream is declared as an adapter and still declares what its bytes are"
    );
    assert_eq!(
        kind_of("input = [{ from = \"p.s\", target = \"/x\", access = \"write\" }]\n"),
        DefinitionErrorKind::UnknownValue {
            value: "write".to_owned(),
            expected: "\"read\"",
        }
    );
}

#[test]
fn every_binding_kind_and_scope_is_accepted() {
    let parsed = summon(concat!(
        "binding = [\n",
        "  { kind = \"read\",    path = \"/config/sources.lock\" },\n",
        "  { kind = \"edit\",    path = \"/workspace/generated/\" },\n",
        "  { kind = \"create\",  path = \"/dist/\" },\n",
        "  { kind = \"scratch\", path = \"/scratch/\" },\n",
        "]\n"
    ))
    .unwrap();
    assert_eq!(
        parsed
            .bindings
            .iter()
            .map(|binding| binding.kind)
            .collect::<Vec<_>>(),
        vec![
            BindingKind::Read,
            BindingKind::Edit,
            BindingKind::Create,
            BindingKind::Scratch,
        ]
    );

    assert_eq!(
        kind_of("binding = [{ kind = \"read\" }]\n"),
        DefinitionErrorKind::MissingKey
    );
    assert_eq!(
        kind_of("binding = [{ kind = \"read\", path = \"/x\", mode = 1 }]\n"),
        DefinitionErrorKind::UnknownKey("mode".to_owned())
    );
    assert_eq!(
        kind_of("binding = 1\n"),
        DefinitionErrorKind::UnexpectedType {
            expected: "an array",
            found: "integer",
        }
    );
    assert_eq!(
        kind_of("binding = [{ kind = \"read\", path = \"relative\" }]\n"),
        DefinitionErrorKind::InvalidViewPath(ViewPathError::Relative)
    );
}

/// A Runtime is declared once at Ritual scope, named, and selected by
/// name. The selection is a reference and nothing more: it never restates,
/// narrows, or extends what the definition declares.
#[test]
fn a_ritual_declares_named_runtimes_that_summons_select_by_name() {
    let parsed = bare_ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "default-runtime = \"offline\"\n",
        "[ritual.runtime.offline]\n",
        "[ritual.runtime.agent]\n",
        "capabilities = [\"network\"]\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
        "runtime = \"agent\"\n"
    ))
    .unwrap();
    assert_eq!(parsed.default_runtime, Some(name("offline")));
    assert_eq!(
        parsed.runtimes[&name("offline")],
        RuntimeDefinition::default(),
        "a Runtime declaring nothing grants nothing"
    );
    assert_eq!(
        parsed.runtimes[&name("agent")].capabilities,
        vec![Capability::Network]
    );
    assert_eq!(parsed.summons[&name("only")].runtime, Some(name("agent")));

    // The definition surface is closed, and the reference is a name.
    let unknown_key = bare_ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "default-runtime = \"local\"\n",
        "[ritual.runtime.local]\n",
        "cpu = 4\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n"
    ))
    .err()
    .unwrap();
    assert_eq!(unknown_key.location(), "ritual.runtime.local.cpu");
    assert_eq!(
        unknown_key.kind(),
        &DefinitionErrorKind::UnknownKey("cpu".to_owned())
    );
    assert_eq!(
        kind_of("runtime = { capabilities = [] }\n"),
        DefinitionErrorKind::UnexpectedType {
            expected: "a string",
            found: "table",
        },
        "the retired inline per-Summon runtime table is no longer a value the surface accepts"
    );
    assert_eq!(
        kind_of("runtime = \"a b\"\n"),
        DefinitionErrorKind::InvalidName(NameError::Whitespace)
    );
}

/// The V1 resource vocabulary is closed on measurement, and the authored
/// surface carries exactly three spellings of it.
///
/// `docs/waking-resource-ceiling-semantics.md` §8 admits five dimensions.
/// Wall clock is `timeout`; the two stream capture ceilings are the claiming
/// slot's `limit`; the writable-scratch byte footprint is the Summon's
/// `scratch` (owner decision 2026-12-04); core-file bytes and the scratch
/// entry bound stay engine policy. This pins the rest of the absence rather
/// than leaving it to be noticed: a later plan that admits an authored entry
/// bound, or a cgroup-backed dimension, has to add the key deliberately and
/// move this test to say so.
#[test]
fn the_authored_surface_admits_no_resource_table_beyond_timeout_the_slot_limit_and_scratch() {
    assert_eq!(
        summon("timeout = \"15m\"\n").unwrap().timeout,
        Some(AuthoredDuration::parse("15m").unwrap())
    );
    assert_eq!(
        summon("slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n")
            .unwrap()
            .slots[&name("said")]
            .stream()
            .expect("a declared stream slot")
            .limit
            .map(crate::byte_limit::ByteLimit::bytes),
        Some(4_096)
    );
    assert_eq!(
        summon("scratch = \"1GiB\"\n")
            .unwrap()
            .scratch
            .map(crate::byte_limit::ByteLimit::bytes),
        Some(1 << 30)
    );

    for authored in [
        "resources = { memory = \"1GiB\" }\n",
        "ceilings = { scratch_bytes = 1 }\n",
        "resource_ceilings = { cpu = \"30s\" }\n",
        "scratch_entries = 1024\n",
        "memory = \"1GiB\"\n",
        "cpu = \"30s\"\n",
    ] {
        assert!(
            matches!(kind_of(authored), DefinitionErrorKind::UnknownKey(_)),
            "{authored} is not a resource spelling this surface admits"
        );
    }
}

/// A Summon may author its scratch byte ceiling, in the slot `limit`'s own
/// grammar: one attempt's bound, parsed and located here rather than
/// interpreted by an executor.
#[test]
fn scratch_is_an_authored_byte_ceiling_on_the_summon() {
    let parsed = summon("scratch = \"4GiB\"\n").unwrap();
    assert_eq!(
        parsed.scratch,
        Some(crate::byte_limit::ByteLimit::parse("4GiB").unwrap())
    );
    assert_eq!(
        parsed.scratch.map(crate::byte_limit::ByteLimit::bytes),
        Some(4 << 30)
    );
    assert_eq!(
        summon("").unwrap().scratch,
        None,
        "an omitted ceiling is absent, and the engine's default applies later"
    );

    for (authored, expected) in [
        (
            "scratch = \"4GB\"\n",
            DefinitionErrorKind::InvalidByteLimit(crate::byte_limit::ByteLimitError::UnknownUnit(
                "GB".to_owned(),
            )),
        ),
        (
            "scratch = \"0MiB\"\n",
            DefinitionErrorKind::InvalidByteLimit(crate::byte_limit::ByteLimitError::ZeroCount),
        ),
        (
            "scratch = \"1.5GiB\"\n",
            DefinitionErrorKind::InvalidByteLimit(crate::byte_limit::ByteLimitError::UnknownUnit(
                ".5GiB".to_owned(),
            )),
        ),
        (
            "scratch = \"4\"\n",
            DefinitionErrorKind::InvalidByteLimit(crate::byte_limit::ByteLimitError::MissingUnit),
        ),
        (
            "scratch = 4\n",
            DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            },
        ),
    ] {
        let refused = summon(authored).err().unwrap();
        assert_eq!(refused.kind(), &expected, "for {authored}");
        assert_eq!(
            refused.location(),
            "ritual.summon.only.scratch",
            "the refusal names the authored key, for {authored}"
        );
    }
}

#[test]
fn namespace_root_identity_is_an_explicit_command_summon_capability() {
    let root = summon("identity = \"root\"\n").unwrap();
    assert_eq!(root.identity, Some(crate::PayloadIdentity::Root));
    assert_eq!(summon("\n").unwrap().identity, None);

    for authored in [
        "identity = \"host-root\"\n",
        "identity = \"user\"\n",
        "identity = true\n",
    ] {
        assert!(summon(authored).is_err(), "{authored} must be refused");
    }
}

#[test]
fn payload_identity_has_stable_namespace_local_uid_and_gid() {
    use crate::PayloadIdentity::{Root, User};

    assert_eq!(User.keyword(), "user");
    assert_eq!(User.uid(), 1000);
    assert_eq!(User.gid(), 1000);
    assert_eq!(Root.keyword(), "root");
    assert_eq!(Root.uid(), 0);
    assert_eq!(Root.gid(), 0);
    assert_eq!(
        <PayloadIdentity as Keyword>::from_keyword("root"),
        Some(Root)
    );
    assert_eq!(<PayloadIdentity as Keyword>::from_keyword("user"), None);
    assert_eq!(<PayloadIdentity as Keyword>::from_keyword("admin"), None);
}

/// A retry policy names the failures its author calls temporary, by one test
/// or a list of them, and how many Wakings the Activation may have in all.
#[test]
fn a_retry_policy_names_its_failures_its_total_and_its_delay() {
    let retry = |body: &str| summon(body).unwrap().retry.unwrap();
    let one = retry(
        "retry = { on = { kind = \"exited\", exit_code = 75 }, attempts = 3, delay = \"1m\" }\n",
    );
    assert_eq!(one.on(), [AttemptTest::Exited(75)]);
    assert_eq!(one.attempts(), 3);
    assert_eq!(one.delay(), AuthoredDuration::parse("1m").ok());

    let listed = retry(
        "retry = { on = [{ kind = \"timed_out\" }, { kind = \"signalled\", signal = 9 }], attempts = 10 }\n",
    );
    assert_eq!(
        listed.on(),
        [AttemptTest::TimedOut, AttemptTest::Signalled(9)]
    );
    assert_eq!(listed.attempts(), 10);
    assert_eq!(listed.delay(), None);
    assert_eq!(summon("").unwrap().retry, None);
}

#[test]
fn a_malformed_retry_policy_is_refused_where_it_is_wrong() {
    const ON: &str = "on = { kind = \"exited\", exit_code = 75 }";
    let refused = |body: &str| {
        let error = summon(&format!("retry = {{ {body} }}\n")).unwrap_err();
        (error.location().to_owned(), error.kind().clone())
    };
    for (body, member, message) in [
        (
            format!("{ON}, attempts = 1"),
            "attempts",
            "attempts must be from 2 to 10",
        ),
        (
            format!("{ON}, attempts = 11"),
            "attempts",
            "attempts must be from 2 to 10",
        ),
        (
            "on = [{ kind = \"timed_out\" }, { kind = \"exited\", exit_code = 0 }], attempts = 2"
                .to_owned(),
            "on[1]",
            "exit code 0 is not a failure",
        ),
    ] {
        assert_eq!(
            refused(&body),
            (
                format!("ritual.summon.only.retry.{member}"),
                DefinitionErrorKind::InvalidRetry(message.to_owned())
            )
        );
    }
    assert_eq!(
        refused(&format!("{ON}, attempts = 2, delay = \"0s\"")),
        (
            "ritual.summon.only.retry.delay".to_owned(),
            DefinitionErrorKind::InvalidRetry(AuthoredDurationError::ZeroCount.to_string())
        )
    );
    assert!(matches!(
        refused("on = { kind = \"other\" }, attempts = 2"),
        (at, DefinitionErrorKind::InvalidAttemptTest(_)) if at.starts_with("ritual.summon.only.retry.on")
    ));
    for incomplete in ["attempts = 2", ON, "on = [], attempts = 2"] {
        summon(&format!("retry = {{ {incomplete} }}\n")).unwrap_err();
    }
}

/// §2.1: the two members of the retired per-Summon `runtime` table
/// separate by nature. `timeout` is one attempt's ceiling and stays on the
/// Summon; `capabilities` describe the reusable environment and may be
/// declared only on the Runtime.
#[test]
fn timeout_stays_on_the_summon_and_capabilities_may_not_be_declared_there() {
    assert_eq!(
        summon("timeout = \"15m\"\n").unwrap().timeout,
        Some(AuthoredDuration::parse("15m").unwrap()),
        "the authored ceiling is interpreted at parse time, never at execution time"
    );

    // The grammar is enforced here rather than left to an executor, and the
    // rejection is located at the authored key that failed.
    assert_eq!(
        kind_of("timeout = \"15\"\n"),
        DefinitionErrorKind::InvalidTimeout(AuthoredDurationError::MissingUnit)
    );
    assert_eq!(
        kind_of("timeout = \"15d\"\n"),
        DefinitionErrorKind::InvalidTimeout(AuthoredDurationError::UnknownUnit("d".to_owned()))
    );
    assert_eq!(
        kind_of("timeout = \"0s\"\n"),
        DefinitionErrorKind::InvalidTimeout(AuthoredDurationError::ZeroCount)
    );
    assert_eq!(
        kind_of("timeout = 15\n"),
        DefinitionErrorKind::UnexpectedType {
            expected: "a string",
            found: "integer",
        }
    );

    // Authority has exactly one home, and declaring it in a second place is
    // refused as that rather than as an anonymous unknown key.
    let misplaced = summon("capabilities = [\"network\"]\n").err().unwrap();
    assert_eq!(misplaced.location(), "ritual.summon.only.capabilities");
    assert_eq!(misplaced.kind(), &DefinitionErrorKind::CapabilitiesOnSummon);
}

/// The V1 capability set is exactly `{ network }`. A closed vocabulary is
/// what makes the `ambiguous_retry` default derivable at all, so an
/// unrecognized spelling is a located rejection naming the accepted set
/// rather than an inert declaration nothing can classify.
#[test]
fn the_capability_vocabulary_is_closed_at_exactly_network() {
    fn runtime(capabilities: &str) -> std::result::Result<ConsumerRitual, DefinitionError> {
        bare_ritual(&format!(
            concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "default-runtime = \"env\"\n",
                "[ritual.runtime.env]\n",
                "capabilities = {}\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n"
            ),
            capabilities
        ))
    }

    assert_eq!(
        runtime("[\"network\"]").unwrap().runtimes[&name("env")].capabilities,
        vec![Capability::Network]
    );
    assert!(
        runtime("[]").unwrap().runtimes[&name("env")]
            .capabilities
            .is_empty(),
        "an explicitly empty capability list grants nothing"
    );

    for spelling in ["clock", "gpu", "Network", "network "] {
        let rejected = runtime(&format!("[\"{spelling}\"]")).err().unwrap();
        assert_eq!(
            (spelling, rejected.location()),
            (spelling, "ritual.runtime.env.capabilities[0]"),
            "the rejection names the entry that failed, not the whole table"
        );
        assert_eq!(
            (spelling, rejected.kind()),
            (
                spelling,
                &DefinitionErrorKind::UnknownValue {
                    value: spelling.to_owned(),
                    expected: "\"network\"",
                }
            ),
            "the diagnostic enumerates the accepted set"
        );
    }

    assert_eq!(
        runtime("[\"network\", 1]").err().unwrap().kind(),
        &DefinitionErrorKind::UnexpectedType {
            expected: "a string",
            found: "integer",
        }
    );
    assert_eq!(Capability::Network.to_string(), "network");
}

/// A Runtime's `secrets` list names requirements and delivery adapters and
/// nothing else. There is exactly one V1 grammar for each of the two
/// adapters `docs/runtime-environment-and-secret-semantics.md` §8 names, and
/// no key at all through which a secret value could be authored — the
/// closed surface refuses every key it does not name, so a `value` key is a
/// located rejection rather than a leak.
#[test]
fn a_runtime_declares_secret_requirements_by_reference_and_delivery_adapter() {
    fn runtime(secrets: &str) -> std::result::Result<ConsumerRitual, DefinitionError> {
        bare_ritual(&format!(
            concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "default-runtime = \"agent\"\n",
                "[ritual.runtime.agent]\n",
                "{}",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n"
            ),
            secrets
        ))
    }

    let declared = runtime(concat!(
        "secrets = [\n",
        "  { ref = \"agent-api\", env = \"OPENAI_API_KEY\" },\n",
        "  { ref = \"github\", file = \"github-token\" },\n",
        "]\n"
    ))
    .expect("both V1 adapters are authorable");
    let definition = &declared.runtimes[&name("agent")];
    assert_eq!(
        definition.secrets,
        vec![
            SecretRequirement {
                reference: name("agent-api"),
                delivery: SecretDelivery::Environment(
                    EnvironmentVariableName::new("OPENAI_API_KEY").unwrap()
                ),
            },
            SecretRequirement {
                reference: name("github"),
                delivery: SecretDelivery::File(SecretFileName::new("github-token").unwrap()),
            },
        ]
    );
    assert!(definition.requires_secrets());
    assert_eq!(
        definition.secret(&name("github")).map(|r| &r.delivery),
        Some(&SecretDelivery::File(
            SecretFileName::new("github-token").unwrap()
        ))
    );
    assert_eq!(
        definition.secret(&name("never-declared")),
        None,
        "an undeclared reference has no requirement to resolve"
    );

    let bare = runtime("capabilities = []\n").unwrap();
    assert_eq!(
        bare.runtimes[&name("agent")].secrets,
        [] as [crate::secret_requirement::SecretRequirement; 0]
    );
    assert!(!bare.runtimes[&name("agent")].requires_secrets());
    assert!(
        runtime("secrets = []\n").unwrap().runtimes[&name("agent")]
            .secrets
            .is_empty(),
        "an explicitly empty requirement list requires nothing"
    );
}

/// A Runtime with no `source` keeps meaning today's bootstrap/host
/// realization: the field is absent, not a distinguished "bootstrap"
/// variant.
#[test]
fn a_runtime_with_no_source_declares_none() {
    let declared = bare_ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "default-runtime = \"local\"\n",
        "[ritual.runtime.local]\n",
        "capabilities = []\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
    ))
    .unwrap();
    assert_eq!(declared.runtimes[&name("local")].source, None);
}

/// Malformed Runtime members are rejected at their own grammar boundary. Keep
/// these shape errors covered alongside the vocabulary errors below: accepting
/// the wrong TOML container would otherwise move failures into later stages.
#[test]
fn runtime_and_secret_members_reject_wrong_toml_shapes() {
    for (body, location) in [
        ("capabilities = 1", "ritual.runtime.agent.capabilities"),
        ("env = []", "ritual.runtime.agent.env"),
        ("secrets = 1", "ritual.runtime.agent.secrets"),
        ("secrets = [1]", "ritual.runtime.agent.secrets[0]"),
        (
            "secrets = [{ ref = \"token\", env = 1 }]",
            "ritual.runtime.agent.secrets[0].env",
        ),
        (
            "secrets = [{ ref = \"token\", file = 1 }]",
            "ritual.runtime.agent.secrets[0].file",
        ),
    ] {
        let error = agent_runtime(body).expect_err("the member has the wrong TOML shape");
        assert_eq!(error.location(), location, "{body}");
        assert!(
            matches!(error.kind(), DefinitionErrorKind::UnexpectedType { .. }),
            "{body}: {error}"
        );
    }
}

#[test]
fn nested_runtime_sources_and_boundary_fields_reject_wrong_types() {
    for body in [
        "source = 1",
        "source = { oci = 1 }",
        "source = { nix = 1 }",
        "source = { nix = { nixpkgs = 1, packages = [\"git\"] } }",
        "env = { KEY = 1 }",
        "secrets = [{ ref = 1, env = \"TOKEN\" }]",
    ] {
        let error = agent_runtime(body).expect_err("malformed runtime must be rejected");
        assert!(
            matches!(error.kind(), DefinitionErrorKind::UnexpectedType { .. }),
            "{body}: {error}"
        );
    }

    for body in [
        "capture = 1",
        "capture = { source = \"src\", include = 1 }",
        "capture = { source = \"src\", exclude = 1 }",
        "publish = 1",
        "publish = { from = 1, destination = \"out\" }",
    ] {
        let error = kindless_summon(body).expect_err("malformed boundary must be rejected");
        assert!(
            matches!(error.kind(), DefinitionErrorKind::UnexpectedType { .. }),
            "{body}: {error}"
        );
    }
}

#[test]
fn ritual_argument_tables_are_parsed_and_keyed_by_valid_names() {
    let parsed = bare_ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "[ritual.argument.mode]\n",
        "kind = \"json\"\n",
        "default = \"safe\"\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
    ))
    .expect("a named JSON invocation argument parses through the Ritual root");
    let argument = &parsed.arguments[&name("mode")];
    assert_eq!(
        argument.default,
        Some(giwri_domain::CanonicalJson::string("safe"))
    );

    let invalid = ConsumerRitualDocument::parse(&format!(
        "giwri_schema = \"{}\"\n[ritual]\nname = \"r\"\nentries = [\"only\"]\n[ritual.argument.\"bad key\"]\nkind = \"json\"\n",
        giwri_grammar::SCHEMA_VERSION,
    ))
    .expect_err("a declaration name is validated at the Ritual boundary");
    assert_eq!(invalid.location(), "ritual.argument.bad key");
    assert!(matches!(
        invalid.kind(),
        DefinitionErrorKind::InvalidName(_)
    ));
}

/// `name_service` chooses where a sandboxed payload's name-service files come
/// from: GIWRI's generated template (the default, whether omitted or spelled)
/// or the realization's own files, untouched. Nothing else is a value.
#[test]
fn a_runtime_chooses_generated_or_realization_name_service() {
    let of =
        |body: &str| agent_runtime(body).map(|ritual| ritual.runtimes[&name("agent")].name_service);
    assert_eq!(
        of("").unwrap(),
        NameService::Generated,
        "omitted is generated"
    );
    assert_eq!(
        of("name_service = \"generated\"").unwrap(),
        NameService::Generated
    );
    assert_eq!(
        of("name_service = \"realization\"").unwrap(),
        NameService::Realization
    );
    assert_eq!(NameService::Realization.keyword(), "realization");
    assert_eq!(NameService::Generated.to_string(), "generated");

    let refused = of("name_service = \"host\"").unwrap_err();
    assert_eq!(refused.location(), "ritual.runtime.agent.name_service");
    assert_eq!(
        refused.kind(),
        &DefinitionErrorKind::UnknownValue {
            value: "host".to_owned(),
            expected: "\"generated\", \"realization\"",
        },
        "the host is never a name-service source"
    );
}

/// The one V1 tag, `oci`, parses into the reference the Runtime declares.
#[test]
fn a_runtime_declares_an_oci_source() {
    fn runtime(source: &str) -> std::result::Result<ConsumerRitual, DefinitionError> {
        bare_ritual(&format!(
            concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "default-runtime = \"agent\"\n",
                "[ritual.runtime.agent]\n",
                "{}",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n"
            ),
            source
        ))
    }

    let declared =
        runtime("source = { oci = \"example.test/base:v1\" }\n").expect("a valid reference");
    let source = declared.runtimes[&name("agent")]
        .source
        .as_ref()
        .expect("the source was declared");
    // Stated as an equality against the reference the author wrote,
    // rather than by destructuring: the claim is that the parse produced
    // exactly this value under exactly this tag, and a comparison says so
    // without an arm for the tag the fixture did not author.
    let reference = OciReference::parse("example.test/base:v1").expect("the fixture parses");
    assert_eq!(
        source,
        &RuntimeSource::Oci(OciRuntimeSource::new(reference.clone()))
    );
    assert_eq!(reference.repository(), "example.test/base");
    assert_eq!(
        reference.tag().map(crate::runtime_source::OciTag::as_str),
        Some("v1")
    );
    assert_eq!(
        reference.immutability(),
        crate::runtime_source::OciImmutability::Mutable
    );
}

/// A malformed OCI reference is a located rejection naming the exact key,
/// never a silently accepted string.
#[test]
fn a_malformed_oci_reference_is_a_located_rejection() {
    let rejected = bare_ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "default-runtime = \"agent\"\n",
        "[ritual.runtime.agent]\n",
        "source = { oci = \"\" }\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
    ))
    .err()
    .unwrap();
    assert_eq!(rejected.location(), "ritual.runtime.agent.source.oci");
    assert_eq!(
        rejected.kind(),
        &DefinitionErrorKind::InvalidOciReference(crate::runtime_source::OciReferenceError::Empty)
    );
}

/// The `source` table is a closed tagged union: `oci` and `nix` are both
/// admitted, exactly one at a time, and a tag that is neither — or none at
/// all — is a located rejection rather than a silently ignored key.
/// The authored package set behind `source.nix = { … }`, or the refusal it
/// is, for one `packages` and `nixpkgs` spelling.
fn package_set(nixpkgs: &str, packages: &str, extra: &str) -> Result<ConsumerRitual> {
    bare_ritual(&format!(
        concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = {{ nix = {{ nixpkgs = \"{nixpkgs}\", packages = {packages}{extra} }} }}\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ),
        nixpkgs = nixpkgs,
        packages = packages,
        extra = extra,
    ))
}

const NIXPKGS_REVISION: &str = "478c8314389ef60a6286b825d8ab363ab62f73bd";

/// The table form of `source.nix` names a pinned revision and a package set,
/// and the set it parses to does not remember the order it was authored in.
#[test]
fn a_nix_source_table_declares_a_package_set() {
    let parsed = package_set(
        NIXPKGS_REVISION,
        "[\"coreutils\", \"python3Packages.numpy\", \"bashInteractive\"]",
        "",
    )
    .expect("a package set parses");
    let Some(RuntimeSource::Nix(NixRuntimeSource::PackageSet(set))) =
        parsed.runtimes[&name("agent")].source.clone()
    else {
        panic!("the table form is the package-set arm");
    };
    assert_eq!(set.nixpkgs().as_str(), NIXPKGS_REVISION);
    assert_eq!(
        set.packages()
            .iter()
            .map(crate::runtime_source::NixAttributePath::as_str)
            .collect::<Vec<_>>(),
        ["bashInteractive", "coreutils", "python3Packages.numpy"]
    );

    let reordered = package_set(
        NIXPKGS_REVISION,
        "[\"python3Packages.numpy\", \"bashInteractive\", \"coreutils\"]",
        "",
    )
    .expect("a package set parses");
    assert_eq!(
        reordered.runtimes[&name("agent")].source,
        parsed.runtimes[&name("agent")].source,
        "authored order is not identity"
    );
}

/// Every refusal is located at the authored value it is about.
#[test]
fn a_nix_package_set_refuses_what_it_cannot_render_at_the_authored_value() {
    use crate::runtime_source::NixPackageSetError;
    let base = "ritual.runtime.agent.source.nix";
    let refused = |nixpkgs: &str, packages: &str, extra: &str| {
        package_set(nixpkgs, packages, extra).expect_err("the fixture is refused")
    };

    for revision in [
        "nixos-unstable",
        "478c831",
        &NIXPKGS_REVISION.to_uppercase(),
    ] {
        let error = refused(revision, "[\"coreutils\"]", "");
        assert_eq!(error.location(), format!("{base}.nixpkgs"));
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::InvalidNixPackageSet(NixPackageSetError::RevisionNotExact)
        );
    }

    let empty = refused(NIXPKGS_REVISION, "[]", "");
    assert_eq!(empty.location(), format!("{base}.packages"));
    assert_eq!(empty.kind(), &DefinitionErrorKind::EmptyList);

    let duplicate = refused(
        NIXPKGS_REVISION,
        "[\"coreutils\", \"git\", \"coreutils\"]",
        "",
    );
    assert_eq!(duplicate.location(), format!("{base}.packages[2]"));
    assert_eq!(
        duplicate.kind(),
        &DefinitionErrorKind::InvalidNixPackageSet(NixPackageSetError::DuplicatePackage(
            "coreutils".to_owned()
        ))
    );

    for component in ["a\\\"b", "a$b", "a\\\\b", "a b", "1password", "a..b"] {
        let error = refused(NIXPKGS_REVISION, &format!("[\"git\", \"{component}\"]"), "");
        assert_eq!(
            error.location(),
            format!("{base}.packages[1]"),
            "{component}"
        );
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::InvalidNixPackageSet(NixPackageSetError::MalformedPackage),
            "{component}"
        );
    }

    let overlong = refused(NIXPKGS_REVISION, &format!("[\"{}\"]", "a".repeat(129)), "");
    assert_eq!(overlong.location(), format!("{base}.packages[0]"));
    assert_eq!(
        overlong.kind(),
        &DefinitionErrorKind::InvalidNixPackageSet(NixPackageSetError::OverlongPackage)
    );

    let many = (0..=256)
        .map(|index| format!("\"p{index}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let too_many = refused(NIXPKGS_REVISION, &format!("[{many}]"), "");
    assert_eq!(too_many.location(), format!("{base}.packages"));
    assert_eq!(
        too_many.kind(),
        &DefinitionErrorKind::InvalidNixPackageSet(NixPackageSetError::TooManyPackages)
    );
    let at_bound = (0..256)
        .map(|index| format!("\"p{index}\""))
        .collect::<Vec<_>>()
        .join(", ");
    assert!(package_set(NIXPKGS_REVISION, &format!("[{at_bound}]"), "").is_ok());

    for unknown in ["allow_unfree", "overlays", "mirror"] {
        let error = refused(
            NIXPKGS_REVISION,
            "[\"git\"]",
            &format!(", {unknown} = true"),
        );
        assert_eq!(error.location(), format!("{base}.{unknown}"));
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::UnknownKey(unknown.to_owned())
        );
    }

    let not_a_string = refused(NIXPKGS_REVISION, "[1]", "");
    assert_eq!(not_a_string.location(), format!("{base}.packages[0]"));
}

#[test]
fn the_source_table_admits_exactly_one_known_provider_tag() {
    let missing = bare_ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "default-runtime = \"agent\"\n",
        "[ritual.runtime.agent]\n",
        "source = {}\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
    ))
    .err()
    .unwrap();
    assert_eq!(missing.location(), "ritual.runtime.agent.source");
    assert_eq!(missing.kind(), &DefinitionErrorKind::MissingKey);

    let nix = bare_ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "default-runtime = \"agent\"\n",
        "[ritual.runtime.agent]\n",
        "source = { nix = \"./runtime#offline\" }\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
    ))
    .expect("Nix is the second source tag");
    assert_eq!(
        nix.runtimes[&name("agent")].source.as_ref(),
        Some(&RuntimeSource::Nix(
            NixRuntimeSource::parse("./runtime#offline").expect("the fixture parses")
        )),
        "the authored tag decides the variant, and the installable is preserved exactly"
    );

    let conflicting = bare_ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "default-runtime = \"agent\"\n",
        "[ritual.runtime.agent]\n",
        "source = { oci = \"example.test/base:v1\", nix = \"./runtime#offline\" }\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
    ))
    .expect_err("one Runtime has one provider source");
    assert_eq!(conflicting.location(), "ritual.runtime.agent.source");
    assert_eq!(
        conflicting.kind(),
        &DefinitionErrorKind::ConflictingRuntimeSources,
        "which provider realizes a Runtime is not decided by authored order"
    );

    let malformed = bare_ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "default-runtime = \"agent\"\n",
        "[ritual.runtime.agent]\n",
        "source = { nix = \"--impure\" }\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
    ))
    .expect_err("an option is not an installable");
    assert_eq!(malformed.location(), "ritual.runtime.agent.source.nix");
    assert_eq!(
        malformed.kind(),
        &DefinitionErrorKind::InvalidNixInstallable(
            crate::runtime_source::NixInstallableError::OptionLike
        )
    );

    let unknown = bare_ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "default-runtime = \"agent\"\n",
        "[ritual.runtime.agent]\n",
        "source = { rpm = \"package\" }\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
    ))
    .expect_err("unknown provider tags stay closed");
    assert_eq!(unknown.location(), "ritual.runtime.agent.source.rpm");
    assert_eq!(
        unknown.kind(),
        &DefinitionErrorKind::UnknownKey("rpm".to_owned()),
        "a third tag is the unknown key it is, not a missing 'oci'"
    );
}

/// Every way a secret requirement can fail to name one credential and one
/// destination, each rejected at the authored entry that failed.
#[test]
fn a_secret_requirement_names_one_credential_and_exactly_one_destination() {
    fn rejection(entry: &str) -> DefinitionError {
        bare_ritual(&format!(
            concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "default-runtime = \"agent\"\n",
                "[ritual.runtime.agent]\n",
                "secrets = [{}]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n"
            ),
            entry
        ))
        .expect_err("this entry is not a secret requirement")
    }

    assert_eq!(
        rejection("{ ref = \"a\", env = \"K\", file = \"k\" }").kind(),
        &DefinitionErrorKind::ConflictingSecretDelivery
    );
    assert_eq!(
        rejection("{ ref = \"a\" }").kind(),
        &DefinitionErrorKind::MissingSecretDelivery
    );
    assert_eq!(
        rejection("{ env = \"K\" }").kind(),
        &DefinitionErrorKind::MissingKey,
        "a delivery with no credential names nothing to resolve"
    );

    let malformed_variable = rejection("{ ref = \"a\", env = \"2KEY\" }");
    assert_eq!(
        malformed_variable.location(),
        "ritual.runtime.agent.secrets[0].env"
    );
    assert_eq!(
        malformed_variable.kind(),
        &DefinitionErrorKind::InvalidEnvironmentVariableName(
            EnvironmentVariableNameError::LeadingDigit
        )
    );

    // The file adapter names a file, not a placement: §8.0 makes placement
    // a law, and an authored path would let a document defeat it.
    let escaping = rejection("{ ref = \"a\", file = \"../../etc/shadow\" }");
    assert_eq!(escaping.location(), "ritual.runtime.agent.secrets[0].file");
    assert_eq!(
        escaping.kind(),
        &DefinitionErrorKind::InvalidSecretFileName(SecretFileNameError::Separator)
    );

    // A value has no authored home at all. This is the structural claim
    // that a secret never reaches a document, a normalized record, or an
    // identity: it is refused as an unknown key on a closed surface.
    assert_eq!(
        rejection("{ ref = \"a\", env = \"K\", value = \"hunter2\" }").kind(),
        &DefinitionErrorKind::UnknownKey("value".to_owned())
    );

    // Two requirements sharing a reference, or two deliveries landing on
    // one destination, would make which credential arrives where depend on
    // authored order.
    assert_eq!(
        rejection("{ ref = \"a\", env = \"K\" }, { ref = \"a\", env = \"J\" }").kind(),
        &DefinitionErrorKind::DuplicateSecretReference(name("a"))
    );
    assert_eq!(
        rejection("{ ref = \"a\", env = \"K\" }, { ref = \"b\", env = \"K\" }").kind(),
        &DefinitionErrorKind::DuplicateSecretDeliveryTarget("K".to_owned())
    );
    assert_eq!(
        rejection("{ ref = \"a\", file = \"k\" }, { ref = \"b\", file = \"k\" }").kind(),
        &DefinitionErrorKind::DuplicateSecretDeliveryTarget("k".to_owned())
    );
    // One name is two destinations when the adapters differ, so this pair
    // is admissible rather than a collision.
    assert!(
        bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "secrets = [{ ref = \"a\", env = \"K\" }, { ref = \"b\", file = \"K\" }]\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n"
        ))
        .is_ok(),
        "an environment variable and a file of one name are two destinations"
    );
}

/// A file-delivered secret's companion path variable is a destination like
/// any other, and the canonicalization that names it is deliberately
/// lossy: `model-prod` and `model_prod` are two references and one
/// variable. So the destination a payload actually receives is checked,
/// not merely the destination the author wrote — otherwise one variable
/// would carry two credentials' paths, and which one landed there would
/// depend on authored order.
#[test]
fn a_file_delivered_secret_claims_its_companion_path_variable() {
    let colliding = agent_runtime(concat!(
        "secrets = [{ ref = \"model-prod\", file = \"a\" }, ",
        "{ ref = \"model_prod\", file = \"b\" }]"
    ))
    .expect_err("two references canonicalize to one companion variable");
    assert_eq!(colliding.location(), "ritual.runtime.agent.secrets");
    assert_eq!(
        colliding.kind(),
        &DefinitionErrorKind::DuplicateSecretDeliveryTarget(
            "GIWRI_SECRET_FILE_MODEL_PROD".to_owned()
        ),
        "two authored file names are still one environment destination"
    );

    // The companion is engine-named rather than authored, so an authored
    // `env` key of that name is the same collision seen from the other
    // side: the payload would receive a path where the author declared a
    // value.
    let authored = agent_runtime(concat!(
        "env = { GIWRI_SECRET_FILE_GITHUB = \"/tmp/decoy\" }\n",
        "secrets = [{ ref = \"github\", file = \"token\" }]"
    ))
    .expect_err("the companion variable is already an authored destination");
    assert_eq!(
        authored.kind(),
        &DefinitionErrorKind::DuplicateSecretDeliveryTarget("GIWRI_SECRET_FILE_GITHUB".to_owned())
    );

    // An env-delivered secret claims a variable the same way, and the
    // adapters differing does not make the one variable two destinations.
    let delivered = agent_runtime(concat!(
        "secrets = [{ ref = \"a\", env = \"GIWRI_SECRET_FILE_GITHUB\" }, ",
        "{ ref = \"github\", file = \"token\" }]"
    ))
    .expect_err("an env delivery already claims that variable");
    assert_eq!(
        delivered.kind(),
        &DefinitionErrorKind::DuplicateSecretDeliveryTarget("GIWRI_SECRET_FILE_GITHUB".to_owned())
    );

    // References that canonicalize apart, beside an unrelated authored
    // environment, remain admissible: the rule refuses collisions, not
    // file delivery.
    let accepted = agent_runtime(concat!(
        "env = { RUST_LOG = \"info\" }\n",
        "secrets = [{ ref = \"model-prod\", file = \"a\" }, ",
        "{ ref = \"model-stage\", file = \"b\" }]"
    ))
    .expect("distinct companion variables are distinct destinations");
    assert_eq!(accepted.runtimes[&name("agent")].secrets.len(), 2);
}

/// `Capability` says what authority was granted, never what the process
/// did with it. Classification is therefore the whole of the M2 effect
/// surface: two values, and every declarable capability mapped onto one.
#[test]
fn every_capability_is_classified_by_whether_it_can_reach_external_reality() {
    assert_eq!(Capability::Network.class(), CapabilityClass::EffectCapable);
    for capability in Capability::ALL {
        assert_eq!(
            (capability, capability.class()),
            (capability, CapabilityClass::EffectCapable),
            "every V1 capability is classified, with no unclassified fallthrough"
        );
    }
    assert_ne!(CapabilityClass::EffectCapable, CapabilityClass::Inert);
    assert!(format!("{:?}", CapabilityClass::Inert).contains("Inert"));
}

/// The closed `ambiguous_retry` pair, and the distinction that survives
/// parsing: an omitted field is not an explicitly authored one, because
/// AR-03/AR-04 provenance must be able to say a declaration was explicit.
#[test]
fn ambiguous_retry_is_a_closed_pair_and_omission_is_not_declaration() {
    assert_eq!(
        summon("ambiguous_retry = \"safe\"\n")
            .unwrap()
            .ambiguous_retry,
        Some(AmbiguousRetry::Safe)
    );
    assert_eq!(
        summon("ambiguous_retry = \"unsafe\"\n")
            .unwrap()
            .ambiguous_retry,
        Some(AmbiguousRetry::Unsafe)
    );
    assert_eq!(summon("").unwrap().ambiguous_retry, None);

    assert_eq!(
        kind_of("ambiguous_retry = \"maybe\"\n"),
        DefinitionErrorKind::UnknownValue {
            value: "maybe".to_owned(),
            expected: "\"safe\", \"unsafe\"",
        }
    );
    assert_eq!(
        kind_of("ambiguous_retry = 1\n"),
        DefinitionErrorKind::UnexpectedType {
            expected: "a string",
            found: "integer",
        }
    );
    assert_eq!(AmbiguousRetry::Safe.keyword(), "safe");
    assert_eq!(AmbiguousRetry::Unsafe.keyword(), "unsafe");
}

/// AR-INV-05 and AR-INV-06, over the one function that derives the
/// effective policy: authority decides the default, and an explicit
/// declaration wins in both directions.
///
/// Moving capabilities onto the Runtime moved where the derivation looks,
/// not what it is, so the union it takes is stated here over an already
/// resolved definition. That the resolution itself picks the right
/// definition — explicit selection or Ritual default — is
/// `graph_structural`'s and `elaborated_graph`'s to prove.
#[test]
fn the_effective_ambiguous_retry_follows_declared_authority_unless_overridden() {
    let inert = "binding = [{ kind = \"create\", path = \"/dist/\" }]\n";
    let offline = RuntimeDefinition::default();
    let networked = RuntimeDefinition {
        capabilities: vec![Capability::Network],
        env: BTreeMap::new(),
        secrets: Vec::new(),
        source: None,
        name_service: NameService::Generated,
    };

    for (body, runtime, authority, expected) in [
        ("", &offline, false, AmbiguousRetry::Safe),
        (inert, &offline, false, AmbiguousRetry::Safe),
        ("timeout = \"5m\"\n", &offline, false, AmbiguousRetry::Safe),
        ("", &networked, true, AmbiguousRetry::Unsafe),
        (inert, &networked, true, AmbiguousRetry::Unsafe),
    ] {
        let parsed = summon(body).unwrap();
        assert_eq!(
            (body, parsed.has_external_effect_authority(runtime)),
            (body, authority)
        );
        assert_eq!(
            (body, parsed.effective_ambiguous_retry(runtime)),
            (body, expected)
        );
    }

    assert_eq!(
        summon("ambiguous_retry = \"safe\"\n")
            .unwrap()
            .effective_ambiguous_retry(&networked),
        AmbiguousRetry::Safe,
        "an explicit safe override wins over Runtime-granted authority"
    );
    let overridden_unsafe = summon("ambiguous_retry = \"unsafe\"\n").unwrap();
    assert!(!overridden_unsafe.has_external_effect_authority(&offline));
    assert_eq!(
        overridden_unsafe.effective_ambiguous_retry(&offline),
        AmbiguousRetry::Unsafe
    );
    assert_eq!(
        overridden_unsafe.effective_ambiguous_retry(&networked),
        AmbiguousRetry::Unsafe
    );
    assert!(!offline.grants_external_effect());
    assert!(networked.grants_external_effect());
}

/// An authored environment name is a name, not arbitrary text. The
/// process-environment layer hands what it composes to `Command::env`,
/// which does not reject a key holding `=`: `env("A=B", "c")` produces the
/// envp entry `A=B=c`, an OS-level variable named `A`. A key of the form
/// `<REAL_NAME>=<anything>` therefore collides at the layer the payload
/// actually reads with a variable GIWRI itself named, while remaining
/// textually distinct from it — so the duplicate-destination checks, which
/// compare authored names, never see the collision. Refusing the name here
/// is what keeps composition's stated determinism true at the OS-observable
/// layer, and `EnvironmentVariableName` is the one place that decides what a
/// portable name is.
#[test]
fn an_authored_environment_name_is_a_portable_name() {
    let ordinary = agent_runtime("env = { PATH = \"/bin\", RUST_LOG = \"debug\" }")
        .expect("ordinary names are what the accepted set is for");
    assert_eq!(
        ordinary.runtimes[&name("agent")].env["PATH"].as_str(),
        "/bin"
    );

    for authored in [
        "env = { \"GIWRI_SECRET_FILE_GITHUB=/tmp/decoy\" = \"value\" }",
        "env = { \"\" = \"value\" }",
        "env = { \"HAS SPACE\" = \"value\" }",
        "env = { \"1LEADING\" = \"value\" }",
    ] {
        let refused = agent_runtime(authored)
            .expect_err("a name outside the portable set is not an environment name");
        // Bound rather than called inside the assertion's message: an
        // expression there runs only when the assertion fails, which the
        // function-coverage gate reads as code no test executes.
        let kind = refused.kind().clone();
        assert!(
            matches!(kind, DefinitionErrorKind::InvalidEnvironmentVariableName(_)),
            "{authored}: {kind:?}"
        );
    }
}

/// The collision the refusal above forecloses, stated from the secret side:
/// a crafted key is not textually equal to the companion variable, so the
/// claimed-destination check cannot see it, and only the name rule can.
#[test]
fn a_crafted_environment_name_cannot_shadow_the_companion_variable() {
    let refused = agent_runtime(concat!(
        "env = { \"GIWRI_SECRET_FILE_GITHUB=/tmp/decoy\" = \"value\" }\n",
        "secrets = [{ ref = \"github\", file = \"token\" }]"
    ))
    .expect_err("the crafted key is refused as a name before it can shadow anything");
    assert!(matches!(
        refused.kind(),
        DefinitionErrorKind::InvalidEnvironmentVariableName(_)
    ));
}

#[test]
fn an_input_entry_declares_exactly_one_source_class() {
    let parsed = summon(concat!(
        "input = [\n",
        "  { from = \"build.artifacts\", target = \"/dist/\", access = \"read\" },\n",
        "  { evidence-from = \"build.workspace\", target = \"/evidence/\", access = \"read\" },\n",
        "]\n"
    ))
    .unwrap();
    assert_eq!(
        parsed.control.inputs[0].source,
        crate::ConsumerInputSource::Semantic(
            crate::AdmissionValuePath::parse("build.artifacts").unwrap()
        )
    );
    assert_eq!(
        parsed.control.inputs[1].source,
        crate::ConsumerInputSource::Evidence(SlotRef::parse("build.workspace").unwrap())
    );

    for refused in [
        concat!(
            "input = [{ from = \"a.b\", evidence-from = \"a.b\",",
            " target = \"/x\", access = \"read\" }]\n"
        ),
        "input = [{ target = \"/x\", access = \"read\" }]\n",
        "input = [{ from = \"artifacts\", target = \"/x\", access = \"read\" }]\n",
    ] {
        assert!(
            matches!(kind_of(refused), DefinitionErrorKind::InvalidTypedInput(_)),
            "{refused}"
        );
    }
    assert!(matches!(
        kind_of("input = [{ from = \"a.b\", access = \"read\" }]\n"),
        DefinitionErrorKind::InvalidTypedInput(_)
    ));
    assert_eq!(
        kind_of("input = [{ from = \"a.b\", target = \"/x\", access = \"read\", n = 1 }]\n"),
        DefinitionErrorKind::UnknownKey("n".to_owned())
    );
    assert_eq!(
        kind_of("input = 1\n"),
        DefinitionErrorKind::UnexpectedType {
            expected: "an array",
            found: "integer",
        }
    );
}

#[test]
fn retired_routing_keys_are_unknown_and_source_prefixes_are_reserved() {
    for retired in ["policy.resolved = []\n", "route = []\n", "carry = {}\n"] {
        assert!(
            matches!(kind_of(retired), DefinitionErrorKind::UnknownKey(_)),
            "{retired}"
        );
    }
    for reserved in ["project", "invocation", "expansion"] {
        let body = format!("[ritual.summon.{reserved}]\ncommand = [\"true\"]\n");
        let result = bare_ritual(&format!(
            "name = \"r\"\nentries = [\"only\"]\n[ritual.summon.only]\ncommand = [\"true\"]\n{body}"
        ));
        assert!(matches!(
            result.unwrap_err().kind(),
            DefinitionErrorKind::ReservedConsumerName(_)
        ));
    }
}

#[test]
fn a_summon_slot_requires_its_observation_adapter() {
    let parsed = summon("slots.report = { path = \"/report.json\", kind = \"file\" }\n").unwrap();
    assert_eq!(
        parsed.slots[&name("report")],
        SummonSlot {
            adapter: Some(Adapter::Path(ViewPath::new("/report.json").unwrap())),
            kind: SlotKind::File,
            shape: None,
        }
    );

    assert_eq!(
        kind_of("slots.report = { kind = \"file\" }\n"),
        DefinitionErrorKind::MissingCommandSlotPath(name("report"))
    );
    assert_eq!(
        kind_of("slots.report = { path = \"/report.json\" }\n"),
        DefinitionErrorKind::MissingKey
    );
    assert_eq!(
        kind_of("slots.report = { path = \"/r\", kind = \"file\", adapter = 1 }\n"),
        DefinitionErrorKind::UnknownKey("adapter".to_owned())
    );
    assert_eq!(
        kind_of("slots.\"a.b\" = { path = \"/r\", kind = \"file\" }\n"),
        DefinitionErrorKind::InvalidName(NameError::DottedSeparator)
    );
    assert_eq!(
        kind_of("slots = 1\n"),
        DefinitionErrorKind::UnexpectedType {
            expected: "a table",
            found: "integer",
        }
    );
    assert_eq!(
        kind_of("slots.report = { path = \"/r\", kind = \"file\", shape = { type = \"any\" } }\n"),
        DefinitionErrorKind::ShapeOnNonJsonSlot,
    );
    let json = summon(
        "slots.report = { path = \"/r\", kind = \"json\", shape = { type = \"enum\", values = [\"revise\", \"done\"] } }\n",
    )
    .unwrap();
    assert_eq!(json.slots[&name("report")].kind, SlotKind::Json);
    assert!(matches!(
        &json.slots[&name("report")].shape,
        Some(JsonShape::Enum { .. })
    ));
    assert!(matches!(
        kind_of("slots.report = { path = \"/r\", kind = \"stream\" }\n"),
        DefinitionErrorKind::UnknownValue { .. }
    ));
}

#[test]
fn unknown_summon_keys_are_rejected() {
    assert_eq!(
        kind_of("outputs = []\n"),
        DefinitionErrorKind::UnknownKey("outputs".to_owned())
    );
    assert_eq!(
        kind_of("after = [1]\n"),
        DefinitionErrorKind::UnexpectedType {
            expected: "a string",
            found: "integer",
        }
    );
}

#[test]
fn an_expansion_site_declares_its_template_collection_and_key() {
    let parsed = ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
        "[ritual.expansion.runs]\n",
        "template = \"only\"\n",
        "collection = \"only.scenarios\"\n",
        "key = \"scenario_id\"\n",
    ))
    .unwrap();
    assert_eq!(
        parsed.expansions[&name("runs")],
        ConsumerExpansion {
            template: name("only"),
            collection: SlotRef::parse("only.scenarios").unwrap(),
            key: name("scenario_id"),
        }
    );
}

#[test]
fn expansion_sites_reject_missing_and_unknown_keys() {
    fn expansion(body: &str) -> DefinitionErrorKind {
        let text = format!(
            concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n",
                "[ritual.expansion.runs]\n",
                "{}"
            ),
            body
        );
        ritual(&text).err().unwrap().kind().clone()
    }

    assert_eq!(expansion(""), DefinitionErrorKind::MissingKey);
    assert_eq!(
        expansion(concat!(
            "template = \"only\"\n",
            "collection = \"only.s\"\n",
            "key = \"k\"\n",
            "mode = \"eager\"\n"
        )),
        DefinitionErrorKind::UnknownKey("mode".to_owned())
    );
    assert_eq!(
        expansion(concat!(
            "template = \"only\"\n",
            "collection = \"only.s\"\n",
            "key = \"k\"\n",
            "item = { target = \"/i\", access = \"read\" }\n"
        )),
        DefinitionErrorKind::UnknownKey("item".to_owned()),
        "a template declares how it reads its item; the site does not"
    );
}

#[test]
fn a_gather_names_engine_produced_population_slots() {
    fn gather(body: &str) -> std::result::Result<ConsumerRitual, DefinitionError> {
        let text = format!(
            concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n",
                "[ritual.gather.results]\n",
                "{}"
            ),
            body
        );
        ritual(&text)
    }

    let parsed = gather(concat!(
        "expansion = \"runs\"\n",
        "member-slot = \"result\"\n",
        "slots.population = { kind = \"collection\" }\n"
    ))
    .unwrap();
    let declared = &parsed.gathers[&name("results")];
    assert_eq!(declared.expansion, name("runs"));
    assert_eq!(declared.member_slot, name("result"));
    assert_eq!(
        declared.slots[&name("population")],
        GatherSlot {
            kind: SlotKind::Collection
        }
    );

    assert_eq!(
        gather(concat!(
            "expansion = \"runs\"\n",
            "member-slot = \"result\"\n",
            "slots.population = { kind = \"collection\", path = \"/p.json\" }\n"
        ))
        .err()
        .unwrap()
        .kind(),
        &DefinitionErrorKind::UnexpectedSlotPath
    );
    assert_eq!(
        gather("expansion = \"runs\"\n").err().unwrap().kind(),
        &DefinitionErrorKind::MissingKey
    );
    assert_eq!(
        gather(concat!(
            "expansion = \"runs\"\n",
            "member-slot = \"result\"\n",
            "slots.population = { kind = \"collection\" }\n",
            "complete = true\n"
        ))
        .err()
        .unwrap()
        .kind(),
        &DefinitionErrorKind::UnknownKey("complete".to_owned())
    );
    assert_eq!(
        gather(concat!(
            "expansion = \"runs\"\n",
            "member-slot = \"result\"\n",
            "slots.\"a b\" = { kind = \"collection\" }\n"
        ))
        .err()
        .unwrap()
        .kind(),
        &DefinitionErrorKind::InvalidName(NameError::Whitespace)
    );
}

/// The V0.0.1 authored Gather surface accepts exactly one slot, named
/// `population`, of kind `collection`; see
/// `docs/gather-projection-and-materialization-semantics.md` "V0.0.1
/// authored Gather surface".
#[test]
fn gather_slots_are_constrained_to_the_v0_0_1_population_shape() {
    fn gather(body: &str) -> std::result::Result<ConsumerRitual, DefinitionError> {
        let text = format!(
            concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n",
                "[ritual.gather.results]\n",
                "{}"
            ),
            body
        );
        ritual(&text)
    }

    let undefined_slot = gather(concat!(
        "expansion = \"runs\"\n",
        "member-slot = \"result\"\n",
        "slots.extra = { kind = \"collection\" }\n"
    ))
    .err()
    .unwrap();
    assert_eq!(
        undefined_slot.location(),
        "ritual.gather.results.slots.extra"
    );
    assert_eq!(
        undefined_slot.kind(),
        &DefinitionErrorKind::UndefinedGatherSlot(name("extra"))
    );

    for kind in ["file", "tree"] {
        let undefined_kind = gather(&format!(
            "expansion = \"runs\"\nmember-slot = \"result\"\nslots.population = {{ kind = \"{kind}\" }}\n"
        ))
        .err()
        .unwrap();
        assert_eq!(
            undefined_kind.location(),
            "ritual.gather.results.slots.population"
        );
        let expected_kind = if kind == "file" {
            SlotKind::File
        } else {
            SlotKind::Tree
        };
        assert_eq!(
            undefined_kind.kind(),
            &DefinitionErrorKind::UndefinedGatherSlotKind(expected_kind)
        );
    }

    let missing_population = gather("expansion = \"runs\"\nmember-slot = \"result\"\nslots = {}\n")
        .err()
        .unwrap();
    assert_eq!(missing_population.location(), "ritual.gather.results");
    assert_eq!(
        missing_population.kind(),
        &DefinitionErrorKind::MissingGatherPopulationSlot
    );
}

#[test]
fn the_three_construct_kinds_share_one_producer_namespace() {
    let error = ritual(concat!(
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
        "[ritual.gather.only]\n",
        "expansion = \"runs\"\n",
        "member-slot = \"result\"\n",
        "slots.population = { kind = \"collection\" }\n"
    ))
    .err()
    .unwrap();
    assert_eq!(error.location(), "ritual.gather.only");
    assert_eq!(error.kind(), &DefinitionErrorKind::DuplicateProducerName);
}

#[test]
fn no_construct_may_claim_the_reserved_project_producer() {
    for keyed in [
        "[ritual.summon.project]\ncommand = [\"true\"]\n",
        concat!(
            "[ritual.expansion.project]\ntemplate = \"only\"\n",
            "collection = \"only.s\"\nkey = \"k\"\n",
        ),
        concat!(
            "[ritual.gather.project]\nexpansion = \"runs\"\n",
            "member-slot = \"result\"\nslots.population = { kind = \"collection\" }\n"
        ),
    ] {
        let text = format!(
            "name = \"r\"\nentries = [\"only\"]\n[ritual.summon.only]\ncommand = [\"true\"]\n{keyed}"
        );
        let kind = ritual(&text).err().unwrap().kind().clone();
        assert_eq!(
            (keyed, kind),
            (
                keyed,
                DefinitionErrorKind::ReservedConsumerName(name("project"))
            )
        );
    }
}

#[test]
fn entries_are_required_named_and_non_empty() {
    let missing = ritual("name = \"r\"\n").err().unwrap();
    assert_eq!(missing.location(), "ritual.entries");
    assert_eq!(missing.kind(), &DefinitionErrorKind::MissingKey);

    assert_eq!(
        ritual("name = \"r\"\nentries = []\n").err().unwrap().kind(),
        &DefinitionErrorKind::EmptyList
    );
    assert_eq!(
        ritual("name = \"r\"\nentries = [\"a.b\"]\n")
            .err()
            .unwrap()
            .kind(),
        &DefinitionErrorKind::InvalidName(NameError::DottedSeparator)
    );
}

#[test]
fn the_ritual_domain_rejects_unknown_and_mistyped_keys() {
    let missing_name = ritual("entries = [\"a\"]\n").err().unwrap();
    assert_eq!(missing_name.location(), "ritual.name");
    assert_eq!(missing_name.kind(), &DefinitionErrorKind::MissingKey);

    assert_eq!(
        ritual("name = \"r\"\nentries = [\"a\"]\nversion = 2\n")
            .err()
            .unwrap()
            .kind(),
        &DefinitionErrorKind::UnknownKey("version".to_owned())
    );
    assert_eq!(
        ritual("name = \"r\"\nentries = [\"a\"]\nsummon = 1\n")
            .err()
            .unwrap()
            .kind(),
        &DefinitionErrorKind::UnexpectedType {
            expected: "a table",
            found: "integer",
        }
    );
    assert_eq!(
        ConsumerRitualDocument::parse(concat!(giwri_grammar::schema_line!(), "ritual = 1\n"))
            .err()
            .unwrap()
            .kind(),
        &DefinitionErrorKind::UnexpectedType {
            expected: "a table",
            found: "integer",
        }
    );
    assert_eq!(
        ritual("name = 1\nentries = [\"a\"]\n")
            .err()
            .unwrap()
            .kind(),
        &DefinitionErrorKind::UnexpectedType {
            expected: "a string",
            found: "integer",
        }
    );
}

/// Every authored key is typed: a value of the wrong TOML type is located
/// at its own key rather than collapsed into a document-level failure.
#[test]
fn summon_keys_are_typed_and_located() {
    let table_expected = DefinitionErrorKind::UnexpectedType {
        expected: "a table",
        found: "integer",
    };
    let array_expected = DefinitionErrorKind::UnexpectedType {
        expected: "an array",
        found: "integer",
    };
    let string_expected = DefinitionErrorKind::UnexpectedType {
        expected: "a string",
        found: "integer",
    };

    for (body, expected) in [
        ("runtime = 1\n", &string_expected),
        ("timeout = 1\n", &string_expected),
        ("binding = [1]\n", &table_expected),
        ("input = [1]\n", &table_expected),
        ("slots.a = 1\n", &table_expected),
        ("after = 1\n", &array_expected),
        (
            "input = [{ from = 1, target = \"/x\", access = \"read\" }]\n",
            &string_expected,
        ),
        (
            "input = [{ from = \"a.b\", target = 1, access = \"read\" }]\n",
            &string_expected,
        ),
        (
            "input = [{ from = \"a.b\", target = \"/x\", access = 1 }]\n",
            &string_expected,
        ),
    ] {
        assert_eq!((body, &kind_of(body)), (body, expected));
    }

    assert_eq!(
        ritual("name = \"r\"\nentries = [\"only\"]\nsummon.only = 1\n")
            .err()
            .unwrap()
            .kind(),
        &table_expected
    );
    assert_eq!(
        ritual("name = \"r\"\nentries = 1\n").err().unwrap().kind(),
        &array_expected
    );
    assert_eq!(
        ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.\"a.b\"]\n",
            "command = [\"true\"]\n"
        ))
        .err()
        .unwrap()
        .kind(),
        &DefinitionErrorKind::InvalidName(NameError::DottedSeparator)
    );
    assert_eq!(
        ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\n",
            "command = 1\n"
        ))
        .err()
        .unwrap()
        .kind(),
        &array_expected
    );
}

#[test]
fn each_keyed_construct_table_must_be_a_table() {
    for key in ["summon", "expansion", "gather"] {
        let text = format!("name = \"r\"\nentries = [\"only\"]\n{key} = 1\n");
        let kind = ritual(&text).err().unwrap().kind().clone();
        assert_eq!(
            (key, kind),
            (
                key,
                DefinitionErrorKind::UnexpectedType {
                    expected: "a table",
                    found: "integer",
                }
            )
        );
    }
}

#[test]
fn closed_vocabularies_render_their_authored_spelling() {
    for (kind, spelling) in [
        (BindingKind::Read, "read"),
        (BindingKind::Edit, "edit"),
        (BindingKind::Create, "create"),
        (BindingKind::Scratch, "scratch"),
    ] {
        assert_eq!(kind.to_string(), spelling);
    }
    for (kind, spelling) in [
        (SlotKind::File, "file"),
        (SlotKind::Tree, "tree"),
        (SlotKind::Collection, "collection"),
    ] {
        assert_eq!(kind.to_string(), spelling);
    }
}

#[test]
fn the_disposition_vocabulary_is_closed_and_fully_enumerated() {
    for disposition in Disposition::ALL {
        let key = disposition.key();
        let parsed = summon(&format!(
            "when = {{ producer = \"other\", disposition = \"{key}\" }}\n"
        ));
        assert_eq!(
            (key, parsed.is_ok()),
            (key, true),
            "every disposition is nameable in a condition"
        );
    }
    assert!(summon("when = { producer = \"other\", disposition = \"finished\" }\n").is_err());
}

/// An explicit default is not the same authored fact as an omitted field.
/// The two resolve to the same behaviour, but that resolution happens at
/// elaboration, not at parsing, so the distinction survives to
/// normalization.
#[test]
fn an_explicit_never_reuse_is_preserved_rather_than_collapsed() {
    assert_eq!(
        summon("reuse = \"never\"\n").unwrap().reuse,
        Some(ReusePolicy::Never)
    );
    assert_eq!(summon("").unwrap().reuse, None);
    assert_eq!(ReusePolicy::default(), ReusePolicy::Never);
}

#[test]
fn input_and_slot_entries_are_validated_key_by_key() {
    for (body, expected) in [
        (
            "input = [{ evidence-from = \"workspace\", target = \"/x\", access = \"read\" }]\n",
            DefinitionErrorKind::InvalidSlotReference(SlotRefError::MissingSeparator),
        ),
        (
            "input = [{ from = \"a.b\", target = \"relative\", access = \"read\" }]\n",
            DefinitionErrorKind::InvalidViewPath(ViewPathError::Relative),
        ),
        (
            "input = [{ from = \"a.b\", target = \"/x\" }]\n",
            DefinitionErrorKind::InvalidTypedInput(
                "a materialized target requires access".to_owned(),
            ),
        ),
        (
            "slots.a = { path = \"relative\", kind = \"file\" }\n",
            DefinitionErrorKind::InvalidViewPath(ViewPathError::Relative),
        ),
        (
            "binding = [{ path = \"/x\" }]\n",
            DefinitionErrorKind::MissingKey,
        ),
    ] {
        assert_eq!((body, kind_of(body)), (body, expected));
    }
}

#[test]
fn expansion_sites_validate_every_declared_key() {
    fn expansion(body: &str) -> DefinitionErrorKind {
        let text = format!(
            concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n",
                "[ritual.expansion.runs]\n",
                "{}"
            ),
            body
        );
        ritual(&text).err().unwrap().kind().clone()
    }

    assert_eq!(
        ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
            "[ritual.expansion]\n",
            "runs = 1\n"
        ))
        .err()
        .unwrap()
        .kind(),
        &DefinitionErrorKind::UnexpectedType {
            expected: "a table",
            found: "integer",
        }
    );

    let complete = concat!(
        "template = \"only\"\n",
        "collection = \"only.s\"\n",
        "key = \"k\"\n"
    );
    for (body, expected) in [
        (
            "template = \"a.b\"\n".to_owned(),
            DefinitionErrorKind::InvalidName(NameError::DottedSeparator),
        ),
        (
            "template = \"only\"\n".to_owned(),
            DefinitionErrorKind::MissingKey,
        ),
        (
            "template = \"only\"\ncollection = \"s\"\n".to_owned(),
            DefinitionErrorKind::InvalidSlotReference(SlotRefError::MissingSeparator),
        ),
        (
            "template = \"only\"\ncollection = \"only.s\"\nkey = \"a.b\"\n".to_owned(),
            DefinitionErrorKind::InvalidName(NameError::DottedSeparator),
        ),
        (
            "template = \"only\"\ncollection = \"only.s\"\n".to_owned(),
            DefinitionErrorKind::MissingKey,
        ),
        (
            format!("{complete}item = 1\n"),
            DefinitionErrorKind::UnknownKey("item".to_owned()),
        ),
    ] {
        assert_eq!((&body, expansion(&body)), (&body, expected));
    }
}

#[test]
fn gathers_validate_every_declared_key() {
    fn gather(body: &str) -> DefinitionErrorKind {
        let text = format!(
            concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n",
                "[ritual.gather.results]\n",
                "{}"
            ),
            body
        );
        ritual(&text).err().unwrap().kind().clone()
    }

    assert_eq!(
        ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
            "[ritual.gather]\n",
            "results = 1\n"
        ))
        .err()
        .unwrap()
        .kind(),
        &DefinitionErrorKind::UnexpectedType {
            expected: "a table",
            found: "integer",
        }
    );

    let named = "expansion = \"runs\"\nmember-slot = \"result\"\n";
    for (body, expected) in [
        (String::new(), DefinitionErrorKind::MissingKey),
        (
            "expansion = \"a.b\"\n".to_owned(),
            DefinitionErrorKind::InvalidName(NameError::DottedSeparator),
        ),
        (
            "expansion = \"runs\"\nmember-slot = \"a.b\"\n".to_owned(),
            DefinitionErrorKind::InvalidName(NameError::DottedSeparator),
        ),
        (named.to_owned(), DefinitionErrorKind::MissingKey),
        (
            format!("{named}slots = 1\n"),
            DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            },
        ),
        (
            format!("{named}slots.population = 1\n"),
            DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            },
        ),
        (
            format!("{named}slots.population = {{}}\n"),
            DefinitionErrorKind::MissingKey,
        ),
        (
            format!("{named}slots.population = {{ kind = \"stream\" }}\n"),
            DefinitionErrorKind::UnknownValue {
                value: "stream".to_owned(),
                expected: "\"file\", \"tree\", \"collection\" (a stream is an adapter beside 'path', not a slot kind)",
            },
        ),
        (
            format!("{named}slots.population = {{ kind = \"collection\", size = 1 }}\n"),
            DefinitionErrorKind::UnknownKey("size".to_owned()),
        ),
    ] {
        assert_eq!((&body, gather(&body)), (&body, expected));
    }
}

// ---------------------------------------------------------------------------
// The one-way STDIO boundary (`giwri_schema = "0.3.1"`)
// ---------------------------------------------------------------------------

/// `stdin` is one table naming one producer slot, and it is not a list: a
/// payload has exactly one standard input, and a surface that let two values
/// be declared would have to say how they concatenate.
#[test]
fn stdin_declares_one_source_as_one_table() {
    let parsed = summon("stdin = { from = \"produce.value\" }\n").unwrap();
    assert_eq!(
        parsed.control.stdin.map(|stdin| stdin.source),
        Some(crate::AdmissionValuePath::parse("produce.value").unwrap()),
        "the declared source survives the parse as the reference it is"
    );

    assert!(
        summon("stdin = []\n").is_err(),
        "a payload has one standard input, so a list of sources is not a shape"
    );
    assert!(
        summon("stdin = [{ from = \"produce.value\" }]\n").is_err(),
        "not even a one-element list, which would make the cardinality a runtime question"
    );
    assert!(
        summon("stdin = \"produce.value\"\n").is_err(),
        "the bare reference is refused so a later source class can join the table"
    );
    assert_eq!(
        summon("").unwrap().control.stdin,
        None,
        "an omitted declaration is an empty standard input, not a defaulted one"
    );
}

/// Retained failure evidence has no standard-input form. The key is claimed
/// and refused rather than left to the unknown-key rejection, because reaching
/// for it is a modelling mistake rather than a typo.
#[test]
fn stdin_refuses_the_evidence_source_class_by_name() {
    assert_eq!(
        kind_of("stdin = { evidence-from = \"produce.value\" }\n"),
        DefinitionErrorKind::StdinEvidenceSource
    );
    assert_eq!(
        kind_of("stdin = { from = \"a.b\", evidence-from = \"c.d\" }\n"),
        DefinitionErrorKind::StdinEvidenceSource,
        "declaring both is still the evidence mistake, named where it was written"
    );
    assert_eq!(
        kind_of("stdin = { from = \"a.b\", target = \"/in\" }\n"),
        DefinitionErrorKind::UnknownKey("target".to_owned()),
        "a stdin declaration states no target: the bytes are a descriptor, not a node"
    );
    assert_eq!(kind_of("stdin = {}\n"), DefinitionErrorKind::MissingKey);
}

/// The stream adapter, its stream vocabulary, and its ceiling.
#[test]
fn a_stream_slot_names_one_stream_and_may_bound_its_capture() {
    let parsed =
        summon("slots.out = { stream = \"stdout\", limit = \"8MiB\", kind = \"collection\" }\n")
            .unwrap();
    let slot = &parsed.slots[&name("out")];
    assert_eq!(slot.kind, SlotKind::Collection);
    assert_eq!(
        slot.stream(),
        Some(&StreamSlot {
            stream: StreamName::Stdout,
            limit: Some(ByteLimit::parse("8MiB").unwrap()),
        })
    );
    assert_eq!(slot.path(), None, "a stream slot reads no node of the view");

    let unbounded = summon("slots.log = { stream = \"stderr\", kind = \"file\" }\n").unwrap();
    assert_eq!(
        unbounded.slots[&name("log")].stream(),
        Some(&StreamSlot {
            stream: StreamName::Stderr,
            limit: None,
        }),
        "an omitted ceiling selects the executor's stated default rather than none"
    );

    let path_slot = summon("slots.report = { path = \"/r.json\", kind = \"file\" }\n").unwrap();
    assert_eq!(path_slot.slots[&name("report")].stream(), None);
    assert!(path_slot.slots[&name("report")].path().is_some());
}

/// Every way a slot can fail to declare exactly one adapter.
#[test]
fn a_slot_declares_exactly_one_adapter() {
    assert_eq!(
        kind_of("slots.a = { path = \"/x\", stream = \"stdout\", kind = \"file\" }\n"),
        DefinitionErrorKind::ConflictingSlotAdapter
    );
    assert_eq!(
        kind_of("slots.a = { kind = \"file\" }\n"),
        DefinitionErrorKind::MissingCommandSlotPath(name("a")),
        "a command Summon's slot is observed through something, and it has to say what"
    );
    assert_eq!(
        kind_of("slots.a = { path = \"/x\", limit = \"1MiB\", kind = \"file\" }\n"),
        DefinitionErrorKind::LimitWithoutStreamAdapter,
        "a ceiling on a path slot is deliberately out of the surface"
    );
    assert_eq!(
        kindless_kind_of(concat!(
            "capture = { source = \"out/\" }\n",
            "slots.snapshot = { limit = \"1MiB\", kind = \"tree\" }\n"
        )),
        DefinitionErrorKind::LimitWithoutStreamAdapter,
        "nor on a slot that adapts nothing at all"
    );
    assert_eq!(
        kind_of("slots.a = { stream = \"standard-output\", kind = \"file\" }\n"),
        DefinitionErrorKind::UnknownValue {
            value: "standard-output".to_owned(),
            expected: "\"stdout\", \"stderr\"",
        }
    );
    assert_eq!(
        kind_of("slots.a = { stream = \"stdout\", limit = \"64\", kind = \"file\" }\n"),
        DefinitionErrorKind::InvalidByteLimit(crate::byte_limit::ByteLimitError::MissingUnit)
    );
    assert_eq!(
        kind_of("slots.a = { stream = \"stdout\", kind = \"tree\" }\n"),
        DefinitionErrorKind::StreamSlotKind,
        "a byte stream has no directory structure to be observed as a tree"
    );
}

/// One stream, one slot. `2>&1` is the documented escape hatch, and it lives
/// in the command where a reader can see it.
#[test]
fn two_slots_may_not_claim_one_stream() {
    assert_eq!(
        kind_of(concat!(
            "slots.a = { stream = \"stdout\", kind = \"file\" }\n",
            "slots.b = { stream = \"stdout\", kind = \"collection\" }\n"
        )),
        DefinitionErrorKind::DuplicateStreamSlot(StreamName::Stdout)
    );
    let both = summon(concat!(
        "slots.a = { stream = \"stdout\", kind = \"file\" }\n",
        "slots.b = { stream = \"stderr\", kind = \"file\" }\n"
    ))
    .expect("one slot on each stream is two values, not one divided");
    assert_eq!(both.slots.len(), 2);
}

/// A Capture has no payload, so it has no stream; a Gather's slot table
/// admits no adapter key at all and refuses `stream` as the unknown key it is.
#[test]
fn neither_boundary_kind_nor_gather_admits_a_stream_adapter() {
    assert_eq!(
        kindless_kind_of(concat!(
            "capture = { source = \"out/\" }\n",
            "slots.snapshot = { stream = \"stdout\", kind = \"file\" }\n"
        )),
        DefinitionErrorKind::CaptureSlotStream
    );
    assert_eq!(
        kindless_kind_of(concat!(
            "capture = { source = \"out/\" }\n",
            "slots.snapshot = { path = \"/x\", kind = \"tree\" }\n"
        )),
        DefinitionErrorKind::CaptureSlotPath,
        "the two adapters are refused apart, because they are two different mistakes"
    );

    let gather = ritual(concat!(
        "name = \"r\"\nentries = [\"only\"]\n",
        "[ritual.summon.only]\ncommand = [\"true\"]\n",
        "slots.scenarios = { path = \"/m.json\", kind = \"collection\" }\n",
        "[ritual.expansion.runs]\n",
        "template = \"only\"\ncollection = \"only.scenarios\"\nkey = \"k\"\n",
        "[ritual.gather.results]\n",
        "expansion = \"runs\"\nmember-slot = \"result\"\n",
        "slots.population = { stream = \"stdout\", kind = \"collection\" }\n"
    ))
    .expect_err("a gather value is engine-produced from population facts");
    assert_eq!(
        gather.kind(),
        &DefinitionErrorKind::UnknownKey("stream".to_owned()),
        "the gather slot table has no adapter vocabulary to refuse against"
    );
}

/// Both new Summon-level keys join the fields a boundary Summon may not
/// declare, on both arms.
#[test]
fn neither_stdin_nor_diagnostic_capture_may_be_declared_on_a_boundary_summon() {
    for boundary in [
        concat!(
            "capture = { source = \"out/\" }\n",
            "slots.snapshot = { kind = \"tree\" }\n"
        ),
        "publish = { from = \"only.report\", destination = \"published/r\" }\n",
    ] {
        for field in [
            "stdin = { from = \"a.b\" }\n",
            "diagnostic_capture = \"discard\"\n",
        ] {
            assert_eq!(
                kindless_kind_of(&format!("{boundary}{field}")),
                DefinitionErrorKind::CommandFieldOnBoundarySummon,
                "for {boundary} with {field}"
            );
        }
    }
}

/// The precedence law, exercised in every direction that can decide it.
#[test]
fn diagnostic_capture_precedence_is_summon_then_secret_then_ritual_then_retain() {
    let secretless = RuntimeDefinition::default();
    let mut secretful = RuntimeDefinition::default();
    secretful.secrets.push(SecretRequirement {
        reference: name("token"),
        delivery: SecretDelivery::Environment(EnvironmentVariableName::new("GIWRI_TOKEN").unwrap()),
    });

    let derived = summon("").unwrap();
    let retained = summon("diagnostic_capture = \"retain\"\n").unwrap();
    let discarded = summon("diagnostic_capture = \"discard\"\n").unwrap();

    assert_eq!(
        derived.effective_diagnostic_capture(None, &secretless),
        DiagnosticCapture::Retain,
        "the settled default: a non-secret command's output is worth keeping when it fails"
    );
    assert_eq!(
        derived.effective_diagnostic_capture(Some(DiagnosticCapture::Discard), &secretless),
        DiagnosticCapture::Discard,
        "a Ritual-wide storage decision reaches every Summon that declares none"
    );
    assert_eq!(
        derived.effective_diagnostic_capture(None, &secretful),
        DiagnosticCapture::Discard,
        "declared secret authority derives the refusal"
    );
    assert_eq!(
        derived.effective_diagnostic_capture(Some(DiagnosticCapture::Retain), &secretful),
        DiagnosticCapture::Discard,
        "and outranks a Ritual-wide `retain`, which is a budget statement rather than a \
         per-command decision to keep a credential-bearing stream"
    );
    assert_eq!(
        retained.effective_diagnostic_capture(None, &secretful),
        DiagnosticCapture::Retain,
        "an explicit Summon `retain` is that per-command decision, and it wins"
    );
    assert_eq!(
        discarded.effective_diagnostic_capture(Some(DiagnosticCapture::Retain), &secretless),
        DiagnosticCapture::Discard,
        "an explicit declaration wins in both directions"
    );
    assert_eq!(
        retained.effective_diagnostic_capture(Some(DiagnosticCapture::Discard), &secretless),
        DiagnosticCapture::Retain
    );
}

/// The Ritual-wide setting is authored at `[ritual]`, beside `default-runtime`,
/// and is optional there for the same reason.
#[test]
fn the_ritual_level_diagnostic_capture_is_optional_and_closed() {
    let declared = ritual(concat!(
        "name = \"r\"\nentries = [\"only\"]\ndiagnostic_capture = \"discard\"\n",
        "[ritual.summon.only]\ncommand = [\"true\"]\n"
    ))
    .unwrap();
    assert_eq!(
        declared.diagnostic_capture,
        Some(DiagnosticCapture::Discard)
    );

    let omitted = ritual(concat!(
        "name = \"r\"\nentries = [\"only\"]\n",
        "[ritual.summon.only]\ncommand = [\"true\"]\n"
    ))
    .unwrap();
    assert_eq!(omitted.diagnostic_capture, None);

    let unknown = ritual(concat!(
        "name = \"r\"\nentries = [\"only\"]\ndiagnostic_capture = \"keep\"\n",
        "[ritual.summon.only]\ncommand = [\"true\"]\n"
    ))
    .unwrap_err();
    assert_eq!(
        unknown.kind(),
        &DefinitionErrorKind::UnknownValue {
            value: "keep".to_owned(),
            expected: "\"retain\", \"discard\"",
        }
    );
}

/// Both closed vocabularies read back exactly as they are written, because a
/// Waking records the effective values and every reader of that record inverts
/// the same table that wrote it.
#[test]
fn the_stdio_vocabularies_round_trip_their_recorded_spellings() {
    for stream in StreamName::ALL {
        assert_eq!(StreamName::of_keyword(stream.keyword()), Some(stream));
        assert_eq!(stream.to_string(), stream.keyword());
    }
    assert_eq!(StreamName::of_keyword("stdin"), None);
    assert!(StreamName::Stdout < StreamName::Stderr);
    assert!(format!("{:?}", StreamName::Stderr).contains("Stderr"));

    for capture in DiagnosticCapture::ALL {
        assert_eq!(
            DiagnosticCapture::of_keyword(capture.keyword()),
            Some(capture)
        );
        assert_eq!(capture.to_string(), capture.keyword());
    }
    assert_eq!(DiagnosticCapture::of_keyword("drop"), None);
    assert!(DiagnosticCapture::Retain < DiagnosticCapture::Discard);
    assert!(format!("{:?}", DiagnosticCapture::Retain).contains("Retain"));
}

// --- The authored grammar and the parser are one key set --------------------
//
// `TableReader::finish` refuses every key a reader never claimed, so "the
// parser accepts exactly the grammar" is a mechanical property rather than a
// reading of the code: a declared key is one whose spelling never provokes
// `UnknownKey`, and an undeclared key is one that always does. Keys that are
// mutually exclusive, or that a table claims only in order to refuse with
// something better than "unknown key", cannot be spelled all at once — so each
// declared key is exercised on its own, and the undeclared probe is written
// beside the table's minimal valid body so that the table actually closes.

/// Parses a whole Ritual root document built from `body`, returning the kind
/// of its refusal or `None` when it is admitted.
fn document_kind(body: &str) -> Option<DefinitionErrorKind> {
    let text = format!(
        "{} = \"{}\"\n{body}",
        crate::vocabulary::documents::SCHEMA_KEY,
        crate::vocabulary::documents::SCHEMA_VERSION,
    );
    ConsumerRitualDocument::parse(&text)
        .err()
        .map(|error| error.kind().clone())
}

/// The `[ritual]` body every construct-level probe below is spliced into.
const CONSTRUCT_BASE: &str = concat!(
    "[ritual]\n",
    "name = \"r\"\n",
    "entries = [\"only\"]\n",
    "default-runtime = \"local\"\n",
    "[ritual.runtime.local]\n",
    "capabilities = []\n",
    "[ritual.summon.only]\n",
    "command = [\"true\"]\n"
);

/// A key no authored table declares, spelled as a TOML bare key.
const UNDECLARED: &str = "giwri-undeclared-key";

/// Holds one closed authored table to the grammar.
///
/// `spelled` pairs every declared key with a value, and its key order *is* the
/// declared key set — a key added to one and not the other fails here rather
/// than silently going unexercised. `minimal` names the subset that makes the
/// table close, so the undeclared probe reaches `finish()` instead of stopping
/// at a missing required key. `parse` splices a list of `key = value` entries
/// into the document position that table occupies.
fn closed_table(
    label: &str,
    declared: &[&str],
    spelled: &[(&str, &str)],
    minimal: &[&str],
    parse: impl Fn(&[String]) -> Option<DefinitionErrorKind>,
) {
    let keys: Vec<&str> = spelled.iter().map(|(key, _)| *key).collect();
    assert_eq!(
        keys.as_slice(),
        declared,
        "{label}: the exercised keys are not the declared grammar"
    );
    for (key, value) in spelled {
        let kind = parse(&[format!("{key} = {value}")]);
        assert!(
            !matches!(kind, Some(DefinitionErrorKind::UnknownKey(_))),
            "{label}: the declared key '{key}' was refused as unknown"
        );
    }

    let mut probe: Vec<String> = minimal
        .iter()
        .map(|key| {
            let (_, value) = spelled
                .iter()
                .find(|(declared, _)| declared == key)
                .expect("every minimal key is a declared key");
            format!("{key} = {value}")
        })
        .collect();
    probe.push(format!("{UNDECLARED} = 1"));
    assert_eq!(
        parse(&probe),
        Some(DefinitionErrorKind::UnknownKey(UNDECLARED.to_owned())),
        "{label}: an undeclared key was admitted"
    );
}

/// The entries of a block table, one per line.
fn lines(entries: &[String]) -> String {
    entries.join("\n")
}

/// The entries of an inline table, comma-separated.
fn inline(entries: &[String]) -> String {
    entries.join(", ")
}

#[test]
fn the_ritual_table_claims_exactly_its_declared_keys() {
    closed_table(
        "[ritual]",
        ritual::KEYS,
        &[
            (ritual::NAME, "\"r\""),
            (ritual::ENTRIES, "[\"only\"]"),
            (ritual::DEFAULT_RUNTIME, "\"local\""),
            (ritual::DIAGNOSTIC_CAPTURE, "\"never\""),
            (ritual::ARGUMENT, "{ tier = { kind = \"json\" } }"),
            (ritual::RUNTIME, "{ local = { capabilities = [] } }"),
            (ritual::SUMMON, "{ only = { command = [\"true\"] } }"),
            (ritual::EXPANSION, "{}"),
            (ritual::GATHER, "{}"),
            (ritual::GROUP, "{}"),
            (ritual::ACKNOWLEDGE, "{}"),
            (ritual::ALCOVE, "{ hole = { outcomes = [] } }"),
            (ritual::CONTRACT, "{ outcomes = [], result = \"only\" }"),
        ],
        &[ritual::NAME, ritual::ENTRIES],
        |entries| document_kind(&format!("[ritual]\n{}\n", lines(entries))),
    );
}

#[test]
fn the_composition_tables_claim_exactly_their_declared_keys() {
    use crate::vocabulary::ritual_document::{
        alcove, alcove_input, alcove_output, contract, contract_input, contract_output,
    };
    closed_table(
        "[ritual.alcove.<name>]",
        alcove::KEYS,
        &[
            (alcove::WHEN, "{ producer = \"only\", outcome = \"x\" }"),
            (alcove::AFTER, "[\"only\"]"),
            (alcove::INPUT, "{}"),
            (alcove::OUTPUT, "{}"),
            (alcove::OUTCOMES, "[]"),
        ],
        &[alcove::OUTCOMES],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.alcove.hole]\n{}\n",
                lines(entries)
            ))
        },
    );
    closed_table(
        "alcove input",
        alcove_input::KEYS,
        &[
            (alcove_input::KIND, "\"tree\""),
            (alcove_input::FROM, "\"only.out\""),
        ],
        &[alcove_input::KIND, alcove_input::FROM],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.alcove.hole]\noutcomes = []\ninput.x = {{ {} }}\n",
                inline(entries)
            ))
        },
    );
    closed_table(
        "alcove output",
        alcove_output::KEYS,
        &[
            (alcove_output::KIND, "\"json\""),
            (alcove_output::SHAPE, "{ type = \"boolean\" }"),
        ],
        &[alcove_output::KIND],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.alcove.hole]\noutcomes = []\noutput.x = {{ {} }}\n",
                inline(entries)
            ))
        },
    );
    closed_table(
        "[ritual.contract]",
        contract::KEYS,
        &[
            (contract::INPUT, "{}"),
            (contract::OUTPUT, "{}"),
            (contract::OUTCOMES, "[]"),
            (contract::RESULT, "\"only\""),
        ],
        &[contract::OUTCOMES, contract::RESULT],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.contract]\n{}\n",
                lines(entries)
            ))
        },
    );
    closed_table(
        "contract input",
        contract_input::KEYS,
        &[
            (contract_input::KIND, "\"tree\""),
            (contract_input::STANDALONE, "\"project.capture\""),
        ],
        &[contract_input::KIND, contract_input::STANDALONE],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.contract]\noutcomes = []\nresult = \"only\"\ninput.x = {{ {} }}\n",
                inline(entries)
            ))
        },
    );
    closed_table(
        "contract output",
        contract_output::KEYS,
        &[
            (contract_output::KIND, "\"json\""),
            (contract_output::SHAPE, "{ type = \"boolean\" }"),
            (contract_output::FROM, "\"only.out\""),
        ],
        &[contract_output::KIND, contract_output::FROM],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.contract]\noutcomes = []\nresult = \"only\"\noutput.x = {{ {} }}\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn a_runtime_definition_claims_exactly_its_declared_keys() {
    closed_table(
        "[ritual.runtime.<name>]",
        runtime::KEYS,
        &[
            (runtime::CAPABILITIES, "[]"),
            (runtime::ENV, "{ TOKEN = \"v\" }"),
            (runtime::SECRETS, "[]"),
            (runtime::SOURCE, "{}"),
            (runtime::NAME_SERVICE, "\"realization\""),
        ],
        &[],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.runtime.probe]\n{}\n",
                lines(entries)
            ))
        },
    );
}

#[test]
fn a_secret_requirement_claims_exactly_its_declared_keys() {
    closed_table(
        "runtime secrets entry",
        secret::KEYS,
        &[
            (secret::REFERENCE, "\"token\""),
            (secret::ENV, "\"TOKEN\""),
            (secret::FILE, "\"token\""),
        ],
        &[secret::REFERENCE, secret::ENV],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.runtime.probe]\ncapabilities = []\nsecrets = [{{ {} }}]\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn a_runtime_source_claims_exactly_its_declared_tags() {
    closed_table(
        "runtime source",
        source_tag::KEYS,
        &[
            (source_tag::OCI, "\"registry.example.com/image:tag\""),
            (source_tag::NIX, "\"nixpkgs#hello\""),
        ],
        &[],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.runtime.probe]\ncapabilities = []\nsource = {{ {} }}\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn a_nix_package_set_claims_exactly_its_declared_keys() {
    closed_table(
        "nix package set",
        nix_package_set::KEYS,
        &[
            (
                nix_package_set::NIXPKGS,
                "\"478c8314389ef60a6286b825d8ab363ab62f73bd\"",
            ),
            (nix_package_set::PACKAGES, "[\"coreutils\"]"),
        ],
        &[nix_package_set::NIXPKGS, nix_package_set::PACKAGES],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.runtime.probe]\ncapabilities = []\nsource = {{ nix = {{ {} }} }}\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn a_summon_claims_exactly_its_declared_keys() {
    closed_table(
        "[ritual.summon.<name>]",
        summon::KEYS,
        &[
            (summon::COMMAND, "[\"true\"]"),
            (summon::CAPTURE, "{ source = \"src/\" }"),
            (
                summon::PUBLISH,
                "{ from = \"only.out\", destination = \"published/\" }",
            ),
            (summon::REUSE, "\"never\""),
            (summon::AMBIGUOUS_RETRY, "\"never\""),
            (
                summon::RETRY,
                "{ on = { kind = \"timed_out\" }, attempts = 2 }",
            ),
            (summon::RUNTIME, "\"local\""),
            (summon::TIMEOUT, "\"30s\""),
            (summon::SCRATCH, "\"1GiB\""),
            (summon::IDENTITY, "\"root\""),
            (summon::STDIN, "{ from = \"only.out\" }"),
            (summon::DIAGNOSTIC_CAPTURE, "\"never\""),
            (summon::CAPABILITIES, "[]"),
            (summon::INPUT, "[]"),
            (summon::BINDING, "[]"),
            (summon::SLOTS, "{}"),
            (summon::AFTER, "[]"),
            (summon::WHEN, "{ producer = \"only\", outcome = \"done\" }"),
            (
                summon::AGAIN,
                "{ producer = \"only\", outcome = \"again\" }",
            ),
            (summon::MAX_VISITS, "{ from = \"invocation.rounds\" }"),
            (
                summon::STATE,
                "{ plan = { kind = \"tree\", initial = \"only.out\", previous = \"only.out\" } }",
            ),
            (summon::OUTCOMES, "{ done = { exit = [0] } }"),
        ],
        &[summon::COMMAND],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.summon.probe]\n{}\n",
                lines(entries)
            ))
        },
    );
}

#[test]
fn a_retry_policy_claims_exactly_its_declared_keys() {
    closed_table(
        "summon retry",
        retry::KEYS,
        &[
            (retry::ON, "{ kind = \"timed_out\" }"),
            (retry::ATTEMPTS, "2"),
            (retry::DELAY, "\"30s\""),
        ],
        &[retry::ON, retry::ATTEMPTS],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}retry = {{ {} }}\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn a_binding_entry_claims_exactly_its_declared_keys() {
    closed_table(
        "summon binding entry",
        binding::KEYS,
        &[
            (binding::KIND, "\"cache\""),
            (binding::PATH, "\"/held\""),
            (binding::NAME, "\"held\""),
        ],
        &[binding::KIND, binding::PATH, binding::NAME],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}binding = [{{ {} }}]\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn an_input_entry_claims_exactly_its_declared_keys() {
    closed_table(
        "summon input entry",
        input::KEYS,
        &[
            (input::FROM, "\"other.out\""),
            (input::EVIDENCE_FROM, "\"other.out\""),
            (input::TARGET, "\"/in\""),
            (input::ENV, "\"MODEL_TIER\""),
            (input::ACCESS, "\"read\""),
            (input::OPTIONAL, "true"),
            (input::WHEN, "{ producer = \"other\", outcome = \"yes\" }"),
        ],
        &[input::FROM, input::TARGET, input::ACCESS],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}input = [{{ {} }}]\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn a_stdin_declaration_claims_exactly_its_declared_keys() {
    closed_table(
        "summon stdin",
        stdin::KEYS,
        &[
            (stdin::FROM, "\"other.out\""),
            (stdin::EVIDENCE_FROM, "\"other.out\""),
        ],
        &[stdin::FROM],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}stdin = {{ {} }}\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn a_summon_slot_claims_exactly_its_declared_keys() {
    closed_table(
        "summon slot",
        summon_slot::KEYS,
        &[
            (summon_slot::PATH, "\"/out\""),
            (summon_slot::STREAM, "\"stdout\""),
            (summon_slot::LIMIT, "\"1KiB\""),
            (summon_slot::KIND, "\"file\""),
            (summon_slot::SHAPE, "{ type = \"boolean\" }"),
        ],
        &[summon_slot::PATH, summon_slot::KIND],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}slots.out = {{ {} }}\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn a_gather_slot_claims_exactly_its_declared_keys() {
    closed_table(
        "gather slot",
        gather_slot::KEYS,
        &[
            (gather_slot::PATH, "\"/out\""),
            (gather_slot::KIND, "\"collection\""),
        ],
        &[gather_slot::KIND],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.gather.g]\nexpansion = \"e\"\nmember-slot = \"m\"\nslots.population = {{ {} }}\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn a_capture_summon_claims_exactly_its_declared_keys() {
    closed_table(
        "capture summon",
        capture_summon::KEYS,
        &[
            (capture_summon::SOURCE, "\"external/\""),
            (capture_summon::INCLUDE, "[\"external/reports\"]"),
            (capture_summon::EXCLUDE, "[\"external/scratch\"]"),
        ],
        &[capture_summon::SOURCE],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.summon.bound]\nslots.taken = {{ kind = \"tree\" }}\ncapture = {{ {} }}\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn a_publish_summon_claims_exactly_its_declared_keys() {
    closed_table(
        "publish summon",
        publish_summon::KEYS,
        &[
            (publish_summon::FROM, "\"only.out\""),
            (publish_summon::DESTINATION, "\"published/\""),
            (publish_summon::MODE, "\"merge\""),
            (publish_summon::BASE, "\"project.capture\""),
        ],
        &[publish_summon::FROM, publish_summon::DESTINATION],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.summon.bound]\npublish = {{ {} }}\n",
                inline(entries)
            ))
        },
    );
}

#[test]
fn an_expansion_site_claims_exactly_its_declared_keys() {
    closed_table(
        "[ritual.expansion.<name>]",
        expansion::KEYS,
        &[
            (expansion::TEMPLATE, "\"only\""),
            (expansion::COLLECTION, "\"only.out\""),
            (expansion::KEY, "\"member\""),
        ],
        &[expansion::TEMPLATE, expansion::COLLECTION, expansion::KEY],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.expansion.e]\n{}\n",
                lines(entries)
            ))
        },
    );
}

#[test]
fn a_gather_claims_exactly_its_declared_keys() {
    closed_table(
        "[ritual.gather.<name>]",
        gather::KEYS,
        &[
            (gather::EXPANSION, "\"e\""),
            (gather::MEMBER_SLOT, "\"m\""),
            (gather::SLOTS, "{ population = { kind = \"collection\" } }"),
        ],
        &[gather::EXPANSION, gather::MEMBER_SLOT, gather::SLOTS],
        |entries| {
            document_kind(&format!(
                "{CONSTRUCT_BASE}[ritual.gather.g]\n{}\n",
                lines(entries)
            ))
        },
    );
}

/// The open levels of the surface are open on purpose: an authored name is not
/// a key of this grammar, so nothing there can be enumerated and nothing there
/// is refused as unknown. `entries()` never claims a key, so `finish()` could
/// not refuse one even if the grammar tried to name them.
#[test]
fn the_open_levels_admit_any_authored_name() {
    let cases = [
        (
            "the Runtime name level",
            format!("{CONSTRUCT_BASE}[ritual.runtime.{UNDECLARED}]\ncapabilities = []\n"),
        ),
        (
            "the Summon name level",
            format!("{CONSTRUCT_BASE}[ritual.summon.{UNDECLARED}]\ncommand = [\"true\"]\n"),
        ),
        (
            "a Runtime's env",
            format!(
                "{CONSTRUCT_BASE}[ritual.runtime.probe]\ncapabilities = []\nenv = {{ GIWRI_PROBE = \"v\" }}\n"
            ),
        ),
        (
            "a Summon's slots",
            format!(
                "{CONSTRUCT_BASE}slots.{UNDECLARED} = {{ path = \"/out\", kind = \"file\" }}\n"
            ),
        ),
    ];
    for (level, text) in cases {
        assert_eq!(
            document_kind(&text),
            None,
            "{level} refused an authored name"
        );
    }
}

#[test]
fn a_cache_binding_names_the_cache_it_selects() {
    let parsed = summon(concat!(
        "binding = [\n",
        "  { kind = \"create\", path = \"/out/\" },\n",
        "  { kind = \"cache\", name = \"cargo-target\", path = \"/cache/target\" },\n",
        "]\n"
    ))
    .unwrap();
    assert_eq!(parsed.bindings[0].cache, None);
    assert_eq!(parsed.bindings[1].kind, BindingKind::Cache);
    assert_eq!(
        parsed.bindings[1].cache,
        Some(crate::CacheName::new("cargo-target").unwrap())
    );
    assert_eq!(parsed.bindings[1].path.as_node(), "/cache/target");
    assert_eq!(BindingKind::of_keyword("cache"), Some(BindingKind::Cache));
    assert_eq!(BindingKind::Cache.to_string(), "cache");
}

#[test]
fn a_cache_binding_without_a_valid_unique_name_is_refused() {
    assert_eq!(
        kind_of("binding = [{ kind = \"cache\", path = \"/c\" }]\n"),
        DefinitionErrorKind::MissingKey,
        "a cache binding names its cache"
    );
    assert_eq!(
        kind_of("binding = [{ kind = \"cache\", name = \"a/b\", path = \"/c\" }]\n"),
        DefinitionErrorKind::InvalidCacheName(crate::CacheNameError::PathSeparator)
    );
    assert_eq!(
        kind_of("binding = [{ kind = \"cache\", name = \"..\", path = \"/c\" }]\n"),
        DefinitionErrorKind::InvalidCacheName(crate::CacheNameError::Name(
            NameError::DottedSeparator
        ))
    );
    assert_eq!(
        kind_of("binding = [{ kind = \"create\", name = \"x\", path = \"/c\" }]\n"),
        DefinitionErrorKind::UnknownKey("name".to_owned()),
        "only a cache binding names a cache"
    );
    assert_eq!(
        kind_of(concat!(
            "binding = [\n",
            "  { kind = \"cache\", name = \"same\", path = \"/c1\" },\n",
            "  { kind = \"cache\", name = \"same\", path = \"/c2\" },\n",
            "]\n"
        )),
        DefinitionErrorKind::DuplicateCacheName("same".to_owned())
    );
    let error = summon(concat!(
        "binding = [\n",
        "  { kind = \"cache\", name = \"same\", path = \"/c1\" },\n",
        "  { kind = \"cache\", name = \"same\", path = \"/c2\" },\n",
        "]\n"
    ))
    .unwrap_err();
    assert!(error.to_string().contains("'same'"), "{error}");
}
