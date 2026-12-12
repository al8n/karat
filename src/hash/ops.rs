//! Bitwise (`!`, `&`, `|`, `^`, `&=`, `|=`, `^=`) and logical shift (`<<`, `>>`, `<<=`, `>>=`)
//! operators for [`FixedHash`].

use core::ops::{
  BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not, Shl, ShlAssign, Shr,
  ShrAssign,
};

use super::FixedHash;
use crate::{BytesRepr, BytesReprMut, FitsBytes};

impl<B: FitsBytes<R>, R: BytesRepr> Not for FixedHash<B, R> {
  type Output = Self;

  #[inline]
  fn not(self) -> Self {
    Self::from_fixed_bytes(!self.bytes)
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> Not for &FixedHash<B, R> {
  type Output = FixedHash<B, R>;

  #[inline]
  fn not(self) -> FixedHash<B, R> {
    FixedHash::from_fixed_bytes(!&self.bytes)
  }
}

macro_rules! fixed_hash_bitwise_operator {
  ($op:ident $method:ident, $assign:ident $assign_method:ident) => {
    impl<B: FitsBytes<R>, R: BytesRepr> $op for FixedHash<B, R> {
      type Output = Self;

      #[inline]
      fn $method(self, rhs: Self) -> Self {
        Self::from_fixed_bytes($op::$method(self.bytes, rhs.bytes))
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<&FixedHash<B, R>> for FixedHash<B, R> {
      type Output = Self;

      #[inline]
      fn $method(self, rhs: &Self) -> Self {
        Self::from_fixed_bytes($op::$method(self.bytes, &rhs.bytes))
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<FixedHash<B, R>> for &FixedHash<B, R> {
      type Output = FixedHash<B, R>;

      #[inline]
      fn $method(self, rhs: FixedHash<B, R>) -> FixedHash<B, R> {
        FixedHash::from_fixed_bytes($op::$method(&self.bytes, rhs.bytes))
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<&FixedHash<B, R>> for &FixedHash<B, R> {
      type Output = FixedHash<B, R>;

      #[inline]
      fn $method(self, rhs: &FixedHash<B, R>) -> FixedHash<B, R> {
        FixedHash::from_fixed_bytes($op::$method(&self.bytes, &rhs.bytes))
      }
    }

    impl<B: FitsBytes<R>, R: BytesReprMut> $assign<&FixedHash<B, R>> for FixedHash<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: &Self) {
        $assign::$assign_method(&mut self.bytes, &rhs.bytes);
      }
    }

    impl<B: FitsBytes<R>, R: BytesReprMut> $assign for FixedHash<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: Self) {
        $assign::$assign_method(&mut self.bytes, rhs.bytes);
      }
    }
  };
}

fixed_hash_bitwise_operator!(BitAnd bitand, BitAndAssign bitand_assign);
fixed_hash_bitwise_operator!(BitOr bitor, BitOrAssign bitor_assign);
fixed_hash_bitwise_operator!(BitXor bitxor, BitXorAssign bitxor_assign);

macro_rules! fixed_hash_shift_operator {
  ($op:ident $method:ident, $assign:ident $assign_method:ident) => {
    impl<B: FitsBytes<R>, R: BytesRepr> $op<u32> for FixedHash<B, R> {
      type Output = Self;

      #[inline]
      fn $method(self, rhs: u32) -> Self {
        Self::from_fixed_bytes($op::$method(self.bytes, rhs))
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<&u32> for FixedHash<B, R> {
      type Output = Self;

      #[inline]
      fn $method(self, rhs: &u32) -> Self {
        Self::from_fixed_bytes($op::$method(self.bytes, *rhs))
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<u32> for &FixedHash<B, R> {
      type Output = FixedHash<B, R>;

      #[inline]
      fn $method(self, rhs: u32) -> FixedHash<B, R> {
        FixedHash::from_fixed_bytes($op::$method(&self.bytes, rhs))
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<&u32> for &FixedHash<B, R> {
      type Output = FixedHash<B, R>;

      #[inline]
      fn $method(self, rhs: &u32) -> FixedHash<B, R> {
        FixedHash::from_fixed_bytes($op::$method(&self.bytes, *rhs))
      }
    }

    impl<B: FitsBytes<R>, R: BytesReprMut> $assign<u32> for FixedHash<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: u32) {
        $assign::$assign_method(&mut self.bytes, rhs);
      }
    }

    impl<B: FitsBytes<R>, R: BytesReprMut> $assign<&u32> for FixedHash<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: &u32) {
        $assign::$assign_method(&mut self.bytes, *rhs);
      }
    }
  };
}

fixed_hash_shift_operator!(Shl shl, ShlAssign shl_assign);
fixed_hash_shift_operator!(Shr shr, ShrAssign shr_assign);
