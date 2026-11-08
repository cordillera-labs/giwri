//! Authored consumer admission predicates, before cross-graph validation.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::reader::{Result, ValueReader};
use crate::{AdmissionValuePath, Disposition, Name, RouteAttempt, RouteComparison, RouteDetail};

/// A predicate over settled facts. Each child of `Any` becomes an alternative
/// after distribution of nested `All` forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionPredicate {
    Atom(AdmissionAtom),
    All(Vec<Self>),
    Any(Vec<Self>),
}

/// One condition, resolved against the graph during validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionAtom {
    Outcome {
        producer: Name,
        outcome: Name,
    },
    Disposition {
        producer: Name,
        disposition: Disposition,
        detail: Option<RouteDetail>,
        attempt: Option<RouteAttempt>,
    },
    /// Components include the source and JSON field path.
    Value {
        path: AdmissionValuePath,
        comparison: RouteComparison,
    },
    Exhausted(Name),
}

fn consumer_attempt_permits(attempt: RouteAttempt, disposition: Disposition) -> bool {
    match attempt {
        RouteAttempt::Exited(_) => matches!(
            disposition,
            Disposition::Resolved | Disposition::ContractFailed | Disposition::ExecutionFailed
        ),
        _ => attempt.permits_disposition(disposition),
    }
}

impl AdmissionPredicate {
    /// Parse an authored `when` or `again` value.
    ///
    /// # Errors
    ///
    /// Refuses malformed, empty, or locally contradictory predicates.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let all = reader.optional("all");
        let any = reader.optional("any");
        let producer = reader.optional("producer");
        let outcome = reader.optional("outcome");
        let disposition = reader.optional("disposition");
        let detail = reader.optional("detail");
        let attempt = reader.optional("attempt");
        let path = reader.optional("value");
        let exhausted = reader.optional("exhausted");
        let roots = usize::from(all.is_some())
            + usize::from(any.is_some())
            + usize::from(producer.is_some())
            + usize::from(path.is_some())
            + usize::from(exhausted.is_some());
        if roots != 1 {
            return Err(invalid(value, "exactly one predicate form is required"));
        }
        let is_all = all.is_some();
        let result = if let Some(list) = all.or(any) {
            if outcome.is_some() || disposition.is_some() || detail.is_some() || attempt.is_some() {
                return Err(invalid(value, "a boolean form cannot carry atom fields"));
            }
            let children = list
                .non_empty_array()?
                .iter()
                .map(Self::parse)
                .collect::<Result<Vec<_>>>()?;
            if is_all {
                Self::All(children)
            } else {
                Self::Any(children)
            }
        } else if let Some(entry) = producer {
            let producer = entry.name()?;
            match (outcome, disposition, detail, attempt) {
                (Some(outcome), None, None, None) => Self::Atom(AdmissionAtom::Outcome {
                    producer,
                    outcome: outcome.name()?,
                }),
                (None, Some(disposition), detail, attempt) => {
                    let disposition = Disposition::from_key(disposition.string()?)
                        .ok_or_else(|| invalid(&disposition, "unknown disposition"))?;
                    if detail.is_some() && attempt.is_some() {
                        return Err(invalid(value, "choose detail or attempt"));
                    }
                    let detail = detail
                        .map(|item| RouteDetail::from_authored(item.value(), item.location()))
                        .transpose()?;
                    let attempt = attempt
                        .map(|item| RouteAttempt::from_authored(item.value(), item.location()))
                        .transpose()?;
                    if detail
                        .as_ref()
                        .is_some_and(|d| d.code.disposition() != disposition)
                        || attempt.is_some_and(|a| !consumer_attempt_permits(a, disposition))
                    {
                        return Err(invalid(value, "detail or attempt contradicts disposition"));
                    }
                    Self::Atom(AdmissionAtom::Disposition {
                        producer,
                        disposition,
                        detail,
                        attempt,
                    })
                }
                _ => {
                    return Err(invalid(
                        value,
                        "producer requires an outcome or disposition",
                    ));
                }
            }
        } else if let Some(path) = path {
            if outcome.is_some() || disposition.is_some() || detail.is_some() || attempt.is_some() {
                return Err(invalid(value, "value cannot carry producer fields"));
            }
            let components = AdmissionValuePath::parse(path.string()?)
                .map_err(|error| invalid(&path, &error.to_string()))?;
            let comparison = RouteComparison::parse_from(&mut reader, value)?;
            Self::Atom(AdmissionAtom::Value {
                path: components,
                comparison,
            })
        } else {
            if outcome.is_some() || disposition.is_some() || detail.is_some() || attempt.is_some() {
                return Err(invalid(value, "exhausted cannot carry producer fields"));
            }
            Self::Atom(AdmissionAtom::Exhausted(
                exhausted.expect("one root form").name()?,
            ))
        };
        reader.finish()?;
        Ok(result)
    }
}

fn invalid(value: &ValueReader<'_>, message: &str) -> DefinitionError {
    value.error(DefinitionErrorKind::InvalidAdmissionPredicate(
        message.to_owned(),
    ))
}
