//! The single-loop shapes production's first explorer refused as outside its
//! subset. These are the verdicts its replacement must reach.

mod common;

use admission_model::checker::check;
use admission_model::config::Config;
use admission_model::ritual::{after, exhausted, outcome, Ritual};
use common::{assert_holds, model, run};

fn exhaustion_route() -> Ritual {
    let mut r = Ritual::new("exhaustion-route");
    r.summon("compiler")
        .max(3)
        .again(outcome("compiler", "rebuild"))
        .input("project.capture")
        .out("shipped", &["bundle"])
        .out("rebuild", &[])
        .crash();
    r.summon("archive")
        .when(outcome("compiler", "shipped"))
        .input("compiler.bundle")
        .ok(&[])
        .crash();
    r.summon("escalate")
        .when(exhausted("compiler"))
        .ok(&[])
        .crash();
    r
}

fn assert_sound(r: &Ritual) {
    let m = model(r, Config::default());
    let verdict = check(&m);
    assert!(verdict.accepted(), "{:?}", verdict.refusals);
    let (_, _, properties) = run(&m, &[("compiler", 3)]);
    assert_holds(&properties);
}

#[test]
fn two_consumers_of_one_exhaustion_are_accepted() {
    let mut r = exhaustion_route();
    r.summon("report")
        .when(exhausted("compiler"))
        .ok(&[])
        .crash();
    assert_sound(&r);
}

#[test]
fn a_consumer_of_the_resolved_disposition_is_accepted() {
    let mut r = exhaustion_route();
    r.summon("audit")
        .when(after("compiler"))
        .input("compiler.bundle")
        .ok(&[])
        .crash();
    assert_sound(&r);
}
