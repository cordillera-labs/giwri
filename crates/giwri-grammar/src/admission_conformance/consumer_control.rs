use giwri_grammar::{AdmissionAtom, AdmissionPredicate, ConsumerControl, Disposition};

fn parse(source: &str) -> Result<ConsumerControl, giwri_grammar::DefinitionError> {
    let value: toml::Value = toml::from_str(source).unwrap();
    ConsumerControl::from_authored(&value, "ritual.summon.review")
}

#[test]
fn parses_loop_state_inputs_and_outcomes_together() {
    let control = parse("max_visits = { from = 'invocation.rounds' }\nagain = { producer = 'decide', outcome = 'revise' }\nstate.plan = { kind = 'tree', initial = 'prepare.plan', previous = 'fold.plan' }\ninput = [{ from = 'review.state.plan', target = '/in/plan', access = 'read' }]\noutcomes.ok = { exit = 0 }\noutcomes.retry = { exit = 1 }").unwrap();
    assert!(control.max_visits.is_some());
    assert!(control.again.is_some());
    assert_eq!(control.state.len(), 1);
    assert_eq!(control.inputs.len(), 1);
    assert_eq!(control.outcomes.as_ref().unwrap().len(), 2);
}

#[test]
fn after_conjoins_resolved_atoms_with_authored_when() {
    let control =
        parse("after = ['a', 'b']\nwhen = { producer = 'gate', outcome = 'done' }").unwrap();
    let when = control.effective_when();
    let resolved = |p: &&AdmissionPredicate| {
        matches!(
            p,
            AdmissionPredicate::Atom(AdmissionAtom::Disposition {
                disposition: Disposition::Resolved,
                ..
            })
        )
    };
    assert!(
        matches!(&when, Some(AdmissionPredicate::All(atoms))
            if atoms.len() == 3 && atoms.iter().filter(resolved).count() == 2),
        "expected the authored atom conjoined with two resolved atoms: {when:?}"
    );
}

#[test]
fn retired_routing_and_unknown_members_are_refused() {
    for source in [
        "policy.resolved = ['a']",
        "route = []",
        "carry.x = { kind = 'tree', first = 'project.capture', next = 'a.out' }",
        "otherwise = true",
    ] {
        assert!(parse(source).is_err(), "{source}");
    }
}

#[test]
fn empty_outcome_table_is_distinct_from_no_gate() {
    let absent = parse("").unwrap();
    let empty = parse("outcomes = {}").unwrap();
    assert!(absent.outcomes.is_none());
    assert!(empty.outcomes.as_ref().unwrap().is_empty());
}

#[test]
fn complete_plan_specimens_have_parseable_consumer_declarations() {
    for source in [
        include_str!("../../../giwri-cli/tests/fixtures/admission-repair.toml"),
        include_str!("../../../giwri-cli/tests/fixtures/admission-review-loop.toml"),
        include_str!("../../../giwri-cli/tests/fixtures/admission-feature-loop.toml"),
    ] {
        let root: toml::Value = toml::from_str(source).unwrap();
        let summons = root["ritual"]["summon"].as_table().unwrap();
        for (name, summon) in summons {
            let mut fields = summon.as_table().unwrap().clone();
            fields.retain(|key, _| {
                [
                    "input",
                    "stdin",
                    "when",
                    "after",
                    "again",
                    "max_visits",
                    "state",
                    "outcomes",
                ]
                .contains(&key)
            });
            let control = ConsumerControl::from_authored(
                &toml::Value::Table(fields),
                &format!("ritual.summon.{name}"),
            );
            assert!(control.is_ok(), "{name}: {control:?}");
        }
    }
}
