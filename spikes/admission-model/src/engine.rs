//! Facts and the scheduler step (§3, §4.4, §4.8, §5.3–§5.5).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use crate::cohort::{evaluate_members, stop_fires_members};
use crate::config::{
    AdmissionIdentity, AttachmentRule, ClaimRegistration, CoConjunct, Config, ContinuationKeys,
    GroupBody, HistoryRule, LaunchPoint, LeaveDirection, MemberFinal, NestedVisitLookup, Recovery,
    ResolutionRule, ScopeRule, WalkFirst,
};
use crate::model::{AltC, AtomC, Kind, Model, SrcC};
use crate::ritual::{Disp, ResultSpec};

pub const UNSET: u8 = 254;

/// A site settled without a membership: failure `r - SITE_FAILED` of
/// [`Model::site_failures`]. Any smaller result is its population.
pub const SITE_FAILED: u8 = 128;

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
    /// The continuation in the record key (§5.5): always 0 under
    /// scope-continuation keys; the plain continuation under revision 7's
    /// keys, which resume mints anew (round 3, Mo5).
    pub cont: u8,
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

/// Authoritative negative or positive eligibility evidence. It references
/// the completed classifier occurrence, not a skipped Activation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GuardProof {
    pub classifier: u32,
    pub selected: bool,
}

/// The `AdmissionDecision` body (matched alternative) plus the pinned
/// `ResolvedInputSet`, branch eligibility and selected projection values.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Act {
    pub alt: u8,
    pub again: bool,
    pub inputs: Vec<Val>,
    pub guards: Vec<Option<GuardProof>>,
    pub states: Vec<Val>,
}

/// §4.8 revision 5: a claim on a fail-fast member's final-record key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Claim {
    Launch,
    Cancel,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct St {
    pub facts: BTreeMap<u32, FS>,
    pub acts: BTreeMap<u32, Act>,
    pub bodies: BTreeMap<u32, Vec<u32>>,
    pub viol: BTreeSet<String>,
    /// Durable: the effective (first registered) claim on a member's
    /// final-record key, or (revision 4, with crashes) its launch.
    pub claims: BTreeMap<u32, Claim>,
    /// Durable: members with a recorded divergent second claim.
    pub conflicts: BTreeSet<u32>,
    /// Durable: final-record writes per member, provenance-only ones included.
    pub writes: BTreeMap<u32, u8>,
    /// Members whose final record recovery wrote while they were launched.
    pub recovered: BTreeSet<u32>,
    /// Launched members whose result a crash left unknown (held, §6).
    pub held: BTreeSet<u32>,
    /// Held members whose runner's outcome never arrives.
    pub lost: BTreeSet<u32>,
    /// Held members whose runner's outcome arrived after recovery.
    pub unheld: BTreeSet<u32>,
    pub crashes: u8,
    /// The coordinator's current continuation: resume mints a new one (§5.5).
    pub cont: u8,
    /// Fail-fast members handed to a worker (`Env::dispatch`).
    pub dispatched: BTreeSet<u32>,
    /// Members whose worker recorded the Waking (`Env::dispatch`).
    pub wakings: BTreeSet<u32>,
    /// Members whose final record is a pre-launch `cancelled` under a won
    /// launch claim: the worker saw the stop flag, or recovery fenced a
    /// dispatched member that never recorded a Waking.
    pub prelaunch: BTreeSet<u32>,
    /// Launched members recovery closed `cancelled { started, unknown }`.
    pub fenced: BTreeSet<u32>,
    /// Dispatched members whose worker died before recording a Waking, with
    /// no recovery path (`Recovery::Fenced`, finding U4): nothing can write
    /// their final record.
    pub orphans: BTreeSet<u32>,
}

/// The environment exploration may inflict, beyond settlement order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Env {
    /// Coordinator crashes per run. A crash loses everything but facts.
    pub crashes: u8,
    /// Model a second, divergent claim on each launch-or-cancel key (a
    /// concurrent coordinator with a different view). Under revision 6's
    /// per-continuation registration this is only possible when the records
    /// of two independent coordinators for one continuation are merged.
    pub divergent: bool,
    /// Dispatching a fail-fast member to a worker and the worker recording
    /// its Waking are two events, so a `GroupStop` can land between them
    /// (round 3, M2; §11 case 27).
    pub dispatch: bool,
    /// A crash may happen in any state with pending work, not only while a
    /// fail-fast member is pending (§11 case 29).
    pub crash_anywhere: bool,
}

impl Env {
    /// Revision 6 (§4.8): two independent coordinators ran the same
    /// continuation, and their records are merged. No crash.
    #[must_use]
    pub fn merged() -> Self {
        Self {
            divergent: true,
            ..Self::default()
        }
    }

    /// One coordinator crash, with dispatch and Waking separate.
    #[must_use]
    pub fn crash_dispatch() -> Self {
        Self {
            crashes: 1,
            dispatch: true,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ev {
    Settle(u32),
    Cancel(u32, bool),
    Late(u32),
    /// A coordinator crash and resume that settles a pending fail-fast member
    /// `cancelled` without a `GroupStop` (`Recovery::Unconditional`, N2).
    Recover(u32),
    /// A launch claim (a Waking's authorization) for a fail-fast member.
    Launch(u32),
    /// A divergent second claim on a member's launch-or-cancel key.
    Diverge(u32),
    /// A coordinator crash, followed by resume under the configured
    /// `Recovery` (N2). Only with `Env::crashes`.
    Crash,
    /// A held member's runner outcome is never recovered.
    Lose(u32),
    /// A runner's terminal outcome arriving after recovery already wrote the
    /// member's final record (revision 4): kept as provenance only.
    LateReport(u32),
    /// A dispatched member's worker reaches the point of recording its
    /// Waking (`Env::dispatch`).
    Waking(u32),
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
    pub env: Env,
    /// The invocation budget per loop.
    pub budgets: Vec<u32>,
    pub it: Interner,
    table: Vec<Vec<ResultSpec>>,
    cancelled: ResultSpec,
    /// Violations found while evaluating one admission; committed only when
    /// the evaluation got past its atoms (so a non-holding alternative never
    /// reports).
    scratch: Vec<String>,
    /// Memoized attachments, by (fact, inherited).
    att_memo: RefCell<AttMemo>,
    /// Phase 0.5: re-evaluate every admission and template member under this
    /// resolution rule too, and record a `resolution-diff` when the pinned
    /// inputs (or the admission itself) differ.
    pub shadow: Option<ResolutionRule>,
    /// Phase 0.5b: re-resolve every admission with this "first" rule too.
    pub shadow_first: Option<WalkFirst>,
    /// How many admissions the shadow comparison evaluated.
    pub shadow_checks: u64,
}

/// A visit path: (loop, ordinal) from the root down.
pub type Path = Vec<(usize, u32)>;

/// Keyed by (fact, mode): 0 anchor scopes, 1 inherited (revision-4
/// refinement), 2 revision-5 sets, 3 sets inherited through records.
type AttMemo = HashMap<(u32, u8), Rc<Vec<Path>>>;

/// Whether `p` names a different visit of a loop on `own` (an earlier visit
/// of an enclosing loop, reached through a back edge): not an attachment.
fn names_enclosing_visit(p: &[(usize, u32)], own: &[(usize, u32)]) -> bool {
    p.iter()
        .zip(own)
        .find(|(a, b)| a != b)
        .is_some_and(|(a, b)| a.0 == b.0)
}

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
        outcomes: vec![],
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
            .enumerate()
            .map(|(x, n)| match n.kind {
                Kind::Summon => n.alphabet.clone(),
                Kind::Group | Kind::Gather => {
                    let slots: &[&str] = if n.kind == Kind::Gather {
                        &["population"]
                    } else {
                        &[]
                    };
                    // A settled cohort's result is a set of its outcomes,
                    // encoded as the bit mask `outcomes[i]` ↦ bit `i`.
                    let c = n.cohort.as_ref().unwrap();
                    assert!(c.outcomes.len() <= 8, "a cohort result fits in a u8 mask");
                    (0..1usize << c.outcomes.len())
                        .map(|mask| {
                            let mut labels: Vec<String> = c
                                .outcomes
                                .iter()
                                .enumerate()
                                .filter(|(i, _)| mask & (1 << i) != 0)
                                .map(|(_, (o, _))| o.clone())
                                .collect();
                            labels.sort();
                            ResultSpec {
                                outcomes: labels,
                                ..spec(Disp::Resolved, None, None, slots)
                            }
                        })
                        .collect()
                }
                Kind::Site => std::iter::once(spec(Disp::Resolved, None, None, &[]))
                    .chain(m.site_failures(x))
                    .collect(),
                Kind::Exhaustion => vec![spec(Disp::Resolved, None, None, &[])],
            })
            .collect();
        Self {
            m,
            cfg: m.cfg,
            env: Env::default(),
            budgets: b,
            it: Interner::new(),
            table,
            cancelled: spec(Disp::Cancelled, None, Some("group_stop"), &[]),
            scratch: vec![],
            att_memo: RefCell::new(HashMap::new()),
            shadow: None,
            shadow_first: None,
            shadow_checks: 0,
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
            FS::Settled(r) => Some(if self.m.nodes[node].kind == Kind::Site {
                // Any population is the one resolved result.
                &self.table[node][r.saturating_sub(SITE_FAILED - 1) as usize]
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
        if let Some(a) = self.att_memo.borrow().get(&(f, u8::from(inherited))) {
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
            .insert((f, u8::from(inherited)), out.clone());
        out
    }

    /// §5.2 revision 5: the attachment as a set of visit paths. Each anchor
    /// adds its own visit path; an anchor that is an Activation (or, with
    /// `records`, any fact) also adds its own attachment. Paths naming another
    /// visit of a loop that encloses the fact's scope are dropped, and only the
    /// deepest path on each nesting chain is kept. The fact's own scope path is
    /// kept as the base element.
    #[must_use]
    pub fn attachment_sets(&self, f: u32, records: bool) -> Rc<Vec<Path>> {
        let mode = 2 + u8::from(records);
        if let Some(a) = self.att_memo.borrow().get(&(f, mode)) {
            return a.clone();
        }
        let k = self.it.key(f).clone();
        let own = self.path_of(f).to_vec();
        let mut v = vec![own.clone()];
        for &a in &k.anchor {
            v.push(self.path_of(a).to_vec());
            if records || self.it.key(a).kind == FKind::Act {
                v.extend(self.attachment_sets(a, records).iter().cloned());
            }
        }
        v.retain(|p| !names_enclosing_visit(p, &own));
        let out = Rc::new(maximal(v));
        self.att_memo.borrow_mut().insert((f, mode), out.clone());
        out
    }

    /// The attachment under the configured rule.
    #[must_use]
    pub fn attachment(&self, f: u32) -> Rc<Vec<Path>> {
        match self.cfg.attachment {
            AttachmentRule::Sets => self.attachment_sets(f, self.cfg.records_inherit),
            // Revision 6: no attachment; the scope path is the whole identity.
            AttachmentRule::None => Rc::new(vec![self.path_of(f).to_vec()]),
            a => self.attachment_of(f, a == AttachmentRule::Inherited),
        }
    }

    /// The attachment as the facts determine it, for exploration's witnesses:
    /// inherited through every anchor, whatever the configured rule.
    fn true_attachment(&self, f: u32) -> Rc<Vec<Path>> {
        if self.cfg.attachment == AttachmentRule::Sets {
            self.attachment_sets(f, true)
        } else {
            self.attachment_of(f, true)
        }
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
            let pre = self.prefix_for(self.m.scope[p], cur).unwrap_or(0);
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

    /// The exiting visit of `lp` that the history of `anchors` passes through,
    /// within the deepest visit on `s` that encloses `lp`.
    fn exit_scope(&mut self, lp: usize, s: u32, anchors: &[u32]) -> Result<u32, R> {
        let v = self.deepest_enclosing(s, lp);
        let top = self.it.path(v).last().map(|x| x.0);
        let chain = self.loop_chain(top, lp);
        let h = self.history(anchors, v);
        let mut cur = v;
        for &li in &chain {
            let exits = self.exit_visits(li, cur, &h, anchors);
            match exits.len() {
                0 => return Err(R::Missing),
                1 => cur = exits[0],
                _ => {
                    let ev: Vec<String> = exits.iter().map(|e| self.render_scope(*e)).collect();
                    self.scratch.push(format!(
                        "rule3-nonunique: history leaves {} more than once within {}: {ev:?}",
                        self.m.nodes[self.m.loops[li].entry].name,
                        self.render_scope(cur)
                    ));
                    return Err(R::Ambiguous);
                }
            }
        }
        Ok(cur)
    }

    /// §5.4 rule 3 for a per-visit producer (revision 5): its Activation whose
    /// attachment passes through the exiting visit of each loop that
    /// distinguishes its admissions.
    fn rule3_sets(&mut self, st: &St, p: usize, s: u32, anchors: &[u32]) -> R {
        let loops: Vec<usize> = {
            let all = &self.m.side_exits[p];
            all.iter()
                .copied()
                .filter(|&l| !all.iter().any(|&o| o != l && self.m.loop_encloses(l, o)))
                .collect()
        };
        let mut wants = vec![];
        for &lp in &loops {
            match self.exit_scope(lp, s, anchors) {
                Ok(w) => wants.push(self.it.path(w).to_vec()),
                Err(r) => return r,
            }
        }
        let pre = match self.prefix_for(self.m.scope[p], s) {
            Some(pre) => pre,
            None => {
                let w = self.it.scope(wants[0].clone());
                self.prefix_for(self.m.scope[p], w).unwrap_or(0)
            }
        };
        let fs: Vec<u32> = self
            .facts_at(st, p, pre)
            .into_iter()
            .filter(|&f| {
                let att = self.attachment(f);
                wants.iter().all(|w| att.iter().any(|q| q.starts_with(w)))
            })
            .collect();
        let name = self.m.nodes[p].name.clone();
        self.pick(fs, || name.clone())
    }

    fn rule3(&mut self, st: &St, p: usize, s: u32, anchors: &[u32], side: bool) -> R {
        if side && self.cfg.attachment == AttachmentRule::Sets {
            if anchors.len() > 1 {
                let mut found = BTreeSet::new();
                for &a in anchors {
                    match self.rule3_sets(st, p, s, &[a]) {
                        R::Found(f) => {
                            found.insert(f);
                        }
                        R::Ambiguous => return R::Ambiguous,
                        R::Missing => {}
                    }
                }
                return match found.len() {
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
                };
            }
            return self.rule3_sets(st, p, s, anchors);
        }
        let lp = if side {
            self.m.side_loop[p].expect("a side branch exits a loop")
        } else {
            self.m.scope[p].expect("rule 3 needs a loop context")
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

    /// The causal predecessors of a fact (§5.4 revision 8): its admission
    /// anchors, the facts an Activation resolved as inputs or state, and the
    /// members a cohort result counted.
    fn preds(&self, st: &St, g: u32) -> Vec<u32> {
        let k = self.it.key(g);
        let mut v = k.anchor.clone();
        match k.kind {
            FKind::Act => {
                if let Some(a) = st.acts.get(&g) {
                    for val in a.inputs.iter().chain(&a.states) {
                        if let Val::Fact(f) = val {
                            v.push(*f);
                        }
                    }
                    // A proven non-selection is causal evidence too. It
                    // survives without creating a fictitious Activation.
                    for proof in a.guards.iter().flatten() {
                        v.push(proof.classifier);
                    }
                }
            }
            FKind::Cohort => {
                let coh = self.m.nodes[k.node].cohort.as_ref().unwrap();
                let template = coh
                    .site
                    .map(|s| self.m.nodes[s].site.as_ref().unwrap().template);
                for &f in st.facts.keys() {
                    let kk = self.it.key(f);
                    if kk.kind == FKind::Act
                        && kk.anchor == k.anchor
                        && (Some(kk.node) == template
                            || (coh.members.contains(&kk.node) && kk.scope == k.scope))
                    {
                        v.push(f);
                    }
                }
            }
            FKind::Exh | FKind::Stop => {}
        }
        v
    }

    /// Every fact behind `anchors` in the recorded causal graph (anchors,
    /// resolved inputs and state, counted members), with no bound. Used by
    /// revision 8.2's property 4 as "ran upstream of the reader".
    #[must_use]
    pub fn causal_closure(&self, st: &St, anchors: &[u32]) -> BTreeSet<u32> {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<u32> = anchors.to_vec();
        while let Some(g) = stack.pop() {
            if seen.insert(g) {
                stack.extend(self.preds(st, g));
            }
        }
        seen
    }

    /// §5.4 revision 8, the bounded causal walk: the first Activation of `p`
    /// found walking back from `anchors` through `preds`, never entering an
    /// earlier visit of a loop that encloses the reader's own loop (the
    /// reader lives in scope `s`).
    pub fn walk(&mut self, st: &St, p: usize, s: u32, anchors: &[u32]) -> R {
        let path = self.it.path(s).to_vec();
        // Revision 2's unscoped history (finding M2), as a walk: no bound.
        let bound = if self.cfg.history == HistoryRule::Rev2Unscoped {
            vec![]
        } else {
            path[..path.len().saturating_sub(1)].to_vec()
        };
        let allowed = |e: &Self, g: u32| e.path_of(g).iter().zip(&bound).all(|(a, b)| a == b);
        let mut seen = BTreeSet::new();
        let mut hits = BTreeSet::new();
        let mut stack: Vec<u32> = anchors.to_vec();
        while let Some(g) = stack.pop() {
            if !allowed(self, g) || !seen.insert(g) {
                continue;
            }
            if self.is_node_fact(g, p) {
                hits.insert(g);
                // Revision 8.1 as worded: every `P` in the history, not only
                // the first one met on each path.
                if self.cfg.walk_first != WalkFirst::Latest {
                    continue;
                }
            }
            stack.extend(self.preds(st, g));
        }
        if self.cfg.walk_first != WalkFirst::PerPath && hits.len() > 1 {
            // Drop every hit that is a causal ancestor of another hit.
            let mut older = BTreeSet::new();
            for &h in &hits {
                let mut seen = BTreeSet::new();
                let mut stack = self.preds(st, h);
                while let Some(g) = stack.pop() {
                    if !allowed(self, g) || !seen.insert(g) {
                        continue;
                    }
                    if hits.contains(&g) {
                        older.insert(g);
                    }
                    stack.extend(self.preds(st, g));
                }
            }
            hits.retain(|h| !older.contains(h));
        }
        if self.cfg.walk_previous_bound {
            // Finding U1's refinement: a fact of a producer inside loop `l`
            // counts only from the newest visit of `l` the walk entered, or,
            // when the reader is inside `l` too, from the reader's visit of
            // `l` or the one before it. An older hit is no hit.
            let chain = self.m.enclosing(self.m.scope[p]);
            hits.retain(|&h| {
                let hp = self.path_of(h).to_vec();
                chain.iter().all(|&l| {
                    let Some(pos) = hp.iter().position(|x| x.0 == l) else {
                        return true;
                    };
                    if path.get(pos).is_some_and(|x| x.0 == l) {
                        return hp[pos].1 + 1 >= path[pos].1;
                    }
                    let newest = seen
                        .iter()
                        .filter_map(|&g| {
                            let gp = self.path_of(g);
                            (gp.len() > pos && gp[..pos] == hp[..pos] && gp[pos].0 == l)
                                .then(|| gp[pos].1)
                        })
                        .max();
                    newest.is_none_or(|nw| hp[pos].1 == nw)
                })
            });
        }
        let v: Vec<u32> = hits.into_iter().collect();
        if v.len() > 1 {
            let fs: Vec<String> = v.iter().map(|f| self.describe(*f)).collect();
            self.scratch.push(format!(
                "walk-nonunique: {} has {} first hits {fs:?}",
                self.m.nodes[p].name,
                v.len()
            ));
            return R::Ambiguous;
        }
        v.first().map_or(R::Missing, |&f| R::Found(f))
    }

    /// `P`'s fact in a given visit, when `P` may be nested deeper in it.
    pub fn lookup_in_visit(&mut self, st: &St, p: usize, visit: u32, anchors: &[u32]) -> R {
        let lv = self.it.path(visit).last().map(|x| x.0);
        let name = self.m.nodes[p].name.clone();
        if self.m.scope[p] == lv {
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
                let chain = self.loop_chain(lv, self.m.scope[p].unwrap());
                self.descend(st, p, visit, &chain, anchors, false)
            }
        }
    }

    /// §5.4 rules 1–3 (and 5) for a requirement on producer `p` of a consumer
    /// admitted in scope `s` with `anchors`.
    /// `back` names the loop whose previous visit a previous-visit input
    /// reads (`InputC::be_loop`); revisions 3–7 have only entries' inputs,
    /// whose loop is the last one on `s`.
    pub fn resolve(
        &mut self,
        st: &St,
        p: usize,
        s: u32,
        anchors: &[u32],
        back: Option<usize>,
    ) -> R {
        if self.cfg.resolution == ResolutionRule::Walk {
            return self.walk(st, p, s, anchors);
        }
        if let Some(l) = back {
            if self.cfg.history == HistoryRule::Rev2Unscoped {
                return self.latest_in_history(st, p, anchors);
            }
            let path = self.it.path(s).to_vec();
            let Some(pos) = path.iter().position(|(ll, _)| *ll == l) else {
                return R::Missing;
            };
            let n = path[pos].1;
            if n <= 1 {
                return R::Missing;
            }
            let parent = self.it.scope(path[..pos].to_vec());
            let mut prev = path[..pos].to_vec();
            prev.push((l, n - 1));
            let prev = self.it.scope(prev);
            // Descend from where the history leaves visit n−1: the anchors
            // themselves for an entry; for a non-entry member (revision 8),
            // the facts of visit n−1 that a later fact on its history is
            // anchored on.
            let h = self.history(anchors, parent);
            let mut bnd: Vec<u32> = h
                .iter()
                .copied()
                .filter(|&f| self.starts(self.scope_of(f), prev))
                .filter(|&f| {
                    anchors.contains(&f)
                        || h.iter().any(|&g| {
                            !self.starts(self.scope_of(g), prev)
                                && self.it.key(g).anchor.contains(&f)
                        })
                })
                .collect();
            bnd.sort_unstable();
            bnd.dedup();
            return self.lookup_in_visit(st, p, prev, &bnd);
        }
        if self.cfg.side_branches_rule3
            && self.m.side[p]
            && self.cfg.history == HistoryRule::Rev3Scoped
        {
            return self.rule3(st, p, s, anchors, true);
        }
        if let Some(pre) = self.prefix_for(self.m.scope[p], s) {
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
        back: Option<usize>,
        s: u32,
        anchors: &[u32],
        states: &[Val],
        key: u32,
    ) -> V {
        match src {
            SrcC::External => V::Present(Val::External),
            SrcC::Item => V::Present(Val::Item(key)),
            SrcC::Slot(p, slot) | SrcC::Evidence(p, slot) => {
                match self.resolve(st, *p, s, anchors, back) {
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
            SrcC::Disp(p) => match self.resolve(st, *p, s, anchors, back) {
                R::Found(f) if Self::settled(st, f) => V::Present(Val::Fact(f)),
                R::Found(_) => V::Pending,
                _ => V::Absent,
            },
            SrcC::State(e, k) => {
                if *e == x {
                    return V::Present(states[*k].clone());
                }
                match self.resolve(st, *e, s, anchors, None) {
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
                match self.resolve(st, *e, s, anchors, None) {
                    R::Found(f) => V::Present(Val::Iter(self.ordinal(self.scope_of(f)))),
                    _ => V::Absent,
                }
            }
            SrcC::IterMax(e) => {
                V::Present(Val::Iter(self.budgets[self.m.nodes[*e].entry_of.unwrap()]))
            }
        }
    }

    /// Verify the committed, occurrence-bound guard evidence using only the
    /// pinned definition and the authoritative fact closure of this state.
    /// It deliberately does not invent skipped Activations, inspect CAS by
    /// producer name, or recompute an admission using wall-clock order.
    ///
    /// The fact-level spike has no physical RecordRegistry or lineage cuts;
    /// production must additionally verify the selected continuation cut.
    pub fn verify_guard_proofs(&mut self, st: &St) -> Vec<String> {
        let mut errors = Vec::new();
        for (&reader, a) in &st.acts {
            let reader_key = self.it.key(reader).clone();
            let node = &self.m.nodes[reader_key.node];
            let inputs = node.inputs.clone();
            if !inputs.iter().any(|inp| inp.selected_by.is_some()) {
                continue;
            }
            if a.inputs.len() != inputs.len() || a.guards.len() != inputs.len() {
                errors.push(format!(
                    "{}: malformed pinned input/guard lengths",
                    self.describe(reader)
                ));
                continue;
            }
            for (i, inp) in inputs.iter().enumerate() {
                let Some(AtomC::Outcome(classifier, label)) = &inp.selected_by else {
                    if a.guards[i].is_some() {
                        errors.push(format!(
                            "{}: unexpected proof at input {i}",
                            self.describe(reader)
                        ));
                    }
                    continue;
                };
                let Some(proof) = &a.guards[i] else {
                    errors.push(format!(
                        "{}: missing proof at input {i}",
                        self.describe(reader)
                    ));
                    continue;
                };
                let Some(fact_key) = self.it.facts.get(proof.classifier as usize).cloned() else {
                    errors.push(format!(
                        "{}: proof references unknown fact at input {i}",
                        self.describe(reader)
                    ));
                    continue;
                };
                let scope = self.prefix_for(self.m.scope[*classifier], reader_key.scope);
                if fact_key.node != *classifier || scope != Some(fact_key.scope) {
                    errors.push(format!(
                        "{}: wrong classifier/visit at input {i}",
                        self.describe(reader)
                    ));
                    continue;
                }
                let Some(classifier_fs) = st.facts.get(&proof.classifier) else {
                    errors.push(format!(
                        "{}: classifier proof missing from record closure at input {i}",
                        self.describe(reader)
                    ));
                    continue;
                };
                let Some(classified) = self.spec(proof.classifier, classifier_fs) else {
                    errors.push(format!(
                        "{}: classifier not settled at input {i}",
                        self.describe(reader)
                    ));
                    continue;
                };
                if classified.disp != Disp::Resolved {
                    errors.push(format!(
                        "{}: classifier not resolved at input {i}",
                        self.describe(reader)
                    ));
                    continue;
                }
                let is_selected = classified.has_outcome(label);
                if is_selected != proof.selected {
                    errors.push(format!(
                        "{}: incorrect membership proof at input {i}",
                        self.describe(reader)
                    ));
                }
                match (&a.inputs[i], is_selected) {
                    (Val::Absent, false) => {}
                    (Val::Fact(source), true) => {
                        let Some(src_key) = self.it.facts.get(*source as usize).cloned() else {
                            errors.push(format!(
                                "{}: selected source fact invalid at input {i}",
                                self.describe(reader)
                            ));
                            continue;
                        };
                        let producer = inp.src.producer();
                        let source_scope = producer
                            .and_then(|p| self.prefix_for(self.m.scope[p], reader_key.scope));
                        if producer != Some(src_key.node) || source_scope != Some(src_key.scope) {
                            errors.push(format!(
                                "{}: selected source from wrong occurrence at input {i}",
                                self.describe(reader)
                            ));
                            continue;
                        }
                        let valid = st
                            .facts
                            .get(source)
                            .and_then(|fs| self.spec(*source, fs))
                            .is_some_and(|sp| match &inp.src {
                                SrcC::Slot(_, slot) => {
                                    sp.disp == Disp::Resolved && sp.slots.contains(slot)
                                }
                                SrcC::Disp(_) => true,
                                _ => false,
                            });
                        if !valid {
                            errors.push(format!(
                                "{}: selected source lacks authoritative value at input {i}",
                                self.describe(reader)
                            ));
                        }
                    }
                    _ => errors.push(format!(
                        "{}: selected/absent input disagrees with proof at input {i}",
                        self.describe(reader)
                    )),
                }
            }
        }
        errors
    }

    /// Resolve a producer strictly within the reader's current visit (or
    /// its owning ancestor scope). Unlike the bounded historical walk this
    /// never searches a previous visit, so a gate's explicit "not selected"
    /// cannot be replaced by stale output.
    fn current_occurrence(&mut self, st: &St, p: usize, scope: u32) -> R {
        let Some(local_scope) = self.prefix_for(self.m.scope[p], scope) else {
            return R::Missing;
        };
        let v = self.facts_at(st, p, local_scope);
        let name = self.m.nodes[p].name.clone();
        self.pick(v, || name.clone())
    }

    fn atom_holds(a: &AtomC, sp: &ResultSpec) -> bool {
        match a {
            AtomC::Outcome(_, o) => sp.has_outcome(o),
            AtomC::OutcomeAny(_, labels) => labels.iter().any(|o| sp.has_outcome(o)),
            AtomC::Disp(_, d, det) => {
                sp.disp == *d && det.as_ref().is_none_or(|x| sp.detail.as_ref() == Some(x))
            }
            AtomC::Resolved(_) => sp.disp == Disp::Resolved,
            AtomC::Exhausted(_) => true,
        }
    }

    /// Candidate frontier facts of node `p` for evaluation scope `s`.
    /// Pending facts may anchor a generic CAS projection consumer. Ordinary
    /// output and outcome dependencies still require terminal settlement.
    fn candidates(&mut self, st: &St, p: usize, s: u32, permit_pending: bool) -> Vec<u32> {
        let v = if let Some(pre) = self.prefix_for(self.m.scope[p], s) {
            self.facts_at(st, p, pre)
        } else {
            let v = self.deepest_enclosing(s, self.m.scope[p].unwrap());
            self.facts_under(st, p, v)
        };
        v.into_iter()
            .filter(|&f| permit_pending || Self::settled(st, f))
            .collect()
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
                match self.resolve(st, p, s, anchors, None) {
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
            let cands: Vec<Vec<u32>> = alt
                .dp
                .iter()
                .map(|&p| self.candidates(st, p, s, false))
                .collect();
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
        let ctx = self.m.scope[x];
        for (i, &a) in anchors.iter().enumerate() {
            for &b in &anchors[i + 1..] {
                let pa = self.true_attachment(a);
                let pb = self.true_attachment(b);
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

    /// The visits of loop `l` (at depth `i`, within the visit `pre` of its
    /// parent) that fact `f` came out of: `f`'s own visit if it lies inside
    /// `l`, or else, walking its anchors, the first visits of `l` they lie in.
    fn origin_visits(&self, f: u32, i: usize, l: usize, pre: &[(usize, u32)]) -> BTreeSet<Path> {
        let mut out = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut stack = vec![f];
        while let Some(g) = stack.pop() {
            if !seen.insert(g) {
                continue;
            }
            let gp = self.path_of(g);
            if !gp.starts_with(pre) {
                continue;
            }
            if gp.len() > i && gp[i].0 == l {
                out.insert(gp[..=i].to_vec());
                continue;
            }
            stack.extend(self.it.key(g).anchor.iter().copied());
        }
        out
    }

    /// Exploration's witness for revision 6's §5.4 rule 5: consumer `x`,
    /// admitted in visit path `s`, consumes a fact (an anchor or a resolved
    /// input) that came out of a *different* visit of a loop on `s`. A loop
    /// entry's own loop is skipped: its `again` anchors and back-edge inputs
    /// come from the previous visit by design.
    fn cross_visit(&mut self, x: usize, s: u32, facts: &[u32]) {
        let path = self.it.path(s).to_vec();
        let upto = if self.m.nodes[x].entry_of.is_some() {
            path.len().saturating_sub(1)
        } else {
            path.len()
        };
        for i in 0..upto {
            let l = path[i].0;
            for &f in facts {
                for v in self.origin_visits(f, i, l, &path[..i]) {
                    if v[..] != path[..=i] {
                        self.scratch.push(format!(
                            "cross-visit-join: {} in {} consumes {} from {}",
                            self.m.nodes[x].name,
                            self.render_path(&path),
                            self.describe(f),
                            self.render_path(&v)
                        ));
                    }
                }
            }
        }
    }

    // ── admission (§4.4, §5.3) ──────────────────────────────────────────

    /// Rule 0 of the case rules (an input naming a frontier producer is the
    /// anchor fact). Under the walk it is a consequence, not a shortcut.
    fn cases_anchor_rule(&self) -> bool {
        self.cfg.frontier_inputs_use_anchor && self.cfg.resolution == ResolutionRule::Cases
    }

    fn render_vals(&self, v: &[Val]) -> Vec<String> {
        v.iter()
            .map(|x| match x {
                Val::Fact(f) => self.describe(*f),
                other => format!("{other:?}"),
            })
            .collect()
    }

    /// The shadow rules, when they differ from the configured ones.
    fn shadow_rules(&self) -> Option<(ResolutionRule, WalkFirst)> {
        let r = (
            self.shadow.unwrap_or(self.cfg.resolution),
            self.shadow_first.unwrap_or(self.cfg.walk_first),
        );
        (r != (self.cfg.resolution, self.cfg.walk_first)).then_some(r)
    }

    /// Phase 0.5: compare one pinned resolution under the shadow rule.
    fn shadow_diff(
        &mut self,
        what: &str,
        a: Option<(&[Val], &[Val])>,
        b: Option<(&[Val], &[Val])>,
    ) {
        self.shadow_checks += 1;
        if a == b {
            return;
        }
        let show = |e: &Self, x: Option<(&[Val], &[Val])>| {
            x.map_or("not admitted".to_string(), |(i, s)| {
                format!(
                    "inputs {:?} states {:?}",
                    e.render_vals(i),
                    e.render_vals(s)
                )
            })
        };
        let (rule, first) = self.shadow_rules().expect("a shadow rule differs");
        let (mine, other) = if self.shadow_first.is_some() {
            (format!("{:?}", self.cfg.walk_first), format!("{first:?}"))
        } else {
            (format!("{:?}", self.cfg.resolution), format!("{rule:?}"))
        };
        let msg = format!(
            "resolution-diff: {what}: {mine} gives {}, {other} gives {}",
            show(self, a),
            show(self, b)
        );
        self.scratch.push(msg);
    }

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
        let primary = self.evaluate_rule(st, x, adm, alt, combo, s_eval, s_new);
        if let Some((rule, first)) = self.shadow_rules() {
            let saved = std::mem::take(&mut self.scratch);
            let keep = (self.cfg.resolution, self.cfg.walk_first);
            (self.cfg.resolution, self.cfg.walk_first) = (rule, first);
            let other = self.evaluate_rule(st, x, adm, alt, combo, s_eval, s_new);
            (self.cfg.resolution, self.cfg.walk_first) = keep;
            self.scratch = saved;
            let what = format!("{} in {}", self.m.nodes[x].name, self.render_scope(s_new));
            self.shadow_diff(
                &what,
                primary.as_ref().map(|a| (&a.inputs[..], &a.states[..])),
                other.as_ref().map(|a| (&a.inputs[..], &a.states[..])),
            );
        }
        primary
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_rule(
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
            let l = self.m.scope[x].unwrap();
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
        let computed = self.cfg.scope == ScopeRule::Computed;
        if computed {
            self.cross_visit(x, s_new, &anchors);
        } else {
            self.cross_attachment(x, &anchors);
        }
        let node = &self.m.nodes[x];
        let mut states = vec![];
        for stc in &node.states.clone() {
            let v = match adm {
                Adm::Visit1 | Adm::When => {
                    self.resolve_src(st, x, &stc.initial, None, s_new, &anchors, &[], 0)
                }
                Adm::Again => match &stc.previous {
                    SrcC::Slot(p, slot) => match if stc.projection {
                        // Explicit 'previous' is the **immediately preceding**
                        // visit of this entry, never an unbounded/latest walk
                        // that might silently skip an omitted visit.
                        self.lookup_in_visit(st, *p, s_eval, &anchors)
                    } else if self.cfg.resolution == ResolutionRule::Walk {
                        self.walk(st, *p, s_new, &anchors)
                    } else {
                        self.lookup_in_visit(st, *p, s_eval, &anchors)
                    } {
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
                    other => self.resolve_src(st, x, other, None, s_new, &anchors, &[], 0),
                },
            };
            match v {
                V::Present(v) => states.push(v),
                _ => return None,
            }
        }
        // §4.9 item 2: a site requires its collection slot. A producer that
        // resolved without it admits no Expansion, member, or Gather.
        if let Some(collection) = self.m.nodes[x]
            .site
            .as_ref()
            .map(|sc| sc.collection.clone())
        {
            let v = self.resolve_src(st, x, &collection, None, s_new, &anchors, &[], 0);
            if !matches!(v, V::Present(_)) {
                return None;
            }
        }
        let mut inputs = vec![];
        let mut guards = vec![];
        for (i, inp) in self.m.nodes[x].inputs.clone().iter().enumerate() {
            if let Some(AtomC::Outcome(gate, label)) = &inp.selected_by {
                // Classification itself must be resolved and completed.
                // A failed classification is not a negative outcome set.
                let R::Found(gate_fact) = self.current_occurrence(st, *gate, s_new) else {
                    return None;
                };
                let Some(fs) = st.facts.get(&gate_fact) else {
                    return None;
                };
                let Some(result) = self.spec(gate_fact, fs) else {
                    return None;
                };
                if result.disp != Disp::Resolved {
                    return None;
                }
                let selected = result.has_outcome(label);
                guards.push(Some(GuardProof {
                    classifier: gate_fact,
                    selected,
                }));
                if !selected {
                    inputs.push(Val::Absent);
                    continue;
                }
                // Selected producers are mandatory **in this occurrence**.
                // A failed, pending, absent or slotless producer cannot fall
                // back to a prior iteration. An unselected source above
                // records an explicit absent input and its negative basis.
                let Some(p) = inp.src.producer() else {
                    return None;
                };
                let R::Found(f) = self.current_occurrence(st, p, s_new) else {
                    return None;
                };
                let Some(fs) = st.facts.get(&f) else {
                    return None;
                };
                let Some(sp) = self.spec(f, fs) else {
                    return None;
                };
                let present = match &inp.src {
                    SrcC::Slot(_, slot) => sp.disp == Disp::Resolved && sp.slots.contains(slot),
                    SrcC::Disp(_) => true,
                    SrcC::State(_, k) => self.m.nodes[p].states[*k].projection,
                    _ => false,
                };
                if !present {
                    return None;
                }
                inputs.push(Val::Fact(f));
                continue;
            }
            guards.push(None);
            let anchored = match &inp.src {
                SrcC::Slot(p, slot) | SrcC::Evidence(p, slot)
                    if self.cases_anchor_rule() && !inp.back_edge =>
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
                SrcC::Disp(p) if self.cases_anchor_rule() && !inp.back_edge => alt
                    .frontier
                    .iter()
                    .position(|q| q == p)
                    .map(|k| V::Present(Val::Fact(combo[k]))),
                _ => None,
            };
            let v = match anchored {
                Some(v) => v,
                None => {
                    let back = if inp.back_edge { inp.be_loop } else { None };
                    self.resolve_src(st, x, &inp.src, back, s_new, &anchors, &states, 0)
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
        if computed {
            let read: Vec<u32> = inputs
                .iter()
                .zip(&self.m.nodes[x].inputs)
                .filter(|(_, inp)| !inp.back_edge && !matches!(inp.src, SrcC::State(..)))
                .filter_map(|(v, _)| match v {
                    Val::Fact(f) => Some(*f),
                    _ => None,
                })
                .collect();
            self.cross_visit(x, s_new, &read);
        }
        Some(Act {
            alt: 0,
            again: adm == Adm::Again,
            inputs,
            guards,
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
            .map(|&p| {
                let projected = self.m.pending_projection_requirement(x, &alt, p);
                self.candidates(st, p, s_eval, projected)
            })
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
                cont: self.kc(st),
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
            // A `LoopVisitKey` carries no attachment, so a loop entry is one
            // per visit whatever its class.
            let is_entry = self.m.nodes[x].entry_of.is_some();
            let by_attachment = !is_entry
                && match self.cfg.admission_identity {
                    AdmissionIdentity::Attachment => true,
                    AdmissionIdentity::Scope => false,
                    AdmissionIdentity::ByClass => self.m.per_visit[x],
                };
            let by_attachment = by_attachment
                || (is_entry
                    && self.cfg.admission_identity == AdmissionIdentity::Attachment
                    && self.cfg.attachment != AttachmentRule::Sets);
            let mine = by_attachment.then(|| self.attachment(id));
            let others: Vec<u32> = self
                .facts_at(st, x, s_new)
                .into_iter()
                .filter(|&f| {
                    f != id
                        && self.it.key(f).kind == FKind::Act
                        && mine.as_ref().is_none_or(|a| self.attachment(f) == *a)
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
                let att = if self.cfg.attachment == AttachmentRule::None {
                    String::new()
                } else {
                    format!(" (attachment {})", self.render_attachment(id))
                };
                st.viol.insert(format!(
                    "multi-admission: {} admitted {} times in scope {}{att}",
                    self.m.nodes[x].name,
                    others.len() + 1,
                    self.render_scope(s_new),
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
                for s in self.visit_scopes(st, self.m.scope[x]) {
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
                FS::Settled(r)
                    if *r < SITE_FAILED
                        && self.m.nodes[self.it.key(*f).node].kind == Kind::Site =>
                {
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
                    cont: self.kc(st),
                };
                let id = self.it.fact(key);
                if st.facts.contains_key(&id) {
                    continue;
                }
                let primary = self.template_inputs(st, t, scope, sf, i);
                if let Some((rule, first)) = self.shadow_rules() {
                    let saved = std::mem::take(&mut self.scratch);
                    let keep = (self.cfg.resolution, self.cfg.walk_first);
                    (self.cfg.resolution, self.cfg.walk_first) = (rule, first);
                    let other = self.template_inputs(st, t, scope, sf, i);
                    (self.cfg.resolution, self.cfg.walk_first) = keep;
                    self.scratch = saved;
                    let what = format!("{} in {}", self.describe(id), self.render_scope(scope));
                    self.shadow_diff(
                        &what,
                        primary.as_ref().map(|v| (&v[..], &[][..])),
                        other.as_ref().map(|v| (&v[..], &[][..])),
                    );
                    for v in self.scratch.drain(..) {
                        st.viol.insert(v);
                    }
                }
                let Some(inputs) = primary else {
                    self.scratch.clear();
                    continue;
                };
                if self.cfg.scope == ScopeRule::Computed {
                    let read: Vec<u32> = inputs
                        .iter()
                        .zip(&self.m.nodes[t].inputs)
                        .filter(|(_, inp)| !matches!(inp.src, SrcC::State(..)))
                        .filter_map(|(v, _)| match v {
                            Val::Fact(f) => Some(*f),
                            _ => None,
                        })
                        .collect();
                    self.scratch.clear();
                    self.cross_visit(t, scope, &read);
                    for v in self.scratch.drain(..) {
                        st.viol.insert(v);
                    }
                }
                self.scratch.clear();
                st.facts.insert(id, FS::Pending(UNSET));
                st.acts.insert(
                    id,
                    Act {
                        alt: 0,
                        again: false,
                        guards: vec![None; inputs.len()],
                        inputs,
                        states: vec![],
                    },
                );
                changed = true;
            }
        }
        changed
    }

    /// A template member's inputs, through the site's anchor (§4.9 item 2).
    /// `None` while a non-optional requirement is unresolved: the member's
    /// Waking waits for it, as any admission does (§5.3).
    fn template_inputs(
        &mut self,
        st: &St,
        t: usize,
        scope: u32,
        sf: u32,
        i: u32,
    ) -> Option<Vec<Val>> {
        let mut inputs = vec![];
        let mut waiting = false;
        for inp in self.m.nodes[t].inputs.clone() {
            match self.resolve_src(st, t, &inp.src, None, scope, &[sf], &[], i) {
                V::Present(v) => inputs.push(v),
                V::Pending | V::Absent if !inp.optional => waiting = true,
                _ => inputs.push(Val::Absent),
            }
        }
        (!waiting).then_some(inputs)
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
                if *pop >= SITE_FAILED {
                    continue;
                }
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
            // One occurrence per common anchor (§4.8), so that a group whose
            // members are per-visit has one occurrence per attachment.
            let ctx = self.m.scope[coh.members[0]];
            for s in self.visit_scopes(st, ctx) {
                let per: Vec<Vec<u32>> = coh
                    .members
                    .iter()
                    .map(|&mm| self.facts_at(st, mm, s))
                    .collect();
                if per.iter().any(Vec::is_empty) {
                    continue;
                }
                for &f0 in &per[0] {
                    let anc = self.it.key(f0).anchor.clone();
                    let members: Option<Vec<u32>> = per
                        .iter()
                        .map(|v| v.iter().copied().find(|&f| self.it.key(f).anchor == anc))
                        .collect();
                    if let Some(members) = members {
                        out.push((s, anc, members, coh.members.len() as u64));
                    }
                }
            }
        }
        out
    }

    fn member_labels(&self, st: &St, f: u32) -> Option<Vec<String>> {
        let fs = st.facts.get(&f)?;
        self.spec(f, fs).map(ResultSpec::member_labels)
    }

    fn cohorts(&mut self, st: &mut St) -> bool {
        let mut changed = false;
        for g in 0..self.m.nodes.len() {
            if !matches!(self.m.nodes[g].kind, Kind::Group | Kind::Gather) {
                continue;
            }
            let coh = self.m.nodes[g].cohort.clone().unwrap();
            if coh.site.is_none() {
                let ctx = self.m.scope[coh.members[0]];
                for s in self.visit_scopes(st, ctx) {
                    let anchors: Vec<BTreeSet<Vec<u32>>> = coh
                        .members
                        .iter()
                        .map(|&mm| {
                            self.facts_at(st, mm, s)
                                .iter()
                                .map(|&f| self.it.key(f).anchor.clone())
                                .collect()
                        })
                        .collect();
                    let all_in = anchors.iter().all(|a| !a.is_empty());
                    if all_in && anchors.iter().any(|a| *a != anchors[0]) {
                        st.viol.insert(format!(
                            "group-members-not-co-admitted: {}",
                            self.m.nodes[g].name
                        ));
                    }
                }
            }
            for (s, anc, members, n) in self.occurrences(st, g) {
                let ck = FactKey {
                    kind: FKind::Cohort,
                    node: g,
                    scope: s,
                    anchor: anc.clone(),
                    key: 0,
                    cont: self.kc(st),
                };
                let cid = self.it.fact(ck);
                if st.facts.contains_key(&cid) {
                    continue;
                }
                let dup = st.facts.keys().any(|&f| {
                    let k = self.it.key(f);
                    f != cid
                        && k.kind == FKind::Cohort
                        && k.node == g
                        && k.scope == s
                        && k.anchor == anc
                });
                if dup {
                    st.viol.insert(format!(
                        "duplicate-record: {} recorded again under another continuation",
                        self.describe(cid)
                    ));
                }
                let sk = FactKey {
                    kind: FKind::Stop,
                    node: g,
                    scope: s,
                    anchor: anc.clone(),
                    key: 0,
                    cont: self.kc(st),
                };
                let sid = self.it.fact(sk);
                let settled: Vec<Vec<String>> = members
                    .iter()
                    .filter(|&&f| matches!(st.facts.get(&f), Some(FS::Settled(_))))
                    .filter_map(|&f| self.member_labels(st, f))
                    .collect();
                if let Some(ff) = &coh.fail_fast {
                    if !st.facts.contains_key(&sid) && stop_fires_members(ff, &settled, n) {
                        let dup = st.facts.keys().any(|&f| {
                            let k = self.it.key(f);
                            f != sid
                                && k.kind == FKind::Stop
                                && k.node == g
                                && k.scope == s
                                && k.anchor == anc
                        });
                        if dup {
                            st.viol.insert(format!(
                                "duplicate-record: {} GroupStop recorded again under another continuation",
                                self.describe(sid)
                            ));
                        }
                        st.facts.insert(sid, FS::Settled(0));
                        changed = true;
                    }
                }
                let complete = members.iter().all(|f| Self::settled(st, *f));
                if !complete {
                    continue;
                }
                let stopped = st.facts.contains_key(&sid);
                let results: Vec<Vec<String>> = members
                    .iter()
                    .filter_map(|&f| self.member_labels(st, f))
                    .collect();
                let res = if coh.outcomes.is_empty() {
                    0
                } else {
                    let set = evaluate_members(&coh.outcomes, &results, stopped);
                    coh.outcomes
                        .iter()
                        .enumerate()
                        .filter(|(_, (o, _))| set.contains(o))
                        .map(|(i, _)| 1u8 << i)
                        .sum()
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
                                || self.member_labels(st, f).is_some_and(|labels| {
                                    labels.iter().any(|label| stop_on.contains(label))
                                })
                        })
                        .collect();
                    st.bodies.insert(cid, body);
                }
                changed = true;
            }
        }
        changed
    }

    /// The record-key continuation for new facts (§5.5).
    fn kc(&self, st: &St) -> u8 {
        match self.cfg.continuation_keys {
            ContinuationKeys::Scope => 0,
            ContinuationKeys::Plain => st.cont,
        }
    }

    /// Members of an occurrence with a `GroupStop`. `any`: under any
    /// continuation's key (the ground truth); otherwise as the current
    /// coordinator looks it up, under its own key.
    fn stopped_members(&mut self, st: &St, any: bool) -> BTreeSet<u32> {
        let conts: Vec<u8> = if any {
            (0..=st.cont).collect()
        } else {
            vec![self.kc(st)]
        };
        let mut out = BTreeSet::new();
        for g in 0..self.m.nodes.len() {
            if self.m.nodes[g].kind != Kind::Group
                || self.m.nodes[g].cohort.as_ref().unwrap().fail_fast.is_none()
            {
                continue;
            }
            for (s, anc, members, _) in self.occurrences(st, g) {
                let hit = conts.iter().any(|&cont| {
                    let sk = FactKey {
                        kind: FKind::Stop,
                        node: g,
                        scope: s,
                        anchor: anc.clone(),
                        key: 0,
                        cont,
                    };
                    self.it
                        .lookup(&sk)
                        .is_some_and(|id| st.facts.contains_key(&id))
                });
                if hit {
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
                    let cands: Vec<Vec<u32>> = alt
                        .dp
                        .iter()
                        .map(|&p| self.candidates(st, p, s, false))
                        .collect();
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
                            cont: self.kc(st),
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
                .chain(
                    (SITE_FAILED..)
                        .take(self.table[node].len() - 1)
                        .map(FS::Settled),
                )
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

    /// Whether fail-fast members launch by an explicit event.
    fn explicit_launch(&self) -> bool {
        self.cfg.member_final == MemberFinal::LaunchOrCancel || self.env.crashes > 0
    }

    pub fn events(&mut self, st: &St) -> Vec<Ev> {
        let stopped = self.stopped_members(st, false);
        let explicit = self.explicit_launch();
        let lc = self.cfg.member_final == MemberFinal::LaunchOrCancel;
        let mut evs = vec![];
        let mut crashable = false;
        let dispatch = self.env.dispatch && self.cfg.launch != LaunchPoint::Serialized;
        let worker = self.cfg.launch == LaunchPoint::WorkerWaking;
        for (&f, fs) in &st.facts {
            if dispatch && self.fail_fast_member(f) {
                // Round 3, M2: dispatch, the worker's Waking, the runner.
                let stop = stopped.contains(&f);
                let claim = st.claims.get(&f).copied();
                let dispatched = st.dispatched.contains(&f);
                let waking = st.wakings.contains(&f);
                match fs {
                    FS::Pending(r) if *r != UNSET && !st.lost.contains(&f) => {
                        crashable = true;
                        if waking {
                            evs.push(Ev::Settle(f));
                            if stop {
                                evs.push(Ev::Cancel(f, true));
                            }
                            if st.held.contains(&f) {
                                evs.push(Ev::Lose(f));
                            }
                        } else if dispatched {
                            if !st.orphans.contains(&f) {
                                evs.push(Ev::Waking(f));
                            }
                            // Revision 7: launch is the Waking, so a member
                            // without one is "not launched" to the coordinator.
                            if worker && stop && claim.is_none() {
                                evs.push(Ev::Cancel(f, false));
                            }
                        } else if !stop {
                            evs.push(Ev::Launch(f));
                        } else if claim.is_none() {
                            evs.push(Ev::Cancel(f, false));
                        }
                    }
                    FS::Cancelled { .. } if worker && dispatched && !waking => {
                        // The worker records its Waking without checking.
                        evs.push(Ev::Waking(f));
                    }
                    _ => {}
                }
                continue;
            }
            if explicit && self.fail_fast_member(f) {
                let stop = stopped.contains(&f);
                let claim = st.claims.get(&f).copied();
                match fs {
                    FS::Pending(r) if *r != UNSET && !st.lost.contains(&f) => {
                        crashable = true;
                        match claim {
                            None => {
                                if lc {
                                    // Without crashes, an unclaimed member that
                                    // settles was launched. A stale
                                    // coordinator's launch after the stop is
                                    // explored only with concurrent claims;
                                    // otherwise it is fact-equivalent to a
                                    // launch before the stop. Revision 6: one
                                    // coordinator registers claims in order, so
                                    // it never launches after a `GroupStop`;
                                    // only a merged second coordinator can.
                                    let late_launch = self.cfg.claim_registration
                                        == ClaimRegistration::Racing
                                        || self.env.divergent;
                                    if self.env.crashes > 0 || (stop && self.env.divergent) {
                                        if !stop || late_launch {
                                            evs.push(Ev::Launch(f));
                                        }
                                    } else {
                                        evs.push(Ev::Settle(f));
                                    }
                                } else if !stop {
                                    // Revision 4: launch checks for a stop.
                                    evs.push(Ev::Launch(f));
                                }
                                if stop {
                                    evs.push(Ev::Cancel(f, false));
                                }
                            }
                            Some(Claim::Launch) => {
                                evs.push(Ev::Settle(f));
                                if stop {
                                    evs.push(Ev::Cancel(f, true));
                                    if lc && self.env.divergent && !st.conflicts.contains(&f) {
                                        evs.push(Ev::Diverge(f));
                                    }
                                }
                                if st.held.contains(&f) {
                                    evs.push(Ev::Lose(f));
                                }
                            }
                            Some(Claim::Cancel) => {}
                        }
                    }
                    FS::Cancelled { running, .. } => {
                        if lc && !running && self.env.divergent && !st.conflicts.contains(&f) {
                            evs.push(Ev::Diverge(f));
                        }
                        if st.recovered.contains(&f)
                            && !st.lost.contains(&f)
                            && st.writes.get(&f).copied().unwrap_or(0) < 2
                        {
                            evs.push(Ev::LateReport(f));
                        }
                    }
                    _ => {}
                }
                continue;
            }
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
        let open = self.env.crash_anywhere
            && st
                .facts
                .values()
                .any(|fs| matches!(fs, FS::Pending(r) if *r != UNSET));
        if (crashable || open) && st.crashes < self.env.crashes {
            evs.push(Ev::Crash);
        }
        evs
    }

    /// Record one final-record write for member `f`, checking §4.8's
    /// invariants: one writer, and no `cancelled` without a `GroupStop`.
    fn write_final(&self, s: &mut St, f: u32, rec: FS, stopped: &BTreeSet<u32>, who: &str) {
        let w = s.writes.entry(f).or_default();
        *w += 1;
        if *w > 1 {
            s.viol.insert(format!(
                "two-writers: {} final record written twice (second by {who})",
                self.describe(f)
            ));
        }
        if matches!(rec, FS::Cancelled { .. }) && !stopped.contains(&f) {
            s.viol.insert(format!(
                "cancel-without-stop: {} cancelled by {who} with no GroupStop",
                self.describe(f)
            ));
        }
        s.facts.insert(f, rec);
    }

    /// Register a claim on `f`'s launch-or-cancel key: the first one wins, and
    /// a different second one is recorded as a divergent claim with no effect.
    fn register(s: &mut St, f: u32, c: Claim) -> bool {
        match s.claims.get(&f) {
            None => {
                s.claims.insert(f, c);
                true
            }
            Some(&e) if e == c => true,
            Some(_) => {
                s.conflicts.insert(f);
                false
            }
        }
    }

    /// Apply an event and run the step, without branching.
    pub fn apply_raw(&mut self, st: &St, ev: Ev) -> St {
        let mut s = st.clone();
        let explicit = self.explicit_launch();
        let lc = self.cfg.member_final == MemberFinal::LaunchOrCancel;
        match ev {
            Ev::Settle(f) => {
                if let Some(FS::Pending(r)) = s.facts.get(&f).cloned() {
                    if explicit && self.fail_fast_member(f) {
                        if lc && !Self::register(&mut s, f, Claim::Launch) {
                            return s;
                        }
                        let stopped = self.stopped_members(&s, true);
                        self.write_final(&mut s, f, FS::Settled(r), &stopped, "runner");
                        if s.held.remove(&f) {
                            s.unheld.insert(f);
                        }
                    } else {
                        s.facts.insert(f, FS::Settled(r));
                    }
                }
            }
            Ev::Cancel(f, running) => {
                if let Some(FS::Pending(r)) = s.facts.get(&f).cloned() {
                    if explicit && self.fail_fast_member(f) {
                        if !running && lc && !Self::register(&mut s, f, Claim::Cancel) {
                            return s;
                        }
                        let stopped = self.stopped_members(&s, true);
                        let who = if running { "runner" } else { "coordinator" };
                        self.write_final(
                            &mut s,
                            f,
                            FS::Cancelled { running, res: r },
                            &stopped,
                            who,
                        );
                        if s.held.remove(&f) {
                            s.unheld.insert(f);
                        }
                    } else {
                        s.facts.insert(f, FS::Cancelled { running, res: r });
                    }
                }
            }
            Ev::Launch(f) if self.env.dispatch && self.cfg.launch != LaunchPoint::Serialized => {
                // Dispatch to a worker. Revision 8 registers the launch claim
                // here, in the coordinator; revision 7 leaves it to the worker.
                s.dispatched.insert(f);
                if self.cfg.launch == LaunchPoint::Dispatch {
                    let ground = self.stopped_members(&s, true);
                    if Self::register(&mut s, f, Claim::Launch) && ground.contains(&f) {
                        s.viol.insert(format!(
                            "launch-after-stop: {} dispatched after its GroupStop",
                            self.describe(f)
                        ));
                    }
                }
            }
            Ev::Launch(f) => {
                let ground = self.stopped_members(&s, true);
                if ground.contains(&f) && !s.claims.contains_key(&f) && self.env.crash_anywhere {
                    s.viol.insert(format!(
                        "launch-after-stop: {} launched after its GroupStop",
                        self.describe(f)
                    ));
                }
                if lc {
                    Self::register(&mut s, f, Claim::Launch);
                } else {
                    s.claims.insert(f, Claim::Launch);
                }
            }
            Ev::Waking(f) => {
                let ground = self.stopped_members(&s, true);
                if self.cfg.launch == LaunchPoint::WorkerWaking {
                    // Revision 7 as landed: the worker's Waking is the launch
                    // claim, registered outside the coordinator's
                    // serialization and without a stop check.
                    let fresh = !s.claims.contains_key(&f);
                    let won = Self::register(&mut s, f, Claim::Launch);
                    s.wakings.insert(f);
                    if won && fresh && ground.contains(&f) {
                        s.viol.insert(format!(
                            "launch-after-stop: {} recorded its Waking after its GroupStop",
                            self.describe(f)
                        ));
                    }
                } else {
                    // Revision 8: the worker checks the coordinator's stop
                    // flag immediately before recording the Waking.
                    let seen = self.stopped_members(&s, false);
                    match s.facts.get(&f).cloned() {
                        Some(FS::Pending(r)) if seen.contains(&f) => {
                            let rec = FS::Cancelled {
                                running: false,
                                res: r,
                            };
                            self.write_final(&mut s, f, rec, &ground, "coordinator (pre-launch)");
                            s.prelaunch.insert(f);
                        }
                        _ => {
                            s.wakings.insert(f);
                        }
                    }
                }
            }
            Ev::Diverge(f) => {
                // The other claim than the effective one, by a concurrent
                // coordinator.
                let other = match s.claims.get(&f) {
                    Some(Claim::Launch) => Claim::Cancel,
                    _ => Claim::Launch,
                };
                Self::register(&mut s, f, other);
            }
            Ev::Lose(f) => {
                s.lost.insert(f);
            }
            Ev::LateReport(f) => {
                let stopped = self.stopped_members(&s, true);
                let keep = s.facts[&f].clone();
                self.write_final(&mut s, f, keep, &stopped, "runner (provenance only)");
            }
            Ev::Crash
                if matches!(
                    self.cfg.recovery,
                    Recovery::Fenced | Recovery::FencedDispatched
                ) =>
            {
                // Revision 8 (round 3, M1, Mo5). Resume mints a new
                // continuation; the coordinator, its workers and their
                // sandbox helpers are gone, so no runner reports again.
                s.crashes += 1;
                s.cont += 1;
                let seen = self.stopped_members(&s, false);
                let ground = self.stopped_members(&s, true);
                let pending: Vec<(u32, u8)> = s
                    .facts
                    .iter()
                    .filter_map(|(f, fs)| match fs {
                        FS::Pending(r) if *r != UNSET && self.fail_fast_member(*f) => {
                            Some((*f, *r))
                        }
                        _ => None,
                    })
                    .collect();
                for (f, r) in pending {
                    if !seen.contains(&f) {
                        // No GroupStop (as this coordinator sees it): the
                        // landed rules replay or re-dispatch the member.
                        continue;
                    }
                    let launched = s.claims.get(&f) == Some(&Claim::Launch);
                    let waking = if self.env.dispatch && self.cfg.launch != LaunchPoint::Serialized
                    {
                        s.wakings.contains(&f)
                    } else {
                        launched
                    };
                    if waking {
                        let rec = FS::Cancelled {
                            running: true,
                            res: r,
                        };
                        self.write_final(&mut s, f, rec, &ground, "recovery (fenced)");
                        s.fenced.insert(f);
                    } else if launched {
                        // Dispatched, no Waking: the launch claim won, and its
                        // worker died before recording anything.
                        if self.cfg.recovery == Recovery::FencedDispatched {
                            let rec = FS::Cancelled {
                                running: false,
                                res: r,
                            };
                            self.write_final(&mut s, f, rec, &ground, "recovery (dispatched)");
                            s.prelaunch.insert(f);
                        } else {
                            Self::register(&mut s, f, Claim::Cancel);
                            s.orphans.insert(f);
                        }
                    } else if Self::register(&mut s, f, Claim::Cancel) {
                        let rec = FS::Cancelled {
                            running: false,
                            res: r,
                        };
                        self.write_final(&mut s, f, rec, &ground, "recovery");
                    }
                }
            }
            Ev::Crash => {
                s.crashes += 1;
                s.cont += 1;
                let stopped = self.stopped_members(&s, false);
                let pending: Vec<(u32, u8)> = s
                    .facts
                    .iter()
                    .filter_map(|(f, fs)| match fs {
                        FS::Pending(r) if *r != UNSET && self.fail_fast_member(*f) => {
                            Some((*f, *r))
                        }
                        _ => None,
                    })
                    .collect();
                for (f, r) in pending {
                    let launched = s.claims.get(&f) == Some(&Claim::Launch);
                    let stop = stopped.contains(&f);
                    match self.cfg.recovery {
                        Recovery::Held => {
                            if launched {
                                s.held.insert(f);
                            } else if stop && Self::register(&mut s, f, Claim::Cancel) {
                                let rec = FS::Cancelled {
                                    running: false,
                                    res: r,
                                };
                                self.write_final(&mut s, f, rec, &stopped, "recovery");
                            }
                        }
                        Recovery::Fenced | Recovery::FencedDispatched => {
                            unreachable!("handled by the revision-8 crash arm")
                        }
                        Recovery::AfterStopOnly | Recovery::Unconditional => {
                            let cancel = stop || self.cfg.recovery == Recovery::Unconditional;
                            if cancel {
                                let rec = FS::Cancelled {
                                    running: launched,
                                    res: r,
                                };
                                self.write_final(&mut s, f, rec, &stopped, "recovery");
                                if launched {
                                    s.recovered.insert(f);
                                }
                            } else if launched {
                                s.held.insert(f);
                            }
                        }
                    }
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
