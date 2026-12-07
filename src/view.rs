//! Zero-copy transparent views over references, slices, arrays, `Vec`s and heap slices.
//!
//! Every `unsafe` block and `unsafe impl` for viewing an inner type as its transparent wrapper (and
//! back) lives in this module, governed by the [`Transparent`] contract and compile-time size and
//! alignment assertions in every generic cast.

#[cfg(any(feature = "std", feature = "alloc"))]
use core::mem::ManuallyDrop;
use core::{
  mem::{align_of, size_of},
  ptr, slice,
};
#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
use std::sync::Arc;
#[cfg(any(feature = "std", feature = "alloc"))]
use std::{boxed::Box, rc::Rc, vec::Vec};

use crate::{FixedBits, Saturating, Uint, Wrapping};

/// A wrapper type whose layout, bit validity, interior mutability and drop glue are identical to
/// [`Self::Inner`].
///
/// # Safety
///
/// 1. `Self` is `#[repr(transparent)]`.
/// 2. Its one field that is not a zero-sized type of alignment 1 is `Inner`, and every other field
///    is a `PhantomData`.
/// 3. Every value of `Inner` is a value of `Self`, and the reverse: `Self` adds no invariant.
/// 4. `Self` has no `UnsafeCell` except those of `Inner`.
/// 5. `Self` has no `Drop` implementation of its own.
pub(crate) unsafe trait Transparent {
  /// The wrapped inner type.
  type Inner;
}

// SAFETY:
// 1. `Wrapping<T>` is `#[repr(transparent)]`.
// 2. Its sole field is `pub T` (`Inner`), with no other fields (`PhantomData` or otherwise), so
//    `Wrapping<T>` has the layout of `T` even when `T` is a zero-sized type of alignment 1.
// 3. `Wrapping<T>(pub T)` has a public field and adds no invariant: every value of `T` is a valid
//    `Wrapping<T>`, and the reverse.
// 4. `Wrapping<T>` has no `UnsafeCell` except those of `T`.
// 5. `Wrapping<T>` has no `Drop` implementation of its own.
unsafe impl<T> Transparent for Wrapping<T> {
  type Inner = T;
}

// SAFETY:
// 1. `Saturating<T>` is `#[repr(transparent)]`.
// 2. Its sole field is `pub T` (`Inner`), with no other fields (`PhantomData` or otherwise), so
//    `Saturating<T>` has the layout of `T` even when `T` is a zero-sized type of alignment 1.
// 3. `Saturating<T>(pub T)` has a public field and adds no invariant: every value of `T` is a
//    valid `Saturating<T>`, and the reverse.
// 4. `Saturating<T>` has no `UnsafeCell` except those of `T`.
// 5. `Saturating<T>` has no `Drop` implementation of its own.
unsafe impl<T> Transparent for Saturating<T> {
  type Inner = T;
}

// SAFETY:
// 1. `FixedBits<B, R>` is `#[repr(transparent)]`.
// 2. Its sole field is `uint: Uint<B, R>` (`Inner`), with no other fields (`PhantomData` or
//    otherwise), so `FixedBits<B, R>` has the layout of `Uint<B, R>` even when `Uint<B, R>` is a
//    zero-sized type of alignment 1.
// 3. `FixedBits::from_uint` and `FixedBits::into_uint` convert any `Uint<B, R>` to
//    `FixedBits<B, R>` and back without adding any invariant, so every value of `Uint<B, R>` is a
//    valid `FixedBits<B, R>` and the reverse.
// 4. `FixedBits<B, R>` has no `UnsafeCell` except those of `Uint<B, R>`.
// 5. `FixedBits<B, R>` has no `Drop` implementation of its own.
unsafe impl<B, R> Transparent for FixedBits<B, R> {
  type Inner = Uint<B, R>;
}

/// Views a shared reference to `W::Inner` as a shared reference to `W`.
#[inline(always)]
pub(crate) const fn from_ref<W: Transparent>(value: &W::Inner) -> &W {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let ptr = ptr::from_ref(value).cast::<W>();
  // SAFETY: By `Transparent` items 1 and 2, `W` is `#[repr(transparent)]` over `W::Inner` with
  // identical size and alignment. By item 3, every valid `W::Inner` is a valid `W` with no extra
  // invariant. By item 4, `W` has no `UnsafeCell` except those of `W::Inner`, so shared references
  // to `W` and `W::Inner` carry identical aliasing and interior-mutability permissions. `ptr`
  // preserves the provenance and lifetime of `value`.
  unsafe { &*ptr }
}

/// Views an exclusive reference to `W::Inner` as an exclusive reference to `W`.
#[inline(always)]
pub(crate) const fn from_mut<W: Transparent>(value: &mut W::Inner) -> &mut W {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let ptr = ptr::from_mut(value).cast::<W>();
  // SAFETY: By `Transparent` items 1 and 2, `W` is `#[repr(transparent)]` over `W::Inner` with
  // identical size and alignment. By item 3, every value of `W::Inner` is a valid `W` and every
  // value of `W` written through the returned reference is a valid `W::Inner`. `ptr` preserves the
  // exclusive borrow, provenance and lifetime of `value`.
  unsafe { &mut *ptr }
}

/// Views a shared slice of `W::Inner` as a shared slice of `W`.
#[inline(always)]
pub(crate) const fn from_slice<W: Transparent>(values: &[W::Inner]) -> &[W] {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let len = values.len();
  let ptr = values.as_ptr().cast::<W>();
  // SAFETY: By `Transparent` items 1 to 4, `W` and `W::Inner` have identical size, alignment,
  // validity and `UnsafeCell` positions, so `len` contiguous `W::Inner` elements are `len` valid
  // contiguous `W` elements within one allocation of at most `isize::MAX` bytes, and `ptr` is
  // non-null and aligned for `W` (including when `len == 0` or `W` is zero-sized) with the
  // provenance and lifetime of `values`.
  unsafe { slice::from_raw_parts(ptr, len) }
}

/// Views an exclusive slice of `W::Inner` as an exclusive slice of `W`.
#[inline(always)]
pub(crate) const fn from_slice_mut<W: Transparent>(values: &mut [W::Inner]) -> &mut [W] {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let len = values.len();
  let ptr = values.as_mut_ptr().cast::<W>();
  // SAFETY: `len` is read before `as_mut_ptr` so no shared reborrow of `values` invalidates `ptr`.
  // By `Transparent` items 1 to 3, `W` and `W::Inner` have identical size, alignment and
  // bidirectional validity, so `len` contiguous `W::Inner` elements are `len` valid mutable `W`
  // elements within one allocation of at most `isize::MAX` bytes, and any `W` written back is a
  // valid `W::Inner`. `ptr` is non-null, aligned for `W`, and holds the exclusive provenance and
  // lifetime of `values`.
  unsafe { slice::from_raw_parts_mut(ptr, len) }
}

/// Views a shared array reference `&[W::Inner; N]` as `&[W; N]`.
#[inline(always)]
pub(crate) const fn from_array_ref<W: Transparent, const N: usize>(
  values: &[W::Inner; N],
) -> &[W; N] {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let ptr = ptr::from_ref(values).cast::<[W; N]>();
  // SAFETY: By `Transparent` items 1 to 4, `W` and `W::Inner` have identical size, alignment,
  // validity and `UnsafeCell` positions, so `[W; N]` and `[W::Inner; N]` have identical size,
  // element offsets, alignment, validity and interior-mutability permissions. `ptr` preserves the
  // provenance and lifetime of `values`.
  unsafe { &*ptr }
}

/// Views an exclusive array reference `&mut [W::Inner; N]` as `&mut [W; N]`.
#[inline(always)]
pub(crate) const fn from_array_mut<W: Transparent, const N: usize>(
  values: &mut [W::Inner; N],
) -> &mut [W; N] {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let ptr = ptr::from_mut(values).cast::<[W; N]>();
  // SAFETY: By `Transparent` items 1 to 3, `W` and `W::Inner` have identical size, alignment and
  // bidirectional validity, so `[W; N]` and `[W::Inner; N]` have identical layout and valid values
  // in both directions. `ptr` preserves the exclusive borrow, provenance and lifetime of `values`.
  unsafe { &mut *ptr }
}

/// Views a shared slice of `W` as a shared slice of `W::Inner`.
#[inline(always)]
pub(crate) const fn as_inner_slice<W: Transparent>(values: &[W]) -> &[W::Inner] {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let len = values.len();
  let ptr = values.as_ptr().cast::<W::Inner>();
  // SAFETY: By `Transparent` items 1 to 4, `W` and `W::Inner` have identical size, alignment,
  // validity and `UnsafeCell` positions, so `len` contiguous `W` elements are `len` valid
  // contiguous `W::Inner` elements within one allocation of at most `isize::MAX` bytes, and `ptr`
  // is non-null and aligned for `W::Inner` with the provenance and lifetime of `values`.
  unsafe { slice::from_raw_parts(ptr, len) }
}

/// Views an exclusive slice of `W` as an exclusive slice of `W::Inner`.
#[inline(always)]
pub(crate) const fn as_inner_slice_mut<W: Transparent>(values: &mut [W]) -> &mut [W::Inner] {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let len = values.len();
  let ptr = values.as_mut_ptr().cast::<W::Inner>();
  // SAFETY: `len` is read before `as_mut_ptr` so no shared reborrow of `values` invalidates `ptr`.
  // By `Transparent` items 1 to 3, `W` and `W::Inner` have identical size, alignment and
  // bidirectional validity, so `len` contiguous `W` elements are `len` valid mutable `W::Inner`
  // elements within one allocation of at most `isize::MAX` bytes, and any `W::Inner` written back
  // is a valid `W`. `ptr` is non-null, aligned for `W::Inner`, and holds the exclusive provenance
  // and lifetime of `values`.
  unsafe { slice::from_raw_parts_mut(ptr, len) }
}

/// Views a shared array reference `&[W; N]` as `&[W::Inner; N]`.
#[inline(always)]
pub(crate) const fn as_inner_array<W: Transparent, const N: usize>(
  values: &[W; N],
) -> &[W::Inner; N] {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let ptr = ptr::from_ref(values).cast::<[W::Inner; N]>();
  // SAFETY: By `Transparent` items 1 to 4, `W` and `W::Inner` have identical size, alignment,
  // validity and `UnsafeCell` positions, so `[W; N]` and `[W::Inner; N]` have identical layout,
  // validity and interior-mutability permissions. `ptr` preserves the provenance and lifetime of
  // `values`.
  unsafe { &*ptr }
}

/// Views an exclusive array reference `&mut [W; N]` as `&mut [W::Inner; N]`.
#[inline(always)]
pub(crate) const fn as_inner_array_mut<W: Transparent, const N: usize>(
  values: &mut [W; N],
) -> &mut [W::Inner; N] {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let ptr = ptr::from_mut(values).cast::<[W::Inner; N]>();
  // SAFETY: By `Transparent` items 1 to 3, `W` and `W::Inner` have identical size, alignment and
  // bidirectional validity, so `[W; N]` and `[W::Inner; N]` have identical layout and valid values
  // in both directions. `ptr` preserves the exclusive borrow, provenance and lifetime of `values`.
  unsafe { &mut *ptr }
}

/// Reinterprets a `Vec<W::Inner>` as a `Vec<W>` without reallocating or copying.
#[cfg(any(feature = "std", feature = "alloc"))]
#[inline]
pub(crate) fn from_vec<W: Transparent>(values: Vec<W::Inner>) -> Vec<W> {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let mut values = ManuallyDrop::new(values);
  let len = values.len();
  let cap = values.capacity();
  let ptr = values.as_mut_ptr().cast::<W>();
  // SAFETY: `values` is wrapped in `ManuallyDrop`, so ownership of its buffer transfers uniquely
  // to the returned `Vec`. By `Transparent` items 1 to 3, `W` and `W::Inner` have identical size,
  // alignment and validity, so `ptr` either was allocated by the global allocator for `cap`
  // elements of the exact `Layout` of `W` (when `size_of::<W>() != 0` and `cap != 0`) or is
  // non-null and aligned for `W` (when `cap == 0` or `W` is zero-sized), `len <= cap`,
  // `cap * size_of::<W>() <= isize::MAX`, and the first `len` elements are initialized `W` values.
  // By item 5, `W` has no `Drop` implementation of its own, so dropping elements as `W` runs the
  // exact drop glue of `W::Inner`.
  unsafe { Vec::from_raw_parts(ptr, len, cap) }
}

/// Reinterprets a `Vec<W>` as a `Vec<W::Inner>` without reallocating or copying.
#[cfg(any(feature = "std", feature = "alloc"))]
#[inline]
pub(crate) fn into_inner_vec<W: Transparent>(values: Vec<W>) -> Vec<W::Inner> {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let mut values = ManuallyDrop::new(values);
  let len = values.len();
  let cap = values.capacity();
  let ptr = values.as_mut_ptr().cast::<W::Inner>();
  // SAFETY: `values` is wrapped in `ManuallyDrop`, so ownership of its buffer transfers uniquely
  // to the returned `Vec`. By `Transparent` items 1 to 3 and 5, `W` and `W::Inner` have identical
  // size, alignment, validity and element drop glue, so `(ptr, len, cap)` satisfies every
  // precondition of `Vec::from_raw_parts` for `W::Inner`.
  unsafe { Vec::from_raw_parts(ptr, len, cap) }
}

/// Reinterprets a `Box<[W::Inner]>` as a `Box<[W]>` without reallocating or copying.
#[cfg(any(feature = "std", feature = "alloc"))]
#[inline]
pub(crate) fn from_boxed_slice<W: Transparent>(values: Box<[W::Inner]>) -> Box<[W]> {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let raw = Box::into_raw(values) as *mut [W];
  // SAFETY: `raw` comes directly from `Box::into_raw(values)`, preserving its slice length
  // metadata and allocation provenance. By `Transparent` items 1 to 3, `[W]` and `[W::Inner]` of
  // the same length have identical `Layout` and valid initialized elements (and when empty or
  // zero-sized, `raw` is non-null and aligned for `W`). By item 5, `W` has no `Drop`
  // implementation of its own, so dropping `Box<[W]>` runs the same element drop glue and
  // deallocates with the exact `Layout` allocated by the global allocator.
  unsafe { Box::from_raw(raw) }
}

/// Reinterprets a `Box<[W]>` as a `Box<[W::Inner]>` without reallocating or copying.
#[cfg(any(feature = "std", feature = "alloc"))]
#[inline]
pub(crate) fn into_inner_boxed_slice<W: Transparent>(values: Box<[W]>) -> Box<[W::Inner]> {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let raw = Box::into_raw(values) as *mut [W::Inner];
  // SAFETY: `raw` comes directly from `Box::into_raw(values)`, preserving its slice length
  // metadata and allocation provenance. By `Transparent` items 1 to 3 and 5, `[W]` and
  // `[W::Inner]` of the same length have identical `Layout`, valid initialized elements and
  // element drop glue, matching the global-allocator `Box` contract.
  unsafe { Box::from_raw(raw) }
}

/// Reinterprets an `Rc<[W::Inner]>` as an `Rc<[W]>` without reallocating or copying.
#[cfg(any(feature = "std", feature = "alloc"))]
#[inline]
pub(crate) fn from_rc_slice<W: Transparent>(values: Rc<[W::Inner]>) -> Rc<[W]> {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let raw = Rc::into_raw(values) as *const [W];
  // SAFETY: `raw` comes from `Rc::<[W::Inner]>::into_raw`, preserving its slice length metadata
  // and `RcInner` provenance in the global allocator. `Rc::from_raw` permits a pointee `[W]` whose
  // data has the same size and alignment as `[W::Inner]` when the pointee transmutation is valid:
  // by `Transparent` items 1 to 4, `W` and `W::Inner` have identical size, alignment, validity and
  // `UnsafeCell` positions, and by item 5 identical drop glue, so any other `Rc<[W::Inner]>` or
  // `Weak<[W::Inner]>` handles share the same header offset, drop each element once with the same
  // glue, and deallocate with the same `Layout`.
  unsafe { Rc::from_raw(raw) }
}

/// Reinterprets an `Rc<[W]>` as an `Rc<[W::Inner]>` without reallocating or copying.
#[cfg(any(feature = "std", feature = "alloc"))]
#[inline]
pub(crate) fn into_inner_rc_slice<W: Transparent>(values: Rc<[W]>) -> Rc<[W::Inner]> {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let raw = Rc::into_raw(values) as *const [W::Inner];
  // SAFETY: `raw` comes from `Rc::<[W]>::into_raw`, preserving its slice length metadata and
  // `RcInner` provenance in the global allocator. By `Transparent` items 1 to 5, `[W]` and
  // `[W::Inner]` of the same length have identical size, alignment, validity, `UnsafeCell`
  // positions and drop glue, satisfying `Rc::from_raw` even while other `Rc<[W]>` or `Weak<[W]>`
  // pointers share the allocation.
  unsafe { Rc::from_raw(raw) }
}

/// Reinterprets an `Arc<[W::Inner]>` as an `Arc<[W]>` without reallocating or copying.
#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
#[inline]
pub(crate) fn from_arc_slice<W: Transparent>(values: Arc<[W::Inner]>) -> Arc<[W]> {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let raw = Arc::into_raw(values) as *const [W];
  // SAFETY: `raw` comes from `Arc::<[W::Inner]>::into_raw`, preserving its slice length metadata
  // and `ArcInner` provenance in the global allocator. `Arc::from_raw` permits a pointee `[W]`
  // whose data has the same size and alignment as `[W::Inner]` when the pointee transmutation is
  // valid: by `Transparent` items 1 to 4, `W` and `W::Inner` have identical size, alignment,
  // validity and `UnsafeCell` positions, and by item 5 identical drop glue, so any other
  // `Arc<[W::Inner]>` or `Weak<[W::Inner]>` handles share the same header offset, drop each
  // element once with the same glue, and deallocate with the same `Layout`.
  unsafe { Arc::from_raw(raw) }
}

/// Reinterprets an `Arc<[W]>` as an `Arc<[W::Inner]>` without reallocating or copying.
#[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
#[inline]
pub(crate) fn into_inner_arc_slice<W: Transparent>(values: Arc<[W]>) -> Arc<[W::Inner]> {
  const {
    assert!(size_of::<W>() == size_of::<W::Inner>());
    assert!(align_of::<W>() == align_of::<W::Inner>());
  }
  let raw = Arc::into_raw(values) as *const [W::Inner];
  // SAFETY: `raw` comes from `Arc::<[W]>::into_raw`, preserving its slice length metadata and
  // `ArcInner` provenance in the global allocator. By `Transparent` items 1 to 5, `[W]` and
  // `[W::Inner]` of the same length have identical size, alignment, validity, `UnsafeCell`
  // positions and drop glue, satisfying `Arc::from_raw` even while other `Arc<[W]>` or `Weak<[W]>`
  // pointers share the allocation.
  unsafe { Arc::from_raw(raw) }
}

/// Emits the zero-copy reference, slice, array, `Vec` and heap-slice views on a [`Transparent`]
/// wrapper type with no public bounds on its type parameters.
macro_rules! transparent_views {
  (
    impl<$($param:ident),+> $wrapper:ident<$($arg:ident),+> => $inner:ty;
    doc:
      imports = $imports:literal,
      ty = $doc_ty:literal,
      inner_ty = $doc_inner:literal,
      a = $a:literal,
      b = $b:literal,
      wrap_a = $wa:literal,
      wrap_b = $wb:literal
  ) => {
    impl<$($param),+> $wrapper<$($arg),+> {
      /// Views a shared reference to the inner value as a shared reference to `Self` without
      /// copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("const RAW: ", $doc_inner, " = ", $a, ";")]
      #[doc = concat!("const VIEW: &", $doc_ty, " = ", stringify!($wrapper), "::from_ref(&RAW);")]
      #[doc = concat!("assert_eq!(*VIEW, ", $wa, ");")]
      /// ```
      #[must_use]
      #[inline(always)]
      pub const fn from_ref(value: &$inner) -> &Self {
        crate::view::from_ref(value)
      }

      /// Views an exclusive reference to the inner value as an exclusive reference to `Self`
      /// without copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let mut value = ", $a, ";")]
      #[doc = concat!("*", stringify!($wrapper), "::from_mut(&mut value) = ", $wb, ";")]
      #[doc = concat!("assert_eq!(value, ", $b, ");")]
      /// ```
      #[must_use]
      #[inline(always)]
      pub const fn from_mut(value: &mut $inner) -> &mut Self {
        crate::view::from_mut(value)
      }

      /// Views a shared slice of inner values as a shared slice of `Self` without copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("const RAW: [", $doc_inner, "; 2] = [", $a, ", ", $b, "];")]
      #[doc = concat!(
        "const VIEW: &[",
        $doc_ty,
        "] = ",
        stringify!($wrapper),
        "::from_slice(&RAW);"
      )]
      #[doc = concat!("assert_eq!(VIEW, &[", $wa, ", ", $wb, "]);")]
      /// ```
      #[must_use]
      #[inline(always)]
      pub const fn from_slice(values: &[$inner]) -> &[Self] {
        crate::view::from_slice(values)
      }

      /// Views an exclusive slice of inner values as an exclusive slice of `Self` without copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let mut values = [", $a, ", ", $b, "];")]
      #[doc = concat!(stringify!($wrapper), "::from_slice_mut(&mut values)[0] = ", $wb, ";")]
      #[doc = concat!("assert_eq!(values, [", $b, ", ", $b, "]);")]
      /// ```
      #[must_use]
      #[inline(always)]
      pub const fn from_slice_mut(values: &mut [$inner]) -> &mut [Self] {
        crate::view::from_slice_mut(values)
      }

      /// Views a shared array reference of inner values as a shared array reference of `Self`
      /// without copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("const RAW: [", $doc_inner, "; 2] = [", $a, ", ", $b, "];")]
      #[doc = concat!(
        "const VIEW: &[",
        $doc_ty,
        "; 2] = ",
        stringify!($wrapper),
        "::from_array_ref(&RAW);"
      )]
      #[doc = concat!("assert_eq!(VIEW, &[", $wa, ", ", $wb, "]);")]
      /// ```
      #[must_use]
      #[inline(always)]
      pub const fn from_array_ref<const N: usize>(values: &[$inner; N]) -> &[Self; N] {
        crate::view::from_array_ref(values)
      }

      /// Views an exclusive array reference of inner values as an exclusive array reference of
      /// `Self` without copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let mut values = [", $a, ", ", $b, "];")]
      #[doc = concat!(stringify!($wrapper), "::from_array_mut(&mut values)[1] = ", $wa, ";")]
      #[doc = concat!("assert_eq!(values, [", $a, ", ", $a, "]);")]
      /// ```
      #[must_use]
      #[inline(always)]
      pub const fn from_array_mut<const N: usize>(values: &mut [$inner; N]) -> &mut [Self; N] {
        crate::view::from_array_mut(values)
      }

      /// Views a shared slice of `Self` as a shared slice of the inner type without copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("const WRAPPED: [", $doc_ty, "; 2] = [", $wa, ", ", $wb, "];")]
      #[doc = concat!(
        "const RAW: &[",
        $doc_inner,
        "] = ",
        stringify!($wrapper),
        "::as_inner_slice(&WRAPPED);"
      )]
      #[doc = concat!("assert_eq!(RAW, &[", $a, ", ", $b, "]);")]
      /// ```
      #[must_use]
      #[inline(always)]
      pub const fn as_inner_slice(values: &[Self]) -> &[$inner] {
        crate::view::as_inner_slice(values)
      }

      /// Views an exclusive slice of `Self` as an exclusive slice of the inner type without
      /// copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let mut values = [", $wa, ", ", $wb, "];")]
      #[doc = concat!(stringify!($wrapper), "::as_inner_slice_mut(&mut values)[0] = ", $b, ";")]
      #[doc = concat!("assert_eq!(values[0], ", $wb, ");")]
      /// ```
      #[must_use]
      #[inline(always)]
      pub const fn as_inner_slice_mut(values: &mut [Self]) -> &mut [$inner] {
        crate::view::as_inner_slice_mut(values)
      }

      /// Views a shared array reference of `Self` as a shared array reference of the inner type
      /// without copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("const WRAPPED: [", $doc_ty, "; 2] = [", $wa, ", ", $wb, "];")]
      #[doc = concat!(
        "const RAW: &[",
        $doc_inner,
        "; 2] = ",
        stringify!($wrapper),
        "::as_inner_array(&WRAPPED);"
      )]
      #[doc = concat!("assert_eq!(RAW, &[", $a, ", ", $b, "]);")]
      /// ```
      #[must_use]
      #[inline(always)]
      pub const fn as_inner_array<const N: usize>(values: &[Self; N]) -> &[$inner; N] {
        crate::view::as_inner_array(values)
      }

      /// Views an exclusive array reference of `Self` as an exclusive array reference of the inner
      /// type without copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let mut values = [", $wa, ", ", $wb, "];")]
      #[doc = concat!(stringify!($wrapper), "::as_inner_array_mut(&mut values)[1] = ", $a, ";")]
      #[doc = concat!("assert_eq!(values[1], ", $wa, ");")]
      /// ```
      #[must_use]
      #[inline(always)]
      pub const fn as_inner_array_mut<const N: usize>(values: &mut [Self; N]) -> &mut [$inner; N] {
        crate::view::as_inner_array_mut(values)
      }

      /// Converts a `Vec` of inner values into a `Vec<Self>` in place without reallocating or
      /// copying, preserving its address, length and capacity.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let values = vec![", $a, ", ", $b, "];")]
      #[doc = concat!("let wrapped = ", stringify!($wrapper), "::from_vec(values);")]
      #[doc = concat!("assert_eq!(wrapped, [", $wa, ", ", $wb, "]);")]
      /// ```
      #[cfg(any(feature = "std", feature = "alloc"))]
      #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
      #[must_use]
      #[inline]
      pub fn from_vec(values: std::vec::Vec<$inner>) -> std::vec::Vec<Self> {
        crate::view::from_vec(values)
      }

      /// Converts a `Vec<Self>` back into a `Vec` of the inner type in place without reallocating
      /// or copying, preserving its address, length and capacity.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let wrapped = vec![", $wa, ", ", $wb, "];")]
      #[doc = concat!("let values = ", stringify!($wrapper), "::into_inner_vec(wrapped);")]
      #[doc = concat!("assert_eq!(values, [", $a, ", ", $b, "]);")]
      /// ```
      #[cfg(any(feature = "std", feature = "alloc"))]
      #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
      #[must_use]
      #[inline]
      pub fn into_inner_vec(values: std::vec::Vec<Self>) -> std::vec::Vec<$inner> {
        crate::view::into_inner_vec(values)
      }

      /// Converts a `Box` slice of inner values into a `Box<[Self]>` in place without reallocating
      /// or copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let values: Box<[", $doc_inner, "]> = Box::from([", $a, ", ", $b, "]);")]
      #[doc = concat!("let wrapped = ", stringify!($wrapper), "::from_boxed_slice(values);")]
      #[doc = concat!("assert_eq!(&*wrapped, &[", $wa, ", ", $wb, "]);")]
      /// ```
      #[cfg(any(feature = "std", feature = "alloc"))]
      #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
      #[must_use]
      #[inline]
      pub fn from_boxed_slice(values: std::boxed::Box<[$inner]>) -> std::boxed::Box<[Self]> {
        crate::view::from_boxed_slice(values)
      }

      /// Converts a `Box<[Self]>` back into a `Box` slice of the inner type in place without
      /// reallocating or copying.
      ///
      /// ```
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let wrapped: Box<[", $doc_ty, "]> = Box::from([", $wa, ", ", $wb, "]);")]
      #[doc = concat!("let values = ", stringify!($wrapper), "::into_inner_boxed_slice(wrapped);")]
      #[doc = concat!("assert_eq!(&*values, &[", $a, ", ", $b, "]);")]
      /// ```
      #[cfg(any(feature = "std", feature = "alloc"))]
      #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
      #[must_use]
      #[inline]
      pub fn into_inner_boxed_slice(values: std::boxed::Box<[Self]>) -> std::boxed::Box<[$inner]> {
        crate::view::into_inner_boxed_slice(values)
      }

      /// Converts an `Rc` slice of inner values into an `Rc<[Self]>` in place without reallocating
      /// or copying, sharing the existing reference-counted allocation with any other `Rc` or
      /// `Weak` handles.
      ///
      /// ```
      /// use std::rc::Rc;
      ///
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let values: Rc<[", $doc_inner, "]> = Rc::from([", $a, ", ", $b, "]);")]
      #[doc = concat!("let wrapped = ", stringify!($wrapper), "::from_rc_slice(values);")]
      #[doc = concat!("assert_eq!(&*wrapped, &[", $wa, ", ", $wb, "]);")]
      /// ```
      #[cfg(any(feature = "std", feature = "alloc"))]
      #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
      #[must_use]
      #[inline]
      pub fn from_rc_slice(values: std::rc::Rc<[$inner]>) -> std::rc::Rc<[Self]> {
        crate::view::from_rc_slice(values)
      }

      /// Converts an `Rc<[Self]>` back into an `Rc` slice of the inner type in place without
      /// reallocating or copying, sharing the existing reference-counted allocation with any other
      /// `Rc` or `Weak` handles.
      ///
      /// ```
      /// use std::rc::Rc;
      ///
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let wrapped: Rc<[", $doc_ty, "]> = Rc::from([", $wa, ", ", $wb, "]);")]
      #[doc = concat!("let values = ", stringify!($wrapper), "::into_inner_rc_slice(wrapped);")]
      #[doc = concat!("assert_eq!(&*values, &[", $a, ", ", $b, "]);")]
      /// ```
      #[cfg(any(feature = "std", feature = "alloc"))]
      #[cfg_attr(docsrs, doc(cfg(any(feature = "std", feature = "alloc"))))]
      #[must_use]
      #[inline]
      pub fn into_inner_rc_slice(values: std::rc::Rc<[Self]>) -> std::rc::Rc<[$inner]> {
        crate::view::into_inner_rc_slice(values)
      }

      /// Converts an `Arc` slice of inner values into an `Arc<[Self]>` in place without
      /// reallocating or copying, sharing the existing atomically reference-counted allocation with
      /// any other `Arc` or `Weak` handles.
      ///
      /// ```
      /// use std::sync::Arc;
      ///
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let values: Arc<[", $doc_inner, "]> = Arc::from([", $a, ", ", $b, "]);")]
      #[doc = concat!("let wrapped = ", stringify!($wrapper), "::from_arc_slice(values);")]
      #[doc = concat!("assert_eq!(&*wrapped, &[", $wa, ", ", $wb, "]);")]
      /// ```
      #[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
      #[cfg_attr(
        docsrs,
        doc(cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr")))
      )]
      #[must_use]
      #[inline]
      pub fn from_arc_slice(values: std::sync::Arc<[$inner]>) -> std::sync::Arc<[Self]> {
        crate::view::from_arc_slice(values)
      }

      /// Converts an `Arc<[Self]>` back into an `Arc` slice of the inner type in place without
      /// reallocating or copying, sharing the existing atomically reference-counted allocation with
      /// any other `Arc` or `Weak` handles.
      ///
      /// ```
      /// use std::sync::Arc;
      ///
      #[doc = concat!("use numo::{", $imports, "};")]
      ///
      #[doc = concat!("let wrapped: Arc<[", $doc_ty, "]> = Arc::from([", $wa, ", ", $wb, "]);")]
      #[doc = concat!("let values = ", stringify!($wrapper), "::into_inner_arc_slice(wrapped);")]
      #[doc = concat!("assert_eq!(&*values, &[", $a, ", ", $b, "]);")]
      /// ```
      #[cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr"))]
      #[cfg_attr(
        docsrs,
        doc(cfg(all(any(feature = "std", feature = "alloc"), target_has_atomic = "ptr")))
      )]
      #[must_use]
      #[inline]
      pub fn into_inner_arc_slice(values: std::sync::Arc<[Self]>) -> std::sync::Arc<[$inner]> {
        crate::view::into_inner_arc_slice(values)
      }
    }
  };
}

pub(crate) use transparent_views;
