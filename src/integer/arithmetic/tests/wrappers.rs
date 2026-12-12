//! Semantics, traits, inherent items, formatting, literals, serde, heap storages and panics of
//! [`Wrapping`](crate::Wrapping) and [`Saturating`](crate::Saturating).

use core::{
  borrow::{Borrow, BorrowMut},
  cmp::Ordering,
  hash::{Hash, Hasher},
  mem::{align_of, size_of},
  num::{Saturating as CoreSaturating, Wrapping as CoreWrapping},
  ops::{
    BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not, Shl, ShlAssign, Shr,
    ShrAssign,
  },
  str::FromStr,
};
use std::collections::{BTreeMap, hash_map::DefaultHasher};

use super::*;
use crate::{
  IntRepr, IntegerByteOrder, Saturating, UintRepr, Wrapping, i0, i1, i2, i24, i65, i129, i200, n,
  u0, u1, u24, u65, u129, u200,
};

/// Checks all four binary value/reference combinations and all four compound assignment forms
/// (`W`, `&W`, `T`, `&T`) of `$op` / `$assign` on `$wrapper<$ty>` against `$expected`.
macro_rules! assert_wrapper_binop {
  ($wrapper:ident, $x:expr, $y:expr, $op:tt, $assign:tt, $expected:expr) => {{
    let (raw_x, raw_y) = (($x).clone(), ($y).clone());
    let expected = $wrapper($expected);
    let (wx, wy) = ($wrapper(raw_x.clone()), $wrapper(raw_y.clone()));
    assert_eq!(wx $op wy, expected);
    let (wx, wy) = ($wrapper(raw_x.clone()), $wrapper(raw_y.clone()));
    let wyr = &wy;
    assert_eq!(wx $op wyr, expected);
    let (wx, wy) = ($wrapper(raw_x.clone()), $wrapper(raw_y.clone()));
    let wxr = &wx;
    assert_eq!(wxr $op wy, expected);
    let (wx, wy) = ($wrapper(raw_x.clone()), $wrapper(raw_y.clone()));
    let (wxr, wyr) = (&wx, &wy);
    assert_eq!(wxr $op wyr, expected);

    let mut target = $wrapper(raw_x.clone());
    target $assign $wrapper(raw_y.clone());
    assert_eq!(target, expected);

    let mut target = $wrapper(raw_x.clone());
    let wy = $wrapper(raw_y.clone());
    let wyr = &wy;
    target $assign wyr;
    assert_eq!(target, expected);

    let mut target = $wrapper(raw_x.clone());
    target $assign raw_y.clone();
    assert_eq!(target, expected);

    let mut target = $wrapper(raw_x);
    let raw_yr = &raw_y;
    target $assign raw_yr;
    assert_eq!(target, expected);
  }};
}

/// Checks all four binary value/reference combinations without compound assignment (for shared
/// heap pointers `Rc`, `Arc`, `TriompheArc`, which are not `UintReprMut` / `IntReprMut`).
#[cfg(any(
  feature = "std",
  feature = "alloc",
  all(feature = "triomphe", target_has_atomic = "ptr")
))]
macro_rules! assert_shared_binop {
  ($wrapper:ident, $x:expr, $y:expr, $op:tt, $expected:expr) => {{
    let (raw_x, raw_y) = (($x).clone(), ($y).clone());
    let expected = $wrapper($expected);
    let keep_x = raw_x.clone();
    let keep_y = raw_y.clone();
    assert_eq!($wrapper(raw_x.clone()) $op $wrapper(raw_y.clone()), expected);
    let wy = $wrapper(raw_y.clone());
    let wyr = &wy;
    assert_eq!($wrapper(raw_x.clone()) $op wyr, expected);
    let wx = $wrapper(raw_x.clone());
    let wxr = &wx;
    assert_eq!(wxr $op $wrapper(raw_y.clone()), expected);
    let (wx, wy) = ($wrapper(raw_x.clone()), $wrapper(raw_y.clone()));
    let (wxr, wyr) = (&wx, &wy);
    assert_eq!(wxr $op wyr, expected);
    assert_eq!(raw_x, keep_x);
    assert_eq!(raw_y, keep_y);
  }};
}

/// Checks all six forms of a shift operator (`(W, u32)`, `(W, &u32)`, `(&W, u32)`, `(&W, &u32)`,
/// `<<= u32`, `<<= &u32`) on `Wrapping<T>`.
macro_rules! assert_wrapping_shift {
  ($x:expr, $amount:expr, $op:tt, $assign:tt, $expected:expr) => {{
    let raw = $x;
    let amount: u32 = $amount;
    let amount_r = &amount;
    let expected = Wrapping($expected);
    assert_eq!(Wrapping(raw.clone()) $op amount, expected);
    assert_eq!(Wrapping(raw.clone()) $op amount_r, expected);
    let wx = Wrapping(raw.clone());
    let wxr = &wx;
    assert_eq!(wxr $op amount, expected);
    assert_eq!(wxr $op amount_r, expected);

    let mut target = Wrapping(raw.clone());
    target $assign amount;
    assert_eq!(target, expected);

    let mut target = Wrapping(raw);
    target $assign amount_r;
    assert_eq!(target, expected);
  }};
}

/// Checks all operators (binary, unary, bitwise, shifts) and two-item `Sum` on `Wrapping<U>` and
/// `Saturating<U>` for an unsigned mutable storage against `U`'s wrapping and saturating methods.
fn check_unsigned_pair<B, R>(x: &Uint<B, R>, y: &Uint<B, R>, shifts: &[u32])
where
  B: FitsBits<R>,
  R: UintReprMut + Clone + PartialEq + Debug,
{
  assert_wrapper_binop!(Wrapping, x, y, +, +=, x.wrapping_add(y));
  assert_wrapper_binop!(Wrapping, x, y, -, -=, x.wrapping_sub(y));
  assert_wrapper_binop!(Wrapping, x, y, *, *=, x.wrapping_mul(y));
  assert_wrapper_binop!(Wrapping, x, y, &, &=, x & y);
  assert_wrapper_binop!(Wrapping, x, y, |, |=, x | y);
  assert_wrapper_binop!(Wrapping, x, y, ^, ^=, x ^ y);

  assert_wrapper_binop!(Saturating, x, y, +, +=, x.saturating_add(y));
  assert_wrapper_binop!(Saturating, x, y, -, -=, x.saturating_sub(y));
  assert_wrapper_binop!(Saturating, x, y, *, *=, x.saturating_mul(y));
  assert_wrapper_binop!(Saturating, x, y, &, &=, x & y);
  assert_wrapper_binop!(Saturating, x, y, |, |=, x | y);
  assert_wrapper_binop!(Saturating, x, y, ^, ^=, x ^ y);

  if !y.is_zero() {
    assert_wrapper_binop!(Wrapping, x, y, /, /=, x.wrapping_div(y));
    assert_wrapper_binop!(Wrapping, x, y, %, %=, x.wrapping_rem(y));
    assert_wrapper_binop!(Saturating, x, y, /, /=, x.saturating_div(y));
    assert_wrapper_binop!(Saturating, x, y, %, %=, x % y);
  }

  let wx = Wrapping(x.clone());
  assert_eq!(-Wrapping(x.clone()), Wrapping(x.wrapping_neg()));
  assert_eq!(-&wx, Wrapping(x.wrapping_neg()));
  assert_eq!(!Wrapping(x.clone()), Wrapping(!x));
  assert_eq!(!&wx, Wrapping(!x));

  let sx = Saturating(x.clone());
  assert_eq!(!Saturating(x.clone()), Saturating(!x));
  assert_eq!(!&sx, Saturating(!x));

  for &k in shifts {
    assert_wrapping_shift!(x.clone(), k, <<, <<=, x.wrapping_shl(k));
    assert_wrapping_shift!(x.clone(), k, >>, >>=, x.wrapping_shr(k));
  }

  let w_pair = [Wrapping(x.clone()), Wrapping(y.clone())];
  assert_eq!(
    w_pair.iter().sum::<Wrapping<Uint<B, R>>>(),
    Wrapping(x.wrapping_add(y))
  );
  assert_eq!(
    w_pair.into_iter().sum::<Wrapping<Uint<B, R>>>(),
    Wrapping(x.wrapping_add(y))
  );

  let s_pair = [Saturating(x.clone()), Saturating(y.clone())];
  assert_eq!(
    s_pair.iter().sum::<Saturating<Uint<B, R>>>(),
    Saturating(x.saturating_add(y))
  );
  assert_eq!(
    s_pair.into_iter().sum::<Saturating<Uint<B, R>>>(),
    Saturating(x.saturating_add(y))
  );
}

/// Checks all operators (binary, unary, bitwise, shifts) and two-item `Sum` on `Wrapping<I>` and
/// `Saturating<I>` for a signed mutable storage against `I`'s wrapping and saturating methods.
fn check_signed_pair<B, R>(x: &Int<B, R>, y: &Int<B, R>, shifts: &[u32])
where
  B: FitsBits<R>,
  R: IntReprMut + Clone + PartialEq + Debug,
{
  assert_wrapper_binop!(Wrapping, x, y, +, +=, x.wrapping_add(y));
  assert_wrapper_binop!(Wrapping, x, y, -, -=, x.wrapping_sub(y));
  assert_wrapper_binop!(Wrapping, x, y, *, *=, x.wrapping_mul(y));
  assert_wrapper_binop!(Wrapping, x, y, &, &=, x & y);
  assert_wrapper_binop!(Wrapping, x, y, |, |=, x | y);
  assert_wrapper_binop!(Wrapping, x, y, ^, ^=, x ^ y);

  assert_wrapper_binop!(Saturating, x, y, +, +=, x.saturating_add(y));
  assert_wrapper_binop!(Saturating, x, y, -, -=, x.saturating_sub(y));
  assert_wrapper_binop!(Saturating, x, y, *, *=, x.saturating_mul(y));
  assert_wrapper_binop!(Saturating, x, y, &, &=, x & y);
  assert_wrapper_binop!(Saturating, x, y, |, |=, x | y);
  assert_wrapper_binop!(Saturating, x, y, ^, ^=, x ^ y);

  if !y.is_zero() {
    assert_wrapper_binop!(Wrapping, x, y, /, /=, x.wrapping_div(y));
    assert_wrapper_binop!(Wrapping, x, y, %, %=, x.wrapping_rem(y));
    assert_wrapper_binop!(Saturating, x, y, /, /=, x.saturating_div(y));
    if x.checked_rem(y).is_some() {
      assert_wrapper_binop!(Saturating, x, y, %, %=, x % y);
    }
  }

  let wx = Wrapping(x.clone());
  assert_eq!(-Wrapping(x.clone()), Wrapping(x.wrapping_neg()));
  assert_eq!(-&wx, Wrapping(x.wrapping_neg()));
  assert_eq!(!Wrapping(x.clone()), Wrapping(!x));
  assert_eq!(!&wx, Wrapping(!x));

  let sx = Saturating(x.clone());
  assert_eq!(-Saturating(x.clone()), Saturating(x.saturating_neg()));
  assert_eq!(-&sx, Saturating(x.saturating_neg()));
  assert_eq!(!Saturating(x.clone()), Saturating(!x));
  assert_eq!(!&sx, Saturating(!x));

  for &k in shifts {
    assert_wrapping_shift!(x.clone(), k, <<, <<=, x.wrapping_shl(k));
    assert_wrapping_shift!(x.clone(), k, >>, >>=, x.wrapping_shr(k));
  }

  let w_pair = [Wrapping(x.clone()), Wrapping(y.clone())];
  assert_eq!(
    w_pair.iter().sum::<Wrapping<Int<B, R>>>(),
    Wrapping(x.wrapping_add(y))
  );
  assert_eq!(
    w_pair.into_iter().sum::<Wrapping<Int<B, R>>>(),
    Wrapping(x.wrapping_add(y))
  );

  let s_pair = [Saturating(x.clone()), Saturating(y.clone())];
  assert_eq!(
    s_pair.iter().sum::<Saturating<Int<B, R>>>(),
    Saturating(x.saturating_add(y))
  );
  assert_eq!(
    s_pair.into_iter().sum::<Saturating<Int<B, R>>>(),
    Saturating(x.saturating_add(y))
  );
}

/// Checks `Product` (empty, one, two and three items, values and references) on unsigned wrappers.
fn check_unsigned_products<B, R>(values: &[Uint<B, R>])
where
  B: FitsBits<R> + NonZero,
  R: UintRepr + Clone + PartialEq + Debug,
{
  let one = <Uint<B, R> as IntegerOne>::one();
  assert_eq!(
    core::iter::empty::<Wrapping<Uint<B, R>>>().product::<Wrapping<Uint<B, R>>>(),
    Wrapping(one.clone())
  );
  assert_eq!(
    core::iter::empty::<&Wrapping<Uint<B, R>>>().product::<Wrapping<Uint<B, R>>>(),
    Wrapping(one.clone())
  );
  assert_eq!(
    core::iter::empty::<Saturating<Uint<B, R>>>().product::<Saturating<Uint<B, R>>>(),
    Saturating(one.clone())
  );
  assert_eq!(
    core::iter::empty::<&Saturating<Uint<B, R>>>().product::<Saturating<Uint<B, R>>>(),
    Saturating(one)
  );

  for x in values {
    for y in values {
      let w_expected = Wrapping(x.wrapping_mul(y));
      let w_items = [Wrapping(x.clone()), Wrapping(y.clone())];
      assert_eq!(w_items.iter().product::<Wrapping<Uint<B, R>>>(), w_expected);
      assert_eq!(
        w_items.into_iter().product::<Wrapping<Uint<B, R>>>(),
        w_expected
      );

      let s_expected = Saturating(x.saturating_mul(y));
      let s_items = [Saturating(x.clone()), Saturating(y.clone())];
      assert_eq!(
        s_items.iter().product::<Saturating<Uint<B, R>>>(),
        s_expected
      );
      assert_eq!(
        s_items.into_iter().product::<Saturating<Uint<B, R>>>(),
        s_expected
      );
    }
  }
}

/// Checks `Product` (empty, one, two and three items, values and references) on signed wrappers.
fn check_signed_products<B, R>(values: &[Int<B, R>])
where
  B: FitsBits<R> + IsGreater<U1, Output = True>,
  R: IntRepr + Clone + PartialEq + Debug,
{
  let one = <Int<B, R> as IntegerOne>::one();
  assert_eq!(
    core::iter::empty::<Wrapping<Int<B, R>>>().product::<Wrapping<Int<B, R>>>(),
    Wrapping(one.clone())
  );
  assert_eq!(
    core::iter::empty::<&Wrapping<Int<B, R>>>().product::<Wrapping<Int<B, R>>>(),
    Wrapping(one.clone())
  );
  assert_eq!(
    core::iter::empty::<Saturating<Int<B, R>>>().product::<Saturating<Int<B, R>>>(),
    Saturating(one.clone())
  );
  assert_eq!(
    core::iter::empty::<&Saturating<Int<B, R>>>().product::<Saturating<Int<B, R>>>(),
    Saturating(one)
  );

  for x in values {
    for y in values {
      let w_expected = Wrapping(x.wrapping_mul(y));
      let w_items = [Wrapping(x.clone()), Wrapping(y.clone())];
      assert_eq!(w_items.iter().product::<Wrapping<Int<B, R>>>(), w_expected);
      assert_eq!(
        w_items.into_iter().product::<Wrapping<Int<B, R>>>(),
        w_expected
      );

      let s_expected = Saturating(x.saturating_mul(y));
      let s_items = [Saturating(x.clone()), Saturating(y.clone())];
      assert_eq!(
        s_items.iter().product::<Saturating<Int<B, R>>>(),
        s_expected
      );
      assert_eq!(
        s_items.into_iter().product::<Saturating<Int<B, R>>>(),
        s_expected
      );
    }
  }
}

/// Checks every generic inherent method of `Wrapping<U>` and `Saturating<U>` on unsigned `U`.
fn check_unsigned_inherents<T>(x: &T, amounts: &[u32])
where
  T: FixedInteger
    + IntegerBits
    + UnsignedMath
    + WrappingOps
    + SaturatingOps
    + Clone
    + PartialEq
    + Debug,
{
  assert_eq!(Wrapping::<T>::BITS, T::BITS);
  assert_eq!(Saturating::<T>::BITS, T::BITS);

  let (wx, sx) = (Wrapping(x.clone()), Saturating(x.clone()));
  assert_eq!(wx.count_ones(), x.count_ones());
  assert_eq!(sx.count_ones(), x.count_ones());
  assert_eq!(wx.count_zeros(), x.count_zeros());
  assert_eq!(sx.count_zeros(), x.count_zeros());
  assert_eq!(wx.leading_zeros(), x.leading_zeros());
  assert_eq!(sx.leading_zeros(), x.leading_zeros());
  assert_eq!(wx.trailing_zeros(), x.trailing_zeros());
  assert_eq!(sx.trailing_zeros(), x.trailing_zeros());
  assert_eq!(wx.reverse_bits(), Wrapping(x.reverse_bits()));
  assert_eq!(sx.reverse_bits(), Saturating(x.reverse_bits()));
  assert_eq!(wx.is_power_of_two(), x.is_power_of_two());
  assert_eq!(sx.is_power_of_two(), x.is_power_of_two());
  assert_eq!(
    wx.next_power_of_two(),
    Wrapping(x.wrapping_next_power_of_two())
  );

  for &n in amounts {
    assert_eq!(wx.rotate_left(n), Wrapping(x.rotate_left(n)));
    assert_eq!(sx.rotate_left(n), Saturating(x.rotate_left(n)));
    assert_eq!(wx.rotate_right(n), Wrapping(x.rotate_right(n)));
    assert_eq!(sx.rotate_right(n), Saturating(x.rotate_right(n)));
  }

  for exp in [0u32, 1, 2, 3, 5] {
    assert_eq!(wx.pow(exp), Wrapping(x.wrapping_pow(exp)));
    assert_eq!(sx.pow(exp), Saturating(x.saturating_pow(exp)));
  }
}

/// Checks every generic inherent method of `Wrapping<I>` and `Saturating<I>` on signed `I`.
fn check_signed_inherents<T>(x: &T, amounts: &[u32])
where
  T: FixedInteger
    + IntegerBits
    + SignedFixedInteger
    + WrappingOps
    + SaturatingOps
    + Clone
    + PartialEq
    + Debug,
{
  assert_eq!(Wrapping::<T>::BITS, T::BITS);
  assert_eq!(Saturating::<T>::BITS, T::BITS);

  let (wx, sx) = (Wrapping(x.clone()), Saturating(x.clone()));
  assert_eq!(wx.count_ones(), x.count_ones());
  assert_eq!(sx.count_ones(), x.count_ones());
  assert_eq!(wx.count_zeros(), x.count_zeros());
  assert_eq!(sx.count_zeros(), x.count_zeros());
  assert_eq!(wx.leading_zeros(), x.leading_zeros());
  assert_eq!(sx.leading_zeros(), x.leading_zeros());
  assert_eq!(wx.trailing_zeros(), x.trailing_zeros());
  assert_eq!(sx.trailing_zeros(), x.trailing_zeros());
  assert_eq!(wx.reverse_bits(), Wrapping(x.reverse_bits()));
  assert_eq!(sx.reverse_bits(), Saturating(x.reverse_bits()));
  assert_eq!(wx.abs(), Wrapping(x.wrapping_abs()));
  assert_eq!(sx.abs(), Saturating(x.saturating_abs()));
  assert_eq!(wx.signum(), Wrapping(x.signum()));
  assert_eq!(sx.signum(), Saturating(x.signum()));
  assert_eq!(wx.is_positive(), x.is_positive());
  assert_eq!(sx.is_positive(), x.is_positive());
  assert_eq!(wx.is_negative(), x.is_negative());
  assert_eq!(sx.is_negative(), x.is_negative());

  for &n in amounts {
    assert_eq!(wx.rotate_left(n), Wrapping(x.rotate_left(n)));
    assert_eq!(sx.rotate_left(n), Saturating(x.rotate_left(n)));
    assert_eq!(wx.rotate_right(n), Wrapping(x.rotate_right(n)));
    assert_eq!(sx.rotate_right(n), Saturating(x.rotate_right(n)));
  }

  for exp in [0u32, 1, 2, 3, 5] {
    assert_eq!(wx.pow(exp), Wrapping(x.wrapping_pow(exp)));
    assert_eq!(sx.pow(exp), Saturating(x.saturating_pow(exp)));
  }
}

/// Checks byte-order inherent methods (`swap_bytes`, `to_be`, `to_le`, `from_be`, `from_le`).
fn check_byte_order_inherents<T: IntegerByteOrder + Clone + PartialEq + Debug>(x: &T) {
  let (wx, sx) = (Wrapping(x.clone()), Saturating(x.clone()));
  assert_eq!(wx.swap_bytes(), Wrapping(x.swap_bytes()));
  assert_eq!(sx.swap_bytes(), Saturating(x.swap_bytes()));
  assert_eq!(wx.to_be(), Wrapping(x.to_be()));
  assert_eq!(sx.to_be(), Saturating(x.to_be()));
  assert_eq!(wx.to_le(), Wrapping(x.to_le()));
  assert_eq!(sx.to_le(), Saturating(x.to_le()));
  assert_eq!(
    Wrapping::from_be(wx.clone()),
    Wrapping(T::from_be(x.clone()))
  );
  assert_eq!(
    Saturating::from_be(sx.clone()),
    Saturating(T::from_be(x.clone()))
  );
  assert_eq!(
    Wrapping::from_le(wx.clone()),
    Wrapping(T::from_le(x.clone()))
  );
  assert_eq!(
    Saturating::from_le(sx.clone()),
    Saturating(T::from_le(x.clone()))
  );
  assert_eq!(Wrapping::from_be(wx.to_be()), wx);
  assert_eq!(Saturating::from_le(sx.to_le()), sx);
}

/// Zero-bit (`U0`), one-bit (`U1`) and two-bit (`U2`) exhaustive edge checks in native and array
/// storages, including `MIN * -1`, `MIN / -1`, `MIN % -1`, `-Wrapping(MIN)`, `-Saturating(MIN)`,
/// `-Wrapping(0u0)`, `Sum`, `Product`, and inherent items.
#[test]
fn zero_one_and_two_bit_edges() {
  let shifts0 = [0u32, 1, 64, u32::MAX];
  type U0Native = Uint<U0, u8>;
  type I0Native = Int<U0, i8>;
  for (uz, iz) in [(u0::ZERO, i0::ZERO)] {
    check_unsigned_pair(&uz, &uz, &shifts0);
    check_signed_pair(&iz, &iz, &shifts0);
    check_unsigned_inherents(&uz, &shifts0);
    check_signed_inherents(&iz, &shifts0);
    check_byte_order_inherents(&uz);
    check_byte_order_inherents(&iz);
  }
  check_unsigned_pair(&U0Native::ZERO, &U0Native::ZERO, &shifts0);
  check_signed_pair(&I0Native::ZERO, &I0Native::ZERO, &shifts0);
  check_unsigned_inherents(&U0Native::ZERO, &shifts0);
  check_signed_inherents(&I0Native::ZERO, &shifts0);
  check_byte_order_inherents(&U0Native::ZERO);
  check_byte_order_inherents(&I0Native::ZERO);

  assert_eq!(Wrapping::<u0>::MIN, Wrapping(u0::ZERO));
  assert_eq!(Wrapping::<u0>::MAX, Wrapping(u0::ZERO));
  assert_eq!(Saturating::<i0>::MIN, Saturating(i0::ZERO));
  assert_eq!(Saturating::<i0>::MAX, Saturating(i0::ZERO));
  assert_eq!(
    core::iter::empty::<Wrapping<u0>>().sum::<Wrapping<u0>>(),
    Wrapping(u0::ZERO)
  );
  assert_eq!(
    core::iter::empty::<&Saturating<i0>>().sum::<Saturating<i0>>(),
    Saturating(i0::ZERO)
  );

  // Exhaustive 1-bit unsigned (`0`, `1`) and signed (`-1`, `0`) in native and limb-array storages.
  let shifts1 = [0u32, 1, 2, 63, 64, u32::MAX];
  let u1_vals = [u1::ZERO, u1::ONE];
  for x in &u1_vals {
    check_unsigned_inherents(x, &shifts1);
    for y in &u1_vals {
      check_unsigned_pair(x, y, &shifts1);
    }
  }
  check_unsigned_products(&u1_vals);

  type U1Array = Uint<U1, [u8; 1]>;
  let u1_arr = [U1Array::ZERO, U1Array::ONE];
  for x in &u1_arr {
    check_unsigned_inherents(x, &shifts1);
    for y in &u1_arr {
      check_unsigned_pair(x, y, &shifts1);
    }
  }
  check_unsigned_products(&u1_arr);

  let i1_vals = [i1::MIN, i1::ZERO];
  for x in &i1_vals {
    check_signed_inherents(x, &shifts1);
    for y in &i1_vals {
      check_signed_pair(x, y, &shifts1);
    }
  }

  type I1Array = Int<U1, [u8; 1]>;
  let i1_arr = [I1Array::MIN, I1Array::ZERO];
  for x in &i1_arr {
    check_signed_inherents(x, &shifts1);
    for y in &i1_arr {
      check_signed_pair(x, y, &shifts1);
    }
  }

  // Pin every 1-bit signed arithmetic corner explicitly.
  let m1 = i1::MIN;
  let z1 = i1::ZERO;
  assert_eq!(Wrapping(m1) * Wrapping(m1), Wrapping(m1));
  assert_eq!(Saturating(m1) * Saturating(m1), Saturating(z1));
  assert_eq!(Wrapping(m1) / Wrapping(m1), Wrapping(m1));
  assert_eq!(Saturating(m1) / Saturating(m1), Saturating(z1));
  assert_eq!(Wrapping(m1) % Wrapping(m1), Wrapping(z1));
  assert_eq!(-Wrapping(m1), Wrapping(m1));
  assert_eq!(-Saturating(m1), Saturating(z1));
  assert_eq!(Wrapping(m1).abs(), Wrapping(m1));
  assert_eq!(Saturating(m1).abs(), Saturating(z1));
  assert_eq!(Wrapping(m1).pow(0), Wrapping(m1));
  assert_eq!(Saturating(m1).pow(0), Saturating(z1));
  assert_eq!(-Wrapping(u1::ONE), Wrapping(u1::ONE));
  assert_eq!(-Wrapping(u1::ZERO), Wrapping(u1::ZERO));

  // Exhaustive 2-bit signed (`-2..=1`), where signed `Product` first exists.
  let shifts2 = [0u32, 1, 2, 3, 64, u32::MAX];
  let i2_vals = [i2::new(-2), i2::new(-1), i2::ZERO, i2::ONE];
  for x in &i2_vals {
    check_signed_inherents(x, &shifts2);
    for y in &i2_vals {
      check_signed_pair(x, y, &shifts2);
    }
  }
  check_signed_products(&i2_vals);
}

/// Partial-width sweeps (`u7`/`i7`, `U9`, `U24`, `U65`) across native and limb-array storages,
/// plus step-by-step saturating `Sum` and `Product` cases where intermediate clamping differs from
/// clamping the exact total at the end.
#[test]
fn partial_widths_and_stepwise_folds() {
  let step7 = match tier() {
    Tier::Full => 3,
    Tier::Debug => 11,
    Tier::Miri => 37,
  };
  let shifts7 = [0u32, 1, 6, 7, 8, 70, u32::MAX];
  let u7_vals: Vec<u7> = every_value(7, false, step7)
    .into_iter()
    .map(|v| u7::new(v as u8))
    .collect();
  for x in &u7_vals {
    check_unsigned_inherents(x, &shifts7);
    for y in &u7_vals {
      check_unsigned_pair(x, y, &shifts7);
    }
  }
  check_unsigned_products(&[u7::ZERO, u7::ONE, u7::new(3), u7::new(64), u7::MAX]);
  assert_eq!(-Wrapping(u7::ZERO), Wrapping(u7::ZERO));
  assert_eq!(-Wrapping(u7::ONE), Wrapping(u7::MAX));

  let i7_vals: Vec<i7> = every_value(7, true, step7)
    .into_iter()
    .map(|v| i7::new(v as i8))
    .collect();
  for x in &i7_vals {
    check_signed_inherents(x, &shifts7);
    for y in &i7_vals {
      check_signed_pair(x, y, &shifts7);
    }
  }
  check_signed_products(&[
    i7::MIN,
    i7::new(-2),
    i7::new(-1),
    i7::ZERO,
    i7::ONE,
    i7::MAX,
  ]);

  // Limb-array storages at partial widths (`U7`, `U9`, `U24`, `U65`).
  type U7Arr = Uint<U7, [u8; 1]>;
  type I7Arr = Int<U7, [u8; 1]>;
  let u7a = [
    U7Arr::ZERO,
    U7Arr::ONE,
    U7Arr::checked_from_limbs([45]).expect("in range"),
    U7Arr::MAX,
  ];
  let i7a = [
    I7Arr::MIN,
    I7Arr::checked_from_limbs(limbs_of(-1)).expect("in range"),
    I7Arr::ZERO,
    I7Arr::ONE,
    I7Arr::MAX,
  ];
  for x in &u7a {
    for y in &u7a {
      check_unsigned_pair(x, y, &shifts7);
    }
  }
  for x in &i7a {
    for y in &i7a {
      check_signed_pair(x, y, &shifts7);
    }
  }

  let shifts24 = [0u32, 1, 23, 24, 25, u32::MAX];
  let u24_vals = [u24::ZERO, u24::ONE, u24::new(0x12_3456), u24::MAX];
  let i24_vals = [
    i24::MIN,
    i24::new(-1),
    i24::ZERO,
    i24::new(0x12_3456),
    i24::MAX,
  ];
  for x in &u24_vals {
    check_byte_order_inherents(x);
    for y in &u24_vals {
      check_unsigned_pair(x, y, &shifts24);
    }
  }
  for x in &i24_vals {
    check_byte_order_inherents(x);
    for y in &i24_vals {
      check_signed_pair(x, y, &shifts24);
    }
  }

  let shifts65 = [0u32, 1, 64, 65, 66, 130, u32::MAX];
  let u65_vals = [u65::ZERO, u65::ONE, u65::new(1u128 << 64), u65::MAX];
  let i65_vals = [i65::MIN, i65::new(-1), i65::ZERO, i65::ONE, i65::MAX];
  for x in &u65_vals {
    for y in &u65_vals {
      check_unsigned_pair(x, y, &shifts65);
    }
  }
  for x in &i65_vals {
    for y in &i65_vals {
      check_signed_pair(x, y, &shifts65);
    }
  }

  // Step-by-step saturating `Sum`: `50 + 30` clamps to `63` (`i7::MAX`), then `63 + (-20) == 43`
  // (whereas clamping `50 + 30 - 20 == 60` at the end would yield `60`).
  let sum_steps = [
    Saturating(i7::new(50)),
    Saturating(i7::new(30)),
    Saturating(i7::new(-20)),
  ];
  assert_eq!(
    sum_steps.iter().sum::<Saturating<i7>>(),
    Saturating(i7::new(43))
  );
  assert_eq!(
    sum_steps.into_iter().sum::<Saturating<i7>>(),
    Saturating(i7::new(43))
  );

  // Step-by-step saturating `Product`: `(-16) * (-8) == 128` clamps to `63` (`i7::MAX`), then
  // `63 * (-1) == -63` (whereas clamping `-128` at the end would yield `i7::MIN == -64`).
  let prod_steps = [
    Saturating(i7::new(-16)),
    Saturating(i7::new(-8)),
    Saturating(i7::new(-1)),
  ];
  assert_eq!(
    prod_steps.iter().product::<Saturating<i7>>(),
    Saturating(i7::new(-63))
  );
  assert_eq!(
    prod_steps.into_iter().product::<Saturating<i7>>(),
    Saturating(i7::new(-63))
  );

  // Wrapping 3-element `Sum` and `Product` wrap modulo `2^7`.
  let w_sum = [
    Wrapping(i7::new(50)),
    Wrapping(i7::new(30)),
    Wrapping(i7::new(-20)),
  ];
  assert_eq!(w_sum.iter().sum::<Wrapping<i7>>(), Wrapping(i7::new(60)));
  assert_eq!(
    w_sum.into_iter().sum::<Wrapping<i7>>(),
    Wrapping(i7::new(60))
  );

  let w_prod = [
    Wrapping(i7::new(-16)),
    Wrapping(i7::new(-8)),
    Wrapping(i7::new(-1)),
  ];
  assert_eq!(w_prod.iter().product::<Wrapping<i7>>(), Wrapping(i7::ZERO));
  assert_eq!(
    w_prod.into_iter().product::<Wrapping<i7>>(),
    Wrapping(i7::ZERO)
  );
}

/// Compares `numo::Wrapping` and `numo::Saturating` at the five full native widths (`U8`, `U16`,
/// `U32`, `U64`, `U128`), unsigned and signed, directly against `core::num::Wrapping` and
/// `core::num::Saturating`.
#[test]
fn full_native_widths_match_core_num() {
  macro_rules! check_unsigned_vs_core {
    ($width:ty, $prim:ident, $arr:ty, [$($sample:expr),+ $(,)?]) => {{
      let samples: &[$prim] = &[$($sample),+];
      let shifts = [0u32, 1, $prim::BITS - 1, $prim::BITS, $prim::BITS + 5, u32::MAX];
      assert_eq!(Wrapping::<Uint<$width, $prim>>::MIN.0.value(), CoreWrapping($prim::MIN).0);
      assert_eq!(Wrapping::<Uint<$width, $prim>>::MAX.0.value(), CoreWrapping($prim::MAX).0);
      assert_eq!(Saturating::<Uint<$width, $prim>>::MIN.0.value(), CoreSaturating($prim::MIN).0);
      assert_eq!(Saturating::<Uint<$width, $prim>>::MAX.0.value(), CoreSaturating($prim::MAX).0);
      assert_eq!(Wrapping::<Uint<$width, $prim>>::BITS, $prim::BITS);
      assert_eq!(Saturating::<Uint<$width, $prim>>::BITS, CoreSaturating::<$prim>::BITS);

      for &a in samples {
        let ua = Uint::<$width, $prim>::new(a);
        let aa = <Uint<$width, $arr>>::checked_from_limbs(limbs_of(a as i128)).expect("fits");
        let (cw_a, cs_a) = (CoreWrapping(a), CoreSaturating(a));

        assert_eq!((-Wrapping(ua)).0.value(), (-cw_a).0);
        assert_eq!((-Wrapping(aa)).0, <Uint<$width, $arr>>::from((-cw_a).0));
        assert_eq!((!Wrapping(ua)).0.value(), (!cw_a).0);
        assert_eq!((!Saturating(ua)).0.value(), (!cs_a).0);
        assert_eq!(Wrapping(ua).count_ones(), a.count_ones());
        assert_eq!(Saturating(ua).count_zeros(), cs_a.count_zeros());
        assert_eq!(Wrapping(ua).leading_zeros(), a.leading_zeros());
        assert_eq!(Saturating(ua).trailing_zeros(), cs_a.trailing_zeros());
        assert_eq!(Wrapping(ua).reverse_bits().0.value(), cw_a.reverse_bits().0);
        assert_eq!(Saturating(ua).swap_bytes().0.value(), cs_a.swap_bytes().0);
        assert_eq!(Wrapping(ua).to_be().0.value(), a.to_be());
        assert_eq!(Saturating(ua).to_le().0.value(), cs_a.to_le().0);
        assert_eq!(Wrapping::from_be(Wrapping(ua)).0.value(), $prim::from_be(a));
        assert_eq!(
          Saturating::from_le(Saturating(ua)).0.value(),
          CoreSaturating::<$prim>::from_le(cs_a).0
        );
        assert_eq!(Wrapping(ua).is_power_of_two(), a.is_power_of_two());
        assert_eq!(Saturating(ua).is_power_of_two(), cs_a.is_power_of_two());
        assert_eq!(
          Wrapping(ua).next_power_of_two().0.value(),
          a.checked_next_power_of_two().unwrap_or(0)
        );
        assert_eq!(Wrapping(ua).pow(3).0.value(), a.wrapping_pow(3));
        assert_eq!(Saturating(ua).pow(3).0.value(), cs_a.pow(3).0);
        assert_eq!(format!("{:?}", Wrapping(ua)), format!("{cw_a:?}"));
        assert_eq!(format!("{:?}", Saturating(ua)), format!("{cs_a:?}"));

        for &k in &shifts {
          assert_eq!((Wrapping(ua) << k).0.value(), (cw_a << (k as usize)).0);
          assert_eq!((Wrapping(ua) >> k).0.value(), (cw_a >> (k as usize)).0);
          assert_eq!(Wrapping(ua).rotate_left(k).0.value(), a.rotate_left(k));
          assert_eq!(Saturating(ua).rotate_right(k).0.value(), cs_a.rotate_right(k).0);
        }

        for &b in samples {
          let ub = Uint::<$width, $prim>::new(b);
          let ab = <Uint<$width, $arr>>::checked_from_limbs(limbs_of(b as i128)).expect("fits");
          let (cw_b, cs_b) = (CoreWrapping(b), CoreSaturating(b));

          assert_eq!((Wrapping(ua) + Wrapping(ub)).0.value(), (cw_a + cw_b).0);
          assert_eq!((Wrapping(aa) + Wrapping(ab)).0, <Uint<$width, $arr>>::from((cw_a + cw_b).0));
          assert_eq!((Wrapping(ua) - Wrapping(ub)).0.value(), (cw_a - cw_b).0);
          assert_eq!((Wrapping(ua) * Wrapping(ub)).0.value(), (cw_a * cw_b).0);
          assert_eq!((Wrapping(aa) * Wrapping(ab)).0, <Uint<$width, $arr>>::from((cw_a * cw_b).0));
          assert_eq!((Wrapping(ua) & Wrapping(ub)).0.value(), (cw_a & cw_b).0);
          assert_eq!((Wrapping(ua) | Wrapping(ub)).0.value(), (cw_a | cw_b).0);
          assert_eq!((Wrapping(ua) ^ Wrapping(ub)).0.value(), (cw_a ^ cw_b).0);

          assert_eq!((Saturating(ua) + Saturating(ub)).0.value(), (cs_a + cs_b).0);
          assert_eq!(
            (Saturating(aa) + Saturating(ab)).0,
            <Uint<$width, $arr>>::from((cs_a + cs_b).0)
          );
          assert_eq!((Saturating(ua) - Saturating(ub)).0.value(), (cs_a - cs_b).0);
          assert_eq!((Saturating(ua) * Saturating(ub)).0.value(), (cs_a * cs_b).0);
          assert_eq!(
            (Saturating(aa) * Saturating(ab)).0,
            <Uint<$width, $arr>>::from((cs_a * cs_b).0)
          );
          assert_eq!((Saturating(ua) & Saturating(ub)).0.value(), (cs_a & cs_b).0);
          assert_eq!((Saturating(ua) | Saturating(ub)).0.value(), (cs_a | cs_b).0);
          assert_eq!((Saturating(ua) ^ Saturating(ub)).0.value(), (cs_a ^ cs_b).0);

          if b != 0 {
            assert_eq!((Wrapping(ua) / Wrapping(ub)).0.value(), (cw_a / cw_b).0);
            assert_eq!((Wrapping(ua) % Wrapping(ub)).0.value(), (cw_a % cw_b).0);
            assert_eq!((Saturating(ua) / Saturating(ub)).0.value(), (cs_a / cs_b).0);
            assert_eq!((Saturating(ua) % Saturating(ub)).0.value(), (cs_a % cs_b).0);
          }
        }
      }

      let w_vec: Vec<Wrapping<Uint<$width, $prim>>> =
        samples.iter().map(|&v| Wrapping(Uint::<$width, $prim>::new(v))).collect();
      let cw_vec: Vec<CoreWrapping<$prim>> = samples.iter().copied().map(CoreWrapping).collect();
      assert_eq!(
        w_vec.iter().sum::<Wrapping<Uint<$width, $prim>>>().0.value(),
        cw_vec.iter().sum::<CoreWrapping<$prim>>().0
      );
      assert_eq!(
        w_vec.iter().product::<Wrapping<Uint<$width, $prim>>>().0.value(),
        cw_vec.iter().product::<CoreWrapping<$prim>>().0
      );
    }};
  }

  macro_rules! check_signed_vs_core {
    ($width:ty, $prim:ident, $arr:ty, [$($sample:expr),+ $(,)?]) => {{
      let samples: &[$prim] = &[$($sample),+];
      let shifts = [0u32, 1, $prim::BITS - 1, $prim::BITS, $prim::BITS + 5, u32::MAX];
      assert_eq!(Wrapping::<Int<$width, $prim>>::MIN.0.value(), CoreWrapping($prim::MIN).0);
      assert_eq!(Wrapping::<Int<$width, $prim>>::MAX.0.value(), CoreWrapping($prim::MAX).0);
      assert_eq!(Saturating::<Int<$width, $prim>>::MIN.0.value(), CoreSaturating($prim::MIN).0);
      assert_eq!(Saturating::<Int<$width, $prim>>::MAX.0.value(), CoreSaturating($prim::MAX).0);

      for &a in samples {
        let ia = Int::<$width, $prim>::new(a);
        let aa = <Int<$width, $arr>>::checked_from_limbs(limbs_of(a as i128)).expect("fits");
        let (cw_a, cs_a) = (CoreWrapping(a), CoreSaturating(a));

        assert_eq!((-Wrapping(ia)).0.value(), (-cw_a).0);
        assert_eq!((-Saturating(ia)).0.value(), (-cs_a).0);
        assert_eq!((-Saturating(aa)).0, <Int<$width, $arr>>::from((-cs_a).0));
        assert_eq!((!Wrapping(ia)).0.value(), (!cw_a).0);
        assert_eq!((!Saturating(ia)).0.value(), (!cs_a).0);
        assert_eq!(Wrapping(ia).abs().0.value(), a.wrapping_abs());
        assert_eq!(Saturating(ia).abs().0.value(), cs_a.abs().0);
        assert_eq!(Wrapping(ia).signum().0.value(), a.signum());
        assert_eq!(Saturating(ia).signum().0.value(), cs_a.signum().0);
        assert_eq!(Wrapping(ia).is_positive(), a.is_positive());
        assert_eq!(Saturating(ia).is_positive(), cs_a.is_positive());
        assert_eq!(Wrapping(ia).is_negative(), a.is_negative());
        assert_eq!(Saturating(ia).is_negative(), cs_a.is_negative());
        assert_eq!(Wrapping(ia).pow(3).0.value(), a.wrapping_pow(3));
        assert_eq!(Saturating(ia).pow(3).0.value(), cs_a.pow(3).0);
        assert_eq!(format!("{:?}", Wrapping(ia)), format!("{cw_a:?}"));
        assert_eq!(format!("{:?}", Saturating(ia)), format!("{cs_a:?}"));

        for &k in &shifts {
          assert_eq!((Wrapping(ia) << k).0.value(), (cw_a << (k as usize)).0);
          assert_eq!((Wrapping(ia) >> k).0.value(), (cw_a >> (k as usize)).0);
        }

        for &b in samples {
          let ib = Int::<$width, $prim>::new(b);
          let ab = <Int<$width, $arr>>::checked_from_limbs(limbs_of(b as i128)).expect("fits");
          let (cw_b, cs_b) = (CoreWrapping(b), CoreSaturating(b));

          assert_eq!((Wrapping(ia) + Wrapping(ib)).0.value(), (cw_a + cw_b).0);
          assert_eq!((Wrapping(ia) - Wrapping(ib)).0.value(), (cw_a - cw_b).0);
          assert_eq!((Wrapping(ia) * Wrapping(ib)).0.value(), (cw_a * cw_b).0);
          assert_eq!((Wrapping(aa) * Wrapping(ab)).0, <Int<$width, $arr>>::from((cw_a * cw_b).0));

          assert_eq!((Saturating(ia) + Saturating(ib)).0.value(), (cs_a + cs_b).0);
          assert_eq!((Saturating(ia) - Saturating(ib)).0.value(), (cs_a - cs_b).0);
          assert_eq!((Saturating(ia) * Saturating(ib)).0.value(), (cs_a * cs_b).0);
          assert_eq!(
            (Saturating(aa) * Saturating(ab)).0,
            <Int<$width, $arr>>::from((cs_a * cs_b).0)
          );

          if b != 0 {
            assert_eq!((Wrapping(ia) / Wrapping(ib)).0.value(), (cw_a / cw_b).0);
            assert_eq!((Wrapping(ia) % Wrapping(ib)).0.value(), (cw_a % cw_b).0);
            assert_eq!((Saturating(ia) / Saturating(ib)).0.value(), (cs_a / cs_b).0);
            if !(a == $prim::MIN && b == -1) {
              assert_eq!((Saturating(ia) % Saturating(ib)).0.value(), (cs_a % cs_b).0);
            }
          }
        }
      }
    }};
  }

  check_unsigned_vs_core!(
    U8,
    u8,
    [u8; 1],
    [0, 1, 2, 7, 63, 64, 127, 128, 254, u8::MAX]
  );
  check_unsigned_vs_core!(
    U16,
    u16,
    [u8; 2],
    [0, 1, 2, 255, 256, 0x7fff, 0x8000, u16::MAX - 1, u16::MAX]
  );
  check_unsigned_vs_core!(
    U32,
    u32,
    [u16; 2],
    [
      0,
      1,
      3,
      0xffff,
      0x1_0000,
      0x8000_0000,
      u32::MAX - 1,
      u32::MAX
    ]
  );
  check_unsigned_vs_core!(
    U64,
    u64,
    [u32; 2],
    [0, 1, 5, 0xffff_ffff, 1 << 63, u64::MAX - 1, u64::MAX]
  );
  check_unsigned_vs_core!(
    U128,
    u128,
    [u64; 2],
    [
      0,
      1,
      9,
      u64::MAX as u128,
      1 << 64,
      1 << 127,
      u128::MAX - 1,
      u128::MAX
    ]
  );

  check_signed_vs_core!(
    U8,
    i8,
    [u8; 1],
    [
      i8::MIN,
      i8::MIN + 1,
      -64,
      -2,
      -1,
      0,
      1,
      2,
      63,
      i8::MAX - 1,
      i8::MAX
    ]
  );
  check_signed_vs_core!(
    U16,
    i16,
    [u8; 2],
    [
      i16::MIN,
      i16::MIN + 1,
      -256,
      -1,
      0,
      1,
      255,
      i16::MAX - 1,
      i16::MAX
    ]
  );
  check_signed_vs_core!(
    U32,
    i32,
    [u16; 2],
    [
      i32::MIN,
      i32::MIN + 1,
      -65536,
      -1,
      0,
      1,
      65535,
      i32::MAX - 1,
      i32::MAX
    ]
  );
  check_signed_vs_core!(
    U64,
    i64,
    [u32; 2],
    [
      i64::MIN,
      i64::MIN + 1,
      -1,
      0,
      1,
      i32::MAX as i64 + 1,
      i64::MAX - 1,
      i64::MAX
    ]
  );
  check_signed_vs_core!(
    U128,
    i128,
    [u64; 2],
    [
      i128::MIN,
      i128::MIN + 1,
      -(1 << 64),
      -1,
      0,
      1,
      1 << 64,
      i128::MAX - 1,
      i128::MAX
    ]
  );
}

#[inline(never)]
fn check_wide_u129() {
  let shifts = [0u32, 1, 64, 128, 129, 130, u32::MAX];
  let vals = [
    u129::ZERO,
    u129::ONE,
    u129::checked_from_limbs([3, 1, 0]).expect("in range"),
    u129::checked_from_limbs([u64::MAX, u64::MAX, 0]).expect("in range"),
    u129::MAX,
  ];
  for x in &vals {
    check_unsigned_inherents(x, &shifts);
    for y in &vals {
      check_unsigned_pair(x, y, &shifts);
    }
  }
  check_unsigned_products(&vals);

  let svals = [i129::MIN, -i129::ONE, i129::ZERO, i129::ONE, i129::MAX];
  for x in &svals {
    check_signed_inherents(x, &shifts);
    for y in &svals {
      check_signed_pair(x, y, &shifts);
    }
  }
  check_signed_products(&svals);
}

#[inline(never)]
fn check_wide_u200() {
  let shifts = [0u32, 1, 64, 199, 200, 201, u32::MAX];
  let vals = [
    u200::ZERO,
    u200::ONE,
    u200::checked_from_limbs([7, 3, 0, 0]).expect("in range"),
    u200::MAX,
  ];
  for x in &vals {
    check_unsigned_inherents(x, &shifts);
    check_byte_order_inherents(x);
    for y in &vals {
      check_unsigned_pair(x, y, &shifts);
    }
  }
  let svals = [i200::MIN, -i200::ONE, i200::ZERO, i200::ONE, i200::MAX];
  for x in &svals {
    check_signed_inherents(x, &shifts);
    check_byte_order_inherents(x);
    for y in &svals {
      check_signed_pair(x, y, &shifts);
    }
  }
}

#[inline(never)]
fn check_wide_u256() {
  let shifts = [0u32, 1, 64, 128, 255, 256, 257, u32::MAX];
  let vals = [
    u256::ZERO,
    u256::ONE,
    u256::from_limbs([3, 1, 0, 0]),
    u256::from_limbs([5, 0, 0, 1]),
    u256::MAX,
  ];
  for x in &vals {
    check_unsigned_inherents(x, &shifts);
    check_byte_order_inherents(x);
    for y in &vals {
      check_unsigned_pair(x, y, &shifts);
    }
  }
  check_unsigned_products(&vals);

  let svals = [
    i256::MIN,
    -i256::from_limbs([5, 0, 0, 1]),
    -i256::from_limbs([3, 1, 0, 0]),
    -i256::ONE,
    i256::ZERO,
    i256::ONE,
    i256::MAX,
  ];
  for x in &svals {
    check_signed_inherents(x, &shifts);
    check_byte_order_inherents(x);
    for y in &svals {
      check_signed_pair(x, y, &shifts);
    }
  }
  check_signed_products(&svals);
}

#[inline(never)]
fn check_wide_u4096() {
  let mut limbs_a = [0u64; 64];
  limbs_a[0] = 3;
  limbs_a[31] = 1;
  let mut limbs_b = [0u64; 64];
  limbs_b[0] = 5;
  limbs_b[31] = 1;
  let a = u4096::from_limbs(limbs_a);
  let b = u4096::from_limbs(limbs_b);
  let shifts = [0u32, 64, 4095, 4096, 4097, u32::MAX];
  check_unsigned_pair(&a, &b, &shifts);
  check_unsigned_pair(&u4096::MAX, &a, &shifts);
  check_unsigned_products(&[a, b, u4096::MAX]);
}

/// Wide multi-limb widths (`U129`, `U200`, `U256`, and `U4096` outside Miri), each isolated in its
/// own `#[inline(never)]` frame.
#[test]
fn wide_multi_limb_widths() {
  check_wide_u129();
  check_wide_u200();
  check_wide_u256();
  if !cfg!(miri) {
    check_wide_u4096();
  }
}

#[cfg(any(feature = "std", feature = "alloc"))]
#[inline(never)]
fn check_boxed_u256() {
  use crate::FromLimbs;

  type BoxU256 = Uint<U256, Box<[u64; 4]>>;
  type BoxI256 = Int<U256, Box<[u64; 4]>>;
  let shifts = [0u32, 1, 64, 255, 256, 257, u32::MAX];

  assert_eq!(Wrapping::<BoxU256>::BITS, 256);
  assert_eq!(Saturating::<BoxI256>::BITS, 256);

  let uvals = [
    BoxU256::zero(),
    BoxU256::one(),
    BoxU256::from_limbs([3, 1, 0, 0]),
    BoxU256::from_limbs([5, 0, 0, 1]),
    BoxU256::max_value(),
  ];
  for x in &uvals {
    check_unsigned_inherents(x, &shifts);
    check_byte_order_inherents(x);
    for y in &uvals {
      check_unsigned_pair(x, y, &shifts);
    }
  }
  check_unsigned_products(&uvals);

  let ivals = [
    BoxI256::min_value(),
    -BoxI256::from_limbs([3, 1, 0, 0]),
    -BoxI256::one(),
    BoxI256::zero(),
    BoxI256::one(),
    BoxI256::max_value(),
  ];
  for x in &ivals {
    check_signed_inherents(x, &shifts);
    check_byte_order_inherents(x);
    for y in &ivals {
      check_signed_pair(x, y, &shifts);
    }
  }
  check_signed_products(&ivals);

  // `From` both ways over `Box`.
  let raw = BoxU256::from_limbs([9, 8, 7, 6]);
  let wrapped = Wrapping::from(raw.clone());
  let unwrapped: BoxU256 = wrapped.into();
  assert_eq!(unwrapped, raw);
  let sat = Saturating::from(BoxI256::min_value());
  let unsat: BoxI256 = sat.into();
  assert_eq!(unsat, BoxI256::min_value());
}

#[cfg(any(
  feature = "std",
  feature = "alloc",
  all(feature = "triomphe", target_has_atomic = "ptr")
))]
macro_rules! check_shared_pointer {
  ($fn_name:ident, $ptr:ident) => {
    #[inline(never)]
    fn $fn_name() {
      use crate::FromLimbs;

      type SharedU = Uint<U256, $ptr<[u64; 4]>>;
      type SharedI = Int<U256, $ptr<[u64; 4]>>;

      assert_eq!(Wrapping::<SharedU>::BITS, 256);
      assert_eq!(Saturating::<SharedI>::BITS, 256);

      let a = SharedU::from_limbs([5, 0, 0, 1]);
      let b = SharedU::from_limbs([3, 1, 0, 0]);
      let most = SharedU::max_value();
      let shifts = [0u32, 7, 256, 260, u32::MAX];

      for (x, y) in [(&a, &b), (&most, &b), (&b, &most)] {
        assert_shared_binop!(Wrapping, x, y, +, x.wrapping_add(y));
        assert_shared_binop!(Wrapping, x, y, -, x.wrapping_sub(y));
        assert_shared_binop!(Wrapping, x, y, *, x.wrapping_mul(y));
        assert_shared_binop!(Wrapping, x, y, /, x.wrapping_div(y));
        assert_shared_binop!(Wrapping, x, y, %, x.wrapping_rem(y));
        assert_shared_binop!(Wrapping, x, y, &, x & y);
        assert_shared_binop!(Wrapping, x, y, |, x | y);
        assert_shared_binop!(Wrapping, x, y, ^, x ^ y);

        assert_shared_binop!(Saturating, x, y, +, x.saturating_add(y));
        assert_shared_binop!(Saturating, x, y, -, x.saturating_sub(y));
        assert_shared_binop!(Saturating, x, y, *, x.saturating_mul(y));
        assert_shared_binop!(Saturating, x, y, /, x.saturating_div(y));
        assert_shared_binop!(Saturating, x, y, %, x % y);
        assert_shared_binop!(Saturating, x, y, &, x & y);
        assert_shared_binop!(Saturating, x, y, |, x | y);
        assert_shared_binop!(Saturating, x, y, ^, x ^ y);
      }

      for &k in &shifts {
        let kr = &k;
        let wa = Wrapping(a.clone());
        let war = &wa;
        assert_eq!(Wrapping(a.clone()) << k, Wrapping(a.wrapping_shl(k)));
        assert_eq!(Wrapping(a.clone()) << kr, Wrapping(a.wrapping_shl(k)));
        assert_eq!(war << k, Wrapping(a.wrapping_shl(k)));
        assert_eq!(war << kr, Wrapping(a.wrapping_shl(k)));
        assert_eq!(Wrapping(a.clone()) >> k, Wrapping(a.wrapping_shr(k)));
        assert_eq!(Wrapping(a.clone()) >> kr, Wrapping(a.wrapping_shr(k)));
        assert_eq!(war >> k, Wrapping(a.wrapping_shr(k)));
        assert_eq!(war >> kr, Wrapping(a.wrapping_shr(k)));
      }

      assert_eq!(-Wrapping(a.clone()), Wrapping(a.wrapping_neg()));
      assert_eq!(-&Wrapping(a.clone()), Wrapping(a.wrapping_neg()));
      assert_eq!(!Wrapping(a.clone()), Wrapping(!&a));
      assert_eq!(!Saturating(a.clone()), Saturating(!&a));
      check_unsigned_inherents(&a, &shifts);
      check_byte_order_inherents(&a);
      check_unsigned_products(&[a, b, most]);

      let least = SharedI::min_value();
      let m1 = -SharedI::one();
      let sdiv = -SharedI::from_limbs([3, 1, 0, 0]);
      assert_shared_binop!(Wrapping, &least, &m1, *, least.wrapping_mul(&m1));
      assert_shared_binop!(Wrapping, &least, &m1, /, least.clone());
      assert_shared_binop!(Wrapping, &least, &m1, %, SharedI::zero());
      assert_shared_binop!(Saturating, &least, &m1, *, SharedI::max_value());
      assert_shared_binop!(Saturating, &least, &m1, /, SharedI::max_value());
      assert_shared_binop!(Saturating, &least, &sdiv, %, &least % &sdiv);
      assert_eq!(-Wrapping(least.clone()), Wrapping(least.clone()));
      assert_eq!(-Saturating(least.clone()), Saturating(SharedI::max_value()));
      assert_eq!(-&Saturating(least.clone()), Saturating(SharedI::max_value()));
      check_signed_inherents(&least, &shifts);
      check_byte_order_inherents(&least);
      check_signed_products(&[least, m1, sdiv]);
    }
  };
}

#[cfg(any(feature = "std", feature = "alloc"))]
use std::rc::Rc;
#[cfg(any(feature = "std", feature = "alloc"))]
check_shared_pointer!(check_rc_u256, Rc);

#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
use std::sync::Arc;
#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
check_shared_pointer!(check_arc_u256, Arc);

#[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
use triomphe::Arc as TriompheArc;
#[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
check_shared_pointer!(check_triomphe_u256, TriompheArc);

/// Heap storages (`Box`, `Rc`, `Arc`, `TriompheArc`) under every enabled feature tier.
#[test]
#[cfg(any(
  feature = "std",
  feature = "alloc",
  all(feature = "triomphe", target_has_atomic = "ptr")
))]
fn heap_storages() {
  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    check_boxed_u256();
    check_rc_u256();
  }
  #[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
  check_arc_u256();
  #[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
  check_triomphe_u256();
}

/// Transparent layout, derives, `From`, `Borrow`/`BorrowMut`/`AsRef`/`AsMut` (including `BTreeMap`
/// lookup by `&T`), every formatting trait (`Debug` without `Wrapping(..)`/`Saturating(..)`,
/// `Display`, `Binary`, `Octal`, `LowerHex`, `UpperHex`, `LowerExp`, `UpperExp`), `FromStr`, and
/// `n!` compile-time literals.
#[test]
fn layout_conversions_borrows_formats_and_literals() {
  // Struct definitions carry no bounds on `T` and are `#[repr(transparent)]`.
  assert_eq!(size_of::<Wrapping<u0>>(), size_of::<u0>());
  assert_eq!(align_of::<Wrapping<u0>>(), align_of::<u0>());
  assert_eq!(size_of::<Wrapping<u7>>(), size_of::<u7>());
  assert_eq!(align_of::<Wrapping<u7>>(), align_of::<u7>());
  assert_eq!(size_of::<Saturating<i256>>(), size_of::<i256>());
  assert_eq!(align_of::<Saturating<i256>>(), align_of::<i256>());
  let non_int = Wrapping("plain");
  assert_eq!(non_int.0, "plain");
  let non_int_sat = Saturating(());
  assert_eq!(non_int_sat, Saturating::default());

  // `Default`, `Clone`, `Copy`, `Eq`, `Ord`, `Hash`.
  assert_eq!(Wrapping::<u7>::default(), Wrapping(u7::ZERO));
  assert_eq!(Saturating::<i7>::default(), Saturating(i7::ZERO));
  let a = Wrapping(i7::new(-5));
  let b = a;
  assert_eq!(a.clone(), b);
  assert_eq!(a.cmp(&Wrapping(i7::ONE)), Ordering::Less);
  assert_eq!(
    Saturating(u7::MAX).cmp(&Saturating(u7::ZERO)),
    Ordering::Greater
  );

  let hash_of = |value: Wrapping<u256>| {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
  };
  let sample = u256::from_limbs([0x1234, 0x5678, 0x9abc, 0xdef0]);
  assert_eq!(hash_of(Wrapping(sample)), hash_of(Wrapping(sample)));

  // `From` in both directions.
  let w7 = Wrapping::from(u7::new(99));
  let raw7: u7 = Uint::from(w7);
  assert_eq!(raw7, u7::new(99));
  let wi7: Wrapping<i7> = i7::MIN.into();
  let back_i7: i7 = wi7.into();
  assert_eq!(back_i7, i7::MIN);

  let s256 = Saturating::from(sample);
  let raw256: u256 = Uint::from(s256);
  assert_eq!(raw256, sample);
  let si256: Saturating<i256> = i256::MIN.into();
  let back_i256: i256 = si256.into();
  assert_eq!(back_i256, i256::MIN);

  // `Borrow`, `BorrowMut`, `AsRef`, `AsMut`, and `BTreeMap` lookup by `&T`.
  let mut w_mut = Wrapping(u7::new(10));
  assert_eq!(<Wrapping<u7> as Borrow<u7>>::borrow(&w_mut), &u7::new(10));
  assert_eq!(w_mut.as_ref(), &u7::new(10));
  *<Wrapping<u7> as BorrowMut<u7>>::borrow_mut(&mut w_mut) = u7::new(20);
  assert_eq!(w_mut, Wrapping(u7::new(20)));
  *w_mut.as_mut() = u7::new(30);
  assert_eq!(w_mut, Wrapping(u7::new(30)));

  let mut s_mut = Saturating(i7::new(-10));
  assert_eq!(
    <Saturating<i7> as Borrow<i7>>::borrow(&s_mut),
    &i7::new(-10)
  );
  assert_eq!(s_mut.as_ref(), &i7::new(-10));
  *<Saturating<i7> as BorrowMut<i7>>::borrow_mut(&mut s_mut) = i7::new(-20);
  assert_eq!(s_mut, Saturating(i7::new(-20)));
  *s_mut.as_mut() = i7::new(42);
  assert_eq!(s_mut, Saturating(i7::new(42)));

  let mut w_map = BTreeMap::new();
  w_map.insert(Wrapping(u7::new(42)), "forty-two");
  w_map.insert(Wrapping(u7::MAX), "max");
  assert_eq!(w_map.get(&u7::new(42)), Some(&"forty-two"));
  assert_eq!(w_map.get(&u7::ZERO), None);

  let mut s_map = BTreeMap::new();
  s_map.insert(Saturating(i256::MIN), -1);
  s_map.insert(Saturating(i256::MAX), 1);
  assert_eq!(s_map.get(&i256::MIN), Some(&-1));
  assert_eq!(s_map.get(&i256::ZERO), None);

  // Transparent formats: `Debug` writes `T` directly (never `Wrapping(..)` or `Saturating(..)`),
  // and `Display`, `Binary`, `Octal`, `LowerHex`, `UpperHex`, `LowerExp` and `UpperExp` match `T`.
  let val = u7::new(90);
  let sval = i7::new(-42);
  let wide = u256::from_limbs([0xdead_beef, 0, 0, 1]);
  for (got, want) in [
    (format!("{:?}", Wrapping(val)), format!("{val:?}")),
    (format!("{:#?}", Saturating(sval)), format!("{sval:#?}")),
    (format!("{}", Wrapping(sval)), format!("{sval}")),
    (format!("{:+06}", Saturating(sval)), format!("{sval:+06}")),
    (format!("{:b}", Wrapping(val)), format!("{val:b}")),
    (format!("{:#011b}", Saturating(val)), format!("{val:#011b}")),
    (format!("{:o}", Wrapping(val)), format!("{val:o}")),
    (format!("{:#o}", Saturating(val)), format!("{val:#o}")),
    (format!("{:x}", Wrapping(wide)), format!("{wide:x}")),
    (format!("{:#06x}", Saturating(val)), format!("{val:#06x}")),
    (format!("{:X}", Wrapping(wide)), format!("{wide:X}")),
    (format!("{:#X}", Saturating(val)), format!("{val:#X}")),
    (format!("{:e}", Wrapping(wide)), format!("{wide:e}")),
    (format!("{:+.2e}", Saturating(sval)), format!("{sval:+.2e}")),
    (format!("{:E}", Wrapping(wide)), format!("{wide:E}")),
    (format!("{:.3E}", Saturating(wide)), format!("{wide:.3E}")),
  ] {
    assert_eq!(got, want);
    assert!(!got.contains("Wrapping"));
    assert!(!got.contains("Saturating"));
  }

  // `FromStr` forwards to `T::from_str` with `T::Err`.
  assert_eq!("127".parse::<Wrapping<u7>>(), Ok(Wrapping(u7::MAX)));
  assert_eq!("-64".parse::<Saturating<i7>>(), Ok(Saturating(i7::MIN)));
  assert_eq!(
    Wrapping::<u256>::from_str(&wide.to_string()),
    Ok(Wrapping(wide))
  );
  assert_eq!(
    "128".parse::<Wrapping<u7>>(),
    "128".parse::<u7>().map(Wrapping)
  );
  assert_eq!(
    "-65".parse::<Saturating<i7>>(),
    "-65".parse::<i7>().map(Saturating)
  );
  assert_eq!(
    "bad".parse::<Wrapping<u256>>(),
    "bad".parse::<u256>().map(Wrapping)
  );

  // `n!` compile-time literals: `const`, `let` inference, `as Type` beside operators, `&'static`.
  const W_U7: Wrapping<u7> = n!(0x7f);
  const W_I7: Wrapping<i7> = n!(-64);
  const S_U256: Saturating<u256> = n!(0x1_0000_0000_0000_0000_0000_0000_0000_0005);
  const S_I256: Saturating<i256> = n!(-123_456_789);
  const W_PRIM: Wrapping<u64> = n!(42);
  assert_eq!(W_U7, Wrapping(u7::MAX));
  assert_eq!(W_I7, Wrapping(i7::MIN));
  assert_eq!(S_U256, Saturating(u256::from_limbs([5, 0, 1, 0])));
  assert_eq!(S_I256, Saturating(i256::from(-123_456_789i64)));
  assert_eq!(W_PRIM, Wrapping(42u64));

  let inferred: [Wrapping<u7>; 2] = [n!(100), n!(50)];
  assert_eq!(inferred[0] + inferred[1], n!(22 as Wrapping<u7>));
  assert_eq!(
    S_U256 + n!(10 as Saturating<u256>),
    Saturating(u256::from_limbs([15, 0, 1, 0]))
  );
  let promoted: &'static Wrapping<u256> = &n!(5 as Wrapping<u256>);
  assert_eq!(*promoted, Wrapping(u256::from(5u8)));
}

/// Code generic over `T` (bounding the wrapper's operators) and code generic over `B: BitWidth`
/// (where `B::Unsigned: UintRepr` and `B::Signed: IntRepr` satisfy the operator bounds).
#[test]
fn generic_operator_and_width_bounds() {
  fn ring_mac<T>(acc: Wrapping<T>, a: Wrapping<T>, b: Wrapping<T>) -> Wrapping<T>
  where
    Wrapping<T>: Mul<Output = Wrapping<T>> + Add<Output = Wrapping<T>>,
  {
    acc + a * b
  }

  fn clamp_step<T>(mut acc: Saturating<T>, delta: T) -> Saturating<T>
  where
    Saturating<T>: AddAssign<T> + BitXor<Output = Saturating<T>> + Not<Output = Saturating<T>>,
    T: Clone,
  {
    acc += delta.clone();
    !acc ^ Saturating(delta)
  }

  fn shift_cycle<T>(mut x: Wrapping<T>, n: u32) -> Wrapping<T>
  where
    Wrapping<T>: Shl<u32, Output = Wrapping<T>>
      + Shr<u32, Output = Wrapping<T>>
      + ShlAssign<u32>
      + ShrAssign<u32>
      + BitOr<Output = Wrapping<T>>
      + BitAnd<Output = Wrapping<T>>
      + BitAndAssign<T>
      + BitOrAssign<T>
      + BitXorAssign<T>,
    T: Clone,
  {
    let raw = x.0.clone();
    x <<= n;
    x >>= 1;
    x &= raw.clone();
    x |= raw.clone();
    x ^= raw;
    let copy = x.0.clone();
    let copy2 = x.0.clone();
    (x << 1) | (Wrapping(copy) >> 1) & Wrapping(copy2)
  }

  fn over_width<B: BitWidth>(a: Uint<B>, b: Uint<B>, sa: Int<B>, sb: Int<B>) -> (Uint<B>, Int<B>) {
    let w = (Wrapping(a) + Wrapping(b)) * Wrapping(a);
    let s = -(Saturating(sa) - Saturating(sb));
    (w.0, s.0)
  }

  assert_eq!(
    ring_mac(
      Wrapping(u7::new(100)),
      Wrapping(u7::new(10)),
      Wrapping(u7::new(5))
    ),
    Wrapping(u7::new(22))
  );
  assert_eq!(
    clamp_step(Saturating(u7::new(120)), u7::new(20)),
    !Saturating(u7::MAX) ^ Saturating(u7::new(20))
  );
  let _ = shift_cycle(Wrapping(u7::new(0b101_0101)), 3);
  assert_eq!(
    over_width::<U7>(u7::MAX, u7::new(2), i7::MIN, i7::ONE),
    (u7::ONE.wrapping_mul(&u7::MAX), i7::MAX)
  );
  assert_eq!(
    over_width::<U256>(u256::MAX, u256::ONE, i256::MIN, i256::ZERO),
    (u256::ZERO, i256::MAX)
  );
}

/// Transparent `Serialize` and `Deserialize` under the `serde` feature: tokens are `T`'s own
/// tokens (never `NewtypeStruct`), in both human-readable and compact modes, and JSON + postcard
/// round-trip and reject out-of-range inputs identically to `T`.
#[cfg(feature = "serde")]
#[test]
fn transparent_serde() {
  use serde_test::{Compact, Configure, Readable, Token, assert_de_tokens_error, assert_tokens};

  let w7 = Wrapping(u7::new(105));
  assert_tokens(&w7.readable(), &[Token::U8(105)]);
  assert_tokens(&w7.compact(), &[Token::U8(105)]);

  let s7 = Saturating(i7::new(-64));
  assert_tokens(&s7.readable(), &[Token::I8(-64)]);
  assert_tokens(&s7.compact(), &[Token::I8(-64)]);

  let big = u256::MAX;
  const U256_MAX_STR: &str =
    "115792089237316195423570985008687907853269984665640564039457584007913129639935";
  assert_eq!(big.to_string(), U256_MAX_STR);
  let w256 = Wrapping(big);
  assert_tokens(&w256.readable(), &[Token::Str(U256_MAX_STR)]);
  assert_tokens(&w256.compact(), &[Token::Str(U256_MAX_STR)]);

  // `NewtypeStruct` is rejected, matching `Uint`/`Int`'s visitor.
  assert_de_tokens_error::<Readable<Wrapping<u7>>>(
    &[Token::NewtypeStruct { name: "Wrapping" }, Token::U8(5)],
    "expected an integer",
  );
  assert_de_tokens_error::<Compact<Saturating<i7>>>(
    &[Token::NewtypeStruct { name: "Saturating" }, Token::I8(5)],
    "expected an integer",
  );

  // JSON and postcard roundtrips across widths.
  macro_rules! check_formats {
    ($ty:ty, $val:expr) => {{
      let v: $ty = $val;
      let json = serde_json::to_string(&v).expect("serialize json");
      let inner_json = serde_json::to_string(&v.0).expect("serialize inner json");
      assert_eq!(json, inner_json);
      assert_eq!(
        serde_json::from_str::<$ty>(&json).expect("deserialize json"),
        v
      );

      let bytes = postcard::to_stdvec(&v).expect("serialize postcard");
      let inner_bytes = postcard::to_stdvec(&v.0).expect("serialize inner postcard");
      assert_eq!(bytes, inner_bytes);
      assert_eq!(
        postcard::from_bytes::<$ty>(&bytes).expect("deserialize postcard"),
        v
      );
    }};
  }

  check_formats!(Wrapping<u0>, Wrapping(u0::ZERO));
  check_formats!(Saturating<i1>, Saturating(i1::MIN));
  check_formats!(Wrapping<u7>, Wrapping(u7::MAX));
  check_formats!(Saturating<i7>, Saturating(i7::MIN));
  check_formats!(Wrapping<u256>, Wrapping(u256::MAX));
  check_formats!(Saturating<i256>, Saturating(i256::MIN));

  assert!(serde_json::from_str::<Wrapping<u7>>("128").is_err());
  assert!(serde_json::from_str::<Saturating<i7>>("-65").is_err());

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    use crate::FromLimbs;

    type BoxU256 = Uint<U256, Box<[u64; 4]>>;
    type BoxI256 = Int<U256, Box<[u64; 4]>>;
    check_formats!(
      Wrapping<BoxU256>,
      Wrapping(BoxU256::from_limbs([1, 2, 3, 4]))
    );
    check_formats!(Saturating<BoxI256>, Saturating(BoxI256::min_value()));
  }
}

/// Zero-divisor panics on `/` and `%` for both wrappers, and `Saturating(MIN) % Saturating(-1)`
/// across all eight forms (four binary + four compound assignment), reporting the exact caller line
/// and leaving compound-assignment targets unchanged.
#[test]
fn division_and_remainder_panics_report_caller() {
  let div0 = "attempt to divide by zero".to_string();
  let rem0 = "attempt to calculate the remainder with a divisor of zero".to_string();
  let rem_ovf = "attempt to calculate the remainder with overflow".to_string();

  // `Wrapping<u7>` zero divisor: all 4 binary + 4 assignment forms for `/` and `%`.
  let (wx, wz, rz) = (Wrapping(u7::new(9)), Wrapping(u7::ZERO), u7::ZERO);
  let (wxr, wzr, rzr) = (&wx, &wz, &rz);
  panics_here!(wx / wz, div0);
  panics_here!(wx / wzr, div0);
  panics_here!(wxr / wz, div0);
  panics_here!(wxr / wzr, div0);
  let mut t = wx;
  panics_here!(t /= wz, div0);
  assert_eq!(t, wx);
  panics_here!(t /= wzr, div0);
  assert_eq!(t, wx);
  panics_here!(t /= rz, div0);
  assert_eq!(t, wx);
  panics_here!(t /= rzr, div0);
  assert_eq!(t, wx);

  panics_here!(wx % wz, rem0);
  panics_here!(wx % wzr, rem0);
  panics_here!(wxr % wz, rem0);
  panics_here!(wxr % wzr, rem0);
  panics_here!(t %= wz, rem0);
  assert_eq!(t, wx);
  panics_here!(t %= wzr, rem0);
  assert_eq!(t, wx);
  panics_here!(t %= rz, rem0);
  assert_eq!(t, wx);
  panics_here!(t %= rzr, rem0);
  assert_eq!(t, wx);

  // `Saturating<u7>` zero divisor: all 4 binary + 4 assignment forms for `/` and `%`.
  let (sx, sz) = (Saturating(u7::new(9)), Saturating(u7::ZERO));
  let (sxr, szr) = (&sx, &sz);
  panics_here!(sx / sz, div0);
  panics_here!(sx / szr, div0);
  panics_here!(sxr / sz, div0);
  panics_here!(sxr / szr, div0);
  let mut st = sx;
  panics_here!(st /= sz, div0);
  assert_eq!(st, sx);
  panics_here!(st /= szr, div0);
  assert_eq!(st, sx);
  panics_here!(st /= rz, div0);
  assert_eq!(st, sx);
  panics_here!(st /= rzr, div0);
  assert_eq!(st, sx);

  panics_here!(sx % sz, rem0);
  panics_here!(sx % szr, rem0);
  panics_here!(sxr % sz, rem0);
  panics_here!(sxr % szr, rem0);
  panics_here!(st %= sz, rem0);
  assert_eq!(st, sx);
  panics_here!(st %= szr, rem0);
  assert_eq!(st, sx);
  panics_here!(st %= rz, rem0);
  assert_eq!(st, sx);
  panics_here!(st %= rzr, rem0);
  assert_eq!(st, sx);

  // `U0` zero divisor on `Wrapping` and `Saturating`.
  panics_here!(Wrapping(u0::ZERO) / Wrapping(u0::ZERO), div0);
  panics_here!(Wrapping(i0::ZERO) % Wrapping(i0::ZERO), rem0);
  panics_here!(Saturating(u0::ZERO) / Saturating(u0::ZERO), div0);
  panics_here!(Saturating(i0::ZERO) % Saturating(i0::ZERO), rem0);

  // Signed zero divisor on `Wrapping<i256>` and `Saturating<i256>`.
  let (wi, wiz) = (Wrapping(i256::MIN), Wrapping(i256::ZERO));
  let (si, siz) = (Saturating(i256::MIN), Saturating(i256::ZERO));
  panics_here!(wi / wiz, div0);
  panics_here!(wi % wiz, rem0);
  panics_here!(si / siz, div0);
  panics_here!(si % siz, rem0);

  // `Saturating(MIN) % Saturating(-1)` across all 8 forms on `i7`, `i1` and `i256`.
  let (smin, sm1, rm1) = (Saturating(i7::MIN), Saturating(i7::new(-1)), i7::new(-1));
  let (sminr, sm1r, rm1r) = (&smin, &sm1, &rm1);
  panics_here!(smin % sm1, rem_ovf);
  panics_here!(smin % sm1r, rem_ovf);
  panics_here!(sminr % sm1, rem_ovf);
  panics_here!(sminr % sm1r, rem_ovf);
  let mut mt = smin;
  panics_here!(mt %= sm1, rem_ovf);
  assert_eq!(mt, smin);
  panics_here!(mt %= sm1r, rem_ovf);
  assert_eq!(mt, smin);
  panics_here!(mt %= rm1, rem_ovf);
  assert_eq!(mt, smin);
  panics_here!(mt %= rm1r, rem_ovf);
  assert_eq!(mt, smin);

  panics_here!(Saturating(i1::MIN) % Saturating(i1::MIN), rem_ovf);
  panics_here!(Saturating(i256::MIN) % Saturating(-i256::ONE), rem_ovf);

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    type BoxI256 = Int<U256, Box<[u64; 4]>>;
    let bmin = Saturating(BoxI256::min_value());
    let bm1 = Saturating(-BoxI256::one());
    let bz = Saturating(BoxI256::zero());
    let (bminr, bm1r, bzr) = (&bmin, &bm1, &bz);
    panics_here!(bminr / bzr, div0);
    panics_here!(bminr % bzr, rem0);
    panics_here!(bminr % bm1r, rem_ovf);
    let mut bt = Saturating(BoxI256::min_value());
    panics_here!(bt %= bm1r, rem_ovf);
    assert_eq!(bt, bmin);
  }
}
