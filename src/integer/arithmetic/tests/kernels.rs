//! The division of the limb layers at the lengths where it runs on the widest storages, through the
//! operators of `Uint`, against `num-bigint`. The widest storages run in the `Full` tier, an
//! optimized build: CI's optimized run of the tests selects `integer::arithmetic`, which reaches
//! this file and not the limb layers' own tests.

use typenum::{U16384, U65536};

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
