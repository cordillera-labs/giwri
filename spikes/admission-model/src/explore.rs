//! Exhaustive exploration over settlement orders, result choices and
//! cancellation, with memoization; and the §3 property checks over its
//! terminal states.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};

use crate::config::{ClaimScope, EntryDecisionScope, LeafRule};
use crate::engine::{Claim, Engine, Env, Ev, FKind, St, Val, FS, SITE_FAILED, V};
use crate::model::{AtomC, Kind, Model, SrcC};
use crate::ritual::Disp;

/// Exploration aborts beyond this many distinct states.
pub const STATE_LIMIT: usize = 4_000_000;

fn fingerprint(s: &St) -> u128 {
    let mut a = DefaultHasher::new();
    s.hash(&mut a);
    let mut b = DefaultHasher::new();
    0xA5u8.hash(&mut b);
    s.hash(&mut b);
    (u128::from(a.finish()) << 64) | u128::from(b.finish())
}

pub struct Exploration<'m> {
    pub eng: Engine<'m>,
    pub states: usize,
    pub terminals: Vec<St>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LeafClass {
    Success,
    Blocked,
    Failure,
    Exhausted,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Leaf {
    pub fact: String,
    pub class: LeafClass,
    pub annotation: Option<String>,
}

/// Results of the §3 property checks; every list is empty when the property holds.
#[derive(Clone, Debug, Default)]
pub struct Props {
    pub states: usize,
    pub terminals: usize,
    /// Property 1.
    pub at_most_once: BTreeSet<String>,
    /// Property 2.
    pub admitted_nondeterminism: BTreeSet<String>,
    /// Property 3: (consumer, input index) pairs whose resolution varied.
    pub varying_inputs: BTreeSet<(String, usize)>,
    pub unflagged_varying: BTreeSet<(String, usize)>,
    pub flagged_not_varying: BTreeSet<(String, usize)>,
    /// Property 4.
    pub stale: BTreeSet<String>,
    /// Property 5.
    pub not_quiescent: BTreeSet<String>,
    pub ceiling: BTreeSet<String>,
    /// Optional inputs undecided at their anchor, or that appeared after being
    /// pinned absent (§4.1).
    pub undecided: BTreeSet<String>,
    /// Any other recorded violation (rule-3 uniqueness, joins, ambiguity …).
    pub other: BTreeSet<String>,
    /// §4.8 final records (N2): two writers, `cancelled` without a
    /// `GroupStop`, a record inconsistent with the effective claim, or a
    /// group result recorded before every member's final record.
    pub final_records: BTreeSet<String>,
    /// Terminals left open by a held member whose runner's outcome is never
    /// recovered: the expected liveness boundary (operator action needed).
    pub held_terminals: usize,
    /// Terminals with a recorded divergent claim (allowed, as a conflict).
    pub conflict_terminals: usize,
    /// Terminals in which a member was held and its outcome then recovered.
    pub recovered_after_crash: usize,
    /// Phase 0.5: admissions whose pinned inputs differ between the
    /// configured resolution rule and the shadow rule.
    pub resolution_diffs: BTreeSet<String>,
    /// Terminals in which recovery fenced a launched member (revision 8).
    pub fenced_terminals: usize,
}

impl Props {
    #[must_use]
    pub fn all_hold(&self) -> bool {
        self.at_most_once.is_empty()
            && self.admitted_nondeterminism.is_empty()
            && self.unflagged_varying.is_empty()
            && self.stale.is_empty()
            && self.not_quiescent.is_empty()
            && self.ceiling.is_empty()
            && self.undecided.is_empty()
            && self.other.is_empty()
            && self.final_records.is_empty()
    }
}

/// Explore every interleaving and result choice.
#[must_use]
pub fn explore<'m>(m: &'m Model, budgets: &[(&str, u32)]) -> Exploration<'m> {
    explore_env(m, budgets, Env::default())
}

/// Explore under an environment (coordinator crashes, concurrent claims).
#[must_use]
pub fn explore_env<'m>(m: &'m Model, budgets: &[(&str, u32)], env: Env) -> Exploration<'m> {
    explore_shadow(m, budgets, env, None)
}

/// Explore, re-resolving every admission under `shadow` too (phase 0.5).
#[must_use]
pub fn explore_shadow<'m>(
    m: &'m Model,
    budgets: &[(&str, u32)],
    env: Env,
    shadow: Option<crate::config::ResolutionRule>,
) -> Exploration<'m> {
    let mut eng = Engine::new(m, budgets);
    eng.env = env;
    eng.shadow = shadow;
    explore_from(eng, m)
}

fn explore_from<'m>(mut eng: Engine<'m>, m: &'m Model) -> Exploration<'m> {
    let mut st = St::default();
    eng.step(&mut st);
    let mut visited: HashSet<u128> = HashSet::new();
    let mut stack = vec![];
    for s in eng.branch(st) {
        if visited.insert(fingerprint(&s)) {
            stack.push(s);
        }
    }
    let mut terminals = vec![];
    while let Some(s) = stack.pop() {
        let evs = eng.events(&s);
        if evs.is_empty() {
            terminals.push(s);
            continue;
        }
        for ev in evs {
            for s2 in eng.apply(&s, ev) {
                if visited.insert(fingerprint(&s2)) {
                    stack.push(s2);
                }
            }
        }
        assert!(
            visited.len() <= STATE_LIMIT,
            "{}: state limit exceeded",
            m.name
        );
    }
    Exploration {
        eng,
        states: visited.len(),
        terminals,
    }
}

/// Explore, re-resolving every admission under the walk's `first` rule too
/// (phase 0.5b: `WalkFirst::Latest` against `WalkFirst::Maximal`).
#[must_use]
pub fn explore_shadow_first<'m>(
    m: &'m Model,
    budgets: &[(&str, u32)],
    env: Env,
    first: crate::config::WalkFirst,
) -> Exploration<'m> {
    let mut eng = Engine::new(m, budgets);
    eng.env = env;
    eng.shadow_first = Some(first);
    explore_from(eng, m)
}

fn oracle_of(t: &St) -> BTreeMap<u32, FS> {
    t.facts
        .iter()
        .map(|(f, fs)| match fs {
            FS::Pending(r) | FS::Settled(r) | FS::Cancelled { res: r, .. } => (*f, FS::Pending(*r)),
        })
        .collect()
}

impl Exploration<'_> {
    /// Run the property checks. `flagged` is the checker's timing-dependent
    /// input set, as (consumer name, input index).
    pub fn properties(&mut self, flagged: &BTreeSet<(String, usize)>) -> Props {
        let mut p = Props {
            states: self.states,
            terminals: self.terminals.len(),
            ..Props::default()
        };
        let terminals = std::mem::take(&mut self.terminals);
        let mut cache: HashMap<u128, St> = HashMap::new();
        for t in &terminals {
            if !t.fenced.is_empty() {
                p.fenced_terminals += 1;
            }
            for v in &t.viol {
                if v.starts_with("resolution-diff") {
                    p.resolution_diffs.insert(v.clone());
                    continue;
                }
                if v.starts_with("two-writers")
                    || v.starts_with("cancel-without-stop")
                    || v.starts_with("launch-after-stop")
                {
                    p.final_records.insert(v.clone());
                    continue;
                }
                if v.starts_with("multi-admission")
                    || v.starts_with("loopvisit-conflict")
                    || v.starts_with("divergent")
                    || v.starts_with("duplicate-record")
                {
                    p.at_most_once.insert(v.clone());
                } else if v.starts_with("undecided") {
                    p.undecided.insert(v.clone());
                } else {
                    p.other.insert(v.clone());
                }
            }
            self.final_record_checks(t, &mut p);
            if !t.conflicts.is_empty() {
                p.conflict_terminals += 1;
            }
            if !t.lost.is_empty() {
                // The expected liveness boundary: the group result waits for a
                // held member whose outcome never comes. Nothing downstream of
                // it can be compared with a canonical run.
                p.held_terminals += 1;
                let open = t
                    .facts
                    .iter()
                    .any(|(f, fs)| matches!(fs, FS::Pending(_)) && !t.lost.contains(f));
                if open {
                    p.not_quiescent.insert(format!("{:?}", self.render(t)));
                }
                continue;
            }
            if t.facts.values().any(|fs| matches!(fs, FS::Pending(_))) {
                p.not_quiescent.insert(format!("{:?}", self.render(t)));
            }
            // Property 2/3: replay under the same oracle in a canonical order.
            let oracle = oracle_of(t);
            let key = {
                let mut h = DefaultHasher::new();
                oracle.hash(&mut h);
                u128::from(h.finish())
            };
            if let std::collections::hash_map::Entry::Vacant(e) = cache.entry(key) {
                let mut missing = vec![];
                let r = self.replay(&oracle, &mut missing);
                for mm in missing {
                    p.admitted_nondeterminism
                        .insert(format!("{mm} admitted by the canonical order only"));
                }
                e.insert(r);
            }
            let r = cache[&key].clone();
            self.compare(t, &r, &mut p);
            self.late_appearances(t, &mut p);
            self.stale(t, &mut p);
            self.ceiling(t, &mut p);
        }
        for v in &p.varying_inputs {
            if !flagged.contains(v) {
                p.unflagged_varying.insert(v.clone());
            }
        }
        for f in flagged {
            if !p.varying_inputs.contains(f) {
                p.flagged_not_varying.insert(f.clone());
            }
        }
        self.terminals = terminals;
        p
    }

    /// §4.8 final-record invariants on one terminal (N2).
    fn final_record_checks(&self, t: &St, p: &mut Props) {
        for (&f, &c) in &t.claims {
            let ok = match (c, &t.facts[&f]) {
                (Claim::Cancel, FS::Cancelled { running: false, .. }) => true,
                (Claim::Cancel, _) => false,
                (Claim::Launch, FS::Cancelled { running: false, .. }) => {
                    // Revision 4's recovery may cancel a launched member;
                    // revision 8's worker or recovery a dispatched one.
                    t.recovered.contains(&f) || t.prelaunch.contains(&f)
                }
                (Claim::Launch, _) => true,
            };
            if !ok && self.eng.cfg.member_final == crate::config::MemberFinal::LaunchOrCancel {
                p.final_records.insert(format!(
                    "claim-effect: {} has claim {c:?} but record {:?}",
                    self.eng.describe(f),
                    t.facts[&f]
                ));
            }
        }
        for (&c, fs) in &t.facts {
            if self.eng.it.key(c).kind != FKind::Cohort || matches!(fs, FS::Pending(_)) {
                continue;
            }
            for f in self.cohort_claims(t, c) {
                if self.eng.it.key(f).kind == FKind::Act
                    && self.eng.m.nodes[self.eng.it.key(f).node].group_of
                        == Some(self.eng.it.key(c).node)
                    && matches!(t.facts.get(&f), Some(FS::Pending(_)))
                {
                    p.final_records.insert(format!(
                        "result-before-final: {} recorded while {} has no final record",
                        self.eng.describe(c),
                        self.eng.describe(f)
                    ));
                }
            }
        }
        if !t.unheld.is_empty() {
            p.recovered_after_crash += 1;
        }
    }

    fn replay(&mut self, oracle: &BTreeMap<u32, FS>, missing: &mut Vec<String>) -> St {
        let mut st = St::default();
        self.eng.step(&mut st);
        st = self.eng.fill(st, oracle, missing);
        loop {
            let evs = self.eng.events(&st);
            let ev = evs
                .iter()
                .filter(|e| matches!(e, Ev::Cancel(_, false)))
                .min()
                .or_else(|| evs.iter().filter(|e| matches!(e, Ev::Settle(_))).min())
                .or_else(|| evs.iter().filter(|e| matches!(e, Ev::Launch(_))).min())
                .or_else(|| evs.iter().filter(|e| matches!(e, Ev::Waking(_))).min())
                .copied();
            let Some(ev) = ev else { break };
            let s = self.eng.apply_raw(&st, ev);
            st = self.eng.fill(s, oracle, missing);
        }
        st
    }

    fn compare(&self, t: &St, r: &St, p: &mut Props) {
        let acts = |s: &St| s.acts.keys().copied().collect::<BTreeSet<u32>>();
        for f in acts(t).symmetric_difference(&acts(r)) {
            p.admitted_nondeterminism.insert(format!(
                "{} admitted in some orders only",
                self.eng.describe(*f)
            ));
        }
        let recs = |s: &St| {
            s.facts
                .iter()
                .filter(|(f, _)| {
                    matches!(
                        self.eng.it.key(**f).kind,
                        FKind::Exh | FKind::Cohort | FKind::Stop
                    )
                })
                .map(|(f, fs)| (*f, fs.clone(), s.bodies.get(f).cloned()))
                .collect::<BTreeSet<_>>()
        };
        for (f, fs, b) in recs(t).symmetric_difference(&recs(r)) {
            p.admitted_nondeterminism.insert(format!(
                "{} recorded differently ({fs:?}, body {b:?})",
                self.eng.describe(*f)
            ));
        }
        for (f, a) in &t.acts {
            let Some(b) = r.acts.get(f) else { continue };
            let name = self.eng.m.nodes[self.eng.it.key(*f).node].name.clone();
            if a.alt != b.alt || a.again != b.again {
                p.admitted_nondeterminism.insert(format!(
                    "{} matched a different alternative",
                    self.eng.describe(*f)
                ));
            }
            for (i, (x, y)) in a.inputs.iter().zip(&b.inputs).enumerate() {
                if x != y {
                    p.varying_inputs.insert((name.clone(), i));
                }
            }
            for (i, (x, y)) in a.states.iter().zip(&b.states).enumerate() {
                if x != y {
                    p.varying_inputs.insert((name.clone(), 1000 + i));
                }
            }
        }
    }

    /// §4.1: an optional input pinned absent whose source exists at the end.
    fn late_appearances(&mut self, t: &St, p: &mut Props) {
        for (&a, act) in &t.acts {
            let k = self.eng.it.key(a).clone();
            let x = k.node;
            if self.eng.m.nodes[x].template_of.is_some() {
                continue;
            }
            for (i, inp) in self.eng.m.nodes[x].inputs.clone().iter().enumerate() {
                if !inp.optional || act.inputs[i] != Val::Absent {
                    continue;
                }
                let v = self.eng.resolve_src(
                    t,
                    x,
                    &inp.src,
                    if inp.back_edge { inp.be_loop } else { None },
                    k.scope,
                    &k.anchor,
                    &act.states,
                    k.key,
                );
                if let V::Present(_) = v {
                    p.undecided.insert(format!(
                        "late-appearance: {} input {i} pinned absent, but its source exists at quiescence",
                        self.eng.describe(a)
                    ));
                }
            }
        }
    }

    /// Property 4.
    fn stale(&mut self, t: &St, p: &mut Props) {
        for (&a, act) in &t.acts {
            let k = self.eng.it.key(a).clone();
            let x = k.node;
            let node = self.eng.m.nodes[x].clone();
            let mut checks: Vec<(usize, Option<usize>, &Val, &SrcC)> = vec![];
            for (i, inp) in node.inputs.iter().enumerate() {
                if let SrcC::Slot(q, _) | SrcC::Evidence(q, _) | SrcC::Disp(q) = &inp.src {
                    let back = if inp.back_edge { inp.be_loop } else { None };
                    checks.push((*q, back, &act.inputs[i], &inp.src));
                }
            }
            for (i, stc) in node.states.iter().enumerate() {
                let src = if act.again {
                    &stc.previous
                } else {
                    &stc.initial
                };
                if let SrcC::Slot(q, _) = src {
                    let back = act.again.then(|| self.eng.m.nodes[x].entry_of).flatten();
                    checks.push((*q, back, &act.states[i], src));
                }
            }
            let most_recent = self.eng.cfg.most_recent_semantics;
            for (q, back, v, src) in checks {
                if most_recent {
                    if let Some(msg) = self.most_recent_violation(t, a, q, back, v, src) {
                        p.stale.insert(msg);
                    }
                    if back.is_some() {
                        continue;
                    }
                }
                let Val::Fact(f) = v else { continue };
                let fs = self.eng.it.key(*f).scope;
                let ok = if let Some(bl) = back {
                    // The previous visit of the input's loop (§4.4).
                    let path = self.eng.it.path(k.scope).to_vec();
                    match path.iter().position(|(l, _)| *l == bl) {
                        Some(pos) if path[pos].1 > 1 => {
                            let mut pv = path[..=pos].to_vec();
                            pv[pos].1 -= 1;
                            let pv = self.eng.it.scope(pv);
                            self.eng.it.path(fs).starts_with(self.eng.it.path(pv))
                        }
                        _ => false,
                    }
                } else if let Some(pre) = self.eng.prefix_for(self.eng.m.scope[q], k.scope) {
                    fs == pre
                } else {
                    let v = self
                        .eng
                        .deepest_enclosing(k.scope, self.eng.m.scope[q].unwrap());
                    self.eng.it.path(fs).starts_with(self.eng.it.path(v))
                };
                if !ok {
                    p.stale.insert(format!(
                        "{} received {}",
                        self.eng.describe(a),
                        self.eng.describe(*f)
                    ));
                }
            }
        }
    }

    /// Property 4 under revision 8.1 (owner decision U1), for reader `a`'s
    /// read of producer `q`:
    /// - no input crosses the reader's enclosing-visit bound (its scope path
    ///   minus the last element);
    /// - a previous-visit read of loop `bl` returns the latest fact (an
    ///   Activation or a cohort result) of
    ///   `q` in an earlier visit of `bl` within the same parent visit (latest
    ///   by visit path), and is absent only when there is none or that
    ///   Activation did not produce the slot. Nothing older is ever returned.
    fn most_recent_violation(
        &self,
        t: &St,
        a: u32,
        q: usize,
        back: Option<usize>,
        v: &Val,
        src: &SrcC,
    ) -> Option<String> {
        let rp = self.path(a).to_vec();
        let bound = &rp[..rp.len().saturating_sub(1)];
        if let Val::Fact(f) = v {
            let fp = self.path(*f);
            if !fp.iter().zip(bound).all(|(x, y)| x == y) || fp.len() < bound.len() {
                return Some(format!(
                    "{} received {}: across the enclosing-visit bound",
                    self.eng.describe(a),
                    self.eng.describe(*f)
                ));
            }
        }
        let bl = back?;
        let Some(pos) = rp.iter().position(|(l, _)| *l == bl) else {
            return Some(format!(
                "{}: previous-visit read of {} outside its loop",
                self.eng.describe(a),
                self.eng.m.nodes[q].name
            ));
        };
        let n = rp[pos].1;
        // Revision 8.2 (§4.4, V3): this visit's `P` when it ran upstream of
        // the reader (is behind its anchor), the latest such by visit path.
        let current = if self.eng.cfg.most_recent_current {
            let anchors = self.eng.it.key(a).anchor.clone();
            let behind = self.eng.causal_closure(t, &anchors);
            behind
                .iter()
                .copied()
                .filter(|&g| {
                    let gp = self.path(g);
                    let gk = self.eng.it.key(g);
                    gk.node == q
                        && matches!(gk.kind, FKind::Act | FKind::Cohort)
                        && t.facts.contains_key(&g)
                        && gp.len() > pos
                        && gp[..=pos] == rp[..=pos]
                })
                .max_by(|x, y| self.path(*x).cmp(self.path(*y)))
        } else {
            None
        };
        let earlier = t
            .facts
            .keys()
            .copied()
            .filter(|&g| {
                let gp = self.path(g);
                let gk = self.eng.it.key(g);
                gk.node == q
                    && matches!(gk.kind, FKind::Act | FKind::Cohort)
                    && gp.len() > pos
                    && gp[..pos] == rp[..pos]
                    && gp[pos].0 == bl
                    && gp[pos].1 < n
            })
            .max_by(|x, y| self.path(*x).cmp(self.path(*y)));
        let latest = current.or(earlier);
        let expect_present = latest.filter(|&g| match (src, t.facts.get(&g)) {
            (SrcC::Disp(_), Some(fs)) => !matches!(fs, FS::Pending(_)),
            (SrcC::Slot(_, slot), Some(fs)) => self
                .eng
                .spec(g, fs)
                .is_some_and(|sp| sp.slots.contains(slot)),
            (SrcC::Evidence(_, slot), Some(fs)) => self
                .eng
                .spec(g, fs)
                .is_some_and(|sp| sp.evidence.contains(slot)),
            _ => false,
        });
        let got = match v {
            Val::Fact(f) => Some(*f),
            _ => None,
        };
        (got != expect_present).then(|| {
            format!(
                "{} received {} but the latest {}{} in the round is {}",
                self.eng.describe(a),
                got.map_or("nothing".into(), |f| self.eng.describe(f)),
                if current.is_some() { "" } else { "earlier " },
                self.eng.m.nodes[q].name,
                latest.map_or("none".into(), |g| self.eng.describe(g)),
            )
        })
    }

    /// Property 5: each node's Activation count within the §4.4 ceiling.
    fn ceiling(&self, t: &St, p: &mut Props) {
        let m = self.eng.m;
        let mut counts: BTreeMap<usize, u64> = BTreeMap::new();
        for f in t.acts.keys() {
            *counts.entry(self.eng.it.key(*f).node).or_default() += 1;
        }
        for (x, c) in counts {
            // Revision 3: the enclosing loops. Revision 4: the loops the node can
            // attach to (`Model::ceiling_loops`).
            let mut bound: u64 = m.ceiling_loops[x]
                .iter()
                .map(|&l| u64::from(self.eng.budgets[l]))
                .product();
            if let Some(site) = m.nodes[x].template_of {
                bound *= u64::from(m.nodes[site].site.as_ref().unwrap().ceiling);
            }
            if c > bound {
                p.ceiling.insert(format!(
                    "{}: {c} Activations exceed the ceiling {bound}",
                    m.nodes[x].name
                ));
            }
        }
    }

    fn path(&self, f: u32) -> &[(usize, u32)] {
        self.eng.it.path(self.eng.it.key(f).scope)
    }

    /// Members (and the anchor) a cohort fact claims.
    fn cohort_claims(&self, t: &St, c: u32) -> Vec<u32> {
        let k = self.eng.it.key(c);
        let coh = self.eng.m.nodes[k.node].cohort.as_ref().unwrap();
        let mut out = k.anchor.clone();
        for &f in t.facts.keys() {
            let kk = self.eng.it.key(f);
            if kk.kind != FKind::Act || kk.scope != k.scope {
                continue;
            }
            let static_member = coh.members.contains(&kk.node) && kk.anchor == k.anchor;
            let template_member = coh.site.is_some()
                && self.eng.m.nodes[kk.node].template_of == coh.site
                && kk.anchor == k.anchor;
            if static_member || template_member {
                out.push(f);
            }
        }
        out
    }

    fn claimed(&self, t: &St) -> BTreeSet<u32> {
        let m = self.eng.m;
        let mut claimed = BTreeSet::new();
        for (&a, act) in &t.acts {
            let k = self.eng.it.key(a);
            let mut dpath = self.path(a).to_vec();
            if m.nodes[k.node].entry_of.is_some()
                && self.eng.cfg.entry_decision_scope == EntryDecisionScope::Parent
            {
                dpath.pop();
            }
            let mut consumed: Vec<u32> = k.anchor.clone();
            for v in act.inputs.iter().chain(&act.states) {
                if let Val::Fact(f) = v {
                    consumed.push(*f);
                }
            }
            for f in consumed {
                let ok = match self.eng.cfg.claim_scope {
                    ClaimScope::OwnOrEnclosing => self.path(f).starts_with(&dpath),
                    ClaimScope::Any => true,
                };
                if ok {
                    claimed.insert(f);
                }
            }
        }
        for &f in t.facts.keys() {
            match self.eng.it.key(f).kind {
                FKind::Cohort => claimed.extend(self.cohort_claims(t, f)),
                FKind::Exh => claimed.extend(self.eng.it.key(f).anchor.iter().copied()),
                _ => {}
            }
        }
        claimed
    }

    /// The facts of `r` whose scope lies under `pre`.
    fn under(&self, t: &St, r: usize, pre: &[(usize, u32)]) -> Vec<u32> {
        t.facts
            .keys()
            .copied()
            .filter(|&f| {
                let k = self.eng.it.key(f);
                k.node == r && k.kind != FKind::Stop && self.path(f).starts_with(pre)
            })
            .collect()
    }

    fn common_prefix(&self, f: u32, x: usize) -> Vec<(usize, u32)> {
        let m = self.eng.m;
        let fp = self.path(f).to_vec();
        let mut keep = 0;
        for (i, (l, _)) in fp.iter().enumerate() {
            if m.scope[x].is_some_and(|cx| m.loop_encloses(*l, cx)) {
                keep = i + 1;
            }
        }
        fp[..keep].to_vec()
    }

    /// §6 `blocked`: some potential claimant required `f` and became impossible
    /// only because a co-requirement is final-absent. Returns the claimant.
    fn stranded_by(&self, t: &St, f: u32) -> Option<String> {
        let m = self.eng.m;
        let n = self.eng.it.key(f).node;
        for x in 0..m.nodes.len() {
            for alt in m.alts[x].iter().chain(&m.again_alts[x]) {
                if !alt.reqs.contains(&n) {
                    continue;
                }
                let pre = self.common_prefix(f, x);
                if t.acts
                    .keys()
                    .any(|a| self.eng.it.key(*a).node == x && self.path(*a).starts_with(&pre))
                {
                    continue;
                }
                let mut absent = false;
                let mut present_false = false;
                for &r in &alt.reqs {
                    let atoms: Vec<&AtomC> =
                        alt.atoms.iter().filter(|a| a.producer() == r).collect();
                    let slots: Vec<&String> = m.nodes[x]
                        .inputs
                        .iter()
                        .filter(|i| !i.optional && !i.back_edge)
                        .filter_map(|i| match &i.src {
                            SrcC::Slot(q, s) if *q == r => Some(s),
                            _ => None,
                        })
                        .collect();
                    let facts = if r == n {
                        vec![f]
                    } else {
                        self.under(t, r, &pre)
                    };
                    let ok_fact = |g: &u32| {
                        let sp = t.facts.get(g).and_then(|fs| self.eng.spec(*g, fs))?;
                        if sp.disp == Disp::Cancelled {
                            return None;
                        }
                        let atoms_ok = atoms.iter().all(|a| match a {
                            AtomC::Outcome(_, o) => sp.has_outcome(o),
                            AtomC::OutcomeAny(_, labels) => {
                                labels.iter().any(|o| sp.has_outcome(o))
                            }
                            AtomC::Disp(_, d, det) => {
                                sp.disp == *d
                                    && det.as_ref().is_none_or(|x| sp.detail.as_ref() == Some(x))
                            }
                            AtomC::Resolved(_) => sp.disp == Disp::Resolved,
                            AtomC::Exhausted(_) => true,
                        });
                        let slots_ok = slots.iter().all(|s| sp.slots.contains(s));
                        Some((atoms_ok, slots_ok))
                    };
                    let st: Vec<(bool, bool)> = facts.iter().filter_map(ok_fact).collect();
                    if st.iter().any(|&(a, s)| a && s) {
                        continue;
                    }
                    if r == n || (st.iter().any(|&(a, _)| !a) && !atoms.is_empty()) {
                        present_false = true;
                    } else {
                        absent = true;
                    }
                }
                if absent && !present_false {
                    return Some(m.nodes[x].name.clone());
                }
            }
        }
        None
    }

    /// Revision 3's enumerated `blocked` case: `f` is a visit-1 requirement of
    /// a loop entry that has no Activation in the matching parent visit.
    fn unvisited_lead_in(&self, t: &St, f: u32) -> bool {
        let m = self.eng.m;
        let n = self.eng.it.key(f).node;
        m.loops.iter().any(|l| {
            let e = l.entry;
            m.alts[e].iter().any(|a| a.reqs.contains(&n)) && {
                let pre = self.common_prefix(f, e);
                !t.acts
                    .keys()
                    .any(|a| self.eng.it.key(*a).node == e && self.path(*a).starts_with(&pre))
            }
        })
    }

    /// The inferred unsatisfied-input annotation of a failure leaf.
    fn annotation(&self, t: &St, f: u32) -> Option<String> {
        let m = self.eng.m;
        let n = self.eng.it.key(f).node;
        let sp = self.eng.spec(f, &t.facts[&f])?;
        let mut gaps = vec![];
        for x in 0..m.nodes.len() {
            for inp in &m.nodes[x].inputs {
                let SrcC::Slot(q, slot) = &inp.src else {
                    continue;
                };
                if *q != n || inp.optional || sp.slots.contains(slot) {
                    continue;
                }
                let pre = self.common_prefix(f, x);
                if !t
                    .acts
                    .keys()
                    .any(|a| self.eng.it.key(*a).node == x && self.path(*a).starts_with(&pre))
                {
                    gaps.push(format!(
                        "{} required {}.{slot}",
                        m.nodes[x].name, m.nodes[n].name
                    ));
                }
            }
        }
        if gaps.is_empty() {
            None
        } else {
            Some(format!(
                "{} ended {}. {}. No Summon handles this outcome.",
                m.nodes[n].name,
                sp.disp.name(),
                gaps.join("; ")
            ))
        }
    }

    /// §6 leaf classification of one terminal state.
    #[must_use]
    pub fn leaves(&self, t: &St) -> Vec<Leaf> {
        let claimed = self.claimed(t);
        let mut out = vec![];
        for (&f, fs) in &t.facts {
            let k = self.eng.it.key(f);
            if k.kind == FKind::Stop || claimed.contains(&f) {
                continue;
            }
            if matches!(fs, FS::Cancelled { .. } | FS::Pending(_)) {
                continue;
            }
            let sp = self.eng.spec(f, fs).unwrap();
            let (class, annotation) = if k.kind == FKind::Exh {
                (LeafClass::Exhausted, None)
            } else if sp.disp != Disp::Resolved {
                (LeafClass::Failure, self.annotation(t, f))
            } else if self.eng.cfg.leaves == LeafRule::Rev3LeadInExample
                && self.unvisited_lead_in(t, f)
            {
                (
                    LeafClass::Blocked,
                    Some("lead-in of a loop never visited".into()),
                )
            } else if self.eng.cfg.leaves != LeafRule::Rev2NoBlocked
                && self.stranded_by(t, f).is_some()
            {
                (
                    LeafClass::Blocked,
                    self.stranded_by(t, f)
                        .map(|x| format!("stranded: {x} became impossible")),
                )
            } else {
                (LeafClass::Success, None)
            };
            out.push(Leaf {
                fact: self.eng.describe(f),
                class,
                annotation,
            });
        }
        out
    }

    /// All Activation facts of a node in a terminal state.
    #[must_use]
    pub fn acts(&self, t: &St, node: &str) -> Vec<u32> {
        let n = self.eng.m.id(node);
        t.acts
            .keys()
            .copied()
            .filter(|&f| self.eng.it.key(f).node == n)
            .collect()
    }

    /// The rendered value of one input of an Activation.
    #[must_use]
    pub fn input(&self, t: &St, act: u32, idx: usize) -> String {
        match &t.acts[&act].inputs[idx] {
            crate::engine::Val::Fact(f) => self.eng.describe(*f),
            v => format!("{v:?}"),
        }
    }

    /// A fact's settled result: the member result name, `:detail` for a
    /// detailed failure, `cancelled`, `pending`, or a cohort outcome name.
    #[must_use]
    pub fn result(&self, t: &St, f: u32) -> String {
        let fs = &t.facts[&f];
        let k = self.eng.it.key(f);
        match fs {
            FS::Pending(_) => "pending".into(),
            FS::Cancelled { .. } => "cancelled".into(),
            FS::Settled(r) if k.kind == FKind::Cohort => {
                // The outcome set, `+`-joined in declaration order; `{}` when
                // no declared outcome holds.
                let outcomes = &self.eng.m.nodes[k.node].cohort.as_ref().unwrap().outcomes;
                let names: Vec<&str> = outcomes
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *r & (1 << i) != 0)
                    .map(|(_, (o, _))| o.as_str())
                    .collect();
                if names.is_empty() {
                    "{}".into()
                } else {
                    names.join("+")
                }
            }
            FS::Settled(r) if *r < SITE_FAILED && self.eng.m.nodes[k.node].kind == Kind::Site => {
                format!("population {r}")
            }
            _ => {
                let sp = self.eng.spec(f, fs).unwrap();
                match &sp.detail {
                    Some(d) if sp.disp != Disp::Resolved => format!("{}:{d}", sp.member_result()),
                    _ => sp.member_result(),
                }
            }
        }
    }

    /// The rendered selected state `idx` of a loop-entry Activation.
    #[must_use]
    pub fn state(&self, t: &St, act: u32, idx: usize) -> String {
        match &t.acts[&act].states[idx] {
            Val::Fact(f) => self.eng.describe(*f),
            v => format!("{v:?}"),
        }
    }

    /// The source fact of an admission-phase CAS projection. This is an
    /// ordinary named slot; its provenance is retained even when its command
    /// is still pending or ultimately fails.
    #[must_use]
    pub fn projected(&self, t: &St, act: u32, name: &str) -> String {
        let node = self.eng.it.key(act).node;
        let index = self.eng.m.nodes[node]
            .states
            .iter()
            .position(|v| v.projection && v.name == name)
            .expect("declared projection");
        match &t.acts[&act].states[index] {
            Val::Fact(f) => self.eng.describe(*f),
            v => format!("{v:?}"),
        }
    }

    /// The matched alternative of an Activation's `AdmissionDecision`.
    #[must_use]
    pub fn alt(&self, t: &St, act: u32) -> u8 {
        t.acts[&act].alt
    }

    #[must_use]
    pub fn describe(&self, f: u32) -> String {
        self.eng.describe(f)
    }

    /// The rendered attachment of an Activation (§5.2).
    #[must_use]
    pub fn attachment(&self, f: u32) -> String {
        self.eng.render_attachment(f)
    }

    /// The rendered anchor facts of an Activation.
    #[must_use]
    pub fn anchors(&self, f: u32) -> Vec<String> {
        self.eng
            .it
            .key(f)
            .anchor
            .iter()
            .map(|a| self.eng.describe(*a))
            .collect()
    }

    /// The fact one input of an Activation resolved to (panics if absent).
    #[must_use]
    pub fn input_fact(&self, t: &St, act: u32, idx: usize) -> u32 {
        match &t.acts[&act].inputs[idx] {
            Val::Fact(f) => *f,
            v => panic!("input {idx} of {} is {v:?}", self.eng.describe(act)),
        }
    }

    /// Terminal states, rendered as their settled results, for debugging.
    #[must_use]
    pub fn render(&self, t: &St) -> BTreeMap<String, String> {
        t.facts
            .iter()
            .map(|(f, fs)| (self.eng.describe(*f), format!("{fs:?}")))
            .collect()
    }
}
