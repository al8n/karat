//! Storage traits ([`BytesRepr`], [`BytesReprMut`], [`InlineBytesRepr`]) and core kernels for
//! native registers (`u8`..`u128`) and MSB-first word/byte arrays (`[u8; N]`..`[u128; N]`).

use core::{
  cmp::Ordering,
  hash::{Hash, Hasher},
  hint::black_box,
};

use super::{ParseBytesError, TryFromSliceError};
use crate::{integer::byte_count, layout::Token};

pub(crate) use sealed::BytesCore;
pub(super) use sealed::{BytesCoreMut, InlineBytesConsts};

mod sealed {
  use core::{cmp::Ordering, hash::Hasher};

  use super::{BytesRepr, ParseBytesError, TryFromSliceError};
  use crate::layout::Token;

  /// Seals [`BytesRepr`](super::BytesRepr) and provides storage-polymorphic operations on the
  /// canonical big-endian bit-sequence representation.
  ///
  /// Every method takes a [`Token`] so external crates cannot invoke sealed core methods even
  /// when `R: BytesRepr` is in scope.
  pub trait BytesCore: Sized {
    /// The inline storage that computes operations for this storage (`Self` for inline storages,
    /// `[L; N]` for heap storages).
    type Inline: BytesCore;

    /// Borrows the value in its inline storage.
    fn inline(&self, token: Token) -> &Self::Inline;

    /// Wraps an inline value in this storage (allocating once for heap storages).
    fn from_inline(value: Self::Inline, token: Token) -> Self;

    /// Stores `value` into `self` (in place for inline storages and `Box`, or replacing the
    /// pointer with a new allocation for shared pointers).
    fn set_inline(&mut self, value: Self::Inline, token: Token);

    /// All zero bits.
    fn zero(token: Token) -> Self;

    /// Returns `true` if every bit is zero.
    fn is_zero(&self, token: Token) -> bool;

    /// Branchless constant-time equality across all words/bytes.
    fn ct_eq(&self, other: &Self, token: Token) -> bool;

    /// Compares two values in big-endian lexicographical order.
    fn compare(&self, other: &Self, token: Token) -> Ordering;

    /// Hashes the canonical `ceil(bits / 8)` big-endian wire bytes identically to `[u8]` and
    /// `[u8; BYTES]`.
    fn hash_bytes<H: Hasher>(&self, bits: u32, state: &mut H, token: Token);

    /// Fills all `bits / 8` active bytes (where `bits` is a multiple of 8) with `byte`, leaving
    /// any leading storage bytes zero.
    fn repeat_byte(byte: u8, bits: u32, token: Token) -> Self;

    /// Writes `out.len()` (`== ceil(bits / 8)`) canonical big-endian wire bytes into `out`.
    fn write_be_bytes(&self, out: &mut [u8], token: Token);

    /// Reads exact `ceil(bits / 8)` big-endian wire bytes from `src`, rejecting wrong lengths and
    /// non-zero bits at or above `bits`.
    fn try_read_be_bytes(src: &[u8], bits: u32, token: Token) -> Result<Self, TryFromSliceError>;

    /// Parses optional `0x`/`0X` plus exact `2 * ceil(bits / 8)` ASCII hex digits, rejecting
    /// non-zero bits at or above `bits`.
    fn try_from_hex_str(src: &str, bits: u32, token: Token) -> Result<Self, ParseBytesError>;

    /// Returns canonical big-endian wire byte `index` (`0 <= index < ceil(bits / 8)`, `0` = MSB).
    fn be_byte_at(&self, index: usize, bits: u32, token: Token) -> u8;

    /// Builds a value of `bits` bits whose canonical big-endian wire bytes `0..ceil(bits / 8)`
    /// (`0` = MSB) are provided by `byte_at`, masking any bits at or above `bits` to zero.
    fn from_be_byte_fn(bits: u32, byte_at: impl Fn(usize) -> u8, token: Token) -> Self;

    /// Returns the 64-bit word at `index` (LSB-first: bits `64 * index..64 * index + 64`), or
    /// zero beyond the storage.
    fn le_word(&self, index: usize, bits: u32, token: Token) -> u64;

    /// Builds a value of `bits` bits from LSB-first 64-bit words, masking bits at or above `bits`
    /// to zero.
    fn from_le_words(word: impl Fn(usize) -> u64, bits: u32, token: Token) -> Self;

    /// Bitwise AND (`self & rhs`).
    fn and(&self, rhs: &Self, token: Token) -> Self;

    /// Bitwise OR (`self | rhs`).
    fn or(&self, rhs: &Self, token: Token) -> Self;

    /// Bitwise XOR (`self ^ rhs`).
    fn xor(&self, rhs: &Self, token: Token) -> Self;

    /// Bitwise NOT (`!self`) masked to `bits` active bits.
    fn not_bits(&self, bits: u32, token: Token) -> Self;

    /// Logical left shift toward MSB by `rhs` bits, masking bits `>= bits` to zero (`rhs >= bits`
    /// yields zero).
    fn shl_bits(&self, rhs: u32, bits: u32, token: Token) -> Self;

    /// Logical right shift toward LSB by `rhs` bits, filling high bits with zero (`rhs >= bits`
    /// yields zero).
    fn shr_bits(&self, rhs: u32, bits: u32, token: Token) -> Self;

    /// Returns bit `index` (`0` = LSB, `bits - 1` = MSB), or `false` if `index >= bits`.
    fn bit(&self, index: u32, bits: u32, token: Token) -> bool;

    /// Number of set bits.
    fn count_ones(&self, token: Token) -> u32;

    /// Number of leading zero bits from MSB (`bits - 1`) down, returning `bits` for zero.
    fn leading_zeros_bits(&self, bits: u32, token: Token) -> u32;

    /// Number of trailing zero bits from LSB (`0`) up, returning `bits` for zero.
    fn trailing_zeros_bits(&self, bits: u32, token: Token) -> u32;

    /// Number of leading one bits from MSB (`bits - 1`) down.
    fn leading_ones_bits(&self, bits: u32, token: Token) -> u32;

    /// Number of trailing one bits from LSB (`0`) up.
    fn trailing_ones_bits(&self, bits: u32, token: Token) -> u32;

    /// Reverses the `bits` active bits.
    fn reverse_bits_bits(&self, bits: u32, token: Token) -> Self;

    /// Rotates the `bits` active bits left by `n` places modulo `bits`.
    fn rotate_left_bits(&self, n: u32, bits: u32, token: Token) -> Self;

    /// Rotates the `bits` active bits right by `n` places modulo `bits`.
    fn rotate_right_bits(&self, n: u32, bits: u32, token: Token) -> Self;

    /// Reverses the `bits / 8` active bytes (requires `bits` to be a multiple of 8).
    fn swap_bytes_bits(&self, bits: u32, token: Token) -> Self;
  }

  /// Seals [`BytesReprMut`](super::BytesReprMut): storages that mutate their value in place.
  pub trait BytesCoreMut: BytesCore {
    /// Sets bit `index` (`0` = LSB) to `value`, panicking if `index >= bits`.
    #[track_caller]
    fn set_bit(&mut self, index: u32, value: bool, bits: u32, token: Token);
  }

  /// Seals [`InlineBytesRepr`](super::InlineBytesRepr) and supplies `const ZERO`.
  pub trait InlineBytesConsts: BytesRepr + Copy {
    /// All zero bits.
    const ZERO: Self;
  }
}

/// Any storage of [`FixedBytes`](crate::FixedBytes).
///
/// Implemented for native unsigned registers (`u8`, `u16`, `u32`, `u64`, `u128`), big-endian
/// byte and MSB-first word arrays (`[u8; N]`, `[u16; N]`, `[u32; N]`, `[u64; N]`, `[u128; N]`),
/// and — with the `std` or `alloc` feature — heap allocations `Box<[L; N]>`, `Rc<[L; N]>`, and
/// `Arc<[L; N]>` (plus `triomphe::Arc<[L; N]>` under the `triomphe` feature on targets with
/// atomic pointers). This trait is sealed and cannot be implemented outside this crate.
#[diagnostic::on_unimplemented(
  message = "`{Self}` is not a storage of `FixedBytes`",
  note = "`FixedBytes` stores `u8` to `u128` or an array `[u8; N]` to `[u128; N]`",
  note = "heap storages wrap such an array in `Box`, `Rc`, `Arc`, or `triomphe::Arc`"
)]
pub trait BytesRepr: Eq + Clone + BytesCore {}

/// A [`BytesRepr`] that holds its bytes or words in place, enabling compound assignment operators
/// (`&=`, `|=`, `^=`, `<<=`, `>>=`) and [`FixedBytes::set_bit`](crate::FixedBytes::set_bit).
///
/// Implemented by `u8`..`u128`, `[u8; N]`..`[u128; N]`, and `Box<[L; N]>`. Not implemented by
/// shared pointers (`Rc`, `Arc`, `triomphe::Arc`). This trait is sealed and cannot be implemented
/// outside this crate.
pub trait BytesReprMut: BytesRepr + BytesCoreMut {}

/// An inline `Copy` [`BytesReprMut`] (`u8`..`u128` and `[u8; N]`..`[u128; N]`), enabling
/// [`FixedBytes::ZERO`](crate::FixedBytes::ZERO) and inherent `const fn` constructors.
///
/// Heap storages do not implement this trait. This trait is sealed and cannot be implemented
/// outside this crate.
pub trait InlineBytesRepr: BytesReprMut + Copy + InlineBytesConsts {}

/// Panics when a bit index is `>= Bits`, reporting the caller.
#[cold]
#[track_caller]
pub(super) const fn bit_index_panic() -> ! {
  panic!("bit index out of range")
}

/// Panics when a byte index is `>= BYTES`, reporting the caller.
#[cold]
#[track_caller]
pub(super) const fn byte_index_panic() -> ! {
  panic!("byte index out of range")
}

/// Panics when `copy_be_bytes_to` receives a destination slice whose length is not `BYTES`.
#[cold]
#[track_caller]
pub(super) const fn copy_len_panic() -> ! {
  panic!("copy_be_bytes_to: destination slice length does not match `BYTES`")
}

/// Panics when `from_hex_str` receives an invalid hexadecimal string, reporting the caller.
#[cold]
#[track_caller]
pub(crate) const fn hex_str_panic(err: ParseBytesError) -> ! {
  match err {
    ParseBytesError::Prefix => panic!("hex string is missing the 0x prefix"),
    ParseBytesError::Length => panic!("hex string length does not match type width"),
    ParseBytesError::InvalidDigit => panic!("hex string contains a non-hexadecimal character"),
    ParseBytesError::Overflow => panic!("hex string sets bits above the bit width of the type"),
  }
}

/// Decodes a single ASCII hexadecimal character (`0-9`, `a-f`, `A-F`) into its nibble `0..=15`.
#[inline]
pub(crate) const fn decode_hex_nibble(c: u8) -> Option<u8> {
  match c {
    b'0'..=b'9' => Some(c - b'0'),
    b'a'..=b'f' => Some(c - b'a' + 10),
    b'A'..=b'F' => Some(c - b'A' + 10),
    _ => None,
  }
}

/// Decodes two validated ASCII hexadecimal digits into one byte.
#[inline(always)]
const fn decode_hex_byte(hi: u8, lo: u8) -> u8 {
  let h = match decode_hex_nibble(hi) {
    Some(v) => v,
    None => 0,
  };
  let l = match decode_hex_nibble(lo) {
    Some(v) => v,
    None => 0,
  };
  (h << 4) | l
}

/// Returns the next hexadecimal nibble in `bytes` starting at `i` (skipping `_` separators) and
/// the index immediately after it.
#[inline]
pub(crate) const fn next_hex_nibble(bytes: &[u8], mut i: usize) -> (u8, usize) {
  while i < bytes.len() {
    let b = bytes[i];
    i += 1;
    if let Some(v) = decode_hex_nibble(b) {
      return (v, i);
    }
  }
  (0, i)
}

/// Returns the next byte formed from two hexadecimal nibbles in `bytes` (skipping `_` separators)
/// and the index immediately after the second nibble.
#[inline]
pub(crate) const fn next_hex_byte(bytes: &[u8], i: usize) -> (u8, usize) {
  let (hi, i) = next_hex_nibble(bytes, i);
  let (lo, i) = next_hex_nibble(bytes, i);
  ((hi << 4) | lo, i)
}

/// Validates a hexadecimal string with optional `0x` or `0X` prefix and exact `2 * ceil(bits / 8)`
/// ASCII hex digits, checking rules in order: `Length`, `InvalidDigit`, `Overflow`.
pub(crate) const fn check_hex_str(src: &str, bits: u32) -> Result<&[u8], ParseBytesError> {
  let digits = match src.as_bytes() {
    [b'0', b'x' | b'X', rest @ ..] => rest,
    bytes => bytes,
  };
  let expected = 2 * (bits.div_ceil(8) as u64);
  if (digits.len() as u64) != expected {
    return Err(ParseBytesError::Length);
  }
  let mut i = 0;
  while i < digits.len() {
    if decode_hex_nibble(digits[i]).is_none() {
      return Err(ParseBytesError::InvalidDigit);
    }
    i += 1;
  }
  if digits.len() >= 2 {
    let rem = bits % 8;
    if rem != 0 {
      let first = decode_hex_byte(digits[0], digits[1]);
      if (first >> rem) != 0 {
        return Err(ParseBytesError::Overflow);
      }
    }
  }
  Ok(digits)
}

/// Generates `const fn` core helpers plus `BytesRepr`, `BytesReprMut`, `InlineBytesRepr`,
/// `BytesCore`, `BytesCoreMut`, and `InlineBytesConsts` for each native unsigned integer.
macro_rules! native_bytes_repr {
  ($($native:ident => $mod_name:ident),+ $(,)?) => {$(
    pub(crate) mod $mod_name {
      use super::*;

      #[inline(always)]
      pub(crate) const fn ct_eq(a: $native, b: $native) -> bool {
        black_box(a ^ b) == 0
      }

      #[inline]
      pub(crate) const fn from_hex_digits(digits: &[u8]) -> $native {
        let mut out: $native = 0;
        let mut i = 0;
        while i < digits.len() {
          let nibble = match decode_hex_nibble(digits[i]) {
            Some(v) => v as $native,
            None => 0,
          };
          out = (out << 4) | nibble;
          i += 1;
        }
        out
      }

      #[inline]
      pub(crate) const fn from_hex_digits_sep(digits: &[u8]) -> $native {
        let mut out: $native = 0;
        let mut i = 0;
        while i < digits.len() {
          if let Some(v) = decode_hex_nibble(digits[i]) {
            out = (out << 4) | (v as $native);
          }
          i += 1;
        }
        out
      }

      #[inline]
      pub(crate) const fn try_from_hex_str(
        src: &str,
        bits: u32,
      ) -> Result<$native, ParseBytesError> {
        match check_hex_str(src, bits) {
          Ok(digits) => Ok(from_hex_digits(digits)),
          Err(err) => Err(err),
        }
      }

      #[inline(always)]
      pub(in crate::bytes) const fn low_mask(bits: u32) -> $native {
        if bits == 0 {
          0
        } else if bits >= <$native>::BITS {
          <$native>::MAX
        } else {
          ((1 as $native) << bits) - 1
        }
      }

      #[inline]
      pub(in crate::bytes) const fn repeat_byte(byte: u8, bytes: usize) -> $native {
        let mut raw = [0u8; size_of::<$native>()];
        let offset = raw.len() - bytes;
        let mut i = offset;
        while i < raw.len() {
          raw[i] = byte;
          i += 1;
        }
        <$native>::from_be_bytes(raw)
      }

      #[inline]
      pub(in crate::bytes) const fn to_be_bytes<const M: usize>(value: $native) -> [u8; M] {
        let raw = value.to_be_bytes();
        let mut out = [0u8; M];
        let offset = raw.len() - M;
        let mut i = 0;
        while i < M {
          out[i] = raw[offset + i];
          i += 1;
        }
        out
      }

      #[inline]
      pub(in crate::bytes) const fn checked_from_be_bytes<const M: usize>(
        bytes: [u8; M],
        bits: u32,
      ) -> Option<$native> {
        if M == 0 {
          return Some(0);
        }
        let rem = bits % 8;
        if rem != 0 && (bytes[0] >> rem) != 0 {
          return None;
        }
        Some(from_be_bytes_raw(bytes))
      }

      #[inline]
      pub(in crate::bytes) const fn from_be_bytes_raw<const M: usize>(bytes: [u8; M]) -> $native {
        let mut raw = [0u8; size_of::<$native>()];
        let offset = raw.len() - M;
        let mut i = 0;
        while i < M {
          raw[offset + i] = bytes[i];
          i += 1;
        }
        <$native>::from_be_bytes(raw)
      }

      #[inline]
      fn write_be_bytes_slice(value: $native, out: &mut [u8]) {
        let raw = value.to_be_bytes();
        let offset = raw.len() - out.len();
        out.copy_from_slice(&raw[offset..]);
      }

      #[inline]
      fn try_read_be_bytes_slice(src: &[u8], bits: u32) -> Result<$native, TryFromSliceError> {
        let bytes = byte_count(bits);
        if src.len() != bytes {
          return Err(TryFromSliceError::Length);
        }
        if bytes == 0 {
          return Ok(0);
        }
        let rem = bits % 8;
        if rem != 0 && (src[0] >> rem) != 0 {
          return Err(TryFromSliceError::Overflow);
        }
        let mut raw = [0u8; size_of::<$native>()];
        let offset = raw.len() - bytes;
        raw[offset..].copy_from_slice(src);
        Ok(<$native>::from_be_bytes(raw))
      }

      impl BytesRepr for $native {}
      impl BytesReprMut for $native {}
      impl InlineBytesRepr for $native {}

      impl InlineBytesConsts for $native {
        const ZERO: Self = 0;
      }

      impl BytesCoreMut for $native {
        #[inline]
        #[track_caller]
        fn set_bit(&mut self, index: u32, value: bool, bits: u32, _: Token) {
          if index >= bits {
            bit_index_panic();
          }
          let mask = (1 as $native) << index;
          if value {
            *self |= mask;
          } else {
            *self &= !mask;
          }
        }
      }

      impl BytesCore for $native {
        type Inline = Self;

        #[inline(always)]
        fn inline(&self, _: Token) -> &Self {
          self
        }

        #[inline(always)]
        fn from_inline(value: Self, _: Token) -> Self {
          value
        }

        #[inline(always)]
        fn set_inline(&mut self, value: Self, _: Token) {
          *self = value;
        }

        #[inline(always)]
        fn zero(_: Token) -> Self {
          0
        }

        #[inline(always)]
        fn is_zero(&self, _: Token) -> bool {
          *self == 0
        }

        #[inline(always)]
        fn ct_eq(&self, other: &Self, _: Token) -> bool {
          ct_eq(*self, *other)
        }

        #[inline(always)]
        fn compare(&self, other: &Self, _: Token) -> Ordering {
          self.cmp(other)
        }

        #[inline]
        fn hash_bytes<H: Hasher>(&self, bits: u32, state: &mut H, _: Token) {
          let bytes = byte_count(bits);
          let raw = self.to_be_bytes();
          Hash::hash(&raw[raw.len() - bytes..], state);
        }

        #[inline]
        fn repeat_byte(byte: u8, bits: u32, _: Token) -> Self {
          repeat_byte(byte, byte_count(bits))
        }

        #[inline]
        fn write_be_bytes(&self, out: &mut [u8], _: Token) {
          write_be_bytes_slice(*self, out);
        }

        #[inline]
        fn try_read_be_bytes(src: &[u8], bits: u32, _: Token) -> Result<Self, TryFromSliceError> {
          try_read_be_bytes_slice(src, bits)
        }

        #[inline]
        fn try_from_hex_str(src: &str, bits: u32, _: Token) -> Result<Self, ParseBytesError> {
          try_from_hex_str(src, bits)
        }

        #[inline]
        fn be_byte_at(&self, index: usize, bits: u32, _: Token) -> u8 {
          let bytes = byte_count(bits);
          let raw = self.to_be_bytes();
          raw[raw.len() - bytes + index]
        }

        #[inline]
        fn from_be_byte_fn(bits: u32, byte_at: impl Fn(usize) -> u8, _: Token) -> Self {
          let bytes = byte_count(bits);
          let mut raw = [0u8; size_of::<$native>()];
          let offset = raw.len() - bytes;
          for (i, slot) in raw[offset..].iter_mut().enumerate() {
            *slot = byte_at(i);
          }
          <$native>::from_be_bytes(raw) & low_mask(bits)
        }

        native_bytes_repr!(@le_word $native);

        #[inline(always)]
        fn and(&self, rhs: &Self, _: Token) -> Self {
          *self & *rhs
        }

        #[inline(always)]
        fn or(&self, rhs: &Self, _: Token) -> Self {
          *self | *rhs
        }

        #[inline(always)]
        fn xor(&self, rhs: &Self, _: Token) -> Self {
          *self ^ *rhs
        }

        #[inline(always)]
        fn not_bits(&self, bits: u32, _: Token) -> Self {
          (!*self) & low_mask(bits)
        }

        #[inline]
        fn shl_bits(&self, rhs: u32, bits: u32, _: Token) -> Self {
          if rhs >= bits {
            0
          } else {
            (*self << rhs) & low_mask(bits)
          }
        }

        #[inline]
        fn shr_bits(&self, rhs: u32, bits: u32, _: Token) -> Self {
          if rhs >= bits {
            0
          } else {
            *self >> rhs
          }
        }

        #[inline]
        fn bit(&self, index: u32, bits: u32, _: Token) -> bool {
          if index >= bits {
            false
          } else {
            ((*self >> index) & 1) != 0
          }
        }

        #[inline(always)]
        fn count_ones(&self, _: Token) -> u32 {
          <$native>::count_ones(*self)
        }

        #[inline]
        fn leading_zeros_bits(&self, bits: u32, _: Token) -> u32 {
          if bits == 0 {
            0
          } else {
            self.leading_zeros() - (<$native>::BITS - bits)
          }
        }

        #[inline]
        fn trailing_zeros_bits(&self, bits: u32, _: Token) -> u32 {
          if *self == 0 {
            bits
          } else {
            self.trailing_zeros()
          }
        }

        #[inline]
        fn leading_ones_bits(&self, bits: u32, _: Token) -> u32 {
          if bits == 0 {
            0
          } else {
            (*self << (<$native>::BITS - bits)).leading_ones()
          }
        }

        #[inline]
        fn trailing_ones_bits(&self, bits: u32, _: Token) -> u32 {
          self.trailing_ones().min(bits)
        }

        #[inline]
        fn reverse_bits_bits(&self, bits: u32, _: Token) -> Self {
          if bits == 0 {
            0
          } else {
            self.reverse_bits() >> (<$native>::BITS - bits)
          }
        }

        #[inline]
        fn rotate_left_bits(&self, n: u32, bits: u32, _: Token) -> Self {
          if bits == 0 {
            return 0;
          }
          let shift = n % bits;
          if shift == 0 {
            *self
          } else {
            ((*self << shift) | (*self >> (bits - shift))) & low_mask(bits)
          }
        }

        #[inline]
        fn rotate_right_bits(&self, n: u32, bits: u32, _: Token) -> Self {
          if bits == 0 {
            return 0;
          }
          let shift = n % bits;
          if shift == 0 {
            *self
          } else {
            ((*self >> shift) | (*self << (bits - shift))) & low_mask(bits)
          }
        }

        #[inline]
        fn swap_bytes_bits(&self, bits: u32, _: Token) -> Self {
          if bits == 0 {
            0
          } else {
            self.swap_bytes() >> (<$native>::BITS - bits)
          }
        }
      }
    }
  )+};
  (@le_word u128) => {
    #[inline]
    fn le_word(&self, index: usize, _: u32, _: Token) -> u64 {
      match index {
        0 => *self as u64,
        1 => (*self >> 64) as u64,
        _ => 0,
      }
    }

    #[inline]
    fn from_le_words(word: impl Fn(usize) -> u64, bits: u32, _: Token) -> Self {
      if bits == 0 {
        return 0;
      }
      let low = u128::from(word(0));
      let combined = if bits > 64 {
        low | (u128::from(word(1)) << 64)
      } else {
        low
      };
      combined & low_mask(bits)
    }
  };
  (@le_word $native:ident) => {
    #[inline]
    fn le_word(&self, index: usize, _: u32, _: Token) -> u64 {
      if index == 0 {
        u64::from(*self)
      } else {
        0
      }
    }

    #[inline]
    fn from_le_words(word: impl Fn(usize) -> u64, bits: u32, _: Token) -> Self {
      if bits == 0 {
        0
      } else {
        (word(0) as $native) & low_mask(bits)
      }
    }
  };
}

native_bytes_repr!(
  u8 => native_u8,
  u16 => native_u16,
  u32 => native_u32,
  u64 => native_u64,
  u128 => native_u128,
);

/// Generates `const fn` core helpers plus `BytesRepr`, `BytesReprMut`, `InlineBytesRepr`,
/// `BytesCore`, `BytesCoreMut`, and `InlineBytesConsts` for MSB-first word/byte arrays
/// `[$limb; N]`.
macro_rules! array_bytes_repr {
  ($($limb:ident => $mod_name:ident, $hash_kind:ident, $word_kind:ident);+ $(;)?) => {$(
    pub(crate) mod $mod_name {
      use super::*;

      const WORD_BITS: u32 = <$limb>::BITS;
      const WORD_BYTES: usize = size_of::<$limb>();

      array_bytes_repr!(@byte_pos $hash_kind);
      array_bytes_repr!(@hash_helpers $limb, $hash_kind);

      #[inline]
      pub(crate) const fn ct_eq<const N: usize>(a: &[$limb; N], b: &[$limb; N]) -> bool {
        let mut diff: $limb = 0;
        let mut i = 0;
        while i < N {
          diff |= a[i] ^ b[i];
          i += 1;
        }
        black_box(diff) == 0
      }

      #[inline]
      pub(crate) const fn xor<const N: usize>(a: &[$limb; N], b: &[$limb; N]) -> [$limb; N] {
        let mut out = [0; N];
        let mut i = 0;
        while i < N {
          out[i] = a[i] ^ b[i];
          i += 1;
        }
        out
      }

      #[inline]
      pub(crate) const fn from_hex_digits<const N: usize>(digits: &[u8]) -> [$limb; N] {
        let mut out = [0; N];
        let bytes = digits.len() / 2;
        if bytes == 0 {
          return out;
        }
        let skip = N * WORD_BYTES - bytes;
        let (first_w, first_b) = word_and_byte(skip);
        let mut pos = 0usize;
        let mut first_buf = [0u8; WORD_BYTES];
        let mut b = first_b;
        while b < WORD_BYTES {
          first_buf[b] = decode_hex_byte(digits[pos], digits[pos + 1]);
          pos += 2;
          b += 1;
        }
        out[first_w] = <$limb>::from_be_bytes(first_buf);
        let mut w = first_w + 1;
        while w < N {
          let mut buf = [0u8; WORD_BYTES];
          let mut j = 0;
          while j < WORD_BYTES {
            buf[j] = decode_hex_byte(digits[pos], digits[pos + 1]);
            pos += 2;
            j += 1;
          }
          out[w] = <$limb>::from_be_bytes(buf);
          w += 1;
        }
        out
      }

      #[inline]
      pub(crate) const fn from_hex_digits_sep<const N: usize>(
        digits: &[u8],
        bytes: usize,
      ) -> [$limb; N] {
        let mut out = [0; N];
        if bytes == 0 {
          return out;
        }
        let skip = N * WORD_BYTES - bytes;
        let (first_w, first_b) = word_and_byte(skip);
        let mut pos = 0usize;
        let mut first_buf = [0u8; WORD_BYTES];
        let mut b = first_b;
        while b < WORD_BYTES {
          let (byte, next) = next_hex_byte(digits, pos);
          first_buf[b] = byte;
          pos = next;
          b += 1;
        }
        out[first_w] = <$limb>::from_be_bytes(first_buf);
        let mut w = first_w + 1;
        while w < N {
          let mut buf = [0u8; WORD_BYTES];
          let mut j = 0;
          while j < WORD_BYTES {
            let (byte, next) = next_hex_byte(digits, pos);
            buf[j] = byte;
            pos = next;
            j += 1;
          }
          out[w] = <$limb>::from_be_bytes(buf);
          w += 1;
        }
        out
      }

      #[inline]
      pub(crate) const fn try_from_hex_str<const N: usize>(
        src: &str,
        bits: u32,
      ) -> Result<[$limb; N], ParseBytesError> {
        match check_hex_str(src, bits) {
          Ok(digits) => Ok(from_hex_digits(digits)),
          Err(err) => Err(err),
        }
      }

      #[inline]
      pub(in crate::bytes) const fn is_zero<const N: usize>(words: &[$limb; N]) -> bool {
        let mut i = 0;
        while i < N {
          if words[i] != 0 {
            return false;
          }
          i += 1;
        }
        true
      }

      #[inline]
      pub(in crate::bytes) const fn mask_top<const N: usize>(words: &mut [$limb; N], bits: u32) {
        if bits == 0 {
          let mut i = 0;
          while i < N {
            words[i] = 0;
            i += 1;
          }
          return;
        }
        let active = bits.div_ceil(WORD_BITS) as usize;
        let first = N - active;
        let mut i = 0;
        while i < first {
          words[i] = 0;
          i += 1;
        }
        let rem = bits % WORD_BITS;
        if rem != 0 {
          words[first] &= ((1 as $limb) << rem) - 1;
        }
      }

      #[inline]
      pub(in crate::bytes) const fn repeat_byte<const N: usize>(
        byte: u8,
        bytes: usize,
      ) -> [$limb; N] {
        let mut out = [0; N];
        if bytes == 0 {
          return out;
        }
        let skip = N * WORD_BYTES - bytes;
        let (first_w, first_b) = word_and_byte(skip);
        let mut first_buf = [0u8; WORD_BYTES];
        let mut b = first_b;
        while b < WORD_BYTES {
          first_buf[b] = byte;
          b += 1;
        }
        out[first_w] = <$limb>::from_be_bytes(first_buf);
        let full = <$limb>::from_be_bytes([byte; WORD_BYTES]);
        let mut w = first_w + 1;
        while w < N {
          out[w] = full;
          w += 1;
        }
        out
      }

      #[inline]
      pub(in crate::bytes) const fn to_be_bytes<const N: usize, const M: usize>(
        words: &[$limb; N],
      ) -> [u8; M] {
        let mut out = [0u8; M];
        if M == 0 {
          return out;
        }
        let skip = N * WORD_BYTES - M;
        let (first_w, first_b) = word_and_byte(skip);
        let first_bytes = words[first_w].to_be_bytes();
        let mut pos = 0;
        let mut b = first_b;
        while b < WORD_BYTES {
          out[pos] = first_bytes[b];
          pos += 1;
          b += 1;
        }
        let mut w = first_w + 1;
        while w < N {
          let wb = words[w].to_be_bytes();
          let mut j = 0;
          while j < WORD_BYTES {
            out[pos] = wb[j];
            pos += 1;
            j += 1;
          }
          w += 1;
        }
        out
      }

      #[inline]
      pub(in crate::bytes) const fn checked_from_be_bytes<const N: usize, const M: usize>(
        bytes: [u8; M],
        bits: u32,
      ) -> Option<[$limb; N]> {
        if M == 0 {
          return Some([0; N]);
        }
        let rem = bits % 8;
        if rem != 0 && (bytes[0] >> rem) != 0 {
          return None;
        }
        Some(from_be_bytes_raw(bytes))
      }

      #[inline]
      pub(in crate::bytes) const fn from_be_bytes_raw<const N: usize, const M: usize>(
        bytes: [u8; M],
      ) -> [$limb; N] {
        let mut out = [0; N];
        if M == 0 {
          return out;
        }
        let skip = N * WORD_BYTES - M;
        let (first_w, first_b) = word_and_byte(skip);
        let mut first_buf = [0u8; WORD_BYTES];
        let mut pos = 0;
        let mut b = first_b;
        while b < WORD_BYTES {
          first_buf[b] = bytes[pos];
          pos += 1;
          b += 1;
        }
        out[first_w] = <$limb>::from_be_bytes(first_buf);
        let mut w = first_w + 1;
        while w < N {
          let mut buf = [0u8; WORD_BYTES];
          let mut j = 0;
          while j < WORD_BYTES {
            buf[j] = bytes[pos];
            pos += 1;
            j += 1;
          }
          out[w] = <$limb>::from_be_bytes(buf);
          w += 1;
        }
        out
      }

      #[inline]
      fn write_be_bytes_slice<const N: usize>(words: &[$limb; N], out: &mut [u8]) {
        let bytes = out.len();
        if bytes == 0 {
          return;
        }
        let skip = N * WORD_BYTES - bytes;
        let (first_w, first_b) = word_and_byte(skip);
        let first_bytes = words[first_w].to_be_bytes();
        let first_len = WORD_BYTES - first_b;
        out[..first_len].copy_from_slice(&first_bytes[first_b..]);
        let mut pos = first_len;
        for &word in &words[first_w + 1..] {
          out[pos..pos + WORD_BYTES].copy_from_slice(&word.to_be_bytes());
          pos += WORD_BYTES;
        }
      }

      #[inline]
      fn try_read_be_bytes_slice<const N: usize>(
        src: &[u8],
        bits: u32,
      ) -> Result<[$limb; N], TryFromSliceError> {
        let bytes = byte_count(bits);
        if src.len() != bytes {
          return Err(TryFromSliceError::Length);
        }
        if bytes == 0 {
          return Ok([0; N]);
        }
        let rem = bits % 8;
        if rem != 0 && (src[0] >> rem) != 0 {
          return Err(TryFromSliceError::Overflow);
        }
        let skip = N * WORD_BYTES - bytes;
        let (first_w, first_b) = word_and_byte(skip);
        let mut out = [0; N];
        let first_len = WORD_BYTES - first_b;
        let mut first_buf = [0u8; WORD_BYTES];
        first_buf[first_b..].copy_from_slice(&src[..first_len]);
        out[first_w] = <$limb>::from_be_bytes(first_buf);
        let mut pos = first_len;
        for slot in &mut out[first_w + 1..] {
          let mut buf = [0u8; WORD_BYTES];
          buf.copy_from_slice(&src[pos..pos + WORD_BYTES]);
          *slot = <$limb>::from_be_bytes(buf);
          pos += WORD_BYTES;
        }
        Ok(out)
      }

      #[inline]
      fn be_byte_at_impl<const N: usize>(words: &[$limb; N], index: usize, bits: u32) -> u8 {
        let bytes = byte_count(bits);
        let pos = N * WORD_BYTES - bytes + index;
        let (w, b) = word_and_byte(pos);
        words[w].to_be_bytes()[b]
      }

      impl<const N: usize> BytesRepr for [$limb; N] {}
      impl<const N: usize> BytesReprMut for [$limb; N] {}
      impl<const N: usize> InlineBytesRepr for [$limb; N] {}

      impl<const N: usize> InlineBytesConsts for [$limb; N] {
        const ZERO: Self = [0; N];
      }

      impl<const N: usize> BytesCoreMut for [$limb; N] {
        #[inline]
        #[track_caller]
        fn set_bit(&mut self, index: u32, value: bool, bits: u32, _: Token) {
          if index >= bits {
            bit_index_panic();
          }
          let from_lsb = (index / WORD_BITS) as usize;
          let bit_off = index % WORD_BITS;
          let mask = (1 as $limb) << bit_off;
          let slot = &mut self[N - 1 - from_lsb];
          if value {
            *slot |= mask;
          } else {
            *slot &= !mask;
          }
        }
      }

      impl<const N: usize> BytesCore for [$limb; N] {
        type Inline = Self;

        #[inline(always)]
        fn inline(&self, _: Token) -> &Self {
          self
        }

        #[inline(always)]
        fn from_inline(value: Self, _: Token) -> Self {
          value
        }

        #[inline(always)]
        fn set_inline(&mut self, value: Self, _: Token) {
          *self = value;
        }

        #[inline]
        fn zero(_: Token) -> Self {
          [0; N]
        }

        #[inline]
        fn is_zero(&self, _: Token) -> bool {
          is_zero(self)
        }

        #[inline]
        fn ct_eq(&self, other: &Self, _: Token) -> bool {
          ct_eq(self, other)
        }

        #[inline]
        fn compare(&self, other: &Self, _: Token) -> Ordering {
          self.cmp(other)
        }

        array_bytes_repr!(@hash $hash_kind);

        #[inline]
        fn repeat_byte(byte: u8, bits: u32, _: Token) -> Self {
          repeat_byte(byte, byte_count(bits))
        }

        #[inline]
        fn write_be_bytes(&self, out: &mut [u8], _: Token) {
          write_be_bytes_slice(self, out);
        }

        #[inline]
        fn try_read_be_bytes(src: &[u8], bits: u32, _: Token) -> Result<Self, TryFromSliceError> {
          try_read_be_bytes_slice(src, bits)
        }

        #[inline]
        fn try_from_hex_str(src: &str, bits: u32, _: Token) -> Result<Self, ParseBytesError> {
          try_from_hex_str(src, bits)
        }

        #[inline]
        fn be_byte_at(&self, index: usize, bits: u32, _: Token) -> u8 {
          be_byte_at_impl(self, index, bits)
        }

        #[inline]
        fn from_be_byte_fn(bits: u32, byte_at: impl Fn(usize) -> u8, _: Token) -> Self {
          let bytes = byte_count(bits);
          if bytes == 0 {
            return [0; N];
          }
          let skip = N * WORD_BYTES - bytes;
          let (first_w, first_b) = word_and_byte(skip);
          let mut out = [0; N];
          let mut src_idx = 0usize;
          let mut first_buf = [0u8; WORD_BYTES];
          for slot in &mut first_buf[first_b..] {
            *slot = byte_at(src_idx);
            src_idx += 1;
          }
          out[first_w] = <$limb>::from_be_bytes(first_buf);
          for slot in &mut out[first_w + 1..] {
            let mut buf = [0u8; WORD_BYTES];
            for b in &mut buf {
              *b = byte_at(src_idx);
              src_idx += 1;
            }
            *slot = <$limb>::from_be_bytes(buf);
          }
          mask_top(&mut out, bits);
          out
        }

        array_bytes_repr!(@words $limb, $word_kind);

        #[inline]
        fn and(&self, rhs: &Self, _: Token) -> Self {
          core::array::from_fn(|i| self[i] & rhs[i])
        }

        #[inline]
        fn or(&self, rhs: &Self, _: Token) -> Self {
          core::array::from_fn(|i| self[i] | rhs[i])
        }

        #[inline]
        fn xor(&self, rhs: &Self, _: Token) -> Self {
          core::array::from_fn(|i| self[i] ^ rhs[i])
        }

        #[inline]
        fn not_bits(&self, bits: u32, _: Token) -> Self {
          let mut out = core::array::from_fn(|i| !self[i]);
          mask_top(&mut out, bits);
          out
        }

        #[inline]
        fn shl_bits(&self, rhs: u32, bits: u32, _: Token) -> Self {
          if rhs >= bits {
            return [0; N];
          }
          if rhs == 0 {
            return *self;
          }
          let word_shift = (rhs / WORD_BITS) as usize;
          let bit_shift = rhs % WORD_BITS;
          let mut out = core::array::from_fn(|i| {
            if N - i <= word_shift {
              0
            } else if bit_shift == 0 {
              self[i + word_shift]
            } else {
              let hi = self[i + word_shift] << bit_shift;
              let lo = if N - i > word_shift + 1 {
                self[i + word_shift + 1] >> (WORD_BITS - bit_shift)
              } else {
                0
              };
              hi | lo
            }
          });
          mask_top(&mut out, bits);
          out
        }

        #[inline]
        fn shr_bits(&self, rhs: u32, bits: u32, _: Token) -> Self {
          if rhs >= bits {
            return [0; N];
          }
          if rhs == 0 {
            return *self;
          }
          let word_shift = (rhs / WORD_BITS) as usize;
          let bit_shift = rhs % WORD_BITS;
          core::array::from_fn(|i| {
            if i < word_shift {
              0
            } else if bit_shift == 0 {
              self[i - word_shift]
            } else {
              let lo = self[i - word_shift] >> bit_shift;
              let hi = if i > word_shift {
                self[i - word_shift - 1] << (WORD_BITS - bit_shift)
              } else {
                0
              };
              hi | lo
            }
          })
        }

        #[inline]
        fn bit(&self, index: u32, bits: u32, _: Token) -> bool {
          if index >= bits {
            return false;
          }
          let from_lsb = (index / WORD_BITS) as usize;
          let bit_off = index % WORD_BITS;
          ((self[N - 1 - from_lsb] >> bit_off) & 1) != 0
        }

        #[inline]
        fn count_ones(&self, _: Token) -> u32 {
          self.iter().map(|&word| word.count_ones()).sum()
        }

        #[inline]
        fn leading_zeros_bits(&self, bits: u32, _: Token) -> u32 {
          if bits == 0 {
            return 0;
          }
          let active = bits.div_ceil(WORD_BITS) as usize;
          let first = N - active;
          let rem = bits % WORD_BITS;
          let pad_in_first = if rem == 0 { 0 } else { WORD_BITS - rem };
          for (offset, &word) in self[first..].iter().enumerate() {
            if word != 0 {
              return if offset == 0 {
                word.leading_zeros() - pad_in_first
              } else {
                (WORD_BITS - pad_in_first)
                  + ((offset - 1) as u32) * WORD_BITS
                  + word.leading_zeros()
              };
            }
          }
          bits
        }

        #[inline]
        fn trailing_zeros_bits(&self, bits: u32, _: Token) -> u32 {
          if bits == 0 {
            return 0;
          }
          let active = bits.div_ceil(WORD_BITS) as usize;
          let first = N - active;
          for (from_lsb, &word) in self[first..].iter().rev().enumerate() {
            if word != 0 {
              return (from_lsb as u32) * WORD_BITS + word.trailing_zeros();
            }
          }
          bits
        }

        #[inline]
        fn leading_ones_bits(&self, bits: u32, _: Token) -> u32 {
          if bits == 0 {
            return 0;
          }
          let active = bits.div_ceil(WORD_BITS) as usize;
          let first = N - active;
          let rem = bits % WORD_BITS;
          let pad_in_first = if rem == 0 { 0 } else { WORD_BITS - rem };
          let first_valid = WORD_BITS - pad_in_first;
          let lo = (self[first] << pad_in_first).leading_ones();
          if lo < first_valid {
            return lo;
          }
          let mut count = first_valid;
          for &word in &self[first + 1..] {
            let ones = word.leading_ones();
            count += ones;
            if ones < WORD_BITS {
              return count;
            }
          }
          bits
        }

        #[inline]
        fn trailing_ones_bits(&self, bits: u32, _: Token) -> u32 {
          if bits == 0 {
            return 0;
          }
          let active = bits.div_ceil(WORD_BITS) as usize;
          let first = N - active;
          let mut count = 0u32;
          for &word in self[first..].iter().rev() {
            let ones = word.trailing_ones();
            count += ones;
            if ones < WORD_BITS {
              return count.min(bits);
            }
          }
          bits
        }

        #[inline]
        fn reverse_bits_bits(&self, bits: u32, _: Token) -> Self {
          if bits == 0 {
            return [0; N];
          }
          let active = bits.div_ceil(WORD_BITS) as usize;
          let first = N - active;
          let rem = bits % WORD_BITS;
          let pad_in_first = if rem == 0 { 0 } else { WORD_BITS - rem };
          let mut tmp = [0; N];
          for (k, slot) in tmp[first..].iter_mut().enumerate() {
            *slot = self[N - 1 - k].reverse_bits();
          }
          if pad_in_first == 0 {
            return tmp;
          }
          let mut out = [0; N];
          let mut prev = 0 as $limb;
          for (dst, &cur) in out[first..].iter_mut().zip(&tmp[first..]) {
            *dst = (prev << (WORD_BITS - pad_in_first)) | (cur >> pad_in_first);
            prev = cur;
          }
          out
        }

        #[inline]
        fn rotate_left_bits(&self, n: u32, bits: u32, _: Token) -> Self {
          if bits == 0 {
            return [0; N];
          }
          let shift = n % bits;
          if shift == 0 {
            *self
          } else {
            let left = self.shl_bits(shift, bits, Token::new());
            let right = self.shr_bits(bits - shift, bits, Token::new());
            left.or(&right, Token::new())
          }
        }

        #[inline]
        fn rotate_right_bits(&self, n: u32, bits: u32, _: Token) -> Self {
          if bits == 0 {
            return [0; N];
          }
          let shift = n % bits;
          if shift == 0 {
            *self
          } else {
            let right = self.shr_bits(shift, bits, Token::new());
            let left = self.shl_bits(bits - shift, bits, Token::new());
            right.or(&left, Token::new())
          }
        }

        #[inline]
        fn swap_bytes_bits(&self, bits: u32, _: Token) -> Self {
          let bytes = byte_count(bits);
          Self::from_be_byte_fn(
            bits,
            |i| be_byte_at_impl(self, bytes - 1 - i, bits),
            Token::new(),
          )
        }
      }
    }
  )+};
  (@byte_pos direct_u8) => {
    #[inline(always)]
    const fn word_and_byte(byte_pos: usize) -> (usize, usize) {
      (byte_pos, 0)
    }
  };
  (@byte_pos word_be) => {
    #[inline(always)]
    const fn word_and_byte(byte_pos: usize) -> (usize, usize) {
      (byte_pos / WORD_BYTES, byte_pos % WORD_BYTES)
    }
  };
  (@hash_helpers $limb:ident, direct_u8) => {};
  (@hash_helpers $limb:ident, word_be) => {
    #[inline(never)]
    fn hash_be_1024<const N: usize, H: Hasher>(
      words: &[$limb; N],
      bytes: usize,
      state: &mut H,
    ) {
      let mut buf = [0u8; 1024];
      write_be_bytes_slice(words, &mut buf[..bytes]);
      Hash::hash(&buf[..bytes], state);
    }

    #[inline(never)]
    fn hash_be_8192<const N: usize, H: Hasher>(
      words: &[$limb; N],
      bytes: usize,
      state: &mut H,
    ) {
      let mut buf = [0u8; 8192];
      write_be_bytes_slice(words, &mut buf[..bytes]);
      Hash::hash(&buf[..bytes], state);
    }

    #[cfg(any(feature = "std", feature = "alloc"))]
    #[inline(never)]
    fn hash_be_wide<const N: usize, H: Hasher>(
      words: &[$limb; N],
      bytes: usize,
      _bits: u32,
      state: &mut H,
    ) {
      let mut buf = std::vec![0u8; bytes];
      write_be_bytes_slice(words, &mut buf);
      Hash::hash(buf.as_slice(), state);
    }

    #[cfg(not(any(feature = "std", feature = "alloc")))]
    #[inline(never)]
    fn hash_be_wide<const N: usize, H: Hasher>(
      words: &[$limb; N],
      bytes: usize,
      bits: u32,
      state: &mut H,
    ) {
      if bytes <= 16_384 {
        let mut buf = [0u8; 16_384];
        write_be_bytes_slice(words, &mut buf[..bytes]);
        Hash::hash(&buf[..bytes], state);
      } else {
        state.write_usize(bytes);
        let mut buf = [0u8; 64];
        let mut offset = 0usize;
        while offset < bytes {
          let chunk = (bytes - offset).min(buf.len());
          for (i, slot) in buf[..chunk].iter_mut().enumerate() {
            *slot = be_byte_at_impl(words, offset + i, bits);
          }
          state.write(&buf[..chunk]);
          offset += chunk;
        }
      }
    }
  };
  (@hash direct_u8) => {
    #[inline]
    fn hash_bytes<H: Hasher>(&self, bits: u32, state: &mut H, _: Token) {
      let bytes = byte_count(bits);
      Hash::hash(&self[N - bytes..], state);
    }
  };
  (@hash word_be) => {
    #[inline]
    fn hash_bytes<H: Hasher>(&self, bits: u32, state: &mut H, _: Token) {
      let bytes = byte_count(bits);
      if bytes <= 256 {
        let mut buf = [0u8; 256];
        write_be_bytes_slice(self, &mut buf[..bytes]);
        Hash::hash(&buf[..bytes], state);
      } else if bytes <= 1024 {
        hash_be_1024(self, bytes, state);
      } else if bytes <= 8192 {
        hash_be_8192(self, bytes, state);
      } else {
        hash_be_wide(self, bytes, bits, state);
      }
    }
  };
  (@words $limb:ident, sub64) => {
    #[inline]
    fn le_word(&self, index: usize, _: u32, _: Token) -> u64 {
      let per_word = (64 / WORD_BITS) as usize;
      let base = index.saturating_mul(per_word);
      let mut acc = 0u64;
      let mut k = 0;
      while k < per_word {
        let from_lsb = base.saturating_add(k);
        if from_lsb < N {
          acc |= u64::from(self[N - 1 - from_lsb]) << (k as u32 * WORD_BITS);
        }
        k += 1;
      }
      acc
    }

    #[inline]
    fn from_le_words(word: impl Fn(usize) -> u64, bits: u32, _: Token) -> Self {
      if bits == 0 {
        return [0; N];
      }
      let active = bits.div_ceil(WORD_BITS) as usize;
      let first = N - active;
      let per_word = (64 / WORD_BITS) as usize;
      let mut out = core::array::from_fn(|i| {
        if i < first {
          0
        } else {
          let from_lsb = N - 1 - i;
          (word(from_lsb / per_word) >> ((from_lsb % per_word) as u32 * WORD_BITS)) as $limb
        }
      });
      mask_top(&mut out, bits);
      out
    }
  };
  (@words $limb:ident, u64) => {
    #[inline]
    fn le_word(&self, index: usize, _: u32, _: Token) -> u64 {
      if index < N {
        self[N - 1 - index]
      } else {
        0
      }
    }

    #[inline]
    fn from_le_words(word: impl Fn(usize) -> u64, bits: u32, _: Token) -> Self {
      if bits == 0 {
        return [0; N];
      }
      let active = bits.div_ceil(WORD_BITS) as usize;
      let first = N - active;
      let mut out = core::array::from_fn(|i| {
        if i < first {
          0
        } else {
          word(N - 1 - i)
        }
      });
      mask_top(&mut out, bits);
      out
    }
  };
  (@words $limb:ident, u128) => {
    #[inline]
    fn le_word(&self, index: usize, _: u32, _: Token) -> u64 {
      let from_lsb = index / 2;
      if from_lsb < N {
        (self[N - 1 - from_lsb] >> (64 * (index % 2))) as u64
      } else {
        0
      }
    }

    #[inline]
    fn from_le_words(word: impl Fn(usize) -> u64, bits: u32, _: Token) -> Self {
      if bits == 0 {
        return [0; N];
      }
      let active = bits.div_ceil(WORD_BITS) as usize;
      let first = N - active;
      let mut out = core::array::from_fn(|i| {
        if i < first {
          0
        } else {
          let from_lsb = N - 1 - i;
          u128::from(word(2 * from_lsb)) | (u128::from(word(2 * from_lsb + 1)) << 64)
        }
      });
      mask_top(&mut out, bits);
      out
    }
  };
}

array_bytes_repr!(
  u8 => array_u8, direct_u8, sub64;
  u16 => array_u16, word_be, sub64;
  u32 => array_u32, word_be, sub64;
  u64 => array_u64, word_be, u64;
  u128 => array_u128, word_be, u128;
);
