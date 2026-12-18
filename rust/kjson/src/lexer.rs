//! `AbstractJsonLexer` + `StringJsonLexer` from kotlinx-serialization-json 1.13.0, over UTF-16.
//! `pos` mirrors `currentPosition`, which the original sets to -1 after some EOF paths.

use crate::Error;

pub const TC_OTHER: u8 = 0;
pub const TC_STRING: u8 = 1;
pub const TC_STRING_ESC: u8 = 2;
pub const TC_WHITESPACE: u8 = 3;
pub const TC_COMMA: u8 = 4;
pub const TC_COLON: u8 = 5;
pub const TC_BEGIN_OBJ: u8 = 6;
pub const TC_END_OBJ: u8 = 7;
pub const TC_BEGIN_LIST: u8 = 8;
pub const TC_END_LIST: u8 = 9;
pub const TC_EOF: u8 = 10;
pub const TC_INVALID: u8 = 127;

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;

pub fn char_to_token_class(c: u16) -> u8 {
    if c >= 0x7e {
        return TC_OTHER;
    }
    match c as u8 {
        b'\t' | b'\n' | b'\r' | b' ' => TC_WHITESPACE,
        b',' => TC_COMMA,
        b':' => TC_COLON,
        b'{' => TC_BEGIN_OBJ,
        b'}' => TC_END_OBJ,
        b'[' => TC_BEGIN_LIST,
        b']' => TC_END_LIST,
        b'"' => TC_STRING,
        b'\\' => TC_STRING_ESC,
        0..=0x20 => TC_INVALID,
        _ => TC_OTHER,
    }
}

pub fn token_description(token: u8) -> &'static str {
    match token {
        TC_STRING => "quotation mark '\"'",
        TC_STRING_ESC => "string escape sequence '\\'",
        TC_COMMA => "comma ','",
        TC_COLON => "colon ':'",
        TC_BEGIN_OBJ => "start of the object '{'",
        TC_END_OBJ => "end of the object '}'",
        TC_BEGIN_LIST => "start of the array '['",
        TC_END_LIST => "end of the array ']'",
        TC_EOF => "end of the input",
        TC_INVALID => "invalid token",
        _ => "valid token",
    }
}

fn is_ws(c: u16) -> bool {
    matches!(c, 0x20 | 0x0a | 0x0d | 0x09)
}

fn escape_to_char(c: u16) -> Option<u16> {
    match c {
        0x62 => Some(0x08),   // b
        0x74 => Some(0x09),   // t
        0x6e => Some(0x0a),   // n
        0x66 => Some(0x0c),   // f
        0x72 => Some(0x0d),   // r
        0x2f => Some(0x2f),   // /
        QUOTE => Some(QUOTE), // "
        BACKSLASH => Some(BACKSLASH),
        _ => None,
    }
}

pub struct Lexer {
    src: Vec<u16>,
    pub pos: isize,
}

impl Lexer {
    pub fn new(source: &str) -> Self {
        Lexer {
            src: source.encode_utf16().collect(),
            pos: 0,
        }
    }

    fn len(&self) -> isize {
        self.src.len() as isize
    }

    fn at(&self, i: isize) -> u16 {
        self.src[i as usize]
    }

    fn text(&self, from: isize, to: isize) -> String {
        String::from_utf16_lossy(&self.src[from as usize..to as usize])
    }

    fn prefetch(&self, p: isize) -> isize {
        if p < self.len() { p } else { -1 }
    }

    pub fn fail_at(&self, message: String, _position: isize) -> Error {
        Error::new("JsonDecodingException", message)
    }

    pub fn fail_here(&self, message: String) -> Error {
        self.fail_at(message, self.pos)
    }

    pub fn require(&self, cond: bool, message: &str) -> Result<(), Error> {
        if cond {
            Ok(())
        } else {
            Err(self.fail_here(message.to_string()))
        }
    }

    pub fn invalid_trailing_comma(&self, entity: &str) -> Error {
        self.fail_here(format!("Trailing comma before the end of JSON {entity}"))
    }

    fn fail_token(&self, expected: u8, was_consumed: bool) -> Error {
        let position = if was_consumed && self.pos > 0 {
            self.pos - 1
        } else {
            self.pos
        };
        let s = if self.pos == self.len() || position < 0 {
            "EOF".to_string()
        } else {
            String::from_utf16_lossy(&[self.at(position)])
        };
        self.fail_at(
            format!(
                "Expected {}, but had '{s}' instead",
                token_description(expected)
            ),
            position,
        )
    }

    pub fn consume_next_token(&mut self) -> u8 {
        let mut cpos = self.pos;
        while cpos != -1 && cpos < self.len() {
            let c = self.at(cpos);
            cpos += 1;
            if is_ws(c) {
                continue;
            }
            self.pos = cpos;
            return char_to_token_class(c);
        }
        self.pos = self.len();
        TC_EOF
    }

    pub fn consume_next_token_expect(&mut self, expected: u8) -> Result<u8, Error> {
        let token = self.consume_next_token();
        if token != expected {
            return Err(self.fail_token(expected, true));
        }
        Ok(token)
    }

    pub fn consume_next_token_char(&mut self, expected: char) -> Result<(), Error> {
        let expected = expected as u16;
        if self.pos == -1 {
            return Err(self.unexpected_token(expected));
        }
        let mut cpos = self.pos;
        while cpos < self.len() {
            let c = self.at(cpos);
            cpos += 1;
            if is_ws(c) {
                continue;
            }
            self.pos = cpos;
            if c == expected {
                return Ok(());
            }
            return Err(self.unexpected_token(expected));
        }
        self.pos = -1;
        Err(self.unexpected_token(expected))
    }

    fn unexpected_token(&mut self, expected: u16) -> Error {
        if self.pos > 0 && expected == QUOTE {
            let snapshot = self.pos;
            self.pos -= 1;
            let literal = self.consume_string_lenient();
            self.pos = snapshot;
            match literal {
                Err(e) => return e,
                Ok(s) if s == "null" => {
                    return self.fail_at(
                        "Expected string literal but 'null' literal was found".into(),
                        self.pos - 1,
                    );
                }
                Ok(_) => {}
            }
        }
        self.fail_token(char_to_token_class(expected), true)
    }

    pub fn can_consume_value(&mut self) -> bool {
        let mut current = self.pos;
        if current == -1 {
            return false;
        }
        while current < self.len() {
            let c = self.at(current);
            if is_ws(c) {
                current += 1;
                continue;
            }
            self.pos = current;
            return !matches!(c, 0x7d | 0x5d | 0x3a | 0x2c); // } ] : ,
        }
        self.pos = current;
        false
    }

    pub fn skip_whitespaces(&mut self) -> isize {
        let mut current = self.pos;
        if current == -1 {
            return current;
        }
        while current < self.len() && is_ws(self.at(current)) {
            current += 1;
        }
        self.pos = current;
        current
    }

    pub fn try_consume_comma(&mut self) -> bool {
        let current = self.skip_whitespaces();
        if current >= self.len() || current == -1 {
            return false;
        }
        if self.at(current) == b',' as u16 {
            self.pos += 1;
            return true;
        }
        false
    }

    pub fn peek_next_token(&mut self) -> u8 {
        let mut cpos = self.pos;
        loop {
            cpos = self.prefetch(cpos);
            if cpos == -1 {
                break;
            }
            let ch = self.at(cpos);
            if is_ws(ch) {
                cpos += 1;
                continue;
            }
            self.pos = cpos;
            return char_to_token_class(ch);
        }
        self.pos = cpos;
        TC_EOF
    }

    pub fn check_leading_comma(&mut self) -> Result<(), Error> {
        if self.peek_next_token() == TC_COMMA {
            return Err(self.fail_here("Unexpected leading comma".into()));
        }
        Ok(())
    }

    pub fn try_consume_null(&mut self) -> bool {
        let mut current = self.skip_whitespaces();
        current = self.prefetch(current);
        let remaining = self.len() - current;
        if remaining < 4 || current == -1 {
            return false;
        }
        for (i, b) in b"null".iter().enumerate() {
            if self.at(current + i as isize) != u16::from(*b) {
                return false;
            }
        }
        if remaining > 4 && char_to_token_class(self.at(current + 4)) == TC_OTHER {
            return false;
        }
        self.pos = current + 4;
        true
    }

    pub fn consume_string(&mut self) -> Result<String, Error> {
        self.consume_key_string()
    }

    pub fn consume_key_string(&mut self) -> Result<String, Error> {
        self.consume_next_token_char('"')?;
        let current = self.pos;
        let closing = (current.max(0) as usize..self.src.len()).find(|&i| self.src[i] == QUOTE);
        let Some(closing) = closing.map(|c| c as isize) else {
            self.consume_string_lenient()?;
            return Err(self.fail_token(TC_STRING, false));
        };
        for i in current..closing {
            if self.at(i) == BACKSLASH {
                return self.consume_string_escaped(self.pos, i);
            }
        }
        self.pos = closing + 1;
        Ok(self.text(current, closing))
    }

    /// `consumeString(source, startPosition, current)`: a string with escapes.
    fn consume_string_escaped(&mut self, start: isize, current: isize) -> Result<String, Error> {
        let mut buf: Vec<u16> = Vec::new();
        let mut cur = current;
        let mut last = start;
        let mut c = self.at(cur);
        while c != QUOTE {
            if c == BACKSLASH {
                buf.extend_from_slice(&self.src[last as usize..cur as usize]);
                let next = self.append_esc(&mut buf, cur + 1)?;
                cur = self.prefetch(next);
                if cur == -1 {
                    return Err(self.fail_at("Unexpected EOF".into(), cur));
                }
                last = cur;
            } else {
                cur += 1;
                if cur >= self.len() {
                    buf.extend_from_slice(&self.src[last as usize..cur as usize]);
                    cur = self.prefetch(cur);
                    if cur == -1 {
                        return Err(self.fail_at("Unexpected EOF".into(), cur));
                    }
                    last = cur;
                }
            }
            c = self.at(cur);
        }
        buf.extend_from_slice(&self.src[last as usize..cur as usize]);
        self.pos = cur + 1;
        Ok(String::from_utf16_lossy(&buf))
    }

    fn append_esc(&mut self, buf: &mut Vec<u16>, start: isize) -> Result<isize, Error> {
        let mut p = self.prefetch(start);
        if p == -1 {
            return Err(self.fail_here("Expected escape sequence to continue, got EOF".into()));
        }
        let c = self.at(p);
        p += 1;
        if c == b'u' as u16 {
            return self.append_hex(buf, p);
        }
        match escape_to_char(c) {
            Some(e) => buf.push(e),
            None => {
                return Err(self.fail_here(format!(
                    "Invalid escaped char '{}'",
                    String::from_utf16_lossy(&[c])
                )));
            }
        }
        Ok(p)
    }

    fn append_hex(&mut self, buf: &mut Vec<u16>, start: isize) -> Result<isize, Error> {
        if start + 4 >= self.len() {
            self.pos = start;
            return Err(self.fail_here("Unexpected EOF during unicode escape".into()));
        }
        let mut v: u16 = 0;
        for i in 0..4 {
            let ch = self.at(start + i);
            let d = match ch {
                0x30..=0x39 => ch - 0x30,
                0x61..=0x66 => ch - 0x61 + 10,
                0x41..=0x46 => ch - 0x41 + 10,
                _ => {
                    return Err(self.fail_here(format!(
                        "Invalid toHexChar char '{}' in unicode escape",
                        String::from_utf16_lossy(&[ch])
                    )));
                }
            };
            v = (v << 4) + d;
        }
        buf.push(v);
        Ok(start + 4)
    }

    pub fn consume_string_lenient(&mut self) -> Result<String, Error> {
        let mut current = self.skip_whitespaces();
        if current >= self.len() || current == -1 {
            return Err(self.fail_at("EOF".into(), current));
        }
        let token = char_to_token_class(self.at(current));
        if token == TC_STRING {
            return self.consume_string();
        }
        if token != TC_OTHER {
            return Err(self.fail_here(format!(
                "Expected beginning of the string, but got {}",
                String::from_utf16_lossy(&[self.at(current)])
            )));
        }
        while current < self.len() && char_to_token_class(self.at(current)) == TC_OTHER {
            current += 1;
        }
        let result = self.text(self.pos, current);
        self.pos = current;
        Ok(result)
    }

    /// `skipElement(allowLenientStrings = false)`, for unknown keys.
    pub fn skip_element(&mut self) -> Result<(), Error> {
        let mut stack: Vec<u8> = Vec::new();
        let last = self.peek_next_token();
        if last != TC_BEGIN_LIST && last != TC_BEGIN_OBJ {
            self.consume_string_lenient()?;
            return Ok(());
        }
        loop {
            let last = self.peek_next_token();
            if last == TC_STRING {
                self.consume_key_string()?;
                continue;
            }
            match last {
                TC_BEGIN_LIST | TC_BEGIN_OBJ => stack.push(last),
                TC_END_LIST => {
                    if stack.last() != Some(&TC_BEGIN_LIST) {
                        return Err(self.fail_here("found ] instead of }".into()));
                    }
                    stack.pop();
                }
                TC_END_OBJ => {
                    if stack.last() != Some(&TC_BEGIN_OBJ) {
                        return Err(self.fail_here("found } instead of ]".into()));
                    }
                    stack.pop();
                }
                TC_EOF => {
                    return Err(self.fail_here(
                        "Unexpected end of input due to malformed JSON during ignoring unknown keys".into(),
                    ));
                }
                _ => {}
            }
            self.consume_next_token();
            if stack.is_empty() {
                return Ok(());
            }
        }
    }

    /// `consumeNumericLiteral()`: a Long, optionally quoted, with Kotlin's wrapping arithmetic.
    pub fn consume_numeric_literal(&mut self) -> Result<i64, Error> {
        let mut current = self.skip_whitespaces();
        current = self.prefetch(current);
        if current >= self.len() || current == -1 {
            return Err(self.fail_here("EOF".into()));
        }
        let has_quotation = if self.at(current) == QUOTE {
            current += 1;
            if current == self.len() {
                return Err(self.fail_here("EOF".into()));
            }
            true
        } else {
            false
        };
        let mut acc: i64 = 0;
        let mut exp_acc: i64 = 0;
        let mut is_negative = false;
        let mut exp_positive = false;
        let mut has_exponent = false;
        let start = current;
        while current != self.len() {
            let ch = self.at(current);
            if (ch == b'e' as u16 || ch == b'E' as u16) && !has_exponent {
                if current == start {
                    return Err(
                        self.fail_at("Unexpected symbol in numeric literal".into(), current)
                    );
                }
                exp_positive = true;
                has_exponent = true;
                current += 1;
                continue;
            }
            if ch == b'-' as u16 && has_exponent {
                if current == start {
                    return Err(
                        self.fail_at("Unexpected symbol '-' in numeric literal".into(), current)
                    );
                }
                exp_positive = false;
                current += 1;
                continue;
            }
            if ch == b'+' as u16 && has_exponent {
                if current == start {
                    return Err(
                        self.fail_at("Unexpected symbol '+' in numeric literal".into(), current)
                    );
                }
                exp_positive = true;
                current += 1;
                continue;
            }
            if ch == b'-' as u16 {
                if current != start {
                    return Err(
                        self.fail_at("Unexpected symbol '-' in numeric literal".into(), current)
                    );
                }
                is_negative = true;
                current += 1;
                continue;
            }
            if char_to_token_class(ch) != TC_OTHER {
                break;
            }
            current += 1;
            let digit = i64::from(ch) - i64::from(b'0');
            if !(0..=9).contains(&digit) {
                return Err(self.fail_at(
                    format!(
                        "Unexpected symbol '{}' in numeric literal",
                        String::from_utf16_lossy(&[ch])
                    ),
                    current - 1,
                ));
            }
            if has_exponent {
                exp_acc = exp_acc.wrapping_mul(10).wrapping_add(digit);
                continue;
            }
            acc = acc.wrapping_mul(10).wrapping_sub(digit);
            if acc > 0 {
                return Err(self.fail_here("Numeric value overflow".into()));
            }
        }
        let has_chars = current != start;
        if start == current || (is_negative && start == current - 1) {
            return Err(self.fail_at("Expected numeric literal".into(), current));
        }
        if has_quotation {
            if !has_chars {
                return Err(self.fail_here("EOF".into()));
            }
            if current >= self.len() {
                // `source[current]` past the end: the JVM throws here, not the lexer.
                return Err(Error::new(
                    "StringIndexOutOfBoundsException",
                    format!("Index {} out of bounds for length {}", current, self.len()),
                ));
            }
            if self.at(current) != QUOTE {
                return Err(self.fail_at("Expected closing quotation mark".into(), current));
            }
            current += 1;
        }
        self.pos = current;
        if has_exponent {
            let e = exp_acc as f64;
            let factor = if exp_positive {
                10f64.powf(e)
            } else {
                10f64.powf(-e)
            };
            let d = acc as f64 * factor;
            if d > i64::MAX as f64 || d < i64::MIN as f64 {
                return Err(self.fail_here("Numeric value overflow".into()));
            }
            if d.floor() != d {
                return Err(self.fail_here(format!("Can't convert {d} to Long")));
            }
            acc = d as i64;
        }
        if is_negative {
            Ok(acc)
        } else if acc != i64::MIN {
            Ok(-acc)
        } else {
            Err(self.fail_here("Numeric value overflow".into()))
        }
    }

    pub fn expect_eof(&mut self) -> Result<(), Error> {
        if self.consume_next_token() != TC_EOF {
            let c = String::from_utf16_lossy(&[self.at(self.pos - 1)]);
            return Err(self.fail_here(format!("Expected EOF after parsing, but had {c} instead")));
        }
        Ok(())
    }
}
