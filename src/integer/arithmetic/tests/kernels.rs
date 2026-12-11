//! The division of the limb layers at the lengths where it runs on the widest storages, through the
//! operators of `Uint`, against `num-bigint`. The widest storages run in the `Full` tier, an
//! optimized build: CI's optimized run of the tests selects `integer::arithmetic`, which reaches
//! this file and not the limb layers' own tests.

use typenum::{U2048, U16384, U32768, U65536};

use super::*;

/// The pairs (dividend, divisor) of `bits`-bit values in limbs of `limb_bits`: for each divisor
/// length at `stride` from one limb, a divisor whose top limb is all ones, 1, which takes the
/// largest normalization shift, or a draw, in turn, by a dividend of the full width; for each pair
/// of a dividend length and a divisor length no longer at `pair_stride`, both from one limb, draws
/// of those lengths; and `MAX / MAX`, `MAX / (MAX >> limb_bits)`, `MAX / 2^(bits - 1)` and
/// `2^(bits - 1) / (MAX >> 1)`. The draws come from a xorshift generator seeded by the width and
/// the limb's bits, as `big_samples` makes them, so that a failure replays from the arguments.
fn division_pairs(
  bits: u32,
  limb_bits: u32,
  stride: usize,
  pair_stride: usize,
) -> Vec<(BigInt, BigInt)> {
  let mut state = 0x5eed_d1f5_u64 ^ u64::from(bits) ^ (u64::from(limb_bits) << 32);
  let mut word = move || {
    state ^= state >> 12;
    state ^= state << 25;
    state ^= state >> 27;
    state.wrapping_mul(0x2545_f491_4f6c_dd1d)
  };
  // A draw below `2^(limb_bits * limbs)`.
  let mut below = |limbs: u32| {
    let width = limb_bits * limbs;
    let words: Vec<u64> = (0..width.div_ceil(64)).map(|_| word()).collect();
    bigint::from_limbs(&words, false) >> (64 * words.len() as u32 - width)
  };
  let one = BigInt::from(1u8);
  let limbs = bits / limb_bits;
  let mut pairs = Vec::new();
  for length in (1..=limbs).step_by(stride) {
    let shift = limb_bits * (length - 1);
    let top = match length % 3 {
      0 => bigint::max(limb_bits, false),
      1 => one.clone(),
      _ => below(1) | &one,
    };
    let divisor = below(length - 1) | (top << shift);
    let dividend = below(limbs) | (&one << (bits - limb_bits));
    pairs.push((dividend, divisor));
  }
  for long in (1..=limbs).step_by(pair_stride) {
    for short in (1..=long).step_by(pair_stride) {
      let dividend = below(long) | (&one << (limb_bits * (long - 1)));
      let divisor = below(short) | (&one << (limb_bits * (short - 1)));
      pairs.push((dividend, divisor));
    }
  }
  let max = bigint::max(bits, false);
  let half = &one << (bits - 1);
  pairs.extend([
    (max.clone(), max.clone()),
    (max.clone(), &max >> limb_bits),
    (max.clone(), half.clone()),
    (half, &max >> 1u32),
  ]);
  pairs
}

/// Checks `x / y`, `x % y` and `x.checked_div(&y)` of `T` at every pair of `pairs` against
/// `num-bigint`. The values live in a `Vec`, and the function holds one storage type, whose array
/// is 8 KiB at 65536 bits.
#[inline(never)]
fn check_divisions<T>(pairs: &[(BigInt, BigInt)])
where
  T: Big + CheckedOps + Div<Output = T> + Rem<Output = T>,
{
  let values: Vec<(T, T)> = pairs
    .iter()
    .map(|(a, b)| (T::from_big(a), T::from_big(b)))
    .collect();
  for ((a, b), (x, y)) in pairs.iter().zip(&values) {
    let (quotient, remainder) = (a / b, a % b);
    assert_eq!((*x / *y).to_big(), quotient, "{a} / {b}");
    assert_eq!((*x % *y).to_big(), remainder, "{a} % {b}");
    assert_eq!(
      x.checked_div(y).map(Big::to_big),
      Some(quotient),
      "{a} / {b}"
    );
  }
}

/// `Uint<U65536>`, in 1024 limbs of 64 bits: every divisor length, and pairs at a stride of 37.
#[inline(never)]
fn divide_u65536() {
  check_divisions::<Uint<U65536>>(&division_pairs(65536, 64, 1, 37));
}

/// `Uint<U65536>` in 512 limbs of 128 bits: every divisor length, and pairs at a stride of 37.
#[inline(never)]
fn divide_u65536_in_u128_limbs() {
  check_divisions::<Uint<U65536, [u128; 512]>>(&division_pairs(65536, 128, 1, 37));
}

/// `Uint<U16384>` in 2048 limbs of 8 bits: divisor lengths at a stride of 3, and pairs at a stride
/// of 73.
#[inline(never)]
fn divide_u16384_in_u8_limbs() {
  check_divisions::<Uint<U16384, [u8; 2048]>>(&division_pairs(16384, 8, 3, 73));
}

/// `Uint<U4096>`, in 64 limbs of 64 bits: every divisor length, and pairs at a stride of 5.
#[inline(never)]
fn divide_u4096() {
  check_divisions::<Uint<U4096>>(&division_pairs(4096, 64, 1, 5));
}

/// `Uint<U4096>` in 32 limbs of 128 bits: every divisor length, and pairs at a stride of 5.
#[inline(never)]
fn divide_u4096_in_u128_limbs() {
  check_divisions::<Uint<U4096, [u128; 32]>>(&division_pairs(4096, 128, 1, 5));
}

/// `Uint<U1024>` in 128 limbs of 8 bits: every divisor length, and pairs at a stride of 5.
#[inline(never)]
fn divide_u1024_in_u8_limbs() {
  check_divisions::<Uint<U1024, [u8; 128]>>(&division_pairs(1024, 8, 1, 5));
}

/// `Uint<U256>`, in 4 limbs of 64 bits: the divisor lengths 1 and 4, and their pairs.
#[inline(never)]
fn divide_u256() {
  check_divisions::<Uint<U256>>(&division_pairs(256, 64, 3, 3));
}

/// Every function above is compiled in every tier, so that each build of the tests evaluates the
/// constants of the division at 1024, 512 and 2048 limbs, and runs in its tier. The two storages of
/// 4096 bits of the `Debug` tier pass the local buffer of the division, so their short pairs divide
/// in it and their long ones in the arrays; the storage of 1024 bits in limbs of 8 bits does not
/// pass it.
#[test]
fn division_at_every_length_of_the_widest_storages() {
  match tier() {
    Tier::Full => {
      divide_u65536();
      divide_u65536_in_u128_limbs();
      divide_u16384_in_u8_limbs();
    }
    Tier::Debug => {
      divide_u4096();
      divide_u4096_in_u128_limbs();
      divide_u1024_in_u8_limbs();
    }
    Tier::Miri => divide_u256(),
  }
}

/// Pairs `(lhs, rhs)` and power bases for `bits`-bit unsigned values in limbs of `limb_bits`,
/// seeded deterministically as [`division_pairs`]: equal significant lengths at `stride`, pairs of
/// lengths at `pair_stride`, `MAX * MAX`, `(2^(bits / 2) - 1)^2`, and power bases at `pow_stride`.
fn product_inputs(
  bits: u32,
  limb_bits: u32,
  stride: usize,
  pair_stride: usize,
  pow_stride: usize,
) -> (Vec<(BigInt, BigInt)>, Vec<BigInt>) {
  let mut state = 0x5eed_0070_u64 ^ u64::from(bits) ^ (u64::from(limb_bits) << 32);
  let mut word = move || {
    state ^= state >> 12;
    state ^= state << 25;
    state ^= state >> 27;
    state.wrapping_mul(0x2545_f491_4f6c_dd1d)
  };
  let mut below = |limbs: u32| {
    let width = limb_bits * limbs;
    let words: Vec<u64> = (0..width.div_ceil(64)).map(|_| word()).collect();
    bigint::from_limbs(&words, false) >> (64 * words.len() as u32 - width)
  };
  let one = BigInt::from(1u8);
  let limbs = (bits / limb_bits) as usize;
  let mut pairs = Vec::new();
  for length in (1..=limbs).step_by(stride) {
    let len = length as u32;
    let a = below(len) | (&one << (limb_bits * (len - 1)));
    let b = below(len) | (&one << (limb_bits * (len - 1)));
    pairs.push((a, b));
  }
  for long in (1..=limbs).step_by(pair_stride) {
    for short in (1..=long).step_by(pair_stride) {
      let a = below(long as u32) | (&one << (limb_bits * (long as u32 - 1)));
      let b = below(short as u32) | (&one << (limb_bits * (short as u32 - 1)));
      pairs.push((a, b));
    }
  }
  let max = bigint::max(bits, false);
  let half_max = (&one << (bits / 2)) - &one;
  pairs.push((max.clone(), max));
  pairs.push((half_max.clone(), half_max));
  let mut powers = Vec::new();
  for length in (1..=limbs).step_by(pow_stride) {
    let len = length as u32;
    powers.push(below(len) | (&one << (limb_bits * (len - 1))));
  }
  (pairs, powers)
}

/// Signed widening pairs `(lhs, rhs)` for `bits`-bit signed values in limbs of `limb_bits`: pairs
/// with one or both operands negative at equal lengths and strided pairs, `MIN * MIN`, `MIN * MAX`
/// and `-1 * MIN`.
fn signed_widening_pairs(
  bits: u32,
  limb_bits: u32,
  stride: usize,
  pair_stride: usize,
) -> Vec<(BigInt, BigInt)> {
  let mut state = 0x519e_d070_u64 ^ u64::from(bits) ^ (u64::from(limb_bits) << 32);
  let mut word = move || {
    state ^= state >> 12;
    state ^= state << 25;
    state ^= state >> 27;
    state.wrapping_mul(0x2545_f491_4f6c_dd1d)
  };
  let mut magnitude = |limbs: usize| {
    let width = if limbs * limb_bits as usize >= bits as usize {
      bits - 1
    } else {
      limb_bits * limbs as u32
    };
    let words: Vec<u64> = (0..width.div_ceil(64)).map(|_| word()).collect();
    let v = bigint::from_limbs(&words, false) >> (64 * words.len() as u32 - width);
    v | (BigInt::from(1u8) << (width - 1))
  };
  let mut pairs = Vec::new();
  let limbs = (bits / limb_bits) as usize;
  for (i, len) in (1..=limbs).step_by(stride).enumerate() {
    let (a, b) = (magnitude(len), magnitude(len));
    let pair = match i % 3 {
      0 => (-a, b),
      1 => (a, -b),
      _ => (-a, -b),
    };
    pairs.push(pair);
  }
  for long in (1..=limbs).step_by(pair_stride) {
    for short in (1..=long).step_by(pair_stride) {
      let (a, b) = (magnitude(long), magnitude(short));
      pairs.push((
        if (long + short).is_multiple_of(2) {
          -a
        } else {
          a
        },
        -b,
      ));
    }
  }
  let min = bigint::min(bits, true);
  let max = bigint::max(bits, true);
  pairs.extend([
    (min.clone(), min.clone()),
    (min.clone(), max),
    (BigInt::from(-1), min),
  ]);
  pairs
}

/// Exact division pairs `(q * d, d, q)` of `bits`-bit unsigned values in limbs of `limb_bits` for
/// quotient lengths from `min_q` to `bits / limb_bits` at `q_stride`, covering both odd and even
/// divisors.
fn exact_division_pairs(
  bits: u32,
  limb_bits: u32,
  min_q: usize,
  q_stride: usize,
) -> Vec<(BigInt, BigInt, BigInt)> {
  let mut state = 0xe4a7_d1f5_u64 ^ u64::from(bits) ^ (u64::from(limb_bits) << 32);
  let mut word = move || {
    state ^= state >> 12;
    state ^= state << 25;
    state ^= state >> 27;
    state.wrapping_mul(0x2545_f491_4f6c_dd1d)
  };
  let mut below = |limbs: u32| {
    let width = limb_bits * limbs;
    let words: Vec<u64> = (0..width.div_ceil(64)).map(|_| word()).collect();
    bigint::from_limbs(&words, false) >> (64 * words.len() as u32 - width)
  };
  let one = BigInt::from(1u8);
  let max = bigint::max(bits, false);
  let limbs = (bits / limb_bits) as usize;
  let mut cases = Vec::new();
  let mut step = 0usize;
  for q_len in (min_q..=limbs).step_by(q_stride) {
    let avail = limbs - q_len;
    if avail == 0 {
      let q_odd = &max / 3u8;
      cases.push((&q_odd * 3u8, BigInt::from(3u8), q_odd));
      let q_even = &max / 6u8;
      cases.push((&q_even * 6u8, BigInt::from(6u8), q_even));
      continue;
    }
    let dn_choice = [1, 2, 7, 70][step % 4].min(avail);
    step += 1;
    let d_odd = below(dn_choice as u32) | (&one << (limb_bits * (dn_choice as u32 - 1))) | &one;
    let q_odd = below(q_len as u32) | (&one << (limb_bits * (q_len as u32 - 1)));
    cases.push((&q_odd * &d_odd, d_odd, q_odd));
    let shift = if avail >= 2 {
      if step.is_multiple_of(3) { limb_bits } else { 5 }
    } else {
      1
    };
    let shift_limbs = shift.div_ceil(limb_bits) as usize;
    let dn_even = (avail - shift_limbs).clamp(1, if step.is_multiple_of(2) { 70 } else { 3 });
    let d_even_core = if dn_even == 1 && shift == 1 {
      (below(1) >> 1u32) | &one
    } else {
      below(dn_even as u32) | (&one << (limb_bits * (dn_even as u32 - 1))) | &one
    };
    let d_even = d_even_core << shift;
    let q_even = below(q_len as u32) | (&one << (limb_bits * (q_len as u32 - 1)));
    cases.push((&q_even * &d_even, d_even, q_even));
  }
  cases
}

/// Checks `overflowing_mul`, `*` (where it fits) and `overflowing_pow` (at exponents 2, 3 and 7)
/// of `T` against `num-bigint`. Holds one storage type's values in `Vec`s.
#[inline(never)]
fn check_products<T>(
  bits: u32,
  limb_bits: u32,
  stride: usize,
  pair_stride: usize,
  pow_stride: usize,
) where
  T: Big + OverflowingOps + Mul<Output = T>,
{
  let (pairs, powers) = product_inputs(bits, limb_bits, stride, pair_stride, pow_stride);
  let max = bigint::max(bits, false);
  let modulus = &max + 1u8;
  let values: Vec<(T, T)> = pairs
    .iter()
    .map(|(a, b)| (T::from_big(a), T::from_big(b)))
    .collect();
  for ((a, b), (x, y)) in pairs.iter().zip(&values) {
    let product = a * b;
    let expected = &product % &modulus;
    let expected_overflow = product > max;
    let (got, overflow) = x.overflowing_mul(y);
    assert_eq!(
      (got.to_big(), overflow),
      (expected, expected_overflow),
      "{a} * {b}"
    );
    if !expected_overflow {
      assert_eq!((*x * *y).to_big(), product, "{a} * {b}");
    }
  }
  let power_values: Vec<T> = powers.iter().map(T::from_big).collect();
  for (a, x) in powers.iter().zip(&power_values) {
    for exp in [2, 3, 7] {
      let (got, overflow) = x.overflowing_pow(exp);
      assert_eq!(
        (got.to_big(), overflow),
        bigint::pow_bits(a, exp, bits, &BigInt::ZERO, &max),
        "{a}^{exp}"
      );
    }
  }
}

/// Checks `Uint<B>::widening_mul` against `num-bigint`.
#[inline(never)]
fn check_widening_unsigned<B>(bits: u32, limb_bits: u32, stride: usize, pair_stride: usize)
where
  B: BitWidth + Add<B>,
  typenum::Sum<B, B>: BitWidth,
  Uint<B>: Big,
  Uint<typenum::Sum<B, B>>: Big,
{
  let (pairs, _) = product_inputs(bits, limb_bits, stride, pair_stride, stride.max(7));
  let values: Vec<(Uint<B>, Uint<B>)> = pairs
    .iter()
    .map(|(a, b)| (Uint::<B>::from_big(a), Uint::<B>::from_big(b)))
    .collect();
  for ((a, b), (x, y)) in pairs.iter().zip(&values) {
    assert_eq!(x.widening_mul(y).to_big(), a * b, "{a} * {b}");
  }
}

/// Checks `Int<B>::widening_mul` on negative operands against `num-bigint`.
#[inline(never)]
fn check_widening_signed<B>(bits: u32, limb_bits: u32, stride: usize, pair_stride: usize)
where
  B: BitWidth + Add<B>,
  typenum::Sum<B, B>: BitWidth,
  Int<B>: Big,
  Int<typenum::Sum<B, B>>: Big,
{
  let pairs = signed_widening_pairs(bits, limb_bits, stride, pair_stride);
  let values: Vec<(Int<B>, Int<B>)> = pairs
    .iter()
    .map(|(a, b)| (Int::<B>::from_big(a), Int::<B>::from_big(b)))
    .collect();
  for ((a, b), (x, y)) in pairs.iter().zip(&values) {
    assert_eq!(x.widening_mul(y).to_big(), a * b, "{a} * {b}");
  }
}

/// Checks `unchecked_div_exact` of `T` against precomputed exact quotients.
#[inline(never)]
fn check_exact_divisions<T>(bits: u32, limb_bits: u32, min_q: usize, q_stride: usize)
where
  T: Big + UncheckedOps,
{
  let cases = exact_division_pairs(bits, limb_bits, min_q, q_stride);
  let values: Vec<(T, T)> = cases
    .iter()
    .map(|(a, b, _)| (T::from_big(a), T::from_big(b)))
    .collect();
  for ((_, _, q), (x, y)) in cases.iter().zip(&values) {
    // SAFETY: each dividend was built as `q * d` within `T`, so the divisor divides it.
    let got = unsafe { x.unchecked_div_exact(y) };
    assert_eq!(got.to_big(), *q);
  }
}

/// `Uint<U65536>`, in 1024 limbs of 64 bits: products, `*` and powers.
#[inline(never)]
fn multiply_u65536() {
  check_products::<Uint<U65536>>(65536, 64, 1, 37, 7);
}

/// `Uint<U65536>` in 512 limbs of 128 bits: products, `*` and powers.
#[inline(never)]
fn multiply_u65536_in_u128_limbs() {
  check_products::<Uint<U65536, [u128; 512]>>(65536, 128, 1, 37, 7);
}

/// `Uint<U16384>` in 2048 limbs of 8 bits: products, `*` and powers.
#[inline(never)]
fn multiply_u16384_in_u8_limbs() {
  check_products::<Uint<U16384, [u8; 2048]>>(16384, 8, 3, 73, 7);
}

/// `Uint<U32768>` widening products into `Uint<U65536>`, and negative `Int<U32768>` pairs.
#[inline(never)]
fn widen_u32768() {
  check_widening_unsigned::<U32768>(32768, 64, 1, 37);
  check_widening_signed::<U32768>(32768, 64, 7, 37);
}

/// `Uint<U16384>` in 256 limbs of 64 bits: `unchecked_div_exact` from 180 to 256 limbs.
#[inline(never)]
fn exact_divide_u16384() {
  check_exact_divisions::<Uint<U16384>>(16384, 64, 180, 1);
}

/// `Uint<U16384>` in 2048 limbs of 8 bits: `unchecked_div_exact` from 1440 to 2048 limbs.
#[inline(never)]
fn exact_divide_u16384_in_u8_limbs() {
  check_exact_divisions::<Uint<U16384, [u8; 2048]>>(16384, 8, 1440, 8);
}

/// `Uint<U4096>`, in 64 limbs of 64 bits: products, `*` and powers.
#[inline(never)]
fn multiply_u4096() {
  check_products::<Uint<U4096>>(4096, 64, 1, 5, 7);
}

/// `Uint<U4096>` in 32 limbs of 128 bits: products, `*` and powers.
#[inline(never)]
fn multiply_u4096_in_u128_limbs() {
  check_products::<Uint<U4096, [u128; 32]>>(4096, 128, 1, 5, 7);
}

/// `Uint<U1024>` in 128 limbs of 8 bits: products, `*` and powers.
#[inline(never)]
fn multiply_u1024_in_u8_limbs() {
  check_products::<Uint<U1024, [u8; 128]>>(1024, 8, 1, 5, 7);
}

/// `Uint<U2048>` widening products into `Uint<U4096>`, and negative `Int<U2048>` pairs.
#[inline(never)]
fn widen_u2048() {
  check_widening_unsigned::<U2048>(2048, 64, 1, 5);
  check_widening_signed::<U2048>(2048, 64, 3, 5);
}

/// `Uint<U2048>` in 256 limbs of 8 bits: `unchecked_div_exact` across Hensel's threshold.
#[inline(never)]
fn exact_divide_u2048_in_u8_limbs() {
  check_exact_divisions::<Uint<U2048, [u8; 256]>>(2048, 8, 180, 16);
}

/// `Uint<U256>`, in 4 limbs of 64 bits: products, `*`, powers and `unchecked_div_exact`.
#[inline(never)]
fn multiply_u256() {
  check_products::<Uint<U256>>(256, 64, 3, 3, 3);
  check_exact_divisions::<Uint<U256>>(256, 64, 1, 3);
}

/// Every product, widening product, power and exact division kernel above is compiled in every
/// tier, evaluating its constants at 1024, 512 and 2048 limbs, and runs in its tier.
#[test]
fn products_and_exact_divisions_at_every_length_of_the_widest_storages() {
  match tier() {
    Tier::Full => {
      multiply_u65536();
      multiply_u65536_in_u128_limbs();
      multiply_u16384_in_u8_limbs();
      widen_u32768();
      exact_divide_u16384();
      exact_divide_u16384_in_u8_limbs();
    }
    Tier::Debug => {
      multiply_u4096();
      multiply_u4096_in_u128_limbs();
      multiply_u1024_in_u8_limbs();
      widen_u2048();
      exact_divide_u2048_in_u8_limbs();
    }
    Tier::Miri => multiply_u256(),
  }
}
