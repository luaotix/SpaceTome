//! Human-readable quantities only. Never pass identifiers, editable text,
//! dates, paths, clipboard content or serialized values through this layer.

/// Group the integer part after rounding. Preserve sign and fractional
/// precision. Callers may pass numbers directly or a pre-rounded decimal.
pub fn grouped(value: impl ToString) -> String {
    let raw = value.to_string();
    let sign = usize::from(raw.starts_with(['-', '+']));
    let (integer, fraction) = raw[sign..].split_once('.').unwrap_or((&raw[sign..], ""));
    if integer.len() <= 3
        || !integer.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return raw;
    }
    let first = (integer.len() - 1) % 3 + 1;
    let mut out = String::with_capacity(raw.len() + (integer.len() - 1) / 3);
    out.push_str(&raw[..sign + first]);
    for i in (first..integer.len()).step_by(3) {
        out.push(',');
        out.push_str(&integer[i..i + 3]);
    }
    out.push_str(&raw[sign + integer.len()..]);
    out
}

/// Base-1024 size label for local data and clipboard previews.
pub fn binary_size(bytes: i64) -> String {
    let (power, unit, precision) = if bytes < 1024 {
        return format!("{} B", grouped(bytes));
    } else if bytes < 1024 * 1024 {
        (10, "KiB", 1)
    } else if bytes < 1024 * 1024 * 1024 {
        (20, "MiB", 1)
    } else {
        (30, "GiB", 2)
    };
    let value = bytes as f64 / (1u64 << power) as f64;
    format!("{} {unit}", grouped(format_args!("{value:.precision$}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grouping_preserves_sign_fraction_and_full_precision() {
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(-1080), "-1,080");
        assert_eq!(grouped(1234567.5), "1,234,567.5");
        assert_eq!(grouped("+1234567.00"), "+1,234,567.00");
        assert_eq!(grouped(u64::MAX), "18,446,744,073,709,551,615");
        assert_eq!(grouped(i64::MIN), "-9,223,372,036,854,775,808");
        assert_eq!(grouped("1,234.00"), "1,234.00");
        assert_eq!(grouped("2027年1月1日"), "2027年1月1日");
        assert_eq!(grouped("192.168.0.100"), "192.168.0.100");
        assert_eq!(grouped("1234正文"), "1234正文");
        assert_eq!(binary_size(1000), "1,000 B");
        assert_eq!(binary_size(1024 * 1000), "1,000.0 KiB");
        assert_eq!(binary_size(1 << 30), "1.00 GiB");
    }
}
