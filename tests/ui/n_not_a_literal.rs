use numo::{n, u256};

// The macro reads one literal token with an optional `-` before it: not a `+`, not an identifier,
// and not two tokens.
const VALUE: u8 = 5;
const _: u256 = n!(+5);
const _: u256 = n!(VALUE);
const _: u256 = n!(1 2);

fn main() {}
