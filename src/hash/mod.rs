//! Fixed-width cryptographic hashes and identifiers [`FixedHash<Bits, Repr>`](FixedHash) and
//! explicit abbreviated formatting ([`Abbr`]).
//!
//! [`FixedHash`] is a `#[repr(transparent)]` strong-typed wrapper over
//! [`FixedBytes<Bits, Repr>`](FixedBytes) for digests, addresses, public keys, signatures, and
//! Kademlia DHT node identifiers. It shares [`FixedBytes`]'s optimal default inline storage
//! ([`ByteWidth`]), selectable native/array/heap storages ([`BytesRepr`]), canonical zero high-bit
//! invariant, storage-independent big-endian `Ord`/`Hash`, lossless `0x` fixed-width hexadecimal
//! formatting, and strict `FromStr` parsing, while adding Kademlia helpers (`xor_distance`,
//! `common_prefix_len`), constant-time equality (`ct_eq`), `into_option`, `const fn
//! try_from_hex_str` / `from_hex_str`, compile-time [`h!`](crate::h) literals, and zero-allocation
//! `.abbr()` / `.abbr_bytes::<HEAD, TAIL>()` formatting.

use core::{
  borrow::{Borrow, BorrowMut},
  cmp::Ordering,
  fmt,
  hash::{Hash, Hasher},
  ops::{Add, Deref, DerefMut, Sub},
  str::FromStr,
};

use typenum::{Diff, Sum};

pub use abbr::Abbr;

use crate::{
  BitWidth, ByteWidth, ByteWidthOf, BytesRepr, BytesReprMut, ConstFixedByteSeq, FillsBytes,
  FitsBytes, FixedBits, FixedByteSeq, FixedBytes, InlineBytesRepr, ParseBytesError,
  TryFromSliceError, Uint,
  bytes::repr::BytesCore,
  layout::Token,
  width::{LimbArray, WholeBytes},
};

mod abbr;
#[cfg(any(
  feature = "std",
  feature = "alloc",
  all(feature = "triomphe", target_has_atomic = "ptr")
))]
mod heap;
mod ops;

#[cfg(test)]
mod tests;

/// A fixed-width cryptographic hash, digest, or identifier of `Bits` bits, stored in `Repr`.
///
/// `FixedHash<Bits, Repr>` is `#[repr(transparent)]` over [`FixedBytes<Bits, Repr>`](FixedBytes)
/// with zero trait bounds on the struct definition. Without an explicit `Repr`, [`ByteWidth`]
/// chooses the optimal zero-padding inline storage for `0..=65536` bits:
///
/// - `0` bits: `[u8; 0]` (zero-sized, `align = 1`);
/// - `1..=128` bits: the smallest unsigned native register (`u8`, `u16`, `u32`, `u64`, `u128`);
/// - `> 128` bits and a multiple of 64 (such as [`H256`](crate::H256) and [`H512`](crate::H512)):
///   `[u64; Bits / 64]` (MSB-first words, zero padding);
/// - `129..=8192` bits and not a multiple of 64 (such as [`H160`](crate::H160),
///   [`H264`](crate::H264), and [`H520`](crate::H520)): `[u8; ceil(Bits / 8)]` (`align = 1`, zero
///   padding, direct `&[u8; N]` access);
/// - `8193..=65536` bits and not a multiple of 64: `[u64; ceil(Bits / 64)]`.
///
/// ```
/// use numo::{H160, H256, HashBytes, h};
///
/// const ZERO_ADDR: H160 = h!("0x0000000000000000000000000000000000000000");
/// const VITALIK: HashBytes<20> = h!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
///
/// assert_eq!(ZERO_ADDR.into_option(), None);
/// assert_eq!(VITALIK.into_option(), Some(VITALIK));
/// assert!(VITALIK.ct_eq(&VITALIK));
/// assert_eq!(VITALIK.abbr().to_string(), "0xd8da6bf2..7aa96045");
/// assert_eq!(VITALIK.to_string(), "0xd8da6bf26964af9d7eed9e03e53415d37aa96045");
///
/// let a: H256 = h!("0x8000000000000000000000000000000000000000000000000000000000000000");
/// let b: H256 = h!("0x8800000000000000000000000000000000000000000000000000000000000000");
/// assert_eq!(a.common_prefix_len(&b), 4);
/// assert_eq!(a.xor_distance(&b), a ^ b);
/// ```
#[repr(transparent)]
pub struct FixedHash<Bits, Repr = <Bits as ByteWidth>::Repr> {
  pub(crate) bytes: FixedBytes<Bits, Repr>,
}

/// [`FixedHash`] of `N` bytes (`8 * N` bits), using the optimal default storage (`Repr`) by
/// default.
///
/// `HashBytes<20>` is identical to [`H160`](crate::H160) (`FixedHash<U160, [u8; 20]>`) and
/// `HashBytes<32>` is identical to [`H256`](crate::H256) (`FixedHash<U256, [u64; 4]>`).
pub type HashBytes<const N: usize, Repr = <ByteWidthOf<N> as ByteWidth>::Repr> =
  FixedHash<ByteWidthOf<N>, Repr>;

/// [`FixedHash`] of `N` bytes explicitly pinned to wire-aligned `[u8; N]` storage.
pub type HashBytesArray<const N: usize> = FixedHash<ByteWidthOf<N>, [u8; N]>;

impl<B, R> FixedHash<B, R> {
  /// Wraps a [`FixedBytes<B, R>`](FixedBytes) as a `FixedHash` of the same width and storage.
  #[must_use]
  #[inline(always)]
  pub const fn from_fixed_bytes(bytes: FixedBytes<B, R>) -> Self {
    Self { bytes }
  }

  /// Borrows the underlying [`FixedBytes<B, R>`](FixedBytes).
  #[must_use]
  #[inline(always)]
  pub const fn as_fixed_bytes(&self) -> &FixedBytes<B, R> {
    &self.bytes
  }

  /// Mutably borrows the underlying [`FixedBytes<B, R>`](FixedBytes).
  #[must_use]
  #[inline(always)]
  pub const fn as_fixed_bytes_mut(&mut self) -> &mut FixedBytes<B, R> {
    &mut self.bytes
  }

  /// Unwraps `self` and returns the underlying [`FixedBytes<B, R>`](FixedBytes).
  ///
  /// On an inline `Copy` storage in a `const` context, dereference
  /// [`as_fixed_bytes`](Self::as_fixed_bytes) (`*hash.as_fixed_bytes()`).
  #[must_use]
  #[inline(always)]
  pub fn into_fixed_bytes(self) -> FixedBytes<B, R> {
    self.bytes
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> FixedHash<B, R> {
  /// The number of active bits, `Bits`.
  pub const BITS: u32 = FixedBytes::<B, R>::BITS;

  /// The number of canonical wire bytes, `ceil(Bits / 8)`.
  pub const BYTES: usize = FixedBytes::<B, R>::BYTES;

  /// Copies the [`BYTES`](Self::BYTES) canonical big-endian wire bytes into `dst`.
  ///
  /// # Panics
  ///
  /// Panics if `dst.len() != Self::BYTES`, leaving `dst` unchanged.
  #[inline]
  #[track_caller]
  pub fn copy_be_bytes_to(&self, dst: &mut [u8]) {
    self.bytes.copy_be_bytes_to(dst);
  }

  /// Copies the [`BYTES`](Self::BYTES) canonical big-endian wire bytes into `dst`, returning
  /// [`TryFromSliceError::Length`] without modifying `dst` if `dst.len() != Self::BYTES`.
  #[inline]
  pub fn try_copy_be_bytes_to(&self, dst: &mut [u8]) -> Result<(), TryFromSliceError> {
    self.bytes.try_copy_be_bytes_to(dst)
  }

  /// Constructs a hash from an exact-length big-endian wire byte slice.
  ///
  /// # Errors
  ///
  /// Returns [`TryFromSliceError::Length`] if `slice.len() != Self::BYTES`, or
  /// [`TryFromSliceError::Overflow`] if any bit above `Bits` is non-zero. On error, heap
  /// storages perform zero allocations.
  #[inline]
  pub fn try_from_slice(slice: &[u8]) -> Result<Self, TryFromSliceError> {
    FixedBytes::try_from_slice(slice).map(Self::from_fixed_bytes)
  }

  /// Left-pads `slice` with leading zero bytes to [`BYTES`](Self::BYTES) bytes at whole-byte
  /// widths, placing `slice` at the least-significant end.
  ///
  /// Returns `None` without allocating if `slice.len() > Self::BYTES`.
  #[must_use]
  #[inline]
  pub fn left_padding_from(slice: &[u8]) -> Option<Self>
  where
    B: WholeBytes,
  {
    FixedBytes::left_padding_from(slice).map(Self::from_fixed_bytes)
  }

  /// Right-pads `slice` with trailing zero bytes to [`BYTES`](Self::BYTES) bytes at whole-byte
  /// widths, placing `slice` at the most-significant end.
  ///
  /// Returns `None` without allocating if `slice.len() > Self::BYTES`.
  #[must_use]
  #[inline]
  pub fn right_padding_from(slice: &[u8]) -> Option<Self>
  where
    B: WholeBytes,
  {
    FixedBytes::right_padding_from(slice).map(Self::from_fixed_bytes)
  }

  /// Returns the [`BYTES`](Self::BYTES) canonical big-endian wire bytes in a newly allocated
  /// `Vec<u8>` (allocating nothing when `BYTES == 0`).
  #[cfg(any(feature = "std", feature = "alloc"))]
  #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
  #[must_use]
  #[inline]
  pub fn to_vec(&self) -> std::vec::Vec<u8> {
    self.bytes.to_vec()
  }

  /// Concatenates `self` (most-significant bytes) with `tail` (least-significant bytes) at
  /// whole-byte widths, returning `FixedHash<Sum<B, B2>>` in its optimal default storage.
  #[must_use]
  #[inline]
  pub fn concat<B2, R2>(&self, tail: &FixedHash<B2, R2>) -> FixedHash<Sum<B, B2>>
  where
    B: WholeBytes + Add<B2>,
    B2: WholeBytes + FitsBytes<R2>,
    R2: BytesRepr,
    Sum<B, B2>: ByteWidth + WholeBytes,
  {
    FixedHash::from_fixed_bytes(self.bytes.concat(&tail.bytes))
  }

  /// Splits `self` at whole-byte widths into a most-significant prefix `FixedHash<B1>` and a
  /// least-significant suffix `FixedHash<B2>` where `B1 + B2 == Bits`.
  #[must_use]
  #[inline]
  pub fn split<B1, B2>(&self) -> (FixedHash<B1>, FixedHash<B2>)
  where
    B: WholeBytes,
    B1: ByteWidth + WholeBytes + Add<B2, Output = B>,
    B2: ByteWidth + WholeBytes,
  {
    let (head, tail) = self.bytes.split();
    (
      FixedHash::from_fixed_bytes(head),
      FixedHash::from_fixed_bytes(tail),
    )
  }

  /// Splits `self` at whole-byte bit offset `B1`, returning `(FixedHash<B1>, FixedHash<Diff<B,
  /// B1>>)` in their optimal default storages.
  #[must_use]
  #[inline]
  pub fn split_at<B1>(&self) -> (FixedHash<B1>, FixedHash<Diff<B, B1>>)
  where
    B: WholeBytes + Sub<B1>,
    B1: ByteWidth + WholeBytes,
    Diff<B, B1>: ByteWidth + WholeBytes,
  {
    let (head, tail) = self.bytes.split_at();
    (
      FixedHash::from_fixed_bytes(head),
      FixedHash::from_fixed_bytes(tail),
    )
  }

  /// Interprets the big-endian wire bytes of `self` as an unsigned integer [`Uint<B>`](Uint).
  #[must_use]
  #[inline]
  pub fn to_uint_be(&self) -> Uint<B>
  where
    B: BitWidth,
  {
    self.bytes.to_uint_be()
  }

  /// Constructs a `FixedHash` from the big-endian byte value of `uint`.
  #[must_use]
  #[inline]
  pub fn from_uint_be(uint: Uint<B>) -> Self
  where
    B: BitWidth,
  {
    Self::from_fixed_bytes(FixedBytes::from_uint_be(uint))
  }

  /// Interprets the big-endian wire bytes of `self` as a [`FixedBits<B>`](FixedBits).
  #[must_use]
  #[inline]
  pub fn to_fixed_bits_be(&self) -> FixedBits<B>
  where
    B: BitWidth,
  {
    self.bytes.to_fixed_bits_be()
  }

  /// Constructs a `FixedHash` from the big-endian byte value of `bits`.
  #[must_use]
  #[inline]
  pub fn from_fixed_bits_be(bits: FixedBits<B>) -> Self
  where
    B: BitWidth,
  {
    Self::from_fixed_bytes(FixedBytes::from_fixed_bits_be(bits))
  }

  /// Returns canonical big-endian wire byte `index` (`0` is the most significant byte).
  ///
  /// # Panics
  ///
  /// Panics if `index >= Self::BYTES`, reporting the caller.
  #[must_use]
  #[inline]
  #[track_caller]
  pub fn byte(&self, index: usize) -> u8 {
    self.bytes.byte(index)
  }

  /// Returns the bit at `index` (`0` is least significant, `Bits - 1` is most significant), or
  /// `false` if `index >= Bits`.
  #[must_use]
  #[inline]
  pub fn bit(&self, index: u32) -> bool {
    self.bytes.bit(index)
  }

  /// Returns the number of one bits in `self`.
  #[must_use]
  #[inline]
  pub fn count_ones(&self) -> u32 {
    self.bytes.count_ones()
  }

  /// Returns the number of zero bits in the `Bits` active bits of `self`.
  #[must_use]
  #[inline]
  pub fn count_zeros(&self) -> u32 {
    self.bytes.count_zeros()
  }

  /// Returns the number of leading zero bits from the MSB (`Bits - 1`) down, or `Bits` when
  /// `self` is all zeros.
  #[must_use]
  #[inline]
  pub fn leading_zeros(&self) -> u32 {
    self.bytes.leading_zeros()
  }

  /// Returns the number of trailing zero bits from the LSB (`0`) up, or `Bits` when `self` is
  /// all zeros.
  #[must_use]
  #[inline]
  pub fn trailing_zeros(&self) -> u32 {
    self.bytes.trailing_zeros()
  }

  /// Returns the number of leading one bits from the MSB (`Bits - 1`) down.
  #[must_use]
  #[inline]
  pub fn leading_ones(&self) -> u32 {
    self.bytes.leading_ones()
  }

  /// Returns the number of trailing one bits from the LSB (`0`) up.
  #[must_use]
  #[inline]
  pub fn trailing_ones(&self) -> u32 {
    self.bytes.trailing_ones()
  }

  /// Returns the index (`0..Bits`) of the most significant one bit, or `None` if `self` is zero.
  #[must_use]
  #[inline]
  pub fn highest_one(&self) -> Option<u32> {
    self.bytes.highest_one()
  }

  /// Returns the index (`0..Bits`) of the least significant one bit, or `None` if `self` is zero.
  #[must_use]
  #[inline]
  pub fn lowest_one(&self) -> Option<u32> {
    self.bytes.lowest_one()
  }

  /// Reverses the order of the `Bits` active bits of `self`.
  #[must_use]
  #[inline]
  pub fn reverse_bits(&self) -> Self {
    Self::from_fixed_bytes(self.bytes.reverse_bits())
  }

  /// Rotates the `Bits` active bits of `self` left (toward MSB) by `n` places modulo `Bits`.
  #[must_use]
  #[inline]
  pub fn rotate_left(&self, n: u32) -> Self {
    Self::from_fixed_bytes(self.bytes.rotate_left(n))
  }

  /// Rotates the `Bits` active bits of `self` right (toward LSB) by `n` places modulo `Bits`.
  #[must_use]
  #[inline]
  pub fn rotate_right(&self, n: u32) -> Self {
    Self::from_fixed_bytes(self.bytes.rotate_right(n))
  }

  /// Reverses the order of the [`BYTES`](Self::BYTES) bytes of `self` at whole-byte widths.
  #[must_use]
  #[inline]
  pub fn swap_bytes(&self) -> Self
  where
    B: WholeBytes,
  {
    Self::from_fixed_bytes(self.bytes.swap_bytes())
  }

  /// Returns the number of matching leading bits from the MSB down
  /// (`(self ^ other).leading_zeros()`, in `0..=Self::BITS`), suitable for Kademlia k-bucket
  /// routing without heap allocation.
  #[must_use]
  #[inline]
  pub fn common_prefix_len(&self, other: &Self) -> u32 {
    self
      .bytes
      .repr
      .inline(Token::new())
      .xor(other.bytes.repr.inline(Token::new()), Token::new())
      .leading_zeros_bits(Self::BITS, Token::new())
  }

  /// Returns a zero-allocation abbreviated formatter showing the first 4 bytes and last 4 bytes
  /// (`0x12345678..abcdef01`) when `BYTES > 8`, or the full `0x...` hex representation when
  /// `BYTES <= 8`.
  #[must_use]
  #[inline(always)]
  pub const fn abbr(&self) -> Abbr<'_, Self> {
    Abbr::new(self)
  }

  /// Returns a zero-allocation abbreviated formatter showing the first `HEAD` bytes and last
  /// `TAIL` bytes separated by `..` when `BYTES > HEAD + TAIL`, or the full `0x...` hex
  /// representation when `BYTES <= HEAD + TAIL`.
  #[must_use]
  #[inline(always)]
  pub const fn abbr_bytes<const HEAD: usize, const TAIL: usize>(
    &self,
  ) -> Abbr<'_, Self, HEAD, TAIL> {
    Abbr::new(self)
  }
}

impl<B: FitsBytes<R>, R: BytesReprMut> FixedHash<B, R> {
  /// Sets the bit at `index` (`0` = LSB) to `value` in place.
  ///
  /// # Panics
  ///
  /// Panics if `index >= Self::BITS`, reporting the caller.
  #[inline]
  #[track_caller]
  pub fn set_bit(&mut self, index: u32, value: bool) {
    self.bytes.set_bit(index, value);
  }
}

impl<B: FitsBytes<R>, R: InlineBytesRepr> FixedHash<B, R> {
  /// All zero bits.
  pub const ZERO: Self = Self::from_fixed_bytes(FixedBytes::ZERO);
}

macro_rules! native_fixed_hash_const_methods {
  ($($native:ident),+ $(,)?) => {$(
    impl<B: FitsBytes<$native>> FixedHash<B, $native> {
      /// Returns an all-zero hash.
      #[must_use]
      #[inline(always)]
      pub const fn zero() -> Self {
        Self::ZERO
      }

      /// Returns `true` if every bit is zero.
      #[must_use]
      #[inline(always)]
      pub const fn is_zero(&self) -> bool {
        self.bytes.is_zero()
      }

      /// Returns `None` if every bit is zero, or `Some(self)` otherwise.
      #[must_use]
      #[inline(always)]
      pub const fn into_option(self) -> Option<Self> {
        if self.is_zero() { None } else { Some(self) }
      }

      /// Returns `true` if `self` and `other` have identical bits, comparing in constant time
      /// without short-circuiting.
      #[must_use]
      #[inline(always)]
      pub const fn ct_eq(&self, other: &Self) -> bool {
        self.bytes.ct_eq(&other.bytes)
      }

      /// Returns the Kademlia XOR distance `self ^ other`.
      #[must_use]
      #[inline(always)]
      pub const fn xor_distance(&self, other: &Self) -> Self {
        Self::from_fixed_bytes(FixedBytes::wrap(self.bytes.repr ^ other.bytes.repr))
      }

      /// Fills every active byte with `byte` at whole-byte widths.
      #[must_use]
      #[inline]
      pub const fn repeat_byte(byte: u8) -> Self
      where
        B: WholeBytes,
      {
        Self::from_fixed_bytes(FixedBytes::<B, $native>::repeat_byte(byte))
      }

      /// Returns the [`BYTES`](Self::BYTES) canonical big-endian wire bytes as a fixed-size array.
      #[must_use]
      #[inline]
      pub const fn to_be_bytes<const M: usize>(&self) -> [u8; M]
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        self.bytes.to_be_bytes()
      }

      /// Constructs a hash from its [`BYTES`](Self::BYTES) big-endian wire bytes, returning
      /// `None` if any bit at or above `Bits` is non-zero.
      #[must_use]
      #[inline]
      pub const fn checked_from_be_bytes<const M: usize>(bytes: [u8; M]) -> Option<Self>
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        match FixedBytes::<B, $native>::checked_from_be_bytes(bytes) {
          Some(raw) => Some(Self::from_fixed_bytes(raw)),
          None => None,
        }
      }

      /// Constructs a hash from its [`BYTES`](Self::BYTES) big-endian wire bytes at whole-byte
      /// widths.
      #[must_use]
      #[inline]
      pub const fn from_be_bytes<const M: usize>(bytes: [u8; M]) -> Self
      where
        B: WholeBytes,
        u8: LimbArray<B, Array = [u8; M]>,
      {
        Self::from_fixed_bytes(FixedBytes::<B, $native>::from_be_bytes(bytes))
      }

      /// Parses an optional `0x` or `0X` prefix followed by exact `2 * BYTES` ASCII hexadecimal
      /// digits.
      #[inline]
      pub const fn try_from_hex_str(s: &str) -> Result<Self, ParseBytesError> {
        match FixedBytes::<B, $native>::try_from_hex_str(s) {
          Ok(raw) => Ok(Self::from_fixed_bytes(raw)),
          Err(err) => Err(err),
        }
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
      pub const fn from_hex_str(s: &str) -> Self {
        Self::from_fixed_bytes(FixedBytes::<B, $native>::from_hex_str(s))
      }
    }
  )+};
}

native_fixed_hash_const_methods!(u8, u16, u32, u64, u128);

macro_rules! array_fixed_hash_const_methods {
  ($($limb:ident => $mod_name:ident),+ $(,)?) => {$(
    impl<B: FitsBytes<[$limb; N]>, const N: usize> FixedHash<B, [$limb; N]> {
      /// Returns an all-zero hash.
      #[must_use]
      #[inline(always)]
      pub const fn zero() -> Self {
        Self::ZERO
      }

      /// Returns `true` if every bit is zero.
      #[must_use]
      #[inline]
      pub const fn is_zero(&self) -> bool {
        self.bytes.is_zero()
      }

      /// Returns `None` if every bit is zero, or `Some(self)` otherwise.
      #[must_use]
      #[inline]
      pub const fn into_option(self) -> Option<Self> {
        if self.is_zero() { None } else { Some(self) }
      }

      /// Returns `true` if `self` and `other` have identical bits, comparing every word in
      /// constant time without short-circuiting.
      #[must_use]
      #[inline]
      pub const fn ct_eq(&self, other: &Self) -> bool {
        self.bytes.ct_eq(&other.bytes)
      }

      /// Returns the Kademlia XOR distance `self ^ other`.
      #[must_use]
      #[inline]
      pub const fn xor_distance(&self, other: &Self) -> Self {
        Self::from_fixed_bytes(FixedBytes::wrap(
          crate::bytes::repr::$mod_name::xor(&self.bytes.repr, &other.bytes.repr),
        ))
      }

      /// Fills every active byte with `byte` at whole-byte widths.
      #[must_use]
      #[inline]
      pub const fn repeat_byte(byte: u8) -> Self
      where
        B: WholeBytes,
      {
        Self::from_fixed_bytes(FixedBytes::<B, [$limb; N]>::repeat_byte(byte))
      }

      /// Returns the [`BYTES`](Self::BYTES) canonical big-endian wire bytes as a fixed-size array
      /// (up to 8192 bits).
      #[must_use]
      #[inline]
      pub const fn to_be_bytes<const M: usize>(&self) -> [u8; M]
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        self.bytes.to_be_bytes()
      }

      /// Constructs a hash from its [`BYTES`](Self::BYTES) big-endian wire bytes, returning
      /// `None` if any bit at or above `Bits` is non-zero.
      #[must_use]
      #[inline]
      pub const fn checked_from_be_bytes<const M: usize>(bytes: [u8; M]) -> Option<Self>
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        match FixedBytes::<B, [$limb; N]>::checked_from_be_bytes(bytes) {
          Some(raw) => Some(Self::from_fixed_bytes(raw)),
          None => None,
        }
      }

      /// Constructs a hash from its [`BYTES`](Self::BYTES) big-endian wire bytes at whole-byte
      /// widths.
      #[must_use]
      #[inline]
      pub const fn from_be_bytes<const M: usize>(bytes: [u8; M]) -> Self
      where
        B: WholeBytes,
        u8: LimbArray<B, Array = [u8; M]>,
      {
        Self::from_fixed_bytes(FixedBytes::<B, [$limb; N]>::from_be_bytes(bytes))
      }

      /// Parses an optional `0x` or `0X` prefix followed by exact `2 * BYTES` ASCII hexadecimal
      /// digits.
      #[inline]
      pub const fn try_from_hex_str(s: &str) -> Result<Self, ParseBytesError> {
        match FixedBytes::<B, [$limb; N]>::try_from_hex_str(s) {
          Ok(raw) => Ok(Self::from_fixed_bytes(raw)),
          Err(err) => Err(err),
        }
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
      pub const fn from_hex_str(s: &str) -> Self {
        Self::from_fixed_bytes(FixedBytes::<B, [$limb; N]>::from_hex_str(s))
      }

      /// Borrows the underlying MSB-first word array.
      #[must_use]
      #[inline(always)]
      pub const fn as_words(&self) -> &[$limb; N] {
        self.bytes.as_words()
      }
    }

    impl<B: FillsBytes<[$limb; N]>, const N: usize> FixedHash<B, [$limb; N]> {
      /// Mutably borrows the underlying MSB-first word array when `Bits` fills the storage
      /// completely.
      #[must_use]
      #[inline(always)]
      pub const fn as_words_mut(&mut self) -> &mut [$limb; N] {
        self.bytes.as_words_mut()
      }
    }
  )+};
}

array_fixed_hash_const_methods!(
  u8 => array_u8,
  u16 => array_u16,
  u32 => array_u32,
  u64 => array_u64,
  u128 => array_u128,
);

impl<B: FitsBytes<[u8; N]>, const N: usize> FixedHash<B, [u8; N]> {
  /// Borrows the underlying big-endian byte array.
  #[must_use]
  #[inline(always)]
  pub const fn as_bytes(&self) -> &[u8; N] {
    self.bytes.as_bytes()
  }

  /// Borrows the [`BYTES`](Self::BYTES) canonical big-endian wire bytes.
  #[must_use]
  #[inline(always)]
  pub const fn as_slice(&self) -> &[u8] {
    self.bytes.as_slice()
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> FixedHash<B, [u8; N]> {
  /// Mutably borrows the underlying big-endian byte array when `Bits == 8 * N`.
  #[must_use]
  #[inline(always)]
  pub const fn as_bytes_mut(&mut self) -> &mut [u8; N] {
    self.bytes.as_bytes_mut()
  }

  /// Mutably borrows the [`BYTES`](Self::BYTES) canonical big-endian wire bytes when
  /// `Bits == 8 * N`.
  #[must_use]
  #[inline(always)]
  pub const fn as_mut_slice(&mut self) -> &mut [u8] {
    self.bytes.as_mut_slice()
  }
}

impl<B, R: Clone> Clone for FixedHash<B, R> {
  #[inline]
  fn clone(&self) -> Self {
    Self::from_fixed_bytes(self.bytes.clone())
  }

  /// Copies the bytes of `source` into the storage of `self`, reusing a `Box` allocation in place.
  #[inline]
  fn clone_from(&mut self, source: &Self) {
    self.bytes.clone_from(&source.bytes);
  }
}

impl<B, R: Copy> Copy for FixedHash<B, R> {}

impl<B, R: PartialEq> PartialEq for FixedHash<B, R> {
  #[inline]
  fn eq(&self, other: &Self) -> bool {
    self.bytes == other.bytes
  }
}

impl<B, R: Eq> Eq for FixedHash<B, R> {}

impl<B, R: BytesRepr> PartialOrd for FixedHash<B, R> {
  #[inline]
  fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
    Some(self.cmp(other))
  }
}

impl<B, R: BytesRepr> Ord for FixedHash<B, R> {
  /// Compares two hashes in lexicographical big-endian byte order, identically across every
  /// storage.
  #[inline]
  fn cmp(&self, other: &Self) -> Ordering {
    self.bytes.cmp(&other.bytes)
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> Hash for FixedHash<B, R> {
  /// Hashes the canonical [`BYTES`](Self::BYTES) big-endian wire bytes identically to `[u8]` and
  /// `[u8; BYTES]`, independently of the underlying storage.
  #[inline]
  fn hash<H: Hasher>(&self, state: &mut H) {
    self.bytes.hash(state);
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> Default for FixedHash<B, R> {
  /// Returns all zero bits.
  #[inline]
  fn default() -> Self {
    Self::from_fixed_bytes(FixedBytes::default())
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> fmt::Display for FixedHash<B, R> {
  /// Writes `0x` followed by `2 * BYTES` lowercase hexadecimal digits (`0x` at zero bits),
  /// honouring formatter width, fill, and alignment. For abbreviated formatting, call
  /// [`abbr`](Self::abbr) or [`abbr_bytes`](Self::abbr_bytes).
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    fmt::Display::fmt(&self.bytes, f)
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> fmt::Debug for FixedHash<B, R> {
  /// Writes the same full lossless fixed-width hexadecimal text as [`Display`](fmt::Display).
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    fmt::Debug::fmt(&self.bytes, f)
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> fmt::LowerHex for FixedHash<B, R> {
  /// Writes `2 * BYTES` lowercase hexadecimal digits without a prefix, or with `0x` under `#`,
  /// honouring formatter width, fill, and alignment.
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    fmt::LowerHex::fmt(&self.bytes, f)
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> fmt::UpperHex for FixedHash<B, R> {
  /// Writes `2 * BYTES` uppercase hexadecimal digits without a prefix, or with `0x` under `#`,
  /// honouring formatter width, fill, and alignment.
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    fmt::UpperHex::fmt(&self.bytes, f)
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> FromStr for FixedHash<B, R> {
  type Err = ParseBytesError;

  /// Parses `0x` or `0X` followed by exact `2 * BYTES` ASCII hexadecimal digits of either case,
  /// rejecting inputs where any bit at or above `Bits` is non-zero.
  #[inline]
  fn from_str(src: &str) -> Result<Self, Self::Err> {
    FixedBytes::from_str(src).map(Self::from_fixed_bytes)
  }
}

impl<B, R> From<FixedBytes<B, R>> for FixedHash<B, R> {
  #[inline(always)]
  fn from(bytes: FixedBytes<B, R>) -> Self {
    Self::from_fixed_bytes(bytes)
  }
}

impl<B, R> From<FixedHash<B, R>> for FixedBytes<B, R> {
  #[inline(always)]
  fn from(hash: FixedHash<B, R>) -> Self {
    hash.bytes
  }
}

impl<B, R> AsRef<FixedBytes<B, R>> for FixedHash<B, R> {
  #[inline(always)]
  fn as_ref(&self) -> &FixedBytes<B, R> {
    &self.bytes
  }
}

impl<B, R> AsMut<FixedBytes<B, R>> for FixedHash<B, R> {
  #[inline(always)]
  fn as_mut(&mut self) -> &mut FixedBytes<B, R> {
    &mut self.bytes
  }
}

impl<B, R> Borrow<FixedBytes<B, R>> for FixedHash<B, R> {
  #[inline(always)]
  fn borrow(&self) -> &FixedBytes<B, R> {
    &self.bytes
  }
}

impl<B, R> BorrowMut<FixedBytes<B, R>> for FixedHash<B, R> {
  #[inline(always)]
  fn borrow_mut(&mut self) -> &mut FixedBytes<B, R> {
    &mut self.bytes
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> TryFrom<&[u8]> for FixedHash<B, R> {
  type Error = TryFromSliceError;

  #[inline]
  fn try_from(slice: &[u8]) -> Result<Self, Self::Error> {
    Self::try_from_slice(slice)
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> TryFrom<&mut [u8]> for FixedHash<B, R> {
  type Error = TryFromSliceError;

  #[inline]
  fn try_from(slice: &mut [u8]) -> Result<Self, Self::Error> {
    Self::try_from_slice(slice)
  }
}

#[cfg(any(feature = "std", feature = "alloc"))]
#[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
impl<B: FitsBytes<R>, R: BytesRepr> From<FixedHash<B, R>> for std::vec::Vec<u8> {
  #[inline]
  fn from(value: FixedHash<B, R>) -> Self {
    value.to_vec()
  }
}

impl<B: FitsBytes<[u8; N]>, const N: usize> AsRef<[u8; N]> for FixedHash<B, [u8; N]> {
  #[inline(always)]
  fn as_ref(&self) -> &[u8; N] {
    self.bytes.as_ref()
  }
}

impl<B: FitsBytes<[u8; N]>, const N: usize> AsRef<[u8]> for FixedHash<B, [u8; N]> {
  #[inline(always)]
  fn as_ref(&self) -> &[u8] {
    self.bytes.as_ref()
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> Deref for FixedHash<B, [u8; N]> {
  type Target = [u8; N];

  #[inline(always)]
  fn deref(&self) -> &[u8; N] {
    self.bytes.deref()
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> DerefMut for FixedHash<B, [u8; N]> {
  #[inline(always)]
  fn deref_mut(&mut self) -> &mut [u8; N] {
    self.bytes.deref_mut()
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> AsMut<[u8; N]> for FixedHash<B, [u8; N]> {
  #[inline(always)]
  fn as_mut(&mut self) -> &mut [u8; N] {
    self.bytes.as_mut()
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> AsMut<[u8]> for FixedHash<B, [u8; N]> {
  #[inline(always)]
  fn as_mut(&mut self) -> &mut [u8] {
    self.bytes.as_mut()
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> Borrow<[u8; N]> for FixedHash<B, [u8; N]> {
  #[inline(always)]
  fn borrow(&self) -> &[u8; N] {
    self.bytes.borrow()
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> Borrow<[u8]> for FixedHash<B, [u8; N]> {
  #[inline(always)]
  fn borrow(&self) -> &[u8] {
    self.bytes.borrow()
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> BorrowMut<[u8; N]> for FixedHash<B, [u8; N]> {
  #[inline(always)]
  fn borrow_mut(&mut self) -> &mut [u8; N] {
    self.bytes.borrow_mut()
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> BorrowMut<[u8]> for FixedHash<B, [u8; N]> {
  #[inline(always)]
  fn borrow_mut(&mut self) -> &mut [u8] {
    self.bytes.borrow_mut()
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> From<[u8; N]> for FixedHash<B, [u8; N]> {
  #[inline(always)]
  fn from(bytes: [u8; N]) -> Self {
    Self::from_fixed_bytes(FixedBytes::from(bytes))
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> From<FixedHash<B, [u8; N]>> for [u8; N] {
  #[inline(always)]
  fn from(value: FixedHash<B, [u8; N]>) -> Self {
    value.bytes.into()
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> FixedByteSeq for FixedHash<B, R> {
  type Bits = B;
  type Repr = R;

  const BITS: u32 = Self::BITS;
  const BYTES: usize = Self::BYTES;

  #[inline]
  fn zero() -> Self {
    Self::from_fixed_bytes(<FixedBytes<B, R> as FixedByteSeq>::zero())
  }

  #[inline]
  fn is_zero(&self) -> bool {
    <FixedBytes<B, R> as FixedByteSeq>::is_zero(&self.bytes)
  }

  #[inline]
  fn into_option(self) -> Option<Self> {
    <FixedBytes<B, R> as FixedByteSeq>::into_option(self.bytes).map(Self::from_fixed_bytes)
  }

  #[inline]
  fn ct_eq(&self, other: &Self) -> bool {
    <FixedBytes<B, R> as FixedByteSeq>::ct_eq(&self.bytes, &other.bytes)
  }

  #[inline]
  fn try_from_hex_str(s: &str) -> Result<Self, ParseBytesError> {
    <FixedBytes<B, R> as FixedByteSeq>::try_from_hex_str(s).map(Self::from_fixed_bytes)
  }

  #[inline]
  #[track_caller]
  fn from_hex_str(s: &str) -> Self {
    Self::from_fixed_bytes(<FixedBytes<B, R> as FixedByteSeq>::from_hex_str(s))
  }

  #[inline]
  fn repeat_byte(byte: u8) -> Self
  where
    B: WholeBytes,
  {
    Self::from_fixed_bytes(<FixedBytes<B, R> as FixedByteSeq>::repeat_byte(byte))
  }

  #[inline]
  fn to_be_bytes<const M: usize>(&self) -> [u8; M]
  where
    u8: LimbArray<B, Array = [u8; M]>,
  {
    <FixedBytes<B, R> as FixedByteSeq>::to_be_bytes(&self.bytes)
  }

  #[inline]
  fn checked_from_be_bytes<const M: usize>(bytes: [u8; M]) -> Option<Self>
  where
    u8: LimbArray<B, Array = [u8; M]>,
  {
    <FixedBytes<B, R> as FixedByteSeq>::checked_from_be_bytes(bytes).map(Self::from_fixed_bytes)
  }

  #[inline]
  fn from_be_bytes<const M: usize>(bytes: [u8; M]) -> Self
  where
    B: WholeBytes,
    u8: LimbArray<B, Array = [u8; M]>,
  {
    Self::from_fixed_bytes(<FixedBytes<B, R> as FixedByteSeq>::from_be_bytes(bytes))
  }

  #[inline]
  #[track_caller]
  fn copy_be_bytes_to(&self, dst: &mut [u8]) {
    FixedHash::copy_be_bytes_to(self, dst);
  }

  #[inline]
  fn try_copy_be_bytes_to(&self, dst: &mut [u8]) -> Result<(), TryFromSliceError> {
    FixedHash::try_copy_be_bytes_to(self, dst)
  }

  #[inline]
  fn try_from_slice(slice: &[u8]) -> Result<Self, TryFromSliceError> {
    FixedHash::try_from_slice(slice)
  }

  #[inline]
  fn bit(&self, index: u32) -> bool {
    FixedHash::bit(self, index)
  }

  #[inline]
  fn count_ones(&self) -> u32 {
    FixedHash::count_ones(self)
  }

  #[inline]
  fn count_zeros(&self) -> u32 {
    FixedHash::count_zeros(self)
  }

  #[inline]
  fn leading_zeros(&self) -> u32 {
    FixedHash::leading_zeros(self)
  }

  #[inline]
  fn trailing_zeros(&self) -> u32 {
    FixedHash::trailing_zeros(self)
  }

  #[cfg(any(feature = "std", feature = "alloc"))]
  #[inline]
  fn to_vec(&self) -> std::vec::Vec<u8> {
    FixedHash::to_vec(self)
  }
}

impl<B: FitsBytes<R>, R: InlineBytesRepr> ConstFixedByteSeq for FixedHash<B, R> {
  const ZERO: Self = Self::ZERO;
}
