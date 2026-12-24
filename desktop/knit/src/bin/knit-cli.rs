//! `knit` for a terminal on Windows, installed as `bin\knit.exe`: knit.exe itself has no console, so
//! nothing it prints would show. Commands run here; without one it opens the window.

#[path = "../cli.rs"]
mod cli;

use std::process::{Command, exit};

fn main() {
    let exe = std::env::current_exe().unwrap_or_default();
    // Installed in Knit\bin, with the programs in Knit.
    let dir = exe.parent().and_then(|d| d.parent()).unwrap_or(std::path::Path::new("."));
    let failed = |e| {
        eprintln!("knit: cannot start the program in {}: {e}", dir.display());
        exit(1)
    };
    match cli::command(&[dir]) {
        Some(mut c) => match c.status() {
            Ok(s) => exit(s.code().unwrap_or(1)),
            Err(e) => failed(e),
        },
        None => {
            let window = dir.join(format!("knit{}", std::env::consts::EXE_SUFFIX));
            if let Err(e) = Command::new(window).args(std::env::args_os().skip(1)).spawn() {
                failed(e)
            }
        }
    }
}
