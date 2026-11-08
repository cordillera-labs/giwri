//! Facts and the scheduler step (§3, §4.4, §4.8, §5.3–§5.5).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use crate::cohort::{evaluate, stop_fires, Eval};
use crate::config::{
    AdmissionIdentity, AttachmentRule, CoConjunct, Config, GroupBody, HistoryRule, LeaveDirection,
    MemberFinal, NestedVisitLookup, Recovery,
};
use crate::model::{AltC, AtomC, Kind, Model, SrcC};
use crate::ritual::{Disp, ResultSpec};

pub const UNSET: u8 = 254;
pub const UNMATCHED: u8 = 255;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FKind {
    /// An Activation (Summon, site, template member). Its key is its
    /// `AdmissionDecision` key: (consumer, scope path, anchor fact ids).
    Act,
    Exh,
    Cohort,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FactKey {
    pub kind: FKind,
    pub node: usize,
    pub scope: u32,
    pub anchor: Vec<u32>,
    pub key: u32,
}

/// Structural interning: the same fact identity always gets the same id within
/// one engine, whatever order it was reached in.
#[derive(Clone, Debug, Default)]
pub struct Interner {
    pub facts: Vec<FactKey>,
    map: HashMap<FactKey, u32>,
    pub scopes: Vec<Vec<(usize, u32)>>,
    smap: HashMap<Vec<(usize, u32)>, u32>,
}

impl Interner {
    #[must_use]
    pub fn new() -> Self {
        let mut it = Self::default();
        it.scope(vec![]);
        it
    }
    pub fn scope(&mut self, path: Vec<(usize, u32)>) -> u32 {
        if let Some(&s) = self.smap.get(&path) {
            return s;
        }
        let id = u32::try_from(self.scopes.len()).unwrap();
        self.scopes.push(path.clone());
        self.smap.insert(path, id);
        id
    }
    #[must_use]
    pub fn path(&self, s: u32) -> &[(usize, u32)] {
        &self.scopes[s as usize]
    }
    pub fn fact(&mut self, k: FactKey) -> u32 {
        if let Some(&f) = self.map.get(&k) {
            return f;
        }
        let id = u32::try_from(self.facts.len()).unwrap();
        self.facts.push(k.clone());
        self.map.insert(k, id);
        id
    }
    #[must_use]
    pub fn lookup(&self, k: &FactKey) -> Option<u32> {
        self.map.get(k).copied()
    }
    #[must_use]
    pub fn key(&self, f: u32) -> &FactKey {
        &self.facts[f as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FS {
    /// Admitted; the oracle result is fixed at admission (or `UNSET` until the
    /// explorer branches on it).
    Pending(u8),
    Settled(u8),
    Cancelled {
        running: bool,
        res: u8,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Val {
    Fact(u32),
    Absent,
    Iter(u32),
    Item(u32),
    External,
}

/// The `AdmissionDecision` body (matched alternative) plus the pinned
/// `ResolvedInputSet` and selected state.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Act {
    pub alt: u8,
    pub again: bool,
    pub inputs: Vec<Val>,
    pub states: Vec<Val>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct St {
    pub facts: BTreeMap<u32, FS>,
    pub acts: BTreeMap<u32, Act>,
    pub bodies: BTreeMap<u32, Vec<u32>>,
    pub viol: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ev {
    Settle(u32),
    Cancel(u32, bool),
    Late(u32),
    /// A coordinator crash and resume that settles a pending fail-fast member
    /// `cancelled` without a `GroupStop` (`Recovery::Unconditional`, N2).
    Recover(u32),
}

/// A §5.4 resolution result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum R {
    Found(u32),
    Missing,
    Ambiguous,
}

/// A resolved source value at admission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum V {
    Present(Val),
    Pending,
    Absent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Adm {
    When,
    Visit1,
    Again,
}

pub struct Engine<'m> {
    pub m: &'m Model,
    pub cfg: Config,
    /// The invocation budget per loop.
    pub budgets: Vec<u32>,
    pub it: Interner,
    table: Vec<Vec<ResultSpec>>,
    unmatched: Vec<ResultSpec>,
    cancelled: ResultSpec,
    plain: ResultSpec,
    /// Violations found while evaluating one admission; committed only when
    /// the evaluation got past its atoms (so a non-holding alternative never
    /// reports).
    scratch: Vec<String>,
    /// Memoized attachments, by (fact, inherited).
    att_memo: RefCell<AttMemo>,
}

/// A visit path: (loop, ordinal) from the root down.
pub type Path = Vec<(usize, u32)>;

type AttMemo = HashMap<(u32, bool), Rc<Vec<Path>>>;

/// Keep only the paths that are not a prefix of another (an antichain).
fn maximal(mut v: Vec<Path>) -> Vec<Path> {
    v.sort();
    v.dedup();
    let all = v.clone();
    v.retain(|p| !all.iter().any(|q| q.len() > p.len() && q.starts_with(p)));
    v
}

fn spec(disp: Disp, outcome: Option<&str>, detail: Option<&str>, slots: &[&str]) -> ResultSpec {
    ResultSpec {
        disp,
        outcome: outcome.map(Into::into),
        detail: detail.map(Into::into),
        slots: slots.iter().map(|s| (*s).to_string()).collect(),
        evidence: vec![],
    }
}

fn cartesian(lists: &[Vec<u32>]) -> Vec<Vec<u32>> {
    let mut out: Vec<Vec<u32>> = vec![vec![]];
    for l in lists {
        let mut next = vec![];
        for o in &out {
            for &x in l {
                let mut c = o.clone();
                c.push(x);
                next.push(c);
            }
        }
        out = next;
    }
    out
}

impl<'m> Engine<'m> {
    #[must_use]
    pub fn new(m: &'m Model, budgets: &[(&str, u32)]) -> Self {
        let mut b: Vec<u32> = m
            .loops
            .iter()
            .map(|l| m.nodes[l.entry].max_visits.unwrap_or(1))
            .collect();
        for (name, v) in budgets {
            b[m.loop_of(name)] = *v;
        }
        let table = m
            .nodes
            .iter()
            .map(|n| match n.kind {
                Kind::Summon => n.alphabet.clone(),
                Kind::Group | Kind::Gather => {
                    let slots: &[&str] = if n.kind == Kind::Gather {
                        &["population"]
                    } else {
                        &[]
                    };
                    let c = n.cohort.as_ref().unwrap();
                    if c.outcomes.is_empty() {
                        vec![spec(Disp::Resolved, None, None, slots)]
                    } else {
                        c.outcomes
                            .iter()
                            .map(|(o, _)| spec(Disp::Resolved, Some(o), None, slots))
                            .collect()
                    }
                }
                Kind::Site | Kind::Exhaustion => vec![spec(Disp::Resolved, None, None, &[])],
            })
            .collect();
        let unmatched = m
            .nodes
            .iter()
            .map(|n| {
                let d = if n.kind == Kind::Gather {
                    "gather_outcome_unmatched"
                } else {
                    "group_outcome_unmatched"
                };
                spec(Disp::ContractFailed, None, Some(d), &[])
            })
            .collect();
        Self {
            m,
            cfg: m.cfg,
            budgets: b,
            it: Interner::new(),
            table,
            unmatched,
            cancelled: spec(Disp::Cancelled, None, Some("group_stop"), &[]),
            plain: spec(Disp::Resolved, None, None, &[]),
            scratch: vec![],
            att_memo: RefCell::new(HashMap::new()),
        }
    }

    // ── facts and scopes ────────────────────────────────────────────────

    /// The result spec of a settled fact (`None` while pending).
    #[must_use]
    pub fn spec(&self, f: u32, fs: &FS) -> Option<&ResultSpec> {
        let node = self.it.key(f).node;
        match fs {
            FS::Pending(_) => None,
            FS::Cancelled { .. } => Some(&self.cancelled),
            FS::Settled(r) => Some(if *r == UNMATCHED {
                &self.unmatched[node]
            } else if self.m.nodes[node].kind == Kind::Site {
                &self.plain
            } else {
                &self.table[node][*r as usize]
            }),
        }
    }

    fn scope_of(&self, f: u32) -> u32 {
        self.it.key(f).scope
    }

    fn path_of(&self, f: u32) -> &[(usize, u32)] {
        self.it.path(self.scope_of(f))
    }

    fn sub(&mut self, s: u32, len: usize) -> u32 {
        let p = self.it.path(s)[..len].to_vec();
        self.it.scope(p)
    }

    /// The visit of `ctx` on scope `s` (root for `None`), if `ctx` encloses `s`.
    pub fn prefix_for(&mut self, ctx: Option<usize>, s: u32) -> Option<u32> {
        match ctx {
            None => Some(0),
            Some(l) => {
                let pos = self.it.path(s).iter().position(|(ll, _)| *ll == l)?;
                Some(self.sub(s, pos + 1))
            }
        }
    }

    /// §5.4 rule 3's `V`: the deepest visit on `s` whose loop strictly encloses `lp`.
    pub fn deepest_enclosing(&mut self, s: u32, lp: usize) -> u32 {
        let p = self.it.path(s).to_vec();
        for i in (0..p.len()).rev() {
            let l = p[i].0;
            if l != lp && self.m.loop_encloses(l, lp) {
                return self.sub(s, i + 1);
            }
        }
        0
    }

    fn starts(&self, s: u32, pre: u32) -> bool {
        self.it.path(s).starts_with(self.it.path(pre))
    }

    fn is_node_fact(&self, f: u32, node: usize) -> bool {
        let k = self.it.key(f);
        k.node == node && k.kind != FKind::Stop
    }

    #[must_use]
    pub fn facts_at(&self, st: &St, node: usize, scope: u32) -> Vec<u32> {
        st.facts
            .keys()
            .copied()
            .filter(|&f| self.is_node_fact(f, node) && self.scope_of(f) == scope)
            .collect()
    }

    #[must_use]
    pub fn facts_under(&self, st: &St, node: usize, pre: u32) -> Vec<u32> {
        st.facts
            .keys()
            .copied()
            .filter(|&f| self.is_node_fact(f, node) && self.starts(self.scope_of(f), pre))
            .collect()
    }

    fn settled(st: &St, f: u32) -> bool {
        !matches!(st.facts.get(&f), Some(FS::Pending(_)) | None)
    }

    /// The visit scopes in which a node of context `ctx` can be admitted.
    fn visit_scopes(&self, st: &St, ctx: Option<usize>) -> Vec<u32> {
        match ctx {
            None => vec![0],
            Some(l) => {
                let e = self.m.loops[l].entry;
                let mut v: Vec<u32> = st
                    .facts
                    .keys()
                    .filter(|&&f| {
                        let k = self.it.key(f);
                        k.node == e && k.kind == FKind::Act
                    })
                    .map(|&f| self.scope_of(f))
                    .collect();
                v.sort_unstable();
                v.dedup();
                v
            }
        }
    }

    /// §5.2 attachment of a fact: the deepest visit paths among its anchor
    /// facts and its own scope, as an antichain (sibling-loop exits are
    /// incomparable). A loop entry, a template member and a record fact attach
    /// to their own scope. `inherited` uses each anchor's attachment rather
    /// than its scope (finding N1).
    #[must_use]
    pub fn attachment_of(&self, f: u32, inherited: bool) -> Rc<Vec<Path>> {
        if let Some(a) = self.att_memo.borrow().get(&(f, inherited)) {
            return a.clone();
        }
        let k = self.it.key(f);
        let node = &self.m.nodes[k.node];
        let own = self.path_of(f).to_vec();
        let out = if k.kind != FKind::Act || node.entry_of.is_some() || node.template_of.is_some() {
            vec![own]
        } else {
            let mut v = vec![own];
            for &a in &k.anchor.clone() {
                if inherited {
                    v.extend(self.attachment_of(a, true).iter().cloned());
                } else {
                    v.push(self.path_of(a).to_vec());
                }
            }
            maximal(v)
        };
        let out = Rc::new(out);
        self.att_memo
            .borrow_mut()
            .insert((f, inherited), out.clone());
        out
    }

    /// The attachment under the configured rule.
    #[must_use]
    pub fn attachment(&self, f: u32) -> Rc<Vec<Path>> {
        self.attachment_of(f, self.cfg.attachment == AttachmentRule::Inherited)
    }

    #[must_use]
    pub fn render_path(&self, p: &[(usize, u32)]) -> String {
        if p.is_empty() {
            return "root".into();
        }
        p.iter()
            .map(|(l, n)| format!("{}#{n}", self.m.nodes[self.m.loops[*l].entry].name))
            .collect::<Vec<_>>()
            .join("/")
    }

    #[must_use]
    pub fn render_attachment(&self, f: u32) -> String {
        self.attachment(f)
            .iter()
            .map(|p| self.render_path(p))
            .collect::<Vec<_>>()
            .join("+")
    }

    fn ordinal(&self, s: u32) -> u32 {
        self.it.path(s).last().map_or(0, |x| x.1)
    }

    // ── §5.4 history resolution ─────────────────────────────────────────

    /// The anchor history behind `anchors`, never leaving `within`.
    #[must_use]
    pub fn history(&self, anchors: &[u32], within: u32) -> BTreeSet<u32> {
        let mut h = BTreeSet::new();
        let mut stack: Vec<u32> = anchors
            .iter()
            .copied()
            .filter(|&a| self.starts(self.scope_of(a), within))
            .collect();
        while let Some(f) = stack.pop() {
            if h.insert(f) {
                for &a in &self.it.key(f).anchor {
                    if !h.contains(&a) && self.starts(self.scope_of(a), within) {
                        stack.push(a);
                    }
                }
            }
        }
        h
    }

    /// Loops strictly below `top` down to and including `lp`, outermost first.
    fn loop_chain(&self, top: Option<usize>, lp: usize) -> Vec<usize> {
        let mut v = vec![];
        let mut c = Some(lp);
        while let Some(l) = c {
            if Some(l) == top {
                break;
            }
            v.push(l);
            c = self.m.loops[l].parent;
        }
        v.reverse();
        v
    }

    /// If `s` lies inside a visit of `li` directly within `cur`, that visit.
    fn inside(&mut self, s: u32, li: usize, cur: u32) -> Option<u32> {
        let cl = self.it.path(cur).len();
        let fp = self.it.path(s);
        if fp.len() > cl && fp.starts_with(self.it.path(cur)) && fp[cl].0 == li {
            Some(self.sub(s, cl + 1))
        } else {
            None
        }
    }

    fn exit_visits(&mut self, li: usize, cur: u32, h: &BTreeSet<u32>, anchors: &[u32]) -> Vec<u32> {
        let mut out = BTreeSet::new();
        for &f in h {
            let Some(vis) = self.inside(self.scope_of(f), li, cur) else {
                continue;
            };
            let exits = match self.cfg.leave {
                LeaveDirection::ForwardExit => {
                    anchors.contains(&f)
                        || h.iter().any(|&g| {
                            let gs = self.scope_of(g);
                            self.starts(gs, cur)
                                && self.inside(gs, li, cur).is_none()
                                && self.it.key(g).anchor.contains(&f)
                        })
                }
                LeaveDirection::WalkExit => {
                    let anc = self.it.key(f).anchor.clone();
                    anc.is_empty()
                        || anc
                            .iter()
                            .any(|&a| self.inside(self.scope_of(a), li, cur).is_none())
                }
            };
            if exits {
                out.insert(vis);
            }
        }
        out.into_iter().collect()
    }

    fn pick(&mut self, v: Vec<u32>, what: impl Fn() -> String) -> R {
        match v.len() {
            0 => R::Missing,
            1 => R::Found(v[0]),
            _ => {
                self.scratch.push(format!(
                    "ambiguous: {} resolves to {} facts",
                    what(),
                    v.len()
                ));
                R::Ambiguous
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn descend(
        &mut self,
        st: &St,
        p: usize,
        v: u32,
        chain: &[usize],
        anchors: &[u32],
        side: bool,
    ) -> R {
        let h = self.history(anchors, v);
        let mut cur = v;
        for &li in chain {
            let exits = self.exit_visits(li, cur, &h, anchors);
            match exits.len() {
                0 => return R::Missing,
                1 => cur = exits[0],
                _ => {
                    let ev: Vec<String> = exits.iter().map(|e| self.render_scope(*e)).collect();
                    self.scratch.push(format!(
                        "rule3-nonunique: history leaves {} more than once within {}: {ev:?}",
                        self.m.nodes[self.m.loops[li].entry].name,
                        self.render_scope(cur)
                    ));
                    return R::Ambiguous;
                }
            }
        }
        let name = self.m.nodes[p].name.clone();
        if side {
            // A side branch lives in its context's visit on `cur` and is
            // attached to `cur` (§5.4 rule 3, revision 4).
            let pre = self.prefix_for(self.m.ctx[p], cur).unwrap_or(0);
            let want = self.it.path(cur).to_vec();
            let fs: Vec<u32> = self
                .facts_at(st, p, pre)
                .into_iter()
                .filter(|&f| self.attachment(f).contains(&want))
                .collect();
            return self.pick(fs, || name.clone());
        }
        let fs = self.facts_at(st, p, cur);
        self.pick(fs, || name.clone())
    }

    fn rule3(&mut self, st: &St, p: usize, s: u32, anchors: &[u32], side: bool) -> R {
        let lp = if side {
            self.m.side_loop[p].expect("a side branch exits a loop")
        } else {
            self.m.ctx[p].expect("rule 3 needs a loop context")
        };
        let v = self.deepest_enclosing(s, lp);
        let top = self.it.path(v).last().map(|x| x.0);
        let chain = self.loop_chain(top, lp);
        if anchors.len() > 1 {
            // Rule 5: every anchor's history that reaches P must agree.
            let mut found = BTreeSet::new();
            for &a in anchors {
                match self.descend(st, p, v, &chain, &[a], side) {
                    R::Found(f) => {
                        found.insert(f);
                    }
                    R::Ambiguous => return R::Ambiguous,
                    R::Missing => {}
                }
            }
            match found.len() {
                0 => R::Missing,
                1 => R::Found(*found.iter().next().unwrap()),
                _ => {
                    let fs: Vec<String> = found.iter().map(|f| self.describe(*f)).collect();
                    self.scratch.push(format!(
                        "join-disagreement: {} resolves to {fs:?}",
                        self.m.nodes[p].name
                    ));
                    R::Ambiguous
                }
            }
        } else {
            self.descend(st, p, v, &chain, anchors, side)
        }
    }

    fn latest_in_history(&mut self, st: &St, p: usize, anchors: &[u32]) -> R {
        let h = self.history(anchors, 0);
        let best = h
            .iter()
            .copied()
            .filter(|&f| self.is_node_fact(f, p) && st.facts.contains_key(&f))
            .max_by(|a, b| self.path_of(*a).cmp(self.path_of(*b)));
        best.map_or(R::Missing, R::Found)
    }

    /// `P`'s fact in a given visit, when `P` may be nested deeper in it.
    pub fn lookup_in_visit(&mut self, st: &St, p: usize, visit: u32, anchors: &[u32]) -> R {
        let lv = self.it.path(visit).last().map(|x| x.0);
        let name = self.m.nodes[p].name.clone();
        if self.m.ctx[p] == lv {
            let v = self.facts_at(st, p, visit);
            return self.pick(v, || name.clone());
        }
        match self.cfg.nested_lookup {
            NestedVisitLookup::Literal => {
                let v = self.facts_under(st, p, visit);
                if v.len() > 1 {
                    self.scratch.push(format!(
                        "nested-visit-lookup: {name} has {} facts inside {}",
                        v.len(),
                        self.render_scope(visit)
                    ));
                    return R::Ambiguous;
                }
                self.pick(v, || name.clone())
            }
            NestedVisitLookup::ViaExitHistory => {
                let chain = self.loop_chain(lv, self.m.ctx[p].unwrap());
                self.descend(st, p, visit, &chain, anchors, false)
            }
        }
    }

    /// §5.4 rules 1–3 (and 5) for a requirement on producer `p` of a consumer
    /// admitted in scope `s` with `anchors`.
    pub fn resolve(&mut self, st: &St, p: usize, s: u32, anchors: &[u32], back_edge: bool) -> R {
        if back_edge {
            if self.cfg.history == HistoryRule::Rev2Unscoped {
                return self.latest_in_history(st, p, anchors);
            }
            let path = self.it.path(s).to_vec();
            let (l, n) = *path.last().unwrap();
            if n <= 1 {
                return R::Missing;
            }
            let mut prev = path[..path.len() - 1].to_vec();
            prev.push((l, n - 1));
            let prev = self.it.scope(prev);
            return self.lookup_in_visit(st, p, prev, anchors);
        }
        if self.cfg.side_branches_rule3
            && self.m.side[p]
            && self.cfg.history == HistoryRule::Rev3Scoped
        {
            return self.rule3(st, p, s, anchors, true);
        }
        if let Some(pre) = self.prefix_for(self.m.ctx[p], s) {
            let v = self.facts_at(st, p, pre);
            let name = self.m.nodes[p].name.clone();
            return self.pick(v, || name.clone());
        }
        if self.cfg.history == HistoryRule::Rev2Unscoped {
            return self.latest_in_history(st, p, anchors);
        }
        self.rule3(st, p, s, anchors, false)
    }

    /// Resolve a source for consumer `x` admitted in `s` (§4.1, §5.4 rule 6).
    #[allow(clippy::too_many_arguments)]
    pub fn resolve_src(
        &mut self,
        st: &St,
        x: usize,
        src: &SrcC,
        back_edge: bool,
        s: u32,
        anchors: &[u32],
        states: &[Val],
        key: u32,
    ) -> V {
        match src {
            SrcC::External => V::Present(Val::External),
            SrcC::Item => V::Present(Val::Item(key)),
            SrcC::Slot(p, slot) | SrcC::Evidence(p, slot) => {
                match self.resolve(st, *p, s, anchors, back_edge) {
                    R::Found(f) => match st.facts.get(&f) {
                        Some(FS::Pending(_)) | None => V::Pending,
                        Some(fs) => {
                            let sp = self.spec(f, fs).unwrap();
                            let has = if matches!(src, SrcC::Slot(..)) {
                                sp.slots.contains(slot)
                            } else {
                                sp.evidence.contains(slot)
                            };
                            if has {
                                V::Present(Val::Fact(f))
                            } else {
                                V::Absent
                            }
                        }
                    },
                    R::Missing | R::Ambiguous => V::Absent,
                }
            }
            SrcC::Disp(p) => match self.resolve(st, *p, s, anchors, back_edge) {
                R::Found(f) if Self::settled(st, f) => V::Present(Val::Fact(f)),
                R::Found(_) => V::Pending,
                _ => V::Absent,
            },
            SrcC::State(e, k) => {
                if *e == x {
                    return V::Present(states[*k].clone());
                }
                match self.resolve(st, *e, s, anchors, false) {
                    R::Found(f) => match st.acts.get(&f).map(|a| a.states[*k].clone()) {
                        Some(Val::Absent) | None => V::Absent,
                        Some(v) => V::Present(v),
                    },
                    _ => V::Absent,
                }
            }
            SrcC::IterNumber(e) => {
                if *e == x {
                    return V::Present(Val::Iter(self.ordinal(s)));
                }
                match self.resolve(st, *e, s, anchors, false) {
                    R::Found(f) => V::Present(Val::Iter(self.ordinal(self.scope_of(f)))),
                    _ => V::Absent,
                }
            }
            SrcC::IterMax(e) => {
                V::Present(Val::Iter(self.budgets[self.m.nodes[*e].entry_of.unwrap()]))
            }
        }
    }

    fn atom_holds(a: &AtomC, sp: &ResultSpec) -> bool {
        match a {
            AtomC::Outcome(_, o) => sp.disp == Disp::Resolved && sp.outcome.as_deref() == Some(o),
            AtomC::Disp(_, d, det) => {
                sp.disp == *d && det.as_ref().is_none_or(|x| sp.detail.as_ref() == Some(x))
            }
            AtomC::Resolved(_) => sp.disp == Disp::Resolved,
            AtomC::Exhausted(_) => true,
        }
    }

    /// Candidate frontier facts of node `p` for evaluation scope `s`.
    fn candidates(&mut self, st: &St, p: usize, s: u32) -> Vec<u32> {
        let v = if let Some(pre) = self.prefix_for(self.m.ctx[p], s) {
            self.facts_at(st, p, pre)
        } else {
            let v = self.deepest_enclosing(s, self.m.ctx[p].unwrap());
            self.facts_under(st, p, v)
        };
        v.into_iter().filter(|&f| Self::settled(st, f)).collect()
    }

    fn atoms_hold(
        &mut self,
        st: &St,
        alt: &AltC,
        combo: &[u32],
        s: u32,
        anchors: &[u32],
        frontier: &[usize],
    ) -> bool {
        for a in &alt.atoms {
            let p = a.producer();
            let f = if let Some(i) = frontier.iter().position(|&q| q == p) {
                combo[i]
            } else {
                match self.resolve(st, p, s, anchors, false) {
                    R::Found(f) => f,
                    _ => return false,
                }
            };
            let Some(fs) = st.facts.get(&f) else {
                return false;
            };
            let Some(sp) = self.spec(f, fs) else {
                return false;
            };
            if !Self::atom_holds(a, sp) {
                return false;
            }
        }
        true
    }

    /// Whether a fact is an Activation of a fail-fast group member.
    fn fail_fast_member(&self, f: u32) -> bool {
        let k = self.it.key(f);
        k.kind == FKind::Act
            && self.m.nodes[k.node].group_of.is_some_and(|g| {
                self.m.nodes[g]
                    .cohort
                    .as_ref()
                    .is_some_and(|c| c.fail_fast.is_some())
            })
    }

    /// Some `again` alternative of `l`'s entry held at the decision point of
    /// visit `s`, and `s` is not final (§4.4, revision 4).
    fn continuation_follows(&mut self, st: &St, l: usize, s: u32) -> bool {
        if self.ordinal(s) >= self.budgets[l] {
            return false;
        }
        let e = self.m.loops[l].entry;
        for alt in self.m.again_alts[e].clone() {
            let cands: Vec<Vec<u32>> = alt.dp.iter().map(|&p| self.candidates(st, p, s)).collect();
            if cands.iter().any(Vec::is_empty) {
                continue;
            }
            for combo in cartesian(&cands) {
                let mut anchors = combo.clone();
                anchors.sort_unstable();
                anchors.dedup();
                let saved = std::mem::take(&mut self.scratch);
                let ok = self.atoms_hold(st, &alt, &combo, s, &anchors, &alt.dp);
                self.scratch = saved;
                if ok {
                    return true;
                }
            }
        }
        false
    }

    /// Exploration's witness for §5.4 rule 5's single-attachment rule: two
    /// anchor facts whose (inherited) attachments pass through different visits
    /// of one loop that does not enclose the consumer.
    fn cross_attachment(&mut self, x: usize, anchors: &[u32]) {
        let ctx = self.m.ctx[x];
        for (i, &a) in anchors.iter().enumerate() {
            for &b in &anchors[i + 1..] {
                let pa = self.attachment_of(a, true);
                let pb = self.attachment_of(b, true);
                for p in pa.iter() {
                    for q in pb.iter() {
                        let Some(k) = (0..p.len().min(q.len())).find(|&k| p[k] != q[k]) else {
                            continue;
                        };
                        let l = p[k].0;
                        let encloses = ctx.is_some_and(|c| self.m.loop_encloses(l, c));
                        if q[k].0 == l && !encloses {
                            self.scratch.push(format!(
                                "cross-attachment-join: {} joins {} and {}",
                                self.m.nodes[x].name,
                                self.render_path(&p[..=k]),
                                self.render_path(&q[..=k])
                            ));
                        }
                    }
                }
            }
        }
    }

    // ── admission (§4.4, §5.3) ──────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn evaluate(
        &mut self,
        st: &St,
        x: usize,
        adm: Adm,
        alt: &AltC,
        combo: &[u32],
        s_eval: u32,
        s_new: u32,
    ) -> Option<Act> {
        let mut anchors = combo.to_vec();
        anchors.sort_unstable();
        anchors.dedup();
        if !self.atoms_hold(st, alt, combo, s_eval, &anchors, &alt.frontier) {
            self.scratch.clear();
            return None;
        }
        // Violations found from here on are real: the alternative holds.
        self.scratch.clear();
        if self.m.co_skip[x] {
            let l = self.m.ctx[x].unwrap();
            match self.cfg.co_conjunct {
                CoConjunct::NotExhausted => {
                    let exh = self.m.loops[l].exh;
                    if !self.facts_at(st, exh, s_new).is_empty() {
                        return None;
                    }
                }
                CoConjunct::ContinuationFollows => {
                    if !self.continuation_follows(st, l, s_new) {
                        return None;
                    }
                }
            }
        }
        self.cross_attachment(x, &anchors);
        let node = &self.m.nodes[x];
        let mut states = vec![];
        for stc in &node.states.clone() {
            let v = match adm {
                Adm::Visit1 | Adm::When => {
                    self.resolve_src(st, x, &stc.initial, false, s_new, &anchors, &[], 0)
                }
                Adm::Again => match &stc.previous {
                    SrcC::Slot(p, slot) => match self.lookup_in_visit(st, *p, s_eval, &anchors) {
                        R::Found(f) => match st.facts.get(&f) {
                            Some(fs @ FS::Settled(_))
                                if self.spec(f, fs).unwrap().slots.contains(slot) =>
                            {
                                V::Present(Val::Fact(f))
                            }
                            Some(FS::Pending(_)) => V::Pending,
                            _ => V::Absent,
                        },
                        _ => V::Absent,
                    },
                    other => self.resolve_src(st, x, other, false, s_new, &anchors, &[], 0),
                },
            };
            match v {
                V::Present(v) => states.push(v),
                _ => return None,
            }
        }
        let mut inputs = vec![];
        for (i, inp) in self.m.nodes[x].inputs.clone().iter().enumerate() {
            let anchored = match &inp.src {
                SrcC::Slot(p, slot) | SrcC::Evidence(p, slot)
                    if self.cfg.frontier_inputs_use_anchor && !inp.back_edge =>
                {
                    alt.frontier.iter().position(|q| q == p).map(|k| {
                        let f = combo[k];
                        let sp = self.spec(f, &st.facts[&f]).unwrap();
                        let has = if matches!(inp.src, SrcC::Slot(..)) {
                            sp.slots.contains(slot)
                        } else {
                            sp.evidence.contains(slot)
                        };
                        if has {
                            V::Present(Val::Fact(f))
                        } else {
                            V::Absent
                        }
                    })
                }
                SrcC::Disp(p) if self.cfg.frontier_inputs_use_anchor && !inp.back_edge => alt
                    .frontier
                    .iter()
                    .position(|q| q == p)
                    .map(|k| V::Present(Val::Fact(combo[k]))),
                _ => None,
            };
            let v = match anchored {
                Some(v) => v,
                None => {
                    self.resolve_src(st, x, &inp.src, inp.back_edge, s_new, &anchors, &states, 0)
                }
            };
            match (v, inp.optional) {
                (V::Present(v), _) => inputs.push(v),
                (V::Pending, true) => {
                    self.scratch.push(format!(
                        "undecided: {} input {i} is pending at the anchor",
                        self.m.nodes[x].name
                    ));
                    inputs.push(Val::Absent);
                }
                (V::Absent, true) => inputs.push(Val::Absent),
                (_, false) => return None,
            }
        }
        Some(Act {
            alt: 0,
            again: adm == Adm::Again,
            inputs,
            states,
        })
    }

    fn try_admit(
        &mut self,
        st: &mut St,
        x: usize,
        adm: Adm,
        ai: usize,
        s_eval: u32,
        s_new: u32,
    ) -> bool {
        let alt = if adm == Adm::Again {
            self.m.again_alts[x][ai].clone()
        } else {
            self.m.alts[x][ai].clone()
        };
        let cands: Vec<Vec<u32>> = alt
            .frontier
            .iter()
            .map(|&p| self.candidates(st, p, s_eval))
            .collect();
        if cands.iter().any(Vec::is_empty) {
            return false;
        }
        let mut changed = false;
        for combo in cartesian(&cands) {
            let mut anchors = combo.clone();
            anchors.sort_unstable();
            anchors.dedup();
            let key = FactKey {
                kind: FKind::Act,
                node: x,
                scope: s_new,
                anchor: anchors.clone(),
                key: 0,
            };
            if let Some(id) = self.it.lookup(&key) {
                if let Some(a) = st.acts.get(&id) {
                    if (a.alt as usize != ai || a.again != (adm == Adm::Again))
                        && self.evaluate_ok(st, x, adm, &alt, &combo, s_eval, s_new)
                    {
                        st.viol.insert(format!(
                            "divergent-decision: {} under one anchor by two alternatives",
                            self.describe(id)
                        ));
                    }
                    continue;
                }
            }
            self.scratch.clear();
            let Some(mut act) = self.evaluate(st, x, adm, &alt, &combo, s_eval, s_new) else {
                // A holding alternative that cannot resolve its requirements
                // (an ambiguous or disagreeing join) is never admitted; record why.
                for v in self.scratch.drain(..) {
                    st.viol
                        .insert(format!("{v} (blocks {})", self.m.nodes[x].name));
                }
                continue;
            };
            act.alt = u8::try_from(ai).unwrap();
            let id = self.it.fact(key);
            let by_attachment = self.cfg.admission_identity == AdmissionIdentity::Attachment;
            let mine = self.attachment(id);
            let others: Vec<u32> = self
                .facts_at(st, x, s_new)
                .into_iter()
                .filter(|&f| {
                    f != id
                        && self.it.key(f).kind == FKind::Act
                        && (!by_attachment || self.attachment(f) == mine)
                })
                .collect();
            if !others.is_empty() {
                if self.m.nodes[x].entry_of.is_some() {
                    st.viol.insert(format!(
                        "loopvisit-conflict: {} minted again under a different anchor",
                        self.describe(others[0])
                    ));
                    continue;
                }
                st.viol.insert(format!(
                    "multi-admission: {} admitted {} times in scope {} (attachment {})",
                    self.m.nodes[x].name,
                    others.len() + 1,
                    self.render_scope(s_new),
                    self.render_attachment(id)
                ));
            }
            for v in self.scratch.drain(..) {
                st.viol.insert(v);
            }
            let forced = if self.m.nodes[x].reuse_exact {
                st.acts.iter().find_map(|(g, a)| {
                    let same = self.it.key(*g).node == x
                        && a.inputs == act.inputs
                        && a.states == act.states;
                    match (same, st.facts.get(g)) {
                        (true, Some(FS::Settled(r))) => Some(*r),
                        _ => None,
                    }
                })
            } else {
                None
            };
            st.facts.insert(id, FS::Pending(forced.unwrap_or(UNSET)));
            st.acts.insert(id, act);
            changed = true;
        }
        changed
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_ok(
        &mut self,
        st: &St,
        x: usize,
        adm: Adm,
        alt: &AltC,
        combo: &[u32],
        s_eval: u32,
        s_new: u32,
    ) -> bool {
        let saved = std::mem::take(&mut self.scratch);
        let ok = self
            .evaluate(st, x, adm, alt, combo, s_eval, s_new)
            .is_some();
        self.scratch = saved;
        ok
    }

    fn admissions(&mut self, st: &mut St) -> bool {
        let mut changed = false;
        for x in 0..self.m.nodes.len() {
            let n = &self.m.nodes[x];
            if !matches!(n.kind, Kind::Summon | Kind::Site) || n.template_of.is_some() {
                continue;
            }
            if let Some(l) = n.entry_of {
                let parent = self.m.loops[l].parent;
                for p in self.visit_scopes(st, parent) {
                    let mut pp = self.it.path(p).to_vec();
                    pp.push((l, 1));
                    let s1 = self.it.scope(pp);
                    // No skip once the visit exists: a second decision for it
                    // under another anchor is a `LoopVisitKey` conflict, and
                    // `try_admit` records it.
                    for ai in 0..self.m.alts[x].len() {
                        changed |= self.try_admit(st, x, Adm::Visit1, ai, s1, s1);
                    }
                }
                for s in self.visit_scopes(st, Some(l)) {
                    if !self.starts(s, 0) {
                        continue;
                    }
                    let n_ord = self.ordinal(s);
                    if n_ord >= self.budgets[l] {
                        continue;
                    }
                    let mut np = self.it.path(s).to_vec();
                    np.last_mut().unwrap().1 = n_ord + 1;
                    let s_new = self.it.scope(np);
                    for ai in 0..self.m.again_alts[x].len() {
                        changed |= self.try_admit(st, x, Adm::Again, ai, s, s_new);
                    }
                }
            } else {
                for s in self.visit_scopes(st, self.m.ctx[x]) {
                    for ai in 0..self.m.alts[x].len() {
                        changed |= self.try_admit(st, x, Adm::When, ai, s, s);
                    }
                }
            }
        }
        changed
    }

    fn templates(&mut self, st: &mut St) -> bool {
        let mut changed = false;
        let sites: Vec<(u32, u8)> = st
            .facts
            .iter()
            .filter_map(|(f, fs)| match fs {
                FS::Settled(r) if self.m.nodes[self.it.key(*f).node].kind == Kind::Site => {
                    Some((*f, *r))
                }
                _ => None,
            })
            .collect();
        for (sf, pop) in sites {
            let site = self.it.key(sf).node;
            let t = self.m.nodes[site].site.as_ref().unwrap().template;
            let scope = self.scope_of(sf);
            for i in 0..u32::from(pop) {
                let key = FactKey {
                    kind: FKind::Act,
                    node: t,
                    scope,
                    anchor: vec![sf],
                    key: i,
                };
                let id = self.it.fact(key);
                if st.facts.contains_key(&id) {
                    continue;
                }
                let mut inputs = vec![];
                for inp in self.m.nodes[t].inputs.clone() {
                    match self.resolve_src(st, t, &inp.src, false, scope, &[sf], &[], i) {
                        V::Present(v) => inputs.push(v),
                        _ => inputs.push(Val::Absent),
                    }
                }
                self.scratch.clear();
                st.facts.insert(id, FS::Pending(UNSET));
                st.acts.insert(
                    id,
                    Act {
                        alt: 0,
                        again: false,
                        inputs,
                        states: vec![],
                    },
                );
                changed = true;
            }
        }
        changed
    }

    // ── cohorts (§4.7–§4.9) ─────────────────────────────────────────────

    /// Every occurrence of cohort node `g`: (scope, anchor, member facts, n).
    pub fn occurrences(&mut self, st: &St, g: usize) -> Vec<(u32, Vec<u32>, Vec<u32>, u64)> {
        let coh = self.m.nodes[g].cohort.clone().unwrap();
        let mut out = vec![];
        if let Some(site) = coh.site {
            let t = self.m.nodes[site].site.as_ref().unwrap().template;
            for (&sf, fs) in &st.facts {
                let k = self.it.key(sf);
                if k.node != site {
                    continue;
                }
                let FS::Settled(pop) = fs else { continue };
                let members: Vec<u32> = st
                    .facts
                    .keys()
                    .copied()
                    .filter(|&f| {
                        let kk = self.it.key(f);
                        kk.node == t && kk.anchor == [sf]
                    })
                    .collect();
                if members.len() == *pop as usize {
                    out.push((k.scope, vec![sf], members, u64::from(*pop)));
                }
            }
        } else {
            let ctx = self.m.ctx[coh.members[0]];
            for s in self.visit_scopes(st, ctx) {
                let per: Vec<Vec<u32>> = coh
                    .members
                    .iter()
                    .map(|&mm| self.facts_at(st, mm, s))
                    .collect();
                if per.iter().any(Vec::is_empty) {
                    continue;
                }
                let members: Vec<u32> = per.iter().map(|v| v[0]).collect();
                let anc = self.it.key(members[0]).anchor.clone();
                out.push((s, anc, members, coh.members.len() as u64));
            }
        }
        out
    }

    fn member_result(&self, st: &St, f: u32) -> Option<String> {
        let fs = st.facts.get(&f)?;
        self.spec(f, fs).map(ResultSpec::member_result)
    }

    fn cohorts(&mut self, st: &mut St) -> bool {
        let mut changed = false;
        for g in 0..self.m.nodes.len() {
            if !matches!(self.m.nodes[g].kind, Kind::Group | Kind::Gather) {
                continue;
            }
            let coh = self.m.nodes[g].cohort.clone().unwrap();
            for (s, anc, members, n) in self.occurrences(st, g) {
                if coh.site.is_none() {
                    let anchors: BTreeSet<Vec<u32>> = members
                        .iter()
                        .map(|&f| self.it.key(f).anchor.clone())
                        .collect();
                    if anchors.len() > 1 {
                        st.viol.insert(format!(
                            "group-members-not-co-admitted: {}",
                            self.m.nodes[g].name
                        ));
                    }
                }
                let ck = FactKey {
                    kind: FKind::Cohort,
                    node: g,
                    scope: s,
                    anchor: anc.clone(),
                    key: 0,
                };
                let cid = self.it.fact(ck);
                if st.facts.contains_key(&cid) {
                    continue;
                }
                let sk = FactKey {
                    kind: FKind::Stop,
                    node: g,
                    scope: s,
                    anchor: anc.clone(),
                    key: 0,
                };
                let sid = self.it.fact(sk);
                let settled: Vec<String> = members
                    .iter()
                    .filter(|&&f| matches!(st.facts.get(&f), Some(FS::Settled(_))))
                    .filter_map(|&f| self.member_result(st, f))
                    .collect();
                if let Some(ff) = &coh.fail_fast {
                    if !st.facts.contains_key(&sid) && stop_fires(ff, &settled, n) {
                        st.facts.insert(sid, FS::Settled(0));
                        changed = true;
                    }
                }
                let complete = members.iter().all(|f| Self::settled(st, *f));
                if !complete {
                    continue;
                }
                let stopped = st.facts.contains_key(&sid);
                let results: Vec<String> = members
                    .iter()
                    .filter_map(|&f| self.member_result(st, f))
                    .collect();
                let res = if coh.outcomes.is_empty() {
                    0
                } else {
                    match evaluate(&coh.outcomes, &results, stopped) {
                        Eval::Outcome(i) => u8::try_from(i).unwrap(),
                        Eval::Unmatched => UNMATCHED,
                        Eval::Overlap(v) => {
                            st.viol.insert(format!(
                                "cohort-overlap: {} outcomes {v:?}",
                                self.m.nodes[g].name
                            ));
                            u8::try_from(v[0]).unwrap()
                        }
                    }
                };
                st.facts.insert(cid, FS::Settled(res));
                if self.cfg.group_body == GroupBody::WithTriggers {
                    let stop_on = coh
                        .fail_fast
                        .as_ref()
                        .map(|f| f.stop_on.clone())
                        .unwrap_or_default();
                    let body: Vec<u32> = members
                        .iter()
                        .copied()
                        .filter(|&f| {
                            matches!(st.facts.get(&f), Some(FS::Cancelled { .. }))
                                || self
                                    .member_result(st, f)
                                    .is_some_and(|r| stop_on.contains(&r))
                        })
                        .collect();
                    st.bodies.insert(cid, body);
                }
                changed = true;
            }
        }
        changed
    }

    fn stopped_members(&mut self, st: &St) -> BTreeSet<u32> {
        let mut out = BTreeSet::new();
        for g in 0..self.m.nodes.len() {
            if self.m.nodes[g].kind != Kind::Group
                || self.m.nodes[g].cohort.as_ref().unwrap().fail_fast.is_none()
            {
                continue;
            }
            for (s, anc, members, _) in self.occurrences(st, g) {
                let sk = FactKey {
                    kind: FKind::Stop,
                    node: g,
                    scope: s,
                    anchor: anc,
                    key: 0,
                };
                if self
                    .it
                    .lookup(&sk)
                    .is_some_and(|id| st.facts.contains_key(&id))
                {
                    out.extend(members);
                }
            }
        }
        out
    }

    // ── exhaustion (§4.4) ───────────────────────────────────────────────

    fn exhaustions(&mut self, st: &mut St) -> bool {
        let mut changed = false;
        for l in 0..self.m.loops.len() {
            let e = self.m.loops[l].entry;
            let exh = self.m.loops[l].exh;
            for s in self.visit_scopes(st, Some(l)) {
                if self.ordinal(s) != self.budgets[l] {
                    continue;
                }
                for alt in self.m.again_alts[e].clone() {
                    let cands: Vec<Vec<u32>> =
                        alt.dp.iter().map(|&p| self.candidates(st, p, s)).collect();
                    if cands.iter().any(Vec::is_empty) {
                        continue;
                    }
                    for combo in cartesian(&cands) {
                        let mut anchors = combo.clone();
                        anchors.sort_unstable();
                        anchors.dedup();
                        self.scratch.clear();
                        if !self.atoms_hold(st, &alt, &combo, s, &anchors, &alt.dp) {
                            continue;
                        }
                        let key = FactKey {
                            kind: FKind::Exh,
                            node: exh,
                            scope: s,
                            anchor: anchors,
                            key: 0,
                        };
                        let id = self.it.fact(key);
                        if st.facts.contains_key(&id) {
                            continue;
                        }
                        if !self.facts_at(st, exh, s).is_empty() {
                            st.viol
                                .insert(format!("two-exhaustions: {}", self.render_scope(s)));
                        }
                        st.facts.insert(id, FS::Settled(0));
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    // ── the step, the oracle, events ────────────────────────────────────

    /// The scheduler step: record cohort results, stops and exhaustions, and
    /// admit everything admissible, to a fixpoint.
    pub fn step(&mut self, st: &mut St) {
        loop {
            let mut ch = self.cohorts(st);
            ch |= self.exhaustions(st);
            ch |= self.admissions(st);
            ch |= self.templates(st);
            if !ch {
                break;
            }
        }
    }

    fn options(&self, f: u32) -> Vec<FS> {
        let node = self.it.key(f).node;
        match &self.m.nodes[node].site {
            Some(sc) => sc
                .populations
                .iter()
                .map(|&p| FS::Settled(u8::try_from(p).unwrap()))
                .collect(),
            None => (0..self.m.nodes[node].alphabet.len())
                .map(|r| FS::Pending(u8::try_from(r).unwrap()))
                .collect(),
        }
    }

    /// Branch on every admitted Activation whose oracle result is unset.
    pub fn branch(&mut self, st: St) -> Vec<St> {
        let Some(f) = st
            .facts
            .iter()
            .find(|(_, fs)| **fs == FS::Pending(UNSET))
            .map(|(f, _)| *f)
        else {
            return vec![st];
        };
        let mut out = vec![];
        for o in self.options(f) {
            let mut s2 = st.clone();
            s2.facts.insert(f, o);
            self.step(&mut s2);
            out.extend(self.branch(s2));
        }
        out
    }

    /// Deterministic counterpart of `branch` driven by a fixed oracle. Missing
    /// oracle entries are reported and default to the first result.
    pub fn fill(
        &mut self,
        mut st: St,
        oracle: &BTreeMap<u32, FS>,
        missing: &mut Vec<String>,
    ) -> St {
        while let Some(f) = st
            .facts
            .iter()
            .find(|(_, fs)| **fs == FS::Pending(UNSET))
            .map(|(f, _)| *f)
        {
            let o = oracle.get(&f).cloned().unwrap_or_else(|| {
                missing.push(self.describe(f));
                self.options(f)[0].clone()
            });
            st.facts.insert(f, o);
            self.step(&mut st);
        }
        st
    }

    pub fn events(&mut self, st: &St) -> Vec<Ev> {
        let stopped = self.stopped_members(st);
        let mut evs = vec![];
        for (&f, fs) in &st.facts {
            match fs {
                FS::Pending(r) if *r != UNSET => {
                    evs.push(Ev::Settle(f));
                    if self.cfg.recovery == Recovery::Unconditional
                        && !stopped.contains(&f)
                        && self.fail_fast_member(f)
                    {
                        evs.push(Ev::Recover(f));
                    }
                    if stopped.contains(&f) {
                        evs.push(Ev::Cancel(f, false));
                        if self.cfg.member_final == MemberFinal::MergePrecedence {
                            evs.push(Ev::Cancel(f, true));
                        }
                    }
                }
                FS::Cancelled { running: true, .. }
                    if self.cfg.member_final == MemberFinal::MergePrecedence =>
                {
                    evs.push(Ev::Late(f));
                }
                _ => {}
            }
        }
        evs
    }

    /// Apply an event and run the step, without branching.
    pub fn apply_raw(&mut self, st: &St, ev: Ev) -> St {
        let mut s = st.clone();
        match ev {
            Ev::Settle(f) => {
                if let Some(FS::Pending(r)) = s.facts.get(&f).cloned() {
                    s.facts.insert(f, FS::Settled(r));
                }
            }
            Ev::Cancel(f, running) => {
                if let Some(FS::Pending(r)) = s.facts.get(&f).cloned() {
                    s.facts.insert(f, FS::Cancelled { running, res: r });
                }
            }
            Ev::Recover(f) => {
                if let Some(FS::Pending(r)) = s.facts.get(&f).cloned() {
                    s.facts.insert(
                        f,
                        FS::Cancelled {
                            running: true,
                            res: r,
                        },
                    );
                }
            }
            Ev::Late(f) => {
                if let Some(FS::Cancelled { res, .. }) = s.facts.get(&f).cloned() {
                    s.facts.insert(f, FS::Settled(res));
                }
            }
        }
        self.step(&mut s);
        s
    }

    pub fn apply(&mut self, st: &St, ev: Ev) -> Vec<St> {
        let s = self.apply_raw(st, ev);
        self.branch(s)
    }

    #[must_use]
    pub fn render_scope(&self, s: u32) -> String {
        let p: Vec<String> = self
            .it
            .path(s)
            .iter()
            .map(|(l, n)| format!("{}#{n}", self.m.nodes[self.m.loops[*l].entry].name))
            .collect();
        if p.is_empty() {
            "root".into()
        } else {
            p.join("/")
        }
    }

    /// `prep#2/plan#1:plan_check` style rendering.
    #[must_use]
    pub fn describe(&self, f: u32) -> String {
        let k = self.it.key(f);
        let kind = match k.kind {
            FKind::Act => "",
            FKind::Exh => "exhaustion:",
            FKind::Cohort => "cohort:",
            FKind::Stop => "stop:",
        };
        let node = &self.m.nodes[k.node];
        let name = node.exh_of.map_or(node.name.clone(), |l| {
            self.m.nodes[self.m.loops[l].entry].name.clone()
        });
        let key = if node.template_of.is_some() {
            format!("[{}]", k.key)
        } else {
            String::new()
        };
        format!("{}:{kind}{name}{key}", self.render_scope(k.scope))
    }
}
