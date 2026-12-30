use giwri_grammar::{AdmissionValuePath, AdmissionValueSource, ConsumerRitual, Name};
use giwri_ritual::ConsumerGraph;

fn graph(input: &str, with_group: bool) -> Result<ConsumerGraph, giwri_ritual::ConsumerGraphError> {
    let group = if with_group {
        "[group.g]\nmembers=['source']\noutcomes.pass={all='pass'}\n"
    } else {
        ""
    };
    let text = format!(
        "name='test'\nentries=['source']\n[summon.source]\ncommand=['true']\nslots.verdict={{kind='json',path='/out',shape={{type='object',fields={{ok={{type='boolean'}}}}}}}}\noutcomes.pass={{exit=0}}\noutcomes.fail={{exit=1}}\n{group}[summon.consumer]\ncommand=['true']\ninput=[{{from='{input}',target='/in',access='read'}}]"
    );
    let value: toml::Value = toml::from_str(&text).unwrap();
    ConsumerGraph::from_ritual(&ConsumerRitual::from_authored(&value, "ritual").unwrap())
}

fn disposition_path(path: &AdmissionValuePath) -> bool {
    matches!(path.source, AdmissionValueSource::Disposition(ref name) if name == &Name::new("source").unwrap())
}

#[test]
fn disposition_projection_checks_known_top_level_fields() {
    let parsed = AdmissionValuePath::parse("source.disposition.not_a_field").unwrap();
    assert!(disposition_path(&parsed));
    assert_eq!(parsed.fields[0].as_str(), "not_a_field");

    for path in [
        "source.disposition.disposition",
        "source.disposition.outcomes",
        "source.disposition.detail",
        "source.disposition.schema",
    ] {
        assert!(graph(path, false).is_ok(), "valid Summon field: {path}");
    }
    for path in ["g.disposition.outcomes", "g.disposition.n"] {
        assert!(graph(path, true).is_ok(), "valid cohort field: {path}");
    }
    assert!(
        graph("source.disposition.detail.code", false).is_err(),
        "nothing beneath a disposition field is declared"
    );
    assert!(
        graph("source.disposition.outcome", false).is_err(),
        "a Summon delivers its outcome set, not the historical singular outcome"
    );
    assert!(
        graph("g.disposition.outcome", true).is_err(),
        "a cohort delivers its outcome set, not one outcome"
    );
    assert!(
        graph("g.disposition.not_a_field", true).is_err(),
        "an undeclared cohort result field must be refused"
    );
    assert!(
        graph("source.disposition.not_a_field", false).is_err(),
        "an undeclared top-level disposition field must be refused"
    );
}
