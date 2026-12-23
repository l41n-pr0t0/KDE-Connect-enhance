//! Finding devices without a working broadcast (ADR-019).
//!
//! - mDNS, as `MdnsDiscovery.kt` and the desktop's `MdnshDiscovery` do it: this device is
//!   announced as `<deviceId>._kdeconnect._udp.local.` with its TCP port and the TXT records
//!   `id`, `name`, `type` and `protocol`; a device found that way is connected to as the
//!   desktop's `deviceDiscovered` does (protocol 8), or sent an identity packet (older).
//! - Paired devices are looked for where they were last reached (`addresses.json`), and at
//!   the `--peer` addresses, every minute while they are not connected.
//! - A change of this machine's addresses (a new Wi-Fi, a hotspot coming up, a VPN) is
//!   treated like the original's `onNetworkChange`: a new broadcast and a new search.

use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use klink_protocol::identity::PROTOCOL_VERSION;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use tokio::net::TcpStream;

use crate::lan::{self, LanLinkProvider, Route};

pub const SERVICE_TYPE: &str = "_kdeconnect._udp.local.";
const NETWORK_CHECK_EVERY: Duration = Duration::from_secs(5);
const RECONNECT_EVERY: Duration = Duration::from_secs(20);

fn log(msg: impl AsRef<str>) {
    eprintln!("[discovery] {}", msg.as_ref());
}

/// A `--peer` or `connect` target: a host name or address, and a port when given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub host: String,
    pub port: Option<u16>,
}

impl std::str::FromStr for Peer {
    type Err = String;
    fn from_str(s: &str) -> Result<Peer, String> {
        if s.is_empty() {
            return Err("empty address".into());
        }
        let has_port = s.starts_with('[') && s.contains("]:") || s.matches(':').count() == 1;
        let (host, port) = crate::relay::split_host_port(s, 0)?;
        Ok(Peer { host, port: has_port.then_some(port) })
    }
}

/// Announces this device over mDNS and connects to the devices it finds.
pub struct Mdns {
    daemon: ServiceDaemon,
}

impl Mdns {
    pub fn start(provider: Arc<LanLinkProvider>) -> Result<Mdns, String> {
        let config = provider.config().clone();
        let port = provider.tcp_port().ok_or("the TCP listener is not up")?;
        let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
        let me = provider.my_identity();
        let device_type = me.device_type.name();
        let protocol = PROTOCOL_VERSION.to_string();
        let properties = [
            ("id", config.device_id.as_str()),
            ("name", config.device_name.as_str()),
            ("type", device_type),
            ("protocol", protocol.as_str()),
        ];
        let host = format!("{}.local.", config.device_id);
        let info = ServiceInfo::new(SERVICE_TYPE, &config.device_id, &host, "", port, &properties[..])
            .map_err(|e| e.to_string())?
            .enable_addr_auto();
        daemon.register(info).map_err(|e| e.to_string())?;
        let events = daemon.browse(SERVICE_TYPE).map_err(|e| e.to_string())?;
        tokio::spawn(async move {
            while let Ok(event) = events.recv_async().await {
                if let ServiceEvent::ServiceResolved(service) = event {
                    let id = mdns_sd::instance_name_unescaped(&service.fullname);
                    let id = id.strip_suffix(&format!(".{SERVICE_TYPE}")).unwrap_or(&id).to_string();
                    if id == config.device_id || provider.has_device(&id) {
                        continue;
                    }
                    let protocol: i32 =
                        service.get_property_val_str("protocol").and_then(|p| p.parse().ok()).unwrap_or(0);
                    let mut addrs: Vec<IpAddr> =
                        service.get_addresses_v4().into_iter().map(IpAddr::V4).collect();
                    addrs.sort_by_key(|a| !lan::is_private_address(*a));
                    let Some(ip) = addrs.first().copied() else { continue };
                    discovered(&provider, SocketAddr::new(ip, service.port), id, protocol).await;
                }
            }
        });
        Ok(Mdns { daemon })
    }

    pub fn stop(&self) {
        let _ = self.daemon.shutdown();
    }
}

/// The desktop's `deviceDiscovered`: protocol 8 devices are connected to directly, older ones
/// get an identity packet and connect back.
async fn discovered(provider: &Arc<LanLinkProvider>, addr: SocketAddr, id: String, protocol: i32) {
    if !(lan::MIN_PORT..=lan::MAX_PORT).contains(&addr.port()) {
        return;
    }
    if protocol < 8 {
        provider.send_udp_identity_to(&[addr.ip()]).await;
        return;
    }
    log(format!("mDNS found {id} at {addr}"));
    match tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(addr)).await {
        Ok(Ok(socket)) => provider.clone().outgoing_connection(socket, addr, Some(id), Route::Direct(addr.ip())).await,
        Ok(Err(e)) => log(format!("could not reach {id} at {addr}: {e}")),
        Err(_) => log(format!("{id} at {addr} did not answer")),
    }
}

fn address_set() -> BTreeSet<std::net::Ipv4Addr> {
    lan::local_ipv4_interfaces().into_iter().map(|i| i.ip).collect()
}

/// Looks for paired devices that are not connected: at their last known address and at
/// every `--peer`. A device seen at an address with no known port is sent an identity
/// packet, so it connects back.
pub async fn reconnect(provider: &Arc<LanLinkProvider>, peers: &[Peer]) {
    let config = provider.config().clone();
    let known = config.known_addresses();
    for trusted in config.trusted_devices() {
        if provider.has_device(&trusted.device_id) {
            continue;
        }
        let Some(addr) = known.get(&trusted.device_id) else { continue };
        provider.send_udp_identity_to(&[addr.ip]).await;
        if let Some(port) = addr.port {
            let (provider, id, ip) = (provider.clone(), trusted.device_id.clone(), addr.ip);
            tokio::spawn(async move {
                if let Err(e) = provider.connect_to(&ip.to_string(), Some(port), Some(id.clone()), false).await {
                    log(format!("could not reach {id} at {ip}:{port}: {e}"));
                }
            });
        }
    }
    for peer in peers {
        let (provider, peer) = (provider.clone(), peer.clone());
        tokio::spawn(async move {
            if let Err(e) = provider.connect_to(&peer.host, peer.port, None, false).await
                && peer.port.is_some()
            {
                log(format!("peer {}: {e}", peer.host));
            }
        });
    }
}

/// Runs for the life of the client: watches for network changes and looks for paired
/// devices. `on_change` runs after each change (the relay and Bluetooth look again).
pub async fn maintain(
    provider: Arc<LanLinkProvider>,
    peers: Vec<Peer>,
    on_change: impl Fn() + Send + 'static,
) {
    let mut last = address_set();
    let mut tick = tokio::time::interval(NETWORK_CHECK_EVERY);
    let mut since_reconnect = Duration::ZERO;
    // The first look happens right away.
    reconnect(&provider, &peers).await;
    loop {
        tick.tick().await;
        since_reconnect += NETWORK_CHECK_EVERY;
        let now = address_set();
        if now != last {
            let shown: Vec<String> = now.iter().map(|a| a.to_string()).collect();
            crate::core::emit(format!(
                "network changed {}",
                if shown.is_empty() { "-".into() } else { shown.join(",") }
            ));
            last = now;
            // `onNetworkChange`: give the new network a moment, then announce and look.
            tokio::time::sleep(Duration::from_millis(500)).await;
            provider.broadcast_udp_identity_packet().await;
            reconnect(&provider, &peers).await;
            on_change();
            since_reconnect = Duration::ZERO;
        } else if since_reconnect >= RECONNECT_EVERY {
            reconnect(&provider, &peers).await;
            since_reconnect = Duration::ZERO;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peers() {
        assert_eq!("pc.example.org".parse::<Peer>(), Ok(Peer { host: "pc.example.org".into(), port: None }));
        assert_eq!("10.0.0.2:1717".parse::<Peer>(), Ok(Peer { host: "10.0.0.2".into(), port: Some(1717) }));
        assert_eq!("[fd00::2]:1716".parse::<Peer>(), Ok(Peer { host: "fd00::2".into(), port: Some(1716) }));
        assert_eq!("fd00::2".parse::<Peer>(), Ok(Peer { host: "fd00::2".into(), port: None }));
        assert!("".parse::<Peer>().is_err());
    }
}
