//! Each consumer-surface refusal is located at the key that caused it.
use giwri_grammar::{AdmissionAtom, AdmissionPredicate, ConsumerRitual, Disposition, RouteAttempt};

fn predicate(text: &str) -> Result<AdmissionPredicate, giwri_grammar::DefinitionError> {
    let value: toml::Value = toml::from_str(&format!("p = {text}")).unwrap();
    AdmissionPredicate::from_authored(&value["p"], "when")
}

fn ritual(body: &str) -> Result<ConsumerRitual, giwri_grammar::DefinitionError> {
    let value: toml::Value = toml::from_str(&format!(
        "name = 't'
entries = ['a']
{body}"
    ))
    .unwrap();
    ConsumerRitual::from_authored(&value, "ritual")
}

#[test]
fn a_physical_exit_can_accompany_any_disposition_an_exit_gate_can_claim() {
    for disposition in [Disposition::Resolved, Disposition::ExecutionFailed] {
        let text = format!(
            "{{producer='a', disposition='{}', attempt={{kind='exited', exit_code=3}}}}",
            disposition.key()
        );
        assert_eq!(
            predicate(&text).unwrap(),
            AdmissionPredicate::Atom(AdmissionAtom::Disposition {
                producer: giwri_grammar::Name::new("a").unwrap(),
                disposition,
                detail: None,
                attempt: Some(RouteAttempt::Exited(3)),
            })
        );
    }
}

#[test]
fn malformed_predicates_are_refused_at_their_key() {
    for (text, message) in [
        (
            "{producer='a', disposition='cancelled', attempt={kind='exited', exit_code=3}}",
            "when: invalid admission predicate: detail or attempt contradicts disposition",
        ),
        (
            "{producer='a', exhausted='l'}",
            "when: invalid admission predicate: exactly one predicate form is required",
        ),
        (
            "{all=[{exhausted='l'}], outcome='x'}",
            "when: invalid admission predicate: a boolean form cannot carry atom fields",
        ),
        (
            "{producer='a', disposition='nope'}",
            "when.disposition: invalid admission predicate: unknown disposition",
        ),
        (
            "{producer='a', disposition='resolved', detail={code='slot_missing', slot='x'}, attempt={kind='timed_out'}}",
            "when: invalid admission predicate: choose detail or attempt",
        ),
        (
            "{value='a.b', eq=1, outcome='x'}",
            "when: invalid admission predicate: value cannot carry producer fields",
        ),
        (
            "{exhausted='l', disposition='resolved'}",
            "when: invalid admission predicate: exhausted cannot carry producer fields",
        ),
        (
            "{producer='a', disposition='resolved', attempt={kind='cancelled'}}",
            "when.attempt.kind: invalid route attempt predicate: cancelled is not a legacy route attempt",
        ),
        (
            "{all=[{exhausted='Bad Name'}]}",
            "when.all[0].exhausted: name must not contain whitespace",
        ),
        (
            "{producer='Bad Name', outcome='x'}",
            "when.producer: name must not contain whitespace",
        ),
        (
            "{producer='a', outcome='Bad Name'}",
            "when.outcome: name must not contain whitespace",
        ),
        (
            "{producer='a', disposition=1}",
            "when.disposition: expected a string, found integer",
        ),
        (
            "{producer='a', disposition='resolved', detail=1}",
            "when.detail: expected a table, found integer",
        ),
        (
            "{producer='a', disposition='resolved', attempt=1}",
            "when.attempt: expected a table, found integer",
        ),
        (
            "{value=1, eq=1}",
            "when.value: expected a string, found integer",
        ),
        (
            "{value='a.b'}",
            "when: invalid route comparison: exactly one of eq, in, lt, le, gt, or ge is required",
        ),
        (
            "{exhausted=1}",
            "when.exhausted: expected a string, found integer",
        ),
        ("1", "when: expected a table, found integer"),
    ] {
        let error = predicate(text).unwrap_err();
        assert_eq!(error.to_string(), message, "{text}");
    }
}

#[test]
fn malformed_declarations_are_refused_at_their_key() {
    for (body, message) in [
        (
            "[summon.a]\ncommand=['true']\ncapture={source='x/'}",
            "ritual.summon.a: 'command', 'capture', and 'publish' are mutually exclusive Summon kinds",
        ),
        (
            "[summon.a]\ncommand=['true']\ntimeout='forever'",
            "ritual.summon.a.timeout: 'r' is not a duration unit; expected one of \"s\", \"m\", \"h\"",
        ),
        (
            "[summon.a]\ncommand=['true']\ntimeout=1",
            "ritual.summon.a.timeout: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\ncapabilities=['x']",
            "ritual.summon.a.capabilities: capabilities are declared on the named Runtime a Summon selects, never on the Summon; a Summon that needs less authority selects a smaller Runtime",
        ),
        (
            "[summon.a]\ncommand=['true']\nreuse=1",
            "ritual.summon.a.reuse: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nambiguous_retry=1",
            "ritual.summon.a.ambiguous_retry: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nruntime=1",
            "ritual.summon.a.runtime: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\ndiagnostic_capture=1",
            "ritual.summon.a.diagnostic_capture: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\ndiagnostic-capture=1",
            "ritual.summon.a.diagnostic-capture: unknown key 'diagnostic-capture'; the authored surface is closed and does not ignore extras",
        ),
        (
            "[summon.a]\ncommand=['true']\nambiguous-retry=1",
            "ritual.summon.a.ambiguous-retry: unknown key 'ambiguous-retry'; the authored surface is closed and does not ignore extras",
        ),
        (
            "[summon.a]\ncommand=['true']\noutcomes.'Bad Name'={exit=0}",
            "ritual.summon.a.outcomes.Bad Name: name must not contain whitespace",
        ),
        (
            "[summon.a]\ncommand=['true']\noutcomes.x={value=1, eq=1}",
            "ritual.summon.a.outcomes.x.value: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\noutcomes.x={value='../x', eq=1}",
            "ritual.summon.a.outcomes.x.value: invalid gate outcome: name must not be empty",
        ),
        (
            "[summon.a]\ncommand=['true']\noutcomes.x={exit=0, slots=1}",
            "ritual.summon.a.outcomes.x.slots: expected an array, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\noutcomes.x={exit=[]}",
            "ritual.summon.a.outcomes.x.exit: list must declare at least one entry",
        ),
        (
            "[summon.a]\ncommand=['true']\noutcomes.x=1",
            "ritual.summon.a.outcomes.x: expected a table, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\ninput=[{from='x', target='/i', access='read'}]",
            "ritual.summon.a.input[0].from: invalid typed input: reference requires a source and value",
        ),
        (
            "[summon.a]\ncommand=['true']\ninput=[{from=1, target='/i', access='read'}]",
            "ritual.summon.a.input[0].from: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\ninput=[{evidence-from=1, target='/i', access='read'}]",
            "ritual.summon.a.input[0].evidence-from: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\ninput=[{from='b.c', target='/i', access='read', when=1}]",
            "ritual.summon.a.input[0].when: expected a table, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\ninput=1",
            "ritual.summon.a.input: expected an array, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nstdin={from='x'}",
            "ritual.summon.a.stdin.from: invalid typed input: reference requires a source and value",
        ),
        (
            "[summon.a]\ncommand=['true']\nstdin={from=1}",
            "ritual.summon.a.stdin.from: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nstdin={from='b.c', extra=1}",
            "ritual.summon.a.stdin.extra: unknown key 'extra'; the authored surface is closed and does not ignore extras",
        ),
        (
            "[summon.a]\ncommand=['true']\nwhen=1",
            "ritual.summon.a.when: expected a table, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nagain=1",
            "ritual.summon.a.again: expected a table, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nafter=1",
            "ritual.summon.a.after: expected an array, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nafter=[1]",
            "ritual.summon.a.after[0]: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nmax-visits=1",
            "ritual.summon.a.max-visits: unknown key 'max-visits'; the authored surface is closed and does not ignore extras",
        ),
        (
            "[summon.a]\ncommand=['true']\nmax_visits=1",
            "ritual.summon.a.max_visits: expected a table, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nstate=1",
            "ritual.summon.a.state: expected a table, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nstate.'Bad Name'={kind='json', initial='invocation.x', previous='a.s'}",
            "ritual.summon.a.state.Bad Name: name must not contain whitespace",
        ),
        (
            "[summon.a]\ncommand=['true']\nstate.s={kind='json', initial='project.x', previous='a.s'}",
            "ritual.summon.a.state.s.initial: invalid recurrence annotation: initial must name a declared producer slot",
        ),
        (
            "[summon.a]\ncommand=['true']\nstate.s={kind='json', initial='invocation', previous='a.s'}",
            "ritual.summon.a.state.s.initial: invalid recurrence annotation: reference requires a source and value",
        ),
        (
            "[summon.a]\ncommand=['true']\nstate.s={kind='json', initial=1, previous='a.s'}",
            "ritual.summon.a.state.s.initial: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nstate.s={kind='json', initial='invocation.x', previous=1}",
            "ritual.summon.a.state.s.previous: expected a string, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nstate.s={kind='json', initial='invocation.x', previous='a.s', extra=1}",
            "ritual.summon.a.state.s.extra: unknown key 'extra'; the authored surface is closed and does not ignore extras",
        ),
        (
            "[summon.a]\ncommand=['true']\nstate.s=1",
            "ritual.summon.a.state.s: expected a table, found integer",
        ),
        (
            "[gather.g]\nexpansion='e'\nmember-slot='m'\nslots.population={kind='file', path='/x'}",
            "ritual.gather.g.slots.population: a gather slot is engine-produced and has no filesystem path adapter",
        ),
        (
            "[gather.g]\nexpansion='e'\nmember-slot='m'\nslots.other={kind='collection'}",
            "ritual.gather.g.slots.other: gather slot 'other' is not defined; V0.0.1 defines only the 'population' Gather output, and richer projections require a future giwri_schema version",
        ),
        (
            "[gather.g]\nexpansion='e'\nmember-slot='m'\nslots={}",
            "ritual.gather.g: the V0.0.1 Gather declares exactly the 'population' collection output, and this gather's 'slots' table never declares it",
        ),
        (
            "[group.g]\nmembers=['a']\noutcomes={}",
            "ritual.group.g.outcomes: invalid gate outcome: group outcomes must not be empty",
        ),
        (
            "[group.g]\nmembers=['a']\noutcomes.'Bad Name'='empty'",
            "ritual.group.g.outcomes.Bad Name: name must not contain whitespace",
        ),
        (
            "[group.g]\nmembers=['a']\noutcomes.x='never'",
            "ritual.group.g.outcomes.x: invalid gate outcome: unknown special outcome",
        ),
        (
            "[group.g]\nmembers=['a']\noutcomes.x={all=1}",
            "ritual.group.g.outcomes.x.all: expected a string, found integer",
        ),
        (
            "[group.g]\nmembers=['a']\noutcomes.x={any=1}",
            "ritual.group.g.outcomes.x.any: expected a string, found integer",
        ),
        (
            "[group.g]\nmembers=['a']\noutcomes.x={at-least=1, of=1}",
            "ritual.group.g.outcomes.x.of: expected a string, found integer",
        ),
        (
            "[group.g]\nmembers=['a']\noutcomes.x={fewer-than=1, of=[1]}",
            "ritual.group.g.outcomes.x.of[0]: expected a string, found integer",
        ),
        (
            "[group.g]\nmembers=['a']\noutcomes.x={at-least='x', of='a'}",
            "ritual.group.g.outcomes.x.at-least: invalid gate outcome: percentage must be a decimal followed by %",
        ),
        (
            "[group.g]\nmembers=['a']\noutcomes.x={all='a', extra=1}",
            "ritual.group.g.outcomes.x.extra: unknown key 'extra'; the authored surface is closed and does not ignore extras",
        ),
        (
            "[group.g]\nmembers=[1]\noutcomes.x='empty'",
            "ritual.group.g.members[0]: expected a string, found integer",
        ),
        (
            "[group.g]\nmembers=['a']\nfail-fast=1\noutcomes.x='empty'",
            "ritual.group.g.fail-fast: expected a table, found integer",
        ),
        (
            "[group.g]\nmembers=['a']\nfail-fast={stop-on=[1]}\noutcomes.x='empty'",
            "ritual.group.g.fail-fast.stop-on[0]: expected a string, found integer",
        ),
        (
            "[group.g]\nmembers=['a']\nfail-fast={stop-on=['x'], tolerate='q'}\noutcomes.x='empty'",
            "ritual.group.g.fail-fast.tolerate: invalid gate outcome: percentage must be a decimal followed by %",
        ),
        (
            "[group.g]\nmembers=['a']\nfail-fast={stop-on=['x'], extra=1}\noutcomes.x='empty'",
            "ritual.group.g.fail-fast.extra: unknown key 'extra'; the authored surface is closed and does not ignore extras",
        ),
        (
            "[group.g]\nmembers=['a']\nfail_fast={stop_on=['x'], extra=1}\noutcomes.x='empty'",
            "ritual.group.g.fail_fast: unknown key 'fail_fast'; the authored surface is closed and does not ignore extras",
        ),
        (
            "[group.g]\nmembers=1\noutcomes.x='empty'",
            "ritual.group.g.members: expected an array, found integer",
        ),
        (
            "[group.g]\nmembers=['a']\noutcomes=1",
            "ritual.group.g.outcomes: expected a table, found integer",
        ),
        (
            "[group.g]\nmembers=['a']\noutcomes.x='empty'\nextra=1",
            "ritual.group.g.extra: unknown key 'extra'; the authored surface is closed and does not ignore extras",
        ),
        (
            "[expansion.e]\ntemplate=1\ncollection='a.b'\nkey='k'",
            "ritual.expansion.e.template: expected a string, found integer",
        ),
        (
            "[expansion.e]\ntemplate='t'\ncollection=1\nkey='k'",
            "ritual.expansion.e.collection: expected a string, found integer",
        ),
        (
            "[expansion.e]\ntemplate='t'\ncollection='a.b'\nkey=1",
            "ritual.expansion.e.key: expected a string, found integer",
        ),
        (
            "[expansion.e]\ntemplate='t'\ncollection='a.b'\nkey='k'\nextra=1",
            "ritual.expansion.e.extra: unknown key 'extra'; the authored surface is closed and does not ignore extras",
        ),
        (
            "default-runtime=1",
            "ritual.default-runtime: expected a string, found integer",
        ),
        (
            "default_runtime=1",
            "ritual.default_runtime: unknown key 'default_runtime'; the authored surface is closed and does not ignore extras",
        ),
        (
            "diagnostic-capture=1",
            "ritual.diagnostic-capture: unknown key 'diagnostic-capture'; the authored surface is closed and does not ignore extras",
        ),
        (
            "diagnostic_capture=1",
            "ritual.diagnostic_capture: expected a string, found integer",
        ),
        (
            "argument=1",
            "ritual.argument: expected a table, found integer",
        ),
        (
            "runtime=1",
            "ritual.runtime: expected a table, found integer",
        ),
        ("summon=1", "ritual.summon: expected a table, found integer"),
        ("gather=1", "ritual.gather: expected a table, found integer"),
        ("group=1", "ritual.group: expected a table, found integer"),
        (
            "expansion=1",
            "ritual.expansion: expected a table, found integer",
        ),
        (
            "[summon.a]\ncommand=['true']\nslots.state={kind='file', path='/out'}",
            "ritual.summon.a.slots.state: 'state' is a reserved slot name",
        ),
        (
            "[gather.g]\nexpansion='e'\nmember-slot='m'\nslots.population={kind='file'}",
            "ritual.gather.g.slots.population: gather slot 'population' declares kind 'file', but a 'file' or 'tree' Gather slot would claim materialization semantics this schema version has not defined",
        ),
        (
            "[summon.project]\ncommand=['true']",
            "ritual.summon.project: 'project' is a reserved producer name",
        ),
    ] {
        let error = ritual(body).unwrap_err();
        assert_eq!(error.to_string(), message, "{body}");
    }
}
