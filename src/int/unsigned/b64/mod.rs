//! Lower layer for `[u64; N]`: unsigned integers of `N` limbs of `B = 64` bits, least significant
//! first.
//!
//! The functions mirror the native lower layer, generic over `N >= 1`: they have the same names
//! and contracts, except that some preconditions are weaker, as each function states. Where native
//! arithmetic would overflow on a violated precondition, they wrap modulo `2^(B * N)` and fail a
//! debug assertion.
//!
//! `limb_layer!` generates the layer from the three functions below, which compute in `u128`, the
//! reciprocal from a table and products, with no division.

use super::limb_layer::limb_layer;

/// `a * b + carry + add` as two limbs, the low one first. It is at most
/// `(2^64 - 1)^2 + 2 * (2^64 - 1) = 2^128 - 1`, so it does not overflow.
#[inline]
pub(crate) const fn carrying_mul_add(a: u64, b: u64, carry: u64, add: u64) -> (u64, u64) {
  let wide = a as u128 * b as u128 + carry as u128 + add as u128;
  (wide as u64, (wide >> 64) as u64)
}

/// Quotient and remainder of `high * 2^64 + low` by `divisor`. Requires `high < divisor`, so that
/// the quotient fits a limb. A zero divisor fails as native division does.
#[inline]
const fn div_rem_wide(high: u64, low: u64, divisor: u64) -> (u64, u64) {
  debug_assert!(
    divisor == 0 || high < divisor,
    "the quotient overflows a limb"
  );
  let wide = (high as u128) << 64 | low as u128;
  (
    (wide / divisor as u128) as u64,
    (wide % divisor as u128) as u64,
  )
}

/// `(2^19 - 3 * 2^8) / d9` for each `d9` from 256 to 511, the top nine bits of a divisor whose top
/// bit is set: the first 11 bits of its reciprocal, which `reciprocal` refines.
const RECIPROCAL_TABLE: [u16; 256] = {
  let numerator: u32 = (1 << 19) - 3 * (1 << 8);
  let mut table = [0; 256];
  let mut i = 0;
  while i < 256 {
    // At most 2045, which a `u16` holds.
    table[i] = (numerator / (256 + i as u32)) as u16;
    i += 1;
  }
  table
};

/// The reciprocal of `d`, whose top bit is set: `(2^128 - 1) / d - 2^64`, by algorithm 3 of Möller
/// and Granlund, "Improved division by invariant integers" (2011): 11 bits from a table, refined by
/// products, with no division, which for a `u128` by a `u64` is a library call on x86-64 and
/// aarch64.
#[inline]
pub(crate) const fn reciprocal(d: u64) -> u64 {
  let d0 = d & 1;
  let d9 = d >> 55;
  let d40 = (d >> 24) + 1;
  let d63 = (d >> 1) + d0;
  let v0 = RECIPROCAL_TABLE[(d9 - 256) as usize] as u64;
  // 21 bits, then 34: the products and the differences of these two steps stay within 64 bits.
  let v1 = (v0 << 11) - ((v0 * v0 * d40) >> 40) - 1;
  let v2 = (v1 << 13) + ((v1 * ((1 << 60) - v1 * d40)) >> 47);
  // The last steps are computed modulo `2^64`, as the algorithm states them: each operation below
  // wraps for some divisor, and the mask for every odd one.
  let e = ((v2 >> 1) & d0.wrapping_neg()).wrapping_sub(v2.wrapping_mul(d63));
  let v3 = (carrying_mul_add(v2, e, 0, 0).1 >> 1).wrapping_add(v2 << 31);
  // `v3 - floor((v3 + 1) * d / 2^64) - d`, modulo `2^64`.
  let high = carrying_mul_add(v3, d, d, 0).1;
  v3.wrapping_sub(high).wrapping_sub(d)
}

limb_layer!(
  unsigned limb: u64,
  carrying_mul_add: carrying_mul_add,
  div_rem_wide: div_rem_wide,
  reciprocal: reciprocal
);

// Pins the derived step to 19 digits, the most that a `u64` holds, and the bound on the digits of
// a limb to 20. A smaller step or a larger bound would give the same results with more limb
// operations or more stack, so no test would notice it.
const _: () =
  assert!(MAX_STEP == 19 && TEN_POW == 10_000_000_000_000_000_000 && DIGITS_PER_LIMB == 20);

#[cfg(test)]
mod tests;
