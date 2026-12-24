//! `knit <command>` in a terminal: hands the line to the klink service's program beside this one,
//! as `klink ctl <command>` (ADR-061).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

// install.sh and install.ps1 look for "knit <command>" in a program to tell that it has this.
const USAGE: &str = "\
usage: knit                    open the window
       knit <command>          for example: knit devices, knit ping <device>, knit mirror
       knit help               every command (Knit must be running)
       knit session lock|unlock
       knit --tray             the tray icon";

/// What klink gets for these arguments; `None`: they are for the window.
fn klink_args(args: &[OsString]) -> Option<Vec<OsString>> {
    let word = args.first()?.to_str().unwrap_or_default();
    let second = args.get(1).and_then(|a| a.to_str()).unwrap_or_default();
    // klink's own commands; everything else goes to the running service.
    let own = word == "session" || cfg!(windows) && word == "unlock" && ["on", "off", "status"].contains(&second);
    match word {
        "--control" => {}
        _ if word.starts_with('-') => return None,
        _ => {}
    }
    Some((!own).then(|| "ctl".into()).into_iter().chain(args.iter().cloned()).collect())
}

/// klink in one of `dirs`, or on the PATH (Nix keeps each program in a folder of its own).
fn klink(dirs: &[&Path]) -> PathBuf {
    let name = format!("klink{}", std::env::consts::EXE_SUFFIX);
    dirs.iter().map(|d| d.join(&name)).find(|p| p.is_file()).unwrap_or_else(|| name.into())
}

/// The program to run for this command line; `None`: it is for the window. Ends the program for `--help`.
pub fn command(dirs: &[&Path]) -> Option<Command> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        std::process::exit(0);
    }
    let mut c = Command::new(klink(dirs));
    c.args(klink_args(&args)?);
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Option<String> {
        let words: Vec<OsString> = line.split_whitespace().map(OsString::from).collect();
        klink_args(&words).map(|a| a.join(" ".as_ref()).into_string().unwrap())
    }

    #[test]
    fn commands_go_to_klink_and_the_rest_to_the_window() {
        assert_eq!(args(""), None);
        assert_eq!(args("--tray"), None);
        assert_eq!(args("--ring"), None);
        assert_eq!(args("devices").as_deref(), Some("ctl devices"));
        assert_eq!(args("ping abc --hi").as_deref(), Some("ctl ping abc --hi"));
        assert_eq!(args("--control s devices").as_deref(), Some("ctl --control s devices"));
        assert_eq!(args("session lock").as_deref(), Some("session lock"));
        assert_eq!(args("unlock on").as_deref(), Some(if cfg!(windows) { "unlock on" } else { "ctl unlock on" }));
    }
}
