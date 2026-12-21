//! Replays the cases recorded from KDE Connect Android: for each call, the same answer, or an
//! error where it failed. Error wording is not compared. Cases listed in `cases/*.allowed`
//! (one `fn` and args JSON per line, the reason after a tab) are differences we chose.

use klink_protocol::{NetworkPacket, Payload, Value};
use serde_json::json;

type Out = Result<Value, String>;

/// An adapter's answer for what KLINK does not use and so did not carry over.
const NOT_CARRIED_OVER: &str = "not carried over";

fn run(name: &str, call: impl Fn(&str, &[Value]) -> Option<Out>) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/cases/");
    let cases = std::fs::read_to_string(format!("{dir}{name}.jsonl")).unwrap();
    let allowed = std::fs::read_to_string(format!("{dir}{name}.allowed")).unwrap_or_default();
    let allowed: Vec<&str> = allowed.lines().filter_map(|l| l.split('\t').next()).collect();
    let (mut passed, mut failed, mut chosen) = (0, Vec::new(), std::collections::BTreeMap::new());
    for line in cases.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let f = case["fn"].as_str().unwrap();
        let args = case["args"].as_array().unwrap();
        let got = call(f, args).unwrap_or_else(|| panic!("no adapter for {f}"));
        let same = match (&got, case.get("ok")) {
            (Ok(v), Some(want)) => same(v, want),
            (Err(_), None) => true,
            _ => false,
        };
        let key = format!("{f} {}", Value::Array(args.clone()));
        let reason = if same { None } else { chosen_difference(&case, &got) };
        if same || allowed.contains(&key.as_str()) {
            passed += 1;
        } else if let Some(reason) = reason {
            *chosen.entry(reason).or_insert(0) += 1;
        } else {
            failed.push(format!(
                "{key}\n    want {}\n    got  {got:?}",
                case.get("ok").unwrap_or(&case["error"])
            ));
        }
    }
    println!("{name}: {passed} the same; chosen differences: {chosen:?}");
    if !failed.is_empty() {
        std::fs::write(format!("{}/{name}.failed", env!("CARGO_TARGET_TMPDIR")), failed.join("\n")).unwrap();
    }
    assert!(
        failed.is_empty(),
        "{name}: {passed} passed, {} failed; first:\n{}",
        failed.len(),
        failed[..failed.len().min(15)].join("\n")
    );
}

/// Differences by design, whole classes of input at a time.
fn chosen_difference(case: &Value, got: &Out) -> Option<&'static str> {
    let line = case["args"][0].as_str().unwrap_or("");
    let invalid_json = line.starts_with('{') && serde_json::from_str::<Value>(line).is_err();
    let error = case["error"].as_str().unwrap_or("");
    let normal = |v: &Value| v.to_string().replace("e+", "e").replace('E', "e");
    let java_only = [
        "\"0x1p3\"",
        "\" 0x1p3 \"",
        "\"1f\"",
        "\" 1f \"",
        "\"1.5d\"",
        "\" 1.5d \"",
        "\u{663}",
        "\u{ff11}",
        "\u{ff21}",
        "\u{17f}",
    ]
    .iter()
    .any(|t| line.contains(t));
    match got {
        Err(e) if e == NOT_CARRIED_OVER => Some("not carried over: unused by KLINK"),
        // Kotlin's lenient parser reads unquoted words, NaN, hex, 007, +5 and the like.
        _ if invalid_json => Some("invalid JSON is rejected"),
        Ok(v) if case.get("ok").is_some_and(|w| normal(w) == normal(v)) => Some("exponents written as 1e+3"),
        _ if java_only => {
            Some("Java-only spellings: hex floats, 1f and 1.5d, non-ASCII digits, \u{17f} as s")
        }
        Ok(_) if error.contains("floating-point value") => Some("numbers beyond f64 are kept as written"),
        // Kotlin cuts the middle by UTF-16 units, we by characters, so emoji stay whole.
        Ok(Value::String(n)) if case["fn"] == "validFileName" && n.contains("...") && n.len() <= 255 => {
            Some("long file names lose a slightly different middle")
        }
        // Subscriptions sorted by id; Kotlin used Java's HashMap order. serde_json's maps compare unordered.
        Ok(Value::String(g))
            if case["fn"] == "connectivityPacket"
                && serde_json::from_str::<Value>(g).ok()
                    == serde_json::from_str::<Value>(case["ok"].as_str().unwrap_or("")).ok() =>
        {
            Some("subscriptions listed by id")
        }
        Ok(Value::Array(got))
            if case["fn"] == "childrenTowardStorage" && {
                let norm = |v: &Value| klink_protocol::sftp::normalize(v.as_str().unwrap());
                let want = case["ok"].as_array().unwrap();
                want.len() == got.len() && want.iter().zip(got).all(|(w, g)| norm(w) == norm(g))
            } =>
        {
            Some("folders above the shared ones are given normalized")
        }
        Ok(_) if case.get("ok").is_some_and(|w| w.get("$utf16").is_some()) => {
            Some("a name cut inside an emoji ends in U+FFFD")
        }
        Ok(_)
            if case["fn"] == "pairTimestampAccepted"
                && case["args"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t.as_i64().unwrap().unsigned_abs() > 1 << 62) =>
        {
            Some("timestamps near the limits of i64 saturate")
        }
        Ok(_) if error.contains("$.id") => Some("the id is not read"),
        // Kotlin stops at 64 levels, serde_json at 128.
        Ok(_) if error.contains("too nested") => Some("nesting up to 128 levels is read"),
        _ => None,
    }
}

/// Equal, with numbers compared by value (5 and 5.0 are the same).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Number(x), Value::Object(_)) => x.as_f64() == Some(d(b)),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|((k, a), (l, b))| k == l && same(a, b))
        }
        // Wire lines: the same JSON, key order included; number spelling may differ.
        (Value::String(x), Value::String(y)) if x.ends_with('\n') && y.ends_with('\n') => {
            x == y
                || matches!((serde_json::from_str(x), serde_json::from_str(y)), (Ok(p), Ok(q)) if same(&p, &q))
        }
        _ => a == b,
    }
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}
/// A number; NaN, infinities and -0 are recorded as `{"$num": "NaN"}`.
fn d(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| v["$num"].as_str().unwrap().parse().unwrap())
}
/// A result number, NaN and infinities spelled as the recording does.
fn num(x: f64) -> Value {
    if x.is_finite() {
        json!(x)
    } else {
        json!({ "$num": if x.is_nan() { "NaN".into() } else { format!("{x}").replace("inf", "Infinity") } })
    }
}
fn i(v: &Value) -> i64 {
    v.as_i64().unwrap()
}

fn packet(args: &[Value]) -> Result<NetworkPacket, String> {
    NetworkPacket::unserialize(s(&args[0])).map_err(|e| e.to_string())
}
fn wire(np: &NetworkPacket) -> Out {
    np.serialize_with_id(0).map(Value::from).map_err(|e| e.to_string())
}
fn built(t: &Value, set: impl FnOnce(&mut NetworkPacket)) -> Out {
    let mut np = NetworkPacket::new(s(t));
    set(&mut np);
    wire(&np)
}

#[test]
fn packet_cases() {
    run("packet", |f, a| {
        let k = || s(&a[1]);
        Some(match f {
            "reserialize" => packet(a).and_then(|p| wire(&p)),
            "packetType" => packet(a).map(|p| json!(p.r#type)),
            "payloadSize" => packet(a).map(|p| json!(p.payload_size())),
            "hasPayloadTransferInfo" => packet(a).map(|p| json!(p.has_payload_transfer_info())),
            "has" => packet(a).map(|p| json!(p.has(k()))),
            "getStringOrNull" => packet(a).map(|p| json!(p.get_string_or_null(k()))),
            "getString" => packet(a).map(|p| json!(p.get_string(k(), s(&a[2])))),
            "getIntOrNull" => packet(a).map(|p| json!(p.get_int_or_null(k()))),
            "getInt" => packet(a).map(|p| json!(p.get_int(k(), i(&a[2]) as i32))),
            "getLong" => packet(a).map(|p| json!(p.get_long(k(), i(&a[2])))),
            "getBoolean" => packet(a).map(|p| json!(p.get_boolean(k(), a[2].as_bool().unwrap()))),
            "getDouble" => packet(a).map(|p| num(p.get_double(k(), d(&a[2])))),
            "getStringList" => packet(a).map(|p| json!(p.get_string_list(k()))),
            "newWithString" => built(&a[0], |p| p.set_string(k(), s(&a[2]))),
            "newWithInt" => built(&a[0], |p| p.set_int(k(), i(&a[2]) as i32)),
            "newWithLong" => built(&a[0], |p| p.set_long(k(), i(&a[2]))),
            "newWithBoolean" => built(&a[0], |p| p.set_boolean(k(), a[2].as_bool().unwrap())),
            "newWithDouble" => built(&a[0], |p| p.set_double(k(), d(&a[2]))),
            "newWithStringList" => built(&a[0], |p| {
                p.set_string_list(
                    k(),
                    &a[2].as_array().unwrap().iter().map(|v| s(v).to_string()).collect::<Vec<_>>(),
                )
            }),
            "newWithPayload" => built(&a[0], |p| {
                p.payload = Some(Payload { payload_size: i(&a[1]) });
                p.payload_transfer_info.insert("port".into(), json!(i(&a[2]) as i32));
            }),
            _ => return None,
        })
    });
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|x| s(x).to_string()).collect()
}

/// Two characters per byte, read as the recording's Kotlin did: signed, so "-1" is 0xff.
fn hex(v: &Value) -> Result<Vec<u8>, String> {
    let t = s(v);
    if !t.len().is_multiple_of(2) || !t.is_ascii() {
        return Err("not hex".into());
    }
    (0..t.len())
        .step_by(2)
        .map(|i| i16::from_str_radix(&t[i..i + 2], 16).map(|b| b as u8).map_err(|e| e.to_string()))
        .collect()
}

fn kde_key(hash: [u8; 32]) -> Value {
    json!(hash[..4].iter().map(|b| format!("{b:02X}")).collect::<String>())
}

#[test]
fn identity_cases() {
    use klink_protocol::identity::*;
    run("identity", |f, a| {
        let peer = || packet(a).map(|p| DeviceIdentity::from_identity_packet(&p));
        Some(match f {
            "filterDeviceName" => Ok(json!(filter_name(s(&a[0])))),
            "isValidDeviceId" => Ok(json!(valid_device_id(s(&a[0])))),
            "deviceTypeName" => Ok(json!(DeviceType::from_name(s(&a[0])).name())),
            // A line that is not a packet is not an identity.
            "acceptsIdentity" => {
                Ok(json!(packet(a).is_ok_and(|p| DeviceIdentity::is_valid_identity_packet(&p))))
            }
            "identityPacket" => wire(
                &DeviceIdentity {
                    id: s(&a[0]).into(),
                    name: s(&a[1]).into(),
                    device_type: DeviceType::from_name(s(&a[2])),
                    protocol_version: i(&a[3]) as i32,
                    incoming_capabilities: Some(strings(&a[4])),
                    outgoing_capabilities: Some(strings(&a[5])),
                }
                .to_identity_packet(),
            ),
            "peerName" => peer().map(|d| json!(d.name)),
            "peerType" => peer().map(|d| json!(d.device_type.name())),
            "peerProtocolVersion" => peer().map(|d| json!(d.protocol_version)),
            "peerIncomingCapabilities" => peer().map(|d| json!(d.incoming_capabilities)),
            // Recorded before KLINK's 6-digit key: compare the hash it comes from.
            "verificationKey" => {
                hex(&a[0]).and_then(|x| Ok(kde_key(verification_hash(&x, &hex(&a[1])?, Some(i(&a[2]))))))
            }
            "verificationKeyV7" => {
                hex(&a[0]).and_then(|x| Ok(kde_key(verification_hash(&x, &hex(&a[1])?, None))))
            }
            "pairTimestampAccepted" => Ok(json!(timestamp_accepted(i(&a[0]), i(&a[1])))),
            _ => return None,
        })
    });
}

#[test]
fn share_cases() {
    use klink_protocol::share::*;
    run("share", |f, a| {
        Some(match f {
            "validFileName" => Ok(json!(find_valid_non_existing_file_name(&strings(&a[1]), s(&a[0])))),
            "shareKind" => packet(a).map(|p| json!(received_kind(&p).name())),
            "receiveFileBatch" => packet(a).and_then(|mut p| {
                let joins = receive_file_batch(&mut p);
                Ok(json!([joins.to_string(), wire(&p)?]))
            }),
            _ => return None,
        })
    });
}

#[test]
fn sftp_cases() {
    use klink_protocol::sftp::*;
    run("sftp", |f, a| {
        // The recording only took absolute paths.
        let absolute = |dirs: &[String], p: &str| {
            if dirs.iter().map(String::as_str).chain([p]).all(|p| p.starts_with('/')) {
                Ok(())
            } else {
                Err("relative path".to_string())
            }
        };
        Some(match f {
            "wantsBrowsing" => packet(a).map(|p| json!(wants_browsing(&p))),
            "serverStoppedPacket" => wire(&server_stopped_packet()),
            "errorPacket" => wire(&error_packet(s(&a[0]))),
            "serverPacket" => match i32::try_from(i(&a[1])) {
                Ok(port) => {
                    wire(&server_packet(s(&a[0]), port, s(&a[2]), s(&a[3]), &strings(&a[4]), &strings(&a[5])))
                }
                Err(e) => Err(e.to_string()),
            },
            "passwordAccepted" => {
                Ok(json!(PasswordAuthenticator::new(s(&a[0])).authenticate(s(&a[1]), s(&a[2]))))
            }
            "storageDirsUnder" => {
                let dirs = strings(&a[0]);
                absolute(&dirs, s(&a[1])).map(|()| json!(storage_dirs_under(&dirs, s(&a[1]))))
            }
            "childrenTowardStorage" => {
                let dirs = strings(&a[0]);
                absolute(&dirs, s(&a[1])).map(|()| json!(children_toward_storage(&dirs, s(&a[1]))))
            }
            _ => return None,
        })
    });
}

/// Fields of the recording's JSON arguments, read as its Kotlin did: scalars as text, null as None.
fn field(o: &Value, k: &str) -> Result<Option<String>, String> {
    match o.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(t)) => Ok(Some(t.clone())),
        Some(v @ (Value::Number(_) | Value::Bool(_))) => Ok(Some(v.to_string())),
        Some(_) => Err(format!("{k} is not a scalar")),
    }
}
fn required(o: &Value, k: &str) -> Result<String, String> {
    field(o, k)?.ok_or_else(|| format!("{k} is missing"))
}
fn flag(o: &Value, k: &str) -> Result<bool, String> {
    let t = required(o, k)?;
    if t.eq_ignore_ascii_case("true") {
        Ok(true)
    } else if t.eq_ignore_ascii_case("false") {
        Ok(false)
    } else {
        Err(format!("{k} is not a boolean"))
    }
}
fn number(o: &Value, k: &str) -> Result<i32, String> {
    required(o, k)?.parse().map_err(|e: std::num::ParseIntError| e.to_string())
}
fn objects(v: &Value) -> Result<Vec<Value>, String> {
    let items: Value = serde_json::from_str(s(v)).map_err(|e| e.to_string())?;
    let items = items.as_array().ok_or("not an array")?.clone();
    if items.iter().all(Value::is_object) { Ok(items) } else { Err("not an object".into()) }
}
fn opt(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

#[test]
fn phone_cases() {
    use klink_protocol::phone::*;
    run("phone", |f, a| {
        Some(match f {
            "notificationCancelPacket" => wire(&cancel_packet(s(&a[0]))),
            "notificationPacket" => {
                // key, isUpdate, silent, flags, iconHash, actions, isClearable, appName, postTime,
                // blockContents, replyId, ticker, messages, isGroup, conversationTitle, title, text
                let only_alert_once = a[1] == true && i(&a[3]) & 0x8 != 0;
                if only_alert_once || !a[4].is_null() || a[9] == true || !a[12].is_null() {
                    return Some(Err(NOT_CARRIED_OVER.into()));
                }
                wire(&notification_packet(&Notification {
                    key: s(&a[0]).into(),
                    is_update: a[1] == true,
                    silent: a[2] == true,
                    actions: (!a[5].is_null()).then(|| strings(&a[5])),
                    is_clearable: a[6] == true,
                    app_name: s(&a[7]).into(),
                    post_time: i(&a[8]),
                    reply_id: opt(&a[10]),
                    ticker: s(&a[11]).into(),
                    title: opt(&a[15]),
                    text: opt(&a[16]),
                }))
            }
            "tickerText" => Ok(json!(ticker_text(a[0].as_str(), a[1].as_str(), a[2].as_str()))),
            "notificationReceived" => packet(a).map(|p| match request(&p) {
                Request::Action { key, action } => json!(["action", key, action]),
                Request::SendAll => json!(["request"]),
                Request::Cancel(id) => json!(["cancel", id]),
                Request::Reply { id, message } => json!(["reply", id, message]),
                Request::Nothing => json!([]),
            }),
            "notificationRequestPacket" => wire(&notification_request_packet()),
            "notificationShown" => packet(a).map(|p| match shown(&p) {
                None => json!([]),
                Some(n) => json!([n.app_name, n.ticker, n.silent.to_string(), n.tag, n.int_id.to_string()]),
            }),
            "telephonyRun" => objects(&a[0]).and_then(|events| {
                let mut t = Telephony::default();
                let mut sent = Vec::new();
                for o in &events {
                    let e = CallEvent {
                        state: field(o, "state")?,
                        has_number: flag(o, "hasNumber")?,
                        number: field(o, "number")?,
                        blocked: flag(o, "blocked")?,
                        contacts_allowed: flag(o, "contacts")?,
                        contact_name: field(o, "name")?,
                        thumbnail: field(o, "thumbnail")?,
                    };
                    for np in t.on_receive(&e) {
                        sent.push(wire(&np)?);
                    }
                }
                Ok(Value::Array(sent))
            }),
            "connectivityPacket" => objects(&a[0]).and_then(|items| {
                let mut states: Vec<(i32, SubscriptionState)> = Vec::new();
                for o in &items {
                    let sub = number(o, "sub")?;
                    let state = SubscriptionState {
                        signal_strength: number(o, "signalStrength")?,
                        network_type: required(o, "networkType")?,
                        is_off: flag(o, "isOff")?,
                        name: field(o, "name")?,
                        slot: number(o, "slot")?,
                    };
                    match states.iter_mut().find(|(k, _)| *k == sub) {
                        Some(slot) => slot.1 = state,
                        None => states.push((sub, state)),
                    }
                }
                wire(&connectivity_packet(&states))
            }),
            "connectivityFromPacket" => packet(a).and_then(|p| connectivity_from_packet(&p)).map(|l| {
                json!(l.into_iter().map(|(k, t, s)| format!("{k}\u{0}{t}\u{0}{s}")).collect::<Vec<_>>())
            }),
            "iconChecksum" | "notificationKey" | "notificationWanted" | "networkTypeToString" => {
                Err(NOT_CARRIED_OVER.into())
            }
            _ => return None,
        })
    });
}
