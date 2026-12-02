//! The unmatched outcome detail remains typed and round-trips through records.
use giwri_domain::{CanonicalJson, Disposition};
use giwri_engine::{DetailCode, DispositionDetail};

#[test]
fn the_unmatched_outcome_detail_round_trips() {
    let detail = DispositionDetail::outcome_unmatched();
    assert_eq!(detail.code(), DetailCode::OutcomeUnmatched);
    assert_eq!(detail.code().disposition(), Disposition::ContractFailed);
    let value: CanonicalJson = detail.to_canonical_value();
    assert_eq!(DispositionDetail::decode("detail", &value).unwrap(), detail);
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
