#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if loopin_lib::run().is_err() {
        eprintln!("loopin_startup_failed");
        std::process::exit(1);
    }
}
