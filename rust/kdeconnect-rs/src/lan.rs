//! Port of `LanLinkProvider.kt` and `LanLink.kt` on tokio: UDP identity broadcasts on port
//! 1716, a TCP listener on the first free port from 1716 to 1764, the identity handshake,
//! TLS with the right side as client, the protocol-8 identity exchange inside TLS, and one
//! link per device that reads and writes packet lines.
//!
//! Payloads travel as in `LanLink`: the sender opens a server socket from port 1739, puts its
//! port in `payloadTransferInfo`, and the receiver connects to it; both ends then speak TLS
//! with the sender as server, and the payload's bytes follow.
//!
//! Left out from the original: mDNS discovery, network-change handling and the trusted-network
//! setting (every network is trusted here).

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use api_rs::port::NetworkPacket;
use api_rs::port::kjson::{self, Value};
use identityapi_rs::port::identity::{DeviceIdentity, PROTOCOL_VERSION};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{mpsc, oneshot};
use tokio_rustls::{TlsAcceptor, TlsConnector, TlsStream};

use crate::config::Config;
use crate::{plugins, tls};

pub const UDP_PORT: u16 = 1716;
pub const MIN_PORT: u16 = 1716;
pub const MAX_PORT: u16 = 1764;
pub const PAYLOAD_TRANSFER_MIN_PORT: u16 = 1739;
const MAX_IDENTITY_PACKET_SIZE: usize = 1024 * 512;
const MAX_UDP_PACKET_SIZE: usize = 1024 * 512;
const MILLIS_DELAY_BETWEEN_CONNECTIONS_TO_SAME_DEVICE: Duration = Duration::from_millis(1000);
const MAX_RATE_LIMIT_ENTRIES: usize = 255;
const MAX_UNPAIRED_CONNECTIONS: usize = 42;
const MAX_PACKET_SIZE: usize = 32 * 1024 * 1024;
const MAX_UNPAIRED_PACKET_SIZE: usize = 64 * 1024;
/// `soTimeout`: how long a handshake read may wait.
const SO_TIMEOUT: Duration = Duration::from_secs(10);

/// What the device side learns from a connection: the identity sent inside TLS (or the plain
/// one for protocol 7) and the certificate the peer presented.
#[derive(Debug, Clone)]
pub struct PeerInfo {
    pub identity: DeviceIdentity,
    pub certificate: Vec<u8>,
    pub address: SocketAddr,
}

/// A payload being received: the bytes the sender streams over its payload socket.
pub type IncomingPayload = Box<dyn AsyncRead + Send + Unpin>;

enum LinkMsg {
    Send(String),
    SendWithPayload { np: NetworkPacket, payload: tokio::fs::File, done: oneshot::Sender<Result<(), String>> },
    Close,
}

impl std::fmt::Debug for LinkMsg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            LinkMsg::Send(_) => "Send",
            LinkMsg::SendWithPayload { .. } => "SendWithPayload",
            LinkMsg::Close => "Close",
        })
    }
}

/// The sending side of a `LanLink`.
#[derive(Debug, Clone)]
pub struct Link {
    pub device_id: String,
    pub link_id: u64,
    tx: mpsc::UnboundedSender<LinkMsg>,
}

impl Link {
    /// `sendPacket`: false when the packet cannot be serialized or the link is gone.
    pub fn send(&self, np: &NetworkPacket) -> bool {
        match np.serialize() {
            Ok(line) => self.tx.send(LinkMsg::Send(line)).is_ok(),
            Err(_) => false,
        }
    }

    /// `sendPacket` for a packet with a payload (`np.payload` gives its size). The receiver
    /// resolves once the payload is sent or has failed, like `sendPacketBlocking`.
    pub fn send_with_payload(
        &self,
        np: NetworkPacket,
        payload: tokio::fs::File,
    ) -> oneshot::Receiver<Result<(), String>> {
        let (done, rx) = oneshot::channel();
        if let Err(mpsc::error::SendError(LinkMsg::SendWithPayload { done, .. })) =
            self.tx.send(LinkMsg::SendWithPayload { np, payload, done })
        {
            let _ = done.send(Err("link closed".into()));
        }
        rx
    }

    pub fn disconnect(&self) {
        let _ = self.tx.send(LinkMsg::Close);
    }
}

pub enum LinkEvent {
    /// `onConnectionReceived`, or `onDeviceInfoUpdated` when `updated` (the link was reset).
    Connected {
        info: PeerInfo,
        link: Link,
        updated: bool,
    },
    Packet {
        device_id: String,
        link_id: u64,
        np: NetworkPacket,
        payload: Option<IncomingPayload>,
    },
    /// `onConnectionLost`.
    Lost {
        device_id: String,
        link_id: u64,
    },
}

struct LinkSlot {
    link_id: u64,
    certificate: Vec<u8>,
    tx: mpsc::UnboundedSender<LinkMsg>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConnectionStarted {
    Locally,
    Remotely,
}

pub struct LanLinkProvider {
    config: Arc<Config>,
    events: mpsc::UnboundedSender<LinkEvent>,
    visible_devices: Mutex<HashMap<String, LinkSlot>>,
    last_connection_by_device_id: Mutex<HashMap<String, Instant>>,
    last_connection_by_ip: Mutex<HashMap<IpAddr, Instant>>,
    custom_device_addresses: Vec<IpAddr>,
    tcp_port: OnceLock<u16>,
    next_link_id: AtomicU64,
}

fn log(msg: impl AsRef<str>) {
    eprintln!("[lan] {}", msg.as_ref());
}

/// `isPrivateAddress`: loopback, site-local, link-local, CGNAT or IPv6 unique local.
pub fn is_private_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || (o[0] == 100 && (o[1] & 0xC0) == 64)
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            v6.is_loopback()
                || (s[0] & 0xFFC0) == 0xFEC0 // site-local
                || (s[0] & 0xFFC0) == 0xFE80 // link-local
                || (s[0] & 0xFE00) == 0xFC00 // unique local
        }
    }
}

enum LineError {
    Io,
    TooLong,
}

/// `readLineBounded` over a buffered stream, keeping a partial line in `buf` so that a read
/// cancelled by `select!` loses nothing. The line keeps its `\n`, decoded like Java's
/// `ByteArrayOutputStream.toString()` (malformed UTF-8 becomes U+FFFD).
async fn read_line_bounded<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max: usize,
) -> Result<String, LineError> {
    loop {
        let avail = reader.fill_buf().await.map_err(|_| LineError::Io)?;
        if avail.is_empty() {
            return Err(LineError::Io); // "Stream closed"
        }
        let take = avail.len().min(max.saturating_sub(buf.len()));
        if let Some(pos) = avail[..take].iter().position(|&b| b == b'\n') {
            buf.extend_from_slice(&avail[..=pos]);
            reader.consume(pos + 1);
            let line = String::from_utf8_lossy(buf).into_owned();
            buf.clear();
            return Ok(line);
        }
        buf.extend_from_slice(&avail[..take]);
        reader.consume(take);
        if buf.len() >= max {
            buf.clear();
            return Err(LineError::TooLong);
        }
    }
}

/// `readLineBounded` on a plain socket, a byte at a time so nothing after the line (the TLS
/// handshake) is consumed.
async fn read_plain_line(stream: &mut TcpStream, max: usize) -> io::Result<String> {
    let mut buf = Vec::with_capacity(1024);
    loop {
        let b = stream.read_u8().await?;
        buf.push(b);
        if b == b'\n' {
            return Ok(String::from_utf8_lossy(&buf).into_owned());
        }
        if buf.len() >= max {
            return Err(io::Error::other("line too long"));
        }
    }
}

/// `configureSocket` and `enableKeepAlive`.
fn configure_socket(stream: &TcpStream) {
    let _ = stream.set_nodelay(true);
    let sock = socket2::SockRef::from(stream);
    let keepalive = socket2::TcpKeepalive::new()
        .with_time(Duration::from_secs(30))
        .with_interval(Duration::from_secs(10))
        .with_retries(3);
    let _ = sock.set_tcp_keepalive(&keepalive);
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let _ = sock.set_tcp_user_timeout(Some(Duration::from_secs(60)));
}

async fn open_server_socket_on_free_port(min_port: u16) -> io::Result<TcpListener> {
    for port in min_port..=MAX_PORT {
        if let Ok(listener) = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
            return Ok(listener);
        }
    }
    Err(io::Error::other("No more ports available"))
}

fn rate_limited<K: std::hash::Hash + Eq + Clone>(map: &Mutex<HashMap<K, Instant>>, key: &K) -> bool {
    let now = Instant::now();
    let mut map = map.lock().unwrap();
    if let Some(last) = map.get(key)
        && *last + MILLIS_DELAY_BETWEEN_CONNECTIONS_TO_SAME_DEVICE > now
    {
        return true;
    }
    map.insert(key.clone(), now);
    if map.len() > MAX_RATE_LIMIT_ENTRIES {
        map.retain(|_, t| *t + MILLIS_DELAY_BETWEEN_CONNECTIONS_TO_SAME_DEVICE >= now);
    }
    false
}

impl LanLinkProvider {
    pub fn new(
        config: Arc<Config>,
        custom_device_addresses: Vec<IpAddr>,
        events: mpsc::UnboundedSender<LinkEvent>,
    ) -> Arc<Self> {
        Arc::new(LanLinkProvider {
            config,
            events,
            visible_devices: Mutex::new(HashMap::new()),
            last_connection_by_device_id: Mutex::new(HashMap::new()),
            last_connection_by_ip: Mutex::new(HashMap::new()),
            custom_device_addresses,
            tcp_port: OnceLock::new(),
            next_link_id: AtomicU64::new(1),
        })
    }

    /// `DeviceHelper.getDeviceInfo`.
    pub fn my_identity(&self) -> DeviceIdentity {
        DeviceIdentity {
            id: self.config.device_id.clone(),
            name: self.config.device_name.clone(),
            device_type: self.config.device_type,
            protocol_version: PROTOCOL_VERSION,
            incoming_capabilities: Some(plugins::incoming_capabilities()),
            outgoing_capabilities: Some(plugins::outgoing_capabilities()),
        }
    }

    pub fn tcp_port(&self) -> Option<u16> {
        self.tcp_port.get().copied()
    }

    /// `onStart`: the UDP and TCP listeners, then a broadcast.
    pub async fn start(self: &Arc<Self>) -> io::Result<()> {
        match self.setup_udp_listener() {
            Ok(udp) => {
                let this = self.clone();
                tokio::spawn(async move { this.udp_loop(udp).await });
            }
            Err(e) => log(format!("UDP listener on port {UDP_PORT} failed: {e}")),
        }
        let listener = open_server_socket_on_free_port(MIN_PORT).await?;
        let port = listener.local_addr()?.port();
        let _ = self.tcp_port.set(port);
        let this = self.clone();
        tokio::spawn(async move { this.tcp_loop(listener).await });
        self.broadcast_udp_identity_packet().await;
        Ok(())
    }

    fn setup_udp_listener(&self) -> io::Result<UdpSocket> {
        use socket2::{Domain, Protocol, Socket, Type};
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        socket.set_reuse_address(true)?;
        socket.set_broadcast(true)?;
        socket.set_nonblocking(true)?;
        socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, UDP_PORT)).into())?;
        UdpSocket::from_std(socket.into())
    }

    async fn udp_loop(self: Arc<Self>, udp: UdpSocket) {
        let mut buf = vec![0u8; MAX_UDP_PACKET_SIZE];
        loop {
            match udp.recv_from(&mut buf).await {
                Ok((n, addr)) => {
                    let data = buf[..n].to_vec();
                    let this = self.clone();
                    tokio::spawn(async move { this.udp_packet_received(data, addr).await });
                }
                Err(e) => log(format!("UDP receive failed: {e}")),
            }
        }
    }

    async fn tcp_loop(self: Arc<Self>, listener: TcpListener) {
        loop {
            match listener.accept().await {
                Ok((socket, addr)) => {
                    configure_socket(&socket);
                    let this = self.clone();
                    tokio::spawn(async move { this.tcp_packet_received(socket, addr).await });
                }
                Err(e) => log(format!("TCP accept failed: {e}")),
            }
        }
    }

    fn is_allowed_address(&self, ip: IpAddr) -> bool {
        is_private_address(ip) || self.custom_device_addresses.contains(&ip)
    }

    /// `unserializeReceivedIdentityPacket`: the packet and whether the device is trusted.
    fn unserialize_received_identity_packet(&self, message: &str) -> Option<(NetworkPacket, bool)> {
        let identity_packet = match NetworkPacket::unserialize(message) {
            Ok(np) => np,
            Err(e) if e.is_serialization_exception() => return None,
            Err(e) => {
                // The original lets this exception escape its worker thread, which on
                // Android ends the app. Here the connection is dropped instead.
                log(format!("identity packet threw {} (uncaught in the original): {}", e.class, e.message));
                return None;
            }
        };
        if !DeviceIdentity::is_valid_identity_packet(&identity_packet) {
            return None;
        }
        let device_id = identity_packet.get_string("deviceId", "");
        if device_id == self.config.device_id {
            return None;
        }
        if rate_limited(&self.last_connection_by_device_id, &device_id) {
            return None;
        }
        let trusted = self.config.trusted(&device_id).is_some();
        Some((identity_packet, trusted))
    }

    async fn tcp_packet_received(self: Arc<Self>, mut socket: TcpStream, addr: SocketAddr) {
        if rate_limited(&self.last_connection_by_ip, &addr.ip()) || !self.is_allowed_address(addr.ip()) {
            return;
        }
        let message =
            match tokio::time::timeout(SO_TIMEOUT, read_plain_line(&mut socket, MAX_IDENTITY_PACKET_SIZE))
                .await
            {
                Ok(Ok(m)) => m,
                _ => return,
            };
        let Some((identity_packet, trusted)) = self.unserialize_received_identity_packet(&message) else {
            return;
        };
        let target_device_id = identity_packet.get_string_or_null("targetDeviceId");
        let target_protocol_version = identity_packet.get_int_or_null("targetProtocolVersion");
        if target_device_id.is_some_and(|t| t != self.config.device_id) {
            return;
        }
        if target_protocol_version.is_some_and(|v| v != PROTOCOL_VERSION) {
            return;
        }
        self.identity_packet_received(identity_packet, socket, addr, ConnectionStarted::Locally, trusted)
            .await;
    }

    async fn udp_packet_received(self: Arc<Self>, data: Vec<u8>, addr: SocketAddr) {
        if rate_limited(&self.last_connection_by_ip, &addr.ip()) || !self.is_allowed_address(addr.ip()) {
            return;
        }
        let message = String::from_utf8_lossy(&data);
        let Some((identity_packet, trusted)) = self.unserialize_received_identity_packet(&message) else {
            return;
        };
        let tcp_port = identity_packet.get_int("tcpPort", i32::from(MIN_PORT));
        if !(i32::from(MIN_PORT)..=i32::from(MAX_PORT)).contains(&tcp_port) {
            return;
        }
        let Ok(mut socket) = TcpStream::connect((addr.ip(), tcp_port as u16)).await else {
            return;
        };
        configure_socket(&socket);
        let mut my_identity = self.my_identity().to_identity_packet();
        my_identity.set_string("targetDeviceId", &identity_packet.get_string("deviceId", ""));
        // The original sends the peer's protocol version back as a string.
        my_identity.set_string("targetProtocolVersion", &identity_packet.get_string("protocolVersion", ""));
        let Ok(line) = my_identity.serialize() else {
            return;
        };
        if socket.write_all(line.as_bytes()).await.is_err() || socket.flush().await.is_err() {
            return;
        }
        let peer = SocketAddr::new(addr.ip(), tcp_port as u16);
        self.identity_packet_received(identity_packet, socket, peer, ConnectionStarted::Remotely, trusted)
            .await;
    }

    /// `identityPacketReceived`: TLS, the secure identity exchange, then the link.
    async fn identity_packet_received(
        self: Arc<Self>,
        identity_packet: NetworkPacket,
        socket: TcpStream,
        addr: SocketAddr,
        connection_started: ConnectionStarted,
        trusted: bool,
    ) {
        let device_id = identity_packet.get_string("deviceId", "");
        let protocol_version = identity_packet.get_int("protocolVersion", -1);
        let stored = if trusted { self.config.trusted(&device_id) } else { None };
        if let Some(stored) = &stored {
            if stored.protocol_version > protocol_version {
                log(format!("refusing protocol downgrade from {device_id}"));
                return;
            }
            if stored.certificate_der().is_none() {
                return;
            }
        }
        if !trusted && self.visible_devices.lock().unwrap().len() >= MAX_UNPAIRED_CONNECTIONS {
            return;
        }

        let client_mode = connection_started == ConnectionStarted::Locally;
        let handshake = async {
            let cfg = &self.config;
            let stream: TlsStream<TcpStream> = if client_mode {
                let config = tls::client_config(&cfg.cert_der, &cfg.key_pem).map_err(io::Error::other)?;
                let name = ServerName::IpAddress(addr.ip().into());
                TlsConnector::from(config).connect(name, socket).await?.into()
            } else {
                let config =
                    tls::server_config(&cfg.cert_der, &cfg.key_pem, trusted).map_err(io::Error::other)?;
                TlsAcceptor::from(config).accept(socket).await?.into()
            };
            io::Result::Ok(stream)
        };
        let stream = match tokio::time::timeout(SO_TIMEOUT, handshake).await {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => return log(format!("TLS handshake with {device_id} failed: {e}")),
            Err(_) => return log(format!("TLS handshake with {device_id} timed out")),
        };
        let Some(certificate) =
            stream.get_ref().1.peer_certificates().and_then(|c| c.first()).map(|c| c.to_vec())
        else {
            return log(format!("{device_id} presented no certificate"));
        };
        // For a trusted device the original's trust manager accepts only the stored certificate.
        if let Some(stored) = &stored
            && stored.certificate_der().as_deref() != Some(certificate.as_slice())
        {
            return log(format!("{device_id} presented a different certificate than when paired"));
        }

        let (read_half, mut write_half) = tokio::io::split(stream);
        let mut reader = BufReader::new(read_half);
        let secure_identity_packet = if protocol_version >= 8 {
            let exchange = async {
                let line = self.my_identity().to_identity_packet().serialize().ok()?;
                write_half.write_all(line.as_bytes()).await.ok()?;
                write_half.flush().await.ok()?;
                let mut buf = Vec::new();
                let line = read_line_bounded(&mut reader, &mut buf, MAX_IDENTITY_PACKET_SIZE).await.ok()?;
                NetworkPacket::unserialize(&line).ok()
            };
            let Ok(Some(secure)) = tokio::time::timeout(SO_TIMEOUT, exchange).await else {
                return;
            };
            if !DeviceIdentity::is_valid_identity_packet(&secure)
                || secure.get_int("protocolVersion", -1) != protocol_version
                || secure.get_string("deviceId", "") != device_id
            {
                return log(format!("secure identity from {device_id} does not match"));
            }
            secure
        } else {
            identity_packet
        };
        let info = PeerInfo {
            identity: DeviceIdentity::from_identity_packet(&secure_identity_packet),
            certificate,
            address: addr,
        };
        self.add_or_update_link(info, reader, write_half);
    }

    fn add_or_update_link(
        self: &Arc<Self>,
        info: PeerInfo,
        reader: BufReader<tokio::io::ReadHalf<TlsStream<TcpStream>>>,
        writer: tokio::io::WriteHalf<TlsStream<TcpStream>>,
    ) {
        let mut visible = self.visible_devices.lock().unwrap();
        let device_id = info.identity.id.clone();
        let updated = match visible.get(&device_id) {
            Some(slot) if slot.certificate != info.certificate => return, // the new socket is dropped
            Some(slot) => {
                let _ = slot.tx.send(LinkMsg::Close); // `reset`: the old socket is closed
                true
            }
            None => false,
        };
        let link_id = self.next_link_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::unbounded_channel();
        visible.insert(
            device_id.clone(),
            LinkSlot { link_id, certificate: info.certificate.clone(), tx: tx.clone() },
        );
        let link = Link { device_id: device_id.clone(), link_id, tx };
        let peer = (info.address.ip(), info.certificate.clone());
        let _ = self.events.send(LinkEvent::Connected { info, link, updated });
        drop(visible);
        let this = self.clone();
        tokio::spawn(async move { this.run_link(device_id, link_id, peer, reader, writer, rx).await });
    }

    /// `LanLink.startListening` and `sendPacket` for one socket.
    async fn run_link(
        self: Arc<Self>,
        device_id: String,
        link_id: u64,
        (peer_ip, peer_certificate): (IpAddr, Vec<u8>),
        mut reader: BufReader<tokio::io::ReadHalf<TlsStream<TcpStream>>>,
        mut writer: tokio::io::WriteHalf<TlsStream<TcpStream>>,
        mut rx: mpsc::UnboundedReceiver<LinkMsg>,
    ) {
        let mut buf = Vec::new();
        loop {
            let is_trusted = self.config.trusted(&device_id).is_some();
            let max_size = if is_trusted { MAX_PACKET_SIZE } else { MAX_UNPAIRED_PACKET_SIZE };
            tokio::select! {
                line = read_line_bounded(&mut reader, &mut buf, max_size) => match line {
                    Ok(line) => match NetworkPacket::unserialize(&line) {
                        Ok(np) => {
                            // `receivedNetworkPacket`: connect to the payload before handing the packet on.
                            let payload = if np.has_payload_transfer_info() {
                                self.connect_payload(&np, peer_ip, &peer_certificate).await
                            } else {
                                None
                            };
                            let _ = self.events.send(LinkEvent::Packet { device_id: device_id.clone(), link_id, np, payload });
                        }
                        Err(e) => {
                            log(format!("bad packet from {device_id}: {e}"));
                            break;
                        }
                    },
                    Err(LineError::TooLong) if is_trusted => continue,
                    Err(_) => break,
                },
                msg = rx.recv() => match msg {
                    Some(LinkMsg::Send(line)) => {
                        if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
                            break;
                        }
                    }
                    Some(LinkMsg::SendWithPayload { mut np, payload, done }) => {
                        if !np.has_payload() {
                            let ok = match np.serialize() {
                                Ok(line) => writer.write_all(line.as_bytes()).await.is_ok() && writer.flush().await.is_ok(),
                                Err(_) => false,
                            };
                            let _ = done.send(if ok { Ok(()) } else { Err("send failed".into()) });
                            if ok { continue } else { break }
                        }
                        let server = match open_server_socket_on_free_port(PAYLOAD_TRANSFER_MIN_PORT).await {
                            Ok(s) => s,
                            Err(e) => {
                                let _ = done.send(Err(e.to_string()));
                                continue;
                            }
                        };
                        let port = server.local_addr().map(|a| a.port()).unwrap_or(0);
                        let mut info = kjson::Map::new();
                        info.insert("port".into(), Value::raw(port.to_string()));
                        np.payload_transfer_info = info;
                        let Ok(line) = np.serialize() else {
                            let _ = done.send(Err("cannot serialize".into()));
                            continue;
                        };
                        if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
                            let _ = done.send(Err("main socket broken".into()));
                            break;
                        }
                        let this = self.clone();
                        let cert = peer_certificate.clone();
                        tokio::spawn(async move {
                            let _ = done.send(this.send_payload(server, payload, &cert).await.map_err(|e| e.to_string()));
                        });
                    }
                    Some(LinkMsg::Close) | None => break,
                },
            }
        }
        let _ = writer.shutdown().await;
        drop((reader, writer));
        tokio::time::sleep(Duration::from_millis(300)).await;
        let mut visible = self.visible_devices.lock().unwrap();
        if visible.get(&device_id).is_some_and(|s| s.link_id == link_id) {
            visible.remove(&device_id);
            let _ = self.events.send(LinkEvent::Lost { device_id, link_id });
        }
    }

    /// `LanLink.sendPayload`: accept the receiver within 10 seconds, TLS as server requiring the
    /// paired device's certificate, then stream the file.
    async fn send_payload(
        &self,
        server: TcpListener,
        mut payload: tokio::fs::File,
        peer_certificate: &[u8],
    ) -> io::Result<()> {
        let (socket, _) = tokio::time::timeout(SO_TIMEOUT, server.accept())
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "nobody connected for the payload"))??;
        drop(server);
        configure_socket(&socket);
        let config = tls::server_config(&self.config.cert_der, &self.config.key_pem, true)
            .map_err(io::Error::other)?;
        let mut stream = tokio::time::timeout(SO_TIMEOUT, TlsAcceptor::from(config).accept(socket))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "payload TLS timed out"))??;
        if stream.get_ref().1.peer_certificates().and_then(|c| c.first()).map(|c| c.as_ref())
            != Some(peer_certificate)
        {
            return Err(io::Error::other("Payload SSL socket failed: unexpected certificate"));
        }
        tokio::io::copy(&mut payload, &mut stream).await?;
        stream.flush().await?;
        stream.shutdown().await
    }

    /// The payload half of `receivedNetworkPacket`: connect to the sender's payload port as TLS
    /// client. Any failure leaves the packet without a payload.
    async fn connect_payload(
        &self,
        np: &NetworkPacket,
        peer_ip: IpAddr,
        peer_certificate: &[u8],
    ) -> Option<IncomingPayload> {
        let port = match np.payload_transfer_info.get("port") {
            Some(Value::Literal { content, .. }) => kjson::kotlin_to_int(content)?,
            _ => return None,
        };
        let port = u16::try_from(port).ok()?;
        let socket = TcpStream::connect((peer_ip, port)).await.ok()?;
        configure_socket(&socket);
        let config = tls::client_config(&self.config.cert_der, &self.config.key_pem).ok()?;
        let connect = TlsConnector::from(config).connect(ServerName::IpAddress(peer_ip.into()), socket);
        let stream = tokio::time::timeout(SO_TIMEOUT, connect).await.ok()?.ok()?;
        if stream.get_ref().1.peer_certificates().and_then(|c| c.first()).map(|c| c.as_ref())
            != Some(peer_certificate)
        {
            log("payload server presented an unexpected certificate");
            return None;
        }
        Some(Box::new(stream))
    }

    /// `broadcastUdpIdentityPacket` and `sendUdpIdentityPacket`: to the broadcast address
    /// and to each custom device address.
    pub async fn broadcast_udp_identity_packet(&self) {
        let Some(tcp_port) = self.tcp_port() else {
            return;
        };
        let mut identity = self.my_identity().to_identity_packet();
        identity.set_int("tcpPort", i32::from(tcp_port));
        let Ok(line) = identity.serialize() else {
            return;
        };
        let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await else {
            return;
        };
        let _ = socket.set_broadcast(true);
        let mut targets = vec![IpAddr::V4(Ipv4Addr::BROADCAST)];
        targets.extend(self.custom_device_addresses.iter().copied());
        for ip in targets {
            if let Err(e) = socket.send_to(line.as_bytes(), (ip, MIN_PORT)).await {
                log(format!("UDP identity to {ip} failed: {e}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_addresses() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.0.1",
            "100.64.0.1",
            "100.127.255.255",
            "::1",
            "fe80::1",
            "fec0::1",
            "fd00::1",
        ] {
            assert!(is_private_address(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "100.128.0.1", "192.0.2.2", "2001:db8::1"] {
            assert!(!is_private_address(ip.parse().unwrap()), "{ip}");
        }
    }

    #[tokio::test]
    async fn bounded_lines() {
        let data: &[u8] = b"abc\nhello world\nxy\n\xff\n";
        let mut r = BufReader::with_capacity(4, data);
        let mut buf = Vec::new();
        assert!(matches!(read_line_bounded(&mut r, &mut buf, 100).await, Ok(s) if s == "abc\n"));
        assert!(matches!(read_line_bounded(&mut r, &mut buf, 5).await, Err(LineError::TooLong)));
        // As in the original, the rest of the long line is read as the next line.
        assert!(matches!(read_line_bounded(&mut r, &mut buf, 100).await, Ok(s) if s == " world\n"));
        assert!(matches!(read_line_bounded(&mut r, &mut buf, 3).await, Ok(s) if s == "xy\n"));
        assert!(matches!(read_line_bounded(&mut r, &mut buf, 3).await, Ok(s) if s == "\u{fffd}\n"));
        assert!(matches!(read_line_bounded(&mut r, &mut buf, 3).await, Err(LineError::Io)));
    }

    #[test]
    fn rate_limit() {
        let map = Mutex::new(HashMap::new());
        assert!(!rate_limited(&map, &"a"));
        assert!(rate_limited(&map, &"a"));
        assert!(!rate_limited(&map, &"b"));
    }
}
