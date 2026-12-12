use core::any::TypeId;

use typenum::U;

use super::*;
use crate::{NonZeroOf, TryNewError};

/// Checks what every non-zero alias has in common: it is `NonZeroOf` the integer alias, the
/// non-zero integer of the default storage and the one of `$storage`, it has the width of the
/// integer alias, and it takes its space.
macro_rules! check_nonzero {
  ($kind:ident, $name:ident, $nonzero:ident, $bits:tt, $storage:ty) => {
    assert_eq!(TypeId::of::<$nonzero>(), TypeId::of::<NonZeroOf<$name>>());
    assert_eq!(TypeId::of::<$nonzero>(), TypeId::of::<$kind<U<$bits>>>());
    assert_eq!(
      TypeId::of::<$nonzero>(),
      TypeId::of::<$kind<U<$bits>, $storage>>()
    );
    assert_eq!(<$nonzero>::BITS, $bits);
    assert_eq!(size_of::<$nonzero>(), size_of::<$name>());
  };
}

/// Checks an unsigned non-zero alias: its limits are one and the largest value of the integer
/// alias.
macro_rules! check_nonzero_unsigned {
  ($name:ident, $nonzero:ident, $bits:tt, $storage:ty) => {
    check_nonzero!(NonZeroUint, $name, $nonzero, $bits, $storage);
    assert_eq!(<$nonzero>::MIN.get(), <$name>::ONE);
    assert_eq!(<$nonzero>::MAX.get(), <$name>::MAX);
  };
}

/// Checks a signed non-zero alias of two bits or more: its limits are those of the integer alias.
macro_rules! check_nonzero_signed {
  ($name:ident, $nonzero:ident, $bits:tt, $storage:ty) => {
    check_nonzero!(NonZeroInt, $name, $nonzero, $bits, $storage);
    assert_eq!(<$nonzero>::MIN.get(), <$name>::MIN);
    assert_eq!(<$nonzero>::MAX.get(), <$name>::MAX);
  };
}

/// Checks the aliases of one native integer: each is `Uint<U<bits>>` or `Int<U<bits>>`, the default
/// storage of its width, stored in the native integer, with the limits of its width, and its
/// non-zero alias is stored in the `NonZero` of that native integer, whose niche `Option` takes.
macro_rules! test_aliases {
  ($($sign:ident $repr:ident: $($name:ident $nonzero:ident = $bits:tt),+;)+) => {$(
    #[test]
    fn $repr() {
      $(
        test_aliases!(@alias $sign $repr $name $bits);
        test_aliases!(@nonzero $sign $repr $name $nonzero $bits);
        assert_eq!(size_of::<Option<$nonzero>>(), size_of::<$name>());
      )+
    }
  )+};
  (@alias unsigned $repr:ident $name:ident $bits:tt) => {
    assert_eq!(TypeId::of::<$name>(), TypeId::of::<Uint<U<$bits>>>());
    assert_eq!(TypeId::of::<$name>(), TypeId::of::<Uint<U<$bits>, $repr>>());
    assert_eq!(<$name>::BITS, $bits);
    assert_eq!(size_of::<$name>(), size_of::<$repr>());
    assert_eq!(<$name>::MIN.value(), 0);
    assert_eq!(<$name>::MAX.value() as u128, (1 << $bits) - 1);
  };
  (@alias signed $repr:ident $name:ident $bits:tt) => {
    assert_eq!(TypeId::of::<$name>(), TypeId::of::<Int<U<$bits>>>());
    assert_eq!(TypeId::of::<$name>(), TypeId::of::<Int<U<$bits>, $repr>>());
    assert_eq!(<$name>::BITS, $bits);
    assert_eq!(size_of::<$name>(), size_of::<$repr>());
    assert_eq!(<$name>::MIN.value() as i128, -(1 << ($bits - 1)));
    assert_eq!(<$name>::MAX.value() as i128, (1 << ($bits - 1)) - 1);
  };
  (@nonzero unsigned $repr:ident $name:ident $nonzero:ident $bits:tt) => {
    check_nonzero_unsigned!($name, $nonzero, $bits, core::num::NonZero<$repr>);
  };
  // One signed bit holds -1 and 0, so its only non-zero value is both limits.
  (@nonzero signed $repr:ident $name:ident $nonzero:ident 1) => {
    check_nonzero!(NonZeroInt, $name, $nonzero, 1, core::num::NonZero<$repr>);
    assert_eq!(<$nonzero>::MIN.get().value(), -1);
    assert_eq!(<$nonzero>::MAX.get().value(), -1);
  };
  (@nonzero signed $repr:ident $name:ident $nonzero:ident $bits:tt) => {
    check_nonzero_signed!($name, $nonzero, $bits, core::num::NonZero<$repr>);
  };
}

native_alias_table!(test_aliases);

/// The aliases in constant contexts, with the layout of their native integers.
#[test]
fn native_aliases_are_const_and_native_sized() {
  const SEVEN: u7 = u7::new(100);
  const REJECTED: Result<i7, TryNewError> = i7::try_new(-65);
  const LARGEST: u128 = u100::MAX.value();
  const SIGN: i8 = i1::MIN.value();
  const QUERIES: [bool; 3] = [
    SEVEN.is_zero(),
    i1::MIN.is_negative(),
    i127::MAX.is_positive(),
  ];

  assert_eq!(SEVEN.value(), 100);
  assert_eq!(
    REJECTED,
    Err(TryNewError::new(7)),
    "-65 needs 8 bits, more than 7"
  );
  assert_eq!(LARGEST, (1 << 100) - 1);
  assert_eq!(SIGN, -1);
  assert_eq!(QUERIES, [false, true, true]);
  assert_eq!(size_of::<Option<u7>>(), 2);
  assert_eq!(size_of::<i24>(), size_of::<i32>());
  assert_eq!(align_of::<u100>(), align_of::<u128>());
}

/// `u0` and `i0`, zero bits in their default storage, `[u64; 0]`: they hold only zero and take no
/// space, in constant contexts too.
#[test]
fn zero_bit_aliases() {
  const FILLED: u0 = u0::from_limbs([]);
  const LIMBS: [u64; 0] = i0::MIN.to_limbs();
  const QUERIES: [bool; 3] = [
    i0::ZERO.is_negative(),
    i0::ZERO.is_positive(),
    u0::ZERO.is_zero(),
  ];

  assert_eq!(TypeId::of::<u0>(), TypeId::of::<Uint<U0>>());
  assert_eq!(TypeId::of::<u0>(), TypeId::of::<Uint<U0, [u64; 0]>>());
  assert_eq!(TypeId::of::<i0>(), TypeId::of::<Int<U0>>());
  assert_eq!(TypeId::of::<i0>(), TypeId::of::<Int<U0, [u64; 0]>>());
  assert_eq!([u0::BITS, i0::BITS], [0; 2]);
  assert_eq!(FILLED, u0::MAX);
  assert_eq!(LIMBS, i0::MAX.to_limbs());
  assert_eq!(QUERIES, [false, false, true]);
  assert_eq!(
    [size_of::<u0>(), size_of::<i0>(), size_of::<[u0; 100]>()],
    [0; 3]
  );
  // The alignment of `[u64; 0]`, which `None` takes as its size.
  assert_eq!(align_of::<u0>(), align_of::<u64>());
  assert_eq!(size_of::<Option<u0>>(), align_of::<u64>());
}

/// The most limbs of an alias in `wide_alias_table!`.
const MOST_LIMBS: usize = 16;

/// The limbs that have exactly the bits below `count` set, least significant limb first.
fn limbs_with_low_bits(count: usize, limbs: usize) -> [u64; MOST_LIMBS] {
  let mut out = [0; MOST_LIMBS];
  for bit in 0..count.min(64 * limbs) {
    out[bit / 64] |= 1 << (bit % 64);
  }
  out
}

/// The limbs that have exactly the bits from `first` up set, within `limbs` limbs.
fn limbs_with_high_bits(first: usize, limbs: usize) -> [u64; MOST_LIMBS] {
  let mut out = [0; MOST_LIMBS];
  for bit in first..64 * limbs {
    out[bit / 64] |= 1 << (bit % 64);
  }
  out
}

/// Checks the limits of an unsigned alias of `bits` bits: zero, and the `bits` low bits set.
fn check_unsigned_limits(min: &[u64], max: &[u64], bits: usize) {
  let limbs = min.len();
  assert_eq!(max.len(), limbs);
  assert_eq!(min, &[0; MOST_LIMBS][..limbs], "{bits} bits: MIN");
  assert_eq!(
    max,
    &limbs_with_low_bits(bits, limbs)[..limbs],
    "{bits} bits: MAX"
  );
}

/// Checks the limits of a signed alias of `bits` bits in two's complement: `MAX` has the bits below
/// the sign bit set and `MIN` has the sign bit and every bit above it set.
fn check_signed_limits(min: &[u64], max: &[u64], bits: usize) {
  let limbs = min.len();
  assert_eq!(max.len(), limbs);
  assert_eq!(
    min,
    &limbs_with_high_bits(bits - 1, limbs)[..limbs],
    "{bits} bits: MIN"
  );
  assert_eq!(
    max,
    &limbs_with_low_bits(bits - 1, limbs)[..limbs],
    "{bits} bits: MAX"
  );
}

/// Checks the aliases from 129 to 1024 bits: each is `Uint<U<bits>>` or `Int<U<bits>>`, the default
/// storage of its width, stored in `ceil(bits / 64)` limbs of 64 bits, with the limits of its
/// width, and its non-zero alias is the non-zero integer of that storage.
macro_rules! test_wide_aliases {
  ($(
    $unsigned:ident $signed:ident $nonzero_unsigned:ident $nonzero_signed:ident:
      $constant:ident, $bits:tt, $limbs:tt;
  )+) => {
    #[test]
    fn wide_unsigned_aliases() {$(
      assert_eq!(TypeId::of::<$unsigned>(), TypeId::of::<Uint<U<$bits>>>());
      assert_eq!(TypeId::of::<$unsigned>(), TypeId::of::<Uint<U<$bits>, [u64; $limbs]>>());
      assert_eq!(<$unsigned>::BITS, $bits);
      assert_eq!(size_of::<$unsigned>(), 8 * $limbs);
      check_unsigned_limits(&<$unsigned>::MIN.to_limbs(), &<$unsigned>::MAX.to_limbs(), $bits);
      check_nonzero_unsigned!($unsigned, $nonzero_unsigned, $bits, [u64; $limbs]);
    )+}

    #[test]
    fn wide_signed_aliases() {$(
      assert_eq!(TypeId::of::<$signed>(), TypeId::of::<Int<U<$bits>>>());
      assert_eq!(TypeId::of::<$signed>(), TypeId::of::<Int<U<$bits>, [u64; $limbs]>>());
      assert_eq!(<$signed>::BITS, $bits);
      assert_eq!(size_of::<$signed>(), 8 * $limbs);
      check_signed_limits(&<$signed>::MIN.to_limbs(), &<$signed>::MAX.to_limbs(), $bits);
      check_nonzero_signed!($signed, $nonzero_signed, $bits, [u64; $limbs]);
    )+}
  };
}

wide_alias_table!(test_wide_aliases);

/// The wide aliases in constant contexts, with the layout of their limbs.
#[test]
fn wide_aliases_are_const_and_limb_sized() {
  const TOP: [u64; 3] = u129::MAX.to_limbs();
  const ALL: [u64; 3] = u144::MAX.to_limbs();
  const FULL: [u64; 3] = u192::MAX.to_limbs();
  const ZERO: bool = u160::MIN.is_zero();
  const SIGN: [u64; 16] = i1023::MIN.to_limbs();
  const NEGATIVE: bool = i129::MIN.is_negative();

  assert_eq!(TOP, [u64::MAX, u64::MAX, 1]);
  assert_eq!(ALL, [u64::MAX, u64::MAX, 0xffff]);
  assert_eq!(FULL, [u64::MAX; 3]);
  assert_eq!(SIGN[..15], [0; 15]);
  assert_eq!(SIGN[15], 3 << 62);
  assert_eq!([ZERO, NEGATIVE], [true, true]);
  assert_eq!(size_of::<u129>(), 24);
  assert_eq!(size_of::<i1023>(), 128);
  assert_eq!(align_of::<u144>(), align_of::<u64>());
}

/// The non-zero aliases of 2048 and 4096 bits, which are written out beside `u2048` and `u4096`.
#[test]
fn huge_nonzero_aliases() {
  check_nonzero_unsigned!(u2048, NonZeroU2048, 2048, [u64; 32]);
  check_nonzero_unsigned!(u4096, NonZeroU4096, 4096, [u64; 64]);
  check_nonzero_signed!(i2048, NonZeroI2048, 2048, [u64; 32]);
  check_nonzero_signed!(i4096, NonZeroI4096, 4096, [u64; 64]);
}

/// The eighteen [`FixedBits`] aliases `b0` to `b4096`: each is `FixedBits<U<bits>>` in the default
/// storage of its width, with the expected `BITS`, `BYTES`, `ZERO`, size and alignment.
#[test]
fn fixed_bits_aliases() {
  macro_rules! check_bits_alias {
    ($($alias:ident: $width:ty, $bits:literal, $bytes:literal, $storage:ty);+ $(;)?) => {$({
      assert_eq!(TypeId::of::<$alias>(), TypeId::of::<FixedBits<$width>>());
      assert_eq!(TypeId::of::<$alias>(), TypeId::of::<FixedBits<$width, $storage>>());
      assert_eq!(<$alias>::BITS, $bits);
      assert_eq!(<$alias>::BYTES, $bytes);
      assert_eq!(size_of::<$alias>(), size_of::<$storage>());
      assert_eq!(align_of::<$alias>(), align_of::<$storage>());
      const ZERO: $alias = <$alias>::ZERO;
      assert_eq!(ZERO, <$alias>::default());
    })+};
  }

  check_bits_alias!(
    b0: U0, 0, 0, [u64; 0];
    b1: U1, 1, 1, u8;
    b8: U8, 8, 1, u8;
    b16: U16, 16, 2, u16;
    b32: U32, 32, 4, u32;
    b64: U64, 64, 8, u64;
    b128: U128, 128, 16, u128;
    b160: U160, 160, 20, [u64; 3];
    b192: U192, 192, 24, [u64; 3];
    b256: U256, 256, 32, [u64; 4];
    b320: U320, 320, 40, [u64; 5];
    b384: U384, 384, 48, [u64; 6];
    b448: U448, 448, 56, [u64; 7];
    b512: U512, 512, 64, [u64; 8];
    b768: U768, 768, 96, [u64; 12];
    b1024: U1024, 1024, 128, [u64; 16];
    b2048: U2048, 2048, 256, [u64; 32];
    b4096: U4096, 4096, 512, [u64; 64];
  );
}

/// The twenty-nine [`FixedBytes`] aliases `B8` to `B2048`: each matches `FixedBytes<U*>`,
/// `FixedBytes<U*, Repr>`, and `FixedBytesN<BYTES>`, while `B0` and `B1` are omitted so
/// `typenum::B0` and `typenum::B1` never collide under glob imports.
#[test]
fn fixed_bytes_aliases() {
  use crate::FixedBytesN;

  macro_rules! check_bytes_alias {
    ($($alias:ident: $width:ty, $bits:literal, $bytes:literal, $storage:ty);+ $(;)?) => {$({
      assert_eq!(TypeId::of::<$alias>(), TypeId::of::<FixedBytes<$width>>());
      assert_eq!(TypeId::of::<$alias>(), TypeId::of::<FixedBytes<$width, $storage>>());
      assert_eq!(TypeId::of::<$alias>(), TypeId::of::<FixedBytesN<$bytes>>());
      assert_eq!(<$alias>::BITS, $bits);
      assert_eq!(<$alias>::BYTES, $bytes);
      assert_eq!(size_of::<$alias>(), size_of::<$storage>());
      assert_eq!(align_of::<$alias>(), align_of::<$storage>());
      const ZERO: $alias = <$alias>::ZERO;
      assert_eq!(ZERO, <$alias>::default());
    })+};
  }

  check_bytes_alias!(
    B8: U8, 8, 1, u8;
    B16: U16, 16, 2, u16;
    B24: U24, 24, 3, u32;
    B32: U32, 32, 4, u32;
    B40: U40, 40, 5, u64;
    B48: U48, 48, 6, u64;
    B56: U56, 56, 7, u64;
    B64: U64, 64, 8, u64;
    B72: U72, 72, 9, u128;
    B80: U80, 80, 10, u128;
    B88: U88, 88, 11, u128;
    B96: U96, 96, 12, u128;
    B104: U104, 104, 13, u128;
    B112: U112, 112, 14, u128;
    B120: U120, 120, 15, u128;
    B128: U128, 128, 16, u128;
    B160: U160, 160, 20, [u8; 20];
    B192: U192, 192, 24, [u64; 3];
    B224: U224, 224, 28, [u8; 28];
    B256: U256, 256, 32, [u64; 4];
    B264: U264, 264, 33, [u8; 33];
    B320: U320, 320, 40, [u64; 5];
    B384: U384, 384, 48, [u64; 6];
    B448: U448, 448, 56, [u64; 7];
    B512: U512, 512, 64, [u64; 8];
    B520: U520, 520, 65, [u8; 65];
    B768: U768, 768, 96, [u64; 12];
    B1024: U1024, 1024, 128, [u64; 16];
    B2048: U2048, 2048, 256, [u64; 32];
  );

  // Glob importing both crate root and `typenum` keeps `B0` and `B1` unambiguous.
  {
    use crate::{typenum::*, *};
    assert_eq!(TypeId::of::<B0>(), TypeId::of::<typenum::B0>());
    assert_eq!(TypeId::of::<B1>(), TypeId::of::<typenum::B1>());
    let _ = B256::ZERO;
    let _ = H256::ZERO;
  }
}

/// The twenty-five [`FixedHash`] aliases `H1` to `H2048`: each matches `FixedHash<U*>` and
/// `FixedHash<U*, Repr>`, and every whole-byte alias unifies with `HashBytes<BYTES>`.
#[test]
fn fixed_hash_aliases() {
  use crate::{HashBytes, HashBytesArray};

  macro_rules! check_hash_alias {
    ($($alias:ident: $width:ty, $bits:literal, $bytes:literal, $storage:ty);+ $(;)?) => {$({
      assert_eq!(TypeId::of::<$alias>(), TypeId::of::<FixedHash<$width>>());
      assert_eq!(TypeId::of::<$alias>(), TypeId::of::<FixedHash<$width, $storage>>());
      assert_eq!(<$alias>::BITS, $bits);
      assert_eq!(<$alias>::BYTES, $bytes);
      assert_eq!(size_of::<$alias>(), size_of::<$storage>());
      assert_eq!(align_of::<$alias>(), align_of::<$storage>());
      const ZERO: $alias = <$alias>::ZERO;
      assert_eq!(ZERO, <$alias>::default());
    })+};
  }

  macro_rules! check_whole_hash_alias {
    ($($alias:ident: $width:ty, $bits:literal, $bytes:literal, $storage:ty);+ $(;)?) => {$({
      check_hash_alias!($alias: $width, $bits, $bytes, $storage);
      assert_eq!(TypeId::of::<$alias>(), TypeId::of::<HashBytes<$bytes>>());
    })+};
  }

  check_hash_alias!(
    H1: U1, 1, 1, u8;
    H20: U20, 20, 3, u32;
  );

  check_whole_hash_alias!(
    H8: U8, 8, 1, u8;
    H16: U16, 16, 2, u16;
    H24: U24, 24, 3, u32;
    H32: U32, 32, 4, u32;
    H40: U40, 40, 5, u64;
    H48: U48, 48, 6, u64;
    H56: U56, 56, 7, u64;
    H64: U64, 64, 8, u64;
    H96: U96, 96, 12, u128;
    H128: U128, 128, 16, u128;
    H160: U160, 160, 20, [u8; 20];
    H192: U192, 192, 24, [u64; 3];
    H224: U224, 224, 28, [u8; 28];
    H256: U256, 256, 32, [u64; 4];
    H264: U264, 264, 33, [u8; 33];
    H320: U320, 320, 40, [u64; 5];
    H384: U384, 384, 48, [u64; 6];
    H448: U448, 448, 56, [u64; 7];
    H512: U512, 512, 64, [u64; 8];
    H520: U520, 520, 65, [u8; 65];
    H768: U768, 768, 96, [u64; 12];
    H1024: U1024, 1024, 128, [u64; 16];
    H2048: U2048, 2048, 256, [u64; 32];
  );

  assert_eq!(TypeId::of::<HashBytes<20>>(), TypeId::of::<H160>());
  assert_eq!(TypeId::of::<HashBytes<32>>(), TypeId::of::<H256>());
  assert_eq!(
    TypeId::of::<HashBytesArray<32>>(),
    TypeId::of::<FixedHash<U256, [u8; 32]>>()
  );
  assert_eq!(TypeId::of::<HashBytesArray<20>>(), TypeId::of::<H160>());
}
