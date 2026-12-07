//! The inverse modulo `2^Bits` and the Montgomery product and square of `Uint`: `inv_ring`,
//! `mul_redc`, `checked_mul_redc`, `square_redc` and `checked_square_redc` of `UnsignedMath`,
//! through the inherent `const fn`s and the trait.
//!
//! Up to 5 bits, every operand and modulus triple is checked against a `u128` trial-search oracle;
//! at wider widths up to 65536 bits, structured edge moduli and `big_samples` are checked against
//! `num-bigint`, each wide storage in its own `#[inline(never)]` frame, alongside one value across
//! every limb width and `Box`, the panics of a wrong `inv`, `inv_ring` sweeps, and `const` items.

use typenum::{U3, U4, U5, U6, U10, U192, U248, U264, U65536};

use super::*;
#[cfg(any(feature = "std", feature = "alloc"))]
use crate::ArrayInteger;

/// Negated inverse of odd `modulus` modulo `2^bits` (`1 <= bits <= 5`), found by trial search: the
/// `x < 2^bits` for which `modulus * x + 1` is a multiple of `2^bits`.
fn trial_inv_u128(modulus: u128, bits: u32) -> u64 {
  let r = 1u128 << bits;
  let x = (0..r)
    .find(|&x| (modulus * x + 1).is_multiple_of(r))
    .expect("odd modulus has a negated inverse modulo 2^bits");
  x as u64
}

/// Inverse of `2^bits` modulo odd `modulus` (`1 <= bits <= 5`), found by trial search, or zero when
/// `modulus == 1`.
fn trial_r_inv_u128(modulus: u128, bits: u32) -> u128 {
  if modulus == 1 {
    return 0;
  }
  let r = 1u128 << bits;
  (1..modulus)
    .find(|&y| (r * y) % modulus == 1)
    .expect("2^bits is coprime to an odd modulus")
}

/// Negated inverse of odd `modulus` modulo `2^64`, via `BigInt::modinv`.
fn oracle_inv_u64(modulus: &BigInt) -> u64 {
  let two_64 = BigInt::from(1u128 << 64);
  let inv = modulus.modinv(&two_64).expect("odd modulus");
  let neg = (&two_64 - inv) % &two_64;
  u64::try_from(neg).expect("below 2^64")
}

/// Negated inverse of odd `modulus` modulo `2^min(64, bits)`, matching
/// `modulus.inv_ring().unwrap().wrapping_neg().wrapping_cast::<u64>()`.
fn oracle_inv_composed(modulus: &BigInt, bits: u32) -> u64 {
  let width = bits.min(64);
  let ring = BigInt::from(1u128 << width);
  let inv = modulus.modinv(&ring).expect("odd modulus");
  let neg = (&ring - inv) % &ring;
  u64::try_from(neg).expect("below 2^64")
}

/// Checks every `(self, rhs, modulus)` of `$ty` at `$bits` bits (`1 <= $bits <= 5`), through the
/// inherent `const fn`s and `UnsignedMath`, against the `u128` trial-search oracle.
macro_rules! sweep_small_montgomery {
  ($ty:ty, $bits:expr, $from:expr, $mag:expr) => {{
    let bits: u32 = $bits;
    let r = 1u128 << bits;
    let from: fn(u128) -> $ty = $from;
    let mag: fn(&$ty) -> u128 = $mag;
    let values: Vec<$ty> = (0..r).map(from).collect();
    for m in 0..r {
      let xm = &values[m as usize];
      if m & 1 == 0 {
        assert_eq!(
          both!(UnsignedMath::inv_ring(xm)),
          None,
          "even inv_ring({m}) in {bits} bits"
        );
        for &a in &[0, 1, r - 1] {
          let xa = &values[a as usize];
          for &b in &[0, 1, r - 1] {
            let xb = &values[b as usize];
            for inv in [0u64, 1, u64::MAX] {
              assert_eq!(
                both!(UnsignedMath::checked_mul_redc(xa, xb, xm, inv)),
                None,
                "even modulus {m} at ({a}, {b}) in {bits} bits"
              );
            }
          }
          for inv in [0u64, 1, u64::MAX] {
            assert_eq!(
              both!(UnsignedMath::checked_square_redc(xa, xm, inv)),
              None,
              "even square modulus {m} at {a} in {bits} bits"
            );
          }
        }
        continue;
      }

      let inv_ring = both!(UnsignedMath::inv_ring(xm)).expect("odd value has an inverse");
      assert_eq!(
        (m * mag(&inv_ring)) % r,
        1,
        "inv_ring({m}) product in {bits} bits"
      );
      let inv = trial_inv_u128(m, bits);
      let inv_high = inv | (!0u64 << bits);
      let wrong_inv = inv ^ 1;
      let r_inv = trial_r_inv_u128(m, bits);

      for (a, xa) in values.iter().enumerate() {
        let a = a as u128;
        assert_eq!(
          both!(UnsignedMath::checked_square_redc(xa, xm, wrong_inv)),
          None,
          "wrong inv for square ({a}, {m}) in {bits} bits"
        );
        for (b, xb) in values.iter().enumerate() {
          let b = b as u128;
          let prod = both!(UnsignedMath::mul_redc(xa, xb, xm, inv));
          assert_eq!(
            both!(UnsignedMath::checked_mul_redc(xa, xb, xm, inv)),
            Some(prod),
            "checked_mul_redc({a}, {b}, {m}) in {bits} bits"
          );
          assert_eq!(
            both!(UnsignedMath::mul_redc(xa, xb, xm, inv_high)),
            prod,
            "high bits of inv above {bits} bits are ignored"
          );
          assert_eq!(
            both!(UnsignedMath::checked_mul_redc(xa, xb, xm, wrong_inv)),
            None,
            "wrong inv for ({a}, {b}, {m}) in {bits} bits"
          );
          let pv = mag(&prod);
          let congruent = (a * b * r_inv) % m;
          assert_eq!(
            pv % m,
            congruent,
            "congruence for ({a}, {b}) mod {m} in {bits} bits"
          );
          if a < m {
            assert_eq!(
              pv, congruent,
              "canonical residue for ({a}, {b}) mod {m} in {bits} bits"
            );
          } else {
            assert!(
              pv < a,
              "unreduced bound for ({a}, {b}) mod {m}: got {pv} in {bits} bits"
            );
          }
          if a == b {
            let sq = both!(UnsignedMath::square_redc(xa, xm, inv));
            assert_eq!(
              both!(UnsignedMath::checked_square_redc(xa, xm, inv)),
              Some(sq),
              "checked_square_redc({a}, {m}) in {bits} bits"
            );
            assert_eq!(
              both!(UnsignedMath::square_redc(xa, xm, inv_high)),
              sq,
              "high bits of inv in square_redc at {bits} bits"
            );
            assert_eq!(sq, prod, "square_redc({a}, {m}) == mul_redc in {bits} bits");
          }
        }
      }
    }
  }};
}

/// Checks every triple at width `B` (`1 <= bits <= 5`) in `u8`, `[u8; 1]` and `[u64; 1]`.
fn check_small_width<B>(bits: u32)
where
  B: FitsBits<u8> + FitsBits<[u8; 1]> + FitsBits<[u64; 1]>,
{
  sweep_small_montgomery!(
    Uint<B, u8>,
    bits,
    |v| <Uint<B, u8>>::new(v as u8),
    |x| u128::from(x.value())
  );
  sweep_small_montgomery!(
    Uint<B, [u8; 1]>,
    bits,
    |v| <Uint<B, [u8; 1]>>::checked_from_limbs(limbs_of(v as i128)).expect("in range"),
    |x| value_of_limbs(x.as_limbs(), false) as u128
  );
  sweep_small_montgomery!(
    Uint<B, [u64; 1]>,
    bits,
    |v| <Uint<B, [u64; 1]>>::checked_from_limbs(limbs_of(v as i128)).expect("in range"),
    |x| value_of_limbs(x.as_limbs(), false) as u128
  );
}

/// Every `(self, rhs, modulus)` at 0 to 3 bits under Miri and 0 to 5 bits in Debug and Full, in
/// native and array storages, through `both!` against the `u128` trial-search oracle.
#[test]
fn every_operand_up_to_five_bits() {
  macro_rules! check_zero {
    ($ty:ty, $zero:expr) => {{
      let z: $ty = $zero;
      assert_eq!(both!(UnsignedMath::inv_ring(&z)), Some(z));
      for inv in [0u64, 1, 19, u64::MAX] {
        assert_eq!(both!(UnsignedMath::mul_redc(&z, &z, &z, inv)), z);
        assert_eq!(
          both!(UnsignedMath::checked_mul_redc(&z, &z, &z, inv)),
          Some(z)
        );
        assert_eq!(both!(UnsignedMath::square_redc(&z, &z, inv)), z);
        assert_eq!(
          both!(UnsignedMath::checked_square_redc(&z, &z, inv)),
          Some(z)
        );
      }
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
    check_small_width::<U5>(5);
  }
}

/// Verifies `inv_ring`, `mul_redc`, `checked_mul_redc`, `square_redc` and `checked_square_redc`
/// (inherent and through `UnsignedMath`) on `$ty` of `$bits` bits (`$bits >= 7`) against
/// `num-bigint`, including operands below, at and above the modulus and Montgomery round-trip
/// identities.
macro_rules! check_wide_type {
  ($ty:ty, $bits:literal, $count:expr) => {{
    let bits: u32 = $bits;
    let r_big = BigInt::from(1u8) << bits;
    let max_big = &r_big - 1u8;
    let top_and_one = (BigInt::from(1u8) << (bits - 1)) + 1u8;
    let base_samples = big_samples(bits, false, $count);

    let mut moduli_big = vec![
      BigInt::from(1u8),
      BigInt::from(3u8),
      top_and_one,
      max_big.clone(),
    ];
    for sample in &base_samples {
      let odd = if (sample % 2u8) == BigInt::ZERO {
        sample + 1u8
      } else {
        sample.clone()
      };
      moduli_big.push(odd);
    }
    moduli_big.retain(|m| *m <= max_big);
    moduli_big.sort_unstable();
    moduli_big.dedup();
    let moduli: Vec<$ty> = moduli_big.iter().map(<$ty>::from_big).collect();

    for (m_big, xm) in moduli_big.iter().zip(&moduli) {
      let inv_elem = both!(UnsignedMath::inv_ring(xm)).expect("odd modulus");
      assert_eq!(
        (inv_elem.to_big() * m_big) % &r_big,
        BigInt::from(1u8),
        "inv_ring({m_big}) at {bits} bits"
      );
      let inv = inv_elem.wrapping_neg().wrapping_cast::<u64>();
      assert_eq!(
        inv,
        oracle_inv_composed(m_big, bits),
        "composed inv for {m_big} at {bits} bits"
      );
      let inv_64 = oracle_inv_u64(m_big);
      assert_eq!(
        both!(UnsignedMath::checked_square_redc(xm, xm, inv_64)),
        Some(both!(UnsignedMath::square_redc(xm, xm, inv))),
        "64-bit inv accepted for {m_big} at {bits} bits"
      );
      assert_eq!(
        both!(UnsignedMath::checked_mul_redc(xm, xm, xm, inv ^ 1)),
        None,
        "wrong inv rejected for {m_big} at {bits} bits"
      );
      assert_eq!(
        both!(UnsignedMath::checked_square_redc(xm, xm, inv ^ 1)),
        None,
        "wrong inv rejected in square for {m_big} at {bits} bits"
      );

      let r_inv = r_big.modinv(m_big).expect("2^bits coprime to odd modulus");
      let mut ops_big = base_samples.clone();
      ops_big.push(m_big - 1u8);
      ops_big.push(m_big.clone());
      ops_big.sort_unstable();
      ops_big.dedup();
      let ops: Vec<$ty> = ops_big.iter().map(<$ty>::from_big).collect();

      for (a_big, xa) in ops_big.iter().zip(&ops) {
        let sq = both!(UnsignedMath::square_redc(xa, xm, inv));
        assert_eq!(
          both!(UnsignedMath::checked_square_redc(xa, xm, inv)),
          Some(sq),
          "checked_square_redc at {bits} bits"
        );
        if a_big < m_big && *m_big > BigInt::from(1u8) {
          let a_mont = <$ty>::from_big(&((a_big * &r_big) % m_big));
          let sq_mont = a_mont.square_redc(xm, inv);
          assert_eq!(
            sq_mont.to_big(),
            (a_big * a_big * &r_big) % m_big,
            "Montgomery form square relation at {bits} bits"
          );
        }
        for (b_big, xb) in ops_big.iter().zip(&ops) {
          let prod = both!(UnsignedMath::mul_redc(xa, xb, xm, inv));
          assert_eq!(
            both!(UnsignedMath::checked_mul_redc(xa, xb, xm, inv)),
            Some(prod),
            "checked_mul_redc at {bits} bits"
          );
          let p_big = prod.to_big();
          let congruent = (a_big * b_big * &r_inv) % m_big;
          assert_eq!(
            &p_big % m_big,
            congruent,
            "congruence for ({a_big}, {b_big}) mod {m_big} at {bits} bits"
          );
          if a_big < m_big {
            assert_eq!(
              p_big, congruent,
              "canonical residue for ({a_big}, {b_big}) mod {m_big} at {bits} bits"
            );
          } else {
            assert!(
              p_big < *a_big,
              "unreduced bound for ({a_big}, {b_big}) mod {m_big} at {bits} bits"
            );
          }
          if a_big == b_big {
            assert_eq!(sq, prod, "square_redc == mul_redc at {bits} bits");
          }
          if a_big < m_big && b_big < m_big && *m_big > BigInt::from(1u8) {
            let a_mont = <$ty>::from_big(&((a_big * &r_big) % m_big));
            let b_mont = <$ty>::from_big(&((b_big * &r_big) % m_big));
            assert_eq!(
              a_mont.mul_redc(&b_mont, xm, inv).to_big(),
              (a_big * b_big * &r_big) % m_big,
              "Montgomery form product relation at {bits} bits"
            );
          }
        }
      }
    }

    let zero = <$ty as FixedInteger>::zero();
    assert_eq!(both!(UnsignedMath::inv_ring(&zero)), None);
    assert_eq!(
      both!(UnsignedMath::checked_mul_redc(&zero, &zero, &zero, 1)),
      None
    );
    assert_eq!(
      both!(UnsignedMath::checked_square_redc(&zero, &zero, 1)),
      None
    );
    let two = <$ty>::from_big(&BigInt::from(2u8));
    assert_eq!(both!(UnsignedMath::inv_ring(&two)), None);
    assert_eq!(
      both!(UnsignedMath::checked_mul_redc(&two, &two, &two, 1)),
      None
    );
    assert_eq!(
      both!(UnsignedMath::checked_square_redc(&two, &two, 1)),
      None
    );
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
wide_frame!(check_u248_bytes, Uint<U248, [u8; 31]>, 248);
wide_frame!(check_u256_bytes, Uint<U256, [u8; 32]>, 256);
wide_frame!(check_u264_bytes, Uint<U264, [u8; 33]>, 264);
wide_frame!(check_u4096, u4096, 4096);

/// Checks 65536-bit `inv_ring`, `mul_redc` and `square_redc` in a dedicated frame (exercising the
/// separated form with Toom products on a full-width modulus and on a 64-bit modulus), run only in
/// the optimized `Full` tier.
#[inline(never)]
fn check_u65536() {
  type U = Uint<U65536>;
  let r_big = BigInt::from(1u8) << 65536u32;

  // Full-width odd modulus and full-width operands: exercises the separated form with Toom
  // multiplication and squaring and Mulders' low product in `inv_ring`.
  let mut m_limbs = [0u64; 1024];
  m_limbs[0] = 0xd1b5_4a32_d192_ed03;
  m_limbs[511] = 0x9e37_79b9_7f4a_7c15;
  m_limbs[1023] = 0x9000_0000_0000_0001;
  let mut a_limbs = [0u64; 1024];
  a_limbs[0] = 0x1234_5678_9abc_def1;
  a_limbs[300] = 0xfedc_ba98_7654_3210;
  a_limbs[1023] = 0x7fff_ffff_ffff_ffff;
  let mut b_limbs = [0u64; 1024];
  b_limbs[0] = 0x2545_f491_4f6c_dd1d;
  b_limbs[700] = 0x5eed_b16e_ab17_0101;
  b_limbs[1023] = 0x5555_5555_5555_5555;

  let (m, a, b) = (
    U::from_limbs(m_limbs),
    U::from_limbs(a_limbs),
    U::from_limbs(b_limbs),
  );
  let (m_big, a_big, b_big) = (m.to_big(), a.to_big(), b.to_big());
  let inv_elem = both!(UnsignedMath::inv_ring(&m)).expect("odd 65536-bit modulus");
  assert_eq!((inv_elem.to_big() * &m_big) % &r_big, BigInt::from(1u8));
  let inv = inv_elem.wrapping_neg().wrapping_cast::<u64>();
  assert_eq!(inv, oracle_inv_u64(&m_big));

  let r_inv = r_big.modinv(&m_big).expect("coprime");
  let prod = both!(UnsignedMath::mul_redc(&a, &b, &m, inv));
  assert_eq!(prod.to_big(), (&a_big * &b_big * &r_inv) % &m_big);
  let sq = both!(UnsignedMath::square_redc(&a, &m, inv));
  assert_eq!(sq.to_big(), (&a_big * &a_big * &r_inv) % &m_big);

  // 64-bit odd modulus at 65536 bits, with `a` above the modulus and `small` below it.
  let m64 = U::from(0xffff_ffff_ffff_ffc5_u64);
  let m64_big = m64.to_big();
  let inv64 = oracle_inv_u64(&m64_big);
  let r_inv64 = r_big.modinv(&m64_big).expect("coprime");
  let small = U::from(0x1234_5678_9abc_def0_u64);
  let prod_small = both!(UnsignedMath::mul_redc(&small, &b, &m64, inv64));
  assert_eq!(
    prod_small.to_big(),
    (small.to_big() * &b_big * &r_inv64) % &m64_big
  );
  let prod_over = both!(UnsignedMath::mul_redc(&a, &b, &m64, inv64));
  let over_big = prod_over.to_big();
  assert_eq!(
    &over_big % &m64_big,
    (&a_big * &b_big * &r_inv64) % &m64_big
  );
  assert!(over_big < a_big);
  let sq_small = both!(UnsignedMath::square_redc(&small, &m64, inv64));
  assert_eq!(
    sq_small.to_big(),
    (small.to_big() * small.to_big() * &r_inv64) % &m64_big
  );
}

/// Checks `inv_ring`, `mul_redc`, `checked_mul_redc`, `square_redc` and `checked_square_redc`
/// across 7 to 4096 bits (including byte arrays straddling the 32-limb separated threshold) and at
/// 65536 bits in the `Full` tier, each storage in its own `#[inline(never)]` function.
#[test]
#[cfg_attr(
  all(miri, target_pointer_width = "32"),
  ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
)]
fn widths_match_big_integers() {
  let (narrow, wide) = match tier() {
    Tier::Full => (12, 3),
    Tier::Debug => (3, 1),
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
  check_u248_bytes(narrow);
  check_u256_bytes(narrow);
  check_u264_bytes(narrow);
  if !tier().is_miri() {
    check_u4096(wide);
  }
  if tier().is_full() {
    check_u65536();
  }
}

/// One modulus, `inv` and set of operands (below, equal to and above the modulus) produce identical
/// `inv_ring`, `mul_redc` and `square_redc` values across every limb width and `Box`: `R` is
/// `2^Bits` regardless of storage or partial top limbs, and 128-bit limbs lift the 64-bit `inv`.
#[test]
#[cfg_attr(
  all(miri, target_pointer_width = "32"),
  ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
)]
fn storages_agree_on_one_value() {
  // 256 bits across `[u8; 32]`, `[u16; 16]`, `[u32; 8]`, `[u64; 4]`, `[u128; 2]` and
  // `Box<[u64; 4]>`.
  let m256: BigInt = (BigInt::from(1u8) << 254u32)
    + (BigInt::from(0x9e37_79b9_7f4a_7c15_u64) << 128u32)
    + BigInt::from(0xd1b5_4a32_d192_ed03_u64);
  let inv256 = oracle_inv_u64(&m256);
  let a256_below: BigInt = (BigInt::from(1u8) << 253u32)
    + (BigInt::from(0x2545_f491_4f6c_dd1d_u64) << 96u32)
    + BigInt::from(0x1234_5678_9abc_def0_u64);
  let b256_below: BigInt = (BigInt::from(1u8) << 252u32)
    + (BigInt::from(0x5eed_b16e_ab17_0101_u64) << 64u32)
    + BigInt::from(0xfedc_ba98_7654_3211_u64);
  let max256 = bigint::max(256, false);
  let above256 = &max256 - 37u8;
  let pairs256 = [
    (a256_below.clone(), b256_below.clone()),
    (m256.clone(), b256_below.clone()),
    (max256.clone(), above256),
  ];

  let ref_m256 = Uint::<U256, [u64; 4]>::from_big(&m256);
  let expected_inv_ring256 = ref_m256.inv_ring().expect("odd").to_big();
  let expected256: Vec<(BigInt, BigInt)> = pairs256
    .iter()
    .map(|(a, b)| {
      let xa = Uint::<U256, [u64; 4]>::from_big(a);
      let xb = Uint::<U256, [u64; 4]>::from_big(b);
      (
        xa.mul_redc(&xb, &ref_m256, inv256).to_big(),
        xa.square_redc(&ref_m256, inv256).to_big(),
      )
    })
    .collect();

  macro_rules! check_storage_256 {
    ($ty:ty) => {{
      let xm = <$ty>::from_big(&m256);
      let inv_elem = both!(UnsignedMath::inv_ring(&xm)).expect("odd");
      assert_eq!(inv_elem.to_big(), expected_inv_ring256);
      assert_eq!(inv_elem.wrapping_neg().wrapping_cast::<u64>(), inv256);
      for ((a, b), (exp_prod, exp_sq)) in pairs256.iter().zip(&expected256) {
        let (xa, xb) = (<$ty>::from_big(a), <$ty>::from_big(b));
        assert_eq!(
          both!(UnsignedMath::mul_redc(&xa, &xb, &xm, inv256)).to_big(),
          *exp_prod
        );
        assert_eq!(
          both!(UnsignedMath::square_redc(&xa, &xm, inv256)).to_big(),
          *exp_sq
        );
      }
    }};
  }

  check_storage_256!(Uint<U256, [u8; 32]>);
  check_storage_256!(Uint<U256, [u16; 16]>);
  check_storage_256!(Uint<U256, [u32; 8]>);
  check_storage_256!(Uint<U256, [u64; 4]>);
  check_storage_256!(Uint<U256, [u128; 2]>);

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    type Boxed256 = Uint<U256, Box<[u64; 4]>>;
    let to_boxed = |v: &BigInt| {
      let inline = Uint::<U256, [u64; 4]>::from_big(v);
      Boxed256::checked_from_limbs(inline.to_limbs()).expect("in range")
    };
    let xm = to_boxed(&m256);
    let inv_elem = UnsignedMath::inv_ring(&xm).expect("odd");
    assert_eq!(
      bigint::from_limbs(inv_elem.as_limbs(), false),
      expected_inv_ring256
    );
    assert_eq!(inv_elem.wrapping_neg().wrapping_cast::<u64>(), inv256);
    for ((a, b), (exp_prod, exp_sq)) in pairs256.iter().zip(&expected256) {
      let (xa, xb) = (to_boxed(a), to_boxed(b));
      let prod = UnsignedMath::mul_redc(&xa, &xb, &xm, inv256);
      let sq = UnsignedMath::square_redc(&xa, &xm, inv256);
      assert_eq!(bigint::from_limbs(prod.as_limbs(), false), *exp_prod);
      assert_eq!(bigint::from_limbs(sq.as_limbs(), false), *exp_sq);
    }
  }

  // 200 bits across `[u8; 25]` (full bytes), `[u64; 4]` (56 unused top bits) and `[u128; 2]`
  // (56 unused top bits and 128-bit limb lift): `R` is `2^200` in every storage.
  let m200: BigInt = (BigInt::from(1u8) << 198u32)
    + (BigInt::from(0x9e37_79b9_7f4a_7c15_u64) << 80u32)
    + BigInt::from(0xd1b5_4a32_d192_ed03_u64);
  let inv200 = oracle_inv_u64(&m200);
  let r200: BigInt = BigInt::from(1u8) << 200u32;
  let r200_inv = r200.modinv(&m200).expect("coprime");
  let a200_below: BigInt = (BigInt::from(1u8) << 197u32) + BigInt::from(0x2545_f491_4f6c_dd1d_u64);
  let b200_below: BigInt = (BigInt::from(1u8) << 196u32) + BigInt::from(0x5eed_b16e_ab17_0101_u64);
  let max200 = bigint::max(200, false);
  let pairs200 = [
    (a200_below.clone(), b200_below.clone()),
    (m200.clone(), b200_below),
    (max200.clone(), &max200 - 19u8),
  ];

  let ref_m200 = Uint::<U200, [u8; 25]>::from_big(&m200);
  let expected_inv_ring200 = ref_m200.inv_ring().expect("odd").to_big();
  assert_eq!((&expected_inv_ring200 * &m200) % &r200, BigInt::from(1u8));
  let expected200: Vec<(BigInt, BigInt)> = pairs200
    .iter()
    .map(|(a, b)| {
      let xa = Uint::<U200, [u8; 25]>::from_big(a);
      let xb = Uint::<U200, [u8; 25]>::from_big(b);
      let prod = xa.mul_redc(&xb, &ref_m200, inv200).to_big();
      let sq = xa.square_redc(&ref_m200, inv200).to_big();
      assert_eq!(&prod % &m200, (a * b * &r200_inv) % &m200);
      (prod, sq)
    })
    .collect();

  macro_rules! check_storage_200 {
    ($ty:ty) => {{
      let xm = <$ty>::from_big(&m200);
      let inv_elem = both!(UnsignedMath::inv_ring(&xm)).expect("odd");
      assert_eq!(inv_elem.to_big(), expected_inv_ring200);
      assert_eq!(inv_elem.wrapping_neg().wrapping_cast::<u64>(), inv200);
      for ((a, b), (exp_prod, exp_sq)) in pairs200.iter().zip(&expected200) {
        let (xa, xb) = (<$ty>::from_big(a), <$ty>::from_big(b));
        assert_eq!(
          both!(UnsignedMath::mul_redc(&xa, &xb, &xm, inv200)).to_big(),
          *exp_prod
        );
        assert_eq!(
          both!(UnsignedMath::square_redc(&xa, &xm, inv200)).to_big(),
          *exp_sq
        );
      }
    }};
  }

  check_storage_200!(Uint<U200, [u8; 25]>);
  check_storage_200!(Uint<U200, [u64; 4]>);
  check_storage_200!(Uint<U200, [u128; 2]>);
}

/// `mul_redc` and `square_redc` panic in every build with `"Montgomery inverse must match the
/// modulus"` and report the caller when given an even modulus, a zero modulus or a wrong `inv`,
/// while the checked forms return `None`.
#[test]
fn wrong_inverse_panics_in_every_build_and_reports_the_caller() {
  let msg = "Montgomery inverse must match the modulus".to_string();

  let (a7, m7, even7, z7) = (u7::new(30), u7::new(101), u7::new(100), u7::ZERO);
  assert_eq!(
    both!(UnsignedMath::checked_mul_redc(&a7, &a7, &even7, 19)),
    None
  );
  assert_eq!(
    both!(UnsignedMath::checked_mul_redc(&a7, &a7, &z7, 19)),
    None
  );
  assert_eq!(
    both!(UnsignedMath::checked_mul_redc(&a7, &a7, &m7, 18)),
    None
  );
  assert_eq!(
    both!(UnsignedMath::checked_square_redc(&a7, &even7, 19)),
    None
  );
  assert_eq!(both!(UnsignedMath::checked_square_redc(&a7, &z7, 19)), None);
  assert_eq!(both!(UnsignedMath::checked_square_redc(&a7, &m7, 18)), None);
  panics_here!(a7.mul_redc(&a7, &even7, 19), msg);
  panics_here!(UnsignedMath::mul_redc(&a7, &a7, &even7, 19), msg);
  panics_here!(a7.mul_redc(&a7, &z7, 19), msg);
  panics_here!(UnsignedMath::mul_redc(&a7, &a7, &z7, 19), msg);
  panics_here!(a7.mul_redc(&a7, &m7, 18), msg);
  panics_here!(UnsignedMath::mul_redc(&a7, &a7, &m7, 18), msg);
  panics_here!(a7.square_redc(&even7, 19), msg);
  panics_here!(UnsignedMath::square_redc(&a7, &even7, 19), msg);
  panics_here!(a7.square_redc(&z7, 19), msg);
  panics_here!(UnsignedMath::square_redc(&a7, &z7, 19), msg);
  panics_here!(a7.square_redc(&m7, 18), msg);
  panics_here!(UnsignedMath::square_redc(&a7, &m7, 18), msg);

  let (aw, mw, ew, zw) = (u256::from(30u64), u256::MAX, u256::from(100u64), u256::ZERO);
  assert_eq!(
    both!(UnsignedMath::checked_mul_redc(&aw, &aw, &ew, 1)),
    None
  );
  assert_eq!(
    both!(UnsignedMath::checked_mul_redc(&aw, &aw, &zw, 1)),
    None
  );
  assert_eq!(
    both!(UnsignedMath::checked_mul_redc(&aw, &aw, &mw, 3)),
    None
  );
  assert_eq!(both!(UnsignedMath::checked_square_redc(&aw, &ew, 1)), None);
  assert_eq!(both!(UnsignedMath::checked_square_redc(&aw, &zw, 1)), None);
  assert_eq!(both!(UnsignedMath::checked_square_redc(&aw, &mw, 3)), None);
  panics_here!(aw.mul_redc(&aw, &ew, 1), msg);
  panics_here!(UnsignedMath::mul_redc(&aw, &aw, &ew, 1), msg);
  panics_here!(aw.mul_redc(&aw, &zw, 1), msg);
  panics_here!(UnsignedMath::mul_redc(&aw, &aw, &zw, 1), msg);
  panics_here!(aw.mul_redc(&aw, &mw, 3), msg);
  panics_here!(UnsignedMath::mul_redc(&aw, &aw, &mw, 3), msg);
  panics_here!(aw.square_redc(&ew, 1), msg);
  panics_here!(UnsignedMath::square_redc(&aw, &ew, 1), msg);
  panics_here!(aw.square_redc(&zw, 1), msg);
  panics_here!(UnsignedMath::square_redc(&aw, &zw, 1), msg);
  panics_here!(aw.square_redc(&mw, 3), msg);
  panics_here!(UnsignedMath::square_redc(&aw, &mw, 3), msg);
}

/// `inv_ring` across 0 to 10 bits in `u8`, `u16` and `[u8; 2]` storages (`Some` iff odd, and
/// `Some(0)` at zero bits, with `x.wrapping_mul(&inv) == ONE`), plus `ONE` and `MAX` identities
/// and `inv` composition across wider widths.
#[test]
fn ring_inverses_across_widths_and_storages() {
  assert_eq!(
    both!(UnsignedMath::inv_ring(&Uint::<U0, u8>::ZERO)),
    Some(Uint::<U0, u8>::ZERO)
  );
  assert_eq!(
    both!(UnsignedMath::inv_ring(&Uint::<U0, u16>::ZERO)),
    Some(Uint::<U0, u16>::ZERO)
  );
  assert_eq!(
    both!(UnsignedMath::inv_ring(&Uint::<U0, [u8; 2]>::ZERO)),
    Some(Uint::<U0, [u8; 2]>::ZERO)
  );

  let step = if tier().is_miri() { 17 } else { 1 };

  macro_rules! sweep_inv {
    ($ty:ty, $bits:literal, $from:expr) => {{
      let from: fn(i128) -> $ty = $from;
      let one = <$ty>::ONE;
      let max = <$ty>::MAX;
      assert_eq!(both!(UnsignedMath::inv_ring(&one)), Some(one));
      assert_eq!(both!(UnsignedMath::inv_ring(&max)), Some(max));
      for v in every_value($bits, false, step) {
        let x = from(v);
        let res = both!(UnsignedMath::inv_ring(&x));
        if v & 1 == 1 {
          let inv_elem = res.expect("odd value has an inverse");
          assert_eq!(
            x.wrapping_mul(&inv_elem),
            one,
            "x * inv == 1 for {v} in {} bits",
            $bits
          );
          let composed = inv_elem.wrapping_neg().wrapping_cast::<u64>();
          let ring = 1u128 << $bits;
          assert!(
            ((v as u128) * u128::from(composed) + 1).is_multiple_of(ring),
            "composed inv for {v} in {} bits",
            $bits
          );
        } else {
          assert_eq!(res, None, "even {v} in {} bits", $bits);
        }
      }
    }};
  }

  macro_rules! check_up_to_8 {
    ($w:ty, $bits:literal) => {{
      sweep_inv!(Uint<$w, u8>, $bits, |v| <Uint<$w, u8>>::new(v as u8));
      sweep_inv!(Uint<$w, u16>, $bits, |v| <Uint<$w, u16>>::new(v as u16));
      sweep_inv!(Uint<$w, [u8; 2]>, $bits, |v| {
        <Uint<$w, [u8; 2]>>::checked_from_limbs(limbs_of(v)).expect("in range")
      });
    }};
  }

  check_up_to_8!(U1, 1);
  check_up_to_8!(U2, 2);
  check_up_to_8!(U3, 3);
  check_up_to_8!(U4, 4);
  check_up_to_8!(U5, 5);
  check_up_to_8!(U6, 6);
  check_up_to_8!(U7, 7);
  check_up_to_8!(U8, 8);

  macro_rules! check_9_to_10 {
    ($w:ty, $bits:literal) => {{
      sweep_inv!(Uint<$w, u16>, $bits, |v| <Uint<$w, u16>>::new(v as u16));
      sweep_inv!(Uint<$w, [u8; 2]>, $bits, |v| {
        <Uint<$w, [u8; 2]>>::checked_from_limbs(limbs_of(v)).expect("in range")
      });
    }};
  }

  check_9_to_10!(U9, 9);
  check_9_to_10!(U10, 10);

  macro_rules! check_limits {
    ($($ty:ty),+ $(,)?) => {$(
      assert_eq!(both!(UnsignedMath::inv_ring(&<$ty>::ONE)), Some(<$ty>::ONE));
      assert_eq!(both!(UnsignedMath::inv_ring(&<$ty>::MAX)), Some(<$ty>::MAX));
    )+};
  }

  check_limits!(
    Uint<U63>,
    Uint<U64>,
    Uint<U65>,
    Uint<U127>,
    Uint<U128>,
    Uint<U129>,
    Uint<U192>,
    Uint<U200>,
    Uint<U248, [u8; 31]>,
    u256,
    Uint<U264, [u8; 33]>,
  );
  if !tier().is_miri() {
    check_limits!(u4096);
  }
}

/// Inherent `inv_ring`, `mul_redc`, `checked_mul_redc`, `square_redc` and `checked_square_redc`
/// evaluate in `const` items across native and array storages.
#[test]
fn montgomery_in_constant_contexts() {
  const INV: u64 = 19;
  const INV_RING_101: Option<u7> = u7::new(101).inv_ring();
  const INV_RING_EVEN: Option<u7> = u7::new(100).inv_ring();
  const A_BAR: u7 = u7::new(30).mul_redc(&u7::new(22), &u7::new(101), INV);
  const B_BAR: u7 = u7::new(40).mul_redc(&u7::new(22), &u7::new(101), INV);
  const PROD: u7 =
    A_BAR
      .mul_redc(&B_BAR, &u7::new(101), INV)
      .mul_redc(&u7::ONE, &u7::new(101), INV);
  const SQ_BAR: u7 = A_BAR.square_redc(&u7::new(101), INV);
  const SQ: u7 = SQ_BAR.mul_redc(&u7::ONE, &u7::new(101), INV);
  const CHECKED_MUL_SOME: Option<u7> =
    u7::new(30).checked_mul_redc(&u7::new(22), &u7::new(101), INV);
  const CHECKED_MUL_NONE: Option<u7> =
    u7::new(30).checked_mul_redc(&u7::new(22), &u7::new(100), INV);
  const CHECKED_SQ_SOME: Option<u7> = A_BAR.checked_square_redc(&u7::new(101), INV);
  const CHECKED_SQ_NONE: Option<u7> = A_BAR.checked_square_redc(&u7::new(100), INV);

  const WIDE_INV_RING: Option<u256> = u256::MAX.inv_ring();
  const WIDE_CARRY: u256 = u256::from_limbs([u64::MAX - 2, u64::MAX, u64::MAX, u64::MAX]).mul_redc(
    &u256::from_limbs([u64::MAX - 2, u64::MAX, u64::MAX, u64::MAX]),
    &u256::MAX,
    1,
  );
  const WIDE_SQ_CARRY: u256 =
    u256::from_limbs([u64::MAX - 2, u64::MAX, u64::MAX, u64::MAX]).square_redc(&u256::MAX, 1);
  const ZERO_BITS_MUL: Uint<U0, [u64; 0]> = Uint::<U0, [u64; 0]>::ZERO.mul_redc(
    &Uint::<U0, [u64; 0]>::ZERO,
    &Uint::<U0, [u64; 0]>::ZERO,
    0,
  );

  assert_eq!(INV_RING_101, Some(u7::new(109)));
  assert_eq!(INV_RING_EVEN, None);
  assert_eq!(A_BAR, u7::new(2));
  assert_eq!(B_BAR, u7::new(70));
  assert_eq!(PROD, u7::new(89));
  assert_eq!(SQ_BAR, u7::new(60));
  assert_eq!(SQ, u7::new(92));
  assert_eq!(CHECKED_MUL_SOME, Some(u7::new(2)));
  assert_eq!(CHECKED_MUL_NONE, None);
  assert_eq!(CHECKED_SQ_SOME, Some(u7::new(60)));
  assert_eq!(CHECKED_SQ_NONE, None);
  assert_eq!(WIDE_INV_RING, Some(u256::MAX));
  assert_eq!(WIDE_CARRY, u256::from_limbs([4, 0, 0, 0]));
  assert_eq!(WIDE_SQ_CARRY, u256::from_limbs([4, 0, 0, 0]));
  assert_eq!(ZERO_BITS_MUL, Uint::<U0, [u64; 0]>::ZERO);
}

/// Named edge cases: one bit (`inv_ring(1) == Some(1)` and `1.mul_redc(1, 1, u64::MAX) == 0`),
/// modulus `1` with an unreduced `self` (`126` at 7 bits), and modulus `MAX` at full widths where
/// the intermediate sum `(R - 3)^2 + 9 * (R - 1) = R * (R + 3)` carries out of the storage's
/// limbs and reduces to `4`.
#[test]
fn named_edges_at_zero_one_and_limits() {
  type U1Byte = Uint<U1, u8>;
  type U1Limb = Uint<U1, [u64; 1]>;
  assert_eq!(
    both!(UnsignedMath::inv_ring(&U1Byte::ONE)),
    Some(U1Byte::ONE)
  );
  assert_eq!(both!(UnsignedMath::inv_ring(&U1Byte::ZERO)), None);
  assert_eq!(
    both!(UnsignedMath::mul_redc(
      &U1Byte::ONE,
      &U1Byte::ONE,
      &U1Byte::ONE,
      u64::MAX
    )),
    U1Byte::ZERO
  );
  assert_eq!(
    both!(UnsignedMath::square_redc(&U1Byte::ONE, &U1Byte::ONE, 1)),
    U1Byte::ZERO
  );
  assert_eq!(
    both!(UnsignedMath::inv_ring(&U1Limb::ONE)),
    Some(U1Limb::ONE)
  );
  assert_eq!(
    both!(UnsignedMath::mul_redc(
      &U1Limb::ONE,
      &U1Limb::ONE,
      &U1Limb::ONE,
      u64::MAX
    )),
    U1Limb::ZERO
  );

  // Modulus 1 with an unreduced `self` at 7 bits returns 126 (`< self`), not 0.
  assert_eq!(
    both!(UnsignedMath::mul_redc(
      &u7::MAX,
      &u7::MAX,
      &u7::ONE,
      u64::MAX
    )),
    u7::new(126)
  );
  assert_eq!(
    both!(UnsignedMath::square_redc(&u7::MAX, &u7::ONE, u64::MAX)),
    u7::new(126)
  );

  // At any width `Bits >= 4`, `(MAX - 2)^2 + 9 * MAX = R * (R + 3)`, so `(t / R) == R + 3 >= R`
  // carries out of the limbs (`over == true`) and `R + 3 - (R - 1) == 4`.
  macro_rules! check_carry_out {
    ($($ty:ty),+ $(,)?) => {$(
      let two = <$ty>::ONE + <$ty>::ONE;
      let four = two + two;
      let m = <$ty>::MAX;
      let a = m - two;
      assert_eq!(both!(UnsignedMath::mul_redc(&a, &a, &m, 1)), four);
      assert_eq!(both!(UnsignedMath::square_redc(&a, &m, 1)), four);
      assert_eq!(both!(UnsignedMath::mul_redc(&m, &m, &m, 1)), <$ty>::ZERO);
    )+};
  }

  check_carry_out!(
    u7,
    Uint<U8, u8>,
    Uint<U64, u64>,
    Uint<U128, u128>,
    u256,
    Uint<U256, [u128; 2]>,
    Uint<U264, [u8; 33]>,
  );
  if !tier().is_miri() {
    check_carry_out!(u4096);
  }
}
