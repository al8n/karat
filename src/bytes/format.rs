//! Lossless fixed-width `0x` hexadecimal formatting (`Display`, `Debug`, `LowerHex`, `UpperHex`)
//! and strict `FromStr` parsing for [`FixedBytes`].

use core::{fmt, str::FromStr};

use super::{BytesRepr, FitsBytes, FixedBytes, ParseBytesError};
use crate::{ParseBitsError, format, layout::Token};

impl<B: FitsBytes<R>, R: BytesRepr> fmt::Display for FixedBytes<B, R> {
  /// Writes `0x` followed by `2 * BYTES` lowercase hexadecimal digits (`0x` at zero bits),
  /// honouring formatter width, fill and alignment while ignoring precision and the `+`, `#` and
  /// `0` flags.
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    format::write_fixed_hex(
      B::U32,
      true,
      false,
      |index| self.repr.le_word(index, B::U32, Token::new()),
      f,
    )
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> fmt::Debug for FixedBytes<B, R> {
  /// Writes the same full lossless fixed-width hexadecimal text as [`Display`](fmt::Display).
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    fmt::Display::fmt(self, f)
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> fmt::LowerHex for FixedBytes<B, R> {
  /// Writes `2 * BYTES` lowercase hexadecimal digits without a prefix, or with `0x` under `#`,
  /// honouring formatter width, fill and alignment.
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    format::write_fixed_hex(
      B::U32,
      f.alternate(),
      false,
      |index| self.repr.le_word(index, B::U32, Token::new()),
      f,
    )
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> fmt::UpperHex for FixedBytes<B, R> {
  /// Writes `2 * BYTES` uppercase hexadecimal digits without a prefix, or with `0x` under `#`,
  /// honouring formatter width, fill and alignment.
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    format::write_fixed_hex(
      B::U32,
      f.alternate(),
      true,
      |index| self.repr.le_word(index, B::U32, Token::new()),
      f,
    )
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> FromStr for FixedBytes<B, R> {
  type Err = ParseBytesError;

  /// Parses `0x` or `0X` followed by exact `2 * BYTES` ASCII hexadecimal digits of either case,
  /// rejecting inputs where any bit at or above `Bits` is non-zero.
  #[inline]
  fn from_str(src: &str) -> Result<Self, Self::Err> {
    let digits = format::check_fixed_hex(src.as_bytes(), B::U32).map_err(|err| match err {
      ParseBitsError::Prefix => ParseBytesError::Prefix,
      ParseBitsError::Length => ParseBytesError::Length,
      ParseBitsError::InvalidDigit => ParseBytesError::InvalidDigit,
      ParseBitsError::Overflow => ParseBytesError::Overflow,
    })?;
    let repr = R::from_le_words(
      |index| format::hex_word(digits, index),
      B::U32,
      Token::new(),
    );
    Ok(Self::wrap(repr))
  }
}
