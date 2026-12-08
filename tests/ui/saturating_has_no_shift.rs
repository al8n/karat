use numo::{Saturating, Wrapping, i7, u7};

fn main() {
  // `Wrapping` shifts by `u32`, negates both `Uint` and `Int`, and has `next_power_of_two`.
  let _ = (Wrapping(u7::ONE) << 1, -Wrapping(u7::ONE), Wrapping(u7::ONE).next_power_of_two());
  let _ = -Saturating(i7::ONE);

  // `Saturating` has no shift operators, matching `core::num::Saturating`.
  let _ = Saturating(u7::ONE) << 1u32;
  let _ = Saturating(i7::ONE) >> 1u32;

  // `Saturating<Uint>` has no unary `-` and no `next_power_of_two`.
  let _ = -Saturating(u7::ONE);
  let _ = Saturating(u7::ONE).next_power_of_two();
}
