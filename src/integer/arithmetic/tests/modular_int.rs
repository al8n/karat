//! The arithmetic modulo a modulus of `Int`, through the inherent `const fn`s and the trait
//! against `i128` at small widths and against `num-bigint` across the widths of the arithmetic,
//! positive and negative moduli and exponents, `MIN` as modulus, operand and exponent, panics on
//! a zero modulus and on a negative power without an inverse, constants and a heap storage.

use typenum::{U3, U4, U5, U6, U192, U16384, U65536};

use super::*;
#[cfg(any(feature = "std", feature = "alloc"))]
use crate::ArrayInteger;
use crate::{ModularOps, i4096};

/// Multiplicative inverse of signed `a` modulo `|modulus|` (`|modulus| >= 1`) in `i128`, or
/// `Some(0)` when `|modulus| == 1`.
fn oracle_inv_i128(a: i128, modulus: i128) -> Option<i128> {
  let m = modulus.abs();
  if m == 1 {
    return Some(0);
  }
  let r = a.rem_euclid(m);
  (0..m).find(|&x| (r * x) % m == 1)
}

/// `base^exp` modulo `|modulus|` (`|modulus| >= 1`) in `i128`, raising the modular inverse to
/// `|exp|` when `exp < 0` and returning `None` when no inverse exists.
fn oracle_pow_i128(base: i128, exp: i128, modulus: i128) -> Option<i128> {
  let m = modulus.abs();
  if m == 1 {
    return Some(0);
  }
  let mut b = base.rem_euclid(m);
  if exp < 0 {
    b = oracle_inv_i128(b, m)?;
  }
  let mut acc = 1i128;
  let mut e = exp.unsigned_abs();
  while e > 0 {
    if (e & 1) == 1 {
      acc = (acc * b) % m;
    }
    b = (b * b) % m;
    e >>= 1u32;
  }
  Some(acc)
}

/// Checks `(self, rhs, modulus)` and `(self, modulus)` of `$ty` at `$bits` bits across
/// `every_value($bits, true, $step)` through the inherent `const fn`s and `ModularOps`.
macro_rules! sweep_small_signed_modular {
  ($ty:ty, $bits:expr, $step:expr, $from:expr, $val:expr) => {{
    let bits: u32 = $bits;
    let from: fn(i128) -> $ty = $from;
    let val: fn(&$ty) -> i128 = $val;
    let nums = every_value(bits, true, $step);
    let values: Vec<$ty> = nums.iter().copied().map(from).collect();

    let zero_mod = from(0);
    for xa in &values {
      assert_eq!(both!(ModularOps::checked_reduce_mod(xa, &zero_mod)), None);
      assert_eq!(both!(ModularOps::checked_neg_mod(xa, &zero_mod)), None);
      assert_eq!(both!(ModularOps::checked_inv_mod(xa, &zero_mod)), None);
      for xb in &values {
        assert_eq!(both!(ModularOps::checked_add_mod(xa, xb, &zero_mod)), None);
        assert_eq!(both!(ModularOps::checked_sub_mod(xa, xb, &zero_mod)), None);
        assert_eq!(both!(ModularOps::checked_mul_mod(xa, xb, &zero_mod)), None);
        assert_eq!(both!(ModularOps::checked_pow_mod(xa, xb, &zero_mod)), None);
      }
    }

    for (&m, xm) in nums.iter().zip(&values) {
      if m == 0 {
        continue;
      }
      let m_abs = m.abs();
      for (&a, xa) in nums.iter().zip(&values) {
        let red = both!(ModularOps::reduce_mod(xa, xm));
        assert_eq!(
          val(&red),
          a.rem_euclid(m_abs),
          "reduce_mod({a}, {m}) in {bits} bits"
        );
        assert_eq!(both!(ModularOps::checked_reduce_mod(xa, xm)), Some(red));

        let neg = both!(ModularOps::neg_mod(xa, xm));
        assert_eq!(
          val(&neg),
          (-a).rem_euclid(m_abs),
          "neg_mod({a}, {m}) in {bits} bits"
        );
        assert_eq!(both!(ModularOps::checked_neg_mod(xa, xm)), Some(neg));

        let inv = both!(ModularOps::inv_mod(xa, xm));
        let exp_inv = oracle_inv_i128(a, m);
        assert_eq!(
          inv.as_ref().map(&val),
          exp_inv,
          "inv_mod({a}, {m}) in {bits} bits"
        );
        assert_eq!(both!(ModularOps::checked_inv_mod(xa, xm)), inv);

        for (&b, xb) in nums.iter().zip(&values) {
          let sum = both!(ModularOps::add_mod(xa, xb, xm));
          assert_eq!(
            val(&sum),
            (a + b).rem_euclid(m_abs),
            "add_mod({a}, {b}, {m}) in {bits} bits"
          );
          assert_eq!(both!(ModularOps::checked_add_mod(xa, xb, xm)), Some(sum));

          let diff = both!(ModularOps::sub_mod(xa, xb, xm));
          assert_eq!(
            val(&diff),
            (a - b).rem_euclid(m_abs),
            "sub_mod({a}, {b}, {m}) in {bits} bits"
          );
          assert_eq!(both!(ModularOps::checked_sub_mod(xa, xb, xm)), Some(diff));

          let prod = both!(ModularOps::mul_mod(xa, xb, xm));
          assert_eq!(
            val(&prod),
            (a * b).rem_euclid(m_abs),
            "mul_mod({a}, {b}, {m}) in {bits} bits"
          );
          assert_eq!(both!(ModularOps::checked_mul_mod(xa, xb, xm)), Some(prod));

          let cpow = both!(ModularOps::checked_pow_mod(xa, xb, xm));
          let exp_pow = oracle_pow_i128(a, b, m);
          assert_eq!(
            cpow.as_ref().map(&val),
            exp_pow,
            "checked_pow_mod({a}, {b}, {m}) in {bits} bits"
          );
          if let Some(expected) = exp_pow {
            let pow = both!(ModularOps::pow_mod(xa, xb, xm));
            assert_eq!(val(&pow), expected, "pow_mod({a}, {b}, {m}) in {bits} bits");
          }
        }
      }
    }
  }};
}

/// Checks width `B` (`1 <= bits <= 7`) in `i8`, `[u8; 1]` and `[u64; 1]` with stride `step`.
#[inline(never)]
fn check_small_signed_width<B>(bits: u32, step: usize)
where
  B: FitsBits<i8> + FitsBits<[u8; 1]> + FitsBits<[u64; 1]>,
{
  sweep_small_signed_modular!(
    Int<B, i8>,
    bits,
    step,
    |v| <Int<B, i8>>::new(v as i8),
    |x| i128::from(x.value())
  );
  sweep_small_signed_modular!(
    Int<B, [u8; 1]>,
    bits,
    step,
    |v| <Int<B, [u8; 1]>>::checked_from_limbs(limbs_of(v)).expect("in range"),
    |x| value_of_limbs(x.as_limbs(), true)
  );
  sweep_small_signed_modular!(
    Int<B, [u64; 1]>,
    bits,
    step,
    |v| <Int<B, [u64; 1]>>::checked_from_limbs(limbs_of(v)).expect("in range"),
    |x| value_of_limbs(x.as_limbs(), true)
  );
}

/// Exhaustive triples at 0 to 3 bits under Miri, 0 to 4 bits (plus strided 7 bits) in Debug, and
/// 0 to 5 bits (plus strided 6 and 7 bits) in Full across `Int<B, i8>`, `Int<B, [u8; 1]>` and
/// `Int<B, [u64; 1]>`.
#[test]
fn every_operand_up_to_seven_bits() {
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

  check_zero!(Int<U0, i8>, Int::<U0, i8>::ZERO);
  check_zero!(Int<U0, [u8; 0]>, Int::<U0, [u8; 0]>::ZERO);
  check_zero!(Int<U0, [u8; 1]>, Int::<U0, [u8; 1]>::ZERO);
  check_zero!(Int<U0, [u64; 0]>, Int::<U0, [u64; 0]>::ZERO);
  check_zero!(Int<U0, [u64; 1]>, Int::<U0, [u64; 1]>::ZERO);

  check_small_signed_width::<U1>(1, 1);
  check_small_signed_width::<U2>(2, 1);
  check_small_signed_width::<U3>(3, 1);
  if !tier().is_miri() {
    check_small_signed_width::<U4>(4, 1);
    check_small_signed_width::<U7>(7, 17);
  }
  if tier().is_full() {
    check_small_signed_width::<U5>(5, 1);
    check_small_signed_width::<U6>(6, 3);
    check_small_signed_width::<U7>(7, 5);
  }
}

/// Checks one-bit `Int<U1, R>` (values `0` and `-1`): modulus `-1` has magnitude `1`, so every
/// operation returns `ZERO` and `inv_mod` returns `Some(ZERO)`.
#[test]
fn one_bit_signed_modular() {
  let msg = "attempt to calculate the remainder with a divisor of zero".to_string();

  macro_rules! check_u1 {
    ($ty:ty) => {{
      let zero = <$ty>::ZERO;
      let min = <$ty>::MIN;
      for a in [zero, min] {
        assert_eq!(both!(ModularOps::reduce_mod(&a, &min)), zero);
        assert_eq!(both!(ModularOps::checked_reduce_mod(&a, &min)), Some(zero));
        assert_eq!(both!(ModularOps::neg_mod(&a, &min)), zero);
        assert_eq!(both!(ModularOps::checked_neg_mod(&a, &min)), Some(zero));
        assert_eq!(both!(ModularOps::inv_mod(&a, &min)), Some(zero));
        assert_eq!(both!(ModularOps::checked_inv_mod(&a, &min)), Some(zero));
        panics_here!(a.reduce_mod(&zero), msg);
        panics_here!(a.inv_mod(&zero), msg);
        for b in [zero, min] {
          assert_eq!(both!(ModularOps::add_mod(&a, &b, &min)), zero);
          assert_eq!(both!(ModularOps::sub_mod(&a, &b, &min)), zero);
          assert_eq!(both!(ModularOps::mul_mod(&a, &b, &min)), zero);
          assert_eq!(both!(ModularOps::pow_mod(&a, &b, &min)), zero);
          assert_eq!(both!(ModularOps::checked_pow_mod(&a, &b, &min)), Some(zero));
        }
      }
    }};
  }

  check_u1!(Int<U1, i8>);
  check_u1!(Int<U1, [u8; 1]>);
  check_u1!(Int<U1, [u64; 1]>);
}

/// `|v|` as a non-negative `BigInt`.
fn big_abs(v: &BigInt) -> BigInt {
  if *v < BigInt::ZERO { -v } else { v.clone() }
}

/// Euclidean residue of `v` modulo `|m|` in `0..|m|`.
fn big_mod(v: &BigInt, m: &BigInt) -> BigInt {
  bigint::div_rem_euclid(v, &big_abs(m)).1
}

/// Multiplicative inverse of `v` modulo `|m|` (`|m| >= 1`), returning `Some(0)` at `|m| == 1`.
fn big_inv(v: &BigInt, m: &BigInt) -> Option<BigInt> {
  let m_abs = big_abs(m);
  if m_abs == BigInt::from(1u8) {
    Some(BigInt::ZERO)
  } else {
    bigint::div_rem_euclid(v, &m_abs).1.modinv(&m_abs)
  }
}

/// `base^exp` modulo `|m|` (`|m| >= 1`), raising the inverse of `base` to `|exp|` when `exp < 0`
/// and returning `None` when `exp < 0` and no inverse exists.
fn big_pow(base: &BigInt, exp: &BigInt, m: &BigInt) -> Option<BigInt> {
  let m_abs = big_abs(m);
  if m_abs == BigInt::from(1u8) {
    return Some(BigInt::ZERO);
  }
  if *exp < BigInt::ZERO {
    let inv = big_inv(base, &m_abs)?;
    let abs_exp: BigInt = -exp;
    Some(inv.modpow(&abs_exp, &m_abs))
  } else {
    let b_red = bigint::div_rem_euclid(base, &m_abs).1;
    Some(b_red.modpow(exp, &m_abs))
  }
}

/// Checks all fourteen modular methods (inherent and through `ModularOps`) on signed `$ty` of
/// `$bits` bits (`$bits >= 7`) against `num-bigint` across signed samples.
macro_rules! check_signed_wide_type {
  ($ty:ty, $bits:literal, $count:expr) => {{
    let bits: u32 = $bits;
    let mut samples = big_samples(bits, true, $count);
    for extra in [-15i32, -12, -4, -3, -2, 2, 3, 4, 12, 15] {
      let b = BigInt::from(extra);
      if b >= bigint::min(bits, true) && b <= bigint::max(bits, true) {
        samples.push(b);
      }
    }
    samples.sort_unstable();
    samples.dedup();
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

    let exps_big: Vec<BigInt> = if bits > 256 && !tier().is_full() {
      let mut e = vec![
        BigInt::from(-0x9e37_79b9_i64),
        BigInt::from(-29i32),
        BigInt::from(-3i32),
        BigInt::from(-2i32),
        BigInt::from(-1i32),
        BigInt::ZERO,
        BigInt::from(1u8),
        BigInt::from(2u8),
        BigInt::from(29u8),
        BigInt::from(0x9e37_79b9_u64),
      ];
      e.retain(|v| *v >= bigint::min(bits, true) && *v <= bigint::max(bits, true));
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
          big_mod(a_big, m_big),
          "reduce_mod({a_big}, {m_big}) at {bits} bits"
        );
        assert_eq!(both!(ModularOps::checked_reduce_mod(xa, xm)), Some(red));

        let neg = both!(ModularOps::neg_mod(xa, xm));
        assert_eq!(
          neg.to_big(),
          big_mod(&-a_big, m_big),
          "neg_mod({a_big}, {m_big}) at {bits} bits"
        );
        assert_eq!(both!(ModularOps::checked_neg_mod(xa, xm)), Some(neg));

        let inv = both!(ModularOps::inv_mod(xa, xm));
        assert_eq!(
          inv.map(Big::to_big),
          big_inv(a_big, m_big),
          "inv_mod({a_big}, {m_big}) at {bits} bits"
        );
        assert_eq!(both!(ModularOps::checked_inv_mod(xa, xm)), inv);

        for (b_big, xb) in samples.iter().zip(&values) {
          let sum = both!(ModularOps::add_mod(xa, xb, xm));
          assert_eq!(
            sum.to_big(),
            big_mod(&(a_big + b_big), m_big),
            "add_mod({a_big}, {b_big}, {m_big}) at {bits} bits"
          );
          assert_eq!(both!(ModularOps::checked_add_mod(xa, xb, xm)), Some(sum));

          let diff = both!(ModularOps::sub_mod(xa, xb, xm));
          assert_eq!(
            diff.to_big(),
            big_mod(&(a_big - b_big), m_big),
            "sub_mod({a_big}, {b_big}, {m_big}) at {bits} bits"
          );
          assert_eq!(both!(ModularOps::checked_sub_mod(xa, xb, xm)), Some(diff));

          let prod = both!(ModularOps::mul_mod(xa, xb, xm));
          assert_eq!(
            prod.to_big(),
            big_mod(&(a_big * b_big), m_big),
            "mul_mod({a_big}, {b_big}, {m_big}) at {bits} bits"
          );
          assert_eq!(both!(ModularOps::checked_mul_mod(xa, xb, xm)), Some(prod));
        }

        for (e_big, xe) in exps_big.iter().zip(&exps) {
          let cpow = both!(ModularOps::checked_pow_mod(xa, xe, xm));
          let expected = big_pow(a_big, e_big, m_big);
          assert_eq!(
            cpow.map(Big::to_big),
            expected,
            "checked_pow_mod({a_big}, {e_big}, {m_big}) at {bits} bits"
          );
          if let Some(exp_val) = expected {
            let pow = both!(ModularOps::pow_mod(xa, xe, xm));
            assert_eq!(
              pow.to_big(),
              exp_val,
              "pow_mod({a_big}, {e_big}, {m_big}) at {bits} bits"
            );
          }
        }
      }
    }
  }};
}

macro_rules! signed_wide_frame {
  ($fn_name:ident, $ty:ty, $bits:literal) => {
    #[inline(never)]
    fn $fn_name(count: usize) {
      check_signed_wide_type!($ty, $bits, count);
    }
  };
}

signed_wide_frame!(check_i7, i7, 7);
signed_wide_frame!(check_i8, Int<U8>, 8);
signed_wide_frame!(check_i9, Int<U9>, 9);
signed_wide_frame!(check_i63, Int<U63>, 63);
signed_wide_frame!(check_i64, Int<U64>, 64);
signed_wide_frame!(check_i65, Int<U65>, 65);
signed_wide_frame!(check_i127, Int<U127>, 127);
signed_wide_frame!(check_i128, Int<U128>, 128);
signed_wide_frame!(check_i129, Int<U129>, 129);
signed_wide_frame!(check_i192, Int<U192>, 192);
signed_wide_frame!(check_i256, i256, 256);
signed_wide_frame!(check_i4096, i4096, 4096);

/// Checks 65536-bit signed `mul_mod`, `inv_mod`, and `pow_mod` with positive and negative 128-bit
/// exponents and a negative modulus in a dedicated frame, run in the `Full` tier.
#[inline(never)]
fn check_i65536() {
  type I = Int<U65536>;
  let mut m_limbs = [0u64; 1024];
  m_limbs[0] = 0xd1b5_4a32_d192_ed03;
  m_limbs[511] = 0x9e37_79b9_7f4a_7c15;
  m_limbs[1023] = 0x5000_0000_0000_0001;
  let m_pos = I::from_limbs(m_limbs);
  let m = -m_pos;

  let mut a_limbs = [0u64; 1024];
  a_limbs[0] = 0x1234_5678_9abc_def1;
  a_limbs[300] = 0xfedc_ba98_7654_3210;
  a_limbs[1023] = 0x6000_0000_0000_0001;
  let a = -I::from_limbs(a_limbs);

  let mut b_limbs = [0u64; 1024];
  b_limbs[0] = 0x2545_f491_4f6c_dd1d;
  b_limbs[700] = 0x5eed_b16e_ab17_0101;
  b_limbs[1023] = 0x3555_5555_5555_5555;
  let b = I::from_limbs(b_limbs);

  let mut e_limbs = [0u64; 1024];
  e_limbs[0] = 0xd1b5_4a32_d192_ed03;
  e_limbs[1] = 0x9e37_79b9_7f4a_7c15;
  let exp_pos = I::from_limbs(e_limbs);
  let exp_neg = -exp_pos;

  let (m_big, a_big, b_big, ep_big, en_big) = (
    m.to_big(),
    a.to_big(),
    b.to_big(),
    exp_pos.to_big(),
    exp_neg.to_big(),
  );

  let prod = both!(ModularOps::mul_mod(&a, &b, &m));
  assert_eq!(prod.to_big(), big_mod(&(&a_big * &b_big), &m_big));

  let inv = both!(ModularOps::inv_mod(&a, &m));
  assert_eq!(inv.map(Big::to_big), big_inv(&a_big, &m_big));

  let pow_pos = both!(ModularOps::pow_mod(&a, &exp_pos, &m));
  assert_eq!(Some(pow_pos.to_big()), big_pow(&a_big, &ep_big, &m_big));

  let pow_neg = both!(ModularOps::pow_mod(&a, &exp_neg, &m));
  assert_eq!(Some(pow_neg.to_big()), big_pow(&a_big, &en_big, &m_big));

  // Non-invertible 65536-bit signed pair with a 600-limb common factor (`>= 566`).
  let mut g_limbs = [0u64; 1024];
  g_limbs[0] = 0x2468_ace1_1357_9bdf;
  g_limbs[599] = 0x0123_4567_89ab_cdef;
  let big_g = I::from_limbs(g_limbs).to_big();
  let (na, nm) = (I::from_big(&(-&big_g * 5i8)), I::from_big(&(-&big_g * 8i8)));
  assert_eq!(both!(ModularOps::inv_mod(&na, &nm)), None);
  assert_eq!(both!(ModularOps::checked_pow_mod(&na, &exp_neg, &nm)), None);
}

/// Checks `Int<U16384, [u8; 2048]>` across signed modular operations in the `Full` tier.
#[inline(never)]
fn check_i16384_bytes() {
  type I16384Bytes = Int<U16384, [u8; 2048]>;
  let mut m_limbs = [0u8; 2048];
  m_limbs[0] = 0xd3;
  m_limbs[1024] = 0x79;
  m_limbs[2047] = 0x51;
  let m = -<I16384Bytes>::from_limbs(m_limbs);

  let mut a_limbs = [0u8; 2048];
  a_limbs[0] = 0xf5;
  a_limbs[700] = 0x42;
  a_limbs[2047] = 0x63;
  let a = -<I16384Bytes>::from_limbs(a_limbs);

  let mut b_limbs = [0u8; 2048];
  b_limbs[0] = 0x1d;
  b_limbs[1500] = 0x6e;
  b_limbs[2047] = 0x35;
  let b = <I16384Bytes>::from_limbs(b_limbs);

  let mut e_limbs = [0u8; 2048];
  e_limbs[0] = 0x29;
  e_limbs[1] = 0x01;
  let e_neg = -<I16384Bytes>::from_limbs(e_limbs);

  let (m_big, a_big, b_big, e_big) = (
    bigint::from_limbs(m.as_limbs(), true),
    bigint::from_limbs(a.as_limbs(), true),
    bigint::from_limbs(b.as_limbs(), true),
    bigint::from_limbs(e_neg.as_limbs(), true),
  );

  let sum = both!(ModularOps::add_mod(&a, &b, &m));
  assert_eq!(
    bigint::from_limbs(sum.as_limbs(), true),
    big_mod(&(&a_big + &b_big), &m_big)
  );
  let diff = both!(ModularOps::sub_mod(&a, &b, &m));
  assert_eq!(
    bigint::from_limbs(diff.as_limbs(), true),
    big_mod(&(&a_big - &b_big), &m_big)
  );
  let neg = both!(ModularOps::neg_mod(&a, &m));
  assert_eq!(
    bigint::from_limbs(neg.as_limbs(), true),
    big_mod(&-&a_big, &m_big)
  );
  let prod = both!(ModularOps::mul_mod(&a, &b, &m));
  assert_eq!(
    bigint::from_limbs(prod.as_limbs(), true),
    big_mod(&(&a_big * &b_big), &m_big)
  );
  let inv = both!(ModularOps::inv_mod(&a, &m));
  assert_eq!(
    inv.map(|v| bigint::from_limbs(v.as_limbs(), true)),
    big_inv(&a_big, &m_big)
  );
  let pow = both!(ModularOps::pow_mod(&a, &e_neg, &m));
  assert_eq!(
    Some(bigint::from_limbs(pow.as_limbs(), true)),
    big_pow(&a_big, &e_big, &m_big)
  );
}

/// Checks the fourteen signed modular methods across 7 to 4096 bits in the default storage, and at
/// 16384 byte limbs and 65536 bits in the `Full` tier.
#[test]
#[cfg_attr(
  all(miri, target_pointer_width = "32"),
  ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
)]
fn signed_widths_match_big_integers() {
  let (narrow, wide) = match tier() {
    Tier::Full => (5, 2),
    Tier::Debug => (2, 1),
    Tier::Miri => (1, 1),
  };
  check_i7(narrow);
  check_i8(narrow);
  check_i9(narrow);
  check_i63(narrow);
  check_i64(narrow);
  check_i65(narrow);
  check_i127(narrow);
  check_i128(narrow);
  check_i129(narrow);
  check_i192(narrow);
  check_i256(narrow);
  if !tier().is_miri() {
    check_i4096(wide);
  }
  if tier().is_full() {
    check_i16384_bytes();
    check_i65536();
  }
}

/// Named edge cases with `MIN` as modulus (`|MIN| == 2^(BITS - 1) == MAX + 1`), as an operand, and
/// as an exponent across native and limb-array storages.
#[test]
fn min_as_modulus_operand_and_exponent() {
  macro_rules! check_min_from_two_bits {
    ($($ty:ty),+ $(,)?) => {$(
      let zero = <$ty>::ZERO;
      let one = <$ty>::ONE;
      let minus_one = -one;
      let min = <$ty>::MIN;
      let max = <$ty>::MAX;

      // `MIN` as modulus (`|MIN| = MAX + 1`).
      assert_eq!(both!(ModularOps::reduce_mod(&minus_one, &min)), max);
      assert_eq!(both!(ModularOps::neg_mod(&one, &min)), max);
      assert_eq!(both!(ModularOps::add_mod(&max, &one, &min)), zero);
      assert_eq!(both!(ModularOps::sub_mod(&zero, &one, &min)), max);
      assert_eq!(both!(ModularOps::mul_mod(&minus_one, &minus_one, &min)), one);
      assert_eq!(both!(ModularOps::inv_mod(&minus_one, &min)), Some(max));
      assert_eq!(both!(ModularOps::inv_mod(&max, &min)), Some(max));
      assert_eq!(both!(ModularOps::inv_mod(&one, &min)), Some(one));
      assert_eq!(both!(ModularOps::inv_mod(&zero, &min)), None);
      assert_eq!(both!(ModularOps::pow_mod(&minus_one, &minus_one, &min)), max);

      // `MIN` as operand.
      assert_eq!(both!(ModularOps::reduce_mod(&min, &minus_one)), zero);
      assert_eq!(both!(ModularOps::reduce_mod(&min, &one)), zero);
      assert_eq!(both!(ModularOps::reduce_mod(&min, &min)), zero);
      assert_eq!(both!(ModularOps::neg_mod(&min, &min)), zero);
      assert_eq!(both!(ModularOps::add_mod(&min, &one, &min)), one);
      assert_eq!(both!(ModularOps::sub_mod(&min, &one, &min)), max);
      assert_eq!(both!(ModularOps::mul_mod(&min, &minus_one, &min)), zero);

      // `MIN` as exponent (`MIN` is even from 2 bits up).
      assert_eq!(both!(ModularOps::pow_mod(&one, &min, &min)), one);
      assert_eq!(both!(ModularOps::pow_mod(&minus_one, &min, &min)), one);
      assert_eq!(both!(ModularOps::checked_pow_mod(&zero, &min, &min)), None);
    )+};
  }

  macro_rules! check_min_from_three_bits {
    ($($ty:ty),+ $(,)?) => {$(
      let one = <$ty>::ONE;
      let two = one + one;
      let minus_one = -one;
      let min = <$ty>::MIN;
      let max = <$ty>::MAX;
      let max_minus_1 = max - one;

      // `MIN == -(MAX + 1) == -1 (mod MAX)`, so `inv_mod(MIN, MAX) == MAX - 1`.
      assert_eq!(both!(ModularOps::reduce_mod(&min, &max)), max_minus_1);
      assert_eq!(both!(ModularOps::inv_mod(&min, &max)), Some(max_minus_1));
      assert_eq!(both!(ModularOps::pow_mod(&minus_one, &min, &max)), one);
      assert_eq!(both!(ModularOps::checked_pow_mod(&two, &min, &min)), None);
    )+};
  }

  check_min_from_two_bits!(
    Int<U2, i8>,
    Int<U2, [u64; 1]>,
    Int<U3, i8>,
    Int<U3, [u64; 1]>,
    i7,
    Int<U8, i8>,
    Int<U63>,
    Int<U64, i64>,
    Int<U65>,
    Int<U127>,
    Int<U128, i128>,
    Int<U129>,
    Int<U200>,
    i256,
    Int<U256, [u128; 2]>,
    Int<U256, [u8; 32]>,
  );

  check_min_from_three_bits!(
    Int<U3, i8>,
    Int<U3, [u64; 1]>,
    i7,
    Int<U8, i8>,
    Int<U63>,
    Int<U64, i64>,
    Int<U65>,
    Int<U127>,
    Int<U128, i128>,
    Int<U129>,
    Int<U200>,
    i256,
    Int<U256, [u128; 2]>,
    Int<U256, [u8; 32]>,
  );

  if !tier().is_miri() {
    check_min_from_two_bits!(i4096);
    check_min_from_three_bits!(i4096);
  }
}

/// Every plain method panics on a zero modulus with `"attempt to calculate the remainder with a
/// divisor of zero"`, and `pow_mod` panics on a negative exponent whose base has no inverse modulo
/// `|modulus|` with `"attempt to raise a value with no modular inverse to a negative power"`,
/// reporting the caller's line both inherently and through `ModularOps`.
#[test]
fn zero_modulus_and_negative_power_without_inverse_panic() {
  let zero_msg = "attempt to calculate the remainder with a divisor of zero".to_string();
  let inv_msg = "attempt to raise a value with no modular inverse to a negative power".to_string();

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

      panics_here!(a.reduce_mod(&z), zero_msg);
      panics_here!(ModularOps::reduce_mod(&a, &z), zero_msg);
      panics_here!(a.add_mod(&b, &z), zero_msg);
      panics_here!(ModularOps::add_mod(&a, &b, &z), zero_msg);
      panics_here!(a.sub_mod(&b, &z), zero_msg);
      panics_here!(ModularOps::sub_mod(&a, &b, &z), zero_msg);
      panics_here!(a.neg_mod(&z), zero_msg);
      panics_here!(ModularOps::neg_mod(&a, &z), zero_msg);
      panics_here!(a.mul_mod(&b, &z), zero_msg);
      panics_here!(ModularOps::mul_mod(&a, &b, &z), zero_msg);
      panics_here!(a.pow_mod(&b, &z), zero_msg);
      panics_here!(ModularOps::pow_mod(&a, &b, &z), zero_msg);
      panics_here!(a.inv_mod(&z), zero_msg);
      panics_here!(ModularOps::inv_mod(&a, &z), zero_msg);
    }};
  }

  type I64N = Int<U64, i64>;
  type I200A = Int<U200>;
  type I0B = Int<U0, i8>;
  type I0B0 = Int<U0, [u8; 0]>;
  type I0W0 = Int<U0, [u64; 0]>;
  type I0W1 = Int<U0, [u64; 1]>;

  check_zero_modulus!(i7::new(-30), i7::new(45), i7::ZERO);
  check_zero_modulus!(I64N::MIN, -I64N::ONE, I64N::ZERO);
  check_zero_modulus!(I200A::MIN, I200A::ONE, I200A::ZERO);
  check_zero_modulus!(i256::from(-30i64), i256::MIN, i256::ZERO);
  check_zero_modulus!(I0B::ZERO, I0B::ZERO, I0B::ZERO);
  check_zero_modulus!(I0B0::ZERO, I0B0::ZERO, I0B0::ZERO);
  check_zero_modulus!(I0W0::ZERO, I0W0::ZERO, I0W0::ZERO);
  check_zero_modulus!(I0W1::ZERO, I0W1::ZERO, I0W1::ZERO);

  // Negative exponent without an inverse on native and multi-limb inline storages.
  let (two7, m1_7, four7) = (i7::new(2), i7::new(-1), i7::new(4));
  assert_eq!(
    both!(ModularOps::checked_pow_mod(&two7, &m1_7, &four7)),
    None
  );
  panics_here!(two7.pow_mod(&m1_7, &four7), inv_msg);
  panics_here!(ModularOps::pow_mod(&two7, &m1_7, &four7), inv_msg);

  let five7 = i7::new(-5);
  assert_eq!(
    both!(ModularOps::checked_pow_mod(&i7::ZERO, &m1_7, &five7)),
    None
  );
  panics_here!(i7::ZERO.pow_mod(&m1_7, &five7), inv_msg);
  panics_here!(ModularOps::pow_mod(&i7::ZERO, &m1_7, &five7), inv_msg);

  let (six7, nine7) = (i7::new(6), i7::new(-9));
  assert_eq!(
    both!(ModularOps::checked_pow_mod(&six7, &i7::MIN, &nine7)),
    None
  );
  panics_here!(six7.pow_mod(&i7::MIN, &nine7), inv_msg);
  panics_here!(ModularOps::pow_mod(&six7, &i7::MIN, &nine7), inv_msg);

  // Multi-limb modulus above 128 bits, where `gcd(base, |modulus|) == 3`.
  let base256 = i256::from_limbs([3, 0, 6, 0]);
  let mod256 = -i256::from_limbs([3, 0, 12, 0]);
  let exp_m1 = -i256::ONE;
  let exp_m5 = i256::from(-5i64);
  assert_eq!(
    both!(ModularOps::checked_pow_mod(&base256, &exp_m1, &mod256)),
    None
  );
  assert_eq!(
    both!(ModularOps::checked_pow_mod(&base256, &exp_m5, &mod256)),
    None
  );
  panics_here!(base256.pow_mod(&exp_m1, &mod256), inv_msg);
  panics_here!(ModularOps::pow_mod(&base256, &exp_m1, &mod256), inv_msg);
  panics_here!(base256.pow_mod(&exp_m5, &mod256), inv_msg);
  panics_here!(ModularOps::pow_mod(&base256, &exp_m5, &mod256), inv_msg);

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    type Boxed256Int = Int<U256, Box<[u64; 4]>>;
    let a = <Boxed256Int as ArrayInteger>::checked_from_limbs([3, 0, 6, 0]).expect("in range");
    let b = Boxed256Int::from(-5i64);
    let m = -<Boxed256Int as ArrayInteger>::checked_from_limbs([3, 0, 12, 0]).expect("in range");
    let z = <Boxed256Int as FixedInteger>::zero();

    assert_eq!(ModularOps::checked_reduce_mod(&a, &z), None);
    assert_eq!(ModularOps::checked_add_mod(&a, &b, &z), None);
    assert_eq!(ModularOps::checked_sub_mod(&a, &b, &z), None);
    assert_eq!(ModularOps::checked_neg_mod(&a, &z), None);
    assert_eq!(ModularOps::checked_mul_mod(&a, &b, &z), None);
    assert_eq!(ModularOps::checked_pow_mod(&a, &b, &z), None);
    assert_eq!(ModularOps::checked_inv_mod(&a, &z), None);
    assert_eq!(ModularOps::checked_pow_mod(&a, &b, &m), None);

    panics_here!(ModularOps::reduce_mod(&a, &z), zero_msg);
    panics_here!(ModularOps::add_mod(&a, &b, &z), zero_msg);
    panics_here!(ModularOps::sub_mod(&a, &b, &z), zero_msg);
    panics_here!(ModularOps::neg_mod(&a, &z), zero_msg);
    panics_here!(ModularOps::mul_mod(&a, &b, &z), zero_msg);
    panics_here!(ModularOps::pow_mod(&a, &b, &z), zero_msg);
    panics_here!(ModularOps::inv_mod(&a, &z), zero_msg);
    panics_here!(ModularOps::pow_mod(&a, &b, &m), inv_msg);
  }
}

/// All fourteen inherent `const fn` methods on `Int` evaluate in `const` items across native and
/// limb-array storages, including negative moduli and negative exponents.
#[test]
fn signed_modular_in_constant_contexts() {
  const M7: i7 = i7::new(-10);

  const REDUCE: i7 = i7::new(-3).reduce_mod(&M7);
  const CHECKED_REDUCE: Option<i7> = i7::MIN.checked_reduce_mod(&i7::MIN);
  const CHECKED_REDUCE_NONE: Option<i7> = i7::ONE.checked_reduce_mod(&i7::ZERO);

  const ADD: i7 = i7::new(-3).add_mod(&i7::new(-9), &M7);
  const CHECKED_ADD: Option<i7> = i7::new(-3).checked_add_mod(&i7::new(-9), &M7);
  const CHECKED_ADD_NONE: Option<i7> = i7::ONE.checked_add_mod(&i7::ONE, &i7::ZERO);

  const SUB: i7 = i7::new(2).sub_mod(&i7::new(9), &M7);
  const CHECKED_SUB: Option<i7> = i7::new(2).checked_sub_mod(&i7::new(9), &M7);
  const CHECKED_SUB_NONE: Option<i7> = i7::ONE.checked_sub_mod(&i7::ONE, &i7::ZERO);

  const NEG: i7 = i7::ONE.neg_mod(&i7::MIN);
  const CHECKED_NEG: Option<i7> = i7::ONE.checked_neg_mod(&i7::MIN);
  const CHECKED_NEG_NONE: Option<i7> = i7::ONE.checked_neg_mod(&i7::ZERO);

  const MUL: i7 = i7::new(-7).mul_mod(&i7::new(3), &M7);
  const CHECKED_MUL: Option<i7> = i7::new(-7).checked_mul_mod(&i7::new(3), &M7);
  const CHECKED_MUL_NONE: Option<i7> = i7::ONE.checked_mul_mod(&i7::ONE, &i7::ZERO);

  const POW_NEG1: i7 = i7::new(3).pow_mod(&i7::new(-1), &M7);
  const POW_NEG3: i7 = i7::new(-7).pow_mod(&i7::new(-3), &M7);
  const CHECKED_POW: Option<i7> = i7::new(-7).checked_pow_mod(&i7::new(-3), &M7);
  const CHECKED_POW_NO_INV: Option<i7> = i7::new(2).checked_pow_mod(&i7::new(-1), &i7::new(4));
  const CHECKED_POW_ZERO: Option<i7> = i7::new(3).checked_pow_mod(&i7::ONE, &i7::ZERO);

  const INV_MIN: Option<i7> = i7::new(-1).inv_mod(&i7::MIN);
  const INV_EVEN: Option<i7> = i7::new(-2).inv_mod(&M7);
  const CHECKED_INV_MIN: Option<i7> = i7::new(-1).checked_inv_mod(&i7::MIN);
  const CHECKED_INV_EVEN: Option<i7> = i7::new(-2).checked_inv_mod(&M7);
  const CHECKED_INV_ZERO: Option<i7> = i7::new(3).checked_inv_mod(&i7::ZERO);

  // All fourteen inherent `const fn`s on `i256` with a negative modulus above 128 bits and a
  // negative invertible exponent.
  const P256_POS: i256 = i256::from_limbs([
    0xffff_ffff_ffff_ffc5,
    u64::MAX,
    u64::MAX,
    0x3fff_ffff_ffff_ffff,
  ]);
  const P256_NEG: i256 = P256_POS.wrapping_neg();
  const THREE256: i256 = i256::from_limbs([3, 0, 0, 0]);
  const MINUS_THREE256: i256 = THREE256.wrapping_neg();
  const MINUS_FIVE256: i256 = i256::from_limbs([5, 0, 0, 0]).wrapping_neg();

  const W_RED: i256 = MINUS_THREE256.reduce_mod(&P256_NEG);
  const W_CRED: Option<i256> = MINUS_THREE256.checked_reduce_mod(&P256_NEG);
  const W_ADD: i256 = MINUS_THREE256.add_mod(&THREE256, &P256_NEG);
  const W_CADD: Option<i256> = MINUS_THREE256.checked_add_mod(&THREE256, &P256_NEG);
  const W_SUB: i256 = i256::ONE.sub_mod(&THREE256, &P256_NEG);
  const W_CSUB: Option<i256> = i256::ONE.checked_sub_mod(&THREE256, &P256_NEG);
  const W_NEG: i256 = THREE256.neg_mod(&P256_NEG);
  const W_CNEG: Option<i256> = THREE256.checked_neg_mod(&P256_NEG);
  const W_MUL: i256 = MINUS_THREE256.mul_mod(&MINUS_THREE256, &P256_NEG);
  const W_CMUL: Option<i256> = MINUS_THREE256.checked_mul_mod(&MINUS_THREE256, &P256_NEG);
  const W_POW: i256 = THREE256.pow_mod(&MINUS_FIVE256, &P256_NEG);
  const W_CPOW: Option<i256> = THREE256.checked_pow_mod(&MINUS_FIVE256, &P256_NEG);
  const W_INV: Option<i256> = THREE256.inv_mod(&P256_NEG);
  const W_CINV: Option<i256> = THREE256.checked_inv_mod(&P256_NEG);

  assert_eq!(REDUCE, i7::new(7));
  assert_eq!(CHECKED_REDUCE, Some(i7::ZERO));
  assert_eq!(CHECKED_REDUCE_NONE, None);
  assert_eq!(ADD, i7::new(8));
  assert_eq!(CHECKED_ADD, Some(i7::new(8)));
  assert_eq!(CHECKED_ADD_NONE, None);
  assert_eq!(SUB, i7::new(3));
  assert_eq!(CHECKED_SUB, Some(i7::new(3)));
  assert_eq!(CHECKED_SUB_NONE, None);
  assert_eq!(NEG, i7::MAX);
  assert_eq!(CHECKED_NEG, Some(i7::MAX));
  assert_eq!(CHECKED_NEG_NONE, None);
  assert_eq!(MUL, i7::new(9));
  assert_eq!(CHECKED_MUL, Some(i7::new(9)));
  assert_eq!(CHECKED_MUL_NONE, None);
  assert_eq!(POW_NEG1, i7::new(7));
  assert_eq!(POW_NEG3, i7::new(3));
  assert_eq!(CHECKED_POW, Some(i7::new(3)));
  assert_eq!(CHECKED_POW_NO_INV, None);
  assert_eq!(CHECKED_POW_ZERO, None);
  assert_eq!(INV_MIN, Some(i7::MAX));
  assert_eq!(INV_EVEN, None);
  assert_eq!(CHECKED_INV_MIN, Some(i7::MAX));
  assert_eq!(CHECKED_INV_EVEN, None);
  assert_eq!(CHECKED_INV_ZERO, None);

  assert_eq!(W_RED, P256_POS - THREE256);
  assert_eq!(W_CRED, Some(W_RED));
  assert_eq!(W_ADD, i256::ZERO);
  assert_eq!(W_CADD, Some(i256::ZERO));
  assert_eq!(W_SUB, P256_POS - i256::from(2i64));
  assert_eq!(W_CSUB, Some(W_SUB));
  assert_eq!(W_NEG, P256_POS - THREE256);
  assert_eq!(W_CNEG, Some(W_NEG));
  assert_eq!(W_MUL, i256::from(9i64));
  assert_eq!(W_CMUL, Some(W_MUL));
  assert_eq!(W_CPOW, Some(W_POW));
  assert_eq!(W_POW.mul_mod(&i256::from(243i64), &P256_NEG), i256::ONE);
  assert_eq!(
    W_INV.expect("invertible").mul_mod(&THREE256, &P256_NEG),
    i256::ONE
  );
  assert_eq!(W_CINV, W_INV);
}

/// Checks all fourteen `ModularOps` trait methods on `Int<U256, Box<[u64; 4]>>` against
/// `Int<U256, [u64; 4]>` across positive and negative odd, even, power-of-two, unit, `MIN` and
/// zero moduli and exponents.
#[cfg(any(feature = "std", feature = "alloc"))]
#[test]
fn boxed_signed_modular_matches_array() {
  type Boxed256Int = Int<U256, Box<[u64; 4]>>;
  type Inline256Int = Int<U256, [u64; 4]>;

  let to_boxed =
    |limbs: [u64; 4]| <Boxed256Int as ArrayInteger>::checked_from_limbs(limbs).expect("in range");

  let limb_sets: &[[u64; 4]] = &[
    [0, 0, 0, 0],
    [1, 0, 0, 0],
    [u64::MAX, u64::MAX, u64::MAX, u64::MAX],
    [7, 0, 0, 0],
    [u64::MAX - 6, u64::MAX, u64::MAX, u64::MAX],
    [0, 0, 1u64 << 12u32, 0],
    [0, 0, (1u64 << 12u32).wrapping_neg(), u64::MAX],
    [3, 0, 12, 0],
    [3u64.wrapping_neg(), u64::MAX, !12u64, u64::MAX],
    [0, 0, 0, 1u64 << 63u32],
    [u64::MAX, u64::MAX, u64::MAX, 0x7fff_ffff_ffff_ffff],
  ];

  let inline_vals: Vec<Inline256Int> = limb_sets
    .iter()
    .copied()
    .map(Inline256Int::from_limbs)
    .collect();
  let boxed_vals: Vec<Boxed256Int> = limb_sets.iter().copied().map(to_boxed).collect();

  for (im, bm) in inline_vals.iter().zip(&boxed_vals) {
    let is_zero = *im == Inline256Int::ZERO;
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
        let inline_cpow = ia.checked_pow_mod(ib, im);
        assert_eq!(
          ModularOps::checked_pow_mod(ba, bb, bm).map(|v| v.to_limbs()),
          inline_cpow.map(|v| v.to_limbs())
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
          if let Some(expected_pow) = inline_cpow {
            assert_eq!(
              ModularOps::pow_mod(ba, bb, bm).to_limbs(),
              expected_pow.to_limbs()
            );
          }
        }
      }
    }
  }
}
