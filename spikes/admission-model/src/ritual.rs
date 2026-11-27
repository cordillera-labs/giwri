//! Authored declarations and a small builder. No TOML: Rituals are Rust values.

use crate::cohort::{CohortForm, Threshold};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Disp {
    Resolved,
    ExecutionFailed,
    ContractFailed,
    InputConflicted,
    Cancelled,
}

impl Disp {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Disp::Resolved => "resolved",
            Disp::ExecutionFailed => "execution_failed",
            Disp::ContractFailed => "contract_failed",
            Disp::InputConflicted => "input_conflicted",
            Disp::Cancelled => "cancelled",
        }
    }
}

/// One member of a producer's result alphabet: a disposition, the declared
/// outcome (gates), the detail code, the slots it resolves, and the retained
/// evidence candidates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultSpec {
    pub disp: Disp,
    /// Legacy singleton spelling used by the original spike's specimens.
    pub outcome: Option<String>,
    /// Additional simultaneous ritual-authored labels. A resolved result may
    /// have any number of these; a failure has none.
    pub outcomes: Vec<String>,
    pub detail: Option<String>,
    pub slots: Vec<String>,
    pub evidence: Vec<String>,
}

impl ResultSpec {
    /// A label is true only on an authoritative completed Activation.
    #[must_use]
    pub fn has_outcome(&self, label: &str) -> bool {
        self.disp == Disp::Resolved
            && (self.outcome.as_deref() == Some(label)
                || self.outcomes.iter().any(|value| value == label))
    }

    #[must_use]
    pub fn is_gate(&self) -> bool {
        self.outcome.is_some() || !self.outcomes.is_empty()
    }

    /// One cohort member's result, as the names a criterion can match.
    /// Multiple simultaneous authored outcomes form one ballot: the threshold
    /// counts the member once when **any** name in the queried criterion
    /// matches. A resolved member carries `resolved` (the typed atom
    /// `{ disposition = "resolved" }`) and its labels; any other member only
    /// its engine disposition, never authored labels.
    #[must_use]
    pub fn member_labels(&self) -> Vec<String> {
        if self.disp != Disp::Resolved {
            return vec![self.disp.name().to_string()];
        }
        let mut labels = self.outcomes.clone();
        if let Some(legacy) = &self.outcome {
            labels.push(legacy.clone());
        }
        labels.push(self.disp.name().to_string());
        labels.sort();
        labels.dedup();
        labels
    }

    /// Legacy scalar-member projection, used by older fixture assertions.
    #[must_use]
    pub fn member_result(&self) -> String {
        match (&self.disp, &self.outcome) {
            (Disp::Resolved, Some(o)) => o.clone(),
            (Disp::Resolved, None) if !self.outcomes.is_empty() => {
                // The existing cohort evaluator has a scalar alphabet. Keep
                // a stable display only; multi-label cohort membership needs
                // its own explicit member-set semantics before use.
                self.outcomes.join("+")
            }
            (d, _) => d.name().to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Slot(String, String),
    Disposition(String),
    Evidence(String, String),
    State(String, String),
    IterNumber(String),
    IterMax(String),
    Invocation(String),
    Capture,
    Item,
}

/// Parse a `from` source with the §4.5 reference grammar.
#[must_use]
pub fn src(s: &str) -> Source {
    let parts: Vec<&str> = s.split('.').collect();
    match parts.as_slice() {
        ["invocation", rest @ ..] => Source::Invocation(rest.join(".")),
        ["project", "capture"] => Source::Capture,
        ["expansion", "item"] => Source::Item,
        [p, "disposition"] => Source::Disposition((*p).to_string()),
        [e, "state", name, ..] => Source::State((*e).to_string(), (*name).to_string()),
        [e, "iteration", "number"] => Source::IterNumber((*e).to_string()),
        [e, "iteration", "max_visits"] => Source::IterMax((*e).to_string()),
        [p, slot, ..] => Source::Slot((*p).to_string(), (*slot).to_string()),
        _ => panic!("bad source {s}"),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub source: Source,
    pub optional: bool,
    /// A current-occurrence input is required exactly when this completed
    /// classifier contains the named label. If not selected, it is pinned
    /// absent (without searching previous visits). Unlike an ordinary
    /// optional input, a selected missing producer blocks admission.
    pub selected_by: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Atom {
    Outcome(String, String),
    /// Same-producer OR over labels, decided atomically by one settled result.
    OutcomeAny(String, Vec<String>),
    Disp(String, Disp, Option<String>),
    /// `after = [p]` sugar.
    Resolved(String),
    Exhausted(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pred {
    Atom(Atom),
    All(Vec<Pred>),
    Any(Vec<Pred>),
}

#[must_use]
pub fn outcome(p: &str, o: &str) -> Pred {
    Pred::Atom(Atom::Outcome(p.into(), o.into()))
}
#[must_use]
pub fn disp(p: &str, d: Disp, detail: Option<&str>) -> Pred {
    Pred::Atom(Atom::Disp(p.into(), d, detail.map(Into::into)))
}
#[must_use]
pub fn after(p: &str) -> Pred {
    Pred::Atom(Atom::Resolved(p.into()))
}
#[must_use]
pub fn exhausted(l: &str) -> Pred {
    Pred::Atom(Atom::Exhausted(l.into()))
}
#[must_use]
pub fn any(v: Vec<Pred>) -> Pred {
    Pred::Any(v)
}
#[must_use]
pub fn all(v: Vec<Pred>) -> Pred {
    Pred::All(v)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateDecl {
    pub name: String,
    pub initial: Source,
    pub previous: Source,
}

/// An ordinary semantic output slot whose value is a CAS reference selected
/// at admission. It is not a successful command result, and requires no Waking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionDecl {
    pub name: String,
    /// The source used on visit 1, or on every admission for a direct alias.
    pub first: Source,
    /// The source in the immediately preceding visit of this loop.
    /// None means a direct alias, regardless of recurrence.
    pub previous: Option<Source>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SummonDecl {
    pub name: String,
    pub inputs: Vec<Input>,
    pub when: Option<Pred>,
    pub again: Option<Pred>,
    /// The declared maximum of the `max_visits` budget argument.
    pub max_visits: Option<u32>,
    pub states: Vec<StateDecl>,
    /// State-free alternative to the legacy recurrence-specific namespace.
    pub projections: Vec<ProjectionDecl>,
    pub alphabet: Vec<ResultSpec>,
    pub reuse_exact: bool,
    pub effects: bool,
    /// `ambiguous_retry = "unsafe"` (§4.8 revision 8).
    pub unsafe_retry: bool,
}

impl SummonDecl {
    pub fn input(&mut self, s: &str) -> &mut Self {
        self.inputs.push(Input {
            source: src(s),
            optional: false,
            selected_by: None,
        });
        self
    }
    pub fn opt(&mut self, s: &str) -> &mut Self {
        self.inputs.push(Input {
            source: src(s),
            optional: true,
            selected_by: None,
        });
        self
    }
    /// A pull-based conditional requirement. The result must come from
    /// this visit, not from the last earlier visit of its producer.
    pub fn require_if(&mut self, source: &str, classifier: &str, label: &str) -> &mut Self {
        self.inputs.push(Input {
            source: src(source),
            optional: false,
            selected_by: Some((classifier.into(), label.into())),
        });
        self
    }

    /// `evidence-from = s`, `optional = true`.
    pub fn evidence_opt(&mut self, s: &str) -> &mut Self {
        let Source::Slot(p, slot) = src(s) else {
            panic!("evidence-from needs a slot")
        };
        self.inputs.push(Input {
            source: Source::Evidence(p, slot),
            optional: true,
            selected_by: None,
        });
        self
    }
    pub fn when(&mut self, p: Pred) -> &mut Self {
        self.when = Some(p);
        self
    }
    pub fn again(&mut self, p: Pred) -> &mut Self {
        self.again = Some(p);
        self
    }
    pub fn max(&mut self, m: u32) -> &mut Self {
        self.max_visits = Some(m);
        self
    }
    pub fn state(&mut self, name: &str, initial: &str, previous: &str) -> &mut Self {
        self.states.push(StateDecl {
            name: name.into(),
            initial: src(initial),
            previous: src(previous),
        });
        self
    }
    /// Project an already-authoritative CAS value on every admission.
    /// Consumers address the value as `summon.slot`, even while the command runs.
    pub fn project(&mut self, name: &str, from: &str) -> &mut Self {
        self.projections.push(ProjectionDecl {
            name: name.into(),
            first: src(from),
            previous: None,
        });
        self
    }
    /// Select a CAS value by the **owning** loop visit: the initial source on
    /// visit one and the exact preceding visit's source thereafter.
    /// This is not a "latest available" search or mutable recurrence state.
    pub fn project_visits(&mut self, name: &str, first: &str, previous: &str) -> &mut Self {
        self.projections.push(ProjectionDecl {
            name: name.into(),
            first: src(first),
            previous: Some(src(previous)),
        });
        self
    }
    /// A `resolved` result with no outcome (non-gate).
    pub fn ok(&mut self, slots: &[&str]) -> &mut Self {
        self.alphabet.push(ResultSpec {
            disp: Disp::Resolved,
            outcome: None,
            outcomes: vec![],
            detail: None,
            slots: slots.iter().map(|s| (*s).to_string()).collect(),
            evidence: vec![],
        });
        self
    }
    /// One successful result carrying a set of simultaneously true labels.
    /// The empty set is a valid classification result.
    pub fn out_set(&mut self, labels: &[&str], slots: &[&str]) -> &mut Self {
        let mut outcomes: Vec<String> = labels.iter().map(|s| (*s).to_string()).collect();
        outcomes.sort();
        outcomes.dedup();
        self.alphabet.push(ResultSpec {
            disp: Disp::Resolved,
            outcome: None,
            outcomes,
            detail: None,
            slots: slots.iter().map(|s| (*s).to_string()).collect(),
            evidence: vec![],
        });
        self
    }

    /// A `resolved` result with a declared outcome.
    pub fn out(&mut self, o: &str, slots: &[&str]) -> &mut Self {
        self.alphabet.push(ResultSpec {
            disp: Disp::Resolved,
            outcome: Some(o.into()),
            outcomes: vec![],
            detail: None,
            slots: slots.iter().map(|s| (*s).to_string()).collect(),
            evidence: vec![],
        });
        self
    }
    pub fn crash(&mut self) -> &mut Self {
        self.alphabet.push(ResultSpec {
            disp: Disp::ExecutionFailed,
            outcome: None,
            outcomes: vec![],
            detail: None,
            slots: vec![],
            evidence: vec![],
        });
        self
    }
    pub fn contract(&mut self, detail: &str, evidence: &[&str]) -> &mut Self {
        self.alphabet.push(ResultSpec {
            disp: Disp::ContractFailed,
            outcome: None,
            outcomes: vec![],
            detail: Some(detail.into()),
            slots: vec![],
            evidence: evidence.iter().map(|s| (*s).to_string()).collect(),
        });
        self
    }
    pub fn conflicted(&mut self) -> &mut Self {
        self.alphabet.push(ResultSpec {
            disp: Disp::InputConflicted,
            outcome: None,
            outcomes: vec![],
            detail: None,
            slots: vec![],
            evidence: vec![],
        });
        self
    }
    pub fn reuse(&mut self) -> &mut Self {
        self.reuse_exact = true;
        self
    }
    pub fn effects(&mut self) -> &mut Self {
        self.effects = true;
        self
    }
    pub fn unsafe_retry(&mut self) -> &mut Self {
        self.unsafe_retry = true;
        self
    }
    pub fn clear_alphabet(&mut self) -> &mut Self {
        self.alphabet.clear();
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FailFast {
    pub stop_on: Vec<String>,
    pub tolerate: Threshold,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroupDecl {
    pub name: String,
    pub members: Vec<String>,
    pub fail_fast: Option<FailFast>,
    pub outcomes: Vec<(String, CohortForm)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiteDecl {
    pub name: String,
    pub template: String,
    pub collection: Source,
    /// The population sizes the explorer chooses among (oracle).
    pub populations: Vec<u32>,
    /// The static fan-out ceiling used by validation.
    pub ceiling: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GatherDecl {
    pub name: String,
    pub site: String,
    pub outcomes: Vec<(String, CohortForm)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ritual {
    pub name: String,
    pub summons: Vec<SummonDecl>,
    pub groups: Vec<GroupDecl>,
    pub sites: Vec<SiteDecl>,
    pub gathers: Vec<GatherDecl>,
}

impl Ritual {
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }
    pub fn summon(&mut self, name: &str) -> &mut SummonDecl {
        assert!(
            self.summons.iter().all(|s| s.name != name),
            "duplicate {name}"
        );
        self.summons.push(SummonDecl {
            name: name.into(),
            ..SummonDecl::default()
        });
        self.summons.last_mut().unwrap()
    }
    pub fn get(&mut self, name: &str) -> &mut SummonDecl {
        self.summons
            .iter_mut()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no summon {name}"))
    }
    pub fn remove(&mut self, name: &str) {
        self.summons.retain(|s| s.name != name);
        self.groups.retain(|s| s.name != name);
        self.gathers.retain(|s| s.name != name);
        self.sites.retain(|s| s.name != name);
    }
    pub fn group(
        &mut self,
        name: &str,
        members: &[&str],
        fail_fast: Option<FailFast>,
        outcomes: Vec<(&str, CohortForm)>,
    ) -> &mut Self {
        self.groups.push(GroupDecl {
            name: name.into(),
            members: members.iter().map(|s| (*s).to_string()).collect(),
            fail_fast,
            outcomes: outcomes
                .into_iter()
                .map(|(n, f)| (n.to_string(), f))
                .collect(),
        });
        self
    }
    pub fn site(
        &mut self,
        name: &str,
        template: &str,
        collection: &str,
        populations: &[u32],
    ) -> &mut Self {
        self.sites.push(SiteDecl {
            name: name.into(),
            template: template.into(),
            collection: src(collection),
            populations: populations.to_vec(),
            ceiling: populations.iter().copied().max().unwrap_or(0),
        });
        self
    }
    pub fn gather(
        &mut self,
        name: &str,
        site: &str,
        outcomes: Vec<(&str, CohortForm)>,
    ) -> &mut Self {
        self.gathers.push(GatherDecl {
            name: name.into(),
            site: site.into(),
            outcomes: outcomes
                .into_iter()
                .map(|(n, f)| (n.to_string(), f))
                .collect(),
        });
        self
    }
}

#[must_use]
pub fn fail_fast(stop_on: &[&str], tolerate: Threshold) -> Option<FailFast> {
    Some(FailFast {
        stop_on: stop_on.iter().map(|s| (*s).to_string()).collect(),
        tolerate,
    })
}
