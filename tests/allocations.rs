//! The allocations and the frees of the operations of the integers in a heap storage, counted by a
//! global allocator that this test binary alone has.
//!
//! The address of the limbs shows where a result lives, and not an allocation that came and went:
//! an operation may allocate, free and end at the address it started from. So each check counts the
//! calls of the allocator around one operation, on the thread of its test, and compares them with
//! what the heap storages promise: an operation builds only the integers that it returns, none
//! when it returns `None` or an error, and one that takes its integer by value stores its result
//! in that allocation, where the storage holds its value in place, as a `Box` does. The casts of
//! the cast traits, such as `checked_cast` and `widen`, are the exception there: they build their
//! target from the words of their source. A shared storage never writes a value that it holds: a
//! result is a new allocation, unless it is the allocation of an operand, which it then shares or
//! takes over, as the absolute value of a value that is not negative and the conversions into a
//! non-zero integer do, and an integer that an operation takes gives up its share unless the
//! result is its allocation, which frees the allocation only where no other owner holds it.
//!
//! The digits and the forms that return a `Vec` or a `String` are counted too, in a heap storage
//! and in the inline twin: a constructor from digits builds the integer that it returns and
//! nothing for `None`, the iterator of the digits, least significant first, allocates nothing, and
//! a form that returns a `Vec` or a `String` allocates it once, with a capacity that it does not
//! outgrow, and not at all where it is empty.
//!
//! The decimals over a heap storage are counted last, by the same rules but one, which their docs
//! give: a decimal stores the value that it computed, so in a shared storage a result that equals
//! an operand is a new allocation, and not a share of the operand.

#![cfg(any(
  feature = "std",
  feature = "alloc",
  all(feature = "triomphe", target_has_atomic = "ptr")
))]

#[cfg(any(feature = "std", feature = "alloc"))]
use std::rc::Rc;
#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
use std::sync::Arc;
use std::{
  alloc::{GlobalAlloc, Layout, System},
  cell::Cell,
  hint::black_box,
  thread::LocalKey,
};

use numo::{
  ArrayInteger, B256, CheckedCastFrom, CheckedOps, ExtendedGcd, FixedBits, FixedByteSeq,
  FixedBytes, FixedInteger, FixedNonZero, FromLimbs, Int, IntegerBits, IntegerByteOrder,
  IntegerFloat, IntegerMath, IntegerOne, ModularOps, NonZeroInt, NonZeroLimits, NonZeroUint,
  Saturating, SaturatingOps, SignedBits, SignedFixedInteger, SignedNonZero, Uint, UnsignedBits,
  UnsignedDigits, UnsignedFixedInteger, UnsignedMath, UnsignedNonZero, WidenFrom, Wrapping,
  WrappingOps,
  typenum::{U0, U7, U12, U100, U128, U130, U256},
};
#[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
use triomphe::Arc as TriompheArc;

/// The system allocator, with the calls of each thread counted.
struct Counting;

thread_local! {
  /// The calls of `alloc`, `alloc_zeroed` and `realloc` on this thread.
  static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };

  /// The calls of `dealloc` on this thread.
  static FREES: Cell<usize> = const { Cell::new(0) };

  /// The calls of `alloc_zeroed` on this thread, which `ALLOCATIONS` counts too.
  static ZEROED: Cell<usize> = const { Cell::new(0) };
}

/// Adds one to `counter` on this thread.
///
/// The standard library guarantees that its thread-locals never allocate with the global
/// allocator, also on a target that allocates their storage on first use, and these cells have a
/// constant initializer and no destructor, so an access registers nothing: the allocator is not
/// entered again from here. `try_with` leaves a call uncounted that arrives while the locals of its
/// thread are being destroyed, and the addition wraps, so that nothing here can panic, which an
/// allocator must not do.
fn count(counter: &'static LocalKey<Cell<usize>>) {
  let _ = counter.try_with(|calls| calls.set(calls.get().wrapping_add(1)));
}

// SAFETY: each method gives its arguments unchanged to the method of the same name of `System`
// and returns what that returns. So what a caller must guarantee to this allocator is what
// `System` requires, the blocks of this allocator are those of `System`, and `System` keeps the
// contract of `GlobalAlloc` towards the caller. The counting touches no block and cannot unwind.
unsafe impl GlobalAlloc for Counting {
  unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
    count(&ALLOCATIONS);
    // SAFETY: the caller guarantees that `layout` has a size that is not zero.
    unsafe { System.alloc(layout) }
  }

  unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
    count(&ALLOCATIONS);
    count(&ZEROED);
    // SAFETY: the caller guarantees that `layout` has a size that is not zero.
    unsafe { System.alloc_zeroed(layout) }
  }

  unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    count(&ALLOCATIONS);
    // SAFETY: the caller guarantees that `ptr` is a block that this allocator, and so `System`,
    // has allocated and not freed, that `layout` is the layout it was allocated with, and that
    // `new_size` is not zero and does not overflow `isize` when it is rounded up to the alignment
    // of `layout`.
    unsafe { System.realloc(ptr, layout, new_size) }
  }

  unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
    count(&FREES);
    // SAFETY: the caller guarantees that `ptr` is a block that this allocator, and so `System`,
    // has allocated and not freed, and that `layout` is the layout it was allocated with.
    unsafe { System.dealloc(ptr, layout) }
  }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// What `operation` returns, with the allocations and the frees of this thread while it ran. The
/// result is still alive when the counts are read, so its own allocation is not freed in them.
///
/// The result goes through `black_box`, and so do the operands that the tests build: an optimizing
/// compiler may remove an allocation that nothing observes, with its free, and the counts are
/// those of the operations as written only while every value in them is observed.
fn counted<T>(operation: impl FnOnce() -> T) -> (T, [usize; 2]) {
  let before = [ALLOCATIONS.get(), FREES.get()];
  let result = black_box(operation());
  let after = [ALLOCATIONS.get(), FREES.get()];
  (
    result,
    [
      after[0].wrapping_sub(before[0]),
      after[1].wrapping_sub(before[1]),
    ],
  )
}

/// Asserts that `$operation` allocates `$allocations` times and frees `$frees` times, and gives its
/// result. The operation borrows what it only reads and takes what it consumes, so a consumed
/// operand that the operation does not return is freed inside the count, and a borrowed one is
/// not.
macro_rules! allocates {
  ($allocations:expr, $frees:expr; $operation:expr) => {{
    let (result, counts) = counted(|| $operation);
    assert_eq!(counts, [$allocations, $frees], "{}", stringify!($operation));
    result
  }};
}

/// Heap working-space allocations per spilling call when `WORK_STACK` is zero and an allocator
/// feature is enabled.
const WORK: usize =
  (numo::WORK_STACK == 0 && cfg!(any(feature = "std", feature = "alloc"))) as usize;

/// The inline twin of `Boxed` and of each `Shared`.
type Inline = Uint<U256, [u64; 4]>;

/// Asserts that `operation` panics without allocating or freeing any block before entering the
/// panic machinery.
fn assert_panics_without_allocating<T>(operation: impl FnOnce() -> T) {
  static HOOK: std::sync::Once = std::sync::Once::new();
  thread_local! {
    static AT_PANIC: Cell<Option<[usize; 2]>> = const { Cell::new(None) };
  }
  HOOK.call_once(|| {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
      let silent = AT_PANIC.with(|slot| match slot.get() {
        Some(_) => {
          slot.set(Some([ALLOCATIONS.get(), FREES.get()]));
          true
        }
        None => false,
      });
      if !silent {
        previous(info);
      }
    }));
  });
  AT_PANIC.with(|slot| slot.set(Some([0, 0])));
  let _ = std::panic::catch_unwind(|| black_box(Inline::MAX).strict_add(&black_box(Inline::ONE)));
  AT_PANIC.with(|slot| slot.set(None));

  AT_PANIC.with(|slot| slot.set(Some([0, 0])));
  let before = [ALLOCATIONS.get(), FREES.get()];
  let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation));
  let at_panic = AT_PANIC
    .with(|slot| slot.replace(None))
    .expect("captured slot");
  assert!(result.is_err(), "expected operation to panic");
  let counts = [
    at_panic[0].wrapping_sub(before[0]),
    at_panic[1].wrapping_sub(before[1]),
  ];
  assert_eq!(counts, [0, 0], "allocated before panicking");
}

/// Asserts the allocation contract of the twenty-one mixed signed and unsigned arithmetic methods
/// on `$uint` and `$int`: one allocation on `Some` and on the overflowing, wrapping, saturating and
/// in-range strict forms, zero allocations on `None`, and zero allocations before a strict panic.
macro_rules! mixed_arithmetic_allocations {
  ($uint:ty, $int:ty, $pair:expr, $make_int:ident, $largest:expr, $smallest:expr) => {{
    let (a, b) = $pair;
    let most = $largest;
    let zero = black_box(<$uint as FixedInteger>::zero());
    let (sa, sb) = ($make_int(-1_000_000), $make_int(7));
    let least = $smallest;
    let greatest = black_box(<$int as FixedInteger>::max_value());

    assert!(allocates!(1, 0; a.checked_add_signed(&sb)).is_some());
    assert!(allocates!(1, 0; a.checked_add_signed(&sa)).is_some());
    assert!(allocates!(1, 0; a.checked_sub_signed(&sb)).is_some());
    assert!(allocates!(1, 0; a.checked_sub_signed(&sa)).is_some());
    assert!(allocates!(1, 0; a.checked_signed_diff(&b)).is_some());
    assert!(allocates!(1, 0; b.checked_signed_diff(&a)).is_some());
    assert!(allocates!(1, 0; sa.checked_add_unsigned(&a)).is_some());
    assert!(allocates!(1, 0; sb.checked_sub_unsigned(&a)).is_some());
    assert!(allocates!(1, 0; least.checked_add_unsigned(&most)).is_some());
    assert!(allocates!(1, 0; greatest.checked_sub_unsigned(&most)).is_some());

    assert!(allocates!(0, 0; most.checked_add_signed(&sb)).is_none());
    assert!(allocates!(0, 0; b.checked_add_signed(&sa)).is_none());
    assert!(allocates!(0, 0; most.checked_sub_signed(&sa)).is_none());
    assert!(allocates!(0, 0; zero.checked_sub_signed(&sb)).is_none());
    assert!(allocates!(0, 0; most.checked_signed_diff(&zero)).is_none());
    assert!(allocates!(0, 0; zero.checked_signed_diff(&most)).is_none());
    assert!(allocates!(0, 0; greatest.checked_add_unsigned(&b)).is_none());
    assert!(allocates!(0, 0; sa.checked_add_unsigned(&most)).is_none());
    assert!(allocates!(0, 0; least.checked_sub_unsigned(&b)).is_none());
    assert!(allocates!(0, 0; sb.checked_sub_unsigned(&most)).is_none());

    let (_, flag) = allocates!(1, 0; a.overflowing_add_signed(&sb));
    assert!(!flag);
    let (_, flag) = allocates!(1, 0; most.overflowing_add_signed(&sb));
    assert!(flag);
    let (_, flag) = allocates!(1, 0; b.overflowing_add_signed(&sa));
    assert!(flag);
    let (_, flag) = allocates!(1, 0; a.overflowing_sub_signed(&sb));
    assert!(!flag);
    let (_, flag) = allocates!(1, 0; most.overflowing_sub_signed(&sa));
    assert!(flag);
    let (_, flag) = allocates!(1, 0; zero.overflowing_sub_signed(&sb));
    assert!(flag);
    let (_, flag) = allocates!(1, 0; sa.overflowing_add_unsigned(&b));
    assert!(!flag);
    let (_, flag) = allocates!(1, 0; greatest.overflowing_add_unsigned(&b));
    assert!(flag);
    let (_, flag) = allocates!(1, 0; sa.overflowing_sub_unsigned(&b));
    assert!(!flag);
    let (_, flag) = allocates!(1, 0; least.overflowing_sub_unsigned(&b));
    assert!(flag);

    allocates!(1, 0; a.wrapping_add_signed(&sb));
    allocates!(1, 0; most.wrapping_add_signed(&sb));
    allocates!(1, 0; a.wrapping_sub_signed(&sb));
    allocates!(1, 0; zero.wrapping_sub_signed(&sb));
    allocates!(1, 0; sa.wrapping_add_unsigned(&b));
    allocates!(1, 0; greatest.wrapping_add_unsigned(&b));
    allocates!(1, 0; sa.wrapping_sub_unsigned(&b));
    allocates!(1, 0; least.wrapping_sub_unsigned(&b));

    allocates!(1, 0; a.saturating_add_signed(&sb));
    allocates!(1, 0; most.saturating_add_signed(&sb));
    allocates!(1, 0; b.saturating_add_signed(&sa));
    allocates!(1, 0; a.saturating_sub_signed(&sb));
    allocates!(1, 0; most.saturating_sub_signed(&sa));
    allocates!(1, 0; zero.saturating_sub_signed(&sb));
    allocates!(1, 0; sa.saturating_add_unsigned(&b));
    allocates!(1, 0; greatest.saturating_add_unsigned(&b));
    allocates!(1, 0; sa.saturating_sub_unsigned(&b));
    allocates!(1, 0; least.saturating_sub_unsigned(&b));

    allocates!(1, 0; a.strict_add_signed(&sb));
    allocates!(1, 0; a.strict_sub_signed(&sb));
    allocates!(1, 0; sa.strict_add_unsigned(&b));
    allocates!(1, 0; sa.strict_sub_unsigned(&b));

    assert_panics_without_allocating(|| most.strict_add_signed(&sb));
    assert_panics_without_allocating(|| b.strict_add_signed(&sa));
    assert_panics_without_allocating(|| most.strict_sub_signed(&sa));
    assert_panics_without_allocating(|| zero.strict_sub_signed(&sb));
    assert_panics_without_allocating(|| greatest.strict_add_unsigned(&b));
    assert_panics_without_allocating(|| least.strict_sub_unsigned(&b));
  }};
}

/// Asserts the allocation contract of `extract_u8` through `extract_i128` on heap storages over
/// `$pointer`: one allocation for the integer returned, and zero allocations before a panic when
/// `start_bit + Bits` exceeds the bits of the source (including at `u32::MAX`).
macro_rules! bit_field_allocations {
  ($pointer:ident) => {{
    type U0Heap = Uint<U0, $pointer<[u64; 1]>>;
    type I0Heap = Int<U0, $pointer<[u64; 1]>>;
    type U7Heap = Uint<U7, $pointer<[u64; 1]>>;
    type I7Heap = Int<U7, $pointer<[u64; 1]>>;
    type U100Heap = Uint<U100, $pointer<[u64; 2]>>;
    type I100Heap = Int<U100, $pointer<[u64; 2]>>;
    type U128Heap = Uint<U128, $pointer<[u64; 2]>>;
    type I128Heap = Int<U128, $pointer<[u64; 4]>>;

    allocates!(1, 0; U0Heap::extract_u8(black_box(0xff), black_box(8)));
    allocates!(1, 0; I0Heap::extract_i128(black_box(-1), black_box(128)));

    allocates!(1, 0; U7Heap::extract_u8(black_box(0xa5), black_box(1)));
    allocates!(1, 0; U7Heap::extract_u16(black_box(0x1234), black_box(9)));
    allocates!(1, 0; U7Heap::extract_u32(black_box(0xdead_beef), black_box(25)));
    allocates!(1, 0; U7Heap::extract_u64(black_box(u64::MAX), black_box(57)));
    allocates!(1, 0; U7Heap::extract_u128(black_box(u128::MAX), black_box(121)));
    allocates!(1, 0; U7Heap::extract_i8(black_box(-5), black_box(1)));
    allocates!(1, 0; U7Heap::extract_i16(black_box(-5), black_box(9)));
    allocates!(1, 0; U7Heap::extract_i32(black_box(-5), black_box(25)));
    allocates!(1, 0; U7Heap::extract_i64(black_box(-5), black_box(57)));
    allocates!(1, 0; U7Heap::extract_i128(black_box(-5), black_box(121)));

    allocates!(1, 0; I7Heap::extract_u8(black_box(0xff), black_box(1)));
    allocates!(1, 0; I7Heap::extract_u16(black_box(0xffff), black_box(9)));
    allocates!(1, 0; I7Heap::extract_u32(black_box(u32::MAX), black_box(25)));
    allocates!(1, 0; I7Heap::extract_u64(black_box(u64::MAX), black_box(57)));
    allocates!(1, 0; I7Heap::extract_u128(black_box(u128::MAX), black_box(121)));
    allocates!(1, 0; I7Heap::extract_i8(black_box(-1), black_box(1)));
    allocates!(1, 0; I7Heap::extract_i16(black_box(-1), black_box(9)));
    allocates!(1, 0; I7Heap::extract_i32(black_box(-1), black_box(25)));
    allocates!(1, 0; I7Heap::extract_i64(black_box(-1), black_box(57)));
    allocates!(1, 0; I7Heap::extract_i128(black_box(-1), black_box(121)));

    allocates!(1, 0; U100Heap::extract_u128(black_box(u128::MAX), black_box(28)));
    allocates!(1, 0; I100Heap::extract_i128(black_box(-1), black_box(28)));
    allocates!(1, 0; U128Heap::extract_u128(black_box(u128::MAX), black_box(0)));
    allocates!(1, 0; I128Heap::extract_i128(black_box(i128::MIN), black_box(0)));

    assert_panics_without_allocating(|| U0Heap::extract_u8(black_box(0), black_box(9)));
    assert_panics_without_allocating(|| I0Heap::extract_i8(black_box(0), black_box(u32::MAX)));
    assert_panics_without_allocating(|| U7Heap::extract_u8(black_box(0), black_box(2)));
    assert_panics_without_allocating(|| I7Heap::extract_i8(black_box(-1), black_box(2)));
    assert_panics_without_allocating(|| U7Heap::extract_u16(black_box(0), black_box(10)));
    assert_panics_without_allocating(|| I7Heap::extract_i16(black_box(-1), black_box(10)));
    assert_panics_without_allocating(|| U7Heap::extract_u32(black_box(0), black_box(26)));
    assert_panics_without_allocating(|| I7Heap::extract_i32(black_box(-1), black_box(26)));
    assert_panics_without_allocating(|| U7Heap::extract_u64(black_box(0), black_box(58)));
    assert_panics_without_allocating(|| I7Heap::extract_i64(black_box(-1), black_box(58)));
    assert_panics_without_allocating(|| U7Heap::extract_u128(black_box(0), black_box(122)));
    assert_panics_without_allocating(|| I7Heap::extract_i128(black_box(-1), black_box(122)));
    assert_panics_without_allocating(|| U7Heap::extract_u128(black_box(0), black_box(u32::MAX)));
    assert_panics_without_allocating(|| U128Heap::extract_u128(black_box(0), black_box(1)));
    assert_panics_without_allocating(|| I128Heap::extract_i128(black_box(0), black_box(u32::MAX)));
  }};
}

/// The address of the limbs of `value`: that of its allocation.
fn address<T: ArrayInteger>(value: &T) -> *const T::Array {
  std::ptr::from_ref(value.as_limbs())
}

/// The digits of `2^256` in the radix 256, most significant first: one more than the largest value
/// of 256 bits.
const OVER_BE: [u8; 33] = {
  let mut digits = [0; 33];
  digits[0] = 1;
  digits
};

/// The same digits, least significant first.
const OVER_LE: [u8; 33] = {
  let mut digits = [0; 33];
  digits[32] = 1;
  digits
};

/// The digits of `2^256` in the base `2^32`, most significant first.
const OVER_WORDS_BE: [u64; 9] = [1, 0, 0, 0, 0, 0, 0, 0, 0];

/// The same digits, least significant first.
const OVER_WORDS_LE: [u64; 9] = [0, 0, 0, 0, 0, 0, 0, 0, 1];

/// Asserts what the unsigned integer `$uint`, of 256 bits, allocates when it reads digits and when
/// it writes them through its iterator. A constructor allocates `$built` times for the integer
/// that it returns, once in a heap storage and never inline, and not at all for `None`, whether a
/// digit is not below the base or the value is `2^256`: a reader that built a value and dropped it
/// would return the same `None`, and only the count tells the two apart. The iterator of the
/// digits allocates nothing.
macro_rules! reads_digits {
  ($uint:ty, $built:literal) => {{
    let radix_be = <$uint as UnsignedDigits>::checked_from_radix_be;
    let radix_le = <$uint as UnsignedDigits>::checked_from_radix_le;

    assert!(allocates!(0, 0; radix_be(&[1, 10], 10)).is_none());
    assert!(allocates!(0, 0; radix_le(&[10, 1], 10)).is_none());
    assert!(allocates!(0, 0; <$uint>::checked_from_base_be([1, 10], 10)).is_none());
    assert!(allocates!(0, 0; <$uint>::checked_from_base_le([10, 1], 10)).is_none());

    assert!(allocates!(0, 0; radix_be(&OVER_BE, 256)).is_none());
    assert!(allocates!(0, 0; radix_le(&OVER_LE, 256)).is_none());
    assert!(allocates!(0, 0; <$uint>::checked_from_base_be(OVER_WORDS_BE, 1 << 32)).is_none());
    assert!(allocates!(0, 0; <$uint>::checked_from_base_le(OVER_WORDS_LE, 1 << 32)).is_none());

    // In the base 256 a reader adds the last digits after its loop, and builds nothing there for
    // `None` either.
    let (over_be, over_le) = (OVER_BE.map(u64::from), OVER_LE.map(u64::from));
    assert!(allocates!(0, 0; <$uint>::checked_from_base_be(over_be, 256)).is_none());
    assert!(allocates!(0, 0; <$uint>::checked_from_base_le(over_le, 256)).is_none());

    assert!(allocates!($built, 0; radix_be(&[1, 2, 7], 10)).is_some());
    assert!(allocates!($built, 0; radix_le(&[7, 2, 1], 10)).is_some());
    assert!(allocates!($built, 0; <$uint>::checked_from_base_be([1, 2, 7], 10)).is_some());
    assert!(allocates!($built, 0; <$uint>::checked_from_base_le([7, 2, 1], 10)).is_some());

    let largest = black_box(<$uint as FixedInteger>::max_value());
    assert_eq!(allocates!(0, 0; largest.to_base_le(10).count()), 78);
  }};
}

/// Asserts that each form of the integers `$uint` and `$int`, of 256 bits, and of their non-zero
/// integers `$nonzero` and `$nonzero_int`, that returns a `Vec` or a `String` allocates what it
/// returns, once, and nothing else, in a heap storage as in an inline one, and that the digits of a
/// base, most significant first, are collected in one `Vec`, which their iterator frees. Each
/// capacity is a bound of what is written, which the largest value meets exactly in the bases and
/// the radixes 2 and 256, and the smallest signed one in the radix 2 with its sign: a writer that
/// reserved one less would reallocate, which the allocator counts. What is empty is not allocated:
/// the digits of zero in a base, and its trimmed bytes. The text of a signed integer builds no
/// magnitude in the heap, which would count a second allocation and a free.
#[cfg(any(feature = "std", feature = "alloc"))]
macro_rules! writes_vectors_and_text {
  ($uint:ty, $int:ty, $nonzero:ty, $nonzero_int:ty) => {{
    let most = black_box(<$uint as FixedInteger>::max_value());
    let zero = black_box(<$uint as FixedInteger>::min_value());
    let least = black_box(<$int as FixedInteger>::min_value());
    let greatest = black_box(<$int as FixedInteger>::max_value());
    let minus_one = black_box(<$int>::from(-1i64));
    let nothing = black_box(<$int>::from(0i64));
    let nonzero = black_box(<$nonzero as NonZeroLimits>::max_value());
    let negative = black_box(<$nonzero_int as NonZeroLimits>::min_value());

    // The digits of a base, most significant first, which fill the capacity in the bases 2 and
    // 256. The iterator is observed before it is counted, so that the `Vec` that it holds is one
    // that the harness sees, and counting the digits frees it.
    let digits = allocates!(1, 0; most.to_base_be(2));
    assert_eq!(allocates!(0, 1; digits.count()), 256);
    let digits = allocates!(1, 0; most.to_base_be(10));
    assert_eq!(allocates!(0, 1; digits.count()), 78);
    let digits = allocates!(1, 0; most.to_base_be(256));
    assert_eq!(allocates!(0, 1; digits.count()), 32);
    let digits = allocates!(0, 0; zero.to_base_be(10));
    assert_eq!(allocates!(0, 0; digits.count()), 0);

    // The digits of a radix, which fill the capacity in the radixes 2 and 256.
    assert_eq!(allocates!(1, 0; most.to_radix_le(2)).len(), 256);
    assert_eq!(allocates!(1, 0; most.to_radix_be(2)).len(), 256);
    assert_eq!(allocates!(1, 0; most.to_radix_le(3)).len(), 162);
    assert_eq!(allocates!(1, 0; most.to_radix_be(3)).len(), 162);
    assert_eq!(allocates!(1, 0; most.to_radix_le(10)).len(), 78);
    assert_eq!(allocates!(1, 0; most.to_radix_be(10)).len(), 78);
    assert_eq!(allocates!(1, 0; most.to_radix_le(256)).len(), 32);
    assert_eq!(allocates!(1, 0; most.to_radix_be(256)).len(), 32);
    assert_eq!(allocates!(1, 0; zero.to_radix_le(2)), [0]);
    assert_eq!(allocates!(1, 0; zero.to_radix_be(2)), [0]);
    assert_eq!(allocates!(1, 0; zero.to_radix_le(3)), [0]);
    assert_eq!(allocates!(1, 0; zero.to_radix_be(3)), [0]);
    assert_eq!(allocates!(1, 0; zero.to_radix_le(10)), [0]);
    assert_eq!(allocates!(1, 0; zero.to_radix_be(10)), [0]);
    assert_eq!(allocates!(1, 0; zero.to_radix_le(256)), [0]);
    assert_eq!(allocates!(1, 0; zero.to_radix_be(256)), [0]);

    // The text, which fills the capacity in the radix 2, with the sign of a negative value.
    assert_eq!(allocates!(1, 0; most.to_str_radix(2)).len(), 256);
    assert_eq!(allocates!(1, 0; most.to_str_radix(36)).len(), 50);
    assert_eq!(allocates!(1, 0; zero.to_str_radix(2)), "0");
    assert_eq!(allocates!(1, 0; zero.to_str_radix(36)), "0");
    assert_eq!(allocates!(1, 0; least.to_str_radix(2)).len(), 257);
    assert_eq!(allocates!(1, 0; least.to_str_radix(36)).len(), 51);
    assert_eq!(allocates!(1, 0; minus_one.to_str_radix(2)), "-1");
    assert_eq!(allocates!(1, 0; minus_one.to_str_radix(36)), "-1");
    assert_eq!(allocates!(1, 0; greatest.to_str_radix(2)).len(), 255);
    assert_eq!(allocates!(1, 0; nothing.to_str_radix(2)), "0");
    assert_eq!(allocates!(1, 0; nonzero.to_str_radix(2)).len(), 256);
    assert_eq!(allocates!(1, 0; nonzero.to_str_radix(36)).len(), 50);
    assert_eq!(allocates!(1, 0; negative.to_str_radix(2)).len(), 257);
    assert_eq!(allocates!(1, 0; negative.to_str_radix(36)).len(), 51);

    // The bytes: the 32 of the width, and the shortest ones, of which zero has none.
    assert_eq!(allocates!(1, 0; most.to_le_bytes_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; most.to_be_bytes_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; most.to_le_bytes_trimmed_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; most.to_be_bytes_trimmed_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; zero.to_le_bytes_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; zero.to_be_bytes_vec()).len(), 32);
    assert!(allocates!(0, 0; zero.to_le_bytes_trimmed_vec()).is_empty());
    assert!(allocates!(0, 0; zero.to_be_bytes_trimmed_vec()).is_empty());
    assert_eq!(allocates!(1, 0; minus_one.to_le_bytes_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; minus_one.to_be_bytes_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; minus_one.to_le_bytes_trimmed_vec()), [0xff]);
    assert_eq!(allocates!(1, 0; minus_one.to_be_bytes_trimmed_vec()), [0xff]);
    assert_eq!(allocates!(1, 0; least.to_le_bytes_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; least.to_be_bytes_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; least.to_le_bytes_trimmed_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; least.to_be_bytes_trimmed_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; greatest.to_le_bytes_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; greatest.to_be_bytes_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; greatest.to_le_bytes_trimmed_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; greatest.to_be_bytes_trimmed_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; nothing.to_le_bytes_vec()).len(), 32);
    assert_eq!(allocates!(1, 0; nothing.to_be_bytes_vec()).len(), 32);
    assert!(allocates!(0, 0; nothing.to_le_bytes_trimmed_vec()).is_empty());
    assert!(allocates!(0, 0; nothing.to_be_bytes_trimmed_vec()).is_empty());
  }};
}

/// The inline twin reads digits, and writes them through its iterator, without allocating.
#[test]
fn the_inline_twin_reads_digits_without_allocating() {
  reads_digits!(Inline, 0);
}

/// On the inline twin, each form that returns a `Vec` or a `String` allocates what it returns and
/// nothing else, as on a heap storage.
#[cfg(any(feature = "std", feature = "alloc"))]
#[test]
fn the_inline_twin_allocates_what_a_writer_returns() {
  writes_vectors_and_text!(
    Inline,
    Int<U256, [u64; 4]>,
    NonZeroUint<U256, [u64; 4]>,
    NonZeroInt<U256, [u64; 4]>
  );
}

/// The checks of the storage that holds its value in place, `Box<[u64; 4]>` at 256 bits.
#[cfg(any(feature = "std", feature = "alloc"))]
mod boxed {
  use super::*;

  /// An unsigned integer of 256 bits in a box of four limbs.
  type Boxed = Uint<U256, Box<[u64; 4]>>;

  /// The signed integer of the same width and storage.
  type BoxedInt = Int<U256, Box<[u64; 4]>>;

  /// The non-zero integer over `Boxed`.
  type BoxedNonZero = NonZeroUint<U256, Box<[u64; 4]>>;

  /// The non-zero integer over `BoxedInt`.
  type BoxedNonZeroInt = NonZeroInt<U256, Box<[u64; 4]>>;

  /// The boxed unsigned integer of `value`, observed.
  fn boxed(value: u64) -> Boxed {
    black_box(Boxed::from(value))
  }

  /// The boxed signed integer of `value`, observed.
  fn boxed_int(value: i64) -> BoxedInt {
    black_box(BoxedInt::from(value))
  }

  /// Two boxed integers, a larger and a smaller one.
  fn pair() -> (Boxed, Boxed) {
    (boxed(1_000_000), boxed(7))
  }

  /// A boxed non-zero integer.
  fn divisor() -> BoxedNonZero {
    black_box(BoxedNonZero::new(boxed(3)).expect("not zero"))
  }

  /// The largest boxed unsigned integer, observed.
  fn largest() -> Boxed {
    black_box(<Boxed as FixedInteger>::max_value())
  }

  /// The smallest boxed signed integer, observed.
  fn smallest() -> BoxedInt {
    black_box(<BoxedInt as FixedInteger>::min_value())
  }

  /// An operation on references that returns an integer allocates that integer, and nothing else.
  #[test]
  fn operations_on_references_allocate_their_result() {
    let (a, b) = pair();
    allocates!(1, 0; &a + &b);
    allocates!(1, 0; &a - &b);
    allocates!(1, 0; &a * &b);
    allocates!(1, 0; &a / &b);
    allocates!(1, 0; &a % &b);
    allocates!(1, 0; &a & &b);
    allocates!(1, 0; &a | &b);
    allocates!(1, 0; &a ^ &b);
    allocates!(1, 0; !&a);
    allocates!(1, 0; &a << 7u32);
    allocates!(1, 0; &a >> 7u32);
    allocates!(1, 0; a.isqrt());
    allocates!(1, 0; a.gcd(&b));
    allocates!(1, 0; a.lcm(&b));
    allocates!(3, 0; a.extended_gcd(&b));
    let most = largest();
    allocates!(1, 0; a.mul_redc(&b, &most, 1));
    allocates!(1 + WORK, WORK; a.square_redc(&most, 1));
    let wide_a = black_box(Boxed::from_limbs([5, 0, 0, 1]));
    let wide_b = black_box(Boxed::from_limbs([3, 1, 0, 0]));
    let mod_odd = black_box(Boxed::from_limbs([3, 0, 12, 0]));
    allocates!(1, 0; a.reduce_mod(&b));
    allocates!(1, 0; wide_a.reduce_mod(&b));
    allocates!(1, 0; wide_b.reduce_mod(&wide_a));
    allocates!(1 + WORK, WORK; wide_a.reduce_mod(&wide_b));
    allocates!(1, 0; a.add_mod(&b, &most));
    allocates!(1, 0; a.sub_mod(&b, &most));
    allocates!(1, 0; b.sub_mod(&a, &most));
    allocates!(1, 0; a.neg_mod(&most));
    allocates!(1 + WORK, WORK; wide_a.add_mod(&b, &wide_b));
    allocates!(1 + WORK, WORK; b.add_mod(&wide_a, &wide_b));
    allocates!(1 + WORK, WORK; wide_a.sub_mod(&b, &wide_b));
    allocates!(1 + WORK, WORK; b.sub_mod(&wide_a, &wide_b));
    allocates!(1 + WORK, WORK; wide_a.neg_mod(&wide_b));
    allocates!(1 + WORK, WORK; wide_a.mul_mod(&wide_b, &mod_odd));
    allocates!(1 + WORK, WORK; wide_a.pow_mod(&b, &mod_odd));
    allocates!(1 + WORK, WORK; a.wrapping_pow(3));
    allocates!(1, 0; a.checked_add(&b));
    allocates!(1, 0; a.wrapping_mul(&b));
    let divisor = divisor();
    allocates!(1, 0; &a / &divisor);
    allocates!(1, 0; &a % &divisor);
    let negative = boxed_int(-1_000_000);
    allocates!(1, 0; -&negative);
    let sb = boxed_int(7);
    let sexp_neg = boxed_int(-5);
    let least = smallest();
    let swide_a = black_box(-BoxedInt::from_limbs([5, 0, 0, 1]));
    let swide_b = black_box(-BoxedInt::from_limbs([3, 1, 0, 0]));
    let scoprime = black_box(-BoxedInt::from_limbs([5, 0, 2, 0]));
    let smod_odd = black_box(-BoxedInt::from_limbs([3, 0, 12, 0]));
    allocates!(1, 0; negative.reduce_mod(&sb));
    allocates!(1, 0; swide_a.reduce_mod(&sb));
    allocates!(1, 0; swide_b.reduce_mod(&swide_a));
    allocates!(1 + WORK, WORK; swide_a.reduce_mod(&swide_b));
    allocates!(1 + WORK, WORK; least.reduce_mod(&swide_b));
    allocates!(1, 0; negative.add_mod(&sb, &least));
    allocates!(1, 0; negative.sub_mod(&sb, &least));
    allocates!(1, 0; negative.neg_mod(&least));
    allocates!(1 + WORK, WORK; swide_a.add_mod(&sb, &swide_b));
    allocates!(1 + WORK, WORK; sb.add_mod(&swide_a, &swide_b));
    allocates!(1 + WORK, WORK; swide_a.sub_mod(&sb, &swide_b));
    allocates!(1 + WORK, WORK; sb.sub_mod(&swide_a, &swide_b));
    allocates!(1 + WORK, WORK; swide_a.neg_mod(&swide_b));
    allocates!(1 + WORK, WORK; least.neg_mod(&swide_b));
    allocates!(1, 0; swide_a.mul_mod(&swide_b, &sb));
    allocates!(1 + WORK, WORK; swide_a.mul_mod(&swide_b, &smod_odd));
    allocates!(1 + WORK, WORK; scoprime.pow_mod(&sb, &smod_odd));
    allocates!(1 + WORK, WORK; scoprime.pow_mod(&sexp_neg, &smod_odd));
  }

  /// An operator with an owned operand stores its result in the allocation of that operand, the
  /// left one of two, and frees the other operand that it owns.
  #[test]
  fn operators_with_an_owned_operand_reuse_its_allocation() {
    let (a, b) = pair();
    allocates!(0, 1; a + b);
    let (a, b) = pair();
    allocates!(0, 0; a + &b);
    let (a, b) = pair();
    allocates!(0, 0; &a - b);
    let (a, b) = pair();
    allocates!(0, 1; a * b);
    let (a, b) = pair();
    allocates!(0, 1; a / b);
    let (a, b) = pair();
    allocates!(0, 0; &a % b);
    let (a, b) = pair();
    allocates!(0, 0; a ^ &b);
    let (a, _) = pair();
    allocates!(0, 0; !a);
    let (a, _) = pair();
    allocates!(0, 0; a << 3u32);
    let (a, _) = pair();
    allocates!(0, 0; a >> 3u32);
    let negative = boxed_int(-1_000_000);
    allocates!(0, 0; -negative);

    // By a non-zero divisor: the dividend that the operator owns holds the result, or else the
    // divisor that it owns.
    let (a, _) = pair();
    let by = divisor();
    allocates!(0, 1; a / by);
    let (a, _) = pair();
    let by = divisor();
    allocates!(0, 0; a % &by);
    let (a, _) = pair();
    let by = divisor();
    allocates!(0, 0; &a / by);
  }

  /// A compound assignment, `set_bit` and `clone_from` store in the allocation of their target. An
  /// operand that the assignment owns is freed.
  #[test]
  fn assignments_store_in_their_target() {
    let (mut a, b) = pair();
    allocates!(0, 0; a += &b);
    allocates!(0, 0; a -= &b);
    allocates!(0, 0; a *= &b);
    allocates!(0, 0; a /= &b);
    allocates!(0, 0; a %= &b);
    allocates!(0, 0; a &= &b);
    allocates!(0, 0; a |= &b);
    allocates!(0, 0; a ^= &b);
    allocates!(0, 0; a <<= 9u32);
    allocates!(0, 0; a >>= 2u32);
    allocates!(0, 0; a.set_bit(100, true));
    allocates!(0, 0; a.clone_from(&b));
    let by = divisor();
    allocates!(0, 0; a /= &by);
    allocates!(0, 0; a %= &by);
    let (_, owned) = pair();
    allocates!(0, 1; a += owned);
    let owned = divisor();
    allocates!(0, 1; a /= owned);
  }

  /// `Sum` and `Product` compute on the stack and store once: of values in the allocation of the
  /// first item, with the other items freed, and of references, or of no item, in a new allocation.
  #[test]
  fn folds_store_once() {
    let values = [boxed(3), boxed(5), boxed(7)];
    allocates!(1, 0; values.iter().sum::<Boxed>());
    allocates!(1, 0; values.iter().product::<Boxed>());
    let first = address(&values[0]);
    let sum = allocates!(0, 2; values.into_iter().sum::<Boxed>());
    assert_eq!(address(&sum), first);

    let values = [boxed(3), boxed(5), boxed(7)];
    let first = address(&values[0]);
    let product = allocates!(0, 2; values.into_iter().product::<Boxed>());
    assert_eq!(address(&product), first);

    allocates!(1, 0; std::iter::empty::<Boxed>().sum::<Boxed>());
    allocates!(1, 0; std::iter::empty::<Boxed>().product::<Boxed>());
    allocates!(1, 0; std::iter::empty::<&Boxed>().sum::<Boxed>());
    allocates!(1, 0; std::iter::empty::<&Boxed>().product::<Boxed>());
  }

  /// Each way of building an integer allocates once: zero in zeroed memory, and every other value
  /// from its array. `clone` allocates the copy.
  #[test]
  fn construction_allocates_once() {
    let zeroed = ZEROED.get();
    allocates!(1, 0; <Boxed as FixedInteger>::zero());
    allocates!(1, 0; Boxed::default());
    assert_eq!(
      ZEROED.get().wrapping_sub(zeroed),
      2,
      "zero takes zeroed memory"
    );
    allocates!(1, 0; <Boxed as IntegerOne>::one());
    allocates!(1, 0; <Boxed as FixedInteger>::min_value());
    allocates!(1, 0; <Boxed as FixedInteger>::max_value());
    allocates!(1, 0; <BoxedInt as FixedInteger>::min_value());
    allocates!(1, 0; Boxed::from(5u64));
    allocates!(1, 0; Boxed::checked_cast_from(5u64));
    let parsed = allocates!(1, 0; "340282366920938463463374607431768211456".parse::<Boxed>());
    assert!(parsed.is_ok());
    let inline = black_box(Inline::from(5u64));
    allocates!(1, 0; Boxed::widen_from(&inline));
    let (a, _) = pair();
    allocates!(1, 0; a.clone());
  }

  /// The pointer moves into an integer and out of it without a copy, an array of limbs is put in
  /// one allocation, and the limbs of an integer that is taken leave its allocation, which is
  /// freed.
  #[test]
  fn pointers_move_and_limbs_are_stored_once() {
    let pointer = black_box(Box::new([1u64, 2, 3, 4]));
    let limbs = std::ptr::from_ref(&*pointer);
    let integer = allocates!(0, 0; Boxed::from(pointer));
    assert_eq!(address(&integer), limbs);
    let pointer = allocates!(0, 0; Box::<[u64; 4]>::from(integer));
    assert_eq!(std::ptr::from_ref(&*pointer), limbs);
    allocates!(1, 0; Boxed::from_limbs(*pointer));
    let integer = allocates!(1, 0; Boxed::checked_from_limbs(*pointer)).expect("in range");
    allocates!(0, 1; integer.into_limbs());
  }

  /// What reads a value without returning an integer in a heap storage does not allocate: the casts
  /// into an inline integer, the comparisons and the queries of the bits.
  #[test]
  fn reads_do_not_allocate() {
    let (a, b) = pair();
    allocates!(0, 0; u64::checked_cast_from(&a));
    allocates!(0, 0; Inline::widen_from(&a));
    allocates!(0, 0; a == b);
    allocates!(0, 0; a < b);
    allocates!(0, 0; a.cmp(&b));
    allocates!(0, 0; a.count_ones());
    allocates!(0, 0; a.leading_zeros());
    allocates!(0, 0; a.bit(3));
  }

  /// The text of a boxed integer allocates what the text of its inline twin does: the `String`.
  #[test]
  fn the_text_allocates_as_for_the_inline_twin() {
    let (a, _) = pair();
    let twin = black_box(Inline::from(1_000_000u64));
    let (inline, expected) = counted(|| twin.to_string());
    let (boxed, counts) = counted(|| a.to_string());
    assert_eq!((boxed, counts), (inline, expected));
    let (inline, expected) = counted(|| format!("{twin:x}"));
    let (boxed, counts) = counted(|| format!("{a:x}"));
    assert_eq!((boxed, counts), (inline, expected));
  }

  /// The pointer is its own non-zero storage: the conversions between an integer and its non-zero
  /// integer and the casts between the signs move it. A row that returns no integer lends it, and
  /// one that returns an integer allocates that integer.
  #[test]
  fn nonzero_integers_move_and_lend_their_pointer() {
    let (a, b) = pair();
    let nonzero = allocates!(0, 0; BoxedNonZero::new(a)).expect("not zero");
    let integer = allocates!(0, 0; nonzero.get());
    let nonzero = allocates!(0, 0; BoxedNonZero::try_from(integer)).expect("not zero");
    let signed = allocates!(0, 0; nonzero.cast_signed());
    let nonzero = allocates!(0, 0; signed.cast_unsigned());
    allocates!(0, 0; nonzero.leading_zeros());
    allocates!(0, 0; nonzero.count_ones());
    let other = BoxedNonZero::new(b).expect("not zero");
    allocates!(1, 0; nonzero.checked_mul(&other));
    let negative = black_box(BoxedNonZeroInt::new(boxed_int(-5)).expect("not zero"));
    allocates!(1, 0; negative.unsigned_abs());
    allocates!(1, 0; <BoxedNonZero as NonZeroLimits>::min_value());
    allocates!(1, 0; <BoxedNonZero as NonZeroLimits>::max_value());
    allocates!(1, 0; <BoxedNonZeroInt as NonZeroLimits>::min_value());
  }

  /// A checked method that returns `None` builds no integer, and one that returns `Some` builds
  /// that one.
  #[test]
  fn checked_methods_build_nothing_for_none() {
    let (a, b) = pair();
    let most = largest();
    assert!(allocates!(0, 0; most.checked_add(&b)).is_none());
    assert!(allocates!(0, 0; b.checked_sub(&a)).is_none());
    assert!(allocates!(0, 0; most.checked_mul(&a)).is_none());
    assert!(allocates!(0, 0; a.checked_neg()).is_none());
    assert!(allocates!(WORK, WORK; most.checked_pow(2)).is_none());
    assert!(allocates!(0, 0; a.checked_shl(256)).is_none());
    assert!(allocates!(0, 0; a.checked_shr(256)).is_none());
    assert!(allocates!(1, 0; a.checked_sub(&b)).is_some());
    assert!(allocates!(1, 0; a.checked_lcm(&b)).is_some());
    assert!(allocates!(WORK, WORK; most.checked_lcm(&b)).is_none());
    assert!(allocates!(1 + WORK, WORK; b.inv_ring()).is_some());
    assert!(allocates!(0, 0; a.inv_ring()).is_none());
    assert!(allocates!(1, 0; a.checked_mul_redc(&b, &most, 1)).is_some());
    assert!(allocates!(1 + WORK, WORK; a.checked_square_redc(&most, 1)).is_some());
    assert!(allocates!(0, 0; a.checked_mul_redc(&b, &a, 1)).is_none());
    assert!(allocates!(0, 0; a.checked_mul_redc(&b, &most, 3)).is_none());
    assert!(allocates!(0, 0; a.checked_square_redc(&a, 1)).is_none());
    assert!(allocates!(0, 0; a.checked_square_redc(&most, 3)).is_none());
    let zero = black_box(<Boxed as FixedInteger>::zero());
    let wide_a = black_box(Boxed::from_limbs([5, 0, 0, 1]));
    let wide_b = black_box(Boxed::from_limbs([3, 1, 0, 0]));
    let coprime = black_box(Boxed::from_limbs([5, 0, 2, 0]));
    let no_inv = black_box(Boxed::from_limbs([3, 0, 6, 0]));
    let mod_odd = black_box(Boxed::from_limbs([3, 0, 12, 0]));
    assert!(allocates!(0, 0; wide_a.checked_reduce_mod(&zero)).is_none());
    assert!(allocates!(0, 0; wide_a.checked_add_mod(&wide_b, &zero)).is_none());
    assert!(allocates!(0, 0; wide_a.checked_sub_mod(&wide_b, &zero)).is_none());
    assert!(allocates!(0, 0; wide_a.checked_neg_mod(&zero)).is_none());
    assert!(allocates!(0, 0; wide_a.checked_mul_mod(&wide_b, &zero)).is_none());
    assert!(allocates!(0, 0; wide_a.checked_pow_mod(&b, &zero)).is_none());
    assert!(allocates!(0, 0; wide_a.checked_inv_mod(&zero)).is_none());
    assert!(allocates!(1, 0; a.checked_reduce_mod(&b)).is_some());
    assert!(allocates!(1 + WORK, WORK; wide_a.checked_reduce_mod(&wide_b)).is_some());
    assert!(allocates!(1, 0; a.checked_add_mod(&b, &most)).is_some());
    assert!(allocates!(1, 0; b.checked_sub_mod(&a, &most)).is_some());
    assert!(allocates!(1, 0; a.checked_neg_mod(&most)).is_some());
    assert!(allocates!(1 + WORK, WORK; wide_a.checked_add_mod(&b, &wide_b)).is_some());
    assert!(allocates!(1 + WORK, WORK; wide_a.checked_sub_mod(&b, &wide_b)).is_some());
    assert!(allocates!(1 + WORK, WORK; wide_a.checked_neg_mod(&wide_b)).is_some());
    assert!(allocates!(1 + WORK, WORK; wide_a.checked_mul_mod(&wide_b, &mod_odd)).is_some());
    assert!(allocates!(1 + WORK, WORK; wide_a.checked_pow_mod(&b, &mod_odd)).is_some());
    assert!(allocates!(1 + WORK, WORK; coprime.inv_mod(&mod_odd)).is_some());
    assert!(allocates!(1 + WORK, WORK; coprime.checked_inv_mod(&mod_odd)).is_some());
    assert!(allocates!(WORK, WORK; no_inv.inv_mod(&mod_odd)).is_none());
    assert!(allocates!(WORK, WORK; no_inv.checked_inv_mod(&mod_odd)).is_none());
    let (c, d) = (boxed_int(-1_000_000), boxed_int(7));
    allocates!(1, 0; c.gcd(&d));
    allocates!(1, 0; c.lcm(&d));
    assert!(allocates!(1, 0; c.checked_lcm(&d)).is_some());
    allocates!(3, 0; c.extended_gcd(&d));
    let least = smallest();
    assert!(allocates!(WORK, WORK; least.checked_lcm(&d)).is_none());
    assert!(allocates!(0, 0; least.checked_abs()).is_none());
    assert!(allocates!(0, 0; least.checked_neg()).is_none());
    let szero = black_box(<BoxedInt as FixedInteger>::zero());
    let sexp_neg = boxed_int(-5);
    let swide_a = black_box(-BoxedInt::from_limbs([5, 0, 0, 1]));
    let swide_b = black_box(-BoxedInt::from_limbs([3, 1, 0, 0]));
    let scoprime = black_box(-BoxedInt::from_limbs([5, 0, 2, 0]));
    let sno_inv = black_box(-BoxedInt::from_limbs([3, 0, 6, 0]));
    let smod_odd = black_box(-BoxedInt::from_limbs([3, 0, 12, 0]));
    assert!(allocates!(0, 0; swide_a.checked_reduce_mod(&szero)).is_none());
    assert!(allocates!(0, 0; swide_a.checked_add_mod(&swide_b, &szero)).is_none());
    assert!(allocates!(0, 0; swide_a.checked_sub_mod(&swide_b, &szero)).is_none());
    assert!(allocates!(0, 0; swide_a.checked_neg_mod(&szero)).is_none());
    assert!(allocates!(0, 0; swide_a.checked_mul_mod(&swide_b, &szero)).is_none());
    assert!(allocates!(0, 0; swide_a.checked_pow_mod(&sexp_neg, &szero)).is_none());
    assert!(allocates!(0, 0; swide_a.checked_inv_mod(&szero)).is_none());
    assert!(allocates!(1, 0; c.checked_reduce_mod(&d)).is_some());
    assert!(allocates!(1 + WORK, WORK; swide_a.checked_reduce_mod(&swide_b)).is_some());
    assert!(allocates!(1, 0; c.checked_add_mod(&d, &least)).is_some());
    assert!(allocates!(1, 0; c.checked_sub_mod(&d, &least)).is_some());
    assert!(allocates!(1, 0; c.checked_neg_mod(&least)).is_some());
    assert!(allocates!(1 + WORK, WORK; swide_a.checked_add_mod(&d, &swide_b)).is_some());
    assert!(allocates!(1 + WORK, WORK; swide_a.checked_sub_mod(&d, &swide_b)).is_some());
    assert!(allocates!(1 + WORK, WORK; swide_a.checked_neg_mod(&swide_b)).is_some());
    assert!(allocates!(1 + WORK, WORK; swide_a.checked_mul_mod(&swide_b, &smod_odd)).is_some());
    assert!(allocates!(1 + WORK, WORK; scoprime.checked_pow_mod(&sexp_neg, &smod_odd)).is_some());
    assert!(allocates!(WORK, WORK; sno_inv.checked_pow_mod(&sexp_neg, &smod_odd)).is_none());
    assert!(allocates!(1 + WORK, WORK; scoprime.inv_mod(&smod_odd)).is_some());
    assert!(allocates!(1 + WORK, WORK; scoprime.checked_inv_mod(&smod_odd)).is_some());
    assert!(allocates!(WORK, WORK; sno_inv.inv_mod(&smod_odd)).is_none());
    assert!(allocates!(WORK, WORK; sno_inv.checked_inv_mod(&smod_odd)).is_none());
  }

  /// A saturating method that saturates builds its bound, and no wrapped result beside it.
  #[test]
  fn saturating_methods_build_their_bound_alone() {
    let (a, b) = pair();
    let most = largest();
    allocates!(1, 0; most.saturating_add(&b));
    allocates!(1, 0; b.saturating_sub(&a));
    allocates!(1, 0; most.saturating_mul(&a));
    allocates!(1 + WORK, WORK; most.saturating_pow(2));
    let least = smallest();
    let one = boxed_int(1);
    let minus_one = boxed_int(-1);
    allocates!(1, 0; least.saturating_add(&minus_one));
    allocates!(1, 0; least.saturating_sub(&one));
    allocates!(1, 0; least.saturating_mul(&minus_one));
    allocates!(1, 0; least.saturating_div(&minus_one));
    allocates!(1 + WORK, WORK; least.saturating_pow(3));
    allocates!(1, 0; least.saturating_neg());
    allocates!(1, 0; least.saturating_abs());
  }

  /// The carrying addition and the borrowing subtraction build their result alone, also with a
  /// carry or a borrow to take in, whatever flag they return.
  #[test]
  fn carries_and_borrows_build_one_integer() {
    let (a, b) = pair();
    let most = largest();
    let (_, carry) = allocates!(1, 0; a.carrying_add(&b, true));
    assert!(!carry);
    let (_, carry) = allocates!(1, 0; most.carrying_add(&b, true));
    assert!(carry);
    let (_, borrow) = allocates!(1, 0; a.borrowing_sub(&b, true));
    assert!(!borrow);
    let (_, borrow) = allocates!(1, 0; b.borrowing_sub(&a, true));
    assert!(borrow);
  }

  /// The carrying addition and the borrowing subtraction of `Int` build their result alone, with a
  /// carry or a borrow to take in or without, whether the exact value overflows the range or not.
  #[test]
  fn signed_carries_and_borrows_build_one_integer() {
    let (a, b) = (boxed_int(-1_000_000), boxed_int(7));
    let least = smallest();
    let greatest = black_box(<BoxedInt as FixedInteger>::max_value());
    let (_, overflow) = allocates!(1, 0; a.carrying_add(&b, true));
    assert!(!overflow);
    let (_, overflow) = allocates!(1, 0; greatest.carrying_add(&b, true));
    assert!(overflow);
    let (_, overflow) = allocates!(1, 0; a.carrying_add(&b, false));
    assert!(!overflow);
    let (_, overflow) = allocates!(1, 0; least.carrying_add(&a, false));
    assert!(overflow);
    let (_, overflow) = allocates!(1, 0; a.borrowing_sub(&b, true));
    assert!(!overflow);
    let (_, overflow) = allocates!(1, 0; least.borrowing_sub(&b, true));
    assert!(overflow);
    let (_, overflow) = allocates!(1, 0; a.borrowing_sub(&b, false));
    assert!(!overflow);
    let (_, overflow) = allocates!(1, 0; greatest.borrowing_sub(&a, false));
    assert!(overflow);
  }

  /// The products with a carry build the two halves that they return, of both signs: the low half
  /// of a signed product is the unsigned integer in a box.
  #[test]
  fn carrying_products_build_both_halves() {
    let (a, b) = pair();
    let halves = allocates!(2, 0; a.carrying_mul(&b, &b));
    assert_eq!(halves, (boxed(7_000_007), boxed(0)));
    let halves = allocates!(2, 0; a.carrying_mul_add(&b, &b, &a));
    assert_eq!(halves, (boxed(8_000_007), boxed(0)));
    let (c, d, e) = (boxed_int(-1_000_000), boxed_int(7), boxed_int(-3));
    let (_, high) = allocates!(2, 0; c.carrying_mul(&d, &e));
    assert_eq!(high, boxed_int(-1));
    let (_, high) = allocates!(2, 0; c.carrying_mul_add(&d, &e, &d));
    assert_eq!(high, boxed_int(-1));
  }

  /// The widening product is in the default storage of its width, which is inline, so it allocates
  /// nothing, of two boxed operands, of a boxed operand by an inline one and the reverse, of both
  /// signs.
  #[test]
  fn widening_products_allocate_nothing() {
    let (a, b) = pair();
    let twin = black_box(Inline::from(5u64));
    allocates!(0, 0; a.widening_mul(&b));
    allocates!(0, 0; a.widening_mul(&twin));
    allocates!(0, 0; twin.widening_mul(&a));
    let (c, d) = (boxed_int(-1_000_000), boxed_int(7));
    let signed_twin = black_box(Int::<U256, [u64; 4]>::from(-5i64));
    allocates!(0, 0; c.widening_mul(&d));
    allocates!(0, 0; c.widening_mul(&signed_twin));
    allocates!(0, 0; signed_twin.widening_mul(&c));
  }

  /// The mixed signed and unsigned arithmetic methods build the one integer that they return, none
  /// for `None`, and none before a strict overflow panic.
  #[test]
  fn mixed_arithmetic_builds_only_what_it_returns() {
    mixed_arithmetic_allocations!(Boxed, BoxedInt, pair(), boxed_int, largest(), smallest());
  }

  /// Bit-field extraction builds the one integer that it returns, and allocates nothing before an
  /// out-of-range panic.
  #[test]
  fn bit_fields_build_only_what_they_return() {
    bit_field_allocations!(Box);
  }

  /// The exact division builds its quotient, and nothing for a division that leaves a remainder.
  #[test]
  fn exact_division_builds_only_a_quotient() {
    let (a, b) = pair();
    assert!(allocates!(0, 0; a.div_exact(&b)).is_none());
    let by = boxed(1_000);
    assert!(allocates!(1, 0; a.div_exact(&by)).is_some());
  }

  /// The casts between the signs, the saturating ones that change the value too, and the
  /// conversions from a byte order keep the allocation of the integer that they take.
  #[test]
  fn casts_and_byte_orders_keep_the_allocation() {
    let (a, b) = pair();
    let limbs = address(&a);
    let signed = allocates!(0, 0; a.cast_signed());
    assert_eq!(address(&signed), limbs);

    // The largest unsigned value is above every signed one, and saturates.
    let most = largest();
    let limbs = address(&most);
    let signed = allocates!(0, 0; most.saturating_cast_signed());
    assert_eq!(address(&signed), limbs);
    assert_eq!(signed, <BoxedInt as FixedInteger>::max_value());

    // A negative value saturates to zero.
    let negative = boxed_int(-5);
    let limbs = address(&negative);
    let unsigned = allocates!(0, 0; negative.saturating_cast_unsigned());
    assert_eq!(address(&unsigned), limbs);
    assert_eq!(unsigned, <Boxed as FixedInteger>::zero());

    // One of the two reverses the bytes, on every target.
    let limbs = address(&b);
    let b = allocates!(0, 0; <Boxed as IntegerByteOrder>::from_be(b));
    assert_eq!(address(&b), limbs);
    let b = allocates!(0, 0; <Boxed as IntegerByteOrder>::from_le(b));
    assert_eq!(address(&b), limbs);

    // The conversions to a byte order borrow their integer, and each builds one of its own.
    allocates!(2, 0; (b.to_be(), b.to_le()));
  }

  /// The rows of the non-zero integers build what they return: nothing for `None`, and the bound
  /// alone where they saturate. `|=` builds its result and frees the value that it replaces.
  #[test]
  fn nonzero_methods_build_only_what_they_return() {
    let least = black_box(<BoxedNonZeroInt as NonZeroLimits>::min_value());
    assert!(allocates!(0, 0; least.checked_neg()).is_none());
    allocates!(1, 0; least.saturating_neg());
    assert!(allocates!(0, 0; least.checked_abs()).is_none());
    allocates!(1, 0; least.saturating_abs());
    allocates!(1, 0; least.unsigned_abs());

    let most = black_box(<BoxedNonZero as NonZeroLimits>::max_value());
    let one = boxed(1);
    assert!(allocates!(0, 0; most.checked_mul(&most)).is_none());
    allocates!(1, 0; most.saturating_mul(&most));
    assert!(allocates!(WORK, WORK; most.checked_pow(2)).is_none());
    allocates!(1 + WORK, WORK; most.saturating_pow(2));
    assert!(allocates!(0, 0; most.checked_add(&one)).is_none());
    allocates!(1, 0; most.saturating_add(&one));

    let mut target = divisor();
    let other = divisor();
    allocates!(1, 1; target |= &other);

    // The absolute value of a value that is not negative is a copy of it.
    let positive = black_box(BoxedNonZeroInt::new(boxed_int(5)).expect("not zero"));
    assert!(allocates!(1, 0; positive.checked_abs()).is_some());

    // An operator that takes its non-zero integer stores its result in it.
    allocates!(0, 0; target | &other);
    let negative = black_box(BoxedNonZeroInt::new(boxed_int(-5)).expect("not zero"));
    allocates!(0, 0; -negative);
  }

  /// A conversion that fails on its last check builds no integer: the text of zero and the cast of
  /// zero into a non-zero integer, and the exact conversion of a float with a fraction.
  #[test]
  fn errors_build_nothing() {
    assert!(allocates!(0, 0; "0".parse::<BoxedNonZero>()).is_err());
    assert!(allocates!(1, 0; "5".parse::<BoxedNonZero>()).is_ok());
    assert!(allocates!(0, 0; BoxedNonZero::checked_cast_from(0u64)).is_none());
    assert!(allocates!(1, 0; BoxedNonZero::checked_cast_from(5u64)).is_some());
    assert!(allocates!(0, 0; Boxed::exact_from_f64(0.5)).is_err());
    assert!(allocates!(1, 0; Boxed::exact_from_f64(5.0)).is_ok());
  }

  /// The casts of the cast traits build their target from the words of their source, also where
  /// both are one type: a cast allocates its target, and frees a source given by value.
  #[test]
  fn casts_build_their_target() {
    let (a, b) = pair();
    assert!(allocates!(1, 1; Boxed::checked_cast_from(a)).is_some());
    assert!(allocates!(1, 0; Boxed::checked_cast_from(&b)).is_some());
    assert!(allocates!(1, 1; BoxedInt::checked_cast_from(b)).is_some());
  }

  /// A constructor from digits builds the integer that it returns and nothing for `None`, and the
  /// iterator of the digits allocates nothing.
  #[test]
  fn digits_are_read_into_the_integer_alone() {
    reads_digits!(Boxed, 1);
  }

  /// Each form that returns a `Vec` or a `String` allocates what it returns, once, and nothing
  /// else: the limbs stay in their box.
  #[test]
  fn vectors_and_texts_are_allocated_once() {
    writes_vectors_and_text!(Boxed, BoxedInt, BoxedNonZero, BoxedNonZeroInt);
  }

  /// `Wrapping` and `Saturating` over `Box` obey the integer's allocation contract: an operator on
  /// two references allocates once (also when saturating to a bound); an operator with an owned
  /// operand stores its result in place in that operand (the left one when both are owned) and
  /// frees any other owned operand; compound assignments with wrappers or bare integers store in
  /// place without allocating; `Sum` and `Product` of values reuse the first item's allocation; and
  /// zero-divisor `/` and `%` and `Saturating(MIN) % Saturating(-1)` allocate nothing before
  /// panicking.
  #[test]
  fn wrappers_obey_the_box_allocation_contract() {
    let (a, b) = pair();
    let (wa, wb) = (Wrapping(a), Wrapping(b));
    let (war, wbr) = (&wa, &wb);
    let shift = 7u32;
    let shift_r = &shift;
    allocates!(1, 0; war + wbr);
    allocates!(1, 0; war - wbr);
    allocates!(1, 0; war * wbr);
    allocates!(1, 0; war / wbr);
    allocates!(1, 0; war % wbr);
    allocates!(1, 0; war & wbr);
    allocates!(1, 0; war | wbr);
    allocates!(1, 0; war ^ wbr);
    allocates!(1, 0; -war);
    allocates!(1, 0; !war);
    allocates!(1, 0; war << shift);
    allocates!(1, 0; war >> shift_r);
    allocates!(1 + WORK, WORK; wa.pow(3));
    allocates!(1, 0; wa.rotate_left(7));
    allocates!(1, 0; wa.reverse_bits());
    allocates!(1, 0; wa.swap_bytes());
    allocates!(2, 0; (wa.to_be(), wa.to_le()));
    allocates!(1, 0; wa.next_power_of_two());
    allocates!(0, 0; (wa.count_ones(), wa.leading_zeros(), wa.is_power_of_two()));

    let (most, small) = (Wrapping(largest()), Wrapping(boxed(7)));
    let (smost, ssmall) = (Saturating(largest()), Saturating(boxed(7)));
    let (smostr, ssmallr) = (&smost, &ssmall);
    allocates!(1, 0; smostr + ssmallr);
    allocates!(1, 0; ssmallr - smostr);
    allocates!(1, 0; smostr * ssmallr);
    allocates!(1, 0; smostr / ssmallr);
    allocates!(1, 0; smostr % ssmallr);
    allocates!(1, 0; smostr & ssmallr);
    allocates!(1, 0; smostr | ssmallr);
    allocates!(1, 0; smostr ^ ssmallr);
    allocates!(1, 0; !smostr);
    allocates!(1 + WORK, WORK; smost.pow(3));

    let least = smallest();
    let m1 = boxed_int(-1);
    let (wleast, wm1) = (Wrapping(least.clone()), Wrapping(m1.clone()));
    let (sleast, sm1) = (Saturating(least), Saturating(m1));
    allocates!(1, 0; &wleast / &wm1);
    allocates!(1, 0; &wleast % &wm1);
    allocates!(1, 0; -&wleast);
    allocates!(1, 0; wleast.abs());
    allocates!(1, 0; wleast.signum());
    allocates!(1, 0; &sleast / &sm1);
    allocates!(1, 0; -&sleast);
    allocates!(1, 0; sleast.abs());
    allocates!(0, 0; (sleast.is_negative(), sleast.is_positive()));

    // Owned-operand reuse: `(W, W)` keeps left and frees right; `(W, &W)` keeps left; `(&W, W)`
    // keeps right; unary and byte-order conversions by value reuse their operand.
    let left_addr = address(&most.0);
    let sum_owned = allocates!(0, 1; most + small);
    assert_eq!(address(&sum_owned.0), left_addr);

    let (wa, wb) = (Wrapping(boxed(1_000_000)), Wrapping(boxed(7)));
    let left_addr = address(&wa.0);
    let diff_lr = allocates!(0, 0; wa - &wb);
    assert_eq!(address(&diff_lr.0), left_addr);

    let right_addr = address(&wb.0);
    let quot_rl = allocates!(0, 0; &diff_lr / wb);
    assert_eq!(address(&quot_rl.0), right_addr);

    let addr = address(&quot_rl.0);
    let neg_owned = allocates!(0, 0; -quot_rl);
    assert_eq!(address(&neg_owned.0), addr);
    let sh_owned = allocates!(0, 0; neg_owned << 5u32);
    assert_eq!(address(&sh_owned.0), addr);
    let be_owned = allocates!(0, 0; Wrapping::from_be(sh_owned));
    assert_eq!(address(&be_owned.0), addr);
    let raw_back = allocates!(0, 0; Boxed::from(be_owned));
    assert_eq!(address(&raw_back), addr);
    let wrap_again = allocates!(0, 0; Wrapping::from(raw_back));
    assert_eq!(address(&wrap_again.0), addr);

    // Saturating owned-operand reuse, including when clamping to `MAX` or `MIN`.
    let s_addr = address(&smost.0);
    let clamped = allocates!(0, 1; smost + ssmall);
    assert_eq!(address(&clamped.0), s_addr);
    let s3 = Saturating(boxed(3));
    let s3_addr = address(&s3.0);
    let sub_zero = allocates!(0, 0; s3 - &clamped);
    assert_eq!(address(&sub_zero.0), s3_addr);
    assert_eq!(sub_zero.0, <Boxed as FixedInteger>::zero());
    let s2 = Saturating(boxed(2));
    let right_s_addr = address(&clamped.0);
    let mul_clamp = allocates!(0, 0; &s2 * clamped);
    assert_eq!(address(&mul_clamp.0), right_s_addr);

    let sl_addr = address(&sleast.0);
    let neg_clamp = allocates!(0, 0; -sleast);
    assert_eq!(address(&neg_clamp.0), sl_addr);

    // Compound assignments (`W`, `&W`, `T`, `&T`) write in place without allocating.
    let mut target = Wrapping(boxed(1_000_000));
    let target_addr = address(&target.0);
    let other_raw = boxed(7);
    let other_wrap = Wrapping(boxed(11));
    allocates!(0, 0; target += &other_wrap);
    allocates!(0, 0; target += &other_raw);
    allocates!(0, 0; target -= &other_raw);
    allocates!(0, 0; target *= &other_raw);
    allocates!(0, 0; target /= &other_raw);
    allocates!(0, 0; target %= &other_raw);
    allocates!(0, 0; target &= &other_raw);
    allocates!(0, 0; target |= &other_raw);
    allocates!(0, 0; target ^= &other_raw);
    allocates!(0, 0; target <<= 9u32);
    allocates!(0, 0; target >>= shift_r);
    allocates!(0, 1; target += other_wrap);
    let other13 = boxed(13);
    allocates!(0, 1; target += other13);
    assert_eq!(address(&target.0), target_addr);

    let mut starget = Saturating(largest());
    let starget_addr = address(&starget.0);
    allocates!(0, 0; starget += &other_raw);
    allocates!(0, 0; starget %= &other_raw);
    let s5 = Saturating(boxed(5));
    allocates!(0, 1; starget += s5);
    let raw3 = boxed(3);
    allocates!(0, 1; starget /= raw3);
    assert_eq!(address(&starget.0), starget_addr);

    // `Sum` and `Product` reuse the first item's allocation on owned items, and allocate once on
    // borrowed or empty iterators.
    let w_items = [Wrapping(boxed(3)), Wrapping(boxed(5)), Wrapping(boxed(7))];
    allocates!(1, 0; w_items.iter().sum::<Wrapping<Boxed>>());
    allocates!(1, 0; w_items.iter().product::<Wrapping<Boxed>>());
    let first_w = address(&w_items[0].0);
    let w_sum = allocates!(0, 2; w_items.into_iter().sum::<Wrapping<Boxed>>());
    assert_eq!(address(&w_sum.0), first_w);

    let s_items = [
      Saturating(largest()),
      Saturating(boxed(5)),
      Saturating(boxed(7)),
    ];
    allocates!(1, 0; s_items.iter().sum::<Saturating<Boxed>>());
    allocates!(1, 0; s_items.iter().product::<Saturating<Boxed>>());
    let first_s = address(&s_items[0].0);
    let s_prod = allocates!(0, 2; s_items.into_iter().product::<Saturating<Boxed>>());
    assert_eq!(address(&s_prod.0), first_s);

    allocates!(1, 0; std::iter::empty::<Wrapping<Boxed>>().sum::<Wrapping<Boxed>>());
    allocates!(1, 0; std::iter::empty::<Wrapping<Boxed>>().product::<Wrapping<Boxed>>());
    allocates!(1, 0; std::iter::empty::<&Saturating<Boxed>>().sum::<Saturating<Boxed>>());
    allocates!(1, 0; std::iter::empty::<&Saturating<Boxed>>().product::<Saturating<Boxed>>());

    // Zero allocations before panicking on zero divisor or `Saturating(MIN) % Saturating(-1)`.
    let wz = Wrapping(boxed(0));
    let sz = Saturating(boxed(0));
    let raw_z = boxed(0);
    assert_panics_without_allocating(|| &wrap_again / &wz);
    assert_panics_without_allocating(|| &wrap_again % &wz);
    assert_panics_without_allocating(|| &mul_clamp / &sz);
    assert_panics_without_allocating(|| &mul_clamp % &sz);
    let mut tw = Wrapping(boxed(9));
    assert_panics_without_allocating(|| tw /= &raw_z);
    let mut ts = Saturating(boxed(9));
    assert_panics_without_allocating(|| ts %= &raw_z);
    let sleast2 = Saturating(smallest());
    assert_panics_without_allocating(|| &sleast2 % &sm1);
    let mut ts_min = Saturating(smallest());
    assert_panics_without_allocating(|| ts_min %= &sm1);
  }

  /// `FixedBits` over `Box` matches `Uint`'s allocation counts: bridge conversions move the box
  /// without allocating; reference operators and value-returning methods allocate once; owned
  /// bitwise and shift operators (including shifts `>= Bits`) reuse the owned operand's allocation
  /// in place (the left one when both are owned) and free any other owned operand; compound
  /// assignments, `set_bit` and `clone_from` store in place without allocating; reads and
  /// formatting into a sink allocate nothing; `to_be_bytes_vec` and `to_le_bytes_vec` allocate
  /// their vector once (and nothing at zero bits); and failed parses/slice checks and out-of-range
  /// panics allocate nothing.
  #[test]
  fn fixed_bits_obeys_the_box_allocation_contract() {
    use std::{
      fmt::{self, Write as _},
      hash::{DefaultHasher, Hash, Hasher},
    };

    type BoxBits = FixedBits<U256, Box<[u64; 4]>>;
    type PartialBoxBits = FixedBits<U12, Box<[u64; 1]>>;
    type ZeroBoxBits = FixedBits<U0, Box<[u64; 0]>>;

    struct Sink;
    impl fmt::Write for Sink {
      fn write_str(&mut self, _: &str) -> fmt::Result {
        Ok(())
      }
    }

    let (raw_a, raw_b) = pair();
    let addr_a = address(&raw_a);
    let fb_a = allocates!(0, 0; BoxBits::from_uint(raw_a));
    assert_eq!(address(fb_a.as_uint()), addr_a);
    let raw_a = allocates!(0, 0; fb_a.into_uint());
    assert_eq!(address(&raw_a), addr_a);
    let fb_a = allocates!(0, 0; BoxBits::from(raw_a));
    assert_eq!(address(fb_a.as_uint()), addr_a);
    let fb_b = allocates!(0, 0; BoxBits::from_uint(raw_b));

    // Construction and checked / parsed failures.
    allocates!(1, 0; BoxBits::default());
    let hex_ok = "0x00000000000000000000000000000000000000000000000000000000deadbeef";
    assert!(allocates!(1, 0; hex_ok.parse::<BoxBits>()).is_ok());
    assert!(allocates!(0, 0; "deadbeef".parse::<BoxBits>()).is_err());
    assert!(allocates!(0, 0; "0xdead".parse::<BoxBits>()).is_err());
    assert!(allocates!(0, 0; "0x1000".parse::<PartialBoxBits>()).is_err());
    assert!(allocates!(0, 0; "0x00gg".parse::<PartialBoxBits>()).is_err());
    assert!(allocates!(1, 0; "0x0fff".parse::<PartialBoxBits>()).is_ok());
    allocates!(1, 0; BoxBits::from_be_bytes([0xa5; 32]));
    allocates!(1, 0; BoxBits::from_le_bytes([0x5a; 32]));
    assert!(allocates!(1, 0; PartialBoxBits::checked_from_be_bytes([0x0f, 0xff])).is_some());
    assert!(allocates!(0, 0; PartialBoxBits::checked_from_be_bytes([0x1f, 0xff])).is_none());
    assert!(allocates!(1, 0; PartialBoxBits::checked_from_le_bytes([0xff, 0x0f])).is_some());
    assert!(allocates!(0, 0; PartialBoxBits::checked_from_le_bytes([0xff, 0x1f])).is_none());
    assert!(allocates!(1, 0; PartialBoxBits::checked_from_be_slice(&[0x0f, 0xff])).is_some());
    assert!(allocates!(0, 0; PartialBoxBits::checked_from_be_slice(&[0x10, 0x00])).is_none());
    assert!(allocates!(1, 0; PartialBoxBits::checked_from_le_slice(&[0xff, 0x0f])).is_some());
    assert!(allocates!(0, 0; PartialBoxBits::checked_from_le_slice(&[0x00, 0x10])).is_none());

    // Reads and streaming formatting allocate nothing.
    let mut buf = [0u8; 32];
    let mut hasher = DefaultHasher::new();
    allocates!(0, 0; {
      let _ = (
        fb_a == fb_b,
        fb_a.cmp(&fb_b),
        fb_a.bit(4),
        fb_a.count_ones(),
        fb_a.count_zeros(),
        fb_a.leading_zeros(),
        fb_a.trailing_zeros(),
        fb_a.leading_ones(),
        fb_a.trailing_ones(),
        fb_a.highest_one(),
        fb_a.lowest_one(),
        fb_a.byte(0),
        fb_a.to_be_bytes(),
        fb_a.to_le_bytes(),
        fb_a.copy_be_bytes_to(&mut buf),
        fb_a.copy_le_bytes_to(&mut buf),
      );
      fb_a.hash(&mut hasher);
      let _ = hasher.finish();
      write!(Sink, "{fb_a} {fb_a:?} {fb_a:#68x} {fb_a:_<68X}").expect("sink");
    });

    // Reference operators and value-returning methods allocate once.
    let (ar, br) = (&fb_a, &fb_b);
    let shift = 7u32;
    let shift_r = &shift;
    let over = 300u32;
    let over_r = &over;
    allocates!(1, 0; ar & br);
    allocates!(1, 0; ar | br);
    allocates!(1, 0; ar ^ br);
    allocates!(1, 0; !ar);
    allocates!(1, 0; ar << shift);
    allocates!(1, 0; ar >> shift_r);
    allocates!(1, 0; ar << over_r);
    allocates!(1, 0; ar >> over);
    allocates!(1, 0; fb_a.reverse_bits());
    allocates!(1, 0; fb_a.rotate_left(13));
    allocates!(1, 0; fb_a.rotate_right(13));
    allocates!(1, 0; fb_a.swap_bytes());
    allocates!(1, 0; fb_a.clone());

    // Vec byte forms allocate once at non-zero widths, and nothing at zero bits.
    allocates!(1, 0; fb_a.to_be_bytes_vec());
    allocates!(1, 0; fb_a.to_le_bytes_vec());
    let zero_bits = ZeroBoxBits::default();
    allocates!(0, 0; zero_bits.to_be_bytes_vec());
    allocates!(0, 0; zero_bits.to_le_bytes_vec());

    // Owned-operand reuse on bitwise and shift operators (including `shift >= Bits`).
    let left_addr = address(fb_a.as_uint());
    let and_owned = allocates!(0, 1; fb_a & fb_b);
    assert_eq!(address(and_owned.as_uint()), left_addr);

    let other = BoxBits::from_uint(boxed(0xff));
    let or_lr = allocates!(0, 0; and_owned | &other);
    assert_eq!(address(or_lr.as_uint()), left_addr);

    let right_addr = address(other.as_uint());
    let xor_rl = allocates!(0, 0; &or_lr ^ other);
    assert_eq!(address(xor_rl.as_uint()), right_addr);

    let not_owned = allocates!(0, 0; !xor_rl);
    assert_eq!(address(not_owned.as_uint()), right_addr);
    let shl_owned = allocates!(0, 0; not_owned << 9u32);
    assert_eq!(address(shl_owned.as_uint()), right_addr);
    let shr_owned = allocates!(0, 0; shl_owned >> shift_r);
    assert_eq!(address(shr_owned.as_uint()), right_addr);
    let shl_over = allocates!(0, 0; shr_owned << 300u32);
    assert_eq!(address(shl_over.as_uint()), right_addr);
    assert_eq!(shl_over, BoxBits::default());
    let shr_over = allocates!(0, 0; (!shl_over) >> over_r);
    assert_eq!(address(shr_over.as_uint()), right_addr);

    // Compound assignments, `set_bit` and `clone_from` store in place without allocating.
    let mut target = BoxBits::from_uint(boxed(0x1234));
    let target_addr = address(target.as_uint());
    let rhs_ref = BoxBits::from_uint(boxed(0x00ff));
    allocates!(0, 0; target &= &rhs_ref);
    allocates!(0, 0; target |= &rhs_ref);
    allocates!(0, 0; target ^= &rhs_ref);
    allocates!(0, 0; target <<= 5u32);
    allocates!(0, 0; target >>= shift_r);
    allocates!(0, 0; target <<= 300u32);
    allocates!(0, 0; target >>= over_r);
    allocates!(0, 0; target.set_bit(42, true));
    allocates!(0, 0; target.clone_from(&rhs_ref));
    let rhs_and = BoxBits::from_uint(boxed(0x55));
    let rhs_or = BoxBits::from_uint(boxed(0xaa));
    let rhs_xor = BoxBits::from_uint(boxed(0x0f));
    allocates!(0, 1; target &= rhs_and);
    allocates!(0, 1; target |= rhs_or);
    allocates!(0, 1; target ^= rhs_xor);
    assert_eq!(address(target.as_uint()), target_addr);

    // Zero allocations before panicking.
    let mut t_bit = BoxBits::from_uint(boxed(1));
    assert_panics_without_allocating(|| t_bit.set_bit(256, true));
    assert_panics_without_allocating(|| target.byte(32));
    assert_panics_without_allocating(|| {
      let mut short = [0u8; 31];
      target.copy_be_bytes_to(&mut short);
    });
    assert_panics_without_allocating(|| {
      let mut short = [0u8; 31];
      target.copy_le_bytes_to(&mut short);
    });
  }

  /// Zero-copy views (`from_ref`, `from_mut`, slice/array views, `from_vec`, `into_inner_vec`,
  /// `from_boxed_slice`, `into_inner_boxed_slice`, `from_rc_slice`, `into_inner_rc_slice`,
  /// `from_arc_slice`, `into_inner_arc_slice`) allocate and free nothing across `Wrapping`,
  /// `Saturating` and `FixedBits`, and dropping round-tripped collections of `Box`-backed integers
  /// frees each inner allocation and collection buffer once.
  #[test]
  fn transparent_views_do_not_allocate_or_free_and_drop_once() {
    type BoxBits = FixedBits<U256, Box<[u64; 4]>>;
    type InlineBits = FixedBits<U256, [u64; 4]>;
    type ZeroUint = Uint<U0, [u64; 0]>;
    type ZeroBits = FixedBits<U0, [u64; 0]>;

    // Reference, slice and array views over `Box`-backed integers allocate and free nothing.
    let mut single = boxed(42);
    let mut single_int = boxed_int(-42);
    let mut arr = [boxed(1), boxed(2)];
    let mut arr_int = [boxed_int(-1), boxed_int(2)];
    allocates!(0, 0; {
      let _ = Wrapping::from_ref(&single);
      let _ = Wrapping::from_mut(&mut single);
      let _ = Saturating::from_ref(&single_int);
      let _ = Saturating::from_mut(&mut single_int);
      let _ = BoxBits::from_ref(&single);
      let _ = BoxBits::from_mut(&mut single);

      let ws = Wrapping::from_slice(&arr);
      let _ = Wrapping::as_inner_slice(ws);
      let wsm = Wrapping::from_slice_mut(&mut arr);
      let _ = Wrapping::as_inner_slice_mut(wsm);
      let wa = Wrapping::from_array_ref(&arr);
      let _ = Wrapping::as_inner_array(wa);
      let wam = Wrapping::from_array_mut(&mut arr);
      let _ = Wrapping::as_inner_array_mut(wam);

      let ss = Saturating::from_slice(&arr_int);
      let _ = Saturating::as_inner_slice(ss);
      let ssm = Saturating::from_slice_mut(&mut arr_int);
      let _ = Saturating::as_inner_slice_mut(ssm);
      let sa = Saturating::from_array_ref(&arr_int);
      let _ = Saturating::as_inner_array(sa);
      let sam = Saturating::from_array_mut(&mut arr_int);
      let _ = Saturating::as_inner_array_mut(sam);

      let bs = BoxBits::from_slice(&arr);
      let _ = BoxBits::as_inner_slice(bs);
      let bsm = BoxBits::from_slice_mut(&mut arr);
      let _ = BoxBits::as_inner_slice_mut(bsm);
      let ba = BoxBits::from_array_ref(&arr);
      let _ = BoxBits::as_inner_array(ba);
      let bam = BoxBits::from_array_mut(&mut arr);
      let _ = BoxBits::as_inner_array_mut(bam);
    });

    // Inline and zero-sized integers through `Vec`, `Box<[T]>`, `Rc<[T]>` and `Arc<[T]>`.
    let inline_vec = black_box(vec![
      Inline::from(1u64),
      Inline::from(2u64),
      Inline::from(3u64),
    ]);
    let w_in = allocates!(0, 0; Wrapping::from_vec(inline_vec));
    let inline_vec = allocates!(0, 0; Wrapping::into_inner_vec(w_in));
    let s_in = allocates!(0, 0; Saturating::from_vec(inline_vec));
    let inline_vec = allocates!(0, 0; Saturating::into_inner_vec(s_in));
    let b_in = allocates!(0, 0; InlineBits::from_vec(inline_vec));
    let inline_vec = allocates!(0, 0; InlineBits::into_inner_vec(b_in));
    allocates!(0, 1; drop(inline_vec));

    let zst_vec = black_box(vec![ZeroUint::ZERO; 5]);
    let w_zst = allocates!(0, 0; Wrapping::from_vec(zst_vec));
    let zst_vec = allocates!(0, 0; Wrapping::into_inner_vec(w_zst));
    let s_zst = allocates!(0, 0; Saturating::from_vec(zst_vec));
    let zst_vec = allocates!(0, 0; Saturating::into_inner_vec(s_zst));
    let b_zst = allocates!(0, 0; ZeroBits::from_vec(zst_vec));
    allocates!(0, 0; drop(b_zst));

    let small_box: Box<[Uint<U7>]> = black_box(Box::from([Uint::<U7>::new(5), Uint::<U7>::new(9)]));
    let w_sb = allocates!(0, 0; Wrapping::from_boxed_slice(small_box));
    let small_box = allocates!(0, 0; Wrapping::into_inner_boxed_slice(w_sb));
    let s_sb = allocates!(0, 0; Saturating::from_boxed_slice(small_box));
    let small_box = allocates!(0, 0; Saturating::into_inner_boxed_slice(s_sb));
    let b_sb = allocates!(0, 0; FixedBits::from_boxed_slice(small_box));
    let small_box = allocates!(0, 0; FixedBits::into_inner_boxed_slice(b_sb));
    allocates!(0, 1; drop(small_box));

    // `Vec` of `Box`-backed integers with `capacity > len`: `[0, 0]` across all conversions, and
    // `[0, len + 1]` on drop (each element's `Box<[u64; 4]>` plus the `Vec` buffer).
    let empty_vec: Vec<Boxed> = black_box(Vec::new());
    let w_empty = allocates!(0, 0; Wrapping::from_vec(empty_vec));
    let empty_vec = allocates!(0, 0; Wrapping::into_inner_vec(w_empty));
    let b_empty = allocates!(0, 0; BoxBits::from_vec(empty_vec));
    allocates!(0, 0; drop(b_empty));

    let mut v = Vec::with_capacity(8);
    v.push(boxed(10));
    v.push(boxed(20));
    v.push(boxed(30));
    let v = black_box(v);
    let buf_ptr = v.as_ptr().cast::<()>();
    let cap = v.capacity();
    let elem_addrs = [address(&v[0]), address(&v[1]), address(&v[2])];

    let w_vec = allocates!(0, 0; Wrapping::from_vec(v));
    assert_eq!(
      (w_vec.as_ptr().cast::<()>(), w_vec.len(), w_vec.capacity()),
      (buf_ptr, 3, cap)
    );
    let v = allocates!(0, 0; Wrapping::into_inner_vec(w_vec));
    let s_vec = allocates!(0, 0; Saturating::from_vec(v));
    let v = allocates!(0, 0; Saturating::into_inner_vec(s_vec));
    let fb_vec = allocates!(0, 0; BoxBits::from_vec(v));
    assert_eq!(
      [
        address(fb_vec[0].as_uint()),
        address(fb_vec[1].as_uint()),
        address(fb_vec[2].as_uint()),
      ],
      elem_addrs
    );
    let v = allocates!(0, 0; BoxBits::into_inner_vec(fb_vec));
    allocates!(0, 4; drop(v));

    // Direct drop in each wrapped `Vec` representation frees every element box and the buffer once.
    let w_raw = black_box(vec![boxed(1), boxed(2), boxed(3)]);
    let w_drop = allocates!(0, 0; Wrapping::from_vec(w_raw));
    allocates!(0, 4; drop(w_drop));
    let s_raw = black_box(vec![boxed_int(-1), boxed_int(2), boxed_int(-3)]);
    let s_drop = allocates!(0, 0; Saturating::from_vec(s_raw));
    allocates!(0, 4; drop(s_drop));
    let mut spare = Vec::with_capacity(6);
    spare.push(boxed(7));
    spare.push(boxed(8));
    let fb_drop = allocates!(0, 0; BoxBits::from_vec(black_box(spare)));
    allocates!(0, 3; drop(fb_drop));

    // `Box<[T]>` of `Box`-backed integers: `[0, 0]` across conversions, `[0, len + 1]` on drop.
    let empty_bs: Box<[Boxed]> = black_box(Box::from([]));
    let w_ebs = allocates!(0, 0; Wrapping::from_boxed_slice(empty_bs));
    let empty_bs = allocates!(0, 0; Wrapping::into_inner_boxed_slice(w_ebs));
    allocates!(0, 0; drop(empty_bs));

    let bs: Box<[Boxed]> = black_box(Box::from([boxed(100), boxed(200), boxed(300)]));
    let bs_ptr = bs.as_ptr().cast::<()>();
    let w_bs = allocates!(0, 0; Wrapping::from_boxed_slice(bs));
    assert_eq!(w_bs.as_ptr().cast::<()>(), bs_ptr);
    let bs = allocates!(0, 0; Wrapping::into_inner_boxed_slice(w_bs));
    let s_bs = allocates!(0, 0; Saturating::from_boxed_slice(bs));
    let bs = allocates!(0, 0; Saturating::into_inner_boxed_slice(s_bs));
    let fb_bs = allocates!(0, 0; BoxBits::from_boxed_slice(bs));
    assert_eq!(fb_bs.as_ptr().cast::<()>(), bs_ptr);
    allocates!(0, 4; drop(fb_bs));

    let w_bs_raw: Box<[BoxedInt]> = black_box(Box::from([boxed_int(-5), boxed_int(6)]));
    let w_bs_int = allocates!(0, 0; Wrapping::from_boxed_slice(w_bs_raw));
    allocates!(0, 3; drop(w_bs_int));
    let s_bs_raw: Box<[BoxedInt]> = black_box(Box::from([boxed_int(-5), boxed_int(6)]));
    let s_bs_int = allocates!(0, 0; Saturating::from_boxed_slice(s_bs_raw));
    allocates!(0, 3; drop(s_bs_int));

    // `Rc<[T]>` of `Box`-backed integers with a second strong owner and a `Weak`: conversions and
    // dropping the first strong owner free nothing, dropping the last strong owner frees the 2
    // inner `Box` allocations, and dropping the `Weak` frees the 1 `RcInner` allocation.
    let rc: Rc<[Boxed]> = black_box(Rc::from([boxed(11), boxed(22)]));
    let rc_ptr = rc.as_ptr().cast::<()>();
    let rc_keep = allocates!(0, 0; Rc::clone(&rc));
    let rc_weak = allocates!(0, 0; Rc::downgrade(&rc));
    let w_rc = allocates!(0, 0; Wrapping::from_rc_slice(rc));
    assert_eq!(w_rc.as_ptr().cast::<()>(), rc_ptr);
    let rc = allocates!(0, 0; Wrapping::into_inner_rc_slice(w_rc));
    let s_rc = allocates!(0, 0; Saturating::from_rc_slice(rc));
    let rc = allocates!(0, 0; Saturating::into_inner_rc_slice(s_rc));
    let fb_rc = allocates!(0, 0; BoxBits::from_rc_slice(rc));
    let rc = allocates!(0, 0; BoxBits::into_inner_rc_slice(fb_rc));
    let fb_rc = allocates!(0, 0; BoxBits::from_rc_slice(rc));
    assert_eq!(fb_rc.as_ptr().cast::<()>(), rc_ptr);
    allocates!(0, 0; drop(rc_keep));
    allocates!(0, 2; drop(fb_rc));
    assert!(rc_weak.upgrade().is_none());
    allocates!(0, 1; drop(rc_weak));

    #[cfg(target_has_atomic = "ptr")]
    {
      let zst_arc: Arc<[ZeroUint]> = black_box(Arc::from([ZeroUint::ZERO, ZeroUint::ZERO]));
      let w_za = allocates!(0, 0; Wrapping::from_arc_slice(zst_arc));
      let zst_arc = allocates!(0, 0; Wrapping::into_inner_arc_slice(w_za));
      let s_za = allocates!(0, 0; Saturating::from_arc_slice(zst_arc));
      let zst_arc = allocates!(0, 0; Saturating::into_inner_arc_slice(s_za));
      let b_za = allocates!(0, 0; ZeroBits::from_arc_slice(zst_arc));
      allocates!(0, 1; drop(b_za));

      let arc: Arc<[Boxed]> = black_box(Arc::from([boxed(33), boxed(44)]));
      let arc_ptr = arc.as_ptr().cast::<()>();
      let arc_keep = allocates!(0, 0; Arc::clone(&arc));
      let arc_weak = allocates!(0, 0; Arc::downgrade(&arc));
      let w_arc = allocates!(0, 0; Wrapping::from_arc_slice(arc));
      assert_eq!(w_arc.as_ptr().cast::<()>(), arc_ptr);
      let arc = allocates!(0, 0; Wrapping::into_inner_arc_slice(w_arc));
      let s_arc = allocates!(0, 0; Saturating::from_arc_slice(arc));
      let arc = allocates!(0, 0; Saturating::into_inner_arc_slice(s_arc));
      let fb_arc = allocates!(0, 0; BoxBits::from_arc_slice(arc));
      let arc = allocates!(0, 0; BoxBits::into_inner_arc_slice(fb_arc));
      let fb_arc = allocates!(0, 0; BoxBits::from_arc_slice(arc));
      assert_eq!(fb_arc.as_ptr().cast::<()>(), arc_ptr);
      allocates!(0, 0; drop(arc_keep));
      allocates!(0, 2; drop(fb_arc));
      assert!(arc_weak.upgrade().is_none());
      allocates!(0, 1; drop(arc_weak));
    }
  }
}

/// Emits the checks of a shared storage, the pointer `$pointer` of four limbs at 256 bits, in the
/// module `$module`. A result is a new allocation, also where a `Box` stores in place, unless it is
/// the allocation of an operand, and an integer that an operation takes gives up its share unless
/// the result is its allocation: the allocation is freed where the integer was its only owner, and
/// kept, with its value, where another owner holds it.
macro_rules! shared_storage {
  ($module:ident, $pointer:ident) => {
    mod $module {
      use super::*;

      /// An unsigned integer of 256 bits in a shared pointer to four limbs.
      type Shared = Uint<U256, $pointer<[u64; 4]>>;

      /// The signed integer of the same width and storage.
      type SharedInt = Int<U256, $pointer<[u64; 4]>>;

      /// The non-zero integer over `Shared`.
      type SharedNonZero = NonZeroUint<U256, $pointer<[u64; 4]>>;

      /// The non-zero integer over `SharedInt`.
      type SharedNonZeroInt = NonZeroInt<U256, $pointer<[u64; 4]>>;

      /// The shared unsigned integer of `value`, with one owner, observed.
      fn shared(value: u64) -> Shared {
        black_box(Shared::from(value))
      }

      /// The shared signed integer of `value`, with one owner, observed.
      fn shared_int(value: i64) -> SharedInt {
        black_box(SharedInt::from(value))
      }

      /// Two shared integers, a larger and a smaller one, each with one owner.
      fn pair() -> (Shared, Shared) {
        (shared(1_000_000), shared(7))
      }

      /// A shared non-zero integer, with one owner.
      fn divisor() -> SharedNonZero {
        black_box(SharedNonZero::new(shared(3)).expect("not zero"))
      }

      /// The largest shared unsigned integer, observed.
      fn largest() -> Shared {
        black_box(<Shared as FixedInteger>::max_value())
      }

      /// The smallest shared signed integer, observed.
      fn smallest() -> SharedInt {
        black_box(<SharedInt as FixedInteger>::min_value())
      }

      /// An operation on references that returns an integer allocates that integer, and nothing
      /// else.
      #[test]
      fn results_are_new_allocations() {
        let (a, b) = pair();
        allocates!(1, 0; &a + &b);
        allocates!(1, 0; &a - &b);
        allocates!(1, 0; &a * &b);
        allocates!(1, 0; &a / &b);
        allocates!(1, 0; &a % &b);
        allocates!(1, 0; &a & &b);
        allocates!(1, 0; &a | &b);
        allocates!(1, 0; &a ^ &b);
        allocates!(1, 0; !&a);
        allocates!(1, 0; &a << 7u32);
        allocates!(1, 0; &a >> 7u32);
        allocates!(1, 0; a.isqrt());
        allocates!(1 + WORK, WORK; a.wrapping_pow(3));
        allocates!(1, 0; a.checked_add(&b));
        allocates!(1, 0; a.wrapping_mul(&b));
        let divisor = divisor();
        allocates!(1, 0; &a / &divisor);
        allocates!(1, 0; &a % &divisor);
        let negative = shared_int(-1_000_000);
        allocates!(1, 0; -&negative);
      }

      /// An operator with an owned operand allocates its result, where a `Box` stores it in that
      /// operand, and frees each operand that it owns alone.
      #[test]
      fn owned_operands_give_up_their_share() {
        let (a, b) = pair();
        allocates!(1, 2; a + b);
        let (a, b) = pair();
        allocates!(1, 1; a + &b);
        let (a, b) = pair();
        allocates!(1, 1; &a - b);
        let (a, b) = pair();
        allocates!(1, 2; a * b);
        let (a, b) = pair();
        allocates!(1, 2; a / b);
        let (a, b) = pair();
        allocates!(1, 1; &a % b);
        let (a, b) = pair();
        allocates!(1, 1; a ^ &b);
        let (a, _) = pair();
        allocates!(1, 1; !a);
        let (a, _) = pair();
        allocates!(1, 1; a << 3u32);
        let (a, _) = pair();
        allocates!(1, 1; a >> 3u32);
        let negative = shared_int(-1_000_000);
        allocates!(1, 1; -negative);

        // By a non-zero divisor.
        let (a, _) = pair();
        let by = divisor();
        allocates!(1, 2; a / by);
        let (a, _) = pair();
        let by = divisor();
        allocates!(1, 1; a % &by);
        let (a, _) = pair();
        let by = divisor();
        allocates!(1, 1; &a / by);

        // An operand that another owner holds too is not freed, and keeps its value where it is.
        let (a, b) = pair();
        let (first, second) = (a.clone(), b.clone());
        let (at_first, at_second) = (address(&first), address(&second));
        let sum = allocates!(1, 0; a + b);
        assert_eq!(sum.to_string(), "1000007");
        assert_eq!((address(&first), address(&second)), (at_first, at_second));
        assert_eq!(first.to_string(), "1000000");
        assert_eq!(second.to_string(), "7");
        assert_ne!(address(&sum), at_first);
        assert_ne!(address(&sum), at_second);
      }

      /// `clone` shares the allocation, `clone_from` takes a share of the source's, and `set_bit`
      /// puts the changed value in a new allocation, which leaves the other owners their value.
      #[test]
      fn shares_and_writes() {
        let (mut a, b) = pair();
        let other = allocates!(0, 0; a.clone());
        assert_eq!(address(&other), address(&a));

        // `a` has another owner: its old allocation stays, with its value.
        allocates!(1, 0; a.set_bit(100, true));
        assert_ne!(address(&other), address(&a));
        assert!(a.bit(100));
        assert!(!other.bit(100));

        // `a` is now the only owner of its allocation, which a second write frees.
        allocates!(1, 1; a.set_bit(101, true));
        assert!(a.bit(100) && a.bit(101));

        // The target gives up its allocation and shares that of the source.
        allocates!(0, 1; a.clone_from(&b));
        assert_eq!(address(&a), address(&b));
      }

      /// `Sum` and `Product` compute on the stack and allocate their result once. The items that
      /// the fold owns alone are freed, and those that another owner holds are kept.
      #[test]
      fn folds_allocate_once() {
        let values = [shared(3), shared(5), shared(7)];
        allocates!(1, 0; values.iter().sum::<Shared>());
        allocates!(1, 0; values.iter().product::<Shared>());
        let sum = allocates!(1, 3; values.into_iter().sum::<Shared>());
        assert_eq!(sum.to_string(), "15");

        let values = [shared(3), shared(5), shared(7)];
        let product = allocates!(1, 3; values.into_iter().product::<Shared>());
        assert_eq!(product.to_string(), "105");

        let values = [shared(3), shared(5), shared(7)];
        let others = values.clone();
        let first = address(&others[0]);
        let sum = allocates!(1, 0; values.into_iter().sum::<Shared>());
        assert_ne!(address(&sum), first);
        assert_eq!(address(&others[0]), first);
        assert_eq!(others[0].to_string(), "3");

        allocates!(1, 0; std::iter::empty::<Shared>().sum::<Shared>());
        allocates!(1, 0; std::iter::empty::<Shared>().product::<Shared>());
        allocates!(1, 0; std::iter::empty::<&Shared>().sum::<Shared>());
        allocates!(1, 0; std::iter::empty::<&Shared>().product::<Shared>());
      }

      /// Each way of building an integer allocates once.
      #[test]
      fn construction_allocates_once() {
        allocates!(1, 0; <Shared as FixedInteger>::zero());
        allocates!(1, 0; Shared::default());
        allocates!(1, 0; <Shared as IntegerOne>::one());
        allocates!(1, 0; <Shared as FixedInteger>::min_value());
        allocates!(1, 0; <Shared as FixedInteger>::max_value());
        allocates!(1, 0; <SharedInt as FixedInteger>::min_value());
        allocates!(1, 0; Shared::from(5u64));
        allocates!(1, 0; Shared::checked_cast_from(5u64));
        let parsed = allocates!(1, 0; "340282366920938463463374607431768211456".parse::<Shared>());
        assert!(parsed.is_ok());
        let inline = black_box(Inline::from(5u64));
        allocates!(1, 0; Shared::widen_from(&inline));
      }

      /// The pointer moves into an integer and out of it without a copy, an array of limbs is put
      /// in one allocation, and the limbs of an integer that is taken leave its allocation, which
      /// is freed.
      #[test]
      fn pointers_move_and_limbs_are_stored_once() {
        let pointer = black_box($pointer::new([1u64, 2, 3, 4]));
        let limbs = std::ptr::from_ref(&*pointer);
        let integer = allocates!(0, 0; Shared::from(pointer));
        assert_eq!(address(&integer), limbs);
        let pointer = allocates!(0, 0; <$pointer<[u64; 4]>>::from(integer));
        assert_eq!(std::ptr::from_ref(&*pointer), limbs);
        allocates!(1, 0; Shared::from_limbs(*pointer));
        let integer = allocates!(1, 0; Shared::checked_from_limbs(*pointer)).expect("in range");
        allocates!(0, 1; integer.into_limbs());
      }

      /// What reads a value without returning an integer in a heap storage does not allocate.
      #[test]
      fn reads_do_not_allocate() {
        let (a, b) = pair();
        allocates!(0, 0; u64::checked_cast_from(&a));
        allocates!(0, 0; Inline::widen_from(&a));
        allocates!(0, 0; a == b);
        allocates!(0, 0; a < b);
        allocates!(0, 0; a.cmp(&b));
        allocates!(0, 0; a.count_ones());
        allocates!(0, 0; a.leading_zeros());
        allocates!(0, 0; a.bit(3));
      }

      /// The text of a shared integer allocates what the text of its inline twin does.
      #[test]
      fn the_text_allocates_as_for_the_inline_twin() {
        let (a, _) = pair();
        let twin = black_box(Inline::from(1_000_000u64));
        let (inline, expected) = counted(|| twin.to_string());
        let (text, counts) = counted(|| a.to_string());
        assert_eq!((text, counts), (inline, expected));
        let (inline, expected) = counted(|| format!("{twin:x}"));
        let (text, counts) = counted(|| format!("{a:x}"));
        assert_eq!((text, counts), (inline, expected));
      }

      /// The pointer is its own non-zero storage: the conversions between an integer and its
      /// non-zero integer move it, and a row that returns no integer lends it. A cast between the
      /// signs, which a `Box` makes in place, allocates its result.
      #[test]
      fn nonzero_integers_move_and_lend_their_pointer() {
        let (a, b) = pair();
        let nonzero = allocates!(0, 0; SharedNonZero::new(a)).expect("not zero");
        let integer = allocates!(0, 0; nonzero.get());
        let nonzero = allocates!(0, 0; SharedNonZero::try_from(integer)).expect("not zero");
        let signed = allocates!(1, 1; nonzero.cast_signed());
        let nonzero = allocates!(1, 1; signed.cast_unsigned());
        allocates!(0, 0; nonzero.leading_zeros());
        allocates!(0, 0; nonzero.count_ones());
        let other = SharedNonZero::new(b).expect("not zero");
        allocates!(1, 0; nonzero.checked_mul(&other));
        let negative = black_box(SharedNonZeroInt::new(shared_int(-5)).expect("not zero"));
        allocates!(1, 0; negative.unsigned_abs());
        allocates!(1, 0; <SharedNonZero as NonZeroLimits>::min_value());
        allocates!(1, 0; <SharedNonZero as NonZeroLimits>::max_value());
        allocates!(1, 0; <SharedNonZeroInt as NonZeroLimits>::min_value());
      }

      /// A checked method that returns `None` builds no integer, and one that returns `Some`
      /// builds that one, or shares the value of its operand where that is the result.
      #[test]
      fn checked_methods_build_nothing_for_none() {
        let (a, b) = pair();
        let most = largest();
        assert!(allocates!(0, 0; most.checked_add(&b)).is_none());
        assert!(allocates!(0, 0; b.checked_sub(&a)).is_none());
        assert!(allocates!(0, 0; most.checked_mul(&a)).is_none());
        assert!(allocates!(0, 0; a.checked_neg()).is_none());
        assert!(allocates!(WORK, WORK; most.checked_pow(2)).is_none());
        assert!(allocates!(0, 0; a.checked_shl(256)).is_none());
        assert!(allocates!(0, 0; a.checked_shr(256)).is_none());
        assert!(allocates!(1, 0; a.checked_sub(&b)).is_some());
        assert!(allocates!(1, 0; a.checked_lcm(&b)).is_some());
        assert!(allocates!(WORK, WORK; most.checked_lcm(&b)).is_none());
        allocates!(1, 0; a.gcd(&b));
        allocates!(1, 0; a.lcm(&b));
        allocates!(3, 0; a.extended_gcd(&b));
        allocates!(1, 0; a.mul_redc(&b, &most, 1));
        allocates!(1 + WORK, WORK; a.square_redc(&most, 1));
        assert!(allocates!(1 + WORK, WORK; b.inv_ring()).is_some());
        assert!(allocates!(0, 0; a.inv_ring()).is_none());
        assert!(allocates!(1, 0; a.checked_mul_redc(&b, &most, 1)).is_some());
        assert!(allocates!(1 + WORK, WORK; a.checked_square_redc(&most, 1)).is_some());
        assert!(allocates!(0, 0; a.checked_mul_redc(&b, &a, 1)).is_none());
        assert!(allocates!(0, 0; a.checked_mul_redc(&b, &most, 3)).is_none());
        assert!(allocates!(0, 0; a.checked_square_redc(&a, 1)).is_none());
        assert!(allocates!(0, 0; a.checked_square_redc(&most, 3)).is_none());
        let zero = black_box(<Shared as FixedInteger>::zero());
        let wide_a = black_box(Shared::from_limbs([5, 0, 0, 1]));
        let wide_b = black_box(Shared::from_limbs([3, 1, 0, 0]));
        let coprime = black_box(Shared::from_limbs([5, 0, 2, 0]));
        let no_inv = black_box(Shared::from_limbs([3, 0, 6, 0]));
        let mod_odd = black_box(Shared::from_limbs([3, 0, 12, 0]));
        allocates!(1, 0; a.reduce_mod(&b));
        allocates!(1, 0; wide_a.reduce_mod(&b));
        allocates!(1, 0; wide_b.reduce_mod(&wide_a));
        allocates!(1 + WORK, WORK; wide_a.reduce_mod(&wide_b));
        allocates!(1, 0; a.add_mod(&b, &most));
        allocates!(1, 0; a.sub_mod(&b, &most));
        allocates!(1, 0; b.sub_mod(&a, &most));
        allocates!(1, 0; a.neg_mod(&most));
        allocates!(1 + WORK, WORK; wide_a.add_mod(&b, &wide_b));
        allocates!(1 + WORK, WORK; b.add_mod(&wide_a, &wide_b));
        allocates!(1 + WORK, WORK; wide_a.sub_mod(&b, &wide_b));
        allocates!(1 + WORK, WORK; b.sub_mod(&wide_a, &wide_b));
        allocates!(1 + WORK, WORK; wide_a.neg_mod(&wide_b));
        allocates!(1 + WORK, WORK; wide_a.mul_mod(&wide_b, &mod_odd));
        allocates!(1 + WORK, WORK; wide_a.pow_mod(&b, &mod_odd));
        assert!(allocates!(0, 0; wide_a.checked_reduce_mod(&zero)).is_none());
        assert!(allocates!(0, 0; wide_a.checked_add_mod(&wide_b, &zero)).is_none());
        assert!(allocates!(0, 0; wide_a.checked_sub_mod(&wide_b, &zero)).is_none());
        assert!(allocates!(0, 0; wide_a.checked_neg_mod(&zero)).is_none());
        assert!(allocates!(0, 0; wide_a.checked_mul_mod(&wide_b, &zero)).is_none());
        assert!(allocates!(0, 0; wide_a.checked_pow_mod(&b, &zero)).is_none());
        assert!(allocates!(0, 0; wide_a.checked_inv_mod(&zero)).is_none());
        assert!(allocates!(1, 0; a.checked_reduce_mod(&b)).is_some());
        assert!(allocates!(1 + WORK, WORK; wide_a.checked_reduce_mod(&wide_b)).is_some());
        assert!(allocates!(1, 0; a.checked_add_mod(&b, &most)).is_some());
        assert!(allocates!(1, 0; b.checked_sub_mod(&a, &most)).is_some());
        assert!(allocates!(1, 0; a.checked_neg_mod(&most)).is_some());
        assert!(allocates!(1 + WORK, WORK; wide_a.checked_add_mod(&b, &wide_b)).is_some());
        assert!(allocates!(1 + WORK, WORK; wide_a.checked_sub_mod(&b, &wide_b)).is_some());
        assert!(allocates!(1 + WORK, WORK; wide_a.checked_neg_mod(&wide_b)).is_some());
        assert!(allocates!(1 + WORK, WORK; wide_a.checked_mul_mod(&wide_b, &mod_odd)).is_some());
        assert!(allocates!(1 + WORK, WORK; wide_a.checked_pow_mod(&b, &mod_odd)).is_some());
        assert!(allocates!(1 + WORK, WORK; coprime.inv_mod(&mod_odd)).is_some());
        assert!(allocates!(1 + WORK, WORK; coprime.checked_inv_mod(&mod_odd)).is_some());
        assert!(allocates!(WORK, WORK; no_inv.inv_mod(&mod_odd)).is_none());
        assert!(allocates!(WORK, WORK; no_inv.checked_inv_mod(&mod_odd)).is_none());
        let (c, d) = (shared_int(-1_000_000), shared_int(7));
        allocates!(1, 0; c.gcd(&d));
        allocates!(1, 0; c.lcm(&d));
        assert!(allocates!(1, 0; c.checked_lcm(&d)).is_some());
        allocates!(3, 0; c.extended_gcd(&d));
        let least = smallest();
        assert!(allocates!(WORK, WORK; least.checked_lcm(&d)).is_none());
        assert!(allocates!(0, 0; least.checked_abs()).is_none());
        assert!(allocates!(0, 0; least.checked_neg()).is_none());
        let szero = black_box(<SharedInt as FixedInteger>::zero());
        let sexp_neg = shared_int(-5);
        let swide_a = black_box(-SharedInt::from_limbs([5, 0, 0, 1]));
        let swide_b = black_box(-SharedInt::from_limbs([3, 1, 0, 0]));
        let scoprime = black_box(-SharedInt::from_limbs([5, 0, 2, 0]));
        let sno_inv = black_box(-SharedInt::from_limbs([3, 0, 6, 0]));
        let smod_odd = black_box(-SharedInt::from_limbs([3, 0, 12, 0]));
        allocates!(1, 0; c.reduce_mod(&d));
        allocates!(1, 0; swide_a.reduce_mod(&d));
        allocates!(1, 0; swide_b.reduce_mod(&swide_a));
        allocates!(1 + WORK, WORK; swide_a.reduce_mod(&swide_b));
        allocates!(1, 0; c.add_mod(&d, &least));
        allocates!(1, 0; c.sub_mod(&d, &least));
        allocates!(1, 0; c.neg_mod(&least));
        allocates!(1 + WORK, WORK; swide_a.add_mod(&d, &swide_b));
        allocates!(1 + WORK, WORK; d.add_mod(&swide_a, &swide_b));
        allocates!(1 + WORK, WORK; swide_a.sub_mod(&d, &swide_b));
        allocates!(1 + WORK, WORK; d.sub_mod(&swide_a, &swide_b));
        allocates!(1 + WORK, WORK; swide_a.neg_mod(&swide_b));
        allocates!(1, 0; swide_a.mul_mod(&swide_b, &d));
        allocates!(1 + WORK, WORK; swide_a.mul_mod(&swide_b, &smod_odd));
        allocates!(1 + WORK, WORK; scoprime.pow_mod(&d, &smod_odd));
        allocates!(1 + WORK, WORK; scoprime.pow_mod(&sexp_neg, &smod_odd));
        assert!(allocates!(0, 0; swide_a.checked_reduce_mod(&szero)).is_none());
        assert!(allocates!(0, 0; swide_a.checked_add_mod(&swide_b, &szero)).is_none());
        assert!(allocates!(0, 0; swide_a.checked_sub_mod(&swide_b, &szero)).is_none());
        assert!(allocates!(0, 0; swide_a.checked_neg_mod(&szero)).is_none());
        assert!(allocates!(0, 0; swide_a.checked_mul_mod(&swide_b, &szero)).is_none());
        assert!(allocates!(0, 0; swide_a.checked_pow_mod(&sexp_neg, &szero)).is_none());
        assert!(allocates!(0, 0; swide_a.checked_inv_mod(&szero)).is_none());
        assert!(
          allocates!(1 + WORK, WORK; scoprime.checked_pow_mod(&sexp_neg, &smod_odd)).is_some()
        );
        assert!(allocates!(WORK, WORK; sno_inv.checked_pow_mod(&sexp_neg, &smod_odd)).is_none());
        assert!(allocates!(1 + WORK, WORK; scoprime.inv_mod(&smod_odd)).is_some());
        assert!(allocates!(1 + WORK, WORK; scoprime.checked_inv_mod(&smod_odd)).is_some());
        assert!(allocates!(WORK, WORK; sno_inv.inv_mod(&smod_odd)).is_none());
        assert!(allocates!(WORK, WORK; sno_inv.checked_inv_mod(&smod_odd)).is_none());

        // The absolute value of a value that is not negative is that value, which it shares.
        let positive = shared_int(5);
        let same = allocates!(0, 0; positive.checked_abs()).expect("in range");
        assert_eq!(address(&same), address(&positive));
      }

      /// A saturating method that saturates builds its bound, and no wrapped result beside it.
      #[test]
      fn saturating_methods_build_their_bound_alone() {
        let (a, b) = pair();
        let most = largest();
        allocates!(1, 0; most.saturating_add(&b));
        allocates!(1, 0; b.saturating_sub(&a));
        allocates!(1, 0; most.saturating_mul(&a));
        allocates!(1 + WORK, WORK; most.saturating_pow(2));
        let least = smallest();
        let one = shared_int(1);
        let minus_one = shared_int(-1);
        allocates!(1, 0; least.saturating_add(&minus_one));
        allocates!(1, 0; least.saturating_sub(&one));
        allocates!(1, 0; least.saturating_mul(&minus_one));
        allocates!(1, 0; least.saturating_div(&minus_one));
        allocates!(1 + WORK, WORK; least.saturating_pow(3));
        allocates!(1, 0; least.saturating_neg());
        allocates!(1, 0; least.saturating_abs());
      }

      /// The carrying addition and the borrowing subtraction build their result alone, also with
      /// a carry or a borrow to take in, whatever flag they return.
      #[test]
      fn carries_and_borrows_build_one_integer() {
        let (a, b) = pair();
        let most = largest();
        let (_, carry) = allocates!(1, 0; a.carrying_add(&b, true));
        assert!(!carry);
        let (_, carry) = allocates!(1, 0; most.carrying_add(&b, true));
        assert!(carry);
        let (_, borrow) = allocates!(1, 0; a.borrowing_sub(&b, true));
        assert!(!borrow);
        let (_, borrow) = allocates!(1, 0; b.borrowing_sub(&a, true));
        assert!(borrow);
      }

      /// The carrying addition and the borrowing subtraction of `Int` build their result alone,
      /// with a carry or a borrow to take in or without, whether the exact value overflows the
      /// range or not. No result is the value of an operand, which it would share.
      #[test]
      fn signed_carries_and_borrows_build_one_integer() {
        let (a, b) = (shared_int(-1_000_000), shared_int(7));
        let least = smallest();
        let greatest = black_box(<SharedInt as FixedInteger>::max_value());
        let (_, overflow) = allocates!(1, 0; a.carrying_add(&b, true));
        assert!(!overflow);
        let (_, overflow) = allocates!(1, 0; greatest.carrying_add(&b, true));
        assert!(overflow);
        let (_, overflow) = allocates!(1, 0; a.carrying_add(&b, false));
        assert!(!overflow);
        let (_, overflow) = allocates!(1, 0; least.carrying_add(&a, false));
        assert!(overflow);
        let (_, overflow) = allocates!(1, 0; a.borrowing_sub(&b, true));
        assert!(!overflow);
        let (_, overflow) = allocates!(1, 0; least.borrowing_sub(&b, true));
        assert!(overflow);
        let (_, overflow) = allocates!(1, 0; a.borrowing_sub(&b, false));
        assert!(!overflow);
        let (_, overflow) = allocates!(1, 0; greatest.borrowing_sub(&a, false));
        assert!(overflow);
      }

      /// The products with a carry build the two halves that they return, of both signs, and no
      /// half is the value of an operand, which it would share: the low half of a signed product
      /// is the unsigned integer in a pointer of the same kind.
      #[test]
      fn carrying_products_build_both_halves() {
        let (a, b) = pair();
        let halves = allocates!(2, 0; a.carrying_mul(&b, &b));
        assert_eq!(halves, (shared(7_000_007), shared(0)));
        let halves = allocates!(2, 0; a.carrying_mul_add(&b, &b, &a));
        assert_eq!(halves, (shared(8_000_007), shared(0)));
        let (c, d, e) = (shared_int(-1_000_000), shared_int(7), shared_int(-3));
        let (_, high) = allocates!(2, 0; c.carrying_mul(&d, &e));
        assert_eq!(high, shared_int(-1));
        let (_, high) = allocates!(2, 0; c.carrying_mul_add(&d, &e, &d));
        assert_eq!(high, shared_int(-1));
      }

      /// The widening product is in the default storage of its width, which is inline, so it
      /// allocates nothing, of two shared operands, of a shared operand by an inline one and the
      /// reverse, of both signs.
      #[test]
      fn widening_products_allocate_nothing() {
        let (a, b) = pair();
        let twin = black_box(Inline::from(5u64));
        allocates!(0, 0; a.widening_mul(&b));
        allocates!(0, 0; a.widening_mul(&twin));
        allocates!(0, 0; twin.widening_mul(&a));
        let (c, d) = (shared_int(-1_000_000), shared_int(7));
        let signed_twin = black_box(Int::<U256, [u64; 4]>::from(-5i64));
        allocates!(0, 0; c.widening_mul(&d));
        allocates!(0, 0; c.widening_mul(&signed_twin));
        allocates!(0, 0; signed_twin.widening_mul(&c));
      }

      /// The mixed signed and unsigned arithmetic methods build the one integer that they return,
      /// none for `None`, and none before a strict overflow panic.
      #[test]
      fn mixed_arithmetic_builds_only_what_it_returns() {
        mixed_arithmetic_allocations!(
          Shared,
          SharedInt,
          pair(),
          shared_int,
          largest(),
          smallest()
        );
      }

      /// Bit-field extraction builds the one integer that it returns, and allocates nothing before
      /// an out-of-range panic.
      #[test]
      fn bit_fields_build_only_what_they_return() {
        bit_field_allocations!($pointer);
      }

      /// The exact division builds its quotient, and nothing for a division that leaves a
      /// remainder.
      #[test]
      fn exact_division_builds_only_a_quotient() {
        let (a, b) = pair();
        assert!(allocates!(0, 0; a.div_exact(&b)).is_none());
        let by = shared(1_000);
        assert!(allocates!(1, 0; a.div_exact(&by)).is_some());
      }

      /// The casts between the signs and the conversion from a byte order that reverses the bytes
      /// allocate their result, where a `Box` keeps its allocation, and free the integer that they
      /// take where it was the only owner.
      #[test]
      fn casts_and_byte_orders_allocate_their_result() {
        let (a, b) = pair();
        let other = a.clone();
        let signed = allocates!(1, 0; a.cast_signed());
        assert_ne!(address(&signed), address(&other));
        assert_eq!(other.to_string(), "1000000");
        let unsigned = allocates!(1, 1; signed.cast_unsigned());
        assert_eq!(unsigned, other);

        // The largest unsigned value is above every signed one, and saturates.
        let most = largest();
        let signed = allocates!(1, 1; most.saturating_cast_signed());
        assert_eq!(signed, <SharedInt as FixedInteger>::max_value());

        // A negative value saturates to zero.
        let negative = shared_int(-5);
        let unsigned = allocates!(1, 1; negative.saturating_cast_unsigned());
        assert_eq!(unsigned, <Shared as FixedInteger>::zero());

        // One of the two reverses the bytes, on every target, and the other returns its integer.
        let twice = allocates!(1, 1; Shared::from_le(Shared::from_be(b)));
        assert_eq!(twice, shared(7).swap_bytes());

        // The conversions to a byte order borrow their integer: the one that reverses the bytes
        // builds an integer, and the other shares the value.
        allocates!(1, 0; (twice.to_be(), twice.to_le()));
      }

      /// The rows of the non-zero integers build what they return: nothing for `None`, and the
      /// bound alone where they saturate.
      #[test]
      fn nonzero_methods_build_only_what_they_return() {
        let least = black_box(<SharedNonZeroInt as NonZeroLimits>::min_value());
        assert!(allocates!(0, 0; least.checked_neg()).is_none());
        allocates!(1, 0; least.saturating_neg());
        assert!(allocates!(0, 0; least.checked_abs()).is_none());
        allocates!(1, 0; least.saturating_abs());
        allocates!(1, 0; least.unsigned_abs());

        let most = black_box(<SharedNonZero as NonZeroLimits>::max_value());
        let one = shared(1);
        assert!(allocates!(0, 0; most.checked_mul(&most)).is_none());
        allocates!(1, 0; most.saturating_mul(&most));
        assert!(allocates!(WORK, WORK; most.checked_pow(2)).is_none());
        allocates!(1 + WORK, WORK; most.saturating_pow(2));
        assert!(allocates!(0, 0; most.checked_add(&one)).is_none());
        allocates!(1, 0; most.saturating_add(&one));

        // The absolute value of a value that is not negative is that value, which it shares.
        let positive = black_box(SharedNonZeroInt::new(shared_int(5)).expect("not zero"));
        let same = allocates!(0, 0; positive.checked_abs()).expect("in range");
        assert_eq!(address(&same.get()), address(&positive.get()));

        // An operator that takes its non-zero integer allocates its result and gives up its share.
        let (taken, other) = (divisor(), divisor());
        allocates!(1, 1; taken | &other);
        let negative = black_box(SharedNonZeroInt::new(shared_int(-5)).expect("not zero"));
        allocates!(1, 1; -negative);
      }

      /// A conversion that fails on its last check builds no integer.
      #[test]
      fn errors_build_nothing() {
        assert!(allocates!(0, 0; "0".parse::<SharedNonZero>()).is_err());
        assert!(allocates!(1, 0; "5".parse::<SharedNonZero>()).is_ok());
        assert!(allocates!(0, 0; SharedNonZero::checked_cast_from(0u64)).is_none());
        assert!(allocates!(1, 0; SharedNonZero::checked_cast_from(5u64)).is_some());
        assert!(allocates!(0, 0; Shared::exact_from_f64(0.5)).is_err());
        assert!(allocates!(1, 0; Shared::exact_from_f64(5.0)).is_ok());
      }

      /// The casts of the cast traits build their target from the words of their source, also
      /// where both are one type: a cast allocates its target, and a source given by value gives up
      /// its share.
      #[test]
      fn casts_build_their_target() {
        let (a, b) = pair();
        assert!(allocates!(1, 1; Shared::checked_cast_from(a)).is_some());
        assert!(allocates!(1, 0; Shared::checked_cast_from(&b)).is_some());
        let other = b.clone();
        assert!(allocates!(1, 0; SharedInt::checked_cast_from(b)).is_some());
        assert_eq!(other.to_string(), "7");
      }

      /// A constructor from digits builds the integer that it returns and nothing for `None`, and
      /// the iterator of the digits allocates nothing.
      #[test]
      fn digits_are_read_into_the_integer_alone() {
        reads_digits!(Shared, 1);
      }

      /// Each form that returns a `Vec` or a `String` allocates what it returns, once, and nothing
      /// else. The forms need the `std` or the `alloc` feature, which a build with `triomphe`
      /// alone does not have.
      #[cfg(any(feature = "std", feature = "alloc"))]
      #[test]
      fn vectors_and_texts_are_allocated_once() {
        writes_vectors_and_text!(Shared, SharedInt, SharedNonZero, SharedNonZeroInt);
      }

      /// `Wrapping` and `Saturating` over a shared pointer allocate their result once, release any
      /// sole-owned operand share, keep shared allocations with other owners untouched, and
      /// allocate nothing before a division or remainder panic.
      #[test]
      fn wrappers_obey_the_shared_allocation_contract() {
        let (a, b) = pair();
        let (wa, wb) = (Wrapping(a), Wrapping(b));
        allocates!(1, 0; &wa + &wb);
        allocates!(1, 0; &wa - &wb);
        allocates!(1, 0; &wa * &wb);
        allocates!(1, 0; &wa / &wb);
        allocates!(1, 0; &wa % &wb);
        allocates!(1, 0; &wa & &wb);
        allocates!(1, 0; -&wa);
        allocates!(1, 0; !&wa);
        allocates!(1, 0; &wa << 7u32);
        allocates!(1 + WORK, WORK; wa.pow(3));

        let (smost, sb) = (Saturating(largest()), Saturating(shared(7)));
        allocates!(1, 0; &smost + &sb);
        allocates!(1, 0; &sb - &smost);
        allocates!(1, 0; &smost * &sb);
        allocates!(1, 0; &smost / &sb);
        allocates!(1, 0; &smost % &sb);

        // Owned operands release their sole share (`(1, 2)` or `(1, 1)`), and keep it when another
        // clone exists.
        let (a1, b1) = pair();
        allocates!(1, 2; Wrapping(a1) + Wrapping(b1));
        let (a2, b2) = pair();
        let keep = black_box(a2.clone());
        allocates!(1, 1; Wrapping(a2) + Wrapping(b2));
        assert_eq!(keep, shared(1_000_000));
        let (a3, b3) = pair();
        let wb3 = Wrapping(b3);
        allocates!(1, 1; Wrapping(a3) + &wb3);
        let (a4, b4) = pair();
        let wa4 = Wrapping(a4);
        allocates!(1, 1; &wa4 + Wrapping(b4));
        let a5 = shared(42);
        allocates!(1, 1; -Wrapping(a5));
        let least = smallest();
        allocates!(1, 1; -Saturating(least));

        // Byte order on shared wrappers: one direction is identity (`0, 0`) and one reverses
        // (`1, 1`), so composing both allocates `(1, 1)`.
        let wb_order = Wrapping(shared(7));
        let round = allocates!(1, 1; Wrapping::from_le(Wrapping::from_be(wb_order)));
        allocates!(1, 0; (round.to_be(), round.to_le()));

        // `Sum` and `Product`.
        let w_items = [Wrapping(shared(3)), Wrapping(shared(5)), Wrapping(shared(7))];
        allocates!(1, 0; w_items.iter().sum::<Wrapping<Shared>>());
        allocates!(1, 0; w_items.iter().product::<Wrapping<Shared>>());
        allocates!(1, 3; w_items.into_iter().sum::<Wrapping<Shared>>());
        let s_items = [Saturating(largest()), Saturating(shared(5)), Saturating(shared(7))];
        allocates!(1, 3; s_items.into_iter().product::<Saturating<Shared>>());
        allocates!(1, 0; std::iter::empty::<Wrapping<Shared>>().sum::<Wrapping<Shared>>());
        allocates!(1, 0; std::iter::empty::<Saturating<Shared>>().product::<Saturating<Shared>>());

        // Zero allocations before panicking.
        let wz = Wrapping(shared(0));
        let sz = Saturating(shared(0));
        assert_panics_without_allocating(|| &wa / &wz);
        assert_panics_without_allocating(|| &wa % &wz);
        assert_panics_without_allocating(|| &smost / &sz);
        assert_panics_without_allocating(|| &smost % &sz);
        let sleast = Saturating(smallest());
        let sm1 = Saturating(shared_int(-1));
        assert_panics_without_allocating(|| &sleast % &sm1);
      }

      /// `FixedBits` over a shared pointer allocates each result once, shares on `clone` and
      /// `clone_from`, releases sole-owned operand shares while leaving other owners untouched,
      /// and allocates nothing on parse/checked failures or before panics.
      #[test]
      fn fixed_bits_obeys_the_shared_allocation_contract() {
        type SharedBits = FixedBits<U256, $pointer<[u64; 4]>>;
        type PartialSharedBits = FixedBits<U12, $pointer<[u64; 1]>>;

        let (raw_a, raw_b) = pair();
        let addr_a = address(&raw_a);
        let a = allocates!(0, 0; SharedBits::from_uint(raw_a));
        assert_eq!(address(a.as_uint()), addr_a);
        let b = allocates!(0, 0; SharedBits::from_uint(raw_b));

        allocates!(1, 0; &a & &b);
        allocates!(1, 0; &a | &b);
        allocates!(1, 0; &a ^ &b);
        allocates!(1, 0; !&a);
        allocates!(1, 0; &a << 7u32);
        allocates!(1, 0; &a >> 7u32);
        allocates!(1, 0; &a << 300u32);
        allocates!(1, 0; &a >> 300u32);
        allocates!(1, 0; a.reverse_bits());
        allocates!(1, 0; a.rotate_left(9));
        allocates!(1, 0; a.swap_bytes());
        allocates!(1, 0; SharedBits::default());

        // `clone`, `set_bit` copy-on-write, and `clone_from`.
        let mut copy = allocates!(0, 0; a.clone());
        assert_eq!(address(copy.as_uint()), address(a.as_uint()));
        allocates!(1, 0; copy.set_bit(100, true));
        assert_ne!(address(copy.as_uint()), address(a.as_uint()));
        assert!(copy.bit(100) && !a.bit(100));
        allocates!(1, 1; copy.set_bit(101, true));
        allocates!(0, 1; copy.clone_from(&b));
        assert_eq!(address(copy.as_uint()), address(b.as_uint()));

        // Owned operands release sole shares (`(1, 2)` or `(1, 1)`) and preserve shared ones.
        let (x1, y1) = (SharedBits::from_uint(shared(15)), SharedBits::from_uint(shared(7)));
        allocates!(1, 2; x1 & y1);
        let (x2, y2) = (SharedBits::from_uint(shared(15)), SharedBits::from_uint(shared(7)));
        let keep = black_box(x2.clone());
        allocates!(1, 1; x2 | y2);
        assert_eq!(keep, SharedBits::from_uint(shared(15)));
        let x3 = SharedBits::from_uint(shared(15));
        allocates!(1, 1; x3 << 5u32);
        let x4 = SharedBits::from_uint(shared(15));
        allocates!(1, 1; x4 >> 300u32);
        let x5 = SharedBits::from_uint(shared(15));
        allocates!(1, 1; !x5);

        // Parse/checked errors and panics allocate nothing.
        assert!(allocates!(0, 0; "dead".parse::<SharedBits>()).is_err());
        assert!(allocates!(0, 0; "0x1000".parse::<PartialSharedBits>()).is_err());
        assert!(allocates!(1, 0; "0x0fff".parse::<PartialSharedBits>()).is_ok());
        assert!(allocates!(0, 0; PartialSharedBits::checked_from_be_bytes([0x1f, 0xff])).is_none());

        #[cfg(any(feature = "std", feature = "alloc"))]
        {
          allocates!(1, 0; a.to_be_bytes_vec());
          allocates!(1, 0; a.to_le_bytes_vec());
        }

        assert_panics_without_allocating(|| {
          let mut t = a.clone();
          t.set_bit(256, true);
        });
        assert_panics_without_allocating(|| a.byte(32));
        assert_panics_without_allocating(|| {
          let mut short = [0u8; 31];
          a.copy_be_bytes_to(&mut short);
        });
        assert_panics_without_allocating(|| {
          let mut short = [0u8; 31];
          a.copy_le_bytes_to(&mut short);
        });
      }
    }
  };
}

#[cfg(any(feature = "std", feature = "alloc"))]
shared_storage!(rc, Rc);
#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
shared_storage!(arc, Arc);
#[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
shared_storage!(triomphe_arc, TriompheArc);

/// The checks that the decimals over every heap storage share, at 256 bits: the operations whose
/// counts do not depend on the pointer.
///
/// A decimal over a heap storage computes in its inline twin, the decimal over `Int<U256, [u64;
/// 4]>`, and builds its storage once, for the value that it returns, after every check: nothing
/// for `None` or an error, and nothing before a panic. Here the decimals differ from the integers
/// above: a decimal stores the twin that it computed and does not compare it with the value that
/// it had, so in a shared storage too a result that equals an operand is a new allocation, and
/// never a share of the operand.
macro_rules! heap_decimal {
  ($pointer:ident) => {
    use std::{
      fmt::{self, Write as _},
      hash::{DefaultHasher, Hash, Hasher},
      num::NonZero,
    };

    use numo::{
      Decimal, DecimalFloat, DecimalOne, FixedDecimal, RoundingMode, Scaled, SignedFixedDecimal,
      typenum::{U8, U10, U18, U58, U60, U320},
    };

    /// A signed decimal of 58 integral and 18 fraction digits over a heap storage of 256 bits.
    type Heap = Decimal<U58, U18, Int<U256, $pointer<[u64; 4]>>>;

    /// A decimal of two integral digits more over a heap storage of 320 bits: a wider target.
    type Wider = Decimal<U60, U18, Int<U320, $pointer<[u64; 5]>>>;

    /// A decimal of 10 integral and 8 fraction digits over the same heap storage as `Heap`.
    type HeapNarrow = Decimal<U10, U8, Int<U256, $pointer<[u64; 4]>>>;

    /// The inline twin of `Heap`.
    type Twin = Decimal<U58, U18, Int<U256, [u64; 4]>>;

    /// An inline decimal too narrow for the largest values of `Heap`.
    type Narrow = Decimal<U10, U8, i64>;

    /// A writer that keeps nothing, so that a format allocates only what the decimal allocates.
    struct Sink;

    impl fmt::Write for Sink {
      fn write_str(&mut self, _: &str) -> fmt::Result {
        Ok(())
      }
    }

    /// The decimal of `text`, with one owner, observed.
    fn heap(text: &str) -> Heap {
      black_box(text.parse().expect("a value of the type"))
    }

    /// Two decimals, a positive and a negative one, each with one owner.
    fn pair() -> (Heap, Heap) {
      (heap("1234.5"), heap("-0.25"))
    }

    /// The largest decimal of the type, observed.
    fn largest() -> Heap {
      black_box(<Heap as FixedDecimal>::max_value())
    }

    /// The `Scaled` over `Heap` of `text`, with one owner, observed.
    fn scaled(text: &str) -> Scaled<Heap> {
      black_box(text.parse().expect("a value of the type"))
    }

    /// Reading a decimal allocates nothing: its twin, its predicates and counts, a comparison, a
    /// hash, a format into a sink, its floats, and the exact product, which is inline.
    #[test]
    fn decimal_reads_allocate_nothing() {
      let (a, b) = pair();
      allocates!(0, 0; a.to_inline());
      allocates!(0, 0; a.is_zero());
      allocates!(0, 0; a.is_positive());
      allocates!(0, 0; b.is_negative());
      allocates!(0, 0; a.is_integer());
      allocates!(0, 0; a.is_multiple_of(&b));
      allocates!(0, 0; a.significant_digits());
      allocates!(0, 0; a.fraction_digits());
      allocates!(0, 0; a.order_of_magnitude());
      allocates!(0, 0; a == b);
      allocates!(0, 0; a.cmp(&b));
      allocates!(0, 0; {
        let mut hasher = DefaultHasher::new();
        a.hash(&mut hasher);
        hasher.finish()
      });
      allocates!(0, 0; write!(Sink, "{a} {b:e} {a:E} {b:?}")).expect("a sink never fails");
      allocates!(0, 0; a.to_f64());
      allocates!(0, 0; a.to_f32());
      allocates!(0, 0; a.exact_mul(&b));
    }

    /// `repr` and `from_repr` in range move the storage, and `from_repr` out of range drops the
    /// storage that it was given: the largest value of the storage, and `10^DIGITS` and
    /// `-10^DIGITS`, the first coefficients beyond the limits of the type.
    #[test]
    fn decimal_storages_move() {
      let (a, _) = pair();
      let repr = allocates!(0, 0; a.repr());
      allocates!(0, 0; Heap::from_repr(repr)).expect("in range");
      let beyond = black_box(<Int<U256, $pointer<[u64; 4]>> as FixedInteger>::max_value());
      assert!(allocates!(0, 1; Heap::from_repr(beyond)).is_none());
      let one = Int::<U256, [u64; 4]>::ONE;
      for coefficient in [Twin::MAX.repr() + one, Twin::MIN.repr() - one] {
        let limbs = coefficient.into_limbs();
        let storage = black_box(<Int<U256, $pointer<[u64; 4]>> as FromLimbs>::from_limbs(limbs));
        assert!(allocates!(0, 1; Heap::from_repr(storage)).is_none());
      }
    }

    /// A constructor allocates the decimal that it returns, and nothing for an error.
    #[test]
    fn decimal_builders_allocate_their_result() {
      allocates!(1, 0; Heap::from_inline(Twin::ZERO));
      allocates!(1, 0; <Heap as FixedDecimal>::zero());
      allocates!(1, 0; <Heap as FixedDecimal>::max_value());
      allocates!(1, 0; <Heap as FixedDecimal>::min_value());
      allocates!(1, 0; <Heap as DecimalOne>::one());
      allocates!(1, 0; Heap::default());
      allocates!(1, 0; "1234.5".parse::<Heap>()).expect("a value of the type");
      assert!(allocates!(0, 0; "12x".parse::<Heap>()).is_err());
      let mode = RoundingMode::HalfEven;
      allocates!(1, 0; Heap::round_from_f64(1.5, mode)).expect("in range");
      allocates!(1, 0; Heap::round_from_f32(1.5, mode)).expect("in range");
      allocates!(1, 0; Heap::from_f64_shortest(1.5, mode)).expect("in range");
      allocates!(1, 0; Heap::from_f32_shortest(1.5, mode)).expect("in range");
      // The trait's readings of the shortest text, beside the inherent ones of every storage.
      allocates!(1, 0; <Heap as DecimalFloat>::from_f64_shortest(1.5, mode)).expect("in range");
      allocates!(1, 0; <Heap as DecimalFloat>::from_f32_shortest(1.5, mode)).expect("in range");
      assert!(allocates!(0, 0; Heap::round_from_f64(f64::NAN, mode)).is_err());
      assert!(allocates!(0, 0; Heap::round_from_f32(f32::INFINITY, mode)).is_err());
      // A finite value above the range: the twin reads it, and refuses it.
      assert!(allocates!(0, 0; Heap::round_from_f64(1e300, mode)).is_err());
      assert!(allocates!(0, 0; Heap::from_f64_shortest(1e300, mode)).is_err());
      assert!(allocates!(0, 0; <Heap as DecimalFloat>::from_f64_shortest(1e300, mode)).is_err());
      // Every finite `f32` is below `10^39`, which 58 integral digits hold: only a value that is not
      // finite fails here, and a finite one above the ten integral digits of `HeapNarrow`.
      assert!(allocates!(0, 0; Heap::from_f32_shortest(f32::NEG_INFINITY, mode)).is_err());
      assert!(allocates!(0, 0; HeapNarrow::round_from_f32(1e38, mode)).is_err());
      assert!(allocates!(0, 0; HeapNarrow::from_f32_shortest(1e38, mode)).is_err());
      assert!(
        allocates!(0, 0; <HeapNarrow as DecimalFloat>::from_f32_shortest(1e38, mode)).is_err()
      );
    }

    /// `Deserialize` allocates the decimal, here with a deserializer that lends the string, and
    /// `Serialize` nothing, with a serializer whose `collect_str` does not allocate: the text of
    /// a `Scaled` whose scale is above its fraction digits goes through `collect_str`.
    #[cfg(feature = "serde")]
    #[test]
    fn decimal_serde_allocates_the_value_that_it_reads() {
      allocates!(1, 0; serde_json::from_str::<Heap>("\"1234.5\"")).expect("a value of the type");
      let (a, _) = pair();
      let mut buffer = [0u8; 512];
      allocates!(0, 0; postcard::to_slice(&a, &mut buffer).map(|bytes| bytes.len()))
        .expect("the buffer holds the text");
      let below = Scaled::new(a, 3);
      allocates!(0, 0; postcard::to_slice(&below, &mut buffer).map(|bytes| bytes.len()))
        .expect("the buffer holds the text");
      let above = Scaled::new(heap("1.5"), 30);
      allocates!(0, 0; postcard::to_slice(&above, &mut buffer).map(|bytes| bytes.len()))
        .expect("the buffer holds the text");
    }

    /// A generated decimal is one allocation.
    #[cfg(feature = "arbitrary")]
    #[test]
    fn decimal_generation_allocates_the_value() {
      let bytes = [0x5a; 64];
      allocates!(1, 0; <Heap as arbitrary::Arbitrary>::arbitrary(
        &mut arbitrary::Unstructured::new(&bytes)
      ))
      .expect("enough bytes");
    }

    /// A checked or fallible method allocates the decimal that it returns, and nothing for `None`
    /// or an error.
    #[test]
    fn decimal_fallible_methods_allocate_their_result() {
      let (a, b) = pair();
      let big = largest();
      let zero = heap("0");
      let mode = RoundingMode::HalfEven;
      allocates!(1, 0; a.checked_add(&b)).expect("in range");
      allocates!(1, 0; a.checked_sub(&b)).expect("in range");
      allocates!(1, 0; a.checked_rem(&b)).expect("not zero");
      assert!(allocates!(0, 0; big.checked_add(&a)).is_none());
      assert!(allocates!(0, 0; big.checked_sub(&b)).is_none());
      assert!(allocates!(0, 0; a.checked_rem(&zero)).is_none());
      let step = heap("0.5");
      allocates!(1, 0; a.quantize(&step, mode)).expect("in range");
      assert!(allocates!(0, 0; big.quantize(&step, RoundingMode::Up)).is_err());
      allocates!(1, 0; a.floor()).expect("in range");
      allocates!(1, 0; a.ceil()).expect("in range");
      assert!(allocates!(0, 0; big.ceil()).is_err());
      let digits = NonZero::new(3).expect("not zero");
      allocates!(1, 0; a.round_significant(digits, mode)).expect("in range");
      let one = NonZero::new(1).expect("not zero");
      assert!(allocates!(0, 0; big.round_significant(one, RoundingMode::Up)).is_err());
    }

    /// An infallible method allocates the decimal that it returns, also where its value is that of
    /// the operand.
    #[test]
    fn decimal_methods_allocate_their_result() {
      let (a, b) = pair();
      let big = largest();
      let whole = heap("12");
      let positive = heap("5");
      allocates!(1, 0; a.saturating_add(&b));
      allocates!(1, 0; big.saturating_add(&a));
      allocates!(1, 0; a.saturating_sub(&b));
      allocates!(1, 0; a.trunc());
      allocates!(1, 0; whole.trunc());
      allocates!(1, 0; a.fract());
      allocates!(1, 0; SignedFixedDecimal::neg(&a));
      allocates!(1, 0; SignedFixedDecimal::abs(&b));
      allocates!(1, 0; SignedFixedDecimal::abs(&positive));
      allocates!(1, 0; &a + &b);
      allocates!(1, 0; &a - &b);
    }

    /// A change of type allocates the target where it is a heap decimal, and frees the source
    /// that it takes where that is one.
    #[test]
    fn decimal_changes_of_type_allocate_the_target() {
      let mode = RoundingMode::HalfEven;
      let (a, _) = pair();
      let _: Wider = allocates!(1, 1; a.widen());
      let (a, _) = pair();
      let _: Wider = allocates!(1, 1; a.try_convert()).expect("fits");
      let (a, _) = pair();
      let _: Wider = allocates!(1, 1; a.round_to(mode)).expect("fits");
      let big = largest();
      let failed: Result<HeapNarrow, _> = allocates!(0, 1; big.try_convert());
      assert!(failed.is_err());
      let big = largest();
      let failed: Result<HeapNarrow, _> = allocates!(0, 1; big.round_to(mode));
      assert!(failed.is_err());
      let (a, _) = pair();
      let _: Narrow = allocates!(0, 1; a.try_convert()).expect("fits");
      let (a, _) = pair();
      let _: Narrow = allocates!(0, 1; a.round_to(mode)).expect("fits");
      let inline: Narrow = black_box("1234.5".parse().expect("a value of the type"));
      let _: Heap = allocates!(1, 0; inline.widen());
      let _: Heap = allocates!(1, 0; inline.try_convert()).expect("fits");
    }

    /// `div_round` allocates the quotient where it is a heap decimal, and nothing for an error or
    /// for an inline quotient.
    #[test]
    fn decimal_quotients_allocate_their_result() {
      let mode = RoundingMode::HalfEven;
      let (a, b) = pair();
      let zero = heap("0");
      allocates!(1, 0; a.div_round::<U58, U18, Int<U256, $pointer<[u64; 4]>>, _, _, _>(&b, mode))
        .expect("in range");
      assert!(
        allocates!(0, 0; a.div_round::<U58, U18, Int<U256, $pointer<[u64; 4]>>, _, _, _>(&zero, mode))
          .is_err()
      );
      allocates!(0, 0; a.div_round::<U58, U18, Int<U256, [u64; 4]>, _, _, _>(&b, mode))
        .expect("in range");
      // The quotient of the largest value by -0.25 is beyond the ten integral digits of
      // `HeapNarrow`: it is computed, and refused.
      let big = largest();
      let failed: Result<HeapNarrow, _> = allocates!(0, 0; big.div_round(&b, mode));
      assert!(failed.is_err());
    }

    /// A `Scaled` over a heap decimal allocates as its decimal, but for its sums of values, which
    /// fold in the inline twin and free every value.
    #[test]
    fn scaled_heap_decimals_allocate_as_their_decimal() {
      let s = scaled("1234.50");
      let t = scaled("-0.250");
      allocates!(1, 0; "1234.50".parse::<Scaled<Heap>>()).expect("a value of the type");
      allocates!(1, 0; s.checked_add(&t)).expect("in range");
      allocates!(1, 0; &s + &t);
      let values = [scaled("1"), scaled("2.0"), scaled("3.00")];
      allocates!(1, 3; values.into_iter().sum::<Scaled<Heap>>());
      allocates!(1, 0; [&s, &t, &s].into_iter().sum::<Scaled<Heap>>());
    }
  };
}

/// The decimals over a `Box`, which holds its coefficient in place: an operator, a sum or an
/// assignment that takes its decimal by value stores the result in that allocation.
#[cfg(any(feature = "std", feature = "alloc"))]
mod boxed_decimal {
  use super::*;

  heap_decimal!(Box);

  /// An operator with an owned operand stores its result in the allocation of that operand, the
  /// left one of two, and frees the other operand that it owns.
  #[test]
  fn decimal_operators_with_an_owned_operand_reuse_its_allocation() {
    let (a, b) = pair();
    allocates!(0, 1; a + b);
    let (a, b) = pair();
    allocates!(0, 1; a - b);
    let (a, b) = pair();
    allocates!(0, 0; a + &b);
    let (a, b) = pair();
    allocates!(0, 0; a - &b);
    let (a, b) = pair();
    allocates!(0, 0; &a + b);
    let (a, b) = pair();
    allocates!(0, 0; &a - b);
    let (a, _) = pair();
    allocates!(0, 0; -a);
    let (mut a, b) = pair();
    allocates!(0, 1; a += b);
    let (mut a, b) = pair();
    allocates!(0, 0; a += &b);
    let (mut a, b) = pair();
    allocates!(0, 1; a -= b);
    let (mut a, b) = pair();
    allocates!(0, 0; a -= &b);
  }

  /// A sum of values stores the total in the first value and frees the others; a sum of
  /// references, or of nothing, allocates the total.
  #[test]
  fn decimal_sums_reuse_the_first_value() {
    let values = [heap("1"), heap("2"), heap("3")];
    allocates!(0, 2; values.into_iter().sum::<Heap>());
    let one = [heap("1")];
    allocates!(0, 0; one.into_iter().sum::<Heap>());
    allocates!(1, 0; std::iter::empty::<Heap>().sum::<Heap>());
    let (a, b) = pair();
    allocates!(1, 0; [&a, &b, &a].into_iter().sum::<Heap>());
    allocates!(1, 0; std::iter::empty::<&Heap>().sum::<Heap>());
  }

  /// A clone allocates its value; `clone_from` writes into the allocation that it has.
  #[test]
  fn decimal_clones_copy_the_value() {
    let (a, mut b) = pair();
    allocates!(1, 0; a.clone());
    allocates!(0, 0; b.clone_from(&a));
    let s = scaled("1.50");
    allocates!(1, 0; s.clone());
    let mut t = scaled("2.5");
    allocates!(0, 0; t.clone_from(&s));
  }

  /// A `Scaled` over a boxed decimal stores as its decimal: its operator with owned operands
  /// keeps the left allocation, one with an owned operand keeps the allocation of that operand,
  /// and its assignment by reference writes in place.
  #[test]
  fn scaled_boxed_decimals_store_in_place() {
    let s = scaled("1234.50");
    let t = scaled("-0.250");
    allocates!(0, 1; s + t);
    let s = scaled("1234.50");
    let t = scaled("-0.250");
    allocates!(0, 0; s + &t);
    let s = scaled("1234.50");
    let t = scaled("-0.250");
    allocates!(0, 0; &s + t);
    let mut s = scaled("1234.50");
    let t = scaled("-0.250");
    allocates!(0, 0; s += &t);
  }
}

/// The checks of the decimals over the shared pointer `$pointer`, in the module `$module`. A shared
/// pointer never writes the coefficient that it holds: every result is a new allocation, the
/// operands that an operation takes give up their shares, which frees an allocation where the
/// decimal was its only owner, and a clone shares.
macro_rules! shared_decimal {
  ($module:ident, $pointer:ident) => {
    mod $module {
      use super::*;

      heap_decimal!($pointer);

      /// An operator with an owned operand allocates its result and gives up the shares of the
      /// operands that it takes; with a second owner of an operand, that allocation stays.
      #[test]
      fn decimal_operators_with_an_owned_operand_allocate_their_result() {
        let (a, b) = pair();
        allocates!(1, 2; a + b);
        let (a, b) = pair();
        allocates!(1, 2; a - b);
        let (a, b) = pair();
        allocates!(1, 1; a + &b);
        let (a, b) = pair();
        allocates!(1, 1; a - &b);
        let (a, b) = pair();
        allocates!(1, 1; &a + b);
        let (a, b) = pair();
        allocates!(1, 1; &a - b);
        let (a, _) = pair();
        allocates!(1, 1; -a);
        let (a, b) = pair();
        let _owner = black_box(a.clone());
        allocates!(1, 1; a + b);
      }

      /// A sum allocates its total and gives up the shares of the values that it takes.
      #[test]
      fn decimal_sums_allocate_their_total() {
        let values = [heap("1"), heap("2"), heap("3")];
        allocates!(1, 3; values.into_iter().sum::<Heap>());
        let one = [heap("1")];
        allocates!(1, 1; one.into_iter().sum::<Heap>());
        allocates!(1, 0; std::iter::empty::<Heap>().sum::<Heap>());
        let (a, b) = pair();
        allocates!(1, 0; [&a, &b, &a].into_iter().sum::<Heap>());
        allocates!(1, 0; std::iter::empty::<&Heap>().sum::<Heap>());
      }

      /// A clone shares the allocation; `clone_from` gives up the share that it had.
      #[test]
      fn decimal_clones_share_the_value() {
        let (a, mut b) = pair();
        allocates!(0, 0; a.clone());
        allocates!(0, 1; b.clone_from(&a));
        let s = scaled("1.50");
        allocates!(0, 0; s.clone());
        let mut t = scaled("2.5");
        allocates!(0, 1; t.clone_from(&s));
      }

      /// A `Scaled` over a shared decimal allocates as its decimal: its result is a new allocation,
      /// and the operands that it takes give up their shares.
      #[test]
      fn scaled_shared_decimals_allocate_their_result() {
        let s = scaled("1234.50");
        let t = scaled("-0.250");
        allocates!(1, 2; s + t);
        let s = scaled("1234.50");
        let t = scaled("-0.250");
        allocates!(1, 1; s + &t);
        let s = scaled("1234.50");
        let t = scaled("-0.250");
        allocates!(1, 1; &s + t);
      }
    }
  };
}

#[cfg(any(feature = "std", feature = "alloc"))]
shared_decimal!(rc_decimal, Rc);
#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
shared_decimal!(arc_decimal, Arc);
#[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
shared_decimal!(triomphe_arc_decimal, TriompheArc);

/// `WORK_STACK` matches `--cfg numo_work_stack` and the target default.
#[test]
fn work_stack_matches_cfg() {
  let default = if cfg!(any(target_os = "none", target_os = "espidf")) {
    1024
  } else {
    usize::try_from(65_536u32).unwrap_or(usize::MAX)
  };
  let expected = if cfg!(numo_work_stack = "0") {
    0
  } else if cfg!(numo_work_stack = "256") {
    256
  } else if cfg!(numo_work_stack = "512") {
    512
  } else if cfg!(numo_work_stack = "1k") {
    1024
  } else if cfg!(numo_work_stack = "2k") {
    2048
  } else if cfg!(numo_work_stack = "4k") {
    4096
  } else if cfg!(numo_work_stack = "8k") {
    8192
  } else if cfg!(numo_work_stack = "16k") {
    16_384
  } else if cfg!(numo_work_stack = "32k") {
    32_768
  } else if cfg!(numo_work_stack = "64k") {
    usize::try_from(65_536u32).unwrap_or(usize::MAX)
  } else if cfg!(numo_work_stack = "128k") {
    usize::try_from(131_072u32).unwrap_or(usize::MAX)
  } else if cfg!(numo_work_stack = "256k") {
    usize::try_from(262_144u32).unwrap_or(usize::MAX)
  } else if cfg!(numo_work_stack = "max") {
    usize::MAX
  } else {
    default
  };
  assert_eq!(black_box(numo::WORK_STACK), expected);
}

/// Working-space allocation contract checks on `Box` storages (including storage-direct and
/// cross-width calls) and inline twin comparisons under `small-stack`.
#[cfg(any(feature = "std", feature = "alloc"))]
mod working_space {
  use numo::{
    OverflowingOps,
    typenum::{U2048, U4096, U65536},
  };

  use super::*;

  type Boxed256 = Uint<U256, Box<[u64; 4]>>;
  type Boxed256Int = Int<U256, Box<[u64; 4]>>;
  type Boxed4096 = Uint<U4096, Box<[u64; 64]>>;
  type Boxed65536 = Uint<U65536, Box<[u64; 1024]>>;
  type Boxed4096Int = Int<U4096, Box<[u64; 64]>>;
  type Boxed4096NonZero = NonZeroUint<U4096, Box<[u64; 64]>>;
  type Inline256Int = Int<U256, [u64; 4]>;
  type Inline2048 = Uint<U2048, [u64; 32]>;
  type Inline4096 = Uint<U4096, [u64; 64]>;

  const INLINE_WORK: usize = if cfg!(feature = "small-stack") {
    WORK
  } else {
    0
  };

  /// Returns an observed 256-bit boxed integer from `limbs`.
  fn boxed256(limbs: [u64; 4]) -> Boxed256 {
    black_box(Boxed256::from_limbs(limbs))
  }

  /// Builds a 64-limb array whose significant length is `len` (`1 <= len <= 64`) with low limb
  /// `low` and top limb `1`.
  fn limbs_at(len: usize, low: u64) -> [u64; 64] {
    let mut limbs = [0; 64];
    limbs[0] = low;
    limbs[len - 1] = 1;
    limbs
  }

  /// Returns an observed 4096-bit boxed integer with `len` significant limbs.
  fn boxed4096(len: usize, low: u64) -> Boxed4096 {
    black_box(Boxed4096::from_limbs(limbs_at(len, low)))
  }

  /// Products and powers on `Box`: short operands allocate no working space, while wide Karatsuba
  /// products, powers, `Product` folds, and storage-direct trait methods allocate one block under
  /// `numo_work_stack = "0"`.
  #[test]
  fn boxed_multiplication_working_space() {
    let (a256, b256) = (boxed256([1_000_000, 0, 0, 0]), boxed256([7, 0, 0, 0]));
    allocates!(1, 0; &a256 * &b256);

    let a32 = boxed4096(32, 3);
    let b32 = boxed4096(32, 5);
    allocates!(1 + WORK, WORK; &a32 * &b32);

    let (owned_a, owned_b) = (black_box(a32.clone()), black_box(b32.clone()));
    allocates!(WORK, 1 + WORK; owned_a * owned_b);
    let owned_a = black_box(a32.clone());
    allocates!(WORK, WORK; owned_a * &b32);
    let mut mut_a = black_box(a32.clone());
    allocates!(WORK, WORK; mut_a *= &b32);

    let items = [black_box(a32.clone()), black_box(b32.clone())];
    allocates!(1 + WORK, WORK; items.iter().product::<Boxed4096>());
    allocates!(WORK, 1 + WORK; items.into_iter().product::<Boxed4096>());

    allocates!(1 + WORK, WORK; OverflowingOps::overflowing_mul(&a32, &b32));
    allocates!(1 + WORK, WORK; a32.pow(2));
    allocates!(1 + WORK, WORK; OverflowingOps::overflowing_pow(&a32, 2));
    let one4096 = black_box(Boxed4096::from(1u64));
    allocates!(1, 0; one4096.pow(5));

    let sa = black_box(-Boxed4096Int::from_limbs(limbs_at(32, 3)));
    let sb = black_box(Boxed4096Int::from_limbs(limbs_at(32, 5)));
    let szero = black_box(<Boxed4096Int as FixedInteger>::zero());
    allocates!(2 + WORK, WORK; sa.carrying_mul(&sb, &szero));
    allocates!(2 + WORK, WORK; sa.carrying_mul_add(&sb, &szero, &sb));
  }

  /// Divisions, remainders, non-zero divisors, and `is_multiple_of` on `Box`: one-limb divisors,
  /// shorter dividends, and zero divisors allocate no working space, while multi-limb divisors
  /// allocate one block under `numo_work_stack = "0"`.
  #[test]
  fn boxed_division_working_space() {
    let div_a = boxed256([5, 0, 0, 1]);
    let div_b = boxed256([3, 1, 0, 0]);
    let one_limb = boxed256([7, 0, 0, 0]);
    let zero256 = black_box(<Boxed256 as FixedInteger>::zero());

    allocates!(1 + WORK, WORK; &div_a / &div_b);
    allocates!(1 + WORK, WORK; &div_a % &div_b);
    allocates!(1, 0; &div_a / &one_limb);
    allocates!(1, 0; &div_b / &div_a);

    let (owned_a, owned_b) = (black_box(div_a.clone()), black_box(div_b.clone()));
    allocates!(WORK, 1 + WORK; owned_a / owned_b);
    let owned_a = black_box(div_a.clone());
    allocates!(WORK, WORK; owned_a / &div_b);
    let mut mut_a = black_box(div_a.clone());
    allocates!(WORK, WORK; mut_a /= &div_b);
    assert!(allocates!(0, 0; div_a.checked_div(&zero256)).is_none());

    let div_a4096 = boxed4096(4, 5);
    let div_b4096 = boxed4096(2, 3);
    let nz4096 = black_box(Boxed4096NonZero::new(div_b4096.clone()).expect("not zero"));
    allocates!(1 + WORK, WORK; &div_a4096 / &nz4096);
    allocates!(1 + WORK, WORK; &div_a4096 % &nz4096);
    allocates!(WORK, WORK; UnsignedMath::is_multiple_of(&div_a4096, &div_b4096));
  }

  /// Mixed-width and equal-width `widening_mul` on `Box` operands delegates working space to the
  /// heap regardless of whether the boxed storage is the left or right operand, while returning an
  /// inline result.
  #[test]
  fn mixed_width_widening_mul_working_space() {
    let a4096 = boxed4096(32, 3);
    let b4096 = boxed4096(32, 5);
    allocates!(WORK, WORK; a4096.widening_mul(&b4096));

    let inline2048 = black_box(Inline2048::from_limbs([3u64; 32]));
    allocates!(WORK, WORK; a4096.widening_mul(&inline2048));
    allocates!(WORK, WORK; inline2048.widening_mul(&a4096));

    let sa4096 = black_box(-Boxed4096Int::from_limbs(limbs_at(32, 3)));
    let sb4096 = black_box(Boxed4096Int::from_limbs(limbs_at(32, 5)));
    allocates!(WORK, WORK; sa4096.widening_mul(&sb4096));
  }

  /// `gcd`, `lcm`, `checked_lcm` and `extended_gcd` on `Box`: zero operands and operands of at
  /// most 128 bits allocate no working space, while operands above 128 bits allocate one block
  /// under `numo_work_stack = "0"`, freed before returning `Some`, `None`, or the Bézout triple.
  #[test]
  fn boxed_gcd_working_space() {
    let zero256 = black_box(<Boxed256 as FixedInteger>::zero());
    let short_a = boxed256([1_000_000, 1, 0, 0]);
    let short_b = boxed256([7, 1, 0, 0]);
    allocates!(1, 0; short_a.gcd(&short_b));
    allocates!(3, 0; short_a.extended_gcd(&short_b));

    let wide_a = boxed256([0, 0, 6, 0]);
    let wide_b = boxed256([0, 0, 10, 0]);
    allocates!(1, 0; wide_a.gcd(&zero256));
    allocates!(1, 0; zero256.gcd(&wide_a));
    allocates!(1 + WORK, WORK; wide_a.gcd(&wide_b));
    allocates!(1 + WORK, WORK; wide_a.lcm(&wide_b));
    assert!(allocates!(1 + WORK, WORK; wide_a.checked_lcm(&wide_b)).is_some());
    allocates!(3 + WORK, WORK; wide_a.extended_gcd(&wide_b));

    let over_a = boxed256([3, 0, 0, 1]);
    let over_b = boxed256([5, 0, 0, 1]);
    assert!(allocates!(WORK, WORK; over_a.checked_lcm(&over_b)).is_none());

    let sa = black_box(-Boxed4096Int::from_limbs(limbs_at(32, 3)));
    let sb = black_box(Boxed4096Int::from_limbs(limbs_at(32, 5)));
    allocates!(1 + WORK, WORK; sa.gcd(&sb));
    allocates!(1 + WORK, WORK; sa.lcm(&sb));
    assert!(allocates!(1 + WORK, WORK; sa.checked_lcm(&sb)).is_some());
    allocates!(3 + WORK, WORK; sa.extended_gcd(&sb));
  }

  /// `inv_ring`, `mul_redc`, `checked_mul_redc`, `square_redc` and `checked_square_redc` on `Box`:
  /// even inputs, wrong `inv`, zero operands and 256-bit CIOS allocate no working space, while odd
  /// multi-limb `inv_ring`, `square_redc` and 4096-bit `mul_redc` allocate one block under
  /// `numo_work_stack = "0"`.
  #[test]
  fn boxed_montgomery_working_space() {
    let zero256 = black_box(<Boxed256 as FixedInteger>::zero());
    let even256 = boxed256([1_000_000, 0, 0, 0]);
    let rhs256 = boxed256([7, 1, 0, 0]);
    let odd256 = black_box(<Boxed256 as FixedInteger>::max_value());
    assert!(allocates!(1 + WORK, WORK; odd256.inv_ring()).is_some());
    assert!(allocates!(0, 0; even256.inv_ring()).is_none());
    assert!(allocates!(0, 0; zero256.inv_ring()).is_none());
    allocates!(1, 0; even256.mul_redc(&rhs256, &odd256, 1));
    allocates!(1 + WORK, WORK; even256.square_redc(&odd256, 1));
    allocates!(1, 0; zero256.square_redc(&odd256, 1));
    assert!(allocates!(1, 0; even256.checked_mul_redc(&rhs256, &odd256, 1)).is_some());
    assert!(allocates!(1 + WORK, WORK; even256.checked_square_redc(&odd256, 1)).is_some());
    assert!(allocates!(0, 0; even256.checked_mul_redc(&rhs256, &even256, 1)).is_none());
    assert!(allocates!(0, 0; even256.checked_mul_redc(&rhs256, &odd256, 3)).is_none());
    assert!(allocates!(0, 0; even256.checked_square_redc(&even256, 1)).is_none());
    assert!(allocates!(0, 0; even256.checked_square_redc(&odd256, 3)).is_none());

    let zero4096 = black_box(<Boxed4096 as FixedInteger>::zero());
    let a4096 = boxed4096(32, 3);
    let b4096 = boxed4096(32, 5);
    let even4096 = boxed4096(32, 2);
    let odd4096 = black_box(<Boxed4096 as FixedInteger>::max_value());
    assert!(allocates!(1 + WORK, WORK; odd4096.inv_ring()).is_some());
    assert!(allocates!(0, 0; even4096.inv_ring()).is_none());
    allocates!(1 + WORK, WORK; a4096.mul_redc(&b4096, &odd4096, 1));
    allocates!(1, 0; zero4096.mul_redc(&b4096, &odd4096, 1));
    allocates!(1 + WORK, WORK; a4096.square_redc(&odd4096, 1));
    assert!(allocates!(1 + WORK, WORK; a4096.checked_mul_redc(&b4096, &odd4096, 1)).is_some());
    assert!(allocates!(0, 0; a4096.checked_mul_redc(&b4096, &even4096, 1)).is_none());
    assert!(allocates!(0, 0; a4096.checked_mul_redc(&b4096, &odd4096, 3)).is_none());
    assert!(allocates!(0, 0; a4096.checked_square_redc(&odd4096, 3)).is_none());
  }

  /// `ModularOps` on `Box`: zero-modulus checked forms allocate nothing; operands below the
  /// modulus in `add_mod`, `sub_mod` and `neg_mod`, and one-limb or shorter `reduce_mod`, allocate
  /// only the result; multi-limb reductions, `mul_mod`, `pow_mod` (`exp >= 3` bits) and `inv_mod`
  /// above 128 bits allocate one working-space block under `numo_work_stack = "0"`, and 65536-bit
  /// `pow_mod` allocates one working-space block even under the default stack limit.
  #[test]
  fn boxed_modular_working_space() {
    let zero256 = black_box(<Boxed256 as FixedInteger>::zero());
    let small_a = boxed256([1_000_000, 0, 0, 0]);
    let one_limb = boxed256([7, 0, 0, 0]);
    let div_a = boxed256([5, 0, 0, 1]);
    let div_b = boxed256([3, 1, 0, 0]);
    let coprime = boxed256([5, 0, 2, 0]);
    let no_inv = boxed256([3, 0, 6, 0]);
    let mod_odd = boxed256([3, 0, 12, 0]);
    let most256 = black_box(<Boxed256 as FixedInteger>::max_value());

    assert!(allocates!(0, 0; div_a.checked_reduce_mod(&zero256)).is_none());
    assert!(allocates!(0, 0; div_a.checked_add_mod(&div_b, &zero256)).is_none());
    assert!(allocates!(0, 0; div_a.checked_sub_mod(&div_b, &zero256)).is_none());
    assert!(allocates!(0, 0; div_a.checked_neg_mod(&zero256)).is_none());
    assert!(allocates!(0, 0; div_a.checked_mul_mod(&div_b, &zero256)).is_none());
    assert!(allocates!(0, 0; div_a.checked_pow_mod(&one_limb, &zero256)).is_none());
    assert!(allocates!(0, 0; div_a.checked_inv_mod(&zero256)).is_none());

    allocates!(1 + WORK, WORK; div_a.reduce_mod(&div_b));
    allocates!(1, 0; div_a.reduce_mod(&one_limb));
    allocates!(1, 0; div_b.reduce_mod(&div_a));

    allocates!(1, 0; small_a.add_mod(&one_limb, &most256));
    allocates!(1, 0; small_a.sub_mod(&one_limb, &most256));
    allocates!(1, 0; one_limb.sub_mod(&small_a, &most256));
    allocates!(1, 0; small_a.neg_mod(&most256));

    allocates!(1 + WORK, WORK; div_a.add_mod(&one_limb, &div_b));
    allocates!(1 + WORK, WORK; one_limb.add_mod(&div_a, &div_b));
    allocates!(1 + WORK, WORK; div_a.sub_mod(&one_limb, &div_b));
    allocates!(1 + WORK, WORK; one_limb.sub_mod(&div_a, &div_b));
    allocates!(1 + WORK, WORK; div_a.neg_mod(&div_b));

    allocates!(1 + WORK, WORK; div_a.mul_mod(&div_b, &mod_odd));
    allocates!(1 + WORK, WORK; div_a.pow_mod(&one_limb, &mod_odd));
    assert!(allocates!(1 + WORK, WORK; coprime.inv_mod(&mod_odd)).is_some());
    assert!(allocates!(1 + WORK, WORK; coprime.checked_inv_mod(&mod_odd)).is_some());
    assert!(allocates!(WORK, WORK; no_inv.inv_mod(&mod_odd)).is_none());
    assert!(allocates!(WORK, WORK; no_inv.checked_inv_mod(&mod_odd)).is_none());

    let szero256 = black_box(<Boxed256Int as FixedInteger>::zero());
    let ssmall_a = black_box(Boxed256Int::from(-1_000_000i64));
    let sone_limb = black_box(Boxed256Int::from(7i64));
    let sexp_neg = black_box(Boxed256Int::from(-5i64));
    let sexp_m1 = black_box(Boxed256Int::from(-1i64));
    let sdiv_a = black_box(-Boxed256Int::from_limbs([5, 0, 0, 1]));
    let sdiv_b = black_box(-Boxed256Int::from_limbs([3, 1, 0, 0]));
    let scoprime = black_box(-Boxed256Int::from_limbs([5, 0, 2, 0]));
    let sno_inv = black_box(-Boxed256Int::from_limbs([3, 0, 6, 0]));
    let smod_odd = black_box(-Boxed256Int::from_limbs([3, 0, 12, 0]));
    let sleast256 = black_box(<Boxed256Int as FixedInteger>::min_value());

    assert!(allocates!(0, 0; sdiv_a.checked_reduce_mod(&szero256)).is_none());
    assert!(allocates!(0, 0; sdiv_a.checked_add_mod(&sdiv_b, &szero256)).is_none());
    assert!(allocates!(0, 0; sdiv_a.checked_sub_mod(&sdiv_b, &szero256)).is_none());
    assert!(allocates!(0, 0; sdiv_a.checked_neg_mod(&szero256)).is_none());
    assert!(allocates!(0, 0; sdiv_a.checked_mul_mod(&sdiv_b, &szero256)).is_none());
    assert!(allocates!(0, 0; sdiv_a.checked_pow_mod(&sexp_neg, &szero256)).is_none());
    assert!(allocates!(0, 0; sdiv_a.checked_inv_mod(&szero256)).is_none());

    allocates!(1 + WORK, WORK; sdiv_a.reduce_mod(&sdiv_b));
    allocates!(1 + WORK, WORK; sleast256.reduce_mod(&sdiv_b));
    allocates!(1, 0; sdiv_a.reduce_mod(&sone_limb));
    allocates!(1, 0; sdiv_b.reduce_mod(&sdiv_a));

    allocates!(1, 0; ssmall_a.add_mod(&sone_limb, &sleast256));
    allocates!(1, 0; ssmall_a.sub_mod(&sone_limb, &sleast256));
    allocates!(1, 0; ssmall_a.neg_mod(&sleast256));

    allocates!(1 + WORK, WORK; sdiv_a.add_mod(&sone_limb, &sdiv_b));
    allocates!(1 + WORK, WORK; sone_limb.add_mod(&sdiv_a, &sdiv_b));
    allocates!(1 + WORK, WORK; sdiv_a.sub_mod(&sone_limb, &sdiv_b));
    allocates!(1 + WORK, WORK; sone_limb.sub_mod(&sdiv_a, &sdiv_b));
    allocates!(1 + WORK, WORK; sdiv_a.neg_mod(&sdiv_b));
    allocates!(1 + WORK, WORK; sleast256.neg_mod(&sdiv_b));

    allocates!(1, 0; sdiv_a.mul_mod(&sdiv_b, &sone_limb));
    allocates!(1 + WORK, WORK; sdiv_a.mul_mod(&sdiv_b, &smod_odd));
    allocates!(1 + WORK, WORK; scoprime.pow_mod(&sone_limb, &smod_odd));
    allocates!(1 + WORK, WORK; scoprime.pow_mod(&sexp_neg, &smod_odd));
    assert!(allocates!(1 + WORK, WORK; scoprime.checked_pow_mod(&sexp_neg, &smod_odd)).is_some());
    assert!(allocates!(WORK, WORK; sno_inv.checked_pow_mod(&sexp_neg, &smod_odd)).is_none());
    assert!(allocates!(WORK, WORK; sno_inv.checked_pow_mod(&sexp_m1, &smod_odd)).is_none());
    assert!(allocates!(1 + WORK, WORK; scoprime.inv_mod(&smod_odd)).is_some());
    assert!(allocates!(1 + WORK, WORK; scoprime.checked_inv_mod(&smod_odd)).is_some());
    assert!(allocates!(WORK, WORK; sno_inv.inv_mod(&smod_odd)).is_none());
    assert!(allocates!(WORK, WORK; sno_inv.checked_inv_mod(&smod_odd)).is_none());

    let boxed65536 = |low: u64, second: u64, top: u64| -> Boxed65536 {
      let limbs: Box<[u64]> = (0..1024)
        .map(|i| match i {
          0 => low,
          1 => second,
          1023 => top,
          _ => 0,
        })
        .collect();
      let array: Box<[u64; 1024]> = limbs.try_into().expect("1024 limbs");
      black_box(Boxed65536::from(array))
    };

    let limit48k = usize::try_from(49_152u32).unwrap_or(usize::MAX);
    let limit64k = usize::try_from(65_536u32).unwrap_or(usize::MAX);
    if !cfg!(miri)
      && !cfg!(debug_assertions)
      && numo::WORK_STACK < usize::MAX
      && numo::WORK_STACK <= limit64k
    {
      let base65536 = boxed65536(0x1234_5678_9abc_def1, 0, 0x7fff_ffff_ffff_ffff);
      let exp65536 = boxed65536(0xd1b5_4a32_d192_ed03, 0x9e37_79b9_7f4a_7c15, 0);
      let odd65536 = boxed65536(0xd1b5_4a32_d192_ed03, 0, 0x9000_0000_0000_0001);
      let even_val65536 = boxed65536(10, 0, 0x4000_0000_0000_0000);
      let even_mod65536 = boxed65536(6, 0, 0x9000_0000_0000_0000);
      let gcd64k_work = (numo::WORK_STACK < limit48k) as usize;
      allocates!(1 + gcd64k_work, gcd64k_work; base65536.gcd(&odd65536));
      allocates!(4, 1; base65536.extended_gcd(&odd65536));
      assert!(allocates!(2, 1; base65536.inv_mod(&odd65536)).is_some());
      assert!(allocates!(2, 1; base65536.checked_inv_mod(&odd65536)).is_some());
      assert!(allocates!(1, 1; even_val65536.inv_mod(&even_mod65536)).is_none());
      allocates!(2, 1; base65536.pow_mod(&exp65536, &odd65536));
      assert!(allocates!(2, 1; base65536.checked_pow_mod(&exp65536, &odd65536)).is_some());
    } else {
      let _ = boxed65536;
    }
  }

  /// Inline integers' operators, trait methods, and inherent non-`const` `widening_mul` use heap
  /// working space under `small-stack`, while inherent `const fn` methods always keep working
  /// space on the stack.
  #[test]
  fn inline_twin_working_space() {
    let inline_a = black_box(Inline::from_limbs([5, 0, 0, 1]));
    let inline_b = black_box(Inline::from_limbs([3, 1, 0, 0]));
    let odd_inline = black_box(Inline::MAX);
    let inline_coprime = black_box(Inline::from_limbs([5, 0, 2, 0]));
    let inline_mod = black_box(Inline::from_limbs([3, 0, 12, 0]));
    allocates!(INLINE_WORK, INLINE_WORK; &inline_a / &inline_b);
    allocates!(INLINE_WORK, INLINE_WORK; &inline_a % &inline_b);
    let checked =
      allocates!(INLINE_WORK, INLINE_WORK; CheckedOps::checked_div(&inline_a, &inline_b));
    assert!(checked.is_some());
    assert!(allocates!(0, 0; inline_a.checked_div(&inline_b)).is_some());
    allocates!(INLINE_WORK, INLINE_WORK; IntegerMath::gcd(&inline_a, &inline_b));
    allocates!(0, 0; inline_a.gcd(&inline_b));
    allocates!(INLINE_WORK, INLINE_WORK; ExtendedGcd::extended_gcd(&inline_a, &inline_b));
    allocates!(0, 0; inline_a.extended_gcd(&inline_b));
    assert!(allocates!(INLINE_WORK, INLINE_WORK; UnsignedMath::inv_ring(&odd_inline)).is_some());
    assert!(allocates!(0, 0; odd_inline.inv_ring()).is_some());
    allocates!(0, 0; UnsignedMath::mul_redc(&inline_a, &inline_b, &odd_inline, 1));
    allocates!(INLINE_WORK, INLINE_WORK; UnsignedMath::square_redc(&inline_a, &odd_inline, 1));
    allocates!(0, 0; inline_a.square_redc(&odd_inline, 1));
    allocates!(INLINE_WORK, INLINE_WORK; ModularOps::mul_mod(&inline_a, &inline_b, &inline_mod));
    allocates!(0, 0; inline_a.mul_mod(&inline_b, &inline_mod));
    allocates!(INLINE_WORK, INLINE_WORK; ModularOps::pow_mod(&inline_a, &inline_b, &inline_mod));
    allocates!(0, 0; inline_a.pow_mod(&inline_b, &inline_mod));
    assert!(
      allocates!(INLINE_WORK, INLINE_WORK; ModularOps::inv_mod(&inline_coprime, &inline_mod))
        .is_some()
    );
    assert!(allocates!(0, 0; inline_coprime.inv_mod(&inline_mod)).is_some());

    let sinline_a = black_box(-Inline256Int::from_limbs([5, 0, 0, 1]));
    let sinline_b = black_box(-Inline256Int::from_limbs([3, 1, 0, 0]));
    let sinline_coprime = black_box(-Inline256Int::from_limbs([5, 0, 2, 0]));
    let sinline_no_inv = black_box(-Inline256Int::from_limbs([3, 0, 6, 0]));
    let sinline_mod = black_box(-Inline256Int::from_limbs([3, 0, 12, 0]));
    let sinline_exp = black_box(Inline256Int::from(-5i64));
    allocates!(INLINE_WORK, INLINE_WORK; ModularOps::mul_mod(&sinline_a, &sinline_b, &sinline_mod));
    allocates!(0, 0; sinline_a.mul_mod(&sinline_b, &sinline_mod));
    allocates!(
      INLINE_WORK,
      INLINE_WORK;
      ModularOps::pow_mod(&sinline_coprime, &sinline_exp, &sinline_mod)
    );
    allocates!(0, 0; sinline_coprime.pow_mod(&sinline_exp, &sinline_mod));
    assert!(
      allocates!(
        INLINE_WORK,
        INLINE_WORK;
        ModularOps::checked_pow_mod(&sinline_no_inv, &sinline_exp, &sinline_mod)
      )
      .is_none()
    );
    assert!(allocates!(0, 0; sinline_no_inv.checked_pow_mod(&sinline_exp, &sinline_mod)).is_none());
    assert!(
      allocates!(INLINE_WORK, INLINE_WORK; ModularOps::inv_mod(&sinline_coprime, &sinline_mod))
        .is_some()
    );
    assert!(allocates!(0, 0; sinline_coprime.inv_mod(&sinline_mod)).is_some());

    let inline32_a = black_box(Inline4096::from_limbs(limbs_at(32, 3)));
    let inline32_b = black_box(Inline4096::from_limbs(limbs_at(32, 5)));
    let odd4096 = black_box(Inline4096::MAX);
    let (a32, b32, m32) = (&inline32_a, &inline32_b, &odd4096);
    allocates!(INLINE_WORK, INLINE_WORK; a32 * b32);
    assert!(allocates!(0, 0; inline32_a.checked_mul(&inline32_b)).is_some());
    allocates!(INLINE_WORK, INLINE_WORK; inline32_a.widening_mul(&inline32_b));
    allocates!(INLINE_WORK, INLINE_WORK; UnsignedMath::mul_redc(a32, b32, m32, 1));
    allocates!(0, 0; inline32_a.mul_redc(&inline32_b, &odd4096, 1));
  }

  /// `Wrapping` and `Saturating` pass `Token::with_heap(R::HEAP)` on every `*`, `/`, `%` and
  /// `Product`: `Box` storages spill working space above `WORK_STACK` even without `small-stack`
  /// (including under `--cfg numo_work_stack = "0"` and at 65536 bits), while inline storages spill
  /// only under `small-stack`.
  #[test]
  fn wrapper_working_space() {
    // 4096-bit Karatsuba `*`, `*=`, `Product` and `pow` on `Box`.
    // - `32 x 32` products need 32 limbs (256 bytes <= `LOCAL_WORK` for `WORK_STACK >= 256`), so
    //   they spill only at `WORK_STACK == 0` (`WORK`).
    // - `63 x 32` `low_product` needs 136 limbs (1088 bytes > `LOCAL_WORK = 1024`) and 4 arrays
    //   (2048 bytes), spilling whenever `WORK_STACK < 2048`.
    // - `pow(2)` on a 32-limb base needs 448 limbs (3584 bytes > `LOCAL_WORK`) and 7 arrays (3584
    //   bytes), spilling whenever `WORK_STACK < 3584`.
    let low_mul4096_work = (numo::WORK_STACK < 2048) as usize;
    let pow4096_work = (numo::WORK_STACK < 3584) as usize;
    let a32 = Wrapping(boxed4096(32, 3));
    let b32 = Wrapping(boxed4096(32, 5));
    allocates!(1 + WORK, WORK; &a32 * &b32);
    let (oa, ob) = (black_box(a32.clone()), black_box(b32.clone()));
    allocates!(WORK, 1 + WORK; oa * ob);
    let mut ma = black_box(a32.clone());
    allocates!(WORK, WORK; ma *= &b32);
    allocates!(low_mul4096_work, low_mul4096_work; ma *= &b32.0);
    let mut ma_raw = black_box(a32.clone());
    allocates!(WORK, WORK; ma_raw *= &b32.0);
    let w_items = [black_box(a32.clone()), black_box(b32.clone())];
    allocates!(1 + WORK, WORK; w_items.iter().product::<Wrapping<Boxed4096>>());
    allocates!(WORK, 1 + WORK; w_items.into_iter().product::<Wrapping<Boxed4096>>());
    allocates!(1 + pow4096_work, pow4096_work; a32.pow(2));

    let sa32 = Saturating(boxed4096(32, 3));
    let sb32 = Saturating(boxed4096(32, 5));
    allocates!(1 + WORK, WORK; &sa32 * &sb32);
    let (soa, sob) = (black_box(sa32.clone()), black_box(sb32.clone()));
    allocates!(WORK, 1 + WORK; soa * sob);
    let mut sma = black_box(sa32.clone());
    allocates!(WORK, WORK; sma *= &sb32);
    allocates!(low_mul4096_work, low_mul4096_work; sma *= &sb32.0);
    let s_items = [black_box(sa32.clone()), black_box(sb32.clone())];
    allocates!(1 + WORK, WORK; s_items.iter().product::<Saturating<Boxed4096>>());
    allocates!(WORK, 1 + WORK; s_items.into_iter().product::<Saturating<Boxed4096>>());
    allocates!(1 + pow4096_work, pow4096_work; sa32.pow(2));

    // Signed 4096-bit Karatsuba `*` and `Product` on `Wrapping` and `Saturating`.
    let sia = Wrapping(black_box(-Boxed4096Int::from_limbs(limbs_at(32, 3))));
    let sib = Wrapping(black_box(Boxed4096Int::from_limbs(limbs_at(32, 5))));
    allocates!(1 + WORK, WORK; &sia * &sib);
    let s_sia = Saturating(sia.0.clone());
    let s_sib = Saturating(sib.0.clone());
    allocates!(1 + WORK, WORK; &s_sia * &s_sib);
    let si_items = [s_sia, s_sib];
    allocates!(1 + WORK, WORK; si_items.iter().product::<Saturating<Boxed4096Int>>());

    // 256-bit multi-limb `/` and `%` on `Box`: 2-limb divisors spill `WORK`, 1-limb divisors
    // (including `MIN / -1` and `MIN % -1`) do not.
    let div_a = Wrapping(boxed256([5, 0, 0, 1]));
    let div_b = Wrapping(boxed256([3, 1, 0, 0]));
    let one_limb = Wrapping(boxed256([7, 0, 0, 0]));
    allocates!(1 + WORK, WORK; &div_a / &div_b);
    allocates!(1 + WORK, WORK; &div_a % &div_b);
    allocates!(1, 0; &div_a / &one_limb);
    let mut mdiv = black_box(div_a.clone());
    allocates!(WORK, WORK; mdiv /= &div_b);
    allocates!(WORK, WORK; mdiv %= &div_b);

    let sdiv_a = Saturating(div_a.0);
    let sdiv_b = Saturating(div_b.0);
    allocates!(1 + WORK, WORK; &sdiv_a / &sdiv_b);
    allocates!(1 + WORK, WORK; &sdiv_a % &sdiv_b);
    let mut smdiv = black_box(sdiv_a.clone());
    allocates!(WORK, WORK; smdiv /= &sdiv_b);
    allocates!(WORK, WORK; smdiv %= &sdiv_b);

    let least256 = black_box(<Boxed256Int as FixedInteger>::min_value());
    let m1_256 = black_box(Boxed256Int::from(-1i64));
    let sdiv256 = black_box(-Boxed256Int::from_limbs([3, 1, 0, 0]));
    let w_least256 = Wrapping(least256.clone());
    let w_m1_256 = Wrapping(m1_256.clone());
    let w_sdiv256 = Wrapping(sdiv256.clone());
    let s_least256 = Saturating(least256);
    let s_m1_256 = Saturating(m1_256);
    let s_sdiv256 = Saturating(sdiv256);
    allocates!(1, 0; &w_least256 / &w_m1_256);
    allocates!(1, 0; &w_least256 % &w_m1_256);
    allocates!(1, 0; &s_least256 / &s_m1_256);
    allocates!(1 + WORK, WORK; &w_least256 / &w_sdiv256);
    allocates!(1 + WORK, WORK; &s_least256 % &s_sdiv256);

    // Inline twins spill working space only when `small-stack` is enabled (`INLINE_WORK`).
    let in_a = Wrapping(black_box(Inline::from_limbs([5, 0, 0, 1])));
    let in_b = Wrapping(black_box(Inline::from_limbs([3, 1, 0, 0])));
    let (in_ar, in_br) = (&in_a, &in_b);
    allocates!(INLINE_WORK, INLINE_WORK; in_ar / in_br);
    allocates!(INLINE_WORK, INLINE_WORK; in_ar % in_br);
    let sin_a = Saturating(in_a.0);
    let sin_b = Saturating(in_b.0);
    let (sin_ar, sin_br) = (&sin_a, &sin_b);
    allocates!(INLINE_WORK, INLINE_WORK; sin_ar / sin_br);
    allocates!(INLINE_WORK, INLINE_WORK; sin_ar % sin_br);

    let in32_a = Wrapping(black_box(Inline4096::from_limbs(limbs_at(32, 3))));
    let in32_b = Wrapping(black_box(Inline4096::from_limbs(limbs_at(32, 5))));
    let (in32_ar, in32_br) = (&in32_a, &in32_b);
    allocates!(INLINE_WORK, INLINE_WORK; in32_ar * in32_br);
    let in32_items = [in32_a, in32_b];
    allocates!(INLINE_WORK, INLINE_WORK; in32_items.iter().product::<Wrapping<Inline4096>>());
    let sin32_a = Saturating(in32_items[0].0);
    let sin32_b = Saturating(in32_items[1].0);
    let (sin32_ar, sin32_br) = (&sin32_a, &sin32_b);
    allocates!(INLINE_WORK, INLINE_WORK; sin32_ar * sin32_br);

    // 65536-bit `Box` (`[u64; 1024]`, 8192 bytes per array): `*`, `/` and `%` declare 4 arrays
    // (32768 bytes), spilling whenever `WORK_STACK < 32768`.
    let make65536 = |low: u64, mid: u64, top: u64| -> Boxed65536 {
      let limbs: Box<[u64]> = (0..1024)
        .map(|i| match i {
          0 => low,
          512 => mid,
          1023 => top,
          _ => 0,
        })
        .collect();
      let array: Box<[u64; 1024]> = limbs.try_into().expect("1024 limbs");
      black_box(Boxed65536::from(array))
    };
    let limit32k = usize::try_from(32_768u32).unwrap_or(usize::MAX);
    let limit64k = usize::try_from(65_536u32).unwrap_or(usize::MAX);
    if !cfg!(miri)
      && !cfg!(debug_assertions)
      && numo::WORK_STACK < usize::MAX
      && numo::WORK_STACK <= limit64k
    {
      let work32k = (numo::WORK_STACK < limit32k) as usize;
      let w64_a = Wrapping(make65536(3, 7, 1));
      let w64_b = Wrapping(make65536(5, 11, 0));
      allocates!(1 + work32k, work32k; &w64_a * &w64_b);
      allocates!(1 + work32k, work32k; &w64_a / &w64_b);
      allocates!(1 + work32k, work32k; &w64_a % &w64_b);
      let s64_a = Saturating(w64_a.0);
      let s64_b = Saturating(w64_b.0);
      allocates!(1 + work32k, work32k; &s64_a * &s64_b);
      allocates!(1 + work32k, work32k; &s64_a / &s64_b);
      allocates!(1 + work32k, work32k; &s64_a % &s64_b);
    } else {
      let _ = make65536;
    }
  }
}

/// Allocation counts for [`FixedBytes`] over heap storages (`Box`, `Rc`, `Arc`, and
/// `triomphe::Arc`).
mod fixed_bytes {
  use super::*;

  const RAW_A: [u8; 32] = [
    0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54, 0x32, 0x10,
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00,
  ];
  const RAW_B: [u8; 32] = [
    0xaa, 0x55, 0xaa, 0x55, 0x0f, 0xf0, 0x0f, 0xf0, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0,
    0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0xf1, 0xe2, 0xd3, 0xc4, 0xb5, 0xa6, 0x97, 0x88,
  ];
  const HEX_A: &str = "0x0123456789abcdeffedcba9876543210112233445566778899aabbccddeeff00";
  const HEX_BAD_DIGIT: &str = "0x0123456789abcdeffedcba9876543210112233445566778899aabbccddeeff0g";
  const HEX_OVERFLOW_130: &str = "0x0400000000000000000000000000000000";

  const OK_130: [u8; 17] = [
    0x03, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff,
    0x42,
  ];
  const BAD_130: [u8; 17] = [
    0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00,
  ];

  #[cfg(any(feature = "std", feature = "alloc"))]
  mod boxed {
    use numo::typenum::U160;

    use super::*;

    type Box256 = FixedBytes<U256, Box<[u64; 4]>>;
    type Box160 = FixedBytes<U160, Box<[u8; 20]>>;
    type Box130 = FixedBytes<U130, Box<[u8; 17]>>;
    type Box0 = FixedBytes<U0, Box<[u8; 0]>>;

    fn pair() -> (Box256, Box256) {
      (
        black_box(Box256::from_be_bytes(RAW_A)),
        black_box(Box256::from_be_bytes(RAW_B)),
      )
    }

    #[test]
    fn construction_and_errors() {
      let zeroed = ZEROED.get();
      allocates!(1, 0; Box256::zero());
      allocates!(1, 0; Box256::default());
      allocates!(1, 0; <Box256 as FixedByteSeq>::zero());
      assert_eq!(
        ZEROED.get().wrapping_sub(zeroed),
        3,
        "zero allocates zeroed memory"
      );

      allocates!(0, 0; Box0::zero());
      allocates!(0, 0; Box0::zero().to_vec());

      allocates!(1, 0; Box256::repeat_byte(0xaa));
      allocates!(1, 0; Box256::from_be_bytes(black_box(RAW_A)));
      assert!(allocates!(1, 0; Box256::checked_from_be_bytes(black_box(RAW_A))).is_some());
      assert!(allocates!(1, 0; Box130::checked_from_be_bytes(black_box(OK_130))).is_some());
      assert!(allocates!(0, 0; Box130::checked_from_be_bytes(black_box(BAD_130))).is_none());

      assert!(allocates!(1, 0; Box130::try_from_slice(black_box(&OK_130))).is_ok());
      assert!(allocates!(0, 0; Box130::try_from_slice(black_box(&[0u8; 16]))).is_err());
      assert!(allocates!(0, 0; Box130::try_from_slice(black_box(&BAD_130))).is_err());

      assert!(allocates!(1, 0; Box256::left_padding_from(black_box(&[1, 2, 3, 4]))).is_some());
      assert!(allocates!(0, 0; Box256::left_padding_from(black_box(&[0u8; 33]))).is_none());
      assert!(allocates!(1, 0; Box256::right_padding_from(black_box(&[1, 2, 3, 4]))).is_some());
      assert!(allocates!(0, 0; Box256::right_padding_from(black_box(&[0u8; 33]))).is_none());

      assert!(allocates!(1, 0; black_box(HEX_A).parse::<Box256>()).is_ok());
      assert!(allocates!(0, 0; black_box("deadbeef").parse::<Box256>()).is_err());
      assert!(allocates!(0, 0; black_box("0x00").parse::<Box256>()).is_err());
      assert!(allocates!(0, 0; black_box(HEX_BAD_DIGIT).parse::<Box256>()).is_err());
      assert!(allocates!(0, 0; black_box(HEX_OVERFLOW_130).parse::<Box130>()).is_err());

      let inline = black_box(B256::from_be_bytes(RAW_A));
      let u = black_box(inline.to_uint_be());
      let fbits = black_box(inline.to_fixed_bits_be());
      allocates!(1, 0; Box256::from_uint_be(u));
      allocates!(1, 0; Box256::from_fixed_bits_be(fbits));

      let (a, _) = pair();
      allocates!(1, 0; a.clone());
    }

    #[test]
    fn operators_and_in_place_reuse() {
      let (a, b) = pair();
      allocates!(1, 0; &a & &b);
      allocates!(1, 0; &a | &b);
      allocates!(1, 0; &a ^ &b);
      allocates!(1, 0; !&a);
      allocates!(1, 0; &a << 7u32);
      allocates!(1, 0; &a >> 7u32);
      allocates!(1, 0; a.reverse_bits());
      allocates!(1, 0; a.rotate_left(13));
      allocates!(1, 0; a.rotate_right(13));
      allocates!(1, 0; a.swap_bytes());

      // Owned operands reuse their box in place, freeing any second owned box.
      let (a, b) = pair();
      let addr_a = std::ptr::from_ref(a.as_words());
      let res = allocates!(0, 0; a & &b);
      assert_eq!(std::ptr::from_ref(res.as_words()), addr_a);

      let (a, b) = pair();
      let addr_b = std::ptr::from_ref(b.as_words());
      let res = allocates!(0, 0; &a | b);
      assert_eq!(std::ptr::from_ref(res.as_words()), addr_b);

      let (a, b) = pair();
      let addr_a = std::ptr::from_ref(a.as_words());
      let res = allocates!(0, 1; a ^ b);
      assert_eq!(std::ptr::from_ref(res.as_words()), addr_a);

      let (a, _) = pair();
      let addr_a = std::ptr::from_ref(a.as_words());
      let res = allocates!(0, 0; !a);
      assert_eq!(std::ptr::from_ref(res.as_words()), addr_a);

      let (a, _) = pair();
      let addr_a = std::ptr::from_ref(a.as_words());
      let res = allocates!(0, 0; a << 11u32);
      assert_eq!(std::ptr::from_ref(res.as_words()), addr_a);

      let (a, _) = pair();
      let addr_a = std::ptr::from_ref(a.as_words());
      let res = allocates!(0, 0; a >> 11u32);
      assert_eq!(std::ptr::from_ref(res.as_words()), addr_a);

      // Compound assignments, `set_bit`, and `clone_from` mutate in place without allocating.
      let (mut a, b) = pair();
      let addr_a = std::ptr::from_ref(a.as_words());
      allocates!(0, 0; a &= &b);
      allocates!(0, 0; a |= &b);
      allocates!(0, 0; a ^= &b);
      allocates!(0, 0; a <<= 9u32);
      allocates!(0, 0; a >>= 3u32);
      allocates!(0, 0; a.set_bit(100, true));
      allocates!(0, 0; a.clone_from(&b));
      assert_eq!(std::ptr::from_ref(a.as_words()), addr_a);

      let (_, owned) = pair();
      allocates!(0, 1; a ^= owned);
      assert_eq!(std::ptr::from_ref(a.as_words()), addr_a);
    }

    #[test]
    fn pointers_reads_and_panics() {
      let ptr = black_box(Box::new([1u64, 2, 3, 4]));
      let addr = std::ptr::from_ref(&*ptr);
      let fb = allocates!(0, 0; Box256::from(ptr));
      assert_eq!(std::ptr::from_ref(fb.as_words()), addr);
      let ptr = allocates!(0, 0; Box::<[u64; 4]>::from(fb));
      assert_eq!(std::ptr::from_ref(&*ptr), addr);

      let ptr20 = black_box(Box::new([0x11u8; 20]));
      let addr20 = std::ptr::from_ref(&*ptr20);
      let fb20 = allocates!(0, 0; Box160::from(ptr20));
      assert_eq!(std::ptr::from_ref(fb20.as_bytes()), addr20);
      let ptr20 = allocates!(0, 0; Box::<[u8; 20]>::from(fb20));
      assert_eq!(std::ptr::from_ref(&*ptr20), addr20);

      let (a, b) = pair();
      let mut buf = [0u8; 32];
      allocates!(0, 0; a == b);
      allocates!(0, 0; a < b);
      allocates!(0, 0; a.cmp(&b));
      allocates!(0, 0; a.is_zero());
      allocates!(0, 0; a.byte(0));
      allocates!(0, 0; a.bit(5));
      allocates!(0, 0; a.count_ones());
      allocates!(0, 0; a.count_zeros());
      allocates!(0, 0; a.leading_zeros());
      allocates!(0, 0; a.trailing_zeros());
      allocates!(0, 0; a.leading_ones());
      allocates!(0, 0; a.trailing_ones());
      allocates!(0, 0; a.highest_one());
      allocates!(0, 0; a.lowest_one());
      allocates!(0, 0; a.to_be_bytes());
      allocates!(0, 0; a.copy_be_bytes_to(&mut buf));
      assert_eq!(allocates!(0, 0; a.try_copy_be_bytes_to(&mut buf)), Ok(()));
      allocates!(0, 0; a.to_uint_be());
      allocates!(0, 0; a.to_fixed_bits_be());
      allocates!(0, 0; a.split::<U128, U128>());
      allocates!(0, 0; a.split_at::<U128>());
      allocates!(0, 0; a.concat(&b));

      assert_eq!(allocates!(1, 0; a.to_vec()).len(), 32);
      let (owned, _) = pair();
      assert_eq!(allocates!(1, 1; Vec::<u8>::from(owned)).len(), 32);

      let inline = black_box(B256::from_be_bytes(RAW_A));
      let (inline_text, expected) = counted(|| inline.to_string());
      let (boxed_text, counts) = counted(|| a.to_string());
      assert_eq!((boxed_text, counts), (inline_text, expected));

      let mut target = Box256::from_be_bytes(RAW_A);
      assert_panics_without_allocating(|| a.byte(32));
      assert_panics_without_allocating(|| {
        let mut short = [0u8; 31];
        a.copy_be_bytes_to(&mut short);
      });
      assert_panics_without_allocating(|| target.set_bit(256, true));
    }
  }

  macro_rules! shared_fixed_bytes {
    ($module:ident, $pointer:ident) => {
      mod $module {
        use super::*;

        type Shared256 = FixedBytes<U256, $pointer<[u64; 4]>>;
        type Shared130 = FixedBytes<U130, $pointer<[u8; 17]>>;

        fn pair() -> (Shared256, Shared256) {
          (
            black_box(Shared256::from_be_bytes(RAW_A)),
            black_box(Shared256::from_be_bytes(RAW_B)),
          )
        }

        #[test]
        fn construction_and_errors() {
          allocates!(1, 0; Shared256::zero());
          allocates!(1, 0; Shared256::default());
          allocates!(1, 0; <Shared256 as FixedByteSeq>::zero());
          allocates!(1, 0; Shared256::repeat_byte(0x55));
          allocates!(1, 0; Shared256::from_be_bytes(black_box(RAW_A)));
          assert!(allocates!(1, 0; Shared256::checked_from_be_bytes(black_box(RAW_A))).is_some());
          assert!(allocates!(1, 0; Shared130::checked_from_be_bytes(black_box(OK_130))).is_some());
          assert!(allocates!(0, 0; Shared130::checked_from_be_bytes(black_box(BAD_130))).is_none());

          assert!(allocates!(1, 0; Shared130::try_from_slice(black_box(&OK_130))).is_ok());
          assert!(allocates!(0, 0; Shared130::try_from_slice(black_box(&[0u8; 16]))).is_err());
          assert!(allocates!(0, 0; Shared130::try_from_slice(black_box(&BAD_130))).is_err());

          assert!(
            allocates!(1, 0; Shared256::left_padding_from(black_box(&[1, 2, 3, 4]))).is_some()
          );
          assert!(allocates!(0, 0; Shared256::left_padding_from(black_box(&[0u8; 33]))).is_none());
          assert!(
            allocates!(1, 0; Shared256::right_padding_from(black_box(&[1, 2, 3, 4]))).is_some()
          );
          assert!(
            allocates!(0, 0; Shared256::right_padding_from(black_box(&[0u8; 33]))).is_none()
          );

          assert!(allocates!(1, 0; black_box(HEX_A).parse::<Shared256>()).is_ok());
          assert!(allocates!(0, 0; black_box("deadbeef").parse::<Shared256>()).is_err());
          assert!(allocates!(0, 0; black_box("0x00").parse::<Shared256>()).is_err());
          assert!(allocates!(0, 0; black_box(HEX_BAD_DIGIT).parse::<Shared256>()).is_err());
          assert!(allocates!(0, 0; black_box(HEX_OVERFLOW_130).parse::<Shared130>()).is_err());

          let inline = black_box(B256::from_be_bytes(RAW_A));
          let u = black_box(inline.to_uint_be());
          let fbits = black_box(inline.to_fixed_bits_be());
          allocates!(1, 0; Shared256::from_uint_be(u));
          allocates!(1, 0; Shared256::from_fixed_bits_be(fbits));
        }

        #[test]
        fn sharing_operators_and_reads() {
          let (a, b) = pair();
          let addr_a = std::ptr::from_ref(a.as_words());
          let cloned = allocates!(0, 0; a.clone());
          assert_eq!(std::ptr::from_ref(cloned.as_words()), addr_a);

          allocates!(1, 0; &a & &b);
          allocates!(1, 0; &a | &b);
          allocates!(1, 0; &a ^ &b);
          allocates!(1, 0; !&a);
          allocates!(1, 0; &a << 7u32);
          allocates!(1, 0; &a >> 7u32);
          allocates!(1, 0; a.reverse_bits());
          allocates!(1, 0; a.rotate_left(9));
          allocates!(1, 0; a.rotate_right(9));
          allocates!(1, 0; a.swap_bytes());

          // Unique owned operands free their old allocation and build a fresh result.
          let (u1, u2) = pair();
          allocates!(1, 1; u1 & &u2);
          let (u1, u2) = pair();
          allocates!(1, 1; &u1 | u2);
          let (u1, u2) = pair();
          allocates!(1, 2; u1 ^ u2);
          let (u1, _) = pair();
          allocates!(1, 1; !u1);
          let (u1, _) = pair();
          allocates!(1, 1; u1 << 5u32);
          let (u1, _) = pair();
          allocates!(1, 1; u1 >> 5u32);

          // Shared owned operands keep the other owner's allocation intact and unfreed.
          let (s1, s2) = pair();
          let keep = s1.clone();
          let before = keep.to_be_bytes();
          allocates!(1, 0; s1 ^ &s2);
          assert_eq!(keep.to_be_bytes(), before);

          let (s1, _) = pair();
          let keep = s1.clone();
          allocates!(1, 0; !s1);
          assert_eq!(keep.to_be_bytes(), before);

          let (s1, _) = pair();
          let keep = s1.clone();
          allocates!(1, 0; s1 << 7u32);
          assert_eq!(keep.to_be_bytes(), before);

          // Pointer `From` moves without copying or allocating.
          let ptr = black_box($pointer::new([1u64, 2, 3, 4]));
          let addr = std::ptr::from_ref(&*ptr);
          let fb = allocates!(0, 0; Shared256::from(ptr));
          assert_eq!(std::ptr::from_ref(fb.as_words()), addr);
          let ptr = allocates!(0, 0; $pointer::<[u64; 4]>::from(fb));
          assert_eq!(std::ptr::from_ref(&*ptr), addr);

          // Read-only queries allocate nothing.
          let mut buf = [0u8; 32];
          allocates!(0, 0; a == b);
          allocates!(0, 0; a < b);
          allocates!(0, 0; a.cmp(&b));
          allocates!(0, 0; a.is_zero());
          allocates!(0, 0; a.byte(0));
          allocates!(0, 0; a.bit(5));
          allocates!(0, 0; a.count_ones());
          allocates!(0, 0; a.leading_zeros());
          allocates!(0, 0; a.to_be_bytes());
          allocates!(0, 0; a.copy_be_bytes_to(&mut buf));
          allocates!(0, 0; a.to_uint_be());
          allocates!(0, 0; a.to_fixed_bits_be());

          #[cfg(any(feature = "std", feature = "alloc"))]
          assert_eq!(allocates!(1, 0; a.to_vec()).len(), 32);
        }
      }
    };
  }

  #[cfg(any(feature = "std", feature = "alloc"))]
  shared_fixed_bytes!(rc, Rc);

  #[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
  shared_fixed_bytes!(arc, Arc);

  #[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
  shared_fixed_bytes!(triomphe_arc, TriompheArc);
}

#[cfg(any(
  feature = "std",
  feature = "alloc",
  all(feature = "triomphe", target_has_atomic = "ptr")
))]
mod fixed_hash {
  use core::{fmt::Write as _, hint::black_box};
  #[cfg(any(feature = "std", feature = "alloc"))]
  use std::rc::Rc;
  #[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
  use std::sync::Arc;

  use numo::{
    FixedHash,
    typenum::{U130, U256},
  };
  #[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
  use triomphe::Arc as TriompheArc;

  use super::*;

  const RAW_A: [u8; 32] = [
    0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54, 0x32, 0x10,
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00,
  ];
  const RAW_B: [u8; 32] = [
    0x80, 0x70, 0x60, 0x50, 0x40, 0x30, 0x20, 0x10, 0x0f, 0x1e, 0x2d, 0x3c, 0x4b, 0x5a, 0x69, 0x78,
    0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99,
  ];
  const HEX_A: &str = "0x0123456789abcdeffedcba9876543210112233445566778899aabbccddeeff00";
  const HEX_BAD_DIGIT: &str = "0x0123456789abcdeffedcba9876543210112233445566778899aabbccddeeff0g";
  const HEX_OVERFLOW_130: &str = "0x0400000000000000000000000000000000";

  #[cfg(any(feature = "std", feature = "alloc"))]
  mod boxed {
    use numo::{
      FixedByteSeq, FixedBytes, H256,
      typenum::{U0, U128, U160},
      web3::BoxedBloom,
    };

    use super::*;

    const HEX_A_BARE: &str = "0123456789abcdeffedcba9876543210112233445566778899aabbccddeeff00";
    const OK_130: [u8; 17] = [
      0x03, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
      0xff, 0x42,
    ];
    const BAD_130: [u8; 17] = [
      0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
      0x00, 0x00,
    ];

    type BoxH256 = FixedHash<U256, Box<[u64; 4]>>;
    type BoxH160 = FixedHash<U160, Box<[u8; 20]>>;
    type BoxH130 = FixedHash<U130, Box<[u8; 17]>>;
    type BoxH0 = FixedHash<U0, Box<[u8; 0]>>;

    fn pair() -> (BoxH256, BoxH256) {
      (
        black_box(BoxH256::from_be_bytes(RAW_A)),
        black_box(BoxH256::from_be_bytes(RAW_B)),
      )
    }

    #[test]
    fn construction_and_errors() {
      allocates!(1, 0; BoxH256::zero());
      allocates!(1, 0; BoxH256::default());
      allocates!(1, 0; <BoxH256 as FixedByteSeq>::zero());
      allocates!(0, 0; BoxH0::zero());
      allocates!(0, 0; BoxH0::zero().to_vec());

      allocates!(1, 0; BoxH256::repeat_byte(0xaa));
      allocates!(1, 0; BoxH256::from_be_bytes(black_box(RAW_A)));
      assert!(allocates!(1, 0; BoxH130::checked_from_be_bytes(black_box(OK_130))).is_some());
      assert!(allocates!(0, 0; BoxH130::checked_from_be_bytes(black_box(BAD_130))).is_none());

      assert!(allocates!(1, 0; BoxH130::try_from_slice(black_box(&OK_130))).is_ok());
      assert!(allocates!(0, 0; BoxH130::try_from_slice(black_box(&[0u8; 16]))).is_err());
      assert!(allocates!(0, 0; BoxH130::try_from_slice(black_box(&BAD_130))).is_err());

      assert!(allocates!(1, 0; BoxH256::left_padding_from(black_box(&[1, 2, 3, 4]))).is_some());
      assert!(allocates!(0, 0; BoxH256::left_padding_from(black_box(&[0u8; 33]))).is_none());
      assert!(allocates!(1, 0; BoxH256::right_padding_from(black_box(&[1, 2, 3, 4]))).is_some());
      assert!(allocates!(0, 0; BoxH256::right_padding_from(black_box(&[0u8; 33]))).is_none());

      // Strict FromStr and optional-prefix try_from_hex_str / from_hex_str.
      assert!(allocates!(1, 0; black_box(HEX_A).parse::<BoxH256>()).is_ok());
      assert!(allocates!(0, 0; black_box("deadbeef").parse::<BoxH256>()).is_err());
      assert!(allocates!(0, 0; black_box(HEX_BAD_DIGIT).parse::<BoxH256>()).is_err());
      assert!(allocates!(0, 0; black_box(HEX_OVERFLOW_130).parse::<BoxH130>()).is_err());

      assert!(allocates!(1, 0; BoxH256::try_from_hex_str(black_box(HEX_A))).is_ok());
      assert!(allocates!(1, 0; BoxH256::try_from_hex_str(black_box(HEX_A_BARE))).is_ok());
      allocates!(1, 0; BoxH256::from_hex_str(black_box(HEX_A)));
      assert!(allocates!(0, 0; BoxH256::try_from_hex_str(black_box("0x00"))).is_err());
      assert!(allocates!(0, 0; BoxH256::try_from_hex_str(black_box(HEX_BAD_DIGIT))).is_err());
      assert!(allocates!(0, 0; BoxH130::try_from_hex_str(black_box(HEX_OVERFLOW_130))).is_err());

      // BoxedBloom allocation and in-place reuse.
      let mut bloom = allocates!(1, 0; BoxedBloom::zero());
      let bloom_other = allocates!(1, 0; BoxedBloom::repeat_byte(0x0f));
      let addr_bloom = std::ptr::from_ref(bloom.as_words());
      allocates!(0, 0; bloom |= &bloom_other);
      assert_eq!(std::ptr::from_ref(bloom.as_words()), addr_bloom);
    }

    #[test]
    fn operators_kademlia_abbr_and_reuse() {
      let (a, b) = pair();
      allocates!(1, 0; &a & &b);
      allocates!(1, 0; &a | &b);
      allocates!(1, 0; &a ^ &b);
      allocates!(1, 0; !&a);
      allocates!(1, 0; &a << 7u32);
      allocates!(1, 0; &a >> 7u32);
      allocates!(1, 0; a.xor_distance(&b));
      allocates!(0, 0; a.common_prefix_len(&b));
      allocates!(0, 0; a.ct_eq(&b));

      // `into_option` moves without allocating (dropping on zero).
      let (nz, _) = pair();
      let addr_nz = std::ptr::from_ref(nz.as_words());
      let kept = allocates!(0, 0; nz.into_option()).unwrap();
      assert_eq!(std::ptr::from_ref(kept.as_words()), addr_nz);
      let z = BoxH256::zero();
      assert!(allocates!(0, 1; z.into_option()).is_none());

      // Owned operators reuse Box in place.
      let (a, b) = pair();
      let addr_a = std::ptr::from_ref(a.as_words());
      let res = allocates!(0, 1; a ^ b);
      assert_eq!(std::ptr::from_ref(res.as_words()), addr_a);

      let (a, b) = pair();
      let addr_a = std::ptr::from_ref(a.as_words());
      let res = allocates!(0, 0; a & &b);
      assert_eq!(std::ptr::from_ref(res.as_words()), addr_a);

      let (a, b) = pair();
      let addr_b = std::ptr::from_ref(b.as_words());
      let res = allocates!(0, 0; &a | b);
      assert_eq!(std::ptr::from_ref(res.as_words()), addr_b);

      let (a, _) = pair();
      let addr_a = std::ptr::from_ref(a.as_words());
      let res = allocates!(0, 0; !a);
      assert_eq!(std::ptr::from_ref(res.as_words()), addr_a);

      let (a, _) = pair();
      let addr_a = std::ptr::from_ref(a.as_words());
      let res = allocates!(0, 0; a << 5u32);
      assert_eq!(std::ptr::from_ref(res.as_words()), addr_a);

      let (mut a, b) = pair();
      let addr_a = std::ptr::from_ref(a.as_words());
      allocates!(0, 0; a &= &b);
      allocates!(0, 0; a |= &b);
      allocates!(0, 0; a ^= &b);
      allocates!(0, 0; a <<= 3u32);
      allocates!(0, 0; a >>= 3u32);
      allocates!(0, 0; a.set_bit(10, true));
      allocates!(0, 0; a.clone_from(&b));
      assert_eq!(std::ptr::from_ref(a.as_words()), addr_a);

      // Zero-copy pointer and FixedBytes bridges.
      let ptr = black_box(Box::new([1u64, 2, 3, 4]));
      let addr = std::ptr::from_ref(&*ptr);
      let h = allocates!(0, 0; BoxH256::from(ptr));
      let fb: FixedBytes<U256, Box<[u64; 4]>> = allocates!(0, 0; h.into_fixed_bytes());
      let h = allocates!(0, 0; BoxH256::from_fixed_bytes(fb));
      let ptr = allocates!(0, 0; Box::<[u64; 4]>::from(h));
      assert_eq!(std::ptr::from_ref(&*ptr), addr);

      let ptr20 = black_box(Box::new([0x33u8; 20]));
      let addr20 = std::ptr::from_ref(&*ptr20);
      let h20 = allocates!(0, 0; BoxH160::from(ptr20));
      let ptr20 = allocates!(0, 0; Box::<[u8; 20]>::from(h20));
      assert_eq!(std::ptr::from_ref(&*ptr20), addr20);

      // Zero-allocation .abbr() and .abbr_bytes() formatting into a pre-sized buffer.
      let (a, _) = pair();
      let mut out = String::with_capacity(64);
      allocates!(0, 0; write!(&mut out, "{}", a.abbr()).unwrap());
      assert_eq!(out, "0x01234567..ddeeff00");
      out.clear();
      allocates!(0, 0; write!(&mut out, "{:_>24}", a.abbr_bytes::<2, 2>()).unwrap());
      assert_eq!(out, "____________0x0123..ff00");

      // Split/concat/uint/bits queries allocate nothing on stack results.
      allocates!(0, 0; a.split::<U128, U128>());
      allocates!(0, 0; a.split_at::<U128>());
      allocates!(0, 0; a.concat(&b));
      allocates!(0, 0; a.to_uint_be());
      allocates!(0, 0; a.to_fixed_bits_be());

      let inline = black_box(H256::from_be_bytes(RAW_A));
      let (inline_text, expected) = counted(|| inline.to_string());
      let (boxed_text, counts) = counted(|| a.to_string());
      assert_eq!((boxed_text, counts), (inline_text, expected));
    }
  }

  macro_rules! shared_fixed_hash {
    ($module:ident, $pointer:ident) => {
      mod $module {
        use super::*;

        type SharedH256 = FixedHash<U256, $pointer<[u64; 4]>>;
        type SharedH130 = FixedHash<U130, $pointer<[u8; 17]>>;

        fn pair() -> (SharedH256, SharedH256) {
          (
            black_box(SharedH256::from_be_bytes(RAW_A)),
            black_box(SharedH256::from_be_bytes(RAW_B)),
          )
        }

        #[test]
        fn construction_sharing_and_queries() {
          allocates!(1, 0; SharedH256::zero());
          assert!(allocates!(1, 0; SharedH256::try_from_hex_str(black_box(HEX_A))).is_ok());
          assert!(
            allocates!(0, 0; SharedH256::try_from_hex_str(black_box(HEX_BAD_DIGIT))).is_err()
          );
          assert!(
            allocates!(0, 0; SharedH130::try_from_hex_str(black_box(HEX_OVERFLOW_130))).is_err()
          );

          let (a, b) = pair();
          let addr_a = std::ptr::from_ref(a.as_words());
          let cloned = allocates!(0, 0; a.clone());
          assert_eq!(std::ptr::from_ref(cloned.as_words()), addr_a);

          allocates!(1, 0; a.xor_distance(&b));
          allocates!(0, 0; a.common_prefix_len(&b));
          allocates!(0, 0; a.ct_eq(&b));

          let z = SharedH256::zero();
          assert!(allocates!(0, 1; z.into_option()).is_none());
          let keep = a.clone();
          let kept = allocates!(0, 0; keep.into_option()).unwrap();
          assert_eq!(std::ptr::from_ref(kept.as_words()), addr_a);

          let ptr = black_box($pointer::new([1u64, 2, 3, 4]));
          let addr = std::ptr::from_ref(&*ptr);
          let h = allocates!(0, 0; SharedH256::from(ptr));
          let ptr = allocates!(0, 0; $pointer::<[u64; 4]>::from(h));
          assert_eq!(std::ptr::from_ref(&*ptr), addr);

          let mut out = String::with_capacity(64);
          allocates!(0, 0; write!(&mut out, "{}", a.abbr()).unwrap());
          assert_eq!(out, "0x01234567..ddeeff00");
        }
      }
    };
  }

  #[cfg(any(feature = "std", feature = "alloc"))]
  shared_fixed_hash!(rc, Rc);

  #[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
  shared_fixed_hash!(arc, Arc);

  #[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
  shared_fixed_hash!(triomphe_arc, TriompheArc);
}
