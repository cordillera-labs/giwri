use giwri_grammar::{ConsumerControl, Name};
use giwri_ritual::{
    AdmissionLoop, ConsumerGraph, ConsumerGraphNode, ConsumerGraphSite, ConsumerLoopAnalysis,
    UndeliverableAnalysisInputs,
};
use std::collections::{BTreeMap, BTreeSet};

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

fn control(text: &str, location: &str) -> ConsumerControl {
    let authored: toml::Value = toml::from_str(text).unwrap();
    ConsumerControl::from_authored(&authored, location).unwrap()
}

fn analyze(
    controls: &BTreeMap<Name, ConsumerControl>,
    sites: &BTreeMap<Name, ConsumerGraphSite>,
    previous_inputs: BTreeSet<(Name, usize)>,
    loops: Vec<AdmissionLoop<ConsumerGraphNode>>,
    scopes: &BTreeMap<Name, Name>,
) -> UndeliverableAnalysisInputs {
    let graph =
        ConsumerGraph::from_parts(controls, sites, &BTreeMap::new(), &BTreeMap::new()).unwrap();
    let analysis = ConsumerLoopAnalysis {
        previous_inputs,
        loops,
    };
    graph
        .derive_undeliverable_analysis_inputs(controls, sites, &analysis, scopes, &BTreeSet::new())
        .unwrap()
}

#[test]
fn normal_optional_input_anchors_on_required_incoming_sources() {
    let controls = BTreeMap::from([
        (name("p"), control("", "ritual.summon.p")),
        (
            name("anchor"),
            control(
                "input=[{from='p.out',target='/in/out',access='read'}]",
                "ritual.summon.anchor",
            ),
        ),
        (
            name("reader"),
            control(
                "input=[{from='p.out',target='/in/old',access='read',optional=true}]\nwhen={producer='anchor',outcome='ready'}",
                "ritual.summon.reader",
            ),
        ),
    ]);
    let inputs = analyze(
        &controls,
        &BTreeMap::new(),
        BTreeSet::new(),
        Vec::new(),
        &BTreeMap::new(),
    );
    let candidate = inputs
        .candidates
        .iter()
        .find(|candidate| candidate.producer == ConsumerGraphNode::Named(name("p")))
        .expect("eligible optional slot input is a candidate");
    assert_eq!(
        candidate.anchors,
        BTreeSet::from([ConsumerGraphNode::Named(name("anchor"))])
    );
    assert!(!candidate.deliverable_in_current_visit);
}

#[test]
fn previous_visit_input_anchors_on_its_loop_entry_back_edge_sources() {
    let controls = BTreeMap::from([
        (name("p"), control("", "ritual.summon.p")),
        (
            name("entry"),
            control(
                "max_visits={from='invocation.rounds'}\nagain={producer='gate',outcome='again'}",
                "ritual.summon.entry",
            ),
        ),
        (
            name("reader"),
            control(
                "input=[{from='p.out',target='/in/old',access='read',optional=true}]",
                "ritual.summon.reader",
            ),
        ),
        (
            name("gate"),
            control(
                "when={producer='reader',disposition='resolved'}",
                "ritual.summon.gate",
            ),
        ),
    ]);
    let entry = ConsumerGraphNode::Named(name("entry"));
    let loops = vec![AdmissionLoop {
        entry: entry.clone(),
        members: ["entry", "p", "reader", "gate"]
            .into_iter()
            .map(|member| ConsumerGraphNode::Named(name(member)))
            .collect(),
        parent: None,
    }];
    let inputs = analyze(
        &controls,
        &BTreeMap::new(),
        BTreeSet::from([(name("reader"), 0)]),
        loops,
        &BTreeMap::new(),
    );
    let candidate = inputs
        .candidates
        .iter()
        .find(|candidate| candidate.producer == ConsumerGraphNode::Named(name("p")))
        .expect("previous-visit optional slot input is a candidate");
    assert_eq!(
        candidate.anchors,
        BTreeSet::from([ConsumerGraphNode::Named(name("gate"))])
    );
}

#[test]
fn previous_visit_input_uses_innermost_common_loop_when_reader_has_no_scope() {
    let controls = BTreeMap::from([
        (name("p"), control("", "ritual.summon.p")),
        (
            name("outer"),
            control(
                "max_visits={from='invocation.rounds'}\nagain={producer='outer_gate',outcome='again'}",
                "ritual.summon.outer",
            ),
        ),
        (
            name("inner"),
            control(
                "max_visits={from='invocation.rounds'}\nagain={producer='inner_gate',outcome='again'}",
                "ritual.summon.inner",
            ),
        ),
        (
            name("reader"),
            control(
                "input=[{from='p.out',target='/in/old',access='read',optional=true}]",
                "ritual.summon.reader",
            ),
        ),
        (
            name("inner_gate"),
            control(
                "when={producer='reader',disposition='resolved'}",
                "ritual.summon.inner_gate",
            ),
        ),
        (name("outer_gate"), control("", "ritual.summon.outer_gate")),
    ]);
    let node = |value| ConsumerGraphNode::Named(name(value));
    let loops = vec![
        AdmissionLoop {
            entry: node("outer"),
            members: ["outer", "p", "inner", "reader", "inner_gate", "outer_gate"]
                .into_iter()
                .map(node)
                .collect(),
            parent: None,
        },
        AdmissionLoop {
            entry: node("inner"),
            members: ["inner", "p", "reader", "inner_gate"]
                .into_iter()
                .map(node)
                .collect(),
            parent: Some(node("outer")),
        },
    ];
    let inputs = analyze(
        &controls,
        &BTreeMap::new(),
        BTreeSet::from([(name("reader"), 0)]),
        loops,
        &BTreeMap::new(),
    );
    let candidate = inputs
        .candidates
        .iter()
        .find(|candidate| candidate.producer == node("p"))
        .expect("previous-visit optional slot input is a candidate");
    assert_eq!(candidate.anchors, BTreeSet::from([node("inner_gate")]));
}

#[test]
fn conditional_previous_spike_specimen_projects_to_no_undeliverable_inputs() {
    // The spike's `conditional_previous` specimen: p is read from the
    // previous visit, and p can reach q, one of e's again-edge anchors.
    let controls = BTreeMap::from([
        (
            name("e"),
            control(
                "max_visits={from='invocation.rounds'}\ninput=[{from='invocation.capture',target='/in/capture',access='read'},{from='p.out',target='/in/old',access='read',optional=true}]\nagain={any=[{producer='g',outcome='fail'},{producer='q',outcome='changes'}]}",
                "ritual.summon.e",
            ),
        ),
        (
            name("g"),
            control(
                "input=[{from='e.w',target='/in/work',access='read'}]",
                "ritual.summon.g",
            ),
        ),
        (
            name("p"),
            control(
                "when={producer='g',outcome='pass'}\ninput=[{from='e.w',target='/in/work',access='read'}]",
                "ritual.summon.p",
            ),
        ),
        (
            name("q"),
            control(
                "input=[{from='p.out',target='/in/output',access='read'}]",
                "ritual.summon.q",
            ),
        ),
    ]);
    let graph = ConsumerGraph::from_parts(
        &controls,
        &BTreeMap::new(),
        &BTreeMap::new(),
        &BTreeMap::new(),
    )
    .unwrap();
    let analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    assert_eq!(analysis.previous_inputs, BTreeSet::from([(name("e"), 1)]));
    let projected = graph
        .derive_undeliverable_analysis_inputs(
            &controls,
            &BTreeMap::new(),
            &analysis,
            &BTreeMap::new(),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(
        giwri_ritual::find_undeliverable_inputs(&projected.edges, &projected.candidates),
        BTreeSet::new(),
        "matches the accepted spike specimen, whose p can reach q, an again anchor"
    );
}

#[test]
fn optional_from_side_branch_spike_specimen_maps_exact_u5_refusal() {
    // The spike's `optional_from_side_branch`: log is reached from the loop,
    // while report is anchored on review/decide and cannot reach back to log.
    let controls = BTreeMap::from([
        (
            name("prepare"),
            control(
                "input=[{from='invocation.capture',target='/in/capture',access='read'}]",
                "ritual.summon.prepare",
            ),
        ),
        (
            name("review"),
            control(
                "max_visits={from='invocation.n'}\nagain={producer='decide',outcome='revise'}\nstate.plan={kind='tree',initial='prepare.plan',previous='fold.plan'}\ninput=[{from='review.state.plan',target='/in/plan',access='read'},{from='review.iteration.number',target='/in/visit',access='read'}]",
                "ritual.summon.review",
            ),
        ),
        (
            name("summarize"),
            control(
                "input=[{from='review.notes',target='/in/notes',access='read'}]",
                "ritual.summon.summarize",
            ),
        ),
        (
            name("check"),
            control(
                "input=[{from='review.notes',target='/in/notes',access='read'}]",
                "ritual.summon.check",
            ),
        ),
        (
            name("decide"),
            control(
                "input=[{from='summarize.summary',target='/in/summary',access='read'},{from='check.findings',target='/in/findings',access='read'},{from='review.iteration.number',target='/in/visit',access='read'},{from='review.iteration.max_visits',target='/in/maximum',access='read'}]",
                "ritual.summon.decide",
            ),
        ),
        (
            name("fold"),
            control(
                "when={producer='decide',outcome='revise'}\ninput=[{from='review.state.plan',target='/in/plan',access='read'},{from='decide.assessment',target='/in/assessment',access='read'}]",
                "ritual.summon.fold",
            ),
        ),
        (
            name("report"),
            control(
                "when={any=[{producer='decide',outcome='done'},{exhausted='review'}]}\ninput=[{from='review.state.plan',target='/in/plan',access='read'},{from='decide.assessment',target='/in/assessment',access='read'},{from='log.out',target='/in/log',access='read',optional=true}]",
                "ritual.summon.report",
            ),
        ),
        (
            name("log"),
            control(
                "input=[{from='review.notes',target='/in/notes',access='read'}]",
                "ritual.summon.log",
            ),
        ),
    ]);
    let graph = ConsumerGraph::from_parts(
        &controls,
        &BTreeMap::new(),
        &BTreeMap::new(),
        &BTreeMap::new(),
    )
    .unwrap();
    let analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    assert_eq!(analysis.previous_inputs, BTreeSet::new());
    let projected = graph
        .derive_undeliverable_analysis_inputs(
            &controls,
            &BTreeMap::new(),
            &analysis,
            &BTreeMap::new(),
            &BTreeSet::new(),
        )
        .unwrap();
    let refused = giwri_ritual::find_undeliverable_inputs(&projected.edges, &projected.candidates);
    assert_eq!(refused.len(), 1);
    let edge = *refused.iter().next().unwrap();
    assert_eq!(
        projected.candidate_locations.get(&edge),
        Some(&(name("report"), 2)),
        "matches the spike U5 fixture's exact refused consumer input"
    );
}

#[test]
fn optional_inputs_of_expansion_templates_are_excluded() {
    let controls = BTreeMap::from([
        (name("source"), control("", "ritual.summon.source")),
        (
            name("worker"),
            control(
                "input=[{from='expansion.item',target='/in/item',access='read'},{from='worker.out',target='/in/old',access='read',optional=true}]",
                "ritual.summon.worker",
            ),
        ),
    ]);
    let sites = BTreeMap::from([(
        name("fan"),
        ConsumerGraphSite {
            template: name("worker"),
            collection_producer: name("source"),
        },
    )]);
    let inputs = analyze(
        &controls,
        &sites,
        BTreeSet::new(),
        Vec::new(),
        &BTreeMap::new(),
    );
    assert_eq!(
        inputs.candidates,
        [] as [giwri_ritual::UndeliverableCandidate<giwri_ritual::ConsumerGraphNode>; 0]
    );
}
