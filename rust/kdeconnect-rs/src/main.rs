//! `kdeconnect-rs`: a command-line KDE Connect client.
//!
//! Commands are read from stdin, one per line (`devices`, `refresh`, `pair <device>`,
//! `accept <device>`, `reject <device>`, `unpair <device>`, `ping <device> [message]`,
//! `clip <text>`, `battery <charge> <0|1>`, `share <device> <path>`,
//! `share-text <device> <text>`, `share-url <device> <url>`, `quit`). With `--sftp-dir` the
//! desktop can browse those folders over SFTP; with `--contacts` it syncs the vCards in that
//! folder, and messages are kept in the config folder (`sms-receive`, `sms-list`). `help` lists
//! every command. A paired phone plugged in over USB with USB debugging allowed is mirrored
//! with scrcpy (`--mirror auto|manual|off`, see `mirror.rs`). Events are written to stdout,
//! one per line.

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;

use kdeconnect_rs::config::{self, Config};
use kdeconnect_rs::core::{Command, Core};
use kdeconnect_rs::lan::LanLinkProvider;
use kdeconnect_rs::sftp::Storage;
use tokio::io::AsyncBufReadExt;
use tokio::sync::mpsc;

const USAGE: &str = "usage: kdeconnect-rs [--config DIR] [--name NAME] [--downloads DIR] [--peer IP]... [--sftp-dir DIR]... [--input auto|uinput|wtype|x11|none] [--contacts DIR] [--mirror auto|manual|off] [--adb PATH] [--scrcpy PATH] [--scrcpy-arg ARG]...";

struct Args {
    config: PathBuf,
    name: Option<String>,
    downloads: PathBuf,
    peers: Vec<IpAddr>,
    sftp_dirs: Vec<PathBuf>,
    mirror: kdeconnect_rs::mirror::Options,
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
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{arg} needs a value\n{USAGE}"));
        match arg.as_str() {
            "--config" => args.config = PathBuf::from(value()?),
            "--name" => args.name = Some(value()?),
            "--downloads" => args.downloads = PathBuf::from(value()?),
            "--peer" => args.peers.push(value()?.parse().map_err(|e| format!("--peer: {e}"))?),
            "--input" => kdeconnect_rs::input::configure(&value()?),
            "--contacts" => kdeconnect_rs::messages::set_contacts_dir(std::path::Path::new(&value()?)),
            "--sftp-dir" => args.sftp_dirs.push(PathBuf::from(value()?)),
            "--mirror" => args.mirror.mode = kdeconnect_rs::mirror::Mode::parse(&value()?)?,
            "--adb" => args.mirror.adb = value()?,
            "--scrcpy" => args.mirror.scrcpy = value()?,
            "--scrcpy-arg" => args.mirror.scrcpy_args.get_or_insert_with(Vec::new).push(value()?),
            "-h" | "--help" => return Err(USAGE.into()),
            _ => return Err(format!("unknown argument {arg}\n{USAGE}")),
        }
    }
    Ok(args)
}

#[tokio::main]
async fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    kdeconnect_rs::messages::set_data_dir(&args.config);
    let mut mirror = args.mirror.clone();
    mirror.store = Some(args.config.clone());
    kdeconnect_rs::mirror::configure(mirror);
    let config = match Config::load_or_create(&args.config, args.name.as_deref()) {
        Ok(c) => Arc::new(c),
        Err(e) => {
            eprintln!("cannot load {}: {e}", args.config.display());
            std::process::exit(1);
        }
    };
    let (link_tx, link_rx) = mpsc::unbounded_channel();
    let provider = LanLinkProvider::new(config.clone(), args.peers, link_tx);
    if let Err(e) = provider.start().await {
        eprintln!("cannot start the LAN backend: {e}");
        std::process::exit(1);
    }
    println!(
        "ready {} tcp={} cert={}",
        config.device_id,
        provider.tcp_port().unwrap_or(0),
        config::certificate_hash(&config.cert_der)
    );

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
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
    Core::new(config, provider, args.downloads, sftp_storage).run(link_rx, cmd_rx).await;
    kdeconnect_rs::mirror::shutdown();
    // The stdin reader blocks a thread the runtime would wait for on shutdown.
    std::process::exit(0);
}
