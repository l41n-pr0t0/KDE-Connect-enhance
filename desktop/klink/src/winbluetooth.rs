//! Bluetooth links on Windows, through WinRT: offers the RFCOMM service, looks for paired devices
//! that offer it, and hands each connection to [crate::bluetooth::Links], as BlueZ does on Linux.

use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Notify, mpsc};
use windows::Devices::Bluetooth::Rfcomm::{RfcommServiceId, RfcommServiceProvider};
use windows::Devices::Bluetooth::{BluetoothAdapter, BluetoothCacheMode, BluetoothDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::TypedEventHandler;
use windows::Networking::Sockets::{
    SocketProtectionLevel, StreamSocket, StreamSocketListener, StreamSocketListenerConnectionReceivedEventArgs,
};
use windows::Storage::Streams::{DataReader, DataWriter, InputStreamOptions};
use windows::core::{GUID, Ref, Result};

use crate::bluetooth::{LOOK_EVERY, Links, SERVICE_UUID, log, may_run_kde_connect};
use crate::config::Config;
use crate::lan::LinkEvent;

/// How much is read from or written to the socket at once.
const PIECE: usize = 16 * 1024;

/// A Bluetooth address, written `00:11:22:33:44:55`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Address(u64);

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let b = self.0.to_be_bytes();
        write!(f, "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}", b[2], b[3], b[4], b[5], b[6], b[7])
    }
}

impl FromStr for Address {
    type Err = String;
    /// Also WinRT's host names, `(00:11:22:33:44:55)`.
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        let hex: String = s.chars().filter(|c| !matches!(c, ':' | '(' | ')')).collect();
        if hex.len() != 12 {
            return Err(format!("bad Bluetooth address {s}"));
        }
        u64::from_str_radix(&hex, 16).map(Address).map_err(|e| format!("bad Bluetooth address {s}: {e}"))
    }
}

pub struct BluetoothLinkProvider {
    links: Arc<Links>,
    /// Addresses with a connection being set up or up.
    busy: Mutex<HashSet<Address>>,
    look_now: Notify,
    runtime: tokio::runtime::Handle,
    /// Kept while the service is offered.
    service: Mutex<Option<(RfcommServiceProvider, StreamSocketListener)>>,
}

fn service_id() -> Result<RfcommServiceId> {
    RfcommServiceId::FromUuid(GUID::from_u128(SERVICE_UUID.as_u128()))
}

impl BluetoothLinkProvider {
    /// Offers the service and starts looking. None when there is no Bluetooth, which is logged.
    pub async fn start(config: Arc<Config>, events: mpsc::UnboundedSender<LinkEvent>) -> Option<Arc<Self>> {
        let this = Arc::new(BluetoothLinkProvider {
            links: Links::new(config, events),
            busy: Mutex::new(HashSet::new()),
            look_now: Notify::new(),
            runtime: tokio::runtime::Handle::current(),
            service: Mutex::new(None),
        });
        let provider = this.clone();
        let offered = tokio::task::spawn_blocking(move || provider.offer().map_err(|e| e.to_string())).await;
        match offered.unwrap_or_else(|e| Err(e.to_string())) {
            Ok(address) => crate::core::emit(format!("bluetooth ready {address}")),
            Err(e) => {
                log(format!("off: {e}"));
                return None;
            }
        }
        tokio::spawn(this.clone().look_loop());
        Some(this)
    }

    /// Looks for devices now.
    pub fn refresh(&self) {
        self.look_now.notify_one();
    }

    fn offer(self: &Arc<Self>) -> Result<Address> {
        let address = Address(BluetoothAdapter::GetDefaultAsync()?.join()?.BluetoothAddress()?);
        let provider = RfcommServiceProvider::CreateAsync(&service_id()?)?.join()?;
        let listener = StreamSocketListener::new()?;
        let this = Arc::downgrade(self);
        listener.ConnectionReceived(&TypedEventHandler::new(
            move |_, args: Ref<StreamSocketListenerConnectionReceivedEventArgs>| {
                if let (Some(this), Some(args)) = (this.upgrade(), args.as_ref()) {
                    let socket = args.Socket()?;
                    let host = socket.Information()?.RemoteAddress()?.RawName()?.to_string();
                    match host.parse() {
                        Ok(address) => this.accept(socket, address),
                        Err(e) => log(e),
                    }
                }
                Ok(())
            },
        ))?;
        listener
            .BindServiceNameWithProtectionLevelAsync(
                &provider.ServiceId()?.AsString()?,
                SocketProtectionLevel::BluetoothEncryptionWithAuthentication,
            )?
            .join()?;
        provider.StartAdvertising(&listener)?;
        *self.service.lock().unwrap() = Some((provider, listener));
        Ok(address)
    }

    /// The peer connected to us.
    fn accept(self: &Arc<Self>, socket: StreamSocket, address: Address) {
        if !self.busy.lock().unwrap().insert(address) {
            log(format!("duplicate connection from {address}"));
            let _ = socket.Close();
            return;
        }
        self.run(socket, address);
    }

    /// Runs the link on a connected socket, whoever connected.
    fn run(self: &Arc<Self>, socket: StreamSocket, address: Address) {
        let this = self.clone();
        self.runtime.spawn(async move {
            match bridge(&socket) {
                Ok(stream) => this.links.clone().connected(stream, address).await,
                Err(e) => log(format!("{address}: {e}")),
            }
            let _ = socket.Close();
            this.busy.lock().unwrap().remove(&address);
        });
    }

    async fn look_loop(self: Arc<Self>) {
        loop {
            let this = self.clone();
            let looked = tokio::task::spawn_blocking(move || this.look().map_err(|e| e.to_string())).await;
            if let Err(e) = looked.unwrap_or_else(|e| Err(e.to_string())) {
                log(format!("looking for devices: {e}"));
            }
            let _ = tokio::time::timeout(LOOK_EVERY, self.look_now.notified()).await;
        }
    }

    /// Tries the Bluetooth-paired devices that offer the service.
    fn look(self: &Arc<Self>) -> Result<()> {
        let paired = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
        for info in DeviceInformation::FindAllAsyncAqsFilter(&paired)?.join()? {
            // One device that is off or odd must not hide the others.
            if let Err(e) = self.try_device(&info) {
                log(format!("{}: {e}", info.Name().unwrap_or_default()));
            }
        }
        Ok(())
    }

    fn try_device(self: &Arc<Self>, info: &DeviceInformation) -> Result<()> {
        let device = BluetoothDevice::FromIdAsync(&info.Id()?)?.join()?;
        let address = Address(device.BluetoothAddress()?);
        let class = device.ClassOfDevice().and_then(|c| c.RawValue()).ok();
        if !may_run_kde_connect(class) || self.busy.lock().unwrap().contains(&address) {
            return Ok(());
        }
        // Asks the device itself: the service is only there while Knit runs on it.
        let found = device
            .GetRfcommServicesForIdWithCacheModeAsync(&service_id()?, BluetoothCacheMode::Uncached)?
            .join()?
            .Services()?;
        if found.Size()? == 0 {
            return Ok(());
        }
        let service = found.GetAt(0)?;
        // The phone may have connected to us while we asked.
        if !self.busy.lock().unwrap().insert(address) {
            return Ok(());
        }
        let connect = || -> Result<StreamSocket> {
            let socket = StreamSocket::new()?;
            socket
                .ConnectWithProtectionLevelAsync(
                    &service.ConnectionHostName()?,
                    &service.ConnectionServiceName()?,
                    SocketProtectionLevel::BluetoothEncryptionWithAuthentication,
                )?
                .join()?;
            Ok(socket)
        };
        match connect() {
            Ok(socket) => {
                self.run(socket, address);
                Ok(())
            }
            Err(e) => {
                self.busy.lock().unwrap().remove(&address);
                Err(e)
            }
        }
    }
}

/// The socket as a tokio stream. WinRT's calls block, so each direction has a thread; both end
/// when either side closes.
fn bridge(socket: &StreamSocket) -> Result<tokio::io::DuplexStream> {
    let reader = DataReader::CreateDataReader(&socket.InputStream()?)?;
    reader.SetInputStreamOptions(InputStreamOptions::Partial)?;
    let writer = DataWriter::CreateDataWriter(&socket.OutputStream()?)?;
    let (ours, theirs) = tokio::io::duplex(PIECE);
    let (mut from_link, mut to_link) = tokio::io::split(theirs);
    let runtime = tokio::runtime::Handle::current();
    let rt = runtime.clone();
    std::thread::spawn(move || {
        let read = || -> Result<Vec<u8>> {
            let n = reader.LoadAsync(PIECE as u32)?.join()?;
            let mut buf = vec![0; n as usize];
            reader.ReadBytes(&mut buf)?;
            Ok(buf)
        };
        while let Ok(buf) = read() {
            if buf.is_empty() || rt.block_on(to_link.write_all(&buf)).is_err() {
                break;
            }
        }
        let _ = rt.block_on(to_link.shutdown());
    });
    let socket = socket.clone();
    std::thread::spawn(move || {
        let mut buf = vec![0; PIECE];
        while let Ok(n @ 1..) = runtime.block_on(from_link.read(&mut buf)) {
            let sent = writer.WriteBytes(&buf[..n]).and_then(|()| writer.StoreAsync()?.join());
            if sent.is_err() {
                break;
            }
        }
        // Wakes the reading thread, which waits in the socket.
        let _ = socket.Close();
    });
    Ok(ours)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let a: Address = "(00:11:22:33:44:5a)".parse().unwrap();
        assert_eq!(a, Address(0x0011_2233_445a));
        assert_eq!(a.to_string(), "00:11:22:33:44:5A");
        assert!("nonsense".parse::<Address>().is_err());
    }
}
