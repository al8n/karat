//! Heap storages for [`FixedBytes`]: `Box<[L; N]>`, `Rc<[L; N]>`, and `Arc<[L; N]>` under the
//! `std` or `alloc` feature, and `triomphe::Arc<[L; N]>` under the `triomphe` feature on targets
//! with atomic pointers.

#[cfg(any(feature = "std", feature = "alloc"))]
use core::borrow::BorrowMut;
use core::{borrow::Borrow, cmp::Ordering, hash::Hasher};
#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
use std::sync::Arc;
#[cfg(any(feature = "std", feature = "alloc"))]
use std::{boxed::Box, rc::Rc, vec};

#[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
use triomphe::Arc as TriompheArc;

#[cfg(any(feature = "std", feature = "alloc"))]
use super::repr::{BytesCoreMut, BytesReprMut};
use super::{
  BytesRepr, FillsBytes, FitsBytes, FixedBytes, InlineBytesRepr, ParseBytesError,
  TryFromSliceError,
  repr::{BytesCore, hex_str_panic},
  width::{BytesFillOf, BytesFitOf},
};
use crate::{
  layout::Token,
  width::{ArrayLimb, LimbArray, WholeBytes},
};

/// An inline array storage `[L; N]` (`L` in `u8`, `u16`, `u32`, `u64`, `u128`) backing a heap
/// pointer storage of [`FixedBytes`].
pub trait ArrayBytesRepr: InlineBytesRepr + BytesCore<Inline = Self> {}

macro_rules! impl_array_bytes_repr {
  ($($limb:ident),+ $(,)?) => {$(
    impl<const N: usize> ArrayBytesRepr for [$limb; N] {}
  )+};
}

impl_array_bytes_repr!(u8, u16, u32, u64, u128);

/// Allocates zeroed `[L; N]` directly in a `Box` without placing `[L; N]` on the stack.
#[cfg(any(feature = "std", feature = "alloc"))]
fn boxed_zero<L: ArrayLimb, const N: usize>() -> Box<[L; N]> {
  match vec![L::ZERO; N].into_boxed_slice().try_into() {
    Ok(zero) => zero,
    Err(_) => length(),
  }
}

/// Allocates zeroed `[L; N]` directly in an `Rc` in one allocation.
#[cfg(any(feature = "std", feature = "alloc"))]
fn rc_zero<L: ArrayLimb, const N: usize>() -> Rc<[L; N]> {
  match core::iter::repeat_n(L::ZERO, N)
    .collect::<Rc<[L]>>()
    .try_into()
  {
    Ok(zero) => zero,
    Err(_) => length(),
  }
}

/// Allocates zeroed `[L; N]` directly in an `Arc` in one allocation.
#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
fn arc_zero<L: ArrayLimb, const N: usize>() -> Arc<[L; N]> {
  match core::iter::repeat_n(L::ZERO, N)
    .collect::<Arc<[L]>>()
    .try_into()
  {
    Ok(zero) => zero,
    Err(_) => length(),
  }
}

/// Allocates zeroed `[L; N]` in a `triomphe::Arc` in one allocation.
#[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
fn triomphe_zero<L: ArrayLimb, const N: usize>() -> TriompheArc<[L; N]> {
  TriompheArc::new([L::ZERO; N])
}

#[cfg(any(feature = "std", feature = "alloc"))]
#[cold]
fn length() -> ! {
  panic!("a slice of words does not have the length of its array")
}

macro_rules! heap_bytes_storage {
  ($pointer:ident, $zero:ident, $kind:ident, [$cfg:meta]) => {
    impl<B, L, const N: usize> BytesFitOf<$pointer<[L; N]>> for B where B: BytesFitOf<[L; N]> {}

    impl<B, L, const N: usize> BytesFillOf<$pointer<[L; N]>> for B where B: BytesFillOf<[L; N]> {}

    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<L: ArrayLimb, const N: usize> BytesRepr for $pointer<[L; N]>
    where
      [L; N]: ArrayBytesRepr,
    {
    }

    heap_bytes_storage!(@mut_impls $kind, $pointer, [$cfg]);

    impl<L: ArrayLimb, const N: usize> BytesCore for $pointer<[L; N]>
    where
      [L; N]: ArrayBytesRepr,
    {
      type Inline = [L; N];

      #[inline(always)]
      fn inline(&self, _: Token) -> &[L; N] {
        self.borrow()
      }

      #[inline]
      fn from_inline(value: [L; N], _: Token) -> Self {
        Self::new(value)
      }

      heap_bytes_storage!(@set_inline $kind);

      #[inline]
      fn zero(_: Token) -> Self {
        $zero()
      }

      #[inline]
      fn is_zero(&self, token: Token) -> bool {
        <[L; N] as BytesCore>::is_zero(self.borrow(), token)
      }

      #[inline]
      fn ct_eq(&self, other: &Self, token: Token) -> bool {
        <[L; N] as BytesCore>::ct_eq(self.borrow(), other.borrow(), token)
      }

      #[inline]
      fn compare(&self, other: &Self, token: Token) -> Ordering {
        <[L; N] as BytesCore>::compare(self.borrow(), other.borrow(), token)
      }

      #[inline]
      fn hash_bytes<H: Hasher>(&self, bits: u32, state: &mut H, token: Token) {
        <[L; N] as BytesCore>::hash_bytes(self.borrow(), bits, state, token);
      }

      #[inline]
      fn repeat_byte(byte: u8, bits: u32, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::repeat_byte(byte, bits, token))
      }

      #[inline]
      fn write_be_bytes(&self, out: &mut [u8], token: Token) {
        <[L; N] as BytesCore>::write_be_bytes(self.borrow(), out, token);
      }

      #[inline]
      fn try_read_be_bytes(src: &[u8], bits: u32, token: Token) -> Result<Self, TryFromSliceError> {
        <[L; N] as BytesCore>::try_read_be_bytes(src, bits, token).map(Self::new)
      }

      #[inline]
      fn try_from_hex_str(src: &str, bits: u32, token: Token) -> Result<Self, ParseBytesError> {
        <[L; N] as BytesCore>::try_from_hex_str(src, bits, token).map(Self::new)
      }

      #[inline]
      fn be_byte_at(&self, index: usize, bits: u32, token: Token) -> u8 {
        <[L; N] as BytesCore>::be_byte_at(self.borrow(), index, bits, token)
      }

      #[inline]
      fn from_be_byte_fn(bits: u32, byte_at: impl Fn(usize) -> u8, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::from_be_byte_fn(
          bits, byte_at, token,
        ))
      }

      #[inline]
      fn le_word(&self, index: usize, bits: u32, token: Token) -> u64 {
        <[L; N] as BytesCore>::le_word(self.borrow(), index, bits, token)
      }

      #[inline]
      fn from_le_words(word: impl Fn(usize) -> u64, bits: u32, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::from_le_words(word, bits, token))
      }

      #[inline]
      fn and(&self, rhs: &Self, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::and(
          self.borrow(),
          rhs.borrow(),
          token,
        ))
      }

      #[inline]
      fn or(&self, rhs: &Self, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::or(self.borrow(), rhs.borrow(), token))
      }

      #[inline]
      fn xor(&self, rhs: &Self, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::xor(
          self.borrow(),
          rhs.borrow(),
          token,
        ))
      }

      #[inline]
      fn not_bits(&self, bits: u32, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::not_bits(self.borrow(), bits, token))
      }

      #[inline]
      fn shl_bits(&self, rhs: u32, bits: u32, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::shl_bits(
          self.borrow(),
          rhs,
          bits,
          token,
        ))
      }

      #[inline]
      fn shr_bits(&self, rhs: u32, bits: u32, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::shr_bits(
          self.borrow(),
          rhs,
          bits,
          token,
        ))
      }

      #[inline]
      fn bit(&self, index: u32, bits: u32, token: Token) -> bool {
        <[L; N] as BytesCore>::bit(self.borrow(), index, bits, token)
      }

      #[inline]
      fn count_ones(&self, token: Token) -> u32 {
        <[L; N] as BytesCore>::count_ones(self.borrow(), token)
      }

      #[inline]
      fn leading_zeros_bits(&self, bits: u32, token: Token) -> u32 {
        <[L; N] as BytesCore>::leading_zeros_bits(self.borrow(), bits, token)
      }

      #[inline]
      fn trailing_zeros_bits(&self, bits: u32, token: Token) -> u32 {
        <[L; N] as BytesCore>::trailing_zeros_bits(self.borrow(), bits, token)
      }

      #[inline]
      fn leading_ones_bits(&self, bits: u32, token: Token) -> u32 {
        <[L; N] as BytesCore>::leading_ones_bits(self.borrow(), bits, token)
      }

      #[inline]
      fn trailing_ones_bits(&self, bits: u32, token: Token) -> u32 {
        <[L; N] as BytesCore>::trailing_ones_bits(self.borrow(), bits, token)
      }

      #[inline]
      fn reverse_bits_bits(&self, bits: u32, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::reverse_bits_bits(
          self.borrow(),
          bits,
          token,
        ))
      }

      #[inline]
      fn rotate_left_bits(&self, n: u32, bits: u32, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::rotate_left_bits(
          self.borrow(),
          n,
          bits,
          token,
        ))
      }

      #[inline]
      fn rotate_right_bits(&self, n: u32, bits: u32, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::rotate_right_bits(
          self.borrow(),
          n,
          bits,
          token,
        ))
      }

      #[inline]
      fn swap_bytes_bits(&self, bits: u32, token: Token) -> Self {
        Self::new(<[L; N] as BytesCore>::swap_bytes_bits(
          self.borrow(),
          bits,
          token,
        ))
      }
    }

    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, L, const N: usize> FixedBytes<B, $pointer<[L; N]>>
    where
      B: FitsBytes<$pointer<[L; N]>>,
      L: ArrayLimb,
      [L; N]: ArrayBytesRepr,
    {
      /// Returns an all-zero value allocated on the heap.
      #[must_use]
      #[inline]
      pub fn zero() -> Self {
        Self::wrap($zero())
      }

      /// Returns `true` if every bit is zero.
      #[must_use]
      #[inline]
      pub fn is_zero(&self) -> bool {
        <[L; N] as BytesCore>::is_zero(self.repr.borrow(), Token::new())
      }

      /// Returns `None` if every bit is zero, or `Some(self)` otherwise.
      #[must_use]
      #[inline]
      pub fn into_option(self) -> Option<Self> {
        if self.is_zero() { None } else { Some(self) }
      }

      /// Returns `true` if `self` and `other` have identical bits, comparing every word in
      /// constant time without short-circuiting.
      #[must_use]
      #[inline]
      pub fn ct_eq(&self, other: &Self) -> bool {
        <[L; N] as BytesCore>::ct_eq(self.repr.borrow(), other.repr.borrow(), Token::new())
      }

      /// Parses an optional `0x` or `0X` prefix followed by exact `2 * BYTES` ASCII hexadecimal
      /// digits, returning an error without allocating on invalid input.
      #[inline]
      pub fn try_from_hex_str(s: &str) -> Result<Self, ParseBytesError> {
        <$pointer<[L; N]> as BytesCore>::try_from_hex_str(s, Self::BITS, Token::new())
          .map(Self::wrap)
      }

      /// Parses an optional `0x` or `0X` prefix followed by exact `2 * BYTES` ASCII hexadecimal
      /// digits, panicking on invalid input.
      ///
      /// # Panics
      ///
      /// Panics if the digit count does not equal `2 * BYTES`, any character is not an ASCII
      /// hexadecimal digit, or any bit at or above `Bits` is non-zero.
      #[must_use]
      #[inline]
      #[track_caller]
      pub fn from_hex_str(s: &str) -> Self {
        match Self::try_from_hex_str(s) {
          Ok(value) => value,
          Err(err) => hex_str_panic(err),
        }
      }

      /// Fills every active byte with `byte` at whole-byte widths.
      #[must_use]
      #[inline]
      pub fn repeat_byte(byte: u8) -> Self
      where
        B: WholeBytes,
      {
        Self::wrap(<$pointer<[L; N]> as BytesCore>::repeat_byte(
          byte,
          Self::BITS,
          Token::new(),
        ))
      }

      /// Returns the [`BYTES`](Self::BYTES) canonical big-endian wire bytes as a fixed-size array
      /// (up to 8192 bits).
      #[must_use]
      #[inline]
      pub fn to_be_bytes<const M: usize>(&self) -> [u8; M]
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        let mut out = [0u8; M];
        <[L; N] as BytesCore>::write_be_bytes(self.repr.borrow(), &mut out, Token::new());
        out
      }

      /// Constructs a value from its [`BYTES`](Self::BYTES) big-endian wire bytes, returning
      /// `None` without allocating if any bit at or above `Bits` is non-zero.
      #[must_use]
      #[inline]
      pub fn checked_from_be_bytes<const M: usize>(bytes: [u8; M]) -> Option<Self>
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        <$pointer<[L; N]> as BytesCore>::try_read_be_bytes(&bytes, Self::BITS, Token::new())
          .ok()
          .map(Self::wrap)
      }

      /// Constructs a value from its [`BYTES`](Self::BYTES) big-endian wire bytes at whole-byte
      /// widths.
      #[must_use]
      #[inline]
      pub fn from_be_bytes<const M: usize>(bytes: [u8; M]) -> Self
      where
        B: WholeBytes,
        u8: LimbArray<B, Array = [u8; M]>,
      {
        Self::wrap(<$pointer<[L; N]> as BytesCore>::from_be_byte_fn(
          Self::BITS,
          |i| bytes[i],
          Token::new(),
        ))
      }

      /// Borrows the underlying MSB-first word array on the heap.
      #[must_use]
      #[inline]
      pub fn as_words(&self) -> &[L; N] {
        self.repr.borrow()
      }
    }

    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, const N: usize> FixedBytes<B, $pointer<[u8; N]>>
    where
      B: FitsBytes<$pointer<[u8; N]>>,
    {
      /// Borrows the underlying big-endian byte array on the heap.
      #[must_use]
      #[inline]
      pub fn as_bytes(&self) -> &[u8; N] {
        self.repr.borrow()
      }

      /// Borrows the [`BYTES`](Self::BYTES) canonical big-endian wire bytes on the heap.
      #[must_use]
      #[inline]
      pub fn as_slice(&self) -> &[u8] {
        let raw: &[u8; N] = self.repr.borrow();
        &raw[N - Self::BYTES..]
      }
    }

    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, L, const N: usize> From<FixedBytes<B, $pointer<[L; N]>>> for $pointer<[L; N]> {
      /// Moves out the underlying heap pointer without copying.
      #[inline]
      fn from(value: FixedBytes<B, $pointer<[L; N]>>) -> Self {
        value.repr
      }
    }

    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, L, const N: usize> From<$pointer<[L; N]>> for FixedBytes<B, $pointer<[L; N]>>
    where
      B: FillsBytes<$pointer<[L; N]>>,
      L: ArrayLimb,
      [L; N]: ArrayBytesRepr,
    {
      /// Wraps an existing heap pointer whose width fills the array without copying.
      #[inline]
      fn from(words: $pointer<[L; N]>) -> Self {
        Self::wrap(words)
      }
    }
  };
  (@set_inline in_place) => {
    #[inline]
    fn set_inline(&mut self, value: [L; N], _: Token) {
      *self.borrow_mut() = value;
    }
  };
  (@set_inline shared) => {
    #[inline]
    fn set_inline(&mut self, value: [L; N], _: Token) {
      *self = Self::new(value);
    }
  };
  (@mut_impls in_place, $pointer:ident, [$cfg:meta]) => {
    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<L: ArrayLimb, const N: usize> BytesReprMut for $pointer<[L; N]> where
      [L; N]: ArrayBytesRepr
    {
    }

    impl<L: ArrayLimb, const N: usize> BytesCoreMut for $pointer<[L; N]>
    where
      [L; N]: ArrayBytesRepr,
    {
      #[inline]
      #[track_caller]
      fn set_bit(&mut self, index: u32, value: bool, bits: u32, token: Token) {
        <[L; N] as BytesCoreMut>::set_bit(self.borrow_mut(), index, value, bits, token);
      }
    }

    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, L, const N: usize> FixedBytes<B, $pointer<[L; N]>>
    where
      B: FillsBytes<$pointer<[L; N]>>,
      L: ArrayLimb,
      [L; N]: ArrayBytesRepr,
    {
      /// Mutably borrows the underlying MSB-first word array on the heap when `Bits` fills the
      /// storage completely.
      #[must_use]
      #[inline]
      pub fn as_words_mut(&mut self) -> &mut [L; N] {
        self.repr.borrow_mut()
      }
    }

    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, const N: usize> FixedBytes<B, $pointer<[u8; N]>>
    where
      B: FillsBytes<$pointer<[u8; N]>>,
    {
      /// Mutably borrows the underlying big-endian byte array on the heap when `Bits` fills the
      /// storage completely.
      #[must_use]
      #[inline]
      pub fn as_bytes_mut(&mut self) -> &mut [u8; N] {
        self.repr.borrow_mut()
      }

      /// Mutably borrows the [`BYTES`](Self::BYTES) canonical big-endian wire bytes on the heap
      /// when `Bits` fills the storage completely.
      #[must_use]
      #[inline]
      pub fn as_mut_slice(&mut self) -> &mut [u8] {
        let raw: &mut [u8; N] = self.repr.borrow_mut();
        &mut raw[..]
      }
    }
  };
  (@mut_impls shared, $pointer:ident, [$cfg:meta]) => {};
}

#[cfg(any(feature = "std", feature = "alloc"))]
heap_bytes_storage!(
  Box,
  boxed_zero,
  in_place,
  [any(feature = "std", feature = "alloc")]
);

#[cfg(any(feature = "std", feature = "alloc"))]
heap_bytes_storage!(
  Rc,
  rc_zero,
  shared,
  [any(feature = "std", feature = "alloc")]
);

#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
heap_bytes_storage!(
  Arc,
  arc_zero,
  shared,
  [all(
    any(feature = "std", feature = "alloc"),
    target_has_atomic = "ptr"
  )]
);

#[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
heap_bytes_storage!(
  TriompheArc,
  triomphe_zero,
  shared,
  [all(feature = "triomphe", target_has_atomic = "ptr")]
);
