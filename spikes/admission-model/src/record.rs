//! Records every Ritual the test suite compiles, with the default preset's
//! verdict on it, as expectations for the production validator.
//!
//! Regenerate the committed fixture from the repository root with
//! `scripts/record-admission-expectations.sh`.

use crate::checker::check;
use crate::cohort::{CohortForm, Threshold};
use crate::config::Config;
use crate::model::Model;
use crate::ritual::{Atom, Disp, Pred, ResultSpec, Ritual, Source, SummonDecl};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Mutex;

static SEEN: Mutex<BTreeSet<u64>> = Mutex::new(BTreeSet::new());
thread_local!(static RECORDING: Cell<bool> = const { Cell::new(false) });

/// Write one case under `$ADMISSION_MODEL_RECORD`, if that is set.
pub fn record(r: &Ritual) {
    let Some(dir) = std::env::var_os("ADMISSION_MODEL_RECORD") else {
        return;
    };
    if RECORDING.replace(true) {
        return;
    }
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in format!("{r:?}").bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    let fresh = SEEN.lock().is_ok_and(|mut seen| seen.insert(hash));
    let case = fresh.then(|| case(r));
    RECORDING.set(false);
    let Some(case) = case else { return };
    let path = std::path::Path::new(&dir).join(format!("{}-{hash:016x}.toml", r.name));
    std::fs::write(path, case).expect("the recording directory is writable");
}

fn codes(r: &Ritual, cfg: Config) -> Vec<&'static str> {
    check(&Model::compile(r, &cfg))
        .refusals
        .iter()
        .map(|x| x.code)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// The loop each Summon is placed in under the refinement production
/// follows, by its entry's name; a Summon of the root scope is left out.
fn scopes(r: &Ritual) -> String {
    let m = Model::compile(r, &Config::rev8_3_refined());
    let placed: Vec<String> = m
        .nodes
        .iter()
        .zip(&m.scope)
        .filter(|(node, _)| node.kind == crate::model::Kind::Summon)
        .filter_map(|(node, scope)| {
            let entry = &m.nodes[m.loops[(*scope)?].entry].name;
            Some(format!("{:?} = {entry:?}", node.name))
        })
        .collect();
    format!("{{ {} }}", placed.join(", "))
}

fn case(r: &Ritual) -> String {
    let mut out = String::from("[[case]]\n");
    let _ = writeln!(out, "name = {:?}", r.name);
    let _ = writeln!(out, "codes = {:?}", codes(r, Config::default()));
    let _ = writeln!(out, "refined = {:?}", codes(r, Config::rev8_3_refined()));
    let _ = writeln!(out, "scopes = {}", scopes(r));
    match document(r) {
        Ok(text) => {
            let _ = writeln!(out, "ritual = '''\n{text}'''");
        }
        Err(why) => {
            let _ = writeln!(out, "not_authorable = {why:?}");
        }
    }
    for s in &r.summons {
        for a in &s.alphabet {
            let _ = writeln!(out, "[[case.result]]\nsummon = {:?}", s.name);
            let _ = writeln!(out, "disposition = {:?}", a.disp.name());
            let _ = writeln!(out, "labels = {:?}", Vec::from_iter(labels(a)));
            let _ = writeln!(out, "slots = {:?}", a.slots);
            if let Some(d) = &a.detail {
                let _ = writeln!(out, "detail = {d:?}");
            }
        }
    }
    out
}

fn labels(a: &ResultSpec) -> BTreeSet<String> {
    let mut labels: BTreeSet<String> = a.outcomes.iter().cloned().collect();
    labels.extend(a.outcome.clone());
    labels
}

fn source_text(s: &Source) -> String {
    match s {
        Source::Slot(p, slot) | Source::Evidence(p, slot) => format!("{p}.{slot}"),
        Source::Disposition(p) => format!("{p}.disposition"),
        Source::State(e, n) => format!("{e}.state.{n}"),
        Source::IterNumber(e) => format!("{e}.iteration.number"),
        Source::IterMax(e) => format!("{e}.iteration.max_visits"),
        Source::Invocation(n) => format!("invocation.{n}"),
        Source::Capture => "project.capture".into(),
        Source::Item => "expansion.item".into(),
    }
}

fn atoms<'a>(p: &'a Pred, out: &mut Vec<&'a Atom>) {
    match p {
        Pred::Atom(a) => out.push(a),
        Pred::All(v) | Pred::Any(v) => v.iter().for_each(|p| atoms(p, out)),
    }
}

/// What the Ritual says about each producer's slots and labels.
struct Surface {
    slots: BTreeMap<String, BTreeSet<String>>,
    labels: BTreeMap<String, BTreeSet<String>>,
    arguments: BTreeSet<String>,
    kinds: BTreeMap<String, &'static str>,
}

fn surface(r: &Ritual) -> Result<Surface, String> {
    let mut f = Surface {
        slots: BTreeMap::new(),
        labels: BTreeMap::new(),
        arguments: BTreeSet::new(),
        kinds: BTreeMap::new(),
    };
    for g in &r.gathers {
        f.slots
            .entry(g.name.clone())
            .or_default()
            .insert("population".into());
    }
    let mut sources: Vec<Source> = r.sites.iter().map(|s| s.collection.clone()).collect();
    let mut same: Vec<(String, String)> = Vec::new();
    for s in &r.summons {
        if !s.projections.is_empty() {
            return Err("projection".into());
        }
        for a in &s.alphabet {
            let slots = f.slots.entry(s.name.clone()).or_default();
            slots.extend(a.slots.iter().cloned());
            slots.extend(a.evidence.iter().cloned());
            f.labels
                .entry(s.name.clone())
                .or_default()
                .extend(labels(a));
        }
        for i in &s.inputs {
            sources.push(i.source.clone());
            if let Some((p, l)) = &i.selected_by {
                f.labels.entry(p.clone()).or_default().insert(l.clone());
            }
        }
        for st in &s.states {
            let key = format!("{}.state.{}", s.name, st.name);
            for side in [&st.initial, &st.previous] {
                sources.push(side.clone());
                same.push((key.clone(), source_text(side)));
            }
        }
        let mut all = vec![];
        for p in [&s.when, &s.again].into_iter().flatten() {
            atoms(p, &mut all);
        }
        for a in all {
            match a {
                Atom::Outcome(p, l) => {
                    f.labels.entry(p.clone()).or_default().insert(l.clone());
                }
                Atom::OutcomeAny(p, v) => f
                    .labels
                    .entry(p.clone())
                    .or_default()
                    .extend(v.iter().cloned()),
                _ => {}
            }
        }
    }
    // Every criterion label is declared on each member that declares any
    // outcome, so the authored surface can produce what the model counts.
    let cohorts = r
        .groups
        .iter()
        .map(|g| (g.fail_fast.as_ref(), &g.outcomes, g.members.clone()))
        .chain(
            r.gathers
                .iter()
                .map(|g| (None, &g.outcomes, vec![g.site.clone()])),
        );
    for (fail_fast, outcomes, members) in cohorts {
        let mut named: BTreeSet<String> = fail_fast
            .iter()
            .flat_map(|x| x.stop_on.iter().cloned())
            .collect();
        for (_, form) in outcomes {
            if let CohortForm::AtLeast(_, of) | CohortForm::FewerThan(_, of) = form {
                named.extend(of.iter().cloned());
            }
        }
        for m in &members {
            let m = r
                .sites
                .iter()
                .find(|s| &s.name == m)
                .map_or(m, |s| &s.template);
            if f.labels.get(m).is_some_and(|l| !l.is_empty()) {
                f.labels.get_mut(m).unwrap().extend(
                    named
                        .iter()
                        .filter(|n| !crate::cohort::is_disposition(n))
                        .cloned(),
                );
            }
        }
    }
    for s in &sources {
        match s {
            Source::Slot(p, slot) | Source::Evidence(p, slot) => {
                f.slots.entry(p.clone()).or_default().insert(slot.clone());
            }
            Source::Invocation(n) => {
                f.arguments.insert(n.clone());
            }
            _ => {}
        }
    }
    for s in &r.sites {
        f.kinds.insert(source_text(&s.collection), "collection");
    }
    for g in &r.gathers {
        f.kinds
            .insert(format!("{}.population", g.name), "collection");
    }
    for s in &r.summons {
        for i in &s.inputs {
            if i.source == Source::Capture {
                f.kinds.insert("project.capture".into(), "tree");
            }
        }
    }
    // A state and both its sources have one kind.
    for text in same.iter().map(|(_, b)| b) {
        if text == "project.capture" {
            f.kinds.insert(text.clone(), "tree");
        } else if text.starts_with("invocation.") {
            f.kinds.insert(text.clone(), "json");
        } else if text.ends_with(".disposition") || text.contains(".iteration.") {
            return Err("state over an engine value".into());
        }
    }
    loop {
        let mut changed = false;
        for (a, b) in &same {
            match (f.kinds.get(a).copied(), f.kinds.get(b).copied()) {
                (Some(x), Some(y)) if x != y => return Err("state kinds differ".into()),
                (Some(x), None) => {
                    f.kinds.insert(b.clone(), x);
                    changed = true;
                }
                (None, Some(y)) => {
                    f.kinds.insert(a.clone(), y);
                    changed = true;
                }
                _ => {}
            }
        }
        if !changed {
            return Ok(f);
        }
    }
}

fn kind(f: &Surface, text: &str) -> String {
    match f.kinds.get(text).copied().unwrap_or("file") {
        "json" => "kind = \"json\", shape = { type = \"string\", max_bytes = 64 }".into(),
        k => format!("kind = {k:?}"),
    }
}

fn document(r: &Ritual) -> Result<String, String> {
    let f = surface(r)?;
    let mut out = String::from("giwri_schema = \"0.6.0\"\n[ritual]\n");
    let _ = writeln!(out, "name = \"case\"\nentries = {:?}", entries(r));
    out.push_str("default-runtime = \"local\"\n[ritual.runtime.local]\n");
    out.push_str("[ritual.runtime.networked]\ncapabilities = [\"network\"]\n");
    for a in &f.arguments {
        let _ = writeln!(
            out,
            "[ritual.argument.{a}]\nkind = \"json\"\nshape = {{ type = \"string\", max_bytes = 64 }}"
        );
    }
    for s in &r.summons {
        if let Some(m) = s.max_visits {
            let _ = writeln!(
                out,
                "[ritual.argument.budget_{}]\nkind = \"json\"\nshape = {{ type = \"integer\", min = 1, max = {m} }}",
                s.name
            );
        }
    }
    for s in &r.summons {
        summon(r, &f, s, &mut out)?;
    }
    for s in &r.sites {
        let _ = writeln!(
            out,
            "[ritual.expansion.{}]\ntemplate = {:?}\ncollection = {:?}\nkey = \"id\"",
            s.name,
            s.template,
            source_text(&s.collection)
        );
    }
    for g in &r.gathers {
        let template = r
            .sites
            .iter()
            .find(|s| s.name == g.site)
            .map(|s| s.template.clone())
            .ok_or("gather without a site")?;
        let member = f
            .slots
            .get(&template)
            .and_then(|v| v.first().cloned())
            .unwrap_or_else(|| "unread".into());
        let _ = writeln!(
            out,
            "[ritual.gather.{}]\nexpansion = {:?}\nmember-slot = {member:?}",
            g.name, g.site
        );
        for s in &f.slots[&g.name] {
            let _ = writeln!(out, "slots.{s} = {{ kind = \"collection\" }}");
        }
        cohort(&g.outcomes, &mut out)?;
    }
    for g in &r.groups {
        let _ = writeln!(out, "[ritual.group.{}]\nmembers = {:?}", g.name, g.members);
        if let Some(x) = &g.fail_fast {
            let tolerate = if x.tolerate == Threshold::Count(0) {
                String::new()
            } else {
                format!(", tolerate = {}", threshold(&x.tolerate))
            };
            let _ = writeln!(
                out,
                "fail-fast = {{ stop-on = {}{tolerate} }}",
                criterion(&x.stop_on)
            );
        }
        cohort(&g.outcomes, &mut out)?;
    }
    Ok(out)
}

/// The Summons that wait for nothing on their first visit.
fn entries(r: &Ritual) -> Vec<String> {
    let waits = |s: &SummonDecl, source: &Source| match source {
        Source::Slot(..) | Source::Disposition(_) | Source::Evidence(..) => true,
        Source::State(e, _) | Source::IterNumber(e) | Source::IterMax(e) => e != &s.name,
        Source::Invocation(_) | Source::Capture | Source::Item => false,
    };
    r.summons
        .iter()
        .filter(|s| {
            s.when.is_none()
                && r.sites.iter().all(|x| x.template != s.name)
                && !s.inputs.iter().any(|i| !i.optional && waits(s, &i.source))
                && !s.states.iter().any(|st| waits(s, &st.initial))
        })
        .map(|s| s.name.clone())
        .collect()
}

fn threshold(t: &Threshold) -> String {
    match t {
        Threshold::Count(n) => n.to_string(),
        Threshold::Percent { num, den: 1 } => format!("\"{num}%\""),
        Threshold::Percent { num, den } => {
            let digits = den.ilog10() as usize;
            format!("\"{}.{:0digits$}%\"", num / den, num % den)
        }
    }
}

/// A criterion as typed atoms: an authored label as its name, a
/// disposition as `{ disposition = "…" }`.
fn criterion(of: &[String]) -> String {
    let atoms: Vec<String> = of
        .iter()
        .map(|name| {
            if crate::cohort::is_disposition(name) {
                format!("{{ disposition = {name:?} }}")
            } else {
                format!("{name:?}")
            }
        })
        .collect();
    format!("[{}]", atoms.join(", "))
}

fn cohort(outcomes: &[(String, CohortForm)], out: &mut String) -> Result<(), String> {
    for (name, form) in outcomes {
        let text = match form {
            CohortForm::AtLeast(t, of) => {
                format!("{{ at-least = {}, of = {} }}", threshold(t), criterion(of))
            }
            CohortForm::FewerThan(t, of) => {
                format!(
                    "{{ fewer-than = {}, of = {} }}",
                    threshold(t),
                    criterion(of)
                )
            }
            CohortForm::Vacuous => "\"vacuous\"".into(),
            CohortForm::Stopped => "\"stopped\"".into(),
            CohortForm::AtMost(..) | CohortForm::Completed => {
                return Err("removed cohort form".into());
            }
        };
        let _ = writeln!(out, "outcomes.{name} = {text}");
    }
    Ok(())
}

fn predicate(p: &Pred) -> Result<String, String> {
    let list = |v: &[Pred]| -> Result<String, String> {
        Ok(v.iter()
            .map(predicate)
            .collect::<Result<Vec<_>, _>>()?
            .join(", "))
    };
    Ok(match p {
        Pred::Atom(Atom::Outcome(p, l)) => format!("{{ producer = {p:?}, outcome = {l:?} }}"),
        Pred::Atom(Atom::OutcomeAny(p, v)) => {
            let each = v
                .iter()
                .map(|l| format!("{{ producer = {p:?}, outcome = {l:?} }}"))
                .collect::<Vec<_>>();
            format!("{{ any = [{}] }}", each.join(", "))
        }
        Pred::Atom(Atom::Disp(p, d, detail)) => {
            let detail = detail
                .as_ref()
                .map_or_else(String::new, |d| format!(", detail = {{ code = {d:?} }}"));
            format!(
                "{{ producer = {p:?}, disposition = {:?}{detail} }}",
                d.name()
            )
        }
        Pred::Atom(Atom::Resolved(p)) => {
            format!("{{ producer = {p:?}, disposition = \"resolved\" }}")
        }
        Pred::Atom(Atom::Exhausted(e)) => format!("{{ exhausted = {e:?} }}"),
        Pred::All(v) => format!("{{ all = [{}] }}", list(v)?),
        Pred::Any(v) => format!("{{ any = [{}] }}", list(v)?),
    })
}

fn summon(r: &Ritual, f: &Surface, s: &SummonDecl, out: &mut String) -> Result<(), String> {
    let _ = writeln!(out, "[ritual.summon.{}]\ncommand = [\"run\"]", s.name);
    if s.effects {
        out.push_str("runtime = \"networked\"\n");
    }
    if s.unsafe_retry {
        out.push_str("ambiguous_retry = \"unsafe\"\n");
    }
    if s.reuse_exact {
        out.push_str("reuse = \"exact\"\n");
    }
    if s.max_visits.is_some() {
        let _ = writeln!(
            out,
            "max_visits = {{ from = \"invocation.budget_{}\" }}",
            s.name
        );
    }
    for (key, p) in [("when", &s.when), ("again", &s.again)] {
        if let Some(p) = p {
            let _ = writeln!(out, "{key} = {}", predicate(p)?);
        }
    }
    for st in &s.states {
        let _ = writeln!(
            out,
            "state.{} = {{ {}, initial = {:?}, previous = {:?} }}",
            st.name,
            kind(f, &format!("{}.state.{}", s.name, st.name)),
            source_text(&st.initial),
            source_text(&st.previous)
        );
    }
    let mut inputs = Vec::new();
    let template = r.sites.iter().any(|x| x.template == s.name);
    if template && !s.inputs.iter().any(|i| i.source == Source::Item) {
        inputs
            .push("{ from = \"expansion.item\", target = \"/in/item\", access = \"read\" }".into());
    }
    for (n, i) in s.inputs.iter().enumerate() {
        let key = if matches!(i.source, Source::Evidence(..)) {
            "evidence-from"
        } else {
            "from"
        };
        let delivery = if matches!(i.source, Source::IterNumber(_) | Source::IterMax(_)) {
            format!("env = \"VALUE_{n}\"")
        } else {
            format!("target = \"/in/{n}\", access = \"read\"")
        };
        let optional = if i.optional { ", optional = true" } else { "" };
        let when = i.selected_by.as_ref().map_or_else(String::new, |(p, l)| {
            format!(", when = {{ producer = {p:?}, outcome = {l:?} }}")
        });
        inputs.push(format!(
            "{{ {key} = {:?}, {delivery}{optional}{when} }}",
            source_text(&i.source)
        ));
    }
    let _ = writeln!(out, "input = [{}]", inputs.join(", "));
    let empty = BTreeSet::new();
    let slots = f.slots.get(&s.name).unwrap_or(&empty);
    let gathered = r.gathers.iter().any(|g| {
        r.sites
            .iter()
            .any(|x| x.name == g.site && x.template == s.name)
    });
    if !slots.is_empty() || gathered {
        out.push_str("binding = [{ kind = \"create\", path = \"/out/\" }]\n");
    }
    for slot in slots {
        let _ = writeln!(
            out,
            "slots.{slot} = {{ path = \"/out/{slot}\", {} }}",
            kind(f, &format!("{}.{slot}", s.name))
        );
    }
    if gathered && slots.is_empty() {
        out.push_str("slots.unread = { path = \"/out/unread\", kind = \"file\" }\n");
    }
    outcomes(f, s, slots, out)
}

/// One exit code per resolved result, zero for an unlabelled one.
fn outcomes(
    f: &Surface,
    s: &SummonDecl,
    slots: &BTreeSet<String>,
    out: &mut String,
) -> Result<(), String> {
    let Some(declared) = f.labels.get(&s.name).filter(|l| !l.is_empty()) else {
        return Ok(());
    };
    let mut results: Vec<&ResultSpec> = s
        .alphabet
        .iter()
        .filter(|a| a.disp == Disp::Resolved)
        .collect();
    results.sort_by_key(|a| !labels(a).is_empty());
    let first = usize::from(results.first().is_none_or(|a| labels(a).is_empty()));
    if results.iter().filter(|a| labels(a).is_empty()).count() > 1 {
        return Err("several unlabelled results".into());
    }
    let code = |index: usize| index + usize::from(first == 1 && results.is_empty());
    let conditional: Vec<&String> = slots
        .iter()
        .filter(|slot| !results.iter().all(|a| a.slots.contains(slot)))
        .collect();
    let mut unused = results.len() + 1;
    for label in declared {
        let carrying: Vec<(usize, &&ResultSpec)> = results
            .iter()
            .enumerate()
            .filter(|(_, a)| labels(a).contains(label))
            .collect();
        let mut exits: Vec<usize> = carrying.iter().map(|(i, _)| code(*i)).collect();
        if exits.is_empty() {
            exits.push(unused);
            unused += 1;
        }
        let written: Vec<&&String> = conditional
            .iter()
            .filter(|slot| {
                !carrying.is_empty() && carrying.iter().all(|(_, a)| a.slots.contains(slot))
            })
            .collect();
        let listed = if written.is_empty() {
            String::new()
        } else {
            format!(", slots = {written:?}")
        };
        let _ = writeln!(out, "outcomes.{label} = {{ exit = {exits:?}{listed} }}");
    }
    Ok(())
}

/// Single-fault variants of a Ritual, for the differential sweep.
#[must_use]
pub fn mutations(r: &Ritual) -> Vec<Ritual> {
    let mut out = vec![];
    let mut add = |what: String, change: &dyn Fn(&mut Ritual)| {
        let mut m = r.clone();
        change(&mut m);
        if m != *r {
            m.name = format!("{}~{what}", r.name);
            out.push(m);
        }
    };
    for (i, s) in r.summons.iter().enumerate() {
        let n = &s.name;
        add(format!("{n}-no-when"), &|m| m.summons[i].when = None);
        add(format!("{n}-no-again"), &|m| m.summons[i].again = None);
        add(format!("{n}-no-max"), &|m| m.summons[i].max_visits = None);
        add(format!("{n}-max"), &|m| m.summons[i].max_visits = Some(3));
        add(format!("{n}-one"), &|m| {
            if m.summons[i].max_visits.is_some() {
                m.summons[i].max_visits = Some(1);
            }
        });
        add(format!("{n}-no-state"), &|m| m.summons[i].states.clear());
        add(format!("{n}-exact"), &|m| m.summons[i].reuse_exact = true);
        add(format!("{n}-effects"), &|m| m.summons[i].effects = true);
        add(format!("{n}-unsafe"), &|m| m.summons[i].unsafe_retry = true);
        add(format!("{n}-crash"), &|m| {
            let known = m.summons[i].alphabet.iter();
            if known.clone().all(|a| a.disp != Disp::ExecutionFailed) {
                m.summons[i].crash();
            }
        });
        for j in 0..s.inputs.len() {
            add(format!("{n}-no-input{j}"), &|m| {
                m.summons[i].inputs.remove(j);
            });
            add(format!("{n}-flip-input{j}"), &|m| {
                let input = &mut m.summons[i].inputs[j];
                if input.selected_by.is_none() {
                    input.optional = !input.optional;
                }
            });
        }
        for (key, p) in [("when", &s.when), ("again", &s.again)] {
            for (k, q) in p.iter().flat_map(variants).enumerate() {
                add(format!("{n}-{key}{k}"), &|m| {
                    let place = if key == "when" {
                        &mut m.summons[i].when
                    } else {
                        &mut m.summons[i].again
                    };
                    *place = Some(q.clone());
                });
            }
        }
        if r.summons.len() <= 8 {
            for p in &r.summons {
                for slot in p.alphabet.first().into_iter().flat_map(|a| a.slots.iter()) {
                    add(format!("{n}-reads-{}", p.name), &|m| {
                        m.summons[i].opt(&format!("{}.{slot}", p.name));
                    });
                }
                for l in p.alphabet.iter().flat_map(labels) {
                    add(format!("{n}-awaits-{}-{l}", p.name), &|m| {
                        m.summons[i].when = Some(crate::ritual::outcome(&p.name, &l));
                    });
                }
            }
        }
    }
    for i in 0..r.groups.len() {
        add(format!("group{i}-no-fail-fast"), &|m| {
            m.groups[i].fail_fast = None;
            m.groups[i]
                .outcomes
                .retain(|(_, f)| *f != CohortForm::Stopped);
        });
        add(format!("group{i}-trivial"), &|m| {
            let form = crate::cohort::at_least("0", &["resolved"]);
            m.groups[i].outcomes.push(("always".into(), form));
        });
        add(format!("group{i}-overlap"), &|m| {
            let form = crate::cohort::any_of("resolved");
            m.groups[i].outcomes.push(("some".into(), form));
        });
        add(format!("group{i}-short"), &|m| {
            m.groups[i].members.pop();
        });
    }
    for i in 0..r.gathers.len() {
        add(format!("gather{i}-trivial"), &|m| {
            let form = crate::cohort::at_least("0", &["resolved"]);
            m.gathers[i].outcomes.push(("always".into(), form));
        });
        add(format!("gather{i}-overlap"), &|m| {
            let form = crate::cohort::any_of("resolved");
            m.gathers[i].outcomes.push(("some".into(), form));
        });
    }
    for s in &r.sites {
        add(format!("{}-grouped", s.name), &|m| {
            let outcomes = vec![("done", crate::cohort::all("resolved"))];
            m.group("grouped", &[&s.name], None, outcomes);
        });
        add(format!("{}-fenced", s.name), &|m| {
            let stop = crate::ritual::fail_fast(&["execution_failed"], Threshold::Count(0));
            let outcomes = vec![("done", crate::cohort::all("resolved"))];
            m.group("grouped", &[&s.name], stop, outcomes);
        });
    }
    out
}

fn variants(p: &Pred) -> Vec<Pred> {
    let mut out = vec![];
    match p {
        Pred::Atom(a) => {
            let producer = match a {
                Atom::Outcome(p, _) | Atom::OutcomeAny(p, _) | Atom::Disp(p, ..) => Some(p),
                Atom::Resolved(_) | Atom::Exhausted(_) => None,
            };
            if let Some(p) = producer {
                out.push(crate::ritual::after(p));
                out.push(crate::ritual::disp(p, Disp::ExecutionFailed, None));
            }
        }
        Pred::All(v) | Pred::Any(v) => {
            let any = matches!(p, Pred::Any(_));
            let rebuild = |v: Vec<Pred>| if any { Pred::Any(v) } else { Pred::All(v) };
            out.push(if any {
                Pred::All(v.clone())
            } else {
                Pred::Any(v.clone())
            });
            for (i, child) in v.iter().enumerate() {
                if v.len() > 1 {
                    let mut rest = v.clone();
                    rest.remove(i);
                    out.push(rebuild(rest));
                }
                for changed in variants(child) {
                    let mut all = v.clone();
                    all[i] = changed;
                    out.push(rebuild(all));
                }
            }
        }
    }
    out
}

/// Record every specimen's mutations.
pub fn record_mutations(specimens: &[Ritual]) {
    // Larger Rituals multiply the search without adding a shape.
    for r in specimens.iter().filter(|r| r.summons.len() <= 11) {
        for m in mutations(r) {
            // A mutation the model has no verdict on is not a case.
            let _ = std::panic::catch_unwind(|| record(&m));
            RECORDING.set(false);
        }
    }
}
