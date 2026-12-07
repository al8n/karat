//! The mixed signed and unsigned arithmetic of `Uint` and `Int`: the checked, overflowing,
//! wrapping, saturating and strict forms of `add_signed` and `sub_signed` and `checked_signed_diff`
//! on `Uint`, and the five forms of `add_unsigned` and `sub_unsigned` on `Int`, through the
//! inherent `const fn`s and the sign traits against `i128` at every pair of 0 to 6 bits, against
//! the twenty-one methods of the native integers at 8 bits and at the five full native widths, and
//! against `num-bigint` in every storage from 0 to 4096 bits and at 65536 bits; the zero-bit,
//! one-bit, partial-width and limit edges; the panics of the strict forms; constant contexts; and
//! `UnsignedFixedInteger::Signed` beside `UnsignedBits`.

use core::any::TypeId;

use typenum::{U3, U4, U5, U6, U65536};

use super::*;
use crate::{i0, i4096, u0};

/// Checks all twenty-one mixed operations at every pair of `$bits` bits (at most 7) in `$uint` and
/// `$int`, built from `i128` by `$u_from` and `$s_from`, through the inherent `const fn`s and the
/// sign traits, which `both!` requires to agree, against `i128` arithmetic.
macro_rules! every_mixed_pair {
  ($bits:literal, $uint:ty, $int:ty, $u_from:expr, $s_from:expr) => {{
    let u_from: fn(i128) -> $uint = $u_from;
    let s_from: fn(i128) -> $int = $s_from;
    let bits: u32 = $bits;
    let (u_min, u_max) = range(bits, false);
    let (s_min, s_max) = range(bits, true);
    let u_vals: Vec<(i128, $uint)> = (u_min..=u_max).map(|u| (u, u_from(u))).collect();
    let s_vals: Vec<(i128, $int)> = (s_min..=s_max).map(|s| (s, s_from(s))).collect();

    for &(u, ref ux) in &u_vals {
      for &(u2, ref uy) in &u_vals {
        let diff = u - u2;
        let expected = (s_min <= diff && diff <= s_max).then(|| s_from(diff));
        assert_eq!(
          both!(UnsignedFixedInteger::checked_signed_diff(ux, uy)),
          expected,
          "checked_signed_diff({u}, {u2}) in {bits} bits"
        );
      }
      for &(s, ref sx) in &s_vals {
        for (exact, op, overflowing, checked, wrapping, saturating, strict_ok) in [
          (
            u + s,
            "+s",
            both!(UnsignedFixedInteger::overflowing_add_signed(ux, sx)),
            both!(UnsignedFixedInteger::checked_add_signed(ux, sx)),
            both!(UnsignedFixedInteger::wrapping_add_signed(ux, sx)),
            both!(UnsignedFixedInteger::saturating_add_signed(ux, sx)),
            true,
          ),
          (
            u - s,
            "-s",
            both!(UnsignedFixedInteger::overflowing_sub_signed(ux, sx)),
            both!(UnsignedFixedInteger::checked_sub_signed(ux, sx)),
            both!(UnsignedFixedInteger::wrapping_sub_signed(ux, sx)),
            both!(UnsignedFixedInteger::saturating_sub_signed(ux, sx)),
            false,
          ),
        ] {
          let (wrapped, out) = wrap(exact, bits, false);
          assert_eq!(
            overflowing,
            (u_from(wrapped), out),
            "{u} {op} {s} in {bits} bits"
          );
          assert_eq!(
            checked,
            (!out).then(|| u_from(wrapped)),
            "{u} {op} {s} in {bits} bits"
          );
          assert_eq!(wrapping, u_from(wrapped), "{u} {op} {s} in {bits} bits");
          assert_eq!(
            saturating,
            u_from(exact.clamp(u_min, u_max)),
            "{u} {op} {s} in {bits} bits"
          );
          if !out {
            let strict = if strict_ok {
              both!(UnsignedFixedInteger::strict_add_signed(ux, sx))
            } else {
              both!(UnsignedFixedInteger::strict_sub_signed(ux, sx))
            };
            assert_eq!(strict, u_from(wrapped), "{u} {op} {s} in {bits} bits");
          }
        }

        for (exact, op, overflowing, checked, wrapping, saturating, is_add) in [
          (
            s + u,
            "+u",
            both!(SignedFixedInteger::overflowing_add_unsigned(sx, ux)),
            both!(SignedFixedInteger::checked_add_unsigned(sx, ux)),
            both!(SignedFixedInteger::wrapping_add_unsigned(sx, ux)),
            both!(SignedFixedInteger::saturating_add_unsigned(sx, ux)),
            true,
          ),
          (
            s - u,
            "-u",
            both!(SignedFixedInteger::overflowing_sub_unsigned(sx, ux)),
            both!(SignedFixedInteger::checked_sub_unsigned(sx, ux)),
            both!(SignedFixedInteger::wrapping_sub_unsigned(sx, ux)),
            both!(SignedFixedInteger::saturating_sub_unsigned(sx, ux)),
            false,
          ),
        ] {
          let (wrapped, out) = wrap(exact, bits, true);
          assert_eq!(
            overflowing,
            (s_from(wrapped), out),
            "{s} {op} {u} in {bits} bits"
          );
          assert_eq!(
            checked,
            (!out).then(|| s_from(wrapped)),
            "{s} {op} {u} in {bits} bits"
          );
          assert_eq!(wrapping, s_from(wrapped), "{s} {op} {u} in {bits} bits");
          assert_eq!(
            saturating,
            s_from(exact.clamp(s_min, s_max)),
            "{s} {op} {u} in {bits} bits"
          );
          if !out {
            let strict = if is_add {
              both!(SignedFixedInteger::strict_add_unsigned(sx, ux))
            } else {
              both!(SignedFixedInteger::strict_sub_unsigned(sx, ux))
            };
            assert_eq!(strict, s_from(wrapped), "{s} {op} {u} in {bits} bits");
          }
        }
      }
    }
  }};
  (native $width:ty, $bits:literal, $u_prim:ident, $i_prim:ident) => {{
    #[inline(never)]
    fn run() {
      every_mixed_pair!(
        $bits,
        Uint<$width, $u_prim>,
        Int<$width, $i_prim>,
        |v| Uint::<$width, $u_prim>::new(v as $u_prim),
        |v| Int::<$width, $i_prim>::new(v as $i_prim)
      );
    }
    run();
  }};
  (array $width:ty, $bits:literal, [$limb:ident; $n:literal]) => {{
    #[inline(never)]
    fn run() {
      every_mixed_pair!(
        $bits,
        Uint<$width, [$limb; $n]>,
        Int<$width, [$limb; $n]>,
        |v| Uint::<$width, [$limb; $n]>::checked_from_limbs(limbs_of(v)).expect("in range"),
        |v| Int::<$width, [$limb; $n]>::checked_from_limbs(limbs_of(v)).expect("in range")
      );
    }
    run();
  }};
}

/// Every pair of 0 to 6 bits, or 0 to 3 bits under Miri, in native integers and limb arrays, empty
/// and spare-limb arrays included: all twenty-one operations agree between the inherent `const fn`s
/// and the sign traits, and match `i128` arithmetic.
#[test]
fn every_mixed_pair_at_small_widths() {
  every_mixed_pair!(native U0, 0, u8, i8);
  every_mixed_pair!(native U0, 0, u64, i64);
  every_mixed_pair!(native U0, 0, u128, i128);
  every_mixed_pair!(array U0, 0, [u8; 0]);
  every_mixed_pair!(array U0, 0, [u64; 0]);
  every_mixed_pair!(array U0, 0, [u8; 1]);
  every_mixed_pair!(array U0, 0, [u64; 1]);
  every_mixed_pair!(array U0, 0, [u8; 2]);

  every_mixed_pair!(native U1, 1, u8, i8);
  every_mixed_pair!(native U1, 1, u64, i64);
  every_mixed_pair!(native U1, 1, u128, i128);
  every_mixed_pair!(array U1, 1, [u8; 1]);
  every_mixed_pair!(array U1, 1, [u64; 1]);
  every_mixed_pair!(array U1, 1, [u128; 1]);
  every_mixed_pair!(array U1, 1, [u8; 2]);

  every_mixed_pair!(native U2, 2, u8, i8);
  every_mixed_pair!(array U2, 2, [u8; 1]);
  every_mixed_pair!(array U2, 2, [u64; 1]);

  every_mixed_pair!(native U3, 3, u8, i8);
  every_mixed_pair!(array U3, 3, [u8; 1]);
  every_mixed_pair!(array U3, 3, [u64; 1]);

  if !tier().is_miri() {
    every_mixed_pair!(native U4, 4, u8, i8);
    every_mixed_pair!(array U4, 4, [u8; 1]);
    every_mixed_pair!(array U4, 4, [u64; 1]);

    every_mixed_pair!(native U5, 5, u8, i8);
    every_mixed_pair!(array U5, 5, [u8; 1]);
    every_mixed_pair!(array U5, 5, [u64; 1]);

    every_mixed_pair!(native U6, 6, u8, i8);
    every_mixed_pair!(native U6, 6, u128, i128);
    every_mixed_pair!(array U6, 6, [u8; 1]);
    every_mixed_pair!(array U6, 6, [u64; 1]);
  }
}

/// What the twenty mixed addition and subtraction methods of `u8` and `i8` give for one `(u8, i8)`
/// pair, computed once from `std` and shared across the storages checked at 8 bits.
#[derive(Clone, Copy)]
struct StdMixedByte {
  u: u8,
  s: i8,
  u_add_checked: Option<u8>,
  u_add_overflowing: (u8, bool),
  u_add_wrapping: u8,
  u_add_saturating: u8,
  u_sub_checked: Option<u8>,
  u_sub_overflowing: (u8, bool),
  u_sub_wrapping: u8,
  u_sub_saturating: u8,
  s_add_checked: Option<i8>,
  s_add_overflowing: (i8, bool),
  s_add_wrapping: i8,
  s_add_saturating: i8,
  s_sub_checked: Option<i8>,
  s_sub_overflowing: (i8, bool),
  s_sub_wrapping: i8,
  s_sub_saturating: i8,
}

impl StdMixedByte {
  fn of(u: u8, s: i8) -> Self {
    let u_add_checked = u.checked_add_signed(s);
    if let Some(expected) = u_add_checked {
      assert_eq!(u.strict_add_signed(s), expected);
    }
    let u_sub_checked = u.checked_sub_signed(s);
    if let Some(expected) = u_sub_checked {
      assert_eq!(u.strict_sub_signed(s), expected);
    }
    let s_add_checked = s.checked_add_unsigned(u);
    if let Some(expected) = s_add_checked {
      assert_eq!(s.strict_add_unsigned(u), expected);
    }
    let s_sub_checked = s.checked_sub_unsigned(u);
    if let Some(expected) = s_sub_checked {
      assert_eq!(s.strict_sub_unsigned(u), expected);
    }
    Self {
      u,
      s,
      u_add_checked,
      u_add_overflowing: u.overflowing_add_signed(s),
      u_add_wrapping: u.wrapping_add_signed(s),
      u_add_saturating: u.saturating_add_signed(s),
      u_sub_checked,
      u_sub_overflowing: u.overflowing_sub_signed(s),
      u_sub_wrapping: u.wrapping_sub_signed(s),
      u_sub_saturating: u.saturating_sub_signed(s),
      s_add_checked,
      s_add_overflowing: s.overflowing_add_unsigned(u),
      s_add_wrapping: s.wrapping_add_unsigned(u),
      s_add_saturating: s.saturating_add_unsigned(u),
      s_sub_checked,
      s_sub_overflowing: s.overflowing_sub_unsigned(u),
      s_sub_wrapping: s.wrapping_sub_unsigned(u),
      s_sub_saturating: s.saturating_sub_unsigned(u),
    }
  }
}

/// Checks `$uint` and `$int` of 8 bits against the shared `std` byte tables `$mixed` and `$diffs`,
/// through both the inherent `const fn`s and the sign traits.
macro_rules! check_8bit_storage {
  ($uint:ty, $int:ty, $u_from:expr, $s_from:expr, $mixed:expr, $diffs:expr) => {{
    #[inline(never)]
    fn run(mixed: &[StdMixedByte], diffs: &[(u8, u8, Option<i8>)]) {
      let u_from: fn(u8) -> $uint = $u_from;
      let s_from: fn(i8) -> $int = $s_from;
      for &(u1, u2, expected) in diffs {
        let (x, y) = (u_from(u1), u_from(u2));
        assert_eq!(
          both!(UnsignedFixedInteger::checked_signed_diff(&x, &y)),
          expected.map(s_from),
          "checked_signed_diff({u1}, {u2})"
        );
      }
      for row in mixed {
        let (ux, sx) = (u_from(row.u), s_from(row.s));
        assert_eq!(
          both!(UnsignedFixedInteger::checked_add_signed(&ux, &sx)),
          row.u_add_checked.map(u_from)
        );
        assert_eq!(
          both!(UnsignedFixedInteger::overflowing_add_signed(&ux, &sx)),
          (u_from(row.u_add_overflowing.0), row.u_add_overflowing.1)
        );
        assert_eq!(
          both!(UnsignedFixedInteger::wrapping_add_signed(&ux, &sx)),
          u_from(row.u_add_wrapping)
        );
        assert_eq!(
          both!(UnsignedFixedInteger::saturating_add_signed(&ux, &sx)),
          u_from(row.u_add_saturating)
        );
        if let Some(sum) = row.u_add_checked {
          assert_eq!(
            both!(UnsignedFixedInteger::strict_add_signed(&ux, &sx)),
            u_from(sum)
          );
        }

        assert_eq!(
          both!(UnsignedFixedInteger::checked_sub_signed(&ux, &sx)),
          row.u_sub_checked.map(u_from)
        );
        assert_eq!(
          both!(UnsignedFixedInteger::overflowing_sub_signed(&ux, &sx)),
          (u_from(row.u_sub_overflowing.0), row.u_sub_overflowing.1)
        );
        assert_eq!(
          both!(UnsignedFixedInteger::wrapping_sub_signed(&ux, &sx)),
          u_from(row.u_sub_wrapping)
        );
        assert_eq!(
          both!(UnsignedFixedInteger::saturating_sub_signed(&ux, &sx)),
          u_from(row.u_sub_saturating)
        );
        if let Some(diff) = row.u_sub_checked {
          assert_eq!(
            both!(UnsignedFixedInteger::strict_sub_signed(&ux, &sx)),
            u_from(diff)
          );
        }

        assert_eq!(
          both!(SignedFixedInteger::checked_add_unsigned(&sx, &ux)),
          row.s_add_checked.map(s_from)
        );
        assert_eq!(
          both!(SignedFixedInteger::overflowing_add_unsigned(&sx, &ux)),
          (s_from(row.s_add_overflowing.0), row.s_add_overflowing.1)
        );
        assert_eq!(
          both!(SignedFixedInteger::wrapping_add_unsigned(&sx, &ux)),
          s_from(row.s_add_wrapping)
        );
        assert_eq!(
          both!(SignedFixedInteger::saturating_add_unsigned(&sx, &ux)),
          s_from(row.s_add_saturating)
        );
        if let Some(sum) = row.s_add_checked {
          assert_eq!(
            both!(SignedFixedInteger::strict_add_unsigned(&sx, &ux)),
            s_from(sum)
          );
        }

        assert_eq!(
          both!(SignedFixedInteger::checked_sub_unsigned(&sx, &ux)),
          row.s_sub_checked.map(s_from)
        );
        assert_eq!(
          both!(SignedFixedInteger::overflowing_sub_unsigned(&sx, &ux)),
          (s_from(row.s_sub_overflowing.0), row.s_sub_overflowing.1)
        );
        assert_eq!(
          both!(SignedFixedInteger::wrapping_sub_unsigned(&sx, &ux)),
          s_from(row.s_sub_wrapping)
        );
        assert_eq!(
          both!(SignedFixedInteger::saturating_sub_unsigned(&sx, &ux)),
          s_from(row.s_sub_saturating)
        );
        if let Some(diff) = row.s_sub_checked {
          assert_eq!(
            both!(SignedFixedInteger::strict_sub_unsigned(&sx, &ux)),
            s_from(diff)
          );
        }
      }
    }
    run($mixed, $diffs);
  }};
}

/// At 8 bits, every `(u8, i8)` and `(u8, u8)` pair in an optimized build, and a stride with every
/// pair of the ends in unoptimized builds and under Miri, matches `std`'s twenty-one methods across
/// exact and wider native integers and limb arrays.
#[test]
fn eight_bit_mixed_arithmetic_matches_std() {
  let step = match tier() {
    Tier::Full => 1,
    Tier::Debug => 29,
    Tier::Miri => 509,
  };
  let u_ends = [0u8, 1, 2, 126, 127, 128, 129, 254, 255];
  let s_ends = [-128i8, -127, -2, -1, 0, 1, 2, 126, 127];

  let mut mixed_pairs: Vec<(u8, i8)> = (0usize..65_536)
    .step_by(step)
    .map(|pair| ((pair / 256) as u8, (pair % 256) as u8 as i8))
    .collect();
  for &u in &u_ends {
    for &s in &s_ends {
      mixed_pairs.push((u, s));
    }
  }
  mixed_pairs.sort_unstable();
  mixed_pairs.dedup();
  let mixed: Vec<StdMixedByte> = mixed_pairs
    .into_iter()
    .map(|(u, s)| StdMixedByte::of(u, s))
    .collect();

  let mut diff_pairs: Vec<(u8, u8)> = (0usize..65_536)
    .step_by(step)
    .map(|pair| ((pair / 256) as u8, (pair % 256) as u8))
    .collect();
  for &u1 in &u_ends {
    for &u2 in &u_ends {
      diff_pairs.push((u1, u2));
    }
  }
  diff_pairs.sort_unstable();
  diff_pairs.dedup();
  let diffs: Vec<(u8, u8, Option<i8>)> = diff_pairs
    .into_iter()
    .map(|(u1, u2)| (u1, u2, u1.checked_signed_diff(u2)))
    .collect();

  check_8bit_storage!(
    Uint<U8, u8>,
    Int<U8, i8>,
    Uint::<U8, u8>::new,
    Int::<U8, i8>::new,
    &mixed,
    &diffs
  );
  check_8bit_storage!(
    Uint<U8, [u8; 1]>,
    Int<U8, [u8; 1]>,
    |u| Uint::<U8, [u8; 1]>::from_limbs([u]),
    |s| Int::<U8, [u8; 1]>::from_limbs([s as u8]),
    &mixed,
    &diffs
  );
  if !tier().is_miri() {
    check_8bit_storage!(
      Uint<U8, u16>,
      Int<U8, i16>,
      |u| Uint::<U8, u16>::new(u16::from(u)),
      |s| Int::<U8, i16>::new(i16::from(s)),
      &mixed,
      &diffs
    );
    check_8bit_storage!(
      Uint<U8, [u64; 1]>,
      Int<U8, [u64; 1]>,
      |u| Uint::<U8, [u64; 1]>::checked_from_limbs([u64::from(u)]).expect("8 bits"),
      |s| Int::<U8, [u64; 1]>::checked_from_limbs([s as i64 as u64]).expect("8 bits"),
      &mixed,
      &diffs
    );
    check_8bit_storage!(
      Uint<U8, [u8; 2]>,
      Int<U8, [u8; 2]>,
      |u| Uint::<U8, [u8; 2]>::checked_from_limbs([u, 0]).expect("8 bits"),
      |s| {
        let sign = if s < 0 { u8::MAX } else { 0 };
        Int::<U8, [u8; 2]>::checked_from_limbs([s as u8, sign]).expect("8 bits")
      },
      &mixed,
      &diffs
    );
  }
}

/// Checks `Uint<$width, $u_prim>` and `Int<$width, $i_prim>` at their full native width against
/// `std`'s twenty-one mixed methods on `$u_prim` and `$i_prim`, through `both!`.
macro_rules! check_full_native_against_std {
  ($width:ty, $bits:literal, $u_prim:ident, $i_prim:ident) => {{
    #[inline(never)]
    fn run() {
      type U = Uint<$width, $u_prim>;
      type I = Int<$width, $i_prim>;
      let half = ($i_prim::MAX as $u_prim) + 1;
      let mut u_samples: Vec<$u_prim> = big_samples($bits, false, 16)
        .iter()
        .map(|v| $u_prim::try_from(v).expect("in range"))
        .collect();
      u_samples.extend([
        0,
        1,
        2,
        half - 1,
        half,
        half + 1,
        $u_prim::MAX - 1,
        $u_prim::MAX,
      ]);
      u_samples.sort_unstable();
      u_samples.dedup();

      let mut s_samples: Vec<$i_prim> = big_samples($bits, true, 16)
        .iter()
        .map(|v| $i_prim::try_from(v).expect("in range"))
        .collect();
      s_samples.extend([
        $i_prim::MIN,
        $i_prim::MIN + 1,
        -2,
        -1,
        0,
        1,
        2,
        $i_prim::MAX - 1,
        $i_prim::MAX,
      ]);
      s_samples.sort_unstable();
      s_samples.dedup();

      for &u in &u_samples {
        let ux = U::new(u);
        for &u2 in &u_samples {
          let uy = U::new(u2);
          assert_eq!(
            both!(UnsignedFixedInteger::checked_signed_diff(&ux, &uy)),
            u.checked_signed_diff(u2).map(I::new)
          );
        }
        for &s in &s_samples {
          let sx = I::new(s);
          let add_checked = u.checked_add_signed(s).map(U::new);
          assert_eq!(
            both!(UnsignedFixedInteger::checked_add_signed(&ux, &sx)),
            add_checked
          );
          let (sum, flag) = u.overflowing_add_signed(s);
          assert_eq!(
            both!(UnsignedFixedInteger::overflowing_add_signed(&ux, &sx)),
            (U::new(sum), flag)
          );
          assert_eq!(
            both!(UnsignedFixedInteger::wrapping_add_signed(&ux, &sx)),
            U::new(u.wrapping_add_signed(s))
          );
          assert_eq!(
            both!(UnsignedFixedInteger::saturating_add_signed(&ux, &sx)),
            U::new(u.saturating_add_signed(s))
          );
          if add_checked.is_some() {
            assert_eq!(
              both!(UnsignedFixedInteger::strict_add_signed(&ux, &sx)),
              U::new(u.strict_add_signed(s))
            );
          }

          let sub_checked = u.checked_sub_signed(s).map(U::new);
          assert_eq!(
            both!(UnsignedFixedInteger::checked_sub_signed(&ux, &sx)),
            sub_checked
          );
          let (diff, flag) = u.overflowing_sub_signed(s);
          assert_eq!(
            both!(UnsignedFixedInteger::overflowing_sub_signed(&ux, &sx)),
            (U::new(diff), flag)
          );
          assert_eq!(
            both!(UnsignedFixedInteger::wrapping_sub_signed(&ux, &sx)),
            U::new(u.wrapping_sub_signed(s))
          );
          assert_eq!(
            both!(UnsignedFixedInteger::saturating_sub_signed(&ux, &sx)),
            U::new(u.saturating_sub_signed(s))
          );
          if sub_checked.is_some() {
            assert_eq!(
              both!(UnsignedFixedInteger::strict_sub_signed(&ux, &sx)),
              U::new(u.strict_sub_signed(s))
            );
          }

          let s_add = s.checked_add_unsigned(u).map(I::new);
          assert_eq!(
            both!(SignedFixedInteger::checked_add_unsigned(&sx, &ux)),
            s_add
          );
          let (sum, flag) = s.overflowing_add_unsigned(u);
          assert_eq!(
            both!(SignedFixedInteger::overflowing_add_unsigned(&sx, &ux)),
            (I::new(sum), flag)
          );
          assert_eq!(
            both!(SignedFixedInteger::wrapping_add_unsigned(&sx, &ux)),
            I::new(s.wrapping_add_unsigned(u))
          );
          assert_eq!(
            both!(SignedFixedInteger::saturating_add_unsigned(&sx, &ux)),
            I::new(s.saturating_add_unsigned(u))
          );
          if s_add.is_some() {
            assert_eq!(
              both!(SignedFixedInteger::strict_add_unsigned(&sx, &ux)),
              I::new(s.strict_add_unsigned(u))
            );
          }

          let s_sub = s.checked_sub_unsigned(u).map(I::new);
          assert_eq!(
            both!(SignedFixedInteger::checked_sub_unsigned(&sx, &ux)),
            s_sub
          );
          let (diff, flag) = s.overflowing_sub_unsigned(u);
          assert_eq!(
            both!(SignedFixedInteger::overflowing_sub_unsigned(&sx, &ux)),
            (I::new(diff), flag)
          );
          assert_eq!(
            both!(SignedFixedInteger::wrapping_sub_unsigned(&sx, &ux)),
            I::new(s.wrapping_sub_unsigned(u))
          );
          assert_eq!(
            both!(SignedFixedInteger::saturating_sub_unsigned(&sx, &ux)),
            I::new(s.saturating_sub_unsigned(u))
          );
          if s_sub.is_some() {
            assert_eq!(
              both!(SignedFixedInteger::strict_sub_unsigned(&sx, &ux)),
              I::new(s.strict_sub_unsigned(u))
            );
          }
        }
      }
    }
    run();
  }};
}

/// At all five full native widths (`u8`/`i8` to `u128`/`i128`), all twenty-one mixed methods agree
/// with `std` on the limits, the sign boundary `2^(Bits - 1)` and its neighbors, and random values.
#[test]
fn full_native_widths_match_std() {
  check_full_native_against_std!(U8, 8, u8, i8);
  check_full_native_against_std!(U16, 16, u16, i16);
  check_full_native_against_std!(U32, 32, u32, i32);
  check_full_native_against_std!(U64, 64, u64, i64);
  check_full_native_against_std!(U128, 128, u128, i128);
}

/// Samples of `bits` bits for `num-bigint` mixed checks: [`big_samples`] plus the sign boundary
/// `2^(bits - 1)` and its neighbors, and limb-boundary powers of two that fit in the range.
fn mixed_big_samples(bits: u32, signed: bool, count: usize) -> Vec<BigInt> {
  let (min, max) = (bigint::min(bits, signed), bigint::max(bits, signed));
  let mut values = big_samples(bits, signed, count);
  if bits > 0 {
    let one = BigInt::from(1u8);
    let half = &one << (bits - 1);
    values.extend([&half - 1u8, half.clone(), &half + 1u8]);
    if signed {
      values.extend([-(&half - 1u8), -&half]);
    }
    for shift in [8u32, 16, 32, 63, 64, 65, 127, 128, 129, 255] {
      if shift < bits {
        let p = &one << shift;
        values.extend([&p - 1u8, p.clone(), &p + 1u8]);
        if signed {
          values.extend([-(&p - 1u8), -&p, -(&p + 1u8)]);
        }
      }
    }
  }
  values.retain(|value| min <= *value && *value <= max);
  values.sort_unstable();
  values.dedup();
  values
}

/// Checks the eleven mixed methods of `U` (`UnsignedFixedInteger`) against `num-bigint`, at every
/// pair of `unsigned` and `signed` and every pair of `unsigned` for `checked_signed_diff`.
#[inline(never)]
fn check_unsigned_mixed_big<U>(bits: u32, unsigned: &[BigInt], signed: &[BigInt])
where
  U: Big + UnsignedFixedInteger,
  U::Signed: Big,
{
  let (u_min, u_max) = (bigint::min(bits, false), bigint::max(bits, false));
  let (s_min, s_max) = (bigint::min(bits, true), bigint::max(bits, true));
  let u_values: Vec<U> = unsigned.iter().map(U::from_big).collect();
  let s_values: Vec<U::Signed> = signed.iter().map(U::Signed::from_big).collect();

  for (a, ux) in unsigned.iter().zip(&u_values) {
    for (b, uy) in unsigned.iter().zip(&u_values) {
      let diff = a - b;
      let fits = s_min <= diff && diff <= s_max;
      assert_eq!(
        ux.checked_signed_diff(uy).map(U::Signed::to_big),
        fits.then(|| diff.clone()),
        "checked_signed_diff({a}, {b}) in {bits} bits"
      );
    }
    for (b, sx) in signed.iter().zip(&s_values) {
      for (exact, op, (val, flag), checked, wrapping, saturating, is_add) in [
        (
          a + b,
          "+s",
          ux.overflowing_add_signed(sx),
          ux.checked_add_signed(sx),
          ux.wrapping_add_signed(sx),
          ux.saturating_add_signed(sx),
          true,
        ),
        (
          a - b,
          "-s",
          ux.overflowing_sub_signed(sx),
          ux.checked_sub_signed(sx),
          ux.wrapping_sub_signed(sx),
          ux.saturating_sub_signed(sx),
          false,
        ),
      ] {
        let wrapped = bigint::wrap(&exact, bits, &u_min);
        let out = exact < u_min || u_max < exact;
        assert_eq!(
          (val.to_big(), flag),
          (wrapped.clone(), out),
          "{a} {op} {b} in {bits} bits"
        );
        assert_eq!(
          checked.map(U::to_big),
          (!out).then(|| wrapped.clone()),
          "{a} {op} {b} in {bits} bits"
        );
        assert_eq!(wrapping.to_big(), wrapped, "{a} {op} {b} in {bits} bits");
        assert_eq!(
          saturating.to_big(),
          exact.clamp(u_min.clone(), u_max.clone()),
          "{a} {op} {b} in {bits} bits"
        );
        if !out {
          let strict = if is_add {
            ux.strict_add_signed(sx)
          } else {
            ux.strict_sub_signed(sx)
          };
          assert_eq!(strict.to_big(), wrapped, "{a} {op} {b} in {bits} bits");
        }
      }
    }
  }
}

/// Checks the ten mixed methods of `I` (`SignedFixedInteger`) against `num-bigint`, at every pair
/// of `signed` and `unsigned`.
#[inline(never)]
fn check_signed_mixed_big<I>(bits: u32, signed: &[BigInt], unsigned: &[BigInt])
where
  I: Big + SignedFixedInteger,
  I::Unsigned: Big,
{
  let (s_min, s_max) = (bigint::min(bits, true), bigint::max(bits, true));
  let s_values: Vec<I> = signed.iter().map(I::from_big).collect();
  let u_values: Vec<I::Unsigned> = unsigned.iter().map(I::Unsigned::from_big).collect();

  for (a, sx) in signed.iter().zip(&s_values) {
    for (b, ux) in unsigned.iter().zip(&u_values) {
      for (exact, op, (val, flag), checked, wrapping, saturating, is_add) in [
        (
          a + b,
          "+u",
          sx.overflowing_add_unsigned(ux),
          sx.checked_add_unsigned(ux),
          sx.wrapping_add_unsigned(ux),
          sx.saturating_add_unsigned(ux),
          true,
        ),
        (
          a - b,
          "-u",
          sx.overflowing_sub_unsigned(ux),
          sx.checked_sub_unsigned(ux),
          sx.wrapping_sub_unsigned(ux),
          sx.saturating_sub_unsigned(ux),
          false,
        ),
      ] {
        let wrapped = bigint::wrap(&exact, bits, &s_min);
        let out = exact < s_min || s_max < exact;
        assert_eq!(
          (val.to_big(), flag),
          (wrapped.clone(), out),
          "{a} {op} {b} in {bits} bits"
        );
        assert_eq!(
          checked.map(I::to_big),
          (!out).then(|| wrapped.clone()),
          "{a} {op} {b} in {bits} bits"
        );
        assert_eq!(wrapping.to_big(), wrapped, "{a} {op} {b} in {bits} bits");
        assert_eq!(
          saturating.to_big(),
          exact.clamp(s_min.clone(), s_max.clone()),
          "{a} {op} {b} in {bits} bits"
        );
        if !out {
          let strict = if is_add {
            sx.strict_add_unsigned(ux)
          } else {
            sx.strict_sub_unsigned(ux)
          };
          assert_eq!(strict.to_big(), wrapped, "{a} {op} {b} in {bits} bits");
        }
      }
    }
  }
}

/// Checks that the inherent `const fn`s and the sign trait methods of `$uint` and `$int` agree at
/// every pair of `$unsigned` and `$signed`, in an `#[inline(never)]` frame of their own.
macro_rules! check_mixed_paths {
  ($uint:ty, $int:ty, $unsigned:expr, $signed:expr) => {{
    #[inline(never)]
    fn run(unsigned: &[BigInt], signed: &[BigInt]) {
      let u_vals: Vec<$uint> = unsigned.iter().map(<$uint>::from_big).collect();
      let s_vals: Vec<$int> = signed.iter().map(<$int>::from_big).collect();
      for ux in &u_vals {
        for uy in &u_vals {
          both!(UnsignedFixedInteger::checked_signed_diff(ux, uy));
        }
        for sx in &s_vals {
          let add = both!(UnsignedFixedInteger::checked_add_signed(ux, sx));
          both!(UnsignedFixedInteger::overflowing_add_signed(ux, sx));
          both!(UnsignedFixedInteger::wrapping_add_signed(ux, sx));
          both!(UnsignedFixedInteger::saturating_add_signed(ux, sx));
          if add.is_some() {
            both!(UnsignedFixedInteger::strict_add_signed(ux, sx));
          }

          let sub = both!(UnsignedFixedInteger::checked_sub_signed(ux, sx));
          both!(UnsignedFixedInteger::overflowing_sub_signed(ux, sx));
          both!(UnsignedFixedInteger::wrapping_sub_signed(ux, sx));
          both!(UnsignedFixedInteger::saturating_sub_signed(ux, sx));
          if sub.is_some() {
            both!(UnsignedFixedInteger::strict_sub_signed(ux, sx));
          }

          let s_add = both!(SignedFixedInteger::checked_add_unsigned(sx, ux));
          both!(SignedFixedInteger::overflowing_add_unsigned(sx, ux));
          both!(SignedFixedInteger::wrapping_add_unsigned(sx, ux));
          both!(SignedFixedInteger::saturating_add_unsigned(sx, ux));
          if s_add.is_some() {
            both!(SignedFixedInteger::strict_add_unsigned(sx, ux));
          }

          let s_sub = both!(SignedFixedInteger::checked_sub_unsigned(sx, ux));
          both!(SignedFixedInteger::overflowing_sub_unsigned(sx, ux));
          both!(SignedFixedInteger::wrapping_sub_unsigned(sx, ux));
          both!(SignedFixedInteger::saturating_sub_unsigned(sx, ux));
          if s_sub.is_some() {
            both!(SignedFixedInteger::strict_sub_unsigned(sx, ux));
          }
        }
      }
    }
    run($unsigned, $signed);
  }};
}

/// Checks the mixed arithmetic of `Uint` and `Int` of `$bits` bits, the width `$width`, in each
/// pair of storages written `unsigned, signed;`, against `num-bigint`, with `$count` random draws.
macro_rules! mixed_agree {
  ($width:ty, $bits:literal, $count:literal; $($uint:ty, $int:ty);+ $(;)?) => {{
    let unsigned = mixed_big_samples($bits, false, $count);
    let signed = mixed_big_samples($bits, true, $count);
    $(
      check_unsigned_mixed_big::<Uint<$width, $uint>>($bits, &unsigned, &signed);
      check_signed_mixed_big::<Int<$width, $int>>($bits, &signed, &unsigned);
      check_mixed_paths!(Uint<$width, $uint>, Int<$width, $int>, &unsigned, &signed);
    )+
  }};
}

/// Edge, sign-boundary, limb-boundary and random values from 0 to 4096 bits in every storage that
/// holds them, native integers up to 128 bits and arrays of each limb type: all twenty-one methods
/// agree with `num-bigint` through the sign traits, and the inherent `const fn`s agree with the
/// traits. Under Miri, the widths of 4096 bits are left out.
#[test]
#[cfg_attr(
  all(miri, target_pointer_width = "32"),
  ignore = "Miri on 32-bit targets runs out of addresses in num-bigint allocations"
)]
fn storages_agree_on_the_mixed_arithmetic() {
  mixed_agree!(U0, 0, 1; u8, i8; [u8; 0], [u8; 0]; [u64; 0], [u64; 0]; [u64; 1], [u64; 1]);
  mixed_agree!(U1, 1, 6; u8, i8; u16, i16; u32, i32; u64, i64; u128, i128);
  mixed_agree!(U1, 1, 6; [u8; 1], [u8; 1]; [u16; 1], [u16; 1]; [u64; 1], [u64; 1]);
  mixed_agree!(U1, 1, 6; [u128; 1], [u128; 1]);
  mixed_agree!(U7, 7, 6; u8, i8; u16, i16; u32, i32; u64, i64; u128, i128);
  mixed_agree!(U7, 7, 6; [u8; 1], [u8; 1]; [u16; 1], [u16; 1]; [u32; 1], [u32; 1]);
  mixed_agree!(U7, 7, 6; [u64; 1], [u64; 1]; [u128; 1], [u128; 1]);
  mixed_agree!(U8, 8, 6; u8, i8; u16, i16; u32, i32; u64, i64; u128, i128);
  mixed_agree!(U8, 8, 6; [u8; 1], [u8; 1]; [u32; 1], [u32; 1]; [u128; 1], [u128; 1]);
  mixed_agree!(U9, 9, 6; u16, i16; u32, i32; u64, i64; u128, i128);
  mixed_agree!(U9, 9, 6; [u8; 2], [u8; 2]; [u16; 1], [u16; 1]; [u64; 1], [u64; 1]);
  mixed_agree!(U9, 9, 6; [u128; 1], [u128; 1]);
  mixed_agree!(U63, 63, 6; u64, i64; u128, i128; [u8; 8], [u8; 8]; [u16; 4], [u16; 4]);
  mixed_agree!(U63, 63, 6; [u32; 2], [u32; 2]; [u64; 1], [u64; 1]; [u128; 1], [u128; 1]);
  mixed_agree!(U64, 64, 6; u64, i64; u128, i128; [u8; 8], [u8; 8]; [u16; 4], [u16; 4]);
  mixed_agree!(U64, 64, 6; [u32; 2], [u32; 2]; [u64; 1], [u64; 1]; [u128; 1], [u128; 1]);
  mixed_agree!(U65, 65, 6; u128, i128; [u8; 9], [u8; 9]; [u16; 5], [u16; 5]; [u32; 3], [u32; 3]);
  mixed_agree!(U65, 65, 6; [u64; 2], [u64; 2]; [u128; 1], [u128; 1]);
  mixed_agree!(U100, 100, 6; u128, i128; [u8; 13], [u8; 13]; [u16; 7], [u16; 7]);
  mixed_agree!(U100, 100, 6; [u32; 4], [u32; 4]; [u64; 2], [u64; 2]; [u128; 1], [u128; 1]);
  mixed_agree!(U127, 127, 6; u128, i128; [u8; 16], [u8; 16]; [u32; 4], [u32; 4]);
  mixed_agree!(U127, 127, 6; [u64; 2], [u64; 2]; [u128; 1], [u128; 1]);
  mixed_agree!(U128, 128, 6; u128, i128; [u8; 16], [u8; 16]; [u16; 8], [u16; 8]);
  mixed_agree!(U128, 128, 6; [u32; 4], [u32; 4]; [u64; 2], [u64; 2]; [u128; 1], [u128; 1]);
  mixed_agree!(U129, 129, 6; [u8; 17], [u8; 17]; [u16; 9], [u16; 9]; [u32; 5], [u32; 5]);
  mixed_agree!(U129, 129, 6; [u64; 3], [u64; 3]; [u128; 2], [u128; 2]);
  mixed_agree!(U200, 200, 6; [u8; 25], [u8; 25]; [u16; 13], [u16; 13]; [u32; 7], [u32; 7]);
  mixed_agree!(U200, 200, 6; [u64; 4], [u64; 4]; [u128; 2], [u128; 2]);
  mixed_agree!(U256, 256, 6; [u8; 32], [u8; 32]; [u16; 16], [u16; 16]; [u32; 8], [u32; 8]);
  mixed_agree!(U256, 256, 6; [u64; 4], [u64; 4]; [u128; 2], [u128; 2]);
  if !tier().is_miri() {
    mixed_agree!(U4096, 4096, 2; [u8; 512], [u8; 512]; [u16; 256], [u16; 256]);
    mixed_agree!(U4096, 4096, 2; [u32; 128], [u32; 128]; [u64; 64], [u64; 64]);
    mixed_agree!(U4096, 4096, 2; [u128; 32], [u128; 32]);
  }
}

/// Checks the widest default storage, 65536 bits (`[u64; 1024]`), against `num-bigint` in an
/// optimized build, where the 8 KiB values fit comfortably on a test thread's stack.
#[inline(never)]
fn widest_mixed() {
  let mut unsigned = big_samples(65536, false, 1);
  let half = BigInt::from(1u8) << 65535u32;
  unsigned.extend([&half - 1u8, half]);
  unsigned.sort_unstable();
  unsigned.dedup();
  let signed = big_samples(65536, true, 1);
  check_unsigned_mixed_big::<Uint<U65536>>(65536, &unsigned, &signed);
  check_signed_mixed_big::<Int<U65536>>(65536, &signed, &unsigned);
  check_mixed_paths!(Uint<U65536>, Int<U65536>, &unsigned, &signed);
}

#[test]
fn mixed_arithmetic_of_65536_bits() {
  if tier().is_full() {
    widest_mixed();
  }
}

/// The named edges of mixed arithmetic: zero bits, one bit (where `Int` holds only -1 and 0), the
/// combinations of `MIN` and `MAX`, and partial widths whose storage could hold the unwrapped sum.
#[test]
fn mixed_arithmetic_at_the_edges() {
  // Zero bits: every operand is zero, nothing overflows, and `checked_signed_diff` is `Some(0)`.
  assert_eq!(u0::ZERO.checked_add_signed(&i0::ZERO), Some(u0::ZERO));
  assert_eq!(
    u0::ZERO.overflowing_add_signed(&i0::ZERO),
    (u0::ZERO, false)
  );
  assert_eq!(u0::ZERO.wrapping_add_signed(&i0::ZERO), u0::ZERO);
  assert_eq!(u0::ZERO.saturating_add_signed(&i0::ZERO), u0::ZERO);
  assert_eq!(u0::ZERO.strict_add_signed(&i0::ZERO), u0::ZERO);
  assert_eq!(u0::ZERO.checked_sub_signed(&i0::ZERO), Some(u0::ZERO));
  assert_eq!(u0::ZERO.strict_sub_signed(&i0::ZERO), u0::ZERO);
  assert_eq!(u0::ZERO.checked_signed_diff(&u0::ZERO), Some(i0::ZERO));
  assert_eq!(i0::ZERO.checked_add_unsigned(&u0::ZERO), Some(i0::ZERO));
  assert_eq!(
    i0::ZERO.overflowing_add_unsigned(&u0::ZERO),
    (i0::ZERO, false)
  );
  assert_eq!(i0::ZERO.strict_add_unsigned(&u0::ZERO), i0::ZERO);
  assert_eq!(i0::ZERO.checked_sub_unsigned(&u0::ZERO), Some(i0::ZERO));
  assert_eq!(i0::ZERO.strict_sub_unsigned(&u0::ZERO), i0::ZERO);

  // One bit: `Uint<U1>` is 0 or 1, and `Int<U1>` is -1 (`MIN`) or 0 (`MAX`).
  {
    type U = Uint<U1, [u8; 1]>;
    type I = Int<U1, [u8; 1]>;
    assert_eq!(U::ZERO.checked_add_signed(&I::MIN), None);
    assert_eq!(U::ZERO.overflowing_add_signed(&I::MIN), (U::ONE, true));
    assert_eq!(U::ZERO.wrapping_add_signed(&I::MIN), U::ONE);
    assert_eq!(U::ZERO.saturating_add_signed(&I::MIN), U::ZERO);

    assert_eq!(U::ONE.checked_sub_signed(&I::MIN), None);
    assert_eq!(U::ONE.overflowing_sub_signed(&I::MIN), (U::ZERO, true));
    assert_eq!(U::ONE.wrapping_sub_signed(&I::MIN), U::ZERO);
    assert_eq!(U::ONE.saturating_sub_signed(&I::MIN), U::ONE);
    assert_eq!(U::ZERO.checked_sub_signed(&I::MIN), Some(U::ONE));

    assert_eq!(U::ONE.checked_signed_diff(&U::ZERO), None);
    assert_eq!(U::ZERO.checked_signed_diff(&U::ONE), Some(I::MIN));
    assert_eq!(U::ONE.checked_signed_diff(&U::ONE), Some(I::ZERO));

    assert_eq!(I::ZERO.checked_add_unsigned(&U::ONE), None);
    assert_eq!(I::ZERO.overflowing_add_unsigned(&U::ONE), (I::MIN, true));
    assert_eq!(I::ZERO.wrapping_add_unsigned(&U::ONE), I::MIN);
    assert_eq!(I::ZERO.saturating_add_unsigned(&U::ONE), I::ZERO);
    assert_eq!(I::MIN.checked_add_unsigned(&U::ONE), Some(I::ZERO));

    assert_eq!(I::MIN.checked_sub_unsigned(&U::ONE), None);
    assert_eq!(I::MIN.overflowing_sub_unsigned(&U::ONE), (I::ZERO, true));
    assert_eq!(I::MIN.wrapping_sub_unsigned(&U::ONE), I::ZERO);
    assert_eq!(I::MIN.saturating_sub_unsigned(&U::ONE), I::MIN);
    assert_eq!(I::ZERO.checked_sub_unsigned(&U::ONE), Some(I::MIN));
  }

  // Limits and partial-width bounds at 7 bits (`u8`/`i8` storage) and 256 bits (`[u64; 4]`).
  assert_eq!(u7::MAX.checked_add_signed(&i7::MIN), Some(u7::new(63)));
  assert_eq!(u7::MAX.saturating_add_signed(&i7::ONE), u7::MAX);
  assert_eq!(u7::ZERO.saturating_add_signed(&i7::new(-1)), u7::ZERO);
  assert_eq!(u7::MAX.checked_sub_signed(&i7::MIN), None);
  assert_eq!(u7::MAX.saturating_sub_signed(&i7::MIN), u7::MAX);
  assert_eq!(u7::ZERO.checked_sub_signed(&i7::MIN), Some(u7::new(64)));
  assert_eq!(u7::new(63).checked_signed_diff(&u7::ZERO), Some(i7::MAX));
  assert_eq!(u7::new(64).checked_signed_diff(&u7::ZERO), None);
  assert_eq!(u7::ZERO.checked_signed_diff(&u7::new(64)), Some(i7::MIN));
  assert_eq!(u7::ZERO.checked_signed_diff(&u7::new(65)), None);

  assert_eq!(i7::MIN.checked_add_unsigned(&u7::MAX), Some(i7::MAX));
  assert_eq!(i7::MAX.checked_sub_unsigned(&u7::MAX), Some(i7::MIN));
  assert_eq!(i7::MAX.saturating_add_unsigned(&u7::ONE), i7::MAX);
  assert_eq!(i7::MIN.saturating_sub_unsigned(&u7::ONE), i7::MIN);

  // Partial width: 100 + 63 is 163, which fits in `u8` (255) and `i16`, yet overflows 7 bits.
  assert_eq!(u7::new(100).checked_add_signed(&i7::new(63)), None);
  assert_eq!(
    u7::new(100).overflowing_add_signed(&i7::new(63)),
    (u7::new(35), true)
  );
  assert_eq!(u7::new(100).saturating_add_signed(&i7::new(63)), u7::MAX);
  assert_eq!(i7::new(63).checked_add_unsigned(&u7::new(100)), None);
  assert_eq!(
    i7::new(63).overflowing_add_unsigned(&u7::new(100)),
    (i7::new(35), true)
  );
  assert_eq!(i7::new(63).saturating_add_unsigned(&u7::new(100)), i7::MAX);

  // 256-bit limits across four limbs.
  let half_less_one = u256::from_limbs([u64::MAX, u64::MAX, u64::MAX, i64::MAX as u64]);
  assert_eq!(
    u256::MAX.checked_add_signed(&i256::MIN),
    Some(half_less_one)
  );
  assert_eq!(i256::MIN.checked_add_unsigned(&u256::MAX), Some(i256::MAX));
  assert_eq!(i256::MAX.checked_sub_unsigned(&u256::MAX), Some(i256::MIN));
  assert_eq!(u256::MAX.checked_signed_diff(&u256::ZERO), None);
  assert_eq!(
    half_less_one.checked_signed_diff(&u256::ZERO),
    Some(i256::MAX)
  );
}

/// The four strict mixed methods panic on overflow in every build, with the native overflow
/// messages and `#[track_caller]` reporting the call site, both inherent and through the traits.
#[test]
fn strict_mixed_methods_always_panic_at_caller() {
  let add = "attempt to add with overflow".to_string();
  let sub = "attempt to subtract with overflow".to_string();
  let neg1 = i7::new(-1);
  let wneg1 = -i256::ONE;
  let (u1_0, u1_1) = (Uint::<U1, [u8; 1]>::ZERO, Uint::<U1, [u8; 1]>::ONE);
  let (i1_0, i1_m1) = (Int::<U1, [u8; 1]>::ZERO, Int::<U1, [u8; 1]>::MIN);
  let (u7_add, u256_add) = (
    <u7 as UnsignedFixedInteger>::strict_add_signed,
    <u256 as UnsignedFixedInteger>::strict_add_signed,
  );
  let (u7_sub, u256_sub) = (
    <u7 as UnsignedFixedInteger>::strict_sub_signed,
    <u256 as UnsignedFixedInteger>::strict_sub_signed,
  );
  let (i7_add, i256_add) = (
    <i7 as SignedFixedInteger>::strict_add_unsigned,
    <i256 as SignedFixedInteger>::strict_add_unsigned,
  );
  let (i7_sub, i256_sub) = (
    <i7 as SignedFixedInteger>::strict_sub_unsigned,
    <i256 as SignedFixedInteger>::strict_sub_unsigned,
  );

  panics_here!(u7::MAX.strict_add_signed(&i7::ONE), add);
  panics_here!(u7::ZERO.strict_add_signed(&neg1), add);
  panics_here!(u7::new(100).strict_add_signed(&i7::new(63)), add);
  panics_here!(u256::MAX.strict_add_signed(&i256::ONE), add);
  panics_here!(u256::ZERO.strict_add_signed(&wneg1), add);
  panics_here!(u1_0.strict_add_signed(&i1_m1), add);
  panics_here!(u7_add(&u7::MAX, &i7::ONE), add);
  panics_here!(u256_add(&u256::ZERO, &wneg1), add);

  panics_here!(u7::MAX.strict_sub_signed(&neg1), sub);
  panics_here!(u7::MAX.strict_sub_signed(&i7::MIN), sub);
  panics_here!(u7::ZERO.strict_sub_signed(&i7::ONE), sub);
  panics_here!(u256::MAX.strict_sub_signed(&i256::MIN), sub);
  panics_here!(u256::ZERO.strict_sub_signed(&i256::ONE), sub);
  panics_here!(u1_1.strict_sub_signed(&i1_m1), sub);
  panics_here!(u7_sub(&u7::ZERO, &i7::ONE), sub);
  panics_here!(u256_sub(&u256::MAX, &wneg1), sub);

  panics_here!(i7::MAX.strict_add_unsigned(&u7::ONE), add);
  panics_here!(i7::ZERO.strict_add_unsigned(&u7::new(64)), add);
  panics_here!(i256::MAX.strict_add_unsigned(&u256::ONE), add);
  panics_here!(i1_0.strict_add_unsigned(&u1_1), add);
  panics_here!(i7_add(&i7::MAX, &u7::ONE), add);
  panics_here!(i256_add(&i256::MAX, &u256::ONE), add);

  panics_here!(i7::MIN.strict_sub_unsigned(&u7::ONE), sub);
  panics_here!(i7::ZERO.strict_sub_unsigned(&u7::new(65)), sub);
  panics_here!(i256::MIN.strict_sub_unsigned(&u256::ONE), sub);
  panics_here!(i1_m1.strict_sub_unsigned(&u1_1), sub);
  panics_here!(i7_sub(&i7::MIN, &u7::ONE), sub);
  panics_here!(i256_sub(&i256::MIN, &u256::ONE), sub);
}

/// Every inherent mixed method is a `const fn`, usable in constant items on native and array
/// storages.
#[test]
fn mixed_arithmetic_in_constant_contexts() {
  const U_CHECKED: [Option<u7>; 4] = [
    u7::new(10).checked_add_signed(&i7::new(-3)),
    u7::ZERO.checked_add_signed(&i7::new(-1)),
    u7::new(10).checked_sub_signed(&i7::new(-3)),
    u7::MAX.checked_sub_signed(&i7::MIN),
  ];
  const U_OVERFLOWING: [(u7, bool); 2] = [
    u7::ZERO.overflowing_add_signed(&i7::new(-1)),
    u7::MAX.overflowing_sub_signed(&i7::new(-1)),
  ];
  const U_WRAPPING: [u7; 2] = [
    u7::ZERO.wrapping_add_signed(&i7::new(-1)),
    u7::MAX.wrapping_sub_signed(&i7::new(-1)),
  ];
  const U_SATURATING: [u7; 4] = [
    u7::ZERO.saturating_add_signed(&i7::new(-5)),
    u7::MAX.saturating_add_signed(&i7::new(5)),
    u7::ZERO.saturating_sub_signed(&i7::new(5)),
    u7::MAX.saturating_sub_signed(&i7::new(-5)),
  ];
  const U_STRICT: [u7; 2] = [
    u7::MAX.strict_add_signed(&i7::MIN),
    u7::ZERO.strict_sub_signed(&i7::MIN),
  ];
  const U_DIFF: [Option<i7>; 3] = [
    u7::new(10).checked_signed_diff(&u7::new(73)),
    u7::new(64).checked_signed_diff(&u7::ZERO),
    u7::ZERO.checked_signed_diff(&u7::new(64)),
  ];

  const S_CHECKED: [Option<i7>; 4] = [
    i7::MIN.checked_add_unsigned(&u7::MAX),
    i7::MAX.checked_add_unsigned(&u7::ONE),
    i7::MAX.checked_sub_unsigned(&u7::MAX),
    i7::MIN.checked_sub_unsigned(&u7::ONE),
  ];
  const S_OVERFLOWING: [(i7, bool); 2] = [
    i7::MAX.overflowing_add_unsigned(&u7::ONE),
    i7::MIN.overflowing_sub_unsigned(&u7::ONE),
  ];
  const S_WRAPPING: [i7; 2] = [
    i7::MAX.wrapping_add_unsigned(&u7::ONE),
    i7::MIN.wrapping_sub_unsigned(&u7::ONE),
  ];
  const S_SATURATING: [i7; 2] = [
    i7::MAX.saturating_add_unsigned(&u7::MAX),
    i7::MIN.saturating_sub_unsigned(&u7::MAX),
  ];
  const S_STRICT: [i7; 2] = [
    i7::MIN.strict_add_unsigned(&u7::MAX),
    i7::MAX.strict_sub_unsigned(&u7::MAX),
  ];

  const NEG_ONE_4096: i4096 = i4096::ZERO.wrapping_sub(&i4096::ONE);
  const WIDE: (Option<i256>, i4096, u4096) = (
    u256::ZERO.checked_signed_diff(&u256::ONE),
    i4096::MIN.strict_add_unsigned(&u4096::MAX),
    u4096::ZERO.wrapping_add_signed(&NEG_ONE_4096),
  );

  assert_eq!(U_CHECKED, [Some(u7::new(7)), None, Some(u7::new(13)), None]);
  assert_eq!(U_OVERFLOWING, [(u7::MAX, true), (u7::ZERO, true)]);
  assert_eq!(U_WRAPPING, [u7::MAX, u7::ZERO]);
  assert_eq!(U_SATURATING, [u7::ZERO, u7::MAX, u7::ZERO, u7::MAX]);
  assert_eq!(U_STRICT, [u7::new(63), u7::new(64)]);
  assert_eq!(U_DIFF, [Some(i7::new(-63)), None, Some(i7::MIN)]);
  assert_eq!(S_CHECKED, [Some(i7::MAX), None, Some(i7::MIN), None]);
  assert_eq!(S_OVERFLOWING, [(i7::MIN, true), (i7::MAX, true)]);
  assert_eq!(S_WRAPPING, [i7::MIN, i7::MAX]);
  assert_eq!(S_SATURATING, [i7::MAX, i7::MIN]);
  assert_eq!(S_STRICT, [i7::MAX, i7::MIN]);
  assert_eq!(WIDE, (Some(-i256::ONE), i4096::MAX, u4096::MAX));
}

/// `UnsignedFixedInteger::Signed` names the signed integer of the same width and storage size,
/// `UnsignedBits` inherits it as a supertrait, and code bounded by both traits names `T::Signed`
/// without ambiguity.
#[test]
fn the_signed_type_is_on_unsigned_fixed_integer() {
  fn by_fixed<T: UnsignedFixedInteger>() -> TypeId
  where
    T::Signed: 'static,
  {
    TypeId::of::<T::Signed>()
  }

  fn by_bits<T: UnsignedBits>() -> TypeId
  where
    T::Signed: 'static,
  {
    TypeId::of::<T::Signed>()
  }

  fn by_both<T: UnsignedFixedInteger + UnsignedBits>() -> TypeId
  where
    T::Signed: 'static,
  {
    TypeId::of::<T::Signed>()
  }

  fn width<B: BitWidth + 'static>() {
    assert_eq!(by_fixed::<Uint<B>>(), TypeId::of::<Int<B>>());
    assert_eq!(by_bits::<Uint<B>>(), TypeId::of::<Int<B>>());
    assert_eq!(by_both::<Uint<B>>(), TypeId::of::<Int<B>>());
  }

  width::<U0>();
  width::<U1>();
  width::<U7>();
  width::<U8>();
  width::<U64>();
  width::<U65>();
  width::<U128>();
  width::<U129>();
  width::<U200>();
  width::<U1024>();
  assert_eq!(by_both::<u7>(), TypeId::of::<i7>());
  assert_eq!(by_both::<u256>(), TypeId::of::<i256>());
  assert_eq!(
    by_both::<Uint<U9, [u8; 2]>>(),
    TypeId::of::<Int<U9, [u8; 2]>>()
  );
}
