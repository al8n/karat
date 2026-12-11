//! The bit operations of [`Uint`](crate::Uint) and [`Int`](crate::Int): the method tables of the
//! bit counts, the highest and the lowest one, the bit reversal, the rotations, the unbounded and
//! exact shifts, the bit at an index, the bit-field constructors (`extract_u8` to `extract_i128`)
//! with [`FieldOf`], the casts between the signs and the bitwise `const fn`s; and the operators
//! `!`, `&`, `|`, `^`, `<<` and `>>` with their compound assignments.
//!
//! The tables pass their rows to the callbacks of `tables`, as those of `arithmetic` do. Each
//! storage computes the bits of a value at the width `Bits`: those of `Uint` above the width are
//! zero, and those of `Int` copy the sign, so that a result has the bits that the native integer of
//! `Bits` bits would have. The overflowing, checked, wrapping, strict and unchecked shifts are rows
//! of the families, in `arithmetic`.
//!
//! The operators are implemented once for every storage, as those of `arithmetic` are. The bitwise
//! ones cannot overflow. A shift takes an amount of any primitive integer type; one below `Bits`
//! shifts by itself, and any other, negative or `Bits` or more, overflows: the operator repeats
//! the overflow of a native shift, so that `overflow-checks` decides whether it panics, and
//! otherwise shifts by the amount modulo `Bits`, as a mathematical integer.

use core::ops::{
  BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not, Shl, ShlAssign, Shr,
  ShrAssign,
};

use typenum::{IsLessOrEqual, LeEq, U8, U16, U32, U64, U128};

use super::{Int, Uint, WrappingOps, arithmetic::overflow};
use crate::{
  layout::Token,
  width::{FitsBits, IntCore, IntRepr, IntReprMut, UintCore, UintRepr, UintReprMut},
};

mod sealed {
  /// Implemented only for `B1`, the result of `Bits <= Source::BITS` when an integer's width is at
  /// most the bits of `Source`.
  #[diagnostic::on_unimplemented(
    message = "the bit field is wider than its source",
    label = "`Bits` is greater than the bits of the source",
    note = "`u8` and `i8` have 8 bits, `u16` and `i16` 16, `u32` and `i32` 32, \
            `u64` and `i64` 64, and `u128` and `i128` 128"
  )]
  pub trait FieldFits {}

  impl FieldFits for typenum::B1 {}

  /// Seals [`FieldOf`](super::FieldOf).
  pub trait FieldIn<Source> {}
}

/// Marks an integer whose width is at most the bits of the native integer `Source`, so that a bit
/// field of `Source` fills it.
///
/// [`Uint`](crate::Uint) and [`Int`](crate::Int) of 0 to `Source::BITS` bits implement
/// `FieldOf<Source>` for every storage, for each native integer `Source` from `u8` to `u128` and
/// `i8` to `i128`, and each native integer from `u8` to `u128` and `i8` to `i128` implements
/// `FieldOf<Source>` for every native `Source` at least as wide. The bit-field constructors
/// `extract_u8` to `extract_i128` require this bound, rejecting a target wider than its source at
/// compile time.
///
/// Code generic over a width `B: BitWidth` states the bound on the integer that it extracts:
///
/// ```
/// use numo::{BitWidth, FieldOf, IntegerBits, Uint, u7};
///
/// fn unpack_from_u32<B>(word: u32, start_bit: u32) -> Uint<B>
/// where
///   B: BitWidth,
///   Uint<B>: FieldOf<u32>,
/// {
///   Uint::<B>::extract_u32(word, start_bit)
/// }
///
/// assert_eq!(unpack_from_u32::<numo::typenum::U7>(0b101_0110_0000, 4), u7::new(0b101_0110));
/// ```
///
/// This trait is sealed and cannot be implemented outside this crate.
// The compiler shows this text to a generic caller whose bounds do not prove the relation; for a
// concrete width, it shows the text of `sealed::FieldFits` instead.
#[diagnostic::on_unimplemented(
  message = "the bit field is wider than its source",
  label = "`Bits` is not known to be at most the bits of `{Source}`",
  note = "add a `{Self}: FieldOf<{Source}>` bound"
)]
pub trait FieldOf<Source>: sealed::FieldIn<Source> {}

impl<T, Source> FieldOf<Source> for T where T: sealed::FieldIn<Source> {}

/// Implements [`sealed::FieldIn`] for [`Uint`] and [`Int`] of at most `$bits` bits over every
/// storage, for each native integer source of that width.
macro_rules! field_sources {
  ($($uint:ty, $int:ty: $bits:ty);+ $(;)?) => {$(
    impl<B, R> sealed::FieldIn<$uint> for Uint<B, R>
    where
      B: IsLessOrEqual<$bits>,
      LeEq<B, $bits>: sealed::FieldFits,
    {
    }

    impl<B, R> sealed::FieldIn<$int> for Uint<B, R>
    where
      B: IsLessOrEqual<$bits>,
      LeEq<B, $bits>: sealed::FieldFits,
    {
    }

    impl<B, R> sealed::FieldIn<$uint> for Int<B, R>
    where
      B: IsLessOrEqual<$bits>,
      LeEq<B, $bits>: sealed::FieldFits,
    {
    }

    impl<B, R> sealed::FieldIn<$int> for Int<B, R>
    where
      B: IsLessOrEqual<$bits>,
      LeEq<B, $bits>: sealed::FieldFits,
    {
    }
  )+};
}

field_sources!(
  u8, i8: U8;
  u16, i16: U16;
  u32, i32: U32;
  u64, i64: U64;
  u128, i128: U128;
);

/// Implements [`sealed::FieldIn`] for the native integers `$uint` and `$int` against every native
/// integer source at least as wide.
macro_rules! native_field_sources {
  ($($uint:ty, $int:ty: $($source:ty),+;)+) => {$($(
    impl sealed::FieldIn<$source> for $uint {}
    impl sealed::FieldIn<$source> for $int {}
  )+)+};
}

native_field_sources!(
  u8, i8: u8, i8, u16, i16, u32, i32, u64, i64, u128, i128;
  u16, i16: u16, i16, u32, i32, u64, i64, u128, i128;
  u32, i32: u32, i32, u64, i64, u128, i128;
  u64, i64: u64, i64, u128, i128;
  u128, i128: u128, i128;
);

/// Passes the bit methods of `Uint` and `Int` to `$callback`, after the tokens of `$args`.
macro_rules! integer_bits_table {
  ($callback:ident! $args:tt) => {
    $callback! { $args
      /// The number of ones in the binary representation of `self`, its `Bits` bits: for `Int`,
      /// the bits of its two's complement, without the copies of the sign that the storage holds
      /// above them.
      fn count_ones(&self) -> u32 = prim count_ones_bits(self; Self::BITS);

      /// The number of zeros in the `Bits` bits of `self`.
      fn count_zeros(&self) -> u32 {
        Self::BITS - self.count_ones()
      }

      /// The number of leading zeros in the `Bits` bits of `self`, from bit `Bits - 1` down: `Bits`
      /// for zero, and none for a negative `Int`.
      fn leading_zeros(&self) -> u32 = prim leading_zeros_bits(self; Self::BITS);

      /// The number of trailing zeros of `self`, from bit 0 up: `Bits` for zero.
      fn trailing_zeros(&self) -> u32 = prim trailing_zeros_bits(self; Self::BITS);

      /// The number of leading ones in the `Bits` bits of `self`, from bit `Bits - 1` down: none
      /// for an `Int` at least zero, and `Bits` for `MAX` of `Uint` and for -1.
      fn leading_ones(&self) -> u32 = prim leading_ones_bits(self; Self::BITS);

      /// The number of trailing ones of `self`, from bit 0 up: `Bits` for `MAX` of `Uint` and for
      /// -1.
      fn trailing_ones(&self) -> u32 = prim trailing_ones_bits(self; Self::BITS);

      /// The index of the highest one in the `Bits` bits of `self`, or `None` if `self` is zero:
      /// [`checked_ilog2`](crate::IntegerMath::checked_ilog2) for a value at least zero, and the
      /// sign bit, `Bits - 1`, for a negative `Int`.
      fn highest_one(&self) -> Option<u32> = prim highest_one_bits(self; Self::BITS);

      /// The index of the lowest one of `self`, or `None` if `self` is zero.
      fn lowest_one(&self) -> Option<u32> = prim lowest_one(self);

      /// `self` with only its highest one, or zero for zero: `MIN` for a negative `Int`.
      fn isolate_highest_one(&self) -> Self = prim value isolate_highest_one_bits(self; Self::BITS);

      /// `self` with only its lowest one, or zero for zero: `MIN` for `MIN` of `Int`.
      fn isolate_lowest_one(&self) -> Self = prim value isolate_lowest_one_bits(self; Self::BITS);

      /// The `Bits` bits of `self` in reverse order: bit `i` moves to bit `Bits - 1 - i`, at every
      /// width, also one that is not a whole number of bytes. For `Int`, bit 0 becomes the sign.
      fn reverse_bits(&self) -> Self = prim value reverse_bits_bits(self; Self::BITS);

      /// `self` rotated left by `n` places within its `Bits` bits: the bits shifted out at the top
      /// come back at the bottom. The rotation is by `n` modulo `Bits`, so by `Bits` it returns
      /// `self`; zero bits hold only zero, which every rotation returns. For `Int`, the rotation
      /// moves the sign bit like any other, so it can change the sign.
      fn rotate_left(&self, n: u32) -> Self = prim value rotate_left_bits(self; n, Self::BITS);

      /// `self` rotated right by `n` places within its `Bits` bits, as
      /// [`rotate_left`](Self::rotate_left) rotates left.
      fn rotate_right(&self, n: u32) -> Self = prim value rotate_right_bits(self; n, Self::BITS);

      /// Unbounded shift left: `self << rhs` within `Bits` bits, or zero if `rhs` is `Bits` or
      /// more, which shifts every bit out.
      fn unbounded_shl(&self, rhs: u32) -> Self
        = prim value unbounded_shl_bits(self; rhs, Self::BITS);

      /// Unbounded shift right: `self >> rhs`, arithmetic for `Int`. An amount of `Bits` or more
      /// shifts every bit out, which leaves zero, or -1 for a negative `Int`.
      fn unbounded_shr(&self, rhs: u32) -> Self
        = prim value unbounded_shr_bits(self; rhs, Self::BITS);

      /// Exact shift left: `self << rhs`, or `None` if `rhs` is `Bits` or more or the shift loses
      /// a bit: for `Uint` if it shifts out a one, and for `Int` if a bit that it shifts out, or
      /// the new sign bit, differs from the sign, so that `>> rhs` would not give `self` back. The
      /// native method is unstable ([#144336](https://github.com/rust-lang/rust/issues/144336)),
      /// and this one follows it.
      fn shl_exact(&self, rhs: u32) -> Option<Self>
        = prim shl_exact_bits(self; rhs, Self::BITS) as shifted {
          match shifted {
            Some(shifted) => Some(Self::of(shifted)),
            None => None,
          }
        }

      /// Exact shift right: `self >> rhs`, arithmetic for `Int`, or `None` if `rhs` is `Bits` or
      /// more or the shift loses a one, so that `<< rhs` would not give `self` back. The native
      /// method is unstable ([#144336](https://github.com/rust-lang/rust/issues/144336)), and this
      /// one follows it.
      fn shr_exact(&self, rhs: u32) -> Option<Self>
        = prim shr_exact_bits(self; rhs, Self::BITS) as shifted {
          match shifted {
            Some(shifted) => Some(Self::of(shifted)),
            None => None,
          }
        }

      /// Returns the bit at `index` of `self`, one of its `Bits` bits: `false` for `index` of
      /// `Bits` or more, also for a negative `Int`, whose storage holds copies of the sign above
      /// the width.
      fn bit(&self, index: u32) -> bool = prim bit(self; index, Self::BITS);

      /// Sets the bit at `index` of `self` if `value` is `true`, and clears it otherwise. For
      /// `Int`, the bit at `Bits - 1` is the sign, so setting or clearing it changes the sign. On
      /// a shared heap storage, such as an `Rc`, it puts the changed value in a new allocation, and
      /// the other owners of the old one keep their value.
      ///
      /// # Panics
      ///
      /// Panics if `index` is `Bits` or more, as every index is at zero bits: a bit outside the
      /// width cannot be written.
      #[track_caller]
      fn set_bit(&mut self, index: u32, value: bool)
        = prim with_bit(self; index, value, Self::BITS) as changed {
          match changed {
            Some(changed) => self.store(changed),
            None => $crate::integer::arithmetic::domain::bit_index(),
          }
        }
    }
  };
}

/// Passes the bit-field extraction constructors of `Uint` and `Int` to `$callback`, after the
/// tokens of `$args`.
macro_rules! field_table {
  ($callback:ident! $args:tt) => {
    $callback! { $args
      /// Extracts the `Bits` bits of `value` starting at `start_bit` (`start_bit..start_bit +
      /// Bits`), read unsigned for `Uint` and in two's complement for `Int`, whose sign is the top
      /// bit of the field: equivalent to `Self::wrapping_cast_from(value.unbounded_shr(start_bit))`
      /// (see [`wrapping_cast_from`](crate::BoundedCastFrom::wrapping_cast_from)) wherever the
      /// field lies within `value`. Zero bits return zero for every `start_bit` from `0` through
      /// `8`. The [`FieldOf`](crate::FieldOf) bound rejects a target wider than 8 bits at compile
      /// time; code generic over `B: BitWidth` states `where Uint<B>: FieldOf<u8>` (or
      /// `Int<B>: FieldOf<u8>`). Note: the standard library's unstable `extract_bits` is a
      /// different, mask-based bit-gather operation.
      ///
      /// # Panics
      ///
      /// Panics with `"the bit field is outside the source"` if `start_bit + Bits > 8`, reporting
      /// the caller, so in a constant such a range fails to compile.
      #[track_caller]
      fn extract_u8(value: u8, start_bit: u32) -> Self
      where
        Self: $crate::FieldOf<u8>
      {
        Self::field(value as u128, start_bit, u8::BITS)
      }

      /// Extracts the `Bits` bits of `value` starting at `start_bit`, read unsigned for `Uint` and
      /// in two's complement for `Int`, as [`extract_u8`](Self::extract_u8) does from a 16-bit
      /// unsigned source.
      ///
      /// # Panics
      ///
      /// Panics with `"the bit field is outside the source"` if `start_bit + Bits > 16`, reporting
      /// the caller.
      #[track_caller]
      fn extract_u16(value: u16, start_bit: u32) -> Self
      where
        Self: $crate::FieldOf<u16>
      {
        Self::field(value as u128, start_bit, u16::BITS)
      }

      /// Extracts the `Bits` bits of `value` starting at `start_bit`, read unsigned for `Uint` and
      /// in two's complement for `Int`, as [`extract_u8`](Self::extract_u8) does from a 32-bit
      /// unsigned source.
      ///
      /// # Panics
      ///
      /// Panics with `"the bit field is outside the source"` if `start_bit + Bits > 32`, reporting
      /// the caller.
      #[track_caller]
      fn extract_u32(value: u32, start_bit: u32) -> Self
      where
        Self: $crate::FieldOf<u32>
      {
        Self::field(value as u128, start_bit, u32::BITS)
      }

      /// Extracts the `Bits` bits of `value` starting at `start_bit`, read unsigned for `Uint` and
      /// in two's complement for `Int`, as [`extract_u8`](Self::extract_u8) does from a 64-bit
      /// unsigned source.
      ///
      /// # Panics
      ///
      /// Panics with `"the bit field is outside the source"` if `start_bit + Bits > 64`, reporting
      /// the caller.
      #[track_caller]
      fn extract_u64(value: u64, start_bit: u32) -> Self
      where
        Self: $crate::FieldOf<u64>
      {
        Self::field(value as u128, start_bit, u64::BITS)
      }

      /// Extracts the `Bits` bits of `value` starting at `start_bit`, read unsigned for `Uint` and
      /// in two's complement for `Int`, as [`extract_u8`](Self::extract_u8) does from a 128-bit
      /// unsigned source.
      ///
      /// # Panics
      ///
      /// Panics with `"the bit field is outside the source"` if `start_bit + Bits > 128`,
      /// reporting the caller.
      #[track_caller]
      fn extract_u128(value: u128, start_bit: u32) -> Self
      where
        Self: $crate::FieldOf<u128>
      {
        Self::field(value, start_bit, u128::BITS)
      }

      /// Extracts the `Bits` bits of the two's-complement representation of `value` starting at
      /// `start_bit`, read unsigned for `Uint` and in two's complement for `Int`, as
      /// [`extract_u8`](Self::extract_u8) does on `value.cast_unsigned()`.
      ///
      /// # Panics
      ///
      /// Panics with `"the bit field is outside the source"` if `start_bit + Bits > 8`, reporting
      /// the caller.
      #[track_caller]
      fn extract_i8(value: i8, start_bit: u32) -> Self
      where
        Self: $crate::FieldOf<i8>
      {
        Self::field(value.cast_unsigned() as u128, start_bit, i8::BITS)
      }

      /// Extracts the `Bits` bits of the two's-complement representation of `value` starting at
      /// `start_bit`, read unsigned for `Uint` and in two's complement for `Int`, as
      /// [`extract_u8`](Self::extract_u8) does on `value.cast_unsigned()`.
      ///
      /// # Panics
      ///
      /// Panics with `"the bit field is outside the source"` if `start_bit + Bits > 16`, reporting
      /// the caller.
      #[track_caller]
      fn extract_i16(value: i16, start_bit: u32) -> Self
      where
        Self: $crate::FieldOf<i16>
      {
        Self::field(value.cast_unsigned() as u128, start_bit, i16::BITS)
      }

      /// Extracts the `Bits` bits of the two's-complement representation of `value` starting at
      /// `start_bit`, read unsigned for `Uint` and in two's complement for `Int`, as
      /// [`extract_u8`](Self::extract_u8) does on `value.cast_unsigned()`.
      ///
      /// # Panics
      ///
      /// Panics with `"the bit field is outside the source"` if `start_bit + Bits > 32`, reporting
      /// the caller.
      #[track_caller]
      fn extract_i32(value: i32, start_bit: u32) -> Self
      where
        Self: $crate::FieldOf<i32>
      {
        Self::field(value.cast_unsigned() as u128, start_bit, i32::BITS)
      }

      /// Extracts the `Bits` bits of the two's-complement representation of `value` starting at
      /// `start_bit`, read unsigned for `Uint` and in two's complement for `Int`, as
      /// [`extract_u8`](Self::extract_u8) does on `value.cast_unsigned()`.
      ///
      /// # Panics
      ///
      /// Panics with `"the bit field is outside the source"` if `start_bit + Bits > 64`, reporting
      /// the caller.
      #[track_caller]
      fn extract_i64(value: i64, start_bit: u32) -> Self
      where
        Self: $crate::FieldOf<i64>
      {
        Self::field(value.cast_unsigned() as u128, start_bit, i64::BITS)
      }

      /// Extracts the `Bits` bits of the two's-complement representation of `value` starting at
      /// `start_bit`, read unsigned for `Uint` and in two's complement for `Int`, as
      /// [`extract_u8`](Self::extract_u8) does on `value.cast_unsigned()`.
      ///
      /// # Panics
      ///
      /// Panics with `"the bit field is outside the source"` if `start_bit + Bits > 128`,
      /// reporting the caller.
      #[track_caller]
      fn extract_i128(value: i128, start_bit: u32) -> Self
      where
        Self: $crate::FieldOf<i128>
      {
        Self::field(value.cast_unsigned(), start_bit, i128::BITS)
      }
    }
  };
}

/// The integer of the other sign of a cast row of the bit tables, named by `$args`: in an inherent
/// block of one storage the concrete integer that the table passes last, and in a trait the
/// associated type `$assoc`.
macro_rules! cast_other {
  ([], $assoc:ident) => {
    Self::$assoc
  };
  ([$core:ident], $assoc:ident) => {
    Self::$assoc
  };
  ([$layer:ident, $other:ty], $assoc:ident) => {
    $other
  };
  ([$group:ident, $layer:ident, &, $other:ty], $assoc:ident) => {
    $other
  };
}

/// Reads bit `$index` of `$self`, calling `IntegerBits::bit` in native integer impls to avoid
/// colliding with nightly's unstable inherent `bit`, and using `.bit` elsewhere so `const fn`
/// inherent methods remain constant.
macro_rules! read_bit {
  ([$core:ident], $self:ident, $index:expr) => {
    $crate::IntegerBits::bit(&$self, $index)
  };
  ($args:tt, $self:ident, $index:expr) => {
    $self.bit($index)
  };
}

/// Passes the bit methods of `Uint` alone to `$callback`, after the tokens of `$args`: the bit
/// width and the casts to `Int`. The checked and the strict cast read the sign bit of the result
/// with `bit`, so that every storage has them, and the storage computes the saturating one, whose
/// bound it builds only to return it.
macro_rules! uint_bits_table {
  ($callback:ident! $args:tt) => {
    $callback! { $args
      /// The number of bits that `self` needs, `Bits` less its leading zeros: zero for zero.
      fn bit_width(&self) -> u32 {
        Self::BITS - self.leading_zeros()
      }

      /// The bits of `self` read as the `Int` of the same width in a storage of the same size, its
      /// two's complement, as `as` casts a native integer: `MAX` becomes -1. On an `Int` over a
      /// native storage, [`Int::from_bits`](crate::Int::from_bits) and
      /// [`Int::try_from_bits`](crate::Int::try_from_bits) read a raw unsigned bit pattern
      /// directly, and [`Int::to_bits`](crate::Int::to_bits) returns it.
      #[doc(alias = "from_bits")]
      fn cast_signed(self) -> Self::Signed = prim signed cast_signed_bits(self; Self::BITS);

      /// Checked cast to the `Int` of the same width in a storage of the same size: `self`, or
      /// `None` if it is above the `MAX` of that `Int`, which is when bit `Bits - 1` is set, as the
      /// native `checked_cast_signed` does, still unstable
      /// ([#154650](https://github.com/rust-lang/rust/issues/154650)). Zero bits hold only zero,
      /// which converts.
      fn checked_cast_signed(self) -> Option<cast_other!($args, Signed)> {
        if read_bit!($args, self, Self::BITS.wrapping_sub(1)) {
          None
        } else {
          Some(self.cast_signed())
        }
      }

      /// Saturating cast to the `Int` of the same width in a storage of the same size: `self`, or
      /// the `MAX` of that `Int` if it is above it, as the native `saturating_cast_signed` does,
      /// still unstable ([#154650](https://github.com/rust-lang/rust/issues/154650)).
      fn saturating_cast_signed(self) -> Self::Signed
        = prim signed saturating_cast_signed_bits(self; Self::BITS);

      /// Strict cast to the `Int` of the same width in a storage of the same size: `self`, as the
      /// native `strict_cast_signed` does, still unstable
      /// ([#154650](https://github.com/rust-lang/rust/issues/154650)).
      ///
      /// # Panics
      ///
      /// Panics if `self` is above the `MAX` of that `Int`, in every build, with the message of the
      /// native `strict_cast_signed`, reporting the caller.
      #[track_caller]
      fn strict_cast_signed(self) -> cast_other!($args, Signed) {
        if read_bit!($args, self, Self::BITS.wrapping_sub(1)) {
          $crate::integer::arithmetic::overflow::cast()
        } else {
          self.cast_signed()
        }
      }
    }
  };
}

/// Passes the bit methods of `Int` alone to `$callback`, after the tokens of `$args`: the casts to
/// `Uint`. The checked and the strict cast read the sign with `bit`, so that every storage has
/// them, and the storage computes the saturating one, as for `uint_bits_table!`.
macro_rules! int_bits_table {
  ($callback:ident! $args:tt) => {
    $callback! { $args
      /// The `Bits` bits of `self`, its two's complement, as the `Uint` of the same width in a
      /// storage of the same size, as `as` casts a native integer: -1 becomes `MAX`. Over a native
      /// storage, [`Int::to_bits`](crate::Int::to_bits) returns the raw unsigned bit pattern
      /// directly, and [`Int::from_bits`](crate::Int::from_bits) and
      /// [`Int::try_from_bits`](crate::Int::try_from_bits) construct an `Int` from it.
      #[doc(alias = "to_bits")]
      fn cast_unsigned(self) -> Self::Magnitude
        = prim unsigned cast_unsigned_bits(self; Self::BITS);

      /// Checked cast to the `Uint` of the same width in a storage of the same size: `self`, or
      /// `None` if it is negative, as the native `checked_cast_unsigned` does, still unstable
      /// ([#154650](https://github.com/rust-lang/rust/issues/154650)).
      fn checked_cast_unsigned(self) -> Option<cast_other!($args, Magnitude)> {
        if read_bit!($args, self, Self::BITS.wrapping_sub(1)) {
          None
        } else {
          Some(self.cast_unsigned())
        }
      }

      /// Saturating cast to the `Uint` of the same width in a storage of the same size: `self`, or
      /// zero if it is negative, as the native `saturating_cast_unsigned` does, still unstable
      /// ([#154650](https://github.com/rust-lang/rust/issues/154650)).
      fn saturating_cast_unsigned(self) -> Self::Magnitude
        = prim unsigned saturating_cast_unsigned_bits(self; Self::BITS);

      /// Strict cast to the `Uint` of the same width in a storage of the same size: `self`, as the
      /// native `strict_cast_unsigned` does, still unstable
      /// ([#154650](https://github.com/rust-lang/rust/issues/154650)).
      ///
      /// # Panics
      ///
      /// Panics if `self` is negative, in every build, with the message of the native
      /// `strict_cast_unsigned`, reporting the caller.
      #[track_caller]
      fn strict_cast_unsigned(self) -> cast_other!($args, Magnitude) {
        if read_bit!($args, self, Self::BITS.wrapping_sub(1)) {
          $crate::integer::arithmetic::overflow::cast()
        } else {
          self.cast_unsigned()
        }
      }
    }
  };
}

/// Passes the bitwise `const fn`s of `Uint` and `Int` to `$callback`, after the tokens of `$args`,
/// for the inherent methods alone: generic code uses the operators, whose traits are the home of
/// these methods.
// The methods take the operands by value, as the methods of the operator traits do, rather than
// by reference: method syntax on a value then finds them before the methods of the traits, also
// where the traits are in scope, so that they serve constant contexts there too.
macro_rules! bitwise_table {
  ($callback:ident! $args:tt) => {
    $callback! { $args
      /// Bitwise and, `self & rhs`, as a `const fn` for constant contexts; other code uses the
      /// operator `&`. It takes the operands by value, as the method of `BitAnd` does, so that
      /// `a.bitand(b)` calls this method also where `core::ops::BitAnd` is in scope.
      fn bitand(self, rhs: Self) -> Self = prim value and(self, rhs);

      /// Bitwise or, `self | rhs`, as a `const fn` for constant contexts; other code uses the
      /// operator `|`. It takes the operands by value, as [`bitand`](Self::bitand) does.
      fn bitor(self, rhs: Self) -> Self = prim value or(self, rhs);

      /// Bitwise exclusive or, `self ^ rhs`, as a `const fn` for constant contexts; other code
      /// uses the operator `^`. It takes the operands by value, as [`bitand`](Self::bitand) does.
      fn bitxor(self, rhs: Self) -> Self = prim value xor(self, rhs);

      /// Bitwise complement, `!self`, as a `const fn` for constant contexts; other code uses the
      /// operator `!`. For `Uint`, every bit below `Bits` flips and the bits above stay zero; for
      /// `Int`, every bit flips, the copies of the sign included, so that `!x` is `-x - 1`. Zero
      /// bits hold only zero, its own complement. It takes the value, as `Not::not` does.
      fn not(self) -> Self = prim value not_bits(self; Self::BITS);
    }
  };
}

/// Implements the bitwise operator `$op`, `&`, `|` or `^`, in its four forms of values and
/// references, and its compound assignment `$assign` for a value and a reference, with the sealed
/// storage method `$primitive`, for every storage, `$repr`, and the assignments for a storage that
/// holds the value in place, `$repr_mut`. The form on two references combines the storages; the
/// forms with an owned operand combine the inline storages that the operands lend and store the
/// result in the owned operand, the left one when both are owned; and the compound assignments
/// combine them in the same way and store the result in their target. Nothing overflows, so
/// nothing panics, and as for the native integers the methods are not `#[track_caller]`.
macro_rules! bit_operator {
  // `$primitive` of the inline storages that `$lhs` and `$rhs` lend.
  (@combine $lhs:expr, $rhs:expr, $primitive:ident) => {
    $lhs.inline(Token::new()).$primitive($rhs.inline(Token::new()), Token::new())
  };
  (
    $type:ident: $repr:ident, $repr_mut:ident;
    $op:ident $method:ident, $assign:ident $assign_method:ident, $primitive:ident
  ) => {
    impl<B: FitsBits<R>, R: $repr> $op for $type<B, R> {
      type Output = Self;

      #[inline]
      fn $method(mut self, rhs: Self) -> Self {
        let value = bit_operator!(@combine self.repr, rhs.repr, $primitive);
        self.repr.set_inline(value, Token::new());
        self
      }
    }

    impl<B: FitsBits<R>, R: $repr> $op<&$type<B, R>> for $type<B, R> {
      type Output = Self;

      #[inline]
      fn $method(mut self, rhs: &Self) -> Self {
        let value = bit_operator!(@combine self.repr, rhs.repr, $primitive);
        self.repr.set_inline(value, Token::new());
        self
      }
    }

    impl<B: FitsBits<R>, R: $repr> $op<$type<B, R>> for &$type<B, R> {
      type Output = $type<B, R>;

      #[inline]
      fn $method(self, mut rhs: $type<B, R>) -> $type<B, R> {
        let value = bit_operator!(@combine self.repr, rhs.repr, $primitive);
        rhs.repr.set_inline(value, Token::new());
        rhs
      }
    }

    impl<B: FitsBits<R>, R: $repr> $op<&$type<B, R>> for &$type<B, R> {
      type Output = $type<B, R>;

      #[inline]
      fn $method(self, rhs: &$type<B, R>) -> $type<B, R> {
        $type::wrap(self.repr.$primitive(&rhs.repr, Token::new()))
      }
    }

    impl<B: FitsBits<R>, R: $repr_mut> $assign for $type<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: Self) {
        $assign::$assign_method(self, &rhs);
      }
    }

    impl<B: FitsBits<R>, R: $repr_mut> $assign<&$type<B, R>> for $type<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: &Self) {
        let value = bit_operator!(@combine self.repr, rhs.repr, $primitive);
        self.repr.set_inline(value, Token::new());
      }
    }
  };
}

bit_operator!(
  Uint: UintRepr, UintReprMut;
  BitAnd bitand, BitAndAssign bitand_assign, and
);
bit_operator!(
  Uint: UintRepr, UintReprMut;
  BitOr bitor, BitOrAssign bitor_assign, or
);
bit_operator!(
  Uint: UintRepr, UintReprMut;
  BitXor bitxor, BitXorAssign bitxor_assign, xor
);
bit_operator!(
  Int: IntRepr, IntReprMut;
  BitAnd bitand, BitAndAssign bitand_assign, and
);
bit_operator!(
  Int: IntRepr, IntReprMut;
  BitOr bitor, BitOrAssign bitor_assign, or
);
bit_operator!(
  Int: IntRepr, IntReprMut;
  BitXor bitxor, BitXorAssign bitxor_assign, xor
);

/// Implements `!` for a reference, with the sealed storage method `not_bits`, and for a value, on
/// the inline storage that it lends, which then stores the result, for every storage, `$repr`.
macro_rules! not_operator {
  ($type:ident: $repr:ident) => {
    impl<B: FitsBits<R>, R: $repr> Not for $type<B, R> {
      type Output = Self;

      #[inline]
      fn not(mut self) -> Self {
        let value = self
          .repr
          .inline(Token::new())
          .not_bits(Self::BITS, Token::new());
        self.repr.set_inline(value, Token::new());
        self
      }
    }

    impl<B: FitsBits<R>, R: $repr> Not for &$type<B, R> {
      type Output = $type<B, R>;

      #[inline]
      fn not(self) -> $type<B, R> {
        $type::wrap(self.repr.not_bits($type::<B, R>::BITS, Token::new()))
      }
    }
  };
}

not_operator!(Uint: UintRepr);
not_operator!(Int: IntRepr);

/// The amount `rhs` of a shift of `bits` bits, an unsigned primitive integer converted to `u128`,
/// modulo `bits`, and whether it is `bits` or more. Zero bits take no remainder: every amount
/// overflows them, and shifts their only value, zero, by nothing.
#[inline]
const fn unsigned_amount(rhs: u128, bits: u32) -> (u32, bool) {
  if rhs < bits as u128 {
    (rhs as u32, false)
  } else if bits == 0 {
    (0, true)
  } else {
    ((rhs % bits as u128) as u32, true)
  }
}

/// The amount `rhs` of a shift of `bits` bits, a signed primitive integer converted to `i128`,
/// modulo `bits`, the remainder of the Euclidean division, which is never negative, and whether it
/// is negative or `bits` or more, as [`unsigned_amount`] gives them.
#[inline]
const fn signed_amount(rhs: i128, bits: u32) -> (u32, bool) {
  if 0 <= rhs && rhs < bits as i128 {
    (rhs as u32, false)
  } else if bits == 0 {
    (0, true)
  } else {
    (rhs.rem_euclid(bits as i128) as u32, true)
  }
}

/// Implements the shift operator `$op`, `<<` or `>>`, with each primitive integer of `$amount` as
/// the amount, by value and by reference, on values and references, and its compound assignment
/// `$assign` with an amount and a reference to one, for every storage, `$repr`, and the
/// assignments for a storage that holds the value in place, `$repr_mut`. Each form takes the
/// amount, converted to `$wide`, modulo `Bits` with `$reduce`, and an amount that is negative or
/// `Bits` or more repeats the overflow of a native shift with `$forward`, which panics or not as
/// `overflow-checks` decides, before the shift by the remainder: the form on a reference with the
/// wrapping shift `$wrapping`, and the forms on a value and the compound assignments with the
/// sealed storage method `$row` on the inline storage that the value lends, which then stores the
/// result. The store comes after the shift, so that a panic leaves the target of an assignment
/// unchanged. Each form reports its caller, as the native operators do.
macro_rules! shift_operator {
  // The inline storage that `$repr` lends shifted by `$rhs`, converted to `$wide` and taken modulo
  // `$bits` by `$reduce`, with the sealed storage method `$row`: an amount that is negative or
  // `$bits` or more first repeats the overflow of a native shift with `$forward`.
  (
    @shifted $repr:expr, $rhs:expr, $reduce:ident as $wide:ty, $bits:expr, $row:ident,
    $forward:ident
  ) => {{
    let (amount, overflow) = $reduce($rhs as $wide, $bits);
    if overflow {
      overflow::$forward();
    }
    $repr.inline(Token::new()).$row(amount, $bits, Token::new()).0
  }};
  (
    $type:ident: $repr:ident, $repr_mut:ident;
    $op:ident $method:ident, $assign:ident $assign_method:ident, $wrapping:ident, $row:ident,
    $forward:ident;
    $reduce:ident as $wide:ty: $($amount:ty),+ $(,)?
  ) => {$(
    impl<B: FitsBits<R>, R: $repr> $op<$amount> for &$type<B, R> {
      type Output = $type<B, R>;

      #[inline]
      #[track_caller]
      fn $method(self, rhs: $amount) -> $type<B, R> {
        let (amount, overflow) = $reduce(rhs as $wide, $type::<B, R>::BITS);
        if overflow {
          overflow::$forward();
        }
        WrappingOps::$wrapping(self, amount)
      }
    }

    impl<B: FitsBits<R>, R: $repr> $op<&$amount> for &$type<B, R> {
      type Output = $type<B, R>;

      #[inline]
      #[track_caller]
      fn $method(self, rhs: &$amount) -> $type<B, R> {
        $op::$method(self, *rhs)
      }
    }

    impl<B: FitsBits<R>, R: $repr> $op<$amount> for $type<B, R> {
      type Output = Self;

      #[inline]
      #[track_caller]
      fn $method(mut self, rhs: $amount) -> Self {
        let value =
          shift_operator!(@shifted self.repr, rhs, $reduce as $wide, Self::BITS, $row, $forward);
        self.repr.set_inline(value, Token::new());
        self
      }
    }

    impl<B: FitsBits<R>, R: $repr> $op<&$amount> for $type<B, R> {
      type Output = Self;

      #[inline]
      #[track_caller]
      fn $method(self, rhs: &$amount) -> Self {
        $op::$method(self, *rhs)
      }
    }

    impl<B: FitsBits<R>, R: $repr_mut> $assign<$amount> for $type<B, R> {
      #[inline]
      #[track_caller]
      fn $assign_method(&mut self, rhs: $amount) {
        let value =
          shift_operator!(@shifted self.repr, rhs, $reduce as $wide, Self::BITS, $row, $forward);
        self.repr.set_inline(value, Token::new());
      }
    }

    impl<B: FitsBits<R>, R: $repr_mut> $assign<&$amount> for $type<B, R> {
      #[inline]
      #[track_caller]
      fn $assign_method(&mut self, rhs: &$amount) {
        $assign::$assign_method(self, *rhs);
      }
    }
  )+};
}

/// Implements `<<` and `>>` and their compound assignments for `$type` over the storages of
/// `$repr` and `$repr_mut`, with every primitive integer as the amount.
macro_rules! shift_operators {
  ($type:ident: $repr:ident, $repr_mut:ident) => {
    shift_operator!(
      $type: $repr, $repr_mut;
      Shl shl, ShlAssign shl_assign, wrapping_shl, overflowing_shl_bits, forward_shl;
      unsigned_amount as u128: u8, u16, u32, u64, u128, usize
    );
    shift_operator!(
      $type: $repr, $repr_mut;
      Shl shl, ShlAssign shl_assign, wrapping_shl, overflowing_shl_bits, forward_shl;
      signed_amount as i128: i8, i16, i32, i64, i128, isize
    );
    shift_operator!(
      $type: $repr, $repr_mut;
      Shr shr, ShrAssign shr_assign, wrapping_shr, overflowing_shr_bits, forward_shr;
      unsigned_amount as u128: u8, u16, u32, u64, u128, usize
    );
    shift_operator!(
      $type: $repr, $repr_mut;
      Shr shr, ShrAssign shr_assign, wrapping_shr, overflowing_shr_bits, forward_shr;
      signed_amount as i128: i8, i16, i32, i64, i128, isize
    );
  };
}

shift_operators!(Uint: UintRepr, UintReprMut);
shift_operators!(Int: IntRepr, IntReprMut);
