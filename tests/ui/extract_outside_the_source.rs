use numo::{i7, u7};

// A bit field past the bits of the source, or a bit pattern outside `Bits`, fails in a constant.
const UNSIGNED_PAST_END: u7 = u7::extract_u8(0xff, 2);
const SIGNED_PAST_END: i7 = i7::extract_i8(-1, 2);
const FROM_BITS_OUT_OF_RANGE: i7 = i7::from_bits(0x80);

fn main() {
  let _ = (UNSIGNED_PAST_END, SIGNED_PAST_END, FROM_BITS_OUT_OF_RANGE);
}
