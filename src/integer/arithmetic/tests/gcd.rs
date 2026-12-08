//! The greatest common divisor, the least common multiple and the extended greatest common divisor
//! of `Uint` and `Int`: `gcd`, `lcm` and `checked_lcm` of `IntegerMath`, and `extended_gcd` of
//! `ExtendedGcd`, through the inherent `const fn`s and the traits.
//!
//! Up to 8 bits, every pair (to 3 bits under Miri, to 6 bits in an unoptimized build and to 8 bits
//! in an optimized one) is checked against an `i128` trial-divisor and minimal Bézout oracle; at
//! wider widths up to 65536 bits, structured edge values, Fibonacci pairs, powers of two and
//! `big_samples` are checked against `num-integer` and `num-bigint`, each wide storage in its own
//! `#[inline(never)]` frame.

use num_bigint::BigInt;
use num_integer::Integer;
use typenum::{IsNotEqual, U3, U4, U5, U6, U192, U16384, U65536};

use super::*;

/// Largest common divisor of `a` and `b` in `i128` by trial from `max(|a|, |b|)` down to `1`, or
/// zero when both are zero. Requires `|a|, |b| <= 256`.
fn trial_gcd(a: i128, b: i128) -> i128 {
  if a == 0 && b == 0 {
    return 0;
  }
  let top = a.abs().max(b.abs());
  (1..=top)
    .rev()
    .find(|&d| a % d == 0 && b % d == 0)
    .expect("1 divides every integer")
}

/// Exact least common multiple of `a` and `b` in `i128`, filtered to the unsigned range of `bits`
/// bits. Requires `|a|, |b| <= 256`.
fn expected_lcm_i128(a: i128, b: i128, bits: u32) -> Option<i128> {
  if a == 0 || b == 0 {
    return Some(0);
  }
  let g = trial_gcd(a, b);
  let exact = (a.abs() / g) * b.abs();
  (exact <= range(bits, false).1).then_some(exact)
}

/// Asserts that `(g, x, y)` satisfies the Bézout identity `g = a * x + b * y` and the canonical
/// minimal coefficient rules for `a` and `b` of up to 8 bits, and agrees with `num-integer` away
/// from `(0, 0)`.
fn assert_bezout_i128(a: i128, b: i128, g: i128, x: i128, y: i128) {
  let expected_g = trial_gcd(a, b);
  assert_eq!(g, expected_g, "gcd({a}, {b})");
  assert_eq!(a * x + b * y, g, "identity for ({a}, {b}): x={x}, y={y}");
  if a == 0 && b == 0 {
    assert_eq!((x, y), (0, 0), "(0, 0)");
    return;
  }
  if b == 0 {
    assert_eq!((x, y), (a.signum(), 0), "({a}, 0)");
  } else if a == 0 || a % b == 0 {
    assert_eq!((x, y), (0, b.signum()), "({a}, {b})");
  } else if b % a == 0 {
    assert_eq!((x, y), (a.signum(), 0), "({a}, {b})");
  } else {
    assert!(
      2 * x.abs() * g <= b.abs(),
      "|x| bound for ({a}, {b}): g={g}, x={x}"
    );
    assert!(
      2 * y.abs() * g <= a.abs(),
      "|y| bound for ({a}, {b}): g={g}, y={y}"
    );
    assert!(
      (a * x <= 0) != (b * y <= 0),
      "opposite term signs for ({a}, {b}): x={x}, y={y}"
    );
  }
  let oracle = Integer::extended_gcd(&a, &b);
  assert_eq!(
    (g, x, y),
    (oracle.gcd, oracle.x, oracle.y),
    "num-integer for ({a}, {b})"
  );
}

/// Checks `gcd`, `checked_lcm` and `lcm` of `$ty`, through the inherent `const fn`s and
/// `IntegerMath`, at every pair of `$pairs`.
macro_rules! sweep_gcd_lcm {
  ($ty:ty, $bits:expr, $signed:expr, $from:expr, $mag:expr) => {{
    let (bits, signed) = ($bits, $signed);
    let from: fn(i128) -> $ty = $from;
    let mag: fn(&<$ty as IntegerMath>::Magnitude) -> i128 = $mag;
    for (a, b) in every_pair(bits, signed, 1) {
      let (x, y) = (from(a), from(b));
      let g = both!(IntegerMath::gcd(&x, &y));
      assert_eq!(mag(&g), trial_gcd(a, b), "gcd({a}, {b}) in {bits} bits");
      let expected_lcm = expected_lcm_i128(a, b, bits);
      let checked = both!(IntegerMath::checked_lcm(&x, &y));
      assert_eq!(
        checked.as_ref().map(&mag),
        expected_lcm,
        "checked_lcm({a}, {b}) in {bits} bits"
      );
      if let Some(expected) = expected_lcm {
        let lcm = both!(IntegerMath::lcm(&x, &y));
        assert_eq!(mag(&lcm), expected, "lcm({a}, {b}) in {bits} bits");
      }
    }
  }};
}

/// Checks `extended_gcd` of `$ty`, through the inherent `const fn` and `ExtendedGcd`, at every
/// pair of `bits` bits, also checking that signed coefficients keep their sign-extended storage
/// bits.
macro_rules! sweep_extended_gcd {
  ($ty:ty, $bits:expr, $signed:expr, $from:expr, $mag:expr, $coeff:expr) => {{
    let (bits, signed) = ($bits, $signed);
    let from: fn(i128) -> $ty = $from;
    let mag: fn(&<$ty as IntegerMath>::Magnitude) -> i128 = $mag;
    let coeff: fn(&<$ty as ExtendedGcd>::Coefficient) -> i128 = $coeff;
    for (a, b) in every_pair(bits, signed, 1) {
      let (lhs, rhs) = (from(a), from(b));
      let (g, x, y) = both!(ExtendedGcd::extended_gcd(&lhs, &rhs));
      let (gv, xv, yv) = (mag(&g), coeff(&x), coeff(&y));
      assert_bezout_i128(a, b, gv, xv, yv);
      // Every coefficient is within the signed range of `bits` bits.
      let (s_min, s_max) = range(bits, true);
      assert!((s_min..=s_max).contains(&xv), "x={xv} in {bits} bits");
      assert!((s_min..=s_max).contains(&yv), "y={yv} in {bits} bits");
      assert_eq!(
        x.storage_bits(),
        model::extend(
          &pattern_of(xv, bits),
          <<$ty as ExtendedGcd>::Coefficient>::STORAGE,
          true
        ),
        "sign extension of x={xv} in {bits} bits"
      );
      assert_eq!(
        y.storage_bits(),
        model::extend(
          &pattern_of(yv, bits),
          <<$ty as ExtendedGcd>::Coefficient>::STORAGE,
          true
        ),
        "sign extension of y={yv} in {bits} bits"
      );
    }
  }};
}

/// Checks every pair of width `B` (`bits` bits, not 1) in `u8`/`i8`, `[u8; 1]`, `[u8; 2]` and
/// `[u64; 1]` for both `Uint` and `Int`.
fn small_width_not_one<B>(bits: u32)
where
  B: FitsBits<u8> + FitsBits<i8> + FitsBits<[u8; 1]> + FitsBits<[u8; 2]> + FitsBits<[u64; 1]>,
  B: IsNotEqual<U1, Output = True>,
{
  sweep_gcd_lcm!(
    Uint<B, u8>,
    bits,
    false,
    |v| <Uint<B, u8>>::new(v as u8),
    |x| x.value() as i128
  );
  sweep_gcd_lcm!(
    Int<B, i8>,
    bits,
    true,
    |v| <Int<B, i8>>::new(v as i8),
    |x| x.value() as i128
  );
  sweep_extended_gcd!(
    Uint<B, u8>,
    bits,
    false,
    |v| <Uint<B, u8>>::new(v as u8),
    |x| x.value() as i128,
    |c| c.value() as i128
  );
  sweep_extended_gcd!(
    Int<B, i8>,
    bits,
    true,
    |v| <Int<B, i8>>::new(v as i8),
    |x| x.value() as i128,
    |c| c.value() as i128
  );

  macro_rules! array_case {
    ([$limb:ident; $n:literal]) => {{
      sweep_gcd_lcm!(
        Uint<B, [$limb; $n]>,
        bits,
        false,
        |v| <Uint<B, [$limb; $n]>>::checked_from_limbs(limbs_of(v)).expect("in range"),
        |x| value_of_limbs(x.as_limbs(), false)
      );
      sweep_gcd_lcm!(
        Int<B, [$limb; $n]>,
        bits,
        true,
        |v| <Int<B, [$limb; $n]>>::checked_from_limbs(limbs_of(v)).expect("in range"),
        |x| value_of_limbs(x.as_limbs(), false)
      );
      sweep_extended_gcd!(
        Uint<B, [$limb; $n]>,
        bits,
        false,
        |v| <Uint<B, [$limb; $n]>>::checked_from_limbs(limbs_of(v)).expect("in range"),
        |x| value_of_limbs(x.as_limbs(), false),
        |c| value_of_limbs(c.as_limbs(), true)
      );
      sweep_extended_gcd!(
        Int<B, [$limb; $n]>,
        bits,
        true,
        |v| <Int<B, [$limb; $n]>>::checked_from_limbs(limbs_of(v)).expect("in range"),
        |x| value_of_limbs(x.as_limbs(), false),
        |c| value_of_limbs(c.as_limbs(), true)
      );
    }};
  }

  array_case!([u8; 1]);
  array_case!([u8; 2]);
  array_case!([u64; 1]);
}

/// Checks every pair at one bit: `gcd`, `checked_lcm` and `lcm` for both `Uint<U1, ..>` and
/// `Int<U1, ..>`, and `extended_gcd` for `Int<U1, ..>`.
fn small_width_one() {
  sweep_gcd_lcm!(
    Uint<U1, u8>,
    1,
    false,
    |v| <Uint<U1, u8>>::new(v as u8),
    |x| x.value() as i128
  );
  sweep_gcd_lcm!(
    Int<U1, i8>,
    1,
    true,
    |v| <Int<U1, i8>>::new(v as i8),
    |x| x.value() as i128
  );
  sweep_extended_gcd!(
    Int<U1, i8>,
    1,
    true,
    |v| <Int<U1, i8>>::new(v as i8),
    |x| x.value() as i128,
    |c| c.value() as i128
  );

  macro_rules! array_one {
    ([$limb:ident; $n:literal]) => {{
      sweep_gcd_lcm!(
        Uint<U1, [$limb; $n]>,
        1,
        false,
        |v| <Uint<U1, [$limb; $n]>>::checked_from_limbs(limbs_of(v)).expect("in range"),
        |x| value_of_limbs(x.as_limbs(), false)
      );
      sweep_gcd_lcm!(
        Int<U1, [$limb; $n]>,
        1,
        true,
        |v| <Int<U1, [$limb; $n]>>::checked_from_limbs(limbs_of(v)).expect("in range"),
        |x| value_of_limbs(x.as_limbs(), false)
      );
      sweep_extended_gcd!(
        Int<U1, [$limb; $n]>,
        1,
        true,
        |v| <Int<U1, [$limb; $n]>>::checked_from_limbs(limbs_of(v)).expect("in range"),
        |x| value_of_limbs(x.as_limbs(), false),
        |c| value_of_limbs(c.as_limbs(), true)
      );
    }};
  }

  array_one!([u8; 1]);
  array_one!([u8; 2]);
  array_one!([u64; 1]);
}

/// Every pair at 0 to 3 bits under Miri, 0 to 6 bits in Debug and 0 to 8 bits in Full, in native
/// and limb-array storages, through `both!` against the `i128` trial and Bézout oracle.
#[test]
fn exhaustive_small_widths_match_trial_and_bezout_oracle() {
  small_width_not_one::<U0>(0);
  small_width_one();
  small_width_not_one::<U2>(2);
  small_width_not_one::<U3>(3);
  if !tier().is_miri() {
    small_width_not_one::<U4>(4);
    small_width_not_one::<U5>(5);
    small_width_not_one::<U6>(6);
  }
  if tier().is_full() {
    small_width_not_one::<U7>(7);
    small_width_not_one::<U8>(8);
  }
}

/// Structured values of `bits` bits (`bits >= 2`): `big_samples`, powers of two, and the largest
/// adjacent Fibonacci pair that fits, with negations included when `signed`.
fn gcd_samples(bits: u32, signed: bool, count: usize) -> Vec<BigInt> {
  let (min, max) = (bigint::min(bits, signed), bigint::max(bits, signed));
  let mut values = big_samples(bits, signed, count);
  let one = BigInt::from(1u8);
  for shift in [0, 1, bits / 2, bits.saturating_sub(2), bits - 1] {
    let p = &one << shift;
    if p <= max {
      values.push(p.clone());
    }
    if signed && -&p >= min {
      values.push(-p);
    }
  }
  let (mut f0, mut f1) = (BigInt::from(1u8), BigInt::from(2u8));
  while &f0 + &f1 <= max {
    let next = &f0 + &f1;
    f0 = f1;
    f1 = next;
  }
  if f1 <= max {
    values.push(f0.clone());
    values.push(f1.clone());
    if signed {
      values.push(-f0);
      values.push(-f1);
    }
  }
  values.retain(|v| min <= *v && *v <= max);
  values.sort_unstable();
  values.dedup();
  values
}

/// Verifies `gcd`, `checked_lcm`, `lcm` and `extended_gcd` (inherent and through traits) on `$ty`
/// of `$bits` bits against `num-bigint` and `num-integer`, plus algebraic divisibility and
/// product identities.
macro_rules! check_wide_type {
  ($ty:ty, $bits:literal, $signed:literal, $count:expr) => {{
    let samples = gcd_samples($bits, $signed, $count);
    let unsigned_max = bigint::max($bits, false);
    let values: Vec<$ty> = samples.iter().map(<$ty>::from_big).collect();
    for (a, x) in samples.iter().zip(&values) {
      for (b, y) in samples.iter().zip(&values) {
        let g = both!(IntegerMath::gcd(x, y));
        let big_g = g.to_big();
        let expected_g = BigInt::from(a.magnitude().gcd(b.magnitude()));
        assert_eq!(big_g, expected_g, "gcd({a}, {b}) at {} bits", $bits);

        // Relation 1: `gcd` divides both operands when non-zero.
        if expected_g != BigInt::ZERO {
          assert_eq!(a % &expected_g, BigInt::ZERO, "gcd divides {a}");
          assert_eq!(b % &expected_g, BigInt::ZERO, "gcd divides {b}");
        }

        // Relation 2: `lcm * gcd == |a| * |b|` in `BigUint`, and `checked_lcm` / `lcm` match.
        let exact_lcm_uint = a.magnitude().lcm(b.magnitude());
        assert_eq!(
          &exact_lcm_uint * expected_g.magnitude(),
          a.magnitude() * b.magnitude(),
          "lcm * gcd == |a| * |b|"
        );
        let exact_lcm = BigInt::from(exact_lcm_uint);
        let expected_lcm = (exact_lcm <= unsigned_max).then_some(exact_lcm);
        let checked = both!(IntegerMath::checked_lcm(x, y));
        assert_eq!(
          checked.map(|v| v.to_big()),
          expected_lcm,
          "checked_lcm({a}, {b}) at {} bits",
          $bits
        );
        if let Some(ref exp_l) = expected_lcm {
          let l = both!(IntegerMath::lcm(x, y));
          assert_eq!(l.to_big(), *exp_l, "lcm({a}, {b}) at {} bits", $bits);
        }

        // Relation 3: `extended_gcd`'s first element equals `gcd`, Bézout holds, and coefficients
        // match `num-integer` on `BigInt` (and on `i128` away from `i128::MIN`).
        let (eg, cx, cy) = both!(ExtendedGcd::extended_gcd(x, y));
        assert_eq!(eg, g, "extended_gcd.0 == gcd for ({a}, {b})");
        let (big_cx, big_cy) = (cx.to_big(), cy.to_big());
        assert_eq!(
          a * &big_cx + b * &big_cy,
          expected_g,
          "Bézout identity for ({a}, {b})"
        );
        if *a == BigInt::ZERO && *b == BigInt::ZERO {
          assert_eq!((big_cx, big_cy), (BigInt::ZERO, BigInt::ZERO));
        } else {
          let bezout = a.extended_gcd(b);
          assert_eq!(
            (&expected_g, &big_cx, &big_cy),
            (&bezout.gcd, &bezout.x, &bezout.y),
            "num-integer BigInt for ({a}, {b}) at {} bits",
            $bits
          );
          if let (Ok(ia), Ok(ib)) = (i128::try_from(a), i128::try_from(b))
            && ia != i128::MIN
            && ib != i128::MIN
          {
            assert_eq!(BigInt::from(Integer::gcd(&ia, &ib)), expected_g);
            let i_ext = Integer::extended_gcd(&ia, &ib);
            assert_eq!(
              (expected_g.clone(), big_cx, big_cy),
              (
                BigInt::from(i_ext.gcd),
                BigInt::from(i_ext.x),
                BigInt::from(i_ext.y),
              ),
              "num-integer i128 for ({ia}, {ib})"
            );
          }
        }
      }
    }
  }};
}

macro_rules! wide_frame {
  ($fn_u:ident, $fn_i:ident, $u_ty:ty, $i_ty:ty, $bits:literal) => {
    #[inline(never)]
    fn $fn_u(count: usize) {
      check_wide_type!($u_ty, $bits, false, count);
    }

    #[inline(never)]
    fn $fn_i(count: usize) {
      check_wide_type!($i_ty, $bits, true, count);
    }
  };
}

wide_frame!(check_u7, check_i7, u7, i7, 7);
wide_frame!(check_u8, check_i8, Uint<U8>, Int<U8>, 8);
wide_frame!(check_u9, check_i9, Uint<U9>, Int<U9>, 9);
wide_frame!(check_u63, check_i63, Uint<U63>, Int<U63>, 63);
wide_frame!(check_u64, check_i64, Uint<U64>, Int<U64>, 64);
wide_frame!(check_u65, check_i65, Uint<U65>, Int<U65>, 65);
wide_frame!(check_u127, check_i127, Uint<U127>, Int<U127>, 127);
wide_frame!(check_u128, check_i128, Uint<U128>, Int<U128>, 128);
wide_frame!(check_u129, check_i129, Uint<U129>, Int<U129>, 129);
wide_frame!(
  check_u129_bytes,
  check_i129_bytes,
  Uint<U129, [u8; 17]>,
  Int<U129, [u8; 17]>,
  129
);
wide_frame!(check_u192, check_i192, Uint<U192>, Int<U192>, 192);
wide_frame!(check_u256, check_i256, u256, i256, 256);
wide_frame!(
  check_u256_u128,
  check_i256_u128,
  Uint<U256, [u128; 2]>,
  Int<U256, [u128; 2]>,
  256
);
wide_frame!(
  check_u4096,
  check_i4096,
  u4096,
  Int<U4096, [u64; 64]>,
  4096
);

/// Checks 65536-bit unsigned and signed `gcd`, `checked_lcm` and `extended_gcd` (1024 limbs of 64
/// bits, above the 658-limb and 566-limb subquadratic half-GCD thresholds) and 16384-bit byte-limb
/// `Uint` and `Int` (2048 limbs of 8 bits) in dedicated frames, run in the optimized `Full` tier.
#[inline(never)]
fn check_u65536() {
  type U = Uint<U65536>;
  let one = U::ONE;
  let high = U::MAX;
  let below = U::MAX - one;
  assert_eq!(both!(IntegerMath::gcd(&high, &high)), high);
  assert_eq!(both!(IntegerMath::checked_lcm(&high, &high)), Some(high));
  assert_eq!(both!(IntegerMath::checked_lcm(&high, &below)), None);
  let (g, x, y) = both!(ExtendedGcd::extended_gcd(&high, &below));
  let (big_h, big_b) = (high.to_big(), below.to_big());
  let bezout = big_h.extended_gcd(&big_b);
  assert_eq!(
    (g.to_big(), x.to_big(), y.to_big()),
    (bezout.gcd, bezout.x, bezout.y)
  );

  // Full-width multi-step pair exercising recursive half-GCD, cosequence products, and tie rules.
  let mut state = 0x7a3c_6553_6001_u64;
  let mut next_word = || {
    state ^= state >> 12;
    state ^= state << 25;
    state ^= state >> 27;
    state.wrapping_mul(0x2545_f491_4f6c_dd1d)
  };
  let mut a_limbs = [0u64; 1024];
  let mut b_limbs = [0u64; 1024];
  for (al, bl) in a_limbs.iter_mut().zip(&mut b_limbs) {
    *al = next_word();
    *bl = next_word();
  }
  a_limbs[1023] |= 1u64 << 62;
  b_limbs[1023] |= 1u64 << 61;
  let (ua, ub) = (U::from_limbs(a_limbs), U::from_limbs(b_limbs));
  let (ba, bb) = (ua.to_big(), ub.to_big());
  let got_g = both!(IntegerMath::gcd(&ua, &ub));
  assert_eq!(got_g.to_big(), ba.gcd(&bb));
  let (eg, ex, ey) = both!(ExtendedGcd::extended_gcd(&ua, &ub));
  let exp_ext = ba.extended_gcd(&bb);
  assert_eq!(
    (eg.to_big(), ex.to_big(), ey.to_big()),
    (exp_ext.gcd, exp_ext.x, exp_ext.y)
  );

  // Constructed half-GCD ties `(cu * g, cv * g)` with a 700-limb common factor (`>= 658`, so the
  // `a' == b' == g` tie also survives a subsequent failed half-GCD call at production thresholds).
  let mut g_limbs = [0u64; 1024];
  for limb in g_limbs.iter_mut().take(700) {
    *limb = next_word();
  }
  g_limbs[0] |= 1;
  g_limbs[699] |= 1u64 << 60;
  let big_g = U::from_limbs(g_limbs).to_big();
  for (cu, cv) in [(3u8, 2u8), (2, 3), (8, 5), (5, 8)] {
    let (lhs_big, rhs_big) = (&big_g * cu, &big_g * cv);
    let (lhs, rhs) = (U::from_big(&lhs_big), U::from_big(&rhs_big));
    assert_eq!(both!(IntegerMath::gcd(&lhs, &rhs)).to_big(), big_g);
    let (tg, tx, ty) = both!(ExtendedGcd::extended_gcd(&lhs, &rhs));
    let t_exp = lhs_big.extended_gcd(&rhs_big);
    assert_eq!(
      (tg.to_big(), tx.to_big(), ty.to_big()),
      (t_exp.gcd, t_exp.x, t_exp.y)
    );
  }
}

#[inline(never)]
fn check_i65536() {
  type I = Int<U65536>;
  let min = I::MIN;
  let max = I::MAX;
  let (g, x, y) = both!(ExtendedGcd::extended_gcd(&min, &max));
  let (big_min, big_max) = (min.to_big(), max.to_big());
  let bezout = big_min.extended_gcd(&big_max);
  assert_eq!(
    (g.to_big(), x.to_big(), y.to_big()),
    (bezout.gcd, bezout.x, bezout.y)
  );

  // Negative/positive 1024-limb pair through signed `gcd` and `extended_gcd`.
  let mut a_limbs = [0u64; 1024];
  let mut b_limbs = [0u64; 1024];
  let mut state = 0x7a3c_6553_6002_u64;
  for (al, bl) in a_limbs.iter_mut().zip(&mut b_limbs) {
    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
    *al = state;
    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
    *bl = state;
  }
  a_limbs[1023] &= 0x3fff_ffff_ffff_ffff;
  a_limbs[1023] |= 0x2000_0000_0000_0000;
  b_limbs[1023] &= 0x3fff_ffff_ffff_ffff;
  b_limbs[1023] |= 0x1000_0000_0000_0000;
  let ia = -I::from_limbs(a_limbs);
  let ib = I::from_limbs(b_limbs);
  let (ba, bb) = (ia.to_big(), ib.to_big());
  assert_eq!(both!(IntegerMath::gcd(&ia, &ib)).to_big(), ba.gcd(&bb));
  let (sg, sx, sy) = both!(ExtendedGcd::extended_gcd(&ia, &ib));
  let s_exp = ba.extended_gcd(&bb);
  assert_eq!(
    (sg.to_big(), sx.to_big(), sy.to_big()),
    (s_exp.gcd, s_exp.x, s_exp.y)
  );
}

#[inline(never)]
fn check_u16384_bytes() {
  type UBytes = Uint<U16384, [u8; 2048]>;
  let mut state = 0x7a3c_1638_4001_u64;
  let mut a_limbs = [0u8; 2048];
  let mut b_limbs = [0u8; 2048];
  for (al, bl) in a_limbs.iter_mut().zip(&mut b_limbs) {
    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
    *al = (state >> 56) as u8;
    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
    *bl = (state >> 56) as u8;
  }
  a_limbs[2047] |= 0x40;
  b_limbs[2047] |= 0x20;
  let (ua, ub) = (UBytes::from_limbs(a_limbs), UBytes::from_limbs(b_limbs));
  let (ba, bb) = (
    bigint::from_limbs(ua.as_limbs(), false),
    bigint::from_limbs(ub.as_limbs(), false),
  );
  let got_g = both!(IntegerMath::gcd(&ua, &ub));
  assert_eq!(bigint::from_limbs(got_g.as_limbs(), false), ba.gcd(&bb));
  let (eg, ex, ey) = both!(ExtendedGcd::extended_gcd(&ua, &ub));
  let exp_ext = ba.extended_gcd(&bb);
  assert_eq!(
    (
      bigint::from_limbs(eg.as_limbs(), false),
      bigint::from_limbs(ex.as_limbs(), true),
      bigint::from_limbs(ey.as_limbs(), true),
    ),
    (exp_ext.gcd, exp_ext.x, exp_ext.y)
  );
}

#[inline(never)]
fn check_i16384_bytes() {
  type IBytes = Int<U16384, [u8; 2048]>;
  let mut g_limbs = [0u8; 2048];
  let mut state = 0x7a3c_1638_4002_u64;
  for limb in g_limbs.iter_mut().take(700) {
    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
    *limb = (state >> 56) as u8;
  }
  g_limbs[0] |= 1;
  g_limbs[699] = 0x35;
  let big_g = bigint::from_limbs(&g_limbs, true);
  for (ca, cb) in [(-8i8, 5i8), (5, -8)] {
    let (ba, bb) = (&big_g * ca, &big_g * cb);
    let ia = IBytes::from_limbs(bigint::to_limbs_of(&ba, true).expect("fits"));
    let ib = IBytes::from_limbs(bigint::to_limbs_of(&bb, true).expect("fits"));
    let (sg, sx, sy) = both!(ExtendedGcd::extended_gcd(&ia, &ib));
    let s_exp = ba.extended_gcd(&bb);
    assert_eq!(
      (
        bigint::from_limbs(sg.as_limbs(), false),
        bigint::from_limbs(sx.as_limbs(), true),
        bigint::from_limbs(sy.as_limbs(), true),
      ),
      (s_exp.gcd, s_exp.x, s_exp.y)
    );
  }
}

/// Checks `gcd`, `lcm`, `checked_lcm` and `extended_gcd` across 7 to 4096 bits (and 65536 bits in
/// the `Full` tier), each storage in its own `#[inline(never)]` function.
#[test]
#[cfg_attr(
  all(miri, target_pointer_width = "32"),
  ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
)]
fn widths_match_num_integer_and_num_bigint() {
  let (narrow, wide) = match tier() {
    Tier::Full => (16, 4),
    Tier::Debug => (4, 1),
    Tier::Miri => (1, 1),
  };
  check_u7(narrow);
  check_i7(narrow);
  check_u8(narrow);
  check_i8(narrow);
  check_u9(narrow);
  check_i9(narrow);
  check_u63(narrow);
  check_i63(narrow);
  check_u64(narrow);
  check_i64(narrow);
  check_u65(narrow);
  check_i65(narrow);
  check_u127(narrow);
  check_i127(narrow);
  check_u128(narrow);
  check_i128(narrow);
  check_u129(narrow);
  check_i129(narrow);
  check_u129_bytes(narrow);
  check_i129_bytes(narrow);
  check_u192(narrow);
  check_i192(narrow);
  check_u256(narrow);
  check_i256(narrow);
  check_u256_u128(narrow);
  check_i256_u128(narrow);
  if !tier().is_miri() {
    check_u4096(wide);
    check_i4096(wide);
  }
  if tier().is_full() {
    check_u16384_bytes();
    check_i16384_bytes();
    check_u65536();
    check_i65536();
  }
}

/// Named edge cases at zero bits, one bit, partial widths (`u7`, `i7`), and limits (`MAX`, `MIN`).
#[test]
fn named_edges_at_zero_one_and_partial_widths() {
  type U0Byte = Uint<U0, u8>;
  type I0Empty = Int<U0, [u64; 0]>;
  type U1Byte = Uint<U1, u8>;
  type I1Byte = Int<U1, i8>;

  // Zero bits: every result is zero.
  assert_eq!(
    both!(IntegerMath::gcd(&U0Byte::ZERO, &U0Byte::ZERO)),
    U0Byte::ZERO
  );
  assert_eq!(
    both!(IntegerMath::lcm(&U0Byte::ZERO, &U0Byte::ZERO)),
    U0Byte::ZERO
  );
  assert_eq!(
    both!(ExtendedGcd::extended_gcd(&U0Byte::ZERO, &U0Byte::ZERO)),
    (U0Byte::ZERO, Int::<U0, i8>::ZERO, Int::<U0, i8>::ZERO)
  );
  assert_eq!(
    both!(IntegerMath::gcd(&I0Empty::ZERO, &I0Empty::ZERO)),
    Uint::<U0, [u64; 0]>::ZERO
  );
  assert_eq!(
    both!(IntegerMath::lcm(&I0Empty::ZERO, &I0Empty::ZERO)),
    Uint::<U0, [u64; 0]>::ZERO
  );
  assert_eq!(
    both!(ExtendedGcd::extended_gcd(&I0Empty::ZERO, &I0Empty::ZERO)),
    (Uint::<U0, [u64; 0]>::ZERO, I0Empty::ZERO, I0Empty::ZERO)
  );

  // One bit: `Uint<U1, u8>` has `gcd` and `lcm`; `Int<U1, i8>` has `extended_gcd` too.
  assert_eq!(
    both!(IntegerMath::gcd(&U1Byte::ONE, &U1Byte::ZERO)),
    U1Byte::ONE
  );
  assert_eq!(
    both!(IntegerMath::gcd(&U1Byte::ONE, &U1Byte::ONE)),
    U1Byte::ONE
  );
  assert_eq!(
    both!(IntegerMath::lcm(&U1Byte::ONE, &U1Byte::ONE)),
    U1Byte::ONE
  );
  assert_eq!(
    both!(IntegerMath::lcm(&U1Byte::ONE, &U1Byte::ZERO)),
    U1Byte::ZERO
  );
  assert_eq!(
    both!(IntegerMath::gcd(&I1Byte::MIN, &I1Byte::MIN)),
    U1Byte::ONE
  );
  assert_eq!(
    both!(IntegerMath::lcm(&I1Byte::MIN, &I1Byte::MIN)),
    U1Byte::ONE
  );
  assert_eq!(
    both!(ExtendedGcd::extended_gcd(&I1Byte::MIN, &I1Byte::ZERO)),
    (U1Byte::ONE, I1Byte::MIN, I1Byte::ZERO)
  );
  assert_eq!(
    both!(ExtendedGcd::extended_gcd(&I1Byte::ZERO, &I1Byte::MIN)),
    (U1Byte::ONE, I1Byte::ZERO, I1Byte::MIN)
  );
  assert_eq!(
    both!(ExtendedGcd::extended_gcd(&I1Byte::MIN, &I1Byte::MIN)),
    (U1Byte::ONE, I1Byte::ZERO, I1Byte::MIN)
  );

  // `u7` and `i7` limits and equal operands.
  assert_eq!(both!(IntegerMath::gcd(&u7::MAX, &u7::MAX)), u7::MAX);
  assert_eq!(
    both!(IntegerMath::checked_lcm(&u7::MAX, &(u7::MAX - u7::ONE))),
    None
  );
  assert_eq!(both!(IntegerMath::gcd(&i7::MIN, &i7::MIN)), u7::new(64));
  assert_eq!(both!(IntegerMath::gcd(&i7::MIN, &i7::ZERO)), u7::new(64));
  assert_eq!(both!(IntegerMath::lcm(&i7::MIN, &i7::ONE)), u7::new(64));
  assert_eq!(both!(IntegerMath::checked_lcm(&i7::MIN, &i7::MAX)), None);
  assert_eq!(
    both!(ExtendedGcd::extended_gcd(&i7::MIN, &i7::ZERO)),
    (u7::new(64), i7::new(-1), i7::ZERO)
  );
  assert_eq!(
    both!(ExtendedGcd::extended_gcd(&i7::MIN, &i7::MIN)),
    (u7::new(64), i7::ZERO, i7::new(-1))
  );
  assert_eq!(
    both!(ExtendedGcd::extended_gcd(&u7::new(25), &u7::new(25))),
    (u7::new(25), i7::ZERO, i7::ONE)
  );
}

/// `lcm` panics in every build with the native multiplication overflow message and reports the
/// caller, regardless of `overflow-checks`.
#[test]
fn lcm_panics_in_every_build_and_reports_the_caller() {
  let msg = panic_of(|| black_box(u8::MAX).strict_mul(2))
    .expect("a panic")
    .0;
  let (a7, b7) = (u7::MAX, u7::MAX - u7::ONE);
  panics_here!(a7.lcm(&b7), msg);
  panics_here!(IntegerMath::lcm(&a7, &b7), msg);
  let (s_min, s_max) = (i7::MIN, i7::MAX);
  panics_here!(s_min.lcm(&s_max), msg);
  panics_here!(IntegerMath::lcm(&s_min, &s_max), msg);
  let (w_a, w_b) = (u256::MAX, u256::MAX - u256::ONE);
  panics_here!(w_a.lcm(&w_b), msg);
  panics_here!(IntegerMath::lcm(&w_a, &w_b), msg);
  let (si_min, si_max) = (i256::MIN, i256::MAX);
  panics_here!(si_min.lcm(&si_max), msg);
  panics_here!(IntegerMath::lcm(&si_min, &si_max), msg);
}

/// Inherent `gcd`, `lcm`, `checked_lcm` and `extended_gcd` evaluate in `const` items across native
/// and array storages.
#[test]
fn gcd_family_in_constant_contexts() {
  const GCD_U7: u7 = u7::new(12).gcd(&u7::new(42));
  const GCD_MIN: u7 = i7::MIN.gcd(&i7::ZERO);
  const LCM_U7: u7 = u7::new(4).lcm(&u7::new(6));
  const CHECKED_LCM_NONE: Option<u7> = u7::MAX.checked_lcm(&u7::new(2));
  const EXT_I7: (u7, i7, i7) = i7::new(12).extended_gcd(&i7::new(42));
  const EXT_U256: (u256, i256, i256) =
    u256::from_limbs([15, 0, 1, 0]).extended_gcd(&u256::from_limbs([25, 0, 1, 0]));
  const EXT_ZERO: (Uint<U0, u8>, Int<U0, i8>, Int<U0, i8>) =
    Uint::<U0, u8>::ZERO.extended_gcd(&Uint::<U0, u8>::ZERO);

  assert_eq!(GCD_U7, u7::new(6));
  assert_eq!(GCD_MIN, u7::new(64));
  assert_eq!(LCM_U7, u7::new(12));
  assert_eq!(CHECKED_LCM_NONE, None);
  assert_eq!(EXT_I7, (u7::new(6), i7::new(-3), i7::new(1)));
  assert_eq!(
    EXT_U256.0.to_big(),
    u256::from_limbs([15, 0, 1, 0]).to_big() * EXT_U256.1.to_big()
      + u256::from_limbs([25, 0, 1, 0]).to_big() * EXT_U256.2.to_big()
  );
  assert_eq!(
    EXT_ZERO,
    (
      Uint::<U0, u8>::ZERO,
      Int::<U0, i8>::ZERO,
      Int::<U0, i8>::ZERO
    )
  );
}
