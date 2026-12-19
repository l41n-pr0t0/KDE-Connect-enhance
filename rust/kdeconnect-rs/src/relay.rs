//! Links between devices on different networks, through a relay that both can reach (ADR-019).
//!
//! KDE Connect has no relay protocol, so this one is new. The relay only joins TCP streams:
//! the devices then speak the LAN protocol through it unchanged (identity line, TLS with the
//! paired certificates, packets, payloads), so it cannot read or change what they send,
//! except the first identity line, which travels before TLS as on a LAN.
//!
//! Lines, each ending in `\n`, before a stream is joined:
//!
//! - Control connection, one per device: `KDECONNECT-RELAY 1 HELLO <deviceId> <group> [key]`,
//!   answered `OK` or `ERR <reason>`. `<group>` is the SHA-256 of a phrase the devices
//!   share, in hex; only devices of one group see each other. The relay then sends
//!   `PEER <deviceId>` for each device of the group (now and when one joins), `GONE
//!   <deviceId>` when one leaves, and `INCOMING <token>` when a device wants a link. The
//!   device may send `CONNECT <deviceId> <token>`, `PEERS` (the `PEER` lines again) and
//!   `PING` (answered `PONG`).
//! - Data connection, one per link or payload: `KDECONNECT-RELAY 1 MEET <group> <token>
//!   [key]`. The relay answers `OK` to both connections of a token once the second arrives
//!   (within 30 seconds), then copies bytes both ways until either side closes.
//!
//! A link: the device with the smaller id sends `CONNECT <peer> <token>` and meets on the
//! token; the relay tells the peer `INCOMING <token>`, and it meets too. The connecting side
//! then acts as the desktop does with an mDNS result (`outgoing_connection`), the other as
//! a TCP server that accepted it (`incoming_connection`). A payload: the sender puts a fresh
//! token in `payloadTransferInfo` as `relayToken` instead of a port, and both meet on it.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};

use crate::lan::{LanLinkProvider, Route};

pub const DEFAULT_PORT: u16 = 1780;
const MAGIC: &str = "KDECONNECT-RELAY 1";
const MAX_LINE: usize = 512;
const MEET_TIMEOUT: Duration = Duration::from_secs(30);
const PING_EVERY: Duration = Duration::from_secs(30);
const MAX_GROUP_SIZE: usize = 64;
const MAX_PENDING: usize = 4096;

fn log(msg: impl AsRef<str>) {
    eprintln!("[relay] {}", msg.as_ref());
}

/// The group id sent to the relay for a shared phrase.
pub fn group_id(phrase: &str) -> String {
    let digest = Sha256::digest(format!("kdeconnect-relay-group:{phrase}").as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn valid_word(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Reads one line a byte at a time, so nothing after it (the joined stream) is consumed.
async fn read_line(stream: &mut TcpStream) -> io::Result<String> {
    let mut buf = Vec::with_capacity(64);
    loop {
        let b = stream.read_u8().await?;
        if b == b'\n' {
            return String::from_utf8(buf).map_err(io::Error::other);
        }
        buf.push(b);
        if buf.len() > MAX_LINE {
            return Err(io::Error::other("line too long"));
        }
    }
}

/// Splits `host[:port]`, with brackets for an IPv6 address (`[::1]:1780`).
pub fn split_host_port(s: &str, default_port: u16) -> Result<(String, u16), String> {
    if let Some(rest) = s.strip_prefix('[') {
        let (host, tail) = rest.split_once(']').ok_or(format!("bad address {s}"))?;
        let port = match tail.strip_prefix(':') {
            Some(p) => p.parse().map_err(|_| format!("bad port in {s}"))?,
            None if tail.is_empty() => default_port,
            None => return Err(format!("bad address {s}")),
        };
        return Ok((host.to_string(), port));
    }
    match s.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => {
            Ok((host.to_string(), port.parse().map_err(|_| format!("bad port in {s}"))?))
        }
        _ => Ok((s.to_string(), default_port)),
    }
}

// ---------------------------------------------------------------------------------------------
// Client

/// This device's membership of a relay group.
pub struct RelayClient {
    host: String,
    port: u16,
    group: String,
    key: Option<String>,
    control: Mutex<Option<mpsc::UnboundedSender<String>>>,
}

impl RelayClient {
    pub fn new(address: &str, phrase: &str, key: Option<String>) -> Result<Arc<Self>, String> {
        let (host, port) = split_host_port(address, DEFAULT_PORT)?;
        if let Some(k) = &key
            && !valid_word(k)
        {
            return Err("the relay key may hold only letters, digits, - and _".into());
        }
        Ok(Arc::new(RelayClient { host, port, group: group_id(phrase), key, control: Mutex::new(None) }))
    }

    pub fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    fn with_key(&self, line: String) -> String {
        match &self.key {
            Some(k) => format!("{line} {k}\n"),
            None => format!("{line}\n"),
        }
    }

    async fn open(&self) -> io::Result<TcpStream> {
        let stream = tokio::time::timeout(
            Duration::from_secs(10),
            TcpStream::connect((self.host.as_str(), self.port)),
        )
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "relay did not answer"))??;
        let _ = stream.set_nodelay(true);
        Ok(stream)
    }

    /// Joins the relay's other connection with this token; the stream is then the peer's.
    pub async fn meet(&self, token: &str) -> io::Result<TcpStream> {
        let mut stream = self.open().await?;
        let line = self.with_key(format!("{MAGIC} MEET {} {token}", self.group));
        stream.write_all(line.as_bytes()).await?;
        let answer = tokio::time::timeout(MEET_TIMEOUT + Duration::from_secs(5), read_line(&mut stream))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "nobody met on the relay"))??;
        if answer != "OK" {
            return Err(io::Error::other(format!("relay: {answer}")));
        }
        Ok(stream)
    }

    /// The sending side of a relayed payload.
    pub async fn offer(&self, token: &str) -> io::Result<TcpStream> {
        self.meet(token).await
    }

    /// The receiving side of a relayed payload.
    pub async fn take(&self, token: &str) -> io::Result<TcpStream> {
        self.meet(token).await
    }

    /// Asks the relay to list the group again, so lost links are made again.
    pub fn refresh(&self) {
        if let Some(tx) = self.control.lock().unwrap().as_ref() {
            let _ = tx.send("PEERS\n".into());
        }
    }

    /// Keeps the control connection up, reconnecting with back-off, and makes links with
    /// the group's devices.
    pub async fn run(self: Arc<Self>, provider: Arc<LanLinkProvider>) {
        let mut backoff = Duration::from_secs(2);
        loop {
            match self.clone().session(&provider).await {
                Ok(()) => backoff = Duration::from_secs(2),
                Err(e) => log(format!("{}: {e}", self.address())),
            }
            *self.control.lock().unwrap() = None;
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(Duration::from_secs(60));
        }
    }

    async fn session(self: Arc<Self>, provider: &Arc<LanLinkProvider>) -> io::Result<()> {
        let me = provider.config().device_id.clone();
        let mut stream = self.open().await?;
        let relay_addr = stream.peer_addr()?;
        let hello = self.with_key(format!("{MAGIC} HELLO {me} {}", self.group));
        stream.write_all(hello.as_bytes()).await?;
        let answer = tokio::time::timeout(Duration::from_secs(10), read_line(&mut stream))
            .await
            .map_err(|_| io::Error::other("no answer to HELLO"))??;
        if answer != "OK" {
            return Err(io::Error::other(answer));
        }
        crate::core::emit(format!("relay connected {}", self.address()));
        let (read_half, mut write_half) = stream.into_split();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        *self.control.lock().unwrap() = Some(tx.clone());
        let writer = tokio::spawn(async move {
            let mut ping = tokio::time::interval(PING_EVERY);
            loop {
                let line = tokio::select! {
                    line = rx.recv() => match line { Some(l) => l, None => break },
                    _ = ping.tick() => "PING\n".to_string(),
                };
                if write_half.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
        let mut lines = BufReader::new(read_half).lines();
        let result = loop {
            let line = match tokio::time::timeout(PING_EVERY * 3, lines.next_line()).await {
                Ok(Ok(Some(l))) => l,
                Ok(Ok(None)) => break Ok(()),
                Ok(Err(e)) => break Err(e),
                Err(_) => break Err(io::Error::other("relay stopped answering")),
            };
            let (word, arg) = line.split_once(' ').unwrap_or((line.as_str(), ""));
            match word {
                "PEER" if valid_word(arg) && arg != me => {
                    // One side connects, so the two do not race: the smaller id.
                    if me.as_str() < arg && !provider.has_device(arg) {
                        let token = uuid::Uuid::new_v4().simple().to_string();
                        let _ = tx.send(format!("CONNECT {arg} {token}\n"));
                        let (this, provider, peer) = (self.clone(), provider.clone(), arg.to_string());
                        tokio::spawn(async move {
                            match this.meet(&token).await {
                                Ok(s) => {
                                    let route = Route::Relay(this.clone());
                                    provider.outgoing_connection(s, relay_addr, Some(peer), route).await
                                }
                                Err(e) => log(format!("link to {peer}: {e}")),
                            }
                        });
                    }
                }
                "INCOMING" if valid_word(arg) => {
                    let (this, provider, token) = (self.clone(), provider.clone(), arg.to_string());
                    tokio::spawn(async move {
                        match this.meet(&token).await {
                            Ok(s) => {
                                let route = Route::Relay(this.clone());
                                provider.incoming_connection(s, relay_addr, route).await
                            }
                            Err(e) => log(format!("incoming link: {e}")),
                        }
                    });
                }
                "GONE" | "PONG" | "PEER" => {}
                "ERR" => log(format!("relay says: {arg}")),
                _ => log(format!("unexpected line from the relay: {line}")),
            }
        };
        writer.abort();
        result
    }
}

// ---------------------------------------------------------------------------------------------
// Server

type Waiting = oneshot::Sender<TcpStream>;

#[derive(Default)]
struct ServerState {
    /// group → device id → its control connection's outgoing lines.
    groups: HashMap<String, HashMap<String, (u64, mpsc::UnboundedSender<String>)>>,
    /// (group, token) → the connection that came first.
    waiting: HashMap<(String, String), Waiting>,
}

/// The relay: `kdeconnect-relay` runs it. `key`, when set, must end every first line.
pub struct RelayServer {
    key: Option<String>,
    state: Mutex<ServerState>,
    next_id: std::sync::atomic::AtomicU64,
}

impl RelayServer {
    pub fn new(key: Option<String>) -> Arc<Self> {
        Arc::new(RelayServer { key, state: Mutex::default(), next_id: Default::default() })
    }

    pub async fn serve(self: Arc<Self>, listener: TcpListener) -> io::Result<()> {
        loop {
            let (socket, addr) = listener.accept().await?;
            let _ = socket.set_nodelay(true);
            let this = self.clone();
            tokio::spawn(async move {
                if let Err(e) = this.handle(socket).await {
                    log(format!("{addr}: {e}"));
                }
            });
        }
    }

    fn key_ok(&self, given: Option<&str>) -> bool {
        match &self.key {
            None => true,
            Some(k) => given == Some(k.as_str()),
        }
    }

    async fn handle(self: Arc<Self>, mut socket: TcpStream) -> io::Result<()> {
        let first = tokio::time::timeout(Duration::from_secs(10), read_line(&mut socket))
            .await
            .map_err(|_| io::Error::other("no first line"))??;
        let rest = first
            .strip_prefix(MAGIC)
            .and_then(|r| r.strip_prefix(' '))
            .ok_or(io::Error::other("not a relay client"))?;
        let words: Vec<&str> = rest.split(' ').collect();
        match words.as_slice() {
            ["HELLO", id, group, key @ ..] if valid_word(id) && valid_word(group) => {
                if !self.key_ok(key.first().copied()) {
                    socket.write_all(b"ERR bad key\n").await?;
                    return Ok(());
                }
                self.control(socket, id.to_string(), group.to_string()).await
            }
            ["MEET", group, token, key @ ..] if valid_word(group) && valid_word(token) => {
                if !self.key_ok(key.first().copied()) {
                    socket.write_all(b"ERR bad key\n").await?;
                    return Ok(());
                }
                self.meet(socket, group.to_string(), token.to_string()).await
            }
            _ => {
                socket.write_all(b"ERR bad request\n").await?;
                Ok(())
            }
        }
    }

    async fn control(self: Arc<Self>, socket: TcpStream, id: String, group: String) -> io::Result<()> {
        let conn = self.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let full = {
            let mut state = self.state.lock().unwrap();
            let members = state.groups.entry(group.clone()).or_default();
            if members.len() >= MAX_GROUP_SIZE && !members.contains_key(&id) {
                true
            } else {
                let _ = tx.send("OK\n".into());
                for (other, (_, otx)) in members.iter() {
                    if *other != id {
                        let _ = otx.send(format!("PEER {id}\n"));
                        let _ = tx.send(format!("PEER {other}\n"));
                    }
                }
                // A new control connection of the same device replaces the old one.
                members.insert(id.clone(), (conn, tx.clone()));
                false
            }
        };
        if full {
            let mut socket = socket;
            socket.write_all(b"ERR group full\n").await?;
            return Ok(());
        }
        let (read_half, mut write_half) = socket.into_split();
        let writer = tokio::spawn(async move {
            while let Some(line) = rx.recv().await {
                if write_half.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
        let mut lines = BufReader::new(read_half).lines();
        while let Ok(Ok(Some(line))) = tokio::time::timeout(PING_EVERY * 3, lines.next_line()).await {
            if line.len() > MAX_LINE {
                break;
            }
            let words: Vec<&str> = line.split(' ').collect();
            match words.as_slice() {
                ["PING"] => {
                    let _ = tx.send("PONG\n".into());
                }
                ["PEERS"] => {
                    let state = self.state.lock().unwrap();
                    for other in state.groups.get(&group).into_iter().flat_map(|m| m.keys()) {
                        if *other != id {
                            let _ = tx.send(format!("PEER {other}\n"));
                        }
                    }
                }
                ["CONNECT", target, token] if valid_word(target) && valid_word(token) => {
                    let state = self.state.lock().unwrap();
                    match state.groups.get(&group).and_then(|m| m.get(*target)) {
                        Some((_, ttx)) => {
                            let _ = ttx.send(format!("INCOMING {token}\n"));
                        }
                        None => {
                            let _ = tx.send(format!("GONE {target}\n"));
                        }
                    }
                }
                _ => {
                    let _ = tx.send("ERR bad request\n".into());
                }
            }
        }
        writer.abort();
        let mut state = self.state.lock().unwrap();
        if let Some(members) = state.groups.get_mut(&group) {
            if members.get(&id).is_some_and(|(c, _)| *c == conn) {
                members.remove(&id);
                for (_, otx) in members.values() {
                    let _ = otx.send(format!("GONE {id}\n"));
                }
            }
            if members.is_empty() {
                state.groups.remove(&group);
            }
        }
        Ok(())
    }

    async fn meet(self: Arc<Self>, socket: TcpStream, group: String, token: String) -> io::Result<()> {
        let key = (group, token);
        // Look up and register under one lock: two connections arriving together must not
        // both register as the first (the second would replace the first's sender).
        let first = {
            let mut state = self.state.lock().unwrap();
            match state.waiting.remove(&key) {
                Some(first) => Ok(first),
                None => {
                    if state.waiting.len() >= MAX_PENDING {
                        state.waiting.retain(|_, w| !w.is_closed());
                    }
                    if state.waiting.len() >= MAX_PENDING {
                        return Err(io::Error::other("too many waiting connections"));
                    }
                    let (tx, rx) = oneshot::channel();
                    state.waiting.insert(key.clone(), tx);
                    Err(rx)
                }
            }
        };
        match first {
            Ok(first) => {
                // The first connection's task joins the two.
                if let Err(socket) = first.send(socket) {
                    let mut socket = socket;
                    let _ = socket.write_all(b"ERR the other side left\n").await;
                }
                Ok(())
            }
            Err(rx) => {
                let mut socket = socket;
                let second = {
                    // Reading would consume the joined bytes: peek to see the client leave.
                    let left = async {
                        let mut byte = [0u8; 1];
                        loop {
                            match socket.peek(&mut byte).await {
                                Ok(0) | Err(_) => return,
                                Ok(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                            }
                        }
                    };
                    tokio::select! {
                        r = tokio::time::timeout(MEET_TIMEOUT, rx) => r.ok().and_then(|r| r.ok()),
                        _ = left => None,
                    }
                };
                let Some(mut second) = second else {
                    self.state.lock().unwrap().waiting.remove(&key);
                    let _ = socket.write_all(b"ERR nobody came\n").await;
                    return Ok(());
                };
                socket.write_all(b"OK\n").await?;
                second.write_all(b"OK\n").await?;
                let _ = tokio::io::copy_bidirectional(&mut socket, &mut second).await;
                Ok(())
            }
        }
    }
}

/// Runs a relay on `addr` until the process ends.
pub async fn run_server(addr: SocketAddr, key: Option<String>) -> io::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    println!("relay listening on {}", listener.local_addr()?);
    RelayServer::new(key).serve(listener).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_port() {
        assert_eq!(split_host_port("example.org", 1780).unwrap(), ("example.org".into(), 1780));
        assert_eq!(split_host_port("example.org:99", 1780).unwrap(), ("example.org".into(), 99));
        assert_eq!(split_host_port("[::1]:5", 1780).unwrap(), ("::1".into(), 5));
        assert_eq!(split_host_port("[::1]", 1780).unwrap(), ("::1".into(), 1780));
        assert_eq!(split_host_port("::1", 1780).unwrap(), ("::1".into(), 1780));
        assert!(split_host_port("h:x", 1).is_err());
    }

    #[test]
    fn group_ids_differ_and_are_words() {
        let a = group_id("one phrase");
        assert_eq!(a.len(), 64);
        assert!(valid_word(&a));
        assert_ne!(a, group_id("another phrase"));
    }

    #[tokio::test]
    async fn meet_joins_two_streams() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(RelayServer::new(Some("k".into())).serve(listener));
        let client = RelayClient::new(&addr.to_string(), "phrase", Some("k".into())).unwrap();
        let (a, b) = tokio::join!(client.meet("tok"), client.meet("tok"));
        let (mut a, mut b) = (a.unwrap(), b.unwrap());
        a.write_all(b"hello").await.unwrap();
        let mut buf = [0u8; 5];
        b.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"hello");
        b.write_all(b"back!").await.unwrap();
        a.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"back!");

        let wrong = RelayClient::new(&addr.to_string(), "phrase", Some("x".into())).unwrap();
        assert!(wrong.meet("t2").await.is_err());
    }

    #[tokio::test]
    async fn control_lists_peers_and_forwards_connect() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(RelayServer::new(None).serve(listener));
        let group = group_id("g");
        let mut a = TcpStream::connect(addr).await.unwrap();
        a.write_all(format!("{MAGIC} HELLO aaa {group}\n").as_bytes()).await.unwrap();
        assert_eq!(read_line(&mut a).await.unwrap(), "OK");
        let mut b = TcpStream::connect(addr).await.unwrap();
        b.write_all(format!("{MAGIC} HELLO bbb {group}\n").as_bytes()).await.unwrap();
        assert_eq!(read_line(&mut b).await.unwrap(), "OK");
        assert_eq!(read_line(&mut b).await.unwrap(), "PEER aaa");
        assert_eq!(read_line(&mut a).await.unwrap(), "PEER bbb");
        // Another group sees neither.
        let mut c = TcpStream::connect(addr).await.unwrap();
        c.write_all(format!("{MAGIC} HELLO ccc {}\n", group_id("h")).as_bytes()).await.unwrap();
        assert_eq!(read_line(&mut c).await.unwrap(), "OK");
        a.write_all(b"CONNECT bbb t1\nCONNECT ccc t2\n").await.unwrap();
        assert_eq!(read_line(&mut b).await.unwrap(), "INCOMING t1");
        assert_eq!(read_line(&mut a).await.unwrap(), "GONE ccc");
        drop(b);
        assert_eq!(read_line(&mut a).await.unwrap(), "GONE bbb");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn meetings_that_arrive_together_still_meet() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(RelayServer::new(None).serve(listener));
        let client = RelayClient::new(&addr.to_string(), "phrase", None).unwrap();
        for i in 0..50 {
            let token = format!("t{i}");
            let (a, b) = tokio::join!(client.offer(&token), client.take(&token));
            let (mut a, mut b) = (a.unwrap(), b.unwrap());
            a.write_all(b"x\n").await.unwrap();
            assert_eq!(read_line(&mut b).await.unwrap(), "x");
        }
    }
}
