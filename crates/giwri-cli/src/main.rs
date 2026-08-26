//! The `giwri` binary. Every line of actual behavior lives in the
//! `giwri-cli` library; this is the minimal process shim.

use std::process::ExitCode;

fn main() -> ExitCode {
    giwri_cli::run()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `main` delegates to `giwri_cli::run`, which returns an `ExitCode`
    /// rather than terminating the process, so it can be called directly in
    /// a test. Whatever this test binary's own arguments parse to, the call
    /// must return rather than panic.
    #[test]
    fn main_delegates_to_the_library_run_function_and_returns() {
        let _ = main();
    }
}
