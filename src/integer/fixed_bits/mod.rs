//! Fixed-width bit arrays [`FixedBits<Bits, Repr>`](FixedBits).
//!
//! [`FixedBits`] holds `Bits` bits in any storage `Repr` of [`Uint`], with a `const fn` bridge and
//! zero-copy views with [`Uint`], bitwise operations, shifts that move bits out without
//! overflowing, bit and byte accessors, compile-time literals through [`n!`](crate::n), and
//! fixed-width hexadecimal text (`0x` followed by `2 * BYTES` digits), while omitting numeric
//! arithmetic.

use core::{
  borrow::{Borrow, BorrowMut},
  cmp::Ordering,
  fmt,
  hash::{Hash, Hasher},
  ops::{
    BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not, Shl, ShlAssign, Shr,
    ShrAssign,
  },
  str::FromStr,
};

use super::{
  ByteArray, FromByteArray, IntegerBits, IntegerByteOrder, IntegerBytes, ParseBitsError, Uint,
};
use crate::{
  format,
  layout::Token,
  width::{BitWidth, FitsBits, InlineUintRepr, UintCore, UintRepr, UintReprMut},
};

/// A fixed-width array of `Bits` bits, stored in `Repr`.
///
/// `FixedBits<Bits, Repr>` has `#[repr(transparent)]` over [`Uint<Bits, Repr>`](Uint), sharing its
/// width parameter, its default storage (`<Bits as BitWidth>::Unsigned`), every inline and heap
/// storage of [`Uint`], and its layout and ABI, while omitting arithmetic operators and numeric
/// traits so hashes, keys, masks, digests and bit vectors cannot be added or multiplied by
/// accident. Common widths in their default storages have lowercase aliases in
/// [`aliases`](crate::aliases) (re-exported at the crate root), from [`b0`](crate::b0) and
/// [`b1`](crate::b1) through [`b256`](crate::b256) to [`b4096`](crate::b4096), including the native
/// widths `b8` to `b128`.
///
/// # Bridge and views with `Uint`
///
/// The inner [`Uint`] is private and `FixedBits` adds no invariant or destructor beyond `Uint`, so
/// both types have the exact same layout and valid values. [`from_uint`], [`as_uint`] and
/// [`as_uint_mut`] cross between `FixedBits` and `Uint` by value and by reference in `const`
/// contexts as well as at run time, [`into_uint`] moves the inner `Uint` out at run time, and
/// `From`, [`Borrow`], [`BorrowMut`], [`AsRef`] and [`AsMut`] convert and borrow in generic code
/// (`Deref` is not implemented).
///
/// In the other direction, [`from_ref`](Self::from_ref) and [`from_mut`](Self::from_mut) view a
/// `&Uint<Bits, Repr>` or `&mut Uint<Bits, Repr>` directly as `&FixedBits<Bits, Repr>` or
/// `&mut FixedBits<Bits, Repr>` without copying or cloning (including when `Repr` is a `Box`, `Rc`
/// or `Arc` heap storage), [`from_slice`](Self::from_slice),
/// [`from_slice_mut`](Self::from_slice_mut), [`from_array_ref`](Self::from_array_ref),
/// [`from_array_mut`](Self::from_array_mut), [`as_inner_slice`](Self::as_inner_slice),
/// [`as_inner_slice_mut`](Self::as_inner_slice_mut), [`as_inner_array`](Self::as_inner_array) and
/// [`as_inner_array_mut`](Self::as_inner_array_mut) view slices and arrays both ways as
/// `const fn`s, and under `std` or `alloc` [`from_vec`](Self::from_vec),
/// [`into_inner_vec`](Self::into_inner_vec), [`from_boxed_slice`](Self::from_boxed_slice),
/// [`into_inner_boxed_slice`](Self::into_inner_boxed_slice),
/// [`from_rc_slice`](Self::from_rc_slice) and [`into_inner_rc_slice`](Self::into_inner_rc_slice) —
/// plus [`from_arc_slice`](Self::from_arc_slice) and
/// [`into_inner_arc_slice`](Self::into_inner_arc_slice) on targets with atomic pointers — convert
/// heap collections in place without reallocating.
///
/// [`Eq`], [`Ord`] and [`Hash`] delegate directly to the inner `Uint`: `Ord` compares from the most
/// significant bit down — the lexicographical order of the big-endian bytes, suitable for sorted
/// maps and sets — and `Hash` depends only on the bits and `Bits`, whatever the storage. Raw limb
/// access goes through `bits.as_uint().as_limbs()`.
///
/// # Operators and shifts
///
/// `!`, `&`, `|` and `^` are implemented for all four value and reference combinations over every
/// storage, with `&=`, `|=` and `^=` by value and by reference over mutable storages
/// (`R: UintReprMut`). `!` flips only the `Bits` bits of the width, keeping any unused storage bits
/// above `Bits` zero.
///
/// Shifts `<<` and `>>` (and `<<=`, `>>=`) take a `u32` or `&u32` bit count and shift bits out of
/// the `Bits`-bit window while shifting zeros in; a shift of `Bits` or more leaves all zeros and
/// never overflows or panics. Across the crate, the three types give `<<` and `>>` three distinct
/// meanings:
///
/// - [`Uint`] (`x << n`): overflows when `n >= Bits` (panicking or wrapping modulo `Bits` as
///   `overflow-checks` decides, matching native integers);
/// - [`Wrapping<Uint>`](crate::Wrapping) (`w << n`): reduces `n` modulo `Bits` in every build;
/// - [`FixedBits`] (`bits << n`): shifts bits out and zeros in, producing [`ZERO`](Self::ZERO)
///   whenever `n >= Bits`.
///
/// Over a `Box` heap storage, operators preserve [`Uint`]'s allocation contract: two references
/// allocate once, an operator with an owned operand reuses that operand's allocation (the left one
/// when both are owned), and compound assignments and [`clone_from`](Clone::clone_from) write in
/// place without allocating.
///
/// # Text, literals and `serde`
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
/// Over inline storages, [`n!`](crate::n) constructs compile-time bit-array literals checked
/// against `Bits` bits (as in `const MASK: b256 = n!(0xff);`, or `bits & n!(0x0f as b8)` beside an
/// operator). With the `serde` feature, `Serialize` and `Deserialize` use the fixed-width `0x`
/// hexadecimal string in every format (human-readable and binary alike), and
/// `numo::serde::{fixed_hex, be_bytes, le_bytes}` also accept `FixedBits`.
///
/// ```
/// use numo::{
///   FixedBits, ParseBitsError, Uint, Wrapping, b0, b32, b256, n,
///   typenum::U12,
/// };
///
/// const MASK: b256 = n!(0xff);
/// assert_eq!(MASK.count_ones(), 8);
/// assert_eq!((MASK >> 8u32), b256::ZERO);
///
/// // Three shift semantics on 12 bits:
/// let raw = Uint::<U12>::MAX;
/// assert_eq!(Wrapping(raw) << 12u32, Wrapping(raw));
/// assert_eq!(FixedBits::from_ref(&raw).to_string(), "0x0fff");
/// assert_eq!(FixedBits::from_uint(raw) << 12u32, FixedBits::<U12>::ZERO);
///
/// let word: b32 = "0xdeadbeef".parse().unwrap();
/// assert_eq!(word.to_be_bytes(), [0xde, 0xad, 0xbe, 0xef]);
/// assert_eq!(word.swap_bytes().to_string(), "0xefbeadde");
/// assert_eq!(format!("{word:_>12}"), "__0xdeadbeef");
/// assert_eq!(format!("{word:X}"), "DEADBEEF");
/// assert_eq!("0x1000".parse::<FixedBits<U12>>(), Err(ParseBitsError::Overflow));
/// assert_eq!(b0::ZERO.to_string(), "0x");
///
/// // Lenient hexadecimal input goes through `Uint::from_str_radix`.
/// let short = FixedBits::from_uint(Uint::<U12>::from_str_radix("ff", 16).unwrap());
/// assert_eq!(short.to_string(), "0x00ff");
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
  /// use numo::{Uint, b8, typenum::U8};
  ///
  /// let mut bits = b8::ZERO;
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

crate::view::transparent_views!(
  impl<B, R> FixedBits<B, R> => Uint<B, R>;
  doc:
    imports = "FixedBits, typenum::U7, u7",
    ty = "FixedBits<U7>",
    inner_ty = "u7",
    a = "u7::new(5)",
    b = "u7::new(9)",
    wrap_a = "FixedBits::from_uint(u7::new(5))",
    wrap_b = "FixedBits::from_uint(u7::new(9))"
);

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
  /// use numo::b256;
  ///
  /// assert_eq!(b256::BITS, 256);
  /// ```
  pub const BITS: u32 = Uint::<B, R>::BITS;

  /// The number of bytes, `ceil(Bits / 8)`.
  ///
  /// ```
  /// use numo::{FixedBits, b0, b256, typenum::U12};
  ///
  /// assert_eq!(b0::BYTES, 0);
  /// assert_eq!(FixedBits::<U12>::BYTES, 2);
  /// assert_eq!(b256::BYTES, 32);
  /// ```
  pub const BYTES: usize = Uint::<B, R>::BYTES;
}

impl<B: FitsBits<R>, R: InlineUintRepr> FixedBits<B, R> {
  /// All zero bits.
  ///
  /// ```
  /// use numo::b32;
  ///
  /// assert_eq!(b32::ZERO.to_string(), "0x00000000");
  /// ```
  pub const ZERO: Self = Self::from_uint(Uint::<B, R>::ZERO);
}

impl<B: FitsBits<R>, R: UintRepr> Not for FixedBits<B, R> {
  type Output = Self;

  #[inline]
  fn not(self) -> Self {
    Self::from_uint(!self.uint)
  }
}

impl<B: FitsBits<R>, R: UintRepr> Not for &FixedBits<B, R> {
  type Output = FixedBits<B, R>;

  #[inline]
  fn not(self) -> FixedBits<B, R> {
    FixedBits::from_uint(!&self.uint)
  }
}

/// Implements a binary bitwise operator in all four value/reference combinations and its compound
/// assignments by value and by reference, delegating directly to the inner [`Uint`]'s operators so
/// heap allocation counts match [`Uint`].
macro_rules! fixed_bits_bitwise_operator {
  ($op:ident $method:ident, $assign:ident $assign_method:ident) => {
    impl<B: FitsBits<R>, R: UintRepr> $op for FixedBits<B, R> {
      type Output = Self;

      #[inline]
      fn $method(self, rhs: Self) -> Self {
        Self::from_uint($op::$method(self.uint, rhs.uint))
      }
    }

    impl<B: FitsBits<R>, R: UintRepr> $op<&FixedBits<B, R>> for FixedBits<B, R> {
      type Output = Self;

      #[inline]
      fn $method(self, rhs: &Self) -> Self {
        Self::from_uint($op::$method(self.uint, &rhs.uint))
      }
    }

    impl<B: FitsBits<R>, R: UintRepr> $op<FixedBits<B, R>> for &FixedBits<B, R> {
      type Output = FixedBits<B, R>;

      #[inline]
      fn $method(self, rhs: FixedBits<B, R>) -> FixedBits<B, R> {
        FixedBits::from_uint($op::$method(&self.uint, rhs.uint))
      }
    }

    impl<B: FitsBits<R>, R: UintRepr> $op<&FixedBits<B, R>> for &FixedBits<B, R> {
      type Output = FixedBits<B, R>;

      #[inline]
      fn $method(self, rhs: &FixedBits<B, R>) -> FixedBits<B, R> {
        FixedBits::from_uint($op::$method(&self.uint, &rhs.uint))
      }
    }

    impl<B: FitsBits<R>, R: UintReprMut> $assign<&FixedBits<B, R>> for FixedBits<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: &Self) {
        $assign::$assign_method(&mut self.uint, &rhs.uint);
      }
    }

    impl<B: FitsBits<R>, R: UintReprMut> $assign for FixedBits<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: Self) {
        $assign::$assign_method(&mut self.uint, rhs.uint);
      }
    }
  };
}

fixed_bits_bitwise_operator!(BitAnd bitand, BitAndAssign bitand_assign);
fixed_bits_bitwise_operator!(BitOr bitor, BitOrAssign bitor_assign);
fixed_bits_bitwise_operator!(BitXor bitxor, BitXorAssign bitxor_assign);

/// Implements unbounded `<<`, `>>`, `<<=` and `>>=` by `u32` and `&u32` on `FixedBits<B, R>`: bits
/// shift out, zeros shift in, and a shift of `Bits` or more leaves zero without overflowing or
/// panicking. Owned operands and mutable targets store in place through `set_inline`.
macro_rules! fixed_bits_shift_operator {
  ($op:ident $method:ident, $assign:ident $assign_method:ident, $row:ident) => {
    impl<B: FitsBits<R>, R: UintRepr> $op<u32> for FixedBits<B, R> {
      type Output = Self;

      #[inline]
      fn $method(mut self, rhs: u32) -> Self {
        let value = self
          .uint
          .repr
          .inline(Token::new())
          .$row(rhs, B::U32, Token::new());
        self.uint.repr.set_inline(value, Token::new());
        self
      }
    }

    impl<B: FitsBits<R>, R: UintRepr> $op<&u32> for FixedBits<B, R> {
      type Output = Self;

      #[inline]
      fn $method(self, rhs: &u32) -> Self {
        <Self as $op<u32>>::$method(self, *rhs)
      }
    }

    impl<B: FitsBits<R>, R: UintRepr> $op<u32> for &FixedBits<B, R> {
      type Output = FixedBits<B, R>;

      #[inline]
      fn $method(self, rhs: u32) -> FixedBits<B, R> {
        let value = self
          .uint
          .repr
          .inline(Token::new())
          .$row(rhs, B::U32, Token::new());
        FixedBits::from_uint(Uint::wrap(R::from_inline(value, Token::new())))
      }
    }

    impl<B: FitsBits<R>, R: UintRepr> $op<&u32> for &FixedBits<B, R> {
      type Output = FixedBits<B, R>;

      #[inline]
      fn $method(self, rhs: &u32) -> FixedBits<B, R> {
        <Self as $op<u32>>::$method(self, *rhs)
      }
    }

    impl<B: FitsBits<R>, R: UintReprMut> $assign<u32> for FixedBits<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: u32) {
        let value = self
          .uint
          .repr
          .inline(Token::new())
          .$row(rhs, B::U32, Token::new());
        self.uint.repr.set_inline(value, Token::new());
      }
    }

    impl<B: FitsBits<R>, R: UintReprMut> $assign<&u32> for FixedBits<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: &u32) {
        <Self as $assign<u32>>::$assign_method(self, *rhs);
      }
    }
  };
}

fixed_bits_shift_operator!(Shl shl, ShlAssign shl_assign, unbounded_shl_bits);
fixed_bits_shift_operator!(Shr shr, ShrAssign shr_assign, unbounded_shr_bits);

impl<B, R> FixedBits<B, R>
where
  Uint<B, R>: IntegerBits,
{
  /// Returns the bit at `index` (from `0`, least significant, up), or `false` if `index >= Bits`.
  ///
  /// ```
  /// use numo::{b8, n};
  ///
  /// let bits: b8 = n!(0b0010_0100);
  /// assert!(bits.bit(2) && bits.bit(5));
  /// assert!(!bits.bit(0) && !bits.bit(8));
  /// ```
  #[must_use]
  #[inline]
  pub fn bit(&self, index: u32) -> bool {
    IntegerBits::bit(&self.uint, index)
  }

  /// Sets the bit at `index` if `value` is `true`, and clears it otherwise. On a shared heap
  /// storage such as `Rc`, it writes the updated value to a new allocation without changing other
  /// owners.
  ///
  /// # Panics
  ///
  /// Panics if `index >= Bits`, reporting the caller.
  ///
  /// ```
  /// use numo::{b8, n};
  ///
  /// let mut bits = b8::ZERO;
  /// bits.set_bit(4, true);
  /// assert_eq!(bits, n!(0x10 as b8));
  /// ```
  #[inline]
  #[track_caller]
  pub fn set_bit(&mut self, index: u32, value: bool) {
    IntegerBits::set_bit(&mut self.uint, index, value);
  }

  /// Returns the number of ones in the `Bits` bits of `self`.
  ///
  /// ```
  /// use numo::{FixedBits, n, typenum::U12};
  ///
  /// let bits: FixedBits<U12> = n!(0xfff);
  /// assert_eq!(bits.count_ones(), 12);
  /// ```
  #[must_use]
  #[inline]
  pub fn count_ones(&self) -> u32 {
    IntegerBits::count_ones(&self.uint)
  }

  /// Returns the number of zeros in the `Bits` bits of `self`.
  ///
  /// ```
  /// use numo::{FixedBits, n, typenum::U12};
  ///
  /// let bits: FixedBits<U12> = n!(0x00f);
  /// assert_eq!(bits.count_zeros(), 8);
  /// ```
  #[must_use]
  #[inline]
  pub fn count_zeros(&self) -> u32 {
    IntegerBits::count_zeros(&self.uint)
  }

  /// Returns the number of leading zeros in the `Bits` bits of `self`, from bit `Bits - 1` down
  /// (`Bits` when `self` is all zeros).
  ///
  /// ```
  /// use numo::{FixedBits, n, typenum::U12};
  ///
  /// let bits: FixedBits<U12> = n!(0x00f);
  /// assert_eq!(bits.leading_zeros(), 8);
  /// ```
  #[must_use]
  #[inline]
  pub fn leading_zeros(&self) -> u32 {
    IntegerBits::leading_zeros(&self.uint)
  }

  /// Returns the number of trailing zeros of `self`, from bit `0` up (`Bits` when `self` is all
  /// zeros).
  ///
  /// ```
  /// use numo::{b16, n};
  ///
  /// let bits: b16 = n!(0x0100);
  /// assert_eq!(bits.trailing_zeros(), 8);
  /// ```
  #[must_use]
  #[inline]
  pub fn trailing_zeros(&self) -> u32 {
    IntegerBits::trailing_zeros(&self.uint)
  }

  /// Returns the number of leading ones in the `Bits` bits of `self`, from bit `Bits - 1` down.
  ///
  /// ```
  /// use numo::{FixedBits, n, typenum::U12};
  ///
  /// let bits: FixedBits<U12> = n!(0xf00);
  /// assert_eq!(bits.leading_ones(), 4);
  /// ```
  #[must_use]
  #[inline]
  pub fn leading_ones(&self) -> u32 {
    IntegerBits::leading_ones(&self.uint)
  }

  /// Returns the number of trailing ones of `self`, from bit `0` up.
  ///
  /// ```
  /// use numo::{b16, n};
  ///
  /// let bits: b16 = n!(0x003f);
  /// assert_eq!(bits.trailing_ones(), 6);
  /// ```
  #[must_use]
  #[inline]
  pub fn trailing_ones(&self) -> u32 {
    IntegerBits::trailing_ones(&self.uint)
  }

  /// Returns the index of the most significant one bit in `self`, or `None` if `self` is all zeros.
  ///
  /// ```
  /// use numo::{b16, n};
  ///
  /// assert_eq!(b16::ZERO.highest_one(), None);
  /// assert_eq!(n!(0x0081 as b16).highest_one(), Some(7));
  /// ```
  #[must_use]
  #[inline]
  pub fn highest_one(&self) -> Option<u32> {
    IntegerBits::highest_one(&self.uint)
  }

  /// Returns the index of the least significant one bit in `self`, or `None` if `self` is all
  /// zeros.
  ///
  /// ```
  /// use numo::{b16, n};
  ///
  /// assert_eq!(b16::ZERO.lowest_one(), None);
  /// assert_eq!(n!(0x0084 as b16).lowest_one(), Some(2));
  /// ```
  #[must_use]
  #[inline]
  pub fn lowest_one(&self) -> Option<u32> {
    IntegerBits::lowest_one(&self.uint)
  }

  /// Reverses the order of the `Bits` bits of `self`, moving bit `i` to bit `Bits - 1 - i` at every
  /// width (including widths that are not a multiple of 8).
  ///
  /// ```
  /// use numo::{FixedBits, n, typenum::U7};
  ///
  /// let bits: FixedBits<U7> = n!(0b000_0001);
  /// assert_eq!(bits.reverse_bits(), n!(0b100_0000 as FixedBits<U7>));
  /// ```
  #[must_use]
  #[inline]
  pub fn reverse_bits(&self) -> Self {
    Self::from_uint(IntegerBits::reverse_bits(&self.uint))
  }

  /// Rotates the `Bits` bits of `self` left by `n` places modulo `Bits`.
  ///
  /// ```
  /// use numo::{FixedBits, n, typenum::U7};
  ///
  /// let bits: FixedBits<U7> = n!(0b100_0001);
  /// assert_eq!(bits.rotate_left(1), n!(0b000_0011 as FixedBits<U7>));
  /// ```
  #[must_use]
  #[inline]
  pub fn rotate_left(&self, n: u32) -> Self {
    Self::from_uint(IntegerBits::rotate_left(&self.uint, n))
  }

  /// Rotates the `Bits` bits of `self` right by `n` places modulo `Bits`.
  ///
  /// ```
  /// use numo::{FixedBits, n, typenum::U7};
  ///
  /// let bits: FixedBits<U7> = n!(0b000_0011);
  /// assert_eq!(bits.rotate_right(1), n!(0b100_0001 as FixedBits<U7>));
  /// ```
  #[must_use]
  #[inline]
  pub fn rotate_right(&self, n: u32) -> Self {
    Self::from_uint(IntegerBits::rotate_right(&self.uint, n))
  }
}

impl<B, R> FixedBits<B, R>
where
  Uint<B, R>: ByteArray,
{
  /// Returns the [`BYTES`](Self::BYTES) bytes of `self`, most significant first, up to 8192 bits.
  /// Any bits of the first byte above `Bits` are zeros.
  ///
  /// ```
  /// use numo::{b32, n};
  ///
  /// let bits: b32 = n!(0x0102_0304);
  /// assert_eq!(bits.to_be_bytes(), [1, 2, 3, 4]);
  /// ```
  #[must_use]
  #[inline]
  pub fn to_be_bytes(&self) -> <Uint<B, R> as ByteArray>::Bytes {
    ByteArray::to_be_bytes(&self.uint)
  }

  /// Returns the [`BYTES`](Self::BYTES) bytes of `self`, least significant first, up to 8192 bits.
  /// Any bits of the last byte above `Bits` are zeros.
  ///
  /// ```
  /// use numo::{b32, n};
  ///
  /// let bits: b32 = n!(0x0102_0304);
  /// assert_eq!(bits.to_le_bytes(), [4, 3, 2, 1]);
  /// ```
  #[must_use]
  #[inline]
  pub fn to_le_bytes(&self) -> <Uint<B, R> as ByteArray>::Bytes {
    ByteArray::to_le_bytes(&self.uint)
  }

  /// Creates a bit array from its big-endian byte array, returning `None` if any bit of the first
  /// byte at `Bits` or above is non-zero.
  ///
  /// ```
  /// use numo::{FixedBits, n, typenum::U12};
  ///
  /// assert_eq!(FixedBits::<U12>::checked_from_be_bytes([0x0f, 0xff]), Some(n!(0xfff)));
  /// assert_eq!(FixedBits::<U12>::checked_from_be_bytes([0x1f, 0xff]), None);
  /// ```
  #[must_use]
  #[inline]
  pub fn checked_from_be_bytes(bytes: <Uint<B, R> as ByteArray>::Bytes) -> Option<Self> {
    ByteArray::checked_from_be_bytes(bytes).map(Self::from_uint)
  }

  /// Creates a bit array from its little-endian byte array, returning `None` if any bit of the last
  /// byte at `Bits` or above is non-zero.
  ///
  /// ```
  /// use numo::{FixedBits, n, typenum::U12};
  ///
  /// assert_eq!(FixedBits::<U12>::checked_from_le_bytes([0xff, 0x0f]), Some(n!(0xfff)));
  /// assert_eq!(FixedBits::<U12>::checked_from_le_bytes([0xff, 0x1f]), None);
  /// ```
  #[must_use]
  #[inline]
  pub fn checked_from_le_bytes(bytes: <Uint<B, R> as ByteArray>::Bytes) -> Option<Self> {
    ByteArray::checked_from_le_bytes(bytes).map(Self::from_uint)
  }
}

impl<B, R> FixedBits<B, R>
where
  Uint<B, R>: FromByteArray,
{
  /// Creates a bit array of whole bytes (`Bits` a multiple of 8, up to 8192 bits) from its
  /// big-endian byte array.
  ///
  /// ```
  /// use numo::{b32, n};
  ///
  /// assert_eq!(b32::from_be_bytes([0xde, 0xad, 0xbe, 0xef]), n!(0xdead_beef as b32));
  /// ```
  #[must_use]
  #[inline]
  pub fn from_be_bytes(bytes: <Uint<B, R> as ByteArray>::Bytes) -> Self {
    Self::from_uint(FromByteArray::from_be_bytes(bytes))
  }

  /// Creates a bit array of whole bytes (`Bits` a multiple of 8, up to 8192 bits) from its
  /// little-endian byte array.
  ///
  /// ```
  /// use numo::{b32, n};
  ///
  /// assert_eq!(b32::from_le_bytes([0xef, 0xbe, 0xad, 0xde]), n!(0xdead_beef as b32));
  /// ```
  #[must_use]
  #[inline]
  pub fn from_le_bytes(bytes: <Uint<B, R> as ByteArray>::Bytes) -> Self {
    Self::from_uint(FromByteArray::from_le_bytes(bytes))
  }
}

impl<B, R> FixedBits<B, R>
where
  Uint<B, R>: IntegerByteOrder,
{
  /// Reverses the byte order of `self`, at a width of whole bytes.
  ///
  /// ```
  /// use numo::{b32, n};
  ///
  /// assert_eq!(n!(0x0102_0304 as b32).swap_bytes(), n!(0x0403_0201 as b32));
  /// ```
  #[must_use]
  #[inline]
  pub fn swap_bytes(&self) -> Self {
    Self::from_uint(IntegerByteOrder::swap_bytes(&self.uint))
  }
}

impl<B, R> FixedBits<B, R>
where
  Uint<B, R>: IntegerBytes,
{
  /// Creates a bit array from a big-endian byte slice of any length (empty reads zero), returning
  /// `None` if any bit at `Bits` or above is non-zero.
  ///
  /// ```
  /// use numo::{FixedBits, n, typenum::U12};
  ///
  /// assert_eq!(FixedBits::<U12>::checked_from_be_slice(&[0, 0x0f, 0xff]), Some(n!(0xfff)));
  /// assert_eq!(FixedBits::<U12>::checked_from_be_slice(&[0x10, 0x00]), None);
  /// ```
  #[must_use]
  #[inline]
  pub fn checked_from_be_slice(bytes: &[u8]) -> Option<Self> {
    IntegerBytes::checked_from_be_slice(bytes).map(Self::from_uint)
  }

  /// Creates a bit array from a little-endian byte slice of any length (empty reads zero),
  /// returning `None` if any bit at `Bits` or above is non-zero.
  ///
  /// ```
  /// use numo::{FixedBits, n, typenum::U12};
  ///
  /// assert_eq!(FixedBits::<U12>::checked_from_le_slice(&[0xff, 0x0f, 0]), Some(n!(0xfff)));
  /// assert_eq!(FixedBits::<U12>::checked_from_le_slice(&[0x00, 0x10]), None);
  /// ```
  #[must_use]
  #[inline]
  pub fn checked_from_le_slice(bytes: &[u8]) -> Option<Self> {
    IntegerBytes::checked_from_le_slice(bytes).map(Self::from_uint)
  }

  /// Copies the [`BYTES`](Self::BYTES) bytes of `self`, most significant first, to the start of
  /// `buf` and returns `BYTES`, leaving the remainder of `buf` unchanged.
  ///
  /// # Panics
  ///
  /// Panics if `buf.len() < BYTES`, reporting the caller.
  ///
  /// ```
  /// use numo::{b16, n};
  ///
  /// let mut buf = [0xff; 4];
  /// assert_eq!(n!(0x1234 as b16).copy_be_bytes_to(&mut buf), 2);
  /// assert_eq!(buf, [0x12, 0x34, 0xff, 0xff]);
  /// ```
  #[inline]
  #[track_caller]
  pub fn copy_be_bytes_to(&self, buf: &mut [u8]) -> usize {
    IntegerBytes::copy_be_bytes_to(&self.uint, buf)
  }

  /// Copies the [`BYTES`](Self::BYTES) bytes of `self`, least significant first, to the start of
  /// `buf` and returns `BYTES`, leaving the remainder of `buf` unchanged.
  ///
  /// # Panics
  ///
  /// Panics if `buf.len() < BYTES`, reporting the caller.
  ///
  /// ```
  /// use numo::{b16, n};
  ///
  /// let mut buf = [0xff; 4];
  /// assert_eq!(n!(0x1234 as b16).copy_le_bytes_to(&mut buf), 2);
  /// assert_eq!(buf, [0x34, 0x12, 0xff, 0xff]);
  /// ```
  #[inline]
  #[track_caller]
  pub fn copy_le_bytes_to(&self, buf: &mut [u8]) -> usize {
    IntegerBytes::copy_le_bytes_to(&self.uint, buf)
  }

  /// Returns byte `index` of `self` (`0` is the least significant byte, holding bits
  /// `8 * index..8 * index + 8`).
  ///
  /// # Panics
  ///
  /// Panics if `index >= BYTES`, reporting the caller.
  ///
  /// ```
  /// use numo::{b32, n};
  ///
  /// let bits: b32 = n!(0x0102_0304);
  /// assert_eq!(bits.byte(0), 4);
  /// assert_eq!(bits.byte(3), 1);
  /// ```
  #[must_use]
  #[inline]
  #[track_caller]
  pub fn byte(&self, index: usize) -> u8 {
    IntegerBytes::byte(&self.uint, index)
  }

  /// Returns the [`BYTES`](Self::BYTES) bytes of `self`, most significant first, in a `Vec<u8>`, at
  /// every width (including above 8192 bits).
  ///
  /// ```
  /// use numo::{b32, n};
  ///
  /// assert_eq!(n!(0x0102_0304 as b32).to_be_bytes_vec(), [1, 2, 3, 4]);
  /// ```
  #[cfg(any(feature = "std", feature = "alloc"))]
  #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
  #[must_use]
  #[inline]
  pub fn to_be_bytes_vec(&self) -> std::vec::Vec<u8> {
    IntegerBytes::to_be_bytes_vec(&self.uint)
  }

  /// Returns the [`BYTES`](Self::BYTES) bytes of `self`, least significant first, in a `Vec<u8>`,
  /// at every width (including above 8192 bits).
  ///
  /// ```
  /// use numo::{b32, n};
  ///
  /// assert_eq!(n!(0x0102_0304 as b32).to_le_bytes_vec(), [4, 3, 2, 1]);
  /// ```
  #[cfg(any(feature = "std", feature = "alloc"))]
  #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
  #[must_use]
  #[inline]
  pub fn to_le_bytes_vec(&self) -> std::vec::Vec<u8> {
    IntegerBytes::to_le_bytes_vec(&self.uint)
  }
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
