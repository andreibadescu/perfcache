//! Deterministic keys, values and a Zipf key distribution.

/// A Zipf distribution over `0..keys`, sampled by binary search over the CDF.
pub(crate) struct Zipf {
    cumulative: Vec<f64>,
}

impl Zipf {
    pub(crate) fn new(keys: u64, s: f64) -> Self {
        let mut total = 0.0;
        let cumulative = (1..=keys)
            .map(|rank| {
                total += 1.0 / (rank as f64).powf(s);
                total
            })
            .collect();
        Self { cumulative }
    }

    /// Maps a uniform `u` in `[0, 1)` to a key. Low keys are the most popular.
    pub(crate) fn key(&self, u: f64) -> u64 {
        let total = self.cumulative.last().copied().unwrap_or(0.0);
        self.cumulative.partition_point(|&c| c < u * total) as u64
    }
}

/// A small, fast pseudo-random generator (xorshift64*), seeded per task.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A uniform float in `[0, 1)`.
    pub(crate) fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

pub(crate) fn key_name(key: u64) -> Vec<u8> {
    format!("key:{key}").into_bytes()
}

/// A value of 100 to 1,000 bytes, its length fixed by the key.
pub(crate) fn value(key: u64, version: u64) -> Vec<u8> {
    let len = 100 + (key.wrapping_mul(2_654_435_761) % 901) as usize;
    let mut value = vec![b'v'; len];
    value[..8].copy_from_slice(&version.to_le_bytes());
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zipf_favours_low_keys() {
        let zipf = Zipf::new(1_000, 0.99);
        let mut rng = Rng::new(1);
        let mut counts = [0u32; 1_000];
        for _ in 0..100_000 {
            counts[usize::try_from(zipf.key(rng.unit())).unwrap()] += 1;
        }
        assert!(counts[0] > counts[10] && counts[10] > counts[500]);
        assert!(counts[0] > 10_000, "top key {}", counts[0]);
        assert!(counts.iter().all(|&c| c < 100_000));
    }

    #[test]
    fn values_have_bounded_deterministic_lengths() {
        for key in 0..10_000 {
            let len = value(key, 1).len();
            assert!((100..=1_000).contains(&len));
            assert_eq!(len, value(key, 2).len());
        }
    }
}
