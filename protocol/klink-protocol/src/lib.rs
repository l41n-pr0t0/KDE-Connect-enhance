//! KLINK's packets: the KDE Connect wire format (one JSON object per line) and the helpers the
//! plugins share. Our own code; the recorded cases in `tests/` check it against the behaviour
//! KDE Connect Android has on the wire.

#![forbid(unsafe_code)]

pub mod identity;
pub mod packet;
pub mod phone;
pub mod sftp;
pub mod share;

pub use packet::{Map, NetworkPacket, Payload, Value};
