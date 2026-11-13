//! Validation of declared loop budgets against invocation contracts.

use giwri_grammar::{ConsumerRitual, JsonShape, Name};
use std::collections::BTreeMap;
use std::fmt;

/// A loop budget is not backed by the required bounded integer argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopBudgetError {
    MissingArgument { entry: Name, argument: Name },
    InvalidShape { entry: Name, argument: Name },
}

impl fmt::Display for LoopBudgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingArgument { entry, argument } => write!(
                f,
                "loop '{entry}' names undeclared budget argument '{argument}'"
            ),
            Self::InvalidShape { entry, argument } => write!(
                f,
                "loop '{entry}' budget '{argument}' must be an integer constrained within 1..=100"
            ),
        }
    }
}
impl std::error::Error for LoopBudgetError {}

/// Return the declared maximum visit budget for every annotated entry.
///
/// # Errors
///
/// Refuses unknown arguments, absent or non-integer shapes, and integer
/// ranges extending outside the permitted 1..=100 range.
pub fn validate_loop_budgets(
    ritual: &ConsumerRitual,
) -> Result<BTreeMap<Name, u64>, LoopBudgetError> {
    let mut result = BTreeMap::new();
    for (entry, summon) in &ritual.summons {
        let Some(declaration) = &summon.control.max_visits else {
            continue;
        };
        let argument = ritual.arguments.get(&declaration.argument).ok_or_else(|| {
            LoopBudgetError::MissingArgument {
                entry: entry.clone(),
                argument: declaration.argument.clone(),
            }
        })?;
        let Some(JsonShape::Integer { min, max }) = &argument.shape else {
            return Err(LoopBudgetError::InvalidShape {
                entry: entry.clone(),
                argument: declaration.argument.clone(),
            });
        };
        if *min < 1 || *max > 100 || min > max {
            return Err(LoopBudgetError::InvalidShape {
                entry: entry.clone(),
                argument: declaration.argument.clone(),
            });
        }
        result.insert(
            entry.clone(),
            u64::try_from(*max).map_err(|_| LoopBudgetError::InvalidShape {
                entry: entry.clone(),
                argument: declaration.argument.clone(),
            })?,
        );
    }
    Ok(result)
}

/// Maximum number of Summon Activations admitted by one `GraphInstance`.
pub const MAX_CONSUMER_ACTIVATIONS: u64 = 100_000;
/// Maximum number of nested loop scopes.
pub const MAX_CONSUMER_LOOP_DEPTH: usize = 8;

/// A complete work-ceiling calculation, by authored Summon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerWorkCeiling {
    pub per_summon: BTreeMap<Name, u64>,
    pub total: u64,
}

/// Why the work ceiling could not be proven.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerWorkError {
    Budget(LoopBudgetError),
    MissingScope(Name),
    UnknownScope(Name),
    InvalidForest,
    MissingExpansionCeiling(Name),
    UnknownTemplate(Name),
    NestingLimit { entry: Name },
    CeilingExceeded,
}

/// Count worst-case Summon Activations from computed scopes and the loop forest.
///
/// `scopes` gives each ordinary Summon and each expansion site its computed
/// innermost loop, or `None` at the root. Each site supplies its proven maximum
/// population in `expansion_ceilings`. Template work is counted separately for
/// each site, including when a template serves multiple sites.
///
/// # Errors
///
/// Refuses incomplete scope or ceiling facts, invalid forests, excessive
/// nesting, overflow, or a total over [`MAX_CONSUMER_ACTIVATIONS`].
pub fn analyze_work_ceiling(
    ritual: &ConsumerRitual,
    loops: &[crate::AdmissionLoop<crate::ConsumerGraphNode>],
    scopes: &BTreeMap<Name, Option<Name>>,
    expansion_ceilings: &BTreeMap<Name, u64>,
) -> Result<ConsumerWorkCeiling, ConsumerWorkError> {
    use crate::ConsumerGraphNode;
    let budgets = validate_loop_budgets(ritual).map_err(ConsumerWorkError::Budget)?;
    let mut parents = BTreeMap::new();
    for loop_ in loops {
        let ConsumerGraphNode::Named(entry) = &loop_.entry else {
            return Err(ConsumerWorkError::InvalidForest);
        };
        let parent = match &loop_.parent {
            Some(ConsumerGraphNode::Named(name)) => Some(name.clone()),
            Some(ConsumerGraphNode::Exhaustion(_)) => return Err(ConsumerWorkError::InvalidForest),
            None => None,
        };
        if !budgets.contains_key(entry) || parents.insert(entry.clone(), parent).is_some() {
            return Err(ConsumerWorkError::InvalidForest);
        }
    }
    if parents.len() != budgets.len() {
        return Err(ConsumerWorkError::InvalidForest);
    }
    let factor = |name: &Name| -> Result<u64, ConsumerWorkError> {
        let mut current = scopes
            .get(name)
            .ok_or_else(|| ConsumerWorkError::MissingScope(name.clone()))?
            .as_ref();
        let mut seen = std::collections::BTreeSet::new();
        let mut count = 1_u64;
        while let Some(entry) = current {
            if !seen.insert(entry.clone()) {
                return Err(ConsumerWorkError::InvalidForest);
            }
            if seen.len() > MAX_CONSUMER_LOOP_DEPTH {
                return Err(ConsumerWorkError::NestingLimit {
                    entry: entry.clone(),
                });
            }
            let budget = budgets
                .get(entry)
                .ok_or_else(|| ConsumerWorkError::UnknownScope(entry.clone()))?;
            count = count
                .checked_mul(*budget)
                .ok_or(ConsumerWorkError::CeilingExceeded)?;
            current = parents
                .get(entry)
                .ok_or_else(|| ConsumerWorkError::UnknownScope(entry.clone()))?
                .as_ref();
        }
        Ok(count)
    };
    // Check every loop's own chain even if no Summon scope happens to name it.
    for entry in parents.keys() {
        let mut current = Some(entry);
        let mut seen = std::collections::BTreeSet::new();
        while let Some(node) = current {
            if !seen.insert(node.clone()) {
                return Err(ConsumerWorkError::InvalidForest);
            }
            if seen.len() > MAX_CONSUMER_LOOP_DEPTH {
                return Err(ConsumerWorkError::NestingLimit {
                    entry: entry.clone(),
                });
            }
            current = parents
                .get(node)
                .ok_or(ConsumerWorkError::InvalidForest)?
                .as_ref();
        }
    }
    let templates: std::collections::BTreeSet<_> = ritual
        .expansions
        .values()
        .map(|site| &site.template)
        .collect();
    let mut report = ConsumerWorkCeiling {
        per_summon: BTreeMap::new(),
        total: 0,
    };
    for name in ritual
        .summons
        .keys()
        .filter(|name| !templates.contains(name))
    {
        add_work(&mut report, name, factor(name)?)?;
    }
    for (site_name, site) in &ritual.expansions {
        if !ritual.summons.contains_key(&site.template) {
            return Err(ConsumerWorkError::UnknownTemplate(site.template.clone()));
        }
        let ceiling = expansion_ceilings
            .get(site_name)
            .ok_or_else(|| ConsumerWorkError::MissingExpansionCeiling(site_name.clone()))?;
        let work = factor(site_name)?
            .checked_mul(*ceiling)
            .ok_or(ConsumerWorkError::CeilingExceeded)?;
        add_work(&mut report, &site.template, work)?;
    }
    Ok(report)
}

fn add_work(
    report: &mut ConsumerWorkCeiling,
    name: &Name,
    work: u64,
) -> Result<(), ConsumerWorkError> {
    report.total = report
        .total
        .checked_add(work)
        .filter(|v| *v <= MAX_CONSUMER_ACTIVATIONS)
        .ok_or(ConsumerWorkError::CeilingExceeded)?;
    let previous = report.per_summon.get(name).copied().unwrap_or(0);
    report.per_summon.insert(
        name.clone(),
        previous
            .checked_add(work)
            .ok_or(ConsumerWorkError::CeilingExceeded)?,
    );
    Ok(())
}
