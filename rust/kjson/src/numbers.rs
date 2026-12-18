//! Kotlin/JVM number conversions: `String.toIntOrNull()`, `toLongOrNull()`,
//! `toULongOrNull()`, `toDoubleOrNull()` and `Double.toString()`.

/// The zero of every BMP decimal-digit run (Unicode 15, general category Nd): Kotlin's
/// `digitOf` is `Character.digit`, which accepts them all.
const DIGIT_ZEROS: [u16; 37] = [
    0x0030, 0x0660, 0x06F0, 0x07C0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0CE6,
    0x0D66, 0x0DE6, 0x0E50, 0x0ED0, 0x0F20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80,
    0x1A90, 0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0, 0xA9F0, 0xAA50, 0xABF0,
    0xFF10,
];

fn digit_of(c: u16) -> Option<u64> {
    DIGIT_ZEROS
        .iter()
        .find(|&&z| c >= z && c < z + 10)
        .map(|&z| u64::from(c - z))
}

/// Shared body of `toIntOrNull`/`toLongOrNull`: `limit` is the most negative value allowed
/// after the sign is applied, as in the Kotlin source.
fn to_signed(s: &str, min: i64, max: i64) -> Option<i64> {
    let units: Vec<u16> = s.encode_utf16().collect();
    let first = *units.first()?;
    let (start, negative) = if first < u16::from(b'0') {
        if units.len() == 1 {
            return None;
        }
        match first {
            0x2d => (1, true),
            0x2b => (1, false),
            _ => return None,
        }
    } else {
        (0, false)
    };
    let limit: i128 = if negative {
        i128::from(min)
    } else {
        -i128::from(max)
    };
    let mut result: i128 = 0;
    for &u in &units[start..] {
        let d = i128::from(digit_of(u)?);
        result = result * 10 - d;
        if result < limit {
            return None;
        }
    }
    let v = if negative { result } else { -result };
    i64::try_from(v).ok()
}

pub fn kotlin_to_int(s: &str) -> Option<i64> {
    to_signed(s, i64::from(i32::MIN), i64::from(i32::MAX))
}

pub fn kotlin_to_long(s: &str) -> Option<i64> {
    to_signed(s, i64::MIN, i64::MAX)
}

pub fn kotlin_to_ulong(s: &str) -> Option<u64> {
    let units: Vec<u16> = s.encode_utf16().collect();
    let first = *units.first()?;
    let start = if first < u16::from(b'0') {
        if units.len() == 1 || first != 0x2b {
            return None;
        }
        1
    } else {
        0
    };
    let mut result: u64 = 0;
    for &u in &units[start..] {
        result = result.checked_mul(10)?.checked_add(digit_of(u)?)?;
    }
    Some(result)
}

/// `String.toDoubleOrNull()` on the JVM: Java's `Double.valueOf` grammar, then `parseDouble`.
pub fn kotlin_to_double(s: &str) -> Option<f64> {
    let t = s.trim_matches(|c: char| (c as u32) <= 0x20);
    let b = t.as_bytes();
    if !t.is_ascii() || b.is_empty() {
        return None;
    }
    let (negative, body) = match b[0] {
        b'-' => (true, &t[1..]),
        b'+' => (false, &t[1..]),
        _ => (false, t),
    };
    let sign = if negative { -1.0 } else { 1.0 };
    // recorded-literal: Java's `Double.valueOf` grammar names the special values.
    match body {
        "NaN" => return Some(f64::NAN),
        "Infinity" => return Some(sign * f64::INFINITY),
        _ => {}
    }
    let body = body.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(body);
    let v = if body.len() > 2 && (body.starts_with("0x") || body.starts_with("0X")) {
        parse_hex(&body[2..])?
    } else {
        parse_decimal(body)?
    };
    Some(sign * v)
}

fn digits(s: &str) -> usize {
    s.bytes().take_while(u8::is_ascii_digit).count()
}

fn parse_decimal(s: &str) -> Option<f64> {
    let int_len = digits(s);
    let (int_part, rest) = s.split_at(int_len);
    let (frac, rest) = match rest.strip_prefix('.') {
        Some(r) => {
            let n = digits(r);
            (&r[..n], &r[n..])
        }
        None => ("", rest),
    };
    if int_part.is_empty() && frac.is_empty() {
        return None;
    }
    let exp = if rest.is_empty() {
        "0"
    } else {
        let r = rest.strip_prefix(['e', 'E'])?;
        let digits_part = r.strip_prefix(['+', '-']).unwrap_or(r);
        if digits_part.is_empty() || digits(digits_part) != digits_part.len() {
            return None;
        }
        r
    };
    let int_part = if int_part.is_empty() { "0" } else { int_part };
    let frac = if frac.is_empty() { "0" } else { frac };
    // A huge exponent is still a valid literal: clamp it so Rust parses it as 0 or infinity.
    let exp: String = match exp.parse::<i64>() {
        Ok(e) => e.clamp(-100_000, 100_000).to_string(),
        Err(_) if exp.starts_with('-') => "-100000".into(),
        Err(_) => "100000".into(),
    };
    format!("{int_part}.{frac}e{exp}").parse().ok()
}

fn parse_hex(s: &str) -> Option<f64> {
    let p = s.find(['p', 'P'])?;
    let (mant, exp) = (&s[..p], &s[p + 1..]);
    let exp_digits = exp.strip_prefix(['+', '-']).unwrap_or(exp);
    if exp_digits.is_empty() || !exp_digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (int_part, frac) = match mant.split_once('.') {
        Some((i, f)) => (i, f),
        None => (mant, ""),
    };
    if !int_part.bytes().all(|c| c.is_ascii_hexdigit())
        || !frac.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    if int_part.is_empty() && frac.is_empty() {
        return None;
    }
    let mut value: u128 = 0;
    let mut shift: i64 = 0;
    let mut sticky = false;
    for (i, c) in int_part.bytes().chain(frac.bytes()).enumerate() {
        let d = u128::from((c as char).to_digit(16)?);
        if value >> 120 == 0 {
            value = value * 16 + d;
            if i >= int_part.len() {
                shift -= 4;
            }
        } else {
            sticky |= d != 0;
            if i < int_part.len() {
                shift += 4;
            }
        }
    }
    let value = value | u128::from(sticky);
    let e: i64 = exp.parse().unwrap_or(if exp.starts_with('-') {
        -100_000
    } else {
        100_000
    });
    let total = (e.clamp(-100_000, 100_000) + shift) as i32;
    Some(scale2(value as f64, total))
}

fn scale2(mut v: f64, mut e: i32) -> f64 {
    while e > 1000 {
        v *= 2f64.powi(1000);
        e -= 1000;
    }
    while e < -1000 {
        v *= 2f64.powi(-1000);
        e += 1000;
    }
    v * 2f64.powi(e)
}

/// `Double.toString()` on JDK 19+ (shortest decimal that round-trips, at least two digits
/// when one would do; plain notation for 1e-3 <= |v| < 1e7).
pub fn java_double_to_string(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        // recorded-literal: `Double.toString` spells infinities this way.
        return format!("{}Infinity", if v > 0.0 { "" } else { "-" });
    }
    if v == 0.0 {
        return if v.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    let sign = if v < 0.0 { "-" } else { "" };
    let a = v.abs();
    let (mut digits, mut exp) = split_sci(&format!("{a:e}"));
    if digits.len() == 1 {
        let two = format!("{a:.1e}");
        if two.parse::<f64>() == Ok(a) {
            let (d2, e2) = split_sci(&two);
            digits = d2;
            exp = e2;
        }
    }
    let trimmed = digits.trim_end_matches('0');
    let digits = if trimmed.is_empty() { "0" } else { trimmed };
    if (-3..7).contains(&exp) {
        if exp >= 0 {
            let int_len = exp as usize + 1;
            let mut int_part: String = digits.chars().take(int_len).collect();
            while int_part.len() < int_len {
                int_part.push('0');
            }
            let frac = if digits.len() > int_len {
                &digits[int_len..]
            } else {
                "0"
            };
            format!("{sign}{int_part}.{frac}")
        } else {
            let zeros = "0".repeat((-exp - 1) as usize);
            format!("{sign}0.{zeros}{digits}")
        }
    } else {
        let frac = if digits.len() > 1 { &digits[1..] } else { "0" };
        format!("{sign}{}.{frac}E{exp}", &digits[..1])
    }
}

fn split_sci(s: &str) -> (String, i32) {
    let (m, e) = s.split_once('e').unwrap_or((s, "0"));
    (m.replace('.', ""), e.parse().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_formatting() {
        for (v, s) in [
            (1.0, "1.0"),
            (0.1, "0.1"),
            (1e21, "1.0E21"),
            (1e-7, "1.0E-7"),
            (123456789.125, "1.23456789125E8"),
            (5e-324, "4.9E-324"),
            (100.0, "100.0"),
            (1e7, "1.0E7"),
            (2.5e-5, "2.5E-5"),
            (0.001, "0.001"),
            (-1.9, "-1.9"),
            (1000.0, "1000.0"),
        ] {
            assert_eq!(java_double_to_string(v), s);
        }
    }

    #[test]
    fn kotlin_parsing() {
        assert_eq!(kotlin_to_int("+5"), Some(5));
        assert_eq!(kotlin_to_int("2147483648"), None);
        assert_eq!(kotlin_to_int("-2147483648"), Some(-2147483648));
        assert_eq!(kotlin_to_int("\u{0663}"), Some(3));
        assert_eq!(
            kotlin_to_ulong("9223372036854775808"),
            Some(9223372036854775808)
        );
        assert_eq!(kotlin_to_double(" 3.9 "), Some(3.9));
        assert_eq!(kotlin_to_double("1e3"), Some(1000.0));
        assert_eq!(kotlin_to_double("1."), Some(1.0));
        assert_eq!(kotlin_to_double(".5f"), Some(0.5));
        assert_eq!(kotlin_to_double("0x1.8p1"), Some(3.0));
        assert_eq!(kotlin_to_double("12abc"), None);
        assert_eq!(kotlin_to_double("inf"), None);
        assert!(kotlin_to_double("-NaN").unwrap().is_nan());
    }
}
