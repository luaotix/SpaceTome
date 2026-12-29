//! Portable SpaceMonitor contracts. No window handles, clocks or database access.
#![forbid(unsafe_code)]

pub mod apps;
pub mod book;
pub mod config;

/// Group the integer part of an already rounded display number. Never used for storage.
pub fn grouped(value: impl ToString) -> String {
    let mut text = value.to_string();
    let mut at = text.bytes().take_while(u8::is_ascii_digit).count();
    while at > 3 {
        at -= 3;
        text.insert(at, ',');
    }
    text
}

#[test]
fn grouping_preserves_fractional_digits() {
    assert_eq!(grouped(999), "999");
    assert_eq!(grouped(1000), "1,000");
    assert_eq!(grouped("1234567.00"), "1,234,567.00");
    assert_eq!(grouped(u64::MAX), "18,446,744,073,709,551,615");
}
