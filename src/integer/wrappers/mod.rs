//! The arithmetic wrappers [`Wrapping`] and [`Saturating`].
//!
//! Each wrapper fixes an overflow policy in its type, with the shape, public field and names of
//! [`core::num::Wrapping`] and [`core::num::Saturating`], and `#[repr(transparent)]` so that it has
//! the exact layout of `T`. Beyond the standard library's traits, each wrapper implements [`From`]
//! both ways with [`Uint`] and [`Int`], [`Borrow`], [`BorrowMut`], [`AsRef`] and [`AsMut`],
//! [`FromStr`], [`LowerExp`](fmt::LowerExp) and [`UpperExp`](fmt::UpperExp), compile-time literals
//! through [`n!`](crate::n), and transparent `Serialize` and `Deserialize` with the `serde`
//! feature.

use core::{
  borrow::{Borrow, BorrowMut},
  fmt,
  str::FromStr,
};

use super::{Int, Uint};

/// Intentionally wrapping arithmetic on `T`.
///
/// `Wrapping<T>` has the shape and the name of [`core::num::Wrapping`], with `#[repr(transparent)]`
/// and a public field so `Wrapping(x)` constructs it (including in `const` contexts) and `.0`
/// accesses or moves the inner value; it does not implement `Deref`.
///
/// Arithmetic operators on `Wrapping<Uint<B, R>>` and `Wrapping<Int<B, R>>` wrap modulo `2^Bits` in
/// every build, regardless of `overflow-checks`; shifts take a `u32` shift amount modulo `Bits`;
/// and division and remainder by zero still panic in every build with the messages of `T`. For the
/// native integers (`u8` to `u128` and `i8` to `i128`), use [`core::num::Wrapping`].
///
/// Beyond the standard library's traits on `core::num::Wrapping`, this wrapper implements:
///
/// - `From<T>` and `From<Wrapping<Uint<B, R>>> for Uint<B, R>` (and the same for [`Int`]);
/// - [`Borrow<T>`], [`BorrowMut<T>`], [`AsRef<T>`] and [`AsMut<T>`];
/// - [`FromStr`], [`LowerExp`](fmt::LowerExp) and [`UpperExp`](fmt::UpperExp) (while
///   [`Debug`](fmt::Debug) writes the inner value directly without `Wrapping(..)`, matching
///   `core::num::Wrapping`);
/// - compile-time integer literals through [`n!`](crate::n) whenever `T` supports them;
/// - transparent `Serialize` and `Deserialize` under the `serde` feature (the helper modules of
///   `numo::serde` take the integer itself).
///
/// ```
/// use numo::{Wrapping, n, u7, u256};
///
/// const FIVE: Wrapping<u256> = n!(5);
/// assert_eq!(FIVE.0, n!(5 as u256));
/// assert_eq!(format!("{FIVE:?} {FIVE:#x} {FIVE:e}"), "5 0x5 5e0");
///
/// let parsed: Wrapping<u7> = "127".parse().unwrap();
/// assert_eq!(u7::from(parsed), u7::MAX);
/// ```
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Wrapping<T>(
  /// The wrapped value.
  pub T,
);

/// Intentionally saturating arithmetic on `T`.
///
/// `Saturating<T>` has the shape and the name of [`core::num::Saturating`], with
/// `#[repr(transparent)]` and a public field so `Saturating(x)` constructs it (including in `const`
/// contexts) and `.0` accesses or moves the inner value; it does not implement `Deref`.
///
/// Arithmetic operators `+`, `-`, `*` and `/` on `Saturating<Uint<B, R>>` and
/// `Saturating<Int<B, R>>`, and unary `-` on `Saturating<Int<B, R>>`, clamp results that pass the
/// range of `Bits` bits to `MIN` or `MAX` in every build. Matching [`core::num::Saturating`], `%`
/// is the plain remainder of `T` (panicking on a zero divisor and, for [`Int`], on `MIN % -1`),
/// division by zero panics in every build, unary `-` is not implemented for [`Uint`], and shift
/// operators are not implemented. For the native integers (`u8` to `u128` and `i8` to `i128`), use
/// [`core::num::Saturating`].
///
/// Beyond the standard library's traits on `core::num::Saturating`, this wrapper implements:
///
/// - `From<T>` and `From<Saturating<Uint<B, R>>> for Uint<B, R>` (and the same for [`Int`]);
/// - [`Borrow<T>`], [`BorrowMut<T>`], [`AsRef<T>`] and [`AsMut<T>`];
/// - [`FromStr`], [`LowerExp`](fmt::LowerExp) and [`UpperExp`](fmt::UpperExp) (while
///   [`Debug`](fmt::Debug) writes the inner value directly without `Saturating(..)`, matching
///   `core::num::Saturating`);
/// - compile-time integer literals through [`n!`](crate::n) whenever `T` supports them;
/// - transparent `Serialize` and `Deserialize` under the `serde` feature (the helper modules of
///   `numo::serde` take the integer itself).
///
/// ```
/// use numo::{Saturating, i7, n, u256};
///
/// const TEN: Saturating<u256> = n!(10);
/// assert_eq!(TEN.0, n!(10 as u256));
/// assert_eq!(format!("{TEN:?} {TEN:#b} {TEN:E}"), "10 0b1010 1E1");
///
/// let parsed: Saturating<i7> = "-64".parse().unwrap();
/// assert_eq!(i7::from(parsed), i7::MIN);
/// ```
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Saturating<T>(
  /// The wrapped value.
  pub T,
);

/// Implements transparent formatting, `FromStr`, `From`, `Borrow`, `BorrowMut`, `AsRef` and `AsMut`
/// for a wrapper type.
macro_rules! wrapper_traits {
  ($wrapper:ident: $($format:ident),+ $(,)?) => {
    $(
      impl<T: fmt::$format> fmt::$format for $wrapper<T> {
        #[inline]
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
          fmt::$format::fmt(&self.0, f)
        }
      }
    )+

    impl<T: FromStr> FromStr for $wrapper<T> {
      type Err = T::Err;

      #[inline]
      fn from_str(src: &str) -> Result<Self, Self::Err> {
        T::from_str(src).map(Self)
      }
    }

    impl<T> From<T> for $wrapper<T> {
      #[inline]
      fn from(value: T) -> Self {
        Self(value)
      }
    }

    impl<B, R> From<$wrapper<Uint<B, R>>> for Uint<B, R> {
      #[inline]
      fn from(value: $wrapper<Self>) -> Self {
        value.0
      }
    }

    impl<B, R> From<$wrapper<Int<B, R>>> for Int<B, R> {
      #[inline]
      fn from(value: $wrapper<Self>) -> Self {
        value.0
      }
    }

    impl<T> Borrow<T> for $wrapper<T> {
      #[inline]
      fn borrow(&self) -> &T {
        &self.0
      }
    }

    impl<T> BorrowMut<T> for $wrapper<T> {
      #[inline]
      fn borrow_mut(&mut self) -> &mut T {
        &mut self.0
      }
    }

    impl<T> AsRef<T> for $wrapper<T> {
      #[inline]
      fn as_ref(&self) -> &T {
        &self.0
      }
    }

    impl<T> AsMut<T> for $wrapper<T> {
      #[inline]
      fn as_mut(&mut self) -> &mut T {
        &mut self.0
      }
    }
  };
}

wrapper_traits!(
  Wrapping: Debug, Display, Binary, Octal, LowerHex, UpperHex, LowerExp, UpperExp,
);
wrapper_traits!(
  Saturating: Debug, Display, Binary, Octal, LowerHex, UpperHex, LowerExp, UpperExp,
);
