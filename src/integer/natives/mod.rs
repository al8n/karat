//! Implementations of the integer traits for the ten fixed-width native integers (`u8`, `u16`,
//! `u32`, `u64`, `u128`, `i8`, `i16`, `i32`, `i64`, and `i128`) and of the non-zero integer traits
//! for [`core::num::NonZero`] of those ten integers.
//!
//! `usize` and `isize` are omitted because their bit width varies with the target pointer width.
//! Every method delegates through `native_items!` to `UintCore` or `IntCore` by qualified path, or
//! wraps the value in `Uint<UN, uN>`, `Int<UN, iN>`, `NonZeroUint<UN, NonZero<uN>>`, or
//! `NonZeroInt<UN, NonZero<iN>>`, so its behavior matches the full-width inline storage of the same
//! type identically. `FixedNonZero::new_unchecked` checks for zero and panics with no `unsafe`
//! code, matching the generic implementations on `NonZeroUint` and `NonZeroInt`.

use core::{
  iter::FusedIterator,
  num::{NonZero, ParseIntError},
};

use typenum::{U8, U16, U32, U64, U128};

use super::{
  ByteArray, CheckedOps, ConstFixedInteger, ConstIntegerOne, ConstNonZeroLimits, ExtendedGcd,
  FixedInteger, FixedNonZero, FromByteArray, FromFloatError, Int, IntegerAssign, IntegerBits,
  IntegerByteOrder, IntegerBytes, IntegerFloat, IntegerMath, IntegerNonZero, IntegerOne,
  ModularOps, NativeInteger, NonZeroInt, NonZeroLimits, NonZeroUint, OverflowingOps, SaturatingOps,
  SignedBits, SignedFixedInteger, SignedMath, SignedNonZero, StrictOps, TryNewError, Uint,
  UncheckedOps, UnsignedBits, UnsignedDigits, UnsignedFixedInteger, UnsignedMath, UnsignedNonZero,
  WrappingOps, nonzero::zero_value, traits::Rows,
};
use crate::{RoundingMode, layout::Token};

/// Implements `Rows` and every integer trait for the unsigned and signed native integer pair of one
/// width (`$uint`, `$int`, typenum `$bits`, and `$bytes` bytes).
macro_rules! native_trait_pair {
  ($($uint:ty, $int:ty, $bits:ty, $bytes:literal);+ $(;)?) => {$(
    impl Rows for $uint {
      type Inline = Self;
      type ComplementRepr = $int;
      type Complement = $int;
      type MagnitudeRepr = Self;
      type Magnitude = Self;

      const HEAP: bool = false;

      #[inline]
      fn bound(max: bool) -> Self {
        if max { Self::MAX } else { Self::MIN }
      }

      #[inline]
      fn duplicate(&self) -> Self
      where
        Self: Clone,
      {
        *self
      }

      #[inline]
      fn of(repr: Self) -> Self {
        repr
      }

      #[inline]
      fn complement(repr: $int) -> $int {
        repr
      }

      #[inline]
      fn magnitude(repr: Self) -> Self {
        repr
      }

      #[inline]
      fn store(&mut self, repr: Self) {
        *self = repr;
      }

      #[inline]
      fn holds_zero(repr: &Self) -> bool {
        *repr == 0
      }

      #[inline]
      #[track_caller]
      fn field(source: u128, start: u32, source_bits: u32) -> Self {
        if start as u64 + Self::BITS as u64 > source_bits as u64 {
          super::arithmetic::domain::bit_field();
        }
        <Self as crate::width::UintCore>::from_field_bits(source, start, Self::BITS, Token::new())
      }
    }

    impl Rows for $int {
      type Inline = Self;
      type ComplementRepr = $uint;
      type Complement = $uint;
      type MagnitudeRepr = $uint;
      type Magnitude = $uint;

      const HEAP: bool = false;

      #[inline]
      fn bound(max: bool) -> Self {
        if max { Self::MAX } else { Self::MIN }
      }

      #[inline]
      fn duplicate(&self) -> Self
      where
        Self: Clone,
      {
        *self
      }

      #[inline]
      fn of(repr: Self) -> Self {
        repr
      }

      #[inline]
      fn complement(repr: $uint) -> $uint {
        repr
      }

      #[inline]
      fn magnitude(repr: $uint) -> $uint {
        repr
      }

      #[inline]
      fn store(&mut self, repr: Self) {
        *self = repr;
      }

      #[inline]
      fn holds_zero(repr: &Self) -> bool {
        *repr == 0
      }

      #[inline]
      #[track_caller]
      fn field(source: u128, start: u32, source_bits: u32) -> Self {
        if start as u64 + Self::BITS as u64 > source_bits as u64 {
          super::arithmetic::domain::bit_field();
        }
        <Self as crate::width::IntCore>::from_field_bits(source, start, Self::BITS, Token::new())
      }
    }

    native_trait_pair!(@common $uint, Uint, UintCore, false, $uint, $int, $bits, $bytes);
    native_trait_pair!(@common $int, Int, IntCore, true, $uint, $int, $bits, $bytes);

    impl UnsignedFixedInteger for $uint {
      type Signed = $int;

      uint_sign_table!(native_items![UintCore]);
      uint_wide_table!(native_items![UintCore]);
      uint_mixed_table!(native_items![UintCore]);
    }

    impl UnsignedMath for $uint {
      uint_math_table!(native_items![UintCore]);
    }

    impl UnsignedBits for $uint {
      uint_bits_table!(native_items![UintCore]);
    }

    impl UnsignedDigits for $uint {
      #[inline]
      #[track_caller]
      fn checked_from_radix_be(digits: &[u8], radix: u32) -> Option<Self> {
        Uint::<$bits, Self>::checked_from_radix_be(digits, radix).map(Uint::<$bits, Self>::value)
      }

      #[inline]
      #[track_caller]
      fn checked_from_radix_le(digits: &[u8], radix: u32) -> Option<Self> {
        Uint::<$bits, Self>::checked_from_radix_le(digits, radix).map(Uint::<$bits, Self>::value)
      }

      #[inline]
      #[track_caller]
      fn checked_from_base_be<I: IntoIterator<Item = u64>>(digits: I, base: u64) -> Option<Self> {
        Uint::<$bits, Self>::checked_from_base_be(digits, base).map(Uint::<$bits, Self>::value)
      }

      #[inline]
      #[track_caller]
      fn checked_from_base_le<I: IntoIterator<Item = u64>>(digits: I, base: u64) -> Option<Self> {
        Uint::<$bits, Self>::checked_from_base_le(digits, base).map(Uint::<$bits, Self>::value)
      }

      #[inline]
      #[track_caller]
      fn to_base_le(&self, base: u64) -> impl FusedIterator<Item = u64> + use<> {
        Uint::<$bits, Self>::wrap(*self).to_base_le(base)
      }

      #[cfg(any(feature = "std", feature = "alloc"))]
      #[inline]
      #[track_caller]
      fn to_base_be(&self, base: u64) -> impl FusedIterator<Item = u64> + use<> {
        Uint::<$bits, Self>::wrap(*self).to_base_be(base)
      }

      #[cfg(any(feature = "std", feature = "alloc"))]
      #[inline]
      #[track_caller]
      fn to_radix_be(&self, radix: u32) -> std::vec::Vec<u8> {
        Uint::<$bits, Self>::wrap(*self).to_radix_be(radix)
      }

      #[cfg(any(feature = "std", feature = "alloc"))]
      #[inline]
      #[track_caller]
      fn to_radix_le(&self, radix: u32) -> std::vec::Vec<u8> {
        Uint::<$bits, Self>::wrap(*self).to_radix_le(radix)
      }
    }

    impl SignedFixedInteger for $int {
      type Unsigned = $uint;

      signed_query_table!(native_items![IntCore]);
      int_sign_table!(native_items![IntCore]);
      int_wide_table!(native_items![IntCore]);
      int_mixed_table!(native_items![IntCore]);
      signed_unchecked_table!(native_items![IntCore]);
    }

    impl SignedMath for $int {
      int_math_table!(native_items![IntCore]);
    }

    impl SignedBits for $int {
      int_bits_table!(native_items![IntCore]);
    }

    native_trait_pair!(@nonzero $uint, Uint, NonZeroUint, $bits);
    native_trait_pair!(@nonzero $int, Int, NonZeroInt, $bits);

    impl UnsignedNonZero for NonZero<$uint> {
      type Signed = NonZero<$int>;

      #[inline]
      fn checked_add(&self, rhs: &$uint) -> Option<Self> {
        NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*self),
        }
        .checked_add(&Uint::wrap(*rhs))
        .map(|n| n.value.repr)
      }

      #[inline]
      fn saturating_add(&self, rhs: &$uint) -> Self {
        NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*self),
        }
        .saturating_add(&Uint::wrap(*rhs))
        .value
        .repr
      }

      #[inline]
      fn checked_next_power_of_two(&self) -> Option<Self> {
        NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*self),
        }
        .checked_next_power_of_two()
        .map(|n| n.value.repr)
      }

      #[inline]
      fn ilog2(&self) -> u32 {
        NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*self),
        }
        .ilog2()
      }

      #[inline]
      fn ilog10(&self) -> u32 {
        NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*self),
        }
        .ilog10()
      }

      #[inline]
      fn midpoint(&self, rhs: &Self) -> Self {
        let lhs = NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*self),
        };
        let rhs = NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*rhs),
        };
        lhs.midpoint(&rhs).value.repr
      }

      #[inline]
      fn is_power_of_two(&self) -> bool {
        NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*self),
        }
        .is_power_of_two()
      }

      #[inline]
      fn isqrt(&self) -> Self {
        NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*self),
        }
        .isqrt()
        .value
        .repr
      }

      #[inline]
      fn div_ceil(&self, rhs: &Self) -> Self {
        let lhs = NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*self),
        };
        let rhs = NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*rhs),
        };
        lhs.div_ceil(&rhs).value.repr
      }

      #[inline]
      fn bit_width(&self) -> NonZero<u32> {
        NonZeroUint::<$bits, Self> {
          value: Uint::wrap(*self),
        }
        .bit_width()
      }

      #[inline]
      fn cast_signed(self) -> NonZero<$int> {
        NonZeroUint::<$bits, Self> {
          value: Uint::wrap(self),
        }
        .cast_signed()
        .value
        .repr
      }
    }

    impl SignedNonZero for NonZero<$int> {
      type Unsigned = NonZero<$uint>;

      #[inline]
      fn is_negative(&self) -> bool {
        NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .is_negative()
      }

      #[inline]
      fn is_positive(&self) -> bool {
        NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .is_positive()
      }

      #[inline]
      fn overflowing_neg(&self) -> (Self, bool) {
        let (negated, overflow) = NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .overflowing_neg();
        (negated.value.repr, overflow)
      }

      #[inline]
      fn checked_neg(&self) -> Option<Self> {
        NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .checked_neg()
        .map(|n| n.value.repr)
      }

      #[inline]
      fn wrapping_neg(&self) -> Self {
        NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .wrapping_neg()
        .value
        .repr
      }

      #[inline]
      fn saturating_neg(&self) -> Self {
        NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .saturating_neg()
        .value
        .repr
      }

      #[inline]
      fn overflowing_abs(&self) -> (Self, bool) {
        let (abs, overflow) = NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .overflowing_abs();
        (abs.value.repr, overflow)
      }

      #[inline]
      fn checked_abs(&self) -> Option<Self> {
        NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .checked_abs()
        .map(|n| n.value.repr)
      }

      #[inline]
      fn wrapping_abs(&self) -> Self {
        NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .wrapping_abs()
        .value
        .repr
      }

      #[inline]
      fn saturating_abs(&self) -> Self {
        NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .saturating_abs()
        .value
        .repr
      }

      #[inline]
      #[track_caller]
      fn abs(&self) -> Self {
        NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .abs()
        .value
        .repr
      }

      #[inline]
      fn unsigned_abs(&self) -> NonZero<$uint> {
        NonZeroInt::<$bits, Self> {
          value: Int::wrap(*self),
        }
        .unsigned_abs()
        .value
        .repr
      }

      #[inline]
      fn cast_unsigned(self) -> NonZero<$uint> {
        NonZeroInt::<$bits, Self> {
          value: Int::wrap(self),
        }
        .cast_unsigned()
        .value
        .repr
      }
    }
  )+};
  (
    @common
    $ty:ty,
    $integer:ident,
    $core:ident,
    $signed:expr,
    $mag:ty,
    $coeff:ty,
    $bits:ty,
    $bytes:literal
  ) => {
    impl FixedInteger for $ty {
      const BITS: u32 = Self::BITS;
      const SIGNED: bool = $signed;

      #[inline]
      fn zero() -> Self {
        0
      }

      #[inline]
      fn min_value() -> Self {
        Self::MIN
      }

      #[inline]
      fn max_value() -> Self {
        Self::MAX
      }

      #[inline]
      #[track_caller]
      fn from_str_radix(src: &str, radix: u32) -> Result<Self, ParseIntError> {
        $integer::<$bits, Self>::from_str_radix(src, radix).map($integer::<$bits, Self>::value)
      }

      #[cfg(any(feature = "std", feature = "alloc"))]
      #[inline]
      #[track_caller]
      fn to_str_radix(&self, radix: u32) -> std::string::String {
        $integer::<$bits, Self>::wrap(*self).to_str_radix(radix)
      }

      integer_query_table!(native_items![$core]);
    }

    impl IntegerAssign for $ty {}

    impl ConstFixedInteger for $ty {
      const ZERO: Self = 0;
      const MIN: Self = Self::MIN;
      const MAX: Self = Self::MAX;
    }

    impl IntegerOne for $ty {
      #[inline]
      fn one() -> Self {
        1
      }
    }

    impl ConstIntegerOne for $ty {
      const ONE: Self = 1;
    }

    impl NativeInteger for $ty {
      type Native = Self;

      #[inline(always)]
      fn new(value: Self) -> Self {
        value
      }

      #[inline(always)]
      fn try_new(value: Self) -> Result<Self, TryNewError> {
        Ok(value)
      }

      #[inline(always)]
      fn value(self) -> Self {
        self
      }
    }

    impl OverflowingOps for $ty {
      overflowing_table!(native_items![$core]);
    }

    impl CheckedOps for $ty {
      checked_table!(native_items![$core]);
    }

    impl WrappingOps for $ty {
      wrapping_table!(native_items![$core]);
    }

    impl SaturatingOps for $ty {
      saturating_table!($integer, native_items![$core]);
    }

    impl StrictOps for $ty {
      strict_table!(native_items![$core]);
    }

    impl UncheckedOps for $ty {
      unchecked_table!(native_items![$core]);
    }

    impl IntegerMath for $ty {
      type Magnitude = $mag;

      integer_math_table!(native_items![$core]);
    }

    impl ExtendedGcd for $ty {
      type Coefficient = $coeff;

      extended_gcd_table!($integer, native_items![$core]);
    }

    impl ModularOps for $ty {
      modular_table!($integer, native_items![$core]);
    }

    impl IntegerBits for $ty {
      integer_bits_table!(native_items![$core]);
      field_table!(native_items![$core]);
    }

    impl IntegerBytes for $ty {
      const BYTES: usize = $bytes;

      #[inline]
      #[track_caller]
      fn byte(&self, index: usize) -> u8 {
        $integer::<$bits, Self>::wrap(*self).byte(index)
      }

      #[inline]
      #[track_caller]
      fn copy_le_bytes_to(&self, buf: &mut [u8]) -> usize {
        $integer::<$bits, Self>::wrap(*self).copy_le_bytes_to(buf)
      }

      #[inline]
      #[track_caller]
      fn copy_be_bytes_to(&self, buf: &mut [u8]) -> usize {
        $integer::<$bits, Self>::wrap(*self).copy_be_bytes_to(buf)
      }

      #[inline]
      fn checked_copy_le_bytes_to(&self, buf: &mut [u8]) -> Option<usize> {
        $integer::<$bits, Self>::wrap(*self).checked_copy_le_bytes_to(buf)
      }

      #[inline]
      fn checked_copy_be_bytes_to(&self, buf: &mut [u8]) -> Option<usize> {
        $integer::<$bits, Self>::wrap(*self).checked_copy_be_bytes_to(buf)
      }

      #[inline]
      fn checked_from_le_slice(bytes: &[u8]) -> Option<Self> {
        $integer::<$bits, Self>::checked_from_le_slice(bytes).map($integer::<$bits, Self>::value)
      }

      #[inline]
      fn checked_from_be_slice(bytes: &[u8]) -> Option<Self> {
        $integer::<$bits, Self>::checked_from_be_slice(bytes).map($integer::<$bits, Self>::value)
      }

      #[inline]
      fn wrapping_from_le_slice(bytes: &[u8]) -> Self {
        $integer::<$bits, Self>::wrapping_from_le_slice(bytes).value()
      }

      #[inline]
      fn wrapping_from_be_slice(bytes: &[u8]) -> Self {
        $integer::<$bits, Self>::wrapping_from_be_slice(bytes).value()
      }

      #[inline]
      fn overflowing_from_le_slice(bytes: &[u8]) -> (Self, bool) {
        let (value, overflow) = $integer::<$bits, Self>::overflowing_from_le_slice(bytes);
        (value.value(), overflow)
      }

      #[inline]
      fn overflowing_from_be_slice(bytes: &[u8]) -> (Self, bool) {
        let (value, overflow) = $integer::<$bits, Self>::overflowing_from_be_slice(bytes);
        (value.value(), overflow)
      }

      #[inline]
      fn saturating_from_le_slice(bytes: &[u8]) -> Self {
        $integer::<$bits, Self>::saturating_from_le_slice(bytes).value()
      }

      #[inline]
      fn saturating_from_be_slice(bytes: &[u8]) -> Self {
        $integer::<$bits, Self>::saturating_from_be_slice(bytes).value()
      }

      #[inline]
      #[track_caller]
      fn strict_from_le_slice(bytes: &[u8]) -> Self {
        $integer::<$bits, Self>::strict_from_le_slice(bytes).value()
      }

      #[inline]
      #[track_caller]
      fn strict_from_be_slice(bytes: &[u8]) -> Self {
        $integer::<$bits, Self>::strict_from_be_slice(bytes).value()
      }

      #[cfg(any(feature = "std", feature = "alloc"))]
      #[inline]
      fn to_le_bytes_vec(&self) -> std::vec::Vec<u8> {
        $integer::<$bits, Self>::wrap(*self).to_le_bytes_vec()
      }

      #[cfg(any(feature = "std", feature = "alloc"))]
      #[inline]
      fn to_be_bytes_vec(&self) -> std::vec::Vec<u8> {
        $integer::<$bits, Self>::wrap(*self).to_be_bytes_vec()
      }

      #[cfg(any(feature = "std", feature = "alloc"))]
      #[inline]
      fn to_le_bytes_trimmed_vec(&self) -> std::vec::Vec<u8> {
        $integer::<$bits, Self>::wrap(*self).to_le_bytes_trimmed_vec()
      }

      #[cfg(any(feature = "std", feature = "alloc"))]
      #[inline]
      fn to_be_bytes_trimmed_vec(&self) -> std::vec::Vec<u8> {
        $integer::<$bits, Self>::wrap(*self).to_be_bytes_trimmed_vec()
      }
    }

    impl ByteArray for $ty {
      type Bytes = [u8; $bytes];

      #[inline]
      fn to_le_bytes(&self) -> [u8; $bytes] {
        $integer::<$bits, Self>::wrap(*self).to_le_bytes()
      }

      #[inline]
      fn to_be_bytes(&self) -> [u8; $bytes] {
        $integer::<$bits, Self>::wrap(*self).to_be_bytes()
      }

      #[inline]
      fn to_ne_bytes(&self) -> [u8; $bytes] {
        $integer::<$bits, Self>::wrap(*self).to_ne_bytes()
      }

      #[inline]
      fn checked_from_le_bytes(bytes: [u8; $bytes]) -> Option<Self> {
        $integer::<$bits, Self>::checked_from_le_bytes(bytes).map($integer::<$bits, Self>::value)
      }

      #[inline]
      fn checked_from_be_bytes(bytes: [u8; $bytes]) -> Option<Self> {
        $integer::<$bits, Self>::checked_from_be_bytes(bytes).map($integer::<$bits, Self>::value)
      }

      #[inline]
      fn checked_from_ne_bytes(bytes: [u8; $bytes]) -> Option<Self> {
        $integer::<$bits, Self>::checked_from_ne_bytes(bytes).map($integer::<$bits, Self>::value)
      }
    }

    impl FromByteArray for $ty {
      #[inline]
      fn from_le_bytes(bytes: [u8; $bytes]) -> Self {
        $integer::<$bits, Self>::from_le_bytes(bytes).value()
      }

      #[inline]
      fn from_be_bytes(bytes: [u8; $bytes]) -> Self {
        $integer::<$bits, Self>::from_be_bytes(bytes).value()
      }

      #[inline]
      fn from_ne_bytes(bytes: [u8; $bytes]) -> Self {
        $integer::<$bits, Self>::from_ne_bytes(bytes).value()
      }
    }

    impl IntegerByteOrder for $ty {
      #[inline]
      fn swap_bytes(&self) -> Self {
        $integer::<$bits, Self>::wrap(*self).swap_bytes().value()
      }

      #[inline]
      fn to_be(&self) -> Self {
        $integer::<$bits, Self>::wrap(*self).to_be().value()
      }

      #[inline]
      fn to_le(&self) -> Self {
        $integer::<$bits, Self>::wrap(*self).to_le().value()
      }

      #[inline]
      fn from_be(x: Self) -> Self {
        $integer::<$bits, Self>::from_be($integer::wrap(x)).value()
      }

      #[inline]
      fn from_le(x: Self) -> Self {
        $integer::<$bits, Self>::from_le($integer::wrap(x)).value()
      }
    }

    impl IntegerFloat for $ty {
      #[inline]
      fn to_f64(&self) -> f64 {
        $integer::<$bits, Self>::wrap(*self).to_f64()
      }

      #[inline]
      fn to_f32(&self) -> f32 {
        $integer::<$bits, Self>::wrap(*self).to_f32()
      }

      #[inline]
      fn checked_from_f64(value: f64) -> Option<Self> {
        $integer::<$bits, Self>::checked_from_f64(value).map($integer::<$bits, Self>::value)
      }

      #[inline]
      fn checked_from_f32(value: f32) -> Option<Self> {
        $integer::<$bits, Self>::checked_from_f32(value).map($integer::<$bits, Self>::value)
      }

      #[inline]
      fn saturating_from_f64(value: f64) -> Self {
        $integer::<$bits, Self>::saturating_from_f64(value).value()
      }

      #[inline]
      fn saturating_from_f32(value: f32) -> Self {
        $integer::<$bits, Self>::saturating_from_f32(value).value()
      }

      #[inline]
      #[track_caller]
      fn strict_from_f64(value: f64) -> Self {
        $integer::<$bits, Self>::strict_from_f64(value).value()
      }

      #[inline]
      #[track_caller]
      fn strict_from_f32(value: f32) -> Self {
        $integer::<$bits, Self>::strict_from_f32(value).value()
      }

      #[inline]
      fn round_from_f64(value: f64, mode: RoundingMode) -> Result<Self, FromFloatError> {
        $integer::<$bits, Self>::round_from_f64(value, mode).map($integer::<$bits, Self>::value)
      }

      #[inline]
      fn round_from_f32(value: f32, mode: RoundingMode) -> Result<Self, FromFloatError> {
        $integer::<$bits, Self>::round_from_f32(value, mode).map($integer::<$bits, Self>::value)
      }

      #[inline]
      fn exact_from_f64(value: f64) -> Result<Self, FromFloatError> {
        $integer::<$bits, Self>::exact_from_f64(value).map($integer::<$bits, Self>::value)
      }

      #[inline]
      fn exact_from_f32(value: f32) -> Result<Self, FromFloatError> {
        $integer::<$bits, Self>::exact_from_f32(value).map($integer::<$bits, Self>::value)
      }
    }
  };
  (@nonzero $ty:ty, $integer:ident, $nonzero:ident, $bits:ty) => {
    impl IntegerNonZero for $ty {
      type NonZero = NonZero<Self>;
    }

    impl FixedNonZero for NonZero<$ty> {
      type Integer = $ty;

      const BITS: u32 = Self::BITS;

      #[inline]
      fn new(value: $ty) -> Option<Self> {
        $nonzero::<$bits, Self>::new($integer::wrap(value)).map(|n| n.value.repr)
      }

      #[inline]
      fn get(self) -> $ty {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(self),
        }
        .get()
        .value()
      }

      // The body has no unsafe code: it checks the value and panics on zero, in every build.
      #[inline]
      #[track_caller]
      unsafe fn new_unchecked(value: $ty) -> Self {
        match <Self as FixedNonZero>::new(value) {
          Some(nonzero) => nonzero,
          None => zero_value(),
        }
      }

      #[inline]
      #[track_caller]
      fn from_str_radix(src: &str, radix: u32) -> Result<Self, ParseIntError> {
        $nonzero::<$bits, Self>::from_str_radix(src, radix).map(|n| n.value.repr)
      }

      #[cfg(any(feature = "std", feature = "alloc"))]
      #[inline]
      #[track_caller]
      fn to_str_radix(&self, radix: u32) -> std::string::String {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .to_str_radix(radix)
      }

      #[inline]
      fn leading_zeros(&self) -> u32 {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .leading_zeros()
      }

      #[inline]
      fn trailing_zeros(&self) -> u32 {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .trailing_zeros()
      }

      #[inline]
      fn count_ones(&self) -> NonZero<u32> {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .count_ones()
      }

      #[inline]
      fn highest_one(&self) -> u32 {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .highest_one()
      }

      #[inline]
      fn lowest_one(&self) -> u32 {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .lowest_one()
      }

      #[inline]
      fn isolate_highest_one(&self) -> Self {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .isolate_highest_one()
        .value
        .repr
      }

      #[inline]
      fn isolate_lowest_one(&self) -> Self {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .isolate_lowest_one()
        .value
        .repr
      }

      #[inline]
      fn reverse_bits(&self) -> Self {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .reverse_bits()
        .value
        .repr
      }

      #[inline]
      fn rotate_left(&self, n: u32) -> Self {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .rotate_left(n)
        .value
        .repr
      }

      #[inline]
      fn rotate_right(&self, n: u32) -> Self {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .rotate_right(n)
        .value
        .repr
      }

      #[inline]
      fn checked_mul(&self, rhs: &Self) -> Option<Self> {
        let lhs = $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        };
        let rhs = $nonzero::<$bits, Self> {
          value: $integer::wrap(*rhs),
        };
        lhs.checked_mul(&rhs).map(|n| n.value.repr)
      }

      #[inline]
      fn checked_pow(&self, exp: u32) -> Option<Self> {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .checked_pow(exp)
        .map(|n| n.value.repr)
      }

      #[inline]
      fn saturating_mul(&self, rhs: &Self) -> Self {
        let lhs = $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        };
        let rhs = $nonzero::<$bits, Self> {
          value: $integer::wrap(*rhs),
        };
        lhs.saturating_mul(&rhs).value.repr
      }

      #[inline]
      fn saturating_pow(&self, exp: u32) -> Self {
        $nonzero::<$bits, Self> {
          value: $integer::wrap(*self),
        }
        .saturating_pow(exp)
        .value
        .repr
      }
    }

    impl NonZeroLimits for NonZero<$ty> {
      #[inline]
      fn min_value() -> Self {
        Self::MIN
      }

      #[inline]
      fn max_value() -> Self {
        Self::MAX
      }
    }

    impl ConstNonZeroLimits for NonZero<$ty> {
      const MIN: Self = Self::MIN;
      const MAX: Self = Self::MAX;
    }
  };
}

native_trait_pair!(
  u8, i8, U8, 1;
  u16, i16, U16, 2;
  u32, i32, U32, 4;
  u64, i64, U64, 8;
  u128, i128, U128, 16;
);
