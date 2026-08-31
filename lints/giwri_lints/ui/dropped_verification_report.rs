// aux-build:giwri_store.rs
extern crate giwri_store;

fn main() {
    // A verification report computed as a bare statement and dropped: flagged.
    giwri_store::verify();

    // Consulting the report is not flagged.
    let audit = giwri_store::verify();
    assert!(format!("{audit:?}").len() > 0);

    // Binding it (even without an assertion here) is not the dropped-statement
    // shape and is left to ordinary unused analysis.
    let _kept = giwri_store::verify();
}
