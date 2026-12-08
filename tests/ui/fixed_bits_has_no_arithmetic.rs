use numo::{FixedBits, b32, n, typenum::U12};

fn main() {
  let a: b32 = n!(0xdead_beef);
  let b: b32 = n!(0x0000_ffff);
  let _ = (a & b, a << 8u32, !a);

  // `FixedBits` omits numeric arithmetic operators.
  let _ = a + b;
  let _ = a - b;
  let _ = a * b;
  let _ = a / b;
  let _ = a % b;
  let _ = -a;

  // `FixedBits` does not compare directly with native integers.
  let _ = a == 0u32;
  let _ = a < 1u32;

  // `FixedBits` has no `Binary`, `Octal` or exponent formats, and no `Index`.
  let _ = format!("{a:b}");
  let _ = format!("{a:o}");
  let _ = format!("{a:e}");
  let _ = a[0];

  // Unchecked `from_be_bytes` requires a width of whole bytes.
  let _ = FixedBits::<U12>::from_be_bytes([0x0f, 0xff]);
}
