//! The phone app in a window, to try it on a computer.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let Some(root) = std::env::args().nth(1) else {
        eprintln!("usage: nebula-notes-mobile <notes folder>");
        std::process::exit(2);
    };
    if let Err(err) = nebula_notes_mobile::run(root.into()) {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
