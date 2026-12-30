//! §5.1–§5.3: the dependency graph, the acyclic skeleton, the loop forest,
//! membership, contexts, alternatives (DNF), frontiers, decision points and
//! continuation-only classification. Structural refusals of §4.4/§5.2.

use std::collections::{BTreeSet, HashMap};

use crate::cohort::CohortForm;
use crate::config::{AdmissionIdentity, AttachmentRule, Config, PrevVisitRule, ScopeRule};
use crate::ritual::{Atom, Disp, FailFast, Pred, ResultSpec, Ritual};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Summon,
    Group,
    Site,
    Gather,
    Exhaustion,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SrcC {
    Slot(usize, String),
    Disp(usize),
    Evidence(usize, String),
    State(usize, usize),
    IterNumber(usize),
    IterMax(usize),
    External,
    Item,
}

impl SrcC {
    #[must_use]
    pub fn producer(&self) -> Option<usize> {
        match self {
            SrcC::Slot(p, _) | SrcC::Disp(p) | SrcC::Evidence(p, _) | SrcC::State(p, _) => Some(*p),
            SrcC::IterNumber(p) | SrcC::IterMax(p) => Some(*p),
            SrcC::External | SrcC::Item => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputC {
    pub src: SrcC,
    pub optional: bool,
    /// Conditional current-occurrence read. The predicate producer must
    /// have a completed Activation in the reader's current visit.
    pub selected_by: Option<AtomC>,
    /// §4.4: a previous-visit input (revisions 3–7: of an entry only).
    pub back_edge: bool,
    /// The loop whose previous visit a previous-visit input reads.
    pub be_loop: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateC {
    pub name: String,
    pub initial: SrcC,
    pub previous: SrcC,
    /// An ordinary admission-time output projection, not legacy state.
    /// It uses the existing value-selection machinery in the spike, but is
    /// externally referenced as `producer.slot` and has independent authority.
    pub projection: bool,
    /// Direct aliases have the same source on every admission; no back edge.
    pub direct: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AtomC {
    Outcome(usize, String),
    OutcomeAny(usize, Vec<String>),
    Disp(usize, Disp, Option<String>),
    Resolved(usize),
    Exhausted(usize),
}

impl AtomC {
    #[must_use]
    pub fn producer(&self) -> usize {
        match self {
            AtomC::Outcome(p, _)
            | AtomC::OutcomeAny(p, _)
            | AtomC::Disp(p, _, _)
            | AtomC::Resolved(p)
            | AtomC::Exhausted(p) => *p,
        }
    }
}

/// One DNF alternative with its requirements, frontier and decision point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AltC {
    pub atoms: Vec<AtomC>,
    pub reqs: Vec<usize>,
    pub frontier: Vec<usize>,
    /// Decision point (for `again` alternatives only).
    pub dp: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CohortC {
    pub members: Vec<usize>,
    pub site: Option<usize>,
    pub fail_fast: Option<FailFast>,
    pub outcomes: Vec<(String, CohortForm)>,
    pub is_gather: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiteC {
    pub template: usize,
    pub collection: SrcC,
    pub populations: Vec<u32>,
    pub ceiling: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NodeInfo {
    pub name: String,
    pub kind: Kind,
    pub inputs: Vec<InputC>,
    pub states: Vec<StateC>,
    pub alphabet: Vec<ResultSpec>,
    pub entry_of: Option<usize>,
    pub max_visits: Option<u32>,
    pub reuse_exact: bool,
    pub effects: bool,
    pub unsafe_retry: bool,
    pub cohort: Option<CohortC>,
    pub site: Option<SiteC>,
    /// For a template: its site.
    pub template_of: Option<usize>,
    /// For an Exhaustion node: its loop.
    pub exh_of: Option<usize>,
    pub group_of: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EdgeKind {
    Input(usize),
    Atom,
    Again,
    Initial,
    Previous,
    Collection,
    Template,
    Expansion,
    Member,
    Exh,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoopInfo {
    pub entry: usize,
    pub members: BTreeSet<usize>,
    pub parent: Option<usize>,
    pub depth: usize,
    pub exh: usize,
    pub back_producers: BTreeSet<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AltKind {
    When,
    Visit1,
    Again,
}

/// §5.2 revision 6: one frontier fact of one scope alternative, with its
/// lifted scope and the loops it lifted out of (directly, or inherited
/// through its producer's own frontier facts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactScope {
    pub producer: usize,
    pub lifted: Option<usize>,
    pub exits: BTreeSet<usize>,
}

/// What kind of admission a scope alternative describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeAltKind {
    /// A `when` alternative, a visit-1 alternative, or a site's collection.
    When,
    /// An entry's `again` alternative (visit n+1, from visit n).
    Again,
    /// A cohort over its members, a Gather over its template, an `Exhaustion`
    /// over its loop's decision points: what the record summarizes.
    Record,
    /// A template's site plus its inputs (finding S2's 0.2e refinement).
    Template,
    /// A template's inputs under revision 7's wording: frontier facts for
    /// scope consistency only.
    TemplateInputs,
}

/// One `again` atom under §7.2 rule 1, revision 6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgainAtom {
    pub producer: usize,
    pub lifted: Option<usize>,
    pub gate: bool,
    pub occurs: bool,
}

/// §5.2 revision 6: the computed scopes, as `Model::compile` found them at
/// the fixpoint, and the facts the §7.1/§7.2/§5.4 scope checks need.
#[derive(Clone, Debug, Default)]
pub struct ScopeInfo {
    /// Per node, per scope alternative: its kind and its frontier facts.
    pub alts: Vec<Vec<(ScopeAltKind, Vec<FactScope>)>>,
    /// Per node: for a loop entry, each `again` atom's producer, its lifted
    /// scope, whether it names a gate outcome or an `Exhaustion`, and whether
    /// its fact occurs in any reachable state (a fact that never occurs is
    /// vacuously a once fact and lifts to the root; §7.3, not rule 1, is
    /// what refuses it).
    pub again_atoms: Vec<Vec<AgainAtom>>,
    /// The placement iteration reached a fixpoint.
    pub converged: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Refusal {
    pub code: &'static str,
    pub msg: String,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub name: String,
    pub cfg: Config,
    pub nodes: Vec<NodeInfo>,
    pub idx: HashMap<String, usize>,
    pub edges: Vec<(usize, usize, EdgeKind)>,
    /// Indices into `edges` that are back-edge dependencies.
    pub back_edges: BTreeSet<usize>,
    pub acyclic: bool,
    /// `anc[a][b]`: a is a strict skeleton ancestor of b.
    pub anc: Vec<Vec<bool>>,
    pub loops: Vec<LoopInfo>,
    pub ctx: Vec<Option<usize>>,
    /// §5.2 scope: where a node's Activations (and records) live. Under
    /// `ScopeRule::Membership` it is `ctx`; under `ScopeRule::Computed` a
    /// non-member gets the deepest lifted scope of its frontier facts.
    pub scope: Vec<Option<usize>>,
    /// Revision 6: the computed-scope facts (`None` under membership scope).
    pub scopes: Option<ScopeInfo>,
    /// `when` alternatives (visit-1 alternatives for an entry; the collection
    /// requirement for a site).
    pub alts: Vec<Vec<AltC>>,
    pub again_alts: Vec<Vec<AltC>>,
    pub co: Vec<bool>,
    pub co_skip: Vec<bool>,
    /// §5.2 side branch: a non-member whose frontier exits a loop and reaches
    /// no continuation. Under `AttachmentRule::Inherited`, also a consumer
    /// whose frontier holds a side-branch fact (finding N1).
    pub side: Vec<bool>,
    /// The loops a side branch exits, as §5.2 and the §4.4 ceiling count them.
    pub side_exits: Vec<BTreeSet<usize>>,
    /// The innermost loop a side branch attaches to (rule 3's `L_P`).
    pub side_loop: Vec<Option<usize>>,
    /// Every loop whose visit can appear on an admission's attachment path:
    /// the enclosing loops plus, transitively, the loops its frontier exits.
    /// Used by the single-attachment check, whatever the attachment rule.
    pub att_loops: Vec<BTreeSet<usize>>,
    /// §4.4 work ceiling: the loops whose budgets multiply a node's count.
    pub ceiling_loops: Vec<BTreeSet<usize>>,
    /// §5.2 revision 5: per-visit (as opposed to per-scope) Summons. Under
    /// `AttachmentRule::Sets` this is also `side`, and `side_exits` holds the
    /// loops whose visits distinguish its admissions.
    pub per_visit: Vec<bool>,
    /// Revision 8 (§4.4): every fixpoint of the previous-visit
    /// classification, each as its edges `producer→reader[input]`.
    pub prev_fixpoints: Vec<Vec<String>>,
    /// Revision 8.1 (U5): optional inputs, as (reader, input index), whose
    /// producer can never be in the reader's causal history.
    pub undeliverable: BTreeSet<(usize, usize)>,
    /// Revision 8.2 (§4.4 step 3, V3): optional in-loop inputs, as (reader,
    /// input index), classified previous-visit because some admission
    /// alternative of the reader makes the producer impossible in its visit.
    pub bypassed: BTreeSet<(usize, usize)>,
    /// Revision 8.2 (§4.4 step 1, V4): non-optional reads on a refused
    /// required cycle that a loop would close once optional, as
    /// `producer→reader[input] in loop`.
    pub closable_reads: Vec<String>,
    /// `req_anc[a][b]`: `a` is a strict ancestor of `b` in the required
    /// skeleton (every edge but optional inputs and `again`/`previous`).
    pub req_anc: Vec<Vec<bool>>,
    pub refusals: Vec<Refusal>,
}

/// Disjunctive normal form (§4.3).
#[must_use]
pub fn dnf(p: &Pred) -> Vec<Vec<Atom>> {
    match p {
        Pred::Atom(a) => vec![vec![a.clone()]],
        Pred::Any(v) => {
            // A disjunction of outcome labels from one classifier is one
            // atomic membership test against its completed outcome set.
            // It cannot create multiple competing admissions when labels
            // co-hold on the very same authoritative result.
            let same: Option<(String, Vec<String>)> = v
                .iter()
                .map(|q| match q {
                    Pred::Atom(Atom::Outcome(p, label)) => Some((p.clone(), label.clone())),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
                .and_then(|terms| {
                    let (producer, _) = terms.first()?;
                    terms.iter().all(|(p, _)| p == producer).then(|| {
                        let mut labels: Vec<String> =
                            terms.iter().map(|(_, l)| l.clone()).collect();
                        labels.sort();
                        labels.dedup();
                        (producer.clone(), labels)
                    })
                });
            if let Some((producer, labels)) = same {
                vec![vec![Atom::OutcomeAny(producer, labels)]]
            } else {
                v.iter().flat_map(dnf).collect()
            }
        }
        Pred::All(v) => v.iter().fold(vec![vec![]], |acc, q| {
            let d = dnf(q);
            let mut out = vec![];
            for a in &acc {
                for b in &d {
                    let mut c = a.clone();
                    c.extend(b.iter().cloned());
                    out.push(c);
                }
            }
            out
        }),
    }
}

fn reach(adj: &[Vec<usize>], from: usize) -> Vec<bool> {
    let mut seen = vec![false; adj.len()];
    let mut stack = vec![from];
    while let Some(n) = stack.pop() {
        for &m in &adj[n] {
            if !seen[m] {
                seen[m] = true;
                stack.push(m);
            }
        }
    }
    seen
}

impl Model {
    /// The ways expansion site `x` can settle without a membership: a
    /// `contract_failed` without detail, and one per detail some atom names.
    #[must_use]
    pub fn site_failures(&self, x: usize) -> Vec<ResultSpec> {
        let mut details: BTreeSet<Option<String>> = BTreeSet::from([None]);
        for alt in self.alts.iter().chain(&self.again_alts).flatten() {
            for a in &alt.atoms {
                if let AtomC::Disp(p, Disp::ContractFailed, Some(d)) = a {
                    if *p == x {
                        details.insert(Some(d.clone()));
                    }
                }
            }
        }
        details
            .into_iter()
            .map(|detail| ResultSpec {
                disp: Disp::ContractFailed,
                outcome: None,
                outcomes: vec![],
                detail,
                slots: vec![],
                evidence: vec![],
            })
            .collect()
    }

    /// Compile a Ritual under `cfg`. Under revision 8.2's
    /// `RequiredSkeletonBypass`, the 8.1 model is compiled first, the §7.1
    /// analysis finds the bypassed inputs (§4.4 step 3's second clause), the
    /// model is compiled again with them classified, and the analysis is
    /// repeated on that model: a different answer is `PreviousVisitUnstable`.
    #[must_use]
    pub fn compile(r: &Ritual, cfg: &Config) -> Model {
        crate::record::record(r);
        if cfg.prev_visit != PrevVisitRule::RequiredSkeletonBypass {
            return Self::compile_with(r, cfg, &BTreeSet::new());
        }
        let m0 = Self::compile_with(r, cfg, &BTreeSet::new());
        let mut set = crate::checker::bypassed(&m0);
        set.extend(m0.held_not_upstream());
        if set.is_empty() {
            return m0;
        }
        let mut m = Self::compile_with(r, cfg, &set);
        let mut again = crate::checker::bypassed(&m);
        again.extend(m.held_not_upstream());
        if again != set {
            let names = |v: &BTreeSet<(usize, usize)>| -> Vec<String> {
                v.iter()
                    .map(|&(x, k)| format!("{}[{k}]", m.nodes[x].name))
                    .collect()
            };
            let msg = format!(
                "the bypass classification is not stable: {:?} on the 8.1 model, {:?} once classified",
                names(&set),
                names(&again)
            );
            m.refuse("PreviousVisitUnstable", msg);
        }
        m
    }

    /// One compilation, with `forced` (reader, input index) classified as
    /// previous-visit inputs on top of the required-skeleton construction.
    fn compile_with(r: &Ritual, cfg: &Config, forced: &BTreeSet<(usize, usize)>) -> Model {
        let mut m = Model {
            name: r.name.clone(),
            cfg: *cfg,
            nodes: vec![],
            idx: HashMap::new(),
            edges: vec![],
            back_edges: BTreeSet::new(),
            acyclic: true,
            anc: vec![],
            loops: vec![],
            ctx: vec![],
            scope: vec![],
            scopes: None,
            alts: vec![],
            again_alts: vec![],
            co: vec![],
            co_skip: vec![],
            side: vec![],
            side_exits: vec![],
            side_loop: vec![],
            att_loops: vec![],
            ceiling_loops: vec![],
            per_visit: vec![],
            prev_fixpoints: vec![],
            undeliverable: BTreeSet::new(),
            bypassed: forced.clone(),
            closable_reads: vec![],
            req_anc: vec![],
            refusals: vec![],
        };
        let blank = |name: &str, kind: Kind| NodeInfo {
            name: name.into(),
            kind,
            inputs: vec![],
            states: vec![],
            alphabet: vec![],
            entry_of: None,
            max_visits: None,
            reuse_exact: false,
            effects: false,
            unsafe_retry: false,
            cohort: None,
            site: None,
            template_of: None,
            exh_of: None,
            group_of: None,
        };
        for s in &r.summons {
            let mut n = blank(&s.name, Kind::Summon);
            n.alphabet.clone_from(&s.alphabet);
            n.max_visits = s.max_visits;
            n.reuse_exact = s.reuse_exact;
            n.effects = s.effects;
            n.unsafe_retry = s.unsafe_retry;
            m.push(n);
        }
        for g in &r.groups {
            m.push(blank(&g.name, Kind::Group));
        }
        for s in &r.sites {
            m.push(blank(&s.name, Kind::Site));
        }
        for g in &r.gathers {
            m.push(blank(&g.name, Kind::Gather));
        }
        let entries: Vec<usize> = r
            .summons
            .iter()
            .filter(|s| s.again.is_some() || s.max_visits.is_some())
            .map(|s| m.idx[&s.name])
            .collect();
        for &e in &entries {
            let name = format!("exhausted:{}", m.nodes[e].name);
            m.push(blank(&name, Kind::Exhaustion));
        }
        let n = m.nodes.len();
        // Compile sources, atoms, cohorts, sites.
        // Allocate every admission-time value before parsing any source:
        // forward references to a projection on a later-declared Summon work.
        // Legacy states stay readable for differential regression tests.
        for s in &r.summons {
            let x = m.idx[&s.name];
            for st in &s.states {
                m.nodes[x].states.push(StateC {
                    name: st.name.clone(),
                    initial: SrcC::External,
                    previous: SrcC::External,
                    projection: false,
                    direct: false,
                });
            }
            for pr in &s.projections {
                if s.states.iter().any(|st| st.name == pr.name)
                    || m.nodes[x].states.iter().any(|st| st.name == pr.name)
                    || s.alphabet.iter().any(|a| a.slots.contains(&pr.name))
                {
                    m.refuse(
                        "ProjectionSlotCollision",
                        format!("{} projects an already declared slot {}", s.name, pr.name),
                    );
                }
                if pr.previous.is_some() && s.max_visits.is_none() {
                    m.refuse(
                        "ProjectionVisitsWithoutLoop",
                        format!("{} selects visits without max_visits", s.name),
                    );
                }
                m.nodes[x].states.push(StateC {
                    name: pr.name.clone(),
                    initial: SrcC::External,
                    previous: SrcC::External,
                    projection: true,
                    direct: pr.previous.is_none(),
                });
            }
        }
        for s in &r.summons {
            let x = m.idx[&s.name];
            for (k, st) in s.states.iter().enumerate() {
                let initial = m.src(&st.initial, x);
                let previous = m.src(&st.previous, x);
                m.nodes[x].states[k].initial = initial;
                m.nodes[x].states[k].previous = previous;
            }
            for (j, pr) in s.projections.iter().enumerate() {
                let k = s.states.len() + j;
                let first = m.src(&pr.first, x);
                let previous = pr.previous.as_ref().map(|p| m.src(p, x));
                if pr.previous.is_some() && !matches!(previous.as_ref(), Some(SrcC::Slot(..))) {
                    m.refuse(
                        "ProjectionPreviousNotOutput",
                        format!(
                            "{}.{} previous must name a Waking-produced output slot",
                            s.name, pr.name
                        ),
                    );
                }
                if previous.is_none() && first.producer() == Some(x) {
                    m.refuse(
                        "ProjectionSelfCycle",
                        format!("{} directly projects its own slot {}", s.name, pr.name),
                    );
                }
                m.nodes[x].states[k].initial = first.clone();
                m.nodes[x].states[k].previous = previous.unwrap_or(first);
            }
        }
        for s in &r.summons {
            let x = m.idx[&s.name];
            for i in &s.inputs {
                let src = m.src(&i.source, x);
                let selected_by = i.selected_by.as_ref().map(|(producer, label)| {
                    AtomC::Outcome(m.lookup(producer, &s.name), label.clone())
                });
                m.nodes[x].inputs.push(InputC {
                    src,
                    optional: i.optional,
                    selected_by,
                    back_edge: false,
                    be_loop: None,
                });
            }
        }
        for s in &r.sites {
            let x = m.idx[&s.name];
            let t = m.lookup(&s.template, &s.name);
            let collection = m.src(&s.collection, x);
            m.nodes[x].site = Some(SiteC {
                template: t,
                collection,
                populations: s.populations.clone(),
                ceiling: s.ceiling,
            });
            m.nodes[t].template_of = Some(x);
        }
        for g in &r.groups {
            let x = m.idx[&g.name];
            let mut members = vec![];
            let mut site = None;
            for mem in &g.members {
                let y = m.lookup(mem, &g.name);
                if m.nodes[y].kind == Kind::Site {
                    site = Some(y);
                    let t = m.nodes[y].site.as_ref().unwrap().template;
                    m.nodes[t].group_of = Some(x);
                } else {
                    members.push(y);
                    m.nodes[y].group_of = Some(x);
                }
            }
            m.nodes[x].cohort = Some(CohortC {
                members,
                site,
                fail_fast: g.fail_fast.clone(),
                outcomes: g.outcomes.clone(),
                is_gather: false,
            });
        }
        for g in &r.gathers {
            let x = m.idx[&g.name];
            let site = m.lookup(&g.site, &g.name);
            m.nodes[x].cohort = Some(CohortC {
                members: vec![],
                site: Some(site),
                fail_fast: None,
                outcomes: g.outcomes.clone(),
                is_gather: true,
            });
        }
        // §5.1 edges.
        let mut edges = vec![];
        for s in &r.summons {
            let x = m.idx[&s.name];
            for (i, inp) in m.nodes[x].inputs.iter().enumerate() {
                if let Some(p) = inp.src.producer() {
                    if p != x {
                        edges.push((p, x, EdgeKind::Input(i)));
                    }
                }
                if let Some(guard) = &inp.selected_by {
                    edges.push((guard.producer(), x, EdgeKind::Atom));
                }
            }
            if let Some(w) = &s.when {
                for alt in dnf(w) {
                    for a in alt {
                        let p = m.atom(&a, &s.name).producer();
                        edges.push((p, x, EdgeKind::Atom));
                    }
                }
            }
            if let Some(a) = &s.again {
                for alt in dnf(a) {
                    for at in alt {
                        let p = m.atom(&at, &s.name).producer();
                        edges.push((p, x, EdgeKind::Again));
                    }
                }
            }
            for st in &m.nodes[x].states {
                if let Some(p) = st.initial.producer() {
                    edges.push((p, x, EdgeKind::Initial));
                }
                if !st.direct {
                    if let Some(p) = st.previous.producer() {
                        edges.push((p, x, EdgeKind::Previous));
                    }
                }
            }
        }
        for x in 0..n {
            if let Some(sc) = &m.nodes[x].site {
                if let Some(p) = sc.collection.producer() {
                    edges.push((p, x, EdgeKind::Collection));
                }
                edges.push((x, sc.template, EdgeKind::Template));
            }
            if let Some(c) = &m.nodes[x].cohort {
                for &y in &c.members {
                    edges.push((y, x, EdgeKind::Member));
                }
                if let Some(s) = c.site {
                    edges.push((s, x, EdgeKind::Expansion));
                    let t = m.nodes[s].site.as_ref().unwrap().template;
                    edges.push((t, x, EdgeKind::Member));
                }
            }
        }
        for (k, &e) in entries.iter().enumerate() {
            let exh = n - entries.len() + k;
            let s = &r
                .summons
                .iter()
                .find(|s| s.name == m.nodes[e].name)
                .unwrap();
            if let Some(a) = &s.again {
                for alt in dnf(a) {
                    for at in alt {
                        let p = m.atom(&at, &s.name).producer();
                        edges.push((p, exh, EdgeKind::Exh));
                    }
                }
            }
        }
        edges.sort_unstable_by_key(|e| (e.0, e.1, format!("{:?}", e.2)));
        edges.dedup();
        m.edges = edges;
        {
            let req = m.adjacency(|j| match m.edges[j].2 {
                EdgeKind::Again | EdgeKind::Previous => false,
                EdgeKind::Input(k) => !m.nodes[m.edges[j].1].inputs[k].optional,
                _ => true,
            });
            m.req_anc = (0..m.nodes.len()).map(|i| reach(&req, i)).collect();
        }
        // Back-edge inputs. Revisions 3–7 (spike decision 2): an entry's
        // input whose producer the entry reaches without that edge (and
        // without any again/previous edge), greedily to a fixpoint. Revision
        // 8: any member's input, as a fixpoint over membership (§4.4).
        let mut be: BTreeSet<usize> = m
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e.2, EdgeKind::Again | EdgeKind::Previous))
            .map(|(i, _)| i)
            .collect();
        let mut required_members: Option<Vec<BTreeSet<usize>>> = None;
        let be_inputs: BTreeSet<usize> = if matches!(
            cfg.prev_visit,
            PrevVisitRule::RequiredSkeleton | PrevVisitRule::RequiredSkeletonBypass
        ) {
            let (mut set, members) = m.required_skeleton_classification(&entries, &be);
            // Revision 8.2 (V3): the bypassed inputs found on the 8.1 model.
            for (i, &(_, x, k)) in m.edges.iter().enumerate() {
                if let EdgeKind::Input(k) = k {
                    if forced.contains(&(x, k)) {
                        set.insert(i);
                    }
                }
            }
            m.prev_fixpoints = vec![m.edge_names(&set)];
            required_members = Some(members);
            set
        } else if cfg.prev_visit == PrevVisitRule::EntryOnly {
            let mut be_inputs: BTreeSet<usize> = BTreeSet::new();
            loop {
                let mut grew = false;
                for (i, &(p, x, k)) in m.edges.iter().enumerate() {
                    if !matches!(k, EdgeKind::Input(_))
                        || !entries.contains(&x)
                        || be_inputs.contains(&i)
                    {
                        continue;
                    }
                    let adj =
                        m.adjacency(|j| j != i && !be.contains(&j) && !be_inputs.contains(&j));
                    if reach(&adj, x)[p] {
                        be_inputs.insert(i);
                        grew = true;
                    }
                }
                if !grew {
                    break;
                }
            }
            be_inputs
        } else {
            let cands = m.prev_visit_candidates(&be);
            let fx = m.prev_visit_fixpoints(&entries, &be, &cands);
            m.prev_fixpoints = fx.iter().map(|c| m.edge_names(c)).collect();
            match fx.len() {
                1 => fx[0].clone(),
                0 => {
                    m.refuse(
                        "PreviousVisitUnclassified",
                        "no classification of previous-visit inputs is a fixpoint".into(),
                    );
                    BTreeSet::new()
                }
                _ => {
                    let alts: Vec<Vec<String>> = m.prev_fixpoints.clone();
                    m.refuse(
                        "AmbiguousPreviousVisit",
                        format!("{} classifications are fixpoints: {alts:?}", fx.len()),
                    );
                    fx[0].clone()
                }
            }
        };
        if !cfg.back_edge_inputs_in_skeleton {
            be.extend(be_inputs.iter().copied());
        }
        m.back_edges = be;
        let adj = m.adjacency(|j| !m.back_edges.contains(&j));
        // Acyclicity (Kahn).
        let mut indeg = vec![0usize; n];
        for v in &adj {
            for &w in v {
                indeg[w] += 1;
            }
        }
        let mut q: Vec<usize> = (0..n).filter(|&i| indeg[i] == 0).collect();
        let mut done = 0;
        while let Some(v) = q.pop() {
            done += 1;
            for &w in &adj[v] {
                indeg[w] -= 1;
                if indeg[w] == 0 {
                    q.push(w);
                }
            }
        }
        if done < n {
            m.acyclic = false;
            let cyc: Vec<String> = (0..n)
                .filter(|&i| indeg[i] > 0)
                .map(|i| m.nodes[i].name.clone())
                .collect();
            let mut msg = format!("cycle not closed by declared back-edge dependencies: {cyc:?}");
            if cfg.cycle_suggests_optional {
                m.closable_reads = Self::closable_reads(r, cfg, &m, &adj, &indeg);
                if !m.closable_reads.is_empty() {
                    msg.push_str(&format!(
                        "; make one of {:?} optional = true to read the most recent earlier visit's (absent on visit 1), or use state with an initial",
                        m.closable_reads
                    ));
                }
            }
            m.refuse("UnboundedCycle", msg);
        }
        m.anc = (0..n).map(|i| reach(&adj, i)).collect();
        if !m.acyclic {
            for i in 0..n {
                m.anc[i][i] = false;
            }
        }
        // Loops (§5.2).
        for (k, &e) in entries.iter().enumerate() {
            let exh = n - entries.len() + k;
            let s = r
                .summons
                .iter()
                .find(|s| s.name == m.nodes[e].name)
                .unwrap();
            let bps: BTreeSet<usize> = m
                .edges
                .iter()
                .enumerate()
                .filter(|(i, ed)| ed.1 == e && m.back_edges_all(*i, &be_inputs))
                .map(|(_, ed)| ed.0)
                .collect();
            if s.max_visits.is_some() && bps.is_empty() {
                m.refuse(
                    "MaxVisitsWithoutBackEdge",
                    format!("{} declares max_visits but no back-edge dependency", s.name),
                );
            }
            if s.max_visits.is_none() && !bps.is_empty() {
                m.refuse(
                    "BackEdgeWithoutMaxVisits",
                    format!("{} has back-edge dependencies but no max_visits", s.name),
                );
            }
            // Revision 8: previous-visit inputs of any member are back-edge
            // dependencies too (see `members_for`), iterated with membership.
            // Revision 8.1: membership on the required skeleton, with only
            // `again` and `previous` as back-edge dependencies.
            let mut members = BTreeSet::from([e]);
            if let Some(rm) = &required_members {
                members.clone_from(&rm[k]);
            }
            while required_members.is_none() {
                let mut deps = bps.clone();
                if cfg.prev_visit != PrevVisitRule::EntryOnly {
                    for &i in &be_inputs {
                        let (p, x, _) = m.edges[i];
                        if members.contains(&x) {
                            deps.insert(p);
                        }
                    }
                }
                let mut next = BTreeSet::from([e]);
                for y in 0..n {
                    let from_e = y == e || m.anc[e][y];
                    let to_bp = deps.iter().any(|&b| b == y || m.anc[y][b]);
                    if from_e && to_bp && m.nodes[y].kind != Kind::Exhaustion {
                        next.insert(y);
                    }
                }
                if next == members {
                    break;
                }
                members = next;
            }
            for &b in &bps {
                if b != e && !m.anc[e][b] {
                    m.refuse(
                        "BackEdgeOnNonMember",
                        format!(
                            "{}: back-edge dependency on non-member {}",
                            s.name, m.nodes[b].name
                        ),
                    );
                }
            }
            m.nodes[e].entry_of = Some(k);
            m.nodes[exh].exh_of = Some(k);
            m.loops.push(LoopInfo {
                entry: e,
                members,
                parent: None,
                depth: 0,
                exh,
                back_producers: bps,
            });
        }
        let nl = m.loops.len();
        if cfg.membership_closed {
            loop {
                let mut grew = false;
                for i in 0..nl {
                    for j in 0..nl {
                        if i != j
                            && m.loops[i].members.contains(&m.loops[j].entry)
                            && !m.loops[i].members.is_superset(&m.loops[j].members)
                        {
                            let add = m.loops[j].members.clone();
                            m.loops[i].members.extend(add);
                            grew = true;
                        }
                    }
                }
                if !grew {
                    break;
                }
            }
        }
        for i in 0..nl {
            for j in i + 1..nl {
                let a = &m.loops[i].members;
                let b = &m.loops[j].members;
                if a.intersection(b).next().is_some() && !a.is_subset(b) && !b.is_subset(a) {
                    let msg = format!(
                        "{} and {} overlap without nesting",
                        m.nodes[m.loops[i].entry].name, m.nodes[m.loops[j].entry].name
                    );
                    m.refuse("OverlappingLoops", msg);
                }
            }
        }
        for i in 0..nl {
            let mut best: Option<usize> = None;
            for j in 0..nl {
                if i != j
                    && m.loops[i].members.is_subset(&m.loops[j].members)
                    && m.loops[i].members.len() < m.loops[j].members.len()
                    && best.is_none_or(|b| m.loops[j].members.len() < m.loops[b].members.len())
                {
                    best = Some(j);
                }
            }
            m.loops[i].parent = best;
        }
        for i in 0..nl {
            let mut d = 0;
            let mut c = m.loops[i].parent;
            while let Some(p) = c {
                d += 1;
                c = m.loops[p].parent;
            }
            m.loops[i].depth = d;
        }
        for i in 0..nl {
            for j in i + 1..nl {
                if m.loops[i].parent != m.loops[j].parent {
                    continue;
                }
                let ordered = |a: usize, b: usize| {
                    m.loops[a]
                        .members
                        .iter()
                        .any(|&x| m.loops[b].members.iter().any(|&y| m.anc[x][y]))
                };
                if !ordered(i, j) && !ordered(j, i) {
                    let msg = format!(
                        "{} and {} are parallel siblings",
                        m.nodes[m.loops[i].entry].name, m.nodes[m.loops[j].entry].name
                    );
                    m.refuse("ParallelSiblingLoops", msg);
                }
            }
        }
        m.ctx = (0..n)
            .map(|x| {
                if let Some(l) = m.nodes[x].exh_of {
                    return Some(l);
                }
                (0..nl)
                    .filter(|&l| m.loops[l].members.contains(&x))
                    .min_by_key(|&l| m.loops[l].members.len())
            })
            .collect();
        // §4.4: each previous-visit input belongs to the innermost loop
        // containing reader and producer. Revision 8: a member's read of its
        // own slot is one too (`code` reading `code.work`, §2.5).
        for &i in &be_inputs {
            if let (p, x, EdgeKind::Input(k)) = m.edges[i] {
                let bl = (0..nl)
                    .filter(|&l| m.loops[l].members.contains(&x) && m.loops[l].members.contains(&p))
                    .min_by_key(|&l| m.loops[l].members.len())
                    .or(m.ctx[x]);
                m.nodes[x].inputs[k].back_edge = true;
                m.nodes[x].inputs[k].be_loop = bl;
            }
        }
        if cfg.prev_visit != PrevVisitRule::EntryOnly {
            for x in 0..n {
                let Some(l) = m.ctx[x] else { continue };
                for inp in &mut m.nodes[x].inputs {
                    if inp.src.producer() == Some(x)
                        && matches!(inp.src, SrcC::Slot(..) | SrcC::Evidence(..) | SrcC::Disp(_))
                    {
                        inp.back_edge = true;
                        inp.be_loop = Some(l);
                    }
                }
            }
        }

        // Alternatives (§4.3, §5.3).
        m.alts = vec![vec![]; n];
        m.again_alts = vec![vec![]; n];
        for s in &r.summons {
            let x = m.idx[&s.name];
            if m.nodes[x].template_of.is_some() {
                continue;
            }
            let is_entry = m.nodes[x].entry_of.is_some();
            let when_alts: Vec<Vec<Atom>> = s.when.as_ref().map_or(vec![vec![]], dnf);
            for atoms in when_alts {
                let atoms: Vec<AtomC> = atoms.iter().map(|a| m.atom(a, &s.name)).collect();
                let alt = m.alt(
                    x,
                    atoms,
                    if is_entry {
                        AltKind::Visit1
                    } else {
                        AltKind::When
                    },
                );
                m.alts[x].push(alt);
            }
            if let Some(a) = &s.again {
                for atoms in dnf(a) {
                    let atoms: Vec<AtomC> = atoms.iter().map(|a| m.atom(a, &s.name)).collect();
                    let alt = m.alt(x, atoms, AltKind::Again);
                    m.again_alts[x].push(alt);
                }
            }
        }
        for x in 0..n {
            if let Some(sc) = &m.nodes[x].site {
                let reqs: Vec<usize> = sc.collection.producer().into_iter().collect();
                m.alts[x].push(AltC {
                    atoms: vec![],
                    frontier: reqs.clone(),
                    reqs,
                    dp: vec![],
                });
            }
        }
        // Continuation-only (§4.4): greatest fixpoint.
        m.co = vec![false; n];
        for l in 0..nl {
            let e = m.loops[l].entry;
            let mut set: BTreeSet<usize> = m.loops[l]
                .members
                .iter()
                .copied()
                .filter(|&y| {
                    y != e
                        && m.ctx[y] == Some(l)
                        && m.nodes[y].kind == Kind::Summon
                        && m.nodes[y].template_of.is_none()
                })
                .collect();
            loop {
                let before = set.len();
                let snapshot = set.clone();
                set.retain(|&y| {
                    let outs: Vec<(usize, usize)> = m
                        .edges
                        .iter()
                        .enumerate()
                        .filter(|(_, ed)| ed.0 == y)
                        .map(|(i, ed)| (i, ed.1))
                        .collect();
                    !outs.is_empty()
                        && outs.iter().all(|&(i, z)| {
                            (z == e && m.back_edges_all(i, &be_inputs))
                                || (be_inputs.contains(&i)
                                    && matches!(m.edges[i].2, EdgeKind::Input(k)
                                        if m.nodes[z].inputs[k].be_loop == Some(l)))
                                || snapshot.contains(&z)
                        })
                });
                if set.len() == before {
                    break;
                }
            }
            for y in set {
                m.co[y] = true;
            }
        }
        m.co_skip = (0..n)
            .map(|y| {
                if !m.co[y] {
                    return false;
                }
                let l = m.ctx[y].unwrap();
                let e = m.loops[l].entry;
                let dps: Vec<usize> = m.again_alts[e].iter().flat_map(|a| a.dp.clone()).collect();
                m.alts[y].iter().all(|a| {
                    a.frontier
                        .iter()
                        .all(|&f| dps.iter().any(|&d| d == f || m.anc[d][f]))
                })
            })
            .collect();
        m.scope = m.ctx.clone();
        m.per_visit = vec![false; n];
        if cfg.scope == ScopeRule::Computed {
            m.compute_scopes();
        } else {
            m.attachments();
            if cfg.attachment == AttachmentRule::Sets {
                m.classify();
            }
        }
        // Revision 8.2 refined (W2): a bypassed read by a non-member belongs
        // to the innermost loop containing the producer whose visit holds
        // the reader's scope.
        for &(x, k) in forced {
            if m.nodes[x].inputs[k].be_loop.is_some() {
                continue;
            }
            let Some(p) = m.nodes[x].inputs[k].src.producer() else {
                continue;
            };
            let bl = (0..m.loops.len())
                .filter(|&l| {
                    m.loops[l].members.contains(&p)
                        && m.scope[x].is_some_and(|sl| m.loop_encloses(l, sl))
                })
                .min_by_key(|&l| m.loops[l].members.len());
            m.nodes[x].inputs[k].be_loop = bl;
        }
        // After the scopes: a forced read by a non-member gets its loop only
        // once its scope is known (revision 8.3).
        if cfg.undeliverable_refused {
            m.find_undeliverable();
        }
        if cfg.outer_previous_refused {
            m.outer_previous();
        }
        m
    }

    /// Whether a visit of loop `l` holds `x` (§4.4 step 3, revision 8.3):
    /// `x` is a member, or (with `bypass_scope`) its computed scope is
    /// inside `l`.
    #[must_use]
    pub fn holds(&self, l: usize, x: usize) -> bool {
        self.loops[l].members.contains(&x)
            || (self.cfg.bypass_scope
                && self
                    .scope
                    .get(x)
                    .copied()
                    .flatten()
                    .is_some_and(|sl| self.loop_encloses(l, sl)))
    }

    /// §4.4 step 3 (revision 8.3): `p` is upstream in `x`'s visit.
    #[must_use]
    pub fn upstream_in_visit(&self, p: usize, x: usize) -> bool {
        let anc = if self.cfg.holds_rule {
            self.req_anc[p][x]
        } else {
            self.anc[p][x]
        };
        anc && (0..self.loops.len()).any(|l| self.loops[l].members.contains(&p) && self.holds(l, x))
    }

    /// Revision 8.3, step 3's first clause for readers the required-skeleton
    /// construction does not see: an optional read by a non-member `x`
    /// whose visit some loop of `p` holds, with `p` not upstream in it.
    /// Already-forced reads are re-examined, for the stability check.
    #[must_use]
    pub fn held_not_upstream(&self) -> BTreeSet<(usize, usize)> {
        let mut out = BTreeSet::new();
        if !self.cfg.holds_rule || !self.acyclic {
            return out;
        }
        for x in 0..self.nodes.len() {
            if self.nodes[x].kind != Kind::Summon
                || self.nodes[x].template_of.is_some()
                || self.loops.iter().any(|l| l.members.contains(&x))
            {
                continue;
            }
            for (k, inp) in self.nodes[x].inputs.iter().enumerate() {
                let Some(p) = inp.src.producer() else {
                    continue;
                };
                if !inp.optional
                    || p == x
                    || (inp.back_edge && !self.bypassed.contains(&(x, k)))
                    || !matches!(inp.src, SrcC::Slot(..) | SrcC::Evidence(..) | SrcC::Disp(_))
                {
                    continue;
                }
                let held = (0..self.loops.len())
                    .any(|l| self.loops[l].members.contains(&p) && self.holds(l, x));
                if held && !self.req_anc[p][x] {
                    out.insert((x, k));
                }
            }
        }
        out
    }

    /// §4.4 revision 8: the input edges a previous-visit classification may
    /// contain: those that close a cycle once `again`/`previous` edges are
    /// removed. Under `MembersOptional`, a non-optional input is never one:
    /// it is a requirement, so it fixes the order within the visit.
    fn prev_visit_candidates(&self, base: &BTreeSet<usize>) -> Vec<usize> {
        let mut out = vec![];
        for (i, &(p, x, k)) in self.edges.iter().enumerate() {
            let EdgeKind::Input(k) = k else { continue };
            if self.nodes[x].inputs[k].selected_by.is_some() {
                // Guarded inputs explicitly bind the current occurrence;
                // they cannot be rewritten into historical back-edge reads.
                continue;
            }
            if self.cfg.prev_visit == PrevVisitRule::MembersOptional
                && !self.nodes[x].inputs[k].optional
            {
                continue;
            }
            let adj = self.adjacency(|j| j != i && !base.contains(&j));
            if reach(&adj, x)[p] {
                out.push(i);
            }
        }
        out
    }

    /// §4.4 revision 8.1 (U3's fix), the one construction: build the
    /// required skeleton (every edge except optional inputs and `again`/
    /// `previous`), compute loops and members on it with `again`/`previous`
    /// as the only back-edge dependencies, and classify an optional input of
    /// `M` from `P` as previous-visit when `M` and `P` share a loop and `P`
    /// is not a required-skeleton ancestor of `M`. Returns the classified
    /// edges and each loop's members (indexed like `entries`).
    fn required_skeleton_classification(
        &self,
        entries: &[usize],
        base: &BTreeSet<usize>,
    ) -> (BTreeSet<usize>, Vec<BTreeSet<usize>>) {
        let n = self.nodes.len();
        let optional = |i: usize| matches!(self.edges[i].2, EdgeKind::Input(k) if self.nodes[self.edges[i].1].inputs[k].optional);
        let adj = self.adjacency(|j| !base.contains(&j) && !optional(j));
        let anc: Vec<Vec<bool>> = (0..n).map(|i| reach(&adj, i)).collect();
        let mut loops: Vec<BTreeSet<usize>> = entries
            .iter()
            .map(|&e| {
                let bps: BTreeSet<usize> = self
                    .edges
                    .iter()
                    .enumerate()
                    .filter(|(i, ed)| base.contains(i) && ed.1 == e)
                    .map(|(_, ed)| ed.0)
                    .collect();
                (0..n)
                    .filter(|&y| {
                        (y == e || anc[e][y])
                            && bps.iter().any(|&b| b == y || anc[y][b])
                            && self.nodes[y].kind != Kind::Exhaustion
                    })
                    .chain([e])
                    .collect()
            })
            .collect();
        if self.cfg.membership_closed {
            loop {
                let mut grew = false;
                for i in 0..loops.len() {
                    for j in 0..loops.len() {
                        if i != j
                            && loops[i].contains(&entries[j])
                            && !loops[i].is_superset(&loops[j])
                        {
                            let add = loops[j].clone();
                            loops[i].extend(add);
                            grew = true;
                        }
                    }
                }
                if !grew {
                    break;
                }
            }
        }
        let set = (0..self.edges.len())
            .filter(|&i| {
                let (p, x, _) = self.edges[i];
                optional(i) && loops.iter().any(|l| l.contains(&x) && l.contains(&p)) && !anc[p][x]
            })
            .collect();
        (set, loops)
    }

    /// §4.4/§5.4 revision 8.1 (U5): an optional input is undeliverable when
    /// the walk could never find its producer, in any visit. The walk's
    /// history follows every dependency, across visits too (`again`,
    /// `previous`, previous-visit inputs), except an optional read that is
    /// itself undeliverable, so this is a greatest fixpoint, from "every
    /// input deliverable", removing the undeliverable ones' edges.
    /// - A previous-visit input of loop `l`: the producer reaches none of
    ///   `l`'s `again`/`previous` producers, which the next visit's entry is
    ///   anchored on.
    /// - Any other optional input: the producer reaches no source of a
    ///   required edge into the reader, so its anchors' histories never hold
    ///   it.
    fn find_undeliverable(&mut self) {
        let mut cand: Vec<(usize, usize, usize)> = vec![];
        for (i, &(p, x, kind)) in self.edges.iter().enumerate() {
            let EdgeKind::Input(k) = kind else { continue };
            let inp = &self.nodes[x].inputs[k];
            if inp.optional
                && self.nodes[x].template_of.is_none()
                && self.nodes[x].kind == Kind::Summon
                && matches!(inp.src, SrcC::Slot(..) | SrcC::Evidence(..) | SrcC::Disp(_))
            {
                cand.push((i, p, x));
            }
        }
        let mut gone: BTreeSet<usize> = BTreeSet::new();
        loop {
            let mut grew = false;
            for &(i, p, x) in &cand {
                if gone.contains(&i) {
                    continue;
                }
                let adj = self.adjacency(|j| j != i && !gone.contains(&j));
                let r = reach(&adj, p);
                let k = match self.edges[i].2 {
                    EdgeKind::Input(k) => k,
                    _ => unreachable!(),
                };
                let inp = &self.nodes[x].inputs[k];
                let targets: Vec<usize> = if inp.back_edge {
                    inp.be_loop.map_or(vec![], |l| {
                        let e = self.loops[l].entry;
                        self.edges
                            .iter()
                            .filter(|ed| {
                                ed.1 == e && matches!(ed.2, EdgeKind::Again | EdgeKind::Previous)
                            })
                            .map(|ed| ed.0)
                            .collect()
                    })
                } else {
                    self.edges
                        .iter()
                        .filter(|ed| {
                            ed.1 == x
                                && match ed.2 {
                                    EdgeKind::Input(j) => !self.nodes[x].inputs[j].optional,
                                    EdgeKind::Again | EdgeKind::Previous => false,
                                    _ => true,
                                }
                        })
                        .map(|ed| ed.0)
                        .collect()
                };
                // Revision 8.2 (V3): a bypassed input's producer is a
                // required-skeleton ancestor of the reader, so this visit's
                // fact is in its history whenever it ran upstream.
                let here = inp.back_edge && self.bypassed.contains(&(x, k)) && self.req_anc[p][x];
                if !here && !targets.iter().any(|&q| q == p || r[q]) {
                    gone.insert(i);
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        let mut out = BTreeSet::new();
        for &(i, p, x) in &cand {
            if !gone.contains(&i) {
                continue;
            }
            let EdgeKind::Input(k) = self.edges[i].2 else {
                unreachable!()
            };
            out.insert((x, k));
            let msg = format!(
                "{} input {k}: {} is never in {}'s causal history, so the input could never be delivered",
                self.nodes[x].name, self.nodes[p].name, self.nodes[x].name
            );
            self.refuse("UndeliverableInput", msg);
        }
        self.undeliverable = out;
    }

    /// §4.4 step 4 (revision 8.2, V1): a previous-visit input belongs to the
    /// innermost loop containing reader and producer. When that loop
    /// encloses the reader's innermost loop, every earlier visit of it lies
    /// outside the reader's round, which the walk never leaves: refused.
    fn outer_previous(&mut self) {
        let mut found = vec![];
        for x in 0..self.nodes.len() {
            let Some(cx) = self.ctx[x].or(self.scope[x]) else {
                continue;
            };
            for (k, inp) in self.nodes[x].inputs.iter().enumerate() {
                let (true, Some(bl), Some(p)) = (inp.back_edge, inp.be_loop, inp.src.producer())
                else {
                    continue;
                };
                if bl != cx && self.loop_encloses(bl, cx) {
                    found.push((x, k, p, bl, cx));
                }
            }
        }
        for (x, k, p, bl, cx) in found {
            let (bn, cn) = (
                self.nodes[self.loops[bl].entry].name.clone(),
                self.nodes[self.loops[cx].entry].name.clone(),
            );
            let msg = format!(
                "{} input {k}: {} is in loop {bn}, which encloses {}'s loop {cn}. {cn} starts afresh in each {bn} visit, so an earlier {bn} visit is never reachable. Declare {bn}.state with an initial and previous = {}, and read that",
                self.nodes[x].name, self.nodes[p].name, self.nodes[x].name, self.nodes[p].name
            );
            self.undeliverable.insert((x, k));
            self.refuse("OuterVisitUnreachable", msg);
        }
    }

    /// §4.4 step 1 (revision 8.2, V4): the non-optional input edges among the
    /// nodes left on a refused cycle that, made optional, leave an acyclic
    /// skeleton in which the read is a previous-visit input of some loop.
    fn closable_reads(
        r: &Ritual,
        cfg: &Config,
        m: &Model,
        _adj: &[Vec<usize>],
        indeg: &[usize],
    ) -> Vec<String> {
        let probe = Config {
            prev_visit: PrevVisitRule::RequiredSkeleton,
            cycle_suggests_optional: false,
            ..*cfg
        };
        let mut out = vec![];
        for &(p, x, k) in &m.edges {
            let EdgeKind::Input(k) = k else { continue };
            if indeg[p] == 0 || indeg[x] == 0 || m.nodes[x].inputs[k].optional {
                continue;
            }
            let Some(s) = r.summons.iter().position(|s| s.name == m.nodes[x].name) else {
                continue;
            };
            let mut r2 = r.clone();
            r2.summons[s].inputs[k].optional = true;
            let m2 = Self::compile_with(&r2, &probe, &BTreeSet::new());
            let inp = &m2.nodes[x].inputs[k];
            if m2.acyclic && inp.back_edge {
                out.push(format!(
                    "{}→{}[{k}] in {}",
                    m.nodes[p].name,
                    m.nodes[x].name,
                    m2.loop_name(inp.be_loop)
                ));
            }
        }
        out
    }

    /// Loop membership (§5.2, with closure when configured) for one set of
    /// back-edge dependencies, indexed like `entries`.
    fn members_for(&self, entries: &[usize], back: &BTreeSet<usize>) -> Vec<BTreeSet<usize>> {
        let n = self.nodes.len();
        let adj = self.adjacency(|j| !back.contains(&j));
        let anc: Vec<Vec<bool>> = (0..n).map(|i| reach(&adj, i)).collect();
        let mut loops: Vec<BTreeSet<usize>> = entries
            .iter()
            .map(|&e| {
                // §4.4 revision 8: the loop's back-edge dependencies include
                // previous-visit inputs of *any* member, so a producer read
                // that way by a member is a dependency too (`audit` in the
                // plan's located message). Iterated with membership.
                let mut mem = BTreeSet::from([e]);
                loop {
                    let bps: BTreeSet<usize> = self
                        .edges
                        .iter()
                        .enumerate()
                        .filter(|(i, ed)| {
                            back.contains(i)
                                && (ed.1 == e
                                    || (self.cfg.prev_visit != PrevVisitRule::EntryOnly
                                        && mem.contains(&ed.1)
                                        && matches!(ed.2, EdgeKind::Input(_))))
                        })
                        .map(|(_, ed)| ed.0)
                        .collect();
                    let mut next = BTreeSet::from([e]);
                    for (y, anc_y) in anc.iter().enumerate() {
                        if (y == e || anc[e][y])
                            && bps.iter().any(|&b| b == y || anc_y[b])
                            && self.nodes[y].kind != Kind::Exhaustion
                        {
                            next.insert(y);
                        }
                    }
                    if next == mem {
                        break mem;
                    }
                    mem = next;
                }
            })
            .collect();
        if self.cfg.membership_closed {
            loop {
                let mut grew = false;
                for i in 0..loops.len() {
                    for j in 0..loops.len() {
                        if i != j
                            && loops[i].contains(&entries[j])
                            && !loops[i].is_superset(&loops[j])
                        {
                            let add = loops[j].clone();
                            loops[i].extend(add);
                            grew = true;
                        }
                    }
                }
                if !grew {
                    break;
                }
            }
        }
        loops
    }

    /// §4.4 revision 8, one application of the classification to the
    /// candidate set `c`: the candidates whose reader and producer share a
    /// loop (membership under `c`) and whose producer the reader reaches in
    /// the skeleton `c` leaves, without that edge.
    fn classify_once(
        &self,
        entries: &[usize],
        base: &BTreeSet<usize>,
        cands: &[usize],
        c: &BTreeSet<usize>,
    ) -> BTreeSet<usize> {
        let mut back = base.clone();
        back.extend(c.iter().copied());
        let loops = self.members_for(entries, &back);
        cands
            .iter()
            .copied()
            .filter(|&i| {
                let (p, x, _) = self.edges[i];
                loops.iter().any(|l| l.contains(&x) && l.contains(&p)) && {
                    let adj = self.adjacency(|j| j != i && !back.contains(&j));
                    reach(&adj, x)[p]
                }
            })
            .collect()
    }

    /// Every fixpoint `c = classify_once(c)` over subsets of the candidates.
    fn prev_visit_fixpoints(
        &self,
        entries: &[usize],
        base: &BTreeSet<usize>,
        cands: &[usize],
    ) -> Vec<BTreeSet<usize>> {
        assert!(
            cands.len() <= 16,
            "{}: {} previous-visit candidates",
            self.name,
            cands.len()
        );
        let mut out = vec![];
        for mask in 0u32..(1 << cands.len()) {
            let c: BTreeSet<usize> = cands
                .iter()
                .enumerate()
                .filter(|(b, _)| mask & (1 << b) != 0)
                .map(|(_, &i)| i)
                .collect();
            if self.classify_once(entries, base, cands, &c) == c {
                out.push(c);
            }
        }
        out
    }

    fn edge_names(&self, c: &BTreeSet<usize>) -> Vec<String> {
        c.iter()
            .map(|&i| {
                let (p, x, k) = self.edges[i];
                let k = match k {
                    EdgeKind::Input(k) => k,
                    _ => usize::MAX,
                };
                format!("{}→{}[{k}]", self.nodes[p].name, self.nodes[x].name)
            })
            .collect()
    }

    /// The naive reading of "iterated to a fixpoint": start from no
    /// previous-visit inputs and apply the classification to every candidate
    /// at once, `rounds` times. Returns each round's set.
    #[must_use]
    pub fn prev_visit_iteration(&self, rounds: usize) -> Vec<Vec<String>> {
        let entries: Vec<usize> = self.loops.iter().map(|l| l.entry).collect();
        let base: BTreeSet<usize> = self
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e.2, EdgeKind::Again | EdgeKind::Previous))
            .map(|(i, _)| i)
            .collect();
        let cands = self.prev_visit_candidates(&base);
        let mut c = BTreeSet::new();
        let mut out = vec![];
        for _ in 0..rounds {
            c = self.classify_once(&entries, &base, &cands, &c);
            out.push(self.edge_names(&c));
        }
        out
    }

    /// §5.2 revision 6: place every non-member at the deepest lifted scope of
    /// its frontier facts. Lifting needs the §7.1 analysis of each loop, and
    /// that analysis needs the placement, so iterate from "every non-member
    /// at the root" (where every fact it reads is visible to every loop's
    /// projection) to a fixpoint. Each round settles at least one more layer
    /// of the skeleton, so the node count bounds the rounds. No attachment.
    fn compute_scopes(&mut self) {
        let n = self.nodes.len();
        self.side = vec![false; n];
        self.side_exits = vec![BTreeSet::new(); n];
        self.side_loop = vec![None; n];
        self.att_loops = vec![BTreeSet::new(); n];
        let structural = !self.acyclic
            || self.has_refusal("OverlappingLoops")
            || self.has_refusal("ParallelSiblingLoops");
        if !structural {
            for x in 0..n {
                if let Some(site) = self.nodes[x].template_of {
                    self.scope[x] = self.ctx[site];
                }
            }
            let mut converged = false;
            for _ in 0..=n {
                let (scope, info) = crate::checker::computed_scopes(self);
                let done = scope == self.scope;
                self.scope = scope;
                self.scopes = Some(info);
                if done {
                    converged = true;
                    break;
                }
            }
            if let Some(info) = &mut self.scopes {
                info.converged = converged;
            }
        }
        self.ceiling_loops = (0..n).map(|x| self.enclosing(self.scope[x])).collect();
    }

    /// §5.2 revision 5: classify every node as per-scope or per-visit, with
    /// the once-per-parent-visit facts that §7.1 computes, and set the rule-3
    /// loops and the §4.4 ceiling from the class.
    fn classify(&mut self) {
        let pv = crate::checker::per_visit_loops(self);
        for (x, loops) in pv.into_iter().enumerate() {
            let enc = self.enclosing(self.ctx[x]);
            self.per_visit[x] = !loops.is_empty();
            self.side[x] = !loops.is_empty();
            self.side_loop[x] = loops.iter().copied().max_by_key(|&l| self.loops[l].depth);
            let mut cl = enc;
            if self.cfg.admission_identity == AdmissionIdentity::ByClass {
                cl.extend(loops.iter().copied());
            }
            self.ceiling_loops[x] = cl;
            self.side_exits[x] = loops;
        }
    }

    /// The loops below `x`'s context that an attachment of `x` can name.
    #[must_use]
    pub fn attached_loops(&self, x: usize) -> BTreeSet<usize> {
        let enc = self.enclosing(self.ctx[x]);
        self.att_loops[x].difference(&enc).copied().collect()
    }

    /// The loops enclosing context `c`, including `c`.
    #[must_use]
    pub fn enclosing(&self, c: Option<usize>) -> BTreeSet<usize> {
        let mut out = BTreeSet::new();
        let mut cur = c;
        while let Some(l) = cur {
            out.insert(l);
            cur = self.loops[l].parent;
        }
        out
    }

    /// §7.2: `x` can reach a continuation: it is a loop member (so it is on a
    /// path to a back-edge dependency), or it reaches a loop entry.
    #[must_use]
    pub fn reaches_any_continuation(&self, x: usize) -> bool {
        self.ctx[x].is_some()
            || self
                .loops
                .iter()
                .any(|l| l.parent.is_none() && (l.entry == x || self.anc[x][l.entry]))
    }

    /// The admissions alternatives of a node for attachment purposes: its own
    /// (`when`, visit 1, `again`), a group's first member's, a Gather's site's.
    fn adm_alts(&self, x: usize) -> Vec<&AltC> {
        if let Some(c) = &self.nodes[x].cohort {
            let src = c.members.first().copied().or(c.site);
            return src.map_or(vec![], |y| self.adm_alts(y));
        }
        if let Some(site) = self.nodes[x].template_of {
            return self.adm_alts(site);
        }
        self.alts[x].iter().chain(&self.again_alts[x]).collect()
    }

    /// Side branches, attachment loops and ceiling loops, in skeleton order.
    fn attachments(&mut self) {
        let n = self.nodes.len();
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by_key(|&x| (0..n).filter(|&a| self.anc[a][x]).count());
        self.side = vec![false; n];
        self.side_exits = vec![BTreeSet::new(); n];
        self.side_loop = vec![None; n];
        self.att_loops = vec![BTreeSet::new(); n];
        self.ceiling_loops = vec![BTreeSet::new(); n];
        let inherited = self.cfg.attachment == AttachmentRule::Inherited;
        let sets = self.cfg.attachment == AttachmentRule::Sets;
        for x in order {
            let enc = self.enclosing(self.ctx[x]);
            let mut att = enc.clone();
            if sets {
                // Revision 5: an `Exhaustion` is anchored, through its loop's
                // members, on its entry, so it can name what the entry names.
                if let Some(l) = self.nodes[x].exh_of {
                    let e = self.loops[l].entry;
                    att.extend(self.att_loops[e].iter().copied());
                }
            }
            let mut sx = BTreeSet::new();
            for alt in self.adm_alts(x) {
                for &f in &alt.frontier {
                    att.extend(self.att_loops[f].iter().copied());
                    let mut fl = self.enclosing(self.ctx[f]);
                    if inherited && self.side[f] {
                        fl.extend(self.side_exits[f].iter().copied());
                    }
                    sx.extend(fl.difference(&enc).copied());
                }
            }
            let is_node = matches!(
                self.nodes[x].kind,
                Kind::Summon | Kind::Site | Kind::Group | Kind::Gather
            );
            let side = is_node && !sx.is_empty() && !self.reaches_any_continuation(x);
            self.side[x] = side;
            if side {
                self.side_loop[x] = sx.iter().copied().max_by_key(|&l| self.loops[l].depth);
                self.side_exits[x] = sx;
            }
            self.att_loops[x] = att;
            let mut cl = enc;
            if side && self.cfg.admission_identity == AdmissionIdentity::Attachment {
                cl.extend(self.side_exits[x].iter().copied());
            }
            self.ceiling_loops[x] = cl;
        }
    }

    /// §4.4 worst-case Activation count with each budget at its declared
    /// maximum: the product over the ceiling loops, times the fan-out ceiling
    /// for a template.
    #[must_use]
    pub fn worst_case(&self, x: usize) -> u64 {
        let mut w: u64 = self.ceiling_loops[x]
            .iter()
            .map(|&l| u64::from(self.nodes[self.loops[l].entry].max_visits.unwrap_or(1)))
            .product();
        if let Some(site) = self.nodes[x].template_of {
            w *= u64::from(self.nodes[site].site.as_ref().unwrap().ceiling);
        }
        w
    }

    fn push(&mut self, n: NodeInfo) {
        self.idx.insert(n.name.clone(), self.nodes.len());
        self.nodes.push(n);
    }

    fn refuse(&mut self, code: &'static str, msg: String) {
        self.refusals.push(Refusal { code, msg });
    }

    fn lookup(&mut self, name: &str, at: &str) -> usize {
        if let Some(&i) = self.idx.get(name) {
            i
        } else {
            panic!("{at}: unknown producer {name}")
        }
    }

    fn back_edges_all(&self, i: usize, be_inputs: &BTreeSet<usize>) -> bool {
        matches!(self.edges[i].2, EdgeKind::Again | EdgeKind::Previous) || be_inputs.contains(&i)
    }

    fn adjacency(&self, keep: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
        let mut adj = vec![vec![]; self.nodes.len()];
        for (i, &(a, b, _)) in self.edges.iter().enumerate() {
            if keep(i) {
                adj[a].push(b);
            }
        }
        adj
    }

    fn src(&mut self, s: &crate::ritual::Source, at: usize) -> SrcC {
        use crate::ritual::Source as S;
        let at_name = self.nodes[at].name.clone();
        match s {
            S::Slot(p, slot) => {
                let owner = self.lookup(p, &at_name);
                match self.nodes[owner]
                    .states
                    .iter()
                    .position(|v| v.projection && v.name == *slot)
                {
                    Some(k) => SrcC::State(owner, k),
                    None => SrcC::Slot(owner, slot.clone()),
                }
            }
            S::Disposition(p) => SrcC::Disp(self.lookup(p, &at_name)),
            S::Evidence(p, slot) => SrcC::Evidence(self.lookup(p, &at_name), slot.clone()),
            S::State(e, name) => {
                let ei = self.lookup(e, &at_name);
                let k = self.nodes[ei].states.iter().position(|st| &st.name == name);
                SrcC::State(
                    ei,
                    k.unwrap_or_else(|| panic!("{at_name}: {e} has no state {name}")),
                )
            }
            S::IterNumber(e) => SrcC::IterNumber(self.lookup(e, &at_name)),
            S::IterMax(e) => SrcC::IterMax(self.lookup(e, &at_name)),
            S::Invocation(_) | S::Capture => SrcC::External,
            S::Item => SrcC::Item,
        }
    }

    fn atom(&mut self, a: &Atom, at: &str) -> AtomC {
        match a {
            Atom::Outcome(p, o) => AtomC::Outcome(self.lookup(p, at), o.clone()),
            Atom::OutcomeAny(p, labels) => AtomC::OutcomeAny(self.lookup(p, at), labels.clone()),
            Atom::Disp(p, d, det) => AtomC::Disp(self.lookup(p, at), *d, det.clone()),
            Atom::Resolved(p) => AtomC::Resolved(self.lookup(p, at)),
            Atom::Exhausted(l) => AtomC::Exhausted(self.lookup(&format!("exhausted:{l}"), at)),
        }
    }

    /// The requirement producers of an alternative (§5.3).
    fn alt(&self, x: usize, atoms: Vec<AtomC>, kind: AltKind) -> AltC {
        let mut reqs: Vec<usize> = atoms.iter().map(AtomC::producer).collect();
        for inp in &self.nodes[x].inputs {
            // Conditional sources are dynamic requirements: their complete
            // selected subset is decided by the classifier fact at admission.
            // Only the classifier belongs to the unconditional frontier.
            if let Some(guard) = &inp.selected_by {
                reqs.push(guard.producer());
                continue;
            }
            if inp.optional || inp.back_edge {
                continue;
            }
            if let Some(p) = inp.src.producer() {
                if p != x {
                    reqs.push(p);
                }
            }
        }
        for st in &self.nodes[x].states {
            let s = match kind {
                AltKind::Visit1 => &st.initial,
                AltKind::Again => &st.previous,
                AltKind::When if st.projection && st.direct => &st.initial,
                AltKind::When => continue,
            };
            if let Some(p) = s.producer() {
                reqs.push(p);
            }
        }
        reqs.sort_unstable();
        reqs.dedup();
        let frontier = self.frontier(&reqs);
        let dp = if kind == AltKind::Again {
            let mut d: Vec<usize> = atoms.iter().map(AtomC::producer).collect();
            if self.cfg.decision_point == crate::config::DecisionPointRule::FullFrontier {
                for st in &self.nodes[x].states {
                    d.extend(st.previous.producer());
                }
            }
            d.sort_unstable();
            d.dedup();
            self.frontier(&d)
        } else {
            vec![]
        };
        AltC {
            atoms,
            reqs,
            frontier,
            dp,
        }
    }

    /// A pending Summon is an eligible admission anchor only when this
    /// consumer requires *solely* its independently-authoritative projected
    /// CAS slot(s). Outcomes, ordinary Waking outputs and other requirements
    /// still wait for terminal settlement. This is generic; no loop is needed.
    #[must_use]
    pub fn pending_projection_requirement(&self, x: usize, alt: &AltC, p: usize) -> bool {
        if alt.atoms.iter().any(|a| a.producer() == p) {
            return false;
        }
        // The consumer's own projected source must be resolved from an
        // authoritative producer result, not a speculative pending Waking.
        if self.nodes[x]
            .states
            .iter()
            .any(|st| st.initial.producer() == Some(p) || st.previous.producer() == Some(p))
        {
            return false;
        }
        let mut required_projection = false;
        for input in self.nodes[x]
            .inputs
            .iter()
            .filter(|inp| !inp.optional && inp.src.producer() == Some(p))
        {
            match &input.src {
                SrcC::State(owner, slot)
                    if *owner == p && self.nodes[*owner].states[*slot].projection =>
                {
                    required_projection = true;
                }
                _ => return false,
            }
        }
        required_projection
    }

    /// Requirements that are not strict skeleton ancestors of another requirement.
    #[must_use]
    pub fn frontier(&self, reqs: &[usize]) -> Vec<usize> {
        reqs.iter()
            .copied()
            .filter(|&r| !reqs.iter().any(|&o| o != r && self.anc[r][o]))
            .collect()
    }

    #[must_use]
    pub fn id(&self, name: &str) -> usize {
        *self
            .idx
            .get(name)
            .unwrap_or_else(|| panic!("no node {name}"))
    }

    #[must_use]
    pub fn loop_of(&self, entry: &str) -> usize {
        let e = self.id(entry);
        self.nodes[e]
            .entry_of
            .unwrap_or_else(|| panic!("{entry} is not a loop entry"))
    }

    #[must_use]
    pub fn names(&self, v: &[usize]) -> Vec<String> {
        v.iter().map(|&i| self.nodes[i].name.clone()).collect()
    }

    /// The entry name of a node's context loop, or `None` for the root.
    #[must_use]
    pub fn ctx_name(&self, node: &str) -> Option<String> {
        self.ctx[self.id(node)].map(|l| self.nodes[self.loops[l].entry].name.clone())
    }

    /// The entry name of a node's scope loop (§5.2), or `None` for the root.
    #[must_use]
    pub fn scope_name(&self, node: &str) -> Option<String> {
        self.scope[self.id(node)].map(|l| self.nodes[self.loops[l].entry].name.clone())
    }

    /// The entry name of a loop, or `root`.
    #[must_use]
    pub fn loop_name(&self, l: Option<usize>) -> String {
        l.map_or("root".into(), |l| {
            self.nodes[self.loops[l].entry].name.clone()
        })
    }

    #[must_use]
    pub fn member_names(&self, entry: &str) -> BTreeSet<String> {
        self.loops[self.loop_of(entry)]
            .members
            .iter()
            .map(|&i| self.nodes[i].name.clone())
            .collect()
    }

    /// Whether loop `a` is `b` or encloses it.
    #[must_use]
    pub fn loop_encloses(&self, a: usize, b: usize) -> bool {
        let mut cur = Some(b);
        while let Some(c) = cur {
            if c == a {
                return true;
            }
            cur = self.loops[c].parent;
        }
        false
    }

    #[must_use]
    pub fn has_refusal(&self, code: &str) -> bool {
        self.refusals.iter().any(|r| r.code == code)
    }
}
