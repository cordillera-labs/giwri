//! Explicit reclamation of local CAS objects unreachable from admitted history.

mod reference_walk;
pub use reference_walk::{
    LocalCasReclamationCandidate, LocalCasReclamationError, LocalCasReclamationPlan,
    LocalCasReclamationReport, apply_local_cas_reclamation, plan_local_cas_reclamation,
};

#[cfg(test)]
mod tests;
