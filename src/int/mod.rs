//! The integer core.
//!
//! `Decimal` performs every operation on its coefficient through this module. The core has two
//! layers. The lower layer works on magnitudes: it reads and writes decimal digits, computes powers
//! of ten and scales by them, multiplies, divides and rounds quotients, and adds and subtracts with
//! overflow checks. The upper layer handles the sign and passes magnitude work to the lower layer
//! through `unsigned_abs`. A function whose implementation does not depend on the sign has the same
//! implementation in both layers.
//!
//! Each storage has a module of the same name. For the native storages, the modules for `u8`
//! through `u128` form the lower layer and the modules for `i8` through `i128` the upper layer.
//! They also give `Uint` and `Int` over the native integers the limits of a width, `max_of_bits`
//! and `min_of_bits`, its range check, `fits_bits`, and its arithmetic and bit operations, such as
//! `overflowing_add_bits` and `rotate_left_bits`, named as in the limb layers: the functions that
//! take `bits` serve `Uint` and `Int`, at the width `bits`. The wide storages `u192` through
//! `u1024` and `i192` through `i1024` hold arrays of 64-bit limbs, least significant first. Their
//! modules apply `unsigned::b64`, the lower layer for `[u64; N]`, and `signed::b64`, the upper
//! layer, which reads the array as two's complement. `Uint` and `Int` also store arrays of the
//! other limb types, through `unsigned::b8`, `unsigned::b16`, `unsigned::b32` and `unsigned::b128`
//! and the upper layers over them, `signed::b8`, `signed::b16`, `signed::b32` and `signed::b128`,
//! which `limb_layer!` generates from the same code as `unsigned::b64` and `signed::b64`. No native
//! integer has 256 bits, so `half_limbs!` computes the two primitives of the layer for `u128` from
//! the 64-bit halves of each limb.
//!
//! Storage-specific code calls the `const fn`s of the storage modules in constant contexts; a
//! function has the same name and contract in every module that provides it. A native module takes
//! its values by value, as the native integers do, and a wide module takes them by reference, so
//! that a call does not copy the limbs. Storage-generic code reaches the core through the sealed
//! storage trait, which calls the module of a native storage and lends the limbs of a wide storage
//! to its limb layer. A native module also converts its values to and from two limbs, and a wide
//! module from its limbs: conversions between storages of different widths go through limbs, which
//! a wide value lends.
//!
//! Preconditions are stated per function. Callers establish them from the coefficient bound
//! `|c| <= 10^digits - 1` that every `Decimal` maintains. A violated precondition is a bug in this
//! crate: native arithmetic then overflows as native arithmetic does, multi-limb arithmetic wraps
//! and fails a debug assertion, and narrowing truncates.

mod half_limbs;
mod limb_layer;

pub(crate) mod float;
pub(crate) mod order;
pub(crate) mod parse_errors;
pub(crate) mod signed;
pub(crate) mod slice;
pub(crate) mod unsigned;

macro_rules! native {
  (unsigned $uint:ident => $int:ident, $limbs:ident) => {
    #[doc = concat!("Lower layer for `", stringify!($uint), "`.")]
    pub(crate) mod $uint {
      use core::{cmp::Ordering, num::ParseIntError};

      use super::{
        float::{self, FloatFormat, Rounded},
        order, parse_errors, slice,
      };
      use crate::{
        FromFloatError,
        rounding::{self, RoundingMode},
      };

      native!(@shared $uint);

      /// Writes the decimal digits of `value` to the end of `buf`, without leading zeros (zero is
      /// a single `0`), and returns the index of the first digit. Requires `buf` to hold the digits
      /// of `value`.
      pub(crate) const fn write_digits(mut value: $uint, buf: &mut [u8]) -> usize {
        let mut start = buf.len();
        loop {
          start -= 1;
          buf[start] = b'0' + (value % 10) as u8;
          value /= 10;
          if value == 0 {
            return start;
          }
        }
      }

      /// `value * 10^exp`, or `None` if the product is not representable. Requires `10^exp` to be
      /// representable.
      #[inline]
      pub(crate) const fn checked_mul_pow10(value: $uint, exp: u32) -> Option<$uint> {
        value.checked_mul(pow10(exp))
      }

      /// Quotient and remainder of `value / 10^exp`. Requires `10^exp` to be representable.
      #[inline]
      pub(crate) const fn div_rem_pow10(value: $uint, exp: u32) -> ($uint, $uint) {
        let divisor = pow10(exp);
        (value / divisor, value % divisor)
      }

      /// Returns `true` if `mode` rounds a quotient one step away from zero, given the magnitudes
      /// of the quotient and the remainder of a division rounded toward zero and of the divisor,
      /// and whether the dividend is negative. Requires `remainder < divisor`.
      pub(crate) const fn rounds_away(
        quotient: $uint,
        remainder: $uint,
        divisor: $uint,
        negative: bool,
        mode: RoundingMode,
      ) -> bool {
        // `remainder < divisor`, so this does not overflow.
        let rest = divisor - remainder;
        let half = if remainder < rest {
          Ordering::Less
        } else if remainder > rest {
          Ordering::Greater
        } else {
          Ordering::Equal
        };
        rounding::increments(
          mode,
          negative,
          remainder == 0,
          half,
          quotient % 2 == 1,
          quotient % 5 == 0,
        )
      }

      /// `value / divisor` rounded to an integer with `mode`, the remainder of the division
      /// rounded toward zero, and whether `mode` rounded the quotient away from zero. Requires
      /// `divisor != 0`.
      pub(crate) const fn round_div(
        value: $uint,
        divisor: $uint,
        mode: RoundingMode,
      ) -> ($uint, $uint, bool) {
        let (quotient, remainder) = div_rem(value, divisor);
        let away = rounds_away(quotient, remainder, divisor, false, mode);
        // Rounding away needs a nonzero remainder, so the divisor is at least 2 and the quotient
        // at most half of `value`: adding one does not overflow.
        let rounded = if away { quotient + 1 } else { quotient };
        (rounded, remainder, away)
      }

      /// Zero-extends `value` to two limbs.
      #[inline]
      pub(crate) const fn to_limbs(value: $uint) -> [u64; 2] {
        let wide = value as u128;
        [wide as u64, (wide >> 64) as u64]
      }

      /// The unsigned integer in `limbs`, or `None` if it is not representable.
      #[inline]
      pub(crate) const fn checked_from_limbs(limbs: [u64; 2]) -> Option<$uint> {
        let wide = native!(@u128 limbs);
        if wide <= $uint::MAX as u128 {
          Some(wide as $uint)
        } else {
          None
        }
      }

      /// `2^bits - 1`, the largest value of `bits` bits. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn max_of_bits(bits: u32) -> $uint {
        // The shift below would be by `BITS` bits, which overflows.
        if bits == 0 {
          0
        } else {
          $uint::MAX >> ($uint::BITS - bits)
        }
      }

      /// Returns `true` if `value < 2^bits`: every bit at index `bits` or above is zero. Requires
      /// `bits <= BITS`.
      #[inline]
      pub(crate) const fn fits_bits(value: $uint, bits: u32) -> bool {
        value <= max_of_bits(bits)
      }

      /// `value` modulo `2^bits`: every bit at index `bits` or above cleared. Requires
      /// `bits <= BITS`.
      #[inline]
      pub(crate) const fn zero_extend(value: $uint, bits: u32) -> $uint {
        value & max_of_bits(bits)
      }

      /// `lhs + rhs + carry` modulo `2^bits`, and whether the sum is `2^bits` or more. Requires
      /// `bits <= BITS` and both values below `2^bits`.
      #[inline]
      pub(crate) const fn carrying_add_bits(
        lhs: $uint,
        rhs: $uint,
        carry: bool,
        bits: u32,
      ) -> ($uint, bool) {
        let (sum, overflow) = overflowing_add_bits(lhs, rhs, bits);
        if carry {
          // Adding one subtracts `2^bits - 1`, which is `-1` modulo `2^bits`, and overflows exactly
          // when the sum is `2^bits - 1`, which is when the subtraction does not borrow. At zero
          // bits, which hold no one, a carry always overflows.
          let (sum, borrow) = overflowing_sub_bits(sum, max_of_bits(bits), bits);
          (sum, overflow || !borrow)
        } else {
          (sum, overflow)
        }
      }

      /// `lhs - rhs - borrow` modulo `2^bits`, and whether the difference is negative. Requires
      /// `bits <= BITS` and both values below `2^bits`.
      #[inline]
      pub(crate) const fn borrowing_sub_bits(
        lhs: $uint,
        rhs: $uint,
        borrow: bool,
        bits: u32,
      ) -> ($uint, bool) {
        let (difference, overflow) = overflowing_sub_bits(lhs, rhs, bits);
        if borrow {
          // Subtracting one adds `2^bits - 1`, which is `-1` modulo `2^bits`, and overflows exactly
          // when the difference is zero, which is when the addition does not carry. At zero bits,
          // which hold no one, a borrow always overflows.
          let (difference, carry) = overflowing_add_bits(difference, max_of_bits(bits), bits);
          (difference, overflow || !carry)
        } else {
          (difference, overflow)
        }
      }

      /// `lhs + rhs` modulo `2^bits`, and where the exact sum lies relative to `0..2^bits`: `Less`
      /// if negative, `Equal` if below `2^bits`, and `Greater` if `2^bits` or more. Requires
      /// `bits <= BITS`, `lhs < 2^bits`, and `rhs` within the signed range of `bits` bits.
      #[inline]
      pub(crate) const fn add_signed_bits(lhs: $uint, rhs: $int, bits: u32) -> ($uint, Ordering) {
        let (sum, carry) = overflowing_add_bits(lhs, zero_extend(rhs.cast_unsigned(), bits), bits);
        let order = match (carry, rhs < 0) {
          (false, true) => Ordering::Less,
          (true, false) => Ordering::Greater,
          _ => Ordering::Equal,
        };
        (sum, order)
      }

      /// `lhs - rhs` modulo `2^bits`, and where the exact difference lies relative to `0..2^bits`,
      /// as [`add_signed_bits`] reports the sum. Requires `bits <= BITS`, `lhs < 2^bits`, and
      /// `rhs` within the signed range of `bits` bits.
      #[inline]
      pub(crate) const fn sub_signed_bits(lhs: $uint, rhs: $int, bits: u32) -> ($uint, Ordering) {
        let (difference, borrow) =
          overflowing_sub_bits(lhs, zero_extend(rhs.cast_unsigned(), bits), bits);
        let order = match (borrow, rhs < 0) {
          (false, true) => Ordering::Greater,
          (true, false) => Ordering::Less,
          _ => Ordering::Equal,
        };
        (difference, order)
      }

      /// `lhs - rhs` as a two's complement integer of `bits` bits, or `None` if it is outside the
      /// signed range of `bits` bits. Requires `bits <= BITS` and both values below `2^bits`.
      #[inline]
      pub(crate) const fn checked_signed_diff_bits(
        lhs: $uint,
        rhs: $uint,
        bits: u32,
      ) -> Option<$int> {
        let (raw, borrow) = overflowing_sub_bits(lhs, rhs, bits);
        let difference = cast_signed_bits(raw, bits);
        if (difference < 0) == borrow {
          Some(difference)
        } else {
          None
        }
      }

      /// `lhs * rhs + carry + add` as two values of `BITS` bits, the low one first, as the limb
      /// layer of the same width computes it. It is at most `2^(2 * BITS) - 1`, so it does not
      /// overflow.
      #[inline]
      pub(crate) const fn carrying_mul_add(
        lhs: $uint,
        rhs: $uint,
        carry: $uint,
        add: $uint,
      ) -> ($uint, $uint) {
        super::unsigned::$limbs::carrying_mul_add(lhs, rhs, carry, add)
      }

      /// The value of `2 * BITS` bits whose halves are `low` and `high`, the low one first, split
      /// at bit `bits`: the value modulo `2^bits`, and the value divided by `2^bits`, rounded down.
      /// Requires `bits <= BITS` and the value to be below `2^(2 * bits)`, or to have `2 * bits`
      /// bits in two's complement, whose quotient the second half then holds in two's complement.
      #[inline]
      pub(crate) const fn split_bits(low: $uint, high: $uint, bits: u32) -> ($uint, $uint) {
        // An unbounded shift by `BITS` bits gives zero, so neither zero bits nor the full width
        // needs a case of its own.
        (
          zero_extend(low, bits),
          low.unbounded_shr(bits) | high.unbounded_shl($uint::BITS - bits),
        )
      }

      /// `lhs * rhs + carry` as two values of `bits` bits, the low one first: the sum modulo
      /// `2^bits`, and the sum divided by `2^bits`. Requires `bits <= BITS` and the three values
      /// below `2^bits`, so that the sum is below `2^(2 * bits)`.
      #[inline]
      pub(crate) const fn carrying_mul_bits(
        lhs: $uint,
        rhs: $uint,
        carry: $uint,
        bits: u32,
      ) -> ($uint, $uint) {
        let (low, high) = carrying_mul_add(lhs, rhs, carry, 0);
        split_bits(low, high, bits)
      }

      /// `lhs * rhs + carry + add` as two values of `bits` bits, as [`carrying_mul_bits`] gives
      /// `lhs * rhs + carry`. Requires `bits <= BITS` and the four values below `2^bits`, so that
      /// the sum is below `2^(2 * bits)`.
      #[inline]
      pub(crate) const fn carrying_mul_add_bits(
        lhs: $uint,
        rhs: $uint,
        carry: $uint,
        add: $uint,
        bits: u32,
      ) -> ($uint, $uint) {
        let (low, high) = carrying_mul_add(lhs, rhs, carry, add);
        split_bits(low, high, bits)
      }

      /// The quotient and the remainder of `lhs / rhs`, and `false`, which no unsigned quotient
      /// overflows, or `None` if `rhs` is zero. The quotient and the remainder are at most `lhs`,
      /// so `bits` does not change them; it gives every width the signature of the upper layer.
      #[inline]
      pub(crate) const fn div_rem_bits(
        lhs: $uint,
        rhs: $uint,
        _bits: u32,
      ) -> Option<($uint, $uint, bool)> {
        if rhs == 0 {
          None
        } else {
          Some((lhs / rhs, lhs % rhs, false))
        }
      }

      /// The Euclidean quotient and remainder of `lhs / rhs`, those of the division rounded toward
      /// zero for unsigned values, as [`div_rem_bits`] gives them.
      #[inline]
      pub(crate) const fn div_rem_euclid_bits(
        lhs: $uint,
        rhs: $uint,
        bits: u32,
      ) -> Option<($uint, $uint, bool)> {
        div_rem_bits(lhs, rhs, bits)
      }

      /// `lhs / rhs` rounded down, and `false`, or `None` if `rhs` is zero.
      #[inline]
      pub(crate) const fn div_floor_bits(
        lhs: $uint,
        rhs: $uint,
        _bits: u32,
      ) -> Option<($uint, bool)> {
        match lhs.checked_div(rhs) {
          Some(quotient) => Some((quotient, false)),
          None => None,
        }
      }

      /// `lhs / rhs` rounded up, and `false`, or `None` if `rhs` is zero.
      #[inline]
      pub(crate) const fn div_ceil_bits(
        lhs: $uint,
        rhs: $uint,
        _bits: u32,
      ) -> Option<($uint, bool)> {
        if rhs == 0 {
          None
        } else {
          Some((lhs.div_ceil(rhs), false))
        }
      }

      /// The smallest multiple of `rhs` at least `lhs`, wrapped to `bits` bits, and whether it is
      /// `2^bits` or more, or `None` if `rhs` is zero. Requires `bits <= BITS` and both values
      /// below `2^bits`.
      pub(crate) const fn next_multiple_of_bits(
        lhs: $uint,
        rhs: $uint,
        bits: u32,
      ) -> Option<($uint, bool)> {
        if rhs == 0 {
          return None;
        }
        match lhs % rhs {
          0 => Some((lhs, false)),
          // `rhs - remainder` is below `rhs`, so it has `bits` bits.
          remainder => Some(overflowing_add_bits(lhs, rhs - remainder, bits)),
        }
      }

      /// Returns `true` if `lhs` is a multiple of `rhs`: if `lhs / rhs` leaves no remainder, or if
      /// both are zero.
      #[inline]
      pub(crate) const fn is_multiple_of(lhs: $uint, rhs: $uint) -> bool {
        lhs.is_multiple_of(rhs)
      }

      /// The square root of `value`, rounded down, which every unsigned value has.
      #[inline]
      pub(crate) const fn checked_isqrt(value: $uint) -> Option<$uint> {
        Some(value.isqrt())
      }

      /// The `n`th root of `value`, rounded down. Requires `n >= 1`.
      pub(crate) const fn nth_root(value: $uint, n: u32) -> $uint {
        if value == 0 || n == 1 {
          return value;
        }
        let log2 = value.ilog2();
        // `value < 2^(log2 + 1) <= 2^n`.
        if n > log2 {
          return 1;
        }
        // Newton's method from above the root, as in the limb layers: `x0^n >= 2^(log2 + 1)`, and
        // each step is `floor(((n - 1) * x + q) / n)` for `q = floor(value / x^(n - 1))`.
        let mut x: $uint = 1 << (log2 / n + 1);
        loop {
          // A power that overflows is above `value`.
          let quotient = match x.checked_pow(n - 1) {
            Some(power) => value / power,
            None => 0,
          };
          if quotient >= x {
            return x;
          }
          // `n <= log2 < BITS`, so `n` fits.
          x -= (x - quotient - 1) / n as $uint + 1;
        }
      }

      /// The `n`th root of `value`, rounded down, or `None` if `n` is zero.
      #[inline]
      pub(crate) const fn checked_nth_root(value: $uint, n: u32) -> Option<$uint> {
        if n == 0 { None } else { Some(nth_root(value, n)) }
      }

      /// `|lhs - rhs|`.
      #[inline]
      pub(crate) const fn abs_diff(lhs: $uint, rhs: $uint) -> $uint {
        lhs.abs_diff(rhs)
      }

      /// Greatest common divisor of `lhs` and `rhs`, by Stein's binary algorithm: `0` when both are
      /// zero, and the other operand when one is zero.
      pub(crate) const fn gcd(mut lhs: $uint, mut rhs: $uint) -> $uint {
        if lhs == 0 {
          return rhs;
        }
        if rhs == 0 {
          return lhs;
        }
        let (za, zb) = (lhs.trailing_zeros(), rhs.trailing_zeros());
        let shift = if za < zb { za } else { zb };
        lhs >>= za;
        rhs >>= zb;
        while lhs != rhs {
          if lhs < rhs {
            (lhs, rhs) = (rhs, lhs);
          }
          lhs -= rhs;
          lhs >>= lhs.trailing_zeros();
        }
        lhs << shift
      }

      /// Least common multiple of `lhs` and `rhs` if it is below `2^bits`, or `None` if it is
      /// `2^bits` or more: `Some(0)` when either operand is zero. Requires `bits <= BITS` and both
      /// values below `2^bits`.
      pub(crate) const fn checked_lcm_bits(lhs: $uint, rhs: $uint, bits: u32) -> Option<$uint> {
        if lhs == 0 || rhs == 0 {
          return Some(0);
        }
        match (lhs / gcd(lhs, rhs)).checked_mul(rhs) {
          Some(lcm) if fits_bits(lcm, bits) => Some(lcm),
          _ => None,
        }
      }

      /// Extended greatest common divisor `(gcd, x, y)` of `lhs` and `rhs`, by Euclid's algorithm
      /// with magnitude cosequences and a subtraction fast path for quotients below 4: `(0, 0, 0)`
      /// when both are zero, and `(a, 0, 1)` when `lhs == rhs == a > 0`.
      pub(crate) const fn extended_gcd(lhs: $uint, rhs: $uint) -> ($uint, $int, $int) {
        if lhs == 0 && rhs == 0 {
          return (0, 0, 0);
        }
        let (mut a, mut b) = (lhs, rhs);
        let (mut s0, mut s1): ($uint, $uint) = (1, 0);
        let (mut t0, mut t1): ($uint, $uint) = (0, 1);
        let mut even = true;
        if a < b {
          (a, b) = (b, a);
          (s0, s1) = (s1, s0);
          (t0, t1) = (t1, t0);
          even = false;
        }
        while b != 0 {
          let d1 = a - b;
          let (q, r) = if d1 < b {
            (1, d1)
          } else {
            let d2 = d1 - b;
            if d2 < b {
              (2, d2)
            } else {
              let d3 = d2 - b;
              if d3 < b {
                (3, d3)
              } else {
                (a / b, a % b)
              }
            }
          };
          a = b;
          b = r;
          (s0, s1) = (s1, s0 + q * s1);
          (t0, t1) = (t1, t0 + q * t1);
          even = !even;
        }
        let raw_x = if even { s0 } else { (0 as $uint).wrapping_sub(s0) };
        let raw_y = if even { (0 as $uint).wrapping_sub(t0) } else { t0 };
        (a, raw_x as $int, raw_y as $int)
      }

      /// The smallest power of two at least `value`, wrapped to `bits` bits, and whether it is
      /// `2^bits` or more, as it is at zero bits, where the power of two of zero is one. Requires
      /// `bits <= BITS` and `value < 2^bits`.
      #[inline]
      pub(crate) const fn next_power_of_two_bits(value: $uint, bits: u32) -> ($uint, bool) {
        match value.checked_next_power_of_two() {
          Some(power) if fits_bits(power, bits) => (power, false),
          // A power of two of `bits` bits or more wraps to zero.
          _ => (0, true),
        }
      }

      /// The inverse of `value` modulo `2^bits`: the value whose product with `value`, modulo
      /// `2^bits`, is one, or `None` for an even value; at zero bits, where one is zero, zero, as
      /// the limb layer of the same width gives it on one limb. Requires `bits <= BITS` and
      /// `value < 2^bits`.
      #[inline]
      pub(crate) const fn inv_ring_bits(value: $uint, bits: u32) -> Option<$uint> {
        match super::unsigned::$limbs::inv_ring_bits(&[value], bits) {
          Some([inverse]) => Some(inverse),
          None => None,
        }
      }

      /// `lhs * rhs / 2^bits` modulo `modulus`, Montgomery's product at the width `bits`, or
      /// `None` if `inv` does not belong to `modulus`: if the lowest `min(64, bits)` bits of
      /// `modulus * inv` are not all ones, as for every even modulus; at zero bits, zero, as the
      /// limb layer of the same width gives it on one limb. The result is below `modulus` when
      /// `lhs` is, and below `lhs` otherwise. Requires `bits <= BITS` and the three values below
      /// `2^bits`.
      #[inline]
      pub(crate) const fn mul_redc_bits(
        lhs: $uint,
        rhs: $uint,
        modulus: $uint,
        inv: u64,
        bits: u32,
      ) -> Option<$uint> {
        match super::unsigned::$limbs::mul_redc_bits(&[lhs], &[rhs], &[modulus], inv, bits) {
          Some([product]) => Some(product),
          None => None,
        }
      }

      /// `value * value / 2^bits` modulo `modulus`, as [`mul_redc_bits`] gives the product of
      /// `value` with itself, or `None` as it does.
      #[inline]
      pub(crate) const fn square_redc_bits(
        value: $uint,
        modulus: $uint,
        inv: u64,
        bits: u32,
      ) -> Option<$uint> {
        match super::unsigned::$limbs::square_redc_bits(&[value], &[modulus], inv, bits) {
          Some([square]) => Some(square),
          None => None,
        }
      }

      /// `value` modulo `modulus`, with no division for a reduced value. Requires `modulus != 0`.
      #[inline]
      pub(super) const fn residue(value: $uint, modulus: $uint) -> $uint {
        if value < modulus {
          value
        } else {
          value % modulus
        }
      }

      /// `lhs + rhs` modulo `modulus`, the operands reduced first, or `None` if `modulus` is zero.
      #[inline]
      pub(crate) const fn add_mod(lhs: $uint, rhs: $uint, modulus: $uint) -> Option<$uint> {
        if modulus == 0 {
          return None;
        }
        let (lhs, rhs) = (residue(lhs, modulus), residue(rhs, modulus));
        // Both below the modulus: one subtraction, also where the sum carries out of the integer.
        let (sum, carry) = lhs.overflowing_add(rhs);
        Some(if carry || sum >= modulus {
          sum.wrapping_sub(modulus)
        } else {
          sum
        })
      }

      /// `lhs - rhs` modulo `modulus`, the operands reduced first, or `None` if `modulus` is zero.
      #[inline]
      pub(crate) const fn sub_mod(lhs: $uint, rhs: $uint, modulus: $uint) -> Option<$uint> {
        if modulus == 0 {
          return None;
        }
        let (lhs, rhs) = (residue(lhs, modulus), residue(rhs, modulus));
        let (diff, borrow) = lhs.overflowing_sub(rhs);
        Some(if borrow {
          diff.wrapping_add(modulus)
        } else {
          diff
        })
      }

      /// `-value` modulo `modulus`, or `None` if `modulus` is zero.
      #[inline]
      pub(crate) const fn neg_mod(value: $uint, modulus: $uint) -> Option<$uint> {
        if modulus == 0 {
          return None;
        }
        let value = residue(value, modulus);
        Some(if value == 0 { 0 } else { modulus - value })
      }

      /// `lhs * rhs` modulo `modulus`, or `None` if `modulus` is zero.
      #[inline]
      pub(crate) const fn mul_mod(lhs: $uint, rhs: $uint, modulus: $uint) -> Option<$uint> {
        if modulus == 0 {
          return None;
        }
        // Up to 32 bits the product fits a `u64`, whose remainder is one native division; the
        // wider integers take the limb layer's one limb, which divides by a reciprocal.
        if $uint::BITS <= 32 {
          Some(((lhs as u64 * rhs as u64) % modulus as u64) as $uint)
        } else {
          match super::unsigned::$limbs::mul_mod(&[lhs], &[rhs], &[modulus]) {
            Some([product]) => Some(product),
            None => None,
          }
        }
      }

      /// The inverse of `value` modulo `modulus`, `Some(None)` if they have a common factor, or
      /// `None` if `modulus` is zero; zero at the modulus one. Euclid's algorithm on
      /// `(modulus, value)` with the cosequence of `value`, whose terms alternate in sign, so each
      /// step adds their magnitudes; a quotient below 4, most of them, takes comparisons and
      /// subtractions, and the others a division.
      pub(crate) const fn inv_mod(value: $uint, modulus: $uint) -> Option<Option<$uint>> {
        if modulus == 0 {
          return None;
        }
        if modulus == 1 {
          return Some(Some(0));
        }
        let (mut r0, mut r1) = (modulus, residue(value, modulus));
        let (mut t0, mut t1): ($uint, $uint) = (0, 1);
        // The coefficient of `value` is positive after an odd number of steps.
        let mut odd = false;
        while r1 != 0 {
          let mut r = r0 - r1;
          let mut q: $uint = 1;
          if r >= r1 {
            r -= r1;
            q = 2;
            if r >= r1 {
              r -= r1;
              q = 3;
              if r >= r1 {
                q = r0 / r1;
                r = r0 % r1;
              }
            }
          }
          (r0, r1) = (r1, r);
          // The cosequence stays below the modulus, so the sum does not overflow.
          (t0, t1) = (t1, t0 + q * t1);
          odd = !odd;
        }
        if r0 != 1 {
          return Some(None);
        }
        Some(Some(if odd { t0 } else { modulus - t0 }))
      }

      /// `base^exp` modulo `modulus`, or `None` if `modulus` is zero (`0` at `modulus == 1`, `1`
      /// at `exp == 0` when `modulus > 1`).
      #[inline]
      pub(crate) const fn pow_mod(base: $uint, exp: $uint, modulus: $uint) -> Option<$uint> {
        match super::unsigned::$limbs::pow_mod(&[base], &[exp], &[modulus]) {
          Some([power]) => Some(power),
          None => None,
        }
      }

      /// `!value` modulo `2^bits`: every bit below index `bits` flipped. Requires `bits <= BITS`
      /// and `value < 2^bits`.
      #[inline]
      pub(crate) const fn not_bits(value: $uint, bits: u32) -> $uint {
        value ^ max_of_bits(bits)
      }

      /// The number of ones of `value`, a value of `bits` bits, which has none above them.
      #[inline]
      pub(crate) const fn count_ones_bits(value: $uint, _bits: u32) -> u32 {
        value.count_ones()
      }

      /// The number of zeros of `value` from bit `bits - 1` down to its highest one, or `bits` for
      /// zero: those of the native integer, less the `BITS - bits` zeros above the width. Requires
      /// `bits <= BITS` and `value < 2^bits`.
      #[inline]
      pub(crate) const fn leading_zeros_bits(value: $uint, bits: u32) -> u32 {
        value.leading_zeros() - ($uint::BITS - bits)
      }

      /// The number of zeros of `value` below its lowest one, or `bits` for zero.
      #[inline]
      pub(crate) const fn trailing_zeros_bits(value: $uint, bits: u32) -> u32 {
        if value == 0 { bits } else { value.trailing_zeros() }
      }

      /// The number of ones of `value` from bit `bits - 1` down, the leading zeros of its
      /// complement in `bits` bits. Requires `bits <= BITS` and `value < 2^bits`.
      #[inline]
      pub(crate) const fn leading_ones_bits(value: $uint, bits: u32) -> u32 {
        leading_zeros_bits(not_bits(value, bits), bits)
      }

      /// The number of ones of `value` from bit 0 up, the trailing zeros of its complement in
      /// `bits` bits. Requires `bits <= BITS` and `value < 2^bits`.
      #[inline]
      pub(crate) const fn trailing_ones_bits(value: $uint, bits: u32) -> u32 {
        trailing_zeros_bits(not_bits(value, bits), bits)
      }

      /// The index of the highest one of `value`, or `None` for zero: a value of `bits` bits has
      /// none above them, so the width does not change it.
      #[inline]
      pub(crate) const fn highest_one_bits(value: $uint, _bits: u32) -> Option<u32> {
        value.checked_ilog2()
      }

      /// The index of the lowest one of `value`, or `None` for zero.
      #[inline]
      pub(crate) const fn lowest_one(value: $uint) -> Option<u32> {
        if value == 0 {
          None
        } else {
          Some(value.trailing_zeros())
        }
      }

      /// `value` with only its highest one, or zero for zero.
      #[inline]
      pub(crate) const fn isolate_highest_one_bits(value: $uint, _bits: u32) -> $uint {
        match value.checked_ilog2() {
          Some(log) => 1 << log,
          None => 0,
        }
      }

      /// `value` with only its lowest one, `value & -value`, or zero for zero.
      #[inline]
      pub(crate) const fn isolate_lowest_one_bits(value: $uint, _bits: u32) -> $uint {
        value & value.wrapping_neg()
      }

      /// The bits of `value` below index `bits` in reverse order: the reversal of the native
      /// integer, shifted down by the `BITS - bits` zeros that it moves from above the width to
      /// below it. Requires `bits <= BITS` and `value < 2^bits`.
      #[inline]
      pub(crate) const fn reverse_bits_bits(value: $uint, bits: u32) -> $uint {
        // The shift below would be by `BITS` bits at zero bits, which overflows.
        if bits == 0 {
          0
        } else {
          value.reverse_bits() >> ($uint::BITS - bits)
        }
      }

      /// `value` rotated left by `n` places within `bits` bits: the bits shifted out past bit
      /// `bits - 1` come back at bit 0. Requires `bits <= BITS` and `value < 2^bits`.
      pub(crate) const fn rotate_left_bits(value: $uint, n: u32, bits: u32) -> $uint {
        // Zero bits hold only zero, which no rotation changes, and take no remainder by zero.
        if bits == 0 {
          return value;
        }
        match n % bits {
          0 => value,
          // `0 < amount < bits`, so neither shift is by `BITS` bits or more.
          amount => ((value << amount) | (value >> (bits - amount))) & max_of_bits(bits),
        }
      }

      /// `value` rotated right by `n` places within `bits` bits, the left rotation by the rest of
      /// the width. Requires `bits <= BITS` and `value < 2^bits`.
      pub(crate) const fn rotate_right_bits(value: $uint, n: u32, bits: u32) -> $uint {
        if bits == 0 {
          return value;
        }
        match n % bits {
          0 => value,
          amount => rotate_left_bits(value, bits - amount, bits),
        }
      }

      /// `value << (rhs % bits)` modulo `2^bits`, and whether `rhs >= bits`, as the native
      /// `overflowing_shl` gives them for its width; zero bits overflow on every amount. Requires
      /// `bits <= BITS` and `value < 2^bits`.
      #[inline]
      pub(crate) const fn overflowing_shl_bits(value: $uint, rhs: u32, bits: u32) -> ($uint, bool) {
        // Zero bits hold only zero, and take no remainder by zero.
        if bits == 0 {
          return (0, true);
        }
        let amount = if rhs < bits { rhs } else { rhs % bits };
        ((value << amount) & max_of_bits(bits), rhs >= bits)
      }

      /// `value >> (rhs % bits)`, and whether `rhs >= bits`, as [`overflowing_shl_bits`] gives
      /// them. Requires `bits <= BITS` and `value < 2^bits`.
      #[inline]
      pub(crate) const fn overflowing_shr_bits(value: $uint, rhs: u32, bits: u32) -> ($uint, bool) {
        if bits == 0 {
          return (0, true);
        }
        let amount = if rhs < bits { rhs } else { rhs % bits };
        (value >> amount, rhs >= bits)
      }

      /// `value << rhs` modulo `2^bits`, which is zero for `rhs >= bits`. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn unbounded_shl_bits(value: $uint, rhs: u32, bits: u32) -> $uint {
        value.unbounded_shl(rhs) & max_of_bits(bits)
      }

      /// `value >> rhs`, which is zero for `rhs >= bits`: a value of `bits` bits has no one above
      /// them, so the width does not change it.
      #[inline]
      pub(crate) const fn unbounded_shr_bits(value: $uint, rhs: u32, _bits: u32) -> $uint {
        value.unbounded_shr(rhs)
      }

      /// `value << rhs` if `rhs < bits` and the shift moves no one out of `bits` bits, so that
      /// `>> rhs` gives `value` back, or `None` otherwise. Requires `bits <= BITS` and
      /// `value < 2^bits`.
      #[inline]
      pub(crate) const fn shl_exact_bits(value: $uint, rhs: u32, bits: u32) -> Option<$uint> {
        if rhs < bits && rhs <= leading_zeros_bits(value, bits) {
          Some(value << rhs)
        } else {
          None
        }
      }

      /// `value >> rhs` if `rhs < bits` and the shift moves no one out, so that `<< rhs` gives
      /// `value` back, or `None` otherwise. Requires `value < 2^bits`.
      #[inline]
      pub(crate) const fn shr_exact_bits(value: $uint, rhs: u32, bits: u32) -> Option<$uint> {
        if rhs < bits && rhs <= trailing_zeros_bits(value, bits) {
          Some(value >> rhs)
        } else {
          None
        }
      }

      /// `value`, a pattern of `bits` bits, read in two's complement: the signed integer of the
      /// same size, sign-extended from bit `bits - 1`, or zero for zero bits. Requires
      /// `bits <= BITS`.
      #[inline]
      pub(crate) const fn cast_signed_bits(value: $uint, bits: u32) -> $int {
        super::$int::sign_extend(value.cast_signed(), bits)
      }

      /// `value` as the two's complement integer of `bits` bits, or the largest one,
      /// `2^(bits - 1) - 1`, if `value` is above it, which is when bit `bits - 1` is set; zero bits
      /// hold only zero. Requires `bits <= BITS` and `value < 2^bits`.
      #[inline]
      pub(crate) const fn saturating_cast_signed_bits(value: $uint, bits: u32) -> $int {
        if bit(value, bits.wrapping_sub(1), bits) {
          // The largest value in two's complement has every bit below the sign bit: the complement
          // of the sign bit alone, which is the highest one of `value`.
          cast_signed_bits(not_bits(isolate_highest_one_bits(value, bits), bits), bits)
        } else {
          cast_signed_bits(value, bits)
        }
      }

      /// The bit at `index` of `value`, or `false` for `index >= bits`.
      #[inline]
      pub(crate) const fn bit(value: $uint, index: u32, bits: u32) -> bool {
        index < bits && (value >> index) & 1 == 1
      }

      /// The value of the digit `byte` in `radix`, an ASCII digit or letter of either case below
      /// `radix`, as `char::to_digit` reads it, or `None` for every other byte. Requires
      /// `2 <= radix <= 36`.
      #[inline]
      pub(crate) const fn digit_value(byte: u8, radix: u32) -> Option<u32> {
        (byte as char).to_digit(radix)
      }

      /// Parses `src`, an optional `+` and the digits of `radix`, as a value of `bits` bits, with
      /// the errors of the native `from_str_radix` from the left: `Empty` for no bytes and
      /// `InvalidDigit` for a lone sign, and at each digit, as the native parser reads it, the
      /// product by `radix` first, then `InvalidDigit` for a byte that is not a digit, then
      /// `PosOverflow` once the product or the sum is above `2^bits - 1`. A `-` is a byte that is
      /// not a digit. Requires `2 <= radix <= 36` and `bits <= BITS`.
      pub(crate) const fn from_str_radix_bits(
        src: &[u8],
        radix: u32,
        bits: u32,
      ) -> Result<$uint, ParseIntError> {
        let digits = match src {
          [] => return Err(parse_errors::EMPTY),
          [b'+' | b'-'] => return Err(parse_errors::INVALID_DIGIT),
          [b'+', digits @ ..] => digits,
          digits => digits,
        };
        let max = max_of_bits(bits);
        let mut value: $uint = 0;
        let mut i = 0;
        while i < digits.len() {
          // `radix` is at most 36, which every native integer holds.
          let product = value.checked_mul(radix as $uint);
          let digit = match digit_value(digits[i], radix) {
            Some(digit) => digit as $uint,
            None => return Err(parse_errors::INVALID_DIGIT),
          };
          value = match product {
            Some(product) => match product.checked_add(digit) {
              Some(sum) if sum <= max => sum,
              _ => return Err(parse_errors::POS_OVERFLOW),
            },
            None => return Err(parse_errors::POS_OVERFLOW),
          };
          i += 1;
        }
        Ok(value)
      }

      /// The integer whose digits in `radix`, a byte each, are `digits`, most significant first if
      /// `big_endian` and least significant first otherwise, as a value of `bits` bits, or `None`
      /// if a digit is not below `radix` or the value is `2^bits` or more. No digits are zero.
      /// Requires `2 <= radix <= 256` and `bits <= BITS`.
      pub(crate) const fn checked_read_digits(
        digits: &[u8],
        big_endian: bool,
        radix: u32,
        bits: u32,
      ) -> Option<$uint> {
        // In `u128`, which holds the radix 256, which a `u8` does not, and every value in range.
        let max = max_of_bits(bits) as u128;
        let mut value: u128 = 0;
        let mut i = 0;
        while i < digits.len() {
          let digit = if big_endian {
            digits[i]
          } else {
            digits[digits.len() - 1 - i]
          };
          if digit as u32 >= radix {
            return None;
          }
          value = match value.checked_mul(radix as u128) {
            Some(product) => match product.checked_add(digit as u128) {
              Some(sum) if sum <= max => sum,
              _ => return None,
            },
            None => return None,
          };
          i += 1;
        }
        Some(value as $uint)
      }

      /// `value * factor + addend` if it is at most `2^bits - 1`, and `None` otherwise. Requires
      /// `bits <= BITS`.
      #[inline]
      pub(crate) const fn checked_mul_add_chunk(
        value: $uint,
        factor: u64,
        addend: u64,
        bits: u32,
      ) -> Option<$uint> {
        // In `u128`, which holds the product of a value of up to 64 bits by a `u64`; the checks
        // catch the products of a wider value that it does not hold.
        match (value as u128).checked_mul(factor as u128) {
          Some(product) => match product.checked_add(addend as u128) {
            Some(sum) if sum <= max_of_bits(bits) as u128 => Some(sum as $uint),
            _ => None,
          },
          None => None,
        }
      }

      /// Quotient and remainder of `value / divisor`. Requires `divisor != 0`.
      #[inline]
      pub(crate) const fn div_rem_chunk(value: $uint, divisor: u64) -> ($uint, u64) {
        let (wide, divisor) = (value as u128, divisor as u128);
        // The quotient is at most the value, and the remainder below the divisor.
        ((wide / divisor) as $uint, (wide % divisor) as u64)
      }

      /// `value` with the bit at `index` set if `set`, and cleared otherwise, or `None` for
      /// `index >= bits`. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn with_bit(
        value: $uint,
        index: u32,
        set: bool,
        bits: u32,
      ) -> Option<$uint> {
        if index >= bits {
          return None;
        }
        let mask: $uint = 1 << index;
        Some(if set { value | mask } else { value & !mask })
      }

      /// The byte of `value` at `index`: its bits from `8 * index` to `8 * index + 7`. Requires
      /// `index < BITS / 8`.
      #[inline]
      pub(crate) const fn byte_at(value: $uint, index: usize) -> u8 {
        (value >> (8 * index) as u32) as u8
      }

      /// The 64-bit word of `value` at `index`, its bits from `64 * index` to `64 * index + 63`:
      /// zero beyond the integer.
      #[inline]
      pub(crate) const fn word(value: $uint, index: usize) -> u64 {
        // Every native integer has at most the two words of a `u128`.
        let wide = value as u128;
        match index {
          0 => wide as u64,
          1 => (wide >> 64) as u64,
          _ => 0,
        }
      }

      /// Compares `value` with `rhs`, as integers.
      #[inline]
      pub(crate) const fn compare_u128(value: $uint, rhs: u128) -> Ordering {
        order::cmp_u128(value as u128, rhs)
      }

      /// Compares `value` with `rhs`, as integers: `value` is above every negative `rhs`.
      #[inline]
      pub(crate) const fn compare_i128(value: $uint, rhs: i128) -> Ordering {
        if rhs < 0 {
          Ordering::Greater
        } else {
          order::cmp_u128(value as u128, rhs as u128)
        }
      }

      /// `rounded`, a float rounded to an integer, as a value of `bits` bits, or the error of a
      /// value outside their range: `NegOverflow` for a negative value but zero, and `PosOverflow`
      /// for a magnitude of more than `bits` bits. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn place_magnitude(
        rounded: Rounded,
        bits: u32,
      ) -> Result<$uint, FromFloatError> {
        match float::check_range(rounded, bits, false) {
          // The magnitude has at most `bits` bits, so the significand fits and the shift moves no
          // one out. The shift of a zero significand may be any, which `unbounded_shl` takes.
          Ok(()) => Ok((rounded.significand as $uint).unbounded_shl(rounded.shift)),
          Err(error) => Err(error),
        }
      }

      /// Writes the low `out.len()` bytes of `value` to `out`, least significant first, or most
      /// significant first if `big_endian`. Requires `out.len() <= BITS / 8`.
      pub(crate) const fn write_bytes(value: $uint, out: &mut [u8], big_endian: bool) {
        let len = out.len();
        let mut k = 0;
        while k < len {
          out[slice::index(len, k, big_endian)] = byte_at(value, k);
          k += 1;
        }
      }

      /// The low `BITS` bits of the integer in `bytes`, least significant byte first, or most
      /// significant first if `big_endian`, extended beyond its bytes by copies of `fill`: zero
      /// for an unsigned integer, and the bits of its sign for one in two's complement.
      pub(crate) const fn read_bytes(bytes: &[u8], big_endian: bool, fill: u8) -> $uint {
        let mut value: $uint = 0;
        let mut k = 0;
        while k < size_of::<$uint>() {
          value |= (slice::byte(bytes, k, big_endian, fill) as $uint) << (8 * k) as u32;
          k += 1;
        }
        value
      }

      /// The integer in `bytes`, least significant byte first, or most significant first if
      /// `big_endian`, unsigned, as a value of `bits` bits, or `None` if it is `2^bits` or more,
      /// whatever the number of bytes. No bytes are zero. Requires `bits <= BITS`.
      pub(crate) const fn checked_read_bytes(
        bytes: &[u8],
        big_endian: bool,
        bits: u32,
      ) -> Option<$uint> {
        if slice::fits_bits(bytes, big_endian, bits, false) {
          Some(read_bytes(bytes, big_endian, 0))
        } else {
          None
        }
      }

      /// The integer in `bytes`, read as [`checked_read_bytes`] reads it, modulo `2^bits`.
      /// Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn wrapping_read_bytes(bytes: &[u8], big_endian: bool, bits: u32) -> $uint {
        zero_extend(read_bytes(bytes, big_endian, 0), bits)
      }

      /// The integer in `bytes`, read as [`checked_read_bytes`] reads it, or `2^bits - 1`, the
      /// largest value of `bits` bits, if it is above that. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn saturating_read_bytes(
        bytes: &[u8],
        big_endian: bool,
        bits: u32,
      ) -> $uint {
        match checked_read_bytes(bytes, big_endian, bits) {
          Some(value) => value,
          None => max_of_bits(bits),
        }
      }

      /// Bits `start..start + bits` of `source`, zero-extended to `BITS` bits: bit `start + k` of
      /// `source` becomes bit `k`, and every bit from `bits` up is zero. Requires `bits <= BITS`
      /// and `start + bits <= 128`.
      #[inline]
      pub(crate) const fn extract_bits(source: u128, start: u32, bits: u32) -> $uint {
        zero_extend(source.unbounded_shr(start) as $uint, bits)
      }

      /// The low `bits / 8` bytes of `value` in reverse order: the reversal of the bytes of the
      /// native integer, shifted down by the `BITS - bits` zeros that it moves from above the
      /// width to below it. Requires `bits` to be a multiple of 8, `bits <= BITS` and
      /// `value < 2^bits`.
      #[inline]
      pub(crate) const fn swap_bytes_bits(value: $uint, bits: u32) -> $uint {
        // The shift below would be by `BITS` bits at zero bits, which overflows.
        if bits == 0 {
          0
        } else {
          value.swap_bytes() >> ($uint::BITS - bits)
        }
      }

      native!(@bits $uint, zero_extend);
    }
  };
  (signed $int:ident => $uint:ident) => {
    #[doc = concat!(
      "Upper layer for `",
      stringify!($int),
      "`, over the lower layer for `",
      stringify!($uint),
      "`."
    )]
    pub(crate) mod $int {
      use core::{cmp::Ordering, num::ParseIntError};

      use super::{
        float::{self, FloatFormat, Rounded},
        order, parse_errors, slice,
      };
      use crate::{FromFloatError, rounding::RoundingMode};

      native!(@shared $int);

      #[inline]
      pub(crate) const fn is_negative(value: $int) -> bool {
        value < 0
      }

      /// `-value`. Requires `value != MIN`.
      #[inline]
      pub(crate) const fn neg(value: $int) -> $int {
        -value
      }

      /// `|value|`. Requires `value != MIN`.
      #[inline]
      pub(crate) const fn abs(value: $int) -> $int {
        value.abs()
      }

      /// `|value|` as an unsigned integer, which also holds `|MIN|`.
      #[inline]
      pub(crate) const fn unsigned_abs(value: $int) -> $uint {
        value.unsigned_abs()
      }

      /// `-1`, `0` or `1` as the sign of `value`.
      #[inline]
      pub(crate) const fn signum(value: $int) -> $int {
        value.signum()
      }

      /// Writes the decimal digits of `|value|` to the end of `buf`, without leading zeros (zero
      /// is a single `0`), and returns the index of the first digit. Requires `buf` to hold the
      /// digits of `|value|`.
      #[inline]
      pub(crate) const fn write_digits(value: $int, buf: &mut [u8]) -> usize {
        super::$uint::write_digits(value.unsigned_abs(), buf)
      }

      /// `value * 10^exp`, or `None` if the product is not representable. Requires `10^exp` to be
      /// representable.
      #[inline]
      pub(crate) const fn checked_mul_pow10(value: $int, exp: u32) -> Option<$int> {
        match super::$uint::checked_mul_pow10(value.unsigned_abs(), exp) {
          Some(magnitude) if is_negative(value) => ZERO.checked_sub_unsigned(magnitude),
          Some(magnitude) => ZERO.checked_add_unsigned(magnitude),
          None => None,
        }
      }

      /// Quotient and remainder of `value / 10^exp`, rounding toward zero. As with `/` and `%`,
      /// both have the sign of `value`. Requires `10^exp` to be representable.
      #[inline]
      pub(crate) const fn div_rem_pow10(value: $int, exp: u32) -> ($int, $int) {
        let (quotient, remainder) = super::$uint::div_rem_pow10(value.unsigned_abs(), exp);
        // Both magnitudes are at most `|value|`, so each is exact with the sign of `value`.
        if is_negative(value) {
          (
            ZERO.wrapping_sub_unsigned(quotient),
            ZERO.wrapping_sub_unsigned(remainder),
          )
        } else {
          (quotient as $int, remainder as $int)
        }
      }

      /// `value / divisor` rounded to an integer with `mode`, the remainder of the division
      /// rounded toward zero, which has the sign of `value`, and whether `mode` rounded the
      /// quotient away from zero. Requires `divisor > 0`.
      pub(crate) const fn round_div(
        value: $int,
        divisor: $int,
        mode: RoundingMode,
      ) -> ($int, $int, bool) {
        let (quotient, remainder) = div_rem(value, divisor);
        // The sign of the value, which the quotient loses when it is zero.
        let negative = is_negative(value);
        let away = super::$uint::rounds_away(
          quotient.unsigned_abs(),
          remainder.unsigned_abs(),
          divisor.unsigned_abs(),
          negative,
          mode,
        );
        // Rounding away needs a nonzero remainder, so the divisor is at least 2 and `|quotient|`
        // at most half of `|value|`: one step further from zero does not overflow.
        let rounded = match (away, negative) {
          (false, _) => quotient,
          (true, false) => quotient + 1,
          (true, true) => quotient - 1,
        };
        (rounded, remainder, away)
      }

      /// Sign-extends `value` to two limbs.
      #[inline]
      pub(crate) const fn to_limbs(value: $int) -> [u64; 2] {
        let wide = value as i128;
        [wide as u64, (wide >> 64) as u64]
      }

      /// The two's complement integer in `limbs`, or `None` if it is not representable.
      #[inline]
      pub(crate) const fn checked_from_limbs(limbs: [u64; 2]) -> Option<$int> {
        let wide = native!(@u128 limbs) as i128;
        if $int::MIN as i128 <= wide && wide <= $int::MAX as i128 {
          Some(wide as $int)
        } else {
          None
        }
      }

      /// `2^(bits - 1) - 1`, the largest value of `bits` bits, or zero for zero bits. Requires
      /// `bits <= BITS`.
      #[inline]
      pub(crate) const fn max_of_bits(bits: u32) -> $int {
        // The shift below would be by `BITS` bits, which overflows.
        if bits == 0 {
          0
        } else {
          $int::MAX >> ($int::BITS - bits)
        }
      }

      /// `-2^(bits - 1)`, the smallest value of `bits` bits, or zero for zero bits. Requires
      /// `bits <= BITS`.
      #[inline]
      pub(crate) const fn min_of_bits(bits: u32) -> $int {
        // The arithmetic shift fills the vacated bits with copies of the sign bit. At zero bits it
        // would be by `BITS` bits, which overflows.
        if bits == 0 {
          0
        } else {
          $int::MIN >> ($int::BITS - bits)
        }
      }

      /// Returns `true` if `value` is within the range of `bits` bits, from `-2^(bits - 1)` to
      /// `2^(bits - 1) - 1`, or is zero for zero bits. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn fits_bits(value: $int, bits: u32) -> bool {
        min_of_bits(bits) <= value && value <= max_of_bits(bits)
      }

      /// `value` with every bit at index `bits - 1` or above set to bit `bits - 1`: the two's
      /// complement integer of `bits` bits in the low bits of `value`, or zero for zero bits.
      /// Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn sign_extend(value: $int, bits: u32) -> $int {
        // Zero bits hold only zero, and have no sign bit to copy. The shifts below would be by
        // `BITS` bits, which overflows.
        if bits == 0 {
          0
        } else {
          // The arithmetic shift right copies bit `bits - 1`, shifted to the top, into the bits
          // above it.
          (value << ($int::BITS - bits)) >> ($int::BITS - bits)
        }
      }

      /// `lhs + rhs + carry` wrapped to `bits` bits, and whether the exact sum is outside the range
      /// of `bits` bits. Requires `bits <= BITS` and both values within that range.
      #[inline]
      pub(crate) const fn carrying_add_bits(
        lhs: $int,
        rhs: $int,
        carry: bool,
        bits: u32,
      ) -> ($int, bool) {
        let (sum, overflow) = overflowing_add_bits(lhs, rhs, bits);
        if !carry {
          return (sum, overflow);
        }
        // Zero bits hold neither one nor minus one, so a carry is outside their range, as in the
        // lower layer.
        if bits == 0 {
          return (sum, true);
        }
        // One more is minus one less, and minus one is within the range from one bit.
        let (sum, stepped) = overflowing_sub_bits(sum, -1, bits);
        // The exact sum is outside the range exactly when one of the two steps is: both are only
        // for a sum of `MIN - 1`, which wraps to `MAX`, and one more is `MIN`.
        (sum, overflow != stepped)
      }

      /// `lhs - rhs - borrow` wrapped to `bits` bits, and whether the exact difference is outside
      /// the range of `bits` bits. Requires `bits <= BITS` and both values within that range.
      #[inline]
      pub(crate) const fn borrowing_sub_bits(
        lhs: $int,
        rhs: $int,
        borrow: bool,
        bits: u32,
      ) -> ($int, bool) {
        let (difference, overflow) = overflowing_sub_bits(lhs, rhs, bits);
        if !borrow {
          return (difference, overflow);
        }
        // Zero bits hold neither one nor minus one, so a borrow is outside their range, as in the
        // lower layer.
        if bits == 0 {
          return (difference, true);
        }
        // One less is minus one more, and minus one is within the range from one bit.
        let (difference, stepped) = overflowing_add_bits(difference, -1, bits);
        // The exact difference is outside the range exactly when one of the two steps is: both
        // are only for a difference of `MAX + 1`, which wraps to `MIN`, and one less is `MAX`.
        (difference, overflow != stepped)
      }

      /// `lhs + rhs` wrapped to `bits` bits, and whether the exact sum is outside the range of
      /// `bits` bits. Requires `bits <= BITS`, `lhs` within that range, and `rhs < 2^bits`.
      #[inline]
      pub(crate) const fn add_unsigned_bits(lhs: $int, rhs: $uint, bits: u32) -> ($int, bool) {
        let (sum, overflow) =
          overflowing_add_bits(lhs, super::$uint::cast_signed_bits(rhs, bits), bits);
        let top = super::$uint::bit(rhs, bits.wrapping_sub(1), bits);
        (sum, overflow != top)
      }

      /// `lhs - rhs` wrapped to `bits` bits, and whether the exact difference is outside the range
      /// of `bits` bits. Requires `bits <= BITS`, `lhs` within that range, and `rhs < 2^bits`.
      #[inline]
      pub(crate) const fn sub_unsigned_bits(lhs: $int, rhs: $uint, bits: u32) -> ($int, bool) {
        let (difference, overflow) =
          overflowing_sub_bits(lhs, super::$uint::cast_signed_bits(rhs, bits), bits);
        let top = super::$uint::bit(rhs, bits.wrapping_sub(1), bits);
        (difference, overflow != top)
      }

      /// The value of `2 * BITS` bits in two's complement whose halves are `low` and `high`, the
      /// low one first, with `addend` sign-extended to them and added. Requires the sum to be
      /// within the range of `2 * BITS` bits.
      #[inline]
      const fn add_to_pair(low: $uint, high: $uint, addend: $int) -> ($uint, $uint) {
        let (low, carry) = low.overflowing_add(addend.cast_unsigned());
        // The high half of a negative addend is all ones, minus one.
        (low, high.wrapping_add(carry as $uint).wrapping_sub((addend < 0) as $uint))
      }

      /// `lhs * rhs + carry + add` as two values of `bits` bits, the low one first: the sum modulo
      /// `2^bits`, unsigned, and the sum divided by `2^bits`, rounded down, within the range of
      /// `bits` bits. Requires `bits <= BITS` and the four values within that range, so that the
      /// sum is within the range of `2 * bits` bits.
      #[inline]
      pub(crate) const fn carrying_mul_add_bits(
        lhs: $int,
        rhs: $int,
        carry: $int,
        add: $int,
        bits: u32,
      ) -> ($uint, $int) {
        let (low, mut high) =
          super::$uint::carrying_mul_add(lhs.cast_unsigned(), rhs.cast_unsigned(), 0, 0);
        // A pattern read without a sign is its value plus `2^BITS` if it is negative, so the
        // product of the patterns is that of the values plus `2^BITS` times the pattern of an
        // operand for each negative other operand, modulo `2^(2 * BITS)`: each correction
        // subtracts the other operand, as it is, from the high half.
        if lhs < 0 {
          high = high.wrapping_sub(rhs.cast_unsigned());
        }
        if rhs < 0 {
          high = high.wrapping_sub(lhs.cast_unsigned());
        }
        let (low, high) = add_to_pair(low, high, carry);
        let (low, high) = add_to_pair(low, high, add);
        // The sum has `2 * bits` bits in two's complement, so the bits that the split takes from
        // index `bits` up are the quotient sign-extended.
        let (low, high) = super::$uint::split_bits(low, high, bits);
        (low, high.cast_signed())
      }

      /// `lhs * rhs + carry` as two values of `bits` bits, as [`carrying_mul_add_bits`] gives
      /// `lhs * rhs + carry + add`. Requires `bits <= BITS` and the three values within the range
      /// of `bits` bits.
      #[inline]
      pub(crate) const fn carrying_mul_bits(
        lhs: $int,
        rhs: $int,
        carry: $int,
        bits: u32,
      ) -> ($uint, $int) {
        carrying_mul_add_bits(lhs, rhs, carry, 0, bits)
      }

      /// The quotient and the remainder of `lhs / rhs` rounded toward zero, the remainder with the
      /// sign of `lhs`, and whether the quotient is outside the range of `bits` bits, as it is only
      /// for `MIN / -1`, whose quotient wraps to `MIN` with the remainder zero; or `None` if `rhs`
      /// is zero. Requires `bits <= BITS` and both values within that range.
      pub(crate) const fn div_rem_bits(
        lhs: $int,
        rhs: $int,
        bits: u32,
      ) -> Option<($int, $int, bool)> {
        match rhs {
          0 => None,
          // `lhs / -1` is `-lhs`. At a partial width `MIN / -1` does not overflow the native
          // integer, so the negation at the width detects it; at the full width the native
          // division would panic.
          -1 => {
            let (quotient, overflow) = overflowing_neg_bits(lhs, bits);
            Some((quotient, 0, overflow))
          }
          // With `|rhs| >= 2`, the native division cannot overflow.
          _ => Some((lhs / rhs, lhs % rhs, false)),
        }
      }

      /// The Euclidean quotient and remainder of `lhs / rhs`, the remainder never negative, and
      /// whether the quotient is outside the range of `bits` bits, as [`div_rem_bits`] gives them.
      pub(crate) const fn div_rem_euclid_bits(
        lhs: $int,
        rhs: $int,
        bits: u32,
      ) -> Option<($int, $int, bool)> {
        match rhs {
          // The remainder of a division by -1 is zero, so both divisions agree there.
          0 | -1 => div_rem_bits(lhs, rhs, bits),
          _ => Some((lhs.div_euclid(rhs), lhs.rem_euclid(rhs), false)),
        }
      }

      /// `lhs / rhs` rounded down, and whether it is outside the range of `bits` bits, as it is
      /// only for `MIN / -1`; or `None` if `rhs` is zero. Requires `bits <= BITS` and both values
      /// within that range.
      pub(crate) const fn div_floor_bits(lhs: $int, rhs: $int, bits: u32) -> Option<($int, bool)> {
        match div_rem_bits(lhs, rhs, bits) {
          // A remainder of the other sign than `rhs` needs `|rhs| >= 2`, and one less is in range.
          Some((quotient, remainder, _)) if remainder != 0 && (remainder < 0) != (rhs < 0) => {
            Some((quotient - 1, false))
          }
          Some((quotient, _, overflow)) => Some((quotient, overflow)),
          None => None,
        }
      }

      /// `lhs / rhs` rounded up, and whether it is outside the range of `bits` bits, as it is only
      /// for `MIN / -1`; or `None` if `rhs` is zero. Requires `bits <= BITS` and both values within
      /// that range.
      pub(crate) const fn div_ceil_bits(lhs: $int, rhs: $int, bits: u32) -> Option<($int, bool)> {
        match div_rem_bits(lhs, rhs, bits) {
          // A remainder of the sign of `rhs` needs `|rhs| >= 2`, and one more is in range.
          Some((quotient, remainder, _)) if remainder != 0 && (remainder < 0) == (rhs < 0) => {
            Some((quotient + 1, false))
          }
          Some((quotient, _, overflow)) => Some((quotient, overflow)),
          None => None,
        }
      }

      /// For a positive `rhs` the smallest multiple of `rhs` at least `lhs`, and for a negative
      /// `rhs` the largest at most `lhs`, wrapped to `bits` bits, and whether it is outside the
      /// range of `bits` bits; or `None` if `rhs` is zero. Requires `bits <= BITS` and both values
      /// within that range.
      pub(crate) const fn next_multiple_of_bits(
        lhs: $int,
        rhs: $int,
        bits: u32,
      ) -> Option<($int, bool)> {
        match rhs {
          0 => None,
          // Every value is a multiple of -1, and `MIN % -1` would overflow the native remainder.
          -1 => Some((lhs, false)),
          _ => {
            let remainder = lhs % rhs;
            // The remainder of the division rounded toward negative infinity, which has the sign
            // of `rhs`: a remainder of the other sign plus `rhs`, which then differ in sign.
            let rounded = if remainder != 0 && (remainder < 0) != (rhs < 0) {
              remainder + rhs
            } else {
              remainder
            };
            if rounded == 0 {
              Some((lhs, false))
            } else {
              // `rounded` has the sign of `rhs` and a smaller magnitude, so `rhs - rounded` is
              // within the range of `bits` bits.
              Some(overflowing_add_bits(lhs, rhs - rounded, bits))
            }
          }
        }
      }

      /// The square root of `value`, rounded down, or `None` if `value` is negative.
      #[inline]
      pub(crate) const fn checked_isqrt(value: $int) -> Option<$int> {
        value.checked_isqrt()
      }

      /// The `n`th root of `value`, rounded toward zero, or `None` if `n` is zero or `value` is
      /// negative and `n` even.
      pub(crate) const fn checked_nth_root(value: $int, n: u32) -> Option<$int> {
        if n == 0 || (value < 0 && n % 2 == 0) {
          return None;
        }
        // The root of the magnitude, which also holds that of `MIN`, is at most the magnitude, so
        // its negation is in range.
        let root = super::$uint::nth_root(value.unsigned_abs(), n);
        Some(if value < 0 {
          ZERO.wrapping_sub_unsigned(root)
        } else {
          root as $int
        })
      }

      /// `|lhs - rhs|` as an unsigned integer, which holds it.
      #[inline]
      pub(crate) const fn abs_diff(lhs: $int, rhs: $int) -> $uint {
        lhs.abs_diff(rhs)
      }

      /// Greatest common divisor of `|lhs|` and `|rhs|` as an unsigned integer, which also holds
      /// `|MIN|`: `0` when both are zero.
      #[inline]
      pub(crate) const fn gcd(lhs: $int, rhs: $int) -> $uint {
        super::$uint::gcd(lhs.unsigned_abs(), rhs.unsigned_abs())
      }

      /// Least common multiple of `|lhs|` and `|rhs|` as an unsigned integer if it is below
      /// `2^bits`, or `None` if it is `2^bits` or more: `Some(0)` when either operand is zero.
      /// Requires `bits <= BITS` and both values within the range of `bits` bits.
      #[inline]
      pub(crate) const fn checked_lcm_bits(lhs: $int, rhs: $int, bits: u32) -> Option<$uint> {
        super::$uint::checked_lcm_bits(lhs.unsigned_abs(), rhs.unsigned_abs(), bits)
      }

      /// Extended greatest common divisor `(gcd, x, y)` of `lhs` and `rhs`, with `gcd` unsigned
      /// and `x` and `y` signed satisfying `gcd = lhs * x + rhs * y` (and `(0, 0, 0)` when both
      /// operands are zero).
      #[inline]
      pub(crate) const fn extended_gcd(lhs: $int, rhs: $int) -> ($uint, $int, $int) {
        let (gcd, mut x, mut y) =
          super::$uint::extended_gcd(lhs.unsigned_abs(), rhs.unsigned_abs());
        if lhs < 0 {
          x = x.wrapping_neg();
        }
        if rhs < 0 {
          y = y.wrapping_neg();
        }
        (gcd, x, y)
      }

      /// `value` modulo `modulus`, the magnitude of a modulus, from zero to `modulus - 1`, as
      /// `rem_euclid` gives it. Requires `modulus != 0`.
      #[inline]
      const fn residue(value: $int, modulus: $uint) -> $uint {
        let magnitude = super::$uint::residue(value.unsigned_abs(), modulus);
        if value < 0 && magnitude != 0 {
          modulus - magnitude
        } else {
          magnitude
        }
      }

      /// `lhs + rhs` modulo `|modulus|`, from zero to `|modulus| - 1`, or `None` if `modulus` is
      /// zero.
      #[inline]
      pub(crate) const fn add_mod(lhs: $int, rhs: $int, modulus: $int) -> Option<$int> {
        let modulus = modulus.unsigned_abs();
        if modulus == 0 {
          return None;
        }
        let (lhs, rhs) = (residue(lhs, modulus), residue(rhs, modulus));
        match super::$uint::add_mod(lhs, rhs, modulus) {
          Some(sum) => Some(sum.cast_signed()),
          None => None,
        }
      }

      /// `lhs - rhs` modulo `|modulus|`, from zero to `|modulus| - 1`, or `None` if `modulus` is
      /// zero.
      #[inline]
      pub(crate) const fn sub_mod(lhs: $int, rhs: $int, modulus: $int) -> Option<$int> {
        let modulus = modulus.unsigned_abs();
        if modulus == 0 {
          return None;
        }
        let (lhs, rhs) = (residue(lhs, modulus), residue(rhs, modulus));
        match super::$uint::sub_mod(lhs, rhs, modulus) {
          Some(difference) => Some(difference.cast_signed()),
          None => None,
        }
      }

      /// `-value` modulo `|modulus|`, from zero to `|modulus| - 1`, or `None` if `modulus` is
      /// zero.
      #[inline]
      pub(crate) const fn neg_mod(value: $int, modulus: $int) -> Option<$int> {
        let modulus = modulus.unsigned_abs();
        if modulus == 0 {
          return None;
        }
        match super::$uint::neg_mod(residue(value, modulus), modulus) {
          Some(negation) => Some(negation.cast_signed()),
          None => None,
        }
      }

      /// `lhs * rhs` modulo `|modulus|`, from zero to `|modulus| - 1`, or `None` if `modulus` is
      /// zero.
      #[inline]
      pub(crate) const fn mul_mod(lhs: $int, rhs: $int, modulus: $int) -> Option<$int> {
        let modulus = modulus.unsigned_abs();
        if modulus == 0 {
          return None;
        }
        let (lhs, rhs) = (residue(lhs, modulus), residue(rhs, modulus));
        match super::$uint::mul_mod(lhs, rhs, modulus) {
          Some(product) => Some(product.cast_signed()),
          None => None,
        }
      }

      /// The inverse of `value` modulo `|modulus|`, from zero to `|modulus| - 1`, `Some(None)` if
      /// they have a common factor, or `None` if `modulus` is zero; zero at `|modulus| == 1`.
      #[inline]
      pub(crate) const fn inv_mod(value: $int, modulus: $int) -> Option<Option<$int>> {
        let modulus = modulus.unsigned_abs();
        if modulus == 0 {
          return None;
        }
        match super::$uint::inv_mod(residue(value, modulus), modulus) {
          Some(Some(inverse)) => Some(Some(inverse.cast_signed())),
          Some(None) => Some(None),
          None => None,
        }
      }

      /// `base^exp` modulo `|modulus|`, from zero to `|modulus| - 1`, a negative `exp` raising the
      /// inverse of `base` to `|exp|`: `Some(None)` if `exp` is negative and `base` has no inverse,
      /// or `None` if `modulus` is zero (zero at `|modulus| == 1`).
      #[inline]
      pub(crate) const fn pow_mod(base: $int, exp: $int, modulus: $int) -> Option<Option<$int>> {
        let modulus = modulus.unsigned_abs();
        if modulus == 0 {
          return None;
        }
        let mut base = residue(base, modulus);
        if exp < 0 {
          base = match super::$uint::inv_mod(base, modulus) {
            Some(Some(inverse)) => inverse,
            _ => return Some(None),
          };
        }
        match super::$uint::pow_mod(base, exp.unsigned_abs(), modulus) {
          Some(power) => Some(Some(power.cast_signed())),
          None => None,
        }
      }

      /// `!value`: every bit flipped, which keeps the copies of the sign, or zero for zero bits.
      #[inline]
      pub(crate) const fn not_bits(value: $int, bits: u32) -> $int {
        // Zero bits hold only zero, whose complement would be -1.
        if bits == 0 { 0 } else { !value }
      }

      /// The number of ones of `value` in `bits` bits, without the copies of the sign above them.
      /// Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn count_ones_bits(value: $int, bits: u32) -> u32 {
        super::$uint::zero_extend(value.cast_unsigned(), bits).count_ones()
      }

      /// The number of zeros of `value` from bit `bits - 1` down to its highest one: none for a
      /// negative value, and for a value at least zero those of the native integer less the
      /// `BITS - bits` zeros above the width. Requires `bits <= BITS` and `value` within the range
      /// of `bits` bits.
      #[inline]
      pub(crate) const fn leading_zeros_bits(value: $int, bits: u32) -> u32 {
        if value < 0 {
          0
        } else {
          value.leading_zeros() - ($int::BITS - bits)
        }
      }

      /// The number of zeros of `value` below its lowest one, or `bits` for zero: a value other
      /// than zero has a one below the copies of its sign.
      #[inline]
      pub(crate) const fn trailing_zeros_bits(value: $int, bits: u32) -> u32 {
        if value == 0 { bits } else { value.trailing_zeros() }
      }

      /// The number of ones of `value` from bit `bits - 1` down: for a negative value those of the
      /// native integer less the `BITS - bits` copies of the sign above the width, and none for a
      /// value at least zero. Requires `bits <= BITS` and `value` within the range of `bits` bits.
      #[inline]
      pub(crate) const fn leading_ones_bits(value: $int, bits: u32) -> u32 {
        if value < 0 {
          value.leading_ones() - ($int::BITS - bits)
        } else {
          0
        }
      }

      /// The number of ones of `value` from bit 0 up: `bits` for -1, and otherwise those of the
      /// native integer, since a value other than -1 has a zero below the copies of its sign.
      #[inline]
      pub(crate) const fn trailing_ones_bits(value: $int, bits: u32) -> u32 {
        if value == -1 { bits } else { value.trailing_ones() }
      }

      /// The index of the highest one of `value` in `bits` bits: the sign bit, `bits - 1`, for a
      /// negative value, or `None` for zero.
      #[inline]
      pub(crate) const fn highest_one_bits(value: $int, bits: u32) -> Option<u32> {
        if value < 0 {
          Some(bits - 1)
        } else {
          value.checked_ilog2()
        }
      }

      /// The index of the lowest one of `value`, or `None` for zero.
      #[inline]
      pub(crate) const fn lowest_one(value: $int) -> Option<u32> {
        if value == 0 {
          None
        } else {
          Some(value.trailing_zeros())
        }
      }

      /// `value` with only its highest one in `bits` bits: `MIN` for a negative value, whose
      /// highest one is the sign bit, or zero for zero. Requires `bits <= BITS` and `value` within
      /// the range of `bits` bits.
      #[inline]
      pub(crate) const fn isolate_highest_one_bits(value: $int, bits: u32) -> $int {
        // The logarithm is `None` for a value that is not positive.
        match value.checked_ilog2() {
          Some(log) => 1 << log,
          None if value < 0 => min_of_bits(bits),
          None => 0,
        }
      }

      /// `value` with only its lowest one, sign-extended from `bits` bits: `MIN` for `MIN`, whose
      /// lowest one is the sign bit, or zero for zero. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn isolate_lowest_one_bits(value: $int, bits: u32) -> $int {
        // The lowest one of `MIN` of a partial width is positive in the native integer.
        sign_extend(value & value.wrapping_neg(), bits)
      }

      /// The `bits` bits of `value` in reverse order, read in two's complement: old bit 0 is the
      /// new sign bit. Requires `bits <= BITS` and `value` within the range of `bits` bits.
      #[inline]
      pub(crate) const fn reverse_bits_bits(value: $int, bits: u32) -> $int {
        // The arithmetic shift copies the new sign bit, the old bit 0, into the bits above the
        // width. At zero bits it would be by `BITS` bits, which overflows.
        if bits == 0 {
          0
        } else {
          value.reverse_bits() >> ($int::BITS - bits)
        }
      }

      /// The `bits` bits of `value` rotated left by `n` places, read in two's complement, so that
      /// the rotation can change the sign. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn rotate_left_bits(value: $int, n: u32, bits: u32) -> $int {
        let pattern = super::$uint::zero_extend(value.cast_unsigned(), bits);
        sign_extend(
          super::$uint::rotate_left_bits(pattern, n, bits).cast_signed(),
          bits,
        )
      }

      /// The `bits` bits of `value` rotated right by `n` places, read in two's complement, as
      /// [`rotate_left_bits`] reads them.
      #[inline]
      pub(crate) const fn rotate_right_bits(value: $int, n: u32, bits: u32) -> $int {
        let pattern = super::$uint::zero_extend(value.cast_unsigned(), bits);
        sign_extend(
          super::$uint::rotate_right_bits(pattern, n, bits).cast_signed(),
          bits,
        )
      }

      /// `value << (rhs % bits)` wrapped to `bits` bits, whose bit `bits - 1` is the new sign, and
      /// whether `rhs >= bits`; zero bits overflow on every amount. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn overflowing_shl_bits(value: $int, rhs: u32, bits: u32) -> ($int, bool) {
        // Zero bits hold only zero, and take no remainder by zero.
        if bits == 0 {
          return (0, true);
        }
        let amount = if rhs < bits { rhs } else { rhs % bits };
        (sign_extend(value << amount, bits), rhs >= bits)
      }

      /// `value >> (rhs % bits)`, an arithmetic shift, and whether `rhs >= bits`, as
      /// [`overflowing_shl_bits`] gives them. Requires `value` within the range of `bits` bits.
      #[inline]
      pub(crate) const fn overflowing_shr_bits(value: $int, rhs: u32, bits: u32) -> ($int, bool) {
        if bits == 0 {
          return (0, true);
        }
        let amount = if rhs < bits { rhs } else { rhs % bits };
        (value >> amount, rhs >= bits)
      }

      /// `value << rhs` wrapped to `bits` bits, which is zero for `rhs >= bits`. Requires
      /// `bits <= BITS`.
      #[inline]
      pub(crate) const fn unbounded_shl_bits(value: $int, rhs: u32, bits: u32) -> $int {
        sign_extend(value.unbounded_shl(rhs), bits)
      }

      /// `value >> rhs`, an arithmetic shift, which is 0 or -1 for `rhs >= bits`: the bits of
      /// `value` from bit `bits - 1` up already copy the sign, so the width does not change it.
      #[inline]
      pub(crate) const fn unbounded_shr_bits(value: $int, rhs: u32, _bits: u32) -> $int {
        value.unbounded_shr(rhs)
      }

      /// `value << rhs` if every bit that the shift moves out of `bits` bits, and the new bit
      /// `bits - 1`, equal the sign, so that `>> rhs` gives `value` back, or `None` otherwise.
      /// Requires `bits <= BITS` and `value` within the range of `bits` bits.
      #[inline]
      pub(crate) const fn shl_exact_bits(value: $int, rhs: u32, bits: u32) -> Option<$int> {
        // `rhs` below the leading zeros or ones keeps the sign and every bit above it, and is
        // below `bits`.
        if rhs < leading_zeros_bits(value, bits) || rhs < leading_ones_bits(value, bits) {
          Some(value << rhs)
        } else {
          None
        }
      }

      /// `value >> rhs`, an arithmetic shift, if `rhs < bits` and the shift moves no one out, so
      /// that `<< rhs` gives `value` back, or `None` otherwise.
      #[inline]
      pub(crate) const fn shr_exact_bits(value: $int, rhs: u32, bits: u32) -> Option<$int> {
        if rhs < bits && rhs <= trailing_zeros_bits(value, bits) {
          Some(value >> rhs)
        } else {
          None
        }
      }

      /// The `bits` bits of `value`, its two's complement, as the unsigned integer of the same
      /// size. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn cast_unsigned_bits(value: $int, bits: u32) -> $uint {
        super::$uint::zero_extend(value.cast_unsigned(), bits)
      }

      /// `value` as an unsigned integer of `bits` bits, or zero if `value` is negative, which is
      /// when bit `bits - 1` is set. Requires `bits <= BITS` and `value` within the range of `bits`
      /// bits.
      #[inline]
      pub(crate) const fn saturating_cast_unsigned_bits(value: $int, bits: u32) -> $uint {
        if bit(value, bits.wrapping_sub(1), bits) {
          // A negative value saturates to zero.
          0
        } else {
          cast_unsigned_bits(value, bits)
        }
      }

      /// The bit at `index` of `value`, or `false` for `index >= bits`, which reads no copy of
      /// the sign.
      #[inline]
      pub(crate) const fn bit(value: $int, index: u32, bits: u32) -> bool {
        index < bits && (value >> index) & 1 == 1
      }

      /// Parses `src`, an optional `+` or `-` and the digits of `radix`, as a value of `bits` bits
      /// in two's complement, with the errors of the native `from_str_radix` from the left:
      /// `Empty` for no bytes and `InvalidDigit` for a lone sign, and at each digit, as the native
      /// parser reads it, the product by `radix` first, then `InvalidDigit` for a byte that is not
      /// a digit, then `PosOverflow` once the product or the sum is above `2^(bits - 1) - 1`, or
      /// after `-`, which subtracts the digits, `NegOverflow` once the product or the difference is
      /// below `-2^(bits - 1)`. Zero bits hold only zero. Requires `2 <= radix <= 36` and
      /// `bits <= BITS`.
      pub(crate) const fn from_str_radix_bits(
        src: &[u8],
        radix: u32,
        bits: u32,
      ) -> Result<$int, ParseIntError> {
        let (negative, digits) = match src {
          [] => return Err(parse_errors::EMPTY),
          [b'+' | b'-'] => return Err(parse_errors::INVALID_DIGIT),
          [b'+', digits @ ..] => (false, digits),
          [b'-', digits @ ..] => (true, digits),
          digits => (false, digits),
        };
        let (min, max) = (min_of_bits(bits), max_of_bits(bits));
        let mut value: $int = 0;
        let mut i = 0;
        while i < digits.len() {
          // `radix` is at most 36, which every native integer holds.
          let product = value.checked_mul(radix as $int);
          let digit = match super::$uint::digit_value(digits[i], radix) {
            Some(digit) => digit as $int,
            None => return Err(parse_errors::INVALID_DIGIT),
          };
          value = match (product, negative) {
            (Some(product), false) => match product.checked_add(digit) {
              Some(sum) if sum <= max => sum,
              _ => return Err(parse_errors::POS_OVERFLOW),
            },
            (Some(product), true) => match product.checked_sub(digit) {
              Some(difference) if difference >= min => difference,
              _ => return Err(parse_errors::NEG_OVERFLOW),
            },
            (None, _) => return Err(parse_errors::overflow(negative)),
          };
          i += 1;
        }
        Ok(value)
      }

      /// `value` with the bit at `index` set if `set`, and cleared otherwise, sign-extended from
      /// `bits` bits, so that a change of the sign bit changes its copies, or `None` for
      /// `index >= bits`. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn with_bit(value: $int, index: u32, set: bool, bits: u32) -> Option<$int> {
        if index >= bits {
          return None;
        }
        let mask: $int = 1 << index;
        let changed = if set { value | mask } else { value & !mask };
        Some(sign_extend(changed, bits))
      }

      /// The byte of the two's complement of `value` at `index`, that of the unsigned integer of
      /// its bits. Requires `index < BITS / 8`.
      #[inline]
      pub(crate) const fn byte_at(value: $int, index: usize) -> u8 {
        super::$uint::byte_at(value.cast_unsigned(), index)
      }

      /// The 64-bit word of `value` at `index` in two's complement, its bits from `64 * index` to
      /// `64 * index + 63`: copies of the sign beyond the integer.
      #[inline]
      pub(crate) const fn word(value: $int, index: usize) -> u64 {
        // Every native integer has at most the two words of an `i128`.
        let wide = value as i128;
        match index {
          0 => wide as u64,
          1 => (wide >> 64) as u64,
          // The arithmetic shift copies the sign into every bit.
          _ => (wide >> 127) as u64,
        }
      }

      /// Compares `value` with `rhs`, as integers: a negative `value` is below every `rhs`.
      #[inline]
      pub(crate) const fn compare_u128(value: $int, rhs: u128) -> Ordering {
        if value < 0 {
          Ordering::Less
        } else {
          order::cmp_u128(value as u128, rhs)
        }
      }

      /// Compares `value` with `rhs`, as integers.
      #[inline]
      pub(crate) const fn compare_i128(value: $int, rhs: i128) -> Ordering {
        order::cmp_i128(value as i128, rhs)
      }

      /// `rounded`, a float rounded to an integer, as a value of `bits` bits in two's complement,
      /// or the error of a value outside their range: `NegOverflow` below `-2^(bits - 1)`, and
      /// `PosOverflow` above `2^(bits - 1) - 1`. Requires `bits <= BITS`.
      pub(crate) const fn place_magnitude(
        rounded: Rounded,
        bits: u32,
      ) -> Result<$int, FromFloatError> {
        match float::check_range(rounded, bits, true) {
          Ok(()) => {
            // The magnitude is at most `2^(bits - 1)`, which the unsigned integer of the same size
            // holds.
            let magnitude = (rounded.significand as $uint).unbounded_shl(rounded.shift);
            Ok(if rounded.negative {
              ZERO.wrapping_sub_unsigned(magnitude)
            } else {
              magnitude as $int
            })
          }
          Err(error) => Err(error),
        }
      }

      /// Writes the low `out.len()` bytes of the two's complement of `value` to `out`, least
      /// significant first, or most significant first if `big_endian`: those of the unsigned
      /// integer of its bits. Requires `out.len() <= BITS / 8`.
      #[inline]
      pub(crate) const fn write_bytes(value: $int, out: &mut [u8], big_endian: bool) {
        super::$uint::write_bytes(value.cast_unsigned(), out, big_endian);
      }

      /// The integer in `bytes`, least significant byte first, or most significant first if
      /// `big_endian`, in two's complement of `8 * bytes.len()` bits, as a value of `bits` bits,
      /// or `None` if it is outside their range, whatever the number of bytes. No bytes are zero,
      /// and zero bits hold only zero. Requires `bits <= BITS`.
      pub(crate) const fn checked_read_bytes(
        bytes: &[u8],
        big_endian: bool,
        bits: u32,
      ) -> Option<$int> {
        if slice::fits_bits(bytes, big_endian, bits, true) {
          let fill = slice::fill(bytes, big_endian, true);
          Some(super::$uint::read_bytes(bytes, big_endian, fill).cast_signed())
        } else {
          None
        }
      }

      /// The integer in `bytes`, read as [`checked_read_bytes`] reads it, reduced modulo
      /// `2^bits` into the range of `bits` bits, or zero for zero bits. Requires `bits <= BITS`.
      #[inline]
      pub(crate) const fn wrapping_read_bytes(bytes: &[u8], big_endian: bool, bits: u32) -> $int {
        let fill = slice::fill(bytes, big_endian, true);
        sign_extend(
          super::$uint::read_bytes(bytes, big_endian, fill).cast_signed(),
          bits,
        )
      }

      /// The integer in `bytes`, read as [`checked_read_bytes`] reads it, or the bound of the
      /// range of `bits` bits that it passes: the smallest value below the range, which only a
      /// negative integer is, and the largest above it. Requires `bits <= BITS`.
      pub(crate) const fn saturating_read_bytes(
        bytes: &[u8],
        big_endian: bool,
        bits: u32,
      ) -> $int {
        match checked_read_bytes(bytes, big_endian, bits) {
          Some(value) => value,
          None if slice::fill(bytes, big_endian, true) != 0 => min_of_bits(bits),
          None => max_of_bits(bits),
        }
      }

      /// Bits `start..start + bits` of `source` in two's complement, sign-extended to `BITS`
      /// bits, or zero at zero bits: bit `start + k` of `source` becomes bit `k`, and bit
      /// `bits - 1` is copied above it. Requires `bits <= BITS` and `start + bits <= 128`.
      #[inline]
      pub(crate) const fn extract_bits(source: u128, start: u32, bits: u32) -> $int {
        sign_extend(source.unbounded_shr(start) as $int, bits)
      }

      /// The low `bits / 8` bytes of `value` in reverse order, read in two's complement: the
      /// reversal of the bytes of the native integer, which moves the copies of the sign from
      /// above the width to below it, shifted down by them with the arithmetic shift, which
      /// copies the new sign bit, the top bit of the old low byte, above the width. Requires
      /// `bits` to be a multiple of 8, `bits <= BITS` and `value` within the range of `bits` bits.
      #[inline]
      pub(crate) const fn swap_bytes_bits(value: $int, bits: u32) -> $int {
        // The shift below would be by `BITS` bits at zero bits, which overflows.
        if bits == 0 {
          0
        } else {
          value.swap_bytes() >> ($int::BITS - bits)
        }
      }

      native!(@bits $int, sign_extend);
    }
  };
  (@shared $int:ident) => {
    pub(crate) const ZERO: $int = 0;

    #[inline]
    pub(crate) const fn is_zero(value: $int) -> bool {
      value == 0
    }

    /// The non-zero storage of `value`, which is not zero. Panics if it is zero: the non-zero
    /// integers pass only a value that is not zero, such as a product of values that are not.
    #[inline]
    pub(crate) const fn known_nonzero(value: $int) -> core::num::NonZero<$int> {
      match core::num::NonZero::new(value) {
        Some(value) => value,
        None => panic!("a non-zero result is zero"),
      }
    }

    #[inline]
    pub(crate) const fn is_positive(value: $int) -> bool {
      value > 0
    }

    /// Returns `true` if `value` is one.
    #[inline]
    pub(crate) const fn is_one(value: $int) -> bool {
      value == 1
    }

    #[inline]
    pub(crate) const fn le(lhs: $int, rhs: $int) -> bool {
      lhs <= rhs
    }

    #[inline]
    pub(crate) const fn checked_add(lhs: $int, rhs: $int) -> Option<$int> {
      lhs.checked_add(rhs)
    }

    #[inline]
    pub(crate) const fn checked_sub(lhs: $int, rhs: $int) -> Option<$int> {
      lhs.checked_sub(rhs)
    }

    /// `lhs * rhs`. Requires the product to be representable.
    #[inline]
    pub(crate) const fn mul(lhs: $int, rhs: $int) -> $int {
      lhs * rhs
    }

    /// Quotient and remainder of `lhs / rhs`, rounding toward zero. For a signed type, as with `/`
    /// and `%`, the remainder has the sign of `lhs`. Requires `rhs != 0`, and for a signed type
    /// not `lhs == MIN` with `rhs == -1`.
    #[inline]
    pub(crate) const fn div_rem(lhs: $int, rhs: $int) -> ($int, $int) {
      (lhs / rhs, lhs % rhs)
    }

    /// `10^exp`. Requires `10^exp` to be representable.
    #[inline]
    pub(crate) const fn pow10(exp: u32) -> $int {
      (10 as $int).pow(exp)
    }

    /// `10^digits - 1`, the largest magnitude with `digits` decimal digits. Requires `10^digits`
    /// to be representable.
    #[inline]
    pub(crate) const fn max_magnitude(digits: u32) -> $int {
      pow10(digits) - 1
    }

    /// `value * 10^exp`. Requires the product to be representable.
    #[inline]
    pub(crate) const fn mul_pow10(value: $int, exp: u32) -> $int {
      value * pow10(exp)
    }

    /// Appends the ASCII digits in `bytes[start..end]` to `value`, computing `value * 10 + d` for
    /// each digit `d` and skipping every other byte, such as the separators `_` and `.`. Requires
    /// a representable result.
    pub(crate) const fn push_digits(
      mut value: $int,
      bytes: &[u8],
      start: usize,
      end: usize,
    ) -> $int {
      let mut i = start;
      while i < end {
        let byte = bytes[i];
        if byte.is_ascii_digit() {
          value = value * 10 + (byte - b'0') as $int;
        }
        i += 1;
      }
      value
    }

    /// Truncates `limbs`, a 128-bit integer, to this type. Requires its value, read as two's
    /// complement for a signed type, to be representable.
    #[inline]
    pub(crate) const fn from_limbs(limbs: [u64; 2]) -> $int {
      native!(@u128 limbs) as $int
    }

    /// `(lhs + rhs) / 2` rounded toward zero, which cannot overflow.
    #[inline]
    pub(crate) const fn midpoint(lhs: $int, rhs: $int) -> $int {
      lhs.midpoint(rhs)
    }

    /// The bits of the float of `format` nearest to `value`, ties to even, which `as` gives: the
    /// infinity of the sign of `value` beyond the range of the float, and `+0.0` for zero.
    #[inline]
    pub(crate) const fn float_bits(value: $int, format: FloatFormat) -> u64 {
      match format {
        FloatFormat::F64 => (value as f64).to_bits(),
        FloatFormat::F32 => (value as f32).to_bits() as u64,
      }
    }

    /// The logarithm of `value` to the base `base`, rounded down, or `None` if `value` is not
    /// positive or `base` is below 2.
    #[inline]
    pub(crate) const fn checked_ilog(value: $int, base: $int) -> Option<u32> {
      value.checked_ilog(base)
    }

    /// The base-2 logarithm of `value` rounded down, or `None` if `value` is not positive.
    #[inline]
    pub(crate) const fn checked_ilog2(value: $int) -> Option<u32> {
      value.checked_ilog2()
    }

    /// The base-10 logarithm of `value` rounded down, or `None` if `value` is not positive.
    #[inline]
    pub(crate) const fn checked_ilog10(value: $int) -> Option<u32> {
      value.checked_ilog10()
    }

    /// `lhs & rhs`.
    #[inline]
    pub(crate) const fn and(lhs: $int, rhs: $int) -> $int {
      lhs & rhs
    }

    /// `lhs | rhs`.
    #[inline]
    pub(crate) const fn or(lhs: $int, rhs: $int) -> $int {
      lhs | rhs
    }

    /// `lhs ^ rhs`.
    #[inline]
    pub(crate) const fn xor(lhs: $int, rhs: $int) -> $int {
      lhs ^ rhs
    }
  };
  (@u128 $limbs:ident) => {
    $limbs[0] as u128 | ($limbs[1] as u128) << 64
  };
  // The arithmetic at a width of `bits` bits, which wraps the result of the native operation
  // with `$extend`, `zero_extend` or `sign_extend`. The operands have `bits` bits, so the result
  // overflows `bits` bits when the native operation overflows or when wrapping changes it.
  (@bits $int:ident, $extend:ident) => {
    /// `lhs + rhs` wrapped to `bits` bits, and whether the exact sum is outside the range of
    /// `bits` bits. Requires `bits <= BITS` and both values within that range.
    #[inline]
    pub(crate) const fn overflowing_add_bits(lhs: $int, rhs: $int, bits: u32) -> ($int, bool) {
      let (raw, overflow) = lhs.overflowing_add(rhs);
      let wrapped = $extend(raw, bits);
      (wrapped, overflow || wrapped != raw)
    }

    /// `lhs - rhs` wrapped to `bits` bits, and whether the exact difference is outside the range
    /// of `bits` bits. Requires `bits <= BITS` and both values within that range.
    #[inline]
    pub(crate) const fn overflowing_sub_bits(lhs: $int, rhs: $int, bits: u32) -> ($int, bool) {
      let (raw, overflow) = lhs.overflowing_sub(rhs);
      let wrapped = $extend(raw, bits);
      (wrapped, overflow || wrapped != raw)
    }

    /// `lhs * rhs` wrapped to `bits` bits, and whether the exact product is outside the range of
    /// `bits` bits. Requires `bits <= BITS` and both values within that range.
    #[inline]
    pub(crate) const fn overflowing_mul_bits(lhs: $int, rhs: $int, bits: u32) -> ($int, bool) {
      let (raw, overflow) = lhs.overflowing_mul(rhs);
      let wrapped = $extend(raw, bits);
      (wrapped, overflow || wrapped != raw)
    }

    /// `-value` wrapped to `bits` bits, and whether the exact negation is outside the range of
    /// `bits` bits. Requires `bits <= BITS` and `value` within that range.
    #[inline]
    pub(crate) const fn overflowing_neg_bits(value: $int, bits: u32) -> ($int, bool) {
      let (raw, overflow) = value.overflowing_neg();
      let wrapped = $extend(raw, bits);
      (wrapped, overflow || wrapped != raw)
    }

    /// `base^exp` wrapped to `bits` bits, and whether the exact power is outside the range of
    /// `bits` bits. Requires `bits <= BITS` and `base` within that range. The native integer holds
    /// one, so `base^0` overflows only a width that does not: zero bits, and one signed bit.
    #[inline]
    pub(crate) const fn overflowing_pow_bits(base: $int, exp: u32, bits: u32) -> ($int, bool) {
      let (raw, overflow) = base.overflowing_pow(exp);
      let wrapped = $extend(raw, bits);
      (wrapped, overflow || wrapped != raw)
    }

    /// `lhs / rhs` if `rhs` divides `lhs` and the quotient is within the range of `bits` bits, or
    /// `None` if `rhs` is zero, the division leaves a remainder, or the quotient is outside that
    /// range, as only that of `MIN / -1` is. Requires `bits <= BITS` and both values within that
    /// range.
    #[inline]
    pub(crate) const fn checked_div_exact_bits(lhs: $int, rhs: $int, bits: u32) -> Option<$int> {
      match div_rem_bits(lhs, rhs, bits) {
        Some((quotient, 0, false)) => Some(quotient),
        _ => None,
      }
    }
  };
}

native!(unsigned u8 => i8, b8);
native!(unsigned u16 => i16, b16);
native!(unsigned u32 => i32, b32);
native!(unsigned u64 => i64, b64);
native!(unsigned u128 => i128, b128);

native!(signed i8 => u8);
native!(signed i16 => u16);
native!(signed i32 => u32);
native!(signed i64 => u64);
native!(signed i128 => u128);

macro_rules! wide {
  (unsigned $uint:ident: $limbs:literal) => {
    #[doc = concat!(
      "Lower layer for `",
      stringify!($uint),
      "`, over `[u64; ",
      stringify!($limbs),
      "]`."
    )]
    pub(crate) mod $uint {
      use super::unsigned::b64;
      use crate::{$uint, rounding::RoundingMode};

      wide!(@shared $uint, b64, $limbs);
    }
  };
  (signed $int:ident: $limbs:literal) => {
    #[doc = concat!(
      "Upper layer for `",
      stringify!($int),
      "`, over `[u64; ",
      stringify!($limbs),
      "]` in two's complement."
    )]
    pub(crate) mod $int {
      use super::signed::b64;
      use crate::{$int, rounding::RoundingMode};

      wide!(@shared $int, b64, $limbs);

      #[inline]
      pub(crate) const fn is_negative(value: &$int) -> bool {
        b64::is_negative(value.as_limbs())
      }

      /// `-value`. Requires `value != MIN`.
      #[inline]
      pub(crate) const fn neg(value: &$int) -> $int {
        $int::from_limbs(b64::neg(value.as_limbs()))
      }

      /// `|value|`. Requires `value != MIN`.
      #[inline]
      pub(crate) const fn abs(value: &$int) -> $int {
        $int::from_limbs(b64::abs(value.as_limbs()))
      }
    }
  };
  (@shared $ty:ident, $layer:ident, $limbs:literal) => {
    pub(crate) const ZERO: $ty = $ty::ZERO;

    #[inline]
    pub(crate) const fn is_zero(value: &$ty) -> bool {
      $layer::is_zero(value.as_limbs())
    }

    #[inline]
    pub(crate) const fn is_positive(value: &$ty) -> bool {
      $layer::is_positive(value.as_limbs())
    }

    #[inline]
    pub(crate) const fn le(lhs: &$ty, rhs: &$ty) -> bool {
      $layer::le(lhs.as_limbs(), rhs.as_limbs())
    }

    #[inline]
    pub(crate) const fn checked_add(lhs: &$ty, rhs: &$ty) -> Option<$ty> {
      match $layer::checked_add(lhs.as_limbs(), rhs.as_limbs()) {
        Some(sum) => Some($ty::from_limbs(sum)),
        None => None,
      }
    }

    #[inline]
    pub(crate) const fn checked_sub(lhs: &$ty, rhs: &$ty) -> Option<$ty> {
      match $layer::checked_sub(lhs.as_limbs(), rhs.as_limbs()) {
        Some(difference) => Some($ty::from_limbs(difference)),
        None => None,
      }
    }

    /// `10^exp`. Requires `10^exp` to be representable.
    #[inline]
    pub(crate) const fn pow10(exp: u32) -> $ty {
      $ty::from_limbs($layer::pow10(exp))
    }

    /// `10^digits - 1`, the largest magnitude with `digits` decimal digits. Requires `10^digits`
    /// to be representable.
    #[inline]
    pub(crate) const fn max_magnitude(digits: u32) -> $ty {
      $ty::from_limbs($layer::max_magnitude(digits))
    }

    /// `value * 10^exp`. Requires the product to be representable.
    #[inline]
    pub(crate) const fn mul_pow10(value: &$ty, exp: u32) -> $ty {
      $ty::from_limbs($layer::mul_pow10(value.as_limbs(), exp))
    }

    /// Quotient and remainder of `lhs / rhs`, rounding toward zero. For a signed type, as with `/`
    /// and `%`, the remainder has the sign of `lhs`. Requires `rhs != 0`, and for a signed type
    /// not `lhs == MIN` with `rhs == -1`.
    #[inline]
    pub(crate) const fn div_rem(lhs: &$ty, rhs: &$ty) -> ($ty, $ty) {
      let (quotient, remainder) = $layer::div_rem(lhs.as_limbs(), rhs.as_limbs());
      ($ty::from_limbs(quotient), $ty::from_limbs(remainder))
    }

    /// `value / divisor` rounded to an integer with `mode`, the remainder of the division rounded
    /// toward zero, which for a signed type has the sign of `value`, and whether `mode` rounded the
    /// quotient away from zero. Requires `divisor > 0`.
    #[inline]
    pub(crate) const fn round_div(
      value: &$ty,
      divisor: &$ty,
      mode: RoundingMode,
    ) -> ($ty, $ty, bool) {
      let (rounded, remainder, away) =
        $layer::round_div(value.as_limbs(), divisor.as_limbs(), mode);
      ($ty::from_limbs(rounded), $ty::from_limbs(remainder), away)
    }

    /// Writes the decimal digits of `|value|` to the end of `buf`, without leading zeros (zero
    /// is a single `0`), and returns the index of the first digit. Requires `buf` to hold the
    /// digits of `|value|`.
    #[inline]
    pub(crate) const fn write_digits(value: &$ty, buf: &mut [u8]) -> usize {
      $layer::write_digits_into(value.as_limbs(), buf)
    }

    /// Appends the ASCII digits in `bytes[start..end]` to `value`, computing `value * 10 + d` for
    /// each digit `d` and skipping every other byte, such as the separators `_` and `.`. Requires
    /// `value` not to be negative and a representable result.
    #[inline]
    pub(crate) const fn push_digits(value: &$ty, bytes: &[u8], start: usize, end: usize) -> $ty {
      $ty::from_limbs($layer::push_digits(value.as_limbs(), bytes, start, end))
    }

    #[inline]
    pub(crate) const fn from_limbs(value: [u64; $limbs]) -> $ty {
      $ty::from_limbs(value)
    }

    /// Every bit pattern is a value, so this always succeeds.
    #[inline]
    pub(crate) const fn checked_from_limbs(value: [u64; $limbs]) -> Option<$ty> {
      Some($ty::from_limbs(value))
    }
  };
}

wide!(unsigned u192: 3);
wide!(unsigned u256: 4);
wide!(unsigned u320: 5);
wide!(unsigned u384: 6);
wide!(unsigned u448: 7);
wide!(unsigned u512: 8);
wide!(unsigned u576: 9);
wide!(unsigned u640: 10);
wide!(unsigned u704: 11);
wide!(unsigned u768: 12);
wide!(unsigned u832: 13);
wide!(unsigned u896: 14);
wide!(unsigned u960: 15);
wide!(unsigned u1024: 16);

wide!(signed i192: 3);
wide!(signed i256: 4);
wide!(signed i320: 5);
wide!(signed i384: 6);
wide!(signed i448: 7);
wide!(signed i512: 8);
wide!(signed i576: 9);
wide!(signed i640: 10);
wide!(signed i704: 11);
wide!(signed i768: 12);
wide!(signed i832: 13);
wide!(signed i896: 14);
wide!(signed i960: 15);
wide!(signed i1024: 16);

#[cfg(test)]
mod tests;
