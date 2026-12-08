//! The traits that [`Uint`] and [`Int`] implement for their storages, that the ten fixed-width
//! native integers (`u8` to `u128` and `i8` to `i128`) implement directly, and those of the
//! non-zero integers [`NonZeroUint`], [`NonZeroInt`] and [`core::num::NonZero`] of those ten
//! native integers.
//!
//! Zero, the limits and one reach generic code in two layers. The general layer, [`FixedInteger`]
//! (with `BITS` and `SIGNED`) and [`IntegerOne`], requires `Clone` but not `Copy` and has them as
//! the functions `zero`, `min_value`, `max_value` and `one`, which compute the values of the
//! inherent constants `ZERO`, `MIN`, `MAX` and `ONE` without reading them, so that it needs only
//! the storage trait and `Clone`; [`IntegerAssign`] adds the compound assignments for a storage
//! that holds the value in place. The const layer, [`ConstFixedInteger`] and [`ConstIntegerOne`],
//! adds `Copy` and the constants themselves, which a generic `const fn` can read. Every other item
//! of the traits mirrors the inherent item of the same name on [`Uint`] and [`Int`], which a
//! concrete inline type reaches without the trait, also in constant contexts. Generic code reaches
//! the items through the traits, which have one implementation for every storage of a kind and for
//! the ten fixed-width native integers: the bound `B: BitWidth` gives `Uint<B>` and `Int<B>` every
//! trait that their default storages implement.
//!
//! The ten fixed-width native integers `u8`, `u16`, `u32`, `u64`, `u128`, `i8`, `i16`, `i32`, `i64`
//! and `i128` (`usize` and `isize` are omitted because their bit width varies with the target)
//! implement the traits with the exact meaning of the full-width inline [`Uint`] or [`Int`] over
//! the same type:
//!
//! | Trait | `u8` to `u128` | `i8` to `i128` |
//! |---|---|---|
//! | [`FixedInteger`] | yes (`SIGNED = false`) | yes (`SIGNED = true`) |
//! | [`IntegerAssign`], [`ConstFixedInteger`] | yes | yes |
//! | [`IntegerOne`], [`ConstIntegerOne`] | yes | yes |
//! | [`NativeInteger`] | yes (`Native = Self`) | yes (`Native = Self`) |
//! | [`UnsignedFixedInteger`] | yes (`Signed = iN`) | — |
//! | [`SignedFixedInteger`] | — | yes (`Unsigned = uN`) |
//! | [`OverflowingOps`], [`CheckedOps`], [`WrappingOps`] | yes | yes |
//! | [`SaturatingOps`], [`StrictOps`], [`UncheckedOps`] | yes | yes |
//! | [`IntegerMath`], [`ExtendedGcd`], [`ModularOps`] | yes | yes |
//! | [`UnsignedMath`] / [`SignedMath`] | `UnsignedMath` | `SignedMath` |
//! | [`IntegerBits`], [`FieldOf`]`<Source>` (`>= BITS`) | yes | yes |
//! | [`UnsignedBits`] / [`SignedBits`] | `UnsignedBits` | `SignedBits` |
//! | [`IntegerBytes`], [`ByteArray`], [`FromByteArray`] | yes (`[u8; N]`) | yes (`[u8; N]`) |
//! | [`IntegerByteOrder`] | yes | yes |
//! | [`UnsignedDigits`] | yes | — |
//! | [`IntegerFloat`] | yes | yes |
//! | [`CheckedCastFrom`], [`BoundedCastFrom`] | yes | yes |
//! | [`WidenFrom`], [`TruncateFrom`] | yes | yes |
//! | [`IntegerNonZero`] | yes (`NonZero<uN>`) | yes (`NonZero<iN>`) |
//! | [`ArrayInteger`], [`FromLimbs`] | — (arrays) | — (arrays) |
//!
//! See [Method resolution on native integers](FixedInteger#method-resolution-on-native-integers)
//! for how inherent and `&self` trait methods interact on `uN`, `&uN`, `iN` and `&iN` (and on
//! `NonZero<uN>`, `&NonZero<uN>`, `NonZero<iN>` and `&NonZero<iN>`).
//!
//! The non-zero traits have the same two layers: [`FixedNonZero`], [`UnsignedNonZero`],
//! [`SignedNonZero`] and [`NonZeroLimits`] need neither `Copy` nor a constant, so that every storage
//! implements them, and [`ConstNonZeroLimits`] adds `Copy` and the limits as constants.
//! [`core::num::NonZero`] of `u8` to `u128` implements [`FixedNonZero`] (`Integer = uN`),
//! [`UnsignedNonZero`] (`Signed = NonZero<iN>`), [`NonZeroLimits`] and [`ConstNonZeroLimits`], and
//! [`core::num::NonZero`] of `i8` to `i128` implements [`FixedNonZero`] (`Integer = iN`),
//! [`SignedNonZero`] (`Unsigned = NonZero<uN>`), [`NonZeroLimits`] and [`ConstNonZeroLimits`], each
//! with the exact meaning of [`NonZeroUint`] or [`NonZeroInt`] over the same storage (and a checked
//! [`FixedNonZero::new_unchecked`] that panics on zero in every build with no `unsafe` code).
//! [`IntegerNonZero`] names the non-zero integer of an integer, which [`NonZeroOf`] abbreviates
//! (`NonZeroOf<u8>` is `core::num::NonZero<u8>`).
//!
//! [`FieldOf`]: crate::FieldOf
//! [`IntegerBytes`]: crate::IntegerBytes
//! [`ByteArray`]: crate::ByteArray
//! [`FromByteArray`]: crate::FromByteArray
//! [`IntegerByteOrder`]: crate::IntegerByteOrder
//! [`UnsignedDigits`]: crate::UnsignedDigits
//! [`IntegerFloat`]: crate::IntegerFloat
//! [`CheckedCastFrom`]: crate::CheckedCastFrom
//! [`BoundedCastFrom`]: crate::BoundedCastFrom
//! [`WidenFrom`]: crate::WidenFrom
//! [`TruncateFrom`]: crate::TruncateFrom

use core::{
  fmt::{Binary, Debug, Display, LowerExp, LowerHex, Octal, UpperExp, UpperHex},
  hash::Hash,
  iter::{Product, Sum},
  num::ParseIntError,
  ops::{
    Add, AddAssign, BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Div, DivAssign,
    Mul, MulAssign, Neg, Not, Rem, RemAssign, Shl, ShlAssign, Shr, ShrAssign, Sub, SubAssign,
  },
  str::FromStr,
};

use typenum::{IsGreater, IsNotEqual, NonZero, True, U1};

pub(super) use sealed::Sealed;

use super::{
  Int, NonZeroInt, NonZeroUint, TryNewError, Uint,
  arithmetic::{signed_one, unsigned_one},
  bytes::strict_limbs_slice,
  cast::limit,
  nonzero::{Absolute, Parts, Saturated, parse_signed, parse_unsigned, zero, zero_value},
  text::check_radix,
};
use crate::{
  layout::Token,
  width::{
    FillsRepr, FitsBits, InlineIntRepr, InlineUintRepr, IntCore, IntRepr, IntReprMut,
    NonZeroIntRepr, NonZeroUintRepr, UintCore, UintRepr, UintReprMut,
  },
};

mod sealed {
  /// Seals the integer traits: only [`Uint`](crate::Uint), [`Int`](crate::Int),
  /// [`NonZeroUint`](crate::NonZeroUint), [`NonZeroInt`](crate::NonZeroInt), `u8` to `u128`, `i8`
  /// to `i128` and [`core::num::NonZero`] of those ten integers implement them.
  pub trait Sealed {}

  impl<B, R> Sealed for crate::Uint<B, R> {}

  impl<B, R> Sealed for crate::Int<B, R> {}

  impl<B, R> Sealed for crate::NonZeroUint<B, R> {}

  impl<B, R> Sealed for crate::NonZeroInt<B, R> {}

  impl Sealed for u8 {}
  impl Sealed for u16 {}
  impl Sealed for u32 {}
  impl Sealed for u64 {}
  impl Sealed for u128 {}
  impl Sealed for i8 {}
  impl Sealed for i16 {}
  impl Sealed for i32 {}
  impl Sealed for i64 {}
  impl Sealed for i128 {}

  impl Sealed for core::num::NonZero<u8> {}
  impl Sealed for core::num::NonZero<u16> {}
  impl Sealed for core::num::NonZero<u32> {}
  impl Sealed for core::num::NonZero<u64> {}
  impl Sealed for core::num::NonZero<u128> {}
  impl Sealed for core::num::NonZero<i8> {}
  impl Sealed for core::num::NonZero<i16> {}
  impl Sealed for core::num::NonZero<i32> {}
  impl Sealed for core::num::NonZero<i64> {}
  impl Sealed for core::num::NonZero<i128> {}
}

/// An integer of a fixed number of bits: [`Uint`] and [`Int`] over a native integer, an array of
/// limbs or, with the `std` or the `alloc` feature or the `triomphe` feature, such an array in a
/// heap storage, and the ten fixed-width native integers `u8` to `u128` and `i8` to `i128` (`usize`
/// and `isize` are omitted because their bit width varies with the target).
///
/// [`BITS`](Self::BITS) gives the bit width and [`SIGNED`](Self::SIGNED) whether the type is signed
/// (`false` for [`Uint`] and `u8` to `u128`, `true` for [`Int`] and `i8` to `i128`, distinguishing
/// zero-bit [`Int`] from [`Uint`] even though both have `min_value() == zero()`).
/// [`zero`](Self::zero), [`min_value`](Self::min_value) and [`max_value`](Self::max_value) return
/// zero and the limits, the values of the inherent constants `ZERO` (`0` on native integers), `MIN`
/// and `MAX`, and have no inherent counterparts; the other constants and methods are the inherent
/// items of the same names on [`Uint`] and [`Int`], which a concrete inline type reaches without
/// this trait, also in constant contexts. This trait requires `Clone` rather than `Copy`, so
/// generic code bounded by it alone clones a value that it uses again; [`ConstFixedInteger`] adds
/// `Copy` and the constants `ZERO`, `MIN` and `MAX`. Generic code reaches the items through this
/// trait, which the bound `B: BitWidth` provides on `Uint<B>` and `Int<B>`; a method call needs
/// the trait in scope, while the constants are also inherent on [`Uint`] and [`Int`], as in
/// `Uint::<B>::MAX`. The supertraits give generic code the operators `+`, `-` and `*` and `Sum`,
/// which on overflow panic or wrap as `overflow-checks` decides, `/` and `%`, which panic on a zero
/// divisor and on overflow in every build, as for the native integers, the bitwise operators `!`,
/// `&`, `|` and `^`, and the shifts `<<` and `>>` by a `u32`, so that a literal amount, as in
/// `x << 3`, is a `u32` in code bounded by this trait alone; a concrete type takes every primitive
/// integer as the amount. They also give it the text: `FromStr`, whose error is
/// `core::num::ParseIntError`, as for the native integers, so that code bounded by
/// `FromStr<Err = ParseIntError>` takes them alike, the radix formats `Binary`, `Octal`,
/// `LowerHex` and `UpperHex`, and the exponent formats `LowerExp` and `UpperExp`. The compound
/// assignments are those of [`IntegerAssign`].
///
/// # Method resolution on native integers
///
/// The standard library's inherent arithmetic methods on `u8` to `u128` and `i8` to `i128` take
/// `self` and operands by value (such as `u8::checked_add(self, rhs: u8)`), whereas numo's integer
/// traits take `&self` and `&Self` references so wide integers are never copied silently:
///
/// - **Value receiver (`x: u8`)**: Rust probes inherent methods on `u8` before trait methods, so
///   `x.checked_add(1)` continues to call `u8::checked_add(self, u8)` even when [`CheckedOps`] is
///   in scope. To invoke the trait method on a value or reference explicitly, call it by qualified
///   path, as in `CheckedOps::checked_add(&x, &y)`.
/// - **Reference receiver (`x: &u8`)**: When a trait such as [`CheckedOps`] is imported, method
///   probing checks `&u8` before dereferencing to `u8`, matching
///   `<u8 as CheckedOps>::checked_add(&self, &u8)` first. Passing a value argument on a reference
///   receiver — such as `for x in &[1u8, 2] { x.checked_add(1); }` or
///   `slice.iter().map(|x| x.checked_add(1))` — therefore fails with `E0308` (`expected &u8, found
///   integer`), the same behavior that `num_traits::CheckedAdd` (for example in `num-traits
///   0.2.19`) exhibits on `&u8`. Dereferencing the receiver (`(*x).checked_add(1)`) or
///   destructuring the reference in the pattern (`for &x in &[1u8, 2]`, `|&x| x.checked_add(1)`)
///   calls the inherent method on `u8` instead.
/// - **Coexistence with `num-traits` and `num-integer`**: When both a numo integer trait and an
///   overlapping `&self` trait from `num-traits` (such as `Zero`, `Bounded`, `Num`, `One` or
///   `CheckedAdd`) or `num-integer` (`Integer::gcd`, `lcm`, `extended_gcd`, `div_floor`,
///   `div_ceil`, `is_multiple_of`) are imported in the same scope, an unqualified call on a native
///   integer or generic type parameter produces `E0034` (`multiple applicable items in scope`).
///   Disambiguate with a qualified path such as `FixedInteger::zero()`,
///   `CheckedOps::checked_add(&a, &b)`, or `num_integer::Integer::gcd(&a, &b)`.
/// - **Native `NonZero` (`NonZero<uN>`, `NonZero<iN>`)**: The same rules apply when
///   [`FixedNonZero`], [`UnsignedNonZero`] or [`SignedNonZero`] is in scope: on a value
///   `n: NonZero<u8>`, `n.checked_mul(m)` and `n.checked_add(1)` continue to call the standard
///   library's inherent methods, whereas on a reference `r: &NonZero<u8>`, `&NonZero<u8>` matches
///   `<NonZero<u8> as FixedNonZero>::checked_mul(&self, &NonZero<u8>)` and
///   `<NonZero<u8> as UnsignedNonZero>::checked_add(&self, &u8)` first (`E0308` if the argument is
///   passed by value; dereference `(*r).checked_mul(m)` or destructure `|&n|` to call the inherent
///   method). For methods that are still unstable on `core::num::NonZero` (`reverse_bits`,
///   `rotate_left`, `rotate_right`), call the trait by qualified path on a value, as in
///   `FixedNonZero::reverse_bits(&n)`.
///
/// ```
/// use numo::{
///   BitWidth, CheckedOps, FixedInteger, Int, Uint, u7, u256,
///   typenum::{U7, U200},
/// };
///
/// fn is_max<T: FixedInteger>(value: T) -> bool {
///   value == T::max_value()
/// }
///
/// fn checked_sum<T: FixedInteger + CheckedOps>(values: &[T]) -> Option<T> {
///   values.iter().try_fold(T::zero(), |acc, v| acc.checked_add(v))
/// }
///
/// fn zeros<B: BitWidth>(values: &[Uint<B>]) -> usize {
///   values.iter().filter(|value| value.is_zero()).count()
/// }
///
/// fn total<T: FixedInteger>(values: &[T]) -> T {
///   values.iter().cloned().sum()
/// }
///
/// // The largest of the values, or the smallest value of the type if there are none.
/// fn largest<T: FixedInteger>(values: &[T]) -> T {
///   values.iter().fold(T::min_value(), |largest, value| largest.max(value.clone()))
/// }
///
/// assert!(is_max(u8::MAX) && is_max(u256::MAX) && is_max(Int::<U7>::MAX) && !is_max(0u64));
/// assert!(!u64::SIGNED && i64::SIGNED && !u7::SIGNED && Int::<U7>::SIGNED);
/// assert_eq!(checked_sum(&[10u8, 20, 30]), Some(60));
/// assert_eq!(checked_sum(&[u7::new(100), u7::new(27)]), Some(u7::MAX));
/// assert_eq!(checked_sum(&[u256::MAX, u256::ONE]), None);
///
/// // Value receiver calls inherent `u8::checked_add`; dereferencing `&u8` does the same.
/// let x: u8 = 10;
/// let r: &u8 = &x;
/// assert_eq!(x.checked_add(1), Some(11));
/// assert_eq!((*r).checked_add(1), Some(11));
/// assert_eq!(CheckedOps::checked_add(&x, &1), Some(11));
///
/// assert_eq!(zeros(&[Uint::<U200>::ZERO, Uint::<U200>::MAX, Uint::<U200>::MIN]), 2);
/// assert_eq!(<Int<U7> as FixedInteger>::BITS, 7);
/// assert_eq!(total(&[Int::<U7>::new(50), Int::<U7>::new(-20)]), Int::<U7>::new(30));
/// assert_eq!(total::<Int<U7>>(&[]), <Int<U7> as FixedInteger>::zero());
/// assert_eq!(largest(&[Int::<U7>::new(-20), Int::<U7>::new(30)]), Int::<U7>::new(30));
/// assert_eq!(largest::<Int<U7>>(&[]), Int::<U7>::MIN);
///
/// // The text: the digits of a radix, read back in two formats.
/// fn hex<T: FixedInteger>(text: &str) -> Option<String> {
///   T::from_str_radix(text, 16).ok().map(|value| format!("{value:#x} {value:e}"))
/// }
///
/// assert_eq!(hex::<u8>("ff").as_deref(), Some("0xff 2.55e2"));
/// assert_eq!(hex::<Uint<U7>>("7f").as_deref(), Some("0x7f 1.27e2"));
/// assert_eq!(hex::<Int<U7>>("-40").as_deref(), Some("0x40 -6.4e1"));
/// assert_eq!(hex::<Uint<U7>>("80"), None);
/// assert_eq!("-64".parse::<Int<U7>>(), Ok(Int::<U7>::MIN));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait FixedInteger:
  Sealed
  + Clone
  + Eq
  + Ord
  + Hash
  + Debug
  + Display
  + Default
  + Add<Output = Self>
  + Sub<Output = Self>
  + Mul<Output = Self>
  + Div<Output = Self>
  + Rem<Output = Self>
  + Not<Output = Self>
  + BitAnd<Output = Self>
  + BitOr<Output = Self>
  + BitXor<Output = Self>
  + Shl<u32, Output = Self>
  + Shr<u32, Output = Self>
  + Sum
  + FromStr<Err = ParseIntError>
  + Binary
  + Octal
  + LowerHex
  + UpperHex
  + LowerExp
  + UpperExp
{
  /// The number of bits, `Bits`.
  const BITS: u32;

  /// Whether the integer is signed: `false` for [`Uint`] and unsigned integers, and `true` for
  /// [`Int`] and signed integers.
  ///
  /// At zero bits, [`min_value`](Self::min_value) and [`zero`](Self::zero) are both zero for
  /// [`Int`], so comparing them cannot tell [`Int`] apart from [`Uint`]; this constant gives the
  /// sign of the type at every width, and in a constant expression without constructing a value.
  const SIGNED: bool;

  /// Returns zero.
  #[must_use]
  fn zero() -> Self;

  /// Returns the smallest value.
  #[must_use]
  fn min_value() -> Self;

  /// Returns the largest value.
  #[must_use]
  fn max_value() -> Self;

  /// Parses an integer from the digits of `radix` after an optional sign, `+`, or for a signed
  /// integer also `-`, as the native `from_str_radix` does at the width `Bits`.
  ///
  /// # Errors
  ///
  /// Returns the `ParseIntError` of the native integers, as the inherent `from_str_radix` does.
  ///
  /// # Panics
  ///
  /// Panics if `radix` is not from 2 to 36, reporting the caller.
  #[track_caller]
  fn from_str_radix(src: &str, radix: u32) -> Result<Self, ParseIntError>;

  /// The text of the value in `radix`, from 2 to 36, which `from_str_radix` reads back, as the
  /// inherent `to_str_radix` writes it: `-` before the digits of the magnitude of a negative
  /// value, lowercase letters, and `"0"` for zero.
  ///
  /// # Panics
  ///
  /// Panics if `radix` is not from 2 to 36, reporting the caller.
  #[cfg(any(feature = "std", feature = "alloc"))]
  #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
  #[must_use]
  #[track_caller]
  fn to_str_radix(&self, radix: u32) -> std::string::String;

  integer_query_table!(trait_items![]);
}

/// The compound assignments of an integer of a fixed number of bits: [`Uint`] and [`Int`] over a
/// storage that holds the value in place, as a native integer, an array of limbs and a box of one
/// do, and `u8` to `u128` and `i8` to `i128`. The shared heap storages, an `Rc`, an `Arc` or a
/// `triomphe::Arc` of an array, never write a
/// value that they hold, and their integers do not implement it.
///
/// The supertraits give generic code `+=`, `-=` and `*=`, which on overflow panic or wrap as
/// `overflow-checks` decides, `/=` and `%=`, which panic on a zero divisor and on overflow in every
/// build, `&=`, `|=` and `^=`, and `<<=` and `>>=` by a `u32`, each with a value on the right, as
/// the operators of [`FixedInteger`] take one; a panicking assignment leaves its target unchanged,
/// as for the native integers. The assignments with a reference on the right, as in `a += &b`, are
/// not supertraits: every integer that implements this trait has them, and generic code that uses
/// one bounds it, as `total` does below. [`ConstFixedInteger`] requires this trait, so the bound
/// `B: BitWidth` provides it on `Uint<B>` and `Int<B>`.
///
/// ```
/// use core::ops::AddAssign;
///
/// use numo::{IntegerAssign, Uint, i7, typenum::U200, u7};
///
/// // The sum of the values, each added by reference.
/// fn total<T: IntegerAssign + for<'a> AddAssign<&'a T>>(values: &[T]) -> T {
///   let mut total = T::zero();
///   for value in values {
///     total += value;
///   }
///   total
/// }
///
/// // The square of the value, assigned in place.
/// fn square<T: IntegerAssign>(mut value: T) -> T {
///   value *= value.clone();
///   value
/// }
///
/// assert_eq!(total(&[u7::new(100), u7::new(27)]), u7::MAX);
/// assert_eq!(total(&[i7::new(-50), i7::new(20)]), i7::new(-30));
/// assert_eq!(square(i7::new(-7)), i7::new(49));
/// assert_eq!(square(Uint::<U200>::from(1u64 << 40)), Uint::<U200>::from(1u128 << 80));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait IntegerAssign:
  FixedInteger
  + AddAssign
  + SubAssign
  + MulAssign
  + DivAssign
  + RemAssign
  + BitAndAssign
  + BitOrAssign
  + BitXorAssign
  + ShlAssign<u32>
  + ShrAssign<u32>
{
}

/// An integer of a fixed number of bits whose zero and limits are constants: [`Uint`] and [`Int`]
/// over a native integer or an array of limbs, and `u8` to `u128` and `i8` to `i128`.
///
/// `ZERO`, `MIN` and `MAX` are the inherent constants of the same names, which a concrete type
/// reaches without this trait, also in constant contexts. Generic code reads them through this
/// trait as `T::ZERO`, `T::MIN` and `T::MAX`, also in a generic `const fn`, which cannot call
/// [`zero`](FixedInteger::zero), [`min_value`](FixedInteger::min_value) or
/// [`max_value`](FixedInteger::max_value) because trait methods are not `const`. The supertraits
/// are [`IntegerAssign`], with the compound assignments, and `Copy`, which lets generic code use a
/// value again without cloning it. The bound `B: BitWidth` provides this trait on `Uint<B>` and
/// `Int<B>`, as it provides [`FixedInteger`].
///
/// ```
/// use numo::{
///   ConstFixedInteger, Int, Uint,
///   typenum::U7,
///   u7,
/// };
///
/// // The smallest value, zero and the largest value, in a constant context.
/// const fn limits<T: ConstFixedInteger>() -> [T; 3] {
///   [T::MIN, T::ZERO, T::MAX]
/// }
///
/// // The sum of a value and itself, which `Copy` keeps after the first use.
/// fn doubled<T: ConstFixedInteger>(value: T) -> T {
///   value + value
/// }
///
/// const SIGNED: [Int<U7>; 3] = limits();
/// const UNSIGNED: [Uint<U7>; 3] = limits();
/// assert_eq!(SIGNED, [Int::<U7>::MIN, Int::<U7>::ZERO, Int::<U7>::MAX]);
/// assert_eq!(UNSIGNED, [Uint::<U7>::ZERO, Uint::<U7>::ZERO, Uint::<U7>::MAX]);
/// assert_eq!(doubled(u7::new(50)), u7::new(100));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait ConstFixedInteger: IntegerAssign + Copy {
  /// Zero.
  const ZERO: Self;

  /// The smallest value.
  const MIN: Self;

  /// The largest value.
  const MAX: Self;
}

/// An unsigned integer of a fixed number of bits: [`Uint`] and `u8` to `u128`.
///
/// The carrying addition and the borrowing subtraction, the multiplication with a carry and with a
/// carry and an addend, which return the low and the high half of the product, the mixed addition
/// and subtraction with [`Signed`](Self::Signed) in the checked, wrapping, saturating, overflowing
/// and strict forms, and `checked_signed_diff` are the inherent methods of the same names, which a
/// concrete type reaches without this trait, also in constant contexts. The carrying methods
/// compute numbers of several digits of `Bits` bits, the least significant digit first, as below.
///
/// ```
/// use numo::{
///   BitWidth, FixedInteger, Uint, UnsignedFixedInteger, i7,
///   typenum::{U7, U200},
///   u7,
/// };
///
/// // The smallest unsigned value is zero.
/// fn is_min<T: FixedInteger + UnsignedFixedInteger>(value: T) -> bool {
///   value.is_zero()
/// }
///
/// fn smallest<B: BitWidth>() -> Uint<B> {
///   Uint::<B>::MIN
/// }
///
/// assert!(is_min(smallest::<U7>()) && is_min(smallest::<U200>()));
/// assert!(!is_min(numo::u256::MAX));
///
/// // Two numbers of two digits each, the least significant digit first.
/// fn sum<B: BitWidth>(a: [Uint<B>; 2], b: [Uint<B>; 2]) -> ([Uint<B>; 2], bool) {
///   let (low, carry) = a[0].carrying_add(&b[0], false);
///   let (high, carry) = a[1].carrying_add(&b[1], carry);
///   ([low, high], carry)
/// }
///
/// let (digits, overflow) = sum([u7::MAX, u7::new(5)], [u7::new(1), u7::new(2)]);
/// assert_eq!((digits, overflow), ([u7::ZERO, u7::new(8)], false));
///
/// // A number of two digits multiplied by one digit, with the digit that it carries out.
/// fn scale<B: BitWidth>(a: [Uint<B>; 2], factor: Uint<B>) -> ([Uint<B>; 2], Uint<B>) {
///   let (low, carry) = a[0].carrying_mul(&factor, &Uint::<B>::ZERO);
///   let (high, carry) = a[1].carrying_mul(&factor, &carry);
///   ([low, high], carry)
/// }
///
/// // 767 times 3 is 2301, which is 125 + 17 * 128 in digits of 7 bits.
/// let (digits, carry) = scale([u7::MAX, u7::new(5)], u7::new(3));
/// assert_eq!((digits, carry), ([u7::new(125), u7::new(17)], u7::ZERO));
///
/// assert_eq!(u7::new(100).checked_add_signed(&i7::new(-30)), Some(u7::new(70)));
/// assert_eq!(u7::new(10).checked_signed_diff(&u7::new(30)), Some(i7::new(-20)));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait UnsignedFixedInteger: Sealed + Sized {
  /// The signed integer of the same width in a storage of the same size: `i8` for `u8` (and so on
  /// up to `i128` for `u128`), `Int<B, i8>` for `Uint<B, u8>`, and `Int<B, [L; N]>` for
  /// `Uint<B, [L; N]>`.
  type Signed;

  uint_sign_table!(trait_items![]);
  uint_wide_table!(trait_items![]);
  uint_mixed_table!(trait_items![]);
}

/// A signed integer of a fixed number of bits, in two's complement: [`Int`] and `i8` to `i128`.
///
/// The sign queries, the absolute value in its forms, `saturating_neg`, `signum`, `unsigned_abs`,
/// the carrying addition and the borrowing subtraction, the multiplication with a carry and with a
/// carry and an addend, the mixed addition and subtraction with [`Unsigned`](Self::Unsigned) in
/// the checked, wrapping, saturating, overflowing and strict forms, and the unsafe `unchecked_neg`
/// are the inherent methods of the same names, which a concrete type reaches without this trait,
/// also in constant contexts. The flag of the carrying addition and of the borrowing subtraction
/// is an overflow of the range, as for the native signed integers, for the most significant digit
/// of a number of several digits whose lower digits are `Uint`s, and the low half of a product is
/// the [`Uint`] of the same width, its [`Unsigned`](Self::Unsigned). The supertrait `Neg` gives
/// generic code the operator `-`, which on overflow panics or wraps as `overflow-checks` decides,
/// as for the native integers.
///
/// ```
/// use numo::{
///   BitWidth, Int, SignedFixedInteger, Uint, i7, i256,
///   typenum::U7,
///   u7,
/// };
///
/// fn negatives<T: SignedFixedInteger>(values: &[T]) -> usize {
///   values.iter().filter(|value| value.is_negative()).count()
/// }
///
/// // The unsigned integer of `Int<B>` is `Uint<B>`.
/// fn unsigned_max<B: BitWidth>(_: Int<B>) -> <Int<B> as SignedFixedInteger>::Unsigned {
///   Uint::<B>::MAX
/// }
///
/// // The distance from zero, which also holds that of `MIN`.
/// fn distance<B: BitWidth>(value: Int<B>) -> Uint<B> {
///   value.unsigned_abs()
/// }
///
/// assert_eq!(negatives(&[i256::MIN, i256::ZERO, i256::MAX]), 1);
/// assert_eq!(unsigned_max(Int::<U7>::MIN), Uint::<U7>::MAX);
/// assert_eq!(distance(Int::<U7>::MIN), Uint::<U7>::new(64));
///
/// // -64 * -64 + 63 is 4159, which is 63 + 32 * 128, and -1 * 1 + 0 is -1, which is
/// // 127 + -1 * 128: the low half is unsigned, and the high half has the sign.
/// assert_eq!(i7::MIN.carrying_mul(&i7::MIN, &i7::MAX), (u7::new(63), i7::new(32)));
/// assert_eq!(i7::new(-1).carrying_mul(&i7::new(1), &i7::ZERO), (u7::MAX, i7::new(-1)));
///
/// // 63 + 0 + 1 is 64, outside the range of 7 bits.
/// assert_eq!(i7::MAX.carrying_add(&i7::ZERO, true), (i7::MIN, true));
/// assert_eq!(i7::MIN.checked_add_unsigned(&u7::MAX), Some(i7::MAX));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait SignedFixedInteger: Sealed + Sized + Neg<Output = Self> {
  /// The unsigned integer of the same width in a storage of the same size: `u8` for `i8` (and so
  /// on up to `u128` for `i128`), `Uint<B, u8>` for `Int<B, i8>`, and `Uint<B, [L; N]>` for
  /// `Int<B, [L; N]>`.
  type Unsigned;

  signed_query_table!(trait_items![]);
  int_sign_table!(trait_items![]);
  int_wide_table!(trait_items![]);
  int_mixed_table!(trait_items![]);
  signed_unchecked_table!(trait_items![]);
}

/// An integer that holds one: [`Uint`] of at least one bit and [`Int`] of at least two bits, over a
/// native integer, an array of limbs or a heap storage of one, and `u8` to `u128` and `i8` to
/// `i128`.
///
/// [`one`](Self::one) returns one, the value of the inherent constant `ONE`, and has no inherent
/// counterpart; a concrete type reaches `ONE` without this trait, also in constant contexts, and
/// [`ConstIntegerOne`] gives it to generic code as a constant. Zero bits hold only zero, so `Uint`
/// of zero bits has no `ONE`, rather than one that is zero, and one bit holds only -1 and 0, so
/// `Int` of fewer than two bits has none either, and neither implements this trait or `Product`,
/// which multiplies from `one`. Generic code over `B: BitWidth` adds `B: NonZero` for `Uint<B>`, or
/// `B: IsGreater<U1, Output = True>` for `Int<B>`.
///
/// ```
/// use numo::{BitWidth, CheckedOps, IntegerOne, Uint, typenum::NonZero, u7};
///
/// fn successor<B: BitWidth + NonZero>(value: Uint<B>) -> Option<Uint<B>> {
///   value.checked_add(&Uint::<B>::ONE)
/// }
///
/// fn is_unit<T: IntegerOne>(value: T) -> bool {
///   value == T::one()
/// }
///
/// fn product<T: IntegerOne>(values: &[T]) -> T {
///   values.iter().cloned().product()
/// }
///
/// assert_eq!(successor(u7::new(126)), Some(u7::MAX));
/// assert_eq!(successor(u7::MAX), None);
/// assert!(is_unit(u7::ONE) && !is_unit(u7::MAX));
/// assert_eq!(product(&[u7::new(5), u7::new(25)]), u7::new(125));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait IntegerOne: FixedInteger + Product {
  /// Returns one.
  #[must_use]
  fn one() -> Self;
}

/// An integer that holds one as a constant: [`Uint`] of at least one bit and [`Int`] of at least
/// two bits, over a native integer or an array of limbs, and `u8` to `u128` and `i8` to `i128`.
///
/// `ONE` is the inherent constant of the same name, which a concrete type reaches without this
/// trait, also in constant contexts. Generic code reads it through this trait as `T::ONE`, also in
/// a generic `const fn`, which cannot call [`one`](IntegerOne::one). The widths that hold one are
/// those of [`IntegerOne`], and every integer that implements it implements this trait too.
///
/// ```
/// use numo::{ConstIntegerOne, Int, Uint, typenum::U7};
///
/// // Zero and one, in a constant context.
/// const fn units<T: ConstIntegerOne>() -> [T; 2] {
///   [T::ZERO, T::ONE]
/// }
///
/// // The value plus one, which `Copy` keeps usable after the addition.
/// fn successor<T: ConstIntegerOne>(value: T) -> (T, T) {
///   (value + T::ONE, value)
/// }
///
/// const SIGNED: [Int<U7>; 2] = units();
/// const UNSIGNED: [Uint<U7>; 2] = units();
/// assert_eq!(SIGNED, [Int::<U7>::ZERO, Int::<U7>::ONE]);
/// assert_eq!(UNSIGNED, [Uint::<U7>::ZERO, Uint::<U7>::ONE]);
/// assert_eq!(successor(Uint::<U7>::new(5)), (Uint::<U7>::new(6), Uint::<U7>::new(5)));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait ConstIntegerOne: IntegerOne + ConstFixedInteger {
  /// One.
  const ONE: Self;
}

/// An integer stored in or equal to a native integer: [`Uint`] over `u8`, `u16`, `u32`, `u64` or
/// `u128`, [`Int`] over `i8`, `i16`, `i32`, `i64` or `i128`, and those ten native integers
/// themselves (with `Native = Self` and identity conversions).
///
/// This trait requires [`ConstFixedInteger`], so generic code bounded by it has `Copy` and the
/// constants.
///
/// ```
/// use numo::{Int, NativeInteger, Uint, typenum::U7};
///
/// fn doubled<T: NativeInteger<Native = u8>>(value: T) -> Option<T> {
///   T::try_new(value.value().checked_mul(2)?).ok()
/// }
///
/// assert_eq!(doubled(Uint::<U7>::new(50)), Some(Uint::<U7>::new(100)));
/// assert_eq!(doubled(Uint::<U7>::new(100)), None);
/// assert_eq!(<Int<U7> as NativeInteger>::new(-64).value(), -64);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait NativeInteger: ConstFixedInteger {
  /// The native integer that holds the value.
  type Native;

  /// Creates an integer of the value `value`.
  ///
  /// # Panics
  ///
  /// Panics if `value` does not fit in `Bits` bits.
  fn new(value: Self::Native) -> Self;

  /// Creates an integer of the value `value`.
  ///
  /// # Errors
  ///
  /// Returns [`TryNewError`] if `value` does not fit in `Bits` bits.
  fn try_new(value: Self::Native) -> Result<Self, TryNewError>;

  /// Returns the value.
  fn value(self) -> Self::Native;
}

/// An integer stored in an array of limbs, least significant first: [`Uint`] and [`Int`] over
/// `[u8; N]`, `[u16; N]`, `[u32; N]`, `[u64; N]` or `[u128; N]`, and with the `std` or the `alloc`
/// feature over such an array in a `Box`, an `Rc` or an `Arc`, or with the `triomphe` feature in a
/// `triomphe::Arc`.
///
/// [`Array`](Self::Array) is the array and [`Limb`](Self::Limb) the type of its limbs. The methods
/// are the limbs, the checked conversion from them, and the conversions from a slice of limbs of
/// any length, least significant first, checked, wrapping, overflowing, saturating and strict,
/// which read it unsigned for `Uint` and in two's complement for `Int`, as the slices of bytes of
/// [`IntegerBytes`](crate::IntegerBytes) do. For an array, they are the inherent items of the same
/// names, which a concrete type reaches without this trait, also in constant contexts. A heap
/// storage has no inherent items: its methods lend the array in the pointer, copy it out, or build
/// an array and put it in an allocation of its own.
///
/// ```
/// use numo::{
///   ArrayInteger, Int, i256,
///   typenum::{U100, U200},
/// };
///
/// fn low_limb<T: ArrayInteger<Array = [u64; N]>, const N: usize>(value: &T) -> u64 {
///   value.as_limbs()[0]
/// }
///
/// assert_eq!(low_limb(&i256::from_limbs([7, 0, 0, 0])), 7);
/// assert_eq!(low_limb(&Int::<U200>::MIN), 0);
/// // 2^104 needs 106 bits.
/// assert_eq!(<Int<U100, [u64; 2]> as ArrayInteger>::checked_from_limbs([0, 1 << 40]), None);
///
/// // The value of any number of 64-bit words, saturated to the range of the width.
/// fn of_words<T: ArrayInteger<Limb = u64>>(words: &[u64]) -> T {
///   T::saturating_from_limbs_slice(words)
/// }
///
/// assert_eq!(of_words::<i256>(&[7]), i256::from_limbs([7, 0, 0, 0]));
/// assert_eq!(of_words::<Int<U100, [u64; 2]>>(&[0, 0, 1]), Int::<U100, [u64; 2]>::MAX);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait ArrayInteger: Sealed + Sized {
  /// The array of limbs: `Repr`, or the array of a heap storage.
  type Array;

  /// The type of a limb, `L` of the array `[L; N]`.
  type Limb;

  /// Creates an integer from its limbs, least significant first, or returns `None` if they do not
  /// hold a value of `Bits` bits.
  fn checked_from_limbs(limbs: Self::Array) -> Option<Self>;

  /// Returns a copy of the limbs of the value, least significant first.
  fn to_limbs(&self) -> Self::Array;

  /// Borrows the limbs of the value, least significant first.
  fn as_limbs(&self) -> &Self::Array;

  /// Returns the limbs of the value, least significant first, and consumes it.
  #[must_use]
  fn into_limbs(self) -> Self::Array;

  /// Creates an integer from the integer in `limbs`, least significant limb first, of any length,
  /// unsigned for `Uint` and in two's complement for `Int`, whose sign is the top bit of the last
  /// limb, or returns `None` if it is outside the range of `Bits` bits.
  #[must_use]
  fn checked_from_limbs_slice(limbs: &[Self::Limb]) -> Option<Self>;

  /// Creates an integer from the integer in `limbs`, least significant limb first, read as
  /// [`checked_from_limbs_slice`](Self::checked_from_limbs_slice) reads it, modulo `2^Bits`.
  #[must_use]
  fn wrapping_from_limbs_slice(limbs: &[Self::Limb]) -> Self;

  /// Creates an integer from the integer in `limbs`, least significant limb first, read as
  /// [`checked_from_limbs_slice`](Self::checked_from_limbs_slice) reads it, modulo `2^Bits`, and
  /// returns whether that integer is outside the range of `Bits` bits.
  #[must_use]
  fn overflowing_from_limbs_slice(limbs: &[Self::Limb]) -> (Self, bool);

  /// Creates an integer from the integer in `limbs`, least significant limb first, read as
  /// [`checked_from_limbs_slice`](Self::checked_from_limbs_slice) reads it, or the bound of the
  /// range of `Bits` bits that it passes: `MAX` above the range, and `MIN` below it.
  #[must_use]
  fn saturating_from_limbs_slice(limbs: &[Self::Limb]) -> Self;

  /// Creates an integer from the integer in `limbs`, least significant limb first, read as
  /// [`checked_from_limbs_slice`](Self::checked_from_limbs_slice) reads it.
  ///
  /// # Panics
  ///
  /// Panics if that integer is outside the range of `Bits` bits, reporting the caller.
  #[must_use]
  #[track_caller]
  fn strict_from_limbs_slice(limbs: &[Self::Limb]) -> Self;
}

/// An integer stored in an array of limbs that its width fills, so that every bit pattern is a
/// value: [`Uint`] and [`Int`] whose `Bits` implements [`FillsRepr`] for the array, or for a heap
/// storage of one.
///
/// ```
/// use numo::{FromLimbs, Uint, u256, typenum::U24};
///
/// fn from_bytes<T: FromLimbs<Array = [u8; 3]>>(bytes: [u8; 3]) -> T {
///   T::from_limbs(bytes)
/// }
///
/// let value: Uint<U24, [u8; 3]> = from_bytes([1, 2, 3]);
/// assert_eq!(value.to_string(), "197121");
/// assert_eq!(<u256 as FromLimbs>::from_limbs([u64::MAX; 4]), u256::MAX);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait FromLimbs: ArrayInteger {
  /// Creates an integer from its limbs, least significant first. Every bit pattern is a value, so
  /// this never fails.
  fn from_limbs(limbs: Self::Array) -> Self;
}

/// Overflowing addition, subtraction, multiplication, negation, division, remainder,
/// exponentiation and shifts: the result wrapped to the range of the type, and whether the exact
/// result is outside that range, or for a shift, whose amount wraps modulo `Bits`, whether the
/// amount is `Bits` or more. The division and the remainder, rounded toward zero and Euclidean,
/// panic on a zero divisor.
///
/// [`Uint`] and [`Int`] implement it for every storage, as do `u8` to `u128` and `i8` to `i128`,
/// with the results of the inherent `const fn`s of the same names, which a concrete type reaches
/// without this trait, also in constant contexts. Generic code, such as code over `B: BitWidth`,
/// calls the methods with this trait in scope.
///
/// ```
/// use numo::{BitWidth, OverflowingOps, Uint, u7};
///
/// fn wrapped_sum<B: BitWidth>(a: Uint<B>, b: Uint<B>) -> (Uint<B>, bool) {
///   a.overflowing_add(&b)
/// }
///
/// assert_eq!(wrapped_sum(u7::new(100), u7::new(27)), (u7::MAX, false));
/// assert_eq!(wrapped_sum(u7::MAX, u7::new(1)), (u7::ZERO, true));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait OverflowingOps: Sealed + Sized {
  overflowing_table!(trait_items![]);
}

/// Checked addition, subtraction, multiplication, negation, division, remainder, exponentiation and
/// shifts, the next multiple and the exact division, which return `None` when the exact result is
/// outside the range of the type, or for a zero divisor, or when an exact division leaves a
/// remainder, or when a shift amount is `Bits` or more.
///
/// [`Uint`] and [`Int`] implement it for every storage, as do `u8` to `u128` and `i8` to `i128`,
/// with the results of the inherent `const fn`s of the same names, which a concrete type reaches
/// without this trait, also in constant contexts. Generic code, such as code over `B: BitWidth`,
/// calls the methods with this trait in scope.
///
/// ```
/// use numo::{BitWidth, CheckedOps, Uint, u7};
///
/// fn total<B: BitWidth>(values: &[Uint<B>]) -> Option<Uint<B>> {
///   values.iter().try_fold(Uint::<B>::ZERO, |sum, value| sum.checked_add(value))
/// }
///
/// assert_eq!(total(&[u7::new(100), u7::new(27)]), Some(u7::MAX));
/// assert_eq!(total(&[u7::MAX, u7::new(1)]), None);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait CheckedOps: Sealed + Sized {
  checked_table!(trait_items![]);
}

/// Wrapping addition, subtraction, multiplication, negation, division, remainder and
/// exponentiation, modulo `2^Bits`, and the wrapping shifts, which take the amount modulo `Bits`.
/// The division and the remainder panic on a zero divisor.
///
/// [`Uint`] and [`Int`] implement it for every storage, as do `u8` to `u128` and `i8` to `i128`,
/// with the results of the inherent `const fn`s of the same names, which a concrete type reaches
/// without this trait, also in constant contexts. Generic code, such as code over `B: BitWidth`,
/// calls the methods with this trait in scope.
///
/// ```
/// use numo::{BitWidth, Int, WrappingOps, i7};
///
/// // The sum of the values modulo `2^Bits`.
/// fn checksum<B: BitWidth>(values: &[Int<B>]) -> Int<B> {
///   values.iter().fold(Int::<B>::ZERO, |sum, value| sum.wrapping_add(value))
/// }
///
/// assert_eq!(checksum(&[i7::new(60), i7::new(-20)]), i7::new(40));
/// assert_eq!(checksum(&[i7::MAX, i7::new(1)]), i7::MIN);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait WrappingOps: Sealed + Sized {
  wrapping_table!(trait_items![]);
}

/// Saturating addition, subtraction, multiplication, division and exponentiation, which return the
/// bound of the range of the type that the exact result passes. The division panics on a zero
/// divisor.
///
/// [`Uint`] and [`Int`] implement it for every storage, as do `u8` to `u128` and `i8` to `i128`,
/// with the results of the inherent `const fn`s of the same names, which a concrete type reaches
/// without this trait, also in constant contexts. Generic code, such as code over `B: BitWidth`,
/// calls the methods with this trait in scope.
///
/// ```
/// use numo::{BitWidth, SaturatingOps, Uint, u7};
///
/// fn clamped_total<B: BitWidth>(values: &[Uint<B>]) -> Uint<B> {
///   values.iter().fold(Uint::<B>::ZERO, |sum, value| sum.saturating_add(value))
/// }
///
/// assert_eq!(clamped_total(&[u7::new(100), u7::new(20)]), u7::new(120));
/// assert_eq!(clamped_total(&[u7::new(100), u7::new(100)]), u7::MAX);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait SaturatingOps: Sealed + Sized {
  saturating_table!(Uint, trait_items![]);
}

/// Strict addition, subtraction, multiplication, negation, division, remainder, exponentiation and
/// shifts, which panic when the exact result is outside the range of the type, on a zero divisor,
/// and on a shift amount of `Bits` or more, whatever the `overflow-checks` setting.
///
/// [`Uint`] and [`Int`] implement it for every storage, as do `u8` to `u128` and `i8` to `i128`,
/// with the results of the inherent `const fn`s of the same names, which a concrete type reaches
/// without this trait, also in constant contexts, where an overflow fails to compile. Generic code,
/// such as code over `B: BitWidth`, calls the methods with this trait in scope.
///
/// ```
/// use numo::{BitWidth, StrictOps, Uint, u7};
///
/// // Panics if the total does not fit in `B` bits.
/// fn total<B: BitWidth>(values: &[Uint<B>]) -> Uint<B> {
///   values.iter().fold(Uint::<B>::ZERO, |sum, value| sum.strict_add(value))
/// }
///
/// assert_eq!(total(&[u7::new(100), u7::new(27)]), u7::MAX);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait StrictOps: Sealed + Sized {
  strict_table!(trait_items![]);
}

/// Unchecked addition, subtraction and multiplication, which assume that the exact result is in
/// the range of the type, unchecked exact division, which also assumes that the divisor divides the
/// value, and unchecked shifts, which assume that the amount is below `Bits`.
///
/// [`Uint`] and [`Int`] implement it for every storage, as do `u8` to `u128` and `i8` to `i128`,
/// with the results of the inherent `const unsafe fn`s of the same names, which a concrete type
/// reaches without this trait, also in constant contexts. Generic code, such as code over
/// `B: BitWidth`, calls the methods with this trait in scope. The methods are unsafe: their caller
/// guarantees that the checked method of the same operation, such as
/// [`checked_add`](CheckedOps::checked_add), would return `Some`, and the behavior is undefined
/// otherwise (on the native integers, the trait bodies check in debug builds and wrap without
/// undefined behavior in release builds). The unchecked negation of `Int` and `i8` to `i128` is a
/// method of [`SignedFixedInteger`].
///
/// ```
/// use numo::{BitWidth, UncheckedOps, Uint, u7};
///
/// // The distance between two values, the larger minus the smaller.
/// fn distance<B: BitWidth>(a: Uint<B>, b: Uint<B>) -> Uint<B> {
///   let (high, low) = if a < b { (b, a) } else { (a, b) };
///   // SAFETY: `low` is at most `high`, so `checked_sub` would return `Some`.
///   unsafe { high.unchecked_sub(&low) }
/// }
///
/// assert_eq!(distance(u7::new(27), u7::new(100)), u7::new(73));
/// assert_eq!(distance(u7::MAX, u7::ZERO), u7::MAX);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait UncheckedOps: Sealed + Sized {
  unchecked_table!(trait_items![]);
}

/// The power, the Euclidean, rounded and exact division, the next multiple, the roots, the
/// logarithms, the midpoint, the absolute difference, the greatest common divisor and the least
/// common multiple: the integer functions without an overflow prefix.
///
/// [`Uint`] and [`Int`] implement it for every storage, as do `u8` to `u128` and `i8` to `i128`,
/// with the results of the inherent `const fn`s of the same names, which a concrete type reaches
/// without this trait, also in constant contexts. Generic code, such as code over `B: BitWidth`,
/// calls the methods with this trait in scope. [`checked_lcm`](Self::checked_lcm) and the checked
/// roots and logarithms are here, beside the methods that panic where they return `None`
/// (`checked_lcm` returns [`Magnitude`](Self::Magnitude), which [`CheckedOps`] does not have); the
/// checked forms of the other operations whose result can be outside the range of the type, such as
/// [`checked_next_multiple_of`](CheckedOps::checked_next_multiple_of) and
/// [`checked_div_exact`](CheckedOps::checked_div_exact), are in [`CheckedOps`], with the other
/// forms of the power, the division and the remainder in the other families. [`gcd`](Self::gcd),
/// [`lcm`](Self::lcm) and [`checked_lcm`](Self::checked_lcm) run in variable time; for secret
/// values, use a constant-time crate such as `crypto-bigint`.
///
/// ```
/// use numo::{BitWidth, Int, IntegerMath, Uint, i7, u7};
///
/// // The number of decimal digits of a value.
/// fn digits<B: BitWidth>(value: Uint<B>) -> u32 {
///   value.checked_ilog10().map_or(1, |log| log + 1)
/// }
///
/// // The distance between two values, which the unsigned integer of the width holds.
/// fn distance<B: BitWidth>(a: Int<B>, b: Int<B>) -> Uint<B> {
///   a.abs_diff(&b)
/// }
///
/// assert_eq!(digits(u7::new(100)), 3);
/// assert_eq!(digits(u7::ZERO), 1);
/// assert_eq!(distance(i7::MIN, i7::MAX), u7::MAX);
/// assert_eq!(i7::new(-7).div_euclid(&i7::new(2)), i7::new(-4));
/// assert_eq!(i7::new(-7).midpoint(&i7::new(2)), i7::new(-2));
/// assert_eq!(u7::new(100).isqrt(), u7::new(10));
/// assert_eq!(u7::new(9).div_exact(&u7::new(3)), Some(u7::new(3)));
/// assert_eq!(u7::new(12).gcd(&u7::new(42)), u7::new(6));
/// assert_eq!(u7::new(12).lcm(&u7::new(42)), u7::new(84));
/// assert_eq!(u7::new(42).checked_lcm(&u7::new(20)), None);
/// assert_eq!(i7::MIN.gcd(&i7::ZERO), u7::new(64));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait IntegerMath: Sealed + Sized {
  /// The type of [`abs_diff`](Self::abs_diff), [`gcd`](Self::gcd), [`lcm`](Self::lcm) and
  /// [`checked_lcm`](Self::checked_lcm), the unsigned integer of the same width: `Self` for `Uint`
  /// and `u8` to `u128`, `u8` to `u128` for `i8` to `i128`, and for `Int` the `Uint` of the same
  /// width in a storage of the same size, which is also [`SignedFixedInteger::Unsigned`].
  type Magnitude;

  integer_math_table!(trait_items![]);
}

/// The extended greatest common divisor and its Euclidean Bézout coefficients.
///
/// [`Int`] implements it at every width and for every storage, [`Uint`] implements it at every
/// width except one bit (`Bits != 1`) and for every storage, and `u8` to `u128` and `i8` to `i128`
/// implement it directly, with the results of the inherent `const fn` of the same name on inline
/// storages. At one bit [`Int`] holds only `-1` and `0` and
/// cannot represent the coefficient `+1` of `(1, 0)` on `Uint<U1>`, whereas zero bits hold only
/// `(0, 0) -> (0, 0, 0)` and `Int<U1>` holds only `-1` and `0`.
///
/// Over the integers, `(gcd, x, y)` satisfies `gcd = self * x + other * y`: `(0, 0)` gives
/// `(0, 0, 0)`, `(a, 0)` gives `(|a|, signum(a), 0)`, `(0, b)` gives `(|b|, 0, signum(b))`, and
/// equal non-zero magnitudes give `(|a|, 0, signum(b))`; otherwise `2 * |x| * gcd <= |other|` and
/// `2 * |y| * gcd <= |self|` (or the coefficient has magnitude `1`), with [`Int`] computing on the
/// magnitudes and giving each coefficient the sign of its operand.
///
/// Runs in variable time, branching on operand magnitudes; for secret values, use a constant-time
/// crate such as `crypto-bigint`.
///
/// ```
/// use numo::{ExtendedGcd, i7};
///
/// // The Bezout coefficients of two values of any width, through the trait.
/// fn bezout<T: ExtendedGcd>(a: &T, b: &T) -> (T::Magnitude, T::Coefficient, T::Coefficient) {
///   a.extended_gcd(b)
/// }
///
/// let (g, x, y) = bezout(&i7::new(12), &i7::new(42));
/// assert_eq!((g.value(), x, y), (6, i7::new(-3), i7::new(1)));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait ExtendedGcd: IntegerMath {
  /// The signed integer of the same width: `Self` for `Int` and `i8` to `i128`, `i8` to `i128` for
  /// `u8` to `u128`, and for `Uint` the `Int` of the same width in a storage of the same size.
  type Coefficient;

  /// Extended greatest common divisor: `(gcd, x, y)` with `gcd = self * x + other * y` over the
  /// integers, where `x` and `y` are the Euclidean Bézout coefficients.
  #[doc(alias = "gcd_extended")]
  #[doc(alias = "xgcd")]
  #[must_use]
  fn extended_gcd(&self, other: &Self) -> (Self::Magnitude, Self::Coefficient, Self::Coefficient);
}

/// The functions of [`Uint`] and `u8` to `u128` alone that have no overflow prefix:
/// `is_multiple_of`, `is_power_of_two`, the next power of two in its forms, the inverse modulo
/// `2^Bits`, [`inv_ring`](Self::inv_ring), and Montgomery's product and square with `R = 2^Bits`,
/// [`mul_redc`](Self::mul_redc) and [`square_redc`](Self::square_redc), each with a checked form
/// that returns `None` for an `inv` that does not belong to the modulus.
///
/// [`Uint`] implements it for every storage, as do `u8` to `u128`, with the results of the inherent
/// `const fn`s of the same names on [`Uint`], which a concrete type reaches without this trait,
/// also in constant contexts.
///
/// The time and the memory accesses of the Montgomery product depend on the values, so it is not
/// for a secret, such as a private key: `crypto-bigint` has constant-time integers and Montgomery
/// forms.
///
/// ```
/// use numo::{BitWidth, Uint, UnsignedMath, u7};
///
/// // The capacity of a buffer for `len` elements, a power of two.
/// fn capacity<B: BitWidth>(len: Uint<B>) -> Option<Uint<B>> {
///   len.checked_next_power_of_two()
/// }
///
/// fn montgomery<B: BitWidth>(a: Uint<B>, m: Uint<B>, inv: u64) -> Uint<B> {
///   a.mul_redc(&a, &m, inv)
/// }
///
/// assert_eq!(capacity(u7::new(33)), Some(u7::new(64)));
/// assert_eq!(capacity(u7::new(65)), None);
/// assert_eq!(u7::new(65).wrapping_next_power_of_two(), u7::ZERO);
/// assert!(u7::new(42).is_multiple_of(&u7::new(7)));
/// assert!(u7::new(64).is_power_of_two() && !u7::new(65).is_power_of_two());
///
/// // 30 * 40 modulo 101 in Montgomery's form with `R = 2^7`: `R^2` modulo 101 is 22, by which
/// // the product takes a value into the form, and the product by one takes it out.
/// let m = u7::new(101);
/// let inv = m.inv_ring().unwrap().wrapping_neg().wrapping_cast::<u64>();
/// assert_eq!(inv, 19);
/// let (a, b) = (
///   u7::new(30).mul_redc(&u7::new(22), &m, inv),
///   u7::new(40).mul_redc(&u7::new(22), &m, inv),
/// );
/// assert_eq!(a.mul_redc(&b, &m, inv).mul_redc(&u7::ONE, &m, inv), u7::new(89));
/// assert_eq!(a.square_redc(&m, inv), a.mul_redc(&a, &m, inv));
/// assert_eq!(montgomery(u7::new(30), m, inv), u7::new(30).mul_redc(&u7::new(30), &m, inv));
/// // An even modulus has no inverse modulo `2^7`, and no `inv`.
/// assert_eq!(u7::new(100).inv_ring(), None);
/// assert_eq!(a.checked_mul_redc(&b, &u7::new(100), inv), None);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait UnsignedMath: Sealed + Sized {
  uint_math_table!(trait_items![]);
}

/// The functions of [`Int`] and `i8` to `i128` alone that have no overflow prefix: the checked
/// square root.
///
/// [`Int`] implements it for every storage, as do `i8` to `i128`, with the results of the inherent
/// `const fn`s of the same names, which a concrete type reaches without this trait, also in
/// constant contexts.
///
/// ```
/// use numo::{BitWidth, Int, SignedMath, i7};
///
/// fn root<B: BitWidth>(value: Int<B>) -> Option<Int<B>> {
///   value.checked_isqrt()
/// }
///
/// assert_eq!(root(i7::new(50)), Some(i7::new(7)));
/// assert_eq!(root(i7::new(-1)), None);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait SignedMath: Sealed + Sized {
  int_math_table!(trait_items![]);
}

/// The arithmetic modulo a modulus: the remainder, the sum, the difference, the negation, the
/// product, the power and the inverse, with a checked form of each.
///
/// Every method computes over mathematical integers: the operands may be any values of the type,
/// including negative values and values at or above the modulus, a modulus counts by its
/// magnitude, `|modulus|`, which is the modulus itself for [`Uint`], and every defined result is
/// the unique value in `0..|modulus|` congruent to the exact result:
///
/// | Plain method | Checked form | Result (`modulus != 0`, `m = \|modulus\|`) |
/// |---|---|---|
/// | [`reduce_mod`] | [`checked_reduce_mod`] | `self mod m` |
/// | [`add_mod`] | [`checked_add_mod`] | `(self + rhs) mod m` |
/// | [`sub_mod`] | [`checked_sub_mod`] | `(self - rhs) mod m` |
/// | [`neg_mod`] | [`checked_neg_mod`] | `(-self) mod m` |
/// | [`mul_mod`] | [`checked_mul_mod`] | `(self * rhs) mod m` |
/// | [`pow_mod`] | [`checked_pow_mod`] | `self^exp mod m` (`self^0 == 1` if `m > 1`) |
/// | [`inv_mod`] | [`checked_inv_mod`] | `Some(x)` with `self * x == 1` (`None` if `gcd != 1`) |
///
/// A zero modulus has no residues: the seven plain methods panic in every build with the message
/// of the native remainder, and each `checked_*` form returns `None`, matching
/// [`rem_euclid`](IntegerMath::rem_euclid) and
/// [`checked_rem_euclid`](CheckedOps::checked_rem_euclid).
/// `x.checked_mul_mod(&y, &m).unwrap_or(ZERO)` gives the EVM's `MULMOD`, which returns zero at a
/// zero modulus. At `|modulus| == 1` every residue is zero, so every method returns zero (`0^0`
/// included) and [`inv_mod`] returns `Some(0)`, since `gcd(self, 1) == 1`.
///
/// On [`Int`], a negative `exp` raises the modular inverse of `self` to `|exp|`: [`pow_mod`]
/// panics when `self` has no inverse modulo `|modulus|`, and [`checked_pow_mod`] returns `None`.
/// `MIN` is a modulus like any other, of magnitude `2^(BITS - 1)`, so its residues reach `MAX`.
///
/// [`Uint`] and [`Int`] implement this trait for every storage, as do `u8` to `u128` and `i8` to
/// `i128`, with the results of the inherent `const fn`s of the same names on [`Uint`] and [`Int`],
/// which a concrete inline type reaches without importing this trait, also in constant contexts.
///
/// The execution time and memory access patterns of these methods depend on the operand values —
/// in particular, [`pow_mod`] indexes its precomputed window table by bits of the exponent — so
/// none of them is suitable for secret inputs such as cryptographic private keys; use
/// `crypto-bigint` for constant-time modular arithmetic.
///
/// ```
/// use numo::{BitWidth, ModularOps, Uint, i7, u7};
///
/// fn power<B: BitWidth>(base: Uint<B>, exp: Uint<B>, modulus: Uint<B>) -> Uint<B> {
///   base.pow_mod(&exp, &modulus)
/// }
///
/// // Modulo the prime 101, the power `p - 1` is one, and `p - 2` the inverse.
/// let p = u7::new(101);
/// assert_eq!(power(u7::new(3), u7::new(100), p), u7::ONE);
/// assert_eq!(u7::new(3).pow_mod(&u7::new(99), &p), u7::new(34));
/// assert_eq!(u7::new(3).inv_mod(&p), Some(u7::new(34)));
/// assert_eq!(u7::new(100).add_mod(&u7::new(100), &p), u7::new(99));
/// assert_eq!(u7::new(2).inv_mod(&u7::new(100)), None);
/// // An operand need not be below the modulus.
/// assert_eq!(u7::MAX.mul_mod(&u7::MAX, &u7::new(10)), u7::new(9));
/// // A zero modulus has no residues: the checked forms return `None`.
/// assert_eq!(u7::new(5).checked_mul_mod(&u7::new(6), &u7::ZERO), None);
/// assert_eq!(
///   u7::new(5).checked_mul_mod(&u7::new(6), &u7::ZERO).unwrap_or(u7::ZERO),
///   u7::ZERO
/// );
///
/// // The signed integers count a modulus by its magnitude, with results from zero up.
/// assert_eq!(i7::new(-3).reduce_mod(&i7::new(5)), i7::new(2));
/// assert_eq!(i7::new(5).mul_mod(&i7::new(-3), &i7::new(-7)), i7::new(6));
/// // A negative exponent raises the inverse: `3 * 7 == 21`, which is one modulo 10.
/// assert_eq!(i7::new(3).pow_mod(&i7::new(-1), &i7::new(10)), i7::new(7));
/// assert_eq!(i7::new(2).checked_pow_mod(&i7::new(-1), &i7::new(4)), None);
/// // `MIN` is a modulus of magnitude 64.
/// assert_eq!(i7::new(-1).reduce_mod(&i7::MIN), i7::MAX);
/// assert_eq!(i7::new(-1).inv_mod(&i7::MIN), Some(i7::MAX));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
///
/// [`reduce_mod`]: Self::reduce_mod
/// [`checked_reduce_mod`]: Self::checked_reduce_mod
/// [`add_mod`]: Self::add_mod
/// [`checked_add_mod`]: Self::checked_add_mod
/// [`sub_mod`]: Self::sub_mod
/// [`checked_sub_mod`]: Self::checked_sub_mod
/// [`neg_mod`]: Self::neg_mod
/// [`checked_neg_mod`]: Self::checked_neg_mod
/// [`mul_mod`]: Self::mul_mod
/// [`checked_mul_mod`]: Self::checked_mul_mod
/// [`pow_mod`]: Self::pow_mod
/// [`checked_pow_mod`]: Self::checked_pow_mod
/// [`inv_mod`]: Self::inv_mod
/// [`checked_inv_mod`]: Self::checked_inv_mod
pub trait ModularOps: Sealed + Sized {
  modular_table!(Uint, trait_items![]);
}

/// The bit counts, the highest and the lowest one and their isolation, the bit reversal, the
/// rotations, the unbounded and exact shifts, the bit at an index, and bit-field extraction
/// (`extract_u8` to `extract_i128`, bounded by [`FieldOf`](crate::FieldOf)), at the width `Bits`.
///
/// [`Uint`] and [`Int`] implement it for every storage, as do `u8` to `u128` and `i8` to `i128`,
/// with the results of the inherent `const fn`s of the same names, which a concrete type reaches
/// without this trait, also in constant contexts. Generic code, such as code over `B: BitWidth`,
/// calls the methods with this trait in scope (adding a [`FieldOf`](crate::FieldOf) bound on `Self`
/// for `extract_*`). The other shifts, such as [`checked_shl`](CheckedOps::checked_shl), are in the
/// families, beside the other operations of their forms.
///
/// ```
/// use numo::{BitWidth, FieldOf, IntegerBits, Uint, i7, u7};
///
/// // The number of ones of the values.
/// fn ones<B: BitWidth>(values: &[Uint<B>]) -> u32 {
///   values.iter().map(|value| value.count_ones()).sum()
/// }
///
/// // A bit field extracted from a 32-bit word into any width up to 32 bits.
/// fn field_of_u32<B>(word: u32, start_bit: u32) -> Uint<B>
/// where
///   B: BitWidth,
///   Uint<B>: FieldOf<u32>,
/// {
///   Uint::<B>::extract_u32(word, start_bit)
/// }
///
/// assert_eq!(ones(&[u7::MAX, u7::new(5)]), 9);
/// assert_eq!(field_of_u32::<numo::typenum::U7>(0x07b0, 4), u7::new(0x7b));
/// assert_eq!(i7::extract_i16(-0x50, 4), i7::new(-5));
/// assert_eq!(u7::new(1).leading_zeros(), 6);
/// // The ones of -1 are its 7 bits, without the copy of the sign that the `i8` holds above them.
/// assert_eq!(i7::new(-1).count_ones(), 7);
/// assert_eq!(u7::new(0b100_0001).rotate_left(1), u7::new(0b000_0011));
/// assert_eq!(i7::MIN.unbounded_shr(10), i7::new(-1));
/// assert_eq!(u7::new(0b11).shl_exact(5), Some(u7::new(0b110_0000)));
/// assert_eq!(u7::new(0b11).shl_exact(6), None);
///
/// let mut value = i7::ZERO;
/// value.set_bit(6, true);
/// assert_eq!(value, i7::MIN);
/// assert!(value.bit(6) && !value.bit(7));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait IntegerBits: Sealed + Sized {
  integer_bits_table!(trait_items![]);
  field_table!(trait_items![]);
}

/// The bit methods of [`Uint`] and `u8` to `u128` alone: the bit width, and the casts of the bits
/// to [`Int`] or `i8` to `i128`.
///
/// [`Uint`] implements it for every storage, as do `u8` to `u128`, with the results of the inherent
/// `const fn`s of the same names on [`Uint`], which a concrete type reaches without this trait,
/// also in constant contexts. The casts return the [`Signed`](UnsignedFixedInteger::Signed) of
/// [`UnsignedFixedInteger`], the signed integer of the same width in a storage of the same size.
///
/// ```
/// use numo::{BitWidth, Int, Uint, UnsignedBits, i7, u7};
///
/// // The bits of an unsigned value read in two's complement.
/// fn signed<B: BitWidth>(value: Uint<B>) -> Int<B> {
///   value.cast_signed()
/// }
///
/// assert_eq!(signed(u7::MAX), i7::new(-1));
/// assert_eq!(signed(u7::new(63)), i7::MAX);
/// assert_eq!(u7::new(5).bit_width(), 3);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait UnsignedBits: Sealed + Sized + UnsignedFixedInteger {
  uint_bits_table!(trait_items![]);
}

/// The bit methods of [`Int`] and `i8` to `i128` alone: the cast of the bits to [`Uint`] or `u8`
/// to `u128`.
///
/// [`Int`] implements it for every storage, as do `i8` to `i128`, with the results of the inherent
/// `const fn`s of the same names on [`Int`], which a concrete type reaches without this trait, also
/// in constant contexts. The cast returns the [`Magnitude`](IntegerMath::Magnitude) of
/// [`IntegerMath`], the unsigned integer of the same width in a storage of the same size.
///
/// ```
/// use numo::{BitWidth, Int, SignedBits, Uint, i7, u7};
///
/// // The bits of a signed value, its two's complement, read unsigned.
/// fn unsigned<B: BitWidth>(value: Int<B>) -> Uint<B> {
///   value.cast_unsigned()
/// }
///
/// assert_eq!(unsigned(i7::new(-1)), u7::MAX);
/// assert_eq!(unsigned(i7::MIN), u7::new(64));
/// assert_eq!(u7::new(64).cast_signed(), i7::MIN);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait SignedBits: Sealed + Sized + IntegerMath {
  int_bits_table!(trait_items![]);
}

/// A non-zero integer of a fixed number of bits: [`NonZeroUint`] and [`NonZeroInt`] over the
/// `NonZero` of a native integer, an array of limbs or a heap storage of one, and
/// [`core::num::NonZero`] of `u8` to `u128` and `i8` to `i128` (`NonZero<usize>` and
/// `NonZero<isize>` are omitted because their bit width varies with the target).
///
/// [`Integer`](Self::Integer) is the integer of the same width and storage that may be zero, which
/// [`new`](Self::new) takes and [`get`](Self::get) returns (`u8` to `u128` and `i8` to `i128` for
/// [`core::num::NonZero`]). `BITS`, `new`, `get` and the methods of the bits and the arithmetic are
/// the inherent items of the same names on [`NonZeroUint`] and [`NonZeroInt`], which a concrete
/// inline type reaches without this trait, also in constant contexts, and so is
/// [`new_unchecked`](Self::new_unchecked), which this trait checks in every build (including on
/// [`core::num::NonZero`], where zero panics instead of causing undefined behavior). This trait
/// requires `Clone` rather than `Copy`, and has no constant but `BITS`, so that every storage
/// implements it at every width, zero bits included, where no value exists; [`NonZeroLimits`] and
/// [`ConstNonZeroLimits`] add the limits from one bit. Generic code reaches the items through this
/// trait, which the bound `B: BitWidth` provides on `NonZeroUint<B>` and `NonZeroInt<B>`; a method
/// call needs the trait in scope. On [`core::num::NonZero`], a value receiver (`n.checked_mul(m)`)
/// calls the standard library's inherent method, while a reference receiver (`r: &NonZero<u8>`)
/// resolves to the `&self` trait method first (`(*r).checked_mul(m)` or destructuring `|&n|` calls
/// the inherent method; see
/// [Method resolution on native integers](FixedInteger#method-resolution-on-native-integers)). The
/// operators that a non-zero integer has are not supertraits: generic code that uses one bounds it.
/// The text is: `FromStr`, whose error is `core::num::ParseIntError`, as for the native `NonZero`
/// integers, and [`from_str_radix`](Self::from_str_radix), which parse as the integer does and give
/// the error of the kind `Zero` for zero, and the radix and exponent formats, which write what the
/// integer of the same value writes.
///
/// ```
/// use core::num::NonZero;
///
/// use numo::{
///   BitWidth, FixedNonZero, NonZeroUint,
///   typenum::{U7, U200},
///   u7,
/// };
///
/// // The number of ones of the values.
/// fn ones<B: BitWidth>(values: &[NonZeroUint<B>]) -> u32 {
///   values.iter().map(|value| value.count_ones().get()).sum()
/// }
///
/// fn squared<T: FixedNonZero>(value: &T) -> Option<T> {
///   value.checked_mul(value)
/// }
///
/// let five = NonZeroUint::<U7>::new(u7::new(5)).unwrap();
/// let native_five = NonZero::<u8>::new(5).unwrap();
/// assert_eq!(ones(&[five, NonZeroUint::<U7>::MAX]), 9);
/// assert_eq!(squared(&five).map(|square| square.get()), Some(u7::new(25)));
/// assert_eq!(squared(&native_five).map(NonZero::get), Some(25));
/// assert_eq!(squared(&NonZeroUint::<U200>::MAX), None);
/// assert_eq!(<NonZeroUint<U7> as FixedNonZero>::new(u7::ZERO), None);
/// assert_eq!(<NonZero<u8> as FixedNonZero>::new(0), None);
///
/// // The text: zero is the error of the kind `Zero`, after the errors of the integer.
/// fn hex<T: FixedNonZero>(text: &str) -> Result<String, core::num::IntErrorKind> {
///   match T::from_str_radix(text, 16) {
///     Ok(value) => Ok(format!("{value:#x} {value:e}")),
///     Err(error) => Err(*error.kind()),
///   }
/// }
///
/// assert_eq!(hex::<NonZero<u8>>("ff").as_deref(), Ok("0xff 2.55e2"));
/// assert_eq!(hex::<NonZeroUint<U7>>("7f").as_deref(), Ok("0x7f 1.27e2"));
/// assert_eq!(hex::<NonZeroUint<U7>>("0"), Err(core::num::IntErrorKind::Zero));
/// assert_eq!(hex::<NonZeroUint<U7>>("80"), Err(core::num::IntErrorKind::PosOverflow));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait FixedNonZero:
  Sealed
  + Clone
  + Eq
  + Ord
  + Hash
  + Debug
  + Display
  + FromStr<Err = ParseIntError>
  + Binary
  + Octal
  + LowerHex
  + UpperHex
  + LowerExp
  + UpperExp
{
  /// The integer of the same width and storage that may be zero: `u8` to `u128` and `i8` to `i128`
  /// for [`core::num::NonZero`] of those ten integers, `Uint<B, u8>` for
  /// `NonZeroUint<B, core::num::NonZero<u8>>`, and so on, `Uint<B, [L; N]>` for
  /// `NonZeroUint<B, [L; N]>`, and the `Int` of the same storage for `NonZeroInt`.
  type Integer;

  /// The number of bits, `Bits`.
  const BITS: u32;

  /// Creates a non-zero integer of the value `value`, or returns `None` if it is zero.
  #[must_use]
  fn new(value: Self::Integer) -> Option<Self>;

  /// Returns the value, as the integer that may be zero.
  #[must_use]
  fn get(self) -> Self::Integer;

  /// Creates a non-zero integer of the value `value`, which must not be zero.
  ///
  /// # Safety
  ///
  /// `value` must not be zero, that is, [`new`](Self::new) would return `Some`. Otherwise the
  /// behavior is undefined. The inherent `new_unchecked` of each storage leaves the check to the
  /// caller; through this trait, the method checks `value` in every build and panics if it is zero,
  /// reporting the caller: unlike the unchecked arithmetic of [`UncheckedOps`], whose results exist
  /// when the caller's guarantee fails, no non-zero integer of zero exists to return.
  #[must_use]
  #[track_caller]
  unsafe fn new_unchecked(value: Self::Integer) -> Self;

  /// Parses a non-zero integer from the digits of `radix` after an optional sign, `+`, or for a
  /// signed integer also `-`, as the native `NonZero::from_str_radix` does at the width `Bits`.
  ///
  /// # Errors
  ///
  /// Returns the `ParseIntError` of the native integers, as the inherent `from_str_radix` does:
  /// that of the integer, and for zero the error of the kind `Zero`.
  ///
  /// # Panics
  ///
  /// Panics if `radix` is not from 2 to 36, reporting the caller.
  #[track_caller]
  fn from_str_radix(src: &str, radix: u32) -> Result<Self, ParseIntError>;

  /// The text of the value in `radix`, from 2 to 36, which `from_str_radix` reads back, as the
  /// inherent `to_str_radix` writes it: `-` before the digits of the magnitude of a negative
  /// value, and lowercase letters.
  ///
  /// # Panics
  ///
  /// Panics if `radix` is not from 2 to 36, reporting the caller.
  #[cfg(any(feature = "std", feature = "alloc"))]
  #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
  #[must_use]
  #[track_caller]
  fn to_str_radix(&self, radix: u32) -> std::string::String;

  nonzero_table!(Uint, trait_items![]);
}

/// A non-zero unsigned integer of a fixed number of bits: [`NonZeroUint`] and
/// [`core::num::NonZero`] of `u8` to `u128`.
///
/// The methods are the inherent methods of the same names on [`NonZeroUint`], which a concrete
/// inline type reaches without this trait, also in constant contexts: the addition of an integer
/// that may be zero, the next power of two, the logarithms, the midpoint, the square root, the
/// division rounded up, the bit width and the cast to [`Signed`](Self::Signed).
///
/// ```
/// use core::num::NonZero;
///
/// use numo::{
///   NonZeroInt, NonZeroUint, UnsignedNonZero,
///   typenum::U7,
///   i7, u7,
/// };
///
/// // The number of decimal digits of a value.
/// fn digits<T: UnsignedNonZero>(value: &T) -> u32 {
///   value.ilog10() + 1
/// }
///
/// let hundred = NonZeroUint::<U7>::new(u7::new(100)).unwrap();
/// assert_eq!(digits(&hundred), 3);
/// assert_eq!(digits(&NonZero::<u16>::new(1000).unwrap()), 4);
/// assert_eq!(hundred.checked_add(&u7::new(27)), Some(NonZeroUint::<U7>::MAX));
/// assert_eq!(hundred.checked_add(&u7::new(28)), None);
/// assert_eq!(hundred.saturating_add(&u7::new(28)), NonZeroUint::<U7>::MAX);
/// assert_eq!(NonZeroUint::<U7>::MAX.cast_signed(), NonZeroInt::<U7>::new(i7::new(-1)).unwrap());
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait UnsignedNonZero: FixedNonZero {
  /// The non-zero signed integer of the same width in a storage of the same size:
  /// `core::num::NonZero<i8>` for `core::num::NonZero<u8>` (and so on up to `NonZero<i128>` for
  /// `NonZero<u128>`), `NonZeroInt<B, core::num::NonZero<i8>>` for
  /// `NonZeroUint<B, core::num::NonZero<u8>>`, and `NonZeroInt<B, [L; N]>` for
  /// `NonZeroUint<B, [L; N]>`.
  type Signed;

  nonzero_uint_table!(trait_items![]);
}

/// A non-zero signed integer of a fixed number of bits, in two's complement: [`NonZeroInt`] and
/// [`core::num::NonZero`] of `i8` to `i128`.
///
/// The methods are the inherent methods of the same names on [`NonZeroInt`], which a concrete
/// inline type reaches without this trait, also in constant contexts: the sign queries, the
/// negation and the absolute value in their forms, `unsigned_abs` and the cast to
/// [`Unsigned`](Self::Unsigned).
///
/// ```
/// use core::num::NonZero;
///
/// use numo::{
///   NonZeroInt, SignedNonZero,
///   typenum::U7,
///   u7,
/// };
///
/// // The distance from zero, which also holds that of `MIN`.
/// fn distance<T: SignedNonZero>(value: &T) -> T::Unsigned {
///   value.unsigned_abs()
/// }
///
/// let min = NonZeroInt::<U7>::MIN;
/// assert!(min.is_negative());
/// assert_eq!(min.checked_abs(), None);
/// assert_eq!(min.saturating_abs(), NonZeroInt::<U7>::MAX);
/// assert_eq!(distance(&min).get(), u7::new(64));
/// assert_eq!(distance(&NonZero::<i8>::MIN), NonZero::<u8>::new(128).unwrap());
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait SignedNonZero: FixedNonZero {
  /// The non-zero unsigned integer of the same width in a storage of the same size:
  /// `core::num::NonZero<u8>` for `core::num::NonZero<i8>` (and so on up to `NonZero<u128>` for
  /// `NonZero<i128>`), `NonZeroUint<B, core::num::NonZero<u8>>` for
  /// `NonZeroInt<B, core::num::NonZero<i8>>`, and `NonZeroUint<B, [L; N]>` for
  /// `NonZeroInt<B, [L; N]>`.
  type Unsigned;

  nonzero_int_table!(trait_items![]);
}

/// A non-zero integer with limits: [`NonZeroUint`] and [`NonZeroInt`] of at least one bit, and
/// [`core::num::NonZero`] of `u8` to `u128` and `i8` to `i128`.
///
/// [`min_value`](Self::min_value) and [`max_value`](Self::max_value) return the inherent constants
/// `MIN` and `MAX`. Zero bits hold no value but zero, so a non-zero integer of zero bits has no
/// limits and does not implement this trait. This trait requires `Clone` but not `Copy`, as
/// [`FixedNonZero`] does; [`ConstNonZeroLimits`] gives the limits to generic code as constants.
/// Generic code over `B: BitWidth` adds `B: NonZero`.
///
/// ```
/// use core::num::NonZero as NativeNonZero;
///
/// use numo::{
///   BitWidth, NonZeroInt, NonZeroLimits,
///   typenum::{NonZero, U7},
///   i7,
/// };
///
/// // The largest of the values, or the smallest value of the type if there are none.
/// fn largest<T: NonZeroLimits>(values: &[T]) -> T {
///   values.iter().fold(T::min_value(), |largest, value| largest.max(value.clone()))
/// }
///
/// fn limits<B: BitWidth + NonZero>() -> (NonZeroInt<B>, NonZeroInt<B>) {
///   (NonZeroInt::<B>::MIN, NonZeroInt::<B>::MAX)
/// }
///
/// let five = NonZeroInt::<U7>::new(i7::new(5)).unwrap();
/// assert_eq!(largest(&[five, NonZeroInt::<U7>::MIN]), five);
/// assert_eq!(largest::<NonZeroInt<U7>>(&[]), NonZeroInt::<U7>::MIN);
/// assert_eq!(largest::<NativeNonZero<i8>>(&[]), NativeNonZero::<i8>::MIN);
/// assert_eq!(limits::<U7>(), (NonZeroInt::<U7>::MIN, NonZeroInt::<U7>::MAX));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait NonZeroLimits: FixedNonZero {
  /// Returns the smallest value: one for unsigned non-zero integers, and `MIN` for signed ones.
  #[must_use]
  fn min_value() -> Self;

  /// Returns the largest value: `MAX`, which one signed bit holds as -1.
  #[must_use]
  fn max_value() -> Self;
}

/// A non-zero integer whose limits are constants: [`NonZeroUint`] and [`NonZeroInt`] of at least
/// one bit, over a `Copy` storage whose integer holds the value inline, and [`core::num::NonZero`]
/// of `u8` to `u128` and `i8` to `i128`.
///
/// `MIN` and `MAX` are the inherent constants of the same names, which a concrete type reaches
/// without this trait, also in constant contexts. Generic code reads them through this trait as
/// `T::MIN` and `T::MAX`, also in a generic `const fn`, which cannot call
/// [`min_value`](NonZeroLimits::min_value) or [`max_value`](NonZeroLimits::max_value). The
/// supertrait `Copy` lets generic code use a value again without cloning it.
///
/// ```
/// use core::num::NonZero;
///
/// use numo::{ConstNonZeroLimits, NonZeroInt, NonZeroUint, typenum::U7};
///
/// // The limits, in a constant context.
/// const fn limits<T: ConstNonZeroLimits>() -> [T; 2] {
///   [T::MIN, T::MAX]
/// }
///
/// const NATIVE: [NonZero<u8>; 2] = limits();
/// const UNSIGNED: [NonZeroUint<U7>; 2] = limits();
/// const SIGNED: [NonZeroInt<U7>; 2] = limits();
/// assert_eq!(NATIVE, [NonZero::<u8>::MIN, NonZero::<u8>::MAX]);
/// assert_eq!(UNSIGNED, [NonZeroUint::<U7>::MIN, NonZeroUint::<U7>::MAX]);
/// assert_eq!(SIGNED, [NonZeroInt::<U7>::MIN, NonZeroInt::<U7>::MAX]);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait ConstNonZeroLimits: NonZeroLimits + Copy {
  /// The smallest value.
  const MIN: Self;

  /// The largest value.
  const MAX: Self;
}

/// An integer and its non-zero integer: [`Uint`] and [`Int`], whose
/// [`NonZero`](Self::NonZero) is the [`NonZeroUint`] or [`NonZeroInt`] of the same width over the
/// non-zero storage of its storage, and `u8` to `u128` and `i8` to `i128`, whose
/// [`NonZero`](Self::NonZero) is [`core::num::NonZero`]`<Self>`, which [`NonZeroOf`] names.
///
/// ```
/// use core::num::NonZero;
///
/// use numo::{FixedNonZero, IntegerNonZero, NonZeroOf, i256, u7};
///
/// const FIVE: NonZeroOf<u7> = NonZeroOf::<u7>::new(u7::new(5)).unwrap();
///
/// // The first value that is not zero.
/// fn first<T: IntegerNonZero + Clone>(values: &[T]) -> Option<NonZeroOf<T>> {
///   values.iter().cloned().find_map(NonZeroOf::<T>::new)
/// }
///
/// assert_eq!(first(&[0u8, 5]), NonZero::new(5u8));
/// assert_eq!(first(&[u7::ZERO, u7::new(5)]), Some(FIVE));
/// assert_eq!(first(&[i256::ZERO]), None);
/// assert_eq!(size_of::<Option<NonZeroOf<u8>>>(), 1);
/// assert_eq!(size_of::<Option<NonZeroOf<u7>>>(), 1);
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
pub trait IntegerNonZero: Sealed + Sized {
  /// The non-zero integer of the same width and storage size: `core::num::NonZero<Self>` for `u8`
  /// to `u128` and `i8` to `i128`, `NonZeroUint<B, R::NonZero>` for `Uint<B, R>`, and
  /// `NonZeroInt<B, R::NonZero>` for `Int<B, R>`.
  type NonZero: FixedNonZero<Integer = Self>;
}

/// The non-zero integer of the integer `T`: `NonZeroOf<u8>` is `core::num::NonZero<u8>`,
/// `NonZeroOf<u7>` is `NonZeroUint<U7, core::num::NonZero<u8>>`, and `NonZeroOf<i256>` is
/// `NonZeroInt<U256, [u64; 4]>`. It names the non-zero integer of any fixed-width native integer or
/// alias of [`aliases`](crate::aliases).
pub type NonZeroOf<T> = <T as IntegerNonZero>::NonZero;

// The constants and methods are the inherent ones, which `Self::` names first, and the functions
// without an inherent counterpart compute zero and the limits with the sealed storage methods,
// without a constant: the sealed `zero` and `cast::limit`. The storage trait and `Clone`, the
// supertrait, are the whole bound.
impl<B: FitsBits<R>, R: UintRepr + Clone> FixedInteger for Uint<B, R> {
  const BITS: u32 = Self::BITS;
  const SIGNED: bool = Self::SIGNED;

  #[inline]
  fn zero() -> Self {
    Self::wrap(R::zero(Token::new()))
  }

  #[inline]
  fn min_value() -> Self {
    limit(false)
  }

  #[inline]
  fn max_value() -> Self {
    limit(true)
  }

  // The radix is checked here, before the storage parses, so that the panic reports the caller.
  #[inline]
  #[track_caller]
  fn from_str_radix(src: &str, radix: u32) -> Result<Self, ParseIntError> {
    check_radix(radix);
    R::from_str_radix_bits(src.as_bytes(), radix, B::U32, Token::new()).map(Self::wrap)
  }

  #[cfg(any(feature = "std", feature = "alloc"))]
  #[inline]
  #[track_caller]
  fn to_str_radix(&self, radix: u32) -> std::string::String {
    Self::to_str_radix(self, radix)
  }

  integer_query_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr + Clone> FixedInteger for Int<B, R> {
  const BITS: u32 = Self::BITS;
  const SIGNED: bool = Self::SIGNED;

  #[inline]
  fn zero() -> Self {
    Self::wrap(R::zero(Token::new()))
  }

  #[inline]
  fn min_value() -> Self {
    limit(false)
  }

  #[inline]
  fn max_value() -> Self {
    limit(true)
  }

  // The radix is checked here, before the storage parses, so that the panic reports the caller.
  #[inline]
  #[track_caller]
  fn from_str_radix(src: &str, radix: u32) -> Result<Self, ParseIntError> {
    check_radix(radix);
    R::from_str_radix_bits(src.as_bytes(), radix, B::U32, Token::new()).map(Self::wrap)
  }

  #[cfg(any(feature = "std", feature = "alloc"))]
  #[inline]
  #[track_caller]
  fn to_str_radix(&self, radix: u32) -> std::string::String {
    Self::to_str_radix(self, radix)
  }

  integer_query_table!(generic_items![]);
}

// The compound assignments need a storage that holds the value in place, and `FixedInteger`, the
// supertrait, a storage that is `Clone`.
impl<B: FitsBits<R>, R: UintReprMut + Clone> IntegerAssign for Uint<B, R> {}

impl<B: FitsBits<R>, R: IntReprMut + Clone> IntegerAssign for Int<B, R> {}

impl<B: FitsBits<R>, R: InlineUintRepr> ConstFixedInteger for Uint<B, R> {
  const ZERO: Self = Self::ZERO;
  const MIN: Self = Self::MIN;
  const MAX: Self = Self::MAX;
}

impl<B: FitsBits<R>, R: InlineIntRepr> ConstFixedInteger for Int<B, R> {
  const ZERO: Self = Self::ZERO;
  const MIN: Self = Self::MIN;
  const MAX: Self = Self::MAX;
}

impl<B: FitsBits<R>, R: UintRepr> UnsignedFixedInteger for Uint<B, R> {
  type Signed = Int<B, <R as UintRepr>::Signed>;

  uint_sign_table!(generic_items![]);
  uint_wide_table!(generic_items![]);
  uint_mixed_table!(generic_items![]);
}

// The absolute value of a value that is not negative is the value itself, and the wrapped one of
// `MIN` is `MIN`, so the storage is `Clone`.
impl<B: FitsBits<R>, R: IntRepr + Clone> SignedFixedInteger for Int<B, R> {
  type Unsigned = Uint<B, <R as IntRepr>::Unsigned>;

  signed_query_table!(generic_items![]);
  int_sign_table!(generic_items![]);
  int_wide_table!(generic_items![]);
  int_mixed_table!(generic_items![]);
  signed_unchecked_table!(generic_items![]);
}

// One is the inline zero with bit 0 set, stored once, without a constant.
impl<B: FitsBits<R> + NonZero, R: UintRepr + Clone> IntegerOne for Uint<B, R> {
  #[inline]
  fn one() -> Self {
    unsigned_one()
  }
}

impl<B: FitsBits<R> + IsGreater<U1, Output = True>, R: IntRepr + Clone> IntegerOne for Int<B, R> {
  #[inline]
  fn one() -> Self {
    signed_one()
  }
}

impl<B: FitsBits<R> + NonZero, R: InlineUintRepr> ConstIntegerOne for Uint<B, R> {
  const ONE: Self = Self::ONE;
}

impl<B: FitsBits<R> + IsGreater<U1, Output = True>, R: InlineIntRepr> ConstIntegerOne
  for Int<B, R>
{
  const ONE: Self = Self::ONE;
}

// The conversions from slices call the readers of limbs of the sealed storage traits, whose slices
// hold `L` for every array, also in this code generic over `L`.
impl<B, L, const N: usize> ArrayInteger for Uint<B, [L; N]>
where
  B: FitsBits<[L; N]>,
  [L; N]: InlineUintRepr,
{
  type Array = [L; N];

  type Limb = L;

  #[inline]
  fn checked_from_limbs(limbs: [L; N]) -> Option<Self> {
    if <[L; N] as UintCore>::fits_bits(&limbs, B::U32, Token::new()) {
      Some(Self::wrap(limbs))
    } else {
      None
    }
  }

  #[inline]
  fn to_limbs(&self) -> [L; N] {
    self.repr
  }

  #[inline]
  fn as_limbs(&self) -> &[L; N] {
    &self.repr
  }

  #[inline]
  fn into_limbs(self) -> [L; N] {
    self.repr
  }

  #[inline]
  fn checked_from_limbs_slice(limbs: &[L]) -> Option<Self> {
    <[L; N] as UintCore>::checked_read_limbs(limbs, B::U32, Token::new()).map(Self::wrap)
  }

  #[inline]
  fn wrapping_from_limbs_slice(limbs: &[L]) -> Self {
    Self::wrap(<[L; N] as UintCore>::wrapping_read_limbs(
      limbs,
      B::U32,
      Token::new(),
    ))
  }

  #[inline]
  fn overflowing_from_limbs_slice(limbs: &[L]) -> (Self, bool) {
    match <Self as ArrayInteger>::checked_from_limbs_slice(limbs) {
      Some(value) => (value, false),
      None => (
        <Self as ArrayInteger>::wrapping_from_limbs_slice(limbs),
        true,
      ),
    }
  }

  #[inline]
  fn saturating_from_limbs_slice(limbs: &[L]) -> Self {
    Self::wrap(<[L; N] as UintCore>::saturating_read_limbs(
      limbs,
      B::U32,
      Token::new(),
    ))
  }

  #[inline]
  #[track_caller]
  fn strict_from_limbs_slice(limbs: &[L]) -> Self {
    match <Self as ArrayInteger>::checked_from_limbs_slice(limbs) {
      Some(value) => value,
      None => strict_limbs_slice(),
    }
  }
}

impl<B, L, const N: usize> ArrayInteger for Int<B, [L; N]>
where
  B: FitsBits<[L; N]>,
  [L; N]: InlineIntRepr,
{
  type Array = [L; N];

  type Limb = L;

  #[inline]
  fn checked_from_limbs(limbs: [L; N]) -> Option<Self> {
    if <[L; N] as IntCore>::fits_bits(&limbs, B::U32, Token::new()) {
      Some(Self::wrap(limbs))
    } else {
      None
    }
  }

  #[inline]
  fn to_limbs(&self) -> [L; N] {
    self.repr
  }

  #[inline]
  fn as_limbs(&self) -> &[L; N] {
    &self.repr
  }

  #[inline]
  fn into_limbs(self) -> [L; N] {
    self.repr
  }

  #[inline]
  fn checked_from_limbs_slice(limbs: &[L]) -> Option<Self> {
    <[L; N] as IntCore>::checked_read_limbs(limbs, B::U32, Token::new()).map(Self::wrap)
  }

  #[inline]
  fn wrapping_from_limbs_slice(limbs: &[L]) -> Self {
    Self::wrap(<[L; N] as IntCore>::wrapping_read_limbs(
      limbs,
      B::U32,
      Token::new(),
    ))
  }

  #[inline]
  fn overflowing_from_limbs_slice(limbs: &[L]) -> (Self, bool) {
    match <Self as ArrayInteger>::checked_from_limbs_slice(limbs) {
      Some(value) => (value, false),
      None => (
        <Self as ArrayInteger>::wrapping_from_limbs_slice(limbs),
        true,
      ),
    }
  }

  #[inline]
  fn saturating_from_limbs_slice(limbs: &[L]) -> Self {
    Self::wrap(<[L; N] as IntCore>::saturating_read_limbs(
      limbs,
      B::U32,
      Token::new(),
    ))
  }

  #[inline]
  #[track_caller]
  fn strict_from_limbs_slice(limbs: &[L]) -> Self {
    match <Self as ArrayInteger>::checked_from_limbs_slice(limbs) {
      Some(value) => value,
      None => strict_limbs_slice(),
    }
  }
}

impl<B, L, const N: usize> FromLimbs for Uint<B, [L; N]>
where
  B: FillsRepr<[L; N]>,
  [L; N]: InlineUintRepr,
{
  #[inline]
  fn from_limbs(limbs: [L; N]) -> Self {
    Self::wrap(limbs)
  }
}

impl<B, L, const N: usize> FromLimbs for Int<B, [L; N]>
where
  B: FillsRepr<[L; N]>,
  [L; N]: InlineIntRepr,
{
  #[inline]
  fn from_limbs(limbs: [L; N]) -> Self {
    Self::wrap(limbs)
  }
}

/// The helpers of the rows of [`Uint`] and [`Int`] in the generic implementations of the traits,
/// over every storage, which an inherent block of each storage defines as `const fn`s: those read
/// the constants, copy the value, write the field and test a storage for zero, and the inherent
/// items win over these in a `Self::` path.
pub(crate) trait Rows: Sized {
  /// The inline storage, which a row that sees raw storages computes.
  type Inline;

  /// The storage of the integer of the other sign, which a mixed-sign row computes.
  type ComplementRepr;

  /// The integer of the other sign of the same width and storage size.
  type Complement;

  /// The storage of the unsigned magnitude, which a row such as `checked_lcm` computes.
  type MagnitudeRepr;

  /// The unsigned integer of the same width and storage size.
  type Magnitude;

  /// Whether arithmetic over this storage may place working space on the heap.
  const HEAP: bool;

  /// The bound that a saturating row returns: the largest value if `max`, and the smallest
  /// otherwise.
  fn bound(max: bool) -> Self;

  /// A clone of `self`, for a row that returns its operand.
  fn duplicate(&self) -> Self
  where
    Self: Clone;

  /// The integer of `repr`, the inline storage that a row computes, in a storage of its own.
  fn of(repr: Self::Inline) -> Self;

  /// The integer of `repr`, the storage of the other sign that a mixed-sign row computes.
  fn complement(repr: Self::ComplementRepr) -> Self::Complement;

  /// The unsigned integer of `repr`, the unsigned storage that a magnitude row computes.
  fn magnitude(repr: Self::MagnitudeRepr) -> Self::Magnitude;

  /// Stores `repr`, the inline storage that a row computes, in the storage of `self`.
  fn store(&mut self, repr: Self::Inline);

  /// Returns `true` if `repr`, an inline storage that a row computes, holds zero.
  fn holds_zero(repr: &Self::Inline) -> bool;

  /// Extracts `Self::BITS` bits of `source` starting at `start`, or panics if `start + Self::BITS`
  /// exceeds `source_bits`.
  #[track_caller]
  fn field(source: u128, start: u32, source_bits: u32) -> Self;
}

// The limits come from their words, without a constant. Only `duplicate` clones, and it alone needs
// `Clone`, which the storage traits do not require: no generic row clones a storage unless its
// implementation bounds `Clone`.
impl<B: FitsBits<R>, R: UintRepr> Rows for Uint<B, R> {
  type Inline = R::Inline;
  type ComplementRepr = <R as UintRepr>::Signed;
  type Complement = Int<B, <R as UintRepr>::Signed>;
  type MagnitudeRepr = R;
  type Magnitude = Self;

  const HEAP: bool = R::HEAP;

  #[inline]
  fn bound(max: bool) -> Self {
    limit(max)
  }

  #[inline]
  fn duplicate(&self) -> Self
  where
    Self: Clone,
  {
    self.clone()
  }

  #[inline]
  fn of(repr: R::Inline) -> Self {
    Self::wrap(R::from_inline(repr, Token::new()))
  }

  #[inline]
  fn complement(repr: <R as UintRepr>::Signed) -> Int<B, <R as UintRepr>::Signed> {
    Int::wrap(repr)
  }

  #[inline]
  fn magnitude(repr: R) -> Self {
    Self::wrap(repr)
  }

  #[inline]
  fn store(&mut self, repr: R::Inline) {
    self.repr.set_inline(repr, Token::new());
  }

  #[inline]
  fn holds_zero(repr: &R::Inline) -> bool {
    <R::Inline as UintCore>::is_zero(repr, Token::new())
  }

  #[inline]
  #[track_caller]
  fn field(source: u128, start: u32, source_bits: u32) -> Self {
    if start as u64 + Self::BITS as u64 > source_bits as u64 {
      super::arithmetic::domain::bit_field();
    }
    Self::wrap(R::from_field_bits(source, start, Self::BITS, Token::new()))
  }
}

impl<B: FitsBits<R>, R: IntRepr> Rows for Int<B, R> {
  type Inline = R::Inline;
  type ComplementRepr = <R as IntRepr>::Unsigned;
  type Complement = Uint<B, <R as IntRepr>::Unsigned>;
  type MagnitudeRepr = <R as IntRepr>::Unsigned;
  type Magnitude = Uint<B, <R as IntRepr>::Unsigned>;

  const HEAP: bool = R::HEAP;

  #[inline]
  fn bound(max: bool) -> Self {
    limit(max)
  }

  #[inline]
  fn duplicate(&self) -> Self
  where
    Self: Clone,
  {
    self.clone()
  }

  #[inline]
  fn of(repr: R::Inline) -> Self {
    Self::wrap(R::from_inline(repr, Token::new()))
  }

  #[inline]
  fn complement(repr: <R as IntRepr>::Unsigned) -> Uint<B, <R as IntRepr>::Unsigned> {
    Uint::wrap(repr)
  }

  #[inline]
  fn magnitude(repr: <R as IntRepr>::Unsigned) -> Uint<B, <R as IntRepr>::Unsigned> {
    Uint::wrap(repr)
  }

  #[inline]
  fn store(&mut self, repr: R::Inline) {
    self.repr.set_inline(repr, Token::new());
  }

  #[inline]
  fn holds_zero(repr: &R::Inline) -> bool {
    <R::Inline as IntCore>::is_zero(repr, Token::new())
  }

  #[inline]
  #[track_caller]
  fn field(source: u128, start: u32, source_bits: u32) -> Self {
    if start as u64 + Self::BITS as u64 > source_bits as u64 {
      super::arithmetic::domain::bit_field();
    }
    Self::wrap(R::from_field_bits(source, start, Self::BITS, Token::new()))
  }
}

// The families need only the storage trait: the rows reach the limits and the storages through
// `Rows`, without a constant.
impl<B: FitsBits<R>, R: UintRepr> OverflowingOps for Uint<B, R> {
  overflowing_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr> OverflowingOps for Int<B, R> {
  overflowing_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: UintRepr> CheckedOps for Uint<B, R> {
  checked_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr> CheckedOps for Int<B, R> {
  checked_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: UintRepr> WrappingOps for Uint<B, R> {
  wrapping_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr> WrappingOps for Int<B, R> {
  wrapping_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: UintRepr> SaturatingOps for Uint<B, R> {
  saturating_table!(Uint, generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr> SaturatingOps for Int<B, R> {
  saturating_table!(Int, generic_items![]);
}

impl<B: FitsBits<R>, R: UintRepr> StrictOps for Uint<B, R> {
  strict_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr> StrictOps for Int<B, R> {
  strict_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: UintRepr> UncheckedOps for Uint<B, R> {
  unchecked_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr> UncheckedOps for Int<B, R> {
  unchecked_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: UintRepr> IntegerMath for Uint<B, R> {
  type Magnitude = Self;

  integer_math_table!(generic_items![]);
}

// The storage of the magnitude is the unsigned storage of `R`, which the sealed `IntCore` returns
// from `abs_diff`, so no other bound is needed.
impl<B: FitsBits<R>, R: IntRepr> IntegerMath for Int<B, R> {
  type Magnitude = Uint<B, <R as IntRepr>::Unsigned>;

  integer_math_table!(generic_items![]);
}

impl<B: FitsBits<R> + IsNotEqual<U1, Output = True>, R: UintRepr> ExtendedGcd for Uint<B, R> {
  type Coefficient = Int<B, <R as UintRepr>::Signed>;

  extended_gcd_table!(Uint, generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr> ExtendedGcd for Int<B, R> {
  type Coefficient = Self;

  extended_gcd_table!(Int, generic_items![]);
}

impl<B: FitsBits<R>, R: UintRepr> UnsignedMath for Uint<B, R> {
  uint_math_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr> SignedMath for Int<B, R> {
  int_math_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: UintRepr> ModularOps for Uint<B, R> {
  modular_table!(Uint, generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr> ModularOps for Int<B, R> {
  modular_table!(Int, generic_items![]);
}

// The bit methods read no constant either, so they need only the storage trait.
impl<B: FitsBits<R>, R: UintRepr> IntegerBits for Uint<B, R> {
  integer_bits_table!(generic_items![]);
  field_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr> IntegerBits for Int<B, R> {
  integer_bits_table!(generic_items![]);
  field_table!(generic_items![]);
}

// The signed storage of the size of `R` names the result on `UnsignedFixedInteger`, and needs no
// bound of its own: the sealed `UintCore` returns it from `cast_signed_bits`.
impl<B: FitsBits<R>, R: UintRepr> UnsignedBits for Uint<B, R> {
  uint_bits_table!(generic_items![]);
}

impl<B: FitsBits<R>, R: IntRepr> SignedBits for Int<B, R> {
  int_bits_table!(generic_items![]);
}

// The constants and the construction are written out, and the rows come from the tables. The bodies
// reach the storage through its sealed trait and the helpers of `Parts`, `Saturated` and
// `Absolute`, which need neither `Copy` nor a constant, so that every storage implements the
// traits.
impl<B: FitsBits<R::Integer>, R: NonZeroUintRepr> FixedNonZero for NonZeroUint<B, R> {
  type Integer = Uint<B, R::Integer>;

  const BITS: u32 = Self::BITS;

  #[inline]
  fn new(value: Uint<B, R::Integer>) -> Option<Self> {
    let repr = value.repr.to_nonzero(Token::new())?;
    Some(Self {
      value: Uint::wrap(repr),
    })
  }

  #[inline]
  fn get(self) -> Uint<B, R::Integer> {
    Uint::wrap(<R::Integer as UintCore>::from_nonzero(
      self.value.repr,
      Token::new(),
    ))
  }

  // The body has no unsafe code: it checks the value and panics on zero, in every build.
  #[inline]
  #[track_caller]
  unsafe fn new_unchecked(value: Uint<B, R::Integer>) -> Self {
    match <Self as FixedNonZero>::new(value) {
      Some(nonzero) => nonzero,
      None => zero_value(),
    }
  }

  // The radix is checked here, before the storage parses, so that the panic reports the caller.
  #[inline]
  #[track_caller]
  fn from_str_radix(src: &str, radix: u32) -> Result<Self, ParseIntError> {
    check_radix(radix);
    parse_unsigned(src, radix)
  }

  #[cfg(any(feature = "std", feature = "alloc"))]
  #[inline]
  #[track_caller]
  fn to_str_radix(&self, radix: u32) -> std::string::String {
    Self::to_str_radix(self, radix)
  }

  nonzero_table!(Uint, generic_items![]);
}

impl<B: FitsBits<R::Integer>, R: NonZeroIntRepr> FixedNonZero for NonZeroInt<B, R> {
  type Integer = Int<B, R::Integer>;

  const BITS: u32 = Self::BITS;

  #[inline]
  fn new(value: Int<B, R::Integer>) -> Option<Self> {
    let repr = value.repr.to_nonzero(Token::new())?;
    Some(Self {
      value: Int::wrap(repr),
    })
  }

  #[inline]
  fn get(self) -> Int<B, R::Integer> {
    Int::wrap(<R::Integer as IntCore>::from_nonzero(
      self.value.repr,
      Token::new(),
    ))
  }

  // The body has no unsafe code: it checks the value and panics on zero, in every build.
  #[inline]
  #[track_caller]
  unsafe fn new_unchecked(value: Int<B, R::Integer>) -> Self {
    match <Self as FixedNonZero>::new(value) {
      Some(nonzero) => nonzero,
      None => zero_value(),
    }
  }

  // The radix is checked here, before the storage parses, so that the panic reports the caller.
  #[inline]
  #[track_caller]
  fn from_str_radix(src: &str, radix: u32) -> Result<Self, ParseIntError> {
    check_radix(radix);
    parse_signed(src, radix)
  }

  #[cfg(any(feature = "std", feature = "alloc"))]
  #[inline]
  #[track_caller]
  fn to_str_radix(&self, radix: u32) -> std::string::String {
    Self::to_str_radix(self, radix)
  }

  nonzero_table!(Int, generic_items![]);
}

// The casts build the non-zero integer of the other sign through `Parts`, which needs no width
// relation of its storage.
impl<B: FitsBits<R::Integer>, R: NonZeroUintRepr> UnsignedNonZero for NonZeroUint<B, R> {
  type Signed = NonZeroInt<B, R::Signed>;

  nonzero_uint_table!(generic_items![]);
}

impl<B: FitsBits<R::Integer>, R: NonZeroIntRepr> SignedNonZero for NonZeroInt<B, R> {
  type Unsigned = NonZeroUint<B, R::Unsigned>;

  nonzero_int_table!(generic_items![]);
}

// The limits are computed with the sealed storage methods of the inline storage of the integer,
// which need no constant, and stored once.
impl<B: FitsBits<R::Integer> + NonZero, R: NonZeroUintRepr> NonZeroLimits for NonZeroUint<B, R> {
  #[inline]
  fn min_value() -> Self {
    // One, the lowest bit alone, which a width of one bit or more holds.
    let inline = <<R::Integer as UintCore>::Inline as UintCore>::zero(Token::new());
    match inline.with_bit(0, true, B::U32, Token::new()) {
      Some(one) => Self::known(Uint::wrap(<R::Integer as UintCore>::from_inline(
        one,
        Token::new(),
      ))),
      None => zero(),
    }
  }

  #[inline]
  fn max_value() -> Self {
    Self::saturated(true)
  }
}

impl<B: FitsBits<R::Integer> + NonZero, R: NonZeroIntRepr> NonZeroLimits for NonZeroInt<B, R> {
  #[inline]
  fn min_value() -> Self {
    Self::saturated(false)
  }

  #[inline]
  fn max_value() -> Self {
    Self::saturated(true)
  }
}

impl<B: FitsBits<R::Integer> + NonZero, R: NonZeroUintRepr + Copy> ConstNonZeroLimits
  for NonZeroUint<B, R>
where
  R::Integer: InlineUintRepr,
{
  const MIN: Self = Self::MIN;
  const MAX: Self = Self::MAX;
}

impl<B: FitsBits<R::Integer> + NonZero, R: NonZeroIntRepr + Copy> ConstNonZeroLimits
  for NonZeroInt<B, R>
where
  R::Integer: InlineIntRepr,
{
  const MIN: Self = Self::MIN;
  const MAX: Self = Self::MAX;
}

impl<B: FitsBits<R>, R: UintRepr> IntegerNonZero for Uint<B, R> {
  type NonZero = NonZeroUint<B, <R as UintRepr>::NonZero>;
}

impl<B: FitsBits<R>, R: IntRepr> IntegerNonZero for Int<B, R> {
  type NonZero = NonZeroInt<B, <R as IntRepr>::NonZero>;
}

#[cfg(test)]
mod tests;
