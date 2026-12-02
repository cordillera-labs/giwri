//! Terminal vocabulary for consumer admission and fail-fast groups.
use giwri_domain::{AttemptKind, DetailCode, Disposition, EvidenceShape};

#[test]
fn new_terminal_codes_have_closed_typed_ownership() {
    assert_eq!(
        Disposition::from_key("cancelled"),
        Some(Disposition::Cancelled)
    );
    let code = DetailCode::OutcomeUnmatched;
    assert_eq!(code.disposition(), Disposition::ContractFailed);
    assert_eq!(code.evidence_shape(), EvidenceShape::Absent);
    assert_eq!(DetailCode::of_keyword(code.keyword()), Some(code));
    // A cohort always resolves, with an empty outcome set when none holds.
    for retired in ["group_outcome_unmatched", "gather_outcome_unmatched"] {
        assert_eq!(DetailCode::of_keyword(retired), None);
    }
    assert_eq!(DetailCode::GroupStop.disposition(), Disposition::Cancelled);
    assert_eq!(
        DetailCode::GroupStop.evidence_shape(),
        EvidenceShape::GroupStop
    );
    assert_eq!(
        DetailCode::of_keyword("group_stop"),
        Some(DetailCode::GroupStop)
    );
    // A stopped member records no attempt, so `cancelled` is a disposition
    // and never a physical attempt kind.
    assert_eq!(AttemptKind::of_keyword("cancelled"), None);
}

#[test]
fn unclaimed_exit_can_truthfully_record_zero() {
    let code = DetailCode::UnclaimedExit;
    assert_eq!(code.keyword(), "unclaimed_exit");
    assert_eq!(code.disposition(), Disposition::ExecutionFailed);
    assert_eq!(code.evidence_shape(), EvidenceShape::ExitCode);
}
