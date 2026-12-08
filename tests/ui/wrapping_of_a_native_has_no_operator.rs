use numo::{Saturating, Wrapping, u7};

fn main() {
  // `numo::Wrapping` and `numo::Saturating` implement operators for `Uint` and `Int`, while
  // `core::num::Wrapping` and `core::num::Saturating` cover the native integers.
  let _ = Wrapping(u7::ONE) + Wrapping(u7::ONE);
  let _ = Wrapping(1u64) + Wrapping(2u64);
  let _ = Saturating(1i32) + Saturating(2i32);
}
