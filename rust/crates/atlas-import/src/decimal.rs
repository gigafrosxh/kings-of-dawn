//! Exact decimal text to scaled integer conversion (no floating point).

/// Converts a JSON number to `value * 10^6`, rounded half away from zero.
/// Returns `None` for malformed text, too many digits or `i32` overflow.
pub fn to_micro(text: &str) -> Option<i32> {
    scaled(text, 6).and_then(|v| i32::try_from(v).ok())
}

/// Converts a JSON number that must be an integer (e.g. a year).
pub fn to_int(text: &str) -> Option<i32> {
    let micro = scaled(text, 6)?;
    if micro % 1_000_000 != 0 {
        return None;
    }
    i32::try_from(micro / 1_000_000).ok()
}

fn scaled(text: &str, places: i32) -> Option<i128> {
    let (neg, rest) = match text.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, text),
    };
    let (mantissa, exp) = match rest.find(['e', 'E']) {
        Some(i) => (&rest[..i], rest[i + 1..].parse::<i32>().ok()?),
        None => (rest, 0),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if int.is_empty()
        || !int.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let digits = format!("{int}{frac}");
    let digits = digits.trim_start_matches('0');
    if digits.len() > 36 {
        return None;
    }
    let d: i128 = if digits.is_empty() {
        0
    } else {
        digits.parse().ok()?
    };
    // value = d * 10^(exp - frac.len()); result = value * 10^places.
    let shift = exp
        .checked_sub(i32::try_from(frac.len()).ok()?)?
        .checked_add(places)?;
    let v = if shift >= 0 {
        d.checked_mul(10i128.checked_pow(u32::try_from(shift).ok()?)?)?
    } else {
        let div_exp = u32::try_from(-shift).ok()?;
        match 10i128.checked_pow(div_exp) {
            Some(div) => {
                let (q, r) = (d / div, d % div);
                if r * 2 >= div { q + 1 } else { q }
            }
            None => 0, // more than 38 places below the unit: rounds to zero
        }
    };
    Some(if neg { -v } else { v })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_rounding_half_away_from_zero() {
        assert_eq!(to_micro("12.3456785"), Some(12_345_679));
        assert_eq!(to_micro("-12.3456785"), Some(-12_345_679));
        assert_eq!(to_micro("12.3456784999"), Some(12_345_678));
        assert_eq!(to_micro("0.0000005"), Some(1));
        assert_eq!(to_micro("0.0000004"), Some(0));
        assert_eq!(to_micro("180"), Some(180_000_000));
        assert_eq!(to_micro("-179.999999"), Some(-179_999_999));
    }

    #[test]
    fn exponents() {
        assert_eq!(to_micro("1.5e2"), Some(150_000_000));
        assert_eq!(to_micro("15E-1"), Some(1_500_000));
        assert_eq!(to_micro("1e-7"), Some(0));
        assert_eq!(to_micro("5e-7"), Some(1));
        assert_eq!(to_micro("1e-60"), Some(0));
    }

    #[test]
    fn integers_and_errors() {
        assert_eq!(to_int("-3400"), Some(-3400));
        assert_eq!(to_int("2024.0"), Some(2024));
        assert_eq!(to_int("1e3"), Some(1000));
        assert_eq!(to_int("10.5"), None);
        assert_eq!(to_micro("3000"), None, "i32 overflow");
        assert_eq!(to_micro("abc"), None);
        assert_eq!(to_micro(".5"), None);
        assert_eq!(to_micro("1e999999999999"), None);
    }
}
