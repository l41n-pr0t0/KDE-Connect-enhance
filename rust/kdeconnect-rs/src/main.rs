//! `kdeconnect-rs`: a command-line KDE Connect client.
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
use std::sync::Arc;

use kdeconnect_rs::config::{self, Config};
use kdeconnect_rs::core::{Command, Core};
use kdeconnect_rs::discovery::{self, Mdns, Peer};
use kdeconnect_rs::lan::{LanLinkProvider, RemotePolicy};
use kdeconnect_rs::relay::RelayClient;
use kdeconnect_rs::sftp::Storage;
use tokio::io::AsyncBufReadExt;
use tokio::sync::mpsc;

const USAGE: &str = "usage: kdeconnect-rs [--config DIR] [--name NAME] [--downloads DIR] [--peer HOST[:PORT]]... \
[--accept-remote none|paired|all] [--no-mdns] [--no-bluetooth] [--relay HOST[:PORT] --relay-group PHRASE [--relay-key KEY]] \
[--sftp-dir DIR]... [--input auto|uinput|wtype|x11|none] [--contacts DIR] [--mirror auto|manual|off] [--adb PATH] \
[--scrcpy PATH] [--scrcpy-arg ARG]... [--control PATH]
       kdeconnect-rs ctl [--control PATH] <command...>
       kdeconnect-rs session lock|unlock";

struct Args {
    config: PathBuf,
    name: Option<String>,
    downloads: PathBuf,
    peers: Vec<Peer>,
    sftp_dirs: Vec<PathBuf>,
    mirror: kdeconnect_rs::mirror::Options,
    accept_remote: RemotePolicy,
    mdns: bool,
    bluetooth: bool,
    relay: Option<String>,
    relay_group: Option<String>,
    relay_key: Option<String>,
    control: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let mut args = Args {
        config: home.join(".config/kdeconnect-rs"),
        name: None,
        downloads: home.join("Downloads"),
        peers: Vec::new(),
        sftp_dirs: Vec::new(),
        mirror: Default::default(),
        accept_remote: RemotePolicy::Paired,
        mdns: true,
        bluetooth: true,
        relay: None,
        relay_group: None,
        relay_key: None,
        control: None,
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
            "--input" => kdeconnect_rs::input::configure(&value()?),
            "--contacts" => kdeconnect_rs::messages::set_contacts_dir(std::path::Path::new(&value()?)),
            "--sftp-dir" => args.sftp_dirs.push(PathBuf::from(value()?)),
            "--mirror" => args.mirror.mode = kdeconnect_rs::mirror::Mode::parse(&value()?)?,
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
        match kdeconnect_rs::session::lock(unlock) {
            Ok(how) => println!("{how}"),
            Err(e) => {
                eprintln!("{e}");
                // Run from the phone, nobody sees stderr: say it on the desktop.
                let what = if unlock { "unlock" } else { "lock" };
                let _ = std::process::Command::new("notify-send")
                    .args(["-a", "Rust-connect", &format!("Could not {what} the screen"), &e])
                    .status();
                std::process::exit(1);
            }
        }
        return;
    }
    if argv.get(1).map(String::as_str) == Some("ctl") {
        let (path, words) = match argv.get(2).map(String::as_str) {
            Some("--control") if argv.len() > 3 => (PathBuf::from(&argv[3]), &argv[4..]),
            _ => (kdeconnect_rs::control::default_path(), &argv[2..]),
        };
        if words.is_empty() {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
        let quiet = std::time::Duration::from_millis(700);
        let command = kdeconnect_rs::control::one_line(words);
        if let Err(e) = kdeconnect_rs::control::ctl(&path, &command, quiet).await {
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
    kdeconnect_rs::messages::set_data_dir(&args.config);
    kdeconnect_rs::browse::set_key_file(&args.config.join("private_key.pem"));
    let mut mirror = args.mirror.clone();
    mirror.store = Some(args.config.clone());
    kdeconnect_rs::mirror::configure(mirror);
    kdeconnect_rs::session::watch();
    let config = match Config::load_or_create(&args.config, args.name.as_deref()) {
        Ok(c) => Arc::new(c),
        Err(e) => {
            eprintln!("cannot load {}: {e}", args.config.display());
            std::process::exit(1);
        }
    };
    let (link_tx, link_rx) = mpsc::unbounded_channel();
    // Peers given as addresses may connect from public addresses; host names are added
    // once resolved.
    let peer_ips = args.peers.iter().filter_map(|p| p.host.parse().ok()).collect();
    let provider = LanLinkProvider::new(config.clone(), peer_ips, link_tx.clone())
        .with_remote_policy(args.accept_remote);
    if let Err(e) = provider.start().await {
        eprintln!("cannot start the LAN backend: {e}");
        std::process::exit(1);
    }
    let mdns = if args.mdns {
        match Mdns::start(provider.clone()) {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("mDNS is off: {e}");
                None
            }
        }
    } else {
        None
    };
    let relay = match (&args.relay, &args.relay_group) {
        (Some(address), Some(group)) => match RelayClient::new(address, group, args.relay_key.clone()) {
            Ok(r) => {
                tokio::spawn(r.clone().run(provider.clone()));
                Some(r)
            }
            Err(e) => {
                eprintln!("--relay: {e}");
                std::process::exit(2);
            }
        },
        _ => None,
    };
    #[cfg(feature = "bluetooth")]
    let bluetooth = if args.bluetooth {
        kdeconnect_rs::bluetooth::BluetoothLinkProvider::start(config.clone(), link_tx.clone()).await
    } else {
        None
    };
    #[cfg(not(feature = "bluetooth"))]
    let _ = args.bluetooth;
    println!(
        "ready {} tcp={} cert={}",
        config.device_id,
        provider.tcp_port().unwrap_or(0),
        config::certificate_hash(&config.cert_der)
    );

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let control_tx = cmd_tx.clone();
    tokio::spawn(async move {
        let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            match Command::parse(&line) {
                Ok(c) => {
                    if cmd_tx.send(c).is_err() {
                        break;
                    }
                }
                Err(e) if e.is_empty() => {}
                Err(e) => println!("error {e}"),
            }
        }
        // Without stdin the client keeps running until it is stopped.
        std::future::pending::<()>().await;
    });
    if let Some(path) = &args.control
        && let Err(e) = kdeconnect_rs::control::listen(path, control_tx)
    {
        eprintln!("--control {}: {e}", path.display());
        std::process::exit(1);
    }
    let sftp_storage = if args.sftp_dirs.is_empty() {
        None
    } else {
        match Storage::new(&args.sftp_dirs) {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("--sftp-dir: {e}");
                std::process::exit(2);
            }
        }
    };
    let refresh = {
        let relay = relay.clone();
        #[cfg(feature = "bluetooth")]
        let bluetooth = bluetooth.clone();
        move || {
            if let Some(r) = &relay {
                r.refresh();
            }
            #[cfg(feature = "bluetooth")]
            if let Some(b) = &bluetooth {
                b.refresh();
            }
        }
    };
    tokio::spawn(discovery::maintain(provider.clone(), args.peers.clone(), refresh.clone()));
    let mut core = Core::new(config, provider, args.downloads, sftp_storage);
    core.add_refresher(refresh);
    core.run(link_rx, cmd_rx).await;
    kdeconnect_rs::mirror::shutdown();
    if let Some(m) = &mdns {
        m.stop();
    }
    // The stdin reader blocks a thread the runtime would wait for on shutdown.
    std::process::exit(0);
}
