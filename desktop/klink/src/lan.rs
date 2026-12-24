//! Port of `LanLinkProvider.kt` and `LanLink.kt` on tokio: UDP identity broadcasts on port
//! 1716, a TCP listener on the first free port from 1716 to 1764, the identity handshake,
//! TLS with the right side as client, the protocol-8 identity exchange inside TLS, and one
//! link per device that reads and writes packet lines.
//!
//! Payloads travel as in `LanLink`: the sender opens a server socket from port 1739, puts its
//! port in `payloadTransferInfo`, and the receiver connects to it; both ends then speak TLS
//! with the sender as server, and the payload's bytes follow.
//!
//! Beyond the original (ADR-019): identity broadcasts go out of every interface and to the
//! default gateway, so a phone's mobile hotspot is reached from either side; a device can be
//! reached by address or host name on another network (`connect_to`), the way the desktop's
//! `deviceDiscovered` connects to an mDNS result; and links can run through a relay
//! (`crate::relay`), with payloads relayed too. The trusted-network setting is left out (every
//! network is trusted here).

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use klink_protocol::NetworkPacket;
use klink_protocol::identity::{DeviceIdentity, PROTOCOL_VERSION};
use klink_protocol::packet::{self, Value};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{mpsc, oneshot};
use tokio_rustls::{TlsAcceptor, TlsConnector, TlsStream};

use crate::config::Config;
use crate::{config, plugins, tls};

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
    /// The device's address when it is reached directly over IP.
    pub address: Option<SocketAddr>,
    pub transport: Transport,
    /// Where the device is, for people: an address, `relay` or a Bluetooth address.
    pub endpoint: String,
}

/// A payload being received: the bytes the sender streams over its payload socket.
pub type IncomingPayload = Box<dyn AsyncRead + Send + Unpin>;

pub(crate) enum LinkMsg {
    Send(String),
    SendWithPayload {
        np: Box<NetworkPacket>,
        payload: tokio::fs::File,
        done: oneshot::Sender<Result<(), String>>,
    },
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

static NEXT_LINK_ID: AtomicU64 = AtomicU64::new(1);

/// Link ids are unique across every backend, so a lost link is never mistaken for another.
pub(crate) fn next_link_id() -> u64 {
    NEXT_LINK_ID.fetch_add(1, Ordering::Relaxed)
}

/// How a link reaches its device. When a device is reachable more than one way the link with
/// the highest priority carries its packets, as in the original (`LanLinkProvider` 20,
/// `BluetoothLinkProvider` 10); a relayed link is the last resort.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Transport {
    Lan,
    Bluetooth,
    Relay,
}

impl Transport {
    pub fn priority(self) -> u8 {
        match self {
            Transport::Lan => 20,
            Transport::Bluetooth => 10,
            Transport::Relay => 5,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Transport::Lan => "lan",
            Transport::Bluetooth => "bluetooth",
            Transport::Relay => "relay",
        }
    }
}

/// The sending side of a link (`LanLink`, `BluetoothLink` or a relayed link).
#[derive(Debug, Clone)]
pub struct Link {
    pub device_id: String,
    pub link_id: u64,
    pub transport: Transport,
    tx: mpsc::UnboundedSender<LinkMsg>,
}

impl Link {
    pub(crate) fn new(
        device_id: String,
        link_id: u64,
        transport: Transport,
        tx: mpsc::UnboundedSender<LinkMsg>,
    ) -> Link {
        Link { device_id, link_id, transport, tx }
    }

    /// False once the link's task has ended.
    pub fn is_open(&self) -> bool {
        !self.tx.is_closed()
    }

    /// `sendPacket`: false when the packet cannot be serialized or the link is gone.
    pub fn send(&self, np: &NetworkPacket) -> bool {
        if !crate::features::allowed(&self.device_id, &np.r#type) {
            return false;
        }
        // A password goes over TLS, to the certificate it was paired with, or not at all.
        if self.transport == Transport::Bluetooth && np.r#type == crate::unlock::PACKET_TYPE_UNLOCK_REQUEST {
            return false;
        }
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
            self.tx.send(LinkMsg::SendWithPayload { np: Box::new(np), payload, done })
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
    transport: Transport,
    ip: Option<IpAddr>,
    tx: mpsc::UnboundedSender<LinkMsg>,
}

/// Where a link's payloads go: a socket on the device's address, as in `LanLink`, or a
/// rendezvous on the relay.
#[derive(Clone)]
pub(crate) enum Route {
    Direct(IpAddr),
    Relay(Arc<crate::relay::RelayClient>),
}

impl Route {
    fn transport(&self) -> Transport {
        match self {
            Route::Direct(_) => Transport::Lan,
            Route::Relay(_) => Transport::Relay,
        }
    }
}

enum PayloadSource {
    Listener(TcpListener),
    Relay(Arc<crate::relay::RelayClient>, String),
}

/// Who may connect from outside the private address ranges (`--accept-remote`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemotePolicy {
    /// Only the original's custom device list.
    None,
    /// Paired devices too: their certificate is checked in the TLS handshake (the default).
    Paired,
    /// Anyone, as the desktop does.
    All,
}

impl std::str::FromStr for RemotePolicy {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "none" => Ok(RemotePolicy::None),
            "paired" => Ok(RemotePolicy::Paired),
            "all" => Ok(RemotePolicy::All),
            _ => Err(format!("expected none, paired or all, not {s}")),
        }
    }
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
    /// UDP announcements are limited apart from TCP connections: a peer often announces
    /// itself and connects within the same second, and one must not block the other.
    last_udp_by_device_id: Mutex<HashMap<String, Instant>>,
    last_udp_by_ip: Mutex<HashMap<IpAddr, Instant>>,
    custom_device_addresses: Mutex<Vec<IpAddr>>,
    remote_policy: RemotePolicy,
    tcp_port: OnceLock<u16>,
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
            last_udp_by_device_id: Mutex::new(HashMap::new()),
            last_udp_by_ip: Mutex::new(HashMap::new()),
            custom_device_addresses: Mutex::new(custom_device_addresses),
            remote_policy: RemotePolicy::Paired,
            tcp_port: OnceLock::new(),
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

    /// Sets who may connect from public addresses; call before `start`.
    pub fn with_remote_policy(self: Arc<Self>, policy: RemotePolicy) -> Arc<Self> {
        let mut this = Arc::try_unwrap(self).unwrap_or_else(|_| panic!("with_remote_policy after start"));
        this.remote_policy = policy;
        Arc::new(this)
    }

    pub fn config(&self) -> &Arc<Config> {
        &self.config
    }

    fn is_allowed_address(&self, ip: IpAddr) -> bool {
        is_private_address(ip)
            || self.remote_policy == RemotePolicy::All
            || self.custom_device_addresses.lock().unwrap().contains(&ip)
    }

    /// A connection from a public address that is not a custom device may go on when it
    /// claims to be a paired device (the TLS handshake then checks the stored certificate).
    fn is_allowed_remote(&self, ip: IpAddr, identity_packet: &NetworkPacket, trusted: bool) -> bool {
        let _ = identity_packet;
        self.is_allowed_address(ip) || (trusted && self.remote_policy == RemotePolicy::Paired)
    }

    /// Adds an address to the custom device list: it gets identity packets and may connect.
    pub fn add_custom_address(&self, ip: IpAddr) {
        let mut list = self.custom_device_addresses.lock().unwrap();
        if !list.contains(&ip) {
            list.push(ip);
        }
    }

    pub fn has_device(&self, device_id: &str) -> bool {
        self.visible_devices.lock().unwrap().contains_key(device_id)
    }

    /// Whether a device is connected directly from this address.
    pub fn has_address(&self, ip: IpAddr) -> bool {
        self.visible_devices.lock().unwrap().values().any(|s| s.ip == Some(ip) && !s.tx.is_closed())
    }

    /// The transport of the device's current link through this provider, if any.
    pub fn link_transport(&self, device_id: &str) -> Option<Transport> {
        self.visible_devices.lock().unwrap().get(device_id).map(|s| s.transport)
    }

    /// `unserializeReceivedIdentityPacket`: the packet and whether the device is trusted.
    fn unserialize_received_identity_packet(
        &self,
        message: &str,
        by_device_id: &Mutex<HashMap<String, Instant>>,
    ) -> Option<(NetworkPacket, bool)> {
        let identity_packet = NetworkPacket::unserialize(message).ok()?;
        if !DeviceIdentity::is_valid_identity_packet(&identity_packet) {
            return None;
        }
        let device_id = identity_packet.get_string("deviceId", "");
        if device_id == self.config.device_id {
            return None;
        }
        if rate_limited(by_device_id, &device_id) {
            return None;
        }
        let trusted = self.config.trusted(&device_id).is_some();
        Some((identity_packet, trusted))
    }

    async fn tcp_packet_received(self: Arc<Self>, socket: TcpStream, addr: SocketAddr) {
        if rate_limited(&self.last_connection_by_ip, &addr.ip()) {
            return;
        }
        self.incoming_connection(socket, addr, Route::Direct(addr.ip())).await;
    }

    /// The rest of `tcpPacketReceived`: the peer opened the socket (directly or through the
    /// relay) and sends its identity first; this side is the TLS client.
    pub(crate) async fn incoming_connection(
        self: Arc<Self>,
        mut socket: TcpStream,
        addr: SocketAddr,
        route: Route,
    ) {
        let message =
            match tokio::time::timeout(SO_TIMEOUT, read_plain_line(&mut socket, MAX_IDENTITY_PACKET_SIZE))
                .await
            {
                Ok(Ok(m)) => m,
                _ => return,
            };
        let Some((identity_packet, trusted)) =
            self.unserialize_received_identity_packet(&message, &self.last_connection_by_device_id)
        else {
            return;
        };
        if matches!(route, Route::Direct(_)) && !self.is_allowed_remote(addr.ip(), &identity_packet, trusted)
        {
            return log(format!("refusing a connection from public address {}", addr.ip()));
        }
        let target_device_id = identity_packet.get_string_or_null("targetDeviceId");
        let target_protocol_version = identity_packet.get_int_or_null("targetProtocolVersion");
        if target_device_id.is_some_and(|t| t != self.config.device_id) {
            return;
        }
        if target_protocol_version.is_some_and(|v| v != PROTOCOL_VERSION) {
            return;
        }
        self.identity_packet_received(
            Some(identity_packet),
            None,
            socket,
            addr,
            ConnectionStarted::Locally,
            trusted,
            route,
        )
        .await;
    }

    async fn udp_packet_received(self: Arc<Self>, data: Vec<u8>, addr: SocketAddr) {
        if rate_limited(&self.last_udp_by_ip, &addr.ip()) {
            return;
        }
        let message = String::from_utf8_lossy(&data);
        let Some((identity_packet, trusted)) =
            self.unserialize_received_identity_packet(&message, &self.last_udp_by_device_id)
        else {
            return;
        };
        if !self.is_allowed_remote(addr.ip(), &identity_packet, trusted) {
            return;
        }
        let device_id = identity_packet.get_string("deviceId", "");
        if self.link_transport(&device_id) == Some(Transport::Lan) {
            // Already connected directly: a relayed link is replaced, a direct one is not.
            return;
        }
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
        self.identity_packet_received(
            Some(identity_packet),
            None,
            socket,
            peer,
            ConnectionStarted::Remotely,
            trusted,
            Route::Direct(addr.ip()),
        )
        .await;
    }

    /// The desktop's `deviceDiscovered` and `tcpSocketConnected`: this side opened the socket
    /// (to an address, an mDNS result or through the relay), sends its identity and is the
    /// TLS server. The peer's identity is learned inside TLS, so the peer must speak
    /// protocol 8. `expected` is the device id when it is known beforehand.
    pub(crate) async fn outgoing_connection(
        self: Arc<Self>,
        mut socket: TcpStream,
        addr: SocketAddr,
        expected: Option<String>,
        route: Route,
    ) {
        configure_socket(&socket);
        let mut my_identity = self.my_identity().to_identity_packet();
        if let Some(id) = &expected {
            my_identity.set_string("targetDeviceId", id);
            my_identity.set_int("targetProtocolVersion", PROTOCOL_VERSION);
        }
        if let Some(port) = self.tcp_port() {
            my_identity.set_int("tcpPort", i32::from(port));
        }
        let Ok(line) = my_identity.serialize() else {
            return;
        };
        if socket.write_all(line.as_bytes()).await.is_err() || socket.flush().await.is_err() {
            return;
        }
        self.identity_packet_received(None, expected, socket, addr, ConnectionStarted::Remotely, true, route)
            .await;
    }

    /// Connects to a device at an address on any network, as the desktop does with an mDNS
    /// result: by TCP to `port` (1716 when not given), and with an identity packet over UDP
    /// so that a device that cannot be reached can still connect back.
    pub async fn connect_to(
        self: &Arc<Self>,
        host: &str,
        port: Option<u16>,
        expected: Option<String>,
        manual: bool,
    ) -> io::Result<()> {
        let port = port.unwrap_or(MIN_PORT);
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await?.collect();
        let Some(&first) = addrs.iter().find(|a| a.is_ipv4()).or(addrs.first()) else {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("{host} has no address")));
        };
        self.add_custom_address(first.ip());
        // Retries skip an address already linked; a connect asked for by hand does not, as
        // several devices can share one address (apps on one phone, NAT).
        if expected.as_deref().is_some_and(|id| self.has_device(id))
            || (!manual && self.has_address(first.ip()))
        {
            return Ok(()); // already connected
        }
        self.send_udp_identity_to(&[first.ip()]).await;
        let socket = tokio::time::timeout(SO_TIMEOUT, TcpStream::connect(first))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, format!("{first} did not answer")))??;
        let this = self.clone();
        tokio::spawn(async move {
            this.outgoing_connection(socket, first, expected, Route::Direct(first.ip())).await
        });
        Ok(())
    }

    /// `identityPacketReceived`: TLS, the secure identity exchange, then the link. `plain` is
    /// the identity received before TLS; without it (`outgoing_connection`) the checks on the
    /// device run on the identity received inside TLS.
    #[allow(clippy::too_many_arguments)]
    async fn identity_packet_received(
        self: Arc<Self>,
        plain: Option<NetworkPacket>,
        expected: Option<String>,
        socket: TcpStream,
        addr: SocketAddr,
        connection_started: ConnectionStarted,
        trusted: bool,
        route: Route,
    ) {
        let (mut device_id, protocol_version) = match &plain {
            Some(p) => (p.get_string("deviceId", ""), p.get_int("protocolVersion", -1)),
            None => (expected.clone().unwrap_or_default(), PROTOCOL_VERSION),
        };
        let stored = if trusted && plain.is_some() { self.config.trusted(&device_id) } else { None };
        if let Some(stored) = &stored {
            if stored.protocol_version > protocol_version {
                log(format!("refusing protocol downgrade from {device_id}"));
                return;
            }
            if stored.certificate_der().is_none() {
                return;
            }
        }
        if plain.is_some()
            && !trusted
            && self.visible_devices.lock().unwrap().len() >= MAX_UNPAIRED_CONNECTIONS
        {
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
        let shown = if device_id.is_empty() { addr.to_string() } else { device_id.clone() };
        let stream = match tokio::time::timeout(SO_TIMEOUT, handshake).await {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => return log(format!("TLS handshake with {shown} failed: {e}")),
            Err(_) => return log(format!("TLS handshake with {shown} timed out")),
        };
        let Some(certificate) =
            stream.get_ref().1.peer_certificates().and_then(|c| c.first()).map(|c| c.to_vec())
        else {
            return log(format!("{shown} presented no certificate"));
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
            if plain.is_none() {
                // Nothing was known before TLS: the checks of `identityPacketReceived` run now.
                device_id = secure.get_string("deviceId", "");
                if expected.as_ref().is_some_and(|e| *e != device_id) || device_id == self.config.device_id {
                    return log(format!("{addr} is not the expected device"));
                }
                if self.config.cert_der == certificate {
                    return;
                }
                match self.config.trusted(&device_id) {
                    Some(stored) => {
                        if stored.protocol_version > secure.get_int("protocolVersion", -1) {
                            return log(format!("refusing protocol downgrade from {device_id}"));
                        }
                        if stored.certificate_der().as_deref() != Some(certificate.as_slice()) {
                            return log(format!(
                                "{device_id} presented a different certificate than when paired"
                            ));
                        }
                    }
                    None => {
                        if self.visible_devices.lock().unwrap().len() >= MAX_UNPAIRED_CONNECTIONS {
                            return;
                        }
                        if config::cert_common_name(&certificate).as_deref() != Some(device_id.as_str()) {
                            return log(format!("{device_id}'s certificate is for another device"));
                        }
                    }
                }
            }
            if !DeviceIdentity::is_valid_identity_packet(&secure)
                || secure.get_int("protocolVersion", -1) != protocol_version
                || secure.get_string("deviceId", "") != device_id
            {
                return log(format!("secure identity from {device_id} does not match"));
            }
            secure
        } else {
            match plain {
                Some(p) => p,
                None => return,
            }
        };
        let transport = route.transport();
        let info = PeerInfo {
            identity: DeviceIdentity::from_identity_packet(&secure_identity_packet),
            certificate,
            address: (transport == Transport::Lan).then_some(addr),
            transport,
            endpoint: if transport == Transport::Lan { addr.to_string() } else { format!("relay:{addr}") },
        };
        if transport == Transport::Lan && self.config.trusted(&device_id).is_some() {
            let port = if connection_started == ConnectionStarted::Remotely {
                Some(addr.port())
            } else {
                u16::try_from(secure_identity_packet.get_int("tcpPort", 0)).ok().filter(|p| *p != 0)
            };
            self.config.remember_address(&device_id, addr.ip(), port);
        }
        self.add_or_update_link(info, reader, write_half, route);
    }

    fn add_or_update_link(
        self: &Arc<Self>,
        info: PeerInfo,
        reader: BufReader<tokio::io::ReadHalf<TlsStream<TcpStream>>>,
        writer: tokio::io::WriteHalf<TlsStream<TcpStream>>,
        route: Route,
    ) {
        let mut visible = self.visible_devices.lock().unwrap();
        let device_id = info.identity.id.clone();
        let updated = match visible.get(&device_id) {
            Some(slot) if slot.certificate != info.certificate => return, // the new socket is dropped
            // A relayed link does not replace a direct one.
            Some(slot) if slot.transport.priority() > info.transport.priority() && !slot.tx.is_closed() => {
                return;
            }
            Some(slot) => {
                let _ = slot.tx.send(LinkMsg::Close); // `reset`: the old socket is closed
                true
            }
            None => false,
        };
        let link_id = next_link_id();
        let (tx, rx) = mpsc::unbounded_channel();
        visible.insert(
            device_id.clone(),
            LinkSlot {
                link_id,
                certificate: info.certificate.clone(),
                transport: info.transport,
                ip: info.address.map(|a| a.ip()),
                tx: tx.clone(),
            },
        );
        let link = Link::new(device_id.clone(), link_id, info.transport, tx);
        let peer_certificate = info.certificate.clone();
        let _ = self.events.send(LinkEvent::Connected { info, link, updated });
        drop(visible);
        let this = self.clone();
        tokio::spawn(async move {
            this.run_link(device_id, link_id, (route, peer_certificate), reader, writer, rx).await
        });
    }

    /// `LanLink.startListening` and `sendPacket` for one socket.
    async fn run_link(
        self: Arc<Self>,
        device_id: String,
        link_id: u64,
        (route, peer_certificate): (Route, Vec<u8>),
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
                                self.connect_payload(&np, &route, &peer_certificate).await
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
                        let mut info = packet::Map::new();
                        let source = match &route {
                            Route::Direct(_) => {
                                let server = match open_server_socket_on_free_port(PAYLOAD_TRANSFER_MIN_PORT).await {
                                    Ok(s) => s,
                                    Err(e) => {
                                        let _ = done.send(Err(e.to_string()));
                                        continue;
                                    }
                                };
                                let port = server.local_addr().map(|a| a.port()).unwrap_or(0);
                                info.insert("port".into(), Value::from(port));
                                PayloadSource::Listener(server)
                            }
                            Route::Relay(relay) => {
                                let token = uuid::Uuid::new_v4().simple().to_string();
                                info.insert("relayToken".into(), Value::from(token.clone()));
                                PayloadSource::Relay(relay.clone(), token)
                            }
                        };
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
                            let _ = done.send(this.send_payload(source, payload, &cert).await.map_err(|e| e.to_string()));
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
        source: PayloadSource,
        mut payload: tokio::fs::File,
        peer_certificate: &[u8],
    ) -> io::Result<()> {
        let timed_out = |_| io::Error::new(io::ErrorKind::TimedOut, "nobody connected for the payload");
        let socket = match source {
            PayloadSource::Listener(server) => {
                tokio::time::timeout(SO_TIMEOUT, server.accept()).await.map_err(timed_out)??.0
            }
            PayloadSource::Relay(relay, token) => {
                tokio::time::timeout(SO_TIMEOUT * 3, relay.offer(&token)).await.map_err(timed_out)??
            }
        };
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
        route: &Route,
        peer_certificate: &[u8],
    ) -> Option<IncomingPayload> {
        let socket = match route {
            Route::Direct(peer_ip) => {
                let port: u16 = packet::scalar(np.payload_transfer_info.get("port")?)?.parse().ok()?;
                TcpStream::connect((*peer_ip, port)).await.ok()?
            }
            Route::Relay(relay) => {
                let token = match np.payload_transfer_info.get("relayToken") {
                    Some(Value::String(content)) => content.clone(),
                    _ => return None,
                };
                tokio::time::timeout(SO_TIMEOUT, relay.take(&token)).await.ok()?.ok()?
            }
        };
        let peer_ip = socket.peer_addr().ok()?.ip();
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

    fn udp_identity_line(&self) -> Option<String> {
        let tcp_port = self.tcp_port()?;
        let mut identity = self.my_identity().to_identity_packet();
        identity.set_int("tcpPort", i32::from(tcp_port));
        identity.serialize().ok()
    }

    /// `broadcastUdpIdentityPacket`, as the desktop sends it: from every IPv4 address of every
    /// interface that is up, to the broadcast address and to that interface's own broadcast
    /// address, so the packet leaves through a hotspot or second network too, not only the
    /// default route. Then to the default gateways (the phone, when this computer is on its
    /// hotspot) and to each custom device address.
    pub async fn broadcast_udp_identity_packet(&self) {
        // The desktop's switch for networks where broadcasts are unwelcome (and for tests).
        if std::env::var_os("KLINK_DISABLE_UDP_BROADCAST").is_some() {
            let custom = self.custom_device_addresses.lock().unwrap().clone();
            return self.send_udp_identity_to(&custom).await;
        }
        let Some(line) = self.udp_identity_line() else {
            return;
        };
        for iface in local_ipv4_interfaces() {
            let Ok(socket) = UdpSocket::bind((iface.ip, 0)).await else {
                continue;
            };
            let _ = socket.set_broadcast(true);
            let mut targets = vec![Ipv4Addr::BROADCAST];
            targets.extend(iface.broadcast.filter(|b| *b != Ipv4Addr::BROADCAST));
            for target in targets {
                if let Err(e) = socket.send_to(line.as_bytes(), (target, UDP_PORT)).await {
                    log(format!("UDP identity to {target} from {} failed: {e}", iface.ip));
                }
            }
        }
        let mut unicast: Vec<IpAddr> = default_gateways().into_iter().map(IpAddr::V4).collect();
        unicast.extend(self.custom_device_addresses.lock().unwrap().iter().copied());
        unicast.dedup();
        self.send_udp_identity_to(&unicast).await;
    }

    /// `sendUdpIdentityPacket` to the given addresses.
    pub async fn send_udp_identity_to(&self, targets: &[IpAddr]) {
        let Some(line) = self.udp_identity_line() else {
            return;
        };
        let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await else {
            return;
        };
        let _ = socket.set_broadcast(true);
        for ip in targets {
            if let Err(e) = socket.send_to(line.as_bytes(), (*ip, UDP_PORT)).await {
                log(format!("UDP identity to {ip} failed: {e}"));
            }
        }
    }
}

/// Whether [ip] is one of this computer's own addresses.
pub fn is_this_computer(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || local_ipv4_interfaces().iter().any(|i| i.ip == v4),
        v6 => v6.is_loopback(),
    }
}

/// An IPv4 address of an interface that is up, and its broadcast address.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LocalInterface {
    pub name: String,
    pub ip: Ipv4Addr,
    pub broadcast: Option<Ipv4Addr>,
}

/// The IPv4 addresses of this machine, loopback left out.
pub fn local_ipv4_interfaces() -> Vec<LocalInterface> {
    let Ok(list) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut out: Vec<LocalInterface> = list
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(v4) => Some(LocalInterface {
                name: i.name,
                ip: v4.ip,
                broadcast: v4.broadcast.or_else(|| {
                    // Some systems do not report it: work it out from the netmask.
                    let mask = u32::from(v4.netmask);
                    (mask != u32::MAX).then(|| Ipv4Addr::from(u32::from(v4.ip) | !mask))
                }),
            }),
            _ => None,
        })
        .collect();
    out.sort_by(|a, b| (&a.name, a.ip).cmp(&(&b.name, b.ip)));
    out
}

/// The default gateways from `/proc/net/route` (Linux): on a phone's hotspot, the phone.
/// Only private addresses are kept.
pub fn default_gateways() -> Vec<Ipv4Addr> {
    std::fs::read_to_string("/proc/net/route").map(|t| parse_default_gateways(&t)).unwrap_or_default()
}

fn parse_default_gateways(table: &str) -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    for line in table.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 || cols[1] != "00000000" {
            continue;
        }
        let Ok(raw) = u32::from_str_radix(cols[2], 16) else {
            continue;
        };
        // The kernel prints the address in host order, little-endian on every Linux we run on.
        let ip = Ipv4Addr::from(raw.swap_bytes());
        if !ip.is_unspecified() && is_private_address(IpAddr::V4(ip)) && !out.contains(&ip) {
            out.push(ip);
        }
    }
    out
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
    fn gateways_from_route_table() {
        let table = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
            wlan0\t00000000\t012BA8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
            wlan0\t002BA8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0\n\
            eth0\t00000000\t08080808\t0003\t0\t0\t100\t00000000\t0\t0\t0\n";
        assert_eq!(parse_default_gateways(table), vec![Ipv4Addr::new(192, 168, 43, 1)]);
    }

    #[test]
    fn rate_limit() {
        let map = Mutex::new(HashMap::new());
        assert!(!rate_limited(&map, &"a"));
        assert!(rate_limited(&map, &"a"));
        assert!(!rate_limited(&map, &"b"));
    }
}
