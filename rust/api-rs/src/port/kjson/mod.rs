//! `kdeconnect-json`: a JSON reader and writer that behaves like the kotlinx.serialization configuration
//! KDE Connect Android uses (`JsonHelper.json`: ignoreUnknownKeys, encodeDefaults,
//! maxNestingDepth = 64), plus the Kotlin/JVM number conversions the app relies on.
//!
//! Ported from kotlinx-serialization-json 1.13.0 (`AbstractJsonLexer`, `StringJsonLexer`,
//! `JsonTreeReader`, `StreamingJsonDecoder`, `JsonElementSerializers`) so packets parse,
//! fail and print exactly as the Kotlin app does. The source works on UTF-16 code units
//! and so does this lexer, which keeps every offset and lookahead the same.

mod lexer;
mod numbers;

pub use numbers::{
    java_double_to_string, kotlin_to_double, kotlin_to_int, kotlin_to_long, kotlin_to_ulong,
};

use lexer::{
    Lexer, TC_BEGIN_LIST, TC_BEGIN_OBJ, TC_COMMA, TC_END_LIST, TC_END_OBJ, TC_OTHER, TC_STRING,
};

/// A failure with the JVM exception class the original throws, e.g. `JsonDecodingException`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub class: &'static str,
    pub message: String,
}

impl Error {
    pub fn new(class: &'static str, message: impl Into<String>) -> Self {
        Error {
            class,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.qualified_class(), self.message)
    }
}

impl Error {
    /// True for `SerializationException` and its subclasses, which callers often catch.
    pub fn is_serialization_exception(&self) -> bool {
        matches!(
            self.class,
            "SerializationException"
                | "JsonDecodingException"
                | "JsonEncodingException"
                | "MissingFieldException"
        )
    }

    /// The JVM class name the original throws, for bindings that rethrow it there.
    pub fn qualified_class(&self) -> &'static str {
        match self.class {
            "JsonDecodingException" => "kotlinx.serialization.json.JsonDecodingException",
            "JsonEncodingException" => "kotlinx.serialization.json.JsonEncodingException",
            "MissingFieldException" => "kotlinx.serialization.MissingFieldException",
            "SerializationException" => "kotlinx.serialization.SerializationException",
            other => other,
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// kotlinx `JsonElement`. Objects keep insertion order; a repeated key keeps its first
/// position and its last value, as `LinkedHashMap.put` does.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    /// `JsonLiteral`: the literal text as read (`1e3` stays `1e3`), and whether it was quoted.
    Literal {
        content: String,
        is_string: bool,
    },
    Object(Map),
    Array(Vec<Value>),
}

/// An insertion-ordered map with `LinkedHashMap` semantics.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Map(Vec<(String, Value)>);

impl Map {
    pub fn new() -> Self {
        Map(Vec::new())
    }
    pub fn insert(&mut self, key: String, value: Value) {
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => self.0.push((key, value)),
        }
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn remove(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.0.iter().map(|(k, v)| (k, v))
    }
}

impl Value {
    pub fn string(s: impl Into<String>) -> Value {
        Value::Literal {
            content: s.into(),
            is_string: true,
        }
    }
    /// `JsonPrimitive(Number)` / `JsonPrimitive(Boolean)`: the value's `toString()`, unquoted.
    pub fn raw(s: impl Into<String>) -> Value {
        Value::Literal {
            content: s.into(),
            is_string: false,
        }
    }
    pub fn int(v: i64) -> Value {
        Value::raw(v.to_string())
    }
    pub fn double(v: f64) -> Value {
        Value::raw(java_double_to_string(v))
    }
    pub fn boolean(v: bool) -> Value {
        Value::raw(if v { "true" } else { "false" })
    }

    /// `JsonElement.toString()`: literals as read, strings quoted.
    pub fn to_kotlin_string(&self) -> String {
        let mut out = String::new();
        self.append_to(&mut out);
        out
    }

    fn append_to(&self, out: &mut String) {
        match self {
            Value::Null => out.push_str("null"),
            Value::Literal {
                content,
                is_string: true,
            } => print_quoted(out, content),
            Value::Literal { content, .. } => out.push_str(content),
            Value::Object(map) => {
                out.push('{');
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    print_quoted(out, k);
                    out.push(':');
                    v.append_to(out);
                }
                out.push('}');
            }
            Value::Array(items) => {
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    v.append_to(out);
                }
                out.push(']');
            }
        }
    }
}

/// `printQuoted`: escapes `"`, `\` and U+0000..U+001F only.
pub fn print_quoted(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Writes a `JsonElement` the way the streaming encoder does (`JsonElementSerializer`):
/// unquoted literals are re-typed as Long, ULong, Double or Boolean before printing.
pub fn encode_value(out: &mut String, value: &Value) -> Result<()> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Literal {
            content,
            is_string: true,
        } => print_quoted(out, content),
        Value::Literal { content, .. } => {
            if let Some(v) = kotlin_to_long(content) {
                out.push_str(&v.to_string());
            } else if let Some(v) = kotlin_to_ulong(content) {
                out.push_str(&v.to_string());
            } else if let Some(v) = kotlin_to_double(content) {
                if !v.is_finite() {
                    return Err(Error::new(
                        "JsonEncodingException",
                        format!(
                            "Unexpected special floating-point value {}. By default, non-finite floating point values are prohibited because they do not conform JSON specification.",
                            java_double_to_string(v)
                        ),
                    ));
                }
                out.push_str(&java_double_to_string(v));
            } else if content == "true" || content == "false" {
                // stdlib `toBooleanStrictOrNull()`: case-sensitive, unlike the getters.
                out.push_str(content);
            } else {
                print_quoted(out, content);
            }
        }
        Value::Object(map) => encode_map(out, map)?,
        Value::Array(items) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                encode_value(out, v)?;
            }
            out.push(']');
        }
    }
    Ok(())
}

pub fn encode_map(out: &mut String, map: &Map) -> Result<()> {
    out.push('{');
    for (i, (k, v)) in map.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        print_quoted(out, k);
        out.push(':');
        encode_value(out, v)?;
    }
    out.push('}');
    Ok(())
}

/// Kotlin `String.equals(other, ignoreCase = true)`: per UTF-16 unit, equal after
/// `uppercaseChar()`, or after `uppercaseChar().lowercaseChar()`.
pub fn kotlin_eq_ignore_case(a: &str, b: &str) -> bool {
    let a: Vec<u16> = a.encode_utf16().collect();
    let b: Vec<u16> = b.encode_utf16().collect();
    a.len() == b.len()
        && a.iter().zip(&b).all(|(&x, &y)| {
            if x == y {
                return true;
            }
            let (ux, uy) = (upper_unit(x), upper_unit(y));
            ux == uy || lower_unit(ux) == lower_unit(uy)
        })
}

fn single(c: u16, f: impl Fn(char) -> Option<char>) -> u16 {
    char::from_u32(u32::from(c))
        .and_then(f)
        .and_then(|m| u16::try_from(u32::from(m)).ok())
        .unwrap_or(c)
}

fn upper_unit(c: u16) -> u16 {
    single(c, |ch| {
        let mut it = ch.to_uppercase();
        match (it.next(), it.next()) {
            (Some(m), None) => Some(m),
            _ => None,
        }
    })
}

fn lower_unit(c: u16) -> u16 {
    single(c, |ch| {
        let mut it = ch.to_lowercase();
        match (it.next(), it.next()) {
            (Some(m), None) => Some(m),
            _ => None,
        }
    })
}

/// Kotlin `Char.isWhitespace()`: Java `isWhitespace` or `isSpaceChar` (Zs, Zl, Zp, and
/// U+0009..U+000D, U+001C..U+001F).
pub fn kotlin_is_whitespace(c: u16) -> bool {
    let Some(ch) = char::from_u32(u32::from(c)) else {
        return false;
    };
    matches!(
        ch,
        '\t'..='\r'
            | '\u{1c}'..=' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

/// Kotlin `String.trim()` over UTF-16 units.
pub fn kotlin_trim(s: &[u16]) -> &[u16] {
    let start = s
        .iter()
        .position(|&c| !kotlin_is_whitespace(c))
        .unwrap_or(s.len());
    let end = s
        .iter()
        .rposition(|&c| !kotlin_is_whitespace(c))
        .map_or(start, |i| i + 1);
    &s[start..end]
}

/// Kotlin `String.isBlank()`.
pub fn kotlin_is_blank(s: &str) -> bool {
    s.encode_utf16().all(kotlin_is_whitespace)
}

/// The fields of KDE Connect's on-the-wire packet (`NetworkPacket.SerializedPacket`).
#[derive(Debug, Clone, PartialEq)]
pub struct WirePacket {
    pub id: i64,
    pub r#type: String,
    pub body: Map,
    pub payload_size: Option<i64>,
    pub payload_transfer_info: Option<Map>,
}

/// `json.decodeFromString<SerializedPacket>(s)`.
pub fn decode_packet(source: &str) -> Result<WirePacket> {
    let mut lx = Lexer::new(source);
    // beginStructure(OBJ): path depth 0.
    lx.consume_next_token_char('{')?;
    lx.check_leading_comma()?;
    let mut id = 0i64;
    let mut ty: Option<String> = None;
    let mut body: Option<Map> = None;
    let mut payload_size: Option<i64> = None;
    let mut transfer: Option<Map> = None;
    loop {
        // decodeObjectIndex
        let mut has_comma = lx.try_consume_comma();
        let mut index = None;
        while lx.can_consume_value() {
            has_comma = false;
            let key = lx.consume_key_string()?;
            lx.consume_next_token_char(':')?;
            index = match key.as_str() {
                "id" => Some(0),
                "type" => Some(1),
                "body" => Some(2),
                "payloadSize" => Some(3),
                "payloadTransferInfo" => Some(4),
                _ => None,
            };
            if index.is_some() {
                break;
            }
            lx.skip_element()?;
            has_comma = lx.try_consume_comma();
        }
        let Some(index) = index else {
            if has_comma {
                return Err(lx.invalid_trailing_comma("object"));
            }
            break;
        };
        match index {
            0 => id = lx.consume_numeric_literal()?,
            1 => ty = Some(lx.consume_string()?),
            2 => body = Some(decode_map(&mut lx)?),
            3 => {
                payload_size = if lx.try_consume_null() {
                    None
                } else {
                    Some(lx.consume_numeric_literal()?)
                }
            }
            _ => {
                transfer = if lx.try_consume_null() {
                    None
                } else {
                    Some(decode_map(&mut lx)?)
                }
            }
        }
    }
    // endStructure
    if lx.try_consume_comma() {
        return Err(lx.invalid_trailing_comma(""));
    }
    lx.consume_next_token_char('}')?;
    let missing: Vec<&str> = [("type", ty.is_none()), ("body", body.is_none())]
        .into_iter()
        .filter_map(|(n, m)| m.then_some(n))
        .collect();
    if !missing.is_empty() {
        let message = if missing.len() == 1 {
            format!(
                "Field '{}' is required for type with serial name 'org.kde.kdeconnect.NetworkPacket.SerializedPacket', but it was missing at path: $",
                missing[0]
            )
        } else {
            format!(
                "Fields [{}] are required for type with serial name 'org.kde.kdeconnect.NetworkPacket.SerializedPacket', but they were missing at path: $",
                missing.join(", ")
            )
        };
        return Err(Error::new("MissingFieldException", message));
    }
    lx.expect_eof()?;
    Ok(WirePacket {
        id,
        r#type: ty.unwrap_or_default(),
        body: body.unwrap_or_default(),
        payload_size,
        payload_transfer_info: transfer,
    })
}

/// `MapSerializer(String.serializer(), JsonElementSerializer)` in a streaming decoder (MAP mode).
fn decode_map(lx: &mut Lexer) -> Result<Map> {
    lx.consume_next_token_char('{')?;
    lx.check_leading_comma()?;
    let mut map = Map::new();
    let mut first = true;
    loop {
        let has_comma = if first { false } else { lx.try_consume_comma() };
        if !lx.can_consume_value() {
            if has_comma {
                return Err(lx.invalid_trailing_comma("object"));
            }
            break;
        }
        if first {
            lx.require(!has_comma, "Unexpected leading comma")?;
        } else {
            lx.require(has_comma, "Expected comma after the key-value pair")?;
        }
        let key = lx.consume_string()?;
        lx.consume_next_token_char(':')?;
        if !lx.can_consume_value() {
            let index = if first { 0 } else { map_index(&map) };
            return Err(Error::new(
                "IllegalArgumentException",
                format!(
                    "Value must follow key in a map, index for key: {index}, returned index for value: -1"
                ),
            ));
        }
        // The path holds the map (depth 1) and its current key (depth 2).
        let value = read_tree(lx, 2)?;
        map.insert(key, value);
        first = false;
    }
    if lx.try_consume_comma() {
        return Err(lx.invalid_trailing_comma(""));
    }
    lx.consume_next_token_char('}')?;
    Ok(map)
}

fn map_index(map: &Map) -> usize {
    map.0.len() * 2
}

const MAX_NESTING_DEPTH: usize = 64;

fn too_nested() -> Error {
    Error::new(
        "JsonDecodingException",
        "Json input is too nested and may be impossible to parse without stack overflow.\nCurrent nesting limit is 64. To adjust it, use 'maxNestingDepth' in 'Json {}' builder.",
    )
}

/// `Json.parseToJsonElement(source)`: one element, then the end of the input.
pub fn parse_to_json_element(source: &str) -> Result<Value> {
    let mut lx = Lexer::new(source);
    let value = read_tree(&mut lx, 0)?;
    lx.expect_eof()?;
    Ok(value)
}

/// `JsonPrimitive.int`/`.long`: `consumeNumericLiteralFully` on the content, failures as
/// `NumberFormatException`.
pub fn primitive_to_long(content: &str) -> std::result::Result<i64, Error> {
    let mut lx = Lexer::new(content);
    let nfe = |e: Error| Error::new("NumberFormatException", e.message);
    let v = lx.consume_numeric_literal().map_err(nfe)?;
    lx.expect_eof().map_err(nfe)?;
    Ok(v)
}

/// `JsonTreeReader.read()`, starting at the path's depth.
fn read_tree(lx: &mut Lexer, depth: usize) -> Result<Value> {
    match lx.peek_next_token() {
        TC_STRING => {
            let s = lx.consume_string()?;
            Ok(Value::Literal {
                content: s,
                is_string: true,
            })
        }
        TC_OTHER => {
            let s = lx.consume_string_lenient()?;
            Ok(if s == "null" {
                Value::Null
            } else {
                Value::Literal {
                    content: s,
                    is_string: false,
                }
            })
        }
        TC_BEGIN_OBJ => {
            if depth + 1 >= MAX_NESTING_DEPTH {
                return Err(too_nested());
            }
            read_object(lx, depth + 1)
        }
        TC_BEGIN_LIST => {
            if depth + 1 >= MAX_NESTING_DEPTH {
                return Err(too_nested());
            }
            read_array(lx, depth + 1)
        }
        token => Err(lx.fail_here(format!(
            "Cannot read Json element because of unexpected {}",
            lexer::token_description(token)
        ))),
    }
}

fn read_object(lx: &mut Lexer, depth: usize) -> Result<Value> {
    let mut last = lx.consume_next_token_expect(TC_BEGIN_OBJ)?;
    if lx.peek_next_token() == TC_COMMA {
        return Err(lx.fail_here("Unexpected leading comma".into()));
    }
    let mut map = Map::new();
    while lx.can_consume_value() {
        let key = lx.consume_string()?;
        lx.consume_next_token_expect(lexer::TC_COLON)?;
        let element = read_tree(lx, depth)?;
        map.insert(key, element);
        last = lx.consume_next_token();
        match last {
            TC_COMMA => {}
            TC_END_OBJ => break,
            _ => return Err(lx.fail_here("Expected end of the object or comma".into())),
        }
    }
    if last == TC_BEGIN_OBJ {
        lx.consume_next_token_expect(TC_END_OBJ)?;
    } else if last == TC_COMMA {
        return Err(lx.invalid_trailing_comma("object"));
    }
    Ok(Value::Object(map))
}

fn read_array(lx: &mut Lexer, depth: usize) -> Result<Value> {
    let mut last = lx.consume_next_token();
    if lx.peek_next_token() == TC_COMMA {
        return Err(lx.fail_here("Unexpected leading comma".into()));
    }
    let mut items = Vec::new();
    while lx.can_consume_value() {
        items.push(read_tree(lx, depth)?);
        last = lx.consume_next_token();
        if last != TC_COMMA {
            lx.require(last == TC_END_LIST, "Expected end of the array or comma")?;
            break;
        }
    }
    if last == TC_BEGIN_LIST {
        lx.consume_next_token_expect(TC_END_LIST)?;
    } else if last == TC_COMMA {
        return Err(lx.invalid_trailing_comma("array"));
    }
    Ok(Value::Array(items))
}

/// `json.encodeToString(SerializedPacket(...))`, without the trailing newline.
pub fn encode_packet(p: &WirePacket) -> Result<String> {
    let mut out = String::with_capacity(64);
    out.push_str("{\"id\":");
    out.push_str(&p.id.to_string());
    out.push_str(",\"type\":");
    print_quoted(&mut out, &p.r#type);
    out.push_str(",\"body\":");
    encode_map(&mut out, &p.body)?;
    if let Some(size) = p.payload_size {
        out.push_str(",\"payloadSize\":");
        out.push_str(&size.to_string());
    }
    if let Some(info) = &p.payload_transfer_info {
        out.push_str(",\"payloadTransferInfo\":");
        encode_map(&mut out, info)?;
    }
    out.push('}');
    Ok(out)
}
