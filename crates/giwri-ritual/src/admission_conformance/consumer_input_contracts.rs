use giwri_grammar::ConsumerRitual;
use giwri_ritual::{ConsumerGraph, ConsumerInputError, validate_consumer_inputs};

fn graph(body: &str) -> Result<ConsumerGraph, giwri_ritual::ConsumerGraphError> {
    let text = format!(
        "name='test'\nentries=['source']\n[argument.label]\nkind='json'\nshape={{type='string',max_bytes=20}}\n[summon.source]\ncommand=['true']\nslots.file={{kind='file',path='/out'}}\noutcomes.pick={{exit=0}}\noutcomes.other={{exit=1}}\n[summon.consumer]\ncommand=['true']\n{body}"
    );
    let value: toml::Value = toml::from_str(&text).unwrap();
    ConsumerGraph::from_ritual(&ConsumerRitual::from_authored(&value, "ritual").unwrap())
}

#[test]
fn inputs_require_declared_sources_and_suitable_delivery() {
    assert!(graph("input=[{from='invocation.label',env='LABEL'},{from='source.file',target='/in',access='read'}]\nstdin={from='source.file'}").is_ok());
    for body in [
        "input=[{from='invocation.missing',env='LABEL'}]",
        "input=[{from='source.missing',target='/in',access='read'}]",
        "input=[{from='source.file',env='VALUE'}]",
        "input=[{from='invocation.label',target='/in',access='read'}]\nstdin={from='invocation.label'}",
        "input=[{from='source.state.missing',target='/in',access='read'}]",
        "input=[{from='source.iteration.number',env='N'}]",
    ] {
        assert!(graph(body).is_err(), "{body}");
    }
}

#[test]
fn environment_deliveries_refuse_duplicate_and_engine_owned_names() {
    assert!(
        graph(
            "input=[{from='invocation.label',env='VALUE'},{from='invocation.label',env='VALUE'}]"
        )
        .is_err()
    );
    assert!(graph("input=[{from='invocation.label',env='GIWRI_SCOPE_IN'}]").is_err());
}

#[test]
fn environment_delivery_does_not_replace_runtime_environment() {
    let source = "name='test'\nentries=['only']\ndefault-runtime='local'\n[runtime.local.env]\nVALUE='fixed'\n[argument.label]\nkind='json'\nshape={type='string',max_bytes=20}\n[summon.only]\ncommand=['true']\ninput=[{from='invocation.label',env='VALUE'}]";
    let value: toml::Value = toml::from_str(source).unwrap();
    let ritual = ConsumerRitual::from_authored(&value, "ritual").unwrap();
    assert!(ConsumerGraph::from_ritual(&ritual).is_err());
}

#[test]
fn a_guarded_current_occurrence_input_is_refused_as_optional_by_the_grammar() {
    let text = "name='test'\nentries=['source']\n[summon.source]\ncommand=['true']\nslots.file={kind='file',path='/out'}\noutcomes.pick={exit=0}\n[summon.consumer]\ncommand=['true']\ninput=[{from='source.file',target='/in',access='read',optional=true,when={producer='source',outcome='pick'}}]";
    let value: toml::Value = toml::from_str(text).unwrap();
    let error = ConsumerRitual::from_authored(&value, "ritual").unwrap_err();
    assert!(
        error.to_string().contains("must be required semantic data"),
        "{error}"
    );
}

#[test]
fn guarded_current_occurrence_inputs_validate_exact_classifier_membership() {
    assert!(graph(
        "input=[{from='source.file',target='/in',access='read',when={producer='source',outcome='pick'}}]"
    ).is_ok());
    for bad in [
        "input=[{from='source.file',target='/in',access='read',when={producer='source',outcome='missing'}}]",
        "input=[{from='source.file',target='/in',access='read',when={producer='source',disposition='resolved'}}]",
    ] {
        assert!(graph(bad).is_err(), "{bad}");
    }
}

fn inputs(body: &str) -> Result<(), ConsumerInputError> {
    let text = format!(
        "name='test'\nentries=['source']\n[argument.label]\nkind='json'\nshape={{type='string',max_bytes=20}}\n[summon.source]\ncommand=['true']\nslots.file={{kind='file',path='/out'}}\nslots.flag={{kind='json',path='/flag',shape={{type='boolean'}}}}\n[summon.snapshot]\ncapture={{source='external/'}}\nslots.tree={{kind='tree'}}\n[summon.items]\ncommand=['true']\nslots.list={{kind='collection',path='/out'}}\n[summon.worker]\ncommand=['true']\n[expansion.site]\ntemplate='worker'\ncollection='items.list'\nkey='id'\n[gather.all]\nexpansion='site'\nmember-slot='out'\n[summon.consumer]\ncommand=['true']\n{body}"
    );
    let value: toml::Value = toml::from_str(&text).unwrap();
    validate_consumer_inputs(&ConsumerRitual::from_authored(&value, "ritual").unwrap())
}

#[test]
fn each_undeliverable_input_names_its_reason() {
    for (body, reason) in [
        (
            "input=[{evidence-from='snapshot.tree',target='/in',access='read'}]",
            "evidence requires a command Summon",
        ),
        (
            "input=[{evidence-from='source.missing',target='/in',access='read'}]",
            "unknown evidence slot",
        ),
        (
            "input=[{from='nobody.disposition',target='/in',access='read'}]",
            "unknown disposition producer",
        ),
        (
            "input=[{from='source.disposition.other',target='/in',access='read'}]",
            "unknown disposition field",
        ),
        (
            // A site has no labels: it selects no authored outcome.
            "input=[{from='site.disposition.outcomes',target='/in',access='read'}]",
            "unknown disposition field",
        ),
        (
            "input=[{from='expansion.item.title',target='/in',access='read'}]",
            "an expansion item has no declared JSON field",
        ),
        (
            "input=[{from='all.population',env='P'}]",
            "environment delivery requires a constrained JSON scalar",
        ),
        (
            "stdin={from='all.population'}",
            "stdin requires an immutable file",
        ),
        (
            "input=[{from='all.population.members',target='/in',access='read'}]",
            "a Gather's population has no declared JSON field",
        ),
        (
            "input=[{from='all.other',target='/in',access='read'}]",
            "unknown input source",
        ),
        (
            "input=[{from='source.iteration.number',env='N'}]",
            "iteration source requires a bounded loop entry",
        ),
        (
            "input=[{from='consumer.iteration.number',env='N'}]\nmax_visits={from='invocation.label'}",
            "iteration source requires a bounded integer budget",
        ),
    ] {
        assert_eq!(
            inputs(body).map_err(|error| error.reason),
            Err(reason),
            "{body}"
        );
    }
}

#[test]
fn delivered_sources_that_carry_a_contract_are_accepted() {
    for body in [
        "input=[{evidence-from='source.flag',env='FLAG'}]",
        "input=[{from='all.population',target='/in',access='read'}]",
        "input=[{from='site.disposition',target='/in',access='read'}]",
        "input=[{from='site.disposition.disposition',target='/in',access='read'}]",
        "input=[{from='site.disposition.detail',target='/in',access='read'}]",
        "input=[{from='site.disposition.n',target='/in',access='read'}]",
        "input=[{from='site.disposition.schema',target='/in',access='read'}]",
        "input=[{from='source.disposition.outcomes',target='/in',access='read'}]",
    ] {
        assert_eq!(inputs(body), Ok(()), "{body}");
    }
}

#[test]
fn only_a_scalar_argument_is_deliverable_through_the_environment() {
    for shape in [
        "{type='integer',min=1,max=3}",
        "{type='enum',values=['a','b']}",
        "{type='object',fields={a={type='boolean'}}}",
    ] {
        let text = format!(
            "name='test'\nentries=['consumer']\n[argument.n]\nkind='json'\nshape={shape}\n[summon.consumer]\ncommand=['true']\ninput=[{{from='invocation.n',env='N'}}]"
        );
        let value: toml::Value = toml::from_str(&text).unwrap();
        let checked =
            validate_consumer_inputs(&ConsumerRitual::from_authored(&value, "ritual").unwrap());
        // An object has no single environment spelling.
        let refusal = checked.err().map(|error| error.reason);
        let expected = shape
            .contains("object")
            .then_some("environment delivery requires a constrained JSON scalar");
        assert_eq!(refusal, expected, "{shape}");
    }
}
