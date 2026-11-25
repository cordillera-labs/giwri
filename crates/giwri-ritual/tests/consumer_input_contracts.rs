use giwri_grammar::ConsumerRitual;
use giwri_ritual::ConsumerGraph;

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
