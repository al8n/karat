use numo::{
  BitWidth, Int, IntegerBits, Uint,
  typenum::{U9, U256},
};

fn missing_bound<B: BitWidth>(word: u32) -> Uint<B> {
  Uint::<B>::extract_u32(word, 0)
}

fn main() {
  // A bit field cannot be wider than its source.
  let _ = Uint::<U9>::extract_u8(0, 0);
  let _ = <Int<U256> as IntegerBits>::extract_i128(0, 0);
  let _ = missing_bound::<U9>(0);
}
