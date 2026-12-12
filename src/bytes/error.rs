//! Error types for [`FixedBytes`](crate::FixedBytes) and [`FixedHash`](crate::FixedHash)
//! hexadecimal parsing and byte-slice conversions.

use core::fmt;

/// Error returned when parsing a [`FixedBytes`](crate::FixedBytes) or
/// [`FixedHash`](crate::FixedHash) value from hexadecimal text with
/// [`FromStr`](core::str::FromStr) or `try_from_hex_str`.
///
/// [`FixedBytes`](crate::FixedBytes) parses the strict fixed-width hexadecimal grammar that its
/// [`Display`](fmt::Display) writes: `0x` or `0X`, followed by `2 * BYTES` ASCII hexadecimal
/// digits of either case (`2 * ceil(Bits / 8)` digits, none at zero bits), with every bit of the
/// first byte at `Bits` or above equal to zero. The rules are checked in the order of the
/// variants, so a text that breaks more than one rule reports the first.
///
/// ```
/// use numo::{
///   FixedBytes, ParseBytesError,
///   typenum::{U12, U32},
/// };
///
/// assert_eq!("deadbeef".parse::<FixedBytes<U32>>(), Err(ParseBytesError::Prefix));
/// assert_eq!("0xdead".parse::<FixedBytes<U32>>(), Err(ParseBytesError::Length));
/// assert_eq!("0xdeadbeeg".parse::<FixedBytes<U32>>(), Err(ParseBytesError::InvalidDigit));
/// assert_eq!("0x1fff".parse::<FixedBytes<U12>>(), Err(ParseBytesError::Overflow));
/// assert!(ParseBytesError::Prefix.is_prefix());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, derive_more::IsVariant)]
#[non_exhaustive]
pub enum ParseBytesError {
  /// Strict [`FromStr`](core::str::FromStr) expected a leading `0x` or `0X` prefix and none was
  /// present.
  Prefix,
  /// The number of hexadecimal digits does not equal `2 * BYTES`.
  Length,
  /// A byte in the input is not an ASCII hexadecimal digit (`0..=9`, `a..=f`, `A..=F`).
  InvalidDigit,
  /// One or more unused bits above `Bits` (when `Bits` is not a multiple of 8) are non-zero.
  Overflow,
}

impl fmt::Display for ParseBytesError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::Prefix => "hexadecimal string without the 0x prefix",
      Self::Length => "hexadecimal string does not match the width",
      Self::InvalidDigit => "invalid digit found in string",
      Self::Overflow => "hexadecimal string sets bits above the bit width",
    })
  }
}

impl core::error::Error for ParseBytesError {}

/// Error returned when converting a byte slice `&[u8]` into [`FixedBytes`](crate::FixedBytes) or
/// [`FixedHash`](crate::FixedHash), or copying into a destination slice of the wrong length.
///
/// ```
/// use numo::{B32, FixedBytes, TryFromSliceError, typenum::U12};
///
/// assert_eq!(B32::try_from_slice(&[1, 2]), Err(TryFromSliceError::Length));
/// assert_eq!(FixedBytes::<U12>::try_from_slice(&[0x10, 0x00]), Err(TryFromSliceError::Overflow));
/// assert!(TryFromSliceError::Length.is_length());
/// assert!(TryFromSliceError::Overflow.is_overflow());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, derive_more::IsVariant)]
#[non_exhaustive]
pub enum TryFromSliceError {
  /// The slice length does not equal `Self::BYTES`.
  Length,
  /// The slice length equals `Self::BYTES`, but bits above `Bits` (when `Bits` is not a multiple
  /// of 8) are non-zero.
  Overflow,
}

impl fmt::Display for TryFromSliceError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::Length => "byte slice length does not match the width",
      Self::Overflow => "byte slice sets bits above the bit width",
    })
  }
}

impl core::error::Error for TryFromSliceError {}
