//! The unmatched outcome details remain typed and round-trip through records.
use giwri_domain::{CanonicalJson, Disposition};
use giwri_engine::{DetailCode, DispositionDetail};

#[test]
fn unmatched_outcome_details_round_trip() {
    for (detail, code) in [
        (
            DispositionDetail::outcome_unmatched(),
            DetailCode::OutcomeUnmatched,
        ),
        (
            DispositionDetail::group_outcome_unmatched(),
            DetailCode::GroupOutcomeUnmatched,
        ),
        (
            DispositionDetail::gather_outcome_unmatched(),
            DetailCode::GatherOutcomeUnmatched,
        ),
    ] {
        assert_eq!(detail.code(), code);
        assert_eq!(code.disposition(), Disposition::ContractFailed);
        let value: CanonicalJson = detail.to_canonical_value();
        assert_eq!(DispositionDetail::decode("detail", &value).unwrap(), detail);
    }
}

#[test]
fn unclaimed_zero_exit_round_trips_without_claiming_nonzero() {
    let detail = DispositionDetail::unclaimed_exit(0);
    assert_eq!(detail.code(), DetailCode::UnclaimedExit);
    assert_eq!(detail.code().disposition(), Disposition::ExecutionFailed);
    assert_eq!(
        DispositionDetail::decode("detail", &detail.to_canonical_value()).unwrap(),
        detail
    );
}
