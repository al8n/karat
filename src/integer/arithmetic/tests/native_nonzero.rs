//! The non-zero integer traits on [`core::num::NonZero`] of the ten fixed-width native integers
//! (`u8` to `u128` and `i8` to `i128`), and [`IntegerNonZero`] on those ten integers: parity of
//! every constant, supertrait and method against [`NonZeroUint`] and [`NonZeroInt`] over the same
//! storage and against the stable methods of [`core::num::NonZero`], [`NonZeroOf`] type identity,
//! caller-tracked panics (including `FixedNonZero::new_unchecked` on zero and `SignedNonZero::abs`
//! overflow on `MIN`), generic routines instantiated across native, sub-width, wide inline and heap
//! integers, and method resolution on value and reference receivers.

use core::{any::TypeId, num::NonZero};

use super::*;
use crate::{
  ConstNonZeroLimits, FixedNonZero, IntegerNonZero, NonZeroI7, NonZeroI256, NonZeroInt,
  NonZeroLimits, NonZeroOf, NonZeroU7, NonZeroU256, NonZeroUint, SignedNonZero, UnsignedNonZero,
};

/// Extracts the panic message produced by `f`.
fn msg_of<T>(f: impl FnOnce() -> T) -> String {
  panic_of(f).expect("expected panic").0
}

/// Calls `FixedNonZero::new_unchecked` through the trait, whose safe checked body panics on zero
/// in every build and reports the caller of this function.
#[track_caller]
fn unchecked<T: FixedNonZero>(value: T::Integer) -> T {
  // SAFETY: every implementation of `FixedNonZero::new_unchecked` checks `value` in every build and
  // panics on zero without `unsafe` code, so calling it with zero in a panic test has no undefined
  // behavior, and calling it with a non-zero value satisfies the trait contract.
  unsafe { T::new_unchecked(value) }
}

/// Deterministic sample values (including zero for `UnsignedNonZero::checked_add` and
/// `saturating_add`) for a native unsigned type above 8 bits.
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
      Tier::Debug => 4,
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

/// Deterministic sample values for a native signed type above 8 bits.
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
      Tier::Debug => 4,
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

/// Cartesian pairs over a capped sample slice so wide pair checks finish quickly in every tier.
fn sample_pairs<T: Copy>(values: &[T]) -> Vec<(T, T)> {
  let cap = match tier() {
    Tier::Full => values.len(),
    Tier::Debug => 16,
    Tier::Miri => 8,
  };
  let mut picked: Vec<T> = Vec::new();
  if values.len() <= cap {
    picked.extend_from_slice(values);
  } else {
    let half = cap / 2;
    picked.extend_from_slice(&values[..half]);
    picked.extend_from_slice(&values[values.len() - (cap - half)..]);
  }
  picked
    .iter()
    .flat_map(|&a| picked.iter().map(move |&b| (a, b)))
    .collect()
}

/// Checks every item of `FixedNonZero`, `NonZeroLimits`, `ConstNonZeroLimits`, and `IntegerNonZero`
/// on `NonZero<$ty>` against `$twin` (`NonZeroUint<UN, NonZero<uN>>` or
/// `NonZeroInt<UN, NonZero<iN>>`) and against std's stable `NonZero` methods.
macro_rules! check_common_nonzero {
  ($ty:ty, $twin_int:ty, $twin:ty, $values:expr, $pairs:expr) => {{
    type T = $ty;
    type NZ = NonZero<T>;
    type TwinInt = $twin_int;
    type Twin = $twin;

    let values: Vec<T> = $values;
    let pairs: Vec<(T, T)> = $pairs;

    // `NonZeroOf<T>` is `core::num::NonZero<T>`, and limits match both std and `Twin`.
    assert_eq!(TypeId::of::<NonZeroOf<T>>(), TypeId::of::<NZ>());
    let min_witness: NonZeroOf<T> = NZ::MIN;
    let max_witness: NZ = <NonZeroOf<T> as ConstNonZeroLimits>::MAX;
    assert_eq!((min_witness, max_witness), (NZ::MIN, NZ::MAX));

    assert_eq!(<NZ as FixedNonZero>::BITS, NZ::BITS);
    assert_eq!(<NZ as FixedNonZero>::BITS, Twin::BITS);
    assert_eq!(<NZ as NonZeroLimits>::min_value(), NZ::MIN);
    assert_eq!(<NZ as NonZeroLimits>::max_value(), NZ::MAX);
    assert_eq!(<NZ as ConstNonZeroLimits>::MIN, NZ::MIN);
    assert_eq!(<NZ as ConstNonZeroLimits>::MAX, NZ::MAX);
    assert_eq!(
      <NZ as NonZeroLimits>::min_value().get(),
      Twin::MIN.get().value()
    );
    assert_eq!(
      <NZ as NonZeroLimits>::max_value().get(),
      Twin::MAX.get().value()
    );

    // Zero returns `None` from `FixedNonZero::new`, matching `Twin::new` and `NonZero::new`.
    assert_eq!(<NZ as FixedNonZero>::new(0), None);
    assert_eq!(Twin::new(TwinInt::ZERO), None);
    assert_eq!(NZ::new(0), None);

    let amounts = shift_amounts(T::BITS);
    let exps: &[u32] = if tier().is_miri() {
      &[0, 1, 2, 5]
    } else {
      &[0, 1, 2, 3, 7, 8, T::BITS, u32::MAX]
    };

    for &x in &values {
      let Some(n) = NZ::new(x) else {
        assert_eq!(<NZ as FixedNonZero>::new(x), None);
        continue;
      };
      let tx = Twin::new(TwinInt::new(x)).expect("non-zero");
      assert_eq!(<NZ as FixedNonZero>::new(x), Some(n));
      assert_eq!(FixedNonZero::get(n), x);
      assert_eq!(FixedNonZero::get(n), tx.get().value());
      assert_eq!(FixedNonZero::get(n), n.get());
      assert_eq!(unchecked::<NZ>(x), n);

      // Text parsing, formatting, and supertraits.
      for radix in [2u32, 8, 10, 16, 36] {
        #[cfg(any(feature = "std", feature = "alloc"))]
        {
          let text = FixedNonZero::to_str_radix(&n, radix);
          assert_eq!(text, tx.to_str_radix(radix));
          assert_eq!(<NZ as FixedNonZero>::from_str_radix(&text, radix), Ok(n));
          assert_eq!(
            <NZ as FixedNonZero>::from_str_radix(&text, radix),
            NZ::from_str_radix(&text, radix)
          );
        }
        if radix == 10 {
          let dec = n.to_string();
          assert_eq!(<NZ as FixedNonZero>::from_str_radix(&dec, 10), Ok(n));
          assert_eq!(
            <NZ as FixedNonZero>::from_str_radix(&dec, 10),
            NZ::from_str_radix(&dec, 10)
          );
          assert_eq!(dec.parse::<NZ>(), Ok(n));
        }
      }
      assert_eq!(
        format!("{n} {n:?} {n:#b} {n:#o} {n:#x} {n:#X} {n:e} {n:E}"),
        format!("{tx} {tx:?} {tx:#b} {tx:#o} {tx:#x} {tx:#X} {tx:e} {tx:E}")
      );

      // Bit counts, highest/lowest one, isolation, bit reversal, rotations, and powers.
      assert_eq!(FixedNonZero::leading_zeros(&n), tx.leading_zeros());
      assert_eq!(FixedNonZero::leading_zeros(&n), n.leading_zeros());
      assert_eq!(FixedNonZero::trailing_zeros(&n), tx.trailing_zeros());
      assert_eq!(FixedNonZero::trailing_zeros(&n), n.trailing_zeros());
      assert_eq!(FixedNonZero::count_ones(&n), tx.count_ones());
      assert_eq!(FixedNonZero::count_ones(&n), n.count_ones());
      assert_eq!(FixedNonZero::highest_one(&n), tx.highest_one());
      assert_eq!(FixedNonZero::highest_one(&n), n.highest_one());
      assert_eq!(FixedNonZero::lowest_one(&n), tx.lowest_one());
      assert_eq!(FixedNonZero::lowest_one(&n), n.lowest_one());
      assert_eq!(
        FixedNonZero::isolate_highest_one(&n).get(),
        tx.isolate_highest_one().get().value()
      );
      assert_eq!(
        FixedNonZero::isolate_highest_one(&n),
        n.isolate_highest_one()
      );
      assert_eq!(
        FixedNonZero::isolate_lowest_one(&n).get(),
        tx.isolate_lowest_one().get().value()
      );
      assert_eq!(FixedNonZero::isolate_lowest_one(&n), n.isolate_lowest_one());
      assert_eq!(
        FixedNonZero::reverse_bits(&n).get(),
        tx.reverse_bits().get().value()
      );
      assert_eq!(FixedNonZero::reverse_bits(&n).get(), x.reverse_bits());

      for &k in &amounts {
        assert_eq!(
          FixedNonZero::rotate_left(&n, k).get(),
          tx.rotate_left(k).get().value()
        );
        assert_eq!(FixedNonZero::rotate_left(&n, k).get(), x.rotate_left(k));
        assert_eq!(
          FixedNonZero::rotate_right(&n, k).get(),
          tx.rotate_right(k).get().value()
        );
        assert_eq!(FixedNonZero::rotate_right(&n, k).get(), x.rotate_right(k));
      }

      for &exp in exps {
        assert_eq!(
          FixedNonZero::checked_pow(&n, exp).map(NZ::get),
          tx.checked_pow(exp).map(|p| p.get().value())
        );
        assert_eq!(FixedNonZero::checked_pow(&n, exp), n.checked_pow(exp));
        assert_eq!(
          FixedNonZero::saturating_pow(&n, exp).get(),
          tx.saturating_pow(exp).get().value()
        );
        assert_eq!(FixedNonZero::saturating_pow(&n, exp), n.saturating_pow(exp));
      }
    }

    for bad in [
      "0",
      "+0",
      "-0",
      "",
      "+",
      "-",
      "zz",
      "99999999999999999999999999999999999999999",
    ] {
      assert_eq!(
        <NZ as FixedNonZero>::from_str_radix(bad, 10),
        Twin::from_str_radix(bad, 10).map(|v| NZ::new(v.get().value()).expect("non-zero"))
      );
      assert_eq!(
        <NZ as FixedNonZero>::from_str_radix(bad, 10),
        NZ::from_str_radix(bad, 10)
      );
    }

    for &(a, b) in &pairs {
      let (Some(na), Some(nb)) = (NZ::new(a), NZ::new(b)) else {
        continue;
      };
      let ta = Twin::new(TwinInt::new(a)).expect("non-zero");
      let tb = Twin::new(TwinInt::new(b)).expect("non-zero");
      assert_eq!(
        FixedNonZero::checked_mul(&na, &nb).map(NZ::get),
        ta.checked_mul(&tb).map(|p| p.get().value())
      );
      assert_eq!(FixedNonZero::checked_mul(&na, &nb), na.checked_mul(nb));
      assert_eq!(
        FixedNonZero::saturating_mul(&na, &nb).get(),
        ta.saturating_mul(&tb).get().value()
      );
      assert_eq!(
        FixedNonZero::saturating_mul(&na, &nb),
        na.saturating_mul(nb)
      );
      assert_eq!(na.cmp(&nb), ta.cmp(&tb));
    }
  }};
}

/// Checks every item of `UnsignedNonZero` (and shared `FixedNonZero` / limits / `IntegerNonZero`)
/// on `NonZero<$uint>` against `NonZeroUint<$bits, NonZero<$uint>>` and std's `NonZero<$uint>`.
macro_rules! check_unsigned_nonzero {
  ($uint:ty, $int:ty, $bits:ty, $values:expr, $pairs:expr) => {{
    type U = $uint;
    type I = $int;
    type NZ = NonZero<U>;
    type TwinInt = Uint<$bits, U>;
    type Twin = NonZeroUint<$bits, NZ>;

    let values: Vec<U> = $values;
    let pairs: Vec<(U, U)> = $pairs;

    check_common_nonzero!(
      $uint,
      Uint<$bits, $uint>,
      NonZeroUint<$bits, NonZero<$uint>>,
      values.clone(),
      pairs.clone()
    );

    assert_eq!(
      TypeId::of::<<NZ as UnsignedNonZero>::Signed>(),
      TypeId::of::<NonZero<I>>()
    );

    for &x in &values {
      let Some(n) = NZ::new(x) else {
        continue;
      };
      let tx = Twin::new(TwinInt::new(x)).expect("non-zero");

      assert_eq!(
        UnsignedNonZero::checked_next_power_of_two(&n).map(NZ::get),
        tx.checked_next_power_of_two().map(|p| p.get().value())
      );
      assert_eq!(
        UnsignedNonZero::checked_next_power_of_two(&n),
        n.checked_next_power_of_two()
      );
      assert_eq!(UnsignedNonZero::ilog2(&n), tx.ilog2());
      assert_eq!(UnsignedNonZero::ilog2(&n), n.ilog2());
      assert_eq!(UnsignedNonZero::ilog10(&n), tx.ilog10());
      assert_eq!(UnsignedNonZero::ilog10(&n), n.ilog10());
      assert_eq!(UnsignedNonZero::is_power_of_two(&n), tx.is_power_of_two());
      assert_eq!(UnsignedNonZero::is_power_of_two(&n), n.is_power_of_two());
      assert_eq!(UnsignedNonZero::isqrt(&n).get(), tx.isqrt().get().value());
      assert_eq!(UnsignedNonZero::isqrt(&n), n.isqrt());
      assert_eq!(UnsignedNonZero::bit_width(&n), tx.bit_width());
      assert_eq!(UnsignedNonZero::bit_width(&n), n.bit_width());
      assert_eq!(
        UnsignedNonZero::cast_signed(n).get(),
        tx.cast_signed().get().value()
      );
      assert_eq!(UnsignedNonZero::cast_signed(n), n.cast_signed());
    }

    for &(a, b) in &pairs {
      let Some(na) = NZ::new(a) else {
        continue;
      };
      let ta = Twin::new(TwinInt::new(a)).expect("non-zero");
      let tb_int = TwinInt::new(b);
      assert_eq!(
        UnsignedNonZero::checked_add(&na, &b).map(NZ::get),
        ta.checked_add(&tb_int).map(|s| s.get().value())
      );
      assert_eq!(UnsignedNonZero::checked_add(&na, &b), na.checked_add(b));
      assert_eq!(
        UnsignedNonZero::saturating_add(&na, &b).get(),
        ta.saturating_add(&tb_int).get().value()
      );
      assert_eq!(
        UnsignedNonZero::saturating_add(&na, &b),
        na.saturating_add(b)
      );

      if let Some(nb) = NZ::new(b) {
        let tb = Twin::new(tb_int).expect("non-zero");
        assert_eq!(
          UnsignedNonZero::midpoint(&na, &nb).get(),
          ta.midpoint(&tb).get().value()
        );
        assert_eq!(UnsignedNonZero::midpoint(&na, &nb), na.midpoint(nb));
        assert_eq!(
          UnsignedNonZero::div_ceil(&na, &nb).get(),
          ta.div_ceil(&tb).get().value()
        );
        assert_eq!(UnsignedNonZero::div_ceil(&na, &nb), na.div_ceil(nb));
      }
    }
  }};
}

/// Checks every item of `SignedNonZero` (and shared `FixedNonZero` / limits / `IntegerNonZero`)
/// on `NonZero<$int>` against `NonZeroInt<$bits, NonZero<$int>>` and std's `NonZero<$int>`.
macro_rules! check_signed_nonzero {
  ($int:ty, $uint:ty, $bits:ty, $values:expr, $pairs:expr) => {{
    type I = $int;
    type U = $uint;
    type NZ = NonZero<I>;
    type TwinInt = Int<$bits, I>;
    type Twin = NonZeroInt<$bits, NZ>;

    let values: Vec<I> = $values;
    let pairs: Vec<(I, I)> = $pairs;

    check_common_nonzero!(
      $int,
      Int<$bits, $int>,
      NonZeroInt<$bits, NonZero<$int>>,
      values.clone(),
      pairs
    );

    assert_eq!(
      TypeId::of::<<NZ as SignedNonZero>::Unsigned>(),
      TypeId::of::<NonZero<U>>()
    );

    for &x in &values {
      let Some(n) = NZ::new(x) else {
        continue;
      };
      let tx = Twin::new(TwinInt::new(x)).expect("non-zero");

      assert_eq!(SignedNonZero::is_negative(&n), tx.is_negative());
      assert_eq!(SignedNonZero::is_negative(&n), n.is_negative());
      assert_eq!(SignedNonZero::is_positive(&n), tx.is_positive());
      assert_eq!(SignedNonZero::is_positive(&n), n.is_positive());

      let (neg, neg_ov) = SignedNonZero::overflowing_neg(&n);
      let (t_neg, t_neg_ov) = tx.overflowing_neg();
      assert_eq!((neg.get(), neg_ov), (t_neg.get().value(), t_neg_ov));
      assert_eq!((neg, neg_ov), n.overflowing_neg());

      assert_eq!(
        SignedNonZero::checked_neg(&n).map(NZ::get),
        tx.checked_neg().map(|v| v.get().value())
      );
      assert_eq!(SignedNonZero::checked_neg(&n), n.checked_neg());
      assert_eq!(
        SignedNonZero::wrapping_neg(&n).get(),
        tx.wrapping_neg().get().value()
      );
      assert_eq!(SignedNonZero::wrapping_neg(&n), n.wrapping_neg());
      assert_eq!(
        SignedNonZero::saturating_neg(&n).get(),
        tx.saturating_neg().get().value()
      );
      assert_eq!(SignedNonZero::saturating_neg(&n), n.saturating_neg());

      let (abs, abs_ov) = SignedNonZero::overflowing_abs(&n);
      let (t_abs, t_abs_ov) = tx.overflowing_abs();
      assert_eq!((abs.get(), abs_ov), (t_abs.get().value(), t_abs_ov));
      assert_eq!((abs, abs_ov), n.overflowing_abs());

      assert_eq!(
        SignedNonZero::checked_abs(&n).map(NZ::get),
        tx.checked_abs().map(|v| v.get().value())
      );
      assert_eq!(SignedNonZero::checked_abs(&n), n.checked_abs());
      assert_eq!(
        SignedNonZero::wrapping_abs(&n).get(),
        tx.wrapping_abs().get().value()
      );
      assert_eq!(SignedNonZero::wrapping_abs(&n), n.wrapping_abs());
      assert_eq!(
        SignedNonZero::saturating_abs(&n).get(),
        tx.saturating_abs().get().value()
      );
      assert_eq!(SignedNonZero::saturating_abs(&n), n.saturating_abs());

      if x != I::MIN {
        assert_eq!(SignedNonZero::abs(&n).get(), tx.abs().get().value());
        assert_eq!(SignedNonZero::abs(&n), n.abs());
      }

      assert_eq!(
        SignedNonZero::unsigned_abs(&n).get(),
        tx.unsigned_abs().get().value()
      );
      assert_eq!(SignedNonZero::unsigned_abs(&n), n.unsigned_abs());
      assert_eq!(
        SignedNonZero::cast_unsigned(n).get(),
        tx.cast_unsigned().get().value()
      );
      assert_eq!(SignedNonZero::cast_unsigned(n), n.cast_unsigned());
    }
  }};
}

#[inline(never)]
fn check_u8() {
  let values: Vec<u8> = small_values(8, false, true)
    .into_iter()
    .map(|v| v as u8)
    .collect();
  let pairs: Vec<(u8, u8)> = small_pairs(8, false, true)
    .into_iter()
    .map(|(a, b)| (a as u8, b as u8))
    .collect();
  check_unsigned_nonzero!(u8, i8, U8, values, pairs);
}

#[inline(never)]
fn check_u16() {
  let values = uint_samples!(u16);
  let pairs = sample_pairs(&values);
  check_unsigned_nonzero!(u16, i16, U16, values, pairs);
}

#[inline(never)]
fn check_u32() {
  let values = uint_samples!(u32);
  let pairs = sample_pairs(&values);
  check_unsigned_nonzero!(u32, i32, U32, values, pairs);
}

#[inline(never)]
fn check_u64() {
  let values = uint_samples!(u64);
  let pairs = sample_pairs(&values);
  check_unsigned_nonzero!(u64, i64, U64, values, pairs);
}

#[inline(never)]
fn check_u128() {
  let values = uint_samples!(u128);
  let pairs = sample_pairs(&values);
  check_unsigned_nonzero!(u128, i128, U128, values, pairs);
}

#[inline(never)]
fn check_i8() {
  let values: Vec<i8> = small_values(8, true, true)
    .into_iter()
    .map(|v| v as i8)
    .collect();
  let pairs: Vec<(i8, i8)> = small_pairs(8, true, true)
    .into_iter()
    .map(|(a, b)| (a as i8, b as i8))
    .collect();
  check_signed_nonzero!(i8, u8, U8, values, pairs);
}

#[inline(never)]
fn check_i16() {
  let values = int_samples!(i16, u16);
  let pairs = sample_pairs(&values);
  check_signed_nonzero!(i16, u16, U16, values, pairs);
}

#[inline(never)]
fn check_i32() {
  let values = int_samples!(i32, u32);
  let pairs = sample_pairs(&values);
  check_signed_nonzero!(i32, u32, U32, values, pairs);
}

#[inline(never)]
fn check_i64() {
  let values = int_samples!(i64, u64);
  let pairs = sample_pairs(&values);
  check_signed_nonzero!(i64, u64, U64, values, pairs);
}

#[inline(never)]
fn check_i128() {
  let values = int_samples!(i128, u128);
  let pairs = sample_pairs(&values);
  check_signed_nonzero!(i128, u128, U128, values, pairs);
}

#[test]
fn native_unsigned_nonzero_traits_match_twin_and_std() {
  check_u8();
  check_u16();
  check_u32();
  check_u64();
  check_u128();
}

#[test]
fn native_signed_nonzero_traits_match_twin_and_std() {
  check_i8();
  check_i16();
  check_i32();
  check_i64();
  check_i128();
}

#[test]
fn native_nonzero_panics_track_caller() {
  let zero_msg = "`new_unchecked` requires a value that is not zero".to_string();
  panics_here!(unchecked::<NonZero<u8>>(0), zero_msg);
  panics_here!(unchecked::<NonZero<u16>>(0), zero_msg);
  panics_here!(unchecked::<NonZero<u32>>(0), zero_msg);
  panics_here!(unchecked::<NonZero<u64>>(0), zero_msg);
  panics_here!(unchecked::<NonZero<u128>>(0), zero_msg);
  panics_here!(unchecked::<NonZero<i8>>(0), zero_msg);
  panics_here!(unchecked::<NonZero<i16>>(0), zero_msg);
  panics_here!(unchecked::<NonZero<i32>>(0), zero_msg);
  panics_here!(unchecked::<NonZero<i64>>(0), zero_msg);
  panics_here!(unchecked::<NonZero<i128>>(0), zero_msg);

  type NZU8 = NonZero<u8>;
  type NZI64 = NonZero<i64>;
  let rad = msg_of(|| {
    let _ = NonZeroUint::<U8, NonZero<u8>>::from_str_radix("1", 1);
  });
  panics_here!(<NZU8 as FixedNonZero>::from_str_radix("1", 1), rad);
  panics_here!(<NZI64 as FixedNonZero>::from_str_radix("1", 37), rad);
  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    let to_rad = msg_of(|| {
      let _ = NonZeroUint::<U8, NonZero<u8>>::MIN.to_str_radix(1);
    });
    let one_u8 = NonZero::<u8>::MIN;
    let one_i32 = NonZero::<i32>::MAX;
    panics_here!(FixedNonZero::to_str_radix(&one_u8, 1), to_rad);
    panics_here!(FixedNonZero::to_str_radix(&one_i32, 37), to_rad);
  }

  let neg_ov = "attempt to negate with overflow".to_string();
  let min_i8 = NonZero::<i8>::MIN;
  let min_i16 = NonZero::<i16>::MIN;
  let min_i32 = NonZero::<i32>::MIN;
  let min_i64 = NonZero::<i64>::MIN;
  let min_i128 = NonZero::<i128>::MIN;
  overflows_here!(SignedNonZero::abs(&min_i8), neg_ov, min_i8);
  overflows_here!(SignedNonZero::abs(&min_i16), neg_ov, min_i16);
  overflows_here!(SignedNonZero::abs(&min_i32), neg_ov, min_i32);
  overflows_here!(SignedNonZero::abs(&min_i64), neg_ov, min_i64);
  overflows_here!(SignedNonZero::abs(&min_i128), neg_ov, min_i128);
}

/// Generic helper over `IntegerNonZero` and `FixedNonZero` that finds the first non-zero element,
/// squares it via `FixedNonZero::checked_mul`, and reads its value and bit counts.
fn first_nonzero_squared<T>(values: &[T]) -> Option<(u32, T, u32, u32)>
where
  T: FixedInteger + IntegerNonZero,
{
  let first: NonZeroOf<T> = values.iter().cloned().find_map(NonZeroOf::<T>::new)?;
  let ones = first.count_ones().get();
  let highest = first.highest_one();
  let sq = first.checked_mul(&first)?.get();
  Some((<NonZeroOf<T> as FixedNonZero>::BITS, sq, ones, highest))
}

/// Generic unsigned non-zero routine over `UnsignedNonZero` and `NonZeroLimits`.
fn exercise_unsigned_nonzero<T>() -> (u32, T::Integer, u32, u32, bool)
where
  T: UnsignedNonZero + NonZeroLimits,
  T::Signed: FixedNonZero,
{
  let min = T::min_value();
  let max = T::max_value();
  assert!(min < max);
  let six = T::from_str_radix("6", 10).expect("6 fits");
  let ten = T::from_str_radix("10", 10).expect("10 fits");
  let mid = six.midpoint(&ten);
  assert!(mid.is_power_of_two());
  let root = ten.isqrt();
  let ceil = ten.div_ceil(&six);
  assert_eq!(max.saturating_mul(&six), max);
  let signed_max = max.cast_signed();
  assert_eq!(signed_max.trailing_zeros(), 0);
  (
    T::BITS,
    ceil.checked_mul(&root).expect("2 * 3 fits").get(),
    mid.ilog2(),
    mid.bit_width().get(),
    ten.is_power_of_two(),
  )
}

/// Generic signed non-zero routine over `SignedNonZero` and `NonZeroLimits`.
fn exercise_signed_nonzero<T>() -> (u32, T::Integer, <T::Unsigned as FixedNonZero>::Integer)
where
  T: SignedNonZero + NonZeroLimits,
  T::Unsigned: FixedNonZero,
{
  let min = T::min_value();
  let max = T::max_value();
  assert!(min.is_negative() && max.is_positive());
  assert_eq!(min.checked_abs(), None);
  assert_eq!(min.saturating_abs(), max);
  let minus_six = T::from_str_radix("-6", 10).expect("-6 fits");
  let six = minus_six.abs();
  let min_mag = min.unsigned_abs().get();
  (T::BITS, six.get(), min_mag)
}

const fn const_nonzero_limits<T: ConstNonZeroLimits>() -> [T; 2] {
  [T::MIN, T::MAX]
}

#[test]
fn generic_functions_work_across_native_subwidth_wide_and_heap_nonzero() {
  assert_eq!(
    first_nonzero_squared(&[0u8, 0, 5, 9]),
    Some((8, 25u8, 2, 2))
  );
  assert_eq!(first_nonzero_squared(&[0u64, 12]), Some((64, 144u64, 2, 3)));
  assert_eq!(
    first_nonzero_squared(&[u7::ZERO, u7::new(5)]),
    Some((7, u7::new(25), 2, 2))
  );
  assert_eq!(
    first_nonzero_squared(&[u256::ZERO, u256::from(5u64)]),
    Some((256, u256::from(25u64), 2, 2))
  );
  assert_eq!(first_nonzero_squared(&[0i8, -5]), Some((8, 25i8, 7, 7)));
  assert_eq!(
    first_nonzero_squared(&[0i64, -5]),
    Some((64, 25i64, 63, 63))
  );
  assert_eq!(
    first_nonzero_squared(&[i7::ZERO, i7::new(-5)]),
    Some((7, i7::new(25), 6, 6))
  );
  assert_eq!(
    first_nonzero_squared(&[i256::ZERO, i256::from(-5)]),
    Some((256, i256::from(25), 255, 255))
  );
  assert_eq!(first_nonzero_squared(&[0u8, 0]), None);
  assert_eq!(first_nonzero_squared(&[i256::ZERO]), None);

  assert_eq!(
    exercise_unsigned_nonzero::<NonZero<u8>>(),
    (8, 6u8, 3, 4, false)
  );
  assert_eq!(
    exercise_unsigned_nonzero::<NonZero<u64>>(),
    (64, 6u64, 3, 4, false)
  );
  assert_eq!(
    exercise_unsigned_nonzero::<NonZeroU7>(),
    (7, u7::new(6), 3, 4, false)
  );
  assert_eq!(
    exercise_unsigned_nonzero::<NonZeroU256>(),
    (256, u256::from(6u64), 3, 4, false)
  );

  assert_eq!(exercise_signed_nonzero::<NonZero<i8>>(), (8, 6i8, 128u8));
  assert_eq!(
    exercise_signed_nonzero::<NonZero<i64>>(),
    (64, 6i64, 1u64 << 63u32)
  );
  assert_eq!(
    exercise_signed_nonzero::<NonZeroI7>(),
    (7, i7::new(6), u7::new(64))
  );
  assert_eq!(
    exercise_signed_nonzero::<NonZeroI256>(),
    (256, i256::from(6), i256::MIN.unsigned_abs())
  );

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    type BoxU = Uint<U256, Box<[u64; 4]>>;
    type BoxI = Int<U256, Box<[u64; 4]>>;
    type BoxNZU = NonZeroOf<BoxU>;
    type BoxNZI = NonZeroOf<BoxI>;

    assert_eq!(
      first_nonzero_squared(&[BoxU::zero(), BoxU::from(5u64)]),
      Some((256, BoxU::from(25u64), 2, 2))
    );
    assert_eq!(
      first_nonzero_squared(&[BoxI::zero(), BoxI::from(-5)]),
      Some((256, BoxI::from(25), 255, 255))
    );
    assert_eq!(
      exercise_unsigned_nonzero::<BoxNZU>(),
      (256, BoxU::from(6u64), 3, 4, false)
    );
    assert_eq!(
      exercise_signed_nonzero::<BoxNZI>(),
      (256, BoxI::from(6), BoxI::min_value().unsigned_abs())
    );
  }

  const U8_LIM: [NonZero<u8>; 2] = const_nonzero_limits();
  const I64_LIM: [NonZero<i64>; 2] = const_nonzero_limits();
  const U256_LIM: [NonZeroU256; 2] = const_nonzero_limits();
  assert_eq!(U8_LIM, [NonZero::<u8>::MIN, NonZero::<u8>::MAX]);
  assert_eq!(I64_LIM, [NonZero::<i64>::MIN, NonZero::<i64>::MAX]);
  assert_eq!(U256_LIM, [NonZeroU256::MIN, NonZeroU256::MAX]);
}

#[test]
fn method_resolution_on_native_nonzero_values_and_references() {
  let x = NonZero::<u8>::new(10).expect("non-zero");
  let y = NonZero::<u8>::new(3).expect("non-zero");
  // Value receiver calls std's inherent methods taking operands by value.
  assert_eq!(x.checked_mul(y), NonZero::<u8>::new(30));
  assert_eq!(x.checked_add(5), NonZero::<u8>::new(15));
  assert_eq!(x.leading_zeros(), 4);

  // Reference receiver `&NonZero<u8>` matches the `&self` trait methods first.
  let rx: &NonZero<u8> = &x;
  assert_eq!(rx.checked_mul(&y), NonZero::<u8>::new(30));
  assert_eq!(rx.saturating_mul(&NonZero::<u8>::MAX), NonZero::<u8>::MAX);
  assert_eq!(rx.checked_add(&5), NonZero::<u8>::new(15));
  assert_eq!(rx.midpoint(&y), NonZero::<u8>::new(6).unwrap());
  assert_eq!(rx.div_ceil(&y), NonZero::<u8>::new(4).unwrap());
  assert_eq!(rx.leading_zeros(), 4);
  assert_eq!(
    FixedNonZero::reverse_bits(&x),
    NonZero::<u8>::new(10u8.reverse_bits()).unwrap()
  );
  assert_eq!(
    FixedNonZero::rotate_left(&x, 2),
    NonZero::<u8>::new(40).unwrap()
  );
  assert_eq!((*rx).checked_mul(y), NonZero::<u8>::new(30));

  let neg = NonZero::<i16>::new(-12).expect("non-zero");
  let rneg: &NonZero<i16> = &neg;
  assert!(rneg.is_negative() && !rneg.is_positive());
  assert_eq!(rneg.unsigned_abs(), NonZero::<u16>::new(12).unwrap());
  assert_eq!((*rneg).checked_abs(), NonZero::<i16>::new(12));

  let items = [x, y];
  let products: Vec<Option<NonZero<u8>>> = items.iter().map(|&v| v.checked_mul(y)).collect();
  assert_eq!(products, [NonZero::<u8>::new(30), NonZero::<u8>::new(9)]);
}
