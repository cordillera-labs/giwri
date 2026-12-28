//! One Ritual per way to be refused: which rule, and where.

use super::validated_fixtures::validate;
use crate::admission_scopes::place_within;
use crate::consumer_ritual_validation::analyzed;
use giwri_grammar::ConsumerRitual;
use giwri_ritual::{ConsumerRefusalCode as Code, derive_result_alphabets};
use std::collections::BTreeSet;

const HEAD: &str = "[ritual]\nname = \"r\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.argument.n]\nkind = \"json\"\nshape = { type = \"integer\", min = 1, max = 3 }\n";

/// A gate with one JSON slot, one collection, and two exclusive outcomes.
const GATE: &str = "binding = [{ kind = \"create\", path = \"/out/\" }]
slots.v = { path = \"/out/v.json\", kind = \"json\", shape = { type = \"object\", fields = { k = { type = \"enum\", values = [\"x\", \"y\"] }, n = { type = \"integer\", min = 0, max = 9 } } } }
outcomes.x = { value = \"v.k\", eq = \"x\" }
outcomes.y = { value = \"v.k\", eq = \"y\" }
";
const FILE: &str = "binding = [{ kind = \"create\", path = \"/out/\" }]\nslots.f = { path = \"/out/f\", kind = \"file\" }\n";
const ITEMS: &str = "binding = [{ kind = \"create\", path = \"/out/\" }]\nslots.items = { path = \"/out/items\", kind = \"collection\" }\n";

fn summon(name: &str, body: &str) -> String {
    format!("[ritual.summon.{name}]\ncommand = [\"x\"]\n{body}")
}

fn assert_refused(code: Code, location: &str, parts: &[&str]) {
    let source = format!("{HEAD}{}", parts.concat());
    let refusal = validate(&source).unwrap_err();
    assert_eq!(
        (refusal.code(), refusal.location()),
        (code, location),
        "{refusal}\n{source}"
    );
    assert_ne!(refusal.message(), "");
}

fn assert_accepted(parts: &[&str]) {
    let source = format!("{HEAD}{}", parts.concat());
    assert_eq!(validate(&source).map(drop), Ok(()), "{source}");
}

#[test]
fn a_runtime_must_be_selected_and_declared() {
    let one = |body: &str| format!("{HEAD}{}", summon("a", body));
    let code = |source: &str| validate(source).unwrap_err().code();
    assert_eq!(code(&one("runtime = \"other\"\n")), Code::UndeclaredRuntime);
    assert_eq!(
        code(&one("").replace("default-runtime = \"local\"", "default-runtime = \"gone\"")),
        Code::UndeclaredRuntime
    );
    assert_eq!(
        code(&one("").replace("default-runtime = \"local\"\n", "")),
        Code::UnselectedRuntime
    );
    assert_eq!(
        code(&one("reuse = \"exact\"\n").replace(
            "[ritual.runtime.local]\n",
            "[ritual.runtime.local]\ncapabilities = [\"network\"]\n"
        )),
        Code::EffectfulExactReuse
    );
}

#[test]
fn an_expansion_names_a_template_and_a_collection() {
    let a = summon(
        "a",
        &format!("{ITEMS}slots.f = {{ path = \"/out/f\", kind = \"file\" }}\n"),
    );
    let item = "input = [{ from = \"expansion.item\", target = \"/in/i\", access = \"read\" }]\n";
    let t = summon("t", item);
    let site = |template: &str, collection: &str| {
        format!(
            "[ritual.expansion.e]\ntemplate = \"{template}\"\ncollection = \"{collection}\"\nkey = \"key\"\n"
        )
    };
    let refused = |key: &str, parts: &[&str]| {
        assert_refused(
            Code::InvalidExpansion,
            &format!("ritual.expansion.e.{key}"),
            parts,
        );
    };
    refused("template", &[&a, &t, &site("ghost", "a.items")]);
    refused("collection", &[&a, &t, &site("t", "ghost.items")]);
    refused("collection", &[&a, &t, &site("t", "a.f")]);
    refused("collection", &[&a, &t, &site("t", "a.ghost")]);
    refused(
        "template",
        &[
            &a,
            "[ritual.summon.t]\npublish = { from = \"a.f\", destination = \"out.txt\" }\n",
            &site("t", "a.items"),
        ],
    );
    assert_refused(
        Code::UnsupportedTemplate,
        "ritual.expansion.f.template",
        &[
            &a,
            &t,
            &site("t", "a.items"),
            &site("t", "a.items").replace("expansion.e", "expansion.f"),
        ],
    );
    for own in [
        "after = [\"a\"]\n",
        "max_visits = { from = \"invocation.n\" }\n",
    ] {
        assert_refused(
            Code::UnsupportedTemplate,
            "ritual.summon.t",
            &[&a, &t, own, &site("t", "a.items")],
        );
    }
    assert_refused(
        Code::InvalidTemplate,
        "ritual.summon.t.input",
        &[&a, &summon("t", ""), &site("t", "a.items")],
    );
    assert_refused(Code::InvalidTemplate, "ritual.summon.t.input", &[&a, &t]);
    // The members of one expansion cannot each expand again.
    let nested = summon("t", &format!("{ITEMS}{item}"));
    assert_refused(
        Code::InvalidExpansion,
        "ritual.expansion.f.collection",
        &[
            &a,
            &nested,
            &summon("u", item),
            &site("t", "a.items"),
            &site("u", "t.items").replace("expansion.e", "expansion.f"),
        ],
    );
    let gather = |slot: &str| {
        format!(
            "[ritual.gather.g]\nexpansion = \"e\"\nmember-slot = \"{slot}\"\nslots.population = {{ kind = \"collection\" }}\n"
        )
    };
    assert_refused(
        Code::InvalidGather,
        "ritual.gather.g",
        &[&a, &t, &site("t", "a.items"), &gather("ghost")],
    );
    assert_refused(
        Code::InvalidGather,
        "ritual.gather.g",
        &[&a, &gather("ghost")],
    );
}

#[test]
fn a_group_names_distinct_declared_members() {
    let group = |name: &str, members: &str| {
        format!(
            "[ritual.group.{name}]\nmembers = [{members}]\noutcomes.ok = {{ all = {{disposition=\"resolved\"}} }}\n"
        )
    };
    let (a, b) = (summon("a", FILE), summon("b", "after = [\"a\"]\n"));
    assert_refused(
        Code::InvalidGroup,
        "ritual.group.g.members",
        &[&a, &b, &group("g", "\"ghost\"")],
    );
    assert_refused(
        Code::UnsupportedGroupMember,
        "ritual.group.h.members",
        &[&a, &b, &group("g", "\"b\""), &group("h", "\"b\"")],
    );
    // A loop entry is admitted again without the rest of the group.
    assert_refused(
        Code::UnsupportedGroupMember,
        "ritual.group.g.members",
        &[
            &a,
            &summon(
                "b",
                "after = [\"a\"]\nmax_visits = { from = \"invocation.n\" }\nagain = { producer = \"h\", outcome = \"x\" }\n",
            ),
            &summon("h", &format!("after = [\"b\"]\n{GATE}")),
            &summon("c", "after = [\"a\"]\n"),
            &group("g", "\"b\", \"c\""),
        ],
    );
    assert_refused(
        Code::GroupMemberAncestor,
        "ritual.group.g.members",
        &[
            &a,
            &b,
            &summon("c", "after = [\"b\"]\n"),
            &group("g", "\"b\", \"c\""),
        ],
    );
    assert_refused(
        Code::GroupMembersNotCoAdmitted,
        "ritual.group.g.members",
        &[
            &summon("a", GATE),
            &summon("b", "when = { producer = \"a\", outcome = \"x\" }\n"),
            &summon("c", "when = { producer = \"a\", outcome = \"y\" }\n"),
            &group("g", "\"b\", \"c\""),
        ],
    );
}

#[test]
fn a_member_is_read_only_under_unanimity() {
    let group = "[ritual.group.g]\nmembers = [\"b\", \"c\"]\noutcomes.ok = { all = {disposition=\"resolved\"} }\noutcomes.mixed = { fewer-than = \"100%\", of = {disposition=\"resolved\"} }\n";
    let b = summon("b", &format!("after = [\"a\"]\n{FILE}"));
    let c = summon("c", "after = [\"a\"]\n");
    let read = "input = [{ from = \"b.f\", target = \"/in/f\", access = \"read\" }]\n";
    let reader = |when: &str| summon("d", &format!("{when}{read}"));
    let a = summon("a", "");
    let parts = |reader: &str| {
        [
            a.clone(),
            b.clone(),
            c.clone(),
            reader.to_owned(),
            group.to_owned(),
        ]
        .concat()
    };
    assert_accepted(&[&parts(&reader(
        "when = { producer = \"g\", outcome = \"ok\" }\n",
    ))]);
    assert_refused(
        Code::MemberReadNotUnderAll,
        "ritual.summon.d.input[0]",
        &[&parts(&reader(""))],
    );
    assert_refused(
        Code::MemberReadNotUnderAll,
        "ritual.summon.d.input[0]",
        &[&parts(&reader(
            "when = { producer = \"g\", outcome = \"mixed\" }\n",
        ))],
    );
    assert_refused(
        Code::PredicateNamesCohortMember,
        "ritual.summon.d.when",
        &[&parts(&summon(
            "d",
            "when = { producer = \"b\", disposition = \"resolved\" }\n",
        ))],
    );
}

#[test]
fn an_input_is_declared_once_and_never_reads_its_own_current_output() {
    let twice = "input = [{ from = \"a.f\", target = \"/in/f\", access = \"read\" }, { from = \"a.f\", target = \"/in/f\", access = \"read\" }]\n";
    assert_refused(
        Code::DuplicateInput,
        "ritual.summon.b.input[1]",
        &[&summon("a", FILE), &summon("b", twice)],
    );
    for own in [
        format!("{FILE}input = [{{ from = \"a.f\", target = \"/in/f\", access = \"read\" }}]\n"),
        format!(
            "{FILE}input = [{{ from = \"a.disposition\", target = \"/in/f\", access = \"read\" }}]\n"
        ),
        format!(
            "{FILE}input = [{{ evidence-from = \"a.f\", target = \"/in/f\", access = \"read\" }}]\n"
        ),
    ] {
        assert_refused(
            Code::NonOptionalBackEdgeInput,
            "ritual.summon.a.input[0]",
            &[&summon("a", &own)],
        );
    }
    // A guarded input may not be optional, so it is not told to be: a guard
    // selects a value of the reader's current occurrence, which its own
    // Activation has not produced.
    for own in ["a.f", "a.disposition"] {
        let guarded = format!(
            "{FILE}input = [{{ from = \"{own}\", target = \"/in/f\", access = \"read\", when = {{ producer = \"g\", outcome = \"x\" }} }}]\n"
        );
        let refusal = validate(&format!(
            "{HEAD}{}{}",
            summon("g", GATE),
            summon("a", &guarded)
        ))
        .unwrap_err();
        assert_eq!(
            (refusal.code(), refusal.location()),
            (Code::GuardedSelfRead, "ritual.summon.a.input[0]"),
            "{refusal}"
        );
        assert!(refusal.message().contains("own"), "{refusal}");
        assert!(!refusal.message().contains("optional"), "{refusal}");
    }
    assert_refused(
        Code::NonOptionalBackEdgeInput,
        "ritual.summon.a.stdin",
        &[&summon(
            "a",
            &format!("{FILE}stdin = {{ from = \"a.f\" }}\n"),
        )],
    );
    assert_refused(
        Code::InvalidInput,
        "ritual.summon.b.input[0]",
        &[
            &summon("a", FILE),
            &summon(
                "b",
                "input = [{ from = \"a.ghost\", target = \"/in/f\", access = \"read\" }]\n",
            ),
        ],
    );
    assert_accepted(&[
        &summon("a", FILE),
        &summon("b", "stdin = { from = \"a.f\" }\n"),
    ]);
    assert_refused(
        Code::InvalidInput,
        "ritual.summon.b.stdin",
        &[
            &summon("a", FILE),
            &summon("b", "stdin = { from = \"a.ghost\" }\n"),
        ],
    );
    assert_refused(
        Code::UnsupportedOptionalSource,
        "ritual.summon.b.input[0]",
        &[
            &summon("a", ""),
            &summon(
                "b",
                "after = [\"a\"]\ninput = [{ from = \"project.capture\", target = \"/in/f\", access = \"read\", optional = true }]\n",
            ),
        ],
    );
}

#[test]
fn inputs_and_bindings_may_not_overlap() {
    assert_refused(
        Code::DeclaredScopeConflict,
        "ritual.summon.b.binding[0].path",
        &[
            &summon("a", FILE),
            &summon(
                "b",
                &format!(
                    "{FILE}input = [{{ from = \"a.f\", target = \"/out/\", access = \"read\" }}]\n"
                ),
            ),
        ],
    );
}

/// One materialized input, as an `input` array element.
fn into(source: &str, target: &str, extra: &str) -> String {
    format!("{{ from = \"{source}\", target = \"{target}\", access = \"read\"{extra} }}")
}

fn inputs(entries: &[String]) -> String {
    format!("input = [{}]\n", entries.join(", "))
}

/// The two producers every overlap case below reads from.
fn producers() -> String {
    [
        summon("a", FILE),
        summon("c", &format!("after = [\"a\"]\n{FILE}")),
    ]
    .concat()
}

/// Two incoming values of one Summon must land on disjoint targets. Overlap is
/// decided from the declared targets alone, so identical and nested targets
/// are refused whichever is authored first, located at the second.
#[test]
fn two_inputs_may_not_share_or_nest_a_target() {
    for (first, second) in [
        ("/in/x", "/in/x"),
        ("/in/x", "/in/x/"),
        ("/in/", "/in/x"),
        ("/in/x/y", "/in"),
        ("/", "/in/x"),
    ] {
        assert_refused(
            Code::OverlappingInputTargets,
            "ritual.summon.b.input[1].target",
            &[
                &producers(),
                &summon(
                    "b",
                    &inputs(&[into("a.f", first, ""), into("c.f", second, "")]),
                ),
            ],
        );
    }
}

/// The refusal names both inputs and the node they meet at.
#[test]
fn an_overlap_refusal_names_both_inputs_and_the_witness_path() {
    let source = format!(
        "{HEAD}{}{}",
        producers(),
        summon(
            "b",
            &inputs(&[
                into("a.f", "/in/", ""),
                into("project.capture", "/elsewhere", ""),
                into("c.f", "/in/c/f", ""),
            ]),
        )
    );
    let refusal = validate(&source).unwrap_err();
    assert_eq!(refusal.code(), Code::OverlappingInputTargets);
    assert_eq!(refusal.location(), "ritual.summon.b.input[2].target");
    assert_eq!(
        refusal.message(),
        "input[2] target /in/c/f overlaps input[0] target /in/ at /in/c/f; \
         the inputs of one Summon must have disjoint targets"
    );
}

/// Neither optionality nor an admission alternative that would leave one of
/// the two absent makes an overlap acceptable: some admission could bind both,
/// and the rule is decided without asking which.
#[test]
fn overlap_is_refused_whatever_alternative_or_optionality_selects() {
    let either = "when = { any = [{ producer = \"a\", disposition = \"resolved\" }, { producer = \"c\", disposition = \"resolved\" }] }\n";
    for (first, second) in [
        (", optional = true", ", optional = true"),
        ("", ", optional = true"),
        (", optional = true", ""),
    ] {
        assert_refused(
            Code::OverlappingInputTargets,
            "ritual.summon.b.input[1].target",
            &[
                &producers(),
                &summon(
                    "b",
                    &format!(
                        "{either}{}",
                        inputs(&[into("a.f", "/in/v", first), into("c.f", "/in/v/w", second)])
                    ),
                ),
            ],
        );
    }
    // Two guards on exclusive outcomes of one classifier never both select,
    // and they are refused all the same: exclusivity is the analysis's to
    // decide, and the target rule asks for none.
    let guarded =
        |outcome: &str| format!(", when = {{ producer = \"g\", outcome = \"{outcome}\" }}");
    assert_refused(
        Code::OverlappingInputTargets,
        "ritual.summon.b.input[1].target",
        &[
            &producers(),
            &summon("g", &format!("after = [\"a\"]\n{GATE}")),
            &summon(
                "b",
                &format!(
                    "after = [\"g\", \"c\"]\n{}",
                    inputs(&[
                        into("a.f", "/in/r", &guarded("x")),
                        into("c.f", "/in/r", &guarded("y")),
                    ])
                ),
            ),
        ],
    );
}

/// One source fact read twice, at nested targets, is refused too: the
/// simpler rule needs no proof that the two are the same fact. Read twice at
/// one target it is the duplicate refused before any overlap is weighed.
#[test]
fn the_same_source_fact_at_overlapping_targets_is_refused() {
    let evidence = "{ evidence-from = \"a.f\", target = \"/in/f/e\", access = \"read\" }";
    for second in [into("a.f", "/in/f/g", ""), evidence.to_owned()] {
        assert_refused(
            Code::OverlappingInputTargets,
            "ritual.summon.b.input[1].target",
            &[
                &producers(),
                &summon("b", &inputs(&[into("a.f", "/in/f", ""), second])),
            ],
        );
    }
    assert_refused(
        Code::DuplicateInput,
        "ritual.summon.b.input[1]",
        &[
            &producers(),
            &summon(
                "b",
                &inputs(&[into("a.f", "/in/f", ""), into("a.f", "/in/f", "")]),
            ),
        ],
    );
}

/// A loop's carried state reaches the view through an ordinary input, so it
/// is held to the same rule as every other value.
#[test]
fn loop_state_and_an_ordinary_input_may_not_overlap() {
    let state = "state.s = { kind = \"file\", initial = \"c.f\", previous = \"b.f\" }\n";
    let loop_entry = |reads: &str| {
        summon(
            "b",
            &format!(
                "{FILE}max_visits = {{ from = \"invocation.n\" }}\nagain = {{ producer = \"g\", outcome = \"x\" }}\n{state}{reads}"
            ),
        )
    };
    let gate = summon("g", &format!("after = [\"b\"]\n{GATE}"));
    assert_refused(
        Code::OverlappingInputTargets,
        "ritual.summon.b.input[1].target",
        &[
            &producers(),
            &loop_entry(&inputs(&[
                into("b.state.s", "/in/s", ""),
                into("a.f", "/in/s/a", ""),
            ])),
            &gate,
        ],
    );
    assert_accepted(&[
        &producers(),
        &loop_entry(&inputs(&[
            into("b.state.s", "/in/s", ""),
            into("a.f", "/in/a", ""),
        ])),
        &gate,
    ]);
}

/// An expansion template binds targets like any Summon, so its item and its
/// other inputs are held to the same rule.
#[test]
fn a_template_input_may_not_overlap_the_expansion_item() {
    let site = "[ritual.expansion.e]\ntemplate = \"t\"\ncollection = \"a.items\"\nkey = \"key\"\n";
    let template = |target: &str| {
        summon(
            "t",
            &inputs(&[
                into("expansion.item", "/in/item", ""),
                into("project.capture", target, ""),
            ]),
        )
    };
    let a = summon("a", ITEMS);
    assert_refused(
        Code::OverlappingInputTargets,
        "ritual.summon.t.input[1].target",
        &[&a, &template("/in"), site],
    );
    assert_accepted(&[&a, &template("/src"), site]);
}

/// Disjoint siblings are accepted, including names that share a text prefix,
/// and an environment delivery has no view target to overlap anything.
#[test]
fn disjoint_targets_and_environment_deliveries_are_accepted() {
    assert_accepted(&[
        &producers(),
        &summon(
            "b",
            &inputs(&[
                into("a.f", "/in/a", ""),
                into("c.f", "/in/ab", ""),
                into("project.capture", "/in/b/c", ""),
            ]),
        ),
    ]);
    assert_accepted(&[
        &producers(),
        &summon(
            "b",
            &inputs(&[
                into("a.f", "/in/n", ""),
                "{ from = \"invocation.n\", env = \"IN\" }".to_owned(),
                "{ from = \"invocation.n\", env = \"N\" }".to_owned(),
            ]),
        ),
    ]);
}

/// Two bindings of one Summon compose only as their settled refinements
/// allow, whichever is authored first.
#[test]
fn bindings_compose_only_by_their_settled_refinements() {
    let bindings = |text: &str| summon("a", &format!("binding = [{text}]\n"));
    for refused in [
        "{ kind = \"create\", path = \"/w/\" }, { kind = \"edit\", path = \"/w/x/\" }",
        "{ kind = \"edit\", path = \"/w/x/\" }, { kind = \"create\", path = \"/w/\" }",
        "{ kind = \"create\", path = \"/w/\" }, { kind = \"scratch\", path = \"/w/\" }",
    ] {
        assert_refused(
            Code::DeclaredScopeConflict,
            "ritual.summon.a.binding[1].path",
            &[&bindings(refused)],
        );
    }
    for accepted in [
        "{ kind = \"read\", path = \"/w/\" }, { kind = \"edit\", path = \"/w/\" }",
        "{ kind = \"create\", path = \"/w/\" }, { kind = \"scratch\", path = \"/w/x/\" }",
    ] {
        assert_accepted(&[&bindings(accepted)]);
    }
}

/// An exit code an outcome claims resolves its attempt, so a retry policy
/// that names it could never apply.
#[test]
fn a_retry_policy_names_no_exit_an_outcome_claims() {
    let retried = |code: i32| {
        summon(
            "a",
            &format!(
                "retry = {{ on = [{{ kind = \"timed_out\" }}, {{ kind = \"exited\", exit_code = {code} }}], attempts = 2 }}\noutcomes.ok = {{ exit = 0 }}\noutcomes.odd = {{ exit = [3, 4] }}\n"
            ),
        )
    };
    assert_accepted(&[&retried(75)]);
    assert_accepted(&[&summon(
        "a",
        "retry = { on = { kind = \"exited\", exit_code = 3 }, attempts = 2 }\n",
    )]);
    assert_accepted(&[
        &summon("a", GATE),
        "retry = { on = { kind = \"exited\", exit_code = 3 }, attempts = 2 }\n",
    ]);
    assert_refused(
        Code::InvalidRetry,
        "ritual.summon.a.retry.on",
        &[&retried(4)],
    );
}

#[test]
fn a_boundary_summon_neither_decides_nor_loops() {
    let publish = |extra: &str| {
        format!(
            "[ritual.summon.p]\npublish = {{ from = \"a.f\", destination = \"out.txt\" }}\n{extra}"
        )
    };
    let a = summon("a", FILE);
    assert_accepted(&[&a, &publish("")]);
    assert_accepted(&[
        &a,
        "[ritual.summon.c]\nafter = [\"a\"]\ncapture = { source = \"incoming/\" }\nslots.tree = { kind = \"tree\" }\n",
    ]);
    assert_refused(
        Code::InvalidBoundary,
        "ritual.summon.p.outcomes",
        &[&a, &publish("outcomes.x = { exit = 1 }\n")],
    );
    assert_refused(
        Code::InvalidBoundary,
        "ritual.summon.p.again",
        &[
            &a,
            &publish("again = { producer = \"a\", disposition = \"resolved\" }\n"),
        ],
    );
    for from in ["a.items", "ghost.f", "a.ghost", "p.f"] {
        assert_refused(
            Code::InvalidBoundary,
            "ritual.summon.p.publish.from",
            &[
                &a,
                "slots.items = { path = \"/out/items\", kind = \"collection\" }\n",
                &publish("").replace("a.f", from),
            ],
        );
    }
    assert_refused(
        Code::InvalidBoundary,
        "ritual.summon.p.publish.from",
        &[
            &a,
            "[ritual.summon.p]\npublish = { from = \"a.f\", destination = \".\", mode = \"merge\", base = \"project.capture\" }\n",
        ],
    );
}

#[test]
fn an_ambiguous_publication_is_never_repeated_automatically() {
    let a = summon("a", FILE);
    let publish = "[ritual.summon.p]\npublish = { from = \"a.f\", destination = \"out.txt\" }\n";
    let again = |when: &str| {
        format!(
            "[ritual.summon.q]\npublish = {{ from = \"a.f\", destination = \"other.txt\" }}\nwhen = {{ producer = \"p\", disposition = \"{when}\" }}\n"
        )
    };
    assert_accepted(&[&a, publish, &again("resolved")]);
    assert_refused(
        Code::AutomaticRepublish,
        "ritual.summon.q.when",
        &[&a, publish, &again("publish_ambiguous")],
    );
    let group = |outcome: &str| {
        format!(
            "[ritual.group.g]\nmembers = [\"p\"]\noutcomes.ok = {{ all = {{disposition=\"resolved\"}} }}\noutcomes.other = {{ fewer-than = \"100%\", of = {{disposition=\"resolved\"}} }}\n[ritual.summon.q]\npublish = {{ from = \"a.f\", destination = \"other.txt\" }}\nwhen = {{ producer = \"g\", outcome = \"{outcome}\" }}\n"
        )
    };
    assert_accepted(&[&a, publish, &group("ok")]);
    assert_refused(
        Code::AutomaticRepublish,
        "ritual.summon.q.when",
        &[&a, publish, &group("other")],
    );
}

#[test]
fn a_predicate_names_a_declared_fact() {
    let b = |when: &str| summon("b", &format!("when = {{ {when} }}\n"));
    let refused = |code: Code, when: &str| {
        assert_refused(
            code,
            "ritual.summon.b.when",
            &[&summon("a", GATE), &b(when)],
        );
    };
    refused(
        Code::InvalidPredicate,
        "producer = \"a\", outcome = \"ghost\"",
    );
    refused(Code::InvalidPredicate, "exhausted = \"a\"");
    refused(
        Code::UnsupportedValueTest,
        "value = \"a.disposition.kind\", eq = \"resolved\"",
    );
    refused(
        Code::UnsupportedValueTest,
        "all = [{ producer = \"a\", outcome = \"x\" }, { value = \"a.disposition.kind\", eq = \"resolved\" }]",
    );
    assert_refused(
        Code::UnsatisfiableAdmission,
        "ritual.summon.b.when",
        &[
            &summon("a", GATE),
            &b(
                "all = [{ producer = \"a\", outcome = \"x\" }, { producer = \"a\", outcome = \"y\" }]",
            ),
        ],
    );
}

#[test]
fn every_root_is_a_declared_entry() {
    let two = |entries: &str, parts: &str| {
        let source = format!("{HEAD}{parts}").replacen("[\"a\"]", entries, 1);
        let refusal = validate(&source).unwrap_err();
        (refusal.code(), refusal.location().to_owned())
    };
    let (a, b) = (summon("a", FILE), summon("b", "after = [\"a\"]\n"));
    let entry = |location: &str| (Code::InvalidEntry, location.to_owned());
    assert_eq!(two("[\"a\", \"ghost\"]", &a), entry("ritual.entries"));
    assert_eq!(
        two("[\"a\", \"b\"]", &[a.as_str(), &b].concat()),
        entry("ritual.entries")
    );
    assert_eq!(
        two("[\"a\"]", &[a.as_str(), &summon("c", "")].concat()),
        entry("ritual.summon.c")
    );
}

#[test]
fn a_fact_names_a_declared_producer() {
    assert_refused(
        Code::UnknownProducer,
        "ritual",
        &[&summon("a", ""), &summon("b", "after = [\"ghost\"]\n")],
    );
}

/// A loop of `a` and the gate `g`, which decides whether it continues.
fn looped(entry: &str, rest: &str) -> String {
    [
        summon(
            "a",
            &format!("{FILE}max_visits = {{ from = \"invocation.n\" }}\nagain = {{ producer = \"g\", outcome = \"x\" }}\n{entry}"),
        ),
        summon("g", &format!("after = [\"a\"]\n{GATE}")),
        rest.to_owned(),
    ]
    .concat()
}

#[test]
fn a_loop_has_a_budget_and_a_way_back() {
    assert_accepted(&[&looped("", "")]);
    assert_refused(
        Code::BackEdgeWithoutMaxVisits,
        "ritual.summon.a",
        &[&looped("", "").replace("max_visits = { from = \"invocation.n\" }\n", "")],
    );
    assert_refused(
        Code::MaxVisitsWithoutBackEdge,
        "ritual.summon.a",
        &[&summon("a", "max_visits = { from = \"invocation.n\" }\n")],
    );
    assert_refused(
        Code::InvalidLoopBudget,
        "ritual",
        &[&looped("", "").replace("invocation.n", "invocation.ghost")],
    );
    assert_refused(
        Code::BackEdgeOnNonMember,
        "ritual.summon.b",
        &[
            &summon("a", GATE),
            &summon(
                "b",
                "after = [\"a\"]\nmax_visits = { from = \"invocation.n\" }\nagain = { producer = \"a\", outcome = \"x\" }\n",
            ),
        ],
    );
    assert_refused(
        Code::UngatedAgain,
        "ritual.summon.a.again",
        &[&looped("", "").replace(
            "again = { producer = \"g\", outcome = \"x\" }",
            "again = { producer = \"g\", disposition = \"resolved\" }",
        )],
    );
    assert_refused(
        Code::UnboundedCycle,
        "ritual.summon.b",
        &[
            &summon("a", ""),
            &summon("b", "after = [\"a\", \"c\"]\n"),
            &summon("c", "after = [\"b\"]\n"),
        ],
    );
}

#[test]
fn state_is_carried_around_its_own_loop() {
    let state = |initial: &str, previous: &str| {
        format!(
            "state.s = {{ kind = \"file\", initial = \"{initial}\", previous = \"{previous}\" }}\n"
        )
    };
    let parts = |state: &str| {
        [
            summon("a", FILE),
            summon(
                "b",
                &format!(
                    "{FILE}max_visits = {{ from = \"invocation.n\" }}\nagain = {{ producer = \"g\", outcome = \"x\" }}\n{state}"
                ),
            ),
            summon("g", &format!("after = [\"b\"]\n{GATE}")),
        ]
        .concat()
    };
    assert_accepted(&[&parts(&state("a.f", "b.f"))]);
    for (initial, previous) in [("ghost.f", "b.f"), ("a.f", "g.v"), ("g.v", "b.f")] {
        assert_refused(
            Code::InvalidState,
            "ritual.summon.b.state.s",
            &[&parts(&state(initial, previous))],
        );
    }
    assert_refused(
        Code::BackEdgeOnNonMember,
        "ritual.summon.b",
        &[&parts(&state("a.f", "a.f"))],
    );
    assert_refused(
        Code::UnboundedCycle,
        "ritual.summon.b",
        &[&parts(&state("b.f", "b.f"))],
    );
}

#[test]
fn leaving_a_loop_waits_for_its_last_visit() {
    // `b` has one occurrence per visit, and the next loop would consume all
    // of them.
    let second = [
        summon(
            "b",
            "after = [\"g\"]\n",
        ),
        summon(
            "c",
            "after = [\"b\"]\nmax_visits = { from = \"invocation.n\" }\nagain = { producer = \"h\", outcome = \"x\" }\n",
        ),
        summon("h", &format!("after = [\"c\"]\n{GATE}")),
    ]
    .concat();
    assert_refused(
        Code::ExitNotGated,
        "ritual.summon.b",
        &[&looped("", &second)],
    );
    assert_accepted(&[&looped(
        "",
        &second.replace(
            "after = [\"g\"]",
            "when = { producer = \"g\", outcome = \"y\" }",
        ),
    )]);
    assert_refused(
        Code::ParallelSiblingLoops,
        "ritual.summon.a",
        &[&looped(
            "",
            &[
                summon(
                    "c",
                    "max_visits = { from = \"invocation.n\" }\nagain = { producer = \"h\", outcome = \"x\" }\n",
                ),
                summon("h", &format!("after = [\"c\"]\n{GATE}")),
                summon("j", "after = [\"a\", \"c\"]\n"),
            ]
            .concat(),
        )],
    );
}

#[test]
fn a_loop_of_one_visit_never_continues() {
    let source = format!("{HEAD}{}", looped("", "")).replace("max = 3", "max = 1");
    assert_eq!(validate(&source).map(drop), Ok(()));
}

#[test]
fn an_outer_loop_may_continue_without_entering_the_loop_inside_it() {
    // `g` continues the outer loop itself, or lets the inner loop decide.
    let inner = [
        summon(
            "c",
            "when = { producer = \"g\", outcome = \"y\" }\nmax_visits = { from = \"invocation.n\" }\nagain = { producer = \"h\", outcome = \"x\" }\n",
        ),
        summon("h", &format!("after = [\"c\"]\n{GATE}")),
        summon("s", "when = { producer = \"h\", outcome = \"y\" }\n"),
    ]
    .concat();
    let nested = looped("", &inner).replacen(
        "again = { producer = \"g\", outcome = \"x\" }",
        "again = { any = [{ producer = \"g\", outcome = \"x\" }, { exhausted = \"c\" }] }",
        1,
    );
    assert_accepted(&[&nested]);
}

/// Two loops in sequence, `a`..`g` and then `c`..`h`.
fn two_loops(rest: &str) -> String {
    looped(
        "",
        &[
            summon(
                "c",
                "when = { producer = \"g\", outcome = \"y\" }\nmax_visits = { from = \"invocation.n\" }\nagain = { producer = \"h\", outcome = \"x\" }\n",
            ),
            summon("h", &format!("after = [\"c\"]\n{GATE}")),
            rest.to_owned(),
        ]
        .concat(),
    )
}

#[test]
fn alternatives_in_unrelated_loops_have_no_common_scope() {
    // Each alternative holds on every continuing visit of its own loop.
    let side = summon(
        "s",
        "when = { any = [{ all = [{ producer = \"k\", outcome = \"x\" }, { producer = \"g\", outcome = \"x\" }] }, { all = [{ producer = \"k\", outcome = \"y\" }, { producer = \"h\", outcome = \"x\" }] }] }\n",
    );
    let loops = two_loops(&side).replacen(
        "command = [\"x\"]\n",
        "command = [\"x\"]\nafter = [\"k\"]\n",
        1,
    );
    let source = format!("{HEAD}{}{loops}", summon("k", GATE)).replacen("[\"a\"]", "[\"k\"]", 1);
    let refusal = validate(&source).unwrap_err();
    assert_eq!(
        (refusal.code(), refusal.location()),
        (Code::ScopesNotOnOneChain, "ritual.summon.s")
    );
}

#[test]
fn a_guarded_input_is_decided_where_it_is_read() {
    let reader = summon(
        "j",
        "input = [{ from = \"z.f\", target = \"/in/f\", access = \"read\", when = { producer = \"g\", outcome = \"x\" } }]\n",
    );
    let loops = looped("", &reader).replacen(
        "command = [\"x\"]\n",
        "command = [\"x\"]\nafter = [\"z\"]\n",
        1,
    );
    let source = format!("{HEAD}{}{loops}", summon("z", FILE)).replacen("[\"a\"]", "[\"z\"]", 1);
    let refusal = validate(&source).unwrap_err();
    assert_eq!(
        (refusal.code(), refusal.location()),
        (Code::UnsupportedGuardedInput, "ritual.summon.j.input[0]")
    );
}

#[test]
fn every_node_is_located_by_its_kind() {
    let value: toml::Value = toml::from_str(include_str!(
        "../../../giwri-cli/tests/fixtures/admission-feature-loop.toml"
    ))
    .unwrap();
    let ritual = ConsumerRitual::from_authored(&value["ritual"], "ritual").unwrap();
    let (_, analysis) = analyzed(&ritual, derive_result_alphabets).unwrap();
    let mut model = analysis.model;
    let located: BTreeSet<String> = (0..model.nodes.len())
        .map(|node| model.location(node))
        .collect();
    for expected in [
        "ritual.summon.implement",
        "ritual.group.test_shards",
        "ritual.expansion.code_reviews",
        "ritual.gather.code_review_results",
    ] {
        assert!(located.contains(expected), "{expected}");
    }
    // Placement is bounded, and running out of rounds is a refusal.
    let refusal = place_within(&mut model, 0).unwrap_err();
    assert_eq!(refusal.code(), Code::ScopeNotConverged);
}

#[test]
fn alternatives_are_mutually_exclusive() {
    assert_refused(
        Code::NonExclusiveAlternatives,
        "ritual.summon.b.when",
        &[
            &summon("a", GATE),
            &summon(
                "b",
                "when = { any = [{ producer = \"a\", outcome = \"x\" }, { producer = \"a\", disposition = \"resolved\" }] }\n",
            ),
        ],
    );
}

#[test]
fn more_work_than_the_ceiling_is_refused() {
    let wide = [
        looped("", "").replace(FILE, ITEMS),
        summon(
            "t",
            "input = [{ from = \"expansion.item\", target = \"/in/i\", access = \"read\" }]\n",
        ),
        "[ritual.expansion.e]\ntemplate = \"t\"\ncollection = \"a.items\"\nkey = \"key\"\n"
            .to_owned(),
    ]
    .concat();
    assert_accepted(&[&wide]);
    let source = format!("{HEAD}{wide}").replace("max = 3", "max = 100");
    let refusal = validate(&source).unwrap_err();
    assert_eq!(
        (refusal.code(), refusal.location()),
        (Code::WorkCeilingExceeded, "ritual")
    );
}

#[test]
fn a_budget_of_too_many_alternatives_is_refused() {
    let any = (0..9)
        .map(|_| {
            "{ any = [{ producer = \"a\", outcome = \"x\" }, { producer = \"b\", outcome = \"y\" }] }"
        })
        .collect::<Vec<_>>()
        .join(", ");
    assert_refused(
        Code::TooManyAlternatives,
        "ritual.summon.c",
        &[
            &summon("a", GATE),
            &summon("b", &format!("after = [\"a\"]\n{GATE}")),
            &summon("c", &format!("when = {{ all = [{any}] }}\n")),
        ],
    );
}

#[test]
fn only_a_producer_s_slot_or_disposition_can_be_guarded() {
    let guard = "when = { producer = \"a\", outcome = \"x\" }";
    for (source, location) in [
        (
            "{ from = \"invocation.n\", env = \"N\", GUARD }",
            "ritual.summon.r.input[0]",
        ),
        (
            "{ from = \"a.disposition\", target = \"/in/a.json\", access = \"read\" }, { from = \"invocation.n\", target = \"/in/n.json\", access = \"read\", GUARD }",
            "ritual.summon.r.input[1]",
        ),
    ] {
        let input = source.replace("GUARD", guard);
        assert_refused(
            Code::UnsupportedGuardedInput,
            location,
            &[
                &summon("a", GATE),
                &summon("r", &format!("after = [\"a\"]\ninput = [{input}]\n")),
            ],
        );
    }
}

/// A site requires its collection slot, not merely a settled producer
/// (plan §4.9 item 2). When `a` resolves `none` without `items`, no Expansion
/// exists, so neither a fallback join nor a template's optional read of the
/// fallback can co-hold with the Gather.
#[test]
fn a_site_is_admitted_only_when_its_collection_is_present() {
    let a = summon(
        "a",
        "input = [{ from = \"project.capture\", target = \"/in/0\", access = \"read\" }]
binding = [{ kind = \"create\", path = \"/out/\" }]
slots.items = { path = \"/out/items\", kind = \"collection\" }
slots.note = { path = \"/out/note\", kind = \"file\" }
outcomes.some = { exit = [0], slots = [\"items\"] }
outcomes.none = { exit = [1], slots = [\"note\"] }
",
    );
    let template = |extra: &str| {
        summon(
            "w",
            &format!(
                "input = [{{ from = \"expansion.item\", target = \"/in/0\", access = \"read\" }}{extra}]
binding = [{{ kind = \"create\", path = \"/out/\" }}]
slots.v = {{ path = \"/out/v\", kind = \"file\" }}
outcomes.ok = {{ exit = [0] }}
"
            ),
        )
    };
    let fan = "[ritual.expansion.fan]\ntemplate = \"w\"\ncollection = \"a.items\"\nkey = \"id\"\n[ritual.gather.gw]\nexpansion = \"fan\"\nmember-slot = \"v\"\nslots.population = { kind = \"collection\" }\noutcomes.ok = { at-least = \"100%\", of = [\"ok\"] }\n";

    let join = summon(
        "report",
        "when = { any = [{ producer = \"a\", outcome = \"none\" }, { producer = \"gw\", outcome = \"ok\" }] }\n",
    );
    assert_accepted(&[&a, &template(""), fan, &join]);

    let fallback = summon(
        "fallback",
        "when = { producer = \"a\", outcome = \"none\" }
input = [{ from = \"a.note\", target = \"/in/0\", access = \"read\" }]
binding = [{ kind = \"create\", path = \"/out/\" }]
slots.hint = { path = \"/out/hint\", kind = \"file\" }
",
    );
    let optional_hint =
        ", { from = \"fallback.hint\", target = \"/in/1\", access = \"read\", optional = true }";
    assert_accepted(&[&a, &template(optional_hint), fan, &fallback]);
}

/// Overlapping cohort outcomes are accepted, and one consumer of either
/// label is one atomic alternative, admitted once; consumers of labels that
/// can co-hold are not required to be exclusive with each other.
/// An expansion over `a.items`, gathered as `g`.
fn gathered() -> String {
    let template = format!(
        "input = [{{ from = \"expansion.item\", target = \"/in/i\", access = \"read\" }}]\n{FILE}"
    );
    [
        summon("a", ITEMS),
        summon("t", &template),
        "[ritual.expansion.e]\ntemplate = \"t\"\ncollection = \"a.items\"\nkey = \"id\"\n[ritual.gather.g]\nexpansion = \"e\"\nmember-slot = \"f\"\nslots.population = { kind = \"collection\" }\n".to_owned(),
    ]
    .concat()
}

#[test]
fn a_failed_site_admits_its_handlers_and_no_reader_of_its_population() {
    const FAILED: &str = "producer = \"e\", disposition = \"contract_failed\"";
    const POPULATION: &str = "from = \"g.population\", target = \"/in/g\", access = \"read\"";
    let when = |detail: &str| format!("when = {{ {FAILED}{detail} }}\n");
    let key = ", detail = { code = \"mapped_key_invalid\" }";
    // Every state decides the optional population: a failed site never has one.
    assert_accepted(&[
        &gathered(),
        &summon("fold", &format!("input = [{{ {POPULATION} }}]\n")),
        &summon("give_up", &when("")),
        &summon("repair", &when(key)),
        &summon(
            "report",
            &format!(
                "when = {{ any = [{{ producer = \"g\", disposition = \"resolved\" }}, {{ {FAILED} }}] }}\ninput = [{{ {POPULATION}, optional = true }}]\n"
            ),
        ),
    ]);
    let unsatisfiable = |body: String| {
        assert_refused(
            Code::UnsatisfiableAdmission,
            "ritual.summon.z.when",
            &[&gathered(), &summon("z", &body)],
        );
    };
    unsatisfiable(format!("{}input = [{{ {POPULATION} }}]\n", when("")));
    // Only a site decides a membership, and that is all it can fail at.
    unsatisfiable(when(", detail = { code = \"slot_missing\" }"));
    unsatisfiable(when("").replace("contract_failed", "execution_failed"));
    unsatisfiable(when(key).replace("\"e\"", "\"a\""));
    // The first two details are told apart; a disposition alone covers both.
    assert_refused(
        Code::NonExclusiveAlternatives,
        "ritual.summon.z.when",
        &[
            &gathered(),
            &summon(
                "z",
                &format!("when = {{ any = [{{ {FAILED} }}, {{ {FAILED}{key} }}] }}\n"),
            ),
        ],
    );
}

#[test]
fn a_population_is_not_loop_state() {
    assert_refused(
        Code::InvalidState,
        "ritual.summon.l.state.s",
        &[
            &gathered(),
            &summon(
                "l",
                "max_visits = { from = \"invocation.n\" }\nagain = { producer = \"d\", outcome = \"x\" }\nstate.s = { kind = \"collection\", initial = \"g.population\", previous = \"d.v\" }\n",
            ),
            &summon("d", &format!("after = [\"l\"]\n{GATE}")),
        ],
    );
}

#[test]
fn a_consumer_of_an_overlapping_cohort_pair_is_accepted() {
    let member = "outcomes.yes = { exit = 0 }\noutcomes.no = { exit = 1 }\n";
    let group = "[ritual.group.g]\nmembers = [\"b\", \"c\"]\noutcomes.most = { at-least = 1, of = \"yes\" }\noutcomes.all = { all = \"yes\" }\noutcomes.broken = { any = { disposition = \"execution_failed\" } }\n";
    let either = "when = { any = [{ producer = \"g\", outcome = \"most\" }, { producer = \"g\", outcome = \"all\" }] }\n";
    let crash = "when = { producer = \"g\", outcome = \"broken\" }\n";
    assert_accepted(&[
        &summon("a", FILE),
        &summon(
            "b",
            &format!(
                "input = [{{ from = \"a.f\", target = \"/in/f\", access = \"read\" }}]\n{member}"
            ),
        ),
        &summon(
            "c",
            &format!(
                "input = [{{ from = \"a.f\", target = \"/in/f\", access = \"read\" }}]\n{member}"
            ),
        ),
        group,
        &summon("d", either),
        &summon("e", crash),
    ]);
}

/// A cache binding is its own mount, so no other declared node of the view
/// may equal it, contain it, or lie inside it — another cache included —
/// and no slot may read a value out of it: cache contents never enter the
/// result graph.
#[test]
fn a_cache_path_overlaps_nothing_else_the_view_declares() {
    let cache = |path: &str| format!("{{ kind = \"cache\", name = \"c\", path = \"{path}\" }}");
    for (bindings, location) in [
        (
            format!(
                "[{{ kind = \"create\", path = \"/out/\" }}, {}]",
                cache("/out/")
            ),
            "ritual.summon.b.binding[1].path",
        ),
        (
            format!(
                "[{}, {{ kind = \"create\", path = \"/out/\" }}]",
                cache("/out/c")
            ),
            "ritual.summon.b.binding[1].path",
        ),
        (
            format!(
                "[{{ kind = \"scratch\", path = \"/out/c/tmp\" }}, {}]",
                cache("/out/c")
            ),
            "ritual.summon.b.binding[1].path",
        ),
        (
            format!(
                "[{}, {{ kind = \"cache\", name = \"d\", path = \"/c/inner\" }}]",
                cache("/c")
            ),
            "ritual.summon.b.binding[1].path",
        ),
    ] {
        assert_refused(
            Code::OverlappingCacheScope,
            location,
            &[&summon("b", &format!("binding = {bindings}\n"))],
        );
    }
    assert_refused(
        Code::OverlappingCacheScope,
        "ritual.summon.b.binding[0].path",
        &[
            &summon("a", FILE),
            &summon(
                "b",
                &format!(
                    "input = [{{ from = \"a.f\", target = \"/c/in\", access = \"read\" }}]\nbinding = [{}]\n",
                    cache("/c")
                ),
            ),
        ],
    );
    assert_refused(
        Code::OverlappingCacheScope,
        "ritual.summon.b.slots.f",
        &[&summon(
            "b",
            &format!(
                "binding = [{}]\nslots.f = {{ path = \"/c/f\", kind = \"file\" }}\n",
                cache("/c")
            ),
        )],
    );
    assert_accepted(&[&summon(
        "a",
        &format!(
            "binding = [{{ kind = \"create\", path = \"/out/\" }}, {}, {{ kind = \"cache\", name = \"d\", path = \"/d\" }}]\nslots.f = {{ path = \"/out/f\", kind = \"file\" }}\n",
            cache("/c")
        ),
    )]);
}
