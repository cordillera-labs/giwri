//! Tauri's build script: generates the context, capability schemas, and
//! platform glue that `tauri::generate_context!` reads at compile time.

fn main() {
    tauri_build::build();
}
