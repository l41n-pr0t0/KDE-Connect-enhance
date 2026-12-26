//! The client's devices: the parts of `Device.kt` and `KdeConnect.kt` that route packets to
//! pairing and plugins, driven by link events, pairing timers and user commands on one task.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use klink_protocol::NetworkPacket;
use klink_protocol::identity::{DeviceIdentity, PACKET_TYPE_PAIR};
use tokio::sync::mpsc;

use crate::failure::Failure;
use crate::config::{self, Config, TrustedDevice};
use crate::lan::{IncomingPayload, LanLinkProvider, Link, LinkEvent};
use crate::more::{self, Clip, Out, Target};
use crate::pairing::{PairState, PairingHandler, PairingHost};
use crate::plugins::{self, BatteryInfo, Clipboard, PluginEvent};
use crate::queue::{Queue, What};
use crate::sftp::{self as sftpd, SftpServer, Storage};
use crate::share::{self, Received};
use klink_protocol::sftp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Devices,
    Refresh,
    /// A new name for this computer (`rename <name>`): saved, then the service restarts.
    Rename(String),
    /// Connect to a device by address or host name, on any network (`connect <host[:port]>`).
    Connect(String),
    Pair(String),
    PairQr,
    PairQrCancel,
    PairQrScan(String),
    RelayStatus,
    RelayClear,
    Accept(String),
    Reject(String),
    Unpair(String),
    /// The features turned off for a device (`features <device>`).
    Features(String),
    /// Turns a feature on or off for a device (`feature <device> <key> on|off`).
    Feature(String, String, bool),
    Ping(String, Option<String>),
    /// Where received files go (`downloads`), and another folder for them (`downloads-set <folder>|default`).
    Downloads(Option<String>),
    /// A local clipboard change, sent to every paired device (text + optional HTML).
    Clip(String, Option<String>),
    /// A file to a device (`share <device> <path>`).
    ShareFile(String, PathBuf),
    ShareText(String, String),
    ShareUrl(String, String),
    /// This device's battery, sent to every paired device.
    Battery(BatteryInfo),
    /// The offline transfer queue (`queue`), and emptying it (`queue-clear [device]`).
    Queue,
    QueueClear(Option<String>),
    /// A command of one of the plugins in `more`: its word and the rest of the line.
    More(String, String),
    Help,
    Quit,
}

impl Command {
    pub fn parse(line: &str) -> Result<Command, String> {
        let line = line.trim_end_matches(['\r', '\n']);
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let need = |what: &str| {
            if rest.is_empty() { Err(format!("usage: {word} {what}")) } else { Ok(rest.to_string()) }
        };
        Ok(match word {
            "devices" => Command::Devices,
            "refresh" => Command::Refresh,
            "rename" => Command::Rename(crate::control::text_arg(&need("<name>")?)),
            "connect" => Command::Connect(need("<host[:port]>")?),
            "pair" => Command::Pair(need("<device>")?),
            "pair-qr" => Command::PairQr,
            "pair-qr-cancel" => Command::PairQrCancel,
            "pair-qr-scan" => Command::PairQrScan(need("<uri>")?),
            "relay-status" => Command::RelayStatus,
            "relay-clear" => Command::RelayClear,
            "accept" => Command::Accept(need("<device>")?),
            "reject" => Command::Reject(need("<device>")?),
            "unpair" => Command::Unpair(need("<device>")?),
            "features" => Command::Features(need("<device>")?),
            "feature" => {
                let rest = need("<device> <feature> on|off")?;
                match rest.split_whitespace().collect::<Vec<_>>()[..] {
                    [dev, key, "on"] => Command::Feature(dev.into(), key.into(), true),
                    [dev, key, "off"] => Command::Feature(dev.into(), key.into(), false),
                    _ => return Err("usage: feature <device> <feature> on|off".into()),
                }
            }
            "ping" => {
                let rest = need("<device> [message]")?;
                match rest.split_once(' ') {
                    Some((dev, msg)) => Command::Ping(dev.into(), Some(msg.into())),
                    None => Command::Ping(rest, None),
                }
            }
            "clip" => {
                let (text, html) = crate::clips::parse_clip_arg(&need("<text>")?);
                Command::Clip(text, html)
            }
            "share" | "share-text" | "share-url" => {
                let rest = need("<device> <path|text|url>")?;
                let (dev, what) = rest.split_once(' ').ok_or(format!("usage: {word} <device> <what>"))?;
                let (dev, what) = (dev.to_string(), what.to_string());
                match word {
                    "share" => Command::ShareFile(dev, PathBuf::from(what)),
                    "share-text" => Command::ShareText(dev, crate::control::text_arg(&what)),
                    _ => Command::ShareUrl(dev, what),
                }
            }
            "battery" => {
                let rest = need("<charge> <charging:0|1>")?;
                let mut it = rest.split_whitespace();
                let charge = it.next().and_then(|c| c.parse().ok()).ok_or("bad charge")?;
                let charging = matches!(it.next(), Some("1" | "true"));
                Command::Battery(BatteryInfo {
                    current_charge: charge,
                    is_charging: charging,
                    threshold_event: 0,
                })
            }
            "queue" => Command::Queue,
            "downloads" => Command::Downloads(None),
            "downloads-set" => Command::Downloads(Some(crate::control::text_arg(&need("<folder>|default")?))),
            "queue-clear" => Command::QueueClear((!rest.trim().is_empty()).then(|| rest.trim().to_string())),
            "quit" | "exit" => Command::Quit,
            "help" => Command::Help,
            "" => return Err(String::new()),
            _ => Command::More(word.to_string(), rest.to_string()),
        })
    }
}

/// A line for whoever drives the client; one event per line on stdout and to the control
/// socket's connections.
pub fn emit(line: String) {
    println!("{line}");
    crate::control::publish(&line);
}

#[cfg(unix)]
fn is_pipe(path: &std::path::Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| std::os::unix::fs::FileTypeExt::is_fifo(&m.file_type()))
}

/// By name only: just asking Windows about a pipe connects to it.
#[cfg(not(unix))]
fn is_pipe(path: &std::path::Path) -> bool {
    path.to_string_lossy().starts_with(r"\\.\pipe\")
}

/// Writes a plugin's incoming payload to `path` (through a temporary file), then prints `done`.
async fn save_payload(mut payload: IncomingPayload, path: PathBuf, size: i64, done: String) {
    // A named pipe (the phone's sound) is written as it arrives: no temporary file.
    let pipe = is_pipe(&path);
    let tmp = if pipe { path.clone() } else { path.with_extension("part") };
    let result = async {
        if let Some(dir) = path.parent().filter(|_| !pipe) {
            tokio::fs::create_dir_all(dir).await?;
        }
        let mut out = if pipe {
            tokio::fs::OpenOptions::new().write(true).open(&tmp).await?
        } else {
            tokio::fs::File::create(&tmp).await?
        };
        let n = crate::share::copy_until_closed(&mut payload, &mut out).await?;
        tokio::io::AsyncWriteExt::flush(&mut out).await?;
        if size >= 0 && i64::try_from(n).unwrap_or(i64::MAX) < size {
            return Err(std::io::Error::other(format!("received {n} of {size} bytes")));
        }
        if pipe { Ok(()) } else { tokio::fs::rename(&tmp, &path).await }
    }
    .await;
    match result {
        Ok(()) => emit(done),
        Err(e) => {
            if !pipe {
                let _ = tokio::fs::remove_file(&tmp).await;
            }
            emit(format!("error payload {}", json(&e.to_string())));
        }
    }
}

fn lock(q: &std::sync::Mutex<Queue>) -> std::sync::MutexGuard<'_, Queue> {
    q.lock().unwrap_or_else(|e| e.into_inner())
}

fn json(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

fn id_of(identity: &DeviceIdentity) -> String {
    identity.id.clone()
}

/// `getLocalIpAddress`: here, the address this machine uses to reach the device.
fn local_ip_toward(peer: std::net::SocketAddr) -> Option<String> {
    let socket = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(peer).ok()?;
    Some(socket.local_addr().ok()?.ip().to_string())
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

struct Device {
    identity: DeviceIdentity,
    certificate: Vec<u8>,
    link: Option<Link>,
    /// Other links to the device, by any transport, that take over when `link` is lost.
    spare_links: Vec<Link>,
    address: Option<std::net::SocketAddr>,
    pairing: PairingHandler,
    timer_generation: u64,
}

pub struct Core {
    downloads: crate::downloads::Downloads,
    /// The folders the SFTP server shares, if any.
    sftp_storage: Option<Storage>,
    /// Each device's running SFTP server.
    sftp_servers: std::collections::HashMap<String, SftpServer>,
    /// The plugins added after wave 3.
    more: Vec<Box<dyn more::Plugin>>,
    /// The running upload job of each device, fed new files through its channel.
    uploads: std::collections::HashMap<String, mpsc::UnboundedSender<Vec<PathBuf>>>,
    /// Shares waiting for their device to come back.
    queue: Arc<std::sync::Mutex<Queue>>,
    config: Arc<Config>,
    provider: Arc<LanLinkProvider>,
    /// What `refresh` also asks of the other backends (relay, Bluetooth).
    refreshers: Vec<Box<dyn Fn() + Send>>,
    /// Active desktop QR pairing token + expiry (unix ms).
    qr_token: Option<(String, i64)>,
    /// Phone-side pending QR scans: device_id -> (cert_fp_hex, token, exp_ms).
    qr_pending: BTreeMap<String, (String, String, i64)>,
    /// Configured relay settings (included in QR codes when set on desktop).
    relay_info: Option<crate::qr::RelayInfo>,
    /// Starts a relay client dynamically when a scanned QR carries relay settings.
    relay_starter: Option<Box<dyn Fn(crate::qr::RelayInfo) -> Result<(), String> + Send>>,
    devices: BTreeMap<String, Device>,
    /// Each device's last battery report (charge, charging), shown by `devices` for the panel.
    batteries: BTreeMap<String, (i32, bool)>,
    clipboard: Clipboard,
    timer_tx: mpsc::UnboundedSender<(String, u64)>,
    timer_rx: mpsc::UnboundedReceiver<(String, u64)>,
    /// Messages from the plugins' background tasks, by plugin index.
    local_tx: mpsc::UnboundedSender<(usize, more::LocalMsg)>,
    local_rx: mpsc::UnboundedReceiver<(usize, more::LocalMsg)>,
}

/// The `onCreate` of the plugins that send something when they load for a paired device.
fn plugins_loaded(link: &Link, clipboard: &Clipboard) {
    if crate::clips::can_auto_send(&link.device_id)
        && let Some(np) = clipboard.connect_packet()
    {
        link.send(&np);
    }
    link.send(&sftp::server_stopped_packet());
}

/// `PairingCallback` and the `Device` parts the pairing handler uses.
struct Host<'a> {
    config: &'a Config,
    device: &'a mut Device,
    clipboard: &'a Clipboard,
    timer_tx: &'a mpsc::UnboundedSender<(String, u64)>,
    /// Set when the device's plugins load or unload with pairing.
    loaded: bool,
    unloaded: bool,
    /// Set by `incomingPairRequest`; reported once the handler's new state is stored, since
    /// the verification key depends on it.
    incoming_request: bool,
}

impl PairingHost for Host<'_> {
    fn protocol_version(&self) -> i32 {
        self.device.identity.protocol_version
    }
    fn is_reachable(&self) -> bool {
        self.device.link.is_some()
    }
    fn send(&mut self, np: NetworkPacket) -> bool {
        self.device.link.as_ref().is_some_and(|l| l.send(&np))
    }
    fn start_timer(&mut self, secs: u64) {
        self.device.timer_generation += 1;
        let (id, generation, tx) =
            (self.device.identity.id.clone(), self.device.timer_generation, self.timer_tx.clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(secs)).await;
            let _ = tx.send((id, generation));
        });
    }
    fn cancel_timer(&mut self) {
        self.device.timer_generation += 1;
    }
    fn now_secs(&self) -> i64 {
        now_millis() / 1000
    }
    fn incoming_pair_request(&mut self) {
        self.incoming_request = true;
    }
    fn pairing_failed(&mut self, error: Failure) {
        emit(format!("pair-failed {} {} {}", self.device.identity.id, error.code, json(&error.detail)));
    }
    fn pairing_successful(&mut self) -> Result<(), String> {
        let d = &self.device;
        let trusted = TrustedDevice {
            device_id: d.identity.id.clone(),
            device_name: d.identity.name.clone(),
            device_type: d.identity.device_type.name().into(),
            protocol_version: d.identity.protocol_version,
            certificate: config::encode_certificate(&d.certificate),
        };
        self.config.save_trusted(&trusted).map_err(|e| e.to_string())?;
        emit(format!("paired {}", d.identity.id));
        // The plugins load for the newly paired device.
        if let Some(link) = &d.link {
            plugins_loaded(link, self.clipboard);
            self.loaded = true;
        }
        Ok(())
    }
    fn unpaired(&mut self) {
        self.config.remove_trusted(&self.device.identity.id);
        emit(format!("unpaired {}", self.device.identity.id));
        self.unloaded = true;
    }
}

/// `PairingHandler.verificationKey()` for a device.
fn verification_key(config: &Config, device: &Device) -> Option<String> {
    let mine = config::cert_public_key(&config.cert_der)?;
    let peer = config::cert_public_key(&device.certificate)?;
    device.pairing.verification_key(device.identity.protocol_version, &mine, &peer)
}

impl Core {
    pub fn new(
        config: Arc<Config>,
        provider: Arc<LanLinkProvider>,
        downloads: PathBuf,
        sftp_storage: Option<Storage>,
    ) -> Self {
        let (timer_tx, timer_rx) = mpsc::unbounded_channel();
        let (local_tx, local_rx) = mpsc::unbounded_channel();
        let mut core = Core {
            downloads: crate::downloads::Downloads::new(downloads, config.dir()),
            sftp_storage,
            sftp_servers: Default::default(),
            more: more::all(),
            uploads: Default::default(),
            queue: Arc::new(std::sync::Mutex::new({
                crate::features::load(config.dir());
                crate::clips::load(config.dir());
                crate::photos::load(config.dir());
                Queue::load(config.dir())
            })),
            config,
            provider,
            devices: BTreeMap::new(),
            batteries: BTreeMap::new(),
            clipboard: Clipboard::default(),
            timer_tx,
            timer_rx,
            refreshers: Vec::new(),
            qr_token: None,
            qr_pending: BTreeMap::new(),
            relay_info: None,
            relay_starter: None,
            local_tx,
            local_rx,
        };
        // Paired devices are known before they are reachable.
        for t in core.config.trusted_devices() {
            let Some(certificate) = t.certificate_der() else {
                continue;
            };
            core.devices.insert(
                t.device_id.clone(),
                Device {
                    identity: DeviceIdentity {
                        id: t.device_id,
                        name: t.device_name,
                        device_type: klink_protocol::identity::DeviceType::from_name(&t.device_type),
                        protocol_version: t.protocol_version,
                        incoming_capabilities: None,
                        outgoing_capabilities: None,
                    },
                    certificate,
                    link: None,
                    spare_links: Vec::new(),
                    address: None,
                    pairing: PairingHandler::new(PairState::Paired),
                    timer_generation: 0,
                },
            );
        }
        core
    }

    /// Adds something `refresh` does besides the LAN broadcast.
    pub fn add_refresher(&mut self, f: impl Fn() + Send + 'static) {
        self.refreshers.push(Box::new(f));
    }

    pub fn set_relay(&mut self, info: Option<crate::qr::RelayInfo>, starter: impl Fn(crate::qr::RelayInfo) -> Result<(), String> + Send + 'static) {
        self.relay_info = info;
        self.relay_starter = Some(Box::new(starter));
    }

    /// Runs until `quit` or until the command channel closes.
    pub async fn run(
        mut self,
        mut links: mpsc::UnboundedReceiver<LinkEvent>,
        mut commands: mpsc::UnboundedReceiver<Command>,
    ) {
        self.more_devices();
        for (index, plugin) in self.more.iter_mut().enumerate() {
            plugin.start(more::Local { index, tx: self.local_tx.clone() });
        }
        loop {
            tokio::select! {
                Some((index, msg)) = self.local_rx.recv() => {
                    if let Some(plugin) = self.more.get_mut(index) {
                        let mut out = plugin.local(msg);
                        let device = out.device.take();
                        self.apply(device.as_deref(), out);
                    }
                }
                Some(event) = links.recv() => self.link_event(event),
                Some((id, generation)) = self.timer_rx.recv() => self.timer_fired(&id, generation),
                command = commands.recv() => match command {
                    Some(Command::Quit) | None => break,
                    Some(command) => self.command(command).await,
                },
            }
        }
        for device in self.devices.values() {
            if let Some(link) = &device.link {
                link.disconnect();
            }
        }
    }

    /// Runs `f` on a device's pairing handler with the device as its host.
    fn with_pairing(&mut self, id: &str, f: impl FnOnce(&mut PairingHandler, &mut Host<'_>)) {
        let Some(device) = self.devices.get_mut(id) else {
            return;
        };
        let mut handler = device.pairing.clone();
        let mut host = Host {
            config: &self.config,
            device,
            clipboard: &self.clipboard,
            timer_tx: &self.timer_tx,
            incoming_request: false,
            loaded: false,
            unloaded: false,
        };
        let before = handler.state;
        f(&mut handler, &mut host);
        let incoming = host.incoming_request;
        let (loaded, unloaded) = (host.loaded, host.unloaded);
        device.pairing = handler;
        let key = || verification_key(&self.config, device).unwrap_or_default();
        if incoming {
            emit(format!("pair-request {id} key={} name={}", key(), json(&device.identity.name)));
            // On Linux the panel widget says so; here nothing else does while the window is closed.
            #[cfg(windows)]
            crate::wintoast::show(
                "",
                &format!("{} wants to pair", device.identity.name),
                &format!("Key: {}. Open Knit to accept.", key()),
                "pair",
            );
        } else if before != PairState::Requested && device.pairing.state == PairState::Requested {
            emit(format!("pair-requested {id} key={}", key()));
        }
        if device.link.is_none() && device.pairing.state != PairState::Paired {
            self.devices.remove(id);
        }
        if loaded {
            self.more_loaded(id);
        }
        if unloaded {
            self.more_unloaded(id);
        }
        if before != self.devices.get(id).map_or(PairState::NotPaired, |d| d.pairing.state) {
            self.more_devices();
        }
    }

    fn link_event(&mut self, event: LinkEvent) {
        match event {
            LinkEvent::Connected { info, link, updated } => {
                let id = info.identity.id.clone();
                let trusted = self.config.trusted(&id).is_some();
                emit(format!(
                    "connected {id} v{} {} name={} via={}",
                    info.identity.protocol_version,
                    info.endpoint,
                    json(&info.identity.name),
                    info.transport.name()
                ));
                let device = self.devices.entry(id).or_insert_with(|| Device {
                    identity: info.identity.clone(),
                    certificate: info.certificate.clone(),
                    link: None,
                    spare_links: Vec::new(),
                    address: None,
                    pairing: PairingHandler::new(if trusted {
                        PairState::Paired
                    } else {
                        PairState::NotPaired
                    }),
                    timer_generation: 0,
                });
                device.spare_links.retain(|l| l.is_open() && l.link_id != link.link_id);
                if let Some(current) = &device.link
                    && current.is_open()
                    && current.transport != link.transport
                    && current.transport.priority() > link.transport.priority()
                {
                    // A better link carries the packets; this one waits as a spare.
                    if device.certificate == info.certificate {
                        device.spare_links.push(link);
                    } else {
                        link.disconnect();
                    }
                    return;
                }
                let was_reachable = device.link.as_ref().is_some_and(|l| l.is_open());
                let mut updated = updated;
                if let Some(old) = device.link.take()
                    && old.transport != link.transport
                    && old.is_open()
                {
                    // Moving to a better transport is not a new connection for the plugins.
                    updated = true;
                    device.spare_links.push(old);
                }
                device.identity = info.identity;
                device.certificate = info.certificate;
                if info.address.is_some() || link.transport != crate::lan::Transport::Bluetooth {
                    device.address = info.address;
                }
                if let Some(server) = self.sftp_servers.get(&id_of(&device.identity)) {
                    server.set_device_certificate(device.certificate.clone());
                }
                device.link = Some(link);
                let connected_id = id_of(&device.identity);
                let connected_cert = device.certificate.clone();
                let connected_state = device.pairing.state;
                if device.pairing.state == PairState::Paired
                    && !(updated && was_reachable)
                    && let Some(link) = &device.link
                {
                    plugins_loaded(link, &self.clipboard);
                    let id = id_of(&device.identity);
                    self.more_loaded(&id);
                }
                if let Some((fp, tok, exp)) = self.qr_pending.remove(&connected_id) {
                    if now_millis() > exp + crate::qr::CLOCK_SKEW_MS {
                        emit(format!("error pair-qr expired {connected_id}"));
                    } else if crate::qr::cert_fingerprint_hex(&connected_cert) != fp {
                        if let Some(bad) = self.devices.get_mut(&connected_id).and_then(|d| d.link.take()) {
                            bad.disconnect();
                        }
                        emit(format!("error pair-qr cert-mismatch {connected_id}"));
                    } else if connected_state != PairState::Paired {
                        self.with_pairing(&connected_id, |p, host| p.request_pairing_with_token(&tok, host));
                    }
                }
            }
            LinkEvent::Lost { device_id, link_id } => {
                let Some(device) = self.devices.get_mut(&device_id) else {
                    return;
                };
                device.spare_links.retain(|l| l.link_id != link_id && l.is_open());
                if device.link.as_ref().is_some_and(|l| l.link_id == link_id) {
                    device.link = None;
                    // The best spare link takes over without the plugins noticing.
                    device.spare_links.sort_by_key(|l| std::cmp::Reverse(l.transport.priority()));
                    if !device.spare_links.is_empty() {
                        let next = device.spare_links.remove(0);
                        emit(format!("link {device_id} via={}", next.transport.name()));
                        if next.transport != crate::lan::Transport::Lan {
                            device.address = None;
                        }
                        device.link = Some(next);
                        return;
                    }
                    // The plugins are destroyed with the link: `SftpPlugin.onDestroy` stops the server.
                    self.sftp_servers.remove(&device_id);
                    emit(format!("disconnected {device_id}"));
                    if device.pairing.state != PairState::Paired {
                        self.devices.remove(&device_id);
                    }
                    self.more_unloaded(&device_id);
                }
            }
            LinkEvent::Packet { device_id, link_id: _, np, payload } => {
                return self.packet_received(&device_id, np, payload);
            }
        }
        self.more_devices();
    }

    /// Tells the plugins which devices are paired and where they are.
    fn more_devices(&mut self) {
        let paired: Vec<more::PairedDevice> = self
            .devices
            .values()
            .filter(|d| d.pairing.state == PairState::Paired)
            .map(|d| more::PairedDevice {
                id: d.identity.id.clone(),
                name: d.identity.name.clone(),
                address: d.link.as_ref().and(d.address).map(|a| a.ip()),
            })
            .collect();
        for plugin in &mut self.more {
            plugin.devices(&paired);
        }
    }

    /// `Device.onPacketReceived`.
    fn packet_received(&mut self, id: &str, np: NetworkPacket, payload: Option<IncomingPayload>) {
        // Debugging aid: every packet received, as sent (may hold personal data, so off by default).
        // A password never is, whatever is asked.
        if std::env::var_os("KLINK_LOG_PACKETS").is_some()
            && np.r#type != crate::unlock::PACKET_TYPE_UNLOCK_REQUEST
            && let Ok(line) = np.serialize()
        {
            eprintln!("[packet] {id} {}", line.trim_end());
        }
        if np.r#type == PACKET_TYPE_PAIR {
            let qr_tok = np.get_string("qrToken", "");
            if np.get_boolean("pair", false)
                && !qr_tok.is_empty()
                && let Some((expected, exp)) = self.qr_token.clone()
                && now_millis() <= exp + crate::qr::CLOCK_SKEW_MS
                && crate::qr::constant_time_eq(&qr_tok, &expected)
            {
                let mut accepted = false;
                self.with_pairing(id, |p, host| {
                    accepted = p.accept_qr_pairing(&np, host);
                });
                if accepted {
                    self.qr_token = None;
                }
                return;
            }
            self.with_pairing(id, |p, host| p.packet_received(&np, host));
            return;
        }
        let Some(device) = self.devices.get(id) else {
            return;
        };
        if device.pairing.state != PairState::Paired {
            // A packet from a device that thinks it is paired: unpair it.
            self.with_pairing(id, |p, host| p.unpair(host));
            return;
        }
        if !crate::features::allowed(id, &np.r#type) {
            return;
        }
        if np.r#type == sftp::PACKET_TYPE_SFTP_REQUEST {
            self.sftp_request(id, &np);
            return;
        }
        if np.r#type.starts_with("kdeconnect.share.request") {
            self.share_received(id, np, payload);
            return;
        }
        if let Some(plugin) = self.more.iter_mut().find(|p| p.incoming().contains(&np.r#type.as_str())) {
            if np.has_payload()
                && let Some(payload) = payload.and_then(|p| plugin.take_payload(id, &np, p))
                && let Some((path, done)) = plugin.payload_to(id, &np)
            {
                tokio::spawn(save_payload(payload, path, np.payload_size(), done));
            }
            let out = plugin.packet(id, &np);
            self.apply(Some(id), out);
            return;
        }
        let is_clip = matches!(
            np.r#type.as_str(),
            plugins::PACKET_TYPE_CLIPBOARD | plugins::PACKET_TYPE_CLIPBOARD_CONNECT
        );
        if is_clip && !crate::clips::can_receive(id) {
            return;
        }
        let saved_clipboard = is_clip.then(|| self.clipboard.clone());
        match plugins::packet_received(&np, &mut self.clipboard, now_millis()) {
            Some(PluginEvent::Ping(message)) => emit(format!("ping {id} {}", json(&message))),
            Some(PluginEvent::Battery(b)) => {
                self.batteries.insert(id.to_string(), (b.current_charge, b.is_charging));
                emit(format!(
                    "battery {id} charge={} charging={} threshold={}",
                    b.current_charge, b.is_charging, b.threshold_event
                ));
            }
            Some(PluginEvent::Clipboard { content, html, manual }) => {
                let pref = crate::clips::prefs(id);
                if !pref.can_receive() {
                    if let Some(old) = saved_clipboard {
                        self.clipboard = old;
                    }
                    return;
                }
                crate::clips::note_html(&content, html.as_deref());
                if pref.can_auto_receive() || manual {
                    let html_field = html.as_deref().map(|h| format!(" html={}", json(h))).unwrap_or_default();
                    emit(format!("clipboard {id} {}{html_field}", json(&content)));
                    // Onto this computer's clipboard too, as the desktop app does.
                    if let Err(e) = crate::session::set_clipboard_html(&content, html.as_deref()) {
                        emit(format!("error clipboard {id} {}", json(&e)));
                    }
                } else if let Some(old) = saved_clipboard {
                    self.clipboard = old;
                }
            }
            None => {}
        }
    }

    /// `SftpPlugin.onPacketReceived`.
    fn sftp_request(&mut self, id: &str, np: &NetworkPacket) {
        if !sftp::wants_browsing(np) {
            return;
        }
        let Some(device) = self.devices.get(id) else { return };
        let Some(link) = device.link.clone() else { return };
        let Some(storage) = self.sftp_storage.clone() else {
            link.send(&sftp::error_packet(sftpd::SFTP_NO_STORAGE_LOCATIONS_CONFIGURED));
            return;
        };
        let Some(local_ip) = device.address.and_then(local_ip_toward) else {
            link.send(&sftp::error_packet(sftpd::SFTP_COULD_NOT_DETERMINE_IP));
            return;
        };
        if !self.sftp_servers.contains_key(id) {
            match SftpServer::start(&self.config.key_pem, device.certificate.clone(), storage.clone()) {
                Ok(server) => {
                    self.sftp_servers.insert(id.to_string(), server);
                }
                Err(e) => {
                    emit(format!("sftp-failed {id} {}", json(&e.to_string())));
                    return;
                }
            }
        }
        let server = &self.sftp_servers[id];
        let password = server.regenerate_password();
        let port = i32::from(server.port);
        link.send(&sftp::server_packet(
            &local_ip,
            port,
            sftp::USER,
            &password,
            &storage.paths,
            &storage.names,
        ));
        emit(format!("sftp-started {id} port={port}"));
    }

    /// `SharePlugin.onPacketReceived`.
    fn share_received(&mut self, id: &str, np: NetworkPacket, payload: Option<IncomingPayload>) {
        match share::classify(&np) {
            Received::Text(text) => {
                emit(format!("share-text {id} {}", json(&text)));
                // The text is put on the clipboard, and a clipboard change goes to every
                // paired device, as on Android.
                self.local_clipboard_change(&text, None);
            }
            Received::Url(url) => emit(format!("share-url {id} {}", json(&url))),
            Received::Update { number_of_files, total_payload_size } => {
                emit(format!("share-update {id} files={number_of_files} bytes={total_payload_size}"));
            }
            Received::File => {
                let id = id.to_string();
                let (dir, missing) = self.downloads.folder();
                if let Some(chosen) = missing {
                    emit(self.downloads.line());
                    let text = format!("{} cannot be opened. Received files are in {}.", chosen.display(), dir.display());
                    crate::deskphone::notify("Folder not available", &text, "folder");
                }
                let name = np.get_string("filename", "");
                tokio::spawn(async move {
                    match share::receive_file(np, payload, &dir).await {
                        Ok((path, n)) => {
                            emit(format!("file-received {id} {n} {}", json(&path.to_string_lossy())))
                        }
                        Err(e) => emit(e.file_event("file-failed", &id, &name)),
                    }
                });
            }
            Received::Nothing => {}
        }
    }

    fn local_clipboard_change(&mut self, text: &str, html: Option<&str>) -> Option<usize> {
        if !self.clipboard.local_change_html(text, html, now_millis()) {
            return None;
        }
        crate::clips::note_html(text, html);
        let links: Vec<_> = self
            .devices
            .iter()
            .filter(|(id, d)| d.pairing.state == PairState::Paired && crate::clips::can_auto_send(id))
            .filter_map(|(_, d)| d.link.clone())
            .collect();
        for link in &links {
            link.send(&plugins::clipboard_packet_with_html(text, html, false));
        }
        Some(links.len())
    }

    fn paired_link(&self, query: &str) -> Option<(String, Link)> {
        let Some(id) = self.resolve(query) else {
            emit(format!("error no device {query}"));
            return None;
        };
        let link = self
            .devices
            .get(&id)
            .filter(|d| d.pairing.state == PairState::Paired)
            .and_then(|d| d.link.clone());
        if link.is_none() {
            emit(format!("error not paired and reachable {id}"));
        }
        Some((id, link?))
    }

    fn timer_fired(&mut self, id: &str, generation: u64) {
        if self.devices.get(id).is_some_and(|d| d.timer_generation == generation) {
            self.with_pairing(id, |p, host| p.timed_out(host));
        }
    }

    /// A device by its id or a unique prefix of it.
    fn resolve(&self, query: &str) -> Option<String> {
        if self.devices.contains_key(query) {
            return Some(query.to_string());
        }
        let mut matches = self.devices.keys().filter(|k| k.starts_with(query));
        let first = matches.next()?;
        if matches.next().is_some() {
            emit(format!("error ambiguous device {query}"));
            return None;
        }
        Some(first.clone())
    }

    fn more_loaded(&mut self, id: &str) {
        let Some(link) = self.devices.get(id).and_then(|d| d.link.clone()) else { return };
        for plugin in &mut self.more {
            for np in plugin.loaded(id) {
                link.send(&np);
            }
        }
        self.deliver_queue(id, link);
    }

    /// A paired device's link, or `None` once [what] is queued for when it is back.
    fn link_or_queue(&mut self, query: &str, what: &What) -> Option<(String, Link)> {
        let Some(id) = self.resolve(query) else {
            emit(format!("error no device {query}"));
            return None;
        };
        let device = self.devices.get(&id).filter(|d| d.pairing.state == PairState::Paired);
        match device.map(|d| d.link.clone()) {
            Some(Some(link)) => return Some((id, link)),
            Some(None) => {
                let mut what = what.clone();
                if let What::File(p) = &mut what {
                    *p = std::path::absolute(&*p).unwrap_or_else(|_| p.clone());
                }
                let (kind, value) = (what.kind(), what.value());
                match lock(&self.queue).push(&id, what) {
                    Ok(n) => emit(format!("queued {id} {n} {kind} {}", json(&value))),
                    Err(e) => emit(format!("error cannot queue: {e}")),
                }
            }
            None => emit(format!("error not paired and reachable {id}")),
        }
        None
    }

    /// Sends [id]'s queued shares one after the other; what is left when the link drops waits
    /// for the next connection.
    fn deliver_queue(&mut self, id: &str, link: Link) {
        let items = {
            let mut q = lock(&self.queue);
            let items = q.for_device(id);
            if items.is_empty() || !q.busy.insert(id.to_string()) {
                return;
            }
            items
        };
        let (queue, id) = (self.queue.clone(), id.to_string());
        tokio::spawn(async move {
            for item in items {
                let sent = match &item.what {
                    What::Text(text) => link.send(&share::text_packet(text)),
                    What::Url(url) => link.send(&share::url_packet(url)),
                    What::File(path) => {
                        if let Err(e) = std::fs::File::open(path) {
                            lock(&queue).remove(item.id);
                            let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                            emit(Failure::new("unreadable", e).file_event("send-failed", &id, &name));
                            continue;
                        }
                        let ok = std::sync::atomic::AtomicBool::new(false);
                        let (_, rx) = mpsc::unbounded_channel();
                        share::UploadJob::new()
                            .run(link.clone(), vec![path.clone()], rx, |r| match r {
                                Ok(name) => {
                                    ok.store(true, std::sync::atomic::Ordering::Relaxed);
                                    emit(format!("sent file {id} {}", json(&name)));
                                }
                                Err((name, e)) => emit(e.file_event("send-failed", &id, &name)),
                            })
                            .await;
                        ok.load(std::sync::atomic::Ordering::Relaxed)
                    }
                };
                if !sent {
                    break;
                }
                lock(&queue).remove(item.id);
                emit(format!(
                    "queue-delivered {id} {} {} {}",
                    item.id,
                    item.what.kind(),
                    json(&item.what.value())
                ));
            }
            lock(&queue).busy.remove(&id);
        });
    }

    fn more_unloaded(&mut self, id: &str) {
        for plugin in &mut self.more {
            plugin.unloaded(id);
        }
    }

    /// Sends what a plugin asked for: `send` to [device], the rest where it says.
    fn apply(&mut self, device: Option<&str>, out: Out) {
        if !out.send.is_empty()
            && let Some(id) = device
        {
            match self
                .devices
                .get(id)
                .filter(|d| d.pairing.state == PairState::Paired)
                .and_then(|d| d.link.clone())
            {
                Some(link) => {
                    for np in &out.send {
                        link.send(np);
                    }
                }
                None => emit(format!("error not paired and reachable {id}")),
            }
        }
        if !out.broadcast.is_empty() {
            for link in self.paired_links() {
                for np in &out.broadcast {
                    link.send(np);
                }
            }
        }
        for (np, path) in &out.files {
            let takes = |d: &Device| {
                d.identity.incoming_capabilities.as_ref().is_some_and(|c| c.contains(&np.r#type))
            };
            let links = self
                .devices
                .iter()
                .filter(|(id, d)| match device {
                    Some(device) => device == id.as_str(),
                    None => {
                        takes(d)
                            && crate::features::allowed(id, &np.r#type)
                            && (np.r#type != crate::clips::PACKET_TYPE_IMAGE || crate::clips::can_auto_send(id))
                    }
                })
                .filter(|(_, d)| d.pairing.state == PairState::Paired)
                .filter_map(|(_, d)| d.link.clone());
            for link in links {
                let (mut np, path) = (np.clone(), path.clone());
                tokio::spawn(async move {
                    let file = match tokio::fs::File::open(&path).await {
                        Ok(f) => f,
                        Err(e) => return emit(format!("error {}: {e}", json(&path.display().to_string()))),
                    };
                    // A pipe (a live stream) has no length: -1, read until it ends.
                    let size = file
                        .metadata()
                        .await
                        .ok()
                        .filter(|m| m.is_file() && !is_pipe(&path))
                        .map_or(-1, |m| i64::try_from(m.len()).unwrap_or(-1));
                    np.payload = Some(klink_protocol::Payload { payload_size: size });
                    let r#type = np.r#type.clone();
                    match link.send_with_payload(np, file).await {
                        Ok(Ok(())) => emit(format!("sent {type} {size}")),
                        Ok(Err(e)) => emit(format!("error {type}: {}", json(&e))),
                        Err(_) => emit(format!("error {type}: link closed")),
                    }
                });
            }
        }
        for (id, np) in &out.to {
            if let Some(link) = self.devices.get(id).and_then(|d| d.link.as_ref()) {
                link.send(np);
            }
        }
        match out.clip {
            Some(Clip::Text(text, html)) => {
                self.local_clipboard_change(&text, html.as_deref());
            }
            // The text before it may be copied again, and is not sent on connecting.
            Some(Clip::Image) => self.clipboard.current_content = None,
            None => {}
        }
        for line in out.events {
            emit(line);
        }
    }

    fn more_command(&mut self, word: &str, rest: &str) {
        let mut result = None;
        for plugin in &mut self.more {
            if let Some(r) = plugin.command(word, rest) {
                result = Some(r);
                break;
            }
        }
        match result {
            None => emit(format!("error unknown command: {word}")),
            Some(Err(usage)) => emit(format!("error {usage}")),
            Some(Ok((Target::AllPaired, out))) => {
                let n = self.paired_links().len();
                self.apply(None, out);
                emit(format!("ok {word} ({n} paired device(s))"));
            }
            Some(Ok((Target::Local, out))) => {
                let ok = out.events.is_empty();
                self.apply(None, out);
                if ok {
                    emit(format!("ok {word}"));
                }
            }
            Some(Ok((Target::Device(q), out))) => {
                if let Some((id, _)) = self.paired_link(&q) {
                    self.apply(Some(&id), out);
                    emit(format!("ok {word} {id}"));
                }
            }
        }
    }

    /// What the device announced it handles, both ways, as `features` reports it.
    fn missing_features(&self, id: &str) -> Vec<&'static str> {
        let caps = self.devices.get(id).and_then(|d| {
            let i = &d.identity;
            (i.incoming_capabilities.is_some() || i.outgoing_capabilities.is_some()).then(|| {
                i.incoming_capabilities
                    .iter()
                    .chain(&i.outgoing_capabilities)
                    .flatten()
                    .map(String::as_str)
                    .collect()
            })
        });
        crate::features::missing(caps)
    }

    fn paired_links(&self) -> Vec<Link> {
        self.devices
            .values()
            .filter(|d| d.pairing.state == PairState::Paired)
            .filter_map(|d| d.link.clone())
            .collect()
    }

    async fn command(&mut self, command: Command) {
        let device_of = |this: &Self, q: &str| {
            let id = this.resolve(q);
            if id.is_none() {
                emit(format!("error no device {q}"));
            }
            id
        };
        match command {
            Command::Devices => {
                emit(format!("me {} name={}", self.config.device_id, json(&self.config.device_name)));
                for (id, d) in &self.devices {
                    let battery = match self.batteries.get(id) {
                        Some((charge, charging)) => format!(" battery={charge} charging={charging}"),
                        None => String::new(),
                    };
                    // Another program on this computer, such as KDE Connect: not one to pair with.
                    let here = match d.address {
                        Some(a) if d.link.is_some() && crate::lan::is_this_computer(a.ip()) => " here=true",
                        _ => "",
                    };
                    emit(format!(
                        "device {id} {:?} {} v{} name={}{battery} type={}{here}",
                        d.pairing.state,
                        if d.link.is_some() { "reachable" } else { "unreachable" },
                        d.identity.protocol_version,
                        json(&d.identity.name),
                        d.identity.device_type.name()
                    ));
                    if d.pairing.state == PairState::RequestedByPeer {
                        let key = verification_key(&self.config, d).unwrap_or_default();
                        emit(format!("pair-request {id} key={key} name={}", json(&d.identity.name)));
                    }
                }
                emit("end".into());
            }
            Command::Rename(name) => match self.config.save_name(&name) {
                Ok(name) => {
                    emit(format!("renamed {}", json(&name)));
                    // The name is read at start; under systemd, exit for Restart=on-failure.
                    if std::env::var_os("INVOCATION_ID").is_some() {
                        tokio::spawn(async {
                            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                            crate::mirror::shutdown();
                            std::process::exit(crate::session::RESTART);
                        });
                    } else {
                        emit("restart klink to use the new name".into());
                    }
                }
                Err(e) => emit(format!("error rename: {e}")),
            },
            Command::Downloads(folder) => {
                if let Some(Err(e)) = folder.map(|f| self.downloads.choose(&f)) {
                    emit(format!("error downloads-set: {e}"));
                }
                emit(self.downloads.line());
            }
            Command::Refresh => {
                self.provider.broadcast_udp_identity_packet().await;
                for f in &self.refreshers {
                    f();
                }
            }
            Command::Connect(target) => match crate::relay::split_host_port(&target, crate::lan::MIN_PORT) {
                Ok((host, port)) => {
                    let provider = self.provider.clone();
                    tokio::spawn(async move {
                        match provider.connect_to(&host, Some(port), None, true).await {
                            Ok(()) => emit(format!("connecting {host}:{port}")),
                            Err(e) => emit(format!("error connect {host}:{port}: {e}")),
                        }
                    });
                }
                Err(e) => emit(format!("error {e}")),
            },
            Command::Pair(q) => {
                if let Some(id) = device_of(self, &q) {
                    self.with_pairing(&id, |p, host| p.request_pairing(host));
                }
            }
            Command::PairQr => {
                let Some(port) = self.provider.tcp_port() else {
                    emit("error pair-qr no TCP port".into());
                    return;
                };
                let ips = crate::qr::local_ips();
                if ips.is_empty() && self.relay_info.is_none() {
                    emit("error pair-qr no local IP address or relay".into());
                    return;
                }
                let token = crate::qr::fresh_token();
                let expires_at = now_millis() + crate::qr::TOKEN_TTL_MS;
                let payload = crate::qr::QrPayload {
                    device_id: self.config.device_id.clone(),
                    ips,
                    port,
                    fingerprint: crate::qr::cert_fingerprint_hex(&self.config.cert_der),
                    token: token.clone(),
                    expires_at,
                    relay: self.relay_info.clone(),
                };
                self.qr_token = Some((token, expires_at));
                emit(format!("pair-qr {} exp={expires_at}", payload.encode()));
            }
            Command::PairQrCancel => {
                self.qr_token = None;
                emit("ok pair-qr-cancel".into());
            }
            Command::PairQrScan(uri) => {
                let payload = match crate::qr::QrPayload::parse(&uri, now_millis()) {
                    Ok(p) => p,
                    Err(e) => {
                        emit(format!("error pair-qr {e}"));
                        return;
                    }
                };
                if payload.device_id == self.config.device_id {
                    emit("error pair-qr cannot pair with self".into());
                    return;
                }
                if let Some(relay) = payload.relay.clone() {
                    if let Err(e) = crate::qr::save_relay(self.config.dir(), &relay) {
                        emit(format!("error pair-qr relay save: {e}"));
                    }
                    if let Some(start) = &self.relay_starter
                        && let Err(e) = start(relay.clone())
                    {
                        emit(format!("error pair-qr relay: {e}"));
                    }
                    self.relay_info = Some(relay);
                }
                // Already reachable with matching cert: trigger token pairing immediately.
                let already = self.devices.get(&payload.device_id).and_then(|d| {
                    (d.link.as_ref().is_some_and(|l| l.is_open())).then(|| (d.certificate.clone(), d.pairing.state))
                });
                if let Some((cert, state)) = already {
                    if state == PairState::Paired {
                        emit(format!("paired {}", payload.device_id));
                        return;
                    }
                    if crate::qr::cert_fingerprint_hex(&cert) == payload.fingerprint {
                        self.with_pairing(&payload.device_id, |p, host| {
                            p.request_pairing_with_token(&payload.token, host);
                        });
                        emit(format!("pair-qr-connecting {}", payload.device_id));
                        return;
                    }
                    emit(format!("error pair-qr cert-mismatch {}", payload.device_id));
                    return;
                }
                self.qr_pending.insert(
                    payload.device_id.clone(),
                    (payload.fingerprint, payload.token, payload.expires_at),
                );
                let provider = self.provider.clone();
                let target_id = payload.device_id.clone();
                let port = payload.port;
                let ips = payload.ips;
                tokio::spawn(async move {
                    let mut any = false;
                    for ip in ips {
                        if provider.connect_to(&ip, Some(port), Some(target_id.clone()), true).await.is_ok() {
                            any = true;
                        }
                    }
                    if any || payload.relay.is_some() {
                        emit(format!("pair-qr-connecting {target_id}"));
                    } else {
                        emit(format!("error pair-qr could not reach {target_id}"));
                    }
                });
            }
            Command::RelayStatus => match &self.relay_info {
                Some(r) => emit(format!("relay-state {}", r.address)),
                None => emit("relay-state none".into()),
            },
            Command::RelayClear => {
                crate::qr::clear_relay(self.config.dir());
                self.relay_info = None;
                emit("relay-state none".into());
            }
            Command::Accept(q) => {
                if let Some(id) = device_of(self, &q) {
                    self.with_pairing(&id, |p, host| p.accept_pairing(host));
                }
            }
            Command::Reject(q) => {
                if let Some(id) = device_of(self, &q) {
                    self.with_pairing(&id, |p, host| p.cancel_pairing(host));
                }
            }
            Command::Unpair(q) => {
                if let Some(id) = device_of(self, &q) {
                    self.with_pairing(&id, |p, host| p.unpair(host));
                }
            }
            Command::Features(q) => {
                if let Some(id) = device_of(self, &q) {
                    emit(crate::features::line(&id, &self.missing_features(&id)));
                }
            }
            Command::Feature(q, key, on) => {
                if let Some(id) = device_of(self, &q) {
                    match crate::features::set(&id, &key, on) {
                        Ok(()) => emit(crate::features::line(&id, &self.missing_features(&id))),
                        Err(e) => emit(format!("error {e}")),
                    }
                }
            }
            Command::Ping(q, message) => {
                if let Some(id) = device_of(self, &q) {
                    let sent = self
                        .devices
                        .get(&id)
                        .filter(|d| d.pairing.state == PairState::Paired)
                        .and_then(|d| d.link.as_ref())
                        .is_some_and(|l| l.send(&plugins::ping_packet(message.as_deref())));
                    emit(format!(
                        "{} {id}",
                        if sent { "sent ping" } else { "error not paired and reachable" }
                    ));
                }
            }
            Command::Clip(text, html) => {
                if let Some(n) = self.local_clipboard_change(&text, html.as_deref()) {
                    emit(format!("sent clipboard to {n} device(s)"));
                }
            }
            Command::ShareText(q, text) => {
                if let Some((id, link)) = self.link_or_queue(&q, &What::Text(text.clone())) {
                    link.send(&share::text_packet(&text));
                    emit(format!("sent text {id}"));
                }
            }
            Command::ShareUrl(q, url) => {
                if let Some((id, link)) = self.link_or_queue(&q, &What::Url(url.clone())) {
                    link.send(&share::url_packet(&url));
                    emit(format!("sent url {id}"));
                }
            }
            Command::ShareFile(q, path) => {
                if let Some((id, link)) = self.link_or_queue(&q, &What::File(path.clone())) {
                    // `sendFiles`: join the running job, or start one.
                    let paths = match self.uploads.get(&id) {
                        Some(tx) => match tx.send(vec![path]) {
                            Ok(()) => return,
                            Err(mpsc::error::SendError(paths)) => paths,
                        },
                        None => vec![path],
                    };
                    let (tx, rx) = mpsc::unbounded_channel();
                    self.uploads.insert(id.clone(), tx);
                    tokio::spawn(share::UploadJob::new().run(link, paths, rx, move |r| match r {
                        Ok(name) => emit(format!("sent file {id} {}", json(&name))),
                        Err((name, e)) => emit(e.file_event("send-failed", &id, &name)),
                    }));
                }
            }
            Command::Battery(info) => {
                let links = self.paired_links();
                for link in &links {
                    link.send(&info.to_packet());
                }
                emit(format!("sent battery to {} device(s)", links.len()));
            }
            Command::Queue => {
                for i in lock(&self.queue).items() {
                    emit(format!(
                        "queue-item {} {} {} {}",
                        i.id,
                        i.device,
                        i.what.kind(),
                        json(&i.what.value())
                    ));
                }
                emit("end".into());
            }
            Command::QueueClear(q) => {
                // A device that is no longer known can still have items.
                let device = q.map(|q| self.resolve(&q).unwrap_or(q));
                let n = lock(&self.queue).clear(device.as_deref());
                emit(format!("queue-cleared {n}"));
            }
            Command::More(word, rest) => self.more_command(&word, &rest),
            Command::Help => {
                emit("commands: devices, refresh, rename <name>, connect <host[:port]>, pair|accept|reject|unpair <device>, features <device>, feature <device> <feature> on|off, ping <device> [message], clip <text>, battery <charge> <0|1>, share|share-text|share-url <device> <what> (queued while a paired device is away), queue, queue-clear [device], downloads, downloads-set <folder>|default (where received files go), quit".into());
                for plugin in &self.more {
                    for usage in plugin.usage() {
                        emit(format!("commands: {usage}"));
                    }
                }
            }
            Command::Quit => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_commands() {
        assert_eq!(
            Command::parse("ping abc hello there"),
            Ok(Command::Ping("abc".into(), Some("hello there".into())))
        );
        assert_eq!(Command::parse("ping abc\n"), Ok(Command::Ping("abc".into(), None)));
        assert_eq!(Command::parse("clip  two spaces"), Ok(Command::Clip(" two spaces".into(), None)));
        assert_eq!(
            Command::parse("battery 55 1"),
            Ok(Command::Battery(BatteryInfo { current_charge: 55, is_charging: true, threshold_event: 0 }))
        );
        assert!(Command::parse("pair").is_err());
        assert_eq!(Command::parse("fly away"), Ok(Command::More("fly".into(), "away".into())));
    }
}
