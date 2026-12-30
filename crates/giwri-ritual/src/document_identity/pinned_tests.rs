//! Composition adds members to the normalized record only when a document
//! declares them: every identity of a document that declares none is
//! byte-identical to the one it had before composition existed.

use super::*;

/// Every shipped example, by directory.
const SHIPPED: &[(&str, &str)] = &[
    (
        "boundary-summons",
        include_str!("../../../../examples/boundary-summons/ritual.toml"),
    ),
    (
        "bounded-review",
        include_str!("../../../../examples/bounded-review/ritual.toml"),
    ),
    (
        "feature-loop",
        include_str!("../../../../examples/feature-loop/ritual.toml"),
    ),
    (
        "hermetic-hello",
        include_str!("../../../../examples/hermetic-hello/ritual.toml"),
    ),
    (
        "least-authority",
        include_str!("../../../../examples/least-authority/ritual.toml"),
    ),
    (
        "secret-delivery",
        include_str!("../../../../examples/secret-delivery/ritual.toml"),
    ),
    ("worked-example", giwri_grammar::WORKED_EXAMPLE),
];

/// The normalized definitions of [`SHIPPED`] before composition existed,
/// pinned at 993146bf. `feature-loop` was pinned again when its text changed
/// to fan its code reviews out and to approve when there are none,
/// `worked-example` when its file slots moved inside the directories it binds,
/// and `least-authority` when its networked steps declared `ambiguous_retry`.
const PINNED: &[(&str, &str)] = &[
    (
        "boundary-summons",
        "normalized-definition:b3:af3abcf2df95a882b2050ab18b17bf4fee1446b7e9067a53aa46fec7167ea570",
    ),
    (
        "bounded-review",
        "normalized-definition:b3:bd7c754a667f299baf26ef78c54225f1dcf8626ba65884fa110cf7446a44a75a",
    ),
    (
        "feature-loop",
        "normalized-definition:b3:6b4daf9f23dcbd5634b77a88046256a646153ddcb13e34597ec03a19f9ac6745",
    ),
    (
        "hermetic-hello",
        "normalized-definition:b3:8aa10074dc8d7f2b6f7e638d58d2a325786c0511099af89d3880a42eecc00e65",
    ),
    (
        "least-authority",
        "normalized-definition:b3:f01e49029b11e1dbf0dd215b1db772db91a5bb6d065356e0198f1548a0e74623",
    ),
    (
        "secret-delivery",
        "normalized-definition:b3:daea4f7561a391fb2228d84637b336b13414793ec39e71504a40d1951504a3a4",
    ),
    (
        "worked-example",
        "normalized-definition:b3:80b5640fef32d260d827c4b8624d6e3bcc27c402f737d916a70fd5a974feb45d",
    ),
];

#[test]
fn every_shipped_identity_is_byte_identical() {
    assert_eq!(SHIPPED.len(), PINNED.len());
    for ((name, text), (pinned_name, pinned)) in SHIPPED.iter().zip(PINNED) {
        assert_eq!(name, pinned_name);
        let (identity, _) = DocumentIdentity::compute(text).unwrap();
        assert_eq!(
            identity.normalized_definition().to_string(),
            *pinned,
            "{name}"
        );
    }
}

const PARENT: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"p\"\nentries = [\"a\"]\n",
    "[ritual.summon.a]\ncommand = [\"true\"]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.work = { path = \"/out/work\", kind = \"tree\" }\n",
    "[ritual.alcove.build]\n",
    "input.source = { kind = \"tree\", from = \"a.work\" }\n",
    "output.log = { kind = \"json\", shape = { type = \"boolean\" } }\n",
    "outcomes = [\"pass\"]\n",
);

const FILL: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"f\"\nentries = [\"c\"]\n",
    "[ritual.summon.c]\ncommand = [\"true\"]\n",
    "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }]\n",
    "slots.log = { stream = \"stderr\", kind = \"file\" }\n",
    "[ritual.contract]\n",
    "input.source = { kind = \"tree\", standalone = \"project.capture\" }\n",
    "output.log = { kind = \"file\", from = \"c.log\" }\n",
    "outcomes = []\n",
    "result = \"c\"\n",
);

fn digest(text: &str) -> ContentDigest {
    DocumentIdentity::compute(text)
        .unwrap()
        .0
        .normalized_definition()
}

#[test]
fn an_alcove_is_part_of_the_parent_identity() {
    let base = digest(PARENT);
    let added = format!("{PARENT}[ritual.alcove.test]\noutcomes = [\"pass\"]\n");
    let rebound = PARENT.replace("from = \"a.work\"", "from = \"project.capture\"");
    let admitted = PARENT.replace(
        "[ritual.alcove.build]\n",
        "[ritual.alcove.build]\nafter = [\"a\"]\n",
    );
    let reshaped = PARENT.replace(
        "{ type = \"boolean\" }",
        "{ type = \"string\", max_bytes = 8 }",
    );
    let digests = [
        base,
        digest(&added),
        digest(&rebound),
        digest(&admitted),
        digest(&reshaped),
    ];
    let distinct: std::collections::BTreeSet<_> = digests.iter().map(ToString::to_string).collect();
    assert_eq!(distinct.len(), digests.len());
}

#[test]
fn a_contract_is_part_of_the_fill_identity() {
    let base = digest(FILL);
    let unstandalone = FILL.replace(
        "input.source = { kind = \"tree\", standalone = \"project.capture\" }\n",
        "",
    );
    let relabelled = FILL.replace("outcomes = []", "outcomes = [\"x\"]");
    let remapped = FILL.replace("result = \"c\"", "result = \"d\"");
    for changed in [unstandalone, relabelled, remapped] {
        assert_ne!(digest(&changed), base, "{changed}");
    }
    let record = crate::consumer_normalization::normalized_document_record(
        &giwri_grammar::ConsumerRitualDocument::parse(FILL).unwrap(),
    )
    .unwrap();
    let bytes = String::from_utf8(record.to_canonical_bytes()).unwrap();
    assert!(
        bytes.contains("\"standalone\":\"project.capture\""),
        "{bytes}"
    );
}

#[test]
fn a_plain_ritual_record_is_the_document_record_without_composition() {
    let document = giwri_grammar::ConsumerRitualDocument::parse(SHIPPED[2].1).unwrap();
    assert_eq!(
        crate::normalized_consumer_ritual_record(document.ritual(), &document.schemas).unwrap(),
        crate::consumer_normalization::normalized_document_record(&document).unwrap()
    );
}
