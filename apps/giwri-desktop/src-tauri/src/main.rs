// Tauri's own templates hide the console window on Windows release builds.
// This crate has no Windows target today; the attribute is kept because it is
// the shape a Tauri binary is expected to have and costs nothing on Linux.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! The `giwri-desktop` binary. Every line of actual behavior lives in the
//! `giwri_desktop` library; this is the minimal process shim.

fn main() {
    giwri_desktop::run();
}
