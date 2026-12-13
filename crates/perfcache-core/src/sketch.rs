//! Frequency estimation for `TinyLFU` admission.
//!
//! [`FrequencySketch`] estimates how often a key was seen recently. It combines a
//! count-min sketch of 4-bit counters with a doorkeeper Bloom filter that absorbs
//! each key's first access, and it halves every counter after a fixed number of
//! accesses so that old popularity fades.

/// Largest value [`FrequencySketch::frequency`] returns: a saturated counter plus
/// the doorkeeper bit.
pub const MAX_FREQUENCY: u8 = 16;

/// Capacities above this are clamped, which bounds the table at 512 MiB.
const MAX_CAPACITY: usize = 1 << 26;
/// Accesses between halvings, per unit of capacity.
const SAMPLE_FACTOR: u64 = 10;
/// Doorkeeper bits per unit of capacity.
const DOORKEEPER_BITS_PER_ENTRY: usize = 32;

const COUNTER_MAX: u64 = 0xF;
const HALVE_MASK: u64 = 0x7777_7777_7777_7777;
const ROW_SEEDS: [u64; 4] = [
    0x9E37_79B9_7F4A_7C15,
    0xC2B2_AE3D_27D4_EB4F,
    0x1656_67B1_9E37_79F9,
    0x27D4_EB2F_1656_67C5,
];
const DOORKEEPER_SEEDS: [u64; 2] = [0x8538_ECB5_BD45_6EA3, 0xD6E8_FEB8_6659_FD93];

/// Approximate, aging access counts for 64-bit key hashes.
///
/// Estimates never fall below the true count since the last halving (up to
/// [`MAX_FREQUENCY`]), but collisions can raise them. Memory is fixed at creation:
/// 8 bytes of counters and 4 bytes of doorkeeper per unit of capacity, rounded up
/// to a power of two.
#[derive(Debug, Clone)]
pub struct FrequencySketch {
    /// Each word holds sixteen 4-bit counters. Row `i` of a key uses counter
    /// `start + i` of its own word, where `start` is 0, 4, 8 or 12.
    table: Box<[u64]>,
    table_mask: u64,
    doorkeeper: Doorkeeper,
    capacity: usize,
    additions: u64,
    sample_size: u64,
}

impl FrequencySketch {
    /// Bytes allocated per unit of capacity, before rounding up to a power of two.
    pub const BYTES_PER_ENTRY: usize = 8 + DOORKEEPER_BITS_PER_ENTRY / 8;

    /// Creates a sketch sized for about `capacity` cached entries.
    ///
    /// Counters halve after `10 * capacity` accesses. A capacity of 0 is treated as 1.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = clamp_capacity(capacity);
        let words = capacity.next_power_of_two();
        Self {
            table: vec![0; words].into_boxed_slice(),
            table_mask: words as u64 - 1,
            doorkeeper: Doorkeeper::new(words * DOORKEEPER_BITS_PER_ENTRY),
            capacity,
            additions: 0,
            sample_size: SAMPLE_FACTOR * capacity as u64,
        }
    }

    /// Returns the number of entries the sketch is sized for, after clamping.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns the bytes allocated for counters and the doorkeeper.
    #[must_use]
    pub fn allocation_size(&self) -> usize {
        (self.table.len() + self.doorkeeper.bits.len()) * size_of::<u64>()
    }

    /// Returns what the sketch would allocate after `ensure_capacity(entries)`.
    #[must_use]
    pub fn allocation_for(&self, entries: usize) -> usize {
        if entries > self.capacity && self.capacity < MAX_CAPACITY {
            let words = clamp_capacity(entries).next_power_of_two();
            (words + (words * DOORKEEPER_BITS_PER_ENTRY).div_ceil(64)) * size_of::<u64>()
        } else {
            self.allocation_size()
        }
    }

    /// Grows the sketch to at least `entries`, rounded up to a power of two.
    ///
    /// Growing keeps every estimate. Smaller values do nothing.
    pub fn ensure_capacity(&mut self, entries: usize) {
        if entries > self.capacity && self.capacity < MAX_CAPACITY {
            let mut grown = Self::new(clamp_capacity(entries).next_power_of_two());
            // Indexes are masked hashes, so under the larger mask a key lands on
            // its old index plus a multiple of the old length. Copying the old words
            // into every copy keeps each key's counters and doorkeeper bits.
            for (i, word) in grown.table.iter_mut().enumerate() {
                *word = self.table[i % self.table.len()];
            }
            for (i, word) in grown.doorkeeper.bits.iter_mut().enumerate() {
                *word = self.doorkeeper.bits[i % self.doorkeeper.bits.len()];
            }
            grown.additions = self.additions;
            *self = grown;
        }
    }

    /// Records one access to the key with this hash.
    ///
    /// The first access only sets the doorkeeper. Later accesses also raise the
    /// key's counters, which saturate at 15.
    pub fn increment(&mut self, hash: u64) {
        let hash = spread(hash);
        if self.doorkeeper.insert(hash) {
            let start = start_slot(hash);
            for row in 0..ROW_SEEDS.len() {
                self.increment_at(self.index_of(hash, row), start + row);
            }
        }
        self.additions += 1;
        if self.additions >= self.sample_size {
            self.halve();
        }
    }

    /// Returns the estimated recent access count of the key with this hash, from 0
    /// to [`MAX_FREQUENCY`].
    #[must_use]
    pub fn frequency(&self, hash: u64) -> u8 {
        let hash = spread(hash);
        let start = start_slot(hash);
        let count = (0..ROW_SEEDS.len())
            .map(|row| self.count_at(self.index_of(hash, row), start + row))
            .min()
            .unwrap_or(0);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a 4-bit counter fits in a u8"
        )]
        let count = count as u8;
        count + u8::from(self.doorkeeper.contains(hash))
    }

    /// Halves every counter, clears the doorkeeper and halves the access count.
    fn halve(&mut self) {
        for word in &mut self.table {
            *word = (*word >> 1) & HALVE_MASK;
        }
        self.doorkeeper.clear();
        self.additions /= 2;
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the mask keeps the value below the table length, a usize"
    )]
    fn index_of(&self, hash: u64, row: usize) -> usize {
        (mix(hash ^ ROW_SEEDS[row]) & self.table_mask) as usize
    }

    fn increment_at(&mut self, index: usize, slot: usize) {
        let shift = slot * 4;
        if (self.table[index] >> shift) & COUNTER_MAX != COUNTER_MAX {
            self.table[index] += 1 << shift;
        }
    }

    fn count_at(&self, index: usize, slot: usize) -> u64 {
        (self.table[index] >> (slot * 4)) & COUNTER_MAX
    }
}

/// A Bloom filter with two probes that remembers which keys were seen once.
#[derive(Debug, Clone)]
struct Doorkeeper {
    bits: Box<[u64]>,
    bit_mask: u64,
}

impl Doorkeeper {
    /// `bits` must be a power of two. Fewer than 64 are rounded up to 64.
    fn new(bits: usize) -> Self {
        let bits = bits.max(64);
        Self {
            bits: vec![0; bits / 64].into_boxed_slice(),
            bit_mask: bits as u64 - 1,
        }
    }

    /// Sets the key's bits and returns whether they were all set already.
    fn insert(&mut self, hash: u64) -> bool {
        let mut present = true;
        for seed in DOORKEEPER_SEEDS {
            let (word, bit) = self.probe(hash, seed);
            present &= self.bits[word] & bit != 0;
            self.bits[word] |= bit;
        }
        present
    }

    fn contains(&self, hash: u64) -> bool {
        DOORKEEPER_SEEDS.iter().all(|&seed| {
            let (word, bit) = self.probe(hash, seed);
            self.bits[word] & bit != 0
        })
    }

    fn clear(&mut self) {
        self.bits.fill(0);
    }

    fn probe(&self, hash: u64, seed: u64) -> (usize, u64) {
        let index = mix(hash ^ seed) & self.bit_mask;
        // The mask keeps the word index below the slice length, which is a usize.
        ((index >> 6) as usize, 1 << (index & 63))
    }
}

fn clamp_capacity(capacity: usize) -> usize {
    capacity.clamp(1, MAX_CAPACITY)
}

/// Two bits pick one of four groups of four counters in a word.
#[expect(clippy::cast_possible_truncation, reason = "the value is at most 12")]
fn start_slot(hash: u64) -> usize {
    ((hash & 3) << 2) as usize
}

/// The splitmix64 finaliser. Callers' hashes may be weak, so every index is mixed.
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn spread(hash: u64) -> u64 {
    mix(hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn incremented(sketch: &mut FrequencySketch, hash: u64, times: usize) {
        for _ in 0..times {
            sketch.increment(hash);
        }
    }

    #[test]
    fn unseen_key_has_zero_frequency() {
        let sketch = FrequencySketch::new(1024);
        assert_eq!(sketch.frequency(42), 0);
    }

    #[test]
    fn first_access_sets_only_the_doorkeeper() {
        let mut sketch = FrequencySketch::new(1024);
        sketch.increment(42);
        assert_eq!(sketch.frequency(42), 1);
        assert!(sketch.table.iter().all(|&word| word == 0));
    }

    #[test]
    fn counts_each_access_until_saturation() {
        let mut sketch = FrequencySketch::new(1024);
        for expected in 1..=u32::from(MAX_FREQUENCY) + 4 {
            sketch.increment(7);
            let want = expected.min(u32::from(MAX_FREQUENCY));
            assert_eq!(
                u32::from(sketch.frequency(7)),
                want,
                "after {expected} accesses"
            );
        }
    }

    #[test]
    fn saturated_counter_does_not_spill_into_neighbours() {
        let mut sketch = FrequencySketch::new(16);
        for _ in 0..40 {
            sketch.increment_at(3, 5);
        }
        assert_eq!(sketch.table[3], 0xF << 20);
        assert!(
            sketch
                .table
                .iter()
                .enumerate()
                .all(|(i, &w)| i == 3 || w == 0)
        );
    }

    #[test]
    fn never_underestimates_before_halving() {
        let mut sketch = FrequencySketch::new(1024);
        let counts: Vec<(u64, usize)> = (0..300u64).map(|k| (k, (k % 18) as usize + 1)).collect();
        let total: usize = counts.iter().map(|&(_, n)| n).sum();
        assert!(
            (total as u64) < sketch.sample_size,
            "test must not trigger halving"
        );
        for &(key, n) in &counts {
            incremented(&mut sketch, key, n);
        }
        for &(key, n) in &counts {
            let want = n.min(usize::from(MAX_FREQUENCY));
            assert!(
                usize::from(sketch.frequency(key)) >= want,
                "key {key}: want at least {want}"
            );
        }
    }

    #[test]
    fn hot_keys_rank_above_cold_keys() {
        let mut sketch = FrequencySketch::new(512);
        let hot = 0..50u64;
        let cold = 1_000..3_000u64;
        for key in hot.clone() {
            incremented(&mut sketch, key, 10);
        }
        for key in cold.clone() {
            sketch.increment(key);
        }
        assert!(hot.into_iter().all(|key| sketch.frequency(key) >= 10));
        let cold_total: u32 = cold
            .clone()
            .map(|key| u32::from(sketch.frequency(key)))
            .sum();
        let cold_mean = f64::from(cold_total) / f64::from(u32::try_from(cold.count()).unwrap());
        assert!(cold_mean < 1.5, "mean cold frequency {cold_mean}");
    }

    #[test]
    fn halving_halves_counts_and_clears_the_doorkeeper() {
        let mut sketch = FrequencySketch::new(1024);
        incremented(&mut sketch, 9, 9);
        assert_eq!(sketch.frequency(9), 9);
        sketch.halve();
        assert_eq!(sketch.frequency(9), 4);
        assert_eq!(sketch.additions, 4);
        assert!(sketch.doorkeeper.bits.iter().all(|&word| word == 0));
    }

    #[test]
    fn halving_keeps_counters_independent() {
        let mut sketch = FrequencySketch::new(16);
        sketch.table[0] = u64::MAX;
        sketch.table[1] = 0x1111_1111_1111_1111;
        sketch.table[2] = 0xF0F0_F0F0_F0F0_F0F0;
        sketch.halve();
        assert_eq!(sketch.table[0], 0x7777_7777_7777_7777);
        assert_eq!(sketch.table[1], 0);
        assert_eq!(sketch.table[2], 0x7070_7070_7070_7070);
    }

    #[test]
    fn halving_happens_after_ten_accesses_per_entry() {
        let mut sketch = FrequencySketch::new(64);
        assert_eq!(sketch.sample_size, 640);
        incremented(&mut sketch, 1, 20);
        assert_eq!(sketch.frequency(1), MAX_FREQUENCY);
        for key in 2..=620 {
            sketch.increment(key);
        }
        assert_eq!(sketch.additions, 639);
        assert_eq!(sketch.frequency(1), MAX_FREQUENCY);
        sketch.increment(10_000);
        assert_eq!(sketch.additions, 320);
        // All four counters were saturated at 15, so collisions cannot change the result.
        assert_eq!(sketch.frequency(1), 7);
    }

    #[test]
    fn old_popularity_fades_behind_new_popularity() {
        let mut sketch = FrequencySketch::new(64);
        incremented(&mut sketch, 1, 20);
        for round in 0..2_000u64 {
            sketch.increment(2);
            sketch.increment(100_000 + round);
        }
        assert!(
            sketch.frequency(1) < 2,
            "old key kept {}",
            sketch.frequency(1)
        );
        assert!(
            sketch.frequency(2) >= 7,
            "new key only {}",
            sketch.frequency(2)
        );
    }

    #[test]
    fn zero_capacity_still_counts() {
        let mut sketch = FrequencySketch::new(0);
        assert_eq!(sketch.table.len(), 1);
        assert_eq!(sketch.doorkeeper.bits.len(), 1);
        assert_eq!(sketch.sample_size, 10);
        incremented(&mut sketch, 5, 3);
        assert_eq!(sketch.frequency(5), 3);
    }

    #[test]
    fn growing_resizes_and_keeps_estimates() {
        let mut sketch = FrequencySketch::new(16);
        incremented(&mut sketch, 3, 5);
        sketch.ensure_capacity(16);
        assert_eq!(sketch.frequency(3), 5);
        sketch.ensure_capacity(17);
        assert_eq!(sketch.capacity(), 32);
        assert_eq!(sketch.table.len(), 32);
        assert_eq!(sketch.sample_size, 320);
        assert_eq!(sketch.frequency(3), 5);
    }

    #[test]
    fn sizes_round_up_and_clamp() {
        let sketch = FrequencySketch::new(1000);
        assert_eq!(sketch.table.len(), 1024);
        assert_eq!(
            sketch.doorkeeper.bits.len() * 64,
            1024 * DOORKEEPER_BITS_PER_ENTRY
        );
        assert_eq!(sketch.sample_size, 10_000);
        assert_eq!(
            sketch.allocation_size(),
            1024 * FrequencySketch::BYTES_PER_ENTRY
        );
        assert_eq!(clamp_capacity(usize::MAX), MAX_CAPACITY);
    }

    #[test]
    fn growing_keeps_every_estimate() {
        let mut sketch = FrequencySketch::new(64);
        for hash in 0..200u64 {
            for _ in 0..(hash % 7) {
                sketch.increment(hash.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            }
        }
        let before: Vec<u8> = (0..200u64)
            .map(|h| sketch.frequency(h.wrapping_mul(0x9E37_79B9_7F4A_7C15)))
            .collect();
        sketch.ensure_capacity(1_000);
        assert!(sketch.capacity() >= 1_000);
        let after: Vec<u8> = (0..200u64)
            .map(|h| sketch.frequency(h.wrapping_mul(0x9E37_79B9_7F4A_7C15)))
            .collect();
        assert_eq!(after, before);
    }
}
