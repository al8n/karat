//! The integer literal [`n!`](crate::n): radixes and `_` separators, negative literals and spaces
//! after `-`, zero-bit and one-bit edges, the limits of every inline storage (the five native
//! storages and the arrays of the five limb types, signed and unsigned), `NonZeroUint` and
//! `NonZeroInt`, the ten native integers, context inference and `as Type`, `&'static` promotion,
//! expansion hygiene, independent `num-bigint` and `from_str_radix` oracles, wide 4096-bit and
//! 65536-bit constants, and the rejection messages and invalid inputs.

use core::num::NonZero as CoreNonZero;

use typenum::{U15, U20, U40, U48, U80, U96, U65536};

use super::*;
use crate::{
  FixedNonZero, NonZeroI1, NonZeroI7, NonZeroI24, NonZeroI256, NonZeroInt, NonZeroU1, NonZeroU7,
  NonZeroU24, NonZeroU256, NonZeroUint,
  decimal::LiteralText as HiddenLiteralText,
  i0, i1, i24, i320, i4096,
  integer::literal::{
    IntegerLiteral as HiddenIntegerLiteral, Kind, parse_array_i8, parse_array_i16, parse_array_i32,
    parse_array_i64, parse_array_i128, parse_array_u8, parse_array_u16, parse_array_u32,
    parse_array_u64, parse_array_u128, parse_native_i8, parse_native_i16, parse_native_i32,
    parse_native_i64, parse_native_i128, parse_native_u8, parse_native_u16, parse_native_u32,
    parse_native_u64, parse_native_u128, reject, split,
  },
  n, u0, u1, u24, u320,
};

/// Independent first oracle: parses a valid integer literal text through `BigInt::parse_bytes`
/// after stripping any leading `-`, radix prefix and `_` separators.
fn oracle_bigint(text: &str) -> BigInt {
  let (negative, rest) = text
    .strip_prefix('-')
    .map_or((false, text), |rest| (true, rest));
  let (radix, raw_digits) = if let Some(hex) = rest.strip_prefix("0x") {
    (16, hex)
  } else if let Some(oct) = rest.strip_prefix("0o") {
    (8, oct)
  } else if let Some(bin) = rest.strip_prefix("0b") {
    (2, bin)
  } else {
    (10, rest)
  };
  let clean: Vec<u8> = raw_digits.bytes().filter(|&b| b != b'_').collect();
  let magnitude = BigInt::parse_bytes(&clean, radix).expect("valid integer digits");
  if negative { -magnitude } else { magnitude }
}

/// Independent second oracle helper: strips the radix prefix and `_` separators from `text` so
/// `from_str_radix` can parse the digits in the prefix's radix.
fn strip_for_from_str_radix(text: &str) -> (String, u32) {
  let (sign, rest) = text
    .strip_prefix('-')
    .map_or(("", text), |rest| ("-", rest));
  let (radix, raw_digits) = if let Some(hex) = rest.strip_prefix("0x") {
    (16, hex)
  } else if let Some(oct) = rest.strip_prefix("0o") {
    (8, oct)
  } else if let Some(bin) = rest.strip_prefix("0b") {
    (2, bin)
  } else {
    (10, rest)
  };
  let digits: String = raw_digits.chars().filter(|&c| c != '_').collect();
  (format!("{sign}{digits}"), radix)
}

/// Asserts that `value` matches both [`oracle_bigint`] and `FixedInteger::from_str_radix` on
/// `text`.
fn assert_matches_oracles<T: Big + FixedInteger>(value: T, text: &str) {
  let (clean, radix) = strip_for_from_str_radix(text);
  assert_eq!(
    T::from_str_radix(&clean, radix),
    Ok(value),
    "{text} against from_str_radix"
  );
  assert_eq!(
    value.to_big(),
    oracle_bigint(text),
    "{text} against BigInt::parse_bytes"
  );
}

#[test]
fn radixes_and_underscores_match_oracles() {
  const U_CASES: [(u256, &str); 16] = [
    (n!(0), "0"),
    (n!(0_), "0_"),
    (n!(00_7), "00_7"),
    (n!(1_000), "1_000"),
    (n!(1__000_000_), "1__000_000_"),
    (n!(0x0), "0x0"),
    (n!(0x_ff), "0x_ff"),
    (n!(0xff_ff_), "0xff_ff_"),
    (n!(0xDead_Beef), "0xDead_Beef"),
    (n!(0x10f32), "0x10f32"),
    (n!(0o0), "0o0"),
    (n!(0o_77), "0o_77"),
    (n!(0o7_5_5_), "0o7_5_5_"),
    (n!(0b0), "0b0"),
    (n!(0b_1010), "0b_1010"),
    (n!(0b1111_0000__1010_), "0b1111_0000__1010_"),
  ];
  for (value, text) in U_CASES {
    assert_matches_oracles(value, text);
  }

  const NATIVE_U_CASES: [(u32, &str); 10] = [
    (n!(0 as u32), "0"),
    (n!(0_0_ as u32), "0_0_"),
    (n!(1_000 as u32), "1_000"),
    (n!(0x_ff_ff as u32), "0x_ff_ff"),
    (n!(0xAbCd_Ef01 as u32), "0xAbCd_Ef01"),
    (n!(0x10f32 as u32), "0x10f32"),
    (n!(0o_777_ as u32), "0o_777_"),
    (n!(0b_1010_0101_ as u32), "0b_1010_0101_"),
    (n!(4_294_967_295 as u32), "4_294_967_295"),
    (n!(0xffff_ffff as u32), "0xffff_ffff"),
  ];
  for (value, text) in NATIVE_U_CASES {
    let wrapped = Uint::<U32, u32>::new(value);
    assert_matches_oracles(wrapped, text);
  }

  const I_CASES: [(i256, &str); 14] = [
    (n!(0), "0"),
    (n!(-0), "-0"),
    (n!(-0_), "-0_"),
    (n!(-0x0), "-0x0"),
    (n!(-0o0), "-0o0"),
    (n!(-0b0), "-0b0"),
    (n!(-1_000), "-1_000"),
    (n!(-1__000_000_), "-1__000_000_"),
    (n!(-0x80), "-0x80"),
    (n!(-0x_ff_ff_), "-0x_ff_ff_"),
    (n!(-0xCafe_Babe), "-0xCafe_Babe"),
    (n!(-0o_77_), "-0o_77_"),
    (n!(-0b_1010), "-0b_1010"),
    (n!(-0b1000_0000_), "-0b1000_0000_"),
  ];
  for (value, text) in I_CASES {
    assert_matches_oracles(value, text);
  }
}

/// The macro writes the `-` sign itself, so spaces between `-` and the literal token do not enter
/// the text that the parser sees.
#[test]
fn sign_reads_with_or_without_a_space() {
  #[rustfmt::skip]
  const SPELLINGS: [i24; 8] = [
    n!(-1_000),
    n!(- 1_000),
    n!(-   0x03_e8),
    n!(- 0o1750),
    n!(-1_000 as i24),
    n!(- 1_000 as i24),
    n!(-   0x_03e8 as i24),
    n!(- 0b11_1110_1000 as i24),
  ];
  const _: () = {
    let mut i = 0;
    while i < SPELLINGS.len() {
      assert!(SPELLINGS[i].value() == -1000);
      i += 1;
    }
  };
  for value in SPELLINGS {
    assert_matches_oracles(value, "-1_000");
  }

  #[rustfmt::skip]
  const NEG_ZEROS: [i7; 4] = [n!(-0), n!(- 0), n!(- 0x_0 as i7), n!(-   0b0_0)];
  for zero in NEG_ZEROS {
    assert_eq!(zero, i7::ZERO);
  }
}

#[test]
fn zero_and_one_bit_edges() {
  // Zero bits (`U0`) across default `[u64; 0]`, native storages, `[u8; 0]`, `[u128; 0]`, and
  // non-empty limb arrays `[u64; 1]`: only zero (and `-0` on signed `Int<U0, ..>`) is in range.
  const U0_DEF: [u0; 5] = [n!(0), n!(0_0_), n!(0x0), n!(0o_0), n!(0b0_0)];
  const I0_DEF: [i0; 7] = [
    n!(0),
    n!(-0),
    n!(0x_0),
    n!(-0x_0),
    n!(0o0),
    n!(-0o0),
    n!(-0b_0_),
  ];
  const U0_NAT: Uint<U0, u8> = n!(0 as Uint<U0, u8>);
  const I0_NAT: Int<U0, i8> = n!(-0 as Int<U0, i8>);
  const U0_U128: Uint<U0, u128> = n!(0x0 as Uint<U0, u128>);
  const I0_I128: Int<U0, i128> = n!(-0x0 as Int<U0, i128>);
  const U0_B8: Uint<U0, [u8; 0]> = n!(0 as Uint<U0, [u8; 0]>);
  const I0_B8: Int<U0, [u8; 0]> = n!(-0 as Int<U0, [u8; 0]>);
  const U0_B128: Uint<U0, [u128; 0]> = n!(0b0 as Uint<U0, [u128; 0]>);
  const I0_B128: Int<U0, [u128; 0]> = n!(-0b0 as Int<U0, [u128; 0]>);
  const U0_LIMB1: Uint<U0, [u64; 1]> = n!(0 as Uint<U0, [u64; 1]>);
  const I0_LIMB1: Int<U0, [u64; 1]> = n!(-0 as Int<U0, [u64; 1]>);

  for v in U0_DEF {
    assert_eq!(v, u0::ZERO);
    assert_matches_oracles(v, "0");
  }
  for v in I0_DEF {
    assert_eq!(v, i0::ZERO);
    assert_matches_oracles(v, "-0");
  }
  assert_eq!(U0_NAT, Uint::<U0, u8>::ZERO);
  assert_eq!(I0_NAT, Int::<U0, i8>::ZERO);
  assert_eq!(U0_U128, Uint::<U0, u128>::ZERO);
  assert_eq!(I0_I128, Int::<U0, i128>::ZERO);
  assert_eq!(U0_B8, Uint::<U0, [u8; 0]>::ZERO);
  assert_eq!(I0_B8, Int::<U0, [u8; 0]>::ZERO);
  assert_eq!(U0_B128, Uint::<U0, [u128; 0]>::ZERO);
  assert_eq!(I0_B128, Int::<U0, [u128; 0]>::ZERO);
  assert_eq!(U0_LIMB1, Uint::<U0, [u64; 1]>::ZERO);
  assert_eq!(I0_LIMB1, Int::<U0, [u64; 1]>::ZERO);

  // One bit (`U1`): unsigned holds `{0, 1}` and signed holds `{-1, 0}` (`MIN = -1`, `MAX = 0`).
  const U1_ZERO: u1 = n!(0);
  const U1_ONE: u1 = n!(0b_1);
  const I1_ZERO: i1 = n!(0);
  const I1_NEG_ZERO: i1 = n!(-0);
  const I1_MIN: i1 = n!(-1);
  const I1_MIN_HEX: i1 = n!(-0x1 as i1);
  const NZ_U1: NonZeroU1 = n!(1);
  const NZ_I1: NonZeroI1 = n!(-1);
  const _: () = assert!(U1_ZERO.value() == 0 && U1_ONE.value() == 1);
  const _: () = assert!(I1_ZERO.value() == 0 && I1_NEG_ZERO.value() == 0 && I1_MIN.value() == -1);
  const _: () = assert!(I1_MIN_HEX.value() == -1);
  const _: () = assert!(NZ_U1.get().value() == 1 && NZ_I1.get().value() == -1);

  assert_eq!((U1_ZERO, U1_ONE), (u1::MIN, u1::MAX));
  assert_eq!((I1_MIN, I1_ZERO), (i1::MIN, i1::MAX));
  assert_eq!(NZ_U1, NonZeroU1::MIN);
  assert_eq!(NZ_U1, NonZeroU1::MAX);
  assert_eq!(NZ_I1, NonZeroI1::MIN);
  assert_eq!(NZ_I1, NonZeroI1::MAX);

  // `U1` across all five limb array storages, ensuring sign extension fills every limb.
  const I1_ARR8: Int<U1, [u8; 2]> = n!(-1);
  const I1_ARR16: Int<U1, [u16; 2]> = n!(-0x1);
  const I1_ARR32: Int<U1, [u32; 2]> = n!(-0o1);
  const I1_ARR64: Int<U1, [u64; 2]> = n!(-0b1);
  const I1_ARR128: Int<U1, [u128; 2]> = n!(-1 as Int<U1, [u128; 2]>);
  assert_eq!(I1_ARR8.to_limbs(), [u8::MAX; 2]);
  assert_eq!(I1_ARR16.to_limbs(), [u16::MAX; 2]);
  assert_eq!(I1_ARR32.to_limbs(), [u32::MAX; 2]);
  assert_eq!(I1_ARR64.to_limbs(), [u64::MAX; 2]);
  assert_eq!(I1_ARR128.to_limbs(), [u128::MAX; 2]);
  assert_eq!(I1_ARR64, Int::<U1, [u64; 2]>::MIN);
  assert_eq!(n!(0 as Int<U1, [u64; 2]>), Int::<U1, [u64; 2]>::MAX);
  assert_eq!(n!(1 as Uint<U1, [u128; 1]>), Uint::<U1, [u128; 1]>::MAX);
}

/// Checks `MIN`, `-1`, `ZERO`, `ONE` and `MAX` written as literals (both inferred and with
/// `as Type`) against inherent constants and both independent oracles.
macro_rules! check_limits {
  (unsigned $ty:ty: $max_dec:literal, $max_hex:literal) => {{
    #[inline(never)]
    fn check() {
      type T = $ty;
      const INFERRED: [T; 4] = [n!(0), n!(1), n!($max_dec), n!($max_hex)];
      const NAMED: [T; 4] = [n!(0 as T), n!(1 as T), n!($max_dec as T), n!($max_hex as T)];
      assert_eq!(INFERRED, NAMED);
      assert_eq!(INFERRED[0], T::ZERO);
      assert_eq!(INFERRED[0], T::MIN);
      assert_eq!(INFERRED[1], T::ONE);
      assert_eq!(INFERRED[2], T::MAX);
      assert_eq!(INFERRED[3], T::MAX);
      assert_matches_oracles(INFERRED[0], "0");
      assert_matches_oracles(INFERRED[1], "1");
      assert_matches_oracles(INFERRED[2], stringify!($max_dec));
      assert_matches_oracles(INFERRED[3], stringify!($max_hex));
    }
    check();
  }};
  (
    signed $ty:ty: $min_mag_dec:literal, $min_mag_hex:literal, $max_dec:literal, $max_hex:literal
  ) => {{
    #[inline(never)]
    fn check() {
      type T = $ty;
      const INFERRED: [T; 7] = [
        n!(-$min_mag_dec),
        n!(-$min_mag_hex),
        n!(-1),
        n!(0),
        n!(1),
        n!($max_dec),
        n!($max_hex),
      ];
      const NAMED: [T; 7] = [
        n!(-$min_mag_dec as T),
        n!(-$min_mag_hex as T),
        n!(-1 as T),
        n!(0 as T),
        n!(1 as T),
        n!($max_dec as T),
        n!($max_hex as T),
      ];
      assert_eq!(INFERRED, NAMED);
      assert_eq!(INFERRED[0], T::MIN);
      assert_eq!(INFERRED[1], T::MIN);
      assert_eq!(INFERRED[2], -T::ONE);
      assert_eq!(INFERRED[3], T::ZERO);
      assert_eq!(INFERRED[4], T::ONE);
      assert_eq!(INFERRED[5], T::MAX);
      assert_eq!(INFERRED[6], T::MAX);
      assert_matches_oracles(INFERRED[0], concat!("-", stringify!($min_mag_dec)));
      assert_matches_oracles(INFERRED[1], concat!("-", stringify!($min_mag_hex)));
      assert_matches_oracles(INFERRED[2], "-1");
      assert_matches_oracles(INFERRED[3], "0");
      assert_matches_oracles(INFERRED[4], "1");
      assert_matches_oracles(INFERRED[5], stringify!($max_dec));
      assert_matches_oracles(INFERRED[6], stringify!($max_hex));
    }
    check();
  }};
}

#[test]
fn limits_across_all_native_and_array_storages() {
  // All 5 unsigned and 5 signed native storages at both partial and full widths.
  check_limits!(unsigned u7: 127, 0x7f);
  check_limits!(unsigned Uint<U8, u8>: 255, 0xff);
  check_limits!(signed i7: 64, 0x40, 63, 0x3f);
  check_limits!(signed Int<U8, i8>: 128, 0x80, 127, 0x7f);

  check_limits!(unsigned Uint<U15, u16>: 32_767, 0x7fff);
  check_limits!(unsigned Uint<U16, u16>: 65_535, 0xffff);
  check_limits!(signed Int<U15, i16>: 16_384, 0x4000, 16_383, 0x3fff);
  check_limits!(signed Int<U16, i16>: 32_768, 0x8000, 32_767, 0x7fff);

  check_limits!(unsigned u24: 16_777_215, 0xff_ffff);
  check_limits!(unsigned Uint<U32, u32>: 4_294_967_295, 0xffff_ffff);
  check_limits!(signed i24: 8_388_608, 0x80_0000, 8_388_607, 0x7f_ffff);
  check_limits!(signed Int<U32, i32>: 2_147_483_648, 0x8000_0000, 2_147_483_647, 0x7fff_ffff);

  check_limits!(
    unsigned Uint<U63, u64>: 9_223_372_036_854_775_807,
    0x7fff_ffff_ffff_ffff
  );
  check_limits!(
    unsigned Uint<U64, u64>: 18_446_744_073_709_551_615,
    0xffff_ffff_ffff_ffff
  );
  check_limits!(
    signed Int<U63, i64>: 4_611_686_018_427_387_904,
    0x4000_0000_0000_0000,
    4_611_686_018_427_387_903,
    0x3fff_ffff_ffff_ffff
  );
  check_limits!(
    signed Int<U64, i64>: 9_223_372_036_854_775_808,
    0x8000_0000_0000_0000,
    9_223_372_036_854_775_807,
    0x7fff_ffff_ffff_ffff
  );

  check_limits!(
    unsigned Uint<U100, u128>: 1_267_650_600_228_229_401_496_703_205_375,
    0xf_ffff_ffff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    unsigned Uint<U128, u128>: 340_282_366_920_938_463_463_374_607_431_768_211_455,
    0xffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    signed Int<U100, i128>: 633_825_300_114_114_700_748_351_602_688,
    0x8_0000_0000_0000_0000_0000_0000,
    633_825_300_114_114_700_748_351_602_687,
    0x7_ffff_ffff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    signed Int<U128, i128>: 170_141_183_460_469_231_731_687_303_715_884_105_728,
    0x8000_0000_0000_0000_0000_0000_0000_0000,
    170_141_183_460_469_231_731_687_303_715_884_105_727,
    0x7fff_ffff_ffff_ffff_ffff_ffff_ffff_ffff
  );

  // All 5 limb array types (`[u8; N]`..`[u128; N]`) at partial and full widths.
  check_limits!(unsigned Uint<U20, [u8; 3]>: 1_048_575, 0xf_ffff);
  check_limits!(unsigned Uint<U24, [u8; 3]>: 16_777_215, 0xff_ffff);
  check_limits!(signed Int<U20, [u8; 3]>: 524_288, 0x8_0000, 524_287, 0x7_ffff);
  check_limits!(signed Int<U24, [u8; 3]>: 8_388_608, 0x80_0000, 8_388_607, 0x7f_ffff);

  check_limits!(unsigned Uint<U40, [u16; 3]>: 1_099_511_627_775, 0xff_ffff_ffff);
  check_limits!(unsigned Uint<U48, [u16; 3]>: 281_474_976_710_655, 0xffff_ffff_ffff);
  check_limits!(
    signed Int<U40, [u16; 3]>: 549_755_813_888,
    0x80_0000_0000,
    549_755_813_887,
    0x7f_ffff_ffff
  );
  check_limits!(
    signed Int<U48, [u16; 3]>: 140_737_488_355_328,
    0x8000_0000_0000,
    140_737_488_355_327,
    0x7fff_ffff_ffff
  );

  check_limits!(
    unsigned Uint<U80, [u32; 3]>: 1_208_925_819_614_629_174_706_175,
    0xffff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    unsigned Uint<U96, [u32; 3]>: 79_228_162_514_264_337_593_543_950_335,
    0xffff_ffff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    signed Int<U80, [u32; 3]>: 604_462_909_807_314_587_353_088,
    0x8000_0000_0000_0000_0000,
    604_462_909_807_314_587_353_087,
    0x7fff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    signed Int<U96, [u32; 3]>: 39_614_081_257_132_168_796_771_975_168,
    0x8000_0000_0000_0000_0000_0000,
    39_614_081_257_132_168_796_771_975_167,
    0x7fff_ffff_ffff_ffff_ffff_ffff
  );

  if tier().is_miri() {
    return;
  }

  check_limits!(
    unsigned Uint<U200, [u64; 4]>:
      1_606_938_044_258_990_275_541_962_092_341_162_602_522_202_993_782_792_835_301_375,
    0xff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    unsigned u256:
      115792089237316195423570985008687907853269984665640564039457584007913129639935,
    0xffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    signed Int<U200, [u64; 4]>:
      803_469_022_129_495_137_770_981_046_170_581_301_261_101_496_891_396_417_650_688,
    0x80_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000,
    803_469_022_129_495_137_770_981_046_170_581_301_261_101_496_891_396_417_650_687,
    0x7f_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    signed i256:
      57896044618658097711785492504343953926634992332820282019728792003956564819968,
    0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000,
    57896044618658097711785492504343953926634992332820282019728792003956564819967,
    0x7fff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff
  );

  check_limits!(
    unsigned Uint<U200, [u128; 2]>:
      1_606_938_044_258_990_275_541_962_092_341_162_602_522_202_993_782_792_835_301_375,
    0xff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    unsigned Uint<U256, [u128; 2]>:
      115792089237316195423570985008687907853269984665640564039457584007913129639935,
    0xffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    signed Int<U200, [u128; 2]>:
      803_469_022_129_495_137_770_981_046_170_581_301_261_101_496_891_396_417_650_688,
    0x80_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000,
    803_469_022_129_495_137_770_981_046_170_581_301_261_101_496_891_396_417_650_687,
    0x7f_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff
  );
  check_limits!(
    signed Int<U256, [u128; 2]>:
      57896044618658097711785492504343953926634992332820282019728792003956564819968,
    0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000,
    57896044618658097711785492504343953926634992332820282019728792003956564819967,
    0x7fff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff
  );

  // 320-bit five-limb hex limits (`u320` and `i320`).
  const U320_MAX: u320 =
    n!(0xffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff as u320);
  const I320_MIN: i320 =
    n!(-0x80000000000000000000000000000000000000000000000000000000000000000000000000000000 as i320);
  assert_eq!(U320_MAX, u320::MAX);
  assert_eq!(I320_MIN, i320::MIN);
}

#[inline(never)]
fn check_wide_4096() {
  // Full 4096-bit `MAX` and `MIN` in hex with `_` separators, evaluated at compile time through
  // `IntegerLiteral`.
  struct Max4096Hex;
  impl HiddenLiteralText for Max4096Hex {
    const TEXT: &'static str = concat!(
      "0x",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_",
      "ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff",
    );
  }
  struct Min4096Hex;
  impl HiddenLiteralText for Min4096Hex {
    const TEXT: &'static str = concat!(
      "-0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_",
      "0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000",
    );
  }
  const MAX_U4096: u4096 = <u4096 as HiddenIntegerLiteral<Max4096Hex>>::VALUE;
  const MIN_I4096: i4096 = <i4096 as HiddenIntegerLiteral<Min4096Hex>>::VALUE;
  const SAMPLE_U4096: u4096 =
    n!(0x0123_4567_89ab_cdef_fedc_ba98_7654_3210_ffff_0000_aaaa_5555_0000_0001);
  const SAMPLE_I4096: i4096 =
    n!(-123_456_789_012_345_678_901_234_567_890_123_456_789_012_345_678_901_234_567_890);
  const MINUS_ONE_I4096: i4096 = n!(-1);

  assert_eq!(MAX_U4096, u4096::MAX);
  assert_eq!(MIN_I4096, i4096::MIN);
  assert_eq!(MINUS_ONE_I4096.as_limbs(), &[u64::MAX; 64]);
  assert_matches_oracles(MAX_U4096, Max4096Hex::TEXT);
  assert_matches_oracles(MIN_I4096, Min4096Hex::TEXT);
  assert_matches_oracles(
    SAMPLE_U4096,
    "0x0123_4567_89ab_cdef_fedc_ba98_7654_3210_ffff_0000_aaaa_5555_0000_0001",
  );
  assert_matches_oracles(
    SAMPLE_I4096,
    "-123_456_789_012_345_678_901_234_567_890_123_456_789_012_345_678_901_234_567_890",
  );
}

#[inline(never)]
fn check_wide_65536() {
  const U_WIDE: Uint<U65536> =
    n!(0xffff_ffff_ffff_ffff_0123_4567_89ab_cdef_fedc_ba98_7654_3210_1111_2222_3333_4444);
  const I_WIDE: Int<U65536> =
    n!(-0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0001);
  const I_MINUS_ONE: Int<U65536> = n!(-1);

  assert_eq!(I_MINUS_ONE.as_limbs(), &[u64::MAX; 1024]);
  assert_matches_oracles(
    U_WIDE,
    "0xffff_ffff_ffff_ffff_0123_4567_89ab_cdef_fedc_ba98_7654_3210_1111_2222_3333_4444",
  );
  assert_matches_oracles(
    I_WIDE,
    "-0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0001",
  );
}

#[test]
fn wide_4096_and_65536_literals() {
  if tier().is_miri() {
    return;
  }
  check_wide_4096();
  if tier().is_full() {
    check_wide_65536();
  }
}

#[test]
fn nonzero_literals_across_all_inline_storages() {
  // All 5 native `NonZero` storages (unsigned and signed).
  const NZ_U7_MIN: NonZeroU7 = n!(1);
  const NZ_U7_MAX: NonZeroU7 = n!(0x7f as NonZeroU7);
  const NZ_I7_MIN: NonZeroI7 = n!(-0x40);
  const NZ_I7_MAX: NonZeroI7 = n!(63 as NonZeroI7);
  assert_eq!((NZ_U7_MIN, NZ_U7_MAX), (NonZeroU7::MIN, NonZeroU7::MAX));
  assert_eq!((NZ_I7_MIN, NZ_I7_MAX), (NonZeroI7::MIN, NonZeroI7::MAX));

  const NZ_U16: NonZeroUint<U16, CoreNonZero<u16>> = n!(0xff_ff);
  const NZ_I16: NonZeroInt<U16, CoreNonZero<i16>> = n!(-0x80_00);
  assert_eq!(NZ_U16, NonZeroUint::<U16, CoreNonZero<u16>>::MAX);
  assert_eq!(NZ_I16, NonZeroInt::<U16, CoreNonZero<i16>>::MIN);

  const NZ_U24: NonZeroU24 = n!(0xff_ffff);
  const NZ_I24: NonZeroI24 = n!(-0x80_0000);
  assert_eq!(NZ_U24, NonZeroU24::MAX);
  assert_eq!(NZ_I24, NonZeroI24::MIN);

  const NZ_U64: NonZeroUint<U64, CoreNonZero<u64>> = n!(0xffff_ffff_ffff_ffff);
  const NZ_I64: NonZeroInt<U64, CoreNonZero<i64>> = n!(-0x8000_0000_0000_0000);
  assert_eq!(NZ_U64, NonZeroUint::<U64, CoreNonZero<u64>>::MAX);
  assert_eq!(NZ_I64, NonZeroInt::<U64, CoreNonZero<i64>>::MIN);

  const NZ_U128: NonZeroUint<U128, CoreNonZero<u128>> =
    n!(0xffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff);
  const NZ_I128: NonZeroInt<U128, CoreNonZero<i128>> =
    n!(-0x8000_0000_0000_0000_0000_0000_0000_0000);
  assert_eq!(NZ_U128, NonZeroUint::<U128, CoreNonZero<u128>>::MAX);
  assert_eq!(NZ_I128, NonZeroInt::<U128, CoreNonZero<i128>>::MIN);

  // All 5 limb array storages (unsigned and signed).
  const NZ_ARR_U8: NonZeroUint<U20, [u8; 3]> = n!(0xf_ffff);
  const NZ_ARR_I8: NonZeroInt<U20, [u8; 3]> = n!(-0x8_0000);
  assert_eq!(NZ_ARR_U8, NonZeroUint::<U20, [u8; 3]>::MAX);
  assert_eq!(NZ_ARR_I8, NonZeroInt::<U20, [u8; 3]>::MIN);

  const NZ_ARR_U16: NonZeroUint<U40, [u16; 3]> = n!(0xff_ffff_ffff);
  const NZ_ARR_I16: NonZeroInt<U40, [u16; 3]> = n!(-0x80_0000_0000);
  assert_eq!(NZ_ARR_U16, NonZeroUint::<U40, [u16; 3]>::MAX);
  assert_eq!(NZ_ARR_I16, NonZeroInt::<U40, [u16; 3]>::MIN);

  const NZ_ARR_U32: NonZeroUint<U80, [u32; 3]> = n!(0xffff_ffff_ffff_ffff_ffff);
  const NZ_ARR_I32: NonZeroInt<U80, [u32; 3]> = n!(-0x8000_0000_0000_0000_0000);
  assert_eq!(NZ_ARR_U32, NonZeroUint::<U80, [u32; 3]>::MAX);
  assert_eq!(NZ_ARR_I32, NonZeroInt::<U80, [u32; 3]>::MIN);

  const NZ_U256: NonZeroU256 =
    n!(0xffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff);
  const NZ_I256: NonZeroI256 =
    n!(-0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000);
  assert_eq!(NZ_U256, NonZeroU256::MAX);
  assert_eq!(NZ_I256, NonZeroI256::MIN);
  assert_eq!(
    <NonZeroU256 as FixedNonZero>::from_str_radix(&"f".repeat(64), 16),
    Ok(NZ_U256)
  );
  assert_eq!(
    NZ_I256.get().to_big(),
    oracle_bigint(
      "-0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000"
    )
  );

  const NZ_ARR_U128: NonZeroUint<U256, [u128; 2]> = n!(0b_1010_0101);
  const NZ_ARR_I128: NonZeroInt<U256, [u128; 2]> = n!(-0o_777);
  assert_matches_oracles(NZ_ARR_U128.get(), "0b_1010_0101");
  assert_matches_oracles(NZ_ARR_I128.get(), "-0o_777");
}

#[test]
fn ten_native_integers_support_n() {
  const U8_LIMITS: [u8; 4] = [n!(0), n!(1), n!(0b_1010_0101), n!(255 as u8)];
  const U16_LIMITS: [u16; 3] = [n!(0), n!(0o_177_777), n!(65_535 as u16)];
  const U32_LIMITS: [u32; 3] = [n!(0), n!(0x_dead_beef), n!(0xffff_ffff as u32)];
  const U64_LIMITS: [u64; 3] = [
    n!(0),
    n!(1_000_000_000_000),
    n!(0xffff_ffff_ffff_ffff as u64),
  ];
  const U128_LIMITS: [u128; 3] = [
    n!(0),
    n!(1),
    n!(340_282_366_920_938_463_463_374_607_431_768_211_455 as u128),
  ];

  const I8_LIMITS: [i8; 5] = [n!(-128), n!(-0x80 as i8), n!(-0), n!(0), n!(127 as i8)];
  const I16_LIMITS: [i16; 4] = [n!(-32_768), n!(-0x8000 as i16), n!(-0), n!(0x7fff as i16)];
  const I32_LIMITS: [i32; 4] = [
    n!(-2_147_483_648),
    n!(-0x8000_0000 as i32),
    n!(-1),
    n!(2_147_483_647 as i32),
  ];
  const I64_LIMITS: [i64; 4] = [
    n!(-9_223_372_036_854_775_808),
    n!(-0x8000_0000_0000_0000 as i64),
    n!(0),
    n!(9_223_372_036_854_775_807 as i64),
  ];
  const I128_LIMITS: [i128; 4] = [
    n!(-170_141_183_460_469_231_731_687_303_715_884_105_728),
    n!(-0x8000_0000_0000_0000_0000_0000_0000_0000 as i128),
    n!(-0),
    n!(170_141_183_460_469_231_731_687_303_715_884_105_727 as i128),
  ];

  assert_eq!(U8_LIMITS, [0, 1, 0b1010_0101, u8::MAX]);
  assert_eq!(U16_LIMITS, [0, u16::MAX, u16::MAX]);
  assert_eq!(U32_LIMITS, [0, 0xdead_beef, u32::MAX]);
  assert_eq!(U64_LIMITS, [0, 1_000_000_000_000, u64::MAX]);
  assert_eq!(U128_LIMITS, [0, 1, u128::MAX]);
  assert_eq!(I8_LIMITS, [i8::MIN, i8::MIN, 0, 0, i8::MAX]);
  assert_eq!(I16_LIMITS, [i16::MIN, i16::MIN, 0, i16::MAX]);
  assert_eq!(I32_LIMITS, [i32::MIN, i32::MIN, -1, i32::MAX]);
  assert_eq!(I64_LIMITS, [i64::MIN, i64::MIN, 0, i64::MAX]);
  assert_eq!(I128_LIMITS, [i128::MIN, i128::MIN, 0, i128::MAX]);

  // One macro form works identically for a native integer alias and a wide integer alias.
  macro_rules! mask_low_byte {
    ($t:ty, $x:expr) => {
      $x & n!(0xff as $t)
    };
  }
  assert_eq!(mask_low_byte!(u64, 0x1234u64), 0x34u64);
  assert_eq!(mask_low_byte!(u256, n!(0x1234 as u256)), n!(0x34 as u256));
}

struct Holder {
  amount: u256,
}

const fn const_step() -> i24 {
  n!(-250)
}

const fn const_named_step() -> i24 {
  n!(-250 as i24)
}

trait Five {
  fn five() -> Self;
}

impl Five for u256 {
  /// Without `as`, the literal takes the return type `Self`.
  fn five() -> Self {
    n!(5)
  }
}

fn identity_u256(x: u256) -> u256 {
  x
}

#[test]
fn contexts_named_types_and_static_promotion() {
  // List every bare literal in a `const` too so `cargo check` evaluates each.
  const _: [u256; 14] = [
    n!(1),
    n!(2),
    n!(3),
    n!(4),
    n!(5),
    n!(6),
    n!(7),
    n!(8),
    n!(9),
    n!(10),
    n!(11),
    n!(12),
    n!(13),
    n!(14),
  ];

  const IN_CONST: u256 = n!(0x100);
  static IN_STATIC: u256 = n!(0x200);
  const STEP_A: i24 = const_step();
  const STEP_B: i24 = const_named_step();
  const _: () = assert!(STEP_A.value() == -250 && STEP_B.value() == -250);

  let typed: u256 = n!(1);
  let array: [u256; 2] = [n!(2), n!(3)];
  let arg = identity_u256(n!(4));
  let holder = Holder { amount: n!(5) };
  let tuple: (u256, u8) = (n!(6), n!(7));
  let mut vec_vals: Vec<u256> = vec![n!(8)];
  vec_vals.push(n!(9));
  let opt: Option<u256> = Some(n!(10));
  let closure = || -> u256 { n!(11) };
  let matched: u256 = match tuple.1 {
    7 => n!(12),
    _ => n!(13),
  };
  let returned = u256::five();

  // Borrow promotion to `&'static`, both with `as Type` (via `Typed` struct literal) and inferred.
  let promoted_named: &'static u256 = &n!(14 as u256);
  let promoted_inferred: &'static u256 = &n!(14);
  assert_eq!(promoted_named, promoted_inferred);

  assert_eq!(IN_CONST, u256::from(0x100u64));
  assert_eq!(IN_STATIC, u256::from(0x200u64));
  assert_eq!(typed, u256::ONE);
  assert_eq!(array, [u256::from(2u8), u256::from(3u8)]);
  assert_eq!(arg, u256::from(4u8));
  assert_eq!(holder.amount, u256::from(5u8));
  assert_eq!(tuple, (u256::from(6u8), 7u8));
  assert_eq!(vec_vals, vec![u256::from(8u8), u256::from(9u8)]);
  assert_eq!(opt, Some(u256::from(10u8)));
  assert_eq!(closure(), u256::from(11u8));
  assert_eq!(matched, u256::from(12u8));
  assert_eq!(returned, u256::from(5u8));
  assert_eq!(*promoted_named, u256::from(14u8));

  // `&Self` method operands infer directly without `as`, including mixed signed/unsigned methods.
  let base: u7 = n!(100);
  assert_eq!(base.checked_add(&n!(5)), Some(n!(105 as u7)));
  assert_eq!(base.wrapping_sub(&n!(30)), n!(70 as u7));
  assert_eq!(base.checked_add_signed(&n!(-3)), Some(n!(97 as u7)));
  let signed_base: i7 = n!(-10);
  assert_eq!(signed_base.checked_add_unsigned(&n!(15)), Some(n!(5 as i7)));

  // Beside operators, comparisons and method receivers, `as Type` gives the type.
  assert_eq!(base + n!(0b1010 as u7), n!(110 as u7));
  assert_eq!(n!(0b1010 as u7) + base, n!(110 as u7));
  assert_eq!(base - n!(20 as u7), n!(80 as u7));
  assert_eq!(n!(3 as u7) * n!(7 as u7), n!(21 as u7));
  assert_eq!(base / n!(10 as u7), n!(10 as u7));
  assert_eq!(base % n!(30 as u7), n!(10 as u7));
  assert_eq!(base & n!(0x0f as u7), n!(4 as u7));
  assert_eq!(base | n!(0x03 as u7), n!(103 as u7));
  assert_eq!(base ^ n!(0x04 as u7), n!(96 as u7));
  assert_eq!(n!(3 as u7) << 2u32, n!(12 as u7));
  assert_eq!(n!(0b1010 as u7).count_ones(), 2);
  assert!(base < n!(101 as u7) && n!(99 as u7) < base && base == n!(100 as u7));

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    type Boxed = Uint<U256, Box<[u64; 4]>>;
    let boxed: Boxed = n!(0x1234_5678 as u256).widen();
    assert_eq!(boxed.to_string(), n!(0x1234_5678 as u256).to_string());
  }
}

trait PickType {
  type Target;
}

impl PickType for [u8; 2] {
  type Target = u7;
}

/// Shadowing `str`, `core`, `concat!`, `stringify!`, `LiteralText`, `IntegerLiteral`, `Typed`,
/// `__Literal` and `__VALUE` in the caller's scope does not affect `n!`.
#[test]
fn expansion_hygiene_ignores_shadowed_names() {
  mod str {
    pub type Target = crate::u7;
    pub type Signed = crate::i24;
  }
  mod core {
    pub const MARKER: u8 = 9;
  }
  macro_rules! concat {
    ($($token:tt)*) => {
      "999"
    };
  }
  macro_rules! stringify {
    ($($token:tt)*) => {
      "999"
    };
  }
  trait LiteralText {
    fn local_text(&self) -> u8;
  }
  trait IntegerLiteral {
    fn local_val(&self) -> u8;
  }
  struct Typed {
    local_field: u8,
  }
  impl LiteralText for Typed {
    fn local_text(&self) -> u8 {
      self.local_field
    }
  }
  impl IntegerLiteral for Typed {
    fn local_val(&self) -> u8 {
      self.local_field + core::MARKER
    }
  }

  const INFERRED: str::Target = n!(0x5a);
  const NAMED: str::Target = n!(0x5a as str::Target);
  const NEG_INFERRED: str::Signed = n!(-0x1_000);
  const NEG_NAMED: str::Signed = n!(-0x1_000 as str::Signed);
  const _: () = assert!(INFERRED.value() == 0x5a && NAMED.value() == 0x5a);
  const _: () = assert!(NEG_INFERRED.value() == -0x1000 && NEG_NAMED.value() == -0x1000);

  let dummy = Typed { local_field: 1 };
  assert_eq!((dummy.local_text(), dummy.local_val()), (1, 10));
  assert_eq!((concat!(-5), stringify!(5)), ("999", "999"));
  assert_eq!(INFERRED, NAMED);
  assert_eq!(NEG_INFERRED, NEG_NAMED);
}

#[test]
fn type_and_struct_named_like_expansion_items_and_macro_forwarding() {
  {
    type __Literal = i7;
    const INFERRED: __Literal = n!(-0x40);
    const NAMED: i7 = n!(-0x40 as __Literal);
    assert_eq!(INFERRED, i7::MIN);
    assert_eq!(NAMED, i7::MIN);
  }
  {
    struct __Literal(u8);
    let local = __Literal(7);
    let value: u7 = n!(100);
    assert_eq!(local.0 + value.value(), 107);
  }
  {
    const __VALUE: usize = 2;
    const PICKED: u7 = n!(0b101_0101 as <[u8; __VALUE] as PickType>::Target);
    assert_eq!(PICKED.value(), 0b101_0101);
  }

  // Forwarding a literal fragment (including `-42` without space) and forwarding magnitude after
  // `-` from an outer macro.
  macro_rules! forward_one {
    ($lit:literal) => {
      n!($lit as i24)
    };
  }
  macro_rules! forward_neg {
    ($mag:literal) => {
      n!(-$mag as i7)
    };
  }
  const FWD_POS: i24 = forward_one!(0x12_34);
  const FWD_NEG: i24 = forward_one!(-0x12_34);
  const FWD_MIN: i7 = forward_neg!(0x40);
  assert_eq!(FWD_POS.value(), 0x1234);
  assert_eq!(FWD_NEG.value(), -0x1234);
  assert_eq!(FWD_MIN, i7::MIN);
}

#[test]
#[should_panic(expected = "the literal is not an integer")]
fn reject_not_an_integer_message() {
  reject(Kind::NotAnInteger);
}

#[test]
#[should_panic(expected = "the integer literal is negative, and the type is unsigned")]
fn reject_negative_message() {
  reject(Kind::Negative);
}

#[test]
#[should_panic(expected = "the integer literal is out of range of the type")]
fn reject_out_of_range_message() {
  reject(Kind::OutOfRange);
}

#[test]
#[should_panic(expected = "the integer literal is zero, and the type is non-zero")]
fn reject_zero_message() {
  reject(Kind::Zero);
}

#[test]
fn invalid_grammars_signs_and_out_of_range_boundaries() {
  // Compile-time checks of key rejections.
  const _: () = assert!(matches!(split(""), Err(Kind::NotAnInteger)));
  const _: () = assert!(matches!(split("-"), Err(Kind::NotAnInteger)));
  const _: () = assert!(matches!(split("_5"), Err(Kind::NotAnInteger)));
  const _: () = assert!(matches!(split("0x"), Err(Kind::NotAnInteger)));
  const _: () = assert!(matches!(split("0x_"), Err(Kind::NotAnInteger)));
  const _: () = assert!(matches!(split("0X1F"), Err(Kind::NotAnInteger)));
  const _: () = assert!(matches!(split("5u8"), Err(Kind::NotAnInteger)));
  const _: () = assert!(matches!(split("1.5"), Err(Kind::NotAnInteger)));
  const _: () = assert!(matches!(split("1e3"), Err(Kind::NotAnInteger)));
  const _: () = assert!(matches!(parse_native_u8::<U8>("-0"), Err(Kind::Negative)));
  const _: () = assert!(matches!(
    parse_array_u64::<U256, 4>("-0"),
    Err(Kind::Negative)
  ));
  const _: () = assert!(matches!(
    parse_native_i8::<U7>("0xff"),
    Err(Kind::OutOfRange)
  ));
  const _: () = assert!(matches!(
    parse_native_i8::<U8>("0xff"),
    Err(Kind::OutOfRange)
  ));

  let not_integers = [
    "", "-", "--5", "+5", "- 5", "_5", "-_5", "0x", "0x_", "-0x", "-0x___", "0o", "0o_", "0b",
    "0b_", "0X1F", "-0X1F", "0O77", "0B10", "0b102", "0o78", "0xfg", "5u8", "-5u8", "0u8",
    "0xff_u8", "0b10_i32", "1.5", "-1.5", "5.", ".5", "1e3", "1E3", "1e-3", "\"5\"", "'5'", "b'5'",
    "b\"5\"", "c\"5\"", "true", "false", " 5", "5 ",
  ];
  for bad in not_integers {
    assert_eq!(split(bad), Err(Kind::NotAnInteger), "{bad:?}");
    assert_eq!(
      parse_native_u8::<U8>(bad),
      Err(Kind::NotAnInteger),
      "{bad:?}"
    );
    assert_eq!(
      parse_native_i8::<U8>(bad),
      Err(Kind::NotAnInteger),
      "{bad:?}"
    );
    assert_eq!(
      parse_array_u64::<U256, 4>(bad),
      Err(Kind::NotAnInteger),
      "{bad:?}"
    );
    assert_eq!(
      parse_array_i64::<U256, 4>(bad),
      Err(Kind::NotAnInteger),
      "{bad:?}"
    );
  }

  // Every `-` before a valid integer (including `-0` in every radix) is `Negative` on unsigned
  // types, whatever the width or magnitude.
  for neg in ["-0", "-0_", "-0x0", "-0o_0", "-0b0_0", "-1", "-999_999_999"] {
    assert_eq!(parse_native_u8::<U0>(neg), Err(Kind::Negative), "{neg}");
    assert_eq!(parse_native_u8::<U7>(neg), Err(Kind::Negative), "{neg}");
    assert_eq!(parse_native_u16::<U16>(neg), Err(Kind::Negative), "{neg}");
    assert_eq!(parse_native_u32::<U32>(neg), Err(Kind::Negative), "{neg}");
    assert_eq!(parse_native_u64::<U64>(neg), Err(Kind::Negative), "{neg}");
    assert_eq!(parse_native_u128::<U128>(neg), Err(Kind::Negative), "{neg}");
    assert_eq!(parse_array_u64::<U0, 0>(neg), Err(Kind::Negative), "{neg}");
    assert_eq!(parse_array_u8::<U24, 3>(neg), Err(Kind::Negative), "{neg}");
    assert_eq!(parse_array_u16::<U48, 3>(neg), Err(Kind::Negative), "{neg}");
    assert_eq!(parse_array_u32::<U96, 3>(neg), Err(Kind::Negative), "{neg}");
    assert_eq!(
      parse_array_u64::<U256, 4>(neg),
      Err(Kind::Negative),
      "{neg}"
    );
    assert_eq!(
      parse_array_u128::<U256, 2>(neg),
      Err(Kind::Negative),
      "{neg}"
    );
  }

  // `OutOfRange` boundaries across `U0`, `U1`, partial and full native widths, and array storages.
  assert_eq!(parse_native_u8::<U0>("1"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i8::<U0>("1"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i8::<U0>("-1"), Err(Kind::OutOfRange));
  assert_eq!(parse_array_u64::<U0, 0>("1"), Err(Kind::OutOfRange));
  assert_eq!(parse_array_u64::<U0, 1>("1"), Err(Kind::OutOfRange));
  assert_eq!(parse_array_i64::<U0, 0>("1"), Err(Kind::OutOfRange));
  assert_eq!(parse_array_i64::<U0, 0>("-1"), Err(Kind::OutOfRange));
  assert_eq!(parse_array_i64::<U0, 1>("-1"), Err(Kind::OutOfRange));

  assert_eq!(parse_native_u8::<U1>("2"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i8::<U1>("1"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i8::<U1>("-2"), Err(Kind::OutOfRange));
  assert_eq!(parse_array_u8::<U1, 1>("2"), Err(Kind::OutOfRange));
  assert_eq!(parse_array_i8::<U1, 1>("1"), Err(Kind::OutOfRange));
  assert_eq!(parse_array_i8::<U1, 1>("-2"), Err(Kind::OutOfRange));

  assert_eq!(parse_native_u8::<U7>("128"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_u8::<U8>("256"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i8::<U7>("64"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i8::<U7>("0xff"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i8::<U7>("-65"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i8::<U8>("128"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i8::<U8>("0xff"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i8::<U8>("-129"), Err(Kind::OutOfRange));

  assert_eq!(parse_native_u16::<U16>("65_536"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i16::<U16>("32_768"), Err(Kind::OutOfRange));
  assert_eq!(parse_native_i16::<U16>("-32_769"), Err(Kind::OutOfRange));
  assert_eq!(
    parse_native_u32::<U32>("4_294_967_296"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_native_i32::<U32>("2_147_483_648"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_native_i32::<U32>("-2_147_483_649"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_native_u64::<U64>("18_446_744_073_709_551_616"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_native_i64::<U64>("9_223_372_036_854_775_808"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_native_i64::<U64>("-9_223_372_036_854_775_809"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_native_u128::<U128>("340_282_366_920_938_463_463_374_607_431_768_211_456"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_native_u128::<U128>("0x1_0000_0000_0000_0000_0000_0000_0000_0000"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_native_i128::<U128>("170_141_183_460_469_231_731_687_303_715_884_105_728"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_native_i128::<U128>("-170_141_183_460_469_231_731_687_303_715_884_105_729"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_native_i128::<U128>("-0x1_0000_0000_0000_0000_0000_0000_0000_0000"),
    Err(Kind::OutOfRange)
  );

  assert_eq!(parse_array_u8::<U20, 3>("0x10_0000"), Err(Kind::OutOfRange));
  assert_eq!(
    parse_array_u8::<U24, 3>("0x100_0000"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(parse_array_i8::<U20, 3>("0x8_0000"), Err(Kind::OutOfRange));
  assert_eq!(parse_array_i8::<U20, 3>("-524_289"), Err(Kind::OutOfRange));
  assert_eq!(
    parse_array_u16::<U40, 3>("0x100_0000_0000"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_array_i16::<U40, 3>("0x80_0000_0000"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_array_i16::<U40, 3>("-549_755_813_889"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_array_u32::<U80, 3>("0x1_0000_0000_0000_0000_0000"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_array_i32::<U80, 3>("0x8000_0000_0000_0000_0000"),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_array_u64::<U256, 4>(
      "0x1_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000"
    ),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_array_i64::<U256, 4>(
      "0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000"
    ),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_array_i64::<U256, 4>(
      "-57896044618658097711785492504343953926634992332820282019728792003956564819969"
    ),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_array_u128::<U256, 2>(
      "115792089237316195423570985008687907853269984665640564039457584007913129639936"
    ),
    Err(Kind::OutOfRange)
  );
  assert_eq!(
    parse_array_i128::<U256, 2>(
      "-0x8000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0000_0001"
    ),
    Err(Kind::OutOfRange)
  );
}
