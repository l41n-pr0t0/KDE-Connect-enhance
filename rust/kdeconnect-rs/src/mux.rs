//! Port of `ConnectionMultiplexer.kt`: KDE Connect's multiplexing protocol, version 1, which
//! splits one Bluetooth connection into channels (see the desktop's "Multiplexing protocol.md").
//!
//! Each message is a 19-byte header (type, big-endian length, channel UUID) and its data:
//! `PROTOCOL_VERSION` (first, with the lowest and highest version), `OPEN_CHANNEL`,
//! `CLOSE_CHANNEL`, `READ` (2 bytes: how many more bytes the sender may receive) and `WRITE`
//! (the bytes, never more than were asked for). The default channel exists from the start.
//!
//! Here each channel is a `DuplexStream` handed to the caller; a task per channel moves bytes
//! between it and the connection. Like the original, a channel asks for at most 4096 bytes at
//! a time and asks again as they are taken; writes wait for the peer's `READ`s.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream};
use tokio::sync::mpsc;
use uuid::Uuid;

pub const DEFAULT_CHANNEL: Uuid = Uuid::from_u128(0xa0d0aaf4_1072_4d81_aa35_902a954b1266);
pub const BUFFER_SIZE: usize = 4096;
const MESSAGE_PROTOCOL_VERSION: u8 = 0;
const MESSAGE_OPEN_CHANNEL: u8 = 1;
const MESSAGE_CLOSE_CHANNEL: u8 = 2;
const MESSAGE_READ: u8 = 3;
const MESSAGE_WRITE: u8 = 4;
/// How far a channel's caller may fall behind before the channel stops asking for more.
const CHANNEL_PIPE: usize = 64 * 1024;
/// Channels opened by the peer and not yet taken (a payload whose packet is still coming).
const MAX_UNCLAIMED: usize = 64;

fn header(kind: u8, len: u16, id: Uuid) -> Vec<u8> {
    let mut m = Vec::with_capacity(19 + len as usize);
    m.push(kind);
    m.extend_from_slice(&len.to_be_bytes());
    m.extend_from_slice(id.as_bytes());
    m
}

enum ChanEvent {
    Data(Vec<u8>),
    Credit(u16),
    Closed,
}

struct Shared {
    out: mpsc::UnboundedSender<Vec<u8>>,
    channels: Mutex<HashMap<Uuid, mpsc::UnboundedSender<ChanEvent>>>,
    unclaimed: Mutex<HashMap<Uuid, DuplexStream>>,
    open: Mutex<bool>,
}

/// One multiplexed connection.
#[derive(Clone)]
pub struct Multiplexer {
    shared: Arc<Shared>,
}

impl Multiplexer {
    /// Starts the protocol on a connected stream: sends the version message, starts the
    /// reader and writer, and returns the default channel with the multiplexer.
    pub fn new<S>(stream: S) -> (Multiplexer, DuplexStream)
    where
        S: AsyncRead + AsyncWrite + Send + 'static,
    {
        let (mut reader, mut writer) = tokio::io::split(stream);
        let (out, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let shared = Arc::new(Shared {
            out,
            channels: Mutex::new(HashMap::new()),
            unclaimed: Mutex::new(HashMap::new()),
            open: Mutex::new(true),
        });
        // `sendProtocolVersion`: versions 1 to 1.
        let mut version = header(MESSAGE_PROTOCOL_VERSION, 4, Uuid::nil());
        version.extend_from_slice(&[0, 1, 0, 1]);
        let _ = shared.out.send(version);
        tokio::spawn(async move {
            while let Some(m) = out_rx.recv().await {
                // An empty message is `close`.
                if m.is_empty() || writer.write_all(&m).await.is_err() {
                    break;
                }
                // Several messages are often queued together: flush once they are written.
                if out_rx.is_empty() && writer.flush().await.is_err() {
                    break;
                }
            }
            let _ = writer.shutdown().await;
        });
        let mux = Multiplexer { shared };
        let default = mux.add_channel(DEFAULT_CHANNEL);
        let reader_mux = mux.clone();
        tokio::spawn(async move {
            if let Err(e) = reader_mux.read_loop(&mut reader).await {
                eprintln!("[mux] connection ended: {e}");
            }
            reader_mux.close();
        });
        (mux, default)
    }

    pub fn is_open(&self) -> bool {
        *self.shared.open.lock().unwrap()
    }

    /// Closes the connection and every channel (`close`).
    pub fn close(&self) {
        *self.shared.open.lock().unwrap() = false;
        for (_, tx) in self.shared.channels.lock().unwrap().drain() {
            let _ = tx.send(ChanEvent::Closed);
        }
        // Tells the writer to shut the stream down.
        let _ = self.shared.out.send(Vec::new());
    }

    /// `newChannel`: opens a channel with a random id.
    pub fn new_channel(&self) -> io::Result<(Uuid, DuplexStream)> {
        if !self.is_open() {
            return Err(io::Error::new(io::ErrorKind::NotConnected, "connection closed"));
        }
        let id = Uuid::new_v4();
        self.send(header(MESSAGE_OPEN_CHANNEL, 0, id));
        Ok((id, self.add_channel(id)))
    }

    /// The channel the peer opened with this id (`getChannelInputStream` for a payload).
    pub fn take_channel(&self, id: Uuid) -> Option<DuplexStream> {
        self.shared.unclaimed.lock().unwrap().remove(&id)
    }

    fn send(&self, m: Vec<u8>) {
        if self.shared.out.send(m).is_err() {
            *self.shared.open.lock().unwrap() = false;
        }
    }

    /// A channel's task: bytes from the peer go into the pipe, bytes from the caller go out as
    /// `WRITE`s within the credit the peer gave.
    fn add_channel(&self, id: Uuid) -> DuplexStream {
        let (user, mut inner) = tokio::io::duplex(CHANNEL_PIPE);
        let (tx, mut rx) = mpsc::unbounded_channel();
        self.shared.channels.lock().unwrap().insert(id, tx);
        let mux = self.clone();
        tokio::spawn(async move {
            let read_request = |n: u16| {
                let mut m = header(MESSAGE_READ, 2, id);
                m.extend_from_slice(&n.to_be_bytes());
                m
            };
            mux.send(read_request(BUFFER_SIZE as u16));
            let mut credit: usize = 0;
            let mut buf = vec![0u8; BUFFER_SIZE];
            let mut local_done = false;
            let mut remote_closed = false;
            loop {
                tokio::select! {
                    ev = rx.recv() => match ev {
                        Some(ChanEvent::Data(d)) => {
                            if inner.write_all(&d).await.is_err() {
                                // The caller dropped the channel: discard, keep the peer going.
                            }
                            mux.send(read_request(d.len() as u16));
                        }
                        Some(ChanEvent::Credit(n)) => credit += n as usize,
                        Some(ChanEvent::Closed) | None => {
                            remote_closed = true;
                            break;
                        }
                    },
                    n = inner.read(&mut buf[..credit.min(BUFFER_SIZE)]), if credit > 0 && !local_done => match n {
                        Ok(0) | Err(_) => {
                            local_done = true;
                            break;
                        }
                        Ok(n) => {
                            let mut m = header(MESSAGE_WRITE, n as u16, id);
                            m.extend_from_slice(&buf[..n]);
                            mux.send(m);
                            credit -= n;
                        }
                    },
                }
            }
            let _ = inner.shutdown().await;
            let removed = mux.shared.channels.lock().unwrap().remove(&id).is_some();
            if local_done && removed && !remote_closed && mux.is_open() {
                // `closeChannel`.
                mux.send(header(MESSAGE_CLOSE_CHANNEL, 0, id));
            }
            if remote_closed {
                // Bytes already in the pipe stay readable by whoever takes the channel.
                drop(inner);
            }
        });
        user
    }

    fn deliver(&self, id: Uuid, ev: ChanEvent) {
        if let Some(tx) = self.shared.channels.lock().unwrap().get(&id) {
            let _ = tx.send(ev);
        }
    }

    /// `ListenRunnable.readMessage`, until the connection fails.
    async fn read_loop<R: AsyncRead + Unpin>(&self, reader: &mut R) -> io::Result<()> {
        let mut received_protocol_version = false;
        let mut head = [0u8; 19];
        loop {
            reader.read_exact(&mut head).await?;
            let kind = head[0];
            let length = u16::from_be_bytes([head[1], head[2]]) as usize;
            let id = Uuid::from_bytes(head[3..19].try_into().unwrap());
            if !received_protocol_version && kind != MESSAGE_PROTOCOL_VERSION {
                return Err(io::Error::other("Did not receive protocol version message!"));
            }
            match kind {
                MESSAGE_OPEN_CHANNEL => {
                    if !self.shared.channels.lock().unwrap().contains_key(&id) {
                        let pipe = self.add_channel(id);
                        let mut unclaimed = self.shared.unclaimed.lock().unwrap();
                        if unclaimed.len() >= MAX_UNCLAIMED {
                            unclaimed.clear();
                        }
                        unclaimed.insert(id, pipe);
                    }
                }
                MESSAGE_CLOSE_CHANNEL => {
                    if let Some(tx) = self.shared.channels.lock().unwrap().remove(&id) {
                        let _ = tx.send(ChanEvent::Closed);
                    }
                }
                MESSAGE_READ => {
                    if length != 2 {
                        return Err(io::Error::other("Message length is invalid for 'MESSAGE_READ'!"));
                    }
                    let mut amount = [0u8; 2];
                    reader.read_exact(&mut amount).await?;
                    self.deliver(id, ChanEvent::Credit(u16::from_be_bytes(amount)));
                }
                MESSAGE_WRITE => {
                    if length > BUFFER_SIZE {
                        return Err(io::Error::other("Message length is bigger than read size!"));
                    }
                    let mut data = vec![0u8; length];
                    reader.read_exact(&mut data).await?;
                    self.deliver(id, ChanEvent::Data(data));
                }
                MESSAGE_PROTOCOL_VERSION => {
                    if length < 4 {
                        return Err(io::Error::other(
                            "Message length is invalid for 'MESSAGE_PROTOCOL_VERSION'!",
                        ));
                    }
                    let mut data = vec![0u8; length];
                    reader.read_exact(&mut data).await?;
                    let min = u16::from_be_bytes([data[0], data[1]]);
                    let max = u16::from_be_bytes([data[2], data[3]]);
                    if min > 1 || max < 1 {
                        return Err(io::Error::other(format!("Unsupported protocol version {min} - {max}!")));
                    }
                    received_protocol_version = true;
                }
                other => return Err(io::Error::other(format!("Invalid message type {other}"))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_channel_uuid() {
        assert_eq!(DEFAULT_CHANNEL.to_string(), "a0d0aaf4-1072-4d81-aa35-902a954b1266");
    }

    /// The bytes the original sends first: the version message, then (here) the default
    /// channel's first read request.
    #[tokio::test]
    async fn first_bytes_match_the_original() {
        let (a, mut b) = tokio::io::duplex(1 << 16);
        let (_mux, _default) = Multiplexer::new(a);
        let mut first = [0u8; 23];
        b.read_exact(&mut first).await.unwrap();
        let mut expected = vec![0u8, 0, 4];
        expected.extend_from_slice(&[0; 16]);
        expected.extend_from_slice(&[0, 1, 0, 1]);
        assert_eq!(first.to_vec(), expected);
        let mut read = [0u8; 21];
        b.read_exact(&mut read).await.unwrap();
        assert_eq!(read[0], MESSAGE_READ);
        assert_eq!(&read[1..3], &[0, 2]);
        assert_eq!(&read[3..19], DEFAULT_CHANNEL.as_bytes());
        assert_eq!(&read[19..21], &(BUFFER_SIZE as u16).to_be_bytes());
    }

    #[tokio::test]
    async fn refuses_a_message_before_the_version() {
        let (a, mut b) = tokio::io::duplex(1 << 16);
        let (mux, _default) = Multiplexer::new(a);
        b.write_all(&header(MESSAGE_OPEN_CHANNEL, 0, Uuid::new_v4())).await.unwrap();
        let mut sink = Vec::new();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), b.read_to_end(&mut sink)).await;
        assert!(!mux.is_open());
    }

    #[tokio::test]
    async fn channels_carry_lines_and_large_payloads_both_ways() {
        let (a, b) = tokio::io::duplex(8192);
        let (mux_a, mut def_a) = Multiplexer::new(a);
        let (mux_b, mut def_b) = Multiplexer::new(b);
        def_a.write_all(b"{\"id\":1}\n").await.unwrap();
        let mut line = [0u8; 9];
        def_b.read_exact(&mut line).await.unwrap();
        assert_eq!(&line, b"{\"id\":1}\n");

        // A payload larger than many buffers, on a channel opened by one side.
        let payload: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (id, mut send) = mux_a.new_channel().unwrap();
        let p = payload.clone();
        let writer = tokio::spawn(async move {
            send.write_all(&p).await.unwrap();
            send.shutdown().await.unwrap();
        });
        // The packet naming the channel comes on the default channel, after the open.
        def_a.write_all(format!("{id}\n").as_bytes()).await.unwrap();
        let mut name = vec![0u8; 37];
        def_b.read_exact(&mut name).await.unwrap();
        let id_b: Uuid = std::str::from_utf8(&name[..36]).unwrap().parse().unwrap();
        let mut recv = mux_b.take_channel(id_b).expect("the channel was opened");
        let mut got = Vec::new();
        recv.read_to_end(&mut got).await.unwrap();
        writer.await.unwrap();
        assert_eq!(got.len(), payload.len());
        assert!(got == payload);

        // The other way, and a tiny channel closed at once.
        let (id2, mut quick) = mux_b.new_channel().unwrap();
        quick.write_all(b"x").await.unwrap();
        drop(quick);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let mut q = mux_a.take_channel(id2).expect("seen although closed quickly");
        let mut got = Vec::new();
        q.read_to_end(&mut got).await.unwrap();
        assert_eq!(got, b"x");
        mux_a.close();
    }
}
