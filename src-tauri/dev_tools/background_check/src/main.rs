//! What do other apps allow while they are behind another window? Plan 267, phase 0. See README.md beside this file.
//!
//! It never moves the mouse and never presses a key. The report holds counts, times and yes/no only: no chat names, no
//! messages, no songs, no phone number.

#[cfg_attr(not(windows), allow(dead_code))]
mod rules;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(win::run(&args));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This check only runs on Windows.");
    std::process::exit(2);
}
