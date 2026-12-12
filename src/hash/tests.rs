use core::{
  any::TypeId,
  borrow::{Borrow, BorrowMut},
  fmt::Write as _,
  hash::{Hash, Hasher},
  mem::{align_of, size_of},
  ops::DerefMut,
};
use std::{
  collections::{BTreeMap, HashMap, hash_map::DefaultHasher},
  format,
  string::{String, ToString},
  vec,
};

use typenum::{U0, U7, U8, U12, U16, U20, U32, U64, U128, U130, U256};

use super::*;
use crate::{
  B8, B16, B32, B64, B72, B160, B256, B2048, H1, H8, H16, H20, H32, H64, H128, H160, H256, H264,
  H512, H520, H2048, b, h, i256, u256, web3,
};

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

fn std_hash_of<T: Hash + ?Sized>(value: &T) -> u64 {
  let mut hasher = DefaultHasher::new();
  value.hash(&mut hasher);
  hasher.finish()
}

#[test]
fn unbounded_struct_layout_and_bridges() {
  struct Holder<B, R>(FixedHash<B, R>);

  let h_zero = Holder(FixedHash::<U0>::ZERO);
  assert_eq!(size_of::<FixedHash<U0>>(), 0);
  assert_eq!(align_of::<FixedHash<U0>>(), 1);
  assert!(h_zero.0.is_zero());

  assert_eq!(size_of::<H160>(), 20);
  assert_eq!(align_of::<H160>(), 1);
  assert_eq!(size_of::<H256>(), 32);
  assert_eq!(align_of::<H256>(), align_of::<[u64; 4]>());
  assert_eq!(size_of::<H264>(), 33);
  assert_eq!(align_of::<H264>(), 1);
  assert_eq!(size_of::<H520>(), 65);
  assert_eq!(align_of::<H520>(), 1);

  const RAW_B: B32 = b!("0xa905_9cbb");
  const H_FROM_B: H32 = FixedHash::from_fixed_bytes(RAW_B);
  const REF_B: &B32 = H_FROM_B.as_fixed_bytes();
  assert_eq!(*REF_B, RAW_B);

  let mut h_val = H_FROM_B;
  *h_val.as_fixed_bytes_mut() = b!(0x1234_5678);
  assert_eq!(h_val.into_fixed_bytes(), b!(0x1234_5678));

  let via_from: H32 = RAW_B.into();
  let back_b: B32 = via_from.into();
  assert_eq!(back_b, RAW_B);

  let mut borrowed = via_from;
  let fb_ref: &B32 = borrowed.as_ref();
  assert_eq!(*fb_ref, RAW_B);
  let fb_borrow: &B32 = borrowed.borrow();
  assert_eq!(*fb_borrow, RAW_B);
  *<H32 as AsMut<B32>>::as_mut(&mut borrowed) = b!(0xdead_beef);
  assert_eq!(borrowed, h!(0xdead_beef));
  *<H32 as BorrowMut<B32>>::borrow_mut(&mut borrowed) = b!(0xcafe_babe);
  assert_eq!(borrowed, h!(0xcafe_babe));

  // Explicit big-endian bridges with Uint and FixedBits.
  let sample = h!("0x0123456789abcdef_fedcba9876543210_1122334455667788_99aabbccddeeff00" as H256);
  let u = sample.to_uint_be();
  assert_eq!(u.to_be_bytes(), sample.to_be_bytes());
  assert_eq!(H256::from_uint_be(u), sample);
  let fb = sample.to_fixed_bits_be();
  assert_eq!(fb.to_be_bytes(), sample.to_be_bytes());
  assert_eq!(H256::from_fixed_bits_be(fb), sample);

  // Partial width bridge.
  let h20 = h!("0x0abcde" as H20);
  let u20 = h20.to_uint_be();
  assert_eq!(u20.value(), 0x0a_bcde);
  assert_eq!(H20::from_uint_be(u20), h20);
  assert_eq!(H20::from_fixed_bits_be(h20.to_fixed_bits_be()), h20);

  // Zero-bit bridge.
  let h0 = FixedHash::<U0>::ZERO;
  assert_eq!(FixedHash::<U0>::from_uint_be(h0.to_uint_be()), h0);
  assert_eq!(
    FixedHash::<U0>::from_fixed_bits_be(h0.to_fixed_bits_be()),
    h0
  );
}

#[test]
fn deref_borrow_and_array_conversions() {
  let raw = [0x42u8; 20];
  let mut addr = H160::from(raw);
  assert_eq!(&*addr, &raw);
  assert_eq!(addr.as_bytes(), &raw);
  assert_eq!(addr.as_slice(), &raw[..]);
  assert_eq!(<H160 as AsRef<[u8; 20]>>::as_ref(&addr), &raw);
  assert_eq!(<H160 as AsRef<[u8]>>::as_ref(&addr), &raw[..]);
  assert_eq!(<H160 as Borrow<[u8; 20]>>::borrow(&addr), &raw);
  assert_eq!(<H160 as Borrow<[u8]>>::borrow(&addr), &raw[..]);

  addr[0] = 0xaa;
  (*addr.deref_mut())[19] = 0xbb;
  addr.as_bytes_mut()[1] = 0xcc;
  addr.as_mut_slice()[2] = 0xdd;
  <H160 as AsMut<[u8; 20]>>::as_mut(&mut addr)[3] = 0xee;
  <H160 as AsMut<[u8]>>::as_mut(&mut addr)[4] = 0xff;
  <H160 as BorrowMut<[u8; 20]>>::borrow_mut(&mut addr)[5] = 0x11;
  <H160 as BorrowMut<[u8]>>::borrow_mut(&mut addr)[6] = 0x22;
  let extracted: [u8; 20] = addr.into();
  assert_eq!(extracted[0], 0xaa);
  assert_eq!(extracted[1], 0xcc);
  assert_eq!(extracted[2], 0xdd);
  assert_eq!(extracted[3], 0xee);
  assert_eq!(extracted[4], 0xff);
  assert_eq!(extracted[5], 0x11);
  assert_eq!(extracted[6], 0x22);
  assert_eq!(extracted[19], 0xbb);

  // HashMap lookup by borrowed &[u8] and &[u8; 20] and &B160.
  let mut map: HashMap<H160, &str> = HashMap::new();
  let key = H160::from(extracted);
  map.insert(key, "ok");
  assert_eq!(map.get(&extracted[..]), Some(&"ok"));
  assert_eq!(map.get(&extracted), Some(&"ok"));
  assert_eq!(map.get(key.as_fixed_bytes()), Some(&"ok"));

  // Partial width in [u8; 3] still exposes read-only as_bytes / as_slice / AsRef.
  let p = FixedHash::<U20, [u8; 3]>::checked_from_be_bytes([0x0a, 0xbc, 0xde]).unwrap();
  assert_eq!(p.as_bytes(), &[0x0a, 0xbc, 0xde]);
  assert_eq!(p.as_slice(), &[0x0a, 0xbc, 0xde]);
  assert_eq!(
    <FixedHash<U20, [u8; 3]> as AsRef<[u8; 3]>>::as_ref(&p),
    &[0x0a, 0xbc, 0xde]
  );
  assert_eq!(
    <FixedHash<U20, [u8; 3]> as AsRef<[u8]>>::as_ref(&p),
    &[0x0a, 0xbc, 0xde]
  );

  // Word accessors on word-array storage.
  let mut h256 = H256::repeat_byte(0x11);
  assert_eq!(h256.as_words(), &[0x1111_1111_1111_1111u64; 4]);
  h256.as_words_mut()[0] = 0x2222_2222_2222_2222;
  assert_eq!(h256.byte(0), 0x22);
}

#[test]
fn constructors_padding_concat_split_and_slices() {
  const Z32: H32 = H32::zero();
  assert_eq!(Z32, H32::ZERO);
  assert_eq!(H32::repeat_byte(0xab).to_be_bytes(), [0xab; 4]);
  assert_eq!(H160::repeat_byte(0xcd).to_be_bytes(), [0xcd; 20]);
  assert_eq!(H256::repeat_byte(0xef).to_be_bytes(), [0xef; 32]);

  // Checked / unchecked from_be_bytes.
  assert_eq!(H1::checked_from_be_bytes([0x00]), Some(H1::ZERO));
  assert_eq!(
    H1::checked_from_be_bytes([0x01]).unwrap().to_be_bytes(),
    [0x01]
  );
  assert_eq!(H1::checked_from_be_bytes([0x02]), None);
  assert!(H20::checked_from_be_bytes([0x0f, 0xff, 0xff]).is_some());
  assert_eq!(H20::checked_from_be_bytes([0x10, 0x00, 0x00]), None);

  // Slice conversions.
  let mut slice_buf = [0x01u8, 0x02, 0x03, 0x04];
  let from_imm = H32::try_from(&slice_buf[..]).unwrap();
  let from_mut = H32::try_from(&mut slice_buf[..]).unwrap();
  assert_eq!(from_imm, from_mut);
  assert_eq!(H32::try_from_slice(&[1, 2]), Err(TryFromSliceError::Length));
  assert_eq!(
    FixedHash::<U12>::try_from_slice(&[0x10, 0x00]),
    Err(TryFromSliceError::Overflow)
  );

  // copy_be_bytes_to and try_copy_be_bytes_to.
  let mut dst = [0u8; 4];
  from_imm.copy_be_bytes_to(&mut dst);
  assert_eq!(dst, [1, 2, 3, 4]);
  let mut short = [0x99u8; 3];
  assert_eq!(
    from_imm.try_copy_be_bytes_to(&mut short),
    Err(TryFromSliceError::Length)
  );
  assert_eq!(short, [0x99; 3]);
  assert_eq!(from_imm.try_copy_be_bytes_to(&mut dst), Ok(()));

  // Padding.
  assert_eq!(
    H32::left_padding_from(&[0xaa, 0xbb]),
    Some(H32::from_be_bytes([0x00, 0x00, 0xaa, 0xbb]))
  );
  assert_eq!(
    H32::right_padding_from(&[0xaa, 0xbb]),
    Some(H32::from_be_bytes([0xaa, 0xbb, 0x00, 0x00]))
  );
  assert_eq!(H32::left_padding_from(&[]), Some(H32::ZERO));
  assert_eq!(H32::right_padding_from(&[]), Some(H32::ZERO));
  assert_eq!(H32::left_padding_from(&[0u8; 5]), None);
  assert_eq!(H32::right_padding_from(&[0u8; 5]), None);

  // Concat & split.
  let head = h!("0x11223344" as H32);
  let tail = h!("0x55667788" as H32);
  let joined: H64 = head.concat(&tail);
  assert_eq!(joined, h!("0x1122334455667788"));
  let (s1, s2): (H32, H32) = joined.split();
  assert_eq!((s1, s2), (head, tail));
  let (a1, a2) = joined.split_at::<U16>();
  assert_eq!(a1, h!("0x1122" as H16));
  assert_eq!(a2, h!("0x334455667788" as FixedHash<typenum::U48>));

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    assert_eq!(from_imm.to_vec(), vec![1, 2, 3, 4]);
    assert_eq!(std::vec::Vec::<u8>::from(from_imm), vec![1, 2, 3, 4]);
    assert_eq!(FixedHash::<U0>::ZERO.to_vec(), std::vec::Vec::<u8>::new());
  }
}

#[test]
#[should_panic(expected = "copy_be_bytes_to")]
fn copy_be_bytes_to_wrong_len_panics() {
  let mut buf = [0u8; 3];
  H32::ZERO.copy_be_bytes_to(&mut buf);
}

#[test]
#[should_panic(expected = "byte index out of range")]
fn byte_out_of_range_panics() {
  let _ = H32::ZERO.byte(4);
}

#[test]
#[should_panic(expected = "bit index out of range")]
fn set_bit_out_of_range_panics() {
  let mut x = H20::ZERO;
  x.set_bit(20, true);
}

#[test]
fn into_option_const_and_runtime_including_zero_bits() {
  const OPT_H0: Option<FixedHash<U0>> = FixedHash::<U0>::ZERO.into_option();
  const OPT_B0: Option<FixedBytes<U0>> = FixedBytes::<U0>::ZERO.into_option();
  const OPT_H1_ZERO: Option<H1> = H1::ZERO.into_option();
  const OPT_H1_ONE: Option<H1> = H1::from_hex_str("0x01").into_option();
  const OPT_H160_ZERO: Option<H160> = H160::ZERO.into_option();
  const OPT_H160_NONZERO: Option<H160> =
    H160::from_hex_str("0x0000000000000000000000000000000000000001").into_option();
  const OPT_H256_ZERO: Option<H256> = H256::ZERO.into_option();
  const OPT_B256_NONZERO: Option<B256> = B256::repeat_byte(0x01).into_option();

  assert_eq!(OPT_H0, None);
  assert_eq!(OPT_B0, None);
  assert_eq!(OPT_H1_ZERO, None);
  assert_eq!(OPT_H1_ONE, Some(H1::from_hex_str("01")));
  assert_eq!(OPT_H160_ZERO, None);
  assert!(OPT_H160_NONZERO.is_some());
  assert_eq!(OPT_H256_ZERO, None);
  assert!(OPT_B256_NONZERO.is_some());

  // Non-zero in only the last word / byte or only the first word / byte.
  let mut h256 = H256::ZERO;
  h256.set_bit(0, true);
  assert_eq!(h256.into_option(), Some(h256));
  let mut h256_msb = H256::ZERO;
  h256_msb.set_bit(255, true);
  assert_eq!(h256_msb.into_option(), Some(h256_msb));
  assert_eq!(H2048::ZERO.into_option(), None);
  assert!(H2048::repeat_byte(0x01).into_option().is_some());
}

#[test]
fn ct_eq_const_and_single_bit_sweeps() {
  const EQ_U0: bool = FixedHash::<U0>::ZERO.ct_eq(&FixedHash::<U0>::ZERO);
  const EQ_B0: bool = FixedBytes::<U0>::ZERO.ct_eq(&FixedBytes::<U0>::ZERO);
  const EQ_H32: bool = H32::from_hex_str("deadbeef").ct_eq(&H32::from_hex_str("0xDEADBEEF"));
  const NE_H32: bool = H32::from_hex_str("deadbeef").ct_eq(&H32::from_hex_str("0xdeadbeee"));
  const EQ_H160: bool = H160::repeat_byte(0x5a).ct_eq(&H160::repeat_byte(0x5a));
  const NE_H160: bool = H160::repeat_byte(0x5a).ct_eq(&H160::repeat_byte(0x5b));
  const EQ_H256: bool = H256::repeat_byte(0xa5).ct_eq(&H256::repeat_byte(0xa5));
  const NE_H256: bool = H256::repeat_byte(0xa5).ct_eq(&H256::ZERO);
  const EQ_B256: bool = B256::repeat_byte(0x11).ct_eq(&B256::repeat_byte(0x11));

  assert!(EQ_U0 && EQ_B0 && EQ_H32 && EQ_H160 && EQ_H256 && EQ_B256);
  assert!(!NE_H32 && !NE_H160 && !NE_H256);

  // Flip every single bit on several widths/storages and verify ct_eq detects each one.
  fn sweep_ct_eq<T: ConstFixedByteSeq>(base: T, mut set_bit: impl FnMut(&mut T, u32, bool)) {
    let same = base;
    assert!(base.ct_eq(&same));
    for bit in 0..T::BITS {
      let mut flipped = base;
      set_bit(&mut flipped, bit, !base.bit(bit));
      assert!(!base.ct_eq(&flipped), "bit {bit} difference missed");
      assert!(
        !flipped.ct_eq(&base),
        "symmetric bit {bit} difference missed"
      );
    }
  }

  sweep_ct_eq(H1::ZERO, FixedHash::set_bit);
  sweep_ct_eq(H20::from_hex_str("0abcde"), FixedHash::set_bit);
  sweep_ct_eq(H32::from_hex_str("0xdeadbeef"), FixedHash::set_bit);
  sweep_ct_eq(H160::repeat_byte(0x3c), FixedHash::set_bit);
  sweep_ct_eq(H256::repeat_byte(0x5a), FixedHash::set_bit);
  sweep_ct_eq(
    FixedHash::<U130, [u16; 9]>::from_hex_str("0x03112233445566778899aabbccddeeff42"),
    FixedHash::set_bit,
  );
  sweep_ct_eq(
    FixedBytes::<U256, [u128; 2]>::repeat_byte(0x77),
    FixedBytes::set_bit,
  );
}

#[test]
fn kademlia_xor_distance_and_common_prefix_len() {
  const A32: H32 = h!("0xf000_0000");
  const B32_VAL: H32 = h!("0xf800_0000");
  const DIST32: H32 = A32.xor_distance(&B32_VAL);
  assert_eq!(DIST32, h!("0x0800_0000"));
  assert_eq!(A32.common_prefix_len(&B32_VAL), 4);

  const A160: H160 = h!("0x1000000000000000000000000000000000000000");
  const B160_VAL: H160 = h!("0x1000000000000000000000000000000000000001");
  const DIST160: H160 = A160.xor_distance(&B160_VAL);
  assert_eq!(DIST160, h!("0x0000000000000000000000000000000000000001"));
  assert_eq!(A160.common_prefix_len(&B160_VAL), 159);
  assert_eq!(A160.common_prefix_len(&A160), 160);

  // Zero-bit edge case.
  let z0_a = FixedHash::<U0>::ZERO;
  let z0_b = FixedHash::<U0>::ZERO;
  assert_eq!(z0_a.xor_distance(&z0_b), FixedHash::<U0>::ZERO);
  assert_eq!(z0_a.common_prefix_len(&z0_b), 0);

  // Exhaustive single-bit flip check across multiple widths and storage overrides.
  macro_rules! check_cpl {
    ($base:expr) => {{
      let base = $base;
      let total = base.count_ones() + base.count_zeros();
      assert_eq!(base.common_prefix_len(&base), total);
      assert!(base.xor_distance(&base).is_zero());
      for bit in 0..total {
        let mut other = base;
        other.set_bit(bit, !base.bit(bit));
        let expected = total - 1 - bit;
        assert_eq!(base.common_prefix_len(&other), expected);
        assert_eq!(other.common_prefix_len(&base), expected);
        assert_eq!(base.xor_distance(&other), base ^ other);
        assert_eq!(base.xor_distance(&other), other.xor_distance(&base));
      }
    }};
  }

  check_cpl!(H1::ZERO);
  check_cpl!(FixedHash::<U7>::from_hex_str("0x55"));
  check_cpl!(FixedHash::<U12>::from_hex_str("0x0abc"));
  check_cpl!(H20::from_hex_str("0x0abcde"));
  check_cpl!(H32::from_hex_str("0xdeadbeef"));
  check_cpl!(H64::from_hex_str("0x0123456789abcdef"));
  check_cpl!(H128::repeat_byte(0xaa));
  check_cpl!(FixedHash::<U130>::from_hex_str(
    "0x02aabbccddeeff00112233445566778899"
  ));
  check_cpl!(H160::repeat_byte(0x3c));
  check_cpl!(H256::repeat_byte(0x5a));
  check_cpl!(HashBytesArray::<32>::repeat_byte(0x5a));
}

#[test]
fn bitwise_shifts_and_bit_queries() {
  let a = h!("0x0f0f_a5a5" as H32);
  let b_val = h!("0xff00_55aa" as H32);
  assert_eq!(a & b_val, h!("0x0f00_05a0"));
  assert_eq!(a & &b_val, h!("0x0f00_05a0"));
  assert_eq!(&a & b_val, h!("0x0f00_05a0"));
  assert_eq!(&a & &b_val, h!("0x0f00_05a0"));
  assert_eq!(a | b_val, h!("0xff0f_f5af"));
  assert_eq!(a | &b_val, h!("0xff0f_f5af"));
  assert_eq!(&a | b_val, h!("0xff0f_f5af"));
  assert_eq!(&a | &b_val, h!("0xff0f_f5af"));
  assert_eq!(a ^ b_val, h!("0xf00f_f00f"));
  assert_eq!(a ^ &b_val, h!("0xf00f_f00f"));
  assert_eq!(&a ^ b_val, h!("0xf00f_f00f"));
  assert_eq!(&a ^ &b_val, h!("0xf00f_f00f"));
  assert_eq!(!a, h!("0xf0f0_5a5a"));
  assert_eq!(!&a, h!("0xf0f0_5a5a"));

  let mut m = a;
  m &= b_val;
  assert_eq!(m, a & b_val);
  m |= &b_val;
  assert_eq!(m, (a & b_val) | b_val);
  m ^= a;
  assert_eq!(m, ((a & b_val) | b_val) ^ a);
  m &= &a;
  assert_eq!(m, (((a & b_val) | b_val) ^ a) & a);
  m |= b_val;
  m ^= &b_val;
  assert_eq!(m, (((((a & b_val) | b_val) ^ a) & a) | b_val) ^ b_val);

  // Shifts and shift-assigns.
  let s = h!("0x1234_5678" as H32);
  assert_eq!(s << 8u32, h!("0x3456_7800"));
  assert_eq!(s << &8u32, h!("0x3456_7800"));
  assert_eq!(&s << 8u32, h!("0x3456_7800"));
  assert_eq!(&s << &8u32, h!("0x3456_7800"));
  assert_eq!(s >> 8u32, h!("0x0012_3456"));
  assert_eq!(s >> &8u32, h!("0x0012_3456"));
  assert_eq!(&s >> 8u32, h!("0x0012_3456"));
  assert_eq!(&s >> &8u32, h!("0x0012_3456"));
  assert_eq!(s << 32u32, H32::ZERO);
  assert_eq!(s >> 32u32, H32::ZERO);
  assert_eq!(s << 1000u32, H32::ZERO);
  assert_eq!(s >> 1000u32, H32::ZERO);

  let mut sm = s;
  sm <<= 4u32;
  assert_eq!(sm, h!("0x2345_6780"));
  sm <<= &4u32;
  assert_eq!(sm, h!("0x3456_7800"));
  sm >>= 4u32;
  assert_eq!(sm, h!("0x0345_6780"));
  sm >>= &4u32;
  assert_eq!(sm, h!("0x0034_5678"));

  // Partial width canonical masking on NOT and left shift.
  let p12 = h!("0x0a5a" as FixedHash<U12>);
  assert_eq!(!p12, h!("0x05a5"));
  assert_eq!(p12 << 4u32, h!("0x05a0"));
  assert_eq!(p12 >> 12u32, FixedHash::<U12>::ZERO);
  assert_eq!(p12.count_ones(), 6);
  assert_eq!(p12.count_zeros(), 6);
  assert_eq!(p12.leading_zeros(), 0);
  assert_eq!(p12.trailing_zeros(), 1);
  assert_eq!(p12.leading_ones(), 1);
  assert_eq!(p12.trailing_ones(), 0);
  assert_eq!(p12.highest_one(), Some(11));
  assert_eq!(p12.lowest_one(), Some(1));
  assert_eq!(p12.reverse_bits(), h!("0x05a5"));
  assert_eq!(p12.rotate_left(4), h!("0x05aa"));
  assert_eq!(p12.rotate_right(4), h!("0x0aa5"));
  assert_eq!(s.swap_bytes(), h!("0x7856_3412"));
  assert!(!s.bit(32));
}

#[test]
fn storage_independent_ord_and_hash() {
  let raw_a: [u8; 32] = core::array::from_fn(|i| (i as u8).wrapping_mul(17).wrapping_add(3));
  let raw_b: [u8; 32] = core::array::from_fn(|i| (i as u8).wrapping_mul(19).wrapping_add(1));

  let h_u64 = H256::from_be_bytes(raw_a);
  let h_u8 = HashBytesArray::<32>::from_be_bytes(raw_a);
  let h_u16 = FixedHash::<U256, [u16; 16]>::from_be_bytes(raw_a);
  let h_u32 = FixedHash::<U256, [u32; 8]>::from_be_bytes(raw_a);
  let h_u128 = FixedHash::<U256, [u128; 2]>::from_be_bytes(raw_a);
  let fb_u64 = B256::from_be_bytes(raw_a);

  let expected_bhash = boundary_hash_of(&raw_a[..]);
  let expected_shash = std_hash_of(&raw_a[..]);
  assert_eq!(boundary_hash_of(&h_u64), expected_bhash);
  assert_eq!(boundary_hash_of(&h_u8), expected_bhash);
  assert_eq!(boundary_hash_of(&h_u16), expected_bhash);
  assert_eq!(boundary_hash_of(&h_u32), expected_bhash);
  assert_eq!(boundary_hash_of(&h_u128), expected_bhash);
  assert_eq!(boundary_hash_of(&fb_u64), expected_bhash);
  assert_eq!(std_hash_of(&h_u64), expected_shash);
  assert_eq!(std_hash_of(&h_u8), expected_shash);

  assert_eq!(h_u64.cmp(&H256::from_be_bytes(raw_b)), raw_a.cmp(&raw_b));
  assert_eq!(
    h_u8.cmp(&HashBytesArray::<32>::from_be_bytes(raw_b)),
    raw_a.cmp(&raw_b)
  );
  assert_eq!(
    h_u128.cmp(&FixedHash::<U256, [u128; 2]>::from_be_bytes(raw_b)),
    raw_a.cmp(&raw_b)
  );

  // BTreeMap ordering matches big-endian byte order.
  let mut tree = BTreeMap::new();
  tree.insert(H256::from_be_bytes(raw_b), "b");
  tree.insert(h_u64, "a");
  let first = *tree.keys().next().unwrap();
  let expected_first = if raw_a < raw_b {
    h_u64
  } else {
    H256::from_be_bytes(raw_b)
  };
  assert_eq!(first, expected_first);

  // Partial width 20 bits across native u32, [u8; 3], and [u64; 1].
  let raw20 = [0x0a, 0xbc, 0xde];
  let p_u32 = H20::checked_from_be_bytes(raw20).unwrap();
  let p_u8 = FixedHash::<U20, [u8; 3]>::checked_from_be_bytes(raw20).unwrap();
  let p_u64 = FixedHash::<U20, [u64; 1]>::checked_from_be_bytes(raw20).unwrap();
  assert_eq!(boundary_hash_of(&p_u32), boundary_hash_of(&raw20[..]));
  assert_eq!(boundary_hash_of(&p_u8), boundary_hash_of(&raw20[..]));
  assert_eq!(boundary_hash_of(&p_u64), boundary_hash_of(&raw20[..]));
}

#[test]
fn lossless_formatting_and_abbr_formatting() {
  let vitalik: H160 = h!("0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
  let full = "0xd8da6bf26964af9d7eed9e03e53415d37aa96045";
  assert_eq!(vitalik.to_string(), full);
  assert_eq!(format!("{vitalik:?}"), full);
  assert_eq!(format!("{vitalik:x}"), &full[2..]);
  assert_eq!(format!("{vitalik:#x}"), full);
  assert_eq!(format!("{vitalik:X}"), full[2..].to_ascii_uppercase());
  assert_eq!(
    format!("{vitalik:#X}"),
    format!("0x{}", full[2..].to_ascii_uppercase())
  );
  assert_eq!(full.parse::<H160>(), Ok(vitalik));

  // Default .abbr() on > 8 bytes and <= 8 bytes (both FixedHash and FixedBytes).
  assert_eq!(vitalik.abbr().to_string(), "0xd8da6bf2..7aa96045");
  assert_eq!(format!("{:?}", vitalik.abbr()), "0xd8da6bf2..7aa96045");
  assert_eq!(
    vitalik.as_fixed_bytes().abbr().to_string(),
    "0xd8da6bf2..7aa96045"
  );
  assert_eq!(
    format!("{:?}", vitalik.as_fixed_bytes().abbr()),
    "0xd8da6bf2..7aa96045"
  );

  // Copy/Clone on Abbr.
  fn assert_copy_clone<T: Copy + Clone>(v: T) -> (T, T) {
    fn clone_via_trait<C: Clone>(c: &C) -> C {
      c.clone()
    }
    (v, clone_via_trait(&v))
  }
  let (abbr_copy, abbr_clone) = assert_copy_clone(vitalik.abbr());
  assert_eq!(abbr_copy.to_string(), abbr_clone.to_string());

  // BYTES == 8 writes full hex without `..`; BYTES == 9 abbreviates.
  let eight_h: H64 = h!("0x0123456789abcdef");
  assert_eq!(eight_h.abbr().to_string(), "0x0123456789abcdef");
  let eight_b: B64 = b!("0x0123456789abcdef");
  assert_eq!(eight_b.abbr().to_string(), "0x0123456789abcdef");

  let nine_b: B72 = b!("0x010203040506070809");
  assert_eq!(nine_b.abbr().to_string(), "0x01020304..06070809");

  // U0 edge cases.
  let z0_h = FixedHash::<U0>::ZERO;
  let z0_b = FixedBytes::<U0>::ZERO;
  assert_eq!(z0_h.to_string(), "0x");
  assert_eq!(z0_h.abbr().to_string(), "0x");
  assert_eq!(z0_h.abbr_bytes::<0, 0>().to_string(), "0x");
  assert_eq!(z0_b.abbr().to_string(), "0x");
  assert_eq!(z0_b.abbr_bytes::<0, 0>().to_string(), "0x");

  // HEAD = 0, TAIL = 0, boundary HEAD + TAIL == BYTES, saturating usize::MAX.
  assert_eq!(vitalik.abbr_bytes::<0, 0>().to_string(), "0x..");
  assert_eq!(vitalik.abbr_bytes::<0, 4>().to_string(), "0x..7aa96045");
  assert_eq!(vitalik.abbr_bytes::<4, 0>().to_string(), "0xd8da6bf2..");
  assert_eq!(vitalik.abbr_bytes::<2, 3>().to_string(), "0xd8da..a96045");
  assert_eq!(vitalik.abbr_bytes::<10, 10>().to_string(), full);
  assert_eq!(
    vitalik.abbr_bytes::<10, 9>().to_string(),
    "0xd8da6bf26964af9d7eed..03e53415d37aa96045"
  );
  assert_eq!(
    vitalik
      .abbr_bytes::<{ usize::MAX }, { usize::MAX }>()
      .to_string(),
    full
  );
  assert_eq!(
    H8::from_hex_str("ab").abbr_bytes::<0, 0>().to_string(),
    "0x.."
  );
  assert_eq!(
    H8::from_hex_str("ab").abbr_bytes::<1, 0>().to_string(),
    "0xab"
  );
  assert_eq!(
    H8::from_hex_str("ab").abbr_bytes::<0, 1>().to_string(),
    "0xab"
  );

  // Multi-chunk streaming (> 32 head/tail bytes) on 256-byte H2048 / B2048.
  let wide_raw: [u8; 256] = core::array::from_fn(|i| i as u8);
  let wide_h = H2048::from_be_bytes(wide_raw);
  let wide_b = B2048::from_be_bytes(wide_raw);
  assert_eq!(wide_h.abbr().to_string(), "0x00010203..fcfdfeff");
  assert_eq!(wide_b.abbr().to_string(), "0x00010203..fcfdfeff");
  let wide_40 = wide_h.abbr_bytes::<40, 40>().to_string();
  let mut expected_40 = String::from("0x");
  for b_byte in &wide_raw[..40] {
    let _ = write!(&mut expected_40, "{b_byte:02x}");
  }
  expected_40.push_str("..");
  for b_byte in &wide_raw[216..] {
    let _ = write!(&mut expected_40, "{b_byte:02x}");
  }
  assert_eq!(wide_40, expected_40);

  // Formatter width, fill, and alignment (honoured; `0` flag does not corrupt `0x`).
  assert_eq!(
    format!("{:>24}", vitalik.abbr()),
    "    0xd8da6bf2..7aa96045"
  );
  assert_eq!(
    format!("{:<24}", vitalik.abbr()),
    "0xd8da6bf2..7aa96045    "
  );
  assert_eq!(
    format!("{:_>24}", vitalik.abbr()),
    "____0xd8da6bf2..7aa96045"
  );
  assert_eq!(
    format!("{:*^25}", vitalik.abbr()),
    "**0xd8da6bf2..7aa96045***"
  );
  assert_eq!(
    format!("{:024}", vitalik.abbr()),
    "    0xd8da6bf2..7aa96045"
  );
  assert_eq!(format!("{:>10}", vitalik.abbr()), "0xd8da6bf2..7aa96045");
  assert_eq!(format!("{:_>20}", eight_h.abbr()), "__0x0123456789abcdef");

  // Partial width abbreviation preserves canonical zero top bits.
  let h130 = FixedHash::<U130>::from_hex_str("0x03112233445566778899aabbccddeeff42");
  assert_eq!(h130.abbr().to_string(), "0x03112233..ddeeff42");
}

#[test]
fn try_from_hex_str_and_from_hex_str_exhaustive() {
  const Z0_EMPTY: FixedHash<U0> = FixedHash::<U0>::from_hex_str("");
  const Z0_LOWER: FixedHash<U0> = FixedHash::<U0>::from_hex_str("0x");
  const Z0_UPPER: FixedHash<U0> = FixedHash::<U0>::from_hex_str("0X");
  const B0_EMPTY: FixedBytes<U0> = FixedBytes::<U0>::from_hex_str("");
  assert_eq!(Z0_EMPTY, FixedHash::<U0>::ZERO);
  assert_eq!(Z0_LOWER, FixedHash::<U0>::ZERO);
  assert_eq!(Z0_UPPER, FixedHash::<U0>::ZERO);
  assert_eq!(B0_EMPTY, FixedBytes::<U0>::ZERO);
  assert_eq!(
    FixedHash::<U0>::try_from_hex_str("0x00"),
    Err(ParseBytesError::Length)
  );
  assert_eq!(
    FixedBytes::<U0>::try_from_hex_str("0"),
    Err(ParseBytesError::Length)
  );

  // Prefix optional on try_from_hex_str / from_hex_str, required on FromStr.
  const B32_BARE: B32 = B32::from_hex_str("a9059cbb");
  const B32_LOW: B32 = B32::from_hex_str("0xa9059cbb");
  const B32_UP: B32 = B32::from_hex_str("0XA9059CBB");
  assert_eq!(B32_BARE, B32_LOW);
  assert_eq!(B32_LOW, B32_UP);
  assert_eq!("a9059cbb".parse::<H32>(), Err(ParseBytesError::Prefix));
  assert_eq!(
    H32::try_from_hex_str("a9059cbb"),
    Ok(FixedHash::from_fixed_bytes(B32_BARE))
  );

  // Every single non-hex ASCII byte rejected (eliminating silent nibble corruption).
  assert_eq!(B8::try_from_hex_str("0x"), Err(ParseBytesError::Length));
  assert_eq!(H8::try_from_hex_str("0X"), Err(ParseBytesError::Length));
  for byte in 0u8..=127u8 {
    let is_hex = byte.is_ascii_hexdigit();
    for s_arr in [&[b'1', byte][..], &[b'0', b'x', b'0', byte][..]] {
      let s = core::str::from_utf8(s_arr).unwrap();
      let res_b = B8::try_from_hex_str(s);
      let res_h = H8::try_from_hex_str(s);
      if is_hex {
        assert!(res_b.is_ok(), "expected hex byte {byte:#x} to parse");
        assert!(res_h.is_ok(), "expected hex byte {byte:#x} to parse");
      } else {
        assert_eq!(res_b, Err(ParseBytesError::InvalidDigit), "byte {byte:#x}");
        assert_eq!(res_h, Err(ParseBytesError::InvalidDigit), "byte {byte:#x}");
      }
    }
  }

  // Non-ASCII multi-byte UTF-8 rejected.
  assert_eq!(
    H16::try_from_hex_str("0x00\u{00e9}"),
    Err(ParseBytesError::InvalidDigit)
  );
  assert_eq!(
    B16::try_from_hex_str("0x00\u{00e9}"),
    Err(ParseBytesError::InvalidDigit)
  );

  // Error precedence: Length -> InvalidDigit -> Overflow.
  assert_eq!(H1::try_from_hex_str(""), Err(ParseBytesError::Length));
  assert_eq!(H1::try_from_hex_str("0x"), Err(ParseBytesError::Length));
  assert_eq!(H1::try_from_hex_str("0x2"), Err(ParseBytesError::Length));
  assert_eq!(
    H1::try_from_hex_str("0x2g"),
    Err(ParseBytesError::InvalidDigit)
  );
  assert_eq!(H1::try_from_hex_str("0x02"), Err(ParseBytesError::Overflow));
  assert_eq!(H1::try_from_hex_str("0x01"), Ok(H1::from_hex_str("01")));
  assert_eq!(
    FixedHash::<U12>::try_from_hex_str("0x1g00"),
    Err(ParseBytesError::InvalidDigit)
  );
  assert_eq!(
    FixedHash::<U12>::try_from_hex_str("0x1000"),
    Err(ParseBytesError::Overflow)
  );

  // Word array and non-default array storages in const.
  const H256_U16: FixedHash<U256, [u16; 16]> = FixedHash::<U256, [u16; 16]>::from_hex_str(
    "0x000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
  );
  const H256_U32: FixedHash<U256, [u32; 8]> = FixedHash::<U256, [u32; 8]>::from_hex_str(
    "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
  );
  const H256_U64: H256 =
    H256::from_hex_str("0X000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f");
  const H256_U128: FixedHash<U256, [u128; 2]> = FixedHash::<U256, [u128; 2]>::from_hex_str(
    "0x000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
  );
  let expected: [u8; 32] = core::array::from_fn(|i| i as u8);
  assert_eq!(H256_U16.to_be_bytes(), expected);
  assert_eq!(H256_U32.to_be_bytes(), expected);
  assert_eq!(H256_U64.to_be_bytes(), expected);
  assert_eq!(H256_U128.to_be_bytes(), expected);
}

#[test]
#[should_panic(expected = "hex string length does not match type width")]
fn from_hex_str_length_panics() {
  let _ = H32::from_hex_str("0x1234");
}

#[test]
#[should_panic(expected = "hex string contains a non-hexadecimal character")]
fn from_hex_str_invalid_digit_panics() {
  let _ = B32::from_hex_str("0xdeadbeeg");
}

#[test]
#[should_panic(expected = "hex string sets bits above the bit width of the type")]
fn from_hex_str_overflow_panics() {
  let _ = H20::from_hex_str("0x1abcde");
}

#[test]
fn b_and_h_macros_const_runtime_hygiene_and_storages() {
  // Const and static contexts, string and hex integer literals, separators, raw strings.
  const ZERO_ADDR: web3::Address = h!("0x0000000000000000000000000000000000000000");
  const VITALIK: H160 = h!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
  const VITALIK_SEP: H160 = h!("0xd8dA_6BF2_6964_aF9D_7eEd_9e03_E534_15D3_7aA9_6045");
  const VITALIK_INT: H160 = h!(0xd8dA_6BF2_6964_aF9D_7eEd_9e03_E534_15D3_7aA9_6045);
  const VITALIK_RAW: H160 = h!(r#"0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045"#);
  const TRANSFER: web3::Selector = b!("0xa905_9cbb");
  const TRANSFER_INT: B32 = b!(0xa905_9cbb);
  const TRANSFER_RAW: B32 = b!(r"a905_9cbb");
  static STATIC_TX: web3::TxHash =
    h!("0x01234567_89abcdef_fedcba98_76543210_11223344_55667788_99aabbcc_ddeeff00");

  assert_eq!(ZERO_ADDR, H160::ZERO);
  assert_eq!(VITALIK, VITALIK_SEP);
  assert_eq!(VITALIK, VITALIK_INT);
  assert_eq!(VITALIK, VITALIK_RAW);
  assert_eq!(TRANSFER, TRANSFER_INT);
  assert_eq!(TRANSFER, TRANSFER_RAW);
  assert_eq!(TRANSFER.to_be_bytes(), [0xa9, 0x05, 0x9c, 0xbb]);
  assert_eq!(STATIC_TX.byte(0), 0x01);
  assert_eq!(STATIC_TX.byte(31), 0x00);

  // Zero-bit literals.
  const B0_1: FixedBytes<U0> = b!("");
  const B0_2: FixedBytes<U0> = b!("0x");
  const B0_3: FixedBytes<U0> = b!("0X");
  const H0_1: FixedHash<U0> = h!("");
  const H0_2: FixedHash<U0> = h!("0x");
  const H0_3: FixedHash<U0> = h!("0X");
  assert_eq!(
    (B0_1, B0_2, B0_3),
    (FixedBytes::ZERO, FixedBytes::ZERO, FixedBytes::ZERO)
  );
  assert_eq!(
    (H0_1, H0_2, H0_3),
    (FixedHash::ZERO, FixedHash::ZERO, FixedHash::ZERO)
  );

  // Partial widths.
  const P1: H1 = h!(0x01);
  const P12: FixedBytes<U12> = b!("0x0f_ff");
  const P20: H20 = h!("0x0a_bcde");
  assert_eq!(P1.to_be_bytes(), [0x01]);
  assert_eq!(P12.to_be_bytes(), [0x0f, 0xff]);
  assert_eq!(P20.to_be_bytes(), [0x0a, 0xbc, 0xde]);

  // All inline storage kinds.
  let _: FixedBytes<U8, u8> = b!("0xff");
  let _: FixedBytes<U16, u16> = b!("0x1234");
  let _: FixedBytes<U32, u32> = b!("0x1234_5678");
  let _: FixedBytes<U64, u64> = b!("0x0123_4567_89ab_cdef");
  let _: FixedBytes<U128, u128> = b!("0x0123456789abcdef_fedcba9876543210");
  let _: FixedHash<U256, [u8; 32]> =
    h!("0x0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20");
  let _: FixedHash<U256, [u16; 16]> =
    h!("0x0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20");
  let _: FixedHash<U256, [u32; 8]> =
    h!("0x0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20");
  let _: FixedHash<U256, [u64; 4]> =
    h!("0x0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20");
  let _: FixedHash<U256, [u128; 2]> =
    h!("0x0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20");

  // Explicit `as Type` and hygiene when caller defines `__Literal`.
  type __Literal = H32;
  let hygienic = h!("0xdead_beef" as __Literal);
  assert_eq!(hygienic, H32::from_be_bytes([0xde, 0xad, 0xbe, 0xef]));
  let via_as_b = b!(0xcafe_babe as B32);
  assert_eq!(via_as_b, B32::from_be_bytes([0xca, 0xfe, 0xba, 0xbe]));

  // `&'static` const promotion for both inferred and `as Type` forms.
  const REF_B: &'static B32 = &b!("0xa905_9cbb");
  const REF_H: &'static H32 = &h!("0xdead_beef");
  let prom_b: &'static B32 = &b!("0xa905_9cbb" as B32);
  let prom_h: &'static H32 = &h!("0xdead_beef" as H32);
  assert_eq!(*REF_B, *prom_b);
  assert_eq!(*REF_H, *prom_h);

  // Inferred via method argument (&Self).
  assert!(VITALIK.ct_eq(&h!("0xd8da6bf26964af9d7eed9e03e53415d37aa96045")));
  assert_eq!(
    VITALIK.xor_distance(&h!("0xd8da6bf26964af9d7eed9e03e53415d37aa96045")),
    H160::ZERO
  );
}

#[test]
fn generic_fixed_byte_seq_on_fixed_hash_and_bytes() {
  fn exercise<T: FixedByteSeq>(hex: &str) {
    let z = T::zero();
    assert!(z.is_zero());
    assert_eq!(z.clone().into_option(), None);
    let parsed = T::try_from_hex_str(hex).unwrap();
    let parsed_unwrap = T::from_hex_str(hex);
    assert!(parsed.ct_eq(&parsed_unwrap));
    assert!(!parsed.ct_eq(&z));
    assert_eq!(parsed.clone().into_option(), Some(parsed.clone()));
    assert_eq!(parsed.to_string().parse::<T>(), Ok(parsed.clone()));
    let mut buf = vec![0u8; T::BYTES];
    parsed.copy_be_bytes_to(&mut buf);
    assert_eq!(T::try_from_slice(&buf), Ok(parsed.clone()));
    assert_eq!(parsed.count_ones() + parsed.count_zeros(), T::BITS);
    assert!(parsed.leading_zeros() <= T::BITS);
    assert!(parsed.trailing_zeros() <= T::BITS);
  }

  fn exercise_const<T: ConstFixedByteSeq>(hex: &str) {
    assert!(T::ZERO.is_zero());
    exercise::<T>(hex);
  }

  exercise_const::<B32>("0xa9059cbb");
  exercise_const::<H32>("0xa9059cbb");
  exercise_const::<B160>("0xd8da6bf26964af9d7eed9e03e53415d37aa96045");
  exercise_const::<H160>("0xd8da6bf26964af9d7eed9e03e53415d37aa96045");
  exercise_const::<H256>("0x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef");

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    let hex256 = "0x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    exercise::<FixedHash<U256, std::boxed::Box<[u64; 4]>>>(hex256);
    exercise::<FixedHash<U256, std::rc::Rc<[u64; 4]>>>(hex256);
    #[cfg(target_has_atomic = "ptr")]
    exercise::<FixedHash<U256, std::sync::Arc<[u64; 4]>>>(hex256);
    #[cfg(all(feature = "triomphe", target_has_atomic = "ptr"))]
    exercise::<FixedHash<U256, triomphe::Arc<[u64; 4]>>>(hex256);
  }
}

#[test]
fn web3_type_identities_layouts_and_macros() {
  assert_eq!(TypeId::of::<web3::Address>(), TypeId::of::<H160>());
  assert_eq!(TypeId::of::<web3::Address>(), TypeId::of::<HashBytes<20>>());
  assert_eq!(TypeId::of::<web3::TxHash>(), TypeId::of::<H256>());
  assert_eq!(TypeId::of::<web3::TxHash>(), TypeId::of::<HashBytes<32>>());
  assert_eq!(TypeId::of::<web3::BlockHash>(), TypeId::of::<H256>());
  assert_eq!(TypeId::of::<web3::StorageKey>(), TypeId::of::<H256>());
  assert_eq!(TypeId::of::<web3::Selector>(), TypeId::of::<B32>());
  assert_eq!(TypeId::of::<web3::BlockNonce>(), TypeId::of::<B64>());
  assert_eq!(TypeId::of::<web3::Bloom>(), TypeId::of::<B2048>());
  assert_eq!(TypeId::of::<web3::CompressedPubkey>(), TypeId::of::<H264>());
  assert_eq!(TypeId::of::<web3::EthSignature>(), TypeId::of::<H520>());
  assert_eq!(TypeId::of::<web3::Pubkey>(), TypeId::of::<H256>());
  assert_eq!(TypeId::of::<web3::Signature>(), TypeId::of::<H512>());
  assert_eq!(TypeId::of::<web3::U256>(), TypeId::of::<u256>());
  assert_eq!(TypeId::of::<web3::I256>(), TypeId::of::<i256>());

  assert_eq!(size_of::<web3::Address>(), 20);
  assert_eq!(align_of::<web3::Address>(), 1);
  assert_eq!(size_of::<web3::Selector>(), 4);
  assert_eq!(size_of::<web3::BlockNonce>(), 8);
  assert_eq!(size_of::<web3::TxHash>(), 32);
  assert_eq!(size_of::<web3::CompressedPubkey>(), 33);
  assert_eq!(align_of::<web3::CompressedPubkey>(), 1);
  assert_eq!(size_of::<web3::Signature>(), 64);
  assert_eq!(size_of::<web3::EthSignature>(), 65);
  assert_eq!(align_of::<web3::EthSignature>(), 1);
  assert_eq!(size_of::<web3::Bloom>(), 256);

  #[cfg(any(feature = "std", feature = "alloc"))]
  {
    assert_eq!(
      TypeId::of::<web3::BoxedBloom>(),
      TypeId::of::<FixedBytes<typenum::U2048, std::boxed::Box<[u64; 32]>>>()
    );
    assert_eq!(size_of::<web3::BoxedBloom>(), size_of::<usize>());
    assert_eq!(size_of::<Option<web3::BoxedBloom>>(), size_of::<usize>());
    let bloom = web3::BoxedBloom::zero();
    assert!(bloom.is_zero());
  }

  // Re-exported macros from `web3`.
  let sel: web3::Selector = web3::b!("0xa905_9cbb");
  let addr: web3::Address = web3::h!("0xd8da6bf26964af9d7eed9e03e53415d37aa96045");
  let amount: web3::U256 = web3::n!(1_000_000_000_000_000_000);
  let price: crate::Decimal<typenum::U10, typenum::U2> = web3::dec!(123.45);
  assert_eq!(sel.to_string(), "0xa9059cbb");
  assert_eq!(addr.abbr().to_string(), "0xd8da6bf2..7aa96045");
  assert_eq!(amount.to_string(), "1000000000000000000");
  assert_eq!(price.to_string(), "123.45");
}

#[cfg(any(feature = "std", feature = "alloc"))]
#[test]
fn heap_fixed_hash_operations() {
  use std::{boxed::Box, rc::Rc};
  use typenum::U160;

  type BoxH256 = FixedHash<U256, Box<[u64; 4]>>;
  type BoxH160 = FixedHash<U160, Box<[u8; 20]>>;
  type RcH256 = FixedHash<U256, Rc<[u64; 4]>>;

  let a =
    BoxH256::from_hex_str("0x8000000000000000000000000000000000000000000000000000000000000000");
  let b_val =
    BoxH256::from_hex_str("0x8800000000000000000000000000000000000000000000000000000000000000");
  assert_eq!(a.common_prefix_len(&b_val), 4);
  assert_eq!(a.xor_distance(&b_val), &a ^ &b_val);
  assert!(a.ct_eq(&a.clone()));
  assert!(!a.ct_eq(&b_val));
  assert_eq!(BoxH256::zero().into_option(), None);
  assert!(a.clone().into_option().is_some());

  // Abbr is Copy even on non-Copy Box<...>.
  let abbr = a.abbr();
  let abbr2 = abbr;
  assert_eq!(abbr.to_string(), "0x80000000..00000000");
  assert_eq!(abbr2.to_string(), "0x80000000..00000000");

  // Mutable heap accessors on BoxH160 / BoxH256.
  let mut h160 = BoxH160::from(Box::new([0x11u8; 20]));
  assert_eq!(h160.as_bytes()[0], 0x11);
  assert_eq!(h160.as_slice().len(), 20);
  h160.as_bytes_mut()[0] = 0x22;
  h160.as_mut_slice()[19] = 0x33;
  let boxed: Box<[u8; 20]> = h160.into();
  assert_eq!(boxed[0], 0x22);
  assert_eq!(boxed[19], 0x33);

  let mut h256 = BoxH256::zero();
  h256.as_words_mut()[0] = 0x1234;
  assert_eq!(h256.as_words()[0], 0x1234);

  // Rc sharing and queries.
  let r1 =
    RcH256::from_hex_str("0x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef");
  let r2 = r1.clone();
  assert!(r1.ct_eq(&r2));
  assert_eq!(r1.common_prefix_len(&r2), 256);
  assert_eq!(r1.abbr().to_string(), "0x01234567..89abcdef");
}
