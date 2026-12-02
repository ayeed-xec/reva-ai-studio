const MEBIBYTE: u128 = 1 << 20;

const SUFFIXES: [(&str, u128); 12] = [
    ("Ki", 1 << 10),
    ("Mi", 1 << 20),
    ("Gi", 1 << 30),
    ("Ti", 1 << 40),
    ("Pi", 1 << 50),
    ("Ei", 1 << 60),
    ("k", 1_000),
    ("M", 1_000_000),
    ("G", 1_000_000_000),
    ("T", 1_000_000_000_000),
    ("P", 1_000_000_000_000_000),
    ("E", 1_000_000_000_000_000_000),
];

pub fn mebibytes(quantity: &str) -> Option<u32> {
    let (digits, multiplier) = SUFFIXES
        .iter()
        .find_map(|(suffix, multiplier)| {
            quantity
                .strip_suffix(suffix)
                .map(|digits| (digits, *multiplier))
        })
        .unwrap_or((quantity, 1));
    let bytes = whole(digits)?.checked_mul(multiplier)?;
    u32::try_from(bytes.div_ceil(MEBIBYTE)).ok()
}

pub fn count(quantity: &str) -> Option<u32> {
    whole(quantity).and_then(|value| u32::try_from(value).ok())
}

fn whole(digits: &str) -> Option<u128> {
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_and_decimal_memory_round_up_to_whole_mebibytes() {
        assert_eq!(mebibytes("8192Mi"), Some(8192));
        assert_eq!(mebibytes("48Gi"), Some(49_152));
        assert_eq!(mebibytes("1G"), Some(954));
        assert_eq!(mebibytes("1048577"), Some(2));
    }

    #[test]
    fn fractional_or_signed_memory_is_not_read() {
        assert_eq!(mebibytes("1.5Gi"), None);
        assert_eq!(mebibytes("-1Mi"), None);
        assert_eq!(mebibytes("Mi"), None);
    }

    #[test]
    fn device_counts_are_whole_numbers() {
        assert_eq!(count("4"), Some(4));
        assert_eq!(count("500m"), None);
    }
}
