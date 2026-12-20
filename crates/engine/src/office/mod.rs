//! Cosmetic Office / HQ (design §22.3): catalog hydration, unlock evaluation,
//! server-validated layout persistence, display slots linked to owned
//! inventory (auto-cleared when items leave), deterministic guestbook notes
//! and public views. Office has zero economic, MIB, tape or league effects.

mod ops;
mod state;
mod views;

pub use state::*;
pub use views::*;

pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}
