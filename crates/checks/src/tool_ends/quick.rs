//! Tables by a place in the code. Every node of a large repository is asked about many times, and
//! the hashing of the standard library, made for keys that a stranger picks, takes a good part of
//! the whole time there.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use crate::client_server::syntax::At;

/// What is known of each place. It is never gone through, so its order says nothing.
pub(super) type ByPlace<T> = HashMap<At, T, BuildHasherDefault<Quick>>;

/// Mixes the two numbers of a place.
#[derive(Default)]
pub(super) struct Quick(u64);

/// An odd number with its bits well spread: 2^64 through the golden ratio.
const SPREAD: u64 = 0x9e37_79b9_7f4a_7c15;

impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_u32(u32::from(*byte));
        }
    }

    fn write_u32(&mut self, number: u32) {
        self.0 = (self.0.rotate_left(32) ^ u64::from(number)).wrapping_mul(SPREAD);
    }

    fn finish(&self) -> u64 {
        // The table picks by the low bits and by the high ones.
        self.0 ^ (self.0 >> 32)
    }
}
