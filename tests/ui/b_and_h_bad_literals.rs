use numo::{
  B8, B32, FixedBytes, FixedHash, H1, H8, H20, H32, H160, b, h,
  typenum::{U0, U12},
};

// Valid baselines compile cleanly.
const _: B32 = b!("0xa905_9cbb");
const _: H160 = h!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");

// Invalid hex digits ('g'..='z', 'G'..='Z', non-ASCII, and underscore on 0-bit).
const _: B32 = b!("0xdeadbeeg");
const _: H32 = h!("0xdeadbeeZ");
const _: H32 = h!("0xdeadbee\u{00e9}");
const _: FixedBytes<U0> = b!("_");

// Empty and wrong-length literals.
const _: B32 = b!("");
const _: H32 = h!("0x");
const _: H160 = h!("0xdeadbeef");
const _: B8 = b!("0x0102");

// Partial-width high-bit overflow.
const _: FixedBytes<U12> = b!("0x1000");
const _: FixedHash<U12> = h!("0x1fff");
const _: H20 = h!("0x1abcde");
const _: H1 = h!(0x02);

// Non-hex literals (decimal integer, float, boolean).
const _: B8 = b!(12);
const _: H8 = h!(1.5);

fn main() {}
