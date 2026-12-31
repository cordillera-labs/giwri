//! `giwri report`'s picture of one recorded run: a tree of its loops, their
//! visits, and the Activations and groups inside them.
//!
//! It is drawn from the runtime overlay `giwri graph <graph-instance>`
//! serializes, so it is a view and never a second source of truth. A finished
//! visit folds to one line saying what sent its loop round again, and only a
//! loop's latest visit is open, so the tree's height follows how deeply the
//! run is nested rather than how long it has gone on.
//!
//! An expansion's members fold the same way, one line for all that ended
//! alike, so a population of a thousand is as readable as one of three.
//!
//! A symbol or color stands for something GIWRI itself recorded: how an
//! Activation settled, that a result was the evidence for another visit, or
//! what class of leaf ended a branch. An outcome's name belongs to the
//! Ritual's author, so it is printed as written and decides nothing here.

use crate::awaken_command::OutcomeReport;
use crate::execute::PresentationPolicy;
use crate::verdict::{Standing, Verdict, reused_words, show_command, verdict};
use giwri_protocol::{
    OverlayActivation, OverlayBranch, OverlayCohort, OverlayExpansion, OverlayLeaf, OverlayVisit,
    RuntimeOverlay, StaticTopology,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const BOLD: &str = "\u{1b}[1m";
const DIM: &str = "\u{1b}[2m";
const RED: &str = "\u{1b}[31m";
const GREEN: &str = "\u{1b}[32m";
const YELLOW: &str = "\u{1b}[33m";

/// A symbol, as Unicode and as ASCII, and its color.
type Mark = (&'static str, &'static str, &'static str);

const LIVE: Mark = ("●", "*", YELLOW);
const FINISHED: Mark = ("✓", "+", GREEN);
const CANCELLED: Mark = ("⊘", "-", DIM);
const BROKEN: Mark = ("✗", "x", RED);
const UNDECIDED: Mark = ("?", "?", YELLOW);
const ROUND_AGAIN: Mark = ("↻", "<-", YELLOW);

/// The tree of every branch of `overlay`, under a headline.
pub(crate) fn render(
    topology: &StaticTopology,
    overlay: &RuntimeOverlay,
    policy: PresentationPolicy,
) -> String {
    let ranks = dataflow_ranks(topology);
    let name = policy.paint(BOLD, &topology.ritual);
    if let [branch] = overlay.branches.as_slice() {
        let tree = Tree::new(branch, &ranks, topology, policy);
        return format!("{name}  {}{}", standing(branch, policy), tree.body());
    }
    let mut text = format!("{name}  {} branches", overlay.branches.len());
    for branch in &overlay.branches {
        let tree = Tree::new(branch, &ranks, topology, policy);
        let _ = write!(
            text,
            "\n\n{}  {}{}",
            branch.leaf_continuation,
            standing(branch, policy),
            tree.body()
        );
    }
    text
}

/// The command that shows the first thing that went wrong in `overlay`.
pub(crate) fn where_to_look(overlay: &RuntimeOverlay) -> Option<String> {
    overlay
        .branches
        .iter()
        .find_map(|branch| show_command(&overlay.graph_instance, &branch.went_wrong))
}

/// One recorded run on one line, for `status` and `list runs`: the standing
/// its headline gives it, then its Ritual's name, then its identity. A run
/// with other than one branch has no standing of its own, so, as its headline
/// does, it says how many branches it has in that place.
pub(crate) fn listed(
    topology: &StaticTopology,
    overlay: &RuntimeOverlay,
    policy: PresentationPolicy,
) -> String {
    let summary = match overlay.branches.as_slice() {
        [branch] => standing(branch, policy),
        branches => format!("{} branches", branches.len()),
    };
    format!(
        "{summary}  {}  {}",
        policy.paint(BOLD, &topology.ritual),
        overlay.graph_instance
    )
}

/// A listed run whose recorded history cannot be read: its identity, with a
/// note where its standing would be.
pub(crate) fn unreadable(graph_instance: &str, policy: PresentationPolicy) -> String {
    format!(
        "{graph_instance}  {}",
        policy.paint(DIM, "(recorded history could not be read)")
    )
}

/// How one branch stands, counted as `report` counts it.
fn standing(branch: &OverlayBranch, policy: PresentationPolicy) -> String {
    let outcome = OutcomeReport::of_consumer(
        Vec::new(),
        branch.quiescent,
        branch.leaves.clone(),
        branch.unclaimed.clone(),
        branch.claimants.clone(),
        branch.went_wrong.clone(),
    );
    let Verdict { standing, words } = verdict(&outcome);
    // The tree below says what an open run is waiting for.
    let ((unicode, ascii, color), words) = match standing {
        _ if !outcome.quiescent => (LIVE, "in progress".to_owned()),
        Standing::Open => (LIVE, "running or interrupted".to_owned()),
        Standing::Unfinished => (UNDECIDED, "unfinished".to_owned()),
        Standing::Succeeded => (FINISHED, words),
        Standing::Failed | Standing::Partly | Standing::Finished => (BROKEN, words),
    };
    let symbol = policy.symbol(unicode, ascii);
    policy.paint(color, &format!("{symbol} {words}"))
}

/// Each node's depth along the forward edges: the order in which a visit's
/// nodes read, which no clock or completion order can change.
pub(crate) fn dataflow_ranks(topology: &StaticTopology) -> BTreeMap<&str, usize> {
    let mut ranks: BTreeMap<&str, usize> = topology
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), 0))
        .collect();
    // The forward edges are acyclic, so no path is longer than the node list.
    for _ in &topology.nodes {
        for edge in topology.edges.iter().filter(|edge| !edge.back_edge) {
            let after = ranks[edge.source.as_str()] + 1;
            let rank = ranks.entry(edge.target.as_str()).or_default();
            *rank = (*rank).max(after);
        }
    }
    ranks
}

/// One line and the lines beneath it.
struct Item {
    text: String,
    children: Vec<Self>,
}

/// A name with its outcomes, or with whatever else it ended as.
fn told(name: &str, outcomes: &[String], otherwise: &str) -> String {
    if !outcomes.is_empty() {
        format!("{name}: {}", outcomes.join(", "))
    } else if otherwise.is_empty() {
        name.to_owned()
    } else {
        format!("{name} {otherwise}")
    }
}

/// An Activation's outcomes, and its disposition unless it finished normally.
fn ending(activation: &OverlayActivation) -> (&[String], &str) {
    activation.result.as_ref().map_or((&[], ""), |result| {
        let disposition = match result.disposition.as_str() {
            "resolved" => "",
            other => other,
        };
        (result.outcomes.as_deref().unwrap_or_default(), disposition)
    })
}

/// How often an Activation was attempted, when that was more than once. An
/// ambiguous last attempt's replay goes past what the policy permits, so it
/// is not counted against it.
fn tries(activation: &OverlayActivation) -> Option<String> {
    let attempts = activation.attempts.as_ref()?;
    let made = attempts.made;
    Some(match attempts.permitted {
        _ if activation.result.is_some() => format!("{made} tries"),
        Some(permitted) if made <= permitted => format!("try {made} of {permitted}"),
        _ => format!("try {made}"),
    })
}

/// How many of the members that ended alike are named.
const NAMED_MEMBERS: usize = 5;

/// The mapped keys of `members`, the first few by name.
fn keys(members: &[&OverlayActivation]) -> String {
    let mut named: Vec<String> = members
        .iter()
        .take(NAMED_MEMBERS)
        .filter_map(|member| member.member.as_ref())
        .map(|member| member.key.escape_debug().to_string())
        .collect();
    if members.len() > NAMED_MEMBERS {
        named.push(format!("{} more", members.len() - NAMED_MEMBERS));
    }
    named.join(", ")
}

struct Tree<'a> {
    branch: &'a OverlayBranch,
    ranks: &'a BTreeMap<&'a str, usize>,
    topology: &'a StaticTopology,
    policy: PresentationPolicy,
}

impl<'a> Tree<'a> {
    const fn new(
        branch: &'a OverlayBranch,
        ranks: &'a BTreeMap<&'a str, usize>,
        topology: &'a StaticTopology,
        policy: PresentationPolicy,
    ) -> Self {
        Self {
            branch,
            ranks,
            topology,
            policy,
        }
    }

    fn mark(&self, (unicode, ascii, color): Mark) -> String {
        self.policy.paint(color, self.policy.symbol(unicode, ascii))
    }

    /// The branch's root scope, then every end that is not a success.
    fn body(&self) -> String {
        let mut text = String::new();
        let items = self.scope(None);
        if !items.is_empty() {
            text.push('\n');
        }
        for item in items {
            let _ = write!(text, "\n{}", item.text);
            self.draw(&item.children, "", &mut text);
        }
        let unsuccessful: Vec<_> = self
            .branch
            .leaves
            .iter()
            .filter(|leaf| leaf.class != "success")
            .collect();
        if !unsuccessful.is_empty() {
            text.push('\n');
        }
        for leaf in unsuccessful {
            let _ = write!(text, "\n{}", self.unsuccessful(leaf));
        }
        if let Some(reused) = self.branch.reused {
            let _ = write!(text, "\n\n{}", reused_words(reused));
        }
        text
    }

    fn unsuccessful(&self, leaf: &OverlayLeaf) -> String {
        let mut line = format!("{} {}: {}", self.mark(BROKEN), leaf.class, leaf.node);
        if !leaf.scope.is_empty() {
            let _ = write!(line, " at {}", leaf.scope);
        }
        if let Some(claimant) = &leaf.stranded_by {
            let _ = write!(line, "  ('{claimant}' became impossible)");
        }
        if !leaf.unsatisfied.is_empty() {
            let _ = write!(line, "  (unsatisfied {})", leaf.unsatisfied.join(", "));
        }
        line
    }

    fn draw(&self, items: &[Item], indent: &str, text: &mut String) {
        for (position, item) in items.iter().enumerate() {
            let last = position + 1 == items.len();
            let (guide, beneath) = if last {
                (self.policy.symbol("└ ", "`- "), "  ")
            } else {
                (
                    self.policy.symbol("├ ", "|- "),
                    self.policy.symbol("│ ", "| "),
                )
            };
            let _ = write!(text, "\n{indent}{guide}{}", item.text);
            self.draw(&item.children, &format!("{indent}{beneath}"), text);
        }
    }

    /// What happened directly in one visit, or at the root: its Activations,
    /// its groups with their members, and the loops nested in it.
    fn scope(&self, visit: Option<&OverlayVisit>) -> Vec<Item> {
        let path = visit.map_or("", |visit| visit.path.as_str());
        let mut items = Vec::new();
        let mut groups: BTreeMap<(&str, Option<&str>), Vec<&OverlayActivation>> = BTreeMap::new();
        let mut mapped: BTreeMap<&str, Vec<&OverlayActivation>> = BTreeMap::new();
        for activation in self.branch.activations.iter().filter(|it| it.scope == path) {
            if let Some(group) = &activation.admission.group {
                groups
                    .entry((&group.group, group.result.as_deref()))
                    .or_default()
                    .push(activation);
            } else if let Some(member) = &activation.member {
                mapped
                    .entry(&member.expansion)
                    .or_default()
                    .push(activation);
            } else {
                items.push((
                    self.rank(&activation.node),
                    &*activation.node,
                    self.activation(activation),
                ));
            }
        }
        for ((group, result), members) in groups {
            let members = self.in_dataflow_order(members);
            items.push((
                self.rank(&members[0].node),
                group,
                self.group(group, result, &members),
            ));
        }
        for expansion in self.branch.expansions.iter().filter(|it| it.scope == path) {
            let members = mapped.remove(&*expansion.expansion).unwrap_or_default();
            items.push((
                self.rank(&expansion.site),
                &expansion.site,
                self.expansion(expansion, &members),
            ));
        }
        for cohort in self.branch.cohorts.iter().filter(|it| it.scope == path) {
            if self.topology.is_gather(&cohort.group) {
                items.push((
                    self.rank(&cohort.group),
                    &cohort.group,
                    self.group(&cohort.group, Some(&cohort.result), &[]),
                ));
            }
        }
        for entry in self.loops_in(visit) {
            items.push((self.rank(entry), entry, self.recurrence(entry, visit)));
        }
        items.sort_by_key(|(rank, name, _)| (*rank, *name));
        items.into_iter().map(|(_, _, item)| item).collect()
    }

    fn rank(&self, node: &str) -> usize {
        self.ranks[node]
    }

    fn in_dataflow_order<'b>(
        &self,
        mut members: Vec<&'b OverlayActivation>,
    ) -> Vec<&'b OverlayActivation> {
        members.sort_by_key(|member| (self.rank(&member.node), &member.node));
        members
    }

    fn activation(&self, activation: &OverlayActivation) -> Item {
        let (outcomes, disposition) = ending(activation);
        let (mark, state) = match (activation.state.as_str(), disposition) {
            ("active", _) => (LIVE, "in progress"),
            ("held", _) => (LIVE, "running or interrupted"),
            (_, "") => (FINISHED, ""),
            (_, "cancelled") => (CANCELLED, disposition),
            (_, "publish_ambiguous") => (UNDECIDED, disposition),
            _ => (BROKEN, disposition),
        };
        let mut text = format!(
            "{} {}",
            self.mark(mark),
            told(&activation.node, outcomes, "")
        );
        let color = if state.is_empty() { DIM } else { mark.2 };
        let notes: Vec<String> = (!state.is_empty())
            .then(|| state.to_owned())
            .into_iter()
            .chain(tries(activation))
            .chain(
                activation
                    .reused_from
                    .is_some()
                    .then(|| "reused".to_owned()),
            )
            .collect();
        if !notes.is_empty() {
            let _ = write!(text, "  {}", self.policy.paint(color, &notes.join(", ")));
        }
        Item {
            text,
            children: activation
                .caches
                .iter()
                .map(|cache| Item {
                    text: self.policy.paint(YELLOW, cache),
                    children: Vec::new(),
                })
                .collect(),
        }
    }

    fn group(&self, group: &str, result: Option<&str>, members: &[&OverlayActivation]) -> Item {
        let settled = result.and_then(|result| self.cohort(result));
        let outcomes = settled.map_or(&[][..], |cohort| &cohort.outcomes);
        let mut text = told(&self.policy.paint(BOLD, group), outcomes, "");
        if settled.is_some_and(|cohort| cohort.stop.is_some()) {
            let _ = write!(text, "  {}", self.policy.paint(DIM, "stopped early"));
        }
        let (mapped, single): (Vec<_>, Vec<_>) =
            members.iter().partition(|member| member.member.is_some());
        let mut children: Vec<Item> = single
            .into_iter()
            .map(|member| self.activation(member))
            .collect();
        children.extend(self.population(&mapped));
        Item { text, children }
    }

    /// One expansion: how many members it has, or why it has none, and the
    /// members no group shows, folded by how they ended.
    fn expansion(&self, expansion: &OverlayExpansion, members: &[&OverlayActivation]) -> Item {
        let text = match &expansion.detail {
            Some(detail) => format!(
                "{} {}  {}",
                self.mark(BROKEN),
                self.policy.paint(BOLD, &expansion.site),
                self.policy.paint(RED, detail)
            ),
            None => format!(
                "{}  {} member{}",
                self.policy.paint(BOLD, &expansion.site),
                expansion.members.len(),
                if expansion.members.len() == 1 {
                    ""
                } else {
                    "s"
                }
            ),
        };
        Item {
            text,
            children: self.population(members),
        }
    }

    /// Members of one expansion, one line for all that ended alike, over what
    /// was said of each one's caches.
    fn population(&self, members: &[&OverlayActivation]) -> Vec<Item> {
        let mut alike: Vec<(String, Vec<&OverlayActivation>)> = Vec::new();
        for member in members {
            let text = self.activation(member).text;
            match alike.iter_mut().find(|(line, _)| *line == text) {
                Some((_, same)) => same.push(member),
                None => alike.push((text, vec![member])),
            }
        }
        alike
            .into_iter()
            .map(|(line, same)| Item {
                text: format!(
                    "{line}  {}",
                    self.policy
                        .paint(DIM, &format!("({}: {})", same.len(), keys(&same)))
                ),
                children: same
                    .iter()
                    .flat_map(|member| {
                        let key = keys(&[member]);
                        member
                            .caches
                            .iter()
                            .map(move |cache| format!("{key}: {cache}"))
                    })
                    .map(|told| Item {
                        text: self.policy.paint(YELLOW, &told),
                        children: Vec::new(),
                    })
                    .collect(),
            })
            .collect()
    }

    fn cohort(&self, result: &str) -> Option<&'a OverlayCohort> {
        self.branch
            .cohorts
            .iter()
            .find(|cohort| cohort.result == result)
    }

    /// The visits of one loop in one parent visit, by ordinal.
    fn visits(&self, entry: &str, parent: Option<&OverlayVisit>) -> Vec<&'a OverlayVisit> {
        let parent = parent.map(|parent| &parent.path);
        self.branch
            .visits
            .iter()
            .filter(|visit| visit.entry == entry && visit.parent.as_ref() == parent)
            .collect()
    }

    fn loops_in(&self, parent: Option<&OverlayVisit>) -> BTreeSet<&'a str> {
        let parent = parent.map(|parent| &parent.path);
        self.branch
            .visits
            .iter()
            .filter(|visit| visit.parent.as_ref() == parent)
            .map(|visit| visit.entry.as_str())
            .collect()
    }

    /// One loop: a line per run of finished visits that went round for the
    /// same reason, then its latest visit, open.
    fn recurrence(&self, entry: &str, parent: Option<&OverlayVisit>) -> Item {
        let visits = self.visits(entry, parent);
        let (latest, finished) = visits.split_last().expect("a listed loop has a visit");
        let mut folded: Vec<(u32, u32, String)> = Vec::new();
        for (visit, next) in finished.iter().zip(&visits[1..]) {
            let reason = self.reason(visit, next);
            match folded.last_mut() {
                Some((_, last, same)) if *same == reason => *last = visit.ordinal,
                _ => folded.push((visit.ordinal, visit.ordinal, reason)),
            }
        }
        let mut children: Vec<Item> = folded
            .into_iter()
            .map(|(first, last, reason)| {
                let ordinals = if first == last {
                    first.to_string()
                } else {
                    format!("{first}{}{last}", self.policy.symbol("–", "-"))
                };
                Item {
                    text: format!("{ordinals}  {reason}"),
                    children: Vec::new(),
                }
            })
            .collect();
        let mut open = latest.ordinal.to_string();
        if latest.exhaustion.is_some() {
            let _ = write!(open, "  {}", self.policy.paint(YELLOW, "exhausted"));
        }
        children.push(Item {
            text: open,
            children: self.scope(Some(latest)),
        });
        Item {
            text: format!(
                "{}  {} of {}",
                self.policy.paint(BOLD, entry),
                latest.ordinal,
                latest.budget
            ),
            children,
        }
    }

    /// Why `next` followed `visit`: the facts its entry's admission recorded
    /// as evidence, then what stood behind them.
    fn reason(&self, visit: &OverlayVisit, next: &OverlayVisit) -> String {
        let evidence = self
            .branch
            .activations
            .iter()
            .find(|it| it.scope == next.path && it.node == next.entry)
            .map_or(&[][..], |entry| &entry.admission.evidence);
        let mut causes = Vec::new();
        let mut details = Vec::new();
        for fact in evidence.iter().map(|evidence| &evidence.fact) {
            causes.push(self.cause(&fact.fact, &fact.of));
            let members = self.branch.activations.iter().filter(|it| {
                let group = it.admission.group.as_ref();
                group.is_some_and(|group| group.result.as_ref() == Some(&fact.fact))
            });
            let gathered = self
                .cohort(&fact.fact)
                .filter(|cohort| self.topology.is_gather(&cohort.group));
            let members = members.chain(gathered.into_iter().flat_map(|cohort| {
                let all = self.branch.activations.iter();
                all.filter(|it| cohort.members.contains(&it.activation))
            }));
            let mut endings: Vec<(String, usize)> = Vec::new();
            for member in self.in_dataflow_order(members.collect()) {
                let (outcomes, disposition) = ending(member);
                let text = told(&member.node, outcomes, disposition);
                match endings.last_mut() {
                    Some((same, count)) if *same == text && member.member.is_some() => *count += 1,
                    _ => endings.push((text, 1)),
                }
            }
            details.extend(endings.into_iter().map(|(text, count)| match count {
                1 => text,
                _ => format!("{count} {text}"),
            }));
        }
        if causes.is_empty() {
            causes.push("continued".to_owned());
        }
        for entry in self.loops_in(Some(visit)) {
            let runs = self.visits(entry, Some(visit)).len();
            let times = if runs == 1 { "time" } else { "times" };
            details.push(format!("{entry} ran {runs} {times}"));
        }
        let mut reason = format!("{} {}", self.mark(ROUND_AGAIN), causes.join(", "));
        if !details.is_empty() {
            let details = self.policy.paint(DIM, &format!("({})", details.join(", ")));
            let _ = write!(reason, "  {details}");
        }
        reason
    }

    /// One fact an admission read, by what it is a fact of.
    fn cause(&self, fact: &str, of: &str) -> String {
        if let Some(cohort) = self.cohort(fact) {
            return told(of, &cohort.outcomes, "");
        }
        let settled = self
            .branch
            .activations
            .iter()
            .find(|it| it.activation == fact);
        if let Some(activation) = settled {
            let (outcomes, disposition) = ending(activation);
            return told(of, outcomes, disposition);
        }
        let exhausted = |visit: &OverlayVisit| visit.exhaustion.as_deref() == Some(fact);
        let otherwise = if self.branch.visits.iter().any(exhausted) {
            "exhausted"
        } else {
            ""
        };
        told(of, &[], otherwise)
    }
}

#[cfg(test)]
mod tests;
