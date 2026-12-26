//! Port of `PairingHandler.kt`: the pairing state machine, with the device, the timer and the
//! callbacks behind [`PairingHost`] so it can be driven by the client and by tests alike.

use crate::failure::Failure;
use klink_protocol::NetworkPacket;
use klink_protocol::identity::{PACKET_TYPE_PAIR, timestamp_accepted, verification_key_bytes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairState {
    NotPaired,
    Requested,
    RequestedByPeer,
    Paired,
}

// The English texts of the R.string resources the original reports.
pub const ERROR_CLOCKS_NOT_MATCH: Failure = Failure::fixed("clocks-differ", "Device clocks are out of sync");
pub const ERROR_TIMED_OUT: Failure = Failure::fixed("timed-out", "Timed out");
pub const ERROR_CANCELED_BY_OTHER_PEER: Failure = Failure::fixed("canceled-by-peer", "Canceled by other peer");
pub const ERROR_NOT_REACHABLE: Failure = Failure::fixed("not-reachable", "Device not reachable");
pub const RUNCOMMAND_NOTREACHABLE: Failure = Failure::fixed("not-reachable", "Device is not reachable");
pub const ERROR_CANCELED_BY_USER: Failure = Failure::fixed("canceled", "Canceled by user");

/// Seconds the peer has to answer our request (`delay(30.seconds)`).
pub const REQUEST_TIMEOUT_SECS: u64 = 30;
/// Seconds we have to answer the peer's request (`delay(25.seconds)`).
pub const INCOMING_TIMEOUT_SECS: u64 = 25;

/// What `PairingHandler` reaches through `device` and `callback`.
pub trait PairingHost {
    /// The peer's protocol version (`device.protocolVersion`).
    fn protocol_version(&self) -> i32;
    fn is_reachable(&self) -> bool;
    /// `device.sendPacket`; false stands for the status callback's `onFailure`.
    fn send(&mut self, np: NetworkPacket) -> bool;
    /// Starts the one pairing timer; when it fires the host calls [`PairingHandler::timed_out`].
    fn start_timer(&mut self, secs: u64);
    fn cancel_timer(&mut self);
    /// `System.currentTimeMillis() / 1000L`.
    fn now_secs(&self) -> i64;
    fn incoming_pair_request(&mut self);
    fn pairing_failed(&mut self, error: Failure);
    /// `callback.pairingSuccessful()`; an error makes the handler fall back to NotPaired.
    fn pairing_successful(&mut self) -> Result<(), String>;
    fn unpaired(&mut self);
}

#[derive(Debug, Clone)]
pub struct PairingHandler {
    pub state: PairState,
    pairing_timestamp: i64,
}

fn pair_packet(pair: bool) -> NetworkPacket {
    let mut np = NetworkPacket::new(PACKET_TYPE_PAIR);
    np.set_boolean("pair", pair);
    np
}

impl PairingHandler {
    pub fn new(state: PairState) -> Self {
        PairingHandler { state, pairing_timestamp: 0 }
    }

    pub fn packet_received(&mut self, np: &NetworkPacket, host: &mut dyn PairingHost) {
        let wants_pair = np.get_boolean("pair", false);
        if wants_pair {
            match self.state {
                PairState::Requested => {
                    host.cancel_timer();
                    self.pairing_done(host);
                }
                PairState::RequestedByPeer => {
                    // Ignoring second pairing request before the first one timed out.
                }
                PairState::Paired | PairState::NotPaired => {
                    if self.state == PairState::Paired {
                        // Pairing request from a device we already trusted: unpair and handle as
                        // NotPaired.
                        self.state = PairState::NotPaired;
                        host.unpaired();
                    }
                    if host.protocol_version() >= 8 {
                        self.pairing_timestamp = np.get_long("timestamp", -1);
                        if self.pairing_timestamp == -1 {
                            self.state = PairState::NotPaired;
                            host.unpaired();
                            return;
                        }
                        if !timestamp_accepted(self.pairing_timestamp, host.now_secs()) {
                            self.state = PairState::NotPaired;
                            host.pairing_failed(ERROR_CLOCKS_NOT_MATCH);
                            return;
                        }
                    }
                    self.state = PairState::RequestedByPeer;
                    host.start_timer(INCOMING_TIMEOUT_SECS);
                    host.incoming_pair_request();
                }
            }
        } else {
            host.cancel_timer();
            match self.state {
                PairState::NotPaired => {}
                PairState::Requested | PairState::RequestedByPeer => {
                    self.state = PairState::NotPaired;
                    host.pairing_failed(ERROR_CANCELED_BY_OTHER_PEER);
                }
                PairState::Paired => {
                    self.state = PairState::NotPaired;
                    host.unpaired();
                }
            }
        }
    }

    /// The pairing timer fired.
    pub fn timed_out(&mut self, host: &mut dyn PairingHost) {
        self.state = PairState::NotPaired;
        host.pairing_failed(ERROR_TIMED_OUT);
    }

    /// `verificationKey()`, from the two certificates' encoded public keys.
    pub fn verification_key(&self, protocol_version: i32, mine: &[u8], peer: &[u8]) -> Option<String> {
        if protocol_version >= 8 {
            if self.state != PairState::Requested && self.state != PairState::RequestedByPeer {
                None
            } else {
                Some(verification_key_bytes(mine, peer, Some(self.pairing_timestamp)))
            }
        } else {
            Some(verification_key_bytes(mine, peer, None))
        }
    }

    pub fn request_pairing(&mut self, host: &mut dyn PairingHost) {
        self.request_pairing_inner(None, host);
    }

    pub fn request_pairing_with_token(&mut self, token: &str, host: &mut dyn PairingHost) {
        self.request_pairing_inner(Some(token), host);
    }

    fn request_pairing_inner(&mut self, qr_token: Option<&str>, host: &mut dyn PairingHost) {
        host.cancel_timer();
        if self.state == PairState::Paired {
            return;
        }
        if self.state == PairState::RequestedByPeer {
            self.accept_pairing(host);
            return;
        }
        if !host.is_reachable() {
            host.pairing_failed(ERROR_NOT_REACHABLE);
            return;
        }
        self.state = PairState::Requested;
        host.start_timer(REQUEST_TIMEOUT_SECS);
        let mut np = pair_packet(true);
        self.pairing_timestamp = host.now_secs();
        np.set_long("timestamp", self.pairing_timestamp);
        if let Some(tok) = qr_token {
            np.set_string("qrToken", tok);
        }
        if !host.send(np) {
            host.cancel_timer();
            self.state = PairState::NotPaired;
            host.pairing_failed(RUNCOMMAND_NOTREACHABLE);
        }
    }

    /// Completes pairing immediately after the caller verified a single-use QR token.
    pub fn accept_qr_pairing(&mut self, np: &NetworkPacket, host: &mut dyn PairingHost) -> bool {
        if !np.get_boolean("pair", false) {
            return false;
        }
        if host.protocol_version() >= 8 {
            let ts = np.get_long("timestamp", -1);
            if ts == -1 || !timestamp_accepted(ts, host.now_secs()) {
                return false;
            }
            self.pairing_timestamp = ts;
        }
        if self.state == PairState::Paired {
            return true;
        }
        host.cancel_timer();
        if host.send(pair_packet(true)) {
            self.pairing_done(host);
            true
        } else {
            self.state = PairState::NotPaired;
            host.pairing_failed(ERROR_NOT_REACHABLE);
            false
        }
    }

    pub fn accept_pairing(&mut self, host: &mut dyn PairingHost) {
        if self.state == PairState::Paired || self.state != PairState::RequestedByPeer {
            return;
        }
        host.cancel_timer();
        if host.send(pair_packet(true)) {
            self.pairing_done(host);
        } else {
            self.state = PairState::NotPaired;
            host.pairing_failed(ERROR_NOT_REACHABLE);
        }
    }

    pub fn cancel_pairing(&mut self, host: &mut dyn PairingHost) {
        if self.state != PairState::Requested && self.state != PairState::RequestedByPeer {
            return;
        }
        host.cancel_timer();
        self.state = PairState::NotPaired;
        host.send(pair_packet(false));
        host.pairing_failed(ERROR_CANCELED_BY_USER);
    }

    fn pairing_done(&mut self, host: &mut dyn PairingHost) {
        self.state = PairState::Paired;
        if host.pairing_successful().is_err() {
            self.state = PairState::NotPaired;
        }
    }

    pub fn unpair(&mut self, host: &mut dyn PairingHost) {
        host.cancel_timer();
        self.state = PairState::NotPaired;
        if host.is_reachable() {
            host.send(pair_packet(false));
        }
        host.unpaired();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        version: i32,
        unreachable: bool,
        fail_send: bool,
        fail_success: bool,
        now: i64,
        sent: Vec<String>,
        log: Vec<String>,
        timer: Option<u64>,
    }

    impl PairingHost for Host {
        fn protocol_version(&self) -> i32 {
            self.version
        }
        fn is_reachable(&self) -> bool {
            !self.unreachable
        }
        fn send(&mut self, np: NetworkPacket) -> bool {
            self.sent.push(np.serialize_with_id(0).unwrap());
            !self.fail_send
        }
        fn start_timer(&mut self, secs: u64) {
            self.timer = Some(secs);
        }
        fn cancel_timer(&mut self) {
            self.timer = None;
        }
        fn now_secs(&self) -> i64 {
            self.now
        }
        fn incoming_pair_request(&mut self) {
            self.log.push("incoming".into());
        }
        fn pairing_failed(&mut self, error: Failure) {
            self.log.push(format!("failed: {}", error.detail));
        }
        fn pairing_successful(&mut self) -> Result<(), String> {
            self.log.push("successful".into());
            if self.fail_success { Err("store".into()) } else { Ok(()) }
        }
        fn unpaired(&mut self) {
            self.log.push("unpaired".into());
        }
    }

    fn pair(pair: bool, timestamp: Option<i64>) -> NetworkPacket {
        let mut np = pair_packet(pair);
        if let Some(ts) = timestamp {
            np.set_long("timestamp", ts);
        }
        np
    }

    fn host(version: i32) -> Host {
        Host { version, now: 1_700_000_000, ..Default::default() }
    }

    #[test]
    fn we_request_and_peer_accepts() {
        let mut h = host(8);
        let mut p = PairingHandler::new(PairState::NotPaired);
        p.request_pairing(&mut h);
        assert_eq!(p.state, PairState::Requested);
        assert_eq!(h.timer, Some(30));
        assert_eq!(
            h.sent,
            vec![
                r#"{"id":0,"type":"kdeconnect.pair","body":{"pair":true,"timestamp":1700000000}}
"#
            ]
        );
        assert!(p.verification_key(8, b"a", b"b").is_some());
        p.packet_received(&pair(true, None), &mut h);
        assert_eq!(p.state, PairState::Paired);
        assert_eq!(h.timer, None);
        assert_eq!(h.log, vec!["successful"]);
        assert_eq!(p.verification_key(8, b"a", b"b"), None);
        assert!(p.verification_key(7, b"a", b"b").is_some());
    }

    #[test]
    fn peer_requests_and_we_accept() {
        let mut h = host(8);
        let mut p = PairingHandler::new(PairState::NotPaired);
        p.packet_received(&pair(true, Some(h.now + 1800)), &mut h);
        assert_eq!(p.state, PairState::RequestedByPeer);
        assert_eq!(h.timer, Some(25));
        // A second request is ignored.
        p.packet_received(&pair(true, Some(h.now)), &mut h);
        assert_eq!(h.log, vec!["incoming"]);
        // request_pairing while the peer asked accepts their request.
        p.request_pairing(&mut h);
        assert_eq!(p.state, PairState::Paired);
        assert_eq!(h.sent, vec!["{\"id\":0,\"type\":\"kdeconnect.pair\",\"body\":{\"pair\":true}}\n"]);
        assert_eq!(h.log, vec!["incoming", "successful"]);
    }

    #[test]
    fn v8_request_needs_a_close_timestamp() {
        let mut h = host(8);
        let mut p = PairingHandler::new(PairState::NotPaired);
        p.packet_received(&pair(true, Some(h.now + 1801)), &mut h);
        assert_eq!(p.state, PairState::NotPaired);
        p.packet_received(&pair(true, None), &mut h);
        assert_eq!(h.log, vec!["failed: Device clocks are out of sync", "unpaired"]);
        // Protocol 7 peers send no timestamp.
        let mut h = host(7);
        p.packet_received(&pair(true, None), &mut h);
        assert_eq!(p.state, PairState::RequestedByPeer);
    }

    #[test]
    fn request_from_paired_device_unpairs_first() {
        let mut h = host(7);
        let mut p = PairingHandler::new(PairState::Paired);
        p.packet_received(&pair(true, None), &mut h);
        assert_eq!(p.state, PairState::RequestedByPeer);
        assert_eq!(h.log, vec!["unpaired", "incoming"]);
    }

    #[test]
    fn unpair_packets_and_timeouts() {
        let mut h = host(8);
        let mut p = PairingHandler::new(PairState::Requested);
        p.packet_received(&pair(false, None), &mut h);
        assert_eq!(p.state, PairState::NotPaired);
        p.packet_received(&pair(false, None), &mut h);
        let mut q = PairingHandler::new(PairState::Paired);
        q.packet_received(&pair(false, None), &mut h);
        assert_eq!(q.state, PairState::NotPaired);
        let mut r = PairingHandler::new(PairState::RequestedByPeer);
        r.timed_out(&mut h);
        assert_eq!(r.state, PairState::NotPaired);
        assert_eq!(h.log, vec!["failed: Canceled by other peer", "unpaired", "failed: Timed out"]);
    }

    #[test]
    fn failures_while_sending() {
        let mut h = host(8);
        h.unreachable = true;
        let mut p = PairingHandler::new(PairState::NotPaired);
        p.request_pairing(&mut h);
        assert_eq!(p.state, PairState::NotPaired);
        h.unreachable = false;
        h.fail_send = true;
        p.request_pairing(&mut h);
        assert_eq!(p.state, PairState::NotPaired);
        assert_eq!(h.timer, None);
        let mut q = PairingHandler::new(PairState::RequestedByPeer);
        q.accept_pairing(&mut h);
        assert_eq!(q.state, PairState::NotPaired);
        assert_eq!(
            h.log,
            vec![
                "failed: Device not reachable",
                "failed: Device is not reachable",
                "failed: Device not reachable"
            ]
        );
        // A failing pairingSuccessful callback leaves the device unpaired.
        let mut h = host(8);
        h.fail_success = true;
        let mut r = PairingHandler::new(PairState::Requested);
        r.packet_received(&pair(true, None), &mut h);
        assert_eq!(r.state, PairState::NotPaired);
    }

    #[test]
    fn cancel_and_unpair_send_pair_false() {
        let mut h = host(8);
        let mut p = PairingHandler::new(PairState::NotPaired);
        p.cancel_pairing(&mut h);
        assert!(h.sent.is_empty());
        let mut p = PairingHandler::new(PairState::Requested);
        p.cancel_pairing(&mut h);
        let mut q = PairingHandler::new(PairState::Paired);
        q.unpair(&mut h);
        assert_eq!(h.sent.len(), 2);
        assert!(h.sent.iter().all(|s| s.contains("\"pair\":false")));
        assert_eq!(h.log, vec!["failed: Canceled by user", "unpaired"]);
    }
}
