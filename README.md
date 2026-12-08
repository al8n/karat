<div align="center">
<h1>numo</h1>
</div>
<div align="center">

Exact fixed-point decimal numbers of up to 307 digits, or 308 in an explicit `u1024`, whose digit counts and storage are part of the type, for `no_std` without allocation.

[<img alt="github" src="https://img.shields.io/badge/github-al8n/numo-8da0cb?style=for-the-badge&logo=Github" height="22">][Github-url]
[<img alt="Build" src="https://img.shields.io/github/actions/workflow/status/al8n/numo/ci.yml?logo=Github-Actions&style=for-the-badge" height="22">][CI-url]
[<img alt="codecov" src="https://img.shields.io/codecov/c/gh/al8n/numo?style=for-the-badge&logo=codecov" height="22">][codecov-url]

[<img alt="docs.rs" src="https://img.shields.io/badge/docs.rs-numo-66c2a5?style=for-the-badge&labelColor=555555&logo=data:image/svg+xml;base64,PHN2ZyByb2xlPSJpbWciIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyIgdmlld0JveD0iMCAwIDUxMiA1MTIiPjxwYXRoIGZpbGw9IiNmNWY1ZjUiIGQ9Ik00ODguNiAyNTAuMkwzOTIgMjE0VjEwNS41YzAtMTUtOS4zLTI4LjQtMjMuNC0zMy43bC0xMDAtMzcuNWMtOC4xLTMuMS0xNy4xLTMuMS0yNS4zIDBsLTEwMCAzNy41Yy0xNC4xIDUuMy0yMy40IDE4LjctMjMuNCAzMy43VjIxNGwtOTYuNiAzNi4yQzkuMyAyNTUuNSAwIDI2OC45IDAgMjgzLjlWMzk0YzAgMTMuNiA3LjcgMjYuMSAxOS45IDMyLjJsMTAwIDUwYzEwLjEgNS4xIDIyLjEgNS4xIDMyLjIgMGwxMDMuOS01MiAxMDMuOSA1MmMxMC4xIDUuMSAyMi4xIDUuMSAzMi4yIDBsMTAwLTUwYzEyLjItNi4xIDE5LjktMTguNiAxOS45LTMyLjJWMjgzLjljMC0xNS05LjMtMjguNC0yMy40LTMzLjd6TTM1OCAyMTQuOGwtODUgMzEuOXYtNjguMmw4NS0zN3Y3My4zek0xNTQgMTA0LjFsMTAyLTM4LjIgMTAyIDM4LjJ2LjZsLTEwMiA0MS40LTEwMi00MS40di0uNnptODQgMjkxLjFsLTg1IDQyLjV2LTc5LjFsODUtMzguOHY3NS40em0wLTExMmwtMTAyIDQxLjQtMTAyLTQxLjR2LS42bDEwMi0zOC4yIDEwMiAzOC4ydi42em0yNDAgMTEybC04NSA0Mi41di03OS4xbDg1LTM4Ljh2NzUuNHptMC0xMTJsLTEwMiA0MS40LTEwMi00MS40di0uNmwxMDItMzguMiAxMDIgMzguMnYuNnoiPjwvcGF0aD48L3N2Zz4K" height="20">][doc-url]
[<img alt="crates.io" src="https://img.shields.io/crates/v/numo?style=for-the-badge&logo=data:image/svg+xml;base64,PD94bWwgdmVyc2lvbj0iMS4wIiBlbmNvZGluZz0iaXNvLTg4NTktMSI/Pg0KPCEtLSBHZW5lcmF0b3I6IEFkb2JlIElsbHVzdHJhdG9yIDE5LjAuMCwgU1ZHIEV4cG9ydCBQbHVnLUluIC4gU1ZHIFZlcnNpb246IDYuMDAgQnVpbGQgMCkgIC0tPg0KPHN2ZyB2ZXJzaW9uPSIxLjEiIGlkPSJMYXllcl8xIiB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHhtbG5zOnhsaW5rPSJodHRwOi8vd3d3LnczLm9yZy8xOTk5L3hsaW5rIiB4PSIwcHgiIHk9IjBweCINCgkgdmlld0JveD0iMCAwIDUxMiA1MTIiIHhtbDpzcGFjZT0icHJlc2VydmUiPg0KPGc+DQoJPGc+DQoJCTxwYXRoIGQ9Ik0yNTYsMEwzMS41MjgsMTEyLjIzNnYyODcuNTI4TDI1Niw1MTJsMjI0LjQ3Mi0xMTIuMjM2VjExMi4yMzZMMjU2LDB6IE0yMzQuMjc3LDQ1Mi41NjRMNzQuOTc0LDM3Mi45MTNWMTYwLjgxDQoJCQlsMTU5LjMwMyw3OS42NTFWNDUyLjU2NHogTTEwMS44MjYsMTI1LjY2MkwyNTYsNDguNTc2bDE1NC4xNzQsNzcuMDg3TDI1NiwyMDIuNzQ5TDEwMS44MjYsMTI1LjY2MnogTTQzNy4wMjYsMzcyLjkxMw0KCQkJbC0xNTkuMzAzLDc5LjY1MVYyNDAuNDYxbDE1OS4zMDMtNzkuNjUxVjM3Mi45MTN6IiBmaWxsPSIjRkZGIi8+DQoJPC9nPg0KPC9nPg0KPGc+DQo8L2c+DQo8Zz4NCjwvZz4NCjxnPg0KPC9nPg0KPGc+DQo8L2c+DQo8Zz4NCjwvZz4NCjxnPg0KPC9nPg0KPGc+DQo8L2c+DQo8Zz4NCjwvZz4NCjxnPg0KPC9nPg0KPGc+DQo8L2c+DQo8Zz4NCjwvZz4NCjxnPg0KPC9nPg0KPGc+DQo8L2c+DQo8Zz4NCjwvZz4NCjxnPg0KPC9nPg0KPC9zdmc+DQo=" height="22">][crates-url]
[<img alt="crates.io" src="https://img.shields.io/crates/d/numo?color=critical&logo=data:image/svg+xml;base64,PD94bWwgdmVyc2lvbj0iMS4wIiBzdGFuZGFsb25lPSJubyI/PjwhRE9DVFlQRSBzdmcgUFVCTElDICItLy9XM0MvL0RURCBTVkcgMS4xLy9FTiIgImh0dHA6Ly93d3cudzMub3JnL0dyYXBoaWNzL1NWRy8xLjEvRFREL3N2ZzExLmR0ZCI+PHN2ZyB0PSIxNjQ1MTE3MzMyOTU5IiBjbGFzcz0iaWNvbiIgdmlld0JveD0iMCAwIDEwMjQgMTAyNCIgdmVyc2lvbj0iMS4xIiB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHAtaWQ9IjM0MjEiIGRhdGEtc3BtLWFuY2hvci1pZD0iYTMxM3guNzc4MTA2OS4wLmkzIiB3aWR0aD0iNDgiIGhlaWdodD0iNDgiIHhtbG5zOnhsaW5rPSJodHRwOi8vd3d3LnczLm9yZy8xOTk5L3hsaW5rIj48ZGVmcz48c3R5bGUgdHlwZT0idGV4dC9jc3MiPjwvc3R5bGU+PC9kZWZzPjxwYXRoIGQ9Ik00NjkuMzEyIDU3MC4yNHYtMjU2aDg1LjM3NnYyNTZoMTI4TDUxMiA3NTYuMjg4IDM0MS4zMTIgNTcwLjI0aDEyOHpNMTAyNCA2NDAuMTI4QzEwMjQgNzgyLjkxMiA5MTkuODcyIDg5NiA3ODcuNjQ4IDg5NmgtNTEyQzEyMy45MDQgODk2IDAgNzYxLjYgMCA1OTcuNTA0IDAgNDUxLjk2OCA5NC42NTYgMzMxLjUyIDIyNi40MzIgMzAyLjk3NiAyODQuMTYgMTk1LjQ1NiAzOTEuODA4IDEyOCA1MTIgMTI4YzE1Mi4zMiAwIDI4Mi4xMTIgMTA4LjQxNiAzMjMuMzkyIDI2MS4xMkM5NDEuODg4IDQxMy40NCAxMDI0IDUxOS4wNCAxMDI0IDY0MC4xOTJ6IG0tMjU5LjItMjA1LjMxMmMtMjQuNDQ4LTEyOS4wMjQtMTI4Ljg5Ni0yMjIuNzItMjUyLjgtMjIyLjcyLTk3LjI4IDAtMTgzLjA0IDU3LjM0NC0yMjQuNjQgMTQ3LjQ1NmwtOS4yOCAyMC4yMjQtMjAuOTI4IDIuOTQ0Yy0xMDMuMzYgMTQuNC0xNzguMzY4IDEwNC4zMi0xNzguMzY4IDIxNC43MiAwIDExNy45NTIgODguODMyIDIxNC40IDE5Ni45MjggMjE0LjRoNTEyYzg4LjMyIDAgMTU3LjUwNC03NS4xMzYgMTU3LjUwNC0xNzEuNzEyIDAtODguMDY0LTY1LjkyLTE2NC45MjgtMTQ0Ljk2LTE3MS43NzZsLTI5LjUwNC0yLjU2LTUuODg4LTMwLjk3NnoiIGZpbGw9IiNmZmZmZmYiIHAtaWQ9IjM0MjIiIGRhdGEtc3BtLWFuY2hvci1pZD0iYTMxM3guNzc4MTA2OS4wLmkwIiBjbGFzcz0iIj48L3BhdGg+PC9zdmc+&style=for-the-badge" height="22">][crates-url]
<img alt="license" src="https://img.shields.io/badge/License-Apache%202.0/MIT-blue.svg?style=for-the-badge&fontColor=white&logoColor=f5c076&logo=data:image/svg+xml;base64,PCFET0NUWVBFIHN2ZyBQVUJMSUMgIi0vL1czQy8vRFREIFNWRyAxLjEvL0VOIiAiaHR0cDovL3d3dy53My5vcmcvR3JhcGhpY3MvU1ZHLzEuMS9EVEQvc3ZnMTEuZHRkIj4KDTwhLS0gVXBsb2FkZWQgdG86IFNWRyBSZXBvLCB3d3cuc3ZncmVwby5jb20sIFRyYW5zZm9ybWVkIGJ5OiBTVkcgUmVwbyBNaXhlciBUb29scyAtLT4KPHN2ZyBmaWxsPSIjZmZmZmZmIiBoZWlnaHQ9IjgwMHB4IiB3aWR0aD0iODAwcHgiIHZlcnNpb249IjEuMSIgaWQ9IkNhcGFfMSIgeG1sbnM9Imh0dHA6Ly93d3cudzMub3JnLzIwMDAvc3ZnIiB4bWxuczp4bGluaz0iaHR0cDovL3d3dy53My5vcmcvMTk5OS94bGluayIgdmlld0JveD0iMCAwIDI3Ni43MTUgMjc2LjcxNSIgeG1sOnNwYWNlPSJwcmVzZXJ2ZSIgc3Ryb2tlPSIjZmZmZmZmIj4KDTxnIGlkPSJTVkdSZXBvX2JnQ2FycmllciIgc3Ryb2tlLXdpZHRoPSIwIi8+Cg08ZyBpZD0iU1ZHUmVwb190cmFjZXJDYXJyaWVyIiBzdHJva2UtbGluZWNhcD0icm91bmQiIHN0cm9rZS1saW5lam9pbj0icm91bmQiLz4KDTxnIGlkPSJTVkdSZXBvX2ljb25DYXJyaWVyIj4gPGc+IDxwYXRoIGQ9Ik0xMzguMzU3LDBDNjIuMDY2LDAsMCw2Mi4wNjYsMCwxMzguMzU3czYyLjA2NiwxMzguMzU3LDEzOC4zNTcsMTM4LjM1N3MxMzguMzU3LTYyLjA2NiwxMzguMzU3LTEzOC4zNTcgUzIxNC42NDgsMCwxMzguMzU3LDB6IE0xMzguMzU3LDI1OC43MTVDNzEuOTkyLDI1OC43MTUsMTgsMjA0LjcyMywxOCwxMzguMzU3UzcxLjk5MiwxOCwxMzguMzU3LDE4IHMxMjAuMzU3LDUzLjk5MiwxMjAuMzU3LDEyMC4zNTdTMjA0LjcyMywyNTguNzE1LDEzOC4zNTcsMjU4LjcxNXoiLz4gPHBhdGggZD0iTTE5NC43OTgsMTYwLjkwM2MtNC4xODgtMi42NzctOS43NTMtMS40NTQtMTIuNDMyLDIuNzMyYy04LjY5NCwxMy41OTMtMjMuNTAzLDIxLjcwOC0zOS42MTQsMjEuNzA4IGMtMjUuOTA4LDAtNDYuOTg1LTIxLjA3OC00Ni45ODUtNDYuOTg2czIxLjA3Ny00Ni45ODYsNDYuOTg1LTQ2Ljk4NmMxNS42MzMsMCwzMC4yLDcuNzQ3LDM4Ljk2OCwyMC43MjMgYzIuNzgyLDQuMTE3LDguMzc1LDUuMjAxLDEyLjQ5NiwyLjQxOGM0LjExOC0yLjc4Miw1LjIwMS04LjM3NywyLjQxOC0xMi40OTZjLTEyLjExOC0xNy45MzctMzIuMjYyLTI4LjY0NS01My44ODItMjguNjQ1IGMtMzUuODMzLDAtNjQuOTg1LDI5LjE1Mi02NC45ODUsNjQuOTg2czI5LjE1Miw2NC45ODYsNjQuOTg1LDY0Ljk4NmMyMi4yODEsMCw0Mi43NTktMTEuMjE4LDU0Ljc3OC0zMC4wMDkgQzIwMC4yMDgsMTY5LjE0NywxOTguOTg1LDE2My41ODIsMTk0Ljc5OCwxNjAuOTAzeiIvPiA8L2c+IDwvZz4KDTwvc3ZnPg==" height="22">

</div>

## Overview

`numo` provides number types whose sizes are type-level numbers from
[`typenum`](https://crates.io/crates/typenum) and whose storage is an integer named in the type: a
native integer, or an integer of this crate of 192 to 1024 bits, every 64 bits. Capacity is checked
during type checking, so no value can be created for a type that cannot hold its digits. The
arithmetic methods take the receiver and the operands by reference, as in `a.checked_add(&b)`, so
that a call does not copy a wide value, while the operators keep the signatures of their standard
traits. The casts, such as `checked_cast` and `cast_signed`, and the bitwise `const fn`s, such as
`bitand`, take their operands by value, as the native casts and the methods of the operator traits
do.

| Family | Status |
|---|---|
| `Decimal<Integral, Fraction, Repr>`: exact fixed-point decimal numbers | Available |
| `Uint<Bits, Repr>` and `Int<Bits, Repr>`: integers of any bit width | Any width in a native integer of up to 128 bits or in limbs of 8, 16, 32, 64 or 128 bits, and with the `std` or the `alloc` feature in a `Box`, updated in place, or shared in an `Rc`, an `Arc` or a `triomphe::Arc`, with a default storage, the aliases `u0`–`u1024` and `i0`–`i1024`, constants, checked construction, also from slices of limbs, compile-time literals via `n!`, comparison, also with the native integers both ways, hashing, the text of the native integers, parsed in every radix and written in decimal, binary, octal, hexadecimal and scientific notation, the bytes in either order, in arrays whose length is part of the type or in slices and buffers, with the byte order of whole bytes, the arithmetic of the native integers in every overflow form with the operators and the `Wrapping<T>` and `Saturating<T>` arithmetic wrappers (including zero-copy views over references, slices, arrays, `Vec`s and heap slices), division, powers, roots, logarithms, greatest common divisor, least common multiple, extended greatest common divisor, modular arithmetic (`reduce_mod`, `add_mod`, `sub_mod`, `neg_mod`, `mul_mod`, `pow_mod`, `inv_mod`), inverse modulo `2^Bits` and Montgomery's product included, the bit operations and shifts with their operators, the casts between any widths and signs and with the native integers, with `From` and `TryFrom` by direction, the conversions with `f64` and `f32`, truncating, saturating, rounded by a mode or exact, with `From` where lossless, serde, as numbers up to 128 bits and decimal strings above, with helpers for decimal strings, Ethereum quantities, fixed-width hexadecimal, reading by type, bytes in either order and ruint's form, and generic traits |
| `NonZeroUint<Bits, Repr>` and `NonZeroInt<Bits, Repr>`: non-zero integers of any bit width | Any width in the native `NonZero` of a native integer, whose niche makes `Option` free, or in limbs, or over a heap storage, whose pointer keeps `Option` free, with the aliases `NonZeroU1`–`NonZeroU1024` and `NonZeroI1`–`NonZeroI1024`, compile-time literals via `n!`, the methods of the native `NonZero` integers, the byte order of whole bytes, the division of `Uint` by `NonZeroUint`, which cannot panic, `TryFrom` of the integer, the conversions with the native `NonZero` integers by direction, the casts into any integer and, checking for zero, from any integer, serde as their integers, and generic traits shared with `core::num::NonZero` of `u8`–`u128` and `i8`–`i128` |
| `FixedBits<Bits, Repr>`: fixed-width bit arrays of any bit width | `#[repr(transparent)]` over `Uint<Bits, Repr>` in any inline or heap storage of `Uint` without numeric arithmetic, with the eighteen aliases `b0`–`b4096` (including `b8`–`b128`), `const fn` bridge and zero-copy reference, slice, array, `Vec` and heap-slice views with `Uint`, `Ord` in big-endian byte order and `Hash` matching `Uint`, `!`, `&`, `|` and `^`, shifts `<<` and `>>` by `u32` that shift bits out to zero without overflowing, bit queries, rotations, `reverse_bits`, byte arrays, slices and `swap_bytes`, compile-time literals via `n!`, fixed-width `0x` hexadecimal text (`Display`, `Debug`, `LowerHex`, `UpperHex`, `FromStr` with `ParseBitsError`), and serde as that fixed-width `0x` string in every format plus `fixed_hex`, `be_bytes` and `le_bytes` |
| Floating-point types for standard formats such as `f16`, `bf16` and `f128` | Planned |
| Atomic versions of the integer types | Planned |

## Installation

```sh
cargo add numo
```

## Features

| Feature | Description |
|---|---|
| `std` (default) | Links the standard library, and turns on the default features of `thiserror` and `std` of `triomphe` when that feature is on; gives the heap storages and the forms that return a `Vec` or a `String` |
| `alloc` | Gives the heap storages and the forms that return a `Vec` or a `String` to a `no_std` build, through the `alloc` crate |
| `small-stack` | Moves working space above `WORK_STACK` for inline integers' operators and trait methods onto the heap when `std` or `alloc` is enabled |
| `serde` | `Serialize` and `Deserialize`, through `serde_core`; turns on no feature of another crate |
| `arbitrary` | `Arbitrary` for fuzzing; the `arbitrary` crate uses `std` |
| `proptest` | `Arbitrary` and strategies for property tests, with the `std` feature of `proptest` |
| `quickcheck` | `Arbitrary` for property tests; the `quickcheck` crate uses `std` |
| `triomphe` | `triomphe::Arc<[L; N]>` as a read-only heap storage, on a target with atomic pointers; on another target it turns nothing on |

With no feature the crate is `no_std` and does not allocate. `std` and `alloc` are independent:
either one gives the heap storages `Box<[L; N]>`, `Rc<[L; N]>` and `Arc<[L; N]>` and the forms that
return a `Vec` or a `String`, and neither turns the other on. `small-stack` changes nothing without
`std` or `alloc`, and no feature of an optional dependency turns on `std` or `alloc`.

## Example

```rust
use numo::{
  Decimal, ParseError,
  typenum::{U8, U10, U12},
};

type Price = Decimal<U10, U8>; // 18 digits, stored in an `i64`
type Quantity = Decimal<U12, U8>; // 20 digits, stored in an `i128`

fn main() -> Result<(), ParseError> {
  let price: Price = "64250.5".parse()?;
  let quantity: Quantity = "0.0015".parse()?;

  // The product type, `Decimal<U22, U16>`, is computed by the compiler; nothing is rounded.
  let notional = price.exact_mul(&quantity);
  assert_eq!(notional.to_string(), "96.37575");

  // Sums are checked against the decimal range, not only the storage range.
  assert_eq!(Price::MAX.checked_add(&price), None);

  Ok(())
}
```

## `Decimal`

- The value is `c / 10^Fraction`, where the coefficient `c` is stored in `Repr` and
  `|c| <= 10^(Integral + Fraction) - 1`, like SQL `NUMERIC(Integral + Fraction, Fraction)`. There
  is no NaN, infinity or negative zero.
- `Repr` is a signed or unsigned integer. It defaults to the smallest signed integer that holds the
  digits: `i8` up to 2 digits, `i16` up to 4, `i32` up to 9, `i64` up to 18, `i128` up to 38, and
  the wide integers `i192` up to 57, `i256` up to 76, `i320` up to 96, `i384` up to 115, `i448` up
  to 134, `i512` up to 153, `i576` up to 173, `i640` up to 192, `i704` up to 211, `i768` up to 230,
  `i832` up to 250, `i896` up to 269, `i960` up to 288 and `i1024` up to 307. A wider `Repr` can be
  named explicitly, and so can an unsigned one: `u8` up to 2 digits, `u16` up to 4, `u32` up to 9,
  `u64` up to 19, `u128` up to 38, `u192` up to 57, `u256` up to 77, `u320` up to 96, `u384` up to
  115, `u448` up to 134, `u512` up to 154, `u576` up to 173, `u640` up to 192, `u704` up to 211,
  `u768` up to 231, `u832` up to 250, `u896` up to 269, `u960` up to 288 and `u1024` up to 308. The
  type has the size, alignment and ABI of `Repr`.
- With a signed `Repr`, the range is symmetric and `Neg` is implemented. With an unsigned `Repr`,
  values run from zero to `MAX`, there is no negation, `checked_sub` returns `None` below zero,
  and parsing rejects a negative number as `Negative`, even `-0`.
- Zero digits, more than 308 digits, or a `Repr` that is too small are rejected during type
  checking. With the default `Repr`, zero or more than 307 digits fail wherever the type is written;
  with an explicit `Repr`, the type's constants and constructors fail, so no value of it can be
  created. The type itself has no bounds, so generic code can store and pass values without any.
- Every operation is exact or fails, unless it is asked to round or to saturate. `checked_add` and
  `checked_sub` return `None` outside the range, `exact_mul` returns a wider type that always holds
  the product, up to 307 digits, or 308 for two unsigned operands, `widen` converts to a type with
  at least as many digits, and `try_convert` reports `OutOfRange` or `Inexact` instead of rounding.
  Rounding happens only where it is asked for: `trunc`, `floor` and `ceil` round to an integer in
  their own direction, `to_f64` and `to_f32` round to the nearest float, and every other rounding
  takes an explicit `RoundingMode`: `round_to` converts to fewer fraction digits, `quantize` rounds
  to a multiple of a step, `div_round` divides into any decimal type, and `round_significant` rounds
  to a number of significant digits.
  The modes are `Up`, `Down`, `Ceiling`, `Floor`, `HalfUp`, `HalfDown`, `HalfEven` and `Up05`.
- Over an inline storage, the operators `+`, `-`, `+=` and `-=` take two values of one type, `+`
  and `-` also two references, and `Sum` adds the values or the references of an iterator; a heap
  storage has the forms with one owned operand too (see [Wide storage](#wide-storage)). They are
  exact too: a result outside the range panics in every build, whatever `overflow-checks` is, with
  the message of the native operators, where `checked_add` and `checked_sub` return `None` and
  `saturating_add` and `saturating_sub` the limit that it passes. `checked_rem` is the exact
  remainder, with the sign of the dividend. There are no `*`, `/` or `%` operators: `exact_mul`
  and `div_round` are methods.
- The parts and the digits of a value: `trunc`, `fract`, `floor` and `ceil`, in the type of the
  value, where `floor` and `ceil` report a result out of range, and `is_integer`,
  `order_of_magnitude`, `significant_digits` and `fraction_digits`.
- Conversions follow the sign of the storage. The product of two unsigned storages is unsigned,
  and any other product is signed. `widen` converts an unsigned storage to any storage, but a
  signed storage only to a signed one. `try_convert` reports a negative value converted to an
  unsigned storage as `OutOfRange`.
- The conversions with `f64` and `f32` are for interchange and display. `to_f64` and `to_f32` return
  the nearest float, rounded once. `round_from_f64` reads the exact binary value of a float and
  `from_f64_shortest` its shortest text, so that `0.1` reads as `0.1`; each rounds once with a
  `RoundingMode`, and each has an `f32` form. `DecimalFloat` has the six for generic code.
- Methods that depend only on the storage are `const fn` for each inline storage, so constants can
  be parsed and computed at compile time.
- The constants `INTEGRAL`, `FRACTION` and `DIGITS` give the digit counts of a type, and over an
  inline storage `SIGNED` whether its storage is signed. Sealed traits give generic code the items
  of a type in two layers, the general one implemented for every storage and the const one for
  every inline storage. The general layer requires `Clone` but not `Copy`: `FixedDecimal`, with
  the digit counts, the queries, the arithmetic, the operators `+` and `-` on values, `Sum` and
  `zero()`, `max_value()` and `min_value()`, `SignedFixedDecimal` and `UnsignedFixedDecimal` for
  each sign, and `DecimalOne`, with `one()`; these functions return the constants `ZERO`, `MAX`,
  `MIN` and `ONE`, or over a heap storage those of its inline storage. The const layer,
  `ConstFixedDecimal` and `ConstDecimalOne`, adds `Copy`, the assignments `+=` and `-=` of
  `DecimalAssign` and the constants themselves, which a generic `const fn` can read. `ExactMul`,
  `WidenTo`, `ConvertTo` and `DivRound` have the methods between decimal types, and `DecimalFloat`
  the conversions with the floats. Code generic over `Decimal<I, F, R>` adds the bound
  `Decimal<I, F, R>: FixedDecimal`.
- `parse`, a `const fn` of each inline storage, and `FromStr` accept ASCII text with an optional
  sign, point and exponent, and `_` separators as in Rust literals: the numeric strings of the
  General Decimal Arithmetic specification and every form that `f64` parses, such as `-1.5`,
  `+.5`, `5.`, `2.5E-3` and `1_000`. Infinity and NaN are recognized and reported as `NotFinite`,
  because a `Decimal` is always finite. A value that does not fit is `OutOfRange` or `Inexact`,
  never rounded.
- `dec!` writes a decimal literal in the source, which `parse` reads when the crate is compiled,
  of the type that its context expects or that `as` names: `dec!(0.01)`,
  `dec!(-2.5e-3 as Price)`. A literal that the type does not hold fails to compile: in a `const`
  or a `static` item and with `as` when the code is checked, and elsewhere when the code is
  generated.
- `Display` writes the shortest exact text, without an exponent, and `{:e}` and `{:E}` write it in
  scientific notation, such as `6.42505e4`, or with `#` in engineering notation, such as
  `64.2505e3`. Format precision pads with zeros but never rounds.

```rust
use numo::{
  Decimal, Scaled, dec,
  typenum::{U8, U10},
};

type Price = Decimal<U10, U8>;

fn main() {
  const TICK: Price = dec!(0.01);
  let mut price: Price = dec!(64_250.5);
  price += dec!(0.25);
  let ask = price + dec!(1e-2);
  assert!(ask == dec!(64_250.76));
  assert_eq!(dec!(0.5 as Price).checked_add(&TICK), Some(dec!(0.51 as Price)));
  let quoted: Scaled<Price> = dec!(1.50);
  assert_eq!(quoted.to_string(), "1.50");
}
```

## `Scaled`

A `Decimal` writes the shortest exact text, so `0.00100000` reads as `0.001` and writes back as
`0.001`. `Scaled<D>` keeps the scale of the text beside the decimal, the number of fraction digits
that the text showed, for code that must write a text back as it came. It parses with the grammar
of `Decimal::parse`, in a `const fn` of each inline storage and through `FromStr`, writes at least
as many fraction digits as its scale, and compares, orders and hashes by value only. Every decimal
trait is implemented for it over any decimal, so generic code takes a `Scaled` and a bare decimal
alike: a sum takes the larger scale, an exact product the sum of the scales, a value of `round_to`
or a quotient the fraction digits of its target type, and a value read from a float those of the
type or, by its shortest text, those of the text. The operators `+`, `-`, `+=` and `-=` and `Sum`
work as for a decimal, and their result takes the larger scale. A scale above 65535 is
`ScaleTooLarge`, which only the `parse` of `Scaled` reports. A literal of `dec!` keeps its scale
too: `dec!(1.50)` writes `1.50`.

```rust
use numo::{
  Decimal, FixedDecimal, ParseError, Scaled,
  typenum::{U8, U10},
};

type Price = Scaled<Decimal<U10, U8>>;

fn main() -> Result<(), ParseError> {
  let price: Price = "64250.50000".parse()?;
  assert_eq!(price.to_string(), "64250.50000");
  assert_eq!(price.scale(), 5);

  // The scale is presentation only, and a sum takes the larger one.
  assert_eq!(price, "64250.5".parse()?);
  let tick: Price = "0.10".parse()?;
  assert_eq!(price.checked_add(&tick).unwrap().to_string(), "64250.60000");

  Ok(())
}
```

## Wide storage

Decimals with more than 38 digits are stored in `i192` to `i1024` or `u192` to `u1024`, every 64
bits: aliases of `Int` and `Uint` with three to sixteen 64-bit limbs. Any uint256 amount, such as a
token balance, has at most 78 digits and fits a `u320`. The 308th digit fits only a `u1024`, which
must be named explicitly, as in `Decimal<U308, U0, u1024>`: no signed storage holds 308 digits, so
the default storage stops at 307, and so does the product of `exact_mul` but for two unsigned
operands, which have a product of up to 308 digits: the product of any two decimals of at most 512
bits has a type. A wide coefficient is built from its limbs, least significant first, and
`from_repr` checks its range; decimal text with an exponent parses to the same value.

```rust
use numo::{
  Decimal, ParseError,
  typenum::{U18, U60},
  u320,
};

// Any uint256 amount of a token with 18 decimals.
type TokenAmount = Decimal<U60, U18, u320>;

fn main() -> Result<(), ParseError> {
  // The raw amount 1.5 * 10^18 as the four limbs of a uint256.
  let raw: [u64; 4] = [1_500_000_000_000_000_000, 0, 0, 0];
  let [l0, l1, l2, l3] = raw;
  let amount = TokenAmount::from_repr(u320::from_limbs([l0, l1, l2, l3, 0])).unwrap();
  assert_eq!(amount.to_string(), "1.5");
  assert_eq!("1500000000000000000e-18".parse::<TokenAmount>()?, amount);

  Ok(())
}
```

With the `std` or the `alloc` feature, `Decimal` also takes a wide integer of 192 to 1024 bits whose
limbs are in a `Box`, an `Rc` or an `Arc`, and with the `triomphe` feature in a `triomphe::Arc`,
such as `Decimal<U60, U18, Uint<U320, Box<[u64; 5]>>>`. Such a decimal has the size of a pointer, is
not `Copy`, and has no constants, no `const fn`s and no literal: its API is the traits,
`FixedDecimal` and the traits beside it, with `zero`, `min_value`, `max_value` and `one` for the
constants, and a literal reaches it through `from_inline`. It computes in its inline storage, the
wide integer of the same width and sign, and builds only the decimals that it returns, none when it
returns `None` or an error. In a `Box`, `+=`, `-=`, a unary minus and an operator with an owned
operand store their result in the allocation of that operand, and an operator on two references
allocates its result; in an `Rc` or an `Arc` every result is a new allocation, and there is no `+=`
or `-=`. `exact_mul` returns the product in an inline storage, and `widen` stores it. Each operation
computes on the stack before it stores, so a heap storage keeps the value off the stack and not the
working space. `to_inline` reads a value without a clone, and serde writes and reads a heap decimal
as its inline twin.

```rust
use numo::{
  Decimal, ParseError, Uint, dec,
  typenum::{U18, U60, U320},
  u320,
};

type Amount = Decimal<U60, U18, u320>;
type Boxed = Decimal<U60, U18, Uint<U320, Box<[u64; 5]>>>;

fn main() -> Result<(), ParseError> {
  let mut total = Boxed::from_inline(dec!(1.5));
  let fee: Boxed = "0.25".parse()?;
  total += &fee; // in the allocation of `total`
  let sum = &total + &fee; // a new allocation
  assert_eq!(sum.to_inline(), dec!(2 as Amount));
  assert_eq!(size_of::<Boxed>(), size_of::<usize>());

  Ok(())
}
```

## Integers

`Uint<Bits, Repr>` and `Int<Bits, Repr>` hold any width `Bits` in a storage `Repr` of at least
`Bits` bits: a native integer, `u8` to `u128` for `Uint` and `i8` to `i128` for `Int`, which holds
the value itself, or an array of limbs, least significant limb first, in two's complement for
`Int`: `[u64; N]`, `[u32; N]`, `[u16; N]`, `[u8; N]` or `[u128; N]`. Zero bits hold only zero, in
every storage. Without `Repr`, the storage is the zero-sized `[u64; 0]` for zero bits, the smallest
native integer that holds the width from 1 to 128 bits, and from 129 to 65536 bits
`[u64; ceil(Bits / 64)]`, so `Uint<U7>` is `Uint<U7, u8>` and `Uint<U200>` is
`Uint<U200, [u64; 4]>`. `[u32; N]` computes with native 64-bit intermediates, and `[u8; N]` has
alignment 1 and holds the little-endian bytes of the value on every target. `[u128; N]` has the
layout of an array of `u128`, for memory shared with code that stores 128-bit words. Its arithmetic
works on the 64-bit halves of each limb, as no wider native integer exists; its speed relative to
`[u64; N]` depends on the operation, the width and the target (formatting a value of a few limbs is
several times slower), so choose it for layout, not for speed. The aliases name `u0` to `u1024` and
`i0` to `i1024`, except the native widths 8, 16, 32, 64 and 128, in the default storage: `[u64; 0]`
for zero bits, so that `u0` and `i0` take no space, the smallest native integer for 1 to 127 bits,
such as `u7` for `Uint<U7, u8>`, and `[u64; ceil(N / 64)]` for 129 to 1024 bits, such as `u144` for
`Uint<U144, [u64; 3]>`. They also name `u2048`, `u4096`, `i2048` and `i4096`. The non-zero integers
have the aliases `NonZeroUN` and `NonZeroIN` for the same widths, such as `NonZeroU7` for
`NonZeroUint<U7, NonZero<u8>>`, except zero bits, which hold no value that is not zero, and the
native widths, whose names `core::num` has, and `FixedBits<Bits, Repr>` has the eighteen lowercase
aliases `b0` to `b4096` (including the native widths `b8` to `b128`, distinct from `typenum`'s
uppercase type-level bits `typenum::B0` and `typenum::B1`). Any other width or storage is written
out, such as `Uint<U8192>` or `Uint<U24, [u8; 3]>`, and a width that `typenum` has no constant for
is computed, as in `Uint<Sum<U1024, U476>>` for 1500 bits.

With the `std` or the `alloc` feature, `Uint`, `Int`, `NonZeroUint` and `NonZeroInt` also take an
array of limbs in a `Box<[L; N]>`, for limbs `L` from `u8` to `u128`, at every width that the array
holds, such as `Uint<U4096, Box<[u64; 64]>>`. Such an integer has the size of a pointer, is not
`Copy`, and has no constants and no `const fn`s: its API is the traits, with `FixedInteger::zero`,
`min_value` and `max_value` and `IntegerOne::one` for the constants. An operator on two references
allocates its result, a compound assignment of `Uint` or `Int` computes in place, and an operator
with an owned operand stores its result in the allocation of that operand, the left one of two. A
method builds only the integers that it returns, none when it returns `None` or an error, and one
that takes its integer by value, as the casts between the signs do, stores its result in that
allocation, while a cast, such as `checked_cast`, builds its target from the words of the source and
frees a source given by value. Results cross the stack by value, while multiplication, division,
remainder, exponentiation, greatest common divisor, least common multiple, extended greatest
common divisor, `inv_ring`, the Montgomery products, and the modular arithmetic of `ModularOps`
move working space larger than `WORK_STACK`
(default `1024` bytes on `target_os = "none"` / `"espidf"`, `65_536` bytes elsewhere, overridable
via `--cfg numo_work_stack="..."`) onto the heap when `std` or `alloc` is enabled; `small-stack`
extends the same limit to inline array integers' operators and trait methods. `From` moves a
`Box<[L; N]>` out of an integer, and into one whose width fills the array, without a copy, and `ArrayInteger`
reads and builds the limbs. serde writes and reads a boxed integer as the inline integer of its
width.

```rust
use numo::{FixedInteger, Uint, typenum::U4096};

type U4096x64 = Uint<U4096, Box<[u64; 64]>>;

let (a, b) = (U4096x64::from(3u64), U4096x64::from(5u64));
let mut total = U4096x64::zero();
total += &a; // in place
let product = &a * &b; // a new allocation
let sum = a.clone() + &b; // in the allocation of the clone
assert_eq!(total.to_string(), "3");
assert_eq!(product.to_string(), "15");
assert_eq!(sum.to_string(), "8");
```

- `const` items and methods: `BITS`, `BYTES` and `SIGNED` (`false` for `Uint`, `true` for `Int`,
  inherent for every storage), `ZERO`, `MIN` and `MAX`, and `ONE` from one bit for `Uint`
  and from two bits for `Int`; for a native integer, `new`, which panics if the value does not fit,
  `try_new`, which returns an error instead, and `value`, and for `Int` over a native integer
  `to_bits`, `from_bits` and `try_from_bits`, which convert with the `Bits`-bit two's-complement
  pattern in the unsigned native integer of the storage's size; for an array, `from_limbs` for a
  width that fills its limbs, `checked_from_limbs` for any width, which returns `None` unless the
  limbs hold a value of `Bits` bits, `checked_from_limbs_slice`, `wrapping_from_limbs_slice`,
  `overflowing_from_limbs_slice`, `saturating_from_limbs_slice` and `strict_from_limbs_slice`,
  which read a slice of limbs of any length as the slices of bytes are read, and `to_limbs`,
  `as_limbs` and `into_limbs`; `is_zero` and `is_one`, plus `is_negative` and `is_positive` for
  `Int`.
- The arithmetic of the native integers at the width `Bits`, as `const fn`s: addition, subtraction,
  multiplication, negation, division, remainder and exponentiation in the `checked_*`,
  `wrapping_*`, `overflowing_*`, `saturating_*` and `strict_*` forms that the native integers have,
  the Euclidean, rounded and exact division, the next multiple, the square root and the root of
  any degree, the logarithms, the midpoint, the absolute difference, `gcd`, `lcm`, `checked_lcm`,
  and `extended_gcd` (`Int` at every width and `Uint` at every width except one bit),
  `carrying_mul` and
  `carrying_mul_add`, the low and the high half of `self * rhs + carry + add`, whose low half for
  `Int` is the `Uint` of the same width, `carrying_add`, `borrowing_sub`, `add_signed` and
  `sub_signed` in the five overflow forms, `checked_signed_diff`, `is_multiple_of` and the next
  power of two for `Uint`, and `abs` and its forms, `unsigned_abs`, `signum`, `checked_isqrt`,
  `add_unsigned` and `sub_unsigned` in the five overflow forms, and `carrying_add` and
  `borrowing_sub`, whose flag is an overflow of the range, for `Int`.
  Addition, subtraction, multiplication, exact division and the shifts, and negation for `Int`,
  also have the `unchecked_*` form, as `const unsafe fn`s whose caller guarantees that the
  `checked_*` method would return `Some`. `widening_mul`, for every storage, returns the exact
  product of two integers of any widths and storages whose widths sum to at most 65536 bits, in
  the integer of the sum of the widths, in its default storage: the product of two `u256` is a
  `u512`. The operators `+`, `-` and `*`, their compound assignments, `-` for `Int`, `Sum` and
  `Product` panic or wrap on overflow as `overflow-checks` decides, as for the native integers, and
  so do `pow`, `next_multiple_of` and `next_power_of_two`; `/` and `%` and their compound
  assignments, like the division methods, and an overflowing `lcm` panic in every build.
  `gcd`, `lcm`, `checked_lcm` and `extended_gcd` run in variable time; for secret values, use a
  constant-time crate such as `crypto-bigint`. Every panic reports the caller, as the operators of
  the native integers do, but that of `pow`, which reports a line in `core` as the native `pow`
  does.
- Mixed signed and unsigned arithmetic at the width `Bits`, as `const fn`s of the inline storages
  and through `UnsignedFixedInteger` (with its associated type `Signed`, which `UnsignedBits` also
  uses) and `SignedFixedInteger` (with `Unsigned`): `add_signed` and `sub_signed` in the
  `checked_*`, `wrapping_*`, `saturating_*`, `overflowing_*` and `strict_*` forms and
  `checked_signed_diff` on `Uint`, and `add_unsigned` and `sub_unsigned` in the same five forms on
  `Int`. On a heap storage, each method allocates at most the integer that it returns, none for
  `None` and none before a `strict_*` panic.

  ```rust
  use numo::{UnsignedFixedInteger, i7, i256, u7, u256};

  const NEXT: Option<u7> = u7::new(10).checked_add_signed(&i7::new(-3));
  assert_eq!(NEXT, Some(u7::new(7)));
  assert_eq!(u7::ZERO.saturating_add_signed(&i7::new(-5)), u7::ZERO);
  assert_eq!(u7::new(10).checked_signed_diff(&u7::new(73)), Some(i7::new(-63)));
  assert_eq!(i7::MIN.checked_add_unsigned(&u7::MAX), Some(i7::MAX));

  fn shift_by<T: UnsignedFixedInteger>(base: &T, delta: &T::Signed) -> Option<T> {
    base.checked_add_signed(delta)
  }

  assert_eq!(shift_by(&u256::from(100u64), &i256::from(-25)), Some(u256::from(75u64)));
  ```
- The arithmetic modulo a modulus of `Uint` and `Int`, through `ModularOps`: `reduce_mod`,
  `add_mod`, `sub_mod`, `neg_mod`, `mul_mod`, `pow_mod` and `inv_mod`, as `const fn`s of the inline
  storages, on any operands (including negative values and values at or above the modulus),
  counting a modulus by its magnitude `|modulus|` with results in `0..|modulus|`, raising the
  modular inverse to `|exp|` for a negative `exp` on `Int` (panicking when no inverse exists), with
  a panic for a zero modulus in every build and a `checked_*` form of each; and the inverse modulo
  `2^Bits` and Montgomery's product of `Uint`: `inv_ring`, and `mul_redc` and `square_redc` with
  `R = 2^Bits` in every storage and `inv` the negated inverse of the modulus modulo `2^64`, which
  panic for an `inv` that does not belong to the modulus, as for every even modulus, and have
  checked forms. Their time depends on the values: they are not for secrets.

  ```rust
  use numo::{i7, u7};

  let p = u7::new(101);
  assert_eq!(u7::new(3).pow_mod(&u7::new(100), &p), u7::ONE);
  assert_eq!(u7::new(3).inv_mod(&p), Some(u7::new(34)));
  assert_eq!(u7::new(100).add_mod(&u7::new(100), &p), u7::new(99));
  assert_eq!(u7::MAX.mul_mod(&u7::MAX, &u7::new(10)), u7::new(9));
  assert_eq!(u7::new(5).checked_mul_mod(&u7::new(6), &u7::ZERO), None);

  assert_eq!(i7::new(-3).reduce_mod(&i7::new(5)), i7::new(2));
  assert_eq!(i7::new(3).pow_mod(&i7::new(-1), &i7::new(10)), i7::new(7));
  assert_eq!(i7::new(-1).inv_mod(&i7::MIN), Some(i7::MAX));
  ```
- The bit operations of the native integers at the width `Bits`, as `const fn`s: the counts of
  ones and zeros, leading and trailing, the highest and the lowest one and their isolation, the
  bit reversal, the rotations, the shifts in every overflow form, the unbounded shifts and the exact
  shifts of the unstable native API, `bit` and `set_bit`, `bit_width` and `is_power_of_two` for
  `Uint`, and the casts `cast_signed` and `cast_unsigned` between `Uint` and `Int` of the same width
  and storage size. They count and move the `Bits` bits alone, whatever the storage, so
  `u7::MAX.leading_ones()` is 7 and `reverse_bits` works at any width. The operators `!`, `&`,
  `|`, `^`, `<<` and `>>`, with an amount of any primitive integer type, and their compound
  assignments work for every storage; a shift amount that is `Bits` or more, or negative, overflows
  as the native shifts do, and `bitand`, `bitor`, `bitxor` and `not` serve constant contexts.
- Bit-field extraction from the ten native integers (`u8` to `u128` and `i8` to `i128`), as
  `const fn`s of the inline storages and through `IntegerBits` for every storage: `extract_u8` to
  `extract_u128` and `extract_i8` to `extract_i128` read `Bits` bits starting at a `u32` bit offset
  (`start_bit`), unsigned for `Uint` and in two's complement for `Int` (panicking if
  `start_bit + Bits` exceeds the source's width, and allocating at most the returned integer on a
  heap storage, none before a panic). The sealed `FieldOf<Source>` bound rejects a field wider than
  its source at compile time. On `Int` over a native storage (`i8` to `i128`), `to_bits`,
  `from_bits` and `try_from_bits` convert directly with the `Bits`-bit two's-complement pattern in
  the unsigned native integer of the same size (`cast_unsigned` and `cast_signed` are the typed
  forms for every storage).

  ```rust
  use numo::{BitWidth, FieldOf, IntegerBits, Uint, i7, typenum::U7, u7};

  const FIELD: u7 = u7::extract_u16(0b1101_0110_0100, 4);
  assert_eq!(FIELD, u7::new(0b101_0110));
  assert_eq!(i7::extract_i16(-0x50, 4), i7::new(-5));
  assert_eq!(i7::new(-5).to_bits(), 0x7b);
  assert_eq!(i7::from_bits(0x7b), i7::new(-5));
  assert!(i7::try_from_bits(0x80).is_err());

  fn unpack<B>(word: u32, start_bit: u32) -> Uint<B>
  where
    B: BitWidth,
    Uint<B>: FieldOf<u32>,
  {
    Uint::<B>::extract_u32(word, start_bit)
  }

  assert_eq!(unpack::<U7>(0x07b0, 4), u7::new(0x7b));
  ```
- Numeric equality, ordering and hashing, where the hash depends only on the value and `Bits`,
  whatever the storage, and `Default`, which is zero. `PartialEq` and `PartialOrd` with each native
  integer, both ways, compare the values as integers, whatever the widths and the signs, as in
  `Int::<U7>::new(-1) < 0u8` and `u256::MAX > u128::MAX`. With them in a build, a comparison of a
  native integer with an expression whose type is inferred from it, such as `n == m.into()`,
  `n == s.parse().unwrap()` or `n == v.iter().sum()`, needs the type named, as in
  `n == u64::from(m)`.
- The text of the native integers at the width `Bits`: `from_str_radix`, a `const fn` for the
  radixes 2 to 36, and `FromStr` read an optional sign and digits, with the error of the native
  integers, `core::num::ParseIntError`, and reject a value outside the range of `Bits`, whatever
  the storage holds. `Display` and `Debug` write decimal, `{:b}`, `{:o}`, `{:x}` and `{:X}` write
  the digits of a `Uint` and the two's complement of the `Bits` bits of an `Int`, and `{:e}` and
  `{:E}` write scientific notation, rounding half to even at a precision, all with the flags of the
  native integers and without allocation. With the `std` or the `alloc` feature, `to_str_radix`
  returns the text that `from_str_radix` reads back, in the radixes 2 to 36, with `-` and the
  digits of the magnitude of a negative `Int`, where `{:x}` writes its bits: `-1` and `7f` for
  `i7` -1.
- `n!` writes an integer literal in decimal, `0x`, `0o` or `0b` with `_` separators (and an
  optional `-`), read and checked when the crate is compiled, for `Uint`, `Int`, `NonZeroUint`,
  `NonZeroInt` and `FixedBits` over every inline storage, for `u8` to `u128` and `i8` to `i128`,
  and for `Wrapping` and `Saturating` of any of those integers (a heap integer converts from an
  inline one, as in `n!(5 as u256).widen()`). Its type comes from the context or is written after
  `as`, as in `n!(0xffff_ffff as u256)` — no suffix on the token names a type, and `n!(1.5)` is not
  a decimal (`dec!` writes decimals). An `&Self` method operand such as `x.checked_add(&n!(5))`
  infers directly, while an operand beside an operator or a comparison writes `as Type`, as in
  `x + n!(5 as u256)` or `x < n!(5 as u256)`. A literal that its type does not hold fails to
  compile: in a `const` or a `static` item and with `as` when the code is checked, and elsewhere
  when the code is generated.

  ```rust
  use numo::{NonZeroU7, i7, i24, n, u7, u256};

  const P: u256 =
    n!(0xffff_ffff_0000_0001_0000_0000_0000_0000_0000_0000_ffff_ffff_ffff_ffff_ffff_ffff);
  assert!(P > u128::MAX);

  let step: i24 = n!(-1_000);
  assert_eq!(step.to_string(), "-1000");

  let x: u7 = n!(100);
  assert_eq!(x.checked_add(&n!(5)), Some(n!(105 as u7)));
  assert_eq!(x + n!(0b1010 as u7), n!(110 as u7));

  const MIN_7: i7 = n!(-0x40);
  const FIVE: NonZeroU7 = n!(5);
  assert_eq!((MIN_7, x / FIVE, n!(0o77 as u64)), (i7::MIN, n!(20 as u7), 63u64));
  ```
- `Wrapping<T>` and `Saturating<T>` fix wrapping or saturating overflow semantics in the type, with
  `#[repr(transparent)]` and a public field (`pub T`) matching `core::num::Wrapping` and
  `core::num::Saturating`. Over `Uint` and `Int` for every storage, they implement `+`, `-`, `*`,
  `/`, `%`, `!`, `&`, `|`, `^` in all four value/reference combinations and their compound
  assignments for both wrappers and bare integers (`w += x` and `w += &x`), `Sum` and `Product`
  (step-by-step saturating on `Saturating`), unary `-` (for both `Uint` and `Int` on `Wrapping`,
  and for `Int` alone on `Saturating`), and `<<`, `>>`, `<<=`, `>>=` by `u32` (and `&u32`) on
  `Wrapping`; `Saturating`'s `%` is the plain remainder of `T` (panicking on zero divisor and
  `MIN % -1`), and for the native integers `core::num::Wrapping` and `core::num::Saturating`
  provide the operators. Over a `Box` or shared heap storage, every operator and fold keeps the
  integer's own allocation and `WORK_STACK` working-space counts. Beyond `core::num`, they provide
  `From` both ways with `Uint` and `Int`, `Borrow`/`BorrowMut`/`AsRef`/`AsMut`, `FromStr`,
  `LowerExp` and `UpperExp` (`Debug` writes `T` directly), `n!` literals, transparent `Serialize`
  and `Deserialize` under `serde`, zero-copy `const fn` views over references, slices and arrays
  (`from_ref`, `from_mut`, `from_slice`, `from_slice_mut`, `from_array_ref`, `from_array_mut`,
  `as_inner_slice`, `as_inner_slice_mut`, `as_inner_array`, `as_inner_array_mut`) and `std`/`alloc`
  in-place conversions of `Vec`, `Box<[T]>`, `Rc<[T]>` and `Arc<[T]>` (`from_vec`,
  `into_inner_vec`, `from_boxed_slice`, `into_inner_boxed_slice`, `from_rc_slice`,
  `into_inner_rc_slice`, `from_arc_slice`, `into_inner_arc_slice`), and inherent `MIN`, `MAX`,
  `BITS`, bit counts, rotations, `reverse_bits`, byte-order methods, `pow`, `abs`, `signum`,
  `is_positive`, `is_negative`, `is_power_of_two` and (on `Wrapping`) `next_power_of_two`.

  ```rust
  use numo::{Saturating, Wrapping, i7, n, u7, u256};

  let mut w: Wrapping<u7> = n!(127);
  w += u7::ONE;
  assert_eq!(w, Wrapping(u7::ZERO));
  assert_eq!(-Wrapping(u7::ONE), Wrapping(u7::MAX));
  assert_eq!(Wrapping(u7::ONE) << 7, Wrapping(u7::ONE));
  assert_eq!(Wrapping(i7::MIN) / Wrapping(i7::new(-1)), Wrapping(i7::MIN));

  let mut s: Saturating<u256> = n!(10);
  s -= n!(25 as Saturating<u256>);
  assert_eq!(s, Saturating(u256::ZERO));
  assert_eq!(-Saturating(i7::MIN), Saturating(i7::MAX));
  assert_eq!(Saturating(i7::MIN) / Saturating(i7::new(-1)), Saturating(i7::MAX));

  let mut values = [u7::new(120), u7::MAX];
  for item in Wrapping::from_slice_mut(&mut values) {
    *item += u7::new(10);
  }
  assert_eq!(values, [u7::new(2), u7::new(9)]);
  ```
- `FixedBits<Bits, Repr>` holds `Bits` bits with `#[repr(transparent)]` over `Uint<Bits, Repr>` in
  every inline and heap storage of `Uint` (with the eighteen lowercase aliases `b0`, `b1`, `b8`,
  `b16`, `b32`, `b64`, `b128`, `b160`, `b192`, `b256`, `b320`, `b384`, `b448`, `b512`, `b768`,
  `b1024`, `b2048` and `b4096`), omitting arithmetic operators and numeric traits so hashes, keys,
  masks, digests and bit vectors cannot be added or multiplied by accident. The `const fn` bridge
  `from_uint`, `as_uint` and `as_uint_mut`, `into_uint`, `From` both ways,
  `Borrow`/`BorrowMut`/`AsRef`/`AsMut`, and the same zero-copy reference, slice, array, `Vec`,
  `Box<[T]>`, `Rc<[T]>` and `Arc<[T]>` views as `Wrapping` and `Saturating` convert and borrow with
  `Uint` without cloning or allocating; `Ord` compares from the most
  significant bit down (lexicographical big-endian byte order, for sorted maps and sets) and `Hash`
  matches `Uint` across storages; `!`, `&`, `|` and `^` (and `&=`, `|=`, `^=`) delegate to `Uint`,
  and `<<` and `>>` (and `<<=`, `>>=`) by `u32` (and `&u32`) shift bits out and zeros in, producing
  zero whenever `shift >= Bits` without overflowing, while preserving `Uint`'s allocation contract
  over `Box` and shared heap storages. It provides `BITS`, `BYTES` and `ZERO`, bit queries,
  rotations and `reverse_bits`, byte arrays, checked byte slices, `copy_be_bytes_to` /
  `copy_le_bytes_to`, `byte`, `swap_bytes` and (under `std` or `alloc`) `to_be_bytes_vec` /
  `to_le_bytes_vec`, `n!` literals, fixed-width hexadecimal text (`0x` plus `2 * BYTES` digits on
  `Display` and `Debug`, raw digits on `LowerHex` and `UpperHex` or with `0x` under `#`, all
  honouring width, fill and alignment, parsed by `FromStr` with `ParseBitsError`: `Prefix`,
  `Length`, `InvalidDigit`, `Overflow`), and under `serde` that same fixed-width `0x` string in
  every format plus `numo::serde::{fixed_hex, be_bytes, le_bytes}`.

  ```rust
  use numo::{FixedBits, ParseBitsError, Uint, b0, b32, b256, n, typenum::U12};

  const MASK: b256 = n!(0xff);
  assert_eq!(MASK.count_ones(), 8);
  assert_eq!(MASK >> 8u32, b256::ZERO);
  assert_eq!(FixedBits::from_ref(&Uint::<U12>::MAX).to_string(), "0x0fff");

  let word: b32 = "0xdeadbeef".parse().unwrap();
  assert_eq!(word.to_be_bytes(), [0xde, 0xad, 0xbe, 0xef]);
  assert_eq!(word.swap_bytes().to_string(), "0xefbeadde");
  assert_eq!(format!("{word:_>12}"), "__0xdeadbeef");
  assert_eq!(format!("{word:X}"), "DEADBEEF");
  assert_eq!(b0::ZERO.to_string(), "0x");
  assert_eq!("0x1000".parse::<FixedBits<U12>>(), Err(ParseBitsError::Overflow));
  ```
- The bytes of the native integers at the width `Bits`, the low `BYTES` bytes of the storage, in
  two's complement for `Int`: `to_le_bytes`, `to_be_bytes` and `to_ne_bytes` return an array whose
  length is part of its type, up to 8192 bits, and `checked_from_le_bytes` and the other orders read
  one back, checking the bits of the last byte above the width, while at a width of whole bytes
  `from_le_bytes` and the others read every array. `checked_from_le_slice`,
  `wrapping_from_le_slice`, `overflowing_from_le_slice`, `saturating_from_le_slice` and
  `strict_from_le_slice` read a slice of any length, `copy_le_bytes_to` writes the bytes to a
  buffer at any width, and `byte` reads one byte. At a width of whole bytes, `swap_bytes`,
  `to_be`, `to_le`, `from_be` and `from_le` convert the byte order as the native integers do, by
  value rather than by layout. With the `std` or the `alloc` feature, `to_le_bytes_vec` and
  `to_be_bytes_vec` return the bytes at any width, and `to_le_bytes_trimmed_vec` and
  `to_be_bytes_trimmed_vec` the shortest bytes that the slices read back: none for zero, and the
  shortest two's complement of an `Int`.
- The digits of a `Uint` in any base, through `UnsignedDigits`: `checked_from_radix_be` and
  `checked_from_radix_le`, `const fn`s, read digits in bytes in a radix from 2 to 256, and
  `checked_from_base_be` and `checked_from_base_le` read digits in `u64` from an iterator in any
  base from 2, each with `None` for a digit outside the base or a value outside the width;
  `to_base_le` writes the digits as an iterator without allocation, and with the `std` or the
  `alloc` feature `to_base_be`, `to_radix_be` and `to_radix_le` write them into a `Vec`, as in a
  base-58 text of a `u256`: `u256::checked_from_radix_be(&x.to_radix_be(58), 58) == Some(x)`.
- The casts of the native integers, still unstable, between any widths and signs: `checked_cast`,
  `wrapping_cast`, `saturating_cast`, `strict_cast` and the `unsafe` `unchecked_cast` into a
  `Uint`, an `Int` or a native integer, the checked, strict and unchecked ones also into a non-zero
  integer, `widen` into an integer of the same sign that is at least as wide and `truncate`, with
  its checked and saturating forms, into one that is at most as wide, the widths and the signs
  checked at compile time, and the checked, saturating and strict casts between `Uint` and `Int`
  of the same width. The standard conversions go by direction: `From` converts a native integer
  into a numo integer whose width holds every value of it, as in `u256::from(5u64)`, `TryFrom`
  converts a `usize` or an `isize` into any width and a numo integer into each native integer, with
  the error of the native conversions, and `bool` converts both ways. A literal without a suffix is
  an `i32`, so `u256::from(5)` fails to compile, while `i256::from(5)` compiles and `n!(5)` writes
  a `u256` literal directly.
- The conversions with the floats: `to_f64` and `to_f32` round to the nearest float, ties to even,
  as `as` converts the native integers, and `From` converts a width whose every value the float
  holds, at most 53 bits of `Uint` and 54 of `Int` into `f64`, and 24 and 25 bits into `f32`. From
  a float, as `const fn`s, `checked_from_f64`, `saturating_from_f64` and `strict_from_f64` truncate
  toward zero as the native `to_int_checked`, `as` and `to_int_strict` do, `round_from_f64` rounds
  with a `RoundingMode`, so that `HalfEven` rounds to the nearest integer, and `exact_from_f64`
  takes only an integer of the range. Their error, `FromFloatError`, reports NaN, the infinities, a
  value above the range and one below it apart, and for `exact_from_f64` a fraction. Each has an
  `f32` form.
- With the `serde` feature, `Serialize` and `Deserialize` at every width and in every storage,
  without allocation in numo: a value of up to 128 bits is written as a number, through the method
  of the smallest native integer of its sign that holds the width, and a wider one as its decimal
  text, in every format, so the form depends only on the width, the sign and the value. In a
  human-readable format, a value of up to 64 or of more than 128 bits reads from any integer that
  the format gives and from a decimal string, and one of 65 to 128 bits from a 128-bit integer, as
  `u128` reads; in other formats each class reads through its own method. As for `u128`, a field of
  65 to 128 bits fails in an untagged enum or a flattened struct. No error that numo builds names
  the input. The non-zero integers are written and read as their integers, and zero does not read;
  `Wrapping` and `Saturating` are transparent; and `FixedBits` is written and read as its
  fixed-width `0x` hexadecimal string in every format.
  The module `numo::serde` has helpers for `#[serde(with = "...")]`, each with the leaves
  `required` and `optional`, for numo's integers and the native integers (`fixed_hex`, `be_bytes`
  and `le_bytes` also accept `FixedBits`): `decimal`, the decimal
  text at every width; `quantity`, Ethereum's JSON-RPC QUANTITY of the unsigned integers, read as
  go-ethereum's `hexutil` decodes a number; `fixed_hex`, two hexadecimal digits for each byte of
  the width; `typed`, the form of the defaults, read alone and by its type in every format;
  `be_bytes` and `le_bytes`, the bytes of the value in either order, up to 8192 bits; and `ruint`,
  the form of ruint's `Uint`, read as ruint 1.21 reads it.
- Traits with one implementation for every storage of a kind and for the ten fixed-width native
  integers (`u8`, `u16`, `u32`, `u64`, `u128`, `i8`, `i16`, `i32`, `i64` and `i128`; `usize` and
  `isize` are omitted because their bit width varies with the target), for generic code, in two
  layers. The general layer requires `Clone` but not `Copy`: `FixedInteger`, with `BITS`, `SIGNED`,
  `zero()`, `min_value()`, `max_value()`, `is_zero`, `is_one`, the operators, `FromStr`, the formats
  and `from_str_radix()`, and `IntegerOne`, with `one()`; `zero()`, `min_value()`, `max_value()` and
  `one()` return the constants `ZERO`, `MIN`, `MAX` and `ONE`, and `IntegerAssign` adds the compound
  assignments. The const layer, `ConstFixedInteger` and `ConstIntegerOne`, adds `Copy` and the
  constants themselves, which a generic `const fn` can read. `UnsignedFixedInteger` and
  `SignedFixedInteger` have the methods of each sign, `NativeInteger` (identity on `u8` to `i128`),
  `ArrayInteger`, with the slices of limbs, and `FromLimbs` the construction of each kind, the
  arithmetic traits `OverflowingOps`, `CheckedOps`, `WrappingOps`, `SaturatingOps`, `StrictOps` and
  `UncheckedOps` the arithmetic, `IntegerMath`, `ExtendedGcd`, `UnsignedMath` and `SignedMath` the
  functions without an overflow prefix, such as `pow`, `isqrt`, `ilog10`, `gcd`, `lcm` and
  `extended_gcd`, `ModularOps` the arithmetic modulo a modulus, `IntegerBits`, `UnsignedBits`,
  `SignedBits` and `FieldOf<Source>` (including every native pair with `Source::BITS >= Self::BITS`)
  the bit operations, `IntegerBytes`, `ByteArray`, `FromByteArray`, `IntegerByteOrder` and
  `UnsignedDigits` the bytes and digits, `CheckedCastFrom`, `BoundedCastFrom`, `WidenFrom` and
  `TruncateFrom`, which the target implements, the casts, `IntegerFloat` the conversions with the
  floats, and `IntegerNonZero` (`NonZeroOf`) the associated non-zero integer (`core::num::NonZero`
  for `u8` to `i128`); with the bound `B: BitWidth`, such code uses `Uint<B>` and `Int<B>` for any
  width from 0 to 65536 bits. On `u8` to `u128` and `i8` to `i128` (and `NonZero` of them), a value
  receiver (`x.checked_add(1)`)
  keeps calling the standard library's inherent method (`CheckedOps::checked_add(&x, &y)` calls the
  trait method on a value), while with a trait in scope a reference receiver (`x: &u8`, as in
  `for x in &[1u8, 2]` or `iter().map(|x| ...)`) matches the `&self` trait method first and fails
  with `E0308` on a value argument (just as `num_traits::CheckedAdd` in `num-traits 0.2.19` does on
  `&u8`): dereference (`(*x).checked_add(1)`) or destructure (`for &x in ...`, `|&x| ...`) to call
  the inherent method, and use a qualified path if `num-traits` or `num-integer` is imported in the
  same scope (`E0034`).

```rust
use numo::{CheckedOps, ExtendedGcd, FixedInteger, i7, i256, u7, u256};

const GCD: u7 = u7::new(12).gcd(&u7::new(42));
assert_eq!(GCD, u7::new(6));
assert_eq!(u7::new(12).lcm(&u7::new(42)), u7::new(84));
assert_eq!(i7::MIN.gcd(&i7::ZERO), u7::new(64));

fn checked_total<T: FixedInteger + CheckedOps>(values: &[T]) -> Option<T> {
  values.iter().try_fold(T::zero(), |acc, x| acc.checked_add(x))
}

assert_eq!(checked_total(&[10u64, 20, 30]), Some(60));
assert_eq!(checked_total(&[u7::new(100), u7::new(27)]), Some(u7::MAX));
assert_eq!(checked_total(&[u256::MAX, u256::ONE]), None);

fn bezout<T: ExtendedGcd>(a: &T, b: &T) -> (T::Magnitude, T::Coefficient, T::Coefficient) {
  a.extended_gcd(b)
}

assert_eq!(bezout(&-12i32, &42i32), (6u32, 3i32, 1i32));
assert_eq!(bezout(&i7::new(-12), &i7::new(42)), (u7::new(6), i7::new(3), i7::ONE));
assert_eq!(
  u256::from(35u64).extended_gcd(&u256::from(15u64)),
  (u256::from(5u64), i256::from(1), i256::from(-2)),
);
```
- A width that its storage cannot hold, `2^32` bits or more, a width written with leading zero
  bits, which no `typenum` constant or operator gives, or a bit field wider than its source integer
  (`FieldOf`) is rejected during type checking, and so is a width of more than 65536 bits without
  an explicit storage.
- `NonZeroUint<Bits, Repr>` and `NonZeroInt<Bits, Repr>` hold the values of `Bits` bits that are
  not zero, in the native `NonZero` of a native storage, such as `core::num::NonZero<u8>`, whose
  niche gives `Option` the size of the integer, or in an array of limbs; without `Repr`, the
  storage is that of the default storage, and `NonZeroOf<T>` (`IntegerNonZero`) names the non-zero
  integer of an integer `T`, such as `NonZeroOf<u7>` (`NonZeroUint<U7, NonZero<u8>>`) or
  `NonZeroOf<u8>` (`core::num::NonZero<u8>`). `new` and `get` convert from and to the integer,
  `new_unchecked` converts without the check of zero, `from_str_radix` and `FromStr` parse as the
  integer does, with the error of the native `NonZero` integers for zero, `n!` writes a non-zero
  literal over any inline storage at compile time (rejecting zero), the formats and
  `to_str_radix` write what the integer writes, and the methods of the native `NonZero`
  integers at the width are `const fn`s: the bit counts, the highest and the lowest one, the
  rotations, the byte order of whole bytes, the checked and saturating multiplication, powers and
  addition, the logarithms, the square root, the midpoint, the division rounded up, the casts, and
  the negation and the absolute value of `NonZeroInt`. `Uint / NonZeroUint` and
  `Uint % NonZeroUint` cannot panic. `TryFrom` converts the integer of the same width and storage
  into a non-zero integer, with the error of the kind `Zero` for zero, as the native `NonZero`
  integers convert, and the conversions with the native `NonZero` integers go by the directions of
  the integers with the native integers, as in `NonZeroUint::<U16>::from(NonZero::<u8>::MAX)`. The
  casts take a non-zero integer as a source, into any integer, and as a target that takes no zero:
  of `checked_cast`, `strict_cast` and the `unsafe` `unchecked_cast`, and of `widen` from a
  non-zero integer, as the native `From` converts between the `NonZero` integers. The traits
  `FixedNonZero`, `UnsignedNonZero`, `SignedNonZero`, `NonZeroLimits` and `ConstNonZeroLimits` are
  implemented for every storage of `NonZeroUint` and `NonZeroInt` and for `core::num::NonZero` of
  `u8` to `u128` and `i8` to `i128` (with `FixedNonZero::new_unchecked` checking for zero and
  panicking in every build, and the same value-vs-reference method resolution on `&NonZero<uN>` and
  `&NonZero<iN>` as on `&uN` and `&iN`), `IntegerNonZero` maps `u8` to `u128` and `i8` to `i128` to
  `core::num::NonZero<Self>`, and `IntegerByteOrder` gives `NonZeroUint` and `NonZeroInt` the byte
  order in generic code.

```rust
use core::num::NonZero;

use numo::{FixedNonZero, IntegerNonZero, NonZeroOf, i256, u7, u256};

fn first_nonzero_square<T: IntegerNonZero + Clone>(values: &[T]) -> Option<T> {
  let first: NonZeroOf<T> = values.iter().cloned().find_map(NonZeroOf::<T>::new)?;
  first.checked_mul(&first).map(FixedNonZero::get)
}

let n: NonZeroOf<u8> = NonZero::<u8>::new(5).unwrap();
assert_eq!(n.get(), 5);
assert_eq!(first_nonzero_square(&[0u8, 5]), Some(25u8));
assert_eq!(first_nonzero_square(&[u7::ZERO, u7::new(5)]), Some(u7::new(25)));
assert_eq!(first_nonzero_square(&[u256::ZERO, u256::from(12u64)]), Some(u256::from(144u64)));
assert_eq!(first_nonzero_square(&[i256::ZERO]), None);
```

#### License

`numo` is dual-licensed under the MIT license or the Apache License (Version 2.0), at your option.

See [LICENSE-APACHE](LICENSE-APACHE), [LICENSE-MIT](LICENSE-MIT) for details.

Copyright (c) 2026 Al Liu.

[Github-url]: https://github.com/al8n/numo/
[CI-url]: https://github.com/al8n/numo/actions/workflows/ci.yml
[doc-url]: https://docs.rs/numo
[crates-url]: https://crates.io/crates/numo
[codecov-url]: https://app.codecov.io/gh/al8n/numo/
