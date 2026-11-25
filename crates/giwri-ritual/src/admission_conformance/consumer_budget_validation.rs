use giwri_grammar::{ConsumerRitual, Name};
use giwri_ritual::{ConsumerGraph, validate_loop_budgets};

fn ritual(shape: Option<&str>, argument: &str) -> ConsumerRitual {
    let declaration = shape.map_or(String::new(), |shape| {
        format!("[argument.rounds]\nkind='json'\n{shape}\n")
    });
    let text = format!(
        "name='test'\nentries=['loop']\n{declaration}[summon.loop]\ncommand=['true']\nmax_visits={{from='invocation.{argument}'}}\nagain={{producer='loop',outcome='retry'}}\noutcomes.ok={{exit=0}}\noutcomes.retry={{exit=1}}\n"
    );
    let value: toml::Value = toml::from_str(&text).unwrap();
    ConsumerRitual::from_authored(&value, "ritual").unwrap()
}

#[test]
fn accepts_constrained_integer_budget_and_reports_maximum() {
    let ritual = ritual(Some("shape={type='integer',min=1,max=9}"), "rounds");
    let budgets = validate_loop_budgets(&ritual).unwrap();
    assert_eq!(budgets[&Name::new("loop").unwrap()], 9);
    ConsumerGraph::from_ritual(&ritual).unwrap();
}

#[test]
fn refuses_missing_unbounded_or_out_of_range_budgets() {
    for shape in [
        None,
        Some(""),
        Some("shape={type='boolean'}"),
        Some("shape={type='integer',min=0,max=9}"),
        Some("shape={type='integer',min=1,max=101}"),
    ] {
        let ritual = ritual(shape, "rounds");
        assert!(validate_loop_budgets(&ritual).is_err(), "{shape:?}");
        assert!(ConsumerGraph::from_ritual(&ritual).is_err(), "{shape:?}");
    }
}
