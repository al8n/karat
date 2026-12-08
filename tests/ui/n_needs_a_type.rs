use numo::{FixedInteger, n, u256};

// A literal takes its type from its context, and these contexts give it none: no expected type,
// either side of `+` (two forms take a value on the left, `Add<Self>` and `Add<&Self>`), a
// comparison (with itself and with the twelve native integers), the receiver of a method, and code
// generic over the integer. Each is in a function of its own, because the compiler reports only
// the first unknown type of a function.
fn no_expected_type() {
  let _value = n!(5);
}

fn right_operand(value: u256) -> u256 {
  value + n!(5)
}

fn left_operand(value: u256) -> u256 {
  n!(5) + value
}

fn right_of_a_comparison(value: u256) -> bool {
  value < n!(5)
}

fn method_receiver() -> u32 {
  n!(5).count_ones()
}

fn generic<T: FixedInteger>() -> T {
  n!(5)
}

// `&Self` on a method fixes the type without `as`, and `as Type` fixes it beside an operator or a
// comparison.
fn typed(value: u256) -> bool {
  value.checked_add(&n!(5)) == Some(value + n!(5 as u256)) && n!(5 as u256) < value
}

fn main() {
  no_expected_type();
  let _ = right_operand(u256::ZERO);
  let _ = left_operand(u256::ZERO);
  let _ = right_of_a_comparison(u256::ZERO);
  let _ = method_receiver();
  let _: u256 = generic();
  let _ = typed(u256::ZERO);
}
