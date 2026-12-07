//! The arithmetic modulo a modulus of `Uint`, through the table `modular_table!`.

/// Passes the arithmetic modulo a modulus of `Uint`, written `modular_table!(Uint, ..)`, to
/// `$callback`, after the tokens of `$args`: the remainder, the sum, the difference, the negation,
/// the product, the power and the inverse modulo a modulus, each with a checked form, which
/// returns `None` where the method panics.
macro_rules! modular_table {
  (Uint, $callback:ident! $args:tt) => {
    modular_table!(@rows $callback! $args [
      /// Modular exponentiation: `self^exp` modulo `modulus`, from zero to `modulus - 1`, with
      /// `self^0` one, also for a zero `self`, and zero at the modulus one. In a constant, the
      /// work grows with the bits of `exp` and the limbs of `modulus`: a power with a wide
      /// exponent and modulus can exceed the compiler's default limit for evaluating a constant,
      /// so such a constant may need `#[allow(long_running_const_eval)]`.
      ///
      /// # Panics
      ///
      /// Panics if `modulus` is zero, in every build, with the message of the native remainder.
      #[track_caller]
      fn pow_mod(&self, exp: &Self, modulus: &Self) -> Self
        = prim pow_mod(self, exp, modulus) as power {
          match power {
            Some(power) => Self::of(power),
            None => $crate::integer::arithmetic::domain::rem_by_zero(),
          }
        }

      /// Checked modular exponentiation: the power of [`pow_mod`](Self::pow_mod), or `None` if
      /// `modulus` is zero.
      fn checked_pow_mod(&self, exp: &Self, modulus: &Self) -> Option<Self>
        = prim pow_mod(self, exp, modulus) as power {
          match power {
            Some(power) => Some(Self::of(power)),
            None => None,
          }
        }
    ]);
  };
  // The rows that both signs share, with the power of the sign in `$power`.
  (@rows $callback:ident! $args:tt [$($power:tt)*]) => {
    $callback! { $args
      /// Remainder modulo a modulus: `self` modulo `modulus`, from zero to `modulus - 1`, which is
      /// `self % modulus`, under the name of the family.
      ///
      /// # Panics
      ///
      /// Panics if `modulus` is zero, in every build, with the message of the native remainder.
      #[track_caller]
      fn reduce_mod(&self, modulus: &Self) -> Self
        = prim div_rem_euclid_bits(self, modulus; Self::BITS) as division {
          match division {
            Some((_, remainder, _)) => Self::of(remainder),
            None => $crate::integer::arithmetic::domain::rem_by_zero(),
          }
        }

      /// Checked remainder modulo a modulus: the remainder of [`reduce_mod`](Self::reduce_mod), or
      /// `None` if `modulus` is zero.
      fn checked_reduce_mod(&self, modulus: &Self) -> Option<Self>
        = prim div_rem_euclid_bits(self, modulus; Self::BITS) as division {
          match division {
            Some((_, remainder, _)) => Some(Self::of(remainder)),
            None => None,
          }
        }

      /// Modular addition: `self + rhs` modulo `modulus`, from zero to `modulus - 1`, with
      /// operands at or above the modulus taken as their remainders, also where the sum passes
      /// `MAX`.
      ///
      /// # Panics
      ///
      /// Panics if `modulus` is zero, in every build, with the message of the native remainder.
      #[track_caller]
      fn add_mod(&self, rhs: &Self, modulus: &Self) -> Self
        = prim add_mod(self, rhs, modulus) as sum {
          match sum {
            Some(sum) => Self::of(sum),
            None => $crate::integer::arithmetic::domain::rem_by_zero(),
          }
        }

      /// Checked modular addition: the sum of [`add_mod`](Self::add_mod), or `None` if `modulus`
      /// is zero.
      fn checked_add_mod(&self, rhs: &Self, modulus: &Self) -> Option<Self>
        = prim add_mod(self, rhs, modulus) as sum {
          match sum {
            Some(sum) => Some(Self::of(sum)),
            None => None,
          }
        }

      /// Modular subtraction: `self - rhs` modulo `modulus`, from zero to `modulus - 1`, with
      /// operands at or above the modulus taken as their remainders, also where `rhs` is the
      /// larger.
      ///
      /// # Panics
      ///
      /// Panics if `modulus` is zero, in every build, with the message of the native remainder.
      #[track_caller]
      fn sub_mod(&self, rhs: &Self, modulus: &Self) -> Self
        = prim sub_mod(self, rhs, modulus) as difference {
          match difference {
            Some(difference) => Self::of(difference),
            None => $crate::integer::arithmetic::domain::rem_by_zero(),
          }
        }

      /// Checked modular subtraction: the difference of [`sub_mod`](Self::sub_mod), or `None` if
      /// `modulus` is zero.
      fn checked_sub_mod(&self, rhs: &Self, modulus: &Self) -> Option<Self>
        = prim sub_mod(self, rhs, modulus) as difference {
          match difference {
            Some(difference) => Some(Self::of(difference)),
            None => None,
          }
        }

      /// Modular negation: `-self` modulo `modulus`, from zero to `modulus - 1`, which is zero for
      /// a `self` that is a multiple of `modulus`.
      ///
      /// # Panics
      ///
      /// Panics if `modulus` is zero, in every build, with the message of the native remainder.
      #[track_caller]
      fn neg_mod(&self, modulus: &Self) -> Self
        = prim neg_mod(self, modulus) as negation {
          match negation {
            Some(negation) => Self::of(negation),
            None => $crate::integer::arithmetic::domain::rem_by_zero(),
          }
        }

      /// Checked modular negation: the negation of [`neg_mod`](Self::neg_mod), or `None` if
      /// `modulus` is zero.
      fn checked_neg_mod(&self, modulus: &Self) -> Option<Self>
        = prim neg_mod(self, modulus) as negation {
          match negation {
            Some(negation) => Some(Self::of(negation)),
            None => None,
          }
        }

      /// Modular multiplication: `self * rhs` modulo `modulus`, from zero to `modulus - 1`, with
      /// operands at or above the modulus taken as their remainders, whatever the width of the
      /// product.
      ///
      /// # Panics
      ///
      /// Panics if `modulus` is zero, in every build, with the message of the native remainder.
      #[track_caller]
      fn mul_mod(&self, rhs: &Self, modulus: &Self) -> Self
        = prim mul_mod(self, rhs, modulus) as product {
          match product {
            Some(product) => Self::of(product),
            None => $crate::integer::arithmetic::domain::rem_by_zero(),
          }
        }

      /// Checked modular multiplication: the product of [`mul_mod`](Self::mul_mod), or `None` if
      /// `modulus` is zero.
      fn checked_mul_mod(&self, rhs: &Self, modulus: &Self) -> Option<Self>
        = prim mul_mod(self, rhs, modulus) as product {
          match product {
            Some(product) => Some(Self::of(product)),
            None => None,
          }
        }

      $($power)*

      /// Modular inverse: the value from zero to `modulus - 1` whose product with `self` is one
      /// modulo `modulus`, or `None` if `self` and `modulus` have a common factor. At the modulus
      /// one it is `Some(0)`, which is its own inverse there.
      ///
      /// # Panics
      ///
      /// Panics if `modulus` is zero, in every build, with the message of the native remainder,
      /// although it returns an `Option`, as [`div_exact`](crate::IntegerMath::div_exact) panics
      /// on a zero divisor.
      #[track_caller]
      fn inv_mod(&self, modulus: &Self) -> Option<Self>
        = prim inv_mod(self, modulus) as inverse {
          match inverse {
            Some(Some(inverse)) => Some(Self::of(inverse)),
            Some(None) => None,
            None => $crate::integer::arithmetic::domain::rem_by_zero(),
          }
        }

      /// Checked modular inverse: the inverse of [`inv_mod`](Self::inv_mod), or `None` if
      /// `modulus` is zero or `self` has no inverse modulo `modulus`.
      fn checked_inv_mod(&self, modulus: &Self) -> Option<Self>
        = prim inv_mod(self, modulus) as inverse {
          match inverse {
            Some(Some(inverse)) => Some(Self::of(inverse)),
            _ => None,
          }
        }
    }
  };
}
