//! The Rust port of `NetworkPacket.kt` and its data-only facade `api/PacketApi.kt`.
//!
//! `NetworkPacket` keeps the original's API and quirks: getters convert the way Kotlin's
//! `toIntOrNull`/`toDoubleOrNull` do, setters store `JsonPrimitive`s, and the wire format is
//! read and written by `kdeconnect-json`, a port of the kotlinx.serialization behavior the
//! app relies on. The facade functions take and return the packet's wire JSON.

#![forbid(unsafe_code)]

pub mod kjson;

use kjson::{Map, Value, WirePacket};

/// `NetworkPacket.Payload` without its stream: the transfer itself lives in the link.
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

impl NetworkPacket {
    pub fn new(r#type: impl Into<String>) -> Self {
        NetworkPacket {
            r#type: r#type.into(),
            body: Map::new(),
            payload: None,
            payload_transfer_info: Map::new(),
        }
    }

    /// The value as a primitive's content, or None if missing, JSON null or not a primitive.
    fn primitive(&self, key: &str) -> Option<&str> {
        match self.body.get(key) {
            Some(Value::Literal { content, .. }) => Some(content),
            _ => None,
        }
    }

    pub fn get_string_or_null(&self, key: &str) -> Option<String> {
        match self.body.get(key)? {
            Value::Null => None,
            Value::Literal { content, .. } => Some(content.clone()),
            other => Some(other.to_kotlin_string()),
        }
    }

    pub fn get_string(&self, key: &str, default: &str) -> String {
        self.get_string_or_null(key)
            .unwrap_or_else(|| default.to_string())
    }

    pub fn get_int_or_null(&self, key: &str) -> Option<i32> {
        let content = self.primitive(key)?;
        kjson::kotlin_to_int(content)
            .map(|v| v as i32)
            .or_else(|| kjson::kotlin_to_double(content).map(|d| d as i32))
    }

    pub fn get_int(&self, key: &str, default: i32) -> i32 {
        self.get_int_or_null(key).unwrap_or(default)
    }

    pub fn get_long(&self, key: &str, default: i64) -> i64 {
        let Some(content) = self.primitive(key) else {
            return default;
        };
        kjson::kotlin_to_long(content)
            .or_else(|| kjson::kotlin_to_double(content).map(|d| d as i64))
            .unwrap_or(default)
    }

    pub fn get_boolean(&self, key: &str, default: bool) -> bool {
        match self.primitive(key) {
            Some(c) if kjson::kotlin_eq_ignore_case(c, "true") => true,
            Some(c) if kjson::kotlin_eq_ignore_case(c, "false") => false,
            _ => default,
        }
    }

    pub fn get_double(&self, key: &str, default: f64) -> f64 {
        self.primitive(key)
            .and_then(kjson::kotlin_to_double)
            .unwrap_or(default)
    }

    pub fn get_json_array(&self, key: &str) -> Option<&[Value]> {
        match self.body.get(key) {
            Some(Value::Array(items)) => Some(items),
            _ => None,
        }
    }

    pub fn get_json_object(&self, key: &str) -> Option<&Map> {
        match self.body.get(key) {
            Some(Value::Object(map)) => Some(map),
            _ => None,
        }
    }

    pub fn get_string_list(&self, key: &str) -> Option<Vec<String>> {
        let items = self.get_json_array(key)?;
        Some(
            items
                .iter()
                .filter_map(|v| match v {
                    Value::Null => None,
                    Value::Literal { content, .. } => Some(content.clone()),
                    other => Some(other.to_kotlin_string()),
                })
                .collect(),
        )
    }

    pub fn set_string(&mut self, key: &str, value: &str) {
        self.body.insert(key.into(), Value::string(value));
    }
    pub fn set_int(&mut self, key: &str, value: i32) {
        self.body.insert(key.into(), Value::int(i64::from(value)));
    }
    pub fn set_long(&mut self, key: &str, value: i64) {
        self.body.insert(key.into(), Value::int(value));
    }
    pub fn set_boolean(&mut self, key: &str, value: bool) {
        self.body.insert(key.into(), Value::boolean(value));
    }
    /// NaN and infinity can't be represented in JSON: the original ignores them.
    pub fn set_double(&mut self, key: &str, value: f64) {
        if value.is_finite() {
            self.body.insert(key.into(), Value::double(value));
        }
    }
    pub fn set_string_list(&mut self, key: &str, value: &[String]) {
        let items = value.iter().map(|s| Value::string(s.as_str())).collect();
        self.body.insert(key.into(), Value::Array(items));
    }
    /// `set(key, Set<String>)`: the set's iteration order, which for Kotlin's `toSet()` is
    /// first-seen order.
    pub fn set_string_set(&mut self, key: &str, value: &[String]) {
        let mut seen: Vec<&String> = Vec::new();
        for v in value {
            if !seen.contains(&v) {
                seen.push(v);
            }
        }
        let items = seen
            .into_iter()
            .map(|s| Value::string(s.as_str()))
            .collect();
        self.body.insert(key.into(), Value::Array(items));
    }

    /// `getStringSet(key)`: the original returns a `HashSet`, so only membership is meaningful;
    /// this returns the distinct values in Kotlin's `sorted()` order (by UTF-16 unit).
    pub fn get_string_set(&self, key: &str) -> Option<Vec<String>> {
        let mut items = self.get_string_list(key)?;
        items.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        items.dedup();
        Some(items)
    }

    pub fn set_json(&mut self, key: &str, value: Option<Value>) {
        match value {
            Some(v) => self.body.insert(key.into(), v),
            None => self.body.remove(key),
        }
    }

    pub fn has(&self, key: &str) -> bool {
        self.body.contains_key(key)
    }

    pub fn payload_size(&self) -> i64 {
        self.payload.as_ref().map_or(0, |p| p.payload_size)
    }

    pub fn has_payload(&self) -> bool {
        self.payload.as_ref().is_some_and(|p| p.payload_size != 0)
    }

    pub fn has_payload_transfer_info(&self) -> bool {
        !self.payload_transfer_info.is_empty()
    }

    /// `serialize()` with the given `id` (the original uses `System.currentTimeMillis()`),
    /// with the trailing newline.
    pub fn serialize_with_id(&self, id: i64) -> Result<String, kjson::Error> {
        let has_payload = self.has_payload();
        let wire = WirePacket {
            id,
            r#type: self.r#type.clone(),
            body: self.body.clone(),
            payload_size: has_payload.then(|| self.payload_size()),
            payload_transfer_info: has_payload.then(|| self.payload_transfer_info.clone()),
        };
        Ok(kjson::encode_packet(&wire)? + "\n")
    }

    pub fn serialize(&self) -> Result<String, kjson::Error> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        self.serialize_with_id(now)
    }

    pub fn unserialize(s: &str) -> Result<NetworkPacket, kjson::Error> {
        let wire = kjson::decode_packet(s)?;
        let payload = wire
            .payload_size
            .map(|payload_size| Payload { payload_size });
        let payload_transfer_info = match (wire.payload_size, wire.payload_transfer_info) {
            (Some(_), Some(info)) => info,
            (Some(_), None) => {
                return Err(kjson::Error::new(
                    "SerializationException",
                    "Packet has payloadSize but no payloadTransferInfo",
                ));
            }
            (None, _) => Map::new(),
        };
        Ok(NetworkPacket {
            r#type: wire.r#type,
            body: wire.body,
            payload,
            payload_transfer_info,
        })
    }
}

fn parse(line: &str) -> Result<NetworkPacket, String> {
    NetworkPacket::unserialize(line).map_err(|e| e.to_string())
}

/// The facade's `wire()`: serialized with `id` 0.
fn wire(p: &NetworkPacket) -> Result<String, String> {
    p.serialize_with_id(0).map_err(|e| e.to_string())
}

fn built(r#type: String, set: impl FnOnce(&mut NetworkPacket)) -> Result<String, String> {
    let mut p = NetworkPacket::new(r#type);
    set(&mut p);
    wire(&p)
}

pub fn reserialize(line: String) -> Result<String, String> {
    wire(&parse(&line)?)
}

pub fn packet_type(line: String) -> Result<String, String> {
    Ok(parse(&line)?.r#type)
}

pub fn payload_size(line: String) -> Result<i64, String> {
    Ok(parse(&line)?.payload_size())
}

pub fn has_payload_transfer_info(line: String) -> Result<bool, String> {
    Ok(parse(&line)?.has_payload_transfer_info())
}

pub fn has(line: String, key: String) -> Result<bool, String> {
    Ok(parse(&line)?.has(&key))
}

pub fn get_string_or_null(line: String, key: String) -> Result<Option<String>, String> {
    Ok(parse(&line)?.get_string_or_null(&key))
}

pub fn get_string(line: String, key: String, default_value: String) -> Result<String, String> {
    Ok(parse(&line)?.get_string(&key, &default_value))
}

pub fn get_int_or_null(line: String, key: String) -> Result<Option<i64>, String> {
    Ok(parse(&line)?.get_int_or_null(&key).map(i64::from))
}

pub fn get_int(line: String, key: String, default_value: i64) -> Result<i64, String> {
    Ok(i64::from(parse(&line)?.get_int(&key, default_value as i32)))
}

pub fn get_long(line: String, key: String, default_value: i64) -> Result<i64, String> {
    Ok(parse(&line)?.get_long(&key, default_value))
}

pub fn get_boolean(line: String, key: String, default_value: bool) -> Result<bool, String> {
    Ok(parse(&line)?.get_boolean(&key, default_value))
}

pub fn get_double(line: String, key: String, default_value: f64) -> Result<f64, String> {
    Ok(parse(&line)?.get_double(&key, default_value))
}

pub fn get_string_list(line: String, key: String) -> Result<Option<Vec<String>>, String> {
    Ok(parse(&line)?.get_string_list(&key))
}

pub fn new_with_string(r#type: String, key: String, value: String) -> Result<String, String> {
    built(r#type, |p| p.set_string(&key, &value))
}

pub fn new_with_int(r#type: String, key: String, value: i64) -> Result<String, String> {
    built(r#type, |p| p.set_int(&key, value as i32))
}

pub fn new_with_long(r#type: String, key: String, value: i64) -> Result<String, String> {
    built(r#type, |p| p.set_long(&key, value))
}

pub fn new_with_boolean(r#type: String, key: String, value: bool) -> Result<String, String> {
    built(r#type, |p| p.set_boolean(&key, value))
}

pub fn new_with_double(r#type: String, key: String, value: f64) -> Result<String, String> {
    built(r#type, |p| p.set_double(&key, value))
}

pub fn new_with_string_list(
    r#type: String,
    key: String,
    value: Vec<String>,
) -> Result<String, String> {
    built(r#type, |p| p.set_string_list(&key, &value))
}

pub fn new_with_payload(r#type: String, size: i64, port: i64) -> Result<String, String> {
    built(r#type, |p| {
        p.payload = Some(Payload { payload_size: size });
        let mut info = Map::new();
        info.insert("port".into(), Value::int(i64::from(port as i32)));
        p.payload_transfer_info = info;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_round_trip() {
        let line = r#"{"id":5,"type":"kdeconnect.identity","body":{"deviceId":"a","protocolVersion":8,"x":1e3}}"#;
        assert_eq!(
            reserialize(line.into()).unwrap(),
            "{\"id\":0,\"type\":\"kdeconnect.identity\",\"body\":{\"deviceId\":\"a\",\"protocolVersion\":8,\"x\":1000.0}}\n"
        );
        assert_eq!(get_int(line.into(), "x".into(), -1), Ok(1000));
        assert_eq!(
            get_string(line.into(), "x".into(), "d".into()),
            Ok("1e3".into())
        );
    }

    #[test]
    fn payload_needs_transfer_info() {
        let err = reserialize(r#"{"type":"t","body":{},"payloadSize":3}"#.into()).unwrap_err();
        assert!(err.starts_with("kotlinx.serialization.SerializationException: "));
    }

    #[test]
    fn rejects_non_json() {
        assert!(
            packet_type("hello".into())
                .unwrap_err()
                .contains("JsonDecodingException: ")
        );
        assert!(
            packet_type(r#"{"id":1}"#.into())
                .unwrap_err()
                .contains("MissingFieldException: ")
        );
    }
}
