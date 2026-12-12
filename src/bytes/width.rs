//! Width relations ([`FitsBytes`], [`FillsBytes`]), optimal default storage selection
//! ([`ByteWidth`]), and byte-count type aliases ([`ByteCount`], [`ByteWidthOf`], [`FixedBytesN`],
//! [`FixedBytesArray`]) for [`FixedBytes`].

use core::ops::Shl;

use typenum::{
  B0, B1, Const, IsEqual, IsLess, IsLessOrEqual, Le, LeEq, Shleft, ToUInt, U, U3, U4, U5, U6, U7,
  U8, U16, U32, U64, U128, U8192, U65536, U4294967296, UInt, UTerm, Unsigned,
};

use super::{FixedBytes, InlineBytesRepr};
use crate::width::{Canonical, LimbArray, Limbs, TypenumNumber, WholeBytes};

pub(super) use sealed::{BytesFillOf, BytesFitOf};

use sealed::{
  ArrayBytesFit, BytesBelow2Pow32, BytesFilled, DefaultBytesArray, DefaultBytesRepr, Mod64Flag,
  NativeBytesFill, NativeBytesFit, PickWideBytesArray, TypenumByteCount,
};

mod sealed {
  use super::{FitsBytes, InlineBytesRepr};

  /// Seals [`FitsBytes`](super::FitsBytes).
  pub trait BytesFitOf<Repr> {}

  /// Seals [`FillsBytes`](super::FillsBytes).
  pub trait BytesFillOf<Repr> {}

  /// Seals [`ByteCount`](super::ByteCount).
  pub trait TypenumByteCount {}

  /// Implemented only for `B1`, the result of `Bits <= B * N` when `[L; N]` holds `Bits` bits.
  #[diagnostic::on_unimplemented(
    message = "the storage cannot hold `Bits` bits",
    label = "`Bits` is greater than the bits of the storage",
    note = "`[u8; N]` to `[u128; N]` hold `8 * N`, `16 * N`, `32 * N`, `64 * N`, and `128 * N` bits"
  )]
  pub trait ArrayBytesFit {}

  impl ArrayBytesFit for typenum::B1 {}

  /// Implemented only for `B1`, the result of `Bits < 2^32`.
  #[diagnostic::on_unimplemented(
    message = "`Bits` must be below 2^32",
    label = "`Bits` is 2^32 or more",
    note = "the number of bits is a `u32`, as the constant `BITS` is"
  )]
  pub trait BytesBelow2Pow32 {}

  impl BytesBelow2Pow32 for typenum::B1 {}

  /// Implemented only for `B1`, the result of `Bits == B * N` when `Bits` fills `[L; N]`.
  #[diagnostic::on_unimplemented(
    message = "`Bits` does not fill the storage",
    label = "`Bits` is less than the bits of the storage",
    note = "`[u8; N]` to `[u128; N]` hold `8 * N`, `16 * N`, `32 * N`, `64 * N`, and `128 * N` bits"
  )]
  pub trait BytesFilled {}

  impl BytesFilled for typenum::B1 {}

  /// Implemented only for `B1`, the result of `Bits <= B` when a native integer of `B` bits holds
  /// `Bits` bits.
  #[diagnostic::on_unimplemented(
    message = "the storage cannot hold `Bits` bits",
    label = "`Bits` is greater than the bits of the storage",
    note = "`u8` holds 8 bits, `u16` 16, `u32` 32, `u64` 64, and `u128` 128"
  )]
  pub trait NativeBytesFit {}

  impl NativeBytesFit for typenum::B1 {}

  /// Implemented only for `B1`, the result of `Bits == B` when `Bits` fills a native integer of
  /// `B` bits.
  #[diagnostic::on_unimplemented(
    message = "`Bits` does not fill the storage",
    label = "`Bits` is less than the bits of the storage",
    note = "`u8` holds 8 bits, `u16` 16, `u32` 32, `u64` 64, and `u128` 128"
  )]
  pub trait NativeBytesFill {}

  impl NativeBytesFill for typenum::B1 {}

  /// Structural divisibility-by-64 test on a canonical non-zero `typenum::UInt`: inspects only
  /// the lowest six bits in seven disjoint impls with zero recursion.
  pub trait Mod64Flag {
    /// `B1` when `Self % 64 == 0`, `B0` otherwise.
    type IsMult64;
  }

  /// Selects the default inline storage of `Self` bits (`Small` is `LeEq<Self, U128>`).
  #[diagnostic::on_unimplemented(
    message = "`{Self}` is not a `typenum` number",
    label = "the width has leading zero bits",
    note = "a `typenum` number is `UTerm` or a `UInt` whose most significant bit is `B1`"
  )]
  pub trait DefaultBytesRepr<Small>: FitsBytes<<Self as DefaultBytesRepr<Small>>::Repr> {
    /// The optimal default inline storage of `FixedBytes<Self>`.
    type Repr: InlineBytesRepr;
  }

  /// Implemented only for `B1`, the result of `Bits <= 65536`, selecting the wide array storage.
  #[diagnostic::on_unimplemented(
    message = "`FixedBytes` has a default storage only for 0 to 65536 bits",
    label = "`Bits` is greater than 65536",
    note = "a wider byte sequence names its storage, as in `FixedBytes<U100000, [u64; 2048]>`"
  )]
  pub trait DefaultBytesArray<Bits> {
    /// The selected wide array storage.
    type Array: InlineBytesRepr;
  }

  /// Picks `[u64; Bits / 64]` for multiples of 64 (or widths above 8192 bits where
  /// `Limbs<Bits, u8>` exceeds `ArraySize`'s 1024-element table) and `[u8; ceil(Bits / 8)]` for
  /// non-multiples of 64 in `129..=8192`.
  pub trait PickWideBytesArray<Bits> {
    /// The selected wide array storage.
    type Array: InlineBytesRepr;
  }
}

/// Marks that `Repr` has capacity for at least `Self` bits (`0 <= Self <= 8 * size_of::<Inline>()`
/// and `Self < 2^32`).
///
/// `u8` holds up to 8 bits, `u16` up to 16, `u32` up to 32, `u64` up to 64, and `u128` up to 128.
/// The arrays `[u8; N]`, `[u16; N]`, `[u32; N]`, `[u64; N]` and `[u128; N]` (and their heap
/// pointers `Box<[L; N]>`, `Rc<[L; N]>`, `Arc<[L; N]>`, and `triomphe::Arc<[L; N]>`) hold up to
/// `8 * N`, `16 * N`, `32 * N`, `64 * N` and `128 * N` bits for every `N` where `Const<N>:
/// ToUInt`. This trait is sealed and cannot be implemented outside this crate.
#[diagnostic::on_unimplemented(
  message = "the storage cannot hold `Bits` bits",
  label = "`Bits` is not known to fit in the storage",
  note = "add a `FitsBytes<Repr>` bound on `Bits`"
)]
pub trait FitsBytes<Repr>: Unsigned + Canonical + BytesFitOf<Repr> {}

impl<B, R> FitsBytes<R> for B where B: Unsigned + Canonical + BytesFitOf<R> {}

/// Marks that `Self` bits fill `Repr`'s inline storage completely (`Self == 8 *
/// size_of::<Inline>()`), so every bit pattern of the storage is a valid canonical value.
///
/// For `[u8; N]`, this unlocks [`Deref<Target = [u8; N]>`](core::ops::Deref),
/// [`DerefMut`](core::ops::DerefMut), mutable byte-slice access, and `Borrow<[u8]>` /
/// `Borrow<[u8; N]>`, guaranteeing that safe code can never set unused high padding bits on
/// partial-width types. This trait is sealed and cannot be implemented outside this crate.
#[diagnostic::on_unimplemented(
  message = "`Bits` must fill the storage exactly",
  label = "`Bits` is not known to fill the storage",
  note = "add a `FillsBytes<Repr>` bound on `Bits`"
)]
pub trait FillsBytes<Repr>: FitsBytes<Repr> + WholeBytes + BytesFillOf<Repr> {}

impl<B, R> FillsBytes<R> for B where B: FitsBytes<R> + WholeBytes + BytesFillOf<R> {}

/// Maps a [`typenum`] bit width (`0..=65536`) to the optimal default inline storage of
/// [`FixedBytes<Self>`](FixedBytes).
///
/// | Bits | `Repr` |
/// |---|---|
/// | `0` | `[u8; 0]` |
/// | `1..=8` | `u8` |
/// | `9..=16` | `u16` |
/// | `17..=32` | `u32` |
/// | `33..=64` | `u64` |
/// | `65..=128` | `u128` |
/// | `129..=65536` (`Bits % 64 == 0`) | `[u64; Bits / 64]` |
/// | `129..=8192` (`Bits % 64 != 0`) | `[u8; ceil(Bits / 8)]` |
/// | `8193..=65536` (`Bits % 64 != 0`) | `[u64; ceil(Bits / 64)]` |
///
/// Above 128 bits, multiples of 64 (such as 192, 256, 384, 512 and 2048 bits) select `[u64; N]`
/// for fast word-wise equality, ordering, hashing and bitwise operations with zero padding bytes,
/// while non-multiples of 64 up to 8192 bits (such as 160, 224, 264 and 520 bits) select
/// `[u8; ceil(Bits / 8)]` for zero padding bytes, alignment 1, and direct `&[u8; N]` access.
/// Beyond 8192 bits, `Limbs<Bits, u8>` exceeds [`ArraySize`](crate::ArraySize)'s 1024-element
/// limit, so non-multiples of 64 fall back to `[u64; ceil(Bits / 64)]`.
///
/// This trait is sealed and cannot be implemented outside this crate.
#[diagnostic::on_unimplemented(
  message = "`FixedBytes` has a default storage only for 0 to 65536 bits",
  label = "`Bits` is not known to be from 0 to 65536",
  note = "generic code adds `B: ByteWidth`, as in `fn f<B: ByteWidth>(x: FixedBytes<B>)`",
  note = "or names the storage explicitly, as in `FixedBytes<B, [u64; 4]>`"
)]
pub trait ByteWidth: TypenumNumber + FitsBytes<<Self as ByteWidth>::Repr> {
  /// The optimal default inline storage of [`FixedBytes<Self>`](FixedBytes).
  type Repr: InlineBytesRepr;
}

/// Maps a `const N: usize` byte count (`0..=8192` where `Const<N>: ToUInt`) to its [`typenum`]
/// bit width `8 * N`.
///
/// This bridges byte-indexed APIs (`FixedBytesN<20>`, `FixedBytesN<32>`, `FixedBytesArray<32>`)
/// with bit-indexed [`FixedBytes<Bits>`](FixedBytes) without wrapper types: `FixedBytesN<20>` is
/// the exact same type as [`B160`](crate::B160), and `FixedBytesN<32>` is the exact same type as
/// [`B256`](crate::B256). This trait is sealed and cannot be implemented outside this crate.
#[diagnostic::on_unimplemented(
  message = "`{Self}` does not map to a supported `FixedBytes` byte length",
  note = "`typenum::Const<N>` supports every `N` in `0..=1024` and powers of two up to `8192`",
  note = "for other widths above 1024 bytes, pass a `typenum` bit count to `FixedBytes<Bits>`"
)]
pub trait ByteCount: TypenumByteCount {
  /// The bit width `8 * N`, guaranteed to satisfy [`ByteWidth`] and [`WholeBytes`].
  type Bits: ByteWidth + WholeBytes;
}

impl<const N: usize> TypenumByteCount for Const<N> {}

impl<const N: usize> ByteCount for Const<N>
where
  Const<N>: ToUInt,
  U<N>: Shl<U3>,
  Shleft<U<N>, U3>: ByteWidth + WholeBytes,
{
  type Bits = Shleft<U<N>, U3>;
}

/// The [`typenum`] bit width `8 * N` for `N` bytes.
pub type ByteWidthOf<const N: usize> = <Const<N> as ByteCount>::Bits;

/// [`FixedBytes`] of `N` bytes (`8 * N` bits), using the optimal default storage (`Repr`) by
/// default.
///
/// `FixedBytesN<20>` is identical to [`B160`](crate::B160) (`FixedBytes<U160, [u8; 20]>`) and
/// `FixedBytesN<32>` is identical to [`B256`](crate::B256) (`FixedBytes<U256, [u64; 4]>`).
pub type FixedBytesN<const N: usize, Repr = <ByteWidthOf<N> as ByteWidth>::Repr> =
  FixedBytes<ByteWidthOf<N>, Repr>;

/// [`FixedBytes`] of `N` bytes explicitly pinned to wire-aligned `[u8; N]` storage.
pub type FixedBytesArray<const N: usize> = FixedBytes<ByteWidthOf<N>, [u8; N]>;

macro_rules! native_bytes_fit {
  ($($native:ident: $max:ident);+ $(;)?) => {$(
    impl<B> BytesFitOf<$native> for B
    where
      B: IsLessOrEqual<$max>,
      LeEq<B, $max>: NativeBytesFit,
    {
    }

    impl<B> BytesFillOf<$native> for B
    where
      B: IsEqual<$max>,
      <B as IsEqual<$max>>::Output: NativeBytesFill,
    {
    }
  )+};
}

native_bytes_fit!(
  u8: U8;
  u16: U16;
  u32: U32;
  u64: U64;
  u128: U128;
);

macro_rules! array_bytes_fit {
  ($($limb:ident: $bits_log2:ident);+ $(;)?) => {$(
    impl<B, const N: usize> BytesFitOf<[$limb; N]> for B
    where
      B: IsLessOrEqual<Shleft<U<N>, $bits_log2>> + IsLess<U4294967296>,
      Const<N>: ToUInt,
      U<N>: Shl<$bits_log2>,
      LeEq<B, Shleft<U<N>, $bits_log2>>: ArrayBytesFit,
      Le<B, U4294967296>: BytesBelow2Pow32,
    {
    }

    impl<B, const N: usize> BytesFillOf<[$limb; N]> for B
    where
      B: IsEqual<Shleft<U<N>, $bits_log2>>,
      Const<N>: ToUInt,
      U<N>: Shl<$bits_log2>,
      <B as IsEqual<Shleft<U<N>, $bits_log2>>>::Output: BytesFilled,
    {
    }
  )+};
}

array_bytes_fit!(
  u8: U3;
  u16: U4;
  u32: U5;
  u64: U6;
  u128: U7;
);

// Seven disjoint structural impls inspecting the six lowest binary digits of `UInt<..., bit>`:
// one for `...000000` (multiple of 64) and six for the lowest set bit at positions 0..=5.
impl<U> Mod64Flag for UInt<U, B1> {
  type IsMult64 = B0;
}

impl<U> Mod64Flag for UInt<UInt<U, B1>, B0> {
  type IsMult64 = B0;
}

impl<U> Mod64Flag for UInt<UInt<UInt<U, B1>, B0>, B0> {
  type IsMult64 = B0;
}

impl<U> Mod64Flag for UInt<UInt<UInt<UInt<U, B1>, B0>, B0>, B0> {
  type IsMult64 = B0;
}

impl<U> Mod64Flag for UInt<UInt<UInt<UInt<UInt<U, B1>, B0>, B0>, B0>, B0> {
  type IsMult64 = B0;
}

impl<U> Mod64Flag for UInt<UInt<UInt<UInt<UInt<UInt<U, B1>, B0>, B0>, B0>, B0>, B0> {
  type IsMult64 = B0;
}

impl<U> Mod64Flag for UInt<UInt<UInt<UInt<UInt<UInt<U, B0>, B0>, B0>, B0>, B0>, B0> {
  type IsMult64 = B1;
}

impl ByteWidth for UTerm {
  type Repr = [u8; 0];
}

impl<U, X> ByteWidth for UInt<U, X>
where
  Self: Canonical + IsLessOrEqual<U128> + DefaultBytesRepr<LeEq<Self, U128>>,
{
  type Repr = <Self as DefaultBytesRepr<LeEq<Self, U128>>>::Repr;
}

impl<B> DefaultBytesRepr<B0> for B
where
  B: IsLessOrEqual<U65536>,
  LeEq<B, U65536>: DefaultBytesArray<B>,
  B: FitsBytes<<LeEq<B, U65536> as DefaultBytesArray<B>>::Array>,
{
  type Repr = <LeEq<B, U65536> as DefaultBytesArray<B>>::Array;
}

impl<B> DefaultBytesArray<B> for B1
where
  B: Mod64Flag + IsLessOrEqual<U8192>,
  (B::IsMult64, LeEq<B, U8192>): PickWideBytesArray<B>,
{
  type Array = <(B::IsMult64, LeEq<B, U8192>) as PickWideBytesArray<B>>::Array;
}

impl<B, F> PickWideBytesArray<B> for (B1, F)
where
  u64: LimbArray<B>,
  Limbs<B, u64>: InlineBytesRepr,
{
  type Array = Limbs<B, u64>;
}

impl<B> PickWideBytesArray<B> for (B0, B1)
where
  u8: LimbArray<B>,
  Limbs<B, u8>: InlineBytesRepr,
{
  type Array = Limbs<B, u8>;
}

impl<B> PickWideBytesArray<B> for (B0, B0)
where
  u64: LimbArray<B>,
  Limbs<B, u64>: InlineBytesRepr,
{
  type Array = Limbs<B, u64>;
}

macro_rules! impl_small_byte_width {
  ($($bits:ident => $repr:ident),+ $(,)?) => {$(
    impl DefaultBytesRepr<B1> for typenum::consts::$bits {
      type Repr = $repr;
    }
  )+};
}

impl_small_byte_width!(
  U1 => u8, U2 => u8, U3 => u8, U4 => u8, U5 => u8, U6 => u8, U7 => u8, U8 => u8,
  U9 => u16, U10 => u16, U11 => u16, U12 => u16, U13 => u16, U14 => u16, U15 => u16, U16 => u16,
  U17 => u32, U18 => u32, U19 => u32, U20 => u32, U21 => u32, U22 => u32, U23 => u32, U24 => u32,
  U25 => u32, U26 => u32, U27 => u32, U28 => u32, U29 => u32, U30 => u32, U31 => u32, U32 => u32,
  U33 => u64, U34 => u64, U35 => u64, U36 => u64, U37 => u64, U38 => u64, U39 => u64, U40 => u64,
  U41 => u64, U42 => u64, U43 => u64, U44 => u64, U45 => u64, U46 => u64, U47 => u64, U48 => u64,
  U49 => u64, U50 => u64, U51 => u64, U52 => u64, U53 => u64, U54 => u64, U55 => u64, U56 => u64,
  U57 => u64, U58 => u64, U59 => u64, U60 => u64, U61 => u64, U62 => u64, U63 => u64, U64 => u64,
  U65 => u128, U66 => u128, U67 => u128, U68 => u128, U69 => u128, U70 => u128, U71 => u128,
  U72 => u128, U73 => u128, U74 => u128, U75 => u128, U76 => u128, U77 => u128, U78 => u128,
  U79 => u128, U80 => u128, U81 => u128, U82 => u128, U83 => u128, U84 => u128, U85 => u128,
  U86 => u128, U87 => u128, U88 => u128, U89 => u128, U90 => u128, U91 => u128, U92 => u128,
  U93 => u128, U94 => u128, U95 => u128, U96 => u128, U97 => u128, U98 => u128, U99 => u128,
  U100 => u128, U101 => u128, U102 => u128, U103 => u128, U104 => u128, U105 => u128,
  U106 => u128, U107 => u128, U108 => u128, U109 => u128, U110 => u128, U111 => u128,
  U112 => u128, U113 => u128, U114 => u128, U115 => u128, U116 => u128, U117 => u128,
  U118 => u128, U119 => u128, U120 => u128, U121 => u128, U122 => u128, U123 => u128,
  U124 => u128, U125 => u128, U126 => u128, U127 => u128, U128 => u128,
);
