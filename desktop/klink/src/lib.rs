//! A KDE Connect client in Rust: the networking and device parts of kdeconnect-android,
//! built on the protocol core ported with rust-anything (`api-rs`, `identityapi-rs`).

#![forbid(unsafe_code)]

#[cfg(feature = "bluetooth")]
pub mod bluetooth;
pub mod browse;
pub mod config;
pub mod control;
pub mod core;
pub mod deskphone;
pub mod discovery;
pub mod display;
pub mod gamepad;
pub mod input;
pub mod klinkphone;
pub mod lan;
pub mod media;
pub mod messages;
pub mod mirror;
pub mod more;
pub mod mprisbus;
pub mod mux;
pub mod overlay;
pub mod pairing;
pub mod phone;
pub mod plugins;
pub mod present;
pub mod queue;
pub mod relay;
pub mod remote;
pub mod serve;
pub mod session;
pub mod sftp;
pub mod share;
pub mod sound;
pub mod tls;
pub mod videourls;
