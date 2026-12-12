//! Compile-time fixed-width hexadecimal literals [`b!`](crate::b) and [`h!`](crate::h).
//!
//! Each expansion defines a unit type carrying the literal source text in [`LiteralText`] and
//! evaluates [`BytesLiteral::VALUE`] (for `b!`) or [`HashLiteral::VALUE`] (for `h!`) at compile
//! time, so invalid digits, wrong lengths, and partial-width high-bit overflows fail to compile.

use super::{
  FitsBytes, FixedBytes,
  repr::{self, decode_hex_nibble, next_hex_byte},
};
use crate::{FixedHash, decimal::LiteralText, integer::byte_count};

/// The value of the literal `T` of [`b!`](crate::b) in this type, implemented by
/// [`FixedBytes`](crate::FixedBytes) over every inline storage.
///
/// It is public because the expansion names it from another crate. It is not part of the API, and
/// may change in any release.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
  message = "`b!` writes a `FixedBytes` in an inline storage",
  note = "use `h!` for `FixedHash`, or convert an inline literal for a heap storage"
)]
pub trait BytesLiteral<T>: Sized {
  /// The value parsed from the text of `T`. An invalid literal fails to compile.
  const VALUE: Self;
}

/// The value of the literal `T` of [`h!`](crate::h) in this type, implemented by
/// [`FixedHash`](crate::FixedHash) over every inline storage.
///
/// It is public because the expansion names it from another crate. It is not part of the API, and
/// may change in any release.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
  message = "`h!` writes a `FixedHash` in an inline storage",
  note = "use `b!` for `FixedBytes`, or convert an inline literal for a heap storage"
)]
pub trait HashLiteral<T>: Sized {
  /// The value parsed from the text of `T`. An invalid literal fails to compile.
  const VALUE: Self;
}

/// What was wrong with a `b!` or `h!` literal token for its target type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LiteralKind {
  /// Not a string literal or `0x`-prefixed hexadecimal integer literal.
  NotHexLiteral,
  /// Hexadecimal digit count (excluding `_`) does not equal `2 * BYTES`.
  Length,
  /// Contains a byte that is neither an ASCII hexadecimal digit nor `_`.
  InvalidDigit,
  /// Sets one or more unused bits above `Bits` (when `Bits % 8 != 0`).
  Overflow,
}

/// Fails compile-time constant evaluation of a `b!` or `h!` literal with the message of `kind`.
#[track_caller]
const fn reject(kind: LiteralKind) -> ! {
  match kind {
    LiteralKind::NotHexLiteral => {
      panic!("the literal is not a hexadecimal string or hex integer literal")
    }
    LiteralKind::Length => panic!("hex string length does not match type width"),
    LiteralKind::InvalidDigit => panic!("hex string contains a non-hexadecimal character"),
    LiteralKind::Overflow => panic!("hex string sets bits above the bit width of the type"),
  }
}

/// Strips the outer string quotes (`"..."`, `r"..."`, `r#"..."#`) or unquoted `0x` hex integer
/// prefix from `stringify!($literal)`. Returns `(inner_bytes, was_string_literal)`.
const fn strip_literal_wrapper(bytes: &[u8]) -> Option<(&[u8], bool)> {
  match bytes {
    [b'"', inner @ .., b'"'] => Some((inner, true)),
    [b'r', rest @ ..] => {
      let mut hashes = 0usize;
      while hashes < rest.len() && rest[hashes] == b'#' {
        hashes += 1;
      }
      if rest.len() < hashes.saturating_mul(2).saturating_add(2) {
        return None;
      }
      if rest[hashes] != b'"' || rest[rest.len() - hashes - 1] != b'"' {
        return None;
      }
      let mut k = 0;
      while k < hashes {
        if rest[rest.len() - 1 - k] != b'#' {
          return None;
        }
        k += 1;
      }
      let (_, after_open) = rest.split_at(hashes + 1);
      let (inner, _) = after_open.split_at(after_open.len() - hashes - 1);
      Some((inner, true))
    }
    [b'0', b'x', rest @ ..] => Some((rest, false)),
    _ => None,
  }
}

/// Validates the stringified literal token `text` for a fixed-width sequence of `bits` bits,
/// returning the slice of hex digits and optional `_` visual separators.
const fn check_literal(text: &str, bits: u32) -> Result<&[u8], LiteralKind> {
  let (raw, is_str) = match strip_literal_wrapper(text.as_bytes()) {
    Some(parts) => parts,
    None => return Err(LiteralKind::NotHexLiteral),
  };
  let digits = if is_str {
    match raw {
      [b'0', b'x' | b'X', rest @ ..] => rest,
      bytes => bytes,
    }
  } else {
    raw
  };
  let mut count = 0u64;
  let mut has_sep = false;
  let mut i = 0;
  while i < digits.len() {
    let b = digits[i];
    if decode_hex_nibble(b).is_some() {
      count += 1;
    } else if b == b'_' {
      has_sep = true;
    } else {
      return Err(LiteralKind::InvalidDigit);
    }
    i += 1;
  }
  let expected = 2 * (bits.div_ceil(8) as u64);
  if count != expected {
    return Err(LiteralKind::Length);
  }
  if expected == 0 && has_sep {
    return Err(LiteralKind::InvalidDigit);
  }
  if expected >= 2 {
    let rem = bits % 8;
    if rem != 0 {
      let (first, _) = next_hex_byte(digits, 0);
      if (first >> rem) != 0 {
        return Err(LiteralKind::Overflow);
      }
    }
  }
  Ok(digits)
}

macro_rules! native_bytes_literals {
  ($($native:ident => $mod_name:ident),+ $(,)?) => {$(
    impl<B: FitsBytes<$native>, T: LiteralText> BytesLiteral<T> for FixedBytes<B, $native> {
      const VALUE: Self = match check_literal(T::TEXT, B::U32) {
        Ok(digits) => Self::wrap(repr::$mod_name::from_hex_digits_sep(digits)),
        Err(kind) => reject(kind),
      };
    }
  )+};
}

native_bytes_literals!(
  u8 => native_u8,
  u16 => native_u16,
  u32 => native_u32,
  u64 => native_u64,
  u128 => native_u128,
);

macro_rules! array_bytes_literals {
  ($($limb:ident => $mod_name:ident),+ $(,)?) => {$(
    impl<B: FitsBytes<[$limb; N]>, T: LiteralText, const N: usize> BytesLiteral<T>
      for FixedBytes<B, [$limb; N]>
    {
      const VALUE: Self = match check_literal(T::TEXT, B::U32) {
        Ok(digits) => Self::wrap(repr::$mod_name::from_hex_digits_sep(
          digits,
          byte_count(B::U32),
        )),
        Err(kind) => reject(kind),
      };
    }
  )+};
}

array_bytes_literals!(
  u8 => array_u8,
  u16 => array_u16,
  u32 => array_u32,
  u64 => array_u64,
  u128 => array_u128,
);

impl<B, R, T> HashLiteral<T> for FixedHash<B, R>
where
  FixedBytes<B, R>: BytesLiteral<T>,
{
  const VALUE: Self = Self::from_fixed_bytes(<FixedBytes<B, R> as BytesLiteral<T>>::VALUE);
}

/// A compile-time [`FixedBytes`](crate::FixedBytes) hexadecimal literal.
///
/// `b!` parses a string literal (`"0xa905_9cbb"`, `"a9059cbb"`) or a `0x`-prefixed hexadecimal
/// integer literal (`0xa905_9cbb`), ignoring `_` visual separators, at compile time into any
/// [`FixedBytes`](crate::FixedBytes) over an inline storage. Its target type comes from context or
/// from an explicit `as Type` annotation.
///
/// The number of hexadecimal digits (excluding `_`) must equal `2 * BYTES` (`""`, `"0x"`, and
/// `"0X"` are valid for `0`-bit widths), every character must be an ASCII hexadecimal digit or
/// `_`, and any unused high bits above `Bits` (when `Bits` is not a multiple of 8) must be zero.
/// Any violation is a compile-time error (`E0080`).
///
/// ```
/// use numo::{B32, B160, FixedBytes, b, typenum::{U0, U12}};
///
/// const TRANSFER_SIG: B32 = b!("0xa905_9cbb");
/// const SAME_SIG: B32 = b!(0xa905_9cbb);
/// assert_eq!(TRANSFER_SIG, SAME_SIG);
/// assert_eq!(TRANSFER_SIG.to_be_bytes(), [0xa9, 0x05, 0x9c, 0xbb]);
///
/// let empty: FixedBytes<U0> = b!("");
/// assert!(empty.is_zero());
///
/// let twelve = b!("0x0a_bc" as FixedBytes<U12>);
/// assert_eq!(twelve.to_be_bytes(), [0x0a, 0xbc]);
///
/// let raw = b!("0000000000000000000000000000000000000001" as B160);
/// assert_eq!(raw.byte(19), 1);
/// ```
///
/// An invalid digit, wrong length, or high-bit overflow fails to compile:
///
/// ```compile_fail
/// use numo::{B32, b};
///
/// const BAD: B32 = b!("0xdeadbeeg");
/// let _ = BAD;
/// ```
#[macro_export]
macro_rules! b {
  ($literal:literal $(as $ty:ty)?) => {
    $crate::b!(@text $crate::__private::stringify!($literal) $(, $ty)?)
  };
  (@text $text:expr) => {{
    struct __Literal;
    impl $crate::__private::LiteralText for __Literal {
      const TEXT: &'static $crate::__private::str = $text;
    }
    <_ as $crate::__private::BytesLiteral<__Literal>>::VALUE
  }};
  (@text $text:expr, $ty:ty) => {{
    // Name `$ty` outside the inner blocks so a caller's own `__Literal` type is never shadowed,
    // evaluate eagerly in a `const _` item during checking, and return via `Typed` so borrows
    // remain promotable to `&'static`.
    const _: $ty = $crate::b!(@text $text);
    $crate::__private::Typed::<$ty> {
      value: $crate::b!(@text $text),
    }
    .value
  }};
}

/// A compile-time [`FixedHash`](crate::FixedHash) hexadecimal literal.
///
/// `h!` parses a string literal (`"0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045"`,
/// `"d8dA6BF26964aF9D7eEd9e03E53415D37aA96045"`) or a `0x`-prefixed hexadecimal integer literal
/// (`0xdead_beef`), ignoring `_` visual separators, at compile time into any
/// [`FixedHash`](crate::FixedHash) over an inline storage. Its target type comes from context or
/// from an explicit `as Type` annotation.
///
/// The number of hexadecimal digits (excluding `_`) must equal `2 * BYTES` (`""`, `"0x"`, and
/// `"0X"` are valid for `0`-bit widths), every character must be an ASCII hexadecimal digit or
/// `_`, and any unused high bits above `Bits` (when `Bits` is not a multiple of 8) must be zero.
/// Any violation is a compile-time error (`E0080`).
///
/// ```
/// use numo::{H20, H32, H160, h};
///
/// const VITALIK: H160 = h!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
/// assert_eq!(VITALIK.abbr().to_string(), "0xd8da6bf2..7aa96045");
///
/// const TAG: H32 = h!(0xdead_beef);
/// assert_eq!(TAG.to_be_bytes(), [0xde, 0xad, 0xbe, 0xef]);
///
/// let prefix = h!("0x0a_bcde" as H20);
/// assert_eq!(prefix.to_be_bytes(), [0x0a, 0xbc, 0xde]);
/// ```
///
/// A partial-width literal that sets bits above `Bits` fails to compile:
///
/// ```compile_fail
/// use numo::{H20, h};
///
/// const OVER: H20 = h!("0x1abcde");
/// let _ = OVER;
/// ```
#[macro_export]
macro_rules! h {
  ($literal:literal $(as $ty:ty)?) => {
    $crate::h!(@text $crate::__private::stringify!($literal) $(, $ty)?)
  };
  (@text $text:expr) => {{
    struct __Literal;
    impl $crate::__private::LiteralText for __Literal {
      const TEXT: &'static $crate::__private::str = $text;
    }
    <_ as $crate::__private::HashLiteral<__Literal>>::VALUE
  }};
  (@text $text:expr, $ty:ty) => {{
    // Name `$ty` outside the inner blocks so a caller's own `__Literal` type is never shadowed,
    // evaluate eagerly in a `const _` item during checking, and return via `Typed` so borrows
    // remain promotable to `&'static`.
    const _: $ty = $crate::h!(@text $text);
    $crate::__private::Typed::<$ty> {
      value: $crate::h!(@text $text),
    }
    .value
  }};
}
