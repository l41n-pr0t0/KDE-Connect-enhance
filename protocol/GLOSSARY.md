# Glossary

| Original term | Meaning | Rust name |
| --- | --- | --- |
| NetworkPacket | One protocol message: type, JSON body, optional payload | `NetworkPacket` (protocol/api-rs) |
| SerializedPacket | The on-the-wire JSON of a packet: id, type, body, payloadSize, payloadTransferInfo | `kdeconnect_json::WirePacket` |
| body | The packet's JSON object of fields | `NetworkPacket::body` (`kdeconnect_json::Map`) |
| Payload | Bytes sent after a packet over a separate TLS socket | `Payload` |
| payloadTransferInfo | Where to fetch the payload (`{"port": n}`) | `payload_transfer_info` |
| JsonElement / JsonLiteral / JsonNull | kotlinx JSON tree values; a literal keeps its text as read | `kdeconnect_json::Value` |
| identity packet | `kdeconnect.identity`: deviceId, deviceName, deviceType, protocolVersion, capabilities | (wave 1) |
| pair packet | `kdeconnect.pair`: pair true/false, timestamp | (wave 1) |
