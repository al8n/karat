//! The arithmetic modulo a modulus of `Uint`, through the inherent `const fn`s and the trait
//! against `u128` at every operand of up to 4 bits and against `num-bigint` at the widths of the
//! arithmetic, the windows and the tables of `pow_mod`, moduli of every kind, the relations, the
//! zero-modulus panics, the edges, the constants and a heap storage.

use typenum::{U3, U4, U5, U6, U192, U2048, U16384, U32768, U65536};

use super::*;
#[cfg(any(feature = "std", feature = "alloc"))]
use crate::ArrayInteger;
use crate::ModularOps;

/// `base^exp mod modulus` in `u128` by repeated multiplication (`exp < 64`, `modulus >= 1`).
fn oracle_pow_u128(base: u128, exp: u128, modulus: u128) -> u128 {
  let mut acc = 1u128 % modulus;
  let b = base % modulus;
  for _ in 0..exp {
    acc = (acc * b) % modulus;
  }
  acc
}

/// Multiplicative inverse of `a` modulo `modulus` (`1 <= modulus <= 64`) by linear search, or
/// `Some(0)` when `modulus == 1`.
fn oracle_inv_u128(a: u128, modulus: u128) -> Option<u128> {
  if modulus == 1 {
    return Some(0);
  }
  let r = a % modulus;
  (0..modulus).find(|&x| (r * x) % modulus == 1)
}

/// Checks every `(self, rhs, modulus)` and `(self, modulus)` of `$ty` at `$bits` bits
/// (`1 <= $bits <= 6`), through the inherent `const fn`s and `ModularOps`, against the `u128`
/// oracle.
macro_rules! sweep_small_modular {
  ($ty:ty, $bits:expr, $from:expr, $mag:expr) => {{
    let bits: u32 = $bits;
    let r = 1u128 << bits;
    let from: fn(u128) -> $ty = $from;
    let mag: fn(&$ty) -> u128 = $mag;
    let values: Vec<$ty> = (0..r).map(from).collect();

    let zero_mod = &values[0];
    for xa in &values {
      assert_eq!(both!(ModularOps::checked_reduce_mod(xa, zero_mod)), None);
      assert_eq!(both!(ModularOps::checked_neg_mod(xa, zero_mod)), None);
      assert_eq!(both!(ModularOps::checked_inv_mod(xa, zero_mod)), None);
      for xb in &values {
        assert_eq!(both!(ModularOps::checked_add_mod(xa, xb, zero_mod)), None);
        assert_eq!(both!(ModularOps::checked_sub_mod(xa, xb, zero_mod)), None);
        assert_eq!(both!(ModularOps::checked_mul_mod(xa, xb, zero_mod)), None);
        assert_eq!(both!(ModularOps::checked_pow_mod(xa, xb, zero_mod)), None);
      }
    }

    for m in 1..r {
      let xm = &values[m as usize];
      let m_i128 = m as i128;
      for (a, xa) in values.iter().enumerate() {
        let a = a as u128;
        let red = both!(ModularOps::reduce_mod(xa, xm));
        assert_eq!(mag(&red), a % m, "reduce_mod({a}, {m}) in {bits} bits");
        assert_eq!(
          both!(ModularOps::checked_reduce_mod(xa, xm)),
          Some(red),
          "checked_reduce_mod({a}, {m}) in {bits} bits"
        );

        let neg = both!(ModularOps::neg_mod(xa, xm));
        let exp_neg = (-(a as i128)).rem_euclid(m_i128) as u128;
        assert_eq!(mag(&neg), exp_neg, "neg_mod({a}, {m}) in {bits} bits");
        assert_eq!(
          both!(ModularOps::checked_neg_mod(xa, xm)),
          Some(neg),
          "checked_neg_mod({a}, {m}) in {bits} bits"
        );

        let inv = both!(ModularOps::inv_mod(xa, xm));
        let exp_inv = oracle_inv_u128(a, m);
        assert_eq!(
          inv.as_ref().map(&mag),
          exp_inv,
          "inv_mod({a}, {m}) in {bits} bits"
        );
        assert_eq!(
          both!(ModularOps::checked_inv_mod(xa, xm)),
          inv,
          "checked_inv_mod({a}, {m}) in {bits} bits"
        );

        for (b, xb) in values.iter().enumerate() {
          let b = b as u128;
          let sum = both!(ModularOps::add_mod(xa, xb, xm));
          assert_eq!(
            mag(&sum),
            (a + b) % m,
            "add_mod({a}, {b}, {m}) in {bits} bits"
          );
          assert_eq!(
            both!(ModularOps::checked_add_mod(xa, xb, xm)),
            Some(sum),
            "checked_add_mod({a}, {b}, {m}) in {bits} bits"
          );

          let diff = both!(ModularOps::sub_mod(xa, xb, xm));
          let exp_sub = (a as i128 - b as i128).rem_euclid(m_i128) as u128;
          assert_eq!(mag(&diff), exp_sub, "sub_mod({a}, {b}, {m}) in {bits} bits");
          assert_eq!(
            both!(ModularOps::checked_sub_mod(xa, xb, xm)),
            Some(diff),
            "checked_sub_mod({a}, {b}, {m}) in {bits} bits"
          );

          let prod = both!(ModularOps::mul_mod(xa, xb, xm));
          assert_eq!(
            mag(&prod),
            (a * b) % m,
            "mul_mod({a}, {b}, {m}) in {bits} bits"
          );
          assert_eq!(
            both!(ModularOps::checked_mul_mod(xa, xb, xm)),
            Some(prod),
            "checked_mul_mod({a}, {b}, {m}) in {bits} bits"
          );

          let pow = both!(ModularOps::pow_mod(xa, xb, xm));
          assert_eq!(
            mag(&pow),
            oracle_pow_u128(a, b, m),
            "pow_mod({a}, {b}, {m}) in {bits} bits"
          );
          assert_eq!(
            both!(ModularOps::checked_pow_mod(xa, xb, xm)),
            Some(pow),
            "checked_pow_mod({a}, {b}, {m}) in {bits} bits"
          );
        }
      }
    }
  }};
}

/// Checks every operand at width `B` (`1 <= bits <= 6`) in `u8`, `[u8; 1]` and `[u64; 1]`.
#[inline(never)]
fn check_small_width<B>(bits: u32)
where
  B: FitsBits<u8> + FitsBits<[u8; 1]> + FitsBits<[u64; 1]>,
{
  sweep_small_modular!(
    Uint<B, u8>,
    bits,
    |v| <Uint<B, u8>>::new(v as u8),
    |x| u128::from(x.value())
  );
  sweep_small_modular!(
    Uint<B, [u8; 1]>,
    bits,
    |v| <Uint<B, [u8; 1]>>::checked_from_limbs(limbs_of(v as i128)).expect("in range"),
    |x| value_of_limbs(x.as_limbs(), false) as u128
  );
  sweep_small_modular!(
    Uint<B, [u64; 1]>,
    bits,
    |v| <Uint<B, [u64; 1]>>::checked_from_limbs(limbs_of(v as i128)).expect("in range"),
    |x| value_of_limbs(x.as_limbs(), false) as u128
  );
}

/// Every operand at 0 to 3 bits under Miri, 0 to 4 bits in Debug and 0 to 6 bits in Full, in
/// `Uint<B, u8>`, `Uint<B, [u8; 1]>` and `Uint<B, [u64; 1]>`, through `both!` against the `u128`
/// oracle.
#[test]
fn every_operand_up_to_four_bits() {
  macro_rules! check_zero {
    ($ty:ty, $zero:expr) => {{
      let z: $ty = $zero;
      assert_eq!(both!(ModularOps::checked_reduce_mod(&z, &z)), None);
      assert_eq!(both!(ModularOps::checked_add_mod(&z, &z, &z)), None);
      assert_eq!(both!(ModularOps::checked_sub_mod(&z, &z, &z)), None);
      assert_eq!(both!(ModularOps::checked_neg_mod(&z, &z)), None);
      assert_eq!(both!(ModularOps::checked_mul_mod(&z, &z, &z)), None);
      assert_eq!(both!(ModularOps::checked_pow_mod(&z, &z, &z)), None);
      assert_eq!(both!(ModularOps::checked_inv_mod(&z, &z)), None);
    }};
  }

  check_zero!(Uint<U0, u8>, Uint::<U0, u8>::ZERO);
  check_zero!(Uint<U0, [u8; 0]>, Uint::<U0, [u8; 0]>::ZERO);
  check_zero!(Uint<U0, [u8; 1]>, Uint::<U0, [u8; 1]>::ZERO);
  check_zero!(Uint<U0, [u64; 0]>, Uint::<U0, [u64; 0]>::ZERO);
  check_zero!(Uint<U0, [u64; 1]>, Uint::<U0, [u64; 1]>::ZERO);

  check_small_width::<U1>(1);
  check_small_width::<U2>(2);
  check_small_width::<U3>(3);
  if !tier().is_miri() {
    check_small_width::<U4>(4);
  }
  if tier().is_full() {
    check_small_width::<U5>(5);
    check_small_width::<U6>(6);
  }
}

/// Checks all fourteen modular methods (inherent and through `ModularOps`) on `$ty` of `$bits`
/// bits (`$bits >= 7`) against `num-bigint` across `big_samples`.
macro_rules! check_wide_type {
  ($ty:ty, $bits:literal, $count:expr) => {{
    let bits: u32 = $bits;
    let samples = big_samples(bits, false, $count);
    let values: Vec<$ty> = samples.iter().map(<$ty>::from_big).collect();

    let zero = <$ty as FixedInteger>::zero();
    for xa in &values {
      assert_eq!(both!(ModularOps::checked_reduce_mod(xa, &zero)), None);
      assert_eq!(both!(ModularOps::checked_neg_mod(xa, &zero)), None);
      assert_eq!(both!(ModularOps::checked_inv_mod(xa, &zero)), None);
      assert_eq!(both!(ModularOps::checked_add_mod(xa, xa, &zero)), None);
      assert_eq!(both!(ModularOps::checked_sub_mod(xa, xa, &zero)), None);
      assert_eq!(both!(ModularOps::checked_mul_mod(xa, xa, &zero)), None);
      assert_eq!(both!(ModularOps::checked_pow_mod(xa, xa, &zero)), None);
    }

    // In Debug on multi-kilobit widths, cap the swept exponent set so the unoptimized sweep stays
    // well below a second while still checking 0, 1, multi-word and full-width exponents.
    let exps_big: Vec<BigInt> = if bits > 256 && !tier().is_full() {
      let mut e = vec![
        BigInt::ZERO,
        BigInt::from(1u8),
        BigInt::from(29u8),
        BigInt::from(0x9e37_79b9_u64),
      ];
      e.retain(|v| *v <= bigint::max(bits, false));
      e
    } else {
      samples.clone()
    };
    let exps: Vec<$ty> = exps_big.iter().map(<$ty>::from_big).collect();

    for (m_big, xm) in samples.iter().zip(&values) {
      if *m_big == BigInt::ZERO {
        continue;
      }
      for (a_big, xa) in samples.iter().zip(&values) {
        let red = both!(ModularOps::reduce_mod(xa, xm));
        assert_eq!(
          red.to_big(),
          a_big % m_big,
          "reduce_mod({a_big}, {m_big}) at {bits} bits"
        );
        assert_eq!(both!(ModularOps::checked_reduce_mod(xa, xm)), Some(red));

        let neg = both!(ModularOps::neg_mod(xa, xm));
        assert_eq!(
          neg.to_big(),
          bigint::div_rem_euclid(&-a_big, m_big).1,
          "neg_mod({a_big}, {m_big}) at {bits} bits"
        );
        assert_eq!(both!(ModularOps::checked_neg_mod(xa, xm)), Some(neg));

        let inv = both!(ModularOps::inv_mod(xa, xm));
        assert_eq!(
          inv.map(Big::to_big),
          a_big.modinv(m_big),
          "inv_mod({a_big}, {m_big}) at {bits} bits"
        );
        assert_eq!(both!(ModularOps::checked_inv_mod(xa, xm)), inv);

        for (b_big, xb) in samples.iter().zip(&values) {
          let sum = both!(ModularOps::add_mod(xa, xb, xm));
          assert_eq!(
            sum.to_big(),
            (a_big + b_big) % m_big,
            "add_mod({a_big}, {b_big}, {m_big}) at {bits} bits"
          );
          assert_eq!(both!(ModularOps::checked_add_mod(xa, xb, xm)), Some(sum));

          let diff = both!(ModularOps::sub_mod(xa, xb, xm));
          assert_eq!(
            diff.to_big(),
            bigint::div_rem_euclid(&(a_big - b_big), m_big).1,
            "sub_mod({a_big}, {b_big}, {m_big}) at {bits} bits"
          );
          assert_eq!(both!(ModularOps::checked_sub_mod(xa, xb, xm)), Some(diff));

          let prod = both!(ModularOps::mul_mod(xa, xb, xm));
          assert_eq!(
            prod.to_big(),
            (a_big * b_big) % m_big,
            "mul_mod({a_big}, {b_big}, {m_big}) at {bits} bits"
          );
          assert_eq!(both!(ModularOps::checked_mul_mod(xa, xb, xm)), Some(prod));
        }

        for (e_big, xe) in exps_big.iter().zip(&exps) {
          let pow = both!(ModularOps::pow_mod(xa, xe, xm));
          assert_eq!(
            pow.to_big(),
            a_big.modpow(e_big, m_big),
            "pow_mod({a_big}, {e_big}, {m_big}) at {bits} bits"
          );
          assert_eq!(both!(ModularOps::checked_pow_mod(xa, xe, xm)), Some(pow));
        }
      }
    }
  }};
}

macro_rules! wide_frame {
  ($fn_name:ident, $ty:ty, $bits:literal) => {
    #[inline(never)]
    fn $fn_name(count: usize) {
      check_wide_type!($ty, $bits, count);
    }
  };
}

wide_frame!(check_u7, u7, 7);
wide_frame!(check_u8, Uint<U8>, 8);
wide_frame!(check_u9, Uint<U9>, 9);
wide_frame!(check_u63, Uint<U63>, 63);
wide_frame!(check_u64, Uint<U64>, 64);
wide_frame!(check_u65, Uint<U65>, 65);
wide_frame!(check_u127, Uint<U127>, 127);
wide_frame!(check_u128, Uint<U128>, 128);
wide_frame!(check_u129, Uint<U129>, 129);
wide_frame!(check_u192, Uint<U192>, 192);
wide_frame!(check_u256, u256, 256);
wide_frame!(check_u4096, u4096, 4096);

/// Checks 65536-bit `mul_mod`, `inv_mod` and `pow_mod` with a 128-bit exponent in a dedicated
/// frame, run only in the optimized `Full` tier.
#[inline(never)]
fn check_u65536() {
  type U = Uint<U65536>;
  let mut m_limbs = [0u64; 1024];
  m_limbs[0] = 0xd1b5_4a32_d192_ed03;
  m_limbs[511] = 0x9e37_79b9_7f4a_7c15;
  m_limbs[1023] = 0x9000_0000_0000_0001;

  // `a > m` and coprime to `m`, so all three calls also exercise unreduced 65536-bit inputs.
  let mut a_limbs = [0u64; 1024];
  a_limbs[0] = 0x1234_5678_9abc_def1;
  a_limbs[300] = 0xfedc_ba98_7654_3210;
  a_limbs[1023] = 0xb000_0000_0000_0001;

  let mut b_limbs = [0u64; 1024];
  b_limbs[0] = 0x2545_f491_4f6c_dd1d;
  b_limbs[700] = 0x5eed_b16e_ab17_0101;
  b_limbs[1023] = 0x5555_5555_5555_5555;

  let mut e_limbs = [0u64; 1024];
  e_limbs[0] = 0xd1b5_4a32_d192_ed03;
  e_limbs[1] = 0x9e37_79b9_7f4a_7c15;

  let (m, a, b, exp) = (
    U::from_limbs(m_limbs),
    U::from_limbs(a_limbs),
    U::from_limbs(b_limbs),
    U::from_limbs(e_limbs),
  );
  let (m_big, a_big, b_big, e_big) = (m.to_big(), a.to_big(), b.to_big(), exp.to_big());
  assert_eq!(e_big.bits(), 128);

  let prod = both!(ModularOps::mul_mod(&a, &b, &m));
  assert_eq!(both!(ModularOps::checked_mul_mod(&a, &b, &m)), Some(prod));
  assert_eq!(prod.to_big(), (&a_big * &b_big) % &m_big);

  let inv = both!(ModularOps::inv_mod(&a, &m));
  assert_eq!(both!(ModularOps::checked_inv_mod(&a, &m)), inv);
  let expected_inv = a_big.modinv(&m_big);
  assert!(expected_inv.is_some());
  assert_eq!(inv.map(Big::to_big), expected_inv);

  let pow = both!(ModularOps::pow_mod(&a, &exp, &m));
  assert_eq!(both!(ModularOps::checked_pow_mod(&a, &exp, &m)), Some(pow));
  assert_eq!(pow.to_big(), a_big.modpow(&e_big, &m_big));

  // Non-invertible 65536-bit pair sharing a 600-limb factor (`>= 566`, exercising half-GCD
  // cosequence reduction ending in `gcd > 1`).
  let mut g_limbs = [0u64; 1024];
  g_limbs[0] = 0x1357_9bdf_2468_ace1;
  g_limbs[599] = 0x0123_4567_89ab_cdef;
  let big_g = U::from_limbs(g_limbs).to_big();
  let (na_big, nm_big) = (&big_g * 5u8, &big_g * 8u8);
  let (na, nm) = (U::from_big(&na_big), U::from_big(&nm_big));
  assert_eq!(both!(ModularOps::inv_mod(&na, &nm)), None);
  assert_eq!(both!(ModularOps::checked_inv_mod(&na, &nm)), None);
}

/// Checks `Uint<U16384, [u8; 2048]>` `inv_mod` and `checked_inv_mod` (2048 byte limbs, above the
/// 566-limb half-GCD threshold) in the `Full` tier.
#[inline(never)]
fn check_u16384_bytes() {
  type U16384Bytes = Uint<U16384, [u8; 2048]>;
  let mut state = 0x7a3c_1638_4101_u64;
  let mut m_limbs = [0u8; 2048];
  let mut a_limbs = [0u8; 2048];
  for (ml, al) in m_limbs.iter_mut().zip(&mut a_limbs) {
    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
    *ml = (state >> 56) as u8;
    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
    *al = (state >> 56) as u8;
  }
  m_limbs[0] |= 1;
  m_limbs[2047] |= 0x80;
  a_limbs[2047] &= 0x7f;
  a_limbs[2047] |= 0x40;
  let (m, a) = (
    U16384Bytes::from_limbs(m_limbs),
    U16384Bytes::from_limbs(a_limbs),
  );
  let (m_big, a_big) = (
    bigint::from_limbs(m.as_limbs(), false),
    bigint::from_limbs(a.as_limbs(), false),
  );
  let inv = both!(ModularOps::inv_mod(&a, &m));
  assert_eq!(both!(ModularOps::checked_inv_mod(&a, &m)), inv);
  assert_eq!(
    inv.map(|v| bigint::from_limbs(v.as_limbs(), false)),
    a_big.modinv(&m_big)
  );
}

/// Checks the fourteen modular methods across 7 to 4096 bits in the default storage, and at 65536
/// bits in the `Full` tier, each width in its own `#[inline(never)]` function.
#[test]
#[cfg_attr(
  all(miri, target_pointer_width = "32"),
  ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
)]
fn widths_match_big_integers() {
  let (narrow, wide) = match tier() {
    Tier::Full => (6, 2),
    Tier::Debug => (2, 1),
    Tier::Miri => (1, 1),
  };
  check_u7(narrow);
  check_u8(narrow);
  check_u9(narrow);
  check_u63(narrow);
  check_u64(narrow);
  check_u65(narrow);
  check_u127(narrow);
  check_u128(narrow);
  check_u129(narrow);
  check_u192(narrow);
  check_u256(narrow);
  if !tier().is_miri() {
    check_u4096(wide);
  }
  if tier().is_full() {
    check_u16384_bytes();
    check_u65536();
  }
}

/// Builds deterministic `BigInt` exponents of exact bit length `bits` (`bits >= 1`): sparse,
/// alternating/patterned, and all-ones.
fn exponents_of_exact_bits(bits: u32) -> Vec<BigInt> {
  let high = BigInt::from(1u8) << (bits - 1);
  let all_ones = (BigInt::from(1u8) << bits) - 1u8;
  let mut state = 0x9e37_79b9_7f4a_7c15_u64 ^ u64::from(bits);
  let words: Vec<u64> = (0..bits.div_ceil(64))
    .map(|_| {
      state ^= state >> 12;
      state ^= state << 25;
      state ^= state >> 27;
      state.wrapping_mul(0x2545_f491_4f6c_dd1d)
    })
    .collect();
  let mask = &all_ones - &high;
  let mixed = &high | (bigint::from_limbs(&words, false) & mask);
  let sparse = &high | BigInt::from(1u8);
  let mut out = vec![sparse, mixed, all_ones];
  out.sort_unstable();
  out.dedup();
  for e in &out {
    assert_eq!(e.bits(), u64::from(bits));
  }
  out
}

/// Checks `pow_mod` at 256 bits across the sliding-window bit-length thresholds `7, 8, 25, 26, 81,
/// 82, 241, 242` against `num-bigint`, on odd and even moduli and bases below and above the
/// modulus.
#[test]
#[cfg_attr(
  all(miri, target_pointer_width = "32"),
  ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
)]
fn pow_mod_across_window_boundaries() {
  let odd_m_big: BigInt = (BigInt::from(1u8) << 254u32)
    + (BigInt::from(0x9e37_79b9_7f4a_7c15_u64) << 128u32)
    + BigInt::from(0xd1b5_4a32_d192_ed03_u64);
  let even_m_big: BigInt = (&odd_m_big >> 12u32) << 12u32;
  let moduli_big = [odd_m_big.clone(), even_m_big];
  let moduli: Vec<u256> = moduli_big.iter().map(u256::from_big).collect();

  let bases_big: [BigInt; 4] = [
    BigInt::from(3u8),
    (BigInt::from(0x2545_f491_4f6c_dd1d_u64) << 160u32)
      + (BigInt::from(0x5eed_b16e_ab17_0101_u64) << 64u32)
      + BigInt::from(0x1234_5678_9abc_def5_u64),
    &odd_m_big + BigInt::from(0x7654_3211_u64),
    bigint::max(256, false),
  ];
  let bases: Vec<u256> = bases_big.iter().map(u256::from_big).collect();

  for exp_bits in [7u32, 8, 25, 26, 81, 82, 241, 242] {
    let mut exps_big = exponents_of_exact_bits(exp_bits);
    if tier().is_miri() {
      exps_big.truncate(1);
    }
    let exps: Vec<u256> = exps_big.iter().map(u256::from_big).collect();
    for (m_big, xm) in moduli_big.iter().zip(&moduli) {
      for (a_big, xa) in bases_big.iter().zip(&bases) {
        for (e_big, xe) in exps_big.iter().zip(&exps) {
          let got = both!(ModularOps::pow_mod(xa, xe, xm));
          assert_eq!(
            got.to_big(),
            a_big.modpow(e_big, m_big),
            "window exp_bits={exp_bits} for {a_big}^{e_big} mod {m_big}"
          );
          assert_eq!(both!(ModularOps::checked_pow_mod(xa, xe, xm)), Some(got));
        }
      }
    }
  }
}

/// Checks `pow_mod` on a full-width odd modulus of `$ty` (`$bits` bits) with an exponent of
/// `$exp_bits` bits (`>= min($bits, 256)` so the largest table that fits the budget is exercised).
macro_rules! table_frame {
  ($fn_name:ident, $ty:ty, $bits:literal, $exp_bits:literal) => {
    #[inline(never)]
    fn $fn_name() {
      let bits: u32 = $bits;
      let exp_bits: u32 = $exp_bits;
      let max_big = bigint::max(bits, false);
      let m_big: BigInt = (BigInt::from(1u8) << (bits - 1))
        | ((BigInt::from(0x9e37_79b9_7f4a_7c15_u64) << (bits / 2)) & (&max_big >> 2u32))
        | BigInt::from(5u8);
      let a_below: BigInt = (BigInt::from(1u8) << (bits - 2))
        + (BigInt::from(0x2545_f491_4f6c_dd1d_u64) % (&m_big >> 2u32))
        + BigInt::from(3u8);
      let a_above: BigInt = &m_big + BigInt::from(29u8);
      let exps = exponents_of_exact_bits(exp_bits);
      let e_big = &exps[exps.len() / 2];

      let xm = <$ty>::from_big(&m_big);
      let xe = <$ty>::from_big(e_big);
      for a_big in [a_below, a_above] {
        let xa = <$ty>::from_big(&a_big);
        let got = both!(ModularOps::pow_mod(&xa, &xe, &xm));
        assert_eq!(
          got.to_big(),
          a_big.modpow(e_big, &m_big),
          "table pow_mod at {bits} bits (exp {exp_bits} bits)"
        );
        assert_eq!(both!(ModularOps::checked_pow_mod(&xa, &xe, &xm)), Some(got));
      }
    }
  };
}

table_frame!(table_u8, Uint<U8>, 8, 8);
table_frame!(table_u64, Uint<U64>, 64, 64);
table_frame!(table_u128, Uint<U128>, 128, 128);
table_frame!(table_u256, u256, 256, 256);
table_frame!(table_u1024, Uint<U1024>, 1024, 256);
table_frame!(table_u2048, Uint<U2048>, 2048, 256);
table_frame!(table_u16384, Uint<U16384>, 16384, 256);
table_frame!(table_u32768, Uint<U32768>, 32768, 256);
table_frame!(table_u65536, Uint<U65536>, 65536, 256);

/// Checks `pow_mod` on a 4096-bit modulus with exponents of 17, 256 and 4096 bits via `both!`,
/// exercising heap windows of 2, 5 and 7 bits against the 64-entry stack table when run under
/// `numo_work_stack = "0"` and `small-stack`.
#[inline(never)]
fn table_u4096_windows() {
  let m_big: BigInt = (BigInt::from(1u8) << 4095u32)
    + (BigInt::from(0x9e37_79b9_7f4a_7c15_u64) << 2048u32)
    + BigInt::from(0xd1b5_4a32_d192_ed03_u64);
  let a_big: BigInt = (BigInt::from(1u8) << 4094u32)
    + (BigInt::from(0x2545_f491_4f6c_dd1d_u64) << 1024u32)
    + BigInt::from(7u8);
  let xm = u4096::from_big(&m_big);
  let xa = u4096::from_big(&a_big);
  for exp_bits in [17u32, 256, 4096] {
    let e_big = exponents_of_exact_bits(exp_bits).swap_remove(1);
    let xe = u4096::from_big(&e_big);
    let got = both!(ModularOps::pow_mod(&xa, &xe, &xm));
    assert_eq!(
      got.to_big(),
      a_big.modpow(&e_big, &m_big),
      "u4096 window pow_mod exp_bits={exp_bits}"
    );
    assert_eq!(both!(ModularOps::checked_pow_mod(&xa, &xe, &xm)), Some(got));
  }
}

/// Checks `Uint<U16384, [u8; 2048]>` across the modular operations in the `Full` tier, evaluating
/// every shell's constants at 2048 narrow limbs.
#[inline(never)]
fn table_u16384_bytes() {
  type U16384Bytes = Uint<U16384, [u8; 2048]>;
  let mut m_limbs = [0u8; 2048];
  m_limbs[0] = 0xd3;
  m_limbs[1024] = 0x79;
  m_limbs[2047] = 0x91;
  let mut a_limbs = [0u8; 2048];
  a_limbs[0] = 0xf5;
  a_limbs[700] = 0x42;
  a_limbs[2047] = 0xb3;
  let mut b_limbs = [0u8; 2048];
  b_limbs[0] = 0x1d;
  b_limbs[1500] = 0x6e;
  b_limbs[2047] = 0x55;
  let mut e_limbs = [0u8; 2048];
  e_limbs[0] = 0x29;
  e_limbs[1] = 0x01;

  let m = <U16384Bytes>::from_limbs(m_limbs);
  let a = <U16384Bytes>::from_limbs(a_limbs);
  let b = <U16384Bytes>::from_limbs(b_limbs);
  let e = <U16384Bytes>::from_limbs(e_limbs);
  let (m_big, a_big, b_big, e_big) = (
    bigint::from_limbs(&m_limbs, false),
    bigint::from_limbs(&a_limbs, false),
    bigint::from_limbs(&b_limbs, false),
    bigint::from_limbs(&e_limbs, false),
  );

  let sum = both!(ModularOps::add_mod(&a, &b, &m));
  assert_eq!(
    bigint::from_limbs(sum.as_limbs(), false),
    (&a_big + &b_big) % &m_big
  );
  let diff = both!(ModularOps::sub_mod(&a, &b, &m));
  assert_eq!(
    bigint::from_limbs(diff.as_limbs(), false),
    bigint::div_rem_euclid(&(&a_big - &b_big), &m_big).1
  );
  let neg = both!(ModularOps::neg_mod(&a, &m));
  assert_eq!(
    bigint::from_limbs(neg.as_limbs(), false),
    bigint::div_rem_euclid(&-&a_big, &m_big).1
  );
  let prod = both!(ModularOps::mul_mod(&a, &b, &m));
  assert_eq!(
    bigint::from_limbs(prod.as_limbs(), false),
    (&a_big * &b_big) % &m_big
  );
  let inv = both!(ModularOps::inv_mod(&a, &m));
  assert_eq!(
    inv.map(|v| bigint::from_limbs(v.as_limbs(), false)),
    a_big.modinv(&m_big)
  );
  let pow = both!(ModularOps::pow_mod(&a, &e, &m));
  assert_eq!(
    bigint::from_limbs(pow.as_limbs(), false),
    a_big.modpow(&e_big, &m_big)
  );
}

/// Checks `pow_mod` across every precomputed table size: 8, 64, 128, 256, 1024, 2048 and 4096 bits
/// in `Debug` (8 to 256 under Miri), plus 16384 (default and `[u8; 2048]`), 32768 and 65536 bits
/// in `Full`, each in its own `#[inline(never)]` frame.
#[test]
#[cfg_attr(
  all(miri, target_pointer_width = "32"),
  ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
)]
fn pow_mod_across_table_sizes() {
  table_u8();
  table_u64();
  table_u128();
  table_u256();
  if !tier().is_miri() {
    table_u1024();
    table_u2048();
    table_u4096_windows();
  }
  if tier().is_full() {
    table_u16384();
    table_u16384_bytes();
    table_u32768();
    table_u65536();
  }
}

/// Checks odd moduli, composite even moduli `2^t * m'` (`m' > 1` odd), and pure powers of two
/// `2^t` on `T` of `bits` bits, including bases with `z` trailing zeros around `exp * z = t`
/// (`t - 1`, `t`, `t + 1`) and exponents whose `exp * z` overflows `u64`.
macro_rules! check_modulus_kinds {
  ($ty:ty, $bits:literal, $shifts:expr) => {{
    let bits: u32 = $bits;
    let max_big = bigint::max(bits, false);
    let odd_full: BigInt = (&max_big >> 1u32) | BigInt::from(1u8);
    let odd_factor: BigInt = (BigInt::from(1u8) << (bits / 2)) + BigInt::from(15u8);

    // Pure odd modulus.
    let xm_odd = <$ty>::from_big(&odd_full);
    let odd_bases_big = [
      BigInt::ZERO,
      BigInt::from(1u8),
      BigInt::from(12u8),
      &odd_full - 1u8,
      max_big.clone(),
    ];
    let odd_bases: Vec<$ty> = odd_bases_big.iter().map(<$ty>::from_big).collect();
    let odd_exps_big = [
      BigInt::ZERO,
      BigInt::from(1u8),
      BigInt::from(29u8),
      BigInt::from(0x1_0001_u32),
    ];
    let odd_exps: Vec<$ty> = odd_exps_big.iter().map(<$ty>::from_big).collect();
    for (a_big, xa) in odd_bases_big.iter().zip(&odd_bases) {
      assert_eq!(
        both!(ModularOps::inv_mod(xa, &xm_odd)).map(Big::to_big),
        a_big.modinv(&odd_full)
      );
      for (e_big, xe) in odd_exps_big.iter().zip(&odd_exps) {
        assert_eq!(
          both!(ModularOps::pow_mod(xa, xe, &xm_odd)).to_big(),
          a_big.modpow(e_big, &odd_full)
        );
      }
    }

    let shifts: &[u32] = $shifts;
    for &t in shifts {
      let pow2_big = BigInt::from(1u8) << t;
      let mut kind_moduli = vec![pow2_big.clone()];
      if t + (bits / 2) + 2 < bits {
        let mixed = &odd_factor << t;
        if mixed <= max_big {
          kind_moduli.push(mixed);
        }
      }

      for m_big in &kind_moduli {
        let xm = <$ty>::from_big(m_big);
        let odd_core = BigInt::from(0x5eed_b16d_u64);

        // Check `inv_mod`, `add_mod`, `sub_mod`, `neg_mod`, `mul_mod` and `reduce_mod` on `2^t`
        // and `2^t * m'`.
        let probes_big = [
          BigInt::ZERO,
          BigInt::from(1u8),
          BigInt::from(2u8),
          (&odd_core % m_big) | BigInt::from(1u8),
          m_big - 1u8,
          m_big.clone(),
          max_big.clone(),
        ];
        let probes: Vec<$ty> = probes_big.iter().map(<$ty>::from_big).collect();
        for (a_big, xa) in probes_big.iter().zip(&probes) {
          assert_eq!(
            both!(ModularOps::reduce_mod(xa, &xm)).to_big(),
            a_big % m_big
          );
          assert_eq!(
            both!(ModularOps::neg_mod(xa, &xm)).to_big(),
            bigint::div_rem_euclid(&-a_big, m_big).1
          );
          assert_eq!(
            both!(ModularOps::inv_mod(xa, &xm)).map(Big::to_big),
            a_big.modinv(m_big),
            "inv_mod({a_big}, {m_big}) at {bits} bits"
          );
          for (b_big, xb) in probes_big.iter().zip(&probes) {
            assert_eq!(
              both!(ModularOps::add_mod(xa, xb, &xm)).to_big(),
              (a_big + b_big) % m_big
            );
            assert_eq!(
              both!(ModularOps::sub_mod(xa, xb, &xm)).to_big(),
              bigint::div_rem_euclid(&(a_big - b_big), m_big).1
            );
            assert_eq!(
              both!(ModularOps::mul_mod(xa, xb, &xm)).to_big(),
              (a_big * b_big) % m_big
            );
          }
        }

        // Trailing-zero sweeps around `exp * z = t`: `z = 0` (odd base), `z = 1`, `z = 2`,
        // `z = 3`, `z = t / 2`, `z = t - 1`, `z = t`, and `z = t + 1`, with exponents chosen so
        // `exp * z` lands below, at, and above `t`, plus `exp = 0`, `exp = 1`, and `max_big`.
        let mut zs = vec![0u32, 1, 2, 3, t / 2, t.saturating_sub(1), t, t + 1];
        zs.retain(|&z| z < bits);
        zs.sort_unstable();
        zs.dedup();

        for z in zs {
          let shifted_odd = (&odd_core << z) & &max_big;
          let base_reduced = if z == 0 {
            BigInt::from(5u8)
          } else if shifted_odd == BigInt::ZERO {
            BigInt::from(1u8) << z
          } else {
            shifted_odd | (BigInt::from(1u8) << z)
          };
          let mut candidate_bases = vec![base_reduced.clone()];
          let unreduced = m_big + (&base_reduced % m_big);
          if unreduced <= max_big {
            candidate_bases.push(unreduced);
          }

          let mut exp_vals = vec![BigInt::ZERO, BigInt::from(1u8), BigInt::from(2u8)];
          if z > 0 {
            let q = t / z;
            for cand in [q.saturating_sub(1), q, q + 1, q + 2] {
              let c_big = BigInt::from(cand);
              if c_big <= max_big {
                exp_vals.push(c_big);
              }
            }
            if t >= 1 {
              // Exact boundary `exp * z` in `{t - 1, t, t + 1}` whenever `z` divides it (`z = 1`
              // always hits all three).
              for target in [t - 1, t, t + 1] {
                if target.is_multiple_of(z) {
                  let exact_e = BigInt::from(target / z);
                  if exact_e <= max_big {
                    exp_vals.push(exact_e);
                  }
                }
              }
            }
          }
          // Large exponent where `exp * z` overflows 64 bits on widths >= 256.
          if bits <= 256 || tier().is_full() {
            exp_vals.push(max_big.clone());
          } else {
            exp_vals.push((BigInt::from(1u8) << 65u32) + BigInt::from(7u8));
          }
          exp_vals.sort_unstable();
          exp_vals.dedup();
          let exps: Vec<$ty> = exp_vals.iter().map(<$ty>::from_big).collect();

          for a_big in &candidate_bases {
            let xa = <$ty>::from_big(a_big);
            for (e_big, xe) in exp_vals.iter().zip(&exps) {
              let got = both!(ModularOps::pow_mod(&xa, xe, &xm));
              assert_eq!(
                got.to_big(),
                a_big.modpow(e_big, m_big),
                "pow_mod({a_big}, {e_big}, {m_big}) at {bits} bits (t={t}, z={z})"
              );
              assert_eq!(both!(ModularOps::checked_pow_mod(&xa, xe, &xm)), Some(got));
            }
          }
        }
      }
    }
  }};
}

#[inline(never)]
fn check_moduli_u64() {
  let shifts: &[u32] = if tier().is_miri() {
    &[1, 12, 63]
  } else {
    &[1, 2, 12, 31, 32, 63]
  };
  check_modulus_kinds!(Uint<U64>, 64, shifts);
}

#[inline(never)]
fn check_moduli_u256() {
  let shifts: &[u32] = if tier().is_miri() {
    &[1, 64, 130]
  } else {
    &[1, 12, 63, 64, 65, 130, 255]
  };
  check_modulus_kinds!(u256, 256, shifts);
}

#[inline(never)]
fn check_moduli_u4096() {
  check_modulus_kinds!(u4096, 4096, &[1, 12, 64, 65, 130, 2048, 4095]);
}

/// Checks odd, `2^t * m'` (`m' > 1`), and `2^t` moduli at 64, 256 and 4096 bits, with bases of
/// trailing-zero count `z` sweeping across `exp * z = t`.
#[test]
#[cfg_attr(
  all(miri, target_pointer_width = "32"),
  ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
)]
fn moduli_of_every_kind_and_trailing_zero_thresholds() {
  check_moduli_u64();
  check_moduli_u256();
  if !tier().is_miri() {
    check_moduli_u4096();
  }
}

/// Checks `u4096` with an odd 64-bit modulus and with a two-limb odd modulus, using a 4096-bit
/// base and a 4096-bit exponent (64-bit exponent in `Debug` and `Miri`).
#[inline(never)]
fn check_short_moduli_in_u4096() {
  let mut base_limbs = [0u64; 64];
  base_limbs[0] = 0x1234_5678_9abc_def5;
  base_limbs[19] = 0x2545_f491_4f6c_dd1d;
  base_limbs[47] = 0x9e37_79b9_7f4a_7c15;
  base_limbs[63] = 0xb504_f333_f9de_6485;
  let base = u4096::from_limbs(base_limbs);
  let base_big = base.to_big();
  assert_eq!(base_big.bits(), 4096);

  let exp = if tier().is_full() {
    let mut exp_limbs = [0u64; 64];
    exp_limbs[0] = 0xd1b5_4a32_d192_ed03;
    exp_limbs[23] = 0x5eed_b16e_ab17_0101;
    exp_limbs[51] = 0xfedc_ba98_7654_3211;
    exp_limbs[63] = 0x9e37_79b9_7f4a_7c15;
    u4096::from_limbs(exp_limbs)
  } else {
    u4096::from(0xd1b5_4a32_d192_ed03_u64)
  };
  let exp_big = exp.to_big();
  assert_eq!(exp_big.bits(), if tier().is_full() { 4096 } else { 64 });

  // One-limb odd 64-bit modulus in `u4096`.
  let m1 = u4096::from(0xffff_ffff_ffff_ffc5_u64);
  let m1_big = m1.to_big();
  assert_eq!(m1_big.bits(), 64);

  // Two-limb odd modulus in `u4096`.
  let mut m2_limbs = [0u64; 64];
  m2_limbs[0] = 0xd1b5_4a32_d192_ed03;
  m2_limbs[1] = 0x9e37_79b9_7f4a_7c15;
  let m2 = u4096::from_limbs(m2_limbs);
  let m2_big = m2.to_big();
  assert_eq!(m2_big.bits(), 128);

  for (xm, m_big) in [(&m1, &m1_big), (&m2, &m2_big)] {
    assert_eq!(
      both!(ModularOps::reduce_mod(&base, xm)).to_big(),
      &base_big % m_big
    );
    assert_eq!(
      both!(ModularOps::add_mod(&base, &exp, xm)).to_big(),
      (&base_big + &exp_big) % m_big
    );
    assert_eq!(
      both!(ModularOps::sub_mod(&base, &exp, xm)).to_big(),
      bigint::div_rem_euclid(&(&base_big - &exp_big), m_big).1
    );
    assert_eq!(
      both!(ModularOps::neg_mod(&base, xm)).to_big(),
      bigint::div_rem_euclid(&-&base_big, m_big).1
    );
    assert_eq!(
      both!(ModularOps::mul_mod(&base, &exp, xm)).to_big(),
      (&base_big * &exp_big) % m_big
    );
    assert_eq!(
      both!(ModularOps::inv_mod(&base, xm)).map(Big::to_big),
      base_big.modinv(m_big)
    );
    let pow = both!(ModularOps::pow_mod(&base, &exp, xm));
    assert_eq!(pow.to_big(), base_big.modpow(&exp_big, m_big));
    assert_eq!(
      both!(ModularOps::checked_pow_mod(&base, &exp, xm)),
      Some(pow)
    );
  }
}

#[test]
#[cfg_attr(
  all(miri, target_pointer_width = "32"),
  ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
)]
fn wide_base_and_exponent_with_short_moduli() {
  check_short_moduli_in_u4096();
}

/// Checks moduli of 93, 94 and 95 significant limbs inside `Uint<Sum<U4096, U2048>>` (96 limbs),
/// with a 32-bit exponent in `Debug` and a 300-bit exponent in `Full`.
#[inline(never)]
fn check_ninety_four_limb_boundary() {
  type U6144 = Uint<typenum::Sum<U4096, U2048>>;

  let mut a_limbs = [0u64; 96];
  a_limbs[0] = 0x2545_f491_4f6c_dd1d;
  a_limbs[40] = 0x5eed_b16e_ab17_0101;
  a_limbs[95] = 0x9000_0000_0000_0001;
  let a = U6144::from_limbs(a_limbs);
  let a_big = a.to_big();

  let mut b_limbs = [0u64; 96];
  b_limbs[0] = 0x1234_5678_9abc_def7;
  b_limbs[60] = 0xfedc_ba98_7654_3210;
  b_limbs[92] = 0x3333_3333_3333_3333;
  let b = U6144::from_limbs(b_limbs);
  let b_big = b.to_big();

  let exp_bits = if tier().is_full() { 300u32 } else { 32u32 };
  let exp_big = exponents_of_exact_bits(exp_bits).swap_remove(1);
  assert_eq!(exp_big.bits(), u64::from(exp_bits));
  let exp = U6144::from_big(&exp_big);

  for len in [93usize, 94, 95] {
    let mut m_limbs = [0u64; 96];
    m_limbs[0] = 0xd1b5_4a32_d192_ed03;
    m_limbs[len / 2] = 0x9e37_79b9_7f4a_7c15;
    m_limbs[len - 1] = 0x8000_0000_0000_0005;
    let m = U6144::from_limbs(m_limbs);
    let m_big = m.to_big();
    assert_eq!(m_big.bits().div_ceil(64), len as u64);

    assert_eq!(
      both!(ModularOps::reduce_mod(&a, &m)).to_big(),
      &a_big % &m_big
    );
    assert_eq!(
      both!(ModularOps::add_mod(&a, &b, &m)).to_big(),
      (&a_big + &b_big) % &m_big
    );
    assert_eq!(
      both!(ModularOps::sub_mod(&a, &b, &m)).to_big(),
      bigint::div_rem_euclid(&(&a_big - &b_big), &m_big).1
    );
    assert_eq!(
      both!(ModularOps::neg_mod(&a, &m)).to_big(),
      bigint::div_rem_euclid(&-&a_big, &m_big).1
    );
    assert_eq!(
      both!(ModularOps::mul_mod(&a, &b, &m)).to_big(),
      (&a_big * &b_big) % &m_big
    );

    let inv = both!(ModularOps::inv_mod(&a, &m));
    let expected_inv = a_big.modinv(&m_big);
    assert!(expected_inv.is_some());
    assert_eq!(inv.map(Big::to_big), expected_inv);

    let pow_over = both!(ModularOps::pow_mod(&a, &exp, &m));
    assert_eq!(pow_over.to_big(), a_big.modpow(&exp_big, &m_big));
    assert_eq!(
      both!(ModularOps::checked_pow_mod(&a, &exp, &m)),
      Some(pow_over)
    );

    let pow_under = both!(ModularOps::pow_mod(&b, &exp, &m));
    assert_eq!(pow_under.to_big(), b_big.modpow(&exp_big, &m_big));
  }
}

#[test]
#[cfg_attr(
  all(miri, target_pointer_width = "32"),
  ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
)]
fn moduli_around_ninety_four_limbs() {
  if !tier().is_miri() {
    check_ninety_four_limb_boundary();
  }
}

/// Checks `a * inv(a) == 1`, Fermat's identities `a^(p - 1) == 1` and `a^(p - 2) == inv(a)` for
/// the primes `2^61 - 1` in `Uint<U64>`, `2^127 - 1` in `Uint<U128>` and `2^255 - 19` in `u256`,
/// and ring identities including left and right distributivity.
#[test]
fn modular_relations_and_prime_identities() {
  macro_rules! check_prime {
    ($ty:ty, $p:expr, [$($base:expr),+ $(,)?]) => {{
      let p: $ty = $p;
      let one = <$ty>::ONE;
      let two = one + one;
      let p_minus_1 = p - one;
      let p_minus_2 = p - two;

      assert_eq!(both!(ModularOps::inv_mod(&<$ty>::ZERO, &p)), None);
      assert_eq!(both!(ModularOps::inv_mod(&p, &p)), None);
      assert_eq!(both!(ModularOps::pow_mod(&<$ty>::ZERO, &p_minus_1, &p)), <$ty>::ZERO);

      for a in [$($base),+] {
        let fermat = both!(ModularOps::pow_mod(&a, &p_minus_1, &p));
        assert_eq!(fermat, one, "a^(p - 1) == 1");
        let pow_inv = both!(ModularOps::pow_mod(&a, &p_minus_2, &p));
        let inv = both!(ModularOps::inv_mod(&a, &p)).expect("nonzero mod prime is invertible");
        assert_eq!(pow_inv, inv, "a^(p - 2) == inv(a)");
        assert_eq!(both!(ModularOps::mul_mod(&a, &inv, &p)), one, "a * inv(a) == 1");
        assert_eq!(
          both!(ModularOps::inv_mod(&inv, &p)),
          Some(both!(ModularOps::reduce_mod(&a, &p)))
        );
      }
    }};
  }

  // `p = 2^61 - 1` in `Uint<U64>`.
  type U64Default = Uint<U64>;
  let p61: U64Default = (U64Default::ONE << 61u32) - U64Default::ONE;
  check_prime!(
    U64Default,
    p61,
    [
      U64Default::ONE,
      U64Default::from(2u64),
      U64Default::from(3u64),
      U64Default::from(0x1234_5678_9abc_def0_u64),
      p61 - U64Default::ONE,
      p61 + U64Default::from(42u64),
      U64Default::MAX,
    ]
  );

  // `p = 2^127 - 1` in `Uint<U128>`.
  type U128Default = Uint<U128>;
  let p127: U128Default = (U128Default::ONE << 127u32) - U128Default::ONE;
  check_prime!(
    U128Default,
    p127,
    [
      U128Default::ONE,
      U128Default::from(2u64),
      U128Default::from(19u64),
      (U128Default::from(0x9e37_79b9_7f4a_7c15_u64) << 64u32)
        | U128Default::from(0xd1b5_4a32_d192_ed03_u64),
      p127 - U128Default::ONE,
      p127 + U128Default::from(99u64),
      U128Default::MAX,
    ]
  );

  // `p = 2^255 - 19` in `u256`.
  let p25519: u256 = (u256::ONE << 255u32) - u256::from(19u64);
  check_prime!(
    u256,
    p25519,
    [
      u256::ONE,
      u256::from(2u64),
      u256::from(9u64),
      u256::from_limbs([
        0x1234_5678_9abc_def1,
        0x2545_f491_4f6c_dd1d,
        0x5eed_b16e_ab17_0101,
        0x3fff_ffff_ffff_ffff,
      ]),
      p25519 - u256::ONE,
      p25519 + u256::from(123u64),
      u256::MAX,
    ]
  );

  // `a * inv(a) == 1` and distributivity across odd and even composite moduli, including unreduced
  // operands at `u7`, `Uint<U64>` and `u256`.
  macro_rules! check_ring_identities {
    ($ty:ty, $moduli:expr, $operands:expr) => {{
      let moduli: &[$ty] = $moduli;
      let operands: &[$ty] = $operands;
      let zero = <$ty>::ZERO;
      let one = <$ty>::ONE;
      for m in moduli {
        for a in operands {
          let na = both!(ModularOps::neg_mod(a, m));
          assert_eq!(both!(ModularOps::add_mod(a, &na, m)), zero);
          if let Some(inv) = both!(ModularOps::inv_mod(a, m))
            && *m > one
          {
            assert_eq!(both!(ModularOps::mul_mod(a, &inv, m)), one);
          }
          for b in operands {
            assert_eq!(
              both!(ModularOps::sub_mod(a, b, m)),
              both!(ModularOps::add_mod(a, &both!(ModularOps::neg_mod(b, m)), m))
            );
            for c in operands {
              let b_plus_c = both!(ModularOps::add_mod(b, c, m));
              let lhs = both!(ModularOps::mul_mod(a, &b_plus_c, m));
              let ab = both!(ModularOps::mul_mod(a, b, m));
              let ac = both!(ModularOps::mul_mod(a, c, m));
              assert_eq!(lhs, both!(ModularOps::add_mod(&ab, &ac, m)));

              let a_plus_b = both!(ModularOps::add_mod(a, b, m));
              let rhs_dist = both!(ModularOps::mul_mod(&a_plus_b, c, m));
              let bc = both!(ModularOps::mul_mod(b, c, m));
              assert_eq!(rhs_dist, both!(ModularOps::add_mod(&ac, &bc, m)));
            }
          }
        }
      }
    }};
  }

  check_ring_identities!(
    u7,
    &[u7::new(2), u7::new(24), u7::new(64), u7::new(101), u7::MAX],
    &[u7::ZERO, u7::ONE, u7::new(25), u7::new(101), u7::MAX]
  );
  check_ring_identities!(
    u256,
    &[
      u256::from(1u64 << 40),
      u256::from_limbs([0, 0x9e37_79b9_7f4a_7c15, 3, 0]),
      p25519,
      u256::MAX,
    ],
    &[
      u256::ZERO,
      u256::ONE,
      u256::from_limbs([0xd1b5_4a32_d192_ed03, 7, 0, 1]),
      p25519,
      u256::MAX,
    ]
  );
}

/// Every plain method (`reduce_mod`, `add_mod`, `sub_mod`, `neg_mod`, `mul_mod`, `pow_mod`,
/// `inv_mod`) panics on a zero modulus in every build — including at 0 bits — with
/// `"attempt to calculate the remainder with a divisor of zero"` and reports the caller, both
/// inherently and through `ModularOps`, while every `checked_*` form returns `None`.
#[test]
fn zero_modulus_panics_in_every_build_and_reports_the_caller() {
  let msg = "attempt to calculate the remainder with a divisor of zero".to_string();
  let native_rem_msg = panic_of(|| black_box(1u8) % black_box(0))
    .expect("a panic")
    .0;
  assert_eq!(msg, native_rem_msg);

  macro_rules! check_zero_modulus {
    ($a:expr, $b:expr, $z:expr) => {{
      let (a, b, z) = ($a, $b, $z);
      assert_eq!(both!(ModularOps::checked_reduce_mod(&a, &z)), None);
      assert_eq!(both!(ModularOps::checked_add_mod(&a, &b, &z)), None);
      assert_eq!(both!(ModularOps::checked_sub_mod(&a, &b, &z)), None);
      assert_eq!(both!(ModularOps::checked_neg_mod(&a, &z)), None);
      assert_eq!(both!(ModularOps::checked_mul_mod(&a, &b, &z)), None);
      assert_eq!(both!(ModularOps::checked_pow_mod(&a, &b, &z)), None);
      assert_eq!(both!(ModularOps::checked_inv_mod(&a, &z)), None);

      panics_here!(a.reduce_mod(&z), msg);
      panics_here!(ModularOps::reduce_mod(&a, &z), msg);
      panics_here!(a.add_mod(&b, &z), msg);
      panics_here!(ModularOps::add_mod(&a, &b, &z), msg);
      panics_here!(a.sub_mod(&b, &z), msg);
      panics_here!(ModularOps::sub_mod(&a, &b, &z), msg);
      panics_here!(a.neg_mod(&z), msg);
      panics_here!(ModularOps::neg_mod(&a, &z), msg);
      panics_here!(a.mul_mod(&b, &z), msg);
      panics_here!(ModularOps::mul_mod(&a, &b, &z), msg);
      panics_here!(a.pow_mod(&b, &z), msg);
      panics_here!(ModularOps::pow_mod(&a, &b, &z), msg);
      panics_here!(a.inv_mod(&z), msg);
      panics_here!(ModularOps::inv_mod(&a, &z), msg);
    }};
  }

  type U64N = Uint<U64, u64>;
  type U200A = Uint<U200>;
  type U0B = Uint<U0, u8>;
  type U0B0 = Uint<U0, [u8; 0]>;
  type U0W0 = Uint<U0, [u64; 0]>;
  type U0W1 = Uint<U0, [u64; 1]>;

  check_zero_modulus!(u7::new(30), u7::new(45), u7::ZERO);
  check_zero_modulus!(U64N::MAX, U64N::ONE, U64N::ZERO);
  check_zero_modulus!(U200A::MAX, U200A::ONE, U200A::ZERO);
  check_zero_modulus!(u256::from(30u64), u256::MAX, u256::ZERO);

  // At 0 bits, the only value is zero, so every plain method panics.
  check_zero_modulus!(U0B::ZERO, U0B::ZERO, U0B::ZERO);
  check_zero_modulus!(U0B0::ZERO, U0B0::ZERO, U0B0::ZERO);
  check_zero_modulus!(U0W0::ZERO, U0W0::ZERO, U0W0::ZERO);
  check_zero_modulus!(U0W1::ZERO, U0W1::ZERO, U0W1::ZERO);

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    type Boxed256 = Uint<U256, Box<[u64; 4]>>;
    let a = Boxed256::from(30u64);
    let b = <Boxed256 as FixedInteger>::max_value();
    let z = <Boxed256 as FixedInteger>::zero();
    assert_eq!(ModularOps::checked_reduce_mod(&a, &z), None);
    assert_eq!(ModularOps::checked_add_mod(&a, &b, &z), None);
    assert_eq!(ModularOps::checked_sub_mod(&a, &b, &z), None);
    assert_eq!(ModularOps::checked_neg_mod(&a, &z), None);
    assert_eq!(ModularOps::checked_mul_mod(&a, &b, &z), None);
    assert_eq!(ModularOps::checked_pow_mod(&a, &b, &z), None);
    assert_eq!(ModularOps::checked_inv_mod(&a, &z), None);
    panics_here!(ModularOps::reduce_mod(&a, &z), msg);
    panics_here!(ModularOps::add_mod(&a, &b, &z), msg);
    panics_here!(ModularOps::sub_mod(&a, &b, &z), msg);
    panics_here!(ModularOps::neg_mod(&a, &z), msg);
    panics_here!(ModularOps::mul_mod(&a, &b, &z), msg);
    panics_here!(ModularOps::pow_mod(&a, &b, &z), msg);
    panics_here!(ModularOps::inv_mod(&a, &z), msg);
  }
}

/// Named edge cases across widths and storages: `MAX.add_mod(MAX, MAX) == 0`,
/// `MAX.mul_mod(MAX, MAX - 1) == 1` from 2 bits, `MAX.add_mod(MAX, MAX - 1) == 2` from 3 bits,
/// `inv_mod` at `0`, `1` and `m - 1`, `0^0 == 1` below moduli `> 1`, and modulus `1`.
#[test]
fn named_edges_at_one_and_limits() {
  macro_rules! check_modulus_one {
    ($($ty:ty),+ $(,)?) => {$(
      let zero = <$ty>::ZERO;
      let one = <$ty>::ONE;
      let max = <$ty>::MAX;
      assert_eq!(both!(ModularOps::add_mod(&max, &max, &max)), zero);
      assert_eq!(both!(ModularOps::sub_mod(&max, &max, &max)), zero);
      assert_eq!(both!(ModularOps::neg_mod(&max, &max)), zero);
      assert_eq!(both!(ModularOps::reduce_mod(&max, &max)), zero);
      assert_eq!(both!(ModularOps::mul_mod(&max, &max, &max)), zero);
      for a in [zero, one, max] {
        assert_eq!(both!(ModularOps::reduce_mod(&a, &one)), zero);
        assert_eq!(both!(ModularOps::neg_mod(&a, &one)), zero);
        assert_eq!(both!(ModularOps::inv_mod(&a, &one)), Some(zero));
        assert_eq!(both!(ModularOps::checked_inv_mod(&a, &one)), Some(zero));
        for b in [zero, one, max] {
          assert_eq!(both!(ModularOps::add_mod(&a, &b, &one)), zero);
          assert_eq!(both!(ModularOps::sub_mod(&a, &b, &one)), zero);
          assert_eq!(both!(ModularOps::mul_mod(&a, &b, &one)), zero);
          assert_eq!(both!(ModularOps::pow_mod(&a, &b, &one)), zero);
        }
      }
    )+};
  }

  macro_rules! check_from_two_bits {
    ($($ty:ty),+ $(,)?) => {$(
      let zero = <$ty>::ZERO;
      let one = <$ty>::ONE;
      let two = one + one;
      let max = <$ty>::MAX;
      let max_minus_1 = max - one;
      assert_eq!(both!(ModularOps::mul_mod(&max, &max, &max_minus_1)), one);
      for m in [two, max_minus_1, max] {
        assert_eq!(both!(ModularOps::inv_mod(&zero, &m)), None);
        assert_eq!(both!(ModularOps::checked_inv_mod(&zero, &m)), None);
        assert_eq!(both!(ModularOps::inv_mod(&one, &m)), Some(one));
        let m_minus_1 = m - one;
        assert_eq!(both!(ModularOps::inv_mod(&m_minus_1, &m)), Some(m_minus_1));
        assert_eq!(both!(ModularOps::pow_mod(&zero, &zero, &m)), one);
        assert_eq!(both!(ModularOps::pow_mod(&max, &zero, &m)), one);
      }
    )+};
  }

  macro_rules! check_from_three_bits {
    ($($ty:ty),+ $(,)?) => {$(
      let one = <$ty>::ONE;
      let two = one + one;
      let max = <$ty>::MAX;
      let max_minus_1 = max - one;
      assert_eq!(both!(ModularOps::add_mod(&max, &max, &max_minus_1)), two);
    )+};
  }

  check_modulus_one!(
    Uint<U1, u8>,
    Uint<U1, [u64; 1]>,
    Uint<U2, u8>,
    Uint<U2, [u64; 1]>,
    Uint<U3, u8>,
    u7,
    Uint<U8, u8>,
    Uint<U64, u64>,
    Uint<U128, u128>,
    u256,
    Uint<U256, [u128; 2]>,
    Uint<U256, [u8; 32]>,
  );

  check_from_two_bits!(
    Uint<U2, u8>,
    Uint<U2, [u64; 1]>,
    Uint<U3, u8>,
    Uint<U3, [u64; 1]>,
    u7,
    Uint<U8, u8>,
    Uint<U63>,
    Uint<U64, u64>,
    Uint<U65>,
    Uint<U127>,
    Uint<U128, u128>,
    Uint<U129>,
    Uint<U200>,
    u256,
    Uint<U256, [u128; 2]>,
    Uint<U256, [u8; 32]>,
  );

  check_from_three_bits!(
    Uint<U3, u8>,
    Uint<U3, [u64; 1]>,
    u7,
    Uint<U8, u8>,
    Uint<U63>,
    Uint<U64, u64>,
    Uint<U65>,
    Uint<U127>,
    Uint<U128, u128>,
    Uint<U129>,
    Uint<U200>,
    u256,
    Uint<U256, [u128; 2]>,
    Uint<U256, [u8; 32]>,
  );

  if !tier().is_miri() {
    check_modulus_one!(u4096);
    check_from_two_bits!(u4096);
    check_from_three_bits!(u4096);
  }
}

/// All fourteen inherent `const fn` methods evaluate in `const` items across native and limb-array
/// storages.
#[test]
fn modular_in_constant_contexts() {
  const P: u7 = u7::new(101);

  const REDUCE: u7 = u7::MAX.reduce_mod(&P);
  const CHECKED_REDUCE: Option<u7> = u7::MAX.checked_reduce_mod(&P);
  const CHECKED_REDUCE_NONE: Option<u7> = u7::ONE.checked_reduce_mod(&u7::ZERO);

  const ADD: u7 = u7::new(100).add_mod(&u7::new(100), &P);
  const CHECKED_ADD: Option<u7> = u7::new(100).checked_add_mod(&u7::new(100), &P);
  const CHECKED_ADD_NONE: Option<u7> = u7::ONE.checked_add_mod(&u7::ONE, &u7::ZERO);

  const SUB: u7 = u7::new(10).sub_mod(&u7::new(30), &P);
  const CHECKED_SUB: Option<u7> = u7::new(10).checked_sub_mod(&u7::new(30), &P);
  const CHECKED_SUB_NONE: Option<u7> = u7::ONE.checked_sub_mod(&u7::ONE, &u7::ZERO);

  const NEG: u7 = u7::MAX.neg_mod(&P);
  const CHECKED_NEG: Option<u7> = u7::MAX.checked_neg_mod(&P);
  const CHECKED_NEG_NONE: Option<u7> = u7::ONE.checked_neg_mod(&u7::ZERO);

  const MUL: u7 = u7::MAX.mul_mod(&u7::MAX, &u7::new(10));
  const CHECKED_MUL: Option<u7> = u7::MAX.checked_mul_mod(&u7::MAX, &u7::new(10));
  const CHECKED_MUL_NONE: Option<u7> = u7::ONE.checked_mul_mod(&u7::ONE, &u7::ZERO);

  const POW_100: u7 = u7::new(3).pow_mod(&u7::new(100), &P);
  const POW_99: u7 = u7::new(3).pow_mod(&u7::new(99), &P);
  const CHECKED_POW: Option<u7> = u7::new(3).checked_pow_mod(&u7::new(99), &P);
  const CHECKED_POW_NONE: Option<u7> = u7::new(3).checked_pow_mod(&u7::ONE, &u7::ZERO);

  const INV_3: Option<u7> = u7::new(3).inv_mod(&P);
  const INV_EVEN: Option<u7> = u7::new(2).inv_mod(&u7::new(100));
  const CHECKED_INV_3: Option<u7> = u7::new(3).checked_inv_mod(&P);
  const CHECKED_INV_EVEN: Option<u7> = u7::new(2).checked_inv_mod(&u7::new(100));
  const CHECKED_INV_ZERO: Option<u7> = u7::new(3).checked_inv_mod(&u7::ZERO);

  // All fourteen inherent `const fn`s on `u256`.
  const P256: u256 = u256::from_limbs([
    0xffff_ffff_ffff_ffed,
    u64::MAX,
    u64::MAX,
    0x7fff_ffff_ffff_ffff,
  ]);
  const THREE256: u256 = u256::from_limbs([3, 0, 0, 0]);
  const W_RED: u256 = u256::MAX.reduce_mod(&P256);
  const W_CRED: Option<u256> = u256::MAX.checked_reduce_mod(&P256);
  const W_ADD: u256 = u256::MAX.add_mod(&u256::MAX, &P256);
  const W_CADD: Option<u256> = u256::MAX.checked_add_mod(&u256::MAX, &P256);
  const W_SUB: u256 = u256::ONE.sub_mod(&THREE256, &P256);
  const W_CSUB: Option<u256> = u256::ONE.checked_sub_mod(&THREE256, &P256);
  const W_NEG: u256 = THREE256.neg_mod(&P256);
  const W_CNEG: Option<u256> = THREE256.checked_neg_mod(&P256);
  const W_MUL: u256 = u256::MAX.mul_mod(&u256::MAX, &P256);
  const W_CMUL: Option<u256> = u256::MAX.checked_mul_mod(&u256::MAX, &P256);
  const W_POW: u256 = THREE256.pow_mod(&u256::from_limbs([5, 0, 0, 0]), &P256);
  const W_CPOW: Option<u256> = THREE256.checked_pow_mod(&u256::from_limbs([5, 0, 0, 0]), &P256);
  const W_INV: Option<u256> = THREE256.inv_mod(&P256);
  const W_CINV: Option<u256> = THREE256.checked_inv_mod(&P256);

  assert_eq!(REDUCE, u7::new(26));
  assert_eq!(CHECKED_REDUCE, Some(u7::new(26)));
  assert_eq!(CHECKED_REDUCE_NONE, None);
  assert_eq!(ADD, u7::new(99));
  assert_eq!(CHECKED_ADD, Some(u7::new(99)));
  assert_eq!(CHECKED_ADD_NONE, None);
  assert_eq!(SUB, u7::new(81));
  assert_eq!(CHECKED_SUB, Some(u7::new(81)));
  assert_eq!(CHECKED_SUB_NONE, None);
  assert_eq!(NEG, u7::new(75));
  assert_eq!(CHECKED_NEG, Some(u7::new(75)));
  assert_eq!(CHECKED_NEG_NONE, None);
  assert_eq!(MUL, u7::new(9));
  assert_eq!(CHECKED_MUL, Some(u7::new(9)));
  assert_eq!(CHECKED_MUL_NONE, None);
  assert_eq!(POW_100, u7::new(1));
  assert_eq!(POW_99, u7::new(34));
  assert_eq!(CHECKED_POW, Some(u7::new(34)));
  assert_eq!(CHECKED_POW_NONE, None);
  assert_eq!(INV_3, Some(u7::new(34)));
  assert_eq!(INV_EVEN, None);
  assert_eq!(CHECKED_INV_3, Some(u7::new(34)));
  assert_eq!(CHECKED_INV_EVEN, None);
  assert_eq!(CHECKED_INV_ZERO, None);

  assert_eq!(W_RED, u256::from(37u64));
  assert_eq!(W_CRED, Some(W_RED));
  assert_eq!(W_ADD, u256::from(74u64));
  assert_eq!(W_CADD, Some(W_ADD));
  assert_eq!(W_SUB, P256 - u256::from(2u64));
  assert_eq!(W_CSUB, Some(W_SUB));
  assert_eq!(W_NEG, P256 - THREE256);
  assert_eq!(W_CNEG, Some(W_NEG));
  assert_eq!(W_MUL, u256::from(37u64 * 37));
  assert_eq!(W_CMUL, Some(W_MUL));
  assert_eq!(W_POW, u256::from(243u64));
  assert_eq!(W_CPOW, Some(W_POW));
  assert_eq!(
    W_INV,
    Some(u256::from_limbs([
      0x5555_5555_5555_5549,
      0x5555_5555_5555_5555,
      0x5555_5555_5555_5555,
      0x5555_5555_5555_5555,
    ]))
  );
  assert_eq!(W_CINV, W_INV);
}

/// Checks all fourteen `ModularOps` trait methods on `Uint<U256, Box<[u64; 4]>>` against
/// `Uint<U256, [u64; 4]>` across odd, even, power-of-two, one-limb, unit and zero moduli.
#[cfg(any(feature = "std", feature = "alloc"))]
#[test]
fn boxed_modular_matches_array() {
  type Boxed256 = Uint<U256, Box<[u64; 4]>>;
  type Inline256 = Uint<U256, [u64; 4]>;

  let to_boxed =
    |limbs: [u64; 4]| <Boxed256 as ArrayInteger>::checked_from_limbs(limbs).expect("in range");

  let limb_sets: &[[u64; 4]] = &[
    [0, 0, 0, 0],
    [1, 0, 0, 0],
    [7, 0, 0, 0],
    [0, 0, 1 << 12, 0],
    [0, 0xd1b5_4a32_d192_ed03, 0x9e37_79b9_7f4a_7c15, 0],
    [
      0xffff_ffff_ffff_ffed,
      u64::MAX,
      u64::MAX,
      0x7fff_ffff_ffff_ffff,
    ],
    [u64::MAX, u64::MAX, u64::MAX, u64::MAX],
  ];

  let inline_vals: Vec<Inline256> = limb_sets
    .iter()
    .copied()
    .map(Inline256::from_limbs)
    .collect();
  let boxed_vals: Vec<Boxed256> = limb_sets.iter().copied().map(to_boxed).collect();

  for (im, bm) in inline_vals.iter().zip(&boxed_vals) {
    let is_zero = *im == Inline256::ZERO;
    for (ia, ba) in inline_vals.iter().zip(&boxed_vals) {
      assert_eq!(
        ModularOps::checked_reduce_mod(ba, bm).map(|v| v.to_limbs()),
        ia.checked_reduce_mod(im).map(|v| v.to_limbs())
      );
      assert_eq!(
        ModularOps::checked_neg_mod(ba, bm).map(|v| v.to_limbs()),
        ia.checked_neg_mod(im).map(|v| v.to_limbs())
      );
      assert_eq!(
        ModularOps::checked_inv_mod(ba, bm).map(|v| v.to_limbs()),
        ia.checked_inv_mod(im).map(|v| v.to_limbs())
      );
      if !is_zero {
        assert_eq!(
          ModularOps::reduce_mod(ba, bm).to_limbs(),
          ia.reduce_mod(im).to_limbs()
        );
        assert_eq!(
          ModularOps::neg_mod(ba, bm).to_limbs(),
          ia.neg_mod(im).to_limbs()
        );
        assert_eq!(
          ModularOps::inv_mod(ba, bm).map(|v| v.to_limbs()),
          ia.inv_mod(im).map(|v| v.to_limbs())
        );
      }

      for (ib, bb) in inline_vals.iter().zip(&boxed_vals) {
        assert_eq!(
          ModularOps::checked_add_mod(ba, bb, bm).map(|v| v.to_limbs()),
          ia.checked_add_mod(ib, im).map(|v| v.to_limbs())
        );
        assert_eq!(
          ModularOps::checked_sub_mod(ba, bb, bm).map(|v| v.to_limbs()),
          ia.checked_sub_mod(ib, im).map(|v| v.to_limbs())
        );
        assert_eq!(
          ModularOps::checked_mul_mod(ba, bb, bm).map(|v| v.to_limbs()),
          ia.checked_mul_mod(ib, im).map(|v| v.to_limbs())
        );
        assert_eq!(
          ModularOps::checked_pow_mod(ba, bb, bm).map(|v| v.to_limbs()),
          ia.checked_pow_mod(ib, im).map(|v| v.to_limbs())
        );
        if !is_zero {
          assert_eq!(
            ModularOps::add_mod(ba, bb, bm).to_limbs(),
            ia.add_mod(ib, im).to_limbs()
          );
          assert_eq!(
            ModularOps::sub_mod(ba, bb, bm).to_limbs(),
            ia.sub_mod(ib, im).to_limbs()
          );
          assert_eq!(
            ModularOps::mul_mod(ba, bb, bm).to_limbs(),
            ia.mul_mod(ib, im).to_limbs()
          );
          assert_eq!(
            ModularOps::pow_mod(ba, bb, bm).to_limbs(),
            ia.pow_mod(ib, im).to_limbs()
          );
        }
      }
    }
  }
}
