#![allow(dead_code)]

use admission_model::checker::{check, CheckReport};
use admission_model::config::Config;
use admission_model::explore::{explore, Exploration, LeafClass, Props};
use admission_model::model::Model;
use admission_model::ritual::Ritual;

pub fn model(r: &Ritual, cfg: Config) -> Model {
    Model::compile(r, &cfg)
}

pub fn run<'m>(m: &'m Model, budgets: &[(&str, u32)]) -> (CheckReport, Exploration<'m>, Props) {
    let c = check(m);
    let mut e = explore(m, budgets);
    let p = e.properties(&c.flagged);
    eprintln!(
        "[{}] budgets {budgets:?}: {} states, {} terminals; checker sizes {:?}",
        m.name, p.states, p.terminals, c.sizes
    );
    (c, e, p)
}

pub fn assert_holds(p: &Props) {
    assert!(p.all_hold(), "properties failed: {p:#?}");
}

/// Multiset of leaf classes of one terminal.
pub fn classes(e: &Exploration, t: &admission_model::engine::St) -> Vec<LeafClass> {
    let mut v: Vec<LeafClass> = e.leaves(t).into_iter().map(|l| l.class).collect();
    v.sort();
    v
}

pub fn run_env<'m>(
    m: &'m Model,
    budgets: &[(&str, u32)],
    env: admission_model::engine::Env,
) -> (CheckReport, Exploration<'m>, Props) {
    let c = check(m);
    let mut e = admission_model::explore::explore_env(m, budgets, env);
    let p = e.properties(&c.flagged);
    eprintln!(
        "[{}] budgets {budgets:?} env {env:?}: {} states, {} terminals; held {}, conflicts {}, recovered {}",
        m.name, p.states, p.terminals, p.held_terminals, p.conflict_terminals, p.recovered_after_crash
    );
    (c, e, p)
}
