// aux-build:giwri_store.rs
extern crate giwri_store;

use std::io::Write as _;

fn io_write() -> std::io::Result<()> {
    Ok(())
}

fn main() {
    // A storage Result whose failure becomes a default: flagged.
    let _held = giwri_store::contains().unwrap_or_default();

    // The same, with an explicit fallback value: flagged.
    let _held = giwri_store::contains().unwrap_or(false);

    // A `.ok()` drop of a storage Result as a bare statement: flagged.
    giwri_store::contains().ok();

    // An io Result swallowed the same way: flagged.
    let mut sink = Vec::new();
    let _ok = writeln!(sink, "x").unwrap_or_default();

    // The sanctioned escape hatch: not flagged.
    // justification: this fixture demonstrates the greppable allow idiom.
    #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
    let _held = giwri_store::contains().unwrap_or_default();

    // Propagating the failure is not flagged.
    let _consumed = giwri_store::contains();
    drop(_consumed);

    // A non-effect Result's fallback is not this lint's business.
    let _n = "5".parse::<i32>().unwrap_or_default();

    // Binding `.ok()` (rather than dropping it as a statement) is a deliberate
    // treat-absence-as-None and is not flagged.
    let _maybe = giwri_store::contains().ok();

    // Path normalization that falls back to its input is normalize-or-use-as-is,
    // not a swallowed data-access failure, and is excluded.
    let here = std::path::PathBuf::from(".");
    let _abs = std::path::absolute(&here).unwrap_or(here.clone());
    let _canon = std::fs::canonicalize(&here).unwrap_or(here);
}
