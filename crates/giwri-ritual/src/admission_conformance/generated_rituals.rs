//! Random Rituals, checked two ways.
//!
//! The root of a Ritual is checked by asking about one node at a time. The
//! reference explores every combination of all its nodes' statuses, which is
//! simple to trust and can only be done for a few nodes. Both must give the
//! same findings: the same refusals, and the same claims, occurrences, and
//! classifications of inputs.
//!
//! Every small Ritual of one simple shape is checked, and a random sample of
//! larger ones with every feature the root's checks look at. A difference is
//! reduced to a small Ritual before it is reported, with the seed that made
//! it. Past the reach of the reference, unrelated Rituals put side by side must
//! have the findings each has alone, and new names must change nothing.
//!
//! A longer run than the default one:
//!
//! ```text
//! GIWRI_GENERATED_RITUALS=100000 GIWRI_GENERATED_SEED=7 GIWRI_GENERATED_STATES=50000 \
//!     GIWRI_EXHAUSTIVE_STEPS=4 cargo test -p giwri-ritual --release generated_rituals -- --nocapture
//! ```
//!
//! The same graphs time the check. The time is printed and never asserted; what
//! is asserted is how many combinations and moves it takes:
//!
//! ```text
//! GIWRI_GENERATED_STEPS=1000 cargo test -p giwri-ritual --release work_grows -- --nocapture
//! ```

use super::across_threads;
use crate::admission_model::AdmissionModel;
use crate::admission_reachability::{ClaimBy, ExplorationLimits, Findings, Reachability};
use crate::consumer_ritual_validation::{Analysis, analyzed};
use giwri_grammar::ConsumerRitual;
use giwri_ritual::{
    ConsumerRefusal, ConsumerRefusalCode, MAX_SCOPE_TRANSITIONS, derive_result_alphabets,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::time::Instant;

/// A small deterministic generator (`SplitMix64`), so a seed is a test case.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, count: usize) -> usize {
        let count = u64::try_from(count).unwrap();
        usize::try_from(self.next() % count).unwrap()
    }

    /// True `percent` times in a hundred.
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

/// What a condition says of an earlier node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Said {
    /// `ok`, `no`, or `odd`, for a node that declares it.
    Outcome(&'static str),
    Disposition(&'static str),
    /// The loop entered at the node ran out of visits.
    Exhausted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reads {
    Slot,
    Disposition,
    Evidence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Read {
    from: usize,
    what: Reads,
    optional: bool,
    guard: Option<(usize, &'static str)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Step {
    after: BTreeSet<usize>,
    /// Alternatives of conditions; none is no `when`.
    when: Vec<Vec<(usize, Said)>>,
    reads: Vec<Read>,
    /// It declares the outcomes `ok`, `no`, and `odd`.
    gate: bool,
    /// It is a loop's entry, which this later node or itself repeats.
    again: Option<usize>,
    exact: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Step(Step),
    Group {
        members: BTreeSet<usize>,
        /// Stop once more members than this went wrong.
        tolerate: Option<usize>,
        /// Which outcome forms it declares, by position in [`FORMS`].
        forms: BTreeSet<usize>,
    },
    /// An expansion over a node's collection, with its template.
    Site {
        items: usize,
        template: usize,
    },
    Gather {
        site: usize,
        forms: BTreeSet<usize>,
    },
}

/// Cohort outcomes, as (label, form).
const FORMS: [(&str, &str); 6] = [
    ("ok", "{all={disposition='resolved'}}"),
    (
        "no",
        "{any={disposition=['execution_failed','contract_failed']}}",
    ),
    ("odd", "{at-least='50%',of={disposition='resolved'}}"),
    ("few", "{fewer-than=2,of={disposition='resolved'}}"),
    ("good", "{all='ok'}"),
    ("bad", "{any='no'}"),
];

const FAILED: Said = Said::Disposition("execution_failed");

type Graph = Vec<Node>;

/// How a graph's nodes are called.
type Named<'a> = &'a dyn Fn(usize) -> String;

fn render(parts: &[(&Graph, Named<'_>)]) -> String {
    let mut entries = Vec::new();
    let mut text = String::new();
    for (graph, name) in parts {
        render_graph(graph, name, &mut entries, &mut text);
    }
    format!(
        "name='generated'\nentries=[{}]\ndefault-runtime='local'\n[argument.rounds]\nkind='json'\nshape={{type='integer',min=1,max=3}}\n{text}[runtime.local]\n",
        entries.join(",")
    )
}

fn render_graph(graph: &Graph, name: Named<'_>, entries: &mut Vec<String>, text: &mut String) {
    let templates: BTreeSet<usize> = graph
        .iter()
        .filter_map(|node| match node {
            Node::Site { template, .. } => Some(*template),
            _ => None,
        })
        .collect();
    let forms = |forms: &BTreeSet<usize>| {
        forms.iter().fold(String::new(), |mut text, &form| {
            let (label, rule) = FORMS[form];
            writeln!(text, "outcomes.{label}={rule}").unwrap();
            text
        })
    };
    for (index, node) in graph.iter().enumerate() {
        let own = name(index);
        match node {
            Node::Step(step) => {
                writeln!(text, "[summon.{own}]\ncommand=['true']").unwrap();
                let waits = !step.after.is_empty()
                    || !step.when.is_empty()
                    || step.reads.iter().any(|read| !read.optional);
                if !waits && !templates.contains(&index) {
                    entries.push(format!("'{own}'"));
                }
                render_step(text, step, name, templates.contains(&index));
            }
            Node::Group {
                members,
                tolerate,
                forms: declared,
            } => {
                let members: Vec<_> = members
                    .iter()
                    .map(|&member| format!("'{}'", name(member)))
                    .collect();
                writeln!(text, "[group.{own}]\nmembers=[{}]", members.join(",")).unwrap();
                if let Some(tolerate) = tolerate {
                    writeln!(text, "fail-fast={{stop-on={{disposition=['execution_failed','contract_failed']}},tolerate={tolerate}}}\noutcomes.stopped='stopped'").unwrap();
                }
                text.push_str(&forms(declared));
            }
            Node::Site { items, template } => {
                writeln!(
                    text,
                    "[expansion.{own}]\ntemplate='{}'\ncollection='{}.items'\nkey='id'",
                    name(*template),
                    name(*items)
                )
                .unwrap();
            }
            Node::Gather {
                site,
                forms: declared,
            } => {
                writeln!(
                    text,
                    "[gather.{own}]\nexpansion='{}'\nmember-slot='out'",
                    name(*site)
                )
                .unwrap();
                text.push_str(&forms(declared));
            }
        }
    }
}

fn render_step(text: &mut String, step: &Step, name: Named<'_>, template: bool) {
    if !step.after.is_empty() {
        let after: Vec<_> = step
            .after
            .iter()
            .map(|&node| format!("'{}'", name(node)))
            .collect();
        writeln!(text, "after=[{}]", after.join(",")).unwrap();
    }
    if !step.when.is_empty() {
        let alternatives: Vec<_> = step
            .when
            .iter()
            .map(|all| {
                let conditions: Vec<_> = all
                    .iter()
                    .map(|&(node, said)| (name(node), said))
                    .map(|(node, said)| match said {
                        Said::Outcome(label) => format!("{{producer='{node}',outcome='{label}'}}"),
                        Said::Disposition(disposition) => {
                            format!("{{producer='{node}',disposition='{disposition}'}}")
                        }
                        Said::Exhausted => format!("{{exhausted='{node}'}}"),
                    })
                    .collect();
                format!("{{all=[{}]}}", conditions.join(","))
            })
            .collect();
        writeln!(text, "when={{any=[{}]}}", alternatives.join(",")).unwrap();
    }
    let reads: Vec<_> = step
        .reads
        .iter()
        .enumerate()
        .map(|(position, read)| {
            let node = name(read.from);
            let source = match read.what {
                Reads::Slot => format!("from='{node}.out'"),
                Reads::Disposition => format!("from='{node}.disposition'"),
                Reads::Evidence => format!("evidence-from='{node}.out'"),
            };
            let optional = if read.optional { ",optional=true" } else { "" };
            let guard = read.guard.map_or_else(String::new, |(node, label)| {
                format!(",when={{producer='{}',outcome='{label}'}}", name(node))
            });
            format!("{{{source},target='/in/{position}',access='read'{optional}{guard}}}")
        })
        .chain(
            template.then(|| "{from='expansion.item',target='/in/item',access='read'}".to_owned()),
        )
        .collect();
    writeln!(text, "input=[{}]", reads.join(",")).unwrap();
    text.push_str("slots.out={kind='file',path='/out/out'}\nslots.items={kind='collection',path='/out/items'}\n");
    if step.gate {
        text.push_str(
            "outcomes.ok={exit=0,slots=['out']}\noutcomes.no={exit=1}\noutcomes.odd={exit=[1,2]}\n",
        );
    }
    if let Some(last) = step.again {
        writeln!(
            text,
            "max_visits={{from='invocation.rounds'}}\nagain={{producer='{}',outcome='no'}}",
            name(last)
        )
        .unwrap();
    }
    if step.exact {
        text.push_str("reuse='exact'\n");
    }
}

// Making Rituals.

fn labels_of(graph: &Graph, node: usize) -> Vec<&'static str> {
    match &graph[node] {
        Node::Step(step) if step.gate => vec!["ok", "no", "odd"],
        Node::Group { forms, .. } | Node::Gather { forms, .. } => {
            forms.iter().map(|&form| FORMS[form].0).collect()
        }
        _ => Vec::new(),
    }
}

/// The nodes whose result only their cohort may be asked about.
fn in_cohorts(graph: &Graph) -> BTreeSet<usize> {
    graph
        .iter()
        .flat_map(|node| match node {
            Node::Group { members, .. } => members.clone(),
            Node::Site { template, .. } => BTreeSet::from([*template]),
            _ => BTreeSet::new(),
        })
        .collect()
}

fn random_condition(random: &mut Random, graph: &Graph, node: usize) -> Option<(usize, Said)> {
    if in_cohorts(graph).contains(&node) || matches!(graph[node], Node::Site { .. }) {
        return None;
    }
    let labels = labels_of(graph, node);
    let step = match &graph[node] {
        Node::Step(step) => Some(step),
        _ => None,
    };
    if step.is_some_and(|step| step.again.is_some()) && random.chance(30) {
        return Some((node, Said::Exhausted));
    }
    if !labels.is_empty() && random.chance(75) {
        return Some((node, Said::Outcome(random.pick(&labels))));
    }
    let dispositions = ["resolved", "execution_failed", "contract_failed"];
    step.map(|_| (node, Said::Disposition(random.pick(&dispositions))))
}

fn random_read(random: &mut Random, graph: &Graph, from: usize) -> Option<Read> {
    let is_step = matches!(graph[from], Node::Step(_));
    if matches!(graph[from], Node::Site { .. }) {
        return None;
    }
    let what = match random.below(10) {
        0..=5 if is_step => Reads::Slot,
        6 if is_step => Reads::Evidence,
        _ => Reads::Disposition,
    };
    let classifier = random.below(graph.len());
    let labels = labels_of(graph, classifier);
    let guard = (what == Reads::Slot
        && !labels.is_empty()
        && !in_cohorts(graph).contains(&classifier)
        && random.chance(30))
    .then(|| (classifier, random.pick(&labels)));
    Some(Read {
        from,
        what,
        optional: guard.is_none() && (what == Reads::Evidence || random.chance(55)),
        guard,
    })
}

/// Waits and reads of a node that may name any earlier one.
fn random_step(random: &mut Random, graph: &Graph) -> Step {
    let mut step = Step {
        gate: random.chance(50),
        exact: random.chance(10),
        ..Step::default()
    };
    if graph.is_empty() || random.chance(10) {
        return step;
    }
    // Mostly recent nodes, so that graphs grow deep as well as wide.
    let earlier = |random: &mut Random| {
        let back = if random.chance(60) { 3 } else { graph.len() };
        graph.len() - 1 - random.below(back.min(graph.len()))
    };
    for _ in 0..random.below(3) {
        let node = earlier(random);
        if matches!(graph[node], Node::Step(_)) && !in_cohorts(graph).contains(&node) {
            step.after.insert(node);
        }
    }
    if random.chance(50) {
        for _ in 0..=random.below(2) {
            let mut all = Vec::new();
            for _ in 0..=random.below(2) {
                let node = earlier(random);
                all.extend(random_condition(random, graph, node));
            }
            if !all.is_empty() {
                step.when.push(all);
            }
        }
    }
    for _ in 0..random.below(3) {
        let node = earlier(random);
        if step.reads.iter().all(|read| read.from != node) {
            step.reads.extend(random_read(random, graph, node));
        }
    }
    step
}

/// Some outcome forms. The last two count labels, which every member needs.
fn random_forms(random: &mut Random, gates: bool) -> BTreeSet<usize> {
    let count = FORMS.len() - if gates { 0 } else { 2 };
    (0..=random.below(2)).map(|_| random.below(count)).collect()
}

fn random_graph(random: &mut Random, size: usize) -> Graph {
    let mut graph = Graph::new();
    while graph.len() < size {
        match random.below(10) {
            // Members share their admission. They may read different things.
            0 | 1 => {
                let shared = random_step(random, &graph);
                let first = graph.len();
                let gates = random.chance(70);
                for _ in 0..=random.below(3) {
                    let mut member = shared.clone();
                    member.gate = gates;
                    graph.push(Node::Step(member));
                }
                graph.push(Node::Group {
                    members: (first..graph.len()).collect(),
                    tolerate: random.chance(50).then(|| random.below(2)),
                    forms: random_forms(random, gates),
                });
            }
            2 if !graph.is_empty() => {
                let items = random.below(graph.len());
                if matches!(graph[items], Node::Step(_)) {
                    let mut template = random_step(random, &graph);
                    template.after.clear();
                    template.when.clear();
                    template.reads.retain(|read| read.guard.is_none());
                    let gates = template.gate;
                    graph.push(Node::Step(template));
                    let expansion = graph.len();
                    graph.push(Node::Site {
                        items,
                        template: expansion - 1,
                    });
                    if random.chance(60) {
                        graph.push(Node::Gather {
                            site: expansion,
                            // Counting a population of any size is slow.
                            forms: if random.chance(5) {
                                random_forms(random, gates)
                            } else {
                                BTreeSet::new()
                            },
                        });
                    }
                }
            }
            3 => {
                let mut entry = random_step(random, &graph);
                let first = graph.len();
                entry.gate = true;
                let inside = random.below(3);
                entry.again = Some(first + inside);
                graph.push(Node::Step(entry));
                for node in first + 1..=first + inside {
                    let mut member = random_step(random, &graph);
                    member.gate = true;
                    member.after.insert(node - 1);
                    graph.push(Node::Step(member));
                }
            }
            _ => {
                let step = random_step(random, &graph);
                graph.push(Node::Step(step));
            }
        }
    }
    graph
}

/// The graph without one node, and without what others say of it.
fn without(graph: &Graph, gone: usize) -> Graph {
    let moved = |node: usize| (node != gone).then_some(node - usize::from(node > gone));
    let moved_all =
        |nodes: &BTreeSet<usize>| nodes.iter().filter_map(|&node| moved(node)).collect();
    graph
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != gone)
        .filter_map(|(_, node)| {
            Some(match node {
                Node::Step(step) => {
                    let when = step.when.iter().map(|all| {
                        all.iter()
                            .filter_map(|&(node, said)| Some((moved(node)?, said)))
                            .collect::<Vec<_>>()
                    });
                    Node::Step(Step {
                        after: moved_all(&step.after),
                        when: when.filter(|all| !all.is_empty()).collect(),
                        reads: step
                            .reads
                            .iter()
                            .filter_map(|read| {
                                let guard = match read.guard {
                                    Some((node, label)) => Some((moved(node)?, label)),
                                    None => None,
                                };
                                Some(Read {
                                    from: moved(read.from)?,
                                    guard,
                                    ..read.clone()
                                })
                            })
                            .collect(),
                        again: step.again.and_then(moved),
                        ..step.clone()
                    })
                }
                Node::Group {
                    members,
                    tolerate,
                    forms,
                } => Node::Group {
                    members: moved_all(members),
                    tolerate: *tolerate,
                    forms: forms.clone(),
                },
                Node::Site { items, template } => Node::Site {
                    items: moved(*items)?,
                    template: moved(*template)?,
                },
                Node::Gather { site, forms } => Node::Gather {
                    site: moved(*site)?,
                    forms: forms.clone(),
                },
            })
        })
        .collect()
}

/// Every graph one simplification away.
fn smaller(graph: &Graph) -> Vec<Graph> {
    let mut found: Vec<Graph> = (0..graph.len()).map(|node| without(graph, node)).collect();
    let mut change = |index: usize, node: Node| {
        let mut graph = graph.clone();
        graph[index] = node;
        found.push(graph);
    };
    for (index, node) in graph.iter().enumerate() {
        match node {
            Node::Step(step) => {
                let mut change = |edit: &dyn Fn(&mut Step)| {
                    let mut step = step.clone();
                    edit(&mut step);
                    change(index, Node::Step(step));
                };
                for node in &step.after {
                    change(&|step| {
                        step.after.remove(node);
                    });
                }
                for (alternative, all) in step.when.iter().enumerate() {
                    change(&|step| {
                        step.when.remove(alternative);
                    });
                    for condition in 0..all.len() {
                        change(&|step| {
                            step.when[alternative].remove(condition);
                        });
                    }
                }
                for read in 0..step.reads.len() {
                    change(&|step| {
                        step.reads.remove(read);
                    });
                    change(&|step| step.reads[read].guard = None);
                }
                change(&|step| step.again = None);
                change(&|step| step.exact = false);
                change(&|step| step.gate = false);
            }
            Node::Group {
                members,
                tolerate,
                forms,
            } => {
                for form in forms {
                    let mut forms = forms.clone();
                    forms.remove(form);
                    let (members, tolerate) = (members.clone(), *tolerate);
                    change(
                        index,
                        Node::Group {
                            members,
                            tolerate,
                            forms,
                        },
                    );
                }
                let (members, forms) = (members.clone(), forms.clone());
                change(
                    index,
                    Node::Group {
                        members,
                        tolerate: None,
                        forms,
                    },
                );
            }
            Node::Site { .. } | Node::Gather { .. } => {}
        }
    }
    found.retain(|smaller| {
        smaller != graph
            && smaller.iter().all(|node| {
                !matches!(node, Node::Step(step) if step.when.iter().any(Vec::is_empty))
                    && !matches!(node, Node::Group { members, .. } if members.is_empty())
            })
    });
    found
}

// Checking them.

/// Everything found, by name and in an order that does not depend on how.
type Found = BTreeMap<&'static str, BTreeSet<String>>;

fn named(model: &AdmissionModel, findings: &Findings) -> Found {
    let read = |&(node, input): &(usize, usize)| format!("{}[{input}]", model.describe(node));
    let refusals = findings.refusals.iter();
    BTreeMap::from([
        (
            "claims",
            findings
                .claims
                .iter()
                .map(|claim| {
                    let (claimant, producer) = (claim.claimant, claim.producer);
                    let (claimant, producer) = (model.describe(claimant), model.describe(producer));
                    format!("{claimant} {:?} {producer} {}", claim.by, claim.class)
                })
                .collect(),
        ),
        (
            "occurred",
            findings
                .occurred
                .iter()
                .map(|&(node, class)| format!("{} {class}", model.describe(node)))
                .collect(),
        ),
        (
            "refusals",
            refusals.map(|refusal| format!("{refusal:?}")).collect(),
        ),
        ("bypassed", findings.bypassed.iter().map(read).collect()),
        (
            "conditional",
            findings.conditional_previous.iter().map(read).collect(),
        ),
        (
            "timing",
            findings.timing_dependent.iter().map(read).collect(),
        ),
    ])
}

/// What two sets of findings do not share.
fn difference(expected: &Found, found: &Found) -> Option<String> {
    let mut report = String::new();
    for (what, expected) in expected {
        let missing: Vec<_> = expected.difference(&found[what]).collect();
        let added: Vec<_> = found[what].difference(expected).collect();
        if !missing.is_empty() || !added.is_empty() {
            writeln!(report, "{what}: missing {missing:?}, added {added:?}").unwrap();
        }
    }
    (!report.is_empty()).then_some(report)
}

/// None for a Ritual refused before any status is looked at.
fn analysis(text: &str) -> Option<Analysis> {
    let value: toml::Value = toml::from_str(text).unwrap();
    let ritual = ConsumerRitual::from_authored(&value, "ritual").ok()?;
    let (_, analysis) = analyzed(&ritual, derive_result_alphabets).ok()?;
    Some(analysis)
}

fn setting(name: &str, default: usize) -> usize {
    std::env::var(name)
        .as_deref()
        .map_or(Ok(default), str::parse)
        .unwrap()
}

#[derive(Debug)]
enum Checked {
    Malformed,
    /// The reference has more states than it may explore here.
    TooLarge,
    Same(Vec<ConsumerRefusal>),
    Different(String),
}

/// What a test does to the findings of the check, to show that it is seen.
type Mistake = fn(&mut Findings);

const NO_MISTAKE: Mistake = |_| {};

/// Check one graph both ways.
fn check(graph: &Graph, mistake: Mistake) -> Checked {
    let Some(analysis) = analysis(&render(&[(graph, &|node| format!("n{node}"))])) else {
        return Checked::Malformed;
    };
    let model = &analysis.model;
    let states = setting("GIWRI_GENERATED_STATES", 2_000);
    let small = ExplorationLimits::lowered(states, MAX_SCOPE_TRANSITIONS).unwrap();
    let Ok(reference) = Reachability::of_ritual(model, &model.derived, small) else {
        return Checked::TooLarge;
    };
    let mut found = Reachability::of_loops(model, &model.derived, ExplorationLimits::default())
        .and_then(|reachability| reachability.check())
        .unwrap();
    mistake(&mut found);
    let expected = named(model, &reference.check_jointly());
    difference(&expected, &named(model, &found))
        .map_or(Checked::Same(found.refusals), Checked::Different)
}

/// The smallest graph that still differs, by taking parts away one by one.
fn shrunk(mut graph: Graph, mut report: String, mistake: Mistake) -> (Graph, String) {
    while let Some((next, difference)) =
        smaller(&graph)
            .into_iter()
            .find_map(|next| match check(&next, mistake) {
                Checked::Different(difference) => Some((next, difference)),
                _ => None,
            })
    {
        (graph, report) = (next, difference);
    }
    (graph, report)
}

#[derive(Debug, Default)]
struct Tally {
    malformed: usize,
    too_large: usize,
    accepted: usize,
    /// How often each refusal was found, by both.
    refused: BTreeMap<String, usize>,
}

/// Check each graph, and stop at the first difference, made small.
fn check_all(
    graphs: &mut dyn Iterator<Item = (String, Graph)>,
    mistake: Mistake,
) -> (Tally, Option<(Graph, String)>) {
    let mut tally = Tally::default();
    for (origin, graph) in graphs {
        match check(&graph, mistake) {
            Checked::Malformed => tally.malformed += 1,
            Checked::TooLarge => tally.too_large += 1,
            Checked::Same(refusals) => {
                tally.accepted += usize::from(refusals.is_empty());
                for refusal in refusals {
                    let code = format!("{:?}", refusal.code());
                    *tally.refused.entry(code).or_default() += 1;
                }
            }
            Checked::Different(report) => {
                let (graph, report) = shrunk(graph, report, mistake);
                let text = render(&[(&graph, &|node| format!("n{node}"))]);
                let report = format!("{origin} differs\n{report}\n{text}");
                return (tally, Some((graph, report)));
            }
        }
    }
    (tally, None)
}

fn samples(count: usize) -> impl Iterator<Item = (String, Graph)> {
    let first = u64::try_from(setting("GIWRI_GENERATED_SEED", 1)).unwrap();
    (first..).take(count).map(|seed| {
        let random = &mut Random(seed);
        let size = 2 + random.below(6);
        (format!("seed {seed}"), random_graph(random, size))
    })
}

#[test]
fn random_rituals_have_the_findings_of_the_reference() {
    let (tally, different) = check_all(
        &mut samples(setting("GIWRI_GENERATED_RITUALS", 1_500)),
        NO_MISTAKE,
    );
    println!("{tally:?}");
    assert_eq!(different.map(|(_, report)| report), None);
    // The sample is worth something: every refusal of the root is in it.
    for code in [
        "ExitNotExclusiveWithAgain",
        "NonExclusiveAlternatives",
        "TemplateInputNotAncestor",
        "UndecidedOptionalInput",
        "UnsatisfiableAdmission",
    ] {
        assert!(tally.refused[code] > 2, "{code}");
    }
    assert!(tally.accepted > tally.malformed + tally.too_large);
}

/// Every graph of `steps` gates, in which each may stand in one of a few
/// relations to each earlier one, all of them together or any one of them.
fn every_graph(steps: usize) -> impl Iterator<Item = (String, Graph)> {
    const RELATIONS: usize = 7;
    let pairs: Vec<(usize, usize)> = (0..steps)
        .flat_map(|later| (0..later).map(move |earlier| (earlier, later)))
        .collect();
    let count = RELATIONS.pow(u32::try_from(pairs.len()).unwrap()) * 2;
    (0..count).map(move |number| {
        let mut left = number / 2;
        let any = number % 2 == 1;
        let mut graph = vec![
            Step {
                gate: true,
                ..Step::default()
            };
            steps
        ];
        for &(earlier, later) in &pairs {
            let step = &mut graph[later];
            let read = |what, optional| Read {
                from: earlier,
                what,
                optional,
                guard: None,
            };
            let said = match left % RELATIONS {
                1 => Some(Said::Outcome("ok")),
                2 => Some(Said::Outcome("odd")),
                3 => Some(FAILED),
                _ => None,
            };
            match left % RELATIONS {
                4 => step.reads.push(read(Reads::Slot, false)),
                5 => step.reads.push(read(Reads::Slot, true)),
                6 => step.reads.push(read(Reads::Disposition, true)),
                _ => {}
            }
            if let Some(said) = said {
                if any || step.when.is_empty() {
                    step.when.push(Vec::new());
                }
                step.when.last_mut().unwrap().push((earlier, said));
            }
            left /= RELATIONS;
        }
        let graph = graph.into_iter().map(Node::Step).collect();
        (format!("graph {number}"), graph)
    })
}

#[test]
fn every_small_ritual_has_the_findings_of_the_reference() {
    let steps = setting("GIWRI_EXHAUSTIVE_STEPS", 3);
    let (tally, different) = check_all(&mut every_graph(steps), NO_MISTAKE);
    println!("{tally:?}");
    assert_eq!(different.map(|(_, report)| report), None);
    assert_eq!((tally.malformed, tally.too_large), (0, 0));
}

/// Every graph of a gate, a group of two, and a step after them, in which the
/// members may wait for the gate, the group may stop early, and the step may
/// wait for or read each of the four.
fn every_group() -> impl Iterator<Item = (String, Graph)> {
    const CHOICES: [usize; 8] = [3, 3, 3, 4, 4, 4, 2, 2];
    (0..CHOICES.iter().product()).map(|number| {
        let mut left = number;
        let [admitted, tolerate, gated, first, second, counted, any, read] = CHOICES.map(|count| {
            let choice = left % count;
            left /= count;
            choice
        });
        let mut member = gate();
        member.when = [
            vec![],
            vec![vec![(0, Said::Outcome("ok"))]],
            vec![vec![(0, FAILED)]],
        ][admitted]
            .clone();
        let mut step = gate();
        let optional = |from, what| Read {
            from,
            what,
            optional: true,
            guard: None,
        };
        for (from, choice) in [(1, first), (2, second)] {
            step.reads.extend(match choice {
                1 => Some(optional(from, Reads::Slot)),
                2 => Some(optional(from, Reads::Disposition)),
                3 => reading([from]).reads.pop(),
                _ => None,
            });
        }
        step.reads
            .extend((read == 1).then(|| optional(3, Reads::Disposition)));
        let gated = [None, Some((0, Said::Outcome("ok"))), Some((0, FAILED))][gated];
        let labels = [None, Some("ok"), Some("no"), Some("stopped")];
        let counted = labels[counted].map(|label| (3, Said::Outcome(label)));
        let conditions = gated.into_iter().chain(counted);
        step.when = if any == 1 {
            conditions.map(|condition| vec![condition]).collect()
        } else {
            let all: Vec<_> = conditions.collect();
            Vec::from_iter((!all.is_empty()).then_some(all))
        };
        let group = Node::Group {
            members: BTreeSet::from([1, 2]),
            tolerate: tolerate.checked_sub(1),
            forms: BTreeSet::from([0, 1]),
        };
        let member = Node::Step(member);
        let graph = vec![
            Node::Step(gate()),
            member.clone(),
            member,
            group,
            Node::Step(step),
        ];
        (format!("graph {number}"), graph)
    })
}

#[test]
fn every_small_group_has_the_findings_of_the_reference() {
    let (tally, different) = check_all(&mut every_group(), NO_MISTAKE);
    println!("{tally:?}");
    assert_eq!(different.map(|(_, report)| report), None);
    assert_eq!(tally.too_large, 0);
}

fn plain() -> Step {
    Step::default()
}

/// Whether the node has ended, if it can be read in time.
fn optional(from: usize) -> Read {
    Read {
        from,
        what: Reads::Disposition,
        optional: true,
        guard: None,
    }
}

/// A gate that waits until the node has ended, whichever way.
fn waiting(node: usize) -> Step {
    let mut step = gate();
    step.reads.push(Read {
        optional: false,
        ..optional(node)
    });
    step
}

/// Small graphs with a group that the root's checks once got wrong.
fn wrong_with_groups() -> Vec<Graph> {
    vec![
        // A group that has not ended because of the last step looked at.
        vec![
            Node::Step(plain()),
            Node::Step(gate()),
            Node::Group {
                members: BTreeSet::from([0]),
                tolerate: None,
                forms: BTreeSet::from([3]),
            },
            Node::Step(Step {
                when: vec![
                    vec![(1, Said::Outcome("ok"))],
                    vec![(2, Said::Outcome("few"))],
                ],
                reads: vec![optional(2)],
                ..plain()
            }),
        ],
        // A member that is never cancelled, because its group cannot stop. Its
        // disposition is read by a step, and by another after that.
        vec![
            Node::Step(plain()),
            Node::Group {
                members: BTreeSet::from([0]),
                tolerate: Some(1),
                forms: BTreeSet::new(),
            },
            Node::Step(waiting(0)),
            Node::Step(Step {
                when: vec![vec![(2, Said::Outcome("ok"))]],
                reads: vec![optional(0)],
                ..plain()
            }),
        ],
        // The same, beside a member that may never start and is read too.
        vec![
            Node::Step(gate()),
            Node::Step(reading([0])),
            Node::Step(waiting(1)),
            Node::Step(gate()),
            Node::Group {
                members: BTreeSet::from([1, 3]),
                tolerate: Some(1),
                forms: BTreeSet::new(),
            },
            Node::Step(waiting(3)),
            Node::Step(Step {
                when: vec![
                    vec![(2, Said::Outcome("ok"))],
                    vec![(5, Said::Outcome("ok"))],
                ],
                reads: vec![optional(3)],
                ..plain()
            }),
        ],
    ]
}

/// Small graphs with an expansion that the root's checks once got wrong.
fn wrong_with_expansions() -> Vec<Graph> {
    let each = |items, template| Node::Site { items, template };
    vec![
        // A guarded read of a template's slot, which nobody supplies.
        vec![
            Node::Step(gate()),
            Node::Step(plain()),
            each(0, 1),
            Node::Step(Step {
                reads: vec![Read {
                    guard: Some((0, "no")),
                    optional: false,
                    what: Reads::Slot,
                    ..optional(1)
                }],
                ..plain()
            }),
        ],
        // A loop with one way to end, beside an expansion that reads from it.
        vec![
            Node::Step(plain()),
            Node::Step(Step {
                again: Some(2),
                ..plain()
            }),
            Node::Step(Step {
                after: BTreeSet::from([1]),
                when: vec![vec![(1, FAILED)]],
                ..gate()
            }),
            Node::Step(Step {
                reads: vec![optional(2)],
                ..plain()
            }),
            each(0, 3),
        ],
    ]
}

#[test]
fn graphs_that_were_once_wrong_have_the_findings_of_the_reference() {
    for graph in wrong_with_groups().iter().chain(&wrong_with_expansions()) {
        let checked = check(graph, NO_MISTAKE);
        assert!(matches!(checked, Checked::Same(_)), "{checked:?}");
    }
}

#[test]
fn a_mistake_is_found_and_made_small() {
    let mistakes: [(Mistake, usize, &str); 3] = [
        (
            |found| found.claims.retain(|claim| claim.by != ClaimBy::Read),
            2,
            "claims: missing",
        ),
        (|found| found.refusals.clear(), 3, "refusals: missing"),
        (
            |found| {
                found.occurred.insert((0, 99));
            },
            1,
            "occurred: missing [], added",
        ),
    ];
    for (mistake, nodes, shown) in mistakes {
        let (_, different) = check_all(&mut samples(1_000), mistake);
        let (graph, report) = different.unwrap();
        assert!(graph.len() <= nodes, "{report}");
        assert!(report.contains(shown), "{report}");
    }
}

#[test]
fn a_simpler_graph_is_a_shorter_ritual() {
    let text = |graph: &Graph| render(&[(graph, &|node| format!("n{node}"))]);
    for (origin, graph) in samples(300) {
        let length = text(&graph).len();
        for simpler in smaller(&graph) {
            let text = text(&simpler);
            assert!(text.len() < length, "{origin}\n{text}");
            toml::from_str::<toml::Value>(&text).unwrap();
        }
    }
}

fn found(text: &str) -> Option<Found> {
    let analysis = analysis(text)?;
    Some(named(&analysis.model, &analysis.findings))
}

#[test]
fn unrelated_rituals_side_by_side_have_the_findings_each_has_alone() {
    let mut parts: Vec<(Graph, Found)> = Vec::new();
    for (origin, graph) in samples(setting("GIWRI_GENERATED_RITUALS", 1_500) / 5) {
        let prefix = format!("p{}x", parts.len());
        let Some(alone) = found(&render(&[(&graph, &|node| format!("{prefix}{node}"))])) else {
            continue;
        };
        parts.push((graph, alone));
        if parts.len() < 8 {
            continue;
        }
        let names: Vec<_> = (0..parts.len())
            .map(|part| move |node: usize| format!("p{part}x{node}"))
            .collect();
        let together: Vec<(&Graph, Named<'_>)> = parts
            .iter()
            .zip(&names)
            .map(|((graph, _), name)| (graph, name as Named<'_>))
            .collect();
        let mut expected = Found::new();
        for (_, alone) in &parts {
            for (what, items) in alone {
                expected
                    .entry(what)
                    .or_default()
                    .extend(items.iter().cloned());
            }
        }
        // Loops side by side are refused, and nothing is found in them.
        if let Some(found) = found(&render(&together)) {
            assert_eq!(difference(&expected, &found), None, "up to {origin}");
        }
        parts.clear();
    }
}

#[test]
fn new_names_change_nothing() {
    let samples = samples(setting("GIWRI_GENERATED_RITUALS", 1_500) / 20);
    across_threads(samples, |(origin, _)| {
        let seed: u64 = origin.trim_start_matches("seed ").parse().unwrap();
        let random = &mut Random(seed);
        // Far more nodes than the reference could look at.
        let graph = random_graph(random, 24);
        let forward = |node: usize| format!("n{node:03}x");
        let backward = |node: usize| format!("n{:03}x", 999 - node);
        let (Some(first), Some(second)) = (
            found(&render(&[(&graph, &forward)])),
            found(&render(&[(&graph, &backward)])),
        ) else {
            return;
        };
        // Messages and alternatives may be in the order of the names.
        let plain = |found: &Found| -> Found {
            let plain = |text: &String| {
                let text = text.split(", message").next().unwrap();
                let text = ["(0)", "(1)", "(2)"]
                    .iter()
                    .fold(text.to_owned(), |text, position| text.replace(position, ""));
                (0..graph.len()).fold(text, |text, node| {
                    text.replace(&backward(node), &forward(node))
                })
            };
            found
                .iter()
                .map(|(what, items)| (*what, items.iter().map(plain).collect()))
                .collect()
        };
        assert_eq!(
            difference(&plain(&first), &plain(&second)),
            None,
            "{origin}"
        );
    });
}

/// Steps that all read one node, and a group that counts them.
fn wide(steps: usize) -> Graph {
    let mut graph: Graph = vec![Node::Step(gate())];
    graph.extend((2..steps).map(|_| Node::Step(reading([0]))));
    graph.push(counted(1..steps - 1));
    graph
}

/// Steps that each read the one before.
fn deep(steps: usize) -> Graph {
    let mut graph: Graph = vec![Node::Step(gate())];
    graph.extend((1..steps).map(|step| Node::Step(reading([step - 1]))));
    graph
}

/// Tests that each read a few of the files compiled before them.
fn mixed(steps: usize) -> Graph {
    let files = steps / 4;
    let mut graph: Graph = vec![Node::Step(gate())];
    graph.extend((1..files).map(|_| Node::Step(reading([0]))));
    graph.extend((files..steps - 1).map(|test| {
        let read = BTreeSet::from([1, 2, 3].map(|part| (test * part) % files));
        Node::Step(reading(read))
    }));
    graph.push(counted(files..steps - 1));
    graph
}

fn gate() -> Step {
    Step {
        gate: true,
        ..Step::default()
    }
}

fn reading(nodes: impl IntoIterator<Item = usize>) -> Step {
    let read = |from| Read {
        from,
        what: Reads::Slot,
        optional: false,
        guard: None,
    };
    Step {
        reads: nodes.into_iter().map(read).collect(),
        ..gate()
    }
}

fn counted(members: std::ops::Range<usize>) -> Node {
    Node::Group {
        members: members.collect(),
        tolerate: None,
        forms: BTreeSet::from([0, 1]),
    }
}

/// Add a step that reads what every member of the last group delivered.
fn reported(mut graph: Graph) -> Graph {
    let group = graph.len() - 1;
    let mut report = reading(in_cohorts(&graph));
    for read in &mut report.reads {
        read.optional = true;
    }
    report.when = vec![vec![(group, Said::Outcome("ok"))]];
    graph.push(Node::Step(report));
    graph
}

/// Let the graph's group stop at its first failure.
fn stopping(mut graph: Graph) -> Graph {
    for node in &mut graph {
        if let Node::Group { tolerate, .. } = node {
            *tolerate = Some(0);
        }
    }
    graph
}

fn analysis_of(graph: &Graph) -> Analysis {
    analysis(&render(&[(graph, &|node| format!("n{node}"))])).unwrap()
}

/// What is wrong with a model, checked within these limits.
fn refused(model: &AdmissionModel, limits: ExplorationLimits) -> Vec<ConsumerRefusal> {
    Reachability::of_loops(model, &model.derived, limits)
        .and_then(|reachability| reachability.check())
        .map_or_else(|refusal| vec![refusal], |findings| findings.refusals)
}

/// The check's work grows with the steps, not with the combinations of their
/// results. The limits stand in for a clock, so a slow machine changes nothing.
#[test]
fn work_grows_in_line_with_the_steps() {
    for steps in [40, setting("GIWRI_GENERATED_STEPS", 160)] {
        for (shape, graph) in [
            ("deep", deep(steps)),
            ("wide", wide(steps)),
            ("mixed", mixed(steps)),
            ("mixed, stopping", stopping(mixed(steps))),
            ("wide, reported", reported(wide(steps))),
            ("mixed, reported", reported(mixed(steps))),
            (
                "mixed, reported, stopping",
                stopping(reported(mixed(steps))),
            ),
        ] {
            let limits = ExplorationLimits::lowered(40, 30 * steps).unwrap();
            let start = Instant::now();
            let analysis = analysis_of(&graph);
            let validated = start.elapsed();
            let start = Instant::now();
            let refusals = refused(&analysis.model, limits);
            let checked = start.elapsed();
            println!("{steps} steps, {shape}: validated in {validated:?}, the check {checked:?}");
            assert_eq!(refusals, [], "{steps} steps, {shape}");
        }
    }
}

/// Nine gates, each with four results: more than the reference can look at.
#[test]
fn steps_that_do_not_meet_are_not_combined() {
    let graph: Graph = vec![Node::Step(gate()); 9];
    let analysis = analysis_of(&graph);
    assert_eq!(analysis.findings.refusals, []);
    let limits = ExplorationLimits::default();
    let refusal = Reachability::of_ritual(&analysis.model, &analysis.model.derived, limits)
        .err()
        .unwrap();
    assert_eq!(refusal.code(), ConsumerRefusalCode::StateSpaceTooLarge);
}

/// A step that takes too much to check is refused by name, never accepted.
#[test]
fn a_question_too_large_to_answer_is_refused() {
    let analysis = analysis_of(&stopping(reported(mixed(20))));
    for (states, transitions) in [(4, 10_000), (1_000, 100)] {
        let limits = ExplorationLimits::lowered(states, transitions).unwrap();
        let refusals = refused(&analysis.model, limits);
        let codes: Vec<_> = refusals.iter().map(ConsumerRefusal::code).collect();
        assert_eq!(codes, [ConsumerRefusalCode::StateSpaceTooLarge]);
        assert!(refusals[0].location().contains(".n"), "{refusals:?}");
    }
}
