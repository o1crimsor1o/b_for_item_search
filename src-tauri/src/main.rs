//! Desktop GUI entry point.
//!
//! Release builds use the Windows GUI subsystem so no console window opens.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Starts the desktop GUI.
fn main() {
    b_for_item_search::run();
}
