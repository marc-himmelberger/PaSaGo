//! Unguessable secrets for join links and participant sessions.

/// 128 random bits as 32 hex characters.
///
/// # Panics
/// If the operating system has no randomness source, which the server cannot do without.
#[must_use]
pub fn random_hex() -> String {
    use std::fmt::Write;
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).expect("the operating system provides randomness");
    bytes.iter().fold(String::with_capacity(32), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[cfg(test)]
mod tests {
    use super::random_hex;

    #[test]
    fn tokens_are_32_hex_characters_and_differ() {
        let (a, b) = (random_hex(), random_hex());
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
