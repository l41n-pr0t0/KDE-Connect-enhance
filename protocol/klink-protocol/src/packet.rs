//! A packet: `{"id":…,"type":"…","body":{…}}` on one line, plus `payloadSize` and
//! `payloadTransferInfo` when a file follows on its own connection.
//!
//! Getters are lenient, as peers differ: a number may arrive as a string (`"5"`) or with a
//! fraction (`5.0`), and a value of the wrong kind reads as the default.

use serde::de::Error as _;
pub use serde_json::{Error, Value};

/// A JSON object, in insertion order.
pub type Map = serde_json::Map<String, Value>;

/// The size of the file that follows a packet; the transfer itself lives in the link.
#[derive(Debug, Clone, PartialEq)]
pub struct Payload {
    pub payload_size: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NetworkPacket {
    pub r#type: String,
    body: Map,
    pub payload: Option<Payload>,
    pub payload_transfer_info: Map,
}

/// A scalar's text: a string's content, a number or boolean as written. None for null,
/// objects and arrays.
pub fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// A whole number, or a number with its fraction cut off (saturating at the ends of the range).
fn long(v: &Value) -> Option<i64> {
    let s = scalar(v)?;
    s.parse().ok().or_else(|| parse_double(&s).map(|d| d as i64))
}

/// A value as text: strings without quotes, null as None, anything else as JSON.
fn text(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

/// A decimal number; surrounding whitespace is allowed.
pub fn parse_double(s: &str) -> Option<f64> {
    s.trim().parse().ok()
}

impl NetworkPacket {
    pub fn new(r#type: impl Into<String>) -> Self {
        NetworkPacket {
            r#type: r#type.into(),
            body: Map::new(),
            payload: None,
            payload_transfer_info: Map::new(),
        }
    }

    fn scalar(&self, key: &str) -> Option<String> {
        self.body.get(key).and_then(scalar)
    }

    pub fn get_string_or_null(&self, key: &str) -> Option<String> {
        self.body.get(key).and_then(text)
    }

    pub fn get_string(&self, key: &str, default: &str) -> String {
        self.get_string_or_null(key).unwrap_or_else(|| default.to_string())
    }

    /// A whole number, or a number with its fraction cut off (saturating at the ends of the range).
    pub fn get_int_or_null(&self, key: &str) -> Option<i32> {
        let s = self.scalar(key)?;
        s.parse().ok().or_else(|| parse_double(&s).map(|d| d as i32))
    }

    pub fn get_int(&self, key: &str, default: i32) -> i32 {
        self.get_int_or_null(key).unwrap_or(default)
    }

    pub fn get_long(&self, key: &str, default: i64) -> i64 {
        self.body.get(key).and_then(long).unwrap_or(default)
    }

    /// `true` or `false` in any case, quoted or not.
    pub fn get_boolean(&self, key: &str, default: bool) -> bool {
        match self.scalar(key) {
            Some(s) if s.eq_ignore_ascii_case("true") => true,
            Some(s) if s.eq_ignore_ascii_case("false") => false,
            _ => default,
        }
    }

    pub fn get_double(&self, key: &str, default: f64) -> f64 {
        self.scalar(key).and_then(|s| parse_double(&s)).unwrap_or(default)
    }

    pub fn get_json_array(&self, key: &str) -> Option<&[Value]> {
        self.body.get(key)?.as_array().map(Vec::as_slice)
    }

    pub fn get_json_object(&self, key: &str) -> Option<&Map> {
        self.body.get(key)?.as_object()
    }

    /// An array's items as text; nulls are left out.
    pub fn get_string_list(&self, key: &str) -> Option<Vec<String>> {
        Some(self.get_json_array(key)?.iter().filter_map(text).collect())
    }

    /// The distinct items, sorted.
    pub fn get_string_set(&self, key: &str) -> Option<Vec<String>> {
        let mut items = self.get_string_list(key)?;
        items.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        items.dedup();
        Some(items)
    }

    pub fn set_string(&mut self, key: &str, value: &str) {
        self.body.insert(key.into(), value.into());
    }
    pub fn set_int(&mut self, key: &str, value: i32) {
        self.body.insert(key.into(), value.into());
    }
    pub fn set_long(&mut self, key: &str, value: i64) {
        self.body.insert(key.into(), value.into());
    }
    pub fn set_boolean(&mut self, key: &str, value: bool) {
        self.body.insert(key.into(), value.into());
    }
    /// JSON has no NaN or infinity: those are not set.
    pub fn set_double(&mut self, key: &str, value: f64) {
        if value.is_finite() {
            self.body.insert(key.into(), value.into());
        }
    }
    pub fn set_string_list(&mut self, key: &str, value: &[String]) {
        self.body.insert(key.into(), value.into());
    }
    /// Each distinct item once, in first-seen order.
    pub fn set_string_set(&mut self, key: &str, value: &[String]) {
        let mut seen: Vec<&str> = Vec::new();
        for v in value {
            if !seen.contains(&v.as_str()) {
                seen.push(v.as_str());
            }
        }
        self.body.insert(key.into(), seen.into());
    }
    /// None removes the key.
    pub fn set_json(&mut self, key: &str, value: Option<Value>) {
        match value {
            Some(v) => {
                self.body.insert(key.into(), v);
            }
            None => {
                self.body.shift_remove(key);
            }
        }
    }

    pub fn has(&self, key: &str) -> bool {
        self.body.contains_key(key)
    }

    pub fn payload_size(&self) -> i64 {
        self.payload.as_ref().map_or(0, |p| p.payload_size)
    }

    pub fn has_payload(&self) -> bool {
        self.payload_size() != 0
    }

    pub fn has_payload_transfer_info(&self) -> bool {
        !self.payload_transfer_info.is_empty()
    }

    /// The wire line with this `id`, newline included. The payload fields go out only with a payload.
    pub fn serialize_with_id(&self, id: i64) -> Result<String, Error> {
        let mut wire = Map::new();
        wire.insert("id".into(), id.into());
        wire.insert("type".into(), self.r#type.as_str().into());
        wire.insert("body".into(), Value::Object(self.body.clone()));
        if self.has_payload() {
            wire.insert("payloadSize".into(), self.payload_size().into());
            wire.insert("payloadTransferInfo".into(), Value::Object(self.payload_transfer_info.clone()));
        }
        Ok(serde_json::to_string(&wire)? + "\n")
    }

    /// The wire line, with the current time in milliseconds as its `id`.
    pub fn serialize(&self) -> Result<String, Error> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        self.serialize_with_id(now)
    }

    /// Reads a wire line. `type` and `body` are required; `id` and unknown fields are ignored.
    pub fn unserialize(s: &str) -> Result<NetworkPacket, Error> {
        let Value::Object(mut wire) = serde_json::from_str(s)? else {
            return Err(Error::custom("a packet is a JSON object"));
        };
        let Some(Value::String(r#type)) = wire.shift_remove("type") else {
            return Err(Error::custom("the packet has no type"));
        };
        let Some(Value::Object(body)) = wire.shift_remove("body") else {
            return Err(Error::custom("the packet has no body"));
        };
        let payload = match wire.get("payloadSize") {
            None | Some(Value::Null) => None,
            Some(v) => Some(Payload {
                payload_size: long(v).ok_or_else(|| Error::custom("payloadSize is not a number"))?,
            }),
        };
        let payload_transfer_info = match (&payload, wire.shift_remove("payloadTransferInfo")) {
            (None, _) => Map::new(),
            (Some(_), Some(Value::Object(info))) => info,
            (Some(_), _) => {
                return Err(Error::custom("the packet has payloadSize but no payloadTransferInfo"));
            }
        };
        Ok(NetworkPacket { r#type, body, payload, payload_transfer_info })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut np = NetworkPacket::new("kdeconnect.ping");
        np.set_string("message", "hi");
        np.set_int("n", 5);
        np.payload = Some(Payload { payload_size: 3 });
        np.payload_transfer_info.insert("port".into(), 1739.into());
        let line = np.serialize_with_id(7).unwrap();
        assert_eq!(
            line,
            "{\"id\":7,\"type\":\"kdeconnect.ping\",\"body\":{\"message\":\"hi\",\"n\":5},\"payloadSize\":3,\"payloadTransferInfo\":{\"port\":1739}}\n"
        );
        assert_eq!(NetworkPacket::unserialize(&line).unwrap(), np);
    }

    #[test]
    fn lenient_getters() {
        let np =
            NetworkPacket::unserialize(r#"{"type":"t","body":{"s":" 5 ","f":5.9,"b":"TRUE","o":{"a":1}}}"#)
                .unwrap();
        assert_eq!(np.get_int("s", -1), 5);
        assert_eq!(np.get_int("f", -1), 5);
        assert_eq!(np.get_long("o", -1), -1);
        assert!(np.get_boolean("b", false));
        assert_eq!(np.get_string("o", "d"), "{\"a\":1}");
    }

    #[test]
    fn payload_needs_transfer_info() {
        assert!(NetworkPacket::unserialize(r#"{"type":"t","body":{},"payloadSize":3}"#).is_err());
        assert!(NetworkPacket::unserialize(r#"{"id":1}"#).is_err());
        assert!(NetworkPacket::unserialize("hello").is_err());
    }
}
