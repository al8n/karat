//! Semantics, bit-by-bit shift and `Uint` oracles, text formatting and parsing, `Ord`/`Hash`,
//! `const` bridge, `n!` literals, aliases, heap storages, panics and `serde` of
//! [`FixedBits`](crate::FixedBits) and [`ParseBitsError`](crate::ParseBitsError).

use core::{
  borrow::{Borrow, BorrowMut},
  hash::{Hash, Hasher},
  mem::{align_of, size_of},
  ops::{
    BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not, Shl, ShlAssign, Shr,
    ShrAssign,
  },
  str::FromStr,
};
use std::collections::{BTreeMap, hash_map::DefaultHasher};

use typenum::{
  U3, U4, U5, U6, U10, U11, U12, U13, U14, U15, U17, U160, U192, U255, U257, U320, U384, U448,
  U512, U768, U2048,
};

use super::*;
use crate::{
  FixedBits, InlineUintRepr, IntegerBytes, ParseBitsError, UintRepr, b0, b1, b8, b16, b32, b64,
  b128, b160, b192, b256, b320, b384, b448, b512, b768, b1024, b2048, b4096, n,
};

/// Hashes `value` with `DefaultHasher`.
fn hash_of<T: Hash>(value: &T) -> u64 {
  let mut hasher = DefaultHasher::new();
  value.hash(&mut hasher);
  hasher.finish()
}

/// Asserts that `bits` has the low `B::U32` bits equal to `expected` and every unused storage bit
/// above `B::U32` equal to zero.
fn assert_pattern<B, R>(bits: &FixedBits<B, R>, expected: &[bool])
where
  B: FitsBits<R>,
  R: UintRepr,
  Uint<B, R>: Patterned,
{
  let width = B::U32 as usize;
  assert_eq!(expected.len(), width);
  let storage = bits.as_uint().storage_bits();
  assert_eq!(&storage[..width], expected);
  assert!(
    storage[width..].iter().all(|&bit| !bit),
    "unused high storage bits must remain zero at width {width}"
  );
}

/// Checks all four binary value/reference combinations and both compound assignment forms (`FB`
/// and `&FB`) of `$op` / `$assign` on `FixedBits<B, R>` against `$expected`.
macro_rules! assert_bits_binop {
  ($x:expr, $y:expr, $op:tt, $assign:tt, $expected:expr) => {{
    let (ax, ay) = (($x).clone(), ($y).clone());
    let expected = $expected;
    assert_eq!(ax.clone() $op ay.clone(), expected);
    let ayr = &ay;
    assert_eq!(ax.clone() $op ayr, expected);
    let axr = &ax;
    assert_eq!(axr $op ay.clone(), expected);
    assert_eq!(axr $op ayr, expected);

    let mut target = ax.clone();
    target $assign ay.clone();
    assert_eq!(target, expected);

    let mut target = ax;
    target $assign ayr;
    assert_eq!(target, expected);
  }};
}

/// Checks all six forms of a shift operator (`(FB, u32)`, `(FB, &u32)`, `(&FB, u32)`,
/// `(&FB, &u32)`, `<<= u32`, `<<= &u32`) on `FixedBits<B, R>` against `$expected`.
macro_rules! assert_bits_shift {
  ($x:expr, $amount:expr, $op:tt, $assign:tt, $expected:expr) => {{
    let ax = ($x).clone();
    let amount: u32 = $amount;
    let amount_r = &amount;
    let expected = $expected;
    assert_eq!(ax.clone() $op amount, expected);
    assert_eq!(ax.clone() $op amount_r, expected);
    let axr = &ax;
    assert_eq!(axr $op amount, expected);
    assert_eq!(axr $op amount_r, expected);

    let mut target = ax.clone();
    target $assign amount;
    assert_eq!(target, expected);

    let mut target = ax;
    target $assign amount_r;
    assert_eq!(target, expected);
  }};
}

/// Checks every bitwise operator, every shift in `shifts` against the bit-by-bit `model` oracle,
/// and all 13 `IntegerBits` methods against `Uint` and `model`, verifying zero unused storage bits.
fn check_inline_patterns<B, R>(patterns: &[Vec<bool>], shifts: &[u32])
where
  B: FitsBits<R>,
  R: InlineUintRepr + UintReprMut + PartialEq + Debug,
  Uint<B, R>: Patterned + IntegerBits + IntegerBytes,
{
  let width = FixedBits::<B, R>::BITS;
  assert_eq!(width, Uint::<B, R>::BITS);
  assert_eq!(FixedBits::<B, R>::BYTES, Uint::<B, R>::BYTES);
  assert_eq!(FixedBits::<B, R>::ZERO, FixedBits::default());
  assert_pattern(&FixedBits::<B, R>::ZERO, &model::pattern(width, |_| false));

  // Precompute bit-by-bit shift oracles once for the pattern list.
  let shl_oracles: Vec<Vec<Vec<bool>>> = patterns
    .iter()
    .map(|p| shifts.iter().map(|&n| model::shl(p, n)).collect())
    .collect();
  let shr_oracles: Vec<Vec<Vec<bool>>> = patterns
    .iter()
    .map(|p| shifts.iter().map(|&n| model::shr(p, n, false)).collect())
    .collect();

  for (idx, p) in patterns.iter().enumerate() {
    let raw = Uint::<B, R>::from_pattern(p);
    let fb = FixedBits::from_uint(raw);
    assert_pattern(&fb, p);

    // Unary `!` flips only the `Bits` bits.
    let not_p: Vec<bool> = p.iter().map(|&b| !b).collect();
    let expected_not = FixedBits::from_uint(!raw);
    assert_eq!(!fb, expected_not);
    assert_eq!(!&fb, expected_not);
    assert_pattern(&(!fb), &not_p);

    // Shifts against independent bit-by-bit `model::shl` and `model::shr`.
    for (s_idx, &n) in shifts.iter().enumerate() {
      let want_shl = FixedBits::from_uint(Uint::<B, R>::from_pattern(&shl_oracles[idx][s_idx]));
      let want_shr = FixedBits::from_uint(Uint::<B, R>::from_pattern(&shr_oracles[idx][s_idx]));
      assert_bits_shift!(fb, n, <<, <<=, want_shl);
      assert_bits_shift!(fb, n, >>, >>=, want_shr);
      assert_pattern(&(fb << n), &shl_oracles[idx][s_idx]);
      assert_pattern(&(fb >> n), &shr_oracles[idx][s_idx]);
      if n >= width {
        assert_eq!(fb << n, FixedBits::<B, R>::ZERO);
        assert_eq!(fb >> n, FixedBits::<B, R>::ZERO);
      }
    }

    // Inherent bit queries and transformations against `Uint` and `model`.
    assert_eq!(fb.count_ones(), IntegerBits::count_ones(&raw));
    assert_eq!(fb.count_ones(), model::count_ones(p));
    assert_eq!(fb.count_zeros(), IntegerBits::count_zeros(&raw));
    assert_eq!(fb.count_zeros(), width - model::count_ones(p));
    assert_eq!(fb.leading_zeros(), IntegerBits::leading_zeros(&raw));
    assert_eq!(fb.leading_zeros(), model::leading_zeros(p));
    assert_eq!(fb.trailing_zeros(), IntegerBits::trailing_zeros(&raw));
    assert_eq!(fb.trailing_zeros(), model::trailing_zeros(p));
    assert_eq!(fb.leading_ones(), IntegerBits::leading_ones(&raw));
    assert_eq!(fb.leading_ones(), model::leading_ones(p));
    assert_eq!(fb.trailing_ones(), IntegerBits::trailing_ones(&raw));
    assert_eq!(fb.trailing_ones(), model::trailing_ones(p));
    assert_eq!(fb.highest_one(), IntegerBits::highest_one(&raw));
    assert_eq!(fb.highest_one(), model::highest_one(p));
    assert_eq!(fb.lowest_one(), IntegerBits::lowest_one(&raw));
    assert_eq!(fb.lowest_one(), model::lowest_one(p));

    let rev = fb.reverse_bits();
    assert_eq!(rev, FixedBits::from_uint(IntegerBits::reverse_bits(&raw)));
    assert_pattern(&rev, &model::reverse(p));

    for &rot in &[
      0u32,
      1,
      2,
      7,
      width.saturating_sub(1),
      width,
      width + 3,
      u32::MAX,
    ] {
      let rl = fb.rotate_left(rot);
      let rr = fb.rotate_right(rot);
      assert_eq!(
        rl,
        FixedBits::from_uint(IntegerBits::rotate_left(&raw, rot))
      );
      assert_eq!(
        rr,
        FixedBits::from_uint(IntegerBits::rotate_right(&raw, rot))
      );
      assert_pattern(&rl, &model::rotate_left(p, rot));
      assert_pattern(&rr, &model::rotate_right(p, rot));
    }

    for &bit_idx in &[
      0u32,
      1,
      width / 2,
      width.saturating_sub(1),
      width,
      width + 1,
      u32::MAX,
    ] {
      assert_eq!(fb.bit(bit_idx), IntegerBits::bit(&raw, bit_idx));
      assert_eq!(
        fb.bit(bit_idx),
        p.get(bit_idx as usize).copied().unwrap_or(false)
      );
      if bit_idx < width {
        for flag in [false, true] {
          let mut copy = fb;
          copy.set_bit(bit_idx, flag);
          let expected_bits = model::with_bit(p, bit_idx, flag).expect("below width");
          assert_pattern(&copy, &expected_bits);
        }
      }
    }

    // Slice and buffer byte methods against `Uint`.
    let bytes_len = FixedBits::<B, R>::BYTES;
    let mut be_buf = vec![0xa5u8; bytes_len + 3];
    let mut le_buf = vec![0x5au8; bytes_len + 3];
    let mut u_be = vec![0xa5u8; bytes_len + 3];
    let mut u_le = vec![0x5au8; bytes_len + 3];
    assert_eq!(fb.copy_be_bytes_to(&mut be_buf), bytes_len);
    assert_eq!(fb.copy_le_bytes_to(&mut le_buf), bytes_len);
    assert_eq!(IntegerBytes::copy_be_bytes_to(&raw, &mut u_be), bytes_len);
    assert_eq!(IntegerBytes::copy_le_bytes_to(&raw, &mut u_le), bytes_len);
    assert_eq!(be_buf, u_be);
    assert_eq!(le_buf, u_le);
    for b_idx in 0..bytes_len {
      assert_eq!(fb.byte(b_idx), IntegerBytes::byte(&raw, b_idx));
    }
    assert_eq!(
      FixedBits::<B, R>::checked_from_be_slice(&be_buf[..bytes_len]),
      Some(fb)
    );
    assert_eq!(
      FixedBits::<B, R>::checked_from_le_slice(&le_buf[..bytes_len]),
      Some(fb)
    );
    assert_eq!(
      FixedBits::<B, R>::checked_from_be_slice(&[]),
      Some(FixedBits::<B, R>::ZERO)
    );
    assert_eq!(
      FixedBits::<B, R>::checked_from_le_slice(&[]),
      Some(FixedBits::<B, R>::ZERO)
    );

    #[cfg(any(feature = "std", feature = "alloc"))]
    {
      assert_eq!(fb.to_be_bytes_vec(), IntegerBytes::to_be_bytes_vec(&raw));
      assert_eq!(fb.to_le_bytes_vec(), IntegerBytes::to_le_bytes_vec(&raw));
    }
  }

  // Pairwise bitwise `&`, `|`, `^` and `Ord`/`Hash` across pairs from `patterns`.
  let pair_stride = if tier().is_miri() {
    (patterns.len() / 4).max(1)
  } else {
    1
  };
  for (i, p) in patterns.iter().enumerate().step_by(pair_stride) {
    let up = Uint::<B, R>::from_pattern(p);
    let fp = FixedBits::from_uint(up);
    assert_eq!(hash_of(&fp), hash_of(&up));
    for q in patterns.iter().skip(i).step_by(pair_stride) {
      let uq = Uint::<B, R>::from_pattern(q);
      let fq = FixedBits::from_uint(uq);
      assert_bits_binop!(fp, fq, &, &=, FixedBits::from_uint(up & uq));
      assert_bits_binop!(fp, fq, |, |=, FixedBits::from_uint(up | uq));
      assert_bits_binop!(fp, fq, ^, ^=, FixedBits::from_uint(up ^ uq));
      assert_pattern(&(fp & fq), &model::and(p, q));
      assert_pattern(&(fp | fq), &model::or(p, q));
      assert_pattern(&(fp ^ fq), &model::xor(p, q));
      assert_eq!(fp.cmp(&fq), up.cmp(&uq));
      assert_eq!(fp.partial_cmp(&fq), Some(up.cmp(&uq)));
    }
  }
}

/// Exhaustive and strided narrow sweeps across widths 0..=9, 12, 16, 17, 24, 32, 63, 64, covering
/// every shift amount from `0` through `Bits + 65` and `u32::MAX` across native and limb-array
/// storages.
#[test]
fn narrow_shifts_bitwise_and_methods_match_oracles() {
  fn all_narrow_patterns(bits: u32, step: usize) -> Vec<Vec<bool>> {
    let count = 1u32 << bits;
    let mut out: Vec<Vec<bool>> = (0..count)
      .step_by(step)
      .map(|v| model::of_u128(u128::from(v), bits))
      .collect();
    for edge in [0, 1, count.saturating_sub(2), count - 1] {
      out.push(model::of_u128(u128::from(edge), bits));
    }
    out.sort_unstable();
    out.dedup();
    out
  }

  fn exhaustive_shifts(bits: u32) -> Vec<u32> {
    let mut shifts: Vec<u32> = if tier().is_miri() {
      vec![
        0,
        1,
        2,
        7,
        8,
        bits / 2,
        bits.saturating_sub(1),
        bits,
        bits + 1,
        bits + 64,
        bits + 65,
        u32::MAX - 1,
        u32::MAX,
      ]
    } else {
      (0..=bits + 65).chain([u32::MAX - 1, u32::MAX]).collect()
    };
    shifts.sort_unstable();
    shifts.dedup();
    shifts
  }

  let p0 = all_narrow_patterns(0, 1);
  let s0 = exhaustive_shifts(0);
  check_inline_patterns::<U0, [u64; 0]>(&p0, &s0);
  check_inline_patterns::<U0, u8>(&p0, &s0);
  check_inline_patterns::<U0, [u8; 1]>(&p0, &s0);

  let p1 = all_narrow_patterns(1, 1);
  let s1 = exhaustive_shifts(1);
  check_inline_patterns::<U1, u8>(&p1, &s1);
  check_inline_patterns::<U1, [u8; 1]>(&p1, &s1);
  check_inline_patterns::<U1, [u64; 1]>(&p1, &s1);

  let step7 = match tier() {
    Tier::Full => 1,
    Tier::Debug => 5,
    Tier::Miri => 31,
  };
  let p7 = all_narrow_patterns(7, step7);
  let s7 = exhaustive_shifts(7);
  check_inline_patterns::<U7, u8>(&p7, &s7);
  check_inline_patterns::<U7, u16>(&p7, &s7);
  check_inline_patterns::<U7, [u8; 1]>(&p7, &s7);
  check_inline_patterns::<U7, [u64; 1]>(&p7, &s7);

  let step8 = match tier() {
    Tier::Full => 1,
    Tier::Debug => 11,
    Tier::Miri => 51,
  };
  let p8 = all_narrow_patterns(8, step8);
  let s8 = exhaustive_shifts(8);
  check_inline_patterns::<U8, u8>(&p8, &s8);
  check_inline_patterns::<U8, [u8; 1]>(&p8, &s8);
  check_inline_patterns::<U8, [u16; 1]>(&p8, &s8);

  let step12 = match tier() {
    Tier::Full => 37,
    Tier::Debug => 173,
    Tier::Miri => 811,
  };
  let p12 = all_narrow_patterns(12, step12);
  let s12 = exhaustive_shifts(12);
  check_inline_patterns::<U12, u16>(&p12, &s12);
  check_inline_patterns::<U12, [u8; 2]>(&p12, &s12);
  check_inline_patterns::<U12, [u32; 1]>(&p12, &s12);

  let p17 = wide_patterns::<1>(17);
  let s17 = exhaustive_shifts(17);
  check_inline_patterns::<U17, u32>(&p17, &s17);
  check_inline_patterns::<U17, [u8; 3]>(&p17, &s17);
  check_inline_patterns::<U17, [u16; 2]>(&p17, &s17);

  let p63 = wide_patterns::<1>(63);
  let s63 = exhaustive_shifts(63);
  check_inline_patterns::<U63, u64>(&p63, &s63);
  check_inline_patterns::<U63, [u32; 2]>(&p63, &s63);
  check_inline_patterns::<U63, [u64; 1]>(&p63, &s63);
}

/// Wide sweeps at 65, 128, 129, 200, 255, 256, 257, 1024 and 4096 bits across all five limb types,
/// sized by `tier()` with one `#[inline(never)]` function per storage and width so stack frames
/// stay bounded in unoptimized and sanitizer builds.
#[test]
fn wide_storages_match_oracles_with_bounded_frames() {
  fn tier_shifts(bits: u32) -> Vec<u32> {
    let mut shifts: Vec<u32> = match tier() {
      Tier::Full if bits <= 257 => (0..=bits + 65).chain([u32::MAX - 1, u32::MAX]).collect(),
      Tier::Full => vec![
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
        255,
        256,
        257,
        511,
        512,
        513,
        bits / 2,
        bits - 65,
        bits - 64,
        bits - 1,
        bits,
        bits + 1,
        bits + 64,
        bits + 65,
        u32::MAX - 1,
        u32::MAX,
      ],
      Tier::Debug => vec![
        0,
        1,
        7,
        8,
        31,
        32,
        63,
        64,
        65,
        127,
        128,
        129,
        bits / 2,
        bits.saturating_sub(1),
        bits,
        bits + 1,
        bits + 64,
        bits + 65,
        u32::MAX,
      ],
      Tier::Miri => vec![0, 1, 64, bits.saturating_sub(1), bits, bits + 1, u32::MAX],
    };
    shifts.sort_unstable();
    shifts.dedup();
    shifts
  }

  fn sample_patterns<const K: usize>(bits: u32) -> Vec<Vec<bool>> {
    let mut patterns = wide_patterns::<K>(bits);
    let cap = match tier() {
      Tier::Full if bits <= 257 => 48,
      Tier::Full => 16,
      Tier::Debug if bits <= 257 => 12,
      Tier::Debug => 6,
      Tier::Miri => 4,
    };
    if patterns.len() > cap {
      let step = (patterns.len() / cap).max(1);
      let mut picked: Vec<Vec<bool>> = patterns.iter().step_by(step).cloned().collect();
      if let Some(last) = patterns.last() {
        picked.push(last.clone());
      }
      picked.sort_unstable();
      picked.dedup();
      patterns = picked;
    }
    patterns
  }

  macro_rules! check_wide {
    ($fn_name:ident, $width:ty, $repr:ty) => {
      #[inline(never)]
      fn $fn_name(patterns: &[Vec<bool>], shifts: &[u32]) {
        check_inline_patterns::<$width, $repr>(patterns, shifts);
      }
    };
  }

  check_wide!(check_u65_u128, U65, u128);
  check_wide!(check_u65_b64, U65, [u64; 2]);
  check_wide!(check_u65_b32, U65, [u32; 3]);
  check_wide!(check_u128_u128, U128, u128);
  check_wide!(check_u128_b64, U128, [u64; 2]);
  check_wide!(check_u128_b128, U128, [u128; 1]);
  check_wide!(check_u129_b64, U129, [u64; 3]);
  check_wide!(check_u129_b128, U129, [u128; 2]);
  check_wide!(check_u200_b64, U200, [u64; 4]);
  check_wide!(check_u200_b8, U200, [u8; 25]);
  check_wide!(check_u255_b64, U255, [u64; 4]);
  check_wide!(check_u255_b16, U255, [u16; 16]);
  check_wide!(check_u256_b64, U256, [u64; 4]);
  check_wide!(check_u256_b32, U256, [u32; 8]);
  check_wide!(check_u256_b8, U256, [u8; 32]);
  check_wide!(check_u256_b128, U256, [u128; 2]);
  check_wide!(check_u257_b64, U257, [u64; 5]);
  check_wide!(check_u257_b8, U257, [u8; 33]);
  check_wide!(check_u1024_b64, U1024, [u64; 16]);
  check_wide!(check_u4096_b64, U4096, [u64; 64]);
  check_wide!(check_u4096_b32, U4096, [u32; 128]);
  check_wide!(check_u4096_b16, U4096, [u16; 256]);
  check_wide!(check_u4096_b8, U4096, [u8; 512]);
  check_wide!(check_u4096_b128, U4096, [u128; 32]);

  let (p65, s65) = (sample_patterns::<2>(65), tier_shifts(65));
  check_u65_u128(&p65, &s65);
  check_u65_b64(&p65, &s65);
  check_u65_b32(&p65, &s65);

  let (p128, s128) = (sample_patterns::<2>(128), tier_shifts(128));
  check_u128_u128(&p128, &s128);
  check_u128_b64(&p128, &s128);
  check_u128_b128(&p128, &s128);

  let (p129, s129) = (sample_patterns::<3>(129), tier_shifts(129));
  check_u129_b64(&p129, &s129);
  check_u129_b128(&p129, &s129);

  let (p200, s200) = (sample_patterns::<4>(200), tier_shifts(200));
  check_u200_b64(&p200, &s200);
  check_u200_b8(&p200, &s200);

  let (p255, s255) = (sample_patterns::<4>(255), tier_shifts(255));
  check_u255_b64(&p255, &s255);
  check_u255_b16(&p255, &s255);

  let (p256, s256) = (sample_patterns::<4>(256), tier_shifts(256));
  check_u256_b64(&p256, &s256);
  check_u256_b32(&p256, &s256);
  check_u256_b8(&p256, &s256);
  check_u256_b128(&p256, &s256);

  let (p257, s257) = (sample_patterns::<5>(257), tier_shifts(257));
  check_u257_b64(&p257, &s257);
  check_u257_b8(&p257, &s257);

  let (p1024, s1024) = (sample_patterns::<16>(1024), tier_shifts(1024));
  check_u1024_b64(&p1024, &s1024);

  if !tier().is_miri() {
    let (p4096, s4096) = (sample_patterns::<64>(4096), tier_shifts(4096));
    check_u4096_b64(&p4096, &s4096);
    check_u4096_b32(&p4096, &s4096);
    check_u4096_b16(&p4096, &s4096);
    check_u4096_b8(&p4096, &s4096);
    check_u4096_b128(&p4096, &s4096);
  }
}

/// Byte array (`to_be_bytes`, `to_le_bytes`, `checked_from_be_bytes`, `checked_from_le_bytes`),
/// whole-byte `from_be_bytes`, `from_le_bytes`, `swap_bytes`, and `Ord` vs big-endian byte arrays.
#[test]
fn byte_arrays_swap_bytes_and_big_endian_order() {
  macro_rules! check_partial_bytes {
    ($width:ty) => {{
      type FB = FixedBits<$width>;
      type U = Uint<$width>;
      let zero = FB::ZERO;
      let max = FB::from_uint(U::MAX);
      assert_eq!(zero.to_be_bytes(), U::ZERO.to_be_bytes());
      assert_eq!(zero.to_le_bytes(), U::ZERO.to_le_bytes());
      assert_eq!(max.to_be_bytes(), U::MAX.to_be_bytes());
      assert_eq!(max.to_le_bytes(), U::MAX.to_le_bytes());
      assert_eq!(FB::checked_from_be_bytes(max.to_be_bytes()), Some(max));
      assert_eq!(FB::checked_from_le_bytes(max.to_le_bytes()), Some(max));

      if FB::BITS % 8 != 0 {
        let mut bad_be = max.to_be_bytes();
        bad_be[0] |= 1 << (FB::BITS % 8);
        assert_eq!(FB::checked_from_be_bytes(bad_be), None);

        let mut bad_le = max.to_le_bytes();
        let last = bad_le.len() - 1;
        bad_le[last] |= 1 << (FB::BITS % 8);
        assert_eq!(FB::checked_from_le_bytes(bad_le), None);
      }
    }};
  }

  check_partial_bytes!(U0);
  check_partial_bytes!(U1);
  check_partial_bytes!(U7);
  check_partial_bytes!(U8);
  check_partial_bytes!(U9);
  check_partial_bytes!(U12);
  check_partial_bytes!(U15);
  check_partial_bytes!(U16);
  check_partial_bytes!(U17);
  check_partial_bytes!(U255);
  check_partial_bytes!(U256);
  check_partial_bytes!(U257);

  // Whole-byte `from_be_bytes`, `from_le_bytes` and `swap_bytes`, including 0 bits.
  assert_eq!(b0::from_be_bytes([]), b0::ZERO);
  assert_eq!(b0::from_le_bytes([]), b0::ZERO);
  assert_eq!(b0::ZERO.swap_bytes(), b0::ZERO);

  let b24 = FixedBits::<U24>::from_be_bytes([0x12, 0x34, 0x56]);
  assert_eq!(b24.to_be_bytes(), [0x12, 0x34, 0x56]);
  assert_eq!(b24.to_le_bytes(), [0x56, 0x34, 0x12]);
  assert_eq!(
    b24.swap_bytes(),
    FixedBits::<U24>::from_be_bytes([0x56, 0x34, 0x12])
  );
  assert_eq!(FixedBits::<U24>::from_le_bytes([0x56, 0x34, 0x12]), b24);

  let mut seq_256: [u8; 32] = core::array::from_fn(|i| (i as u8).wrapping_mul(7).wrapping_add(3));
  let x256 = b256::from_be_bytes(seq_256);
  assert_eq!(x256.to_be_bytes(), seq_256);
  seq_256.reverse();
  assert_eq!(x256.to_le_bytes(), seq_256);
  assert_eq!(x256.swap_bytes().to_be_bytes(), seq_256);

  // `Ord` matches lexicographical order of `to_be_bytes()` at both partial and whole-byte widths.
  let samples_12: [FixedBits<U12>; 6] = [
    n!(0x000),
    n!(0x001),
    n!(0x0ff),
    n!(0x100),
    n!(0x7ff),
    n!(0xfff),
  ];
  for a in &samples_12 {
    for b in &samples_12 {
      assert_eq!(a.cmp(b), a.to_be_bytes().cmp(&b.to_be_bytes()));
    }
  }

  let samples_256: [b256; 5] = [
    b256::ZERO,
    n!(1),
    n!(0x0100_0000_0000_0000_0000),
    b256::from_uint(u256::from_limbs([0, 0, 0, 1])),
    !b256::ZERO,
  ];
  for a in &samples_256 {
    for b in &samples_256 {
      assert_eq!(a.cmp(b), a.to_be_bytes().cmp(&b.to_be_bytes()));
    }
  }
}

/// `Display`, `Debug`, `LowerHex` and `UpperHex` at every width 0..=17 and at 255, 256, 257 and
/// 4096 bits, verifying exact digit counts, streaming above 64 bytes, width, fill, all alignments,
/// `#`, and ignored precision / `+` / `0` flags.
#[test]
fn formatting_at_all_boundary_widths_with_padding_and_flags() {
  fn check_width_formats<B>(values: &[FixedBits<B>])
  where
    B: BitWidth,
  {
    let bytes = FixedBits::<B>::BYTES;
    let digits = 2 * bytes;
    for bits in values {
      let raw_lower = if FixedBits::<B>::BITS == 0 {
        String::new()
      } else {
        format!("{:0width$x}", bits.as_uint(), width = digits)
      };
      let raw_upper = raw_lower.to_ascii_uppercase();
      let want_display = format!("0x{raw_lower}");

      assert_eq!(bits.to_string(), want_display);
      assert_eq!(format!("{bits}"), want_display);
      assert_eq!(format!("{bits:?}"), want_display);
      assert_eq!(format!("{bits:#?}"), want_display);
      assert_eq!(bits.to_string().len(), 2 + digits);

      // Precision and `+`, `#`, `0` flags change nothing on `Display` / `Debug`.
      assert_eq!(format!("{bits:+}"), want_display);
      assert_eq!(format!("{bits:#}"), want_display);
      assert_eq!(format!("{bits:.1}"), want_display);
      assert_eq!(format!("{bits:.0}"), want_display);

      let pad_w = 2 + digits + 5;
      assert_eq!(
        format!("{bits:width$}", width = pad_w),
        format!("     {want_display}")
      );
      assert_eq!(
        format!("{bits:0width$}", width = pad_w),
        format!("     {want_display}")
      );
      assert_eq!(
        format!("{bits:_>width$}", width = pad_w),
        format!("_____{want_display}")
      );
      assert_eq!(
        format!("{bits:_<width$}", width = pad_w),
        format!("{want_display}_____")
      );
      assert_eq!(
        format!("{bits:*^width$}", width = pad_w),
        format!("**{want_display}***")
      );
      assert_eq!(
        format!("{bits:?<width$?}", width = pad_w),
        format!("{want_display}?????")
      );

      // `LowerHex` and `UpperHex`, with and without `#`, plus width, fill and alignment.
      assert_eq!(format!("{bits:x}"), raw_lower);
      assert_eq!(format!("{bits:X}"), raw_upper);
      assert_eq!(format!("{bits:#x}"), format!("0x{raw_lower}"));
      assert_eq!(format!("{bits:#X}"), format!("0x{raw_upper}"));

      let hex_w = digits + 4;
      assert_eq!(
        format!("{bits:.>width$x}", width = hex_w),
        format!("....{raw_lower}")
      );
      assert_eq!(
        format!("{bits:.<width$X}", width = hex_w),
        format!("{raw_upper}....")
      );
      assert_eq!(
        format!("{bits:=^width$#X}", width = pad_w),
        format!("==0x{raw_upper}===")
      );
    }
  }

  macro_rules! check_widths {
    ($($width:ty),+ $(,)?) => {$(
      {
        type FB = FixedBits<$width>;
        type U = Uint<$width>;
        let zero = FB::ZERO;
        let max = FB::from_uint(U::MAX);
        let alt = FB::from_uint(U::from_pattern(&model::pattern(FB::BITS, |i| i % 2 == 0)));
        let top = FB::from_uint(U::from_pattern(&model::pattern(FB::BITS, |i| i + 1 == FB::BITS)));
        let low = FB::from_uint(U::from_pattern(&model::pattern(FB::BITS, |i| i == 0)));
        check_width_formats::<$width>(&[zero, low, alt, top, max]);
      }
    )+};
  }

  // Every width from 0 to 17 bits, plus 255, 256 and 257 bits.
  check_widths!(
    U0, U1, U2, U3, U4, U5, U6, U7, U8, U9, U10, U11, U12, U13, U14, U15, U16, U17, U255, U256,
    U257,
  );

  // 4096-bit streaming check (1024 hex digits > 64-byte stack buffer).
  #[inline(never)]
  fn check_4096_format() {
    let mut hi_low = b4096::ZERO;
    hi_low.set_bit(0, true);
    hi_low.set_bit(4095, true);
    let expected = format!("0x8{}1", "0".repeat(1022));
    assert_eq!(hi_low.to_string(), expected);
    assert_eq!(format!("{hi_low:X}"), format!("8{}1", "0".repeat(1022)));
    assert_eq!(format!("{hi_low:#X}"), expected);
  }
  check_4096_format();
}

/// `FromStr` round-trips, case-insensitivity, all four `ParseBitsError` variants, `IsVariant`
/// predicates, `Display` / `core::error::Error`, and strict rule precedence when multiple rules are
/// violated simultaneously.
#[test]
fn from_str_and_parse_bits_error_precedence() {
  // Error predicates, `Display`, and `core::error::Error`.
  assert!(ParseBitsError::Prefix.is_prefix());
  assert!(ParseBitsError::Length.is_length());
  assert!(ParseBitsError::InvalidDigit.is_invalid_digit());
  assert!(ParseBitsError::Overflow.is_overflow());
  assert!(!ParseBitsError::Prefix.is_length());
  assert_eq!(
    ParseBitsError::Prefix.to_string(),
    "hexadecimal string without the 0x prefix"
  );
  assert_eq!(
    ParseBitsError::Length.to_string(),
    "hexadecimal string does not match the width"
  );
  assert_eq!(
    ParseBitsError::InvalidDigit.to_string(),
    "invalid digit found in string"
  );
  assert_eq!(
    ParseBitsError::Overflow.to_string(),
    "number too large to fit in target type"
  );
  let err_ref: &dyn core::error::Error = &ParseBitsError::Overflow;
  assert!(err_ref.source().is_none());

  // Zero-bit round-trip and errors.
  assert_eq!("0x".parse::<b0>(), Ok(b0::ZERO));
  assert_eq!("0X".parse::<b0>(), Ok(b0::ZERO));
  assert_eq!("".parse::<b0>(), Err(ParseBitsError::Prefix));
  assert_eq!("0".parse::<b0>(), Err(ParseBitsError::Prefix));
  assert_eq!("0x00".parse::<b0>(), Err(ParseBitsError::Length));
  // Breaks both Length and InvalidDigit at 0 bits -> reports Length first.
  assert_eq!("0xzz".parse::<b0>(), Err(ParseBitsError::Length));

  // Round-trip of lowercase `0x` and uppercase `0X` across 1..=17 and 255, 256, 257 bits.
  macro_rules! check_parse_roundtrip {
    ($($width:ty),+ $(,)?) => {$(
      {
        type FB = FixedBits<$width>;
        type U = Uint<$width>;
        for u in [
          U::ZERO,
          U::MAX,
          U::from_pattern(&model::pattern(FB::BITS, |i| (i * 3) % 5 == 0)),
        ] {
          let fb = FB::from_uint(u);
          let lower = fb.to_string();
          let upper = format!("0X{fb:X}");
          assert_eq!(lower.parse::<FB>(), Ok(fb));
          assert_eq!(upper.parse::<FB>(), Ok(fb));
        }
      }
    )+};
  }
  check_parse_roundtrip!(
    U1, U2, U3, U4, U5, U6, U7, U8, U9, U10, U11, U12, U13, U14, U15, U16, U17, U255, U256, U257,
  );

  // Mixed-case digits on `FixedBits<U12>` and `b32` (via both `str::parse` and `FromStr`).
  assert_eq!(FixedBits::<U12>::from_str("0x0aBc"), Ok(n!(0xabc)));
  assert_eq!("0x0aBc".parse::<FixedBits<U12>>(), Ok(n!(0xabc)));
  assert_eq!("0XDeAdBeEf".parse::<b32>(), Ok(n!(0xdead_beef)));

  // Rule 1 (`Prefix`) beats `Length`, `InvalidDigit` and `Overflow`.
  for bad in [
    "", "0", "0b0000", "0o0000", "+0x0000", "-0x0000", " 0x0000", "zz", "ffff",
  ] {
    assert_eq!(
      bad.parse::<FixedBits<U12>>(),
      Err(ParseBitsError::Prefix),
      "{bad:?}"
    );
  }

  // Rule 2 (`Length`) beats `InvalidDigit` and `Overflow` once `0x` / `0X` is present.
  for bad in ["0x", "0X", "0x0", "0xfff", "0x00fff", "0xz", "0xzzzzzz"] {
    assert_eq!(
      bad.parse::<FixedBits<U12>>(),
      Err(ParseBitsError::Length),
      "{bad:?}"
    );
  }

  // Rule 3 (`InvalidDigit`) beats `Overflow` when prefix and byte length match (4 bytes after
  // `0x`, including multi-byte UTF-8 `"0x00\u{00e9}"` whose UTF-8 is 4 bytes after `0x`).
  for bad in ["0xffgg", "0x1f_f", "0x 000", "0x+000", "0x00\u{00e9}"] {
    assert_eq!(
      bad.parse::<FixedBits<U12>>(),
      Err(ParseBitsError::InvalidDigit),
      "{bad:?}"
    );
  }

  // Rule 4 (`Overflow`) when prefix, length and digits are valid but bits >= `Bits` are set.
  assert_eq!("0x02".parse::<b1>(), Err(ParseBitsError::Overflow));
  assert_eq!(
    "0x80".parse::<FixedBits<U7>>(),
    Err(ParseBitsError::Overflow)
  );
  assert_eq!(
    "0x1000".parse::<FixedBits<U12>>(),
    Err(ParseBitsError::Overflow)
  );
  assert_eq!(
    "0xffff".parse::<FixedBits<U12>>(),
    Err(ParseBitsError::Overflow)
  );
  let over_255 = format!("0x80{}", "ff".repeat(31));
  assert_eq!(
    over_255.parse::<FixedBits<U255>>(),
    Err(ParseBitsError::Overflow)
  );
  let over_257 = format!("0x02{}", "00".repeat(32));
  assert_eq!(
    over_257.parse::<FixedBits<U257>>(),
    Err(ParseBitsError::Overflow)
  );
}

/// Bridge methods in `const` contexts (`from_uint`, `as_uint`, `as_uint_mut`, `BITS`, `BYTES`,
/// `ZERO`), runtime `into_uint`, `From` both ways, `Borrow`/`BorrowMut`/`AsRef`/`AsMut`,
/// cross-storage `Hash` consistency, `n!` literals, all 18 aliases, and panics reporting caller.
#[test]
fn const_bridge_traits_literals_aliases_and_panics() {
  const fn build_and_tweak(seed: u16) -> FixedBits<U12> {
    let mut bits = FixedBits::from_uint(Uint::<U12>::new(seed));
    *bits.as_uint_mut() = bits.as_uint().bitxor(Uint::<U12>::new(0x0f0));
    bits
  }

  const CONST_ZERO: b256 = b256::ZERO;
  const CONST_BITS: u32 = b256::BITS;
  const CONST_BYTES: usize = b256::BYTES;
  const CONST_TWEAKED: FixedBits<U12> = build_and_tweak(0x123);
  const CONST_VALUE: u16 = CONST_TWEAKED.as_uint().value();

  assert_eq!(CONST_ZERO, b256::default());
  assert_eq!((CONST_BITS, CONST_BYTES), (256, 32));
  assert_eq!(CONST_VALUE, 0x1d3);
  assert_eq!(CONST_TWEAKED.into_uint(), Uint::<U12>::new(0x1d3));

  // Transparent layout matches `Uint` across storages.
  assert_eq!(size_of::<b0>(), 0);
  assert_eq!(size_of::<b256>(), size_of::<u256>());
  assert_eq!(align_of::<b256>(), align_of::<u256>());

  // `From` both ways, `Borrow`, `BorrowMut`, `AsRef`, `AsMut`, and `BTreeMap` lookup by `&Uint`.
  let raw = u256::from_limbs([11, 22, 33, 44]);
  let mut fb = b256::from(raw);
  *<b256 as BorrowMut<u256>>::borrow_mut(&mut fb) = u256::from_limbs([1, 2, 3, 4]);
  *<b256 as AsMut<u256>>::as_mut(&mut fb) = raw;
  assert_eq!(<b256 as Borrow<u256>>::borrow(&fb), &raw);
  assert_eq!(<b256 as AsRef<u256>>::as_ref(&fb), &raw);
  assert_eq!(u256::from(fb), raw);

  let mut map = BTreeMap::new();
  map.insert(fb, "found");
  assert_eq!(map.get(&raw), Some(&"found"));
  assert_eq!(map.get(&u256::ZERO), None);

  // `Hash` depends only on the bits and `Bits`, matching `Uint` across distinct storages.
  let h_native = hash_of(&FixedBits::from_uint(Uint::<U16, u16>::new(0xabcd)));
  let h_bytes = hash_of(&FixedBits::from_uint(Uint::<U16, [u8; 2]>::from_limbs([
    0xcd, 0xab,
  ])));
  let h_word = hash_of(&FixedBits::from_uint(
    Uint::<U16, [u64; 1]>::checked_from_limbs([0xabcd]).expect("fits"),
  ));
  let h_uint = hash_of(&Uint::<U16, u16>::new(0xabcd));
  assert_eq!(h_native, h_uint);
  assert_eq!(h_bytes, h_uint);
  assert_eq!(h_word, h_uint);

  // `n!` literals in `const`, `let`, `&Self` arguments, `as Type` beside operators, and `&'static`.
  const LIT_DEC: b16 = n!(65_535);
  const LIT_HEX: b256 = n!(0xdead_beef_cafe_babe);
  const LIT_OCT: b8 = n!(0o377);
  const LIT_BIN: FixedBits<U12> = n!(0b1010_0101_1100);
  const LIT_ZERO: b0 = n!(0);
  assert_eq!(LIT_DEC, !b16::ZERO);
  assert_eq!(LIT_OCT, !b8::ZERO);
  assert_eq!(LIT_BIN.to_string(), "0x0a5c");
  assert_eq!(LIT_ZERO, b0::ZERO);
  assert_eq!(LIT_HEX & n!(0xffff as b256), n!(0xbabe as b256));
  let promoted: &'static b256 = &n!(0x42 as b256);
  assert_eq!(*promoted, b256::from_uint(u256::from(0x42u8)));

  // Exercise all 18 aliases at runtime.
  assert_eq!(
    [
      b0::BITS,
      b1::BITS,
      b8::BITS,
      b16::BITS,
      b32::BITS,
      b64::BITS,
      b128::BITS,
      b160::BITS,
      b192::BITS,
      b256::BITS,
      b320::BITS,
      b384::BITS,
      b448::BITS,
      b512::BITS,
      b768::BITS,
      b1024::BITS,
      b2048::BITS,
      b4096::BITS,
    ],
    [
      0, 1, 8, 16, 32, 64, 128, 160, 192, 256, 320, 384, 448, 512, 768, 1024, 2048, 4096
    ]
  );
  let _ = (
    FixedBits::<U160>::ZERO == b160::ZERO,
    FixedBits::<U192>::ZERO == b192::ZERO,
    FixedBits::<U320>::ZERO == b320::ZERO,
    FixedBits::<U384>::ZERO == b384::ZERO,
    FixedBits::<U448>::ZERO == b448::ZERO,
    FixedBits::<U512>::ZERO == b512::ZERO,
    FixedBits::<U768>::ZERO == b768::ZERO,
    FixedBits::<U2048>::ZERO == b2048::ZERO,
  );

  // Generic operator bounds over `FixedBits<B, R>`.
  fn mask_shift<T>(mut x: T, y: &T, s: u32) -> T
  where
    T: Not<Output = T>
      + BitAnd<Output = T>
      + BitOr<Output = T>
      + BitXor<Output = T>
      + Shl<u32, Output = T>
      + Shr<u32, Output = T>
      + ShlAssign<u32>
      + ShrAssign<u32>
      + for<'a> BitAndAssign<&'a T>
      + for<'a> BitOrAssign<&'a T>
      + for<'a> BitXorAssign<&'a T>
      + Clone,
  {
    x <<= s;
    x >>= 1u32;
    x &= y;
    x |= y;
    x ^= y;
    (!x << 1u32) | (y.clone() >> 1u32) ^ y.clone()
  }
  let _ = mask_shift(n!(0xa5 as b8), &n!(0x3c as b8), 2);

  // Out-of-range panics report exact caller line and leave buffers untouched.
  let bit_msg = "bit index out of range".to_string();
  let byte_msg = "byte index out of range".to_string();
  let be_msg = "copy_be_bytes_to: the buffer is shorter than the bytes of the value".to_string();
  let le_msg = "copy_le_bytes_to: the buffer is shorter than the bytes of the value".to_string();

  let mut z0 = b0::ZERO;
  let mut x12: FixedBits<U12> = n!(0xabc);
  panics_here!(z0.set_bit(0, true), bit_msg);
  panics_here!(x12.set_bit(12, true), bit_msg);
  panics_here!(x12.set_bit(u32::MAX, false), bit_msg);
  assert_eq!(x12, n!(0xabc));

  panics_here!(z0.byte(0), byte_msg);
  panics_here!(x12.byte(2), byte_msg);
  panics_here!(x12.byte(usize::MAX), byte_msg);

  let mut short = [0xeeu8; 1];
  panics_here!(x12.copy_be_bytes_to(&mut short), be_msg);
  assert_eq!(short, [0xee]);
  panics_here!(x12.copy_le_bytes_to(&mut short), le_msg);
  assert_eq!(short, [0xee]);
}

/// Heap storages (`Box`, `Rc`, `Arc`, `triomphe::Arc`): operators, shifts (including `>= Bits`),
/// `set_bit` copy-on-write on shared pointers, `clone_from`, formatting, `FromStr`, `Ord` and
/// `Hash`.
#[cfg(any(
  feature = "std",
  feature = "alloc",
  all(feature = "triomphe", target_has_atomic = "ptr")
))]
#[test]
fn heap_storages_semantics_and_copy_on_write() {
  use crate::FromLimbs;

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    use std::rc::Rc;

    use crate::ArrayInteger;

    type BoxBits = FixedBits<U256, Box<[u64; 4]>>;
    type PartialBox = FixedBits<U255, Box<[u64; 4]>>;
    type RcBits = FixedBits<U256, Rc<[u64; 4]>>;

    let a = BoxBits::from_uint(Uint::from_limbs([0xdead_beef, 1, 2, 3]));
    let b = BoxBits::from_uint(Uint::from_limbs([0x0000_ffff, 4, 5, 6]));
    assert_bits_binop!(a, b, &, &=, BoxBits::from_uint(a.as_uint() & b.as_uint()));
    assert_bits_binop!(a, b, |, |=, BoxBits::from_uint(a.as_uint() | b.as_uint()));
    assert_bits_binop!(a, b, ^, ^=, BoxBits::from_uint(a.as_uint() ^ b.as_uint()));
    assert_bits_shift!(
      a,
      19,
      <<,
      <<=,
      BoxBits::from_uint(a.as_uint().unbounded_shl(19))
    );
    assert_bits_shift!(
      a,
      73,
      >>,
      >>=,
      BoxBits::from_uint(a.as_uint().unbounded_shr(73))
    );
    assert_bits_shift!(a, 256, <<, <<=, BoxBits::default());
    assert_bits_shift!(a, 300, >>, >>=, BoxBits::default());
    assert_bits_shift!(a, u32::MAX, <<, <<=, BoxBits::default());

    // `!` on a partial-width `Box` masks the top bit above `U255`.
    let p_zero = PartialBox::default();
    let p_max = !p_zero;
    assert_eq!(p_max.count_ones(), 255);
    assert_eq!(p_max.as_uint().as_limbs()[3], u64::MAX >> 1);
    assert_eq!(p_max.to_string().parse::<PartialBox>(), Ok(p_max));

    // `clone_from` and cross-storage `Hash` / `Display` equivalence with inline `b256`.
    let inline = b256::from_uint(u256::from_limbs([0xdead_beef, 1, 2, 3]));
    assert_eq!(a.to_string(), inline.to_string());
    assert_eq!(hash_of(&a), hash_of(&inline));
    let mut target = BoxBits::default();
    target.clone_from(&a);
    assert_eq!(target, a);

    // `Rc` shared copy-on-write on `set_bit`.
    let shared = RcBits::from_uint(Uint::from_limbs([7, 0, 0, 0]));
    let mut copy = shared.clone();
    copy.set_bit(128, true);
    assert!(!shared.bit(128) && copy.bit(128));
    assert_eq!((&shared | &copy).to_be_bytes(), copy.to_be_bytes());
    assert_eq!(shared.clone() << 256u32, RcBits::default());

    #[cfg(target_has_atomic = "ptr")]
    {
      use std::sync::Arc;
      type ArcBits = FixedBits<U256, Arc<[u64; 4]>>;
      let arc_a = ArcBits::from_uint(Uint::from_limbs([9, 0, 0, 1]));
      assert_eq!((&arc_a >> 256u32), ArcBits::default());
      assert_eq!(arc_a.to_string().parse::<ArcBits>(), Ok(arc_a));
    }
  }

  #[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
  {
    type TriBits = FixedBits<U256, triomphe::Arc<[u64; 4]>>;
    let tri_a = TriBits::from_uint(Uint::from_limbs([15, 0, 0, 2]));
    let mut tri_b = tri_a.clone();
    tri_b.set_bit(64, true);
    assert!(!tri_a.bit(64) && tri_b.bit(64));
    assert_eq!(tri_a.clone() >> 300u32, TriBits::default());
    assert_eq!(tri_b.to_string().parse::<TriBits>(), Ok(tri_b));
  }
}

/// `Serialize` and `Deserialize` (identical fixed-width `0x` string in JSON and postcard) and
/// `numo::serde::{fixed_hex, be_bytes, le_bytes}` (`required` and `optional`), plus preserved
/// rejection messages across all grammar rules and `NonZeroUint` under `fixed_hex`.
#[cfg(feature = "serde")]
#[test]
fn serde_default_and_helpers_preserve_forms_and_messages() {
  use serde_test::{Configure, Token, assert_de_tokens_error, assert_tokens};

  use crate::NonZeroUint;

  #[derive(Debug, PartialEq, serde_full::Serialize, serde_full::Deserialize)]
  #[serde(crate = "serde_full")]
  struct Bundle<B: BitWidth>
  where
    FixedBits<B>: crate::serde::fixed_hex::FixedHex
      + crate::serde::be_bytes::BeBytes
      + crate::serde::le_bytes::LeBytes,
  {
    plain: FixedBits<B>,
    #[serde(with = "crate::serde::fixed_hex::required")]
    hex_req: FixedBits<B>,
    #[serde(default, with = "crate::serde::fixed_hex::optional")]
    hex_opt: Option<FixedBits<B>>,
    #[serde(with = "crate::serde::be_bytes::required")]
    be_req: FixedBits<B>,
    #[serde(default, with = "crate::serde::be_bytes::optional")]
    be_opt: Option<FixedBits<B>>,
    #[serde(with = "crate::serde::le_bytes::required")]
    le_req: FixedBits<B>,
    #[serde(default, with = "crate::serde::le_bytes::optional")]
    le_opt: Option<FixedBits<B>>,
  }

  #[derive(Debug, PartialEq, serde_full::Serialize, serde_full::Deserialize)]
  #[serde(crate = "serde_full")]
  struct UintFixedHex<T: crate::serde::fixed_hex::FixedHex>(
    #[serde(with = "crate::serde::fixed_hex::required")] T,
  );

  // `serde_test` tokens: same `Token::Str` in both readable and compact modes!
  let z0 = b0::ZERO;
  assert_tokens(&z0.readable(), &[Token::Str("0x")]);
  assert_tokens(&z0.compact(), &[Token::Str("0x")]);

  let m12: FixedBits<U12> = n!(0xabc);
  assert_tokens(&m12.readable(), &[Token::Str("0x0abc")]);
  assert_tokens(&m12.compact(), &[Token::Str("0x0abc")]);

  // Non-string tokens are rejected with the fixed message without naming the input.
  for bad in [
    &[Token::U8(5)][..],
    &[Token::I64(-5)][..],
    &[Token::Bool(true)][..],
    &[Token::Bytes(&[0x0a, 0xbc])][..],
    &[Token::Unit][..],
    &[
      Token::NewtypeStruct { name: "FixedBits" },
      Token::Str("0x0abc"),
    ][..],
  ] {
    assert_de_tokens_error::<FixedBits<U12>>(bad.readable(), "expected a hexadecimal string");
    assert_de_tokens_error::<FixedBits<U12>>(bad.compact(), "expected a hexadecimal string");
  }

  // JSON and postcard round-trip identically as the fixed-width hex string at every width.
  macro_rules! check_serde_roundtrip {
    ($ty:ty, $value:expr) => {{
      let v: $ty = $value;
      let text = v.to_string();
      let json = serde_json::to_string(&v).expect("json serialize");
      assert_eq!(json, format!("\"{text}\""));
      assert_eq!(serde_json::from_str::<$ty>(&json).expect("json de"), v);

      // Uppercase `0X` and digits deserialize too.
      let upper_json = format!("\"0X{v:X}\"");
      assert_eq!(
        serde_json::from_str::<$ty>(&upper_json).expect("upper json de"),
        v
      );

      let pc = postcard::to_stdvec(&v).expect("postcard serialize");
      let text_pc = postcard::to_stdvec(&text).expect("postcard string");
      assert_eq!(pc, text_pc);
      assert_eq!(postcard::from_bytes::<$ty>(&pc).expect("postcard de"), v);
    }};
  }

  check_serde_roundtrip!(b0, b0::ZERO);
  check_serde_roundtrip!(b1, n!(1));
  check_serde_roundtrip!(FixedBits<U7>, n!(0x7f));
  check_serde_roundtrip!(FixedBits<U12>, n!(0xabc));
  check_serde_roundtrip!(b32, n!(0xdead_beef));
  check_serde_roundtrip!(FixedBits<U255>, !FixedBits::<U255>::ZERO);
  check_serde_roundtrip!(b256, n!(0x1234_5678_9abc_def0));
  check_serde_roundtrip!(FixedBits<U257>, FixedBits::from_uint(Uint::<U257>::MAX));

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    use crate::FromLimbs;

    type BoxBits = FixedBits<U256, Box<[u64; 4]>>;
    check_serde_roundtrip!(BoxBits, BoxBits::from_uint(Uint::from_limbs([1, 2, 3, 4])));
  }

  // `Bundle` with all 3 helpers (`required` + `optional` `Some` and `None`) in JSON and postcard.
  for opt in [None, Some(n!(0x0f0 as FixedBits<U12>))] {
    let bundle = Bundle::<U12> {
      plain: m12,
      hex_req: m12,
      hex_opt: opt,
      be_req: m12,
      be_opt: opt,
      le_req: m12,
      le_opt: opt,
    };
    let json = serde_json::to_string(&bundle).expect("bundle json");
    assert_eq!(
      serde_json::from_str::<Bundle<U12>>(&json).expect("bundle json de"),
      bundle
    );
    let pc = postcard::to_stdvec(&bundle).expect("bundle postcard");
    assert_eq!(
      postcard::from_bytes::<Bundle<U12>>(&pc).expect("bundle postcard de"),
      bundle
    );
  }

  // Exact byte layout of `be_bytes` and `le_bytes` on `FixedBits<U12>` matches `to_be_bytes` and
  // `to_le_bytes`, and rejects set high bits above `U12`.
  #[derive(Debug, PartialEq, serde_full::Serialize, serde_full::Deserialize)]
  #[serde(crate = "serde_full")]
  struct EndianPair {
    #[serde(with = "crate::serde::be_bytes::required")]
    be: FixedBits<U12>,
    #[serde(with = "crate::serde::le_bytes::required")]
    le: FixedBits<U12>,
  }
  let pair = EndianPair { be: m12, le: m12 };
  assert_eq!(
    serde_json::to_string(&pair).expect("endian json"),
    r#"{"be":[10,188],"le":[188,10]}"#
  );
  assert!(serde_json::from_str::<EndianPair>(r#"{"be":[26,188],"le":[188,10]}"#).is_err());
  assert!(serde_json::from_str::<EndianPair>(r#"{"be":[10,188],"le":[188,26]}"#).is_err());

  // Exact rejection messages preserved for `FixedBits`, `serde::fixed_hex` on `FixedBits`,
  // `Uint`, and `NonZeroUint` (whose non-zero zero check remains intact).
  let std_invalid = u8::from_str_radix("g", 16).unwrap_err().to_string();
  let std_overflow = u8::from_str_radix("256", 10).unwrap_err().to_string();
  let std_zero = core::num::NonZero::<u8>::from_str_radix("0", 10)
    .unwrap_err()
    .to_string();

  for (input, want_msg) in [
    ("\"0abc\"", "hexadecimal string without the 0x prefix"),
    ("\"0xabc\"", "expected 4 hexadecimal digits"),
    ("\"0x0abg\"", std_invalid.as_str()),
    ("\"0x1abc\"", std_overflow.as_str()),
  ] {
    let err_default = serde_json::from_str::<FixedBits<U12>>(input).unwrap_err();
    let err_helper = serde_json::from_str::<UintFixedHex<FixedBits<U12>>>(input).unwrap_err();
    let err_uint = serde_json::from_str::<UintFixedHex<Uint<U12>>>(input).unwrap_err();
    assert!(
      err_default.to_string().contains(want_msg),
      "{input}: got {err_default}, want {want_msg}"
    );
    assert_eq!(err_default.to_string(), err_helper.to_string());
    assert_eq!(err_default.to_string(), err_uint.to_string());
  }

  let err_nz = serde_json::from_str::<UintFixedHex<NonZeroUint<U12>>>("\"0x0000\"").unwrap_err();
  assert!(
    err_nz.to_string().contains(&std_zero),
    "NonZeroUint zero check: got {err_nz}, want {std_zero}"
  );
}
