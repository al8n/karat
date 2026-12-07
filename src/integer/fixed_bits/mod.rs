//! Fixed-width bit arrays [`FixedBits<Bits, Repr>`](FixedBits).
//!
//! [`FixedBits`] holds `Bits` bits in any storage `Repr` of [`Uint`], with bitwise operations,
//! shifts that move bits out without overflowing, bit and byte accessors, and fixed-width
//! hexadecimal text (`0x` followed by `2 * BYTES` digits), while omitting numeric arithmetic.

use core::{
  borrow::{Borrow, BorrowMut},
  cmp::Ordering,
  fmt,
  hash::{Hash, Hasher},
  str::FromStr,
};

use super::{ParseBitsError, Uint};
use crate::{
  format,
  layout::Token,
  width::{BitWidth, FitsBits, InlineUintRepr, UintCore, UintRepr},
};

/// A fixed-width array of `Bits` bits, stored in `Repr`.
///
/// `FixedBits<Bits, Repr>` has `#[repr(transparent)]` over [`Uint<Bits, Repr>`](Uint), sharing its
/// width parameter, its default storage (`<Bits as BitWidth>::Unsigned`), every inline and heap
/// storage of [`Uint`], and its layout and ABI, while omitting arithmetic operators and numeric
/// traits so hashes, keys, masks, digests and bit vectors cannot be added or multiplied by
/// accident.
///
/// # Bridge with `Uint`
///
/// The inner [`Uint`] is private and adds no invariant beyond `Bits` bits. [`from_uint`],
/// [`as_uint`] and [`as_uint_mut`] cross between `FixedBits` and `Uint` in `const` contexts as well
/// as at run time, [`into_uint`] moves the inner `Uint` out at run time, and `From`, [`Borrow`],
/// [`BorrowMut`], [`AsRef`] and [`AsMut`] convert and borrow in generic code (`Deref` is not
/// implemented). [`Eq`], [`Ord`] and [`Hash`] delegate directly to the inner `Uint`: `Ord` compares
/// from the most significant bit down — the lexicographical order of the big-endian bytes, suitable
/// for sorted maps and sets — and `Hash` depends only on the bits and `Bits`, whatever the storage.
///
/// # Text
///
/// [`Display`](fmt::Display) and [`Debug`](fmt::Debug) write `0x` followed by `2 * BYTES`
/// (`2 * ceil(Bits / 8)`) lowercase hexadecimal digits (`0x` at zero bits, `0x0fff` for twelve set
/// bits), with any unused high bits of the most significant byte written as zeros. Both honour
/// formatter width, fill and alignment, while precision and the `+`, `#` and `0` flags change
/// nothing. [`LowerHex`](fmt::LowerHex) and [`UpperHex`](fmt::UpperHex) write the `2 * BYTES`
/// digits without a prefix, or with `0x` under `#`, honouring width, fill and alignment and
/// streaming through a 64-byte stack buffer regardless of width.
///
/// [`FromStr`] parses the exact fixed-width grammar that `Display` writes — `0x` or `0X`, then
/// `2 * BYTES` ASCII hexadecimal digits of either case with any bits above `Bits` zero — returning
/// [`ParseBitsError`]. For lenient hexadecimal input without a prefix or with fewer digits, parse
/// with [`Uint::from_str_radix`] in radix 16 and wrap with [`FixedBits::from_uint`].
///
/// ```
/// use numo::{
///   FixedBits, ParseBitsError, Uint,
///   typenum::{U0, U12},
/// };
///
/// let mask = FixedBits::from_uint(Uint::<U12>::new(0x0ff));
/// assert_eq!(mask.to_string(), "0x00ff");
/// assert_eq!(format!("{mask:?}"), "0x00ff");
/// assert_eq!(format!("{mask:_>8}"), "__0x00ff");
/// assert_eq!(format!("{mask:X} {mask:#X}"), "00FF 0x00FF");
/// assert_eq!("0X00FF".parse::<FixedBits<U12>>(), Ok(mask));
/// assert_eq!("0x1000".parse::<FixedBits<U12>>(), Err(ParseBitsError::Overflow));
/// assert_eq!(FixedBits::<U0>::ZERO.to_string(), "0x");
///
/// // Lenient hexadecimal input goes through `Uint::from_str_radix`.
/// let short = FixedBits::from_uint(Uint::<U12>::from_str_radix("ff", 16).unwrap());
/// assert_eq!(short, mask);
/// ```
///
/// [`from_uint`]: Self::from_uint
/// [`as_uint`]: Self::as_uint
/// [`as_uint_mut`]: Self::as_uint_mut
/// [`into_uint`]: Self::into_uint
#[repr(transparent)]
pub struct FixedBits<Bits, Repr = <Bits as BitWidth>::Unsigned> {
  uint: Uint<Bits, Repr>,
}

impl<B, R> FixedBits<B, R> {
  /// Wraps `uint` as a bit array of the same width and storage.
  ///
  /// ```
  /// use numo::{FixedBits, Uint, typenum::U12};
  ///
  /// const MASK: FixedBits<U12> = FixedBits::from_uint(Uint::<U12>::MAX);
  /// assert_eq!(MASK.as_uint().value(), 0xfff);
  /// ```
  #[must_use]
  #[inline(always)]
  pub const fn from_uint(uint: Uint<B, R>) -> Self {
    Self { uint }
  }

  /// Borrows the underlying [`Uint`].
  ///
  /// ```
  /// use numo::{FixedBits, Uint, typenum::U16};
  ///
  /// const BITS: FixedBits<U16> = FixedBits::from_uint(Uint::<U16>::new(0x1234));
  /// const VALUE: u16 = BITS.as_uint().value();
  /// assert_eq!(VALUE, 0x1234);
  /// ```
  #[must_use]
  #[inline(always)]
  pub const fn as_uint(&self) -> &Uint<B, R> {
    &self.uint
  }

  /// Mutably borrows the underlying [`Uint`].
  ///
  /// ```
  /// use numo::{FixedBits, Uint, typenum::U8};
  ///
  /// let mut bits = FixedBits::<U8>::ZERO;
  /// *bits.as_uint_mut() = Uint::<U8>::new(0xa5);
  /// assert_eq!(bits.to_string(), "0xa5");
  /// ```
  #[must_use]
  #[inline(always)]
  pub const fn as_uint_mut(&mut self) -> &mut Uint<B, R> {
    &mut self.uint
  }

  /// Unwraps `self` and returns the underlying [`Uint`].
  ///
  /// On an inline `Copy` storage in a `const` context, dereference [`as_uint`](Self::as_uint)
  /// (`*bits.as_uint()`).
  ///
  /// ```
  /// use numo::{FixedBits, Uint, typenum::U16};
  ///
  /// let bits = FixedBits::from_uint(Uint::<U16>::new(0xabcd));
  /// assert_eq!(bits.into_uint(), Uint::<U16>::new(0xabcd));
  /// ```
  #[must_use]
  #[inline(always)]
  pub fn into_uint(self) -> Uint<B, R> {
    self.uint
  }
}

impl<B, R> From<Uint<B, R>> for FixedBits<B, R> {
  #[inline]
  fn from(value: Uint<B, R>) -> Self {
    Self::from_uint(value)
  }
}

impl<B, R> From<FixedBits<B, R>> for Uint<B, R> {
  #[inline]
  fn from(value: FixedBits<B, R>) -> Self {
    value.uint
  }
}

impl<B, R> Borrow<Uint<B, R>> for FixedBits<B, R> {
  #[inline]
  fn borrow(&self) -> &Uint<B, R> {
    &self.uint
  }
}

impl<B, R> BorrowMut<Uint<B, R>> for FixedBits<B, R> {
  #[inline]
  fn borrow_mut(&mut self) -> &mut Uint<B, R> {
    &mut self.uint
  }
}

impl<B, R> AsRef<Uint<B, R>> for FixedBits<B, R> {
  #[inline]
  fn as_ref(&self) -> &Uint<B, R> {
    &self.uint
  }
}

impl<B, R> AsMut<Uint<B, R>> for FixedBits<B, R> {
  #[inline]
  fn as_mut(&mut self) -> &mut Uint<B, R> {
    &mut self.uint
  }
}

impl<B, R: Clone> Clone for FixedBits<B, R> {
  #[inline]
  fn clone(&self) -> Self {
    Self::from_uint(self.uint.clone())
  }

  /// Copies the bits of `source` into the storage of `self`, reusing a `Box` allocation in place.
  #[inline]
  fn clone_from(&mut self, source: &Self) {
    self.uint.clone_from(&source.uint);
  }
}

impl<B, R: Copy> Copy for FixedBits<B, R> {}

impl<B, R: PartialEq> PartialEq for FixedBits<B, R> {
  #[inline]
  fn eq(&self, other: &Self) -> bool {
    self.uint == other.uint
  }
}

impl<B, R: Eq> Eq for FixedBits<B, R> {}

impl<B, R: UintRepr> PartialOrd for FixedBits<B, R> {
  #[inline]
  fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
    Some(self.cmp(other))
  }
}

impl<B, R: UintRepr> Ord for FixedBits<B, R> {
  /// Compares from the most significant bit down, matching the lexicographical order of the
  /// big-endian bytes and the numeric order of the inner [`Uint`].
  #[inline]
  fn cmp(&self, other: &Self) -> Ordering {
    self.uint.cmp(&other.uint)
  }
}

impl<B: FitsBits<R>, R: UintRepr> Hash for FixedBits<B, R> {
  /// Hashes the bits identically to [`Uint`], depending only on the bits and `Bits` across every
  /// storage.
  #[inline]
  fn hash<H: Hasher>(&self, state: &mut H) {
    self.uint.hash(state);
  }
}

impl<B: FitsBits<R>, R: UintRepr> Default for FixedBits<B, R> {
  /// Returns all zero bits.
  #[inline]
  fn default() -> Self {
    Self::from_uint(Uint::default())
  }
}

impl<B: FitsBits<R>, R: UintRepr> FixedBits<B, R> {
  /// The number of bits, `Bits`.
  ///
  /// ```
  /// use numo::{FixedBits, typenum::U256};
  ///
  /// assert_eq!(FixedBits::<U256>::BITS, 256);
  /// ```
  pub const BITS: u32 = Uint::<B, R>::BITS;

  /// The number of bytes, `ceil(Bits / 8)`.
  ///
  /// ```
  /// use numo::{
  ///   FixedBits,
  ///   typenum::{U0, U12, U256},
  /// };
  ///
  /// assert_eq!(FixedBits::<U0>::BYTES, 0);
  /// assert_eq!(FixedBits::<U12>::BYTES, 2);
  /// assert_eq!(FixedBits::<U256>::BYTES, 32);
  /// ```
  pub const BYTES: usize = Uint::<B, R>::BYTES;
}

impl<B: FitsBits<R>, R: InlineUintRepr> FixedBits<B, R> {
  /// All zero bits.
  ///
  /// ```
  /// use numo::{FixedBits, typenum::U32};
  ///
  /// assert_eq!(FixedBits::<U32>::ZERO.to_string(), "0x00000000");
  /// ```
  pub const ZERO: Self = Self::from_uint(Uint::<B, R>::ZERO);
}

impl<B: FitsBits<R>, R: UintRepr> fmt::Display for FixedBits<B, R> {
  /// Writes `0x` and `2 * BYTES` lowercase hexadecimal digits (`0x` at zero bits), honouring
  /// width, fill and alignment while ignoring precision and the `+`, `#` and `0` flags.
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    format::write_fixed_hex(
      B::U32,
      true,
      false,
      |index| self.uint.repr.word(index, Token::new()),
      f,
    )
  }
}

impl<B: FitsBits<R>, R: UintRepr> fmt::Debug for FixedBits<B, R> {
  /// Writes the same fixed-width hexadecimal text as [`Display`](fmt::Display).
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    fmt::Display::fmt(self, f)
  }
}

impl<B: FitsBits<R>, R: UintRepr> fmt::LowerHex for FixedBits<B, R> {
  /// Writes `2 * BYTES` lowercase hexadecimal digits without a prefix, or with `0x` under `#`,
  /// honouring width, fill and alignment.
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    format::write_fixed_hex(
      B::U32,
      f.alternate(),
      false,
      |index| self.uint.repr.word(index, Token::new()),
      f,
    )
  }
}

impl<B: FitsBits<R>, R: UintRepr> fmt::UpperHex for FixedBits<B, R> {
  /// Writes `2 * BYTES` uppercase hexadecimal digits without a prefix, or with `0x` under `#`,
  /// honouring width, fill and alignment.
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    format::write_fixed_hex(
      B::U32,
      f.alternate(),
      true,
      |index| self.uint.repr.word(index, Token::new()),
      f,
    )
  }
}

impl<B: FitsBits<R>, R: UintRepr> FromStr for FixedBits<B, R> {
  type Err = ParseBitsError;

  /// Parses `0x` or `0X` followed by `2 * BYTES` ASCII hexadecimal digits of either case, with
  /// every bit of the first byte at `Bits` or above equal to zero.
  #[inline]
  fn from_str(src: &str) -> Result<Self, Self::Err> {
    let digits = format::check_fixed_hex(src.as_bytes(), B::U32)?;
    let repr = R::from_words(
      |index| format::hex_word(digits, index),
      B::U32,
      Token::new(),
    );
    Ok(Self::from_uint(Uint::wrap(repr)))
  }
}
