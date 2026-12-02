const GIB: u64 = 1 << 30;

const SUFFIXES: [(&str, u64); 11] = [
    ("Ki", 1 << 10),
    ("Mi", 1 << 20),
    ("Gi", GIB),
    ("Ti", 1 << 40),
    ("Pi", 1 << 50),
    ("k", 1_000),
    ("K", 1_000),
    ("M", 1_000_000),
    ("G", 1_000_000_000),
    ("T", 1_000_000_000_000),
    ("P", 1_000_000_000_000_000),
];

pub(super) fn parse_bytes(quantity: &str) -> Option<u64> {
    let (digits, unit) = SUFFIXES
        .iter()
        .find_map(|(suffix, unit)| quantity.strip_suffix(suffix).map(|digits| (digits, *unit)))
        .unwrap_or((quantity, 1));
    digits.parse::<u64>().ok()?.checked_mul(unit)
}

pub(super) fn whole_gigabytes(bytes: u64) -> u64 {
    bytes.div_ceil(GIB)
}

pub(super) fn quantity_of(gigabytes: u32) -> String {
    format!("{gigabytes}Gi")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_binary_and_decimal_quantities() {
        assert_eq!(parse_bytes("50Gi"), Some(50 * GIB));
        assert_eq!(parse_bytes("2Ti"), Some(2 << 40));
        assert_eq!(parse_bytes("500M"), Some(500_000_000));
        assert_eq!(parse_bytes("1024"), Some(1024));
        assert_eq!(parse_bytes("lots"), None);
        assert_eq!(whole_gigabytes(50 * GIB), 50);
        assert_eq!(whole_gigabytes(50 * GIB + 1), 51);
    }
}
