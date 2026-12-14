//! Key hashing and slots.
//!
//! Every key maps to one of [`SLOTS`] slots by `xxh3(key) mod 16384`. In v1 one
//! server owns every slot. Later versions can assign slot ranges to nodes without
//! changing how keys hash.

use twox_hash::XxHash3_64;

/// Number of slots keys are spread over.
pub const SLOTS: u16 = 16_384;

/// Returns the 64-bit xxh3 hash of a key, with seed 0.
#[must_use]
pub fn key_hash(key: &[u8]) -> u64 {
    XxHash3_64::oneshot(key)
}

/// Returns the 64-bit xxh3 hash of a key with a seed, for placement that clients
/// cannot predict.
#[must_use]
pub fn seeded_key_hash(seed: u64, key: &[u8]) -> u64 {
    XxHash3_64::oneshot_with_seed(seed, key)
}

/// Returns the key's slot, from 0 to `SLOTS - 1`.
#[must_use]
pub fn slot(key: &[u8]) -> u16 {
    slot_of_hash(key_hash(key))
}

/// Returns the slot for a hash from [`key_hash`].
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the remainder is below 16,384"
)]
pub fn slot_of_hash(hash: u64) -> u16 {
    (hash % u64::from(SLOTS)) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_reference_xxh3_values() {
        // Reference values from the xxHash specification test vectors (seed 0).
        assert_eq!(key_hash(b""), 0x2D06_8005_38D3_94C2);
        assert_eq!(key_hash(b"a"), 0xE6C6_32B6_1E96_4E1F);
    }

    #[test]
    fn slots_are_in_range_and_spread() {
        let mut used = vec![0u32; usize::from(SLOTS)];
        for i in 0..200_000u32 {
            let s = slot(format!("key:{i}").as_bytes());
            used[usize::from(s)] += 1;
        }
        let empty = used.iter().filter(|&&n| n == 0).count();
        let max = *used.iter().max().unwrap();
        assert!(empty < 10, "{empty} empty slots");
        assert!(max < 40, "busiest slot has {max} keys");
    }
}
