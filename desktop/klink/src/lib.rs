//! A KDE Connect client in Rust: the networking and device parts of kdeconnect-android,
//! built on the packet code in `protocol/klink-protocol`.

#![forbid(unsafe_code)]

#[cfg(all(feature = "bluetooth", any(target_os = "linux", windows)))]
pub mod bluetooth;
pub mod browse;
pub mod clips;
pub mod config;
pub mod control;
pub mod core;
pub mod deskphone;
pub mod discovery;
pub mod failure;
pub mod files;
pub mod features;
pub mod display;
pub mod downloads;
pub mod gamepad;
pub mod input;
#[cfg(unix)]
pub mod klinkphone;
pub mod lan;
pub mod media;
pub mod messages;
pub mod mirror;
pub mod monitor;
pub mod more;
pub mod mprisbus;
pub mod mux;
pub mod overlay;
pub mod pairing;
pub mod phone;
pub mod photos;
pub mod plugins;
pub mod present;
pub mod qr;
pub mod queue;
pub mod relay;
pub mod remote;
pub mod serve;
pub mod session;
pub mod sftp;
pub mod share;
pub mod sound;
pub mod sync;
pub mod tls;
pub mod unlock;
pub mod videourls;
#[cfg(all(feature = "bluetooth", windows))]
mod winbluetooth;
#[cfg(windows)]
pub mod winmedia;
#[cfg(windows)]
pub mod winsound;
#[cfg(windows)]
pub mod wintoast;
