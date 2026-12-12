//! Heap-storage inherent methods and pointer conversions for [`FixedHash`]: `Box<[L; N]>`,
//! `Rc<[L; N]>`, and `Arc<[L; N]>` under the `std` or `alloc` feature, and `triomphe::Arc<[L; N]>`
//! under the `triomphe` feature on targets with atomic pointers.

#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
use std::sync::Arc;
#[cfg(any(feature = "std", feature = "alloc"))]
use std::{boxed::Box, rc::Rc};

#[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
use triomphe::Arc as TriompheArc;

use super::FixedHash;
use crate::{
  FillsBytes, FitsBytes, FixedBytes, ParseBytesError,
  bytes::heap::ArrayBytesRepr,
  width::{ArrayLimb, LimbArray, WholeBytes},
};

macro_rules! heap_hash_storage {
  ($pointer:ident, $kind:ident, [$cfg:meta]) => {
    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, L, const N: usize> FixedHash<B, $pointer<[L; N]>>
    where
      B: FitsBytes<$pointer<[L; N]>>,
      L: ArrayLimb,
      [L; N]: ArrayBytesRepr,
    {
      /// Returns an all-zero hash allocated on the heap.
      #[must_use]
      #[inline]
      pub fn zero() -> Self {
        Self::from_fixed_bytes(FixedBytes::<B, $pointer<[L; N]>>::zero())
      }

      /// Returns `true` if every bit is zero.
      #[must_use]
      #[inline]
      pub fn is_zero(&self) -> bool {
        self.bytes.is_zero()
      }

      /// Returns `None` if every bit is zero, or `Some(self)` otherwise.
      #[must_use]
      #[inline]
      pub fn into_option(self) -> Option<Self> {
        self.bytes.into_option().map(Self::from_fixed_bytes)
      }

      /// Returns `true` if `self` and `other` have identical bits, comparing every word in
      /// constant time without short-circuiting.
      #[must_use]
      #[inline]
      pub fn ct_eq(&self, other: &Self) -> bool {
        self.bytes.ct_eq(&other.bytes)
      }

      /// Returns the Kademlia XOR distance `self ^ other`.
      #[must_use]
      #[inline]
      pub fn xor_distance(&self, other: &Self) -> Self {
        self ^ other
      }

      /// Fills every active byte with `byte` at whole-byte widths.
      #[must_use]
      #[inline]
      pub fn repeat_byte(byte: u8) -> Self
      where
        B: WholeBytes,
      {
        Self::from_fixed_bytes(FixedBytes::<B, $pointer<[L; N]>>::repeat_byte(byte))
      }

      /// Returns the [`BYTES`](Self::BYTES) canonical big-endian wire bytes as a fixed-size array
      /// (up to 8192 bits).
      #[must_use]
      #[inline]
      pub fn to_be_bytes<const M: usize>(&self) -> [u8; M]
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        self.bytes.to_be_bytes()
      }

      /// Constructs a hash from its [`BYTES`](Self::BYTES) big-endian wire bytes, returning
      /// `None` without allocating if any bit at or above `Bits` is non-zero.
      #[must_use]
      #[inline]
      pub fn checked_from_be_bytes<const M: usize>(bytes: [u8; M]) -> Option<Self>
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        FixedBytes::<B, $pointer<[L; N]>>::checked_from_be_bytes(bytes)
          .map(Self::from_fixed_bytes)
      }

      /// Constructs a hash from its [`BYTES`](Self::BYTES) big-endian wire bytes at whole-byte
      /// widths.
      #[must_use]
      #[inline]
      pub fn from_be_bytes<const M: usize>(bytes: [u8; M]) -> Self
      where
        B: WholeBytes,
        u8: LimbArray<B, Array = [u8; M]>,
      {
        Self::from_fixed_bytes(FixedBytes::<B, $pointer<[L; N]>>::from_be_bytes(bytes))
      }

      /// Parses an optional `0x` or `0X` prefix followed by exact `2 * BYTES` ASCII hexadecimal
      /// digits, returning an error without allocating on invalid input.
      #[inline]
      pub fn try_from_hex_str(s: &str) -> Result<Self, ParseBytesError> {
        FixedBytes::<B, $pointer<[L; N]>>::try_from_hex_str(s).map(Self::from_fixed_bytes)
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
        Self::from_fixed_bytes(FixedBytes::<B, $pointer<[L; N]>>::from_hex_str(s))
      }

      /// Borrows the underlying MSB-first word array on the heap.
      #[must_use]
      #[inline]
      pub fn as_words(&self) -> &[L; N] {
        self.bytes.as_words()
      }
    }

    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, const N: usize> FixedHash<B, $pointer<[u8; N]>>
    where
      B: FitsBytes<$pointer<[u8; N]>>,
    {
      /// Borrows the underlying big-endian byte array on the heap.
      #[must_use]
      #[inline]
      pub fn as_bytes(&self) -> &[u8; N] {
        self.bytes.as_bytes()
      }

      /// Borrows the [`BYTES`](Self::BYTES) canonical big-endian wire bytes on the heap.
      #[must_use]
      #[inline]
      pub fn as_slice(&self) -> &[u8] {
        self.bytes.as_slice()
      }
    }

    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, L, const N: usize> From<FixedHash<B, $pointer<[L; N]>>> for $pointer<[L; N]> {
      /// Moves out the underlying heap pointer without copying.
      #[inline]
      fn from(value: FixedHash<B, $pointer<[L; N]>>) -> Self {
        value.bytes.into()
      }
    }

    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, L, const N: usize> From<$pointer<[L; N]>> for FixedHash<B, $pointer<[L; N]>>
    where
      B: FillsBytes<$pointer<[L; N]>>,
      L: ArrayLimb,
      [L; N]: ArrayBytesRepr,
    {
      /// Wraps an existing heap pointer whose width fills the array without copying.
      #[inline]
      fn from(words: $pointer<[L; N]>) -> Self {
        Self::from_fixed_bytes(FixedBytes::from(words))
      }
    }

    heap_hash_storage!(@mut_impls $kind, $pointer, [$cfg]);
  };
  (@mut_impls in_place, $pointer:ident, [$cfg:meta]) => {
    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, L, const N: usize> FixedHash<B, $pointer<[L; N]>>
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
        self.bytes.as_words_mut()
      }
    }

    #[cfg_attr(docsrs, doc(cfg($cfg)))]
    impl<B, const N: usize> FixedHash<B, $pointer<[u8; N]>>
    where
      B: FillsBytes<$pointer<[u8; N]>>,
    {
      /// Mutably borrows the underlying big-endian byte array on the heap when `Bits` fills the
      /// storage completely.
      #[must_use]
      #[inline]
      pub fn as_bytes_mut(&mut self) -> &mut [u8; N] {
        self.bytes.as_bytes_mut()
      }

      /// Mutably borrows the [`BYTES`](Self::BYTES) canonical big-endian wire bytes on the heap
      /// when `Bits` fills the storage completely.
      #[must_use]
      #[inline]
      pub fn as_mut_slice(&mut self) -> &mut [u8] {
        self.bytes.as_mut_slice()
      }
    }
  };
  (@mut_impls shared, $pointer:ident, [$cfg:meta]) => {};
}

#[cfg(any(feature = "std", feature = "alloc"))]
heap_hash_storage!(Box, in_place, [any(feature = "std", feature = "alloc")]);

#[cfg(any(feature = "std", feature = "alloc"))]
heap_hash_storage!(Rc, shared, [any(feature = "std", feature = "alloc")]);

#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
heap_hash_storage!(
  Arc,
  shared,
  [all(
    any(feature = "std", feature = "alloc"),
    target_has_atomic = "ptr"
  )]
);

#[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
heap_hash_storage!(
  TriompheArc,
  shared,
  [all(feature = "triomphe", target_has_atomic = "ptr")]
);
