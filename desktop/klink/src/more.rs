//! The plugins added after wave 3, behind one small interface so the core only routes:
//! each plugin parses its own commands, answers its packet types, and says what to send when
//! a device's plugins load.

use klink_protocol::NetworkPacket;

/// Where a command's packets go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Every paired, reachable device (what Android does for phone-wide events).
    AllPaired,
    /// One device, by id or unique id prefix.
    Device(String),
    /// Nothing to send over the network: the command acts on this computer.
    Local,
}

/// A paired device as plugins see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    /// Where its link comes from, while it is reachable.
    pub address: Option<std::net::IpAddr>,
}

/// What a plugin put on this computer's clipboard, or found copied there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clip {
    /// Sent to every paired device, as a copy made here (with optional HTML representation).
    Text(String, Option<String>),
    /// An image: the last text is no longer what the clipboard holds.
    Image,
}

/// What a plugin wants done: packets to send and event lines to print.
#[derive(Debug, Default)]
pub struct Out {
    /// To the device the packet came from, or the command's target.
    pub send: Vec<NetworkPacket>,
    /// To every paired, reachable device.
    pub broadcast: Vec<NetworkPacket>,
    /// To the named devices.
    pub to: Vec<(String, NetworkPacket)>,
    /// Packets with a file as payload, to the same device as `send`; without one, to every paired
    /// device that takes the packet.
    pub files: Vec<(NetworkPacket, std::path::PathBuf)>,
    pub events: Vec<String>,
    pub clip: Option<Clip>,
    /// For what a plugin does on its own (`local`): the device `send` and `files` go to.
    pub device: Option<String>,
}

impl Out {
    pub fn event(line: String) -> Out {
        Out { events: vec![line], ..Out::default() }
    }
    pub fn send(np: NetworkPacket) -> Out {
        Out { send: vec![np], ..Out::default() }
    }
}

/// A message from a plugin's own background task (a D-Bus watcher, say), handed back to the
/// plugin on the core's task through [Plugin::local].
pub type LocalMsg = Box<dyn std::any::Any + Send>;

/// Where a plugin's background tasks send their messages.
#[derive(Clone)]
pub struct Local {
    pub(crate) index: usize,
    pub(crate) tx: tokio::sync::mpsc::UnboundedSender<(usize, LocalMsg)>,
}

impl Local {
    pub fn send(&self, msg: impl std::any::Any + Send) -> bool {
        self.tx.send((self.index, Box::new(msg))).is_ok()
    }
}

pub trait Plugin: Send {
    /// `Plugin.supportedPacketTypes`.
    fn incoming(&self) -> &'static [&'static str];
    /// `Plugin.outgoingPacketTypes`.
    fn outgoing(&self) -> &'static [&'static str];
    /// `onCreate` for a paired device: packets to send it.
    fn loaded(&mut self, _device: &str) -> Vec<NetworkPacket> {
        Vec::new()
    }
    /// `onDestroy`.
    fn unloaded(&mut self, _device: &str) {}
    /// The paired devices, at start and whenever one is paired, unpaired, reached or lost.
    fn devices(&mut self, _paired: &[PairedDevice]) {}
    /// `onPacketReceived` for a packet of one of [incoming]'s types: replies go to [device].
    fn packet(&mut self, device: &str, np: &NetworkPacket) -> Out;
    /// A command line this plugin owns, or `None` when the word is not one of its commands.
    fn command(&mut self, word: &str, rest: &str) -> Option<Result<(Target, Out), String>>;
    /// The command words and their arguments, for `help`.
    fn usage(&self) -> &'static [&'static str];
    /// Called once, inside the runtime, before any device loads: background tasks go here.
    fn start(&mut self, _local: Local) {}
    /// A message from this plugin's background task. `send` goes nowhere here: use
    /// `broadcast` or `to`.
    fn local(&mut self, _msg: LocalMsg) -> Out {
        Out::default()
    }
    /// Takes the payload of a packet it is about to receive, to read it on its own. What it gives
    /// back goes on to [Plugin::payload_to].
    fn take_payload(
        &mut self,
        _device: &str,
        _np: &NetworkPacket,
        payload: crate::lan::IncomingPayload,
    ) -> Option<crate::lan::IncomingPayload> {
        Some(payload)
    }
    /// Where to save the payload of a packet this plugin is about to receive, and the event to
    /// print once it is saved. The payload is dropped when this is `None`.
    fn payload_to(&mut self, _device: &str, _np: &NetworkPacket) -> Option<(std::path::PathBuf, String)> {
        None
    }
}

/// Splits "a b c" into its first word and the rest.
pub fn word(s: &str) -> (&str, &str) {
    let s = s.trim_start();
    s.split_once(' ').unwrap_or((s, ""))
}

pub fn json(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

pub fn all() -> Vec<Box<dyn Plugin>> {
    let mut list = crate::phone::plugins();
    list.extend(crate::remote::plugins());
    list.extend(crate::messages::plugins());
    list.extend(crate::deskphone::plugins());
    list.extend(crate::mirror::plugins());
    list.extend(crate::present::plugins());
    list.extend(crate::clips::plugins());
    list.extend(crate::sync::plugins());
    list.extend(crate::media::plugins());
    list.extend(crate::browse::plugins());
    list.extend(crate::unlock::plugins());
    list.extend(crate::photos::plugins());
    list.extend(crate::files::plugins());
    // What this computer cannot do is left out: not announced, the phone hides it (features::missing).
    #[cfg(unix)]
    {
        list.extend(crate::sound::plugins());
        list.extend(crate::display::plugins());
        list.extend(crate::gamepad::plugins());
    }
    #[cfg(any(target_os = "linux", windows))]
    list.extend(crate::monitor::plugins());
    #[cfg(windows)]
    {
        list.extend(crate::winsound::plugins());
        if crate::gamepad::available() {
            list.extend(crate::gamepad::plugins());
        }
    }
    #[cfg(target_os = "android")]
    list.extend(crate::klinkphone::plugins());
    list
}
