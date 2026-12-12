//! Byte lengths of keys and values, used to weigh cache entries.

use std::sync::Arc;

/// The length in bytes that a key or value contributes to an entry's weight.
///
/// An entry weighs its key's and value's lengths plus a fixed per-entry overhead
/// for the cache's own bookkeeping. Implement this for your own types, typically
/// as the length of the data they hold.
pub trait Weigh {
    /// Returns the length in bytes.
    fn weigh(&self) -> usize;
}

impl Weigh for str {
    fn weigh(&self) -> usize {
        self.len()
    }
}

impl Weigh for [u8] {
    fn weigh(&self) -> usize {
        self.len()
    }
}

impl Weigh for String {
    fn weigh(&self) -> usize {
        self.len()
    }
}

impl Weigh for Vec<u8> {
    fn weigh(&self) -> usize {
        self.len()
    }
}

impl<T: Weigh + ?Sized> Weigh for Box<T> {
    fn weigh(&self) -> usize {
        (**self).weigh()
    }
}

impl<T: Weigh + ?Sized> Weigh for Arc<T> {
    fn weigh(&self) -> usize {
        (**self).weigh()
    }
}

macro_rules! weigh_by_size {
    ($($ty:ty),*) => {
        $(impl Weigh for $ty {
            fn weigh(&self) -> usize {
                size_of::<$ty>()
            }
        })*
    };
}

weigh_by_size!(
    bool, char, u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weighs_by_length() {
        assert_eq!("abc".weigh(), 3);
        assert_eq!(String::from("abcd").weigh(), 4);
        assert_eq!(vec![0u8; 10].weigh(), 10);
        assert_eq!(Arc::<str>::from("xy").weigh(), 2);
        assert_eq!(Box::<[u8]>::from(&[1u8, 2, 3][..]).weigh(), 3);
        assert_eq!(7u64.weigh(), 8);
    }
}
