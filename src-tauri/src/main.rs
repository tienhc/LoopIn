#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if meetlite::run().is_err() {
        eprintln!("meetlite_startup_failed");
        std::process::exit(1);
    }
}
