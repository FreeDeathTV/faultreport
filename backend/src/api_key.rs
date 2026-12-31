use rand::{distributions::Alphanumeric, rngs::OsRng, Rng};
use sha2::{Digest, Sha256};

/// `frp_` followed by 32 random base62 characters (about 190 bits).
pub fn generate_api_key() -> String {
    let random: String = OsRng
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect();
    format!("frp_{random}")
}

/// Keys are long and random, so an unsalted hash is safe to look up directly.
/// Keys made by older versions have a salt.
pub fn hash_api_key(key: &str, salt: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(key.as_bytes());
    hasher.update(salt.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_well_formed_and_unique() {
        let key = generate_api_key();
        assert!(key.starts_with("frp_"));
        assert_eq!(key.len(), 36);
        assert_ne!(key, generate_api_key());
    }

    #[test]
    fn hash_depends_on_key_and_salt() {
        assert_eq!(hash_api_key("k", "s"), hash_api_key("k", "s"));
        assert_ne!(hash_api_key("k", "s"), hash_api_key("k", "t"));
        assert_ne!(hash_api_key("k", "s"), hash_api_key("j", "s"));
    }
}
