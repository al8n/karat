//! The integer traits on the ten fixed-width native integers (`u8` to `u128` and `i8` to `i128`):
//! parity of every constant and method against the full-width inline twins (`Uint<UN, uN>` and
//! `Int<UN, iN>`) and against the stable methods of the standard library, bit-field extraction
//! across all 60 valid native `(target, source)` pairs, caller-tracked panics, generic functions
//! instantiated across native, sub-width, wide inline and heap storages, `Wrapping` and
//! `Saturating` inherent items over native types, and method resolution with the traits in scope.

use core::hash::{Hash, Hasher};

use super::*;
use crate::{
  BoundedCastFrom, ByteArray, CheckedCastFrom, FieldOf, FromByteArray, IntegerByteOrder,
  IntegerBytes, IntegerFloat, ModularOps, NativeInteger, RoundingMode, Saturating, TruncateFrom,
  WidenFrom, Wrapping,
};

/// Simple 64-bit FNV-1a hasher to compare `Hash` deterministically.
struct TestHasher(u64);

impl Hasher for TestHasher {
  fn finish(&self) -> u64 {
    self.0
  }

  fn write(&mut self, bytes: &[u8]) {
    for &b in bytes {
      self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
  }
}

fn hash_of<T: Hash>(value: &T) -> u64 {
  let mut h = TestHasher(0xcbf2_9ce4_8422_2325);
  value.hash(&mut h);
  h.finish()
}

/// Deterministic sample values for a native unsigned type above 8 bits: limits, small integers,
/// powers of two with neighbours, and xorshift draws.
macro_rules! uint_samples {
  ($uint:ty) => {{
    let mut values: Vec<$uint> = vec![
      0,
      1,
      2,
      3,
      7,
      10,
      42,
      <$uint>::MAX / 2,
      <$uint>::MAX - 2,
      <$uint>::MAX - 1,
      <$uint>::MAX,
    ];
    for shift in [
      <$uint>::BITS / 4,
      <$uint>::BITS / 2,
      <$uint>::BITS - 2,
      <$uint>::BITS - 1,
    ] {
      let p: $uint = 1 << shift;
      values.extend([p.wrapping_sub(1), p, p.wrapping_add(1)]);
    }
    let draws = match tier() {
      Tier::Full => 10,
      Tier::Debug => 5,
      Tier::Miri => 2,
    };
    let mut state = 0x5eed_cafe_d00d_u64 ^ u64::from(<$uint>::BITS);
    for _ in 0..draws {
      state ^= state >> 12u32;
      state ^= state << 25u32;
      state ^= state >> 27u32;
      let w0 = state.wrapping_mul(0x2545_f491_4f6c_dd1d);
      state ^= state >> 12u32;
      state ^= state << 25u32;
      state ^= state >> 27u32;
      let w1 = state.wrapping_mul(0x2545_f491_4f6c_dd1d);
      let raw = (u128::from(w1) << 64u32) | u128::from(w0);
      values.push(raw as $uint);
    }
    values.sort_unstable();
    values.dedup();
    values
  }};
}

/// Deterministic sample values for a native signed type above 8 bits: limits, small integers of
/// both signs, powers of two with neighbours, and xorshift draws.
macro_rules! int_samples {
  ($int:ty, $uint:ty) => {{
    let mut values: Vec<$int> = vec![
      <$int>::MIN,
      <$int>::MIN + 1,
      <$int>::MIN + 2,
      <$int>::MIN / 2,
      -42,
      -10,
      -7,
      -3,
      -2,
      -1,
      0,
      1,
      2,
      3,
      7,
      10,
      42,
      <$int>::MAX / 2,
      <$int>::MAX - 2,
      <$int>::MAX - 1,
      <$int>::MAX,
    ];
    for shift in [<$int>::BITS / 4, <$int>::BITS / 2, <$int>::BITS - 2] {
      let p: $int = 1 << shift;
      values.extend([p - 1, p, p.saturating_add(1), -p - 1, -p, -p + 1]);
    }
    let draws = match tier() {
      Tier::Full => 10,
      Tier::Debug => 5,
      Tier::Miri => 2,
    };
    let mut state = 0x9e37_79b9_7f4a_u64 ^ u64::from(<$int>::BITS);
    for _ in 0..draws {
      state ^= state >> 12u32;
      state ^= state << 25u32;
      state ^= state >> 27u32;
      let w0 = state.wrapping_mul(0x2545_f491_4f6c_dd1d);
      state ^= state >> 12u32;
      state ^= state << 25u32;
      state ^= state >> 27u32;
      let w1 = state.wrapping_mul(0x2545_f491_4f6c_dd1d);
      let raw = (u128::from(w1) << 64u32) | u128::from(w0);
      values.push((raw as $uint) as $int);
    }
    values.sort_unstable();
    values.dedup();
    values
  }};
}

/// Checks every shared trait (`FixedInteger`, `ConstFixedInteger`, `IntegerOne`,
/// `ConstIntegerOne`, `NativeInteger`, `IntegerAssign`, `OverflowingOps`, `CheckedOps`,
/// `WrappingOps`, `SaturatingOps`, `StrictOps`, `UncheckedOps`, `IntegerMath`, `ExtendedGcd`,
/// `ModularOps`, `IntegerBits`, `IntegerBytes`, `ByteArray`, `FromByteArray`, `IntegerByteOrder`,
/// `IntegerFloat`) on `$ty` against `$twin` and against std's stable inherent methods.
macro_rules! check_common_native {
  ($ty:ty, $twin:ty, $mag:ty, $coeff:ty, $signed:literal, $values:expr, $pairs:expr) => {{
    type T = $ty;
    type Twin = $twin;
    let values: Vec<T> = $values;
    let pairs: Vec<(T, T)> = $pairs;

    // Constants and constructors.
    assert_eq!(<T as FixedInteger>::BITS, T::BITS);
    assert_eq!(<T as FixedInteger>::BITS, Twin::BITS);
    assert_eq!(<T as FixedInteger>::SIGNED, $signed);
    assert_eq!(<T as FixedInteger>::SIGNED, Twin::SIGNED);
    assert_eq!(<T as FixedInteger>::zero(), 0);
    assert_eq!(<T as FixedInteger>::min_value(), T::MIN);
    assert_eq!(<T as FixedInteger>::max_value(), T::MAX);
    assert_eq!(<T as ConstFixedInteger>::ZERO, 0);
    assert_eq!(<T as ConstFixedInteger>::MIN, T::MIN);
    assert_eq!(<T as ConstFixedInteger>::MAX, T::MAX);
    assert_eq!(<T as IntegerOne>::one(), 1);
    assert_eq!(<T as ConstIntegerOne>::ONE, 1);
    assert_eq!(<T as IntegerBytes>::BYTES, Twin::BYTES);
    assert_eq!(T::default(), <T as FixedInteger>::zero());

    let amounts = shift_amounts(T::BITS);
    let exps: &[u32] = if tier().is_miri() {
      &[0, 1, 2, 5]
    } else {
      &[0, 1, 2, 3, 7, 16, T::BITS, u32::MAX]
    };

    for &x in &values {
      let tx = Twin::new(x);
      assert_eq!(<T as NativeInteger>::new(x), x);
      assert_eq!(<T as NativeInteger>::try_new(x), Ok(x));
      assert_eq!(NativeInteger::value(x), x);
      assert_eq!(FixedInteger::is_zero(&x), tx.is_zero());
      assert_eq!(FixedInteger::is_zero(&x), x == 0);
      assert_eq!(FixedInteger::is_one(&x), tx.is_one());
      assert_eq!(FixedInteger::is_one(&x), x == 1);

      // Text parsing & formatting parity.
      for radix in [2u32, 8, 10, 16, 36] {
        #[cfg(any(feature = "std", feature = "alloc"))]
        {
          let text = FixedInteger::to_str_radix(&x, radix);
          assert_eq!(text, tx.to_str_radix(radix));
          assert_eq!(<T as FixedInteger>::from_str_radix(&text, radix), Ok(x));
        }
        let dec = x.to_string();
        if radix == 10 {
          assert_eq!(<T as FixedInteger>::from_str_radix(&dec, 10), Ok(x));
          assert_eq!(
            <T as FixedInteger>::from_str_radix(&dec, 10),
            T::from_str_radix(&dec, 10)
          );
        }
      }
      for bad in [
        "",
        "+",
        "-",
        "zz",
        "99999999999999999999999999999999999999999",
      ] {
        assert_eq!(
          <T as FixedInteger>::from_str_radix(bad, 10),
          Twin::from_str_radix(bad, 10).map(Twin::value)
        );
        assert_eq!(
          <T as FixedInteger>::from_str_radix(bad, 10),
          T::from_str_radix(bad, 10)
        );
      }

      // Unary overflowing / checked / wrapping / strict neg.
      let (ov_neg, ov_flag) = OverflowingOps::overflowing_neg(&x);
      assert_eq!((Twin::new(ov_neg), ov_flag), tx.overflowing_neg());
      assert_eq!((ov_neg, ov_flag), x.overflowing_neg());
      assert_eq!(
        CheckedOps::checked_neg(&x),
        tx.checked_neg().map(Twin::value)
      );
      assert_eq!(CheckedOps::checked_neg(&x), x.checked_neg());
      assert_eq!(WrappingOps::wrapping_neg(&x), tx.wrapping_neg().value());
      assert_eq!(WrappingOps::wrapping_neg(&x), x.wrapping_neg());
      if !ov_flag {
        assert_eq!(StrictOps::strict_neg(&x), tx.strict_neg().value());
        assert_eq!(StrictOps::strict_neg(&x), x.strict_neg());
      }

      // Shifts (including UncheckedOps::unchecked_shl / unchecked_shr via shifts_through_traits).
      let native_shifts = shifts::shifts_through_traits(&x, &amounts, |&v| v);
      let twin_shifts = shifts::shifts_through_traits(&tx, &amounts, |v| v.value());
      assert_eq!(native_shifts, twin_shifts);
      for &n in &amounts {
        assert_eq!(OverflowingOps::overflowing_shl(&x, n), x.overflowing_shl(n));
        assert_eq!(OverflowingOps::overflowing_shr(&x, n), x.overflowing_shr(n));
        assert_eq!(CheckedOps::checked_shl(&x, n), x.checked_shl(n));
        assert_eq!(CheckedOps::checked_shr(&x, n), x.checked_shr(n));
        assert_eq!(WrappingOps::wrapping_shl(&x, n), x.wrapping_shl(n));
        assert_eq!(WrappingOps::wrapping_shr(&x, n), x.wrapping_shr(n));
        assert_eq!(IntegerBits::rotate_left(&x, n), x.rotate_left(n));
        assert_eq!(IntegerBits::rotate_right(&x, n), x.rotate_right(n));
        assert_eq!(
          IntegerBits::unbounded_shl(&x, n),
          tx.unbounded_shl(n).value()
        );
        assert_eq!(IntegerBits::unbounded_shl(&x, n), x.unbounded_shl(n));
        assert_eq!(
          IntegerBits::unbounded_shr(&x, n),
          tx.unbounded_shr(n).value()
        );
        assert_eq!(IntegerBits::unbounded_shr(&x, n), x.unbounded_shr(n));
        assert_eq!(
          IntegerBits::shl_exact(&x, n),
          tx.shl_exact(n).map(Twin::value)
        );
        assert_eq!(
          IntegerBits::shr_exact(&x, n),
          tx.shr_exact(n).map(Twin::value)
        );
        assert_eq!(IntegerBits::bit(&x, n), tx.bit(n));
        if n < T::BITS {
          assert_eq!(StrictOps::strict_shl(&x, n), x.strict_shl(n));
          assert_eq!(StrictOps::strict_shr(&x, n), x.strict_shr(n));
          for flag in [false, true] {
            let mut copy = x;
            let mut tcopy = tx;
            IntegerBits::set_bit(&mut copy, n, flag);
            tcopy.set_bit(n, flag);
            assert_eq!(copy, tcopy.value());
          }
        }
      }

      // Bit counts, highest/lowest one, reverse_bits.
      assert_eq!(IntegerBits::count_ones(&x), tx.count_ones());
      assert_eq!(IntegerBits::count_ones(&x), x.count_ones());
      assert_eq!(IntegerBits::count_zeros(&x), tx.count_zeros());
      assert_eq!(IntegerBits::count_zeros(&x), x.count_zeros());
      assert_eq!(IntegerBits::leading_zeros(&x), tx.leading_zeros());
      assert_eq!(IntegerBits::leading_zeros(&x), x.leading_zeros());
      assert_eq!(IntegerBits::trailing_zeros(&x), tx.trailing_zeros());
      assert_eq!(IntegerBits::trailing_zeros(&x), x.trailing_zeros());
      assert_eq!(IntegerBits::leading_ones(&x), tx.leading_ones());
      assert_eq!(IntegerBits::leading_ones(&x), x.leading_ones());
      assert_eq!(IntegerBits::trailing_ones(&x), tx.trailing_ones());
      assert_eq!(IntegerBits::trailing_ones(&x), x.trailing_ones());
      assert_eq!(IntegerBits::highest_one(&x), tx.highest_one());
      assert_eq!(IntegerBits::lowest_one(&x), tx.lowest_one());
      assert_eq!(
        IntegerBits::isolate_highest_one(&x),
        tx.isolate_highest_one().value()
      );
      assert_eq!(
        IntegerBits::isolate_lowest_one(&x),
        tx.isolate_lowest_one().value()
      );
      assert_eq!(IntegerBits::reverse_bits(&x), tx.reverse_bits().value());
      assert_eq!(IntegerBits::reverse_bits(&x), x.reverse_bits());

      // Powers, roots, logs.
      for &e in exps {
        let (p, po) = OverflowingOps::overflowing_pow(&x, e);
        assert_eq!((Twin::new(p), po), tx.overflowing_pow(e));
        assert_eq!((p, po), x.overflowing_pow(e));
        assert_eq!(
          CheckedOps::checked_pow(&x, e),
          tx.checked_pow(e).map(Twin::value)
        );
        assert_eq!(CheckedOps::checked_pow(&x, e), x.checked_pow(e));
        assert_eq!(WrappingOps::wrapping_pow(&x, e), tx.wrapping_pow(e).value());
        assert_eq!(WrappingOps::wrapping_pow(&x, e), x.wrapping_pow(e));
        assert_eq!(
          SaturatingOps::saturating_pow(&x, e),
          tx.saturating_pow(e).value()
        );
        assert_eq!(SaturatingOps::saturating_pow(&x, e), x.saturating_pow(e));
        if !po {
          assert_eq!(StrictOps::strict_pow(&x, e), tx.strict_pow(e).value());
          assert_eq!(StrictOps::strict_pow(&x, e), x.strict_pow(e));
          assert_eq!(IntegerMath::pow(&x, e), tx.pow(e).value());
          assert_eq!(IntegerMath::pow(&x, e), x.pow(e));
        }
      }
      for degree in [0u32, 1, 2, 3, 4, 7] {
        let r = IntegerMath::checked_nth_root(&x, degree);
        assert_eq!(r, tx.checked_nth_root(degree).map(Twin::value));
        if r.is_some() {
          assert_eq!(
            IntegerMath::nth_root(&x, degree),
            tx.nth_root(degree).value()
          );
        }
      }
      if tx.checked_nth_root(2).is_some() {
        assert_eq!(IntegerMath::isqrt(&x), tx.isqrt().value());
        assert_eq!(IntegerMath::isqrt(&x), x.isqrt());
      }
      assert_eq!(IntegerMath::checked_ilog2(&x), tx.checked_ilog2());
      assert_eq!(IntegerMath::checked_ilog2(&x), x.checked_ilog2());
      assert_eq!(IntegerMath::checked_ilog10(&x), tx.checked_ilog10());
      assert_eq!(IntegerMath::checked_ilog10(&x), x.checked_ilog10());
      if IntegerMath::checked_ilog2(&x).is_some() {
        assert_eq!(IntegerMath::ilog2(&x), tx.ilog2());
        assert_eq!(IntegerMath::ilog2(&x), x.ilog2());
        assert_eq!(IntegerMath::ilog10(&x), tx.ilog10());
        assert_eq!(IntegerMath::ilog10(&x), x.ilog10());
      }

      // Bytes, byte arrays, byte order.
      for idx in 0..Twin::BYTES {
        assert_eq!(IntegerBytes::byte(&x, idx), tx.byte(idx));
      }
      let le_arr = ByteArray::to_le_bytes(&x);
      let be_arr = ByteArray::to_be_bytes(&x);
      let ne_arr = ByteArray::to_ne_bytes(&x);
      assert_eq!(le_arr, x.to_le_bytes());
      assert_eq!(be_arr, x.to_be_bytes());
      assert_eq!(ne_arr, x.to_ne_bytes());
      assert_eq!(le_arr, tx.to_le_bytes());
      assert_eq!(be_arr, tx.to_be_bytes());
      assert_eq!(ne_arr, tx.to_ne_bytes());
      assert_eq!(<T as ByteArray>::checked_from_le_bytes(le_arr), Some(x));
      assert_eq!(<T as ByteArray>::checked_from_be_bytes(be_arr), Some(x));
      assert_eq!(<T as ByteArray>::checked_from_ne_bytes(ne_arr), Some(x));
      assert_eq!(<T as FromByteArray>::from_le_bytes(le_arr), x);
      assert_eq!(<T as FromByteArray>::from_be_bytes(be_arr), x);
      assert_eq!(<T as FromByteArray>::from_ne_bytes(ne_arr), x);

      let mut buf = vec![0u8; Twin::BYTES + 2];
      assert_eq!(IntegerBytes::copy_le_bytes_to(&x, &mut buf), Twin::BYTES);
      assert_eq!(&buf[..Twin::BYTES], le_arr.as_slice());
      assert_eq!(IntegerBytes::copy_be_bytes_to(&x, &mut buf), Twin::BYTES);
      assert_eq!(&buf[..Twin::BYTES], be_arr.as_slice());
      let mut short = vec![0u8; Twin::BYTES - 1];
      assert_eq!(IntegerBytes::checked_copy_le_bytes_to(&x, &mut short), None);
      assert_eq!(IntegerBytes::checked_copy_be_bytes_to(&x, &mut short), None);
      assert_eq!(<T as IntegerBytes>::checked_from_le_slice(&le_arr), Some(x));
      assert_eq!(<T as IntegerBytes>::checked_from_be_slice(&be_arr), Some(x));
      assert_eq!(<T as IntegerBytes>::strict_from_le_slice(&le_arr), x);
      assert_eq!(<T as IntegerBytes>::strict_from_be_slice(&be_arr), x);

      #[cfg(any(feature = "std", feature = "alloc"))]
      {
        assert_eq!(IntegerBytes::to_le_bytes_vec(&x), tx.to_le_bytes_vec());
        assert_eq!(IntegerBytes::to_be_bytes_vec(&x), tx.to_be_bytes_vec());
        assert_eq!(
          IntegerBytes::to_le_bytes_trimmed_vec(&x),
          tx.to_le_bytes_trimmed_vec()
        );
        assert_eq!(
          IntegerBytes::to_be_bytes_trimmed_vec(&x),
          tx.to_be_bytes_trimmed_vec()
        );
      }

      assert_eq!(IntegerByteOrder::swap_bytes(&x), x.swap_bytes());
      assert_eq!(IntegerByteOrder::swap_bytes(&x), tx.swap_bytes().value());
      assert_eq!(IntegerByteOrder::to_be(&x), x.to_be());
      assert_eq!(IntegerByteOrder::to_le(&x), x.to_le());
      assert_eq!(<T as IntegerByteOrder>::from_be(x), T::from_be(x));
      assert_eq!(<T as IntegerByteOrder>::from_le(x), T::from_le(x));

      // Floats.
      assert_eq!(IntegerFloat::to_f64(&x).to_bits(), tx.to_f64().to_bits());
      assert_eq!(IntegerFloat::to_f64(&x).to_bits(), (x as f64).to_bits());
      assert_eq!(IntegerFloat::to_f32(&x).to_bits(), tx.to_f32().to_bits());
      assert_eq!(IntegerFloat::to_f32(&x).to_bits(), (x as f32).to_bits());
    }

    // Overlong byte slices against twin.
    for slice in [
      &[][..],
      &[0u8][..],
      &[0xffu8; 17][..],
      &[1u8; 17][..],
      &[0x80u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1][..],
    ] {
      assert_eq!(
        <T as IntegerBytes>::checked_from_le_slice(slice),
        Twin::checked_from_le_slice(slice).map(Twin::value)
      );
      assert_eq!(
        <T as IntegerBytes>::checked_from_be_slice(slice),
        Twin::checked_from_be_slice(slice).map(Twin::value)
      );
      assert_eq!(
        <T as IntegerBytes>::wrapping_from_le_slice(slice),
        Twin::wrapping_from_le_slice(slice).value()
      );
      assert_eq!(
        <T as IntegerBytes>::wrapping_from_be_slice(slice),
        Twin::wrapping_from_be_slice(slice).value()
      );
      let (ole, of_le) = <T as IntegerBytes>::overflowing_from_le_slice(slice);
      let (tole, tof_le) = Twin::overflowing_from_le_slice(slice);
      assert_eq!((ole, of_le), (tole.value(), tof_le));
      let (obe, of_be) = <T as IntegerBytes>::overflowing_from_be_slice(slice);
      let (tobe, tof_be) = Twin::overflowing_from_be_slice(slice);
      assert_eq!((obe, of_be), (tobe.value(), tof_be));
      assert_eq!(
        <T as IntegerBytes>::saturating_from_le_slice(slice),
        Twin::saturating_from_le_slice(slice).value()
      );
      assert_eq!(
        <T as IntegerBytes>::saturating_from_be_slice(slice),
        Twin::saturating_from_be_slice(slice).value()
      );
    }

    // Float-to-integer conversions across finite, fractional, out-of-range, infinite and NaN.
    for f in [
      0.0f64,
      -0.0,
      1.0,
      -1.0,
      2.5,
      -2.5,
      127.0,
      127.5,
      128.0,
      -128.0,
      -128.5,
      255.0,
      255.5,
      256.0,
      1e40,
      -1e40,
      f64::INFINITY,
      f64::NEG_INFINITY,
      f64::NAN,
    ] {
      assert_eq!(
        <T as IntegerFloat>::checked_from_f64(f),
        Twin::checked_from_f64(f).map(Twin::value)
      );
      assert_eq!(
        <T as IntegerFloat>::saturating_from_f64(f),
        Twin::saturating_from_f64(f).value()
      );
      assert_eq!(
        <T as IntegerFloat>::exact_from_f64(f),
        Twin::exact_from_f64(f).map(Twin::value)
      );
      if <T as IntegerFloat>::checked_from_f64(f).is_some() {
        assert_eq!(
          <T as IntegerFloat>::strict_from_f64(f),
          Twin::strict_from_f64(f).value()
        );
      }
      for mode in bigint::MODES {
        assert_eq!(
          <T as IntegerFloat>::round_from_f64(f, mode),
          Twin::round_from_f64(f, mode).map(Twin::value)
        );
      }
      let f32_val = f as f32;
      assert_eq!(
        <T as IntegerFloat>::checked_from_f32(f32_val),
        Twin::checked_from_f32(f32_val).map(Twin::value)
      );
      assert_eq!(
        <T as IntegerFloat>::saturating_from_f32(f32_val),
        Twin::saturating_from_f32(f32_val).value()
      );
      assert_eq!(
        <T as IntegerFloat>::exact_from_f32(f32_val),
        Twin::exact_from_f32(f32_val).map(Twin::value)
      );
      if <T as IntegerFloat>::checked_from_f32(f32_val).is_some() {
        assert_eq!(
          <T as IntegerFloat>::strict_from_f32(f32_val),
          Twin::strict_from_f32(f32_val).value()
        );
      }
      for mode in bigint::MODES {
        assert_eq!(
          <T as IntegerFloat>::round_from_f32(f32_val, mode),
          Twin::round_from_f32(f32_val, mode).map(Twin::value)
        );
      }
    }

    // Binary operations across pairs.
    for &(a, b) in &pairs {
      let (ta, tb) = (Twin::new(a), Twin::new(b));

      let (sum, sum_ov) = OverflowingOps::overflowing_add(&a, &b);
      assert_eq!((Twin::new(sum), sum_ov), ta.overflowing_add(&tb));
      assert_eq!((sum, sum_ov), a.overflowing_add(b));
      assert_eq!(CheckedOps::checked_add(&a, &b), a.checked_add(b));
      assert_eq!(WrappingOps::wrapping_add(&a, &b), a.wrapping_add(b));
      assert_eq!(SaturatingOps::saturating_add(&a, &b), a.saturating_add(b));
      if !sum_ov {
        assert_eq!(StrictOps::strict_add(&a, &b), ta.strict_add(&tb).value());
        assert_eq!(StrictOps::strict_add(&a, &b), a.strict_add(b));
      }

      let (diff, diff_ov) = OverflowingOps::overflowing_sub(&a, &b);
      assert_eq!((Twin::new(diff), diff_ov), ta.overflowing_sub(&tb));
      assert_eq!((diff, diff_ov), a.overflowing_sub(b));
      assert_eq!(CheckedOps::checked_sub(&a, &b), a.checked_sub(b));
      assert_eq!(WrappingOps::wrapping_sub(&a, &b), a.wrapping_sub(b));
      assert_eq!(SaturatingOps::saturating_sub(&a, &b), a.saturating_sub(b));
      if !diff_ov {
        assert_eq!(StrictOps::strict_sub(&a, &b), ta.strict_sub(&tb).value());
        assert_eq!(StrictOps::strict_sub(&a, &b), a.strict_sub(b));
      }

      let (prod, prod_ov) = OverflowingOps::overflowing_mul(&a, &b);
      assert_eq!((Twin::new(prod), prod_ov), ta.overflowing_mul(&tb));
      assert_eq!((prod, prod_ov), a.overflowing_mul(b));
      assert_eq!(CheckedOps::checked_mul(&a, &b), a.checked_mul(b));
      assert_eq!(WrappingOps::wrapping_mul(&a, &b), a.wrapping_mul(b));
      assert_eq!(SaturatingOps::saturating_mul(&a, &b), a.saturating_mul(b));
      if !prod_ov {
        assert_eq!(StrictOps::strict_mul(&a, &b), ta.strict_mul(&tb).value());
        assert_eq!(StrictOps::strict_mul(&a, &b), a.strict_mul(b));
      }

      assert_eq!(CheckedOps::checked_div(&a, &b), a.checked_div(b));
      assert_eq!(CheckedOps::checked_rem(&a, &b), a.checked_rem(b));
      assert_eq!(
        CheckedOps::checked_div_euclid(&a, &b),
        a.checked_div_euclid(b)
      );
      assert_eq!(
        CheckedOps::checked_rem_euclid(&a, &b),
        a.checked_rem_euclid(b)
      );
      assert_eq!(
        CheckedOps::checked_next_multiple_of(&a, &b),
        ta.checked_next_multiple_of(&tb).map(Twin::value)
      );
      assert_eq!(
        CheckedOps::checked_div_exact(&a, &b),
        ta.checked_div_exact(&tb).map(Twin::value)
      );

      if b != 0 {
        let (qd, qd_ov) = OverflowingOps::overflowing_div(&a, &b);
        assert_eq!((qd, qd_ov), a.overflowing_div(b));
        assert_eq!((Twin::new(qd), qd_ov), ta.overflowing_div(&tb));
        let (rd, rd_ov) = OverflowingOps::overflowing_rem(&a, &b);
        assert_eq!((rd, rd_ov), a.overflowing_rem(b));
        let (qe, qe_ov) = OverflowingOps::overflowing_div_euclid(&a, &b);
        assert_eq!((qe, qe_ov), a.overflowing_div_euclid(b));
        let (re, re_ov) = OverflowingOps::overflowing_rem_euclid(&a, &b);
        assert_eq!((re, re_ov), a.overflowing_rem_euclid(b));
        assert_eq!(WrappingOps::wrapping_div(&a, &b), a.wrapping_div(b));
        assert_eq!(WrappingOps::wrapping_rem(&a, &b), a.wrapping_rem(b));
        assert_eq!(
          WrappingOps::wrapping_div_euclid(&a, &b),
          a.wrapping_div_euclid(b)
        );
        assert_eq!(
          WrappingOps::wrapping_rem_euclid(&a, &b),
          a.wrapping_rem_euclid(b)
        );
        assert_eq!(SaturatingOps::saturating_div(&a, &b), a.saturating_div(b));
        if !qd_ov {
          assert_eq!(StrictOps::strict_div(&a, &b), ta.strict_div(&tb).value());
          assert_eq!(StrictOps::strict_div(&a, &b), a.strict_div(b));
          assert_eq!(StrictOps::strict_rem(&a, &b), ta.strict_rem(&tb).value());
          assert_eq!(StrictOps::strict_rem(&a, &b), a.strict_rem(b));
          assert_eq!(IntegerMath::div_floor(&a, &b), ta.div_floor(&tb).value());
          assert_eq!(IntegerMath::div_ceil(&a, &b), ta.div_ceil(&tb).value());
          assert_eq!(
            IntegerMath::div_exact(&a, &b),
            ta.div_exact(&tb).map(Twin::value)
          );
        }
        if !qe_ov {
          assert_eq!(
            StrictOps::strict_div_euclid(&a, &b),
            ta.strict_div_euclid(&tb).value()
          );
          assert_eq!(StrictOps::strict_div_euclid(&a, &b), a.strict_div_euclid(b));
          assert_eq!(
            StrictOps::strict_rem_euclid(&a, &b),
            ta.strict_rem_euclid(&tb).value()
          );
          assert_eq!(StrictOps::strict_rem_euclid(&a, &b), a.strict_rem_euclid(b));
          assert_eq!(IntegerMath::div_euclid(&a, &b), a.div_euclid(b));
          assert_eq!(IntegerMath::rem_euclid(&a, &b), a.rem_euclid(b));
        }
        if CheckedOps::checked_next_multiple_of(&a, &b).is_some() {
          assert_eq!(
            IntegerMath::next_multiple_of(&a, &b),
            ta.next_multiple_of(&tb).value()
          );
        }
      }

      // Logs, midpoint, abs_diff, gcd, lcm, extended_gcd.
      assert_eq!(IntegerMath::checked_ilog(&a, &b), ta.checked_ilog(&tb));
      assert_eq!(IntegerMath::checked_ilog(&a, &b), a.checked_ilog(b));
      if IntegerMath::checked_ilog(&a, &b).is_some() {
        assert_eq!(IntegerMath::ilog(&a, &b), a.ilog(b));
      }
      assert_eq!(IntegerMath::midpoint(&a, &b), ta.midpoint(&tb).value());
      assert_eq!(IntegerMath::midpoint(&a, &b), a.midpoint(b));
      let ad: $mag = IntegerMath::abs_diff(&a, &b);
      assert_eq!(ad, ta.abs_diff(&tb).value());
      assert_eq!(ad, a.abs_diff(b));

      let g: $mag = IntegerMath::gcd(&a, &b);
      assert_eq!(g, ta.gcd(&tb).value());
      let clcm = IntegerMath::checked_lcm(&a, &b);
      assert_eq!(clcm, ta.checked_lcm(&tb).map(|m| m.value()));
      if let Some(expected_lcm) = clcm {
        assert_eq!(IntegerMath::lcm(&a, &b), expected_lcm);
      }
      let (eg, ex, ey): ($mag, $coeff, $coeff) = ExtendedGcd::extended_gcd(&a, &b);
      let (teg, tex, tey) = ta.extended_gcd(&tb);
      assert_eq!((eg, ex, ey), (teg.value(), tex.value(), tey.value()));

      // ModularOpschecked forms for every pair (with `b` as modulus, including zero!).
      assert_eq!(
        ModularOps::checked_reduce_mod(&a, &b),
        ta.checked_reduce_mod(&tb).map(Twin::value)
      );
      assert_eq!(
        ModularOps::checked_neg_mod(&a, &b),
        ta.checked_neg_mod(&tb).map(Twin::value)
      );
      assert_eq!(
        ModularOps::checked_inv_mod(&a, &b),
        ta.checked_inv_mod(&tb).map(Twin::value)
      );
      if b != 0 {
        assert_eq!(ModularOps::reduce_mod(&a, &b), ta.reduce_mod(&tb).value());
        assert_eq!(ModularOps::neg_mod(&a, &b), ta.neg_mod(&tb).value());
        assert_eq!(
          ModularOps::inv_mod(&a, &b),
          ta.inv_mod(&tb).map(Twin::value)
        );
      }
    }

    // ModularOps 3-operand methods on a compact subset of `(a, b, m)`.
    let mod_subset: Vec<T> = values.iter().copied().take(8).collect();
    for &a in &mod_subset {
      let ta = Twin::new(a);
      for &b in &mod_subset {
        let tb = Twin::new(b);
        for &m in &mod_subset {
          let tm = Twin::new(m);
          assert_eq!(
            ModularOps::checked_add_mod(&a, &b, &m),
            ta.checked_add_mod(&tb, &tm).map(Twin::value)
          );
          assert_eq!(
            ModularOps::checked_sub_mod(&a, &b, &m),
            ta.checked_sub_mod(&tb, &tm).map(Twin::value)
          );
          assert_eq!(
            ModularOps::checked_mul_mod(&a, &b, &m),
            ta.checked_mul_mod(&tb, &tm).map(Twin::value)
          );
          assert_eq!(
            ModularOps::checked_pow_mod(&a, &b, &m),
            ta.checked_pow_mod(&tb, &tm).map(Twin::value)
          );
          if m != 0 {
            assert_eq!(
              ModularOps::add_mod(&a, &b, &m),
              ta.add_mod(&tb, &tm).value()
            );
            assert_eq!(
              ModularOps::sub_mod(&a, &b, &m),
              ta.sub_mod(&tb, &tm).value()
            );
            assert_eq!(
              ModularOps::mul_mod(&a, &b, &m),
              ta.mul_mod(&tb, &tm).value()
            );
            if ModularOps::checked_pow_mod(&a, &b, &m).is_some() {
              assert_eq!(
                ModularOps::pow_mod(&a, &b, &m),
                ta.pow_mod(&tb, &tm).value()
              );
            }
          }
        }
      }
    }
  }};
}

/// Checks `UnsignedFixedInteger`, `UnsignedMath`, `UnsignedBits`, `UnsignedDigits` and
/// `UncheckedOps` on `$uint` against `Uint<$bits, $uint>` and std.
macro_rules! check_unsigned_native {
  ($uint:ty, $int:ty, $bits:ty, $values:expr, $pairs:expr) => {{
    type U = $uint;
    type Twin = Uint<$bits, $uint>;
    type SignedTwin = Int<$bits, $int>;
    let values: Vec<U> = $values;
    let pairs: Vec<(U, U)> = $pairs;

    check_common_native!(
      $uint,
      Uint<$bits, $uint>,
      $uint,
      $int,
      false,
      values.clone(),
      pairs.clone()
    );

    let unchecked_subset = unchecked_sample(&values, 0);
    check_unchecked!(unchecked_subset);

    for &x in &values {
      let tx = Twin::new(x);
      assert_eq!(UnsignedBits::bit_width(&x), tx.bit_width());
      assert_eq!(UnsignedBits::cast_signed(x), tx.cast_signed().value());
      assert_eq!(UnsignedBits::cast_signed(x), x.cast_signed());
      assert_eq!(
        UnsignedBits::checked_cast_signed(x),
        tx.checked_cast_signed().map(SignedTwin::value)
      );
      assert_eq!(
        UnsignedBits::saturating_cast_signed(x),
        tx.saturating_cast_signed().value()
      );
      if UnsignedBits::checked_cast_signed(x).is_some() {
        assert_eq!(
          UnsignedBits::strict_cast_signed(x),
          tx.strict_cast_signed().value()
        );
      }

      assert_eq!(UnsignedMath::is_power_of_two(&x), tx.is_power_of_two());
      assert_eq!(UnsignedMath::is_power_of_two(&x), x.is_power_of_two());
      assert_eq!(
        UnsignedMath::checked_next_power_of_two(&x),
        tx.checked_next_power_of_two().map(Twin::value)
      );
      assert_eq!(
        UnsignedMath::checked_next_power_of_two(&x),
        x.checked_next_power_of_two()
      );
      assert_eq!(
        UnsignedMath::wrapping_next_power_of_two(&x),
        tx.wrapping_next_power_of_two().value()
      );
      if UnsignedMath::checked_next_power_of_two(&x).is_some() {
        assert_eq!(
          UnsignedMath::next_power_of_two(&x),
          tx.next_power_of_two().value()
        );
        assert_eq!(UnsignedMath::next_power_of_two(&x), x.next_power_of_two());
      }
      assert_eq!(UnsignedMath::inv_ring(&x), tx.inv_ring().map(Twin::value));

      // UnsignedDigits.
      for base in [2u64, 10, (1u64 << 32u32) + 1, u64::MAX] {
        let le: Vec<u64> = UnsignedDigits::to_base_le(&x, base).collect();
        let tle: Vec<u64> = tx.to_base_le(base).collect();
        assert_eq!(le, tle);
        assert_eq!(
          <U as UnsignedDigits>::checked_from_base_le(le.iter().copied(), base),
          Some(x)
        );
        assert_eq!(
          <U as UnsignedDigits>::checked_from_base_be(le.iter().rev().copied(), base),
          Some(x)
        );
        #[cfg(any(feature = "std", feature = "alloc"))]
        {
          let be: Vec<u64> = UnsignedDigits::to_base_be(&x, base).collect();
          let tbe: Vec<u64> = tx.to_base_be(base).collect();
          assert_eq!(be, tbe);
        }
      }
      let rad256: Vec<u8> = UnsignedDigits::to_base_le(&x, 256)
        .map(|d| d as u8)
        .collect();
      assert_eq!(
        <U as UnsignedDigits>::checked_from_radix_le(&rad256, 256),
        Some(x)
      );
      let mut rad256_be = rad256;
      rad256_be.reverse();
      assert_eq!(
        <U as UnsignedDigits>::checked_from_radix_be(&rad256_be, 256),
        Some(x)
      );
      #[cfg(any(feature = "std", feature = "alloc"))]
      for radix in [2u32, 10, 58, 256] {
        assert_eq!(
          UnsignedDigits::to_radix_be(&x, radix),
          tx.to_radix_be(radix)
        );
        assert_eq!(
          UnsignedDigits::to_radix_le(&x, radix),
          tx.to_radix_le(radix)
        );
      }
    }

    let over = vec![255u8; Twin::BYTES + 1];
    assert_eq!(
      <U as UnsignedDigits>::checked_from_radix_be(&over, 256),
      None
    );
    assert_eq!(
      <U as UnsignedDigits>::checked_from_radix_le(&over, 256),
      None
    );
    assert_eq!(
      <U as UnsignedDigits>::checked_from_base_be([10u64], 10),
      None
    );
    assert_eq!(
      <U as UnsignedDigits>::checked_from_base_le([10u64], 10),
      None
    );

    for &(a, b) in &pairs {
      let (ta, tb) = (Twin::new(a), Twin::new(b));
      assert_eq!(UnsignedMath::is_multiple_of(&a, &b), ta.is_multiple_of(&tb));
      assert_eq!(UnsignedMath::is_multiple_of(&a, &b), a.is_multiple_of(b));
      if b != 0 {
        assert_eq!(IntegerMath::div_ceil(&a, &b), a.div_ceil(b));
        assert_eq!(
          CheckedOps::checked_next_multiple_of(&a, &b),
          a.checked_next_multiple_of(b)
        );
      }
      for carry in [false, true] {
        let (ca, ca_ov) = UnsignedFixedInteger::carrying_add(&a, &b, carry);
        assert_eq!((Twin::new(ca), ca_ov), ta.carrying_add(&tb, carry));
        assert_eq!((ca, ca_ov), a.carrying_add(b, carry));
        let (bs, bs_ov) = UnsignedFixedInteger::borrowing_sub(&a, &b, carry);
        assert_eq!((Twin::new(bs), bs_ov), ta.borrowing_sub(&tb, carry));
        assert_eq!((bs, bs_ov), a.borrowing_sub(b, carry));
      }
      assert_eq!(
        UnsignedFixedInteger::checked_signed_diff(&a, &b),
        ta.checked_signed_diff(&tb).map(SignedTwin::value)
      );
      assert_eq!(
        UnsignedFixedInteger::checked_signed_diff(&a, &b),
        a.checked_signed_diff(b)
      );

      let bs: $int = b.cast_signed();
      let tbs = SignedTwin::new(bs);
      assert_eq!(
        UnsignedFixedInteger::checked_add_signed(&a, &bs),
        ta.checked_add_signed(&tbs).map(Twin::value)
      );
      assert_eq!(
        UnsignedFixedInteger::checked_add_signed(&a, &bs),
        a.checked_add_signed(bs)
      );
      let (oas, oas_ov) = UnsignedFixedInteger::overflowing_add_signed(&a, &bs);
      assert_eq!((Twin::new(oas), oas_ov), ta.overflowing_add_signed(&tbs));
      assert_eq!((oas, oas_ov), a.overflowing_add_signed(bs));
      assert_eq!(
        UnsignedFixedInteger::wrapping_add_signed(&a, &bs),
        a.wrapping_add_signed(bs)
      );
      assert_eq!(
        UnsignedFixedInteger::saturating_add_signed(&a, &bs),
        a.saturating_add_signed(bs)
      );
      if !oas_ov {
        assert_eq!(
          UnsignedFixedInteger::strict_add_signed(&a, &bs),
          ta.strict_add_signed(&tbs).value()
        );
        assert_eq!(
          UnsignedFixedInteger::strict_add_signed(&a, &bs),
          a.strict_add_signed(bs)
        );
      }

      assert_eq!(
        UnsignedFixedInteger::checked_sub_signed(&a, &bs),
        ta.checked_sub_signed(&tbs).map(Twin::value)
      );
      assert_eq!(
        UnsignedFixedInteger::checked_sub_signed(&a, &bs),
        a.checked_sub_signed(bs)
      );
      let (oss, oss_ov) = UnsignedFixedInteger::overflowing_sub_signed(&a, &bs);
      assert_eq!((Twin::new(oss), oss_ov), ta.overflowing_sub_signed(&tbs));
      assert_eq!((oss, oss_ov), a.overflowing_sub_signed(bs));
      assert_eq!(
        UnsignedFixedInteger::wrapping_sub_signed(&a, &bs),
        ta.wrapping_sub_signed(&tbs).value()
      );
      assert_eq!(
        UnsignedFixedInteger::wrapping_sub_signed(&a, &bs),
        a.wrapping_sub_signed(bs)
      );
      assert_eq!(
        UnsignedFixedInteger::saturating_sub_signed(&a, &bs),
        ta.saturating_sub_signed(&tbs).value()
      );
      assert_eq!(
        UnsignedFixedInteger::saturating_sub_signed(&a, &bs),
        a.saturating_sub_signed(bs)
      );
      if !oss_ov {
        assert_eq!(
          UnsignedFixedInteger::strict_sub_signed(&a, &bs),
          ta.strict_sub_signed(&tbs).value()
        );
        assert_eq!(
          UnsignedFixedInteger::strict_sub_signed(&a, &bs),
          a.strict_sub_signed(bs)
        );
      }
    }

    // Wide multiplication & Montgomery REDC on a compact subset.
    let sub: Vec<U> = values.iter().copied().take(6).collect();
    for &a in &sub {
      let ta = Twin::new(a);
      for &b in &sub {
        let tb = Twin::new(b);
        for &c in &sub {
          let tc = Twin::new(c);
          let (lo, hi) = UnsignedFixedInteger::carrying_mul(&a, &b, &c);
          let (tlo, thi) = ta.carrying_mul(&tb, &tc);
          assert_eq!((lo, hi), (tlo.value(), thi.value()));
          assert_eq!((lo, hi), a.carrying_mul(b, c));
          for &d in sub.iter().take(3) {
            let td = Twin::new(d);
            let (mlo, mhi) = UnsignedFixedInteger::carrying_mul_add(&a, &b, &c, &d);
            let (tmlo, tmhi) = ta.carrying_mul_add(&tb, &tc, &td);
            assert_eq!((mlo, mhi), (tmlo.value(), tmhi.value()));
            assert_eq!((mlo, mhi), a.carrying_mul_add(b, c, d));
          }
          let mut invs = vec![0u64, 1, u64::MAX];
          if let Some(ring_inv) = UnsignedMath::inv_ring(&c) {
            invs.push(u64::wrapping_cast_from(ring_inv.wrapping_neg()));
          }
          for inv in invs {
            let cmr = UnsignedMath::checked_mul_redc(&a, &b, &c, inv);
            assert_eq!(cmr, ta.checked_mul_redc(&tb, &tc, inv).map(Twin::value));
            if let Some(expected) = cmr {
              assert_eq!(UnsignedMath::mul_redc(&a, &b, &c, inv), expected);
            }
            let csr = UnsignedMath::checked_square_redc(&a, &c, inv);
            assert_eq!(csr, ta.checked_square_redc(&tc, inv).map(Twin::value));
            if let Some(expected) = csr {
              assert_eq!(UnsignedMath::square_redc(&a, &c, inv), expected);
            }
          }
        }
      }
    }
  }};
}

/// Checks `SignedFixedInteger`, `SignedMath`, `SignedBits` and `UncheckedOps` on `$int` against
/// `Int<$bits, $int>` and std.
macro_rules! check_signed_native {
  ($int:ty, $uint:ty, $bits:ty, $values:expr, $pairs:expr) => {{
    type I = $int;
    type Twin = Int<$bits, $int>;
    type UnsignedTwin = Uint<$bits, $uint>;
    let values: Vec<I> = $values;
    let pairs: Vec<(I, I)> = $pairs;

    check_common_native!(
      $int,
      Int<$bits, $int>,
      $uint,
      $int,
      true,
      values.clone(),
      pairs.clone()
    );

    let unchecked_subset = unchecked_sample(&values, 0);
    check_unchecked!(unchecked_subset, neg);

    for &x in &values {
      let tx = Twin::new(x);
      assert_eq!(SignedFixedInteger::is_negative(&x), tx.is_negative());
      assert_eq!(SignedFixedInteger::is_negative(&x), x.is_negative());
      assert_eq!(SignedFixedInteger::is_positive(&x), tx.is_positive());
      assert_eq!(SignedFixedInteger::is_positive(&x), x.is_positive());
      assert_eq!(
        SignedFixedInteger::saturating_neg(&x),
        tx.saturating_neg().value()
      );
      assert_eq!(SignedFixedInteger::saturating_neg(&x), x.saturating_neg());
      let (oa, oa_ov) = SignedFixedInteger::overflowing_abs(&x);
      assert_eq!((Twin::new(oa), oa_ov), tx.overflowing_abs());
      assert_eq!((oa, oa_ov), x.overflowing_abs());
      assert_eq!(SignedFixedInteger::checked_abs(&x), x.checked_abs());
      assert_eq!(SignedFixedInteger::wrapping_abs(&x), x.wrapping_abs());
      assert_eq!(SignedFixedInteger::saturating_abs(&x), x.saturating_abs());
      assert_eq!(SignedFixedInteger::signum(&x), x.signum());
      assert_eq!(SignedFixedInteger::unsigned_abs(&x), x.unsigned_abs());
      if !oa_ov {
        assert_eq!(SignedFixedInteger::strict_abs(&x), tx.strict_abs().value());
        assert_eq!(SignedFixedInteger::strict_abs(&x), x.strict_abs());
        assert_eq!(SignedFixedInteger::abs(&x), x.abs());
      }
      assert_eq!(
        SignedMath::checked_isqrt(&x),
        tx.checked_isqrt().map(Twin::value)
      );
      assert_eq!(SignedMath::checked_isqrt(&x), x.checked_isqrt());

      assert_eq!(SignedBits::cast_unsigned(x), tx.cast_unsigned().value());
      assert_eq!(SignedBits::cast_unsigned(x), x.cast_unsigned());
      assert_eq!(
        SignedBits::checked_cast_unsigned(x),
        tx.checked_cast_unsigned().map(UnsignedTwin::value)
      );
      assert_eq!(
        SignedBits::saturating_cast_unsigned(x),
        tx.saturating_cast_unsigned().value()
      );
      if SignedBits::checked_cast_unsigned(x).is_some() {
        assert_eq!(
          SignedBits::strict_cast_unsigned(x),
          tx.strict_cast_unsigned().value()
        );
      }
    }

    for &(a, b) in &pairs {
      let (ta, tb) = (Twin::new(a), Twin::new(b));
      for carry in [false, true] {
        let (ca, ca_ov) = SignedFixedInteger::carrying_add(&a, &b, carry);
        assert_eq!((Twin::new(ca), ca_ov), ta.carrying_add(&tb, carry));
        let (bs, bs_ov) = SignedFixedInteger::borrowing_sub(&a, &b, carry);
        assert_eq!((Twin::new(bs), bs_ov), ta.borrowing_sub(&tb, carry));
      }

      let bu: $uint = b.cast_unsigned();
      let tbu = UnsignedTwin::new(bu);
      assert_eq!(
        SignedFixedInteger::checked_add_unsigned(&a, &bu),
        ta.checked_add_unsigned(&tbu).map(Twin::value)
      );
      assert_eq!(
        SignedFixedInteger::checked_add_unsigned(&a, &bu),
        a.checked_add_unsigned(bu)
      );
      let (oau, oau_ov) = SignedFixedInteger::overflowing_add_unsigned(&a, &bu);
      assert_eq!((Twin::new(oau), oau_ov), ta.overflowing_add_unsigned(&tbu));
      assert_eq!((oau, oau_ov), a.overflowing_add_unsigned(bu));
      assert_eq!(
        SignedFixedInteger::wrapping_add_unsigned(&a, &bu),
        a.wrapping_add_unsigned(bu)
      );
      assert_eq!(
        SignedFixedInteger::saturating_add_unsigned(&a, &bu),
        a.saturating_add_unsigned(bu)
      );
      if !oau_ov {
        assert_eq!(
          SignedFixedInteger::strict_add_unsigned(&a, &bu),
          ta.strict_add_unsigned(&tbu).value()
        );
        assert_eq!(
          SignedFixedInteger::strict_add_unsigned(&a, &bu),
          a.strict_add_unsigned(bu)
        );
      }

      assert_eq!(
        SignedFixedInteger::checked_sub_unsigned(&a, &bu),
        ta.checked_sub_unsigned(&tbu).map(Twin::value)
      );
      assert_eq!(
        SignedFixedInteger::checked_sub_unsigned(&a, &bu),
        a.checked_sub_unsigned(bu)
      );
      let (osu, osu_ov) = SignedFixedInteger::overflowing_sub_unsigned(&a, &bu);
      assert_eq!((Twin::new(osu), osu_ov), ta.overflowing_sub_unsigned(&tbu));
      assert_eq!((osu, osu_ov), a.overflowing_sub_unsigned(bu));
      assert_eq!(
        SignedFixedInteger::wrapping_sub_unsigned(&a, &bu),
        a.wrapping_sub_unsigned(bu)
      );
      assert_eq!(
        SignedFixedInteger::saturating_sub_unsigned(&a, &bu),
        a.saturating_sub_unsigned(bu)
      );
      if !osu_ov {
        assert_eq!(
          SignedFixedInteger::strict_sub_unsigned(&a, &bu),
          ta.strict_sub_unsigned(&tbu).value()
        );
        assert_eq!(
          SignedFixedInteger::strict_sub_unsigned(&a, &bu),
          a.strict_sub_unsigned(bu)
        );
      }
    }

    let sub: Vec<I> = values.iter().copied().take(6).collect();
    for &a in &sub {
      let ta = Twin::new(a);
      for &b in &sub {
        let tb = Twin::new(b);
        for &c in &sub {
          let tc = Twin::new(c);
          let (lo, hi) = SignedFixedInteger::carrying_mul(&a, &b, &c);
          let (tlo, thi) = ta.carrying_mul(&tb, &tc);
          assert_eq!((lo, hi), (tlo.value(), thi.value()));
          for &d in sub.iter().take(3) {
            let td = Twin::new(d);
            let (mlo, mhi) = SignedFixedInteger::carrying_mul_add(&a, &b, &c, &d);
            let (tmlo, tmhi) = ta.carrying_mul_add(&tb, &tc, &td);
            assert_eq!((mlo, mhi), (tmlo.value(), tmhi.value()));
          }
        }
      }
    }
  }};
}

/// Picks up to 12 values spanning the low end, around zero, and the high end of a sorted sample
/// slice so `check_unchecked!` exercises non-overflowing additions, subtractions, multiplications,
/// negations, and exact divisions for both unsigned and signed types.
fn unchecked_sample<T: Copy + Ord>(values: &[T], zero: T) -> Vec<T> {
  if values.len() <= 12 {
    return values.to_vec();
  }
  let mut out = Vec::with_capacity(12);
  out.extend_from_slice(&values[..3]);
  let mid = values.partition_point(|&v| v < zero);
  let start = mid.saturating_sub(3);
  let end = (start + 6).min(values.len());
  out.extend_from_slice(&values[start..end]);
  out.extend_from_slice(&values[values.len() - 3..]);
  out.sort_unstable();
  out.dedup();
  out
}

fn pairs_of<T: Copy>(values: &[T]) -> Vec<(T, T)> {
  let limit = match tier() {
    Tier::Full => values.len(),
    Tier::Debug => values.len().min(16),
    Tier::Miri => values.len().min(8),
  };
  let mut out = Vec::with_capacity(limit * limit);
  for &a in &values[..limit] {
    for &b in &values[..limit] {
      out.push((a, b));
    }
  }
  if limit < values.len() {
    let tail = &values[values.len() - 3.min(values.len())..];
    for &a in tail {
      for &b in tail {
        out.push((a, b));
      }
      for &b in &values[..limit.min(3)] {
        out.push((a, b));
        out.push((b, a));
      }
    }
  }
  out
}

#[inline(never)]
fn sweep_u8() {
  let values: Vec<u8> = small_values(8, false, true)
    .into_iter()
    .map(|v| v as u8)
    .collect();
  let step = match tier() {
    Tier::Full => 7,
    Tier::Debug => 31,
    Tier::Miri => 509,
  };
  let pairs: Vec<(u8, u8)> = every_pair(8, false, step)
    .into_iter()
    .map(|(a, b)| (a as u8, b as u8))
    .collect();
  check_unsigned_native!(u8, i8, U8, values, pairs);
}

#[inline(never)]
fn sweep_i8() {
  let values: Vec<i8> = small_values(8, true, true)
    .into_iter()
    .map(|v| v as i8)
    .collect();
  let step = match tier() {
    Tier::Full => 7,
    Tier::Debug => 31,
    Tier::Miri => 509,
  };
  let pairs: Vec<(i8, i8)> = every_pair(8, true, step)
    .into_iter()
    .map(|(a, b)| (a as i8, b as i8))
    .collect();
  check_signed_native!(i8, u8, U8, values, pairs);
}

#[inline(never)]
fn sweep_u16() {
  let values = uint_samples!(u16);
  let pairs = pairs_of(&values);
  check_unsigned_native!(u16, i16, U16, values, pairs);
}

#[inline(never)]
fn sweep_i16() {
  let values = int_samples!(i16, u16);
  let pairs = pairs_of(&values);
  check_signed_native!(i16, u16, U16, values, pairs);
}

#[inline(never)]
fn sweep_u32() {
  let values = uint_samples!(u32);
  let pairs = pairs_of(&values);
  check_unsigned_native!(u32, i32, U32, values, pairs);
}

#[inline(never)]
fn sweep_i32() {
  let values = int_samples!(i32, u32);
  let pairs = pairs_of(&values);
  check_signed_native!(i32, u32, U32, values, pairs);
}

#[inline(never)]
fn sweep_u64() {
  let values = uint_samples!(u64);
  let pairs = pairs_of(&values);
  check_unsigned_native!(u64, i64, U64, values, pairs);
}

#[inline(never)]
fn sweep_i64() {
  let values = int_samples!(i64, u64);
  let pairs = pairs_of(&values);
  check_signed_native!(i64, u64, U64, values, pairs);
}

#[inline(never)]
fn sweep_u128() {
  let values = uint_samples!(u128);
  let pairs = pairs_of(&values);
  check_unsigned_native!(u128, i128, U128, values, pairs);
}

#[inline(never)]
fn sweep_i128() {
  let values = int_samples!(i128, u128);
  let pairs = pairs_of(&values);
  check_signed_native!(i128, u128, U128, values, pairs);
}

#[test]
fn native_unsigned_traits_match_twins_and_std() {
  sweep_u8();
  sweep_u16();
  sweep_u32();
  sweep_u64();
  sweep_u128();
}

#[test]
fn native_signed_traits_match_twins_and_std() {
  sweep_i8();
  sweep_i16();
  sweep_i32();
  sweep_i64();
  sweep_i128();
}

/// Checks all 60 valid native `(target, source)` `FieldOf` pairs (`extract_u8..extract_i128`)
/// against `Uint<UN, uN>` / `Int<UN, iN>`.
#[test]
fn native_bit_field_extraction_covers_all_valid_pairs() {
  const WORD: u128 = 0xfedc_ba98_7654_3210_0123_4567_89ab_cdef;

  macro_rules! check_extract {
    ($target:ty, $twin:ty, $method:ident, $src_ty:ty) => {{
      let src = WORD as $src_ty;
      let max_start = <$src_ty>::BITS - <$target>::BITS;
      for start in [0u32, max_start / 2, max_start] {
        assert_eq!(
          <$target as IntegerBits>::$method(src, start),
          <$twin>::$method(src, start).value()
        );
      }
    }};
  }

  macro_rules! check_all_sources_from {
    ($u_t:ty, $u_twin:ty, $i_t:ty, $i_twin:ty; $(($m_u:ident: $s_u:ty, $m_i:ident: $s_i:ty)),+) => {
      $(
        check_extract!($u_t, $u_twin, $m_u, $s_u);
        check_extract!($u_t, $u_twin, $m_i, $s_i);
        check_extract!($i_t, $i_twin, $m_u, $s_u);
        check_extract!($i_t, $i_twin, $m_i, $s_i);
      )+
    };
  }

  check_all_sources_from!(
    u8, Uint<U8, u8>, i8, Int<U8, i8>;
    (extract_u8: u8, extract_i8: i8),
    (extract_u16: u16, extract_i16: i16),
    (extract_u32: u32, extract_i32: i32),
    (extract_u64: u64, extract_i64: i64),
    (extract_u128: u128, extract_i128: i128)
  );
  check_all_sources_from!(
    u16, Uint<U16, u16>, i16, Int<U16, i16>;
    (extract_u16: u16, extract_i16: i16),
    (extract_u32: u32, extract_i32: i32),
    (extract_u64: u64, extract_i64: i64),
    (extract_u128: u128, extract_i128: i128)
  );
  check_all_sources_from!(
    u32, Uint<U32, u32>, i32, Int<U32, i32>;
    (extract_u32: u32, extract_i32: i32),
    (extract_u64: u64, extract_i64: i64),
    (extract_u128: u128, extract_i128: i128)
  );
  check_all_sources_from!(
    u64, Uint<U64, u64>, i64, Int<U64, i64>;
    (extract_u64: u64, extract_i64: i64),
    (extract_u128: u128, extract_i128: i128)
  );
  check_all_sources_from!(
    u128, Uint<U128, u128>, i128, Int<U128, i128>;
    (extract_u128: u128, extract_i128: i128)
  );
}

/// Panicking trait methods on native integers report the caller and match the twin panic messages.
#[test]
fn native_trait_panics_match_twins_and_report_the_caller() {
  let msg_of = |f: fn()| panic_of(f).expect("expected panic").0;

  let bad_radix = msg_of(|| {
    let _ = Uint::<U8, u8>::from_str_radix("0", 1);
  });
  panics_here!(<u8 as FixedInteger>::from_str_radix("0", 1), bad_radix);
  panics_here!(<i64 as FixedInteger>::from_str_radix("0", 37), bad_radix);
  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    let to_bad_radix = msg_of(|| {
      let _ = Uint::<U8, u8>::ZERO.to_str_radix(1);
    });
    panics_here!(FixedInteger::to_str_radix(&0u16, 1), to_bad_radix);
    panics_here!(FixedInteger::to_str_radix(&0i32, 37), to_bad_radix);
  }

  let add_ov = msg_of(|| {
    let _ = Uint::<U8, u8>::MAX.strict_add(&Uint::<U8, u8>::ONE);
  });
  let sub_ov = msg_of(|| {
    let _ = Uint::<U8, u8>::ZERO.strict_sub(&Uint::<U8, u8>::ONE);
  });
  let mul_ov = msg_of(|| {
    let _ = Uint::<U8, u8>::MAX.strict_mul(&Uint::<U8, u8>::new(2));
  });
  let neg_ov = msg_of(|| {
    let _ = Int::<U8, i8>::MIN.strict_neg();
  });
  let div_zero = msg_of(|| {
    let _ = Uint::<U8, u8>::ONE.strict_div(&Uint::<U8, u8>::ZERO);
  });
  let rem_zero = msg_of(|| {
    let _ = Uint::<U8, u8>::ONE.strict_rem(&Uint::<U8, u8>::ZERO);
  });
  let div_ov = msg_of(|| {
    let _ = Int::<U8, i8>::MIN.strict_div(&Int::<U8, i8>::new(-1));
  });
  let rem_ov = msg_of(|| {
    let _ = Int::<U8, i8>::MIN.strict_rem(&Int::<U8, i8>::new(-1));
  });
  let pow_ov = msg_of(|| {
    let _ = Uint::<U8, u8>::new(2).strict_pow(8);
  });
  let shl_ov = msg_of(|| {
    let _ = Uint::<U8, u8>::ONE.strict_shl(8);
  });
  let shr_ov = msg_of(|| {
    let _ = Uint::<U8, u8>::ONE.strict_shr(8);
  });

  panics_here!(StrictOps::strict_add(&u8::MAX, &1u8), add_ov);
  panics_here!(StrictOps::strict_sub(&0u16, &1u16), sub_ov);
  panics_here!(StrictOps::strict_mul(&u32::MAX, &2u32), mul_ov);
  panics_here!(StrictOps::strict_neg(&1u8), neg_ov);
  panics_here!(StrictOps::strict_neg(&i8::MIN), neg_ov);
  panics_here!(StrictOps::strict_div(&1u64, &0u64), div_zero);
  panics_here!(StrictOps::strict_rem(&1u64, &0u64), rem_zero);
  panics_here!(StrictOps::strict_div(&i16::MIN, &-1i16), div_ov);
  panics_here!(StrictOps::strict_rem(&i16::MIN, &-1i16), rem_ov);
  panics_here!(StrictOps::strict_pow(&2u8, 8), pow_ov);
  panics_here!(StrictOps::strict_shl(&1u32, 32), shl_ov);
  panics_here!(StrictOps::strict_shr(&1i128, 128), shr_ov);
  panics_here!(SignedFixedInteger::strict_abs(&i8::MIN), neg_ov);
  let u_max = &u8::MAX;
  let z8 = &0u8;
  let i_max = &i8::MAX;
  let i_min = &i8::MIN;
  panics_here!(u_max.strict_add_signed(&1i8), add_ov);
  panics_here!(z8.strict_sub_signed(&1i8), sub_ov);
  panics_here!(i_max.strict_add_unsigned(&1u8), add_ov);
  panics_here!(i_min.strict_sub_unsigned(&1u8), sub_ov);
  panics_here!(IntegerMath::lcm(&u8::MAX, &254u8), mul_ov);

  let sqrt_neg = msg_of(|| {
    let _ = Int::<U8, i8>::new(-1).isqrt();
  });
  let root_deg = msg_of(|| {
    let _ = Uint::<U8, u8>::ONE.nth_root(0);
  });
  let log_base = msg_of(|| {
    let _ = Uint::<U8, u8>::new(8).ilog(&Uint::<U8, u8>::ONE);
  });
  let log_nonpos = msg_of(|| {
    let _ = Uint::<U8, u8>::ZERO.ilog2();
  });
  panics_here!(IntegerMath::isqrt(&-1i8), sqrt_neg);
  panics_here!(IntegerMath::nth_root(&1u8, 0), root_deg);
  panics_here!(IntegerMath::ilog(&8u8, &1u8), log_base);
  panics_here!(IntegerMath::ilog2(&0u8), log_nonpos);
  panics_here!(IntegerMath::ilog10(&-5i32), log_nonpos);

  let pow_no_inv = msg_of(|| {
    let _ = Int::<U8, i8>::new(2).pow_mod(&Int::<U8, i8>::new(-1), &Int::<U8, i8>::new(4));
  });
  panics_here!(ModularOps::reduce_mod(&5u8, &0u8), rem_zero);
  panics_here!(ModularOps::add_mod(&5i16, &3i16, &0i16), rem_zero);
  panics_here!(ModularOps::inv_mod(&5u32, &0u32), rem_zero);
  panics_here!(ModularOps::pow_mod(&2i8, &-1i8, &4i8), pow_no_inv);

  let bit_idx = msg_of(|| {
    let mut z = Uint::<U8, u8>::ZERO;
    z.set_bit(8, true);
  });
  let bit_fld = msg_of(|| {
    let _ = Uint::<U8, u8>::extract_u8(0, 1);
  });
  let cast_ov = msg_of(|| {
    let _ = Uint::<U8, u8>::MAX.strict_cast_signed();
  });
  let mut target = 0u8;
  panics_here!(IntegerBits::set_bit(&mut target, 8, true), bit_idx);
  panics_here!(<u8 as IntegerBits>::extract_u8(0, 1), bit_fld);
  panics_here!(<i16 as IntegerBits>::extract_u32(0, 17), bit_fld);
  panics_here!(UnsignedBits::strict_cast_signed(u8::MAX), cast_ov);
  panics_here!(SignedBits::strict_cast_unsigned(-1i8), cast_ov);

  let byte_idx = msg_of(|| {
    let _ = Uint::<U8, u8>::ZERO.byte(1);
  });
  let short_le = msg_of(|| {
    let _ = Uint::<U16, u16>::ZERO.copy_le_bytes_to(&mut [0u8; 1]);
  });
  let short_be = msg_of(|| {
    let _ = Uint::<U16, u16>::ZERO.copy_be_bytes_to(&mut [0u8; 1]);
  });
  let strict_le = msg_of(|| {
    let _ = Uint::<U8, u8>::strict_from_le_slice(&[1, 1]);
  });
  let strict_be = msg_of(|| {
    let _ = Uint::<U8, u8>::strict_from_be_slice(&[1, 1]);
  });
  let mut b1 = [0u8; 1];
  let s2 = &[1u8, 1][..];
  let z16 = &0u16;
  panics_here!(IntegerBytes::byte(&0u8, 1), byte_idx);
  panics_here!(z16.copy_le_bytes_to(&mut b1), short_le);
  panics_here!(z16.copy_be_bytes_to(&mut b1), short_be);
  panics_here!(u8::strict_from_le_slice(s2), strict_le);
  panics_here!(u8::strict_from_be_slice(s2), strict_be);

  let base_le = msg_of(|| {
    let _ = Uint::<U8, u8>::ZERO.to_base_le(1);
  });
  panics_here!(UnsignedDigits::to_base_le(&0u8, 1), base_le);

  let strict_flt = msg_of(|| {
    let _ = Uint::<U8, u8>::strict_from_f64(f64::NAN);
  });
  panics_here!(<u8 as IntegerFloat>::strict_from_f64(f64::NAN), strict_flt);
  panics_here!(<i16 as IntegerFloat>::strict_from_f32(1e20), strict_flt);
}

/// Generic unsigned routine exercising the integer trait layer across native (`u8`, `u64`),
/// sub-width (`u7`), wide inline (`u256`), and heap (`Uint<U256, Box<[u64; 4]>>`) types.
fn exercise_generic_unsigned<T>() -> (u32, bool, String, u32, usize, f64)
where
  T: FixedInteger
    + IntegerOne
    + OverflowingOps
    + CheckedOps
    + WrappingOps
    + SaturatingOps
    + StrictOps
    + IntegerMath<Magnitude = T>
    + ExtendedGcd
    + ModularOps
    + UnsignedFixedInteger
    + UnsignedMath
    + IntegerBits
    + UnsignedBits
    + IntegerBytes
    + UnsignedDigits
    + IntegerFloat,
{
  let zero = T::zero();
  let one = T::one();
  let two = one.clone() + one.clone();
  let three = two.clone() + one.clone();
  let five = two.clone() + three.clone();
  let m = five.clone() + two.clone(); // 7

  assert!(!T::SIGNED);
  assert!(zero.is_zero() && one.is_one());
  assert_eq!(T::min_value(), zero);
  assert!(T::max_value() >= m);

  let sum: T = [one.clone(), two.clone(), three.clone()].into_iter().sum();
  let prod: T = [two.clone(), three.clone()].into_iter().product();
  assert_eq!(sum, prod);
  assert_eq!(five.checked_add(&two), Some(m.clone()));
  assert_eq!(zero.saturating_sub(&one), zero);
  assert_eq!(zero.wrapping_sub(&one), T::max_value());
  assert_eq!(three.strict_mul(&two), sum);

  // GCD / ExtendedGcd / ModularOps.
  let (g, _cx, _cy) = ExtendedGcd::extended_gcd(&sum, &three);
  assert_eq!(g, three);
  assert_eq!(sum.lcm(&two), sum);
  let inv = three.inv_mod(&m).expect("3 invertible mod 7");
  assert_eq!(three.mul_mod(&inv, &m), one);
  assert_eq!(two.pow_mod(&three, &m), one);

  // Bits & Bytes & Digits & Float.
  let bit_w = five.bit_width();
  let low_byte = five.byte(0);
  let digits: Vec<u64> = five.to_base_le(2).collect();
  assert_eq!(digits, [1, 0, 1]);
  assert_eq!(T::checked_from_f64(5.75), Some(five.clone()));
  let flt = five.to_f64();

  (
    T::BITS,
    T::SIGNED,
    format!("{sum} {low_byte:#x}"),
    bit_w,
    T::BYTES,
    flt,
  )
}

/// Generic signed routine exercising the integer trait layer across native (`i8`, `i64`),
/// sub-width (`i7`), wide inline (`i256`), and heap (`Int<U256, Box<[u64; 4]>>`) types.
fn exercise_generic_signed<T>() -> (u32, bool, String, f64)
where
  T: FixedInteger
    + IntegerOne
    + Neg<Output = T>
    + OverflowingOps
    + CheckedOps
    + WrappingOps
    + SaturatingOps
    + StrictOps
    + IntegerMath
    + ExtendedGcd<Coefficient = T>
    + ModularOps
    + SignedFixedInteger
    + SignedMath
    + IntegerBits
    + SignedBits
    + IntegerBytes
    + IntegerFloat,
{
  let zero = T::zero();
  let one = T::one();
  let minus_three = -(one.clone() + one.clone() + one.clone());
  let seven = -(minus_three.clone() + minus_three.clone()) + one.clone();

  assert!(T::SIGNED);
  assert!(zero.is_zero() && !zero.is_negative() && !zero.is_positive());
  assert!(minus_three.is_negative() && seven.is_positive());
  assert_eq!(minus_three.abs(), one.clone() + one.clone() + one.clone());
  assert_eq!(T::min_value().saturating_abs(), T::max_value());
  assert_eq!(minus_three.checked_isqrt(), None);
  assert_eq!(seven.checked_isqrt(), Some(one.clone() + one.clone()));

  // ModularOps with negative base and negative exponent.
  assert_eq!(
    minus_three.reduce_mod(&seven),
    seven.clone() + minus_three.clone()
  );
  let inv = minus_three.pow_mod(&-one.clone(), &seven);
  assert_eq!(minus_three.mul_mod(&inv, &seven), one);

  // ExtendedGcd Bézout check.
  let (_g, x, y) = ExtendedGcd::extended_gcd(&minus_three, &seven);
  assert_eq!(minus_three.clone() * x + seven.clone() * y, one);

  // Bytes & Float.
  assert_eq!(seven.byte(0), 7);
  assert_eq!(T::checked_from_f64(-3.9), Some(minus_three.clone()));
  assert_eq!(
    T::round_from_f64(-2.5, RoundingMode::HalfEven),
    Ok(-(one.clone() + one))
  );

  (
    T::BITS,
    T::SIGNED,
    format!("{minus_three}"),
    minus_three.to_f64(),
  )
}

const fn const_summary<T: ConstFixedInteger + ConstIntegerOne>() -> (u32, bool, T, T, T, T) {
  (T::BITS, T::SIGNED, T::ZERO, T::MIN, T::MAX, T::ONE)
}

fn exercise_generic_field_u128<T: FixedInteger + IntegerBits + FieldOf<u128>>(expected: T) {
  assert_eq!(T::extract_u128(0b101_0000, 4), expected);
}

fn exercise_generic_field_i128<T: FixedInteger + IntegerBits + FieldOf<i128> + IntegerBytes>() {
  let from_field = T::extract_i128(5 << 3u32, 3);
  assert_eq!(from_field.byte(0), 5);
}

#[test]
fn generic_functions_work_across_native_subwidth_wide_and_heap_integers() {
  assert_eq!(
    exercise_generic_unsigned::<u8>(),
    (8, false, "6 0x5".into(), 3, 1, 5.0)
  );
  assert_eq!(
    exercise_generic_unsigned::<u64>(),
    (64, false, "6 0x5".into(), 3, 8, 5.0)
  );
  assert_eq!(
    exercise_generic_unsigned::<u7>(),
    (7, false, "6 0x5".into(), 3, 1, 5.0)
  );
  assert_eq!(
    exercise_generic_unsigned::<u256>(),
    (256, false, "6 0x5".into(), 3, 32, 5.0)
  );
  #[cfg(any(feature = "std", feature = "alloc"))]
  assert_eq!(
    exercise_generic_unsigned::<Uint<U256, Box<[u64; 4]>>>(),
    (256, false, "6 0x5".into(), 3, 32, 5.0)
  );

  assert_eq!(
    exercise_generic_signed::<i8>(),
    (8, true, "-3".into(), -3.0)
  );
  assert_eq!(
    exercise_generic_signed::<i64>(),
    (64, true, "-3".into(), -3.0)
  );
  assert_eq!(
    exercise_generic_signed::<i7>(),
    (7, true, "-3".into(), -3.0)
  );
  assert_eq!(
    exercise_generic_signed::<i256>(),
    (256, true, "-3".into(), -3.0)
  );
  #[cfg(any(feature = "std", feature = "alloc"))]
  assert_eq!(
    exercise_generic_signed::<Int<U256, Box<[u64; 4]>>>(),
    (256, true, "-3".into(), -3.0)
  );

  exercise_generic_field_u128(5u8);
  exercise_generic_field_u128(5u64);
  exercise_generic_field_u128(u7::new(5));
  exercise_generic_field_i128::<i8>();
  exercise_generic_field_i128::<i64>();
  exercise_generic_field_i128::<i7>();
  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    exercise_generic_field_u128(Uint::<U100, Box<[u64; 2]>>::from(5u64));
    exercise_generic_field_i128::<Int<U100, Box<[u64; 2]>>>();
  }

  const U8_SUM: (u32, bool, u8, u8, u8, u8) = const_summary::<u8>();
  const I64_SUM: (u32, bool, i64, i64, i64, i64) = const_summary::<i64>();
  const U256_SUM: (u32, bool, u256, u256, u256, u256) = const_summary::<u256>();
  assert_eq!(U8_SUM, (8, false, 0, 0, u8::MAX, 1));
  assert_eq!(I64_SUM, (64, true, 0, i64::MIN, i64::MAX, 1));
  assert_eq!(
    U256_SUM,
    (256, false, u256::ZERO, u256::MIN, u256::MAX, u256::ONE)
  );

  // `IntegerAssign` compound assignments in generic code on native integers.
  fn assign_sequence<T: IntegerAssign>(mut x: T, step: T) -> T {
    x += step.clone();
    x *= step.clone();
    x -= step;
    x <<= 1u32;
    x >>= 1u32;
    x
  }
  assert_eq!(assign_sequence(4u16, 3u16), 18u16);
  assert_eq!(assign_sequence(-4i32, 3i32), -6i32);

  // `Hash` and cast traits on native integers remain consistent.
  let h1 = black_box(42u64);
  let h2 = black_box(41u64 + 1);
  assert_eq!(hash_of(&h1), hash_of(&h2));
  assert_ne!(hash_of(&h1), hash_of(&43u64));
  assert_eq!(u16::widen_from(200u8), 200u16);
  assert_eq!(u8::truncate_from(0x1234u16), 0x34u8);
  assert_eq!(i8::checked_cast_from(200u16), None);
  assert_eq!(i8::saturating_cast_from(200u16), i8::MAX);
}

/// `numo::Wrapping<u64>` and `numo::Saturating<i64>` gain their trait-bounded inherent constants
/// and methods automatically through the native integer trait implementations.
#[test]
fn wrapping_and_saturating_inherent_items_work_on_native_integers() {
  assert_eq!(Wrapping::<u64>::MIN, Wrapping(0u64));
  assert_eq!(Wrapping::<u64>::MAX, Wrapping(u64::MAX));
  assert_eq!(Wrapping::<u64>::BITS, 64);
  let w = Wrapping(0x0102_0304_0506_0708_u64);
  assert_eq!(w.count_ones(), w.0.count_ones());
  assert_eq!(w.count_zeros(), w.0.count_zeros());
  assert_eq!(w.leading_zeros(), w.0.leading_zeros());
  assert_eq!(w.trailing_zeros(), w.0.trailing_zeros());
  assert_eq!(w.rotate_left(8), Wrapping(w.0.rotate_left(8)));
  assert_eq!(w.rotate_right(8), Wrapping(w.0.rotate_right(8)));
  assert_eq!(w.reverse_bits(), Wrapping(w.0.reverse_bits()));
  assert_eq!(w.swap_bytes(), Wrapping(w.0.swap_bytes()));
  assert_eq!(Wrapping::from_be(w.to_be()), w);
  assert_eq!(Wrapping::from_le(w.to_le()), w);
  assert_eq!(Wrapping(3u64).pow(40), Wrapping(3u64.wrapping_pow(40)));
  assert!(Wrapping(64u64).is_power_of_two());
  assert_eq!(
    Wrapping((1u64 << 63u32) + 1).next_power_of_two(),
    Wrapping(0u64)
  );

  assert_eq!(Saturating::<i64>::MIN, Saturating(i64::MIN));
  assert_eq!(Saturating::<i64>::MAX, Saturating(i64::MAX));
  assert_eq!(Saturating::<i64>::BITS, 64);
  assert_eq!(Saturating(i64::MIN).abs(), Saturating(i64::MAX));
  assert_eq!(Saturating(-5i64).signum(), Saturating(-1i64));
  assert!(Saturating(-5i64).is_negative() && !Saturating(-5i64).is_positive());
  assert_eq!(Saturating(10i64).pow(30), Saturating(i64::MAX));
  assert!(Saturating(16u32).is_power_of_two());
}

/// Method resolution patterns that must keep compiling when every integer trait is in scope.
#[test]
fn method_resolution_on_values_and_references() {
  // Value receiver: step 0 (`u8` / `i32`) resolves to std's inherent methods, taking value args.
  let x: u8 = 10;
  assert_eq!(x.checked_add(1), Some(11));
  assert_eq!(x.wrapping_mul(3), 30);
  assert_eq!(x.saturating_sub(20), 0);
  assert_eq!(x.count_ones(), 2);
  assert_eq!(x.pow(2), 100);

  let y: i32 = -10;
  assert_eq!(y.checked_abs(), Some(10));
  assert_eq!(y.abs_diff(5), 15u32);

  // Qualified trait path on a value/reference.
  assert_eq!(CheckedOps::checked_add(&x, &1), Some(11));
  assert_eq!(IntegerMath::gcd(&12u32, &18u32), 6u32);

  // Reference receiver `&u8`: step 0 (`&u8`) resolves to the trait methods!
  let r: &u8 = &x;
  assert_eq!(r.checked_add(&1), Some(11));
  assert_eq!(r.count_ones(), 2);
  assert_eq!(r.pow(2), 100);
  // Dereferencing `&u8` restores std's inherent value-argument methods:
  assert_eq!((*r).checked_add(1), Some(11));

  // Destructuring `|&v|` in iterator closures binds `v: u8` by value so `v.checked_add(1)` works.
  let items = [1u8, 10, u8::MAX];
  let incremented: Vec<Option<u8>> = items.iter().map(|&v| v.checked_add(1)).collect();
  assert_eq!(incremented, [Some(2), Some(11), None]);
}
