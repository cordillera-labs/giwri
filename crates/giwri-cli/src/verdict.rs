//! How a run ended, in words: the one sentence `invoke`, `resume`, `report`,
//! `status` and `list runs` all give it.
//!
//! A run whose ends are all successes *succeeded* only when nothing went wrong
//! in its final state. Otherwise it *finished*: the Ritual handled what went
//! wrong, and the sentence says what that was. Both are read from recorded
//! facts ([`OverlayWentWrong`]), never from an outcome's authored name.

use crate::awaken_command::{OutcomeFrontier, OutcomeReport};
use giwri_domain::Disposition;
use giwri_protocol::{OverlayFailedStep, OverlayReused, OverlayWentWrong, mapped_name};

/// How one branch stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Work remains, or a held step awaits reconciliation.
    Open,
    /// It ended with no end at all.
    Unfinished,
    /// No end is a success.
    Failed,
    /// Some ends are successes and some are not.
    Partly,
    /// Every end is a success, and something went wrong on the way there.
    Finished,
    /// Every end is a success, and nothing went wrong.
    Succeeded,
}

/// A standing and the sentence that says it, without its subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Verdict {
    pub(crate) standing: Standing,
    pub(crate) words: String,
}

/// How many of the things that went wrong one sentence names.
const NAMED: usize = 3;

/// How `outcome` stands, and the sentence for it.
pub(crate) fn verdict(outcome: &OutcomeReport) -> Verdict {
    let wrong = &outcome.went_wrong;
    let (standing, words) = match outcome.frontier {
        OutcomeFrontier::Open => (Standing::Open, open(outcome)),
        OutcomeFrontier::Unfinished => (
            Standing::Unfinished,
            "unfinished: it recorded no end, and nothing is left to run".to_owned(),
        ),
        OutcomeFrontier::Closed if outcome.failures > 0 => {
            let ends = of_ends(outcome.successes, outcome.successes + outcome.failures);
            let (standing, ends) = if outcome.successes == 0 {
                (Standing::Failed, format!("failed: {ends} succeeded"))
            } else {
                (Standing::Partly, format!("partly succeeded: {ends}"))
            };
            let blocked = (outcome.blocked > 0).then(|| format!("{} blocked", outcome.blocked));
            let clauses: Vec<String> = [ends]
                .into_iter()
                .chain(clauses(wrong))
                .chain(blocked)
                .collect();
            (standing, clauses.join("; "))
        }
        OutcomeFrontier::Closed if wrong.is_empty() => {
            (Standing::Succeeded, "succeeded".to_owned())
        }
        OutcomeFrontier::Closed => (
            Standing::Finished,
            format!("finished: {}", clauses(wrong).join("; ")),
        ),
    };
    Verdict { standing, words }
}

fn open(outcome: &OutcomeReport) -> String {
    let ends = outcome.successes + outcome.failures;
    let mut clauses = vec![if ends == 0 {
        "still open: it has not ended anywhere yet".to_owned()
    } else {
        format!(
            "still open: {} succeeded so far",
            of_ends(outcome.successes, ends)
        )
    }];
    if outcome.ambiguous > 0 {
        clauses.push(format!("{} running or interrupted", outcome.ambiguous));
    }
    clauses.push(format!("{} live claimant(s)", outcome.pending));
    clauses.join("; ")
}

fn of_ends(successes: usize, ends: usize) -> String {
    let noun = if ends == 1 { "end" } else { "ends" };
    format!("{successes} of {ends} {noun}")
}

/// Each thing that went wrong, the first few by name.
fn clauses(wrong: &OverlayWentWrong) -> Vec<String> {
    let mut clauses: Vec<String> = Vec::new();
    // The members of one expansion that ended differently are one clause.
    let mut steps = wrong.steps.as_slice();
    while let [first, ..] = steps {
        let alike = steps
            .iter()
            .take_while(|step| (&step.node, &step.scope) == (&first.node, &first.scope))
            .count();
        clauses.push(failed(first, &steps[..alike]));
        steps = &steps[alike..];
    }
    clauses.extend(wrong.loops.iter().map(|spent| {
        format!(
            "{} ran out of rounds ({} of {})",
            spent.entry, spent.budget, spent.budget
        )
    }));
    if clauses.len() > NAMED {
        let more = clauses.len() - NAMED;
        clauses.truncate(NAMED);
        clauses.push(format!("{more} more"));
    }
    clauses
}

/// One failed step, or every failed member of one expansion.
fn failed(first: &OverlayFailedStep, alike: &[OverlayFailedStep]) -> String {
    if let Some(population) = first.population {
        let members: usize = alike.iter().map(|step| step.members.len()).sum();
        return format!("{members} of {population} {} failed", first.node);
    }
    let node = &first.node;
    match (first.exit_code, first.disposition.as_str()) {
        (Some(code), _) if code != 0 => format!("{node} failed (exit {code})"),
        (_, disposition) if disposition == Disposition::ExecutionFailed.key() => {
            format!("{node} failed")
        }
        // Neither a success nor a failure: its effect is not known.
        (_, disposition) if disposition == Disposition::PublishAmbiguous.key() => {
            format!("{node} ended {disposition}")
        }
        (_, disposition) => format!("{node} failed ({disposition})"),
    }
}

/// The step to look at first: the first failed one, or the entry of the first
/// spent loop, spelled as `giwri show` takes it.
fn first_step(wrong: &OverlayWentWrong) -> Option<String> {
    if let Some(step) = wrong.steps.first() {
        return Some(step_name(
            &step.node,
            &step.scope,
            step.members.first().map(String::as_str),
        ));
    }
    let spent = wrong.loops.first()?;
    Some(step_name(&spent.entry, &spent.scope, None))
}

/// The command that shows the first thing that went wrong, or `None` when
/// nothing did.
pub(crate) fn show_command(graph_instance: &str, wrong: &OverlayWentWrong) -> Option<String> {
    let step = first_step(wrong)?;
    Some(format!("giwri show {graph_instance} {}", shell_word(&step)))
}

/// How much of a run was answered from earlier results, as `invoke`,
/// `resume` and `report` say it.
pub(crate) fn reused_words(reused: OverlayReused) -> String {
    let OverlayReused { steps, of } = reused;
    let (noun, results) = (
        if of == 1 { "step" } else { "steps" },
        if steps == 1 {
            "an earlier result"
        } else {
            "earlier results"
        },
    );
    format!("{steps} of {of} {noun} reused {results}")
}

/// One step as `giwri show` prints and takes it: the visit it ran in, its
/// Summon, and its member's key. A loop's entry is named by its visit alone,
/// which already says both: `fix#3`, not `fix#3/fix`.
pub(crate) fn step_name(node: &str, scope: &str, key: Option<&str>) -> String {
    let opened = scope.rsplit_once('#').is_some_and(|(entry, _)| {
        entry
            .strip_suffix(node)
            .is_some_and(|before| before.is_empty() || before.ends_with('/'))
    });
    let step = match scope {
        "" => node.to_owned(),
        _ if opened => scope.to_owned(),
        _ => format!("{scope}/{node}"),
    };
    match key {
        None => step,
        // A key that reads the same bare and quoted needs no quotes.
        Some(key) if format!("{key:?}") == format!("\"{key}\"") => format!("{step}[{key}]"),
        Some(key) => mapped_name(&step, key),
    }
}

/// `word` as one word of a shell command, quoted when a shell would read it
/// as anything else.
fn shell_word(word: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_./#@:".contains(&byte);
    if word.bytes().all(plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(node: &str, disposition: Disposition, exit_code: Option<i32>) -> OverlayFailedStep {
        OverlayFailedStep {
            node: node.to_owned(),
            scope: String::new(),
            disposition: disposition.key().to_owned(),
            exit_code,
            members: Vec::new(),
            population: None,
        }
    }

    #[test]
    fn a_failure_is_worded_by_what_is_known_of_it() {
        for (disposition, exit_code, words) in [
            (
                Disposition::ExecutionFailed,
                Some(2),
                "deploy failed (exit 2)",
            ),
            (Disposition::ExecutionFailed, None, "deploy failed"),
            (
                Disposition::ContractFailed,
                Some(0),
                "deploy failed (contract_failed)",
            ),
            (
                Disposition::PublishConflict,
                None,
                "deploy failed (publish_conflict)",
            ),
            (
                Disposition::PublishAmbiguous,
                None,
                "deploy ended publish_ambiguous",
            ),
        ] {
            let wrong = OverlayWentWrong {
                steps: vec![step("deploy", disposition, exit_code)],
                loops: Vec::new(),
            };
            assert_eq!(clauses(&wrong), [words]);
        }
    }

    /// Members of one expansion are one clause however they ended, and a long
    /// list ends with how many more there are.
    #[test]
    fn members_share_a_clause_and_a_long_list_is_cut() {
        let member = |exit_code, keys: &[&str]| OverlayFailedStep {
            members: keys.iter().map(ToString::to_string).collect(),
            population: Some(4),
            ..step("part", Disposition::ExecutionFailed, Some(exit_code))
        };
        let mut wrong = OverlayWentWrong {
            steps: vec![member(2, &["a"]), member(3, &["b", "c"])],
            loops: Vec::new(),
        };
        assert_eq!(clauses(&wrong), ["3 of 4 part failed"]);
        for node in ["x", "y", "z", "zz"] {
            wrong
                .steps
                .push(step(node, Disposition::ExecutionFailed, None));
        }
        assert_eq!(
            clauses(&wrong),
            ["3 of 4 part failed", "x failed", "y failed", "2 more"]
        );
    }

    #[test]
    fn a_step_is_named_by_its_visit_its_summon_and_its_key() {
        for (node, scope, key, name) in [
            ("build", "", None, "build"),
            ("fix", "fix#3", None, "fix#3"),
            ("fix", "prep#1/fix#3", None, "prep#1/fix#3"),
            ("test", "fix#3", None, "fix#3/test"),
            ("ix", "fix#3", None, "fix#3/ix"),
            ("part", "", Some("div.py"), "part[div.py]"),
            ("part", "", Some("a\nb"), "part[\"a\\nb\"]"),
        ] {
            assert_eq!(step_name(node, scope, key), name);
        }
    }

    #[test]
    fn the_command_is_one_a_shell_reads_as_written() {
        assert_eq!(show_command("run", &OverlayWentWrong::default()), None);
        let mut failed = step("part", Disposition::ExecutionFailed, None);
        failed.members = vec!["it's".to_owned()];
        let wrong = OverlayWentWrong {
            steps: vec![failed],
            loops: Vec::new(),
        };
        assert_eq!(
            show_command("graph_instance:1", &wrong).unwrap(),
            r"giwri show graph_instance:1 'part[it'\''s]'"
        );
    }
}
