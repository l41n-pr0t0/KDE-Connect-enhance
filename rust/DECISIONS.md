# Decisions

ADRs for the KDE Connect Android to Rust port. Numbered in order, never renumbered.

## ADR-001: Shape is a Rust protocol core plus a Rust CLI client
Status: accepted (2026-12-18)
Context: `rust-anything analyze --whole-app --lang kotlin` on kdeconnect-android (211 Kotlin files,
25.9k lines) blocks 17 of 19 units on the Android framework (activities, services, intents,
Compose). Those have no Rust equivalent; replacing them is an application rewrite, not a port.
The protocol layer is plain logic and is what the desktop app also speaks.
Decision: port the protocol core (packets, identity, pairing, TLS, LAN discovery, plugin packet
logic) to Rust crates, and add a Rust command-line client that pairs with a real KDE Connect
desktop. The Android UI stays in Kotlin; it can call the core over JNI later.
Consequences: UI, notifications, SMS, SFTP over SAF and other Android-only plugins are out of
scope for now. Each ported unit is checked against the Kotlin original with rust-anything.

## ADR-002: Wave 1 scope
Status: accepted (2026-12-18)
Decision: wave 1 is NetworkPacket, identity, LAN discovery (UDP 1716), TLS pairing, and the
ping, battery and clipboard plugins.

## ADR-003: Equivalence bar is wire compatibility with protocol v8
Status: accepted (2026-12-18)
Decision: packet JSON must match what the Kotlin app produces byte for byte, except the `id`
field (a timestamp), which facades normalize to 0. Errors match by exception class
(rust-anything's default for Kotlin); messages are close but not compared.
Consequences: the port re-implements kotlinx.serialization's lenient corners (unquoted
literals, missing commas between object fields, number re-typing on output), not serde_json's
stricter behavior.

## ADR-004: Code lives in l41n-pr0t0/KDE-Connect-enhance
Status: accepted (2026-12-18)
Decision: the Kotlin reference sources, the recordings and the Rust crates live in this repo.

## ADR-005: Stop for review after each wave
Status: accepted (2026-12-18)

## ADR-006: Record Kotlin classes through data-only facades
Status: accepted (2026-12-18)
Context: rust-anything bridges top-level Kotlin functions with data arguments; `NetworkPacket`
is a class whose wire form is a String.
Decision: each class gets a facade file under `src/main/kotlin/org/kde/kdeconnect/api/` that
takes and returns wire JSON and calls the unchanged original. The facade is the recorded unit;
the Rust port implements the class and the facade on top of it.
Consequences: `gate`'s `size` check compares the port with the facade's line count, not the
class it really ports, so it reads high.

## ADR-007: A kotlinx-compatible JSON codec, `kdeconnect-json`, instead of serde_json
Status: accepted (2026-12-18)
Context: serde_json rejects or rewrites inputs kotlinx accepts (`{"k":abc}`, `{"a":1 "b":2}`,
quoted ids, `1e3` printed as `1000.0`, ULong literals, `4.9E-324`). No crate reproduces
kotlinx.serialization 1.13's lexer.
Decision: port `AbstractJsonLexer`, `StringJsonLexer`, `JsonTreeReader`, the
`SerializedPacket` decoder and `JsonElementSerializers` to `rust/kjson`, working on UTF-16 code
units like the original, plus Kotlin/JVM number conversions and `Double.toString`.
Consequences: a lone UTF-16 surrogate (`"\ud800"`) cannot live in a Rust `String`; the port reads
it as U+FFFD (3 recorded cases differ).
