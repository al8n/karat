//! Exact fixed-point decimal numbers whose digit counts are part of the type.
//!
//! [`Decimal<Integral, Fraction, Repr>`](Decimal) stores the value `c / 10^Fraction` as an integer
//! coefficient `c` of type `Repr`, with `|c| <= 10^(Integral + Fraction) - 1`. The digit counts are
//! [`typenum`] numbers, so capacity is checked during type checking: a type holds up to 307 digits,
//! or 308 in an explicit `u1024`, and no value can be created for a type with more digits or with a
//! `Repr` that cannot hold its digits. `Repr` defaults to the smallest signed integer that holds
//! the digits; an unsigned `Repr`, such as `u64` for up to 19 digits, gives a type whose values are
//! never negative.
//!
//! ```
//! use numo::{
//!   Decimal,
//!   typenum::{U8, U10, U12},
//! };
//!
//! type Price = Decimal<U10, U8>; // 18 digits, stored in an `i64`
//! type Quantity = Decimal<U12, U8>; // 20 digits, stored in an `i128`
//!
//! let price: Price = "64250.5".parse()?;
//! let quantity: Quantity = "0.0015".parse()?;
//!
//! // The product type, `Decimal<U22, U16>`, is computed by the compiler; nothing is rounded.
//! let notional = price.exact_mul(&quantity);
//! assert_eq!(notional.to_string(), "96.37575");
//!
//! // Sums are checked against the decimal range, not only the storage range.
//! assert_eq!(Price::MAX.checked_add(&price), None);
//! # Ok::<(), numo::ParseError>(())
//! ```
//!
//! Every operation is exact: it returns the exact result or reports failure, and nothing rounds,
//! truncates, saturates or wraps unless asked to. The operators `+`, `-`, `+=` and `-=` between two
//! values of one type, and `Sum`, are exact too: where [`checked_add`](Decimal::checked_add) and
//! [`checked_sub`](Decimal::checked_sub) return `None`, for a result outside the range of the type,
//! they panic, in every build, and [`saturating_add`](Decimal::saturating_add) and
//! [`saturating_sub`](Decimal::saturating_sub) return the limit that the result passes. Rounding
//! is asked for by name: [`trunc`](Decimal::trunc), [`floor`](Decimal::floor) and
//! [`ceil`](Decimal::ceil) round to an integer in their own direction, [`to_f64`](Decimal::to_f64)
//! and [`to_f32`](Decimal::to_f32) round to the nearest float, and the other roundings take an
//! explicit [`RoundingMode`]: [`round_to`](Decimal::round_to) converts to fewer fraction digits,
//! [`quantize`](Decimal::quantize) rounds to a multiple of a step,
//! [`div_round`](Decimal::div_round) divides into any decimal type and
//! [`round_significant`](Decimal::round_significant) rounds to a number of significant digits,
//! while [`is_multiple_of`](Decimal::is_multiple_of) checks a value against a step without rounding
//! it. A value also gives its parts, such as [`fract`](Decimal::fract) and
//! [`is_integer`](Decimal::is_integer), and its digits, such as
//! [`significant_digits`](Decimal::significant_digits). Parsing accepts decimal and exponent
//! notation with `_` separators, including every form that `f64` parses, and rejects infinity, NaN,
//! a negative number for an unsigned storage and digits that do not fit; formatting writes the
//! shortest exact text, and engineering notation under `{:#e}`. [`dec!`] writes a value in the
//! source as a literal, which `parse` reads when the crate is compiled, so a literal that the type
//! does not hold fails to compile. See [`Decimal`] for the details.
//!
//! Every decimal type has the constants `INTEGRAL`, `FRACTION` and `DIGITS`, its digit counts, and
//! every type over an inline storage `SIGNED`, whether its storage is signed. Generic code reaches
//! the constants and methods through traits in two layers, the general one for every storage and
//! the const one for every inline storage. The general layer, [`FixedDecimal`], with the digit
//! counts, the queries, the arithmetic, the operators `+` and `-` on values, `Sum` and the
//! functions `zero`, `max_value` and `min_value`, [`SignedFixedDecimal`] and
//! [`UnsignedFixedDecimal`], for each sign, and [`DecimalOne`], with `one`, requires `Clone` but
//! not `Copy`; over an inline storage, its functions return the inherent constants `ZERO`, `MAX`,
//! `MIN` and `ONE`. The const layer, [`ConstFixedDecimal`] and [`ConstDecimalOne`], adds `Copy`,
//! the assignments `+=` and `-=` of [`DecimalAssign`] and these constants, which a generic
//! `const fn` can read.
//! [`ExactMul`], [`WidenTo`], [`ConvertTo`] and [`DivRound`] have the methods between decimal
//! types, and [`DecimalFloat`] the conversions with the floats. Code generic over the storage adds
//! the bound `Decimal<I, F, R>: FixedDecimal`. The trait methods are not `const`, so constant
//! contexts call the inherent `const fn`s.
//!
//! # The scale of a text
//!
//! A decimal's text depends only on its value, so `0.00100000` reads as `0.001` and writes back
//! as `0.001`. [`Scaled<D>`](Scaled) keeps the scale of the text beside the decimal, the number of
//! fraction digits that the text showed, for code that must write a text back as it came. It reads
//! the grammar of [`parse`](Decimal::parse), writes at least as many fraction digits as its scale,
//! and compares, orders and hashes by value only. Every decimal trait is implemented for it over
//! any decimal, so generic code takes a `Scaled` and a bare decimal alike: a sum takes the larger
//! scale, an exact product the sum of the scales, and a value rounded into another type or a
//! quotient the fraction digits of its target type. Code generic over the decimal `D` adds the
//! bound `Scaled<D>: FixedDecimal`.
//!
//! ```
//! use numo::{
//!   Decimal, FixedDecimal, Scaled,
//!   typenum::{U8, U10},
//! };
//!
//! type Price = Scaled<Decimal<U10, U8>>;
//!
//! let price: Price = "64250.50000".parse()?;
//! assert_eq!(price.to_string(), "64250.50000");
//! assert_eq!(price.scale(), 5);
//!
//! // The scale is presentation only, and a sum takes the larger one.
//! assert_eq!(price, "64250.5".parse()?);
//! let tick: Price = "0.10".parse()?;
//! assert_eq!(price.checked_add(&tick).unwrap().to_string(), "64250.60000");
//! # Ok::<(), numo::ParseError>(())
//! ```
//!
//! # Wide storage
//!
//! Up to 38 digits, `Repr` is a native integer. Beyond that, up to 307 digits, it is one of the
//! wide integers of this crate, aliases of [`Uint`] and [`Int`] that store 64-bit limbs, every 64
//! bits from 192 to 1024: the signed [`i192`], [`i256`], [`i320`], [`i384`], [`i448`], [`i512`],
//! [`i576`], [`i640`], [`i704`], [`i768`], [`i832`], [`i896`], [`i960`] and [`i1024`] hold 57, 76,
//! 96, 115, 134, 153, 173, 192, 211, 230, 250, 269, 288 and 307 digits, and the unsigned [`u192`],
//! [`u256`], [`u320`], [`u384`], [`u448`], [`u512`], [`u576`], [`u640`], [`u704`], [`u768`],
//! [`u832`], [`u896`], [`u960`] and [`u1024`] hold 57, 77, 96, 115, 134, 154, 173, 192, 211, 231,
//! 250, 269, 288 and 308. So any uint256 amount, which has at most 78 digits, fits a `u320`. The
//! 308th digit is available only with an explicit `u1024`, as in `Decimal<U308, U0, u1024>`; the
//! default storage stops at 307 digits, and so does the product of
//! [`exact_mul`](Decimal::exact_mul) but for two unsigned operands, which have a product of up to
//! 308 digits: the product of any two decimals of at most 512 bits has a type, and a product with
//! more digits fails to compile.
//!
//! A wide coefficient is built from its limbs, least significant first, and
//! [`from_repr`](Decimal::from_repr) returns `None` when it is out of range. Parsing decimal text
//! with an exponent gives the same value:
//!
//! ```
//! use numo::{
//!   Decimal,
//!   typenum::{U18, U60},
//!   u320,
//! };
//!
//! // Any uint256 amount of a token with 18 decimals.
//! type TokenAmount = Decimal<U60, U18, u320>;
//!
//! // The raw amount 2^64 + 5 as the four limbs of a uint256, with a fifth limb of zero.
//! let raw: [u64; 4] = [5, 1, 0, 0];
//! let [l0, l1, l2, l3] = raw;
//! let amount = TokenAmount::from_repr(u320::from_limbs([l0, l1, l2, l3, 0])).unwrap();
//! assert_eq!(amount.to_string(), "18.446744073709551621");
//! assert_eq!("18446744073709551621e-18".parse::<TokenAmount>()?, amount);
//! # Ok::<(), numo::ParseError>(())
//! ```
//!
//! With the `std` or the `alloc` feature, the storage of a decimal can also be a wide integer of
//! 192 to 1024 bits whose limbs are in a `Box`, an `Rc` or an `Arc`, and with the `triomphe`
//! feature in a `triomphe::Arc`: `Decimal<U60, U18, Uint<U320, Box<[u64; 5]>>>` has the size of a
//! pointer. Such a decimal has the general layer of the traits, the conversions, the formats, serde
//! and the generators, and no constants, no `const fn`s and no literal. It computes in its inline
//! storage, the wide integer of the same width and sign, and allocates only the values that it
//! returns: in a `Box`, an assignment and an operator with an owned operand store into the
//! allocation, and in a shared pointer every result is a new allocation. See
//! [Heap storages](Decimal#heap-storages).
//!
//! # Integers
//!
//! [`Uint<Bits, Repr>`](Uint) and [`Int<Bits, Repr>`](Int) are integers of `Bits` bits, unsigned
//! and in two's complement, stored in `Repr`, which holds at least `Bits` bits: a native integer,
//! `u8` to `u128` for `Uint` and `i8` to `i128` for `Int`, which holds the value itself, or an
//! array of limbs, least significant first, `[u64; N]`, `[u32; N]`, `[u16; N]`, `[u8; N]` or
//! `[u128; N]`. Zero bits hold only zero, in every storage. Without `Repr`, the storage is the
//! default that [`BitWidth`] gives for 0 to 65536 bits: the zero-sized `[u64; 0]` for zero bits,
//! the smallest native integer that holds 1 to 128 bits, and above 128 bits
//! [`Limbs<Bits>`](Limbs), `[u64; ceil(Bits / 64)]`, so `Uint<U7>` is `Uint<U7, u8>` and
//! `Uint<U200>` is `Uint<U200, [u64; 4]>`. `[u64; N]` is the storage of the wide aliases,
//! `[u32; N]` computes with native 64-bit intermediates, and `[u8; N]` has alignment 1 and holds
//! the little-endian bytes of the value on every target. `[u128; N]` has the layout of an array of
//! `u128`, for memory shared with code that stores 128-bit words. Its arithmetic works on the
//! 64-bit halves of each limb, as no wider native integer exists; its speed relative to `[u64; N]`
//! depends on the operation, the width and the target (formatting a value of a few limbs is several
//! times slower), so choose it for layout, not for speed. The module [`aliases`] names `u0` to
//! `u1024` and `i0` to `i1024`, but for the native widths 8, 16, 32, 64 and 128, in the default
//! storage: `[u64; 0]` for zero bits, so that [`u0`] and [`i0`] take no space, the smallest native
//! integer that holds 1 to 127 bits, such as [`u7`] for `Uint<U7, u8>`, and `[u64; ceil(N / 64)]`
//! for 129 to 1024 bits, such as [`u144`] for `Uint<U144, [u64; 3]>`. It also names `u2048`,
//! `u4096`, `i2048` and `i4096`, which fill their limbs. The non-zero integers have the aliases
//! `NonZeroUN` and `NonZeroIN` for the same widths, such as [`NonZeroU7`] for
//! `NonZeroUint<U7, NonZero<u8>>`, except zero bits, which hold no value that is not zero, and the
//! native widths, whose names `core::num` has, and [`FixedBits`] has the eighteen lowercase aliases
//! [`b0`] to [`b4096`], the native widths [`b8`] to [`b128`] included. Any other width or storage
//! is written out, such as `Uint<U8192>` or `Uint<U24, [u8; 3]>`, and a width that `typenum` has no
//! constant for is computed, as in `Uint<Sum<U1024, U476>>` for 1500 bits.
//! [`FitsBits`] relates a width to the storages that hold it, [`FillsRepr`] to the storages that it
//! fills, and [`Limbs<Bits, L>`](Limbs) names the array of limbs of type `L` that holds it.
//!
//! With the `std` or the `alloc` feature, the storage can also be an array of limbs in a `Box`,
//! `Box<[L; N]>`, such as `Uint<U4096, Box<[u64; 64]>>`, which keeps the value off the stack, or
//! shared and read-only in an `Rc` or, on a target with atomic pointers, an `Arc`; with the
//! `triomphe` feature, on such a target, in a `triomphe::Arc`. Such an integer is not `Copy`, and
//! has the traits of the general layer below but not the constants and the `const fn`s (see
//! [Heap storages](Uint#heap-storages) and [Working space](#working-space)).
//!
//! Each type has the constants `BITS`, `ZERO`, `MIN` and `MAX`, and `ONE` from one bit for `Uint`
//! and from two bits for `Int`. In a native integer, its `const fn` constructors are `new`, which
//! panics if the value does not fit in `Bits` bits, and `try_new`, which returns [`TryNewError`]
//! instead, and `value` returns the value; for `Int` over a native integer, `to_bits`, `from_bits`
//! and `try_from_bits` convert with the `Bits`-bit two's-complement pattern in the unsigned native
//! integer of the same size. In an array, they are `from_limbs`, for a width that
//! fills its limbs, `checked_from_limbs`, which checks that the limbs hold a value of `Bits` bits,
//! and `checked_from_limbs_slice` with its wrapping, overflowing, saturating and strict forms,
//! which read a slice of limbs of any length, and `to_limbs` and `as_limbs` return the limbs. Its
//! `const fn` queries are `is_zero` and `is_one`, and for `Int` also `is_negative` and
//! `is_positive`. Values compare, hash and format by their numeric value, alike in every storage.
//! Their text is that of the native integers at the width: `from_str_radix`, a `const fn` for the
//! radixes 2 to 36, and `FromStr` parse it with the native error, [`core::num::ParseIntError`],
//! [`n!`] writes an integer literal in decimal, `0x`, `0o` or `0b` with `_` separators in the
//! source, checked at compile time and typed by its context or `as Type`, `Display` writes
//! decimal, the radix formats `{:b}`, `{:o}`, `{:x}` and `{:X}` write a negative
//! `Int` in the two's complement of its `Bits` bits, and the exponent formats `{:e}` and `{:E}`
//! round half to even at a precision (see [Text](Uint#text)). Their bytes are the low `BYTES` bytes
//! of the storage, in two's complement for `Int`: `to_le_bytes`, `to_be_bytes` and `to_ne_bytes`
//! return an array whose length is part of its type, up to 8192 bits, which `checked_from_le_bytes`
//! and the other orders read back, and at a width of whole bytes, a [`WholeBytes`], `from_le_bytes`
//! and the others; slices of any length convert back in the checked, wrapping, overflowing,
//! saturating and strict forms, `copy_le_bytes_to` and `copy_be_bytes_to` write the bytes to a
//! buffer at any width, and at a width of whole bytes `swap_bytes`, `to_be`, `to_le`, `from_be` and
//! `from_le` convert the byte order as the native integers do, by value rather than by layout (see
//! [Bytes](Uint#bytes)).
//!
//! Each type also has the arithmetic of the native integers at its width, as `const fn`s:
//! addition, subtraction, multiplication, negation, division, remainder and exponentiation in the
//! `checked_*`, `wrapping_*`, `overflowing_*`, `saturating_*` and `strict_*` forms that the native
//! integers have, the Euclidean, rounded and exact division, the next multiple, the square root
//! and the root of any degree, the logarithms, the midpoint, the absolute difference, the greatest
//! common divisor, the least common multiple and its checked form, and (for `Uint` except at one
//! bit) the extended greatest common divisor,
//! `carrying_mul` and `carrying_mul_add`, the low and the high half of `self * rhs + carry + add`,
//! whose low half for `Int` is the `Uint` of the same width, the mixed addition and subtraction
//! with the integer of the same width and the other sign in the `checked_*`, `wrapping_*`,
//! `saturating_*`, `overflowing_*` and `strict_*` forms (`add_signed`, `sub_signed` and
//! `checked_signed_diff` for `Uint`, and `add_unsigned` and `sub_unsigned` for `Int`),
//! `carrying_add`, `borrowing_sub`, `is_multiple_of`, the next power of two, `inv_ring` (the
//! inverse modulo `2^Bits`),
//! Montgomery's product and square `mul_redc` and `square_redc` (with `checked_mul_redc` and
//! `checked_square_redc`) for `Uint`, the arithmetic modulo a modulus (`reduce_mod`, `add_mod`,
//! `sub_mod`, `neg_mod`, `mul_mod`, `pow_mod` and `inv_mod`, each with a `checked_*` form, with a
//! modulus counted by its magnitude) for `Uint` and `Int`, `abs` and its forms, `unsigned_abs`,
//! `signum`, `checked_isqrt`, and `carrying_add` and `borrowing_sub`, whose flag is an overflow of
//! the range, for `Int`, and the operators `+`, `-`, `*`, `/` and `%`, which panic or wrap on
//! overflow as the native integers do (see [Overflow](Uint#overflow)): `/` and `%` panic on a zero
//! divisor and on overflow in every build. Addition, subtraction, multiplication, exact division
//! and the shifts, and negation for `Int`, also have the `unchecked_*` form, as `const unsafe fn`s
//! whose caller guarantees that the `checked_*` method would return `Some`. `widening_mul`, for
//! every storage, returns the exact product of two integers of any widths and storages whose
//! widths sum to at most 65536 bits, in the integer of the sum of the widths, in its default
//! storage: the product of two `u256` is a `u512`. The bit operations of the native integers work
//! at the width too: the counts of ones and zeros, the highest and the lowest one, the bit
//! reversal, the rotations, the shifts in every form, the unbounded and the exact shifts, a bit
//! read and written by its index, bit fields extracted from the native integers (`extract_u8` to
//! `extract_i128`, bounded by [`FieldOf`]), and the casts between `Uint` and `Int` of the same
//! width, with
//! the operators `!`, `&`, `|`, `^`, `<<` and `>>`; a shift amount is bounded by `Bits`, and
//! `bitand`, `bitor`, `bitxor` and `not` do the bitwise operations as `const fn`s for constant
//! contexts.
//!
//! The integers convert between any widths and signs with the casts of the native integers, still
//! unstable: `checked_cast`, `wrapping_cast`, `saturating_cast`, `strict_cast` and the `unsafe`
//! `unchecked_cast` into a `Uint`, an `Int` or a native integer, the checked, strict and unchecked
//! ones also into a non-zero integer, `widen` into an integer of the same sign that is at least as
//! wide and `truncate`, with its checked and saturating forms, into one that is at most as wide,
//! the widths compared at compile time, and the checked, saturating and strict casts between
//! `Uint` and `Int` of the same width (see [Conversions](Uint#conversions)). With the native
//! integers, `From` converts into a numo integer whose width holds every value of the native
//! integer, and `TryFrom` converts a `usize` or an `isize` into any width and a numo integer into
//! each native integer, with the error of the native conversions, [`core::num::TryFromIntError`];
//! `bool` converts both ways. `PartialEq` and `PartialOrd` compare the integers with each native
//! integer, both ways, as integers, whatever the widths and the signs; a comparison of a native
//! integer with an expression whose type is inferred from it, such as `n == m.into()`, then needs
//! the type named. The integers convert to `f64` and `f32` as `as` converts the native integers,
//! to the nearest float, and by `From` where the float holds every value of the width. From a
//! float, `const fn`s truncate toward zero, checked, saturating or strict, as the unstable native
//! conversions do, round with a [`RoundingMode`], or take only an integer, with the error
//! [`FromFloatError`] (see [Floats](Uint#floats)).
//!
//! Generic code reaches the same items through traits, each with one implementation for every
//! storage of a kind and for the ten fixed-width native integers (`u8` to `u128` and `i8` to
//! `i128`; `usize` and `isize` are omitted because their bit width varies with the target), in two
//! layers. The general layer, [`FixedInteger`], with `BITS`, `SIGNED`, `is_zero`, `is_one`, the
//! operators, the text and the functions `zero`, `min_value`, `max_value` and `from_str_radix`,
//! and [`IntegerOne`], with `one`, requires `Clone` but not `Copy`, and needs of the storage only
//! its storage trait and `Clone`: its functions `zero`, `min_value`, `max_value` and `one` compute
//! the values of the inherent constants `ZERO`, `MIN`, `MAX` and `ONE`. [`IntegerAssign`] adds the
//! compound assignments, for a storage that holds the value in place. The const layer,
//! [`ConstFixedInteger`] and [`ConstIntegerOne`], adds `Copy` and these constants, which a generic
//! `const fn` can read.
//! [`UnsignedFixedInteger`] and [`SignedFixedInteger`] have the methods of each sign, the families
//! [`OverflowingOps`], [`CheckedOps`], [`WrappingOps`], [`SaturatingOps`], [`StrictOps`] and
//! [`UncheckedOps`] the arithmetic, [`IntegerMath`], [`ExtendedGcd`], [`UnsignedMath`] and
//! [`SignedMath`] the functions without an overflow prefix, [`ModularOps`] the arithmetic modulo a
//! modulus, [`IntegerBits`], [`UnsignedBits`] and [`SignedBits`] the
//! bit operations, [`IntegerBytes`], [`ByteArray`], [`FromByteArray`] and [`IntegerByteOrder`] the
//! bytes, [`CheckedCastFrom`], [`BoundedCastFrom`], [`WidenFrom`] and [`TruncateFrom`], which the
//! target implements, the casts, also those with the native integers and the non-zero integers,
//! [`IntegerFloat`] the conversions with the floats, and [`NativeInteger`], [`ArrayInteger`] and
//! [`FromLimbs`] the construction of each kind. The bound `B: BitWidth` gives `Uint<B>` and
//! `Int<B>` [`FixedInteger`], [`IntegerAssign`] and [`ConstFixedInteger`], the sign traits, the
//! families, the math traits ([`ExtendedGcd`] for `Int<B>` at every width and for `Uint<B>` except
//! at one bit), [`ModularOps`], the bit traits, [`IntegerBytes`], the casts and [`IntegerFloat`];
//! [`IntegerOne`] and [`ConstIntegerOne`] with a width that holds one; and [`IntegerByteOrder`]
//! with `B: WholeBytes`. On `u8` to `u128` and `i8` to `i128`, a value receiver
//! (`x.checked_add(1)`) continues to call the standard library's inherent method; with a trait
//! imported, a reference
//! receiver (`r: &u8`) resolves to the `&self` trait method first (`(*r).checked_add(1)` or
//! destructuring `|&x|` calls the inherent method, and a qualified path disambiguates when
//! `num-traits` or `num-integer` is also in scope; see
//! [Method resolution on native integers](FixedInteger#method-resolution-on-native-integers)). The
//! trait methods are not `const`, so constant contexts call the inherent `const fn`s, which a
//! concrete type reaches without importing a trait.
//!
//! ```
//! use numo::{
//!   BitWidth, CheckedCastFrom, CheckedOps, FixedInteger, Int, RoundingMode, Uint, i7, i256, n,
//!   typenum::{U7, U24, U200},
//!   u7,
//! };
//!
//! // A width that fills its limbs takes any bit pattern: -1 has every bit set.
//! let minus_one = i256::from_limbs([u64::MAX; 4]);
//! assert!(minus_one.is_negative() && i256::MIN < minus_one);
//!
//! // Another width checks the limbs, which a slice of any length also holds.
//! type U200x4 = Uint<U200, [u64; 4]>;
//! assert_eq!(U200x4::MAX.to_limbs(), [u64::MAX, u64::MAX, u64::MAX, 0xff]);
//! assert_eq!(U200x4::checked_from_limbs([0, 0, 0, 0x100]), None);
//! assert_eq!(U200x4::saturating_from_limbs_slice(&[u64::MAX; 5]), U200x4::MAX);
//! assert_eq!(Int::<U7, [u64; 1]>::MIN.to_string(), "-64");
//!
//! // Three bytes, least significant first, hold the same value as one 64-bit limb.
//! let bytes = Uint::<U24, [u8; 3]>::from_limbs([1, 2, 3]);
//! let word = Uint::<U24, [u64; 1]>::checked_from_limbs([0x03_02_01]).unwrap();
//! assert_eq!(bytes.to_string(), word.to_string());
//!
//! // 7 bits in the default storage, a `u8`, which the alias `u7` names, and 200 bits in four
//! // 64-bit limbs.
//! const SMALL: u7 = u7::new(100);
//! assert_eq!(SMALL.value(), 100);
//! assert!(Uint::<U7>::try_new(128).is_err());
//! assert_eq!(Uint::<U200>::MAX, U200x4::MAX);
//!
//! // The arithmetic of 7 bits, which wraps at 128.
//! assert_eq!(SMALL + u7::new(27), u7::MAX);
//! assert_eq!(SMALL.checked_add(&u7::new(28)), None);
//! assert_eq!(SMALL.wrapping_add(&u7::new(28)), u7::ZERO);
//! assert_eq!(SMALL / u7::new(7), u7::new(14));
//! assert_eq!(SMALL.checked_rem(&u7::ZERO), None);
//! assert_eq!(SMALL.checked_add_signed(&i7::new(-3)), Some(u7::new(97)));
//! assert_eq!(SMALL.isqrt(), u7::new(10));
//! assert_eq!(SMALL.gcd(&u7::new(42)), u7::new(2));
//!
//! // The bits of 7 bits: 100 is `0b110_0100`.
//! assert_eq!(SMALL.count_ones(), 3);
//! assert_eq!(SMALL << 1u32, u7::new(72));
//! assert_eq!(SMALL.checked_shl(7), None);
//! assert_eq!(u7::extract_u16(0x0640, 4), SMALL);
//! assert_eq!(i7::new(-5).to_bits(), 0x7b);
//! assert_eq!(i7::from_bits(0x7b), i7::new(-5));
//!
//! // The text of 7 bits, in which 128 overflows.
//! assert_eq!(format!("{SMALL:#b} {SMALL:x} {SMALL:e}"), "0b1100100 64 1e2");
//! assert_eq!(u7::from_str_radix("64", 16), Ok(SMALL));
//! assert_eq!(n!(0x64 as u7), SMALL);
//! assert_eq!(SMALL.checked_add(&n!(27)), Some(u7::MAX));
//! assert!("128".parse::<u7>().is_err());
//!
//! // The bytes of 7 bits, and of 24, a whole number of bytes, in reverse order.
//! assert_eq!(SMALL.to_le_bytes(), [100]);
//! assert_eq!(Uint::<U24>::new(0x01_0203).swap_bytes(), Uint::<U24>::new(0x03_0201));
//!
//! // The casts of 7 bits, the conversions with the native integers and the comparisons with them.
//! assert_eq!(SMALL.widen::<u64>(), 100);
//! assert_eq!(SMALL.checked_cast::<Int<U7>>(), None);
//! assert_eq!(u7::checked_cast_from(200u64), None);
//! assert_eq!(u64::try_from(SMALL), Ok(100));
//! assert!(SMALL < 128u8 && 300u16 > SMALL && SMALL == 100);
//!
//! // The conversions of 7 bits with the floats.
//! assert_eq!(SMALL.to_f64(), 100.0);
//! assert_eq!(u7::round_from_f64(99.5, RoundingMode::HalfEven), Ok(SMALL));
//! assert_eq!(u7::checked_from_f32(128.5), None);
//!
//! // Generic code over the width alone.
//! fn zero_values<B: BitWidth>(values: &[Int<B>]) -> usize {
//!   values.iter().filter(|value| value.is_zero()).count()
//! }
//! assert_eq!(zero_values(&[Int::<U7>::ZERO, Int::<U7>::MIN]), 1);
//! assert_eq!(zero_values(&[Int::<U200>::ZERO; 3]), 3);
//!
//! fn total<B: BitWidth>(values: &[Uint<B>]) -> Option<Uint<B>> {
//!   values.iter().try_fold(Uint::<B>::ZERO, |sum, value| sum.checked_add(value))
//! }
//! assert_eq!(total(&[u7::new(100), u7::new(27)]), Some(u7::MAX));
//! assert_eq!(total(&[Uint::<U200>::MAX, Uint::<U200>::MAX]), None);
//! ```
//!
//! [`NonZeroUint<Bits, Repr>`](NonZeroUint) and [`NonZeroInt<Bits, Repr>`](NonZeroInt) are the
//! integers of `Bits` bits that are not zero, as the native `NonZero` integers are at the native
//! widths. `Repr` is the storage of a value that is not zero, the [`NonZero`](UintRepr::NonZero)
//! of a storage of the integer: the native `NonZero` of a native storage, such as
//! `core::num::NonZero<u8>`, whose niche gives `Option` the size of the integer, or the array
//! itself. Without `Repr`, the storage is that of the default storage, so `NonZeroUint<U7>` holds a
//! `NonZero<u8>`, and [`NonZeroOf<T>`](NonZeroOf) names the non-zero integer of the integer `T`, as
//! in `NonZeroOf<u7>` or `NonZeroOf<u8>` (`core::num::NonZero<u8>`). In each storage, `new` makes a
//! value of the integer of the same width and
//! storage, returning `None` for zero, `new_unchecked`, a `const unsafe fn`, leaves that check to
//! the caller, and `get` returns it; `from_str_radix` and `FromStr` parse a value as the integer
//! does, with the error of the kind `Zero` for zero, as the native `NonZero` integers do, [`n!`]
//! writes a non-zero literal at compile time (rejecting zero), the
//! formats write what the integer writes, and at a width of whole bytes the byte order is that of
//! the integer. The non-zero integers have the methods of the native `NonZero` integers at the
//! width as `const fn`s, such as `checked_mul`, `ilog2` and `cast_signed`, the division and the
//! remainder of a [`Uint`] by a [`NonZeroUint`], which cannot panic, `|`, and the negation of a
//! [`NonZeroInt`]. They convert as the native `NonZero` integers do: `TryFrom` converts the integer
//! of the same width and storage into a non-zero integer, with the error of the kind `Zero` for
//! zero, and the conversions with the native `NonZero` integers go by the directions of the
//! integers with the native integers. The casts take them as sources, into any integer, and as
//! targets of the casts that check, which return `None` for zero, and of `widen` from a non-zero
//! integer (see [Conversions](NonZeroUint#conversions)). Generic code reaches them, and
//! [`core::num::NonZero`] of `u8` to `u128` and `i8` to `i128`, through traits in two layers, as
//! for the integers: [`FixedNonZero`], [`UnsignedNonZero`], [`SignedNonZero`] and
//! [`NonZeroLimits`], which every storage and native `NonZero` implements, and
//! [`ConstNonZeroLimits`], with the constants `MIN` and `MAX`; [`IntegerNonZero`] relates an
//! integer (`Uint`, `Int`, or `u8` to `u128` and `i8` to `i128`) to its non-zero integer, and
//! [`IntegerByteOrder`] gives `NonZeroUint` and `NonZeroInt` the byte order, as it gives the
//! integers.
//!
//! ```
//! use numo::{NonZeroOf, NonZeroUint, n, typenum::U7, u7};
//!
//! let parts = NonZeroUint::<U7>::new(u7::new(4)).unwrap();
//! const PARTS: NonZeroUint<U7> = n!(4);
//! assert_eq!(PARTS, parts);
//! assert_eq!(u7::new(100) / parts, u7::new(25));
//! assert_eq!(parts.checked_mul(&parts).map(|square| square.get()), Some(u7::new(16)));
//! assert_eq!(NonZeroOf::<u7>::new(u7::ZERO), None);
//! assert_eq!(size_of::<Option<NonZeroOf<u7>>>(), 1);
//!
//! // The conversions and the casts, into and from a non-zero integer.
//! assert_eq!(NonZeroOf::<u7>::try_from(u7::new(4)), Ok(parts));
//! assert_eq!(u7::ZERO.checked_cast::<NonZeroOf<u7>>(), None);
//! assert_eq!(parts.widen::<u64>(), 4);
//! ```
//!
//! [`Wrapping<T>`](Wrapping) and [`Saturating<T>`](Saturating) fix an overflow policy in the type,
//! with `#[repr(transparent)]` and a public field (`pub T`) matching [`core::num::Wrapping`] and
//! [`core::num::Saturating`]. Over [`Uint`] and [`Int`] for every storage, their operators and
//! `Sum`/`Product` folds wrap or saturate in every build regardless of `overflow-checks` (compound
//! assignments accept both wrappers and bare integers, as in `w += x`, and preserve the heap
//! allocation and working-space contracts on `Box` and shared pointers); for the native integers,
//! `core::num`'s wrappers provide the operators. Beyond `core::num`, they implement `From` both
//! ways with `Uint` and `Int`, `Borrow`/`BorrowMut`/`AsRef`/`AsMut`, `FromStr`, `LowerExp` and
//! `UpperExp` (`Debug` writes `T` directly), [`n!`] literals, zero-copy `const fn` views over
//! references, slices and arrays (`from_ref`, `from_mut`, `from_slice`, `from_slice_mut`,
//! `from_array_ref`, `from_array_mut`, `as_inner_slice`, `as_inner_slice_mut`, `as_inner_array`,
//! `as_inner_array_mut`) and `std`/`alloc` in-place conversions of `Vec`, `Box<[T]>`, `Rc<[T]>`
//! and `Arc<[T]>` (`from_vec`, `into_inner_vec`, `from_boxed_slice`, `into_inner_boxed_slice`,
//! `from_rc_slice`, `into_inner_rc_slice`, `from_arc_slice`, `into_inner_arc_slice`), and
//! transparent `Serialize` and `Deserialize` under `serde`.
//!
//! ```
//! use numo::{Saturating, Wrapping, i7, n, u7};
//!
//! let mut w: Wrapping<u7> = n!(127);
//! w += u7::ONE;
//! assert_eq!(w, Wrapping(u7::ZERO));
//! assert_eq!(-Wrapping(u7::ONE), Wrapping(u7::MAX));
//! assert_eq!(Saturating(i7::MIN) / Saturating(i7::new(-1)), Saturating(i7::MAX));
//!
//! let mut values = [u7::new(120), u7::MAX];
//! for item in Wrapping::from_slice_mut(&mut values) {
//!   *item += u7::new(10);
//! }
//! assert_eq!(values, [u7::new(2), u7::new(9)]);
//! ```
//!
//! [`FixedBits<Bits, Repr>`](FixedBits) is a fixed-width array of `Bits` bits with
//! `#[repr(transparent)]` over [`Uint<Bits, Repr>`](Uint) and no numeric arithmetic: for hashes,
//! keys, masks, digests and bit vectors over any inline or heap storage of `Uint` (with the
//! eighteen lowercase aliases [`b0`] to [`b4096`], distinct from `typenum`'s uppercase type-level
//! bits [`typenum::B0`] and [`typenum::B1`]). Its `const fn` bridge (`from_uint`, `as_uint`,
//! `as_uint_mut`), `into_uint`, `From`, `Borrow`/`BorrowMut`/`AsRef`/`AsMut`, and the same
//! zero-copy reference, slice, array, `Vec` and heap-slice views as `Wrapping` and `Saturating`
//! cross with `Uint` without cloning or allocating, `Ord` compares in big-endian byte order and
//! `Hash` matches `Uint`, `!`, `&`, `|` and `^` work at `Bits` bits, and `<<` and `>>` by `u32`
//! shift bits out and zeros in, producing `ZERO` for any shift of `Bits` or more without
//! overflowing. It provides bit queries, rotations, `reverse_bits`, byte arrays, slices and
//! `swap_bytes`, [`n!`] literals, fixed-width hexadecimal text (`0x` plus `2 * BYTES` digits on
//! `Display` and `Debug`, raw digits on `LowerHex` and `UpperHex`, all honouring width, fill and
//! alignment, parsed by `FromStr` with [`ParseBitsError`]), and under `serde` that same
//! fixed-width `0x` string in every format alongside `serde::{fixed_hex, be_bytes, le_bytes}`.
//!
//! ```
//! use numo::{FixedBits, ParseBitsError, Uint, b32, b256, n, typenum::U12};
//!
//! const MASK: b256 = n!(0xff);
//! assert_eq!((MASK >> 8u32), b256::ZERO);
//! assert_eq!(FixedBits::from_ref(&Uint::<U12>::MAX).to_string(), "0x0fff");
//!
//! let word: b32 = "0xdeadbeef".parse()?;
//! assert_eq!(word.swap_bytes().to_string(), "0xefbeadde");
//! assert_eq!(format!("{word:_>12}"), "__0xdeadbeef");
//! assert_eq!("0x1000".parse::<FixedBits<U12>>(), Err(ParseBitsError::Overflow));
//! # Ok::<(), ParseBitsError>(())
//! ```
//!
//! [`FixedBytes<Bits, Repr>`](FixedBytes) models big-endian wire-ordered binary data of arbitrary
//! bit width `Bits` (`0..=65536` with the optimal default storage from [`ByteWidth`], plus
//! byte-count aliases [`FixedBytesN<N>`](FixedBytesN) and [`FixedBytesArray<N>`](FixedBytesArray)
//! via [`ByteCount`] and uppercase aliases [`B8`] through [`B2048`], omitting `B0` and `B1` so
//! `typenum::B0` and `typenum::B1` never collide), and [`FixedHash<Bits, Repr>`](FixedHash) wraps
//! it with `#[repr(transparent)]` for strongly typed digests, addresses, keys, signatures, and
//! Kademlia DHT identifiers (with aliases [`H1`] through [`H2048`], [`HashBytes<N>`](HashBytes),
//! [`HashBytesArray<N>`](HashBytesArray), and curated domain aliases in [`web3`]). Native
//! registers (`u8` to `u128`) back `1..=128` bits, MSB-first `[u64; Bits / 64]` backs 64-bit
//! multiples above 128 bits, and wire-order `[u8; ceil(Bits / 8)]` (`align = 1`, zero padding)
//! backs non-64-bit multiples up to 8192 bits, with selectable native, array, and heap (`Box`,
//! `Rc`, `Arc`, `triomphe::Arc`) storages. Bitwise operators, logical shifts, concatenation,
//! splitting, zero-padding, constant-time equality (`ct_eq`), `into_option`, Kademlia
//! `xor_distance` and `common_prefix_len`, lossless `0x` fixed-width hex formatting, explicit
//! zero-allocation abbreviated formatting ([`Abbr`]), strict `FromStr` parsing
//! ([`ParseBytesError`]), `const fn try_from_hex_str` / `from_hex_str`, compile-time [`b!`] and
//! [`h!`] literals, exact-length slice conversion ([`TryFromSliceError`]), explicit big-endian
//! conversions with [`Uint`] and [`FixedBits`], and `Deref`/`DerefMut` on filled `[u8; N]`
//! storages ([`FillsBytes`]) all keep unused bits above `Bits` canonically zero.
//!
//! # Working space
//!
//! Wide-integer multiplication, division, remainder, exponentiation, greatest common divisor,
//! least common multiple, extended greatest common divisor, `inv_ring`, the Montgomery products
//! (`mul_redc`, `square_redc`, and their checked forms), and the arithmetic modulo a modulus of
//! [`ModularOps`] allocate working space
//! ("scratch" and "working space" refer to the same temporary buffers) on the heap when a closed
//! byte bound exceeds [`WORK_STACK`], `std` or `alloc` is enabled, and either the call is on a
//! heap storage (`Box`, `Rc`, `Arc`, or `triomphe::Arc`) or the `small-stack` feature is enabled
//! for an operator, trait, or non-`const` `widening_mul` call on an inline array storage `[L; N]`.
//! At most one temporary block is allocated per call and freed before returning (including on
//! `None`, before `lcm`'s overflow panic, or on unwinding), while short operands whose need fits
//! in a local stack buffer of at most 1024 bytes (capped at `WORK_STACK`) allocate nothing. An
//! allocation failure ends as an allocation of the standard collections does: the program aborts
//! where it links the standard library, and panics where it does not.
//!
//! Without `std` or `alloc` (including with `triomphe` alone), and for inherent `const fn`s, native
//! integers, and decimals, working space stays on the stack; above the stack budget (`WORK_STACK`,
//! or the target default under `"0"` and `"max"`), stack-only products, `overflowing_pow`,
//! `inv_ring`, `mul_redc`, and `square_redc` fall back to plain low-stack basecase algorithms.
//!
//! [`WORK_STACK`] defaults to `1024` bytes (1 KiB) on `target_os = "none"` and
//! `target_os = "espidf"`, and `65_536` bytes (64 KiB) elsewhere, and can be overridden at build
//! time via `--cfg numo_work_stack="..."` with `"0"`, `"256"`, `"512"`, `"1k"`, `"2k"`, `"4k"`,
//! `"8k"`, `"16k"`, `"32k"`, `"64k"`, `"128k"`, `"256k"`, or `"max"` (`usize::MAX`) in `RUSTFLAGS`
//! or `.cargo/config.toml`:
//!
//! ```toml
//! [target.thumbv7em-none-eabihf]
//! rustflags = ["--cfg", 'numo_work_stack="2k"']
//! ```
//!
//! Because `rustc` does not reject an unknown cfg value in `RUSTFLAGS`, an application can assert
//! the expected byte limit with `const _: () = assert!(numo::WORK_STACK == 2048);`. Setting
//! `numo_work_stack` in `RUSTFLAGS` follows the same convention as `getrandom`'s backend cfg
//! (including if `rustc` begins checking `--cfg` arguments in other crates of a build).
//!
//! Enabling `small-stack` obeys Cargo feature unification across the build graph: if any crate
//! turns `small-stack` on with `std` or `alloc`, trait, operator, and non-`const` `widening_mul`
//! calls on **every** crate's inline array integers above `WORK_STACK` place working space on the
//! heap. Libraries should leave `small-stack` off and let the binary choose it; code that must
//! never allocate can call the inherent `const fn` methods or set `numo_work_stack = "max"`. Under
//! either target default, integers of at most 256 bits and all decimals never allocate working
//! space.
//!
//! Results are still returned by value and cross the stack, and [`Uint::isqrt`], roots,
//! logarithms, and text formatting compute on the stack, so a heap storage does not bound total
//! stack frame size by `WORK_STACK` alone. Maximum working-space array bounds (where `N` is the
//! storage's limb count) and default spill widths for 64-bit limbs are:
//!
//! | Operation | Working space (at most) | Results | Heap spill (64 KiB) | Heap spill (1 KiB) |
//! |---|---|---|---|---|
//! | `*`, `overflowing_mul` | 4 arrays (plain fallback: 0) | 1 | never (up to 65536 bits) | above 2048 bits |
//! | `carrying_mul`, `carrying_mul_add`, non-`const` `widening_mul` | 3 arrays (plain fallback: 0) | 2 | never (up to 65536 bits) | above 2688 bits |
//! | `pow`, `overflowing_pow`, `checked_pow` | 7 arrays (plain fallback: 4) | 1 | never (up to 65536 bits) | from 2048 bits |
//! | `/`, `%`, checked/Euclidean/rounded divisions, `reduce_mod`, `is_multiple_of` | 3 arrays (4 from 128 limbs) | 1–2 | never (up to 65536 bits) | above 2688 bits |
//! | `gcd`, `lcm`, `checked_lcm` | 4 arrays (5 from 128 limbs, 6 from 658; 0 up to 128 bits) | 1 | never (up to 65536 bits) | above 2048 bits |
//! | `extended_gcd` | 5 arrays (6 from 32 limbs, 9 from 566; 0 up to 128 bits) | 3 | above 58240 bits | above 1600 bits |
//! | `inv_ring` | 5 arrays (1 below 41 limbs; 0 up to 1 limb; plain fallback: 1) | 1 | never (up to 65536 bits) | above 2560 bits |
//! | `mul_redc`, `checked_mul_redc` | 5 arrays (0 below 32 limbs; plain fallback: 0) | 1 | never (up to 65536 bits) | above 1984 bits |
//! | `square_redc`, `checked_square_redc` | 5 arrays (2 below 43 limbs; plain fallback: 2) | 1 | never (up to 65536 bits) | above 2688 bits |
//! | `neg_mod`, `checked_neg_mod` | 3 arrays (4 from 128 limbs; 0 below 2 limbs) | 1 | never (up to 65536 bits) | above 2688 bits |
//! | `add_mod`, `sub_mod` (and checked forms) | 4 arrays (5 from 128 limbs; 0 below 2 limbs) | 1 | never (up to 65536 bits) | above 2048 bits |
//! | `mul_mod`, `checked_mul_mod` | 4 arrays (5 from 32 limbs, 7 from 64; 2 at 1 limb) | 1 | never (up to 65536 bits) | above 1984 bits |
//! | `inv_mod`, `checked_inv_mod` | 6 arrays (7 from 32 limbs, 10 from 566; 0 up to 128 bits) | 1 | above 52416 bits | above 1344 bits |
//! | `pow_mod`, `checked_pow_mod` | `K + 10` arrays (`K` in `1..=64` by budget; 0 at 0 limbs) | 1 | above 7040 bits | above 256 bits |
//!
//! The arithmetic modulo a modulus takes the same working space on `Int` as on `Uint`, except that
//! `mul_mod` of `Int` at one limb takes none.
//!
//! # `typenum`
//!
//! The crate re-exports [`typenum`], so no direct dependency is needed. Digit counts are written
//! as its constants, such as `typenum::U8`, or as `typenum::U<8>`. The constants are not
//! re-exported at the crate root, which keeps the root namespace to this crate's own items.
//!
//! # `no_std`
//!
//! The crate is `no_std` without the `std` feature, which is a default feature. The `std` and the
//! `alloc` features are independent: either one gives the heap storages and the forms that return
//! a `Vec` or a `String`, such as `to_str_radix` and `to_radix_be`, and `alloc` gives them to a
//! `no_std` build, through the `alloc` crate. Without `std` or `alloc`, nothing allocates working
//! space on the heap; the crate allocates only in the heap storages, in heap working space above
//! [`WORK_STACK`], in those forms, and in the boxed iterator that the `quickcheck` feature returns
//! from shrinking, as the `quickcheck` trait requires, so with no feature it never allocates.
//!
//! # `serde`
//!
//! The `serde` feature implements `Serialize` and `Deserialize` for [`Decimal`], [`Scaled`],
//! [`RoundingMode`], the integers [`Uint`], [`Int`], [`NonZeroUint`] and [`NonZeroInt`], their
//! [`Wrapping`] and [`Saturating`] wrappers, and [`FixedBits`]. The
//! impls are written against `serde_core`, whose traits `serde` re-exports from version 1.0.220 on,
//! so they need a build whose `serde` is 1.0.220 or later; an older `serde` defines traits of its
//! own. The feature enables `serde_core` without its default features and nothing else, so it turns
//! on no feature in any other crate of a build, and it needs no allocation in numo.
//!
//! A decimal is written as a string, the text that `Display` writes, and read from a string in the
//! syntax of [`parse`](Decimal::parse), in every format, human-readable or binary. Reading
//! rejects a number, so a decimal never passes through a binary floating-point value, which would
//! change `16.7` to the nearest `f64`. Nor is the coefficient written alone: it depends on the
//! number of fraction digits, and read back into a type with another number it would be off by a
//! power of ten. A `Scaled` is written as its text with its scale and read with the scale of the
//! text, in the same way. A rounding mode is written as its lowercase name, such as `"halfeven"`,
//! and read from a name of any case, with the words of a half mode, and `up` and `05` of `up05`,
//! optionally separated.
//!
//! An integer is written in a form that depends only on its width, its sign and its value, in every
//! format and every storage: up to 128 bits as a number, through the method of the smallest native
//! integer of its sign that holds the width, and above 128 bits as its decimal text. In a
//! human-readable format, a value of up to 64 or of more than 128 bits reads from any integer that
//! the format gives and from a decimal string, and one of 65 to 128 bits from a 128-bit integer, as
//! `u128` reads; in other formats each class reads through its own method. A non-zero integer is
//! written and read as its integer, and zero does not read. [`FixedBits`] is written and read as
//! its fixed-width `0x` hexadecimal string (`0x` followed by `2 * BYTES` digits) in every format,
//! human-readable or binary, and is also accepted by `numo::serde::{fixed_hex, be_bytes,
//! le_bytes}`. The forms, the formats and the limits are in [`serde`](Uint#serde).
//!
//! No error that numo builds names the rejected input. When it reads a decimal or a `Scaled`, every
//! input but a string, such as a number, gets the fixed message
//! `expected a decimal value as a string`, when it reads an integer, every input but an integer
//! or a decimal string gets `expected an integer`, and when it reads a [`FixedBits`], every input
//! but a string gets `expected a hexadecimal string`; the fixed message also replaces an error that
//! the format builds from numo's description of the expected input. An error that a format builds
//! without that description, such as ciborium's type errors, passes through as the format wrote it,
//! and so does every other error of the format, such as the end of the input, an I/O error or a
//! missing field. A string that does not parse as a decimal reports its [`ParseError`], an
//! integer that does not fit reports std's error, and a [`FixedBits`] string that fails the
//! fixed-width hexadecimal grammar reports the prefix, length, digit or overflow error. This covers
//! numbers and bit arrays only: reading a rounding mode reports the rejected name and the accepted
//! ones.
//!
//! # `arbitrary`, `proptest` and `quickcheck`
//!
//! The `arbitrary`, `proptest` and `quickcheck` features implement the `Arbitrary` trait of each
//! crate for [`Decimal`] and [`RoundingMode`], for fuzzing and property tests. All three draw a
//! decimal the same way. With probability 1/8 it is an edge value: zero, one unit in the last
//! place, one when `Integral` is nonzero, `MAX`, or a coefficient of `10^k`, `10^k - 1`, `5 * 10^k`
//! or `15 * 10^k` for a uniform `k`, the last two being rounding ties. Otherwise the number of
//! digits of its coefficient is uniform between one and `Integral + Fraction`, and the coefficient
//! is uniform among the numbers with that many digits, so small amounts, values with few fraction
//! digits and values of full width are all common. With probability 1/4, a uniform number of its
//! trailing digits, fewer than all of them, is then zero, which makes values on a coarser step,
//! such as `64250.50`, frequent. A signed storage gives a nonzero value either sign with equal
//! probability.
//!
//! The `arbitrary` feature reads each choice through `Unstructured::int_in_range`: one byte, or two
//! for a choice among more than 256 values, which only a type of more than 256 digits makes. It
//! maps the bytes to a choice by their remainder, which makes the choices only nearly uniform. As
//! for `arbitrary` itself, which bytes give which value is not stable and may change in any
//! release.
//!
//! ```
//! # #[cfg(feature = "arbitrary")]
//! # {
//! use arbitrary::{Arbitrary, Unstructured};
//! use numo::{
//!   Decimal,
//!   typenum::{U8, U10},
//! };
//!
//! type Price = Decimal<U10, U8>;
//!
//! // Bytes from a fuzzer.
//! let bytes = [3, 17, 4, 2, 9, 9, 1, 3, 5, 8, 0, 6];
//! let price = Price::arbitrary(&mut Unstructured::new(&bytes)).unwrap();
//! assert_eq!(price.to_string().parse(), Ok(price));
//! # }
//! ```
//!
//! The `proptest` and `quickcheck` features shrink a failing decimal by decimal truncation: they
//! try zero, then the magnitude of a negative value, then the value truncated toward zero to its
//! first digit, its first two digits, and so on, and continue from the first candidate that fails.
//! They stop at a failing value none of whose candidates fail, which is not necessarily the
//! smallest failing value. A rounding mode shrinks toward [`RoundingMode::Down`], which truncates.
//! The `proptest` feature enables the `std` feature of `proptest` and adds the module
//! `numo::proptest`, with the strategy and value tree of a decimal.
//!
//! ```
//! # #[cfg(feature = "proptest")]
//! # {
//! use numo::{
//!   Decimal, RoundingMode,
//!   typenum::{U8, U10},
//! };
//! use proptest::prelude::*;
//!
//! type Price = Decimal<U10, U8>;
//!
//! proptest!(|(price in any::<Price>(), mode in any::<RoundingMode>())| {
//!   let tick: Price = "0.01".parse().unwrap();
//!   if let Ok(rounded) = price.quantize(&tick, mode) {
//!     prop_assert!(rounded.is_multiple_of(&tick));
//!   }
//! });
//! # }
//! ```
//!
//! The `quickcheck` feature boxes the iterator that shrinking returns, as the `quickcheck` trait
//! requires.
//!
//! ```
//! # #[cfg(feature = "quickcheck")]
//! # {
//! use numo::{
//!   Decimal,
//!   typenum::{U8, U10},
//! };
//! use quickcheck::QuickCheck;
//!
//! type Price = Decimal<U10, U8>;
//!
//! fn cancels(price: Price) -> bool {
//!   price.checked_add(&-price) == Some(Price::ZERO)
//! }
//!
//! QuickCheck::new().quickcheck(cancels as fn(Price) -> bool);
//! # }
//! ```
//!
//! The three frameworks use `std`, so these features need a target that has it, and none of them
//! turns on the `std` or the `alloc` feature of this crate.
#![cfg_attr(not(feature = "std"), no_std)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(docsrs, allow(unused_attributes))]
#![deny(missing_docs)]

// `std` names the standard library with the `std` feature, and the `alloc` crate in a `no_std`
// build with the `alloc` feature, so that heap code spells its paths through `std` in every build
// that has a heap. A unit-test build always has the standard library, which the tests use.
#[cfg(all(not(feature = "std"), not(test), feature = "alloc"))]
extern crate alloc as std;

#[cfg(any(feature = "std", test))]
extern crate std;

#[cfg(test)]
mod bigint;

pub use typenum;

pub use aliases::*;
pub use bytes::{
  ByteCount, ByteWidth, ByteWidthOf, BytesRepr, BytesReprMut, ConstFixedByteSeq, FillsBytes,
  FitsBytes, FixedByteSeq, FixedBytes, FixedBytesArray, FixedBytesN, InlineBytesRepr,
  ParseBytesError, TryFromSliceError,
};
pub use decimal::{
  ConstDecimalOne, ConstFixedDecimal, ConvertError, ConvertTo, Decimal, DecimalAssign,
  DecimalFloat, DecimalOne, DivRound, DivideError, ExactMul, FixedDecimal, ParseError,
  ParseErrorKind, QuantizeError, Scaled, SignedFixedDecimal, UnsignedFixedDecimal, WidenTo,
};
pub use hash::{Abbr, FixedHash, HashBytes, HashBytesArray};
pub use integer::{
  ArrayInteger, BoundedCastFrom, ByteArray, CheckedCastFrom, CheckedOps, ConstFixedInteger,
  ConstIntegerOne, ConstNonZeroLimits, ExtendedGcd, FieldOf, FixedBits, FixedInteger, FixedNonZero,
  FromByteArray, FromFloatError, FromLimbs, Int, IntegerAssign, IntegerBits, IntegerByteOrder,
  IntegerBytes, IntegerFloat, IntegerMath, IntegerNonZero, IntegerOne, ModularOps, NativeInteger,
  NonZeroInt, NonZeroLimits, NonZeroOf, NonZeroUint, OverflowingOps, ParseBitsError, Saturating,
  SaturatingOps, SignedBits, SignedFixedInteger, SignedMath, SignedNonZero, StrictOps,
  TruncateFrom, TryNewError, Uint, UncheckedOps, UnsignedBits, UnsignedDigits,
  UnsignedFixedInteger, UnsignedMath, UnsignedNonZero, WidenFrom, Wrapping, WrappingOps,
};
pub use layout::{
  DigitCount, DivIntermediate, FitsDigits, InlineStorage, Layout, MutableStorage, Pick, Storage,
  Widen, WidenRepr,
};
pub use rounding::RoundingMode;
pub use width::{
  ArraySize, BitWidth, FillsRepr, FitsBits, InlineIntRepr, InlineUintRepr, IntRepr, IntReprMut,
  LimbArray, Limbs, NonZeroIntRepr, NonZeroUintRepr, UintRepr, UintReprMut, WholeBytes,
};

/// Clamps a byte limit to `usize::MAX` on 16-bit targets so `WORK_STACK` compiles without
/// overflowing `usize`.
#[cfg(target_pointer_width = "16")]
const fn cap_work_stack(bytes: u32) -> usize {
  if bytes > u16::MAX as u32 {
    usize::MAX
  } else {
    bytes as usize
  }
}

/// Converts a byte limit to `usize` on 32-bit and 64-bit targets.
#[cfg(not(target_pointer_width = "16"))]
const fn cap_work_stack(bytes: u32) -> usize {
  bytes as usize
}

/// The target default working-space budget in bytes when `numo_work_stack` is not set.
const DEFAULT_WORK_STACK: usize = if cfg!(any(target_os = "none", target_os = "espidf")) {
  1024
} else {
  cap_work_stack(65_536)
};

/// Maximum working space, in bytes, that an arithmetic operation places on the stack when a heap
/// allocator is enabled, set by `--cfg numo_work_stack="..."`.
///
/// The default is `1024` (1 KiB) on `target_os = "none"` and `target_os = "espidf"`, and `65_536`
/// (64 KiB) on every other target. Supported `--cfg numo_work_stack="..."` values are `"0"`,
/// `"256"`, `"512"`, `"1k"`, `"2k"`, `"4k"`, `"8k"`, `"16k"`, `"32k"`, `"64k"`, `"128k"`,
/// `"256k"`, and `"max"` (`usize::MAX`).
///
/// When an operation on a heap storage, or on any storage with the `small-stack` feature, needs a
/// buffer whose closed-form byte bound exceeds `WORK_STACK`, it allocates that working space on the
/// heap and frees it before returning; otherwise, or without `std` or `alloc`, it uses the stack.
///
/// ```
/// if cfg!(any(target_os = "none", target_os = "espidf")) {
///   assert_eq!(numo::WORK_STACK, 1024);
/// } else {
///   assert_eq!(numo::WORK_STACK, 65_536);
/// }
/// ```
///
/// A binary or library that relies on a lower limit can assert the configured value at compile
/// time:
///
/// ```ignore
/// // Built with RUSTFLAGS='--cfg numo_work_stack="4k"'
/// const _: () = assert!(numo::WORK_STACK == 4096);
/// ```
pub const WORK_STACK: usize = if cfg!(numo_work_stack = "0") {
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
  cap_work_stack(65_536)
} else if cfg!(numo_work_stack = "128k") {
  cap_work_stack(131_072)
} else if cfg!(numo_work_stack = "256k") {
  cap_work_stack(262_144)
} else if cfg!(numo_work_stack = "max") {
  usize::MAX
} else {
  DEFAULT_WORK_STACK
};

/// Stack budget, in bytes, used by stack-only product shells to choose between their fast
/// algorithms and low-stack fallbacks. Under `"0"` and `"max"`, it falls back to the target
/// default (`1024` on bare-metal/ESP-IDF, `65_536` elsewhere) because stack-only paths still run
/// without a heap or inside `const` evaluation.
pub(crate) const TABLE_BUDGET: usize = if cfg!(any(numo_work_stack = "0", numo_work_stack = "max"))
{
  DEFAULT_WORK_STACK
} else {
  WORK_STACK
};

/// Maximum local buffer, in bytes, used by working-space kernels for short operands of wide
/// storages: at most `1024` bytes, capped at `WORK_STACK` so `numo_work_stack = "0"` keeps short
/// stack scratch off the stack when spilling to the heap is enabled.
pub(crate) const LOCAL_WORK: usize = if WORK_STACK < 1024 { WORK_STACK } else { 1024 };

pub mod aliases;
#[cfg(feature = "arbitrary")]
#[cfg_attr(docsrs, doc(cfg(feature = "arbitrary")))]
mod arbitrary;
mod bytes;
mod decimal;
mod format;
mod hash;
mod int;
mod integer;
mod layout;
#[cfg(feature = "proptest")]
#[cfg_attr(docsrs, doc(cfg(feature = "proptest")))]
pub mod proptest;
#[cfg(feature = "quickcheck")]
mod quickcheck;
mod rounding;
#[cfg(any(feature = "arbitrary", feature = "proptest", feature = "quickcheck"))]
mod sample;
#[cfg(feature = "serde")]
#[cfg_attr(docsrs, doc(cfg(feature = "serde")))]
pub mod serde;
mod view;
pub mod web3;
mod width;

/// The items that the expansions of [`dec!`], [`n!`], [`b!`] and [`h!`] name from the crate that
/// calls them. They are not part of the API, and may change in any release.
#[doc(hidden)]
pub mod __private {
  pub use core::{concat, primitive::str, stringify};

  pub use crate::{
    bytes::{BytesLiteral, HashLiteral},
    decimal::{DecimalLiteral, LiteralText},
    integer::IntegerLiteral,
  };

  /// A value of type `T`. The expansions of `dec!`, `n!`, `b!` and `h!` with `as Type` give their
  /// value the type through this struct, outside the block whose items would shadow a name in the
  /// type.
  pub struct Typed<T> {
    /// The value.
    pub value: T,
  }
}
