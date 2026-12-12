//! Fixed-width big-endian byte sequences [`FixedBytes<Bits, Repr>`](FixedBytes).
//!
//! [`FixedBytes`] models big-endian wire-ordered binary data of arbitrary type-level bit width
//! `Bits` (`0..=65536` with the default storage from [`ByteWidth`], or any width `< 2^32` with an
//! explicit storage `Repr` satisfying [`FitsBytes`]). It selects the fastest zero-padding default
//! inline storage for each width — native unsigned registers for `1..=128` bits,
//! `[u64; Bits / 64]` for 64-bit multiples above 128 bits, and wire-order `[u8; ceil(Bits / 8)]`
//! (`align = 1`) for non-64-bit multiples up to 8192 bits — and supports selectable native, array,
//! and heap (`Box`, `Rc`, `Arc`, `triomphe::Arc`) storages.

use core::{
  borrow::{Borrow, BorrowMut},
  cmp::Ordering,
  fmt,
  hash::{Hash, Hasher},
  marker::PhantomData,
  ops::{
    Add, BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Deref, DerefMut, Not, Shl,
    ShlAssign, Shr, ShrAssign, Sub,
  },
  str::FromStr,
};

use typenum::{Diff, Sum, Unsigned};

pub use error::{ParseBytesError, TryFromSliceError};
pub use literal::{BytesLiteral, HashLiteral};
pub use repr::{BytesRepr, BytesReprMut, InlineBytesRepr};
pub use width::{
  ByteCount, ByteWidth, ByteWidthOf, FillsBytes, FitsBytes, FixedBytesArray, FixedBytesN,
};

use repr::{BytesCore, byte_index_panic, copy_len_panic, hex_str_panic};
use sealed::SealedByteSeq;

use crate::{
  Abbr, BitWidth, FixedBits, Uint,
  integer::byte_count,
  layout::Token,
  width::{LimbArray, UintCore, WholeBytes},
};

mod error;
mod format;
#[cfg(any(
  feature = "std",
  feature = "alloc",
  all(feature = "triomphe", target_has_atomic = "ptr")
))]
pub(crate) mod heap;
mod literal;
mod ops;
pub(crate) mod repr;
mod width;

#[cfg(test)]
mod tests;

mod sealed {
  use super::FixedBytes;
  use crate::FixedHash;

  /// Seals [`FixedByteSeq`](super::FixedByteSeq) and
  /// [`ConstFixedByteSeq`](super::ConstFixedByteSeq).
  pub trait SealedByteSeq {}

  impl<B, R> SealedByteSeq for FixedBytes<B, R> {}
  impl<B, R> SealedByteSeq for FixedHash<B, R> {}
}

/// A fixed-width big-endian binary sequence of `Bits` bits, stored in `Repr`.
///
/// `FixedBytes<Bits, Repr>` carries zero trait bounds on its struct definition and stores its
/// representation privately behind `#[repr(transparent)]`. Without an explicit `Repr`,
/// [`ByteWidth`] chooses the optimal inline storage for `0..=65536` bits:
///
/// - `0` bits: `[u8; 0]` (zero-sized, `align = 1`);
/// - `1..=128` bits: the smallest unsigned native register (`u8`, `u16`, `u32`, `u64`, `u128`);
/// - `> 128` bits and a multiple of 64: `[u64; Bits / 64]` (MSB-first words, zero padding);
/// - `129..=8192` bits and not a multiple of 64: `[u8; ceil(Bits / 8)]` (wire-order bytes,
///   `align = 1`, zero padding);
/// - `8193..=65536` bits and not a multiple of 64: `[u64; ceil(Bits / 64)]`.
///
/// Any storage `Repr: BytesRepr` with `Bits: FitsBytes<Repr>` can be selected explicitly,
/// including wire-aligned byte arrays (`FixedBytesArray<N>`), word arrays (`[u16; N]` to
/// `[u128; N]`), and heap allocations (`Box<[L; N]>`, `Rc<[L; N]>`, `Arc<[L; N]>`, and
/// `triomphe::Arc<[L; N]>`).
///
/// # Canonical partial-width invariant
///
/// Every bit at bit position `>= Bits` (leading unused storage bytes/words and the top `8 * BYTES
/// - Bits` bits of the most significant byte) is always `0`. Bitwise `!` flips only the `Bits`
/// active bits, `<<` masks shifted-out high bits above `Bits`, and `checked_from_be_bytes`,
/// `try_from_slice`, and `FromStr` reject any input with non-zero bits at or above `Bits`.
///
/// # Ordering, hashing and `Deref`
///
/// Every storage produces identical `Eq`, `Ord` (lexicographical big-endian byte order), `Hash`
/// (matching `[u8]` and `[u8; BYTES]`), and lossless `0x`-prefixed fixed-width hexadecimal
/// `Display` / `Debug` output.
///
/// When `Repr` is `[u8; N]` and `Bits` fills it completely (`Bits: FillsBytes<[u8; N]>`, i.e.,
/// `Bits == 8 * N`), `FixedBytes` implements [`Deref<Target = [u8; N]>`](Deref), [`DerefMut`],
/// [`Borrow<[u8]>`](Borrow), [`Borrow<[u8; N]>`](Borrow), [`BorrowMut<[u8]>`](BorrowMut),
/// [`BorrowMut<[u8; N]>`](BorrowMut), [`AsMut<[u8]>`](AsMut), [`AsMut<[u8; N]>`](AsMut), and
/// bidirectional `From<[u8; N]>`. Gating mutable byte access on [`FillsBytes`] ensures safe code
/// can never set unused high padding bits on partial-byte widths.
///
/// ```
/// use numo::{B32, B160, B256, FixedBytes, FixedBytesN, ParseBytesError, typenum::U12};
///
/// const SEL: B32 = B32::from_be_bytes([0xa9, 0x05, 0x9c, 0xbb]);
/// assert_eq!(SEL.to_string(), "0xa9059cbb");
/// assert_eq!(SEL.to_be_bytes(), [0xa9, 0x05, 0x9c, 0xbb]);
///
/// // `FixedBytesN<20>` is identical to `B160` (`[u8; 20]`, `align = 1`, `Deref<[u8; 20]>`).
/// let addr: FixedBytesN<20> = B160::repeat_byte(0x11);
/// assert_eq!(addr.len(), 20);
/// assert_eq!(addr[0], 0x11);
///
/// // Partial widths reject set bits above `Bits`.
/// let twelve: FixedBytes<U12> = "0x0abc".parse()?;
/// assert_eq!(twelve.to_be_bytes(), [0x0a, 0xbc]);
/// assert_eq!("0x1abc".parse::<FixedBytes<U12>>(), Err(ParseBytesError::Overflow));
///
/// // Concatenation, splitting, and explicit big-endian integer conversion.
/// let word = B256::left_padding_from(&addr[..]).unwrap();
/// assert_eq!(word.to_uint_be().to_be_bytes(), word.to_be_bytes());
/// # Ok::<(), ParseBytesError>(())
/// ```
#[repr(transparent)]
pub struct FixedBytes<Bits, Repr = <Bits as ByteWidth>::Repr> {
  pub(crate) repr: Repr,
  _bits: PhantomData<Bits>,
}

impl<B, R> FixedBytes<B, R> {
  #[inline(always)]
  pub(crate) const fn wrap(repr: R) -> Self {
    Self {
      repr,
      _bits: PhantomData,
    }
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> FixedBytes<B, R> {
  /// The number of active bits, `Bits`.
  pub const BITS: u32 = B::U32;

  /// The number of canonical wire bytes, `ceil(Bits / 8)`.
  pub const BYTES: usize = byte_count(B::U32);

  /// Copies the [`BYTES`](Self::BYTES) canonical big-endian wire bytes into `dst`.
  ///
  /// # Panics
  ///
  /// Panics if `dst.len() != Self::BYTES`, leaving `dst` unchanged.
  #[inline]
  #[track_caller]
  pub fn copy_be_bytes_to(&self, dst: &mut [u8]) {
    if dst.len() != Self::BYTES {
      copy_len_panic();
    }
    self.repr.write_be_bytes(dst, Token::new());
  }

  /// Copies the [`BYTES`](Self::BYTES) canonical big-endian wire bytes into `dst`, returning
  /// [`TryFromSliceError::Length`] without modifying `dst` if `dst.len() != Self::BYTES`.
  #[inline]
  pub fn try_copy_be_bytes_to(&self, dst: &mut [u8]) -> Result<(), TryFromSliceError> {
    if dst.len() != Self::BYTES {
      return Err(TryFromSliceError::Length);
    }
    self.repr.write_be_bytes(dst, Token::new());
    Ok(())
  }

  /// Constructs a value from an exact-length big-endian wire byte slice.
  ///
  /// # Errors
  ///
  /// Returns [`TryFromSliceError::Length`] if `slice.len() != Self::BYTES`, or
  /// [`TryFromSliceError::Overflow`] if any bit above `Bits` is non-zero. On error, heap
  /// storages perform zero allocations.
  #[inline]
  pub fn try_from_slice(slice: &[u8]) -> Result<Self, TryFromSliceError> {
    R::try_read_be_bytes(slice, Self::BITS, Token::new()).map(Self::wrap)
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
    if slice.len() > Self::BYTES {
      return None;
    }
    let pad = Self::BYTES - slice.len();
    Some(Self::wrap(R::from_be_byte_fn(
      Self::BITS,
      |i| if i < pad { 0 } else { slice[i - pad] },
      Token::new(),
    )))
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
    if slice.len() > Self::BYTES {
      return None;
    }
    Some(Self::wrap(R::from_be_byte_fn(
      Self::BITS,
      |i| if i < slice.len() { slice[i] } else { 0 },
      Token::new(),
    )))
  }

  /// Returns the [`BYTES`](Self::BYTES) canonical big-endian wire bytes in a newly allocated
  /// `Vec<u8>` (allocating nothing when `BYTES == 0`).
  #[cfg(any(feature = "std", feature = "alloc"))]
  #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
  #[must_use]
  #[inline]
  pub fn to_vec(&self) -> std::vec::Vec<u8> {
    if Self::BYTES == 0 {
      return std::vec::Vec::new();
    }
    let mut out = std::vec![0u8; Self::BYTES];
    self.repr.write_be_bytes(&mut out, Token::new());
    out
  }

  /// Concatenates `self` (most-significant bytes) with `tail` (least-significant bytes) at
  /// whole-byte widths, returning `FixedBytes<Sum<B, B2>>` in its optimal default storage.
  #[must_use]
  #[inline]
  pub fn concat<B2, R2>(&self, tail: &FixedBytes<B2, R2>) -> FixedBytes<Sum<B, B2>>
  where
    B: WholeBytes + Add<B2>,
    B2: WholeBytes + FitsBytes<R2>,
    R2: BytesRepr,
    Sum<B, B2>: ByteWidth + WholeBytes,
  {
    let head_bytes = Self::BYTES;
    let repr = <Sum<B, B2> as ByteWidth>::Repr::from_be_byte_fn(
      <Sum<B, B2> as Unsigned>::U32,
      |i| {
        if i < head_bytes {
          self.repr.be_byte_at(i, Self::BITS, Token::new())
        } else {
          tail.repr.be_byte_at(i - head_bytes, B2::U32, Token::new())
        }
      },
      Token::new(),
    );
    FixedBytes::wrap(repr)
  }

  /// Splits `self` at whole-byte widths into a most-significant prefix `FixedBytes<B1>` and a
  /// least-significant suffix `FixedBytes<B2>` where `B1 + B2 == Bits`.
  #[must_use]
  #[inline]
  pub fn split<B1, B2>(&self) -> (FixedBytes<B1>, FixedBytes<B2>)
  where
    B: WholeBytes,
    B1: ByteWidth + WholeBytes + Add<B2, Output = B>,
    B2: ByteWidth + WholeBytes,
  {
    let head_bytes = FixedBytes::<B1>::BYTES;
    let head = FixedBytes::wrap(<B1 as ByteWidth>::Repr::from_be_byte_fn(
      B1::U32,
      |i| self.repr.be_byte_at(i, Self::BITS, Token::new()),
      Token::new(),
    ));
    let tail = FixedBytes::wrap(<B2 as ByteWidth>::Repr::from_be_byte_fn(
      B2::U32,
      |i| {
        self
          .repr
          .be_byte_at(head_bytes + i, Self::BITS, Token::new())
      },
      Token::new(),
    ));
    (head, tail)
  }

  /// Splits `self` at whole-byte bit offset `B1`, returning `(FixedBytes<B1>, FixedBytes<Diff<B,
  /// B1>>)` in their optimal default storages.
  #[must_use]
  #[inline]
  pub fn split_at<B1>(&self) -> (FixedBytes<B1>, FixedBytes<Diff<B, B1>>)
  where
    B: WholeBytes + Sub<B1>,
    B1: ByteWidth + WholeBytes,
    Diff<B, B1>: ByteWidth + WholeBytes,
  {
    let head_bytes = FixedBytes::<B1>::BYTES;
    let head = FixedBytes::wrap(<B1 as ByteWidth>::Repr::from_be_byte_fn(
      B1::U32,
      |i| self.repr.be_byte_at(i, Self::BITS, Token::new()),
      Token::new(),
    ));
    let tail = FixedBytes::wrap(<Diff<B, B1> as ByteWidth>::Repr::from_be_byte_fn(
      <Diff<B, B1> as Unsigned>::U32,
      |i| {
        self
          .repr
          .be_byte_at(head_bytes + i, Self::BITS, Token::new())
      },
      Token::new(),
    ));
    (head, tail)
  }

  /// Interprets the big-endian wire bytes of `self` as an unsigned integer [`Uint<B>`](Uint).
  #[must_use]
  #[inline]
  pub fn to_uint_be(&self) -> Uint<B>
  where
    B: BitWidth,
  {
    Uint::wrap(<B::Unsigned as UintCore>::from_words(
      |index| self.repr.le_word(index, Self::BITS, Token::new()),
      Self::BITS,
      Token::new(),
    ))
  }

  /// Constructs a `FixedBytes` from the big-endian byte value of `uint`.
  #[must_use]
  #[inline]
  pub fn from_uint_be(uint: Uint<B>) -> Self
  where
    B: BitWidth,
  {
    Self::wrap(R::from_le_words(
      |index| uint.repr.word(index, Token::new()),
      Self::BITS,
      Token::new(),
    ))
  }

  /// Interprets the big-endian wire bytes of `self` as a [`FixedBits<B>`](FixedBits).
  #[must_use]
  #[inline]
  pub fn to_fixed_bits_be(&self) -> FixedBits<B>
  where
    B: BitWidth,
  {
    FixedBits::from_uint(self.to_uint_be())
  }

  /// Constructs a `FixedBytes` from the big-endian byte value of `bits`.
  #[must_use]
  #[inline]
  pub fn from_fixed_bits_be(bits: FixedBits<B>) -> Self
  where
    B: BitWidth,
  {
    Self::from_uint_be(bits.into_uint())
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
    if index >= Self::BYTES {
      byte_index_panic();
    }
    self.repr.be_byte_at(index, Self::BITS, Token::new())
  }

  /// Returns the bit at `index` (`0` is least significant, `Bits - 1` is most significant), or
  /// `false` if `index >= Bits`.
  #[must_use]
  #[inline]
  pub fn bit(&self, index: u32) -> bool {
    self.repr.bit(index, Self::BITS, Token::new())
  }

  /// Returns the number of one bits in `self`.
  #[must_use]
  #[inline]
  pub fn count_ones(&self) -> u32 {
    self.repr.count_ones(Token::new())
  }

  /// Returns the number of zero bits in the `Bits` active bits of `self`.
  #[must_use]
  #[inline]
  pub fn count_zeros(&self) -> u32 {
    Self::BITS - self.repr.count_ones(Token::new())
  }

  /// Returns the number of leading zero bits from the MSB (`Bits - 1`) down, or `Bits` when
  /// `self` is all zeros.
  #[must_use]
  #[inline]
  pub fn leading_zeros(&self) -> u32 {
    self.repr.leading_zeros_bits(Self::BITS, Token::new())
  }

  /// Returns the number of trailing zero bits from the LSB (`0`) up, or `Bits` when `self` is
  /// all zeros.
  #[must_use]
  #[inline]
  pub fn trailing_zeros(&self) -> u32 {
    self.repr.trailing_zeros_bits(Self::BITS, Token::new())
  }

  /// Returns the number of leading one bits from the MSB (`Bits - 1`) down.
  #[must_use]
  #[inline]
  pub fn leading_ones(&self) -> u32 {
    self.repr.leading_ones_bits(Self::BITS, Token::new())
  }

  /// Returns the number of trailing one bits from the LSB (`0`) up.
  #[must_use]
  #[inline]
  pub fn trailing_ones(&self) -> u32 {
    self.repr.trailing_ones_bits(Self::BITS, Token::new())
  }

  /// Returns the index (`0..Bits`) of the most significant one bit, or `None` if `self` is zero.
  #[must_use]
  #[inline]
  pub fn highest_one(&self) -> Option<u32> {
    let lz = self.leading_zeros();
    if lz == Self::BITS {
      None
    } else {
      Some(Self::BITS - 1 - lz)
    }
  }

  /// Returns the index (`0..Bits`) of the least significant one bit, or `None` if `self` is zero.
  #[must_use]
  #[inline]
  pub fn lowest_one(&self) -> Option<u32> {
    let tz = self.trailing_zeros();
    if tz == Self::BITS { None } else { Some(tz) }
  }

  /// Reverses the order of the `Bits` active bits of `self`.
  #[must_use]
  #[inline]
  pub fn reverse_bits(&self) -> Self {
    Self::wrap(self.repr.reverse_bits_bits(Self::BITS, Token::new()))
  }

  /// Rotates the `Bits` active bits of `self` left (toward MSB) by `n` places modulo `Bits`.
  #[must_use]
  #[inline]
  pub fn rotate_left(&self, n: u32) -> Self {
    Self::wrap(self.repr.rotate_left_bits(n, Self::BITS, Token::new()))
  }

  /// Rotates the `Bits` active bits of `self` right (toward LSB) by `n` places modulo `Bits`.
  #[must_use]
  #[inline]
  pub fn rotate_right(&self, n: u32) -> Self {
    Self::wrap(self.repr.rotate_right_bits(n, Self::BITS, Token::new()))
  }

  /// Reverses the order of the [`BYTES`](Self::BYTES) bytes of `self` at whole-byte widths.
  #[must_use]
  #[inline]
  pub fn swap_bytes(&self) -> Self
  where
    B: WholeBytes,
  {
    Self::wrap(self.repr.swap_bytes_bits(Self::BITS, Token::new()))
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

impl<B: FitsBytes<R>, R: BytesReprMut> FixedBytes<B, R> {
  /// Sets the bit at `index` (`0` = LSB) to `value` in place.
  ///
  /// # Panics
  ///
  /// Panics if `index >= Self::BITS`, reporting the caller.
  #[inline]
  #[track_caller]
  pub fn set_bit(&mut self, index: u32, value: bool) {
    self.repr.set_bit(index, value, Self::BITS, Token::new());
  }
}

impl<B: FitsBytes<R>, R: InlineBytesRepr> FixedBytes<B, R> {
  /// All zero bits.
  pub const ZERO: Self = Self::wrap(R::ZERO);
}

macro_rules! native_fixed_bytes_const_methods {
  ($($native:ident => $mod_name:ident),+ $(,)?) => {$(
    impl<B: FitsBytes<$native>> FixedBytes<B, $native> {
      /// Returns an all-zero value.
      #[must_use]
      #[inline(always)]
      pub const fn zero() -> Self {
        Self::ZERO
      }

      /// Returns `true` if every bit is zero.
      #[must_use]
      #[inline(always)]
      pub const fn is_zero(&self) -> bool {
        self.repr == 0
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
        repr::$mod_name::ct_eq(self.repr, other.repr)
      }

      /// Parses an optional `0x` or `0X` prefix followed by exact `2 * BYTES` ASCII hexadecimal
      /// digits.
      #[inline]
      pub const fn try_from_hex_str(s: &str) -> Result<Self, ParseBytesError> {
        match repr::$mod_name::try_from_hex_str(s, Self::BITS) {
          Ok(raw) => Ok(Self::wrap(raw)),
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
        match Self::try_from_hex_str(s) {
          Ok(value) => value,
          Err(err) => hex_str_panic(err),
        }
      }

      /// Fills every active byte with `byte` at whole-byte widths.
      #[must_use]
      #[inline]
      pub const fn repeat_byte(byte: u8) -> Self
      where
        B: WholeBytes,
      {
        Self::wrap(repr::$mod_name::repeat_byte(byte, Self::BYTES))
      }

      /// Returns the [`BYTES`](Self::BYTES) canonical big-endian wire bytes as a fixed-size array.
      #[must_use]
      #[inline]
      pub const fn to_be_bytes<const M: usize>(&self) -> [u8; M]
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        repr::$mod_name::to_be_bytes(self.repr)
      }

      /// Constructs a value from its [`BYTES`](Self::BYTES) big-endian wire bytes, returning
      /// `None` if any bit at or above `Bits` is non-zero.
      #[must_use]
      #[inline]
      pub const fn checked_from_be_bytes<const M: usize>(bytes: [u8; M]) -> Option<Self>
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        match repr::$mod_name::checked_from_be_bytes(bytes, Self::BITS) {
          Some(raw) => Some(Self::wrap(raw)),
          None => None,
        }
      }

      /// Constructs a value from its [`BYTES`](Self::BYTES) big-endian wire bytes at whole-byte
      /// widths.
      #[must_use]
      #[inline]
      pub const fn from_be_bytes<const M: usize>(bytes: [u8; M]) -> Self
      where
        B: WholeBytes,
        u8: LimbArray<B, Array = [u8; M]>,
      {
        Self::wrap(repr::$mod_name::from_be_bytes_raw(bytes))
      }
    }
  )+};
}

native_fixed_bytes_const_methods!(
  u8 => native_u8,
  u16 => native_u16,
  u32 => native_u32,
  u64 => native_u64,
  u128 => native_u128,
);

macro_rules! array_fixed_bytes_const_methods {
  ($($limb:ident => $mod_name:ident),+ $(,)?) => {$(
    impl<B: FitsBytes<[$limb; N]>, const N: usize> FixedBytes<B, [$limb; N]> {
      /// Returns an all-zero value.
      #[must_use]
      #[inline(always)]
      pub const fn zero() -> Self {
        Self::ZERO
      }

      /// Returns `true` if every bit is zero.
      #[must_use]
      #[inline]
      pub const fn is_zero(&self) -> bool {
        repr::$mod_name::is_zero(&self.repr)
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
        repr::$mod_name::ct_eq(&self.repr, &other.repr)
      }

      /// Parses an optional `0x` or `0X` prefix followed by exact `2 * BYTES` ASCII hexadecimal
      /// digits.
      #[inline]
      pub const fn try_from_hex_str(s: &str) -> Result<Self, ParseBytesError> {
        match repr::$mod_name::try_from_hex_str(s, Self::BITS) {
          Ok(raw) => Ok(Self::wrap(raw)),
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
        match Self::try_from_hex_str(s) {
          Ok(value) => value,
          Err(err) => hex_str_panic(err),
        }
      }

      /// Fills every active byte with `byte` at whole-byte widths.
      #[must_use]
      #[inline]
      pub const fn repeat_byte(byte: u8) -> Self
      where
        B: WholeBytes,
      {
        Self::wrap(repr::$mod_name::repeat_byte(byte, Self::BYTES))
      }

      /// Returns the [`BYTES`](Self::BYTES) canonical big-endian wire bytes as a fixed-size array
      /// (up to 8192 bits).
      #[must_use]
      #[inline]
      pub const fn to_be_bytes<const M: usize>(&self) -> [u8; M]
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        repr::$mod_name::to_be_bytes(&self.repr)
      }

      /// Constructs a value from its [`BYTES`](Self::BYTES) big-endian wire bytes, returning
      /// `None` if any bit at or above `Bits` is non-zero.
      #[must_use]
      #[inline]
      pub const fn checked_from_be_bytes<const M: usize>(bytes: [u8; M]) -> Option<Self>
      where
        u8: LimbArray<B, Array = [u8; M]>,
      {
        match repr::$mod_name::checked_from_be_bytes(bytes, Self::BITS) {
          Some(raw) => Some(Self::wrap(raw)),
          None => None,
        }
      }

      /// Constructs a value from its [`BYTES`](Self::BYTES) big-endian wire bytes at whole-byte
      /// widths.
      #[must_use]
      #[inline]
      pub const fn from_be_bytes<const M: usize>(bytes: [u8; M]) -> Self
      where
        B: WholeBytes,
        u8: LimbArray<B, Array = [u8; M]>,
      {
        Self::wrap(repr::$mod_name::from_be_bytes_raw(bytes))
      }

      /// Borrows the underlying MSB-first word array.
      #[must_use]
      #[inline(always)]
      pub const fn as_words(&self) -> &[$limb; N] {
        &self.repr
      }
    }

    impl<B: FillsBytes<[$limb; N]>, const N: usize> FixedBytes<B, [$limb; N]> {
      /// Mutably borrows the underlying MSB-first word array when `Bits` fills the storage
      /// completely.
      #[must_use]
      #[inline(always)]
      pub const fn as_words_mut(&mut self) -> &mut [$limb; N] {
        &mut self.repr
      }
    }
  )+};
}

array_fixed_bytes_const_methods!(
  u8 => array_u8,
  u16 => array_u16,
  u32 => array_u32,
  u64 => array_u64,
  u128 => array_u128,
);

impl<B: FitsBytes<[u8; N]>, const N: usize> FixedBytes<B, [u8; N]> {
  /// Borrows the underlying big-endian byte array.
  #[must_use]
  #[inline(always)]
  pub const fn as_bytes(&self) -> &[u8; N] {
    &self.repr
  }

  /// Borrows the [`BYTES`](Self::BYTES) canonical big-endian wire bytes.
  #[must_use]
  #[inline(always)]
  pub const fn as_slice(&self) -> &[u8] {
    (&self.repr as &[u8]).split_at(N - Self::BYTES).1
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> FixedBytes<B, [u8; N]> {
  /// Mutably borrows the underlying big-endian byte array when `Bits == 8 * N`.
  #[must_use]
  #[inline(always)]
  pub const fn as_bytes_mut(&mut self) -> &mut [u8; N] {
    &mut self.repr
  }

  /// Mutably borrows the [`BYTES`](Self::BYTES) canonical big-endian wire bytes when
  /// `Bits == 8 * N`.
  #[must_use]
  #[inline(always)]
  pub const fn as_mut_slice(&mut self) -> &mut [u8] {
    &mut self.repr
  }
}

impl<B, R: Clone> Clone for FixedBytes<B, R> {
  #[inline]
  fn clone(&self) -> Self {
    Self::wrap(self.repr.clone())
  }

  /// Copies the bytes of `source` into the storage of `self`, reusing a `Box` allocation in place.
  #[inline]
  fn clone_from(&mut self, source: &Self) {
    self.repr.clone_from(&source.repr);
  }
}

impl<B, R: Copy> Copy for FixedBytes<B, R> {}

impl<B, R: PartialEq> PartialEq for FixedBytes<B, R> {
  #[inline]
  fn eq(&self, other: &Self) -> bool {
    self.repr == other.repr
  }
}

impl<B, R: Eq> Eq for FixedBytes<B, R> {}

impl<B, R: BytesRepr> PartialOrd for FixedBytes<B, R> {
  #[inline]
  fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
    Some(self.cmp(other))
  }
}

impl<B, R: BytesRepr> Ord for FixedBytes<B, R> {
  /// Compares two values in lexicographical big-endian byte order, identically across every
  /// storage.
  #[inline]
  fn cmp(&self, other: &Self) -> Ordering {
    self.repr.compare(&other.repr, Token::new())
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> Hash for FixedBytes<B, R> {
  /// Hashes the canonical [`BYTES`](Self::BYTES) big-endian wire bytes identically to `[u8]` and
  /// `[u8; BYTES]`, independently of the underlying storage.
  #[inline]
  fn hash<H: Hasher>(&self, state: &mut H) {
    self.repr.hash_bytes(B::U32, state, Token::new());
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> Default for FixedBytes<B, R> {
  /// Returns all zero bits.
  #[inline]
  fn default() -> Self {
    Self::wrap(R::zero(Token::new()))
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> TryFrom<&[u8]> for FixedBytes<B, R> {
  type Error = TryFromSliceError;

  #[inline]
  fn try_from(slice: &[u8]) -> Result<Self, Self::Error> {
    Self::try_from_slice(slice)
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> TryFrom<&mut [u8]> for FixedBytes<B, R> {
  type Error = TryFromSliceError;

  #[inline]
  fn try_from(slice: &mut [u8]) -> Result<Self, Self::Error> {
    Self::try_from_slice(slice)
  }
}

#[cfg(any(feature = "std", feature = "alloc"))]
#[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
impl<B: FitsBytes<R>, R: BytesRepr> From<FixedBytes<B, R>> for std::vec::Vec<u8> {
  #[inline]
  fn from(value: FixedBytes<B, R>) -> Self {
    value.to_vec()
  }
}

impl<B: FitsBytes<[u8; N]>, const N: usize> AsRef<[u8; N]> for FixedBytes<B, [u8; N]> {
  #[inline(always)]
  fn as_ref(&self) -> &[u8; N] {
    &self.repr
  }
}

impl<B: FitsBytes<[u8; N]>, const N: usize> AsRef<[u8]> for FixedBytes<B, [u8; N]> {
  #[inline(always)]
  fn as_ref(&self) -> &[u8] {
    self.as_slice()
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> Deref for FixedBytes<B, [u8; N]> {
  type Target = [u8; N];

  #[inline(always)]
  fn deref(&self) -> &[u8; N] {
    &self.repr
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> DerefMut for FixedBytes<B, [u8; N]> {
  #[inline(always)]
  fn deref_mut(&mut self) -> &mut [u8; N] {
    &mut self.repr
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> AsMut<[u8; N]> for FixedBytes<B, [u8; N]> {
  #[inline(always)]
  fn as_mut(&mut self) -> &mut [u8; N] {
    &mut self.repr
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> AsMut<[u8]> for FixedBytes<B, [u8; N]> {
  #[inline(always)]
  fn as_mut(&mut self) -> &mut [u8] {
    &mut self.repr
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> Borrow<[u8; N]> for FixedBytes<B, [u8; N]> {
  #[inline(always)]
  fn borrow(&self) -> &[u8; N] {
    &self.repr
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> Borrow<[u8]> for FixedBytes<B, [u8; N]> {
  #[inline(always)]
  fn borrow(&self) -> &[u8] {
    &self.repr
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> BorrowMut<[u8; N]> for FixedBytes<B, [u8; N]> {
  #[inline(always)]
  fn borrow_mut(&mut self) -> &mut [u8; N] {
    &mut self.repr
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> BorrowMut<[u8]> for FixedBytes<B, [u8; N]> {
  #[inline(always)]
  fn borrow_mut(&mut self) -> &mut [u8] {
    &mut self.repr
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> From<[u8; N]> for FixedBytes<B, [u8; N]> {
  #[inline(always)]
  fn from(bytes: [u8; N]) -> Self {
    Self::wrap(bytes)
  }
}

impl<B: FillsBytes<[u8; N]>, const N: usize> From<FixedBytes<B, [u8; N]>> for [u8; N] {
  #[inline(always)]
  fn from(value: FixedBytes<B, [u8; N]>) -> Self {
    value.repr
  }
}

/// Generic interface over [`FixedBytes<Bits, Repr>`](FixedBytes) for every storage (inline and
/// heap alike).
///
/// Concrete inline types reach the same operations as inherent `const fn`s without importing this
/// trait; generic code bounded by `T: FixedByteSeq` or `B: ByteWidth` calls them through this
/// trait. This trait is sealed and cannot be implemented outside this crate.
pub trait FixedByteSeq:
  Sized
  + Clone
  + Eq
  + Ord
  + Hash
  + Default
  + fmt::Display
  + fmt::Debug
  + fmt::LowerHex
  + fmt::UpperHex
  + FromStr<Err = ParseBytesError>
  + Not<Output = Self>
  + BitAnd<Output = Self>
  + BitOr<Output = Self>
  + BitXor<Output = Self>
  + Shl<u32, Output = Self>
  + Shr<u32, Output = Self>
  + SealedByteSeq
{
  /// The [`typenum`] bit width of this sequence.
  type Bits: Unsigned;

  /// The underlying storage representation.
  type Repr: BytesRepr;

  /// The number of active bits.
  const BITS: u32;

  /// The number of canonical big-endian wire bytes, `ceil(BITS / 8)`.
  const BYTES: usize;

  /// Returns an all-zero value.
  #[must_use]
  fn zero() -> Self;

  /// Returns `true` if every bit is zero.
  #[must_use]
  fn is_zero(&self) -> bool;

  /// Returns `None` if every bit is zero, or `Some(self)` otherwise.
  #[must_use]
  fn into_option(self) -> Option<Self>;

  /// Returns `true` if `self` and `other` have identical bits, comparing every word in constant
  /// time without short-circuiting.
  #[must_use]
  fn ct_eq(&self, other: &Self) -> bool;

  /// Parses an optional `0x` or `0X` prefix followed by exact `2 * BYTES` ASCII hexadecimal
  /// digits.
  fn try_from_hex_str(s: &str) -> Result<Self, ParseBytesError>;

  /// Parses an optional `0x` or `0X` prefix followed by exact `2 * BYTES` ASCII hexadecimal
  /// digits, panicking on invalid input.
  ///
  /// # Panics
  ///
  /// Panics if the digit count does not equal `2 * BYTES`, any character is not an ASCII
  /// hexadecimal digit, or any bit at or above `Bits` is non-zero.
  #[must_use]
  #[track_caller]
  fn from_hex_str(s: &str) -> Self;

  /// Fills every active byte with `byte` at whole-byte widths.
  #[must_use]
  fn repeat_byte(byte: u8) -> Self
  where
    Self::Bits: WholeBytes;

  /// Returns the [`BYTES`](Self::BYTES) canonical big-endian wire bytes as a fixed-size array (up
  /// to 8192 bits).
  #[must_use]
  fn to_be_bytes<const M: usize>(&self) -> [u8; M]
  where
    u8: LimbArray<Self::Bits, Array = [u8; M]>;

  /// Constructs a value from its [`BYTES`](Self::BYTES) big-endian wire bytes, returning `None` if
  /// any bit at or above `BITS` is non-zero.
  #[must_use]
  fn checked_from_be_bytes<const M: usize>(bytes: [u8; M]) -> Option<Self>
  where
    u8: LimbArray<Self::Bits, Array = [u8; M]>;

  /// Constructs a value from its [`BYTES`](Self::BYTES) big-endian wire bytes at whole-byte
  /// widths.
  #[must_use]
  fn from_be_bytes<const M: usize>(bytes: [u8; M]) -> Self
  where
    Self::Bits: WholeBytes,
    u8: LimbArray<Self::Bits, Array = [u8; M]>;

  /// Copies the [`BYTES`](Self::BYTES) canonical big-endian wire bytes into `dst`.
  ///
  /// # Panics
  ///
  /// Panics if `dst.len() != Self::BYTES`.
  #[track_caller]
  fn copy_be_bytes_to(&self, dst: &mut [u8]);

  /// Copies the [`BYTES`](Self::BYTES) canonical big-endian wire bytes into `dst`, returning an
  /// error if `dst.len() != Self::BYTES`.
  fn try_copy_be_bytes_to(&self, dst: &mut [u8]) -> Result<(), TryFromSliceError>;

  /// Constructs a value from an exact-length big-endian wire byte slice.
  fn try_from_slice(slice: &[u8]) -> Result<Self, TryFromSliceError>;

  /// Returns the bit at `index` (`0` = LSB), or `false` if `index >= BITS`.
  #[must_use]
  fn bit(&self, index: u32) -> bool;

  /// Returns the number of one bits.
  #[must_use]
  fn count_ones(&self) -> u32;

  /// Returns the number of zero bits in `BITS` bits.
  #[must_use]
  fn count_zeros(&self) -> u32;

  /// Returns the number of leading zero bits from MSB down (`BITS` for zero).
  #[must_use]
  fn leading_zeros(&self) -> u32;

  /// Returns the number of trailing zero bits from LSB up (`BITS` for zero).
  #[must_use]
  fn trailing_zeros(&self) -> u32;

  /// Returns the [`BYTES`](Self::BYTES) canonical big-endian wire bytes in a `Vec<u8>`.
  #[cfg(any(feature = "std", feature = "alloc"))]
  #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
  #[must_use]
  fn to_vec(&self) -> std::vec::Vec<u8>;
}

/// Const-layer extension of [`FixedByteSeq`] for inline `Copy` storages (`R: InlineBytesRepr`),
/// exposing [`ZERO`](Self::ZERO) and compound assignment operators.
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait ConstFixedByteSeq:
  FixedByteSeq<Repr: InlineBytesRepr>
  + Copy
  + BitAndAssign<Self>
  + for<'a> BitAndAssign<&'a Self>
  + BitOrAssign<Self>
  + for<'a> BitOrAssign<&'a Self>
  + BitXorAssign<Self>
  + for<'a> BitXorAssign<&'a Self>
  + ShlAssign<u32>
  + for<'a> ShlAssign<&'a u32>
  + ShrAssign<u32>
  + for<'a> ShrAssign<&'a u32>
{
  /// All zero bits.
  const ZERO: Self;
}

impl<B: FitsBytes<R>, R: BytesRepr> FixedByteSeq for FixedBytes<B, R> {
  type Bits = B;
  type Repr = R;

  const BITS: u32 = Self::BITS;
  const BYTES: usize = Self::BYTES;

  #[inline]
  fn zero() -> Self {
    Self::wrap(R::zero(Token::new()))
  }

  #[inline]
  fn is_zero(&self) -> bool {
    self.repr.is_zero(Token::new())
  }

  #[inline]
  fn into_option(self) -> Option<Self> {
    if self.repr.is_zero(Token::new()) {
      None
    } else {
      Some(self)
    }
  }

  #[inline]
  fn ct_eq(&self, other: &Self) -> bool {
    self.repr.ct_eq(&other.repr, Token::new())
  }

  #[inline]
  fn try_from_hex_str(s: &str) -> Result<Self, ParseBytesError> {
    R::try_from_hex_str(s, Self::BITS, Token::new()).map(Self::wrap)
  }

  #[inline]
  #[track_caller]
  fn from_hex_str(s: &str) -> Self {
    match <Self as FixedByteSeq>::try_from_hex_str(s) {
      Ok(value) => value,
      Err(err) => hex_str_panic(err),
    }
  }

  #[inline]
  fn repeat_byte(byte: u8) -> Self
  where
    B: WholeBytes,
  {
    Self::wrap(R::repeat_byte(byte, Self::BITS, Token::new()))
  }

  #[inline]
  fn to_be_bytes<const M: usize>(&self) -> [u8; M]
  where
    u8: LimbArray<B, Array = [u8; M]>,
  {
    let mut out = [0u8; M];
    self.repr.write_be_bytes(&mut out, Token::new());
    out
  }

  #[inline]
  fn checked_from_be_bytes<const M: usize>(bytes: [u8; M]) -> Option<Self>
  where
    u8: LimbArray<B, Array = [u8; M]>,
  {
    Self::try_from_slice(&bytes).ok()
  }

  #[inline]
  fn from_be_bytes<const M: usize>(bytes: [u8; M]) -> Self
  where
    B: WholeBytes,
    u8: LimbArray<B, Array = [u8; M]>,
  {
    Self::wrap(R::from_be_byte_fn(Self::BITS, |i| bytes[i], Token::new()))
  }

  #[inline]
  #[track_caller]
  fn copy_be_bytes_to(&self, dst: &mut [u8]) {
    FixedBytes::copy_be_bytes_to(self, dst);
  }

  #[inline]
  fn try_copy_be_bytes_to(&self, dst: &mut [u8]) -> Result<(), TryFromSliceError> {
    FixedBytes::try_copy_be_bytes_to(self, dst)
  }

  #[inline]
  fn try_from_slice(slice: &[u8]) -> Result<Self, TryFromSliceError> {
    FixedBytes::try_from_slice(slice)
  }

  #[inline]
  fn bit(&self, index: u32) -> bool {
    FixedBytes::bit(self, index)
  }

  #[inline]
  fn count_ones(&self) -> u32 {
    FixedBytes::count_ones(self)
  }

  #[inline]
  fn count_zeros(&self) -> u32 {
    FixedBytes::count_zeros(self)
  }

  #[inline]
  fn leading_zeros(&self) -> u32 {
    FixedBytes::leading_zeros(self)
  }

  #[inline]
  fn trailing_zeros(&self) -> u32 {
    FixedBytes::trailing_zeros(self)
  }

  #[cfg(any(feature = "std", feature = "alloc"))]
  #[inline]
  fn to_vec(&self) -> std::vec::Vec<u8> {
    FixedBytes::to_vec(self)
  }
}

impl<B: FitsBytes<R>, R: InlineBytesRepr> ConstFixedByteSeq for FixedBytes<B, R> {
  const ZERO: Self = Self::ZERO;
}
