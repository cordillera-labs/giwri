//! Distribution of admission predicates into alternatives.

/// An admission predicate with application-specific settled-fact atoms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionPredicate<A> {
    Atom(A),
    All(Vec<Self>),
    Any(Vec<Self>),
}

/// Normalization would exceed the caller's analysis budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlternativeLimitExceeded;

/// Distributes conjunction over disjunction, retaining authored atom and
/// alternative order. Duplicate alternatives remain distinct for validation.
///
/// # Errors
///
/// Returns [`AlternativeLimitExceeded`] before constructing more alternatives
/// than `limit`, including intermediate expansions.
pub fn normalize_admission<A: Clone>(
    predicate: &AdmissionPredicate<A>,
    limit: usize,
) -> Result<Vec<Vec<A>>, AlternativeLimitExceeded> {
    match predicate {
        AdmissionPredicate::Atom(atom) => {
            if limit == 0 {
                return Err(AlternativeLimitExceeded);
            }
            Ok(vec![vec![atom.clone()]])
        }
        AdmissionPredicate::Any(children) => {
            let mut output = Vec::new();
            for child in children {
                let alternatives = normalize_admission(child, limit)?;
                if alternatives.len() > limit.saturating_sub(output.len()) {
                    return Err(AlternativeLimitExceeded);
                }
                output.extend(alternatives);
            }
            Ok(output)
        }
        AdmissionPredicate::All(children) => {
            let mut output = vec![Vec::new()];
            for child in children {
                // An empty factor makes the whole product empty, regardless
                // of the remaining factors or the alternative budget.
                if output.is_empty() {
                    return Ok(output);
                }
                let alternatives = normalize_admission(child, limit)?;
                let count = output
                    .len()
                    .checked_mul(alternatives.len())
                    .filter(|count| *count <= limit)
                    .ok_or(AlternativeLimitExceeded)?;
                let mut product = Vec::with_capacity(count);
                for prefix in &output {
                    for suffix in &alternatives {
                        let mut combined = prefix.clone();
                        combined.extend_from_slice(suffix);
                        product.push(combined);
                    }
                }
                output = product;
            }
            if output.len() > limit {
                return Err(AlternativeLimitExceeded);
            }
            Ok(output)
        }
    }
}

/// Normalize the grammar's settled-fact predicate to alternatives.
///
/// # Errors
///
/// Returns [`AlternativeLimitExceeded`] if distribution exceeds `limit`.
pub fn normalize_authored_admission(
    predicate: &giwri_grammar::AdmissionPredicate,
    limit: usize,
) -> Result<Vec<Vec<giwri_grammar::AdmissionAtom>>, AlternativeLimitExceeded> {
    fn convert(
        predicate: &giwri_grammar::AdmissionPredicate,
    ) -> AdmissionPredicate<giwri_grammar::AdmissionAtom> {
        match predicate {
            giwri_grammar::AdmissionPredicate::Atom(atom) => AdmissionPredicate::Atom(atom.clone()),
            giwri_grammar::AdmissionPredicate::All(children) => {
                AdmissionPredicate::All(children.iter().map(convert).collect())
            }
            giwri_grammar::AdmissionPredicate::Any(children) => {
                AdmissionPredicate::Any(children.iter().map(convert).collect())
            }
        }
    }
    normalize_admission(&convert(predicate), limit)
}
