use numo::CheckedOps;

// With `CheckedOps` in scope, a method call on a reference `&u8` resolves to
// `<u8 as CheckedOps>::checked_next_multiple_of(&self, &u8)` at the first probe step (`&u8`),
// before dereferencing to inherent `u8::checked_next_multiple_of(self, u8)`, so a value argument
// fails with `E0308`. Dereferencing (`(*x).checked_next_multiple_of(2)`) or destructuring
// (`for &x in ...`) calls the inherent method on `u8` instead.
fn main() {
  for x in &[1u8, 2] {
    let _ = x.checked_next_multiple_of(2);
  }
}
