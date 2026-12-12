//! Explicit zero-allocation abbreviated hexadecimal formatting ([`Abbr`]) for
//! [`FixedHash`](crate::FixedHash) and [`FixedBytes`](crate::FixedBytes).

use core::fmt;

use crate::{BytesRepr, FitsBytes, FixedBytes, FixedHash, format};

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

/// Zero-allocation abbreviated hexadecimal formatter returned by `.abbr()` and
/// `.abbr_bytes::<HEAD, TAIL>()` on [`FixedHash`] and [`FixedBytes`].
///
/// When `BYTES > HEAD + TAIL`, formatting writes `"0x"`, the first `HEAD` bytes (`2 * HEAD`
/// lowercase hexadecimal digits), `".."`, and the last `TAIL` bytes (`2 * TAIL` lowercase
/// hexadecimal digits). With the default `HEAD = 4` and `TAIL = 4`, values wider than 8 bytes
/// format as `0x12345678..abcdef01`. When `BYTES <= HEAD + TAIL`, formatting writes the full
/// lossless `"0x..."` representation without `".."`.
///
/// Both [`Display`](fmt::Display) and [`Debug`](fmt::Debug) honour formatter width, fill, and
/// alignment without heap allocation.
///
/// ```
/// use numo::{H64, H160, h};
///
/// let addr: H160 = h!("0xd8da6bf26964af9d7eed9e03e53415d37aa96045");
/// assert_eq!(addr.abbr().to_string(), "0xd8da6bf2..7aa96045");
/// assert_eq!(addr.abbr_bytes::<2, 2>().to_string(), "0xd8da..6045");
/// assert_eq!(format!("{:_>24}", addr.abbr()), "____0xd8da6bf2..7aa96045");
///
/// // Widths of at most 8 bytes format losslessly without `..`.
/// let short: H64 = h!("0x0123456789abcdef");
/// assert_eq!(short.abbr().to_string(), "0x0123456789abcdef");
/// ```
pub struct Abbr<'a, T: ?Sized, const HEAD: usize = 4, const TAIL: usize = 4>(&'a T);

impl<'a, T: ?Sized, const HEAD: usize, const TAIL: usize> Abbr<'a, T, HEAD, TAIL> {
  #[inline(always)]
  pub(crate) const fn new(value: &'a T) -> Self {
    Self(value)
  }
}

impl<T: ?Sized, const HEAD: usize, const TAIL: usize> Clone for Abbr<'_, T, HEAD, TAIL> {
  #[inline(always)]
  fn clone(&self) -> Self {
    *self
  }
}

impl<T: ?Sized, const HEAD: usize, const TAIL: usize> Copy for Abbr<'_, T, HEAD, TAIL> {}

fn write_hex_byte_range<B: FitsBytes<R>, R: BytesRepr>(
  bytes: &FixedBytes<B, R>,
  start: usize,
  count: usize,
  f: &mut fmt::Formatter<'_>,
) -> fmt::Result {
  let mut buf = [0u8; 64];
  let mut written = 0usize;
  while written < count {
    let chunk = (count - written).min(32);
    for (k, pair) in buf[..2 * chunk]
      .as_chunks_mut::<2>()
      .0
      .iter_mut()
      .enumerate()
    {
      let b = bytes.byte(start + written + k);
      pair[0] = HEX_LOWER[(b >> 4) as usize];
      pair[1] = HEX_LOWER[(b & 0x0f) as usize];
    }
    f.write_str(format::ascii(&buf[..2 * chunk])?)?;
    written += chunk;
  }
  Ok(())
}

impl<B: FitsBytes<R>, R: BytesRepr, const HEAD: usize, const TAIL: usize> fmt::Display
  for Abbr<'_, FixedBytes<B, R>, HEAD, TAIL>
{
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let total = FixedBytes::<B, R>::BYTES;
    if total <= HEAD.saturating_add(TAIL) {
      return fmt::Display::fmt(self.0, f);
    }
    let body_len = HEAD
      .saturating_mul(2)
      .saturating_add(2)
      .saturating_add(TAIL.saturating_mul(2));
    format::pad_fixed(f, "0x", body_len, |f| {
      write_hex_byte_range(self.0, 0, HEAD, f)?;
      f.write_str("..")?;
      write_hex_byte_range(self.0, total - TAIL, TAIL, f)
    })
  }
}

impl<B: FitsBytes<R>, R: BytesRepr, const HEAD: usize, const TAIL: usize> fmt::Debug
  for Abbr<'_, FixedBytes<B, R>, HEAD, TAIL>
{
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    fmt::Display::fmt(self, f)
  }
}

impl<B: FitsBytes<R>, R: BytesRepr, const HEAD: usize, const TAIL: usize> fmt::Display
  for Abbr<'_, FixedHash<B, R>, HEAD, TAIL>
{
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    fmt::Display::fmt(
      &Abbr::<FixedBytes<B, R>, HEAD, TAIL>::new(self.0.as_fixed_bytes()),
      f,
    )
  }
}

impl<B: FitsBytes<R>, R: BytesRepr, const HEAD: usize, const TAIL: usize> fmt::Debug
  for Abbr<'_, FixedHash<B, R>, HEAD, TAIL>
{
  #[inline]
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    fmt::Display::fmt(self, f)
  }
}
