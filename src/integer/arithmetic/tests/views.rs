//! Zero-copy transparent views of [`Wrapping`](crate::Wrapping), [`Saturating`](crate::Saturating)
//! and [`FixedBits`](crate::FixedBits): compile-time `const` evaluation, pointer address, length
//! and capacity preservation, mutable aliasing and interior mutability, zero-sized types,
//! `Box`-backed integers, shared `Rc`/`Arc` slices with second owners and `Weak` pointers, and
//! exact destructor counts.

use core::{cell::Cell, ptr};

use typenum::{U0, U8, U24, U64, U256};

use crate::{
  FixedBits, Int, Saturating, Uint, Wrapping, b0, b8, b64, b256, i0, i7, i256, n, u0, u7, u256,
};

/// A non-integer zero-sized type of alignment 1 for testing `Wrapping` and `Saturating` over
/// arbitrary zero-sized types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tag;

// ---------------------------------------------------------------------------
// Compile-time `const` evaluation of all 10 `const fn` views on all 3 types.
// ---------------------------------------------------------------------------

const RAW_U7: u7 = u7::new(42);
const RAW_U7_ARRAY: [u7; 3] = [u7::new(3), u7::new(17), u7::new(99)];
const RAW_U256: u256 = n!(0x0123_4567_89ab_cdef_fedc_ba98_7654_3210);
const RAW_U256_ARRAY: [u256; 2] = [n!(11), n!(29)];
const RAW_U0: u0 = u0::ZERO;
const RAW_U0_ARRAY: [u0; 4] = [u0::ZERO; 4];

const WRAP_REF_U7: &Wrapping<u7> = Wrapping::from_ref(&RAW_U7);
const WRAP_SLICE_U7: &[Wrapping<u7>] = Wrapping::from_slice(&RAW_U7_ARRAY);
const WRAP_ARRAY_U7: &[Wrapping<u7>; 3] = Wrapping::from_array_ref(&RAW_U7_ARRAY);
const WRAP_INNER_SLICE_U7: &[u7] = Wrapping::as_inner_slice(WRAP_SLICE_U7);
const WRAP_INNER_ARRAY_U7: &[u7; 3] = Wrapping::as_inner_array(WRAP_ARRAY_U7);
const WRAP_EMPTY_SLICE: &[Wrapping<u7>] = Wrapping::from_slice(&[]);
const WRAP_EMPTY_INNER: &[u7] = Wrapping::as_inner_slice(WRAP_EMPTY_SLICE);

const WRAP_REF_U256: &Wrapping<u256> = Wrapping::from_ref(&RAW_U256);
const WRAP_ARRAY_U256: &[Wrapping<u256>; 2] = Wrapping::from_array_ref(&RAW_U256_ARRAY);
const WRAP_SLICE_U0: &[Wrapping<u0>] = Wrapping::from_slice(&RAW_U0_ARRAY);
const WRAP_REF_U0: &Wrapping<u0> = Wrapping::from_ref(&RAW_U0);

const WRAP_CONST_MUT: ([u7; 3], [Wrapping<u7>; 2]) = {
  let mut single = u7::new(10);
  *Wrapping::from_mut(&mut single) = Wrapping(u7::new(25));
  let mut arr = [single, u7::new(30), u7::new(40)];
  Wrapping::from_slice_mut(&mut arr)[1] = Wrapping(u7::new(35));
  Wrapping::from_array_mut(&mut arr)[2] = Wrapping(u7::new(45));

  let mut wrapped = [Wrapping(u7::new(1)), Wrapping(u7::new(2))];
  Wrapping::as_inner_slice_mut(&mut wrapped)[0] = u7::new(11);
  Wrapping::as_inner_array_mut(&mut wrapped)[1] = u7::new(22);
  (arr, wrapped)
};

const RAW_I7: i7 = i7::new(-19);
const RAW_I7_ARRAY: [i7; 3] = [i7::MIN, i7::ZERO, i7::MAX];
const RAW_I256: i256 = n!(-0x1234_5678_9abc_def0);
const RAW_I256_ARRAY: [i256; 2] = [n!(-7), n!(42)];
const RAW_I0: i0 = i0::ZERO;
const RAW_I0_ARRAY: [i0; 3] = [i0::ZERO; 3];

const SAT_REF_I7: &Saturating<i7> = Saturating::from_ref(&RAW_I7);
const SAT_SLICE_I7: &[Saturating<i7>] = Saturating::from_slice(&RAW_I7_ARRAY);
const SAT_ARRAY_I7: &[Saturating<i7>; 3] = Saturating::from_array_ref(&RAW_I7_ARRAY);
const SAT_INNER_SLICE_I7: &[i7] = Saturating::as_inner_slice(SAT_SLICE_I7);
const SAT_INNER_ARRAY_I7: &[i7; 3] = Saturating::as_inner_array(SAT_ARRAY_I7);
const SAT_EMPTY_SLICE: &[Saturating<i7>] = Saturating::from_slice(&[]);
const SAT_EMPTY_INNER: &[i7] = Saturating::as_inner_slice(SAT_EMPTY_SLICE);

const SAT_REF_I256: &Saturating<i256> = Saturating::from_ref(&RAW_I256);
const SAT_ARRAY_I256: &[Saturating<i256>; 2] = Saturating::from_array_ref(&RAW_I256_ARRAY);
const SAT_SLICE_I0: &[Saturating<i0>] = Saturating::from_slice(&RAW_I0_ARRAY);
const SAT_REF_I0: &Saturating<i0> = Saturating::from_ref(&RAW_I0);

const SAT_CONST_MUT: ([i7; 3], [Saturating<i7>; 2]) = {
  let mut single = i7::new(-5);
  *Saturating::from_mut(&mut single) = Saturating(i7::new(12));
  let mut arr = [single, i7::ZERO, i7::new(-1)];
  Saturating::from_slice_mut(&mut arr)[1] = Saturating(i7::new(24));
  Saturating::from_array_mut(&mut arr)[2] = Saturating(i7::new(-36));

  let mut wrapped = [Saturating(i7::new(3)), Saturating(i7::new(-4))];
  Saturating::as_inner_slice_mut(&mut wrapped)[0] = i7::new(33);
  Saturating::as_inner_array_mut(&mut wrapped)[1] = i7::new(-44);
  (arr, wrapped)
};

const RAW_U8_UINT: Uint<U8> = n!(0xa5);
const RAW_U8_UINT_ARRAY: [Uint<U8>; 3] = [n!(0x11), n!(0x22), n!(0x33)];
const BITS_REF_B8: &b8 = FixedBits::from_ref(&RAW_U8_UINT);
const BITS_SLICE_B8: &[b8] = FixedBits::from_slice(&RAW_U8_UINT_ARRAY);
const BITS_ARRAY_B8: &[b8; 3] = FixedBits::from_array_ref(&RAW_U8_UINT_ARRAY);
const BITS_INNER_SLICE_B8: &[Uint<U8>] = FixedBits::as_inner_slice(BITS_SLICE_B8);
const BITS_INNER_ARRAY_B8: &[Uint<U8>; 3] = FixedBits::as_inner_array(BITS_ARRAY_B8);
const BITS_EMPTY_SLICE: &[b8] = FixedBits::from_slice(&[]);
const BITS_EMPTY_INNER: &[Uint<U8>] = FixedBits::as_inner_slice(BITS_EMPTY_SLICE);

const BITS_REF_B256: &b256 = FixedBits::from_ref(&RAW_U256);
const BITS_ARRAY_B256: &[b256; 2] = FixedBits::from_array_ref(&RAW_U256_ARRAY);
const BITS_SLICE_B0: &[b0] = FixedBits::from_slice(&RAW_U0_ARRAY);
const BITS_REF_B0: &b0 = FixedBits::from_ref(&RAW_U0);

const BITS_CONST_MUT: ([Uint<U8>; 3], [b8; 2]) = {
  let mut single: Uint<U8> = n!(0x0f);
  *FixedBits::from_mut(&mut single) = FixedBits::from_uint(n!(0xf0));
  let mut arr = [single, n!(0x01), n!(0x02)];
  FixedBits::from_slice_mut(&mut arr)[1] = FixedBits::from_uint(n!(0x55));
  FixedBits::from_array_mut(&mut arr)[2] = FixedBits::from_uint(n!(0xaa));

  let mut wrapped: [b8; 2] = [n!(0x10), n!(0x20)];
  FixedBits::as_inner_slice_mut(&mut wrapped)[0] = n!(0x77);
  FixedBits::as_inner_array_mut(&mut wrapped)[1] = n!(0x88);
  (arr, wrapped)
};

/// Exercises all 10 `const fn` reference, slice and array views on `$wrapper` over `$inner`,
/// checking exact pointer addresses, lengths, round trips, empty slices/arrays, and mutations.
macro_rules! check_const_views {
  ($wrapper:ty, $inner:ty, [$v0:expr, $v1:expr, $v2:expr, $v3:expr], $wrap:expr) => {{
    let wrap: fn($inner) -> $wrapper = $wrap;

    // `from_ref`
    let single: $inner = $v0;
    let single_addr = ptr::from_ref(&single).cast::<()>();
    let single_view = <$wrapper>::from_ref(&single);
    assert_eq!(ptr::from_ref(single_view).cast::<()>(), single_addr);
    assert_eq!(single_view, &wrap($v0));

    // `from_mut`
    let mut mutable: $inner = $v0;
    let mut_addr = ptr::from_ref(&mutable).cast::<()>();
    {
      let view_mut = <$wrapper>::from_mut(&mut mutable);
      assert_eq!(ptr::from_mut(view_mut).cast::<()>() as *const (), mut_addr);
      assert_eq!(&*view_mut, &wrap($v0));
      *view_mut = wrap($v1);
    }
    let expected: $inner = $v1;
    assert_eq!(mutable, expected);

    // `from_slice` and `as_inner_slice` (populated and empty)
    let items: [$inner; 3] = [$v0, $v1, $v2];
    let slice_ref: &[$inner] = &items;
    let slice_view = <$wrapper>::from_slice(slice_ref);
    assert_eq!(slice_view.len(), 3);
    assert_eq!(
      slice_view.as_ptr().cast::<()>(),
      slice_ref.as_ptr().cast::<()>()
    );
    assert_eq!(slice_view, &[wrap($v0), wrap($v1), wrap($v2)]);
    let back_slice = <$wrapper>::as_inner_slice(slice_view);
    assert_eq!(back_slice.len(), 3);
    assert_eq!(back_slice.as_ptr(), slice_ref.as_ptr());
    assert_eq!(back_slice, slice_ref);

    let empty_ref: &[$inner] = &[];
    let empty_view = <$wrapper>::from_slice(empty_ref);
    assert!(empty_view.is_empty());
    assert_eq!(
      empty_view.as_ptr().cast::<()>(),
      empty_ref.as_ptr().cast::<()>()
    );
    let empty_back = <$wrapper>::as_inner_slice(empty_view);
    assert!(empty_back.is_empty());
    assert_eq!(empty_back.as_ptr(), empty_ref.as_ptr());

    // `from_slice_mut` and `as_inner_slice_mut` (populated and empty)
    let mut mut_items: [$inner; 3] = [$v0, $v1, $v2];
    let mut_items_ptr = mut_items.as_ptr().cast::<()>();
    {
      let view_slice_mut = <$wrapper>::from_slice_mut(&mut mut_items);
      assert_eq!(view_slice_mut.len(), 3);
      assert_eq!(view_slice_mut.as_ptr().cast::<()>(), mut_items_ptr);
      view_slice_mut[0] = wrap($v3);
      view_slice_mut[2] = wrap($v1);
    }
    let expected: [$inner; 3] = [$v3, $v1, $v1];
    assert_eq!(mut_items, expected);

    let mut wrapped_items = [wrap($v0), wrap($v1), wrap($v2)];
    let wrapped_ptr = wrapped_items.as_ptr().cast::<()>();
    {
      let inner_slice_mut = <$wrapper>::as_inner_slice_mut(&mut wrapped_items);
      assert_eq!(inner_slice_mut.len(), 3);
      assert_eq!(inner_slice_mut.as_ptr().cast::<()>(), wrapped_ptr);
      inner_slice_mut[1] = $v3;
    }
    assert_eq!(wrapped_items, [wrap($v0), wrap($v3), wrap($v2)]);

    let empty_mut: &mut [$inner] = &mut [];
    let empty_mut_ptr = empty_mut.as_ptr().cast::<()>();
    let empty_view_mut = <$wrapper>::from_slice_mut(empty_mut);
    assert!(empty_view_mut.is_empty());
    assert_eq!(empty_view_mut.as_ptr().cast::<()>(), empty_mut_ptr);
    let empty_inner_mut = <$wrapper>::as_inner_slice_mut(empty_view_mut);
    assert!(empty_inner_mut.is_empty());
    assert_eq!(empty_inner_mut.as_ptr().cast::<()>(), empty_mut_ptr);

    // `from_array_ref` and `as_inner_array` (`N = 3` and `N = 0`)
    let arr: [$inner; 3] = [$v0, $v1, $v2];
    let arr_addr = ptr::from_ref(&arr).cast::<()>();
    let arr_view: &[$wrapper; 3] = <$wrapper>::from_array_ref(&arr);
    assert_eq!(ptr::from_ref(arr_view).cast::<()>(), arr_addr);
    assert_eq!(arr_view, &[wrap($v0), wrap($v1), wrap($v2)]);
    let arr_back: &[$inner; 3] = <$wrapper>::as_inner_array(arr_view);
    assert_eq!(ptr::from_ref(arr_back).cast::<()>(), arr_addr);
    assert_eq!(arr_back, &arr);

    let zero_arr: [$inner; 0] = [];
    let zero_addr = ptr::from_ref(&zero_arr).cast::<()>();
    let zero_view: &[$wrapper; 0] = <$wrapper>::from_array_ref(&zero_arr);
    assert_eq!(ptr::from_ref(zero_view).cast::<()>(), zero_addr);
    let zero_back: &[$inner; 0] = <$wrapper>::as_inner_array(zero_view);
    assert_eq!(ptr::from_ref(zero_back).cast::<()>(), zero_addr);

    // `from_array_mut` and `as_inner_array_mut` (`N = 3` and `N = 0`)
    let mut mut_arr: [$inner; 3] = [$v0, $v1, $v2];
    let mut_arr_addr = ptr::from_ref(&mut_arr).cast::<()>();
    {
      let arr_view_mut: &mut [$wrapper; 3] = <$wrapper>::from_array_mut(&mut mut_arr);
      assert_eq!(
        ptr::from_mut(arr_view_mut).cast::<()>() as *const (),
        mut_arr_addr
      );
      arr_view_mut[0] = wrap($v2);
      arr_view_mut[1] = wrap($v3);
    }
    let expected: [$inner; 3] = [$v2, $v3, $v2];
    assert_eq!(mut_arr, expected);

    let mut mut_warr = [wrap($v0), wrap($v1), wrap($v2)];
    let mut_warr_addr = ptr::from_ref(&mut_warr).cast::<()>();
    {
      let inner_arr_mut: &mut [$inner; 3] = <$wrapper>::as_inner_array_mut(&mut mut_warr);
      assert_eq!(
        ptr::from_mut(inner_arr_mut).cast::<()>() as *const (),
        mut_warr_addr
      );
      inner_arr_mut[2] = $v3;
    }
    assert_eq!(mut_warr, [wrap($v0), wrap($v1), wrap($v3)]);

    let mut zero_mut_arr: [$inner; 0] = [];
    let zero_mut_addr = ptr::from_ref(&zero_mut_arr).cast::<()>();
    let zero_view_mut: &mut [$wrapper; 0] = <$wrapper>::from_array_mut(&mut zero_mut_arr);
    assert_eq!(
      ptr::from_mut(zero_view_mut).cast::<()>() as *const (),
      zero_mut_addr
    );
    let zero_inner_mut: &mut [$inner; 0] = <$wrapper>::as_inner_array_mut(zero_view_mut);
    assert_eq!(
      ptr::from_mut(zero_inner_mut).cast::<()>() as *const (),
      zero_mut_addr
    );
  }};
}

#[test]
fn const_evaluated_views_match_expected_values() {
  assert_eq!(*WRAP_REF_U7, Wrapping(u7::new(42)));
  assert_eq!(
    WRAP_SLICE_U7,
    &[
      Wrapping(u7::new(3)),
      Wrapping(u7::new(17)),
      Wrapping(u7::new(99))
    ]
  );
  assert_eq!(WRAP_INNER_SLICE_U7, &RAW_U7_ARRAY);
  assert_eq!(WRAP_INNER_ARRAY_U7, &RAW_U7_ARRAY);
  assert!(WRAP_EMPTY_SLICE.is_empty());
  assert!(WRAP_EMPTY_INNER.is_empty());
  assert_eq!(*WRAP_REF_U256, Wrapping(RAW_U256));
  assert_eq!(WRAP_ARRAY_U256.len(), 2);
  assert_eq!(WRAP_SLICE_U0.len(), 4);
  assert_eq!(*WRAP_REF_U0, Wrapping(u0::ZERO));
  assert_eq!(
    WRAP_CONST_MUT,
    (
      [u7::new(25), u7::new(35), u7::new(45)],
      [Wrapping(u7::new(11)), Wrapping(u7::new(22))],
    )
  );

  assert_eq!(*SAT_REF_I7, Saturating(i7::new(-19)));
  assert_eq!(
    SAT_SLICE_I7,
    &[
      Saturating(i7::MIN),
      Saturating(i7::ZERO),
      Saturating(i7::MAX)
    ]
  );
  assert_eq!(SAT_INNER_SLICE_I7, &RAW_I7_ARRAY);
  assert_eq!(SAT_INNER_ARRAY_I7, &RAW_I7_ARRAY);
  assert!(SAT_EMPTY_SLICE.is_empty());
  assert!(SAT_EMPTY_INNER.is_empty());
  assert_eq!(*SAT_REF_I256, Saturating(RAW_I256));
  assert_eq!(SAT_ARRAY_I256.len(), 2);
  assert_eq!(SAT_SLICE_I0.len(), 3);
  assert_eq!(*SAT_REF_I0, Saturating(i0::ZERO));
  assert_eq!(
    SAT_CONST_MUT,
    (
      [i7::new(12), i7::new(24), i7::new(-36)],
      [Saturating(i7::new(33)), Saturating(i7::new(-44))],
    )
  );

  assert_eq!(*BITS_REF_B8, FixedBits::from_uint(n!(0xa5)));
  assert_eq!(BITS_SLICE_B8.len(), 3);
  assert_eq!(BITS_INNER_SLICE_B8, &RAW_U8_UINT_ARRAY);
  assert_eq!(BITS_INNER_ARRAY_B8, &RAW_U8_UINT_ARRAY);
  assert!(BITS_EMPTY_SLICE.is_empty());
  assert!(BITS_EMPTY_INNER.is_empty());
  assert_eq!(*BITS_REF_B256, FixedBits::from_uint(RAW_U256));
  assert_eq!(BITS_ARRAY_B256.len(), 2);
  assert_eq!(BITS_SLICE_B0.len(), 4);
  assert_eq!(*BITS_REF_B0, b0::ZERO);
  assert_eq!(
    BITS_CONST_MUT,
    ([n!(0xf0), n!(0x55), n!(0xaa)], [n!(0x77), n!(0x88)],)
  );
}

#[test]
fn reference_slice_and_array_views_across_native_array_and_zst_storages() {
  // Native primitives (`u8`, `u64`, `i64`) and native-storage numo integers (`u7`, `i7`, `b8`,
  // `b64`, `Uint<U64>`, `Int<U64>`).
  check_const_views!(Wrapping<u8>, u8, [0, 1, 127, 255], Wrapping);
  check_const_views!(Saturating<u8>, u8, [0, 1, 127, 255], Saturating);
  check_const_views!(
    Wrapping<u64>,
    u64,
    [0, 1, 0x0123_4567_89ab_cdef, u64::MAX],
    Wrapping
  );
  check_const_views!(
    Saturating<u64>,
    u64,
    [0, 1, 0x0123_4567_89ab_cdef, u64::MAX],
    Saturating
  );
  check_const_views!(Wrapping<i64>, i64, [i64::MIN, -1, 0, i64::MAX], Wrapping);
  check_const_views!(
    Saturating<i64>,
    i64,
    [i64::MIN, -1, 0, i64::MAX],
    Saturating
  );
  check_const_views!(
    Wrapping<u7>,
    u7,
    [u7::ZERO, u7::ONE, u7::new(63), u7::MAX],
    Wrapping
  );
  check_const_views!(
    Saturating<i7>,
    i7,
    [i7::MIN, i7::new(-1), i7::ZERO, i7::MAX],
    Saturating
  );
  check_const_views!(
    Wrapping<Uint<U64>>,
    Uint<U64>,
    [n!(0), n!(1), n!(0xdead_beef_cafe_babe), Uint::<U64>::MAX],
    Wrapping
  );
  check_const_views!(
    Saturating<Int<U64>>,
    Int<U64>,
    [Int::<U64>::MIN, n!(-1), n!(0), Int::<U64>::MAX],
    Saturating
  );
  check_const_views!(
    b8,
    Uint<U8>,
    [n!(0x00), n!(0x0f), n!(0xa5), n!(0xff)],
    FixedBits::from_uint
  );
  check_const_views!(
    b64,
    Uint<U64>,
    [n!(0), n!(1), n!(0x0123_4567_89ab_cdef), Uint::<U64>::MAX],
    FixedBits::from_uint
  );

  // Array storages (`[u64; 4]`, alignment-1 `[u8; 3]`, and `[u128; 2]`).
  check_const_views!(
    Wrapping<u256>,
    u256,
    [u256::ZERO, u256::ONE, n!(0x1234_5678_9abc_def0), u256::MAX],
    Wrapping
  );
  check_const_views!(
    Saturating<u256>,
    u256,
    [u256::ZERO, u256::ONE, n!(0x1234_5678_9abc_def0), u256::MAX],
    Saturating
  );
  check_const_views!(
    Wrapping<i256>,
    i256,
    [i256::MIN, n!(-1), i256::ZERO, i256::MAX],
    Wrapping
  );
  check_const_views!(
    Saturating<i256>,
    i256,
    [i256::MIN, n!(-1), i256::ZERO, i256::MAX],
    Saturating
  );
  check_const_views!(
    b256,
    u256,
    [u256::ZERO, u256::ONE, n!(0xfedc_ba98_7654_3210), u256::MAX],
    FixedBits::from_uint
  );

  type U24Bytes = Uint<U24, [u8; 3]>;
  type B24Bytes = FixedBits<U24, [u8; 3]>;
  check_const_views!(
    Wrapping<U24Bytes>,
    U24Bytes,
    [
      U24Bytes::from_limbs([0, 0, 0]),
      U24Bytes::from_limbs([1, 2, 3]),
      U24Bytes::from_limbs([9, 8, 7]),
      U24Bytes::MAX
    ],
    Wrapping
  );
  check_const_views!(
    Saturating<U24Bytes>,
    U24Bytes,
    [
      U24Bytes::from_limbs([0, 0, 0]),
      U24Bytes::from_limbs([1, 2, 3]),
      U24Bytes::from_limbs([9, 8, 7]),
      U24Bytes::MAX
    ],
    Saturating
  );
  check_const_views!(
    B24Bytes,
    U24Bytes,
    [
      U24Bytes::from_limbs([0, 0, 0]),
      U24Bytes::from_limbs([1, 2, 3]),
      U24Bytes::from_limbs([9, 8, 7]),
      U24Bytes::MAX
    ],
    FixedBits::from_uint
  );

  type U256Wide = Uint<U256, [u128; 2]>;
  type B256Wide = FixedBits<U256, [u128; 2]>;
  check_const_views!(
    Wrapping<U256Wide>,
    U256Wide,
    [
      U256Wide::ZERO,
      U256Wide::from_limbs([1, 2]),
      U256Wide::from_limbs([3, 4]),
      U256Wide::MAX
    ],
    Wrapping
  );
  check_const_views!(
    Saturating<U256Wide>,
    U256Wide,
    [
      U256Wide::ZERO,
      U256Wide::from_limbs([1, 2]),
      U256Wide::from_limbs([3, 4]),
      U256Wide::MAX
    ],
    Saturating
  );
  check_const_views!(
    B256Wide,
    U256Wide,
    [
      U256Wide::ZERO,
      U256Wide::from_limbs([1, 2]),
      U256Wide::from_limbs([3, 4]),
      U256Wide::MAX
    ],
    FixedBits::from_uint
  );

  // Zero-sized types: `[u64; 0]` (`u0`, `i0`, `b0`), alignment-1 `[u8; 0]`, alignment-16/4
  // `[u128; 0]`, and non-integer `Tag`.
  check_const_views!(
    Wrapping<u0>,
    u0,
    [u0::ZERO, u0::ZERO, u0::ZERO, u0::ZERO],
    Wrapping
  );
  check_const_views!(
    Saturating<u0>,
    u0,
    [u0::ZERO, u0::ZERO, u0::ZERO, u0::ZERO],
    Saturating
  );
  check_const_views!(
    Wrapping<i0>,
    i0,
    [i0::ZERO, i0::ZERO, i0::ZERO, i0::ZERO],
    Wrapping
  );
  check_const_views!(
    Saturating<i0>,
    i0,
    [i0::ZERO, i0::ZERO, i0::ZERO, i0::ZERO],
    Saturating
  );
  check_const_views!(
    b0,
    u0,
    [u0::ZERO, u0::ZERO, u0::ZERO, u0::ZERO],
    FixedBits::from_uint
  );

  type U0Byte = Uint<U0, [u8; 0]>;
  type B0Byte = FixedBits<U0, [u8; 0]>;
  check_const_views!(
    Wrapping<U0Byte>,
    U0Byte,
    [U0Byte::ZERO, U0Byte::ZERO, U0Byte::ZERO, U0Byte::ZERO],
    Wrapping
  );
  check_const_views!(
    B0Byte,
    U0Byte,
    [U0Byte::ZERO, U0Byte::ZERO, U0Byte::ZERO, U0Byte::ZERO],
    FixedBits::from_uint
  );

  type U0Wide = Uint<U0, [u128; 0]>;
  type B0Wide = FixedBits<U0, [u128; 0]>;
  check_const_views!(
    Saturating<U0Wide>,
    U0Wide,
    [U0Wide::ZERO, U0Wide::ZERO, U0Wide::ZERO, U0Wide::ZERO],
    Saturating
  );
  check_const_views!(
    B0Wide,
    U0Wide,
    [U0Wide::ZERO, U0Wide::ZERO, U0Wide::ZERO, U0Wide::ZERO],
    FixedBits::from_uint
  );

  check_const_views!(Wrapping<Tag>, Tag, [Tag, Tag, Tag, Tag], Wrapping);
  check_const_views!(Saturating<Tag>, Tag, [Tag, Tag, Tag, Tag], Saturating);
}

#[test]
fn in_place_operator_mutations_through_mutable_views_affect_the_original() {
  let mut x = u7::MAX;
  *Wrapping::from_mut(&mut x) += u7::ONE;
  assert_eq!(x, u7::ZERO);

  let mut y = u7::new(100);
  *Saturating::from_mut(&mut y) += u7::new(50);
  assert_eq!(y, u7::MAX);

  let mut z: u256 = n!(0xff);
  *FixedBits::from_mut(&mut z) <<= 256u32;
  assert_eq!(z, u256::ZERO);

  let mut row = [u7::new(120), u7::MAX];
  for cell in Wrapping::from_slice_mut(&mut row) {
    *cell += u7::new(10);
  }
  assert_eq!(row, [u7::new(2), u7::new(9)]);

  let mut clamped = [i7::MIN, i7::MAX];
  for cell in Saturating::from_array_mut(&mut clamped) {
    *cell -= i7::new(5);
  }
  assert_eq!(clamped, [i7::MIN, i7::new(58)]);

  let mut masks: [u256; 2] = [n!(0x0f0f), u256::MAX];
  for mask in FixedBits::from_slice_mut(&mut masks) {
    *mask >>= 8u32;
  }
  assert_eq!(masks[0], n!(0x0f as u256));
  assert_eq!(masks[1].leading_zeros(), 8);
}

#[test]
fn shared_interior_mutability_views_preserve_cell_permissions() {
  let cell = Cell::new(10u64);
  let w_cell = Wrapping::from_ref(&cell);
  assert_eq!(
    ptr::from_ref(w_cell).cast::<()>(),
    ptr::from_ref(&cell).cast::<()>()
  );
  w_cell.0.set(25);
  assert_eq!(cell.get(), 25);

  let s_cell = Saturating::from_ref(&cell);
  s_cell.0.set(99);
  assert_eq!(cell.get(), 99);

  let cells = [Cell::new(1u64), Cell::new(2), Cell::new(3)];
  let w_slice = Wrapping::from_slice(&cells);
  w_slice[1].0.set(20);
  let back_slice = Wrapping::as_inner_slice(w_slice);
  back_slice[2].set(30);
  assert_eq!(
    [cells[0].get(), cells[1].get(), cells[2].get()],
    [1, 20, 30]
  );

  let s_arr = Saturating::from_array_ref(&cells);
  s_arr[0].0.set(10);
  let back_arr = Saturating::as_inner_array(s_arr);
  back_arr[1].set(200);
  assert_eq!(
    [cells[0].get(), cells[1].get(), cells[2].get()],
    [10, 200, 30]
  );
}

// ---------------------------------------------------------------------------
// Heap views (`Vec`, `Box<[T]>`, `Rc<[T]>`, `Arc<[T]>`) and `Box`-backed integers.
// ---------------------------------------------------------------------------

#[cfg(any(feature = "std", feature = "alloc"))]
mod heap_views {
  use core::{cell::Cell, ptr};
  #[cfg(target_has_atomic = "ptr")]
  use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
  };
  use std::{boxed::Box, rc::Rc, vec, vec::Vec};

  use typenum::{U0, U8, U24, U64, U256};

  use super::Tag;
  use crate::{
    ArrayInteger, ByteArray, FixedBits, FromLimbs, Int, Saturating, Uint, Wrapping, b0, b8, b64,
    b256, i0, i256, u0, u256,
  };

  /// A single-threaded drop-counting item for verifying exact destructor counts across `Vec`,
  /// `Box<[T]>` and `Rc<[T]>` transparent view conversions.
  #[derive(Clone, Debug)]
  struct RcDropItem {
    id: u64,
    drops: Rc<Cell<usize>>,
  }

  impl PartialEq for RcDropItem {
    fn eq(&self, other: &Self) -> bool {
      self.id == other.id
    }
  }

  impl Eq for RcDropItem {}

  impl Drop for RcDropItem {
    fn drop(&mut self) {
      self.drops.set(self.drops.get() + 1);
    }
  }

  /// A thread-safe drop-counting item for verifying exact destructor counts across `Arc<[T]>`
  /// transparent view conversions.
  #[cfg(target_has_atomic = "ptr")]
  #[derive(Clone, Debug)]
  struct ArcDropItem {
    id: u64,
    drops: Arc<AtomicUsize>,
  }

  #[cfg(target_has_atomic = "ptr")]
  impl PartialEq for ArcDropItem {
    fn eq(&self, other: &Self) -> bool {
      self.id == other.id
    }
  }

  #[cfg(target_has_atomic = "ptr")]
  impl Eq for ArcDropItem {}

  #[cfg(target_has_atomic = "ptr")]
  impl Drop for ArcDropItem {
    fn drop(&mut self) {
      self.drops.fetch_add(1, Ordering::SeqCst);
    }
  }

  /// Exercises `from_vec`, `into_inner_vec`, `from_boxed_slice`, `into_inner_boxed_slice`,
  /// `from_rc_slice` and `into_inner_rc_slice` on `$wrapper` over `$inner`: empty, spare-capacity,
  /// round-trip, direct drop as `$wrapper`, and shared `Rc` with a second strong owner and `Weak`
  /// pointers in both drop orders.
  macro_rules! check_heap_views {
    ($wrapper:ty, $inner:ty, $sample:expr, $wrap:expr) => {{
      let sample = $sample;
      let wrap: fn($inner) -> $wrapper = $wrap;

      // 1. Empty `Vec` (`capacity == 0`, or `usize::MAX` for ZSTs).
      let empty_vec: Vec<$inner> = Vec::new();
      let empty_ptr = empty_vec.as_ptr().cast::<()>();
      let empty_cap = empty_vec.capacity();
      let w_empty_vec = <$wrapper>::from_vec(empty_vec);
      assert!(w_empty_vec.is_empty());
      assert_eq!(w_empty_vec.capacity(), empty_cap);
      assert_eq!(w_empty_vec.as_ptr().cast::<()>(), empty_ptr);
      let back_empty_vec = <$wrapper>::into_inner_vec(w_empty_vec);
      assert!(back_empty_vec.is_empty());
      assert_eq!(back_empty_vec.capacity(), empty_cap);
      assert_eq!(back_empty_vec.as_ptr().cast::<()>(), empty_ptr);

      // 2. Empty `Vec` with reserved capacity (`len == 0, capacity >= 6`), mutated as `$wrapper`.
      let reserved: Vec<$inner> = Vec::with_capacity(6);
      let reserved_ptr = reserved.as_ptr().cast::<()>();
      let reserved_cap = reserved.capacity();
      let mut w_reserved = <$wrapper>::from_vec(reserved);
      assert!(w_reserved.is_empty());
      assert_eq!(w_reserved.capacity(), reserved_cap);
      assert_eq!(w_reserved.as_ptr().cast::<()>(), reserved_ptr);
      w_reserved.push(wrap(sample(0)));
      assert_eq!(w_reserved.as_ptr().cast::<()>(), reserved_ptr);
      assert_eq!(w_reserved.capacity(), reserved_cap);
      let back_reserved = <$wrapper>::into_inner_vec(w_reserved);
      assert_eq!(back_reserved.as_ptr().cast::<()>(), reserved_ptr);
      assert_eq!(back_reserved.capacity(), reserved_cap);
      assert_eq!(back_reserved, vec![sample(0)]);

      // 3. Populated `Vec` with `capacity > len`: round-trip AND direct drop as `Vec<$wrapper>`.
      let mut vec_in: Vec<$inner> = Vec::with_capacity(11);
      vec_in.push(sample(0));
      vec_in.push(sample(1));
      vec_in.push(sample(2));
      assert!(vec_in.capacity() > vec_in.len());
      let vec_ptr = vec_in.as_ptr().cast::<()>();
      let vec_cap = vec_in.capacity();

      let mut w_vec = <$wrapper>::from_vec(vec_in);
      assert_eq!(w_vec.len(), 3);
      assert_eq!(w_vec.capacity(), vec_cap);
      assert_eq!(w_vec.as_ptr().cast::<()>(), vec_ptr);
      assert_eq!(
        w_vec,
        vec![wrap(sample(0)), wrap(sample(1)), wrap(sample(2))]
      );
      w_vec[1] = wrap(sample(3));

      let back_vec = <$wrapper>::into_inner_vec(w_vec);
      assert_eq!(back_vec.len(), 3);
      assert_eq!(back_vec.capacity(), vec_cap);
      assert_eq!(back_vec.as_ptr().cast::<()>(), vec_ptr);
      assert_eq!(back_vec, vec![sample(0), sample(3), sample(2)]);

      // Convert back to `Vec<$wrapper>` and drop directly to exercise `$wrapper`'s drop glue.
      let drop_as_wrapped = <$wrapper>::from_vec(back_vec);
      assert_eq!(drop_as_wrapped.as_ptr().cast::<()>(), vec_ptr);
      drop(drop_as_wrapped);

      // 4. `Box<[T]>`: empty, round-trip with mutation, and direct drop as `Box<[$wrapper]>`.
      let empty_box: Box<[$inner]> = Box::from([]);
      let empty_box_ptr = empty_box.as_ptr().cast::<()>();
      let w_empty_box = <$wrapper>::from_boxed_slice(empty_box);
      assert!(w_empty_box.is_empty());
      assert_eq!(w_empty_box.as_ptr().cast::<()>(), empty_box_ptr);
      let back_empty_box = <$wrapper>::into_inner_boxed_slice(w_empty_box);
      assert!(back_empty_box.is_empty());
      assert_eq!(back_empty_box.as_ptr().cast::<()>(), empty_box_ptr);

      let box_in: Box<[$inner]> = Box::from([sample(0), sample(1), sample(2)]);
      let box_ptr = box_in.as_ptr().cast::<()>();
      let mut w_box = <$wrapper>::from_boxed_slice(box_in);
      assert_eq!(w_box.len(), 3);
      assert_eq!(w_box.as_ptr().cast::<()>(), box_ptr);
      assert_eq!(
        &*w_box,
        &[wrap(sample(0)), wrap(sample(1)), wrap(sample(2))]
      );
      w_box[2] = wrap(sample(3));
      let back_box = <$wrapper>::into_inner_boxed_slice(w_box);
      assert_eq!(back_box.len(), 3);
      assert_eq!(back_box.as_ptr().cast::<()>(), box_ptr);
      assert_eq!(&*back_box, &[sample(0), sample(1), sample(3)]);
      let drop_box_wrapped = <$wrapper>::from_boxed_slice(back_box);
      assert_eq!(drop_box_wrapped.as_ptr().cast::<()>(), box_ptr);
      drop(drop_box_wrapped);

      // 5. `Rc<[T]>`: empty, sole owner, and shared strong owners + `Weak` in both drop orders.
      let empty_rc: Rc<[$inner]> = Rc::from([]);
      let empty_rc_ptr = empty_rc.as_ptr().cast::<()>();
      let w_empty_rc = <$wrapper>::from_rc_slice(empty_rc);
      assert!(w_empty_rc.is_empty());
      assert_eq!(w_empty_rc.as_ptr().cast::<()>(), empty_rc_ptr);
      let back_empty_rc = <$wrapper>::into_inner_rc_slice(w_empty_rc);
      assert!(back_empty_rc.is_empty());
      assert_eq!(back_empty_rc.as_ptr().cast::<()>(), empty_rc_ptr);

      // Shared `Rc`: `Rc<[$inner]>` drops first, `Rc<[$wrapper]>` drops elements last while both
      // `Weak<[$inner]>` and `Weak<[$wrapper]>` stay alive.
      let rc_in: Rc<[$inner]> = Rc::from([sample(0), sample(1), sample(2)]);
      let rc_ptr = rc_in.as_ptr().cast::<()>();
      let rc_second = Rc::clone(&rc_in);
      let weak_inner = Rc::downgrade(&rc_in);
      let w_rc = <$wrapper>::from_rc_slice(rc_in);
      assert_eq!(w_rc.len(), 3);
      assert_eq!(w_rc.as_ptr().cast::<()>(), rc_ptr);
      assert_eq!(Rc::strong_count(&w_rc), 2);
      assert_eq!(Rc::weak_count(&w_rc), 1);
      let weak_wrapped = Rc::downgrade(&w_rc);
      assert_eq!(Rc::weak_count(&w_rc), 2);
      assert_eq!(
        &*weak_inner.upgrade().expect("alive"),
        &[sample(0), sample(1), sample(2)]
      );
      drop(rc_second);
      assert_eq!(Rc::strong_count(&w_rc), 1);
      assert_eq!(
        &*weak_wrapped.upgrade().expect("alive"),
        &[wrap(sample(0)), wrap(sample(1)), wrap(sample(2))]
      );
      drop(w_rc);
      assert!(weak_inner.upgrade().is_none());
      assert!(weak_wrapped.upgrade().is_none());
      drop(weak_inner);
      drop(weak_wrapped);

      // Reverse drop order: `Rc<[$wrapper]>` clone drops first, `Rc<[$inner]>` drops elements last.
      let w_rc_start: Rc<[$wrapper]> = Rc::from([wrap(sample(1)), wrap(sample(3))]);
      let w_rc_ptr = w_rc_start.as_ptr().cast::<()>();
      let w_rc_keep = Rc::clone(&w_rc_start);
      let weak_w2 = Rc::downgrade(&w_rc_start);
      let inner_rc = <$wrapper>::into_inner_rc_slice(w_rc_start);
      assert_eq!(inner_rc.as_ptr().cast::<()>(), w_rc_ptr);
      assert_eq!(Rc::strong_count(&inner_rc), 2);
      let weak_i2 = Rc::downgrade(&inner_rc);
      drop(w_rc_keep);
      assert_eq!(Rc::strong_count(&inner_rc), 1);
      assert_eq!(&*weak_i2.upgrade().expect("alive"), &[sample(1), sample(3)]);
      drop(inner_rc);
      assert!(weak_w2.upgrade().is_none());
      assert!(weak_i2.upgrade().is_none());
      drop(weak_w2);
      drop(weak_i2);
    }};
  }

  /// Exercises `from_arc_slice` and `into_inner_arc_slice` on `$wrapper` over `$inner`: empty,
  /// sole owner, and shared `Arc` with a second strong owner and `Weak` pointers in both drop
  /// orders.
  #[cfg(target_has_atomic = "ptr")]
  macro_rules! check_arc_views {
    ($wrapper:ty, $inner:ty, $sample:expr, $wrap:expr) => {{
      let sample = $sample;
      let wrap: fn($inner) -> $wrapper = $wrap;

      let empty_arc: Arc<[$inner]> = Arc::from([]);
      let empty_arc_ptr = empty_arc.as_ptr().cast::<()>();
      let w_empty_arc = <$wrapper>::from_arc_slice(empty_arc);
      assert!(w_empty_arc.is_empty());
      assert_eq!(w_empty_arc.as_ptr().cast::<()>(), empty_arc_ptr);
      let back_empty_arc = <$wrapper>::into_inner_arc_slice(w_empty_arc);
      assert!(back_empty_arc.is_empty());
      assert_eq!(back_empty_arc.as_ptr().cast::<()>(), empty_arc_ptr);

      // Shared `Arc`: `Arc<[$inner]>` drops first, `Arc<[$wrapper]>` drops elements last while
      // `Weak<[$inner]>` and `Weak<[$wrapper]>` remain alive.
      let arc_in: Arc<[$inner]> = Arc::from([sample(0), sample(1), sample(2)]);
      let arc_ptr = arc_in.as_ptr().cast::<()>();
      let arc_second = Arc::clone(&arc_in);
      let weak_inner = Arc::downgrade(&arc_in);
      let w_arc = <$wrapper>::from_arc_slice(arc_in);
      assert_eq!(w_arc.len(), 3);
      assert_eq!(w_arc.as_ptr().cast::<()>(), arc_ptr);
      assert_eq!(Arc::strong_count(&w_arc), 2);
      assert_eq!(Arc::weak_count(&w_arc), 1);
      let weak_wrapped = Arc::downgrade(&w_arc);
      assert_eq!(Arc::weak_count(&w_arc), 2);
      assert_eq!(
        &*weak_inner.upgrade().expect("alive"),
        &[sample(0), sample(1), sample(2)]
      );
      drop(arc_second);
      assert_eq!(Arc::strong_count(&w_arc), 1);
      assert_eq!(
        &*weak_wrapped.upgrade().expect("alive"),
        &[wrap(sample(0)), wrap(sample(1)), wrap(sample(2))]
      );
      drop(w_arc);
      assert!(weak_inner.upgrade().is_none());
      assert!(weak_wrapped.upgrade().is_none());
      drop(weak_inner);
      drop(weak_wrapped);

      // Reverse drop order: `Arc<[$wrapper]>` clone drops first, `Arc<[$inner]>` drops last.
      let w_arc_start: Arc<[$wrapper]> = Arc::from([wrap(sample(1)), wrap(sample(3))]);
      let w_arc_ptr = w_arc_start.as_ptr().cast::<()>();
      let w_arc_keep = Arc::clone(&w_arc_start);
      let weak_w2 = Arc::downgrade(&w_arc_start);
      let inner_arc = <$wrapper>::into_inner_arc_slice(w_arc_start);
      assert_eq!(inner_arc.as_ptr().cast::<()>(), w_arc_ptr);
      assert_eq!(Arc::strong_count(&inner_arc), 2);
      let weak_i2 = Arc::downgrade(&inner_arc);
      drop(w_arc_keep);
      assert_eq!(Arc::strong_count(&inner_arc), 1);
      assert_eq!(&*weak_i2.upgrade().expect("alive"), &[sample(1), sample(3)]);
      drop(inner_arc);
      assert!(weak_w2.upgrade().is_none());
      assert!(weak_i2.upgrade().is_none());
      drop(weak_w2);
      drop(weak_i2);
    }};
  }

  /// Exercises all heap views (`Vec`, `Box<[T]>`, `Rc<[T]>`, and `Arc<[T]>` where atomic pointers
  /// exist) on `$wrapper` over `$inner`.
  macro_rules! check_all_heap_views {
    ($wrapper:ty, $inner:ty, $sample:expr, $wrap:expr) => {{
      check_heap_views!($wrapper, $inner, $sample, $wrap);
      #[cfg(target_has_atomic = "ptr")]
      check_arc_views!($wrapper, $inner, $sample, $wrap);
    }};
  }

  #[test]
  fn heap_views_across_native_array_and_zero_sized_types() {
    // Native primitives and native-backed numo integers.
    check_all_heap_views!(Wrapping<u8>, u8, |i: usize| (i as u8) * 17 + 3, Wrapping);
    check_all_heap_views!(
      Saturating<u8>,
      u8,
      |i: usize| (i as u8) * 17 + 3,
      Saturating
    );
    check_all_heap_views!(
      Wrapping<u64>,
      u64,
      |i: usize| (i as u64) * 0x0102_0304_0506_0708 + 1,
      Wrapping
    );
    check_all_heap_views!(
      Saturating<u64>,
      u64,
      |i: usize| (i as u64) * 0x0102_0304_0506_0708 + 1,
      Saturating
    );
    check_all_heap_views!(
      Wrapping<i64>,
      i64,
      |i: usize| (i as i64) * -1_000_003 + 7,
      Wrapping
    );
    check_all_heap_views!(
      Saturating<i64>,
      i64,
      |i: usize| (i as i64) * -1_000_003 + 7,
      Saturating
    );
    check_all_heap_views!(
      b8,
      Uint<U8>,
      |i: usize| Uint::<U8>::new((i as u8) * 31 + 5),
      FixedBits::from_uint
    );
    check_all_heap_views!(
      b64,
      Uint<U64>,
      |i: usize| Uint::<U64>::new((i as u64) * 0x1111_2222_3333_4444 + 9),
      FixedBits::from_uint
    );

    // Array storages (`[u64; 4]`, `[u8; 3]`, `[u128; 2]`).
    let sample_u256 = |i: usize| u256::from_limbs([i as u64 + 1, 0xaa, 0xbb, i as u64 * 7]);
    let sample_i256 = |i: usize| i256::from_limbs([i as u64 + 5, 0, 0, u64::MAX - i as u64]);
    check_all_heap_views!(Wrapping<u256>, u256, sample_u256, Wrapping);
    check_all_heap_views!(Saturating<u256>, u256, sample_u256, Saturating);
    check_all_heap_views!(Wrapping<i256>, i256, sample_i256, Wrapping);
    check_all_heap_views!(Saturating<i256>, i256, sample_i256, Saturating);
    check_all_heap_views!(b256, u256, sample_u256, FixedBits::from_uint);

    type U24Bytes = Uint<U24, [u8; 3]>;
    type B24Bytes = FixedBits<U24, [u8; 3]>;
    let sample_u24 = |i: usize| U24Bytes::from_limbs([i as u8 + 1, i as u8 + 2, i as u8 + 3]);
    check_all_heap_views!(Wrapping<U24Bytes>, U24Bytes, sample_u24, Wrapping);
    check_all_heap_views!(Saturating<U24Bytes>, U24Bytes, sample_u24, Saturating);
    check_all_heap_views!(B24Bytes, U24Bytes, sample_u24, FixedBits::from_uint);

    type U256Wide = Uint<U256, [u128; 2]>;
    type B256Wide = FixedBits<U256, [u128; 2]>;
    let sample_wide = |i: usize| U256Wide::from_limbs([i as u128 + 11, (i as u128) << 70]);
    check_all_heap_views!(Wrapping<U256Wide>, U256Wide, sample_wide, Wrapping);
    check_all_heap_views!(Saturating<U256Wide>, U256Wide, sample_wide, Saturating);
    check_all_heap_views!(B256Wide, U256Wide, sample_wide, FixedBits::from_uint);

    // Zero-sized types: `u0`, `i0`, `b0` (`[u64; 0]`), `[u8; 0]`, `[u128; 0]`, and `Tag`.
    check_all_heap_views!(Wrapping<u0>, u0, |_: usize| u0::ZERO, Wrapping);
    check_all_heap_views!(Saturating<u0>, u0, |_: usize| u0::ZERO, Saturating);
    check_all_heap_views!(Wrapping<i0>, i0, |_: usize| i0::ZERO, Wrapping);
    check_all_heap_views!(Saturating<i0>, i0, |_: usize| i0::ZERO, Saturating);
    check_all_heap_views!(b0, u0, |_: usize| u0::ZERO, FixedBits::from_uint);

    type U0Byte = Uint<U0, [u8; 0]>;
    type B0Byte = FixedBits<U0, [u8; 0]>;
    check_all_heap_views!(Wrapping<U0Byte>, U0Byte, |_: usize| U0Byte::ZERO, Wrapping);
    check_all_heap_views!(
      B0Byte,
      U0Byte,
      |_: usize| U0Byte::ZERO,
      FixedBits::from_uint
    );

    type U0Wide = Uint<U0, [u128; 0]>;
    type B0Wide = FixedBits<U0, [u128; 0]>;
    check_all_heap_views!(
      Saturating<U0Wide>,
      U0Wide,
      |_: usize| U0Wide::ZERO,
      Saturating
    );
    check_all_heap_views!(
      B0Wide,
      U0Wide,
      |_: usize| U0Wide::ZERO,
      FixedBits::from_uint
    );

    check_all_heap_views!(Wrapping<Tag>, Tag, |_: usize| Tag, Wrapping);
    check_all_heap_views!(Saturating<Tag>, Tag, |_: usize| Tag, Saturating);
  }

  #[test]
  fn box_backed_integers_through_all_eighteen_views() {
    type BoxUint = Uint<U256, Box<[u64; 4]>>;
    type BoxInt = Int<U256, Box<[u64; 4]>>;
    type BoxBits = FixedBits<U256, Box<[u64; 4]>>;

    let make_uint = |i: usize| BoxUint::from_limbs([i as u64 + 10, 1, 2, i as u64 + 30]);
    let make_int = |i: usize| -BoxInt::from_limbs([i as u64 + 1, 0, 0, 1]);

    // Reference, slice and array views over `Box`-backed integers, verifying both outer addresses
    // and inner heap-limb allocation addresses (in-place mutation without reallocating).
    check_const_views!(
      Wrapping<BoxUint>,
      BoxUint,
      [make_uint(0), make_uint(1), make_uint(2), make_uint(3)],
      Wrapping
    );
    check_const_views!(
      Saturating<BoxInt>,
      BoxInt,
      [make_int(0), make_int(1), make_int(2), make_int(3)],
      Saturating
    );
    check_const_views!(
      BoxBits,
      BoxUint,
      [make_uint(0), make_uint(1), make_uint(2), make_uint(3)],
      FixedBits::from_uint
    );

    let mut boxed_u = make_uint(5);
    let inner_limbs_addr = boxed_u.as_limbs().as_ptr();
    *Wrapping::from_mut(&mut boxed_u) += &BoxUint::from(7u64);
    assert_eq!(boxed_u.as_limbs().as_ptr(), inner_limbs_addr);
    assert_eq!(boxed_u.as_limbs()[0], 22);

    *Saturating::from_mut(&mut boxed_u) += &BoxUint::from(3u64);
    assert_eq!(boxed_u.as_limbs().as_ptr(), inner_limbs_addr);
    assert_eq!(boxed_u.as_limbs()[0], 25);

    *FixedBits::from_mut(&mut boxed_u) <<= 4u32;
    assert_eq!(boxed_u.as_limbs().as_ptr(), inner_limbs_addr);
    assert_eq!(boxed_u.as_limbs()[0], 25 << 4);
    assert_eq!(
      FixedBits::from_ref(&boxed_u).to_be_bytes(),
      boxed_u.to_be_bytes()
    );

    // Preserve each element's inner `Box<[u64; 4]>` pointer across `Vec` -> `FixedBits` -> `Vec`.
    let raw_vec = vec![make_uint(0), make_uint(1)];
    let elem0_limbs = raw_vec[0].as_limbs().as_ptr();
    let elem1_limbs = raw_vec[1].as_limbs().as_ptr();
    let vec_buf = raw_vec.as_ptr().cast::<()>();
    let fb_vec = BoxBits::from_vec(raw_vec);
    assert_eq!(fb_vec.as_ptr().cast::<()>(), vec_buf);
    assert_eq!(fb_vec[0].as_uint().as_limbs().as_ptr(), elem0_limbs);
    assert_eq!(fb_vec[1].as_uint().as_limbs().as_ptr(), elem1_limbs);
    let raw_vec_back = BoxBits::into_inner_vec(fb_vec);
    assert_eq!(raw_vec_back[0].as_limbs().as_ptr(), elem0_limbs);
    assert_eq!(raw_vec_back[1].as_limbs().as_ptr(), elem1_limbs);
    drop(raw_vec_back);

    // Full heap-view matrix (`Vec`, `Box<[T]>`, `Rc<[T]>`, `Arc<[T]>`) on `Box`-backed integers.
    check_all_heap_views!(Wrapping<BoxUint>, BoxUint, make_uint, Wrapping);
    check_all_heap_views!(Saturating<BoxUint>, BoxUint, make_uint, Saturating);
    check_all_heap_views!(Wrapping<BoxInt>, BoxInt, make_int, Wrapping);
    check_all_heap_views!(Saturating<BoxInt>, BoxInt, make_int, Saturating);
    check_all_heap_views!(BoxBits, BoxUint, make_uint, FixedBits::from_uint);
  }

  #[test]
  fn exact_drop_counts_on_vec_boxed_slice_and_shared_slices() {
    let drops = Rc::new(Cell::new(0usize));
    let item = |id: u64| RcDropItem {
      id,
      drops: Rc::clone(&drops),
    };

    // `Vec` with spare capacity (`len == 3, cap >= 8`): 0 drops across conversions, 3 on drop.
    let mut v = Vec::with_capacity(8);
    v.extend([item(1), item(2), item(3)]);
    let w = Wrapping::from_vec(v);
    assert_eq!(drops.get(), 0);
    let v = Wrapping::into_inner_vec(w);
    assert_eq!(drops.get(), 0);
    let s = Saturating::from_vec(v);
    assert_eq!(drops.get(), 0);
    drop(s);
    assert_eq!(drops.get(), 3);

    // `Box<[T]>`: 0 drops across conversions, 2 on drop.
    drops.set(0);
    let b: Box<[RcDropItem]> = Box::from([item(10), item(20)]);
    let wb = Wrapping::from_boxed_slice(b);
    assert_eq!(drops.get(), 0);
    let b = Wrapping::into_inner_boxed_slice(wb);
    let sb = Saturating::from_boxed_slice(b);
    assert_eq!(drops.get(), 0);
    drop(sb);
    assert_eq!(drops.get(), 2);

    // `Rc<[T]>` with second strong owner and `Weak`: elements drop once when last strong drops.
    drops.set(0);
    let rc: Rc<[RcDropItem]> = Rc::from([item(100), item(200), item(300)]);
    let rc_clone = Rc::clone(&rc);
    let weak = Rc::downgrade(&rc);
    let w_rc = Wrapping::from_rc_slice(rc);
    assert_eq!(drops.get(), 0);
    drop(rc_clone);
    assert_eq!(drops.get(), 0);
    assert!(weak.upgrade().is_some());
    drop(w_rc);
    assert_eq!(drops.get(), 3);
    assert!(weak.upgrade().is_none());
    drop(weak);
    assert_eq!(drops.get(), 3);

    // `Rc<[Cell<u64>]>` interior mutability shared across `Rc<[Cell<u64>]>` and
    // `Rc<[Wrapping<Cell<u64>>]>`.
    let rc_cells: Rc<[Cell<u64>]> = Rc::from([Cell::new(1), Cell::new(2)]);
    let rc_cells_clone = Rc::clone(&rc_cells);
    let w_rc_cells = Wrapping::from_rc_slice(rc_cells);
    w_rc_cells[0].0.set(77);
    rc_cells_clone[1].set(88);
    assert_eq!(rc_cells_clone[0].get(), 77);
    assert_eq!(w_rc_cells[1].0.get(), 88);
    let back_rc_cells = Wrapping::into_inner_rc_slice(w_rc_cells);
    assert_eq!(back_rc_cells[0].get(), 77);
    assert_eq!(back_rc_cells[1].get(), 88);

    #[cfg(target_has_atomic = "ptr")]
    {
      let arc_drops = Arc::new(AtomicUsize::new(0));
      let arc_item = |id: u64| ArcDropItem {
        id,
        drops: Arc::clone(&arc_drops),
      };

      let arc: Arc<[ArcDropItem]> = Arc::from([arc_item(1), arc_item(2), arc_item(3)]);
      let arc_clone = Arc::clone(&arc);
      let arc_weak = Arc::downgrade(&arc);
      let s_arc = Saturating::from_arc_slice(arc);
      assert_eq!(arc_drops.load(Ordering::SeqCst), 0);
      drop(arc_clone);
      assert_eq!(arc_drops.load(Ordering::SeqCst), 0);
      assert!(arc_weak.upgrade().is_some());
      let raw_arc = Saturating::into_inner_arc_slice(s_arc);
      let w_arc = Wrapping::from_arc_slice(raw_arc);
      assert_eq!(arc_drops.load(Ordering::SeqCst), 0);
      drop(w_arc);
      assert_eq!(arc_drops.load(Ordering::SeqCst), 3);
      assert!(arc_weak.upgrade().is_none());
      drop(arc_weak);
      assert_eq!(arc_drops.load(Ordering::SeqCst), 3);
    }
  }
}
