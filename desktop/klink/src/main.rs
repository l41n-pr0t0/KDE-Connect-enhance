//! `klink`: links this computer with your phone.
//!
//! Commands are read from stdin, one per line (`devices`, `refresh`, `pair <device>`,
//! `accept <device>`, `reject <device>`, `unpair <device>`, `ping <device> [message]`,
//! `clip <text>`, `battery <charge> <0|1>`, `share <device> <path>`,
//! `share-text <device> <text>`, `share-url <device> <url>`, `connect <host[:port]>`, `quit`).
//! With `--sftp-dir` the desktop can browse those folders over SFTP; with `--contacts` it syncs
//! the vCards in that folder, and messages are kept in the config folder (`sms-receive`,
//! `sms-list`). `help` lists every command. A paired phone plugged in over USB with USB
//! debugging allowed can be mirrored with scrcpy: `mirror`, or on plugging in with `--mirror auto`
//! (default `manual`; see `mirror.rs`).
//! Events are written to stdout, one per line.
//!
//! Devices are found by broadcast on every interface, by mDNS, at their last known address,
//! at each `--peer` (an address or host name on any network), over Bluetooth and through a
//! relay (`--relay`, with the same `--relay-group` phrase on each device).

use std::path::PathBuf;

use klink::lan::RemotePolicy;
use klink::serve::Options;

const USAGE: &str = "usage: klink [--config DIR] [--name NAME] [--downloads DIR] [--peer HOST[:PORT]]... \
[--accept-remote none|paired|all] [--no-mdns] [--no-bluetooth] [--relay HOST[:PORT] --relay-group PHRASE [--relay-key KEY]] \
[--sftp-dir DIR]... [--sync-dir DIR] [--input auto|uinput|wtype|x11|none] [--contacts DIR] [--mirror auto|manual|off] [--adb PATH] \
[--scrcpy PATH] [--scrcpy-arg ARG]... [--control PATH]
       klink ctl [--control PATH] <command...>
       klink session lock|unlock
       klink unlock on|off|status   (Windows: unlocking from the phone)";

/// Where received files go: the user's Downloads folder, which Windows lets them move.
fn downloads(home: &std::path::Path) -> PathBuf {
    #[cfg(windows)]
    if let Some(d) = klink_win::downloads() {
        return d;
    }
    home.join("Downloads")
}

fn parse_args() -> Result<Options, String> {
    let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let config = match std::env::var_os("APPDATA") {
        Some(appdata) if cfg!(windows) => PathBuf::from(appdata).join("klink"),
        _ => home.join(".config/klink"),
    };
    let mut args = Options {
        config,
        name: None,
        downloads: downloads(&home),
        peers: Vec::new(),
        sftp_dirs: Vec::new(),
        sync_dir: home.join("Knit"),
        mirror: Default::default(),
        accept_remote: RemotePolicy::Paired,
        mdns: true,
        bluetooth: true,
        relay: None,
        relay_group: None,
        relay_key: None,
        // Windows has no service manager passing `--control`: the window always needs it.
        control: cfg!(windows).then(klink::control::default_path),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{arg} needs a value\n{USAGE}"));
        match arg.as_str() {
            "--config" => args.config = PathBuf::from(value()?),
            "--name" => args.name = Some(value()?),
            "--downloads" => args.downloads = PathBuf::from(value()?),
            "--peer" => args.peers.push(value()?.parse().map_err(|e| format!("--peer: {e}"))?),
            "--accept-remote" => {
                args.accept_remote = value()?.parse().map_err(|e| format!("--accept-remote: {e}"))?
            }
            "--no-mdns" => args.mdns = false,
            "--no-bluetooth" => args.bluetooth = false,
            "--relay" => args.relay = Some(value()?),
            "--relay-group" => args.relay_group = Some(value()?),
            "--relay-key" => args.relay_key = Some(value()?),
            "--input" => klink::input::configure(&value()?),
            "--contacts" => klink::messages::set_contacts_dir(std::path::Path::new(&value()?)),
            "--sftp-dir" => args.sftp_dirs.push(PathBuf::from(value()?)),
            "--sync-dir" => args.sync_dir = PathBuf::from(value()?),
            "--mirror" => args.mirror.mode = klink::mirror::Mode::parse(&value()?)?,
            "--adb" => args.mirror.adb = value()?,
            "--scrcpy" => args.mirror.scrcpy = value()?,
            "--scrcpy-arg" => args.mirror.scrcpy_args.get_or_insert_with(Vec::new).push(value()?),
            "--control" => args.control = Some(PathBuf::from(value()?)),
            "-h" | "--help" => return Err(USAGE.into()),
            _ => return Err(format!("unknown argument {arg}\n{USAGE}")),
        }
    }
    if args.relay.is_some() != args.relay_group.is_some() {
        return Err(format!("--relay and --relay-group go together\n{USAGE}"));
    }
    Ok(args)
}

#[tokio::main]
async fn main() {
    let argv: Vec<String> = std::env::args().collect();
    if argv.get(1).map(String::as_str) == Some("session") {
        let unlock = match argv.get(2).map(String::as_str) {
            Some("lock") => false,
            Some("unlock") => true,
            _ => {
                eprintln!("{USAGE}");
                std::process::exit(2);
            }
        };
        match klink::session::lock(unlock) {
            Ok(how) => println!("{how}"),
            Err(e) => {
                eprintln!("{e}");
                // Run from the phone, nobody sees stderr: say it on the desktop.
                let what = if unlock { "unlock" } else { "lock" };
                let _ = std::process::Command::new("notify-send")
                    .args(["-a", "Knit", &format!("Could not {what} the screen"), &e])
                    .status();
                std::process::exit(1);
            }
        }
        return;
    }
    #[cfg(windows)]
    if argv.get(1).map(String::as_str) == Some("unlock") {
        let result = match argv.get(2).map(String::as_str) {
            Some("status") => {
                println!("{}", if klink_win::unlock::on() { "on" } else { "off" });
                return;
            }
            // Asks for administrator rights and runs this same line again with them.
            Some("on") => klink_win::unlock::set(true, "unlock on"),
            Some("off") => klink_win::unlock::set(false, "unlock off"),
            _ => Err(USAGE.into()),
        };
        if let Err(e) = result {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    if argv.get(1).map(String::as_str) == Some("ctl") {
        let (path, words) = match argv.get(2).map(String::as_str) {
            Some("--control") if argv.len() > 3 => (PathBuf::from(&argv[3]), &argv[4..]),
            _ => (klink::control::default_path(), &argv[2..]),
        };
        if words.is_empty() {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
        let quiet = std::time::Duration::from_millis(700);
        let command = klink::control::one_line(words);
        if let Err(e) = klink::control::ctl(&path, &command, quiet).await {
            eprintln!("cannot reach the client at {}: {e}", path.display());
            std::process::exit(1);
        }
        return;
    }
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    #[cfg(windows)]
    std::thread::spawn(klink::wintoast::register);
    if let Err(e) = klink::serve::serve(args, true).await {
        eprintln!("{e}");
        std::process::exit(1);
    }
    // The stdin reader blocks a thread the runtime would wait for on shutdown.
    std::process::exit(0);
}
