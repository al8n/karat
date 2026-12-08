use numo::{Int, NonZeroI256, NonZeroU7, i7, n, typenum::U8, u0, u7, u256};

// A literal that its type does not hold fails to compile with one of the four messages, here with
// `as Type` so that a check evaluates each constant; the first one compiles.
const _: u7 = n!(0x7f as u7);

// Not an integer: a float, a suffix, an uppercase radix prefix (a suffix on `0`), or a string.
const _: u7 = n!(1.5 as u7);
const _: i7 = n!(5u8 as i7);
const _: u256 = n!(0X1F as u256);
const _: u8 = n!("5" as u8);

// Negative on an unsigned integer, zero included.
const _: u7 = n!(-1 as u7);
const _: u256 = n!(-0 as u256);

// Outside the range of `Bits` bits (`0xff` is 255, out of range of `i7` and `Int<U8>`).
const _: u7 = n!(128 as u7);
const _: i7 = n!(0xff as i7);
const _: Int<U8> = n!(0xff as Int<U8>);
const _: u0 = n!(1 as u0);

// Zero on a non-zero integer, `-0` included.
const _: NonZeroU7 = n!(0 as NonZeroU7);
const _: NonZeroI256 = n!(-0 as NonZeroI256);

fn main() {}
