use core::{
  any::TypeId,
  borrow::{Borrow, BorrowMut},
  fmt::Debug,
  hash::{Hash, Hasher},
  mem::{align_of, size_of},
  ops::{Deref, DerefMut},
};
use std::{
  collections::{BTreeMap, HashMap, hash_map::DefaultHasher},
  format,
  string::ToString,
  vec,
  vec::Vec,
};

use typenum::{
  Add1, U0, U1, U2, U3, U4, U5, U6, U7, U8, U9, U10, U11, U12, U13, U14, U15, U16, U17, U18, U19,
  U20, U24, U32, U33, U48, U64, U65, U96, U128, U129, U130, U160, U192, U224, U256, U264, U320,
  U384, U448, U512, U520, U768, U1024, U2048, U4096, U8191, U8192, U16384, U32768, U65535, U65536,
};

use super::*;
use crate::{
  B8, B16, B24, B32, B48, B64, B96, B128, B160, B192, B224, B256, B264, B512, B520, B2048,
  BitWidth, u0,
};

fn hash_of<T: Hash + ?Sized>(value: &T) -> u64 {
  let mut hasher = DefaultHasher::new();
  value.hash(&mut hasher);
  hasher.finish()
}

/// Slice-boundary-sensitive hasher that mixes each `write` call's slice length and contents
/// distinctly, detecting any deviation from a single contiguous `<[u8] as Hash>::hash` call.
struct BoundaryHasher(u64);

impl BoundaryHasher {
  fn new() -> Self {
    Self(0xcbf2_9ce4_8422_2325)
  }

  fn mix_byte(&mut self, b: u8) {
    self.0 ^= u64::from(b);
    self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
  }
}

impl Hasher for BoundaryHasher {
  fn finish(&self) -> u64 {
    self.0
  }

  fn write(&mut self, bytes: &[u8]) {
    self.mix_byte(0xff);
    for b in (bytes.len() as u64).to_le_bytes() {
      self.mix_byte(b);
    }
    for &b in bytes {
      self.mix_byte(b);
    }
  }
}

fn boundary_hash_of<T: Hash + ?Sized>(value: &T) -> u64 {
  let mut hasher = BoundaryHasher::new();
  value.hash(&mut hasher);
  hasher.finish()
}

/// Independent bit-vector reference model (index 0 = LSB, index `bits - 1` = MSB).
fn model_from_be_bytes(bytes: &[u8], bits: u32) -> Vec<bool> {
  let mut out = Vec::with_capacity(bits as usize);
  let len = bytes.len();
  for idx in 0..bits {
    let from_lsb_byte = (idx / 8) as usize;
    let bit_off = idx % 8;
    let b = bytes[len - 1 - from_lsb_byte];
    out.push(((b >> bit_off) & 1) != 0);
  }
  out
}

fn model_to_be_bytes(bits_vec: &[bool]) -> Vec<u8> {
  let bytes_len = bits_vec.len().div_ceil(8);
  let mut out = vec![0u8; bytes_len];
  for (idx, &bit) in bits_vec.iter().enumerate() {
    if bit {
      let from_lsb_byte = idx / 8;
      let bit_off = idx % 8;
      out[bytes_len - 1 - from_lsb_byte] |= 1u8 << bit_off;
    }
  }
  out
}

fn model_shl(bits_vec: &[bool], shift: u32) -> Vec<bool> {
  let w = bits_vec.len();
  if shift as usize >= w {
    return vec![false; w];
  }
  let s = shift as usize;
  (0..w).map(|i| i >= s && bits_vec[i - s]).collect()
}

fn model_shr(bits_vec: &[bool], shift: u32) -> Vec<bool> {
  let w = bits_vec.len();
  if shift as usize >= w {
    return vec![false; w];
  }
  let s = shift as usize;
  (0..w).map(|i| i + s < w && bits_vec[i + s]).collect()
}

fn model_rotate_left(bits_vec: &[bool], n: u32) -> Vec<bool> {
  let w = bits_vec.len();
  if w == 0 {
    return Vec::new();
  }
  let s = (n as usize) % w;
  (0..w).map(|i| bits_vec[(i + w - s) % w]).collect()
}

fn model_rotate_right(bits_vec: &[bool], n: u32) -> Vec<bool> {
  let w = bits_vec.len();
  if w == 0 {
    return Vec::new();
  }
  let s = (n as usize) % w;
  (0..w).map(|i| bits_vec[(i + s) % w]).collect()
}

fn model_leading_zeros(bits_vec: &[bool]) -> u32 {
  bits_vec.iter().rev().take_while(|&&b| !b).count() as u32
}

fn model_trailing_zeros(bits_vec: &[bool]) -> u32 {
  bits_vec.iter().take_while(|&&b| !b).count() as u32
}

fn model_leading_ones(bits_vec: &[bool]) -> u32 {
  bits_vec.iter().rev().take_while(|&&b| b).count() as u32
}

fn model_trailing_ones(bits_vec: &[bool]) -> u32 {
  bits_vec.iter().take_while(|&&b| b).count() as u32
}

fn model_hex(be_bytes: &[u8], upper: bool) -> std::string::String {
  let mut out = std::string::String::with_capacity(2 * be_bytes.len());
  for &b in be_bytes {
    if upper {
      out.push_str(&format!("{b:02X}"));
    } else {
      out.push_str(&format!("{b:02x}"));
    }
  }
  out
}

/// Checks every operation of `FixedBytes<B, R>` against the independent bit-vector oracle for the
/// given canonical big-endian byte patterns and shift counts.
#[inline(never)]
fn verify_storage_patterns<B, R>(patterns: &[Vec<u8>], shifts: &[u32])
where
  B: FitsBytes<R> + BitWidth,
  R: InlineBytesRepr + Debug,
{
  let bits = FixedBytes::<B, R>::BITS;
  let bytes = FixedBytes::<B, R>::BYTES;
  assert_eq!(bits, B::U32);
  assert_eq!(bytes, bits.div_ceil(8) as usize);
  assert_eq!(FixedBytes::<B, R>::ZERO, FixedBytes::<B, R>::default());
  assert!(FixedByteSeq::is_zero(&FixedBytes::<B, R>::ZERO));
  assert_eq!(
    <FixedBytes<B, R> as FixedByteSeq>::zero(),
    FixedBytes::<B, R>::ZERO,
    "FixedByteSeq::zero matches ZERO"
  );

  let parsed_vals: Vec<(FixedBytes<B, R>, Vec<bool>)> = patterns
    .iter()
    .map(|be| {
      let fb = FixedBytes::<B, R>::try_from_slice(be).expect("valid canonical pattern");
      let model = model_from_be_bytes(be, bits);
      assert_eq!(model_to_be_bytes(&model), *be);
      (fb, model)
    })
    .collect();

  for (fb, model) in &parsed_vals {
    let be = model_to_be_bytes(model);

    // Byte round-trips via `copy_be_bytes_to`, `try_copy_be_bytes_to`, `byte`, `TryFrom`, `to_vec`.
    let mut dst = vec![0xa5u8; bytes];
    fb.copy_be_bytes_to(&mut dst);
    assert_eq!(dst, be);

    let mut dst2 = vec![0x5au8; bytes];
    assert_eq!(fb.try_copy_be_bytes_to(&mut dst2), Ok(()));
    assert_eq!(dst2, be);

    for (i, &expected_byte) in be.iter().enumerate() {
      assert_eq!(fb.byte(i), expected_byte);
    }

    let mut slice_copy = be.clone();
    assert_eq!(FixedBytes::<B, R>::try_from(be.as_slice()), Ok(*fb));
    assert_eq!(
      FixedBytes::<B, R>::try_from(slice_copy.as_mut_slice()),
      Ok(*fb)
    );

    #[cfg(any(feature = "std", feature = "alloc"))]
    {
      assert_eq!(fb.to_vec(), be);
      assert_eq!(Vec::<u8>::from(*fb), be);
    }

    // `Hash` matches `[u8]` identically.
    assert_eq!(hash_of(fb), hash_of(be.as_slice()));

    // Hex formatting and strict `FromStr` round-trip.
    let lower = model_hex(&be, false);
    let upper = model_hex(&be, true);
    let prefixed = format!("0x{lower}");
    assert_eq!(fb.to_string(), prefixed);
    assert_eq!(format!("{fb:?}"), prefixed);
    assert_eq!(format!("{fb:x}"), lower);
    assert_eq!(format!("{fb:#x}"), prefixed);
    assert_eq!(format!("{fb:X}"), upper);
    assert_eq!(format!("{fb:#X}"), format!("0x{upper}"));
    assert_eq!(prefixed.parse::<FixedBytes<B, R>>(), Ok(*fb));
    assert_eq!(format!("0X{upper}").parse::<FixedBytes<B, R>>(), Ok(*fb));

    // Conversions with `Uint<B>` and `FixedBits<B>`.
    let u = fb.to_uint_be();
    let fbits = fb.to_fixed_bits_be();
    assert_eq!(FixedBytes::<B, R>::from_uint_be(u), *fb);
    assert_eq!(FixedBytes::<B, R>::from_fixed_bits_be(fbits), *fb);
    assert_eq!(fbits.to_string(), prefixed);

    // Bit queries.
    let ones = model.iter().filter(|&&b| b).count() as u32;
    assert_eq!(fb.count_ones(), ones);
    assert_eq!(fb.count_zeros(), bits - ones);
    assert_eq!(FixedByteSeq::is_zero(fb), ones == 0);
    let lz = model_leading_zeros(model);
    let tz = model_trailing_zeros(model);
    assert_eq!(fb.leading_zeros(), lz);
    assert_eq!(fb.trailing_zeros(), tz);
    assert_eq!(fb.leading_ones(), model_leading_ones(model));
    assert_eq!(fb.trailing_ones(), model_trailing_ones(model));
    assert_eq!(
      fb.highest_one(),
      if lz == bits {
        None
      } else {
        Some(bits - 1 - lz)
      }
    );
    assert_eq!(fb.lowest_one(), if tz == bits { None } else { Some(tz) });

    // Unary `!`.
    let not_model: Vec<bool> = model.iter().map(|&b| !b).collect();
    let want_not = FixedBytes::<B, R>::try_from_slice(&model_to_be_bytes(&not_model)).unwrap();
    assert_eq!(!*fb, want_not);
    assert_eq!(!fb, want_not);

    // `reverse_bits`.
    let rev_model: Vec<bool> = model.iter().rev().copied().collect();
    let want_rev = FixedBytes::<B, R>::try_from_slice(&model_to_be_bytes(&rev_model)).unwrap();
    assert_eq!(fb.reverse_bits(), want_rev);

    // Rotations.
    for &rot in &[
      0u32,
      1,
      2,
      7,
      8,
      bits / 2,
      bits.saturating_sub(1),
      bits,
      bits.saturating_add(5),
      u32::MAX,
    ] {
      let want_rl =
        FixedBytes::<B, R>::try_from_slice(&model_to_be_bytes(&model_rotate_left(model, rot)))
          .unwrap();
      let want_rr =
        FixedBytes::<B, R>::try_from_slice(&model_to_be_bytes(&model_rotate_right(model, rot)))
          .unwrap();
      assert_eq!(fb.rotate_left(rot), want_rl);
      assert_eq!(fb.rotate_right(rot), want_rr);
    }

    // Shifts in all six operator forms.
    for &shift in shifts {
      let want_shl =
        FixedBytes::<B, R>::try_from_slice(&model_to_be_bytes(&model_shl(model, shift))).unwrap();
      let want_shr =
        FixedBytes::<B, R>::try_from_slice(&model_to_be_bytes(&model_shr(model, shift))).unwrap();
      let sr = &shift;
      assert_eq!(*fb << shift, want_shl);
      assert_eq!(*fb << sr, want_shl);
      assert_eq!(fb << shift, want_shl);
      assert_eq!(fb << sr, want_shl);
      let mut m = *fb;
      m <<= shift;
      assert_eq!(m, want_shl);
      let mut m = *fb;
      m <<= sr;
      assert_eq!(m, want_shl);

      assert_eq!(*fb >> shift, want_shr);
      assert_eq!(*fb >> sr, want_shr);
      assert_eq!(fb >> shift, want_shr);
      assert_eq!(fb >> sr, want_shr);
      let mut m = *fb;
      m >>= shift;
      assert_eq!(m, want_shr);
      let mut m = *fb;
      m >>= sr;
      assert_eq!(m, want_shr);
    }

    // `bit` and `set_bit`.
    for &idx in &[
      0u32,
      1,
      bits / 2,
      bits.saturating_sub(1),
      bits,
      bits.saturating_add(1),
      u32::MAX,
    ] {
      let want_bit = model.get(idx as usize).copied().unwrap_or(false);
      assert_eq!(fb.bit(idx), want_bit);
      if idx < bits {
        for flag in [false, true] {
          let mut mutated = *fb;
          mutated.set_bit(idx, flag);
          let mut m_bits = model.clone();
          m_bits[idx as usize] = flag;
          let want = FixedBytes::<B, R>::try_from_slice(&model_to_be_bytes(&m_bits)).unwrap();
          assert_eq!(mutated, want);
        }
      }
    }
  }

  // Pairwise `&`, `|`, `^`, assignments, and `Ord`.
  for (i, (a, ma)) in parsed_vals.iter().enumerate() {
    let ba = model_to_be_bytes(ma);
    for (b, mb) in parsed_vals.iter().skip(i) {
      let bb = model_to_be_bytes(mb);
      assert_eq!(a.cmp(b), ba.cmp(&bb));
      assert_eq!(a.partial_cmp(b), Some(ba.cmp(&bb)));
      assert_eq!(b.cmp(a), bb.cmp(&ba));

      let and_m: Vec<bool> = ma.iter().zip(mb).map(|(&x, &y)| x && y).collect();
      let or_m: Vec<bool> = ma.iter().zip(mb).map(|(&x, &y)| x || y).collect();
      let xor_m: Vec<bool> = ma.iter().zip(mb).map(|(&x, &y)| x ^ y).collect();
      let want_and = FixedBytes::<B, R>::try_from_slice(&model_to_be_bytes(&and_m)).unwrap();
      let want_or = FixedBytes::<B, R>::try_from_slice(&model_to_be_bytes(&or_m)).unwrap();
      let want_xor = FixedBytes::<B, R>::try_from_slice(&model_to_be_bytes(&xor_m)).unwrap();

      assert_eq!(*a & *b, want_and);
      assert_eq!(*a & b, want_and);
      assert_eq!(a & *b, want_and);
      assert_eq!(a & b, want_and);
      let mut m = *a;
      m &= *b;
      assert_eq!(m, want_and);
      let mut m = *a;
      m &= b;
      assert_eq!(m, want_and);

      assert_eq!(*a | *b, want_or);
      assert_eq!(*a | b, want_or);
      assert_eq!(a | *b, want_or);
      assert_eq!(a | b, want_or);
      let mut m = *a;
      m |= *b;
      assert_eq!(m, want_or);
      let mut m = *a;
      m |= b;
      assert_eq!(m, want_or);

      assert_eq!(*a ^ *b, want_xor);
      assert_eq!(*a ^ b, want_xor);
      assert_eq!(a ^ *b, want_xor);
      assert_eq!(a ^ b, want_xor);
      let mut m = *a;
      m ^= *b;
      assert_eq!(m, want_xor);
      let mut m = *a;
      m ^= b;
      assert_eq!(m, want_xor);
    }
  }

  // Partial-width overflow rejection on `try_from_slice` and `FromStr`.
  let rem = bits % 8;
  if rem != 0 {
    let bad_bit = 1u8 << rem;
    let mut bad = vec![0u8; bytes];
    bad[0] = bad_bit;
    assert_eq!(
      FixedBytes::<B, R>::try_from_slice(&bad),
      Err(TryFromSliceError::Overflow)
    );
    let bad_hex = format!("0x{}", model_hex(&bad, false));
    assert_eq!(
      bad_hex.parse::<FixedBytes<B, R>>(),
      Err(ParseBytesError::Overflow)
    );

    bad[0] = 0xff;
    assert_eq!(
      FixedBytes::<B, R>::try_from_slice(&bad),
      Err(TryFromSliceError::Overflow)
    );
  }
}

fn narrow_patterns(bits: u32) -> Vec<Vec<u8>> {
  let bytes = bits.div_ceil(8) as usize;
  if bits == 0 {
    return vec![Vec::new()];
  }
  if bits <= 6 {
    let count = 1u32 << bits;
    return (0..count)
      .map(|v| {
        let raw = v.to_be_bytes();
        raw[4 - bytes..].to_vec()
      })
      .collect();
  }
  let max_val: u32 = (1u32 << bits) - 1;
  let mut vals: Vec<u32> = vec![
    0,
    1,
    2,
    3,
    max_val,
    max_val - 1,
    max_val ^ (1 << (bits - 1)),
    0x5555_5555 & max_val,
    0xaaaa_aaaa & max_val,
  ];
  for bit in 0..bits {
    vals.push(1u32 << bit);
    vals.push(max_val ^ (1u32 << bit));
  }
  vals.sort_unstable();
  vals.dedup();
  vals
    .into_iter()
    .map(|v| {
      let raw = v.to_be_bytes();
      raw[4 - bytes..].to_vec()
    })
    .collect()
}

fn wide_patterns(bits: u32) -> Vec<Vec<u8>> {
  let bytes = bits.div_ceil(8) as usize;
  let top_mask = {
    let rem = bits % 8;
    if rem == 0 { 0xff } else { (1u8 << rem) - 1 }
  };
  let mut out = Vec::new();

  // Zero and all-ones.
  out.push(vec![0u8; bytes]);
  let mut ones = vec![0xffu8; bytes];
  ones[0] = top_mask;
  out.push(ones);

  // Alternating patterns.
  let mut alt55 = vec![0x55u8; bytes];
  alt55[0] &= top_mask;
  out.push(alt55);
  let mut altaa = vec![0xaau8; bytes];
  altaa[0] &= top_mask;
  out.push(altaa);

  // Ramp pattern.
  let mut ramp: Vec<u8> = (0..bytes)
    .map(|i| (i.wrapping_mul(37).wrapping_add(13)) as u8)
    .collect();
  ramp[0] &= top_mask;
  out.push(ramp);

  // Single-bit patterns at LSB, byte/word boundaries, middle, and MSB.
  for &bit in &[
    0u32,
    1,
    7,
    8,
    15,
    16,
    31,
    32,
    63,
    64,
    bits / 2,
    bits - 2,
    bits - 1,
  ] {
    if bit < bits {
      let mut p = vec![0u8; bytes];
      let from_lsb_byte = (bit / 8) as usize;
      p[bytes - 1 - from_lsb_byte] = 1u8 << (bit % 8);
      out.push(p);
    }
  }
  out
}

fn sample_shifts(bits: u32) -> Vec<u32> {
  let mut shifts: Vec<u32> = if bits <= 20 {
    (0..=bits + 8).chain([63, 64, u32::MAX]).collect()
  } else {
    vec![
      0,
      1,
      2,
      7,
      8,
      15,
      16,
      31,
      32,
      33,
      63,
      64,
      65,
      127,
      128,
      129,
      bits / 2,
      bits.saturating_sub(65),
      bits.saturating_sub(64),
      bits.saturating_sub(1),
      bits,
      bits + 1,
      u32::MAX,
    ]
  };
  shifts.sort_unstable();
  shifts.dedup();
  shifts
}

/// Verifies `ByteWidth` optimal default `Repr` across `0..=65536` bits, including 64-bit multiples
/// and non-multiples above 128 bits, and `ByteCount` / `FixedBytesN` / `FixedBytesArray` type
/// identities.
#[test]
fn byte_width_defaults_and_type_identities() {
  macro_rules! assert_default_repr {
    ($($bits:ty => $repr:ty),+ $(,)?) => {$({
      assert_eq!(
        TypeId::of::<<$bits as ByteWidth>::Repr>(),
        TypeId::of::<$repr>(),
        "ByteWidth::Repr mismatch for {}",
        stringify!($bits)
      );
      assert_eq!(
        TypeId::of::<FixedBytes<$bits>>(),
        TypeId::of::<FixedBytes<$bits, $repr>>()
      );
    })+};
  }

  assert_default_repr!(
    U0 => [u8; 0],
    U1 => u8, U7 => u8, U8 => u8,
    U9 => u16, U12 => u16, U16 => u16,
    U17 => u32, U20 => u32, U24 => u32, U32 => u32,
    U33 => u64, U48 => u64, U64 => u64,
    U65 => u128, U96 => u128, U128 => u128,
    U129 => [u8; 17],
    U130 => [u8; 17],
    U160 => [u8; 20],
    U192 => [u64; 3],
    U224 => [u8; 28],
    U256 => [u64; 4],
    U264 => [u8; 33],
    U320 => [u64; 5],
    U384 => [u64; 6],
    U448 => [u64; 7],
    U512 => [u64; 8],
    U520 => [u8; 65],
    U768 => [u64; 12],
    U1024 => [u64; 16],
    U2048 => [u64; 32],
    U4096 => [u64; 64],
    U8191 => [u8; 1024],
    U8192 => [u64; 128],
    Add1<U8192> => [u64; 129],
    U16384 => [u64; 256],
    U32768 => [u64; 512],
    U65535 => [u64; 1024],
    U65536 => [u64; 1024],
  );

  // Zero-padding layout guarantees for non-64-bit-multiple network identifiers.
  assert_eq!(
    (size_of::<FixedBytes<U0>>(), align_of::<FixedBytes<U0>>()),
    (0, 1)
  );
  assert_eq!((size_of::<B160>(), align_of::<B160>()), (20, 1));
  assert_eq!((size_of::<B224>(), align_of::<B224>()), (28, 1));
  assert_eq!((size_of::<B264>(), align_of::<B264>()), (33, 1));
  assert_eq!((size_of::<B520>(), align_of::<B520>()), (65, 1));
  assert_eq!(
    (size_of::<B256>(), align_of::<B256>()),
    (32, align_of::<[u64; 4]>())
  );
  assert_eq!(
    (size_of::<B512>(), align_of::<B512>()),
    (64, align_of::<[u64; 8]>())
  );
  assert_eq!(
    (size_of::<B2048>(), align_of::<B2048>()),
    (256, align_of::<[u64; 32]>())
  );

  // Exact `TypeId` identities for `FixedBytesN<N>` and `FixedBytesArray<N>`.
  assert_eq!(
    TypeId::of::<FixedBytesN<0>>(),
    TypeId::of::<FixedBytes<U0>>()
  );
  assert_eq!(
    TypeId::of::<FixedBytesArray<0>>(),
    TypeId::of::<FixedBytes<U0>>()
  );
  assert_eq!(TypeId::of::<FixedBytesN<1>>(), TypeId::of::<B8>());
  assert_eq!(TypeId::of::<FixedBytesN<2>>(), TypeId::of::<B16>());
  assert_eq!(TypeId::of::<FixedBytesN<3>>(), TypeId::of::<B24>());
  assert_eq!(TypeId::of::<FixedBytesN<4>>(), TypeId::of::<B32>());
  assert_eq!(TypeId::of::<FixedBytesN<8>>(), TypeId::of::<B64>());
  assert_eq!(TypeId::of::<FixedBytesN<12>>(), TypeId::of::<B96>());
  assert_eq!(TypeId::of::<FixedBytesN<16>>(), TypeId::of::<B128>());
  assert_eq!(TypeId::of::<FixedBytesN<20>>(), TypeId::of::<B160>());
  assert_eq!(TypeId::of::<FixedBytesArray<20>>(), TypeId::of::<B160>());
  assert_eq!(TypeId::of::<FixedBytesN<24>>(), TypeId::of::<B192>());
  assert_eq!(TypeId::of::<FixedBytesN<28>>(), TypeId::of::<B224>());
  assert_eq!(TypeId::of::<FixedBytesN<32>>(), TypeId::of::<B256>());
  assert_eq!(
    TypeId::of::<FixedBytesArray<32>>(),
    TypeId::of::<FixedBytes<U256, [u8; 32]>>()
  );
  assert_eq!(TypeId::of::<FixedBytesN<33>>(), TypeId::of::<B264>());
  assert_eq!(TypeId::of::<FixedBytesN<64>>(), TypeId::of::<B512>());
  assert_eq!(TypeId::of::<FixedBytesN<65>>(), TypeId::of::<B520>());
  assert_eq!(TypeId::of::<FixedBytesN<256>>(), TypeId::of::<B2048>());
  assert_eq!(
    TypeId::of::<FixedBytesN<1024>>(),
    TypeId::of::<FixedBytes<U8192, [u64; 128]>>()
  );
  assert_eq!(
    TypeId::of::<FixedBytesN<8192>>(),
    TypeId::of::<FixedBytes<U65536, [u64; 1024]>>()
  );
}

/// Exhaustive and strided sweeps for every bit width `0..=20` across default and alternate
/// storages in per-width `#[inline(never)]` helpers.
#[test]
fn narrow_widths_0_to_20_match_oracle() {
  macro_rules! sweep_narrow {
    ($fn_name:ident, $width:ty, $bits:literal, $byte_arr:ty, $oversized:ty) => {
      #[inline(never)]
      fn $fn_name() {
        let patterns = narrow_patterns($bits);
        let shifts = sample_shifts($bits);
        verify_storage_patterns::<$width, <$width as ByteWidth>::Repr>(&patterns, &shifts);
        verify_storage_patterns::<$width, $byte_arr>(&patterns, &shifts);
        verify_storage_patterns::<$width, $oversized>(&patterns, &shifts);
      }
      $fn_name();
    };
  }

  sweep_narrow!(w0, U0, 0, [u8; 0], [u64; 1]);
  sweep_narrow!(w1, U1, 1, [u8; 1], [u64; 1]);
  sweep_narrow!(w2, U2, 2, [u8; 1], [u16; 1]);
  sweep_narrow!(w3, U3, 3, [u8; 1], [u32; 1]);
  sweep_narrow!(w4, U4, 4, [u8; 1], [u64; 1]);
  sweep_narrow!(w5, U5, 5, [u8; 1], [u128; 1]);
  sweep_narrow!(w6, U6, 6, [u8; 1], [u8; 3]);
  sweep_narrow!(w7, U7, 7, [u8; 1], [u64; 1]);
  sweep_narrow!(w8, U8, 8, [u8; 1], [u16; 2]);
  sweep_narrow!(w9, U9, 9, [u8; 2], [u64; 1]);
  sweep_narrow!(w10, U10, 10, [u8; 2], [u32; 1]);
  sweep_narrow!(w11, U11, 11, [u8; 2], [u16; 2]);
  sweep_narrow!(w12, U12, 12, [u8; 2], [u8; 4]);
  sweep_narrow!(w13, U13, 13, [u8; 2], [u64; 2]);
  sweep_narrow!(w14, U14, 14, [u8; 2], [u32; 2]);
  sweep_narrow!(w15, U15, 15, [u8; 2], [u128; 1]);
  sweep_narrow!(w16, U16, 16, [u8; 2], [u64; 1]);
  sweep_narrow!(w17, U17, 17, [u8; 3], [u32; 2]);
  sweep_narrow!(w18, U18, 18, [u8; 3], [u16; 2]);
  sweep_narrow!(w19, U19, 19, [u8; 3], [u64; 1]);
  sweep_narrow!(w20, U20, 20, [u8; 3], [u8; 4]);
}

/// Wide-width sweeps at 128, 130, 160, 192, 256, 264, 512, 520 and 2048 bits, each in its own
/// `#[inline(never)]` function so unoptimized and sanitizer stack frames remain bounded.
#[test]
fn wide_widths_match_oracle_with_bounded_frames() {
  #[inline(never)]
  fn w128() {
    let p = wide_patterns(128);
    let s = sample_shifts(128);
    verify_storage_patterns::<U128, u128>(&p, &s);
    verify_storage_patterns::<U128, [u8; 16]>(&p, &s);
    verify_storage_patterns::<U128, [u64; 2]>(&p, &s);
    verify_storage_patterns::<U128, [u128; 1]>(&p, &s);
  }

  #[inline(never)]
  fn w130() {
    let p = wide_patterns(130);
    let s = sample_shifts(130);
    verify_storage_patterns::<U130, [u8; 17]>(&p, &s);
    verify_storage_patterns::<U130, [u64; 3]>(&p, &s);
    verify_storage_patterns::<U130, [u128; 2]>(&p, &s);
  }

  #[inline(never)]
  fn w160() {
    let p = wide_patterns(160);
    let s = sample_shifts(160);
    verify_storage_patterns::<U160, [u8; 20]>(&p, &s);
    verify_storage_patterns::<U160, [u32; 5]>(&p, &s);
    verify_storage_patterns::<U160, [u64; 3]>(&p, &s);
  }

  #[inline(never)]
  fn w192() {
    let p = wide_patterns(192);
    let s = sample_shifts(192);
    verify_storage_patterns::<U192, [u64; 3]>(&p, &s);
    verify_storage_patterns::<U192, [u8; 24]>(&p, &s);
  }

  #[inline(never)]
  fn w256() {
    let p = wide_patterns(256);
    let s = sample_shifts(256);
    verify_storage_patterns::<U256, [u64; 4]>(&p, &s);
    verify_storage_patterns::<U256, [u8; 32]>(&p, &s);
    verify_storage_patterns::<U256, [u16; 16]>(&p, &s);
    verify_storage_patterns::<U256, [u32; 8]>(&p, &s);
    verify_storage_patterns::<U256, [u128; 2]>(&p, &s);
  }

  #[inline(never)]
  fn w264() {
    let p = wide_patterns(264);
    let s = sample_shifts(264);
    verify_storage_patterns::<U264, [u8; 33]>(&p, &s);
    verify_storage_patterns::<U264, [u64; 5]>(&p, &s);
  }

  #[inline(never)]
  fn w512() {
    let p = wide_patterns(512);
    let s = sample_shifts(512);
    verify_storage_patterns::<U512, [u64; 8]>(&p, &s);
    verify_storage_patterns::<U512, [u8; 64]>(&p, &s);
    verify_storage_patterns::<U512, [u128; 4]>(&p, &s);
  }

  #[inline(never)]
  fn w520() {
    let p = wide_patterns(520);
    let s = sample_shifts(520);
    verify_storage_patterns::<U520, [u8; 65]>(&p, &s);
    verify_storage_patterns::<U520, [u64; 9]>(&p, &s);
  }

  #[inline(never)]
  fn w2048() {
    let p = wide_patterns(2048);
    let s = sample_shifts(2048);
    verify_storage_patterns::<U2048, [u64; 32]>(&p, &s);
    verify_storage_patterns::<U2048, [u8; 256]>(&p, &s);
  }

  w128();
  w130();
  w160();
  w192();
  w256();
  w264();
  w512();
  w520();
  w2048();
}

/// Zero-bit (`U0`) and one-bit (`U1`) edge cases, plus partial-width overflow rejection.
#[test]
fn u0_u1_and_partial_width_edge_cases() {
  // U0 edge cases.
  type Z = FixedBytes<U0>;
  const Z0: Z = Z::zero();
  const Z0_FROM: Z = Z::from_be_bytes([]);
  const Z0_REP: Z = Z::repeat_byte(0xff);
  const Z0_BYTES: [u8; 0] = Z0.to_be_bytes();
  const Z0_CHECKED: Option<Z> = Z::checked_from_be_bytes([]);

  assert_eq!(Z::BITS, 0);
  assert_eq!(Z::BYTES, 0);
  assert_eq!(Z0, Z::ZERO);
  assert_eq!(Z0_FROM, Z::ZERO);
  assert_eq!(Z0_REP, Z::ZERO);
  assert_eq!(Z0_BYTES, [0u8; 0]);
  assert_eq!(Z0_CHECKED, Some(Z::ZERO));
  assert!(Z0.is_zero());
  assert_eq!(!Z0, Z::ZERO);
  assert_eq!(Z0 << 0u32, Z::ZERO);
  assert_eq!(Z0 >> 0u32, Z::ZERO);
  assert_eq!(Z0.try_copy_be_bytes_to(&mut []), Ok(()));
  assert_eq!(
    Z0.try_copy_be_bytes_to(&mut [0u8; 1]),
    Err(TryFromSliceError::Length)
  );
  assert_eq!(Z::try_from_slice(&[]), Ok(Z::ZERO));
  assert_eq!(Z::try_from_slice(&[0]), Err(TryFromSliceError::Length));
  assert_eq!(Z::left_padding_from(&[]), Some(Z::ZERO));
  assert_eq!(Z::left_padding_from(&[0]), None);
  assert_eq!(Z::right_padding_from(&[]), Some(Z::ZERO));
  assert_eq!(Z::right_padding_from(&[0]), None);
  assert_eq!(Z0.to_string(), "0x");
  assert_eq!("0x".parse::<Z>(), Ok(Z::ZERO));
  assert_eq!("0X".parse::<Z>(), Ok(Z::ZERO));
  assert_eq!("".parse::<Z>(), Err(ParseBytesError::Prefix));
  assert_eq!("0x00".parse::<Z>(), Err(ParseBytesError::Length));
  assert_eq!(Z0.to_uint_be(), u0::ZERO);
  assert_eq!(Z::from_uint_be(u0::ZERO), Z::ZERO);
  assert_eq!(Z0.swap_bytes(), Z::ZERO);
  assert_eq!(&*Z0, &[0u8; 0]);
  assert!(!Z0.bit(0));
  assert_eq!(Z0.highest_one(), None);
  assert_eq!(Z0.lowest_one(), None);
  assert_eq!(Z0.leading_zeros(), 0);
  assert_eq!(Z0.trailing_zeros(), 0);
  assert_eq!(Z0.leading_ones(), 0);
  assert_eq!(Z0.trailing_ones(), 0);

  // U1 edge cases.
  type OneBit = FixedBytes<U1>;
  const B1_ZERO: OneBit = OneBit::zero();
  const B1_ONE: Option<OneBit> = OneBit::checked_from_be_bytes([0x01]);
  const B1_BAD: Option<OneBit> = OneBit::checked_from_be_bytes([0x02]);
  assert_eq!(OneBit::BITS, 1);
  assert_eq!(OneBit::BYTES, 1);
  assert_eq!(B1_ONE.unwrap().to_be_bytes(), [0x01]);
  assert_eq!(B1_BAD, None);
  assert_eq!(!B1_ZERO, B1_ONE.unwrap());
  assert_eq!(!B1_ONE.unwrap(), B1_ZERO);
  assert_eq!(B1_ONE.unwrap() << 1u32, B1_ZERO);
  assert_eq!(B1_ONE.unwrap() >> 1u32, B1_ZERO);
  assert_eq!(
    OneBit::try_from_slice(&[0x02]),
    Err(TryFromSliceError::Overflow)
  );
  assert_eq!(
    OneBit::try_from_slice(&[0xfe]),
    Err(TryFromSliceError::Overflow)
  );
  assert_eq!("0x01".parse::<OneBit>(), Ok(B1_ONE.unwrap()));
  assert_eq!("0x02".parse::<OneBit>(), Err(ParseBytesError::Overflow));
  assert_eq!("0xff".parse::<OneBit>(), Err(ParseBytesError::Overflow));

  // Partial-width `U130` (`[u8; 17]`) overflow rejection and `as_bytes`/`as_slice`.
  let mut bytes17 = [0u8; 17];
  bytes17[0] = 0x03;
  bytes17[16] = 0xab;
  let v130 = FixedBytes::<U130>::checked_from_be_bytes(bytes17).unwrap();
  assert_eq!(v130.as_bytes(), &bytes17);
  assert_eq!(v130.as_slice(), &bytes17[..]);
  bytes17[0] = 0x04;
  assert_eq!(FixedBytes::<U130>::checked_from_be_bytes(bytes17), None);
  assert_eq!(
    FixedBytes::<U130>::try_from_slice(&bytes17),
    Err(TryFromSliceError::Overflow)
  );
}

/// Concatenation, splitting, left/right padding, `repeat_byte`, and `swap_bytes`.
#[test]
fn concat_split_padding_and_repeat_byte() {
  let a = B32::from_be_bytes([0xde, 0xad, 0xbe, 0xef]);
  let b = B16::from_be_bytes([0xca, 0xfe]);
  let ab: B48 = a.concat(&b);
  assert_eq!(ab.to_be_bytes(), [0xde, 0xad, 0xbe, 0xef, 0xca, 0xfe]);

  let (h, t): (B32, B16) = ab.split();
  assert_eq!((h, t), (a, b));
  let (h2, t2) = ab.split_at::<U32>();
  assert_eq!((h2, t2), (a, b));

  // Split across storage kinds: `B520` (`[u8; 65]`) -> `(B512 [u64; 8], B8 u8)` -> `(B256, B256)`.
  let mut raw65 = [0u8; 65];
  for (i, slot) in raw65.iter_mut().enumerate() {
    *slot = (i as u8).wrapping_add(1);
  }
  let sig = B520::from_be_bytes(raw65);
  let (rs, v): (B512, B8) = sig.split();
  let (r, s): (B256, B256) = rs.split();
  assert_eq!(r.to_be_bytes(), raw65[0..32]);
  assert_eq!(s.to_be_bytes(), raw65[32..64]);
  assert_eq!(v.to_be_bytes(), [65]);
  assert_eq!(r.concat(&s).concat(&v), sig);

  // Zero-width concat and split identity.
  let z = FixedBytes::<U0>::ZERO;
  assert_eq!(z.concat(&a), a);
  assert_eq!(a.concat(&z), a);
  let (zh, zt): (FixedBytes<U0>, B32) = a.split();
  assert_eq!((zh, zt), (z, a));
  let (zh2, zt2): (B32, FixedBytes<U0>) = a.split();
  assert_eq!((zh2, zt2), (a, z));

  // Left and right padding (EVM ABI word style).
  let addr = B160::from_be_bytes([0x42; 20]);
  let left = B256::left_padding_from(&addr[..]).unwrap();
  let mut expected_left = [0u8; 32];
  expected_left[12..32].fill(0x42);
  assert_eq!(left.to_be_bytes(), expected_left);

  let right = B256::right_padding_from(&a.to_be_bytes()).unwrap();
  let mut expected_right = [0u8; 32];
  expected_right[0..4].copy_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
  assert_eq!(right.to_be_bytes(), expected_right);

  assert_eq!(B32::left_padding_from(&[]), Some(B32::ZERO));
  assert_eq!(B32::right_padding_from(&[]), Some(B32::ZERO));
  assert_eq!(B32::left_padding_from(&[1, 2, 3, 4, 5]), None);
  assert_eq!(B32::right_padding_from(&[1, 2, 3, 4, 5]), None);

  // `repeat_byte` preserves zero high padding bits on non-power-of-two native & word storages.
  const R24: B24 = B24::repeat_byte(0xab);
  assert_eq!(R24.to_be_bytes(), [0xab, 0xab, 0xab]);
  assert_eq!(R24.to_uint_be().value(), 0x00ab_abab);

  const R24_WORD: FixedBytes<U24, [u64; 1]> = FixedBytes::<U24, [u64; 1]>::repeat_byte(0xab);
  assert_eq!(R24_WORD.as_words(), &[0x0000_0000_00ab_abab]);
  assert_eq!(R24_WORD.to_be_bytes(), [0xab, 0xab, 0xab]);

  assert_eq!(
    B32::from_be_bytes([1, 2, 3, 4]).swap_bytes().to_be_bytes(),
    [4, 3, 2, 1]
  );
  assert_eq!(
    B24::from_be_bytes([1, 2, 3]).swap_bytes().to_be_bytes(),
    [3, 2, 1]
  );
  let mut r20 = [0u8; 20];
  for (i, slot) in r20.iter_mut().enumerate() {
    *slot = i as u8;
  }
  let mut rev20 = r20;
  rev20.reverse();
  assert_eq!(B160::from_be_bytes(r20).swap_bytes().to_be_bytes(), rev20);
}

/// `Deref`, `DerefMut`, `Borrow`, `BorrowMut`, `AsRef`, `AsMut`, `From<[u8; N]>`, and `HashMap` /
/// `BTreeMap` lookups on filled `[u8; N]` storages, plus cross-storage `Hash` equivalence beyond
/// 256 bytes (`U4096`).
#[test]
fn deref_borrow_maps_and_cross_storage_hashing() {
  let raw = [0x12u8; 20];
  let mut addr = B160::from(raw);
  assert_eq!(*addr, raw);
  assert_eq!(addr.as_bytes(), &raw);
  assert_eq!(addr.as_slice(), &raw[..]);
  assert_eq!(<B160 as Deref>::deref(&addr), &raw);
  assert_eq!(<B160 as AsRef<[u8; 20]>>::as_ref(&addr), &raw);
  assert_eq!(<B160 as AsRef<[u8]>>::as_ref(&addr), &raw[..]);
  assert_eq!(<B160 as Borrow<[u8; 20]>>::borrow(&addr), &raw);
  assert_eq!(<B160 as Borrow<[u8]>>::borrow(&addr), &raw[..]);

  // Mutate through `DerefMut`, `as_bytes_mut`, `as_mut_slice`, `BorrowMut`, `AsMut`.
  addr[0] = 0xaa;
  addr.as_bytes_mut()[19] = 0xbb;
  addr.as_mut_slice()[1] = 0xcc;
  <B160 as DerefMut>::deref_mut(&mut addr)[2] = 0xdd;
  <B160 as BorrowMut<[u8; 20]>>::borrow_mut(&mut addr)[3] = 0xee;
  <B160 as BorrowMut<[u8]>>::borrow_mut(&mut addr)[4] = 0xff;
  <B160 as AsMut<[u8; 20]>>::as_mut(&mut addr)[5] = 0x01;
  <B160 as AsMut<[u8]>>::as_mut(&mut addr)[6] = 0x02;
  let extracted: [u8; 20] = addr.into();
  assert_eq!(extracted[0..7], [0xaa, 0xcc, 0xdd, 0xee, 0xff, 0x01, 0x02]);
  assert_eq!(extracted[19], 0xbb);

  // `HashMap` and `BTreeMap` lookups by both `&[u8]` and `&[u8; 20]`.
  let mut hmap = HashMap::new();
  hmap.insert(addr, "hit");
  assert_eq!(hmap.get(&extracted[..]), Some(&"hit"));
  assert_eq!(hmap.get(&extracted), Some(&"hit"));
  assert_eq!(hmap.get(&[0u8; 20][..]), None);

  let mut bmap = BTreeMap::new();
  bmap.insert(addr, "hit");
  assert_eq!(bmap.get(&extracted[..]), Some(&"hit"));
  assert_eq!(bmap.get(&extracted), Some(&"hit"));

  // `FixedBytesArray<32>` (`[u8; 32]`) hashes identically to `B256` (`[u64; 4]`) and `[u8; 32]`
  // under both `DefaultHasher` and slice-boundary-sensitive `BoundaryHasher`.
  let raw32: [u8; 32] = core::array::from_fn(|i| (i * 7 + 3) as u8);
  let arr32 = FixedBytesArray::<32>::from(raw32);
  let words32 = B256::from_be_bytes(raw32);
  assert_eq!(hash_of(&arr32), hash_of(&raw32));
  assert_eq!(hash_of(&arr32), hash_of(&raw32[..]));
  assert_eq!(hash_of(&words32), hash_of(&raw32));
  assert_eq!(boundary_hash_of(&arr32), boundary_hash_of(&raw32));
  assert_eq!(boundary_hash_of(&arr32), boundary_hash_of(&raw32[..]));
  assert_eq!(boundary_hash_of(&words32), boundary_hash_of(&raw32[..]));
  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    let box32 = FixedBytes::<U256, std::boxed::Box<[u64; 4]>>::from_be_bytes(raw32);
    assert_eq!(boundary_hash_of(&box32), boundary_hash_of(&raw32[..]));
  }
  assert_eq!(
    words32.as_words()[0],
    u64::from_be_bytes(raw32[0..8].try_into().unwrap())
  );
  assert_eq!(
    words32.as_words()[3],
    u64::from_be_bytes(raw32[24..32].try_into().unwrap())
  );

  // `257..=1024`-byte tier (`U4096`) matches `[u8; 512]` and `[u8]` identically even on
  // slice-boundary-sensitive hashers.
  let raw512: [u8; 512] = core::array::from_fn(|i| (i.wrapping_mul(29).wrapping_add(11)) as u8);
  let mut chunked_hasher = BoundaryHasher::new();
  chunked_hasher.write_usize(raw512.len());
  for chunk in raw512.chunks(64) {
    chunked_hasher.write(chunk);
  }
  assert_ne!(
    chunked_hasher.finish(),
    boundary_hash_of(&raw512[..]),
    "BoundaryHasher must distinguish chunked writes from contiguous <[u8] as Hash>"
  );

  let bytes512 = FixedBytes::<U4096, [u8; 512]>::from_be_bytes(raw512);
  let words512 = FixedBytes::<U4096, [u64; 64]>::from_be_bytes(raw512);
  assert_eq!(hash_of(&bytes512), hash_of(&raw512[..]));
  assert_eq!(hash_of(&words512), hash_of(&raw512[..]));
  assert_eq!(boundary_hash_of(&bytes512), boundary_hash_of(&raw512[..]));
  assert_eq!(boundary_hash_of(&words512), boundary_hash_of(&raw512[..]));
  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    let box512 = FixedBytes::<U4096, std::boxed::Box<[u64; 64]>>::from_be_bytes(raw512);
    assert_eq!(boundary_hash_of(&box512), boundary_hash_of(&raw512[..]));
  }
  assert_eq!(bytes512.to_string(), words512.to_string());
}

/// Operational coverage for non-64-bit-multiple widths above 8192 bits (`Add1<U8192>` -> `[u64;
/// 129]`, `BYTES = 1025`) and slice-boundary-sensitive `Hash` equivalence across the `1025..=8192`
/// and `> 8192` byte tiers.
#[test]
fn wide_non_mult64_and_large_boundary_hashing() {
  #[inline(never)]
  fn check_8193_bits() {
    type W = Add1<U8192>;
    type Fb = FixedBytes<W>;
    assert_eq!(
      TypeId::of::<Fb>(),
      TypeId::of::<FixedBytes<W, [u64; 129]>>()
    );
    assert_eq!(Fb::BITS, 8193);
    assert_eq!(Fb::BYTES, 1025);

    let mut raw_a: Vec<u8> = (0usize..1025)
      .map(|i| (i.wrapping_mul(31).wrapping_add(7)) as u8)
      .collect();
    raw_a[0] = 0x01;
    let mut raw_b = raw_a.clone();
    raw_b[0] = 0x00;

    // Length and partial-width overflow rejection on `try_from_slice` and `FromStr`.
    assert_eq!(
      Fb::try_from_slice(&raw_a[..1024]),
      Err(TryFromSliceError::Length)
    );
    let mut too_long = raw_a.clone();
    too_long.push(0);
    assert_eq!(
      Fb::try_from_slice(&too_long),
      Err(TryFromSliceError::Length)
    );

    let mut bad = raw_a.clone();
    bad[0] = 0x02;
    assert_eq!(Fb::try_from_slice(&bad), Err(TryFromSliceError::Overflow));
    assert_eq!(
      format!("0x{}", model_hex(&bad, false)).parse::<Fb>(),
      Err(ParseBytesError::Overflow)
    );
    bad[0] = 0xff;
    assert_eq!(Fb::try_from_slice(&bad), Err(TryFromSliceError::Overflow));

    let a = Fb::try_from_slice(&raw_a).expect("canonical 8193-bit input");
    let b = Fb::try_from_slice(&raw_b).expect("canonical 8193-bit input");
    assert_eq!(a.byte(0), 0x01);
    assert_eq!(a.byte(1024), raw_a[1024]);
    assert!(a.bit(8192));
    assert!(!a.bit(8193));
    assert_eq!(b.cmp(&a), raw_b.cmp(&raw_a));

    let mut copied = vec![0u8; 1025];
    a.copy_be_bytes_to(&mut copied);
    assert_eq!(copied, raw_a);
    assert_eq!(a.to_string().parse::<Fb>(), Ok(a));

    // Bitwise `!`, shifts, and `reverse_bits` preserve zero top padding bits.
    let not_a = !a;
    assert_eq!(not_a.byte(0), 0x00);
    assert_eq!(!not_a, a);
    assert_eq!(not_a.count_ones(), 8193 - a.count_ones());

    let shl1 = a << 1u32;
    assert_eq!(shl1.byte(0) >> 1, 0);
    assert_eq!(shl1.byte(0), (raw_a[1] >> 7) & 1);
    assert_eq!(a << 8193u32, Fb::ZERO);
    assert_eq!(a >> 8193u32, Fb::ZERO);
    let shr_top = a >> 8192u32;
    assert_eq!(shr_top.byte(1024), 1);
    assert_eq!(shr_top.count_ones(), 1);

    let rev = a.reverse_bits();
    assert_eq!(rev.byte(0) >> 1, 0);
    assert_eq!(rev.bit(0), a.bit(8192));
    assert_eq!(rev.bit(8192), a.bit(0));
    assert_eq!(rev.reverse_bits(), a);

    // Big-endian `Uint` conversion round-trip.
    let u = a.to_uint_be();
    assert_eq!(Fb::from_uint_be(u), a);

    // Cross-storage and `&[u8]` hash equality on the `1025..=8192` byte tier.
    let a_bytes = FixedBytes::<W, [u8; 2048]>::try_from_slice(&raw_a).unwrap();
    assert_eq!(hash_of(&a), hash_of(raw_a.as_slice()));
    assert_eq!(boundary_hash_of(&a), boundary_hash_of(raw_a.as_slice()));
    assert_eq!(
      boundary_hash_of(&a_bytes),
      boundary_hash_of(raw_a.as_slice())
    );
    #[cfg(any(feature = "std", feature = "alloc"))]
    {
      let a_box_words =
        FixedBytes::<W, std::boxed::Box<[u64; 129]>>::try_from_slice(&raw_a).unwrap();
      let a_box_bytes =
        FixedBytes::<W, std::boxed::Box<[u8; 2048]>>::try_from_slice(&raw_a).unwrap();
      assert_eq!(
        boundary_hash_of(&a_box_words),
        boundary_hash_of(raw_a.as_slice())
      );
      assert_eq!(
        boundary_hash_of(&a_box_bytes),
        boundary_hash_of(raw_a.as_slice())
      );
    }
  }

  #[inline(never)]
  fn check_65537_bits_wide_hash() {
    type W = Add1<U65536>;
    type Wide = FixedBytes<W, [u64; 2048]>;
    assert_eq!(Wide::BITS, 65537);
    assert_eq!(Wide::BYTES, 8193);

    let mut raw: Vec<u8> = (0usize..8193)
      .map(|i| (i.wrapping_mul(17).wrapping_add(5)) as u8)
      .collect();
    raw[0] = 0x01;
    let wide = Wide::try_from_slice(&raw).expect("canonical 65537-bit input");
    assert_eq!(hash_of(&wide), hash_of(raw.as_slice()));
    assert_eq!(boundary_hash_of(&wide), boundary_hash_of(raw.as_slice()));
    #[cfg(any(feature = "std", feature = "alloc"))]
    {
      let boxed = FixedBytes::<W, std::boxed::Box<[u64; 2048]>>::try_from_slice(&raw).unwrap();
      assert_eq!(boundary_hash_of(&boxed), boundary_hash_of(raw.as_slice()));
    }
  }

  check_8193_bits();
  check_65537_bits_wide_hash();
}

/// Formatting padding/alignment, `ParseBytesError` precedence and redaction, `TryFromSliceError`,
/// and panic behavior.
#[test]
fn formatting_errors_and_panics() {
  let word = B32::from_be_bytes([0xde, 0xad, 0xbe, 0xef]);
  assert_eq!(format!("{word:_>12}"), "__0xdeadbeef");
  assert_eq!(format!("{word:_<12}"), "0xdeadbeef__");
  assert_eq!(format!("{word:_^12}"), "_0xdeadbeef_");
  assert_eq!(format!("{word:x}"), "deadbeef");
  assert_eq!(format!("{word:#x}"), "0xdeadbeef");
  assert_eq!(format!("{word:X}"), "DEADBEEF");
  assert_eq!(format!("{word:#X}"), "0xDEADBEEF");

  // Error precedence: `Prefix` -> `Length` -> `InvalidDigit` -> `Overflow`.
  assert_eq!("deadbeef".parse::<B32>(), Err(ParseBytesError::Prefix));
  assert_eq!("bad".parse::<B32>(), Err(ParseBytesError::Prefix));
  assert_eq!("0xdead".parse::<B32>(), Err(ParseBytesError::Length));
  assert_eq!("0xdeadbee".parse::<B32>(), Err(ParseBytesError::Length));
  assert_eq!("0xdeadbeeff".parse::<B32>(), Err(ParseBytesError::Length));
  assert_eq!(
    "0xdeadbeeg".parse::<B32>(),
    Err(ParseBytesError::InvalidDigit)
  );
  assert_eq!(
    "0xdeadbeeZ".parse::<B32>(),
    Err(ParseBytesError::InvalidDigit)
  );
  assert_eq!(
    "0xdeadbee:".parse::<B32>(),
    Err(ParseBytesError::InvalidDigit)
  );
  assert_eq!(
    "0xdeadbee@".parse::<B32>(),
    Err(ParseBytesError::InvalidDigit)
  );
  assert_eq!(
    "0xdeadbe_f".parse::<B32>(),
    Err(ParseBytesError::InvalidDigit)
  );
  assert_eq!("0x00éa".parse::<B16>(), Err(ParseBytesError::Length));
  assert_eq!("0x0éa".parse::<B16>(), Err(ParseBytesError::InvalidDigit));
  assert_eq!(
    "0x1fff".parse::<FixedBytes<U12>>(),
    Err(ParseBytesError::Overflow)
  );
  // Invalid digit takes precedence over overflow.
  assert_eq!(
    "0x1ffg".parse::<FixedBytes<U12>>(),
    Err(ParseBytesError::InvalidDigit)
  );

  // `IsVariant`, `Display` (redacted), and `core::error::Error`.
  assert!(ParseBytesError::Prefix.is_prefix());
  assert!(ParseBytesError::Length.is_length());
  assert!(ParseBytesError::InvalidDigit.is_invalid_digit());
  assert!(ParseBytesError::Overflow.is_overflow());
  for err in [
    ParseBytesError::Prefix,
    ParseBytesError::Length,
    ParseBytesError::InvalidDigit,
    ParseBytesError::Overflow,
  ] {
    let text = err.to_string();
    assert!(!text.is_empty());
    let _: &dyn core::error::Error = &err;
  }

  assert!(TryFromSliceError::Length.is_length());
  assert!(TryFromSliceError::Overflow.is_overflow());
  for err in [TryFromSliceError::Length, TryFromSliceError::Overflow] {
    let text = err.to_string();
    assert!(!text.is_empty());
    let _: &dyn core::error::Error = &err;
  }

  // `try_copy_be_bytes_to` leaves destination untouched on length mismatch.
  let mut short = [0xeeu8; 3];
  assert_eq!(
    word.try_copy_be_bytes_to(&mut short),
    Err(TryFromSliceError::Length)
  );
  assert_eq!(short, [0xee; 3]);
  let mut long = [0xeeu8; 5];
  assert_eq!(
    word.try_copy_be_bytes_to(&mut long),
    Err(TryFromSliceError::Length)
  );
  assert_eq!(long, [0xee; 5]);

  // Panic checks.
  assert!(
    std::panic::catch_unwind(|| {
      let mut dst = [0xeeu8; 3];
      word.copy_be_bytes_to(&mut dst);
    })
    .is_err()
  );
  assert!(std::panic::catch_unwind(|| word.byte(4)).is_err());
  assert!(
    std::panic::catch_unwind(|| {
      let mut w = word;
      w.set_bit(32, true);
    })
    .is_err()
  );
  assert!(
    std::panic::catch_unwind(|| {
      let mut z = FixedBytes::<U0>::ZERO;
      z.set_bit(0, true);
    })
    .is_err()
  );
}

/// Generic `FixedByteSeq` / `ConstFixedByteSeq` and `B: ByteWidth` usage plus `const fn` checks.
#[test]
fn generic_traits_and_const_evaluation() {
  const fn build_const() -> (B32, B160, B256, [u8; 4], bool) {
    let a = B32::from_be_bytes([1, 2, 3, 4]);
    let b = B160::repeat_byte(0xaa);
    let c = B256::zero();
    (a, b, c, a.to_be_bytes(), c.is_zero())
  }
  const BUILT: (B32, B160, B256, [u8; 4], bool) = build_const();
  assert_eq!(BUILT.3, [1, 2, 3, 4]);
  assert!(BUILT.4);
  assert_eq!(BUILT.1.as_bytes(), &[0xaa; 20]);

  fn generic_xor_not<T: ConstFixedByteSeq>(a: T, b: &T) -> T {
    let mut x = a;
    x ^= b;
    !x & !T::ZERO
  }

  fn generic_by_width<B: ByteWidth + WholeBytes>(byte: u8) -> FixedBytes<B> {
    let v = <FixedBytes<B> as FixedByteSeq>::repeat_byte(byte);
    assert_eq!(v.count_ones() + v.count_zeros(), FixedBytes::<B>::BITS);
    v
  }

  let x = B32::from_be_bytes([0xf0, 0x0f, 0xaa, 0x55]);
  let y = B32::from_be_bytes([0x0f, 0xf0, 0x55, 0xaa]);
  assert_eq!(generic_xor_not(x, &y), B32::ZERO);
  assert_eq!(generic_by_width::<U160>(0x33), B160::repeat_byte(0x33));
  assert_eq!(generic_by_width::<U256>(0x77), B256::repeat_byte(0x77));
}

/// Heap storages (`Box`, `Rc`, `Arc`, `triomphe::Arc`): bitwise operators, shifts, `set_bit`,
/// `clone_from`, formatting, `FromStr`, `Ord`, `Hash`, `as_bytes`/`as_words`, and `From` pointer
/// conversions.
#[cfg(any(
  feature = "std",
  feature = "alloc",
  all(feature = "triomphe", target_has_atomic = "ptr")
))]
#[test]
fn heap_storages_semantics() {
  let raw32: [u8; 32] = core::array::from_fn(|i| (i * 5 + 1) as u8);
  let raw32_b: [u8; 32] = core::array::from_fn(|i| (i * 3 + 7) as u8);
  let inline_a = B256::from_be_bytes(raw32);
  let inline_b = B256::from_be_bytes(raw32_b);

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    use std::{boxed::Box, rc::Rc};

    type Box256 = FixedBytes<U256, Box<[u64; 4]>>;
    type Box160 = FixedBytes<U160, Box<[u8; 20]>>;
    type Box130 = FixedBytes<U130, Box<[u8; 17]>>;
    type Rc256 = FixedBytes<U256, Rc<[u64; 4]>>;

    let mut ba = Box256::from_be_bytes(raw32);
    let bb = Box256::from_be_bytes(raw32_b);
    assert_eq!(ba.to_be_bytes(), raw32);
    assert_eq!(ba.to_string(), inline_a.to_string());
    assert_eq!(hash_of(&ba), hash_of(&inline_a));
    assert_eq!(
      (&ba & &bb).to_be_bytes(),
      (inline_a & inline_b).to_be_bytes()
    );
    assert_eq!(
      (&ba | &bb).to_be_bytes(),
      (inline_a | inline_b).to_be_bytes()
    );
    assert_eq!(
      (&ba ^ &bb).to_be_bytes(),
      (inline_a ^ inline_b).to_be_bytes()
    );
    assert_eq!((!&ba).to_be_bytes(), (!inline_a).to_be_bytes());
    assert_eq!(
      (&ba << 19u32).to_be_bytes(),
      (inline_a << 19u32).to_be_bytes()
    );
    assert_eq!(
      (&ba >> 73u32).to_be_bytes(),
      (inline_a >> 73u32).to_be_bytes()
    );
    assert_eq!((&ba << 256u32), Box256::zero());
    assert_eq!(ba.to_string().parse::<Box256>(), Ok(ba.clone()));
    assert_eq!(ba.to_uint_be(), inline_a.to_uint_be());
    assert_eq!(Box256::from_uint_be(inline_a.to_uint_be()), ba);

    ba.set_bit(0, !ba.bit(0));
    ba.set_bit(0, !ba.bit(0));
    assert_eq!(ba.to_be_bytes(), raw32);

    let mut target = Box256::zero();
    target.clone_from(&ba);
    assert_eq!(target, ba);

    let mut b160 = Box160::repeat_byte(0x11);
    assert_eq!(b160.as_bytes(), &[0x11; 20]);
    b160.as_bytes_mut()[0] = 0x22;
    assert_eq!(b160.as_slice()[0], 0x22);
    let ptr: Box<[u8; 20]> = b160.into();
    let round = Box160::from(ptr);
    assert_eq!(round.byte(0), 0x22);

    let p130 = !Box130::zero();
    assert_eq!(p130.count_ones(), 130);
    assert_eq!(p130.as_bytes()[0], 0x03);
    assert_eq!(p130.to_string().parse::<Box130>(), Ok(p130));

    let ra = Rc256::from_be_bytes(raw32);
    let rb = Rc256::from_be_bytes(raw32_b);
    assert_eq!(hash_of(&ra), hash_of(&inline_a));
    assert_eq!(
      (&ra ^ &rb).to_be_bytes(),
      (inline_a ^ inline_b).to_be_bytes()
    );
    assert_eq!((ra.clone() >> 256u32), Rc256::zero());
    assert_eq!(ra.to_string().parse::<Rc256>(), Ok(ra));

    #[cfg(target_has_atomic = "ptr")]
    {
      use std::sync::Arc;
      type Arc256 = FixedBytes<U256, Arc<[u64; 4]>>;
      let aa = Arc256::from_be_bytes(raw32);
      assert_eq!(hash_of(&aa), hash_of(&inline_a));
      assert_eq!((!&aa).to_be_bytes(), (!inline_a).to_be_bytes());
      assert_eq!(aa.to_string().parse::<Arc256>(), Ok(aa));
    }
  }

  #[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
  {
    type Tri256 = FixedBytes<U256, triomphe::Arc<[u64; 4]>>;
    let ta = Tri256::from_be_bytes(raw32);
    let tb = Tri256::from_be_bytes(raw32_b);
    assert_eq!(hash_of(&ta), hash_of(&inline_a));
    assert_eq!(
      (&ta ^ &tb).to_be_bytes(),
      (inline_a ^ inline_b).to_be_bytes()
    );
    assert_eq!((ta.clone() << 256u32), Tri256::zero());
    assert_eq!(ta.to_string().parse::<Tri256>(), Ok(ta));
  }
}
