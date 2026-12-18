//! `kdeconnect-relay`: joins KDE Connect devices that cannot reach each other directly
//! (ADR-019). It only passes bytes along; the devices' TLS runs through it end to end.
//!
//! usage: kdeconnect-relay [--listen ADDR:PORT] [--key KEY]

use std::net::SocketAddr;

const USAGE: &str = "usage: kdeconnect-relay [--listen ADDR:PORT] [--key KEY]";

#[tokio::main]
async fn main() {
    let mut listen: SocketAddr = ([0, 0, 0, 0], kdeconnect_rs::relay::DEFAULT_PORT).into();
    let mut key = std::env::var("KDECONNECT_RELAY_KEY").ok();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || {
            it.next().unwrap_or_else(|| {
                eprintln!("{arg} needs a value\n{USAGE}");
                std::process::exit(2)
            })
        };
        match arg.as_str() {
            "--listen" => {
                listen = value().parse().unwrap_or_else(|e| {
                    eprintln!("--listen: {e}");
                    std::process::exit(2)
                })
            }
            "--key" => key = Some(value()),
            _ => {
                eprintln!("{USAGE}");
                std::process::exit(2)
            }
        }
    }
    if let Err(e) = kdeconnect_rs::relay::run_server(listen, key).await {
        eprintln!("kdeconnect-relay: {e}");
        std::process::exit(1);
    }
}
