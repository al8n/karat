// The modules generated here shadow the primitive type names in this module, so primitive types
// are named only inside them.

macro_rules! core_tests {
  ($($sign:ident $int:ident),+ $(,)?) => {$(
    mod $int {
      use num_bigint::BigInt;
      use std::{string::ToString, vec, vec::Vec};

      use crate::{bigint, int::$int as native};

      /// Whether `10^exp` is representable.
      fn representable(exp: u32) -> bool {
        10u128.checked_pow(exp).is_some_and(|power| power <= <$int>::MAX as u128)
      }

      /// The largest `d` such that `10^d` is representable.
      fn max_exp() -> u32 {
        let mut exp = 0;
        while representable(exp + 1) {
          exp += 1;
        }
        exp
      }

      /// Values around zero, the decimal limits and the native limits.
      fn samples() -> Vec<$int> {
        core_tests!(@samples $sign $int)
      }

      #[test]
      fn pow10_and_max_magnitude() {
        assert!(!representable(max_exp() + 1));
        for exp in 0..=max_exp() {
          assert_eq!(native::pow10(exp) as u128, 10u128.pow(exp));
          assert_eq!(native::max_magnitude(exp) as u128, 10u128.pow(exp) - 1);
        }
      }

      #[test]
      fn predicates_and_comparison() {
        for a in samples() {
          assert_eq!(native::is_zero(a), a == 0);
          assert_eq!(native::is_positive(a), a > 0);
          core_tests!(@is_negative $sign a);
          for b in samples() {
            assert_eq!(native::le(a, b), a <= b);
          }
        }
      }

      #[test]
      fn checked_arithmetic() {
        for a in samples() {
          for b in samples() {
            assert_eq!(native::checked_add(a, b), a.checked_add(b));
            assert_eq!(native::checked_sub(a, b), a.checked_sub(b));
          }
        }
      }

      #[test]
      fn multiplication() {
        for a in samples() {
          for b in samples() {
            if let Some(product) = a.checked_mul(b) {
              assert_eq!(native::mul(a, b), product);
            }
          }
        }
      }

      #[test]
      fn powers_of_ten() {
        for a in samples() {
          for exp in 0..=max_exp() {
            let power = native::pow10(exp);
            assert_eq!(native::checked_mul_pow10(a, exp), a.checked_mul(power));
            if let Some(product) = a.checked_mul(power) {
              assert_eq!(native::mul_pow10(a, exp), product);
            }
            // As with `/` and `%`, the quotient and the remainder have the sign of `a`.
            assert_eq!(native::div_rem_pow10(a, exp), (a / power, a % power));
          }
        }
      }

      #[test]
      fn division_and_rounding() {
        let samples = bigint::thin(samples());
        for &a in &samples {
          // As for `/` and `%`, a zero divisor and `MIN / -1` are excluded.
          for &b in samples.iter().filter(|&&b| a.checked_div(b).is_some()) {
            assert_eq!(native::div_rem(a, b), (a / b, a % b), "{a} / {b}");
          }
        }
        // Rounding by positive divisors, for fewer pairs under Miri, which runs big integers
        // slowly: every fourth sample, with the first, the last, zero and the units.
        let thinned =
          |samples: Vec<$int>| bigint::thin_by(samples, 4, bigint::Sample::is_unit_or_zero);
        let divisors = thinned(samples.iter().copied().filter(|&b| b > 0).collect());
        for &a in &thinned(samples.clone()) {
          for &b in &divisors {
            let (big_a, big_b) = (BigInt::from(a), BigInt::from(b));
            for mode in bigint::MODES {
              let (rounded, remainder, away) = native::round_div(a, b, mode);
              let expected = bigint::round(&big_a, &big_b, mode);
              assert_eq!(BigInt::from(rounded), expected, "{a} / {b}, {mode:?}");
              assert_eq!(remainder, a % b);
              assert_eq!(away, rounded != a / b);
            }
          }
        }
      }

      #[test]
      fn decimal_digits() {
        for a in samples() {
          // The buffer of the digits of the type: `MAX` has as many as `|MIN|`.
          let mut buf = vec![0xff; <$int>::MAX.to_string().len()];
          let start = native::write_digits(a, &mut buf);
          let expected = core_tests!(@magnitude $sign a).to_string();
          assert_eq!(&buf[start..], expected.as_bytes());

          if core_tests!(@is_not_negative $sign a) {
            let digits = expected.as_bytes();
            assert_eq!(native::push_digits(native::ZERO, digits, 0, digits.len()), a);
            // Appending to a prefix continues the same number.
            let split = digits.len() / 2;
            let prefix = native::push_digits(native::ZERO, digits, 0, split);
            assert_eq!(native::push_digits(prefix, digits, split, digits.len()), a);
            // Separators between the digits are skipped.
            let mut separated = Vec::new();
            for (i, &digit) in digits.iter().enumerate() {
              if i == split {
                separated.push(b'.');
              }
              separated.extend([digit, b'_']);
            }
            assert_eq!(native::push_digits(native::ZERO, &separated, 0, separated.len()), a);
          }
        }
      }

      #[test]
      fn limbs() {
        for a in samples() {
          let limbs = native::to_limbs(a);
          // Extended to 128 bits by the sign of the type.
          assert_eq!(
            limbs[0] as u128 | (limbs[1] as u128) << 64,
            core_tests!(@to_u128 $sign a)
          );
          assert_eq!(native::from_limbs(limbs), a);
          assert_eq!(native::checked_from_limbs(limbs), Some(a));
        }
        // Two limbs that the type cannot hold, read with the sign of the type, are rejected.
        for wide in core_tests!(@wide_samples $sign) {
          let limbs = [wide as u64, (wide >> 64) as u64];
          assert_eq!(native::checked_from_limbs(limbs), <$int>::try_from(wide).ok());
        }
      }

      #[test]
      fn bit_functions() {
        for bits in 0..=<$int>::BITS {
          core_tests!(@bit_functions $sign $int, bits);
        }
      }

      #[test]
      fn gcd_and_lcm() {
        use num_integer::Integer;

        let samples = bigint::thin(samples());
        for &a in &samples {
          let big_a = BigInt::from(a);
          for &b in &samples {
            let big_b = BigInt::from(b);
            let expected_gcd = big_a.magnitude().gcd(big_b.magnitude());
            assert_eq!(
              BigInt::from(native::gcd(a, b)),
              BigInt::from(expected_gcd.clone()),
              "gcd({a}, {b})"
            );
            let expected_ext = if big_a == BigInt::ZERO && big_b == BigInt::ZERO {
              (BigInt::ZERO, BigInt::ZERO, BigInt::ZERO)
            } else {
              let bezout = big_a.extended_gcd(&big_b);
              assert_eq!(&big_a * &bezout.x + &big_b * &bezout.y, bezout.gcd);
              (bezout.gcd, bezout.x, bezout.y)
            };
            let (eg, ex, ey) = native::extended_gcd(a, b);
            assert_eq!(
              (BigInt::from(eg), BigInt::from(ex), BigInt::from(ey)),
              expected_ext,
              "extended_gcd({a}, {b})"
            );
            let exact_lcm = BigInt::from(big_a.magnitude().lcm(big_b.magnitude()));
            for bits in [0, 1, <$int>::BITS - 1, <$int>::BITS] {
              let fits = core_tests!(@fits_width $sign a, bits)
                && core_tests!(@fits_width $sign b, bits);
              if !fits {
                continue;
              }
              let max = bigint::max(bits, false);
              let expected = (exact_lcm <= max).then_some(exact_lcm.clone());
              assert_eq!(
                native::checked_lcm_bits(a, b, bits).map(BigInt::from),
                expected,
                "lcm({a}, {b}) in {bits} bits"
              );
            }
          }
        }
      }

      core_tests!(@sign_tests $sign $int);
    }
  )+};

  // `max_of_bits`, `min_of_bits` and `fits_bits` at one width, against the limits computed in 128
  // bits, for the values next to the limits and, for a type of 8 or 16 bits, for every value, or
  // under Miri every 61st value of 16 bits.
  (@bit_functions unsigned $int:ident, $bits:ident) => {{
    let max = if $bits == 128 { u128::MAX } else { (1u128 << $bits) - 1 };
    assert_eq!(native::max_of_bits($bits) as u128, max, "{} bits", $bits);
    let check = |value: $int| {
      let fits = value as u128 <= max;
      assert_eq!(native::fits_bits(value, $bits), fits, "{value} in {} bits", $bits);
    };
    let edges = [0, 1, max.saturating_sub(1), max, max.saturating_add(1), <$int>::MAX as u128];
    edges.into_iter().filter_map(|value| <$int>::try_from(value).ok()).for_each(check);
    if <$int>::BITS <= 16 {
      let step = if cfg!(miri) && <$int>::BITS == 16 { 61 } else { 1 };
      (0..=<$int>::MAX).step_by(step).for_each(check);
    }
  }};
  (@bit_functions signed $int:ident, $bits:ident) => {{
    // Zero bits hold only zero.
    let (min, max) = match $bits {
      0 => (0, 0),
      128 => (i128::MIN, i128::MAX),
      _ => (-(1i128 << ($bits - 1)), (1i128 << ($bits - 1)) - 1),
    };
    assert_eq!(native::max_of_bits($bits) as i128, max, "{} bits", $bits);
    assert_eq!(native::min_of_bits($bits) as i128, min, "{} bits", $bits);
    let check = |value: $int| {
      let fits = min <= value as i128 && value as i128 <= max;
      assert_eq!(native::fits_bits(value, $bits), fits, "{value} in {} bits", $bits);
    };
    let edges = [
      min.saturating_sub(1),
      min,
      min + 1,
      -1,
      0,
      1,
      max - 1,
      max,
      max.saturating_add(1),
      <$int>::MIN as i128,
      <$int>::MAX as i128,
    ];
    edges.into_iter().filter_map(|value| <$int>::try_from(value).ok()).for_each(check);
    if <$int>::BITS <= 16 {
      let step = if cfg!(miri) && <$int>::BITS == 16 { 61 } else { 1 };
      (<$int>::MIN..=<$int>::MAX).step_by(step).for_each(check);
    }
  }};

  (@samples signed $int:ident) => {{
    let mut values = std::vec![0, 1, -1, 9, -9, 10, -10, <$int>::MAX, <$int>::MIN];
    for exp in 1..=max_exp() {
      let power = native::pow10(exp);
      values.extend([power, power - 1, power + 1, -power, -(power - 1), -(power + 1)]);
    }
    values
  }};
  (@samples unsigned $int:ident) => {{
    let mut values = std::vec![0, 1, 9, 10, <$int>::MAX - 1, <$int>::MAX];
    for exp in 1..=max_exp() {
      let power = native::pow10(exp);
      values.extend([power, power - 1, power + 1]);
    }
    values
  }};

  (@is_negative signed $a:ident) => {
    assert_eq!(native::is_negative($a), $a < 0)
  };
  (@is_negative unsigned $a:ident) => {};

  (@magnitude signed $a:ident) => {
    $a.unsigned_abs()
  };
  (@magnitude unsigned $a:ident) => {
    $a
  };

  (@is_not_negative signed $a:ident) => {
    $a >= 0
  };
  (@is_not_negative unsigned $a:ident) => {
    true
  };

  (@to_u128 signed $a:ident) => {
    $a as i128 as u128
  };
  (@to_u128 unsigned $a:ident) => {
    $a as u128
  };

  (@fits_width signed $a:ident, $bits:ident) => {
    native::fits_bits($a, $bits)
  };
  (@fits_width unsigned $a:ident, $bits:ident) => {
    native::fits_bits($a, $bits)
  };

  // 128-bit values at and beyond the limits of every narrower type.
  (@wide_samples signed) => {{
    let mut values = std::vec![0i128, 1, -1, i128::MIN, i128::MAX];
    for bits in [8, 16, 32, 64] {
      let max = (1i128 << (bits - 1)) - 1;
      values.extend([max, max + 1, -max - 1, -max - 2]);
    }
    values
  }};
  (@wide_samples unsigned) => {{
    let mut values = std::vec![0u128, 1, u128::MAX];
    for bits in [8, 16, 32, 64] {
      let max = (1u128 << bits) - 1;
      values.extend([max, max + 1]);
    }
    values
  }};

  (@sign_tests signed $int:ident) => {
    #[test]
    fn neg_and_abs() {
      for a in samples().into_iter().filter(|&a| a != <$int>::MIN) {
        assert_eq!(native::neg(a), -a);
        assert_eq!(native::abs(a), a.abs());
      }
    }
  };
  (@sign_tests unsigned $int:ident) => {
    #[test]
    #[cfg_attr(
      all(miri, target_pointer_width = "32"),
      ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
    )]
    fn montgomery_and_ring_inverse() {
      let samples = bigint::thin(samples());
      for bits in [0, 1, <$int>::BITS - 1, <$int>::BITS] {
        if bits == 0 {
          assert_eq!(native::inv_ring_bits(0, 0), Some(0));
          assert_eq!(native::mul_redc_bits(0, 0, 0, 19, 0), Some(0));
          assert_eq!(native::square_redc_bits(0, 0, 19, 0), Some(0));
          continue;
        }
        let r = BigInt::from(1u8) << bits;
        let two64 = BigInt::from(1u128 << 64);
        let fitting: Vec<$int> = samples
          .iter()
          .copied()
          .filter(|&v| native::fits_bits(v, bits))
          .collect();
        for &a in &fitting {
          let got_inv = native::inv_ring_bits(a, bits);
          if a & 1 == 0 {
            assert_eq!(got_inv, None);
            assert_eq!(native::mul_redc_bits(0, 0, a, 1, bits), None);
            assert_eq!(native::square_redc_bits(0, a, 1, bits), None);
          } else {
            let inv_a = got_inv.expect("odd");
            assert!(native::fits_bits(inv_a, bits));
            assert_eq!(
              (BigInt::from(a) * BigInt::from(inv_a)) % &r,
              BigInt::from(1u8)
            );
            let m_big = BigInt::from(a);
            let m_inv64 = (&m_big % &two64).modinv(&two64).expect("odd");
            let inv64 = u64::try_from((&two64 - m_inv64) % &two64).expect("u64");
            let r_inv = r.modinv(&m_big).expect("odd");
            for &b in &fitting {
              let sq = native::square_redc_bits(b, a, inv64, bits).expect("valid");
              let self_prod = native::mul_redc_bits(b, b, a, inv64, bits).expect("valid");
              assert_eq!(sq, self_prod);
              for &c in &fitting {
                let prod = native::mul_redc_bits(b, c, a, inv64, bits).expect("valid");
                assert!(native::fits_bits(prod, bits));
                let (big_b, big_c, big_p) =
                  (BigInt::from(b), BigInt::from(c), BigInt::from(prod));
                assert_eq!((&big_p * &r) % &m_big, (&big_b * &big_c) % &m_big);
                if b < a {
                  assert_eq!(big_p, (&big_b * &big_c * &r_inv) % &m_big);
                } else {
                  assert!(prod < b);
                }
              }
            }
          }
        }
      }
    }
  };
}

core_tests!(
  unsigned u8,
  unsigned u16,
  unsigned u32,
  unsigned u64,
  unsigned u128,
  signed i8,
  signed i16,
  signed i32,
  signed i64,
  signed i128,
);

/// Tests of the modules for the wide storages against `num-bigint`. Each storage is listed with its
/// number of limbs, the most digits it holds, and whether twice the largest coefficient of that many
/// digits still fits it.
macro_rules! wide_tests {
  ($($sign:ident $int:ident: $limbs:literal, $digits:literal, $sums_fit:literal),+ $(,)?) => {$(
    mod $int {
      use num_bigint::{BigInt, Sign};
      use std::{string::ToString, vec, vec::Vec};

      use crate::{
        $int as Wide, bigint,
        int::$int as wide,
        layout::{DigitBuf, InlineCore, Token},
      };

      const SIGNED: bool = wide_tests!(@signed $sign);
      const BITS: u32 = 64 * $limbs;

      fn big(value: Wide) -> BigInt {
        bigint::from_limbs(&value.to_limbs(), SIGNED)
      }

      fn from_big(value: &BigInt) -> Option<Wide> {
        bigint::to_limbs::<$limbs>(value, SIGNED).map(Wide::from_limbs)
      }

      fn max() -> BigInt {
        bigint::max(BITS, SIGNED)
      }

      fn min() -> BigInt {
        bigint::min(BITS, SIGNED)
      }

      /// Each value with its integer, computed once for the pairwise tests.
      fn with_big(values: Vec<Wide>) -> Vec<(Wide, BigInt)> {
        values.into_iter().map(|value| (value, big(value))).collect()
      }

      /// The values among `candidates`, and their negations for a signed type, that the type
      /// holds, without duplicates.
      fn representable(candidates: Vec<BigInt>) -> Vec<Wide> {
        let mut values: Vec<BigInt> = Vec::new();
        for candidate in candidates {
          let negated = -&candidate;
          for value in [candidate, negated] {
            if from_big(&value).is_some() && !values.contains(&value) {
              values.push(value);
            }
          }
        }
        values.iter().map(|value| from_big(value).expect("representable")).collect()
      }

      /// Values at the limb boundaries, with all-ones limbs, at the top limb's sign bit, around
      /// the square root of `MAX` and at the limits of the type.
      fn edges() -> Vec<Wide> {
        let one = BigInt::from(1u8);
        let mut candidates = vec![BigInt::ZERO, one.clone(), BigInt::from(9u8), max(), min()];
        candidates.extend([max() - 1u8, min() + 1u8]);
        for k in 1u32..$limbs {
          let boundary = &one << (64 * k);
          candidates.extend([&boundary - 1u8, boundary.clone(), &boundary + 1u8]);
        }
        for k in 0..$limbs {
          // All limbs but `k` set to ones, and only limb `k` set to ones.
          let mut limbs = [u64::MAX; $limbs];
          limbs[k] = 0;
          candidates.push(bigint::from_limbs(&limbs, SIGNED));
          let mut limbs = [0; $limbs];
          limbs[k] = u64::MAX;
          candidates.push(bigint::from_limbs(&limbs, SIGNED));
        }
        let top = &one << (BITS - 1);
        candidates.extend([&top - 1u8, top.clone(), &top + 1u8]);
        let root = max().sqrt();
        candidates.extend([&root - 1u8, root.clone(), &root + 1u8]);
        let max_power = bigint::pow10(bigint::max_exp(&max()));
        candidates.extend([&max_power - 1u8, max_power]);
        bigint::thin(representable(candidates))
      }

      /// Values around every power of ten that the type holds.
      fn powers() -> Vec<Wide> {
        let mut candidates = Vec::new();
        for exp in 0..=bigint::max_exp(&max()) {
          let power = bigint::pow10(exp);
          candidates.extend([&power - 1u8, power.clone(), power + 1u8]);
        }
        bigint::thin(representable(candidates))
      }

      #[test]
      fn pow10_and_max_magnitude() {
        let max_exp = bigint::max_exp(&max());
        for exp in bigint::exponents(max_exp) {
          assert_eq!(big(wide::pow10(exp)), bigint::pow10(exp));
          assert_eq!(big(wide::max_magnitude(exp)), bigint::pow10(exp) - 1u8);
        }
        assert!(bigint::pow10(max_exp + 1) > max());
      }

      #[test]
      fn predicates_and_comparison() {
        let samples = with_big(edges());
        for &(a, ref big_a) in &samples {
          assert_eq!(wide::is_zero(&a), big_a.sign() == Sign::NoSign);
          assert_eq!(wide::is_positive(&a), big_a.sign() == Sign::Plus);
          wide_tests!(@is_negative $sign a, big_a);
          for &(b, ref big_b) in &samples {
            assert_eq!(wide::le(&a, &b), big_a <= big_b);
          }
        }
      }

      #[test]
      fn checked_arithmetic() {
        let samples = with_big(edges());
        for &(a, ref big_a) in &samples {
          for &(b, ref big_b) in &samples {
            assert_eq!(wide::checked_add(&a, &b), from_big(&(big_a + big_b)));
            assert_eq!(wide::checked_sub(&a, &b), from_big(&(big_a - big_b)));
          }
        }
      }

      #[test]
      fn sums_of_the_largest_coefficient() {
        assert_eq!(bigint::max_exp(&max()), $digits);
        let largest = wide::max_magnitude($digits);
        assert_eq!(big(largest), bigint::pow10($digits) - 1u8);
        let sum = wide::checked_add(&largest, &largest);
        assert_eq!(sum.is_some(), $sums_fit);
        assert_eq!(sum, from_big(&(big(largest) * 2u8)));
      }

      #[test]
      fn multiplication() {
        let samples = with_big(edges());
        for &(a, ref big_a) in &samples {
          for &(b, ref big_b) in &samples {
            if let Some(product) = from_big(&(big_a * big_b)) {
              assert_eq!(InlineCore::mul(&a, &b, Token::new()), product, "{a:?} * {b:?}");
            }
          }
        }
      }

      #[test]
      fn division_and_rounding() {
        let samples = with_big(edges());
        let minus_one = BigInt::from(-1);
        for &(a, ref big_a) in &samples {
          // As for `/` and `%`, a zero divisor and `MIN / -1` are excluded.
          for &(b, ref big_b) in &samples {
            if big_b.sign() == Sign::NoSign || (*big_a == min() && *big_b == minus_one) {
              continue;
            }
            let (quotient, remainder) = wide::div_rem(&a, &b);
            assert_eq!(big(quotient), big_a / big_b, "{a:?} / {b:?}");
            assert_eq!(big(remainder), big_a % big_b, "{a:?} % {b:?}");
          }
        }
        // Rounding by positive divisors, for fewer pairs under Miri, which runs big integers
        // slowly: every third sample, with the first, the last, zero and the units.
        let thinned = |samples: Vec<(Wide, BigInt)>| {
          bigint::thin_by(samples, 3, |(_, big)| bigint::Sample::is_unit_or_zero(big))
        };
        let positive = samples.iter().filter(|(_, big_b)| big_b.sign() == Sign::Plus);
        let divisors = thinned(positive.cloned().collect());
        for &(a, ref big_a) in &thinned(samples.clone()) {
          for &(b, ref big_b) in &divisors {
            let truncated = big_a / big_b;
            for mode in bigint::MODES {
              let (rounded, remainder, away) = wide::round_div(&a, &b, mode);
              let expected = bigint::round(big_a, big_b, mode);
              assert_eq!(big(rounded), expected, "{a:?} / {b:?}, {mode:?}");
              assert_eq!(big(remainder), big_a % big_b);
              assert_eq!(away, big(rounded) != truncated);
            }
          }
        }
      }

      /// The edges and, except under Miri, the values around the powers of ten.
      fn samples() -> Vec<Wide> {
        let mut samples = edges();
        if !cfg!(miri) {
          samples.extend(powers());
        }
        samples
      }

      #[test]
      fn powers_of_ten() {
        // Under Miri, only the edges, scaled by the exponents at the edges of the scaling steps.
        let powers: Vec<(u32, BigInt)> = bigint::exponents(bigint::max_exp(&max()))
          .into_iter()
          .map(|exp| (exp, bigint::pow10(exp)))
          .collect();
        for (a, big_a) in with_big(samples()) {
          for &(exp, ref power) in &powers {
            let product = from_big(&(&big_a * power));
            assert_eq!(InlineCore::checked_mul_pow10(&a, exp, Token::new()), product);
            if let Some(product) = product {
              assert_eq!(wide::mul_pow10(&a, exp), product);
            }
            // As with `/` and `%`, the quotient and the remainder have the sign of `a`.
            let (quotient, remainder) = InlineCore::div_rem_pow10(&a, exp, Token::new());
            assert_eq!(big(quotient), &big_a / power);
            assert_eq!(big(remainder), &big_a % power);
          }
        }
      }

      #[test]
      fn decimal_digits() {
        for a in samples() {
          // The row takes the buffer of its storage, whose zeros no digit check reads.
          let mut buf = DigitBuf::<Wide>::default();
          let start = InlineCore::write_digits(&a, &mut buf, Token::new());
          let expected = big(a).magnitude().to_string();
          assert_eq!(&buf[start..], expected.as_bytes());

          if big(a).sign() != Sign::Minus {
            let digits = expected.as_bytes();
            assert_eq!(wide::push_digits(&wide::ZERO, digits, 0, digits.len()), a);
            // Appending to a prefix continues the same number.
            let split = digits.len() / 2;
            let prefix = wide::push_digits(&wide::ZERO, digits, 0, split);
            assert_eq!(wide::push_digits(&prefix, digits, split, digits.len()), a);
            // Separators between the digits are skipped.
            let mut separated = Vec::new();
            for (i, &digit) in digits.iter().enumerate() {
              if i == split {
                separated.push(b'.');
              }
              separated.extend([digit, b'_']);
            }
            assert_eq!(wide::push_digits(&wide::ZERO, &separated, 0, separated.len()), a);
          }
        }
      }

      #[test]
      fn limbs() {
        for a in edges() {
          let limbs = a.to_limbs();
          assert_eq!(wide::from_limbs(limbs), a);
          assert_eq!(wide::checked_from_limbs(limbs), Some(a));
        }
        assert_eq!(big(wide::ZERO), BigInt::ZERO);
      }

      wide_tests!(@sign_tests $sign);
    }
  )+};

  (@signed signed) => {
    true
  };
  (@signed unsigned) => {
    false
  };

  (@is_negative signed $a:ident, $big:ident) => {
    assert_eq!(wide::is_negative(&$a), $big.sign() == Sign::Minus)
  };
  (@is_negative unsigned $a:ident, $big:ident) => {};

  (@sign_tests signed) => {
    #[test]
    fn neg_and_abs() {
      for a in edges().into_iter().filter(|&a| big(a) != min()) {
        assert_eq!(big(wide::neg(&a)), -big(a));
        assert_eq!(big(wide::abs(&a)), BigInt::from(big(a).magnitude().clone()));
      }
    }
  };
  (@sign_tests unsigned) => {};
}

wide_tests!(
  unsigned u192: 3, 57, true,
  unsigned u256: 4, 77, false,
  unsigned u320: 5, 96, true,
  unsigned u384: 6, 115, true,
  unsigned u448: 7, 134, true,
  unsigned u512: 8, 154, false,
  unsigned u576: 9, 173, true,
  unsigned u640: 10, 192, true,
  unsigned u704: 11, 211, true,
  unsigned u768: 12, 231, false,
  unsigned u832: 13, 250, true,
  unsigned u896: 14, 269, true,
  unsigned u960: 15, 288, true,
  unsigned u1024: 16, 308, false,
  signed i192: 3, 57, true,
  signed i256: 4, 76, true,
  signed i320: 5, 96, false,
  signed i384: 6, 115, false,
  signed i448: 7, 134, true,
  signed i512: 8, 153, true,
  signed i576: 9, 173, false,
  signed i640: 10, 192, true,
  signed i704: 11, 211, true,
  signed i768: 12, 230, true,
  signed i832: 13, 250, false,
  signed i896: 14, 269, true,
  signed i960: 15, 288, true,
  signed i1024: 16, 307, true,
);

/// The arithmetic of a width in the native layers: every pair of values of up to 8 bits in `u8`,
/// `i8`, `u16` and `i16`, every value of 9 to 16 bits in `u16` and `i16` against the structured
/// operands of its width, and in the wider types the structured operands of a few widths, against
/// wider native integers or, for `u128` and `i128`, against `num-bigint`.
mod arithmetic_bits {
  use core::cmp::Ordering;
  use std::{vec, vec::Vec};

  use num_bigint::BigInt;

  use crate::{bigint, int};

  /// The range of `bits` bits, unsigned or in two's complement.
  fn range(bits: u32, signed: bool) -> (i128, i128) {
    match (bits, signed) {
      (0, _) => (0, 0),
      (_, false) => (0, (1 << bits) - 1),
      (_, true) => (-(1 << (bits - 1)), (1 << (bits - 1)) - 1),
    }
  }

  /// `exact` wrapped to the range of `bits` bits, at most 64, and whether it is outside that
  /// range.
  fn wrapped(exact: i128, bits: u32, signed: bool) -> (i128, bool) {
    let (min, max) = range(bits, signed);
    let result = (exact - min).rem_euclid(1 << bits) + min;
    (result, !(min..=max).contains(&exact))
  }

  /// The unsigned results of `bits` bits, at most 64, for `a` and `b` below `2^bits`, computed
  /// modulo `2^128` and reduced to `bits` bits: the sum, the difference, the product and the
  /// negation of `a`, each with whether the exact result is outside the range of `bits` bits.
  fn unsigned_results(a: u128, b: u128, bits: u32) -> [(u128, bool); 4] {
    let mask = (1 << bits) - 1;
    // `a` and `b` are below `2^64`, so neither the sum nor the product overflows `u128`.
    let (sum, product) = (a + b, a * b);
    [
      (sum & mask, sum > mask),
      (a.wrapping_sub(b) & mask, a < b),
      (product & mask, product > mask),
      (a.wrapping_neg() & mask, a != 0),
    ]
  }

  /// The bit patterns of `bits` bits, at most 64, that a stride may skip: the limits of the
  /// unsigned and of the two's complement reading, the patterns next to them, and those of -1, 0
  /// and 1.
  fn end_patterns(bits: u32) -> Vec<u128> {
    if bits == 0 {
      return vec![0];
    }
    let (max, min) = (u128::MAX >> (128 - bits), 1u128 << (bits - 1));
    [
      0,
      1,
      max - 1,
      max,
      min.wrapping_sub(2),
      min - 1,
      min,
      min + 1,
    ]
    .into_iter()
    .filter(|&pattern| pattern <= max)
    .collect()
  }

  /// Checks the arithmetic of each width of `$widths` in the unsigned layer `$uint` and the signed
  /// layer `$int`, for `bits` bits at most 64: every value of up to `$every` bits against every
  /// other, and otherwise the structured operands of the width against each other. Under Miri, only
  /// every 61st left operand and the patterns of the ends.
  macro_rules! check_native {
    ($uint:ident, $int:ident, $widths:expr, $every:expr) => {{
      let step = if cfg!(miri) { 61 } else { 1 };
      for bits in $widths {
        // Every value, or the structured operands.
        let lefts: Vec<u128> = if bits <= $every {
          (0..1u128 << bits).collect()
        } else {
          bigint::structured_patterns(bits)
        };
        let rights: Vec<u128> = if bits <= $every {
          lefts.clone()
        } else {
          bigint::structured_patterns(bits)
        };
        let lefts = bigint::with_ends(lefts.into_iter().step_by(step), end_patterns(bits));
        for &a in &lefts {
          let signed = bigint::to_signed(a, bits);
          assert_eq!(int::$uint::is_one(a as $uint), a == 1);
          assert_eq!(int::$int::is_one(signed as $int), signed == 1);
          assert_eq!(int::$int::signum(signed as $int), signed.signum() as $int);
          assert_eq!(
            int::$int::unsigned_abs(signed as $int),
            signed.unsigned_abs() as $uint
          );
          for &b in &rights {
            let [sum, difference, product, negated] = unsigned_results(a, b, bits);
            let (x, y) = (a as $uint, b as $uint);
            let native = |(value, overflow): (u128, bool)| (value as $uint, overflow);
            assert_eq!(int::$uint::overflowing_add_bits(x, y, bits), native(sum));
            assert_eq!(
              int::$uint::overflowing_sub_bits(x, y, bits),
              native(difference)
            );
            assert_eq!(
              int::$uint::overflowing_mul_bits(x, y, bits),
              native(product)
            );
            assert_eq!(int::$uint::overflowing_neg_bits(x, bits), native(negated));

            let (a, b) = (bigint::to_signed(a, bits), bigint::to_signed(b, bits));
            let (x, y) = (a as $int, b as $int);
            for (exact, op, result) in [
              (a + b, '+', int::$int::overflowing_add_bits(x, y, bits)),
              (a - b, '-', int::$int::overflowing_sub_bits(x, y, bits)),
              (a * b, '*', int::$int::overflowing_mul_bits(x, y, bits)),
            ] {
              let (value, overflow) = wrapped(exact, bits, true);
              assert_eq!(
                result,
                (value as $int, overflow),
                "{a} {op} {b} in {bits} bits"
              );
            }
            let (value, overflow) = wrapped(-a, bits, true);
            assert_eq!(
              int::$int::overflowing_neg_bits(x, bits),
              (value as $int, overflow),
              "-{a} in {bits} bits"
            );
          }
        }
      }
    }};
  }

  #[test]
  fn u8_and_i8_match_wider_integers() {
    check_native!(u8, i8, 0..=8, 8);
  }

  #[test]
  fn u16_and_i16_match_wider_integers() {
    let widths: Vec<u32> = if cfg!(miri) {
      vec![0, 1, 7, 8, 9, 16]
    } else {
      (0..=16).collect()
    };
    check_native!(u16, i16, widths, 8);
  }

  #[test]
  fn u32_to_i64_match_wider_integers() {
    check_native!(u32, i32, [0, 1, 2, 16, 31, 32], 0);
    check_native!(u64, i64, [0, 1, 2, 32, 63, 64], 0);
  }

  /// The structured operands of 128 bits and of a few narrower widths in `u128` and `i128`, against
  /// `num-bigint`.
  #[test]
  #[cfg_attr(
    all(miri, target_pointer_width = "32"),
    ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
  )]
  fn u128_and_i128_match_big_integers() {
    for bits in [0, 1, 2, 64, 65, 127, 128] {
      for signed in [false, true] {
        let (min, max) = (bigint::min(bits, signed), bigint::max(bits, signed));
        let mut patterns = bigint::structured_patterns(bits).into_iter().cycle();
        let samples = bigint::arithmetic_samples(bits, 64, &min, &max, || {
          BigInt::from(patterns.next().expect("a pattern"))
        });
        // `exact` is `lhs op rhs`, and `computed` its result in the layer, read as an integer.
        let check = |exact: BigInt, computed: (BigInt, bool), lhs: &BigInt, op, rhs: &BigInt| {
          let expected = (bigint::wrap(&exact, bits, &min), exact < min || max < exact);
          assert_eq!(computed, expected, "{lhs} {op} {rhs} in {bits} bits");
        };
        let zero = BigInt::ZERO;
        for a in &samples {
          if signed {
            let x = i128::try_from(a).expect("in range");
            assert_eq!(int::i128::is_one(x), x == 1);
            assert_eq!(int::i128::signum(x), x.signum());
            assert_eq!(int::i128::unsigned_abs(x), x.unsigned_abs());
            let big = |(value, overflow): (i128, bool)| (BigInt::from(value), overflow);
            check(
              -a,
              big(int::i128::overflowing_neg_bits(x, bits)),
              &zero,
              '-',
              a,
            );
            for b in &samples {
              let y = i128::try_from(b).expect("in range");
              for (exact, op, computed) in [
                (a + b, '+', int::i128::overflowing_add_bits(x, y, bits)),
                (a - b, '-', int::i128::overflowing_sub_bits(x, y, bits)),
                (a * b, '*', int::i128::overflowing_mul_bits(x, y, bits)),
              ] {
                check(exact, big(computed), a, op, b);
              }
            }
          } else {
            let x = u128::try_from(a).expect("in range");
            assert_eq!(int::u128::is_one(x), x == 1);
            let big = |(value, overflow): (u128, bool)| (BigInt::from(value), overflow);
            check(
              -a,
              big(int::u128::overflowing_neg_bits(x, bits)),
              &zero,
              '-',
              a,
            );
            for b in &samples {
              let y = u128::try_from(b).expect("in range");
              for (exact, op, computed) in [
                (a + b, '+', int::u128::overflowing_add_bits(x, y, bits)),
                (a - b, '-', int::u128::overflowing_sub_bits(x, y, bits)),
                (a * b, '*', int::u128::overflowing_mul_bits(x, y, bits)),
              ] {
                check(exact, big(computed), a, op, b);
              }
            }
          }
        }
      }
    }
  }

  /// Checks `carrying_add_bits` and `borrowing_sub_bits` of each width of `$widths` in the unsigned
  /// layer `$uint`, without and with a carry or a borrow, against the steps that each replaces, an
  /// addition and, with a carry, a subtraction of the largest value of the width, or the reverse,
  /// and up to 64 bits against the exact sum and difference in `u128`: every value of up to
  /// `$every` bits against every other, and otherwise the structured operands of the width against
  /// each other. Under Miri, every 61st left operand and every 7th right one, with zero and the
  /// largest value.
  macro_rules! check_native_carries {
    ($uint:ident, $widths:expr, $every:expr) => {{
      let (left_step, right_step) = if cfg!(miri) { (61, 7) } else { (1, 1) };
      for bits in $widths {
        // Every value, or the structured operands.
        let operands: Vec<u128> = if bits <= $every {
          (0..1u128 << bits).collect()
        } else {
          bigint::structured_patterns(bits)
        };
        let ones = int::$uint::max_of_bits(bits);
        let ends = [0, ones as u128];
        let lefts = bigint::with_ends(operands.iter().copied().step_by(left_step), ends);
        let rights = bigint::with_ends(operands.iter().copied().step_by(right_step), ends);
        for &a in &lefts {
          for &b in &rights {
            let (x, y) = (a as $uint, b as $uint);
            let (sum, overflow) = int::$uint::overflowing_add_bits(x, y, bits);
            let (difference, underflow) = int::$uint::overflowing_sub_bits(x, y, bits);
            // One more is the largest value less, and one less is the largest value more.
            let (carried, borrow) = int::$uint::overflowing_sub_bits(sum, ones, bits);
            let (borrowed, carry) = int::$uint::overflowing_add_bits(difference, ones, bits);
            for (flag, added, subtracted) in [
              (false, (sum, overflow), (difference, underflow)),
              (
                true,
                (carried, overflow || !borrow),
                (borrowed, underflow || !carry),
              ),
            ] {
              let with_carry = int::$uint::carrying_add_bits(x, y, flag, bits);
              let with_borrow = int::$uint::borrowing_sub_bits(x, y, flag, bits);
              assert_eq!(with_carry, added, "{a} + {b} + {flag} in {bits} bits");
              assert_eq!(with_borrow, subtracted, "{a} - {b} - {flag} in {bits} bits");
              if bits <= 64 {
                // `a` and `b` are below `2^64`, so the sum with a carry does not overflow `u128`.
                let (mask, one) = ((1u128 << bits) - 1, u128::from(flag));
                let exact = a + b + one;
                assert_eq!(
                  with_carry,
                  ((exact & mask) as $uint, exact > mask),
                  "{a} + {b} + {flag} in {bits} bits"
                );
                let exact = a.wrapping_sub(b).wrapping_sub(one);
                assert_eq!(
                  with_borrow,
                  ((exact & mask) as $uint, a < b + one),
                  "{a} - {b} - {flag} in {bits} bits"
                );
              }
            }
          }
        }
      }
    }};
  }

  /// `carrying_add_bits` and `borrowing_sub_bits` of every unsigned native layer against the steps
  /// that they replace, at the widths of the tests above, zero bits and one bit among them, and
  /// in `u128` also at 64, 65, 127 and 128 bits.
  #[test]
  fn carries_and_borrows_match_their_steps() {
    check_native_carries!(u8, 0..=8, 8);
    let widths: Vec<u32> = if cfg!(miri) {
      vec![0, 1, 7, 8, 9, 16]
    } else {
      (0..=16).collect()
    };
    check_native_carries!(u16, widths, 8);
    check_native_carries!(u32, [0, 1, 2, 16, 31, 32], 0);
    check_native_carries!(u64, [0, 1, 2, 32, 63, 64], 0);
    check_native_carries!(u128, [0, 1, 2, 64, 65, 127, 128], 0);
  }

  /// Checks `carrying_mul_bits` and `carrying_mul_add_bits` of each width of `$widths`, at most 64
  /// bits, in the unsigned layer `$uint` and the signed layer `$int`, against `u128` and `i128`
  /// arithmetic, each pattern read unsigned and in two's complement: every value of up to 4 bits
  /// as each operand, the carry and the addend, and at a wider width the structured operands
  /// against each other, each pair with the carry and the addend zero, all ones, the smallest and
  /// the largest value of two's complement, and the operands exchanged. Under Miri, every value
  /// of up to 2 bits, and every 61st left operand with the patterns of the ends.
  macro_rules! check_native_products {
    ($uint:ident, $int:ident, $widths:expr) => {{
      let (every, step) = if cfg!(miri) { (2, 61) } else { (4, 1) };
      for bits in $widths {
        let mask = (1u128 << bits) - 1;
        // The products of the patterns `a` and `b` with the carry `c` and the addend `d`, against
        // the exact values split at bit `bits`: the remainder, and the quotient rounded down.
        let check = |a: u128, b: u128, c: u128, d: u128| {
          let (x, y, z, w) = (a as $uint, b as $uint, c as $uint, d as $uint);
          // At most `2^(2 * bits) - 1`, which a `u128` holds.
          let exact = a * b + c;
          assert_eq!(
            int::$uint::carrying_mul_bits(x, y, z, bits),
            ((exact & mask) as $uint, (exact >> bits) as $uint),
            "{a} * {b} + {c} in {bits} bits"
          );
          let exact = exact + d;
          assert_eq!(
            int::$uint::carrying_mul_add_bits(x, y, z, w, bits),
            ((exact & mask) as $uint, (exact >> bits) as $uint),
            "{a} * {b} + {c} + {d} in {bits} bits"
          );
          let [a, b, c, d] = [a, b, c, d].map(|pattern| bigint::to_signed(pattern, bits));
          let (x, y, z, w) = (a as $int, b as $int, c as $int, d as $int);
          let modulus = 1i128 << bits;
          let exact = a * b + c;
          assert_eq!(
            int::$int::carrying_mul_bits(x, y, z, bits),
            (
              exact.rem_euclid(modulus) as $uint,
              exact.div_euclid(modulus) as $int
            ),
            "{a} * {b} + {c} in {bits} bits"
          );
          let exact = exact + d;
          assert_eq!(
            int::$int::carrying_mul_add_bits(x, y, z, w, bits),
            (
              exact.rem_euclid(modulus) as $uint,
              exact.div_euclid(modulus) as $int
            ),
            "{a} * {b} + {c} + {d} in {bits} bits"
          );
        };
        if bits <= every {
          for a in 0..=mask {
            for b in 0..=mask {
              for c in 0..=mask {
                for d in 0..=mask {
                  check(a, b, c, d);
                }
              }
            }
          }
        } else {
          let patterns = bigint::structured_patterns(bits);
          let lefts = bigint::with_ends(patterns.iter().copied().step_by(step), end_patterns(bits));
          // The smallest value of two's complement; the largest is the pattern below it.
          let min = 1u128 << (bits - 1);
          for &a in &lefts {
            for &b in &patterns {
              for (c, d) in [(0, 0), (mask, mask), (min, min), (min - 1, min - 1), (b, a)] {
                check(a, b, c, d);
              }
            }
          }
        }
      }
    }};
  }

  /// `carrying_mul_bits` and `carrying_mul_add_bits` of every native layer up to 64 bits, at the
  /// widths of the tests above, zero bits and one bit among them.
  #[test]
  fn products_match_wider_integers() {
    check_native_products!(u8, i8, 0..=8);
    let widths: Vec<u32> = if cfg!(miri) {
      vec![0, 1, 7, 8, 9, 16]
    } else {
      (0..=16).collect()
    };
    check_native_products!(u16, i16, widths);
    check_native_products!(u32, i32, [0, 1, 2, 16, 31, 32]);
    check_native_products!(u64, i64, [0, 1, 2, 32, 63, 64]);
  }

  /// Checks, at the full width of `$uint`, `carrying_mul_add` and `carrying_mul_add_bits` against
  /// the native `carrying_mul_add`, and `carrying_mul_bits` against the native `carrying_mul`, at
  /// the structured operands, each pair with the carry and the addend zero, all ones, and the
  /// operands exchanged. Above 64 bits, every 3rd right operand; under Miri, every 61st left
  /// operand and every 7th right one, with zero and all ones.
  macro_rules! check_native_full_products {
    ($uint:ident) => {{
      let bits = $uint::BITS;
      let (left_step, right_step) = match (cfg!(miri), bits > 64) {
        (true, _) => (61, 7),
        (false, true) => (1, 3),
        (false, false) => (1, 1),
      };
      let patterns = bigint::structured_patterns(bits);
      let ends = [0, $uint::MAX as u128];
      let lefts = bigint::with_ends(patterns.iter().copied().step_by(left_step), ends);
      let rights = bigint::with_ends(patterns.iter().copied().step_by(right_step), ends);
      for &a in &lefts {
        for &b in &rights {
          let (a, b) = (a as $uint, b as $uint);
          for (c, d) in [(0, 0), ($uint::MAX, $uint::MAX), (b, a)] {
            let native = a.carrying_mul_add(b, c, d);
            assert_eq!(
              int::$uint::carrying_mul_add(a, b, c, d),
              native,
              "{a} * {b} + {c} + {d}"
            );
            assert_eq!(
              int::$uint::carrying_mul_add_bits(a, b, c, d, bits),
              native,
              "{a} * {b} + {c} + {d}"
            );
            assert_eq!(
              int::$uint::carrying_mul_bits(a, b, c, bits),
              a.carrying_mul(b, c),
              "{a} * {b} + {c}"
            );
          }
        }
      }
    }};
  }

  /// At the full width of every unsigned native layer, the products with a carry and an addend
  /// against the native methods.
  #[test]
  fn full_width_products_match_the_native_methods() {
    check_native_full_products!(u8);
    check_native_full_products!(u16);
    check_native_full_products!(u32);
    check_native_full_products!(u64);
    check_native_full_products!(u128);
  }

  /// Checks `carrying_add_bits` and `borrowing_sub_bits` of each width of `$widths`, at most 64
  /// bits, in the signed layer `$int`, without and with a carry or a borrow, against `i128`
  /// arithmetic: the exact sum or difference wrapped to the width, and whether it is outside the
  /// range of the width. Every pair of values of up to `$every` bits, and otherwise the structured
  /// operands of the width against each other. Under Miri, every 61st left operand and every 7th
  /// right one, with the patterns of the ends.
  macro_rules! check_native_signed_carries {
    ($int:ident, $widths:expr, $every:expr) => {{
      let (left_step, right_step) = if cfg!(miri) { (61, 7) } else { (1, 1) };
      for bits in $widths {
        // Every value, or the structured operands.
        let operands: Vec<u128> = if bits <= $every {
          (0..1u128 << bits).collect()
        } else {
          bigint::structured_patterns(bits)
        };
        let lefts = bigint::with_ends(
          operands.iter().copied().step_by(left_step),
          end_patterns(bits),
        );
        let rights = bigint::with_ends(
          operands.iter().copied().step_by(right_step),
          end_patterns(bits),
        );
        for &a in &lefts {
          for &b in &rights {
            let (a, b) = (bigint::to_signed(a, bits), bigint::to_signed(b, bits));
            let (x, y) = (a as $int, b as $int);
            for flag in [false, true] {
              let one = i128::from(flag);
              let (value, overflow) = wrapped(a + b + one, bits, true);
              assert_eq!(
                int::$int::carrying_add_bits(x, y, flag, bits),
                (value as $int, overflow),
                "{a} + {b} + {one} in {bits} bits"
              );
              let (value, overflow) = wrapped(a - b - one, bits, true);
              assert_eq!(
                int::$int::borrowing_sub_bits(x, y, flag, bits),
                (value as $int, overflow),
                "{a} - {b} - {one} in {bits} bits"
              );
            }
          }
        }
      }
    }};
  }

  /// `carrying_add_bits` and `borrowing_sub_bits` of every signed native layer up to 64 bits: every
  /// pair of values of up to 8 bits, zero bits and one bit among them, and the structured operands
  /// of the wider widths of the tests above.
  #[test]
  fn signed_carries_and_borrows_match_wider_integers() {
    check_native_signed_carries!(i8, 0..=8, 8);
    let widths: Vec<u32> = if cfg!(miri) {
      vec![0, 1, 7, 8, 9, 16]
    } else {
      (0..=16).collect()
    };
    check_native_signed_carries!(i16, widths, 8);
    check_native_signed_carries!(i32, [0, 1, 2, 16, 31, 32], 0);
    check_native_signed_carries!(i64, [0, 1, 2, 32, 63, 64], 0);
  }

  /// The products of `u128` and `i128` with a carry and an addend, and the carries and the borrows
  /// of `i128`, at 128 bits and at a few narrower widths, against `num-bigint`, at the samples of
  /// the arithmetic of a width: each pair with the carry and the addend the smallest value twice,
  /// the largest value twice, and the operands exchanged, and with each carry and borrow.
  #[test]
  #[cfg_attr(
    all(miri, target_pointer_width = "32"),
    ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
  )]
  fn u128_and_i128_products_match_big_integers() {
    for bits in [0, 1, 2, 64, 65, 127, 128] {
      for signed in [false, true] {
        let (min, max) = (bigint::min(bits, signed), bigint::max(bits, signed));
        let mut patterns = bigint::structured_patterns(bits).into_iter().cycle();
        let samples = bigint::arithmetic_samples(bits, 64, &min, &max, || {
          BigInt::from(patterns.next().expect("a pattern"))
        });
        // `exact` split at bit `bits`: the remainder, and the quotient rounded down.
        let halves = |exact: &BigInt| {
          let quotient = exact >> bits;
          (exact - (&quotient << bits), quotient)
        };
        for a in &samples {
          for b in &samples {
            let product = a * b;
            for (c, d) in [(&min, &min), (&max, &max), (b, a)] {
              let (carried, added) = (&product + c, &product + c + d);
              if signed {
                let [x, y, z, w] = [a, b, c, d].map(|v| i128::try_from(v).expect("in range"));
                let big = |(low, high): (u128, i128)| (BigInt::from(low), BigInt::from(high));
                assert_eq!(
                  big(int::i128::carrying_mul_bits(x, y, z, bits)),
                  halves(&carried),
                  "{a} * {b} + {c} in {bits} bits"
                );
                assert_eq!(
                  big(int::i128::carrying_mul_add_bits(x, y, z, w, bits)),
                  halves(&added),
                  "{a} * {b} + {c} + {d} in {bits} bits"
                );
              } else {
                let [x, y, z, w] = [a, b, c, d].map(|v| u128::try_from(v).expect("in range"));
                let big = |(low, high): (u128, u128)| (BigInt::from(low), BigInt::from(high));
                assert_eq!(
                  big(int::u128::carrying_mul_bits(x, y, z, bits)),
                  halves(&carried),
                  "{a} * {b} + {c} in {bits} bits"
                );
                assert_eq!(
                  big(int::u128::carrying_mul_add_bits(x, y, z, w, bits)),
                  halves(&added),
                  "{a} * {b} + {c} + {d} in {bits} bits"
                );
              }
            }
            if signed {
              let (x, y) = (
                i128::try_from(a).expect("in range"),
                i128::try_from(b).expect("in range"),
              );
              for flag in [false, true] {
                let one = u8::from(flag);
                let expected = |exact: BigInt| {
                  let outside = exact < min || max < exact;
                  (bigint::wrap(&exact, bits, &min), outside)
                };
                let big = |(value, overflow): (i128, bool)| (BigInt::from(value), overflow);
                assert_eq!(
                  big(int::i128::carrying_add_bits(x, y, flag, bits)),
                  expected(a + b + one),
                  "{a} + {b} + {one} in {bits} bits"
                );
                assert_eq!(
                  big(int::i128::borrowing_sub_bits(x, y, flag, bits)),
                  expected(a - b - one),
                  "{a} - {b} - {one} in {bits} bits"
                );
              }
            }
          }
        }
      }
    }
  }

  /// Checks `add_signed_bits`, `sub_signed_bits` and `checked_signed_diff_bits` in `$uint`, and
  /// `add_unsigned_bits` and `sub_unsigned_bits` in `$int`, at each width of `$widths` up to 64
  /// bits against `i128` arithmetic: every pair of values up to `$every` bits, and otherwise the
  /// structured operands of the width against each other. Under Miri, every 61st left operand and
  /// every 7th right one, with the patterns of the ends.
  macro_rules! check_native_mixed {
    ($uint:ident, $int:ident, $widths:expr, $every:expr) => {{
      let (left_step, right_step) = if cfg!(miri) { (61, 7) } else { (1, 1) };
      for bits in $widths {
        let operands: Vec<u128> = if bits <= $every {
          (0..1u128 << bits).collect()
        } else {
          bigint::structured_patterns(bits)
        };
        let lefts = bigint::with_ends(
          operands.iter().copied().step_by(left_step),
          end_patterns(bits),
        );
        let rights = bigint::with_ends(
          operands.iter().copied().step_by(right_step),
          end_patterns(bits),
        );
        let (u_min, u_max) = range(bits, false);
        let (s_min, s_max) = range(bits, true);
        let order_of = |exact: i128| {
          if exact < u_min {
            Ordering::Less
          } else if exact > u_max {
            Ordering::Greater
          } else {
            Ordering::Equal
          }
        };
        for &a in &lefts {
          let a_u = a as i128;
          let a_s = bigint::to_signed(a, bits);
          let (x_u, x_s) = (a as $uint, a_s as $int);
          for &b in &rights {
            let b_u = b as i128;
            let b_s = bigint::to_signed(b, bits);
            let (y_u, y_s) = (b as $uint, b_s as $int);

            let exact_add_s = a_u + b_s;
            assert_eq!(
              int::$uint::add_signed_bits(x_u, y_s, bits),
              (
                wrapped(exact_add_s, bits, false).0 as $uint,
                order_of(exact_add_s)
              ),
              "{a_u} + {b_s} in {bits} bits"
            );
            let exact_sub_s = a_u - b_s;
            assert_eq!(
              int::$uint::sub_signed_bits(x_u, y_s, bits),
              (
                wrapped(exact_sub_s, bits, false).0 as $uint,
                order_of(exact_sub_s)
              ),
              "{a_u} - {b_s} in {bits} bits"
            );
            let exact_diff = a_u - b_u;
            assert_eq!(
              int::$uint::checked_signed_diff_bits(x_u, y_u, bits),
              (s_min <= exact_diff && exact_diff <= s_max).then_some(exact_diff as $int),
              "{a_u} - {b_u} signed in {bits} bits"
            );

            let (val_add_u, ov_add_u) = wrapped(a_s + b_u, bits, true);
            assert_eq!(
              int::$int::add_unsigned_bits(x_s, y_u, bits),
              (val_add_u as $int, ov_add_u),
              "{a_s} + {b_u} in {bits} bits"
            );
            let (val_sub_u, ov_sub_u) = wrapped(a_s - b_u, bits, true);
            assert_eq!(
              int::$int::sub_unsigned_bits(x_s, y_u, bits),
              (val_sub_u as $int, ov_sub_u),
              "{a_s} - {b_u} in {bits} bits"
            );
          }
        }
      }
    }};
  }

  #[test]
  fn mixed_signs_match_wider_integers() {
    check_native_mixed!(u8, i8, 0..=8, 8);
    let widths: Vec<u32> = if cfg!(miri) {
      vec![0, 1, 7, 8, 9, 16]
    } else {
      (0..=16).collect()
    };
    check_native_mixed!(u16, i16, widths, 8);
    check_native_mixed!(u32, i32, [0, 1, 2, 16, 31, 32], 0);
    check_native_mixed!(u64, i64, [0, 1, 2, 32, 63, 64], 0);
  }

  /// Mixed signed and unsigned operations of `u128` and `i128` at 128 bits and narrower widths,
  /// against `num-bigint`.
  #[test]
  #[cfg_attr(
    all(miri, target_pointer_width = "32"),
    ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
  )]
  fn u128_and_i128_mixed_signs_match_big_integers() {
    for bits in [0, 1, 2, 64, 65, 127, 128] {
      let (u_min, u_max) = (bigint::min(bits, false), bigint::max(bits, false));
      let (s_min, s_max) = (bigint::min(bits, true), bigint::max(bits, true));
      let mut u_patterns = bigint::structured_patterns(bits).into_iter().cycle();
      let u_samples = bigint::arithmetic_samples(bits, 64, &u_min, &u_max, || {
        BigInt::from(u_patterns.next().expect("a pattern"))
      });
      let mut s_patterns = bigint::structured_patterns(bits).into_iter().cycle();
      let s_samples = bigint::arithmetic_samples(bits, 64, &s_min, &s_max, || {
        BigInt::from(s_patterns.next().expect("a pattern"))
      });
      let order_of = |exact: &BigInt| {
        if *exact < u_min {
          Ordering::Less
        } else if *exact > u_max {
          Ordering::Greater
        } else {
          Ordering::Equal
        }
      };
      for a in &u_samples {
        let x = u128::try_from(a).expect("in range");
        for b in &s_samples {
          let y = i128::try_from(b).expect("in range");
          let exact_add = a + b;
          let (sum, order) = int::u128::add_signed_bits(x, y, bits);
          assert_eq!(
            (BigInt::from(sum), order),
            (bigint::wrap(&exact_add, bits, &u_min), order_of(&exact_add)),
            "{a} + {b} in {bits} bits"
          );
          let exact_sub = a - b;
          let (diff, order) = int::u128::sub_signed_bits(x, y, bits);
          assert_eq!(
            (BigInt::from(diff), order),
            (bigint::wrap(&exact_sub, bits, &u_min), order_of(&exact_sub)),
            "{a} - {b} in {bits} bits"
          );
        }
        for b in &u_samples {
          let y = u128::try_from(b).expect("in range");
          let exact = a - b;
          let expected =
            (s_min <= exact && exact <= s_max).then(|| i128::try_from(&exact).expect("in range"));
          assert_eq!(
            int::u128::checked_signed_diff_bits(x, y, bits),
            expected,
            "{a} - {b} signed in {bits} bits"
          );
        }
      }
      for a in &s_samples {
        let x = i128::try_from(a).expect("in range");
        for b in &u_samples {
          let y = u128::try_from(b).expect("in range");
          for (exact, op, (val, ov)) in [
            (a + b, '+', int::i128::add_unsigned_bits(x, y, bits)),
            (a - b, '-', int::i128::sub_unsigned_bits(x, y, bits)),
          ] {
            assert_eq!(
              (BigInt::from(val), ov),
              (
                bigint::wrap(&exact, bits, &s_min),
                exact < s_min || s_max < exact
              ),
              "{a} {op} {b} in {bits} bits"
            );
          }
        }
      }
    }
  }

  /// Checks `extract_bits` in `$uint` and `$int` at each width of `$widths` across 128-bit source
  /// patterns and valid starting bit positions, against two's-complement masking and the bit-by-bit
  /// model, with zero big-integer allocations.
  macro_rules! check_native_extract_bits {
    ($uint:ident, $int:ident, $sources:expr, $widths:expr) => {{
      let sources: &[u128] = $sources;
      for bits in $widths {
        let bits: u32 = bits;
        let max_start: u32 = 128 - bits;
        let starts: Vec<u32> = if cfg!(miri) {
          let mut starts = vec![
            0,
            1,
            7,
            8,
            15,
            16,
            31,
            32,
            63,
            64,
            95,
            96,
            max_start / 2,
            max_start.saturating_sub(1),
            max_start,
          ];
          starts.retain(|&s| s <= max_start);
          starts.sort_unstable();
          starts.dedup();
          starts
        } else if cfg!(debug_assertions) {
          bigint::with_ends(
            (0..=max_start).step_by(3),
            [
              0,
              1,
              7,
              8,
              15,
              16,
              31,
              32,
              63,
              64,
              max_start.saturating_sub(1),
              max_start,
            ]
            .into_iter()
            .filter(|&s| s <= max_start),
          )
        } else {
          (0..=max_start).collect()
        };
        let mask = match bits {
          0 => 0,
          _ => u128::MAX >> (128 - bits),
        };
        for &source in sources {
          for &start in &starts {
            let raw = source.unbounded_shr(start) & mask;
            let expected_signed = match bits {
              0 => 0,
              128 => raw as i128,
              _ if (raw >> bits.wrapping_sub(1)) & 1 == 1 => (raw | (!0u128 << bits)) as i128,
              _ => raw as i128,
            };
            let got_u = int::$uint::extract_bits(source, start, bits);
            let got_s = int::$int::extract_bits(source, start, bits);
            assert_eq!(
              got_u as u128,
              raw,
              "{source:#x} at {start}..{} unsigned",
              start + bits
            );
            assert_eq!(
              got_s as i128,
              expected_signed,
              "{source:#x} at {start}..{} signed",
              start + bits
            );
            assert!(int::$uint::fits_bits(got_u, bits));
            assert!(int::$int::fits_bits(got_s, bits));
          }
        }
      }
    }};
  }

  #[test]
  fn extract_bits_matches_bit_model() {
    const TOP_AND_LOW: u128 = (1u128 << 127) | 1;
    const U8_ZERO_AT_END: u8 = int::u8::extract_bits(u128::MAX, 128, 0);
    const I8_ZERO_AT_END: i8 = int::i8::extract_bits(u128::MAX, 128, 0);
    const U8_NIBBLE: u8 = int::u8::extract_bits(0xdead_beef_cafe_babe, 12, 4);
    const I8_NIBBLE: i8 = int::i8::extract_bits(0xdead_beef_cafe_babe, 12, 4);
    const U128_FULL: u128 = int::u128::extract_bits(TOP_AND_LOW, 0, 128);
    const I128_FULL: i128 = int::i128::extract_bits(TOP_AND_LOW, 0, 128);

    assert_eq!(U8_ZERO_AT_END, 0);
    assert_eq!(I8_ZERO_AT_END, 0);
    assert_eq!(U8_NIBBLE, 0xb);
    assert_eq!(I8_NIBBLE, -5);
    assert_eq!(U128_FULL, (1u128 << 127) | 1);
    assert_eq!(I128_FULL, i128::MIN + 1);

    let sources = bigint::thin(bigint::structured_patterns(128));
    check_native_extract_bits!(u8, i8, &sources, 0..=8);
    let u16_widths: Vec<u32> = if cfg!(miri) {
      vec![0, 1, 2, 7, 8, 9, 15, 16]
    } else {
      (0..=16).collect()
    };
    check_native_extract_bits!(u16, i16, &sources, u16_widths);
    check_native_extract_bits!(u32, i32, &sources, [0, 1, 2, 7, 8, 15, 16, 17, 31, 32]);
    check_native_extract_bits!(u64, i64, &sources, [0, 1, 2, 7, 16, 31, 32, 33, 63, 64]);
    check_native_extract_bits!(
      u128,
      i128,
      &sources,
      [0, 1, 2, 7, 32, 63, 64, 65, 96, 127, 128]
    );
  }

  /// Checks the division functions of `bits` bits, at most 64, in the unsigned layer `$uint` and
  /// the signed layer `$int`, on the bit patterns `$a` and `$b` read with each sign, against
  /// `i128`: the division rounded toward zero, the Euclidean division, the quotient rounded down
  /// and up, the next multiple, the exact division, `is_multiple_of`, the midpoint, the absolute
  /// difference and the logarithm to the base `$b`.
  macro_rules! check_division_bits {
    ($uint:ident, $int:ident, $a:expr, $b:expr, $bits:expr) => {{
      let bits = $bits;
      let (a, b) = ($a as i128, $b as i128);
      let (x, y) = (a as $uint, b as $uint);
      let unsigned = |exact: i128| {
        (
          wrapped(exact, bits, false).0 as $uint,
          exact > range(bits, false).1,
        )
      };
      let multiple = if b == 0 { a == 0 } else { a % b == 0 };
      assert_eq!(int::$uint::is_multiple_of(x, y), multiple, "{a} % {b}");
      assert_eq!(int::$uint::midpoint(x, y), ((a + b) / 2) as $uint);
      assert_eq!(int::$uint::abs_diff(x, y), a.abs_diff(b) as $uint);
      assert_eq!(
        int::$uint::checked_ilog(x, y),
        a.checked_ilog(b),
        "log({a}) to the base {b}"
      );
      let division = (b != 0).then(|| (a / b, a % b));
      let quotients =
        division.map(|(quotient, remainder)| (quotient as $uint, remainder as $uint, false));
      assert_eq!(int::$uint::div_rem_bits(x, y, bits), quotients, "{a} / {b}");
      assert_eq!(
        int::$uint::div_rem_euclid_bits(x, y, bits),
        quotients,
        "{a} / {b}"
      );
      let rounded = |round: fn(i128, i128) -> i128| (b != 0).then(|| unsigned(round(a, b)));
      assert_eq!(
        int::$uint::div_floor_bits(x, y, bits),
        rounded(bigint::floor_div)
      );
      assert_eq!(
        int::$uint::div_ceil_bits(x, y, bits),
        rounded(bigint::ceil_div)
      );
      assert_eq!(
        int::$uint::next_multiple_of_bits(x, y, bits),
        rounded(bigint::next_multiple)
      );
      let exact =
        division.and_then(|(quotient, remainder)| (remainder == 0).then_some(quotient as $uint));
      assert_eq!(int::$uint::checked_div_exact_bits(x, y, bits), exact);
      let bezout_oracle = |lhs: i128, rhs: i128| {
        use num_integer::Integer;
        if lhs == 0 && rhs == 0 {
          return (0i128, 0i128, 0i128);
        }
        if bits <= 8 {
          let m = lhs.abs().max(rhs.abs());
          let trial_g = (1..=m)
            .rev()
            .find(|&d| lhs % d == 0 && rhs % d == 0)
            .expect("1 divides");
          let ext = lhs.extended_gcd(&rhs);
          assert_eq!(ext.gcd, trial_g);
          assert_eq!(lhs * ext.x + rhs * ext.y, trial_g);
          return (ext.gcd, ext.x, ext.y);
        }
        let ext = lhs.extended_gcd(&rhs);
        (ext.gcd, ext.x, ext.y)
      };
      let (ug, ux, uy) = bezout_oracle(a, b);
      assert_eq!(int::$uint::gcd(x, y), ug as $uint);
      let max_u = (1u128 << bits) - 1;
      let exact_ulcm = if a == 0 || b == 0 {
        0
      } else {
        (a as u128 / ug as u128) * (b as u128)
      };
      assert_eq!(
        int::$uint::checked_lcm_bits(x, y, bits),
        (exact_ulcm <= max_u).then_some(exact_ulcm as $uint)
      );
      assert_eq!(
        int::$uint::extended_gcd(x, y),
        (ug as $uint, ux as $int, uy as $int)
      );
      if bits != 1 {
        assert!(int::$int::fits_bits(ux as $int, bits));
        assert!(int::$int::fits_bits(uy as $int, bits));
      }

      let (a, b) = (bigint::to_signed($a, bits), bigint::to_signed($b, bits));
      let (x, y) = (a as $int, b as $int);
      let signed = |exact: i128| {
        let (value, overflow) = wrapped(exact, bits, true);
        (value as $int, overflow)
      };
      // `/` rounds toward zero.
      assert_eq!(int::$int::midpoint(x, y), ((a + b) / 2) as $int);
      assert_eq!(int::$int::abs_diff(x, y), a.abs_diff(b) as $uint);
      assert_eq!(
        int::$int::checked_ilog(x, y),
        a.checked_ilog(b),
        "log({a}) to the base {b}"
      );
      let (sg, sx, sy) = bezout_oracle(a, b);
      assert_eq!(int::$int::gcd(x, y), sg as $uint);
      let exact_slcm = if a == 0 || b == 0 {
        0
      } else {
        (a.unsigned_abs() / sg as u128) * b.unsigned_abs()
      };
      assert_eq!(
        int::$int::checked_lcm_bits(x, y, bits),
        (exact_slcm <= max_u).then_some(exact_slcm as $uint)
      );
      assert_eq!(
        int::$int::extended_gcd(x, y),
        (sg as $uint, sx as $int, sy as $int)
      );
      assert!(int::$int::fits_bits(sx as $int, bits));
      assert!(int::$int::fits_bits(sy as $int, bits));
      if b == 0 {
        assert_eq!(int::$int::div_rem_bits(x, y, bits), None);
        assert_eq!(int::$int::div_rem_euclid_bits(x, y, bits), None);
        assert_eq!(int::$int::div_floor_bits(x, y, bits), None);
        assert_eq!(int::$int::div_ceil_bits(x, y, bits), None);
        assert_eq!(int::$int::next_multiple_of_bits(x, y, bits), None);
        assert_eq!(int::$int::checked_div_exact_bits(x, y, bits), None);
      } else {
        let (quotient, overflow) = signed(a / b);
        let remainder = (a % b) as $int;
        assert_eq!(
          int::$int::div_rem_bits(x, y, bits),
          Some((quotient, remainder, overflow)),
          "{a} / {b} in {bits} bits"
        );
        let (euclid, euclid_overflow) = signed(a.div_euclid(b));
        assert_eq!(
          int::$int::div_rem_euclid_bits(x, y, bits),
          Some((euclid, a.rem_euclid(b) as $int, euclid_overflow)),
          "{a} / {b} in {bits} bits"
        );
        assert_eq!(
          int::$int::div_floor_bits(x, y, bits),
          Some(signed(bigint::floor_div(a, b)))
        );
        assert_eq!(
          int::$int::div_ceil_bits(x, y, bits),
          Some(signed(bigint::ceil_div(a, b)))
        );
        assert_eq!(
          int::$int::next_multiple_of_bits(x, y, bits),
          Some(signed(bigint::next_multiple(a, b))),
          "the multiple of {b} from {a} in {bits} bits"
        );
        let exact = (remainder == 0 && !overflow).then_some(quotient);
        assert_eq!(int::$int::checked_div_exact_bits(x, y, bits), exact);
      }
    }};
  }

  /// Checks the powers, roots and logarithms of `bits` bits, at most 64, in the unsigned layer
  /// `$uint` and the signed layer `$int`, of the bit pattern `$a` read with each sign, and its next
  /// power of two, against `i128`: every exponent to `2 * bits + 2` and the two largest, and every
  /// degree to `bits + 2` and the largest.
  macro_rules! check_powers_bits {
    ($uint:ident, $int:ident, $a:expr, $bits:expr) => {{
      let bits = $bits;
      let exps = (0..=2 * bits + 2).chain([u32::MAX - 1, u32::MAX]);
      let degrees = (1..=bits + 2).chain([u32::MAX]);

      let a = $a as i128;
      let x = a as $uint;
      let (min, max) = range(bits, false);
      for exp in exps.clone() {
        let (power, overflow) = bigint::pow_wrapped(a, exp, bits, min, max);
        assert_eq!(
          int::$uint::overflowing_pow_bits(x, exp, bits),
          (power as $uint, overflow),
          "{a}^{exp} in {bits} bits"
        );
      }
      assert_eq!(int::$uint::checked_isqrt(x), Some(a.isqrt() as $uint));
      assert_eq!(int::$uint::checked_nth_root(x, 0), None);
      for n in degrees.clone() {
        let root = bigint::nth_root(a, n) as $uint;
        assert_eq!(
          int::$uint::checked_nth_root(x, n),
          Some(root),
          "the root {n} of {a}"
        );
      }
      assert_eq!(int::$uint::checked_ilog2(x), a.checked_ilog2());
      assert_eq!(int::$uint::checked_ilog10(x), a.checked_ilog10());
      let power = a.unsigned_abs().next_power_of_two();
      let expected = if power <= max as u128 {
        (power as $uint, false)
      } else {
        (0, true)
      };
      assert_eq!(
        int::$uint::next_power_of_two_bits(x, bits),
        expected,
        "{a} in {bits} bits"
      );

      let a = bigint::to_signed($a, bits);
      let x = a as $int;
      let (min, max) = range(bits, true);
      for exp in exps {
        let (power, overflow) = bigint::pow_wrapped(a, exp, bits, min, max);
        assert_eq!(
          int::$int::overflowing_pow_bits(x, exp, bits),
          (power as $int, overflow),
          "{a}^{exp} in {bits} bits"
        );
      }
      assert_eq!(
        int::$int::checked_isqrt(x),
        (a >= 0).then(|| a.isqrt() as $int)
      );
      assert_eq!(int::$int::checked_nth_root(x, 0), None);
      for n in degrees {
        let root = (a >= 0 || n % 2 == 1).then(|| bigint::nth_root(a, n) as $int);
        assert_eq!(
          int::$int::checked_nth_root(x, n),
          root,
          "the root {n} of {a}"
        );
      }
      assert_eq!(int::$int::checked_ilog2(x), a.checked_ilog2());
      assert_eq!(int::$int::checked_ilog10(x), a.checked_ilog10());
    }};
  }

  /// Checks the division, the powers, the roots and the logarithms of each width of `$widths` in
  /// the layers `$uint` and `$int`, as `check_native!` checks the arithmetic: every value of up to
  /// `$every` bits against every other, and otherwise the structured operands of the width against
  /// each other. Under Miri, only every 61st left operand and the patterns of the ends.
  macro_rules! check_native_division {
    ($uint:ident, $int:ident, $widths:expr, $every:expr) => {{
      let step = if cfg!(miri) { 61 } else { 1 };
      for bits in $widths {
        let lefts: Vec<u128> = if bits <= $every {
          (0..1u128 << bits).collect()
        } else {
          bigint::structured_patterns(bits)
        };
        let rights: Vec<u128> = if bits <= $every {
          lefts.clone()
        } else {
          bigint::structured_patterns(bits)
        };
        let lefts = bigint::with_ends(lefts.into_iter().step_by(step), end_patterns(bits));
        for &a in &lefts {
          check_powers_bits!($uint, $int, a, bits);
          for &b in &rights {
            check_division_bits!($uint, $int, a, b, bits);
          }
        }
      }
    }};
  }

  #[test]
  fn u8_and_i8_divide_as_wider_integers() {
    check_native_division!(u8, i8, 0..=8, 8);
  }

  #[test]
  fn u16_and_i16_divide_as_wider_integers() {
    let widths: Vec<u32> = if cfg!(miri) {
      vec![9, 16]
    } else {
      (9..=16).collect()
    };
    check_native_division!(u16, i16, widths, 8);
  }

  #[test]
  fn u32_to_i64_divide_as_wider_integers() {
    check_native_division!(u32, i32, [0, 1, 2, 16, 31, 32], 0);
    check_native_division!(u64, i64, [0, 1, 2, 32, 63, 64], 0);
  }

  /// The division, the powers, the roots and the logarithms of the structured operands of 128 bits
  /// and of a few narrower widths in `u128` and `i128`, against `num-bigint`.
  #[test]
  #[cfg_attr(
    all(miri, target_pointer_width = "32"),
    ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
  )]
  fn u128_and_i128_divide_as_big_integers() {
    for bits in [0, 1, 2, 64, 65, 127, 128] {
      for signed in [false, true] {
        let (min, max) = (bigint::min(bits, signed), bigint::max(bits, signed));
        let mut patterns = bigint::structured_patterns(bits).into_iter().cycle();
        let samples = bigint::arithmetic_samples(bits, 64, &min, &max, || {
          BigInt::from(patterns.next().expect("a pattern"))
        });
        // `exact` wrapped to the width, and whether it is outside the range.
        let wrap = |exact: &BigInt| {
          (
            bigint::wrap(exact, bits, &min),
            *exact < min || max < *exact,
          )
        };
        let ten = BigInt::from(10u8);
        for a in &samples {
          let exps = [
            0,
            1,
            2,
            3,
            bits.saturating_sub(1),
            bits,
            bits + 1,
            2 * bits + 1,
          ];
          let mut powers = exps
            .into_iter()
            .chain([u32::MAX - 1, u32::MAX])
            .map(|exp| bigint::pow_bits(a, exp, bits, &min, &max));
          let negative = *a < BigInt::ZERO;
          let roots: Vec<Option<BigInt>> = [0, 1, 2, 3, 7, bits + 1, u32::MAX]
            .into_iter()
            .map(|n| (n > 0 && (!negative || n % 2 == 1)).then(|| a.nth_root(n)))
            .collect();
          let logs = (bigint::ilog(a, &BigInt::from(2u8)), bigint::ilog(a, &ten));
          let exps = exps.into_iter().chain([u32::MAX - 1, u32::MAX]);
          let degrees = [0, 1, 2, 3, 7, bits + 1, u32::MAX];
          if signed {
            let x = i128::try_from(a).expect("in range");
            let big = |(value, flag): (i128, bool)| (BigInt::from(value), flag);
            for exp in exps {
              assert_eq!(
                big(int::i128::overflowing_pow_bits(x, exp, bits)),
                powers.next().expect("a power"),
                "{a}^{exp}"
              );
            }
            assert_eq!(
              int::i128::checked_isqrt(x).map(BigInt::from),
              (!negative).then(|| a.sqrt())
            );
            for (n, root) in degrees.into_iter().zip(&roots) {
              assert_eq!(
                int::i128::checked_nth_root(x, n).map(BigInt::from),
                *root,
                "the root {n} of {a}"
              );
            }
            assert_eq!(
              (int::i128::checked_ilog2(x), int::i128::checked_ilog10(x)),
              logs
            );
          } else {
            let x = u128::try_from(a).expect("in range");
            let big = |(value, flag): (u128, bool)| (BigInt::from(value), flag);
            for exp in exps {
              assert_eq!(
                big(int::u128::overflowing_pow_bits(x, exp, bits)),
                powers.next().expect("a power"),
                "{a}^{exp}"
              );
            }
            assert_eq!(
              int::u128::checked_isqrt(x).map(BigInt::from),
              Some(a.sqrt())
            );
            for (n, root) in degrees.into_iter().zip(&roots) {
              assert_eq!(
                int::u128::checked_nth_root(x, n).map(BigInt::from),
                *root,
                "the root {n} of {a}"
              );
            }
            assert_eq!(
              (int::u128::checked_ilog2(x), int::u128::checked_ilog10(x)),
              logs
            );
            let power = bigint::next_power_of_two(a);
            assert_eq!(
              big(int::u128::next_power_of_two_bits(x, bits)),
              wrap(&power),
              "{a}"
            );
          }
          for b in &samples {
            let zero = BigInt::ZERO;
            let division = (*b != zero).then(|| {
              let (quotient, remainder) = (a / b, a % b);
              let (euclid_quotient, euclid_remainder) = bigint::div_rem_euclid(a, b);
              let exact =
                (remainder == zero && min <= quotient && quotient <= max).then(|| quotient.clone());
              (
                (wrap(&quotient), remainder),
                (wrap(&euclid_quotient), euclid_remainder),
                wrap(&bigint::div_floor(a, b)),
                wrap(&bigint::div_ceil(a, b)),
                wrap(&bigint::next_multiple_of(a, b)),
                exact,
              )
            });
            let midpoint = (a + b) / 2u8;
            let difference = if a < b { b - a } else { a - b };
            let log = bigint::ilog(a, b);
            macro_rules! compare {
              ($layer:ident, $ty:ty) => {{
                let (x, y) = (
                  <$ty>::try_from(a).expect("in range"),
                  <$ty>::try_from(b).expect("in range"),
                );
                let big = |(value, flag): ($ty, bool)| (BigInt::from(value), flag);
                assert_eq!(BigInt::from(int::$layer::midpoint(x, y)), midpoint);
                assert_eq!(BigInt::from(int::$layer::abs_diff(x, y)), difference);
                assert_eq!(
                  int::$layer::checked_ilog(x, y),
                  log,
                  "log({a}) to the base {b}"
                );
                let computed = (*b != zero).then(|| {
                  let (quotient, remainder, overflow) =
                    int::$layer::div_rem_bits(x, y, bits).expect("a divisor");
                  let (euclid, euclid_remainder, euclid_overflow) =
                    int::$layer::div_rem_euclid_bits(x, y, bits).expect("a divisor");
                  (
                    ((BigInt::from(quotient), overflow), BigInt::from(remainder)),
                    (
                      (BigInt::from(euclid), euclid_overflow),
                      BigInt::from(euclid_remainder),
                    ),
                    big(int::$layer::div_floor_bits(x, y, bits).expect("a divisor")),
                    big(int::$layer::div_ceil_bits(x, y, bits).expect("a divisor")),
                    big(int::$layer::next_multiple_of_bits(x, y, bits).expect("a divisor")),
                    int::$layer::checked_div_exact_bits(x, y, bits).map(BigInt::from),
                  )
                });
                assert_eq!(computed, division, "{a} / {b} in {bits} bits");
                if *b == zero {
                  assert_eq!(int::$layer::div_rem_bits(x, y, bits), None);
                }
              }};
            }
            if signed {
              compare!(i128, i128);
            } else {
              compare!(u128, u128);
              assert_eq!(
                int::u128::is_multiple_of(
                  u128::try_from(a).expect("in range"),
                  u128::try_from(b).expect("in range")
                ),
                if *b == zero {
                  *a == zero
                } else {
                  a % b == zero
                }
              );
            }
          }
        }
      }
    }
  }
}

/// The bit operations of a width in the native layers against the bit model, with the pattern of
/// each width held in a `u128` and read unsigned and in two's complement: every pattern of every
/// width of `u8` and `i8` and of the narrow widths of `u16` and `i16`, the patterns of 9 to 16
/// bits of `u16` and `i16` at a stride, and the structured patterns of a few widths of the wider
/// types, at the amounts of `bigint::bit_amounts`, and in an optimized build at every amount up to
/// the width and two beyond. Under Miri, four widths of each type, at the patterns of the ends.
mod bits {
  use std::{vec, vec::Vec};

  use crate::{
    bigint::{self, model},
    int,
  };

  /// The amounts of the shifts and the rotations, and the bit indexes, at which the bit operations
  /// of `width` bits in a native integer of `native_bits` bits are checked: those of
  /// `bigint::bit_amounts`, and in an optimized build every amount up to `width + 2`.
  fn amounts(native_bits: u32, width: u32) -> Vec<u32> {
    let mut amounts = bigint::bit_amounts(native_bits, width);
    if bigint::tier().is_full() {
      amounts.extend(0..=width + 2);
      amounts.sort_unstable();
      amounts.dedup();
    }
    amounts
  }

  /// The patterns of `width` bits, at most 128, that every tier checks: zero, every bit, one, the
  /// top bit, the top two bits, alternating bits, and the limits of the two's complement range
  /// with the patterns next to them.
  pub(super) fn ends(width: u32) -> Vec<u128> {
    let mut ends: Vec<u128> = model::few_patterns(width, 128)
      .iter()
      .map(|pattern| model::to_u128(pattern))
      .collect();
    if width > 0 {
      let (max, min) = (u128::MAX >> (128 - width), 1u128 << (width - 1));
      ends.extend(
        [1, max - 1, min - 1, min + 1]
          .into_iter()
          .filter(|&pattern| pattern <= max),
      );
    }
    ends.sort_unstable();
    ends.dedup();
    ends
  }

  /// The patterns of `width` bits in `u8` or `u16`: every pattern of up to 8 bits, or of up to 12
  /// in an optimized build, and above that every 127th, or every 61st in an optimized build, with
  /// the [`ends`]. Under Miri, the ends alone.
  pub(super) fn narrow_patterns(width: u32) -> Vec<u128> {
    let tier = bigint::tier();
    if tier.is_miri() {
      return ends(width);
    }
    let (every, stride) = if tier.is_full() { (12, 61) } else { (8, 127) };
    let step = if width <= every { 1 } else { stride };
    bigint::with_ends((0..1u128 << width).step_by(step), ends(width))
  }

  /// The patterns of `width` bits in a wider type: the structured patterns of the width with the
  /// [`ends`], or under Miri the ends alone.
  fn wide_patterns(width: u32) -> Vec<u128> {
    if bigint::tier().is_miri() {
      ends(width)
    } else {
      bigint::with_ends(bigint::structured_patterns(width), ends(width))
    }
  }

  /// The widths at which a wider type of `bits` bits is checked: 0, 1, `bits / 2`, `bits - 1` and
  /// `bits`, or under Miri 0, 1, `bits - 1` and `bits`.
  fn wide_widths(bits: u32) -> Vec<u32> {
    if bigint::tier().is_miri() {
      vec![0, 1, bits - 1, bits]
    } else {
      vec![0, 1, bits / 2, bits - 1, bits]
    }
  }

  /// Checks every function of a width of the native layer `$layer` against the bit model on `$p`,
  /// a pattern of the width, which `$read` reads as an integer of the layer, in two's complement
  /// if `$signed`: the queries, the reversal and `$cast`, the cast to the other sign, whose result
  /// `$other` reads; at each amount of `$amounts` the rotations, the shifts and the bit at that
  /// index, read, set and cleared; and the operations on two values with `$q`, a pattern of the
  /// same width.
  macro_rules! check_layer {
    (
      $layer:ident, $signed:literal, $read:expr, $cast:ident, $other:expr;
      $p:expr, $q:expr, $amounts:expr
    ) => {{
      let (p, q, amounts): (&[bool], &[bool], &[u32]) = ($p, $q, $amounts);
      let (read, other) = ($read, $other);
      let width = model::width(p);
      let (x, y) = (read(p), read(q));
      let text = || model::text(p);
      let pair = || (model::text(p), model::text(q));
      assert_eq!(
        int::$layer::and(x, y),
        read(&model::and(p, q)),
        "{:?}",
        pair()
      );
      assert_eq!(
        int::$layer::or(x, y),
        read(&model::or(p, q)),
        "{:?}",
        pair()
      );
      assert_eq!(
        int::$layer::xor(x, y),
        read(&model::xor(p, q)),
        "{:?}",
        pair()
      );
      assert_eq!(
        int::$layer::not_bits(x, width),
        read(&model::not(p)),
        "!{}",
        text()
      );
      assert_eq!(
        int::$layer::count_ones_bits(x, width),
        model::count_ones(p),
        "{}",
        text()
      );
      assert_eq!(
        [
          int::$layer::leading_zeros_bits(x, width),
          int::$layer::trailing_zeros_bits(x, width),
          int::$layer::leading_ones_bits(x, width),
          int::$layer::trailing_ones_bits(x, width),
        ],
        [
          model::leading_zeros(p),
          model::trailing_zeros(p),
          model::leading_ones(p),
          model::trailing_ones(p),
        ],
        "{}",
        text()
      );
      let (highest, lowest) = (model::highest_one(p), model::lowest_one(p));
      assert_eq!(
        (
          int::$layer::highest_one_bits(x, width),
          int::$layer::lowest_one(x)
        ),
        (highest, lowest),
        "{}",
        text()
      );
      assert_eq!(
        (
          int::$layer::isolate_highest_one_bits(x, width),
          int::$layer::isolate_lowest_one_bits(x, width)
        ),
        (
          read(&model::only(width, highest)),
          read(&model::only(width, lowest))
        ),
        "{}",
        text()
      );
      assert_eq!(
        int::$layer::reverse_bits_bits(x, width),
        read(&model::reverse(p)),
        "{}",
        text()
      );
      assert_eq!(int::$layer::$cast(x, width), other(p), "{}", text());
      for &n in amounts {
        assert_eq!(
          (
            int::$layer::rotate_left_bits(x, n, width),
            int::$layer::rotate_right_bits(x, n, width)
          ),
          (
            read(&model::rotate_left(p, n)),
            read(&model::rotate_right(p, n))
          ),
          "{} rotated by {n}",
          text()
        );
        let (left, left_overflow) = model::overflowing_shl(p, n);
        let (right, right_overflow) = model::overflowing_shr(p, n, $signed);
        assert_eq!(
          (
            int::$layer::overflowing_shl_bits(x, n, width),
            int::$layer::overflowing_shr_bits(x, n, width)
          ),
          ((read(&left), left_overflow), (read(&right), right_overflow)),
          "{} shifted by {n}",
          text()
        );
        assert_eq!(
          (
            int::$layer::unbounded_shl_bits(x, n, width),
            int::$layer::unbounded_shr_bits(x, n, width)
          ),
          (read(&model::shl(p, n)), read(&model::shr(p, n, $signed))),
          "{} shifted by {n}",
          text()
        );
        assert_eq!(
          (
            int::$layer::shl_exact_bits(x, n, width),
            int::$layer::shr_exact_bits(x, n, width)
          ),
          (
            model::shl_exact(p, n, $signed).map(|shifted| read(&shifted)),
            model::shr_exact(p, n, $signed).map(|shifted| read(&shifted))
          ),
          "{} shifted exactly by {n}",
          text()
        );
        assert_eq!(
          int::$layer::bit(x, n, width),
          model::bit(p, n),
          "bit {n} of {}",
          text()
        );
        for set in [false, true] {
          assert_eq!(
            int::$layer::with_bit(x, n, set, width),
            model::with_bit(p, n, set).map(|changed| read(&changed)),
            "bit {n} of {} set to {set}",
            text()
          );
        }
      }
    }};
  }

  /// Checks the native layers `$uint` and `$int` against the bit model at each width of `$widths`
  /// and each pattern that `$patterns` gives for it, read unsigned and in two's complement, with
  /// the next pattern as the second operand.
  macro_rules! check_native {
    ($uint:ident, $int:ident, $widths:expr, $patterns:expr) => {{
      for width in $widths {
        let patterns: Vec<u128> = $patterns(width);
        let amounts = amounts($uint::BITS, width);
        for (k, &a) in patterns.iter().enumerate() {
          let b = patterns[(k + 1) % patterns.len()];
          let (p, q) = (model::of_u128(a, width), model::of_u128(b, width));
          check_layer!(
            $uint, false, |p: &[bool]| model::to_u128(p) as $uint, cast_signed_bits,
            |p: &[bool]| model::to_i128(p) as $int;
            &p, &q, &amounts
          );
          check_layer!(
            $int, true, |p: &[bool]| model::to_i128(p) as $int, cast_unsigned_bits,
            |p: &[bool]| model::to_u128(p) as $uint;
            &p, &q, &amounts
          );
        }
      }
    }};
  }

  #[test]
  fn u8_and_i8_match_the_bit_model() {
    let widths: Vec<u32> = if bigint::tier().is_miri() {
      vec![0, 1, 7, 8]
    } else {
      (0..=8).collect()
    };
    check_native!(u8, i8, widths, narrow_patterns);
  }

  #[test]
  fn u16_and_i16_match_the_bit_model() {
    let widths: Vec<u32> = if bigint::tier().is_miri() {
      vec![0, 1, 15, 16]
    } else {
      [0, 1, 7, 8].into_iter().chain(9..=16).collect()
    };
    check_native!(u16, i16, widths, narrow_patterns);
  }

  #[test]
  fn u32_to_i128_match_the_bit_model() {
    check_native!(u32, i32, wide_widths(32), wide_patterns);
    check_native!(u64, i64, wide_widths(64), wide_patterns);
    check_native!(u128, i128, wide_widths(128), wide_patterns);
  }

  /// Checks the saturating casts between the signs of the native layers `$uint` and `$int` at each
  /// width of `$widths` and each pattern that `$patterns` gives for it, read unsigned and in two's
  /// complement, against the steps that each replaces and against the bit model. The steps are
  /// the cast of the value, or with its top bit set, for the signed target, the cast of the
  /// complement of that bit, and for the unsigned one that of the value with every bit shifted
  /// out; the model gives the pattern read with the other sign, or every bit below the top one and
  /// zero.
  macro_rules! check_saturating_casts {
    ($uint:ident, $int:ident, $widths:expr, $patterns:expr) => {{
      for width in $widths {
        let patterns: Vec<u128> = $patterns(width);
        let top = width.wrapping_sub(1);
        for &a in &patterns {
          let p = model::of_u128(a, width);
          let (x, y) = (model::to_u128(&p) as $uint, model::to_i128(&p) as $int);
          let signed_steps = if int::$uint::bit(x, top, width) {
            let highest = int::$uint::isolate_highest_one_bits(x, width);
            int::$uint::cast_signed_bits(int::$uint::not_bits(highest, width), width)
          } else {
            int::$uint::cast_signed_bits(x, width)
          };
          let unsigned_steps = if int::$int::bit(y, top, width) {
            int::$int::cast_unsigned_bits(int::$int::unbounded_shl_bits(y, width, width), width)
          } else {
            int::$int::cast_unsigned_bits(y, width)
          };
          let (signed, unsigned) = if model::sign(&p) {
            (
              model::pattern(width, |i| i + 1 < width),
              model::pattern(width, |_| false),
            )
          } else {
            (p.clone(), p.clone())
          };
          assert_eq!(
            [
              int::$uint::saturating_cast_signed_bits(x, width),
              signed_steps
            ],
            [model::to_i128(&signed) as $int; 2],
            "{}",
            model::text(&p)
          );
          assert_eq!(
            [
              int::$int::saturating_cast_unsigned_bits(y, width),
              unsigned_steps
            ],
            [model::to_u128(&unsigned) as $uint; 2],
            "{}",
            model::text(&p)
          );
        }
      }
    }};
  }

  /// The saturating casts between the signs of every native layer against the steps that they
  /// replace and the bit model, at the widths and the patterns of the tests above, zero bits and
  /// one bit among them.
  #[test]
  fn saturating_casts_match_their_steps() {
    let miri = bigint::tier().is_miri();
    let widths: Vec<u32> = if miri {
      vec![0, 1, 7, 8]
    } else {
      (0..=8).collect()
    };
    check_saturating_casts!(u8, i8, widths, narrow_patterns);
    let widths: Vec<u32> = if miri {
      vec![0, 1, 15, 16]
    } else {
      [0, 1, 7, 8].into_iter().chain(9..=16).collect()
    };
    check_saturating_casts!(u16, i16, widths, narrow_patterns);
    check_saturating_casts!(u32, i32, wide_widths(32), wide_patterns);
    check_saturating_casts!(u64, i64, wide_widths(64), wide_patterns);
    check_saturating_casts!(u128, i128, wide_widths(128), wide_patterns);
  }
}

/// The parsers of the native layers, at the texts of `bigint::parse_texts` and next to the limits,
/// in the radixes of `bigint::parse_radixes`: at the full width of each native integer against its
/// own `from_str_radix`, and at narrower widths against `bigint::parse`, the model of the native
/// parser at the width. Under Miri, every full width, and two narrower widths of `u8` and `i8`.
mod text {
  use std::{string::String, vec, vec::Vec};

  use num_bigint::BigInt;

  use crate::{bigint, int};

  /// Checks the parsers of the native layers `$uint` and `$int`: at their full width against
  /// their `from_str_radix`, and at each width of `$widths` against the model.
  macro_rules! check_native {
    ($uint:ident, $int:ident, $widths:expr) => {{
      let texts = bigint::parse_texts();
      let widths: &[u32] = $widths;
      for &radix in bigint::parse_radixes() {
        let bits = $uint::BITS;
        for text in texts.iter().chain(&bigint::limit_texts(bits, false, radix)) {
          let src = core::str::from_utf8(text).expect("ASCII");
          assert_eq!(
            int::$uint::from_str_radix_bits(text, radix, bits),
            $uint::from_str_radix(src, radix),
            "{src} in radix {radix}"
          );
        }
        for text in texts.iter().chain(&bigint::limit_texts(bits, true, radix)) {
          let src = core::str::from_utf8(text).expect("ASCII");
          assert_eq!(
            int::$int::from_str_radix_bits(text, radix, bits),
            $int::from_str_radix(src, radix),
            "{src} in radix {radix}"
          );
        }
        for &width in widths {
          for text in texts
            .iter()
            .chain(&bigint::limit_texts(width, false, radix))
          {
            assert_eq!(
              int::$uint::from_str_radix_bits(text, radix, width)
                .map(|value| value as i128)
                .map_err(|error| *error.kind()),
              bigint::parse(text, radix, width, false),
              "{} in radix {radix} at {width} bits",
              String::from_utf8_lossy(text)
            );
          }
          for text in texts.iter().chain(&bigint::limit_texts(width, true, radix)) {
            assert_eq!(
              int::$int::from_str_radix_bits(text, radix, width)
                .map(|value| value as i128)
                .map_err(|error| *error.kind()),
              bigint::parse(text, radix, width, true),
              "{} in radix {radix} at {width} bits",
              String::from_utf8_lossy(text)
            );
          }
        }
      }
    }};
  }

  /// The widths below the full width of a native integer at which its parser is checked against
  /// the model: zero, one, and those of 2, 7, 9, 15, 33, 63, 65 and 127 bits that the integer is
  /// the narrowest to hold; under Miri, `miri`.
  fn narrow_widths(widths: &[u32], miri: &[u32]) -> Vec<u32> {
    if bigint::tier().is_miri() {
      miri.to_vec()
    } else {
      [0, 1].iter().chain(widths).copied().collect()
    }
  }

  #[test]
  fn u8_and_i8_match_the_native_parser() {
    check_native!(u8, i8, &narrow_widths(&[2, 7], &[0, 7]));
  }

  #[test]
  fn u16_to_i128_match_the_native_parser() {
    check_native!(u16, i16, &narrow_widths(&[9, 15], &[]));
    check_native!(u32, i32, &narrow_widths(&[], &[]));
    check_native!(u64, i64, &narrow_widths(&[33, 63], &[]));
    check_native!(u128, i128, &narrow_widths(&[65, 127], &[]));
  }

  /// The divisors at which the division of a native integer by a chunk is checked.
  const CHUNK_DIVISORS: [u64; 7] = [1, 2, 3, 10, 256, (1 << 32) + 1, u64::MAX];

  /// Checks the digit functions of the native layer `$uint` at its full width and at each width of
  /// 0, 1, 7 and 9 bits that it holds, at the values of `bigint::structured_patterns` of the
  /// width: `div_rem_chunk` and `checked_mul_add_chunk` against `u128` and `num-bigint`,
  /// and `checked_read_digits` against the model at every sequence of the digits 0, 1,
  /// `radix - 1`, `radix` and 255 in the radixes 2 and 10, and 0, 1 and 255 in the radix 256, of
  /// up to `bigint::digit_sequence_len()` digits, in both orders.
  macro_rules! check_native_digits {
    ($uint:ident) => {{
      let mut widths: Vec<u32> = [0, 1, 7, 9]
        .into_iter()
        .filter(|&width| width < $uint::BITS)
        .collect();
      widths.push($uint::BITS);
      for &width in &widths {
        let max = BigInt::from(1) << width;
        for value in bigint::structured_patterns(width) {
          let x = value as $uint;
          for divisor in CHUNK_DIVISORS {
            let (quotient, remainder) = int::$uint::div_rem_chunk(x, divisor);
            let divisor = u128::from(divisor);
            assert_eq!(
              (quotient as u128, u128::from(remainder)),
              (value / divisor, value % divisor),
              "{value} by {divisor}"
            );
          }
          for (factor, addend) in [(0, 0), (0, 1), (1, 0), (10, 9), (u64::MAX, u64::MAX)] {
            let exact = BigInt::from(value) * factor + addend;
            let expected = (exact < max).then(|| u128::try_from(exact).expect("in range"));
            assert_eq!(
              int::$uint::checked_mul_add_chunk(x, factor, addend, width).map(u128::from),
              expected,
              "{value} * {factor} + {addend} at {width} bits"
            );
          }
        }
        for radix in [2u32, 10, 256] {
          let set: Vec<u8> = if radix == 256 {
            vec![0, 1, 255]
          } else {
            vec![0, 1, radix as u8 - 1, radix as u8, 255]
          };
          for digits in bigint::digit_sequences(&set, bigint::digit_sequence_len()) {
            for big_endian in [false, true] {
              let expected = bigint::digits_value(&digits, big_endian, radix.into())
                .filter(|value| *value < max);
              assert_eq!(
                int::$uint::checked_read_digits(&digits, big_endian, radix, width)
                  .map(BigInt::from),
                expected,
                "{digits:?} in radix {radix}, big-endian {big_endian}, at {width} bits"
              );
            }
          }
        }
      }
    }};
  }

  /// The digit functions of the native layers: the division and the multiply-add by a chunk
  /// against `u128`, and the reader of digits against the model, which reads the radix 256 that
  /// a `u8` does not hold, at every native width and at narrower ones.
  #[test]
  fn native_digits_match_u128() {
    check_native_digits!(u8);
    check_native_digits!(u16);
    check_native_digits!(u32);
    check_native_digits!(u64);
    check_native_digits!(u128);
  }
}

/// The byte functions of the native layers: at the full width of each native integer against its
/// own byte methods, and at narrower widths, of whole bytes and others, and at the full width
/// against the bit model, at the slices of `bigint::byte_slices`.
mod bytes {
  use std::{vec, vec::Vec};

  use super::bits::{ends, narrow_patterns};
  use crate::{
    bigint::{self, Tier, model},
    int,
  };

  /// The patterns of the full width of a native integer of `bits` bits at which its layers are
  /// compared with its byte methods: every pattern of 8 bits, every 7th pattern of 16 bits in an
  /// optimized build and every 61st in an unoptimized one, and the structured patterns of a wider
  /// width, each with the patterns of [`ends`]; under Miri, the ends alone.
  fn full_patterns(bits: u32) -> Vec<u128> {
    let tier = bigint::tier();
    match bits {
      _ if tier.is_miri() => ends(bits),
      8 => (0..1 << 8).collect(),
      16 => {
        let step = if tier.is_full() { 7 } else { 61 };
        bigint::with_ends((0..1 << 16).step_by(step), ends(bits))
      }
      _ => bigint::with_ends(bigint::structured_patterns(bits), ends(bits)),
    }
  }

  /// The patterns of `width` bits at which a native layer is checked against the bit model: those
  /// of [`narrow_patterns`] up to 8 bits, and above them the structured patterns with the
  /// [`ends`] in an optimized build, and the ends alone otherwise.
  fn model_patterns(width: u32) -> Vec<u128> {
    match bigint::tier() {
      _ if width <= 8 => narrow_patterns(width),
      Tier::Full => bigint::with_ends(bigint::structured_patterns(width), ends(width)),
      _ => ends(width),
    }
  }

  /// Checks the byte functions of the native layer `$layer` on `$p`, a pattern of a width, which
  /// `$read` reads as an integer of the layer, in two's complement if `$signed`, against the bit
  /// model: the writer at no bytes, one, the bytes of the width and those of the native integer,
  /// in both orders, the byte at each index, the readers at each slice of `bigint::byte_slices`,
  /// least significant byte first and reversed, and at a width of whole bytes the reversal of the
  /// bytes. Wherever the checked reader returns a value, the wrapping reader returns it too.
  macro_rules! check_layer {
    ($layer:ident, $signed:literal, $read:expr; $p:expr) => {{
      let p: &[bool] = $p;
      let read = $read;
      let width = model::width(p);
      let text = || model::text(p);
      let x = read(p);
      let size = size_of::<$layer>();
      let storage = model::le_bytes(p, size, $signed);
      let mut lengths = vec![0, 1, (width as usize).div_ceil(8), size];
      lengths.sort_unstable();
      lengths.dedup();
      for len in lengths {
        let (mut little, mut big) = (vec![0; len], vec![0; len]);
        int::$layer::write_bytes(x, &mut little, false);
        int::$layer::write_bytes(x, &mut big, true);
        let low = storage[..len].to_vec();
        let reversed: Vec<u8> = low.iter().rev().copied().collect();
        assert_eq!((little, big), (low, reversed), "{} in {len} bytes", text());
      }
      for (index, &byte) in storage.iter().enumerate() {
        assert_eq!(
          int::$layer::byte_at(x, index),
          byte,
          "byte {index} of {}",
          text()
        );
      }
      for slice in bigint::byte_slices(p, $signed) {
        let q = model::of_le_bytes(&slice);
        let checked = model::fit(&q, width, $signed).map(|r| read(&r));
        let wrapped = read(&model::wrap(&q, width, $signed));
        let reversed: Vec<u8> = slice.iter().rev().copied().collect();
        let reads = [
          (
            int::$layer::checked_read_bytes(&slice, false, width),
            int::$layer::wrapping_read_bytes(&slice, false, width),
          ),
          (
            int::$layer::checked_read_bytes(&reversed, true, width),
            int::$layer::wrapping_read_bytes(&reversed, true, width),
          ),
        ];
        assert_eq!(reads, [(checked, wrapped); 2], "{slice:x?} at {width} bits");
        for (checked, wrapped) in reads {
          if let Some(value) = checked {
            assert_eq!(wrapped, value, "{slice:x?} at {width} bits");
          }
        }
      }
      if width % 8 == 0 {
        assert_eq!(
          int::$layer::swap_bytes_bits(x, width),
          read(&model::swap_bytes(p)),
          "{}",
          text()
        );
      }
    }};
  }

  /// Checks the native layers `$uint` and `$int` at each width of `$widths`, at each pattern of
  /// [`model_patterns`], read unsigned and in two's complement, against the bit model.
  macro_rules! check_widths {
    ($uint:ident, $int:ident, $widths:expr) => {{
      let widths: Vec<u32> = $widths;
      for width in widths {
        for a in model_patterns(width) {
          let p = model::of_u128(a, width);
          check_layer!($uint, false, |p: &[bool]| model::to_u128(p) as $uint; &p);
          check_layer!($int, true, |p: &[bool]| model::to_i128(p) as $int; &p);
        }
      }
    }};
  }

  /// Checks the native layers `$uint` and `$int` at their full width, at each pattern of
  /// [`full_patterns`], against the byte methods of the native integers: the writer gives
  /// `to_le_bytes` and `to_be_bytes`, the byte at an index is that of `to_le_bytes`, the readers
  /// give the value of those arrays, and the reversal of the bytes is `swap_bytes`.
  macro_rules! check_full_width {
    ($uint:ident, $int:ident) => {{
      let bits = $uint::BITS;
      for pattern in full_patterns(bits) {
        let x = pattern as $uint;
        let y = x.cast_signed();
        let (le, be) = (x.to_le_bytes(), x.to_be_bytes());
        let (mut little, mut big) = ([0; size_of::<$uint>()], [0; size_of::<$uint>()]);
        int::$uint::write_bytes(x, &mut little, false);
        int::$uint::write_bytes(x, &mut big, true);
        assert_eq!((little, big), (le, be), "{x}");
        int::$int::write_bytes(y, &mut little, false);
        int::$int::write_bytes(y, &mut big, true);
        assert_eq!((little, big), (y.to_le_bytes(), y.to_be_bytes()), "{y}");
        for (index, byte) in le.into_iter().enumerate() {
          assert_eq!(
            (int::$uint::byte_at(x, index), int::$int::byte_at(y, index)),
            (byte, byte),
            "byte {index} of {x}"
          );
        }
        assert_eq!(
          (
            int::$uint::checked_read_bytes(&le, false, bits),
            int::$uint::checked_read_bytes(&be, true, bits),
            int::$uint::wrapping_read_bytes(&le, false, bits),
            int::$uint::wrapping_read_bytes(&be, true, bits),
          ),
          (Some(x), Some(x), x, x),
          "{x}"
        );
        assert_eq!(
          (
            int::$int::checked_read_bytes(&le, false, bits),
            int::$int::checked_read_bytes(&be, true, bits),
            int::$int::wrapping_read_bytes(&le, false, bits),
            int::$int::wrapping_read_bytes(&be, true, bits),
          ),
          (Some(y), Some(y), y, y),
          "{y}"
        );
        assert_eq!(
          (
            int::$uint::swap_bytes_bits(x, bits),
            int::$int::swap_bytes_bits(y, bits)
          ),
          (x.swap_bytes(), y.swap_bytes()),
          "{x}"
        );
      }
    }};
  }

  #[test]
  fn u8_and_i8_match_the_native_byte_methods() {
    check_full_width!(u8, i8);
    let widths = if bigint::tier().is_miri() {
      vec![1, 8]
    } else {
      vec![0, 1, 7, 8]
    };
    check_widths!(u8, i8, widths);
  }

  #[test]
  fn u16_to_i128_match_the_native_byte_methods() {
    check_full_width!(u16, i16);
    check_full_width!(u32, i32);
    check_full_width!(u64, i64);
    check_full_width!(u128, i128);
    // The whole bytes below the full width, and widths of a partial byte.
    if bigint::tier().is_miri() {
      check_widths!(u16, i16, vec![12, 16]);
      check_widths!(u32, i32, vec![24]);
      check_widths!(u64, i64, vec![56]);
      check_widths!(u128, i128, vec![120]);
    } else {
      check_widths!(u16, i16, vec![9, 12, 15, 16]);
      check_widths!(u32, i32, vec![24, 31, 32]);
      check_widths!(u64, i64, vec![40, 48, 56, 63, 64]);
      check_widths!(
        u128,
        i128,
        (9..=15).map(|k| 8 * k).chain([127, 128]).collect()
      );
    }
  }
}

/// The words of the native layers, at the full width of each native integer, read unsigned and in
/// two's complement: the word at each index of the two words of a `u128` and at two beyond them,
/// against the bit model, at every value of 8 bits and at the patterns of the ends of the wider
/// widths; and `from_words` of the sealed storage traits, which gives the value back from its words
/// and reduces it to each narrower width. Under Miri, the ends of 8 bits, at zero bits, one and the
/// full width.
mod words {
  use std::{vec, vec::Vec};

  use super::bits::ends;
  use crate::{
    bigint::{self, model},
    int,
    layout::Token,
    width::{IntCore, UintCore},
  };

  /// Checks the words of the native layers `$uint` and `$int` at the patterns of their full width
  /// of `$patterns`, and `from_words` of their words at every width up to the full one, or under
  /// Miri at zero bits, one and the full width.
  macro_rules! check_words {
    ($uint:ident, $int:ident, $patterns:expr) => {{
      let bits = $uint::BITS;
      let widths: Vec<u32> = if bigint::tier().is_miri() {
        vec![0, 1, bits]
      } else {
        (0..=bits).collect()
      };
      for pattern in $patterns {
        let p = model::of_u128(pattern, bits);
        let (x, y) = (pattern as $uint, pattern as $uint as $int);
        for index in 0..4 {
          assert_eq!(
            (int::$uint::word(x, index), int::$int::word(y, index)),
            (model::word(&p, index, false), model::word(&p, index, true)),
            "word {index} of {x}"
          );
        }
        let unsigned = |index| int::$uint::word(x, index);
        let signed = |index| int::$int::word(y, index);
        for &width in &widths {
          assert_eq!(
            (
              <$uint as UintCore>::from_words(unsigned, width, Token::new()),
              <$int as IntCore>::from_words(signed, width, Token::new()),
            ),
            (
              model::to_u128(&model::wrap(&p, width, false)) as $uint,
              model::to_i128(&model::wrap(&p, width, true)) as $int,
            ),
            "{x} at {width} bits"
          );
        }
      }
    }};
  }

  #[test]
  fn u8_and_i8_words_match_the_bit_model() {
    let patterns: Vec<u128> = if bigint::tier().is_miri() {
      ends(8)
    } else {
      (0..1 << 8).collect()
    };
    check_words!(u8, i8, patterns);
  }

  #[test]
  fn u16_to_i128_words_match_the_bit_model() {
    check_words!(u16, i16, ends(16));
    check_words!(u32, i32, ends(32));
    check_words!(u64, i64, ends(64));
    check_words!(u128, i128, ends(128));
  }
}

/// The readers of slices of limbs of the sealed storage traits for the native integers, which read
/// a slice of limbs of their width as an array of one limb: at the slices of `bigint::limb_slices`
/// of the patterns of the ends of a width, read unsigned and in two's complement, the checked and
/// the wrapping readers give what the readers of bytes give at the bytes of the slice, and the
/// saturating reader the checked value, or the bound of the range that the integer passes. Every
/// width up to the full one in an optimized build, zero bits, one, about half, one less than the
/// full width and the full width in an unoptimized one, and zero bits, one and the full width
/// under Miri.
mod limbs {
  use std::{vec, vec::Vec};

  use super::bits::ends;
  use crate::{
    bigint::{self, model},
    int,
    layout::Token,
    width::{IntCore, UintCore},
  };

  /// The widths at which the readers of a native integer of `bits` bits are checked.
  fn widths(bits: u32) -> Vec<u32> {
    let tier = bigint::tier();
    if tier.is_full() {
      (0..=bits).collect()
    } else if tier.is_miri() {
      vec![0, 1, bits]
    } else {
      vec![0, 1, bits / 2 + 1, bits - 1, bits]
    }
  }

  /// Checks the readers of slices of limbs of `$uint` and `$int`, whose limbs are `$uint`s.
  macro_rules! check_limbs {
    ($uint:ident, $int:ident) => {{
      for width in widths($uint::BITS) {
        for pattern in ends(width) {
          let p = model::of_u128(pattern, width);
          for slice in bigint::limb_slices::<$uint>(&p, false, 1) {
            let bytes = bigint::bytes_of_limbs(&slice);
            let checked = <$uint as UintCore>::checked_read_limbs(&slice, width, Token::new());
            assert_eq!(
              (
                checked,
                <$uint as UintCore>::wrapping_read_limbs(&slice, width, Token::new()),
                <$uint as UintCore>::saturating_read_limbs(&slice, width, Token::new()),
              ),
              (
                <$uint as UintCore>::checked_read_bytes(&bytes, false, width, Token::new()),
                <$uint as UintCore>::wrapping_read_bytes(&bytes, false, width, Token::new()),
                checked.unwrap_or(int::$uint::max_of_bits(width)),
              ),
              "{slice:x?} at {width} bits"
            );
          }
          for slice in bigint::limb_slices::<$uint>(&p, true, 1) {
            let bytes = bigint::bytes_of_limbs(&slice);
            let checked = <$int as IntCore>::checked_read_limbs(&slice, width, Token::new());
            let negative = slice
              .last()
              .is_some_and(|&top| top >> ($uint::BITS - 1) == 1);
            let bound = if negative {
              int::$int::min_of_bits(width)
            } else {
              int::$int::max_of_bits(width)
            };
            assert_eq!(
              (
                checked,
                <$int as IntCore>::wrapping_read_limbs(&slice, width, Token::new()),
                <$int as IntCore>::saturating_read_limbs(&slice, width, Token::new()),
              ),
              (
                <$int as IntCore>::checked_read_bytes(&bytes, false, width, Token::new()),
                <$int as IntCore>::wrapping_read_bytes(&bytes, false, width, Token::new()),
                checked.unwrap_or(bound),
              ),
              "{slice:x?} at {width} bits"
            );
          }
        }
      }
    }};
  }

  #[test]
  fn native_storages_read_slices_of_limbs() {
    check_limbs!(u8, i8);
    check_limbs!(u16, i16);
    check_limbs!(u32, i32);
    check_limbs!(u64, i64);
    check_limbs!(u128, i128);
  }
}

/// The floats in the integer core: the parts of the floats of both formats against their values,
/// their rounding to an integer in every mode against the rounding functions of std, with the
/// values below one half whose exponent a shift would not reach, the range of a width against its
/// bounds, and the native layers, whose placement of a rounded integer gives what the bit model
/// gives and whose float bits are those that `as` gives. Under Miri, the structured floats alone.
///
/// Each format and each pair of native layers checks in a function of its own, which is never
/// inlined: an optimized build would inline a function that has one call site, and the frame of the
/// test would hold those of every format or pair.
mod float {
  use std::{vec, vec::Vec};

  use super::bits::ends;
  use crate::{
    FromFloatError, RoundingMode,
    bigint::{
      self, MODES,
      floats::{self, TestFloat},
      model,
    },
    int::{
      self,
      float::{
        FloatFormat, Rounded, check_range, float_parts_f32, float_parts_f64, round_magnitude,
      },
    },
  };

  /// The number of floats of random magnitude that the tier adds to the structured ones.
  fn random_floats() -> usize {
    match bigint::tier() {
      bigint::Tier::Full => 300_000,
      bigint::Tier::Debug => 2_000,
      bigint::Tier::Miri => 0,
    }
  }

  /// The widths near which the floats of the tests are structured: those next to the precisions
  /// of the floats, to the native widths and to the exponent of the largest float, or under Miri
  /// a few of them.
  fn widths() -> &'static [u32] {
    if bigint::tier().is_miri() {
      &[0, 1, 53, 64]
    } else {
      &[0, 1, 7, 8, 24, 25, 53, 54, 64, 65, 128, 1024]
    }
  }

  /// Checks the parts of each float of `samples`: NaN and the infinities have none, and a finite
  /// float is `significand * 2^exponent` with its sign, in the canonical form of its format, with
  /// the implicit bit of a normal float or the exponent of the smallest normal one, and is an
  /// integer when `trunc` leaves it unchanged.
  #[inline(never)]
  fn check_parts<F: TestFloat>(samples: &[F]) {
    for &x in samples {
      let wide = x.wide();
      match x.parts() {
        Err(FromFloatError::Nan) => assert!(wide.is_nan(), "{x:?}"),
        Err(FromFloatError::Infinite) => assert!(wide.is_infinite(), "{x:?}"),
        Err(error) => panic!("{x:?} has no parts: {error:?}"),
        Ok(parts) => {
          let precision = F::FORMAT.precision();
          assert_eq!(parts.precision, precision, "{x:?}");
          assert_eq!(parts.negative, wide.is_sign_negative(), "{x:?}");
          assert!(parts.significand >> precision == 0, "{x:?}");
          assert!(
            parts.significand >> (precision - 1) == 1 || parts.exponent == F::MIN_EXPONENT,
            "{x:?}"
          );
          assert_eq!(
            parts.significand as f64 * floats::pow2(parts.exponent),
            wide.abs(),
            "{x:?}"
          );
          assert_eq!(parts.is_integer(), wide == wide.trunc(), "{x:?}");
        }
      }
    }
  }

  /// The parts of the floats of both formats, at the structured floats of the widths and the
  /// floats of random magnitude that the tier takes.
  #[test]
  fn parts_hold_the_values_of_the_floats() {
    check_parts::<f64>(&floats::samples(widths(), random_floats()));
    check_parts::<f32>(&floats::samples(widths(), random_floats()));
    assert_eq!(float_parts_f64(f64::NAN), Err(FromFloatError::Nan));
    assert_eq!(float_parts_f64(-f64::NAN), Err(FromFloatError::Nan));
    assert_eq!(
      float_parts_f32(f32::INFINITY),
      Err(FromFloatError::Infinite)
    );
    assert_eq!(
      float_parts_f32(f32::NEG_INFINITY),
      Err(FromFloatError::Infinite)
    );
  }

  /// Checks the rounding of each float of `samples` in every mode against the rounding functions
  /// of std: the sign of the float, and the magnitude of the rounded value, whose significand is at
  /// most `2^53`.
  #[inline(never)]
  fn check_rounding<F: TestFloat>(samples: &[F]) {
    for &x in samples {
      let Ok(parts) = x.parts() else { continue };
      let wide = x.wide();
      for mode in MODES {
        let rounded = round_magnitude(parts, mode);
        let expected = floats::round(wide, mode);
        assert_eq!(rounded.negative, wide.is_sign_negative(), "{x:?} {mode:?}");
        assert!(rounded.significand <= 1 << 53, "{x:?} {mode:?}");
        assert_eq!(
          rounded.significand as f64 * floats::pow2(rounded.shift as i32),
          expected.abs(),
          "{x:?} {mode:?}"
        );
      }
    }
  }

  /// The rounding of the floats of both formats in every mode, at the structured floats of the
  /// widths and the floats of random magnitude that the tier takes.
  #[test]
  fn rounding_matches_the_rounding_functions() {
    check_rounding::<f64>(&floats::samples(widths(), random_floats()));
    check_rounding::<f32>(&floats::samples(widths(), random_floats()));
  }

  /// A value below one half whose exponent is below `-precision`, which no shift of the
  /// significand reaches: `0.0005`, whose `-exponent` is from 54 to 63, `0.0001`, whose
  /// `-exponent` is above 63, the subnormals and the smallest normal float, of both signs and both
  /// formats, round to one in the modes that round it away from zero, `Up`, `Up05` (whose quotient,
  /// zero, ends in 0), `Ceiling` of a positive value and `Floor` of a negative one, and to zero in
  /// every other mode.
  #[test]
  fn values_below_one_half_round_in_every_mode() {
    let f64_parts = |value: f64| float_parts_f64(value).expect("finite");
    let f32_parts = |value: f32| float_parts_f32(value).expect("finite");
    // The `f64` values whose exponents the cases name.
    assert!((54..=63).contains(&f64_parts(0.0005).exponent.unsigned_abs()));
    assert!(f64_parts(0.0001).exponent.unsigned_abs() > 63);
    let tiny = [
      f64_parts(0.0005),
      f64_parts(0.0001),
      f64_parts(f64::from_bits(1)),
      f64_parts(f64::from_bits((1 << 52) - 1)),
      f64_parts(f64::MIN_POSITIVE),
      f64_parts(floats::pow2(-60)),
      f32_parts(0.0005),
      f32_parts(0.0001),
      f32_parts(f32::from_bits(1)),
      f32_parts(f32::from_bits((1 << 23) - 1)),
      f32_parts(f32::MIN_POSITIVE),
      f32_parts(floats::pow2_f32(-30)),
    ];
    for parts in tiny {
      assert!(parts.exponent.unsigned_abs() > parts.precision, "{parts:?}");
      for negative in [false, true] {
        let parts = int::float::FloatParts { negative, ..parts };
        for mode in MODES {
          let away = match mode {
            RoundingMode::Up | RoundingMode::Up05 => true,
            RoundingMode::Ceiling => !negative,
            RoundingMode::Floor => negative,
            _ => false,
          };
          assert_eq!(
            round_magnitude(parts, mode),
            Rounded {
              negative,
              significand: u64::from(away),
              shift: 0,
            },
            "{parts:?} {mode:?}"
          );
        }
      }
    }
  }

  /// The range of every width up to 66, of those next to 128 and of those next to 1024, read
  /// unsigned and in two's complement, at the floats rounded in every mode, against the bounds of
  /// the range as powers of two.
  #[test]
  fn ranges_match_the_bounds_of_the_widths() {
    let ranges: Vec<u32> = if bigint::tier().is_miri() {
      vec![0, 1, 2, 53, 54, 64, 1024, 1025]
    } else {
      (0..=66).chain([127, 128, 129, 1023, 1024, 1025]).collect()
    };
    for x in floats::samples::<f64>(widths(), random_floats() / 100) {
      let Ok(parts) = x.parts() else { continue };
      for mode in MODES {
        let rounded = round_magnitude(parts, mode);
        // The rounded value, which the float of the rounding holds exactly.
        let magnitude = rounded.significand as f64 * floats::pow2(rounded.shift as i32);
        let value = if rounded.negative {
          -magnitude
        } else {
          magnitude
        };
        for &bits in &ranges {
          for signed in [false, true] {
            let expected = match (floats::in_range(value, bits, signed), value < 0.0) {
              (true, _) => Ok(()),
              (false, true) => Err(FromFloatError::NegOverflow),
              (false, false) => Err(FromFloatError::PosOverflow),
            };
            assert_eq!(
              check_range(rounded, bits, signed),
              expected,
              "{value} at {bits} bits, signed: {signed}"
            );
          }
        }
      }
    }
  }

  /// Checks the native layers `$uint` and `$int` at each width of `$widths`: the placement of the
  /// rounded integers of `floats::rounded_samples` against the bit model, unsigned and in two's
  /// complement; and their float bits at each pattern of their full width of `$patterns`, against
  /// `as`; in a function of its own.
  macro_rules! check_layers {
    ($uint:ident, $int:ident, $widths:expr, $patterns:expr) => {{
      #[inline(never)]
      fn check(widths: Vec<u32>, patterns: Vec<u128>) {
        for bits in widths {
          for rounded in floats::rounded_samples(bits) {
            assert_eq!(
              int::$uint::place_magnitude(rounded, bits),
              floats::place(rounded, bits, false).map(|p| model::to_u128(&p) as $uint),
              "{rounded:?} at {bits} bits"
            );
            assert_eq!(
              int::$int::place_magnitude(rounded, bits),
              floats::place(rounded, bits, true).map(|p| model::to_i128(&p) as $int),
              "{rounded:?} at {bits} bits"
            );
          }
        }
        for pattern in patterns {
          let (x, y) = (pattern as $uint, pattern as $uint as $int);
          assert_eq!(
            (
              int::$uint::float_bits(x, FloatFormat::F64),
              int::$uint::float_bits(x, FloatFormat::F32),
              int::$int::float_bits(y, FloatFormat::F64),
              int::$int::float_bits(y, FloatFormat::F32),
            ),
            (
              (x as f64).to_bits(),
              u64::from((x as f32).to_bits()),
              (y as f64).to_bits(),
              u64::from((y as f32).to_bits()),
            ),
            "{x}"
          );
        }
      }
      check($widths, $patterns);
    }};
  }

  /// The widths at which a native layer of `bits` bits places the rounded integers: zero bits,
  /// one, about half, one less than the full width and the full width, or under Miri zero bits,
  /// one and the full width.
  fn layer_widths(bits: u32) -> Vec<u32> {
    if bigint::tier().is_miri() {
      vec![0, 1, bits]
    } else {
      vec![0, 1, bits / 2 + 1, bits - 1, bits]
    }
  }

  #[test]
  fn native_layers_place_rounded_integers_and_write_floats() {
    let every: Vec<u128> = if bigint::tier().is_miri() {
      ends(8)
    } else {
      (0..1 << 8).collect()
    };
    check_layers!(u8, i8, layer_widths(8), every);
    check_layers!(u16, i16, layer_widths(16), ends(16));
    check_layers!(u32, i32, layer_widths(32), ends(32));
    check_layers!(u64, i64, layer_widths(64), ends(64));
    check_layers!(u128, i128, layer_widths(128), ends(128));
    // Zero is `+0.0` in both layers of each sign.
    assert_eq!(int::i8::float_bits(0, FloatFormat::F64), 0);
    assert_eq!(int::i128::float_bits(0, FloatFormat::F32), 0);
  }
}

/// The modular arithmetic of the unsigned native layers (`int::u8` through `int::u128`):
/// `add_mod`, `sub_mod`, `neg_mod`, `mul_mod`, `pow_mod` and `inv_mod`, against `u128` and
/// `num-bigint` oracles across `m = 0`, `m = 1`, `m = MAX`, powers of two, composite even moduli,
/// primes and full-width operands, plus exhaustive `u8` sweeps and `const` items.
mod modular {
  use std::{vec, vec::Vec};

  use num_bigint::BigInt;

  use crate::{bigint, int};

  /// `base^exp mod m` in `u128` for operands up to `u64::MAX` (`m >= 1`).
  fn oracle_pow_in_u128(mut base: u128, mut exp: u128, m: u128) -> u128 {
    if m == 1 {
      return 0;
    }
    let mut acc = 1u128;
    base %= m;
    while exp != 0 {
      if exp & 1 == 1 {
        acc = (acc * base) % m;
      }
      exp >>= 1;
      if exp != 0 {
        base = (base * base) % m;
      }
    }
    acc
  }

  /// Multiplicative inverse of `v` modulo `m` in `u128` for `1 <= m <= u64::MAX`, via the
  /// extended Euclidean algorithm in `i128` (`Some(0)` when `m == 1`).
  fn oracle_inv_in_u128(v: u128, m: u128) -> Option<u128> {
    if m == 1 {
      return Some(0);
    }
    let (mut r0, mut r1) = (m as i128, (v % m) as i128);
    let (mut t0, mut t1) = (0i128, 1i128);
    while r1 != 0 {
      let q = r0 / r1;
      (r0, r1) = (r1, r0 - q * r1);
      (t0, t1) = (t1, t0 - q * t1);
    }
    if r0 != 1 {
      None
    } else {
      Some(t0.rem_euclid(m as i128) as u128)
    }
  }

  /// Structured and pseudo-random samples of `$uint`, including `0`, `1`, `2`, powers of two,
  /// composite even values, odd primes and `MAX`.
  macro_rules! native_samples {
    ($uint:ident, $prime:expr) => {{
      let half = $uint::BITS / 2;
      let top = $uint::BITS - 1;
      let mut values: Vec<$uint> = vec![
        0,
        1,
        2,
        3,
        (1 << half) - 1,
        1 << half,
        (1 << half) + 1,
        (3 << (half - 1)),
        (1 << top) - 1,
        1 << top,
        (1 << top) + 1,
        $prime,
        $uint::MAX - 2,
        $uint::MAX - 1,
        $uint::MAX,
      ];
      let extra = match bigint::tier() {
        bigint::Tier::Full => 16,
        bigint::Tier::Debug => 4,
        bigint::Tier::Miri => 0,
      };
      let mut state = 0x9e37_79b9_7f4a_7c15_u64 ^ u64::from($uint::BITS);
      let mut next_u64 = || {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        state.wrapping_mul(0x2545_f491_4f6c_dd1d)
      };
      for _ in 0..extra {
        let raw = (u128::from(next_u64()) << 64) | u128::from(next_u64());
        values.push(raw as $uint);
      }
      values.sort_unstable();
      values.dedup();
      if bigint::tier().is_miri() {
        vec![0, 1, 2, 1 << top, $prime, $uint::MAX - 1, $uint::MAX]
      } else {
        values
      }
    }};
  }

  /// Checks all six modular functions of `int::$uint` (`$uint` in `u8..=u64`) against both the
  /// `u128` oracle and `num-bigint`.
  macro_rules! check_up_to_u64 {
    ($fn_name:ident, $uint:ident, $prime:expr) => {
      #[inline(never)]
      fn $fn_name() {
        let values = native_samples!($uint, $prime);
        let bigs: Vec<BigInt> = values.iter().copied().map(BigInt::from).collect();

        for &a in &values {
          assert_eq!(int::$uint::neg_mod(a, 0), None);
          assert_eq!(int::$uint::inv_mod(a, 0), None);
          for &b in &values {
            assert_eq!(int::$uint::add_mod(a, b, 0), None);
            assert_eq!(int::$uint::sub_mod(a, b, 0), None);
            assert_eq!(int::$uint::mul_mod(a, b, 0), None);
            assert_eq!(int::$uint::pow_mod(a, b, 0), None);
          }
        }

        for (&m, m_big) in values.iter().zip(&bigs) {
          if m == 0 {
            continue;
          }
          let mu = u128::from(m);
          let mi = mu as i128;
          for (&a, a_big) in values.iter().zip(&bigs) {
            let au = u128::from(a);
            let exp_neg = (-(au as i128)).rem_euclid(mi) as u128;
            assert_eq!(int::$uint::neg_mod(a, m), Some(exp_neg as $uint));
            assert_eq!(
              BigInt::from(exp_neg),
              bigint::div_rem_euclid(&-a_big, m_big).1
            );

            let exp_inv = oracle_inv_in_u128(au, mu);
            assert_eq!(
              int::$uint::inv_mod(a, m),
              Some(exp_inv.map(|v| v as $uint)),
              "inv_mod({a}, {m})"
            );
            assert_eq!(exp_inv.map(BigInt::from), a_big.modinv(m_big));

            for (&b, b_big) in values.iter().zip(&bigs) {
              let bu = u128::from(b);
              let exp_add = (au + bu) % mu;
              let exp_sub = (au as i128 - bu as i128).rem_euclid(mi) as u128;
              let exp_mul = (au * bu) % mu;
              let exp_pow = oracle_pow_in_u128(au, bu, mu);

              assert_eq!(int::$uint::add_mod(a, b, m), Some(exp_add as $uint));
              assert_eq!(int::$uint::sub_mod(a, b, m), Some(exp_sub as $uint));
              assert_eq!(int::$uint::mul_mod(a, b, m), Some(exp_mul as $uint));
              assert_eq!(
                int::$uint::pow_mod(a, b, m),
                Some(exp_pow as $uint),
                "pow_mod({a}, {b}, {m})"
              );

              assert_eq!(BigInt::from(exp_add), (a_big + b_big) % m_big);
              assert_eq!(
                BigInt::from(exp_sub),
                bigint::div_rem_euclid(&(a_big - b_big), m_big).1
              );
              assert_eq!(BigInt::from(exp_mul), (a_big * b_big) % m_big);
              assert_eq!(BigInt::from(exp_pow), a_big.modpow(b_big, m_big));
            }
          }
        }
      }
    };
  }

  check_up_to_u64!(check_u8_samples, u8, 251);
  check_up_to_u64!(check_u16_samples, u16, 65_521);
  check_up_to_u64!(check_u32_samples, u32, (1u32 << 31) - 1);
  check_up_to_u64!(check_u64_samples, u64, (1u64 << 61) - 1);

  /// Checks all six modular functions of `int::u128` against `num-bigint`.
  #[inline(never)]
  fn check_u128_samples() {
    let values = native_samples!(u128, (1u128 << 127) - 1);
    let bigs: Vec<BigInt> = values.iter().copied().map(BigInt::from).collect();

    for &a in &values {
      assert_eq!(int::u128::neg_mod(a, 0), None);
      assert_eq!(int::u128::inv_mod(a, 0), None);
      for &b in &values {
        assert_eq!(int::u128::add_mod(a, b, 0), None);
        assert_eq!(int::u128::sub_mod(a, b, 0), None);
        assert_eq!(int::u128::mul_mod(a, b, 0), None);
        assert_eq!(int::u128::pow_mod(a, b, 0), None);
      }
    }

    for (&m, m_big) in values.iter().zip(&bigs) {
      if m == 0 {
        continue;
      }
      for (&a, a_big) in values.iter().zip(&bigs) {
        let neg = int::u128::neg_mod(a, m).expect("nonzero modulus");
        assert_eq!(BigInt::from(neg), bigint::div_rem_euclid(&-a_big, m_big).1);

        let inv = int::u128::inv_mod(a, m).expect("nonzero modulus");
        assert_eq!(inv.map(BigInt::from), a_big.modinv(m_big));

        for (&b, b_big) in values.iter().zip(&bigs) {
          let sum = int::u128::add_mod(a, b, m).expect("nonzero modulus");
          let diff = int::u128::sub_mod(a, b, m).expect("nonzero modulus");
          let prod = int::u128::mul_mod(a, b, m).expect("nonzero modulus");
          let pow = int::u128::pow_mod(a, b, m).expect("nonzero modulus");

          assert_eq!(BigInt::from(sum), (a_big + b_big) % m_big);
          assert_eq!(
            BigInt::from(diff),
            bigint::div_rem_euclid(&(a_big - b_big), m_big).1
          );
          assert_eq!(BigInt::from(prod), (a_big * b_big) % m_big);
          assert_eq!(
            BigInt::from(pow),
            a_big.modpow(b_big, m_big),
            "u128 pow_mod({a}, {b}, {m})"
          );
        }
      }
    }
  }

  /// Exhaustive `u8` check against integer trial/search oracles (every `(a, m)` pair in `Debug`
  /// and `Full`, every `(a, b, m)` triple in `Full`, strided triples across every modulus in
  /// `Debug`, and boundary triples under Miri), with zero `BigInt` allocations.
  #[test]
  fn u8_modular_exhaustive() {
    if !bigint::tier().is_miri() {
      for a in 0..=u8::MAX {
        assert_eq!(int::u8::neg_mod(a, 0), None);
        assert_eq!(int::u8::inv_mod(a, 0), None);
      }
      for m in 1..=u8::MAX {
        let mu = u32::from(m);
        for a in 0..=u8::MAX {
          let au = u32::from(a);
          let exp_neg = ((mu - (au % mu)) % mu) as u8;
          assert_eq!(int::u8::neg_mod(a, m), Some(exp_neg));
          let exp_inv = if m == 1 {
            Some(0u8)
          } else {
            (0..mu).find(|&x| (au * x) % mu == 1).map(|x| x as u8)
          };
          assert_eq!(int::u8::inv_mod(a, m), Some(exp_inv));
        }
      }
    }

    let moduli: Vec<u8> = if bigint::tier().is_miri() {
      vec![0, 1, 2, 3, 16, 101, 127, 128, 254, 255]
    } else {
      (0..=u8::MAX).collect()
    };
    let operands: Vec<u8> = match bigint::tier() {
      bigint::Tier::Full => (0..=u8::MAX).collect(),
      bigint::Tier::Debug => {
        let mut ops: Vec<u8> = (0..=u8::MAX).step_by(15).collect();
        ops.extend([0, 1, 2, 127, 128, 253, 254, 255]);
        ops.sort_unstable();
        ops.dedup();
        ops
      }
      bigint::Tier::Miri => vec![0, 1, 2, 3, 16, 101, 127, 128, 254, 255],
    };

    for &m in &moduli {
      if m == 0 {
        for &a in &operands {
          assert_eq!(int::u8::neg_mod(a, 0), None);
          assert_eq!(int::u8::inv_mod(a, 0), None);
          for &b in &operands {
            assert_eq!(int::u8::add_mod(a, b, 0), None);
            assert_eq!(int::u8::sub_mod(a, b, 0), None);
            assert_eq!(int::u8::mul_mod(a, b, 0), None);
            assert_eq!(int::u8::pow_mod(a, b, 0), None);
          }
        }
        continue;
      }
      let mu = u128::from(m);
      let mi = i32::from(m);
      for &a in &operands {
        let au = u128::from(a);
        if bigint::tier().is_miri() {
          let exp_neg = (-i32::from(a)).rem_euclid(mi) as u8;
          assert_eq!(int::u8::neg_mod(a, m), Some(exp_neg));
          assert_eq!(
            int::u8::inv_mod(a, m),
            Some(oracle_inv_in_u128(au, mu).map(|v| v as u8))
          );
        }
        for &b in &operands {
          let bu = u128::from(b);
          let exp_add = ((au + bu) % mu) as u8;
          let exp_sub = (i32::from(a) - i32::from(b)).rem_euclid(mi) as u8;
          let exp_mul = ((au * bu) % mu) as u8;
          let exp_pow = oracle_pow_in_u128(au, bu, mu) as u8;

          assert_eq!(int::u8::add_mod(a, b, m), Some(exp_add));
          assert_eq!(int::u8::sub_mod(a, b, m), Some(exp_sub));
          assert_eq!(int::u8::mul_mod(a, b, m), Some(exp_mul));
          assert_eq!(int::u8::pow_mod(a, b, m), Some(exp_pow));
        }
      }
    }
  }

  /// Checks `int::u8` through `int::u128` against `u128` and `num-bigint` oracles, and in `const`
  /// items.
  #[test]
  #[cfg_attr(
    all(miri, target_pointer_width = "32"),
    ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
  )]
  fn native_layers_modular_arithmetic() {
    const U8_POW: Option<u8> = int::u8::pow_mod(3, 100, 101);
    const U16_INV: Option<Option<u16>> = int::u16::inv_mod(3, 65_521);
    const U32_SUB: Option<u32> = int::u32::sub_mod(5, 19, 101);
    const U64_ADD: Option<u64> = int::u64::add_mod(u64::MAX, u64::MAX, u64::MAX - 1);
    const U64_NEG: Option<u64> = int::u64::neg_mod(u64::MAX, u64::MAX - 1);
    const U128_MUL: Option<u128> = int::u128::mul_mod(u128::MAX, u128::MAX, u128::MAX - 1);
    const U128_INV_ZERO: Option<Option<u128>> = int::u128::inv_mod(3, 0);
    const U128_INV_NONE: Option<Option<u128>> = int::u128::inv_mod(6, 15);

    assert_eq!(U8_POW, Some(1));
    assert_eq!(U16_INV, Some(Some(43_681)));
    assert_eq!(U32_SUB, Some(87));
    assert_eq!(U64_ADD, Some(2));
    assert_eq!(U64_NEG, Some(u64::MAX - 2));
    assert_eq!(U128_MUL, Some(1));
    assert_eq!(U128_INV_ZERO, None);
    assert_eq!(U128_INV_NONE, Some(None));

    check_u8_samples();
    check_u16_samples();
    check_u32_samples();
    check_u64_samples();
    check_u128_samples();
  }
}
