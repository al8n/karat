//! The integer literal [`n!`](crate::n): the macro, the hidden trait that its expansion names, its
//! implementations for the inline integers and the native integers, and the messages of a literal
//! that its type does not hold.
//!
//! The expansion follows [`dec!`](crate::dec): it defines a unit type that carries the text of the
//! literal in [`LiteralText`], and reads the value from [`IntegerLiteral`], which [`Uint`],
//! [`Int`], [`NonZeroUint`], [`NonZeroInt`] and [`FixedBits`] over every inline storage, the ten
//! native integers `u8` to `u128` and `i8` to `i128`, and [`Wrapping`] and [`Saturating`] of any of
//! them implement for every such text. The type comes from the context or after `as`, and the text
//! is read when the crate is compiled.

use core::num::{IntErrorKind, NonZero, ParseIntError};

use typenum::{U8, U16, U32, U64, U128};

use super::{FixedBits, Int, NonZeroInt, NonZeroUint, Saturating, Uint, Wrapping};
use crate::{decimal::LiteralText, int, width::FitsBits};

/// The value of the literal `T` of [`n!`](crate::n) in this type, implemented by
/// [`Uint`](crate::Uint), [`Int`](crate::Int), [`NonZeroUint`](crate::NonZeroUint),
/// [`NonZeroInt`](crate::NonZeroInt) and [`FixedBits`](crate::FixedBits) over every inline storage,
/// by `u8` to `u128` and `i8` to `i128`, and by [`Wrapping`](crate::Wrapping) and
/// [`Saturating`](crate::Saturating) of any type that implements it.
///
/// It is public because the expansion names it from another crate. It is not part of the API, and
/// may change in any release.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
  message = "`n!` writes an integer in an inline storage",
  note = "a heap integer is converted from an inline one, as in `n!(5 as u256).widen()`"
)]
pub trait IntegerLiteral<T>: Sized {
  /// The value that this type reads from the text of `T`. A text that it rejects fails to compile,
  /// with the message of its kind.
  const VALUE: Self;
}

/// What was wrong with the text of an integer literal for its target type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
  /// Not an unsuffixed integer literal in decimal, hexadecimal, octal or binary.
  NotAnInteger,
  /// A `-` sign before an integer literal for an unsigned type (`-0` included).
  Negative,
  /// Outside the `Bits`-bit range of the target type.
  OutOfRange,
  /// Zero for a non-zero integer type.
  Zero,
}

/// Fails the evaluation of a literal's constant with the message of `kind`.
///
/// A literal reaches it only while the compiler evaluates the literal's constant, and
/// `#[track_caller]` makes the compiler report that constant, and not this function.
#[track_caller]
pub(crate) const fn reject(kind: Kind) -> ! {
  match kind {
    Kind::NotAnInteger => panic!("the literal is not an integer"),
    Kind::Negative => panic!("the integer literal is negative, and the type is unsigned"),
    Kind::OutOfRange => panic!("the integer literal is out of range of the type"),
    Kind::Zero => panic!("the integer literal is zero, and the type is non-zero"),
  }
}

/// Returns `true` if `byte` is an ASCII digit of `radix` (2, 8, 10 or 16).
#[inline]
const fn is_digit(byte: u8, radix: u32) -> bool {
  match radix {
    2 => matches!(byte, b'0'..=b'1'),
    8 => matches!(byte, b'0'..=b'7'),
    10 => byte.is_ascii_digit(),
    16 => byte.is_ascii_hexdigit(),
    _ => false,
  }
}

/// Splits `text` into whether it had a leading `-`, the radix of its prefix (`0x`, `0o`, `0b` or
/// decimal), and the slice of digits and `_` separators after any prefix. Rejects every byte that
/// is neither a digit of the radix nor `_`, a decimal text starting with `_`, and a text with no
/// digit.
pub(crate) const fn split(text: &str) -> Result<(bool, u32, &[u8]), Kind> {
  let (negative, rest) = match text.as_bytes() {
    [b'-', rest @ ..] => (true, rest),
    bytes => (false, bytes),
  };
  let (radix, digits) = match rest {
    [b'0', b'x', digits @ ..] => (16, digits),
    [b'0', b'o', digits @ ..] => (8, digits),
    [b'0', b'b', digits @ ..] => (2, digits),
    // In Rust, a decimal integer literal starts with an ASCII digit, never `_`.
    [b'0'..=b'9', ..] => (10, rest),
    _ => return Err(Kind::NotAnInteger),
  };
  let mut has_digit = false;
  let mut i = 0;
  while i < digits.len() {
    let byte = digits[i];
    if is_digit(byte, radix) {
      has_digit = true;
    } else if byte != b'_' {
      return Err(Kind::NotAnInteger);
    }
    i += 1;
  }
  if has_digit {
    Ok((negative, radix, digits))
  } else {
    Err(Kind::NotAnInteger)
  }
}

/// Reads `digits` of `radix`, skipping `_`, into a `u128`, or returns `Err(Kind::OutOfRange)` if
/// the magnitude exceeds `u128::MAX`.
const fn parse_u128(digits: &[u8], radix: u32) -> Result<u128, Kind> {
  let mut value: u128 = 0;
  let mut i = 0;
  while i < digits.len() {
    let byte = digits[i];
    if byte != b'_' {
      let digit = match (byte as char).to_digit(radix) {
        Some(digit) => digit as u128,
        None => return Err(Kind::NotAnInteger),
      };
      value = match value.checked_mul(radix as u128) {
        Some(product) => match product.checked_add(digit) {
          Some(sum) => sum,
          None => return Err(Kind::OutOfRange),
        },
        None => return Err(Kind::OutOfRange),
      };
    }
    i += 1;
  }
  Ok(value)
}

/// Maps a `ParseIntError` from `parse_magnitude` to [`Kind`].
#[inline]
const fn map_parse_error(error: ParseIntError) -> Kind {
  match error.kind() {
    IntErrorKind::PosOverflow | IntErrorKind::NegOverflow => Kind::OutOfRange,
    _ => Kind::NotAnInteger,
  }
}

/// Implements [`IntegerLiteral`] for [`Uint`], [`Int`], [`NonZeroUint`] and [`NonZeroInt`] over
/// each native integer storage, and for the ten native integers themselves.
macro_rules! native_literals {
  ($($uint:ident, $int:ident, $bits:ident: $parse_uint:ident, $parse_int:ident);+ $(;)?) => {$(
    pub(crate) const fn $parse_uint<B: FitsBits<$uint>>(text: &str) -> Result<Uint<B, $uint>, Kind>
    {
      let (negative, radix, digits) = match split(text) {
        Ok(parts) => parts,
        Err(kind) => return Err(kind),
      };
      if negative {
        return Err(Kind::Negative);
      }
      let magnitude = match parse_u128(digits, radix) {
        Ok(magnitude) => magnitude,
        Err(kind) => return Err(kind),
      };
      if magnitude <= int::$uint::max_of_bits(B::U32) as u128 {
        Ok(Uint::wrap(magnitude as $uint))
      } else {
        Err(Kind::OutOfRange)
      }
    }

    pub(crate) const fn $parse_int<B: FitsBits<$int>>(text: &str) -> Result<Int<B, $int>, Kind> {
      let (negative, radix, digits) = match split(text) {
        Ok(parts) => parts,
        Err(kind) => return Err(kind),
      };
      let magnitude = match parse_u128(digits, radix) {
        Ok(magnitude) => magnitude,
        Err(kind) => return Err(kind),
      };
      // Check the magnitude against the bound of its sign before converting to `$int`: the
      // magnitude of `MIN` at the full width (`2^(BITS - 1)`) exceeds `$int::MAX`, and at zero
      // bits `min_of_bits(0)` is zero, with no `bits - 1`.
      if negative {
        if magnitude <= int::$int::min_of_bits(B::U32).unsigned_abs() as u128 {
          Ok(Int::wrap((magnitude as $int).wrapping_neg()))
        } else {
          Err(Kind::OutOfRange)
        }
      } else if magnitude <= int::$int::max_of_bits(B::U32) as u128 {
        Ok(Int::wrap(magnitude as $int))
      } else {
        Err(Kind::OutOfRange)
      }
    }

    impl<B: FitsBits<$uint>, T: LiteralText> IntegerLiteral<T> for Uint<B, $uint> {
      const VALUE: Self = match $parse_uint::<B>(T::TEXT) {
        Ok(value) => value,
        Err(kind) => reject(kind),
      };
    }

    impl<B: FitsBits<$int>, T: LiteralText> IntegerLiteral<T> for Int<B, $int> {
      const VALUE: Self = match $parse_int::<B>(T::TEXT) {
        Ok(value) => value,
        Err(kind) => reject(kind),
      };
    }

    impl<B: FitsBits<$uint>, T: LiteralText> IntegerLiteral<T> for NonZeroUint<B, NonZero<$uint>> {
      const VALUE: Self = match $parse_uint::<B>(T::TEXT) {
        Ok(value) => match Self::new(value) {
          Some(nonzero) => nonzero,
          None => reject(Kind::Zero),
        },
        Err(kind) => reject(kind),
      };
    }

    impl<B: FitsBits<$int>, T: LiteralText> IntegerLiteral<T> for NonZeroInt<B, NonZero<$int>> {
      const VALUE: Self = match $parse_int::<B>(T::TEXT) {
        Ok(value) => match Self::new(value) {
          Some(nonzero) => nonzero,
          None => reject(Kind::Zero),
        },
        Err(kind) => reject(kind),
      };
    }

    impl<T: LiteralText> IntegerLiteral<T> for $uint {
      const VALUE: Self = <Uint<$bits, $uint> as IntegerLiteral<T>>::VALUE.value();
    }

    impl<T: LiteralText> IntegerLiteral<T> for $int {
      const VALUE: Self = <Int<$bits, $int> as IntegerLiteral<T>>::VALUE.value();
    }
  )+};
}

native_literals!(
  u8, i8, U8: parse_native_u8, parse_native_i8;
  u16, i16, U16: parse_native_u16, parse_native_i16;
  u32, i32, U32: parse_native_u32, parse_native_i32;
  u64, i64, U64: parse_native_u64, parse_native_i64;
  u128, i128, U128: parse_native_u128, parse_native_i128;
);

/// Implements [`IntegerLiteral`] for [`Uint`], [`Int`], [`NonZeroUint`] and [`NonZeroInt`] over
/// the limb arrays of each limb type.
macro_rules! array_literals {
  ($($limb:ident, $layer:ident: $parse_uint:ident, $parse_int:ident);+ $(;)?) => {$(
    pub(crate) const fn $parse_uint<B: FitsBits<[$limb; N]>, const N: usize>(
      text: &str,
    ) -> Result<Uint<B, [$limb; N]>, Kind> {
      let (negative, radix, digits) = match split(text) {
        Ok(parts) => parts,
        Err(kind) => return Err(kind),
      };
      if negative {
        return Err(Kind::Negative);
      }
      match int::unsigned::$layer::parse_magnitude::<N, true>(digits, radix, B::U32, false, false) {
        Ok(limbs) => Ok(Uint::wrap(limbs)),
        Err(error) => Err(map_parse_error(error)),
      }
    }

    pub(crate) const fn $parse_int<B: FitsBits<[$limb; N]>, const N: usize>(
      text: &str,
    ) -> Result<Int<B, [$limb; N]>, Kind> {
      let (negative, radix, digits) = match split(text) {
        Ok(parts) => parts,
        Err(kind) => return Err(kind),
      };
      // Zero bits hold only zero, the one magnitude below `2^0`.
      let bits = B::U32;
      let (limit, power) = if bits == 0 {
        (0, false)
      } else {
        (bits - 1, negative)
      };
      match int::unsigned::$layer::parse_magnitude::<N, true>(digits, radix, limit, power, negative)
      {
        Ok(magnitude) if negative => Ok(Int::wrap(int::signed::$layer::wrapping_neg(&magnitude))),
        Ok(magnitude) => Ok(Int::wrap(magnitude)),
        Err(error) => Err(map_parse_error(error)),
      }
    }

    impl<B: FitsBits<[$limb; N]>, T: LiteralText, const N: usize> IntegerLiteral<T>
      for Uint<B, [$limb; N]>
    {
      const VALUE: Self = match $parse_uint::<B, N>(T::TEXT) {
        Ok(value) => value,
        Err(kind) => reject(kind),
      };
    }

    impl<B: FitsBits<[$limb; N]>, T: LiteralText, const N: usize> IntegerLiteral<T>
      for Int<B, [$limb; N]>
    {
      const VALUE: Self = match $parse_int::<B, N>(T::TEXT) {
        Ok(value) => value,
        Err(kind) => reject(kind),
      };
    }

    impl<B: FitsBits<[$limb; N]>, T: LiteralText, const N: usize> IntegerLiteral<T>
      for NonZeroUint<B, [$limb; N]>
    {
      const VALUE: Self = match $parse_uint::<B, N>(T::TEXT) {
        Ok(value) => match Self::new(value) {
          Some(nonzero) => nonzero,
          None => reject(Kind::Zero),
        },
        Err(kind) => reject(kind),
      };
    }

    impl<B: FitsBits<[$limb; N]>, T: LiteralText, const N: usize> IntegerLiteral<T>
      for NonZeroInt<B, [$limb; N]>
    {
      const VALUE: Self = match $parse_int::<B, N>(T::TEXT) {
        Ok(value) => match Self::new(value) {
          Some(nonzero) => nonzero,
          None => reject(Kind::Zero),
        },
        Err(kind) => reject(kind),
      };
    }
  )+};
}

array_literals!(
  u64, b64: parse_array_u64, parse_array_i64;
  u8, b8: parse_array_u8, parse_array_i8;
  u16, b16: parse_array_u16, parse_array_i16;
  u32, b32: parse_array_u32, parse_array_i32;
  u128, b128: parse_array_u128, parse_array_i128;
);

impl<T: IntegerLiteral<L>, L> IntegerLiteral<L> for Wrapping<T> {
  const VALUE: Self = Self(T::VALUE);
}

impl<T: IntegerLiteral<L>, L> IntegerLiteral<L> for Saturating<T> {
  const VALUE: Self = Self(T::VALUE);
}

impl<B, R, L> IntegerLiteral<L> for FixedBits<B, R>
where
  Uint<B, R>: IntegerLiteral<L>,
{
  const VALUE: Self = Self::from_uint(<Uint<B, R> as IntegerLiteral<L>>::VALUE);
}

/// An integer literal, read and checked when the crate is compiled.
///
/// `n!(1_000)` reads one Rust integer token (with an optional `-` before it) at the width `Bits`
/// when the crate is compiled, and produces a constant, so the macro works in a `const`, in a
/// `static` and in a `const fn`. Its type comes from the context, or is written after `as`, as in
/// `n!(0xffff_ffff as u256)` — no suffix on the token names a type (where `bnum`'s `n!` takes a
/// suffix), and `n!(1.5)` is not a decimal: [`dec!`](crate::dec) writes decimals. Beside an
/// operator or a comparison, on either side, write `as Type`, as in `x + n!(5 as u256)` or
/// `x < n!(5 as u256)`: the integers implement each binary operator for both a value and a
/// reference (`Add<Self>` and `Add<&Self>`) and compare with the twelve native integers, so an
/// operator or a comparison does not fix a single type for the literal, while a method taking
/// `&Self`, such as `x.checked_add(&n!(5))`, does.
///
/// ```
/// use numo::{NonZeroU7, i7, i24, n, u7, u256};
///
/// const P: u256 = n!(
///   0xffff_ffff_0000_0001_0000_0000_0000_0000_0000_0000_ffff_ffff_ffff_ffff_ffff_ffff
/// );
/// assert!(P > u128::MAX);
///
/// let step: i24 = n!(-1_000);
/// assert_eq!(step.to_string(), "-1000");
///
/// let x: u7 = n!(100);
/// assert_eq!(x.checked_add(&n!(5)), Some(n!(105 as u7)));
/// assert_eq!(x + n!(0b1010 as u7), n!(110 as u7));
///
/// const MIN_7: i7 = n!(-0x40);
/// assert_eq!(MIN_7, i7::MIN);
/// const FIVE: NonZeroU7 = n!(5);
/// assert_eq!(x / FIVE, n!(20 as u7));
/// assert_eq!(n!(0o77 as u64), 63u64);
/// ```
///
/// A literal outside the range of its type fails to compile, here `128` in an unsigned 7-bit
/// integer:
///
/// ```compile_fail
/// use numo::{n, u7};
///
/// const OVER: u7 = n!(128);
/// assert_eq!(OVER.value(), 128);
/// ```
///
/// # Literals
///
/// The macro reads one Rust integer token, with an optional `-` before it: decimal digits, or a
/// lowercase radix prefix `0x`, `0o` or `0b` with the digits of its radix, and `_` separators
/// between or after digits (and after a radix prefix), as in `1_000`, `0xff_ff`, `0b_1010` and
/// `-0x80`. A float (`1.5`, `1e3`), a string, a character, a boolean, or a number with a suffix
/// (`5u8`, or `0X1F`, which Rust lexes as `0` with the suffix `X1F`) is not an integer, and `+5`
/// is not a literal token.
///
/// A macro that passes a literal on to `n!` as one `literal` fragment passes its text as it was
/// written, so a minus sign with a space after it (`- 5`) is not an integer there. Pass the number
/// without its sign, and write the sign in the macro, as in `n!(-$number)`.
///
/// # The type
///
/// [`Uint`](crate::Uint), [`Int`](crate::Int), [`NonZeroUint`](crate::NonZeroUint),
/// [`NonZeroInt`](crate::NonZeroInt) and [`FixedBits`](crate::FixedBits) over every inline storage
/// (the five native integer storages and the arrays of the five limb types) implement the literal,
/// and so do the ten native integers `u8` to `u128` and `i8` to `i128` — so that a macro or an
/// alias that may be either a native integer or a wide integer writes one form (though the
/// language's own literal is shorter when the type is known to be native) — and
/// [`Wrapping`](crate::Wrapping) and [`Saturating`](crate::Saturating) of any of those types.
///
/// The context gives the literal its type in a `const`, a `static`, a `let` with a type, a
/// function argument, a struct, tuple or enum field, the return expression of a function, and an
/// `&Self` operand of a method, as in `x.checked_add(&n!(5))`. It gives none with no expected
/// type, as the receiver of a method, in code generic over the integer, and beside an operator or
/// a comparison on either side (including on [`FixedBits`](crate::FixedBits),
/// [`Wrapping`](crate::Wrapping) and [`Saturating`](crate::Saturating)): write `as Type` there.
///
/// The type after `as` is written out: `Self` and a type parameter of the enclosing item do not
/// compile there, because the macro names the type in a constant item of its own. Without `as`, a
/// literal in a function that returns `Self` takes that type.
///
/// ```
/// use numo::{Wrapping, b256, n, u7};
///
/// let count: u7 = n!(100);
/// assert_eq!(count.checked_add(&n!(20)), Some(n!(120 as u7)));
/// let sum = count + n!(7 as u7);
/// assert!(count < sum && sum == n!(107 as u7));
///
/// const WRAP: Wrapping<u7> = n!(100);
/// assert_eq!(WRAP + n!(30 as Wrapping<u7>), n!(2 as Wrapping<u7>));
///
/// const MASK: b256 = n!(0xff);
/// assert_eq!(MASK & n!(0x0f as b256), n!(0x0f as b256));
/// ```
///
/// Without the type of the binding, the literal has none:
///
/// ```compile_fail
/// use numo::n;
///
/// let count = n!(100);
/// let _ = count;
/// ```
///
/// Nor has an operand beside an operator without `as`:
///
/// ```compile_fail
/// use numo::{n, u7};
///
/// let count: u7 = n!(100);
/// let sum = count + n!(7);
/// assert_eq!(sum, u7::new(107));
/// ```
///
/// A literal is a constant, and an integer over a heap storage, which allocates, has none. Write
/// the literal in an inline type and convert it, as in `n!(5 as u256).widen()` (see
/// [Heap storages](crate::Uint#heap-storages)).
///
/// # Errors
///
/// A literal that its type does not hold is a compile error, with one of four messages:
///
/// - `the literal is not an integer`, for a float, a string, a character, a boolean, or a number
///   with a suffix (`5u8`, `0X1F`);
/// - `the integer literal is negative, and the type is unsigned`, for `-` before a number on
///   [`Uint`](crate::Uint), [`NonZeroUint`](crate::NonZeroUint), [`FixedBits`](crate::FixedBits)
///   or `u8` to `u128`, `-0` included;
/// - `the integer literal is out of range of the type`, for a value outside the range of `Bits`
///   bits (a hexadecimal literal such as `0xff` is the value 255, which is out of range of `i7`
///   and of `Int<U8>`, as in Rust);
/// - `the integer literal is zero, and the type is non-zero`, for zero on
///   [`NonZeroUint`](crate::NonZeroUint) or [`NonZeroInt`](crate::NonZeroInt).
///
/// When the error is reported depends on where the literal stands:
///
/// - In a `const` or a `static` item, and with `as Type` anywhere, it is reported when the code is
///   checked, so `cargo check` and an editor show it.
/// - In a function body without `as Type`, it is reported when the code of that function is
///   generated: `cargo build`, `cargo test`, `cargo run` and the doctests report it, and
///   `cargo check` and Clippy do not.
/// - In a library, the code of a function that is generated in the crates that call it, such as a
///   generic one, may be generated only there, so the error may be reported only when such a crate
///   is built.
///
/// In library code, and wherever the check should report it, write `as Type` or a `const` item. A
/// literal that its type does not hold is a compile error in every build that produces code, and
/// never reaches run time.
///
/// # Cost
///
/// For the compiler, each literal is a type, an impl, one trait selection and one evaluation of
/// the parser, and a literal with `as Type` is two of each. A table of thousands of values is
/// better parsed once from text, and a table of wide values kept in a `static` so that each use
/// does not copy a large `const`. A literal that fills 65536 bits takes what a `from_str_radix`
/// constant of that size takes (see [Text](crate::Uint#text)).
#[macro_export]
macro_rules! n {
  (- $literal:literal $(as $ty:ty)?) => {
    $crate::n!(
      @text $crate::__private::concat!("-", $crate::__private::stringify!($literal)) $(, $ty)?
    )
  };
  ($literal:literal $(as $ty:ty)?) => {
    $crate::n!(@text $crate::__private::stringify!($literal) $(, $ty)?)
  };
  (@text $text:expr) => {{
    struct __Literal;
    impl $crate::__private::LiteralText for __Literal {
      const TEXT: &'static $crate::__private::str = $text;
    }
    <_ as $crate::__private::IntegerLiteral<__Literal>>::VALUE
  }};
  (@text $text:expr, $ty:ty) => {{
    // The items of an expansion are not hygienic, so the type is named only out here, where no
    // named item of the expansion is in scope: inside the inner blocks, a caller's `__Literal`
    // would be the expansion's. A constant item is evaluated when the code is checked, where a
    // constant that a function body names waits until the code of the function is generated:
    // this is what `as Type` is for. The value comes from a struct expression and not from a
    // call, which keeps a borrow of it promotable to `&'static`.
    const _: $ty = $crate::n!(@text $text);
    $crate::__private::Typed::<$ty> {
      value: $crate::n!(@text $text),
    }
    .value
  }};
}
