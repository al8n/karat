//! Implementations of the integer traits for the ten fixed-width native integers: `u8`, `u16`,
//! `u32`, `u64`, `u128`, `i8`, `i16`, `i32`, `i64`, and `i128`.
//!
//! `usize` and `isize` are omitted because their bit width varies with the target pointer width.
//! Every method delegates through `native_items!` to `UintCore` or `IntCore` by qualified path, or
//! wraps the value in `Uint<UN, uN>` or `Int<UN, iN>`, so its behavior matches the full-width
//! inline storage of the same type identically.

use core::{iter::FusedIterator, num::ParseIntError};

use typenum::{U8, U16, U32, U64, U128};

use super::{
  ByteArray, CheckedOps, ConstFixedInteger, ConstIntegerOne, ExtendedGcd, FixedInteger,
  FromByteArray, FromFloatError, Int, IntegerAssign, IntegerBits, IntegerByteOrder, IntegerBytes,
  IntegerFloat, IntegerMath, IntegerOne, ModularOps, NativeInteger, OverflowingOps, SaturatingOps,
  SignedBits, SignedFixedInteger, SignedMath, StrictOps, TryNewError, Uint, UncheckedOps,
  UnsignedBits, UnsignedDigits, UnsignedFixedInteger, UnsignedMath, WrappingOps, traits::Rows,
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
        Uint::<$bits, Self>::checked_from_radix_be(digits, radix).map(Uint::value)
      }

      #[inline]
      #[track_caller]
      fn checked_from_radix_le(digits: &[u8], radix: u32) -> Option<Self> {
        Uint::<$bits, Self>::checked_from_radix_le(digits, radix).map(Uint::value)
      }

      #[inline]
      #[track_caller]
      fn checked_from_base_be<I: IntoIterator<Item = u64>>(digits: I, base: u64) -> Option<Self> {
        Uint::<$bits, Self>::checked_from_base_be(digits, base).map(Uint::value)
      }

      #[inline]
      #[track_caller]
      fn checked_from_base_le<I: IntoIterator<Item = u64>>(digits: I, base: u64) -> Option<Self> {
        Uint::<$bits, Self>::checked_from_base_le(digits, base).map(Uint::value)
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
        $integer::<$bits, Self>::from_str_radix(src, radix).map($integer::value)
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
        $integer::<$bits, Self>::checked_from_le_slice(bytes).map($integer::value)
      }

      #[inline]
      fn checked_from_be_slice(bytes: &[u8]) -> Option<Self> {
        $integer::<$bits, Self>::checked_from_be_slice(bytes).map($integer::value)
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
        $integer::<$bits, Self>::checked_from_le_bytes(bytes).map($integer::value)
      }

      #[inline]
      fn checked_from_be_bytes(bytes: [u8; $bytes]) -> Option<Self> {
        $integer::<$bits, Self>::checked_from_be_bytes(bytes).map($integer::value)
      }

      #[inline]
      fn checked_from_ne_bytes(bytes: [u8; $bytes]) -> Option<Self> {
        $integer::<$bits, Self>::checked_from_ne_bytes(bytes).map($integer::value)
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
        $integer::<$bits, Self>::checked_from_f64(value).map($integer::value)
      }

      #[inline]
      fn checked_from_f32(value: f32) -> Option<Self> {
        $integer::<$bits, Self>::checked_from_f32(value).map($integer::value)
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
        $integer::<$bits, Self>::round_from_f64(value, mode).map($integer::value)
      }

      #[inline]
      fn round_from_f32(value: f32, mode: RoundingMode) -> Result<Self, FromFloatError> {
        $integer::<$bits, Self>::round_from_f32(value, mode).map($integer::value)
      }

      #[inline]
      fn exact_from_f64(value: f64) -> Result<Self, FromFloatError> {
        $integer::<$bits, Self>::exact_from_f64(value).map($integer::value)
      }

      #[inline]
      fn exact_from_f32(value: f32) -> Result<Self, FromFloatError> {
        $integer::<$bits, Self>::exact_from_f32(value).map($integer::value)
      }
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
