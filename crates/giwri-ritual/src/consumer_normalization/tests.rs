//! The consumer-declared normalized-definition identity: invariant under
//! every representation choice the surface declares non-semantic, and
//! sensitive to every authored change.

use crate::{DocumentIdentity, normalized_consumer_ritual_record};
use giwri_domain::DigestDomain;
use giwri_grammar::ConsumerRitualDocument;

/// One document that spells every member the record has, so each record
/// branch is reached. It only has to parse: identity is taken before graph
/// validation.
const KITCHEN: &str = r#"giwri_schema = "0.6.0"

[ritual]
name = "kitchen"
entries = ["fetch", "seed"]
default-runtime = "local"
diagnostic_capture = "retain"

[ritual.runtime.local]
capabilities = []

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 5 }
default = 3

[ritual.summon.seed]
capture = { source = "src", include = ["a", "b"] }
slots.tree = { kind = "tree" }

[ritual.summon.release]
publish = { from = "fetch.out", destination = "released/out" }

[ritual.summon.fetch]
command = ["make", "fetch", "--all"]
reuse = "never"
ambiguous_retry = "unsafe"
runtime = "local"
timeout = "15m"
diagnostic_capture = "discard"
input = [
  { from = "seed.tree", target = "/in/src", access = "read" },
  { from = "invocation.rounds", env = "ROUNDS" },
  { evidence-from = "seed.tree", target = "/in/evidence", access = "read", optional = true },
  { from = "gate.notes", target = "/in/notes", access = "read", optional = false },
  { from = "gate.notes", target = "/in/guarded", access = "read", when = { producer = "gate", outcome = "done" } },
]
stdin = { from = "invocation.rounds" }
when = { all = [
  { producer = "seed", disposition = "resolved" },
  { any = [
    { producer = "gate", outcome = "done" },
    { exhausted = "loop" },
    { value = "gate.verdict.score", ge = 3 },
    { value = "gate.verdict.tag", in = ["a", "b"] },
    { producer = "gate", disposition = "contract_failed", detail = { code = "slot_missing", slot = "notes" } },
    { producer = "gate", disposition = "execution_failed", attempt = { kind = "exited", exit_code = 2 } },
  ] },
] }
after = ["seed", "gate"]
binding = [{ kind = "create", path = "/out/" }, { kind = "create", path = "/tmp/" }]
slots.out = { path = "/out/out", kind = "file" }

[ritual.summon.loop]
command = ["true"]
max_visits = { from = "invocation.rounds" }
again = { producer = "gate", outcome = "revise" }
state.plan = { kind = "json", shape = { type = "string", max_bytes = 64 }, initial = "invocation.rounds", previous = "gate.verdict" }
state.tree = { kind = "tree", initial = "seed.tree", previous = "loop.tree" }
slots.tree = { path = "/out/tree", kind = "tree" }

[ritual.summon.gate]
command = ["true"]
slots.notes = { path = "/out/notes", kind = "file" }
slots.verdict = { path = "/out/verdict.json", kind = "json" }
outcomes.done = { exit = [0, 3] }
outcomes.revise = { exit = 10, slots = ["notes", "verdict"] }
outcomes.scored = { value = "verdict.score", ge = 5 }

[ritual.summon.empty_gate]
command = ["true"]
outcomes = {}

[ritual.summon.unit]
command = ["true"]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }

[ritual.summon.e2e]
command = ["true"]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }

[ritual.group.suite]
members = ["unit", "e2e"]
fail-fast = { stop-on = ["fail", { disposition = "execution_failed" }], tolerate = 1 }
outcomes.pass = { all = "pass" }
outcomes.some = { any = ["pass"] }
outcomes.most = { at-least = "50%", of = ["pass"] }
outcomes.few = { fewer-than = 2, of = "pass" }
outcomes.none = "vacuous"
outcomes.fail = "stopped"

[ritual.group.loose]
members = ["unit"]
fail-fast = { stop-on = "fail" }
outcomes.pass = { all = "pass" }

[ritual.summon.split]
command = ["true"]
slots.groups = { path = "/out/groups.json", kind = "collection" }

[ritual.expansion.reviews]
template = "review"
collection = "split.groups"
key = "id"

[ritual.summon.review]
command = ["true"]
input = [{ from = "expansion.item", target = "/in/item.json", access = "read" }]
slots.notes = { path = "/out/notes.json", kind = "json" }

[ritual.gather.results]
expansion = "reviews"
member-slot = "notes"
slots.population = { kind = "collection" }
outcomes.approved = { all = { disposition = "resolved" } }

[ritual.gather.plain]
expansion = "reviews"
member-slot = "notes"
slots.population = { kind = "collection" }

[ritual.acknowledge]
fetch = { unhandled_failure = ["execution_failed", "contract_failed"] }
loop = { unhandled_exhaustion = true }
"#;

fn digest(text: &str) -> giwri_domain::ContentDigest {
    DocumentIdentity::compute(text)
        .unwrap_or_else(|error| panic!("{error}\n{text}"))
        .0
        .normalized_definition()
}

fn replaced(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "the fixture spells {from:?}");
    text.replacen(from, to, 1)
}

#[test]
fn the_kitchen_fixture_parses_and_records_every_declared_construct() {
    let document = ConsumerRitualDocument::parse(KITCHEN).unwrap();
    let record = normalized_consumer_ritual_record(document.ritual(), &document.schemas).unwrap();
    let rendered = String::from_utf8(record.to_canonical_bytes()).unwrap();
    for key in [
        "\"schema\":1",
        "\"ritual_schema\":\"0.4.0\"",
        "\"acknowledge\"",
        "\"group\"",
        "\"gather\"",
        "\"expansion\"",
        "\"state\"",
        "\"again\"",
        "\"max_visits\"",
        "\"outcomes\":{}",
        "\"optional\":false",
        "\"fail-fast\"",
        "\"tolerate\":1",
        "\"at-least\":\"50%\"",
        "\"vacuous\"",
        "\"stopped\"",
        "\"capture\"",
        "\"publish\"",
        "\"stdin\"",
        "\"evidence-from\"",
        "\"env\":\"ROUNDS\"",
    ] {
        assert!(rendered.contains(key), "{key} missing from {rendered}");
    }
}

#[test]
fn a_namespace_root_declaration_changes_the_normalized_ritual_identity() {
    let user = ConsumerRitualDocument::parse(KITCHEN).unwrap();
    let root_text = replaced(
        KITCHEN,
        "command = [\"true\"]",
        "command = [\"true\"]\nidentity = \"root\"",
    );
    let root = ConsumerRitualDocument::parse(&root_text).unwrap();
    let user_record = normalized_consumer_ritual_record(user.ritual(), &user.schemas).unwrap();
    let root_record = normalized_consumer_ritual_record(root.ritual(), &root.schemas).unwrap();
    assert_ne!(user_record, root_record);
    assert!(
        String::from_utf8(root_record.to_canonical_bytes())
            .unwrap()
            .contains("\"identity\":\"root\"")
    );
}

/// Formatting, comments, table spelling, key order, and the order of every
/// set-valued list change the snapshot and nothing else.
#[test]
fn representation_choices_change_the_snapshot_but_not_the_normalized_definition() {
    let baseline = DocumentIdentity::compute(KITCHEN).unwrap().0;
    let restyled = [
        // A comment and blank lines.
        replaced(KITCHEN, "[ritual]\n", "# the bones remember\n\n[ritual]\n\n"),
        // Key order inside a table.
        replaced(
            KITCHEN,
            "name = \"kitchen\"\nentries = [\"fetch\", \"seed\"]\n",
            "entries = [\"fetch\", \"seed\"]\nname = \"kitchen\"\n",
        ),
        // Entries are a set.
        replaced(KITCHEN, "entries = [\"fetch\", \"seed\"]", "entries = [\"seed\", \"fetch\", \"seed\"]"),
        // Inputs are a set.
        replaced(
            KITCHEN,
            "  { from = \"seed.tree\", target = \"/in/src\", access = \"read\" },\n  { from = \"invocation.rounds\", env = \"ROUNDS\" },\n",
            "  { from = \"invocation.rounds\", env = \"ROUNDS\" },\n  { from = \"seed.tree\", target = \"/in/src\", access = \"read\" },\n",
        ),
        // `after`, `any` alternatives, `all` conjuncts, `in` values, exit codes and gate slots are sets.
        replaced(KITCHEN, "after = [\"seed\", \"gate\"]", "after = [\"gate\", \"seed\"]"),
        replaced(
            KITCHEN,
            "    { producer = \"gate\", outcome = \"done\" },\n    { exhausted = \"loop\" },\n",
            "    { exhausted = \"loop\" },\n    { producer = \"gate\", outcome = \"done\" },\n",
        ),
        replaced(KITCHEN, "in = [\"a\", \"b\"]", "in = [\"b\", \"a\"]"),
        replaced(KITCHEN, "exit = [0, 3]", "exit = [3, 0]"),
        replaced(KITCHEN, "slots = [\"notes\", \"verdict\"]", "slots = [\"verdict\", \"notes\"]"),
        // Group members, criteria, bindings, capture includes and acknowledgement qualifiers are sets.
        replaced(KITCHEN, "members = [\"unit\", \"e2e\"]", "members = [\"e2e\", \"unit\"]"),
        replaced(
            KITCHEN,
            "stop-on = [\"fail\", { disposition = \"execution_failed\" }]",
            "stop-on = [{ disposition = \"execution_failed\" }, \"fail\"]",
        ),
        replaced(
            KITCHEN,
            "binding = [{ kind = \"create\", path = \"/out/\" }, { kind = \"create\", path = \"/tmp/\" }]",
            "binding = [{ kind = \"create\", path = \"/tmp/\" }, { kind = \"create\", path = \"/out/\" }]",
        ),
        replaced(KITCHEN, "include = [\"a\", \"b\"]", "include = [\"b\", \"a\"]"),
        replaced(
            KITCHEN,
            "unhandled_failure = [\"execution_failed\", \"contract_failed\"]",
            "unhandled_failure = [\"contract_failed\", \"execution_failed\"]",
        ),
        // An inline table spelled as a dotted key, and a criterion of one atom spelled as a list.
        replaced(
            KITCHEN,
            "slots.out = { path = \"/out/out\", kind = \"file\" }",
            "[ritual.summon.fetch.slots.out]\npath = \"/out/out\"\nkind = \"file\"",
        ),
        replaced(KITCHEN, "outcomes.pass = { all = \"pass\" }\noutcomes.some", "outcomes.pass = { all = [\"pass\"] }\noutcomes.some"),
        // Whole tables in another order.
        replaced(
            KITCHEN,
            "[ritual.summon.unit]\ncommand = [\"true\"]\noutcomes.pass = { exit = 0 }\noutcomes.fail = { exit = 1 }\n\n[ritual.summon.e2e]",
            "[ritual.summon.e2e]",
        )
        .replacen(
            "[ritual.group.suite]",
            "[ritual.summon.unit]\ncommand = [\"true\"]\noutcomes.fail = { exit = 1 }\noutcomes.pass = { exit = 0 }\n\n[ritual.group.suite]",
            1,
        ),
    ];
    for text in &restyled {
        let identity = DocumentIdentity::compute(text).unwrap().0;
        assert_eq!(
            identity.normalized_definition(),
            baseline.normalized_definition(),
            "a representation choice moved the identity:\n{text}"
        );
    }
    let commented = &restyled[0];
    assert_ne!(
        DocumentIdentity::compute(commented)
            .unwrap()
            .0
            .definition_text(),
        baseline.definition_text()
    );
    assert_eq!(
        baseline.normalized_definition().domain(),
        DigestDomain::NormalizedDefinition
    );
}

/// One authored change per entry, each to a different member.
const SEMANTIC_EDITS: &[(&str, &str)] = &[
    ("name = \"kitchen\"", "name = \"pantry\""),
    ("entries = [\"fetch\", \"seed\"]", "entries = [\"fetch\"]"),
    (
        "diagnostic_capture = \"retain\"",
        "diagnostic_capture = \"discard\"",
    ),
    ("default = 3", "default = 4"),
    ("capabilities = []", "capabilities = [\"network\"]"),
    ("include = [\"a\", \"b\"]", "include = [\"a\"]"),
    (
        "destination = \"released/out\"",
        "destination = \"released/other\"",
    ),
    (
        "[\"make\", \"fetch\", \"--all\"]",
        "[\"make\", \"--all\", \"fetch\"]",
    ),
    ("reuse = \"never\"", "reuse = \"exact\""),
    ("ambiguous_retry = \"unsafe\"", "ambiguous_retry = \"safe\""),
    ("timeout = \"15m\"", "timeout = \"16m\""),
    ("target = \"/in/src\"", "target = \"/in/source\""),
    ("env = \"ROUNDS\"", "env = \"COUNT\""),
    ("access = \"read\", optional = true", "access = \"read\""),
    ("access = \"read\", optional = false", "access = \"read\""),
    (
        "when = { producer = \"gate\", outcome = \"done\" } }",
        "when = { producer = \"gate\", outcome = \"revise\" } }",
    ),
    ("stdin = { from = \"invocation.rounds\" }\n", ""),
    (
        "{ producer = \"seed\", disposition = \"resolved\" }",
        "{ producer = \"seed\", disposition = \"execution_failed\" }",
    ),
    ("ge = 3", "ge = 4"),
    ("ge = 3", "gt = 3"),
    ("in = [\"a\", \"b\"]", "in = [\"a\"]"),
    ("slot = \"notes\"", "slot = \"verdict\""),
    ("exit_code = 2", "exit_code = 3"),
    ("{ exhausted = \"loop\" }", "{ exhausted = \"fetch\" }"),
    ("after = [\"seed\", \"gate\"]", "after = [\"seed\"]"),
    (
        "again = { producer = \"gate\", outcome = \"revise\" }",
        "again = { producer = \"gate\", outcome = \"done\" }",
    ),
    ("max_visits = { from = \"invocation.rounds\" }\n", ""),
    ("previous = \"gate.verdict\"", "previous = \"loop.plan\""),
    ("max_bytes = 64", "max_bytes = 65"),
    ("exit = [0, 3]", "exit = [0]"),
    ("slots = [\"notes\", \"verdict\"]", "slots = [\"notes\"]"),
    (
        "value = \"verdict.score\", ge = 5",
        "value = \"verdict.other\", ge = 5",
    ),
    ("outcomes = {}\n", ""),
    ("members = [\"unit\", \"e2e\"]", "members = [\"unit\"]"),
    ("tolerate = 1", "tolerate = 2"),
    (", tolerate = 1", ""),
    (
        "{ disposition = \"execution_failed\" }]",
        "{ disposition = \"contract_failed\" }]",
    ),
    ("at-least = \"50%\"", "at-least = \"50.0%\""),
    ("fewer-than = 2", "fewer-than = 3"),
    ("outcomes.none = \"vacuous\"", "outcomes.none = \"stopped\""),
    (
        "outcomes.some = { any = [\"pass\"] }",
        "outcomes.some = { all = [\"pass\"] }",
    ),
    ("key = \"id\"", "key = \"key\""),
    (
        "collection = \"split.groups\"",
        "collection = \"split.other\"",
    ),
    (
        "member-slot = \"notes\"\nslots.population = { kind = \"collection\" }\noutcomes",
        "member-slot = \"other\"\nslots.population = { kind = \"collection\" }\noutcomes",
    ),
    (
        "outcomes.approved = { all = { disposition = \"resolved\" } }\n",
        "",
    ),
    ("loop = { unhandled_exhaustion = true }\n", ""),
    (
        "[\"execution_failed\", \"contract_failed\"]",
        "[\"execution_failed\"]",
    ),
    (
        "kind = \"file\" }\n\n[ritual.summon.loop]",
        "kind = \"tree\" }\n\n[ritual.summon.loop]",
    ),
];

/// Every authored change to the `[ritual]` domain is a new identity.
#[test]
fn every_semantic_edit_changes_the_normalized_definition() {
    let baseline = digest(KITCHEN);
    let edits = SEMANTIC_EDITS;
    for (from, to) in edits.iter().copied() {
        let edited = replaced(KITCHEN, from, to);
        assert_ne!(
            digest(&edited),
            baseline,
            "editing {from:?} to {to:?} kept the identity"
        );
    }
}

/// The fault overlay and metadata are their own domains (DB-INV-02,
/// DB-INV-04).
#[test]
fn the_fault_overlay_and_metadata_do_not_reach_the_definition_identity() {
    let other_domains = format!(
        "{KITCHEN}\n[metadata]\nnote = \"x\"\n\n[fault_overlay]\nroot_seed = \"b7f2\"\nderivation = \"giwri-fault-prng-v1\"\n[[fault_overlay.rule]]\ntarget = \"fetch\"\nfamily = \"process-kill\"\nprobability = 0.5\n"
    );
    let (identity, _) = DocumentIdentity::compute(&other_domains).unwrap();
    assert_eq!(identity.normalized_definition(), digest(KITCHEN));
    assert!(identity.normalized_fault_overlay().is_some());
    assert!(identity.normalized_run_metadata().is_some());
}

/// A count threshold has no canonical form beyond ±(2^53 − 1); the record is
/// refused at the value rather than given a rounded identity.
#[test]
fn an_unrepresentable_count_threshold_is_refused_and_located() {
    for (from, to, location) in [
        (
            "tolerate = 1",
            "tolerate = 9007199254740993",
            "ritual.group.suite.fail-fast.tolerate",
        ),
        (
            "fewer-than = 2",
            "fewer-than = 9007199254740993",
            "ritual.group.suite.outcomes.few.fewer-than",
        ),
        (
            "at-least = \"50%\"",
            "at-least = 9007199254740993",
            "ritual.group.suite.outcomes.most.at-least",
        ),
    ] {
        let text = replaced(KITCHEN, from, to);
        let document = ConsumerRitualDocument::parse(&text).unwrap();
        let refused =
            normalized_consumer_ritual_record(document.ritual(), &document.schemas).unwrap_err();
        assert_eq!(refused.location(), location);
        assert!(matches!(
            DocumentIdentity::compute(&text),
            Err(crate::IdentityError::Normalization(_))
        ));
    }
    let gathered = replaced(
        KITCHEN,
        "outcomes.approved = { all = { disposition = \"resolved\" } }",
        "outcomes.approved = { at-least = 9007199254740993, of = \"approve\" }",
    );
    let document = ConsumerRitualDocument::parse(&gathered).unwrap();
    assert_eq!(
        normalized_consumer_ritual_record(document.ritual(), &document.schemas)
            .unwrap_err()
            .location(),
        "ritual.gather.results.outcomes.approved.at-least"
    );
}

/// A layout snapshot: these bytes change only when the 0.6 record layout
/// deliberately changes, and regenerating the digest is that decision.
#[test]
fn the_kitchen_fixture_pins_the_consumer_record_layout() {
    assert_eq!(
        digest(KITCHEN).to_string(),
        "normalized-definition:b3:bde98eff910a29fcbab6fcafbdf3d8f17cb22022eb57f0f3c2d1afa0e81e013b"
    );
}

/// A cache binding records the cache it names, and its name is authored
/// meaning: two documents that differ only in it are two definitions. Every
/// other binding records exactly the two members it always did.
#[test]
fn a_cache_binding_records_its_name_and_no_other_binding_gains_one() {
    let cached = replaced(
        KITCHEN,
        "binding = [{ kind = \"create\", path = \"/out/\" }, { kind = \"create\", path = \"/tmp/\" }]",
        "binding = [{ kind = \"create\", path = \"/out/\" }, { kind = \"cache\", name = \"cargo\", path = \"/tmp/\" }]",
    );
    let document = ConsumerRitualDocument::parse(&cached).unwrap();
    let record = normalized_consumer_ritual_record(document.ritual(), &document.schemas).unwrap();
    let rendered = String::from_utf8(record.to_canonical_bytes()).unwrap();
    assert!(
        rendered.contains("{\"kind\":\"cache\",\"name\":\"cargo\",\"path\":\"/tmp/\"}"),
        "{rendered}"
    );
    assert!(
        rendered.contains("{\"kind\":\"create\",\"path\":\"/out/\"}"),
        "{rendered}"
    );
    let renamed = replaced(&cached, "name = \"cargo\"", "name = \"npm\"");
    assert_ne!(digest(&cached), digest(&renamed));
    assert_ne!(digest(&cached), digest(KITCHEN));
}
