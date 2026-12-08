//! Bit-field extraction (`extract_u8` to `extract_i128` and `FieldOf`) across inline and heap
//! storages, and the raw bit-pattern conversions (`to_bits`, `from_bits`, `try_from_bits`) of
//! `Int` over native storages.

#[cfg(any(feature = "std", feature = "alloc"))]
use std::rc::Rc;
#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
use std::sync::Arc;

#[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
use triomphe::Arc as TriompheArc;
use typenum::{U3, U12, U13, U15, U31, U33};

use super::*;
use crate::{BoundedCastFrom, FieldOf, TryNewError};

/// Calls `$method($value, $start)` both as an inherent method of `$ty` and through `IntegerBits`,
/// asserting that the two layers agree.
macro_rules! both_field {
  ($ty:ty, $method:ident($value:expr, $start:expr)) => {{
    let (v, s) = ($value, $start);
    let inherent = <$ty>::$method(v, s);
    let via_trait = <$ty as IntegerBits>::$method(v, s);
    assert_eq!(
      inherent,
      via_trait,
      "{}::{}({v}, {s})",
      stringify!($ty),
      stringify!($method)
    );
    inherent
  }};
}

/// Standalone unsigned bit-field oracle: bits `start..start + bits` of `source_bits` in `u128`,
/// independent of the crate's layers.
fn oracle_unsigned(source_bits: u128, start: u32, bits: u32) -> u128 {
  if bits == 0 {
    return 0;
  }
  let shifted = if start >= 128 {
    0
  } else {
    source_bits >> start
  };
  let mask = if bits == 128 {
    u128::MAX
  } else {
    (1u128 << bits) - 1
  };
  shifted & mask
}

/// Standalone two's-complement bit-field oracle: bits `start..start + bits` of `source_bits`
/// sign-extended from bit `bits - 1` to `i128` (zero at zero bits).
fn oracle_signed(source_bits: u128, start: u32, bits: u32) -> i128 {
  if bits == 0 {
    return 0;
  }
  let raw = oracle_unsigned(source_bits, start, bits);
  if bits == 128 {
    return raw as i128;
  }
  if (raw >> (bits - 1)) & 1 == 1 {
    (raw | (!0u128 << bits)) as i128
  } else {
    raw as i128
  }
}

/// Sample patterns for an `N`-bit source (`N` in `{8, 16, 32, 64, 128}`), sized by the build tier.
fn source_patterns(source_bits: u32) -> Vec<u128> {
  let full = bigint::structured_patterns(source_bits);
  match tier() {
    Tier::Full => full,
    Tier::Debug => bigint::with_ends(
      full.iter().copied().step_by(3),
      [
        0,
        1,
        2,
        0x5555_5555_5555_5555_5555_5555_5555_5555 & (u128::MAX >> (128 - source_bits)),
        0xaaaa_aaaa_aaaa_aaaa_aaaa_aaaa_aaaa_aaaa & (u128::MAX >> (128 - source_bits)),
        1u128 << (source_bits - 1),
        (1u128 << (source_bits - 1)) - 1,
        u128::MAX >> (128 - source_bits),
      ],
    ),
    Tier::Miri => bigint::with_ends(
      full.iter().copied().step_by(13),
      [
        0,
        1,
        1u128 << (source_bits - 1),
        (1u128 << (source_bits - 1)) - 1,
        u128::MAX >> (128 - source_bits),
      ],
    ),
  }
}

/// Every valid `start_bit` (`0..=source_bits - bits`) in `Full` and `Debug` builds, and boundary
/// starting positions under Miri.
fn valid_starts(source_bits: u32, bits: u32) -> Vec<u32> {
  let max_start = source_bits - bits;
  if !tier().is_miri() {
    return (0..=max_start).collect();
  }
  let mut starts = vec![
    0,
    1,
    7,
    8,
    15,
    16,
    31,
    32,
    63,
    64,
    max_start / 2,
    max_start.saturating_sub(1),
    max_start,
  ];
  starts.retain(|&s| s <= max_start);
  starts.sort_unstable();
  starts.dedup();
  starts
}

/// Checks one `(unsigned source, signed source)` pair against both independent oracles across every
/// valid `start_bit` on an inline `Uint` and `Int` pair, verifying storage invariants as well.
macro_rules! check_source_pair {
  (
    native ($uty:ty, $ity:ty),
    ($u_src:ident: $extract_u:ident, $i_src:ident: $extract_i:ident),
    $patterns:expr
  ) => {{
    let bits = <$uty>::BITS;
    let src_bits = $u_src::BITS;
    let starts = valid_starts(src_bits, bits);
    for &raw_src in $patterns {
      let u_val = raw_src as $u_src;
      let i_val = u_val.cast_signed();
      for &start in &starts {
        let exp_u = oracle_unsigned(u_val as u128, start, bits);
        let exp_s = oracle_signed(u_val as u128, start, bits);

        let got_uu = both_field!($uty, $extract_u(u_val, start));
        let got_ui = both_field!($uty, $extract_i(i_val, start));
        assert_eq!(got_uu.value() as u128, exp_u);
        assert_eq!(got_ui, got_uu);
        assert_eq!(
          got_uu,
          <$uty>::wrapping_cast_from(u_val.unbounded_shr(start))
        );
        assert_eq!(
          got_ui,
          <$uty>::wrapping_cast_from(i_val.unbounded_shr(start))
        );

        let got_su = both_field!($ity, $extract_u(u_val, start));
        let got_si = both_field!($ity, $extract_i(i_val, start));
        assert_eq!(got_su.value() as i128, exp_s);
        assert_eq!(got_si, got_su);
        assert_eq!(
          got_su,
          <$ity>::wrapping_cast_from(u_val.unbounded_shr(start))
        );
        assert_eq!(
          got_si,
          <$ity>::wrapping_cast_from(i_val.unbounded_shr(start))
        );
      }
    }
  }};
  (
    array ($uty:ty, $ity:ty),
    ($u_src:ident: $extract_u:ident, $i_src:ident: $extract_i:ident),
    $patterns:expr
  ) => {{
    let bits = <$uty>::BITS;
    let src_bits = $u_src::BITS;
    let starts = valid_starts(src_bits, bits);
    for &raw_src in $patterns {
      let u_val = raw_src as $u_src;
      let i_val = u_val.cast_signed();
      for &start in &starts {
        let exp_u = oracle_unsigned(u_val as u128, start, bits);
        let exp_s = oracle_signed(u_val as u128, start, bits);
        let pat = model::of_u128(exp_u, bits);

        let got_uu = both_field!($uty, $extract_u(u_val, start));
        let got_ui = both_field!($uty, $extract_i(i_val, start));
        let exp_u_limbs: <$uty as crate::ArrayInteger>::Array =
          bigint::limbs_of_pattern(&pat, false);
        assert_eq!(u128::wrapping_cast_from(&got_uu), exp_u);
        assert_eq!(got_uu.to_limbs(), exp_u_limbs);
        assert_eq!(got_ui, got_uu);
        assert_eq!(
          got_uu,
          <$uty>::wrapping_cast_from(u_val.unbounded_shr(start))
        );
        assert_eq!(
          got_ui,
          <$uty>::wrapping_cast_from(i_val.unbounded_shr(start))
        );

        let got_su = both_field!($ity, $extract_u(u_val, start));
        let got_si = both_field!($ity, $extract_i(i_val, start));
        let exp_s_limbs: <$ity as crate::ArrayInteger>::Array =
          bigint::limbs_of_pattern(&pat, true);
        assert_eq!(i128::wrapping_cast_from(&got_su), exp_s);
        assert_eq!(got_su.to_limbs(), exp_s_limbs);
        assert_eq!(got_si, got_su);
        assert_eq!(
          got_su,
          <$ity>::wrapping_cast_from(u_val.unbounded_shr(start))
        );
        assert_eq!(
          got_si,
          <$ity>::wrapping_cast_from(i_val.unbounded_shr(start))
        );
      }
    }
  }};
}

/// Sources shared across the sweeps so each width computes sample patterns once.
struct SourceSet {
  p8: Vec<u128>,
  p16: Vec<u128>,
  p32: Vec<u128>,
  p64: Vec<u128>,
  p128: Vec<u128>,
}

impl SourceSet {
  fn build() -> Self {
    Self {
      p8: source_patterns(8),
      p16: source_patterns(16),
      p32: source_patterns(32),
      p64: source_patterns(64),
      p128: source_patterns(128),
    }
  }
}

/// Sweeps every source at least as wide as `$uty` (`<= 8` bits: all 10 sources).
macro_rules! sweep_from_8 {
  ($kind:ident, $uty:ty, $ity:ty, $s:ident) => {{
    check_source_pair!($kind ($uty, $ity), (u8: extract_u8, i8: extract_i8), &$s.p8);
    sweep_from_16!($kind, $uty, $ity, $s);
  }};
}

/// Sweeps sources from 16 to 128 bits (`9..=16`-bit targets).
macro_rules! sweep_from_16 {
  ($kind:ident, $uty:ty, $ity:ty, $s:ident) => {{
    check_source_pair!($kind ($uty, $ity), (u16: extract_u16, i16: extract_i16), &$s.p16);
    sweep_from_32!($kind, $uty, $ity, $s);
  }};
}

/// Sweeps sources from 32 to 128 bits (`17..=32`-bit targets).
macro_rules! sweep_from_32 {
  ($kind:ident, $uty:ty, $ity:ty, $s:ident) => {{
    check_source_pair!($kind ($uty, $ity), (u32: extract_u32, i32: extract_i32), &$s.p32);
    sweep_from_64!($kind, $uty, $ity, $s);
  }};
}

/// Sweeps sources from 64 to 128 bits (`33..=64`-bit targets).
macro_rules! sweep_from_64 {
  ($kind:ident, $uty:ty, $ity:ty, $s:ident) => {{
    check_source_pair!($kind ($uty, $ity), (u64: extract_u64, i64: extract_i64), &$s.p64);
    sweep_from_128!($kind, $uty, $ity, $s);
  }};
}

/// Sweeps 128-bit sources (`65..=128`-bit targets).
macro_rules! sweep_from_128 {
  ($kind:ident, $uty:ty, $ity:ty, $s:ident) => {{
    check_source_pair!($kind ($uty, $ity), (u128: extract_u128, i128: extract_i128), &$s.p128);
  }};
}

#[inline(never)]
fn check_zero_and_small_widths(s: &SourceSet) {
  sweep_from_8!(array, Uint<U0>, Int<U0>, s);
  sweep_from_8!(array, Uint<U0, [u8; 0]>, Int<U0, [u8; 0]>, s);
  sweep_from_8!(native, Uint<U0, u8>, Int<U0, i8>, s);
  sweep_from_8!(native, Uint<U0, u128>, Int<U0, i128>, s);

  sweep_from_8!(native, Uint<U1>, Int<U1>, s);
  sweep_from_8!(native, Uint<U1, u64>, Int<U1, i64>, s);
  sweep_from_8!(array, Uint<U1, [u8; 1]>, Int<U1, [u8; 1]>, s);

  sweep_from_8!(native, Uint<U2>, Int<U2>, s);
  sweep_from_8!(native, Uint<U3>, Int<U3>, s);
  sweep_from_8!(native, u7, i7, s);
  sweep_from_8!(array, Uint<U7, [u8; 2]>, Int<U7, [u8; 2]>, s);
  sweep_from_8!(native, Uint<U8>, Int<U8>, s);
  sweep_from_8!(array, Uint<U8, [u8; 1]>, Int<U8, [u8; 1]>, s);
}

#[inline(never)]
fn check_medium_widths(s: &SourceSet) {
  sweep_from_16!(native, Uint<U9>, Int<U9>, s);
  sweep_from_16!(array, Uint<U9, [u8; 2]>, Int<U9, [u8; 2]>, s);
  sweep_from_16!(array, Uint<U12, [u64; 1]>, Int<U12, [u64; 1]>, s);
  sweep_from_16!(native, Uint<U13>, Int<U13>, s);
  sweep_from_16!(array, Uint<U13, [u16; 2]>, Int<U13, [u16; 2]>, s);
  sweep_from_16!(native, Uint<U16>, Int<U16>, s);
  sweep_from_16!(array, Uint<U16, [u16; 1]>, Int<U16, [u16; 1]>, s);

  sweep_from_32!(native, Uint<U31>, Int<U31>, s);
  sweep_from_32!(array, Uint<U31, [u16; 2]>, Int<U31, [u16; 2]>, s);
  sweep_from_32!(native, Uint<U32>, Int<U32>, s);
  sweep_from_32!(array, Uint<U32, [u32; 1]>, Int<U32, [u32; 1]>, s);

  sweep_from_64!(native, Uint<U33>, Int<U33>, s);
  sweep_from_64!(array, Uint<U33, [u32; 2]>, Int<U33, [u32; 2]>, s);
  sweep_from_64!(native, Uint<U63>, Int<U63>, s);
  sweep_from_64!(native, Uint<U64>, Int<U64>, s);
  sweep_from_64!(array, Uint<U64, [u64; 1]>, Int<U64, [u64; 1]>, s);
}

#[inline(never)]
fn check_wide_widths(s: &SourceSet) {
  sweep_from_128!(native, Uint<U65>, Int<U65>, s);
  sweep_from_128!(array, Uint<U65, [u64; 2]>, Int<U65, [u64; 2]>, s);
  sweep_from_128!(native, Uint<U100>, Int<U100>, s);
  sweep_from_128!(array, Uint<U100, [u64; 2]>, Int<U100, [u64; 2]>, s);
  sweep_from_128!(array, Uint<U100, [u64; 3]>, Int<U100, [u64; 3]>, s);
  sweep_from_128!(native, Uint<U127>, Int<U127>, s);
  sweep_from_128!(array, Uint<U127, [u128; 1]>, Int<U127, [u128; 1]>, s);
  sweep_from_128!(native, Uint<U128>, Int<U128>, s);
  sweep_from_128!(array, Uint<U128, [u64; 2]>, Int<U128, [u64; 2]>, s);
  sweep_from_128!(array, Uint<U128, [u8; 16]>, Int<U128, [u8; 16]>, s);
  sweep_from_128!(array, Uint<U128, [u128; 2]>, Int<U128, [u128; 2]>, s);
}

#[test]
fn extract_across_widths_storages_and_sources() {
  let sources = SourceSet::build();
  check_zero_and_small_widths(&sources);
  check_medium_widths(&sources);
  check_wide_widths(&sources);
}

/// Evaluates all ten `extract_*` constructors and `to_bits`, `from_bits`, `try_from_bits` in
/// `const` items across native and array storages.
#[test]
fn const_evaluation_of_bit_fields_and_patterns() {
  const U0_AT_END: Uint<U0> = Uint::<U0>::extract_u8(0xff, 8);
  const I0_AT_END: Int<U0> = Int::<U0>::extract_i128(-1, 128);
  const U1_ONE: Uint<U1> = Uint::<U1>::extract_u8(0b1000_0000, 7);
  const I1_NEG: Int<U1> = Int::<U1>::extract_u8(0b1000_0000, 7);

  const E_U8: u7 = u7::extract_u8(0b1101_0110, 1);
  const E_U16: Uint<U9, [u8; 2]> = Uint::<U9, [u8; 2]>::extract_u16(0xabcd, 4);
  const E_U32: Uint<U13> = Uint::<U13>::extract_u32(0xdead_beef, 8);
  const E_U64: Uint<U33, [u32; 2]> = Uint::<U33, [u32; 2]>::extract_u64(0x1234_5678_9abc_def0, 16);
  const E_U128: Uint<U100, [u64; 2]> =
    Uint::<U100, [u64; 2]>::extract_u128(0xffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff, 28);

  const E_I8: i7 = i7::extract_i8(-0b0010_1010, 1);
  const E_I16: Int<U12, [u64; 1]> = Int::<U12, [u64; 1]>::extract_i16(-0x1234, 4);
  const E_I32: Int<U16> = Int::<U16>::extract_i32(-0x1234_5678, 16);
  const E_I64: Int<U64, [u64; 1]> = Int::<U64, [u64; 1]>::extract_i64(-1, 0);
  const E_I128: Int<U128> = Int::<U128>::extract_i128(i128::MIN + 7, 0);

  const I7_NEG_ONE_BITS: u8 = i7::new(-1).to_bits();
  const I7_FROM_BITS: i7 = i7::from_bits(0x7f);
  const I7_TRY_OK: Result<i7, TryNewError> = i7::try_from_bits(0x40);
  const I7_TRY_ERR: Result<i7, TryNewError> = i7::try_from_bits(0x80);
  const I0_BITS: u8 = Int::<U0, i8>::ZERO.to_bits();
  const I0_FROM_ZERO: Int<U0, i8> = Int::<U0, i8>::from_bits(0);
  const I128_MIN_BITS: u128 = Int::<U128, i128>::MIN.to_bits();
  const I128_FROM_MIN: Int<U128, i128> = Int::<U128, i128>::from_bits(1u128 << 127);

  assert_eq!(U0_AT_END, Uint::<U0>::ZERO);
  assert_eq!(I0_AT_END, Int::<U0>::ZERO);
  assert_eq!(U1_ONE.value(), 1);
  assert_eq!(I1_NEG.value(), -1);
  assert_eq!(E_U8.value(), 0b110_1011);
  assert_eq!(E_U16.to_limbs(), [0xbc, 0x00]);
  assert_eq!(E_U32.value(), 0x0dbe);
  assert_eq!(E_U64.to_limbs(), [0x5678_9abc, 0x0]);
  assert_eq!(E_U128, Uint::<U100, [u64; 2]>::MAX);
  assert_eq!(E_I8.value(), -21);
  assert_eq!(
    E_I16,
    Int::<U12, [u64; 1]>::wrapping_cast_from((-0x1234i16) >> 4)
  );
  assert_eq!(E_I32.value(), (-0x1234_5678i32 >> 16) as i16);
  assert_eq!(E_I64.to_limbs(), [u64::MAX]);
  assert_eq!(E_I128.value(), i128::MIN + 7);

  assert_eq!(I7_NEG_ONE_BITS, 0x7f);
  assert_eq!(I7_FROM_BITS, i7::new(-1));
  assert_eq!(I7_TRY_OK, Ok(i7::MIN));
  assert!(I7_TRY_ERR.is_err());
  assert_eq!(I0_BITS, 0);
  assert_eq!(I0_FROM_ZERO.value(), 0);
  assert_eq!(I128_MIN_BITS, 1u128 << 127);
  assert_eq!(I128_FROM_MIN, Int::<U128, i128>::MIN);
}

/// Generic callers over `B: BitWidth` extract through `IntegerBits` with `FieldOf<Source>` bounds.
fn extract_generic_pair<B>(word_u: u32, word_s: i32, start: u32) -> (Uint<B>, Int<B>)
where
  B: BitWidth,
  Uint<B>: FieldOf<u32>,
  Int<B>: FieldOf<i32>,
{
  (
    Uint::<B>::extract_u32(word_u, start),
    Int::<B>::extract_i32(word_s, start),
  )
}

#[test]
fn generic_bit_width_and_heap_storages() {
  let (u0, i0) = extract_generic_pair::<U0>(0xdead_beef, -0x1234_5678, 32);
  assert_eq!((u0, i0), (Uint::<U0>::ZERO, Int::<U0>::ZERO));

  let (u1, i1) = extract_generic_pair::<U1>(0x8000_0000, -1, 31);
  assert_eq!((u1.value(), i1.value()), (1, -1));

  let (u, s) = extract_generic_pair::<U7>(0xdead_beef, -0x1234_5678, 5);
  assert_eq!(u, u7::wrapping_cast_from(0xdead_beefu32 >> 5));
  assert_eq!(s, i7::wrapping_cast_from((-0x1234_5678i32) >> 5));

  let (u32_full, i32_full) = extract_generic_pair::<U32>(0xdead_beef, i32::MIN + 9, 0);
  assert_eq!(u32_full.value(), 0xdead_beef);
  assert_eq!(i32_full.value(), i32::MIN + 9);

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    check_heap_pointer::<Box<[u64; 0]>, [u64; 0], U0>();
    check_heap_pointer::<Box<[u64; 1]>, [u64; 1], U7>();
    check_heap_pointer::<Box<[u64; 2]>, [u64; 2], U100>();
    check_heap_pointer::<Box<[u64; 2]>, [u64; 2], U128>();
    check_heap_pointer::<Rc<[u64; 1]>, [u64; 1], U7>();
    check_heap_pointer::<Rc<[u64; 2]>, [u64; 2], U128>();
  }
  #[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
  {
    check_heap_pointer::<Arc<[u64; 1]>, [u64; 1], U7>();
    check_heap_pointer::<Arc<[u64; 2]>, [u64; 2], U128>();
  }
  #[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
  {
    check_heap_pointer::<TriompheArc<[u64; 1]>, [u64; 1], U7>();
    check_heap_pointer::<TriompheArc<[u64; 2]>, [u64; 2], U128>();
  }
}

#[cfg(any(
  feature = "std",
  feature = "alloc",
  all(feature = "triomphe", target_has_atomic = "ptr")
))]
#[inline(never)]
fn check_heap_pointer<P, A, B>()
where
  B: FitsBits<P> + FitsBits<A>,
  P: crate::UintRepr + crate::IntRepr + Eq + Debug,
  A: crate::InlineUintRepr + crate::InlineIntRepr + Eq + Debug,
  Uint<B, P>: crate::ArrayInteger<Array = A> + FieldOf<u128> + FieldOf<i128>,
  Int<B, P>: crate::ArrayInteger<Array = A> + FieldOf<u128> + FieldOf<i128>,
  Uint<B, A>: crate::ArrayInteger<Array = A> + FieldOf<u128> + FieldOf<i128>,
  Int<B, A>: crate::ArrayInteger<Array = A> + FieldOf<u128> + FieldOf<i128>,
{
  use crate::ArrayInteger;
  let max_start = 128 - B::U32;
  for start in [0, 1.min(max_start), max_start / 2, max_start] {
    for src in [
      0u128,
      1,
      0xdead_beef_cafe_babe_0123_4567_89ab_cdef,
      u128::MAX,
    ] {
      assert_eq!(
        Uint::<B, P>::extract_u128(src, start).into_limbs(),
        Uint::<B, A>::extract_u128(src, start).into_limbs()
      );
      assert_eq!(
        Int::<B, P>::extract_u128(src, start).into_limbs(),
        Int::<B, A>::extract_u128(src, start).into_limbs()
      );
      let signed = src.cast_signed();
      assert_eq!(
        Uint::<B, P>::extract_i128(signed, start).into_limbs(),
        Uint::<B, A>::extract_i128(signed, start).into_limbs()
      );
      assert_eq!(
        Int::<B, P>::extract_i128(signed, start).into_limbs(),
        Int::<B, A>::extract_i128(signed, start).into_limbs()
      );
    }
  }
}

/// Out-of-range `start_bit` panics with `"the bit field is outside the source"` and reports the
/// caller, including at `u32::MAX` where `u32` addition would wrap.
#[test]
fn extract_out_of_range_panics_at_caller() {
  let msg = "the bit field is outside the source".to_string();
  type U0Arr = Uint<U0>;
  type I0Nat = Int<U0, i8>;
  type U7Arr = Uint<U7, [u8; 2]>;
  type I12Arr = Int<U12, [u64; 1]>;
  type U128Nat = Uint<U128>;
  type I128Arr = Int<U128, [u64; 2]>;

  assert_eq!(U0Arr::extract_u8(0xff, 8), U0Arr::ZERO);
  assert_eq!(I0Nat::extract_i8(-1, 8), I0Nat::ZERO);
  panics_here!(U0Arr::extract_u8(0xff, 9), msg);
  panics_here!(<U0Arr as IntegerBits>::extract_u8(0xff, 9), msg);
  panics_here!(U0Arr::extract_u8(0xff, u32::MAX), msg);
  panics_here!(I0Nat::extract_i8(-1, 9), msg);
  panics_here!(<I0Nat as IntegerBits>::extract_i8(-1, u32::MAX), msg);

  panics_here!(u7::extract_u8(0, 2), msg);
  panics_here!(<u7 as IntegerBits>::extract_u8(0, 2), msg);
  panics_here!(u7::extract_u8(0, u32::MAX), msg);
  panics_here!(i7::extract_i8(-1, 2), msg);
  panics_here!(<i7 as IntegerBits>::extract_i8(-1, u32::MAX), msg);

  panics_here!(U7Arr::extract_u16(0, 10), msg);
  panics_here!(<U7Arr as IntegerBits>::extract_i16(0, 10), msg);
  panics_here!(I12Arr::extract_u32(0, 21), msg);
  panics_here!(<I12Arr as IntegerBits>::extract_i32(0, 21), msg);
  panics_here!(I12Arr::extract_u64(0, 53), msg);
  panics_here!(<I12Arr as IntegerBits>::extract_i64(0, 53), msg);
  panics_here!(U128Nat::extract_u128(0, 1), msg);
  panics_here!(<U128Nat as IntegerBits>::extract_u128(0, u32::MAX), msg);
  panics_here!(I128Arr::extract_i128(0, 1), msg);
  panics_here!(<I128Arr as IntegerBits>::extract_i128(0, u32::MAX), msg);

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    type BoxU7 = Uint<U7, Box<[u64; 1]>>;
    type RcI7 = Int<U7, Rc<[u64; 1]>>;
    panics_here!(BoxU7::extract_u8(0, 2), msg);
    panics_here!(BoxU7::extract_u8(0, u32::MAX), msg);
    panics_here!(RcI7::extract_i8(-1, 2), msg);
    panics_here!(RcI7::extract_i128(-1, 122), msg);
  }
}

/// Checks `to_bits`, `from_bits` and `try_from_bits` on `Int<$width, $int>` against the
/// `cast_unsigned().value()` and `Uint::{new, try_new}` compositions across `$patterns`.
macro_rules! check_int_bits {
  ($width:ty, $int:ident, $uint:ident, $patterns:expr) => {{
    type Signed = Int<$width, $int>;
    type Unsigned = Uint<$width, $uint>;
    let bits = Signed::BITS;
    let max_valid: u128 = match bits {
      0 => 0,
      128 => u128::MAX,
      _ => (1u128 << bits) - 1,
    };
    for &raw in $patterns {
      let pat = raw as $uint;
      if (pat as u128) <= max_valid {
        let expected = Unsigned::new(pat).cast_signed();
        let got = Signed::from_bits(pat);
        assert_eq!(got, expected, "from_bits({pat:#x}) at {bits} bits");
        assert_eq!(Signed::try_from_bits(pat), Ok(expected));
        assert_eq!(got.to_bits(), pat);
        assert_eq!(got.to_bits(), got.cast_unsigned().value());
      } else {
        assert_eq!(
          Signed::try_from_bits(pat),
          Err(Unsigned::try_new(pat).unwrap_err()),
          "try_from_bits({pat:#x}) out of range at {bits} bits"
        );
      }
    }
  }};
}

/// Round-trips `Int<B, i16>` in generic code bounded only by `B: FitsBits<i16>`.
fn generic_native_int_roundtrip<B: FitsBits<i16>>(x: Int<B, i16>) -> Int<B, i16> {
  let bits: u16 = x.to_bits();
  assert_eq!(Int::<B, i16>::try_from_bits(bits), Ok(x));
  Int::<B, i16>::from_bits(bits)
}

#[test]
fn native_int_bit_patterns_and_panics() {
  let all_u8: Vec<u128> = (0..=u8::MAX as u128).collect();
  check_int_bits!(U0, i8, u8, &all_u8);
  check_int_bits!(U1, i8, u8, &all_u8);
  check_int_bits!(U2, i8, u8, &all_u8);
  check_int_bits!(U3, i8, u8, &all_u8);
  check_int_bits!(U7, i8, u8, &all_u8);
  check_int_bits!(U8, i8, u8, &all_u8);

  let u16_patterns: Vec<u128> = if tier().is_miri() {
    bigint::with_ends(
      (0..=u16::MAX as u128).step_by(97),
      [0, 1, 2, 0x7f, 0x80, 0xff, 0x100, 0x7fff, 0x8000, 0xffff],
    )
  } else {
    (0..=u16::MAX as u128).collect()
  };
  check_int_bits!(U0, i16, u16, &u16_patterns);
  check_int_bits!(U1, i16, u16, &u16_patterns);
  check_int_bits!(U7, i16, u16, &u16_patterns);
  check_int_bits!(U8, i16, u16, &u16_patterns);
  check_int_bits!(U9, i16, u16, &u16_patterns);
  check_int_bits!(U13, i16, u16, &u16_patterns);
  check_int_bits!(U15, i16, u16, &u16_patterns);
  check_int_bits!(U16, i16, u16, &u16_patterns);

  let p32 = source_patterns(32);
  check_int_bits!(U0, i32, u32, &p32);
  check_int_bits!(U1, i32, u32, &p32);
  check_int_bits!(U7, i32, u32, &p32);
  check_int_bits!(U16, i32, u32, &p32);
  check_int_bits!(U31, i32, u32, &p32);
  check_int_bits!(U32, i32, u32, &p32);

  let p64 = source_patterns(64);
  check_int_bits!(U0, i64, u64, &p64);
  check_int_bits!(U1, i64, u64, &p64);
  check_int_bits!(U7, i64, u64, &p64);
  check_int_bits!(U32, i64, u64, &p64);
  check_int_bits!(U63, i64, u64, &p64);
  check_int_bits!(U64, i64, u64, &p64);

  let p128 = source_patterns(128);
  check_int_bits!(U0, i128, u128, &p128);
  check_int_bits!(U1, i128, u128, &p128);
  check_int_bits!(U7, i128, u128, &p128);
  check_int_bits!(U64, i128, u128, &p128);
  check_int_bits!(U65, i128, u128, &p128);
  check_int_bits!(U127, i128, u128, &p128);
  check_int_bits!(U128, i128, u128, &p128);

  assert_eq!(
    generic_native_int_roundtrip(Int::<U13, i16>::MIN),
    Int::<U13, i16>::MIN
  );
  assert_eq!(
    generic_native_int_roundtrip(Int::<U0, i16>::ZERO),
    Int::<U0, i16>::ZERO
  );

  let fit_msg = "the value does not fit in `Bits` bits".to_string();
  type I0i8 = Int<U0, i8>;
  type I1i8 = Int<U1, i8>;
  type I15i16 = Int<U15, i16>;
  type I31i32 = Int<U31, i32>;
  type I63i64 = Int<U63, i64>;
  type I127i128 = Int<U127, i128>;

  panics_here!(I0i8::from_bits(1), fit_msg);
  panics_here!(I0i8::from_bits(u8::MAX), fit_msg);
  panics_here!(I1i8::from_bits(2), fit_msg);
  panics_here!(i7::from_bits(0x80), fit_msg);
  panics_here!(i7::from_bits(0xff), fit_msg);
  panics_here!(I15i16::from_bits(0x8000), fit_msg);
  panics_here!(I31i32::from_bits(1 << 31), fit_msg);
  panics_here!(I63i64::from_bits(1 << 63), fit_msg);
  panics_here!(I127i128::from_bits(1 << 127), fit_msg);
}
