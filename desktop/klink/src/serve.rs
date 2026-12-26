//! Starts the client: links (LAN, mDNS, relay, Bluetooth), the control socket and the core.
//! The desktop binary and the phone app (ADR-044) both start it here.

use std::path::PathBuf;
use std::sync::Arc;

use tokio::io::AsyncBufReadExt;
use tokio::sync::mpsc;

use crate::config::{self, Config};
use crate::core::{Command, Core};
use crate::discovery::{self, Mdns, Peer};
use crate::lan::{LanLinkProvider, RemotePolicy};
use crate::relay::RelayClient;
use crate::sftp::Storage;

/// What `klink` runs with: the desktop's command-line options, or the phone app's settings.
pub struct Options {
    pub config: PathBuf,
    pub name: Option<String>,
    pub downloads: PathBuf,
    pub peers: Vec<Peer>,
    pub sftp_dirs: Vec<PathBuf>,
    /// Where synced folders that another device offers are made.
    pub sync_dir: PathBuf,
    pub mirror: crate::mirror::Options,
    pub accept_remote: RemotePolicy,
    pub mdns: bool,
    pub bluetooth: bool,
    pub relay: Option<String>,
    pub relay_group: Option<String>,
    pub relay_key: Option<String>,
    pub control: Option<PathBuf>,
}

/// Runs until `quit`. With `read_stdin` commands are also read from stdin, one per line.
pub async fn serve(o: Options, read_stdin: bool) -> Result<(), String> {
    // Before anything is read, written or opened. The installer starts the tray and the window at
    // the same moment, and each starts a service when none answers yet.
    let _only = match o.control.as_deref().map(crate::control::only_one) {
        Some(Ok(None)) => return Err("klink is already running".into()),
        Some(Err(e)) => return Err(format!("cannot lock --control: {e}")),
        Some(Ok(lock)) => lock,
        None => None,
    };
    crate::messages::set_data_dir(&o.config);
    crate::browse::set_key_file(&o.config.join("private_key.pem"));
    let mut mirror = o.mirror.clone();
    mirror.store = Some(o.config.clone());
    crate::mirror::configure(mirror);
    crate::session::watch();
    let config = match Config::load_or_create(&o.config, o.name.as_deref()) {
        Ok(c) => Arc::new(c),
        Err(e) => {
            return Err(format!("cannot load {}: {e}", o.config.display()));
        }
    };
    crate::monitor::configure(&o.config);
    crate::sync::configure(&o.config, &config.device_id, &o.sync_dir);
    let (link_tx, link_rx) = mpsc::unbounded_channel();
    // Peers given as addresses may connect from public addresses; host names are added
    // once resolved.
    let peer_ips = o.peers.iter().filter_map(|p| p.host.parse().ok()).collect();
    let provider =
        LanLinkProvider::new(config.clone(), peer_ips, link_tx.clone()).with_remote_policy(o.accept_remote);
    if let Err(e) = provider.start().await {
        return Err(format!("cannot start the LAN backend: {e}"));
    }
    let mdns = if o.mdns {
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
    let relay_info = match (&o.relay, &o.relay_group) {
        (Some(address), Some(group)) => {
            Some(crate::qr::RelayInfo { address: address.clone(), group: group.clone(), key: o.relay_key.clone() })
        }
        _ => None,
    };
    let relay = match &relay_info {
        Some(info) => match RelayClient::new(&info.address, &info.group, info.key.clone()) {
            Ok(r) => {
                tokio::spawn(r.clone().run(provider.clone()));
                Some(r)
            }
            Err(e) => {
                return Err(format!("--relay: {e}"));
            }
        },
        None => None,
    };
    #[cfg(all(feature = "bluetooth", any(target_os = "linux", windows)))]
    let bluetooth = if o.bluetooth {
        crate::bluetooth::BluetoothLinkProvider::start(config.clone(), link_tx.clone()).await
    } else {
        None
    };
    #[cfg(not(all(feature = "bluetooth", any(target_os = "linux", windows))))]
    let _ = o.bluetooth;
    println!(
        "ready {} tcp={} cert={}",
        config.device_id,
        provider.tcp_port().unwrap_or(0),
        config::certificate_hash(&config.cert_der)
    );

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let control_tx = cmd_tx.clone();
    if read_stdin {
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
    }
    if let Some(path) = &o.control
        && let Err(e) = crate::control::listen(path, control_tx)
    {
        return Err(format!("--control {}: {e}", path.display()));
    }
    let sftp_storage = if o.sftp_dirs.is_empty() {
        None
    } else {
        match Storage::new(&o.sftp_dirs) {
            Ok(s) => Some(s),
            Err(e) => {
                return Err(format!("--sftp-dir: {e}"));
            }
        }
    };
    let refresh = {
        let relay = relay.clone();
        #[cfg(all(feature = "bluetooth", any(target_os = "linux", windows)))]
        let bluetooth = bluetooth.clone();
        move || {
            if let Some(r) = &relay {
                r.refresh();
            }
            #[cfg(all(feature = "bluetooth", any(target_os = "linux", windows)))]
            if let Some(b) = &bluetooth {
                b.refresh();
            }
        }
    };
    tokio::spawn(discovery::maintain(provider.clone(), o.peers.clone(), refresh.clone()));
    let relay_provider = provider.clone();
    let mut core = Core::new(config, provider, o.downloads, sftp_storage);
    core.set_relay(relay_info, move |info| {
        let client = RelayClient::new(&info.address, &info.group, info.key.clone())?;
        tokio::spawn(client.run(relay_provider.clone()));
        Ok(())
    });
    core.add_refresher(refresh);
    core.run(link_rx, cmd_rx).await;
    crate::mirror::shutdown();
    crate::clips::shutdown();
    if let Some(m) = &mdns {
        m.stop();
    }
    Ok(())
}
