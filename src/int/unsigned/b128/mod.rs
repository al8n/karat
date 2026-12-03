//! Lower layer for `[u128; N]`: unsigned integers of `N` limbs of `B = 128` bits, least
//! significant first.
//!
//! No native integer has 256 bits, so `half_limbs!` computes two of the three functions that
//! `limb_layer!` takes from the 64-bit halves of a limb, the product and the division. The third,
//! the reciprocal below, is one of those divisions.

use super::{half_limbs::half_limbs, limb_layer::limb_layer};

half_limbs!(u128);

/// The reciprocal of `d`, whose top bit is set: `(2^256 - 1) / d - 2^128`, by one division of
/// `(!d, MAX)` by `d`.
#[inline]
const fn reciprocal(d: u128) -> u128 {
  div_rem_wide(!d, u128::MAX, d).0
}

limb_layer!(
  unsigned limb: u128,
  carrying_mul_add: carrying_mul_add,
  div_rem_wide: div_rem_wide,
  reciprocal: reciprocal
);

// Pins the derived step to 38 digits, the most that a `u128` holds, and the bound on the digits of
// a limb to 39. A smaller step or a larger bound would give the same results with more limb
// operations or more stack, so no test would notice it.
const _: () = assert!(
  MAX_STEP == 38
    && TEN_POW == 100_000_000_000_000_000_000_000_000_000_000_000_000
    && DIGITS_PER_LIMB == 39
);

#[cfg(test)]
mod tests;
