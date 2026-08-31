// aux-build:giwri_store.rs
extern crate giwri_store;

use std::io::Write as _;

fn io_write() -> std::io::Result<()> {
    Ok(())
}

fn main() {
    // A silently discarded storage outcome: flagged.
    let _ = giwri_store::preserve();

    // A silently discarded effectful I/O outcome: flagged.
    let _ = io_write();

    // A verification report constructed and never consulted: flagged.
    let _ = giwri_store::verify();

    // Writing through the io::Write trait and discarding the Result: flagged.
    let mut sink = Vec::new();
    let _ = writeln!(sink, "event");

    // The sanctioned escape hatch: a justified discard is not flagged.
    // justification: this fixture demonstrates the greppable allow idiom.
    #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
    let _ = giwri_store::preserve();

    // A consumed result is not flagged.
    let outcome = giwri_store::preserve();
    drop(outcome);

    // `drop(...)` is the repository's explicit opportunistic-discard idiom
    // and is deliberately not flagged.
    drop(giwri_store::preserve());

    // Discarding a Result with an unrelated error type is not this lint's
    // business.
    let _ = "5".parse::<i32>();

    // Discarding a non-Result, non-report value is not flagged.
    let _ = 42;
}
