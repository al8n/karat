//! Bitwise (`!`, `&`, `|`, `^`, `&=`, `|=`, `^=`) and logical shift (`<<`, `>>`, `<<=`, `>>=`)
//! operators for [`FixedBytes`].

use core::ops::{
  BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not, Shl, ShlAssign, Shr,
  ShrAssign,
};

use super::{BytesRepr, BytesReprMut, FitsBytes, FixedBytes, repr::BytesCore};
use crate::layout::Token;

impl<B: FitsBytes<R>, R: BytesRepr> Not for FixedBytes<B, R> {
  type Output = Self;

  #[inline]
  fn not(mut self) -> Self {
    let value = self
      .repr
      .inline(Token::new())
      .not_bits(B::U32, Token::new());
    self.repr.set_inline(value, Token::new());
    self
  }
}

impl<B: FitsBytes<R>, R: BytesRepr> Not for &FixedBytes<B, R> {
  type Output = FixedBytes<B, R>;

  #[inline]
  fn not(self) -> FixedBytes<B, R> {
    let value = self
      .repr
      .inline(Token::new())
      .not_bits(B::U32, Token::new());
    FixedBytes::wrap(R::from_inline(value, Token::new()))
  }
}

macro_rules! fixed_bytes_bitwise_operator {
  ($op:ident $method:ident, $assign:ident $assign_method:ident, $core:ident) => {
    impl<B: FitsBytes<R>, R: BytesRepr> $op for FixedBytes<B, R> {
      type Output = Self;

      #[inline]
      fn $method(mut self, rhs: Self) -> Self {
        let value = self
          .repr
          .inline(Token::new())
          .$core(rhs.repr.inline(Token::new()), Token::new());
        self.repr.set_inline(value, Token::new());
        self
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<&FixedBytes<B, R>> for FixedBytes<B, R> {
      type Output = Self;

      #[inline]
      fn $method(mut self, rhs: &Self) -> Self {
        let value = self
          .repr
          .inline(Token::new())
          .$core(rhs.repr.inline(Token::new()), Token::new());
        self.repr.set_inline(value, Token::new());
        self
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<FixedBytes<B, R>> for &FixedBytes<B, R> {
      type Output = FixedBytes<B, R>;

      #[inline]
      fn $method(self, mut rhs: FixedBytes<B, R>) -> FixedBytes<B, R> {
        let value = self
          .repr
          .inline(Token::new())
          .$core(rhs.repr.inline(Token::new()), Token::new());
        rhs.repr.set_inline(value, Token::new());
        rhs
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<&FixedBytes<B, R>> for &FixedBytes<B, R> {
      type Output = FixedBytes<B, R>;

      #[inline]
      fn $method(self, rhs: &FixedBytes<B, R>) -> FixedBytes<B, R> {
        let value = self
          .repr
          .inline(Token::new())
          .$core(rhs.repr.inline(Token::new()), Token::new());
        FixedBytes::wrap(R::from_inline(value, Token::new()))
      }
    }

    impl<B: FitsBytes<R>, R: BytesReprMut> $assign<&FixedBytes<B, R>> for FixedBytes<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: &Self) {
        let value = self
          .repr
          .inline(Token::new())
          .$core(rhs.repr.inline(Token::new()), Token::new());
        self.repr.set_inline(value, Token::new());
      }
    }

    impl<B: FitsBytes<R>, R: BytesReprMut> $assign for FixedBytes<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: Self) {
        $assign::$assign_method(self, &rhs);
      }
    }
  };
}

fixed_bytes_bitwise_operator!(BitAnd bitand, BitAndAssign bitand_assign, and);
fixed_bytes_bitwise_operator!(BitOr bitor, BitOrAssign bitor_assign, or);
fixed_bytes_bitwise_operator!(BitXor bitxor, BitXorAssign bitxor_assign, xor);

macro_rules! fixed_bytes_shift_operator {
  ($op:ident $method:ident, $assign:ident $assign_method:ident, $core:ident) => {
    impl<B: FitsBytes<R>, R: BytesRepr> $op<u32> for FixedBytes<B, R> {
      type Output = Self;

      #[inline]
      fn $method(mut self, rhs: u32) -> Self {
        let value = self
          .repr
          .inline(Token::new())
          .$core(rhs, B::U32, Token::new());
        self.repr.set_inline(value, Token::new());
        self
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<&u32> for FixedBytes<B, R> {
      type Output = Self;

      #[inline]
      fn $method(self, rhs: &u32) -> Self {
        <Self as $op<u32>>::$method(self, *rhs)
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<u32> for &FixedBytes<B, R> {
      type Output = FixedBytes<B, R>;

      #[inline]
      fn $method(self, rhs: u32) -> FixedBytes<B, R> {
        let value = self
          .repr
          .inline(Token::new())
          .$core(rhs, B::U32, Token::new());
        FixedBytes::wrap(R::from_inline(value, Token::new()))
      }
    }

    impl<B: FitsBytes<R>, R: BytesRepr> $op<&u32> for &FixedBytes<B, R> {
      type Output = FixedBytes<B, R>;

      #[inline]
      fn $method(self, rhs: &u32) -> FixedBytes<B, R> {
        <Self as $op<u32>>::$method(self, *rhs)
      }
    }

    impl<B: FitsBytes<R>, R: BytesReprMut> $assign<u32> for FixedBytes<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: u32) {
        let value = self
          .repr
          .inline(Token::new())
          .$core(rhs, B::U32, Token::new());
        self.repr.set_inline(value, Token::new());
      }
    }

    impl<B: FitsBytes<R>, R: BytesReprMut> $assign<&u32> for FixedBytes<B, R> {
      #[inline]
      fn $assign_method(&mut self, rhs: &u32) {
        <Self as $assign<u32>>::$assign_method(self, *rhs);
      }
    }
  };
}

fixed_bytes_shift_operator!(Shl shl, ShlAssign shl_assign, shl_bits);
fixed_bytes_shift_operator!(Shr shr, ShrAssign shr_assign, shr_bits);
