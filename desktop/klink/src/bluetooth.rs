//! Port of `BluetoothLinkProvider.kt` and `BluetoothLink.kt` on BlueZ (through `bluer`), so
//! a computer and a phone talk over Bluetooth with no network at all (ADR-021).
//!
//! As in the original: an RFCOMM service with UUID `185f3df4-3268-4e3f-9fca-d4d5059915bd`
//! named "Knit"; one connection per device, split into channels by the multiplexing
//! protocol (`mux.rs`); on the default channel each side sends its identity packet with its
//! certificate in PEM as `certificate`, then packets as lines. There is no TLS: the Bluetooth
//! pairing protects the link, and the certificate from the identity is the one KDE Connect
//! pairing checks. Payloads go on a new channel named by `uuid` in `payloadTransferInfo`.
//!
//! The original's server sends its identity first and its client answers; this side sends
//! first in both roles, which both the Android app and the desktop accept (each reads one
//! line, then writes or has written its own), so it need not know which role BlueZ gave it.
//! Devices are looked for among the Bluetooth-paired devices that offer the service (or are
//! phones or computers), every minute and on `refresh`, as the original's `ClientRunnable`.
//!
//! On Windows the provider is winbluetooth.rs; the links are the same.

use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
#[cfg(target_os = "linux")]
use bluer::rfcomm::{Profile, ProfileHandle};
#[cfg(target_os = "linux")]
pub use bluer::Address;
#[cfg(target_os = "linux")]
use bluer::Session;
#[cfg(target_os = "linux")]
use futures::StreamExt;
use uuid::Uuid;
#[cfg(windows)]
pub use crate::winbluetooth::{Address, BluetoothLinkProvider};
use klink_protocol::NetworkPacket;
use klink_protocol::identity::{DeviceIdentity, PROTOCOL_VERSION};
use klink_protocol::packet::{self, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
#[cfg(target_os = "linux")]
use tokio::sync::Notify;
use tokio::sync::mpsc;

use crate::config::{self, Config};
use crate::lan::{IncomingPayload, Link, LinkEvent, LinkMsg, PeerInfo, Transport};
use crate::mux::Multiplexer;
use crate::plugins;

pub const SERVICE_UUID: Uuid = Uuid::from_u128(0x185f3df4_3268_4e3f_9fca_d4d5059915bd);
const MAX_PACKET_SIZE: usize = 32 * 1024 * 1024;
const MAX_IDENTITY_SIZE: usize = 512 * 1024;
pub(crate) const LOOK_EVERY: Duration = Duration::from_secs(60);

pub(crate) fn log(msg: impl AsRef<str>) {
    eprintln!("[bluetooth] {}", msg.as_ref());
}

/// `BYTE_REVERSED_SERVICE_UUID`, which some stacks report.
pub fn byte_reversed_service_uuid() -> Uuid {
    let (hi, lo) = SERVICE_UUID.as_u64_pair();
    Uuid::from_u64_pair(lo.swap_bytes(), hi.swap_bytes())
}

/// The certificate as Qt's `toPem` writes it, which both originals read.
pub fn certificate_pem(der: &[u8]) -> String {
    let b64 = B64.encode(der);
    let lines: Vec<&str> = b64.as_bytes().chunks(64).map(|c| std::str::from_utf8(c).unwrap()).collect();
    format!("-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", lines.join("\n"))
}

/// The DER inside a PEM certificate, with or without the armour lines (the desktop accepts
/// both) and whatever line breaks the sender used.
pub fn certificate_from_pem(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem
        .replace("-----BEGIN CERTIFICATE-----", "")
        .replace("-----END CERTIFICATE-----", "")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    B64.decode(body).ok()
}

/// `canRunKdeConnect`: Bluetooth major classes that never run KDE Connect.
pub(crate) fn may_run_kde_connect(class: Option<u32>) -> bool {
    !matches!(class.map(|c| (c >> 8) & 0x1f), Some(0x04..=0x09))
}

/// Phones (2) and computers (1) are tried even when their service list is not known yet.
#[cfg_attr(windows, allow(dead_code))]
fn is_phone_or_computer(class: Option<u32>) -> bool {
    matches!(class.map(|c| (c >> 8) & 0x1f), Some(0x01 | 0x02))
}

struct Slot {
    link_id: u64,
    #[cfg_attr(windows, allow(dead_code))]
    address: Address,
    tx: mpsc::UnboundedSender<LinkMsg>,
}

/// The links themselves, apart from BlueZ: what runs on a connected RFCOMM stream.
pub struct Links {
    config: Arc<Config>,
    events: mpsc::UnboundedSender<LinkEvent>,
    visible: Mutex<HashMap<String, Slot>>,
}

#[cfg(target_os = "linux")]
pub struct BluetoothLinkProvider {
    links: Arc<Links>,
    session: Session,
    /// Bluetooth addresses with a connection being set up or up (`sockets`).
    busy: Mutex<HashSet<Address>>,
    look_now: Notify,
}

#[cfg(target_os = "linux")]
impl BluetoothLinkProvider {
    /// `onStart`: registers the service and starts looking. None when there is no BlueZ or
    /// no adapter, which is logged.
    pub async fn start(config: Arc<Config>, events: mpsc::UnboundedSender<LinkEvent>) -> Option<Arc<Self>> {
        let session = match Session::new().await {
            Ok(s) => s,
            Err(e) => {
                log(format!("off: no BlueZ ({e})"));
                return None;
            }
        };
        let adapter = match session.default_adapter().await {
            Ok(a) => a,
            Err(e) => {
                log(format!("off: no adapter ({e})"));
                return None;
            }
        };
        if !adapter.is_powered().await.unwrap_or(false) {
            log(format!("adapter {} is off; turn it on to use Bluetooth", adapter.name()));
        }
        let profile = Profile {
            uuid: SERVICE_UUID,
            name: Some("Knit".into()),
            require_authentication: Some(true),
            require_authorization: Some(false),
            auto_connect: Some(false),
            ..Default::default()
        };
        let handle = match session.register_profile(profile).await {
            Ok(h) => h,
            Err(e) => {
                log(format!("off: cannot register the Knit service ({e})"));
                return None;
            }
        };
        let this = Arc::new(BluetoothLinkProvider {
            links: Links::new(config, events),
            session,
            busy: Mutex::new(HashSet::new()),
            look_now: Notify::new(),
        });
        crate::core::emit(format!(
            "bluetooth ready {}",
            adapter.address().await.map(|a| a.to_string()).unwrap_or_default()
        ));
        tokio::spawn(this.clone().accept_loop(handle));
        tokio::spawn(this.clone().look_loop());
        Some(this)
    }

    /// Looks for devices now.
    pub fn refresh(&self) {
        self.look_now.notify_one();
    }

    pub fn has_device(&self, device_id: &str) -> bool {
        self.links.visible.lock().unwrap().get(device_id).is_some_and(|s| !s.tx.is_closed())
    }

    fn has_address(&self, address: Address) -> bool {
        self.links.visible.lock().unwrap().values().any(|s| s.address == address && !s.tx.is_closed())
    }

    /// Every connection BlueZ hands over, ours (`connect_profile`) or the peer's.
    async fn accept_loop(self: Arc<Self>, mut handle: ProfileHandle) {
        while let Some(request) = handle.next().await {
            let address = request.device();
            if self.has_address(address) {
                log(format!("duplicate connection from {address}"));
                request.reject(bluer::rfcomm::ReqError::Rejected);
                continue;
            }
            self.busy.lock().unwrap().insert(address);
            match request.accept() {
                Ok(stream) => {
                    let this = self.clone();
                    tokio::spawn(async move {
                        this.links.clone().connected(stream, address).await;
                        this.busy.lock().unwrap().remove(&address);
                    });
                }
                Err(e) => {
                    log(format!("accepting {address}: {e}"));
                    self.busy.lock().unwrap().remove(&address);
                }
            }
        }
        log("BlueZ closed the Knit service");
    }

    /// `ClientRunnable`: tries the Bluetooth-paired devices that may run KDE Connect.
    async fn look_loop(self: Arc<Self>) {
        loop {
            if let Err(e) = self.look().await {
                log(format!("looking for devices: {e}"));
            }
            let _ = tokio::time::timeout(LOOK_EVERY, self.look_now.notified()).await;
        }
    }

    async fn look(self: &Arc<Self>) -> bluer::Result<()> {
        let adapter = self.session.default_adapter().await?;
        if !adapter.is_powered().await? {
            return Ok(());
        }
        let reversed = byte_reversed_service_uuid();
        for address in adapter.device_addresses().await? {
            let device = adapter.device(address)?;
            if !device.is_paired().await.unwrap_or(false) || self.busy.lock().unwrap().contains(&address) {
                continue;
            }
            let class = device.class().await.unwrap_or(None);
            if !may_run_kde_connect(class) {
                continue;
            }
            let uuids = device.uuids().await.unwrap_or(None).unwrap_or_default();
            let offers = uuids.contains(&SERVICE_UUID) || uuids.contains(&reversed);
            if !offers && !is_phone_or_computer(class) {
                continue;
            }
            self.busy.lock().unwrap().insert(address);
            let this = self.clone();
            tokio::spawn(async move {
                // BlueZ finds the channel by SDP and hands the connection to `accept_loop`.
                let result =
                    tokio::time::timeout(Duration::from_secs(20), device.connect_profile(&SERVICE_UUID))
                        .await;
                let failed = !matches!(result, Ok(Ok(())));
                if failed {
                    // Give `accept_loop` a moment in case the connection arrived anyway.
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    if !this.has_address(address) {
                        this.busy.lock().unwrap().remove(&address);
                    }
                }
            });
        }
        Ok(())
    }
}

impl Links {
    pub fn new(config: Arc<Config>, events: mpsc::UnboundedSender<LinkEvent>) -> Arc<Links> {
        Arc::new(Links { config, events, visible: Mutex::new(HashMap::new()) })
    }

    fn my_identity(&self) -> NetworkPacket {
        let mut np = DeviceIdentity {
            id: self.config.device_id.clone(),
            name: self.config.device_name.clone(),
            device_type: self.config.device_type,
            protocol_version: PROTOCOL_VERSION,
            incoming_capabilities: Some(plugins::incoming_capabilities()),
            outgoing_capabilities: Some(plugins::outgoing_capabilities()),
        }
        .to_identity_packet();
        np.set_string("certificate", &certificate_pem(&self.config.cert_der));
        np
    }

    /// The server's and the client's `connect`: identities both ways, the checks of
    /// `isCertificateValid`, then the link.
    pub async fn connected<S>(self: Arc<Self>, stream: S, address: Address)
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + 'static,
    {
        // "Delay to let bluetooth initialize stuff correctly"
        tokio::time::sleep(Duration::from_millis(500)).await;
        let (mux, default) = Multiplexer::new(stream);
        let (read_half, mut write_half) = tokio::io::split(default);
        let mut reader = BufReader::new(read_half);
        let Ok(line) = self.my_identity().serialize() else { return mux.close() };
        let exchange = async {
            write_half.write_all(line.as_bytes()).await.ok()?;
            write_half.flush().await.ok()?;
            read_line(&mut reader, &mut Vec::new(), MAX_IDENTITY_SIZE).await
        };
        let Ok(Some(message)) = tokio::time::timeout(Duration::from_secs(15), exchange).await else {
            log(format!("{address} sent no identity"));
            return mux.close();
        };
        let Some((identity, certificate)) = self.check_identity(&message, address) else {
            return mux.close();
        };
        let device_id = identity.id.clone();
        let link_id = crate::lan::next_link_id();
        let (tx, rx) = mpsc::unbounded_channel();
        {
            let mut visible = self.visible.lock().unwrap();
            if let Some(old) = visible.get(&device_id)
                && !old.tx.is_closed()
            {
                log(format!("already connected to {device_id} over Bluetooth"));
                drop(visible);
                return mux.close();
            }
            visible.insert(device_id.clone(), Slot { link_id, address, tx: tx.clone() });
        }
        let info = PeerInfo {
            identity,
            certificate,
            address: None,
            transport: Transport::Bluetooth,
            endpoint: format!("bluetooth:{address}"),
        };
        let link = Link::new(device_id.clone(), link_id, Transport::Bluetooth, tx);
        let _ = self.events.send(LinkEvent::Connected { info, link, updated: false });
        run_link(&mux, &device_id, link_id, &self.events, reader, write_half, rx).await;
        mux.close();
        let mut visible = self.visible.lock().unwrap();
        if visible.get(&device_id).is_some_and(|s| s.link_id == link_id) {
            visible.remove(&device_id);
            let _ = self.events.send(LinkEvent::Lost { device_id, link_id });
        }
    }

    fn check_identity(&self, message: &str, address: Address) -> Option<(DeviceIdentity, Vec<u8>)> {
        let np = NetworkPacket::unserialize(message).ok()?;
        if !DeviceIdentity::is_valid_identity_packet(&np) {
            log(format!("invalid identity packet from {address}"));
            return None;
        }
        let device_id = np.get_string("deviceId", "");
        if device_id == self.config.device_id {
            return None;
        }
        let certificate = certificate_from_pem(&np.get_string("certificate", ""))?;
        // `isCertificateValid`.
        if config::cert_common_name(&certificate).as_deref() != Some(device_id.as_str()) {
            log(format!("{device_id}'s certificate is for another device"));
            return None;
        }
        if let Some(stored) = self.config.trusted(&device_id) {
            if stored.certificate_der().as_deref() != Some(certificate.as_slice()) {
                log(format!("{device_id} presented a different certificate than when paired"));
                return None;
            }
            if stored.protocol_version > np.get_int("protocolVersion", -1) {
                log(format!("refusing protocol downgrade from {device_id}"));
                return None;
            }
        }
        Some((DeviceIdentity::from_identity_packet(&np), certificate))
    }
}

/// A line of at most `max` bytes. A partial line stays in `buf`, so a read cancelled by
/// `select!` loses nothing.
async fn read_line<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max: usize,
) -> Option<String> {
    loop {
        let avail = reader.fill_buf().await.ok()?;
        if avail.is_empty() {
            return None;
        }
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            buf.extend_from_slice(&avail[..=pos]);
            reader.consume(pos + 1);
            let line = String::from_utf8_lossy(buf).into_owned();
            buf.clear();
            return Some(line);
        }
        let n = avail.len();
        buf.extend_from_slice(avail);
        reader.consume(n);
        if buf.len() > max {
            buf.clear();
            return None;
        }
    }
}

/// `BluetoothLink`: packets as lines on the default channel, payloads on their own channels.
async fn run_link(
    mux: &Multiplexer,
    device_id: &str,
    link_id: u64,
    events: &mpsc::UnboundedSender<LinkEvent>,
    mut reader: BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>,
    mut writer: tokio::io::WriteHalf<tokio::io::DuplexStream>,
    mut rx: mpsc::UnboundedReceiver<LinkMsg>,
) {
    let mut buf = Vec::new();
    loop {
        tokio::select! {
            line = read_line(&mut reader, &mut buf, MAX_PACKET_SIZE) => {
                let Some(line) = line else { break };
                let Ok(mut np) = NetworkPacket::unserialize(&line) else {
                    log(format!("unable to parse a packet from {device_id}"));
                    continue;
                };
                let payload: Option<IncomingPayload> = if np.has_payload_transfer_info() {
                    let id = match np.payload_transfer_info.get("uuid") {
                        Some(Value::String(content)) => content.parse::<Uuid>().ok(),
                        _ => None,
                    };
                    let channel = id.and_then(|id| mux.take_channel(id));
                    if channel.is_none() {
                        log(format!("unable to get the payload of a packet from {device_id}"));
                    }
                    channel.map(|c| Box::new(c) as IncomingPayload)
                } else {
                    None
                };
                if payload.is_none() {
                    np.payload_transfer_info = packet::Map::new();
                }
                let _ = events.send(LinkEvent::Packet { device_id: device_id.to_string(), link_id, np, payload });
            }
            msg = rx.recv() => match msg {
                Some(LinkMsg::Send(line)) => {
                    if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
                        break;
                    }
                }
                Some(LinkMsg::SendWithPayload { mut np, mut payload, done }) => {
                    let channel = if np.has_payload() { Some(mux.new_channel()) } else { None };
                    let channel = match channel.transpose() {
                        Ok(c) => c,
                        Err(e) => {
                            let _ = done.send(Err(e.to_string()));
                            break;
                        }
                    };
                    if let Some((id, _)) = &channel {
                        let mut info = packet::Map::new();
                        info.insert("uuid".into(), Value::from(id.to_string()));
                        np.payload_transfer_info = info;
                    }
                    let Ok(line) = np.serialize() else {
                        let _ = done.send(Err("cannot serialize".into()));
                        continue;
                    };
                    if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
                        let _ = done.send(Err("link broken".into()));
                        break;
                    }
                    match channel {
                        Some((_, mut out)) => {
                            tokio::spawn(async move {
                                let result = async {
                                    tokio::io::copy(&mut payload, &mut out).await?;
                                    out.shutdown().await
                                }
                                .await;
                                let _ = done.send(result.map_err(|e| e.to_string()));
                            });
                        }
                        None => {
                            let _ = done.send(Ok(()));
                        }
                    }
                }
                Some(LinkMsg::Close) | None => break,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_uuids() {
        assert_eq!(SERVICE_UUID.to_string(), "185f3df4-3268-4e3f-9fca-d4d5059915bd");
        // `UUID(reverseBytes(lsb), reverseBytes(msb))`
        assert_eq!(byte_reversed_service_uuid().to_string(), "bd159905-d5d4-ca9f-3f4e-6832f43d5f18");
    }

    #[test]
    fn pem_round_trip() {
        let der: Vec<u8> = (0..500u32).map(|i| i as u8).collect();
        let pem = certificate_pem(&der);
        assert!(pem.starts_with("-----BEGIN CERTIFICATE-----\n"));
        assert!(pem.ends_with("\n-----END CERTIFICATE-----\n"));
        assert!(pem.lines().all(|l| l.len() <= 64));
        assert_eq!(certificate_from_pem(&pem), Some(der.clone()));
        // Android's Base64.DEFAULT: 76-column lines and a blank line before the footer.
        let android = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n\n-----END CERTIFICATE-----\n",
            B64.encode(&der)
                .as_bytes()
                .chunks(76)
                .map(|c| std::str::from_utf8(c).unwrap())
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert_eq!(certificate_from_pem(&android), Some(der.clone()));
        // The desktop also takes a bare body.
        assert_eq!(certificate_from_pem(&B64.encode(&der)), Some(der));
    }

    /// Two copies over one stream, as over RFCOMM: identities with certificates, a packet,
    /// and a 300 kB payload on its own channel, both ways.
    #[tokio::test]
    async fn two_links_over_one_stream() {
        use tokio::io::AsyncReadExt;
        let dir = std::env::temp_dir().join(format!("kdc-bt-{}", uuid::Uuid::new_v4().simple()));
        let cfg_a = Arc::new(Config::load_or_create(&dir.join("a"), Some("A")).unwrap());
        let cfg_b = Arc::new(Config::load_or_create(&dir.join("b"), Some("B")).unwrap());
        let (tx_a, mut ev_a) = mpsc::unbounded_channel();
        let (tx_b, mut ev_b) = mpsc::unbounded_channel();
        let (sa, sb) = tokio::io::duplex(4096);
        let addr_a: Address = "00:11:22:33:44:55".parse().unwrap();
        let addr_b: Address = "66:77:88:99:AA:BB".parse().unwrap();
        tokio::spawn(Links::new(cfg_a.clone(), tx_a).connected(sa, addr_b));
        tokio::spawn(Links::new(cfg_b.clone(), tx_b).connected(sb, addr_a));
        let connected = |ev: Option<LinkEvent>| match ev {
            Some(LinkEvent::Connected { info, link, .. }) => (info, link),
            _ => panic!("expected a connection"),
        };
        let (info_a, link_a) = connected(ev_a.recv().await);
        let (info_b, link_b) = connected(ev_b.recv().await);
        assert_eq!(info_a.identity.id, cfg_b.device_id);
        assert_eq!(info_a.certificate, cfg_b.cert_der);
        assert_eq!(info_b.identity.name, "A");
        assert_eq!(info_b.transport, Transport::Bluetooth);

        assert!(link_a.send(&plugins::ping_packet(Some("over bluetooth"))));
        match ev_b.recv().await {
            Some(LinkEvent::Packet { np, payload: None, .. }) => {
                assert_eq!(np.get_string("message", ""), "over bluetooth")
            }
            _ => panic!("expected the ping"),
        }

        for (from, to) in [(&link_a, &mut ev_b), (&link_b, &mut ev_a)] {
            let data: Vec<u8> = (0..300_000u32).map(|i| (i % 253) as u8).collect();
            let path = dir.join(format!("payload-{}", from.link_id));
            std::fs::write(&path, &data).unwrap();
            let mut np = NetworkPacket::new("kdeconnect.share.request");
            np.set_string("filename", "x.bin");
            np.payload = Some(klink_protocol::Payload { payload_size: data.len() as i64 });
            let done = from.send_with_payload(np, tokio::fs::File::open(&path).await.unwrap());
            match to.recv().await {
                Some(LinkEvent::Packet { np, payload: Some(mut p), .. }) => {
                    assert_eq!(np.payload_size(), data.len() as i64);
                    let mut got = Vec::new();
                    p.read_to_end(&mut got).await.unwrap();
                    assert!(got == data);
                }
                _ => panic!("expected a packet with a payload"),
            }
            assert_eq!(done.await.unwrap(), Ok(()));
        }
        link_a.disconnect();
        assert!(matches!(ev_a.recv().await, Some(LinkEvent::Lost { .. })));
        assert!(matches!(ev_b.recv().await, Some(LinkEvent::Lost { .. })));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn device_classes() {
        assert!(may_run_kde_connect(None));
        assert!(may_run_kde_connect(Some(0x5a020c))); // smartphone
        assert!(!may_run_kde_connect(Some(0x240404))); // headset (audio/video)
        assert!(!may_run_kde_connect(Some(0x002580))); // mouse (peripheral)
        assert!(is_phone_or_computer(Some(0x5a020c)));
        assert!(is_phone_or_computer(Some(0x7c010c))); // laptop
        assert!(!is_phone_or_computer(Some(0x240404)));
    }
}
