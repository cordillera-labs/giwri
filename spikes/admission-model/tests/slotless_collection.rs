//! An expansion site requires its collection slot, not merely a settled
//! collection producer (plan §4.9 item 2: "Its `collection` is a requirement").
//!
//! `split` can resolve `none` without the `items` collection. Then no
//! Expansion, member, or Gather fact may exist, so the "fallback or gathered
//! result" join below is exclusive and must be accepted.
mod common;

use admission_model::cohort::all;
use admission_model::config::Config;
use admission_model::ritual::{any, outcome, Ritual};
use common::{assert_holds, model, run};

fn fallback_or_gathered() -> Ritual {
    let mut r = Ritual::new("fallback-or-gathered");
    r.summon("split")
        .input("project.capture")
        .out("some", &["items"])
        .out("none", &["note"]);
    r.site("fan", "w", "split.items", &[0, 1, 2]);
    r.summon("w").input("expansion.item").out("ok", &["v"]);
    r.gather("gw", "fan", vec![("ok", all("ok"))]);
    r.summon("report")
        .when(any(vec![outcome("split", "none"), outcome("gw", "ok")]))
        .ok(&[]);
    r
}

#[test]
fn a_site_is_not_admitted_when_its_collection_is_absent() {
    let m = model(&fallback_or_gathered(), Config::default());
    let (c, _e, p) = run(&m, &[]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}
